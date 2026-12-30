// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The closed captions of the open video. The video thread hands over what each decoded picture
//! carries, whether or not the captions are visible, so that they are there once chosen.

use std::sync::{Arc, Mutex};

use medium_media::CaptionDecoder;
use medium_subtitles::{Content, Cue};

use super::{Report, Track};
use crate::messages::warn;

/// A screen that nothing changes for this long goes away, in seconds. Television does the same, so
/// that a lost command to erase it doesn't leave it forever.
const LONGEST: f64 = 16.0;

/// How long captions that are gone are kept for a delay, in seconds.
const KEPT: f64 = 60.0;

/// A picture that comes this much before the last one means that the times of the file start over.
const BACKWARDS: f64 = 0.5;

pub struct Captions {
    state: Mutex<State>,
    track: Arc<Track>,
    report: Report,
}

#[derive(Default)]
struct State {
    /// Goes up with every file and seek. Pictures of earlier ones are refused.
    generation: u64,
    /// No file is open, or the next one is not playing yet.
    is_closed: bool,
    /// The video has captions.
    found: bool,
    decoder: Option<CaptionDecoder>,
    /// The time of the last picture.
    last: Option<f64>,
    /// Since when the screen shows what it shows, if it shows anything.
    since: Option<f64>,
}

impl State {
    /// Forgets the screen, because what follows does not continue it.
    fn start_over(&mut self, track: &Track) {
        (self.decoder, self.last, self.since) = (None, None, None);
        track.with(|state| state.cues.clear());
    }
}

impl Captions {
    pub(super) fn new(report: Report) -> Self {
        Self {
            state: Mutex::default(),
            track: Arc::default(),
            report,
        }
    }

    pub(super) fn track(&self) -> Arc<Track> {
        self.track.clone()
    }

    pub(super) fn found(&self) -> bool {
        self.state.lock().unwrap().found
    }

    /// Another file is being opened.
    pub(super) fn close(&self) {
        let mut state = self.state.lock().unwrap();
        (state.is_closed, state.found) = (true, false);
        state.start_over(&self.track);
    }

    /// The pictures of a file follow, from this generation on.
    pub fn start(&self, generation: u64) {
        let mut state = self.state.lock().unwrap();
        if generation > state.generation {
            (state.generation, state.is_closed, state.found) = (generation, false, false);
            state.start_over(&self.track);
        }
    }

    /// The pictures continue from another place.
    pub fn jump(&self, generation: u64) {
        let mut state = self.state.lock().unwrap();
        if generation >= state.generation {
            state.generation = generation;
            state.start_over(&self.track);
        }
    }

    /// Takes a decoded picture, in the order in which pictures are shown, with what it carries.
    pub fn add(&self, generation: u64, time: f64, data: Option<&[u8]>) {
        let mut state = self.state.lock().unwrap();
        if state.is_closed || state.generation != generation {
            return;
        }
        let mut has_news = false;
        if state.last.is_some_and(|last| time < last - BACKWARDS) {
            state.start_over(&self.track);
            has_news = true;
        }
        state.last = Some(time);
        if state.since.is_some_and(|since| time > since + LONGEST) {
            state.since = None;
            self.track.with(|track| track.cues.end_open(time));
            has_news = true;
        }
        if let Some(data) = data {
            if !state.found && CaptionDecoder::speaks(data) {
                state.found = true;
                has_news = true;
            }
            has_news |= state.found && self.decode(&mut state, time, data);
        }
        drop(state);
        if has_news {
            (self.report)(Ok(()));
        }
    }

