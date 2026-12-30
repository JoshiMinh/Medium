// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Files that exist only to be pasted. Each copy gets a folder of its own, so that the file can
//! have a name that reads well. A later start removes them, but not so soon that a file which is
//! still on the clipboard disappears.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use medium_core::i18n::tr;

/// How long a copy stays at least.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// Where the copies are: with the history, so a portable program keeps them beside itself.
fn root() -> Result<PathBuf, String> {
    let folder = medium_platform::history_folder();
    let folder = folder.ok_or_else(|| tr("The file could not be saved").to_string())?;
    Ok(folder.join("copied"))
}

/// A new, empty folder for one copy.
pub fn new_folder() -> Result<PathBuf, String> {
    new_folder_in(&root()?)
}

fn new_folder_in(root: &Path) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let folder = root.join(format!(
        "{}-{}-{}",
        now.unwrap_or_default().as_millis(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(folder)
}

/// The name in `folder` of a part cut from `input`.
pub fn name(folder: &Path, input: &Path, extension: &str) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    folder.join(format!("{stem} (cut).{extension}"))
}

/// Removes old copies, on a thread of its own.
pub fn clean_up() {
    std::thread::spawn(|| {
        if let Ok(root) = root() {
            remove_old(&root, SystemTime::now());
        }
    });
}

/// Removes the folders that were made long enough before `now`.
fn remove_old(root: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let made = entry.metadata().ok().filter(fs::Metadata::is_dir);
        let age = made
            .and_then(|folder| folder.modified().ok())
            .and_then(|made| now.duration_since(made).ok());
        if age.is_some_and(|age| age > KEPT) {
            // What another program holds open is tried again at a later start.
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_copies_are_removed() {
        let root = std::env::temp_dir().join(format!("medium-copies-{}", std::process::id()));
        let folder = new_folder_in(&root).unwrap();
        let file = name(&folder, Path::new("x/a.mp4"), "mkv");
        assert_eq!(file, folder.join("a (cut).mkv"));
        fs::write(&file, b"").unwrap();
        remove_old(&root, SystemTime::now());
        assert!(file.exists());
        remove_old(&root, SystemTime::now() + 2 * KEPT);
        assert!(!folder.exists() && root.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
