// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The files beside the open picture: which of them the strip below it shows, and their
//! thumbnails. One thread makes these, only for what the strip shows, the nearest one first. They
//! are kept in memory and nowhere else.
//!
//! While the open picture's neighbours are decoded, it takes only the small pictures that cameras
//! stored in their files, which cost almost nothing.

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Instant, SystemTime};

use medium_core::formats::{self, Kind};
use medium_core::queue::{Entries, Queue};
use medium_images::{Image, thumbnail};
use medium_ui::Tile;

use crate::messages::warn;
use crate::preloads::{self, Preloads};
use crate::viewer;

/// The most memory the thumbnails take together, in bytes.
const MOST_MEMORY: usize = 16 << 20;

/// What a file that has no thumbnail takes, so that there can't be endlessly many.
const EMPTY: usize = 256;

/// How long a file is and when it changed. Another one means another thumbnail.
type Stamp = (u64, Option<SystemTime>);

/// A thumbnail that has been made, or a file that has none.
pub struct Made {
    path: PathBuf,
    stamp: Stamp,
    picture: Option<Arc<Image>>,
}

/// A file whose thumbnail is wanted.
struct Job {
    path: PathBuf,
    /// How the file was when the thumbnail that we have was made.
    known: Option<Stamp>,
}

#[derive(Default)]
struct Waiting {
    /// The one in front is being worked on.
    jobs: VecDeque<Job>,
    /// Whether thumbnails that take a decoding may be made, or only the stored ones.
    may_decode: bool,
}

/// What the app and the thread share.
#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    changed: Condvar,
}

impl Shared {
    fn waiting(&self) -> std::sync::MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Kept {
    stamp: Stamp,
    picture: Option<Arc<Image>>,
    /// The higher, the later the strip showed it.
    used: u64,
}

impl Kept {
    fn memory(&self) -> usize {
        EMPTY + self.picture.as_ref().map_or(0, |image| image.pixels.len())
    }
}

/// What the strip shows a part of.
#[derive(Clone, PartialEq)]
struct Seen {
    entries: Entries,
    /// The open entry, counted from 1.
    open: usize,
    /// How many places there are on each side of the middle.
    reach: usize,
    /// How far the strip is scrolled away from the open entry.
    offset: isize,
}

/// Which thumbnails may be made now.
#[derive(Clone, Copy, Default, PartialEq)]
enum Pace {
    #[default]
    All,
    /// The open picture is visible and its neighbours are being decoded.
    Stored,
    /// The open picture is on its way.
    Nothing,
}

#[derive(Default)]
pub struct Filmstrip {
    shared: Arc<Shared>,
    has_thread: bool,
    seen: Option<Seen>,
    tiles: Arc<[Tile]>,
    /// The file of each place that has one.
    paths: Vec<Option<PathBuf>>,
    kept: HashMap<PathBuf, Kept>,
    /// Bytes that `kept` takes.
    memory: usize,
    /// Counts the times that the strip moved.
    moves: u64,
    offset: isize,
    /// A part of a step of the wheel.
    turned: f64,
    /// The open picture and its neighbours go before the thumbnails.
    pace: Pace,
    /// The thread does not know yet what the strip shows now.
    untold: bool,
    /// When every place of the open file's strip had its thumbnail.
    filled: Option<Instant>,
}

impl Filmstrip {
    /// What to show. Empty without a strip.
    pub fn tiles(&self) -> Arc<[Tile]> {
        self.tiles.clone()
    }

    pub fn is_shown(&self) -> bool {
        !self.tiles.is_empty()
    }

    /// Follows what is open. `reach` says how many places fit on each side, if there is room for
    /// a strip at all. `report` gets the thumbnails on a thread of its own.
    pub fn update(
        &mut self,
        queue: &Queue,
        reach: Option<usize>,
        preloads: &Arc<Preloads>,
        report: impl FnOnce() -> Box<dyn Fn(Made) + Send>,
    ) {
        let place = queue.place().filter(|(_, count)| *count > 1);
        let Some(((open, count), reach)) = place.zip(reach) else {
            if self.seen.take().is_some() {
                self.tiles = Arc::default();
                self.paths.clear();
                self.shared.waiting().jobs.clear();
            }
            return;
        };
        let is_new_file = self
            .seen
            .as_ref()
            .is_none_or(|seen| seen.open != open || seen.entries != *queue.entries());
        if is_new_file {
            (self.offset, self.turned, self.filled) = (0, 0.0, None);
        }
        // Scrolling ends where the first or last file is in the middle.
        let ends = (1 - open as isize, (count - open) as isize);
        self.offset = self.offset.clamp(ends.0, ends.1);
        let seen = Seen {
            entries: queue.entries().clone(),
            open,
            reach,
            offset: self.offset,
        };
        if self.seen.as_ref() != Some(&seen) {
            self.seen = Some(seen);
            self.moves += 1;
            self.lay_out();
            self.untold = true;
        }
        if self.untold && self.pace != Pace::Nothing {
            self.untold = false;
            self.tell(preloads, report);
        }
        self.note_if_filled();
    }

