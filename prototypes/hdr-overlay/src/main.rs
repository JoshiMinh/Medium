// Copyright © 2026 StackBase Inc. All rights reserved.
//
// Phase 0 prototype, throwaway. Question: can Slint draw a transparent interface over an HDR
// surface that we own? The "video" is a generated pattern with known brightness, so the result
// can be checked by reading pixels back rather than by eye.
//
//   hdr-overlay             interactive
//   hdr-overlay --test      runs about 8 seconds, prints a report, exits non-zero on failure
//   hdr-overlay --startup   times each startup stage and exits after the first frame
//   hdr-overlay --shot FILE saves one frame as a PPM image
//   add --low-power         prefer the integrated GPU
//   add --vulkan            use Vulkan instead of DX12

use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::platform::femtovg_renderer::FemtoVGWGPURenderer;
use slint::platform::{Platform, PlatformError, PointerEventButton, Renderer, WindowAdapter};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const UI_WHITE_NITS: f32 = 203.0; // ITU-R BT.2408 reference white
const SCRGB_UNIT_NITS: f32 = 80.0;
const BAR_NITS: [f32; 5] = [80.0, 203.0, 400.0, 600.0, 1000.0];
const UI_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const WARMUP: usize = 60;
const PHASE_FRAMES: usize = 500;

slint::slint! {
    #[edition = "1.19"]
    export component Overlay inherits Window {
        in property <float> progress: 0.3;
        in property <string> status: "";
        in-out property <bool> playing: true;
        in property <bool> show-text: true;
        background: transparent;

        // Markers read back by --test.
        Rectangle { x: 10px; y: 10px; width: 30px; height: 30px; background: white; }
        Rectangle {
            x: parent.width * 0.9 - 20px; y: 10px; width: 40px; height: 40px;
            background: #00000080;
        }

        Rectangle {
            x: (parent.width - self.width) / 2;
            y: parent.height - self.height - 24px;
            width: min(parent.width - 48px, 720px);
            height: 84px;
            border-radius: 16px;
            background: #14161ccc;
            border-width: 1px;
            border-color: #ffffff22;

            touch := TouchArea { clicked => { root.playing = !root.playing; } }

            if root.show-text: Text {
                x: 20px; y: 14px;
                text: root.playing ? "Playing" : "Paused";
                color: white; font-size: 16px; font-weight: 600;
            }
            if root.show-text: Text {
                x: parent.width - self.width - 20px; y: 16px;
                text: root.status;
                color: #ffffffb0; font-size: 13px;
            }
            Rectangle {
                x: 20px; y: 54px; width: parent.width - 40px; height: 6px;
                border-radius: 3px; background: #ffffff30;
                Rectangle {
                    x: 0; width: parent.width * root.progress; height: 100%;
                    border-radius: 3px; background: touch.has-hover ? #8ab4ff : #5b8cff;
                }
            }
        }
    }
}

struct Adapter {
    window: slint::Window,
    renderer: FemtoVGWGPURenderer,
    size: Cell<slint::PhysicalSize>,
    dirty: Cell<bool>,
}

impl WindowAdapter for Adapter {
    fn window(&self) -> &slint::Window {
        &self.window
    }
    fn size(&self) -> slint::PhysicalSize {
        self.size.get()
    }
    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }
    fn request_redraw(&self) {
        self.dirty.set(true);
    }
}

struct SlintPlatform {
    adapter: Rc<Adapter>,
    start: Instant,
}

impl Platform for SlintPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.adapter.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

const SHADER: &str = r#"
struct Params { size: vec2f, time: f32, ui_white: f32, hdr: f32, pad: vec3f }
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var ui: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}

fn to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}
fn to_srgb(c: vec3f) -> vec3f {
    return select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

@fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let uv = pos.xy / p.size;
    var nits: vec3f;
    if uv.y < 0.4 {
        var bars = array<f32, 5>(80.0, 203.0, 400.0, 600.0, 1000.0);
        nits = vec3f(bars[u32(clamp(uv.x * 5.0, 0.0, 4.0))]);
    } else {
        let wave = 0.5 + 0.5 * sin(uv.x * 9.0 - p.time * 2.0 + uv.y * 4.0);
        let tint = 0.5 + 0.5 * cos(vec3f(0.0, 2.1, 4.2) + uv.x * 3.0 + p.time * 0.4);
        nits = tint * pow(wave, 3.0) * 1000.0;
    }
    // The interface arrives sRGB encoded with premultiplied alpha.
    let o = textureLoad(ui, vec2i(pos.xy), 0);
    let ui_nits = to_linear(clamp(o.rgb / max(o.a, 1e-4), vec3f(0.0), vec3f(1.0))) * p.ui_white;
    let mixed = nits * (1.0 - o.a) + ui_nits * o.a;
    if p.hdr > 0.5 { return vec4f(mixed / 80.0, 1.0); }
    return vec4f(to_srgb(clamp(mixed / p.ui_white, vec3f(0.0), vec3f(1.0))), 1.0);
}
"#;

