// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Closed captions that travel inside the video pictures, as A53 data. `Frame::captions` gives the
//! bytes of a picture, and FFmpeg's decoder turns them into the text on the screen.
//!
//! Only CEA-608 is read, and of it only the first field, which has the main language. FFmpeg can't
//! read CEA-708, but television sends CEA-608 along with it.

use medium_subtitles::{Place, Side, Span, Style, Styles, Text};

use crate::codec::Codec;
use crate::error::{Error, allocated, check};
use crate::ff;
use crate::input::Packet;

/// No picture has more triplets than this. FFmpeg's MPEG-2 decoder stops here too.
const MOST_BYTES: usize = 3 * 2000;

/// The height of the page that FFmpeg places the lines on.
const PAGE_HEIGHT: f64 = 288.0;

pub struct CaptionDecoder {
    codec: Codec,
    styles: Styles,
    /// What is on the screen.
    shown: Text,
}

impl CaptionDecoder {
    pub fn new() -> Result<Self, Error> {
        let codec = Codec::captions()?;
        Ok(Self {
            styles: Styles::read(&codec.subtitle_header()),
            codec,
            shown: Text::default(),
        })
    }

    /// Whether the bytes of a picture say anything. Many videos only carry empty ones.
    pub fn speaks(data: &[u8]) -> bool {
        data.as_chunks::<3>().0.iter().any(|triplet| {
            // Valid, of the first field, and not two zeroes with their parity bits.
            triplet[0] & 7 == 4 && (triplet[1] | triplet[2]) & 0x7F != 0
        })
    }

    /// Takes the bytes of the picture at a time, in seconds. Pictures must come in the order in
    /// which they are shown. Returns what is on the screen from then on, if that changed. A text
    /// without spans means nothing. Damaged data is skipped.
    pub fn decode(&mut self, data: &[u8], time: f64) -> Option<Text> {
        let length = data.len().min(MOST_BYTES) / 3 * 3;
        if length == 0 {
            return None;
        }
        let packet = packet(&data[..length], time).ok()?;
        let found = self.codec.decode_subtitle(&packet).ok()??;
        let found = found.get();
        // Each one is the whole screen, so only the last counts.
        let last = (found.num_rects as usize).checked_sub(1)?;
        let text = unsafe {
            let rect = &**found.rects.add(last);
            crate::subtitles::text(rect)?
        };
        let text = self.screen(&text);
        (text != self.shown).then(|| {
            self.shown = text.clone();
            text
        })
    }

    /// Turns FFmpeg's description of the screen into a text in the middle, at the top or at the
    /// bottom. It places every line on its own, which the simple style of the app can't show.
    fn screen(&self, event: &str) -> Text {
        let text = self.styles.embedded(event);
        let down = match first_height(event) {
            Some(height) if height < PAGE_HEIGHT / 2.0 => Side::Start,
            _ => Side::End,
        };
        Text {
            spans: tidy(&text.spans),
            place: Place {
                across: Side::Middle,
                down,
            },
        }
    }
}

/// The height of the first line, from a command such as `{\pos(38,243)}`.
fn first_height(event: &str) -> Option<f64> {
    let (_, position) = event.split_once("\\pos(")?;
    let (numbers, _) = position.split_once(')')?;
    numbers.split_once(',')?.1.parse().ok()
}

/// Removes the spaces that place lines on a television, and empty lines.
fn tidy(spans: &[Span]) -> Vec<Span> {
    let letters = spans
        .iter()
        .flat_map(|span| span.text.chars().map(|letter| (letter, span.style)));
    let letters: Vec<(char, Style)> = letters.collect();
    let is_space = |(letter, _): &(char, Style)| letter.is_whitespace();
    let mut found: Vec<Span> = Vec::new();
    for line in letters.split(|(letter, _)| *letter == '\n') {
        let Some(start) = line.iter().position(|letter| !is_space(letter)) else {
            continue;
        };
        let end = line.iter().rposition(|letter| !is_space(letter));
        let line = &line[start..=end.unwrap_or(start)];
        if let Some(last) = found.last_mut() {
            last.text.push('\n');
        }
        for &(letter, style) in line {
            match found.last_mut() {
                Some(last) if last.style == style => last.text.push(letter),
                _ => found.push(Span {
                    text: letter.into(),
                    style,
                }),
            }
        }
    }
    found
}

/// A packet with these bytes, for the decoder.
fn packet(data: &[u8], time: f64) -> Result<Packet, Error> {
    let packet = Packet(allocated(unsafe { ff::av_packet_alloc() })?);
    let length = data.len() as i32;
    check(
        unsafe { ff::av_new_packet(packet.0, length) },
        "read captions",
    )?;
    unsafe {
        std::ptr::copy_nonoverlapping(data.as_ptr(), (*packet.0).data, data.len());
        // In milliseconds, as `Codec::captions` says.
        (*packet.0).pts = (time * 1000.0) as i64;
    }
    Ok(packet)
}
