// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Opens a file and splits it into packets.

use std::collections::VecDeque;
use std::ffi::CString;
use std::path::Path;
use std::ptr::{null, null_mut};

use crate::error::{Error, allocated, check};
use crate::ff;

/// A piece of compressed data from one stream.
pub struct Packet(pub(crate) *mut ff::AVPacket);

// FFmpeg objects may move between threads, as long as one thread uses them at a time.
unsafe impl Send for Packet {}

impl Packet {
    fn new() -> Result<Self, Error> {
        allocated(unsafe { ff::av_packet_alloc() }).map(Self)
    }

    pub(crate) fn raw(&self) -> &ff::AVPacket {
        unsafe { &*self.0 }
    }

    pub fn stream(&self) -> usize {
        self.raw().stream_index as usize
    }

    pub fn bytes(&self) -> usize {
        self.raw().size as usize
    }

    /// Whether decoding can start here.
    pub fn is_key(&self) -> bool {
        self.raw().flags & ff::AV_PKT_FLAG_KEY as i32 != 0
    }
}

impl Drop for Packet {
    fn drop(&mut self) {
        unsafe { ff::av_packet_free(&mut self.0) };
    }
}

/// What a decoder needs to know about a stream. Stays valid after the file is closed.
pub struct Stream {
    pub index: usize,
    pub(crate) parameters: *mut ff::AVCodecParameters,
    /// Seconds per timestamp unit, as FFmpeg writes it and as a number.
    pub(crate) time_base: ff::AVRational,
    pub(crate) time_unit: f64,
    /// The timestamp in seconds at which the file starts.
    pub(crate) start: f64,
    /// Width of a stored pixel divided by its height.
    pub(crate) pixel_shape: f64,
}

unsafe impl Send for Stream {}

impl Stream {
    pub fn copy(&self) -> Result<Self, Error> {
        // Owns its parameters from the start, so they are freed whatever happens.
        let copy = Self {
            parameters: allocated(unsafe { ff::avcodec_parameters_alloc() })?,
            ..*self
        };
        check(
            unsafe { ff::avcodec_parameters_copy(copy.parameters, self.parameters) },
            "copy the stream details",
        )?;
        Ok(copy)
    }

    /// How large the picture is, if this is video.
    pub fn size(&self) -> Option<Size> {
        let parameters = unsafe { &*self.parameters };
        let positive = |side| u32::try_from(side).ok().filter(|side| *side > 0);
        let (width, height) = (positive(parameters.width)?, positive(parameters.height)?);
        let shown = (f64::from(width) * self.pixel_shape, f64::from(height));
        // From 5 on, width and height change places.
        Some(match self.orientation() {
            0..5 => Size {
                pixels: (width, height),
                shown,
            },
            _ => Size {
                pixels: (height, width),
                shown: (shown.1, shown.0),
            },
        })
    }

    /// Whether these are SubStation subtitles.
    pub(crate) fn is_styled(&self) -> bool {
        unsafe { (*self.parameters).codec_id == ff::AV_CODEC_ID_ASS }
    }

    /// How the camera was held, as the Exif standard numbers it.
    pub(crate) fn orientation(&self) -> u8 {
        orientation(unsafe { &*self.parameters })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { ff::avcodec_parameters_free(&mut self.parameters) };
    }
}

/// Width and height of a video, turned as people should see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub pixels: (u32, u32),
    /// With the right proportions, if the pixels are not square.
    pub shown: (f64, f64),
}

/// A stream of a picture file.
pub(crate) struct PictureStream {
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub is_grey: bool,
    pub is_moving: bool,
    /// How the camera was held, as the Exif standard numbers it.
    pub orientation: u8,
}

/// An open media file.
pub struct Input {
    format: *mut ff::AVFormatContext,
    selected: Vec<usize>,
    /// Packets that `seek` read already.
    ahead: VecDeque<Packet>,
}

unsafe impl Send for Input {}

