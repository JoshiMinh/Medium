// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! SubStation files (ass, ssa). Also what FFmpeg makes of text subtitles inside videos.
//!
//! Reads the words, their simple styles, and which part of the picture they belong to. Fonts,
//! exact positions, drawings and movement are left out.

use std::collections::HashMap;

use crate::markup::{Writer, readable};
use crate::timed::third;
use crate::{Content, Cue, Place, Side, Style, Text, clock};

/// The styles that a file defines by name.
#[derive(Debug)]
pub struct Styles {
    named: HashMap<String, (Style, Place)>,
    /// The size of the picture that positions refer to.
    size: (f64, f64),
}

impl Default for Styles {
    fn default() -> Self {
        Self {
            named: HashMap::new(),
            size: (384.0, 288.0),
        }
    }
}

/// The lines of a file with the name of their section.
fn lines(text: &str) -> impl Iterator<Item = (String, &str, &str)> {
    let mut section = String::new();
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with('[') {
            section = line.to_ascii_lowercase();
            return None;
        }
        let (name, value) = line.split_once(':')?;
        Some((section.clone(), name.trim(), value.trim_start()))
    })
}

/// Which place each field has, by its name in lower case.
fn fields(format: &str) -> Vec<String> {
    let names = format.split(',');
    names.map(|name| name.trim().to_ascii_lowercase()).collect()
}

impl Styles {
    /// Reads them from the start of a file.
    pub fn read(text: &str) -> Self {
        let mut styles = Self::default();
        let mut names = Vec::new();
        for (section, name, value) in lines(text) {
            match name {
                "PlayResX" => styles.size.0 = value.parse().unwrap_or(384.0),
                "PlayResY" => styles.size.1 = value.parse().unwrap_or(288.0),
                "Format" if section.contains("styles") => names = fields(value),
                "Style" => {
                    let values: Vec<&str> = value.split(',').map(str::trim).collect();
                    let get = |field: &str| {
                        let at = names.iter().position(|name| name == field)?;
                        values.get(at).copied()
                    };
                    let is_on = |field| get(field).is_some_and(|value| value != "0");
                    let style = Style {
                        bold: is_on("bold"),
                        italic: is_on("italic"),
                        underline: is_on("underline"),
                        strike: is_on("strikeout"),
                        color: get("primarycolour").and_then(color),
                    };
                    let number = get("alignment").and_then(|value| value.parse().ok());
                    let place = match section.contains("v4+") {
                        true => number.and_then(place),
                        false => number.and_then(old_place),
                    };
                    let name = get("name").unwrap_or_default().trim_start_matches('*');
                    let entry = (style, place.unwrap_or_default());
                    styles.named.insert(name.into(), entry);
                }
                _ => {}
            }
        }
        styles
    }

    /// Reads a text that uses these styles.
    fn text(&self, style: &str, text: &str) -> Text {
        let name = style.trim().trim_start_matches('*');
        let named = self.named.get(name).or_else(|| self.named.get("Default"));
        let (usual, mut place) = named.copied().unwrap_or_default();
        let mut writer = Writer::default();
        writer.style = usual;
        let mut rest = text;
        let mut is_drawing = false;
        while let Some(at) = rest.find(['{', '\\']) {
            if !is_drawing {
                writer.push(&rest[..at]);
            }
            rest = &rest[at..];
            let length = if rest.starts_with('{') {
                let end = rest.find('}').map_or(rest.len(), |end| end + 1);
                for command in rest[..end].split('\\').skip(1) {
                    let command = command.trim_end_matches('}').trim();
                    if let Some(style) = command.strip_prefix('r') {
                        let named = self.named.get(style);
                        writer.style = named.map_or(usual, |(style, _)| *style);
                    } else if let Some(scale) = value(command, "p") {
                        is_drawing = scale > 0;
                    } else if let Some((x, y)) = position(command) {
                        place = Place {
                            across: third(x / self.size.0),
                            down: third(y / self.size.1),
                        };
                    } else {
                        apply(command, &mut writer.style, &mut place);
                    }
                }
                end
            } else {
                let text = match rest.as_bytes().get(1) {
                    Some(b'N' | b'n') => "\n",
                    Some(b'h') => " ",
                    _ => "",
                };
                let known = !text.is_empty();
                writer.push(if known { text } else { "\\" });
                if known { 2 } else { 1 }
            };
            rest = &rest[length..];
        }
        if !is_drawing {
            writer.push(rest);
        }
        Text {
            spans: writer.finish(),
            place,
        }
    }

    /// Reads an event as FFmpeg writes it: order, layer, style, name, three margins, effect, text.
    pub fn embedded(&self, event: &str) -> Text {
        let parts: Vec<&str> = event.splitn(9, ',').collect();
        match parts[..] {
            [_, _, style, _, _, _, _, _, text] => self.text(style, text),
            _ => Text::default(),
        }
    }
}

pub fn read(text: &str) -> Vec<Cue> {
    let styles = Styles::read(text);
    let mut names = Vec::new();
    let mut cues = Vec::new();
    for (section, name, value) in lines(text) {
        match name {
            "Format" if section == "[events]" => names = fields(value),
            "Dialogue" => {
                // The text comes last and may contain commas.
                let values: Vec<&str> = value.splitn(names.len().max(1), ',').collect();
                let get = |field: &str| {
                    let at = names.iter().position(|name| name == field)?;
                    values.get(at).copied()
                };
                let times = get("start").and_then(clock).zip(get("end").and_then(clock));
                let Some(((start, end), words)) = times.zip(get("text")) else {
                    continue;
                };
                let text = styles.text(get("style").unwrap_or_default(), words);
                if !text.spans.is_empty() {
                    cues.push(Cue::new(start, end, Content::Text(text)));
                }
            }
            _ => {}
        }
    }
    cues
}

