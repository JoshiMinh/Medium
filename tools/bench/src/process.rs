// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What the system says about a running program.

use std::process::Child;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    /// Bytes in memory that no other program shares. Task Manager shows this number.
    pub unshared: usize,
    /// Bytes in memory, including parts of the system and of drivers that others share.
    pub total: usize,
    /// Time spent on all processor cores together.
    pub processor: Duration,
}

#[cfg(target_os = "windows")]
pub fn usage(child: &Child) -> Option<Usage> {
    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::{FILETIME, HANDLE};
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows::Win32::System::Threading::GetProcessTimes;

    let process = HANDLE(child.as_raw_handle());
    let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
    let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // The handle is valid as long as `child`, and the size matches the structure.
    unsafe {
        let size = size_of_val(&memory) as u32;
        GetProcessMemoryInfo(process, (&raw mut memory).cast(), size).ok()?;
        GetProcessTimes(process, &mut created, &mut ended, &mut kernel, &mut user).ok()?;
    }
    // In units of 100 nanoseconds.
    let time = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    Some(Usage {
        unshared: memory.PrivateWorkingSetSize,
        total: memory.WorkingSetSize,
        processor: Duration::from_nanos((time(kernel) + time(user)) * 100),
    })
}

/// Not measured on other systems yet.
#[cfg(not(target_os = "windows"))]
pub fn usage(_: &Child) -> Option<Usage> {
    None
}
