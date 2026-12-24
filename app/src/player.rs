// Copyright © 2026 StackBase Inc. All rights reserved.

//! Plays one file: a thread that reads it, and one each that decodes its video and its sound.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use medium_audio::Volume;
use medium_media::{
    Error, Frame, Input, Message, Output, Reader, Seek, Size, Stream, StreamDetails, VideoDecoder,
};
use medium_platform::{Os, Platform};
use medium_render::{Content, Gpu};

use crate::names;
use crate::sound::{self, Sounding};
use crate::stage::{self, Stage};

/// Frames this close before the requested time count as reaching it.
const TOLERANCE: f64 = 0.0005;

pub struct Settings {
    /// Where to start, in seconds.
    pub time: f64,
    /// Lets the video decoder use the renderer's own device, which is fastest.
    pub share_gpu: bool,
    pub volume: Arc<Volume>,
    /// The name of the sound track the user wants, if the file has it.
    pub sound_track: Option<String>,
    /// Otherwise, a sound track in this language is best.
    pub language: Option<&'static str>,
}

/// One of the sound tracks of a file.
struct SoundTrack {
    name: String,
    stream: Stream,
    /// The file asks to play it.
    is_wanted: bool,
}

pub struct Player {
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    /// How the stage calls this file.
    file: u64,
    pub duration: Option<f64>,
    pub has_video: bool,
    pub has_sound: bool,
    pub size: Option<Size>,
    /// The subtitles inside the file.
    pub subtitles: Vec<StreamDetails>,
    sounds: Vec<SoundTrack>,
    /// Which of them is used.
    sound: usize,
    threads: Vec<JoinHandle<()>>,
    /// The video decoder in use, and what happened to those before it.
    decoder: Arc<Mutex<String>>,
    /// Closing a decoder after its GPU would crash.
    _gpu: Arc<Gpu>,
}

impl Player {
    /// Starts playing a file.
    pub fn open(
        input: Input,
        settings: Settings,
        stage: Arc<Stage>,
        gpu: Arc<Gpu>,
    ) -> Result<Self, String> {
        let video = input.video().map_err(|e| e.to_string())?;
        let best = input.audio().map_err(|e| e.to_string())?;
        if video.is_none() && best.is_none() {
            return Err("there is no video or sound in this file".into());
        }
        let sounds = sound_tracks(&input).map_err(|e| e.to_string())?;
        let named = |track: &SoundTrack| Some(&track.name) == settings.sound_track.as_ref();
        let chosen = sounds.iter().position(named);
        let names = sounds.iter().map(|track| track.name.as_str());
        let in_language = |language| names::best_in(language, names.clone());
        let chosen = chosen.or_else(|| settings.language.and_then(in_language));
        // FFmpeg would take the one with the most data. The first is the main one.
        let chosen = chosen.or_else(|| sounds.iter().position(|track| track.is_wanted));
        let chosen = chosen.unwrap_or(0);
        let sound = match sounds.get(chosen) {
            Some(track) => Some(track.stream.copy().map_err(|e| e.to_string())?),
            // Opening its decoder says what is missing.
            None => best,
        };
        let others = sounds.iter().map(|track| track.stream.index);
        let others: Vec<usize> = others
            .filter(|index| sound.as_ref().is_some_and(|sound| sound.index != *index))
            .collect();
        let [watched, heard] = [&video, &sound].map(|s| s.as_ref().map(|s| s.index));
        let (time, duration) = (settings.time, input.duration());
        let subtitles = input.subtitles();
        let seek = stage.open(time, video.is_some(), sound.is_some());
        let mut player = Self {
            reader: Arc::new(Reader::start(input, watched, heard, &others)),
            stage,
            file: seek.generation,
            duration,
            has_video: video.is_some(),
            has_sound: sound.is_some(),
            size: video.as_ref().and_then(|stream| stream.size()),
            subtitles,
            sounds,
            sound: chosen,
            threads: Vec::new(),
            decoder: Arc::default(),
            _gpu: gpu.clone(),
        };
        if time > 0.0 {
            player.reader.seek(seek);
        }
        if let Some(stream) = video {
            let device = settings.share_gpu.then(|| gpu.decoder_device()).flatten();
            let task = Watching {
                index: stream.index,
                decoder: VideoDecoder::new(stream, device).map_err(|e| e.to_string())?,
                seek,
                reader: player.reader.clone(),
                stage: player.stage.clone(),
                skipped: None,
                description: player.decoder.clone(),
            };
            player.start("video", move || task.run())?;
        }
        if let Some(stream) = sound {
            let (reader, stage) = (player.reader.clone(), player.stage.clone());
            let track = stage.interrupt_sound();
            let task = Sounding::new(stream, seek, reader, stage, settings.volume, track);
            let task = task.map_err(|e| e.to_string())?;
            player.start("sound", move || task.run())?;
        }
        Ok(player)
    }

