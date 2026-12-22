// Copyright © 2026 StackBase Inc. All rights reserved.
//
// Phase 0 prototype, throwaway. Question: how fast can a real video appear if work overlaps?
//
//   background thread   opens the GPU, then the file, and decodes the first frame
//   main thread         opens the window, later prepares Slint and draws the interface
//   render thread       owns the window surface and shows video, never waiting for the interface
//
//   startup FILE [--low-power] [--seconds N] [--visible]

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hdr_overlay::{Adapter, Overlay, create_overlay};
use hw_decode::{Decoder, Frame, Gpu, Picture, instance, process_usage};
use slint::ComponentHandle;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

const SURFACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const UI_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const OVERLAY_SHADER: &str = r#"
@group(0) @binding(0) var ui: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return textureLoad(ui, vec2i(pos.xy), 0);
}
"#;

type TimedFrame = (f64, Frame);
/// How to draw the interface over video. Empty until the interface has been drawn once.
type OverlayDraw = (wgpu::RenderPipeline, wgpu::BindGroup);

/// Everything the background thread prepares.
struct Ready {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    gpu: Arc<Gpu>,
    video: wgpu::RenderPipeline,
    frames: Receiver<TimedFrame>,
    decoding: JoinHandle<()>,
}

enum Event {
    Ready(Box<Ready>),
    Finished,
}

fn prepare(path: String, low_power: bool, start: Instant, proxy: EventLoopProxy<Event>) {
    let ms = move || start.elapsed().as_secs_f64() * 1e3;
    let instance = instance();
    let (gpu, adapter) = Gpu::open(&instance, None, low_power);
    println!("  {:>5.0} ms  GPU ready", ms());
    let gpu = Arc::new(gpu);
    let (send, frames) = sync_channel(4);
    let device = gpu.d3d12();
    let decoding = std::thread::spawn(move || {
        let mut decoder = Decoder::open(&path, Some((device, false)));
        println!("  {:>5.0} ms  file open", ms());
        let mut first = true;
        while let Some(frame) = decoder.next() {
            if std::mem::take(&mut first) {
                println!("  {:>5.0} ms  first frame handed to the GPU", ms());
            }
            let time = frame.raw().pts as f64 * decoder.time_base;
            if send.send((time, frame)).is_err() {
                break;
            }
        }
    });
    let video = gpu.pipeline("show", SURFACE_FORMAT);
    println!("  {:>5.0} ms  video shader ready", ms());
    let ready = Ready { instance, adapter, gpu, video, frames, decoding };
    let _ = proxy.send_event(Event::Ready(Box::new(ready)));
}

/// What the render loop was doing when a frame came too late.
struct Drop {
    at: f64,
    frames: u32,
    since_present: f64,
    acquire_ms: f64,
    present_ms: f64,
    /// Decoded frames that were ready. 0 means the decoder was late.
    queued: usize,
}

/// Shows video at the display's pace. Runs until the file, the time limit or the window ends.
struct Renderer {
    window: Arc<Window>,
    adapter: wgpu::Adapter,
    surface: wgpu::Surface<'static>,
    gpu: Arc<Gpu>,
    video: wgpu::RenderPipeline,
    frames: Receiver<TimedFrame>,
    decoding: JoinHandle<()>,
    interface: Arc<Mutex<Option<OverlayDraw>>>,
    stop: Arc<AtomicBool>,
    start: Instant,
    limit: Duration,
}

