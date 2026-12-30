// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Changes to the files of the user. Nothing here overwrites a file or deletes one for good.

use std::io;
use std::path::Path;

/// Moves a file to the Recycle Bin. Where there is none, it fails and leaves the file.
pub fn recycle(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|error| error.to_string())
}

/// Brings back the file that was at `path` and was recycled at `since` or later, in seconds since
/// 1970.
#[cfg(not(target_os = "macos"))]
pub fn restore(path: &Path, since: i64) -> Result<(), String> {
    use std::fs;
    use trash::os_limited;

    // The same folder can be written in several ways.
    let real = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_| folder.into());
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err("it is not a file".into());
    };
    let folder = real(folder);
    let items = os_limited::list().map_err(|error| error.to_string())?;
    let item = items
        .into_iter()
        // A clock of the Recycle Bin may be a little behind.
        .filter(|item| item.name.eq_ignore_ascii_case(name) && item.time_deleted >= since - 2)
        .filter(|item| real(&item.original_parent) == folder)
        .max_by_key(|item| item.time_deleted);
    let item = item.ok_or("it is no longer in the Recycle Bin")?;
    os_limited::restore_all([item]).map_err(|error| error.to_string())
}

/// macOS gives programs no way to take a file out of its Trash.
#[cfg(target_os = "macos")]
pub fn restore(_: &Path, _: i64) -> Result<(), String> {
    Err("take it out of the Trash in the Finder".into())
}

/// Renames or moves a file, also to another drive. Fails if there is already something at `to`.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)] // A direct call to Windows: `std::fs::rename` overwrites.
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    use windows::Win32::Storage::FileSystem::{MOVEFILE_COPY_ALLOWED, MoveFileExW};
    use windows::core::PCWSTR;

    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        // Without this prefix, long paths fail.
        let path = std::path::absolute(path)?;
        let path = path.as_os_str();
        let mut wide: Vec<u16> = path.encode_wide().collect();
        if wide.len() >= 248 && !path.to_string_lossy().starts_with(r"\\") {
            wide.splice(0..0, r"\\?\".encode_utf16());
        }
        wide.push(0);
        Ok(wide)
    };
    let (from, to) = (wide(from)?, wide(to)?);
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_COPY_ALLOWED,
        )
    }
    .map_err(|_| io::Error::last_os_error())
}

/// Renames or moves a file, also to another drive. Fails if there is already something at `to`.
#[cfg(not(target_os = "windows"))]
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::fs::{self, File};

    // A link can't replace a file, unlike a rename.
    match fs::hard_link(from, to) {
        Ok(()) => return fs::remove_file(from),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(error),
        // Another drive, or one without links.
        Err(_) => {}
    }
    let mut source = File::open(from)?;
    let mut target = File::create_new(to)?;
    let copied = io::copy(&mut source, &mut target)
        .and_then(|_| target.set_permissions(source.metadata()?.permissions()))
        .and_then(|()| target.sync_all());
    if let Err(error) = copied {
        // Only what was just created.
        let _ = fs::remove_file(to);
        return Err(error);
    }
    fs::remove_file(from)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("medium-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_move_never_overwrites() {
        let folder = folder("move");
        let (a, b, c) = (folder.join("a"), folder.join("b"), folder.join("c"));
        fs::write(&a, "first").unwrap();
        fs::write(&b, "second").unwrap();
        let error = move_file(&a, &b).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&a).unwrap(), "first");
        assert_eq!(fs::read_to_string(&b).unwrap(), "second");
        move_file(&a, &c).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&c).unwrap(), "first");
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_recycled_file_comes_back() {
        let folder = folder("recycle");
        let file = folder.join("Bring me back.txt");
        fs::write(&file, "still here").unwrap();
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        recycle(&file).unwrap();
        assert!(!file.exists());
        restore(&file, now).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "still here");
        fs::remove_dir_all(folder).unwrap();
    }
}