    fn start(&mut self, name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
        let thread = std::thread::Builder::new().name(name.into()).spawn(work);
        self.threads.push(thread.map_err(|e| e.to_string())?);
        Ok(())
    }

    /// Continues from another time, or from the nearest one that the file has.
    pub fn seek(&self, time: f64) {
        let last = self.duration.unwrap_or(f64::INFINITY);
        self.reader.seek(self.stage.seek(time.min(last).max(0.0)));
    }

    pub fn has_sound_choice(&self) -> bool {
        self.sounds.len() > 1
    }

    /// The name of the sound track in use.
    pub fn sound_track(&self) -> Option<&str> {
        self.sounds.get(self.sound).map(|track| track.name.as_str())
    }

    /// Goes on with the next sound track, and with the first one after the last. The pictures don't
    /// stop for it.
    pub fn next_sound_track(&mut self) -> Result<(), String> {
        let next = (self.sound + 1) % self.sounds.len().max(1);
        if next == self.sound || !self.has_sound_choice() {
            return Ok(());
        }
        let decoder = self.sounds[next].stream.copy().and_then(sound::decoder);
        let decoder = decoder.map_err(|e| e.to_string())?;
        self.sound = next;
        let number = self.stage.interrupt_sound();
        self.reader.switch(decoder, number, self.stage.position());
        Ok(())
    }

    pub fn decoder(&self) -> String {
        self.decoder.lock().unwrap().clone()
    }
}

fn sound_tracks(input: &Input) -> Result<Vec<SoundTrack>, Error> {
    let details = input.sounds();
    let names = names::of_streams(&details).into_iter();
    let track = |(name, details): (String, StreamDetails)| {
        let stream = input.stream(details.index)?;
        Ok(SoundTrack {
            name,
            stream,
            is_wanted: details.is_wanted,
        })
    };
    names.zip(details).map(track).collect()
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stage.close(self.file);
        self.reader.stop();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// The thread that decodes video.
struct Watching {
    decoder: VideoDecoder,
    index: usize,
    seek: Seek,
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    description: Arc<Mutex<String>>,
    /// The last picture before the requested time. Shown if nothing follows.
    skipped: Option<Frame>,
}

impl Watching {
    fn show(&self, frame: Frame) {
        let frame = stage::Frame {
            time: frame.time,
            content: Content::Video(frame),
        };
        self.stage.add(self.seek.generation, frame);
    }

    fn run(mut self) {
        // The few pictures that wait cover only 50 ms. The GPU or other threads do the hard work.
        Os::hurry_thread();
        let mut name = "";
        loop {
            match self.decoder.decode() {
                Ok(Output::Frame(frame)) => {
                    if self.decoder.name() != name {
                        name = self.decoder.name();
                        let mut text = name.to_string();
                        for failure in self.decoder.failures() {
                            text += &format!(", gave up {failure}");
                        }
                        *self.description.lock().unwrap() = text;
                    }
                    if frame.time >= self.seek.time - TOLERANCE {
                        // If the frame is refused, a seek or a stop is on its way to us.
                        self.skipped = None;
                        self.show(frame);
                    } else {
                        self.skipped = Some(frame);
                    }
                    continue;
                }
                Ok(Output::NeedsPacket) => {}
                Ok(Output::End) | Err(_) => {
                    if let Some(frame) = self.skipped.take() {
                        self.show(frame);
                    }
                    self.stage.end_video(self.seek.generation);
                }
            }
            match self.reader.take(self.index) {
                Message::Packet(packet) => self.decoder.push(Some(packet)),
                Message::End => self.decoder.push(None),
                Message::Seeked(seek) => {
                    self.decoder.flush();
                    self.skipped = None;
                    self.seek = seek;
                }
                // Only the sound thread gets the first.
                Message::Switched { .. } => {}
                Message::Stopped => return,
            }
        }
    }
}
