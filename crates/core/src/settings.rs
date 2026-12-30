// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The settings registry: everything a user can set, with its limits and usual values. The settings
//! file, the settings page and the command line all read it.

use toml_edit::{DocumentMut, Item, Value as Written};

use crate::{Look, PRODUCT_NAME, languages};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Id {
    Theme,
    Language,
    Thumbnails,
    SearchField,
    Remember,
    FullScreen,
    NextVideo,
    SkipTime,
    SlideTime,
    SoundLanguage,
    Subtitles,
    SubtitleLanguage,
    SubtitleSize,
    Motion,
    HideAfter,
    VolumeStep,
    History,
    AutoUpdate,
    Volume,
    Shuffle,
    RepeatAll,
    NightMode,
    ExclusiveSound,
    WindowWidth,
    WindowHeight,
    WindowLeft,
    WindowTop,
    WindowMaximised,
}

/// Where the user finds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    /// On the short page, for most people.
    Short,
    /// Only among all settings.
    Advanced,
    /// Nowhere. The app remembers it from other controls.
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Percent,
    Seconds,
}

pub enum Kind {
    /// On or off.
    Switch { usual: bool },
    /// One of several, each with its name in the file and for the user. The first is usual.
    Choice(&'static [(&'static str, &'static str)]),
    /// A language, or none.
    Language,
    Number {
        least: f64,
        most: f64,
        step: f64,
        usual: f64,
        unit: Unit,
    },
}

pub struct Entry {
    pub id: Id,
    /// Its name in the file and on the command line.
    pub key: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub section: &'static str,
    pub level: Level,
    pub kind: Kind,
}

const LOOKS: &str = "Appearance";
const PLAYBACK: &str = "Playback";
const SOUND: &str = "Sound";
const SUBTITLES: &str = "Subtitles";
const PRIVACY: &str = "Privacy";
const ABOUT: &str = "About";

/// In the order of the page. Each section stays together.
pub const SETTINGS: &[Entry] = &[
    Entry {
        id: Id::Theme,
        key: "theme",
        title: "Theme",
        detail: "Controls over videos and pictures are always dark.",
        section: LOOKS,
        level: Level::Short,
        kind: Kind::Choice(&[
            ("system", "System"),
            ("light", "Light"),
            ("dark", "Dark"),
            ("contrast", "High contrast"),
        ]),
    },
    Entry {
        id: Id::Language,
        key: "language",
        title: "Language",
        detail: "Of menus and messages.",
        section: LOOKS,
        level: Level::Short,
        kind: Kind::Choice(&[
            ("system", "System"),
            ("en", "English"),
            ("vi", "Ti\u{1ebf}ng Vi\u{1ec7}t"),
        ]),
    },
    Entry {
        id: Id::Thumbnails,
        key: "thumbnails",
        title: "Thumbnails under pictures",
        detail: "Of the other files in the folder, above the controls.",
        section: LOOKS,
        level: Level::Short,
        kind: Kind::Switch { usual: true },
    },
    Entry {
        id: Id::SearchField,
        key: "search-field",
        title: "Command palette button at the top",
        detail: "A search field in the title bar. Ctrl+K opens the palette either way.",
        section: LOOKS,
        level: Level::Short,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::Motion,
        key: "motion",
        title: "Animations",
        detail: "Controls can fade in and out, or change at once.",
        section: LOOKS,
        level: Level::Advanced,
        kind: Kind::Choice(&[("system", "System"), ("off", "Off")]),
    },
    Entry {
        id: Id::HideAfter,
        key: "hide-after",
        title: "Hide the controls after",
        detail: "Over a video or picture, when nothing moves.",
        section: LOOKS,
        level: Level::Advanced,
        kind: Kind::Number {
            least: 1.0,
            most: 10.0,
            step: 0.5,
            usual: 2.5,
            unit: Unit::Seconds,
        },
    },
    Entry {
        id: Id::FullScreen,
        key: "full-screen",
        title: "Start videos in full screen",
        detail: "Counts for the first video in a window.",
        section: PLAYBACK,
        level: Level::Short,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::NextVideo,
        key: "next-video",
        title: "Go on with the next video",
        detail: "When a video ends, the next one in its folder starts. Music and playlists always go on.",
        section: PLAYBACK,
        level: Level::Short,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::SkipTime,
        key: "skip-time",
        title: "Skip",
        detail: "How far A and D jump.",
        section: PLAYBACK,
        level: Level::Short,
        kind: Kind::Number {
            least: 1.0,
            most: 60.0,
            step: 1.0,
            usual: 5.0,
            unit: Unit::Seconds,
        },
    },
    Entry {
        id: Id::SlideTime,
        key: "slide-time",
        title: "Slideshow",
        detail: "How long each picture stays. F5 starts and stops the slideshow.",
        section: PLAYBACK,
        level: Level::Short,
        kind: Kind::Number {
            least: 1.0,
            most: 60.0,
            step: 1.0,
            usual: 5.0,
            unit: Unit::Seconds,
        },
    },
    Entry {
        id: Id::Remember,
        key: "remember",
        title: "Remember volume, shuffle and repeat",
        detail: "Otherwise every start is at full volume and in order.",
        section: PLAYBACK,
        level: Level::Short,
        kind: Kind::Switch { usual: true },
    },
    Entry {
        id: Id::SoundLanguage,
        key: "sound-language",
        title: "Preferred language",
        detail: "For files with several sound tracks. Counts from the next file.",
        section: SOUND,
        level: Level::Short,
        kind: Kind::Language,
    },
    Entry {
        id: Id::VolumeStep,
        key: "volume-step",
        title: "Volume step",
        detail: "For the up and down arrow keys and the mouse wheel.",
        section: SOUND,
        level: Level::Advanced,
        kind: Kind::Number {
            least: 1.0,
            most: 20.0,
            step: 1.0,
            usual: 5.0,
            unit: Unit::Percent,
        },
    },
    Entry {
        id: Id::NightMode,
        key: "night-mode",
        title: "Night mode",
        detail: "Quiet speech gets louder and loud effects softer. N turns it on or off.",
        section: SOUND,
        level: Level::Short,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::ExclusiveSound,
        key: "exclusive-sound",
        title: "Exclusive mode",
        detail: "Windows only. Sound goes to the device unmixed, at the file's own rate. Other programs are silent while it plays.",
        section: SOUND,
        level: Level::Advanced,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::Subtitles,
        key: "subtitles",
        title: "Show subtitles",
        detail: "If the video suggests some, or a file with them lies beside it.",
        section: SUBTITLES,
        level: Level::Short,
        kind: Kind::Switch { usual: true },
    },
    Entry {
        id: Id::SubtitleLanguage,
        key: "subtitle-language",
        title: "Preferred language",
        detail: "Subtitles in this language appear even if the video doesn't suggest them.",
        section: SUBTITLES,
        level: Level::Short,
        kind: Kind::Language,
    },
    Entry {
        id: Id::SubtitleSize,
        key: "subtitle-size",
        title: "Size",
        detail: "Also changes with the shortcuts for larger and smaller subtitles.",
        section: SUBTITLES,
        level: Level::Short,
        kind: Kind::Number {
            least: 50.0,
            most: 300.0,
            step: 10.0,
            usual: 100.0,
            unit: Unit::Percent,
        },
    },
    Entry {
        id: Id::History,
        key: "history",
        title: "Remember what I opened",
        detail: "For the start page, and to go on where you stopped. It stays on this computer.",
        section: PRIVACY,
        level: Level::Short,
        kind: Kind::Switch { usual: true },
    },
    Entry {
        id: Id::AutoUpdate,
        key: "auto-update",
        title: "Update automatically",
        detail: "At start, asks GitHub for a newer version, downloads it and installs it.",
        section: ABOUT,
        level: Level::Short,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::Volume,
        key: "volume",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Number {
            least: 0.0,
            most: 200.0,
            step: 0.1,
            usual: 100.0,
            unit: Unit::Percent,
        },
    },
    Entry {
        id: Id::Shuffle,
        key: "shuffle",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::RepeatAll,
        key: "repeat-all",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Switch { usual: false },
    },
    Entry {
        id: Id::WindowWidth,
        key: "window-width",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Number {
            least: 0.0,
            most: 100_000.0,
            step: 1.0,
            usual: 0.0,
            unit: Unit::Percent,
        },
    },
    Entry {
        id: Id::WindowHeight,
        key: "window-height",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Number {
            least: 0.0,
            most: 100_000.0,
            step: 1.0,
            usual: 0.0,
            unit: Unit::Percent,
        },
    },
    Entry {
        id: Id::WindowLeft,
        key: "window-left",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Number {
            least: -100_000.0,
            most: 100_000.0,
            step: 1.0,
            usual: 0.0,
            unit: Unit::Percent,
        },
    },
    Entry {
        id: Id::WindowTop,
        key: "window-top",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Number {
            least: -100_000.0,
            most: 100_000.0,
            step: 1.0,
            usual: 0.0,
            unit: Unit::Percent,
        },
    },
    Entry {
        id: Id::WindowMaximised,
        key: "window-maximised",
        title: "",
        detail: "",
        section: "",
        level: Level::Hidden,
        kind: Kind::Switch { usual: false },
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Switch(bool),
    /// Which one of `Entry::options`.
    Choice(usize),
    /// In the unit of the setting.
    Number(f64),
}

impl Entry {
    pub fn of(id: Id) -> &'static Self {
        let entry = SETTINGS.iter().find(|entry| entry.id == id);
        entry.expect("every setting is in the list")
    }

    pub fn usual(&self) -> Value {
        match self.kind {
            Kind::Switch { usual } => Value::Switch(usual),
            Kind::Choice(_) | Kind::Language => Value::Choice(0),
            Kind::Number { usual, .. } => Value::Number(usual),
        }
    }

    /// What can be chosen: the name in the file, and that for the user.
    pub fn options(&self) -> Vec<(&'static str, &'static str)> {
        match self.kind {
            Kind::Choice(options) => options.to_vec(),
            Kind::Language => {
                let mut options = vec![("any", "Any")];
                options.extend(languages::all());
                options[1..].sort_by_key(|(_, name)| *name);
                options
            }
            Kind::Switch { .. } | Kind::Number { .. } => Vec::new(),
        }
    }

    /// Brings a number to the nearest step within the limits.
    fn number(&self, number: f64) -> Option<Value> {
        let Kind::Number {
            least, most, step, ..
        } = self.kind
        else {
            return None;
        };
        // Multiplying by the step would leave traces such as 2.3000000000000003.
        let per_unit = (1.0 / step).round().max(1.0);
        let steps = (number.clamp(least, most) / step).round();
        let number = match step < 1.0 {
            true => steps / per_unit,
            false => steps * step,
        };
        number.is_finite().then(|| Value::Number(number.max(least)))
    }

    /// Reads a value as a person writes it.
    pub fn parse(&self, text: &str) -> Option<Value> {
        let text = text.trim();
        match self.kind {
            Kind::Switch { .. } => match text {
                "on" | "true" => Some(Value::Switch(true)),
                "off" | "false" => Some(Value::Switch(false)),
                _ => None,
            },
            Kind::Choice(_) | Kind::Language => {
                let options = self.options();
                let chosen = options.iter().position(|(name, _)| *name == text);
                chosen.map(Value::Choice)
            }
            Kind::Number { .. } => self.number(text.parse().ok()?),
        }
    }

    fn read(&self, item: &Item) -> Option<Value> {
        match self.kind {
            Kind::Switch { .. } => item.as_bool().map(Value::Switch),
            Kind::Choice(_) | Kind::Language => self.parse(item.as_str()?),
            Kind::Number { .. } => {
                let whole = item.as_integer().map(|number| number as f64);
                self.number(item.as_float().or(whole)?)
            }
        }
    }

    fn write(&self, value: Value) -> Written {
        match value {
            Value::Switch(on) => on.into(),
            Value::Choice(chosen) => self.options()[chosen].0.into(),
            Value::Number(number) if number.fract() == 0.0 => (number as i64).into(),
            Value::Number(number) => number.into(),
        }
    }
}

/// Reads `name=value`.
pub fn from_text(text: &str) -> Option<(Id, Value)> {
    let (key, value) = text.split_once('=')?;
    let entry = find(key)?;
    Some((entry.id, entry.parse(value)?))
}

pub fn find(key: &str) -> Option<&'static Entry> {
    SETTINGS.iter().find(|entry| entry.key == key)
}

