// Copyright © 2026 StackBase Inc. All rights reserved.

//! The rows of the settings page.

use std::cell::RefCell;
use std::rc::Rc;

use medium_core::settings::{Entry, Kind, Level, SETTINGS, Settings, Unit, Value};
use slint::{Model, ModelRc, VecModel};

use crate::generated::{Control, Main, Option as Choice, Setting};

/// More choices than this don't fit side by side.
const MOST_IN_A_ROW: usize = 4;

/// What decides which rows there are, and what they show.
#[derive(Clone, PartialEq)]
struct Wanted {
    settings: Settings,
    search: String,
    all: bool,
}

/// Rows are changed in place, so that the one with the keyboard keeps it.
#[derive(Default)]
pub struct Page {
    rows: Rc<VecModel<Setting>>,
    shown: RefCell<Option<Wanted>>,
}

impl Page {
    pub fn show(&self, main: &Main, settings: &Settings) {
        let mut shown = self.shown.borrow_mut();
        if shown.is_none() {
            // It has just opened.
            main.set_settings_search("".into());
            main.set_settings(ModelRc::from(self.rows.clone()));
        }
        let wanted = Wanted {
            settings: *settings,
            search: main.get_settings_search().into(),
            all: main.get_all_settings(),
        };
        if shown.as_ref() == Some(&wanted) {
            return;
        }
        let new = rows(&wanted);
        let old = shown.replace(wanted);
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

fn rows(wanted: &Wanted) -> Vec<Setting> {
    let words: Vec<String> = wanted
        .search
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let is_visible = |entry: &&Entry| match (entry.level, words.is_empty()) {
        (Level::Hidden, _) => false,
        (level, true) => wanted.all || level == Level::Short,
        // The search looks everywhere, because nobody knows what is on which page.
        (_, false) => {
            let text = [entry.section, entry.title, entry.detail, entry.key];
            let text = text.join(" ").to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        }
    };
    let mut section = "";
    let entries = SETTINGS.iter().filter(is_visible);
    let row = |entry: &Entry| {
        let mut row = row(entry, wanted.settings.get(entry.id));
        if std::mem::replace(&mut section, entry.section) != entry.section {
            row.section = entry.section.into();
        }
        row
    };
    entries.map(row).collect()
}

fn row(entry: &Entry, value: Value) -> Setting {
    let mut row = Setting {
        key: entry.key.into(),
        title: entry.title.into(),
        detail: entry.detail.into(),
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
            row.value = options[chosen].1.into();
        }
        Value::Number(number) => {
            row.control = Control::Number;
            row.number = number as f32;
        }
    }
    let choice = |(name, label): (&str, &str)| Choice {
        label: label.into(),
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

    fn found(search: &str, all: bool) -> Vec<String> {
        let wanted = Wanted {
            settings: Settings::default(),
            search: search.into(),
            all,
        };
        let rows = rows(&wanted).into_iter();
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
        let languages = ["sound-language", "subtitle-language"];
        assert_eq!(found("lang", false), languages);
        assert!(found("nothing like this", true).is_empty());
    }

    #[test]
    fn every_section_has_one_title() {
        let wanted = Wanted {
            settings: Settings::default(),
            search: String::new(),
            all: true,
        };
        let titles: Vec<_> = rows(&wanted).into_iter().map(|row| row.section).collect();
        let titles: Vec<_> = titles.iter().filter(|title| !title.is_empty()).collect();
        let sections = ["Appearance", "Playback", "Sound", "Subtitles", "Privacy"];
        assert_eq!(titles, sections);
    }
}
