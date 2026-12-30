// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Changes pictures and saves them in another format. Writes only to the file that it is given.
//!
//! The camera's notes about a picture, such as the place, are not copied. Its colour profile is.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::metadata::Orientation;
use image::{
    Delay, DynamicImage, Frame, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
    RgbaImage,
};

/// How good a JPEG is if nobody says.
pub const USUAL_QUALITY: u8 = 90;

/// The largest side of an icon.
const LARGEST_ICON: u32 = 256;

/// A change to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// The part with this corner and size, in pixels.
    Crop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// The largest part in the middle with these proportions.
    CropTo {
        width: u32,
        height: u32,
    },
    /// Degrees to the right: 90, 180 or 270.
    Rotate(u32),
    FlipHorizontal,
    FlipVertical,
    /// The other side follows from the proportions.
    Width(u32),
    Height(u32),
    /// The longer side is at most this.
    Largest(u32),
    Adjust(Adjustments),
}

/// Changes to the colours, each from -100 to 100. At 0, nothing changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjustments {
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
}

/// What a picture can be saved as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Output {
    Jpeg,
    Png,
    /// Without loss.
    Webp,
    Tiff,
    Bmp,
    Ico,
}

impl Output {
    pub fn of(path: &Path) -> Result<Self, String> {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        Ok(match extension.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => Self::Jpeg,
            "png" => Self::Png,
            "webp" => Self::Webp,
            "tif" | "tiff" => Self::Tiff,
            "bmp" => Self::Bmp,
            "ico" => Self::Ico,
            _ => return Err("save as jpg, png, webp, tif, bmp or ico".into()),
        })
    }
}

/// A picture that is being changed.
#[derive(Clone)]
pub struct Picture {
    image: DynamicImage,
    /// The colour profile.
    profile: Option<Vec<u8>>,
}

impl Picture {
    /// Opens a still picture, upright.
    pub fn open(path: &Path) -> Result<Self, String> {
        let reader = File::open(path)
            .map(BufReader::new)
            .and_then(|file| ImageReader::new(file).with_guessed_format())
            .map_err(|e| e.to_string())?;
        match reader.format() {
            Some(
                format @ (ImageFormat::Jpeg
                | ImageFormat::Png
                | ImageFormat::WebP
                | ImageFormat::Tiff
                | ImageFormat::Bmp
                | ImageFormat::Ico
                | ImageFormat::Gif),
            ) => {
                let may_move = matches!(
                    format,
                    ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif
                );
                if may_move && medium_images::Images::open(path)?.is_moving() {
                    return Err("moving pictures can't be edited yet".into());
                }
                Self::read(reader).map_err(|e| e.to_string())
            }
            // The other formats that the app shows, such as SVG and JPEG XL.
            _ => Self::shown(path),
        }
    }

    fn read(mut reader: ImageReader<BufReader<File>>) -> image::ImageResult<Self> {
        let mut limits = Limits::default();
        limits.max_alloc = Some(medium_images::MOST_MEMORY);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let orientation = decoder.orientation().ok();
        let profile = decoder.icc_profile().ok().flatten();
        let mut image = DynamicImage::from_decoder(decoder)?;
        if let Some(orientation) = orientation {
            image.apply_orientation(orientation);
        }
        Ok(Self { image, profile })
    }

    /// The picture as the app shows it.
    fn shown(path: &Path) -> Result<Self, String> {
        let mut images = medium_images::Images::open(path)?;
        if images.is_moving() {
            return Err("moving pictures can't be edited yet".into());
        }
        let (shown, _) = images.next_image()?.ok_or("there is no picture")?;
        let mut pixels = shown.pixels;
        // Its colours are multiplied by the opacity, which files don't expect.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let opacity = u32::from(pixel[3]);
            if opacity > 0 && opacity < 255 {
                for value in &mut pixel[..3] {
                    *value = ((u32::from(*value) * 255 + opacity / 2) / opacity).min(255) as u8;
                }
            }
        }
        let image = RgbaImage::from_raw(shown.width, shown.height, pixels);
        Ok(Self {
            image: image.ok_or("the picture is incomplete")?.into(),
            profile: None,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.image.width(), self.image.height())
    }

    /// A copy at most `side` wide and high, to try changes on quickly.
    pub fn smaller(&self, side: u32) -> Self {
        let (width, height) = self.size();
        let image = if width.max(height) > side {
            self.image.thumbnail(side, side)
        } else {
            self.image.clone()
        };
        Self {
            image,
            profile: self.profile.clone(),
        }
    }

