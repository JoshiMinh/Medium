// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Samples on their way to the sound device, and which moment of the file is heard now.
//!
//! One thread writes samples and the device's callback reads them. The callback must never wait,
//! so everything they share is atomic. Samples are counted in frames: one value per channel.

use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64};
use std::time::{Duration, Instant};

/// Seconds of sound that fit. Enough to survive a busy computer.
const CAPACITY: f64 = 0.5;

/// Device timestamps jitter a little. Larger differences are real, smaller ones are averaged.
const REAL_CHANGE: i64 = 20_000; // Microseconds.
const AVERAGING: i64 = 32;

pub struct Timeline {
    rate: u32,
    channels: usize,
    /// The bits of `f32` values, used in a circle.
    samples: Box<[AtomicU32]>,
    written: AtomicU64,
    read: AtomicU64,
    /// The first frame of the file whose time is told, since the last restart or `follow`.
    start: AtomicU64,
    /// The first frame after the last restart. Earlier ones must not be heard.
    floor: AtomicU64,
    /// The bits of the time in the file of that frame.
    start_time: AtomicU64,
    /// The bits of how many seconds of the file a second of its samples lasts.
    speed: AtomicU64,
    playing: AtomicBool,
    /// Goes up when `anchor` becomes invalid.
    epoch: AtomicU32,
    /// When frame 0 would have been heard, in microseconds after `origin`, above 8 bits of the
    /// epoch it was measured in. Any later frame follows from it.
    anchor: AtomicI64,
    origin: Instant,
    /// How often the device needed sound and there was none.
    gaps: AtomicU32,
    finished: AtomicBool,
    /// Microseconds from a callback until its first sample is heard, when last measured.
    delay: AtomicU32,
}

/// What only the callback knows.
#[derive(Default)]
pub(crate) struct Reading {
    epoch: u32,
    /// Microseconds, as in `Timeline::anchor`.
    anchor: Option<i64>,
}

