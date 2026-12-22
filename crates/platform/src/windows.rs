// Copyright © 2026 StackBase Inc. All rights reserved.

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::keyboard::ModifiersState;
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Icon, WindowAttributes};

use crate::{Place, Platform};

pub struct Os;

/// The icon the app's build script puts in the program, at the exact size Windows draws it.
fn icon(events: &ActiveEventLoop, size: f64) -> Option<Icon> {
    let scale = events.primary_monitor().map_or(1.0, |m| m.scale_factor());
    let pixels = (size * scale).round() as u32;
    Icon::from_resource(1, Some(PhysicalSize::new(pixels, pixels))).ok()
}

impl Platform for Os {
    fn prepare<T: 'static>(_: &mut EventLoopBuilder<T>, _: Place) {}

    fn window(
        events: &ActiveEventLoop,
        attributes: WindowAttributes,
        place: Place,
    ) -> WindowAttributes {
        let attributes = attributes
            .with_window_icon(icon(events, 16.0))
            .with_taskbar_icon(icon(events, 32.0));
        match place {
            Place::Desktop => attributes,
            Place::Background => attributes
                .with_position(PhysicalPosition::new(-20_000, -20_000))
                .with_active(false)
                .with_skip_taskbar(true),
        }
    }

    fn primary_key(keys: ModifiersState) -> bool {
        keys.control_key()
    }
}
