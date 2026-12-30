// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The cover, the tags and the waveform of the open song, found on a thread of their own.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use medium_media::{Input, Shot, Shots};
use medium_ui::{Art, Page, WAVE_PARTS};

use crate::{App, Event};

/// The width of a cover, twice what is shown at most.
const COVER: u32 = 720;

/// Longer tags are cut.
const MOST_TAG: usize = 200;

/// The files beside a song that can be its cover, in the order of choice.
const NAMES: [&str; 3] = ["cover", "folder", "front"];
const ENDINGS: [&str; 3] = ["jpg", "jpeg", "png"];

#[derive(Default)]
pub struct Arts {
    /// Which song is wanted. A thread for another one stops.
    wanted: Arc<AtomicU64>,
    found: Option<Arc<Art>>,
    /// The song that was asked for: its file, and where in it the song starts.
    of: Option<(PathBuf, u64)>,
}

impl Arts {
    /// Another file is being opened, or none.
    pub fn close(&mut self) {
        self.wanted.fetch_add(1, Ordering::Relaxed);
        (self.found, self.of) = (None, None);
    }

    /// Finds out about a song, unless that was done. `send` gets the number of the song and what
    /// is known so far, on the other thread.
    pub fn open(
        &mut self,
        path: &Path,
        start: f64,
        length: Option<f64>,
        send: impl Fn(u64, Arc<Art>) + Send + 'static,
    ) {
        let of = (path.to_path_buf(), start.to_bits());
        if self.of.as_ref() == Some(&of) {
            return;
        }
        self.close();
        self.of = Some(of);
        let (wanted, song) = (self.wanted.clone(), self.wanted.load(Ordering::Relaxed));
        let path = path.to_path_buf();
        let thread = std::thread::Builder::new().name("art".into());
        // Without it, there is no cover and no waveform.
        let _ = thread.spawn(move || {
            let goes_on = || wanted.load(Ordering::Relaxed) == song;
            find(&path, start, length, &goes_on, |art| send(song, art));
        });
    }

    pub fn take(&mut self, song: u64, art: Arc<Art>) {
        if song == self.wanted.load(Ordering::Relaxed) {
            self.found = Some(art);
        }
    }

    pub fn found(&self) -> Option<Arc<Art>> {
        self.found.clone()
    }

    /// For `--stats`.
    pub fn describe(&self) -> String {
        let Some(art) = &self.found else {
            return "-".into();
        };
        let cover = match &art.cover {
            Some((width, height, _)) => format!("cover {width} x {height}"),
            None => "no cover".into(),
        };
        format!("{cover}, {} bars, {}", art.wave.len(), art.about)
    }
}

impl App {
    /// Starts to find the cover and the waveform, if a song is open.
    pub fn find_art(&mut self) {
        let (start, length) = (self.start(), self.duration());
        let Some(current) = self.current.as_ref() else {
            return;
        };
        if self.shown.page != Some(Page::Sound) {
            return;
        }
        let events = self.events.clone();
        self.arts
            .open(&current.path, start, length, move |song, art| {
                let _ = events.send_event(Event::Art(song, art));
            });
    }
}

/// Sends what comes quickly first, and then the waveform too.
fn find(
    path: &Path,
    start: f64,
    length: Option<f64>,
    goes_on: &dyn Fn() -> bool,
    send: impl Fn(Arc<Art>),
) {
    // A number that no other drawing of any song had.
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    let number = || NUMBER.fetch_add(1, Ordering::Relaxed);
    let (artist, about) = describe(path);
    let cover = cover(path);
    let art = |wave| Art {
        number: number(),
        cover: cover.clone(),
        artist: artist.clone(),
        about: about.clone(),
        wave,
    };
    if !goes_on() {
        return;
    }
    send(Arc::new(art(Vec::new())));
    if let Ok(Some(wave)) = medium_media::waveform(path, start, length, WAVE_PARTS, goes_on) {
        send(Arc::new(art(wave)));
    }
}

/// The artist, and a line about the file.
fn describe(path: &Path) -> (String, String) {
    let Ok(input) = Input::open(path) else {
        return Default::default();
    };
    let tag = |wanted: &str| {
        let found = input.tags(|name| name.eq_ignore_ascii_case(wanted), MOST_TAG);
        found.into_iter().next().unwrap_or_default()
    };
    let mut about = vec![tag("album")];
    // Often a whole date.
    about.push(tag("date").chars().take(4).collect());
    if let Ok(Some(stream)) = input.audio() {
        let ending = path.extension().unwrap_or_default();
        let mut format = ending.to_string_lossy().to_uppercase();
        let rate = input.about(&stream).sample_rate;
        if rate > 0 {
            format = format!("{format} {} kHz", f64::from(rate) / 1000.0);
        }
        about.push(format.trim().to_string());
    }
    about.retain(|part| !part.is_empty());
    (tag("artist"), about.join(" \u{b7} "))
}

/// The picture inside the file, or else one beside it.
pub fn cover(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let inside = Shots::cover(path, COVER).ok().flatten();
    let shot = inside.or_else(|| {
        let folder = path.parent()?;
        let mut names = NAMES
            .iter()
            .flat_map(|name| ENDINGS.map(|ending| folder.join(format!("{name}.{ending}"))));
        // Anything else, such as a pipe, could make reading wait for ever.
        let beside = names.find(|file| fs::metadata(file).is_ok_and(|data| data.is_file()))?;
        Shots::open(&beside, COVER)
            .ok()?
            .next(f64::NEG_INFINITY)
            .ok()?
    })?;
    upright(shot)
}

fn upright(shot: Shot) -> Option<(u32, u32, Vec<u8>)> {
    let size = (shot.width, shot.height);
    medium_edit::upright(size, shot.pixels, shot.orientation).ok()
}
