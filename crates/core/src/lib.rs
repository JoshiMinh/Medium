// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Facts and state shared by the whole app. Depends on no other crate of ours.

pub mod bookmarks;
pub mod clock;
pub mod commands;
pub mod folder;
pub mod formats;
pub mod history;
pub mod i18n;
pub mod jobs;
pub mod languages;
pub mod naming;
pub mod playlist;
pub mod presets;
pub mod queue;
pub mod settings;
pub mod text;
pub mod tools;
pub mod updates;

/// The only place the product name is written. It may change before release.
pub const PRODUCT_NAME: &str = "Medium";

/// The class by which Windows Explorer finds our maker of thumbnails. The installer writes it to
/// the registry. Never change it.
pub const THUMBNAILS_CLASS: u128 = 0xB3F1C2A7_5D84_4E19_9A6B_2F7C0D4E8A51;

/// How the system wants programs to look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// The accent colour in red, green and blue: one for dark and one for light backgrounds.
    pub accents: Option<[[u8; 3]; 2]>,
    /// Whether things may move.
    pub motion: bool,
    /// Few colours that stand far apart.
    pub contrast: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            dark: true,
            accents: None,
            motion: true,
            contrast: false,
        }
    }
}
