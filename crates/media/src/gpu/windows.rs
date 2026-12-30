// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! DX12 decoding on the renderer's own device, then DX11 decoding on a device of its own.

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Fence, ID3D12Resource};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::core::{HSTRING, Interface};

use super::{Buffer, Hardware, Open};
use crate::error::{Error, allocated, check};
use crate::ff;

/// Finds out whether FFmpeg can be used. Without this, the first call into a missing library
/// would end the program. Must succeed before anything else here is used.
pub fn check_libraries() -> Result<(), String> {
    let names = option_env!("FFMPEG_DLLS").unwrap_or_default();
    for name in names.split(',').filter(|name| !name.is_empty()) {
        // Stays loaded, so the first call finds it at once.
        if let Err(error) = unsafe { LoadLibraryW(&HSTRING::from(name)) } {
            return Err(format!("{name} can't be loaded: {}", error.message()));
        }
    }
    Ok(())
}

/// The renderer's DX12 device. Decoding on it means pictures never leave the GPU.
#[derive(Clone)]
pub struct GpuDevice(pub ID3D12Device);

/// A decoded picture on the renderer's device.
pub struct GpuTexture {
    pub resource: ID3D12Resource,
    pub slice: u32,
    /// The picture is ready once the fence reaches the value.
    pub fence: ID3D12Fence,
    pub fence_value: u64,
}

impl GpuTexture {
    pub(crate) fn from_frame(frame: &ff::AVFrame) -> Option<Self> {
        if frame.format != ff::AV_PIX_FMT_D3D12 {
            return None;
        }
        unsafe {
            let picture = &*(frame.data[0] as *const ff::AVD3D12VAFrame);
            let resource = picture.texture as *mut c_void;
            let fence = picture.sync_ctx.fence as *mut c_void;
            Some(Self {
                resource: ID3D12Resource::from_raw_borrowed(&resource)?.clone(),
                slice: picture.subresource_index as u32,
                fence: ID3D12Fence::from_raw_borrowed(&fence)?.clone(),
                fence_value: picture.sync_ctx.fence_value,
            })
        }
    }
}

/// FFmpeg 9.0 releases only devices it opened itself, although its header promises to release ours
/// too. A lost GPU can't be opened again while one reference is left. Does nothing if FFmpeg has
/// already released it.
unsafe extern "C" fn release(context: *mut ff::AVHWDeviceContext) {
    unsafe {
        let shared = (*context).hwctx as *mut ff::AVD3D12VADeviceContext;
        let device = std::mem::replace(&mut (*shared).device, null_mut());
        if !device.is_null() {
            drop(ID3D12Device::from_raw(device));
        }
    }
}

fn share(device: GpuDevice) -> Result<Buffer, Error> {
    unsafe {
        let buffer = Buffer(allocated(ff::av_hwdevice_ctx_alloc(
            ff::AV_HWDEVICE_TYPE_D3D12VA,
        ))?);
        let context = &mut *((*buffer.0).data as *mut ff::AVHWDeviceContext);
        (*(context.hwctx as *mut ff::AVD3D12VADeviceContext)).device = device.0.into_raw();
        context.free = Some(release);
        check(
            ff::av_hwdevice_ctx_init(buffer.0),
            "share the GPU with the decoder",
        )?;
        Ok(buffer)
    }
}

pub(crate) fn hardware(device: Option<GpuDevice>) -> Vec<Open> {
    let mut list: Vec<Open> = Vec::new();
    if let Some(device) = device {
        list.push(Box::new(|| {
            Ok(Hardware {
                name: "DX12",
                kind: ff::AV_HWDEVICE_TYPE_D3D12VA,
                format: ff::AV_PIX_FMT_D3D12,
                device: share(device)?,
            })
        }));
    }
    list.push(Box::new(|| {
        Ok(Hardware {
            name: "DX11",
            kind: ff::AV_HWDEVICE_TYPE_D3D11VA,
            format: ff::AV_PIX_FMT_D3D11,
            device: Buffer::open(ff::AV_HWDEVICE_TYPE_D3D11VA)?,
        })
    }));
    list
}
