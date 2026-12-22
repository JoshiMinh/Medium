// Copyright © 2026 StackBase Inc. All rights reserved.

//! Plays one file: a thread that reads it, and one each that decodes its video and its sound.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use medium_media::{Frame, Input, Message, Output, Reader, Seek, VideoDecoder};
use medium_render::Gpu;

use crate::sound::Sounding;
use crate::stage::Stage;

/// Frames this close before the requested time count as reaching it.
const TOLERANCE: f64 = 0.0005;

pub struct Settings {
    /// Where to start, in seconds.
    pub time: f64,
    /// Lets the video decoder use the renderer's own device, which is fastest.
    pub share_gpu: bool,
    pub muted: bool,
}

pub struct Player {
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    /// How the stage calls this file.
    file: u64,
    duration: Option<f64>,
    threads: Vec<JoinHandle<()>>,
    /// The video decoder in use, and what happened to those before it.
    decoder: Arc<Mutex<String>>,
    /// Closing a decoder after its GPU would crash.
    _gpu: Arc<Gpu>,
}

impl Player {
    /// Opens a file and starts playing it.
    pub fn open(
        path: &Path,
        settings: Settings,
        stage: Arc<Stage>,
        gpu: Arc<Gpu>,
    ) -> Result<Self, String> {
        let input = Input::open(path).map_err(|e| e.to_string())?;
        let video = input.video().map_err(|e| e.to_string())?;
        let sound = input.audio().map_err(|e| e.to_string())?;
        let both = [&video, &sound];
        let streams: Vec<usize> = both.into_iter().flatten().map(|s| s.index).collect();
        if streams.is_empty() {
            return Err("there is no video or sound in this file".into());
        }
        let (time, duration) = (settings.time, input.duration());
        let seek = stage.open(time, video.is_some(), sound.is_some());
        let mut player = Self {
            reader: Arc::new(Reader::start(input, &streams)),
            stage,
            file: seek.generation,
            duration,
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
            let task = Sounding::new(stream, seek, reader, stage, settings.muted);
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

    pub fn decoder(&self) -> String {
        self.decoder.lock().unwrap().clone()
    }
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
    fn run(mut self) {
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
                        self.stage.add(self.seek.generation, frame);
                    } else {
                        self.skipped = Some(frame);
                    }
                    continue;
                }
                Ok(Output::NeedsPacket) => {}
                Ok(Output::End) | Err(_) => {
                    if let Some(frame) = self.skipped.take() {
                        self.stage.add(self.seek.generation, frame);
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
                Message::Stopped => return,
            }
        }
    }
}
