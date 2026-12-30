// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The position in the file that should be visible and audible now.

use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Seconds from the start of the file, at `since` if the clock runs.
    position: f64,
    since: Option<Instant>,
    /// Seconds of the file that pass in one second.
    speed: f64,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            position: 0.0,
            since: None,
            speed: 1.0,
        }
    }
}

impl Clock {
    /// Stops at a position.
    pub fn stop_at(&mut self, position: f64) {
        (self.position, self.since) = (position, None);
    }

    /// Runs from a position that was reached at `now`.
    pub fn run_from(&mut self, position: f64, now: Instant) {
        (self.position, self.since) = (position, Some(now));
    }

    /// Goes on from where it is, at another speed.
    pub fn set_speed(&mut self, speed: f64, now: Instant) {
        if self.is_running() {
            self.run_from(self.position(now), now);
        }
        self.speed = speed;
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn is_running(&self) -> bool {
        self.since.is_some()
    }

    pub fn position(&self, now: Instant) -> f64 {
        let passed = self.since.map(|at| now.saturating_duration_since(at));
        self.position + passed.unwrap_or_default().as_secs_f64() * self.speed
    }
}

/// Writes seconds as 1:02:03, or 2:03 below an hour.
pub fn written(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn writes_times() {
        assert_eq!(written(0.0), "0:00");
        assert_eq!(written(-1.0), "0:00");
        assert_eq!(written(59.999), "0:59");
        assert_eq!(written(61.0), "1:01");
        assert_eq!(written(5047.0), "1:24:07");
    }

    #[test]
    fn runs_and_stops() {
        let start = Instant::now();
        let later = start + Duration::from_millis(1500);
        let mut clock = Clock::default();
        assert_eq!((clock.position(later), clock.is_running()), (0.0, false));
        clock.run_from(10.0, start);
        assert_eq!((clock.position(later), clock.is_running()), (11.5, true));
        // A moment before the start is not before the position.
        clock.run_from(10.0, later);
        assert_eq!(clock.position(start), 10.0);
        clock.stop_at(7.0);
        assert_eq!((clock.position(later), clock.is_running()), (7.0, false));
        clock.set_speed(2.0, start);
        clock.run_from(7.0, start);
        assert_eq!(clock.position(later), 10.0);
        clock.set_speed(0.5, later);
        assert_eq!(clock.position(later), 10.0);
    }
}
