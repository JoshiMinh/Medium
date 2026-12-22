// Copyright © 2026 StackBase Inc. All rights reserved.
//
// The decoding half of the Phase 0 prototypes: FFmpeg D3D12VA frames drawn through wgpu.

use std::ffi::{CString, c_void};

use wgpu::hal::api::Dx12;
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Fence, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010};
use windows::core::Interface;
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

pub struct Frame(*mut ff::AVFrame);
unsafe impl Send for Frame {}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.0) };
    }
}
impl Frame {
    pub fn raw(&self) -> &ff::AVFrame {
        unsafe { &*self.0 }
    }
}

pub struct Decoder {
    format: *mut ff::AVFormatContext,
    codec: *mut ff::AVCodecContext,
    packet: *mut ff::AVPacket,
    stream: i32,
    pub time_base: f64,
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
    pub fn open(path: &str, hardware: Option<(ID3D12Device, bool)>) -> Self {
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

    pub fn next(&mut self) -> Option<Frame> {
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

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
}

/// A decoded frame that wgpu can draw. Keeps the FFmpeg frame alive so its memory isn't reused.
pub struct Picture {
    bind: wgpu::BindGroup,
    frame: Option<Frame>,
    pub width: u32,
    pub height: u32,
    pub bits: f32,
}

impl Gpu {
    pub fn open(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>, low: bool) -> (Self, wgpu::Adapter) {
        let adapter = open_one_adapter(instance, low).unwrap_or_else(|| {
            println!("gpu selection    falling back to opening every GPU");
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: if low {
                    wgpu::PowerPreference::LowPower
                } else {
                    wgpu::PowerPreference::HighPerformance
                },
                compatible_surface: surface,
                ..Default::default()
            }))
            .expect("adapter")
        });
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

    pub fn d3d12(&self) -> ID3D12Device {
        unsafe { self.device.as_hal::<Dx12>() }.expect("DX12").raw_device().clone()
    }

    pub fn pipeline(&self, entry: &str, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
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
    pub fn import(&self, frame: Frame) -> Picture {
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
    pub fn release(&self, mut picture: Picture) {
        let frame = picture.frame.take();
        self.queue.on_submitted_work_done(move || drop(frame));
    }

    pub fn draw(&self, view: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline, picture: &Picture) -> wgpu::CommandEncoder {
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

/// Opens the GPU Windows prefers for this use, without starting any other. wgpu's own
/// `request_adapter` opens them all first. Tries the next one if a GPU cannot run DX12.
fn open_one_adapter(instance: &wgpu::Instance, low: bool) -> Option<wgpu::Adapter> {
    use windows::Win32::Graphics::Dxgi::*;
    let preference = if low {
        DXGI_GPU_PREFERENCE_MINIMUM_POWER
    } else {
        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE
    };
    unsafe {
        let hal = instance.as_hal::<Dx12>()?;
        let factory: IDXGIFactory6 = hal.raw_factory4().cast().ok()?;
        (0..)
            .map_while(|i| factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, preference).ok())
            .filter_map(|adapter| adapter.GetDesc1().ok())
            .filter(|desc| desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .find_map(|desc| hal.enumerate_adapters_by_luid(Some(desc.AdapterLuid)).pop())
            .map(|exposed| instance.create_adapter_from_hal(exposed))
    }
}

pub fn instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    desc.backends = wgpu::Backends::DX12;
    shader_store::install(&mut desc);
    // Loads two shaders to check indirect draws, which we never make. On Intel that adds 400 ms
    // to the first start after installing.
    desc.flags.remove(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL);
    wgpu::Instance::new(desc)
}

/// CPU seconds used so far, and working set in MB.
pub fn process_usage() -> (f64, f64) {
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
