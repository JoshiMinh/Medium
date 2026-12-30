// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The picture formats that need more than handing the file to `image`: cursors, DDS textures,
//! PCX, JPEG 2000, and pictures with linear light (OpenEXR and Radiance HDR).

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use image::codecs::ico::IcoDecoder;
use image::codecs::tga::TgaDecoder;
use image::error::{DecodingError, ImageFormatHint, LimitError, LimitErrorKind};
use image::{DynamicImage, ImageDecoder, ImageError, ImageResult, RgbImage, RgbaImage};
use image_dds::ddsfile::{D3DFormat, Dds};

use crate::{Image, MOST_MEMORY, check_size, finish, limited, still};

// As the format registry names them.
pub const CURSOR: &str = "image/x-win-bitmap";
pub const DDS: &str = "image/vnd-ms.dds";
pub const EXR: &str = "image/x-exr";
pub const HDR: &str = "image/vnd.radiance";
pub const JPEG_2000: &str = "image/jp2";
pub const PCX: &str = "image/vnd.zbrush.pcx";
pub const PNM: &str = "image/x-portable-anymap";
pub const QOI: &str = "image/qoi";
pub const TGA: &str = "image/x-tga";

fn damaged(problem: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> ImageError {
    ImageError::Decoding(DecodingError::new(ImageFormatHint::Unknown, problem))
}

/// Width and height of the formats that `image` can't tell by the content of the file.
pub fn dimensions(mime: &str, path: &Path) -> Option<Option<(u32, u32)>> {
    let file = || Some(BufReader::new(File::open(path).ok()?));
    Some(match mime {
        CURSOR => file().and_then(|file| Some(cursor(file).ok()?.dimensions())),
        TGA => file().and_then(|file| Some(TgaDecoder::new(file).ok()?.dimensions())),
        PCX => file().and_then(|file| {
            let (width, height) = pcx::Reader::new(file).ok()?.dimensions();
            Some((width.into(), height.into()))
        }),
        DDS => file().and_then(|mut file| {
            // The height comes before the width, after the magic number and two other fields.
            let mut head = [0; 20];
            file.read_exact(&mut head).ok()?;
            let number = |at: usize| Some(u32::from_le_bytes(head[at..at + 4].try_into().ok()?));
            head.starts_with(b"DDS ")
                .then_some((number(16)?, number(12)?))
        }),
        JPEG_2000 => file().and_then(|file| {
            let data = whole(file).ok()?;
            let image = hayro_jpeg2000::Image::new(&data, &Default::default()).ok()?;
            Some((image.width(), image.height()))
        }),
        _ => return None,
    })
}

/// All of a file, for decoders that can't read it piece by piece.
fn whole(file: impl Read) -> ImageResult<Vec<u8>> {
    let mut data = Vec::new();
    file.take(MOST_MEMORY + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MOST_MEMORY {
        let kind = LimitErrorKind::InsufficientMemory;
        return Err(ImageError::Limits(LimitError::from_kind(kind)));
    }
    Ok(data)
}

/// The largest picture of a cursor, as an icon that holds only this one. A cursor is an icon that
/// notes its hot spot where an icon notes its colour depth, and `image` would choose by that.
pub fn cursor(mut file: impl Read + Seek) -> ImageResult<IcoDecoder<Cursor<Vec<u8>>>> {
    let mut head = [0; 6];
    file.read_exact(&mut head)?;
    let [0, 0, 2, 0, low, high] = head else {
        return Err(damaged("this is not a cursor"));
    };
    let mut entries = Vec::new();
    for _ in 0..u16::from_le_bytes([low, high]) {
        let mut entry = [0; 16];
        file.read_exact(&mut entry)?;
        entries.push(entry);
    }
    let number = |entry: &[u8; 16], at: usize| {
        u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]])
    };
    // 0 stands for 256.
    let side = |length: u8| if length == 0 { 256 } else { u32::from(length) };
    let mut best: Option<((u32, u16), [u8; 16])> = None;
    for entry in entries {
        // The colour depth, from the picture itself. One stored as PNG has 32 bits.
        let mut start = [0; 16];
        file.seek(SeekFrom::Start(number(&entry, 12).into()))?;
        file.read_exact(&mut start)?;
        let depth = match start.starts_with(b"\x89PNG") {
            true => 32,
            false => u16::from_le_bytes([start[14], start[15]]),
        };
        let score = (side(entry[0]) * side(entry[1]), depth);
        if best.is_none_or(|(most, _)| score > most) {
            best = Some((score, entry));
        }
    }
    let (_, entry) = best.ok_or_else(|| damaged("the cursor holds no picture"))?;
    let mut data = Vec::new();
    file.seek(SeekFrom::Start(number(&entry, 12).into()))?;
    file.take(number(&entry, 8).into()).read_to_end(&mut data)?;
    // An icon of one picture, which starts after the 22 bytes of heading and entry.
    let mut icon = vec![0, 0, 1, 0, 1, 0];
    icon.extend(&entry[..4]);
    icon.extend([0; 4]);
    icon.extend((data.len() as u32).to_le_bytes());
    icon.extend(22u32.to_le_bytes());
    icon.extend(data);
    IcoDecoder::new(Cursor::new(icon))
}

