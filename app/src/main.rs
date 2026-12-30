// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

// Without this, Windows opens a console beside the window. Output still reaches a pipe or file.
#![windows_subsystem = "windows"]

mod adjusting;
mod art;
mod batching;
mod bookmarking;
mod browsing;
mod comparing;
mod controls;
mod converting;
mod copies;
mod covers;
mod crashes;
mod details;
mod files;
mod filmstrip;
mod history;
mod holding;
mod keys;
mod lyrics;
mod media_controls;
mod media_details;
mod memory;
mod menus;
mod messages;
mod mini;
mod names;
mod opening;
mod options;
mod organising;
mod overlays;
mod panels;
mod placing;
mod player;
mod preloads;
mod previews;
mod remembering;
mod rendering;
mod repeating;
mod slideshow;
mod sound;
mod stage;
mod stepping;
mod subtitles;
mod tools;
mod updating;
mod viewer;
mod watching;

use medium_core::i18n::{tr, trf};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use medium_audio::Volume;
use medium_core::PRODUCT_NAME;
use medium_core::clock;
use medium_core::commands::{self, Command, Shortcut, ZOOM_STEP};
use medium_core::folder::Folder;
use medium_core::formats::{self, Kind};
use medium_core::history::{Card, Change};
use medium_core::playlist::{self, Entry, Playlist};
use medium_core::presets::Preset;
use medium_core::queue::{Queue, Repeat};
use medium_core::settings::{Id, Settings, Value};
use medium_images::Image;
use medium_images::details::Row;
use medium_media::Size;
use medium_platform::{MediaButton, MediaControls, Os, Place, Platform, TitleBar, choose_file};
use medium_render::{Gpu, Lens, Room, Shape, compiled_shaders};
use medium_ui::{Action, Cursor, Page, Recent, Step, Zoom};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Fullscreen, Window, WindowId};

use controls::{Controls, State};
use filmstrip::Filmstrip;
use holding::{Held, Release};
use memory::Memory;
use messages::{say, warn};
use opening::{GpuPlace, Opened, Turns};
use options::Options;
use organising::Organising;
use preloads::Preloads;
use rendering::{Rendering, Report};
use stage::Stage;
use subtitles::{Choice, Subtitles};

/// The size of the window for a quick look.
const PREVIEW_SIZE: (f64, f64) = (640.0, 420.0);

/// How often the GPU may be lost with one file before we stop trying.
const MOST_GPU_LOSSES: u32 = 3;

/// `--exit-after` counts from when the window is visible, or from this long after the start. The
/// start has a raised priority for this long at most.
const LONGEST_START: Duration = Duration::from_secs(10);

/// How often to look whether the start is over.
const START_STEP: Duration = Duration::from_millis(50);

/// How long to wait for the last user of a lost GPU.
const GPU_PATIENCE: Duration = Duration::from_secs(5);

/// How often to look whether the picture of the last seek has arrived while someone drags the seek
/// bar.
const DRAG_STEP: Duration = Duration::from_millis(8);

/// A touchpad scrolls by pixels. This many are one step.
const WHEEL_PIXELS: f64 = 100.0;

/// Results from other threads.
enum Event {
    /// The GPU is open, or why not.
    Gpu(Result<(), String>),
    /// The number says which request it answers.
    Opened(u32, Result<Opened, String>),
    /// The playlist with this number, or why it can't be read.
    Playlist(u32, Result<Playlist, String>),
    /// The folder of the file with this number.
    Listed(u32, Folder),
    /// The subtitles of the video with this number.
    Found(u32, Vec<Choice>),
    /// What a subtitle file that the user opened contains, for the video with this number.
    Added(u32, PathBuf, Vec<Choice>),
    /// The words of the music with this number, if there are any.
    Lyrics(u32, Option<Arc<medium_subtitles::Lyrics>>),
    /// More subtitles were read, or why they can't be.
    Subtitles(Result<(), String>),
    Rendering(Report),
    Interface(controls::Report),
    /// The file dialog has closed, with a file or without.
    Chosen(Option<PathBuf>),
    /// Why the history can't be saved.
    History(String),
    /// A media key, or a button of the taskbar or of the system's overlay.
    Media(MediaButton),
    /// A file on a card of the start page is not there.
    Missing(PathBuf),
    /// A picture for a card of the start page.
    Cover(covers::Moment, Arc<Image>),
    /// A file that could not be opened was moved or deleted.
    Gone(PathBuf),
    /// The picture of the file with this number is visible.
    Visible(u32),
    /// The neighbours of the file with this number are decoded.
    Preloaded(u32),
    Thumbnail(filmstrip::Made),
    /// A picture for the seek bar, of the file with this number.
    Preview(u64, Arc<medium_ui::Preview>),
    /// What is known about the open song.
    Art(u64, Arc<medium_ui::Art>),
    /// For the panel with this number.
    Panel(u64, panels::Message),
    Converting(converting::Message),
    /// Files for the page that converts many, or none if the user chose none.
    Picked(Option<Vec<PathBuf>>),
    OutputFolder(Option<PathBuf>),
    /// What the picture with this number says about itself.
    Details(u32, Arc<[Row]>),
    /// The picture to show beside the open one, or why it can't be.
    Compare(u32, Result<Image, String>),
    /// The folder dialog for this file has closed, with a folder or without.
    Folder(PathBuf, Option<PathBuf>),
    /// A delete, rename or move has ended.
    Changed(organising::Finished),
    /// What is known about a newer version.
    Update(updating::Progress),
}

/// The panel beside a picture, and the least width of a window that has it. As in main.slint.
const SIDE_WIDTH: f64 = 332.0;
const SIDE_FROM: f64 = 880.0;

/// The file that is open or being opened.
struct Current {
    path: PathBuf,
    name: String,
    asked: Instant,
    /// Where to start, in seconds.
    time: f64,
    /// Where in the file the entry starts and, if it is only a part, ends.
    start: f64,
    end: Option<f64>,
    /// Where the user once stopped, if it goes on there.
    resumed: Option<f64>,
    /// It is in the history.
    kept: bool,
    /// Files with subtitles that the user opened for it.
    subtitles: Vec<PathBuf>,
    /// How the user looks at it, if it is a picture.
    lens: Lens,
    /// The user didn't ask for this very file. It was next.
    automatic: bool,
}

/// What the window shows. Stays while the next file opens.
#[derive(Default)]
struct Shown {
    page: Option<Page>,
    name: String,
    /// Why there is no file, for the page that says so.
    problem: String,
    duration: Option<f64>,
    can_play: bool,
    has_sound: bool,
    /// Width and height of a video.
    video_size: Option<Size>,
}

/// Someone holds the seek bar.
struct Dragging {
    was_paused: bool,
    /// In seconds.
    time: f64,
    /// The time was not asked for yet, because the last picture is still on its way.
    waits: bool,
}

impl Current {
    fn new(entry: Entry) -> Self {
        Self {
            name: name(&entry),
            asked: Instant::now(),
            time: entry.start,
            start: entry.start,
            end: entry.end,
            resumed: None,
            kept: false,
            path: entry.path,
            subtitles: Vec::new(),
            lens: Lens::default(),
            automatic: false,
        }
    }
}

/// The title from the playlist, or the name of the file.
fn name(entry: &Entry) -> String {
    let file = entry.path.file_name().unwrap_or(entry.path.as_os_str());
    let file = || file.to_string_lossy().into_owned();
    entry.title.clone().unwrap_or_else(file)
}

