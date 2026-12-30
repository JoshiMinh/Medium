// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The rows of the command palette.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use medium_core::commands::{self, Keymap};
use medium_core::formats::Kind;
use medium_core::i18n::tr;
use slint::{ModelRc, VecModel};

use crate::generated::{Found, Main};

/// More recent files than this would push the commands away.
const MOST_FILES: usize = 5;

/// What opened the palette holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette {
    /// What was opened before, the latest first.
    pub files: Arc<[(PathBuf, Kind)]>,
}

#[derive(Default)]
pub struct Shown(RefCell<Option<(Palette, String)>>);

impl Shown {
    pub fn show(&self, main: &Main, palette: Option<&Palette>, keymap: &Keymap, primary_key: &str) {
        let mut shown = self.0.borrow_mut();
        let Some(palette) = palette else {
            *shown = None;
            main.set_searching(false);
            return;
        };
        if shown.is_none() {
            // It has just opened.
            main.set_palette_search("".into());
            main.set_palette_selected(0);
        }
        let wanted = (palette.clone(), String::from(main.get_palette_search()));
        if shown.as_ref() != Some(&wanted) {
            let rows = rows(palette, &wanted.1, keymap, primary_key);
            // A file may have been removed from the list.
            let last = rows.len().saturating_sub(1) as i32;
            main.set_palette_selected(main.get_palette_selected().min(last));
            main.set_found(ModelRc::from(Rc::new(VecModel::from(rows))));
            *shown = Some(wanted);
        }
        main.set_searching(true);
    }
}

fn rows(palette: &Palette, search: &str, keymap: &Keymap, primary_key: &str) -> Vec<Found> {
    let mut names = commands::search(search);
    // The names that are shown count too.
    let translated = commands::search("")
        .into_iter()
        .filter(|name| commands::has_words(tr(name), search) && !names.contains(name));
    let translated: Vec<_> = translated.collect();
    names.extend(translated);
    let mut rows: Vec<Found> = names
        .into_iter()
        .map(|name| Found {
            title: tr(name).into(),
            keys: keymap.shortcut(name, primary_key).into(),
            command: name.into(),
            section: "".into(),
            icon: icon(name).into(),
            forget: "".into(),
        })
        .collect();
    if let Some(first) = rows.first_mut() {
        first.section = tr("Commands").into();
    }
    let mut section = tr("Recent files");
    let files = palette.files.iter().filter_map(|(path, kind)| {
        let name = path.file_name()?.to_string_lossy();
        commands::has_words(&name, search).then(|| Found {
            title: name.as_ref().into(),
            keys: "".into(),
            command: format!("Open={}", path.display()).into(),
            forget: format!("Forget={}", path.display()).into(),
            section: std::mem::take(&mut section).into(),
            icon: match kind {
                Kind::Video => "video",
                Kind::Audio => "music",
                _ => "picture",
            }
            .into(),
        })
    });
    let files: Vec<Found> = files.take(MOST_FILES).collect();
    // With nothing typed, the list of commands is long, so the files come first.
    match search.trim().is_empty() {
        true => files.into_iter().chain(rows).collect(),
        false => rows.into_iter().chain(files).collect(),
    }
}

/// The picture beside a command. The interface knows these names.
pub fn icon(name: &str) -> &'static str {
    let has = |word: &str| name.to_lowercase().contains(word);
    match () {
        () if name == "Start page" => "back",
        () if name.starts_with("Previous") || name == "Back" => "previous",
        () if name.starts_with("Next") || name == "Forward" => "next",
        () if has("subtitle") || has("lyrics") => "subtitles",
        () if has("open") || has("add to") => "open",
        () if has("sound") || has("mute") || has("louder") || has("quieter") => "sound",
        () if has("night") => "sound",
        () if has("screen") || has("fit") || has("maximise") => "screen",
        () if has("zoom") || has("full size") => "zoom",
        () if has("rotate") || has("look") => "turn",
        () if has("delete") || has("clear") => "trash",
        () if has("private") => "private",
        () if has("undo") => "undo",
        () if has("shuffle") => "shuffle",
        () if has("repeat") => "repeat",
        () if has("edit") || has("rename") => "edit",
        () if has("convert") || has("move") => "convert",
        () if has("settings") => "settings",
        () if has("play") || has("slideshow") => "play",
        () => "",
    }
}
