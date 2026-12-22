// Copyright © 2026 StackBase Inc. All rights reserved.

//! The position in the file that should be visible and audible now.

use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    /// Seconds from the start of the file, at `since` if the clock runs.
    position: f64,
    since: Option<Instant>,
}

impl Clock {
    /// Stops at a position.
    pub fn stop_at(&mut self, position: f64) {
        *self = Self {
            position,
            since: None,
        };
    }

    /// Runs from a position that was reached at `now`.
    pub fn run_from(&mut self, position: f64, now: Instant) {
        *self = Self {
            position,
            since: Some(now),
        };
    }

    pub fn is_running(&self) -> bool {
        self.since.is_some()
    }

    pub fn position(&self, now: Instant) -> f64 {
        let passed = self.since.map(|at| now.saturating_duration_since(at));
        self.position + passed.unwrap_or_default().as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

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
    }
}
