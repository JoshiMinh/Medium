// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Decodes the sound of a file and keeps the sound device supplied.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use medium_audio::{Output, Stretch, Volume};
use medium_media::{AudioDecoder, Error, Message, Reader, Samples, Seek, Sound, Stream};

use crate::media_details::About;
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

/// Seconds of decoded sound that are kept, to make it again for another speed. More than all that
/// can wait for the device at the fastest one.
const KEPT: f64 = 3.0;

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
    /// The device still plays the end of the song before, and this one goes on after it.
    follows: bool,
    tried: Instant,
    /// Why there is no device, already reported.
    problem: String,
    /// The time in the file of the next decoded sample.
    next: f64,
    /// The last decoded samples before `next`, at the usual speed.
    history: VecDeque<f32>,
    /// Makes them faster or slower, unless the speed is the usual one.
    stretch: Option<Stretch>,
    speed: f64,
    /// How many seconds later than its time each sample is heard.
    delay: f64,
    /// Which change of the speed this is, as the stage counts them.
    pace: u64,
    /// Samples for the device, and how many of them it has.
    ready: Vec<f32>,
    sent: usize,
    /// Nothing was given to the device since the last seek.
    is_first: bool,
    /// The stage knows that sound is waiting.
    is_ready: bool,
    /// Some sound was decoded.
    heard: bool,
    /// Where to say that none could be.
    about: Arc<About>,
}

impl Sounding {
    pub fn new(
        decoder: AudioDecoder,
        about: Arc<About>,
        seek: Seek,
        reader: Arc<Reader>,
        stage: Arc<Stage>,
        volume: Arc<Volume>,
        track: u64,
    ) -> Self {
        Self {
            decoder,
            heard: false,
            about,
            seek,
            track,
            reader,
            stage,
            volume,
            output: None,
            follows: false,
            tried: Instant::now(),
            problem: String::new(),
            next: 0.0,
            history: VecDeque::new(),
            stretch: None,
            speed: 1.0,
            delay: 0.0,
            pace: 0,
            ready: Vec::new(),
            sent: 0,
            is_first: true,
            is_ready: false,
        }
    }

