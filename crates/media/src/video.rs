// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Video decoding that survives a failing decoder.
//!
//! Hardware comes first and software last. When a decoder fails, the next one starts again from
//! the last keyframe with packets we kept, and pictures that were already shown are skipped. The
//! caller only sees the next picture.

use std::collections::VecDeque;

use crate::codec::{Codec, Received};
use crate::error::Error;
use crate::ff;
use crate::frame::Frame;
use crate::gpu::{self, GpuDevice, Open};
use crate::input::{Packet, Stream};

/// Kept packets use at most this much memory. Beyond it, a new decoder starts at the next
/// keyframe instead of the last one.
const KEPT_BYTES: usize = 64 << 20;

/// How many damaged pictures in a row hardware may report before we stop trusting it.
const HARDWARE_PATIENCE: u32 = 3;

pub enum Output {
    Frame(Frame),
    /// Push another packet.
    NeedsPacket,
    /// Everything up to the end of the file has been returned.
    End,
}

/// A packet, or nothing for the end of the file.
type Item = Option<Packet>;

pub struct VideoDecoder {
    stream: Stream,
    codec: Codec,
    /// Decoders left to try, best first. Software follows after the last one.
    choices: VecDeque<Open>,
    waiting: VecDeque<Item>,
    /// Packets since the last keyframe whose picture was returned, for the next decoder.
    kept: VecDeque<Item>,
    kept_bytes: usize,
    /// The timestamp of the last returned picture.
    last: Option<i64>,
    /// Skip pictures up to `last`, which an earlier decoder already returned.
    repeating: bool,
    /// Skip packets until a keyframe.
    needs_key: bool,
    /// Decoding errors since the last good picture.
    errors: u32,
    /// Why each earlier decoder was given up.
    failures: Vec<String>,
    /// The last thing that went wrong, also if decoding went on.
    last_error: Option<Error>,
}

impl VideoDecoder {
    /// Without a device, pictures always end up in normal memory.
    pub fn new(stream: Stream, device: Option<GpuDevice>) -> Result<Self, Error> {
        Self::with_choices(stream, gpu::hardware(device).into())
    }

    /// Decodes on the CPU, the reference that hardware is compared with.
    pub fn software(stream: Stream) -> Result<Self, Error> {
        Self::with_choices(stream, VecDeque::new())
    }

    fn with_choices(stream: Stream, mut choices: VecDeque<Open>) -> Result<Self, Error> {
        let mut failures = Vec::new();
        let codec = open_next(&stream, &mut choices, &mut failures)?;
        Ok(Self {
            stream,
            codec,
            choices,
            waiting: VecDeque::new(),
            kept: VecDeque::new(),
            kept_bytes: 0,
            last: None,
            repeating: false,
            needs_key: false,
            errors: 0,
            failures,
            last_error: None,
        })
    }

