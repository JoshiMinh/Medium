// Copyright © 2026 StackBase Inc. All rights reserved.

//! Everything that differs between operating systems. Each one implements `Platform`, and the
//! rest of the app only sees `Os`.

use medium_core::Look;
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::keyboard::ModifiersState;
use winit::window::{Theme, Window, WindowAttributes};

mod dialog;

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

pub use dialog::choose_file;

/// Where the window goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// On the desktop, like any app.
    Desktop,
    /// Where nobody sees it and without taking focus, so tests don't disturb anyone.
    Background,
}

pub trait Platform {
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

    /// How the user wants programs to look. Must be called on the window's thread.
    fn look(window: &Window) -> Look {
        Look {
            dark: window.theme() != Some(Theme::Light),
            ..Look::default()
        }
    }

    /// Lets the calling thread run before those of other programs, so pictures are on time while
    /// the computer is busy. Only for threads that work in short moments.
    fn hurry_thread() {}

    /// Whether the main shortcut key is held: Command on macOS, Ctrl elsewhere.
    fn primary_key(keys: ModifiersState) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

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
