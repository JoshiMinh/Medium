// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Shows the pictures of the folder or playlist one after another. Each stays for the time that the
//! user set, counted from when it is visible.

use medium_core::i18n::tr;
use std::time::{Duration, Instant};

use medium_core::commands::Command;
use medium_core::formats::{self, Kind};
use medium_core::playlist::Entry;
use medium_core::settings::Id;
use medium_platform::{Os, Platform};
use medium_ui::Page;

use crate::App;
use crate::opening::Opened;

/// How long the picture takes to fade to black. A little more than the interface needs.
const FADE: Duration = Duration::from_millis(170);

/// Nothing while no slideshow runs.
#[derive(Default)]
pub struct Slideshow(Option<Running>);

struct Running {
    /// The number of the file that `phase` is about.
    number: u32,
    phase: Phase,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// The picture is not visible yet. It is `dark` if the last one faded out.
    Arriving { dark: bool },
    /// The picture is visible since this time.
    Showing { since: Instant },
    /// The picture fades to black until this time.
    Leaving { until: Instant },
}

impl Phase {
    fn is_dark(self) -> bool {
        matches!(self, Self::Arriving { dark: true } | Self::Leaving { .. })
    }

    /// Looks at the clock. Returns the next phase, or nothing if the next picture is due.
    fn after(self, now: Instant, stays: Duration, fades: bool) -> Option<Self> {
        match self {
            Self::Showing { since } if now >= since + stays => {
                fades.then(|| Self::Leaving { until: now + FADE })
            }
            Self::Leaving { until } if now >= until => None,
            phase => Some(phase),
        }
    }

    /// When to look at the clock again.
    fn due(self, stays: Duration) -> Option<Instant> {
        match self {
            Self::Arriving { .. } => None,
            Self::Showing { since } => Some(since + stays),
            Self::Leaving { until } => Some(until),
        }
    }
}

impl Slideshow {
    pub fn is_running(&self) -> bool {
        self.0.is_some()
    }

    /// Whether the picture is faded to black now.
    pub fn is_dark(&self) -> bool {
        self.0.as_ref().is_some_and(|run| run.phase.is_dark())
    }

    /// The picture that is visible gets its whole time again.
    fn start_over(&mut self) {
        if let Some(run) = &mut self.0 {
            run.phase = Phase::Arriving { dark: false };
        }
    }
}

fn is_picture(entry: &Entry) -> bool {
    formats::kind_of(&entry.path) == Some(Kind::Picture)
}

impl App {
    pub fn toggle_slideshow(&mut self) {
        if self.slideshow.is_running() {
            return self.stop_slideshow();
        }
        if self.are_settings_open() || self.organising.renaming.is_some() {
            return;
        }
        if self.shown.page != Some(Page::Picture) {
            return self.note(tr("A slideshow needs a picture").into());
        }
        if self.queue.next_round(is_picture).is_none() {
            return self.note(tr("There is no other picture").into());
        }
        self.slideshow.0 = Some(Running {
            number: self.turns.current(),
            phase: Phase::Arriving { dark: false },
        });
        self.note(tr("Slideshow").into());
    }

    fn stop_slideshow(&mut self) {
        if self.slideshow.0.take().is_some() {
            self.note(tr("Slideshow stopped").into());
        }
    }

    /// Tells a running slideshow about a command. Returns whether that was all it was for.
    pub fn slideshow_takes(&mut self, command: &Command) -> bool {
        if !self.slideshow.is_running() {
            return false;
        }
        match command {
            // Escape. A second one leaves full screen.
            Command::LeaveFullScreen => {
                self.stop_slideshow();
                return true;
            }
            // These edit, change or leave files.
            Command::Home
            | Command::Edit
            | Command::Convert
            | Command::ConvertMany
            | Command::Delete
            | Command::Rename
            | Command::RenameTo(_)
            | Command::Move
            | Command::MoveAgain
            | Command::MoveTo(_)
            | Command::Undo => self.stop_slideshow(),
            Command::Open(path)
                if matches!(formats::kind_of(path), Some(Kind::Video | Kind::Audio)) =>
            {
                self.stop_slideshow();
            }
            // Also at the end of the list, where no other picture opens.
            Command::Previous | Command::Next | Command::Skip(_) | Command::PlayEntry(_) => {
                self.slideshow.start_over();
            }
            _ => {}
        }
        false
    }

