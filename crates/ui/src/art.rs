// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What the page of a song shows of its file.

use std::cell::Cell;
use std::rc::Rc;

use slint::{ModelRc, VecModel};

use crate::generated::Main;

/// How many bars a waveform has.
pub const WAVE_PARTS: usize = 120;

/// The cover, the tags and the waveform of a song. They are found one after another, so anything
/// can be missing.
#[derive(Debug, Default)]
pub struct Art {
    /// Not zero, and another whenever something here changes.
    pub number: u64,
    /// Width, height, and red, green, blue and opacity in rows from the top.
    pub cover: Option<(u32, u32, Vec<u8>)>,
    pub artist: String,
    /// Such as the album, the year and the format.
    pub about: String,
    /// From 0 to 1. Empty while it isn't known.
    pub wave: Vec<f32>,
}

impl PartialEq for Art {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}

#[derive(Default)]
pub struct Shown(Cell<Option<u64>>);

impl Shown {
    pub fn show(&self, main: &Main, art: Option<&Art>) {
        let number = art.map_or(0, |art| art.number);
        if self.0.replace(Some(number)) == Some(number) {
            return;
        }
        let nothing = Art::default();
        let art = art.unwrap_or(&nothing);
        let cover = art.cover.as_ref().map(|(width, height, pixels)| {
            slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
                pixels, *width, *height,
            ))
        });
        main.set_cover(cover.unwrap_or_default());
        main.set_artist(art.artist.as_str().into());
        main.set_about(art.about.as_str().into());
        let wave = match art.wave.is_empty() {
            true => vec![0.0; WAVE_PARTS],
            false => art.wave.clone(),
        };
        main.set_wave(ModelRc::from(Rc::new(VecModel::from(wave))));
    }
}
