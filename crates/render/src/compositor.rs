// Copyright © 2026 StackBase Inc. All rights reserved.

//! Turns decoded pictures into red, green and blue, and fits them into a target.

use medium_media::{Chroma, Frame, Layout, Pixels, Plane};
use wgpu::{TextureAspect, TextureFormat};

use crate::color;
use crate::gpu::{Gpu, import};

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Textures for pictures that arrive in normal memory, reused while the size stays the same.
    uploads: Vec<wgpu::Texture>,
}

/// A picture ready to draw.
pub struct Picture {
    bind: wgpu::BindGroup,
    layout: Layout,
    /// Kept while the GPU may still read it.
    frame: Option<Frame>,
    queue: wgpu::Queue,
}

impl Drop for Picture {
    /// Returns the frame to the decoder once the GPU has finished with it.
    fn drop(&mut self) {
        if let Some(frame) = self.frame.take() {
            self.queue.on_submitted_work_done(move || drop(frame));
        }
    }
}

/// Matches `Params` in the shader.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    rows: [[f32; 4]; 3],
    used: [f32; 2],
    pixel: [f32; 2],
    together: f32,
    unused: [f32; 3],
}

impl Compositor {
    pub fn new(gpu: &Gpu, target: TextureFormat) -> Self {
        let device = gpu.device.clone();
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let params = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("video"),
            entries: &[
                entry(0, params),
                entry(1, texture),
                entry(2, texture),
                entry(3, texture),
                entry(4, sampler),
            ],
        });
        let module = device.create_shader_module(wgpu::include_wgsl!("video.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("video"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("video"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("corners"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("video"),
                compilation_options: Default::default(),
                targets: &[Some(target.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            queue: gpu.queue.clone(),
            device,
            pipeline,
            layout,
            sampler,
            uploads: Vec::new(),
        }
    }

    /// Makes a frame drawable. A frame in normal memory replaces the one before it.
    pub fn prepare(&mut self, gpu: &Gpu, frame: Frame) -> Result<Picture, String> {
        let layout = frame.layout;
        let (views, size, is_shared) = match frame.pixels() {
            Pixels::Gpu(texture) => {
                let (texture, layer) = import(gpu, texture)?;
                let formats = plane_formats(&layout);
                let view = |aspect, format| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        aspect,
                        format: Some(format),
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                };
                let views = vec![
                    view(TextureAspect::Plane0, formats[0]),
                    view(TextureAspect::Plane1, formats[1]),
                ];
                (views, texture.size(), true)
            }
            Pixels::Memory(planes) => {
                self.upload(&layout, &planes)?;
                let views = self
                    .uploads
                    .iter()
                    .map(|t| t.create_view(&Default::default()));
                (views.collect(), self.uploads[0].size(), false)
            }
        };
        let size = [size.width as f32, size.height as f32];
        let params = Params {
            rows: color::rows(&layout),
            used: [
                layout.width as f32 / size[0],
                layout.height as f32 / size[1],
            ],
            pixel: [1.0 / size[0], 1.0 / size[1]],
            together: (layout.chroma == Chroma::Together) as u32 as f32,
            unused: [0.0; 3],
        };
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("video"),
            size: size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&buffer, 0, bytemuck::bytes_of(&params));
        // Missing planes repeat the last one, and the shader ignores them.
        let view = |i: usize| wgpu::BindGroupEntry {
            binding: 1 + i as u32,
            resource: wgpu::BindingResource::TextureView(&views[i.min(views.len() - 1)]),
        };
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("video"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                view(0),
                view(1),
                view(2),
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Ok(Picture {
            bind,
            layout,
            frame: is_shared.then_some(frame),
            queue: self.queue.clone(),
        })
    }

    fn upload(&mut self, layout: &Layout, planes: &[Plane]) -> Result<(), String> {
        let largest = self.device.limits().max_texture_dimension_2d;
        if layout.width > largest || layout.height > largest {
            return Err(format!("the picture is larger than {largest} pixels"));
        }
        if layout.bytes == 2
            && !self
                .device
                .features()
                .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
        {
            return Err("this GPU can't draw more than 8 bits per colour".into());
        }
        let formats = plane_formats(layout);
        let wanted = |plane: &Plane, i: usize| {
            let size = wgpu::Extent3d {
                width: plane.width,
                height: plane.height,
                depth_or_array_layers: 1,
            };
            (size, formats[i])
        };
        let fits = self.uploads.len() == planes.len()
            && self
                .uploads
                .iter()
                .zip(planes)
                .enumerate()
                .all(|(i, (texture, plane))| {
                    (texture.size(), texture.format()) == wanted(plane, i)
                });
        if !fits {
            let create = |(i, plane)| {
                let (size, format) = wanted(plane, i);
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("uploaded picture"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            };
            self.uploads = planes.iter().enumerate().map(create).collect();
        }
        for (texture, plane) in self.uploads.iter().zip(planes) {
            let rows = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(plane.stride),
                rows_per_image: None,
            };
            self.queue
                .write_texture(texture.as_image_copy(), plane.data, rows, texture.size());
        }
        Ok(())
    }

    /// Fills the target: the picture as large as fits, and black around it.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        picture: Option<&Picture>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("video"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if let Some(picture) = picture {
            let [x, y, width, height] = fit(&picture.layout, size);
            pass.set_viewport(x, y, width, height, 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &picture.bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn plane_formats(layout: &Layout) -> [TextureFormat; 3] {
    let (one, two) = if layout.bytes == 1 {
        (TextureFormat::R8Unorm, TextureFormat::Rg8Unorm)
    } else {
        (TextureFormat::R16Unorm, TextureFormat::Rg16Unorm)
    };
    match layout.chroma {
        Chroma::Together => [one, two, two],
        _ => [one; 3],
    }
}

/// The largest area with the picture's proportions, centred: left, top, width and height.
fn fit(layout: &Layout, (width, height): (u32, u32)) -> [f32; 4] {
    let (width, height) = (width as f64, height as f64);
    let shape = layout.width as f64 * layout.pixel_shape / layout.height as f64;
    let (w, h) = if width / height > shape {
        ((height * shape).round().max(1.0), height)
    } else {
        (width, (width / shape).round().max(1.0))
    };
    [(width - w) / 2.0, (height - h) / 2.0, w, h].map(|v| v.floor() as f32)
}

#[cfg(test)]
mod tests {
    use medium_media::Matrix;

    use super::*;

    #[test]
    fn pictures_keep_their_shape() {
        let layout = Layout {
            width: 1920,
            height: 1080,
            pixel_shape: 1.0,
            depth: 8,
            bytes: 1,
            shift: 0,
            chroma: Chroma::Separate,
            matrix: Matrix::Bt709,
            full_range: false,
        };
        assert_eq!(fit(&layout, (1280, 720)), [0.0, 0.0, 1280.0, 720.0]);
        assert_eq!(fit(&layout, (1000, 720)), [0.0, 78.0, 1000.0, 563.0]);
        assert_eq!(fit(&layout, (1920, 600)), [426.0, 0.0, 1067.0, 600.0]);
        // DVD video stores wide pictures in narrow pixels.
        let dvd = Layout {
            width: 720,
            height: 576,
            pixel_shape: 64.0 / 45.0,
            ..layout
        };
        assert_eq!(fit(&dvd, (1024, 576)), [0.0, 0.0, 1024.0, 576.0]);
        // A one pixel window must not panic.
        assert_eq!(fit(&layout, (1, 1)), [0.0, 0.0, 1.0, 1.0]);
    }
}
