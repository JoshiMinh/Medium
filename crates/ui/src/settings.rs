// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The rows of the settings page.

use std::cell::RefCell;
use std::rc::Rc;

use medium_core::commands::{self, Keymap};
use medium_core::i18n::{tr, trf};
use medium_core::settings::{Entry, Id, Kind, Level, SETTINGS, Settings, Unit, Value};
use slint::{Model, ModelRc, VecModel};

use crate::Keyboard;
use crate::generated::{Binding, Control, Main, Option as Choice, Setting};

/// More choices than this don't fit side by side.
const MOST_IN_A_ROW: usize = 4;

/// What decides which rows there are, and what they show.
#[derive(Clone, PartialEq)]
struct Wanted {
    settings: Settings,
    search: String,
    all: bool,
    section: String,
    keyboard: Keyboard,
}

/// Rows are changed in place, so that the one with the keyboard keeps it.
#[derive(Default)]
pub struct Page {
    rows: Rc<VecModel<Setting>>,
    bindings: Rc<VecModel<Binding>>,
    shown: RefCell<Option<Wanted>>,
}

impl Page {
    pub fn show(&self, main: &Main, settings: &Settings, keyboard: &Keyboard, primary_key: &str) {
        let mut shown = self.shown.borrow_mut();
        if shown.is_none() {
            // It has just opened.
            main.set_settings_search("".into());
            main.set_settings_section("Appearance".into());
            main.set_settings(ModelRc::from(self.rows.clone()));
            main.set_bindings(ModelRc::from(self.bindings.clone()));
        }
        let wanted = Wanted {
            settings: *settings,
            search: main.get_settings_search().into(),
            all: main.get_all_settings(),
            section: main.get_settings_section().into(),
            keyboard: keyboard.clone(),
        };
        if shown.as_ref() == Some(&wanted) {
            return;
        }
        let new_bindings = bindings(&wanted, primary_key);
        let new = rows(&wanted);
        let old = shown.replace(wanted);
        // In place, so that the button with the keyboard keeps it.
        if old.is_some() && new_bindings.len() == self.bindings.row_count() {
            for (i, new) in new_bindings.into_iter().enumerate() {
                if self.bindings.row_data(i).as_ref() != Some(&new) {
                    self.bindings.set_row_data(i, new);
                }
            }
        } else {
            self.bindings.set_vec(new_bindings);
        }
        let keys = |rows: &mut dyn Iterator<Item = Setting>| {
            rows.map(|row| (row.key, row.section)).collect::<Vec<_>>()
        };
        if old.is_none() || keys(&mut self.rows.iter()) != keys(&mut new.iter().cloned()) {
            return self.rows.set_vec(new);
        }
        for (i, new) in new.into_iter().enumerate() {
            let old = self.rows.row_data(i);
            // The options are the same as long as the key is.
            let is_same = old.is_some_and(|old| {
                (old.on, old.chosen, &old.value, old.changed)
                    == (new.on, new.chosen, &new.value, new.changed)
                    // A search can leave a row at another place in its panel.
                    && (old.first, old.last) == (new.first, new.last)
            });
            if !is_same {
                self.rows.set_row_data(i, new);
            }
        }
    }

    /// The next time, the page starts from the beginning.
    pub fn close(&self) {
        *self.shown.borrow_mut() = None;
    }
}

/// The rows of the page about the keyboard. There are none on other pages.
fn bindings(wanted: &Wanted, primary_key: &str) -> Vec<Binding> {
    if wanted.section != "Keyboard" {
        return Vec::new();
    }
    let keymap: &Keymap = &wanted.keyboard.keymap;
    let row = |name: &'static str| {
        let keys = keymap.text(name, primary_key).join(tr(" or "));
        let text = format!("{name} {} {keys}", tr(name));
        if !commands::has_words(&text, &wanted.search) {
            return None;
        }
        let waiting = wanted.keyboard.waiting == Some(name);
        let mut row = Binding {
            name: name.into(),
            keys: keys.into(),
            icon: crate::palette::icon(name).into(),
            change: format!("Change keys={name}").into(),
            waiting,
            ..Binding::default()
        };
        if keymap.is_changed(name) {
            row.reset = format!("Reset keys={name}").into();
        }
        if let Some(pressed) = wanted.keyboard.clash.filter(|_| waiting)
            && let Some(owner) = keymap.owner(pressed, name)
        {
            let shown = pressed.text(primary_key);
            let owner = tr(owner);
            row.warning = trf("{} already runs \u{201c}{}\u{201d}.", &[&shown, &owner]).into();
            row.take = format!("Assign keys={name}={}", pressed.text("Ctrl")).into();
        }
        Some(row)
    };
    commands::changeable().filter_map(row).collect()
}

