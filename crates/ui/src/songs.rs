// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The list of songs, as Slint needs it.

use medium_core::clock;
use medium_core::formats::{self, Kind};
use medium_core::i18n::{tr, trf};
use medium_core::queue::Entries;
use slint::{Model, ModelTracker};

use crate::generated::Song;

/// Makes a row only when it is visible. A list can have thousands.
pub struct Songs(pub Entries);

impl Model for Songs {
    type Data = Song;

    fn row_count(&self) -> usize {
        self.0.len()
    }

    fn row_data(&self, row: usize) -> Option<Song> {
        let entry = self.0.get(row)?;
        Some(Song {
            name: entry.name().into(),
            length: entry.length.map_or(String::new(), clock::written).into(),
        })
    }

    /// Nothing ever changes. Another list gets a new model.
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}

/// How many songs there are, and how long they take together if every length is known.
pub fn total(entries: &Entries) -> String {
    let is_song = |path| formats::kind_of(path) == Some(Kind::Audio);
    let all_songs = entries.iter().all(|entry| is_song(&entry.path));
    let count = match (entries.len(), all_songs) {
        (1, true) => tr("1 song").into(),
        (1, false) => tr("1 file").into(),
        (count, true) => trf("{} songs", &[&count]),
        (count, false) => trf("{} files", &[&count]),
    };
    let lengths = entries.iter().map(|entry| entry.length);
    match lengths.sum::<Option<f64>>() {
        Some(seconds) if seconds >= 3600.0 => {
            let minutes = (seconds / 60.0).round() as u64;
            trf(
                "{}, {} h {} min",
                &[&count, &(minutes / 60), &(minutes % 60)],
            )
        }
        Some(seconds) if seconds > 0.0 => {
            trf("{}, {} min", &[&count, &(seconds / 60.0).round().max(1.0)])
        }
        _ => count,
    }
}

#[cfg(test)]
mod tests {
    use medium_core::playlist::{Entry, Playlist};
    use medium_core::queue::Queue;

    use super::*;

    #[test]
    fn counts_songs_and_adds_their_lengths() {
        let count = |songs: &[(&str, f64)]| {
            let entry = |(path, length): &(&str, f64)| Entry {
                length: (*length > 0.0).then_some(*length),
                ..Entry::file(path.into())
            };
            let mut queue = Queue::default();
            queue.show_playlist(Playlist {
                entries: songs.iter().map(entry).collect(),
                ..Playlist::default()
            });
            total(queue.entries())
        };
        assert_eq!(count(&[("a.mp3", 10.0)]), "1 song, 1 min");
        assert_eq!(
            count(&[("a.mp3", 200.0), ("b.wma", 190.0)]),
            "2 songs, 7 min"
        );
        assert_eq!(count(&[("a.mp3", 200.0), ("b.mp3", 0.0)]), "2 songs");
        assert_eq!(
            count(&[("a.mp3", 3590.0), ("b.mkv", 3700.0)]),
            "2 files, 2 h 2 min"
        );
    }
}
