// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The queue of conversions. It does one at a time on a thread of its own, and goes on when the
//! panel closes or another file opens.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use medium_core::clock;
use medium_core::i18n::{tr, trf};
use medium_core::jobs::{Jobs, State};
use medium_edit::{Change, Output, Picture, USUAL_QUALITY};
use medium_media::Encoding;
use medium_ui::{QueueRow, QueueView};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

use crate::{App, Event, panels, tools};

/// How long the program asks again before it quits and drops what is left.
const ASKS: Duration = Duration::from_secs(5);

/// Where a job of a batch puts its file, and under which name without extension.
#[derive(Clone, Debug)]
pub struct Naming {
    /// Without one, beside the original.
    pub folder: Option<PathBuf>,
    pub stem: String,
}

/// One file to convert. Without a naming, the new one gets a free name beside it.
#[derive(Clone, Debug)]
pub struct Job {
    pub input: PathBuf,
    /// The extension of the new file.
    pub format: &'static str,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub encoding: Encoding,
    pub naming: Option<Naming>,
    /// A picture, rather than video or sound.
    pub picture: bool,
}

/// What the thread of a job tells.
pub enum Message {
    Progress(u64, f64),
    /// The name of the new file.
    Done(u64, Result<String, String>),
}

/// Holds or stops the work on a thread.
#[derive(Default)]
struct Control {
    stop: AtomicBool,
    paused: Mutex<bool>,
    changed: Condvar,
}

impl Control {
    fn set_paused(&self, paused: bool) {
        *self.paused.lock().unwrap_or_else(PoisonError::into_inner) = paused;
        self.changed.notify_all();
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        // Under the lock, so that a thread about to wait does not miss it.
        let _paused = self.paused.lock().unwrap_or_else(PoisonError::into_inner);
        self.changed.notify_all();
    }

    /// Waits while paused. Returns false once the work should stop.
    fn go_on(&self) -> bool {
        let paused = self.paused.lock().unwrap_or_else(PoisonError::into_inner);
        let stopped = || self.stop.load(Ordering::Relaxed);
        let waited = self
            .changed
            .wait_while(paused, |paused| *paused && !stopped());
        drop(waited);
        !stopped()
    }
}

struct Worker {
    control: Arc<Control>,
    thread: JoinHandle<()>,
    /// How long it has worked, without the pauses.
    worked: Duration,
    since: Option<Instant>,
}

#[derive(Default)]
pub struct Converter {
    jobs: Jobs<Job>,
    worker: Option<Worker>,
    /// Until when closing the window again quits.
    asked: Option<Instant>,
}

impl Drop for Converter {
    fn drop(&mut self) {
        // Nothing half-finished stays.
        if let Some(worker) = self.worker.take() {
            worker.control.stop();
            let _ = worker.thread.join();
        }
    }
}

impl Converter {
    /// Whether files are still being converted.
    pub fn is_busy(&self) -> bool {
        self.jobs.left() > 0
    }

    pub fn add(&mut self, jobs: Vec<Job>, events: &EventLoopProxy<Event>) {
        for job in jobs {
            self.jobs.add(job);
        }
        self.start_next(events);
    }

    fn start_next(&mut self, events: &EventLoopProxy<Event>) {
        if self.worker.is_some() {
            return;
        }
        while let Some((id, job)) = self.jobs.start() {
            let (job, events) = (job.clone(), events.clone());
            let control = Arc::new(Control::default());
            let asked = control.clone();
            let thread = std::thread::Builder::new()
                .name("convert".into())
                .spawn(move || {
                    let tell = |message| {
                        let _ = events.send_event(Event::Converting(message));
                    };
                    // The queue hears of every end, or it would wait for ever.
                    let done = crate::crashes::contained(|| {
                        run(&job, &asked, &|part| tell(Message::Progress(id, part)))
                    });
                    tell(Message::Done(id, done));
                });
            match thread {
                Ok(thread) => {
                    self.worker = Some(Worker {
                        control,
                        thread,
                        worked: Duration::ZERO,
                        since: Some(Instant::now()),
                    });
                    return;
                }
                Err(problem) => self.jobs.finish(id, Err(problem.to_string())),
            }
        }
    }

