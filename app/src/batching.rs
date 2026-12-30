// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The page that converts many files: which files, what becomes of them, and the presets that
//! keep such choices. One batch holds one kind, so that one set of choices fits all of it.

use std::path::{Path, PathBuf};

use medium_core::formats::{self, Kind};
use medium_core::i18n::{tr, trf};
use medium_core::naming;
use medium_core::presets::{self, Preset};
use medium_edit::USUAL_QUALITY;
use medium_media::Encoding;
use medium_platform::{Place, choose_files, choose_folder};
use medium_ui::{Edit, Editor};

use crate::converting::{Job, Naming};
use crate::{App, Event};

/// The formats that have a quality to choose.
const HAVE_QUALITY: [&str; 6] = ["jpg", "mp4", "webm", "mkv", "mp3", "opus"];

/// The usual quality of video and sound.
const USUAL: u8 = 50;

/// How much one press changes the quality.
const STEP: i32 = 5;

pub struct Batch {
    files: Vec<PathBuf>,
    /// Of the files, or of a preset that was picked before there were any.
    kind: Option<Kind>,
    format: usize,
    quality: Option<u8>,
    /// 0 for the original size, or one more than the place in `presets::sizes`.
    size: usize,
    pattern: String,
    folder: Option<PathBuf>,
    /// What the field for the name of a preset holds.
    name: String,
    /// The preset that was picked or saved last.
    preset: Option<String>,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            kind: None,
            format: 0,
            quality: None,
            size: 0,
            pattern: "{name}".into(),
            folder: None,
            name: String::new(),
            preset: None,
        }
    }
}

/// The kind that most of these files are.
fn most_common(files: &[PathBuf]) -> Option<Kind> {
    let kinds = [Kind::Picture, Kind::Video, Kind::Audio];
    let count = |kind| {
        let files = files.iter();
        files.filter(|f| formats::kind_of(f) == Some(kind)).count()
    };
    let most = kinds.into_iter().rev().max_by_key(|kind| count(*kind))?;
    (count(most) > 0).then_some(most)
}

/// The files of a folder that can be converted, by name. Folders inside it are left alone.
pub fn listed(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| formats::kind_of(path).is_some())
        .collect();
    found.sort();
    found
}

impl Batch {
    /// Takes the files of the batch's kind, and returns how many were of another.
    fn add(&mut self, new: Vec<PathBuf>) -> usize {
        if self.files.is_empty() {
            let kind = most_common(&new);
            if kind.is_some() && kind != self.kind {
                (self.kind, self.format, self.quality, self.size) = (kind, 0, None, 0);
                self.preset = None;
            }
        }
        let mut left_out = 0;
        for file in new {
            if self.kind.is_none() || formats::kind_of(&file) != self.kind {
                left_out += 1;
            } else if !self.files.contains(&file) {
                self.files.push(file);
            }
        }
        left_out
    }

