// Copyright © 2026 StackBase Inc. All rights reserved.

// Without this, Windows opens a console beside the window. Output still reaches a pipe or file.
#![windows_subsystem = "windows"]

mod options;
mod player;
mod rendering;
mod sound;
mod stage;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Weak};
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
use winit::keyboard::{Key, ModifiersState};
use winit::window::{Window, WindowId};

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
    /// How often the GPU was lost while playing it.
    gpu_losses: u32,
}

impl Current {
    fn new(path: PathBuf) -> Self {
        let name = path.file_name().unwrap_or(path.as_os_str());
        Self {
            name: name.to_string_lossy().into_owned(),
            path,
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
    /// Why the program ends with an error.
    problem: Option<String>,
    current: Option<Current>,
    /// Counts calls of `open`.
    opens: u32,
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
                self.open(0.0);
            }
            Command::Quit => events.exit(),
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

    /// Opens the current file at a time. Needs the GPU; without it, does nothing until it is here.
    fn open(&mut self, time: f64) {
        self.opens += 1;
        let (Some(current), Some(gpu)) = (&self.current, &self.gpu) else {
            return;
        };
        let old = self.player.take();
        let (stage, events, number) = (self.stage.clone(), self.events.clone(), self.opens);
        let (path, gpu) = (current.path.clone(), gpu.clone());
        let settings = Settings {
            time,
            // After a loss, decode apart from the renderer, so it can't happen again.
            share_gpu: current.gpu_losses == 0,
            // Tests run in the background and must not be heard either.
            muted: self.options.muted || self.options.place == Place::Background,
        };
        std::thread::spawn(move || {
            drop(old);
            let result = formats::identify_file(&path).map_err(|e| e.to_string());
            let result = result.and_then(|format| {
                let format = format.ok_or("the format is not recognised")?;
                println!("format: {} ({:?})", format.name, format.kind);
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
        eprintln!("the GPU stopped working: {problem}");
        self.rendering = None;
        self.player = None;
        self.opens += 1; // A file that is still opening uses the old GPU.
        let old = self
            .gpu
            .take()
            .map_or(Weak::new(), |gpu| Arc::downgrade(&gpu));
        let losses = self.current.as_mut().map_or(MOST_GPU_LOSSES, |current| {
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
        eprintln!("{problem}");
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
        println!(
            "gpu: {}",
            self.gpu.as_ref().map_or("none".into(), |g| g.name())
        );
        println!(
            "decoder: {}",
            self.player.as_ref().map_or("none".into(), Player::decoder)
        );
        println!(
            "first picture: {} ms",
            first.map_or("-".into(), |ms| ms.to_string())
        );
        println!("shown: {}", stats.shown);
        println!("dropped: {}", stats.dropped);
        println!(
            "longest gap: {:.1} ms",
            stats.longest_gap.as_secs_f64() * 1e3
        );
        println!("latest picture: {:.1} ms", stats.latest * 1e3);
        println!("sound gaps: {}", stats.sound_gaps);
        println!("position: {:.3} s", self.stage.position());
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
        self.close_at = self.options.exit_after.map(|time| Instant::now() + time);
        self.set_title(None);
        self.start_rendering();
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        match event {
            Event::Gpu(Ok(gpu)) => {
                self.gpu = Some(gpu);
                self.start_rendering();
                self.open(self.stage.position());
            }
            Event::Gpu(Err(problem)) => self.show_problem(&problem),
            // The user has already opened something else.
            Event::Opened(number, _) if number != self.opens => {}
            Event::Opened(_, Ok(player)) => {
                self.player = Some(player);
                self.set_title(None);
            }
            Event::Opened(_, Err(problem)) => self.show_problem(&problem),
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
                let Key::Character(text) = &event.logical_key else {
                    return;
                };
                let mut letters = text.chars().flat_map(char::to_lowercase);
                let (Some(key), None) = (letters.next(), letters.next()) else {
                    return;
                };
                let primary = Os::primary_key(self.keys);
                if let Some(command) = commands::from_shortcut(Shortcut { primary, key }) {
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
        match self.close_at {
            Some(time) if time <= Instant::now() => events.exit(),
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
        problem: None,
        current: None,
        opens: 0,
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
            eprintln!("{PRODUCT_NAME}: {problem}");
            ExitCode::FAILURE
        }
    }
}
