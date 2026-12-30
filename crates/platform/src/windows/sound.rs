// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Exclusive mode of WASAPI: the default sound device takes samples from this program alone,
//! without Windows mixing or resampling them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, S_OK, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_SHAREMODE_EXCLUSIVE,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, IAudioClient, IAudioClock, IAudioRenderClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    WAVEFORMATEXTENSIBLE_0, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject,
};
use windows::core::{PCWSTR, w};

use crate::SoundFill;

/// Units of 100 nanoseconds, in which WASAPI gives times.
const UNITS_PER_SECOND: f64 = 10_000_000.0;

/// How often to look whether another device became the default.
const LOOK: Duration = Duration::from_secs(1);

/// A device that stays silent for this long, in milliseconds, is gone.
const SILENT: u32 = 2000;

struct Shared {
    running: AtomicBool,
    stop: AtomicBool,
    lost: AtomicBool,
}

/// The default device, held by this program alone while it plays.
pub struct ExclusiveSound {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    waker: Thread,
}

impl ExclusiveSound {
    /// Opens the default device as close to the wanted rate and number of channels as it can.
    /// `fill` is made for what it opened with, and then asked for samples.
    pub fn open(
        rate: u32,
        channels: usize,
        fill: impl FnOnce(u32, usize) -> SoundFill + Send + 'static,
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            running: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            lost: AtomicBool::new(false),
        });
        let (opened, result) = channel();
        let thread = std::thread::Builder::new()
            .name("exclusive sound".into())
            .spawn({
                let shared = shared.clone();
                move || run((rate, channels), fill, &shared, &opened)
            })
            .map_err(|e| e.to_string())?;
        let waker = thread.thread().clone();
        let sound = Self {
            shared,
            thread: Some(thread),
            waker,
        };
        result
            .recv()
            .map_err(|_| "the sound thread ended".to_string())??;
        Ok(sound)
    }

    /// Lets go of the device while there is nothing to play, so that other programs are heard.
    pub fn set_running(&self, running: bool) {
        self.shared.running.store(running, Ordering::Release);
        self.waker.unpark();
    }

    /// Whether the device is gone, taken or no longer the default.
    pub fn is_lost(&self) -> bool {
        self.shared.lost.load(Ordering::Acquire)
    }
}

impl Drop for ExclusiveSound {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.waker.unpark();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// How a device takes samples.
#[derive(Clone, Copy)]
struct Format {
    rate: u32,
    channels: usize,
    /// Bits that each value uses in the file and in memory.
    stored: u16,
    valid: u16,
    is_float: bool,
}

impl Format {
    fn wave(self) -> WAVEFORMATEXTENSIBLE {
        let block = self.channels as u16 * self.stored / 8;
        // Which speakers, in the order in which FFmpeg gives the channels.
        let speakers = match self.channels {
            1 => 0x4,
            2 => 0x3,
            6 => 0x3F,
            8 => 0x63F,
            n => (1 << n.min(18)) - 1,
        };
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: self.channels as u16,
                nSamplesPerSec: self.rate,
                nAvgBytesPerSec: self.rate * u32::from(block),
                nBlockAlign: block,
                wBitsPerSample: self.stored,
                cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: self.valid,
            },
            dwChannelMask: speakers,
            SubFormat: if self.is_float {
                KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            } else {
                KSDATAFORMAT_SUBTYPE_PCM
            },
        }
    }

    /// Writes samples as the device reads them. The same scale as FFmpeg's, so that whole
    /// numbers of a file arrive unchanged.
    fn store(self, samples: &[f32], out: &mut [u8]) {
        let bytes = usize::from(self.stored / 8);
        for (sample, place) in samples.iter().zip(out.chunks_exact_mut(bytes)) {
            if self.is_float {
                place.copy_from_slice(&sample.to_le_bytes());
                continue;
            }
            let full = f64::from(1u32 << (self.valid - 1));
            let value = (f64::from(*sample) * full).round().clamp(-full, full - 1.0) as i32;
            // Unused bits are the lowest.
            let value = value << (self.stored - self.valid);
            place.copy_from_slice(&value.to_le_bytes()[..bytes]);
        }
    }
}

/// A device that is open and has its buffer.
struct Open {
    client: IAudioClient,
    render: IAudioRenderClient,
    clock: IAudioClock,
    ticks_per_second: u64,
    event: HANDLE,
    format: Format,
    frames: u32,
    written: u64,
    is_started: bool,
}

impl Drop for Open {
    #[allow(unsafe_code)] // Direct calls to Windows.
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event);
        }
    }
}

#[allow(unsafe_code)] // Direct calls to Windows.
fn default_device(devices: &IMMDeviceEnumerator) -> windows::core::Result<(IMMDevice, String)> {
    unsafe {
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = device.GetId()?;
        let name = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok((device, name))
    }
}

/// The first format the device takes, the wanted one first.
#[allow(unsafe_code)] // Direct calls to Windows.
fn choose(client: &IAudioClient, (rate, channels): (u32, usize)) -> Option<Format> {
    // Stored bits, used bits, floating point.
    const KINDS: [(u16, u16, bool); 5] = [
        (32, 32, true),
        (32, 32, false),
        (32, 24, false),
        (24, 24, false),
        (16, 16, false),
    ];
    for channels in [channels, 2] {
        for rate in [rate, 48_000, 44_100, 96_000] {
            for (stored, valid, is_float) in KINDS {
                let format = Format {
                    rate,
                    channels,
                    stored,
                    valid,
                    is_float,
                };
                let wave = format.wave();
                let answer = unsafe {
                    client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &wave.Format, None)
                };
                if answer == S_OK {
                    return Some(format);
                }
            }
        }
    }
    None
}

