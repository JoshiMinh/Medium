// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Reads the closed captions inside the pictures of videos.

use std::fs;
use std::path::Path;

use medium_media::{CaptionDecoder, Input, Output, VideoDecoder};
use medium_subtitles::{Side, Text};
use test_media::captions::{Codec, Command, SCREENS, pairs, triplets, video};

/// Decodes a video from a time on. Returns when the captions change, and what they say then.
/// Stops at the first problem, as damaged files have some.
fn screens(path: &Path, from: f64) -> Vec<(f64, Text)> {
    let mut found = Vec::new();
    let Ok(mut input) = Input::open(path) else {
        return found;
    };
    let Ok(Some(stream)) = input.video() else {
        return found;
    };
    input.select(&[stream.index]);
    let Ok(mut decoder) = VideoDecoder::software(stream) else {
        return found;
    };
    if from > 0.0 && input.seek(from).is_err() {
        return found;
    }
    let mut captions = CaptionDecoder::new().unwrap();
    loop {
        match decoder.decode() {
            Ok(Output::Frame(frame)) => {
                let data = frame.captions().unwrap_or_default();
                if let Some(text) = captions.decode(data, frame.time) {
                    found.push((frame.time, text));
                }
            }
            Ok(Output::NeedsPacket) => decoder.push(input.read().ok().flatten()),
            Ok(Output::End) | Err(_) => return found,
        }
    }
}

fn words(screens: &[(f64, Text)]) -> Vec<(f64, String)> {
    let words = |(time, text): &(f64, Text)| ((time * 100.0).round() / 100.0, text.plain());
    screens.iter().map(words).collect()
}

fn expected(screens: &[(f64, &str)]) -> Vec<(f64, String)> {
    let own = |(time, text): &(f64, &str)| (*time, text.to_string());
    screens.iter().map(own).collect()
}

#[test]
fn reads_them_from_the_pictures() {
    for (codec, container) in [
        (Codec::H264, "mp4"),
        (Codec::H264, "ts"),
        (Codec::Hevc, "mkv"),
        (Codec::Mpeg2, "ts"),
    ] {
        let path = video(codec, container).unwrap();
        let found = screens(&path, 0.0);
        assert_eq!(words(&found), expected(&SCREENS), "{codec:?} {container}");
        // They are at the bottom of the screen, as the script says.
        assert_eq!(found[0].1.place.down, Side::End);
    }
}

#[test]
fn a_jump_reads_them_anew() {
    let path = video(Codec::H264, "mp4").unwrap();
    // Nothing from before the jump is left.
    assert_eq!(words(&screens(&path, 2.0)), expected(&SCREENS[2..]));
}

/// Feeds pictures to a fresh decoder and returns the screens.
fn feed(commands: &[Command]) -> Vec<String> {
    let mut decoder = CaptionDecoder::new().unwrap();
    let pictures = pairs(commands).into_iter().enumerate();
    let screens = pictures.filter_map(|(i, pair)| {
        let time = i as f64 * 0.04;
        decoder.decode(&triplets(pair), time)
    });
    screens.map(|text| text.plain()).collect()
}

#[test]
fn a_screen_is_reported_once() {
    let show = [Command::Load("HELLO"), Command::Show];
    assert_eq!(feed(&show), ["HELLO"]);
    let commands = [
        Command::Erase,
        Command::Load("HELLO"),
        Command::Show,
        Command::Erase,
        Command::Erase,
    ];
    assert_eq!(feed(&commands), ["HELLO", ""]);
}

#[test]
fn knows_whether_anything_is_said() {
    assert!(CaptionDecoder::speaks(&triplets([0x94, 0x2C])));
    // Nothing, not valid, only the second field, only CEA-708, and too short.
    for data in [
        &triplets([0x80, 0x80])[..],
        &[0xF8, 0x94, 0x2C],
        &[0xFD, 0x94, 0x2C],
        &[0xFE, 0x94, 0x2C],
        &[0xFC, 0x94],
        &[],
    ] {
        assert!(!CaptionDecoder::speaks(data), "{data:?}");
    }
}

/// Numbers that look random and are the same in every run.
fn random() -> impl FnMut(usize) -> usize {
    let mut state = 0x2026_1228_u64;
    move |below| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    }
}

#[test]
fn survives_damaged_data() {
    let mut random = random();
    let good = pairs(&[Command::Load("HELLO"), Command::Show, Command::Erase]);
    for _ in 0..500 {
        let mut decoder = CaptionDecoder::new().unwrap();
        for i in 0..200 {
            let mut data = Vec::new();
            for _ in 0..random(4) {
                data.extend(triplets(good[random(good.len())]));
            }
            for _ in 0..random(30) {
                // Mostly valid triplets of the first field, whose bytes reach the decoder.
                let kind = [0xFC, 0xFC, 0xFC, 0xFD, 0xFE, random(256) as u8][random(6)];
                // Commands are rare among random bytes.
                let first = match random(2) {
                    0 => 0x10 + random(16) as u8,
                    _ => random(256) as u8,
                };
                data.extend([kind, first, random(256) as u8]);
            }
            // Sometimes it breaks off in a triplet.
            data.truncate(data.len().saturating_sub(random(3)));
            let text = decoder.decode(&data, f64::from(i) * 0.3);
            // A screen has 15 rows of 32 characters.
            assert!(text.is_none_or(|text| text.plain().chars().count() <= 15 * 33));
        }
    }
    let mut decoder = CaptionDecoder::new().unwrap();
    for time in [f64::NAN, f64::INFINITY, f64::MIN, -1.0] {
        decoder.decode(&triplets([0x94, 0x2F]), time);
    }
    decoder.decode(&vec![0xFC; 1 << 20], 1.0);
}

#[test]
fn survives_damaged_videos() {
    let mut random = random();
    for (codec, container) in [(Codec::H264, "ts"), (Codec::Mpeg2, "ts")] {
        let good = fs::read(video(codec, container).unwrap()).unwrap();
        let path = std::env::temp_dir().join(format!(
            "medium-captions-{}-{codec:?}.{container}",
            std::process::id()
        ));
        for _ in 0..30 {
            let mut bytes = good.clone();
            for _ in 0..1 + random(200) {
                let at = random(bytes.len());
                bytes[at] = random(256) as u8;
            }
            fs::write(&path, bytes).unwrap();
            screens(&path, 0.0);
        }
        fs::remove_file(path).unwrap();
    }
}
