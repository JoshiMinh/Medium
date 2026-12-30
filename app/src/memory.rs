// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The settings file: read once at the start, and written a moment after something changed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use medium_core::commands::Keymap;
use medium_core::presets::{self, Preset};
use medium_core::settings::{Id, Settings};

use crate::files;
use crate::messages::warn;

/// How long to wait for further changes. Someone who holds a key or a slider makes many.
const PATIENCE: Duration = Duration::from_secs(1);

/// Nobody writes that much by hand. Something else must be in the file.
const MOST_BYTES: u64 = 1 << 20;

#[derive(Default)]
pub struct Memory {
    /// Without one, everything is forgotten.
    file: Option<PathBuf>,
    /// What must be written.
    changed: Vec<Id>,
    /// The commands whose keys must be written.
    keys: Vec<&'static str>,
    /// The presets that must be written, or removed, by name.
    presets: Vec<(String, Option<Preset>)>,
    due: Option<Instant>,
    /// The user knows that nothing can be written.
    has_complained: bool,
}

impl Memory {
    /// Also returns the settings, and what is wrong with the file.
    pub fn open(file: Option<PathBuf>) -> (Self, Settings, Keymap, Option<String>) {
        let result = match &file {
            Some(file) => {
                read(file).and_then(|text| Ok((Settings::read(&text)?, Keymap::read(&text)?)))
            }
            None => Ok(Default::default()),
        };
        let memory = Self {
            file,
            ..Self::default()
        };
        match result {
            Ok(((settings, mut wrong), (keymap, wrong_keys))) => {
                let wrong_keys = wrong_keys.iter().map(String::as_str);
                wrong.extend(wrong_keys.clone().map(|_| "shortcuts").take(1));
                let problem = (!wrong.is_empty())
                    .then(|| format!("the settings have wrong values: {}", wrong.join(", ")));
                (memory, settings, keymap, problem)
            }
            Err(problem) => {
                let problem = format!("the settings can't be read: {problem}");
                (
                    memory,
                    Settings::default(),
                    Keymap::default(),
                    Some(problem),
                )
            }
        }
    }

    /// This setting has a new value.
    pub fn note(&mut self, id: Id) {
        if self.file.is_some() {
            if !self.changed.contains(&id) {
                self.changed.push(id);
            }
            self.due = Some(Instant::now() + PATIENCE);
        }
    }

    /// The keys of these commands changed.
    pub fn note_keys(&mut self, names: &[&'static str]) {
        if self.file.is_some() {
            for name in names {
                if !self.keys.contains(name) {
                    self.keys.push(name);
                }
            }
            self.due = Some(Instant::now() + PATIENCE);
        }
    }

    /// The presets that the file holds.
    pub fn presets(&self) -> Vec<Preset> {
        let text = self.file.as_ref().and_then(|file| read(file).ok());
        text.map_or_else(Vec::new, |text| presets::read(&text))
    }

    /// The preset of this name changed, or is gone.
    pub fn note_preset(&mut self, name: &str, preset: Option<Preset>) {
        if self.file.is_some() {
            self.presets.retain(|(other, _)| other != name);
            self.presets.push((name.into(), preset));
            self.due = Some(Instant::now() + PATIENCE);
        }
    }

    /// When to call `save`.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Writes what changed. Returns why that is impossible, but only the first time.
    pub fn save(&mut self, settings: &Settings, keymap: &Keymap) -> Option<String> {
        self.due = None;
        let has_news =
            !self.changed.is_empty() || !self.keys.is_empty() || !self.presets.is_empty();
        let file = self.file.as_ref().filter(|_| has_news)?;
        let changed = (&self.changed[..], &self.keys[..], &self.presets[..]);
        match write(file, changed, settings, keymap) {
            Ok(()) => {
                self.changed.clear();
                self.keys.clear();
                self.presets.clear();
                None
            }
            Err(problem) => {
                let problem = format!("the settings can't be saved: {problem}");
                warn(&problem);
                let is_new = !std::mem::replace(&mut self.has_complained, true);
                is_new.then_some(problem)
            }
        }
    }
}

fn read(file: &Path) -> Result<String, String> {
    String::from_utf8(files::read(file, MOST_BYTES)?).map_err(|_| "the file is not text".into())
}

/// What changed: settings, keys of commands and presets.
type Changed<'a> = (&'a [Id], &'a [&'a str], &'a [(String, Option<Preset>)]);

