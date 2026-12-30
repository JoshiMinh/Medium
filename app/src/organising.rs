// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Deletes, renames and moves the open file, and takes that back.

use medium_core::i18n::{tr, trf};
use std::io;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, UNIX_EPOCH};

use medium_core::PRODUCT_NAME;
use medium_core::folder::Folder;
use medium_core::history::Change;
use medium_core::naming;
use medium_core::playlist::Entry;
use medium_core::queue::Queue;
use medium_platform::{Os, Place, Platform, choose_folder, move_file, recycle, restore};
use medium_ui::Page;

use crate::messages::warn;
use crate::opening::Opened;
use crate::{App, Event, Shown, sentence};

/// How long to try again while someone still reads the file.
const PATIENCE: Duration = Duration::from_secs(3);
const TRY_AGAIN: Duration = Duration::from_millis(50);

/// How long `--exit-after` leaves the window open after a job, so what it led to can happen.
const SETTLE: Duration = Duration::from_secs(2);

/// What a thread does with a file.
pub enum Job {
    Recycle(PathBuf),
    Move {
        from: PathBuf,
        to: PathBuf,
        /// It takes an earlier one back.
        undoes: bool,
    },
    Restore {
        path: PathBuf,
        since: i64,
    },
}

/// What can be taken back.
pub enum Done {
    Recycled { path: PathBuf, since: i64 },
    Moved { from: PathBuf, to: PathBuf },
}

impl Job {
    /// The file that it takes away from where it is.
    fn path(&self) -> &Path {
        match self {
            Self::Recycle(path) | Self::Restore { path, .. } => path,
            Self::Move { from, .. } => from,
        }
    }

    fn run(&self) -> Result<(), String> {
        let asked = Instant::now();
        loop {
            let (result, is_final) = match self {
                Self::Recycle(path) => (recycle(path), !path.exists()),
                Self::Restore { path, since } => (restore(path, *since), true),
                Self::Move { from, to, .. } => match move_file(from, to) {
                    Ok(()) => (Ok(()), true),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        (Err("there is already a file with that name".into()), true)
                    }
                    Err(error) => (Err(error.to_string()), !from.exists()),
                },
            };
            if result.is_ok() || is_final || asked.elapsed() > PATIENCE {
                return result;
            }
            std::thread::sleep(TRY_AGAIN);
        }
    }
}

/// A job that ended.
pub struct Finished {
    job: Job,
    result: Result<(), String>,
    /// When the file that was shown after the job started was asked for. Nothing if the job was not
    /// about the open file.
    left: Option<Instant>,
    /// Where it played, if it did.
    time: Option<f64>,
    since: i64,
}

#[derive(Default)]
pub struct Organising {
    /// The last one is taken back first.
    done: Vec<Done>,
    /// The files that threads work on.
    busy: Vec<(PathBuf, JoinHandle<()>)>,
    /// An undo was asked for while they did.
    undo_waits: bool,
    /// The folder that a file was moved into last.
    moved_to: Option<PathBuf>,
    /// The file whose new name the user is typing.
    pub renaming: Option<PathBuf>,
}

impl Organising {
    /// Whether a file is being deleted, renamed or moved.
    pub fn is_busy(&self) -> bool {
        !self.busy.is_empty()
    }

