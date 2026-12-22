// Copyright © 2026 StackBase Inc. All rights reserved.
//
// The window every prototype opens. Tests must not disturb whoever is using the computer, so
// it sits outside the desktop, never takes focus and stays off the taskbar unless the program
// is started with --visible.

use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::Window;

pub fn open(el: &ActiveEventLoop, title: &str) -> Window {
    let mut attributes = Window::default_attributes()
        .with_title(title)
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
