// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The slideshow of pictures.

use std::path::PathBuf;

use crate::{assert_clean, browse, run, value};

/// A picture, a video and another picture.
fn mixed(name: &str) -> PathBuf {
    let [png, jpeg, ..] = &test_media::STILLS;
    let video = &test_media::SEEKING[0];
    let files = [("1.png", png), ("2.mp4", video), ("3.jpg", jpeg)];
    test_media::folder(name, &files).unwrap()
}

#[test]
fn a_slideshow_goes_round_the_pictures_of_a_folder() {
    let first = mixed("slideshow").join("1.png");
    // Each picture stays for three seconds. The program ends halfway through one, which leaves
    // room for a busy computer or one that draws in software.
    for (end, place) in [("5.7", "3 of 3"), ("9.2", "1 of 3")] {
        let mut options = vec![first.to_str().unwrap(), "--stats", "--exit-after", end];
        options.extend(["--at", "1", "Set=slide-time=3", "--at", "1", "Slideshow"]);
        let text = assert_clean(&run(&options));
        assert_eq!(value(&text, "file"), place, "{end}");
        assert_eq!(value(&text, "page"), "Picture");
        assert_eq!(value(&text, "slideshow"), "true");
    }
}

#[test]
fn escape_editing_and_videos_stop_a_slideshow() {
    let first = mixed("slideshow-stops").join("1.png");
    for (commands, place) in [
        (&["Slideshow", "Slideshow"][..], "1 of 3"),
        (&["Slideshow", "Leave full screen"], "1 of 3"),
        (&["Slideshow", "Edit"], "1 of 3"),
        (&["Slideshow", "Next"], "2 of 3"),
    ] {
        let text = browse(&first, commands);
        assert_eq!(value(&text, "file"), place, "{commands:?}");
        assert_eq!(value(&text, "slideshow"), "false", "{commands:?}");
    }
    // Going on by hand does not.
    let last = first.with_file_name("3.jpg");
    let text = browse(&last, &["Slideshow", "Next"]);
    assert_eq!(value(&text, "slideshow"), "true");
}
