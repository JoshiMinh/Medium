// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Which subtitles a video has, which of them are visible, and the threads that read them.

mod captions;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use medium_core::{folder, formats, languages};
use medium_media::{Input, StreamDetails, SubtitleReader};
use medium_render::Overlay;
use medium_styled::{Drawing, Script, View};
use medium_subtitles::{Content, Cues};

use crate::messages::warn;
use crate::names;
use crate::stage::Stage;

pub use captions::Captions;

/// How far reading starts before the wanted time, in seconds. Few subtitles are visible longer.
const BEFORE: f64 = 10.0;

/// How far it reads ahead.
const AHEAD: f64 = 30.0;

/// Drawn subtitles take a few hundred kilobytes each. With more than this, no more are read ahead.
const MOST_BYTES: usize = 32 << 20;

/// The longest time until a thread notices that nobody needs it any more.
const LONGEST_WAIT: Duration = Duration::from_secs(2);

/// Subtitles this close to the current position, in seconds, may already be drawn without them.
const NEAR: f64 = 1.0;

/// The visible subtitles, shared by the thread that reads them and the interface.
#[derive(Default)]
pub struct Track {
    state: Mutex<State>,
    /// Draws them if they have styles that the interface doesn't know. Drawing can take long, so
    /// this is locked apart from the rest.
    script: Mutex<Option<Script>>,
}

#[derive(Default)]
struct State {
    cues: Cues,
    /// How much later than their time they appear, in seconds.
    delay: f64,
    /// There is a script, so the interface has nothing to draw.
    is_styled: bool,
    /// How the script draws them. Unknown until the interface says it.
    view: Option<View>,
}

/// Two are the same only if they are one.
impl PartialEq for Track {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Track {
    fn with<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        work(&mut self.state.lock().unwrap())
    }

    /// What the interface shows at a position in the video.
    pub fn at(&self, position: f64) -> Vec<Arc<Content>> {
        self.with(|state| match state.is_styled {
            true => Vec::new(),
            false => state.cues.at(position - state.delay),
        })
    }

    /// Lets a script draw them from now on.
    fn set_script(&self, script: Script) {
        *self.script.lock().unwrap() = Some(script);
        self.with(|state| state.is_styled = true);
    }

    fn with_script(&self, work: impl FnOnce(&mut Script)) {
        if let Some(script) = &mut *self.script.lock().unwrap() {
            work(script);
        }
    }

    fn bytes(&self) -> usize {
        let mut bytes = self.with(|state| state.cues.bytes());
        self.with_script(|script| bytes += script.bytes());
        bytes
    }

    /// Says how large styled subtitles are drawn. Returns whether that changes them.
    pub fn set_view(&self, view: View) -> bool {
        self.with(|state| state.view.replace(view) != Some(view) && state.is_styled)
    }

    /// Draws styled subtitles for a position in the video. Returns nothing if they look the same
    /// as the time before.
    fn draw(&self, position: f64) -> Option<Option<Overlay>> {
        let (view, delay) = self.with(|state| (state.view, state.delay));
        let view = view?;
        let mut script = self.script.lock().unwrap();
        let drawn = script.as_mut()?.draw(position - delay, &view)?;
        Some(drawn.map(|drawing| overlay(drawing, view.size)))
    }

    /// The words at a position, for the numbers that `--stats` prints.
    pub fn describe(&self, position: f64) -> String {
        let contents = self.with(|state| state.cues.at(position - state.delay));
        let words = contents.iter().map(|content| match &**content {
            Content::Text(text) => text.plain().replace('\n', " / "),
            Content::Image(image) => format!("a drawing of {} x {}", image.width, image.height),
        });
        words.collect::<Vec<_>>().join(" | ")
    }

    /// The position where that changes.
    pub fn next_change(&self, position: f64) -> Option<f64> {
        self.with(|state| {
            if state.is_styled {
                return None;
            }
            let next = state.cues.next_change(position - state.delay)?;
            Some(next + state.delay)
        })
    }
}

