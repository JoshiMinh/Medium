// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The history file and that of the bookmarks: read at the start and before a file opens, and
//! written on a thread of its own a moment after something happened. Several windows share it, so
//! each writes only what happened in it, under a lock.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use medium_core::bookmarks::{self, Bookmarks};
use medium_core::history::{Change, Contents, History};

use crate::files;
use crate::messages::warn;

/// How long to wait for further changes before they are written.
const PATIENCE: Duration = Duration::from_secs(1);

/// Several times what the longest history needs.
const MOST_BYTES: u64 = 8 << 20;

/// How long to wait for another window that is writing.
const LOCK_PATIENCE: Duration = Duration::from_secs(2);
const LOCK_STEP: Duration = Duration::from_millis(10);

/// What one of these files holds.
pub trait Document: Default + Send + 'static {
    type Change: Clone + PartialEq + Send + 'static;
    /// What the user reads if something is wrong with it.
    const NAME: &'static str;
    fn read(bytes: &[u8]) -> Contents<Self>;
    fn write(&self) -> String;
    fn apply(&mut self, change: &Self::Change);
    /// Whether this forgets everything.
    fn is_clear(change: &Self::Change) -> bool;
}

impl Document for History {
    type Change = Change;
    const NAME: &'static str = "history";

    fn read(bytes: &[u8]) -> Contents<Self> {
        History::read(bytes)
    }

    fn write(&self) -> String {
        History::write(self)
    }

    fn apply(&mut self, change: &Change) {
        History::apply(self, change);
    }

    fn is_clear(change: &Change) -> bool {
        *change == Change::Clear
    }
}

impl Document for Bookmarks {
    type Change = bookmarks::Change;
    const NAME: &'static str = "list of bookmarks";

    fn read(bytes: &[u8]) -> Contents<Self> {
        Bookmarks::read(bytes)
    }

    fn write(&self) -> String {
        Bookmarks::write(self)
    }

    fn apply(&mut self, change: &bookmarks::Change) {
        Bookmarks::apply(self, change);
    }

    fn is_clear(change: &bookmarks::Change) -> bool {
        *change == bookmarks::Change::Clear
    }
}

/// What happened and is not in the file yet.
type Pending<D> = Arc<Mutex<Vec<<D as Document>::Change>>>;

/// Hears why nothing can be written, once.
type Report = Box<dyn Fn(String) + Send>;

#[derive(Default)]
pub struct Store<D: Document = History> {
    /// Without one, everything is forgotten when the program ends.
    file: Option<PathBuf>,
    /// The file and what happened since.
    known: D,
    pending: Pending<D>,
    due: Option<Instant>,
    writer: Option<(Sender<()>, JoinHandle<()>)>,
    /// Given to the writer when it starts.
    report: Option<Report>,
}

impl<D: Document> Store<D> {
    /// Also returns what is wrong with the file.
    pub fn open(
        file: Option<PathBuf>,
        report: impl Fn(String) + Send + 'static,
    ) -> (Self, Option<String>) {
        let mut store = Self {
            file,
            report: Some(Box::new(report)),
            ..Self::default()
        };
        let problem = store.refresh();
        (store, problem)
    }

    pub fn known(&self) -> &D {
        &self.known
    }

    /// Reads the file again, because another window may have changed it. Returns what is wrong
    /// with it, and then keeps what was known.
    pub fn refresh(&mut self) -> Option<String> {
        let file = self.file.as_ref()?;
        let contents = files::read(file, MOST_BYTES).map(|bytes| D::read(&bytes));
        let (mut known, problem) = match contents {
            Ok(Contents::Read(known, 0)) => (known, None),
            Ok(Contents::Read(known, _)) => {
                let problem = format!("a part of the {} can't be read", D::NAME);
                (known, Some(problem))
            }
            Ok(Contents::Newer) => return Some(newer::<D>()),
            Ok(Contents::Unknown) => return Some(format!("the {} is damaged", D::NAME)),
            Err(problem) => return Some(format!("the {} can't be read: {problem}", D::NAME)),
        };
        for change in self.pending.lock().unwrap().iter() {
            known.apply(change);
        }
        self.known = known;
        problem
    }

    /// Something happened.
    pub fn note(&mut self, change: D::Change) {
        self.known.apply(&change);
        if self.file.is_some() {
            self.pending.lock().unwrap().push(change);
            self.due.get_or_insert_with(|| Instant::now() + PATIENCE);
        }
    }

    /// When to call `save`.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Has what happened written.
    pub fn save(&mut self) {
        self.due = None;
        let Some(file) = &self.file else {
            return;
        };
        if self.writer.is_none() && self.pending.lock().unwrap().is_empty() {
            return;
        }
        if self.writer.is_none() {
            let (send, signals) = channel();
            let (file, pending) = (file.clone(), self.pending.clone());
            let report = self.report.take();
            let work = move || keep_writing::<D>(&file, &pending, &signals, report);
            let thread = std::thread::Builder::new().name(D::NAME.into());
            match thread.spawn(work) {
                Ok(thread) => self.writer = Some((send, thread)),
                Err(problem) => {
                    return warn(format_args!("the {} can't be saved: {problem}", D::NAME));
                }
            }
        }
        if let Some((send, _)) = &self.writer {
            let _ = send.send(());
        }
    }

