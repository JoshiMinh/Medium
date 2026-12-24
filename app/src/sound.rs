// Copyright © 2026 StackBase Inc. All rights reserved.

//! Decodes the sound of a file and keeps the sound device supplied.

use std::sync::Arc;
use std::time::{Duration, Instant};

use medium_audio::{Output, Volume};
use medium_media::{AudioDecoder, Error, Message, Reader, Samples, Seek, Sound, Stream};

use crate::messages::warn;
use crate::stage::{Stage, Turn};

/// Enough sound to start with, in seconds.
const ENOUGH: f64 = 0.1;

/// How often to look for room in the device's buffer, which holds half a second.
const LOOK: Duration = Duration::from_millis(50);

/// The device needs only a moment to notice a seek.
const SOON: Duration = Duration::from_millis(2);

/// How long it takes to prepare another sound track, about.
const CHANGE: f64 = 0.015;

/// How often to look for a device if there is none.
const RETRY: Duration = Duration::from_secs(1);

/// Timestamps are rounded and drift a little. A larger difference is a real gap or overlap.
const TOLERANCE: f64 = 0.010;

/// Used while there is no device.
const USUAL_FORMAT: (u32, usize) = (48_000, 2);

/// Decodes for the usual format until a device asks for another.
pub fn decoder(stream: Stream) -> Result<AudioDecoder, Error> {
    let (rate, channels) = USUAL_FORMAT;
    AudioDecoder::new(stream, rate, channels)
}

/// The thread that decodes sound.
pub struct Sounding {
    decoder: AudioDecoder,
    seek: Seek,
    /// Which change of the sound track this is, as the stage counts them.
    track: u64,
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    volume: Arc<Volume>,
    output: Option<Output>,
    tried: Instant,
    /// Why there is no device, already reported.
    problem: String,
    /// The time in the file of the next sample the device gets.
    next: f64,
    /// Nothing was given to the device since the last seek.
    is_first: bool,
    /// The stage knows that sound is waiting.
    is_ready: bool,
}

impl Sounding {
    pub fn new(
        stream: Stream,
        seek: Seek,
        reader: Arc<Reader>,
        stage: Arc<Stage>,
        volume: Arc<Volume>,
        track: u64,
    ) -> Result<Self, Error> {
        Ok(Self {
            decoder: decoder(stream)?,
            seek,
            track,
            reader,
            stage,
            volume,
            output: None,
            tried: Instant::now(),
            problem: String::new(),
            next: 0.0,
            is_first: true,
            is_ready: false,
        })
    }

    pub fn run(mut self) {
        self.open_output();
        self.restart(self.seek);
        loop {
            // Before decoding, because the samples are made for the device.
            self.check_output();
            match self.decoder.decode() {
                Ok(Sound::Samples(samples)) => {
                    self.play(samples);
                    continue;
                }
                Ok(Sound::NeedsPacket) => {}
                Ok(Sound::End) | Err(_) => self.finish(),
            }
            match self.reader.take(self.decoder.stream()) {
                Message::Packet(packet) => self.decoder.push(Some(packet)),
                Message::End => self.decoder.push(None),
                Message::Seeked(seek) => {
                    self.decoder.flush();
                    self.restart(seek);
                }
                Message::Switched { decoder, number } => self.switch(*decoder, number),
                Message::Stopped => return,
            }
        }
    }

    /// Goes on with another sound track from where playback is.
    fn switch(&mut self, decoder: AudioDecoder, number: u64) {
        (self.decoder, self.track) = (decoder, number);
        if let Some(output) = &self.output {
            let timeline = output.timeline();
            self.decoder
                .convert_to(timeline.rate(), timeline.channels());
        }
        self.stage.change_sound(self.seek.generation);
        // While playing, the first sample is heard at its time, so the pictures neither wait nor
        // skip.
        let lead = match &self.output {
            Some(output) if !self.stage.is_paused() => output.timeline().delay() + CHANGE,
            _ => 0.0,
        };
        self.begin_at(self.stage.position() + lead);
    }

    fn turn(&self) -> Turn {
        Turn {
            generation: self.seek.generation,
            track: self.track,
        }
    }

    fn open_output(&mut self) {
        self.tried = Instant::now();
        match Output::open(self.volume.clone()) {
            Ok(output) => {
                let timeline = output.timeline();
                self.decoder
                    .convert_to(timeline.rate(), timeline.channels());
                self.output = Some(output);
                self.problem.clear();
            }
            Err(problem) if problem == self.problem => {}
            Err(problem) => {
                warn(format_args!("no sound: {problem}"));
                self.problem = problem;
            }
        }
    }

