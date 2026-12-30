// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use medium_media::{Encoding, Input, Shots, convert};

#[test]
fn sound_and_video_are_converted() {
    let file = test_media::SEEKING[0].file().unwrap();
    let folder = std::env::temp_dir().join(format!("medium-convert-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, has_video) in [
        ("a.mp3", false),
        ("a.opus", false),
        ("a.flac", false),
        ("a.wav", false),
        ("a.webm", true),
    ] {
        let to = folder.join(name);
        let usual = Encoding::default();
        convert(&file, &to, Some(1.5), Some(2.5), usual, &mut |_| true).unwrap();
        let written = Input::open(&to).unwrap();
        assert_eq!(written.video().unwrap().is_some(), has_video, "{name}");
        assert!(written.audio().unwrap().is_some(), "{name}");
        let length = written.duration().unwrap();
        assert!((length - 1.0).abs() < 0.15, "{name}: {length}");
    }
    let usual = Encoding::default();
    let stopped = convert(&file, &folder.join("b.mp3"), None, None, usual, &mut |_| {
        false
    });
    assert_eq!(stopped, Err("stopped".into()));
    let mut shots = Shots::open(&file, 160).unwrap();
    shots.seek(2.2).unwrap();
    let shot = shots.next(0.0).unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (160, 90));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_size_and_a_quality_can_be_chosen() {
    let file = test_media::SEEKING[0].file().unwrap();
    let folder = std::env::temp_dir().join(format!("medium-quality-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let written = |name: &str, quality, largest| {
        let to = folder.join(name);
        let encoding = Encoding { quality, largest };
        convert(&file, &to, Some(1.0), Some(2.0), encoding, &mut |_| true).unwrap();
        to
    };
    let size = |path: &std::path::Path| {
        let video = Input::open(path).unwrap().video().unwrap().unwrap();
        video.size().unwrap().pixels
    };
    let small = written("small.mkv", None, Some(64));
    assert_eq!(size(&small).1, 64);
    let bytes = |path: &std::path::Path| std::fs::metadata(path).unwrap().len();
    for name in ["mkv", "mp3", "opus"] {
        let low = written(&format!("low.{name}"), Some(5), None);
        let high = written(&format!("high.{name}"), Some(95), None);
        assert!(bytes(&low) < bytes(&high), "{name}");
    }
    std::fs::remove_dir_all(folder).unwrap();
}
