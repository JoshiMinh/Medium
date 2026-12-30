// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Decodes pictures, moving ones too.

pub mod details;
mod extended;
mod svg;
pub mod thumbnail;

pub use svg::draw_data as draw_svg;

use std::fs::File;
use std::io::BufReader;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use image::codecs::bmp::BmpDecoder;
use image::codecs::gif::GifDecoder;
use image::codecs::hdr::HdrDecoder;
use image::codecs::ico::IcoDecoder;
use image::codecs::jpeg::JpegDecoder;
use image::codecs::openexr::OpenExrDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::pnm::PnmDecoder;
use image::codecs::qoi::QoiDecoder;
use image::codecs::tga::TgaDecoder;
use image::codecs::tiff::TiffDecoder;
use image::codecs::webp::WebPDecoder;
use image::error::{LimitError, LimitErrorKind};
use image::metadata::{LoopCount, Orientation};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageError, ImageReader};
use image::{ImageResult, Limits, RgbaImage, imageops};
use jxl_image_rs_integration::JxlDecoder;
use medium_core::formats;

/// The most memory one decoder may ask for. Small damaged files can claim to be huge.
pub const MOST_MEMORY: u64 = 2 << 30;

/// Formats that need their own decoder, as the format registry names them.
const SVG: &str = "image/svg+xml";
const JXL: &str = "image/jxl";

/// The largest width and height that every supported GPU can hold. Larger pictures are reduced.
pub const LARGEST_SIDE: u32 = 16384;

/// Many moving pictures ask for no delay, but were made when viewers used this instead.
const USUAL_DELAY: f64 = 0.1;
const SHORTEST_DELAY: f64 = 0.011;

/// A decoded picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Red, green, blue and opacity in rows from the top. The colours are already multiplied by
    /// the opacity.
    pub pixels: Vec<u8>,
}

/// What a file contains.
pub enum Source {
    Still(Image),
    Moving {
        /// Each image and how many seconds it stays.
        frames: Frames,
        /// How often it starts again. None means forever.
        repeats: Option<u32>,
    },
}

pub type Frames = Box<dyn Iterator<Item = Result<(Image, f64), String>>>;

/// Reads a file from its start.
pub type Read = fn(&Path) -> Result<Source, String>;

/// The images of a file: one, or the frames of an animation as often as it repeats.
pub struct Images {
    path: PathBuf,
    read: Read,
    still: Option<Image>,
    frames: Option<Frames>,
    repeats: Option<u32>,
    /// Images since the animation started.
    count: usize,
}

impl Images {
    /// Opens a file, whatever its name says. Still pictures are decoded at once.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with(path, read)
    }

    /// Opens a file of a format that this crate can't read.
    pub fn open_with(path: &Path, read: Read) -> Result<Self, String> {
        let mut images = Self {
            path: path.into(),
            read,
            still: None,
            frames: None,
            repeats: Some(0),
            count: 0,
        };
        match read(path)? {
            Source::Still(image) => images.still = Some(image),
            Source::Moving { frames, repeats } => {
                (images.frames, images.repeats) = (Some(frames), repeats);
            }
        }
        Ok(images)
    }

    /// Whether more than one image may follow.
    pub fn is_moving(&self) -> bool {
        self.frames.is_some()
    }

    /// The next image and how many seconds it stays. Nothing follows after the last one.
    pub fn next_image(&mut self) -> Result<Option<(Image, f64)>, String> {
        if let Some(image) = self.still.take() {
            return Ok(Some((image, 0.0)));
        }
        loop {
            let Some(frames) = &mut self.frames else {
                return Ok(None);
            };
            match frames.next() {
                Some(Ok((image, delay))) => {
                    self.count += 1;
                    let delay = match delay < SHORTEST_DELAY {
                        true => USUAL_DELAY,
                        false => delay,
                    };
                    return Ok(Some((image, delay)));
                }
                // A damaged animation plays up to that point.
                Some(Err(problem)) if self.count == 0 => return Err(problem),
                _ => {}
            }
            // One image needs no repeating.
            if self.count < 2 || self.repeats == Some(0) {
                self.frames = None;
                return Ok(None);
            }
            self.repeats = self.repeats.map(|times| times - 1);
            self.count = 0;
            self.frames = match (self.read)(&self.path)? {
                Source::Moving { frames, .. } => Some(frames),
                Source::Still(_) => None,
            };
        }
    }
}

fn read(path: &Path) -> Result<Source, String> {
    let format = formats::identify_file(path).map_err(|e| e.to_string())?;
    if format.is_some_and(|format| format.mime == SVG) {
        return svg::draw(path).map(Source::Still);
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mime = format.map_or("", |format| format.mime);
    match unharmed(|| decode(BufReader::new(file), mime))? {
        Ok(Some(source)) => Ok(source),
        Ok(None) => Err("this kind of picture can't be shown yet".into()),
        Err(problem) => Err(problem.to_string()),
    }
}

/// Some decoders panic on some damaged files, which must not end the program.
fn unharmed<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|_| "the file is damaged".into())
}

