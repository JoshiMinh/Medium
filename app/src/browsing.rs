// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The way through a folder or playlist: what comes next, and when.

use medium_core::i18n::{tr, trf};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use medium_core::formats::{self, Kind};
use medium_core::playlist::{self, Entry, Playlist};
use medium_core::queue::Repeat;
use medium_core::settings::Id;
use medium_ui::Page;

use crate::opening::Opened;
use crate::{App, name, panels};

/// How soon to look again whether a song has ended that is only a part of its file, at the least.
const SONG_STEP: Duration = Duration::from_millis(5);

/// Closer than this, in seconds, the next song in the same file follows without a gap.
const NO_GAP: f64 = 0.01;

impl App {
    /// Starts with the first entry that can be opened.
    pub fn open_playlist(&mut self, result: Result<Playlist, String>) {
        let playlist = match result {
            Ok(playlist) => playlist,
            Err(problem) => return self.show_file_problem(&problem),
        };
        let left_out = playlist.left_out;
        self.queue.show_playlist(playlist);
        self.list = self.current.as_ref().map(|current| current.path.clone());
        self.go_to_unfinished();
        let Some(entry) = self.queue.current().cloned() else {
            return;
        };
        let asked = self.current.as_ref().map(|current| current.asked);
        self.open_new(entry, true);
        if let Some((current, asked)) = self.current.as_mut().zip(asked) {
            (current.asked, current.automatic) = (asked, true);
        }
        if left_out > 0 {
            self.note(match left_out {
                1 => tr("Left out 1 internet address").into(),
                count => trf("Left out {} internet addresses", &[&count]),
            });
        }
    }

    /// Opens the next or previous file of the folder or playlist.
    pub fn browse(&mut self, forward: bool) {
        if self.compare.is_some() {
            return self.step_compare(forward);
        }
        if let Some(entry) = self.queue.step(forward).cloned() {
            self.forward = forward;
            self.play(entry, true);
        }
    }

    /// Whether the file of an entry is the open one.
    fn is_open(&self, entry: &Entry) -> bool {
        let current = self.current.as_ref().filter(|_| self.has_time());
        current.is_some_and(|current| current.path == entry.path)
    }

    /// The open file goes on as another entry.
    fn rename(&mut self, entry: &Entry) {
        self.keep_position();
        self.shown.name = name(entry);
        if let Some(current) = &mut self.current {
            current.name.clone_from(&self.shown.name);
            (current.start, current.end) = (entry.start, entry.end);
        }
        self.record_shown();
        self.set_title(None);
        self.part = Default::default();
    }

    /// Plays an entry. Without `resume`, it starts at its beginning even if the user once stopped
    /// inside it.
    pub fn play(&mut self, entry: Entry, resume: bool) {
        if self.is_open(&entry) {
            // It is a part of the same file, or the same song again.
            self.rename(&entry);
            self.restart();
        } else {
            self.open_new(entry, resume);
        }
    }

    /// Plays the current entry again from its start.
    pub fn restart(&mut self) {
        self.seek(0.0);
        self.stage.set_paused(false);
    }

    /// Goes on with the next entry because this one has ended or can't be opened. Returns whether
    /// there is one.
    pub fn go_on(&mut self) -> bool {
        if !self.queue.goes_on() {
            return self.go_on_with_video();
        }
        let end = self.queue.current().and_then(|entry| entry.end);
        let Some(entry) = self.queue.step(true).cloned() else {
            return false;
        };
        self.forward = true;
        let follows = end.is_some_and(|end| (entry.start - end).abs() < NO_GAP);
        if follows && self.is_open(&entry) && !self.stage.is_at_end() {
            // The sound is already there. A seek would only interrupt it.
            self.rename(&entry);
        } else {
            // What starts by itself starts at its beginning.
            self.play(entry, false);
        }
        if let Some(current) = &mut self.current {
            current.automatic = true;
        }
        true
    }

    /// Opens the next video of the folder, if the user wants that. Pictures between them are left
    /// out, because nothing would end them.
    fn go_on_with_video(&mut self) -> bool {
        if self.shown.page != Some(Page::Video) || !self.settings.is_on(Id::NextVideo) {
            return false;
        }
        let is_video = |entry: &Entry| formats::kind_of(&entry.path) == Some(Kind::Video);
        let next = self.queue.next_where(is_video);
        let Some(entry) = next.and_then(|number| self.queue.go_to(number)).cloned() else {
            return false;
        };
        self.forward = true;
        self.play(entry, false);
        if let Some(current) = &mut self.current {
            current.automatic = true;
        }
        true
    }

