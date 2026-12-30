// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Where a picture lies in the window: fitted, or enlarged and moved, and turned. The renderer and
//! the interface both ask here, so what is drawn and what is written about it agree.

/// The most a picture can be enlarged.
const MOST: f64 = 32.0;

/// The width of each of two pictures side by side in a window, with a thin black line between.
pub fn half_width(window: u32) -> u32 {
    (window.saturating_sub(2) / 2).max(1)
}

/// The size of a picture as its file means it, and how it may be shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: f64,
    pub height: f64,
    /// Whether it is enlarged to fit the window.
    pub can_grow: bool,
}

impl Shape {
    /// Small images are not enlarged by themselves, because that only makes them blurry.
    pub fn image(width: u32, height: u32) -> Self {
        Self {
            width: width.into(),
            height: height.into(),
            can_grow: false,
        }
    }
}

/// A picture and the window that shows it, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub shape: Shape,
    pub window: (u32, u32),
}

/// How the user looks at a picture. The usual one shows all of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    /// Window pixels for each pixel of the picture. Without one, the picture fits the window.
    scale: Option<f64>,
    /// The point of the turned picture in the middle of the window. Both parts go from 0 to 1.
    centre: [f64; 2],
    /// Quarter turns clockwise, from 0 to 3.
    turns: u8,
}

impl Default for Lens {
    fn default() -> Self {
        Self {
            scale: None,
            centre: [0.5; 2],
            turns: 0,
        }
    }
}

impl Lens {
    /// Width and height of the picture after turning.
    pub fn size(&self, room: &Room) -> [f64; 2] {
        let Shape { width, height, .. } = room.shape;
        match self.turns % 2 {
            0 => [width, height],
            _ => [height, width],
        }
    }

    /// The scale at which the whole picture is visible.
    fn fit(&self, room: &Room) -> f64 {
        let [width, height] = self.size(room);
        let (across, down) = (room.window.0 as f64 / width, room.window.1 as f64 / height);
        let scale = across.min(down);
        match room.shape.can_grow {
            true => scale,
            false => scale.min(1.0),
        }
    }

    /// Window pixels for each pixel of the picture.
    pub fn scale(&self, room: &Room) -> f64 {
        let fit = self.fit(room);
        self.scale.map_or(fit, |scale| scale.max(fit))
    }

    /// Whether the whole picture is visible.
    pub fn fits(&self, room: &Room) -> bool {
        self.scale(room) <= self.fit(room)
    }

    /// The place of the scale on a line from fitted, 0, to the largest, 1. Each doubling takes the
    /// same way.
    pub fn part(&self, room: &Room) -> f64 {
        let fit = self.fit(room);
        (self.scale(room) / fit).ln() / (MOST.max(fit) / fit).ln()
    }

    /// Goes to a place on that line.
    pub fn zoom_to_part(&mut self, room: &Room, part: f64) {
        let fit = self.fit(room);
        self.zoom_to(room, fit * (MOST.max(fit) / fit).powf(part), None);
    }

    /// Changes the scale. The point of the picture at this place in the window stays there, or the
    /// one in the middle.
    pub fn zoom_to(&mut self, room: &Room, scale: f64, at: Option<[f64; 2]>) {
        let (fit, old, size) = (self.fit(room), self.scale(room), self.size(room));
        let new = scale.clamp(fit, MOST.max(fit));
        let window = [room.window.0 as f64, room.window.1 as f64];
        let centre = self.middle(room);
        for i in 0..2 {
            let away = at.map_or(0.0, |at| at[i] - window[i] / 2.0);
            self.centre[i] = centre[i] + (away / old - away / new) / size[i];
        }
        // Steps in and out again don't end at exactly the same number.
        self.scale = (new > fit * 1.000001).then_some(new);
        self.centre = self.middle(room);
    }

    /// Enlarges by a factor, or reduces if it is below 1. Stops at full size on the way.
    pub fn zoom_by(&mut self, room: &Room, factor: f64, at: Option<[f64; 2]>) {
        let old = self.scale(room);
        let new = old * factor;
        let passes_full_size = (old < 1.0 && new > 1.0) || (old > 1.0 && new < 1.0);
        self.zoom_to(room, if passes_full_size { 1.0 } else { new }, at);
    }

    /// Moves the picture by window pixels, as far as it goes.
    pub fn move_by(&mut self, room: &Room, way: [f64; 2]) {
        let (scale, size, centre) = (self.scale(room), self.size(room), self.middle(room));
        self.centre = [0, 1].map(|i| centre[i] - way[i] / scale / size[i]);
        self.centre = self.middle(room);
    }

