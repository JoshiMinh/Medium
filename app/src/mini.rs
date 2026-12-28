// Copyright © 2026 StackBase Inc. All rights reserved.

//! The mini window: small, and over all other windows.

use medium_platform::Place;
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
