// Copyright © 2026 StackBase Inc. All rights reserved.
//
// Phase 0 prototype, throwaway. Question: can FFmpeg decode on the GPU with our own wgpu device,
// and can we draw the result without the frame ever passing through the CPU?
//
//   hw-decode verify FILE     compares GPU frames with software decoding, value by value
//   hw-decode play FILE       plays in a window, then reports dropped frames, CPU and memory
//   add --low-power           use the integrated GPU
//   add --simultaneous        allocate frames that may be read while used as a reference

use std::collections::VecDeque;
use std::ffi::{CString, c_void};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Instant;

use wgpu::hal::api::Dx12;
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Fence, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010};
use windows::core::Interface;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

#[allow(warnings, clippy::all)]
mod ff {
    include!(concat!(env!("OUT_DIR"), "/ff.rs"));
}

const AVERROR_EAGAIN: i32 = -11;
const SIMULTANEOUS_ACCESS: i32 = 0x20; // D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS

fn check(code: i32, what: &str) -> i32 {
    if code < 0 {
        let mut text = [0i8; 128];
        unsafe { ff::av_strerror(code, text.as_mut_ptr(), text.len()) };
        let text = unsafe { std::ffi::CStr::from_ptr(text.as_ptr()) };
        panic!("{what}: {}", text.to_string_lossy());
    }
    code
}

// ---------------------------------------------------------------- decoding

struct Frame(*mut ff::AVFrame);
unsafe impl Send for Frame {}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.0) };
    }
}
impl Frame {
    fn raw(&self) -> &ff::AVFrame {
        unsafe { &*self.0 }
    }
}

struct Decoder {
    format: *mut ff::AVFormatContext,
    codec: *mut ff::AVCodecContext,
    packet: *mut ff::AVPacket,
    stream: i32,
    time_base: f64,
    draining: bool,
}
unsafe impl Send for Decoder {}

unsafe extern "C" fn pick_d3d12(
    _: *mut ff::AVCodecContext,
    mut list: *const ff::AVPixelFormat,
) -> ff::AVPixelFormat {
    unsafe {
        while *list != ff::AVPixelFormat_AV_PIX_FMT_NONE {
            if *list == ff::AVPixelFormat_AV_PIX_FMT_D3D12 {
                return *list;
            }
            list = list.add(1);
        }
    }
    ff::AVPixelFormat_AV_PIX_FMT_NONE // refuse silent software fallback
}

impl Decoder {
    fn open(path: &str, hardware: Option<(ID3D12Device, bool)>) -> Self {
        unsafe {
            let mut format = std::ptr::null_mut();
            let url = CString::new(path).unwrap();
            let (null, nulls) = (std::ptr::null(), std::ptr::null_mut());
            check(ff::avformat_open_input(&mut format, url.as_ptr(), null, nulls), "open file");
            check(ff::avformat_find_stream_info(format, std::ptr::null_mut()), "read streams");
            let video = ff::AVMediaType_AVMEDIA_TYPE_VIDEO;
            let index = check(
                ff::av_find_best_stream(format, video, -1, -1, std::ptr::null_mut(), 0),
                "find video",
            );
            let stream = &**(*format).streams.add(index as usize);
            let id = (*stream.codecpar).codec_id;
            // FFmpeg's own AV1 decoder is the hardware one; the default is a software library.
            let by_name = hardware.is_some() && id == ff::AVCodecID_AV_CODEC_ID_AV1;
            let decoder = if by_name {
                ff::avcodec_find_decoder_by_name(c"av1".as_ptr())
            } else {
                ff::avcodec_find_decoder(id)
            };
            assert!(!decoder.is_null(), "no decoder for this codec");
            let codec = ff::avcodec_alloc_context3(decoder);
            check(ff::avcodec_parameters_to_context(codec, stream.codecpar), "codec parameters");
            if let Some((device, simultaneous)) = hardware {
                let mut ctx = ff::av_hwdevice_ctx_alloc(ff::AVHWDeviceType_AV_HWDEVICE_TYPE_D3D12VA);
                assert!(!ctx.is_null(), "FFmpeg was built without D3D12VA");
                let base = (*ctx).data as *mut ff::AVHWDeviceContext;
                let d3d = &mut *((*base).hwctx as *mut ff::AVD3D12VADeviceContext);
                d3d.device = device.into_raw(); // FFmpeg releases this reference
                if simultaneous {
                    d3d.resource_flags = SIMULTANEOUS_ACCESS;
                }
                check(ff::av_hwdevice_ctx_init(ctx), "share our GPU device with FFmpeg");
                (*codec).hw_device_ctx = ff::av_buffer_ref(ctx);
                ff::av_buffer_unref(&mut ctx);
                (*codec).get_format = Some(pick_d3d12);
                (*codec).extra_hw_frames = 8; // 4 in the channel, 3 waiting, 1 on screen
            } else {
                (*codec).thread_count = 0;
            }
            check(ff::avcodec_open2(codec, decoder, std::ptr::null_mut()), "open decoder");
            let tb = stream.time_base;
            Self {
                format,
                codec,
                packet: ff::av_packet_alloc(),
                stream: index,
                time_base: tb.num as f64 / tb.den as f64,
                draining: false,
            }
        }
    }