impl Renderer {
    fn run(self) {
        let size = self.window.inner_size();
        let mut config = self
            .surface
            .get_default_config(&self.adapter, size.width, size.height)
            .expect("config");
        config.format = SURFACE_FORMAT;
        config.present_mode = wgpu::PresentMode::Fifo;
        self.surface.configure(&self.gpu.device, &config);
        let mut waiting: VecDeque<TimedFrame> = VecDeque::new();
        let mut current: Option<Picture> = None;
        let mut clock: Option<(Instant, f64)> = None;
        let (mut ended, mut shown, mut dropped) = (false, 0u32, 0u32);
        let (mut interface_at, mut last): (Option<Duration>, Option<Instant>) = (None, None);
        let (mut worst_before, mut worst_after) = (0f64, 0f64);
        let mut cpu_at_start = 0.0;
        let mut drops: Vec<Drop> = Vec::new();
        let (mut acquire_ms, mut present_ms) = (0f64, 0f64);

        while !self.stop.load(Ordering::Relaxed) {
            let had = waiting.len();
            while waiting.len() < 3 {
                // Before the first frame there is nothing to show, so waiting is right.
                let next = if clock.is_none() && waiting.is_empty() {
                    self.frames.recv().map_err(|_| TryRecvError::Disconnected)
                } else {
                    self.frames.try_recv()
                };
                match next {
                    Ok(f) => waiting.push_back(f),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ended = true;
                        break;
                    }
                }
            }
            let now = match clock {
                Some((at, pts)) => pts + at.elapsed().as_secs_f64(),
                None => waiting.front().map_or(f64::MIN, |f| f.0),
            };
            let mut due = None;
            let dropped_before = dropped;
            while waiting.front().is_some_and(|f| f.0 <= now) {
                dropped += u32::from(due.replace(waiting.pop_front().unwrap()).is_some());
            }
            if dropped > dropped_before {
                drops.push(Drop {
                    at: clock.map_or(0.0, |(at, _)| at.elapsed().as_secs_f64()),
                    frames: dropped - dropped_before,
                    since_present: last.map_or(0.0, |l| l.elapsed().as_secs_f64() * 1e3),
                    acquire_ms,
                    present_ms,
                    queued: had,
                });
            }
            if let Some((pts, frame)) = due {
                clock.get_or_insert_with(|| (Instant::now(), pts));
                shown += 1;
                if let Some(old) = current.replace(self.gpu.import(frame)) {
                    self.gpu.release(old);
                }
            } else if ended && waiting.is_empty() {
                break;
            }
            if clock.is_some_and(|(at, _)| at.elapsed() > self.limit) {
                break;
            }
            let before = Instant::now();
            use wgpu::CurrentSurfaceTexture as T;
            let (Some(picture), T::Success(target) | T::Suboptimal(target)) =
                (&current, self.surface.get_current_texture())
            else {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            };
            acquire_ms = before.elapsed().as_secs_f64() * 1e3;
            let view = target.texture.create_view(&Default::default());
            let mut encoder = self.gpu.draw(&view, &self.video, picture);
            let interface = self.interface.lock().unwrap().clone();
            if let Some((overlay, bind)) = &interface {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(overlay);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            }
            let before = Instant::now();
            self.gpu.queue.submit([encoder.finish()]);
            self.window.pre_present_notify();
            self.gpu.queue.present(target);
            present_ms = before.elapsed().as_secs_f64() * 1e3;

            let at = Instant::now();
            if let Some(last) = last.replace(at) {
                let gap = (at - last).as_secs_f64() * 1e3;
                let worst = if interface_at.is_none() { &mut worst_before } else { &mut worst_after };
                *worst = worst.max(gap);
            } else {
                cpu_at_start = process_usage().0;
                println!("  {:>5.0} ms  FIRST VIDEO FRAME", self.start.elapsed().as_secs_f64() * 1e3);
            }
            if interface.is_some() && interface_at.is_none() {
                interface_at = Some(self.start.elapsed());
                println!("  {:>5.0} ms  INTERFACE VISIBLE", self.start.elapsed().as_secs_f64() * 1e3);
            }
        }

        if let Some((at, _)) = clock {
            let wall = at.elapsed().as_secs_f64();
            let (cpu, memory) = process_usage();
            let cores = std::thread::available_parallelism().unwrap().get() as f64;
            println!("shown {shown}, dropped {dropped} in {wall:.1} s");
            for d in &drops {
                println!(
                    "  drop at {:.2} s: {} frame(s), queue {}, last loop: wait {:.1} ms, present {:.1} ms, then {:.1} ms",
                    d.at, d.frames, d.queued, d.acquire_ms, d.present_ms, d.since_present
                );
            }
            let (found, compiled) = shader_store::counts();
            println!("shaders          {found} built in, {compiled} compiled");
            println!("longest gap      {worst_before:.1} ms while Slint loads, {worst_after:.1} ms after");
            println!(
                "cpu {:.1}% of the machine, memory {memory:.0} MB",
                (cpu - cpu_at_start) / wall / cores * 100.0
            );
        }
        // Finish GPU work, return every frame, then let the decoder close.
        if let Some(picture) = current {
            self.gpu.release(picture);
        }
        self.gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        drop((waiting, self.frames));
        self.decoding.join().expect("decoder thread");
    }
}

struct Interface {
    adapter: Rc<Adapter>,
    ui: Overlay,
    texture: wgpu::Texture,
    slot: Arc<Mutex<Option<OverlayDraw>>>,
    draw: OverlayDraw,
}