/// The first and largest picture of a texture: of a cube one side, of a volume one slice.
pub fn dds(file: impl Read) -> ImageResult<Image> {
    let dds = Dds::read(&whole(file)?[..]).map_err(damaged)?;
    let (width, height) = (dds.get_width(), dds.get_height());
    check_size(width, height, 4)?;
    // Like the common A8R8G8B8, but its fourth byte means nothing. image_dds doesn't know it.
    let is_opaque = dds.get_d3d_format() == Some(D3DFormat::X8R8G8B8);
    let mut surface = match is_opaque {
        true => image_dds::Surface {
            width,
            height,
            depth: 1,
            layers: 1,
            mipmaps: 1,
            image_format: image_dds::ImageFormat::Bgra8Unorm,
            data: &dds.data[..],
        },
        false => image_dds::Surface::from_dds(&dds).map_err(damaged)?,
    };
    (surface.depth, surface.layers, surface.mipmaps) = (1, 1, 1);
    let decoded = surface.decode_layers_mipmaps_rgba8(0..1, 0..1);
    let mut image = decoded.map_err(damaged)?.into_image().map_err(damaged)?;
    if is_opaque {
        image.pixels_mut().for_each(|pixel| pixel.0[3] = 255);
    }
    Ok(finish(image))
}

pub fn pcx(file: impl Read + Seek) -> ImageResult<Image> {
    let mut reader = pcx::Reader::new(file)?;
    let (width, height) = reader.dimensions();
    let (width, height) = (u32::from(width), u32::from(height));
    check_size(width, height, 4)?;
    let mut pixels = vec![0; width as usize * height as usize * 3];
    reader.read_rgb_pixels(&mut pixels)?;
    let image = RgbImage::from_raw(width, height, pixels);
    let image = image.ok_or_else(|| damaged("the picture is incomplete"))?;
    Ok(finish(DynamicImage::from(image).into_rgba8()))
}

/// Both the boxed form (jp2) and the bare code stream (j2k).
pub fn jpeg_2000(file: impl Read) -> ImageResult<Image> {
    let data = whole(file)?;
    let image = hayro_jpeg2000::Image::new(&data, &Default::default()).map_err(damaged)?;
    // Each channel is decoded as floating point numbers, with about as much again to work in.
    let channels = image.color_space().num_channels() as u64 + u64::from(image.has_alpha());
    check_size(image.width(), image.height(), channels * 8)?;
    still(image)
}

/// A picture whose numbers are amounts of light, which screens don't take. What is brighter than
/// white stays white; tone mapping comes with HDR output.
///
/// `is_multiplied` says that the colours are already multiplied by the opacity, as in OpenEXR.
pub fn linear(decoder: impl ImageDecoder, is_multiplied: bool) -> ImageResult<Image> {
    let decoder = limited(decoder)?;
    let (width, height) = decoder.dimensions();
    check_size(width, height, decoder.color_type().bytes_per_pixel().into())?;
    let light = DynamicImage::from_decoder(decoder)?.into_rgba32f();
    // How sRGB codes an amount of light, as a table: the formula is slow for millions of pixels.
    let table: Vec<u8> = (0..=u16::MAX)
        .map(|step| {
            let amount = f32::from(step) / f32::from(u16::MAX);
            let coded = match amount <= 0.003_130_8 {
                true => amount * 12.92,
                false => 1.055 * amount.powf(1.0 / 2.4) - 0.055,
            };
            (coded * 255.0).round() as u8
        })
        .collect();
    let mut image = RgbaImage::new(width, height);
    for (to, from) in image.pixels_mut().zip(light.pixels()) {
        let [red, green, blue, opacity] = from.0;
        // What is not a number becomes 0 in these conversions.
        let opacity = opacity.clamp(0.0, 1.0);
        let divided_by = match is_multiplied && opacity > 0.0 {
            true => opacity,
            false => 1.0,
        };
        let code = |value: f32| {
            let amount = (value / divided_by).clamp(0.0, 1.0);
            table[(amount * f32::from(u16::MAX)) as usize]
        };
        let opacity = (opacity * 255.0).round() as u8;
        to.0 = [code(red), code(green), code(blue), opacity];
    }
    Ok(finish(image))
}
