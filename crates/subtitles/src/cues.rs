// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The subtitles of a video in the order of their time.

use std::sync::Arc;

use crate::Content;

/// Something to show from one time to another, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    /// Infinite if only the next one ends it.
    pub end: f64,
    pub content: Arc<Content>,
}

impl Cue {
    pub fn new(start: f64, end: f64, content: Content) -> Self {
        Self {
            start,
            end,
            content: Arc::new(content),
        }
    }

    fn bytes(&self) -> usize {
        match &*self.content {
            Content::Text(text) => text.spans.iter().map(|span| span.text.len()).sum(),
            Content::Image(image) => image.pixels.len(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Cues {
    /// In the order of `start`.
    list: Vec<Cue>,
    /// The longest time that any of them is visible.
    longest: f64,
    bytes: usize,
}

impl From<Vec<Cue>> for Cues {
    fn from(mut list: Vec<Cue>) -> Self {
        list.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut cues = Self::default();
        list.into_iter().for_each(|cue| cues.add(cue));
        cues
    }
}

impl Cues {
    pub fn add(&mut self, cue: Cue) {
        self.end_open(cue.start);
        self.longest = self.longest.max(cue.end - cue.start);
        self.bytes += cue.bytes();
        // Nearly always at the end.
        let at = self.list.partition_point(|other| other.start <= cue.start);
        self.list.insert(at, cue);
    }

    /// Ends what is visible until something else comes.
    pub fn end_open(&mut self, time: f64) {
        for cue in self.list.iter_mut().rev() {
            if cue.end.is_infinite() && cue.start < time {
                cue.end = time;
            } else if cue.start < time {
                // Everything before was ended when this one came.
                break;
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// How much memory the texts and images take.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Lets go of everything that ended before a time.
    pub fn forget_before(&mut self, time: f64) {
        self.list.retain(|cue| cue.end >= time);
        self.bytes = self.list.iter().map(Cue::bytes).sum();
    }

    fn visible(&self, time: f64) -> impl Iterator<Item = &Cue> {
        let end = self.list.partition_point(|cue| cue.start <= time);
        let first = time - self.longest;
        let start = self.list[..end].partition_point(|cue| cue.start < first);
        self.list[start..end]
            .iter()
            .filter(move |cue| cue.end > time)
    }

    /// What to show at a time. Styled files often draw the same text twice, once for its shadow.
    pub fn at(&self, time: f64) -> Vec<Arc<Content>> {
        let mut found: Vec<Arc<Content>> = Vec::new();
        for cue in self.visible(time) {
            if !found.contains(&cue.content) {
                found.push(cue.content.clone());
            }
        }
        found
    }

    /// When `at` returns something else.
    pub fn next_change(&self, time: f64) -> Option<f64> {
        let next = self.list.partition_point(|cue| cue.start <= time);
        let start = self.list.get(next).map(|cue| cue.start);
        let ends = self.visible(time).map(|cue| cue.end);
        let ends = ends.filter(|end| end.is_finite());
        ends.chain(start).min_by(f64::total_cmp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Span, Text};

    fn cue(start: f64, end: f64, text: &str) -> Cue {
        let span = Span {
            text: text.into(),
            ..Span::default()
        };
        let text = Text {
            spans: vec![span],
            ..Text::default()
        };
        Cue::new(start, end, Content::Text(text))
    }

    fn at(cues: &Cues, time: f64) -> Vec<String> {
        let plain = |content: &Arc<Content>| match &**content {
            Content::Text(text) => text.plain(),
            Content::Image(_) => String::new(),
        };
        cues.at(time).iter().map(plain).collect()
    }

    #[test]
    fn finds_what_is_visible() {
        // The first one is longer than all others.
        let cues = [
            (5.0, 6.0, "c"),
            (0.0, 9.0, "a"),
            (1.0, 2.0, "b"),
            (5.0, 6.0, "c"),
        ];
        let cues: Vec<Cue> = cues.map(|(start, end, text)| cue(start, end, text)).into();
        let cues = Cues::from(cues);
        for (time, texts, next) in [
            (-1.0, &[][..], Some(0.0)),
            (0.0, &["a"], Some(1.0)),
            (1.5, &["a", "b"], Some(2.0)),
            (2.0, &["a"], Some(5.0)),
            (5.5, &["a", "c"], Some(6.0)),
            (8.0, &["a"], Some(9.0)),
            (9.0, &[], None),
        ] {
            assert_eq!(at(&cues, time), texts, "{time}");
            assert_eq!(cues.next_change(time), next, "{time}");
        }
    }

    #[test]
    fn the_next_one_ends_an_open_one() {
        let mut cues = Cues::default();
        cues.add(cue(1.0, f64::INFINITY, "a"));
        assert_eq!((at(&cues, 100.0).len(), cues.next_change(1.0)), (1, None));
        // Two parts of one subtitle.
        cues.add(cue(3.0, f64::INFINITY, "b"));
        cues.add(cue(3.0, f64::INFINITY, "c"));
        assert_eq!(at(&cues, 2.0), ["a"]);
        assert_eq!(at(&cues, 3.0), ["b", "c"]);
        cues.end_open(4.0);
        assert_eq!(at(&cues, 3.5), ["b", "c"]);
        assert_eq!(at(&cues, 4.0), [""; 0]);
    }

    #[test]
    fn forgets_what_is_over() {
        let mut cues = Cues::from(vec![cue(0.0, 1.0, "abc"), cue(2.0, 3.0, "de")]);
        assert_eq!(cues.bytes(), 5);
        cues.forget_before(1.5);
        assert_eq!((cues.bytes(), at(&cues, 0.5).len()), (2, 0));
        assert_eq!(at(&cues, 2.5), ["de"]);
    }
}
