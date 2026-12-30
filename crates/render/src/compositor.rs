// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Turns decoded pictures into red, green and blue, and fits them into a target.

use medium_images::Image;
use medium_media::{Chroma, Frame, Layout, Pixels, Plane, Transfer};
use wgpu::{TextureAspect, TextureFormat};

use crate::Layer;
use crate::color;
use crate::gpu::{Gpu, import};
use crate::lens::{Cut, Lens, Orientation, Room, Shape, half_width};

/// What can be shown.
pub enum Content {
    Video(Frame),
    Image(Image),
}

const IMAGE_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

/// The sides of a texture for overlays are a multiple of this.
const OVERLAY_STEP: u32 = 256;

/// A layer that is ready to be drawn.
pub struct PreparedLayer {
    bind: wgpu::BindGroup,
    size: (u32, u32),
}

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    video: wgpu::RenderPipeline,
    /// The same for HDR, which it maps to SDR. SDR video does not pay for it.
    hdr: wgpu::RenderPipeline,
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
    /// The same for overlays. Moving ones change with every picture, and so does their size, so
    /// this can be larger.
    uploaded_overlay: Option<wgpu::Texture>,
    /// An image that is shown to the right of the picture, to compare the two.
    beside: Option<Picture>,
    /// The parameters of an image that fills the target.
    whole: wgpu::Buffer,
}

/// A picture ready to draw.
pub struct Picture {
    bind: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    shape: Shape,
    orientation: Orientation,
    params: Params,
    buffer: wgpu::Buffer,
    /// Kept while the GPU may still read it.
    frame: Option<Frame>,
    queue: wgpu::Queue,
}

/// Something in normal memory that lies on a part of the picture, such as styled subtitles.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    /// Left, top, width and height, in parts of the picture.
    pub place: [f64; 4],
    /// The size in pixels. In a window of the size it was made for, each is one of the window.
    pub width: u32,
    pub height: u32,
    /// Red, green, blue and opacity of each pixel. The colours are already multiplied by it.
    pub pixels: Vec<u8>,
}

/// An overlay ready to draw.
pub struct PreparedOverlay {
    bind: wgpu::BindGroup,
    place: [f64; 4],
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
    /// 1 for HLG, 0 for PQ. Only HDR reads this and what follows `down`.
    hlg: f32,
    start: [f32; 2],
    across: [f32; 2],
    down: [f32; 2],
    peak: f32,
    wide: f32,
    /// The shader's size is a multiple of 16.
    end: [f32; 2],
}

impl Params {
    /// Everything of an image.
    const WHOLE: Self = Self {
        rows: [[0.0; 4]; 3],
        used: [1.0; 2],
        pixel: [0.0; 2],
        together: 0.0,
        hlg: 0.0,
        start: [0.0; 2],
        across: [1.0, 0.0],
        down: [0.0, 1.0],
        peak: 0.0,
        wide: 0.0,
        end: [0.0; 2],
    };
}

