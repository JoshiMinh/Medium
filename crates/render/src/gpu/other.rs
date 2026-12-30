// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! macOS and Linux: wgpu's own choices until Phase 3.

use medium_media::{GpuDevice, GpuTexture};

use super::{Gpu, GpuChoice};

pub fn open(choice: &GpuChoice) -> Result<(wgpu::Instance, wgpu::Adapter), String> {
    let mut settings = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    settings.backends = wgpu::Backends::METAL | wgpu::Backends::VULKAN;
    let instance = wgpu::Instance::new(settings);
    let adapter = match choice {
        GpuChoice::Display => {
            pollster::block_on(instance.request_adapter(&Default::default())).ok()
        }
        GpuChoice::Named(name) => {
            pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
                .into_iter()
                .find(|adapter| adapter.get_info().name.contains(name.as_str()))
        }
    };
    let adapter = adapter.ok_or("no usable GPU was found")?;
    Ok((instance, adapter))
}

pub fn decoder_device(_: &wgpu::Device) -> Option<GpuDevice> {
    None
}

pub fn loss(_: &wgpu::Device) -> Option<String> {
    None
}

pub fn import(_: &Gpu, texture: GpuTexture) -> Result<(wgpu::Texture, u32), String> {
    match texture {}
}

/// Shaders are part of the driver's own cache here, so there is nothing to report.
pub fn compiled_shaders() -> u32 {
    0
}
