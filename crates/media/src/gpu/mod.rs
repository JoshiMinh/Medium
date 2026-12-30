// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What differs between operating systems: how FFmpeg is loaded, and which hardware decoders
//! there are, best first.

use crate::error::{Error, check};
use crate::ff;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(crate) use windows::hardware;
#[cfg(target_os = "windows")]
pub use windows::{GpuDevice, GpuTexture, check_libraries};

#[cfg(not(target_os = "windows"))]
mod other;
#[cfg(not(target_os = "windows"))]
pub(crate) use other::hardware;
#[cfg(not(target_os = "windows"))]
pub use other::{GpuDevice, GpuTexture, check_libraries};

/// A hardware decoder that FFmpeg can use.
pub(crate) struct Hardware {
    pub name: &'static str,
    pub kind: ff::AVHWDeviceType,
    pub format: ff::AVPixelFormat,
    pub device: Buffer,
}

/// Opens a hardware decoder. Done only when needed, because most files use just the first one.
pub(crate) type Open = Box<dyn FnOnce() -> Result<Hardware, Error> + Send>;

/// A counted reference to an FFmpeg object.
pub(crate) struct Buffer(pub *mut ff::AVBufferRef);

unsafe impl Send for Buffer {}

impl Buffer {
    /// Lets FFmpeg open the device itself.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn open(kind: ff::AVHWDeviceType) -> Result<Self, Error> {
        let mut device = std::ptr::null_mut();
        let (none, options) = (std::ptr::null(), std::ptr::null_mut());
        check(
            unsafe { ff::av_hwdevice_ctx_create(&mut device, kind, none, options, 0) },
            "open the hardware decoder",
        )?;
        Ok(Self(device))
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { ff::av_buffer_unref(&mut self.0) };
    }
}
