// Copyright © 2026 StackBase Inc. All rights reserved.

//! One FFmpeg decoder, for pictures or sound.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use crate::error::{Error, allocated, check};
use crate::ff;
use crate::frame::Raw;
use crate::gpu::Hardware;
use crate::input::{Packet, Stream};

/// The pictures held outside the decoder: waiting, on screen, and still being drawn.
const FRAMES_IN_USE: i32 = 6;

pub(crate) enum Received {
    /// A picture, or a piece of sound.
    Picture(Raw),
    NeedsPacket,
    End,
}

/// One open FFmpeg decoder.
pub(crate) struct Codec {
    context: *mut ff::AVCodecContext,
    pub name: &'static str,
    pub hardware: Option<Hardware>,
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
    pub fn open(stream: &Stream, hardware: Option<Hardware>) -> Result<Self, Error> {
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
            // Without it, sound that a file says to skip shifts the rest.
            context.pkt_timebase = stream.time_base;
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

    pub fn send(&mut self, packet: Option<&Packet>) -> Result<(), Error> {
        let packet = packet.map_or(null(), |p| p.0 as *const _);
        check(
            unsafe { ff::avcodec_send_packet(self.context, packet) },
            "decode",
        )
        .map(drop)
    }

    pub fn receive(&mut self) -> Result<Received, Error> {
        let raw = Raw::new()?;
        match unsafe { ff::avcodec_receive_frame(self.context, raw.0) } {
            ff::MEDIUM_AGAIN => Ok(Received::NeedsPacket),
            ff::MEDIUM_END => Ok(Received::End),
            code => check(code, "decode").map(|_| Received::Picture(raw)),
        }
    }

    /// Forgets everything, for a jump to another place in the file.
    pub fn flush(&mut self) {
        unsafe { ff::avcodec_flush_buffers(self.context) };
    }
}

impl Drop for Codec {
    fn drop(&mut self) {
        unsafe { ff::avcodec_free_context(&mut self.context) };
    }
}
