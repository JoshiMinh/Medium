// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Where there is no exclusive mode.

use crate::SoundFill;

pub struct ExclusiveSound;

impl ExclusiveSound {
    pub fn open(
        _rate: u32,
        _channels: usize,
        _fill: impl FnOnce(u32, usize) -> SoundFill + Send + 'static,
    ) -> Result<Self, String> {
        Err("exclusive mode is only for Windows".into())
    }

    pub fn set_running(&self, _running: bool) {}

    pub fn is_lost(&self) -> bool {
        true
    }
}
