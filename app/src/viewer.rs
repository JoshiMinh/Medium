// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Shows a picture file. One thread decodes it, for moving pictures a few images ahead.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use medium_core::formats;
use medium_images::{Frames, Image, Images, MOST_MEMORY, Source, decoded_size};
use medium_media::Pictures;
use medium_render::Content;

use crate::stage::{Frame, Stage};

/// What is on the stage.
struct Shown {
    /// How the stage calls it.
    file: u64,
    is_moving: bool,
    size: (u32, u32),
}

/// A picture file whose first image is decoded, or will be soon. It is not on the stage yet, and
/// may never be.
pub struct Prepared {
    pub path: PathBuf,
    go: Sender<Arc<Stage>>,
    shown: Receiver<Result<Shown, String>>,
    thread: JoinHandle<()>,
}

impl Prepared {
    /// Drops `decoded` when the first image is ready, or can't be decoded.
    pub fn start(path: &Path, decoded: Sender<()>) -> Result<Self, String> {
        let (go, stage) = channel::<Arc<Stage>>();
        let (report, shown) = channel();
        let file = path.to_path_buf();
        let work = move || {
            let result = open(&file);
            drop(decoded);
            // Fails if nobody wants this picture any more.
            if let Ok(stage) = stage.recv() {
                show(result, &stage, &report);
            }
        };
        let thread = std::thread::Builder::new().name("picture".into());
        Ok(Self {
            path: path.into(),
            go,
            shown,
            thread: thread.spawn(work).map_err(|e| e.to_string())?,
        })
    }

    /// Returns when the first image is on the stage. Until then the last file stays visible.
    pub fn show(self, stage: Arc<Stage>) -> Result<Viewer, String> {
        // If the thread has failed, the next line says so.
        let _ = self.go.send(stage.clone());
        let shown = self.shown.recv();
        let Shown {
            file,
            is_moving,
            size,
        } = shown.unwrap_or(Err("the decoder failed".into()))?;
        Ok(Viewer {
            stage,
            file,
            is_moving,
            size,
            thread: Some(self.thread),
        })
    }
}

pub struct Viewer {
    stage: Arc<Stage>,
    file: u64,
    pub is_moving: bool,
    /// Width and height in pixels.
    pub size: (u32, u32),
    thread: Option<JoinHandle<()>>,
}

fn open(path: &Path) -> Result<(Images, (Image, f64)), String> {
    let mut images = match is_avif(path) {
        true => Images::open_with(path, read_avif)?,
        false => Images::open(path)?,
    };
    let first = images
        .next_image()?
        .ok_or("there is no picture in this file")?;
    Ok((images, first))
}

/// The picture of a file, or the first one of a moving picture.
pub fn first_image(path: &Path) -> Result<Image, String> {
    open(path).map(|(_, (image, _))| image)
}

/// How many bytes a picture takes once it is decoded, if that is known.
pub fn size(path: &Path) -> Option<u64> {
    match is_avif(path) {
        true => open_avif(path).ok().map(|pictures| avif_size(&pictures)),
        false => decoded_size(path),
    }
}

fn is_avif(path: &Path) -> bool {
    let format = formats::identify_file(path).ok().flatten();
    format.is_some_and(|format| format.mime == "image/avif")
}

fn avif_size(pictures: &Pictures) -> u64 {
    pictures.width as u64 * pictures.height as u64 * 4
}

fn open_avif(path: &Path) -> Result<Pictures, String> {
    medium_media::check_libraries()?;
    Pictures::open(path).map_err(|e| e.to_string())
}

/// These pictures are video inside, so FFmpeg decodes them. All others open without it.
fn read_avif(path: &Path) -> Result<Source, String> {
    let mut pictures = open_avif(path)?;
    if avif_size(&pictures) > MOST_MEMORY {
        return Err("the picture is too large".into());
    }
    let is_moving = pictures.is_moving;
    let mut frames: Frames = Box::new(std::iter::from_fn(move || {
        let picture = pictures.next_picture().map_err(|e| e.to_string());
        let convert = |picture: medium_media::Picture| {
            let (width, height) = (picture.width, picture.height);
            let image = Image::new(width, height, picture.pixels, pictures.orientation);
            Ok((image.ok_or("the picture is damaged")?, picture.duration))
        };
        picture.transpose().map(|picture| picture.and_then(convert))
    }));
    if is_moving {
        let repeats = None;
        return Ok(Source::Moving { frames, repeats });
    }
    let (image, _) = frames.next().ok_or("there is no picture in this file")??;
    Ok(Source::Still(image))
}