    /// The decoder in use, such as "DX12".
    pub fn name(&self) -> &'static str {
        self.codec.name
    }

    pub fn failures(&self) -> &[String] {
        &self.failures
    }

    pub fn last_error(&self) -> Option<Error> {
        self.last_error
    }

    /// When a packet of this stream is due for decoding, in seconds from the start of the file.
    pub fn time_of(&self, packet: &Packet) -> Option<f64> {
        let raw = packet.raw();
        let stamp = [raw.dts, raw.pts];
        let stamp = stamp.into_iter().find(|t| *t != ff::MEDIUM_NO_TIME)?;
        Some(stamp as f64 * self.stream.time_unit - self.stream.start)
    }

    /// Adds a packet, or nothing for the end of the file.
    pub fn push(&mut self, packet: Option<Packet>) {
        self.waiting.push_back(packet);
    }

    pub fn decode(&mut self) -> Result<Output, Error> {
        loop {
            match self.codec.receive() {
                Ok(Received::Picture(raw)) => {
                    let time = raw.timestamp();
                    if self.repeating && time <= self.last {
                        continue;
                    }
                    let seconds = time.unwrap_or(0) as f64 * self.stream.time_unit;
                    let (shape, orientation) = (self.stream.pixel_shape, self.stream.orientation());
                    match Frame::new(raw, seconds - self.stream.start, shape, orientation) {
                        Ok(frame) => {
                            self.repeating = false;
                            self.errors = 0;
                            self.last = time.or(self.last);
                            self.forget_shown();
                            return Ok(Output::Frame(frame));
                        }
                        Err(error) => self.failed(error)?,
                    }
                }
                Ok(Received::NeedsPacket) => {
                    let Some(item) = self.waiting.pop_front() else {
                        return Ok(Output::NeedsPacket);
                    };
                    if let Some(packet) = &item {
                        if self.needs_key && !packet.is_key() {
                            continue;
                        }
                        self.needs_key = false;
                    }
                    let sent = self.codec.send(item.as_ref());
                    self.keep(item);
                    if let Err(error) = sent {
                        self.failed(error)?;
                    }
                }
                Ok(Received::End) => return Ok(Output::End),
                Err(error) => self.failed(error)?,
            }
        }
    }

    /// Forgets everything. The next packet comes from another place in the file.
    pub fn flush(&mut self) {
        self.codec.flush();
        self.waiting.clear();
        self.kept.clear();
        self.kept_bytes = 0;
        self.last = None;
        self.repeating = false;
        self.needs_key = false;
        self.errors = 0;
    }

    /// Gives up the current decoder, as if it had failed.
    pub fn use_next_decoder(&mut self, reason: &str) -> Result<(), Error> {
        self.failures.push(format!("{}: {reason}", self.codec.name));
        self.codec = open_next(&self.stream, &mut self.choices, &mut self.failures)?;
        self.repeating = self.last.is_some();
        self.errors = 0;
        self.needs_key = self.kept.is_empty();
        self.kept_bytes = 0;
        let new = std::mem::take(&mut self.waiting);
        self.waiting = std::mem::take(&mut self.kept);
        self.waiting.extend(new);
        Ok(())
    }

    fn failed(&mut self, error: Error) -> Result<(), Error> {
        self.errors += 1;
        self.last_error = Some(error);
        let damaged = error.code == ff::MEDIUM_INVALID_DATA;
        if self.codec.hardware.is_none() {
            // Nothing is left to try, so skip the damaged part. Running out of memory is final.
            let hopeless = error.code == ff::MEDIUM_NO_MEMORY;
            return if hopeless { Err(error) } else { Ok(()) };
        }
        if damaged && self.errors < HARDWARE_PATIENCE {
            return Ok(());
        }
        self.use_next_decoder(&error.to_string())
    }

    fn keep(&mut self, item: Item) {
        if self.codec.hardware.is_none() {
            return; // Software is the last choice.
        }
        self.kept_bytes += item.as_ref().map_or(0, Packet::bytes);
        self.kept.push_back(item);
        if self.kept_bytes > KEPT_BYTES {
            self.kept.clear();
            self.kept_bytes = 0;
        }
    }

    /// Drops kept packets from before the last keyframe that was already returned.
    fn forget_shown(&mut self) {
        let shown = |item: &Item| {
            item.as_ref().is_some_and(|packet| {
                let time = packet.raw().pts;
                packet.is_key() && time != ff::MEDIUM_NO_TIME && Some(time) <= self.last
            })
        };
        let Some(key) = self.kept.iter().rposition(shown) else {
            return;
        };
        for item in self.kept.drain(..key) {
            self.kept_bytes -= item.as_ref().map_or(0, Packet::bytes);
        }
    }
}

/// Opens the best decoder that works, and notes why better ones did not.
fn open_next(
    stream: &Stream,
    choices: &mut VecDeque<Open>,
    failures: &mut Vec<String>,
) -> Result<Codec, Error> {
    while let Some(choice) = choices.pop_front() {
        match choice().and_then(|hardware| Codec::open(stream, Some(hardware))) {
            Ok(codec) => return Ok(codec),
            Err(error) => failures.push(error.to_string()),
        }
    }
    Codec::open(stream, None)
}
