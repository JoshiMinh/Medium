// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! How far a conversion is, on one line of a terminal.

use std::io::{IsTerminal, Write, stderr};
use std::path::Path;

pub struct Progress {
    name: String,
    percent: Option<u32>,
    /// A file or another program that reads the messages gets no line that rewrites itself.
    terminal: bool,
}

impl Progress {
    pub fn new(input: &Path) -> Self {
        let name = input.file_name().unwrap_or_default();
        Self {
            name: name.to_string_lossy().into_owned(),
            percent: None,
            terminal: stderr().is_terminal(),
        }
    }

    /// Shows how much of 1 is done. Returns false when someone asked to stop.
    pub fn show(&mut self, done: f64) -> bool {
        let percent = (done.clamp(0.0, 1.0) * 100.0) as u32;
        if self.terminal && self.percent != Some(percent) {
            self.percent = Some(percent);
            let _ = write!(stderr(), "\r{}: {percent}%", self.name);
        }
        !medium_platform::interrupted()
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if self.percent.is_some() {
            let _ = writeln!(stderr());
        }
    }
}
