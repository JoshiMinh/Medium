// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Everything that differs between operating systems. Each one implements `Platform`, and the
//! rest of the app only sees `Os`.

use std::path::{Path, PathBuf};

use medium_core::Look;
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::keyboard::ModifiersState;
use winit::window::{Theme, Window, WindowAttributes};

mod clipboard;
mod dialog;
mod files;
mod interrupt;
#[cfg(not(target_os = "windows"))]
mod no_exclusive;
#[cfg(not(target_os = "windows"))]
mod no_media;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::Os;
#[cfg(target_os = "macos")]
pub use macos::Os;
#[cfg(target_os = "windows")]
pub use windows::Os;

pub use clipboard::Clip;
pub use dialog::{choose_file, choose_files, choose_folder};
pub use files::{move_file, recycle, restore};
pub use interrupt::{ignore_interrupt, interrupted, watch_interrupt};
#[cfg(not(target_os = "windows"))]
pub use no_exclusive::ExclusiveSound;
#[cfg(not(target_os = "windows"))]
pub use no_media::MediaControls;
#[cfg(target_os = "windows")]
pub use windows::media::MediaControls;
#[cfg(target_os = "windows")]
pub use windows::sound::ExclusiveSound;

/// A media key, or a button of the system for playback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaButton {
    Play,
    Pause,
    PlayOrPause,
    Previous,
    Next,
}

/// What the system shows about the program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    /// The open video or music, if it is one.
    pub media: Option<Media>,
    /// There is a file from which to go to the previous or next one.
    pub can_step: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    pub title: String,
    pub is_video: bool,
    pub playing: bool,
    /// From 0 to 1, if the length is known.
    pub progress: Option<f64>,
}

/// Makes the next samples for a sound device, the channels taking turns. The first is heard after
/// the given time.
pub type SoundFill = Box<dyn FnMut(&mut [f32], std::time::Duration) + Send>;

/// A file of this name beside the program makes it portable.
pub const PORTABLE_MARK: &str = "portable.txt";

/// A file of this name beside the program marks the package of the Microsoft Store, which the Store
/// keeps up to date (packaging\windows\store.ps1).
const STORE_MARK: &str = "store.txt";

/// Whether this copy came from the Microsoft Store.
pub fn is_from_store() -> bool {
    let program = std::env::current_exe().ok();
    let folder = program.as_deref().and_then(Path::parent);
    folder.is_some_and(|folder| folder.join(STORE_MARK).is_file())
}

/// Where a portable program keeps what it remembers, beside itself.
const PORTABLE_DATA: &str = "data";

/// The folder for the settings: that of a portable program, or that of this user.
pub fn settings_folder() -> Option<PathBuf> {
    portable_folder().or_else(Os::settings_folder)
}

/// The same for what was opened before.
pub fn history_folder() -> Option<PathBuf> {
    portable_folder().or_else(Os::history_folder)
}

fn portable_folder() -> Option<PathBuf> {
    portable_beside(&std::env::current_exe().ok()?)
}

/// A portable program that can't write there does not write to the folders of the user instead.
fn portable_beside(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let is_portable = folder.join(PORTABLE_MARK).is_file();
    is_portable.then(|| folder.join(PORTABLE_DATA))
}

/// Where the window goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// On the desktop, like any app.
    Desktop,
    /// Where nobody sees it and without taking focus, so tests don't disturb anyone.
    Background,
}

/// The measures of a title bar that the interface draws, in units that don't depend on the scale of
/// the display. At its right are three buttons: minimise, maximise and close.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleBar {
    pub height: f64,
    pub button_width: f64,
    /// The width of a search field in the middle, 4 from the top and bottom, and the least width
    /// of a window that has it. A field 0 wide is none.
    pub search: (f64, f64),
    /// The width of the button at the left that goes back to the start page, 4 from the left, top
    /// and bottom. 0 without one.
    pub back: f64,
}

pub trait Platform {
    /// Whether the interface draws the title bar. Otherwise the window has that of the system.
    const DRAWS_TITLE_BAR: bool = false;

    /// The name of the main shortcut key.
    const PRIMARY_KEY: &'static str;

    /// Settings that must be made before the first window opens.
    fn prepare<T: 'static>(events: &mut EventLoopBuilder<T>, place: Place);

    /// Adds the app icon and what `place` needs. The window must be created hidden.
    fn window(
        events: &ActiveEventLoop,
        attributes: WindowAttributes,
        place: Place,
    ) -> WindowAttributes;

    /// Makes the window visible, in the way `place` needs.
    fn show(window: &Window, _: Place) {
        window.set_visible(true);
    }

    /// Makes the title bar of the interface work like that of the system. Must be called on the
    /// window's thread, right after the window was created. Calling it again tells it where the
    /// things in the bar are now.
    fn add_title_bar(_: &Window, _: TitleBar) {}

    /// How the user wants programs to look. Must be called on the window's thread.
    fn look(window: &Window) -> Look {
        Look {
            dark: window.theme() != Some(Theme::Light),
            ..Look::default()
        }
    }