    /// Turns by quarters clockwise. The same point stays in the middle.
    pub fn turn(&mut self, quarters: u8) {
        for _ in 0..quarters % 4 {
            let [x, y] = self.centre;
            self.centre = [1.0 - y, x];
        }
        self.turns = (self.turns + quarters) % 4;
    }

    /// Whether a part of the picture is outside the window.
    pub fn can_move(&self, room: &Room) -> bool {
        let [_, _, width, height] = self.area(room);
        width > room.window.0 as f64 || height > room.window.1 as f64
    }

    /// The point of the turned picture in the middle of the window, so that no space is wasted
    /// beside the picture. Both parts go from 0 to 1.
    pub fn middle(&self, room: &Room) -> [f64; 2] {
        let (scale, size) = (self.scale(room), self.size(room));
        let window = [room.window.0 as f64, room.window.1 as f64];
        [0, 1].map(|i| {
            let half = window[i] / (2.0 * scale * size[i]);
            match half < 0.5 {
                true => self.centre[i].clamp(half, 1.0 - half),
                false => 0.5,
            }
        })
    }

    /// Left, top, width and height of the picture in the window, in whole pixels. At full size,
    /// each pixel of the picture is exactly one of the window.
    pub fn area(&self, room: &Room) -> [f64; 4] {
        let (scale, size, centre) = (self.scale(room), self.size(room), self.middle(room));
        let window = [room.window.0 as f64, room.window.1 as f64];
        let length = size.map(|side| (side * scale).round().max(1.0));
        let start = [0, 1].map(|i| match length[i] > window[i] {
            true => (window[i] / 2.0 - centre[i] * length[i])
                .round()
                .clamp(window[i] - length[i], 0.0),
            false => ((window[i] - length[i]) / 2.0).floor(),
        });
        [start[0], start[1], length[0], length[1]]
    }

    /// The place in the window, in whole pixels, of something that lies on the picture. Its own
    /// place is given in parts of the picture: left, top, width and height.
    pub(crate) fn place(&self, room: &Room, part: [f64; 4]) -> [f32; 4] {
        let [left, top, width, height] = self.area(room);
        let place = [
            left + part[0] * width,
            top + part[1] * height,
            (part[2] * width).max(1.0),
            (part[3] * height).max(1.0),
        ];
        place.map(|v| v.round() as f32)
    }

    /// The visible part of the picture.
    pub(crate) fn cut(&self, room: &Room, orientation: Orientation) -> Cut {
        let area = self.area(room);
        let window = [room.window.0 as f64, room.window.1 as f64];
        let (mut target, mut from, mut to) = ([0.0; 4], [0.0; 2], [0.0; 2]);
        for i in 0..2 {
            let (start, length) = (area[i], area[i + 2]);
            let (first, last) = (start.max(0.0), (start + length).min(window[i]));
            (target[i], target[i + 2]) = (first as f32, (last - first) as f32);
            (from[i], to[i]) = ((first - start) / length, (last - start) / length);
        }
        let stored = |at| orientation.stored(turned_back(at, self.turns));
        let start = stored(from);
        let way = |to: [f64; 2]| {
            let end = stored(to);
            [end[0] - start[0], end[1] - start[1]].map(|v| v as f32)
        };
        Cut {
            target,
            across: way([to[0], from[1]]),
            down: way([from[0], to[1]]),
            start: start.map(|v| v as f32),
        }
    }
}

/// Which part of the stored picture goes where. The stored picture goes from 0 to 1 both ways.
#[derive(Debug, PartialEq)]
pub(crate) struct Cut {
    /// Left, top, width and height in the window.
    pub target: [f32; 4],
    /// What belongs at the top left of the target.
    pub start: [f32; 2],
    /// The way in the stored picture from there to the top right.
    pub across: [f32; 2],
    /// The way to the bottom left.
    pub down: [f32; 2],
}

/// Where a point of a picture was before it was turned by quarters clockwise.
fn turned_back(mut at: [f64; 2], turns: u8) -> [f64; 2] {
    for _ in 0..turns {
        at = [at[1], 1.0 - at[0]];
    }
    at
}

/// How a stored picture must be turned before anyone sees it: mirrored first, then turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Orientation {
    mirrored: bool,
    turns: u8,
}

impl Orientation {
    pub const NONE: Self = Self::from_exif(1);

