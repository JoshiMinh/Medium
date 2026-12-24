// Copyright © 2026 StackBase Inc. All rights reserved.

//! The files beside the open one, in the order people expect.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use crate::formats::{self, Kind};

/// What can be reached from a file without choosing another one. Pictures and videos go together,
/// as cameras store them. Music doesn't mix with them, because albums often come with a cover.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    files: Vec<PathBuf>,
    /// Which one is open.
    at: usize,
}

impl Folder {
    /// Reads the folder of a file. The file itself is always part of it, even if it is gone or its
    /// name says nothing about its format.
    pub fn around(file: &Path) -> Self {
        let file = std::path::absolute(file).unwrap_or_else(|_| file.into());
        let is_music = |path: &Path| formats::kind_of(path) == Some(Kind::Audio);
        let wants_music = is_music(&file);
        let entries = file.parent().and_then(|folder| fs::read_dir(folder).ok());
        let mut files: Vec<(String, PathBuf)> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
            .map(|entry| (name(&entry.path()), entry.path()))
            // Names like this are hidden, and macOS puts notes about other files into them.
            .filter(|(name, path)| {
                !name.starts_with('.')
                    && formats::kind_of(path).is_some()
                    && is_music(path) == wants_music
            })
            .collect();
        // On Windows and macOS, the name may be written with other capitals.
        let own = name(&file);
        let is_same = |(name, _): &(String, PathBuf)| *name == own;
        let is_similar = |(name, _): &(String, PathBuf)| name.to_lowercase() == own.to_lowercase();
        if !files.iter().any(is_same) && !files.iter().any(is_similar) {
            files.push((own.clone(), file));
        }
        files.sort_by(|(a, _), (b, _)| compare(a, b));
        let at = files.iter().position(is_same);
        let at = at.or_else(|| files.iter().position(is_similar));
        Self {
            at: at.unwrap_or(0),
            files: files.into_iter().map(|(_, path)| path).collect(),
        }
    }

    /// Which file is open, counted from 1, and how many there are.
    pub fn place(&self) -> Option<(usize, usize)> {
        (!self.files.is_empty()).then(|| (self.at + 1, self.files.len()))
    }

    pub fn neighbour(&self, forward: bool) -> Option<&Path> {
        let at = match forward {
            true => self.at + 1,
            false => self.at.checked_sub(1)?,
        };
        self.files.get(at).map(PathBuf::as_path)
    }

    /// Goes to the next or previous file, unless this is the last or first one.
    pub fn step(&mut self, forward: bool) -> Option<PathBuf> {
        let file = self.neighbour(forward)?.to_path_buf();
        self.at = if forward { self.at + 1 } else { self.at - 1 };
        Some(file)
    }

    /// Goes to a file, or forgets everything if it is somewhere else.
    pub fn go_to(&mut self, file: &Path) {
        match self.files.iter().position(|other| other == file) {
            Some(at) => self.at = at,
            None => *self = Self::default(),
        }
    }
}

/// The subtitle files that belong to a video, by their names: `film.srt` and `film.en.srt`
/// belong to `film.mkv`.
pub fn subtitles_of(video: &Path) -> Vec<PathBuf> {
    let video = std::path::absolute(video).unwrap_or_else(|_| video.into());
    let entries = video.parent().and_then(|folder| fs::read_dir(folder).ok());
    let mut files: Vec<PathBuf> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| formats::is_subtitles(path) && label(path, &video).is_some())
        // Only describes its pictures together with an `idx` file, which opens both.
        .filter(|path| !has_extension(path, "sub"))
        .collect();
    files.sort_by(|a, b| compare(&name(a), &name(b)));
    files
}

fn has_extension(path: &Path, wanted: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(wanted))
}

