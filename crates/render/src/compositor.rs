// Copyright © 2026 StackBase Inc. All rights reserved.

//! Turns decoded pictures into red, green and blue, and fits them into a target.

use medium_images::Image;
use medium_media::{Chroma, Frame, Layout, Pixels, Plane};
use wgpu::{TextureAspect, TextureFormat};

use crate::Layer;
use crate::color;
use crate::gpu::{Gpu, import};

/// What can be shown.
pub enum Content {
    Video(Frame),
    Image(Image),
}

const IMAGE_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    video: wgpu::RenderPipeline,
    image: wgpu::RenderPipeline,
    /// Draws an image over what is there.
    layer: wgpu::RenderPipeline,
    /// Draws an image into a smaller version of itself.
    reduce: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Textures for pictures that arrive in normal memory, reused while the size stays the same.
    uploads: Vec<wgpu::Texture>,
    /// The same for images.
    uploaded_image: Option<wgpu::Texture>,
    /// Images need no parameters.
    no_params: wgpu::Buffer,
}

/// A picture ready to draw.
pub struct Picture {
    bind: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    shape: Shape,
    /// Kept while the GPU may still read it.
    frame: Option<Frame>,
    queue: wgpu::Queue,
}

/// The size of a picture, and how it may be shown.
struct Shape {
    width: f64,
    height: f64,
    /// Small images are not enlarged, because that only makes them blurry.
    can_grow: bool,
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
        let pipeline = |entry, target: TextureFormat, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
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
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let video = pipeline("video", target, None);
        let image = pipeline("image", target, None);
        let layer = pipeline("image", target, over);
        let reduce = pipeline("image", IMAGE_FORMAT, None);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Self {
            queue: gpu.queue.clone(),
            no_params: params_buffer(&device),
            device,
            video,
            image,
            layer,
            reduce,
            layout,
            sampler,
            uploads: Vec::new(),
            uploaded_image: None,
        }
    }

    /// Makes something drawable. If it is in normal memory, it replaces the one before it.
    pub fn prepare(&mut self, gpu: &Gpu, content: Content) -> Result<Picture, String> {
        match content {
            Content::Video(frame) => {
                self.uploaded_image = None;
                self.prepare_video(gpu, frame)
            }
            Content::Image(image) => {
                self.uploads.clear();
                Ok(self.prepare_image(image))
            }
        }
    }

    fn prepare_video(&mut self, gpu: &Gpu, frame: Frame) -> Result<Picture, String> {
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
        let buffer = params_buffer(&self.device);
        self.queue
            .write_buffer(&buffer, 0, bytemuck::bytes_of(&params));
        Ok(Picture {
            bind: self.bind(&buffer, &views),
            pipeline: self.video.clone(),
            shape: Shape {
                width: layout.width as f64 * layout.pixel_shape,
                height: layout.height as f64,
                can_grow: true,
            },
            frame: is_shared.then_some(frame),
            queue: self.queue.clone(),
        })
    }

    fn prepare_image(&mut self, image: Image) -> Picture {
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let reusable = self.uploaded_image.take().filter(|t| t.size() == size);
        let texture = reusable.unwrap_or_else(|| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("image"),
                size,
                // Each level has half the size of the one before. Without them, pictures larger
                // than the window would flicker and look jagged.
                mip_level_count: size.max_mips(wgpu::TextureDimension::D2),
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: IMAGE_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        });
        let rows = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(image.width * 4),
            rows_per_image: None,
        };
        self.queue
            .write_texture(texture.as_image_copy(), &image.pixels, rows, size);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let level = |level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        for smaller in 1..texture.mip_level_count() {
            let mut pass = begin(&mut encoder, &level(smaller));
            pass.set_pipeline(&self.reduce);
            pass.set_bind_group(0, &self.bind(&self.no_params, &[level(smaller - 1)]), &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        let view = texture.create_view(&Default::default());
        self.uploaded_image = Some(texture);
        Picture {
            bind: self.bind(&self.no_params, &[view]),
            pipeline: self.image.clone(),
            shape: Shape {
                width: image.width as f64,
                height: image.height as f64,
                can_grow: false,
            },
            frame: None,
            queue: self.queue.clone(),
        }
    }

    /// Makes a layer drawable.
    pub fn prepare_layer(&self, layer: &Layer) -> wgpu::BindGroup {
        let view = layer.create_view(&Default::default());
        self.bind(&self.no_params, &[view])
    }

    /// Missing textures repeat the last one, and the shader ignores them.
    fn bind(&self, params: &wgpu::Buffer, views: &[wgpu::TextureView]) -> wgpu::BindGroup {
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let view = |i: usize| {
            let view = &views[i.min(views.len() - 1)];
            entry(1 + i as u32, wgpu::BindingResource::TextureView(view))
        };
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                entry(0, params.as_entire_binding()),
                view(0),
                view(1),
                view(2),
                entry(4, wgpu::BindingResource::Sampler(&self.sampler)),
            ],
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

    /// Fills the target: the picture as large as fits, black around it, and the layer over both.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        picture: Option<&Picture>,
        layer: Option<&wgpu::BindGroup>,
    ) {
        let mut pass = begin(encoder, target);
        if let Some(picture) = picture {
            let [x, y, width, height] = fit(&picture.shape, size);
            pass.set_viewport(x, y, width, height, 0.0, 1.0);
            pass.set_pipeline(&picture.pipeline);
            pass.set_bind_group(0, &picture.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some(layer) = layer {
            pass.set_viewport(0.0, 0.0, size.0 as f32, size.1 as f32, 0.0, 1.0);
            pass.set_pipeline(&self.layer);
            pass.set_bind_group(0, layer, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// Starts drawing on black.
fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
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
    })
}

fn params_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("params"),
        size: size_of::<Params>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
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
fn fit(shape: &Shape, (width, height): (u32, u32)) -> [f32; 4] {
    let (width, height) = (width as f64, height as f64);
    let scale = (width / shape.width).min(height / shape.height);
    let scale = if shape.can_grow {
        scale
    } else {
        scale.min(1.0)
    };
    let side = |length: f64, most: f64| (length * scale).round().clamp(1.0, most);
    let (w, h) = (side(shape.width, width), side(shape.height, height));
    [(width - w) / 2.0, (height - h) / 2.0, w, h].map(|v| v.floor() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_shape() {
        let shape = |width, height, can_grow| Shape {
            width,
            height,
            can_grow,
        };
        let video = shape(1920.0, 1080.0, true);
        assert_eq!(fit(&video, (1280, 720)), [0.0, 0.0, 1280.0, 720.0]);
        assert_eq!(fit(&video, (1000, 720)), [0.0, 78.0, 1000.0, 563.0]);
        assert_eq!(fit(&video, (1920, 600)), [426.0, 0.0, 1067.0, 600.0]);
        assert_eq!(fit(&video, (3840, 2160)), [0.0, 0.0, 3840.0, 2160.0]);
        // DVD video stores wide pictures in narrow pixels.
        let dvd = shape(720.0 * 64.0 / 45.0, 576.0, true);
        assert_eq!(fit(&dvd, (1024, 576)), [0.0, 0.0, 1024.0, 576.0]);
        // A one pixel window must not panic.
        assert_eq!(fit(&video, (1, 1)), [0.0, 0.0, 1.0, 1.0]);
        let icon = shape(100.0, 50.0, false);
        assert_eq!(fit(&icon, (200, 200)), [50.0, 75.0, 100.0, 50.0]);
        assert_eq!(fit(&icon, (50, 200)), [0.0, 87.0, 50.0, 25.0]);
    }
}
