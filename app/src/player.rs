// Copyright © 2026 StackBase Inc. All rights reserved.

//! Plays one file: a thread that reads it and a thread that decodes its video.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use medium_media::{Input, Message, Output, Reader, Seek, VideoDecoder};

use medium_render::Gpu;

use crate::stage::Stage;

/// Frames this close before the requested time count as reaching it.
const TOLERANCE: f64 = 0.0005;

pub struct Player {
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    video: Option<JoinHandle<()>>,
    /// The decoder in use, and what happened to those before it.
    decoder: Arc<Mutex<String>>,
    /// Closing a decoder after its GPU would crash.
    _gpu: Arc<Gpu>,
}

impl Player {
    /// Starts playing from a time. `seek` comes from `Stage::restart`. `share` lets the decoder use
    /// the renderer's own device, which is fastest.
    pub fn open(
        path: &Path,
        seek: Seek,
        stage: Arc<Stage>,
        gpu: Arc<Gpu>,
        share: bool,
    ) -> Result<Self, String> {
        let device = share.then(|| gpu.decoder_device()).flatten();
        let input = Input::open(path).map_err(|e| e.to_string())?;
        let stream = input.video().map_err(|e| e.to_string())?;
        let stream = stream.ok_or("there is no video in this file")?;
        let index = stream.index;
        let decoder = VideoDecoder::new(stream, device).map_err(|e| e.to_string())?;
        let reader = Arc::new(Reader::start(input, &[index]));
        if seek.time > 0.0 {
            reader.seek(seek);
        }
        let description = Arc::new(Mutex::new(String::new()));
        let task = Decoding {
            decoder,
            index,
            seek,
            reader: reader.clone(),
            stage: stage.clone(),
            description: description.clone(),
        };
        let video = std::thread::Builder::new()
            .name("video".into())
            .spawn(move || task.run())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            reader,
            stage,
            video: Some(video),
            decoder: description,
            _gpu: gpu,
        })
    }

    pub fn decoder(&self) -> String {
        self.decoder.lock().unwrap().clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Frees the video thread if it waits for room.
        self.stage.restart(self.stage.position());
        self.reader.stop();
        if let Some(thread) = self.video.take() {
            let _ = thread.join();
        }
    }
}

struct Decoding {
    decoder: VideoDecoder,
    index: usize,
    seek: Seek,
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    description: Arc<Mutex<String>>,
}

impl Decoding {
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
                        self.stage.add(self.seek.generation, frame);
                    }
                    continue;
                }
                Ok(Output::NeedsPacket) => {}
                Ok(Output::End) | Err(_) => self.stage.end(self.seek.generation),
            }
            match self.reader.take(self.index) {
                Message::Packet(packet) => self.decoder.push(Some(packet)),
                Message::End => self.decoder.push(None),
                Message::Seeked(seek) => {
                    self.decoder.flush();
                    self.seek = seek;
                }
                Message::Stopped => return,
            }
        }
    }
}
