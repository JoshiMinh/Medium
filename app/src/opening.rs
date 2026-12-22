// Copyright © 2026 StackBase Inc. All rights reserved.

//! Opens files and the GPU on their own threads, at the same time.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use medium_core::formats::{self, Kind};
use medium_media::Input;
use medium_render::Gpu;

use crate::messages::say;
use crate::player::{Player, Settings};
use crate::stage::Stage;
use crate::viewer::Viewer;

/// The GPU, once it is open.
#[derive(Default)]
pub struct GpuPlace {
    gpu: Mutex<Option<Result<Arc<Gpu>, String>>>,
    changed: Condvar,
}

impl GpuPlace {
    pub fn get(&self) -> Option<Arc<Gpu>> {
        self.gpu.lock().unwrap().as_ref()?.as_ref().ok().cloned()
    }

    pub fn set(&self, gpu: Result<Arc<Gpu>, String>) {
        *self.gpu.lock().unwrap() = Some(gpu);
        self.changed.notify_all();
    }

    /// Takes the GPU away until the next `set`.
    pub fn take(&self) -> Option<Arc<Gpu>> {
        self.gpu.lock().unwrap().take()?.ok()
    }

    fn wait(&self) -> Result<Arc<Gpu>, String> {
        let gpu = self.gpu.lock().unwrap();
        let gpu = self.changed.wait_while(gpu, |gpu| gpu.is_none()).unwrap();
        gpu.clone().expect("waited for it")
    }
}

/// Makes sure that the file asked for last is the one that opens.
#[derive(Default)]
pub struct Turns {
    /// Counts what was asked for.
    asked: AtomicU32,
    /// Held while a file takes over the stage, so one does at a time.
    turn: Mutex<()>,
}

impl Turns {
    /// Makes everything asked for before outdated, and returns the number of the new request.
    pub fn ask(&self) -> u32 {
        self.asked.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn is_current(&self, number: u32) -> bool {
        self.asked.load(Ordering::Relaxed) == number
    }
}

/// An open file.
pub enum Opened {
    Media(Player),
    Picture(#[allow(dead_code)] Viewer),
}

impl Opened {
    /// Opens a file and shows it on the stage, unless something else was asked for since. Then
    /// it returns nothing.
    pub fn open(
        path: &Path,
        settings: Settings,
        stage: Arc<Stage>,
        gpu: &GpuPlace,
        turns: &Turns,
        number: u32,
    ) -> Result<Option<Self>, String> {
        let format = formats::identify_file(path).map_err(|e| e.to_string())?;
        let format = format.ok_or("the format is not recognised")?;
        say(format_args!("format: {} ({:?})", format.name, format.kind));
        if format.kind == Kind::Picture {
            let _turn = turns.turn.lock();
            if !turns.is_current(number) {
                return Ok(None);
            }
            return Viewer::open(path, stage).map(|viewer| Some(Self::Picture(viewer)));
        }
        let input = Input::open(path).map_err(|e| e.to_string())?;
        // Someone else reports why there is no GPU.
        let Ok(gpu) = gpu.wait() else {
            return Ok(None);
        };
        let _turn = turns.turn.lock();
        if !turns.is_current(number) {
            return Ok(None);
        }
        Player::open(input, settings, stage, gpu).map(|player| Some(Self::Media(player)))
    }

    pub fn seek(&self, time: f64) {
        if let Self::Media(player) = self {
            player.seek(time);
        }
    }

    pub fn decoder(&self) -> String {
        match self {
            Self::Media(player) => player.decoder(),
            Self::Picture(_) => String::new(),
        }
    }
}
