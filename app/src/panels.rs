// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The panels that edit a picture, trim a file and convert it. None of them changes the file that
//! is open: each saves a new one beside it, and the first two can copy the result instead. Slow
//! work runs on threads of its own.

use medium_core::i18n::{tr, trf};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use medium_core::clock;
use medium_core::commands::Command;
use medium_edit::{Adjustments, Change, Output, Picture, USUAL_QUALITY};
use medium_media::{Cut, Keep, Shots};
use medium_platform::{Clip, Os, Platform};
use medium_ui::{Edit, Editor, Page, Panel, Preview, QueueView, Step};
use winit::event_loop::EventLoopProxy;

use crate::batching::Batch;
use crate::converting::Job;
use crate::repeating;
use crate::{App, Event, copies, tools};

/// The longer side of the copy of a picture that the panel shows.
const PREVIEW: u32 = 1280;
/// How many small pictures lie along a video, and their width.
const FRAMES: u32 = 12;
const FRAME_WIDTH: u32 = 120;
/// How near to an edge a pointer takes it, as a part of the picture's side.
const REACH: f64 = 0.04;
/// The smallest part that can be trimmed, in seconds.
const SHORTEST: f64 = 0.1;

/// Width to height. Free and the picture's own come first.
const RATIOS: [(f64, f64); 4] = [(1.0, 1.0), (4.0, 3.0), (16.0, 9.0), (9.0, 16.0)];
const FORMATS: [&str; 3] = ["jpg", "png", "webp"];
const KINDS: [&str; 8] = ["mp4", "webm", "mkv", "gif", "mp3", "opus", "flac", "wav"];
/// The first kind of sound alone.
const SOUND: usize = 4;

/// What threads tell the panels.
pub enum Message {
    Loaded(Box<Result<Picture, String>>),
    Frame(Arc<Preview>),
    /// Where the picture of a trimmed copy would start.
    Keyframe(f64),
    Done(Result<Made, String>),
}

/// What the work on a thread made.
pub enum Made {
    /// A new file of this name.
    File(String),
    /// What goes on the clipboard, which only the thread of the window can do.
    Clip(Clip),
}

fn number() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn preview((width, height, pixels): (u32, u32, Vec<u8>)) -> Arc<Preview> {
    Arc::new(Preview {
        number: number(),
        width,
        height,
        pixels,
    })
}

/// The part of a picture that is kept, in its pixels: left, top, right and bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Area {
    fn whole((width, height): (f64, f64)) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: width,
            bottom: height,
        }
    }

    /// The largest part of these proportions, in the middle.
    fn of_ratio(size: (f64, f64), ratio: f64) -> Self {
        let width = size.0.min(size.1 * ratio);
        let height = width / ratio;
        Self {
            left: (size.0 - width) / 2.0,
            top: (size.1 - height) / 2.0,
            right: (size.0 + width) / 2.0,
            bottom: (size.1 + height) / 2.0,
        }
    }

    /// Left, top, width and height in whole pixels.
    fn pixels(self, (width, height): (u32, u32)) -> (u32, u32, u32, u32) {
        let left = (self.left.round() as u32).min(width.saturating_sub(1));
        let top = (self.top.round() as u32).min(height.saturating_sub(1));
        let across = ((self.right - self.left).round() as u32).clamp(1, width - left);
        let down = ((self.bottom - self.top).round() as u32).clamp(1, height - top);
        (left, top, across, down)
    }
}

/// What the pointer holds: edges, which side of each axis, or all of the part.
#[derive(Clone, Copy, Debug)]
enum Hold {
    /// The corner that stays, for a part that is drawn anew or pulled by a corner.
    Corner(f64, f64),
    /// One edge: left, top, right or bottom.
    Edge(usize),
    /// Where the pointer took it, and the part then.
    All(f64, f64, Area),
}

fn hold(area: Area, size: (f64, f64), x: f64, y: f64) -> Hold {
    let (reach_x, reach_y) = (size.0 * REACH, size.1 * REACH);
    let near = |a: f64, b: f64, reach: f64| (a - b).abs() <= reach;
    let inside_x = x >= area.left - reach_x && x <= area.right + reach_x;
    let inside_y = y >= area.top - reach_y && y <= area.bottom + reach_y;
    let left = near(x, area.left, reach_x) && inside_y;
    let right = near(x, area.right, reach_x) && inside_y && !left;
    let top = near(y, area.top, reach_y) && inside_x;
    let bottom = near(y, area.bottom, reach_y) && inside_x && !top;
    match (left || right, top || bottom) {
        (true, true) => Hold::Corner(
            if left { area.right } else { area.left },
            if top { area.bottom } else { area.top },
        ),
        (true, false) => Hold::Edge(if left { 0 } else { 2 }),
        (false, true) => Hold::Edge(if top { 1 } else { 3 }),
        // All of the picture can't be moved, so pulling inside it draws a part.
        _ if inside_x && inside_y && area != Area::whole(size) => Hold::All(x, y, area),
        _ => Hold::Corner(x, y),
    }
}