    pub fn run(mut self) {
        self.open_output();
        self.restart(self.seek);
        loop {
            // Before decoding, because the samples are made for the device.
            self.check_output();
            match self.decoder.decode() {
                Ok(Sound::Samples(samples)) => {
                    self.heard = true;
                    self.play(samples);
                    continue;
                }
                Ok(Sound::NeedsPacket) => {}
                Ok(Sound::End) => {
                    if !self.heard {
                        self.about.no_sound(self.decoder.last_error());
                    }
                    self.finish();
                }
                Err(error) => {
                    self.about.no_sound(Some(error));
                    self.finish();
                }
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
        self.begin_at(self.stage.position() + lead * self.stage.pace().0);
    }

    /// Makes the sound that is not heard yet again, for the new speed.
    fn repace(&mut self) {
        let Some(output) = &self.output else {
            return;
        };
        // What was decoded moves with the sound delay.
        let delay = self.stage.sound_delay();
        self.next += delay - self.delay;
        self.delay = delay;
        let (rate, channels) = (output.timeline().rate(), output.timeline().channels());
        let lead = match self.stage.is_paused() {
            true => 0.0,
            false => output.timeline().delay() + CHANGE,
        };
        let from = self.stage.position() + lead * self.stage.pace().0;
        let frames = ((self.next - from) * f64::from(rate)).round().max(0.0) as usize;
        let skipped = self.history.len().saturating_sub(frames * channels);
        // Silence fills what is no longer kept.
        let missing = (frames * channels).saturating_sub(self.history.len());
        let missing = missing.min((KEPT * f64::from(rate)) as usize * channels);
        let mut again = vec![0.0; missing];
        again.extend(self.history.iter().skip(skipped));
        let next = self.next;
        self.begin_at(from);
        if !again.is_empty() {
            self.is_first = false;
            self.next = next - (again.len() / channels) as f64 / f64::from(rate);
            self.give(&again);
        }
    }

    /// Takes decoded samples that follow `next`, and prepares them for the device.
    fn give(&mut self, samples: &[f32]) {
        let Some(output) = &self.output else {
            return;
        };
        let (rate, channels) = (output.timeline().rate(), output.timeline().channels());
        self.next += (samples.len() / channels) as f64 / f64::from(rate);
        self.history.extend(samples);
        let most = (KEPT * f64::from(rate)) as usize * channels;
        let over = self.history.len().saturating_sub(most);
        self.history.drain(..over);
        match &mut self.stretch {
            Some(stretch) => stretch.push(samples, &mut self.ready),
            None => self.ready.extend_from_slice(samples),
        }
    }

    /// Gives the device all prepared samples. Returns whether they are still wanted.
    fn send(&mut self) -> bool {
        loop {
            if self.stage.pace().1 != self.pace {
                self.repace();
            }
            let Some(output) = &self.output else {
                return false;
            };
            if self.sent >= self.ready.len() {
                self.ready.clear();
                self.sent = 0;
                return true;
            }
            let timeline = output.timeline();
            let taken = timeline.write(&self.ready[self.sent..]);
            self.sent += taken;
            if !self.is_ready && timeline.buffered() >= ENOUGH {
                self.is_ready = true;
                let generation = self.seek.generation;
                self.stage.sound_ready(generation, Some(timeline.clone()));
            }
            if taken == 0 {
                let is_lost = output.is_lost();
                let is_wanted = match self.is_ready {
                    true => self.rest(LOOK),
                    // The device is about to drop samples from before a seek.
                    false => self.stage.wait_for_sound(self.turn(), SOON),
                };
                if is_lost || !is_wanted {
                    return false;
                }
            }
        }
    }

    fn turn(&self) -> Turn {
        Turn {
            generation: self.seek.generation,
            track: self.track,
        }
    }

    fn open_output(&mut self) {
        self.tried = Instant::now();
        let (rate, channels) = self.decoder.source_format();
        let spare = self.stage.take_spare().filter(|spare| {
            let timeline = spare.timeline();
            let fits = (timeline.rate(), timeline.channels()) == (rate, channels);
            // Exclusive mode keeps the rate of each song, so another device is needed for
            // another rate. The end of the song before is heard first.
            let is_kept = fits || !spare.is_exclusive();
            let patience = Instant::now() + Duration::from_secs(1);
            while !is_kept && timeline.buffered() > 0.0 && Instant::now() < patience {
                std::thread::sleep(SOON);
            }
            is_kept
        });
        self.follows = spare.is_some();
        let volume = self.volume.clone();
        match spare.map_or_else(|| Output::open(volume, rate, channels), Ok) {
            Ok(output) => {
                if let Some(problem) = output.refused()
                    && problem != self.problem
                {
                    warn(format_args!("exclusive mode is not possible: {problem}"));
                }
                let timeline = output.timeline();
                self.decoder
                    .convert_to(timeline.rate(), timeline.channels());
                self.problem = output.refused().unwrap_or_default().into();
                self.output = Some(output);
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
        (self.speed, self.pace) = self.stage.pace();
        self.delay = self.stage.sound_delay();
        self.history.clear();
        self.ready.clear();
        self.sent = 0;
        self.stretch = None;
        if let Some(output) = &self.output {
            let timeline = output.timeline();
            if self.speed != 1.0 {
                let stretch = Stretch::new(timeline.channels(), timeline.rate(), self.speed);
                self.stretch = Some(stretch);
            }
            output.set_running(true);
            match std::mem::take(&mut self.follows) {
                true => timeline.follow(time, self.speed),
                false => timeline.restart(time, self.speed),
            }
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
        let (rate, channels) = (output.timeline().rate(), output.timeline().channels());
        let gap = samples.time + self.delay - self.next;
        let gap = if self.is_first || gap.abs() > TOLERANCE {
            (gap * f64::from(rate)).round() as i64
        } else {
            0
        };
        let have = samples.data.len() / channels;
        if gap < 0 && gap.unsigned_abs() as usize >= have {
            return; // All of it is too early.
        }
        self.is_first = false;
        let silence = vec![0.0; channels * (rate as usize / 10)];
        let mut missing = gap.max(0) as usize * channels;
        while missing > 0 {
            let piece = &silence[..missing.min(silence.len())];
            missing -= piece.len();
            self.give(piece);
            if !self.send() {
                return;
            }
        }
        self.give(&samples.data[gap.min(0).unsigned_abs() as usize * channels..]);
        self.send();
    }
    /// Keeps pace without a device.
    fn skip(&mut self, samples: Samples) {
        let generation = self.seek.generation;
        if !self.is_ready {
            self.is_ready = true;
            self.stage.sound_ready(generation, None);
        }
        while samples.time + self.delay > self.stage.position() + ENOUGH {
            if !self.rest(LOOK) {
                return;
            }
        }
    }

    /// Waits until the last sound was heard.
    fn finish(&mut self) {
        let generation = self.seek.generation;
        // A change of the speed makes the end of the sound again.
        'again: loop {
            if let Some(stretch) = self.stretch.take() {
                stretch.finish(&mut self.ready);
            }
            let pace = self.pace;
            if self.output.is_some() && !self.send() {
                return;
            }
            if self.pace != pace {
                continue;
            }
            let Some(output) = &self.output else {
                break;
            };
            let timeline = output.timeline();
            timeline.finish();
            if !self.is_first && !self.is_ready {
                self.is_ready = true;
                self.stage.sound_ready(generation, Some(timeline.clone()));
            }
            if !self.is_first && self.pace == self.stage.pace().1 {
                let output = self.output.take();
                self.output = output.and_then(|output| self.stage.hand_over(generation, output));
                if self.output.is_none() {
                    // The device belongs to the next song now.
                    self.tried = Instant::now();
                    return;
                }
            }
            let Some(output) = &self.output else {
                break;
            };
            let timeline = output.timeline();
            // Half a sample, because the position is rounded.
            let end = self.next - 0.5 / f64::from(timeline.rate());
            while !self.is_first
                && self.stage.position() < end
                && self.output.as_ref().is_some_and(|output| !output.is_lost())
            {
                if self.stage.pace().1 != self.pace {
                    self.repace();
                    continue 'again;
                }
                let left = (end - self.stage.position()) / self.speed;
                let left = Duration::from_secs_f64(left.max(0.001));
                if !self.rest(left.min(LOOK)) {
                    return;
                }
            }
            break;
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
