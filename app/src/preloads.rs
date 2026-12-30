// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Pictures that are decoded before anyone asks for them, so the next one in a folder appears at
//! once.

use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::viewer::{self, Prepared};

/// The most memory all of them may take together. Enough for two photos of 24 million pixels.
pub const MOST_MEMORY: u64 = 200_000_000;

#[derive(Default)]
pub struct Preloads {
    waiting: Mutex<Vec<Prepared>>,
    /// Held while a picture is decoded in the background, so that only one is at a time.
    turn: Mutex<()>,
}

impl Preloads {
    /// Waits until nothing else is decoded in the background.
    pub fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn take(&self, path: &Path) -> Option<Prepared> {
        let mut waiting = self.waiting.lock().unwrap();
        let at = waiting.iter().position(|picture| picture.path == path)?;
        Some(waiting.swap_remove(at))
    }

    /// Prepares pictures, the most wanted one first, and forgets all others. Returns when that is
    /// done or `is_wanted` says no.
    pub fn prepare(&self, paths: &[&Path], is_wanted: impl Fn() -> bool) {
        {
            let mut waiting = self.waiting.lock().unwrap();
            if !is_wanted() {
                return;
            }
            waiting.retain(|picture| paths.contains(&picture.path.as_path()));
        }
        let mut room = MOST_MEMORY;
        for path in paths {
            let size = viewer::size(path);
            let Some(size) = size.filter(|size| *size <= room) else {
                continue;
            };
            room -= size;
            let (decoded, is_decoded) = channel();
            let _turn = self.turn();
            {
                let mut waiting = self.waiting.lock().unwrap();
                if !is_wanted() {
                    return;
                }
                if waiting.iter().any(|picture| picture.path == *path) {
                    continue;
                }
                waiting.extend(Prepared::start(path, decoded).ok());
            }
            // One at a time. Someone who goes through a folder quickly needs only the first.
            let _ = is_decoded.recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use test_media::PHOTO;

    use super::*;

    #[test]
    fn keeps_only_wanted_pictures_and_only_as_many_as_fit() {
        let names = ["1.jpg", "2.jpg", "3.jpg"];
        let folder = test_media::folder("photos", &names.map(|name| (name, &PHOTO))).unwrap();
        let files = names.map(|name| folder.join(name));
        let [first, second, third] = files.each_ref().map(|file| file.as_path());
        let preloads = Preloads::default();
        preloads.prepare(&[first, second, third], || true);
        assert!(
            preloads.take(third).is_none(),
            "three photos need too much memory"
        );
        assert!(preloads.take(first).is_some());
        assert!(preloads.take(first).is_none(), "it was taken already");
        // Now another one is open, and the second is no neighbour any more.
        preloads.prepare(&[third], || true);
        assert!(preloads.take(second).is_none());
        // A request that is too old changes nothing.
        preloads.prepare(&[first], || false);
        assert!(preloads.take(first).is_none());
        assert!(preloads.take(third).is_some());
    }
}
