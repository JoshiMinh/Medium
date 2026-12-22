// Copyright © 2026 StackBase Inc. All rights reserved.

// Without this, Windows opens a console beside the window. Output still reaches a pipe or file.
#![windows_subsystem = "windows"]

mod keys;
mod messages;
mod options;
mod player;
mod rendering;
mod sound;
mod stage;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use medium_core::PRODUCT_NAME;
use medium_core::commands::{self, Command, Shortcut};
use medium_core::formats;
use medium_platform::{Os, Place, Platform};
use medium_render::Gpu;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

use messages::{say, warn};
use options::Options;
use player::{Player, Settings};
use rendering::{Rendering, Report};
use stage::Stage;

/// How often one file may cost us the GPU before we stop trying.
const MOST_GPU_LOSSES: u32 = 3;

/// How long to wait for the last user of a lost GPU.
const GPU_PATIENCE: Duration = Duration::from_secs(5);

/// Results from other threads.
enum Event {
    Gpu(Result<Arc<Gpu>, String>),
    /// The number says which call of `open` it answers.
    Opened(u32, Result<Player, String>),
    Rendering(Report),
}

/// The file that is open or being opened.
struct Current {
    path: PathBuf,
    name: String,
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
            time: 0.0,
            gpu_losses: 0,
        }
    }
}

