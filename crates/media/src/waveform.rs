// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! How loud a song is over its length, for the drawing that shows where one is in it.

use std::path::Path;

use crate::audio::{AudioDecoder, Sound};
use crate::input::Input;

/// Enough to find the loudest places, and quick to make.
const RATE: u32 = 8000;

/// How finely the loudness is first noted, in seconds. The length is often only known at the end.
const PIECE: f64 = 0.01;

/// The loudest sample in each of `parts` equal parts of a song, where the loudest of all is 1.
/// The song begins at `start` and takes `length` seconds, or without one goes to the end of the
/// file. Decodes all of it, and stops with nothing as soon as `goes_on` says no.
pub fn waveform(
    path: &Path,
    start: f64,
    length: Option<f64>,
    parts: usize,
    goes_on: impl Fn() -> bool,
) -> Result<Option<Vec<f32>>, String> {
    crate::check_libraries()?;
    let mut input = Input::open(path).map_err(|e| e.to_string())?;
    let stream = input.audio().map_err(|e| e.to_string())?;
    let stream = stream.ok_or("there is no sound in this file")?;
    input.select(&[stream.index]);
    let mut decoder = AudioDecoder::new(stream, RATE, 1).map_err(|e| e.to_string())?;
    if start > 0.0 {
        input.seek(start).map_err(|e| e.to_string())?;
    }
    let most = length.map_or(usize::MAX, |length| (length / PIECE) as usize);
    let mut pieces: Vec<f32> = Vec::new();
    loop {
        match decoder.decode().map_err(|e| e.to_string())? {
            Sound::Samples(samples) => {
                for (i, sample) in samples.data.iter().enumerate() {
                    let time = samples.time + i as f64 / f64::from(RATE) - start;
                    let piece = (time / PIECE) as usize;
                    // A damaged file can claim any time.
                    if time >= 0.0 && piece < most.min(MOST_PIECES) {
                        if piece >= pieces.len() {
                            pieces.resize(piece + 1, 0.0);
                        }
                        pieces[piece] = pieces[piece].max(sample.abs());
                    }
                }
                if length.is_some_and(|length| samples.time >= start + length) {
                    break;
                }
            }
            Sound::NeedsPacket => {
                if !goes_on() {
                    return Ok(None);
                }
                let packet = input.read().map_err(|e| e.to_string())?;
                decoder.push(packet);
            }
            Sound::End => break,
        }
    }
    Ok(Some(shaped(&pieces, parts)))
}

/// A day of sound.
const MOST_PIECES: usize = (86_400.0 / PIECE) as usize;

/// Brings the pieces to the wanted number of parts, the loudest of them 1.
fn shaped(pieces: &[f32], parts: usize) -> Vec<f32> {
    let loudest = pieces.iter().copied().fold(0.0, f32::max);
    let scale = if loudest > 0.0 { 1.0 / loudest } else { 0.0 };
    let part = |i: usize| {
        let from = i * pieces.len() / parts;
        // A very short song has fewer pieces than parts.
        let to = ((i + 1) * pieces.len() / parts).max(from + 1);
        let within = pieces.get(from..to.min(pieces.len())).unwrap_or_default();
        (within.iter().copied().fold(0.0, f32::max) * scale).min(1.0)
    };
    (0..parts).map(part).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loudest_part_is_one() {
        assert_eq!(shaped(&[0.1, 0.2, 0.5, 0.25], 2), [0.4, 1.0]);
        assert_eq!(shaped(&[0.5], 3), [1.0, 1.0, 1.0]);
        assert_eq!(shaped(&[], 2), [0.0, 0.0]);
    }
}
