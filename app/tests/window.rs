// Copyright © 2026 StackBase Inc. All rights reserved.

//! Runs the real program. The window stays off the desktop, and the program reports an error if
//! it ever gets focus.

use std::path::PathBuf;
use std::process::{Command, Output};

use test_media::Recipe;

const PROGRAM: &str = env!("CARGO_BIN_EXE_medium");

fn repository(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
}

fn run(arguments: &[&str]) -> Output {
    Command::new(PROGRAM)
        .arg("--background")
        .args(arguments)
        .output()
        .expect("start the program")
}

/// Plays a whole file and returns what the program printed.
fn play(recipe: &Recipe) -> String {
    let file = recipe.file().expect("make the test file");
    let limits = ["--stats", "--exit-at-end", "--exit-after", "30"];
    let output = run(&[&[file.to_str().unwrap()], &limits[..]].concat());
    println!("{}", String::from_utf8_lossy(&output.stderr));
    let text = assert_clean(&output);
    println!("{text}");
    text
}

/// A number from the lines that `--stats` prints.
fn number(text: &str, name: &str) -> u32 {
    let mut lines = text.lines();
    let value = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(": "));
    value.expect(name).parse().expect(name)
}

fn assert_clean(output: &Output) -> String {
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}: {errors}", output.status);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn opens_and_closes_without_taking_focus() {
    assert_eq!(assert_clean(&run(&["--exit-after", "1"])), "");
}

#[test]
fn names_the_format_of_a_file() {
    let logo = repository("assets/medium.png");
    let text = assert_clean(&run(&[logo.to_str().unwrap(), "--exit-after", "1"]));
    assert_eq!(text.trim(), "format: PNG (Picture)");
}

#[test]
fn a_missing_file_does_not_stop_the_app() {
    assert_clean(&run(&["no such file.mkv", "--exit-after", "1"]));
}

#[test]
fn plays_every_picture_of_a_video() {
    let text = play(&test_media::H264);
    // A busy computer may drop some. The benchmark, not this test, looks for none.
    let (shown, dropped) = (number(&text, "shown"), number(&text, "dropped"));
    assert_eq!(shown + dropped, 600);
    assert!(dropped < 30, "{dropped} pictures were dropped");
}

#[test]
fn plays_sound_without_video() {
    let text = play(&test_media::FLAC);
    assert_eq!(number(&text, "sound gaps"), 0);
    assert!(text.contains("position: 3.0"), "{text}");
}

/// On NVIDIA with FFmpeg 9.0 this loses the GPU while the file opens.
#[test]
fn plays_a_file_that_breaks_the_decoder() {
    if let Err(problem) = test_media::HEVC_NVIDIA.file() {
        return println!("skipped, no NVIDIA encoder: {problem}");
    }
    let text = play(&test_media::HEVC_NVIDIA);
    let (shown, dropped) = (number(&text, "shown"), number(&text, "dropped"));
    assert_eq!(shown + dropped, 120);
}

#[test]
fn a_wrong_option_is_an_error() {
    assert!(!run(&["--unknown"]).status.success());
}

/// Windows programs carry their icon. Elsewhere it belongs to the package.
#[test]
fn the_windows_program_contains_every_icon_size() {
    if !PROGRAM.ends_with(".exe") {
        return;
    }
    let program = std::fs::read(PROGRAM).unwrap();
    let icon = std::fs::read(repository("assets/medium.ico")).unwrap();
    let number = |at: usize, length: usize| {
        let bytes = &icon[at..at + length];
        bytes.iter().rev().fold(0, |sum, b| sum << 8 | *b as usize)
    };
    // An .ico file is a 6-byte header, then 16 bytes per picture: size at 8, position at 12.
    let count = number(4, 2);
    assert!(count > 0);
    for entry in (0..count).map(|i| 6 + i * 16) {
        let (size, at) = (number(entry + 8, 4), number(entry + 12, 4));
        let picture = &icon[at..at + size];
        // Comparing only where the first bytes match keeps this fast.
        let found = program
            .windows(size)
            .any(|part| part[..16] == picture[..16] && part == picture);
        assert!(found, "a picture of {size} bytes is missing");
    }
}