struct App {
    started: Instant,
    options: Options,
    events: EventLoopProxy<Event>,
    keys: ModifiersState,
    close_at: Option<Instant>,
    /// Commands to run at their time.
    later: VecDeque<(Instant, Command)>,
    /// Why the program ends with an error.
    problem: Option<String>,
    current: Option<Current>,
    /// Counts calls of `open`.
    opens: Arc<AtomicU32>,
    /// Held while a file opens, so one opens at a time.
    opening: Arc<Mutex<()>>,
    stage: Arc<Stage>,
    // Dropped in this order: the decoder closes after the render thread returned its frames.
    rendering: Option<Rendering>,
    player: Option<Player>,
    gpu: Option<Arc<Gpu>>,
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
        if let Some(player) = &self.player {
            player.seek(time);
        }
    }

    /// Windows returns a lost GPU only after everything on it is gone, so this waits for the old one.
    fn open_gpu(&self, old: Weak<Gpu>) {
        let (events, choice) = (self.events.clone(), self.options.gpu.clone());
        std::thread::spawn(move || {
            let asked = Instant::now();
            while old.strong_count() > 0 && asked.elapsed() < GPU_PATIENCE {
                std::thread::sleep(Duration::from_millis(5));
            }
            let gpu = Gpu::open(&choice).map(Arc::new);
            let _ = events.send_event(Event::Gpu(gpu));
        });
    }

    /// Opens the current file. Needs the GPU; without it, does nothing until it is here.
    fn open(&mut self) {
        let number = self.opens.fetch_add(1, Ordering::Relaxed) + 1;
        let (Some(current), Some(gpu)) = (&self.current, &self.gpu) else {
            return;
        };
        let old = self.player.take();
        let (stage, events) = (self.stage.clone(), self.events.clone());
        let (opens, opening) = (self.opens.clone(), self.opening.clone());
        let (path, gpu) = (current.path.clone(), gpu.clone());
        let settings = Settings {
            time: current.time,
            // After a loss, decode apart from the renderer, so it can't happen again.
            share_gpu: current.gpu_losses == 0,
            // Tests run in the background and must not be heard either.
            muted: self.options.muted || self.options.place == Place::Background,
        };
        std::thread::spawn(move || {
            drop(old);
            let _turn = opening.lock();
            if opens.load(Ordering::Relaxed) != number {
                return; // The user has already opened something else.
            }
            let result = formats::identify_file(&path).map_err(|e| e.to_string());
            let result = result.and_then(|format| {
                let format = format.ok_or("the format is not recognised")?;
                say(format_args!("format: {} ({:?})", format.name, format.kind));
                Player::open(&path, settings, stage, gpu)
            });
            let _ = events.send_event(Event::Opened(number, result));
        });
    }

    /// Needs both the window and the GPU, whichever comes last.
    fn start_rendering(&mut self) {
        let (Some(window), Some(gpu)) = (&self.window, &self.gpu) else {
            return;
        };
        let events = self.events.clone();
        let report = move |report| {
            let _ = events.send_event(Event::Rendering(report));
        };
        match Rendering::start(gpu.clone(), window.clone(), self.stage.clone(), report) {
            Ok(rendering) => self.rendering = Some(rendering),
            Err(problem) => self.show_problem(&problem),
        }
    }

    /// Opens the GPU again and continues where playback stopped.
    fn recover(&mut self, problem: String) {
        warn(format_args!("the GPU stopped working: {problem}"));
        self.rendering = None;
        self.player = None;
        // A file that is still opening uses the old GPU.
        self.opens.fetch_add(1, Ordering::Relaxed);
        let old = self
            .gpu
            .take()
            .map_or(Weak::new(), |gpu| Arc::downgrade(&gpu));
        let losses = self.current.as_mut().map_or(MOST_GPU_LOSSES, |current| {
            current.time = self.stage.position();
            current.gpu_losses += 1;
            current.gpu_losses
        });
        if losses < MOST_GPU_LOSSES {
            self.open_gpu(old);
        } else {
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
        let first = stats
            .first_picture
            .map(|at| (at - self.started).as_millis());
        say(format_args!(
            "gpu: {}",
            self.gpu.as_ref().map_or("none".into(), |g| g.name())
        ));
        say(format_args!(
            "decoder: {}",
            self.player.as_ref().map_or("none".into(), Player::decoder)
        ));
        say(format_args!(
            "first picture: {} ms",
            first.map_or("-".into(), |ms| ms.to_string())
        ));
        say(format_args!("shown: {}", stats.shown));
        say(format_args!("dropped: {}", stats.dropped));
        say(format_args!(
            "longest gap: {:.1} ms",
            stats.longest_gap.as_secs_f64() * 1e3
        ));
        say(format_args!("latest picture: {:.1} ms", stats.latest * 1e3));
        say(format_args!("sound gaps: {}", stats.sound_gaps));
        say(format_args!(
            "slowest seek: {:.0} ms",
            stats.slowest_seek.as_secs_f64() * 1e3
        ));
        say(format_args!(
            "picture: {:.3} s",
            stats.picture.unwrap_or(-1.0)
        ));
        say(format_args!("position: {:.3} s", self.stage.position()));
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
        let now = Instant::now();
        self.close_at = self.options.exit_after.map(|time| now + time);
        let later = self.options.later.drain(..);
        self.later = later.map(|(time, run)| (now + time, run)).collect();
        self.set_title(None);
        self.start_rendering();
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        match event {
            Event::Gpu(Ok(gpu)) => {
                self.gpu = Some(gpu);
                self.start_rendering();
                self.open();
            }
            Event::Gpu(Err(problem)) => self.show_problem(&problem),
            // The user has already opened something else. Closing this can take a moment.
            Event::Opened(number, result) if number != self.opens.load(Ordering::Relaxed) => {
                std::thread::spawn(move || drop(result));
            }
            Event::Opened(_, Ok(player)) => {
                self.player = Some(player);
                self.set_title(None);
            }
            Event::Opened(_, Err(problem)) => {
                self.stage.clear();
                self.show_problem(&problem);
            }
            Event::Rendering(Report::Ready) => {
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
        options,
        events: events.create_proxy(),
        keys: ModifiersState::empty(),
        close_at: None,
        later: VecDeque::new(),
        problem: None,
        current: None,
        opens: Arc::default(),
        opening: Arc::default(),
        stage: Arc::default(),
        rendering: None,
        player: None,
        gpu: None,
        window: None,
    };
    // Opening the GPU takes longest, so it starts before the window.
    app.open_gpu(Weak::new());
    if let Some(Command::Open(path)) = command {
        app.current = Some(Current::new(path));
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
