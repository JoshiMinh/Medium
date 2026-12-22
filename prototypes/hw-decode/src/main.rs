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
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Instant;

use hw_decode::{Decoder, Frame, Gpu, Picture, instance, process_usage};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};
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
        let window = Arc::new(test_window::open(el, "Medium prototype: hardware decoding"));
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