    /// Makes the tiles from what is seen and kept.
    fn lay_out(&mut self) {
        let Some(seen) = &self.seen else {
            return;
        };
        let middle = seen.open as isize + seen.offset;
        let reach = seen.reach as isize;
        let number = |slot: isize| {
            let number = usize::try_from(middle + slot).ok()?;
            (1..=seen.entries.len()).contains(&number).then_some(number)
        };
        self.paths.clear();
        let mut tiles = Vec::new();
        for slot in -reach..=reach {
            let Some(number) = number(slot) else {
                self.paths.push(None);
                tiles.push(Tile::default());
                continue;
            };
            let entry = &seen.entries[number - 1];
            let kept = self.kept.get_mut(&entry.path);
            let picture = kept.and_then(|kept| {
                kept.used = self.moves;
                kept.picture.clone()
            });
            self.paths.push(Some(entry.path.clone()));
            tiles.push(Tile {
                number,
                name: entry.name(),
                picture,
                is_current: number == seen.open,
                is_video: formats::kind_of(&entry.path) == Some(Kind::Video),
            });
        }
        self.tiles = tiles.into();
    }

    /// The places that hold a picture file, the middle one first, then ever further out.
    fn pictures(&self) -> impl Iterator<Item = &PathBuf> {
        let middle = self.paths.len() / 2;
        let others = (1..=middle).flat_map(move |step| [middle + step, middle - step]);
        let order = std::iter::once(middle).chain(others);
        let paths = order.filter_map(|at| self.paths.get(at)?.as_ref());
        paths.filter(|path| {
            let kind = formats::kind_of(path);
            !matches!(kind, Some(Kind::Video | Kind::Audio))
        })
    }

    /// Tells the thread what to make: first what is missing, then whether what is there is still
    /// right.
    fn tell(
        &mut self,
        preloads: &Arc<Preloads>,
        report: impl FnOnce() -> Box<dyn Fn(Made) + Send>,
    ) {
        let (known, missing): (Vec<_>, Vec<_>) = self
            .pictures()
            .partition(|path| self.kept.contains_key(*path));
        let job = |path: &PathBuf| Job {
            path: path.clone(),
            known: self.kept.get(path).map(|kept| kept.stamp),
        };
        let jobs: Vec<_> = missing.into_iter().chain(known).map(job).collect();
        if jobs.is_empty() {
            return;
        }
        if !self.has_thread {
            let (shared, preloads, report) = (self.shared.clone(), preloads.clone(), report());
            let thread = std::thread::Builder::new().name("thumbnails".into());
            match thread.spawn(move || work(&shared, &preloads, &report)) {
                Ok(_) => self.has_thread = true,
                Err(problem) => return warn(format_args!("no thumbnails: {problem}")),
            }
        }
        let mut waiting = self.shared.waiting();
        waiting.jobs = jobs.into();
        waiting.may_decode = self.pace == Pace::All;
        self.shared.changed.notify_one();
    }

    /// Takes a thumbnail from the thread.
    pub fn take(&mut self, made: Made) {
        let kept = Kept {
            stamp: made.stamp,
            picture: made.picture,
            used: self.moves,
        };
        self.memory += kept.memory();
        if let Some(old) = self.kept.insert(made.path.clone(), kept) {
            self.memory -= old.memory();
        }
        self.forget();
        if self
            .paths
            .iter()
            .any(|path| path.as_ref() == Some(&made.path))
        {
            self.lay_out();
            self.note_if_filled();
        }
    }

