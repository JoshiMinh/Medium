// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Translates keys from the window system to those of the command registry.

use medium_core::commands::Key;
use medium_ui::Typed;
use winit::event::KeyEvent;
use winit::keyboard::{Key as Pressed, KeyCode, NamedKey, PhysicalKey};

/// What a key does where one can write. Nothing for those that have another use there.
pub fn typed(event: &KeyEvent) -> Option<Typed> {
    match &event.logical_key {
        Pressed::Named(NamedKey::Backspace) => Some(Typed::Backspace),
        Pressed::Named(NamedKey::Delete) => Some(Typed::Delete),
        Pressed::Named(NamedKey::ArrowLeft) => Some(Typed::Left),
        Pressed::Named(NamedKey::ArrowRight) => Some(Typed::Right),
        Pressed::Named(NamedKey::ArrowUp) => Some(Typed::Up),
        Pressed::Named(NamedKey::ArrowDown) => Some(Typed::Down),
        Pressed::Named(NamedKey::Home) => Some(Typed::Home),
        Pressed::Named(NamedKey::End) => Some(Typed::End),
        Pressed::Named(NamedKey::PageUp) => Some(Typed::PageUp),
        Pressed::Named(NamedKey::PageDown) => Some(Typed::PageDown),
        _ => {
            let text = event.text.as_ref()?;
            let is_text = !text.chars().any(char::is_control);
            is_text.then(|| Typed::Text(text.to_string()))
        }
    }
}

/// A and D go by their place, so they lie together on every keyboard.
pub fn by_place(key: PhysicalKey) -> Option<Key> {
    match key {
        PhysicalKey::Code(KeyCode::KeyA) => Some(Key::Letter('a')),
        PhysicalKey::Code(KeyCode::KeyD) => Some(Key::Letter('d')),
        _ => None,
    }
}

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
        Pressed::Named(NamedKey::Delete) => Some(Key::Delete),
        Pressed::Named(NamedKey::F1) => Some(Key::Function(1)),
        Pressed::Named(NamedKey::F2) => Some(Key::Function(2)),
        Pressed::Named(NamedKey::F3) => Some(Key::Function(3)),
        Pressed::Named(NamedKey::F4) => Some(Key::Function(4)),
        Pressed::Named(NamedKey::F5) => Some(Key::Function(5)),
        Pressed::Named(NamedKey::F6) => Some(Key::Function(6)),
        Pressed::Named(NamedKey::F7) => Some(Key::Function(7)),
        Pressed::Named(NamedKey::F8) => Some(Key::Function(8)),
        Pressed::Named(NamedKey::F9) => Some(Key::Function(9)),
        Pressed::Named(NamedKey::F10) => Some(Key::Function(10)),
        Pressed::Named(NamedKey::F11) => Some(Key::Function(11)),
        Pressed::Named(NamedKey::F12) => Some(Key::Function(12)),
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