    fn next(&mut self) -> Option<Frame> {
        unsafe {
            let frame = Frame(ff::av_frame_alloc());
            loop {
                match ff::avcodec_receive_frame(self.codec, frame.0) {
                    0 => return Some(frame),
                    AVERROR_EAGAIN if !self.draining => {}
                    e if self.draining && e < 0 => return None,
                    e => {
                        check(e, "decode");
                    }
                }
                while !self.draining {
                    if ff::av_read_frame(self.format, self.packet) < 0 {
                        self.draining = true;
                        ff::avcodec_send_packet(self.codec, std::ptr::null());
                        break;
                    }
                    let ours = (*self.packet).stream_index == self.stream;
                    if ours {
                        check(ff::avcodec_send_packet(self.codec, self.packet), "send packet");
                    }
                    ff::av_packet_unref(self.packet);
                    if ours {
                        break;
                    }
                }
            }
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            ff::av_packet_free(&mut self.packet);
            ff::avcodec_free_context(&mut self.codec);
            ff::avformat_close_input(&mut self.format);
        }
    }
}

// ---------------------------------------------------------------- drawing

const SHADER: &str = r#"
struct Params { crop: vec2f, max_code: f32, bits: f32 }
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var luma: texture_2d<f32>;
@group(0) @binding(2) var chroma: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let q = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4f(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, 0.0, 1.0), q);
}

// Limited range BT.709 to RGB. p.max_code turns a stored value into its original code number.
@fragment fn show(v: V) -> @location(0) vec4f {
    let uv = v.uv * p.crop;
    let k = p.max_code / exp2(p.bits - 8.0);
    let y = (textureSample(luma, smp, uv).r * k - 16.0) / 219.0;
    let c = (textureSample(chroma, smp, uv).rg * k - 128.0) / 224.0;
    let rgb = vec3f(y + 1.5748 * c.y, y - 0.1873 * c.x - 0.4681 * c.y, y + 1.8556 * c.x);
    return vec4f(rgb, 1.0);
}

// The untouched code numbers, for comparison.
@fragment fn raw(v: V) -> @location(0) vec4f {
    let at = vec2i(v.pos.xy);
    let y = textureLoad(luma, at, 0).r;
    let c = textureLoad(chroma, at / 2, 0).rg;
    return vec4f(vec3f(y, c) * p.max_code / exp2(p.bits), 1.0);
}
"#;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
}

/// A decoded frame that wgpu can draw. Keeps the FFmpeg frame alive so its memory isn't reused.
struct Picture {
    bind: wgpu::BindGroup,
    frame: Option<Frame>,
    width: u32,
    height: u32,
    bits: f32,
}

