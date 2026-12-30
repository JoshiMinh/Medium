// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What a video or music file is made of, and why some of it can't be played. Gathered when the
//! file opens, and told to the user in the details panel, in a note, or instead of the file.

use medium_core::i18n::trf;
use std::sync::Mutex;

use medium_images::details::Row;
use medium_media::{
    AboutStream, AudioDecoder, Error, GpuDevice, Input, Size, Stream, VideoDecoder,
};

use crate::player::SoundTrack;
use crate::sound;

/// A part of the file.
#[derive(Clone, Copy)]
enum Part {
    Picture,
    Sound,
}

#[derive(Default)]
struct Problems {
    all: Vec<String>,
    /// How many of them `news` gave out.
    told: usize,
}

#[derive(Default)]
pub struct About {
    container: String,
    bit_rate: u64,
    video: Option<AboutStream>,
    /// One for each sound track of the player, in its order. Only the main one if it has none.
    sounds: Vec<AboutStream>,
    problems: Mutex<Problems>,
}

/// A decoder for the video, or nothing and a note of why.
pub fn video_decoder(
    stream: Stream,
    device: Option<GpuDevice>,
    about: &About,
) -> Option<(VideoDecoder, Option<Size>)> {
    let (size, codec) = (stream.size(), stream.codec_name());
    if !stream.has_decoder() {
        about.add(without_decoder(Part::Picture, &codec));
        return None;
    }
    match VideoDecoder::new(stream, device) {
        Ok(decoder) => Some((decoder, size)),
        Err(error) => {
            about.add(failed(Part::Picture, &codec, Some(error)));
            None
        }
    }
}

/// The same for the sound.
pub fn sound_decoder(stream: Stream, about: &About) -> Option<AudioDecoder> {
    let codec = stream.codec_name();
    if !stream.has_decoder() {
        about.add(without_decoder(Part::Sound, &codec));
        return None;
    }
    match sound::decoder(stream) {
        Ok(decoder) => Some(decoder),
        Err(error) => {
            about.add(failed(Part::Sound, &codec, Some(error)));
            None
        }
    }
}

fn name(part: Part) -> &'static str {
    match part {
        Part::Picture => "picture",
        Part::Sound => "sound",
    }
}

fn without_decoder(part: Part, codec: &str) -> String {
    let part = name(part);
    format!("the {part} can't be played: it is {codec}, and Medium has no decoder for that")
}

fn failed(part: Part, codec: &str, error: Option<Error>) -> String {
    let part = name(part);
    let reason = error.map_or("nothing came out of the decoder".into(), |e| {
        e.in_plain_words()
    });
    format!(
        "the {part} ({codec}) could not be decoded, probably because the file is damaged: {reason}"
    )
}

impl About {
    pub fn of(
        input: &Input,
        video: Option<&Stream>,
        tracks: &[SoundTrack],
        main_sound: Option<&Stream>,
    ) -> Self {
        let mut sounds: Vec<_> = tracks.iter().map(|t| input.about(&t.stream)).collect();
        if sounds.is_empty() {
            sounds.extend(main_sound.map(|stream| input.about(stream)));
        }
        Self {
            container: input.container(),
            bit_rate: input.bit_rate(),
            video: video.map(|stream| input.about(stream)),
            sounds,
            problems: Mutex::default(),
        }
    }

    fn add(&self, problem: String) {
        let mut problems = self.problems.lock().unwrap();
        if !problems.all.contains(&problem) {
            problems.all.push(problem);
        }
    }

    /// Not one picture could be decoded.
    pub fn no_picture(&self, error: Option<Error>) {
        let codec = self.video.as_ref().map_or("", |video| &video.codec);
        self.add(failed(Part::Picture, codec, error));
    }

    /// Not one piece of sound could be decoded.
    pub fn no_sound(&self, error: Option<Error>) {
        let codec = self.sounds.first().map_or("", |sound| &sound.codec);
        self.add(failed(Part::Sound, codec, error));
    }

    /// What was not said yet, if anything.
    pub fn news(&self) -> Option<String> {
        let mut problems = self.problems.lock().unwrap();
        let new = problems.all[problems.told..].join(". ");
        problems.told = problems.all.len();
        (!new.is_empty()).then_some(new)
    }

