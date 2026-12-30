// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The interface over the picture: when it is drawn, when the controls hide, and what the pointer
//! does to it.
//!
//! It has its own thread. So nothing waits while it is prepared, and if the GPU is lost in the
//! middle of a drawing, what Slint leaves behind ends with the thread.

use medium_core::i18n::trf;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use medium_core::queue::Queue;
use medium_core::settings::{Id, Settings};
use medium_core::updates::Status;
use medium_core::{Look, PRODUCT_NAME};
use medium_images::details::Row;
use medium_media::Size;
use medium_platform::{Os, Platform};
use medium_render::{Gpu, Lens, Room, Shape};
use medium_subtitles::Lyrics;
use medium_ui::{
    Action, Art, CONTROLS_HEIGHT, Cursor, Editor, Interface, Keyboard, MINI_CONTROLS_HEIGHT, Menu,
    Page, Palette, Pointer, Preview, Recent, STRIP_HEIGHT, TITLE_BAR_HEIGHT, Tile, Typed, View,
    Zoom, covered,
};
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::window::Window;

use crate::messages::warn;
use crate::stage::Stage;
use crate::subtitles::Track;

/// How long notes stay after their command.
pub const NOTE: Duration = Duration::from_millis(2500);

/// The least time between two drawings, about 60 a second.
const SHORTEST_STEP: Duration = Duration::from_millis(16);

/// How often the seek bar moves: once for each pixel, within these limits in seconds.
const PIXEL_STEPS: (f64, f64) = (0.033, 0.25);

/// If the position doesn't move yet, look again after this time for the next subtitle.
const SUBTITLE_STEP: Duration = Duration::from_millis(4);

/// After this long without a drawing, the interface gives back the memory it draws into.
const REST_AFTER: Duration = Duration::from_secs(2);

/// What the interface shows, except the position, which it asks the stage for.
#[derive(Clone, PartialEq)]
pub struct State {
    pub page: Page,
    pub name: String,
    /// Why there is no file, for the page that says so.
    pub problem: String,
    /// Where in the file the song starts, in seconds. A file can hold several.
    pub start: f64,
    pub duration: Option<f64>,
    /// Where each chapter starts, in seconds.
    pub chapters: Vec<f64>,
    /// The places that the user marked, in seconds from the start.
    pub bookmarks: Vec<f64>,
    /// The picture at the place under the pointer on the seek bar.
    pub preview: Option<Arc<Preview>>,
    /// The cover, the tags and the waveform of the song.
    pub art: Option<Arc<Art>>,
    /// The open list of subtitles or sound tracks.
    pub menu: Option<Menu>,
    pub mini: bool,
    /// The open panel.
    pub editor: Option<Arc<Editor>>,
    pub speed: f64,
    pub can_play: bool,
    pub has_sound: bool,
    pub playing: bool,
    /// Where someone holds the seek bar, in seconds from the start of the song.
    pub held: Option<f64>,
    /// From 0 to 1.
    pub level: f64,
    pub muted: bool,
    pub full_screen: bool,
    pub maximised: bool,
    /// Whether the window has the keyboard.
    pub active: bool,
    /// The folder or playlist of the open file.
    pub queue: Queue,
    /// The name that the box for a new one starts with, while it is open.
    pub renaming: Option<String>,
    /// Someone holds a file over the window.
    pub dropping: bool,
    /// The sound track in use, if there are others too.
    pub sound_track: String,
    /// Whether the video has subtitles.
    pub has_subtitles: bool,
    /// The name of the visible ones. Empty if they are off.
    pub subtitles_name: String,
    pub subtitles: Option<Arc<Track>>,
    /// The words of the song, while they are shown.
    pub lyrics: Option<Arc<Lyrics>>,
    /// Width and height of the video.
    pub video_size: Option<Size>,
    /// How a picture is looked at.
    pub zoom: Option<Zoom>,
    /// The files beside the open picture, if a strip shows them.
    pub strip: Arc<[Tile]>,
    /// The lines of the panel about a picture. Empty while it is closed.
    pub details: Arc<[Row]>,
    /// The picture is faded to black, between two of a slideshow.
    pub faded: bool,
    pub settings: Settings,
    /// What is known about newer versions.
    pub update: Status,
    /// What a command just did, and until when to show it.
    pub note: Option<(String, Instant)>,
    /// What was opened before.
    pub recent: Recent,
    /// The command palette, while it is open.
    pub palette: Option<Palette>,
    pub keyboard: Keyboard,
}

