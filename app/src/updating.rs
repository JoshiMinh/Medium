// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Looks for a newer release, downloads it and installs it. Only an installed copy installs, and
//! only what has the checksum that GitHub names.

use std::fs;
use std::path::{Path, PathBuf};

use medium_core::i18n::tr;
use medium_core::settings::Id;
use medium_core::updates::{self, Setup, Status};
use medium_platform::{Os, Place, Platform};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

use crate::messages::warn;
use crate::{App, Event, Page};

/// The file that names the version whose setup ran last. If that one is downloaded again, it did
/// not install, and trying by itself would only repeat that at every start.
const TRIED: &str = "tried.txt";

/// The most that the description of a release may take.
const MOST_WORDS: u64 = 1 << 20;

/// A setup that is here and was checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub version: String,
    path: PathBuf,
    sha256: [u8; 32],
}

/// What the thread that looks tells the app.
pub enum Progress {
    Status(Status),
    Ready(Download, Status),
}

/// The app's side of updating.
pub struct Updates {
    pub status: Status,
    download: Option<Download>,
    /// The one look that a start makes by itself is done.
    looked: bool,
    /// The user or an idle start asked to install now, and to open again.
    wanted: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            status: match (Os::CAN_UPDATE, medium_platform::is_from_store()) {
                (false, _) => Status::Unsupported,
                (true, true) => Status::Store,
                (true, false) => Status::Unknown,
            },
            download: None,
            looked: false,
            wanted: false,
        }
    }
}

/// When a downloaded version installs by itself.
#[derive(Debug, PartialEq)]
enum When {
    /// At once, and the program opens again.
    Now,
    /// When the program is closed, and it stays closed.
    AtClose,
    /// Only when the user asks.
    Never,
}

fn when(automatic: bool, failed: bool, idle: bool) -> When {
    match (automatic && !failed, idle) {
        (false, _) => When::Never,
        (true, true) => When::Now,
        (true, false) => When::AtClose,
    }
}

impl App {
    /// Looks once, after the start, if the user wants that. The start must not wait for it.
    pub fn follow_updates(&mut self) {
        let is_due = !self.updates.looked
            && !self.hurried
            && self.ready.is_some()
            && !self.options.preview
            && self.settings.is_on(Id::AutoUpdate);
        if is_due {
            self.check_for_updates();
        }
    }

    pub fn check_for_updates(&mut self) {
        // Tests must not depend on the network, or change what is installed.
        if self.options.place == Place::Background || !Os::CAN_UPDATE {
            return;
        }
        // The Store does this, and its copy must not send people elsewhere for another.
        if self.updates.status == Status::Store {
            return;
        }
        self.updates.looked = true;
        if matches!(
            self.updates.status,
            Status::Checking | Status::Downloading(_)
        ) {
            return;
        }
        let Some(folder) = medium_platform::history_folder() else {
            return;
        };
        self.updates.status = Status::Checking;
        let events = self.events.clone();
        std::thread::spawn(move || look(&folder.join("updates"), &events));
    }

    pub fn update_progress(&mut self, events: &ActiveEventLoop, progress: Progress) {
        let (download, status) = match progress {
            Progress::Status(status) => (None, status),
            Progress::Ready(download, status) => (Some(download), status),
        };
        let failed = matches!(status, Status::Ready { failed: true, .. });
        let is_new = download.is_some();
        // A check that fails later doesn't take away what an earlier one brought.
        if download.is_some() || status == Status::UpToDate {
            self.updates.download = download;
        }
        self.updates.status = status;
        let automatic = self.settings.is_on(Id::AutoUpdate);
        if is_new && when(automatic, failed, self.is_idle()) == When::Now {
            // Another window would be closed with its file. It installs when the last one ends.
            if !Os::others_are_running() {
                self.updates.wanted = true;
                events.exit();
            }
        }
    }

    /// Nothing is open and nothing is going on, so closing now loses nothing.
    fn is_idle(&self) -> bool {
        self.current.is_none()
            && self.shown.page == Some(Page::Start)
            && !self.are_settings_open()
            && !self.panels.is_open()
            && !self.choosing
            && self.palette.is_none()
            && !self.is_saving()
    }

    /// Files are being written, moved or converted.
    fn is_saving(&self) -> bool {
        self.converter.is_busy() || self.panels.is_busy() || self.organising.is_busy()
    }

    /// The user asked to install now.
    pub fn install_update(&mut self, events: &ActiveEventLoop) {
        if self.updates.download.is_none() {
            return;
        }
        if self.is_saving() {
            return self.note(tr("Wait until the files are saved").into());
        }
        if Os::others_are_running() {
            return self.note(tr("Close the other windows first").into());
        }
        self.updates.wanted = true;
        events.exit();
    }

    pub fn open_download_page(&self) {
        if self.options.place == Place::Desktop {
            Os::open_address(updates::DOWNLOAD_PAGE);
        }
    }

