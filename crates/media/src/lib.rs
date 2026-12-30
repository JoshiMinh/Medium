// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Reading and decoding media files. The only crate that touches FFmpeg.

// C enums are signed on Windows and unsigned elsewhere, so a cast needed there looks useless here.
#![allow(clippy::unnecessary_cast)]

mod about;
mod audio;
mod captions;
mod codec;
mod copy;
mod details;
mod encode;
mod error;
mod frame;
mod gpu;
mod input;
mod pictures;
mod reader;
mod shots;
mod subtitles;
mod tone;
mod video;
mod waveform;

pub use about::AboutStream;
pub use audio::{AudioDecoder, Samples, Sound};
pub use captions::CaptionDecoder;
pub use copy::{Copied, Cut, Keep, copy};
pub use details::StreamDetails;
pub use encode::{Encoding, convert};
pub use error::Error;
pub use frame::{Chroma, Frame, Layout, Matrix, Pixels, Plane, Transfer};
pub use gpu::{GpuDevice, GpuTexture, check_libraries};
pub use input::{Input, Packet, Size, Stream};
pub use pictures::{Picture, Pictures};
pub use reader::{Message, Reader, Seek};
pub use shots::{Shot, Shots};
pub use subtitles::{Event, Progress, SubtitleReader};
pub use video::{Output, VideoDecoder};
pub use waveform::waveform;

#[allow(warnings, clippy::all)]
mod ff {
    include!(concat!(env!("OUT_DIR"), "/ff.rs"));
}