struct App {
    started: Instant,
    /// The start still has a raised priority.
    hurried: bool,
    /// When the window became visible.
    ready: Option<Instant>,
    /// When the interface was drawn for the first time.
    interface_drawn: Option<Instant>,
    options: Options,
    events: EventLoopProxy<Event>,
    keys: ModifiersState,
    /// The key that is down and may play faster.
    held: Option<Held>,
    close_at: Option<Instant>,
    /// Commands to run at their time.
    later: VecDeque<(Instant, Command)>,
    /// Why the program ends with an error.
    problem: Option<String>,
    current: Option<Current>,
    /// The files beside the current one, or its playlist. Empty until they are known.
    queue: Queue,
    /// Which way the user last went through it.
    forward: bool,
    /// How many files in a row could not be opened and were passed over.
    passed_over: usize,
    preloads: Arc<Preloads>,
    filmstrip: Filmstrip,
    /// Editing, trimming and converting.
    panels: panels::Panels,
    /// Goes on whatever is open.
    converter: converting::Converter,
    /// Saved choices for converting many files.
    presets: Vec<Preset>,
    /// The pictures above the seek bar.
    previews: previews::Previews,
    arts: art::Arts,
    /// The panel about the open file.
    details: details::Panel,
    slideshow: slideshow::Slideshow,
    compare: Option<comparing::Compared>,
    /// Counts the pictures that were asked for to compare with.
    compares: u32,
    shown: Shown,
    /// How often the GPU was lost since the last file was asked for.
    gpu_losses: u32,
    dragging: Option<Dragging>,
    /// The part of the file that repeats.
    part: repeating::Part,
    /// Where the pointer is in the window.
    pointer: Option<PhysicalPosition<f64>>,
    /// Someone holds a file over the window.
    dropping: bool,
    /// The file dialog is open.
    choosing: bool,
    /// The file that is chosen next goes to the end of the list.
    adding: bool,
    /// From 0 to 1.
    level: f64,
    muted: bool,
    volume: Arc<Volume>,
    full_screen: bool,
    maximised: bool,
    /// Whether the window has the keyboard.
    active: bool,
    /// The first video is open and wants the whole screen, but the window isn't visible yet.
    wants_full_screen: bool,
    /// Deleting, renaming and moving.
    organising: Organising,
    settings: Settings,
    memory: Memory,
    updates: updating::Updates,
    history: history::Store,
    bookmarks: bookmarking::Bookmarking,
    /// Nothing is recorded and nothing of the past is shown.
    private: bool,
    /// Until when a second "Clear history" counts.
    confirm_clear: Option<Instant>,
    /// Files of the start page that are not there.
    missing: Vec<PathBuf>,
    /// The pictures of the cards of the start page.
    covers: covers::Covers,
    /// The playlist that was opened last.
    list: Option<PathBuf>,
    /// Since when the place in the playing file is not saved. Nothing while nothing plays.
    kept_at: Option<Instant>,
    /// Whether the settings page is open, and whether a video was paused for it.
    settings_page: Option<bool>,
    /// The name of the sound track that the user chose last. Also counts for the next files.
    sound_track: Option<String>,
    subtitles: Subtitles,
    lyrics: lyrics::Shown,
    /// What a command just did, and until when to show it.
    note: Option<(String, Instant)>,
    /// The command palette, while it is open.
    palette: Option<medium_ui::Palette>,
    /// The open list of subtitles or sound tracks.
    menu: Option<menus::Kind>,
    /// The window is small and stays over the others.
    mini: bool,
    /// What the window was before it became small.
    before_mini: Option<mini::Before>,
    /// The keys of the commands, and what the settings page does with them.
    keyboard: medium_ui::Keyboard,
    turns: Arc<Turns>,
    stage: Arc<Stage>,
    // Dropped in this order: the decoder closes after the render thread returned its frames.
    rendering: Option<Rendering>,
    file: Option<Opened>,
    controls: Controls,
    /// None in the background, and where the system has nothing of this.
    media: Option<MediaControls>,
    gpu: Arc<GpuPlace>,
    window: Option<Arc<Window>>,
    /// What the window was last told about its title bar.
    title_bar: Option<TitleBar>,
}

impl App {
    fn run(&mut self, events: &ActiveEventLoop, command: Command) {
        self.controls.wake();
        if command == Command::Palette {
            self.toggle_palette();
            return;
        }
        // What the palette was for is chosen, or something else happened. Removing a file from its
        // list leaves it open.
        if !matches!(command, Command::Forget(_)) {
            self.palette = None;
        }
        self.close_menu_for(&command);
        if matches!(command, Command::Open(_)) && self.are_settings_open() {
            self.toggle_settings();
        }
        if self.panels.is_open() && !panels::allows(&command) {
            return;
        }
        if self.slideshow_takes(&command) {
            return;
        }
        if matches!(
            command,
            Command::Slideshow | Command::Edit | Command::Convert | Command::ConvertMany
        ) {
            self.end_compare();
        }
        match command {
            Command::Compare => self.toggle_compare(),
            Command::LeaveFullScreen if self.compare.is_some() => self.end_compare(),
            Command::Slideshow => self.toggle_slideshow(),
            Command::Edit => self.toggle_panel(false),
            Command::Convert => self.toggle_panel(true),
            Command::ConvertMany => self.toggle_batch(),
            Command::Details => self.toggle_details(),
            Command::Open(path) if formats::is_subtitles(&path) && self.has_video() => {
                self.add_subtitles(path);
            }
            Command::Open(path) => {
                let entry = self.queue.find(&path).cloned();
                self.open_new(entry.unwrap_or_else(|| Entry::file(path)), true);
            }
            Command::OpenRecent(kind) => {
                if let Some(path) = self.recent_path(kind) {
                    self.run(events, Command::Open(path));
                }
            }
            Command::Delete => self.delete(),
            Command::Rename => self.rename_box(),
            Command::RenameTo(name) => self.rename_to(&name),
            Command::Move => self.choose_folder(),
            Command::MoveAgain => self.move_again(),
            Command::MoveTo(folder) => self.move_to(folder),
            Command::Undo => self.undo(),
            Command::PrivateMode => self.toggle_private(),
            Command::ClearHistory => self.clear_history(),
            Command::ForgetCard(number) => self.forget_card(number),
            Command::Forget(path) => self.forget(Change::Forget(path)),
            Command::Previous => self.browse(false),
            Command::Next => self.browse(true),
            Command::PlayEntry(number) => {
                if let Some(entry) = self.queue.go_to(number).cloned() {
                    self.play(entry, true);
                }
            }
            Command::Shuffle if !self.queue.goes_on() => {
                self.note(tr("Only music and playlists can be shuffled").into());
            }
            Command::Shuffle => {
                self.queue.toggle_shuffle();
                self.remember_order();
                let state = if self.queue.is_shuffled() {
                    "Shuffle: on"
                } else {
                    "Shuffle: off"
                };
                self.note(tr(state).into());
            }
            Command::Repeat => {
                self.queue.change_repeat();
                self.remember_order();
                let state = match self.queue.repeat() {
                    Repeat::Off => "Repeat: off",
                    Repeat::All => "Repeat: all",
                    Repeat::One => "Repeat: this one",
                };
                self.note(tr(state).into());
            }
            Command::PlayOrPause if self.is_at_end() => self.restart(),
            Command::PlayOrPause if self.stage.is_paused() => self.resume_playing(),
            Command::PlayOrPause => self.stage.set_paused(true),
            Command::StepFrame(forward) => self.step_frame(forward),
            Command::RepeatPart => self.repeat_part(),
            Command::Skip(steps) => match self.shown.page {
                Some(Page::Video | Page::Sound) => {
                    let seconds = steps * self.settings.number(Id::SkipTime);
                    self.seek(self.position() + seconds);
                }
                _ => self.browse(steps > 0.0),
            },
            Command::GoTo(time) => self.seek(time),
            Command::ChangeSpeed(steps) => {
                if self.has_time() {
                    self.held = None;
                    self.set_speed(self.stage.pace().0 + steps * commands::SPEED_STEP);
                }
            }
            Command::SetSpeed(speed) => {
                self.held = None;
                self.set_speed(speed);
            }
            Command::ChooseFile => {
                self.adding = false;
                self.choose_file();
            }
            Command::AddToList => {
                self.adding = true;
                self.choose_file();
            }
            Command::RemoveEntry(number) => {
                self.queue.remove_at(number);
            }
            Command::MoveEntry(number, earlier) => {
                self.queue.move_entry(number, earlier);
            }
            Command::SaveList => self.save_list(),
            Command::SetVolume(level) => self.set_volume(level, false),
            Command::ChangeVolume(steps) => self.change_volume(steps),
            Command::Mute => self.set_volume(self.level, !self.muted),
            Command::ShiftSound(seconds) => self.shift_sound(seconds),
            Command::Chapter(forward) => self.go_to_chapter(forward),
            Command::Bookmark => self.toggle_bookmark(),
            Command::NextSoundTrack => self.next_sound_track(),
            Command::SoundMenu => self.toggle_menu(menus::Kind::Sound),
            Command::ChooseSoundTrack(number) => self.choose_sound_track(number),
            Command::SubtitleMenu => self.toggle_menu(menus::Kind::Subtitles),
            Command::ChooseSubtitles(number) => self.choose_subtitles(number),
            Command::MiniWindow => self.toggle_mini(),
            Command::CopyProblem => self.copy_problem(),
            Command::NightMode => {
                let on = !self.settings.is_on(Id::NightMode);
                self.set(Id::NightMode, Value::Switch(on));
                let state = if on {
                    "Night mode: on"
                } else {
                    "Night mode: off"
                };
                self.note(tr(state).into());
            }
            Command::NextSubtitles => self.next_subtitles(),
            Command::Lyrics => self.toggle_lyrics(),
            Command::ShiftSubtitles(seconds) => self.shift_subtitles(seconds),
            Command::SizeSubtitles(size) => self.size_subtitles(size),
            Command::GrowSubtitles(change) => {
                self.size_subtitles(self.settings.part(Id::SubtitleSize) + change);
            }
            Command::ZoomBy(factor) => {
                self.look(|lens, room| lens.zoom_by(room, factor, None));
                self.note_zoom();
            }
            Command::ZoomTo(scale) => {
                self.look(|lens, room| lens.zoom_to(room, scale, None));
                self.note_zoom();
            }
            Command::Fit => {
                self.look(|lens, room| lens.zoom_to(room, 0.0, None));
                self.note_zoom();
            }
            Command::Rotate(quarters) => self.look(|lens, _| lens.turn(quarters)),
            Command::Look(x, y) => self.look(|lens, room| {
                let (width, height) = room.window;
                lens.move_by(room, [-x * width as f64, -y * height as f64]);
            }),
            Command::Thumbnails => self.toggle_thumbnails(),
            Command::FullScreen => {
                self.leave_mini();
                self.fill_screen(!self.full_screen);
            }
            Command::LeaveFullScreen if self.full_screen => self.fill_screen(false),
            Command::LeaveFullScreen if self.mini => self.leave_mini(),
            Command::LeaveFullScreen if self.options.preview => self.quit(events),
            // Escape closes what is open, once there is nothing else to leave.
            Command::LeaveFullScreen => {
                if !self.dismiss_details() {
                    self.go_home();
                }
            }
            Command::Minimise => self.minimise(),
            Command::Maximise => {
                self.leave_mini();
                self.maximise();
            }
            Command::Settings => self.toggle_settings(),
            Command::Home => self.go_home(),
            // Done above.
            Command::Palette => {}
            Command::ChangeKeys(name) => self.wait_for_keys(name),
            Command::AssignKeys(name, keys) => self.assign_keys(name, keys),
            Command::ResetKeys(name) => self.reset_keys(name),
            Command::Set(id, value) => self.set(id, value),
            Command::CheckForUpdates => self.check_for_updates(),
            Command::InstallUpdate => self.install_update(events),
            Command::OpenDownloadPage => self.open_download_page(),
            Command::Quit => self.quit(events),
        }
    }