/// What the interface tells the app.
pub enum Report {
    /// It was drawn for the first time.
    Drawn(Instant),
    ShowCursor(bool),
    /// What the pointer should look like now.
    Cursor(Cursor),
    Act(Action),
}

enum Message {
    Show(Box<State>),
    Look(Look),
    Resize(PhysicalSize<u32>, f64),
    Move(PhysicalPosition<f64>),
    /// The left button was pressed or released.
    Press(bool),
    /// The wheel was turned by this many steps.
    Turn(f64),
    Leave,
    /// Moves the keyboard to the next button, or back.
    MoveFocus(bool),
    PressFocused,
    /// Goes to where the keyboard is.
    Write(Typed),
    /// Someone did something, so the controls appear.
    Wake,
    /// The position jumped, or more subtitles are known.
    Refresh,
    Quit,
}

/// The app's side. Without an interface, all of this does nothing, and everything still works by
/// keyboard.
#[derive(Default)]
pub struct Controls {
    thread: Option<(Sender<Message>, JoinHandle<()>)>,
    /// What was sent last.
    state: Option<State>,
}

impl Controls {
    /// Starts to prepare the interface. The stage then gets something to lay over the picture,
    /// or nothing if this fails.
    pub fn open(
        &mut self,
        gpu: Arc<Gpu>,
        window: &Window,
        stage: Arc<Stage>,
        state: State,
        report: impl Fn(Report) + Send + 'static,
    ) {
        self.close();
        let (send, messages) = channel();
        let (size, scale) = (window.inner_size(), window.scale_factor());
        let look = Os::look(window);
        self.state = Some(state.clone());
        let shared = stage.clone();
        let work = move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let interface = Interface::new(&gpu, size.into(), scale, Os::PRIMARY_KEY)?;
                Drawer::new(interface, look, state, &shared, &report)
                    .resized(size, scale)
                    .run(&messages)
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(problem)) => warn(format_args!("no interface: {problem}")),
                // Only a lost GPU does this. The render thread reports it.
                Err(_) => {}
            }
            shared.cover(None);
        };
        let thread = std::thread::Builder::new().name("interface".into());
        match thread.spawn(work) {
            Ok(thread) => self.thread = Some((send, thread)),
            Err(problem) => {
                warn(format_args!("no interface: {problem}"));
                stage.cover(None);
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.thread.is_some()
    }

    /// Lets go of the GPU.
    pub fn close(&mut self) {
        if let Some((send, thread)) = self.thread.take() {
            let _ = send.send(Message::Quit);
            let _ = thread.join();
        }
    }

    fn send(&self, message: Message) {
        if let Some((send, _)) = &self.thread {
            // Fails only if the GPU was just lost.
            let _ = send.send(message);
        }
    }

    pub fn show(&mut self, state: State) {
        if self.state.as_ref() != Some(&state) {
            self.state = Some(state.clone());
            self.send(Message::Show(Box::new(state)));
        }
    }

    pub fn resize(&self, window: &Window) {
        self.send(Message::Resize(window.inner_size(), window.scale_factor()));
    }

    /// Asks the system again how it wants programs to look.
    pub fn refresh_look(&self, window: &Window) {
        self.send(Message::Look(Os::look(window)));
    }

    pub fn wake(&self) {
        self.send(Message::Wake);
    }

    /// Draws again what doesn't come from the state: the position and the subtitles.
    pub fn refresh(&self) {
        self.send(Message::Refresh);
    }

    pub fn move_pointer(&self, to: PhysicalPosition<f64>) {
        self.send(Message::Move(to));
    }

    /// The left button was pressed or released.
    pub fn press(&self, pressed: bool) {
        self.send(Message::Press(pressed));
    }

    /// The wheel was turned by this many steps.
    pub fn turn_wheel(&self, steps: f64) {
        self.send(Message::Turn(steps));
    }

    /// The pointer left the window.
    pub fn leave(&self) {
        self.send(Message::Leave);
    }

    pub fn move_focus(&self, back: bool) {
        self.send(Message::MoveFocus(back));
    }

    pub fn press_focused(&self) {
        self.send(Message::PressFocused);
    }

    pub fn write(&self, typed: Typed) {
        self.send(Message::Write(typed));
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.close();
    }
}

