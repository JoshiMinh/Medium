// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The settings page, and what happens when a setting changes. Most of them are only read when
//! they are needed.

use medium_core::commands::{Keymap, Shortcut};
use medium_core::i18n::{self, tr};
use medium_core::queue::Repeat;
use medium_core::settings::{Id, Value};
use medium_platform::{Os, Platform};
use medium_ui::Page;
use winit::window::Theme;

use crate::App;

impl App {
    pub fn are_settings_open(&self) -> bool {
        self.settings_page.is_some()
    }

    /// Opens the page, or closes it. A video waits meanwhile, because nobody sees it.
    pub fn toggle_settings(&mut self) {
        self.organising.renaming = None;
        self.wait_for_keys(None);
        match self.settings_page.take() {
            Some(paused_video) => {
                if paused_video {
                    self.resume_playing();
                }
            }
            None => {
                let is_playing = !self.stage.is_paused() && !self.stage.is_at_end();
                let pauses = self.shown.page == Some(Page::Video) && is_playing;
                if pauses {
                    self.stage.set_paused(true);
                }
                self.settings_page = Some(pauses);
            }
        }
    }

    /// Waits for new keys for a command, or stops waiting. Asking twice stops it too.
    pub fn wait_for_keys(&mut self, name: Option<&'static str>) {
        let name = name.filter(|_| self.are_settings_open());
        self.keyboard.waiting = name.filter(|name| self.keyboard.waiting != Some(*name));
        self.keyboard.clash = None;
    }

    /// These keys were pressed for the command that waits. If another has them, the user is
    /// asked first.
    pub fn press_new_keys(&mut self, name: &'static str, pressed: Shortcut) {
        let pressed = Keymap::suit(name, pressed);
        if self.keyboard.keymap.owner(pressed, name).is_some() {
            self.keyboard.clash = Some(pressed);
        } else {
            self.assign_keys(name, pressed);
        }
    }

    pub fn assign_keys(&mut self, name: &'static str, keys: Shortcut) {
        let changed = self.keyboard.keymap.assign(name, keys);
        self.memory.note_keys(&changed);
        (self.keyboard.waiting, self.keyboard.clash) = (None, None);
    }

    pub fn reset_keys(&mut self, name: Option<&'static str>) {
        let changed = match name {
            Some(name) => self.keyboard.keymap.reset(name),
            None => self.keyboard.keymap.reset_all(),
        };
        self.memory.note_keys(&changed);
        (self.keyboard.waiting, self.keyboard.clash) = (None, None);
    }

    pub fn toggle_thumbnails(&mut self) {
        let shows = !self.settings.is_on(Id::Thumbnails);
        self.set(Id::Thumbnails, Value::Switch(shows));
        let state = if shows {
            "Thumbnails: on"
        } else {
            "Thumbnails: off"
        };
        self.note(tr(state).into());
    }

    /// The user changed a setting.
    pub fn set(&mut self, id: Id, value: Value) {
        if !self.settings.set(id, value) {
            return;
        }
        self.memory.note(id);
        match id {
            Id::NightMode => self.volume.set_night(self.settings.is_on(id)),
            Id::Language => self.choose_language(),
            Id::ExclusiveSound => self.volume.set_exclusive(self.settings.is_on(id)),
            Id::Theme => {
                if let Some(window) = &self.window {
                    window.set_theme(self.theme());
                }
                self.refresh_look();
            }
            Id::Subtitles | Id::SubtitleLanguage => self.prefer_subtitles(),
            Id::Remember => {
                self.remember_volume();
                self.remember_order();
            }
            _ => {}
        }
    }

    /// Takes the language of the settings, or else that of the system.
    pub fn choose_language(&self) {
        let system = Os::language();
        i18n::choose(self.settings.chosen_language(), system.as_deref());
    }

    pub fn prefer_subtitles(&mut self) {
        let language = self.settings.language(Id::SubtitleLanguage);
        let shows = self.settings.is_on(Id::Subtitles);
        self.subtitles.prefer(shows, language);
    }

    /// For the frame of the window. The interface asks the settings itself.
    pub fn theme(&self) -> Option<Theme> {
        let dark = self.settings.dark()?;
        Some(if dark { Theme::Dark } else { Theme::Light })
    }

    fn remember(&mut self, id: Id, value: Value) {
        let remembers = !self.private && self.settings.is_on(Id::Remember);
        if remembers && self.settings.set(id, value) {
            self.memory.note(id);
        }
    }

    pub fn remember_volume(&mut self) {
        self.remember(Id::Volume, Value::Number(self.level * 100.0));
    }

    /// Remembers shuffle and repeat.
    pub fn remember_order(&mut self) {
        // Elsewhere, neither has any effect, so nothing is known about the wishes of the user.
        if !self.queue.goes_on() {
            return;
        }
        self.remember(Id::Shuffle, Value::Switch(self.queue.is_shuffled()));
        match self.queue.repeat() {
            Repeat::Off => self.remember(Id::RepeatAll, Value::Switch(false)),
            Repeat::All => self.remember(Id::RepeatAll, Value::Switch(true)),
            // This is about one song. Tomorrow it would only surprise.
            Repeat::One => {}
        }
    }
}
