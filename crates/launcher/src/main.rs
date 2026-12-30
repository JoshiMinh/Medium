// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! `medium.com` on Windows, beside `medium.exe`. A terminal does not wait for a program with a
//! window, so it can't tell when a tool is done or whether it failed. This one has no window, is
//! found first when someone types `medium`, and waits. Opening files is not waited for.

use std::ffi::OsString;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let is_tool = arguments
        .first()
        .and_then(|first| first.to_str())
        .is_some_and(|first| medium_core::tools::NAMES.contains(&first));
    match run(arguments, is_tool) {
        Ok(code) => code,
        Err(problem) => {
            eprintln!("{}: {problem}", medium_core::PRODUCT_NAME);
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Vec<OsString>, wait: bool) -> std::io::Result<ExitCode> {
    let own = std::env::current_exe()?;
    let program = own.with_file_name(format!("medium{}", std::env::consts::EXE_SUFFIX));
    let mut child = Command::new(program);
    child.args(arguments);
    if !wait {
        child.spawn()?;
        return Ok(ExitCode::SUCCESS);
    }
    // The program hears Ctrl+C itself, and this one has to stay until it has tidied up.
    medium_platform::ignore_interrupt();
    let status = child.status()?;
    let code = status.code().and_then(|code| u8::try_from(code).ok());
    Ok(match status.success() {
        true => ExitCode::SUCCESS,
        false => code.map_or(ExitCode::FAILURE, ExitCode::from),
    })
}