/// Prints how long the stage that just finished took.
fn stage(name: &str) {
    thread_local!(static LAST: Cell<Option<Instant>> = const { Cell::new(None) });
    let now = Instant::now();
    if let Some(last) = LAST.replace(Some(now)) {
        println!("  {:>6.0} ms  {name}", (now - last).as_secs_f32() * 1000.0);
    }
}

struct Gpu {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    readback_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    ui_texture: wgpu::Texture,
    bind: wgpu::BindGroup,
    hdr: bool,
}

fn make_ui_target(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    params: &wgpu::Buffer,
    w: u32,
    h: u32,
) -> (wgpu::Texture, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: UI_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
        ],
    });
    (texture, bind)
}

impl Gpu {
    fn new(window: Arc<Window>, low_power: bool, vulkan: bool) -> (Self, wgpu::Instance) {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = if vulkan {
            wgpu::Backends::VULKAN
        } else if cfg!(windows) { wgpu::Backends::DX12 } else { wgpu::Backends::PRIMARY };
        let instance = wgpu::Instance::new(desc);
        stage("wgpu instance");
        let surface = instance.create_surface(window.clone()).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: if low_power {
                wgpu::PowerPreference::LowPower
            } else {
                wgpu::PowerPreference::HighPerformance
            },
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("adapter");
        stage("surface and adapter");
        let info = adapter.get_info();
        println!("gpu              {} ({:?})", info.name, info.backend);

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .expect("device");
        stage("device");

        let caps = surface.get_capabilities(&adapter);
        let float = wgpu::TextureFormat::Rgba16Float;
        let hdr = caps.color_spaces(float).contains(wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR);
        println!("scRGB surface    {hdr}");
        println!("display          {:?}", surface.display_hdr_info(&adapter));

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("config");
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        if hdr {
            config.format = float;
            config.color_space = wgpu::SurfaceColorSpace::ExtendedSrgbLinear;
        } else {
            config.format = config.format.remove_srgb_suffix();
        }
        config.view_formats = vec![];
        surface.configure(&device, &config);
        stage("capabilities, HDR info, swapchain");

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
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make_pipeline = |format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline(config.format);
        stage("video pipeline");
        let readback_pipeline = make_pipeline(float);
        stage("readback pipeline (test only)");
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (ui_texture, bind) =
            make_ui_target(&device, &layout, &params, config.width, config.height);
        let gpu = Self {
            window, surface, device, queue, config, pipeline, readback_pipeline, layout, params,
            ui_texture, bind, hdr,
        };
        (gpu, instance)
    }

    fn resize(&mut self, w: u32, h: u32) {
        (self.config.width, self.config.height) = (w.max(1), h.max(1));
        self.surface.configure(&self.device, &self.config);
        (self.ui_texture, self.bind) = make_ui_target(
            &self.device, &self.layout, &self.params, self.config.width, self.config.height,
        );
    }

