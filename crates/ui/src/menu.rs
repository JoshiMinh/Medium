// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The lists of subtitles and of sound tracks.

use std::cell::RefCell;
use std::rc::Rc;

use medium_core::i18n::tr;
use slint::{ModelRc, SharedString, VecModel};

use crate::generated::Main;

/// The list that is open.
#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    Subtitles {
        names: Vec<String>,
        /// Counted from 1. 0 is none.
        chosen: usize,
        /// In seconds. Later if positive.
        delay: f64,
        /// In percent.
        size: f64,
    },
    Sound {
        names: Vec<String>,
        /// Counted from 0.
        chosen: usize,
        night: bool,
    },
}

#[derive(Default)]
pub struct Shown(RefCell<Option<Menu>>);

impl Shown {
    pub fn show(&self, main: &Main, menu: Option<&Menu>) {
        let mut shown = self.0.borrow_mut();
        if shown.as_ref() == menu {
            return;
        }
        *shown = menu.cloned();
        let items = |names: Vec<SharedString>| ModelRc::from(Rc::new(VecModel::from(names)));
        match menu {
            None => main.set_menu_kind(0),
            Some(Menu::Subtitles {
                names,
                chosen,
                delay,
                size,
            }) => {
                let off = SharedString::from(tr("Off"));
                let names = std::iter::once(off).chain(names.iter().map(SharedString::from));
                main.set_menu_items(items(names.collect()));
                main.set_menu_chosen(*chosen as i32);
                main.set_menu_delay(format!("{delay:+.1} s").into());
                main.set_menu_size(format!("{size}%").into());
                main.set_menu_kind(1);
            }
            Some(Menu::Sound {
                names,
                chosen,
                night,
            }) => {
                main.set_menu_items(items(names.iter().map(SharedString::from).collect()));
                main.set_menu_chosen(*chosen as i32);
                main.set_menu_night(*night);
                main.set_menu_kind(2);
            }
        }
    }
}