/// What the name of a subtitle file adds to that of its video, such as `en`. Nothing if the file
/// belongs to something else.
pub fn label(subtitles: &Path, video: &Path) -> Option<String> {
    let [stem, video] = [subtitles, video].map(|path| path.file_stem().unwrap_or_default());
    let [stem, video] = [stem, video].map(|stem| stem.to_string_lossy());
    let (own, rest) = stem.split_at_checked(video.len())?;
    let rest = match rest.strip_prefix('.') {
        Some(rest) => rest,
        None if rest.is_empty() => rest,
        None => return None,
    };
    (own.to_lowercase() == video.to_lowercase()).then(|| rest.into())
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Splits off the digits at the start.
fn split_number(text: &str) -> (&str, &str) {
    let end = text.find(|c: char| !c.is_ascii_digit());
    text.split_at(end.unwrap_or(text.len()))
}

/// Compares names like a person: capitals don't matter, and 2 comes before 10.
fn compare(first: &str, second: &str) -> Ordering {
    let (mut a, mut b) = (first, second);
    loop {
        let (number_a, rest_a) = split_number(a);
        let (number_b, rest_b) = split_number(b);
        let order = if !number_a.is_empty() && !number_b.is_empty() {
            (a, b) = (rest_a, rest_b);
            // Of two numbers without zeros in front, the longer one is larger.
            let [x, y] = [number_a, number_b].map(|n| n.trim_start_matches('0'));
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            let (mut letters_a, mut letters_b) = (a.chars(), b.chars());
            let (Some(x), Some(y)) = (letters_a.next(), letters_b.next()) else {
                // The shorter one comes first. Names that differ only in capitals or zeros still
                // need an order.
                return a.len().cmp(&b.len()).then_with(|| first.cmp(second));
            };
            (a, b) = (letters_a.as_str(), letters_b.as_str());
            x.to_lowercase().cmp(y.to_lowercase())
        };
        if order.is_ne() {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with empty files, which goes away at the end.
    struct Temporary(PathBuf);

    impl Temporary {
        fn new(test: &str, files: &[&str]) -> Self {
            let name = format!("medium-{test}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            for file in files {
                fs::write(folder.join(file), "").unwrap();
            }
            Self(folder)
        }

        fn around(&self, file: &str) -> Folder {
            Folder::around(&self.0.join(file))
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(folder: &Folder) -> Vec<String> {
        folder.files.iter().map(|path| name(path)).collect()
    }

    #[test]
    fn names_are_in_the_order_people_expect() {
        let sorted = [
            "",
            "1.jpg",
            "2.jpg",
            "02.jpg",
            "10.jpg",
            "99999999999999999999999.jpg",
            "a",
            "a1b2",
            "A1b10",
            "a2",
            "Img",
            "img 9",
            "IMG 010",
            "img 11",
            "z",
            "ä",
        ];
        for (i, a) in sorted.iter().enumerate() {
            for (j, b) in sorted.iter().enumerate() {
                if ["2.jpg", "02.jpg"].contains(a) && ["2.jpg", "02.jpg"].contains(b) {
                    // Equal numbers. Any order will do, as long as it is always the same.
                    assert_eq!(compare(a, b), compare(b, a).reverse());
                    continue;
                }
                assert_eq!(compare(a, b), i.cmp(&j), "{a} and {b}");
            }
        }
    }

    #[test]
    fn music_does_not_mix_with_the_rest() {
        let files = [
            "10.jpg",
            "2.MP4",
            "cover.png",
            "song 2.flac",
            "Song 1.mp3",
            "notes.txt",
            "._2.jpg",
        ];
        let folder = Temporary::new("kinds", &files);
        fs::create_dir(folder.0.join("folder.jpg")).unwrap();
        let pictures = folder.around("cover.png");
        assert_eq!(names(&pictures), ["2.MP4", "10.jpg", "cover.png"]);
        assert_eq!(pictures.place(), Some((3, 3)));
        let music = folder.around("Song 1.mp3");
        assert_eq!(names(&music), ["Song 1.mp3", "song 2.flac"]);
        assert_eq!(music.place(), Some((1, 2)));
    }

    #[test]
    fn the_open_file_is_always_there() {
        let folder = Temporary::new("own", &["1.jpg", "3.jpg", "readme"]);
        assert_eq!(names(&folder.around("2.jpg")), ["1.jpg", "2.jpg", "3.jpg"]);
        let unknown = folder.around("readme");
        assert_eq!(names(&unknown), ["1.jpg", "3.jpg", "readme"]);
        assert_eq!(unknown.place(), Some((3, 3)));
        assert_eq!(folder.around("3.JPG").place(), Some((2, 2)));
        let missing = Folder::around(&folder.0.join("nowhere").join("1.jpg"));
        assert_eq!(missing.place(), Some((1, 1)));
    }

    #[test]
    fn finds_the_subtitles_of_a_video() {
        let files = [
            "film.mkv",
            "film.srt",
            "Film.en.forced.SRT",
            "film.de.idx",
            "film.de.sub",
            "film 2.srt",
            "film2.srt",
            "other.srt",
            "film.txt",
        ];
        let folder = Temporary::new("subtitles", &files);
        let video = folder.0.join("film.mkv");
        let found = subtitles_of(&video);
        let names: Vec<_> = found.iter().map(|path| name(path)).collect();
        assert_eq!(names, ["film.de.idx", "Film.en.forced.SRT", "film.srt"]);
        let labels: Vec<_> = found.iter().flat_map(|path| label(path, &video)).collect();
        assert_eq!(labels, ["de", "en.forced", ""]);
        assert_eq!(folder.around("film.mkv").place(), Some((1, 1)));
    }

    #[test]
    fn stops_at_both_ends() {
        let files = Temporary::new("steps", &["1.jpg", "2.jpg", "3.jpg"]);
        let mut folder = files.around("2.jpg");
        assert_eq!(folder.step(true), Some(files.0.join("3.jpg")));
        assert_eq!(folder.step(true), None);
        assert_eq!(folder.place(), Some((3, 3)));
        folder.go_to(&files.0.join("1.jpg"));
        assert_eq!(folder.step(false), None);
        assert_eq!(folder.place(), Some((1, 3)));
        folder.go_to(Path::new("elsewhere.jpg"));
        assert_eq!((folder.place(), folder.step(true)), (None, None));
    }
}