    /// Takes what a thread told, and returns what to say about it.
    fn take(&mut self, message: Message, events: &EventLoopProxy<Event>) -> Option<String> {
        match message {
            Message::Progress(id, part) => {
                self.jobs.progress(id, part);
                None
            }
            Message::Done(id, done) => {
                if let Some(worker) = self.worker.take() {
                    let _ = worker.thread.join();
                }
                let said = match &done {
                    Ok(name) => Some(trf("Saved {}", &[name])),
                    // Whoever stopped it knows.
                    Err(problem) if problem == "stopped" => None,
                    Err(problem) => Some(crate::sentence(problem)),
                };
                self.jobs.finish(id, done.map(drop));
                self.start_next(events);
                said
            }
        }
    }

    fn toggle_pause(&mut self, events: &EventLoopProxy<Event>) {
        let paused = !self.jobs.is_paused();
        self.jobs.set_paused(paused);
        let paused = self.jobs.is_paused();
        if let Some(worker) = &mut self.worker {
            worker.control.set_paused(paused);
            match (paused, worker.since) {
                (true, Some(since)) => {
                    worker.worked += since.elapsed();
                    worker.since = None;
                }
                (false, None) => worker.since = Some(Instant::now()),
                _ => {}
            }
        }
        self.start_next(events);
    }

    fn cancel(&mut self, id: u64) {
        if self.jobs.cancel(id)
            && let Some(worker) = &self.worker
        {
            worker.control.stop();
        }
    }

    fn cancel_all(&mut self) {
        if self.jobs.cancel_all().is_some()
            && let Some(worker) = &self.worker
        {
            worker.control.stop();
        }
    }

    /// What a panel shows of the queue.
    pub fn view(&self) -> QueueView {
        let rows = self.jobs.items().iter().map(|item| {
            let name = item.job.input.file_name().unwrap_or_default();
            QueueRow {
                id: item.id,
                name: format!("{} → {}", name.to_string_lossy(), item.job.format),
                state: match &item.state {
                    State::Waiting => tr("Waiting").into(),
                    State::Running => format!("{}%", (item.progress * 100.0) as u32),
                    State::Done => tr("Done").into(),
                    State::Failed(problem) => crate::sentence(problem),
                    State::Cancelled => tr("Cancelled").into(),
                },
                can_cancel: matches!(item.state, State::Waiting | State::Running),
            }
        });
        let overall = self.jobs.overall();
        let paused = self.jobs.is_paused();
        let mut summary = trf("{} of {} done", &[&overall.finished, &overall.total]);
        if paused {
            summary = format!("{} · {summary}", tr("Paused"));
        } else if let Some(left) = self.time_left() {
            summary = format!(
                "{summary} · {}",
                trf("About {} left", &[&clock::written(left)])
            );
        }
        QueueView {
            rows: rows.collect(),
            summary,
            progress: overall.part,
            paused,
            running: self.jobs.left() > 0,
        }
    }

    /// How long the running job still takes, once that can be told.
    fn time_left(&self) -> Option<f64> {
        let worker = self.worker.as_ref()?;
        let spent = worker.worked + worker.since.map_or(Duration::ZERO, |s| s.elapsed());
        let spent = spent.as_secs_f64();
        let items = self.jobs.items().iter();
        let part = items
            .filter(|item| item.state == State::Running)
            .map(|item| item.progress)
            .next()?;
        (part > 0.05 && spent > 2.0).then(|| spent / part * (1.0 - part))
    }
}

