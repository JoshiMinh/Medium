// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Places that the user marked in videos and music. Only the rules and the format of the file. The
//! app reads and writes it.
//!
//! The file has one line for each file with bookmarks: its path, then the times in seconds, with
//! tabs between them. The file that was marked last comes last.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use crate::history::Contents;

/// The first line of the file. A later version of the format has a higher number.
const HEADER: &str = "bookmarks 1";

/// How many files can have bookmarks. Those marked longest ago are forgotten.
const MOST_FILES: usize = 200;
/// How many one file can have.
pub const MOST_PER_FILE: usize = 200;
/// Longer paths are not kept, so that the whole file stays small.
const LONGEST_PATH: usize = 4096;
/// No video or music is this long, in seconds.
const LATEST: f64 = 1e7;

/// One thing that happened. The file is changed by these, so that two windows don't undo each
/// other's changes. Times are in seconds from the start of the file.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Add {
        path: PathBuf,
        time: f64,
    },
    Remove {
        path: PathBuf,
        time: f64,
    },
    /// The file has another name or folder now.
    Moved {
        from: PathBuf,
        to: PathBuf,
    },
    Forget(PathBuf),
    /// Forgets everything.
    Clear,
}

#[derive(Clone, Debug, PartialEq)]
struct Marked {
    path: PathBuf,
    /// In order, and never empty.
    times: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bookmarks {
    files: Vec<Marked>,
}

/// Times are kept to the millisecond, as the file holds them.
fn rounded(time: f64) -> Option<f64> {
    (0.0..=LATEST)
        .contains(&time)
        .then(|| (time * 1000.0).round() / 1000.0)
}

/// Whether the file can hold the path: it is text, without tabs or line ends, and not too long.
pub fn can_keep(path: &Path) -> bool {
    path.to_str().is_some_and(|text| {
        !text.is_empty() && text.len() <= LONGEST_PATH && !text.contains(['\t', '\n', '\r'])
    })
}

impl Bookmarks {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The bookmarks of a file, in order.
    pub fn of(&self, path: &Path) -> &[f64] {
        let found = self.files.iter().find(|file| file.path == path);
        found.map_or(&[], |file| &file.times)
    }

    /// The one closest to a time, if it is no further away than `reach`.
    pub fn near(&self, path: &Path, time: f64, reach: f64) -> Option<f64> {
        let times = self.of(path).iter().copied();
        let closest = times.min_by(|a, b| (a - time).abs().total_cmp(&(b - time).abs()));
        closest.filter(|at| (at - time).abs() <= reach)
    }

    fn take(&mut self, path: &Path) -> Option<Marked> {
        let at = self.files.iter().position(|file| file.path == path)?;
        Some(self.files.remove(at))
    }

    /// Puts a file at the end, if it still has a bookmark, and forgets the oldest if there are too
    /// many.
    fn put(&mut self, file: Marked) {
        if !file.times.is_empty() {
            self.files.push(file);
        }
        if self.files.len() > MOST_FILES {
            self.files.remove(0);
        }
    }

    fn add(&mut self, path: &Path, time: f64) {
        let Some(time) = rounded(time).filter(|_| can_keep(path)) else {
            return;
        };
        let mut file = self.take(path).unwrap_or_else(|| Marked {
            path: path.into(),
            times: Vec::new(),
        });
        let at = file.times.partition_point(|other| *other < time);
        if file.times.get(at) != Some(&time) && file.times.len() < MOST_PER_FILE {
            file.times.insert(at, time);
        }
        self.put(file);
    }

    pub fn apply(&mut self, change: &Change) {
        match change {
            Change::Add { path, time } => self.add(path, *time),
            Change::Remove { path, time } => {
                let (Some(mut file), Some(time)) = (self.take(path), rounded(*time)) else {
                    return;
                };
                file.times.retain(|other| *other != time);
                self.put(file);
            }
            Change::Moved { from, to } => {
                if !can_keep(to) {
                    return;
                }
                if let Some(mut file) = self.take(from) {
                    // What was there before is not this file.
                    self.take(to);
                    file.path = to.clone();
                    self.put(file);
                }
            }
            Change::Forget(path) => {
                self.take(path);
            }
            Change::Clear => self.files.clear(),
        }
    }

