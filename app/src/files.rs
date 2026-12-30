// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Reads and writes the small files of the user so that nothing is lost.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::time::Duration;

/// How often to try again if another program holds the file for a moment, and how long to wait.
const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_millis(20);

/// A missing file is an empty one. One larger than `most` bytes is not read, because something else
/// must be in it.
pub fn read(file: &Path, most: u64) -> Result<Vec<u8>, String> {
    match fs::metadata(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(about) if about.len() > most => return Err("the file is too large".into()),
        _ => {}
    }
    fs::read(file).map_err(|e| e.to_string())
}

/// Replaces what a file contains, in one step. A crash, a full disk or a lost power supply leaves
/// either the old or the new, never half of it.
pub fn replace(file: &Path, contents: &[u8]) -> Result<(), String> {
    // If it is only a link, what it leads to must change.
    let file = fs::canonicalize(file).unwrap_or_else(|_| file.into());
    let folder = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    // First beside it.
    let beside = file.with_extension(format!("{}.new", std::process::id()));
    let result = write(&beside, contents).and_then(|()| rename(&beside, &file));
    result.map_err(|error| {
        let _ = fs::remove_file(&beside);
        error.to_string()
    })
}

fn write(file: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = File::create(file)?;
    file.write_all(contents)?;
    // Otherwise the new name could reach the disk before what is in the file.
    file.sync_all()
}

/// Virus scanners open new files, and then they can't be renamed for a moment.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut result = fs::rename(from, to);
    for _ in 1..TRIES {
        match &result {
            Err(error) if error.kind() == ErrorKind::PermissionDenied => std::thread::sleep(WAIT),
            _ => break,
        }
        result = fs::rename(from, to);
    }
    result
}
