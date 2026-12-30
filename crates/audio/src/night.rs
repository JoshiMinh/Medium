// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Night mode: quiet sound gets louder and loud sound softer, so speech can be heard without
//! effects waking anyone.

/// Sound above this is turned down, as a part of the loudest a sample can be.
const THRESHOLD: f32 = 0.063;
/// Above the threshold, this many times as much loudness comes out as one step more.
const RATIO: f32 = 4.0;
/// Then everything is made this much louder.
const MAKEUP: f32 = 3.0;
/// How long it takes to follow a sound that gets louder, one that gets softer, and to turn night
/// mode on or off, in seconds.
const ATTACK: f32 = 0.005;
const RELEASE: f32 = 0.3;
const CHANGE: f32 = 0.05;

pub(crate) struct Night {
    /// How loud the sound has been lately.
    envelope: f32,
    /// From 0, off, to 1, fully on.
    amount: f32,
    attack: f32,
    release: f32,
    step: f32,
}

impl Night {
    /// For samples that come `rate` times a second, all channels counted.
    pub fn new(rate: u32, on: bool) -> Self {
        let rate = rate.max(1) as f32;
        let follow = |seconds: f32| 1.0 - (-1.0 / (rate * seconds)).exp();
        Self {
            envelope: 0.0,
            amount: if on { 1.0 } else { 0.0 },
            attack: follow(ATTACK),
            release: follow(RELEASE),
            step: 1.0 / (rate * CHANGE),
        }
    }

    pub fn next(&mut self, sample: f32, on: bool) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        self.amount += (target - self.amount).clamp(-self.step, self.step);
        let loudness = sample.abs();
        let speed = if loudness > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope += (loudness - self.envelope) * speed;
        if self.amount == 0.0 {
            return sample;
        }
        let over = (self.envelope / THRESHOLD).max(1.0);
        let gain = MAKEUP * over.powf(1.0 / RATIO - 1.0);
        sample * (1.0 + (gain - 1.0) * self.amount)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The loudest sample of a second of a square wave of this size, once it has settled.
    fn settled(size: f32, on: bool) -> f32 {
        let mut night = Night::new(1000, on);
        let out = (0..2000).map(|i| night.next(if i % 2 == 0 { size } else { -size }, on));
        out.skip(1000)
            .fold(0.0, |most, value| most.max(value.abs()))
    }

    #[test]
    fn brings_quiet_and_loud_sound_closer() {
        assert_eq!(settled(0.02, false), 0.02);
        assert!((settled(0.02, true) - 0.06).abs() < 0.002);
        let loud = settled(0.9, true);
        assert!(loud < 0.5 && loud > 0.2, "{loud}");
    }
}