/// The thread's side.
struct Drawer<'a, R> {
    interface: Interface,
    look: Look,
    state: State,
    stage: &'a Stage,
    report: &'a R,
    /// Size of the window without the scale of the display.
    size: LogicalSize<f64>,
    scale: f64,
    /// When someone last did something.
    used: Instant,
    pointer: Option<LogicalPosition<f64>>,
    /// The left button is held.
    pressed: bool,
    /// What the interface shows has changed since it last heard where the pointer is.
    moved_under: bool,
    cursor_visible: bool,
    cursor: Cursor,
    /// The stage has something from us to lay over the picture.
    covers: bool,
    drawn: Option<Instant>,
    /// Nothing was drawn for a while, so the textures are given back.
    resting: bool,
    /// The position where the subtitles change next, during playback.
    subtitles_due: Option<f64>,
}

impl<'a, R: Fn(Report)> Drawer<'a, R> {
    fn new(
        interface: Interface,
        look: Look,
        state: State,
        stage: &'a Stage,
        report: &'a R,
    ) -> Self {
        Self {
            interface,
            look,
            state,
            stage,
            report,
            size: LogicalSize::default(),
            scale: 1.0,
            used: Instant::now(),
            pointer: None,
            pressed: false,
            moved_under: false,
            cursor_visible: true,
            cursor: Cursor::Arrow,
            covers: false,
            drawn: None,
            resting: false,
            subtitles_due: None,
        }
    }

    fn resized(mut self, size: PhysicalSize<u32>, scale: f64) -> Self {
        self.resize(size, scale);
        self
    }

