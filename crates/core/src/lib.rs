// Copyright © 2026 StackBase Inc. All rights reserved.

//! Facts and state shared by the whole app. Depends on no other crate.

pub mod clock;
pub mod commands;
pub mod formats;

/// The only place the product name is written. It may change before release.
pub const PRODUCT_NAME: &str = "Medium";
