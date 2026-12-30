// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Compiled shaders inside the program, so nobody waits for a shader compiler at startup.
//!
//! `shaders.bin` repeats: key length, key, code length, code. Lengths are little-endian u32. A
//! shader that is missing or has changed is compiled as usual, which is slow but works. A test
//! fails when that happens. To rebuild the file, run in the repository folder:
//!
//! ```text
//! cargo run -p medium-ui --example record-shaders
//! ```

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};

use wgpu::hal::dx12::{SHADER_STORE, ShaderStore};

static STORED: LazyLock<HashMap<&str, &[u8]>> =
    LazyLock::new(|| read(include_bytes!("shaders.bin")).collect());
static COMPILED: AtomicU32 = AtomicU32::new(0);
/// Where newly compiled shaders go. Only `record-shaders` sets it.
static RECORD: LazyLock<Option<Mutex<std::fs::File>>> = LazyLock::new(|| {
    let path = std::env::var_os("MEDIUM_RECORD_SHADERS")?;
    Some(Mutex::new(std::fs::File::create(path).ok()?))
});

fn read(mut file: &[u8]) -> impl Iterator<Item = (&str, &[u8])> {
    let mut part = move || {
        let (length, rest) = file.split_first_chunk::<4>()?;
        let (part, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        file = rest;
        Some(part)
    };
    std::iter::from_fn(move || Some((std::str::from_utf8(part()?).ok()?, part()?)))
}

fn load(key: &str) -> Option<Vec<u8>> {
    if RECORD.is_some() {
        return None;
    }
    STORED.get(key).map(|code| code.to_vec())
}

fn compiled(key: &str, code: &[u8]) {
    use std::io::Write;
    COMPILED.fetch_add(1, Ordering::Relaxed);
    if let Some(file) = &*RECORD {
        let mut entry = Vec::new();
        for part in [key.as_bytes(), code] {
            entry.extend((part.len() as u32).to_le_bytes());
            entry.extend(part);
        }
        file.lock()
            .unwrap()
            .write_all(&entry)
            .expect("record a shader");
    }
}

/// Uses the shader compiler that is part of Windows. Its shader model 5.1 runs on every DX12 GPU,
/// so one set of shaders is enough and the larger DXC compiler need not be shipped.
pub fn install(settings: &mut wgpu::InstanceDescriptor) {
    settings.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    // Already set if this is not the first GPU we open.
    let _ = SHADER_STORE.set(ShaderStore { load, compiled });
}

/// How many shaders were missing from the program and had to be compiled.
pub fn compiled_shaders() -> u32 {
    COMPILED.load(Ordering::Relaxed)
}
