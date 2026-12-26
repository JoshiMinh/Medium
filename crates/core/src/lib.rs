// Copyright © 2026 StackBase Inc. All rights reserved.

//! Facts and state shared by the whole app. Depends on no other crate of ours.

pub mod clock;
pub mod commands;
pub mod folder;
pub mod formats;
pub mod history;
pub mod languages;
pub mod playlist;
pub mod queue;
pub mod settings;
pub mod text;

/// The only place the product name is written. It may change before release.
pub const PRODUCT_NAME: &str = "Medium";

/// How the system wants programs to look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// The accent colour in red, green and blue: one for dark and one for light backgrounds.
    pub accents: Option<[[u8; 3]; 2]>,
    /// Whether things may move.
    pub motion: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            dark: true,
            accents: None,
            motion: true,
        }
    }
}
