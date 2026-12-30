// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Small pictures for the strip below an open one.

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;

use image::codecs::jpeg::JpegDecoder;
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageBuffer, RgbImage, Rgba, imageops};
use jpeg_decoder::{Decoder, PixelFormat};
use medium_core::formats;

use crate::{Image, MOST_MEMORY, SVG, finish, limited, svg};

/// Width and height of a thumbnail in pixels: twice the larger place in the strip.
pub const WIDTH: u32 = 216;
pub const HEIGHT: u32 = 144;

/// Only a picture with more pixels than this takes long enough to decode that it is worth showing
/// by its stored preview, which is soft and may be older than the picture, or decoding it reduced.
const LARGE: u64 = 4_000_000;

/// A preview with a shorter long side is too coarse.
const LEAST_SIDE: u32 = 120;

const JPEG: &str = "image/jpeg";

/// The thumbnail that a camera stored in its picture. Reads only the start of the file, so it
/// costs almost nothing.
pub fn stored(path: &Path) -> Option<Image> {
    let mime = formats::identify_file(path).ok()??.mime;
    (mime == JPEG)
        .then(|| stored_preview(BufReader::new(File::open(path).ok()?)))
        .flatten()
}

/// A thumbnail from a picture that is drawn or decoded smaller than it is, where the format allows
/// that.
pub fn smaller(path: &Path) -> Option<Image> {
    match formats::identify_file(path).ok()??.mime {
        SVG => svg::draw_at(path, 2 * WIDTH).ok().map(|image| fill(&image)),
        JPEG => reduced(BufReader::new(File::open(path).ok()?)),
        _ => None,
    }
}

/// Cuts the middle out of a picture in the shape of a thumbnail and makes it small. A small
/// picture stays as small as it is.
pub fn fill(image: &Image) -> Image {
    fill_to(image, (WIDTH, HEIGHT))
}

/// Like [`fill`], in another shape and size.
pub fn fill_to(image: &Image, (wide, high): (u32, u32)) -> Image {
    let (width, height) = cut((image.width, image.height), (wide, high));
    let whole = ImageBuffer::<Rgba<u8>, &[u8]>::from_raw(image.width, image.height, &image.pixels);
    let whole = whole.expect("an image holds all its pixels");
    let (left, top) = ((image.width - width) / 2, (image.height - height) / 2);
    let middle = imageops::crop_imm(&whole, left, top, width, height);
    let small = imageops::thumbnail(&*middle, width.min(wide), height.min(high));
    Image {
        width: small.width(),
        height: small.height(),
        pixels: small.into_raw(),
    }
}

/// The largest part of a picture that has a shape.
fn cut((width, height): (u32, u32), (across, down): (u32, u32)) -> (u32, u32) {
    let [width, height, across, down] = [width, height, across, down].map(u64::from);
    let (width, height) = match width * down > height * across {
        true => ((height * across / down.max(1)).max(1), height),
        false => (width, (width * down / across.max(1)).max(1)),
    };
    (width as u32, height as u32)
}

/// The preview that cameras store in their pictures. Reads only the start of the file.
fn stored_preview(mut file: impl Read + Seek) -> Option<Image> {
    let Start { exif, size } = read_start(&mut file)?;
    let (width, height) = size;
    if !is_large(size) {
        return None;
    }
    let exif = exif?;
    let (data, orientation) = find_preview(&exif)?;
    let decoder = limited(JpegDecoder::new(Cursor::new(data)).ok()?).ok()?;
    let preview = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    let (across, down) = preview.dimensions();
    // An editor that turned the picture may have left the preview as it was.
    if (across >= down) != (width >= height) {
        return None;
    }
    // Previews often have another shape than the picture, with black bars to make up for it.
    let (across_kept, down_kept) = cut((across, down), size);
    if across_kept.max(down_kept) < LEAST_SIDE {
        return None;
    }
    let (left, top) = ((across - across_kept) / 2, (down - down_kept) / 2);
    let kept = imageops::crop_imm(&preview, left, top, across_kept, down_kept).to_image();
    let mut turned = DynamicImage::from(kept);
    if let Some(orientation) = Orientation::from_exif(orientation) {
        turned.apply_orientation(orientation);
    }
    Some(fill(&finish(turned.into_rgba8())))
}