/// The part once the pointer is at `x`, `y`. With a ratio, it keeps those proportions.
fn pull(held: Hold, area: Area, size: (f64, f64), ratio: Option<f64>, x: f64, y: f64) -> Area {
    let (x, y) = (x.clamp(0.0, size.0), y.clamp(0.0, size.1));
    let corner = |fixed_x: f64, fixed_y: f64, x: f64, y: f64| {
        let (mut width, mut height) = ((x - fixed_x).abs(), (y - fixed_y).abs());
        let (to_left, to_top) = (x < fixed_x, y < fixed_y);
        if let Some(ratio) = ratio {
            // As large as the pointer says on either axis, but inside the picture.
            width = width.max(height * ratio);
            let room_x = if to_left { fixed_x } else { size.0 - fixed_x };
            let room_y = if to_top { fixed_y } else { size.1 - fixed_y };
            width = width.min(room_x).min(room_y * ratio);
            height = width / ratio;
        }
        let (width, height) = (width.max(1.0), height.max(1.0));
        let left = if to_left { fixed_x - width } else { fixed_x };
        let top = if to_top { fixed_y - height } else { fixed_y };
        Area {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    };
    match held {
        Hold::Corner(fixed_x, fixed_y) => corner(fixed_x, fixed_y, x, y),
        Hold::All(from_x, from_y, first) => {
            let (width, height) = (first.right - first.left, first.bottom - first.top);
            let left = (first.left + x - from_x).clamp(0.0, size.0 - width);
            let top = (first.top + y - from_y).clamp(0.0, size.1 - height);
            Area {
                left,
                top,
                right: left + width,
                bottom: top + height,
            }
        }
        Hold::Edge(edge) => {
            let mut new = area;
            match edge {
                0 => new.left = x.min(area.right - 1.0),
                1 => new.top = y.min(area.bottom - 1.0),
                2 => new.right = x.max(area.left + 1.0),
                _ => new.bottom = y.max(area.top + 1.0),
            }
            let Some(ratio) = ratio else { return new };
            // The other side follows, around the middle.
            let across = edge % 2 == 0;
            let mut width = new.right - new.left;
            let mut height = new.bottom - new.top;
            if across {
                width = width.min(size.1 * ratio);
                height = width / ratio;
                let middle = (area.top + area.bottom) / 2.0;
                new.top = (middle - height / 2.0).clamp(0.0, size.1 - height);
                new.bottom = new.top + height;
                if edge == 0 {
                    new.left = new.right - width;
                } else {
                    new.right = new.left + width;
                }
            } else {
                height = height.min(size.0 / ratio);
                width = height * ratio;
                let middle = (area.left + area.right) / 2.0;
                new.left = (middle - width / 2.0).clamp(0.0, size.0 - width);
                new.right = new.left + width;
                if edge == 1 {
                    new.top = new.bottom - height;
                } else {
                    new.bottom = new.top + height;
                }
            }
            new
        }
    }
}

/// A name for a new file beside `input` that no file has yet.
pub fn free_name(input: &Path, word: &str, extension: &str) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let mut path = input.with_file_name(format!("{stem}.{extension}"));
    let mut count = 1;
    while path.symlink_metadata().is_ok() {
        let more = match count {
            1 => String::new(),
            _ => format!(" {count}"),
        };
        path = input.with_file_name(format!("{stem} ({word}{more}).{extension}"));
        count += 1;
    }
    path
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn extension(path: &Path) -> String {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    extension.to_ascii_lowercase()
}

struct Editing {
    picture: Option<Picture>,
    /// A small copy of it, which the panel shows.
    small: Option<Picture>,
    adjust: Adjustments,
    area: Area,
    ratio: usize,
    /// The side of the new picture that the user typed, and which one.
    wanted: Option<(bool, String)>,
    held: Option<Hold>,
}

impl Editing {
    /// The small copy with its colours as they are set now.
    fn preview(&self) -> Option<Arc<Preview>> {
        let mut small = self.small.clone()?;
        small.change(Change::Adjust(self.adjust)).ok()?;
        Some(preview(small.preview(PREVIEW)))
    }

    fn size(&self) -> (u32, u32) {
        self.picture.as_ref().map_or((1, 1), Picture::size)
    }

    fn real_size(&self) -> (f64, f64) {
        let (width, height) = self.size();
        (f64::from(width), f64::from(height))
    }

    fn ratio(&self) -> Option<f64> {
        match self.ratio {
            0 => None,
            1 => {
                let (width, height) = self.real_size();
                Some(width / height)
            }
            other => RATIOS.get(other - 2).map(|(w, h)| w / h),
        }
    }

    /// The side that the user typed, if it is a size that a picture can have.
    fn typed(&self) -> Option<Change> {
        let (is_width, text) = self.wanted.as_ref()?;
        let side = text
            .trim()
            .parse()
            .ok()
            .filter(|side| (1..=30_000).contains(side))?;
        Some(match is_width {
            true => Change::Width(side),
            false => Change::Height(side),
        })
    }

    fn show(&self, view: &mut Editor) {
        let (width, height) = self.size();
        let (left, top, across, down) = self.area.pixels((width, height));
        view.crop = [
            f64::from(left) / f64::from(width),
            f64::from(top) / f64::from(height),
            f64::from(across) / f64::from(width),
            f64::from(down) / f64::from(height),
        ];
        view.choice = self.ratio;
        view.info = trf("{} × {} of {} × {}", &[&across, &down, &width, &height]);
        let other = |side: u32, of: u32, becomes: u32| {
            let value = u64::from(side) * u64::from(becomes) + u64::from(of) / 2;
            (value / u64::from(of.max(1))).max(1)
        };
        (view.first, view.second) = match (&self.wanted, self.typed()) {
            (_, Some(Change::Width(to))) => {
                let typed = self.wanted.as_ref().map_or(String::new(), |w| w.1.clone());
                (typed, other(down, across, to).to_string())
            }
            (_, Some(Change::Height(to))) => {
                let typed = self.wanted.as_ref().map_or(String::new(), |w| w.1.clone());
                (other(across, down, to).to_string(), typed)
            }
            (Some((true, text)), _) => (text.clone(), down.to_string()),
            (Some((false, text)), _) => (across.to_string(), text.clone()),
            (None, _) => (across.to_string(), down.to_string()),
        };
    }
}

struct Trimming {
    /// Where in the file the song starts, and how long it is.
    start: f64,
    length: f64,
    from: f64,
    to: f64,
    /// Whether the pointer holds the end rather than the start.
    held: Option<bool>,
    /// Asks a thread where a copy from a time would start.
    keyframes: Option<Sender<f64>>,
    keyframe: Option<f64>,
    /// The part repeats because of "Play the part".
    plays: bool,
}

impl Trimming {
    fn show(&self, view: &mut Editor) {
        view.span = [self.from / self.length, self.to / self.length];
        view.info = trf(
            "Start {} · End {} · Length {}",
            &[
                &clock::written(self.from),
                &clock::written(self.to),
                &clock::written(self.to - self.from),
            ],
        );
        let early = self
            .keyframe
            .filter(|key| view.choice != 1 && self.start + self.from - key > 0.5);
        view.note = match early {
            Some(key) => trf(
                "The picture can only start on a keyframe: this copy starts at {}.",
                &[&clock::written((key - self.start).max(0.0))],
            ),
            None => tr("No quality is lost.").into(),
        };
    }
}

struct Converting {
    start: f64,
    length: f64,
}

enum Work {
    Picture(Box<Editing>),
    Trim(Trimming),
    Convert(Converting),
    Batch(Box<Batch>),
}

struct Open {
    path: PathBuf,
    view: Editor,
    work: Work,
}

impl Open {
    fn refresh(&mut self) {
        match &self.work {
            // The app fills it in, which knows the presets.
            Work::Batch(_) => {}
            Work::Picture(editing) => editing.show(&mut self.view),
            Work::Trim(trimming) => trimming.show(&mut self.view),
            Work::Convert(_) => {
                let kind = KINDS[self.view.choice.min(KINDS.len() - 1)];
                let name = file_name(&free_name(&self.path, "converted", kind));
                self.view.note = trf(
                    "Saves {} beside the original. Subtitles and other sound tracks are left out.",
                    &[&name],
                );
            }
        }
    }
}

#[derive(Default)]
pub struct Panels {
    open: Option<Open>,
    /// Which panel a message is for.
    session: u64,
    /// The thread that saves or copies.
    job: Option<JoinHandle<()>>,
}

impl Drop for Panels {
    fn drop(&mut self) {
        // A file that is being saved is still saved.
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}

impl Panels {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn is_trimming(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| matches!(open.work, Work::Trim(_)))
    }

    pub fn view(&self) -> Option<Editor> {
        self.open.as_ref().map(|open| open.view.clone())
    }

    /// Another file is shown. A file that is being saved is still saved.
    pub fn close(&mut self) {
        self.open = None;
        self.session += 1;
    }

    pub fn is_busy(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.is_finished())
    }

    /// Runs what saves a file on its own thread.
    fn work(
        &mut self,
        events: EventLoopProxy<Event>,
        save: impl FnOnce() -> Result<Made, String> + Send + 'static,
    ) -> bool {
        let session = self.session;
        let thread = std::thread::Builder::new()
            .name("save".into())
            .spawn(move || {
                let _ = events.send_event(Event::Panel(
                    session,
                    Message::Done(crate::crashes::contained(save)),
                ));
            });
        match thread {
            Ok(thread) => {
                self.job = Some(thread);
                true
            }
            Err(_) => false,
        }
    }

    pub fn open_batch(&mut self, batch: Batch, queue: QueueView) {
        self.session += 1;
        self.open = Some(Open {
            path: PathBuf::new(),
            view: Editor {
                panel: Panel::Batch,
                queue,
                ..Editor::default()
            },
            work: Work::Batch(Box::new(batch)),
        });
    }

    /// The page for many files and what it shows, while it is open.
    pub fn batch_view(&mut self) -> Option<(&mut Batch, &mut Editor)> {
        let open = self.open.as_mut()?;
        match &mut open.work {
            Work::Batch(batch) => Some((batch, &mut open.view)),
            _ => None,
        }
    }

    pub fn is_batch(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| matches!(open.work, Work::Batch(_)))
    }

    pub fn show_queue(&mut self, queue: QueueView) {
        if let Some(open) = &mut self.open
            && matches!(open.work, Work::Convert(_) | Work::Batch(_))
        {
            open.view.queue = queue;
        }
    }

    /// The name that the next conversion gets may have changed.
    pub fn refresh_convert(&mut self) {
        if let Some(open) = &mut self.open
            && matches!(open.work, Work::Convert(_))
        {
            open.refresh();
        }
    }
}

