// Copyright © 2026 StackBase Inc. All rights reserved.

//! Where the decoder, the render thread and the window meet. Each holds the lock for only a
//! moment, so none of them waits for another's work.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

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
    pub first_picture: Option<Instant>,
    last_picture: Option<Instant>,
}

#[derive(Default)]
struct State {
    seek: Seek,
    frames: VecDeque<Frame>,
    /// No more frames will come.
    ended: bool,
    end_reported: bool,
    clock: Clock,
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
    /// The last picture was drawn.
    ReportEnd,
    Quit,
}

#[derive(Default)]
pub struct Stage {
    state: Mutex<State>,
    /// Something for the render thread.
    task: Condvar,
    /// Room for another frame.
    room: Condvar,
}

impl Stage {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Forgets waiting frames and stops the clock at a new position. The clock runs again when
    /// the first frame from there is visible. Frames of an earlier generation are refused.
    pub fn restart(&self, time: f64) -> Seek {
        let mut state = self.state();
        state.seek = Seek {
            generation: state.seek.generation + 1,
            time,
        };
        state.frames.clear();
        state.ended = false;
        state.end_reported = false;
        state.clock.stop_at(time);
        state.stats.last_picture = None;
        self.room.notify_all();
        state.seek
    }

    /// Adds a frame, waiting for room. Returns whether it was still wanted.
    pub fn add(&self, generation: u64, frame: Frame) -> bool {
        let mut state = self.state();
        loop {
            if state.quit || state.seek.generation != generation {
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

    pub fn end(&self, generation: u64) {
        let mut state = self.state();
        if state.seek.generation == generation {
            state.ended = true;
            self.task.notify_one();
        }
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

    pub fn position(&self) -> f64 {
        self.state().clock.position(Instant::now())
    }

    pub fn stats(&self) -> Stats {
        self.state().stats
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
            if state.ended && state.frames.is_empty() && !state.end_reported {
                state.end_reported = true;
                return Task::ReportEnd;
            }
            let Some(next) = state.frames.front() else {
                state = self.task.wait(state).unwrap();
                continue;
            };
            let wait = next.time - state.clock.position(Instant::now());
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
        if state.seek.generation != generation {
            return;
        }
        if !state.clock.is_running() {
            state.clock.run_from(time, now);
        }
        let stats = &mut state.stats;
        stats.shown += 1;
        stats.first_picture.get_or_insert(now);
        if let Some(last) = stats.last_picture.replace(now) {
            stats.longest_gap = stats.longest_gap.max(now - last);
        }
    }
}

impl State {
    /// The newest frame whose time has come. Before the clock runs, that is the first one.
    fn due(&mut self, now: Instant) -> Option<Frame> {
        if !self.clock.is_running() {
            return self.frames.pop_front();
        }
        let position = self.clock.position(now);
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
