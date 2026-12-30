// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Repeating the part between two points that the user marks.

use medium_core::i18n::{tr, trf};
use std::time::{Duration, Instant};

use medium_core::clock;

use crate::App;

/// A shorter part would only stutter, in seconds.
const SHORTEST: f64 = 0.1;

/// How soon to look again after going back to the start of the part.
const AGAIN: Duration = Duration::from_millis(5);

/// The part to repeat. Times are in seconds from the start of the file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    start: Option<f64>,
    end: Option<f64>,
    /// The seek after which playback was last seen before the end. Someone who jumps past the
    /// end can go on from there.
    inside: u64,
}

/// What marking a point led to.
#[derive(Debug, PartialEq)]
pub enum Marked {
    Start(f64),
    Both(f64, f64),
    TooShort,
    Nothing,
}

impl Part {
    /// Marks the start, then the end, and then forgets both.
    pub fn mark(&mut self, time: f64) -> Marked {
        match (self.start, self.end) {
            (None, _) => {
                self.start = Some(time);
                Marked::Start(time)
            }
            (Some(start), None) if (time - start).abs() < SHORTEST => Marked::TooShort,
            (Some(start), None) => {
                // The user may have gone back before the start to mark it.
                let (start, end) = (start.min(time), start.max(time));
                (self.start, self.end) = (Some(start), Some(end));
                Marked::Both(start, end)
            }
            (Some(_), Some(_)) => {
                *self = Self::default();
                Marked::Nothing
            }
        }
    }

    pub fn ends(&self) -> Option<(f64, f64)> {
        self.start.zip(self.end)
    }

    /// Follows playback. Returns where to go back to if it ran past the end by itself.
    fn follow(&mut self, seek: u64, position: f64) -> Option<f64> {
        let (start, end) = self.ends()?;
        if position < end {
            self.inside = seek;
            return None;
        }
        (self.inside == seek).then_some(start)
    }
}

impl App {
    pub fn repeat_part(&mut self) {
        if !self.has_time() {
            return;
        }
        let from_entry = self.start();
        let written = |time: f64| clock::written(time - from_entry);
        let marked = self.part.mark(self.stage.position());
        self.note(match marked {
            Marked::Start(start) => trf("Repeat from {}", &[&written(start)]),
            Marked::Both(start, end) => {
                trf("Repeating {} to {}", &[&written(start), &written(end)])
            }
            Marked::TooShort => tr("That part is too short to repeat").into(),
            Marked::Nothing => tr("Not repeating a part").into(),
        });
        if let Marked::Both(start, _) = marked {
            self.seek(start - from_entry);
        }
    }

    /// Goes back to the start of the part when playback reaches its end. Returns when to look
    /// again.
    pub fn follow_part(&mut self, now: Instant) -> Option<Instant> {
        let (_, end) = self.part.ends()?;
        if self.file.is_none() || self.dragging.is_some() || self.stage.is_paused() {
            return None;
        }
        let (seek, position) = self.stage.place();
        if let Some(start) = self.part.follow(seek, position) {
            self.seek(start - self.start());
            return Some(now + AGAIN);
        }
        let left = (end - position) / self.stage.pace().0;
        let left = Duration::try_from_secs_f64(left).ok()?;
        now.checked_add(left.max(AGAIN))
    }

    /// The file has ended. Returns whether the part that was playing starts over, because its end
    /// is so close to that of the file that playback never got there.
    pub fn repeat_from_end(&mut self) -> bool {
        let (seek, _) = self.stage.place();
        let Some((start, _)) = self.part.ends().filter(|_| self.part.inside == seek) else {
            return false;
        };
        self.seek(start - self.start());
        true
    }

    /// For the measurements.
    pub fn describe_part(&self) -> String {
        let written = |time: Option<f64>| time.map_or("-".into(), |t| format!("{t:.3}"));
        format!("{} to {}", written(self.part.start), written(self.part.end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_start_end_and_nothing() {
        let mut part = Part::default();
        assert_eq!(part.mark(2.0), Marked::Start(2.0));
        assert_eq!(part.mark(2.05), Marked::TooShort);
        assert_eq!(part.ends(), None);
        assert_eq!(part.mark(5.0), Marked::Both(2.0, 5.0));
        assert_eq!(part.mark(3.0), Marked::Nothing);
        assert_eq!(part, Part::default());
        // The second point may be before the first.
        part.mark(4.0);
        assert_eq!(part.mark(1.0), Marked::Both(1.0, 4.0));
    }

    #[test]
    fn goes_back_only_when_playback_runs_past_the_end() {
        let mut part = Part::default();
        part.mark(1.0);
        assert_eq!(part.follow(1, 9.0), None, "no end yet");
        part.mark(3.0);
        assert_eq!(part.follow(1, 2.9), None);
        assert_eq!(part.follow(1, 3.0), Some(1.0));
        // A jump past the end is not undone, and playing on from there is left alone.
        assert_eq!(part.follow(2, 6.0), None);
        assert_eq!(part.follow(2, 7.0), None);
        // Back inside, or before it, the part repeats again.
        assert_eq!(part.follow(3, 0.5), None);
        assert_eq!(part.follow(3, 3.1), Some(1.0));
    }
}
