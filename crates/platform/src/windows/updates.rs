// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What updating needs from Windows: HTTPS, a checksum, and the setup.

use std::ffi::{OsStr, c_void};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

/// The uninstaller that Inno Setup puts beside what it installs.
const UNINSTALLER: &str = "unins000.exe";

pub fn is_installed() -> bool {
    let program = std::env::current_exe().ok();
    let folder = program.as_deref().and_then(Path::parent);
    folder.is_some_and(|folder| {
        folder.join(UNINSTALLER).is_file() && !folder.join(crate::PORTABLE_MARK).is_file()
    })
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Closes itself.
struct Internet(*mut c_void);

impl Internet {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        match handle.is_null() {
            true => Err(problem(windows::core::Error::from_thread())),
            false => Ok(Self(handle)),
        }
    }
}

impl Drop for Internet {
    #[allow(unsafe_code)] // A direct call to Windows.
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Windows has no words for the errors of its own HTTP library, so this gives the number.
fn problem(error: windows::core::Error) -> String {
    format!("the connection failed (error {})", error.code().0 & 0xFFFF)
}

/// Follows redirects, but never from https to http.
#[allow(unsafe_code)] // Direct calls to Windows.
pub fn fetch(address: &str, to: &mut dyn Write, most: u64) -> Result<(), String> {
    let rest = address
        .strip_prefix("https://")
        .ok_or("not an https address")?;
    let (host, path) = rest.split_once('/').ok_or("the address has no path")?;
    let (host, path) = (wide(host), wide(format!("/{path}")));
    unsafe {
        // GitHub refuses a request without a name. It says nothing about the computer.
        let session = Internet::new(WinHttpOpen(
            w!("Medium"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000).map_err(problem)?;
        let server = Internet::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), 443, 0))?;
        let request = Internet::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(problem)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(problem)?;
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(problem)?;
        // GitHub counts the requests of everyone who shares an address.
        if status == 403 || status == 429 {
            return Err("GitHub takes no more requests from this network for now".into());
        }
        if status != 200 {
            return Err(format!("GitHub answered with status {status}"));
        }
        let mut part = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let mut read = 0;
            let room = part.len() as u32;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), room, &mut read)
                .map_err(problem)?;
            if read == 0 {
                return Ok(());
            }
            total += u64::from(read);
            if total > most {
                return Err("the answer is too large".into());
            }
            let written = to.write_all(&part[..read as usize]);
            written.map_err(|error| error.to_string())?;
        }
    }
}

#[allow(unsafe_code)] // A direct call to Windows.
pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut digest = [0; 32];
    let done = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut digest) };
    done.is_ok().then_some(digest)
}

/// The switches of Inno Setup. It keeps the choices of the last install, such as the icon on the
/// desktop. `/RELAUNCH` is ours (packaging\windows\medium.iss).
pub fn run_setup(setup: &Path, reopen: bool) -> Result<(), String> {
    let mut command = Command::new(setup);
    command.args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/CLOSEAPPLICATIONS",
    ]);
    if reopen {
        command.arg("/RELAUNCH=1");
    }
    command.spawn().map(drop).map_err(|error| error.to_string())
}

#[allow(unsafe_code)] // A direct call to Windows.
pub fn open_address(address: &str) {
    // Nothing but a web page, whatever the caller was told.
    if !address.starts_with("https://") {
        return;
    }
    let address = wide(address);
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(address.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Exists as long as a copy of the program holds it open.
const RUNNING: PCWSTR = w!("Local\\StackBase.Medium.Running");

/// Our handle to it, as a number so that any thread may have it.
static OURS: Mutex<usize> = Mutex::new(0);

#[allow(unsafe_code)] // A direct call to Windows.
fn hold() -> usize {
    let handle = unsafe { CreateMutexW(None, false, RUNNING) };
    handle.map_or(0, |handle| handle.0 as usize)
}

pub fn mark_running() {
    let mut ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
    if *ours == 0 {
        *ours = hold();
    }
}

#[allow(unsafe_code)] // Direct calls to Windows.
pub fn others_are_running() -> bool {
    let mut ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
    let held = std::mem::take(&mut *ours);
    let close = |handle: HANDLE| {
        let _ = unsafe { CloseHandle(handle) };
    };
    // Without our own handle, it exists only if someone else holds it.
    if held != 0 {
        close(HANDLE(held as *mut c_void));
    }
    let other = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, RUNNING) };
    let others = other.map(close).is_ok();
    if held != 0 {
        *ours = hold();
    }
    others
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_the_usual_one() {
        let digest = sha256(b"abc").unwrap();
        assert_eq!(digest[..4], [0xba, 0x78, 0x16, 0xbf]);
        assert_eq!(digest[28..], [0xf2, 0x00, 0x15, 0xad]);
    }

    #[test]
    fn only_https_is_fetched() {
        let mut to = Vec::new();
        assert!(fetch("http://example.com/a", &mut to, 100).is_err());
        assert!(to.is_empty());
    }

    #[test]
    fn a_program_from_cargo_is_not_installed() {
        assert!(!is_installed());
    }
}