    /// Goes on with the next picture when it is time. Returns when to look again.
    pub fn follow_slideshow(&mut self, now: Instant) -> Option<Instant> {
        let run = self.slideshow.0.as_ref()?;
        // Someone opened a video or music, for example with the Next button.
        if matches!(self.file, Some(Opened::Media(_))) || self.panels.is_open() {
            self.stop_slideshow();
            return None;
        }
        let number = self.turns.current();
        let mut phase = match run.number == number {
            true => run.phase,
            false => Phase::Arriving {
                dark: run.phase.is_dark(),
            },
        };
        // Nothing moves on while nobody can see it, or while the user is asked for something.
        let waits = self.are_settings_open()
            || self.stage.is_hidden()
            || self.choosing
            || self.organising.renaming.is_some();
        if waits {
            phase = Phase::Arriving { dark: false };
        } else if matches!(phase, Phase::Arriving { .. }) {
            let is_visible = matches!(self.file, Some(Opened::Picture(_)))
                && self.stage.stats().file_picture.is_some();
            // A broken picture stays as long as the others, and then the way goes on.
            let is_broken = self.file.is_none() && self.shown.page == Some(Page::Problem);
            if is_visible || is_broken {
                phase = Phase::Showing { since: now };
            }
        }
        let stays = Duration::from_secs_f64(self.settings.number(Id::SlideTime));
        let fades = self.window.as_ref().is_some_and(|window| {
            matches!(phase, Phase::Showing { since } if now >= since + stays)
                && self.settings.look(Os::look(window)).motion
        });
        let next = phase.after(now, stays, fades);
        self.slideshow.0 = Some(Running {
            number,
            phase: next.unwrap_or(Phase::Arriving {
                dark: phase.is_dark(),
            }),
        });
        match next {
            Some(phase) => phase.due(stays).filter(|_| !waits),
            None => {
                self.show_next_picture();
                None
            }
        }
    }

    fn show_next_picture(&mut self) {
        let next = self.queue.next_round(is_picture);
        let Some(entry) = next.and_then(|number| self.queue.go_to(number)).cloned() else {
            return self.stop_slideshow();
        };
        self.forward = true;
        self.play(entry, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAYS: Duration = Duration::from_secs(5);

    #[test]
    fn a_picture_stays_its_time_and_then_fades() {
        let since = Instant::now();
        let showing = Phase::Showing { since };
        let early = since + STAYS - Duration::from_millis(1);
        assert_eq!(showing.after(early, STAYS, true), Some(showing));
        assert_eq!(showing.due(STAYS), Some(since + STAYS));
        let leaving = showing.after(since + STAYS, STAYS, true).unwrap();
        let until = since + STAYS + FADE;
        assert_eq!(leaving, Phase::Leaving { until });
        assert!(leaving.is_dark() && !showing.is_dark());
        assert_eq!(leaving.after(since + STAYS, STAYS, true), Some(leaving));
        assert_eq!(leaving.after(until, STAYS, true), None);
    }

    #[test]
    fn without_motion_the_next_picture_comes_at_once() {
        let since = Instant::now();
        let showing = Phase::Showing { since };
        assert_eq!(showing.after(since + STAYS, STAYS, false), None);
    }

    #[test]
    fn nothing_is_timed_before_the_picture_is_visible() {
        let arriving = Phase::Arriving { dark: false };
        let later = Instant::now() + STAYS * 2;
        assert_eq!(arriving.after(later, STAYS, true), Some(arriving));
        assert_eq!(arriving.due(STAYS), None);
        assert!(Phase::Arriving { dark: true }.is_dark());
    }
}