fn overlay(drawing: Drawing, (width, height): (u32, u32)) -> Overlay {
    let part = |length: u32, whole: u32| f64::from(length) / f64::from(whole);
    Overlay {
        place: [
            part(drawing.x, width),
            part(drawing.y, height),
            part(drawing.width, width),
            part(drawing.height, height),
        ],
        width: drawing.width,
        height: drawing.height,
        pixels: drawing.pixels,
    }
}

/// Subtitles that the user can choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub name: String,
    source: Source,
    /// Visible unless the user wants something else.
    is_wanted: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Source {
    /// A file that consists of text.
    Text(PathBuf),
    /// Inside a video, or in the file of a disc, which is all that `is_alone` contains.
    Stream {
        path: PathBuf,
        index: usize,
        is_alone: bool,
    },
    /// Inside the pictures. They arrive with playback, so nothing reads them.
    Captions,
}

/// Finds all subtitles of a video: files beside it, others that the user added, and those inside.
/// Has to look at the folder, so it can take a moment.
pub fn find(video: &Path, inside: &[StreamDetails], added: &[PathBuf]) -> Vec<Choice> {
    let beside = folder::subtitles_of(video);
    let beside = beside.iter().filter(|path| !added.contains(path));
    let files = beside.chain(added);
    let files = files.flat_map(|path| open(path, video));
    let inside = inside.iter().enumerate().map(|(i, stream)| Choice {
        name: names::of_stream(stream, i),
        source: Source::Stream {
            path: video.into(),
            index: stream.index,
            is_alone: false,
        },
        is_wanted: stream.is_wanted,
    });
    let mut choices = Vec::new();
    for choice in files.chain(inside) {
        let choice = choice.named_apart_from(&choices);
        choices.push(choice);
    }
    choices
}

impl Choice {
    fn named_apart_from(mut self, others: &[Self]) -> Self {
        let is_taken = |name: &str| others.iter().any(|other| other.name == name);
        self.name = names::unique(self.name, is_taken);
        self
    }
}

/// What a file offers. That of a disc can hold several languages.
pub fn open(path: &Path, video: &Path) -> Vec<Choice> {
    let name = file_name(path, video);
    let choice = |name, source| Choice {
        name,
        source,
        is_wanted: true,
    };
    if !formats::has_drawn_subtitles(path) {
        return vec![choice(name, Source::Text(path.into()))];
    }
    // The other file of the pair has no times.
    let is_sub = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sub"));
    let path = if is_sub {
        path.with_extension("idx")
    } else {
        path.into()
    };
    let streams = Input::open(&path).map(|input| input.subtitles());
    let streams = streams.unwrap_or_default();
    let has_many = streams.len() > 1;
    let describe = |(i, stream): (usize, StreamDetails)| {
        let source = Source::Stream {
            path: path.clone(),
            index: stream.index,
            is_alone: true,
        };
        let name = if has_many {
            names::of_stream(&stream, i)
        } else {
            name.clone()
        };
        choice(name, source)
    };
    streams.into_iter().enumerate().map(describe).collect()
}

/// The name for a file: what it adds to that of the video, or all of it.
fn file_name(path: &Path, video: &Path) -> String {
    let label = folder::label(path, video).unwrap_or_default();
    let (first, rest) = label.split_once('.').unwrap_or((&label, ""));
    let known =
        languages::name(first).and_then(|_| names::describe(first, &rest.replace('.', ", ")));
    let whole = || {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into()
    };
    known.unwrap_or_else(whole)
}

/// What the user last asked for. Also counts for the next videos.
#[derive(Debug, Default, PartialEq)]
enum Wanted {
    /// Whatever the settings and the files suggest.
    #[default]
    Automatic,
    Named(String),
    Nothing,
}

/// Tells that cues were read, or why not.
type Report = Arc<dyn Fn(Result<(), String>) + Send + Sync>;

pub struct Subtitles {
    stage: Arc<Stage>,
    report: Report,
    choices: Vec<Choice>,
    chosen: Option<(usize, Arc<Track>)>,
    /// The closed captions of the open video. The player fills them.
    captions: Arc<Captions>,
    wanted: Wanted,
    /// Whether any appear before the user asks for them.
    shows: bool,
    /// The language that is better than what the files suggest.
    language: Option<&'static str>,
    delay: f64,
}