    /// The open picture or video and the window, if there are both.
    /// How many pixels at the right the panel about a picture takes.
    fn side(&self) -> u32 {
        let Some(window) = &self.window else { return 0 };
        let scale = window.scale_factor();
        let is_wide = f64::from(window.inner_size().width) / scale >= SIDE_FROM;
        let is_shown = self.shown.page == Some(Page::Picture)
            && !self.are_settings_open()
            && !self.panels.is_open()
            && !self.details_rows().is_empty();
        match is_wide && is_shown {
            true => (SIDE_WIDTH * scale).round() as u32,
            false => 0,
        }
    }

    fn room(&self) -> Option<Room> {
        let shape = match self.file.as_ref()?.size() {
            Some((width, height)) => Shape::image(width, height),
            None => {
                let (width, height) = self.shown.video_size.filter(|_| self.has_video())?.shown;
                Shape {
                    width,
                    height,
                    can_grow: true,
                }
            }
        };
        let mut window = self.window.as_ref()?.inner_size();
        window.width = window.width.saturating_sub(self.side());
        // A minimised window has no size.
        (window.width > 0 && window.height > 0).then(|| Room {
            shape,
            window: (self.picture_width(window.width), window.height),
        })
    }

    /// Changes how the user looks at the open picture.
    fn look(&mut self, change: impl FnOnce(&mut Lens, &Room)) {
        let (Some(room), Some(current)) = (self.room(), &mut self.current) else {
            return;
        };
        let before = current.lens;
        change(&mut current.lens, &room);
        if current.lens != before {
            self.stage.look(current.lens);
        }
    }

    /// Says how large a video is shown. A picture has its size in the controls.
    fn note_zoom(&mut self) {
        if !self.has_video() {
            return;
        }
        let lens = self.current.as_ref().map(|current| current.lens);
        if let Some((lens, room)) = lens.zip(self.room()) {
            let text = match lens.fits(&room) {
                true => tr("Zoom: fit").into(),
                false => trf("Zoom: {}%", &[&(lens.scale(&room) * 100.0).round()]),
            };
            self.note(text);
        }
    }

    fn zoom(&self) -> Option<Zoom> {
        let (room, lens) = (self.room()?, self.current.as_ref()?.lens);
        let [width, height] = lens.size(&room);
        Some(Zoom {
            size: (width as u32, height as u32),
            scale: lens.scale(&room),
            fits: lens.fits(&room),
            part: lens.part(&room),
        })
    }

    /// Whether a part of the open picture is outside the window.
    fn is_zoomed(&self) -> bool {
        let lens = self.current.as_ref().map(|current| current.lens);
        let both = lens.zip(self.room());
        both.is_some_and(|(lens, room)| lens.can_move(&room))
    }

    fn open_new(&mut self, entry: Entry, resume: bool) {
        self.abandon_key();
        self.keep_position();
        self.kept_at = None;
        // Each file starts with its sound where the file has it.
        self.stage.set_sound_delay(0.0);
        let mut current = Current::new(entry);
        if resume {
            self.resume(&mut current);
        }
        self.begin(current);
    }

    /// Closes what is open and shows the start page. The place in the file is kept.
    fn go_home(&mut self) {
        if self.are_settings_open() {
            self.toggle_settings();
        }
        if self.current.is_none() {
            return;
        }
        self.abandon_key();
        self.keep_position();
        self.kept_at = None;
        // Whatever still works on the file stops.
        self.turns.ask();
        self.end_compare();
        self.menu = None;
        self.organising.renaming = None;
        self.current = None;
        let remembers = self.settings.is_on(Id::Remember);
        let remembered = |id| remembers && self.settings.is_on(id);
        self.queue = Queue::new(remembered(Id::Shuffle), remembered(Id::RepeatAll));
        self.passed_over = 0;
        self.previews.close();
        self.arts.close();
        self.subtitles.close();
        self.lyrics.close();
        self.filmstrip.hold();
        self.dragging = None;
        self.part = repeating::Part::default();
        // Closing a decoder can take a moment.
        let old = self.file.take();
        std::thread::spawn(move || drop(old));
        self.stage.clear();
        self.shown = Shown {
            page: Some(Page::Start),
            ..Shown::default()
        };
        self.set_title(None);
        self.check_recent();
    }

    /// Where the window finds the things in its title bar.
    fn title_bar_places(&self, has_home: bool) -> TitleBar {
        let search = match self.settings.is_on(Id::SearchField) {
            true => medium_ui::SEARCH_WIDTH,
            false => 0.0,
        };
        TitleBar {
            height: medium_ui::TITLE_BAR_HEIGHT,
            button_width: medium_ui::WINDOW_BUTTON_WIDTH,
            search: (search, medium_ui::SEARCH_LEAST_WIDTH),
            back: match has_home {
                true => medium_ui::BACK_WIDTH,
                false => 0.0,
            },
        }
    }

    /// The things in the title bar come and go.
    fn follow_title_bar(&mut self, state: &State) {
        let has_home = medium_ui::has_home(state.page, state.mini, state.editor.is_some());
        let places = self.title_bar_places(has_home);
        if let Some(window) = &self.window
            && self.title_bar != Some(places)
        {
            Os::add_title_bar(window, places);
            self.title_bar = Some(places);
        }
    }

    /// Opens a file at a time, in seconds.
    fn open_from(&mut self, entry: Entry, time: f64) {
        self.abandon_key();
        self.keep_position();
        self.kept_at = None;
        let mut current = Current::new(entry);
        current.time = time;
        self.begin(current);
    }

    /// Opens the command palette, or closes it. Panels and the box for a name keep the keyboard.
    fn toggle_palette(&mut self) {
        if self.palette.take().is_some() || self.panels.is_open() {
            return;
        }
        self.organising.renaming = None;
        self.palette = Some(medium_ui::Palette {
            files: self.recent_files().into(),
        });
    }

    fn begin(&mut self, current: Current) {
        self.palette = None;
        self.menu = None;
        self.end_compare();
        self.organising.renaming = None;
        self.current = Some(current);
        self.previews.close();
        self.arts.close();
        self.panels.close();
        self.gpu_losses = 0;
        self.dragging = None;
        self.part = repeating::Part::default();
        self.subtitles.close();
        self.lyrics.close();
        self.stage.set_paused(false);
        self.open();
    }

    /// Whether a video is open.
    fn has_video(&self) -> bool {
        self.file
            .as_ref()
            .is_some_and(|file| file.page() == Page::Video)
    }

    /// Says what a command just did.
    fn note(&mut self, text: String) {
        self.note = Some((text, Instant::now() + controls::NOTE));
    }

    /// Reads a subtitle file for the open video.
    fn add_subtitles(&mut self, path: PathBuf) {
        let Some(current) = &self.current else {
            return;
        };
        let (video, number) = (current.path.clone(), self.turns.current());
        let events = self.events.clone();
        std::thread::spawn(move || {
            let choices = subtitles::open(&path, &video);
            let _ = events.send_event(Event::Added(number, path, choices));
        });
    }

    pub(crate) fn next_sound_track(&mut self) {
        let player = match &mut self.file {
            Some(Opened::Media(player)) if player.has_sound => player,
            _ => return,
        };
        if !player.has_sound_choice() {
            return self.note(tr("This file has only one sound track").into());
        }
        let result = player.next_sound_track();
        let name = player.sound_track().unwrap_or_default().to_string();
        match result {
            Ok(()) => {
                self.note(trf("Sound track: {}", &[&name]));
                self.sound_track = Some(name);
            }
            Err(problem) => {
                warn(format_args!("sound track: {problem}"));
                self.note(sentence(&problem));
            }
        }
    }

    fn next_subtitles(&mut self) {
        if !self.has_video() {
            return;
        }
        if !self.subtitles.has_any() {
            return self.note(tr("This video has no subtitles").into());
        }
        self.subtitles.next();
        self.note_subtitles();
    }

    /// Puts something on the clipboard and returns whether that worked. The clipboard of the user
    /// stays as it is while a window in the background works.
    fn put_on_clipboard(&self, put: impl FnOnce(&Window) -> bool) -> bool {
        let window = self.window.as_deref();
        self.options.place == Place::Desktop && window.is_some_and(put)
    }