impl Input {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let input = Self::open_header(path)?;
        check(
            unsafe { ff::avformat_find_stream_info(input.format, null_mut()) },
            "read the streams",
        )?;
        Ok(input)
    }

    /// Knows only what the start of the file says. Finding out more would decode a picture.
    pub(crate) fn open_header(path: &Path) -> Result<Self, Error> {
        // The prefix stops FFmpeg from reading a file name as a web address or a command.
        let address = path
            .to_str()
            .and_then(|path| CString::new(format!("file:{path}")).ok())
            .ok_or(Error {
                action: "read the file name",
                code: ff::MEDIUM_INVALID_DATA,
            })?;
        let mut format = null_mut();
        unsafe {
            check(
                ff::avformat_open_input(&mut format, address.as_ptr(), null(), null_mut()),
                "open the file",
            )?;
        }
        Ok(Self {
            format,
            selected: Vec::new(),
            ahead: VecDeque::new(),
        })
    }

    /// The video stream to play, if there is one. Cover art of music files does not count.
    pub fn video(&self) -> Result<Option<Stream>, Error> {
        self.best(ff::AVMEDIA_TYPE_VIDEO)
    }

    /// The stream that holds a cover, if the file has one.
    pub(crate) fn attached_picture(&self) -> Option<usize> {
        (0..self.count()).find(|&index| {
            let disposition = unsafe { (*self.source(index)).disposition };
            disposition & ff::AV_DISPOSITION_ATTACHED_PIC as i32 != 0
        })
    }

    pub fn audio(&self) -> Result<Option<Stream>, Error> {
        self.best(ff::AVMEDIA_TYPE_AUDIO)
    }

    fn best(&self, kind: ff::AVMediaType) -> Result<Option<Stream>, Error> {
        unsafe {
            let index = ff::av_find_best_stream(self.format, kind, -1, -1, null_mut(), 0);
            if index < 0 {
                return Ok(None);
            }
            let index = index as usize;
            let disposition = (**(*self.format).streams.add(index)).disposition;
            if disposition & ff::AV_DISPOSITION_ATTACHED_PIC as i32 != 0 {
                return Ok(None);
            }
            self.stream(index).map(Some)
        }
    }

    /// A stream by its index, as in `StreamDetails`.
    pub fn stream(&self, index: usize) -> Result<Stream, Error> {
        let stream = self.source(index);
        unsafe {
            let source = &*stream;
            let shape = ff::av_guess_sample_aspect_ratio(self.format, stream, null_mut());
            let borrowed = std::mem::ManuallyDrop::new(Stream {
                index,
                parameters: source.codecpar,
                time_base: source.time_base,
                time_unit: source.time_base.num as f64 / source.time_base.den as f64,
                start: self.start().unwrap_or(0) as f64 / ff::AV_TIME_BASE as f64,
                pixel_shape: if shape.num > 0 && shape.den > 0 {
                    shape.num as f64 / shape.den as f64
                } else {
                    1.0
                },
            });
            borrowed.copy()
        }
    }

    /// FFmpeg's own description of a stream. Lives as long as the file is open.
    pub(crate) fn source(&self, index: usize) -> *mut ff::AVStream {
        assert!(index < self.count());
        unsafe { *(*self.format).streams.add(index) }
    }

    pub(crate) fn count(&self) -> usize {
        unsafe { (*self.format).nb_streams as usize }
    }

    /// Every video stream of a picture file. The main picture comes first.
    pub(crate) fn pictures(&self) -> Vec<PictureStream> {
        let describe = |index| unsafe {
            let source = &*self.source(index);
            let parameters = &*source.codecpar;
            (parameters.codec_type == ff::AVMEDIA_TYPE_VIDEO).then(|| PictureStream {
                index,
                width: parameters.width.max(0) as u32,
                height: parameters.height.max(0) as u32,
                is_grey: is_grey(parameters),
                is_moving: source.nb_frames > 1,
                orientation: orientation(parameters),
            })
        };
        (0..self.count()).filter_map(describe).collect()
    }

    /// Whether several streams form one large picture.
    pub(crate) fn has_tiles(&self) -> bool {
        let is_grid = |i| unsafe {
            (**(*self.format).stream_groups.add(i)).type_ == ff::AV_STREAM_GROUP_PARAMS_TILE_GRID
        };
        (0..unsafe { (*self.format).nb_stream_groups as usize }).any(is_grid)
    }

    /// Skips the packets of all other streams.
    pub fn select(&mut self, streams: &[usize]) {
        self.selected = streams.to_vec();
        unsafe {
            for i in 0..self.count() {
                let used = streams.contains(&i);
                (**(*self.format).streams.add(i)).discard = if used {
                    ff::AVDISCARD_DEFAULT
                } else {
                    ff::AVDISCARD_ALL
                };
            }
        }
    }

    /// The next packet of a selected stream, or nothing at the end of the file.
    pub fn read(&mut self) -> Result<Option<Packet>, Error> {
        match self.ahead.pop_front() {
            Some(packet) => Ok(Some(packet)),
            None => self.read_on(),
        }
    }

    fn read_on(&mut self) -> Result<Option<Packet>, Error> {
        let packet = Packet::new()?;
        loop {
            match unsafe { ff::av_read_frame(self.format, packet.0) } {
                ff::MEDIUM_END => return Ok(None),
                code => check(code, "read the file")?,
            };
            // Packets that FFmpeg read while opening the file can be from any stream.
            if self.selected.contains(&packet.stream()) {
                return Ok(Some(packet));
            }
            unsafe { ff::av_packet_unref(packet.0) };
        }
    }

    /// Goes back to a keyframe at or before a time in seconds, so that decoding from there gives
    /// every picture from that time on.
    pub fn seek(&mut self, time: f64) -> Result<(), Error> {
        let mut back = 0.0;
        while back < time {
            let to = ((time - back) * ff::AV_TIME_BASE as f64) as i64 + self.start().unwrap_or(0);
            if self.go_to(i64::MIN, to, to, 0) {
                let Some(video) = self.selected_video() else {
                    return Ok(());
                };
                // Some formats find any packet, or a keyframe that is too late.
                if self.next_keyframe(video).is_some_and(|key| key <= time) {
                    return Ok(());
                }
            }
            back = f64::max(back * 2.0, 1.0);
        }
        self.rewind()
    }

    fn rewind(&mut self) -> Result<(), Error> {
        let start = self.start().unwrap_or(0);
        let kind = unsafe { (*(*self.format).iformat).flags };
        // These formats have no index, so times are found only roughly. Others need their header.
        let prefers_bytes = kind & ff::AVFMT_TS_DISCONT as i32 != 0;
        let found = (prefers_bytes && self.go_to_first_byte())
            || self.go_to(i64::MIN, start, start, 0)
            // The first keyframe can come after the start.
            || self.go_to(start, start, i64::MAX, 0)
            || self.go_to_first_byte();
        match found {
            true => Ok(()),
            false => Err(Error {
                action: "seek",
                code: ff::MEDIUM_INVALID_DATA,
            }),
        }
    }

    fn go_to_first_byte(&mut self) -> bool {
        self.go_to(0, 0, 0, ff::AVSEEK_FLAG_BYTE as i32)
    }

    /// Returns whether it worked.
    fn go_to(&mut self, least: i64, to: i64, most: i64, flags: i32) -> bool {
        self.ahead.clear();
        // Without a stream, times are in AV_TIME_BASE units.
        unsafe { ff::avformat_seek_file(self.format, -1, least, to, most, flags) >= 0 }
    }

    fn selected_video(&self) -> Option<usize> {
        let is_video = |stream: &usize| unsafe {
            let stream = *(*self.format).streams.add(*stream);
            (*(*stream).codecpar).codec_type == ff::AVMEDIA_TYPE_VIDEO
        };
        self.selected.iter().copied().find(is_video)
    }

    /// Reads up to the next video keyframe and returns its time. The packets wait for `read`,
    /// except video before the keyframe, which can't be decoded.
    fn next_keyframe(&mut self, video: usize) -> Option<f64> {
        while let Ok(Some(packet)) = self.read_on() {
            if packet.stream() != video {
                self.ahead.push_back(packet);
            } else if packet.is_key() {
                let time = self.time(&packet);
                self.ahead.push_back(packet);
                return time;
            }
        }
        None
    }

    /// Seconds from the start of the file.
    pub(crate) fn time(&self, packet: &Packet) -> Option<f64> {
        let raw = packet.raw();
        let stamp = [raw.pts, raw.dts];
        let stamp = stamp.into_iter().find(|t| *t != ff::MEDIUM_NO_TIME)?;
        let unit = unsafe { (**(*self.format).streams.add(packet.stream())).time_base };
        let start = self.start().unwrap_or(0) as f64 / ff::AV_TIME_BASE as f64;
        Some(stamp as f64 * unit.num as f64 / unit.den as f64 - start)
    }

    /// The length of the file in seconds, if it is known.
    /// When a packet of this file is due, in seconds from its start.
    pub(crate) fn time_of(&self, packet: &Packet) -> Option<f64> {
        let raw = packet.raw();
        let stamp = [raw.pts, raw.dts];
        let stamp = stamp.into_iter().find(|t| *t != ff::MEDIUM_NO_TIME)?;
        let base = unsafe { (*self.source(packet.stream())).time_base };
        let unit = f64::from(base.num) / f64::from(base.den.max(1));
        Some(stamp as f64 * unit - self.first_time())
    }

    pub fn duration(&self) -> Option<f64> {
        let duration = unsafe { (*self.format).duration };
        (duration > 0).then(|| duration as f64 / ff::AV_TIME_BASE as f64)
    }

    pub(crate) fn context(&self) -> *mut ff::AVFormatContext {
        self.format
    }

    /// The first timestamp in the file, in seconds.
    pub(crate) fn first_time(&self) -> f64 {
        self.start().unwrap_or(0) as f64 / ff::AV_TIME_BASE as f64
    }

    /// The first timestamp in the file.
    fn start(&self) -> Option<i64> {
        let start = unsafe { (*self.format).start_time };
        (start != ff::MEDIUM_NO_TIME).then_some(start)
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        unsafe { ff::avformat_close_input(&mut self.format) };
    }
}

