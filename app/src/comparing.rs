// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Two pictures side by side. The open one is on the left, another of the folder on the right, and
//! both are zoomed and moved together.

use std::path::{Path, PathBuf};

use medium_core::formats::{self, Kind};
use medium_images::Image;
use medium_render::half_width;
use medium_ui::Page;

use crate::{App, Event, viewer};

/// The picture on the right.
pub(crate) struct Compared {
    path: PathBuf,
    /// Tells a late answer apart from the one that is wanted.
    number: u32,
    /// Whether it is in the window. Until then the open one has all of it, or the last one stays.
    is_shown: bool,
}

impl App {
    pub(crate) fn toggle_compare(&mut self) {
        if self.compare.is_some() {
            return self.end_compare();
        }
        if self.shown.page != Some(Page::Picture) {
            self.note("Only pictures can be compared".into());
            return;
        }
        // The last picture of a folder is compared with the one before it.
        let other = self
            .picture_beside(None, true)
            .or_else(|| self.picture_beside(None, false));
        match other {
            Some(path) => self.compare_with(path),
            None => self.note("There is no other picture here".into()),
        }
    }

    pub(crate) fn end_compare(&mut self) {
        if self.compare.take().is_some() {
            self.stage.compare(None);
        }
    }

    /// Puts the next or previous picture on the right. The left one stays.
    pub(crate) fn step_compare(&mut self, forward: bool) {
        let from = self.compare.as_ref().map(|compared| compared.path.clone());
        match self.picture_beside(from.as_deref(), forward) {
            Some(path) => self.compare_with(path),
            None => self.note("There are no more pictures this way".into()),
        }
    }

    /// The picture after or before one of the list, or the open one. The open one is left out.
    fn picture_beside(&self, from: Option<&Path>, forward: bool) -> Option<PathBuf> {
        let open = self.current.as_ref()?.path.as_path();
        let entries = self.queue.entries();
        let from = from.unwrap_or(open);
        let at = entries.iter().position(|entry| entry.path == from)?;
        let is_wanted = |path: &&PathBuf| {
            path.as_path() != open && formats::kind_of(path) == Some(Kind::Picture)
        };
        let mut paths: Box<dyn Iterator<Item = &PathBuf>> = match forward {
            true => Box::new(entries[at + 1..].iter().map(|entry| &entry.path)),
            false => Box::new(entries[..at].iter().rev().map(|entry| &entry.path)),
        };
        paths.find(is_wanted).cloned()
    }

    fn compare_with(&mut self, path: PathBuf) {
        self.compares += 1;
        let number = self.compares;
        let is_shown = self.compare.as_ref().is_some_and(|c| c.is_shown);
        self.compare = Some(Compared {
            path: path.clone(),
            number,
            is_shown,
        });
        let events = self.events.clone();
        let work = move || {
            let image = viewer::first_image(&path);
            let _ = events.send_event(Event::Compare(number, image));
        };
        let thread = std::thread::Builder::new().name("compare".into());
        if thread.spawn(work).is_err() {
            self.end_compare();
        }
    }

    pub(crate) fn take_compared(&mut self, number: u32, image: Result<Image, String>) {
        let Some(compared) = self.compare.as_mut().filter(|c| c.number == number) else {
            return;
        };
        let name = compared.path.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        match image {
            Ok(image) => {
                compared.is_shown = true;
                self.stage.compare(Some(image));
                // Each half has less room than the whole window.
                self.look(|lens, room| lens.zoom_to(room, 0.0, None));
                self.note(format!("Comparing with {name}"));
            }
            Err(problem) => {
                self.end_compare();
                self.note(format!("Can't compare with {name}: {problem}"));
            }
        }
    }

    /// The width of the window that one picture has.
    pub(crate) fn picture_width(&self, window: u32) -> u32 {
        match self.compare.as_ref().is_some_and(|c| c.is_shown) {
            true => half_width(window),
            false => window,
        }
    }

    /// A place in the window as a place in the half that holds it.
    pub(crate) fn in_half(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let Some(window) = self.window.as_ref().map(|window| window.inner_size().width) else {
            return [x, y];
        };
        let width = self.picture_width(window);
        let right = f64::from(window - width.min(window));
        match width < window && x >= right {
            true => [x - right, y],
            false => [x, y],
        }
    }
}
