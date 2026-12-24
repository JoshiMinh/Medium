// Copyright © 2026 StackBase Inc. All rights reserved.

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
            let detail = |name: &CStr| {
                let entry = ff::av_dict_get(stream.metadata, name.as_ptr(), std::ptr::null(), 0);
                let value = entry.as_ref().map(|entry| CStr::from_ptr(entry.value));
                value.map_or(String::new(), |value| value.to_string_lossy().into_owned())
            };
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
}
