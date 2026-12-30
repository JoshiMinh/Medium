// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Still pictures taken out of a video: for the seek bar and for GIF files. Decodes on the CPU,
//! apart from playback.

use std::path::Path;

use crate::input::Input;
use crate::video::{Output, VideoDecoder};

/// Red, green, blue and opacity in rows from the top, as stored: `orientation` says how to turn it.
pub struct Shot {
    /// Seconds from the start of the file.
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// As the Exif standard numbers it. 1 needs no turning.
    pub orientation: u8,
}

pub struct Shots {
    input: Input,
    decoder: VideoDecoder,
    /// The largest width of a shot.
    width: u32,
}

impl Shots {
    /// Shots are at most `width` wide and keep the shape of the picture.
    pub fn open(path: &Path, width: u32) -> Result<Self, String> {
        crate::check_libraries()?;
        let mut input = Input::open(path).map_err(|e| e.to_string())?;
        let stream = input.video().map_err(|e| e.to_string())?;
        let stream = stream.ok_or("there is no video in this file")?;
        input.select(&[stream.index]);
        let decoder = VideoDecoder::software(stream).map_err(|e| e.to_string())?;
        Ok(Self {
            input,
            decoder,
            width: width.max(2),
        })
    }

    /// The cover that a music file brings along, at most `width` wide, or nothing without one.
    pub fn cover(path: &Path, width: u32) -> Result<Option<Shot>, String> {
        crate::check_libraries()?;
        let mut input = Input::open(path).map_err(|e| e.to_string())?;
        let Some(index) = input.attached_picture() else {
            return Ok(None);
        };
        let stream = input.stream(index).map_err(|e| e.to_string())?;
        input.select(&[index]);
        let decoder = VideoDecoder::software(stream).map_err(|e| e.to_string())?;
        let mut shots = Self {
            input,
            decoder,
            width: width.max(2),
        };
        shots.next(f64::NEG_INFINITY)
    }

    /// Goes to the keyframe at or before a time.
    pub fn seek(&mut self, time: f64) -> Result<(), String> {
        self.input.seek(time.max(0.0)).map_err(|e| e.to_string())?;
        self.decoder.flush();
        Ok(())
    }

    /// The next picture, or nothing at the end. Pictures before `from` are decoded but not made.
    pub fn next(&mut self, from: f64) -> Result<Option<Shot>, String> {
        loop {
            match self.decoder.decode().map_err(|e| e.to_string())? {
                Output::Frame(frame) if frame.time < from => {}
                Output::Frame(frame) => {
                    let layout = frame.layout;
                    let shown = f64::from(layout.width) * layout.pixel_shape;
                    let width = self.width.min(shown.round().max(2.0) as u32);
                    let height = f64::from(width) * f64::from(layout.height) / shown;
                    let height = height.round().max(2.0) as u32;
                    let pixels = frame.rgba_at(width, height).map_err(|e| e.to_string())?;
                    return Ok(Some(Shot {
                        time: frame.time,
                        width,
                        height,
                        pixels,
                        orientation: layout.orientation,
                    }));
                }
                Output::End => return Ok(None),
                Output::NeedsPacket => {
                    let packet = self.input.read().map_err(|e| e.to_string())?;
                    self.decoder.push(packet);
                }
            }
        }
    }
}
