// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! macOS and Linux decode in software until Phase 3.

use super::Open;
use crate::ff;

/// The renderer's device. There is none to share yet.
#[derive(Clone)]
pub enum GpuDevice {}

/// The system loads FFmpeg before the program starts, so it can't be missing now.
pub fn check_libraries() -> Result<(), String> {
    Ok(())
}

/// A decoded picture on the GPU. None exist yet.
pub enum GpuTexture {}

impl GpuTexture {
    pub(crate) fn from_frame(_: &ff::AVFrame) -> Option<Self> {
        None
    }
}

pub(crate) fn hardware(_: Option<GpuDevice>) -> Vec<Open> {
    Vec::new()
}