    /// Forgets the thumbnails that the strip showed longest ago, until the rest fits.
    fn forget(&mut self) {
        while self.memory > MOST_MEMORY {
            let shown =
                |path: &PathBuf| self.paths.iter().any(|shown| shown.as_ref() == Some(path));
            let old = self.kept.iter().filter(|(path, _)| !shown(path));
            let Some(path) = old
                .min_by_key(|(_, kept)| kept.used)
                .map(|(p, _)| p.clone())
            else {
                return;
            };
            if let Some(kept) = self.kept.remove(&path) {
                self.memory -= kept.memory();
            }
        }
    }

    fn note_if_filled(&mut self) {
        let is_filled = self.is_shown() && self.pictures().all(|path| self.kept.contains_key(path));
        if is_filled {
            self.filled.get_or_insert_with(Instant::now);
        }
    }

    /// The wheel was turned over the strip. Down goes to later files.
    pub fn scroll(&mut self, steps: f64) {
        self.turned -= steps;
        let whole = self.turned.trunc();
        self.turned -= whole;
        self.offset += whole as isize;
    }

    /// Another file is being opened, which goes before all thumbnails.
    pub fn hold(&mut self) {
        self.pace = Pace::Nothing;
        self.shared.waiting().jobs.clear();
    }

    /// The open picture is visible.
    pub fn show_stored(&mut self) {
        if self.pace == Pace::Nothing {
            self.pace = Pace::Stored;
            self.untold = true;
        }
    }

    /// The open picture and its neighbours are decoded.
    pub fn resume(&mut self) {
        self.pace = Pace::All;
        self.untold = true;
    }

    pub fn filled(&self) -> Option<Instant> {
        self.filled
    }