fn show(
    opened: Result<(Images, (Image, f64)), String>,
    stage: &Stage,
    report: &Sender<Result<Shown, String>>,
) {
    let (mut images, first) = match opened {
        Ok(opened) => opened,
        Err(problem) => {
            let _ = report.send(Err(problem));
            return;
        }
    };
    let file = stage.open(0.0, true, false).generation;
    let _ = report.send(Ok(Shown {
        file,
        is_moving: images.is_moving(),
        size: (first.0.width, first.0.height),
    }));
    let mut next = Some(first);
    let mut time = 0.0;
    while let Some((image, duration)) = next {
        let content = Content::Image(image);
        if !stage.add(file, Frame { time, content }) {
            return;
        }
        time += duration;
        next = images.next_image().ok().flatten();
    }
    stage.end_video(file);
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.stage.close(self.file);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(path: &Path, most: usize) -> Vec<(Image, f64)> {
        let (mut images, first) = open(path).unwrap();
        let others = std::iter::from_fn(|| images.next_image().unwrap());
        std::iter::once(first).chain(others).take(most).collect()
    }

    #[track_caller]
    fn assert_pixel(image: &Image, x: u32, y: u32, expected: [u8; 4]) {
        let at = ((y * image.width + x) * 4) as usize;
        let found = &image.pixels[at..at + 4];
        let is_near = |(a, b): (&u8, u8)| a.abs_diff(b) < 8;
        assert!(
            found.iter().zip(expected).all(is_near),
            "{x}, {y}: {found:?}"
        );
    }

    #[test]
    fn avif_looks_like_png() {
        let png = all(&test_media::STILLS[0].file().unwrap(), 9).remove(0).0;
        let path = test_media::AVIF.file().unwrap();
        let avif = all(&path, 9);
        assert_eq!(avif.len(), 1);
        let avif = &avif[0].0;
        assert_eq!((avif.width, avif.height), (300, 200));
        assert_eq!(size(&path), Some(avif.pixels.len() as u64));
        let differences = png.pixels.iter().zip(&avif.pixels);
        let total: u64 = differences.map(|(a, b)| a.abs_diff(*b) as u64).sum();
        let average = total as f64 / png.pixels.len() as f64;
        println!("{average:.3} steps from PNG on average");
        assert!(average < 1.5);
    }

    #[test]
    fn avif_can_be_clear_turned_and_moving() {
        let clear = all(&test_media::CLEAR_AVIF.file().unwrap(), 1).remove(0).0;
        assert_pixel(&clear, 150, 100, [127, 0, 0, 127]);

        // The left half is red and the right half blue. ImageMagick made these files.
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        let turned = all(&data.join("turned.avif"), 1).remove(0).0;
        assert_eq!((turned.width, turned.height), (48, 64));
        assert_pixel(&turned, 24, 10, red);
        assert_pixel(&turned, 24, 54, blue);
        let mirrored = all(&data.join("mirrored.avif"), 1).remove(0).0;
        assert_eq!((mirrored.width, mirrored.height), (64, 48));
        assert_pixel(&mirrored, 10, 24, blue);
        assert_pixel(&mirrored, 54, 24, red);

        let moving = all(&test_media::MOVING_AVIF.file().unwrap(), 12);
        assert_eq!(moving.len(), 12);
        for (i, (image, duration)) in moving.iter().enumerate() {
            let light = (i % 5 * 50) as u8;
            assert_pixel(image, 10, 10, [light, light, light, 255]);
            assert!((duration - 0.2).abs() < 0.001, "{duration}");
        }
    }

    #[test]
    fn damaged_avif_files_do_not_end_the_program() {
        for recipe in [
            test_media::AVIF,
            test_media::CLEAR_AVIF,
            test_media::MOVING_AVIF,
        ] {
            let data = std::fs::read(recipe.file().unwrap()).unwrap();
            for length in [12, 40, 300, data.len() / 2, data.len() - 1] {
                let name = format!("medium-{}-{length}-{}", std::process::id(), recipe.name);
                let path = std::env::temp_dir().join(name);
                std::fs::write(&path, &data[..length]).unwrap();
                let result = open(&path).map(|(_, (image, _))| image.width);
                std::fs::remove_file(path).unwrap();
                println!("{} cut to {length}: {result:?}", recipe.name);
            }
        }
    }
}