/// Whether a command still works while a panel is open. The others would change what is under it.
pub fn allows(command: &Command) -> bool {
    matches!(
        command,
        Command::Open(_)
            | Command::OpenRecent(_)
            | Command::Edit
            | Command::Convert
            | Command::ConvertMany
            | Command::PlayOrPause
            | Command::Mute
            | Command::SetVolume(_)
            | Command::NightMode
            | Command::FullScreen
            | Command::LeaveFullScreen
            | Command::Minimise
            | Command::Maximise
            | Command::Quit
    )
}

impl App {
    /// Opens the panel that edits or trims, or the one that converts, or closes an open one.
    pub fn toggle_panel(&mut self, converts: bool) {
        if self.panels.is_open() {
            return self.dismiss_panel();
        }
        if self.are_settings_open() {
            return;
        }
        // With no video or music to convert, the page for many files does it.
        if converts && matches!(self.shown.page, Some(Page::Start | Page::Picture)) {
            let picture = self.shown.page == Some(Page::Picture);
            let current = self.current.as_ref().filter(|_| picture);
            let first = current.map(|current| current.path.clone());
            return self.open_batch(first);
        }
        let Some(path) = self.current.as_ref().map(|current| current.path.clone()) else {
            return;
        };
        let page = self.shown.page;
        let length = self.duration().filter(|length| *length > SHORTEST);
        let start = self.start();
        let mut view = Editor {
            title: file_name(&path),
            span: [0.0, 1.0],
            crop: [0.0, 0.0, 1.0, 1.0],
            sound_only: page == Some(Page::Sound),
            quality: USUAL_QUALITY,
            ..Editor::default()
        };
        self.panels.session += 1;
        let session = self.panels.session;
        let events = self.events.clone();
        let tell = move |message| events.send_event(Event::Panel(session, message)).is_ok();
        let work = match (page, length, converts) {
            (Some(Page::Picture), _, false) => {
                view.panel = Panel::Picture;
                view.format = match extension(&path).as_str() {
                    "png" => 1,
                    "webp" => 2,
                    _ => 0,
                };
                view.busy = true;
                let file = path.clone();
                std::thread::spawn(move || {
                    tell(Message::Loaded(Box::new(Picture::open(&file))));
                });
                Work::Picture(Box::new(Editing {
                    picture: None,
                    small: None,
                    adjust: Adjustments::default(),
                    area: Area::whole((1.0, 1.0)),
                    ratio: 0,
                    wanted: None,
                    held: None,
                }))
            }
            (Some(Page::Video | Page::Sound), Some(length), false) => {
                view.panel = Panel::Trim;
                self.stage.set_paused(true);
                let has_picture = page == Some(Page::Video);
                let keyframes = has_picture.then(|| {
                    let (ask, asked) = channel::<f64>();
                    let file = path.clone();
                    let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
                    let width = (f64::from(FRAME_WIDTH) * scale).round() as u32;
                    std::thread::spawn(move || {
                        let Ok(mut shots) = Shots::open(&file, width) else {
                            return;
                        };
                        let mut shot_at = |time: f64| {
                            shots.seek(time).ok()?;
                            shots.next(0.0).ok()?
                        };
                        for place in 0..FRAMES {
                            let time = start + length * f64::from(place) / f64::from(FRAMES);
                            let Some(shot) = shot_at(time) else { break };
                            let size = (shot.width, shot.height);
                            let turned = medium_edit::upright(size, shot.pixels, shot.orientation);
                            let Ok(turned) = turned else { break };
                            if !tell(Message::Frame(preview(turned))) {
                                return;
                            }
                        }
                        while let Ok(mut time) = asked.recv() {
                            while let Ok(newer) = asked.try_recv() {
                                time = newer;
                            }
                            if let Some(shot) = shot_at(time) {
                                tell(Message::Keyframe(shot.time));
                            }
                        }
                    });
                    ask
                });
                Work::Trim(Trimming {
                    start,
                    length,
                    from: 0.0,
                    to: length,
                    held: None,
                    keyframes,
                    keyframe: None,
                    plays: false,
                })
            }
            (Some(Page::Video | Page::Sound), Some(length), true) => {
                view.panel = Panel::Convert;
                view.choice = if view.sound_only { SOUND } else { 0 };
                view.first = clock::written(0.0);
                view.second = clock::written(length);
                view.queue = self.converter.view();
                Work::Convert(Converting { start, length })
            }
            _ => return,
        };
        let mut open = Open { path, view, work };
        open.refresh();
        self.panels.open = Some(open);
    }

