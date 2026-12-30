// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! A local record of what went wrong badly: panics, and a GPU that stopped. It is a text file
//! beside the settings, and nothing of it is sent anywhere. Also keeps a panic of one job from
//! taking more down than that job.

use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

/// A larger record starts again.
const MOST_BYTES: u64 = 256 * 1024;

struct Record {
    file: PathBuf,
    /// Messages can hold the names of files, which a private window records nowhere.
    private: bool,
}

static RECORD: OnceLock<Record> = OnceLock::new();

/// From here on, panics of every thread are written to `file` too.
pub fn record_in(file: PathBuf, private: bool) {
    if RECORD.set(Record { file, private }).is_err() {
        return;
    }
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let message = info.payload_as_str().unwrap_or("panic");
        record(format_args!("panic in thread {name} at {place}"), message);
        usual(info);
    }));
}

/// Writes down what happened, if a record is kept.
pub fn record(what: impl Display, detail: &str) {
    let Some(record) = RECORD.get() else {
        return;
    };
    let detail = if record.private { "" } else { detail };
    let seconds = UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs());
    // Nothing can be done if this fails too.
    let _ = append(&record.file, &entry(seconds, &what.to_string(), detail));
}

fn entry(seconds: u64, what: &str, detail: &str) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let mut entry = format!("Medium {version}, at {seconds} (Unix time): {what}\n");
    for line in detail.lines() {
        entry += &format!("    {line}\n");
    }
    entry
}

fn append(file: &Path, entry: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(file).is_ok_and(|about| about.len() > MOST_BYTES) {
        fs::remove_file(file)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(file)?;
    file.write_all(entry.as_bytes())
}

/// Does `work`, and turns a panic in it into an error. Some decoders and libraries panic on some
/// damaged files.
pub fn contained<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err("something went wrong with this file".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_added_and_a_large_record_starts_again() {
        let folder = std::env::temp_dir().join(format!("medium-crashes-{}", std::process::id()));
        let file = folder.join("crash.log");
        append(&file, &entry(1, "panic in thread a", "one\ntwo")).unwrap();
        append(&file, &entry(2, "again", "")).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("panic in thread a\n    one\n    two\n"));
        assert!(text.ends_with("again\n"));
        append(&file, &"x".repeat(MOST_BYTES as usize)).unwrap();
        append(&file, "new\n").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "new\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_panic_becomes_an_error() {
        let done: Result<(), String> = contained(|| panic!("on purpose"));
        assert!(done.is_err());
        assert_eq!(contained(|| Ok(1)), Ok(1));
    }
}