    fn format(&self) -> Option<&'static str> {
        presets::formats(self.kind?).get(self.format).copied()
    }

    fn has_quality(&self) -> bool {
        self.format().is_some_and(|f| HAVE_QUALITY.contains(&f))
    }

    /// The sizes to choose from. A GIF and a sound have none.
    fn sizes(&self) -> &'static [u32] {
        match (self.kind, self.format()) {
            (Some(Kind::Picture), _) => presets::sizes(Kind::Picture),
            (Some(Kind::Video), Some("mp4" | "webm" | "mkv")) => presets::sizes(Kind::Video),
            _ => &[],
        }
    }

    fn largest(&self) -> Option<u32> {
        let place = self.size.checked_sub(1)?;
        self.sizes().get(place).copied()
    }

    fn change_quality(&mut self, by: i32) {
        let usual = match self.kind {
            Some(Kind::Picture) => USUAL_QUALITY,
            _ => USUAL,
        };
        let now = i32::from(self.quality.unwrap_or(usual));
        self.quality = u8::try_from((now + by.signum() * STEP).clamp(STEP, 100)).ok();
    }

    /// The presets that fit: all while there are no files.
    fn fitting<'a>(&'a self, all: &'a [Preset]) -> impl Iterator<Item = &'a Preset> {
        all.iter()
            .filter(|preset| self.files.is_empty() || Some(preset.kind) == self.kind)
    }

    fn apply(&mut self, preset: &Preset) {
        self.kind = Some(preset.kind);
        let formats = presets::formats(preset.kind);
        self.format = formats
            .iter()
            .position(|f| *f == preset.format)
            .unwrap_or(0);
        self.quality = preset.quality;
        let sizes = presets::sizes(preset.kind);
        let size = preset
            .largest
            .and_then(|side| sizes.iter().position(|s| *s == side));
        self.size = size.map_or(0, |place| place + 1);
        self.pattern = preset.pattern.clone();
        self.folder = preset.folder.as_ref().map(PathBuf::from);
        self.name = preset.name.clone();
        self.preset = Some(preset.name.clone());
    }

    /// The choices as they are now, under the typed name.
    fn to_preset(&self) -> Option<Preset> {
        let name = self.name.trim();
        let folder = self.folder.as_ref();
        (!name.is_empty()).then_some(())?;
        Some(Preset {
            name: name.into(),
            kind: self.kind?,
            format: self.format()?.into(),
            quality: self.quality.filter(|_| self.has_quality()),
            largest: self.largest(),
            pattern: self.pattern.clone(),
            folder: folder.map(|f| f.to_string_lossy().into_owned()),
        })
    }

    /// One job for each file, or why there can be none.
    fn jobs(&self) -> Result<Vec<Job>, &'static str> {
        let (Some(format), false) = (self.format(), self.files.is_empty()) else {
            return Err("Add files to convert");
        };
        naming::check_pattern(&self.pattern)?;
        let encoding = Encoding {
            quality: self.quality.filter(|_| self.has_quality()),
            largest: self.largest(),
        };
        let count = self.files.len();
        let files = self.files.iter().enumerate();
        let jobs = files.map(|(place, input)| Job {
            input: input.clone(),
            format,
            from: None,
            to: None,
            encoding,
            naming: Some(Naming {
                folder: self.folder.clone(),
                stem: naming::from_pattern(&self.pattern, input, place + 1, count),
            }),
            picture: self.kind == Some(Kind::Picture),
        });
        Ok(jobs.collect())
    }

    /// Fills in what the page shows.
    pub fn show(&self, all: &[Preset], view: &mut Editor) {
        view.files = self
            .files
            .iter()
            .map(|file| {
                let name = file.file_name().unwrap_or_default();
                name.to_string_lossy().into_owned()
            })
            .collect();
        view.info = trf("{} files", &[&self.files.len()]);
        let formats = self.kind.map_or(&[][..], presets::formats);
        view.formats = formats.iter().map(|f| f.to_uppercase()).collect();
        view.format = self.format;
        let unit = match self.kind {
            Some(Kind::Picture) => " px",
            _ => "p",
        };
        view.sizes = match self.sizes() {
            [] => Vec::new(),
            sizes => std::iter::once(tr("Original").to_string())
                .chain(sizes.iter().map(|side| format!("{side}{unit}")))
                .collect(),
        };
        view.choice = self.size;
        view.quality_text = match (self.has_quality(), self.quality) {
            (false, _) => String::new(),
            (true, None) => tr("Usual quality").into(),
            (true, Some(quality)) => trf("Quality {}", &[&quality]),
        };
        view.first = self.pattern.clone();
        view.second = self.name.clone();
        view.folder = match &self.folder {
            Some(folder) => folder.display().to_string(),
            None => tr("Beside the originals").into(),
        };
        view.presets = self.fitting(all).map(|p| p.name.clone()).collect();
        view.preset = self
            .fitting(all)
            .position(|p| Some(&p.name) == self.preset.as_ref());
    }
}

impl App {
    /// Opens the page for many files, with one already there if it is given.
    pub fn open_batch(&mut self, first: Option<PathBuf>) {
        if self.are_settings_open() {
            return;
        }
        // The next file would open by itself at the end, which closes the page.
        self.stage.set_paused(true);
        let mut batch = Batch::default();
        if let Some(first) = first {
            batch.add(vec![first]);
        }
        let queue = self.converter.view();
        self.panels.open_batch(batch, queue);
        self.show_batch();
    }

    fn show_batch(&mut self) {
        if let Some((batch, view)) = self.panels.batch_view() {
            batch.show(&self.presets, view);
        }
    }

    /// Adds files, or the files of a folder, to the open page.
    pub fn drop_into_batch(&mut self, path: PathBuf) {
        if !path.is_dir() {
            return self.add_batch_files(vec![path]);
        }
        let events = self.events.clone();
        std::thread::spawn(move || {
            let _ = events.send_event(Event::Picked(Some(listed(&path))));
        });
    }

    pub fn add_batch_files(&mut self, files: Vec<PathBuf>) {
        let Some((batch, view)) = self.panels.batch_view() else {
            return;
        };
        let (found, left_out) = (!files.is_empty(), batch.add(files));
        view.note = match (found, left_out) {
            (false, _) => tr("There is nothing to convert there").into(),
            (true, 0) => String::new(),
            (true, _) => trf("{} files of another kind were left out", &[&left_out]),
        };
        self.show_batch();
    }

    pub fn set_output_folder(&mut self, folder: PathBuf) {
        if let Some((batch, _)) = self.panels.batch_view() {
            batch.folder = Some(folder);
            self.show_batch();
        }
    }

    /// Opens a dialog of the system for files to add, or for their folder.
    fn pick_batch(&mut self, whole_folder: bool) {
        let Some(window) = &self.window else {
            return;
        };
        if self.choosing || self.options.place == Place::Background {
            return;
        }
        self.choosing = true;
        let events = self.events.clone();
        if whole_folder {
            return choose_folder(window, move |folder| {
                let files = folder.map(|folder| listed(&folder));
                let _ = events.send_event(Event::Picked(files));
            });
        }
        let filters = [
            (tr("Pictures"), Some(Kind::Picture)),
            (tr("Video"), Some(Kind::Video)),
            (tr("Music"), Some(Kind::Audio)),
        ];
        let mut all = vec![(
            tr("All files to convert").to_string(),
            formats::extensions(None),
        )];
        all.extend(filters.map(|(name, kind)| (name.to_string(), formats::extensions(kind))));
        choose_files(window, &all, move |files| {
            let files = (!files.is_empty()).then_some(files);
            let _ = events.send_event(Event::Picked(files));
        });
    }