/// The value of every setting, in the order of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings([Value; SETTINGS.len()]);

impl Default for Settings {
    fn default() -> Self {
        Self(std::array::from_fn(|i| SETTINGS[i].usual()))
    }
}

impl Settings {
    fn at(id: Id) -> usize {
        let at = SETTINGS.iter().position(|entry| entry.id == id);
        at.expect("every setting is in the list")
    }

    pub fn get(&self, id: Id) -> Value {
        self.0[Self::at(id)]
    }

    /// Returns whether this changed anything. A number goes to its nearest step.
    pub fn set(&mut self, id: Id, value: Value) -> bool {
        let entry = Entry::of(id);
        let value = match (value, entry.usual()) {
            (Value::Number(number), Value::Number(_)) => entry.number(number),
            (Value::Switch(_), Value::Switch(_)) => Some(value),
            (Value::Choice(at), Value::Choice(_)) => (at < entry.options().len()).then_some(value),
            _ => None,
        };
        debug_assert!(value.is_some(), "{id:?} can't be that");
        let place = &mut self.0[Self::at(id)];
        value.is_some_and(|value| std::mem::replace(place, value) != value)
    }

    pub fn is_on(&self, id: Id) -> bool {
        self.get(id) == Value::Switch(true)
    }

    /// A number in the unit of the setting.
    pub fn number(&self, id: Id) -> f64 {
        match self.get(id) {
            Value::Number(number) => number,
            Value::Switch(_) | Value::Choice(_) => 0.0,
        }
    }

