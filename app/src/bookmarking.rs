// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Bookmarks in videos and music: setting them, going between them and the chapters, and keeping
//! them with their file.
//!
//! They are explicit, but still say what was watched. So private mode and a history that is off
//! neither record nor show them, and "Clear history" forgets them too.

use medium_core::i18n::{tr, trf};
use std::path::{Path, PathBuf};

use medium_core::bookmarks::{self, Bookmarks, Change, MOST_PER_FILE};
use medium_core::clock;
use winit::event_loop::EventLoopProxy;

use crate::opening::Opened;
use crate::{App, Event, history};

/// The file of the bookmarks, beside that of the history.
const FILE: &str = "bookmarks.txt";

/// A bookmark this close to the place that plays is "there", in seconds.
const THERE: f64 = 2.0;

pub struct Bookmarking {
    store: history::Store<Bookmarks>,
    /// Those of files in the Recycle Bin, in case one comes back.
    set_aside: Vec<(PathBuf, Vec<f64>)>,
}

fn full(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.into())
}

impl Bookmarking {
    /// Also returns what is wrong with the file. Without one for the history, they are forgotten
    /// when the program ends.
    pub fn open(history: Option<&Path>, events: EventLoopProxy<Event>) -> (Self, Option<String>) {
        let file = history.map(|history| history.with_file_name(FILE));
        let report = move |problem| {
            let _ = events.send_event(Event::History(problem));
        };
        let (store, problem) = history::Store::open(file, report);
        let set_aside = Vec::new();
        (Self { store, set_aside }, problem)
    }

    pub fn refresh(&mut self) {
        // What is wrong with it was said at the start.
        let _ = self.store.refresh();
    }

    pub fn is_empty(&self) -> bool {
        self.store.known().is_empty()
    }

    /// Records and writes it at once. These are rare, and nobody wants to lose one.
    fn note(&mut self, change: Change) {
        self.store.note(change);
        self.store.save();
    }

    pub fn clear(&mut self) {
        self.set_aside.clear();
        self.note(Change::Clear);
    }

    /// The user removed a file from the history.
    pub fn forget(&mut self, path: &Path) {
        let path = full(path);
        self.refresh();
        if !self.store.known().of(&path).is_empty() {
            self.note(Change::Forget(path));
        }
    }

    /// A file was renamed or moved.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let (from, to) = (full(from), full(to));
        self.refresh();
        if !self.store.known().of(&from).is_empty() {
            self.note(Change::Moved { from, to });
        }
    }

    /// A file went to the Recycle Bin.
    pub fn set_aside(&mut self, path: &Path) {
        let path = full(path);
        self.refresh();
        let times = self.store.known().of(&path).to_vec();
        if !times.is_empty() {
            self.note(Change::Forget(path.clone()));
            self.set_aside.push((path, times));
        }
    }

    /// And came back.
    pub fn put_back(&mut self, path: &Path) {
        let path = full(path);
        let Some(at) = self.set_aside.iter().rposition(|(other, _)| *other == path) else {
            return;
        };
        for time in self.set_aside.remove(at).1 {
            self.store.note(Change::Add {
                path: path.clone(),
                time,
            });
        }
        self.store.save();
    }

    pub fn close(&mut self) {
        self.store.close();
    }
}

impl App {
    /// The bookmarks of what is open, in seconds from its start.
    pub fn bookmarks_shown(&self) -> Vec<f64> {
        let current = self.current.as_ref().filter(|_| self.remembers());
        let Some(current) = current.filter(|_| self.has_time()) else {
            return Vec::new();
        };
        let start = self.start();
        // A song of a cue sheet is only a part of its file.
        let end = self
            .duration()
            .map_or(f64::INFINITY, |length| start + length);
        let times = self.bookmarks.store.known().of(&full(&current.path));
        let within = times.iter().filter(|time| (start..=end).contains(*time));
        within.map(|time| time - start).collect()
    }

    /// Marks the place that plays, or removes the bookmark there.
    pub fn toggle_bookmark(&mut self) {
        if !self.has_time() || self.are_settings_open() {
            return;
        }
        if self.private {
            return self.note(tr("Private mode: nothing is remembered").into());
        }
        if !self.remembers() {
            return self.note(tr("Turn history on to use bookmarks").into());
        }
        let Some(current) = &self.current else {
            return;
        };
        let path = full(&current.path);
        if !bookmarks::can_keep(&path) {
            return self.note(tr("This file can't have bookmarks").into());
        }
        self.bookmarks.refresh();
        let time = self.stage.position().max(0.0);
        let known = self.bookmarks.store.known();
        let written = |time: f64| clock::written((time - self.start()).max(0.0));
        let (change, text) = match known.near(&path, time, THERE) {
            Some(time) => {
                let text = trf("Bookmark at {} removed", &[&written(time)]);
                (Change::Remove { path, time }, text)
            }
            None if known.of(&path).len() >= MOST_PER_FILE => {
                return self.note(tr("This file can't have more bookmarks").into());
            }
            None => {
                let text = trf("Bookmark at {}", &[&written(time)]);
                (Change::Add { path, time }, text)
            }
        };
        self.bookmarks.note(change);
        self.controls.refresh();
        self.note(text);
    }

    /// Goes to the next chapter or bookmark, or back.
    pub fn go_to_chapter(&mut self, forward: bool) {
        let Some(Opened::Media(player)) = &self.file else {
            return;
        };
        let mut places = player.chapters.clone();
        let marks = self.bookmarks_shown().into_iter();
        places.extend(marks.map(|time| (time, trf("Bookmark at {}", &[&clock::written(time)]))));
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        let position = self.position();
        let found = match forward {
            true => places.iter().find(|(start, _)| *start > position + 0.5),
            // Soon after a place was passed, "back" means the one before it.
            false => places
                .iter()
                .rfind(|(start, _)| *start < position - 2.0)
                .or(places.first().filter(|(start, _)| *start <= position)),
        };
        if let Some((start, title)) = found.cloned() {
            self.seek(start);
            if !title.is_empty() {
                self.note(title);
            }
        }
    }

    /// For the measurements.
    pub fn describe_bookmarks(&self) -> String {
        let times: Vec<_> = self.bookmarks_shown();
        let times: Vec<_> = times.iter().map(|time| format!("{time:.3}")).collect();
        match times.is_empty() {
            true => "-".into(),
            false => times.join(", "),
        }
    }
}