    /// Copies why the file can't be opened.
    fn copy_problem(&mut self) {
        if self.shown.problem.is_empty() {
            return;
        }
        let text = format!("{}: {}", self.shown.name, self.shown.problem);
        let copied = self.put_on_clipboard(|window| Os::copy_text(window, &text));
        self.note(match copied {
            true => tr("Copied").into(),
            false => tr("Couldn't copy").into(),
        });
    }

    pub(crate) fn note_subtitles(&mut self) {
        let name = self.subtitles.name().unwrap_or(tr("off"));
        self.note(trf("Subtitles: {}", &[&name]));
    }

    fn shift_subtitles(&mut self, seconds: f64) {
        if self.subtitles.name().is_none() {
            return;
        }
        let delay = self.subtitles.shift(seconds);
        self.controls.refresh();
        self.note(match delay {
            0.0 => tr("Subtitles on time").into(),
            delay if delay > 0.0 => trf("Subtitles {} s later", &[&format!("{delay:.1}")]),
            delay => trf("Subtitles {} s earlier", &[&format!("{:.1}", -delay)]),
        });
    }

    fn size_subtitles(&mut self, size: f64) {
        if self.has_video() {
            self.set(Id::SubtitleSize, Value::Number(size * 100.0));
            let size = self.settings.number(Id::SubtitleSize);
            self.note(trf("Subtitle size: {}%", &[&size]));
        }
    }

    /// Goes to a time of the current entry.
    fn seek(&self, time: f64) {
        if let Some(file) = &self.file {
            file.seek(self.start() + time.max(0.0));
            self.controls.refresh();
        }
    }

    fn set_speed(&mut self, speed: f64) {
        let speed = speed.clamp(*commands::SPEEDS.start(), *commands::SPEEDS.end());
        self.stage.set_speed(speed);
        self.controls.refresh();
        if self.has_time() {
            self.note(trf("Speed: {}x", &[&speed]));
        }
    }

    /// Whether holding the key for jumping forward can play faster instead.
    fn can_hold(&self) -> bool {
        matches!(self.shown.page, Some(Page::Video | Page::Sound))
            && !self.stage.is_paused()
            && !self.is_at_end()
    }

    fn release_key(&mut self, events: &ActiveEventLoop, event: &KeyEvent, is_synthetic: bool) {
        let held = self
            .held
            .take_if(|held| event.physical_key == PhysicalKey::Code(held.key));
        match held.map(Held::release) {
            Some(Release::Speed(speed)) => self.set_speed(speed),
            // The system lets keys go when the window loses the keyboard. That is no tap.
            Some(Release::Jump(steps)) if !is_synthetic => self.run(events, Command::Skip(steps)),
            _ => {}
        }
    }

    /// Forgets a held key without doing what letting it go would do.
    fn abandon_key(&mut self) {
        if let Some(speed) = self.held.take().and_then(Held::abandon) {
            self.set_speed(speed);
        }
    }

    /// Starts to play faster once a key was held long enough. Returns when to look again.
    fn follow_key(&mut self, now: Instant) -> Option<Instant> {
        let speed = self.stage.pace().0;
        let held = self.held.as_mut()?;
        if let Some(faster) = held.follow(now, speed) {
            self.set_speed(faster);
        }
        self.held.as_ref().and_then(Held::due)
    }

    /// Follows the seek bar. Playback rests meanwhile.
    /// Shows what is at the place under the pointer on the seek bar.
    fn point_at(&mut self, part: Option<f64>) {
        let time = part
            .zip(self.duration())
            .map(|(part, length)| part * length);
        let path = self.current.as_ref().map(|current| current.path.clone());
        match (time, path) {
            (Some(time), Some(path)) if self.has_video() => {
                let events = self.events.clone();
                let time = self.start() + time;
                let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
                self.previews
                    .point(&path, time, scale, move |file, picture| {
                        let _ = events.send_event(Event::Preview(file, picture));
                    });
            }
            _ => self.previews.leave(),
        }
    }

    fn drag(&mut self, step: Step, part: f64) {
        let Some(duration) = self.duration() else {
            return;
        };
        let time = part * duration;
        let dragging = self.dragging.get_or_insert_with(|| Dragging {
            was_paused: self.stage.is_paused(),
            time,
            waits: true,
        });
        (dragging.time, dragging.waits) = (time, true);
        if step == Step::End {
            let was_paused = dragging.was_paused;
            self.dragging = None;
            self.seek(time);
            self.stage.set_paused(was_paused);
        } else {
            self.stage.set_paused(true);
        }
    }

    /// Gives up the priority of the start once the window shows what was asked for. Returns when
    /// to look again.
    fn follow_start(&mut self, now: Instant) -> Option<Instant> {
        if !self.hurried {
            return None;
        }
        let is_shown = match self.shown.page {
            // The file is still opening.
            None => false,
            Some(Page::Video | Page::Picture) => self.stage.stats().first_picture.is_some(),
            Some(_) => true,
        };
        let is_drawn = self.ready.is_some() && self.interface_drawn.is_some();
        if (is_shown && is_drawn) || now >= self.started + LONGEST_START {
            Os::end_start();
            self.hurried = false;
            return None;
        }
        Some(now + START_STEP)
    }

    /// Shows the picture where the seek bar is held, once the last one is visible. Returns when to
    /// look again.
    fn follow_drag(&mut self, now: Instant) -> Option<Instant> {
        let dragging = self.dragging.as_mut().filter(|dragging| dragging.waits)?;
        if self.stage.is_seeking() {
            return Some(now + DRAG_STEP);
        }
        dragging.waits = false;
        let time = dragging.time;
        self.seek(time);
        None
    }

    fn set_volume(&mut self, level: f64, muted: bool) {
        // Rounded, so that many small steps end exactly where they should.
        self.level = (level.clamp(0.0, 2.0) * 1000.0).round() / 1000.0;
        self.muted = muted;
        // Tests run in the background and must not be heard either.
        let is_silent = muted || self.options.place == Place::Background;
        self.volume.set(if is_silent { 0.0 } else { self.level });
        self.remember_volume();
    }

    fn change_volume(&mut self, steps: f64) {
        let change = steps * self.settings.part(Id::VolumeStep);
        let was_louder = self.level > 1.0;
        self.set_volume(self.level + change, false);
        // The slider ends at 100%, so it can't show this.
        if was_louder || self.level > 1.0 {
            self.note(trf("Volume: {}%", &[&(self.level * 100.0).round()]));
        }
    }

    fn shift_sound(&mut self, seconds: f64) {
        if self.shown.page != Some(Page::Video) || !self.shown.has_sound {
            return;
        }
        // Further apart, one of the two would run out of data to read.
        let delay = (self.stage.sound_delay() + seconds).clamp(-2.0, 2.0);
        let delay = (delay * 10.0).round() / 10.0;
        self.stage.set_sound_delay(delay);
        self.note(trf("Sound delay: {} s", &[&format!("{delay:+.1}")]));
    }

    pub(crate) fn fill_screen(&mut self, full_screen: bool) {
        self.full_screen = full_screen;
        // A window that fills the screen can't stay in the background.
        if self.options.place == Place::Desktop
            && let Some(window) = &self.window
        {
            window.set_fullscreen(full_screen.then_some(Fullscreen::Borderless(None)));
        }
    }

    /// A window in the background must stay where nobody sees it, and minimising may show a part
    /// of it. There, the command only acts as if the window was minimised, and a second time as
    /// if it was brought back.
    fn minimise(&self) {
        match (self.options.place, &self.window) {
            (Place::Background, _) => self.stage.set_hidden(!self.stage.is_hidden()),
            (Place::Desktop, Some(window)) => window.set_minimized(true),
            (Place::Desktop, None) => {}
        }
    }

    /// Makes the window as large as the display allows, or as large as before.
    pub(crate) fn maximise(&mut self) {
        if self.full_screen {
            self.fill_screen(false);
        }
        self.maximised = !self.maximised;
        if self.options.place == Place::Desktop
            && let Some(window) = &self.window
        {
            window.set_maximized(self.maximised);
        }
    }

    /// A hidden window can't fill the screen, so this waits until it is visible.
    fn fill_screen_if_wanted(&mut self) {
        if self.ready.is_some() && std::mem::take(&mut self.wants_full_screen) {
            self.fill_screen(true);
        }
    }

