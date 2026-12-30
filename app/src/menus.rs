// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The lists of subtitles and of sound tracks.

use medium_core::commands::Command;
use medium_core::i18n::trf;
use medium_core::settings::Id;
use medium_ui::Menu;

use crate::messages::warn;
use crate::opening::Opened;
use crate::{App, sentence};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Subtitles,
    Sound,
}

impl App {
    pub fn toggle_menu(&mut self, kind: Kind) {
        self.menu = (self.menu != Some(kind)).then_some(kind);
    }

    /// The list stays while what is in it is changed. Anything else closes it.
    pub fn close_menu_for(&mut self, command: &Command) {
        let stays = matches!(
            command,
            Command::SubtitleMenu
                | Command::SoundMenu
                | Command::ShiftSubtitles(_)
                | Command::SizeSubtitles(_)
                | Command::GrowSubtitles(_)
                | Command::NightMode
        );
        if !stays {
            self.menu = None;
        }
    }

    /// What the open list shows.
    pub fn menu_shown(&self) -> Option<Menu> {
        match self.menu? {
            Kind::Subtitles => Some(Menu::Subtitles {
                names: self.subtitles.names(),
                chosen: self.subtitles.number(),
                delay: self.subtitles.delay(),
                size: self.settings.number(Id::SubtitleSize),
            }),
            Kind::Sound => {
                let Some(Opened::Media(player)) = &self.file else {
                    return None;
                };
                let (names, chosen) = player.sound_tracks();
                Some(Menu::Sound {
                    names,
                    chosen,
                    night: self.settings.is_on(Id::NightMode),
                })
            }
        }
    }

    pub fn choose_subtitles(&mut self, number: usize) {
        if self.subtitles.has_any() {
            self.subtitles.pick(number);
            self.note_subtitles();
        }
    }

    /// `number` counts from 1.
    pub fn choose_sound_track(&mut self, number: usize) {
        let Some(Opened::Media(player)) = &mut self.file else {
            return;
        };
        let Some(at) = number.checked_sub(1) else {
            return;
        };
        let result = player.choose_sound_track(at);
        let name = player.sound_track().unwrap_or_default().to_string();
        match result {
            Ok(()) => {
                self.note(trf("Sound track: {}", &[&name]));
                self.sound_track = Some(name);
            }
            Err(problem) => {
                warn(format_args!("sound track: {problem}"));
                self.note(sentence(&problem));
            }
        }
    }
}
