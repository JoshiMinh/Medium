// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What was shown before: where to go on with it, and what the start page offers. Only the rules and
//! the format of the file. The app reads and writes it.
//!
//! The file has one line for each file that was shown, so that a damaged line loses only that one.

use crate::i18n::{tr, trf};
use std::fmt::Write;
use std::path::{Path, PathBuf};

use crate::formats::Kind;

/// The first line of the file. A later version of the format has a higher number.
const HEADER: &str = "history 1";

/// How many are kept of each kind. The oldest are forgotten.
const MOST: usize = 200;

/// Shorter videos always start from the beginning, in seconds.
const LONG_VIDEO: f64 = 5.0 * 60.0;
/// Shorter sound files are songs. Longer ones are books, talks or mixes, which one goes on with.
const LONG_SOUND: f64 = 20.0 * 60.0;
/// Someone who stopped earlier than this has not begun.
const LEAST_BEGUN: f64 = 30.0;
/// Almost finished: within this part of the end, and at least within this many seconds.
const END_PART: f64 = 0.05;
const END_TIME: f64 = 30.0;

/// The names of the kinds in the file.
const KINDS: [(&str, Kind); 3] = [
    ("video", Kind::Video),
    ("music", Kind::Audio),
    ("picture", Kind::Picture),
];

/// What is known about one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub path: PathBuf,
    pub kind: Kind,
    /// When it was last shown, in milliseconds since 1970.
    pub opened: u64,
    /// Where in the file the song starts, in seconds. Above 0 only for songs of a cue sheet.
    pub start: f64,
    /// How far it was played, in seconds from that start.
    pub position: f64,
    /// Also from that start. 0 if it is unknown, and for pictures.
    pub duration: f64,
    /// The playlist it was played in.
    pub list: Option<PathBuf>,
    /// How many of its kind are in its folder or playlist. 0 if that is unknown.
    pub count: usize,
}

/// What a card of the start page says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub title: String,
    pub detail: String,
    /// How much was played, from 0 to 1, if one would go on there.
    pub progress: Option<f64>,
    /// The file is not there.
    pub is_missing: bool,
    /// It stands for more than one file: a playlist, or the songs or pictures of a folder.
    pub is_stack: bool,
}

impl Record {
    /// Whether it is long enough to go on with, and not almost finished.
    pub fn is_unfinished(&self) -> bool {
        let long = match self.kind {
            Kind::Video => LONG_VIDEO,
            Kind::Audio => LONG_SOUND,
            Kind::Picture => return false,
        };
        let end = self.duration - (self.duration * END_PART).max(END_TIME);
        self.duration >= long && self.position < end
    }

    /// Where to go on, in seconds from its start. Nothing, if it should start from the beginning.
    pub fn resume_at(&self) -> Option<f64> {
        (self.is_unfinished() && self.position >= LEAST_BEGUN).then_some(self.position)
    }

    /// The playlist if there is one, otherwise the file itself. It is what the user opened.
    pub fn source(&self) -> &Path {
        self.list.as_deref().unwrap_or(&self.path)
    }

    /// Whether this is about that song of that file.
    pub fn is_about(&self, path: &Path, start: f64) -> bool {
        self.path == path && (self.start - start).abs() < 0.01
    }

    /// Whether its card stands for more than this file: a playlist, or the songs or pictures of a
    /// folder. A video in a folder is still shown as itself.
    fn is_stack(&self) -> bool {
        self.count > 1 && (self.kind != Kind::Video || self.list.is_some())
    }

    /// The change that forgets all that its card stands for, so that nothing of it takes its place.
    pub fn removal(&self) -> Change {
        if let Some(list) = &self.list {
            return Change::Forget(list.clone());
        }
        match self.path.parent().filter(|_| self.is_stack()) {
            Some(folder) => Change::ForgetFolder {
                folder: folder.into(),
                kind: self.kind,
            },
            None => Change::Forget(self.path.clone()),
        }
    }

