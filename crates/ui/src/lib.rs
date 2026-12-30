// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The interface: what lies over the picture, and what the user does with it. The only crate that
//! uses Slint.
//!
//! The app describes what to show in a `View`. The interface draws it into a texture, which the
//! render thread lays over the picture. What the user asked for waits in `take_actions`.

mod art;
mod details;
mod editor;
mod filmstrip;
mod lyrics;
mod menu;
mod palette;
mod settings;
mod songs;
mod subtitles;
mod window;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use medium_core::clock;
use medium_core::commands::{self, Command, Keymap, Shortcut};
use medium_core::formats::{self, Kind};
use medium_core::history::Card;
use medium_core::i18n;
use medium_core::queue::{Entries, Queue, Repeat};
use medium_core::settings::{Id, Settings};
use medium_core::updates::Status;
use medium_core::{Look, PRODUCT_NAME};
use medium_images::details::Row;
use medium_render::{Gpu, Layer};
use medium_subtitles::{Content, Lyrics};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, SharedString, VecModel};

#[allow(clippy::all, unsafe_code)]
mod generated {
    slint::include_modules!();
}

pub use art::{Art, WAVE_PARTS};
pub use editor::{Edit, Editor, Panel, QueueRow, QueueView};
pub use filmstrip::{STRIP_HEIGHT, Tile, strip_reach};
pub use generated::Page;
use generated::{App, Drag, Main};
pub use menu::Menu;
pub use palette::Palette;

/// The keys of the commands, and what the settings page does with them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keyboard {
    pub keymap: Keymap,
    /// The command that new keys are pressed for.
    pub waiting: Option<&'static str>,
    /// Keys that were pressed, but that another command has.
    pub clash: Option<Shortcut>,
}

use songs::Songs;

use window::Canvas;

/// Used where the system has no accent colour. For dark and for light backgrounds.
const ACCENTS: [[u8; 3]; 2] = [[0x60, 0xCD, 0xFF], [0x00, 0x5F, 0xB8]];

/// In high contrast, the same everywhere.
const CONTRAST_ACCENT: [u8; 3] = [0xFF, 0xFF, 0x00];

/// Time between two images of an animation.
const ANIMATION_STEP: Duration = Duration::from_millis(16);

/// How far one step of the mouse wheel moves a list. The interface counts its steps with it too.
const WHEEL_STEP: f32 = 100.0;

/// The height of the area at the bottom where the controls are.
pub const CONTROLS_HEIGHT: f64 = 136.0;

/// The title bar, where we draw one.
pub const TITLE_BAR_HEIGHT: f64 = 40.0;
pub const WINDOW_BUTTON_WIDTH: f64 = 46.0;
/// The search field in the middle of the title bar, and the least width of a window that has it.
/// As in title-bar.slint.
pub const SEARCH_WIDTH: f64 = 320.0;
pub const SEARCH_LEAST_WIDTH: f64 = 720.0;

/// The controls of the mini window are smaller.
pub const MINI_CONTROLS_HEIGHT: f64 = 80.0;
/// The back button at the left of the title bar, 4 from the left. As in title-bar.slint.
pub const BACK_WIDTH: f64 = 40.0;

/// Whether there is a button that goes back to the start page. The mini window has no room for
/// it, and a panel has its own way out.
pub fn has_home(page: Page, is_mini: bool, is_editing: bool) -> bool {
    let is_file = matches!(
        page,
        Page::Video | Page::Sound | Page::Picture | Page::Problem
    );
    is_file && !is_mini && !is_editing
}

/// How much of a window of this height subtitles leave free for the controls at the bottom. In a
/// very low window, all of them would leave no room for subtitles.
pub fn covered(height: f64, are_controls_visible: bool, is_mini: bool) -> f64 {
    let controls = match is_mini {
        true => MINI_CONTROLS_HEIGHT,
        false => CONTROLS_HEIGHT,
    };
    match are_controls_visible {
        true => controls.min(height * 0.45),
        false => 0.0,
    }
}

