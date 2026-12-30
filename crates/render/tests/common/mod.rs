// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Decodes and draws files without a window.

use std::path::Path;
use std::sync::mpsc::channel;

use medium_media::{Chroma, Frame, GpuDevice, Input, Output, Pixels, Plane, VideoDecoder};
use medium_render::{Compositor, Content, Gpu, GpuChoice, Layer, Lens, Overlay};
use test_media::Recipe;

/// Precise enough to see a tenth of a step in 10-bit video.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

pub enum Decoding {
    /// Shares the renderer's device if it is given.
    Hardware(Option<GpuDevice>),
    Software,
}

pub struct Player {
    input: Input,
    pub decoder: VideoDecoder,
    stream: usize,
}

impl Player {
    pub fn open(recipe: &Recipe, decoding: Decoding) -> Self {
        let file = recipe.file().expect("make the test file");
        Self::open_file(&file, decoding)
    }

    pub fn open_file(file: &Path, decoding: Decoding) -> Self {
        let mut input = Input::open(file).unwrap();
        let stream = input.video().unwrap().expect("a video stream");
        let index = stream.index;
        input.select(&[index]);
        let decoder = match decoding {
            Decoding::Hardware(device) => VideoDecoder::new(stream, device),
            Decoding::Software => VideoDecoder::software(stream),
        };
        Self {
            input,
            decoder: decoder.unwrap(),
            stream: index,
        }
    }

    pub fn next(&mut self) -> Option<Frame> {
        loop {
            match self.decoder.decode().unwrap() {
                Output::Frame(frame) => return Some(frame),
                Output::End => return None,
                Output::NeedsPacket => {
                    let packet = self.input.read().unwrap();
                    assert!(packet.as_ref().is_none_or(|p| p.stream() == self.stream));
                    self.decoder.push(packet);
                }
            }
        }
    }
}

#[allow(dead_code)] // Not every test program uses it.
impl Player {
    /// Returns the first frame at or after a time.
    pub fn seek(&mut self, time: f64) -> Frame {
        self.input.seek(time).unwrap();
        self.decoder.flush();
        std::iter::from_fn(|| self.next())
            .find(|frame| frame.time >= time - 0.0005)
            .expect("a frame there")
    }
}

/// Every GPU in this computer, found by name so a missing one is only skipped.
#[allow(dead_code)] // Not every test program uses it.
pub fn gpus() -> Vec<Gpu> {
    // The last is Windows' software renderer, found only when MEDIUM_SOFTWARE_GPU is set.
    let names = ["NVIDIA", "Intel", "AMD", "Basic Render"];
    let found: Vec<Gpu> = names
        .iter()
        .filter_map(|name| Gpu::open(&GpuChoice::Named(name.to_string())).ok())
        .collect();
    assert!(!found.is_empty(), "no GPU to test");
    found
}

/// Draws a frame at its own size.
fn draw_frame(gpu: &Gpu, compositor: &mut Compositor, frame: Frame) -> Result<Vec<f32>, String> {
    let size = (frame.layout.width, frame.layout.height);
    draw(gpu, compositor, Content::Video(frame), size)
}

/// Draws into a target of this size and reads the result back. Fails if the GPU was lost.
pub fn draw(
    gpu: &Gpu,
    compositor: &mut Compositor,
    content: Content,
    size: (u32, u32),
) -> Result<Vec<f32>, String> {
    draw_covered(
        gpu,
        compositor,
        content,
        &Lens::default(),
        (None, None),
        size,
    )
}

pub fn draw_covered(
    gpu: &Gpu,
    compositor: &mut Compositor,
    content: Content,
    lens: &Lens,
    (overlay, layer): (Option<&Overlay>, Option<&Layer>),
    (width, height): (u32, u32),
) -> Result<Vec<f32>, String> {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let row = (width * 16).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: row as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let prepared = compositor.prepare(gpu, content);
    if let Some(problem) = gpu.problem() {
        return Err(problem);
    }
    let picture = prepared.unwrap();
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let view = target.create_view(&Default::default());
    let layer = layer.map(|layer| compositor.prepare_layer(layer));
    let overlay = overlay.map(|overlay| compositor.prepare_overlay(overlay));
    let size_drawn = (width, height);
    compositor.draw(
        &mut encoder,
        &view,
        size_drawn,
        Some((&picture, lens)),
        overlay.as_ref(),
        layer.as_ref(),
    );
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        size,
    );
    gpu.queue.submit([encoder.finish()]);
    drop(picture);
    let (send, mapped) = channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            send.send(result).unwrap()
        });
    gpu.finish();
    mapped.recv().unwrap().unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap();
    let rows = data.chunks(row as usize);
    Ok(rows
        .flat_map(|r| {
            bytemuck::cast_slice(&r[..width as usize * 16])
                .iter()
                .copied()
        })
        .collect())
}