    pub fn card(&self) -> Card {
        let stem = |path: &Path| {
            let stem = path.file_stem().unwrap_or(path.as_os_str());
            stem.to_string_lossy().into_owned()
        };
        // The root of a drive has no name of its own.
        let folder = || {
            let folder = self.path.parent().unwrap_or(&self.path);
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            name.to_string_lossy().into_owned()
        };
        let is_stack = self.is_stack();
        if let Some(at) = self.resume_at() {
            return Card {
                title: stem(&self.path),
                detail: left(self.duration - at),
                progress: Some(at / self.duration),
                is_missing: false,
                is_stack,
            };
        }
        let (title, detail) = match self.kind {
            Kind::Video => (stem(&self.path), folder()),
            Kind::Audio | Kind::Picture => {
                let is_music = self.kind == Kind::Audio;
                let detail = match self.count {
                    0 => String::new(),
                    1 if is_music => tr("1 song").into(),
                    1 => tr("1 picture").into(),
                    count if is_music => trf("{} songs", &[&count]),
                    count => trf("{} pictures", &[&count]),
                };
                (self.list.as_deref().map_or_else(folder, stem), detail)
            }
        };
        Card {
            title,
            detail,
            is_stack,
            ..Card::default()
        }
    }

    /// Nothing, if the file can't hold it: a path with a tab or line end, or one that is not text.
    fn line(&self) -> Option<String> {
        let kind = KINDS.iter().find(|(_, kind)| *kind == self.kind)?.0;
        let text = |path: &Path| {
            let text = path.to_str()?;
            (!text.contains(['\t', '\n', '\r'])).then(|| text.to_string())
        };
        let list = match &self.list {
            Some(list) => text(list)?,
            None => String::new(),
        };
        Some(format!(
            "{kind}\t{}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}\t{list}",
            self.opened,
            self.start,
            self.position,
            self.duration,
            self.count,
            text(&self.path)?,
        ))
    }

    fn from_line(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split('\t').collect();
        let [kind, opened, start, position, duration, count, path, list] = fields[..] else {
            return None;
        };
        let seconds = |text: &str| {
            let number: f64 = text.parse().ok()?;
            (number.is_finite() && number >= 0.0).then_some(number)
        };
        Some(Self {
            kind: KINDS.iter().find(|(name, _)| *name == kind)?.1,
            opened: opened.parse().ok()?,
            start: seconds(start)?,
            position: seconds(position)?,
            duration: seconds(duration)?,
            count: count.parse().ok()?,
            path: (!path.is_empty()).then(|| path.into())?,
            list: (!list.is_empty()).then(|| list.into()),
        })
    }
}

/// How much is left, rounded up to minutes.
fn left(seconds: f64) -> String {
    let minutes = (seconds / 60.0).ceil().max(1.0) as u64;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => trf("{} min left", &[&minutes]),
        (hours, 0) => trf("{} h left", &[&hours]),
        (hours, minutes) => trf("{} h {} min left", &[&hours, &minutes]),
    }
}

/// One thing that happened. The file is changed by these, so that two windows don't undo each
/// other's changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// A file is shown now. Replaces what was known about it.
    Seen(Record),
    /// It was played up to here. Says nothing about a file that is not known.
    Stopped {
        path: PathBuf,
        position: f64,
        duration: f64,
    },
    /// How many of its kind are beside it is known now.
    Counted { path: PathBuf, count: usize },
    /// Forgets a file, or a playlist and what was played in it.
    Forget(PathBuf),
    /// Forgets what was shown of one kind in a folder, outside of playlists.
    ForgetFolder { folder: PathBuf, kind: Kind },
    /// Forgets everything.
    Clear,
}

/// What a file contains, also that of the bookmarks.
#[derive(Debug, PartialEq)]
pub enum Contents<T = History> {
    /// What was looked for. The number says how much of it can't be read.
    Read(T, usize),
    /// One that only a newer version understands.
    Newer,
    /// Something else, or a history that is damaged from the start.
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    records: Vec<Record>,
}

impl History {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn find(&self, path: &Path) -> Option<&Record> {
        self.records.iter().find(|record| record.path == path)
    }

    /// The one of a kind that was shown last.
    pub fn newest(&self, kind: Kind) -> Option<&Record> {
        let of_kind = self.records.iter().filter(|record| record.kind == kind);
        of_kind.max_by_key(|record| record.opened)
    }

    /// What was shown last of a playlist.
    pub fn newest_of(&self, list: &Path) -> Option<&Record> {
        let of_list = self.records.iter();
        let of_list = of_list.filter(|record| record.list.as_deref() == Some(list));
        of_list.max_by_key(|record| record.opened)
    }

