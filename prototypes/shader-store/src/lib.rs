// Copyright © 2026 StackBase Inc. All rights reserved.
//
// Compiled shaders built into the program, so nobody waits for a shader compiler at startup.
//
// shaders.bin repeats: key length, key, code length, code (lengths are little-endian u32).
// A shader that is missing or has changed is compiled as usual, which is slow but works. After
// changing a shader or updating Slint or wgpu, rebuild the file: empty it, build, run `startup`
// with MEDIUM_RECORD_SHADERS set to its path, then build again. `startup` prints how many
// shaders it still had to compile, which should be 0.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};

use wgpu::hal::dx12::{SHADER_STORE, ShaderStore};

static STORED: LazyLock<HashMap<&str, &[u8]>> =
    LazyLock::new(|| read(include_bytes!("../shaders.bin")).collect());
static RECORD: LazyLock<Option<Mutex<std::fs::File>>> = LazyLock::new(|| {
    let path = std::env::var_os("MEDIUM_RECORD_SHADERS")?;
    let file = std::fs::OpenOptions::new().append(true).create(true).open(path);
    Some(Mutex::new(file.expect("open the shader file")))
});
static FOUND: AtomicU32 = AtomicU32::new(0);
static COMPILED: AtomicU32 = AtomicU32::new(0);

fn read(mut file: &[u8]) -> impl Iterator<Item = (&str, &[u8])> {
    let mut part = move || {
        let (length, rest) = file.split_first_chunk::<4>()?;
        let (part, rest) = rest.split_at(u32::from_le_bytes(*length) as usize);
        file = rest;
        Some(part)
    };
    std::iter::from_fn(move || Some((std::str::from_utf8(part()?).expect("shader key"), part()?)))
}

/// Call on the instance settings before creating the instance.
///
/// Uses the shader compiler that is part of Windows. Its shader model 5.1 runs on every DX12 GPU,
/// so one set of shaders is enough and the larger DXC compiler need not be shipped.
pub fn install(instance: &mut wgpu::InstanceDescriptor) {
    instance.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;    let _ = SHADER_STORE.set(ShaderStore {
        load: |key| {
            let code = STORED.get(key)?;
            FOUND.fetch_add(1, Ordering::Relaxed);
            Some(code.to_vec())
        },
        compiled: |key, code| {
            COMPILED.fetch_add(1, Ordering::Relaxed);
            if let Some(file) = &*RECORD {
                let mut entry = Vec::new();
                for part in [key.as_bytes(), code] {
                    entry.extend((part.len() as u32).to_le_bytes());
                    entry.extend(part);
                }
                file.lock().unwrap().write_all(&entry).expect("record a shader");
            }
        },
    });
}

/// Shaders taken from the program, and shaders that had to be compiled.
pub fn counts() -> (u32, u32) {
    (FOUND.load(Ordering::Relaxed), COMPILED.load(Ordering::Relaxed))
}
