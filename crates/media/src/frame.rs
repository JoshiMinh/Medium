// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Decoded pictures, described without FFmpeg's types.

use crate::error::{Error, allocated, check};
use crate::ff;
use crate::gpu::GpuTexture;

/// How stored values become red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Matrix {
    Bt601,
    Bt709,
    Bt2020,
    /// The planes already hold red, green and blue.
    Rgb,
}

/// How red, green and blue stand for light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    /// As ordinary video, shown as it is.
    Sdr,
    /// HDR10 and Dolby Vision with its base layer (SMPTE ST 2084).
    Pq,
    /// ARIB STD-B67.
    Hlg,
}

/// Where the two colour components are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chroma {
    /// Greyscale.
    None,
    /// Both in one plane, taking turns.
    Together,
    Separate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    /// Width of a pixel divided by its height.
    pub pixel_shape: f64,
    /// How the camera was held, as the Exif standard numbers it. 1 needs no turning.
    pub orientation: u8,
    /// Bits per value.
    pub depth: u32,
    /// Bytes per stored value.
    pub bytes: u32,
    /// Unused low bits in each stored value.
    pub shift: u32,
    pub chroma: Chroma,
    pub matrix: Matrix,
    /// Black is 0 rather than 16 of 255.
    pub full_range: bool,
    pub transfer: Transfer,
    /// HDR with the primaries of BT.2020, which are wider than those of a usual display.
    pub wide: bool,
    /// The brightest the HDR picture gets, in cd/m². 0 for SDR.
    pub peak: f32,
}

pub struct Plane<'a> {
    pub data: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: u32,
    pub width: u32,
    pub height: u32,
}

pub enum Pixels<'a> {
    /// In the renderer's memory. Must not be used after the frame is dropped.
    Gpu(GpuTexture),
    /// Brightness first, or red, green and blue.
    Memory(Vec<Plane<'a>>),
}

/// A decoded picture. Dropping it gives its memory back to the decoder.
pub struct Frame {
    raw: Raw,
    /// Seconds from the start of the file.
    pub time: f64,
    pub layout: Layout,
}

/// Owns FFmpeg's frame.
pub(crate) struct Raw(pub *mut ff::AVFrame);

unsafe impl Send for Raw {}

impl Raw {
    pub fn new() -> Result<Self, Error> {
        allocated(unsafe { ff::av_frame_alloc() }).map(Self)
    }

    pub fn get(&self) -> &ff::AVFrame {
        unsafe { &*self.0 }
    }

    /// The best known timestamp, in the stream's units.
    pub fn timestamp(&self) -> Option<i64> {
        let time = self.get().best_effort_timestamp;
        (time != ff::MEDIUM_NO_TIME).then_some(time)
    }

    fn copy_details(&self, from: &Self) -> Result<(), Error> {
        let copied = unsafe { ff::av_frame_copy_props(self.0, from.0) };
        check(copied, "copy the picture details").map(drop)
    }

    /// Copies a picture from the GPU to normal memory.
    fn download(self) -> Result<Self, Error> {
        let copy = Self::new()?;
        let copied = unsafe { ff::av_hwframe_transfer_data(copy.0, self.0, 0) };
        check(copied, "copy the picture from the GPU")?;
        copy.copy_details(&self)?;
        Ok(copy)
    }

    /// Converts to another pixel format.
    fn convert(&self, format: ff::AVPixelFormat) -> Result<Self, Error> {
        self.scale(format, self.get().width, self.get().height)
    }

    /// Converts to another pixel format and size.
    fn scale(&self, format: ff::AVPixelFormat, width: i32, height: i32) -> Result<Self, Error> {
        let copy = Self::new()?;
        unsafe {
            (*copy.0).format = format;
            (*copy.0).width = width;
            (*copy.0).height = height;
            copy.copy_details(self)?;
            if format == ff::AV_PIX_FMT_RGBA {
                (*copy.0).color_range = ff::AVCOL_RANGE_JPEG;
                (*copy.0).colorspace = ff::AVCOL_SPC_RGB;
            }
            let mut scaler = allocated(ff::sws_alloc_context())?;
            let result = ff::sws_scale_frame(scaler, copy.0, self.0);
            ff::sws_free_context(&mut scaler);
            check(result, "convert the picture")?;
        }
        Ok(copy)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.0) };
    }
}

fn describe(format: ff::AVPixelFormat) -> Option<&'static ff::AVPixFmtDescriptor> {
    unsafe { ff::av_pix_fmt_desc_get(format).as_ref() }
}

