// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Finds the words of the song that plays, and remembers whether the user wants to see them.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use medium_core::formats;
use medium_subtitles::{Lyrics, MOST_LYRICS_BYTES};
use medium_ui::Page;

use crate::App;

/// The words of a song: from the file beside it with its name, or else from its tags. Reads from
/// the disk, so it can take a moment.
pub fn find(song: &Path, tags: &[String]) -> Option<Arc<Lyrics>> {
    let beside = || {
        let endings = formats::LYRICS.iter();
        // Some systems tell capital letters apart.
        let mut names = endings.flat_map(|e| [e.to_string(), e.to_uppercase()]);
        names.find_map(|ending| read(&song.with_extension(ending)))
    };
    let inside = || tags.iter().find_map(|tag| Lyrics::parse(tag));
    beside().or_else(inside).map(Arc::new)
}

fn read(path: &Path) -> Option<Lyrics> {
    // Anything else, such as a pipe, could make reading wait for ever.
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    // One more than allowed shows that it is too large.
    let file = File::open(path).ok()?;
    let mut start = file.take(MOST_LYRICS_BYTES as u64 + 1);
    start.read_to_end(&mut bytes).ok()?;
    Lyrics::read(&bytes)
}

/// The words of the open song.
#[derive(Default)]
pub struct Shown {
    found: Option<Arc<Lyrics>>,
    /// The user doesn't want to see any. Also counts for the next songs.
    is_hidden: bool,
}

impl Shown {
    /// Another file is being opened.
    pub fn close(&mut self) {
        self.found = None;
    }

    pub fn offer(&mut self, found: Option<Arc<Lyrics>>) {
        self.found = found;
    }

    /// Shows them or hides them. Returns whether they are visible now, or nothing if the song has
    /// none.
    pub fn toggle(&mut self) -> Option<bool> {
        self.found.as_ref()?;
        self.is_hidden = !self.is_hidden;
        Some(!self.is_hidden)
    }

    pub fn visible(&self) -> Option<Arc<Lyrics>> {
        self.found.clone().filter(|_| !self.is_hidden)
    }
}

impl App {
    pub fn toggle_lyrics(&mut self) {
        if self.shown.page != Some(Page::Sound) {
            return;
        }
        let note = match self.lyrics.toggle() {
            Some(true) => "Lyrics: on",
            Some(false) => "Lyrics: off",
            None => "This file has no lyrics",
        };
        self.note(note.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(lyrics: Option<Arc<Lyrics>>) -> Option<String> {
        lyrics.map(|lyrics| lyrics.lines()[0].text.to_string())
    }

    #[test]
    fn the_file_beside_the_song_comes_before_its_tags() {
        let folder = std::env::temp_dir().join(format!("medium-lyrics-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let song = folder.join("Low Tide.mp3");
        let tags = ["[00:01]".into(), "from the tags".into()];
        assert_eq!(first(find(&song, &[])), None);
        assert_eq!(first(find(&song, &tags)), Some("from the tags".into()));
        let file = folder.join("Low Tide.lrc");
        fs::write(&file, "[00:01]from the file").unwrap();
        assert_eq!(first(find(&song, &tags)), Some("from the file".into()));
        // One that says nothing, or is far too large, leaves the tags.
        for useless in [Vec::new(), vec![b'a'; MOST_LYRICS_BYTES + 1]] {
            fs::write(&file, useless).unwrap();
            assert_eq!(first(find(&song, &tags)), Some("from the tags".into()));
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn stays_hidden_for_the_next_song() {
        let mut shown = Shown::default();
        assert_eq!(shown.toggle(), None);
        let words = || Lyrics::parse("la").map(Arc::new);
        shown.offer(words());
        assert_eq!(shown.toggle(), Some(false));
        assert!(shown.visible().is_none());
        shown.close();
        shown.offer(words());
        assert!(shown.visible().is_none());
        assert_eq!(shown.toggle(), Some(true));
        assert!(shown.visible().is_some());
    }
}
