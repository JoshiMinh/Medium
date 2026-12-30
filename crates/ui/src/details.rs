// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The panel about the open file, as Slint needs it.

use std::cell::RefCell;

use medium_core::i18n::tr;
use medium_images::details::Row;
use slint::{ModelRc, VecModel};

use crate::generated::{Detail, Main};

/// The lines that the panel has.
#[derive(Default)]
pub struct Shown(RefCell<Vec<Row>>);

impl Shown {
    pub fn show(&self, main: &Main, rows: &[Row]) {
        let mut shown = self.0.borrow_mut();
        // A new list would be drawn again every time.
        if *shown == rows {
            return;
        }
        *shown = rows.to_vec();
        let lines = rows.iter().map(|(label, value)| Detail {
            label: tr(label).into(),
            value: value.into(),
        });
        main.set_details(ModelRc::new(VecModel::from_iter(lines)));
    }

    pub fn is_open(&self) -> bool {
        !self.0.borrow().is_empty()
    }
}
