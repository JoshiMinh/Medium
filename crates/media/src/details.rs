// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What a file says about the streams that the user can choose from.

use std::ffi::CStr;

use crate::ff;
use crate::input::Input;

/// One of several sound tracks or subtitles in a file.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamDetails {
    pub index: usize,
    /// Such as `eng`. Can be empty.
    pub language: String,
    pub title: String,
    /// The file asks to use it.
    pub is_wanted: bool,
}

impl Input {
    /// Where each chapter starts, in seconds from the start of the file, and its title, which
    /// can be empty.
    pub fn chapters(&self) -> Vec<(f64, String)> {
        let describe = |index| unsafe {
            let chapter = &**(*self.context()).chapters.add(index);
            let unit = f64::from(chapter.time_base.num) / f64::from(chapter.time_base.den);
            let start = chapter.start as f64 * unit - self.first_time();
            let title = entry(chapter.metadata, c"title");
            (start.max(0.0), title)
        };
        let count = unsafe { (*self.context()).nb_chapters } as usize;
        let mut chapters: Vec<_> = (0..count).map(describe).collect();
        chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
        chapters
    }

    /// The values of the tags that the caller wants, of the file and then of its sound tracks.
    /// Only the first few, and of a very long one only the start.
    pub fn tags(&self, wanted: impl Fn(&str) -> bool, most_bytes: usize) -> Vec<String> {
        const MOST: usize = 4;
        let mut found = Vec::new();
        // Ogg and Opus keep their tags with the stream.
        let streams = (0..self.count()).filter_map(|index| unsafe {
            let stream = &*self.source(index);
            let kind = (*stream.codecpar).codec_type;
            (kind == ff::AVMEDIA_TYPE_AUDIO).then_some(stream.metadata)
        });
        for dictionary in std::iter::once(unsafe { (*self.context()).metadata }).chain(streams) {
            let mut entry = std::ptr::null();
            while found.len() < MOST {
                entry = unsafe { ff::av_dict_iterate(dictionary, entry) };
                let Some(tag) = (unsafe { entry.as_ref() }) else {
                    break;
                };
                let (name, value) = unsafe { (CStr::from_ptr(tag.key), CStr::from_ptr(tag.value)) };
                if wanted(&name.to_string_lossy()) {
                    let value = value.to_bytes();
                    let value = &value[..value.len().min(most_bytes)];
                    found.push(String::from_utf8_lossy(value).into_owned());
                }
            }
        }
        found
    }

    /// The subtitles that this file contains and FFmpeg can read.
    pub fn subtitles(&self) -> Vec<StreamDetails> {
        self.details(ff::AVMEDIA_TYPE_SUBTITLE)
    }

    /// The sound tracks that this file contains and FFmpeg can read.
    pub fn sounds(&self) -> Vec<StreamDetails> {
        self.details(ff::AVMEDIA_TYPE_AUDIO)
    }

    fn details(&self, kind: ff::AVMediaType) -> Vec<StreamDetails> {
        let describe = |index| unsafe {
            let stream = &*self.source(index);
            let parameters = &*stream.codecpar;
            // Television often announces sound that never comes.
            let is_empty = kind == ff::AVMEDIA_TYPE_AUDIO && parameters.sample_rate <= 0;
            let is_readable = parameters.codec_type == kind
                && !is_empty
                && !ff::avcodec_find_decoder(parameters.codec_id).is_null();
            let detail = |name| detail(stream, name);
            let wanted = ff::AV_DISPOSITION_DEFAULT | ff::AV_DISPOSITION_FORCED;
            is_readable.then(|| StreamDetails {
                index,
                language: detail(c"language"),
                title: detail(c"title"),
                is_wanted: stream.disposition & wanted as i32 != 0,
            })
        };
        (0..self.count()).filter_map(describe).collect()
    }

    /// The fonts that this file brings for its subtitles, with the names of their files.
    pub(crate) fn fonts(&self) -> Vec<(String, &[u8])> {
        let find = |index| unsafe {
            let stream = &*self.source(index);
            let parameters = &*stream.codecpar;
            let name = detail(stream, c"filename");
            let is_font = parameters.codec_type == ff::AVMEDIA_TYPE_ATTACHMENT
                && (detail(stream, c"mimetype").contains("font") || has_name_of_font(&name));
            let length = usize::try_from(parameters.extradata_size).unwrap_or(0);
            if !is_font || length == 0 || parameters.extradata.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(parameters.extradata, length);
            Some((name, data))
        };
        (0..self.count()).filter_map(find).collect()
    }
}

fn has_name_of_font(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or_default();
    ["ttf", "otf", "ttc", "otc"]
        .iter()
        .any(|font| font.eq_ignore_ascii_case(end))
}

/// What the file says about a stream. Empty if it says nothing.
///
/// # Safety
/// The stream must come from FFmpeg.
unsafe fn detail(stream: &ff::AVStream, name: &CStr) -> String {
    unsafe { entry(stream.metadata, name) }
}

/// # Safety
/// The dictionary must come from FFmpeg.
unsafe fn entry(dictionary: *const ff::AVDictionary, name: &CStr) -> String {
    unsafe {
        let entry = ff::av_dict_get(dictionary, name.as_ptr(), std::ptr::null(), 0);
        let value = entry.as_ref().map(|entry| CStr::from_ptr(entry.value));
        value.map_or(String::new(), |value| value.to_string_lossy().into_owned())
    }
}