impl Gpu {
    fn open(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>, low: bool) -> (Self, wgpu::Adapter) {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: if low {
                wgpu::PowerPreference::LowPower
            } else {
                wgpu::PowerPreference::HighPerformance
            },
            compatible_surface: surface,
            ..Default::default()
        }))
        .expect("adapter");
        println!("gpu              {}", adapter.get_info().name);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TEXTURE_FORMAT_NV12
                | wgpu::Features::TEXTURE_FORMAT_P010
                | wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .expect("device");
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1),
                texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let gpu = Self {
            pipeline_layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            }),
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            }),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            layout,
            device,
            queue,
        };
        (gpu, adapter)
    }

    fn d3d12(&self) -> ID3D12Device {
        unsafe { self.device.as_hal::<Dx12>() }.expect("DX12").raw_device().clone()
    }

    fn pipeline(&self, entry: &str, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// Wraps the decoder's own texture. No pixel data moves here.
    fn import(&self, frame: Frame) -> Picture {
        let raw = frame.raw();
        assert_eq!(raw.format, ff::AVPixelFormat_AV_PIX_FMT_D3D12, "frame is not on the GPU");
        let d3d = unsafe { &*(raw.data[0] as *const ff::AVD3D12VAFrame) };
        let resource_ptr = d3d.texture as *mut c_void;
        let fence_ptr = d3d.sync_ctx.fence as *mut c_void;
        let resource = unsafe { ID3D12Resource::from_raw_borrowed(&resource_ptr) }.unwrap().clone();
        let fence = unsafe { ID3D12Fence::from_raw_borrowed(&fence_ptr) }.unwrap().clone();
        let desc = unsafe { resource.GetDesc() };
        let (format, planes, bits, max_code) = match desc.Format {
            DXGI_FORMAT_NV12 => (
                wgpu::TextureFormat::NV12,
                [wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm],
                8.0f32, 255.0f32,
            ),
            // 10 bits stored in the top of 16.
            DXGI_FORMAT_P010 => (
                wgpu::TextureFormat::P010,
                [wgpu::TextureFormat::R16Unorm, wgpu::TextureFormat::Rg16Unorm],
                10.0, 65535.0 / 64.0,
            ),
            other => panic!("unexpected texture format {other:?}"),
        };
        let size = wgpu::Extent3d {
            width: desc.Width as u32,
            height: desc.Height,
            depth_or_array_layers: desc.DepthOrArraySize as u32,
        };
        let texture = unsafe {
            // The GPU waits for the decoder; the CPU doesn't.
            self.queue
                .as_hal::<Dx12>()
                .expect("DX12")
                .add_wait_fence(fence, d3d.sync_ctx.fence_value);
            let hal = wgpu::hal::dx12::Device::texture_from_raw(
                resource, format, wgpu::TextureDimension::D2, size, 1, 1,
            );
            // FFmpeg leaves frames in COMMON. D3D12 promotes that to a shader-readable state on
            // use and returns it to COMMON after the submit, so wgpu must not add barriers. We
            // get that by declaring the texture as already readable.
            self.device.create_texture_from_hal::<Dx12>(
                hal,
                &wgpu::TextureDescriptor {
                    label: Some("decoded frame"),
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
        let view = |aspect, format| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                aspect,
                format: Some(format),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: d3d.subresource_index as u32,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        let (width, height) = (raw.width as u32, raw.height as u32);
        let params = [
            width as f32 / size.width as f32, height as f32 / size.height as f32, max_code, bits,
        ];
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&params));
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view(
                        wgpu::TextureAspect::Plane0, planes[0],
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view(
                        wgpu::TextureAspect::Plane1, planes[1],
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Picture { bind, frame: Some(frame), width, height, bits }
    }

    /// Returns the frame to FFmpeg once the GPU has finished drawing it.
    fn release(&self, mut picture: Picture) {
        let frame = picture.frame.take();
        self.queue.on_submitted_work_done(move || drop(frame));
    }

    fn draw(&self, view: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline, picture: &Picture) -> wgpu::CommandEncoder {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &picture.bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        encoder
    }
}

fn instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    desc.backends = wgpu::Backends::DX12;
    wgpu::Instance::new(desc)
}

// ---------------------------------------------------------------- verify

fn verify(path: &str, low: bool, simultaneous: bool) -> bool {
    let (gpu, _) = Gpu::open(&instance(), None, low);
    let mut hardware = Decoder::open(path, Some((gpu.d3d12(), simultaneous)));
    let mut software = Decoder::open(path, None);
    let format = wgpu::TextureFormat::Rgba16Float;
    let pipeline = gpu.pipeline("raw", format);
    let (mut compared, mut wrong, mut worst, mut index) = (0u64, 0u64, 0i32, 0);

    // Read back every eighth frame, so frames in between are reused as references normally.
    while let Some(hw) = hardware.next() {
        let sw = software.next().expect("software decoder ended early");
        assert_eq!(hw.raw().pts, sw.raw().pts, "frame order differs");
        let picture = gpu.import(hw);
        let (w, h) = (picture.width, picture.height);
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        index += 1;
        if index % 8 != 1 || index > 120 {
            // Still draw it, so skipped frames exercise the import path too.
            let small = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: 16, height: 16, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let encoder = gpu.draw(&small.create_view(&Default::default()), &pipeline, &picture);
            gpu.queue.submit([encoder.finish()]);
            gpu.release(picture);
            if index > 120 {
                break;
            }
            continue;
        }
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let stride = (w * 8).next_multiple_of(256);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.draw(&target.create_view(&Default::default()), &pipeline, &picture);
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            size,
        );
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let data = buffer.slice(..).get_mapped_range().expect("mapped");
        let codes = picture.bits.exp2();
        let deep = picture.bits > 8.0;
        let sw = sw.raw();
        let expected = |plane: usize, x: usize, y: usize| unsafe {
            let row = sw.data[plane].offset(y as isize * sw.linesize[plane] as isize);
            if deep { *(row as *const u16).add(x) as i32 } else { *row.add(x) as i32 }
        };
        for y in 0..h as usize {
            let row = &data[y * stride as usize..][..w as usize * 8];
            for (x, px) in bytemuck::cast_slice::<u8, [half::f16; 4]>(row).iter().enumerate() {
                let want = [expected(0, x, y), expected(1, x / 2, y / 2), expected(2, x / 2, y / 2)];
                for (got, want) in px.iter().zip(want) {
                    let diff = ((got.to_f32() * codes).round() as i32 - want).abs();
                    compared += 1;
                    wrong += u64::from(diff != 0);
                    worst = worst.max(diff);
                }
            }
        }
        drop(data);
        gpu.release(picture);
    }
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let ok = compared > 0 && wrong == 0;
    println!(
        "{} {} million values compared, {wrong} differ, largest difference {worst}",
        if ok { "PASS" } else { "FAIL" }, compared / 1_000_000
    );
    ok
}

// ---------------------------------------------------------------- play

/// CPU seconds used so far, and working set in MB.
fn process_usage() -> (f64, f64) {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::{ProcessStatus::*, Threading::*};
    unsafe {
        let me = GetCurrentProcess();
        let (mut a, mut b, mut kernel, mut user) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
        GetProcessTimes(me, &mut a, &mut b, &mut kernel, &mut user).expect("times");
        let secs = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
        let mut mem = PROCESS_MEMORY_COUNTERS::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        GetProcessMemoryInfo(me, &mut mem, size).expect("memory");
        (secs(kernel) + secs(user), mem.WorkingSetSize as f64 / 1e6)
    }
}

struct Player {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    pipeline: wgpu::RenderPipeline,
    frames: Receiver<(f64, Frame)>,
    decoding: Option<std::thread::JoinHandle<()>>,
    waiting: VecDeque<(f64, Frame)>,
    ended: bool,
    current: Option<Picture>,
    clock: Option<(Instant, f64)>, // wall time and pts of the first frame
    cpu_at_start: f64,
    peak_mb: f64,
    first_shown: bool,
    shown: u32,
    dropped: u32,
    starved: u32,
}

struct App {
    start: Instant,
    path: String,
    low: bool,
    simultaneous: bool,
    player: Option<Player>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.player.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Medium prototype: hardware decoding")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(el.create_window(attrs).expect("window"));
        let instance = instance();
        let surface = instance.create_surface(window.clone()).expect("surface");
        let (gpu, adapter) = Gpu::open(&instance, Some(&surface), self.low);
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("config");
        config.format = config.format.remove_srgb_suffix();
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&gpu.device, &config);
        let mut decoder = Decoder::open(&self.path, Some((gpu.d3d12(), self.simultaneous)));
        let (send, frames) = sync_channel(4);
        let decoding = std::thread::spawn(move || {
            while let Some(frame) = decoder.next() {
                let time = frame.raw().pts as f64 * decoder.time_base;
                if send.send((time, frame)).is_err() {
                    break;
                }
            }
        });
        let pipeline = gpu.pipeline("show", config.format);
        window.request_redraw();
        self.player = Some(Player {
            window, surface, config, gpu, pipeline, frames,
            decoding: Some(decoding),
            first_shown: false,
            waiting: VecDeque::new(),
            ended: false,
            current: None,
            clock: None,
            cpu_at_start: 0.0,
            peak_mb: 0.0,
            shown: 0,
            dropped: 0,
            starved: 0,
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(p) = self.player.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => {
                p.close();
                el.exit();
            }
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                (p.config.width, p.config.height) = (s.width, s.height);
                p.surface.configure(&p.gpu.device, &p.config);
            }
            WindowEvent::RedrawRequested => {
                if p.redraw(self.start) {
                    p.window.request_redraw();
                } else {
                    p.report();
                    p.close();
                    el.exit();
                }
            }
            _ => {}
        }
    }
}

