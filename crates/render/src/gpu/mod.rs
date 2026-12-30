// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Opening the GPU, and taking over pictures the hardware decoder made on it.

use std::sync::{Arc, OnceLock};

use medium_media::GpuDevice;

#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod system;
#[cfg(not(target_os = "windows"))]
#[path = "other.rs"]
mod system;

pub use system::compiled_shaders;
pub(crate) use system::import;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum GpuChoice {
    /// The GPU that the main display is attached to, so finished pictures need no copy to
    /// another one.
    #[default]
    Display,
    /// The first GPU with this text in its name.
    Named(String),
}

/// The size of the blocks of GPU memory.
const BLOCK: u64 = 8 << 20;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// The first error wgpu reported.
    error: Arc<OnceLock<String>>,
}

impl Gpu {
    pub fn open(choice: &GpuChoice) -> Result<Self, String> {
        let (instance, adapter) = system::open(choice)?;
        let useful = wgpu::Features::TEXTURE_FORMAT_NV12
            | wgpu::Features::TEXTURE_FORMAT_P010
            | wgpu::Features::TEXTURE_FORMAT_16BIT_NORM
            // For the tests, which draw to exact numbers.
            | wgpu::Features::FLOAT32_BLENDABLE;
        let request = adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: useful & adapter.features(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            // Textures and buffers share blocks of this size, and larger ones get their own. wgpu's
            // blocks would double up to 64 MB, mostly empty.
            memory_hints: wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: BLOCK..BLOCK,
            },
            ..Default::default()
        });
        let (device, queue) = pollster::block_on(request).map_err(|e| e.to_string())?;
        // wgpu would end the program. We open the GPU again instead.
        let error = Arc::new(OnceLock::new());
        let first = error.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            let _ = first.set(error.to_string());
        }));
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            error,
        })
    }

    pub fn name(&self) -> String {
        self.adapter.get_info().name
    }

    /// Why this GPU can no longer be used. A driver update or a failing decoder can cause it.
    /// Drop everything that uses the GPU, then open it again.
    pub fn problem(&self) -> Option<String> {
        system::loss(&self.device).or_else(|| self.error.get().cloned())
    }

    /// The device to give to the decoder, if it can share pictures with us.
    pub fn decoder_device(&self) -> Option<GpuDevice> {
        let shared = wgpu::Features::TEXTURE_FORMAT_NV12 | wgpu::Features::TEXTURE_FORMAT_P010;
        let able = self.device.features().contains(shared);
        able.then(|| system::decoder_device(&self.device)).flatten()
    }

    /// Must run on the thread that owns the window. Everything after it may not.
    pub fn surface(
        &self,
        window: impl Into<wgpu::SurfaceTarget<'static>>,
    ) -> Result<wgpu::Surface<'static>, String> {
        self.instance
            .create_surface(window)
            .map_err(|e| e.to_string())
    }

    /// Waits until the GPU has nothing left to do and no longer uses any decoded picture. Call
    /// it before closing a decoder.
    pub fn finish(&self) {
        // Fails only if the GPU is gone, and then it uses nothing either.
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }
}