    fn choose_file(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        if self.choosing || self.options.place == Place::Background {
            return;
        }
        self.choosing = true;
        let filters = [
            (trf("Everything {} opens", &[&PRODUCT_NAME]), None),
            (tr("Video").into(), Some(Kind::Video)),
            (tr("Music").into(), Some(Kind::Audio)),
            (tr("Pictures").into(), Some(Kind::Picture)),
        ];
        let mut filters: Vec<_> = filters
            .into_iter()
            .map(|(name, kind)| (name, formats::extensions(kind)))
            .collect();
        filters[0].1.extend(formats::SUBTITLES);
        filters[0].1.extend(formats::PLAYLISTS);
        filters.push(("Subtitles".into(), formats::SUBTITLES.to_vec()));
        filters.push(("Playlists".into(), formats::PLAYLISTS.to_vec()));
        let events = self.events.clone();
        choose_file(window, &filters, move |path| {
            let _ = events.send_event(Event::Chosen(path));
        });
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
        self.filmstrip.hold();
        let old = self.file.take();
        let (stage, events) = (self.stage.clone(), self.events.clone());
        let (gpu, turns) = (self.gpu.clone(), self.turns.clone());
        let (path, forward) = (current.path.clone(), self.forward);
        let added = current.subtitles.clone();
        let (preloads, mut queue) = (self.preloads.clone(), self.queue.clone());
        let settings = player::Settings {
            time: current.time,
            // After a loss, decode apart from the renderer, so it can't happen again.
            share_gpu: self.gpu_losses == 0,
            volume: self.volume.clone(),
            sound_track: self.sound_track.clone(),
            language: self.settings.language(Id::SoundLanguage),
            captions: self.subtitles.captions(),
        };
        std::thread::spawn(move || {
            drop(old);
            let report_if_gone = |failed: bool| {
                if failed && remembering::is_gone(&path) {
                    let _ = events.send_event(Event::Gone(path.clone()));
                }
            };
            if formats::is_playlist(&path) {
                let list = playlist::read(&path);
                report_if_gone(list.is_err());
                let _ = events.send_event(Event::Playlist(number, list));
                return;
            }
            let is_current = || turns.is_current(number);
            let result = Opened::open(
                &path,
                settings,
                stage.clone(),
                &gpu,
                &preloads,
                &turns,
                number,
            );
            let is_media = matches!(result, Ok(Some(Opened::Media(_))));
            let video = match &result {
                Ok(Some(file)) if file.page() == Page::Video => Some(file.subtitles()),
                _ => None,
            };
            let tags = match &result {
                Ok(Some(file)) => file.lyrics_tags(),
                _ => None,
            };
            report_if_gone(result.is_err());
            if let Some(result) = result.transpose() {
                let _ = events.send_event(Event::Opened(number, result));
            }
            if !is_current() {
                return;
            }
            if let Some(tags) = tags {
                let found = lyrics::find(&path, &tags);
                let _ = events.send_event(Event::Lyrics(number, found));
            }
            if let Some(inside) = video {
                let found = subtitles::find(&path, &inside, &added);
                let _ = events.send_event(Event::Found(number, found));
            }
            if !queue.is_playlist() {
                let folder = Folder::around(&path);
                let _ = events.send_event(Event::Listed(number, folder.clone()));
                queue.show_folder(folder);
            }
            let sides = [forward, !forward].map(|side| queue.neighbour(side));
            let wanted = sides.into_iter().flatten().filter(|_| !is_media);
            let wanted = wanted.map(|entry| entry.path.as_path());
            // Decoding would slow down the way of this picture to the window.
            stage.wait_for_picture();
            let _ = events.send_event(Event::Visible(number));
            preloads.prepare(&wanted.collect::<Vec<_>>(), is_current);
            let _ = events.send_event(Event::Preloaded(number));
        });
    }

    /// Chooses what the strip below a picture shows.
    fn follow_strip(&mut self) {
        let is_wanted =
            self.shown.page == Some(Page::Picture) && self.settings.is_on(Id::Thumbnails);
        let window = self.window.as_ref().filter(|_| is_wanted);
        let reach = window.and_then(|window| {
            let size: LogicalSize<f64> = window.inner_size().to_logical(window.scale_factor());
            medium_ui::strip_reach(size.width, size.height)
        });
        let events = self.events.clone();
        self.filmstrip
            .update(&self.queue, reach, &self.preloads, move || {
                Box::new(move |made| {
                    let _ = events.send_event(Event::Thumbnail(made));
                })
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
        // These pages are nothing but interface. A video or picture doesn't wait for it.
        let needs_cover = matches!(
            self.shown.page,
            Some(Page::Start | Page::Sound | Page::Problem)
        );
        let window = window.clone();
        match Rendering::start(gpu, window, self.stage.clone(), needs_cover, report) {
            Ok(rendering) => self.rendering = Some(rendering),
            Err(problem) => return self.show_problem(&problem),
        }
        if needs_cover {
            self.open_interface();
        }
    }

    fn open_interface(&mut self) {
        let state = self.interface_state();
        if let (Some(window), Some(gpu)) = (&self.window, self.gpu.get()) {
            let events = self.events.clone();
            let report = move |report| {
                let _ = events.send_event(Event::Interface(report));
            };
            let stage = self.stage.clone();
            self.controls.open(gpu, window, stage, state, report);
        }
    }

    fn interface_state(&self) -> State {
        let (dragging, shown) = (self.dragging.as_ref(), &self.shown);
        let is_paused = dragging.map_or_else(|| self.stage.is_paused(), |d| d.was_paused);
        State {
            page: match self.are_settings_open() {
                true => Page::Settings,
                false => shown.page.unwrap_or(Page::Opening),
            },
            name: shown.name.clone(),
            problem: shown.problem.clone(),
            start: self.start(),
            duration: self.duration(),
            chapters: match &self.file {
                Some(Opened::Media(player)) => {
                    player.chapters.iter().map(|(start, _)| *start).collect()
                }
                _ => Vec::new(),
            },
            bookmarks: self.bookmarks_shown(),
            editor: self.panels.view().map(Arc::new),
            preview: self.previews.picture(),
            art: self.arts.found(),
            speed: self.stage.pace().0,
            can_play: shown.can_play,
            has_sound: shown.has_sound,
            playing: !is_paused && (dragging.is_some() || !self.stage.is_at_end()),
            held: dragging.map(|d| d.time),
            level: self.level,
            muted: self.muted,
            full_screen: self.full_screen,
            maximised: self.maximised,
            active: self.active,
            queue: self.queue.clone(),
            renaming: self.organising.renaming.as_deref().map(|path| {
                let stem = path.file_stem().unwrap_or_default();
                stem.to_string_lossy().into_owned()
            }),
            dropping: self.dropping,
            sound_track: self.sound_track_name().into(),
            has_subtitles: self.subtitles.has_any(),
            subtitles_name: self.subtitles.name().unwrap_or_default().into(),
            subtitles: self.subtitles.track(),
            lyrics: self.lyrics.visible(),
            video_size: shown.video_size,
            zoom: self.zoom(),
            strip: self.filmstrip.tiles(),
            details: self.details_rows(),
            faded: self.slideshow.is_dark(),
            settings: self.settings,
            update: self.updates.status.clone(),
            note: self.note.clone(),
            palette: self.palette.clone(),
            keyboard: self.keyboard.clone(),
            menu: self.menu_shown(),
            mini: self.mini,
            // Only these pages show it, and it takes a moment to gather.
            recent: match (self.are_settings_open(), shown.page) {
                (false, Some(Page::Start)) | (true, _) => self.recent(),
                _ => Recent {
                    private: self.private,
                    ..Recent::default()
                },
            },
        }
    }

    /// Empty if there is nothing to choose from.
    fn sound_track_name(&self) -> &str {
        let track = self.file.as_ref().and_then(|file| file.sound_track());
        track.unwrap_or_default()
    }

    /// Opens the GPU again and continues where playback stopped.
    fn recover(&mut self, problem: String) {
        warn(format_args!("the GPU stopped working: {problem}"));
        crashes::record("the GPU stopped working", &problem);
        self.rendering = None;
        self.end_compare();
        self.file = None;
        self.controls.close();
        self.subtitles.close();
        self.stage.forget_cover();
        if let Some(dragging) = self.dragging.take() {
            self.stage.set_paused(dragging.was_paused);
        }
        let old = self.gpu.take();
        let old = old.map_or(Weak::new(), |gpu| Arc::downgrade(&gpu));
        if let Some(current) = &mut self.current {
            current.time = self.stage.position();
        }
        self.gpu_losses += 1;
        if self.gpu_losses < MOST_GPU_LOSSES {
            self.open_gpu(old);
            self.open();
        } else {
            // A file that is still opening uses the old GPU.
            self.turns.ask();
            self.show_problem(&problem);
        }
    }

    /// The video goes on without these.
    fn show_subtitle_problem(&mut self, problem: &str) {
        warn(format_args!("subtitles: {problem}"));
        self.note(sentence(problem));
    }

    /// The file can't be opened. If it only came next, the one after it follows.
    fn show_file_problem(&mut self, problem: &str) {
        let is_automatic = self.current.as_ref().is_some_and(|c| c.automatic);
        let count = self.queue.entries().len();
        if is_automatic && self.passed_over + 1 < count {
            self.passed_over += 1;
            let name = self.current.as_ref().map_or("", |c| &c.name);
            warn(format_args!("passed over {name}: {problem}"));
            if self.go_on() {
                return;
            }
        }
        self.passed_over = 0;
        self.stage.clear();
        warn(format_args!("{problem}"));
        self.shown = Shown {
            page: Some(Page::Problem),
            problem: sentence(problem),
            ..Shown::default()
        };
        self.set_title(None);
    }

    /// Without drawing, only the title can say why.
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
        let private = self.private.then_some("Private");
        let parts = parts.into_iter().chain([private]).flatten();
        let mut title: String = parts.flat_map(|p| [p, " - "]).collect();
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
        let window_size = self.window.as_ref().map_or(String::new(), |window| {
            let size = window.inner_size();
            format!("{} x {}", size.width, size.height)
        });
        let ms = |time: Duration| format!("{:.1} ms", time.as_secs_f64() * 1e3);
        let between = |from: Option<Instant>, to: Option<Instant>| match (from, to) {
            (Some(from), Some(to)) => ms(to.saturating_duration_since(from)),
            _ => "-".into(),
        };
        let start = Some(self.started);
        let asked = self.current.as_ref().map(|current| current.asked);
        let page = self.interface_state().page;
        let muted = if self.muted { ", muted" } else { "" };
        let place = self.queue.place();
        let place = place.map_or("-".into(), |(number, count)| format!("{number} of {count}"));
        let track = self.subtitles.track();
        let text = track.map_or(String::new(), |track| track.describe(self.stage.position()));
        let zoom = self.zoom().map_or("-".into(), |zoom| {
            let (width, height) = zoom.size;
            let fits = if zoom.fits { ", fits" } else { "" };
            format!("{:.1} % of {width} x {height}{fits}", zoom.scale * 100.0)
        });
        let lens = self.current.as_ref().map(|current| current.lens);
        let middle = lens.zip(self.room()).map_or("-".into(), |(lens, room)| {
            let [x, y] = lens.middle(&room);
            format!("{x:.3}, {y:.3}")
        });
        let resumed = self.current.as_ref().and_then(|current| current.resumed);
        let resumed = resumed.map_or("-".into(), |time| format!("{time:.3} s"));
        let [video, music, pictures] = self.recent().cards.map(describe);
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
            ("slowest sound change", ms(stats.slowest_sound_change)),
            ("slowest seek", ms(stats.slowest_seek)),
            ("slowest look", ms(stats.slowest_look)),
            ("zoom", zoom),
            ("middle", middle),
            ("art", self.arts.describe()),
            ("filmstrip", self.filmstrip.describe()),
            ("filmstrip filled", between(asked, self.filmstrip.filled())),
            ("picture", format!("{:.3} s", stats.picture.unwrap_or(-1.0))),
            ("position", format!("{:.3} s", self.stage.position())),
            ("interface", between(start, self.interface_drawn)),
            ("compiled shaders", compiled_shaders().to_string()),
            ("page", format!("{page:?}")),
            ("name", self.shown.name.clone()),
            ("file", place),
            ("playlist", self.queue.name().into()),
            ("shuffled", self.queue.is_shuffled().to_string()),
            ("repeat", format!("{:?}", self.queue.repeat())),
            ("volume", format!("{}{muted}", self.level)),
            ("full screen", self.full_screen.to_string()),
            ("maximised", self.maximised.to_string()),
            ("window size", window_size),
            ("sound track", self.sound_track_name().into()),
            ("subtitles", self.subtitles.name().unwrap_or("off").into()),
            (
                "subtitle size",
                self.settings.part(Id::SubtitleSize).to_string(),
            ),
            ("subtitle text", text),
            ("part", self.describe_part()),
            ("slideshow", self.slideshow.is_running().to_string()),
            ("bookmarks", self.describe_bookmarks()),
            ("subtitle changes", stats.subtitle_changes.to_string()),
            (
                "latest subtitle",
                format!("{:.1} ms", stats.latest_subtitle * 1e3),
            ),
            ("styled subtitles", stats.overlays.to_string()),
            ("late styled subtitles", stats.late_overlays.to_string()),
            ("slowest styled subtitle", ms(stats.slowest_overlay)),
            ("settings", self.settings.describe()),
            (
                "note",
                self.note.as_ref().map_or("", |(text, _)| text).into(),
            ),
            ("private", self.private.to_string()),
            ("resumed", resumed),
            ("recent video", video),
            ("recent music", music),
            ("recent pictures", pictures),
        ] {
            say(format_args!("{name}: {value}"));
        }
    }
}