    /// A copy to look at, at most `side` wide and high: red, green, blue and opacity in rows.
    pub fn preview(&self, side: u32) -> (u32, u32, Vec<u8>) {
        let smaller = self.smaller(side).image.into_rgba8();
        (smaller.width(), smaller.height(), smaller.into_raw())
    }

    /// The picture as a PNG file in memory, for the clipboard.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut data = Vec::new();
        let mut encoder = image::codecs::png::PngEncoder::new(&mut data);
        if let Some(profile) = &self.profile {
            let _ = encoder.set_icc_profile(profile.clone());
        }
        let pixels: DynamicImage = match self.image.color().has_alpha() {
            true => self.image.to_rgba8().into(),
            false => self.image.to_rgb8().into(),
        };
        pixels
            .write_with_encoder(encoder)
            .map_err(|e| e.to_string())?;
        Ok(data)
    }

    /// Contrast goes around the middle grey, then everything gets lighter or darker, and then
    /// colours move away from their grey. Opacity stays.
    fn adjust(&mut self, by: Adjustments) {
        if by == Adjustments::default() {
            return;
        }
        let part = |value: i32| value.clamp(-100, 100) as f32 / 100.0;
        let (brightness, contrast) = (part(by.brightness) / 2.0, 1.0 + part(by.contrast));
        let saturation = 1.0 + part(by.saturation);
        let kind = self.image.color();
        let mut image = self.image.to_rgba32f();
        for pixel in image.pixels_mut() {
            let [red, green, blue, opacity] = pixel.0;
            let light = |value: f32| (value - 0.5) * contrast + 0.5 + brightness;
            let colour = [red, green, blue].map(light);
            let grey = 0.2126 * colour[0] + 0.7152 * colour[1] + 0.0722 * colour[2];
            let [red, green, blue] =
                colour.map(|value| (grey + (value - grey) * saturation).clamp(0.0, 1.0));
            pixel.0 = [red, green, blue, opacity];
        }
        let image = DynamicImage::from(image);
        // The same kind of pixel as before, so that a JPEG or a 16-bit PNG stays one.
        self.image = match (
            kind.has_color(),
            kind.has_alpha(),
            kind.bytes_per_pixel() / kind.channel_count(),
        ) {
            (false, false, 1) if by.saturation == 0 => image.to_luma8().into(),
            (false, false, 2) if by.saturation == 0 => image.to_luma16().into(),
            (_, false, 1) => image.to_rgb8().into(),
            (_, true, 1) => image.to_rgba8().into(),
            (_, false, 2) => image.to_rgb16().into(),
            (_, true, 2) => image.to_rgba16().into(),
            (_, false, _) => image.to_rgb32f().into(),
            (_, true, _) => image,
        };
    }

    pub fn change(&mut self, change: Change) -> Result<(), String> {
        let (width, height) = self.size();
        match change {
            Change::Crop {
                x,
                y,
                width: w,
                height: h,
            } => {
                let inside = |from: u32, length: u32, side| {
                    length > 0 && from.checked_add(length).is_some_and(|end| end <= side)
                };
                if !inside(x, w, width) || !inside(y, h, height) {
                    return Err(format!(
                        "that part is not inside the {width}x{height} picture"
                    ));
                }
                self.image = self.image.crop_imm(x, y, w, h);
            }
            Change::CropTo {
                width: across,
                height: down,
            } => {
                if across == 0 || down == 0 {
                    return Err("both numbers of a ratio must be above zero".into());
                }
                let (w, h) = fitting((width, height), (across, down));
                self.image = self.image.crop_imm((width - w) / 2, (height - h) / 2, w, h);
            }
            Change::Rotate(90) => self.image = self.image.rotate90(),
            Change::Rotate(180) => self.image = self.image.rotate180(),
            Change::Rotate(270) => self.image = self.image.rotate270(),
            Change::Rotate(_) => return Err("turn by 90, 180 or 270 degrees".into()),
            Change::FlipHorizontal => self.image = self.image.fliph(),
            Change::FlipVertical => self.image = self.image.flipv(),
            Change::Adjust(by) => self.adjust(by),
            Change::Width(to) => self.resize(to, scaled(height, to, width))?,
            Change::Height(to) => self.resize(scaled(width, to, height), to)?,
            Change::Largest(to) => {
                if to == 0 {
                    return Err("a picture needs at least one pixel".into());
                }
                let longest = width.max(height);
                if to < longest {
                    self.resize(scaled(width, to, longest), scaled(height, to, longest))?;
                }
            }
        }
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let most = medium_images::LARGEST_SIDE;
        if width == 0 || height == 0 || width > most || height > most {
            return Err(format!("sides must be 1 to {most} pixels"));
        }
        // `resize_exact` of a `DynamicImage` keeps its kind of pixel. See-through pixels have to
        // be multiplied by their opacity first, or their hidden colour bleeds into the edges.
        self.image = match self.image.color().has_alpha() {
            false => self.image.resize_exact(width, height, FilterType::Lanczos3),
            true => {
                let mut image = self.image.to_rgba32f();
                for pixel in image.pixels_mut() {
                    let opacity = pixel.0[3];
                    pixel.0[..3].iter_mut().for_each(|value| *value *= opacity);
                }
                let mut image = imageops::resize(&image, width, height, FilterType::Lanczos3);
                for pixel in image.pixels_mut() {
                    let opacity = pixel.0[3].clamp(0.0, 1.0);
                    if opacity > 0.0 {
                        pixel.0[..3].iter_mut().for_each(|value| *value /= opacity);
                    }
                }
                DynamicImage::from(image).to_rgba8().into()
            }
        };
        Ok(())
    }

    /// Writes the picture. `quality`, 1 to 100, counts only for JPEG.
    pub fn save(&self, file: File, output: Output, quality: u8) -> Result<(), String> {
        let mut file = BufWriter::new(file);
        self.write(&mut file, output, quality)
            .map_err(|e| e.to_string())?;
        let file = file.into_inner().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())
    }

    fn write(
        &self,
        file: &mut BufWriter<File>,
        output: Output,
        quality: u8,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let clear = self.image.color().has_alpha();
        // Every format here takes 8 bits, and JPEG only takes pictures without opacity.
        let pixels = match output {
            Output::Jpeg => on_white(&self.image),
            _ if clear || output == Output::Ico => self.image.to_rgba8().into(),
            _ if self.image.color().channel_count() == 1 && output != Output::Webp => {
                self.image.to_luma8().into()
            }
            _ => self.image.to_rgb8().into(),
        };
        match output {
            Output::Jpeg => {
                let mut encoder = JpegEncoder::new_with_quality(&mut *file, quality.clamp(1, 100));
                if let Some(profile) = &self.profile {
                    let _ = encoder.set_icc_profile(profile.clone());
                }
                encoder.encode_image(&pixels)?;
            }
            Output::Png => {
                let mut encoder = image::codecs::png::PngEncoder::new(&mut *file);
                if let Some(profile) = &self.profile {
                    let _ = encoder.set_icc_profile(profile.clone());
                }
                pixels.write_with_encoder(encoder)?;
            }
            Output::Webp => {
                let mut encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut *file);
                if let Some(profile) = &self.profile {
                    let _ = encoder.set_icc_profile(profile.clone());
                }
                pixels.write_with_encoder(encoder)?;
            }
            Output::Ico => {
                if pixels.width() > LARGEST_ICON || pixels.height() > LARGEST_ICON {
                    return Err("an icon is at most 256 pixels wide and high".into());
                }
                let mut data = std::io::Cursor::new(Vec::new());
                pixels.write_to(&mut data, ImageFormat::Ico)?;
                file.write_all(data.get_ref())?;
            }
            Output::Tiff | Output::Bmp => {
                let format = match output {
                    Output::Tiff => ImageFormat::Tiff,
                    _ => ImageFormat::Bmp,
                };
                let mut data = std::io::Cursor::new(Vec::new());
                pixels.write_to(&mut data, format)?;
                file.write_all(data.get_ref())?;
            }
        }
        file.flush()?;
        Ok(())
    }
}

