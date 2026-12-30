// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Plays one file: a thread that reads it, and one each that decodes its video and its sound.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use medium_audio::Volume;
use medium_core::formats;
use medium_images::details::Row;
use medium_media::{Error, Input, Reader, Seek, Size, Stream, StreamDetails};
use medium_render::Gpu;

use crate::media_details::{self, About};
use crate::names;
use crate::sound::{self, Sounding};
use crate::stage::Stage;
use crate::subtitles::Captions;
use crate::watching::Watching;

pub struct Settings {
    /// Where to start, in seconds.
    pub time: f64,
    /// Lets the video decoder use the renderer's own device, which is fastest.
    pub share_gpu: bool,
    pub volume: Arc<Volume>,
    /// The name of the sound track the user wants, if the file has it.
    pub sound_track: Option<String>,
    /// Otherwise, a sound track in this language is best.
    pub language: Option<&'static str>,
    /// Takes the closed captions of the pictures.
    pub captions: Arc<Captions>,
}

/// One of the sound tracks of a file.
pub struct SoundTrack {
    name: String,
    pub stream: Stream,
    /// The file asks to play it.
    is_wanted: bool,
}

pub struct Player {
    reader: Arc<Reader>,
    stage: Arc<Stage>,
    /// How the stage calls this file.
    file: u64,
    pub duration: Option<f64>,
    pub has_video: bool,
    pub has_sound: bool,
    pub size: Option<Size>,
    /// Where each chapter starts, in seconds, and its title.
    pub chapters: Vec<(f64, String)>,
    /// The subtitles inside the file.
    pub subtitles: Vec<StreamDetails>,
    /// The words of the song that the tags of the file hold.
    pub lyrics: Vec<String>,
    sounds: Vec<SoundTrack>,
    /// Which of them is used.
    sound: usize,
    threads: Vec<JoinHandle<()>>,
    captions: Arc<Captions>,
    /// The video decoder in use, and what happened to those before it.
    decoder: Arc<Mutex<String>>,
    /// What the file is made of, and what of it can't be played.
    pub about: Arc<About>,
    /// The stage counts dropped pictures over all files.
    dropped_before: u32,
    /// Closing a decoder after its GPU would crash.
    _gpu: Arc<Gpu>,
}

impl Player {
    /// Starts playing a file.
    pub fn open(
        input: Input,
        settings: Settings,
        stage: Arc<Stage>,
        gpu: Arc<Gpu>,
    ) -> Result<Self, String> {
        let video = input.video().map_err(|e| e.to_string())?;
        let best = input.audio().map_err(|e| e.to_string())?;
        let sounds = sound_tracks(&input).map_err(|e| e.to_string())?;
        let named = |track: &SoundTrack| Some(&track.name) == settings.sound_track.as_ref();
        let chosen = sounds.iter().position(named);
        let names = sounds.iter().map(|track| track.name.as_str());
        let in_language = |language| names::best_in(language, names.clone());
        let chosen = chosen.or_else(|| settings.language.and_then(in_language));
        // FFmpeg would take the one with the most data. The first is the main one.
        let chosen = chosen.or_else(|| sounds.iter().position(|track| track.is_wanted));
        let chosen = chosen.unwrap_or(0);
        let sound = match sounds.get(chosen) {
            Some(track) => Some(track.stream.copy().map_err(|e| e.to_string())?),
            // Opening its decoder says what is missing.
            None => best,
        };
        // Decoders open before anything is read, so that a stream without one is left out, and the
        // other one still plays.
        let about = Arc::new(About::of(&input, video.as_ref(), &sounds, sound.as_ref()));
        let device = settings.share_gpu.then(|| gpu.decoder_device()).flatten();
        let video = video.and_then(|stream| {
            let index = stream.index;
            let decoder = media_details::video_decoder(stream, device, &about);
            decoder.map(|(decoder, size)| (decoder, index, size))
        });
        let sound = sound.and_then(|stream| media_details::sound_decoder(stream, &about));
        if video.is_none() && sound.is_none() {
            return Err(about.why_nothing_plays());
        }
        let others = sounds.iter().map(|track| track.stream.index);
        let others: Vec<usize> = others
            .filter(|index| sound.as_ref().is_some_and(|sound| sound.stream() != *index))
            .collect();
        let watched = video.as_ref().map(|(_, index, _)| *index);
        let heard = sound.as_ref().map(|decoder| decoder.stream());
        let (time, duration) = (settings.time, input.duration());
        let subtitles = input.subtitles();
        let chapters = input.chapters();
        let lyrics = input.tags(formats::is_lyrics_tag, medium_subtitles::MOST_LYRICS_BYTES);
        let seek = stage.open(time, video.is_some(), sound.is_some());
        let captions = settings.captions;
        captions.start(seek.generation);
        let mut player = Self {
            reader: Arc::new(Reader::start(input, watched, heard, &others)),
            stage,
            file: seek.generation,
            duration,
            has_video: video.is_some(),
            has_sound: sound.is_some(),
            size: video.as_ref().and_then(|(_, _, size)| *size),
            chapters,
            subtitles,
            lyrics,
            sounds,
            sound: chosen,
            threads: Vec::new(),
            captions,
            decoder: Arc::default(),
            about: about.clone(),
            dropped_before: 0,
            _gpu: gpu.clone(),
        };
        player.dropped_before = player.stage.stats().dropped;
        if time > 0.0 {
            player.reader.seek(seek);
        }
        if let Some((decoder, index, _)) = video {
            let (reader, stage) = (player.reader.clone(), player.stage.clone());
            let description = player.decoder.clone();
            let captions = player.captions.clone();
            let task = Watching::new(decoder, index, seek, reader, stage, description, captions);
            let task = task.reporting_to(about.clone());
            let ends = player.stage.clone();
            let file = seek.generation;
            player.start("video", move || task.run(), move || ends.end_video(file))?;
        }
        if let Some(decoder) = sound {
            let (reader, stage) = (player.reader.clone(), player.stage.clone());
            let track = stage.interrupt_sound();
            let task = Sounding::new(decoder, about, seek, reader, stage, settings.volume, track);
            let ends = player.stage.clone();
            let file = seek.generation;
            player.start("sound", move || task.run(), move || ends.end_sound(file))?;
        }
        Ok(player)
    }

