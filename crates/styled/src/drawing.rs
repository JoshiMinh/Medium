// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Puts the pieces that libass draws together to one image.

/// One colour in some place.
pub struct Piece<'a> {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    /// Bytes from one row of `coverage` to the next.
    pub stride: usize,
    /// How much each pixel is covered.
    pub coverage: &'a [u8],
    /// Red, green, blue and opacity.
    pub color: [u8; 4],
}

/// What lies over the picture at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// Its place on the picture.
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Red, green, blue and opacity of each pixel. The colours are already multiplied by it.
    pub pixels: Vec<u8>,
}

/// The part of a piece that is on the picture: left, top, right and bottom.
fn visible(piece: &Piece, (width, height): (u32, u32)) -> Option<[usize; 4]> {
    let side = |start: i32, length: usize, most: u32| {
        let end = (i64::from(start) + length as i64).clamp(0, most.into());
        (i64::from(start.max(0)).min(end) as usize, end as usize)
    };
    let (left, right) = side(piece.x, piece.width, width);
    let (top, bottom) = side(piece.y, piece.height, height);
    let is_empty = left == right || top == bottom || piece.color[3] == 0;
    (!is_empty).then_some([left, top, right, bottom])
}

/// Lays each piece over the ones before it. Returns nothing if there is nothing to see.
pub fn join(pieces: &[Piece], size: (u32, u32)) -> Option<Drawing> {
    let places = pieces.iter().filter_map(|piece| visible(piece, size));
    let [left, top, right, bottom] = places.reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })?;
    let (width, height) = (right - left, bottom - top);
    let mut pixels = vec![0; width * height * 4];
    for piece in pieces {
        let Some([from, first, to, last]) = visible(piece, size) else {
            continue;
        };
        let [red, green, blue, opacity] = piece.color;
        let color = [red, green, blue, 255].map(u32::from);
        for y in first..last {
            let start = (y as i64 - i64::from(piece.y)) as usize * piece.stride;
            let start = start + (from as i64 - i64::from(piece.x)) as usize;
            let coverage = &piece.coverage[start..start + to - from];
            let at = ((y - top) * width + from - left) * 4;
            let (row, _) = pixels[at..].as_chunks_mut::<4>();
            for (pixel, covered) in row.iter_mut().zip(coverage) {
                if *covered == 0 {
                    continue;
                }
                let part = divide(u32::from(*covered) * u32::from(opacity));
                for (value, color) in pixel.iter_mut().zip(color) {
                    *value = divide(color * part + u32::from(*value) * (255 - part)) as u8;
                }
            }
        }
    }
    Some(Drawing {
        x: left as u32,
        y: top as u32,
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

/// Divides by 255 and rounds. Exact for everything up to 255 times 255.
fn divide(value: u32) -> u32 {
    let value = value + 128;
    (value + (value >> 8)) >> 8
}
#[cfg(test)]
mod tests {
    use super::*;

    fn piece(x: i32, y: i32, width: usize, coverage: &[u8], color: [u8; 4]) -> Piece<'_> {
        Piece {
            x,
            y,
            width,
            height: coverage.len().div_ceil(width),
            stride: width,
            coverage,
            color,
        }
    }

    #[test]
    fn dividing_is_exact() {
        for value in 0..=255 * 255 {
            assert_eq!(divide(value), (f64::from(value) / 255.0).round() as u32);
        }
    }

    #[test]
    fn later_pieces_lie_over_earlier_ones() {
        let red = piece(10, 20, 2, &[255, 255], [255, 0, 0, 255]);
        let blue = piece(11, 20, 2, &[255, 51], [0, 0, 255, 255]);
        let drawing = join(&[red, blue], (100, 100)).unwrap();
        assert_eq!((drawing.x, drawing.y), (10, 20));
        assert_eq!((drawing.width, drawing.height), (3, 1));
        let expected = [[255, 0, 0, 255], [0, 0, 255, 255], [0, 0, 51, 51]];
        assert_eq!(drawing.pixels, expected.concat());
        // Half of blue over red.
        let red = piece(0, 0, 1, &[255], [255, 0, 0, 255]);
        let blue = piece(0, 0, 1, &[255], [0, 0, 255, 128]);
        let drawing = join(&[red, blue], (1, 1)).unwrap();
        assert_eq!(drawing.pixels, [127, 0, 128, 255]);
    }

    #[test]
    fn what_is_outside_is_cut_off() {
        let coverage: Vec<u8> = (1..=9).collect();
        let white = [255; 4];
        for (x, y, expected) in [
            (-1, -1, &[5, 6, 8, 9][..]),
            (2, 2, &[1, 2, 4, 5]),
            (-2, 1, &[3, 6, 9]),
        ] {
            let drawing = join(&[piece(x, y, 3, &coverage, white)], (4, 4)).unwrap();
            let found: Vec<u8> = drawing.pixels.chunks(4).map(|pixel| pixel[3]).collect();
            assert_eq!(found, expected, "{x}, {y}");
        }
        for (x, y) in [(4, 0), (0, -3), (i32::MIN, 0), (i32::MAX, i32::MAX)] {
            assert_eq!(join(&[piece(x, y, 3, &coverage, white)], (4, 4)), None);
        }
        // Fully transparent, or nothing at all.
        let unseen = piece(0, 0, 3, &coverage, [255, 255, 255, 0]);
        assert_eq!(join(&[unseen], (4, 4)), None);
        assert_eq!(join(&[], (4, 4)), None);
    }
}