    /// Tells the sound thread whether another song starts by itself when the open one ends. Its
    /// device then goes on to that song without a gap.
    pub fn note_follower(&self) {
        let is_song = |entry: &Entry| formats::kind_of(&entry.path) == Some(Kind::Audio);
        let follows = self.shown.page == Some(Page::Sound)
            && !self.options.exit_at_end
            && !self.stage.is_paused()
            && self.organising.renaming.is_none()
            && self.queue.goes_on()
            && self.queue.repeat() != Repeat::One
            && self.part.ends().is_none()
            && self
                .queue
                .current()
                .is_some_and(|entry| entry.end.is_none())
            && self.queue.neighbour(true).is_some_and(is_song);
        self.stage.set_follows(follows);
    }

    /// Puts a song or video at the end of the list.
    pub fn add_to_list(&mut self, path: PathBuf) {
        match formats::kind_of(&path) {
            Some(Kind::Audio | Kind::Video) => self.queue.add(Entry::file(path)),
            _ => self.note(tr("Only music and videos can be added to the list").into()),
        }
    }

    /// Saves the list beside its first file, under a name that no file has yet.
    pub fn save_list(&mut self) {
        let entries = self.queue.entries();
        let Some(folder) = entries.first().and_then(|entry| entry.path.parent()) else {
            return;
        };
        let name = match self.queue.name() {
            "" => folder
                .file_name()
                .map_or("Playlist".into(), |name| name.to_string_lossy()),
            name => name.into(),
        };
        let name = name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*', '.'], "_");
        let path = panels::free_name(&folder.join(format!("{name}.m3u8")), "new", "m3u8");
        match playlist::write(&path, entries) {
            Ok(()) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                self.note(trf("Saved {}", &[&name.to_string_lossy()]));
            }
            Err(problem) => self.note(crate::sentence(&problem)),
        }
    }

    /// The song or video has ended. Returns whether something plays now.
    pub fn end_entry(&mut self) -> bool {
        // Nothing moves on while a new name is typed.
        let is_named = self.organising.renaming.is_some();
        if self.file.is_none() || self.stage.is_paused() || is_named {
            return false;
        }
        if self.repeat_from_end() {
            return true;
        }
        if self.queue.repeat() == Repeat::One && self.has_time() {
            self.restart();
            return true;
        }
        self.go_on()
    }

    /// Whether the current entry has ended and nothing follows.
    pub fn is_at_end(&self) -> bool {
        let end = self.queue.current().and_then(|entry| entry.end);
        self.stage.is_at_end() || end.is_some_and(|end| self.stage.position() >= end)
    }

    /// Ends a song that is only a part of its file. Returns when to look again.
    pub fn follow_songs(&mut self, now: Instant) -> Option<Instant> {
        let end = self.queue.current()?.end?;
        let is_quiet = self.file.is_none() || self.dragging.is_some() || self.stage.is_paused();
        if is_quiet || self.stage.is_at_end() {
            return None;
        }
        // After a seek, the position is already the new one.
        let left = end - self.stage.position();
        if left <= 0.0 {
            if self.end_entry() {
                return Some(now + SONG_STEP);
            }
            // Something else follows in the file, but it was shuffled to an earlier place.
            self.stage.set_paused(true);
            return None;
        }
        let left = Duration::try_from_secs_f64(left).ok()?;
        now.checked_add(left.max(SONG_STEP))
    }

    /// Whether a video or music is open.
    pub fn has_time(&self) -> bool {
        matches!(self.file, Some(Opened::Media(_)))
    }

    /// Where in the file the current entry starts, in seconds.
    pub fn start(&self) -> f64 {
        self.queue.current().map_or(0.0, |entry| entry.start)
    }

    /// Seconds from the start of the current entry.
    pub fn position(&self) -> f64 {
        self.stage.position() - self.start()
    }

    /// How long the current entry is, in seconds.
    pub fn duration(&self) -> Option<f64> {
        let end = self.queue.current().and_then(|entry| entry.end);
        Some(end.or(self.shown.duration)? - self.start())
    }
}