    fn restart(&mut self, seek: Seek) {
        self.seek = seek;
        self.begin_at(seek.time);
    }

    fn begin_at(&mut self, time: f64) {
        self.next = time;
        self.is_first = true;
        self.is_ready = false;
        if let Some(output) = &self.output {
            output.set_running(true);
            output.timeline().restart(time);
        }
    }

    /// Replaces a lost device, or looks for one from time to time.
    fn check_output(&mut self) {
        if self.output.as_ref().is_some_and(Output::is_lost) {
            self.stage.sound_lost(self.seek.generation);
            self.output = None;
        } else if self.output.is_some() || self.tried.elapsed() < RETRY {
            return;
        }
        self.open_output();
        // Sound that should have been heard meanwhile is skipped.
        self.begin_at(self.stage.position());
    }

    /// Gives samples to the device, so that each is heard at its time. Returns when they fit, or
    /// when they are no longer wanted.
    fn play(&mut self, samples: Samples) {
        let Some(output) = &self.output else {
            return self.skip(samples);
        };
        let timeline = output.timeline().clone();
        let (rate, channels) = (timeline.rate() as f64, timeline.channels());
        let gap = samples.time - self.next;
        let gap = if self.is_first || gap.abs() > TOLERANCE {
            (gap * rate).round() as i64
        } else {
            0
        };
        let have = samples.data.len() / channels;
        if gap < 0 && gap.unsigned_abs() as usize >= have {
            return; // All of it is too early.
        }
        self.is_first = false;
        let silence = vec![0.0; channels * (timeline.rate() as usize / 10)];
        let mut missing = gap.max(0) as usize * channels;
        let mut data = &samples.data[gap.min(0).unsigned_abs() as usize * channels..];
        while missing > 0 || !data.is_empty() {
            let piece = match missing {
                0 => data,
                _ => &silence[..missing.min(silence.len())],
            };
            let taken = timeline.write(piece);
            if missing > 0 {
                missing -= taken;
            } else {
                data = &data[taken..];
            }
            self.next += (taken / channels) as f64 / rate;
            if !self.is_ready && timeline.buffered() >= ENOUGH {
                self.is_ready = true;
                let generation = self.seek.generation;
                self.stage.sound_ready(generation, Some(timeline.clone()));
            }
            if taken == 0 {
                let is_lost = self.output.as_ref().is_some_and(Output::is_lost);
                let is_wanted = match self.is_ready {
                    true => self.rest(LOOK),
                    // The device is about to drop samples from before a seek.
                    false => self.stage.wait_for_sound(self.turn(), SOON),
                };
                if is_lost || !is_wanted {
                    return;
                }
            }
        }
    }

    /// Keeps pace without a device.
    fn skip(&mut self, samples: Samples) {
        let generation = self.seek.generation;
        if !self.is_ready {
            self.is_ready = true;
            self.stage.sound_ready(generation, None);
        }
        while samples.time > self.stage.position() + ENOUGH {
            if !self.rest(LOOK) {
                return;
            }
        }
    }

    /// Waits until the last sound was heard.
    fn finish(&mut self) {
        let generation = self.seek.generation;
        if let Some(output) = &self.output {
            let timeline = output.timeline();
            timeline.finish();
            if !self.is_first && !self.is_ready {
                self.is_ready = true;
                self.stage.sound_ready(generation, Some(timeline.clone()));
            }
            // Half a sample, because the position is rounded.
            let end = self.next - 0.5 / timeline.rate() as f64;
            while !self.is_first && self.stage.position() < end && !output.is_lost() {
                let left = Duration::from_secs_f64((end - self.stage.position()).max(0.001));
                if !self.rest(left.min(LOOK)) {
                    return;
                }
            }
        }
        self.stage.end_sound(generation);
        if let Some(output) = &self.output {
            output.set_running(false);
        }
    }

    /// Waits a moment, or as long as playback is paused. Returns whether this sound is still
    /// wanted.
    fn rest(&self, time: Duration) -> bool {
        let turn = self.turn();
        if !self.stage.wait_for_sound(turn, time) {
            return false;
        }
        if !self.stage.is_paused() {
            return true;
        }
        // The device first plays what it already has.
        if !self.stage.wait_for_sound(turn, LOOK) {
            return false;
        }
        let rest = |running| {
            if let Some(output) = &self.output {
                output.set_running(running);
            }
        };
        rest(false);
        let is_wanted = self.stage.wait_for_play(turn);
        rest(true);
        is_wanted
    }
}