/// Every stored value of a picture in normal memory: brightness first, then both colours. Their
/// place in memory differs between decoders, but the values may not.
pub fn values(frame: &Frame) -> Vec<u16> {
    let Pixels::Memory(planes) = frame.pixels() else {
        panic!("the picture is still on the GPU");
    };
    let bytes = frame.layout.bytes as usize;
    let read = |plane: &Plane, first: usize, step: usize| -> Vec<u16> {
        let row = plane.width as usize * step * bytes;
        let rows = plane.data.chunks(plane.stride as usize);
        rows.flat_map(|r| r[..row].chunks(bytes).skip(first).step_by(step))
            .map(|v| match v {
                [low, high] => u16::from_le_bytes([*low, *high]) >> frame.layout.shift,
                _ => v[0] as u16,
            })
            .collect()
    };
    match frame.layout.chroma {
        Chroma::Together => {
            let (light, color) = (&planes[0], &planes[1]);
            [read(light, 0, 1), read(color, 0, 2), read(color, 1, 2)].concat()
        }
        _ => planes.iter().flat_map(|plane| read(plane, 0, 1)).collect(),
    }
}

/// Compares the first frames with software decoding. The decoded values must be equal. Drawing
/// straight from the decoder must equal drawing a copy, and come close to software. Returns the
/// decoder used, or why the GPU was lost.
pub fn compare(
    gpu: &Gpu,
    device: Option<GpuDevice>,
    recipe: &Recipe,
    frames: usize,
) -> Result<&'static str, String> {
    let mut tested = Player::open(recipe, Decoding::Hardware(device.clone()));
    let mut reference = Player::open(recipe, Decoding::Software);
    let mut compositor = Compositor::new(gpu, FORMAT);
    let mut copied = Player::open(recipe, Decoding::Hardware(device.clone()));
    let (mut largest, mut total, mut count) = (0f32, 0f64, 0u64);
    for number in 0..frames {
        let (a, b) = (tested.next().unwrap(), reference.next().unwrap());
        assert_eq!(a.time, b.time, "frame {number}");
        // The GPU may be lost at any point. Then nothing it returned counts.
        let copy = copied.next().unwrap().into_memory();
        if let Some(problem) = gpu.problem() {
            return Err(problem);
        }
        let copy = copy.unwrap();
        let is_same = values(&copy) == values(&b);
        assert!(is_same, "frame {number} was decoded differently");
        // In steps of 8-bit video.
        let step = 1.0 / 256.0;
        let a = draw_frame(gpu, &mut compositor, a)?;
        let copy = draw_frame(gpu, &mut compositor, copy)?;
        assert!(a == copy, "frame {number} was not taken over correctly");
        let b = draw_frame(gpu, &mut compositor, b)?;
        assert!(b.iter().any(|v| *v != b[0]), "the picture is empty");
        for (x, y) in a.iter().zip(&b) {
            let difference = (x - y).abs() / step;
            largest = largest.max(difference);
            total += difference as f64;
        }
        count += a.len() as u64;
    }
    let average = total / count as f64;
    println!(
        "{}: {} on {}, {frames} frames, decoded the same, drawn with a largest difference of \
         {largest:.3} and an average of {average:.6} steps of 8-bit video",
        recipe.name,
        tested.decoder.name(),
        gpu.name(),
    );
    for failure in tested.decoder.failures() {
        println!("  gave up {failure}");
    }
    // Hardware stores 10 bits at the top of 16 and software at the bottom, where the GPU rounds
    // more when it blends neighbouring colour samples. The error stays below one step of 10 bits.
    assert!(largest < 0.5 && average < 0.01, "drawn differently");
    Ok(tested.decoder.name())
}