impl App {
    fn refresh_look(&mut self) {
        if let Some(window) = &self.window {
            self.controls.refresh_look(window);
        }
    }

    /// Changes the volume, or the size of a picture.
    fn turn_wheel(&mut self, steps: f64) {
        self.controls.wake();
        let at = self.pointer.map(|at| self.in_half([at.x, at.y]));
        // Ctrl and the wheel zoom a video, whose wheel otherwise changes the volume.
        if self.has_video() && Os::primary_key(self.keys) {
            self.look(|lens, room| lens.zoom_by(room, ZOOM_STEP.powf(steps), at));
            self.note_zoom();
        } else if self.shown.has_sound {
            self.change_volume(steps);
        } else if self.shown.page == Some(Page::Picture) {
            self.look(|lens, room| lens.zoom_by(room, ZOOM_STEP.powf(steps), at));
        }
    }

    fn press_key(&mut self, events: &ActiveEventLoop, event: &KeyEvent) {
        let primary = Os::primary_key(self.keys);
        // While a command waits for new keys, the next ones are its own.
        if let Some(name) = self.keyboard.waiting {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => self.wait_for_keys(None),
                Key::Named(NamedKey::Tab) => self.controls.move_focus(self.keys.shift_key()),
                // For the button that takes keys from another command.
                Key::Named(NamedKey::Enter) if !event.repeat => self.controls.press_focused(),
                _ if event.repeat || (self.keys.alt_key() && !primary) => {}
                _ => {
                    let by_place = keys::by_place(event.physical_key).filter(|_| !primary);
                    if let Some(key) = by_place.or_else(|| keys::translate(&event.logical_key)) {
                        let shift = self.keys.shift_key();
                        self.press_new_keys(name, Shortcut::pressed(primary, shift, key));
                    }
                }
            }
            return;
        }
        // While the palette is open, keys search in it.
        if self.palette.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => self.palette = None,
                Key::Named(NamedKey::Enter) if !event.repeat => self.controls.press_focused(),
                _ if primary && !self.keys.alt_key() => {
                    let shift = self.keys.shift_key();
                    let key = keys::translate(&event.logical_key);
                    let keys = key.map(|key| Shortcut::pressed(primary, shift, key));
                    let command = keys.and_then(|keys| self.keyboard.keymap.command(keys));
                    if command == Some(Command::Palette) && !event.repeat {
                        self.palette = None;
                    }
                }
                _ => {
                    if let Some(typed) = keys::typed(event) {
                        self.controls.write(typed);
                    }
                }
            }
            return;
        }
        if self.menu.is_some() && event.logical_key == Key::Named(NamedKey::Escape) {
            self.menu = None;
            return;
        }
        // While a name is typed, keys write it and do nothing else.
        if self.organising.renaming.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => self.organising.renaming = None,
                Key::Named(NamedKey::Enter) if !event.repeat => self.controls.press_focused(),
                _ if primary && !self.keys.alt_key() => {}
                _ => {
                    if let Some(typed) = keys::typed(event) {
                        self.controls.write(typed);
                    }
                }
            }
            return;
        }
        // A panel takes the keyboard: its fields are written in, and its buttons are reached.
        if self.panels.is_open() && (!primary || self.keys.alt_key()) {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => self.dismiss_panel(),
                Key::Named(NamedKey::Tab) => self.controls.move_focus(self.keys.shift_key()),
                Key::Named(NamedKey::Enter) if !event.repeat => self.controls.press_focused(),
                Key::Named(NamedKey::Space) if self.panels.is_trimming() => {
                    self.run(events, Command::PlayOrPause);
                }
                _ => {
                    if let Some(typed) = keys::typed(event) {
                        self.controls.write(typed);
                    }
                }
            }
            return;
        }
        // Alt and Ctrl together write some characters.
        if self.are_settings_open() && (!primary || self.keys.alt_key()) {
            if event.logical_key == Key::Named(NamedKey::Escape) {
                return self.toggle_settings();
            }
            if let Some(typed) = keys::typed(event) {
                return self.controls.write(typed);
            }
        }
        let by_place = keys::by_place(event.physical_key).filter(|_| !primary);
        let key = by_place.or_else(|| keys::translate(&event.logical_key));
        // Nothing that one can write may control what plays behind the page.
        let is_function = matches!(key, None | Some(commands::Key::Function(_)));
        if self.are_settings_open() && !primary && !is_function {
            return;
        }
        let zoomed = self.is_zoomed();
        let shortcut = key.map(|key| Shortcut {
            primary,
            zoomed,
            shift: self.keys.shift_key(),
            key,
        });
        let command = shortcut.and_then(|keys| self.keyboard.keymap.command(keys));
        if let PhysicalKey::Code(code) = event.physical_key {
            // A key that is held does not repeat.
            if event.repeat && self.held.is_some_and(|held| held.key == code) {
                return;
            }
            // Holding the key for jumping forward plays faster.
            if let Some(Command::Skip(steps)) = command
                && steps > 0.0
                && self.can_hold()
            {
                if !event.repeat {
                    self.held = Some(Held::new(code, steps, Instant::now()));
                }
                return;
            }
        }
        match (command, &event.logical_key) {
            (Some(command), _) if command.repeats() || !event.repeat => self.run(events, command),
            (None, Key::Named(NamedKey::Tab)) => self.controls.move_focus(self.keys.shift_key()),
            (None, Key::Named(NamedKey::Enter)) if !event.repeat => self.controls.press_focused(),
            _ => {}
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
            .with_min_inner_size(LogicalSize::new(360.0, 240.0))
            .with_theme(self.theme())
            .with_visible(false);
        let attributes = match self.options.place {
            _ if self.options.preview => {
                attributes.with_inner_size(LogicalSize::new(PREVIEW_SIZE.0, PREVIEW_SIZE.1))
            }
            Place::Desktop => placing::restore(&self.settings, events, attributes),
            Place::Background => attributes,
        };
        let attributes = Os::window(events, attributes, self.options.place);
        match events.create_window(attributes) {
            Ok(window) => {
                let bar = self.title_bar_places(false);
                Os::add_title_bar(&window, bar);
                self.title_bar = Some(bar);
                self.add_media_controls(&window);
                self.maximised = window.is_maximized();
                self.window = Some(Arc::new(window));
            }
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
                let is_first = matches!(self.shown.page, None | Some(Page::Start));
                self.wants_full_screen = is_first
                    && !self.options.preview
                    && file.page() == Page::Video
                    && self.settings.is_on(Id::FullScreen);
                let current = self.current.as_ref();
                self.shown = Shown {
                    page: Some(file.page()),
                    name: current.map_or(String::new(), |c| c.name.clone()),
                    problem: String::new(),
                    duration: file.duration(),
                    can_play: file.can_play(),
                    has_sound: file.has_sound(),
                    video_size: file.video_size(),
                };
                if !file.has_sound() {
                    self.stage.drop_spare();
                }
                self.file = Some(file);
                self.find_art();
                self.passed_over = 0;
                self.set_title(None);
                self.record_shown();
                let resumed = self.current.as_ref().and_then(|current| current.resumed);
                if let Some(time) = resumed.filter(|_| self.gpu_losses == 0) {
                    let time = clock::written(time);
                    self.note(trf("Resumed at {} \u{2014} Home starts over", &[&time]));
                }
                // After a lost GPU, the picture looks as before.
                let lens = self.current.as_ref().map(|current| current.lens);
                if let Some(lens) = lens.filter(|lens| *lens != Lens::default()) {
                    self.stage.look(lens);
                }
                self.fill_screen_if_wanted();
            }
            Event::Opened(_, Err(problem)) => {
                self.stage.drop_spare();
                self.show_file_problem(&problem);
            }
            Event::Playlist(number, result) => {
                if self.turns.is_current(number) {
                    self.open_playlist(result);
                }
            }
            Event::Listed(number, folder) => {
                if self.turns.is_current(number) {
                    self.queue.show_folder(folder);
                    self.record_count();
                }
            }
            Event::Found(number, choices) => {
                if self.turns.is_current(number) {
                    self.subtitles.offer(choices);
                }
            }
            Event::Added(number, path, choices) => {
                if !self.turns.is_current(number) {
                    return;
                }
                if !self.subtitles.add(choices) {
                    return self.show_subtitle_problem("there are no subtitles in this file");
                }
                if let Some(current) = &mut self.current
                    && !current.subtitles.contains(&path)
                {
                    current.subtitles.push(path);
                }
                self.note_subtitles();
            }
            Event::Lyrics(number, found) => {
                if self.turns.is_current(number) {
                    self.lyrics.offer(found);
                }
            }
            Event::Subtitles(Ok(())) => {
                self.subtitles.notice_captions();
                self.controls.refresh();
            }
            Event::Subtitles(Err(problem)) => {
                self.subtitles.give_up();
                self.show_subtitle_problem(&problem);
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
                self.fill_screen_if_wanted();
                if self.shown.page == Some(Page::Start) {
                    self.check_recent();
                }
                if !self.controls.is_open() {
                    self.open_interface();
                }
            }
            Event::Interface(controls::Report::Drawn(time)) => {
                self.interface_drawn.get_or_insert(time);
            }
            Event::Interface(controls::Report::Cursor(cursor)) => {
                if let Some(window) = &self.window {
                    window.set_cursor(match cursor {
                        Cursor::Arrow => CursorIcon::Default,
                        Cursor::Hand => CursorIcon::Pointer,
                        Cursor::Text => CursorIcon::Text,
                        Cursor::Grab => CursorIcon::Grab,
                        Cursor::Grabbing => CursorIcon::Grabbing,
                    });
                }
            }
            Event::Interface(controls::Report::ShowCursor(visible)) => {
                if let Some(window) = &self.window {
                    window.set_cursor_visible(visible);
                }
            }
            Event::Interface(controls::Report::Act(action)) => match action {
                Action::Run(command) => self.run(events, command),
                Action::Seek(step, part) => self.drag(step, part),
                Action::Point(part) => self.point_at(part),
                Action::Edit(edit) => self.panel_edit(edit),
                Action::Zoom(part) => self.look(|lens, room| lens.zoom_to_part(room, part)),
                Action::Wheel(steps) => self.turn_wheel(steps),
                Action::Scroll(steps) => self.filmstrip.scroll(steps),
                Action::Move(x, y) => {
                    let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
                    self.look(|lens, room| lens.move_by(room, [x * scale, y * scale]));
                }
            },
            Event::Media(button) => self.press_media(events, button),
            Event::Chosen(path) => {
                self.choosing = false;
                if let Some(path) = path {
                    match std::mem::take(&mut self.adding) {
                        true => self.add_to_list(path),
                        false => self.run(events, Command::Open(path)),
                    }
                }
            }
            Event::History(problem) => self.note(sentence(&problem)),
            Event::Missing(path) => self.missing.push(path),
            Event::Cover(moment, picture) => self.covers.take(moment, picture),
            Event::Visible(number) => {
                if self.turns.is_current(number) {
                    self.filmstrip.show_stored();
                }
            }
            Event::Preloaded(number) => {
                if self.turns.is_current(number) {
                    self.filmstrip.resume();
                }
            }
            Event::Thumbnail(made) => self.filmstrip.take(made),
            Event::Preview(file, picture) => self.previews.take(file, picture),
            Event::Art(song, art) => self.arts.take(song, art),
            Event::Panel(session, message) => self.panel_message(session, message),
            Event::Converting(message) => self.converting_message(message),
            Event::Picked(files) => {
                self.choosing = false;
                if let Some(files) = files {
                    self.add_batch_files(files);
                }
            }
            Event::OutputFolder(folder) => {
                self.choosing = false;
                if let Some(folder) = folder {
                    self.set_output_folder(folder);
                }
            }
            Event::Details(number, rows) => self.take_details(number, rows),
            Event::Compare(number, image) => self.take_compared(number, image),
            Event::Folder(path, folder) => {
                self.choosing = false;
                if let Some(folder) = folder {
                    self.move_into(path, folder);
                }
            }
            Event::Changed(finished) => self.changed(finished),
            Event::Update(progress) => self.update_progress(events, progress),
            Event::Gone(path) => {
                if self.remembers() {
                    let path = std::path::absolute(&path).unwrap_or(path);
                    self.history.note(Change::Forget(path));
                }
            }
            Event::Rendering(Report::End) if self.options.exit_at_end => events.exit(),
            Event::Rendering(Report::End) => {
                self.end_entry();
            }
            Event::Rendering(Report::GpuLost(problem)) => self.recover(problem),
            Event::Rendering(Report::Failed(problem)) => {
                crashes::record("drawing failed", &problem);
                self.show_problem(&problem);
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.run(events, Command::Quit),
            WindowEvent::HoveredFile(_) => self.dropping = true,
            WindowEvent::HoveredFileCancelled => self.dropping = false,
            WindowEvent::DroppedFile(path) => {
                self.dropping = false;
                match self.panels.is_batch() {
                    true => self.drop_into_batch(path),
                    false => self.run(events, Command::Open(path)),
                }
            }
            WindowEvent::Resized(size) => {
                self.stage.resize(size.into());
                if let Some(window) = &self.window {
                    self.controls.resize(window);
                    // Windows does this too, for example with a double click on the title bar.
                    if self.options.place == Place::Desktop && !self.full_screen {
                        self.maximised = window.is_maximized();
                    }
                    if self.options.place == Place::Desktop {
                        self.stage.set_hidden(window.is_minimized() == Some(true));
                    }
                }
                self.note_window();
            }
            WindowEvent::Moved(_) => self.note_window(),
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(window) = &self.window {
                    self.controls.resize(window);
                }
            }
            WindowEvent::ThemeChanged(_) => self.refresh_look(),
            WindowEvent::RedrawRequested => self.stage.redraw(),
            WindowEvent::ModifiersChanged(keys) => self.keys = keys.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => match event.state {
                ElementState::Pressed => self.press_key(events, &event),
                ElementState::Released => self.release_key(events, &event, is_synthetic),
            },
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = Some(position);
                self.controls.move_pointer(position);
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                self.controls.leave();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.controls.press(state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(to) => to.y / WHEEL_PIXELS,
                };
                // It may move a list or the strip of pictures. Only the interface knows.
                let has_strip = self.shown.page == Some(Page::Picture)
                    && self.filmstrip.is_shown()
                    && self.controls.is_open();
                // Over a list, the wheel moves the list and leaves the volume alone.
                match self.shown.page == Some(Page::Sound)
                    || has_strip
                    || self.are_settings_open()
                    || self.panels.is_open()
                    || self.palette.is_some()
                    || self.menu.is_some()
                    || self.organising.renaming.is_some()
                {
                    true => self.controls.turn_wheel(steps),
                    false => self.turn_wheel(steps),
                }
            }
            WindowEvent::Focused(true) if self.options.place == Place::Background => {
                self.problem = Some("the background window took focus".into());
                events.exit();
            }
            // The colours may have changed in the settings meanwhile.
            WindowEvent::Focused(active) => {
                self.active = active;
                if active {
                    self.refresh_look();
                } else {
                    self.abandon_key();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.note_follower();
        let now = Instant::now();
        while let Some((_, command)) = self.later.pop_front_if(|(time, _)| *time <= now) {
            self.run(events, command);
        }
        if self.memory.due().is_some_and(|due| due <= now)
            && let Some(problem) = self.memory.save(&self.settings, &self.keyboard.keymap)
        {
            self.note(sentence(&problem));
        }
        self.confirm_clear.take_if(|until| *until <= now);
        let looks_at_start = self.follow_start(now);
        self.follow_updates();
        let keeps_at = self.follow_position(now);
        if self.history.due().is_some_and(|due| due <= now) {
            self.history.save();
        }
        // A timed end waits for a change of files, and for the undo that may follow it.
        let close_at = self.close_at.filter(|_| !self.organising.is_busy());
        let next = [
            self.follow_key(now),
            close_at,
            self.memory.due(),
            self.history.due(),
            self.confirm_clear,
            looks_at_start,
            keeps_at,
            self.later.front().map(|(time, _)| *time),
            self.follow_drag(now),
            self.follow_part(now),
            self.follow_songs(now),
            self.follow_slideshow(now),
            self.follow_details(now),
            self.follow_media(now),
        ];
        self.follow_strip();
        self.stage.reserve(self.side());
        self.follow_mini();
        self.find_covers();
        let state = self.interface_state();
        self.follow_title_bar(&state);
        self.controls.show(state);
        match next.into_iter().flatten().min() {
            Some(_) if close_at.is_some_and(|time| time <= now) => events.exit(),
            Some(time) => events.set_control_flow(ControlFlow::WaitUntil(time)),
            None => events.set_control_flow(ControlFlow::Wait),
        }
    }
}