/// A moving GIF that plays over and over, written one picture at a time.
pub struct Gif {
    encoder: GifEncoder<BufWriter<File>>,
    /// Milliseconds for each picture.
    delay: u32,
}

impl Gif {
    /// GIF counts in hundredths of a second, so `delay`, in milliseconds, is best a multiple of 10.
    pub fn new(file: File, delay: u32) -> Result<Self, String> {
        let mut encoder = GifEncoder::new_with_speed(BufWriter::new(file), 10);
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|e| e.to_string())?;
        Ok(Self { encoder, delay })
    }

    /// Adds a picture: red, green, blue and opacity in rows from the top, turned as the Exif
    /// standard numbers it.
    pub fn add(
        &mut self,
        (width, height): (u32, u32),
        pixels: Vec<u8>,
        orientation: u8,
    ) -> Result<(), String> {
        let (width, height, pixels) = upright((width, height), pixels, orientation)?;
        let image =
            RgbaImage::from_raw(width, height, pixels).ok_or("the picture is incomplete")?;
        let delay = Delay::from_numer_denom_ms(self.delay, 1);
        let frame = Frame::from_parts(image, 0, 0, delay);
        self.encoder.encode_frame(frame).map_err(|e| e.to_string())
    }
}

/// Turns a picture of red, green, blue and opacity so that it stands upright, as the Exif standard
/// numbers how it is stored. Returns its width, height and pixels.
pub fn upright(
    (width, height): (u32, u32),
    pixels: Vec<u8>,
    orientation: u8,
) -> Result<(u32, u32, Vec<u8>), String> {
    let image = RgbaImage::from_raw(width, height, pixels).ok_or("the picture is incomplete")?;
    let mut image = DynamicImage::from(image);
    if let Some(orientation) = Orientation::from_exif(orientation) {
        image.apply_orientation(orientation);
    }
    let (width, height) = (image.width(), image.height());
    Ok((width, height, image.into_rgba8().into_raw()))
}