impl Player {
    /// Shows the newest frame that is due. Returns false at the end of the file.
    fn redraw(&mut self, start: Instant) -> bool {
        while self.waiting.len() < 3 {
            match self.frames.try_recv() {
                Ok(f) => self.waiting.push_back(f),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.ended = true;
                    break;
                }
            }
        }
        let now = match self.clock {
            Some((at, pts)) => pts + at.elapsed().as_secs_f64(),
            None => self.waiting.front().map_or(f64::MIN, |f| f.0),
        };
        let mut due = None;
        while self.waiting.front().is_some_and(|f| f.0 <= now) {
            if due.replace(self.waiting.pop_front().unwrap()).is_some() {
                self.dropped += 1;
            }
        }
        if let Some((pts, frame)) = due {
            if self.clock.is_none() {
                self.clock = Some((Instant::now(), pts));
                self.cpu_at_start = process_usage().0;
            }
            self.shown += 1;
            if let Some(old) = self.current.replace(self.gpu.import(frame)) {
                self.gpu.release(old);
            }
        } else if self.ended && self.waiting.is_empty() {
            return false;
        } else if self.waiting.is_empty() && self.clock.is_some() {
            self.starved += 1;
        }
        if self.shown % 30 == 0 {
            self.peak_mb = self.peak_mb.max(process_usage().1);
        }
        use wgpu::CurrentSurfaceTexture as T;
        let target = match self.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => t,
            T::Outdated | T::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                return true;
            }
            _ => return true,
        };
        if let Some(picture) = &self.current {
            let view = target.texture.create_view(&Default::default());
            let encoder = self.gpu.draw(&view, &self.pipeline, picture);
            self.gpu.queue.submit([encoder.finish()]);
        }
        self.gpu.queue.present(target);
        if self.shown > 0 && !self.first_shown {
            self.first_shown = true;
            println!("first frame      {:.0} ms after start", start.elapsed().as_secs_f64() * 1e3);
        }
        true
    }

    /// Order matters: let the GPU finish, return every frame, then close the decoder.
    fn close(&mut self) {
        if let Some(picture) = self.current.take() {
            self.gpu.release(picture);
        }
        self.gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        self.waiting.clear();
        self.frames = sync_channel(0).1; // unblocks the decoder thread if it is still sending
        if let Some(thread) = self.decoding.take() {
            thread.join().expect("decoder thread");
        }
    }

    fn report(&self) {
        let Some((at, _)) = self.clock else { return println!("nothing was shown") };
        let wall = at.elapsed().as_secs_f64();
        let cpu = process_usage().0 - self.cpu_at_start;
        let cores = std::thread::available_parallelism().unwrap().get() as f64;
        println!("shown            {} frames in {wall:.1} s", self.shown);
        println!("dropped          {}", self.dropped);
        println!("queue empty      {} refreshes", self.starved);
        println!(
            "cpu              {:.1}% of the machine, {:.0}% of one core",
            cpu / wall / cores * 100.0, cpu / wall * 100.0
        );
        println!("memory           {:.0} MB peak working set", self.peak_mb);
    }
}

fn main() {
    env_logger::init();
    let start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let (low, simultaneous) = (flag("--low-power"), flag("--simultaneous"));
    let [mode, path, ..] = &args[..] else { panic!("usage: hw-decode verify|play FILE") };
    match mode.as_str() {
        "verify" => {
            if !verify(path, low, simultaneous) {
                std::process::exit(1);
            }
        }
        "play" => {
            let mut app = App { start, path: path.clone(), low, simultaneous, player: None };
            EventLoop::new().expect("event loop").run_app(&mut app).expect("run");
        }
        _ => panic!("unknown mode {mode}"),
    }
}
