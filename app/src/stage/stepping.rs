// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Going through the pictures one by one while playback is paused. Sound stays where it was, so
//! playback has to seek to `stepped` before it goes on.

use medium_media::Seek;

use super::{Part, Stage, State};

/// How far before the picture on the screen a step back asks for, in seconds.
const JUST_BEFORE: f64 = 0.001;

impl Stage {
    /// Where the user stepped to, if they did.
    pub fn stepped(&self) -> Option<f64> {
        self.state().stepped
    }

    /// Shows the next picture, if the file has one.
    pub fn step_forward(&self) {
        let mut state = self.state();
        let Some(picture) = state.picture_to_leave() else {
            return;
        };
        if state.frames.is_empty() && state.video != Part::Ready {
            return;
        }
        state.stepped = Some(picture);
        state.next_wanted = true;
        self.task.notify_one();
    }

    /// Starts over just before the picture on the screen, unless it is at `earliest`. The video
    /// thread then shows the last picture before it. Returns the seek for the reader.
    pub fn step_back(&self, earliest: f64) -> Option<Seek> {
        let mut state = self.state();
        let picture = state.picture_to_leave()?;
        if picture <= earliest + JUST_BEFORE {
            return None;
        }
        state.video = Part::Preparing;
        if state.sound != Part::Missing {
            state.sound = Part::Preparing;
        }
        let seek = state.restart((picture - JUST_BEFORE).max(0.0));
        (state.stepped, state.before) = (Some(picture), Some(picture));
        self.room.notify_all();
        Some(seek)
    }

    /// The time before which a picture is wanted, after a step back.
    pub fn before(&self, generation: u64) -> Option<f64> {
        let state = self.state();
        state.before.filter(|_| state.wants(generation))
    }
}

impl State {
    /// The time of the picture on the screen, if a step can leave it now.
    fn picture_to_leave(&self) -> Option<f64> {
        let is_shown = matches!(self.video, Part::Ready | Part::Ended);
        let can_step = self.paused && is_shown && !self.next_wanted;
        self.picture.filter(|_| can_step)
    }
}
