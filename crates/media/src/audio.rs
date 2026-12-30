// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Decodes sound and converts it to what the sound device needs.

use std::ptr::null_mut;

use crate::codec::{Codec, Received};
use crate::error::{Error, allocated, check};
use crate::ff;
use crate::input::{Packet, Stream};

/// Decoded sound. The channels take turns.
pub struct Samples {
    /// Seconds from the start of the file.
    pub time: f64,
    pub data: Vec<f32>,
}

pub enum Sound {
    Samples(Samples),
    /// Push another packet.
    NeedsPacket,
    End,
}

pub struct AudioDecoder {
    stream: Stream,
    codec: Codec,
    rate: u32,
    channels: usize,
    converter: Option<Converter>,
    /// Where the next samples go if they carry no time.
    next: f64,
    /// The last thing that went wrong, also if decoding went on.
    last_error: Option<Error>,
}

impl AudioDecoder {
    pub fn new(stream: Stream, rate: u32, channels: usize) -> Result<Self, Error> {
        Ok(Self {
            codec: Codec::open(&stream, None)?,
            stream,
            rate,
            channels,
            converter: None,
            next: 0.0,
            last_error: None,
        })
    }

    /// The index of the stream it was made for.
    pub fn stream(&self) -> usize {
        self.stream.index
    }

    /// The rate and number of channels that the file has.
    pub fn source_format(&self) -> (u32, usize) {
        let parameters = unsafe { &*self.stream.parameters };
        let rate = parameters.sample_rate.max(1) as u32;
        let channels = parameters.ch_layout.nb_channels.max(1) as usize;
        (rate, channels)
    }

    /// Changes the result, because another device plays it.
    pub fn convert_to(&mut self, rate: u32, channels: usize) {
        if (self.rate, self.channels) != (rate, channels) {
            (self.rate, self.channels) = (rate, channels);
            self.converter = None;
        }
    }

    /// Adds a packet, or nothing for the end of the file. Damaged packets are skipped.
    pub fn push(&mut self, packet: Option<Packet>) {
        if let Err(error) = self.codec.send(packet.as_ref()) {
            self.last_error = Some(error);
        }
    }

    pub fn last_error(&self) -> Option<Error> {
        self.last_error
    }

    pub fn decode(&mut self) -> Result<Sound, Error> {
        loop {
            let data = match self.codec.receive() {
                Ok(Received::Picture(raw)) => {
                    if let Some(time) = raw.timestamp() {
                        self.next = time as f64 * self.stream.time_unit - self.stream.start;
                    }
                    let source = Source::of(raw.get());
                    if self.converter.as_ref().is_none_or(|c| c.source != source) {
                        // The few samples left in the old one are lost. This is very rare.
                        let new = Converter::new(raw.get(), self.rate, self.channels)?;
                        self.converter = Some(new);
                    }
                    let converter = self.converter.as_mut().expect("just made");
                    // Samples still inside come out first.
                    self.next -= converter.delay();
                    converter.convert(Some(raw.get()))?
                }
                Ok(Received::NeedsPacket) => return Ok(Sound::NeedsPacket),
                Ok(Received::End) => match self.converter.take() {
                    Some(mut converter) => {
                        let rest = converter.convert(None)?;
                        if rest.is_empty() {
                            return Ok(Sound::End);
                        }
                        rest
                    }
                    None => return Ok(Sound::End),
                },
                Err(error) if error.code == ff::MEDIUM_NO_MEMORY => return Err(error),
                Err(error) => {
                    self.last_error = Some(error);
                    continue;
                }
            };
            if data.is_empty() {
                continue;
            }
            let time = self.next;
            self.next += (data.len() / self.channels) as f64 / self.rate as f64;
            return Ok(Sound::Samples(Samples { time, data }));
        }
    }

    /// Forgets everything. The next packet comes from another place in the file.
    pub fn flush(&mut self) {
        self.codec.flush();
        self.converter = None;
    }
}

/// What a converter was made for. Some files change it on the way.
#[derive(PartialEq)]
struct Source {
    format: i32,
    rate: i32,
    channels: i32,
}

impl Source {
    fn of(frame: &ff::AVFrame) -> Self {
        Self {
            format: frame.format,
            rate: frame.sample_rate,
            channels: frame.ch_layout.nb_channels,
        }
    }
}

struct Converter {
    context: *mut ff::SwrContext,
    source: Source,
    channels: usize,
}

unsafe impl Send for Converter {}

impl Converter {
    fn new(frame: &ff::AVFrame, rate: u32, channels: usize) -> Result<Self, Error> {
        unsafe {
            let mut wanted: ff::AVChannelLayout = std::mem::zeroed();
            ff::av_channel_layout_default(&mut wanted, channels as i32);
            // Old formats give a number of channels but not which is which.
            let mut usual: ff::AVChannelLayout = std::mem::zeroed();
            ff::av_channel_layout_default(&mut usual, frame.ch_layout.nb_channels);
            let from = match frame.ch_layout.order {
                ff::AV_CHANNEL_ORDER_UNSPEC => &usual,
                _ => &frame.ch_layout,
            };
            let mut context = null_mut();
            check(
                ff::swr_alloc_set_opts2(
                    &mut context,
                    &wanted,
                    ff::AV_SAMPLE_FMT_FLT,
                    rate as i32,
                    from,
                    frame.format as ff::AVSampleFormat,
                    frame.sample_rate,
                    0,
                    null_mut(),
                ),
                "set up the sound conversion",
            )?;
            let converter = Self {
                context: allocated(context)?,
                source: Source::of(frame),
                channels,
            };
            // Mixing surround sound into fewer channels must not exceed full volume.
            let name = c"rematrix_maxval".as_ptr();
            ff::av_opt_set_double(context.cast(), name, 1.0, 0);
            check(ff::swr_init(context), "set up the sound conversion")?;
            Ok(converter)
        }
    }

    /// Seconds of sound that went in but have not come out.
    fn delay(&self) -> f64 {
        const UNITS: i64 = 1_000_000;
        unsafe { ff::swr_get_delay(self.context, UNITS) as f64 / UNITS as f64 }
    }

    /// Converts a frame, or without one returns what is left.
    fn convert(&mut self, frame: Option<&ff::AVFrame>) -> Result<Vec<f32>, Error> {
        let (input, count) = frame.map_or((null_mut(), 0), |f| (f.extended_data, f.nb_samples));
        unsafe {
            let most = check(
                ff::swr_get_out_samples(self.context, count),
                "convert the sound",
            )?;
            let mut data = vec![0f32; most as usize * self.channels];
            let out = data.as_mut_ptr().cast::<u8>();
            let made = check(
                ff::swr_convert(self.context, &out, most, input.cast(), count),
                "convert the sound",
            )?;
            data.truncate(made as usize * self.channels);
            Ok(data)
        }
    }
}

impl Drop for Converter {
    fn drop(&mut self) {
        unsafe { ff::swr_free(&mut self.context) };
    }
}
