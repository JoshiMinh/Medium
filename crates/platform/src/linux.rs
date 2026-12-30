// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use medium_core::PRODUCT_NAME;
use winit::dpi::PhysicalPosition;
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::keyboard::ModifiersState;
use winit::platform::wayland::WindowAttributesExtWayland;
use winit::window::WindowAttributes;

use crate::{Place, Platform, folder};

pub struct Os;

impl Platform for Os {
    const PRIMARY_KEY: &'static str = "Ctrl";

    fn prepare<T: 'static>(_: &mut EventLoopBuilder<T>, _: Place) {}

    /// The desktop finds the icon through this name, in the installed desktop file. The same
    /// setting serves X11.
    fn window(_: &ActiveEventLoop, attributes: WindowAttributes, place: Place) -> WindowAttributes {
        let name = PRODUCT_NAME.to_lowercase();
        let attributes = attributes.with_name(name.clone(), name);
        match place {
            Place::Desktop => attributes,
            // Wayland ignores the position. Run tests there in a virtual display.
            Place::Background => attributes
                .with_position(PhysicalPosition::new(-20_000, -20_000))
                .with_active(false),
        }
    }

    fn settings_folder() -> Option<PathBuf> {
        let usual = || Some(folder("HOME")?.join(".config"));
        let folder = folder("XDG_CONFIG_HOME").or_else(usual)?;
        Some(folder.join(PRODUCT_NAME.to_lowercase()))
    }

    fn primary_key(keys: ModifiersState) -> bool {
        keys.control_key()
    }
}
