// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Which styled subtitles belong to which picture. They are drawn before their picture is due, by
//! a thread that nobody waits for. If it is late, the picture comes without them.

use std::collections::VecDeque;
use std::sync::Arc;

use medium_render::Overlay;

/// Nothing if no subtitle is visible.
type Drawn = Option<Arc<Overlay>>;

#[derive(Default)]
pub struct Overlays {
    /// Counts how often others were chosen.
    owner: u64,
    /// Goes up when everything drawn so far is wrong.
    revision: u64,
    /// Those for pictures that come soon, by the time of their picture.
    ready: VecDeque<(f64, Drawn)>,
    /// The time of the picture in the window. Unknown after a jump, until the next one comes.
    picture: Option<f64>,
    /// That picture has its own subtitles.
    is_complete: bool,
    /// The next picture comes after a jump, so the subtitles in the window have nothing to do
    /// with it.
    jumped: bool,
    /// What the render thread has.
    shown: Drawn,
    /// It doesn't know that yet.
    has_news: bool,
    /// Whoever draws has kept up with the pictures until now.
    keeps_up: bool,
}

fn is_same(a: &Drawn, b: &Drawn) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl Overlays {
    pub fn owner(&self) -> u64 {
        self.owner
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Removes everything. Returns the number of the new owner.
    pub fn change(&mut self) -> u64 {
        self.owner += 1;
        self.redo();
        self.set(None);
        self.owner
    }

    /// Everything must be drawn again. The window keeps what it has until then.
    pub fn redo(&mut self) {
        self.revision += 1;
        self.ready.clear();
        (self.is_complete, self.keeps_up) = (false, false);
    }

    /// Other pictures come.
    pub fn jump(&mut self) {
        self.ready.clear();
        self.picture = None;
        (self.jumped, self.keeps_up) = (true, false);
    }

    /// The time of the first picture that has no subtitles yet: the one in the window, or one of
    /// those that wait.
    pub fn wanted(&self, coming: impl Iterator<Item = f64>) -> Option<f64> {
        let shown = self.picture.filter(|_| !self.is_complete);
        let last = self.ready.back().map(|(time, _)| *time);
        shown
            .into_iter()
            .chain(coming.filter(|time| last.is_none_or(|last| *time > last)))
            .next()
    }

    pub fn add(&mut self, revision: u64, time: f64, drawn: Drawn) {
        if revision != self.revision {
            return;
        }
        self.keeps_up = true;
        match self.picture {
            // Too late for a picture that is gone, but better than those of an even earlier one.
            Some(picture) if time <= picture => {
                if !self.is_complete {
                    self.is_complete = time == picture;
                    self.set(drawn);
                }
            }
            _ => self.ready.push_back((time, drawn)),
        }
    }

    /// The picture of this time comes now. Returns whether its subtitles were ready in time.
    pub fn show(&mut self, time: f64) -> bool {
        let mut found = None;
        while let Some((_, drawn)) = self.ready.pop_front_if(|(ready, _)| *ready <= time) {
            found = Some(drawn);
        }
        self.picture = Some(time);
        self.is_complete = found.is_some();
        let jumped = std::mem::take(&mut self.jumped);
        match found {
            Some(drawn) => self.set(drawn),
            None if jumped => self.set(None),
            None => {}
        }
        self.is_complete || !std::mem::take(&mut self.keeps_up)
    }

    fn set(&mut self, drawn: Drawn) {
        if !is_same(&self.shown, &drawn) {
            self.shown = drawn;
            self.has_news = true;
        }
    }

    pub fn has_news(&self) -> bool {
        self.has_news
    }

    /// What the render thread should show from now on, if that changed.
    pub fn take_news(&mut self) -> Option<Drawn> {
        std::mem::take(&mut self.has_news).then(|| self.shown.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(number: u32) -> Drawn {
        Some(Arc::new(Overlay {
            place: [0.0; 4],
            width: number,
            height: 1,
            pixels: Vec::new(),
        }))
    }

    /// The number of what the render thread gets, if it gets anything.
    fn news(overlays: &mut Overlays) -> Option<Option<u32>> {
        let news = overlays.take_news();
        news.map(|drawn| drawn.map(|overlay| overlay.width))
    }

    #[test]
    fn each_picture_gets_its_own() {
        let mut overlays = Overlays::default();
        overlays.change();
        let revision = overlays.revision();
        let coming = || [0.0, 0.1, 0.2].into_iter();
        for (i, time) in coming().enumerate() {
            assert_eq!(overlays.wanted(coming()), Some(time));
            overlays.add(revision, time, drawn(i as u32));
        }
        assert_eq!(overlays.wanted(coming()), None);
        assert_eq!(news(&mut overlays), None);
        assert!(overlays.show(0.0));
        assert_eq!(news(&mut overlays), Some(Some(0)));
        // The picture of 0.1 was dropped.
        assert!(overlays.show(0.2));
        assert_eq!(news(&mut overlays), Some(Some(2)));
        assert_eq!(overlays.wanted(std::iter::empty()), None);
    }

    #[test]
    fn nothing_changes_while_a_text_stays() {
        let mut overlays = Overlays::default();
        let text = drawn(1);
        for time in [0.0, 0.1] {
            overlays.add(0, time, text.clone());
        }
        overlays.show(0.0);
        assert_eq!(news(&mut overlays), Some(Some(1)));
        overlays.show(0.1);
        assert_eq!(news(&mut overlays), None);
    }

    #[test]
    fn those_that_come_late_are_shown_anyway() {
        let mut overlays = Overlays::default();
        overlays.add(0, 0.0, drawn(0));
        assert!(overlays.show(0.0));
        news(&mut overlays);
        assert!(!overlays.show(0.1));
        // The earlier ones stay for a moment.
        assert_eq!(news(&mut overlays), None);
        assert_eq!(overlays.wanted([0.2].into_iter()), Some(0.1));
        overlays.add(0, 0.1, drawn(1));
        assert_eq!(news(&mut overlays), Some(Some(1)));
        // This time, the next picture is there first.
        overlays.show(0.2);
        overlays.show(0.3);
        overlays.add(0, 0.2, drawn(2));
        assert_eq!(news(&mut overlays), Some(Some(2)));
        assert_eq!(overlays.wanted(std::iter::empty()), Some(0.3));
    }

    #[test]
    fn a_jump_and_a_change_remove_old_ones() {
        let mut overlays = Overlays::default();
        overlays.add(0, 5.0, drawn(1));
        overlays.show(5.0);
        news(&mut overlays);
        overlays.add(0, 5.1, drawn(2));
        overlays.jump();
        assert_eq!(news(&mut overlays), None, "the old picture is still there");
        assert!(overlays.show(1.0), "nobody could be ready");
        assert_eq!(news(&mut overlays), Some(None));
        overlays.add(0, 1.0, drawn(3));
        assert_eq!(news(&mut overlays), Some(Some(3)));

        overlays.redo();
        assert_eq!(news(&mut overlays), None);
        overlays.add(0, 1.0, drawn(4));
        assert_eq!(news(&mut overlays), None, "drawn before that");
        assert_eq!(overlays.wanted(std::iter::empty()), Some(1.0));
        assert_eq!(overlays.change(), 1);
        assert_eq!(news(&mut overlays), Some(None));
    }
}
