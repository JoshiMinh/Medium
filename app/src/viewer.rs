// Copyright © 2026 StackBase Inc. All rights reserved.

//! Shows a picture file. One thread decodes it, for moving pictures a few images ahead.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use medium_images::{Image, Images};
use medium_render::Content;

use crate::stage::{Frame, Stage};

pub struct Viewer {
    stage: Arc<Stage>,
    /// How the stage calls this file.
    file: u64,
    /// More than one image may follow.
    pub is_moving: bool,
    thread: Option<JoinHandle<()>>,
}

impl Viewer {
    /// Returns when the first image is decoded. Until then the last file stays visible.
    pub fn open(path: &Path, stage: Arc<Stage>) -> Result<Self, String> {
        let (opened, result) = channel();
        let (path, shared) = (path.to_path_buf(), stage.clone());
        let thread = std::thread::Builder::new()
            .name("picture".into())
            .spawn(move || show(path, &shared, &opened))
            .map_err(|e| e.to_string())?;
        let (file, is_moving) = result.recv().unwrap_or(Err("the decoder failed".into()))?;
        Ok(Self {
            stage,
            file,
            is_moving,
            thread: Some(thread),
        })
    }
}

fn show(path: PathBuf, stage: &Stage, opened: &Sender<Result<(u64, bool), String>>) {
    let (mut images, first) = match open(&path) {
        Ok(result) => result,
        Err(problem) => {
            let _ = opened.send(Err(problem));
            return;
        }
    };
    let file = stage.open(0.0, true, false).generation;
    let _ = opened.send(Ok((file, images.is_moving())));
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

fn open(path: &Path) -> Result<(Images, (Image, f64)), String> {
    let mut images = Images::open(path)?;
    let first = images
        .next_image()?
        .ok_or("there is no picture in this file")?;
    Ok((images, first))
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.stage.close(self.file);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
