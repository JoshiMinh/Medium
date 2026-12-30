// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use std::ffi::CStr;
use std::fmt;

use crate::ff;

/// What we tried to do, and FFmpeg's reason why it failed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Error {
    pub action: &'static str,
    pub(crate) code: i32,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut text = [0; 128];
        // Always writes a terminated text, also for unknown codes.
        let text = unsafe {
            ff::av_strerror(self.code, text.as_mut_ptr(), text.len());
            CStr::from_ptr(text.as_ptr())
        };
        write!(f, "{}: {}", self.action, text.to_string_lossy())
    }
}

impl std::error::Error for Error {}

/// FFmpeg returns negative numbers for errors.
pub(crate) fn check(code: i32, action: &'static str) -> Result<i32, Error> {
    if code < 0 {
        Err(Error { action, code })
    } else {
        Ok(code)
    }
}

/// FFmpeg returns null when it runs out of memory.
pub(crate) fn allocated<T>(pointer: *mut T) -> Result<*mut T, Error> {
    if pointer.is_null() {
        check(ff::MEDIUM_NO_MEMORY, "reserve memory")?;
    }
    Ok(pointer)
}