/// What the page about the program says about newer versions, and the name and command of its
/// button. Without a command there is none.
fn update_words(status: &Status, automatic: bool) -> (String, &str, &str) {
    let check = (i18n::tr("Check for updates"), "Check for updates");
    let (text, (label, command)) = match status {
        Status::Unknown => (i18n::tr("Not checked yet").into(), check),
        Status::Unsupported => (i18n::tr("Updates work only on Windows").into(), ("", "")),
        Status::Store => (
            i18n::tr("The Microsoft Store keeps it up to date").into(),
            ("", ""),
        ),
        Status::Checking => (i18n::tr("Checking for updates…").into(), ("", "")),
        Status::UpToDate => (i18n::trf("{} is up to date", &[&PRODUCT_NAME]), check),
        Status::Available(version) => (
            i18n::trf("Version {} is available", &[version]),
            (i18n::tr("Open download page"), "Open download page"),
        ),
        Status::Downloading(version) => {
            (i18n::trf("Downloading version {}…", &[version]), ("", ""))
        }
        Status::Ready {
            version,
            failed: true,
        } => (
            i18n::trf("Version {} did not install", &[version]),
            (i18n::tr("Try again"), "Install update"),
        ),
        Status::Ready { version, .. } => {
            let text = match automatic {
                true => "Version {} installs when you close the program",
                false => "Version {} is ready to install",
            };
            (
                i18n::trf(text, &[version]),
                (i18n::tr("Restart to update"), "Install update"),
            )
        }
        Status::Failed(problem) => (i18n::trf("Couldn't update: {}", &[problem]), check),
    };
    (text, label, command)
}

/// Everything the interface shows.
#[derive(Clone, Debug, PartialEq)]
pub struct View<'a> {
    pub page: Page,
    /// Whether the controls over a video or picture are visible.
    pub awake: bool,
    pub name: &'a str,
    pub problem_title: &'a str,
    pub problem_detail: &'a str,
    pub can_play: bool,
    pub has_sound: bool,
    pub playing: bool,
    /// In seconds.
    pub position: f64,
    /// Without one, there is no seek bar.
    pub duration: Option<f64>,
    /// Where each chapter starts, in seconds. The seek bar marks them.
    pub chapters: &'a [f64],
    /// The places that the user marked, in seconds. The seek bar shows them too.
    pub bookmarks: &'a [f64],
    /// The open panel, if one trims, edits or converts.
    pub editor: Option<&'a Editor>,
    /// The picture at the place under the pointer on the seek bar.
    pub preview: Option<&'a Preview>,
    /// How many times as fast as usual it plays.
    pub speed: f64,
    /// From 0 to 1.
    pub volume: f64,
    pub muted: bool,
    pub full_screen: bool,
    /// Whether to draw a title bar. In full screen there is none.
    pub title_bar: bool,
    pub maximised: bool,
    /// Whether the window has the keyboard.
    pub active: bool,
    /// The folder or playlist of the open file.
    pub queue: Option<&'a Queue>,
    /// Someone holds a file over the window.
    pub dropping: bool,
    /// The name that the box for a new one starts with, while it is open.
    pub renaming: Option<&'a str>,
    /// The sound track in use. Empty if there are no others.
    pub sound_track: &'a str,
    /// Whether the video has subtitles.
    pub has_subtitles: bool,
    /// The name of the visible ones. Empty if they are off.
    pub subtitles_name: &'a str,
    /// What they say now.
    pub subtitles: &'a [Arc<Content>],
    /// The words of the song, if they are to be shown.
    pub lyrics: Option<&'a Arc<Lyrics>>,
    /// Where the song is in its file, in seconds. The lyrics follow it.
    pub lyrics_time: f64,
    /// How large they are. 1 is the usual size.
    pub subtitle_size: f64,
    /// The width of the video divided by its height.
    pub shape: f64,
    /// How a picture is looked at.
    pub zoom: Option<Zoom>,
    /// The files beside the open picture, as many places before the middle as after it. Empty
    /// without a strip.
    pub strip: &'a [Tile],
    /// The lines of the panel about a picture. Empty while it is closed.
    pub details: &'a [Row],
    /// The picture is faded to black, between two of a slideshow.
    pub faded: bool,
    /// For the page that changes them.
    pub settings: Option<&'a Settings>,
    /// What the page about the program says about newer versions.
    pub update: &'a Status,
    /// What a command just did. Empty if there is nothing to say.
    pub note: &'a str,
    /// What was opened before.
    pub recent: &'a Recent,
    /// The command palette, while it is open.
    pub palette: Option<&'a Palette>,
    pub keyboard: &'a Keyboard,
    /// For the page of a song.
    pub art: Option<&'a Art>,
    /// The open list of subtitles or sound tracks.
    pub menu: Option<&'a Menu>,
    /// The window is small and stays over the others.
    pub mini: bool,
    /// The title bar has a field that opens the command palette.
    pub search_field: bool,
}