    /// With `failed`, a panic in the work ends its part of the file, so that the rest goes on.
    fn start(
        &mut self,
        name: &str,
        work: impl FnOnce() + Send + 'static,
        failed: impl FnOnce() + Send + 'static,
    ) -> Result<(), String> {
        let guarded = move || {
            if catch_unwind(AssertUnwindSafe(work)).is_err() {
                failed();
            }
        };
        let thread = std::thread::Builder::new().name(name.into()).spawn(guarded);
        self.threads.push(thread.map_err(|e| e.to_string())?);
        Ok(())
    }

    /// Continues from another time, or from the nearest one that the file has.
    pub fn seek(&self, time: f64) {
        let last = self.duration.unwrap_or(f64::INFINITY);
        self.jump(self.stage.seek(time.min(last).max(0.0)));
    }

    /// Goes to the picture before the one on the screen, if that is after `earliest`.
    pub fn step_back(&self, earliest: f64) {
        if let Some(seek) = self.stage.step_back(earliest) {
            self.jump(seek);
        }
    }

    fn jump(&self, seek: Seek) {
        // At once, so that no caption from before the jump stays on the screen.
        self.captions.jump(seek.generation);
        self.reader.seek(seek);
    }

    pub fn has_sound_choice(&self) -> bool {
        self.sounds.len() > 1
    }

    /// The name of the sound track in use.
    pub fn sound_track(&self) -> Option<&str> {
        self.sounds.get(self.sound).map(|track| track.name.as_str())
    }

    /// Goes on with the next sound track, and with the first one after the last. The pictures don't
    /// stop for it.
    pub fn next_sound_track(&mut self) -> Result<(), String> {
        self.choose_sound_track((self.sound + 1) % self.sounds.len().max(1))
    }

    /// The names of the sound tracks, and which of them plays.
    pub fn sound_tracks(&self) -> (Vec<String>, usize) {
        let names = self.sounds.iter().map(|track| track.name.clone());
        (names.collect(), self.sound)
    }

    /// Plays a sound track, counted from 0.
    pub fn choose_sound_track(&mut self, next: usize) -> Result<(), String> {
        if next == self.sound || next >= self.sounds.len() || !self.has_sound_choice() {
            return Ok(());
        }
        let decoder = self.sounds[next].stream.copy().and_then(sound::decoder);
        let decoder = decoder.map_err(|e| e.to_string())?;
        self.sound = next;
        let number = self.stage.interrupt_sound();
        self.reader.switch(decoder, number, self.stage.position());
        Ok(())
    }

    pub fn decoder(&self) -> String {
        self.decoder.lock().unwrap().clone()
    }

    /// The lines of the details panel about this file.
    pub fn details(&self) -> Vec<Row> {
        let sound = self.has_sound.then_some(self.sound);
        let dropped = self.stage.stats().dropped - self.dropped_before;
        self.about.rows(sound, &self.decoder(), dropped)
    }
}

fn sound_tracks(input: &Input) -> Result<Vec<SoundTrack>, Error> {
    let details = input.sounds();
    let names = names::of_streams(&details).into_iter();
    let track = |(name, details): (String, StreamDetails)| {
        let stream = input.stream(details.index)?;
        Ok(SoundTrack {
            name,
            stream,
            is_wanted: details.is_wanted,
        })
    };
    names.zip(details).map(track).collect()
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stage.close(self.file);
        self.reader.stop();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