    fn find_mut(&mut self, path: &Path) -> Option<&mut Record> {
        self.records.iter_mut().find(|record| record.path == path)
    }

    pub fn apply(&mut self, change: &Change) {
        match change {
            Change::Seen(new) => {
                let mut new = new.clone();
                if new.line().is_none() {
                    return;
                }
                if let Some(at) = self.records.iter().position(|old| old.path == new.path) {
                    let old = self.records.remove(at);
                    // The folder may not have been read yet.
                    if new.count == 0 {
                        new.count = old.count;
                    }
                }
                let kind = new.kind;
                self.records.push(new);
                self.trim(kind);
            }
            Change::Stopped {
                path,
                position,
                duration,
            } => {
                if let Some(record) = self.find_mut(path) {
                    (record.position, record.duration) = (*position, *duration);
                }
            }
            Change::Counted { path, count } => {
                if let Some(record) = self.find_mut(path) {
                    record.count = *count;
                }
            }
            Change::Forget(path) => self
                .records
                .retain(|record| record.path != *path && record.list.as_ref() != Some(path)),
            Change::ForgetFolder { folder, kind } => self.records.retain(|record| {
                record.kind != *kind
                    || record.list.is_some()
                    || record.path.parent() != Some(folder.as_path())
            }),
            Change::Clear => self.records.clear(),
        }
    }

    /// Forgets the oldest of a kind if there are too many.
    fn trim(&mut self, kind: Kind) {
        let of_kind = |record: &&Record| record.kind == kind;
        while self.records.iter().filter(of_kind).count() > MOST {
            let oldest = self.records.iter().enumerate();
            let oldest = oldest.filter(|(_, record)| record.kind == kind);
            let oldest = oldest.min_by_key(|(_, record)| record.opened);
            let Some((at, _)) = oldest else {
                return;
            };
            self.records.remove(at);
        }
    }

