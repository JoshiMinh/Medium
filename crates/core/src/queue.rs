// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What comes before and after the open file: the rest of its folder, or a playlist.

use std::hash::{BuildHasher, RandomState};
use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;

use crate::folder::Folder;
use crate::playlist::{Entry, Playlist};

/// What happens after the last entry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Repeat {
    #[default]
    Off,
    /// Start again with the first one.
    All,
    /// Play the same one again and again.
    One,
}

/// Shared, because a list can be long and the interface needs it too.
#[derive(Clone, Debug, Default)]
pub struct Entries(Arc<[Entry]>);

impl Deref for Entries {
    type Target = [Entry];

    fn deref(&self) -> &[Entry] {
        &self.0
    }
}

impl PartialEq for Entries {
    /// Fast if nothing changed, which is the case nearly every time.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    /// Empty for a folder.
    name: Arc<str>,
    entries: Entries,
    /// Which one is open.
    at: usize,
    is_playlist: bool,
    goes_on: bool,
    /// The order in which to play, if it is not that of the list.
    order: Option<Arc<[usize]>>,
    /// These two are wishes of the user. They count for every list that goes on by itself.
    shuffles: bool,
    repeat: Repeat,
}

impl Queue {
    /// An empty one that will shuffle its entries or start again after the last.
    pub fn new(shuffles: bool, repeats: bool) -> Self {
        Self {
            shuffles,
            repeat: if repeats { Repeat::All } else { Repeat::Off },
            ..Self::default()
        }
    }

    /// Lists the folder of the open file.
    pub fn show_folder(&mut self, folder: Folder) {
        let entries = folder.files.into_iter().map(Entry::file).collect();
        self.show("", entries, folder.at);
        (self.is_playlist, self.goes_on) = (false, folder.is_music);
        self.arrange();
    }

    /// Lists a playlist and goes to its first entry.
    pub fn show_playlist(&mut self, playlist: Playlist) {
        self.show(&playlist.name, playlist.entries.into(), 0);
        (self.is_playlist, self.goes_on) = (true, true);
        self.order = None;
        self.arrange();
    }

    fn show(&mut self, name: &str, entries: Arc<[Entry]>, at: usize) {
        let entries = Entries(entries);
        // The folder is read again with every file. That must not change the order of the songs.
        if self.entries != entries {
            (self.entries, self.order) = (entries, None);
        }
        (self.name, self.at) = (name.into(), at);
    }

    /// Makes an order if one is wanted and missing, or forgets it if it isn't wanted.
    fn arrange(&mut self) {
        if !self.shuffles || !self.goes_on {
            self.order = None;
        } else if self.order.is_none() {
            // The hasher starts with a random number of the system.
            self.shuffle(RandomState::new().hash_one(0));
        }
    }

