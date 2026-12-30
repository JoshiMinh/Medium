// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What was shown before: recording it, going on there, and forgetting it.

use medium_core::i18n::tr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use medium_core::formats::{self, Kind};
use medium_core::history::{Card, Change, Record};
use medium_core::playlist::Entry;
use medium_core::settings::Id;
use medium_ui::{Page, Recent};

use crate::opening::Opened;
use crate::{App, Current, Event};

/// How often the place in a file that plays is saved, in case the program ends without saying.
const KEEP_EVERY: Duration = Duration::from_secs(10);

/// How long a second "Clear history" counts.
const CONFIRM: Duration = Duration::from_secs(5);

/// The kinds that the start page has cards for, in their order.
pub const RECENT: [Kind; 3] = [Kind::Video, Kind::Audio, Kind::Picture];

/// The history holds whole paths.
fn full(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.into())
}

/// The file was moved or deleted. If its folder is missing too, its drive may only be away.
pub fn is_gone(path: &Path) -> bool {
    !path.exists() && full(path).parent().is_some_and(Path::is_dir)
}

/// Milliseconds since 1970.
fn now() -> u64 {
    let passed = SystemTime::now().duration_since(UNIX_EPOCH);
    passed.map_or(0, |passed| passed.as_millis() as u64)
}

impl Current {
    /// In seconds from its start, or 0 if unknown.
    fn duration(&self, file: &Opened) -> f64 {
        let end = self.end.or(file.duration());
        end.map_or(0.0, |end| (end - self.start).max(0.0))
    }
}

impl App {
    /// Whether what is opened now is recorded, and what was opened before is used.
    pub fn remembers(&self) -> bool {
        !self.private && self.settings.is_on(Id::History)
    }

    /// Makes a file start where the user stopped inside it. Called before it opens.
    pub fn resume(&mut self, current: &mut Current) {
        if !self.remembers() {
            return;
        }
        // Another window may have played it since.
        self.history.refresh();
        let path = full(&current.path);
        let record = self.history.known().find(&path);
        let record = record.filter(|record| record.is_about(&path, current.start));
        if let Some(at) = record.and_then(Record::resume_at) {
            current.time = current.start + at;
            current.resumed = Some(at);
        }
    }

    /// A playlist starts at the top, unless the user stopped inside a film or long recording of
    /// it.
    pub fn go_to_unfinished(&mut self) {
        let Some(list) = self.list.as_deref().filter(|_| self.remembers()) else {
            return;
        };
        let last = self.history.known().newest_of(&full(list));
        let Some(last) = last.filter(|record| record.resume_at().is_some()) else {
            return;
        };
        let mut entries = self.queue.entries().iter();
        let at = entries.position(|entry| last.is_about(&full(&entry.path), entry.start));
        if let Some(at) = at {
            self.queue.go_to(at + 1);
        }
    }

    /// Records that the open file is shown.
    pub fn record_shown(&mut self) {
        if !self.remembers() {
            return;
        }
        // Another window may have marked places in it.
        self.bookmarks.refresh();
        let (Some(current), Some(file)) = (&mut self.current, &self.file) else {
            return;
        };
        let kind = match file.page() {
            Page::Video => Kind::Video,
            Page::Sound => Kind::Audio,
            _ => Kind::Picture,
        };
        let list = self.list.as_deref().filter(|_| self.queue.is_playlist());
        let duration = current.duration(file);
        let position = match duration > 0.0 {
            true => (self.stage.position() - current.start).max(0.0),
            false => 0.0,
        };
        current.kept = true;
        let record = Record {
            path: full(&current.path),
            kind,
            opened: now(),
            start: current.start,
            position,
            duration,
            list: list.map(full),
            // The folder is not read yet.
            count: list.map_or(0, |_| self.queue.entries().len()),
        };
        self.history.note(Change::Seen(record));
    }

    /// Records how many files like the open one are in its folder, now that it has been read.
    pub fn record_count(&mut self) {
        let current = self.current.as_ref().filter(|current| current.kept);
        let Some(current) = current.filter(|_| self.remembers()) else {
            return;
        };
        let path = full(&current.path);
        let Some(kind) = self.history.known().find(&path).map(|record| record.kind) else {
            return;
        };
        let of_kind = |entry: &&Entry| formats::kind_of(&entry.path) == Some(kind);
        let count = self.queue.entries().iter().filter(of_kind).count();
        self.history.note(Change::Counted { path, count });
    }

    /// Records how far the open video or music was played.
    pub fn keep_position(&mut self) {
        let current = self.current.as_ref().filter(|current| current.kept);
        let Some(current) = current.filter(|_| self.remembers()) else {
            return;
        };
        let Some(file @ Opened::Media(_)) = &self.file else {
            return;
        };
        let duration = current.duration(file);
        let position = (self.stage.position() - current.start).max(0.0);
        let path = full(&current.path);
        let known = self.history.known().find(&path);
        // Nothing to write while it stands still.
        if known.is_some_and(|record| (record.position - position).abs() < 0.5) {
            return;
        }
        self.history.note(Change::Stopped {
            path,
            position,
            duration,
        });
    }