fn is_large((width, height): (u32, u32)) -> bool {
    u64::from(width) * u64::from(height) > LARGE
}

/// Decodes a large JPEG picture at an eighth, a quarter or half of its size, which is enough for a
/// thumbnail and much faster than the whole. Nothing for the kinds of JPEG that this can't do.
fn reduced(mut file: impl Read + Seek) -> Option<Image> {
    let Start { exif, size } = read_start(&mut file)?;
    if !is_large(size) {
        return None;
    }
    let turn = exif.as_deref().and_then(Orientation::from_exif_chunk);
    let turn = turn.unwrap_or(Orientation::NoTransforms);
    // A camera that was held upright stored a picture that lies on its side.
    let is_sideways = matches!(
        turn,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let (across, down) = match is_sideways {
        true => (HEIGHT, WIDTH),
        false => (WIDTH, HEIGHT),
    };
    file.rewind().ok()?;
    let mut decoder = Decoder::new(file);
    decoder.set_max_decoding_buffer_size(MOST_MEMORY as usize);
    decoder.read_info().ok()?;
    // The smallest size that still covers the thumbnail after its middle is cut out.
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    let part = (f64::from(across) / width).max(f64::from(down) / height);
    let wanted = [width, height].map(|side| (side * part).ceil().min(f64::from(u16::MAX)) as u16);
    decoder.scale(wanted[0], wanted[1]).ok()?;
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (width, height) = (info.width.into(), info.height.into());
    let mut picture = match info.pixel_format {
        PixelFormat::RGB24 => DynamicImage::from(RgbImage::from_raw(width, height, pixels)?),
        PixelFormat::L8 => DynamicImage::from(GrayImage::from_raw(width, height, pixels)?),
        _ => return None,
    };
    picture.apply_orientation(turn);
    Some(fill(&finish(picture.into_rgba8())))
}

/// What the start of a JPEG file says.
pub(crate) struct Start {
    /// What the camera noted, without its heading.
    pub(crate) exif: Option<Vec<u8>>,
    /// Width and height as stored, before turning.
    size: (u32, u32),
}

/// Walks through the parts of a JPEG file up to the one that says how large it is.
pub(crate) fn read_start(file: &mut (impl Read + Seek)) -> Option<Start> {
    let mut start = [0; 2];
    file.read_exact(&mut start).ok()?;
    if start != [0xFF, 0xD8] {
        return None;
    }
    let mut exif = None;
    // Real files have a few dozen parts at most.
    for _ in 0..256 {
        let mut head = [0; 4];
        file.read_exact(&mut head).ok()?;
        let [0xFF, kind, high, low] = head else {
            return None;
        };
        let length = u16::from_be_bytes([high, low]).checked_sub(2)?;
        match kind {
            // The frame, with its size. These three numbers in the range mean something else.
            0xC0..=0xCF if !matches!(kind, 0xC4 | 0xC8 | 0xCC) => {
                let mut frame = [0; 5];
                file.read_exact(&mut frame).ok()?;
                let [_, high, low, wide_high, wide_low] = frame;
                let width = u16::from_be_bytes([wide_high, wide_low]);
                let height = u16::from_be_bytes([high, low]);
                let size = (width.into(), height.into());
                return Some(Start { exif, size });
            }
            // The pixels follow, so there was no frame.
            0xDA => return None,
            0xE1 if exif.is_none() => {
                let mut data = vec![0; length.into()];
                file.read_exact(&mut data).ok()?;
                exif = data.strip_prefix(b"Exif\0\0").map(<[u8]>::to_vec);
            }
            _ => file.seek_relative(length.into()).ok()?,
        }
    }
    None
}

/// Finds the preview in Exif notes, which have the form of a TIFF file, and how the camera was
/// held. They may be damaged in any way.
fn find_preview(notes: &[u8]) -> Option<(&[u8], u8)> {
    let little = match notes.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let bytes = notes.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(match little {
            true => u16::from_le_bytes(bytes),
            false => u16::from_be_bytes(bytes),
        })
    };
    let long = |at: usize| {
        let bytes = notes.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(match little {
            true => u32::from_le_bytes(bytes),
            false => u32::from_be_bytes(bytes),
        })
    };
    // A list has a count, entries of 12 bytes, and the place of the next list.
    let value = |list: usize, tag: u16| {
        let count = usize::from(short(list)?);
        let mut entries = (0..count).map(|i| list + 2 + 12 * i);
        let entry = entries.find(|entry| short(*entry) == Some(tag))?;
        match short(entry + 2)? {
            3 => short(entry + 8).map(u32::from),
            4 => long(entry + 8),
            _ => None,
        }
    };
    // The first list is about the picture, the second about the preview.
    let first = long(4)? as usize;
    let second = long(first.checked_add(2 + 12 * usize::from(short(first)?))?)? as usize;
    if second == 0 {
        return None;
    }
    let start = value(second, 0x0201)? as usize;
    let length = value(second, 0x0202)? as usize;
    let data = notes.get(start..start.checked_add(length)?)?;
    let orientation = value(first, 0x0112).and_then(|turn| u8::try_from(turn).ok());
    Some((data, orientation.unwrap_or(1)))
}