    /// Writes what is left and waits until it is done.
    pub fn close(&mut self) {
        self.save();
        if let Some((send, thread)) = self.writer.take() {
            drop(send);
            let _ = thread.join();
        }
    }
}

fn newer<D: Document>() -> String {
    format!("the {} was written by a newer version", D::NAME)
}

/// The work of the writer thread.
fn keep_writing<D: Document>(
    file: &Path,
    pending: &Pending<D>,
    signals: &Receiver<()>,
    mut report: Option<Report>,
) {
    let mut write_pending = || {
        let changes = pending.lock().unwrap().clone();
        if changes.is_empty() {
            return;
        }
        match write::<D>(file, &changes) {
            // More may have happened meanwhile, after these.
            Ok(()) => drop(pending.lock().unwrap().drain(..changes.len())),
            Err(problem) => {
                let problem = format!("the {} can't be saved: {problem}", D::NAME);
                warn(&problem);
                if let Some(report) = report.take() {
                    report(problem);
                }
            }
        }
    };
    while signals.recv().is_ok() {
        // One writing is enough for all that came.
        while signals.try_recv().is_ok() {}
        write_pending();
    }
}

/// Applies changes to what the file holds now.
fn write<D: Document>(file: &Path, changes: &[D::Change]) -> Result<(), String> {
    let folder = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    // Held until the end.
    let _lock = lock(file)?;
    // Nothing from before the last clearing is wanted, not even what can't be read.
    let cleared = changes.iter().rposition(D::is_clear);
    let mut known = match cleared {
        Some(_) => {
            for copy in beside(file, "damaged") {
                fs::remove_file(copy).map_err(|e| e.to_string())?;
            }
            D::default()
        }
        None => load::<D>(file)?,
    };
    for change in &changes[cleared.unwrap_or(0)..] {
        known.apply(change);
    }
    // Left behind by a window that crashed while it wrote.
    for unfinished in beside(file, "new") {
        let _ = fs::remove_file(unfinished);
    }
    files::replace(file, known.write().as_bytes())
}

/// Reads the file before it is replaced. What can't be read is kept in a copy.
fn load<D: Document>(file: &Path) -> Result<D, String> {
    let bytes = files::read(file, MOST_BYTES)?;
    let (known, damaged) = match D::read(&bytes) {
        Contents::Read(known, 0) => return Ok(known),
        Contents::Read(known, _) => (known, true),
        Contents::Unknown => (D::default(), true),
        Contents::Newer => return Err(newer::<D>()),
    };
    if damaged {
        keep_copy(file, &bytes)?;
    }
    Ok(known)
}

/// Writes the bytes into the first free file of `history.damaged`, `history.damaged2` and so on.
fn keep_copy(file: &Path, bytes: &[u8]) -> Result<(), String> {
    for number in 1..10 {
        let end = if number == 1 {
            "damaged".into()
        } else {
            format!("damaged{number}")
        };
        let copy = file.with_extension(end);
        if !copy.exists() {
            return files::replace(&copy, bytes);
        }
    }
    Err("there are too many damaged copies of it".into())
}

/// The files beside the history that are named after it and whose ending starts like this.
fn beside(file: &Path, ending: &str) -> Vec<PathBuf> {
    let (Some(folder), Some(stem)) = (file.parent(), file.file_stem()) else {
        return Vec::new();
    };
    let prefix = format!("{}.", stem.to_string_lossy());
    let is_one = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        name.starts_with(&prefix) && extension.starts_with(ending) && path != file
    };
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(is_one).collect()
}

