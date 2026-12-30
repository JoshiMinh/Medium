// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! A minimised window. Sound goes on, and the video thread stops decoding.

use std::time::{Duration, Instant};

use super::{Part, Stage};

/// The longest wait before looking at the position again, which moves without telling anyone.
const LOOK: Duration = Duration::from_millis(100);

impl Stage {
    pub fn set_hidden(&self, hidden: bool) {
        let mut state = self.state();
        if state.hidden == hidden {
            return;
        }
        state.hidden = hidden;
        // Times with nobody looking say nothing about the speed.
        (state.stats.asked, state.stats.last_picture) = (None, None);
        // Sound may wait for a picture that now never comes.
        if hidden && state.video != Part::Missing {
            state.start();
        }
        self.room.notify_all();
        self.task.notify_one();
    }

    pub fn is_hidden(&self) -> bool {
        self.state().hidden
    }

    /// Waits while the window is hidden and playback has not reached `time`. Returns whether the
    /// generation is still wanted.
    pub fn rest_until(&self, generation: u64, time: f64) -> bool {
        let mut state = self.state();
        loop {
            if !state.wants(generation) {
                return false;
            }
            let left = (time - state.position(Instant::now())) / state.clock.speed();
            if !state.hidden || left <= 0.0 {
                return true;
            }
            let wait = Duration::try_from_secs_f64(left).map_or(LOOK, |left| left.min(LOOK));
            state = self.room.wait_timeout(state, wait).unwrap().0;
        }
    }

    /// The pictures that wait are old, because decoding stopped for a while. The next one is
    /// shown at once, even if playback is paused.
    pub fn catch_up(&self, generation: u64) {
        let mut state = self.state();
        if state.wants(generation) {
            state.frames.clear();
            state.overlays.jump();
            state.first_taken = false;
            state.stats.last_picture = None;
            self.room.notify_all();
        }
    }
}
