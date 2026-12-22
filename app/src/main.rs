// Copyright © 2026 StackBase Inc. All rights reserved.

// Without this, Windows opens a console beside the window. Output still reaches a pipe or file.
#![windows_subsystem = "windows"]

mod options;

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use medium_core::PRODUCT_NAME;
use medium_core::commands::{self, Command, Shortcut};
use medium_core::formats;
use medium_platform::{Os, Place, Platform};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState};
use winit::window::{Window, WindowId};

use options::Options;

struct App {
    options: Options,
    window: Option<Window>,
    keys: ModifiersState,
    close_at: Option<Instant>,
    /// Why the program ends with an error.
    problem: Option<String>,
}

impl App {
    fn run(&mut self, events: &ActiveEventLoop, command: Command) {
        match command {
            Command::Open(path) => self.open(&path),
            Command::Quit => events.exit(),
        }
    }

    fn open(&mut self, path: &Path) {
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy();
        let found = match formats::identify_file(path) {
            Ok(Some(format)) => format!("{} ({:?})", format.name, format.kind),
            Ok(None) => "format not recognised".into(),
            Err(error) => format!("can't open: {error}"),
        };
        println!("{name}: {found}");
        if let Some(window) = &self.window {
            window.set_title(&format!("{name}: {found} - {PRODUCT_NAME}"));
        }
    }
}

impl ApplicationHandler for App {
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
            Ok(window) => {
                window.set_visible(true);
                self.window = Some(window);
            }
            Err(error) => {
                self.problem = Some(format!("can't open a window: {error}"));
                return events.exit();
            }
        }
        self.close_at = self.options.exit_after.map(|time| Instant::now() + time);
        if let Some(command) = self.options.command.take() {
            self.run(events, command);
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.run(events, Command::Quit),
            WindowEvent::DroppedFile(path) => self.run(events, Command::Open(path)),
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

fn start(options: Options) -> Result<(), String> {
    let mut builder = EventLoop::builder();
    Os::prepare(&mut builder, options.place);
    let events = builder.build().map_err(|e| e.to_string())?;
    let mut app = App {
        options,
        window: None,
        keys: ModifiersState::empty(),
        close_at: None,
        problem: None,
    };
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.problem.map_or(Ok(()), Err)
}

fn main() -> ExitCode {
    match Options::parse(std::env::args_os().skip(1)).and_then(start) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{PRODUCT_NAME}: {problem}");
            ExitCode::FAILURE
        }
    }
}