    /// Returns whether the screen changed.
    fn decode(&self, state: &mut State, time: f64, data: &[u8]) -> bool {
        if state.decoder.is_none() {
            match CaptionDecoder::new() {
                Ok(decoder) => state.decoder = Some(decoder),
                Err(problem) => {
                    warn(format_args!("closed captions: {problem}"));
                    state.is_closed = true;
                    return false;
                }
            }
        }
        let decoder = state.decoder.as_mut();
        let Some(text) = decoder.and_then(|decoder| decoder.decode(data, time)) else {
            return false;
        };
        state.since = (!text.spans.is_empty()).then_some(time);
        self.track.with(|track| {
            track.cues.end_open(time);
            if !text.spans.is_empty() {
                let text = Content::Text(text);
                track.cues.add(Cue::new(time, f64::INFINITY, text));
            }
            track.cues.forget_before(time - KEPT);
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use test_media::captions::{Command, pairs, triplets};

    use super::super::Subtitles;
    use super::*;

    /// Hands over pictures of 0.04 seconds from a time on, one for each pair.
    fn feed(captions: &Captions, generation: u64, from: f64, commands: &[Command]) {
        for (i, pair) in pairs(commands).into_iter().enumerate() {
            let time = from + i as f64 * 0.04;
            captions.add(generation, time, Some(&triplets(pair)));
        }
    }

    fn words(subtitles: &Subtitles, position: f64) -> String {
        let track = subtitles.track().expect("a track");
        track.describe(position)
    }

    fn open() -> (Subtitles, Arc<Captions>) {
        let subtitles = Subtitles::new(Arc::default(), |_| {});
        let captions = subtitles.captions();
        captions.start(1);
        (subtitles, captions)
    }

    const HELLO: [Command; 2] = [Command::Load("HELLO"), Command::Show];

    #[test]
    fn s_reaches_them_once_they_appear() {
        let (mut subtitles, captions) = open();
        captions.add(1, 0.0, Some(&triplets([0x80, 0x80])));
        subtitles.notice_captions();
        assert!(!subtitles.has_any());
        feed(&captions, 1, 1.0, &HELLO);
        subtitles.notice_captions();
        assert!(subtitles.has_any() && subtitles.name().is_none());
        subtitles.next();
        assert_eq!(subtitles.name(), Some("Closed captions"));
        assert_eq!(words(&subtitles, 2.0), "HELLO");
        subtitles.next();
        assert_eq!(subtitles.name(), None);
        // The next video has them too, and the user chose them.
        subtitles.next();
        subtitles.close();
        assert!(!subtitles.has_any());
        captions.start(2);
        // What the last video still decodes must not appear.
        feed(&captions, 1, 5.0, &HELLO);
        subtitles.notice_captions();
        assert!(!subtitles.has_any());
        subtitles.offer(Vec::new());
        feed(&captions, 2, 0.0, &HELLO);
        subtitles.notice_captions();
        assert_eq!(subtitles.name(), Some("Closed captions"));
    }

    #[test]
    fn a_jump_leaves_nothing_behind() {
        let (mut subtitles, captions) = open();
        feed(&captions, 1, 1.0, &HELLO);
        subtitles.notice_captions();
        subtitles.next();
        assert_eq!(words(&subtitles, 30.0), "HELLO");
        captions.jump(2);
        assert_eq!(words(&subtitles, 30.0), "");
        // Pictures from before the jump are still on their way.
        feed(&captions, 1, 2.0, &HELLO);
        assert_eq!(words(&subtitles, 30.0), "");
        // The half of a caption from before the jump is not continued after it.
        feed(&captions, 2, 20.0, &[Command::Load("HALF")]);
        captions.jump(3);
        feed(&captions, 3, 20.0, &[Command::Show]);
        assert_eq!(words(&subtitles, 21.0), "");
        // Times that start over without a seek, as in damaged files.
        feed(&captions, 3, 30.0, &HELLO);
        captions.add(3, 1.0, None);
        assert_eq!(words(&subtitles, 31.0), "");
        assert!(subtitles.has_any());
    }

    #[test]
    fn the_delay_moves_them_later_only() {
        let (mut subtitles, captions) = open();
        feed(&captions, 1, 1.0, &HELLO);
        subtitles.notice_captions();
        subtitles.next();
        assert_eq!(subtitles.shift(-0.1), 0.0);
        assert_eq!(subtitles.shift(5.0), 5.0);
        assert_eq!(words(&subtitles, 3.0), "");
        assert_eq!(words(&subtitles, 8.0), "HELLO");
        assert_eq!(subtitles.shift(-5.0), 0.0);
    }

    #[test]
    fn what_nothing_erases_goes_away() {
        let (mut subtitles, captions) = open();
        feed(&captions, 1, 1.0, &HELLO);
        subtitles.notice_captions();
        subtitles.next();
        for second in 2..40 {
            captions.add(1, f64::from(second), None);
        }
        assert_eq!(words(&subtitles, 16.0), "HELLO");
        assert_eq!(words(&subtitles, 19.0), "");
    }
}
