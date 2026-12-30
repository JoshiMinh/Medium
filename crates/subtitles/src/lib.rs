// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Subtitles: reads their files, and knows what to show at which time. Knows nothing about FFmpeg
//! or drawing.
//!
//! Anyone can write a subtitle file, so nothing here may fail on strange contents. What makes no
//! sense is left out.

mod ass;
mod cues;
mod lyrics;
mod markup;
mod sami;
mod timed;
mod ttml;

use medium_core::text;

pub use ass::Styles;
pub use cues::{Cue, Cues};
pub use lyrics::{Line, Lyrics, MOST_LYRICS_BYTES};

/// Larger files are not subtitles.
pub const MOST_BYTES: u64 = 64 << 20;

/// What is on the picture for some time.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(Text),
    Image(Image),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    /// One after the other. Lines end with a line feed.
    pub spans: Vec<Span>,
    pub place: Place,
}

impl Text {
    pub fn plain(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }
}

/// Letters that look the same.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Red, green and blue. White if there is none.
    pub color: Option<[u8; 3]>,
}

/// Where a text is on the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub across: Side,
    pub down: Side,
}

/// Left or top, middle, right or bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Start,
    Middle,
    End,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            across: Side::Middle,
            down: Side::End,
        }
    }
}

/// A drawn subtitle, as on discs.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Position and size on the canvas.
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// The size of the picture that the position refers to.
    pub canvas: (u32, u32),
    /// One byte for each pixel, in rows from the top.
    pub pixels: Vec<u8>,
    /// Red, green, blue and opacity for each value of a pixel.
    pub palette: Vec<[u8; 4]>,
}

/// The start of a file, where it shows its format, in lower case.
fn head(text: &str) -> String {
    let mut end = text.len().min(4096);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_ascii_lowercase()
}

/// The whole text of a SubStation file, or nothing for any other file.
pub fn script(bytes: &[u8]) -> Option<String> {
    let text = text::decode(bytes);
    let is_script = head(&text).contains("[script info]");
    is_script.then(|| text.into())
}

/// Reads a subtitle file that consists of text. The content says which format it is, whatever the
/// file is called.
pub fn read(bytes: &[u8]) -> Result<Vec<Cue>, &'static str> {
    let text = text::decode(bytes);
    let head = head(&text);
    let mut cues = if head.contains("<sami") {
        sami::read(&text)
    } else if head.trim_start().starts_with('<') && head.contains("<tt") {
        ttml::read(&text)
    } else if head.contains("[script info]") || head.contains("[events]") {
        ass::read(&text)
    } else {
        timed::read(&text)
    };
    cues.retain(|cue| cue.start.is_finite() && cue.end > cue.start);
    match cues.is_empty() {
        true => Err("there are no subtitles in this file"),
        false => Ok(cues),
    }
}