#[cfg(test)]
mod tests {
    use image::Rgb;
    use image::codecs::jpeg::JpegEncoder;
    use test_media::camera::{notes, photo};

    use super::*;

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    fn picture(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> Image {
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let pixels = pixels.flat_map(|(x, y)| {
            let [red, green, blue] = color(x, y);
            [red, green, blue, 255]
        });
        Image {
            width,
            height,
            pixels: pixels.collect(),
        }
    }

    #[track_caller]
    fn assert_pixel(image: &Image, x: u32, y: u32, expected: [u8; 3]) {
        let at = ((y * image.width + x) * 4) as usize;
        let found = &image.pixels[at..at + 3];
        let is_near = |(a, b): (&u8, u8)| a.abs_diff(b) < 40;
        assert!(
            found.iter().zip(expected).all(is_near),
            "{x}, {y}: {found:?}"
        );
    }

    fn jpeg(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let picture = RgbImage::from_fn(width, height, |x, y| Rgb(color(x, y)));
        let mut data = Vec::new();
        picture
            .write_with_encoder(JpegEncoder::new_with_quality(&mut data, 95))
            .unwrap();
        data
    }

    fn preview_of(file: &[u8]) -> Option<Image> {
        stored_preview(Cursor::new(file))
    }

    #[test]
    fn the_middle_of_a_picture_fills_a_thumbnail() {
        // Three parts side by side. The outer ones are mostly cut off.
        let wide = picture(1200, 400, |x, _| match x {
            0..300 => RED,
            300..900 => GREEN,
            _ => BLUE,
        });
        let small = fill(&wide);
        assert_eq!((small.width, small.height), (WIDTH, HEIGHT));
        assert_eq!(small.pixels.len(), (WIDTH * HEIGHT * 4) as usize);
        for x in [2, WIDTH / 2, WIDTH - 3] {
            assert_pixel(&small, x, HEIGHT / 2, GREEN);
        }
        let tall = fill(&picture(400, 1200, |_, y| if y < 600 { RED } else { BLUE }));
        assert_eq!((tall.width, tall.height), (WIDTH, HEIGHT));
        assert_pixel(&tall, 100, 10, RED);
        assert_pixel(&tall, 100, HEIGHT - 10, BLUE);
    }

    #[test]
    fn a_small_picture_is_not_enlarged() {
        let size = |width, height| {
            let small = fill(&picture(width, height, |_, _| RED));
            (small.width, small.height)
        };
        assert_eq!(size(30, 20), (30, 20));
        assert_eq!(size(30, 60), (30, 20));
        assert_eq!(size(1, 1), (1, 1));
        assert_eq!(size(5000, 1), (1, 1));
    }

    #[test]
    fn a_large_camera_picture_shows_its_preview() {
        // Previews of 4 by 3 hold pictures of 3 by 2 between black bars.
        let barred = jpeg(160, 120, |_, y| match y {
            0..7 | 113.. => [0, 0, 0],
            _ => RED,
        });
        for little in [true, false] {
            let small = preview_of(&photo((6000, 4000), 1, &barred, little)).unwrap();
            assert_eq!((small.width, small.height), (159, 106));
            for y in [1, small.height / 2, small.height - 2] {
                assert_pixel(&small, 80, y, RED);
            }
        }
    }

    #[test]
    fn a_preview_is_turned_like_its_picture() {
        let halves = jpeg(160, 106, |x, _| if x < 80 { RED } else { GREEN });
        // Held upright, so the left of what is stored is the top.
        let small = preview_of(&photo((6000, 4000), 6, &halves, true)).unwrap();
        assert!(small.width < 110 && small.height < 75);
        assert_pixel(&small, small.width / 2, 2, RED);
        assert_pixel(&small, small.width / 2, small.height - 3, GREEN);
    }

    #[test]
    fn some_previews_are_not_used() {
        let preview = jpeg(160, 120, |_, _| RED);
        // A small picture is quickly decoded as a whole.
        assert_eq!(preview_of(&photo((1200, 800), 1, &preview, true)), None);
        // Someone turned the picture and left the preview.
        assert_eq!(preview_of(&photo((4000, 6000), 1, &preview, true)), None);
        // Too coarse.
        let tiny = jpeg(64, 48, |_, _| RED);
        assert_eq!(preview_of(&photo((6000, 4000), 1, &tiny, true)), None);
        // Not a JPEG file at all, and one without notes.
        assert_eq!(preview_of(b"not a picture"), None);
        assert_eq!(preview_of(&jpeg(2600, 1800, |_, _| RED)), None);
    }

    #[test]
    fn damaged_previews_do_not_end_the_program() {
        let good = photo((6000, 4000), 6, &jpeg(160, 120, |_, _| RED), true);
        assert!(preview_of(&good).is_some());
        for length in 0..good.len().min(200) {
            preview_of(&good[..length]);
        }
        // Each byte of the notes and lists, turned into each of a few values.
        for at in 0..100 {
            for value in [0, 1, 0x7F, 0xFF] {
                let mut damaged = good.clone();
                damaged[at] = value;
                preview_of(&damaged);
            }
        }
    }

    #[test]
    fn a_large_picture_without_a_preview_is_decoded_reduced() {
        let halves = jpeg(2600, 1800, |x, _| if x < 1300 { RED } else { GREEN });
        let reduced_from = |data: &[u8]| reduced(Cursor::new(data));
        let small = reduced_from(&halves).unwrap();
        assert_eq!((small.width, small.height), (WIDTH, HEIGHT));
        assert_pixel(&small, 10, HEIGHT / 2, RED);
        assert_pixel(&small, WIDTH - 10, HEIGHT / 2, GREEN);
        // Held upright, so the left of what is stored is the top.
        let upright = [&halves[..2], &notes(6, &[], true), &halves[2..]].concat();
        let small = reduced_from(&upright).unwrap();
        assert_eq!((small.width, small.height), (WIDTH, HEIGHT));
        assert_pixel(&small, WIDTH / 2, 10, RED);
        assert_pixel(&small, WIDTH / 2, HEIGHT - 10, GREEN);
        // A small picture is decoded as a whole, and a cut off one too.
        assert_eq!(reduced_from(&jpeg(1200, 800, |_, _| RED)), None);
        assert_eq!(reduced_from(&halves[..halves.len() / 2]), None);
    }
}