/// Runs the commands of a block such as `{\an8\i1}` and returns its length, or 0 if it isn't one.
pub fn commands(text: &str, style: &mut Style, place: &mut Place) -> usize {
    let Some(end) = text.find('}').filter(|_| text.starts_with("{\\")) else {
        return 0;
    };
    for command in text[2..end].split('\\') {
        apply(command.trim(), style, place);
    }
    end + 1
}

/// The number after the name of a command.
fn value(command: &str, name: &str) -> Option<i32> {
    command.strip_prefix(name)?.parse().ok()
}

fn apply(command: &str, style: &mut Style, place: &mut Place) {
    if let Some(on) = value(command, "i") {
        style.italic = on != 0;
    } else if let Some(on) = value(command, "b") {
        // Also takes a weight from 100 to 900.
        style.bold = on == 1 || on >= 600;
    } else if let Some(on) = value(command, "u") {
        style.underline = on != 0;
    } else if let Some(on) = value(command, "s") {
        style.strike = on != 0;
    } else if let Some(number) = value(command, "an") {
        *place = self::place(number).unwrap_or(*place);
    } else if let Some(number) = value(command, "a") {
        *place = old_place(number).unwrap_or(*place);
    } else if let Some(code) = command.strip_prefix("1c").or_else(|| {
        command
            .strip_prefix('c')
            .filter(|code| code.starts_with('&'))
    }) {
        style.color = color(code);
    }
}

/// Reads the position of `pos(x,y)`, or where `move(x,y,...)` starts.
fn position(command: &str) -> Option<(f64, f64)> {
    let inside = command
        .strip_prefix("pos(")
        .or_else(|| command.strip_prefix("move("))?;
    let mut numbers = inside
        .trim_end_matches(')')
        .split(',')
        .map(|n| n.trim().parse());
    Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
}

/// Places are numbered like the keys of a number pad.
fn place(number: i32) -> Option<Place> {
    const SIDES: [Side; 3] = [Side::Start, Side::Middle, Side::End];
    let at = usize::try_from(number - 1).ok().filter(|at| *at < 9)?;
    Some(Place {
        across: SIDES[at % 3],
        down: SIDES[2 - at / 3],
    })
}

/// Old files number them differently: 1 to 3 at the bottom, 5 to 7 at the top, 9 to 11 between.
fn old_place(number: i32) -> Option<Place> {
    match number {
        1..=3 => place(number),
        5..=7 => place(number + 2),
        9..=11 => place(number - 5),
        _ => None,
    }
}

/// Reads a colour such as `&H0000FFFF&`: hexadecimal, with blue first. Old files use an ordinary
/// number.
fn color(text: &str) -> Option<[u8; 3]> {
    let text = text.trim_matches('&');
    let value = match text.strip_prefix(['H', 'h']) {
        Some(digits) => u32::from_str_radix(digits.trim_end_matches('&'), 16).ok()?,
        None => text.parse::<i64>().ok()? as u32,
    };
    let [_, blue, green, red] = value.to_be_bytes();
    readable([red, green, blue])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Text {
        Styles::default().text("", text)
    }

    #[test]
    fn leaves_out_drawings() {
        assert_eq!(text("{\\p1}m 0 0 l 100 0{\\p0}a{\\p2}m 5 5").plain(), "a");
        assert_eq!(text("{\\pos(10,10)\\p1\\c&HFF&}m 0 0").spans, []);
    }

    #[test]
    fn reads_commands() {
        let found = text("{\\fnArial\\b1}a{\\b0\\c&H00FFFF&}b{\\r}c{\\blur2\\k20}d\\Ne\\hf \\x");
        assert_eq!(found.plain(), "abcd\ne f \\x");
        let styles: Vec<_> = found
            .spans
            .iter()
            .map(|s| (s.style.bold, s.style.color))
            .collect();
        let yellow = Some([255, 255, 0]);
        assert_eq!(styles, [(true, None), (false, yellow), (false, None)]);
        assert_eq!(text("a{unfinished").plain(), "a");
    }

    #[test]
    fn finds_the_place() {
        let at = |across, down| Place { across, down };
        for (command, place) in [
            ("\\an1", at(Side::Start, Side::End)),
            ("\\an5", at(Side::Middle, Side::Middle)),
            ("\\an9", at(Side::End, Side::Start)),
            ("\\an0", Place::default()),
            ("\\a6", at(Side::Middle, Side::Start)),
            ("\\a10", at(Side::Middle, Side::Middle)),
            ("\\pos(192,20)", at(Side::Middle, Side::Start)),
            ("\\an8\\move(10, 280, 5, 5)", at(Side::Start, Side::End)),
        ] {
            assert_eq!(text(&format!("{{{command}}}a")).place, place, "{command}");
        }
    }

    #[test]
    fn reads_what_ffmpeg_makes_of_embedded_text() {
        let header = "[V4+ Styles]\nFormat: Name, Italic, Alignment\nStyle: Sign,-1,8\n";
        let styles = Styles::read(header);
        let found = styles.embedded("12,0,Sign,,0,0,0,,a, b\\Nc");
        assert_eq!(found.plain(), "a, b\nc");
        assert!(found.spans[0].style.italic);
        assert_eq!(found.place.down, Side::Start);
        assert_eq!(styles.embedded("broken"), Text::default());
    }
}