    /// Keeps the place of what plays, now and then and when it stops. Returns when to look again.
    pub fn follow_position(&mut self, now: Instant) -> Option<Instant> {
        let is_media = matches!(self.file, Some(Opened::Media(_)));
        let is_playing = is_media && !self.stage.is_paused() && !self.stage.is_at_end();
        match self.kept_at {
            None if is_playing => self.kept_at = Some(now),
            Some(at) if !is_playing || now >= at + KEEP_EVERY => {
                self.keep_position();
                self.kept_at = is_playing.then_some(now);
            }
            _ => {}
        }
        self.kept_at.map(|at| at + KEEP_EVERY)
    }

    pub fn toggle_private(&mut self) {
        // What was watched until now counts.
        self.keep_position();
        self.private = !self.private;
        self.confirm_clear = None;
        self.note(match self.private {
            true => tr("Private mode: nothing is remembered").into(),
            false => tr("Private mode is off").into(),
        });
        self.set_title(None);
    }

    /// The first time only asks to do it again.
    pub fn clear_history(&mut self) {
        let now = Instant::now();
        if self.confirm_clear.take().is_none_or(|until| until <= now) {
            self.confirm_clear = Some(now + CONFIRM);
            return self.note(tr("Clear history once more to forget everything").into());
        }
        self.history.note(Change::Clear);
        self.history.save();
        self.bookmarks.clear();
        if let Some(current) = &mut self.current {
            current.kept = false;
        }
        self.note(tr("The history is cleared").into());
    }

    /// Removes from the history what a card of the start page stands for.
    pub fn forget_card(&mut self, number: usize) {
        let card = self.recent_records().get(number).copied().flatten();
        if let Some(change) = card.map(Record::removal) {
            self.forget(change);
        }
    }

    /// Removes some of the history. Places that were marked in those files go with it.
    pub fn forget(&mut self, change: Change) {
        if !self.remembers() {
            return;
        }
        let known = self.history.known().records().iter();
        let before: Vec<PathBuf> = known.map(|record| record.path.clone()).collect();
        self.history.note(change);
        self.history.save();
        for path in before {
            if self.history.known().find(&path).is_none() {
                self.bookmarks.forget(&path);
            }
        }
        // The list of recent files may be open.
        let files = self.recent_files();
        if let Some(palette) = &mut self.palette {
            palette.files = files.into();
        }
        self.note(tr("Removed from the history").into());
    }

    /// What to open for the card of a kind.
    pub fn recent_path(&self, kind: Kind) -> Option<PathBuf> {
        let record = self.history.known().newest(kind);
        let record = record.filter(|_| self.remembers())?;
        Some(record.source().into())
    }

    /// What was opened before, the latest first, each file once.
    pub fn recent_files(&self) -> Vec<(PathBuf, Kind)> {
        if !self.remembers() {
            return Vec::new();
        }
        let mut records: Vec<_> = self.history.known().records().iter().collect();
        records.sort_by_key(|record| std::cmp::Reverse(record.opened));
        let mut files: Vec<(PathBuf, Kind)> = Vec::new();
        for record in records {
            let path = PathBuf::from(record.source());
            if !files.iter().any(|(known, _)| *known == path) {
                files.push((path, record.kind));
            }
        }
        files
    }

    pub fn recent(&self) -> Recent {
        let card = |kind| {
            let record = self.history.known().newest(kind);
            let record = record.filter(|_| self.remembers())?;
            let mut card = record.card();
            card.is_missing = self.missing.iter().any(|path| path == record.source());
            Some(card)
        };
        Recent {
            covers: self.covers_of(self.recent_records()),
            cards: RECENT.map(card),
            more: self.another_recent(),
            private: self.private,
            on: self.settings.is_on(Id::History),
            any: !self.history.known().is_empty() || !self.bookmarks.is_empty(),
            confirms_clear: self.confirm_clear.is_some(),
        }
    }

    /// What the cards of the start page stand for: the newest of each kind, and then the newest of
    /// what none of those shows.
    pub fn recent_records(&self) -> [Option<&Record>; 4] {
        if !self.remembers() {
            return [None; 4];
        }
        let known = self.history.known();
        let [video, music, pictures] = RECENT.map(|kind| known.newest(kind));
        [video, music, pictures, self.another_record()]
    }

    /// The newest of what the three cards of the kinds don't show.
    fn another_record(&self) -> Option<&Record> {
        if !self.remembers() {
            return None;
        }
        let known = self.history.known();
        let shown = RECENT.map(|kind| known.newest(kind).map(|record| record.source()));
        let others = known.records().iter();
        let others = others.filter(|record| !shown.contains(&Some(record.source())));
        others.max_by_key(|record| record.opened)
    }

    fn another_recent(&self) -> Option<(Kind, String, Card)> {
        let record = self.another_record()?;
        let mut card = record.card();
        card.is_missing = self.missing.iter().any(|path| path == record.source());
        let path = record.source().to_str()?.to_string();
        Some((record.kind, path, card))
    }

    /// Looks on other threads whether the files of the cards are still there. A drive that is not
    /// connected can take long to say no.
    pub fn check_recent(&self) {
        let more = self
            .another_recent()
            .map(|(_, path, _)| PathBuf::from(path));
        let paths = RECENT.into_iter().filter_map(|kind| self.recent_path(kind));
        for path in paths.chain(more) {
            let events = self.events.clone();
            std::thread::spawn(move || {
                if !path.exists() {
                    let _ = events.send_event(Event::Missing(path));
                }
            });
        }
    }
}
