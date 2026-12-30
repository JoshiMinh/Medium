// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Frame by frame, repeating a part, and a minimised window.

use super::*;

const NEXT: &str = "Next frame";
const PREVIOUS: &str = "Previous frame";
const MARK: &str = "Repeat a part";
/// In the background, the window only acts as if minimised, and a second time as if brought back.
const MINIMISE: &str = "Minimise";

/// Runs each command at its time, and returns what the program printed at `end`.
fn timed(recipe: &Recipe, commands: &[(&str, &str)], end: &str) -> String {
    let file = recipe.file().expect("make the test file");
    let mut options = vec![file.to_str().unwrap(), "--stats", "--exit-after", end];
    for (time, command) in commands {
        options.extend(["--at", time, command]);
    }
    let text = assert_clean(&run(&options));
    println!("{} {commands:?}: {text}", recipe.name);
    text
}

fn picture(text: &str) -> f64 {
    number(text, "picture")
}

fn position(text: &str) -> f64 {
    number(text, "position")
}

fn assert_near(found: f64, expected: f64, what: &str) {
    assert!((found - expected).abs() < 0.005, "{what}: {found}");
}

#[test]
fn steps_through_the_pictures_of_a_paused_video() {
    let file = test_media::SEEKING[0].file().unwrap();
    for (commands, expected) in [
        (&[NEXT, NEXT, NEXT][..], 2.12),
        (&[NEXT, NEXT, NEXT, PREVIOUS], 2.08),
        // Across a keyframe, and on from there in both directions.
        (&[PREVIOUS], 1.96),
        (&[PREVIOUS, PREVIOUS, NEXT], 1.96),
    ] {
        let all = [&[PAUSE, "Go to=2"][..], commands].concat();
        let text = browse(&file, &all);
        assert_near(picture(&text), expected, &format!("{commands:?}"));
        assert_near(position(&text), expected, "position");
    }
    // Both ends of the file stop.
    let text = browse(&file, &[PAUSE, "Go to=0", PREVIOUS]);
    assert_near(picture(&text), 0.0, "start");
    let text = browse(&file, &[PAUSE, "Go to=4", NEXT, NEXT]);
    assert_near(picture(&text), 3.96, "end");
    let text = browse(&file, &[PAUSE, "Go to=4", PREVIOUS]);
    assert_near(picture(&text), 3.92, "before the end");
}

#[test]
fn steps_backwards_in_every_kind_of_container() {
    // The last one is a bare stream, which says nothing about the times of its pictures.
    for recipe in &test_media::SEEKING[..5] {
        let file = recipe.file().unwrap();
        let start = picture(&browse(&file, &[PAUSE, "Go to=2"]));
        let back = picture(&browse(&file, &[PAUSE, "Go to=2", PREVIOUS]));
        assert_near(back, start - 0.04, recipe.name);
    }
}

#[test]
fn a_step_pauses_and_playback_goes_on_from_the_picture() {
    let recipe = &test_media::SEEKING[0];
    let text = timed(recipe, &[("1", NEXT)], "2.5");
    assert!(position(&text) < 1.3, "not paused");
    assert_near(position(&text), picture(&text), "paused");

    let commands = [
        ("0.5", PAUSE),
        ("1", "Go to=1"),
        ("1.5", NEXT),
        ("2", PAUSE),
    ];
    let text = timed(recipe, &commands, "3");
    // A second of playing after the picture that was stepped to.
    assert!(position(&text) > 1.6 && position(&text) < 2.3, "{text}");
    assert!((position(&text) - picture(&text)).abs() < 0.1, "{text}");
    assert_eq!(number(&text, "sound gaps"), 0.0);
}

/// Marks the part from `start` to `end` while paused, then plays.
fn repeat<'a>(start: &'a str, end: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("0.3", PAUSE),
        ("0.6", start),
        ("0.9", MARK),
        ("1.2", end),
        ("1.5", MARK),
        ("1.8", PAUSE),
    ]
}

