// Copyright © 2026 StackBase Inc. All rights reserved.

//! The settings file: read once at the start, and written a moment after something changed.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use medium_core::settings::{Id, Settings};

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
    due: Option<Instant>,
    /// The user knows that nothing can be written.
    has_complained: bool,
}

impl Memory {
    /// Also returns the settings, and what is wrong with the file.
    pub fn open(file: Option<PathBuf>) -> (Self, Settings, Option<String>) {
        let result = match &file {
            Some(file) => read(file).and_then(|text| Settings::read(&text)),
            None => Ok(Default::default()),
        };
        let memory = Self {
            file,
            ..Self::default()
        };
        match result {
            Ok((settings, wrong)) => {
                let problem = (!wrong.is_empty())
                    .then(|| format!("the settings have wrong values: {}", wrong.join(", ")));
                (memory, settings, problem)
            }
            Err(problem) => {
                let problem = format!("the settings can't be read: {problem}");
                (memory, Settings::default(), Some(problem))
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

    /// When to call `save`.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Writes what changed. Returns why that is impossible, but only the first time.
    pub fn save(&mut self, settings: &Settings) -> Option<String> {
        self.due = None;
        let file = self.file.as_ref().filter(|_| !self.changed.is_empty())?;
        match write(file, &self.changed, settings) {
            Ok(()) => {
                self.changed.clear();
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

/// A missing file is an empty one.
fn read(file: &Path) -> Result<String, String> {
    match fs::metadata(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(String::new()),
        Ok(about) if about.len() > MOST_BYTES => return Err("the file is too large".into()),
        _ => {}
    }
    fs::read_to_string(file).map_err(|e| e.to_string())
}

/// Reads the file again, because another window or the user may have changed it meanwhile.
fn write(file: &Path, changed: &[Id], settings: &Settings) -> Result<(), String> {
    let old = read(file)?;
    let new = settings.write(changed, &old)?;
    if new == old {
        return Ok(());
    }
    // If it is only a link, what it leads to must change.
    let file = fs::canonicalize(file).unwrap_or_else(|_| file.into());
    let folder = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    // First beside it, so that a crash or a full disk never leaves half a file.
    let beside = file.with_extension(format!("{}.new", std::process::id()));
    let result = fs::write(&beside, new).and_then(|()| fs::rename(&beside, &file));
    result.map_err(|error| {
        let _ = fs::remove_file(&beside);
        error.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use medium_core::settings::Value;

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
        let (mut memory, mut settings, problem) = open();
        assert_eq!((settings, problem), (Settings::default(), None));
        assert!(memory.due().is_none() && memory.save(&settings).is_none());
        assert!(!file.exists(), "nothing changed");

        settings.set(Id::SkipTime, Value::Number(10.0));
        memory.note(Id::SkipTime);
        assert!(memory.due().is_some());
        // Another window saves something else in between.
        let (mut other, mut others, _) = open();
        others.set(Id::FullScreen, Value::Switch(true));
        other.note(Id::FullScreen);
        assert_eq!(other.save(&others), None);
        assert_eq!(memory.save(&settings), None);
        assert!(memory.due().is_none());

        let (_, found, _) = open();
        assert!(found.is_on(Id::FullScreen) && found.number(Id::SkipTime) == 10.0);
        let files = fs::read_dir(file.parent().unwrap()).unwrap();
        assert_eq!(files.count(), 1, "nothing else stays behind");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn never_overwrites_what_it_does_not_understand() {
        let folder = folder("broken-memory");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings.toml");
        fs::write(&file, "theme = dark").unwrap();
        let (mut memory, mut settings, problem) = Memory::open(Some(file.clone()));
        assert!(problem.unwrap().contains("line 1 is not valid"));
        settings.set(Id::SkipTime, Value::Number(10.0));
        memory.note(Id::SkipTime);
        assert!(memory.save(&settings).is_some());
        memory.note(Id::SkipTime);
        assert_eq!(memory.save(&settings), None, "the user knows");
        assert_eq!(fs::read_to_string(&file).unwrap(), "theme = dark");
        // The user repairs it while the program runs.
        fs::write(&file, "theme = \"dark\"").unwrap();
        memory.note(Id::SkipTime);
        assert_eq!(memory.save(&settings), None);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("theme = \"dark\"") && text.contains("skip-time = 10"));
        fs::remove_dir_all(folder).unwrap();
    }
}