    /// Reads the number that the Exif standard gives it.
    pub const fn from_exif(number: u8) -> Self {
        let (mirrored, turns) = match number {
            2 => (true, 0),
            3 => (false, 2),
            4 => (true, 2),
            5 => (true, 3),
            6 => (false, 1),
            7 => (true, 1),
            8 => (false, 3),
            _ => (false, 0),
        };
        Self { mirrored, turns }
    }

    /// Whether width and height change places.
    pub fn swaps_sides(self) -> bool {
        self.turns % 2 == 1
    }

    /// Where a visible point is stored.
    fn stored(self, at: [f64; 2]) -> [f64; 2] {
        let [x, y] = turned_back(at, self.turns);
        [if self.mirrored { 1.0 - x } else { x }, y]
    }
}

#[cfg(test)]
mod tests {
    use medium_images::Image;

    use super::*;

    const WINDOW: (u32, u32) = (1000, 500);

    fn room(width: u32, height: u32) -> Room {
        Room {
            shape: Shape::image(width, height),
            window: WINDOW,
        }
    }

    /// The place in the picture, in its pixels, of a place in the window.
    fn point(lens: &Lens, room: &Room, at: [f64; 2]) -> [f64; 2] {
        let area = lens.area(room);
        let size = lens.size(room);
        [0, 1].map(|i| (at[i] - area[i]) / area[i + 2] * size[i])
    }

    #[test]
    fn pictures_keep_their_shape() {
        let area = |width, height, can_grow, window| {
            let shape = Shape {
                width,
                height,
                can_grow,
            };
            Lens::default().area(&Room { shape, window })
        };
        let video = |window| area(1920.0, 1080.0, true, window);
        assert_eq!(video((1280, 720)), [0.0, 0.0, 1280.0, 720.0]);
        assert_eq!(video((1000, 720)), [0.0, 78.0, 1000.0, 563.0]);
        assert_eq!(video((1920, 600)), [426.0, 0.0, 1067.0, 600.0]);
        assert_eq!(video((3840, 2160)), [0.0, 0.0, 3840.0, 2160.0]);
        // DVD video stores wide pictures in narrow pixels.
        let dvd = area(720.0 * 64.0 / 45.0, 576.0, true, (1024, 576));
        assert_eq!(dvd, [0.0, 0.0, 1024.0, 576.0]);
        // A one pixel window must not panic.
        assert_eq!(video((1, 1)), [0.0, 0.0, 1.0, 1.0]);
        let icon = |window| area(100.0, 50.0, false, window);
        assert_eq!(icon((200, 200)), [50.0, 75.0, 100.0, 50.0]);
        assert_eq!(icon((50, 200)), [0.0, 87.0, 50.0, 25.0]);
    }

    #[test]
    fn the_point_under_the_pointer_stays() {
        // While a picture is narrower than the window, it stays centred. This one never is.
        let room = room(6000, 3000);
        let mut lens = Lens::default();
        let at = [687.5, 200.0];
        let before = point(&lens, &room, at);
        for factor in [1.25, 1.25, 3.0, 2.0, 0.8, 0.9] {
            lens.zoom_by(&room, factor, Some(at));
            let after = point(&lens, &room, at);
            let scale = lens.scale(&room);
            for i in 0..2 {
                assert!((after[i] - before[i]).abs() <= 1.0 / scale, "{after:?}");
            }
        }
        assert!(lens.can_move(&room) && !lens.fits(&room));
    }

    #[test]
    fn the_scale_has_limits_and_stops_at_full_size() {
        let room = room(6000, 4000);
        let mut lens = Lens::default();
        assert_eq!((lens.scale(&room), lens.part(&room)), (0.125, 0.0));
        lens.zoom_by(&room, 0.5, None);
        assert_eq!(lens, Lens::default());
        for steps in 1..20 {
            (0..steps).for_each(|_| lens.zoom_by(&room, 1.25, None));
            (0..steps).for_each(|_| lens.zoom_by(&room, 1.0 / 1.25, None));
            assert!(lens.fits(&room) && lens.scale.is_none(), "{steps}");
        }
        for (factor, scale) in [(6.0, 0.75), (1.5, 1.0), (1.5, 1.5), (0.5, 1.0), (0.5, 0.5)] {
            lens.zoom_by(&room, factor, None);
            assert_eq!(lens.scale(&room), scale);
        }
        lens.zoom_to(&room, 1000.0, None);
        assert_eq!((lens.scale(&room), lens.part(&room)), (MOST, 1.0));
        // The line of the slider has both ends, and the way back is the same.
        for part in [0.0, 0.3, 1.0] {
            lens.zoom_to_part(&room, part);
            assert!((lens.part(&room) - part).abs() < 1e-9);
        }
        lens.zoom_to(&room, 0.0, None);
        assert!(lens.fits(&room) && !lens.can_move(&room));
    }

