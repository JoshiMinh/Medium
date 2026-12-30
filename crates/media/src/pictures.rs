// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Pictures that are stored like a video, such as AVIF.

use std::path::Path;

use crate::error::Error;
use crate::ff;
use crate::frame::Frame;
use crate::input::{Input, PictureStream};
use crate::video::{Output, VideoDecoder};

/// Red, green, blue and opacity in rows from the top.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// How many seconds it stays, if the file says so.
    pub duration: f64,
}

struct Track {
    stream: usize,
    time_unit: f64,
    decoder: VideoDecoder,
}

impl Track {
    fn new(input: &Input, stream: &PictureStream) -> Result<Self, Error> {
        let details = input.stream(stream.index)?;
        Ok(Self {
            stream: stream.index,
            time_unit: details.time_unit,
            decoder: VideoDecoder::software(details)?,
        })
    }
}

/// The pictures of a file, one after the other.
pub struct Pictures {
    input: Input,
    /// The colours, and the opacity if the file has any.
    tracks: Vec<Track>,
    pub width: u32,
    pub height: u32,
    /// How the camera was held, as the Exif standard numbers it.
    pub orientation: u8,
    /// Whether more than one follows.
    pub is_moving: bool,
}

impl Pictures {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let mut input = Input::open_header(path)?;
        let error = |action| Error {
            action,
            code: ff::MEDIUM_INVALID_DATA,
        };
        if input.has_tiles() {
            return Err(error("join the tiles of this picture"));
        }
        let mut streams = input.pictures();
        // A moving picture also has a still one, for programs that can't show it moving.
        let is_moving = streams.iter().any(|stream| stream.is_moving);
        streams.retain(|stream| stream.is_moving == is_moving);
        let colours = streams.first().ok_or(error("find a picture"))?;
        // Any other stream can be a small preview.
        let is_opacity = |other: &&PictureStream| {
            other.is_grey && (other.width, other.height) == (colours.width, colours.height)
        };
        let opacity = streams[1..].iter().find(is_opacity);
        let tracks = [Some(colours), opacity].into_iter().flatten();
        let tracks = tracks.map(|stream| Track::new(&input, stream));
        let tracks = tracks.collect::<Result<Vec<_>, _>>()?;
        input.select(&tracks.iter().map(|t| t.stream).collect::<Vec<_>>());
        Ok(Self {
            input,
            tracks,
            width: colours.width,
            height: colours.height,
            orientation: colours.orientation,
            is_moving,
        })
    }

    /// Returns nothing after the last one.
    pub fn next_picture(&mut self) -> Result<Option<Picture>, Error> {
        let Some(frame) = self.decode(0)? else {
            return Ok(None);
        };
        let mut picture = Picture {
            width: frame.layout.width,
            height: frame.layout.height,
            pixels: frame.rgba()?,
            duration: frame.duration_units() * self.tracks[0].time_unit,
        };
        if self.tracks.len() > 1
            && let Some(opacity) = self.decode(1)?
            && (opacity.layout.width, opacity.layout.height) == (picture.width, picture.height)
        {
            let opacity = opacity.rgba()?;
            let pixels = picture.pixels.as_chunks_mut::<4>().0.iter_mut();
            for (pixel, opacity) in pixels.zip(opacity.as_chunks::<4>().0) {
                pixel[3] = opacity[0];
            }
        }
        Ok(Some(picture))
    }

    fn decode(&mut self, track: usize) -> Result<Option<Frame>, Error> {
        loop {
            match self.tracks[track].decoder.decode()? {
                Output::Frame(frame) => return Ok(Some(frame)),
                Output::End => return Ok(None),
                Output::NeedsPacket => match self.input.read()? {
                    Some(packet) => {
                        let stream = packet.stream();
                        let track = self.tracks.iter_mut().find(|t| t.stream == stream);
                        if let Some(track) = track {
                            track.decoder.push(Some(packet));
                        }
                    }
                    None => {
                        for track in &mut self.tracks {
                            track.decoder.push(None);
                        }
                    }
                },
            }
        }
    }
}
