// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Ctrl+C in a terminal. The first press asks the work to stop, so that it can tidy up. A second
//! one ends the program at once.

use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether someone asked to stop since `watch_interrupt`.
pub fn interrupted() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// From now on, Ctrl+C only makes `interrupted` true, the first time.
#[cfg(unix)]
#[allow(unsafe_code)] // Direct calls to the system.
pub fn watch_interrupt() {
    extern "C" fn ask(signal: libc::c_int) {
        ASKED.store(true, Ordering::Relaxed);
        // SAFETY: allowed inside a signal handler.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
    }
    // SAFETY: the handler only writes a flag and calls `signal`.
    unsafe {
        libc::signal(
            libc::SIGINT,
            ask as extern "C" fn(libc::c_int) as libc::sighandler_t,
        )
    };
}

/// For a program that only waits for another one, which hears Ctrl+C itself.
#[cfg(unix)]
#[allow(unsafe_code)] // A direct call to the system.
pub fn ignore_interrupt() {
    // SAFETY: ignoring a signal runs no code of ours.
    unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
}

#[cfg(windows)]
#[allow(unsafe_code)] // Direct calls to Windows.
mod console {
    use std::sync::atomic::Ordering;

    use windows::Win32::System::Console::SetConsoleCtrlHandler;
    use windows::core::BOOL;

    /// Returning true says that it was dealt with. Otherwise Windows ends the program.
    unsafe extern "system" fn ask(_: u32) -> BOOL {
        BOOL::from(!super::ASKED.swap(true, Ordering::Relaxed))
    }

    unsafe extern "system" fn ignore(_: u32) -> BOOL {
        BOOL::from(true)
    }

    pub fn watch_interrupt() {
        // Fails without a console, and then there is no Ctrl+C either.
        let _ = unsafe { SetConsoleCtrlHandler(Some(ask), true) };
    }

    pub fn ignore_interrupt() {
        let _ = unsafe { SetConsoleCtrlHandler(Some(ignore), true) };
    }
}

#[cfg(windows)]
pub use console::{ignore_interrupt, watch_interrupt};
