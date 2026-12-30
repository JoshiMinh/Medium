// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Lines for whoever started the program. Unlike `println!`, they may go nowhere: the program
//! must not stop because nobody reads them.

use std::fmt::Display;
use std::io::{Write, stderr, stdout};

pub fn say(text: impl Display) {
    let _ = writeln!(stdout(), "{text}");
}

pub fn warn(text: impl Display) {
    let _ = writeln!(stderr(), "{text}");
}