impl Compositor {
    pub fn new(gpu: &Gpu, target: TextureFormat) -> Self {
        let device = gpu.device.clone();
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
        let hdr = pipeline("hdr", target, None);
        let image = pipeline("image", target, None);
        let layer = pipeline("image", target, over);
        let reduce = pipeline("image", IMAGE_FORMAT, None);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let whole = params_buffer(&device);
        gpu.queue
            .write_buffer(&whole, 0, bytemuck::bytes_of(&Params::WHOLE));
        Self {
            queue: gpu.queue.clone(),
            whole,
            device,
            video,
            hdr,
            image,
            layer,
            reduce,
            layout,
            sampler,
            uploads: Vec::new(),
            uploaded_image: None,
            uploaded_overlay: None,
            beside: None,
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
            hlg: (layout.transfer == Transfer::Hlg) as u32 as f32,
            peak: layout.peak,
            wide: layout.wide as u32 as f32,
            ..Params::WHOLE
        };
        let buffer = params_buffer(&self.device);
        let orientation = Orientation::from_exif(layout.orientation);
        let (width, height) = (
            layout.width as f64 * layout.pixel_shape,
            layout.height as f64,
        );
        let (width, height) = match orientation.swaps_sides() {
            true => (height, width),
            false => (width, height),
        };
        Ok(Picture {
            bind: self.bind(&buffer, &views),
            pipeline: match layout.transfer {
                Transfer::Sdr => self.video.clone(),
                Transfer::Pq | Transfer::Hlg => self.hdr.clone(),
            },
            shape: Shape {
                width,
                height,
                can_grow: true,
            },
            orientation,
            params,
            buffer,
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
            pass.set_bind_group(0, &self.bind(&self.whole, &[level(smaller - 1)]), &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        let view = texture.create_view(&Default::default());
        self.uploaded_image = Some(texture);
        let buffer = params_buffer(&self.device);
        Picture {
            bind: self.bind(&buffer, &[view]),
            pipeline: self.image.clone(),
            shape: Shape::image(image.width, image.height),
            orientation: Orientation::NONE,
            params: Params::WHOLE,
            buffer,
            frame: None,
            queue: self.queue.clone(),
        }
    }

    /// Sets the image to show beside the picture, or none.
    pub fn compare(&mut self, image: Option<Image>) {
        // Its texture must not take the place of the one of the picture.
        let kept = self.uploaded_image.take();
        self.beside = image.map(|image| self.prepare_image(image));
        self.uploaded_image = kept;
    }

    /// Draws one picture as the lens shows it, in a part of the target that starts `left` pixels
    /// from its left edge.
    fn draw_picture(
        &self,
        pass: &mut wgpu::RenderPass,
        picture: &Picture,
        lens: &Lens,
        window: (u32, u32),
        left: u32,
    ) -> Room {
        let room = Room {
            shape: picture.shape,
            window,
        };
        let Cut {
            target,
            start,
            across,
            down,
        } = lens.cut(&room, picture.orientation);
        let params = Params {
            start,
            across,
            down,
            ..picture.params
        };
        self.queue
            .write_buffer(&picture.buffer, 0, bytemuck::bytes_of(&params));
        let [x, y, width, height] = target;
        pass.set_viewport(x + left as f32, y, width, height, 0.0, 1.0);
        pass.set_pipeline(&picture.pipeline);
        pass.set_bind_group(0, &picture.bind, &[]);
        pass.draw(0..3, 0..1);
        room
    }

    /// Makes an overlay drawable. It replaces the one before it.
    pub fn prepare_overlay(&mut self, overlay: &Overlay) -> PreparedOverlay {
        let (width, height) = (overlay.width, overlay.height);
        let fits = |t: &wgpu::Texture| t.width() > width && t.height() > height;
        let texture = self.uploaded_overlay.take().filter(fits);
        let texture = texture.unwrap_or_else(|| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("overlay"),
                size: wgpu::Extent3d {
                    width: (width + 1).next_multiple_of(OVERLAY_STEP),
                    height: (height + 1).next_multiple_of(OVERLAY_STEP),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: IMAGE_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        let write = |x, y, pixels: &[u8], width, height| {
            let mut place = texture.as_image_copy();
            place.origin = wgpu::Origin3d { x, y, z: 0 };
            let rows = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            };
            let size = wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            };
            self.queue.write_texture(place, pixels, rows, size);
        };
        write(0, 0, &overlay.pixels, width, height);
        // Nothing of an earlier one may show at the edges while the size of the window changes.
        let nothing = vec![0; (width.max(height) as usize + 1) * 4];
        write(width, 0, &nothing[..height as usize * 4], 1, height);
        write(
            0,
            height,
            &nothing[..(width as usize + 1) * 4],
            width + 1,
            1,
        );
        let params = Params {
            across: [width as f32 / texture.width() as f32, 0.0],
            down: [0.0, height as f32 / texture.height() as f32],
            ..Params::WHOLE
        };
        let buffer = params_buffer(&self.device);
        self.queue
            .write_buffer(&buffer, 0, bytemuck::bytes_of(&params));
        let view = texture.create_view(&Default::default());
        self.uploaded_overlay = Some(texture);
        PreparedOverlay {
            bind: self.bind(&buffer, &[view]),
            place: overlay.place,
        }
    }

    /// Makes a layer drawable.
    pub fn prepare_layer(&self, layer: &Layer) -> PreparedLayer {
        let view = layer.create_view(&Default::default());
        PreparedLayer {
            bind: self.bind(&self.whole, &[view]),
            size: (layer.width(), layer.height()),
        }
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

    /// Fills the target: the picture as the lens shows it, black around it, the overlay on the
    /// picture, and the layer over everything.
    /// The queue must get the encoder before the next call.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        picture: Option<(&Picture, &Lens)>,
        overlay: Option<&PreparedOverlay>,
        layer: Option<&PreparedLayer>,
    ) {
        let mut pass = begin(encoder, target);
        if let Some((picture, lens)) = picture {
            let window = match self.beside {
                Some(_) => (half_width(size.0), size.1),
                None => size,
            };
            let room = self.draw_picture(&mut pass, picture, lens, window, 0);
            if let Some(beside) = &self.beside {
                let left = size.0.saturating_sub(window.0);
                self.draw_picture(&mut pass, beside, lens, window, left);
            } else if let Some(overlay) = overlay {
                let [x, y, width, height] = lens.place(&room, overlay.place);
                pass.set_viewport(x, y, width, height, 0.0, 1.0);
                pass.set_pipeline(&self.layer);
                pass.set_bind_group(0, &overlay.bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        if let Some(layer) = layer {
            // At its own size. While the window changes size, the layer is still the old one for a
            // moment, and stretching it would distort everything on it.
            let (width, height) = layer.size;
            pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
            pass.set_pipeline(&self.layer);
            pass.set_bind_group(0, &layer.bind, &[]);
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
