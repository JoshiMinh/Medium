// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Checks that sound and pictures decoded from the same file belong together in time.

use medium_media::{AudioDecoder, Input, Output, Pixels, Sound, VideoDecoder};
use test_media::Recipe;

/// Not the rate of any test file but one, so sound is converted.
const RATE: u32 = 48_000;

/// All sound of a file: the time of the first sample, and the left channel. Checks that the
/// samples follow each other without gaps.
fn sound(recipe: &Recipe) -> (f64, Vec<f32>) {
    let mut input = Input::open(&recipe.file().expect("make the test file")).unwrap();
    let stream = input.audio().unwrap().expect("sound");
    input.select(&[stream.index]);
    let mut decoder = AudioDecoder::new(stream, RATE, 2).unwrap();
    let (mut start, mut left) = (None, Vec::new());
    loop {
        match decoder.decode().unwrap() {
            Sound::Samples(samples) => {
                let start = *start.get_or_insert(samples.time);
                let expected = start + left.len() as f64 / RATE as f64;
                let gap = (samples.time - expected).abs();
                assert!(gap < 0.002, "{}: a gap of {gap} s", recipe.name);
                left.extend(samples.data.iter().step_by(2));
            }
            Sound::NeedsPacket => decoder.push(input.read().unwrap()),
            Sound::End => return (start.expect("some sound"), left),
        }
    }
}

/// When the picture turns white.
fn flashes(recipe: &Recipe) -> Vec<f64> {
    let mut input = Input::open(&recipe.file().expect("make the test file")).unwrap();
    let stream = input.video().unwrap().expect("video");
    input.select(&[stream.index]);
    let mut decoder = VideoDecoder::software(stream).unwrap();
    let (mut was_white, mut times) = (false, Vec::new());
    loop {
        match decoder.decode().unwrap() {
            Output::Frame(frame) => {
                let Pixels::Memory(planes) = frame.pixels() else {
                    panic!("software decodes to memory");
                };
                let is_white = planes[0].data[0] > 128;
                if is_white && !was_white {
                    times.push(frame.time);
                }
                was_white = is_white;
            }
            Output::NeedsPacket => decoder.push(input.read().unwrap()),
            Output::End => return times,
        }
    }
}

/// When the tone begins after silence.
fn tones(recipe: &Recipe) -> Vec<f64> {
    let (start, left) = sound(recipe);
    let mut silent = usize::MAX / 2;
    let mut times = Vec::new();
    for (i, value) in left.iter().enumerate() {
        if value.abs() < 0.2 {
            silent += 1;
            continue;
        }
        if silent > RATE as usize / 2 {
            times.push(start + i as f64 / RATE as f64);
        }
        silent = 0;
    }
    times
}

#[test]
fn flashes_and_tones_come_together() {
    for recipe in &test_media::FLASH_AND_TONE {
        let (flashes, tones) = (flashes(recipe), tones(recipe));
        println!("{}: flashes {flashes:.4?}, tones {tones:.4?}", recipe.name);
        assert_eq!((flashes.len(), tones.len()), (5, 5));
        for (flash, tone) in flashes.iter().zip(&tones) {
            assert!((flash - tone).abs() < 0.005, "{}", recipe.name);
        }
    }
}

#[test]
fn converting_the_rate_keeps_the_length() {
    let (start, left) = sound(&test_media::FLAC);
    assert_eq!(start, 0.0);
    let expected = 3 * RATE as usize;
    assert!(left.len().abs_diff(expected) <= 2, "{} samples", left.len());
    // The end is there too, not cut off inside the converter.
    let end = &left[left.len() - 200..];
    // The tone peaks at 0.125, and at 0.088 after mono is spread over two channels.
    assert!(end.iter().any(|v| v.abs() > 0.05), "the end is silent");
}
