// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use medium_core::PRODUCT_NAME;
use winit::dpi::PhysicalPosition;
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::keyboard::ModifiersState;
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
use winit::window::WindowAttributes;

use crate::{Place, Platform, folder};

pub struct Os;

impl Platform for Os {
    const PRIMARY_KEY: &'static str = "Cmd";

    fn prepare<T: 'static>(events: &mut EventLoopBuilder<T>, place: Place) {
        if place == Place::Background {
            // No Dock icon, and leave the active app active.
            events
                .with_activation_policy(ActivationPolicy::Prohibited)
                .with_activate_ignoring_other_apps(false);
        }
    }

    /// The icon comes from the app bundle.
    fn window(_: &ActiveEventLoop, attributes: WindowAttributes, place: Place) -> WindowAttributes {
        match place {
            Place::Desktop => attributes,
            Place::Background => attributes
                .with_position(PhysicalPosition::new(-20_000, -20_000))
                .with_active(false),
        }
    }

    fn settings_folder() -> Option<PathBuf> {
        let library = folder("HOME")?.join("Library/Application Support");
        Some(library.join(PRODUCT_NAME))
    }

    fn primary_key(keys: ModifiersState) -> bool {
        keys.super_key()
    }
}
