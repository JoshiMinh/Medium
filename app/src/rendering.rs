// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The render thread. It alone touches the window's surface, and it never waits for the window's
//! own thread.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread::JoinHandle;

use medium_platform::{Os, Platform};
use medium_render::{Gpu, Screen};
use winit::window::Window;

use crate::stage::{Stage, Task};

pub enum Report {
    /// The window has something to show, if only black. Comes once.
    Ready,
    /// The last picture of the file was drawn.
    End,
    /// The GPU stopped working. The thread has ended.
    GpuLost(String),
    /// Drawing is impossible. The thread has ended.
    Failed(String),
}

pub struct Rendering {
    stage: Arc<Stage>,
    thread: Option<JoinHandle<()>>,
}

impl Rendering {
    /// With `needs_cover`, the window stays empty until the stage has something to lay over it.
    pub fn start(
        gpu: Arc<Gpu>,
        window: Arc<Window>,
        stage: Arc<Stage>,
        needs_cover: bool,
        report: impl Fn(Report) + Send + 'static,
    ) -> Result<Self, String> {
        let surface = gpu.surface(window.clone())?;
        stage.reopen();
        let shared = stage.clone();
        let thread = std::thread::Builder::new()
            .name("render".into())
            .spawn(move || {
                Os::hurry_thread();
                let size = window.inner_size().into();
                let draw = || {
                    Screen::new(gpu.clone(), surface, size)
                        .and_then(|screen| run(screen, needs_cover, &window, &shared, &report))
                };
                // wgpu panics if the GPU is lost at the wrong moment. Nothing that was in use
                // then is used again.
                let result = catch_unwind(AssertUnwindSafe(draw));
                // A lost GPU makes everything else fail too, so ask about it first.
                match (gpu.problem(), result) {
                    (Some(problem), _) => report(Report::GpuLost(problem)),
                    (None, Err(_)) => report(Report::GpuLost("drawing stopped".into())),
                    (None, Ok(Err(problem))) => report(Report::Failed(problem)),
                    (None, Ok(Ok(()))) => {}
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            stage,
            thread: Some(thread),
        })
    }
}

impl Drop for Rendering {
    fn drop(&mut self) {
        self.stage.quit();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Returns when asked to quit, or when the GPU has a problem.
fn run(
    mut screen: Screen,
    needs_cover: bool,
    window: &Window,
    stage: &Stage,
    report: &impl Fn(Report),
) -> Result<(), String> {
    if needs_cover {
        screen.cover(stage.first_cover().as_ref());
    }
    screen.draw(|| {});
    report(Report::Ready);
    while !screen.has_problem() {
        match stage.next() {
            Task::Draw {
                resize,
                clear,
                cover,
                beside,
                lens,
                side,
                overlay,
                frame,
                generation,
            } => {
                if let Some(size) = resize {
                    screen.resize(size);
                }
                if let Some(cover) = cover {
                    screen.cover(cover.as_ref());
                }
                screen.reserve(side);
                if let Some(beside) = beside {
                    screen.compare(beside);
                }
                if let Some(lens) = lens {
                    screen.look(lens);
                }
                if let Some(overlay) = overlay {
                    screen.lay_on(overlay.as_deref());
                }
                let time = frame.as_ref().map(|f| f.time);
                if clear || frame.is_some() {
                    screen.show(frame.map(|f| f.content))?;
                }
                screen.draw(|| window.pre_present_notify());
                if lens.is_some() {
                    stage.looked();
                }
                // A hidden window shows nothing, but its time goes on.
                if let Some(time) = time {
                    stage.shown(generation, time);
                }
            }
            Task::ReportEnd => report(Report::End),
            Task::Quit => break,
        }
    }
    Ok(())
}
