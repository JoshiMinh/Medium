// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! TTML files (ttml, dfxp), which streaming services and broadcasters use. They are XML.

use std::collections::HashMap;

use roxmltree::{Document, Node};

use crate::markup::{Writer, color};
use crate::{Content, Cue, Place, Side, Style, Text, clock};

/// Deeper files are not subtitles, and following them would need too much memory.
const DEEPEST: usize = 50;

/// What the file says about time.
struct Rates {
    frames: f64,
    ticks: f64,
}

struct Reader<'a> {
    rates: Rates,
    /// Elements that others refer to by their id.
    named: HashMap<&'a str, Node<'a, 'a>>,
    cues: Vec<Cue>,
}

/// An attribute by its name, whatever its namespace. Old files use different ones.
fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    let mut all = node.attributes();
    all.find(|a| a.name() == name).map(|a| a.value())
}

pub fn read(text: &str) -> Vec<Cue> {
    let Ok(document) = Document::parse(text.trim_start()) else {
        return Vec::new();
    };
    let root = document.root_element();
    let rate = |name| attribute(root, name).and_then(|rate| rate.parse::<f64>().ok());
    let rate = |name, usual| rate(name).filter(|rate| *rate > 0.0).unwrap_or(usual);
    let frames = rate("frameRate", 30.0);
    // Such as "1000 1001" for American television.
    let factor = attribute(root, "frameRateMultiplier").and_then(|text| {
        let (up, down) = text.split_once(' ')?;
        Some(up.parse::<f64>().ok()? / down.parse::<f64>().ok()?)
    });
    let factor = factor.filter(|factor| factor.is_finite() && *factor > 0.0);
    let named = root.descendants();
    let mut reader = Reader {
        rates: Rates {
            frames: frames * factor.unwrap_or(1.0),
            ticks: rate("tickRate", 1.0),
        },
        named: named
            .filter_map(|n| Some((attribute(n, "id")?, n)))
            .collect(),
        cues: Vec::new(),
    };
    reader.visit(
        root,
        0.0,
        f64::INFINITY,
        Style::default(),
        Place::default(),
        0,
    );
    reader.cues
}

impl<'a> Reader<'a> {
    /// Collects the paragraphs inside an element. Its times are relative to those around it.
    fn visit(
        &mut self,
        node: Node<'a, 'a>,
        from: f64,
        to: f64,
        style: Style,
        place: Place,
        depth: usize,
    ) {
        if depth > DEEPEST {
            return;
        }
        let time = |name| attribute(node, name).and_then(|text| self.rates.time(text));
        let start = from + time("begin").unwrap_or(0.0);
        let ends = [
            time("end").map(|end| from + end),
            time("dur").map(|length| start + length),
        ];
        let end = ends.into_iter().flatten().fold(to, f64::min);
        let place = self.place(node, place);
        if node.tag_name().name() == "p" {
            let mut writer = Writer::default();
            self.write(node, style, &mut writer, 0);
            let text = Text {
                spans: writer.finish(),
                place,
            };
            if !text.spans.is_empty() && end.is_finite() {
                self.cues.push(Cue::new(start, end, Content::Text(text)));
            }
            return;
        }
        let style = self.style(node, style, 0);
        for child in node.children().filter(Node::is_element) {
            self.visit(child, start, end, style, place, depth + 1);
        }
    }

    fn write(&self, node: Node, around: Style, writer: &mut Writer, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        let style = self.style(node, around, 0);
        for child in node.children() {
            writer.style = style;
            if let Some(text) = child.text().filter(|_| child.is_text()) {
                // Line ends in the file mean nothing.
                let is_space = |c: char| c.is_whitespace();
                let words = text.split(is_space).filter(|word| !word.is_empty());
                let words = words.collect::<Vec<_>>().join(" ");
                if text.starts_with(is_space) {
                    writer.push(" ");
                }
                writer.push(&words);
                if text.ends_with(is_space) && !words.is_empty() {
                    writer.push(" ");
                }
            } else if child.tag_name().name() == "br" {
                writer.push("\n");
            } else if child.is_element() {
                self.write(child, style, writer, depth + 1);
            }
        }
    }