    /// Puts a text on the clipboard. Returns whether that worked.
    fn copy_text(_: &Window, text: &str) -> bool {
        hand_over(None, text.as_bytes())
    }

    /// Puts a picture or a file on the clipboard. Returns whether that worked.
    fn copy(_: &Window, clip: &Clip) -> bool {
        match clip {
            Clip::Picture { png, .. } => hand_over(Some("image/png"), png),
            Clip::File(path) => {
                hand_over(Some("text/uri-list"), clipboard::uri_list(path).as_bytes())
            }
        }
    }

    /// The language of the user, such as "vi-VN", if the system says.
    fn language() -> Option<String> {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
    }

    /// The folder for the settings of this user. It may not exist yet.
    fn settings_folder() -> Option<PathBuf>;

    /// The folder for what was opened before. Unlike the settings, it stays on this computer.
    fn history_folder() -> Option<PathBuf> {
        Self::settings_folder()
    }

    /// Lets the calling thread run before those of other programs, so pictures are on time while
    /// the computer is busy. Only for threads that work in short moments.
    fn hurry_thread() {}

    /// Gives the program a larger share of the processors while it starts, and returns whether
    /// `end_start` must take it back. Does nothing if someone chose a priority for the program.
    fn hurry_start() -> bool {
        false
    }

    /// Goes back to the usual priority.
    fn end_start() {}

    /// Whether this system can ask for, download and install newer versions.
    const CAN_UPDATE: bool = false;

    /// Whether this copy was installed, so that a newer setup replaces it.
    fn is_installed() -> bool {
        false
    }

    /// Writes what an https address answers. Fails if that is larger than `most` bytes.
    fn fetch(_address: &str, _to: &mut dyn std::io::Write, _most: u64) -> Result<(), String> {
        Err("updates work only on Windows".into())
    }

    fn sha256(_data: &[u8]) -> Option<[u8; 32]> {
        None
    }

    /// Starts a downloaded setup, which installs without asking. With `reopen`, it starts the
    /// program again when it is done. The caller must end soon after.
    fn run_setup(_setup: &Path, _reopen: bool) -> Result<(), String> {
        Err("updates work only on Windows".into())
    }

    /// Opens a web address in the browser.
    fn open_address(_address: &str) {}

    /// Tells other copies of the program that this one runs, until it ends.
    fn mark_running() {}

    /// Whether another one said so. A setup would close it.
    fn others_are_running() -> bool {
        false
    }

    /// Lets text reach the terminal that the program was started from. Only Windows needs it.
    fn use_console() {}

    /// Whether the main shortcut key is held: Command on macOS, Ctrl elsewhere.
    fn primary_key(keys: ModifiersState) -> bool;
}

/// Gives data of this kind, or else text, to the clipboard of Wayland or X11, if one of their
/// programs is installed.
fn hand_over(kind: Option<&str>, data: &[u8]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut wayland = Command::new("wl-copy");
    wayland.arg(format!("--type={}", kind.unwrap_or("text/plain")));
    let mut x11 = Command::new("xclip");
    x11.args(["-selection", "clipboard"]);
    if let Some(kind) = kind {
        x11.args(["-t", kind]);
    }
    [wayland, x11].into_iter().any(|mut program| {
        let Ok(mut child) = program.stdin(Stdio::piped()).spawn() else {
            return false;
        };
        let input = child.stdin.take();
        let written = input.is_some_and(|mut input| input.write_all(data).is_ok());
        // It may stay to hand the data on, so nobody waits for it here.
        std::thread::spawn(move || child.wait());
        written
    })
}

/// A folder from the environment, if it is a usable one.
fn folder(variable: &str) -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(variable)?);
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_history_have_folders_of_their_own() {
        for folder in [Os::settings_folder(), Os::history_folder()] {
            let folder = folder.unwrap();
            let name = folder.file_name().unwrap().to_string_lossy();
            assert!(folder.is_absolute() && name.eq_ignore_ascii_case(medium_core::PRODUCT_NAME));
        }
    }

    #[test]
    fn a_mark_beside_the_program_keeps_everything_there() {
        let name = format!("medium-portable-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("medium");
        assert_eq!(portable_beside(&program), None);
        std::fs::write(folder.join(PORTABLE_MARK), "").unwrap();
        assert_eq!(portable_beside(&program), Some(folder.join("data")));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn only_a_start_at_the_usual_priority_is_hurried() {
        // A build server may run its tests at another priority. This sets the usual one.
        Os::end_start();
        assert!(Os::hurry_start());
        assert!(!Os::hurry_start());
        Os::end_start();
        assert!(Os::hurry_start());
        Os::end_start();
    }

    #[test]
    fn exactly_one_key_is_primary() {
        let primary = [
            ModifiersState::CONTROL,
            ModifiersState::SUPER,
            ModifiersState::ALT,
            ModifiersState::SHIFT,
        ]
        .into_iter()
        .filter(|key| Os::primary_key(*key));
        assert_eq!(primary.count(), 1);
        assert!(!Os::primary_key(ModifiersState::empty()));
    }
}