    fn write_params(&self, time: f32, hdr: bool) {
        let v = [
            self.config.width as f32, self.config.height as f32, time, UI_WHITE_NITS,
            hdr as u8 as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        self.queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&v));
    }

    fn draw(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, p: &wgpu::RenderPipeline) {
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
        pass.set_pipeline(p);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Returns false when nothing was presented.
    fn present(&mut self, time: f32) -> bool {
        use wgpu::CurrentSurfaceTexture as T;
        let frame = match self.surface.get_current_texture() {
            T::Success(f) | T::Suboptimal(f) => f,
            T::Outdated | T::Lost => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            _ => return false,
        };
        self.write_params(time, self.hdr);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.draw(&mut encoder, &frame.texture.create_view(&Default::default()), &self.pipeline);
        self.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.queue.present(frame);
        true
    }

    /// Renders the same composite off screen and returns the whole image, row by row.
    fn read_frame(&self, hdr: bool) -> Vec<[f32; 3]> {
        self.write_params(0.0, hdr);
        let (w, h) = (self.config.width, self.config.height);
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let stride = (w * 8).next_multiple_of(256);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.draw(&mut encoder, &target.create_view(&Default::default()), &self.readback_pipeline);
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
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let data = buffer.slice(..).get_mapped_range().expect("mapped").to_vec();
        data.chunks_exact(stride as usize)
            .flat_map(|row| row[..(w * 8) as usize].chunks_exact(8))
            .map(|px| {
                std::array::from_fn(|c| {
                    half_to_f32(u16::from_le_bytes([px[c * 2], px[c * 2 + 1]]))
                })
            })
            .collect()
    }

    /// Saves what an SDR display would show, as a PPM image.
    fn save_ppm(&self, path: &str) {
        let mut out = format!("P6 {} {} 255\n", self.config.width, self.config.height).into_bytes();
        out.extend(self.read_frame(false).iter().flatten().map(|c| (c * 255.0).round() as u8));
        std::fs::write(path, out).expect("write image");
    }
}
fn half_to_f32(h: u16) -> f32 {
    let sign = if h >> 15 == 1 { -1.0 } else { 1.0 };
    let (exp, frac) = (((h >> 10) & 31) as i32, (h & 1023) as f32);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 => f32::INFINITY * sign,
        _ => sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

struct Running {
    gpu: Gpu,
    adapter: Rc<Adapter>,
    ui: Overlay,
    pointer: slint::LogicalPosition,
    intervals: [Vec<f32>; 2], // interface animating, interface idle
    ui_ms: Vec<f32>,
    ui_draws: [usize; 2],
    last: Option<Instant>,
    frames: usize,
}

struct App {
    start: Instant,
    test: bool,
    startup: bool,
    low_power: bool,
    vulkan: bool,
    shot: Option<String>,
    state: Option<Running>,
    failed: bool,
}

impl App {
    fn frame(&mut self, el: &ActiveEventLoop) {
        let Some(s) = self.state.as_mut() else { return };
        let phase = usize::from(s.frames >= WARMUP + PHASE_FRAMES);
        if phase == 0 || !self.test {
            if s.ui.get_playing() {
                s.ui.set_progress((s.frames % 1000) as f32 / 1000.0);
            }
        }
        slint::platform::update_timers_and_animations();

        // The interface is redrawn only when it changed; the video is presented every frame.
        if s.adapter.dirty.replace(false) {
            let t = Instant::now();
            if s.frames == 0 {
                // Drawn in two steps to separate shader cost from font cost.
                s.ui.set_show_text(false);
                s.adapter.renderer.render_to_texture(&s.gpu.ui_texture).expect("ui render");
                stage("first UI draw, shapes only");
                s.ui.set_show_text(true);
            }
            s.adapter.renderer.render_to_texture(&s.gpu.ui_texture).expect("ui render");
            if s.frames == 0 {
                stage("first UI draw, with text");
            }
            if s.frames >= WARMUP {
                s.ui_ms.push(t.elapsed().as_secs_f32() * 1000.0);
                s.ui_draws[phase] += 1;
            }
        }
        if !s.gpu.present(self.start.elapsed().as_secs_f32()) {
            s.gpu.window.request_redraw();
            return;
        }
        let now = Instant::now();
        if s.frames == 0 {
            stage("first present");
            println!("first frame      {:.0} ms after start", self.start.elapsed().as_secs_f32() * 1000.0);
        }
        if let Some(last) = s.last.replace(now) {
            if s.frames >= WARMUP {
                s.intervals[phase].push((now - last).as_secs_f32() * 1000.0);
            }
        }
        s.frames += 1;
        if let Some(path) = &self.shot {
            s.gpu.save_ppm(path);
            return el.exit();
        }
        if self.startup {
            return el.exit();
        }
        if self.test && s.frames >= WARMUP + 2 * PHASE_FRAMES {
            self.failed = !report(s);
            el.exit();
            return;
        }
        s.gpu.window.request_redraw();
    }
}

fn report(s: &mut Running) -> bool {
    for (name, v) in ["animating UI", "idle UI"].iter().zip(&mut s.intervals) {
        v.sort_by(f32::total_cmp);
        let median = v[v.len() / 2];
        let late = v.iter().filter(|&&x| x > median * 1.5).count();
        println!(
            "{name:<16} median {median:.2} ms, p99 {:.2} ms, worst {:.2} ms, late {late} of {}",
            v[v.len() * 99 / 100], v[v.len() - 1], v.len()
        );
    }
    s.ui_ms.sort_by(f32::total_cmp);
    if !s.ui_ms.is_empty() {
        println!(
            "UI draw on CPU   median {:.2} ms, p99 {:.2} ms",
            s.ui_ms[s.ui_ms.len() / 2], s.ui_ms[s.ui_ms.len() * 99 / 100]
        );
    }
    println!("UI redraws       {} animating, {} idle", s.ui_draws[0], s.ui_draws[1]);

    let scale = s.gpu.window.scale_factor() as f32;
    let (w, h) = (s.gpu.config.width as f32, s.gpu.config.height as f32);
    let mut checks: Vec<(String, (u32, u32), f32)> = BAR_NITS
        .iter()
        .enumerate()
        .map(|(i, &n)| {
            (format!("video {n} nits"), ((w * (0.1 + 0.2 * i as f32)) as u32, (h * 0.3) as u32), n)
        })
        .collect();
    checks.push(("UI white, opaque".into(), ((25.0 * scale) as u32, (25.0 * scale) as u32), UI_WHITE_NITS));
    checks.push((
        "UI black 50% over 1000 nits".into(),
        ((w * 0.9) as u32, (30.0 * scale) as u32),
        1000.0 * (1.0 - 128.0 / 255.0),
    ));
    let image = s.gpu.read_frame(true);
    let pixels = checks.iter().map(|c| image[(c.1.1 * s.gpu.config.width + c.1.0) as usize]);
    let mut ok = true;
    for ((name, _, want), px) in checks.iter().zip(pixels.collect::<Vec<_>>()) {
        let got = px.map(|c| c * SCRGB_UNIT_NITS);
        let pass = got.iter().all(|g| (g - want).abs() <= want * 0.01);
        ok &= pass;
        println!(
            "{} {name}: want {want:.1}, got {:.1} {:.1} {:.1}",
            if pass { "PASS" } else { "FAIL" }, got[0], got[1], got[2]
        );
    }
    ok
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Medium prototype: Slint over HDR")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        stage("event loop");
        let window = Arc::new(el.create_window(attrs).expect("window"));
        stage("window");
        let (gpu, instance) = Gpu::new(window.clone(), self.low_power, self.vulkan);
        let size = slint::PhysicalSize::new(gpu.config.width, gpu.config.height);
        let renderer = FemtoVGWGPURenderer::new(instance, gpu.device.clone(), gpu.queue.clone())
            .expect("slint renderer");
        stage("slint renderer");
        let adapter = Rc::new_cyclic(|weak: &Weak<Adapter>| Adapter {
            window: slint::Window::new(weak.clone() as Weak<dyn WindowAdapter>),
            renderer,
            size: Cell::new(size),
            dirty: Cell::new(true),
        });
        slint::platform::set_platform(Box::new(SlintPlatform {
            adapter: adapter.clone(),
            start: self.start,
        }))
        .expect("platform");
        let ui = Overlay::new().expect("ui");
        ui.set_status(if gpu.hdr { "scRGB output" } else { "SDR output" }.into());
        let scale = window.scale_factor() as f32;
        use slint::platform::WindowEvent as E;
        adapter.window.dispatch_event(E::ScaleFactorChanged { scale_factor: scale });
        adapter.window.dispatch_event(E::Resized { size: size.to_logical(scale) });
        adapter.window.dispatch_event(E::WindowActiveChanged(true));
        ui.show().expect("show");
        stage("slint component");
        window.request_redraw();
        self.state = Some(Running {
            gpu, adapter, ui,
            pointer: Default::default(),
            intervals: Default::default(),
            ui_ms: vec![],
            ui_draws: [0; 2],
            last: None,
            frames: 0,
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        use slint::platform::WindowEvent as E;
        if matches!(event, WindowEvent::RedrawRequested) {
            return self.frame(el);
        }
        let Some(s) = self.state.as_mut() else { return };
        let scale = s.gpu.window.scale_factor() as f32;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                s.gpu.resize(size.width, size.height);
                let size = slint::PhysicalSize::new(size.width, size.height);
                s.adapter.size.set(size);
                s.adapter.window.dispatch_event(E::Resized { size: size.to_logical(scale) });
                s.adapter.dirty.set(true);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let scale_factor = scale_factor as f32;
                s.adapter.window.dispatch_event(E::ScaleFactorChanged { scale_factor });
            }
            WindowEvent::CursorMoved { position, .. } => {
                s.pointer = slint::LogicalPosition::new(
                    position.x as f32 / scale,
                    position.y as f32 / scale,
                );
                s.adapter.window.dispatch_event(E::PointerMoved { position: s.pointer });
            }
            WindowEvent::CursorLeft { .. } => s.adapter.window.dispatch_event(E::PointerExited),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let (position, button) = (s.pointer, PointerEventButton::Left);
                s.adapter.window.dispatch_event(match state {
                    ElementState::Pressed => E::PointerPressed { position, button },
                    ElementState::Released => E::PointerReleased { position, button },
                });
            }
            _ => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut app = App {
        start: Instant::now(),
        test: args.iter().any(|a| a == "--test"),
        startup: args.iter().any(|a| a == "--startup"),
        low_power: args.iter().any(|a| a == "--low-power"),
        vulkan: args.iter().any(|a| a == "--vulkan"),
        shot: args.iter().position(|a| a == "--shot").map(|i| args[i + 1].clone()),
        state: None,
        failed: false,
    };
    stage("");
    let el = EventLoop::new().expect("event loop");
    el.set_control_flow(ControlFlow::Wait);
    el.run_app(&mut app).expect("run");
    if app.failed {
        std::process::exit(1);
    }
}