/// Reads the file again, because another window or the user may have changed it meanwhile.
fn write(
    file: &Path,
    (changed, keys, presets): Changed,
    settings: &Settings,
    keymap: &Keymap,
) -> Result<(), String> {
    let old = read(file)?;
    let mut new = settings.write(changed, &old)?;
    if !keys.is_empty() {
        new = keymap.write(keys, &new)?;
    }
    for (name, preset) in presets {
        new = presets::write(name, preset.as_ref(), &new)?;
    }
    if new == old {
        return Ok(());
    }
    files::replace(file, new.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use medium_core::settings::Value;
    use std::fs;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("medium-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn remembers_what_changed() {
        let folder = folder("memory");
        let file = folder.join("new folder").join("settings.toml");
        let open = || Memory::open(Some(file.clone()));
        let (mut memory, mut settings, _, problem) = open();
        assert_eq!((settings, problem), (Settings::default(), None));
        assert!(memory.due().is_none() && memory.save(&settings, &Keymap::default()).is_none());
        assert!(!file.exists(), "nothing changed");

        settings.set(Id::SkipTime, Value::Number(10.0));
        memory.note(Id::SkipTime);
        assert!(memory.due().is_some());
        // Another window saves something else in between.
        let (mut other, mut others, _, _) = open();
        others.set(Id::FullScreen, Value::Switch(true));
        other.note(Id::FullScreen);
        assert_eq!(other.save(&others, &Keymap::default()), None);
        assert_eq!(memory.save(&settings, &Keymap::default()), None);
        assert!(memory.due().is_none());

        let (_, found, _, _) = open();
        assert!(found.is_on(Id::FullScreen) && found.number(Id::SkipTime) == 10.0);
        let files = fs::read_dir(file.parent().unwrap()).unwrap();
        assert_eq!(files.count(), 1, "nothing else stays behind");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_preset_is_there_after_a_restart() {
        let folder = folder("presets");
        let file = folder.join("settings.toml");
        let preset = Preset {
            name: "Small".into(),
            kind: medium_core::formats::Kind::Audio,
            format: "mp3".into(),
            quality: Some(30),
            largest: None,
            pattern: "{name}".into(),
            folder: None,
        };
        let (mut memory, settings, keymap, _) = Memory::open(Some(file.clone()));
        memory.note_preset("Small", Some(preset.clone()));
        assert_eq!(memory.save(&settings, &keymap), None);
        let (memory, ..) = Memory::open(Some(file));
        assert_eq!(memory.presets(), [preset]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn never_overwrites_what_it_does_not_understand() {
        let folder = folder("broken-memory");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings.toml");
        fs::write(&file, "theme = dark").unwrap();
        let (mut memory, mut settings, _, problem) = Memory::open(Some(file.clone()));
        assert!(problem.unwrap().contains("line 1 is not valid"));
        settings.set(Id::SkipTime, Value::Number(10.0));
        memory.note(Id::SkipTime);
        assert!(memory.save(&settings, &Keymap::default()).is_some());
        memory.note(Id::SkipTime);
        assert_eq!(
            memory.save(&settings, &Keymap::default()),
            None,
            "the user knows"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "theme = dark");
        // The user repairs it while the program runs.
        fs::write(&file, "theme = \"dark\"").unwrap();
        memory.note(Id::SkipTime);
        assert_eq!(memory.save(&settings, &Keymap::default()), None);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("theme = \"dark\"") && text.contains("skip-time = 10"));
        fs::remove_dir_all(folder).unwrap();
    }
}