    /// The user closes the panel. Conversions go on.
    pub fn dismiss_panel(&mut self) {
        let Some(open) = &self.panels.open else {
            return;
        };
        if let Work::Trim(trimming) = &open.work
            && trimming.plays
        {
            self.part = repeating::Part::default();
        }
        self.panels.close();
    }

    /// Opens the page for many files, or closes it if it is open.
    pub fn toggle_batch(&mut self) {
        if self.panels.is_batch() {
            return self.dismiss_panel();
        }
        if self.are_settings_open() {
            return;
        }
        let first = self.current.as_ref().map(|current| current.path.clone());
        self.dismiss_panel();
        self.open_batch(first);
    }

    pub fn panel_edit(&mut self, edit: Edit) {
        match edit {
            Edit::Close => return self.dismiss_panel(),
            Edit::Pause => return self.pause_conversions(),
            Edit::Cancel(id) => return self.cancel_conversion(id),
            Edit::CancelAll => return self.cancel_conversions(),
            Edit::Many => return self.toggle_batch(),
            edit if self.panels.is_batch() => return self.batch_edit(edit),
            Edit::Go => return self.save_panel(false),
            Edit::Copy => return self.save_panel(true),
            Edit::Play => return self.play_part(),
            _ => {}
        }
        // Where to show the video while an end is pulled.
        let mut look = None;
        let Some(open) = &mut self.panels.open else {
            return;
        };
        match (&mut open.work, edit) {
            (Work::Picture(editing), edit) if editing.picture.is_some() => {
                let view = &mut open.view;
                // What was said about the picture as it was.
                view.note.clear();
                match edit {
                    Edit::Choose(ratio) => {
                        editing.ratio = ratio;
                        let size = editing.real_size();
                        editing.area = match editing.ratio() {
                            Some(ratio) => Area::of_ratio(size, ratio),
                            None => Area::whole(size),
                        };
                    }
                    Edit::Turn(turn) => {
                        let change = match turn {
                            0 => Change::Rotate(270),
                            1 => Change::Rotate(90),
                            2 => Change::FlipHorizontal,
                            _ => Change::FlipVertical,
                        };
                        let Some(picture) = &mut editing.picture else {
                            return;
                        };
                        if picture.change(change).is_ok() {
                            editing.small = Some(picture.smaller(PREVIEW));
                            view.picture = editing.preview();
                            editing.area = Area::whole(editing.real_size());
                            (editing.ratio, editing.wanted) = (0, None);
                        }
                    }
                    Edit::Adjust(which, value) => {
                        let value = value.clamp(-100, 100);
                        match which {
                            0 => editing.adjust.brightness = value,
                            1 => editing.adjust.contrast = value,
                            _ => editing.adjust.saturation = value,
                        }
                        view.adjust = [
                            editing.adjust.brightness,
                            editing.adjust.contrast,
                            editing.adjust.saturation,
                        ];
                        view.picture = editing.preview();
                    }
                    Edit::Format(format) => view.format = format.min(FORMATS.len() - 1),
                    Edit::Quality(by) => {
                        view.quality = (i32::from(view.quality) + by).clamp(5, 100) as u8;
                    }
                    Edit::First(text) => {
                        editing.wanted = (!text.is_empty()).then_some((true, text));
                    }
                    Edit::Second(text) => {
                        editing.wanted = (!text.is_empty()).then_some((false, text));
                    }
                    Edit::Point(step, x, y) => {
                        let size = editing.real_size();
                        let (x, y) = (x * size.0, y * size.1);
                        if step == Step::Start {
                            editing.held = Some(hold(editing.area, size, x, y));
                        } else if let Some(held) = editing.held {
                            let ratio = editing.ratio();
                            editing.area = pull(held, editing.area, size, ratio, x, y);
                        }
                        if step == Step::End {
                            editing.held = None;
                            // A click that drew next to nothing keeps everything.
                            let area = editing.area;
                            if area.right - area.left < 2.0 || area.bottom - area.top < 2.0 {
                                editing.area = Area::whole(size);
                            }
                        }
                    }
                    _ => {}
                }
            }
            (Work::Trim(trimming), edit) => match edit {
                Edit::Choose(keep) => open.view.choice = keep.min(2),
                Edit::Point(step, x, _) => {
                    let time = x.clamp(0.0, 1.0) * trimming.length;
                    if step == Step::Start {
                        let end = (time - trimming.to).abs() < (time - trimming.from).abs();
                        trimming.held = Some(end);
                        trimming.plays = false;
                        self.part = repeating::Part::default();
                        self.stage.set_paused(true);
                    }
                    let Some(end) = trimming.held else { return };
                    if end {
                        trimming.to = time.max(trimming.from + SHORTEST).min(trimming.length);
                        look = Some(trimming.to);
                    } else {
                        trimming.from = time.min(trimming.to - SHORTEST).max(0.0);
                        look = Some(trimming.from);
                    }
                    if step == Step::End {
                        trimming.held = None;
                        if let Some(keyframes) = &trimming.keyframes {
                            let _ = keyframes.send(trimming.start + trimming.from);
                        }
                    }
                }
                _ => {}
            },
            (Work::Convert(_), edit) => match edit {
                Edit::Choose(kind) => open.view.choice = kind.min(KINDS.len() - 1),
                Edit::First(text) => open.view.first = text,
                Edit::Second(text) => open.view.second = text,
                _ => {}
            },
            _ => {}
        }
        open.refresh();
        if let Some(time) = look {
            self.seek(time);
        }
    }