/// How the renderer can read a pixel format directly, if it can.
fn storage(format: &ff::AVPixFmtDescriptor) -> Option<(Chroma, u32, u32, u32)> {
    let unusual = ff::AV_PIX_FMT_FLAG_PAL
        | ff::AV_PIX_FMT_FLAG_BITSTREAM
        | ff::AV_PIX_FMT_FLAG_HWACCEL
        | ff::AV_PIX_FMT_FLAG_BAYER
        | ff::AV_PIX_FMT_FLAG_FLOAT
        | ff::AV_PIX_FMT_FLAG_XYZ
        | ff::AV_PIX_FMT_FLAG_BE;
    if format.flags & unusual as u64 != 0 {
        return None;
    }
    let parts = &format.comp[..(format.nb_components as usize).min(3)];
    let first = parts.first()?;
    let (depth, shift) = (first.depth as u32, first.shift as u32);
    let bytes = (depth + shift).div_ceil(8);
    let alike =
        |part: &ff::AVComponentDescriptor| part.depth == first.depth && part.shift == first.shift;
    let alone = |part: &ff::AVComponentDescriptor| part.offset == 0 && part.step as u32 == bytes;
    if !(1..=2).contains(&bytes) || !alone(first) || !parts.iter().all(alike) {
        return None;
    }
    let chroma = match parts {
        [_] => Chroma::None,
        [y, u, v] if alone(u) && alone(v) && y.plane != u.plane && u.plane != v.plane => {
            Chroma::Separate
        }
        [y, u, v]
            if u.plane == v.plane
                && y.plane != u.plane
                && u.offset == 0
                && v.offset as u32 == bytes
                && u.step as u32 == 2 * bytes =>
        {
            Chroma::Together
        }
        _ => return None,
    };
    Some((chroma, depth, bytes, shift))
}

/// The brightest an HDR picture gets, as far as the file says.
fn peak(frame: &ff::AVFrame, transfer: Transfer) -> f32 {
    match transfer {
        Transfer::Sdr => return 0.0,
        // HLG is made for a display of this brightness.
        Transfer::Hlg => return 1000.0,
        Transfer::Pq => {}
    }
    let side = |kind| {
        // FFmpeg keeps side data as long as the frame, and in the layout of its type.
        unsafe {
            let data = ff::av_frame_get_side_data(frame, kind).as_ref()?;
            (!data.data.is_null()).then_some(data.data)
        }
    };
    let content = side(ff::AV_FRAME_DATA_CONTENT_LIGHT_LEVEL)
        .map(|data| unsafe { (*data.cast::<ff::AVContentLightMetadata>()).MaxCLL as f32 });
    let mastering = side(ff::AV_FRAME_DATA_MASTERING_DISPLAY_METADATA).and_then(|data| {
        let display = unsafe { &*data.cast::<ff::AVMasteringDisplayMetadata>() };
        let light = display.max_luminance;
        let is_known = display.has_luminance != 0 && light.den != 0;
        is_known.then(|| light.num as f32 / light.den as f32)
    });
    let said = content.filter(|nits| *nits > 0.0).or(mastering);
    said.filter(|nits| *nits > 0.0)
        .unwrap_or(1000.0)
        .clamp(203.0, 10_000.0)
}

/// The closest format `storage` accepts.
fn replacement(format: &ff::AVPixFmtDescriptor) -> ff::AVPixelFormat {
    let deep = format.comp[0].depth > 8;
    let coloured = format.flags & (ff::AV_PIX_FMT_FLAG_RGB | ff::AV_PIX_FMT_FLAG_PAL) as u64 != 0;
    match (coloured, deep) {
        (true, false) => ff::AV_PIX_FMT_GBRP,
        (true, true) => ff::AV_PIX_FMT_GBRP12LE,
        (false, false) => ff::AV_PIX_FMT_YUV444P,
        (false, true) => ff::AV_PIX_FMT_YUV444P12LE,
    }
}

impl Frame {
    /// The closed captions that travel with this picture, as triplets of A53 data. Hardware
    /// decoders give them too.
    pub fn captions(&self) -> Option<&[u8]> {
        let data =
            unsafe { ff::av_frame_get_side_data(self.raw.0, ff::AV_FRAME_DATA_A53_CC).as_ref()? };
        // The borrow of the frame keeps them alive.
        (!data.data.is_null())
            .then(|| unsafe { std::slice::from_raw_parts(data.data, data.size as usize) })
    }

