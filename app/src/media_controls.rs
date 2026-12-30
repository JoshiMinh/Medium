// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Keeps the media keys, the overlay of the system and the taskbar up to date, and does what is
//! pressed there.

use std::time::{Duration, Instant};

use medium_core::PRODUCT_NAME;
use medium_core::commands::Command;
use medium_platform::{Media, MediaButton, MediaControls, NowPlaying, Place};
use medium_ui::Page;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use crate::{App, Event};

/// How often the progress in the taskbar moves.
const PROGRESS_STEP: Duration = Duration::from_secs(1);

impl App {
    /// Must be called before the window is shown. Tests must not touch what the user sees, so there
    /// are none in the background.
    pub(crate) fn add_media_controls(&mut self, window: &Window) {
        if self.options.place != Place::Desktop {
            return;
        }
        let events = self.events.clone();
        self.media = MediaControls::new(window, move |button| {
            let _ = events.send_event(Event::Media(button));
        });
    }

    pub(crate) fn press_media(&mut self, events: &ActiveEventLoop, button: MediaButton) {
        let playing = !self.stage.is_paused() && !self.stage.is_at_end();
        let command = match button {
            MediaButton::Previous => Command::Previous,
            MediaButton::Next => Command::Next,
            MediaButton::Play if playing => return,
            MediaButton::Pause if !playing => return,
            MediaButton::Play | MediaButton::Pause | MediaButton::PlayOrPause => {
                Command::PlayOrPause
            }
        };
        self.run(events, command);
    }

    /// Returns when to look again.
    pub(crate) fn follow_media(&mut self, now: Instant) -> Option<Instant> {
        self.media.as_ref()?;
        let media = self.has_time().then(|| {
            let part = |duration: f64| self.position() / duration;
            Media {
                // The overlay of the system is seen over other programs.
                title: match self.private {
                    true => PRODUCT_NAME.into(),
                    false => self.shown.name.clone(),
                },
                is_video: self.shown.page == Some(Page::Video),
                playing: !self.stage.is_paused() && !self.stage.is_at_end(),
                progress: self.duration().filter(|d| *d > 0.0).map(part),
            }
        });
        let playing = media.as_ref().is_some_and(|media| media.playing);
        let state = NowPlaying {
            media,
            can_step: self.current.is_some(),
        };
        self.media.as_mut()?.show(&state);
        playing.then(|| now + PROGRESS_STEP)
    }
}
