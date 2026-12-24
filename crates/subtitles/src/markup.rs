// Copyright © 2026 StackBase Inc. All rights reserved.

//! Styles inside a text: tags such as `<i>`, which most formats borrowed from HTML, and colours.

use crate::ass;
use crate::{Span, Style, Text};

/// Collects letters into spans.
#[derive(Default)]
pub struct Writer {
    spans: Vec<Span>,
    pub style: Style,
}

impl Writer {
    pub fn push(&mut self, text: &str) {
        match self.spans.last_mut() {
            _ if text.is_empty() => {}
            Some(last) if last.style == self.style => last.text.push_str(text),
            _ => self.spans.push(Span {
                text: text.into(),
                style: self.style,
            }),
        }
    }

    /// Removes what can't be seen: control characters, empty lines, and spaces around lines.
    pub fn finish(self) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        // Spaces and a line end count only if a letter follows.
        let (mut spaces, mut ends_line) = (String::new(), false);
        for Span { text, style } in self.spans {
            let mut kept = String::new();
            for letter in text.chars() {
                match letter {
                    '\n' => ends_line = true,
                    _ if letter.is_whitespace() => spaces.push(' '),
                    // The marks for right-to-left text are not control characters and stay.
                    _ if letter.is_control() || letter == '\u{FEFF}' => {}
                    _ => {
                        let is_first = spans.is_empty() && kept.is_empty();
                        if ends_line && !is_first {
                            kept.push('\n');
                        } else if !ends_line && !is_first {
                            kept.push_str(&spaces);
                        }
                        spaces.clear();
                        ends_line = false;
                        kept.push(letter);
                    }
                }
            }
            if !kept.is_empty() {
                spans.push(Span { text: kept, style });
            }
        }
        spans
    }
}

/// Reads a text with tags like HTML. Also understands the commands in curly brackets that SubRip
/// files borrowed from SubStation.
pub fn html(text: &str) -> Text {
    let mut writer = Writer::default();
    let mut place = Default::default();
    // The style around each open tag.
    let mut open: Vec<(String, Style)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&', '{']) {
        writer.push(&rest[..at]);
        rest = &rest[at..];
        let length = match rest.as_bytes()[0] {
            b'<' => tag(rest, &mut writer, &mut open),
            b'&' => entity(rest, &mut writer),
            _ => ass::commands(rest, &mut writer.style, &mut place),
        };
        if length == 0 {
            // It only looked like the start of something.
            writer.push(&rest[..1]);
        }
        rest = &rest[length.max(1)..];
    }
    writer.push(rest);
    Text {
        spans: writer.finish(),
        place,
    }
}

/// Reads a tag and returns its length, or 0 if it isn't one we know.
fn tag(text: &str, writer: &mut Writer, open: &mut Vec<(String, Style)>) -> usize {
    let Some(end) = text.find('>') else {
        return 0;
    };
    let inside = &text[1..end];
    let (is_end, inside) = match inside.strip_prefix('/') {
        Some(name) => (true, name),
        None => (false, inside),
    };
    let name_end = inside.find(|c: char| !c.is_ascii_alphabetic());
    let (name, details) = inside.split_at(name_end.unwrap_or(inside.len()));
    let name = name.to_ascii_lowercase();
    let style = &mut writer.style;
    let before = *style;
    match name.as_str() {
        "br" => writer.push("\n"),
        // When a word is sung.
        "" if details.starts_with(|c: char| c.is_ascii_digit()) && details.contains(':') => {}
        "b" | "i" | "u" | "s" | "strike" | "font" | "c" | "v" | "lang" | "ruby" | "rt" | "span"
        | "p" => {
            if is_end {
                if let Some(at) = open.iter().rposition(|(other, _)| *other == name) {
                    *style = open[at].1;
                    open.truncate(at);
                }
                return end + 1;
            }
            match name.as_str() {
                "b" => style.bold = true,
                "i" => style.italic = true,
                "u" => style.underline = true,
                "s" | "strike" => style.strike = true,
                "font" => style.color = attribute(details, "color").and_then(color),
                "c" => {
                    let classes = details.split(['.', ' ']);
                    style.color = classes.filter_map(color).next_back().or(style.color);
                }
                _ => {}
            }
            // Without an end, a file could open millions of tags.
            if open.len() < 100 {
                open.push((name, before));
            }
        }
        _ => return 0,
    }
    end + 1
}

/// The value after `name=`, with or without quotes.
pub fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.to_ascii_lowercase().find(name)?;
    let value = tag[at + name.len()..].trim_start().strip_prefix('=')?;
    let value = value.trim_start();
    match value.chars().next()? {
        quote @ ('"' | '\'') => value[1..].split(quote).next(),
        _ => value.split([' ', '>', '\t', '\n']).next(),
    }
}

