// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Where the decoders, the render thread and the window meet. Each holds the lock for only a
//! moment, so none of them waits for another's work.
//!
//! Playback starts once the first picture is visible and sound is ready. Then sound is the
//! clock, and pictures follow it. Without sound, an ordinary clock takes its place.

mod hiding;
mod stepping;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use medium_audio::{Output, Timeline};
use medium_core::clock::Clock;
use medium_images::Image;
use medium_media::Seek;
use medium_render::{Content, Layer, Lens, Overlay};

use crate::overlays::Overlays;

/// Decoded pictures waiting for their time. Each 4K picture is 12 to 25 MB.
const WAITING_FRAMES: usize = 3;

/// The longest the render thread sleeps before it looks for something new, such as a resize.
const LONGEST_SLEEP: Duration = Duration::from_millis(10);

/// If the next picture comes this soon, in seconds, a change of the interface waits for it. Drawing
/// both would delay the picture on a display that is just as fast as the video.
const SOON: f64 = 0.02;

/// Something to show, and when.
pub struct Frame {
    /// Seconds from the start of the file.
    pub time: f64,
    pub content: Content,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub shown: u32,
    /// Pictures whose successor was already due, so they were never drawn.
    pub dropped: u32,
    /// The longest time between two pictures.
    pub longest_gap: Duration,
    /// The most a picture came after its time, in seconds.
    pub latest: f64,
    /// How often the visible subtitles changed during playback.
    pub subtitle_changes: u32,
    /// The most a subtitle came or went after its time, in seconds.
    pub latest_subtitle: f64,
    /// How often a styled subtitle appeared or moved.
    pub overlays: u32,
    /// Pictures that were drawn before their styled subtitles were.
    pub late_overlays: u32,
    /// The longest time to draw styled subtitles for one picture.
    pub slowest_overlay: Duration,
    /// How often the sound device ran out of samples.
    pub sound_gaps: u32,
    /// How long the file had sound but no device to play it.
    pub without_sound: Duration,
    /// The longest time from the choice of another sound track until it was ready.
    pub slowest_sound_change: Duration,
    /// When a sound track was chosen that is not ready yet.
    track_asked: Option<Instant>,
    /// Since when there is no device.
    silent_since: Option<Instant>,
    /// The time in the file of the picture in the window.
    pub picture: Option<f64>,
    /// The longest time from a seek to its picture.
    pub slowest_seek: Duration,
    /// The longest time from a change of the lens until it was drawn.
    pub slowest_look: Duration,
    /// When the lens changed that was not drawn yet.
    look_asked: Option<Instant>,
    pub first_picture: Option<Instant>,
    /// The first picture of the current file.
    pub file_picture: Option<Instant>,
    last_picture: Option<Instant>,
    /// When the seek came whose picture is not visible yet.
    asked: Option<Instant>,
}

/// The sound that is wanted. A seek changes it, and so does another sound track.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    pub generation: u64,
    /// Goes up with every change of the sound track.
    pub track: u64,
}

/// How far the pictures or the sound of a file are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Part {
    /// The file has none.
    #[default]
    Missing,
    Preparing,
    Ready,
    Ended,
}