    fn play_part(&mut self) {
        let Some(Open {
            work: Work::Trim(trimming),
            ..
        }) = &mut self.panels.open
        else {
            return;
        };
        let (from, to) = (trimming.from, trimming.to);
        let start = trimming.start;
        trimming.plays = true;
        self.part = repeating::Part::default();
        self.part.mark(start + from);
        self.part.mark(start + to);
        self.seek(from);
        self.stage.set_paused(false);
    }

    /// Saves what the panel shows as a new file, or makes it ready for the clipboard.
    fn save_panel(&mut self, to_clipboard: bool) {
        let converts = self
            .panels
            .open
            .as_ref()
            .is_some_and(|open| matches!(open.work, Work::Convert(_)));
        if !converts && self.panels.is_busy() {
            return self.note(tr("Another file is still being saved").into());
        }
        let events = self.events.clone();
        let Some(open) = &mut self.panels.open else {
            return;
        };
        let input = open.path.clone();
        let view = &mut open.view;
        let started = match &mut open.work {
            Work::Picture(editing) => {
                let Some(mut picture) = editing.picture.clone() else {
                    return;
                };
                let format = FORMATS[view.format];
                let (area, size) = (editing.area, editing.size());
                let (resize, quality) = (editing.typed(), view.quality);
                let adjust = editing.adjust;
                view.busy = true;
                self.panels.work(events, move || {
                    let (x, y, width, height) = area.pixels(size);
                    if (width, height) != size {
                        picture.change(Change::Crop {
                            x,
                            y,
                            width,
                            height,
                        })?;
                    }
                    if let Some(resize) = resize {
                        picture.change(resize)?;
                    }
                    picture.change(Change::Adjust(adjust))?;
                    if to_clipboard {
                        let png = picture.png()?;
                        let (width, height, rgba) = picture.preview(u32::MAX);
                        return Ok(Made::Clip(Clip::picture(width, height, &rgba, png)));
                    }
                    let output = free_name(&input, "edited", format);
                    let kind = Output::of(&output)?;
                    tools::new_file(&output, |to| {
                        let file = std::fs::File::create_new(to).map_err(|e| e.to_string())?;
                        picture.save(file, kind, quality)
                    })?;
                    Ok(Made::File(file_name(&output)))
                })
            }
            Work::Trim(trimming) => {
                let keep = match view.choice {
                    1 => Keep::SoundOnly,
                    2 => Keep::NoSound,
                    _ => Keep::All,
                };
                let is_whole = trimming.to >= trimming.length - 0.05 && trimming.start == 0.0;
                let cut = Cut {
                    from: Some(trimming.start + trimming.from).filter(|from| *from > 0.0),
                    to: (!is_whole).then_some(trimming.start + trimming.to),
                    keep,
                };
                let source = extension(&input);
                // The first of these that can hold what is kept.
                let extensions: Vec<String> = match keep {
                    Keep::SoundOnly if !view.sound_only => match source.as_str() {
                        "mp4" | "mov" | "m4v" => vec!["m4a".into(), "mka".into()],
                        _ => vec!["mka".into()],
                    },
                    _ if view.sound_only => vec![source.clone(), "mka".into()],
                    _ => match source.as_str() {
                        "mp4" | "mov" | "mkv" | "webm" => vec![source.clone(), "mkv".into()],
                        _ => vec!["mkv".into()],
                    },
                };
                view.busy = true;
                self.panels.work(events, move || {
                    let temporary = match to_clipboard {
                        true => Some(copies::new_folder()?),
                        false => None,
                    };
                    let mut problem = String::new();
                    for extension in extensions {
                        let output = match &temporary {
                            Some(folder) => copies::name(folder, &input, &extension),
                            None => free_name(&input, "cut", &extension),
                        };
                        let copied =
                            tools::new_file(&output, |to| medium_media::copy(&input, to, cut));
                        match copied {
                            Ok(_) if to_clipboard => return Ok(Made::Clip(Clip::File(output))),
                            Ok(_) => return Ok(Made::File(file_name(&output))),
                            Err(error) => problem = error,
                        }
                    }
                    Err(problem)
                })
            }
            Work::Convert(converting) => {
                if to_clipboard {
                    return;
                }
                let (Some(from), Some(to)) = (tools::time(&view.first), tools::time(&view.second))
                else {
                    view.note = tr("Write times as 90, 1:30 or 0:01:30.").into();
                    return;
                };
                let (start, length) = (converting.start, converting.length);
                // The end as it was filled in is the end of the file, whole seconds or not.
                let to = if view.second == clock::written(length) {
                    length
                } else {
                    to.min(length)
                };
                if to - from < SHORTEST {
                    view.note = tr("The end has to come after the start.").into();
                    return;
                }
                let job = Job {
                    input,
                    format: KINDS[view.choice.min(KINDS.len() - 1)],
                    from: Some(start + from).filter(|time| *time > 0.0),
                    to: (to < length || start > 0.0).then_some(start + to),
                    encoding: Default::default(),
                    naming: None,
                    picture: false,
                };
                open.refresh();
                return self.add_conversions(vec![job]);
            }
            // Its own page starts it.
            Work::Batch(_) => return,
        };
        if !started {
            self.note(tr("The file could not be saved").into());
        }
    }