impl Open {
    /// With `format`, or else whichever is closest to the wanted one.
    #[allow(unsafe_code)] // Direct calls to Windows.
    fn new(
        device: &IMMDevice,
        wanted: (u32, usize),
        format: Option<Format>,
    ) -> Result<Self, String> {
        let says = |e: windows::core::Error| e.message();
        unsafe {
            let mut client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(says)?;
            let format = format.or_else(|| choose(&client, wanted));
            let format = format.ok_or("the device takes no format in exclusive mode")?;
            let wave = format.wave();
            let mut period = 0;
            client
                .GetDevicePeriod(Some(&mut period), None)
                .map_err(says)?;
            let initialize = |client: &IAudioClient, period: i64| {
                client.Initialize(
                    AUDCLNT_SHAREMODE_EXCLUSIVE,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    period,
                    period,
                    &wave.Format,
                    None,
                )
            };
            if let Err(problem) = initialize(&client, period) {
                if problem.code() != AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                    return Err(says(problem));
                }
                // The device says which size it wants, and a new client can then have it.
                let frames = client.GetBufferSize().map_err(says)?;
                period =
                    (f64::from(frames) / f64::from(format.rate) * UNITS_PER_SECOND).round() as i64;
                client = device.Activate(CLSCTX_ALL, None).map_err(says)?;
                initialize(&client, period).map_err(says)?;
            }
            let frames = client.GetBufferSize().map_err(says)?;
            let render: IAudioRenderClient = client.GetService().map_err(says)?;
            let clock: IAudioClock = client.GetService().map_err(says)?;
            let ticks_per_second = clock.GetFrequency().map_err(says)?;
            let event = CreateEventW(None, false, false, PCWSTR::null()).map_err(says)?;
            let open = Self {
                client,
                render,
                clock,
                ticks_per_second,
                event,
                format,
                frames,
                written: 0,
                is_started: false,
            };
            open.client.SetEventHandle(event).map_err(says)?;
            Ok(open)
        }
    }

    /// Gives the device one buffer. `samples` has room for it.
    #[allow(unsafe_code)] // Direct calls to Windows.
    fn give(&mut self, fill: &mut SoundFill, samples: &mut [f32]) -> windows::core::Result<()> {
        let rate = f64::from(self.format.rate);
        let mut position = 0;
        if self.is_started {
            unsafe { self.clock.GetPosition(&mut position, None)? };
        }
        let heard = position as f64 / self.ticks_per_second as f64;
        let delay = (self.written as f64 / rate - heard).max(0.0);
        fill(samples, Duration::from_secs_f64(delay));
        let length = samples.len() * usize::from(self.format.stored / 8);
        unsafe {
            let buffer = self.render.GetBuffer(self.frames)?;
            // The buffer has room for this many frames of this format.
            let out = std::slice::from_raw_parts_mut(buffer, length);
            self.format.store(samples, out);
            self.render.ReleaseBuffer(self.frames, 0)?;
        }
        self.written += u64::from(self.frames);
        Ok(())
    }

    #[allow(unsafe_code)] // Direct calls to Windows.
    fn play(&mut self, fill: &mut SoundFill, samples: &mut [f32]) -> windows::core::Result<bool> {
        if !self.is_started {
            self.give(fill, samples)?;
            unsafe { self.client.Start()? };
            self.is_started = true;
        }
        if unsafe { WaitForSingleObject(self.event, SILENT) } != WAIT_OBJECT_0 {
            return Ok(false);
        }
        self.give(fill, samples)?;
        Ok(true)
    }
}

#[allow(unsafe_code)] // Direct calls to Windows.
fn run(
    wanted: (u32, usize),
    fill: impl FnOnce(u32, usize) -> SoundFill,
    shared: &Shared,
    opened: &Sender<Result<(), String>>,
) {
    if let Err(problem) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        let _ = opened.send(Err(problem.message()));
        return;
    }
    // Windows keeps a group of settings for programs that make sound. They end with the thread.
    let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut 0) };
    if let Err(problem) = play(wanted, fill, shared, opened) {
        // Only the first one has anyone waiting for it.
        let _ = opened.send(Err(problem));
        shared.lost.store(true, Ordering::Release);
    }
    unsafe { CoUninitialize() };
}

#[allow(unsafe_code)] // A direct call to Windows.
fn play(
    wanted: (u32, usize),
    fill: impl FnOnce(u32, usize) -> SoundFill,
    shared: &Shared,
    opened: &Sender<Result<(), String>>,
) -> Result<(), String> {
    let says = |e: windows::core::Error| e.message();
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(says)?;
    let (device, name) = default_device(&devices).map_err(says)?;
    let first = Open::new(&device, wanted, None)?;
    let format = first.format;
    let mut samples = vec![0.0; first.frames as usize * format.channels];
    let mut fill = fill(format.rate, format.channels);
    let mut open = Some(first);
    let mut looked = Instant::now();
    let _ = opened.send(Ok(()));
    while !shared.stop.load(Ordering::Acquire) {
        if !shared.running.load(Ordering::Acquire) {
            // A device that is held but silent would keep every other program silent.
            open = None;
            std::thread::park();
            continue;
        }
        let device_is_open = match &mut open {
            Some(open) => open,
            None => {
                let again = Open::new(&device, wanted, Some(format))?;
                samples.resize(again.frames as usize * format.channels, 0.0);
                open.insert(again)
            }
        };
        if !device_is_open.play(&mut fill, &mut samples).map_err(says)? {
            return Err("the sound device stopped asking for sound".into());
        }
        if looked.elapsed() >= LOOK {
            looked = Instant::now();
            if default_device(&devices).map_err(says)?.1 != name {
                return Err("another sound device is the default now".into());
            }
        }
    }
    Ok(())
}
