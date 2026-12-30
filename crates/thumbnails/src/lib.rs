// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Draws the thumbnails that Windows Explorer shows for SVG files, which Windows can't do itself.
//! Explorer loads this DLL into a helper process of its own, so a fault here does not take Explorer
//! with it. Other pictures and videos have thumbnails from Windows.

#![cfg(windows)]
// COM is only reachable with unsafe code.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::panic::catch_unwind;
use std::sync::Mutex;

use medium_core::THUMBNAILS_CLASS;
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{
    IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_RGB,
};
use windows::core::{BOOL, Error, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

/// The largest file we read. Larger ones keep the icon.
const MOST_BYTES: usize = 64 << 20;
/// The largest thumbnail that Explorer asks for is 2560.
const MOST_SIDE: u32 = 2560;

#[implement(IThumbnailProvider, IInitializeWithStream)]
#[derive(Default)]
struct Provider {
    file: Mutex<Vec<u8>>,
}

impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, stream: Ref<'_, IStream>, _mode: u32) -> Result<()> {
        let stream = stream.ok()?;
        let mut file = Vec::new();
        let mut part = vec![0; 64 * 1024];
        loop {
            let mut read = 0;
            // SAFETY: the stream writes at most the length of `part` and says how much.
            unsafe { stream.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut read)) }
                .ok()?;
            if read == 0 {
                break;
            }
            file.extend_from_slice(&part[..read as usize]);
            if file.len() > MOST_BYTES {
                return Err(E_FAIL.into());
            }
        }
        *self.file.lock().map_err(|_| Error::from(E_FAIL))? = file;
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(
        &self,
        side: u32,
        bitmap: *mut HBITMAP,
        alpha: *mut WTS_ALPHATYPE,
    ) -> Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let file = self.file.lock().map_err(|_| Error::from(E_FAIL))?.clone();
        // A panic must not reach Windows.
        let drawn = catch_unwind(|| medium_images::draw_svg(file, side.clamp(1, MOST_SIDE)));
        let Ok(Ok(picture)) = drawn else {
            return Err(E_FAIL.into());
        };
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: picture.width as i32,
            // Rows from the top.
            biHeight: -(picture.height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO {
            bmiHeader: header,
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` describes a bitmap without a colour table, and `bits` gets its memory.
        let section = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }?;
        // SAFETY: the section has four bytes for each pixel, and so does the picture.
        let target =
            unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), picture.pixels.len()) };
        let (target, _) = target.as_chunks_mut::<4>();
        let (source, _) = picture.pixels.as_chunks::<4>();
        for (to, &[red, green, blue, opacity]) in target.iter_mut().zip(source) {
            *to = [blue, green, red, opacity];
        }
        // SAFETY: both were checked above. Windows frees the bitmap.
        unsafe {
            *bitmap = section;
            // The picture is drawn on white, so nothing of it is see-through.
            *alpha = WTSAT_RGB;
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        interface: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let provider: IUnknown = Provider::default().into();
        // SAFETY: COM passes valid places for the interface and the object.
        unsafe { provider.query(interface, object) }.ok()
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
///
/// Only COM calls this, with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    interface: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || interface.is_null() || object.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked above.
    if unsafe { *class } != GUID::from_u128(THUMBNAILS_CLASS) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory.into();
    // SAFETY: checked above.
    unsafe { factory.query(interface, object) }
}

/// The DLL stays until its helper process ends.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
    use windows::Win32::UI::Shell::SHCreateMemStream;

    use super::*;

    /// Goes the way of Explorer, from the class to the bitmap.
    #[test]
    fn draws_an_svg_file_as_a_bitmap() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">
            <rect width="40" height="20" fill="#ff0000"/></svg>"##;
        let class = GUID::from_u128(THUMBNAILS_CLASS);
        let mut object = std::ptr::null_mut();
        // SAFETY: all three point to values of the right types.
        unsafe { DllGetClassObject(&class, &IClassFactory::IID, &mut object) }
            .ok()
            .unwrap();
        // SAFETY: the call above made a factory.
        let factory = unsafe { IClassFactory::from_raw(object) };
        // SAFETY: the factory makes objects with this interface.
        let start: IInitializeWithStream = unsafe { factory.CreateInstance(None) }.unwrap();
        // SAFETY: the stream copies the bytes.
        let stream = unsafe { SHCreateMemStream(Some(svg)) }.unwrap();
        // SAFETY: a new stream that can be read.
        unsafe { start.Initialize(&stream, 0) }.unwrap();

        let provider: IThumbnailProvider = start.cast().unwrap();
        let (mut bitmap, mut alpha) = (HBITMAP::default(), WTSAT_RGB);
        // SAFETY: both point to values of the right types.
        unsafe { provider.GetThumbnail(256, &mut bitmap, &mut alpha) }.unwrap();

        let mut found = BITMAP::default();
        let length = size_of::<BITMAP>() as i32;
        // SAFETY: `found` has this length.
        let written = unsafe { GetObjectW(bitmap.into(), length, Some((&raw mut found).cast())) };
        assert_eq!(written, length);
        assert_eq!((found.bmWidth, found.bmHeight), (256, 128));
        // SAFETY: a section keeps its pixels in `bmBits`, blue first.
        let first = unsafe { *found.bmBits.cast::<[u8; 4]>() };
        assert_eq!(first, [0, 0, 255, 255]);
        // SAFETY: nothing else holds the bitmap.
        assert!(unsafe { DeleteObject(bitmap.into()) }.as_bool());
    }
}