/// Reads a letter written as `&name;` or `&#number;` and returns its length, or 0.
fn entity(text: &str, writer: &mut Writer) -> usize {
    let Some(end) = text.bytes().take(12).position(|b| b == b';') else {
        return 0;
    };
    let name = &text[1..end];
    let letter = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "lrm" => Some('\u{200E}'),
        "rlm" => Some('\u{200F}'),
        _ => name.strip_prefix('#').and_then(|number| {
            let number = match number.strip_prefix(['x', 'X']) {
                Some(number) => u32::from_str_radix(number, 16),
                None => number.parse(),
            };
            char::from_u32(number.ok()?)
        }),
    };
    let Some(letter) = letter else {
        return 0;
    };
    writer.push(letter.encode_utf8(&mut [0; 4]));
    end + 1
}

/// Reads a colour, from its name or as in `#FFCC00`.
pub fn color(text: &str) -> Option<[u8; 3]> {
    let text = text.trim().to_ascii_lowercase();
    let value = match text.as_str() {
        "white" => 0xFFFFFF,
        "silver" => 0xC0C0C0,
        "gray" | "grey" => 0x808080,
        "red" => 0xFF0000,
        "yellow" => 0xFFFF00,
        "lime" => 0x00FF00,
        "green" => 0x008000,
        "aqua" | "cyan" => 0x00FFFF,
        "blue" => 0x0000FF,
        "fuchsia" | "magenta" => 0xFF00FF,
        "olive" => 0x808000,
        "teal" => 0x008080,
        "purple" => 0x800080,
        "maroon" => 0x800000,
        "orange" => 0xFFA500,
        "black" | "navy" => 0,
        _ => {
            let digits = text.strip_prefix('#').unwrap_or(&text);
            // Two more digits at the end are the opacity.
            let digits = digits.get(..6).filter(|_| [6, 8].contains(&digits.len()))?;
            u32::from_str_radix(digits, 16).ok()?
        }
    };
    let [_, red, green, blue] = value.to_be_bytes();
    readable([red, green, blue])
}

/// Our outline is black, so dark letters would vanish in it. They become white.
pub fn readable(color: [u8; 3]) -> Option<[u8; 3]> {
    let [red, green, blue] = color.map(u32::from);
    (red * 3 + green * 6 + blue > 600 && color != [255; 3]).then_some(color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Place, Side};

    fn parts(text: &str) -> Vec<(String, Style)> {
        let spans = html(text).spans.into_iter();
        spans.map(|span| (span.text, span.style)).collect()
    }

    const PLAIN: Style = Style {
        bold: false,
        italic: false,
        underline: false,
        strike: false,
        color: None,
    };

    #[test]
    fn tags_change_the_style() {
        let bold = Style {
            bold: true,
            ..PLAIN
        };
        let both = Style {
            italic: true,
            ..bold
        };
        let expected = [
            ("a ".into(), PLAIN),
            ("b ".into(), bold),
            ("c".into(), both),
            (" d".into(), PLAIN),
        ];
        // The spaces go to the letters after them.
        let found = parts("a <b>b <I>c</b> d");
        assert_eq!(found.len(), expected.len());
        let text =
            |list: &[(String, Style)]| list.iter().map(|(t, _)| t.clone()).collect::<String>();
        assert_eq!(text(&found), text(&expected));
        for (one, other) in found.iter().zip(&expected) {
            assert_eq!(one.1, other.1);
        }
        let yellow = |text| parts(text)[0].1.color;
        assert_eq!(yellow("<font color=\"#ffff00\">a"), Some([255, 255, 0]));
        assert_eq!(yellow("<font size=3 color=yellow>a"), Some([255, 255, 0]));
        assert_eq!(yellow("<font color='black'>a"), None);
        assert_eq!(yellow("<font face=\"Arial\">a"), None);
    }

    #[test]
    fn what_is_no_tag_stays() {
        for (text, plain) in [
            ("I <3 you", "I <3 you"),
            ("a < b & c > d", "a < b & c > d"),
            ("<sigh> no", "<sigh> no"),
            ("AT&T &amp; &#233;&#xE9;&nope;", "AT&T & éé&nope;"),
            ("{not a command}", "{not a command}"),
            ("<00:00:01.000>la <00:00:02.000>la", "la la"),
            ("  a \t\n\n  b  \n", "a\nb"),
            ("a\u{7}b\u{FEFF}", "ab"),
            ("<i>  </i>", ""),
        ] {
            assert_eq!(html(text).plain(), plain, "{text}");
        }
    }

    #[test]
    fn commands_in_curly_brackets_move_the_text() {
        let text = html("{\\an7}{\\i1}a{\\i0} b");
        let corner = Place {
            across: Side::Start,
            down: Side::Start,
        };
        assert_eq!((text.place, text.plain()), (corner, "a b".into()));
        assert!(text.spans[0].style.italic && !text.spans[1].style.italic);
    }
}
