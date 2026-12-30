// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The thread that decodes video. While the window is hidden it only keeps the packets since the
//! last keyframe, so decoding can go on from where playback is once someone looks again.

use std::sync::{Arc, Mutex};

use medium_media::{Frame, Message, Output, Packet, Reader, Seek, VideoDecoder};
use medium_platform::{Os, Platform};
use medium_render::Content;

use crate::media_details::About;
use crate::stage::{self, Stage};
use crate::subtitles::Captions;

/// Frames this close before the requested time count as reaching it.
const TOLERANCE: f64 = 0.0005;

/// Kept packets use at most this much memory. Beyond it, pictures come back at the next keyframe.
const KEPT_BYTES: usize = 64 << 20;

/// The packets that arrived while the window was hidden.
#[derive(Default)]
struct Kept {
    /// Nothing is in place of the end of the file.
    packets: Vec<Option<Packet>>,
    bytes: usize,
    /// They start at a keyframe, so what the decoder holds is of no use anymore.
    starts_over: bool,
    /// Some were thrown away, so decoding has to start at a keyframe.
    lost: bool,
}

impl Kept {
    fn add(&mut self, packet: Option<Packet>) {
        let is_key = packet.as_ref().is_some_and(Packet::is_key);
        if is_key {
            self.packets.clear();
            self.bytes = 0;
            (self.starts_over, self.lost) = (true, false);
        }
        if self.lost {
            return;
        }
        self.bytes += packet.as_ref().map_or(0, Packet::bytes);
        self.packets.push(packet);
        if self.bytes > KEPT_BYTES {
            self.packets.clear();
            self.bytes = 0;
            (self.starts_over, self.lost) = (true, true);
        }
    }

    fn has_end(&self) -> bool {
        matches!(self.packets.last(), Some(None))
    }
}

pub struct Watching {
    decoder: VideoDecoder,
    index: usize,
    seek: Seek,
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    description: Arc<Mutex<String>>,
    /// The name of the decoder in the description.
    name: &'static str,
    /// The last picture before the requested time. Shown if nothing follows.
    skipped: Option<Frame>,
    /// After a step back, the picture before this time is wanted.
    before: Option<f64>,
    kept: Kept,
    /// Pictures from before the position are not shown, because decoding stopped for a while.
    catching_up: bool,
    /// Packets before the next keyframe are of no use.
    needs_key: bool,
    captions: Arc<Captions>,
    /// Some picture was decoded.
    pictured: bool,
    /// Where to say that none could be.
    about: Arc<About>,
}

impl Watching {
    pub fn new(
        decoder: VideoDecoder,
        index: usize,
        seek: Seek,
        reader: Arc<Reader>,
        stage: Arc<Stage>,
        description: Arc<Mutex<String>>,
        captions: Arc<Captions>,
    ) -> Self {
        Self {
            decoder,
            index,
            seek,
            reader,
            stage,
            description,
            name: "",
            skipped: None,
            before: None,
            kept: Kept::default(),
            catching_up: false,
            needs_key: false,
            captions,
            pictured: false,
            about: Arc::default(),
        }
    }

    /// Where to say that no picture could be decoded.
    pub fn reporting_to(mut self, about: Arc<About>) -> Self {
        self.about = about;
        self
    }

    pub fn run(mut self) {
        // The few pictures that wait cover only 50 ms. The GPU or other threads do the hard work.
        Os::hurry_thread();
        loop {
            if self.stage.is_hidden() {
                match self.rest() {
                    true => continue,
                    false => return,
                }
            }
            self.wake();
            match self.decoder.decode() {
                Ok(Output::Frame(frame)) => {
                    self.pictured = true;
                    self.describe();
                    self.take(frame);
                    continue;
                }
                Ok(Output::NeedsPacket) => {}
                ended @ (Ok(Output::End) | Err(_)) => {
                    // A jump past the last picture is no reason to complain.
                    let error = ended.err().or_else(|| self.decoder.last_error());
                    if !self.pictured && (error.is_some() || self.seek.time == 0.0) {
                        self.about.no_picture(error);
                    }
                    if let Some(frame) = self.skipped.take() {
                        self.show(frame);
                    }
                    self.stage.end_video(self.seek.generation);
                }
            }
            match self.reader.take(self.index) {
                Message::Packet(packet) => {
                    self.needs_key &= !packet.is_key();
                    if !self.needs_key {
                        self.decoder.push(Some(packet));
                    }
                }
                Message::End => self.decoder.push(None),
                Message::Seeked(seek) => self.seeked(seek),
                // Only the sound thread gets the first.
                Message::Switched { .. } => {}
                Message::Stopped => return,
            }
        }
    }

    /// Takes one message without decoding it, at the pace of playback. Returns whether to go on.
    fn rest(&mut self) -> bool {
        let generation = self.seek.generation;
        // Nothing follows the end but a seek, which also ends this wait.
        if self.kept.has_end() && self.stage.rest_until(generation, f64::INFINITY) {
            return true;
        }
        match self.reader.take(self.index) {
            Message::Packet(packet) => {
                if let Some(time) = self.decoder.time_of(&packet) {
                    self.stage.rest_until(generation, time);
                }
                self.kept.add(Some(packet));
            }
            Message::End => {
                self.kept.add(None);
                self.stage.end_video(generation);
            }
            Message::Seeked(seek) => self.seeked(seek),
            Message::Switched { .. } => {}
            Message::Stopped => return false,
        }
        true
    }

    /// Hands the decoder what was kept while nobody looked.
    fn wake(&mut self) {
        if self.kept.packets.is_empty() && !self.kept.lost {
            return;
        }
        let kept = std::mem::take(&mut self.kept);
        if kept.starts_over {
            self.decoder.flush();
            self.skipped = None;
            self.captions.jump(self.seek.generation);
        }
        self.needs_key = kept.lost;
        for packet in kept.packets {
            self.decoder.push(packet);
        }
        self.catching_up = true;
        self.stage.catch_up(self.seek.generation);
    }

    fn seeked(&mut self, seek: Seek) {
        self.decoder.flush();
        self.skipped = None;
        self.kept = Kept::default();
        (self.catching_up, self.needs_key) = (false, false);
        self.seek = seek;
        self.captions.jump(seek.generation);
        self.before = self.stage.before(seek.generation);
    }

    fn take(&mut self, frame: Frame) {
        // Also of pictures that are not shown, because captions build up over many of them.
        let generation = self.seek.generation;
        self.captions.add(generation, frame.time, frame.captions());
        if let Some(before) = self.before {
            if frame.time < before - TOLERANCE {
                self.skipped = Some(frame);
                return;
            }
            // The one before is the picture to step to. This one follows it.
            self.before = None;
            if let Some(previous) = self.skipped.take() {
                self.show(previous);
            }
            return self.show(frame);
        }
        let from = match self.catching_up {
            true => self.stage.position(),
            false => self.seek.time,
        };
        if frame.time >= from - TOLERANCE {
            (self.skipped, self.catching_up) = (None, false);
            self.show(frame);
        } else {
            self.skipped = Some(frame);
        }
    }

    /// If the frame is refused, a seek or a stop is on its way to us.
    fn show(&self, frame: Frame) {
        let frame = stage::Frame {
            time: frame.time,
            content: Content::Video(frame),
        };
        self.stage.add(self.seek.generation, frame);
    }

    fn describe(&mut self) {
        if self.decoder.name() == self.name {
            return;
        }
        self.name = self.decoder.name();
        let mut text = self.name.to_string();
        for failure in self.decoder.failures() {
            text += &format!(", gave up {failure}");
        }
        *self.description.lock().unwrap() = text;
    }
}
