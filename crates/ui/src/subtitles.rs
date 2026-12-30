// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Turns subtitles into what the interface can draw.

use std::fmt::Write;
use std::sync::Arc;

use medium_subtitles::{Content, Image, Side, Span};
use slint::{Rgba8Pixel, SharedPixelBuffer, StyledText};

use crate::generated::{Drawing, Words};

/// Those that share a place become one text with several lines.
pub fn words(subtitles: &[Arc<Content>]) -> Vec<Words> {
    let mut places = Vec::new();
    for content in subtitles {
        let Content::Text(text) = &**content else {
            continue;
        };
        match places.iter_mut().find(|(place, _)| *place == text.place) {
            Some((_, spans)) => {
                let spans: &mut Vec<Span> = spans;
                spans.push(Span {
                    text: "\n".into(),
                    ..Span::default()
                });
                spans.extend(text.spans.iter().cloned());
            }
            None => places.push((text.place, text.spans.clone())),
        }
    }
    let number = |side| match side {
        Side::Start => 0,
        Side::Middle => 1,
        Side::End => 2,
    };
    let words = places.into_iter().map(|(place, spans)| Words {
        text: styled(&spans, true),
        outline: styled(&spans, false),
        across: number(place.across),
        down: number(place.down),
    });
    words.collect()
}

fn styled(spans: &[Span], has_colors: bool) -> StyledText {
    StyledText::from_markdown(&markdown(spans, has_colors)).unwrap_or_else(|problem| {
        debug_assert!(false, "{problem}");
        let plain: String = spans.iter().map(|span| span.text.as_str()).collect();
        StyledText::from_plain_text(&plain)
    })
}

/// Writes text in the only language that Slint reads styles from.
fn markdown(spans: &[Span], has_colors: bool) -> String {
    // It counts as a letter but can't be seen. Without it, marks beside a space or a quotation
    // mark would not count as marks.
    const JOINER: char = '\u{2060}';
    let mut result = String::new();
    for span in spans {
        let style = &span.style;
        for (i, line) in span.text.split('\n').enumerate() {
            if i > 0 {
                result.push('\n');
            }
            // Four spaces would make it a piece of code.
            let is_start = result.is_empty() || result.ends_with('\n');
            let line = if is_start { line.trim_start() } else { line };
            if line.is_empty() {
                continue;
            }
            let color = style.color.filter(|_| has_colors);
            if let Some([red, green, blue]) = color {
                let _ = write!(result, "<font color=\"#{red:02x}{green:02x}{blue:02x}\">");
            }
            if style.underline {
                result += "<u>";
            }
            let marks = [
                (style.bold, "**"),
                (style.italic, "*"),
                (style.strike, "~~"),
            ];
            let marks: Vec<&str> = marks
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, m)| *m)
                .collect();
            for mark in &marks {
                result += mark;
                result.push(JOINER);
            }
            for letter in line.chars() {
                // Slint uses this one for itself.
                if letter == '\u{E541}' {
                    continue;
                }
                if letter.is_ascii_punctuation() {
                    result.push('\\');
                }
                result.push(letter);
            }
            for mark in marks.iter().rev() {
                result.push(JOINER);
                result += mark;
            }
            if !marks.is_empty() {
                // Or the marks of the next part would seem to belong to these.
                result.push(JOINER);
            }
            if style.underline {
                result += "</u>";
            }
            if color.is_some() {
                result += "</font>";
            }
        }
    }
    result
}

pub fn drawings(subtitles: &[Arc<Content>]) -> Vec<Drawing> {
    let images = subtitles.iter().filter_map(|content| match &**content {
        Content::Image(image) => Some(image),
        Content::Text(_) => None,
    });
    images.map(drawing).collect()
}

fn drawing(image: &Image) -> Drawing {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(image.width, image.height);
    let pixels = buffer.make_mut_slice().iter_mut();
    for (pixel, value) in pixels.zip(&image.pixels) {
        let color = image.palette.get(usize::from(*value));
        let [r, g, b, a] = color.copied().unwrap_or_default();
        *pixel = Rgba8Pixel { r, g, b, a };
    }
    let [x, y, width, height] = [image.x, image.y, image.width, image.height].map(|n| n as f32);
    Drawing {
        image: slint::Image::from_rgba8(buffer),
        x,
        y,
        width,
        height,
        canvas_width: image.canvas.0 as f32,
        canvas_height: image.canvas.1 as f32,
    }
}

#[cfg(test)]
mod tests {
    use medium_subtitles::Style;

    use super::*;

    fn span(text: &str, style: Style) -> Span {
        Span {
            text: text.into(),
            style,
        }
    }

    /// Slint must not take anything in a subtitle for its own marks.
    #[test]
    fn every_text_stays_as_it_is() {
        for text in [
            "- We leave",
            "* when *the* tide does",
            "# 1. one",
            "1984. A year",
            "<b>&amp; [a](b) `c` ~~d~~ __e__ \\ | ==",
            "> \"Oh!\"",
            "    four spaces",
            "+++",
            "---",
            "http://example.com",
            "潮が引く。",
            "a\u{E541}b",
        ] {
            let found = styled(&[span(text, Style::default())], true);
            let expected = StyledText::from_plain_text(&text.trim_start().replace('\u{E541}', ""));
            assert_eq!(found, expected, "{text}");
        }
    }

    #[test]
    fn every_mix_of_styles_can_be_read() {
        let texts = ["a", " a ", "\"a\"", "...", "a\nb", "\n", "(a) - b"];
        for number in 0..32_u32 {
            let is_on = |bit: u32| number & (1 << bit) != 0;
            let style = Style {
                bold: is_on(0),
                italic: is_on(1),
                underline: is_on(2),
                strike: is_on(3),
                color: is_on(4).then_some([255, 200, 0]),
            };
            for text in texts {
                let spans = [
                    span("before", Style::default()),
                    span(text, style),
                    span(
                        "after",
                        Style {
                            italic: true,
                            ..style
                        },
                    ),
                ];
                let marked = markdown(&spans, true);
                let found = StyledText::from_markdown(&marked);
                let found = format!("{:?}", found.expect(&marked));
                // Marks that Slint did not understand would be part of the text.
                assert!(!found.contains('*') && !found.contains('~'), "{found}");
            }
        }
    }
}