/// A card of the start page in one line, for the measurements.
fn describe(card: Option<Card>) -> String {
    let Some(card) = card else {
        return "-".into();
    };
    let part = |part: f64| format!(" | {:.0}%", part * 100.0);
    let progress = card.progress.map_or(String::new(), part);
    let missing = if card.is_missing { " | missing" } else { "" };
    format!("{} | {}{progress}{missing}", card.title, card.detail)
}

/// Makes a sentence of a message that others may put behind a colon.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    let end = if text.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    first.chain(letters).chain(end.chars()).collect()
}

fn start(started: Instant, mut options: Options) -> Result<(), String> {
    let hurried = Os::hurry_start();
    let mut builder = EventLoop::with_user_event();
    Os::prepare(&mut builder, options.place);
    if options.place == Place::Desktop {
        copies::clean_up();
    }
    Os::mark_running();
    let events = builder.build().map_err(|e| e.to_string())?;
    let command = options.command.take();
    let stage = Arc::<Stage>::default();
    let proxy = events.create_proxy();
    let subtitles = Subtitles::new(stage.clone(), move |result| {
        let _ = proxy.send_event(Event::Subtitles(result));
    });
    let usual_file = || Some(medium_platform::settings_folder()?.join("settings.toml"));
    let file = match options.place {
        Place::Desktop => options.settings_file.take().or_else(usual_file),
        Place::Background => options.settings_file.take(),
    };
    if let Some(folder) = file.as_deref().and_then(Path::parent) {
        crashes::record_in(folder.join("crash.log"), options.private);
    }
    let (memory, mut settings, keymap, problem) = Memory::open(file);
    for (id, value) in options.settings.drain(..) {
        settings.set(id, value);
    }
    let usual_file = || Some(medium_platform::history_folder()?.join("history.txt"));
    // A quick look is not something that was watched.
    let file = match options.place {
        Place::Desktop if !options.preview => options.history_file.take().or_else(usual_file),
        _ => options.history_file.take(),
    };
    let (bookmarks, bookmarks_problem) =
        bookmarking::Bookmarking::open(file.as_deref(), events.create_proxy());
    let proxy = events.create_proxy();
    let report = move |problem| {
        let _ = proxy.send_event(Event::History(problem));
    };
    let (history, history_problem) = history::Store::open(file, report);
    let presets = memory.presets();
    let remembers = settings.is_on(Id::Remember);
    let remembered = |id| remembers && settings.is_on(id);
    let mut app = App {
        started,
        hurried,
        ready: None,
        interface_drawn: None,
        private: options.private,
        options,
        events: events.create_proxy(),
        keys: ModifiersState::empty(),
        held: None,
        close_at: None,
        later: VecDeque::new(),
        problem: None,
        current: None,
        queue: Queue::new(remembered(Id::Shuffle), remembered(Id::RepeatAll)),
        forward: true,
        passed_over: 0,
        preloads: Arc::default(),
        filmstrip: Filmstrip::default(),
        previews: Default::default(),
        arts: Default::default(),
        menu: None,
        mini: false,
        before_mini: None,
        panels: Default::default(),
        converter: Default::default(),
        presets,
        details: Default::default(),
        slideshow: Default::default(),
        compare: None,
        compares: 0,
        shown: Shown::default(),
        gpu_losses: 0,
        dragging: None,
        part: repeating::Part::default(),
        pointer: None,
        dropping: false,
        choosing: false,
        adding: false,
        level: if remembers {
            settings.part(Id::Volume)
        } else {
            1.0
        },
        muted: false,
        volume: Arc::new(Volume::new(0.0)),
        full_screen: false,
        maximised: false,
        active: true,
        wants_full_screen: false,
        organising: Organising::default(),
        settings,
        memory,
        updates: Default::default(),
        history,
        bookmarks,
        confirm_clear: None,
        missing: Vec::new(),
        covers: covers::Covers::default(),
        list: None,
        kept_at: None,
        settings_page: None,
        sound_track: None,
        subtitles,
        lyrics: lyrics::Shown::default(),
        note: None,
        palette: None,
        keyboard: medium_ui::Keyboard {
            keymap,
            ..Default::default()
        },
        turns: Arc::default(),
        stage,
        rendering: None,
        file: None,
        controls: Controls::default(),
        media: None,
        gpu: Arc::default(),
        window: None,
        title_bar: None,
    };
    app.set_volume(app.level, app.options.muted);
    app.volume.set_night(app.settings.is_on(Id::NightMode));
    let exclusive = app.settings.is_on(Id::ExclusiveSound);
    app.volume.set_exclusive(exclusive);
    app.prefer_subtitles();
    let problems = [problem, history_problem, bookmarks_problem];
    for problem in problems.into_iter().flatten() {
        warn(&problem);
        app.note(sentence(&problem));
    }
    app.choose_language();
    // Opening the GPU takes longest, so it starts before the window.
    app.open_gpu(Weak::new());
    if let Some(Command::Open(path)) = command {
        app.open_new(Entry::file(path), true);
    } else {
        app.shown.page = Some(Page::Start);
    }
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    // In tests, says where a shutdown got stuck.
    let watch = Watch::start(app.options.place == Place::Background);
    app.organising.finish();
    watch.reached("the changes of files are done");
    app.keep_position();
    app.history.close();
    watch.reached("the history is written");
    app.bookmarks.close();
    app.memory.save(&app.settings, &app.keyboard.keymap);
    watch.reached("everything is saved");
    if app.options.stats {
        app.print_stats();
    }
    let done = app.problem.take().map_or(Ok(()), Err);
    // Not after a failure, which should be seen.
    let update = app.pending_update().filter(|_| done.is_ok());
    watch.reached("stopping conversions and saving");
    app.converter = Default::default();
    app.panels = Default::default();
    // Before the drawing, which waits for the GPU: nothing new should reach it meanwhile.
    watch.reached("closing the interface");
    app.controls.close();
    watch.reached("closing the drawing");
    app.rendering = None;
    watch.reached("closing the player");
    app.file = None;
    watch.reached("closing the rest");
    drop(app);
    if let Some(update) = update {
        updating::install(update);
    }
    done
}