fn decode(file: BufReader<File>, mime: &str) -> ImageResult<Option<Source>> {
    let image = match mime {
        "image/jpeg" => still(JpegDecoder::new(file)?)?,
        "image/gif" => return Ok(Some(moving(limited(GifDecoder::new(file)?)?))),
        "image/png" => {
            let decoder = limited(PngDecoder::new(file)?)?;
            match decoder.is_apng()? {
                true => return Ok(Some(moving(decoder.apng()?))),
                false => still(decoder)?,
            }
        }
        "image/webp" => {
            let decoder = limited(WebPDecoder::new(file)?)?;
            match decoder.has_animation() {
                true => return Ok(Some(moving(decoder))),
                false => still(decoder)?,
            }
        }
        "image/bmp" => still(BmpDecoder::new(file)?)?,
        "image/tiff" => still(TiffDecoder::new(file)?)?,
        "image/vnd.microsoft.icon" => still(IcoDecoder::new(file)?)?,
        JXL => still(JxlDecoder::new(file)?)?,
        extended::QOI => still(QoiDecoder::new(file)?)?,
        extended::TGA => still(TgaDecoder::new(file)?)?,
        extended::PNM => still(PnmDecoder::new(file)?)?,
        extended::CURSOR => still(extended::cursor(file)?)?,
        extended::DDS => extended::dds(file)?,
        extended::PCX => extended::pcx(file)?,
        extended::JPEG_2000 => extended::jpeg_2000(file)?,
        extended::EXR => extended::linear(OpenExrDecoder::new(file)?, true)?,
        extended::HDR => extended::linear(HdrDecoder::new(file)?, false)?,
        _ => return Ok(None),
    };
    Ok(Some(Source::Still(image)))
}

fn moving(decoder: impl AnimationDecoder<'static>) -> Source {
    let repeats = match decoder.loop_count() {
        LoopCount::Infinite => None,
        LoopCount::Finite(times) => Some(times.get() - 1),
    };
    let frames = decoder.into_frames().map(|frame| {
        let frame = frame.map_err(|e| e.to_string())?;
        let (over, under) = frame.delay().numer_denom_ms();
        let delay = over as f64 / under.max(1) as f64 / 1000.0;
        Ok((finish(frame.into_buffer()), delay))
    });
    Source::Moving {
        frames: Box::new(frames),
        repeats,
    }
}

/// How many bytes a picture takes once it is decoded, or at most. Reads only the start of the
/// file.
pub fn decoded_size(path: &Path) -> Option<u64> {
    let mime = formats::identify_file(path).ok()??.mime;
    let size = || match mime {
        SVG => Some((svg::LONGEST_SIDE, svg::LONGEST_SIDE)),
        JXL => Some(JxlDecoder::new(File::open(path).ok()?).ok()?.dimensions()),
        _ => extended::dimensions(mime, path).unwrap_or_else(|| {
            let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
            reader.into_dimensions().ok()
        }),
    };
    let (width, height) = unharmed(size).ok()??;
    (width as u64 * height as u64).checked_mul(4)
}

impl Image {
    /// Makes a picture from red, green, blue and opacity in rows from the top. The orientation
    /// says how the camera was held, as the Exif standard numbers it.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>, orientation: u8) -> Option<Self> {
        let mut image = DynamicImage::from(RgbaImage::from_raw(width, height, pixels)?);
        image.apply_orientation(Orientation::from_exif(orientation)?);
        Some(finish(image.into_rgba8()))
    }
}

fn limited<D: ImageDecoder>(mut decoder: D) -> ImageResult<D> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    decoder.set_limits(limits)?;
    Ok(decoder)
}

/// Refuses a picture without pixels, and one that claims to be so large that asking for the memory
/// could end the program. It takes at least 4 bytes a pixel once it is shown.
fn check_size(width: u32, height: u32, bytes_per_pixel: u64) -> ImageResult<()> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels.saturating_mul(bytes_per_pixel.max(4)) > MOST_MEMORY {
        let kind = LimitErrorKind::DimensionError;
        return Err(ImageError::Limits(LimitError::from_kind(kind)));
    }
    Ok(())
}

fn still(decoder: impl ImageDecoder) -> ImageResult<Image> {
    let mut decoder = limited(decoder)?;
    // Cameras store how they were held. A damaged note about that is no reason to fail.
    let orientation = decoder.orientation().ok();
    let (width, height) = decoder.dimensions();
    check_size(width, height, decoder.color_type().bytes_per_pixel().into())?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Ok(finish(image.into_rgba8()))
}

fn finish(mut image: RgbaImage) -> Image {
    if image.pixels().any(|pixel| pixel.0[3] != 255) {
        for pixel in image.pixels_mut() {
            let [red, green, blue, opacity] = pixel.0;
            let times = |value: u8| ((value as u32 * opacity as u32 + 127) / 255) as u8;
            pixel.0 = [times(red), times(green), times(blue), opacity];
        }
    }
    let largest = image.width().max(image.height());
    if largest > LARGEST_SIDE {
        let reduce = |side: u32| (side as u64 * LARGEST_SIDE as u64 / largest as u64).max(1) as u32;
        image = imageops::thumbnail(&image, reduce(image.width()), reduce(image.height()));
    }
    Image {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
    }
}