/// Converts one file, on the thread of the job.
fn run(job: &Job, control: &Control, report: &dyn Fn(f64)) -> Result<String, String> {
    if !control.go_on() {
        return Err("stopped".into());
    }
    let output = match &job.naming {
        None => panels::free_name(&job.input, "converted", job.format),
        Some(naming) => {
            let folder = naming.folder.as_deref();
            let folder = folder
                .or_else(|| job.input.parent())
                .unwrap_or(Path::new(""));
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            numbered(folder, &naming.stem, job.format)
        }
    };
    let mut told = Instant::now();
    let mut progress = |part: f64| {
        if told.elapsed() > Duration::from_millis(100) {
            told = Instant::now();
            report(part);
        }
        control.go_on()
    };
    tools::new_file(&output, |to| convert(job, to, &mut progress))?;
    let name = output.file_name().unwrap_or_default();
    Ok(name.to_string_lossy().into_owned())
}

/// The name in `folder`, with a number if it is taken.
fn numbered(folder: &Path, stem: &str, extension: &str) -> PathBuf {
    let mut path = folder.join(format!("{stem}.{extension}"));
    let mut count = 2;
    while path.symlink_metadata().is_ok() {
        path = folder.join(format!("{stem} ({count}).{extension}"));
        count += 1;
    }
    path
}

fn convert(job: &Job, to: &Path, progress: &mut dyn FnMut(f64) -> bool) -> Result<(), String> {
    if job.picture {
        return convert_picture(job, to, progress);
    }
    match job.format {
        "gif" => tools::write_gif(&job.input, to, job.from, job.to, progress).map(drop),
        _ => medium_media::convert(&job.input, to, job.from, job.to, job.encoding, progress),
    }
}

/// A picture is done in one step, so that pause and cancel only come between the steps.
fn convert_picture(
    job: &Job,
    to: &Path,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<(), String> {
    let kind = Output::of(to)?;
    let mut picture = Picture::open(&job.input)?;
    if let Some(side) = job.encoding.largest {
        picture.change(Change::Largest(side))?;
    }
    if !progress(0.5) {
        return Err("stopped".into());
    }
    let file = std::fs::File::create_new(to).map_err(|e| e.to_string())?;
    let quality = job.encoding.quality.unwrap_or(USUAL_QUALITY);
    picture.save(file, kind, quality)
}

impl App {
    pub fn add_conversions(&mut self, jobs: Vec<Job>) {
        self.converter.add(jobs, &self.events);
        self.show_queue();
    }

    /// Hands the queue to the panel, if it is the one that shows it.
    pub fn show_queue(&mut self) {
        let view = self.converter.view();
        self.panels.show_queue(view);
    }

    pub fn converting_message(&mut self, message: Message) {
        let is_done = matches!(message, Message::Done(..));
        if let Some(said) = self.converter.take(message, &self.events) {
            self.note(said);
        }
        self.show_queue();
        if is_done {
            self.panels.refresh_convert();
        }
    }

    pub fn pause_conversions(&mut self) {
        self.converter.toggle_pause(&self.events);
        self.show_queue();
    }

    pub fn cancel_conversion(&mut self, id: u64) {
        self.converter.cancel(id);
        self.show_queue();
    }

    pub fn cancel_conversions(&mut self) {
        self.converter.cancel_all();
        self.show_queue();
    }

    /// Quits, but with files left to convert only when asked twice.
    pub fn quit(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        let asked = self.converter.asked.is_some_and(|until| now < until);
        if self.converter.jobs.left() == 0 || asked {
            return events.exit();
        }
        self.converter.asked = Some(now + ASKS);
        // The question has to be in sight.
        if let Some(window) = &self.window
            && self.options.place == medium_platform::Place::Desktop
            && window.is_minimized() == Some(true)
        {
            window.set_minimized(false);
        }
        let text = tr("Files are still being converted. Close again to quit.");
        self.note = Some((text.into(), now + ASKS));
    }
}