#[derive(Default)]
struct State {
    /// The generation in which the current file was opened.
    file: u64,
    seek: Seek,
    /// Counts the changes of the sound track.
    track: u64,
    /// How many seconds later than the pictures the sound is heard.
    sound_delay: f64,
    /// Counts the changes of the playback speed, which `clock` holds, and of the sound delay.
    pace: u64,
    frames: VecDeque<Frame>,
    /// The first frame is on its way to the window.
    first_taken: bool,
    video: Part,
    sound: Part,
    /// The first frame is still on its way, and nothing follows after those that wait.
    last_frame_added: bool,
    /// Everything is prepared. The clock runs unless paused.
    started: bool,
    paused: bool,
    end_reported: bool,
    clock: Clock,
    /// Replaces `clock` while sound plays.
    timeline: Option<Arc<Timeline>>,
    /// What lies over the picture from now on, if that changed.
    cover: Option<Option<Layer>>,
    /// The image to show beside the picture from now on, if that changed.
    beside: Option<Option<Image>>,
    /// How the user looks at the picture of the open file.
    lens: Lens,
    /// The render thread doesn't know the lens yet.
    lens_changed: bool,
    /// Pixels at the right that the picture leaves free.
    side: u32,
    /// Styled subtitles, which must fit the picture exactly.
    overlays: Overlays,
    resize: Option<(u32, u32)>,
    redraw: bool,
    clear: bool,
    quit: bool,
    /// Nobody can see the window, so no pictures are decoded.
    hidden: bool,
    /// The time of the last picture that was taken for the window.
    picture: Option<f64>,
    /// Where the user stepped to, frame by frame. Sound has not followed.
    stepped: Option<f64>,
    /// The next picture is wanted although playback is paused.
    next_wanted: bool,
    /// The picture before this time is wanted, after a step back.
    before: Option<f64>,
    stats: Stats,
}

/// What the render thread should do next.
#[allow(clippy::large_enum_variant)] // Made only once for each picture.
pub enum Task {
    Draw {
        resize: Option<(u32, u32)>,
        /// Remove the picture of the last file.
        clear: bool,
        cover: Option<Option<Layer>>,
        /// What to show beside the picture from now on, if that changed.
        beside: Option<Option<Image>>,
        /// How to look at the picture from now on, if that may have changed.
        lens: Option<Lens>,
        side: u32,
        /// What to lay on the picture from now on, if that changed.
        overlay: Option<Option<Arc<Overlay>>>,
        frame: Option<Frame>,
        /// Which seek the frame belongs to.
        generation: u64,
    },
    /// Everything was shown and heard.
    ReportEnd,
    Quit,
}

#[derive(Default)]
pub struct Stage {
    state: Mutex<State>,
    /// Something for the render thread.
    task: Condvar,
    /// Something for the decoders: room for another frame, a visible picture, or a new generation.
    room: Condvar,
    /// Something for the thread that draws styled subtitles.
    overlay: Condvar,
    /// Another song comes after the open one, so the sound device can go on to it.
    follows: AtomicBool,
    /// The device of a song whose last samples it still plays, for the next one to take.
    spare: Mutex<Option<Output>>,
}

impl Stage {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Prepares for a file that starts at a time. Everything of an earlier generation is refused
    /// from now on. The generation also identifies the file.
    pub fn open(&self, time: f64, has_video: bool, has_sound: bool) -> Seek {
        let part = |exists| match exists {
            true => Part::Preparing,
            false => Part::Missing,
        };
        let mut state = self.state();
        (state.video, state.sound) = (part(has_video), part(has_sound));
        let seek = state.restart(time);
        state.file = seek.generation;
        state.clear = !has_video;
        state.stats.file_picture = None;
        // The picture of the last file stays as it is until the first one of this file comes.
        (state.lens, state.lens_changed) = (Lens::default(), false);
        state.stats.look_asked = None;
        self.task.notify_one();
        self.room.notify_all();
        seek
    }

    /// Stops where playback is now, and frees every thread that waits for room. Does nothing if
    /// another file was opened since.
    pub fn close(&self, file: u64) {
        let time = self.position();
        let mut state = self.state();
        if state.file == file {
            (state.video, state.sound) = (Part::Missing, Part::Missing);
            state.restart(time);
            self.room.notify_all();
        }
    }

    /// Continues the open file from another time.
    pub fn seek(&self, time: f64) -> Seek {
        let mut state = self.state();
        let state = &mut *state;
        for part in [&mut state.video, &mut state.sound] {
            if *part != Part::Missing {
                *part = Part::Preparing;
            }
        }
        let is_watched = state.video != Part::Missing && !state.hidden;
        state.stats.asked = is_watched.then(Instant::now);
        let seek = state.restart(time);
        self.room.notify_all();
        seek
    }