    /// The number says how many lines and times can't be read.
    pub fn read(bytes: &[u8]) -> Contents<Self> {
        let mut lines = bytes
            .split(|byte| *byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
        let first = lines.next().unwrap_or_default();
        if bytes.is_empty() {
            return Contents::Read(Self::default(), 0);
        }
        if first != HEADER.as_bytes() {
            let version = std::str::from_utf8(first).ok();
            let version = version.and_then(|line| line.strip_prefix("bookmarks "));
            return match version.and_then(|number| number.parse::<u32>().ok()) {
                Some(2..) => Contents::Newer,
                _ => Contents::Unknown,
            };
        }
        let (mut bookmarks, mut damaged) = (Self::default(), 0);
        for line in lines.filter(|line| !line.is_empty()) {
            let Ok(line) = std::str::from_utf8(line) else {
                damaged += 1;
                continue;
            };
            let mut fields = line.split('\t');
            let path = Path::new(fields.next().unwrap_or_default());
            let mut good = 0;
            for field in fields {
                match field.parse().ok().and_then(rounded) {
                    Some(time) if can_keep(path) => {
                        bookmarks.add(path, time);
                        good += 1;
                    }
                    _ => damaged += 1,
                }
            }
            if good == 0 {
                damaged += 1;
            }
        }
        Contents::Read(bookmarks, damaged)
    }

    pub fn write(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for file in &self.files {
            let Some(path) = file.path.to_str() else {
                continue;
            };
            text += path;
            for time in &file.times {
                let _ = write!(text, "\t{time:.3}");
            }
            text.push('\n');
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(path: &str, time: f64) -> Change {
        Change::Add {
            path: path.into(),
            time,
        }
    }

    fn with(changes: &[Change]) -> Bookmarks {
        let mut bookmarks = Bookmarks::default();
        changes.iter().for_each(|change| bookmarks.apply(change));
        bookmarks
    }

    #[test]
    fn marks_are_added_found_and_removed() {
        let mut marks = with(&[add("a", 20.0), add("a", 5.0004), add("a", 20.0)]);
        let a = Path::new("a");
        assert_eq!(marks.of(a), [5.0, 20.0]);
        assert_eq!(marks.near(a, 6.5, 2.0), Some(5.0));
        assert_eq!(marks.near(a, 8.0, 2.0), None);
        assert_eq!(marks.near(Path::new("b"), 5.0, 2.0), None);
        let remove = |time| Change::Remove {
            path: "a".into(),
            time,
        };
        marks.apply(&remove(5.0));
        assert_eq!(marks.of(a), [20.0]);
        marks.apply(&remove(20.0));
        assert!(marks.is_empty());
    }

    #[test]
    fn moving_takes_the_marks_along() {
        let mut marks = with(&[add("a", 1.0), add("b", 2.0)]);
        let moved = Change::Moved {
            from: "a".into(),
            to: "b".into(),
        };
        marks.apply(&moved);
        assert_eq!(marks.of(Path::new("b")), [1.0]);
        assert!(marks.of(Path::new("a")).is_empty());
        // Again, as when what is not saved yet is applied to what was read.
        marks.apply(&moved);
        assert_eq!(marks.of(Path::new("b")), [1.0]);
        marks.apply(&Change::Forget("b".into()));
        assert!(marks.is_empty());
    }

    #[test]
    fn the_size_is_bounded() {
        let mut marks = Bookmarks::default();
        for i in 0..MOST_PER_FILE + 5 {
            marks.apply(&add("book", i as f64));
        }
        assert_eq!(marks.of(Path::new("book")).len(), MOST_PER_FILE);
        for i in 1..MOST_FILES {
            marks.apply(&add(&i.to_string(), 1.0));
        }
        // Marking the book again keeps it.
        marks.apply(&Change::Remove {
            path: "book".into(),
            time: 0.0,
        });
        marks.apply(&add("one more", 1.0));
        assert!(marks.of(Path::new("1")).is_empty());
        assert!(!marks.of(Path::new("book")).is_empty());
        for bad in [f64::NAN, f64::INFINITY, -1.0, 1e9] {
            assert_eq!(with(&[add("a", bad)]), Bookmarks::default());
        }
        let long = "x".repeat(LONGEST_PATH + 1);
        for bad in ["", "a\tb", "a\nb", &long] {
            assert_eq!(with(&[add(bad, 1.0)]), Bookmarks::default());
        }
    }

    #[test]
    fn what_is_written_can_be_read_and_damage_never_ends_the_program() {
        let marks = with(&[
            add(r"C:\books\Die Brücke.m4b", 3600.25),
            add(r"C:\books\Die Brücke.m4b", 0.0),
            add("/films/a film.mkv", 12.0),
        ]);
        let text = marks.write();
        assert!(text.starts_with("bookmarks 1\n"));
        for text in [text.clone(), text.replace('\n', "\r\n")] {
            let read = Bookmarks::read(text.as_bytes());
            assert_eq!(read, Contents::Read(marks.clone(), 0));
        }
        let damaged = b"bookmarks 1\nfilm\t1\tnonsense\t2\nno times\n\t4\n\xff\t1\nhalf\t";
        let Contents::Read(read, damage) = Bookmarks::read(damaged) else {
            panic!("not bookmarks");
        };
        assert_eq!(read.of(Path::new("film")), [1.0, 2.0]);
        assert_eq!(read.files.len(), 1);
        assert!(damage >= 4, "{damage}");
        assert_eq!(
            Bookmarks::read(b""),
            Contents::Read(Bookmarks::default(), 0)
        );
        assert_eq!(Bookmarks::read(b"bookmarks 2\nnew"), Contents::Newer);
        for other in [&b"history 1\n"[..], b"\0\0\0", b"bookmarks"] {
            assert_eq!(Bookmarks::read(other), Contents::Unknown, "{other:?}");
        }
        let whole = text.into_bytes();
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
            if let Contents::Read(found, _) = Bookmarks::read(&bytes) {
                let ordered = |times: &[f64]| times.windows(2).all(|two| two[0] < two[1]);
                assert!(found.files.iter().all(|file| ordered(&file.times)));
            }
        }
    }
}