    /// Waits for the threads, so that the program doesn't end in the middle of a move.
    pub fn finish(&mut self) {
        for (_, thread) in self.busy.drain(..) {
            let _ = thread.join();
        }
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl App {
    /// The open file, if the user may change it. Says why not.
    fn changeable(&mut self) -> Option<PathBuf> {
        if self.are_settings_open() {
            return None;
        }
        let current = self.current.as_ref()?;
        if self.queue.is_playlist() || current.start != 0.0 || current.end.is_some() {
            self.note(tr("Files can't be changed from a playlist").into());
            return None;
        }
        let path = current.path.clone();
        if self.organising.busy.iter().any(|(busy, _)| *busy == path) || !path.is_file() {
            return None;
        }
        Some(path)
    }

    pub fn delete(&mut self) {
        if let Some(path) = self.changeable() {
            self.start_job(Job::Recycle(path));
        }
    }

    /// Opens the box for a new name, or closes it.
    pub fn rename_box(&mut self) {
        if self.organising.renaming.take().is_none() && self.controls.is_open() {
            self.organising.renaming = self.changeable();
        }
    }

    pub fn rename_to(&mut self, typed: &str) {
        let Some(from) = self.changeable() else {
            return;
        };
        let name = match naming::new_name(typed, &from) {
            Ok(name) => name,
            Err(problem) => return self.note(problem.into()),
        };
        self.organising.renaming = None;
        let to = from.with_file_name(name);
        if to != from {
            let undoes = false;
            self.start_job(Job::Move { from, to, undoes });
        }
    }

    pub fn choose_folder(&mut self) {
        let Some(path) = self.changeable() else {
            return;
        };
        let Some(window) = &self.window else {
            return;
        };
        if self.choosing || self.options.place == Place::Background {
            return;
        }
        self.choosing = true;
        let events = self.events.clone();
        choose_folder(window, move |folder| {
            let _ = events.send_event(Event::Folder(path, folder));
        });
    }

    /// The user chose a folder for a file, which may not be the open one any more.
    pub fn move_into(&mut self, path: PathBuf, folder: PathBuf) {
        let Some(name) = path.file_name() else {
            return;
        };
        let to = folder.join(name);
        self.organising.moved_to = Some(folder);
        if to != path {
            let undoes = false;
            self.start_job(Job::Move {
                from: path,
                to,
                undoes,
            });
        }
    }

    pub fn move_to(&mut self, folder: PathBuf) {
        if let Some(path) = self.changeable() {
            self.move_into(path, folder);
        }
    }

    pub fn move_again(&mut self) {
        match self.organising.moved_to.clone() {
            Some(folder) => self.move_to(folder),
            None => self.choose_folder(),
        }
    }

    pub fn undo(&mut self) {
        if self.are_settings_open() {
            return;
        }
        // A job that still runs would be taken back out of turn, so this waits for it.
        if !self.organising.busy.is_empty() {
            self.organising.undo_waits = true;
            return;
        }
        let Some(done) = self.organising.done.pop() else {
            return self.note(tr("There is nothing to undo").into());
        };
        self.start_job(match done {
            Done::Recycled { path, since } => Job::Restore { path, since },
            Done::Moved { from, to } => Job::Move {
                from: to,
                to: from,
                undoes: true,
            },
        });
    }

    fn start_job(&mut self, job: Job) {
        let path = job.path().to_path_buf();
        let is_open = self
            .current
            .as_ref()
            .is_some_and(|current| current.path == path);
        let (mut old, mut time) = (None, None);
        if is_open {
            self.abandon_key();
            self.keep_position();
            time = self.has_time().then(|| self.stage.position());
            // Whatever still reads it, stops.
            self.turns.ask();
            self.subtitles.close();
            self.filmstrip.hold();
            self.dragging = None;
            self.organising.renaming = None;
            old = self.file.take();
            // What leaves the folder makes way for the next one. A new name stays.
            let renames =
                matches!(&job, Job::Move { from, to, .. } if from.parent() == to.parent());
            if !renames {
                self.leave_file(&path);
            }
        }
        let left = is_open.then(|| self.asked());
        let since = UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs() as i64);
        let events = self.events.clone();
        let thread = std::thread::spawn(move || {
            // Open decoders would stand in the way.
            drop::<Option<Opened>>(old);
            let result = job.run();
            let finished = Finished {
                job,
                result,
                left: left.flatten(),
                time,
                since,
            };
            let _ = events.send_event(Event::Changed(finished));
        });
        self.organising.busy.push((path, thread));
    }

    fn asked(&self) -> Option<Instant> {
        self.current.as_ref().map(|current| current.asked)
    }

    /// Shows the file after this one, or else the one before it, or else the start page.
    fn leave_file(&mut self, path: &Path) {
        let forward = self.queue.neighbour(true).filter(|next| next.path != path);
        let forward = forward.is_some() || self.queue.neighbour(false).is_none();
        let next = self.queue.neighbour(forward).cloned();
        let next = next.filter(|next| next.path != path);
        if next.is_some() {
            self.queue.step(forward);
        }
        self.queue.remove(path);
        match next {
            Some(next) => {
                self.forward = forward;
                self.open_new(next, true);
            }
            None => {
                self.current = None;
                self.kept_at = None;
                self.queue = Queue::new(false, false);
                self.stage.clear();
                self.shown = Shown {
                    page: Some(Page::Start),
                    ..Shown::default()
                };
                self.set_title(None);
            }
        }
    }

    /// A job has ended.
    pub fn changed(&mut self, finished: Finished) {
        // After a failure, an undo would take back something from before.
        self.organising.undo_waits &= finished.result.is_ok();
        self.follow_job(finished);
        let settled = Instant::now() + SETTLE;
        self.close_at = self.close_at.map(|at| at.max(settled));
        if self.organising.busy.is_empty() && std::mem::take(&mut self.organising.undo_waits) {
            self.undo();
        }
    }

    /// Shows what a job did, or why it could not.
    fn follow_job(&mut self, finished: Finished) {
        let Finished {
            job,
            result,
            left,
            time,
            since,
        } = finished;
        self.organising.busy.retain(|(path, _)| path != job.path());
        let still_there = left.is_some() && self.asked() == left;
        if let Err(problem) = result {
            let name = file_name(job.path());
            warn(format_args!("{PRODUCT_NAME}: {name}: {problem}"));
            self.note(sentence(&format!("{name}: {problem}")));
            // It can be tried again.
            match job {
                Job::Restore { path, since } => {
                    self.organising.done.push(Done::Recycled { path, since });
                }
                Job::Move {
                    from,
                    to,
                    undoes: true,
                } => self
                    .organising
                    .done
                    .push(Done::Moved { from: to, to: from }),
                Job::Recycle(path) | Job::Move { from: path, .. } => {
                    // Back to the file that could not be changed.
                    if still_there || (left.is_some() && self.current.is_none()) {
                        self.open_file(path, time);
                    }
                }
            }
            return;
        }
        match job {
            Job::Recycle(path) => {
                self.forget_file(&path);
                self.bookmarks.set_aside(&path);
                self.list_again(&path);
                let (name, key) = (file_name(&path), Os::PRIMARY_KEY);
                self.note(trf(
                    "{} is in the Recycle Bin. {}+Z brings it back",
                    &[&name, &key],
                ));
                self.organising.done.push(Done::Recycled { path, since });
            }
            Job::Restore { path, .. } => {
                self.note(trf("{} is back", &[&file_name(&path)]));
                self.bookmarks.put_back(&path);
                self.open_file(path, None);
            }
            Job::Move { from, to, undoes } => {
                self.forget_file(&from);
                if self.remembers() {
                    self.bookmarks.moved(&from, &to);
                }
                let is_rename = from.parent() == to.parent();
                if is_rename {
                    self.queue.replace(&from, &to);
                } else {
                    self.list_again(&from);
                }
                if undoes {
                    self.note(trf("{} is back", &[&file_name(&to)]));
                    self.open_file(to, time);
                    return;
                }
                self.note(match to.parent() {
                    Some(folder) if !is_rename => trf("Moved to {}", &[&file_name(folder)]),
                    _ => trf("Renamed to {}", &[&file_name(&to)]),
                });
                if is_rename && still_there {
                    self.open_file(to.clone(), time);
                }
                self.organising.done.push(Done::Moved { from, to });
            }
        }
    }

    /// A file has left. The folder may have been listed while it was still there.
    fn list_again(&mut self, gone: &Path) {
        let Some(current) = self.current.as_ref().filter(|c| c.path != gone) else {
            return;
        };
        if self.queue.is_playlist() {
            return;
        }
        let (path, number) = (current.path.clone(), self.turns.current());
        self.queue.remove(gone);
        let events = self.events.clone();
        std::thread::spawn(move || {
            let _ = events.send_event(Event::Listed(number, Folder::around(&path)));
        });
    }

    /// What was recorded about a file under its old place no longer holds.
    fn forget_file(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
        self.history.note(Change::Forget(path));
    }

    /// Opens a file of this folder or another, where it played if it did.
    fn open_file(&mut self, path: PathBuf, time: Option<f64>) {
        let entry = self.queue.find(&path).cloned();
        let entry = entry.unwrap_or_else(|| Entry::file(path));
        match time {
            Some(time) => self.open_from(entry, time),
            None => self.open_new(entry, true),
        }
    }
}