    /// Plays everything this many times as fast from now on. The sound thread notices by itself.
    pub fn set_speed(&self, speed: f64) {
        let mut state = self.state();
        if state.clock.speed() == speed {
            return;
        }
        // Its samples were made for the old speed.
        state.leave_timeline();
        state.clock.set_speed(speed, Instant::now());
        state.pace += 1;
        self.task.notify_one();
    }

    /// Makes the sound come this much later from now on. The sound thread notices by itself.
    pub fn set_sound_delay(&self, delay: f64) {
        let mut state = self.state();
        if state.sound_delay == delay {
            return;
        }
        // Its samples were placed for the old delay.
        state.leave_timeline();
        state.sound_delay = delay;
        state.pace += 1;
        self.task.notify_one();
    }

    pub fn sound_delay(&self) -> f64 {
        self.state().sound_delay
    }

    /// The playback speed, and a number that goes up with each change of it or of the sound delay.
    pub fn pace(&self) -> (f64, u64) {
        let state = self.state();
        (state.clock.speed(), state.pace)
    }

    pub fn set_paused(&self, paused: bool) {
        self.state().set_paused(paused);
        self.task.notify_one();
        self.room.notify_all();
    }

    pub fn is_paused(&self) -> bool {
        self.state().paused
    }

    /// Whether everything was shown and heard.
    pub fn is_at_end(&self) -> bool {
        self.state().end_reported
    }

    /// Whether the picture or sound of the last seek is still on its way.
    pub fn is_seeking(&self) -> bool {
        let state = self.state();
        state.video == Part::Preparing || state.sound == Part::Preparing
    }

    /// Shows an image beside the picture, or none.
    pub fn compare(&self, image: Option<Image>) {
        self.state().beside = Some(image);
        self.task.notify_one();
    }

    /// Changes how the user looks at the picture.
    pub fn look(&self, lens: Lens) {
        let mut state = self.state();
        (state.lens, state.lens_changed) = (lens, true);
        state.stats.look_asked.get_or_insert_with(Instant::now);
        self.task.notify_one();
    }

    /// Leaves room beside the picture.
    pub fn reserve(&self, side: u32) {
        let mut state = self.state();
        if state.side != side {
            (state.side, state.lens_changed) = (side, true);
            self.task.notify_one();
        }
    }

    /// The last lens was drawn.
    pub fn looked(&self) {
        let stats = &mut self.state().stats;
        if let Some(asked) = stats.look_asked.take() {
            stats.slowest_look = stats.slowest_look.max(asked.elapsed());
        }
    }

    /// Removes the styled subtitles, because others were chosen. Returns the number that whoever
    /// draws the new ones needs. Everyone with an earlier number stops.
    pub fn change_overlays(&self) -> u64 {
        let owner = self.state().overlays.change();
        self.overlay.notify_all();
        self.task.notify_one();
        owner
    }

    /// Asks for all styled subtitles again, because they look different now.
    pub fn redo_overlays(&self) {
        self.state().overlays.redo();
        self.overlay.notify_all();
    }

