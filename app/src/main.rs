// Copyright © 2026 StackBase Inc. All rights reserved.

// Without this, Windows opens a console beside the window. Output still reaches a pipe or file.
#![windows_subsystem = "windows"]

mod keys;
mod messages;
mod opening;
mod options;
mod player;
mod rendering;
mod sound;
mod stage;
mod viewer;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use medium_core::PRODUCT_NAME;
use medium_core::commands::{self, Command, Shortcut};
use medium_platform::{Os, Place, Platform};
use medium_render::Gpu;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

use messages::{say, warn};
use opening::{GpuPlace, Opened, Turns};
use options::Options;
use player::Settings;
use rendering::{Rendering, Report};
use stage::Stage;

/// How often one file may cost us the GPU before we stop trying.
const MOST_GPU_LOSSES: u32 = 3;

/// `--exit-after` counts from when the window is visible, or from this long after the start.
const LONGEST_START: Duration = Duration::from_secs(10);

/// How long to wait for the last user of a lost GPU.
const GPU_PATIENCE: Duration = Duration::from_secs(5);

/// Results from other threads.
enum Event {
    /// The GPU is open, or why not.
    Gpu(Result<(), String>),
    /// The number says which request it answers.
    Opened(u32, Result<Opened, String>),
    Rendering(Report),
}

/// The file that is open or being opened.
struct Current {
    path: PathBuf,
    name: String,
    asked: Instant,
    /// Where to start, in seconds.
    time: f64,
    /// How often the GPU was lost while playing it.
    gpu_losses: u32,
}

impl Current {
    fn new(path: PathBuf) -> Self {
        let name = path.file_name().unwrap_or(path.as_os_str());
        Self {
            name: name.to_string_lossy().into_owned(),
            path,
            asked: Instant::now(),
            time: 0.0,
            gpu_losses: 0,
        }
    }
}

struct App {
    started: Instant,
    /// When the window became visible.
    ready: Option<Instant>,
    options: Options,
    events: EventLoopProxy<Event>,
    keys: ModifiersState,
    close_at: Option<Instant>,
    /// Commands to run at their time.
    later: VecDeque<(Instant, Command)>,
    /// Why the program ends with an error.
    problem: Option<String>,
    current: Option<Current>,
    turns: Arc<Turns>,
    stage: Arc<Stage>,
    // Dropped in this order: the decoder closes after the render thread returned its frames.
    rendering: Option<Rendering>,
    file: Option<Opened>,
    gpu: Arc<GpuPlace>,
    window: Option<Arc<Window>>,
}

impl App {
    fn run(&mut self, events: &ActiveEventLoop, command: Command) {
        match command {
            Command::Open(path) => {
                self.current = Some(Current::new(path));
                self.stage.set_paused(false);
                self.open();
            }
            Command::PlayOrPause if self.stage.is_at_end() => {
                self.seek(0.0);
                self.stage.set_paused(false);
            }
            Command::PlayOrPause => self.stage.set_paused(!self.stage.is_paused()),
            Command::Skip(seconds) => self.seek(self.stage.position() + seconds),
            Command::GoTo(time) => self.seek(time),
            Command::Quit => events.exit(),
        }
    }

    fn seek(&self, time: f64) {
        if let Some(file) = &self.file {
            file.seek(time);
        }
    }

    /// Windows returns a lost GPU only after everything on it is gone, so this waits for the old one.
    fn open_gpu(&self, old: Weak<Gpu>) {
        let (events, choice) = (self.events.clone(), self.options.gpu.clone());
        let place = self.gpu.clone();
        std::thread::spawn(move || {
            let asked = Instant::now();
            while old.strong_count() > 0 && asked.elapsed() < GPU_PATIENCE {
                std::thread::sleep(Duration::from_millis(5));
            }
            let gpu = Gpu::open(&choice).map(Arc::new);
            let result = gpu.as_ref().map(|_| ()).map_err(String::clone);
            place.set(gpu);
            let _ = events.send_event(Event::Gpu(result));
        });
    }