/// A small picture of one place in a video: red, green, blue and opacity in rows from the top,
/// upright.
#[derive(Debug, PartialEq, Eq)]
pub struct Preview {
    /// Not zero, and another for each picture.
    pub number: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The picture on a card of the start page.
#[derive(Clone, Debug)]
pub struct Cover(pub Arc<medium_images::Image>);

impl PartialEq for Cover {
    /// Pictures are never changed, only replaced, so their pixels need no comparing.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn card_picture(cover: &Cover) -> slint::Image {
    let image = &cover.0;
    slint::Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::clone_from_slice(
        &image.pixels,
        image.width,
        image.height,
    ))
}

/// What was opened before, as the start page and the settings page show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recent {
    /// The pictures of the cards, in the order of `cards` and then `more`.
    pub covers: [Option<Cover>; 4],
    /// Video, music and pictures.
    pub cards: [Option<Card>; 3],
    /// The newest of what none of them shows: its kind, the file that opens it, and its card.
    pub more: Option<(Kind, String, Card)>,
    /// Nothing is remembered for a while.
    pub private: bool,
    /// The history is turned on.
    pub on: bool,
    /// There is something to clear.
    pub any: bool,
    /// The next "Clear history" does it.
    pub confirms_clear: bool,
}

/// How a picture is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    /// Width and height of the picture as it is turned, in its own pixels.
    pub size: (u32, u32),
    /// Window pixels for each pixel of the picture.
    pub scale: f64,
    /// All of it is visible.
    pub fits: bool,
    /// The place of the scale on the slider, from 0 to 1.
    pub part: f64,
}

/// What the user asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Run(Command),
    /// The seek bar was taken, moved or let go, at this part of the duration.
    Seek(Step, f64),
    /// The pointer is over this part of the seek bar, or with nothing has left it.
    Point(Option<f64>),
    /// Something was done in a panel.
    Edit(Edit),
    /// The zoom slider was moved to this place.
    Zoom(f64),
    /// The picture was moved right and down, in the same units as the pointer.
    Move(f64, f64),
    /// The mouse wheel was turned where the interface has no use for it, by this many steps.
    Wheel(f64),
    /// The mouse wheel was turned over the strip of pictures, by this many steps.
    Scroll(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Start,
    Move,
    End,
}

/// What the pointer does. Positions count from the top left, in units that don't depend on the
/// scale of the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Moved(f64, f64),
    Pressed(f64, f64),
    Released(f64, f64),
    /// The wheel was turned at a position, by this many steps. Positive is up.
    Wheel(f64, f64, f64),
    Left,
}

/// What the pointer looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Cursor {
    #[default]
    Arrow,
    /// Over what can be clicked.
    Hand,
    /// Over what can be written in.
    Text,
    /// Over what can be moved by dragging.
    Grab,
    Grabbing,
}

