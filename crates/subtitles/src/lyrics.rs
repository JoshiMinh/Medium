// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The words of a song: from an `lrc` file, or from the file's tags, which can hold the same
//! format or plain text.

use std::ops::Range;
use std::sync::Arc;

use medium_core::text;

/// Larger files and tags are not the words of a song.
pub const MOST_LYRICS_BYTES: usize = 256 << 10;

/// Lines after this many are left out. A song has far fewer.
const MOST_LINES: usize = 2000;

/// The rest of a longer line is left out.
const MOST_LETTERS: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// When it is sung, in milliseconds from the start of the file. Zero if the words have no
    /// times.
    pub start: u32,
    /// Empty for a pause, or between two verses.
    pub text: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lyrics {
    /// In the order of their time, if they have times.
    lines: Vec<Line>,
    timed: bool,
}

impl Lyrics {
    /// Reads an `lrc` file. Nothing if there are no words in it.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MOST_LYRICS_BYTES {
            return None;
        }
        Self::parse(&text::decode(bytes))
    }

    /// Reads words that are text already, as a tag holds them.
    pub fn parse(text: &str) -> Option<Self> {
        let mut end = text.len().min(MOST_LYRICS_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let text = text[..end].trim_start_matches('\u{FEFF}');
        let (mut timed, mut plain) = (Vec::new(), Vec::new());
        let mut times = Vec::new();
        // How much earlier than written the words come, in milliseconds.
        let mut offset = 0_i64;
        for line in text.split(['\n', '\r']).map(str::trim) {
            let mut rest = line;
            times.clear();
            while let Some((tag, after)) = bracket(rest) {
                if let Some(time) = time(tag) {
                    if times.len() < MOST_LINES {
                        times.push(time);
                    }
                } else if let Some((name, value)) = id_tag(tag) {
                    if name.eq_ignore_ascii_case("offset") {
                        offset = value.trim().parse().unwrap_or(0);
                    }
                } else {
                    break;
                }
                rest = after.trim_start();
            }
            // Nothing but tags that say something about the song.
            if times.is_empty() && rest.is_empty() && !line.is_empty() {
                continue;
            }
            let words: Arc<str> = words(rest).into();
            if times.is_empty() {
                if plain.len() < MOST_LINES {
                    plain.push(Line {
                        start: 0,
                        text: words,
                    });
                }
            } else {
                for &start in times.iter().take(MOST_LINES - timed.len()) {
                    timed.push(Line {
                        start,
                        text: words.clone(),
                    });
                }
            }
        }
        let is_timed = timed.iter().any(|line| !line.text.is_empty());
        let lines = if is_timed {
            for line in &mut timed {
                let start = i64::from(line.start).saturating_sub(offset);
                line.start = start.clamp(0, u32::MAX.into()) as u32;
            }
            // Lines of the same time stay in their order, such as words and their translation.
            timed.sort_by_key(|line| line.start);
            timed
        } else {
            tidy(plain)
        };
        (!lines.is_empty()).then_some(Self {
            lines,
            timed: is_timed,
        })
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// Whether the lines follow the song.
    pub fn is_timed(&self) -> bool {
        self.timed
    }

    /// The lines that are sung at a time in seconds: those of the last time that has come. Before
    /// the first one, the range is empty. Words without times have no such lines.
    pub fn at(&self, time: f64) -> Range<usize> {
        if !self.timed {
            return 0..0;
        }
        let end = self.started(time);
        let Some(last) = end.checked_sub(1).map(|i| self.lines[i].start) else {
            return 0..0;
        };
        let first = self.lines[..end].partition_point(|line| line.start < last);
        first..end
    }

    /// When `at` returns something else, in seconds.
    pub fn next_change(&self, time: f64) -> Option<f64> {
        let next = self.lines.get(self.started(time)).filter(|_| self.timed)?;
        Some(seconds(next.start))
    }

    /// How many lines have begun.
    fn started(&self, time: f64) -> usize {
        self.lines
            .partition_point(|line| seconds(line.start) <= time)
    }
}

fn seconds(milliseconds: u32) -> f64 {
    f64::from(milliseconds) / 1000.0
}

/// Splits `[tag]rest`.
fn bracket(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix('[')?.split_once(']')
}

/// Reads `mm:ss`, `mm:ss.xx` or `mm:ss:xx` as milliseconds.
fn time(tag: &str) -> Option<u32> {
    let number = |text: &str, most: usize| {
        let fits = !text.is_empty() && text.len() <= most;
        let fits = fits && text.bytes().all(|b| b.is_ascii_digit());
        text.parse::<u64>().ok().filter(|_| fits)
    };
    let (minutes, rest) = tag.trim().split_once(':')?;
    let (seconds, part) = rest.split_once(['.', ':', ',']).unwrap_or((rest, ""));
    let part = match part {
        "" => 0,
        part => number(part, 3)? * 10_u64.pow(3 - part.len() as u32),
    };
    let time = number(minutes, 5)? * 60_000 + number(seconds, 2)? * 1000 + part;
    u32::try_from(time).ok()
}

/// A tag such as `[ar:Somebody]`. Other brackets, such as `[Verse 2: Ann]`, belong to the words.
fn id_tag(tag: &str) -> Option<(&str, &str)> {
    const NAMES: [&str; 12] = [
        "ti", "ar", "al", "au", "by", "offset", "re", "ve", "length", "la", "tool", "#",
    ];
    let (name, value) = tag.split_once(':')?;
    let is_known = NAMES.iter().any(|known| known.eq_ignore_ascii_case(name));
    is_known.then_some((name, value))
}

/// What is left of a line without the times of single words, such as `<00:12.50>`, and without
/// characters that are no text.
fn words(line: &str) -> String {
    let mut words = String::new();
    let mut rest = line;
    let mut left = MOST_LETTERS;
    while let Some(letter) = rest.chars().next() {
        if letter == '<'
            && let Some((tag, after)) = rest[1..].split_once('>')
            && time(tag).is_some()
        {
            rest = after;
            continue;
        }
        rest = &rest[letter.len_utf8()..];
        let letter = if letter == '\t' { ' ' } else { letter };
        if !letter.is_control() {
            if left == 0 {
                break;
            }
            left -= 1;
            words.push(letter);
        }
    }
    words.trim().into()
}

/// Without empty lines at both ends, and with one at most between two verses.
fn tidy(lines: Vec<Line>) -> Vec<Line> {
    let mut tidy: Vec<Line> = Vec::new();
    for line in lines {
        let after_empty = tidy.last().is_none_or(|last| last.text.is_empty());
        if !(line.text.is_empty() && after_empty) {
            tidy.push(line);
        }
    }
    if tidy.last().is_some_and(|last| last.text.is_empty()) {
        tidy.pop();
    }
    tidy
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONG: &str = "[ti:Low Tide]\r\n[ar: Somebody]\r\n[00:12.00]We leave\r\n\
                        [00:15.5]when the <00:16.00>tide <00:16.50>does\r\n[00:20]\r\n\
                        [00:30.000][01:00.00]Come back\r\nnot sung\r\n";

    fn timed(lyrics: &Lyrics) -> Vec<(u32, &str)> {
        lyrics
            .lines()
            .iter()
            .map(|line| (line.start, &*line.text))
            .collect()
    }

    #[test]
    fn reads_timed_lines() {
        let lyrics = Lyrics::read(SONG.as_bytes()).unwrap();
        assert!(lyrics.is_timed());
        let expected = [
            (12_000, "We leave"),
            (15_500, "when the tide does"),
            (20_000, ""),
            (30_000, "Come back"),
            (60_000, "Come back"),
        ];
        assert_eq!(timed(&lyrics), expected);
    }

    #[test]
    fn follows_the_song() {
        let lyrics = Lyrics::parse(SONG).unwrap();
        for (time, lines, next) in [
            (0.0, 0..0, Some(12.0)),
            (12.0, 0..1, Some(15.5)),
            (19.9, 1..2, Some(20.0)),
            (45.0, 3..4, Some(60.0)),
            (600.0, 4..5, None),
        ] {
            assert_eq!(lyrics.at(time), lines, "{time}");
            assert_eq!(lyrics.next_change(time), next, "{time}");
        }
    }

    #[test]
    fn lines_of_one_time_are_sung_together() {
        let lyrics = Lyrics::parse("[00:01]Wir gehen\n[00:02]b\n[00:01]We leave").unwrap();
        assert_eq!(lyrics.at(1.5), 0..2);
        assert_eq!(&*lyrics.lines()[0].text, "Wir gehen");
    }

    #[test]
    fn an_offset_moves_every_line() {
        let start = |offset: &str| {
            let lyrics = Lyrics::parse(&format!("[offset:{offset}]\n[00:02.00]a")).unwrap();
            lyrics.lines()[0].start
        };
        // A positive one shows the words sooner.
        assert_eq!(start("+500"), 1500);
        assert_eq!(start("-500"), 2500);
        assert_eq!(start("9000000000000000000"), 0);
        assert_eq!(start("-9223372036854775808"), u32::MAX);
        assert_eq!(start("soon"), 2000);
    }

    #[test]
    fn words_without_times_are_plain_text() {
        let text = "\n\n[Verse 1: Ann]\nWe leave\n\n\n[Chorus]\nwhen the tide does.\n\n";
        let lyrics = Lyrics::parse(text).unwrap();
        assert!(!lyrics.is_timed());
        let lines: Vec<_> = lyrics.lines().iter().map(|line| &*line.text).collect();
        let expected = [
            "[Verse 1: Ann]",
            "We leave",
            "",
            "[Chorus]",
            "when the tide does.",
        ];
        assert_eq!(lines, expected);
        assert_eq!((lyrics.at(5.0), lyrics.next_change(5.0)), (0..0, None));
    }

    #[test]
    fn reads_old_encodings_and_marks() {
        let lyrics = Lyrics::read("\u{FEFF}[00:01]Où ça".as_bytes()).unwrap();
        assert_eq!(timed(&lyrics), [(1000, "Où ça")]);
        let wide: Vec<u8> = "\u{FEFF}[00:01]We leave"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(timed(&Lyrics::read(&wide).unwrap()), [(1000, "We leave")]);
    }

    #[test]
    fn says_if_there_are_no_words() {
        for nothing in ["", "\n \n", "[ti:a]\n[ar:b]", "[00:01]\n[00:02]", "\0\0"] {
            assert_eq!(Lyrics::parse(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn huge_files_stay_small() {
        assert_eq!(Lyrics::read(&vec![b'a'; MOST_LYRICS_BYTES + 1]), None);
        let long = Lyrics::parse(&"é".repeat(MOST_LYRICS_BYTES)).unwrap();
        assert_eq!(long.lines()[0].text.chars().count(), MOST_LETTERS);
        let many = Lyrics::parse(&"a\n".repeat(100_000)).unwrap();
        assert_eq!(many.lines().len(), MOST_LINES);
        // One line that is sung very often, again and again.
        let often = format!("{}words\n", "[00:01]".repeat(5000)).repeat(5);
        assert_eq!(Lyrics::parse(&often).unwrap().lines().len(), MOST_LINES);
    }

    #[test]
    fn survives_damaged_files() {
        let mut state = 0x2026_1228_u64;
        let mut random = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        const PIECES: [&[u8]; 9] = [
            b"[",
            b"]",
            b"<",
            b":",
            b"99999999999",
            b"[offset:-",
            b"\xFF",
            b"\0",
            b"\xE3\x81",
        ];
        for _ in 0..6000 {
            let mut bytes = SONG.as_bytes().to_vec();
            for _ in 0..=random(8) {
                let at = random(bytes.len());
                match random(3) {
                    0 => bytes[at] = random(256) as u8,
                    1 => bytes.truncate(at.max(1)),
                    _ => {
                        let piece = PIECES[random(PIECES.len())];
                        bytes.splice(at..at, piece.iter().copied());
                    }
                }
            }
            if let Some(lyrics) = Lyrics::read(&bytes) {
                assert!(lyrics.lines().is_sorted_by_key(|line| line.start));
                let lines = lyrics.at(20.0);
                assert!(lines.start <= lines.end && lines.end <= lyrics.lines().len());
            }
        }
    }
}