/// Ends a test run whose shutdown takes far too long, and says how far it came.
struct Watch(Option<Arc<Mutex<&'static str>>>);

impl Watch {
    fn start(wanted: bool) -> Self {
        let step = wanted.then(|| Arc::new(Mutex::new("the window closed")));
        if let Some(step) = step.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(60));
                let step = step.lock().unwrap_or_else(PoisonError::into_inner);
                warn(format_args!(
                    "still shutting down after a minute; last: {}",
                    *step
                ));
                std::process::exit(70);
            });
        }
        Self(step)
    }

    fn reached(&self, what: &'static str) {
        if let Some(step) = &self.0 {
            *step.lock().unwrap_or_else(PoisonError::into_inner) = what;
        }
    }
}

fn main() -> ExitCode {
    let started = Instant::now();
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let done = match tools::is_asked_for(&arguments) {
        true => {
            Os::use_console();
            // A setup would end a conversion that is running.
            Os::mark_running();
            tools::run(&arguments)
        }
        false => Options::parse(arguments).and_then(|options| start(started, options)),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            warn(format_args!("{PRODUCT_NAME}: {problem}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_become_sentences() {
        assert_eq!(sentence("it is a folder"), "It is a folder.");
        assert_eq!(sentence("Try again."), "Try again.");
        assert_eq!(sentence(""), ".");
    }
}