    fn run(mut self, messages: &Receiver<Message>) -> Result<(), String> {
        let mut next = self.update()?;
        loop {
            let message = match next {
                Some(time) => messages.recv_timeout(time.saturating_duration_since(Instant::now())),
                None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let first = match message {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            // A mouse can move a thousand times a second. One drawing is enough for all that came.
            for message in first.into_iter().chain(messages.try_iter()) {
                if matches!(message, Message::Quit) {
                    return Ok(());
                }
                // A key may bring something new, which the next one is meant for.
                let is_key = matches!(
                    message,
                    Message::Write(_) | Message::MoveFocus(_) | Message::PressFocused
                );
                self.receive(message);
                if is_key {
                    break;
                }
            }
            for action in self.interface.take_actions() {
                (self.report)(Report::Act(action));
            }
            next = self.update()?;
            let cursor = self.interface.cursor();
            if std::mem::replace(&mut self.cursor, cursor) != cursor {
                (self.report)(Report::Cursor(cursor));
            }
        }
    }

    fn receive(&mut self, message: Message) {
        match message {
            Message::Show(state) => {
                self.state = *state;
                self.moved_under = true;
            }
            Message::Look(look) => self.look = look,
            Message::Resize(size, scale) => self.resize(size, scale),
            Message::Move(to) => {
                let to = to.to_logical(self.scale);
                // Windows also reports a movement when something changes under a resting pointer.
                if self.pointer.replace(to) != Some(to) {
                    self.used = Instant::now();
                    self.interface.point(Pointer::Moved(to.x, to.y));
                }
            }
            Message::Press(pressed) => self.press(pressed),
            Message::Turn(steps) => {
                self.used = Instant::now();
                if let Some(at) = self.pointer {
                    self.interface.point(Pointer::Wheel(at.x, at.y, steps));
                }
            }
            // While a button is held, movements outside still arrive.
            Message::Leave if self.pressed => {}
            Message::Leave => self.leave(),
            Message::MoveFocus(back) => {
                self.used = Instant::now();
                self.interface.move_focus(back);
            }
            Message::PressFocused => {
                self.used = Instant::now();
                self.interface.press_focused();
            }
            Message::Write(typed) => self.interface.write(typed),
            Message::Wake => self.used = Instant::now(),
            // After a jump, nothing is late.
            Message::Refresh => self.subtitles_due = None,
            Message::Quit => {}
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>, scale: f64) {
        (self.size, self.scale) = (size.to_logical(scale), scale);
        self.interface.resize(size.into(), scale);
    }

    fn press(&mut self, pressed: bool) {
        self.used = Instant::now();
        self.pressed = pressed;
        let Some(at) = self.pointer else {
            return;
        };
        if pressed {
            return self.interface.point(Pointer::Pressed(at.x, at.y));
        }
        self.interface.point(Pointer::Released(at.x, at.y));
        let is_inside =
            (0.0..self.size.width).contains(&at.x) && (0.0..self.size.height).contains(&at.y);
        if !is_inside {
            self.leave();
        }
    }

    fn leave(&mut self) {
        self.pointer = None;
        self.interface.point(Pointer::Left);
    }

    /// Tells the thread that draws styled subtitles how large the picture is, and that the
    /// controls cover a part of it.
    fn style_subtitles(&self, covered: f64) {
        let state = &self.state;
        let (Some(track), Some(size)) = (&state.subtitles, state.video_size) else {
            return;
        };
        let window: PhysicalSize<u32> = self.size.to_physical(self.scale);
        if window.width == 0 || window.height == 0 {
            return;
        }
        let shape = Shape {
            width: size.shown.0,
            height: size.shown.1,
            can_grow: true,
        };
        let window = window.into();
        let [_, top, width, height] = Lens::default().area(&Room { shape, window });
        // Black below the picture already keeps some of the distance.
        let below = f64::from(window.1) - top - height;
        let view = medium_styled::View {
            size: (width as u32, height as u32),
            video: size.pixels,
            letters: state.settings.part(Id::SubtitleSize),
            raised: (covered * self.scale - below).max(0.0) / height,
        };
        if track.set_view(view) {
            self.stage.redo_overlays();
        }
    }

    /// When the controls hide, if they do.
    fn hides_at(&self) -> Option<Instant> {
        // The controls stay while the pointer is on them.
        let has_strip = self.state.page == Page::Picture && !self.state.strip.is_empty();
        let bar = self.size.height
            - if has_strip {
                STRIP_HEIGHT
            } else if self.state.mini {
                MINI_CONTROLS_HEIGHT
            } else {
                CONTROLS_HEIGHT
            };
        let has_title_bar = Os::DRAWS_TITLE_BAR && !self.state.full_screen;
        let title_bar = if has_title_bar { TITLE_BAR_HEIGHT } else { 0.0 };
        let is_over = |at: LogicalPosition<f64>| at.y >= bar || at.y < title_bar;
        let is_used = self.pressed || self.pointer.is_some_and(is_over);
        let hides = match self.state.page {
            Page::Video => self.state.playing,
            Page::Picture => true,
            _ => false,
        };
        let rest = Duration::from_secs_f64(self.state.settings.number(Id::HideAfter));
        let is_busy = is_used
            || self.state.dropping
            || self.state.renaming.is_some()
            || self.state.palette.is_some()
            || self.state.editor.is_some()
            || self.state.menu.is_some();
        (hides && !is_busy).then(|| self.used + rest)
    }

    /// Draws the interface if needed. Returns when to do that again.
    fn update(&mut self) -> Result<Option<Instant>, String> {
        let now = Instant::now();
        if let Some(next) = self.drawn.map(|drawn| drawn + SHORTEST_STEP)
            && now < next
        {
            return Ok(Some(next));
        }
        let hides_at = self.hides_at();
        let awake = hides_at.is_none_or(|time| time > now);
        if self.cursor_visible != awake {
            self.cursor_visible = awake;
            (self.report)(Report::ShowCursor(awake));
        }
        self.style_subtitles(covered(self.size.height, awake, self.state.mini));
        let state = &self.state;
        let position = self.stage.position();
        let track = state.subtitles.as_ref();
        let subtitles = track.map_or(Vec::new(), |track| track.at(position));
        let note = state.note.as_ref().filter(|(_, until)| *until > now);
        // Where playback is, on the strip of the panel that trims.
        let editor = state.editor.as_ref().map(|editor| {
            let mut editor = Editor::clone(editor);
            if let Some(length) = state.duration.filter(|length| *length > 0.0) {
                editor.now = ((position - state.start) / length).clamp(0.0, 1.0);
            }
            editor
        });
        let view = View {
            page: state.page,
            awake,
            name: &state.name,
            problem_title: &trf("{} can't open this file", &[&PRODUCT_NAME]),
            problem_detail: &state.problem,
            can_play: state.can_play,
            has_sound: state.has_sound,
            playing: state.playing,
            position: state.held.unwrap_or(position - state.start),
            duration: state.duration,
            chapters: &state.chapters,
            bookmarks: &state.bookmarks,
            preview: state.preview.as_deref(),
            art: state.art.as_deref(),
            menu: state.menu.as_ref(),
            mini: state.mini,
            search_field: state.settings.is_on(Id::SearchField),
            editor: editor.as_ref(),
            speed: state.speed,
            volume: state.level,
            muted: state.muted,
            full_screen: state.full_screen,
            title_bar: Os::DRAWS_TITLE_BAR,
            maximised: state.maximised,
            active: state.active,
            queue: Some(&state.queue),
            dropping: state.dropping,
            renaming: state.renaming.as_deref(),
            sound_track: &state.sound_track,
            has_subtitles: state.has_subtitles,
            subtitles_name: &state.subtitles_name,
            subtitles: &subtitles,
            lyrics: state.lyrics.as_ref(),
            lyrics_time: position,
            subtitle_size: state.settings.part(Id::SubtitleSize),
            shape: state
                .video_size
                .map_or(16.0 / 9.0, |size| size.shown.0 / size.shown.1),
            zoom: state.zoom,
            strip: &state.strip,
            details: &state.details,
            faded: state.faded,
            settings: Some(&state.settings),
            update: &state.update,
            note: note.map_or("", |(text, _)| text),
            recent: &state.recent,
            palette: state.palette.as_ref(),
            keyboard: &state.keyboard,
        };
        let look = state.settings.look(self.look);
        self.interface.show(&view, &look);
        // Something else may lie under a resting pointer now, and only a movement tells Slint.
        if std::mem::take(&mut self.moved_under)
            && !self.pressed
            && let Some(at) = self.pointer
        {
            self.interface.point(Pointer::Moved(at.x, at.y));
        }
        // A slow GPU gets a new drawing only when it has done the last one. Otherwise they pile up
        // without end, and closing the window waits for all of them.
        if self.interface.is_busy() {
            return Ok(Some(now + SHORTEST_STEP));
        }
        let layer = self.interface.draw()?;
        let drew = layer.is_some();
        if layer.is_some() && self.drawn.replace(now).is_none() {
            (self.report)(Report::Drawn(Instant::now()));
        }
        if let Some(due) = self.subtitles_due.filter(|due| *due <= position) {
            self.stage.subtitles_changed(self.stage.position() - due);
        }
        if self.interface.is_invisible() {
            if std::mem::take(&mut self.covers) || layer.is_some() {
                self.stage.cover(None);
            }
        } else if layer.is_some() {
            self.covers = true;
            self.stage.cover(layer);
        }
        self.resting &= !drew;
        let rests_at = self.drawn.filter(|_| !self.resting);
        let mut rests_at = rests_at.map(|drawn| drawn + REST_AFTER);
        if rests_at.is_some_and(|time| time <= now) {
            self.interface.rest();
            (self.resting, rests_at) = (true, None);
        }
        let step = state.duration.filter(|_| awake && state.playing);
        let step = step.map(|duration| {
            let (shortest, longest) = PIXEL_STEPS;
            (duration / self.size.width.max(1.0)).clamp(shortest, longest)
        });
        let due = track.and_then(|track| track.next_change(position));
        self.subtitles_due = due.filter(|_| state.playing);
        let next_subtitle = self.subtitles_due.and_then(|due| {
            let wait = Duration::try_from_secs_f64(due - position).ok()?;
            now.checked_add(wait.max(SUBTITLE_STEP))
        });
        // The next line of the song. At a higher speed it comes sooner.
        let lyrics = state.lyrics.as_ref().filter(|_| state.playing);
        let next_line = lyrics.and_then(|lyrics| {
            let due = lyrics.next_change(position)?;
            let wait = Duration::try_from_secs_f64((due - position) / state.speed).ok()?;
            now.checked_add(wait.max(SUBTITLE_STEP))
        });
        let changes = [
            next_line,
            self.interface.next_change().map(|time| now + time),
            step.map(|step| now + Duration::from_secs_f64(step)),
            hides_at.filter(|_| awake),
            next_subtitle,
            note.map(|(_, until)| *until),
            rests_at,
        ];
        Ok(changes.into_iter().flatten().min())
    }
}
