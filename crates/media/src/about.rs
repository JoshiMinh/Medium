// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What a file is made of, for someone who wants to know why it plays badly or not at all. The
//! values come from the file, which may be damaged, so anything can be missing.

use std::ffi::{CStr, c_char};

use crate::error::Error;
use crate::ff;
use crate::input::{Input, Stream};

/// What the file says about one stream. Zero or empty if it doesn't.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AboutStream {
    /// Such as "H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10".
    pub codec: String,
    pub profile: String,
    pub bit_rate: u64,
    pub width: u32,
    pub height: u32,
    /// Pictures per second.
    pub frame_rate: f64,
    pub sample_rate: u32,
    pub channels: u32,
    /// Such as "stereo".
    pub layout: String,
}

impl Input {
    /// What kind of file this is, such as "QuickTime / MOV".
    pub fn container(&self) -> String {
        unsafe {
            let format = (*self.context()).iformat.as_ref();
            format.map_or(String::new(), |format| text(format.long_name))
        }
    }

    /// Bits per second of the whole file, or zero.
    pub fn bit_rate(&self) -> u64 {
        u64::try_from(unsafe { (*self.context()).bit_rate }).unwrap_or(0)
    }

    /// What the file says about a stream of it.
    pub fn about(&self, stream: &Stream) -> AboutStream {
        let source = unsafe { &*self.source(stream.index) };
        let parameters = unsafe { &*stream.parameters };
        let whole = |value: i32| u32::try_from(value).unwrap_or(0);
        let rate = [source.avg_frame_rate, source.r_frame_rate]
            .into_iter()
            .find(|rate| rate.num > 0 && rate.den > 0);
        let profile = unsafe {
            text(ff::avcodec_profile_name(
                parameters.codec_id,
                parameters.profile,
            ))
        };
        let is_video = parameters.codec_type == ff::AVMEDIA_TYPE_VIDEO;
        AboutStream {
            codec: stream.codec_name(),
            profile,
            bit_rate: u64::try_from(parameters.bit_rate).unwrap_or(0),
            width: whole(parameters.width),
            height: whole(parameters.height),
            frame_rate: rate
                .filter(|_| is_video)
                .map_or(0.0, |rate| f64::from(rate.num) / f64::from(rate.den)),
            sample_rate: whole(parameters.sample_rate),
            channels: whole(parameters.ch_layout.nb_channels),
            layout: layout(&parameters.ch_layout),
        }
    }
}

impl Stream {
    /// Whether this copy of FFmpeg has any decoder for it.
    pub fn has_decoder(&self) -> bool {
        unsafe { !ff::avcodec_find_decoder((*self.parameters).codec_id).is_null() }
    }

    /// The name of its codec, in full.
    pub fn codec_name(&self) -> String {
        let parameters = unsafe { &*self.parameters };
        let descriptor = unsafe { ff::avcodec_descriptor_get(parameters.codec_id).as_ref() };
        match descriptor {
            Some(descriptor) if !descriptor.long_name.is_null() => unsafe {
                text(descriptor.long_name)
            },
            Some(descriptor) => unsafe { text(descriptor.name) },
            // The tag is often four letters that someone may look up.
            None => match tag(parameters.codec_tag) {
                Some(tag) => format!("an unknown codec ({tag})"),
                None => "an unknown codec".into(),
            },
        }
    }
}

impl Error {
    /// Why a file could not be opened, for someone who doesn't know FFmpeg.
    pub fn in_plain_words(&self) -> String {
        match self.code {
            ff::MEDIUM_INVALID_DATA | ff::MEDIUM_END => {
                "the file is damaged or incomplete, or is not the kind its name says".into()
            }
            ff::MEDIUM_NO_DECODER => "this copy of Medium has no decoder for it".into(),
            _ => self.to_string(),
        }
    }
}

fn tag(tag: u32) -> Option<String> {
    let letters = tag.to_le_bytes();
    let is_readable = tag != 0 && letters.iter().all(|letter| letter.is_ascii_graphic());
    is_readable.then(|| String::from_utf8_lossy(&letters).into_owned())
}

fn layout(layout: &ff::AVChannelLayout) -> String {
    // A layout of unknown order only repeats the number of channels.
    if layout.order == ff::AV_CHANNEL_ORDER_UNSPEC || layout.nb_channels <= 0 {
        return String::new();
    }
    let mut name = [0 as c_char; 64];
    unsafe {
        match ff::av_channel_layout_describe(layout, name.as_mut_ptr(), name.len()) {
            length if length > 0 => text(name.as_ptr()),
            _ => String::new(),
        }
    }
}

/// # Safety
/// The pointer is null or a text of FFmpeg that ends with zero.
unsafe fn text(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}
