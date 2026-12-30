// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What the page of a song shows of its file.

use std::cell::Cell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::generated::{Look, Main};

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
        let tint = art.cover.as_ref().and_then(|(_, _, pixels)| tint(pixels));
        main.global::<Look>().set_artwork(match tint {
            Some([red, green, blue]) => slint::Color::from_rgb_u8(red, green, blue),
            None => slint::Color::default(),
        });
        main.set_artist(art.artist.as_str().into());
        main.set_about(art.about.as_str().into());
        let wave = match art.wave.is_empty() {
            true => vec![0.0; WAVE_PARTS],
            false => art.wave.clone(),
        };
        main.set_wave(ModelRc::from(Rc::new(VecModel::from(wave))));
    }
}

/// The colour that a cover is mostly seen as, made bright enough to glow. Colourful parts count
/// more than grey ones. None for a cover that is all but black.
fn tint(pixels: &[u8]) -> Option<[u8; 3]> {
    let (mut sum, mut weights) = ([0.0f32; 3], 0.0f32);
    // A few thousand pixels say as much as all of them.
    let step = (pixels.len() / 4 / 4096).max(1) * 4;
    for pixel in pixels.chunks(step).filter(|pixel| pixel.len() >= 4) {
        let colour = [pixel[0], pixel[1], pixel[2]].map(f32::from);
        let spread =
            colour.into_iter().fold(0.0, f32::max) - colour.into_iter().fold(255.0, f32::min);
        let weight = (spread * spread / 65025.0 + 0.02) * f32::from(pixel[3]) / 255.0;
        for (sum, part) in sum.iter_mut().zip(colour) {
            *sum += part * weight;
        }
        weights += weight;
    }
    if weights == 0.0 {
        return None;
    }
    let colour = sum.map(|part| part / weights);
    let largest = colour.into_iter().fold(0.0, f32::max);
    (largest >= 24.0).then(|| colour.map(|part| (part * 210.0 / largest).round() as u8))
}

#[cfg(test)]
mod tests {
    use super::tint;

    #[test]
    fn a_cover_gives_its_colourful_part() {
        let red_on_grey = [[90, 90, 90, 255], [120, 10, 10, 255]].concat();
        let [red, green, blue] = tint(&red_on_grey).unwrap();
        assert_eq!(red, 210);
        assert!(green < 90 && blue < 90);
        assert_eq!(tint(&[3, 3, 3, 255]), None);
        assert_eq!(tint(&[]), None);
    }
}