/// Whether an AV1 stream has no colours.
fn is_grey(parameters: &ff::AVCodecParameters) -> bool {
    // The third byte of its configuration has a bit for that.
    let has_details = parameters.codec_id == ff::AV_CODEC_ID_AV1 && parameters.extradata_size > 2;
    has_details && unsafe { *parameters.extradata.add(2) } & 0x10 != 0
}

/// Reads how to turn a picture before it is shown.
fn orientation(parameters: &ff::AVCodecParameters) -> u8 {
    // Nine numbers, of which the first two rows say where right and down point to.
    let data = unsafe {
        ff::av_packet_side_data_get(
            parameters.coded_side_data,
            parameters.nb_coded_side_data,
            ff::AV_PKT_DATA_DISPLAYMATRIX,
        )
        .as_ref()
    };
    let Some(data) = data.filter(|data| data.size >= 9 * size_of::<i32>()) else {
        return 1;
    };
    let number = |i| unsafe { data.data.cast::<i32>().add(i).read_unaligned() }.signum();
    match [number(0), number(1), number(3), number(4)] {
        [-1, 0, 0, 1] => 2,
        [-1, 0, 0, -1] => 3,
        [1, 0, 0, -1] => 4,
        [0, 1, 1, 0] => 5,
        [0, 1, -1, 0] => 6,
        [0, -1, -1, 0] => 7,
        [0, -1, 1, 0] => 8,
        _ => 1,
    }
}