    fn pick_output_folder(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        if self.choosing || self.options.place == Place::Background {
            return;
        }
        self.choosing = true;
        let events = self.events.clone();
        choose_folder(window, move |folder| {
            let _ = events.send_event(Event::OutputFolder(folder));
        });
    }

    pub fn batch_edit(&mut self, edit: Edit) {
        match edit {
            Edit::AddFiles => return self.pick_batch(false),
            Edit::AddFolder => return self.pick_batch(true),
            Edit::ChooseFolder => return self.pick_output_folder(),
            _ => {}
        }
        let Some((batch, view)) = self.panels.batch_view() else {
            return;
        };
        view.note.clear();
        let mut jobs = Vec::new();
        match edit {
            Edit::RemoveFile(place) if place < batch.files.len() => {
                batch.files.remove(place);
            }
            Edit::ClearFiles => batch.files.clear(),
            Edit::Format(format) => batch.format = format,
            Edit::Size(size) => batch.size = size,
            Edit::Quality(by) => batch.change_quality(by),
            Edit::UsualQuality => batch.quality = None,
            Edit::Beside => batch.folder = None,
            Edit::First(text) => batch.pattern = text,
            Edit::Second(text) => batch.name = text,
            Edit::Preset(place) => {
                let preset = batch.fitting(&self.presets).nth(place).cloned();
                if let Some(preset) = preset {
                    batch.apply(&preset);
                }
            }
            Edit::SavePreset => match batch.to_preset() {
                Some(preset) => {
                    batch.preset = Some(preset.name.clone());
                    self.memory.note_preset(&preset.name, Some(preset.clone()));
                    match self.presets.iter_mut().find(|p| p.name == preset.name) {
                        Some(old) => *old = preset,
                        None => self.presets.push(preset),
                    }
                }
                None => view.note = tr("Add files and type a name for the preset").into(),
            },
            Edit::RenamePreset => {
                let new = batch.name.trim().to_string();
                let old = batch.preset.clone();
                let taken = self.presets.iter().any(|p| p.name == new);
                let place = self
                    .presets
                    .iter()
                    .position(|p| Some(&p.name) == old.as_ref());
                match (place, old) {
                    (Some(place), Some(old)) if !new.is_empty() && !taken => {
                        self.presets[place].name = new.clone();
                        self.memory.note_preset(&old, None);
                        let preset = self.presets[place].clone();
                        self.memory.note_preset(&new, Some(preset));
                        batch.preset = Some(new);
                    }
                    _ => view.note = tr("Pick a preset and type a name that is free").into(),
                }
            }
            Edit::RemovePreset => {
                if let Some(name) = batch.preset.take() {
                    self.presets.retain(|p| p.name != name);
                    self.memory.note_preset(&name, None);
                }
            }
            Edit::Go => match batch.jobs() {
                Ok(all) => {
                    jobs = all;
                    // They are in the queue now, and pressing again must not add them twice.
                    batch.files.clear();
                }
                Err(problem) => view.note = tr(problem).into(),
            },
            _ => {}
        }
        if !jobs.is_empty() {
            self.add_conversions(jobs);
        }
        self.show_batch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_batch_holds_one_kind() {
        let mut batch = Batch::default();
        let left_out = batch.add(paths(&["a.mp3", "b.png", "c.jpg", "d.txt", "b.png"]));
        assert_eq!(left_out, 2);
        assert_eq!(batch.files, paths(&["b.png", "c.jpg"]));
        assert_eq!(batch.add(paths(&["e.mp4"])), 1);
        batch.files.clear();
        assert_eq!(batch.add(paths(&["e.mp4"])), 0);
        assert_eq!(batch.kind, Some(Kind::Video));
    }

    #[test]
    fn each_file_gets_a_job_as_the_preset_says() {
        let mut batch = Batch::default();
        assert!(batch.jobs().is_err());
        batch.apply(&Preset {
            name: "Small".into(),
            kind: Kind::Picture,
            format: "webp".into(),
            quality: None,
            largest: Some(1280),
            pattern: "{name}-{n}".into(),
            folder: Some("out".into()),
        });
        batch.add(paths(&["a.png", "b.png"]));
        let jobs = batch.jobs().unwrap();
        assert_eq!(jobs.len(), 2);
        assert!(jobs[1].picture && jobs[1].format == "webp");
        assert_eq!(jobs[1].encoding.largest, Some(1280));
        let naming = jobs[1].naming.as_ref().unwrap();
        assert_eq!(naming.stem, "b-2");
        assert_eq!(naming.folder, Some("out".into()));
        assert_eq!(batch.to_preset().unwrap().largest, Some(1280));
    }
}
