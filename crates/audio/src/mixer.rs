// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What every output does in its callback: takes samples from the timeline and applies night mode
//! and the volume. It never allocates, locks or does I/O.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::night::Night;
use crate::timeline::{Reading, Timeline};
use crate::volume::{Fader, Volume};

pub(crate) struct Mixer {
    timeline: Arc<Timeline>,
    volume: Arc<Volume>,
    fader: Fader,
    night: Night,
    reading: Reading,
    factor: f32,
}

impl Mixer {
    pub fn new(timeline: Arc<Timeline>, volume: Arc<Volume>) -> Self {
        let rate = timeline.rate();
        let samples = rate.saturating_mul(timeline.channels() as u32);
        Self {
            fader: Fader::new(&volume, rate),
            night: Night::new(samples, volume.is_night()),
            reading: Reading::default(),
            factor: 0.0,
            timeline,
            volume,
        }
    }

    /// Makes `count` samples. The first is heard `delay` from now.
    pub fn fill(&mut self, count: usize, delay: Duration, mut put: impl FnMut(usize, f32)) {
        let channels = self.timeline.channels();
        let Self {
            timeline,
            volume,
            fader,
            night,
            reading,
            factor,
        } = self;
        let give = |i: usize, value: f32| {
            if i.is_multiple_of(channels) {
                *factor = fader.next(volume);
            }
            // A louder sound must not leave the range of the device.
            let value = night.next(value, volume.is_night());
            put(i, (value * *factor).clamp(-1.0, 1.0));
        };
        timeline.read(reading, Instant::now(), delay, give, count);
    }
}