    pub fn read(bytes: &[u8]) -> Contents {
        let mut lines = bytes
            .split(|byte| *byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
        let first = lines.next().unwrap_or_default();
        if bytes.is_empty() {
            return Contents::Read(Self::default(), 0);
        }
        if first != HEADER.as_bytes() {
            let version = std::str::from_utf8(first).ok();
            let version = version.and_then(|line| line.strip_prefix("history "));
            return match version.and_then(|number| number.parse::<u32>().ok()) {
                Some(2..) => Contents::Newer,
                _ => Contents::Unknown,
            };
        }
        let (mut history, mut damaged) = (Self::default(), 0);
        for line in lines.filter(|line| !line.is_empty()) {
            let record = std::str::from_utf8(line).ok().and_then(Record::from_line);
            match record {
                Some(record) => history.apply(&Change::Seen(record)),
                None => damaged += 1,
            }
        }
        Contents::Read(history, damaged)
    }

    pub fn write(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for line in self.records.iter().filter_map(Record::line) {
            let _ = writeln!(text, "{line}");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(path: &str, kind: Kind, opened: u64) -> Record {
        Record {
            path: path.into(),
            kind,
            opened,
            start: 0.0,
            position: 0.0,
            duration: 0.0,
            list: None,
            count: 0,
        }
    }

    fn at(kind: Kind, position: f64, duration: f64) -> Option<f64> {
        Record {
            position,
            duration,
            ..record("a", kind, 1)
        }
        .resume_at()
    }

    #[test]
    fn goes_on_with_long_files_that_are_neither_new_nor_finished() {
        let video = |position, duration| at(Kind::Video, position, duration);
        // Too short, then just long enough.
        assert_eq!(video(100.0, 299.0), None);
        assert_eq!(video(100.0, 300.0), Some(100.0));
        // Not begun yet.
        assert_eq!(video(29.9, 3600.0), None);
        assert_eq!(video(30.0, 3600.0), Some(30.0));
        // The last 5% of two hours are 6 minutes.
        assert_eq!(video(6839.0, 7200.0), Some(6839.0));
        assert_eq!(video(6840.0, 7200.0), None);
        // Of 6 minutes, at least the last 30 s.
        assert_eq!(video(329.0, 360.0), Some(329.0));
        assert_eq!(video(330.0, 360.0), None);
        assert_eq!(video(360.0, 360.0), None);
        assert_eq!(video(100.0, 0.0), None);
        // Songs start at the beginning, books and mixes don't.
        assert_eq!(at(Kind::Audio, 600.0, 1199.0), None);
        assert_eq!(at(Kind::Audio, 600.0, 1200.0), Some(600.0));
        assert_eq!(at(Kind::Picture, 600.0, 3600.0), None);
    }

    #[test]
    fn removing_a_card_forgets_all_that_it_stands_for() {
        let song = |path: &str, opened| Record {
            count: 2,
            ..record(path, Kind::Audio, opened)
        };
        let listed = Record {
            list: Some("/music/mix.m3u".into()),
            ..song("/music/c.mp3", 4)
        };
        let mut history = History::default();
        history.apply(&Change::Seen(song("/music/a.mp3", 1)));
        history.apply(&Change::Seen(song("/music/b.mp3", 2)));
        history.apply(&Change::Seen(record("/music/film.mkv", Kind::Video, 3)));
        history.apply(&Change::Seen(listed));
        let paths = |history: &History| -> Vec<PathBuf> {
            history
                .records()
                .iter()
                .map(|record| record.path.clone())
                .collect()
        };
        // The songs of the folder, not its video, nor what a playlist played there.
        let folder = history
            .find(Path::new("/music/b.mp3"))
            .map(Record::removal)
            .unwrap();
        history.apply(&folder);
        let left = ["/music/film.mkv", "/music/c.mp3"].map(PathBuf::from);
        assert_eq!(paths(&history), left);
        // A playlist goes as a whole, and a video alone.
        for kind in [Kind::Audio, Kind::Video] {
            let removal = history.newest(kind).map(Record::removal).unwrap();
            history.apply(&removal);
        }
        assert!(history.is_empty());
    }

    #[test]
    fn what_is_written_can_be_read() {
        let mut history = History::default();
        let full = Record {
            start: 1.5,
            position: 42.125,
            duration: 3600.0,
            list: Some(r"C:\music\Low Tide.m3u".into()),
            count: 7,
            ..record(r"C:\music\a song.flac", Kind::Audio, 5)
        };
        history.apply(&Change::Seen(full));
        history.apply(&Change::Seen(record("/films/Fähre.mkv", Kind::Video, 6)));
        history.apply(&Change::Seen(record("b.png", Kind::Picture, 7)));
        let text = history.write();
        assert!(text.starts_with("history 1\n"));
        assert_eq!(
            History::read(text.as_bytes()),
            Contents::Read(history.clone(), 0)
        );
        // Also after an editor changed the line ends.
        let windows = text.replace('\n', "\r\n");
        assert_eq!(
            History::read(windows.as_bytes()),
            Contents::Read(history, 0)
        );
        // What the file can't hold is left out.
        let mut history = History::default();
        history.apply(&Change::Seen(record("a\tb", Kind::Video, 1)));
        history.apply(&Change::Seen(record("a\nb", Kind::Video, 1)));
        assert!(history.is_empty());
    }

    #[test]
    fn a_damaged_file_loses_only_the_damaged_lines() {
        let good = "video\t1\t0\t10\t600\t0\tfilm.mkv\t";
        let mut bytes =
            format!("history 1\n{good}\nnonsense\nvideo\t1\t0\tNaN\t0\t0\tx\t\n").into_bytes();
        bytes.extend(b"picture\t2\t0\t0\t0\t0\t\xff\xfe\t\n");
        // Cut off in the middle.
        bytes.extend(b"music\t3\t0\t0");
        let Contents::Read(history, damaged) = History::read(&bytes) else {
            panic!("not a history");
        };
        assert_eq!((history.records().len(), damaged), (1, 4));
        assert_eq!(history.records()[0].path, Path::new("film.mkv"));

        assert_eq!(History::read(b""), Contents::Read(History::default(), 0));
        assert_eq!(History::read(b"history 2\nwhatever"), Contents::Newer);
        for other in [&b"history"[..], b"history 0", b"\0\0\0\0", b"[settings]\n"] {
            assert_eq!(History::read(other), Contents::Unknown, "{other:?}");
        }
        // Random damage never ends the program.
        let mut history = History::default();
        history.apply(&Change::Seen(record("a.mp4", Kind::Video, 1)));
        history.apply(&Change::Seen(record("b.mp3", Kind::Audio, 2)));
        let whole = history.write().into_bytes();
        let mut random = 1_u64;
        for _ in 0..20_000 {
            let mut bytes = whole.clone();
            for _ in 0..1 + random % 4 {
                random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
                let at = (random >> 33) as usize % bytes.len();
                match random % 3 {
                    0 => bytes[at] = (random >> 8) as u8,
                    1 => bytes.insert(at, b"\t\n\0-9e"[(random >> 8) as usize % 6]),
                    _ => bytes.truncate(at.max(1)),
                }
            }
            if let Contents::Read(found, _) = History::read(&bytes) {
                found.records().iter().for_each(|record| {
                    record.card();
                });
            }
        }
    }

    #[test]
    fn changes_add_up() {
        let mut history = History::default();
        let stopped = |path: &str, position| Change::Stopped {
            path: path.into(),
            position,
            duration: 600.0,
        };
        // Nothing is known about it yet.
        history.apply(&stopped("a", 5.0));
        assert!(history.is_empty());
        let first = Record {
            count: 3,
            ..record("a", Kind::Video, 1)
        };
        history.apply(&Change::Seen(first));
        history.apply(&stopped("a", 100.0));
        assert_eq!(
            history.find(Path::new("a")).unwrap().resume_at(),
            Some(100.0)
        );
        // Shown again, before its folder was read.
        history.apply(&Change::Seen(record("a", Kind::Video, 2)));
        assert_eq!(
            (history.records().len(), history.records()[0].count),
            (1, 3)
        );
        history.apply(&Change::Counted {
            path: "a".into(),
            count: 4,
        });
        assert_eq!(history.records()[0].count, 4);
        let listed = Record {
            list: Some("list.m3u".into()),
            ..record("b", Kind::Audio, 3)
        };
        history.apply(&Change::Seen(listed));
        assert_eq!(history.newest_of(Path::new("list.m3u")).unwrap().opened, 3);
        assert_eq!(history.newest(Kind::Video).unwrap().opened, 2);
        history.apply(&Change::Forget("list.m3u".into()));
        assert_eq!(history.records().len(), 1);
        history.apply(&Change::Clear);
        assert!(history.is_empty());
    }

    #[test]
    fn the_oldest_of_a_kind_are_forgotten() {
        let mut history = History::default();
        history.apply(&Change::Seen(record("film", Kind::Video, 0)));
        for i in 1..=MOST as u64 + 5 {
            history.apply(&Change::Seen(record(&i.to_string(), Kind::Picture, i)));
        }
        assert_eq!(history.records().len(), MOST + 1);
        assert!(history.find(Path::new("5")).is_none());
        assert!(history.find(Path::new("6")).is_some());
        // Many pictures don't push out a film.
        assert!(history.find(Path::new("film")).is_some());
    }

    #[test]
    fn cards_say_what_was_shown() {
        let film = Record {
            position: 5047.0,
            duration: 7900.0,
            ..record("films/The Last Ferry.mkv", Kind::Video, 1)
        };
        let card = film.card();
        assert_eq!(
            (card.title.as_str(), card.detail.as_str()),
            ("The Last Ferry", "48 min left")
        );
        assert!((card.progress.unwrap() - 0.639).abs() < 0.001);
        let clip = record("films/clip.mp4", Kind::Video, 1).card();
        assert_eq!(
            (clip.title.as_str(), clip.detail.as_str()),
            ("clip", "films")
        );
        let song = Record {
            list: Some("lists/Low Tide.m3u".into()),
            count: 7,
            ..record("music/a.mp3", Kind::Audio, 1)
        };
        let card = song.card();
        assert_eq!(
            (card.title.as_str(), card.detail.as_str(), card.progress),
            ("Low Tide", "7 songs", None)
        );
        let picture = Record {
            count: 1,
            ..record("Lake trip/1.jpg", Kind::Picture, 1)
        };
        let card = picture.card();
        assert_eq!(
            (card.title.as_str(), card.detail.as_str()),
            ("Lake trip", "1 picture")
        );
        assert_eq!(left(20.0), "1 min left");
        assert_eq!(left(3600.0), "1 h left");
        assert_eq!(left(4000.0), "1 h 7 min left");
    }
}
