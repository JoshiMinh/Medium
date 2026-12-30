// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Makes videos with closed captions inside their pictures. `ffmpeg` can't write them, so they are
//! put into the raw video that it made.

use std::fs;
use std::path::PathBuf;

use crate::{make, media};

#[derive(Clone, Copy, Debug)]
pub enum Command {
    /// Writes a line out of sight, at the bottom.
    Load(&'static str),
    /// Swaps what was written for what is visible.
    Show,
    /// Empties the screen.
    Erase,
}

/// The pairs of bytes that say this, without their parity bits. Each picture carries one.
pub fn pairs(commands: &[Command]) -> Vec<[u8; 2]> {
    let mut pairs = Vec::new();
    // Television sends commands twice.
    let twice = |pairs: &mut Vec<[u8; 2]>, pair| pairs.extend([pair, pair]);
    for command in commands {
        match command {
            Command::Load(text) => {
                // Loading, erasing what is out of sight, and the start of the last row.
                for pair in [[0x14, 0x20], [0x14, 0x2E], [0x14, 0x60]] {
                    twice(&mut pairs, pair);
                }
                let letters = text.as_bytes().chunks(2);
                pairs.extend(letters.map(|two| [two[0], two.get(1).copied().unwrap_or(0)]));
            }
            Command::Show => twice(&mut pairs, [0x14, 0x2F]),
            Command::Erase => twice(&mut pairs, [0x14, 0x2C]),
        }
    }
    pairs
        .into_iter()
        .map(|pair| pair.map(with_parity))
        .collect()
}

/// Sets the highest bit so that an odd number of bits is set.
fn with_parity(byte: u8) -> u8 {
    byte | u8::from(byte.count_ones().is_multiple_of(2)) << 7
}

/// What a picture carries: a pair of the first field, and nothing of the second one.
pub fn triplets([first, second]: [u8; 2]) -> [u8; 6] {
    [0xFC, first, second, 0xFD, 0x80, 0x80]
}

/// When the captions of `video` change, in seconds, and what is visible from then on.
pub const SCREENS: [(f64, &str); 3] = [(1.0, "HELLO"), (2.0, ""), (3.0, "WORLD")];

/// Pictures for each second.
const RATE: usize = 25;

/// The pair of each of the 100 pictures, so that the screen changes as `SCREENS` says.
fn script() -> Vec<[u8; 2]> {
    let mut script = vec![[0x80, 0x80]; 4 * RATE];
    let mut put = |at: usize, commands: &[Command]| {
        for (i, pair) in pairs(commands).into_iter().enumerate() {
            script[at + i] = pair;
        }
    };
    put(5, &[Command::Load("HELLO")]);
    put(RATE, &[Command::Show]);
    put(2 * RATE, &[Command::Erase]);
    put(2 * RATE + 5, &[Command::Load("WORLD")]);
    put(3 * RATE, &[Command::Show]);
    script
}

/// Where captions are in the raw video of a codec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Codec {
    H264,
    Hevc,
    Mpeg2,
}

/// Four seconds of video whose pictures carry captions, in a container such as `mp4` or `ts`.
pub fn video(codec: Codec, container: &str) -> Result<PathBuf, String> {
    // Without B pictures, pictures are stored in the order in which they are shown.
    let (name, extension, encoder) = match codec {
        Codec::H264 => ("h264", "h264", "libx264 -bf 0 -x264-params aud=1"),
        Codec::Hevc => (
            "hevc",
            "hevc",
            "libx265 -x265-params log-level=error:bframes=0:aud=1",
        ),
        Codec::Mpeg2 => ("mpeg2", "m2v", "mpeg2video -bf 0 -b:v 2M"),
    };
    let raw = format!(
        "-f lavfi -i testsrc2=s=320x180:r={RATE}:d=4 -g {RATE} -pix_fmt yuv420p -c:v {encoder}"
    );
    let plain = make(
        &format!("captions-plain.{extension}"),
        raw.split_whitespace(),
    )?;
    let captioned = media().join(format!("captions-raw.{extension}"));
    if !captioned.exists() {
        let data = fs::read(plain).map_err(|e| e.to_string())?;
        let data = insert(codec, &data, &script());
        // Tests run at the same time, so each one writes its own file and then renames it.
        let own = captioned.with_extension(format!("{:?}", std::thread::current().id()));
        fs::write(&own, data).map_err(|e| e.to_string())?;
        fs::rename(&own, &captioned).map_err(|e| e.to_string())?;
    }
    let rate = RATE.to_string();
    let captioned = captioned.to_string_lossy();
    let arguments = ["-r", &rate, "-i", &captioned, "-c", "copy"];
    // Raw video has no times, which only some containers make up.
    let first = make(&format!("captions-{name}.mp4"), arguments)?;
    if container == "mp4" {
        return Ok(first);
    }
    let first = first.to_string_lossy();
    let arguments = ["-i", &first, "-c", "copy"];
    make(&format!("captions-{name}.{container}"), arguments)
}

/// Puts the pair of each picture before the data of its picture.
fn insert(codec: Codec, data: &[u8], script: &[[u8; 2]]) -> Vec<u8> {
    let starts = data
        .windows(3)
        .enumerate()
        .filter(|(_, bytes)| bytes == &[0, 0, 1])
        .map(|(at, _)| at);
    let mut result = Vec::new();
    let (mut copied, mut pictures) = (0, script.iter());
    // The next picture has no captions yet.
    let mut is_waiting = true;
    for start in starts {
        let Some(&kind) = data.get(start + 3) else {
            break;
        };
        let (is_new, is_data) = match codec {
            // An access unit delimiter starts a picture, and slices hold its data.
            Codec::H264 => (kind & 0x1F == 9, matches!(kind & 0x1F, 1 | 5)),
            Codec::Hevc => ((kind >> 1) == 35, (kind >> 1) < 32),
            // A picture header, and its first slice.
            Codec::Mpeg2 => (kind == 0, (1..=0xAF).contains(&kind)),
        };
        is_waiting |= is_new;
        if is_data && is_waiting {
            is_waiting = false;
            let Some(pair) = pictures.next() else {
                break;
            };
            // A start code can begin with one more zero.
            let start = start - usize::from(start > 0 && data[start - 1] == 0);
            result.extend(&data[copied..start]);
            result.extend(message(codec, *pair));
            copied = start;
        }
    }
    result.extend(&data[copied..]);
    result
}

/// A message of a user with the captions of one picture, as A53 describes it.
fn message(codec: Codec, pair: [u8; 2]) -> Vec<u8> {
    let triplets = triplets(pair);
    let mut captions = b"GA94\x03".to_vec();
    captions.extend([0x40 | (triplets.len() / 3) as u8, 0xFF]);
    captions.extend(triplets);
    captions.push(0xFF);
    if codec == Codec::Mpeg2 {
        return [&[0, 0, 1, 0xB2][..], &captions].concat();
    }
    // Country and provider come first, then the type and size of the message.
    let body = [&[0xB5, 0x00, 0x31][..], &captions].concat();
    let body = [&[4, body.len() as u8][..], &body, &[0x80]].concat();
    let header: &[u8] = match codec {
        Codec::H264 => &[0, 0, 0, 1, 6],
        _ => &[0, 0, 0, 1, 39 << 1, 1],
    };
    let mut result = header.to_vec();
    let mut zeroes = 0;
    for byte in body {
        // Inside a message, nothing may look like a start code.
        if zeroes == 2 && byte <= 3 {
            result.push(3);
            zeroes = 0;
        }
        zeroes = if byte == 0 { zeroes + 1 } else { 0 };
        result.push(byte);
    }
    result
}
