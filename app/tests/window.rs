// Copyright © 2026 StackBase Inc. All rights reserved.

//! Runs the real program. The window stays off the desktop, and the program reports an error if
//! it ever gets focus.

use std::path::PathBuf;
use std::process::{Command, Output};

const PROGRAM: &str = env!("CARGO_BIN_EXE_medium");

fn repository(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
}

fn run(arguments: &[&str]) -> Output {
    Command::new(PROGRAM)
        .args(["--background", "--exit-after", "1"])
        .args(arguments)
        .output()
        .expect("start the program")
}

fn assert_clean(output: &Output) -> String {
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}: {errors}", output.status);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn opens_and_closes_without_taking_focus() {
    assert_eq!(assert_clean(&run(&[])), "");
}

#[test]
fn names_the_format_of_a_file() {
    let logo = repository("assets/medium.png");
    let text = assert_clean(&run(&[logo.to_str().unwrap()]));
    assert_eq!(text.trim(), "medium.png: PNG (Picture)");
}

#[test]
fn a_missing_file_does_not_stop_the_app() {
    let text = assert_clean(&run(&["no such file.mkv"]));
    assert!(text.contains("can't open"), "{text}");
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