    /// Mixes all entries. The open one becomes the first, so that all others follow.
    fn shuffle(&mut self, seed: u64) {
        let mut order: Vec<usize> = (0..self.entries.len()).collect();
        if order.is_empty() {
            return;
        }
        order.swap(0, self.at);
        let mut state = seed;
        for last in (2..order.len()).rev() {
            // SplitMix64: simple, and more than good enough for songs.
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut random = state;
            random = (random ^ (random >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            random = (random ^ (random >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            random ^= random >> 31;
            order.swap(last, 1 + (random % last as u64) as usize);
        }
        self.order = Some(order.into());
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn entries(&self) -> &Entries {
        &self.entries
    }

    pub fn is_playlist(&self) -> bool {
        self.is_playlist
    }

    /// Whether the next entry starts by itself. That is so in playlists and folders with music.
    pub fn goes_on(&self) -> bool {
        self.goes_on
    }

    /// The number of the next entry that is wanted, counted from 1.
    pub fn next_where(&self, is_wanted: impl Fn(&Entry) -> bool) -> Option<usize> {
        let mut later = self.entries.iter().enumerate().skip(self.at + 1);
        later
            .find(|(_, entry)| is_wanted(entry))
            .map(|(at, _)| at + 1)
    }

    /// The number of the next entry that is wanted, counted from 1, in the order of playing. After
    /// the last one, it looks from the first again. The open entry doesn't count.
    pub fn next_round(&self, is_wanted: impl Fn(&Entry) -> bool) -> Option<usize> {
        let order = |at: usize| self.order.as_ref().map_or(at, |order| order[at]);
        let count = self.entries.len();
        let here = (0..count).find(|at| order(*at) == self.at)?;
        (1..count)
            .map(|step| order((here + step) % count))
            .find(|at| self.entries.get(*at).is_some_and(&is_wanted))
            .map(|at| at + 1)
    }

    pub fn is_shuffled(&self) -> bool {
        self.order.is_some()
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffles = !self.shuffles;
        self.arrange();
    }

    /// Changes what happens at the end. Starting again with the first entry makes sense only where
    /// the next one starts by itself.
    pub fn change_repeat(&mut self) {
        self.repeat = match (self.repeat, self.goes_on) {
            (Repeat::Off, true) => Repeat::All,
            (Repeat::Off | Repeat::All, _) => Repeat::One,
            (Repeat::One, _) => Repeat::Off,
        };
    }

    /// The open entry.
    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.at)
    }

    /// Which entry is open, counted from 1, and how many there are.
    pub fn place(&self) -> Option<(usize, usize)> {
        (!self.entries.is_empty()).then(|| (self.at + 1, self.entries.len()))
    }

    /// Which entry comes after or before the open one.
    fn beside(&self, forward: bool) -> Option<usize> {
        let count = self.entries.len();
        let at = match &self.order {
            Some(order) => order.iter().position(|at| *at == self.at)?,
            None => self.at,
        };
        let next = match forward {
            true => Some(at + 1).filter(|at| *at < count),
            false => at.checked_sub(1),
        };
        let other_end = if forward { 0 } else { count.checked_sub(1)? };
        let starts_again = self.goes_on && self.repeat == Repeat::All;
        let next = next.or(starts_again.then_some(other_end))?;
        Some(self.order.as_ref().map_or(next, |order| order[next]))
    }

    pub fn neighbour(&self, forward: bool) -> Option<&Entry> {
        self.entries.get(self.beside(forward)?)
    }

    /// Goes to the next or previous entry, if there is one.
    pub fn step(&mut self, forward: bool) -> Option<&Entry> {
        self.at = self.beside(forward)?;
        self.current()
    }

    /// Goes to an entry by its number, counted from 1.
    pub fn go_to(&mut self, number: usize) -> Option<&Entry> {
        let at = number.checked_sub(1)?;
        self.entries.get(at)?;
        self.at = at;
        self.current()
    }

    /// Adds an entry after the last one. A folder that is changed becomes a list of its own.
    pub fn add(&mut self, entry: Entry) {
        let mut entries = self.entries.to_vec();
        entries.push(entry);
        self.change(entries, self.at);
    }

    /// Takes an entry out by its number, counted from 1. The open one stays.
    pub fn remove_at(&mut self, number: usize) -> bool {
        let Some(gone) = number.checked_sub(1) else {
            return false;
        };
        if gone >= self.entries.len() || gone == self.at {
            return false;
        }
        let mut entries = self.entries.to_vec();
        entries.remove(gone);
        self.change(entries, self.at - usize::from(gone < self.at));
        true
    }

    /// Lets an entry change places with the one before it, or with the one after it.
    pub fn move_entry(&mut self, number: usize, earlier: bool) -> bool {
        let Some(from) = number.checked_sub(1) else {
            return false;
        };
        let to = match earlier {
            true => from.checked_sub(1),
            false => Some(from + 1),
        };
        let count = self.entries.len();
        let Some(to) = to.filter(|to| *to < count && from < count) else {
            return false;
        };
        let mut entries = self.entries.to_vec();
        entries.swap(from, to);
        let at = match self.at {
            at if at == from => to,
            at if at == to => from,
            at => at,
        };
        self.change(entries, at);
        true
    }

    fn change(&mut self, entries: Vec<Entry>, at: usize) {
        self.entries = Entries(entries.into());
        self.at = at;
        (self.is_playlist, self.goes_on, self.order) = (true, true, None);
        self.arrange();
    }

    /// Takes a file out of the list. If it was open, the one that followed it is open then, or the
    /// last one.
    pub fn remove(&mut self, file: &Path) {
        let Some(gone) = self.entries.iter().position(|entry| entry.path == file) else {
            return;
        };
        let rest = self.entries.iter().filter(|entry| entry.path != file);
        self.entries = Entries(rest.cloned().collect());
        if gone < self.at {
            self.at -= 1;
        }
        self.at = self.at.min(self.entries.len().saturating_sub(1));
        self.order = None;
        self.arrange();
    }

    /// A file of the list has a new name.
    pub fn replace(&mut self, old: &Path, new: &Path) {
        let mut entries = self.entries.to_vec();
        for entry in entries.iter_mut().filter(|entry| entry.path == old) {
            entry.path = new.into();
        }
        self.entries = Entries(entries.into());
    }

    /// Goes to a file, or forgets the list if the file is somewhere else.
    pub fn find(&mut self, file: &Path) -> Option<&Entry> {
        match self.entries.iter().position(|entry| entry.path == file) {
            Some(at) => self.at = at,
            None => {
                *self = Self {
                    shuffles: self.shuffles,
                    repeat: self.repeat,
                    ..Self::default()
                }
            }
        }
        self.current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist(count: usize) -> Playlist {
        let entry = |i| Entry::file(format!("{i}.mp3").into());
        Playlist {
            entries: (1..=count).map(entry).collect(),
            ..Playlist::default()
        }
    }

    fn folder(is_music: bool, at: usize) -> Folder {
        Folder {
            files: ["1", "2", "3"].map(Into::into).into(),
            at,
            is_music,
        }
    }

    /// The numbers of the entries from here to one end.
    fn walk(queue: &mut Queue, forward: bool) -> Vec<usize> {
        let mut found = Vec::new();
        while queue.step(forward).is_some() {
            found.push(queue.at + 1);
            assert!(found.len() < 1000, "there is no end");
        }
        found
    }

    #[test]
    fn a_list_can_be_changed_around_the_open_entry() {
        let mut queue = Queue::default();
        queue.show_playlist(playlist(3));
        queue.go_to(2);
        let names = |queue: &Queue| queue.entries().iter().map(Entry::name).collect::<Vec<_>>();
        assert!(!queue.remove_at(2), "the open one stays");
        assert!(queue.remove_at(1));
        assert_eq!(queue.place(), Some((1, 2)));
        assert!(!queue.move_entry(1, true) && !queue.move_entry(2, false));
        assert!(queue.move_entry(1, false));
        assert_eq!(names(&queue), ["3", "2"]);
        assert_eq!(queue.place(), Some((2, 2)));
        queue.add(Entry::file("4.mp3".into()));
        assert_eq!(names(&queue), ["3", "2", "4"]);
        assert_eq!(queue.current().map(Entry::name), Some("2".into()));
    }

    #[test]
    fn looks_for_an_entry_all_the_way_round() {
        let mut queue = Queue::default();
        assert_eq!(queue.next_round(|_| true), None);
        queue.show_folder(folder(false, 1));
        assert_eq!(queue.next_round(|_| true), Some(3));
        assert_eq!(queue.next_round(|e| e.path == Path::new("1")), Some(1));
        // The open one doesn't count.
        assert_eq!(queue.next_round(|e| e.path == Path::new("2")), None);
        queue.show_playlist(playlist(5));
        queue.toggle_shuffle();
        let mut found = vec![1];
        for _ in 1..5 {
            let next = queue.next_round(|_| true).unwrap();
            queue.go_to(next);
            found.push(next);
        }
        found.sort();
        assert_eq!(found, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn stops_at_both_ends() {
        let mut queue = Queue::default();
        assert_eq!((queue.place(), queue.step(true)), (None, None));
        queue.show_folder(folder(false, 1));
        assert_eq!(queue.place(), Some((2, 3)));
        assert_eq!(walk(&mut queue, true), [3]);
        assert_eq!(walk(&mut queue, false), [2, 1]);
        assert_eq!(queue.find(Path::new("3")).unwrap().path, Path::new("3"));
        assert_eq!(queue.place(), Some((3, 3)));
        assert_eq!(queue.find(Path::new("elsewhere")), None);
        assert_eq!((queue.place(), queue.step(true)), (None, None));
    }

    #[test]
    fn repeats_only_what_goes_on_by_itself() {
        let mut queue = Queue::default();
        queue.show_playlist(playlist(3));
        queue.change_repeat();
        assert_eq!(queue.repeat(), Repeat::All);
        queue.go_to(3);
        assert_eq!(queue.step(true).unwrap().path, Path::new("1.mp3"));
        assert_eq!(queue.step(false).unwrap().path, Path::new("3.mp3"));
        assert_eq!(queue.go_to(0), None);
        assert_eq!(queue.go_to(4), None);
        assert_eq!(queue.place(), Some((3, 3)));
        // Pictures stop at the end, whatever was chosen for music.
        queue.show_folder(folder(false, 2));
        assert_eq!(queue.step(true), None);
        queue.change_repeat();
        assert_eq!(queue.repeat(), Repeat::One);
        queue.change_repeat();
        queue.change_repeat();
        assert_eq!(queue.repeat(), Repeat::One);
        // A list with one song repeats it.
        queue.change_repeat();
        queue.show_playlist(playlist(1));
        assert_eq!(queue.step(true), None);
        queue.change_repeat();
        assert!(queue.step(true).is_some());
    }

    #[test]
    fn shuffling_plays_everything_once() {
        let mut queue = Queue::default();
        queue.show_playlist(playlist(100));
        queue.go_to(40);
        for seed in 0..20 {
            queue.go_to(40);
            queue.shuffle(seed);
            let there = walk(&mut queue, true);
            assert_eq!(there.len(), 99);
            assert!(!there.is_sorted());
            let mut back = walk(&mut queue, false);
            back.insert(0, there[98]);
            back.reverse();
            assert_eq!(back[0], 40);
            assert_eq!(back[1..], there);
            back.sort();
            assert!(back.into_iter().eq(1..=100));
        }
    }

    #[test]
    fn shuffling_lasts_until_it_is_turned_off() {
        let mut queue = Queue::default();
        queue.toggle_shuffle();
        assert!(!queue.is_shuffled());
        queue.show_folder(folder(true, 0));
        let order = queue.order.clone();
        assert!(order.is_some());
        // The same folder again, with another song open.
        queue.show_folder(folder(true, 1));
        assert_eq!((&queue.order, queue.at), (&order, 1));
        queue.show_folder(folder(false, 0));
        assert!(!queue.is_shuffled());
        queue.show_playlist(playlist(5));
        assert!(queue.is_shuffled());
        queue.toggle_shuffle();
        assert_eq!(walk(&mut queue, true), [2, 3, 4, 5]);
    }

    #[test]
    fn a_file_can_leave_the_list_or_change_its_name() {
        let mut queue = Queue::default();
        queue.show_folder(folder(false, 1));
        queue.remove(Path::new("2"));
        assert_eq!(queue.current().unwrap().path, Path::new("3"));
        queue.replace(Path::new("3"), Path::new("new"));
        assert_eq!(queue.current().unwrap().path, Path::new("new"));
        queue.remove(Path::new("new"));
        assert_eq!(queue.current().unwrap().path, Path::new("1"));
        queue.remove(Path::new("elsewhere"));
        assert_eq!(queue.place(), Some((1, 1)));
        queue.remove(Path::new("1"));
        assert_eq!((queue.current(), queue.place()), (None, None));
    }

    #[test]
    fn short_lists_can_be_shuffled() {
        let mut queue = Queue::default();
        queue.shuffle(1);
        assert_eq!(queue.order, None);
        for count in 1..4 {
            queue.show_playlist(playlist(count));
            queue.shuffle(1);
            assert_eq!(walk(&mut queue, true).len(), count - 1);
        }
    }
}
