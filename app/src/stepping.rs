// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Frame by frame, and going on from where that led.

use crate::App;
use crate::opening::Opened;

impl App {
    /// Pauses a video and shows the picture after or before the one on the screen.
    pub fn step_frame(&mut self, forward: bool) {
        if !self.has_video() || self.dragging.is_some() {
            return;
        }
        self.abandon_key();
        self.stage.set_paused(true);
        if forward {
            self.stage.step_forward();
        } else if let Some(Opened::Media(player)) = &self.file {
            player.step_back(self.start());
        }
        self.controls.refresh();
    }

    /// Lets playback go on. After stepping, sound has to catch up with the picture first.
    pub fn resume_playing(&mut self) {
        if let (Some(time), Some(file)) = (self.stage.stepped(), &self.file) {
            file.seek(time);
        }
        self.stage.set_paused(false);
    }
}
