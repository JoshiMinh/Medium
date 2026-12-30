// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The panel about the open file. A picture is read on a thread of its own, because it may be on
//! a slow drive. Video and music were looked at when they opened.

use std::sync::Arc;
use std::time::{Duration, Instant};

use medium_images::details::{self, Row};
use medium_ui::Page;

use crate::messages::warn;
use crate::opening::Opened;
use crate::{App, Event, sentence};

/// How often the panel looks at the decoder and the dropped pictures while something plays.
const LOOK: Duration = Duration::from_millis(500);

/// It stays open from one file to the next.
#[derive(Default)]
pub struct Panel {
    open: bool,
    /// The number of the file that was read last, or is being read.
    asked: Option<u32>,
    rows: Arc<[Row]>,
}

impl App {
    pub fn toggle_details(&mut self) {
        if self.are_settings_open() || !shows_panel(self.shown.page) {
            return;
        }
        self.details = Panel {
            open: !self.details.open,
            ..Panel::default()
        };
    }

    /// Closes the panel, and says whether there was one to see.
    pub fn dismiss_details(&mut self) -> bool {
        let is_seen = self.details.open && shows_panel(self.shown.page);
        let is_seen = is_seen && !self.are_settings_open();
        if is_seen {
            self.toggle_details();
        }
        is_seen
    }

    /// Says what of the open file can't be played, and keeps the panel up to date if it is open.
    /// Returns when to look again.
    pub fn follow_details(&mut self, now: Instant) -> Option<Instant> {
        match &self.file {
            Some(Opened::Media(player)) => {
                let trouble = player.about.news();
                let rows = self.details.open.then(|| player.details());
                if let Some(trouble) = trouble {
                    warn(format_args!("{trouble}"));
                    self.note(sentence(&trouble));
                }
                let rows = rows?;
                if *self.details.rows != rows[..] {
                    self.details.rows = rows.into();
                }
                (!self.stage.is_paused() && !self.stage.is_at_end()).then(|| now + LOOK)
            }
            Some(Opened::Picture(viewer)) => {
                let size = viewer.size;
                self.read_details(size);
                None
            }
            None => None,
        }
    }

    /// Reads the open picture, if the panel is open and has not read it yet.
    fn read_details(&mut self, size: (u32, u32)) {
        let Some(current) = &self.current else {
            return;
        };
        let number = self.turns.current();
        if !self.details.open || self.details.asked == Some(number) {
            return;
        }
        self.details.asked = Some(number);
        let (path, events) = (current.path.clone(), self.events.clone());
        std::thread::spawn(move || {
            let rows = details::rows(&path, size);
            let _ = events.send_event(Event::Details(number, rows.into()));
        });
    }

    pub fn take_details(&mut self, number: u32, rows: Arc<[Row]>) {
        if self.turns.is_current(number) && self.details.asked == Some(number) {
            self.details.rows = rows;
        }
    }

    /// What the interface shows of the panel. The last lines stay while the next picture opens.
    pub fn details_rows(&self) -> Arc<[Row]> {
        match self.details.open && shows_panel(self.shown.page) {
            true => self.details.rows.clone(),
            false => Arc::default(),
        }
    }
}

/// The pages of an open file.
fn shows_panel(page: Option<Page>) -> bool {
    matches!(page, Some(Page::Picture | Page::Video | Page::Sound))
}
