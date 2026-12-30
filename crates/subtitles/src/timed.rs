// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Formats that write a line with two times and then the text: SubRip (srt), WebVTT (vtt) and the
//! one of YouTube (sbv).

use crate::{Content, Cue, Place, Side, clock, markup};

pub fn read(text: &str) -> Vec<Cue> {
    let is_web = text.trim_start_matches('\u{FEFF}').starts_with("WEBVTT");
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(times) = times(line) else {
            continue;
        };
        let mut words: Vec<&str> = Vec::new();
        // A blank line ends the text. But some SubRip files have blank lines inside, so there only
        // the next times do.
        let is_strict = is_web || times.is_youtube;
        while let Some(line) = lines
            .next_if(|line| self::times(line).is_none() && !(is_strict && line.trim().is_empty()))
        {
            words.push(line);
        }
        let has_next = !is_strict && lines.peek().is_some();
        // The number of the next one.
        let is_number = |line: &&str| line.trim().bytes().all(|b| b.is_ascii_digit());
        if has_next && words.last().is_some_and(is_number) {
            words.pop();
        }
        let mut words = words.join("\n");
        if times.is_youtube {
            words = words.replace("[br]", "\n");
        }
        let mut text = markup::html(&words);
        if is_web {
            text.place = place(times.settings);
        }
        if !text.spans.is_empty() {
            cues.push(Cue::new(times.start, times.end, Content::Text(text)));
        }
    }
    cues
}

struct Times<'a> {
    start: f64,
    end: f64,
    settings: &'a str,
    is_youtube: bool,
}

fn times(line: &str) -> Option<Times<'_>> {
    if let Some((start, rest)) = line.split_once("-->") {
        let rest = rest.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        return Some(Times {
            start: clock(start)?,
            end: clock(&rest[..end])?,
            settings: &rest[end..],
            is_youtube: false,
        });
    }
    let (start, end) = line.split_once(',')?;
    Some(Times {
        start: clock(start)?,
        end: clock(end)?,
        settings: "",
        is_youtube: true,
    })
}

/// Reads the settings after the times of a WebVTT cue, such as `line:0 align:start`.
fn place(settings: &str) -> Place {
    let mut place = Place::default();
    for (name, value) in settings
        .split_whitespace()
        .filter_map(|s| s.split_once(':'))
    {
        let value = value.split(',').next().unwrap_or_default();
        match name {
            "align" => {
                place.across = match value {
                    "start" | "left" => Side::Start,
                    "end" | "right" => Side::End,
                    _ => Side::Middle,
                }
            }
            "line" => {
                // Either a part of the height, or a line counted from the top. Those below 0
                // count from the bottom.
                let percent = value.strip_suffix('%').map(str::parse::<f64>);
                let part = match percent {
                    Some(part) => part.unwrap_or(100.0),
                    None => match value.parse::<f64>() {
                        Ok(line) if line >= 0.0 => line * 6.0,
                        _ => 100.0,
                    },
                };
                place.down = third(part / 100.0);
            }
            _ => {}
        }
    }
    place
}

/// Which third of the picture a position from 0 to 1 is in.
pub fn third(part: f64) -> Side {
    match part {
        _ if part < 1.0 / 3.0 => Side::Start,
        _ if part < 2.0 / 3.0 => Side::Middle,
        _ => Side::End,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(file: &str) -> Vec<String> {
        let plain = |cue: &Cue| match &*cue.content {
            Content::Text(text) => text.plain(),
            Content::Image(_) => String::new(),
        };
        read(file).iter().map(plain).collect()
    }

    #[test]
    fn reads_careless_subrip_files() {
        // Blank lines inside, no blank line between, no numbers, no text, and a number at the end.
        let file = "\n1\n0:0:1,0 --> 0:0:2,0 X1:5\na\n\nb\n\n2\n00:00:02.000-->00:00:03.000\nc\n\
                    3\n00:00:03,000 --> 00:00:04,000\n\n4\n00:00:04,000 --> 00:00:05,000\n1984\n\n\
                    00:00:05,000 --> 00:00:06,000\n42";
        assert_eq!(texts(file), ["a\nb", "c", "1984", "42"]);
    }

    #[test]
    fn a_sentence_with_a_comma_is_no_time() {
        assert_eq!(
            texts("0:01,0:02\nAt 5:00, or 6:00,\nwe leave\n"),
            ["At 5:00, or 6:00,\nwe leave"]
        );
    }

    #[test]
    fn finds_the_place_of_web_subtitles() {
        for (settings, across, down) in [
            ("", Side::Middle, Side::End),
            ("line:0", Side::Middle, Side::Start),
            ("line:-1 align:end", Side::End, Side::End),
            ("line:50%,center align:left", Side::Start, Side::Middle),
            ("line:nonsense position:10%", Side::Middle, Side::End),
        ] {
            assert_eq!(place(settings), Place { across, down }, "{settings}");
        }
    }
}