    #[test]
    fn a_picture_moves_only_as_far_as_it_goes() {
        let room = room(6000, 4000);
        let mut lens = Lens::default();
        lens.move_by(&room, [50.0, 50.0]);
        assert_eq!(lens, Lens::default(), "all of it is visible");
        lens.zoom_to(&room, 1.0, None);
        assert_eq!(lens.area(&room), [-2500.0, -1750.0, 6000.0, 4000.0]);
        lens.move_by(&room, [100.0, -30.0]);
        assert_eq!(lens.area(&room), [-2400.0, -1780.0, 6000.0, 4000.0]);
        lens.move_by(&room, [1e9, -1e9]);
        assert_eq!(lens.area(&room), [0.0, -3500.0, 6000.0, 4000.0]);
        // It moves back at once, not only after the way it could not go.
        lens.move_by(&room, [-10.0, 10.0]);
        assert_eq!(lens.area(&room), [-10.0, -3490.0, 6000.0, 4000.0]);
    }

    #[test]
    fn a_larger_window_shows_more() {
        let small = room(2000, 1000);
        let mut lens = Lens::default();
        lens.zoom_to(&small, 0.75, None);
        lens.move_by(&small, [1e9, 0.0]);
        let large = Room {
            window: (3000, 1500),
            ..small
        };
        assert!(lens.fits(&large));
        assert_eq!(lens.area(&large), [500.0, 250.0, 2000.0, 1000.0]);
    }

    #[test]
    fn turning_keeps_the_middle_and_four_turns_change_nothing() {
        let room = room(6000, 4000);
        let mut lens = Lens::default();
        lens.zoom_to(&room, 1.0, None);
        lens.move_by(&room, [1000.0, 500.0]);
        let start = lens;
        lens.turn(1);
        assert_eq!(lens.size(&room), [4000.0, 6000.0]);
        let cut = lens.cut(&room, Orientation::NONE);
        let expected = start.cut(&room, Orientation::NONE);
        let middle = |cut: &Cut| [0, 1].map(|i| cut.start[i] + (cut.across[i] + cut.down[i]) / 2.0);
        let (found, expected) = (middle(&cut), middle(&expected));
        assert!((0..2).all(|i| (found[i] - expected[i]).abs() < 1e-3));
        lens.turn(3);
        assert_eq!(lens.turns, 0);
        assert!((0..2).all(|i| (lens.centre[i] - start.centre[i]).abs() < 1e-9));
    }

    /// The image library turns the same way when it loads a photo.
    #[test]
    fn every_orientation_matches_that_of_photos() {
        let (width, height) = (3, 2);
        let pixels: Vec<u8> = (0..6).flat_map(|i| [i, 0, 0, 255]).collect();
        for number in 1..=8 {
            let expected = Image::new(width, height, pixels.clone(), number).unwrap();
            let orientation = Orientation::from_exif(number);
            let is_upright = expected.width == width;
            assert_eq!(orientation.swaps_sides(), !is_upright, "{number}");
            for (i, pixel) in expected.pixels.chunks(4).enumerate() {
                let (x, y) = (i as u32 % expected.width, i as u32 / expected.width);
                let part = |at: u32, length: u32| (at as f64 + 0.5) / length as f64;
                let at = [part(x, expected.width), part(y, expected.height)];
                let [x, y] = orientation.stored(at);
                let (x, y) = ((x * 3.0) as usize, (y * 2.0) as usize);
                assert_eq!(pixels[(y * 3 + x) * 4], pixel[0], "{number}");
            }
        }
    }

    #[test]
    fn only_the_visible_part_is_drawn() {
        let room = room(4000, 1000);
        let mut lens = Lens::default();
        lens.zoom_to(&room, 1.0, None);
        let cut = lens.cut(&room, Orientation::NONE);
        let expected = Cut {
            target: [0.0, 0.0, 1000.0, 500.0],
            start: [0.375, 0.25],
            across: [0.25, 0.0],
            down: [0.0, 0.5],
        };
        assert_eq!(cut, expected);
        // Clockwise, so the left edge comes to the top.
        lens = Lens::default();
        lens.turn(1);
        let cut = lens.cut(&room, Orientation::NONE);
        assert_eq!(cut.target, [437.0, 0.0, 125.0, 500.0]);
        assert_eq!(
            (cut.start, cut.across, cut.down),
            ([0.0, 1.0], [0.0, -1.0], [1.0, 0.0])
        );
    }
}