    /// Puts what was made on the clipboard and says how that went, in the panel if it is still
    /// open.
    fn copied(&mut self, session: u64, clip: &Clip) {
        let text = match self.put_on_clipboard(|window| Os::copy(window, clip)) {
            true => tr("Copied"),
            false => tr("Couldn't copy"),
        };
        let current = session == self.panels.session;
        let Some(open) = self.panels.open.as_mut().filter(|_| current) else {
            return self.note(text.into());
        };
        open.view.busy = false;
        open.refresh();
        open.view.note = text.into();
    }

    pub fn panel_message(&mut self, session: u64, message: Message) {
        let message = match message {
            Message::Done(Ok(Made::Clip(clip))) => return self.copied(session, &clip),
            other => other,
        };
        // A file that was saved is told about, even once its panel is gone.
        if session != self.panels.session {
            match message {
                Message::Done(Ok(Made::File(name))) => self.note(trf("Saved {}", &[&name])),
                Message::Done(Err(problem)) => {
                    self.note(crate::sentence(&problem));
                }
                _ => {}
            }
            return;
        }
        let Some(open) = &mut self.panels.open else {
            return;
        };
        let view = &mut open.view;
        match (&mut open.work, message) {
            (Work::Picture(editing), Message::Loaded(picture)) => match *picture {
                Ok(picture) => {
                    editing.small = Some(picture.smaller(PREVIEW));
                    view.busy = false;
                    editing.picture = Some(picture);
                    editing.area = Area::whole(editing.real_size());
                    view.picture = editing.preview();
                }
                Err(problem) => {
                    self.panels.close();
                    return self.note(crate::sentence(&problem));
                }
            },
            (Work::Trim(_), Message::Frame(frame)) => view.frames.push(frame),
            (Work::Trim(trimming), Message::Keyframe(time)) => trimming.keyframe = Some(time),
            (_, Message::Done(Ok(Made::File(name)))) => {
                self.dismiss_panel();
                return self.note(trf("Saved {}", &[&name]));
            }
            (_, Message::Done(Err(problem))) => {
                view.busy = false;
                open.refresh();
                open.view.note = crate::sentence(&problem);
                return;
            }
            _ => return,
        }
        open.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f64, f64) = (400.0, 200.0);

