// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The mini window: small, and over all other windows.

use medium_core::i18n::tr;
use medium_platform::Place;
use medium_ui::Page;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::window::WindowLevel;

use crate::App;

/// The size of the mini window.
const SIZE: LogicalSize<f64> = LogicalSize::new(420.0, 280.0);

/// What the window was before it became small.
pub struct Before {
    size: PhysicalSize<u32>,
    at: Option<PhysicalPosition<i32>>,
    maximised: bool,
}

impl App {
    pub fn toggle_mini(&mut self) {
        if self.mini {
            return self.leave_mini();
        }
        if !self.may_be_mini() {
            return self.note(tr("The mini window is for videos").into());
        }
        if self.full_screen {
            self.fill_screen(false);
        }
        let maximised = self.maximised;
        if maximised {
            self.maximise();
        }
        self.mini = true;
        // A window in the background stays as it is.
        if self.options.place == Place::Desktop
            && let Some(window) = &self.window
        {
            self.before_mini = Some(Before {
                size: window.inner_size(),
                at: window.outer_position().ok(),
                maximised,
            });
            window.set_window_level(WindowLevel::AlwaysOnTop);
            let _ = window.request_inner_size(SIZE);
        }
    }

    /// Whether what is visible is a video, or a file on its way that may be one.
    fn may_be_mini(&self) -> bool {
        let is_video = matches!(self.shown.page, None | Some(Page::Opening | Page::Video));
        is_video && !self.are_settings_open()
    }

    /// Anything but a video brings the usual window back.
    pub fn follow_mini(&mut self) {
        if self.mini && !self.may_be_mini() {
            self.leave_mini();
        }
    }

    /// Does nothing if the window isn't small.
    pub fn leave_mini(&mut self) {
        if !std::mem::take(&mut self.mini) {
            return;
        }
        let Some(before) = self.before_mini.take() else {
            return;
        };
        if let Some(window) = &self.window {
            window.set_window_level(WindowLevel::Normal);
            let _ = window.request_inner_size(before.size);
            if let Some(at) = before.at {
                window.set_outer_position(at);
            }
        }
        if before.maximised {
            self.maximise();
        }
    }
}
