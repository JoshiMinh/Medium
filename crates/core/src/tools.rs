// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The words that make the program work on files without a window. The program and the launcher
//! for terminals both need them.

/// The first word of a command line that asks for a tool.
pub const NAMES: &[&str] = &[
    "convert",
    "crop",
    "resize",
    "adjust",
    "rotate",
    "flip",
    "cut",
    "extract-audio",
    "remove-audio",
    "info",
    "help",
    "--help",
    "-h",
    "--version",
    "-V",
];
