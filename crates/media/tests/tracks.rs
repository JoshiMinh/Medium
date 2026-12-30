// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Changes the sound track while a file is read.

use medium_media::{AudioDecoder, Input, Message, Reader, Seek, Sound, StreamDetails};
use test_media::{Recipe, TRACKS};

const RATE: u32 = 48_000;

/// The tones of the tracks in the files of `TRACKS`.
const TONES: [f64; 3] = [440.0, 880.0, 1760.0];

/// Takes the place of the thread that plays sound.
struct Listener {
    input: Input,
    tracks: Vec<StreamDetails>,
    reader: Reader,
    decoder: AudioDecoder,
    /// Every message that is not a packet.
    messages: Vec<String>,
}

/// A piece of sound without gaps.
struct Heard {
    start: f64,
    end: f64,
    tone: f64,
}

impl Listener {
    fn new(recipe: &Recipe) -> Self {
        let path = recipe.file().expect("make the test file");
        let input = Input::open(&path).unwrap();
        let tracks = input.sounds();
        let video = input.video().unwrap().map(|stream| stream.index);
        let others: Vec<usize> = tracks[1..].iter().map(|track| track.index).collect();
        let read = Input::open(&path).unwrap();
        Self {
            reader: Reader::start(read, video, Some(tracks[0].index), &others),
            decoder: Self::decoder(&input, &tracks, 0),
            input,
            tracks,
            messages: Vec::new(),
        }
    }

    fn decoder(input: &Input, tracks: &[StreamDetails], track: usize) -> AudioDecoder {
        let stream = input.stream(tracks[track].index).unwrap();
        AudioDecoder::new(stream, RATE, 1).unwrap()
    }

    fn switch(&self, track: usize, time: f64) {
        let decoder = Self::decoder(&self.input, &self.tracks, track);
        self.reader.switch(decoder, track as u64, time);
    }

    /// Listens up to a time or the end. Starts anew when another track or place follows.
    fn listen(&mut self, until: f64) -> Heard {
        let (mut start, mut samples) = (None, Vec::new());
        loop {
            match self.decoder.decode().unwrap() {
                Sound::Samples(piece) => {
                    let start = *start.get_or_insert(piece.time);
                    let end = start + samples.len() as f64 / RATE as f64;
                    let gap = (piece.time - end).abs();
                    assert!(gap < 0.002, "a gap of {gap} s at {end}");
                    samples.extend(piece.data);
                    if start + samples.len() as f64 / (RATE as f64) < until {
                        continue;
                    }
                }
                Sound::End if start.is_some() => {}
                // After the end, only a change or a seek can follow.
                Sound::End | Sound::NeedsPacket => {
                    match self.reader.take(self.decoder.stream()) {
                        Message::Packet(packet) => self.decoder.push(Some(packet)),
                        Message::End => self.decoder.push(None),
                        Message::Seeked(seek) => {
                            self.messages.push(format!("seek to {}", seek.time));
                            self.decoder.flush();
                            (start, samples) = (None, Vec::new());
                        }
                        Message::Switched { decoder, number } => {
                            self.messages.push(format!("track {number}"));
                            self.decoder = *decoder;
                            (start, samples) = (None, Vec::new());
                        }
                        Message::Stopped => panic!("nobody stopped it"),
                    }
                    continue;
                }
            }
            let start = start.expect("some sound");
            return Heard {
                start,
                end: start + samples.len() as f64 / RATE as f64,
                tone: tone(&samples),
            };
        }
    }
}

/// The frequency. Leaves out faint noise, which some codecs add where a file starts and ends.
fn tone(samples: &[f32]) -> f64 {
    let (mut was_low, mut rises) = (false, Vec::new());
    for (i, value) in samples.iter().enumerate() {
        if *value < -0.05 {
            was_low = true;
        } else if *value > 0.05 && std::mem::take(&mut was_low) {
            rises.push(i);
        }
    }
    let length = rises[rises.len() - 1] - rises[0];
    (rises.len() - 1) as f64 * RATE as f64 / length as f64
}

fn assert_tone(heard: &Heard, track: usize) {
    let error = (heard.tone / TONES[track] - 1.0).abs();
    assert!(error < 0.03, "{} Hz instead of track {track}", heard.tone);
}

#[test]
fn another_track_goes_on_from_the_same_place() {
    for recipe in &TRACKS {
        let mut listener = Listener::new(recipe);
        assert_eq!(listener.tracks.len(), 3, "{}", recipe.name);
        assert_tone(&listener.listen(3.0), 0);
        for (track, time) in [(1, 2.5), (2, 5.5), (0, 8.5)] {
            // Up to half a second is decoded but not yet heard.
            listener.switch(track, time);
            let heard = listener.listen(time + 3.5);
            assert_tone(&heard, track);
            assert!(heard.start <= time, "{}: starts late", recipe.name);
            assert!(heard.start > time - 1.0, "{}: starts early", recipe.name);
        }
        assert_eq!(listener.messages, ["track 1", "track 2", "track 0"]);
    }
}

#[test]
fn changes_and_seeks_can_meet() {
    for recipe in &TRACKS {
        let mut listener = Listener::new(recipe);
        listener.listen(1.0);
        let seek = |generation, time| Seek { generation, time };
        // Both come before anyone looks.
        listener.switch(1, 0.8);
        listener.reader.seek(seek(1, 8.0));
        let heard = listener.listen(9.0);
        assert_tone(&heard, 1);
        assert!(heard.start <= 8.0, "{}", recipe.name);
        // The seek is long done, so the next track must not go back to it.
        listener.switch(2, 8.8);
        assert_tone(&listener.listen(10.0), 2);
        // Back and forth, also at once.
        listener.reader.seek(seek(2, 3.0));
        listener.switch(0, 3.0);
        listener.switch(1, 3.0);
        assert_tone(&listener.listen(5.0), 1);
        let expected = [
            "track 1",
            "seek to 8",
            "track 2",
            "track 0",
            "track 1",
            "seek to 3",
        ];
        assert_eq!(listener.messages, expected, "{}", recipe.name);
    }
}

#[test]
fn a_track_can_change_near_the_end() {
    for recipe in &TRACKS {
        let mut listener = Listener::new(recipe);
        let end = listener.listen(f64::INFINITY).end;
        listener.switch(1, end - 0.4);
        let heard = listener.listen(f64::INFINITY);
        assert_tone(&heard, 1);
        assert!(heard.start <= end - 0.4 && (heard.end - end).abs() < 0.1);
    }
}
