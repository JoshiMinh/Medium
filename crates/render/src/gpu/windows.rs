// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! DX12. Uses two additions to wgpu that are described in third_party/README.md: opening one GPU
//! instead of all, and shaders compiled in advance.

#[path = "shaders.rs"]
mod shaders;

use medium_media::{GpuDevice, GpuTexture};
use wgpu::hal::api::Dx12;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1,
};

use super::{Gpu, GpuChoice};

pub use shaders::compiled_shaders;

pub fn open(choice: &GpuChoice) -> Result<(wgpu::Instance, wgpu::Adapter), String> {
    let mut settings = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    settings.backends = wgpu::Backends::DX12;
    // Checks of indirect draws, which we never make. On Intel they add over a second to the
    // first start after installing.
    settings
        .flags
        .remove(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL);
    // Only development builds would add debug information to shaders. Then the ones we ship would
    // fit just one kind of build, and the other would compile its own at every start.
    settings.flags.remove(wgpu::InstanceFlags::DEBUG);
    shaders::install(&mut settings);
    let instance = wgpu::Instance::new(settings);
    let adapter = open_one(&instance, choice).ok_or("no usable DX12 GPU was found")?;
    Ok((instance, adapter))
}

fn open_one(instance: &wgpu::Instance, choice: &GpuChoice) -> Option<wgpu::Adapter> {
    let hal = unsafe { instance.as_hal::<Dx12>() }?;
    // A build server has no GPU. Its tests draw with the software renderer of Windows, which the
    // app otherwise never uses.
    let in_software = std::env::var_os("MEDIUM_SOFTWARE_GPU").is_some();
    let mut adapters: Vec<(DXGI_ADAPTER_DESC1, bool)> = (0..)
        .map_while(|i| unsafe { hal.raw_factory4().EnumAdapters1(i) }.ok())
        .filter_map(|adapter| {
            let details = unsafe { adapter.GetDesc1() }.ok()?;
            let is_software = details.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
            (is_software == in_software).then(|| (details, has_main_display(&adapter)))
        })
        .collect();
    match choice {
        // The others follow, in case this one can't run DX12.
        GpuChoice::Display => adapters.sort_by_key(|(_, has_display)| !has_display),
        GpuChoice::Named(name) => adapters.retain(|(details, _)| {
            let full = String::from_utf16_lossy(&details.Description);
            full.to_lowercase().contains(&name.to_lowercase())
        }),
    }
    let exposed = adapters.iter().find_map(|(details, _)| {
        hal.enumerate_adapters_by_luid(Some(details.AdapterLuid))
            .pop()
    })?;
    Some(unsafe { instance.create_adapter_from_hal(exposed) })
}

fn has_main_display(adapter: &IDXGIAdapter1) -> bool {
    (0..)
        .map_while(|i| unsafe { adapter.EnumOutputs(i) }.ok())
        .filter_map(|output| unsafe { output.GetDesc() }.ok())
        .any(|output| {
            // Windows places the main display at the origin.
            let area = output.DesktopCoordinates;
            output.AttachedToDesktop.as_bool() && area.left == 0 && area.top == 0
        })
}

pub fn decoder_device(device: &wgpu::Device) -> Option<GpuDevice> {
    let hal = unsafe { device.as_hal::<Dx12>() }?;
    Some(GpuDevice(hal.raw_device().clone()))
}

/// Why Windows took the GPU away, if it did.
pub fn loss(device: &wgpu::Device) -> Option<String> {
    let hal = unsafe { device.as_hal::<Dx12>() }?;
    let reason = unsafe { hal.raw_device().GetDeviceRemovedReason() };
    reason.err().map(|error| error.to_string())
}

/// Wraps the decoder's own texture. No pixels are copied. Returns the texture and the layer that
/// holds the picture. The caller must keep the frame until the GPU has finished drawing it.
pub fn import(gpu: &Gpu, picture: GpuTexture) -> Result<(wgpu::Texture, u32), String> {
    let details = unsafe { picture.resource.GetDesc() };
    let format = match details.Format {
        DXGI_FORMAT_NV12 => wgpu::TextureFormat::NV12,
        DXGI_FORMAT_P010 => wgpu::TextureFormat::P010,
        other => return Err(format!("the decoder used an unknown format, {}", other.0)),
    };
    let size = wgpu::Extent3d {
        width: details.Width as u32,
        height: details.Height,
        depth_or_array_layers: details.DepthOrArraySize as u32,
    };
    let texture = unsafe {
        // The GPU waits for the decoder. The processor doesn't.
        gpu.queue
            .as_hal::<Dx12>()
            .ok_or("the GPU was lost")?
            .add_wait_fence(picture.fence, picture.fence_value);
        let hal = wgpu::hal::dx12::Device::texture_from_raw(
            picture.resource,
            format,
            wgpu::TextureDimension::D2,
            size,
            1,
            1,
        );
        // FFmpeg leaves pictures in the COMMON state. DX12 makes that readable when a shader uses
        // it and restores it afterwards, so wgpu must not add barriers. Saying the texture is
        // already readable achieves that.
        gpu.device.create_texture_from_hal::<Dx12>(
            hal,
            &wgpu::TextureDescriptor {
                label: Some("decoded picture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::TextureUses::RESOURCE,
        )
    };
    Ok((texture, picture.slice))
}
