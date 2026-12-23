// Copyright © 2026 StackBase Inc. All rights reserved.

//! Shows a picture file. One thread decodes it, for moving pictures a few images ahead.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use medium_images::{Image, Images};
use medium_render::Content;

use crate::stage::{Frame, Stage};

/// How the stage calls a file, and whether more than one image may follow.
type Shown = (u64, bool);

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
        let (file, is_moving) = shown.unwrap_or(Err("the decoder failed".into()))?;
        Ok(Viewer {
            stage,
            file,
            is_moving,
            thread: Some(self.thread),
        })
    }
}

pub struct Viewer {
    stage: Arc<Stage>,
    file: u64,
    pub is_moving: bool,
    thread: Option<JoinHandle<()>>,
}

fn open(path: &Path) -> Result<(Images, (Image, f64)), String> {
    let mut images = Images::open(path)?;
    let first = images
        .next_image()?
        .ok_or("there is no picture in this file")?;
    Ok((images, first))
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
    let _ = report.send(Ok((file, images.is_moving())));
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
