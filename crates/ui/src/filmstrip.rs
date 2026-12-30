// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The strip of pictures below an open one, as Slint needs it.

use std::rc::Rc;
use std::sync::Arc;

use medium_images::Image;
use slint::{Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::generated::{self, Main};

/// The strip lies in this much of the window, counted from the bottom.
pub const STRIP_HEIGHT: f64 = 176.0;

/// The least height of a window that has room for it.
const LEAST_HEIGHT: f64 = 480.0;

/// From one place to the next, and half of the room of the open file. As in filmstrip.slint.
const STEP: f64 = 92.0;
const MIDDLE: f64 = 60.0;

/// The width of a place, of the open one, and the radius of their corners. Also as there.
const WIDE: f64 = 84.0;
const WIDEST: f64 = 108.0;
const CORNER: f64 = 6.0;

/// How many places fit on each side of the middle one in a window of this size. Nothing if the
/// window is too low for a strip.
pub fn strip_reach(width: f64, height: f64) -> Option<usize> {
    // The panel that holds the strip, as in main.slint.
    let margin = if width < 640.0 { 12.0 } else { 24.0 };
    let side = (width - 2.0 * margin).min(872.0) / 2.0 - MIDDLE;
    (height >= LEAST_HEIGHT).then(|| (side / STEP).max(0.0) as usize)
}

/// A place in the strip.
#[derive(Clone, Debug, Default)]
pub struct Tile {
    /// The entry it stands for, counted from 1. 0 for a place without one.
    pub number: usize,
    pub name: String,
    pub picture: Option<Arc<Image>>,
    pub is_current: bool,
    pub is_video: bool,
}

impl PartialEq for Tile {
    /// Pictures are never changed, only replaced, so their pixels need no comparing.
    fn eq(&self, other: &Self) -> bool {
        let is_same = match (&self.picture, &other.picture) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        is_same
            && (self.number, self.is_current, self.is_video)
                == (other.number, other.is_current, other.is_video)
            && self.name == other.name
    }
}

/// What the strip shows now.
#[derive(Default)]
pub struct Strip {
    tiles: Vec<Tile>,
    model: Rc<VecModel<generated::Tile>>,
}

impl Strip {
    pub fn open(main: &Main) -> Self {
        let strip = Self::default();
        main.set_strip(ModelRc::from(strip.model.clone()));
        strip
    }

    pub fn show(&mut self, main: &Main, tiles: &[Tile]) {
        if self.tiles == tiles {
            return;
        }
        if self.tiles.len() == tiles.len() {
            self.follow(tiles);
            for (row, (old, new)) in self.tiles.iter_mut().zip(tiles).enumerate() {
                if old != new {
                    self.model.set_row_data(row, as_slint(new));
                    *old = new.clone();
                }
            }
        } else {
            self.tiles = tiles.to_vec();
            let rows: Vec<_> = tiles.iter().map(as_slint).collect();
            self.model.set_vec(rows);
        }
        let current = tiles.iter().position(|tile| tile.is_current);
        main.set_strip_has_current(current.is_some());
        let middle = (tiles.len() / 2) as i32;
        main.set_strip_current(current.map_or(0, |at| at as i32 - middle));
    }

    /// Moves the rows along when the strip moves, so that what has the keyboard stays with its
    /// file.
    fn follow(&mut self, tiles: &[Tile]) {
        let middle = tiles.len() / 2;
        let number = |tiles: &[Tile]| tiles.get(middle).map_or(0, |tile| tile.number as isize);
        let by = number(tiles) - number(&self.tiles);
        let count = by.unsigned_abs();
        if count >= tiles.len() {
            return;
        }
        for _ in 0..count {
            let (from, to) = match by > 0 {
                true => (0, tiles.len() - 1),
                false => (tiles.len() - 1, 0),
            };
            self.tiles.remove(from);
            self.tiles.insert(to, Tile::default());
            self.model.remove(from);
            self.model.insert(to, as_slint(&Tile::default()));
        }
    }
}

/// Clears what lies outside rounded corners of a picture with premultiplied alpha.
fn round_corners(pixels: &mut [u8], width: usize, height: usize, radius: f64) {
    let radius = radius.min(width.min(height) as f64 / 2.0);
    let reach = radius.ceil() as usize;
    for y in 0..reach {
        for x in 0..reach {
            // How much of the pixel lies inside the curve.
            let (across, down) = (radius - x as f64 - 0.5, radius - y as f64 - 0.5);
            let inside = (radius + 0.5 - across.max(0.0).hypot(down.max(0.0))).clamp(0.0, 1.0);
            if inside == 1.0 {
                continue;
            }
            let (right, bottom) = (width - 1 - x, height - 1 - y);
            for (x, y) in [(x, y), (right, y), (x, bottom), (right, bottom)] {
                for value in &mut pixels[(y * width + x) * 4..][..4] {
                    *value = (f64::from(*value) * inside).round() as u8;
                }
            }
        }
    }
}

fn as_slint(tile: &Tile) -> generated::Tile {
    let is_empty = tile.number == 0;
    let picture = tile.picture.as_ref().map(|image| {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &image.pixels,
            image.width,
            image.height,
        );
        let place = if tile.is_current { WIDEST } else { WIDE };
        let radius = CORNER * f64::from(image.width) / place;
        let (width, height) = (image.width as usize, image.height as usize);
        round_corners(pixels.make_mut_bytes(), width, height, radius);
        slint::Image::from_rgba8_premultiplied(pixels)
    });
    generated::Tile {
        command: match is_empty || tile.is_current {
            true => "".into(),
            false => format!("Play entry={}", tile.number).into(),
        },
        name: tile.name.as_str().into(),
        picture: picture.unwrap_or_default(),
        is_empty,
        is_current: tile.is_current,
        is_video: tile.is_video,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_cleared_and_nothing_else() {
        let (width, height) = (216, 144);
        let mut pixels = vec![200; width * height * 4];
        round_corners(&mut pixels, width, height, 12.0);
        let at = |x: usize, y: usize| pixels[(y * width + x) * 4 + 3];
        for (x, y) in [
            (0, 0),
            (width - 1, 0),
            (0, height - 1),
            (width - 1, height - 1),
        ] {
            assert_eq!(at(x, y), 0, "{x}, {y}");
        }
        for (x, y) in [(12, 0), (0, 12), (4, 4), (108, 72), (width - 1, 72)] {
            assert_eq!(at(x, y), 200, "{x}, {y}");
        }
        // Pictures of any size, also tiny ones.
        for size in 1..6 {
            round_corners(&mut vec![200; size * size * 4], size, size, 12.0);
        }
    }

    #[test]
    fn as_many_places_as_fit() {
        // The mock-up shows eleven at this width.
        assert_eq!(strip_reach(1280.0, 720.0), Some(4));
        assert_eq!(strip_reach(360.0, 480.0), Some(1));
        assert_eq!(strip_reach(100.0, 480.0), Some(0));
        assert_eq!(strip_reach(1280.0, 479.0), None);
    }
}
