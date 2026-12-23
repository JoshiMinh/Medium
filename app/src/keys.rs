// Copyright © 2026 StackBase Inc. All rights reserved.

//! Translates keys from the window system to those of the command registry.

use medium_core::commands::Key;
use winit::keyboard::{Key as Pressed, NamedKey};

pub fn translate(key: &Pressed) -> Option<Key> {
    match key {
        Pressed::Named(NamedKey::Space) => Some(Key::Space),
        Pressed::Named(NamedKey::ArrowLeft) => Some(Key::Left),
        Pressed::Named(NamedKey::ArrowRight) => Some(Key::Right),
        Pressed::Named(NamedKey::ArrowUp) => Some(Key::Up),
        Pressed::Named(NamedKey::ArrowDown) => Some(Key::Down),
        Pressed::Named(NamedKey::Home) => Some(Key::Home),
        Pressed::Named(NamedKey::PageUp) => Some(Key::PageUp),
        Pressed::Named(NamedKey::PageDown) => Some(Key::PageDown),
        Pressed::Named(NamedKey::Escape) => Some(Key::Escape),
        Pressed::Named(NamedKey::F11) => Some(Key::Function(11)),
        Pressed::Character(text) => {
            let mut letters = text.chars().flat_map(char::to_lowercase);
            match (letters.next(), letters.next()) {
                (Some(letter), None) => Some(Key::Letter(letter)),
                _ => None,
            }
        }
        _ => None,
    }
}