impl Subtitles {
    pub fn new(
        stage: Arc<Stage>,
        report: impl Fn(Result<(), String>) + Send + Sync + 'static,
    ) -> Self {
        let report: Report = Arc::new(report);
        Self {
            stage,
            captions: Arc::new(Captions::new(report.clone())),
            report,
            choices: Vec::new(),
            chosen: None,
            wanted: Wanted::Automatic,
            shows: true,
            language: None,
            delay: 0.0,
        }
    }

    /// Says what to show while the user hasn't chosen anything. That counts from now on.
    pub fn prefer(&mut self, shows: bool, language: Option<&'static str>) {
        (self.shows, self.language) = (shows, language);
        self.wanted = Wanted::Automatic;
        let best = self.preferred();
        if best != self.chosen.as_ref().map(|(at, _)| *at) {
            self.choose(best);
        }
    }

    /// Another file is being opened.
    pub fn close(&mut self) {
        self.choices.clear();
        self.captions.close();
        self.give_up();
        self.delay = 0.0;
    }

    /// Takes over what `find` found, and shows the best of it.
    pub fn offer(&mut self, choices: Vec<Choice>) {
        self.choices = choices;
        self.list_captions();
        self.choose(self.preferred());
    }

    /// Where the player puts closed captions.
    pub fn captions(&self) -> Arc<Captions> {
        self.captions.clone()
    }

    /// Offers closed captions once the video turns out to have some, and shows them if the user
    /// chose them for an earlier video.
    pub fn notice_captions(&mut self) {
        if let Some(at) = self.list_captions()
            && self.wanted == Wanted::Named(self.choices[at].name.clone())
        {
            self.choose(Some(at));
        }
    }

    /// Returns where they were added, if they were.
    fn list_captions(&mut self) -> Option<usize> {
        let is_listed = self.choices.iter().any(|c| c.source == Source::Captions);
        if is_listed || !self.captions.found() {
            return None;
        }
        let choice = Choice {
            name: "Closed captions".into(),
            source: Source::Captions,
            is_wanted: false,
        };
        self.choices.push(choice.named_apart_from(&self.choices));
        Some(self.choices.len() - 1)
    }

    /// Adds a file that the user opened, and shows it. Returns whether it has any subtitles.
    pub fn add(&mut self, choices: Vec<Choice>) -> bool {
        // The same file can be opened twice, and it may have changed.
        let is_other = |old: &Choice| choices.iter().all(|new| new.source != old.source);
        self.choices.retain(is_other);
        for choice in choices.iter().rev() {
            let choice = choice.clone().named_apart_from(&self.choices);
            self.choices.insert(0, choice);
        }
        if let Some(first) = choices.first().and(self.choices.first()) {
            self.wanted = Wanted::Named(first.name.clone());
            self.choose(Some(0));
        }
        !choices.is_empty()
    }

    fn preferred(&self) -> Option<usize> {
        let find = |wanted: &dyn Fn(&Choice) -> bool| self.choices.iter().position(wanted);
        let names = self.choices.iter().map(|choice| choice.name.as_str());
        let in_language = |language| names::best_in(language, names.clone());
        let best = || {
            let best = self.language.and_then(in_language);
            let best = best.or_else(|| find(&|choice| choice.is_wanted));
            best.filter(|_| self.shows)
        };
        match &self.wanted {
            Wanted::Nothing => None,
            Wanted::Automatic => best(),
            Wanted::Named(name) => find(&|choice| choice.name == *name).or_else(best),
        }
    }

    /// Goes on to the next subtitles, or to none after the last ones.
    pub fn next(&mut self) {
        let next = self.chosen.as_ref().map_or(0, |(at, _)| at + 1);
        let next = Some(next).filter(|next| *next < self.choices.len());
        self.wanted = match next {
            Some(next) => Wanted::Named(self.choices[next].name.clone()),
            None => Wanted::Nothing,
        };
        self.choose(next);
    }