/// Keys for writing and moving, where the app has no use for them.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Text(String),
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Belongs to one thread, and each thread can have only one in its life. If the GPU is lost while
/// it draws, it panics, and then the thread must end: Slint leaves its memory in disorder.
pub struct Interface {
    canvas: Rc<Canvas>,
    main: Main,
    actions: Rc<RefCell<Vec<Action>>>,
    duration: Rc<Cell<f64>>,
    /// The marks on the seek bar, as parts of the duration.
    chapters: RefCell<Vec<f32>>,
    bookmarks: RefCell<Vec<f32>>,
    editor: editor::Shown,
    details: details::Shown,
    /// The number of the preview that the seek bar has, or zero.
    preview: Cell<u64>,
    /// The visible subtitles.
    subtitles: RefCell<Vec<Arc<Content>>>,
    lyrics: lyrics::Shown,
    /// The songs in the list, and which one plays.
    songs: RefCell<(Entries, usize)>,
    strip: RefCell<filmstrip::Strip>,
    /// What the pages show of the past.
    recent: RefCell<Option<Recent>>,
    settings: settings::Page,
    palette: palette::Shown,
    art: art::Shown,
    menu: menu::Shown,
    /// The language that the texts are in.
    language: Cell<&'static str>,
    primary_key: &'static str,
    /// The keys that hints show.
    keymap: Rc<RefCell<Keymap>>,
}

impl Interface {
    /// `primary_key` is the name of the key that most shortcuts need.
    pub fn new(
        gpu: &Gpu,
        size: (u32, u32),
        scale: f64,
        primary_key: &'static str,
    ) -> Result<Self, String> {
        let canvas = window::open(gpu)?;
        let main = Main::new().map_err(|e| e.to_string())?;
        let actions = Rc::<RefCell<Vec<Action>>>::default();
        let app = main.global::<App>();
        app.on_run({
            let actions = actions.clone();
            move |name| {
                let command = commands::from_text(&name);
                debug_assert!(command.is_some(), "there is no command {name}");
                actions.borrow_mut().extend(command.map(Action::Run));
            }
        });
        let duration = Rc::<Cell<f64>>::default();
        app.on_time_at({
            let duration = duration.clone();
            move |part| clock::written(duration.get() * f64::from(part)).into()
        });
        let keymap = Rc::<RefCell<Keymap>>::default();
        app.on_hint_at({
            let keymap = keymap.clone();
            move |name, _| keymap.borrow().hint(&name, primary_key).into()
        });
        app.on_word_at(|text, _| i18n::tr(&text).into());
        app.on_keys_at({
            let keymap = keymap.clone();
            move |name, _| keymap.borrow().shortcut(&name, primary_key).into()
        });
        main.on_set_volume({
            let actions = actions.clone();
            move |volume| {
                let command = Command::SetVolume(volume.into());
                actions.borrow_mut().push(Action::Run(command));
            }
        });
        main.on_seek({
            let actions = actions.clone();
            move |part, step| {
                let step = match step {
                    Drag::Start => Step::Start,
                    Drag::Move => Step::Move,
                    Drag::End => Step::End,
                };
                actions.borrow_mut().push(Action::Seek(step, part.into()));
            }
        });
        main.on_point_at({
            let actions = actions.clone();
            move |part| {
                let part = (part >= 0.0).then_some(part.into());
                actions.borrow_mut().push(Action::Point(part));
            }
        });
        main.on_zoom({
            let actions = actions.clone();
            move |part| actions.borrow_mut().push(Action::Zoom(part.into()))
        });
        main.on_move_picture({
            let actions = actions.clone();
            move |x, y| {
                let action = Action::Move(x.into(), y.into());
                actions.borrow_mut().push(action);
            }
        });
        main.on_wheel_turned({
            let actions = actions.clone();
            move |steps| actions.borrow_mut().push(Action::Wheel(steps.into()))
        });
        main.on_strip_scrolled({
            let actions = actions.clone();
            move |steps| actions.borrow_mut().push(Action::Scroll(steps.into()))
        });
        editor::connect(&main, &actions);
        let strip = RefCell::new(filmstrip::Strip::open(&main));
        let interface = Self {
            canvas,
            main,
            actions,
            duration,
            chapters: RefCell::default(),
            bookmarks: RefCell::default(),
            preview: Cell::default(),
            editor: editor::Shown::default(),
            details: details::Shown::default(),
            subtitles: RefCell::default(),
            lyrics: lyrics::Shown::default(),
            songs: RefCell::default(),
            strip,
            recent: RefCell::default(),
            settings: settings::Page::default(),
            palette: palette::Shown::default(),
            art: art::Shown::default(),
            menu: menu::Shown::default(),
            language: Cell::new("en"),
            primary_key,
            keymap,
        };
        interface.main.set_product(medium_core::PRODUCT_NAME.into());
        interface.main.set_version(env!("CARGO_PKG_VERSION").into());
        interface.resize(size, scale);
        interface.send(WindowEvent::WindowActiveChanged(true));
        interface.main.show().map_err(|e| e.to_string())?;
        Ok(interface)
    }

