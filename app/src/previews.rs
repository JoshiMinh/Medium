// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The small pictures above the seek bar. A thread of its own decodes them, apart from playback,
//! so a slow one only makes its picture come late.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use medium_media::Shots;
use medium_ui::Preview;

/// The width of a preview, in the units of the interface.
const WIDTH: u32 = 160;

#[derive(Default)]
pub struct Previews {
    /// Takes the times that are wanted. The thread ends when this goes.
    wanted: Option<Sender<f64>>,
    /// The pointer is over the seek bar.
    pointing: bool,
    picture: Option<Arc<Preview>>,
    /// The file that the thread reads, counted, so that late pictures of another are dropped.
    file: u64,
}

impl Previews {
    /// Another file is open, or none.
    pub fn close(&mut self) {
        *self = Self {
            file: self.file + 1,
            ..Self::default()
        };
    }

    /// The pointer is at this time of the video at `path`. `send` gets the number of the file and
    /// each picture, on the other thread.
    pub fn point(
        &mut self,
        path: &Path,
        time: f64,
        scale: f64,
        send: impl Fn(u64, Arc<Preview>) + Send + 'static,
    ) {
        self.pointing = true;
        if self.wanted.is_none() {
            let (wanted, times) = channel();
            let (path, file) = (path.to_path_buf(), self.file);
            // As many pixels as it takes on the screen, so that it is sharp.
            let width = (f64::from(WIDTH) * scale).round() as u32;
            let thread = std::thread::Builder::new().name("previews".into());
            let work = move || run(path, width, &times, |picture| send(file, picture));
            // Without it, there are no previews.
            if thread.spawn(work).is_err() {
                return;
            }
            self.wanted = Some(wanted);
        }
        if let Some(wanted) = &self.wanted {
            // Fails if the file can't give pictures.
            let _ = wanted.send(time);
        }
    }

    pub fn leave(&mut self) {
        self.pointing = false;
    }

    pub fn take(&mut self, file: u64, picture: Arc<Preview>) {
        if file == self.file {
            self.picture = Some(picture);
        }
    }

    /// What to show now.
    pub fn picture(&self) -> Option<Arc<Preview>> {
        self.picture.clone().filter(|_| self.pointing)
    }
}

fn run(path: PathBuf, width: u32, times: &Receiver<f64>, send: impl Fn(Arc<Preview>)) {
    let Ok(mut shots) = Shots::open(&path, width) else {
        return;
    };
    let mut number = 0;
    while let Ok(mut time) = times.recv() {
        // Only where the pointer is now matters.
        while let Ok(newer) = times.try_recv() {
            time = newer;
        }
        // The keyframe before is close enough, and quick.
        let Ok(Some(shot)) = shots.seek(time).and_then(|()| shots.next(0.0)) else {
            continue;
        };
        let size = (shot.width, shot.height);
        let Ok((width, height, pixels)) = medium_edit::upright(size, shot.pixels, shot.orientation)
        else {
            continue;
        };
        number += 1;
        send(Arc::new(Preview {
            number,
            width,
            height,
            pixels,
        }));
    }
}