    /// How much later than usual they appear, in seconds.
    pub fn delay(&self) -> f64 {
        self.delay
    }

    /// The names of all of them, in the order of the list.
    pub fn names(&self) -> Vec<String> {
        self.choices
            .iter()
            .map(|choice| choice.name.clone())
            .collect()
    }

    /// Which of them are visible, counted from 1, or 0 for none.
    pub fn number(&self) -> usize {
        self.chosen.as_ref().map_or(0, |(at, _)| at + 1)
    }

    /// Shows those with this number, or none with 0.
    pub fn pick(&mut self, number: usize) {
        let at = number.checked_sub(1);
        let at = at.filter(|at| *at < self.choices.len());
        self.wanted = match at {
            Some(at) => Wanted::Named(self.choices[at].name.clone()),
            None => Wanted::Nothing,
        };
        self.choose(at);
    }

    /// Hides subtitles that can't be read.
    pub fn give_up(&mut self) {
        self.choose(None);
    }

    fn choose(&mut self, choice: Option<usize>) {
        let owner = self.stage.change_overlays();
        self.chosen = choice.map(|at| {
            let source = self.choices[at].source.clone();
            if source == Source::Captions {
                let track = self.captions.track();
                track.with(|state| state.delay = self.delay);
                return (at, track);
            }
            let track = Arc::new(Track::default());
            track.with(|state| state.delay = self.delay);
            let (weak, stage) = (Arc::downgrade(&track), self.stage.clone());
            let report = self.report.clone();
            std::thread::spawn(move || {
                if let Err(problem) = read(source, &weak, &stage, owner, &*report) {
                    // Nobody wants to know once something else is visible.
                    if weak.strong_count() > 0 {
                        report(Err(problem));
                    }
                }
            });
            (at, track)
        });
    }

    pub fn track(&self) -> Option<Arc<Track>> {
        self.chosen.as_ref().map(|(_, track)| track.clone())
    }

    pub fn has_any(&self) -> bool {
        !self.choices.is_empty()
    }

    /// The name of the visible ones.
    pub fn name(&self) -> Option<&str> {
        let (at, _) = self.chosen.as_ref()?;
        Some(&self.choices[*at].name)
    }

    /// Shows them later, or earlier if negative. Returns the whole delay in seconds.
    pub fn shift(&mut self, seconds: f64) -> f64 {
        // Rounded, so that many small steps end exactly where they should.
        let mut delay = ((self.delay + seconds) * 1000.0).round() / 1000.0;
        // Closed captions come with their pictures, so they can't appear before them.
        let chosen = self
            .chosen
            .as_ref()
            .map(|(at, _)| &self.choices[*at].source);
        if chosen == Some(&Source::Captions) && seconds < 0.0 {
            delay = delay.max(self.delay.min(0.0));
        }
        self.delay = delay;
        if let Some((_, track)) = &self.chosen {
            track.with(|state| state.delay = self.delay);
            self.stage.redo_overlays();
        }
        self.delay
    }
}

/// Fills a track until nobody uses it any more.
fn read(
    source: Source,
    track: &Weak<Track>,
    stage: &Arc<Stage>,
    owner: u64,
    report: &dyn Fn(Result<(), String>),
) -> Result<(), String> {
    match source {
        Source::Captions => Ok(()),
        Source::Text(path) => {
            let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
            if size > medium_subtitles::MOST_BYTES {
                return Err("the file is too large for subtitles".into());
            }
            let bytes = fs::read(&path).map_err(|e| e.to_string())?;
            let cues = medium_subtitles::read(&bytes);
            let script = medium_subtitles::script(&bytes);
            // Styled ones can consist of drawings, without any words.
            let is_styled =
                script.is_some_and(|text| style(Script::read(&text), track, stage, owner));
            let cues = cues.or_else(|problem| match is_styled {
                true => Ok(Vec::new()),
                false => Err(problem),
            })?;
            if let Some(track) = track.upgrade() {
                track.with(|state| state.cues = cues.into());
                report(Ok(()));
            }
            Ok(())
        }
        Source::Stream {
            path,
            index,
            is_alone,
        } => {
            let reader = SubtitleReader::open(&path, index, is_alone).map_err(|e| e.to_string())?;
            if let Some(header) = reader.script() {
                let script = Script::with_header(header, &reader.fonts());
                style(script, track, stage, owner);
            }
            follow(reader, track, stage, report);
            Ok(())
        }
    }
}