    /// For a file of which nothing can be played.
    pub fn why_nothing_plays(&self) -> String {
        let problems = self.problems.lock().unwrap();
        match problems.all.is_empty() {
            true => "there is no video or sound in this file".into(),
            false => problems.all.join(". "),
        }
    }

    /// The lines of the panel. `sound` is the track in use, if sound plays.
    pub fn rows(&self, sound: Option<usize>, decoder: &str, dropped: u32) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |label, value: String| {
            if !value.is_empty() {
                rows.push((label, value));
            }
        };
        add("Container", self.container.clone());
        add("Bit rate", rate(self.bit_rate));
        if let Some(video) = &self.video {
            add("Video", codec(video));
            if video.width > 0 && video.height > 0 {
                let (width, height) = (video.width, video.height);
                add("Resolution", trf("{} × {} pixels", &[&width, &height]));
            }
            add("Frame rate", frame_rate(video.frame_rate));
            add("Video rate", rate(video.bit_rate));
            add("Decoder", decoder.into());
            add("Dropped", trf("{} pictures", &[&dropped]));
        }
        let track = sound.unwrap_or(0);
        if let Some(audio) = self.sounds.get(track) {
            add("Sound", codec(audio));
            if audio.sample_rate > 0 {
                add("Sample rate", format!("{} Hz", audio.sample_rate));
            }
            add("Channels", channels(audio.channels, &audio.layout));
            add("Sound rate", rate(audio.bit_rate));
            if self.video.is_none() && sound.is_some() {
                add("Decoder", "software".into());
            }
        }
        for problem in &self.problems.lock().unwrap().all {
            add("Problem", problem.clone());
        }
        rows
    }
}

fn codec(stream: &AboutStream) -> String {
    match stream.profile.as_str() {
        "" => stream.codec.clone(),
        profile => format!("{}, {profile} profile", stream.codec),
    }
}

/// Empty if it is not known.
fn rate(bits: u64) -> String {
    match bits {
        0 => String::new(),
        1..1_000_000 => format!("{} kbit/s", (bits + 500) / 1000),
        _ => format!("{:.1} Mbit/s", bits as f64 / 1e6),
    }
}

/// Such as 25 or 23.976.
fn frame_rate(rate: f64) -> String {
    if rate.is_nan() || rate <= 0.0 {
        return String::new();
    }
    let text = format!("{rate:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} per second")
}

fn channels(count: u32, layout: &str) -> String {
    match (count, layout) {
        (0, _) => String::new(),
        (count, "") => count.to_string(),
        (count, layout) => format!("{count} ({layout})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_for_people() {
        assert_eq!(rate(0), "");
        assert_eq!(rate(191_800), "192 kbit/s");
        assert_eq!(rate(8_240_000), "8.2 Mbit/s");
        assert_eq!(frame_rate(25.0), "25 per second");
        assert_eq!(frame_rate(24000.0 / 1001.0), "23.976 per second");
        assert_eq!(frame_rate(f64::NAN), "");
        assert_eq!(channels(6, "5.1"), "6 (5.1)");
        assert_eq!(channels(2, ""), "2");
    }

    #[test]
    fn what_a_file_doesnt_say_is_left_out() {
        assert_eq!(About::default().rows(None, "", 0), []);
    }

    #[test]
    fn a_problem_is_told_once_and_stays_in_the_panel() {
        let about = About::default();
        assert_eq!(
            about.why_nothing_plays(),
            "there is no video or sound in this file"
        );
        about.add(without_decoder(Part::Picture, "an unknown codec (ZZZZ)"));
        about.add(without_decoder(Part::Picture, "an unknown codec (ZZZZ)"));
        let news = about.news().unwrap();
        assert!(
            news.contains("ZZZZ") && news.contains("no decoder"),
            "{news}"
        );
        assert_eq!(about.news(), None);
        assert_eq!(about.why_nothing_plays(), news);
        assert_eq!(about.rows(None, "", 0), [("Problem", news)]);
    }
}
