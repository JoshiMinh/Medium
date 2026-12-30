// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Makes sound faster or slower without changing its pitch.

/// Feeds Signalsmith Stretch piece by piece. What comes out is what went in, only shorter or
/// longer: the delay of the algorithm is taken off the start and added at the end.
pub struct Stretch {
    inner: signalsmith_stretch::Stretch,
    channels: usize,
    speed: f64,
    /// The part of a frame that the next output is short of.
    owed: f64,
    /// Frames at the start of the output that only the delay produces.
    early: usize,
}

impl Stretch {
    pub fn new(channels: usize, rate: u32, speed: f64) -> Self {
        let inner = signalsmith_stretch::Stretch::preset_default(channels as u32, rate);
        let early =
            inner.output_latency() + (inner.input_latency() as f64 / speed).round() as usize;
        Self {
            inner,
            channels,
            speed,
            owed: 0.0,
            early,
        }
    }

    /// Takes interleaved samples and adds what is ready to `out`.
    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let wanted = (input.len() / self.channels) as f64 / self.speed + self.owed;
        let frames = wanted as usize;
        self.owed = wanted - frames as f64;
        let mut made = vec![0.0; frames * self.channels];
        self.inner.process(input, &mut made);
        let early = self.early.min(frames);
        self.early -= early;
        out.extend_from_slice(&made[early * self.channels..]);
    }

    /// Adds what is still inside, after the last samples.
    pub fn finish(mut self, out: &mut Vec<f32>) {
        let inside = self.inner.input_latency()
            + (self.inner.output_latency() as f64 * self.speed).ceil() as usize;
        self.push(&vec![0.0; inside * self.channels], out);
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    const RATE: u32 = 48_000;

    /// Two seconds: silence, then a tone of 440 Hz from the first half second on.
    fn input() -> Vec<f32> {
        let tone = |i: u32| match i < RATE / 2 {
            true => 0.0,
            false => (TAU * 440.0 * f64::from(i) / f64::from(RATE)).sin() as f32,
        };
        (0..2 * RATE).map(tone).collect()
    }

    fn stretched(speed: f64) -> Vec<f32> {
        let mut stretch = Stretch::new(1, RATE, speed);
        let mut out = Vec::new();
        for piece in input().chunks(1000) {
            stretch.push(piece, &mut out);
        }
        stretch.finish(&mut out);
        out
    }

    #[test]
    fn changes_the_length_but_not_the_pitch() {
        for speed in [0.25, 0.5, 2.0, 4.0] {
            let out = stretched(speed);
            let wanted = f64::from(2 * RATE) / speed;
            assert!(
                (out.len() as f64 - wanted).abs() <= 8.0,
                "{speed}x: {}",
                out.len()
            );

            // The tone starts where it did, as a part of the whole.
            let start = out.iter().position(|sample| sample.abs() > 0.3).unwrap();
            let late = start as f64 / out.len() as f64 - 0.25;
            assert!(late.abs() < 0.05, "{speed}x starts {late} late");

            // And it still crosses zero 880 times a second.
            let part = &out[out.len() / 2..out.len() * 3 / 4];
            let crossings = part.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0));
            let pitch = crossings.count() as f64 / 2.0 * f64::from(RATE) / part.len() as f64;
            assert!((pitch - 440.0).abs() < 9.0, "{speed}x sounds at {pitch} Hz");
        }
    }
}