/// Draws the subtitles of a track with all their styles from now on. Returns whether that works.
/// Without libass, the interface shows them in its simple way.
fn style(
    script: Result<Script, &'static str>,
    track: &Weak<Track>,
    stage: &Arc<Stage>,
    owner: u64,
) -> bool {
    let script = match script {
        Ok(script) => script,
        Err(problem) => {
            warn(format_args!("subtitles without their styles: {problem}"));
            return false;
        }
    };
    if let Some(track) = track.upgrade() {
        track.set_script(script);
    }
    let (track, stage) = (track.clone(), stage.clone());
    std::thread::spawn(move || {
        let mut last = None;
        while let Some(wanted) = stage.next_overlay(owner) {
            let Some(track) = track.upgrade() else {
                return;
            };
            let started = Instant::now();
            if let Some(drawn) = track.draw(wanted.1) {
                last = drawn.map(Arc::new);
            }
            stage.add_overlay(wanted, last.clone(), started.elapsed());
        }
    });
    true
}

/// Reads what is visible around the current position, and goes with it.
fn follow(
    mut reader: SubtitleReader,
    track: &Weak<Track>,
    stage: &Stage,
    report: &dyn Fn(Result<(), String>),
) {
    // The part of the video that the track covers.
    let (mut start, mut end) = (f64::INFINITY, f64::NEG_INFINITY);
    while let Some(track) = track.upgrade() {
        let (generation, position) = stage.place();
        let position = track.with(|state| (position - state.delay).max(0.0));
        // Reading on is faster than a jump to a place nearby.
        if position < start || position > end + 2.0 * BEFORE {
            start = (position - BEFORE).max(0.0);
            end = start;
            track.with(|state| state.cues.clear());
            track.with_script(Script::clear);
            report(Ok(()));
            if reader.seek(start).is_err() {
                return;
            }
        }
        let mut is_full = track.bytes() > MOST_BYTES;
        if is_full {
            start = start.max(position - BEFORE);
            track.with(|state| state.cues.forget_before(start));
            track.with_script(|script| script.forget_before(start));
            is_full = track.bytes() > MOST_BYTES;
        }
        let ahead = end - position - AHEAD;
        if ahead > 0.0 || is_full {
            drop(track);
            let wait = LONGEST_WAIT.as_secs_f64().min(ahead.max(0.1));
            stage.wait(generation, Duration::from_secs_f64(wait));
            continue;
        }
        // A file that breaks off keeps what was read.
        let Ok(Some(progress)) = reader.read() else {
            end = f64::INFINITY;
            continue;
        };
        end = end.max(progress.time);
        if !progress.events.is_empty() {
            track.with_script(|script| {
                for event in &progress.events {
                    script.add(&event.text, event.start, event.end);
                }
            });
            if progress
                .events
                .iter()
                .any(|event| event.start < position + NEAR)
            {
                stage.redo_overlays();
            }
        }
        if progress.ends_open || !progress.cues.is_empty() {
            track.with(|state| {
                if progress.ends_open {
                    state.cues.end_open(progress.time);
                }
                progress
                    .cues
                    .into_iter()
                    .for_each(|cue| state.cues.add(cue));
            });
            report(Ok(()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(index: usize, language: &str, title: &str) -> StreamDetails {
        StreamDetails {
            index,
            language: language.into(),
            title: title.into(),
            is_wanted: false,
        }
    }

    fn subtitles(choices: &[(&str, bool)]) -> Subtitles {
        let mut subtitles = Subtitles::new(Arc::default(), |_| {});
        subtitles.choices = list(choices);
        subtitles
    }

    fn list(choices: &[(&str, bool)]) -> Vec<Choice> {
        let choice = |(name, is_wanted): &(&str, bool)| Choice {
            name: name.to_string(),
            source: Source::Text(format!("no such folder/{name}").into()),
            is_wanted: *is_wanted,
        };
        choices.iter().map(choice).collect()
    }

    #[test]
    fn names_say_what_people_look_for() {
        let inside = [
            stream(2, "eng", ""),
            stream(3, "eng", "SDH"),
            stream(4, "ger", "German"),
            stream(5, "", "Comments"),
            stream(6, "und", ""),
            stream(7, "eng", ""),
        ];
        let found = find(
            Path::new("nowhere/film.mkv"),
            &inside,
            &["x/Old.srt".into()],
        );
        let names: Vec<_> = found.iter().map(|choice| choice.name.as_str()).collect();
        let expected = [
            "Old.srt",
            "English",
            "English (SDH)",
            "German",
            "Comments",
            "Track 5",
            "English 2",
        ];
        assert_eq!(names, expected);
        for (file, name) in [
            ("film.srt", "film.srt"),
            ("film.en.srt", "English"),
            ("film.pt-BR.forced.srt", "Portuguese (forced)"),
            ("film.final.srt", "film.final.srt"),
        ] {
            assert_eq!(file_name(Path::new(file), Path::new("film.mkv")), name);
        }
    }

    #[test]
    fn shows_what_the_files_suggest_until_the_user_chooses() {
        let mut subtitles = subtitles(&[("English", false), ("German", true)]);
        assert_eq!(subtitles.preferred(), Some(1));
        subtitles.next();
        assert_eq!(subtitles.name(), Some("English"));
        // The next video has them in another place.
        subtitles.close();
        assert!(!subtitles.has_any() && subtitles.track().is_none());
        subtitles.offer(list(&[("German", true), ("English", false)]));
        assert_eq!(subtitles.name(), Some("English"));
        subtitles.offer(list(&[("French", false), ("German", true)]));
        assert_eq!(subtitles.name(), Some("German"));
        subtitles.next();
        assert_eq!(subtitles.name(), None);
        subtitles.offer(list(&[("German", true)]));
        assert_eq!(subtitles.name(), None);
    }

    #[test]
    fn a_file_of_the_user_comes_first() {
        let mut subtitles = subtitles(&[("German", true)]);
        for _ in 0..2 {
            assert!(subtitles.add(list(&[("Mine.srt", true)])));
            assert_eq!(
                subtitles.choices,
                list(&[("Mine.srt", true), ("German", true)])
            );
            assert_eq!(subtitles.name(), Some("Mine.srt"));
        }
        assert!(!subtitles.add(Vec::new()));
        assert_eq!(subtitles.name(), Some("Mine.srt"));
        let mut other = list(&[("Mine.srt", true)]);
        other[0].source = Source::Text("elsewhere/Mine.srt".into());
        subtitles.add(other);
        assert_eq!(subtitles.name(), Some("Mine.srt 2"));
    }

    #[test]
    fn the_settings_decide_until_the_user_chooses() {
        let mut subtitles = subtitles(&[]);
        let found = list(&[
            ("English", true),
            ("German (forced)", false),
            ("German", false),
        ]);
        subtitles.offer(found.clone());
        assert_eq!(subtitles.name(), Some("English"));
        subtitles.prefer(true, Some("German"));
        assert_eq!(subtitles.name(), Some("German"));
        subtitles.prefer(true, Some("French"));
        assert_eq!(subtitles.name(), Some("English"));
        subtitles.prefer(false, Some("German"));
        assert_eq!(subtitles.name(), None);
        // The next video has none either, but the key still brings them.
        subtitles.offer(found.clone());
        assert_eq!(subtitles.name(), None);
        subtitles.next();
        assert_eq!(subtitles.name(), Some("English"));
        subtitles.offer(found);
        assert_eq!(subtitles.name(), Some("English"));
    }

    #[test]
    fn the_delay_stays_exact() {
        let mut subtitles = subtitles(&[]);
        for _ in 0..3 {
            subtitles.shift(0.1);
        }
        assert_eq!(subtitles.shift(0.0), 0.3);
    }
}
