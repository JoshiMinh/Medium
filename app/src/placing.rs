// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Opens the window at the size and place where it was left.

use medium_core::settings::{Id, Settings, Value};
use medium_platform::Place;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowAttributes;

use crate::App;

/// So much of the top of the window must be on a display, or its title bar can't be reached.
const REACHABLE: i32 = 100;

/// Whether a window at `at` with this width can be taken by its top with the pointer. A display is
/// given by its corner and size.
fn is_reachable(at: (i32, i32), width: i32, display: (i32, i32, i32, i32)) -> bool {
    let (x, y, across, down) = display;
    let shown = (at.0 + width).min(x + across) - at.0.max(x);
    shown >= REACHABLE && at.1 >= y - 8 && at.1 <= y + down - REACHABLE
}

/// The size, place and state of the window, as far as they are remembered.
pub fn restore(
    settings: &Settings,
    events: &ActiveEventLoop,
    attributes: WindowAttributes,
) -> WindowAttributes {
    let size = (
        settings.number(Id::WindowWidth),
        settings.number(Id::WindowHeight),
    );
    if size.0 < 1.0 || size.1 < 1.0 {
        return attributes;
    }
    let mut attributes = attributes
        .with_inner_size(LogicalSize::new(size.0, size.1))
        .with_maximized(settings.is_on(Id::WindowMaximised));
    let at = (
        settings.number(Id::WindowLeft) as i32,
        settings.number(Id::WindowTop) as i32,
    );
    // A display may be gone since then. The system chooses the place in that case.
    let is_reachable = events.available_monitors().any(|display| {
        let (corner, area) = (display.position(), display.size());
        let width = (size.0 * display.scale_factor()) as i32;
        let display = (corner.x, corner.y, area.width as i32, area.height as i32);
        is_reachable(at, width, display)
    });
    if is_reachable {
        attributes = attributes.with_position(PhysicalPosition::new(at.0, at.1));
    }
    attributes
}

impl App {
    /// Takes down where the window is now. A full screen or minimised window says nothing about
    /// where it should be next time.
    pub fn note_window(&mut self) {
        let Some(window) = &self.window else { return };
        if self.options.place != Place::Desktop
            || self.options.preview
            || self.full_screen
            // Small only for now.
            || self.mini
            || window.is_minimized() == Some(true)
            || self.private
        {
            return;
        }
        let maximised = window.is_maximized();
        let mut values = vec![(Id::WindowMaximised, Value::Switch(maximised))];
        // A maximised window keeps the size and place that it returns to.
        if !maximised {
            let size = window.inner_size().to_logical::<f64>(window.scale_factor());
            values.push((Id::WindowWidth, Value::Number(size.width)));
            values.push((Id::WindowHeight, Value::Number(size.height)));
            if let Ok(at) = window.outer_position() {
                values.push((Id::WindowLeft, Value::Number(at.x.into())));
                values.push((Id::WindowTop, Value::Number(at.y.into())));
            }
        }
        for (id, value) in values {
            let before = self.settings.get(id);
            if self.settings.set(id, value) && self.settings.get(id) != before {
                self.memory.note(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_beside_every_display_is_not_put_there() {
        let display = (0, 0, 1920, 1080);
        assert!(is_reachable((100, 100), 800, display));
        assert!(is_reachable((-700, 0), 800, display));
        assert!(!is_reachable((-760, 0), 800, display));
        assert!(!is_reachable((2000, 0), 800, display));
        assert!(!is_reachable((0, -200), 800, display));
        assert!(!is_reachable((0, 1070), 800, display));
    }
}
