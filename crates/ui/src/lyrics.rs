// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The words of a song, as Slint needs them.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use medium_subtitles::{Line, Lyrics};
use slint::{ModelRc, SharedString, VecModel};

use crate::generated::{LyricsLines, Main};

/// How many lines before and after the one that is sung can be visible. No window has room for
/// more.
const AROUND: usize = 30;

/// What the interface has now.
#[derive(Default)]
pub struct Shown(RefCell<Option<(Arc<Lyrics>, Range<usize>)>>);

impl Shown {
    pub fn show(&self, main: &Main, lyrics: Option<&Arc<Lyrics>>, time: f64) {
        let wanted = lyrics.map(|lyrics| (lyrics, lyrics.at(time)));
        let mut shown = self.0.borrow_mut();
        let is_same = match (&*shown, &wanted) {
            (Some((old, was)), Some((new, is))) => Arc::ptr_eq(old, new) && was == is,
            (None, None) => true,
            _ => false,
        };
        // A new list would be drawn again every time.
        if is_same {
            return;
        }
        main.set_lyrics(match &wanted {
            Some((lyrics, current)) => lines(lyrics, current.clone()),
            None => LyricsLines::default(),
        });
        *shown = wanted.map(|(lyrics, current)| (lyrics.clone(), current));
    }
}

fn model(lines: &[Line]) -> ModelRc<SharedString> {
    let texts: Vec<SharedString> = lines.iter().map(|line| (*line.text).into()).collect();
    ModelRc::new(VecModel::from(texts))
}

/// The lines around those that are sung. Without times, all of them.
fn lines(lyrics: &Lyrics, current: Range<usize>) -> LyricsLines {
    let all = lyrics.lines();
    let (before, after) = match lyrics.is_timed() {
        true => {
            let first = current.start.saturating_sub(AROUND);
            let last = all.len().min(current.end + AROUND);
            (&all[first..current.start], &all[current.end..last])
        }
        false => (&all[..0], all),
    };
    LyricsLines {
        shown: true,
        timed: lyrics.is_timed(),
        before: model(before),
        current: model(&all[current]),
        after: model(after),
    }
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    fn texts(model: &ModelRc<SharedString>) -> Vec<String> {
        model.iter().map(Into::into).collect()
    }

    #[test]
    fn shows_the_lines_around_the_one_that_is_sung() {
        let text: String = (0..100).map(|i| format!("[00:{i:02}]{i}\n")).collect();
        let lyrics = Lyrics::parse(&text).unwrap();
        let shown = lines(&lyrics, lyrics.at(50.0));
        assert!(shown.shown && shown.timed);
        assert_eq!(texts(&shown.current), ["50"]);
        let (before, after) = (texts(&shown.before), texts(&shown.after));
        assert_eq!((before.len(), before[0].as_str()), (AROUND, "20"));
        assert_eq!((after.len(), after[0].as_str()), (AROUND, "51"));
        // Before the first line, the song has its words ahead.
        let start = lines(&lyrics, 0..0);
        assert!(texts(&start.before).is_empty() && texts(&start.current).is_empty());
        assert_eq!(texts(&start.after)[0], "0");
    }

    #[test]
    fn words_without_times_are_shown_whole() {
        let lyrics = Lyrics::parse(&"la\n".repeat(100)).unwrap();
        let shown = lines(&lyrics, lyrics.at(50.0));
        assert!(!shown.timed);
        assert_eq!(texts(&shown.after).len(), 100);
        assert!(texts(&shown.current).is_empty());
    }
}
