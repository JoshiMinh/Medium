// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The tools of the command line, run as a terminal runs them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// An empty folder with two pictures, `a.png` and `b.png`.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("medium-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let still = test_media::STILLS[0].file().expect("make the test file");
    for file in ["a.png", "b.png"] {
        fs::copy(&still, folder.join(file)).unwrap();
    }
    folder
}

fn run(folder: &Path, arguments: &[&str]) -> (bool, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_medium"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    (status.success(), text(stdout), text(stderr))
}

#[test]
fn help_and_version_are_told() {
    let here = std::env::temp_dir();
    let (ok, out, _) = run(&here, &["--help"]);
    assert!(ok && out.contains("extract-audio"), "{out}");
    let (ok, out, _) = run(&here, &["help", "crop"]);
    assert!(ok && out.contains("--ratio"), "{out}");
    let (ok, out, _) = run(&here, &["--version"]);
    assert!(ok && out.contains(env!("CARGO_PKG_VERSION")), "{out}");
    let (ok, _, problems) = run(&here, &["help", "nothing"]);
    assert!(!ok && problems.contains("no tool nothing"), "{problems}");
}

#[test]
fn a_wrong_option_is_named() {
    let folder = folder("tools-wrong");
    let (ok, _, problems) = run(&folder, &["resize", "a.png", "--widht", "3", "-o", "c.png"]);
    assert!(!ok && problems.contains("no option --widht"), "{problems}");
}

#[test]
fn many_files_change_at_once_and_one_failure_does_not_stop_the_rest() {
    let folder = folder("tools-many");
    let convert = ["convert", "*.png", "--to-format", "jpg", "--out-dir", "out"];
    let (ok, out, problems) = run(&folder, &convert);
    assert!(ok && out.contains("2 saved"), "{out}{problems}");
    // One result is missing now, the other is in the way.
    fs::remove_file(folder.join("out/b.jpg")).unwrap();
    let (ok, _, problems) = run(&folder, &convert);
    assert!(!ok && problems.contains("1 of 2 saved"), "{problems}");
    assert!(folder.join("out/b.jpg").is_file());
}

#[test]
fn info_tells_about_a_picture_and_a_video() {
    let folder = folder("tools-info");
    let (ok, out, problems) = run(&folder, &["info", "a.png", "--json"]);
    assert!(ok && out.contains(r#""kind":"picture""#), "{out}{problems}");
    let video = test_media::SEEKING[0].file().expect("make the test file");
    let (ok, out, problems) = run(&folder, &["info", video.to_str().unwrap()]);
    assert!(
        ok && out.contains("Resolution") && !out.contains("Dropped"),
        "{out}{problems}"
    );
}
