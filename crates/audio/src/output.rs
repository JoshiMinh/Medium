// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The system's default sound device, shared with other programs, or on Windows held alone.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

use medium_platform::{ExclusiveSound, SoundFill};

use crate::mixer::Mixer;
use crate::timeline::Timeline;
use crate::volume::Volume;

/// An open device. It plays what is written to its timeline until it is dropped.
pub struct Output {
    timeline: Arc<Timeline>,
    lost: Arc<AtomicBool>,
    stream: Stream,
    volume: Arc<Volume>,
    /// Whether exclusive mode was wanted when it opened.
    asked_exclusive: bool,
    /// Why it is shared although exclusive mode was wanted.
    refused: Option<String>,
}

enum Stream {
    Shared(cpal::Stream),
    Exclusive(ExclusiveSound),
}

impl Output {
    /// Opens the default device. In exclusive mode it gets the rate and number of channels of the
    /// file, if it takes them. Shared, it keeps its own.
    pub fn open(volume: Arc<Volume>, rate: u32, channels: usize) -> Result<Self, String> {
        let asked = volume.is_exclusive();
        let mut refused = None;
        if asked {
            match Self::open_exclusive(&volume, rate, channels) {
                Ok(output) => return Ok(output),
                Err(problem) => refused = Some(problem),
            }
        }
        let mut output = Self::open_shared(volume)?;
        (output.asked_exclusive, output.refused) = (asked, refused);
        Ok(output)
    }

    fn open_exclusive(volume: &Arc<Volume>, rate: u32, channels: usize) -> Result<Self, String> {
        let (made, timeline) = std::sync::mpsc::channel();
        let shared = volume.clone();
        let device = ExclusiveSound::open(rate, channels, move |rate, channels| -> SoundFill {
            let timeline = Arc::new(Timeline::new(rate, channels));
            let _ = made.send(timeline.clone());
            let mut mixer = Mixer::new(timeline, shared);
            Box::new(move |out: &mut [f32], delay: Duration| {
                mixer.fill(out.len(), delay, |i, value| out[i] = value);
            })
        })?;
        Ok(Self {
            timeline: timeline.recv().map_err(|_| "the sound thread ended")?,
            lost: Arc::default(),
            stream: Stream::Exclusive(device),
            volume: volume.clone(),
            asked_exclusive: true,
            refused: None,
        })
    }

    fn open_shared(volume: Arc<Volume>) -> Result<Self, String> {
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
        let mut mixer = Mixer::new(timeline.clone(), volume.clone());
        let stream = device.build_output_stream::<T, _, _>(
            config,
            move |out, info| {
                let times = info.timestamp();
                let delay = times.playback.saturating_duration_since(times.callback);
                mixer.fill(out.len(), delay, |i, value| out[i] = T::from_sample(value));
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
            stream: Stream::Shared(stream),
            volume,
            asked_exclusive: false,
            refused: None,
        })
    }

    pub fn timeline(&self) -> &Arc<Timeline> {
        &self.timeline
    }

    /// Whether it holds the device alone.
    pub fn is_exclusive(&self) -> bool {
        matches!(self.stream, Stream::Exclusive(_))
    }

    /// Why it is shared although exclusive mode was wanted.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Lets the device rest while there is nothing to play, or wakes it.
    pub fn set_running(&self, running: bool) {
        let stream = match &self.stream {
            Stream::Shared(stream) => stream,
            Stream::Exclusive(device) => return device.set_running(running),
        };
        let result = match running {
            true => stream.play(),
            false => stream.pause(),
        };
        // Some devices can't rest, and then play silence. All must wake.
        if running && result.is_err() {
            self.lost.store(true, Ordering::Release);
        }
    }

    /// Whether the device is gone, for example unplugged, or the user changed how to open it.
    /// Open another one.
    pub fn is_lost(&self) -> bool {
        let is_gone = match &self.stream {
            Stream::Shared(_) => self.lost.load(Ordering::Acquire),
            Stream::Exclusive(device) => device.is_lost(),
        };
        is_gone || self.asked_exclusive != self.volume.is_exclusive()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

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