/// Keeps other windows from writing until the returned file is closed.
fn lock(file: &Path) -> Result<File, String> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file.with_extension("lock"))
        .map_err(|e| e.to_string())?;
    let asked = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if asked.elapsed() < LOCK_PATIENCE => {
                std::thread::sleep(LOCK_STEP);
            }
            Err(TryLockError::WouldBlock) => return Err("another program holds it".into()),
            Err(TryLockError::Error(error)) => return Err(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use medium_core::formats::Kind;
    use medium_core::history::Record;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("medium-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn open(file: &Path) -> Store<History> {
        Store::open(Some(file.into()), |_| {}).0
    }

    fn seen(path: &str, opened: u64) -> Change {
        Change::Seen(Record {
            path: path.into(),
            kind: Kind::Video,
            opened,
            start: 0.0,
            position: 0.0,
            duration: 0.0,
            list: None,
            count: 0,
        })
    }

    /// The paths in the file.
    fn paths(file: &Path) -> Vec<String> {
        let store = open(file);
        let records = store.known().records().iter();
        let mut paths: Vec<_> = records
            .map(|record| record.path.display().to_string())
            .collect();
        paths.sort();
        paths
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn two_windows_keep_what_the_other_one_wrote() {
        let folder = folder("history");
        let file = folder.join("new folder").join("history.txt");
        let mut first = open(&file);
        let mut second = open(&file);
        first.save();
        assert!(!file.exists(), "nothing happened");
        first.note(seen("a", 1));
        assert!(first.due().is_some());
        first.close();
        assert!(first.due().is_none());
        second.note(seen("b", 2));
        second.close();
        assert_eq!(paths(&file), ["a", "b"]);
        assert_eq!(
            names(file.parent().unwrap()),
            ["history.lock", "history.txt"]
        );
        // The second one learns about the first before it opens something.
        assert_eq!(second.known().records().len(), 1);
        assert_eq!(second.refresh(), None);
        assert_eq!(second.known().records().len(), 2);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn many_writers_at_once_lose_nothing() {
        let folder = folder("busy-history");
        let file = folder.join("history.txt");
        std::thread::scope(|threads| {
            for writer in 0..8 {
                let file = &file;
                threads.spawn(move || {
                    for i in 0..10 {
                        let change = [seen(&format!("{writer}-{i}"), i)];
                        // Writers that never pause, unlike windows, can pass one over for longer
                        // than the patience. The program keeps the change and tries again.
                        let mut tries = 1;
                        while let Err(problem) = write::<History>(file, &change) {
                            assert_eq!(problem, "another program holds it");
                            assert!(tries < 30, "the lock never became free");
                            tries += 1;
                        }
                    }
                });
            }
        });
        assert_eq!(paths(&file).len(), 80);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn waits_for_the_lock_and_then_gives_up() {
        let folder = folder("locked-history");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("history.txt");
        let held = lock(&file).unwrap();
        let asked = Instant::now();
        assert!(write::<History>(&file, &[seen("a", 1)]).is_err());
        assert!(asked.elapsed() >= LOCK_PATIENCE);
        drop(held);
        write::<History>(&file, &[seen("a", 1)]).unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn keeps_a_copy_of_what_is_damaged_until_the_history_is_cleared() {
        let folder = folder("damaged-history");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("history.txt");
        let good = "video\t1\t0\t0\t0\t0\ta\t";
        let damaged = format!("history 1\n{good}\nhalf a li");
        fs::write(&file, &damaged).unwrap();
        // Also what a crashed window left behind.
        fs::write(folder.join("history.999.new"), "half").unwrap();
        fs::write(folder.join("settings.toml"), "").unwrap();

        let (mut store, problem) = Store::<History>::open(Some(file.clone()), |_| {});
        assert!(problem.unwrap().contains("a part of the history"));
        assert_eq!(store.known().records().len(), 1);
        store.note(seen("b", 2));
        store.close();
        assert_eq!(paths(&file), ["a", "b"]);
        let copy = folder.join("history.damaged");
        assert_eq!(fs::read_to_string(&copy).unwrap(), damaged);

        // Garbage is moved out of the way too, and the first copy stays.
        fs::write(&file, b"\0\0\0\0").unwrap();
        write::<History>(&file, &[seen("c", 3)]).unwrap();
        assert_eq!(paths(&file), ["c"]);
        assert_eq!(fs::read_to_string(&copy).unwrap(), damaged);
        assert_eq!(fs::read(folder.join("history.damaged2")).unwrap(), [0; 4]);

        write::<History>(&file, &[seen("d", 4), Change::Clear, seen("e", 5)]).unwrap();
        assert_eq!(paths(&file), ["e"]);
        assert_eq!(
            names(&folder),
            ["history.lock", "history.txt", "settings.toml"]
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn leaves_the_file_of_a_newer_version_alone() {
        let folder = folder("newer-history");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("history.txt");
        fs::write(&file, "history 2\nsomething new").unwrap();
        let (complain, complaints) = channel();
        let report = move |problem| complain.send(problem).unwrap();
        let (mut store, problem) = Store::<History>::open(Some(file.clone()), report);
        assert!(problem.unwrap().contains("newer version"));
        store.note(seen("a", 1));
        store.save();
        store.note(seen("b", 2));
        store.close();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "history 2\nsomething new"
        );
        assert_eq!(complaints.try_iter().count(), 1);
        // The user can still remove everything.
        store = open(&file);
        store.note(Change::Clear);
        store.close();
        assert_eq!(fs::read_to_string(&file).unwrap(), "history 1\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn without_a_file_it_only_remembers_until_the_end() {
        let (mut store, problem) = Store::<History>::open(None, |_| {});
        store.note(seen("a", 1));
        assert_eq!(problem, None);
        assert_eq!(store.known().records().len(), 1);
        assert!(store.due().is_none());
        store.close();
    }
}
