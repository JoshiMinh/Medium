// Copyright © 2026 StackBase Inc. All rights reserved.

use medium_media::{Input, Shots, convert};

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
        convert(&file, &to, Some(1.5), Some(2.5), &mut |_| true).unwrap();
        let written = Input::open(&to).unwrap();
        assert_eq!(written.video().unwrap().is_some(), has_video, "{name}");
        assert!(written.audio().unwrap().is_some(), "{name}");
        let length = written.duration().unwrap();
        assert!((length - 1.0).abs() < 0.15, "{name}: {length}");
    }
    let stopped = convert(&file, &folder.join("b.mp3"), None, None, &mut |_| false);
    assert_eq!(stopped, Err("stopped".into()));
    let mut shots = Shots::open(&file, 160).unwrap();
    shots.seek(2.2).unwrap();
    let shot = shots.next(0.0).unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (160, 90));
    std::fs::remove_dir_all(folder).unwrap();
}