    fn style(&self, node: Node, around: Style, depth: usize) -> Style {
        let mut style = around;
        // A style can refer to others, in the worst case to itself.
        if depth < 5 {
            for name in attribute(node, "style")
                .unwrap_or_default()
                .split_whitespace()
            {
                if let Some(other) = self.named.get(name) {
                    style = self.style(*other, style, depth + 1);
                }
            }
        }
        if let Some(value) = attribute(node, "fontStyle") {
            style.italic = value == "italic" || value == "oblique";
        }
        if let Some(value) = attribute(node, "fontWeight") {
            style.bold = value == "bold";
        }
        if let Some(value) = attribute(node, "textDecoration") {
            style.underline = value.contains("underline") && !value.contains("noUnderline");
        }
        if let Some(value) = attribute(node, "color") {
            style.color = color(value);
        }
        style
    }

    fn place(&self, node: Node, around: Place) -> Place {
        let region = attribute(node, "region").and_then(|name| self.named.get(name));
        let mut place = around;
        for node in region.copied().into_iter().chain([node]) {
            // The details of a region can be in a `style` inside it.
            for node in [node].into_iter().chain(node.children()) {
                match attribute(node, "displayAlign") {
                    Some("before") => place.down = Side::Start,
                    Some("center") => place.down = Side::Middle,
                    Some("after") => place.down = Side::End,
                    _ => {}
                }
            }
        }
        place
    }
}

impl Rates {
    /// Reads a time such as 00:00:01.5, 00:00:01:12 with frames, 1.5s, 1500ms, 36f or 15000t.
    fn time(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        if text.contains(':') {
            return clock(text).or_else(|| {
                let (time, frames) = text.rsplit_once(':')?;
                Some(clock(time)? + frames.parse::<u32>().ok()? as f64 / self.frames)
            });
        }
        let end = text.find(|c: char| c.is_ascii_alphabetic())?;
        let (number, unit) = text.split_at(end);
        let number: f64 = number.parse().ok()?;
        let time = match unit {
            "h" => number * 3600.0,
            "m" => number * 60.0,
            "s" => number,
            "ms" => number / 1000.0,
            "f" => number / self.frames,
            "t" => number / self.ticks,
            _ => return None,
        };
        (time >= 0.0).then_some(time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_way_to_write_a_time() {
        let rates = Rates {
            frames: 25.0,
            ticks: 10_000.0,
        };
        for (text, time) in [
            ("00:00:01.5", Some(1.5)),
            ("00:01:00:05", Some(60.2)),
            ("1.5s", Some(1.5)),
            ("250ms", Some(0.25)),
            ("50f", Some(2.0)),
            ("15000t", Some(1.5)),
            ("2m", Some(120.0)),
            ("-1s", None),
            ("5", None),
            ("s", None),
            ("1x", None),
        ] {
            assert_eq!(rates.time(text), time, "{text}");
        }
    }

    #[test]
    fn follows_styles_regions_and_times_of_what_is_around() {
        let file = "<tt xml:lang=\"en\" xmlns=\"http://www.w3.org/2006/10/ttaf1\" \
                    xmlns:s=\"http://www.w3.org/2006/10/ttaf1#styling\"><head><styling>\
                    <style xml:id=\"a\" s:color=\"yellow\" style=\"a b\"/>\
                    <style xml:id=\"b\" s:fontWeight=\"bold\"/></styling><layout>\
                    <region xml:id=\"top\"><style s:displayAlign=\"before\"/></region></layout></head>\
                    <body begin=\"10s\"><div><p region=\"top\" style=\"a\" begin=\"1s\" end=\"2s\">Hello</p>\
                    <p begin=\"5s\">for ever</p></div></body></tt>";
        let cues = read(file);
        assert_eq!(cues.len(), 1);
        assert_eq!((cues[0].start, cues[0].end), (11.0, 12.0));
        let Content::Text(text) = &*cues[0].content else {
            panic!("{cues:?}");
        };
        assert_eq!(text.place.down, Side::Start);
        let style = text.spans[0].style;
        assert_eq!((style.bold, style.color), (true, Some([255, 255, 0])));
    }
}
