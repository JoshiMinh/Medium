// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// How loud every output is. It can change at any time, from any thread.
#[derive(Debug)]
pub struct Volume {
    /// The bits of the factor for each sample.
    factor: AtomicU32,
    night: AtomicBool,
    exclusive: AtomicBool,
}

/// Going from silence to full volume takes this many seconds. A sudden change would click.
const LONGEST_CHANGE: f32 = 0.02;

impl Volume {
    /// Between 0, which is silence, and 2, which makes each sample twice as large. 1 leaves the
    /// sound as it is.
    pub fn new(level: f64) -> Self {
        let volume = Self {
            factor: AtomicU32::new(0),
            night: AtomicBool::new(false),
            exclusive: AtomicBool::new(false),
        };
        volume.set(level);
        volume
    }

    pub fn set(&self, level: f64) {
        // Ears hear a sample at half its size as only a little quieter. Cubed, the middle of the
        // slider sounds about half as loud.
        // Above 1, the sound is made louder than the file has it, evenly up to twice the size.
        let level = level.clamp(0.0, 2.0);
        let factor = if level < 1.0 { level.powi(3) } else { level } as f32;
        self.factor.store(factor.to_bits(), Ordering::Relaxed);
    }

    /// Whether quiet sound is made louder and loud sound softer.
    pub fn set_night(&self, on: bool) {
        self.night.store(on, Ordering::Relaxed);
    }

    pub(crate) fn is_night(&self) -> bool {
        self.night.load(Ordering::Relaxed)
    }

    /// Whether outputs hold the device alone.
    pub fn set_exclusive(&self, on: bool) {
        self.exclusive.store(on, Ordering::Relaxed);
    }

    pub(crate) fn is_exclusive(&self) -> bool {
        self.exclusive.load(Ordering::Relaxed)
    }

    fn factor(&self) -> f32 {
        f32::from_bits(self.factor.load(Ordering::Relaxed))
    }
}

/// Follows a volume without jumps.
pub(crate) struct Fader {
    factor: f32,
    /// The largest change from one frame to the next.
    step: f32,
}

impl Fader {
    pub fn new(volume: &Volume, rate: u32) -> Self {
        Self {
            factor: volume.factor(),
            step: 1.0 / (rate as f32 * LONGEST_CHANGE),
        }
    }

    /// The factor for the next frame.
    pub fn next(&mut self, volume: &Volume) -> f32 {
        let change = volume.factor() - self.factor;
        self.factor += change.clamp(-self.step, self.step);
        self.factor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_without_jumps() {
        let volume = Volume::new(1.0);
        let mut fader = Fader::new(&volume, 1000);
        assert_eq!(fader.next(&volume), 1.0);
        volume.set(0.0);
        let factors: Vec<f32> = (0..25).map(|_| fader.next(&volume)).collect();
        assert!((factors[0] - 0.95).abs() < 1e-6);
        assert!(factors[18] > 0.0);
        assert_eq!(factors[24], 0.0);
        volume.set(7.0);
        assert_eq!((0..60).map(|_| fader.next(&volume)).last(), Some(2.0));
    }

    #[test]
    fn half_the_slider_is_an_eighth_of_the_samples() {
        let volume = Volume::new(0.5);
        assert_eq!(volume.factor(), 0.125);
    }
}
