// Copyright © 2026 StackBase Inc. All rights reserved.

//! The panel about the open picture. Its file is read on a thread of its own, because it may be on
//! a slow drive.

use std::sync::Arc;

use medium_images::details::{self, Row};
use medium_ui::Page;

use crate::opening::Opened;
use crate::{App, Event};

/// It stays open from one picture to the next.
#[derive(Default)]
pub struct Panel {
    open: bool,
    /// The number of the file that was read last, or is being read.
    asked: Option<u32>,
    rows: Arc<[Row]>,
}

impl App {
    pub fn toggle_details(&mut self) {
        if self.are_settings_open() || self.shown.page != Some(Page::Picture) {
            return;
        }
        self.details = Panel {
            open: !self.details.open,
            ..Panel::default()
        };
    }

    /// Reads the open picture, if the panel is open and has not read it yet.
    pub fn follow_details(&mut self) {
        let (Some(current), Some(Opened::Picture(viewer))) = (&self.current, &self.file) else {
            return;
        };
        let number = self.turns.current();
        if !self.details.open || self.details.asked == Some(number) {
            return;
        }
        self.details.asked = Some(number);
        let (path, size, events) = (current.path.clone(), viewer.size, self.events.clone());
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
        match self.details.open && self.shown.page == Some(Page::Picture) {
            true => self.details.rows.clone(),
            false => Arc::default(),
        }
    }
}
