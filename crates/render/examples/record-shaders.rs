// Copyright © 2026 StackBase Inc. All rights reserved.

//! Rebuilds src/gpu/shaders.bin. Run it after changing a shader or updating wgpu.

use medium_render::{Compositor, Gpu, GpuChoice, Screen, compiled_shaders};

fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/gpu/shaders.bin");
    // Nothing else runs yet, so changing the environment is safe.
    unsafe { std::env::set_var("MEDIUM_RECORD_SHADERS", path) };
    let gpu = Gpu::open(&GpuChoice::Display).expect("open the GPU");
    Compositor::new(&gpu, Screen::FORMAT);
    println!("recorded {} shaders", compiled_shaders());
}