impl Timeline {
    pub(crate) fn new(rate: u32, channels: usize) -> Self {
        let frames = (rate as f64 * CAPACITY) as usize;
        Self {
            rate,
            channels,
            samples: (0..frames * channels).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
            start: AtomicU64::new(0),
            floor: AtomicU64::new(0),
            start_time: AtomicU64::new(0),
            speed: AtomicU64::new(1.0f64.to_bits()),
            playing: AtomicBool::new(false),
            epoch: AtomicU32::new(0),
            anchor: AtomicI64::new(-1),
            origin: Instant::now(),
            gaps: AtomicU32::new(0),
            finished: AtomicBool::new(false),
            delay: AtomicU32::new(0),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// How often there was no sound in time since the last call.
    pub fn take_gaps(&self) -> u32 {
        self.gaps.swap(0, Relaxed)
    }

    /// Everything was written, so running out of samples is no gap. Lasts until a restart.
    pub fn finish(&self) {
        self.finished.store(true, Release);
    }

    /// Stops, forgets all waiting samples, and continues with samples from another time, which
    /// were made for a playback speed. Only the writing thread may call it.
    pub fn restart(&self, time: f64, speed: f64) {
        self.speed.store(speed.to_bits(), Relaxed);
        self.playing.store(false, Release);
        self.finished.store(false, Relaxed);
        self.start_time.store(time.to_bits(), Relaxed);
        self.start.store(self.written.load(Relaxed), Relaxed);
        self.floor.store(self.written.load(Relaxed), Relaxed);
        self.epoch.fetch_add(1, Release);
    }

    /// Continues with samples of another file, after all that are still waiting. The sound goes on
    /// without a gap, and until they have been heard, the position is before `time`. Only the
    /// writing thread may call it.
    pub fn follow(&self, time: f64, speed: f64) {
        self.speed.store(speed.to_bits(), Relaxed);
        self.finished.store(false, Relaxed);
        self.start_time.store(time.to_bits(), Relaxed);
        self.start.store(self.written.load(Relaxed), Relaxed);
        self.epoch.fetch_add(1, Release);
    }

    pub fn play(&self) {
        self.epoch.fetch_add(1, Release);
        self.playing.store(true, Release);
    }

    /// Takes effect with the next callback. Sound already given to the device is still heard.
    pub fn pause(&self) {
        self.playing.store(false, Release);
    }

    /// Seconds until sound is heard after the device took it.
    pub fn delay(&self) -> f64 {
        self.delay.load(Relaxed) as f64 / 1e6
    }

    /// Adds as many samples as fit and returns how many it took. Only the writing thread may
    /// call it.
    pub fn write(&self, samples: &[f32]) -> usize {
        let written = self.written.load(Relaxed);
        let free = self.samples.len() - self.waiting() as usize * self.channels;
        let count = samples.len().min(free) / self.channels * self.channels;
        let first = written as usize * self.channels;
        for (i, sample) in samples[..count].iter().enumerate() {
            let place = &self.samples[(first + i) % self.samples.len()];
            place.store(sample.to_bits(), Relaxed);
        }
        let written = written + (count / self.channels) as u64;
        self.written.store(written, Release);
        count
    }

    /// Frames that were written but not yet given to the device, stale ones included.
    fn waiting(&self) -> u64 {
        self.written.load(Acquire) - self.read.load(Acquire)
    }

    /// Seconds of sound that will still be played.
    pub fn buffered(&self) -> f64 {
        let from = self.read.load(Acquire).max(self.start.load(Relaxed));
        (self.written.load(Acquire) - from) as f64 / self.rate as f64
    }

    /// The time in the file that is heard now. Stands still while there is nothing to play.
    pub fn position(&self, now: Instant) -> f64 {
        let start = self.start.load(Relaxed);
        let seconds = |frames: u64| frames as f64 / self.rate as f64;
        let time = f64::from_bits(self.start_time.load(Relaxed));
        let speed = f64::from_bits(self.speed.load(Relaxed));
        let given = seconds(self.read.load(Acquire).max(start) - start);
        let anchor = self.anchor.load(Acquire);
        if anchor as u8 != self.epoch.load(Acquire) as u8 {
            // Told to play, but the device has not asked for samples yet. It will soon, and then
            // they still need this long.
            let delay = match self.playing.load(Acquire) {
                true => self.delay(),
                false => 0.0,
            };
            return time + (given - delay) * speed;
        }
        let since = self.micros(now) - (anchor >> 8);
        let heard = since as f64 / 1e6 - seconds(start);
        // Before the first frame of a file that follows another, nothing of it was heard.
        let heard = match start > self.floor.load(Relaxed) {
            true => heard.max(0.0),
            false => heard,
        };
        time + given.min(heard) * speed
    }

    fn micros(&self, at: Instant) -> i64 {
        at.saturating_duration_since(self.origin).as_micros() as i64
    }

    /// Runs in the device's callback. The first sample is heard `delay` after `now`.
    pub(crate) fn read(
        &self,
        reading: &mut Reading,
        now: Instant,
        delay: Duration,
        mut give: impl FnMut(usize, f32),
        count: usize,
    ) {
        // `playing` first: if it is set, the epoch is at least as new.
        let playing = self.playing.load(Acquire);
        let epoch = self.epoch.load(Acquire);
        let mut read = self.read.load(Relaxed);
        if epoch != reading.epoch {
            *reading = Reading {
                epoch,
                anchor: None,
            };
            read = read.max(self.floor.load(Relaxed));
            self.read.store(read, Release);
        }
        let wanted = count / self.channels;
        let frames = match playing {
            true => wanted.min((self.written.load(Acquire) - read) as usize),
            false => 0,
        };
        let used = frames * self.channels;
        let first = read as usize * self.channels;
        for i in 0..used {
            let bits = self.samples[(first + i) % self.samples.len()].load(Relaxed);
            give(i, f32::from_bits(bits));
        }
        for i in used..count {
            give(i, 0.0);
        }
        if frames > 0 {
            self.delay.store(delay.as_micros() as u32, Relaxed);
            let before = (read as f64 / self.rate as f64 * 1e6) as i64;
            let measured = self.micros(now) + delay.as_micros() as i64 - before;
            let anchor = match reading.anchor {
                Some(old) if (measured - old).abs() < REAL_CHANGE => {
                    old + (measured - old) / AVERAGING
                }
                _ => measured,
            };
            reading.anchor = Some(anchor);
            let packed = (anchor << 8) | (epoch as u8 as i64);
            self.anchor.store(packed, Release);
            self.read.store(read + frames as u64, Release);
        }
        if playing && frames < wanted {
            reading.anchor = None; // What follows is heard later than planned.
            if !self.finished.load(Acquire) {
                self.gaps.fetch_add(1, Relaxed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELAY: Duration = Duration::from_millis(30);

    /// A device with 1000 frames per second and two channels, so a frame is a millisecond.
    struct Device {
        timeline: Timeline,
        reading: Reading,
        now: Instant,
    }

    impl Device {
        fn new() -> Self {
            let timeline = Timeline::new(1000, 2);
            Self {
                now: timeline.origin,
                timeline,
                reading: Reading::default(),
            }
        }

        fn write(&self, frames: usize, value: f32) -> usize {
            self.timeline.write(&vec![value; frames * 2]) / 2
        }

        /// Lets ten milliseconds pass and returns what the device received.
        fn tick(&mut self) -> Vec<f32> {
            let mut out = vec![9.0; 20];
            let give = |i: usize, value| out[i] = value;
            let reading = &mut self.reading;
            self.timeline.read(reading, self.now, DELAY, give, 20);
            self.now += Duration::from_millis(10);
            out
        }

        fn position(&self) -> f64 {
            (self.timeline.position(self.now) * 1000.0).round() / 1000.0
        }
    }

    #[test]
    fn the_position_is_what_is_heard() {
        let mut device = Device::new();
        device.timeline.restart(5.0, 1.0);
        assert_eq!(device.write(100, 0.5), 100);
        assert_eq!(device.tick(), [0.0; 20], "silent until told to play");
        assert_eq!(device.position(), 5.0);
        device.timeline.play();
        assert_eq!(device.tick(), [0.5; 20]);
        // Ten milliseconds passed, and the first sample is heard after thirty.
        assert_eq!(device.position(), 4.98);
        assert_eq!(device.timeline.delay(), 0.03);
        for _ in 0..4 {
            device.tick();
        }
        assert_eq!(device.position(), 5.02);
    }

    #[test]
    fn waits_when_samples_run_out() {
        let mut device = Device::new();
        device.timeline.restart(0.0, 1.0);
        device.write(15, 0.5);
        device.timeline.play();
        device.tick();
        let half = device.tick();
        assert_eq!((half[9], half[10]), (0.5, 0.0));
        for _ in 0..10 {
            device.tick();
        }
        assert_eq!(device.position(), 0.015);
        assert_eq!(device.timeline.take_gaps(), 11);
        // It goes on from there instead of skipping what it missed.
        device.write(100, 0.5);
        device.tick();
        assert_eq!(device.position(), -0.005);
        device.tick();
        device.tick();
        device.tick();
        assert_eq!(device.position(), 0.025);
    }

    #[test]
    fn a_restart_drops_old_samples() {
        let mut device = Device::new();
        device.timeline.restart(0.0, 1.0);
        assert_eq!(device.write(900, 0.5), 500, "only what fits");
        device.timeline.play();
        device.tick();
        device.timeline.restart(60.0, 1.0);
        assert_eq!(device.timeline.buffered(), 0.0);
        assert_eq!(device.position(), 60.0);
        device.tick(); // Makes room.
        assert_eq!(device.write(50, 0.25), 50);
        device.timeline.play();
        assert_eq!(device.position(), 59.97, "the device has not asked yet");
        assert_eq!(device.tick(), [0.25; 20]);
        assert_eq!(device.position(), 59.98);
    }

    #[test]
    fn another_file_follows_without_a_gap() {
        let mut device = Device::new();
        device.timeline.restart(7.0, 1.0);
        device.write(25, 0.5);
        device.timeline.play();
        device.tick();
        device.timeline.follow(0.0, 1.0);
        assert_eq!(device.write(50, 0.25), 50);
        assert_eq!(device.tick(), [0.5; 20], "the rest of the first file");
        let both = device.tick();
        assert_eq!((both[9], both[10]), (0.5, 0.25));
        assert_eq!(device.timeline.take_gaps(), 0);
        assert_eq!(device.position(), 0.0, "not heard yet");
        for _ in 0..4 {
            device.tick();
        }
        assert!(device.position() > 0.0);
    }

    #[test]
    fn a_pause_loses_nothing() {
        let mut device = Device::new();
        device.timeline.restart(0.0, 1.0);
        device.write(200, 0.5);
        device.timeline.play();
        for _ in 0..5 {
            device.tick();
        }
        device.timeline.pause();
        for _ in 0..20 {
            assert_eq!(device.tick(), [0.0; 20]);
        }
        assert_eq!(device.position(), 0.05, "the device finished what it had");
        device.timeline.play();
        for _ in 0..3 {
            device.tick();
        }
        assert_eq!(device.position(), 0.05);
        assert_eq!(device.timeline.take_gaps(), 0);
    }

    #[test]
    fn faster_sound_covers_more_of_the_file() {
        let mut device = Device::new();
        device.timeline.restart(5.0, 2.0);
        device.write(100, 0.5);
        device.timeline.play();
        for _ in 0..5 {
            device.tick();
        }
        // 20 ms of samples were heard.
        assert_eq!(device.position(), 5.04);
    }

    #[test]
    fn jitter_is_averaged() {
        let mut device = Device::new();
        device.timeline.restart(0.0, 1.0);
        device.timeline.play();
        for i in 0..200 {
            device.write(10, 0.5);
            let late = Duration::from_millis(if i % 2 == 0 { 0 } else { 4 });
            let give = |_, _| {};
            let reading = &mut device.reading;
            let timeline = &device.timeline;
            timeline.read(reading, device.now + late, DELAY, give, 20);
            device.now += Duration::from_millis(10);
        }
        let exact = 2.0 - 0.030;
        let error = device.timeline.position(device.now) - exact;
        assert!(error.abs() < 0.003, "{error}");
    }
}
