// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The choices for converting many files, saved under names. They are tables of the settings file,
//! each under `[[presets]]`.

use toml_edit::{ArrayOfTables, Item, Table, value};

use crate::formats::Kind;
use crate::settings;

const TABLES: &str = "presets";

/// The extensions that files of a kind can be converted to, the usual one first.
pub fn formats(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Picture => &["jpg", "png", "webp", "tiff", "bmp"],
        Kind::Video => &["mp4", "webm", "mkv", "gif", "mp3", "opus", "flac", "wav"],
        Kind::Audio => &["mp3", "opus", "flac", "wav"],
    }
}

/// The largest sizes to choose from: the longer side of a picture, the height of a video.
pub fn sizes(kind: Kind) -> &'static [u32] {
    match kind {
        Kind::Picture => &[2560, 1920, 1280],
        Kind::Video => &[1080, 720, 480],
        Kind::Audio => &[],
    }
}

/// The kind as the file writes it.
const KINDS: [(Kind, &str); 3] = [
    (Kind::Picture, "picture"),
    (Kind::Video, "video"),
    (Kind::Audio, "sound"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub kind: Kind,
    pub format: String,
    /// From 1 to 100. Without one, the usual.
    pub quality: Option<u8>,
    pub largest: Option<u32>,
    /// How the new files are named, such as `{name}`.
    pub pattern: String,
    /// Where they go. Without one, beside the originals.
    pub folder: Option<String>,
}

impl Preset {
    fn from_table(table: &Table) -> Option<Self> {
        let text = |key| table.get(key).and_then(Item::as_str);
        let number = |key| match table.get(key) {
            None => Some(None),
            Some(item) => item.as_integer().map(Some),
        };
        let name = text("name")?.trim();
        let kind = text("kind")?;
        let kind = KINDS.iter().find(|(_, written)| *written == kind)?.0;
        let format = text("format")?;
        let quality = match number("quality")? {
            Some(q) => Some(u8::try_from(q).ok().filter(|q| (1..=100).contains(q))?),
            None => None,
        };
        let largest = match number("largest")? {
            Some(side) => Some(
                u32::try_from(side)
                    .ok()
                    .filter(|s| sizes(kind).contains(s))?,
            ),
            None => None,
        };
        (!name.is_empty() && formats(kind).contains(&format)).then(|| Self {
            name: name.into(),
            kind,
            format: format.into(),
            quality,
            largest,
            pattern: text("pattern").unwrap_or("{name}").into(),
            folder: text("folder").map(String::from),
        })
    }

    fn table(&self) -> Table {
        let mut table = Table::new();
        table["name"] = value(&self.name);
        let kind = KINDS.iter().find(|(kind, _)| *kind == self.kind);
        table["kind"] = value(kind.map_or("", |(_, written)| *written));
        table["format"] = value(&self.format);
        if let Some(quality) = self.quality {
            table["quality"] = value(i64::from(quality));
        }
        if let Some(largest) = self.largest {
            table["largest"] = value(i64::from(largest));
        }
        table["pattern"] = value(&self.pattern);
        if let Some(folder) = &self.folder {
            table["folder"] = value(folder);
        }
        table
    }
}

/// The presets of the settings file. One that makes no sense is skipped, and of two with one name
/// the first counts.
pub fn read(text: &str) -> Vec<Preset> {
    let Ok(document) = settings::parse(text) else {
        return Vec::new();
    };
    let tables = document.get(TABLES).and_then(Item::as_array_of_tables);
    let mut found: Vec<Preset> = Vec::new();
    for preset in tables.into_iter().flatten().filter_map(Preset::from_table) {
        if found.iter().all(|other| other.name != preset.name) {
            found.push(preset);
        }
    }
    found
}

/// Puts the preset of this name into the text of the settings file, or takes it out. All else
/// stays, also entries that make no sense to this version.
pub fn write(name: &str, preset: Option<&Preset>, text: &str) -> Result<String, String> {
    let mut document = settings::parse(text)?;
    let tables = document
        .entry(TABLES)
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or("presets is not a list of tables")?;
    let is_named = |table: &Table| table.get("name").and_then(Item::as_str) == Some(name);
    let place = tables.iter().position(is_named);
    match (place, preset) {
        (Some(place), Some(preset)) => {
            if let Some(table) = tables.get_mut(place) {
                // What another version wrote there stays.
                for key in ["quality", "largest", "folder"] {
                    table.remove(key);
                }
                for (key, item) in preset.table().iter() {
                    table.insert(key, item.clone());
                }
            }
        }
        (Some(place), None) => {
            tables.remove(place);
        }
        (None, Some(preset)) => tables.push(preset.table()),
        (None, None) => {}
    }
    Ok(document.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(name: &str) -> Preset {
        Preset {
            name: name.into(),
            kind: Kind::Video,
            format: "mp4".into(),
            quality: Some(40),
            largest: Some(720),
            pattern: "{name} small".into(),
            folder: None,
        }
    }

    #[test]
    fn presets_are_written_read_and_removed() {
        let old = "# mine\ntheme = \"dark\"\n";
        let text = write("Small", Some(&preset("Small")), old).unwrap();
        assert!(text.starts_with("# mine\n"));
        let text = write("Other", Some(&preset("Other")), &text).unwrap();
        assert_eq!(read(&text), [preset("Small"), preset("Other")]);
        let changed = Preset {
            quality: None,
            ..preset("Small")
        };
        let text = write("Small", Some(&changed), &text).unwrap();
        assert_eq!(read(&text), [changed, preset("Other")]);
        let text = write("Small", None, &text).unwrap();
        assert_eq!(read(&text), [preset("Other")]);
    }

    #[test]
    fn a_damaged_entry_is_skipped_and_kept() {
        let text = "[[presets]]\nname = \"a\"\nkind = \"video\"\nformat = \"exe\"\n\n\
                    [[presets]]\nname = \"b\"\nkind = \"sound\"\nformat = \"mp3\"\n";
        let found = read(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "b");
        assert!(write("b", None, text).unwrap().contains("\"exe\""));
    }
}
