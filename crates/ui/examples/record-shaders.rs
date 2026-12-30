// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Rebuilds crates/render/src/gpu/shaders.bin. Run it after changing a shader or updating wgpu or
//! Slint. It draws the whole interface, because Slint makes its shaders when it needs them.

#[path = "../tests/common/mod.rs"]
mod common;

use medium_core::Look;
use medium_render::{Compositor, Gpu, GpuChoice, Screen, compiled_shaders};
use medium_ui::Interface;

fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../render/src/gpu/shaders.bin");
    // Nothing else runs yet, so changing the environment is safe.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("MEDIUM_RECORD_SHADERS", path)
    };
    let gpu = Gpu::open(&GpuChoice::Display).expect("open the GPU");
    Compositor::new(&gpu, Screen::FORMAT);
    let interface = Interface::new(&gpu, common::SIZE, 1.0, "Ctrl").expect("open the interface");
    for view in common::views() {
        interface.show(&view, &Look::default());
        interface.draw().expect("draw the interface");
    }
    gpu.finish();
    println!("recorded {} shaders", compiled_shaders());
}
