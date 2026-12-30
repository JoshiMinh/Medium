// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What files say about themselves, also files that are damaged or that no decoder knows.

use std::fs;
use std::path::{Path, PathBuf};

use medium_media::{AudioDecoder, Input, Output, Sound, VideoDecoder};
use test_media::{MPEG4, SEEKING};

fn temporary(name: &str, bytes: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("medium-about-{}-{name}", std::process::id()));
    fs::write(&path, bytes).unwrap();
    path
}

/// Opens a file and asks everything about it. Decodes its start, because a damaged file can lie.
fn look_at(path: &Path) {
    let mut input = match Input::open(path) {
        Ok(input) => input,
        Err(error) => return assert!(!error.in_plain_words().is_empty()),
    };
    let _ = (input.container(), input.bit_rate(), input.duration());
    let mut decoders = (None, None);
    let mut streams = Vec::new();
    if let Ok(Some(video)) = input.video() {
        let _ = (input.about(&video), video.size(), video.codec_name());
        streams.push(video.index);
        if video.has_decoder() {
            decoders.0 = VideoDecoder::software(video).ok().map(|d| (d, streams[0]));
        }
    }
    if let Ok(Some(audio)) = input.audio() {
        let _ = (input.about(&audio), audio.codec_name());
        streams.push(audio.index);
        if audio.has_decoder() {
            let index = audio.index;
            decoders.1 = AudioDecoder::new(audio, 48_000, 2).ok().map(|d| (d, index));
        }
    }
    input.select(&streams);
    for _ in 0..30 {
        let Ok(Some(packet)) = input.read() else {
            break;
        };
        if let Some((video, _)) = decoders.0.as_mut().filter(|d| d.1 == packet.stream()) {
            video.push(Some(packet));
            while let Ok(Output::Frame(_)) = video.decode() {}
        } else if let Some((audio, _)) = decoders.1.as_mut().filter(|d| d.1 == packet.stream()) {
            audio.push(Some(packet));
            while let Ok(Sound::Samples(_)) = audio.decode() {}
        }
    }
}

#[test]
fn tells_what_a_file_is_made_of() {
    let path = SEEKING[0].file().expect("make the test file");
    let input = Input::open(&path).unwrap();
    assert!(input.container().contains("MOV"), "{}", input.container());
    assert!(input.bit_rate() > 0);
    let video = input.about(&input.video().unwrap().unwrap());
    assert!(video.codec.contains("H.264"), "{}", video.codec);
    assert_eq!((video.width, video.height), (320, 180));
    assert_eq!(video.frame_rate, 25.0);
    let sound = input.about(&input.audio().unwrap().unwrap());
    assert!(sound.codec.contains("AAC"), "{}", sound.codec);
    assert_eq!((sound.sample_rate, sound.channels), (44_100, 1));
    assert_eq!(sound.layout, "mono");
}

#[test]
fn names_a_codec_that_no_decoder_knows() {
    let whole = fs::read(MPEG4.file().expect("make the test file")).unwrap();
    let mut bytes = whole.clone();
    for at in 0..bytes.len() - 4 {
        if &bytes[at..at + 4] == b"FMP4" {
            bytes[at..at + 4].copy_from_slice(b"ZZZZ");
        }
    }
    assert!(bytes != whole);
    let path = temporary("unknown.avi", &bytes);
    let input = Input::open(&path).unwrap();
    let video = input.video().unwrap().expect("a video stream");
    assert!(!video.has_decoder());
    assert_eq!(video.codec_name(), "an unknown codec (ZZZZ)");
    // Windows does not remove a file that is still open.
    drop(input);
    fs::remove_file(path).unwrap();
}

#[test]
fn a_file_of_noise_says_why_in_plain_words() {
    let path = temporary("noise.mp4", &[0x5A; 4096]);
    let error = Input::open(&path).err().expect("this is no video");
    assert!(error.in_plain_words().contains("damaged"), "{error}");
    fs::remove_file(path).unwrap();
}

#[test]
fn damaged_files_do_not_crash() {
    let recipes = [&SEEKING[0], &SEEKING[1], &SEEKING[2], &SEEKING[4]];
    let mut random = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |below: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % below as u64) as usize
    };
    for recipe in recipes {
        let path = recipe.file().expect("make the test file");
        let whole = fs::read(path).unwrap();
        for round in 0..40 {
            let mut bytes = whole.clone();
            // Cut off, or with some bytes changed, mostly near the start where the header is.
            match round % 4 {
                0 => bytes.truncate(next(whole.len())),
                1 => bytes.iter_mut().skip(whole.len() / 3).for_each(|b| *b = 0),
                _ => {
                    for _ in 0..1 + next(40) {
                        let reach = if round % 4 == 2 { 2000 } else { whole.len() };
                        let at = next(reach.min(whole.len()));
                        bytes[at] = next(256) as u8;
                    }
                }
            }
            let path = temporary(&format!("damaged-{}", recipe.name), &bytes);
            look_at(&path);
            fs::remove_file(path).unwrap();
        }
    }
}
