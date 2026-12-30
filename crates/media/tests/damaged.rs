// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Changes bytes of video and sound files in many ways, and reads them. Errors are expected. A
//! crash, a panic or a read without end is not.

use std::time::{Duration, Instant};

use medium_media::{AudioDecoder, Input, Output, VideoDecoder};
use test_media::Recipe;

/// Damaged copies of each file.
const COPIES: usize = 300;

/// No more is read from one copy.
const PACKETS: usize = 400;

/// The same numbers on every run, so that a failure can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end.max(1) as u64) as usize
    }
}

fn damage(bytes: &[u8], random: &mut Random) -> Vec<u8> {
    let mut copy = bytes.to_vec();
    match random.below(4) {
        // Cut short.
        0 => copy.truncate(random.below(bytes.len())),
        // A few bytes anywhere.
        1 => {
            for _ in 0..1 + random.below(32) {
                let place = random.below(copy.len());
                copy[place] = random.below(256) as u8;
            }
        }
        // The start, where the header says what follows.
        2 => {
            for _ in 0..1 + random.below(8) {
                let place = random.below(copy.len().min(512));
                copy[place] = [0, 1, 127, 128, 255][random.below(5)];
            }
        }
        // A stretch of nothing.
        _ => {
            let from = random.below(copy.len());
            let to = copy.len().min(from + random.below(4096));
            copy[from..to].fill(0);
        }
    }
    copy
}

/// Reads and decodes what there is.
fn read(path: &std::path::Path) {
    let Ok(mut input) = Input::open(path) else {
        return;
    };
    let video = input.video().ok().flatten();
    let sound = input.audio().ok().flatten();
    let streams: Vec<usize> = video
        .iter()
        .chain(&sound)
        .map(|stream| stream.index)
        .collect();
    input.select(&streams);
    let video_index = video.as_ref().map(|stream| stream.index);
    let sound_index = sound.as_ref().map(|stream| stream.index);
    let mut video = video.and_then(|stream| VideoDecoder::software(stream).ok());
    let mut sound = sound.and_then(|stream| AudioDecoder::new(stream, 48_000, 2).ok());
    for _ in 0..PACKETS {
        let Ok(Some(packet)) = input.read() else {
            return;
        };
        let index = Some(packet.stream());
        if let Some(decoder) = video.as_mut().filter(|_| index == video_index) {
            decoder.push(Some(packet));
            while let Ok(Output::Frame(_)) = decoder.decode() {}
        } else if let Some(decoder) = sound.as_mut().filter(|_| index == sound_index) {
            decoder.push(Some(packet));
            while let Ok(medium_media::Sound::Samples(_)) = decoder.decode() {}
        }
    }
}

fn check(recipe: &Recipe) {
    let bytes = std::fs::read(recipe.file().expect("make the test file")).unwrap();
    let name = format!("damaged-{}-{}", std::process::id(), recipe.name);
    let path = std::env::temp_dir().join(name);
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for copy in 0..COPIES {
        std::fs::write(&path, damage(&bytes, &mut random)).unwrap();
        let started = Instant::now();
        read(&path);
        let took = started.elapsed();
        assert!(took < Duration::from_secs(20), "copy {copy} took {took:?}");
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn damaged_videos_crash_nothing() {
    check(&test_media::SEEKING[0]);
}

#[test]
fn damaged_songs_crash_nothing() {
    check(&test_media::FLAC);
}
