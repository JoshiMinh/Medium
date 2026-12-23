// Copyright © 2026 StackBase Inc. All rights reserved.

//! Decodes pictures, moving ones too.

use std::path::{Path, PathBuf};

use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder, DynamicImage, Frames, ImageDecoder, ImageFormat, ImageReader};
use image::{ImageResult, Limits, RgbaImage, imageops};

/// The most memory one decoder may ask for. Small damaged files can claim to be huge.
const MOST_MEMORY: u64 = 2 << 30;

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

/// The images of a file: one, or the frames of an animation as often as it repeats.
pub struct Images {
    path: PathBuf,
    still: Option<Image>,
    frames: Option<Frames<'static>>,
    /// How often the animation starts again. None means forever.
    repeats: Option<u32>,
    /// Images since the animation started.
    count: usize,
}

impl Images {
    /// Opens a file, whatever its name says. Still pictures are decoded at once.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut images = Self {
            path: path.into(),
            still: None,
            frames: None,
            repeats: Some(0),
            count: 0,
        };
        images.start().map_err(|e| e.to_string())?;
        Ok(images)
    }

    fn start(&mut self) -> ImageResult<()> {
        let reader = ImageReader::open(&self.path)?.with_guessed_format()?;
        let format = reader.format();
        let source = reader.into_inner();
        match format {
            Some(ImageFormat::Jpeg) => self.still = Some(still(JpegDecoder::new(source)?)?),
            Some(ImageFormat::Gif) => self.animate(limited(GifDecoder::new(source)?)?),
            Some(ImageFormat::Png) => {
                let decoder = limited(PngDecoder::new(source)?)?;
                match decoder.is_apng()? {
                    true => self.animate(decoder.apng()?),
                    false => self.still = Some(still(decoder)?),
                }
            }
            Some(ImageFormat::WebP) => {
                let decoder = limited(WebPDecoder::new(source)?)?;
                match decoder.has_animation() {
                    true => self.animate(decoder),
                    false => self.still = Some(still(decoder)?),
                }
            }
            _ => {
                let problem = "this kind of picture can't be shown yet";
                return Err(std::io::Error::other(problem).into());
            }
        }
        Ok(())
    }

    fn animate(&mut self, decoder: impl AnimationDecoder<'static>) {
        // Only the first start decides.
        if self.count == 0 {
            self.repeats = match decoder.loop_count() {
                LoopCount::Infinite => None,
                LoopCount::Finite(times) => Some(times.get() - 1),
            };
        }
        self.count = 0;
        self.frames = Some(decoder.into_frames());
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
                Some(Ok(frame)) => {
                    self.count += 1;
                    let (over, under) = frame.delay().numer_denom_ms();
                    let delay = over as f64 / under.max(1) as f64 / 1000.0;
                    let delay = match delay < SHORTEST_DELAY {
                        true => USUAL_DELAY,
                        false => delay,
                    };
                    return Ok(Some((finish(frame.into_buffer()), delay)));
                }
                // A damaged animation plays up to that point.
                Some(Err(problem)) if self.count == 0 => return Err(problem.to_string()),
                _ => {}
            }
            // One image needs no repeating.
            if self.count < 2 || self.repeats == Some(0) {
                self.frames = None;
                return Ok(None);
            }
            self.repeats = self.repeats.map(|times| times - 1);
            self.start().map_err(|e| e.to_string())?;
        }
    }
}

/// How many bytes a picture takes once it is decoded. Reads only the start of the file.
pub fn decoded_size(path: &Path) -> Option<u64> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    Some(width as u64 * height as u64 * 4)
}

fn limited<D: ImageDecoder>(mut decoder: D) -> ImageResult<D> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    decoder.set_limits(limits)?;
    Ok(decoder)
}

fn still(decoder: impl ImageDecoder) -> ImageResult<Image> {
    let mut decoder = limited(decoder)?;
    // Cameras store how they were held. A damaged note about that is no reason to fail.
    let orientation = decoder.orientation().ok();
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