    /// What to install now that the program ends, and whether to open it again.
    pub fn pending_update(&mut self) -> Option<(Download, bool)> {
        let download = self.updates.download.take()?;
        let reopen = self.updates.wanted;
        let failed = matches!(self.updates.status, Status::Ready { failed: true, .. });
        let automatic = self.settings.is_on(Id::AutoUpdate);
        let is_wanted = reopen || when(automatic, failed, false) == When::AtClose;
        is_wanted.then_some((download, reopen))
    }
}

/// Starts the setup. The last thing that the program does.
pub fn install((download, reopen): (Download, bool)) {
    if Os::others_are_running() {
        return;
    }
    // It waited on the disk since it was checked.
    if !has_checksum(&download.path, download.sha256) {
        warn(format_args!("update: the downloaded setup has changed"));
        return;
    }
    let tried = download.path.with_file_name(TRIED);
    if let Err(problem) = fs::write(&tried, &download.version) {
        // Without the note, a setup that fails would run at every start.
        warn(format_args!("update: {problem}"));
        return;
    }
    if let Err(problem) = Os::run_setup(&download.path, reopen) {
        warn(format_args!("update: {problem}"));
    }
}

/// The thread's side.
fn look(folder: &Path, events: &EventLoopProxy<Event>) {
    let send = |progress| {
        let _ = events.send_event(Event::Update(progress));
    };
    if let Err(problem) = find(folder, &send) {
        warn(format_args!("update: {problem}"));
        send(Progress::Status(Status::Failed(problem)));
    }
}

fn find(folder: &Path, send: &impl Fn(Progress)) -> Result<(), String> {
    let mut answer = Vec::new();
    Os::fetch(updates::LATEST, &mut answer, MOST_WORDS)?;
    let Some(release) = updates::newer(&answer, env!("CARGO_PKG_VERSION"))? else {
        clean(folder, &[]);
        send(Progress::Status(Status::UpToDate));
        return Ok(());
    };
    let version = release.version;
    let Some(setup) = release.setup.filter(|_| Os::is_installed()) else {
        send(Progress::Status(Status::Available(version)));
        return Ok(());
    };
    send(Progress::Status(Status::Downloading(version.clone())));
    let path = download(folder, &setup)?;
    clean(folder, &[&setup.name, TRIED]);
    let tried = fs::read_to_string(folder.join(TRIED));
    let failed = tried.is_ok_and(|tried| tried == version);
    let status = Status::Ready {
        version: version.clone(),
        failed,
    };
    let download = Download {
        version,
        path,
        sha256: setup.sha256,
    };
    send(Progress::Ready(download, status));
    Ok(())
}

fn has_checksum(path: &Path, sha256: [u8; 32]) -> bool {
    fs::read(path).is_ok_and(|data| Os::sha256(&data) == Some(sha256))
}

/// The setup in the folder, which is downloaded unless it is already there.
fn download(folder: &Path, setup: &Setup) -> Result<PathBuf, String> {
    let path = folder.join(&setup.name);
    if has_checksum(&path, setup.sha256) {
        return Ok(path);
    }
    let text = |error: std::io::Error| error.to_string();
    fs::create_dir_all(folder).map_err(text)?;
    // Another window may download the same at the same time.
    let part = folder.join(format!("{}.{}.part", setup.name, std::process::id()));
    let done = fs::File::create(&part).map_err(text).and_then(|mut file| {
        Os::fetch(&setup.address, &mut file, setup.size)?;
        drop(file);
        match has_checksum(&part, setup.sha256) {
            true => fs::rename(&part, &path).map_err(text),
            false => Err("the download is damaged".into()),
        }
    });
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done.map(|()| path)
}

/// Removes what earlier updates left.
fn clean(folder: &Path, keep: &[&str]) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if !keep.iter().any(|name| entry.file_name() == *name) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_installs_by_itself_only_when_that_loses_nothing() {
        assert_eq!(when(true, false, true), When::Now);
        assert_eq!(when(true, false, false), When::AtClose);
        for (automatic, failed) in [(false, false), (false, true), (true, true)] {
            assert_eq!(when(automatic, failed, true), When::Never);
        }
    }

    #[test]
    fn only_a_file_with_the_checksum_counts() {
        let name = format!("medium-update-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        let setup = folder.join("setup.exe");
        fs::write(&setup, "abc").unwrap();
        if let Some(digest) = Os::sha256(b"abc") {
            assert!(has_checksum(&setup, digest));
            fs::write(&setup, "abd").unwrap();
            assert!(!has_checksum(&setup, digest));
        }
        fs::write(folder.join(TRIED), "1.2.0").unwrap();
        clean(&folder, &[TRIED]);
        assert!(!setup.exists() && folder.join(TRIED).exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    /// Needs the network: `cargo test -p medium -- --ignored the_latest_release`.
    #[test]
    #[ignore]
    fn the_latest_release_downloads_and_checks() {
        let name = format!("medium-release-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let mut answer = Vec::new();
        Os::fetch(updates::LATEST, &mut answer, MOST_WORDS).unwrap();
        let release = updates::newer(&answer, "0.0.0").unwrap().unwrap();
        let setup = release
            .setup
            .expect("the release has a setup with a digest");
        let path = download(&folder, &setup).unwrap();
        assert!(has_checksum(&path, setup.sha256));
        fs::remove_dir_all(&folder).unwrap();
    }
}