/// Reads a time such as 1:02:03.5 or 02:03,500. Hours may be missing, minutes may not.
fn clock(text: &str) -> Option<f64> {
    let mut parts = text.trim().rsplit(':');
    let seconds = parts.next()?.replace(',', ".");
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let (whole, part) = seconds.split_once('.').unwrap_or((&seconds, "0"));
    if !is_number(whole) || !is_number(part) {
        return None;
    }
    let mut time: f64 = seconds.parse().ok()?;
    let minutes = parts.next()?;
    for (text, unit) in [(minutes, 60.0), (parts.next().unwrap_or("0"), 3600.0)] {
        if !is_number(text) {
            return None;
        }
        time += text.parse::<f64>().ok()? * unit;
    }
    parts.next().is_none().then_some(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "1\n00:00:01,000 --> 00:00:02,500\n- <i>We leave</i>\n- when the tide does.\n\n\
                       2\n00:00:03,000 --> 00:00:04,000\n{\\an8}1984\n";
    const VTT: &str = "WEBVTT\n\nNOTE nothing\n\nSTYLE\n::cue { color: red }\n\n\
                       first\n00:01.000 --> 00:02.500 line:0 align:start\n<v Ann>We <c.yellow>leave</c></v>\n\n\
                       NOTE\nnot a cue\n\n00:03.000 --> 00:04.000\n&lt;1984&gt;\n";
    const SBV: &str =
        "0:00:01.000,0:00:02.500\nWe leave[br]when\n\n0:00:03.000,0:00:04.000\n1984\n";
    const ASS: &str = "[Script Info]\nPlayResX: 640\nPlayResY: 360\n\n[V4+ Styles]\n\
                       Format: Name, PrimaryColour, Bold, Italic, Alignment\n\
                       Style: Default,&H00FFFFFF,0,0,2\nStyle: Top,&H0000FFFF,-1,0,8\n\n[Events]\n\
                       Format: Layer, Start, End, Style, Name, Text\n\
                       Dialogue: 0,0:00:03.00,0:00:04.00,Top,,1984\n\
                       Comment: 0,0:00:03.00,0:00:04.00,Top,,no\n\
                       Dialogue: 0,0:00:01.00,0:00:02.50,Default,,We {\\i1}leave{\\i0},\\Nwhen\n";
    const SMI: &str = "<SAMI><BODY>\n<SYNC Start=1000><P Class=ENCC>We leave<br>when\n\
                       <SYNC Start=2500><P Class=ENCC>&nbsp;\n<SYNC Start=3000><P Class=ENCC>1984\n\
                       <SYNC Start=4000><P Class=ENCC>&nbsp;</BODY></SAMI>";
    const TTML: &str = "<?xml version=\"1.0\"?><tt xmlns=\"http://www.w3.org/ns/ttml\" \
                        xmlns:tts=\"http://www.w3.org/ns/ttml#styling\"><body><div>\n\
                        <p begin=\"1s\" end=\"00:00:02.500\">We <span tts:fontStyle=\"italic\">leave</span><br/>\n  when</p>\n\
                        <p begin=\"3000ms\" dur=\"1s\">1984</p></div></body></tt>";

    /// Every format, with times and what they say.
    const SAMPLES: [(&str, &str, &str); 6] = [
        (SRT, "- We leave\n- when the tide does.", "1984"),
        (VTT, "We leave", "<1984>"),
        (SBV, "We leave\nwhen", "1984"),
        (ASS, "We leave,\nwhen", "1984"),
        (SMI, "We leave\nwhen", "1984"),
        (TTML, "We leave\nwhen", "1984"),
    ];

    fn text(cue: &Cue) -> &Text {
        match &*cue.content {
            Content::Text(text) => text,
            Content::Image(_) => panic!("not a text"),
        }
    }

    #[test]
    fn reads_every_format() {
        for (sample, first, second) in SAMPLES {
            let mut cues = read(sample.as_bytes()).unwrap();
            cues.sort_by(|a, b| a.start.total_cmp(&b.start));
            let found: Vec<_> = cues
                .iter()
                .map(|cue| (cue.start, cue.end, text(cue).plain()))
                .collect();
            let expected = [(1.0, 2.5, first.into()), (3.0, 4.0, second.into())];
            assert_eq!(found, expected, "{sample}");
        }
    }

    #[test]
    fn only_substation_files_are_scripts() {
        for (sample, ..) in SAMPLES {
            let found = script(sample.as_bytes());
            assert_eq!(found, (sample == ASS).then(|| sample.into()));
        }
    }

    #[test]
    fn windows_line_ends_change_nothing() {
        for (sample, ..) in SAMPLES {
            let other = sample.replace('\n', "\r\n");
            assert_eq!(read(other.as_bytes()), read(sample.as_bytes()), "{sample}");
        }
    }

    #[test]
    fn keeps_styles_and_places() {
        let of = |sample: &str, i: usize| text(&read(sample.as_bytes()).unwrap()[i]).clone();
        let is_italic = |text: &Text, part: &str| {
            let span = text.spans.iter().find(|span| span.text.contains(part));
            span.unwrap().style.italic
        };
        for (sample, at) in [(SRT, 0), (ASS, 1), (TTML, 0)] {
            let text = of(sample, at);
            assert!(is_italic(&text, "leave"), "{text:?}");
            assert!(!is_italic(&text, "when"), "{text:?}");
            assert_eq!(text.place, Place::default());
        }
        let top = Place {
            down: Side::Start,
            ..Place::default()
        };
        assert_eq!(of(SRT, 1).place, top);
        let style = Style {
            bold: true,
            color: Some([255, 255, 0]),
            ..Style::default()
        };
        assert_eq!((of(ASS, 0).place, of(ASS, 0).spans[0].style), (top, style));
        let first = of(VTT, 0);
        assert_eq!(first.spans[1].style.color, Some([255, 255, 0]));
        let corner = Place {
            across: Side::Start,
            down: Side::Start,
        };
        assert_eq!(first.place, corner);
    }

    #[test]
    fn reads_times() {
        for (text, time) in [
            ("00:01:02,500", Some(62.5)),
            ("1:00:00.25", Some(3600.25)),
            ("01:02", Some(62.0)),
            ("100:00:00", Some(360_000.0)),
            ("5", None),
            ("1:2:3:4", None),
            ("1:-2", None),
            ("1:nan", None),
            ("1:", None),
            ("", None),
        ] {
            assert_eq!(clock(text), time, "{text}");
        }
    }

    #[test]
    fn says_if_there_is_nothing_to_show() {
        for nothing in ["", "Hello", "WEBVTT", "[Events]", "<tt", "<SAMI>", "\0\0\0"] {
            assert!(read(nothing.as_bytes()).is_err(), "{nothing}");
        }
        // It ends before it starts.
        assert!(read(b"00:00:02,000 --> 00:00:01,000\nHello").is_err());
    }

    /// Changes bytes of the samples in tens of thousands of ways. Nothing may panic, and every cue
    /// must have sensible times.
    #[test]
    fn survives_damaged_files() {
        let mut state = 0x2026_1223_u64;
        let mut random = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        const PIECES: [&[u8]; 12] = [
            b"<",
            b">",
            b"{\\",
            b"}",
            b"&#",
            b";",
            b"-->",
            b"\n\n",
            b"\xFF",
            b"\0",
            b"99999999999",
            b"\xE3\x81",
        ];
        for (sample, ..) in SAMPLES {
            for _ in 0..6000 {
                let mut bytes = sample.as_bytes().to_vec();
                for _ in 0..=random(6) {
                    let at = random(bytes.len());
                    match random(4) {
                        0 => bytes[at] = random(256) as u8,
                        1 => bytes.truncate(at.max(1)),
                        2 => drop(bytes.drain(at..(at + random(20)).min(bytes.len() - 1).max(at))),
                        _ => {
                            let piece = PIECES[random(PIECES.len())];
                            bytes.splice(at..at, piece.iter().copied());
                        }
                    }
                }
                for cue in read(&bytes).unwrap_or_default() {
                    assert!(cue.start >= 0.0 && cue.start < cue.end, "{cue:?}");
                }
            }
        }
    }
}