fn rows(wanted: &Wanted) -> Vec<Setting> {
    let words: Vec<String> = wanted
        .search
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    if wanted.section == "Keyboard" {
        return Vec::new();
    }
    let is_here = |entry: &Entry| !words.is_empty() || entry.section == wanted.section;
    let is_visible = |entry: &&Entry| match (entry.level, words.is_empty()) {
        (Level::Hidden, _) => false,
        (level, true) => is_here(entry) && (wanted.all || level == Level::Short),
        // The search looks everywhere, because nobody knows what is on which page.
        (_, false) => {
            let words_shown = [entry.section, entry.title, entry.detail].map(tr);
            let text = [entry.section, entry.title, entry.detail, entry.key];
            let text = [text.join(" "), words_shown.join(" ")];
            let text = text.join(" ").to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        }
    };
    let entries: Vec<&Entry> = SETTINGS.iter().filter(is_visible).collect();
    // The page of a section has its name at the top already, so its rows have headings of their
    // own, and the results of a search have those of their sections.
    let headings: Vec<&str> = entries
        .iter()
        .map(|entry| match words.is_empty() {
            true => group(entry.id),
            false => entry.section,
        })
        .collect();
    let row = |(at, entry): (usize, &&Entry)| {
        let mut row = row(entry, wanted.settings.get(entry.id));
        row.first = at == 0 || headings[at - 1] != headings[at];
        row.last = headings.get(at + 1) != Some(&headings[at]);
        if row.first && !headings[at].is_empty() {
            row.section = tr(headings[at]).into();
        }
        row
    };
    entries.iter().enumerate().map(row).collect()
}

/// The heading over a setting on its page. Settings with the same one stand together in the
/// registry. Nothing on a page that needs no headings.
fn group(id: Id) -> &'static str {
    match id {
        Id::Theme | Id::Language => "General",
        Id::Thumbnails | Id::SearchField => "On screen",
        Id::Motion | Id::HideAfter => "Controls",
        Id::FullScreen | Id::NextVideo | Id::SkipTime => "Playing",
        Id::SlideTime => "Pictures",
        Id::Remember => "Between starts",
        _ => "",
    }
}

fn row(entry: &Entry, value: Value) -> Setting {
    let mut row = Setting {
        key: entry.key.into(),
        title: tr(entry.title).into(),
        detail: tr(entry.detail).into(),
        changed: value != entry.usual(),
        ..Setting::default()
    };
    let options = entry.options();
    match value {
        Value::Switch(on) => (row.control, row.on) = (Control::Switch, on),
        Value::Choice(chosen) => {
            row.control = match options.len() <= MOST_IN_A_ROW {
                true => Control::Choice,
                false => Control::List,
            };
            row.chosen = chosen as i32;
            row.value = tr(options[chosen].1).into();
        }
        Value::Number(number) => {
            row.control = Control::Number;
            row.number = number as f32;
        }
    }
    let choice = |(name, label): (&str, &str)| Choice {
        label: tr(label).into(),
        command: format!("Set={}={name}", entry.key).into(),
    };
    let options: Vec<Choice> = options.into_iter().map(choice).collect();
    row.options = ModelRc::new(VecModel::from(options));
    if let (
        Kind::Number {
            least,
            most,
            step,
            unit,
            ..
        },
        Value::Number(number),
    ) = (&entry.kind, value)
    {
        (row.least, row.most, row.step) = (*least as f32, *most as f32, *step as f32);
        row.value = match unit {
            Unit::Percent => format!("{number}%"),
            Unit::Seconds => format!("{number} s"),
        }
        .into();
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(section: &str, search: &str, all: bool) -> Wanted {
        Wanted {
            settings: Settings::default(),
            search: search.into(),
            all,
            section: section.into(),
            keyboard: Keyboard::default(),
        }
    }

    fn found(search: &str, all: bool) -> Vec<String> {
        // Without a search, each page shows its own section.
        let sections: &[&str] = match search.is_empty() {
            true => &[
                "Appearance",
                "Playback",
                "Sound",
                "Subtitles",
                "Privacy",
                "About",
            ],
            false => &["Appearance"],
        };
        let rows = sections
            .iter()
            .flat_map(|section| rows(&wanted(section, search, all)));
        rows.map(|row| row.key.into()).collect()
    }

    #[test]
    fn the_short_page_leaves_out_what_few_people_need() {
        let (short, all) = (found("", false), found("", true));
        assert!(short.len() < all.len());
        assert!(short.iter().all(|key| all.contains(key)));
        let has = |rows: &[String], key: &str| rows.iter().any(|row| row == key);
        assert!(!has(&short, "volume-step") && has(&all, "volume-step"));
        // What only the app remembers is never there.
        assert!(!has(&all, "volume"));
    }

    #[test]
    fn the_search_finds_every_word_everywhere() {
        assert_eq!(found("subtitle size", false), ["subtitle-size"]);
        assert_eq!(found("  WHEEL ", false), ["volume-step"]);
        let languages = ["language", "sound-language", "subtitle-language"];
        assert_eq!(found("lang", false), languages);
        assert!(found("nothing like this", true).is_empty());
    }

    #[test]
    fn every_setting_is_on_the_page_of_its_section() {
        let sections = [
            "Appearance",
            "Playback",
            "Sound",
            "Subtitles",
            "Privacy",
            "About",
        ];
        let shown: usize = sections
            .iter()
            .map(|section| rows(&wanted(section, "", true)).len())
            .sum();
        let settings = SETTINGS.iter().filter(|entry| entry.level != Level::Hidden);
        assert_eq!(shown, settings.count());
        assert!(rows(&wanted("Keyboard", "", true)).is_empty());
    }

    #[test]
    fn the_keyboard_page_finds_commands_by_name_and_keys() {
        let names = |search| {
            let rows = bindings(&wanted("Keyboard", search, false), "Ctrl").into_iter();
            rows.map(|row| row.name.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(names("ctrl+o"), ["Open file"]);
        assert_eq!(names("frame next"), ["Next frame"]);
        assert!(names("").len() > 40);
    }
}