    /// A percentage as a part of the whole.
    pub fn part(&self, id: Id) -> f64 {
        self.number(id) / 100.0
    }

    /// The name of what is chosen, as in the file.
    fn choice(&self, id: Id) -> &'static str {
        match self.get(id) {
            Value::Choice(at) => Entry::of(id).options()[at].0,
            Value::Switch(_) | Value::Number(_) => "",
        }
    }

    /// The name of the language, if the user prefers one.
    pub fn language(&self, id: Id) -> Option<&'static str> {
        languages::name(self.choice(id))
    }

    /// Everything that is not as usual, such as `theme=dark, skip-time=10`.
    pub fn describe(&self) -> String {
        let all = SETTINGS.iter().map(|entry| (entry, self.get(entry.id)));
        let changed = all.filter(|(entry, value)| *value != entry.usual());
        let text = |(entry, value): (&Entry, Value)| {
            let value = match value {
                Value::Switch(true) => "on".into(),
                Value::Switch(false) => "off".into(),
                Value::Choice(at) => entry.options()[at].0.to_string(),
                Value::Number(number) => number.to_string(),
            };
            format!("{}={value}", entry.key)
        };
        changed.map(text).collect::<Vec<_>>().join(", ")
    }

    /// Whether the user wants a dark or a light interface, whatever the system does.
    pub fn dark(&self) -> Option<bool> {
        match self.choice(Id::Theme) {
            "dark" | "contrast" => Some(true),
            "light" => Some(false),
            _ => None,
        }
    }

    /// The language that the user chose, or nothing to follow the system.
    pub fn chosen_language(&self) -> Option<&'static str> {
        Some(self.choice(Id::Language)).filter(|code| *code != "system")
    }

    /// What the system wants, except where the user wants something else.
    pub fn look(&self, system: Look) -> Look {
        let contrast = system.contrast || self.choice(Id::Theme) == "contrast";
        Look {
            contrast,
            dark: contrast || self.dark().unwrap_or(system.dark),
            motion: system.motion && self.choice(Id::Motion) != "off",
            ..system
        }
    }

    /// Reads the settings file. Also returns the names of settings whose value makes no sense.
    /// They keep their usual one.
    pub fn read(text: &str) -> Result<(Self, Vec<&'static str>), String> {
        let document = parse(text)?;
        let (mut settings, mut wrong) = (Self::default(), Vec::new());
        for entry in SETTINGS {
            let Some(item) = document.get(entry.key) else {
                continue;
            };
            match entry.read(item) {
                Some(value) => {
                    settings.set(entry.id, value);
                }
                None => wrong.push(entry.key),
            }
        }
        Ok((settings, wrong))
    }

    /// Puts the values of these settings into the text of the file. The rest of it stays, with all
    /// comments and names that only another version knows.
    pub fn write(&self, ids: &[Id], text: &str) -> Result<String, String> {
        let mut document = parse(text)?;
        for id in ids {
            let (entry, value) = (Entry::of(*id), self.get(*id));
            let mut written = entry.write(value);
            match document.get_mut(entry.key).and_then(Item::as_value_mut) {
                Some(old) => {
                    // Comments at the end of the line belong to it.
                    *written.decor_mut() = old.decor().clone();
                    *old = written;
                }
                // What is not in the file is as usual.
                None if value == entry.usual() => {}
                None => document[entry.key] = Item::Value(written),
            }
        }
        let new = document.to_string();
        // Only a file that we begin explains itself. Another one belongs to its writer.
        Ok(
            match strip_mark(text).trim().is_empty() && !new.trim().is_empty() {
                true => format!(
                    "# {PRODUCT_NAME} reads this when it starts, and writes what you change in it.\n\n{new}"
                ),
                false => new,
            },
        )
    }
}
/// Some editors put this in front of a text.
fn strip_mark(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub(crate) fn parse(text: &str) -> Result<DocumentMut, String> {
    let document = strip_mark(text).parse::<DocumentMut>();
    // The whole message shows the line and points at the place. The user finds it with the number.
    document.map_err(|error| {
        let at = error.span().map_or(0, |span| span.start);
        let before = strip_mark(text).get(..at).unwrap_or_default();
        let line = before.matches('\n').count() + 1;
        format!("line {line} is not valid: {}", error.message().trim())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_complete() {
        let mut sections = Vec::new();
        for (i, entry) in SETTINGS.iter().enumerate() {
            assert_eq!(Entry::of(entry.id).key, entry.key);
            assert_eq!(find(entry.key).unwrap().id, entry.id);
            let is_hidden = entry.level == Level::Hidden;
            assert_eq!(entry.title.is_empty(), is_hidden, "{}", entry.key);
            assert_eq!(entry.detail.is_empty(), is_hidden, "{}", entry.key);
            if let Kind::Number { usual, .. } = entry.kind {
                assert_eq!(entry.number(usual), Some(Value::Number(usual)));
            }
            // What is written can be read.
            let written = Item::Value(entry.write(entry.usual()));
            assert_eq!(entry.read(&written), Some(entry.usual()), "{}", entry.key);
            if i == 0 || SETTINGS[i - 1].section != entry.section {
                assert!(!sections.contains(&entry.section), "{}", entry.section);
                sections.push(entry.section);
            }
        }
    }

    #[test]
    fn numbers_go_to_the_nearest_step() {
        let mut settings = Settings::default();
        for (id, wanted, found) in [
            (Id::HideAfter, 2.7, 2.5),
            (Id::HideAfter, 0.0, 1.0),
            (Id::SkipTime, 11.6, 12.0),
            (Id::SkipTime, 999.0, 60.0),
            (Id::SubtitleSize, 117.0, 120.0),
            (Id::Volume, 72.34, 72.3),
            (Id::Volume, -3.0, 0.0),
        ] {
            settings.set(id, Value::Number(wanted));
            assert_eq!(settings.number(id), found, "{id:?}");
        }
        let changed = "hide-after=1, skip-time=60, subtitle-size=120, volume=0";
        assert_eq!(settings.describe(), changed);
        assert!(!settings.set(Id::SkipTime, Value::Number(60.0)));
        assert!(settings.set(Id::SkipTime, Value::Number(59.0)));
        assert_eq!(settings.part(Id::SubtitleSize), 1.2);
    }

    #[test]
    fn reads_settings_from_text() {
        let theme = |at| Some((Id::Theme, Value::Choice(at)));
        assert_eq!(from_text("theme=light"), theme(1));
        assert_eq!(from_text("theme=system"), theme(0));
        let on = Some((Id::FullScreen, Value::Switch(true)));
        assert_eq!(from_text("full-screen=on"), on);
        assert_eq!(from_text("full-screen=true"), on);
        let skip = Some((Id::SkipTime, Value::Number(10.0)));
        assert_eq!(from_text("skip-time=10"), skip);
        for bad in [
            "",
            "theme",
            "theme=",
            "theme=pink",
            "colour=red",
            "skip-time=NaN",
            "skip-time=far",
            "full-screen=1",
        ] {
            assert_eq!(from_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn languages_have_names() {
        let mut settings = Settings::default();
        assert_eq!(settings.language(Id::SubtitleLanguage), None);
        let (id, value) = from_text("subtitle-language=de").unwrap();
        settings.set(id, value);
        assert_eq!(settings.language(Id::SubtitleLanguage), Some("German"));
        let options = Entry::of(id).options();
        assert!(options.len() > 40 && options[1..].is_sorted_by_key(|(_, name)| *name));
    }

    #[test]
    fn the_user_decides_before_the_system() {
        let system = Look {
            contrast: false,
            dark: true,
            accents: None,
            motion: true,
        };
        let mut settings = Settings::default();
        assert_eq!(settings.look(system), system);
        settings.set(Id::Theme, Value::Choice(1));
        settings.set(Id::Motion, Value::Choice(1));
        let look = settings.look(system);
        assert!(!look.dark && !look.motion);
        // Nothing here can bring back motion that the system doesn't want.
        settings.set(Id::Motion, Value::Choice(0));
        let calm = Look {
            contrast: false,
            motion: false,
            ..system
        };
        assert!(!settings.look(calm).motion);
    }

    #[test]
    fn reads_the_file() {
        let text = "\u{feff}# mine\r\ntheme = \"dark\"\r\nskip-time = 10\r\nhide-after = 4.0\r\n\
                    remember = false\r\nfuture = [1, 2]\r\n";
        let (settings, wrong) = Settings::read(text).unwrap();
        assert_eq!(wrong, [""; 0]);
        assert_eq!(settings.dark(), Some(true));
        assert_eq!(settings.number(Id::SkipTime), 10.0);
        assert_eq!(settings.number(Id::HideAfter), 4.0);
        assert!(!settings.is_on(Id::Remember));
        assert_eq!(Settings::read(""), Ok((Settings::default(), vec![])));

        // One wrong value doesn't spoil the others.
        let text = "theme = 3\nskip-time = \"far\"\nvolume = 40\nsubtitles = \"on\"";
        let (settings, wrong) = Settings::read(text).unwrap();
        assert_eq!(wrong, ["theme", "skip-time", "subtitles"]);
        assert_eq!(settings.number(Id::Volume), 40.0);
        assert_eq!(settings.number(Id::SkipTime), 5.0);

        let problem = Settings::read("theme = \"dark\"\nskip-time = = 3\n").unwrap_err();
        assert!(problem.starts_with("line 2 is not valid: "), "{problem}");
    }

    #[test]
    fn writes_only_what_changed() {
        let mut settings = Settings::default();
        settings.set(Id::SkipTime, Value::Number(10.0));
        settings.set(Id::HideAfter, Value::Number(3.5));
        settings.set(Id::Theme, Value::Choice(2));
        let old = "# mine\nskip-time = 7 # like at home\n\n# later\nfuture = 1\n[more]\na = 1\n";
        let ids = [Id::SkipTime, Id::HideAfter, Id::Remember];
        let new = settings.write(&ids, old).unwrap();
        assert!(new.starts_with("# mine\nskip-time = 10 # like at home\n\n# later\nfuture = 1\n"));
        assert!(new.contains("\nhide-after = 3.5\n") && new.ends_with("[more]\na = 1\n"));
        // Neither what is as usual nor what someone else must save.
        assert!(!new.contains("remember") && !new.contains("theme"), "{new}");
        let (read, wrong) = Settings::read(&new).unwrap();
        assert!(wrong.is_empty() && read.number(Id::HideAfter) == 3.5);

        // Back to the usual value, which is in the file now.
        settings.set(Id::SkipTime, Value::Number(5.0));
        let new = settings.write(&[Id::SkipTime], &new).unwrap();
        assert!(new.contains("skip-time = 5 # like at home"));

        // A new file explains itself, once.
        let new = settings.write(&[Id::Theme], "").unwrap();
        assert!(new.starts_with("# ") && new.ends_with("\n\ntheme = \"dark\"\n"));
        let again = settings.write(&[Id::HideAfter], &new).unwrap();
        assert_eq!(again.matches('#').count(), 1, "{again}");
        assert_eq!(settings.write(&[Id::Remember], ""), Ok(String::new()));

        assert!(settings.write(&[Id::Theme], "broken").is_err());
    }
}