    /// How many places there are, how many of them have a picture, and the memory of all that is
    /// kept, for the measurements.
    pub fn describe(&self) -> String {
        if !self.is_shown() {
            return "-".into();
        }
        let files = self.tiles.iter().filter(|tile| tile.number > 0).count();
        let ready = self.tiles.iter().filter(|tile| tile.picture.is_some());
        let first = self.tiles.iter().find(|tile| tile.number > 0);
        format!(
            "{} places, {files} files from {}, {} pictures, {} KB kept",
            self.tiles.len(),
            first.map_or(0, |tile| tile.number),
            ready.count(),
            self.memory / 1024
        )
    }
}

fn stamp(path: &Path) -> Stamp {
    let file = std::fs::metadata(path);
    file.map_or((0, None), |file| (file.len(), file.modified().ok()))
}

/// Where the file can't be decoded smaller than it is, the whole picture is decoded. Not if that
/// would need more memory than a preload may, or it can't be shown at all.
fn make(path: &Path) -> Option<Image> {
    if let Some(small) = thumbnail::smaller(path) {
        return Some(small);
    }
    viewer::size(path).filter(|size| *size <= preloads::MOST_MEMORY)?;
    let image = viewer::first_image(path).ok()?;
    Some(thumbnail::fill(&image))
}

/// The thread's side. Ends with the program.
fn work(shared: &Shared, preloads: &Preloads, report: &dyn Fn(Made)) {
    let remove = |waiting: &mut Waiting, path: &Path| waiting.jobs.retain(|job| job.path != path);
    loop {
        let (path, known, may_decode) = {
            let waiting = shared.waiting();
            let nothing = |waiting: &mut Waiting| waiting.jobs.is_empty();
            let waiting = shared.changed.wait_while(waiting, nothing);
            let waiting = waiting.unwrap_or_else(PoisonError::into_inner);
            let job = &waiting.jobs[0];
            (job.path.clone(), job.known, waiting.may_decode)
        };
        let stamp = stamp(&path);
        if known == Some(stamp) {
            remove(&mut shared.waiting(), &path);
            continue;
        }
        // A damaged file must not take the other thumbnails with it.
        let stored = catch_unwind(AssertUnwindSafe(|| thumbnail::stored(&path)));
        let picture = match stored.ok().flatten() {
            Some(small) => Some(small),
            None if !may_decode => {
                let mut waiting = shared.waiting();
                // It is left for later, unless later has come by now.
                if !waiting.may_decode {
                    remove(&mut waiting, &path);
                }
                continue;
            }
            None => {
                let _turn = preloads.turn();
                // What is wanted may have changed while waiting for the turn.
                if shared
                    .waiting()
                    .jobs
                    .front()
                    .is_none_or(|job| job.path != path)
                {
                    continue;
                }
                let made = catch_unwind(AssertUnwindSafe(|| make(&path)));
                made.ok().flatten()
            }
        };
        remove(&mut shared.waiting(), &path);
        report(Made {
            path,
            stamp,
            picture: picture.map(Arc::new),
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use medium_core::folder::Folder;
    use test_media::{PHOTO, SMALL_PHOTO};

    use super::*;

    /// A queue of files that need not exist.
    fn queue(files: &[PathBuf], open: usize) -> Queue {
        let mut queue = Queue::default();
        queue.show_folder(Folder {
            files: files.to_vec(),
            at: open - 1,
            is_music: false,
        });
        queue
    }

    fn named(count: usize) -> Vec<PathBuf> {
        (1..=count).map(|i| format!("{i}.jpg").into()).collect()
    }

    struct Strip {
        strip: Filmstrip,
        preloads: Arc<Preloads>,
        made: Option<Receiver<Made>>,
    }

    impl Strip {
        fn new() -> Self {
            Self {
                strip: Filmstrip::default(),
                preloads: Arc::default(),
                made: None,
            }
        }

        fn update(&mut self, queue: &Queue, reach: Option<usize>) {
            let made = &mut self.made;
            self.strip.update(queue, reach, &self.preloads, || {
                let (send, receive) = channel();
                *made = Some(receive);
                Box::new(move |one| {
                    let _ = send.send(one);
                })
            });
        }

        /// Takes thumbnails until this many have arrived, and returns the names of their files.
        fn receive(&mut self, count: usize) -> Vec<String> {
            let made = self.made.as_ref().expect("a thread");
            let names = (0..count).map(|_| {
                let one = made.recv_timeout(Duration::from_secs(60)).unwrap();
                let name = one.path.file_name().unwrap().to_string_lossy().into_owned();
                self.strip.take(one);
                name
            });
            names.collect()
        }

        fn nothing_more_arrives(&self) -> bool {
            let made = self.made.as_ref().expect("a thread");
            made.recv_timeout(Duration::from_millis(300)).is_err()
        }

        fn numbers(&self) -> Vec<usize> {
            self.strip.tiles.iter().map(|tile| tile.number).collect()
        }
    }

    #[test]
    fn the_open_file_is_in_the_middle() {
        let mut strip = Strip::new();
        strip.strip.hold();
        let files = named(10);
        strip.update(&queue(&files, 2), Some(3));
        assert_eq!(strip.numbers(), [0, 0, 1, 2, 3, 4, 5]);
        let current: Vec<_> = strip.strip.tiles.iter().map(|t| t.is_current).collect();
        assert_eq!(current, [false, false, false, true, false, false, false]);
        strip.update(&queue(&files, 10), Some(2));
        assert_eq!(strip.numbers(), [8, 9, 10, 0, 0]);
        // No strip without room, and none for a single file.
        strip.update(&queue(&files, 10), None);
        assert!(!strip.strip.is_shown());
        strip.update(&queue(&named(1), 1), Some(2));
        assert!(!strip.strip.is_shown());
        assert!(strip.made.is_none(), "nothing was asked for while held");
    }

    #[test]
    fn scrolling_stays_until_another_file_is_open() {
        let mut strip = Strip::new();
        strip.strip.hold();
        let files = named(10);
        let open = queue(&files, 5);
        strip.update(&open, Some(1));
        // Parts of steps add up.
        for steps in [-0.5, -0.5, -1.0] {
            strip.strip.scroll(steps);
        }
        strip.update(&open, Some(1));
        assert_eq!(strip.numbers(), [6, 7, 8]);
        // It ends with the last file in the middle, and turns back at once.
        strip.strip.scroll(-100.0);
        strip.update(&open, Some(1));
        assert_eq!(strip.numbers(), [9, 10, 0]);
        strip.strip.scroll(1.0);
        strip.update(&open, Some(1));
        assert_eq!(strip.numbers(), [8, 9, 10]);
        strip.update(&queue(&files, 6), Some(1));
        assert_eq!(strip.numbers(), [5, 6, 7]);
    }

    #[test]
    fn makes_the_nearest_thumbnails_first_and_only_when_needed() {
        let folder = test_media::folder("filmstrip", &[]).unwrap();
        let files: Vec<PathBuf> = ["1.mp4", "2.jpg", "3.jpg", "4.png", "5.jpg"]
            .map(|name| folder.join(name))
            .into();
        // Anew every time, because the test changes them.
        let photo = PHOTO.file().unwrap();
        for file in &files[1..3] {
            std::fs::copy(&photo, file).unwrap();
        }
        std::fs::write(&files[3], b"damaged").unwrap();
        std::fs::remove_file(&files[4]).ok();
        let open = queue(&files, 3);
        let mut strip = Strip::new();
        strip.strip.hold();
        strip.update(&open, Some(2));
        assert!(strip.made.is_none() && strip.strip.filled().is_none());
        strip.strip.resume();
        strip.update(&open, Some(2));
        // The video has none. The others come from the middle outwards.
        assert_eq!(strip.receive(4), ["3.jpg", "4.png", "2.jpg", "5.jpg"]);
        let pictures: Vec<_> = strip
            .strip
            .tiles
            .iter()
            .map(|t| t.picture.is_some())
            .collect();
        // A damaged and a missing file keep a plain place.
        assert_eq!(pictures, [false, true, true, false, false]);
        let small = strip.strip.tiles[2].picture.clone().unwrap();
        assert!(small.width <= thumbnail::WIDTH && small.height <= thumbnail::HEIGHT);
        assert!(strip.strip.tiles[0].is_video);
        assert!(strip.strip.filled().is_some());

        // Seen again, nothing is made again.
        strip.update(&queue(&files, 2), Some(2));
        assert!(strip.nothing_more_arrives());
        assert!(strip.strip.tiles[3].picture.is_some());
        // Except for a file that has changed.
        std::fs::write(&files[1], b"not a picture any more").unwrap();
        strip.update(&queue(&files, 3), Some(2));
        assert_eq!(strip.receive(1), ["2.jpg"]);
        assert!(strip.strip.tiles[1].picture.is_none());
    }

    #[test]
    fn stored_thumbnails_come_while_neighbours_are_decoded() {
        let folder = test_media::folder("filmstrip stored", &[]).unwrap();
        let files: Vec<PathBuf> = ["1.jpg", "2.jpg", "3.jpg"]
            .map(|name| folder.join(name))
            .into();
        // A large camera picture whose stored preview is another small photo.
        let preview = std::fs::read(SMALL_PHOTO.file().unwrap()).unwrap();
        let camera = test_media::camera::photo((6000, 4000), 1, &preview, true);
        std::fs::write(&files[2], camera).unwrap();
        let photo = PHOTO.file().unwrap();
        for file in &files[..2] {
            std::fs::copy(&photo, file).unwrap();
        }
        let open = queue(&files, 2);
        let mut strip = Strip::new();
        let preloads = strip.preloads.clone();
        // As while a neighbour is decoded.
        let turn = preloads.turn();
        strip.strip.hold();
        strip.update(&open, Some(1));
        strip.strip.show_stored();
        strip.update(&open, Some(1));
        assert_eq!(strip.receive(1), ["3.jpg"]);
        assert!(strip.nothing_more_arrives());
        drop(turn);
        assert!(strip.nothing_more_arrives(), "the others wait to be told");
        strip.strip.resume();
        strip.update(&open, Some(1));
        assert_eq!(strip.receive(2), ["2.jpg", "1.jpg"]);
        assert!(strip.strip.filled().is_some());
    }

    #[test]
    fn keeps_only_as_much_as_it_may() {
        let mut strip = Filmstrip::default();
        let picture = || {
            Some(Arc::new(Image {
                width: thumbnail::WIDTH,
                height: thumbnail::HEIGHT,
                pixels: vec![0; (thumbnail::WIDTH * thumbnail::HEIGHT * 4) as usize],
            }))
        };
        let files = named(200);
        strip.hold();
        let preloads = Arc::default();
        for (number, path) in files.iter().enumerate() {
            strip.update(
                &queue(&files, number + 1),
                Some(2),
                &preloads,
                || unreachable!(),
            );
            strip.take(Made {
                path: path.clone(),
                stamp: (0, None),
                picture: picture(),
            });
            assert!(strip.memory <= MOST_MEMORY);
        }
        // The oldest are gone, the ones beside the open file are not.
        assert!(!strip.kept.contains_key(&files[0]));
        assert!(strip.kept.len() > 100, "{}", strip.kept.len());
        assert!(
            files[195..]
                .iter()
                .all(|path| strip.kept.contains_key(path))
        );
        let kept: usize = strip.kept.values().map(Kept::memory).sum();
        assert_eq!(kept, strip.memory);
    }
}