    /// Waits for the next picture that needs styled subtitles. Returns the time of the picture, and
    /// a number for `add_overlay`, or nothing once others were chosen.
    pub fn next_overlay(&self, owner: u64) -> Option<(u64, f64)> {
        let mut state = self.state();
        loop {
            if state.overlays.owner() != owner {
                return None;
            }
            let coming = state.frames.iter().map(|frame| frame.time);
            if let Some(time) = state.overlays.wanted(coming) {
                return Some((state.overlays.revision(), time));
            }
            state = self
                .overlay
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Takes the styled subtitles for the picture of a time, or that there are none.
    pub fn add_overlay(
        &self,
        (revision, time): (u64, f64),
        overlay: Option<Arc<Overlay>>,
        took: Duration,
    ) {
        let mut state = self.state();
        state.stats.slowest_overlay = state.stats.slowest_overlay.max(took);
        state.overlays.add(revision, time, overlay);
        self.task.notify_one();
    }

    /// Lays something over the picture, or nothing.
    pub fn cover(&self, layer: Option<Layer>) {
        self.state().cover = Some(layer);
        self.task.notify_one();
    }

    /// Waits for the first call to `cover`, so that the window never appears empty.
    pub fn first_cover(&self) -> Option<Layer> {
        let is_missing = |state: &mut State| state.cover.is_none() && !state.quit;
        let mut state = self
            .task
            .wait_while(self.state(), is_missing)
            .unwrap_or_else(PoisonError::into_inner);
        state.cover.take().flatten()
    }

    /// Lets go of what `cover` got, because its GPU is lost.
    pub fn forget_cover(&self) {
        self.state().cover = None;
    }

    /// Removes the picture from the window.
    pub fn clear(&self) {
        self.state().clear = true;
        self.task.notify_one();
    }

    /// Adds a frame, waiting for room. Returns whether it was still wanted.
    pub fn add(&self, generation: u64, frame: Frame) -> bool {
        let mut state = self.state();
        loop {
            if !state.wants(generation) {
                return false;
            }
            if state.frames.len() < WAITING_FRAMES {
                state.frames.push_back(frame);
                self.task.notify_one();
                self.overlay.notify_all();
                return true;
            }
            state = self
                .room
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// No more frames will come.
    pub fn end_video(&self, generation: u64) {
        let mut state = self.state();
        if state.wants(generation) {
            state.next_wanted = false;
            // With a frame still on its way, the clock starts when it is visible.
            if state.video == Part::Preparing && (state.first_taken || !state.frames.is_empty()) {
                state.last_frame_added = true;
            } else {
                state.video = Part::Ended;
                state.start();
                self.room.notify_all();
            }
            self.task.notify_one();
        }
    }

    /// Sound is waiting in the timeline. Without one there is no device, and time goes on
    /// silently.
    pub fn sound_ready(&self, generation: u64, timeline: Option<Arc<Timeline>>) {
        let mut state = self.state();
        if !state.wants(generation) || state.sound == Part::Ended {
            return;
        }
        state.sound = Part::Ready;
        state.count_gaps();
        if let Some(asked) = state.stats.track_asked.take() {
            let slowest = &mut state.stats.slowest_sound_change;
            *slowest = asked.elapsed().max(*slowest);
        }
        state.stats.silent_since = timeline.is_none().then(Instant::now);
        state.timeline = timeline;
        if state.started {
            // A new device takes over from the ordinary clock.
            state.run();
        }
        state.start();
        self.task.notify_one();
    }

    /// The device is gone. Time goes on without it.
    pub fn sound_lost(&self, generation: u64) {
        let mut state = self.state();
        if state.wants(generation) {
            state.leave_timeline();
            state.stats.silent_since = Some(Instant::now());
        }
    }

    /// The last sound was heard. Pictures may go on.
    pub fn end_sound(&self, generation: u64) {
        let mut state = self.state();
        if state.wants(generation) {
            state.leave_timeline();
            state.sound = Part::Ended;
            state.start();
            self.task.notify_one();
        }
    }

    pub fn set_follows(&self, follows: bool) {
        self.follows.store(follows, Ordering::Relaxed);
    }

    /// Everything of the sound was written to the device. If another song follows, keeps the device
    /// for it and ends this one now, so that there is no gap. Otherwise gives the device back.
    pub fn hand_over(&self, generation: u64, output: Output) -> Option<Output> {
        let is_wanted = |state: &mut State| state.wants(generation) && !state.paused;
        if !self.follows.load(Ordering::Relaxed) || !is_wanted(&mut self.state()) {
            return Some(output);
        }
        *self.spare.lock().unwrap_or_else(PoisonError::into_inner) = Some(output);
        self.end_sound(generation);
        None
    }

    pub fn take_spare(&self) -> Option<Output> {
        let spare = self
            .spare
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        spare.filter(|output| !output.is_lost())
    }

    /// Closes a device that no song took.
    pub fn drop_spare(&self) {
        self.spare
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    /// Waits, but not longer than the generation is wanted.
    pub fn wait(&self, generation: u64, time: Duration) {
        let is_wanted = |state: &mut State| state.wants(generation);
        let state = self.state();
        let _waited = self.room.wait_timeout_while(state, time, is_wanted);
    }

    /// Lets the sound thread wait. Returns whether its sound is still wanted.
    pub fn wait_for_sound(&self, turn: Turn, time: Duration) -> bool {
        let is_wanted = |state: &mut State| state.wants_sound(turn);
        let waited = self
            .room
            .wait_timeout_while(self.state(), time, is_wanted)
            .unwrap_or_else(PoisonError::into_inner);
        waited.0.wants_sound(turn)
    }

    /// Ends every wait of the sound thread, because another sound track comes. Returns its number.
    pub fn interrupt_sound(&self) -> u64 {
        let mut state = self.state();
        state.track += 1;
        // At the start of a file, nothing is changed.
        state.stats.track_asked = state.started.then(Instant::now);
        self.room.notify_all();
        state.track
    }

    /// The new sound track is about to be decoded. Time goes on without sound until it is ready.
    pub fn change_sound(&self, generation: u64) {
        let mut state = self.state();
        // After the end of the file, nothing plays before the next seek.
        if state.wants(generation) && !state.end_reported {
            state.leave_timeline();
            if state.sound == Part::Ended {
                state.sound = Part::Ready;
            }
        }
    }

    /// Waits until the first picture of the open file is visible, if it has any. Also returns when
    /// another file is opened.
    pub fn wait_for_picture(&self) {
        let state = self.state();
        let file = state.file;
        let is_coming =
            |state: &mut State| !state.quit && state.file == file && state.video == Part::Preparing;
        let _state = self
            .room
            .wait_while(state, is_coming)
            .unwrap_or_else(PoisonError::into_inner);
    }

    /// Waits while playback is paused. Returns whether the sound is still wanted.
    pub fn wait_for_play(&self, turn: Turn) -> bool {
        let is_paused = |state: &mut State| state.paused && state.wants_sound(turn);
        let state = self
            .room
            .wait_while(self.state(), is_paused)
            .unwrap_or_else(PoisonError::into_inner);
        state.wants_sound(turn)
    }

    pub fn resize(&self, size: (u32, u32)) {
        self.state().resize = Some(size);
        self.task.notify_one();
    }

    pub fn redraw(&self) {
        self.state().redraw = true;
        self.task.notify_one();
    }

    pub fn quit(&self) {
        self.state().quit = true;
        self.task.notify_all();
        self.room.notify_all();
    }

    /// Makes the stage usable for another render thread after `quit`.
    pub fn reopen(&self) {
        self.state().quit = false;
    }

    /// Seconds from the start of the file.
    pub fn position(&self) -> f64 {
        self.place().1
    }

    /// The position, and the number of the seek it belongs to, for `wait`.
    pub fn place(&self) -> (u64, f64) {
        let state = self.state();
        // Before the first sound reaches the loudspeaker, the clock is a moment behind. A step
        // back goes to before the time that was asked for.
        let position = state.position(Instant::now());
        let position = state.stepped.unwrap_or(position.max(state.seek.time));
        (state.seek.generation, position)
    }

    pub fn stats(&self) -> Stats {
        let mut state = self.state();
        state.count_gaps();
        state.stats
    }

    /// Waits until there is something to draw.
    pub fn next(&self) -> Task {
        let mut state = self.state();
        loop {
            if state.quit {
                return Task::Quit;
            }
            let frame = state.due(Instant::now());
            if let Some(frame) = &frame {
                self.room.notify_all();
                let is_late = !state.overlays.show(frame.time);
                if is_late && state.is_running() {
                    state.stats.late_overlays += 1;
                }
                self.overlay.notify_all();
            }
            let resize = state.resize.take();
            let redraw = std::mem::take(&mut state.redraw);
            let clear = std::mem::take(&mut state.clear);
            let looks = std::mem::take(&mut state.lens_changed) || frame.is_some();
            let mut has_task = looks || resize.is_some() || redraw || clear;
            has_task |= state.beside.is_some();
            let has_cover = state.cover.is_some() || state.overlays.has_news();
            has_task |= has_cover && !state.is_picture_soon();
            if has_task {
                let overlay = state.overlays.take_news();
                if matches!(overlay, Some(Some(_))) {
                    state.stats.overlays += 1;
                }
                let generation = state.seek.generation;
                return Task::Draw {
                    resize,
                    clear,
                    cover: state.cover.take(),
                    beside: state.beside.take(),
                    lens: looks.then_some(state.lens),
                    side: state.side,
                    overlay,
                    frame,
                    generation,
                };
            }
            if state.has_ended() && !state.end_reported {
                state.end_reported = true;
                let position = state.position(Instant::now());
                state.clock.stop_at(position);
                return Task::ReportEnd;
            }
            let next = state.frames.front().map(|frame| frame.time);
            let Some(next) = next.filter(|_| state.is_running()) else {
                state = self
                    .task
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            let wait = (next - state.position(Instant::now())) / state.clock.speed();
            drop(state);
            // Waiting on a lock would oversleep by up to 16 ms on Windows. This sleep is precise.
            std::thread::sleep(Duration::from_secs_f64(wait.max(0.0)).min(LONGEST_SLEEP));
            state = self.state();
        }
    }

    /// The interface with other subtitles is ready, this many seconds after their time.
    pub fn subtitles_changed(&self, late: f64) {
        let stats = &mut self.state().stats;
        stats.subtitle_changes += 1;
        stats.latest_subtitle = stats.latest_subtitle.max(late);
    }

    /// A frame reached the window.
    pub fn shown(&self, generation: u64, time: f64) {
        let now = Instant::now();
        let mut state = self.state();
        if !state.wants(generation) {
            return;
        }
        let late = state.position(now) - time;
        let was_running = state.is_running();
        if state.video == Part::Preparing {
            state.video = match state.last_frame_added {
                true => Part::Ended,
                false => Part::Ready,
            };
            state.start();
            self.room.notify_all();
        }
        let stats = &mut state.stats;
        stats.shown += 1;
        stats.picture = Some(time);
        stats.first_picture.get_or_insert(now);
        stats.file_picture.get_or_insert(now);
        if let Some(asked) = stats.asked.take() {
            stats.slowest_seek = stats.slowest_seek.max(now - asked);
        }
        // The time after the first picture depends on when sound is ready.
        if was_running {
            stats.latest = stats.latest.max(late);
            if let Some(last) = stats.last_picture.replace(now) {
                stats.longest_gap = stats.longest_gap.max(now - last);
            }
        }
    }
}

impl State {
    fn wants(&self, generation: u64) -> bool {
        !self.quit && self.seek.generation == generation
    }

    fn wants_sound(&self, turn: Turn) -> bool {
        self.wants(turn.generation) && self.track == turn.track
    }

    fn position(&self, now: Instant) -> f64 {
        if let Some(stepped) = self.stepped {
            return stepped;
        }
        match &self.timeline {
            Some(timeline) if self.started => timeline.position(now),
            _ => self.clock.position(now),
        }
    }

    fn restart(&mut self, time: f64) -> Seek {
        self.count_gaps();
        self.stats.silent_since = None;
        if let Some(timeline) = self.timeline.take() {
            timeline.pause();
        }
        self.seek = Seek {
            generation: self.seek.generation + 1,
            time,
        };
        self.frames.clear();
        self.overlays.jump();
        self.first_taken = false;
        self.last_frame_added = false;
        self.started = false;
        self.end_reported = false;
        self.clock.stop_at(time);
        self.stats.last_picture = None;
        self.stats.track_asked = None;
        (self.stepped, self.next_wanted, self.before) = (None, false, None);
        self.seek
    }

    /// Starts the clock if nothing is still being prepared.
    fn start(&mut self) {
        // Sound does not wait for a picture that nobody will see.
        let awaits_picture = self.video == Part::Preparing && !self.hidden;
        if self.started || awaits_picture || self.sound == Part::Preparing {
            return;
        }
        self.clock.stop_at(self.seek.time);
        self.started = true;
        // A still picture has no time that could go on.
        if !self.paused && !self.has_ended() {
            self.run();
        }
    }

    fn is_running(&self) -> bool {
        self.started && !self.paused
    }

    /// Lets time go on from where it is, unless paused.
    fn run(&mut self) {
        let now = Instant::now();
        match &self.timeline {
            _ if self.paused => {}
            Some(timeline) => timeline.play(),
            None => self.clock.run_from(self.clock.position(now), now),
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.stats.last_picture = None;
        if !self.started {
            return;
        }
        if !paused {
            return self.run();
        }
        match &self.timeline {
            Some(timeline) => timeline.pause(),
            None => self.clock.stop_at(self.clock.position(Instant::now())),
        }
    }

    /// Continues with the ordinary clock from where sound is.
    fn leave_timeline(&mut self) {
        self.count_gaps();
        self.stats.silent_since = None;
        let now = Instant::now();
        let position = self.position(now);
        if self.timeline.take().is_some() && self.started {
            self.clock.stop_at(position);
            self.run();
        }
    }

    /// Adds up the gaps in the sound so far.
    fn count_gaps(&mut self) {
        if let Some(since) = &mut self.stats.silent_since {
            let now = Instant::now();
            self.stats.without_sound += now - *since;
            *since = now;
        }
        if let Some(timeline) = &self.timeline {
            self.stats.sound_gaps += timeline.take_gaps();
        }
    }

    fn has_ended(&self) -> bool {
        let is_done = |part| matches!(part, Part::Missing | Part::Ended);
        let had_any = self.video != Part::Missing || self.sound != Part::Missing;
        let is_over = is_done(self.video) && is_done(self.sound) && self.frames.is_empty();
        // Someone who steps through the pictures has not reached the end yet.
        had_any && is_over && self.stepped.is_none()
    }

    fn is_picture_soon(&self) -> bool {
        let soon = self.position(Instant::now()) + SOON * self.clock.speed();
        self.is_running() && self.frames.front().is_some_and(|f| f.time < soon)
    }

    /// The newest frame whose time has come. The first one is due at once.
    fn due(&mut self, now: Instant) -> Option<Frame> {
        let frame = self.take_due(now)?;
        self.picture = Some(frame.time);
        if self.stepped.is_some() {
            self.stepped = Some(frame.time);
        }
        Some(frame)
    }

    fn take_due(&mut self, now: Instant) -> Option<Frame> {
        if !self.first_taken {
            let first = self.frames.pop_front();
            self.first_taken = first.is_some();
            return first;
        }
        if !self.is_running() {
            let next = self.next_wanted.then(|| self.frames.pop_front()).flatten();
            self.next_wanted &= next.is_none();
            return next;
        }
        let position = self.position(now);
        let mut due = None;
        while self.frames.front().is_some_and(|f| f.time <= position) {
            if due.is_some() {
                self.stats.dropped += 1;
            }
            due = self.frames.pop_front();
        }
        due
    }
}
