// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Checks that a seek finds the same pictures as playing up to that time.

use std::hash::{DefaultHasher, Hasher};

use medium_media::{Frame, Input, Output, Pixels, VideoDecoder};
use test_media::Recipe;

const TOLERANCE: f64 = 0.0005;

fn fingerprint(frame: &Frame) -> u64 {
    let Pixels::Memory(planes) = frame.pixels() else {
        panic!("software decodes to memory");
    };
    let mut hasher = DefaultHasher::new();
    for plane in planes {
        // Rows can end with bytes that are not part of the picture.
        for row in plane.data.chunks(plane.stride as usize) {
            hasher.write(&row[..(plane.width * frame.layout.bytes) as usize]);
        }
    }
    hasher.finish()
}

/// The time and content of up to `count` pictures from a time on.
fn pictures(
    input: &mut Input,
    decoder: &mut VideoDecoder,
    video: usize,
    from: f64,
    count: usize,
) -> Vec<(f64, u64)> {
    let mut found = Vec::new();
    while found.len() < count {
        match decoder.decode().unwrap() {
            Output::Frame(frame) if frame.time < from - TOLERANCE => {}
            Output::Frame(frame) => found.push((frame.time, fingerprint(&frame))),
            Output::NeedsPacket => loop {
                let packet = input.read().unwrap();
                // Sound is not for this decoder.
                if packet.as_ref().is_none_or(|p| p.stream() == video) {
                    break decoder.push(packet);
                }
            },
            Output::End => break,
        }
    }
    found
}

fn check(recipe: &Recipe) {
    let mut input = Input::open(&recipe.file().expect("make the test file")).unwrap();
    let stream = input.video().unwrap().expect("video");
    let sound = input.audio().unwrap().map(|sound| sound.index);
    let streams: Vec<usize> = [Some(stream.index), sound].into_iter().flatten().collect();
    input.select(&streams);
    let index = stream.index;
    let mut decoder = VideoDecoder::software(stream).unwrap();
    let all = pictures(&mut input, &mut decoder, index, f64::MIN, usize::MAX);
    println!(
        "{}: {} pictures from {:.3}",
        recipe.name,
        all.len(),
        all[0].0
    );
    assert!(all.len() >= 99, "{}", recipe.name);
    for time in [2.5, 0.0, 3.9, 1.0, 0.98, 1.37, 2.0, 0.04, 3.02] {
        input.seek(time).unwrap();
        decoder.flush();
        let found = pictures(&mut input, &mut decoder, index, time, 3);
        let expected = all.iter().filter(|(at, _)| *at >= time - TOLERANCE);
        let expected: Vec<_> = expected.take(3).copied().collect();
        assert_eq!(found, expected, "{} at {time}", recipe.name);
    }
}

#[test]
fn a_seek_finds_the_same_pictures() {
    for recipe in &test_media::SEEKING {
        check(recipe);
    }
}