/// The largest size with the proportions of `ratio` that fits into `size`.
fn fitting((width, height): (u32, u32), (across, down): (u32, u32)) -> (u32, u32) {
    let wide = u64::from(width) * u64::from(down) > u64::from(height) * u64::from(across);
    match wide {
        true => (scaled(across, height, down).min(width), height),
        false => (width, scaled(down, width, across).min(height)),
    }
}

/// `side * to / of`, rounded, and at least 1.
fn scaled(side: u32, to: u32, of: u32) -> u32 {
    let of = u64::from(of.max(1));
    let value = (u64::from(side) * u64::from(to) + of / 2) / of;
    value.clamp(1, u64::from(u32::MAX)) as u32
}

/// JPEG has no see-through pixels. What shows through them is white.
fn on_white(image: &DynamicImage) -> DynamicImage {
    if image.color().channel_count() == 1 {
        return image.to_luma8().into();
    }
    if !image.color().has_alpha() {
        return image.to_rgb8().into();
    }
    let clear = image.to_rgba8();
    let mixed = image::RgbImage::from_fn(clear.width(), clear.height(), |x, y| {
        let [red, green, blue, opacity] = clear.get_pixel(x, y).0;
        let mix = |value: u8| {
            let opacity = u32::from(opacity);
            ((u32::from(value) * opacity + 255 * (255 - opacity) + 127) / 255) as u8
        };
        image::Rgb([mix(red), mix(green), mix(blue)])
    });
    mixed.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Picture {
        Picture {
            image: RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255])).into(),
            profile: None,
        }
    }

    #[test]
    fn changes_give_the_expected_sizes() {
        for (change, size) in [
            (
                Change::CropTo {
                    width: 1,
                    height: 1,
                },
                (30, 30),
            ),
            (
                Change::CropTo {
                    width: 16,
                    height: 9,
                },
                (40, 23),
            ),
            (Change::Rotate(90), (30, 40)),
            (Change::Width(20), (20, 15)),
            (Change::Height(60), (80, 60)),
            (Change::Largest(10), (10, 8)),
            (Change::Largest(100), (40, 30)),
        ] {
            let mut picture = picture(40, 30);
            picture.change(change).unwrap();
            assert_eq!(picture.size(), size, "{change:?}");
        }
        for bad in [
            Change::Crop {
                x: 30,
                y: 0,
                width: 11,
                height: 1,
            },
            Change::Rotate(45),
            Change::Width(0),
        ] {
            assert!(picture(40, 30).change(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn every_output_opens_again() {
        for name in ["a.jpg", "a.png", "a.webp", "a.tif", "a.bmp", "a.ico"] {
            let path =
                std::env::temp_dir().join(format!("medium-edit-{}-{name}", std::process::id()));
            let file = File::create(&path).unwrap();
            let output = Output::of(&path).unwrap();
            picture(8, 6).save(file, output, USUAL_QUALITY).unwrap();
            assert_eq!(Picture::open(&path).unwrap().size(), (8, 6), "{name}");
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn colours_can_be_adjusted() {
        let pixels = RgbaImage::from_raw(1, 1, vec![100, 150, 200, 128]).unwrap();
        let adjusted = |brightness, contrast, saturation| {
            let mut picture = Picture {
                image: pixels.clone().into(),
                profile: None,
            };
            let by = Adjustments {
                brightness,
                contrast,
                saturation,
            };
            picture.change(Change::Adjust(by)).unwrap();
            picture.image.into_rgba8().into_raw()
        };
        assert_eq!(adjusted(0, 0, 0), [100, 150, 200, 128]);
        assert_eq!(adjusted(20, 0, 0), [126, 176, 226, 128]);
        assert_eq!(adjusted(0, -100, 0), [128, 128, 128, 128]);
        let [red, green, blue, _] = adjusted(0, 0, -100)[..] else {
            panic!("one pixel")
        };
        assert!(red == green && green == blue, "{red} {green} {blue}");
    }
}