#[test]
fn a_part_between_two_points_repeats() {
    let recipe = &test_media::SEEKING[0];
    let commands = repeat("Go to=1", "Go to=2");
    // Longer than the part, several times over.
    let text = timed(recipe, &commands, "5.3");
    assert_eq!(value(&text, "part"), "1.000 to 2.000");
    assert!(position(&text) >= 1.0 && position(&text) < 2.1, "{text}");
    assert_eq!(number(&text, "sound gaps"), 0.0);

    let third = [commands.as_slice(), &[("2", MARK)]].concat();
    let text = timed(recipe, &third, "4");
    assert_eq!(value(&text, "part"), "- to -");
    assert!(position(&text) > 2.5, "{text}");

    let past = [commands.as_slice(), &[("2", "Go to=2.5")]].concat();
    let text = timed(recipe, &past, "3");
    assert!(
        position(&text) > 3.0,
        "a jump past the end is undone: {text}"
    );
}

#[test]
fn a_part_that_ends_with_the_file_repeats_too() {
    let text = timed(
        &test_media::SEEKING[0],
        &repeat("Go to=3", "Go to=4"),
        "4.3",
    );
    assert!(position(&text) >= 3.0 && position(&text) <= 4.0, "{text}");
    // The next file of the folder did not take over.
    assert_eq!(value(&text, "name"), "seek-h264.mp4");
}

#[test]
fn another_file_has_no_part_to_repeat() {
    let song = &test_media::FLAC;
    let folder = test_media::folder("part", &[("1.flac", song), ("2.flac", song)]).unwrap();
    let text = browse(&folder.join("1.flac"), &[MARK, "Next"]);
    assert_eq!(value(&text, "part"), "- to -");
}

#[test]
fn a_minimised_window_plays_sound_without_decoding_pictures() {
    let video = &test_media::H264;
    let text = timed(video, &[("1", MINIMISE)], "4");
    // Sixty pictures a second, for one second.
    assert!(number(&text, "shown") < 100.0, "{text}");
    assert!(picture(&text) < 1.3 && position(&text) > 3.0, "{text}");
    assert_eq!(number(&text, "sound gaps"), 0.0);

    // The window comes back between two keyframes, which are two seconds apart.
    let text = timed(video, &[("1", MINIMISE), ("4.5", MINIMISE)], "5.5");
    assert!(number(&text, "shown") < 200.0, "{text}");
    assert!(position(&text) > 4.5, "{text}");
    assert!((position(&text) - picture(&text)).abs() < 0.1, "{text}");
    assert_eq!(number(&text, "sound gaps"), 0.0);
}

#[test]
fn a_minimised_video_still_ends() {
    // With sound, and without.
    for (recipe, length) in [(&test_media::SEEKING[0], 4.0), (&test_media::AV1, 2.0)] {
        let file = recipe.file().unwrap();
        let options = [file.to_str().unwrap(), "--stats", "--exit-at-end"];
        // The command at 12 s only runs if the program did not close at the end of the file.
        let commands = ["--at", "0.5", MINIMISE, "--at", "12", "Mute"];
        let text = assert_clean(&run(&[&options[..], &commands].concat()));
        assert!(!value(&text, "volume").contains("muted"), "{}", recipe.name);
        assert!(position(&text) > length - 0.2, "{}: {text}", recipe.name);
        assert!(number(&text, "shown") < 40.0, "{}: {text}", recipe.name);
    }
}

#[test]
fn a_silent_video_and_a_seek_come_back_with_the_right_picture() {
    // Its only keyframe near the start is at the start.
    let silent = &test_media::LONG;
    let text = timed(silent, &[("0.5", MINIMISE), ("2.5", MINIMISE)], "3");
    assert!(position(&text) > 2.5, "{text}");
    assert!((position(&text) - picture(&text)).abs() < 0.25, "{text}");

    let video = &test_media::SEEKING[0];
    let seek = [("0.5", MINIMISE), ("1", "Go to=2.5"), ("2", MINIMISE)];
    let text = timed(video, &seek, "2.5");
    // Sound went on from there while nothing was to be seen.
    assert!(position(&text) > 3.6, "{text}");
    assert!((position(&text) - picture(&text)).abs() < 0.1, "{text}");
}
