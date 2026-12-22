// Copyright © 2026 StackBase Inc. All rights reserved.

//! Where the decoders, the render thread and the window meet. Each holds the lock for only a
//! moment, so none of them waits for another's work.
//!
//! Playback starts once the first picture is visible and sound is ready. Then sound is the
//! clock, and pictures follow it. Without sound, an ordinary clock takes its place.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use medium_audio::Timeline;
use medium_core::clock::Clock;
use medium_media::{Frame, Seek};

/// Decoded pictures waiting for their time. Each 4K picture is 12 to 25 MB.
const WAITING_FRAMES: usize = 3;

/// The longest the render thread sleeps before it looks for something new, such as a resize.
const LONGEST_SLEEP: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub shown: u32,
    /// Pictures whose successor was already due, so they were never drawn.
    pub dropped: u32,
    /// The longest time between two pictures.
    pub longest_gap: Duration,
    /// The most a picture came after its time, in seconds.
    pub latest: f64,
    /// How often the sound device ran out of samples.
    pub sound_gaps: u32,
    pub first_picture: Option<Instant>,
    last_picture: Option<Instant>,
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
    seek: Seek,
    frames: VecDeque<Frame>,
    /// The first frame is on its way to the window.
    first_taken: bool,
    video: Part,
    sound: Part,
    /// The first frame is still on its way, and nothing follows after those that wait.
    last_frame_added: bool,
    /// The clock runs, or would if sound came in time.
    started: bool,
    end_reported: bool,
    clock: Clock,
    /// Replaces `clock` while sound plays.
    timeline: Option<Arc<Timeline>>,
    resize: Option<(u32, u32)>,
    redraw: bool,
    quit: bool,
    stats: Stats,
}

/// What the render thread should do next.
pub enum Task {
    Draw {
        resize: Option<(u32, u32)>,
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
    /// Something for the decoders: room for another frame, or a new generation.
    room: Condvar,
}

impl Stage {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Prepares for a file that starts playing at a time. Everything of an earlier generation is
    /// refused from now on.
    pub fn open(&self, time: f64, has_video: bool, has_sound: bool) -> Seek {
        let part = |exists| match exists {
            true => Part::Preparing,
            false => Part::Missing,
        };
        let mut state = self.state();
        (state.video, state.sound) = (part(has_video), part(has_sound));
        let seek = state.restart(time);
        self.room.notify_all();
        seek
    }

    /// Stops where playback is now, and frees every thread that waits for room.
    pub fn close(&self) {
        let time = self.position();
        self.open(time, false, false);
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
                return true;
            }
            state = self.room.wait(state).unwrap();
        }
    }

    /// No more frames will come.
    pub fn end_video(&self, generation: u64) {
        let mut state = self.state();
        if state.wants(generation) {
            // With a frame still on its way, the clock starts when it is visible.
            if state.video == Part::Preparing && (state.first_taken || !state.frames.is_empty()) {
                state.last_frame_added = true;
            } else {
                state.video = Part::Ended;
                state.start();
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
        if let (true, Some(timeline)) = (state.started, &timeline) {
            // A new device takes over from the ordinary clock.
            timeline.play();
        }
        state.timeline = timeline;
        state.start();
        self.task.notify_one();
    }

    /// The device is gone. Time goes on without it.
    pub fn sound_lost(&self, generation: u64) {
        let mut state = self.state();
        if state.wants(generation) {
            state.leave_timeline();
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

    /// Lets the sound thread wait. Returns whether its generation is still wanted.
    pub fn wait(&self, generation: u64, time: Duration) -> bool {
        let is_wanted = |state: &mut State| state.wants(generation);
        let waited = self
            .room
            .wait_timeout_while(self.state(), time, is_wanted)
            .unwrap();
        waited.0.wants(generation)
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
        let state = self.state();
        // Before the first sound reaches the loudspeaker, the clock is a moment behind.
        state.position(Instant::now()).max(state.seek.time)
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
            if frame.is_some() {
                self.room.notify_all();
            }
            let resize = state.resize.take();
            let redraw = std::mem::take(&mut state.redraw);
            if frame.is_some() || resize.is_some() || redraw {
                let generation = state.seek.generation;
                return Task::Draw {
                    resize,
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
            let Some(next) = next.filter(|_| state.started) else {
                state = self.task.wait(state).unwrap();
                continue;
            };
            let wait = next - state.position(Instant::now());
            drop(state);
            // Waiting on a lock would oversleep by up to 16 ms on Windows. This sleep is precise.
            std::thread::sleep(Duration::from_secs_f64(wait.max(0.0)).min(LONGEST_SLEEP));
            state = self.state();
        }
    }

    /// A frame reached the window.
    pub fn shown(&self, generation: u64, time: f64) {
        let now = Instant::now();
        let mut state = self.state();
        if !state.wants(generation) {
            return;
        }
        let late = state.position(now) - time;
        let was_started = state.started;
        if state.video == Part::Preparing {
            state.video = match state.last_frame_added {
                true => Part::Ended,
                false => Part::Ready,
            };
            state.start();
        }
        let stats = &mut state.stats;
        stats.shown += 1;
        stats.first_picture.get_or_insert(now);
        // The time after the first picture depends on when sound is ready.
        if was_started {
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

    fn position(&self, now: Instant) -> f64 {
        match &self.timeline {
            Some(timeline) if self.started => timeline.position(now),
            _ => self.clock.position(now),
        }
    }

    fn restart(&mut self, time: f64) -> Seek {
        self.count_gaps();
        if let Some(timeline) = self.timeline.take() {
            timeline.pause();
        }
        self.seek = Seek {
            generation: self.seek.generation + 1,
            time,
        };
        self.frames.clear();
        self.first_taken = false;
        self.last_frame_added = false;
        self.started = false;
        self.end_reported = false;
        self.clock.stop_at(time);
        self.stats.last_picture = None;
        self.seek
    }

    /// Starts the clock if nothing is still being prepared.
    fn start(&mut self) {
        if self.started || self.video == Part::Preparing || self.sound == Part::Preparing {
            return;
        }
        self.started = true;
        match &self.timeline {
            Some(timeline) => timeline.play(),
            None => self.clock.run_from(self.seek.time, Instant::now()),
        }
    }

    /// Continues with the ordinary clock from where sound is.
    fn leave_timeline(&mut self) {
        self.count_gaps();
        let now = Instant::now();
        let position = self.position(now);
        if self.timeline.take().is_some() && self.started {
            self.clock.run_from(position, now);
        }
    }

    fn count_gaps(&mut self) {
        if let Some(timeline) = &self.timeline {
            self.stats.sound_gaps += timeline.take_gaps();
        }
    }

    fn has_ended(&self) -> bool {
        let is_done = |part| matches!(part, Part::Missing | Part::Ended);
        let had_any = self.video != Part::Missing || self.sound != Part::Missing;
        had_any && is_done(self.video) && is_done(self.sound) && self.frames.is_empty()
    }

    /// The newest frame whose time has come. The first one is due at once.
    fn due(&mut self, now: Instant) -> Option<Frame> {
        if !self.first_taken {
            let first = self.frames.pop_front();
            self.first_taken = first.is_some();
            return first;
        }
        if !self.started {
            return None;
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
