// Copyright © 2026 StackBase Inc. All rights reserved.

//! Reads the subtitles inside a video, and files with drawn subtitles.
//!
//! Opens the file a second time, apart from playback. So a change of subtitles never disturbs the
//! pictures, and after a jump it can look further back for a text that is still visible.

use std::ffi::CStr;
use std::path::Path;

use medium_subtitles::{Content, Cue, Image, Styles};

use crate::codec::Codec;
use crate::error::Error;
use crate::ff;
use crate::input::{Input, Stream};

/// How long a text stays if the file doesn't say, in seconds.
const USUAL: f64 = 5.0;

/// Subtitles inside a file.
#[derive(Clone, Debug, PartialEq)]
pub struct SubtitleStream {
    pub index: usize,
    /// Such as `eng`. Can be empty.
    pub language: String,
    pub title: String,
    /// The file asks to show them.
    pub is_wanted: bool,
}

/// What was read next.
pub struct Progress {
    /// How far in the video, in seconds.
    pub time: f64,
    /// Whatever is still visible ends here.
    pub ends_open: bool,
    pub cues: Vec<Cue>,
}

pub struct SubtitleReader {
    input: Input,
    stream: Stream,
    codec: Codec,
    styles: Styles,
}

impl SubtitleReader {
    /// Opens subtitles by the index of their stream. Those in a file of their own, `is_alone`,
    /// have the times of the video, even if the first one comes late.
    pub fn open(path: &Path, index: usize, is_alone: bool) -> Result<Self, Error> {
        let mut input = Input::open(path)?;
        let mut stream = input.stream(index)?;
        if is_alone {
            stream.start = 0.0;
        }
        let codec = Codec::open(&stream, None)?;
        // Subtitles can be minutes apart. Packets of something that never pauses show how far
        // reading got, so it can stop in time.
        let steady = match input.audio()? {
            Some(audio) => Some(audio),
            None => input.video()?,
        };
        let steady = steady.map(|stream| stream.index);
        input.select(
            &[Some(index), steady]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
        );
        Ok(Self {
            styles: Styles::read(&codec.subtitle_header()),
            input,
            stream,
            codec,
        })
    }

    /// Continues from a time or somewhat earlier.
    pub fn seek(&mut self, time: f64) -> Result<(), Error> {
        self.codec.flush();
        self.input.seek(time)
    }

    /// Reads on, or returns nothing at the end of the file. Damaged subtitles are skipped.
    pub fn read(&mut self) -> Result<Option<Progress>, Error> {
        let Some(packet) = self.input.read()? else {
            return Ok(None);
        };
        let raw = packet.raw();
        let mut progress = Progress {
            time: self.input.time(&packet).unwrap_or(0.0),
            ends_open: false,
            cues: Vec::new(),
        };
        if packet.stream() != self.stream.index {
            return Ok(Some(progress));
        }
        let unit = self.stream.time_unit;
        progress.time = match raw.pts {
            ff::MEDIUM_NO_TIME => progress.time,
            time => time as f64 * unit - self.stream.start,
        };
        let length = raw.duration.max(0) as f64 * unit;
        let Ok(Some(found)) = self.codec.decode_subtitle(&packet) else {
            return Ok(Some(progress));
        };
        let found = found.get();
        let start = progress.time + found.start_display_time as f64 / 1000.0;
        let is_drawn = found.format == 0;
        let end = match found.end_display_time {
            // Drawn ones stay until something else comes.
            0 | u32::MAX if is_drawn => f64::INFINITY,
            0 | u32::MAX if length > 0.0 => progress.time + length,
            0 | u32::MAX => start + USUAL,
            end => progress.time + end as f64 / 1000.0,
        };
        progress.ends_open = is_drawn;
        progress.cues = (0..found.num_rects as usize)
            .filter_map(|i| unsafe { self.content(&**found.rects.add(i)) })
            .map(|content| Cue::new(start, end, content))
            .collect();
        Ok(Some(progress))
    }

    /// # Safety
    /// The rectangle must come from FFmpeg.
    unsafe fn content(&self, rect: &ff::AVSubtitleRect) -> Option<Content> {
        if !rect.ass.is_null() {
            let event = unsafe { CStr::from_ptr(rect.ass) }.to_string_lossy();
            let text = self.styles.embedded(&event);
            return (!text.spans.is_empty()).then_some(Content::Text(text));
        }
        let (width, height) = (rect.w.max(0) as usize, rect.h.max(0) as usize);
        let is_empty = width == 0 || height == 0;
        if is_empty || rect.data[0].is_null() || rect.data[1].is_null() || rect.linesize[0] < rect.w
        {
            return None;
        }
        let row = |y: usize| unsafe {
            let start = rect.data[0].add(y * rect.linesize[0] as usize);
            std::slice::from_raw_parts(start, width)
        };
        // FFmpeg always reserves room for 256 colours.
        let colors = unsafe { std::slice::from_raw_parts(rect.data[1].cast::<u32>(), 256) };
        let palette = colors.iter().map(|color| {
            let [opacity, red, green, blue] = color.to_be_bytes();
            [red, green, blue, opacity]
        });
        let image = Image {
            x: rect.x.max(0) as u32,
            y: rect.y.max(0) as u32,
            width: rect.w as u32,
            height: rect.h as u32,
            canvas: self.codec.canvas(),
            pixels: (0..height).flat_map(row).copied().collect(),
            palette: palette.collect(),
        };
        let has_pixels = image
            .pixels
            .iter()
            .any(|p| image.palette[*p as usize][3] > 0);
        has_pixels.then_some(Content::Image(image))
    }
}

impl Input {
    /// The subtitles that this file contains and FFmpeg can read.
    pub fn subtitles(&self) -> Vec<SubtitleStream> {
        let describe = |index| unsafe {
            let stream = &*self.source(index);
            let parameters = &*stream.codecpar;
            let is_readable = parameters.codec_type == ff::AVMEDIA_TYPE_SUBTITLE
                && !ff::avcodec_find_decoder(parameters.codec_id).is_null();
            let detail = |name: &CStr| {
                let entry = ff::av_dict_get(stream.metadata, name.as_ptr(), std::ptr::null(), 0);
                let value = entry.as_ref().map(|entry| CStr::from_ptr(entry.value));
                value.map_or(String::new(), |value| value.to_string_lossy().into_owned())
            };
            let wanted = ff::AV_DISPOSITION_DEFAULT | ff::AV_DISPOSITION_FORCED;
            is_readable.then(|| SubtitleStream {
                index,
                language: detail(c"language"),
                title: detail(c"title"),
                is_wanted: stream.disposition & wanted as i32 != 0,
            })
        };
        (0..self.count()).filter_map(describe).collect()
    }
}
