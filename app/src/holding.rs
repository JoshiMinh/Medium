// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! A key that jumps when tapped and plays faster while held.

use std::time::{Duration, Instant};

use winit::keyboard::KeyCode;

/// A press that lasts this long is no tap.
const HOLD: Duration = Duration::from_millis(250);

/// How fast it plays meanwhile, unless it already plays faster.
const HELD_SPEED: f64 = 2.0;

#[derive(Clone, Copy, Debug)]
pub struct Held {
    pub key: KeyCode,
    /// What a tap jumps by.
    steps: f64,
    since: Instant,
    /// The speed before, once the key counts as held.
    before: Option<f64>,
}

/// What letting the key go asks for.
#[derive(Debug, PartialEq)]
pub enum Release {
    Jump(f64),
    /// Play at this speed again.
    Speed(f64),
}

impl Held {
    pub fn new(key: KeyCode, steps: f64, now: Instant) -> Self {
        Self {
            key,
            steps,
            since: now,
            before: None,
        }
    }

    /// When to call `follow`, if that is still to come.
    pub fn due(&self) -> Option<Instant> {
        self.before.is_none().then(|| self.since + HOLD)
    }

    /// Returns the speed to play at, once the key was down long enough.
    pub fn follow(&mut self, now: Instant, speed: f64) -> Option<f64> {
        self.due().filter(|due| *due <= now)?;
        self.before = Some(speed);
        Some(speed.max(HELD_SPEED))
    }

    pub fn release(self) -> Release {
        match self.before {
            Some(speed) => Release::Speed(speed),
            None => Release::Jump(self.steps),
        }
    }

    /// The speed to go back to when the key no longer counts, if it changed it.
    pub fn abandon(self) -> Option<f64> {
        self.before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_jumps_and_a_hold_plays_faster() {
        let start = Instant::now();
        let mut held = Held::new(KeyCode::KeyD, 1.0, start);
        assert_eq!(held.due(), Some(start + HOLD));
        assert_eq!(held.follow(start + HOLD / 2, 1.0), None);
        assert_eq!(held.release(), Release::Jump(1.0));
        assert_eq!(held.abandon(), None);

        assert_eq!(held.follow(start + HOLD, 1.25), Some(HELD_SPEED));
        assert_eq!(held.follow(start + 2 * HOLD, 2.0), None, "only once");
        assert_eq!(held.due(), None);
        assert_eq!(held.release(), Release::Speed(1.25));
        assert_eq!(held.abandon(), Some(1.25));
    }

    #[test]
    fn a_hold_never_slows_down() {
        let start = Instant::now();
        let mut held = Held::new(KeyCode::KeyD, 1.0, start);
        assert_eq!(held.follow(start + HOLD, 3.0), Some(3.0));
    }
}