    /// Opens the current file.
    fn open(&mut self) {
        let Some(current) = &self.current else {
            return;
        };
        let number = self.turns.ask();
        let old = self.file.take();
        let (stage, events) = (self.stage.clone(), self.events.clone());
        let (gpu, turns) = (self.gpu.clone(), self.turns.clone());
        let path = current.path.clone();
        let settings = Settings {
            time: current.time,
            // After a loss, decode apart from the renderer, so it can't happen again.
            share_gpu: current.gpu_losses == 0,
            // Tests run in the background and must not be heard either.
            muted: self.options.muted || self.options.place == Place::Background,
        };
        std::thread::spawn(move || {
            drop(old);
            let result = Opened::open(&path, settings, stage, &gpu, &turns, number);
            if let Some(result) = result.transpose() {
                let _ = events.send_event(Event::Opened(number, result));
            }
        });
    }

    /// Needs both the window and the GPU, whichever comes last.
    fn start_rendering(&mut self) {
        // If the GPU was first, its message comes when the window has already started this.
        if self.rendering.is_some() {
            return;
        }
        let (Some(window), Some(gpu)) = (&self.window, self.gpu.get()) else {
            return;
        };
        let events = self.events.clone();
        let report = move |report| {
            let _ = events.send_event(Event::Rendering(report));
        };
        match Rendering::start(gpu, window.clone(), self.stage.clone(), report) {
            Ok(rendering) => self.rendering = Some(rendering),
            Err(problem) => self.show_problem(&problem),
        }
    }

    /// Opens the GPU again and continues where playback stopped.
    fn recover(&mut self, problem: String) {
        warn(format_args!("the GPU stopped working: {problem}"));
        self.rendering = None;
        self.file = None;
        let old = self.gpu.take();
        let old = old.map_or(Weak::new(), |gpu| Arc::downgrade(&gpu));
        let losses = self.current.as_mut().map_or(MOST_GPU_LOSSES, |current| {
            current.time = self.stage.position();
            current.gpu_losses += 1;
            current.gpu_losses
        });
        if losses < MOST_GPU_LOSSES {
            self.open_gpu(old);
            self.open();
        } else {
            // A file that is still opening uses the old GPU.
            self.turns.ask();
            self.show_problem(&problem);
        }
    }

    fn show_problem(&self, problem: &str) {
        warn(format_args!("{problem}"));
        self.set_title(Some(problem));
        // Usually the first picture shows the window.
        if let Some(window) = &self.window {
            Os::show(window, self.options.place);
        }
    }

    fn set_title(&self, problem: Option<&str>) {
        let parts = [self.current.as_ref().map(|c| c.name.as_str()), problem];
        let mut title: String = parts.iter().flatten().flat_map(|p| [*p, " - "]).collect();
        title += PRODUCT_NAME;
        if let Some(window) = &self.window {
            window.set_title(&title);
        }
    }

