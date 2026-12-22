// Copyright © 2026 StackBase Inc. All rights reserved.
//
// The window every prototype opens. Tests must not disturb whoever is using the computer, so
// it sits outside the desktop, never takes focus and stays off the taskbar unless the program
// is started with --visible.

use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Icon, Window};

/// The icon embedded by build.rs, at the exact size Windows will draw it.
fn icon(el: &ActiveEventLoop, size: f64) -> Icon {
    let scale = el.primary_monitor().map_or(1.0, |m| m.scale_factor());
    let pixels = (size * scale).round() as u32;
    Icon::from_resource(1, Some(PhysicalSize::new(pixels, pixels))).expect("embedded icon")
}

pub fn open(el: &ActiveEventLoop, title: &str) -> Window {
    let mut attributes = Window::default_attributes()
        .with_title(title)
        .with_window_icon(Some(icon(el, 16.0)))
        .with_taskbar_icon(Some(icon(el, 32.0)))
        .with_resizable(false)
        .with_inner_size(LogicalSize::new(1280.0, 720.0));
    if !std::env::args().any(|a| a == "--visible") {
        // Created hidden: winit would otherwise show it on the desktop before moving it.
        attributes = attributes
            .with_visible(false)
            .with_position(PhysicalPosition::new(-20_000, -20_000))
            .with_active(false)
            .with_skip_taskbar(true);
    }
    let window = el.create_window(attributes).expect("window");
    window.set_visible(true);
    window
}
