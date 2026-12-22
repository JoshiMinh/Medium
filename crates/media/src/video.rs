// Copyright © 2026 StackBase Inc. All rights reserved.

//! Video decoding that survives a failing decoder.
//!
//! Hardware comes first and software last. When a decoder fails, the next one starts again from
//! the last keyframe with packets we kept, and pictures that were already shown are skipped. The
//! caller only sees the next picture.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

use crate::error::{Error, allocated, check};
use crate::ff;
use crate::frame::{Frame, Raw};
use crate::gpu::{self, GpuDevice, Hardware, Open};
use crate::input::{Packet, Stream};

/// Kept packets use at most this much memory. Beyond it, a new decoder starts at the next
/// keyframe instead of the last one.
const KEPT_BYTES: usize = 64 << 20;

/// How many damaged pictures in a row hardware may report before we stop trusting it.
const HARDWARE_PATIENCE: u32 = 3;

/// The pictures held outside the decoder: waiting, on screen, and still being drawn.
const FRAMES_IN_USE: i32 = 6;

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
        })
    }

    /// The decoder in use, such as "DX12".
    pub fn name(&self) -> &'static str {
        self.codec.name
    }

    pub fn failures(&self) -> &[String] {
        &self.failures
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
                    let shape = self.stream.pixel_shape;
                    match Frame::new(raw, seconds - self.stream.start, shape) {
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
        unsafe { ff::avcodec_flush_buffers(self.codec.context) };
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

enum Received {
    Picture(Raw),
    NeedsPacket,
    End,
}

/// One open FFmpeg decoder.
struct Codec {
    context: *mut ff::AVCodecContext,
    name: &'static str,
    hardware: Option<Hardware>,
}

unsafe impl Send for Codec {}

/// FFmpeg asks which pixel format to use. Accepts only the hardware's, which is stored in
/// `opaque`, because a silent switch to software would run on one thread.
unsafe extern "C" fn pick_format(
    context: *mut ff::AVCodecContext,
    mut offered: *const ff::AVPixelFormat,
) -> ff::AVPixelFormat {
    unsafe {
        let wanted = (*context).opaque as usize as ff::AVPixelFormat;
        while *offered != ff::AV_PIX_FMT_NONE {
            if *offered == wanted {
                return wanted;
            }
            offered = offered.add(1);
        }
    }
    ff::AV_PIX_FMT_NONE
}

/// Finds FFmpeg's decoder that works with this hardware. For AV1 it is not the default one.
fn find_decoder(id: ff::AVCodecID, hardware: &Hardware) -> *const ff::AVCodec {
    let works = |codec: *const ff::AVCodec| unsafe {
        (*codec).id == id
            && ff::av_codec_is_decoder(codec) != 0
            && (0..)
                .map_while(|i| ff::avcodec_get_hw_config(codec, i).as_ref())
                .any(|config| {
                    let shared = ff::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32;
                    config.device_type == hardware.kind && config.methods & shared != 0
                })
    };
    let mut place = null_mut();
    std::iter::from_fn(|| Some(unsafe { ff::av_codec_iterate(&mut place) }))
        .take_while(|codec| !codec.is_null())
        .find(|codec| works(*codec))
        .unwrap_or(null())
}

impl Codec {
    fn open(stream: &Stream, hardware: Option<Hardware>) -> Result<Self, Error> {
        let id = unsafe { (*stream.parameters).codec_id };
        let decoder = match &hardware {
            Some(hardware) => find_decoder(id, hardware),
            None => unsafe { ff::avcodec_find_decoder(id) },
        };
        if decoder.is_null() {
            check(ff::MEDIUM_NO_DECODER, "find a decoder")?;
        }
        unsafe {
            let codec = Self {
                context: allocated(ff::avcodec_alloc_context3(decoder))?,
                name: hardware.as_ref().map_or("software", |h| h.name),
                hardware,
            };
            let context = &mut *codec.context;
            check(
                ff::avcodec_parameters_to_context(context, stream.parameters),
                "set up the decoder",
            )?;
            if let Some(hardware) = &codec.hardware {
                context.hw_device_ctx = allocated(ff::av_buffer_ref(hardware.device.0))?;
                context.opaque = hardware.format as usize as *mut c_void;
                context.get_format = Some(pick_format);
                context.extra_hw_frames = FRAMES_IN_USE;
            } else {
                context.thread_count = 0; // One per processor.
            }
            check(
                ff::avcodec_open2(context, decoder, null_mut()),
                "open the decoder",
            )?;
            Ok(codec)
        }
    }

    fn send(&mut self, packet: Option<&Packet>) -> Result<(), Error> {
        let packet = packet.map_or(null(), |p| p.0 as *const _);
        check(
            unsafe { ff::avcodec_send_packet(self.context, packet) },
            "decode",
        )
        .map(drop)
    }

    fn receive(&mut self) -> Result<Received, Error> {
        let raw = Raw::new()?;
        match unsafe { ff::avcodec_receive_frame(self.context, raw.0) } {
            ff::MEDIUM_AGAIN => Ok(Received::NeedsPacket),
            ff::MEDIUM_END => Ok(Received::End),
            code => check(code, "decode").map(|_| Received::Picture(raw)),
        }
    }
}

impl Drop for Codec {
    fn drop(&mut self) {
        unsafe { ff::avcodec_free_context(&mut self.context) };
    }
}