    fn print_stats(&self) {
        let stats = self.stage.stats();
        let gpu = self.gpu.get().map_or("none".into(), |gpu| gpu.name());
        let file = self.file.as_ref();
        let decoder = file.map_or("none".into(), Opened::decoder);
        let ms = |time: Duration| format!("{:.1} ms", time.as_secs_f64() * 1e3);
        let between = |from: Option<Instant>, to: Option<Instant>| match (from, to) {
            (Some(from), Some(to)) => ms(to.saturating_duration_since(from)),
            _ => "-".into(),
        };
        let start = Some(self.started);
        let asked = self.current.as_ref().map(|current| current.asked);
        for (name, value) in [
            ("gpu", gpu),
            ("decoder", decoder),
            ("window", between(start, self.ready)),
            ("first picture", between(start, stats.first_picture)),
            ("opening the file", between(asked, stats.file_picture)),
            ("shown", stats.shown.to_string()),
            ("dropped", stats.dropped.to_string()),
            ("longest gap", ms(stats.longest_gap)),
            ("latest picture", format!("{:.1} ms", stats.latest * 1e3)),
            ("sound gaps", stats.sound_gaps.to_string()),
            ("without sound", ms(stats.without_sound)),
            ("slowest seek", ms(stats.slowest_seek)),
            ("picture", format!("{:.3} s", stats.picture.unwrap_or(-1.0))),
            ("position", format!("{:.3} s", self.stage.position())),
        ] {
            say(format_args!("{name}: {value}"));
        }
    }
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(PRODUCT_NAME)
            .with_inner_size(LogicalSize::new(1280.0, 720.0))
            .with_visible(false);
        let attributes = Os::window(events, attributes, self.options.place);
        match events.create_window(attributes) {
            Ok(window) => self.window = Some(Arc::new(window)),
            Err(error) => {
                self.problem = Some(format!("can't open a window: {error}"));
                return events.exit();
            }
        }
        // In case the window never becomes visible.
        let limit = |time| Instant::now() + time + LONGEST_START;
        self.close_at = self.options.exit_after.map(limit);
        self.set_title(None);
        self.start_rendering();
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        match event {
            Event::Gpu(Ok(())) => self.start_rendering(),
            Event::Gpu(Err(problem)) => self.show_problem(&problem),
            // The user has already opened something else. Closing this can take a moment.
            Event::Opened(number, result) if !self.turns.is_current(number) => {
                std::thread::spawn(move || drop(result));
            }
            Event::Opened(_, Ok(file)) => {
                self.file = Some(file);
                self.set_title(None);
            }
            Event::Opened(_, Err(problem)) => {
                self.stage.clear();
                self.show_problem(&problem);
            }
            Event::Rendering(Report::Ready) => {
                if self.ready.is_none() {
                    let now = Instant::now();
                    self.ready = Some(now);
                    self.close_at = self.options.exit_after.map(|time| now + time);
                    let later = self.options.later.drain(..);
                    self.later = later.map(|(time, run)| (now + time, run)).collect();
                }
                if let Some(window) = &self.window {
                    Os::show(window, self.options.place);
                }
            }
            Event::Rendering(Report::End) if self.options.exit_at_end => events.exit(),
            Event::Rendering(Report::End) => {}
            Event::Rendering(Report::GpuLost(problem)) => self.recover(problem),
            Event::Rendering(Report::Failed(problem)) => self.show_problem(&problem),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.run(events, Command::Quit),
            WindowEvent::DroppedFile(path) => self.run(events, Command::Open(path)),
            WindowEvent::Resized(size) => self.stage.resize(size.into()),
            WindowEvent::RedrawRequested => self.stage.redraw(),
            WindowEvent::ModifiersChanged(keys) => self.keys = keys.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let Some(key) = keys::translate(&event.logical_key) else {
                    return;
                };
                let primary = Os::primary_key(self.keys);
                let command = commands::from_shortcut(Shortcut { primary, key });
                if let Some(command) = command.filter(|c| c.repeats() || !event.repeat) {
                    self.run(events, command);
                }
            }
            WindowEvent::Focused(true) if self.options.place == Place::Background => {
                self.problem = Some("the background window took focus".into());
                events.exit();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        while let Some((_, command)) = self.later.pop_front_if(|(time, _)| *time <= now) {
            self.run(events, command);
        }
        let next = self.later.front().map(|(time, _)| *time);
        match self.close_at.into_iter().chain(next).min() {
            Some(_) if self.close_at.is_some_and(|time| time <= now) => events.exit(),
            Some(time) => events.set_control_flow(ControlFlow::WaitUntil(time)),
            None => events.set_control_flow(ControlFlow::Wait),
        }
    }
}

fn start(started: Instant, mut options: Options) -> Result<(), String> {
    let mut builder = EventLoop::with_user_event();
    Os::prepare(&mut builder, options.place);
    let events = builder.build().map_err(|e| e.to_string())?;
    let command = options.command.take();
    let mut app = App {
        started,
        ready: None,
        options,
        events: events.create_proxy(),
        keys: ModifiersState::empty(),
        close_at: None,
        later: VecDeque::new(),
        problem: None,
        current: None,
        turns: Arc::default(),
        stage: Arc::default(),
        rendering: None,
        file: None,
        gpu: Arc::default(),
        window: None,
    };
    // Opening the GPU takes longest, so it starts before the window.
    app.open_gpu(Weak::new());
    if let Some(Command::Open(path)) = command {
        app.current = Some(Current::new(path));
        app.open();
    }
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    if app.options.stats {
        app.print_stats();
    }
    app.problem.take().map_or(Ok(()), Err)
}

fn main() -> ExitCode {
    let started = Instant::now();
    let options = Options::parse(std::env::args_os().skip(1));
    match options.and_then(|options| start(started, options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            warn(format_args!("{PRODUCT_NAME}: {problem}"));
            ExitCode::FAILURE
        }
    }
}
