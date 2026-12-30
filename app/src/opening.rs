// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Opens files and the GPU on their own threads, at the same time.

use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex};

use medium_core::PRODUCT_NAME;
use medium_core::formats::{self, Kind};
use medium_media::{Input, Size, StreamDetails};
use medium_render::Gpu;
use medium_ui::Page;

use crate::messages::say;
use crate::player::{Player, Settings};
use crate::preloads::Preloads;
use crate::stage::Stage;
use crate::viewer::{Prepared, Viewer};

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

    /// The number of the last request.
    pub fn current(&self) -> u32 {
        self.asked.load(Ordering::Relaxed)
    }

    pub fn is_current(&self, number: u32) -> bool {
        self.current() == number
    }
}

/// An open file.
pub enum Opened {
    Media(Player),
    Picture(Viewer),
}

impl Opened {
    /// Opens a file and shows it on the stage, unless something else was asked for since. Then
    /// it returns nothing.
    pub fn open(
        path: &Path,
        settings: Settings,
        stage: Arc<Stage>,
        gpu: &GpuPlace,
        preloads: &Preloads,
        turns: &Turns,
        number: u32,
    ) -> Result<Option<Self>, String> {
        let format = formats::identify_file(path).map_err(|e| reason(&e))?;
        let format = format.ok_or_else(|| match formats::is_subtitles(path) {
            true => "these are subtitles. Open the video first, then this file.",
            false => "the format is not recognised",
        })?;
        say(format_args!("format: {} ({:?})", format.name, format.kind));
        if format.kind == Kind::Picture {
            let _turn = turns.turn.lock();
            if !turns.is_current(number) {
                return Ok(None);
            }
            let prepared = match preloads.take(path) {
                Some(prepared) => prepared,
                None => Prepared::start(path, channel().0)?,
            };
            return prepared.show(stage).map(|v| Some(Self::Picture(v)));
        }
        medium_media::check_libraries()
            .map_err(|problem| format!("{problem} Installing {PRODUCT_NAME} again should help."))?;
        let input = Input::open(path).map_err(|e| e.in_plain_words())?;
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

    /// How the interface shows this file.
    pub fn page(&self) -> Page {
        match self {
            Self::Media(player) if player.has_video => Page::Video,
            Self::Media(_) => Page::Sound,
            Self::Picture(_) => Page::Picture,
        }
    }

    /// Whether pausing makes sense.
    pub fn can_play(&self) -> bool {
        match self {
            Self::Media(_) => true,
            Self::Picture(viewer) => viewer.is_moving,
        }
    }

    pub fn has_sound(&self) -> bool {
        matches!(self, Self::Media(player) if player.has_sound)
    }

    /// The subtitles inside a video.
    pub fn subtitles(&self) -> Vec<StreamDetails> {
        match self {
            Self::Media(player) if player.has_video => player.subtitles.clone(),
            _ => Vec::new(),
        }
    }

    /// The words that the tags of music hold. Nothing for a video or picture.
    pub fn lyrics_tags(&self) -> Option<Vec<String>> {
        match self {
            Self::Media(player) if !player.has_video => Some(player.lyrics.clone()),
            _ => None,
        }
    }

    /// The name of the sound track in use, if there are others too.
    pub fn sound_track(&self) -> Option<&str> {
        match self {
            Self::Media(player) if player.has_sound_choice() => player.sound_track(),
            _ => None,
        }
    }

    /// Width and height of a video.
    pub fn video_size(&self) -> Option<Size> {
        match self {
            Self::Media(player) => player.size,
            Self::Picture(_) => None,
        }
    }

    /// Width and height of a picture in pixels.
    pub fn size(&self) -> Option<(u32, u32)> {
        match self {
            Self::Media(_) => None,
            Self::Picture(viewer) => Some(viewer.size),
        }
    }

    /// In seconds, if it is known.
    pub fn duration(&self) -> Option<f64> {
        match self {
            Self::Media(player) => player.duration,
            Self::Picture(_) => None,
        }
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

/// Why a file can't be read, without the numbers the system adds.
fn reason(error: &io::Error) -> String {
    match error.kind() {
        ErrorKind::NotFound => "the file does not exist".into(),
        ErrorKind::PermissionDenied => "reading the file is not allowed".into(),
        ErrorKind::IsADirectory => "it is a folder".into(),
        _ => error.to_string(),
    }
}
