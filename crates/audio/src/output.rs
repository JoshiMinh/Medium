// Copyright © 2026 StackBase Inc. All rights reserved.

//! The system's default sound device.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::night::Night;
use crate::timeline::{Reading, Timeline};
use crate::volume::{Fader, Volume};

/// An open device. It plays what is written to its timeline until it is dropped.
pub struct Output {
    timeline: Arc<Timeline>,
    lost: Arc<AtomicBool>,
    stream: cpal::Stream,
}

impl Output {
    pub fn open(volume: Arc<Volume>) -> Result<Self, String> {
        let device = cpal::default_host().default_output_device();
        let device = device.ok_or("there is no sound device")?;
        Self::open_device(&device, &volume).or_else(|problem| {
            // Windows opens "the default device" in another way than a certain device. After
            // Bluetooth headphones came or went, the first way failed for minutes.
            let same = Self::by_id(&device).ok_or_else(|| problem.clone())?;
            Self::open_device(&same, &volume).map_err(|second| format!("{problem}; {second}"))
        })
    }

    /// The device itself, where the given one stands for whichever is the default.
    fn by_id(device: &Device) -> Option<Device> {
        cpal::default_host().device_by_id(&device.id().ok()?)
    }

    fn open_device(device: &Device, volume: &Arc<Volume>) -> Result<Self, String> {
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let open = match config.sample_format() {
            SampleFormat::F32 => Self::start::<f32>,
            SampleFormat::I32 => Self::start::<i32>,
            SampleFormat::I16 => Self::start::<i16>,
            other => return Err(format!("the sound device uses unknown samples, {other}")),
        };
        open(device, config.config(), volume.clone()).map_err(|e| e.to_string())
    }

    fn start<T: SizedSample + FromSample<f32>>(
        device: &Device,
        config: StreamConfig,
        volume: Arc<Volume>,
    ) -> Result<Self, cpal::Error> {
        let channels = config.channels as usize;
        let timeline = Arc::new(Timeline::new(config.sample_rate, channels));
        let lost = Arc::new(AtomicBool::new(false));
        let mut fader = Fader::new(&volume, config.sample_rate);
        let mut factor = 0.0;
        let samples = config.sample_rate.saturating_mul(channels as u32);
        let mut night = Night::new(samples, volume.is_night());
        let mut reading = Reading::default();
        let stream = device.build_output_stream::<T, _, _>(
            config,
            {
                let timeline = timeline.clone();
                move |out, info| {
                    let times = info.timestamp();
                    let delay = times.playback.saturating_duration_since(times.callback);
                    let count = out.len();
                    let give = |i: usize, value: f32| {
                        if i.is_multiple_of(channels) {
                            factor = fader.next(&volume);
                        }
                        // A louder sound must not leave the range of the device.
                        let value = night.next(value, volume.is_night());
                        out[i] = T::from_sample((value * factor).clamp(-1.0, 1.0));
                    };
                    timeline.read(&mut reading, Instant::now(), delay, give, count);
                }
            },
            {
                let lost = lost.clone();
                move |error| {
                    // cpal moves to a new default device itself.
                    let is_harmless = matches!(
                        error.kind(),
                        ErrorKind::DeviceChanged
                            | ErrorKind::Xrun
                            | ErrorKind::RealtimeDenied
                            | ErrorKind::DeviceBusy
                    );
                    if !is_harmless {
                        lost.store(true, Ordering::Release);
                    }
                }
            },
            None,
        )?;
        stream.play()?;
        Ok(Self {
            timeline,
            lost,
            stream,
        })
    }

    pub fn timeline(&self) -> &Arc<Timeline> {
        &self.timeline
    }

    /// Lets the device rest while there is nothing to play, or wakes it.
    pub fn set_running(&self, running: bool) {
        let result = match running {
            true => self.stream.play(),
            false => self.stream.pause(),
        };
        // Some devices can't rest, and then play silence. All must wake.
        if running && result.is_err() {
            self.lost.store(true, Ordering::Release);
        }
    }

    /// Whether the device is gone, for example unplugged. Open another one.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Needs a sound device. Plays only silence.
    #[test]
    fn the_default_device_also_opens_by_its_own_name() {
        let device = cpal::default_host().default_output_device();
        let same = Output::by_id(&device.expect("a sound device")).expect("the same device");
        let output = Output::open_device(&same, &Arc::new(Volume::new(0.0))).unwrap();
        let timeline = output.timeline();
        timeline.write(&vec![
            0.0;
            timeline.rate() as usize / 5 * timeline.channels()
        ]);
        timeline.play();
        // The position stands still until sound is heard, and a device takes its time to start:
        // Bluetooth headphones that were silent for a while can need more than half a second.
        let deadline = Instant::now() + Duration::from_secs(10);
        while timeline.position(Instant::now()) <= 0.1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(timeline.position(Instant::now()) > 0.1);
        assert!(!output.is_lost());
    }
}
