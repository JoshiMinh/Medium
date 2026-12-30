// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What the tags of a file say, read from a file that is built here byte by byte.

use std::fs;

use medium_media::Input;

/// An MP3 file whose tag holds words that are not synchronised, as most programs write them.
fn song(words: &str) -> Vec<u8> {
    // UTF-8, the language, and an empty description.
    let mut content = b"\x03eng\0".to_vec();
    content.extend(words.as_bytes());
    let mut frame = b"USLT".to_vec();
    frame.extend((content.len() as u32).to_be_bytes());
    frame.extend([0, 0]);
    frame.extend(content);
    // The length of the tag takes seven bits of each byte.
    let length = [21, 14, 7, 0].map(|shift| (frame.len() >> shift & 0x7F) as u8);
    let mut file = b"ID3\x03\0\0".to_vec();
    file.extend(length);
    file.extend(frame);
    // Silence: MPEG 1 layer 3, 128 kbit/s, 44.1 kHz.
    for _ in 0..20 {
        file.extend([0xFF, 0xFB, 0x90, 0x00]);
        file.extend([0; 413]);
    }
    file
}

#[test]
fn finds_the_tags_that_are_wanted() {
    let file = std::env::temp_dir().join(format!("medium-tags-{}.mp3", std::process::id()));
    let words = "[00:01.00]We leave\nwhen the tide does.";
    fs::write(&file, song(words)).unwrap();
    let input = Input::open(&file).unwrap();
    let is_lyrics = |name: &str| name.starts_with("lyrics");
    assert_eq!(input.tags(is_lyrics, 1000), [words]);
    assert_eq!(input.tags(is_lyrics, 10), ["[00:01.00]"]);
    assert_eq!(input.tags(|_| false, 1000), [""; 0]);
    drop(input);
    fs::remove_file(file).unwrap();
}