    pub(crate) fn new(
        mut raw: Raw,
        time: f64,
        pixel_shape: f64,
        orientation: u8,
    ) -> Result<Self, Error> {
        let unknown = Error {
            action: "read the pixel format",
            code: ff::MEDIUM_INVALID_DATA,
        };
        let shared = GpuTexture::from_frame(raw.get()).is_some();
        if !shared && !raw.get().hw_frames_ctx.is_null() {
            raw = raw.download()?;
        }
        let format = if shared {
            // The format the picture would have in normal memory.
            unsafe {
                (*((*raw.get().hw_frames_ctx).data as *const ff::AVHWFramesContext)).sw_format
            }
        } else {
            raw.get().format
        };
        let mut description = describe(format).ok_or(unknown)?;
        if storage(description).is_none() {
            let format = replacement(description);
            raw = raw.convert(format)?;
            description = describe(format).ok_or(unknown)?;
        }
        let (chroma, depth, bytes, shift) = storage(description).ok_or(unknown)?;
        let picture = raw.get();
        let is_rgb = description.flags & ff::AV_PIX_FMT_FLAG_RGB as u64 != 0;
        let matrix = match picture.colorspace {
            _ if is_rgb => Matrix::Rgb,
            ff::AVCOL_SPC_BT709 => Matrix::Bt709,
            ff::AVCOL_SPC_BT2020_NCL | ff::AVCOL_SPC_BT2020_CL => Matrix::Bt2020,
            ff::AVCOL_SPC_BT470BG | ff::AVCOL_SPC_SMPTE170M | ff::AVCOL_SPC_FCC => Matrix::Bt601,
            // Files often don't say. HD video is BT.709 and older video is BT.601.
            _ if picture.height >= 720 => Matrix::Bt709,
            _ => Matrix::Bt601,
        };
        let full_range = match picture.color_range {
            ff::AVCOL_RANGE_JPEG => true,
            ff::AVCOL_RANGE_MPEG => false,
            _ => is_rgb,
        };
        let transfer = match picture.color_trc {
            ff::AVCOL_TRC_SMPTE2084 => Transfer::Pq,
            ff::AVCOL_TRC_ARIB_STD_B67 => Transfer::Hlg,
            _ => Transfer::Sdr,
        };
        // HDR that doesn't say has the primaries of BT.2020.
        let wide = transfer != Transfer::Sdr
            && matches!(
                picture.color_primaries,
                ff::AVCOL_PRI_BT2020 | ff::AVCOL_PRI_UNSPECIFIED
            );
        let layout = Layout {
            width: picture.width as u32,
            height: picture.height as u32,
            pixel_shape,
            orientation,
            depth,
            bytes,
            shift,
            chroma,
            matrix,
            full_range,
            transfer,
            wide,
            peak: peak(picture, transfer),
        };
        Ok(Self { raw, time, layout })
    }

    /// Moves the picture to normal memory if the GPU holds it.
    pub fn into_memory(self) -> Result<Self, Error> {
        if GpuTexture::from_frame(self.raw.get()).is_none() {
            return Ok(self);
        }
        let Layout {
            pixel_shape,
            orientation,
            ..
        } = self.layout;
        Self::new(self.raw.download()?, self.time, pixel_shape, orientation)
    }

    /// How long the picture stays, in the stream's units.
    pub(crate) fn duration_units(&self) -> f64 {
        self.raw.get().duration as f64
    }

    /// The picture in another size and pixel format, for an encoder.
    pub(crate) fn scaled(
        &self,
        format: ff::AVPixelFormat,
        width: u32,
        height: u32,
    ) -> Result<Raw, Error> {
        self.raw.scale(format, width as i32, height as i32)
    }

    /// Converts a picture in normal memory to red, green, blue and opacity in rows without gaps.
    pub(crate) fn rgba(&self) -> Result<Vec<u8>, Error> {
        self.rgba_at(self.layout.width, self.layout.height)
    }

    /// The same, in another size.
    pub(crate) fn rgba_at(&self, width: u32, height: u32) -> Result<Vec<u8>, Error> {
        let copy = self.scaled(ff::AV_PIX_FMT_RGBA, width, height)?;
        let (picture, row) = (copy.get(), width as usize * 4);
        let mut pixels = Vec::with_capacity(row * height as usize);
        for y in 0..height as usize {
            // FFmpeg allocated this many rows of this length.
            let row = unsafe {
                let start = picture.data[0].add(y * picture.linesize[0] as usize);
                std::slice::from_raw_parts(start, row)
            };
            pixels.extend_from_slice(row);
        }
        crate::tone::map(&mut pixels, &self.layout);
        Ok(pixels)
    }

    pub fn pixels(&self) -> Pixels<'_> {
        let raw = self.raw.get();
        if let Some(texture) = GpuTexture::from_frame(raw) {
            return Pixels::Gpu(texture);
        }
        let format = describe(raw.format).expect("checked in new");
        let Layout {
            width,
            height,
            bytes,
            chroma,
            ..
        } = self.layout;
        let count = match chroma {
            Chroma::None => 1,
            Chroma::Together => 2,
            Chroma::Separate => 3,
        };
        let plane = |i: usize| {
            let part = &format.comp[i];
            let (width, height) = if i == 0 {
                (width, height)
            } else {
                // Odd sizes round up.
                (
                    width.div_ceil(1 << format.log2_chroma_w),
                    height.div_ceil(1 << format.log2_chroma_h),
                )
            };
            let stride = raw.linesize[part.plane as usize];
            let row = width as usize * part.step as usize;
            assert!(
                stride as usize >= row && bytes > 0,
                "rows are stored upside down"
            );
            let length = stride as usize * (height as usize - 1) + row;
            Plane {
                // FFmpeg allocated at least this much, and the borrow keeps it alive.
                data: unsafe { std::slice::from_raw_parts(raw.data[part.plane as usize], length) },
                stride: stride as u32,
                width,
                height,
            }
        };
        Pixels::Memory((0..count).map(plane).collect())
    }
}