    fn area(left: f64, top: f64, right: f64, bottom: f64) -> Area {
        Area {
            left,
            top,
            right,
            bottom,
        }
    }

    fn drag(from: Area, ratio: Option<f64>, start: (f64, f64), to: (f64, f64)) -> Area {
        let held = hold(from, SIZE, start.0, start.1);
        pull(held, from, SIZE, ratio, to.0, to.1)
    }

    #[test]
    fn a_part_is_drawn_moved_and_pulled() {
        let whole = Area::whole(SIZE);
        let part = drag(whole, None, (100.0, 50.0), (200.0, 150.0));
        assert_eq!(part, area(100.0, 50.0, 200.0, 150.0));
        let moved = drag(part, None, (150.0, 100.0), (900.0, 100.0));
        assert_eq!(moved, area(300.0, 50.0, 400.0, 150.0));
        let wider = drag(part, None, (200.0, 100.0), (250.0, 100.0));
        assert_eq!(wider, area(100.0, 50.0, 250.0, 150.0));
        let cornered = drag(part, None, (100.0, 50.0), (0.0, 0.0));
        assert_eq!(cornered, area(0.0, 0.0, 200.0, 150.0));
    }

    #[test]
    fn a_ratio_stays_and_the_part_stays_inside() {
        let square = Area::of_ratio(SIZE, 1.0);
        assert_eq!(square, area(100.0, 0.0, 300.0, 200.0));
        let drawn = drag(Area::whole(SIZE), Some(1.0), (350.0, 100.0), (400.0, 200.0));
        assert_eq!(drawn, area(350.0, 100.0, 400.0, 150.0));
        let edged = drag(square, Some(1.0), (100.0, 100.0), (200.0, 100.0));
        assert_eq!(edged, area(200.0, 50.0, 300.0, 150.0));
        assert_eq!(square.pixels((400, 200)), (100, 0, 200, 200));
    }

    #[test]
    fn a_new_file_gets_a_name_that_is_free() {
        let folder = std::env::temp_dir().join(format!("medium-panels-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let input = folder.join("a.jpg");
        std::fs::write(&input, b"").unwrap();
        assert_eq!(free_name(&input, "edited", "png"), folder.join("a.png"));
        assert_eq!(
            free_name(&input, "edited", "jpg"),
            folder.join("a (edited).jpg")
        );
        std::fs::write(folder.join("a (edited).jpg"), b"").unwrap();
        assert_eq!(
            free_name(&input, "edited", "jpg"),
            folder.join("a (edited 2).jpg")
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
