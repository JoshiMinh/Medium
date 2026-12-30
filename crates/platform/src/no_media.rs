// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Where media keys and the taskbar are not wired up yet.

use winit::window::Window;

use crate::{MediaButton, NowPlaying};

pub struct MediaControls;

impl MediaControls {
    pub fn new(_: &Window, _: impl Fn(MediaButton) + Send + 'static) -> Option<Self> {
        None
    }

    pub fn show(&mut self, _: &NowPlaying) {}
}