struct App {
    start: Instant,
    limit: Duration,
    proxy: EventLoopProxy<Event>,
    window: Option<Arc<Window>>,
    ready: Option<Box<Ready>>,
    rendering: Option<JoinHandle<()>>,
    interface: Option<Interface>,
    stop: Arc<AtomicBool>,
}

impl App {
    /// Needs both the window and the GPU, whichever comes last.
    fn begin(&mut self) {
        let Some(window) = self.window.clone() else { return };
        let Some(ready) = self.ready.take() else { return };
        let Ready { instance, adapter, gpu, video, frames, decoding } = *ready;
        let size = window.inner_size();
        let surface = instance.create_surface(window.clone()).expect("surface");

        // Video starts here, before any interface work. The render thread also sets up the
        // surface: that takes 200 ms when the display belongs to another GPU.
        let slot = Arc::new(Mutex::new(None));
        let renderer = Renderer {
            window: window.clone(),
            adapter,
            surface,
            gpu: gpu.clone(),
            video,
            frames,
            decoding,
            interface: slot.clone(),
            stop: self.stop.clone(),
            start: self.start,
            limit: self.limit,
        };
        let proxy = self.proxy.clone();
        self.rendering = Some(std::thread::spawn(move || {
            renderer.run();
            let _ = proxy.send_event(Event::Finished);
        }));

        let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let module = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(OVERLAY_SHADER.into()),
        });
        let pipeline_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let overlay = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
                targets: &[Some(wgpu::ColorTargetState {
                    format: SURFACE_FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("interface"),
            size: wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: UI_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
            }],
        });

        let (adapter, ui) = create_overlay(
            instance,
            gpu.device.clone(),
            gpu.queue.clone(),
            slint::PhysicalSize::new(size.width, size.height),
            window.scale_factor() as f32,
            self.start,
        );
        ui.set_markers(false);
        ui.show().expect("show");
        self.interface = Some(Interface { adapter, ui, texture, slot, draw: (overlay, bind) });
        self.draw_interface();
    }

    fn draw_interface(&mut self) {
        let Some(i) = &self.interface else { return };
        i.ui.set_progress((self.start.elapsed().as_secs_f32() / 10.0).fract());
        slint::platform::update_timers_and_animations();
        if i.adapter.dirty.replace(false) {
            i.adapter.renderer.render_to_texture(&i.texture).expect("interface");
            i.slot.lock().unwrap().get_or_insert_with(|| i.draw.clone());
        }
    }
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(Arc::new(test_window::open(el, "Medium prototype: startup")));
            println!("  {:>5.0} ms  window", self.start.elapsed().as_secs_f64() * 1e3);
            self.begin();
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: Event) {
        match event {
            Event::Ready(ready) => {
                self.ready = Some(ready);
                self.begin();
            }
            Event::Finished => {
                self.rendering.take().unwrap().join().expect("render thread");
                el.exit();
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // The interface animates at 30 updates a second, independent of video.
        self.draw_interface();
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(33)));
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }
}

/// Time Windows spent creating the process and loading its libraries.
fn before_main() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::{SystemInformation::*, Threading::*};
    let ms = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e4;
    unsafe {
        let now = GetSystemTimePreciseAsFileTime();
        let (mut created, mut a, mut b, mut c) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
        GetProcessTimes(GetCurrentProcess(), &mut created, &mut a, &mut b, &mut c).expect("times");
        ms(now) - ms(created)
    }
}

fn main() {
    let start = Instant::now();
    println!("  {:>5.0} ms  spent before main", before_main());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().expect("usage: startup FILE").clone();
    let low_power = args.iter().any(|a| a == "--low-power");
    let seconds = args
        .iter()
        .position(|a| a == "--seconds")
        .map_or(3.0, |i| args[i + 1].parse().expect("seconds"));
    let el = EventLoop::with_user_event().build().expect("event loop");
    let proxy = el.create_proxy();
    let background = {
        let proxy = proxy.clone();
        std::thread::spawn(move || prepare(path, low_power, start, proxy))
    };
    let mut app = App {
        start,
        limit: Duration::from_secs_f64(seconds),
        proxy,
        window: None,
        ready: None,
        rendering: None,
        interface: None,
        stop: Default::default(),
    };
    el.run_app(&mut app).expect("run");
    background.join().expect("background thread");
}
