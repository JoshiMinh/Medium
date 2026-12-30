// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use medium_media::{Cut, Input, Keep, copy};

#[test]
fn a_part_and_single_streams_are_copied() {
    let file = test_media::SEEKING[0].file().unwrap();
    let folder = std::env::temp_dir().join(format!("medium-copy-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, keep, has_video, has_sound) in [
        ("all.mp4", Keep::All, true, true),
        ("all.mkv", Keep::All, true, true),
        ("sound.m4a", Keep::SoundOnly, false, true),
        ("silent.mp4", Keep::NoSound, true, false),
    ] {
        let to = folder.join(name);
        let cut = Cut {
            from: Some(1.5),
            to: Some(3.0),
            keep,
        };
        let copied = copy(&file, &to, cut).unwrap();
        // Keyframes are a second apart.
        let from = if has_video { 1.0 } else { 1.5 };
        assert!((copied.from - from).abs() < 0.05, "{name}: {}", copied.from);
        let written = Input::open(&to).unwrap();
        assert_eq!(written.video().unwrap().is_some(), has_video, "{name}");
        assert_eq!(written.audio().unwrap().is_some(), has_sound, "{name}");
        let length = written.duration().unwrap();
        assert!((length - (3.0 - from)).abs() < 0.2, "{name}: {length}");
    }
    std::fs::remove_dir_all(folder).unwrap();
}