    fn send(&self, event: WindowEvent) {
        self.main.window().dispatch_event(event);
    }

    /// The pointer's look for what was under it when it last moved or pressed.
    pub fn cursor(&self) -> Cursor {
        self.canvas.cursor()
    }

    /// A minimised window has no size. The interface stays as it was.
    pub fn resize(&self, (width, height): (u32, u32), scale: f64) {
        if width == 0 || height == 0 {
            return;
        }
        let (size, scale_factor) = (PhysicalSize::new(width, height), scale as f32);
        self.canvas.set_size(size);
        self.send(WindowEvent::ScaleFactorChanged { scale_factor });
        let size = size.to_logical(scale_factor);
        self.send(WindowEvent::Resized { size });
    }

    pub fn show(&self, view: &View, look: &Look) {
        let main = &self.main;
        // Pictures are bright or dark whatever the system prefers, so what lies on them is dark.
        // While a file opens, there is the picture before it, or black.
        let over_picture = matches!(view.page, Page::Video | Page::Picture | Page::Opening);
        let dark = look.dark || over_picture;
        let [red, green, blue] = match look.contrast {
            true => CONTRAST_ACCENT,
            false => look.accents.unwrap_or(ACCENTS)[usize::from(!dark)],
        };
        let colors = main.global::<generated::Look>();
        colors.set_dark(dark);
        colors.set_contrast(look.contrast);
        colors.set_accent(slint::Color::from_rgb_u8(red, green, blue));
        colors.set_motion(look.motion);

        let language = i18n::code();
        if self.language.replace(language) != language {
            // English is what is written, so there is nothing to select then.
            let _ = slint::select_bundled_translation(language);
            let app = main.global::<App>();
            app.set_keys_revision(app.get_keys_revision().wrapping_add(1));
            // What was made with the texts is made again.
            *self.recent.borrow_mut() = None;
        }
        if *self.keymap.borrow() != view.keyboard.keymap {
            self.keymap.borrow_mut().clone_from(&view.keyboard.keymap);
            let app = main.global::<App>();
            app.set_keys_revision(app.get_keys_revision().wrapping_add(1));
        }
        match view.settings.filter(|_| view.page == Page::Settings) {
            Some(settings) => {
                self.settings
                    .show(main, settings, view.keyboard, self.primary_key);
                let automatic = settings.is_on(Id::AutoUpdate);
                let (text, label, command) = update_words(view.update, automatic);
                main.set_update_text(text.into());
                main.set_update_label(label.into());
                main.set_update_command(command.into());
            }
            None => self.settings.close(),
        }
        main.set_page(view.page);
        main.set_awake(view.awake);
        main.set_name(view.name.into());
        main.set_problem_title(view.problem_title.into());
        main.set_problem_detail(view.problem_detail.into());
        main.set_can_play(view.can_play);
        main.set_has_sound(view.has_sound);
        main.set_playing(view.playing);
        main.set_speed(match view.speed {
            speed if speed == 1.0 || !view.can_play => "".into(),
            speed => format!("{speed}x").into(),
        });
        main.set_volume(view.volume as f32);
        main.set_muted(view.muted);
        main.set_fills_screen(view.full_screen);
        let has_bar = view.title_bar && !view.full_screen;
        main.set_bar(if has_bar {
            TITLE_BAR_HEIGHT as f32
        } else {
            0.0
        });
        main.set_bar_button(WINDOW_BUTTON_WIDTH as f32);
        let title = match (view.page, view.name) {
            (Page::Start | Page::Settings, _) | (_, "") => PRODUCT_NAME,
            (_, name) => name,
        };
        main.set_bar_title(match view.recent.private {
            true => format!("{title} - {}", i18n::tr("Private")).into(),
            false => title.into(),
        });
        self.show_recent(view.recent);
        main.set_maximised(view.maximised);
        main.set_active(view.active);
        main.set_dropping(view.dropping);
        // Before the box opens, which reads it.
        if let Some(name) = view.renaming.filter(|_| !main.get_renaming()) {
            main.set_new_name(name.into());
        }
        main.set_renaming(view.renaming.is_some());
        self.show_queue(view);
        self.strip.borrow_mut().show(main, view.strip);
        let has_strip = view.page == Page::Picture && !view.strip.is_empty();
        main.global::<App>().set_low_hints(has_strip);
        main.set_sound_track(view.sound_track.into());
        main.set_has_subtitles(view.has_subtitles);
        main.set_subtitles(view.subtitles_name.into());
        main.set_subtitle_size(view.subtitle_size as f32);
        main.set_shape(view.shape as f32);
        let window = main.window();
        let size = window.size().to_logical(window.scale_factor());
        main.global::<App>().set_view_width(size.width);
        main.set_covered(covered(size.height.into(), view.awake, view.mini) as f32);
        if let Some(zoom) = view.zoom {
            let (width, height) = zoom.size;
            main.set_size(format!("{width} × {height}").into());
            let percent = format!("{:.0}%", zoom.scale * 100.0);
            main.set_scale(percent.into());
            main.set_fits(zoom.fits);
            main.set_zoom_part(zoom.part as f32);
        }
        main.set_note(view.note.into());
        self.show_subtitles(view.subtitles);
        self.lyrics.show(main, view.lyrics, view.lyrics_time);
        self.editor.show(main, view.editor);
        self.details.show(main, view.details);
        self.art.show(main, view.art);
        self.menu.show(main, view.menu);
        main.set_mini(view.mini);
        main.set_home(has_home(view.page, view.mini, view.editor.is_some()));
        main.set_search_field(view.search_field);
        let (keymap, primary_key) = (&view.keyboard.keymap, self.primary_key);
        self.palette.show(main, view.palette, keymap, primary_key);
        main.set_faded(view.faded);
        let number = view.preview.map_or(0, |preview| preview.number);
        if self.preview.replace(number) != number {
            let picture = view.preview.map(|preview| {
                slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
                    &preview.pixels,
                    preview.width,
                    preview.height,
                ))
            });
            main.set_preview(picture.unwrap_or_default());
        }
        let duration = view.duration.filter(|duration| *duration > 0.0);
        main.set_can_seek(duration.is_some());
        // Nobody sees the rest while it is hidden, so it need not be drawn again.
        if let Some(duration) = duration.filter(|_| view.awake) {
            self.duration.set(duration);
            main.set_progress((view.position / duration) as f32);
            main.set_position(clock::written(view.position).into());
            main.set_duration(clock::written(duration).into());
            let marks = view.chapters.iter().map(|start| (start / duration) as f32);
            // The first chapter starts where the line does.
            let marks: Vec<f32> = marks.filter(|mark| *mark > 0.0 && *mark < 1.0).collect();
            // A new list would be drawn again every time.
            if *self.chapters.borrow() != marks {
                main.set_chapters(Rc::new(slint::VecModel::from(marks.clone())).into());
                *self.chapters.borrow_mut() = marks;
            }
            let places = view.bookmarks.iter().map(|at| (at / duration) as f32);
            let places: Vec<f32> = places.filter(|at| (0.0..=1.0).contains(at)).collect();
            if *self.bookmarks.borrow() != places {
                main.set_bookmarks(Rc::new(slint::VecModel::from(places.clone())).into());
                *self.bookmarks.borrow_mut() = places;
            }
        }
    }

    fn show_recent(&self, recent: &Recent) {
        let mut shown = self.recent.borrow_mut();
        if shown.as_ref() == Some(recent) {
            return;
        }
        *shown = Some(recent.clone());
        let main = &self.main;
        // The names of "Open recent" and what the empty card says.
        let kinds = [
            ("video", "Video"),
            ("music", "Music"),
            ("pictures", "Pictures"),
        ];
        let card = |(name, kind): (&str, &str), card: &Option<Card>, cover: &Option<Cover>| {
            let card = card.clone().unwrap_or_default();
            generated::Recent {
                kind: i18n::tr(kind).into(),
                command: format!("Open recent={name}").into(),
                title: card.title.into(),
                detail: match card.is_missing {
                    true => i18n::tr("Not found").into(),
                    false => card.detail.into(),
                },
                progress: card.progress.unwrap_or(-1.0) as f32,
                is_missing: card.is_missing,
                is_stack: card.is_stack,
                icon: 0,
                picture: cover.as_ref().map(card_picture).unwrap_or_default(),
            }
        };
        let shown = kinds.into_iter().zip(&recent.cards).zip(&recent.covers);
        let shown = shown.map(|((names, one), cover)| card(names, one, cover));
        let mut cards: Vec<_> = shown.collect();
        for (number, shown) in cards.iter_mut().enumerate() {
            shown.icon = number as i32;
        }
        if let Some((kind, path, more)) = &recent.more {
            let number = match kind {
                Kind::Video => 0,
                Kind::Audio => 1,
                _ => 2,
            };
            let names = kinds[number];
            let mut shown = card(names, &Some(more.clone()), &recent.covers[3]);
            shown.icon = number as i32;
            shown.command = format!("Open={path}").into();
            cards.push(shown);
        }
        main.set_cards(ModelRc::new(VecModel::from(cards)));
        main.set_private_mode(recent.private);
        main.set_history_on(recent.on);
        main.set_has_history(recent.any);
        main.set_confirms_clear(recent.confirms_clear);
    }

    fn show_queue(&self, view: &View) {
        let (main, nothing) = (&self.main, Queue::default());
        let queue = view.queue.unwrap_or(&nothing);
        let (number, count) = queue.place().unwrap_or((1, 1));
        main.set_can_browse(count > 1);
        main.set_has_previous(queue.neighbour(false).is_some());
        main.set_has_next(queue.neighbour(true).is_some());
        main.set_place(i18n::trf("{} of {}", &[&number, &count]).into());
        main.set_can_shuffle(queue.goes_on() && count > 1);
        main.set_shuffled(queue.is_shuffled());
        main.set_repeat(match queue.repeat() {
            Repeat::Off => generated::Repeat::Off,
            Repeat::All => generated::Repeat::All,
            Repeat::One => generated::Repeat::One,
        });
        if view.page != Page::Sound {
            return;
        }
        // A list of one song says nothing that the page doesn't.
        let is_song = |path| !matches!(formats::kind_of(path), Some(Kind::Video | Kind::Picture));
        let songs = queue.entries().iter().filter(|entry| is_song(&entry.path));
        main.set_has_songs(songs.take(2).count() > 1);
        let mut shown = self.songs.borrow_mut();
        let is_new = shown.0 != *queue.entries();
        if is_new {
            main.set_queue_total(songs::total(queue.entries()).into());
            main.set_song_count(count as i32);
            main.set_songs(ModelRc::new(Songs(queue.entries().clone())));
        }
        main.set_queue_title(match queue.name() {
            "" => i18n::tr("Queue").into(),
            name => name.into(),
        });
        main.set_current_song(number as i32 - 1);
        if is_new || shown.1 != number {
            main.invoke_show_song(number as i32 - 1);
            *shown = (queue.entries().clone(), number);
        }
    }

    fn show_subtitles(&self, subtitles: &[Arc<Content>]) {
        let mut shown = self.subtitles.borrow_mut();
        let is_same = |(a, b): (&Arc<Content>, &Arc<Content>)| Arc::ptr_eq(a, b);
        if shown.len() == subtitles.len() && shown.iter().zip(subtitles).all(is_same) {
            return;
        }
        *shown = subtitles.to_vec();
        let words = VecModel::from(subtitles::words(subtitles));
        self.main.set_words(ModelRc::new(words));
        let drawings = VecModel::from(subtitles::drawings(subtitles));
        self.main.set_drawings(ModelRc::new(drawings));
    }

    pub fn point(&self, pointer: Pointer) {
        let at = |x: f64, y: f64| LogicalPosition::new(x as f32, y as f32);
        let button = PointerEventButton::Left;
        self.send(match pointer {
            Pointer::Moved(x, y) => WindowEvent::PointerMoved { position: at(x, y) },
            Pointer::Pressed(x, y) => WindowEvent::PointerPressed {
                position: at(x, y),
                button,
            },
            Pointer::Released(x, y) => WindowEvent::PointerReleased {
                position: at(x, y),
                button,
            },
            Pointer::Wheel(x, y, steps) => WindowEvent::PointerScrolled {
                position: at(x, y),
                delta_x: 0.0,
                delta_y: steps as f32 * WHEEL_STEP,
            },
            Pointer::Left => WindowEvent::PointerExited,
        });
    }

    fn press(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    /// Writes where the keyboard is, or moves there.
    pub fn write(&self, typed: Typed) {
        self.press(match typed {
            Typed::Text(text) => return self.press(text),
            Typed::Backspace => Key::Backspace,
            Typed::Delete => Key::Delete,
            Typed::Left => Key::LeftArrow,
            Typed::Right => Key::RightArrow,
            Typed::Up => Key::UpArrow,
            Typed::Down => Key::DownArrow,
            Typed::Home => Key::Home,
            Typed::End => Key::End,
            Typed::PageUp => Key::PageUp,
            Typed::PageDown => Key::PageDown,
        });
    }

    /// Moves the keyboard to the next or previous button.
    pub fn move_focus(&self, back: bool) {
        self.press(if back { Key::Backtab } else { Key::Tab });
    }

    /// Presses the button that has the keyboard.
    pub fn press_focused(&self) {
        self.press(Key::Return);
    }

    /// What the user asked for since the last call.
    pub fn take_actions(&self) -> Vec<Action> {
        self.actions.take()
    }

    /// Whether the GPU still works on the last drawing. Another one then would only wait behind it.
    pub fn is_busy(&self) -> bool {
        self.canvas.is_busy()
    }

    /// Draws the interface if anything changed.
    pub fn draw(&self) -> Result<Option<Layer>, String> {
        slint::platform::update_timers_and_animations();
        self.canvas.draw()
    }

    /// Gives back the textures that are drawn into. The next drawing makes new ones.
    pub fn rest(&self) {
        self.canvas.rest();
    }

    /// Whether everything has faded out, so there is nothing to lay over the picture.
    pub fn is_invisible(&self) -> bool {
        let main = &self.main;
        let hides = matches!(main.get_page(), Page::Video | Page::Picture) && !main.get_awake();
        let nothing = hides || main.get_page() == Page::Opening && main.get_bar() == 0.0;
        // An animation starts only when it is drawn for the first time.
        let is_settled = !self.canvas.has_changed() && !main.window().has_active_animations();
        let has_more = !self.subtitles.borrow().is_empty()
            || !main.get_note().is_empty()
            || self.details.is_open();
        let is_asking = main.get_dropping() || main.get_renaming() || main.get_faded();
        nothing && !has_more && !is_asking && is_settled
    }

    /// How long until the interface changes by itself.
    pub fn next_change(&self) -> Option<Duration> {
        match self.main.window().has_active_animations() {
            true => Some(ANIMATION_STEP),
            false => slint::platform::duration_until_next_timer_update(),
        }
    }
}
