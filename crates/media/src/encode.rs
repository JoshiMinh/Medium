// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Converts video and sound: decodes on the CPU and encodes anew. Which encoders are there depends
//! on how FFmpeg was built. None of them is for a format with patents to license: AV1, Opus, MP3,
//! FLAC and WAV.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};

use crate::audio::{AudioDecoder, Sound};
use crate::copy::Writer;
use crate::error::{Error, allocated, check};
use crate::ff;
use crate::frame::{Frame, Raw};
use crate::input::{Input, Packet, Stream};
use crate::video::{Output, VideoDecoder};

/// Ticks of a second for the times of pictures.
const TICKS: i32 = 90_000;

/// Samples in one frame for encoders that take any number.
const ANY_FRAME: usize = 4096;

fn text(error: Error) -> String {
    error.to_string()
}

/// How large and how good the new file is. Nothing chosen keeps the usual.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Encoding {
    /// From 1 to 100, and 50 is the usual. FLAC and WAV lose nothing, so they have none.
    pub quality: Option<u8>,
    /// The largest height of a video, such as 720. An upright video has it as its width, as
    /// "720p" is meant. A smaller video stays as it is.
    pub largest: Option<u32>,
}

/// AV1's constant rate factor, where less is better: 32 for the usual quality.
fn rate_factor(quality: Option<u8>) -> u32 {
    let quality = u32::from(quality.unwrap_or(50).clamp(1, 100));
    63 - (quality * 62 + 50) / 100
}

/// Bits a second for this many channels of Opus or MP3, and 0 for what loses nothing.
fn bit_rate(encoder: &[u8], channels: i32, quality: Option<u8>) -> i64 {
    let quality = i64::from(quality.unwrap_or(50).clamp(1, 100));
    let channels = i64::from(channels);
    let (usual, least, most) = match encoder {
        b"libopus" => (64_000, 16_000 * channels, 128_000 * channels),
        // MP3 has no rates outside these.
        b"libmp3lame" => (96_000, 32_000, 320_000),
        _ => return 0,
    };
    (usual * channels * quality / 50).clamp(least, most)
}

/// The size of the new pictures: even, because half as many colour samples in each direction need
/// that, and with the shorter side at most `largest`.
fn sized(width: u32, height: u32, largest: Option<u32>) -> (u32, u32) {
    let even = |side: u32| side.max(2) & !1;
    let short = width.min(height);
    let Some(largest) = largest.map(even).filter(|largest| *largest < short) else {
        return (even(width), even(height));
    };
    let scaled = |side: u32| {
        let side = u64::from(side) * u64::from(largest) + u64::from(short) / 2;
        even(u32::try_from(side / u64::from(short)).unwrap_or(u32::MAX))
    };
    (scaled(width), scaled(height))
}

/// What a kind of file takes.
struct Target {
    /// Encoders for the picture, best first. Empty for files of sound alone.
    video: &'static [&'static CStr],
    sound: &'static CStr,
}

fn target(output: &Path, deep: bool) -> Result<Target, String> {
    let extension = output.extension().and_then(|e| e.to_str()).unwrap_or("");
    let sound = |sound| Target { video: &[], sound };
    Ok(match extension.to_ascii_lowercase().as_str() {
        "mp3" => sound(c"libmp3lame"),
        "opus" | "ogg" => sound(c"libopus"),
        "flac" => sound(c"flac"),
        // More than 16 bits of the original are kept.
        "wav" if deep => sound(c"pcm_s24le"),
        "wav" => sound(c"pcm_s16le"),
        "webm" | "mkv" | "mp4" => Target {
            video: &[c"libsvtav1", c"libaom-av1"],
            sound: c"libopus",
        },
        "m4a" | "aac" => {
            return Err("AAC needs a patent check first. Use .opus, .mp3 or .flac".into());
        }
        _ => return Err("convert to mp4, mkv, webm, mp3, opus, flac or wav".into()),
    })
}

/// An open encoder and its stream in the new file.
struct Encoder {
    context: *mut ff::AVCodecContext,
    stream: usize,
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { ff::avcodec_free_context(&mut self.context) };
    }
}

impl Encoder {
    /// Opens the first of these encoders that FFmpeg has, set up by `describe`.
    fn open(
        writer: &Writer,
        names: &[&CStr],
        describe: impl FnOnce(&mut ff::AVCodecContext, &CStr),
    ) -> Result<Self, String> {
        let found = names.iter().find_map(|name| {
            let codec = unsafe { ff::avcodec_find_encoder_by_name(name.as_ptr()) };
            (!codec.is_null()).then_some((codec, *name))
        });
        let (codec, name) = found.ok_or_else(|| {
            let name = names
                .first()
                .map_or("?".into(), |name| name.to_string_lossy());
            format!("this FFmpeg can't write that: it has no {name} encoder")
        })?;
        unsafe {
            let mut encoder = Self {
                context: allocated(ff::avcodec_alloc_context3(codec)).map_err(text)?,
                stream: 0,
            };
            let context = &mut *encoder.context;
            describe(context, name);
            if (*(*writer.0).oformat).flags & ff::AVFMT_GLOBALHEADER as i32 != 0 {
                context.flags |= ff::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            }
            check(
                ff::avcodec_open2(context, codec, null_mut()),
                "open the encoder",
            )
            .map_err(text)?;
            let stream = allocated(ff::avformat_new_stream(writer.0, null())).map_err(text)?;
            check(
                ff::avcodec_parameters_from_context((*stream).codecpar, context),
                "describe the new stream",
            )
            .map_err(text)?;
            (*stream).time_base = context.time_base;
            encoder.stream = (*stream).index as usize;
            Ok(encoder)
        }
    }

    /// Encodes a frame, or with null what is still inside, and writes what comes out.
    fn encode(&mut self, writer: &Writer, frame: *const ff::AVFrame) -> Result<(), String> {
        unsafe {
            check(ff::avcodec_send_frame(self.context, frame), "encode").map_err(text)?;
            let mut packet = allocated(ff::av_packet_alloc()).map_err(text)?;
            let written = loop {
                match ff::avcodec_receive_packet(self.context, packet) {
                    ff::MEDIUM_AGAIN | ff::MEDIUM_END => break Ok(()),
                    code if code < 0 => break check(code, "encode").map(drop),
                    _ => {}
                }
                let new = (**(*writer.0).streams.add(self.stream)).time_base;
                ff::av_packet_rescale_ts(packet, (*self.context).time_base, new);
                (*packet).stream_index = self.stream as i32;
                let code = ff::av_interleaved_write_frame(writer.0, packet);
                if code < 0 {
                    break check(code, "write the file").map(drop);
                }
            };
            ff::av_packet_free(&mut packet);
            written.map_err(text)
        }
    }
}

/// The picture of a file on its way into the new one.
struct Picture {
    decoder: VideoDecoder,
    encoder: Encoder,
    from_stream: usize,
    size: (u32, u32),
    format: ff::AVPixelFormat,
    last: i64,
}

impl Picture {
    /// Encodes all pictures that the decoder has ready. Returns whether more are wanted.
    fn work(&mut self, writer: &Writer, from: f64, to: f64) -> Result<bool, String> {
        loop {
            match self.decoder.decode().map_err(text)? {
                Output::Frame(frame) if frame.time < from - 0.001 => {}
                Output::Frame(frame) if frame.time >= to => return Ok(false),
                Output::Frame(frame) => self.add(writer, &frame, from)?,
                Output::NeedsPacket => return Ok(true),
                Output::End => return Ok(false),
            }
        }
    }

    fn add(&mut self, writer: &Writer, frame: &Frame, from: f64) -> Result<(), String> {
        let new: Raw = frame
            .scaled(self.format, self.size.0, self.size.1)
            .map_err(text)?;
        let time = ((frame.time - from) * f64::from(TICKS)).round() as i64;
        // Damaged files repeat times, which encoders refuse.
        self.last = time.max(self.last + 1);
        unsafe {
            (*new.0).pts = self.last;
            (*new.0).pict_type = ff::AV_PICTURE_TYPE_NONE;
        }
        self.encoder.encode(writer, new.0)
    }
}

/// The sound of a file on its way into the new one.
struct Track {
    decoder: AudioDecoder,
    encoder: Encoder,
    from_stream: usize,
    converter: *mut ff::SwrContext,
    rate: u32,
    channels: usize,
    /// Samples that don't fill a frame yet, the channels taking turns.
    waiting: Vec<f32>,
    /// Samples of each channel taken so far.
    taken: i64,
    /// Samples of each channel given to the encoder.
    given: i64,
}

impl Drop for Track {
    fn drop(&mut self) {
        unsafe { ff::swr_free(&mut self.converter) };
    }
}

impl Track {
    /// Takes all sound that the decoder has ready. Returns whether more is wanted.
    fn work(&mut self, writer: &Writer, from: f64, to: f64) -> Result<bool, String> {
        loop {
            let samples = match self.decoder.decode().map_err(text)? {
                Sound::Samples(samples) => samples,
                Sound::NeedsPacket => return Ok(true),
                Sound::End => return Ok(false),
            };
            let rate = f64::from(self.rate);
            let count = samples.data.len() / self.channels;
            // Which of these samples are inside the part that is wanted.
            let place = |time: f64| ((time - samples.time) * rate).round().max(0.0) as usize;
            let (begin, end) = (place(from).min(count), place(to).min(count));
            if begin < end {
                // A gap in the sound stays a gap, so that sound and picture stay together.
                let due = ((samples.time - from).max(0.0) * rate) as i64;
                let gap = due - self.taken;
                if gap > i64::from(self.rate / 20) {
                    let silence = gap.min(i64::from(self.rate) * 60) as usize;
                    self.waiting
                        .resize(self.waiting.len() + silence * self.channels, 0.0);
                    self.taken += silence as i64;
                }
                let part = &samples.data[begin * self.channels..end * self.channels];
                self.waiting.extend_from_slice(part);
                self.taken += (end - begin) as i64;
                self.send(writer, false)?;
            }
            if samples.time >= to {
                return Ok(false);
            }
        }
    }

    /// Encodes the frames that are full, and at the end also the rest.
    fn send(&mut self, writer: &Writer, is_end: bool) -> Result<(), String> {
        let size = match unsafe { (*self.encoder.context).frame_size } {
            0 => ANY_FRAME,
            size => size as usize,
        };
        let mut used = 0;
        loop {
            let left = self.waiting.len() / self.channels - used;
            if left == 0 || (left < size && !is_end) {
                break;
            }
            let count = left.min(size);
            let frame = Raw::new().map_err(text)?;
            unsafe {
                let context = &*self.encoder.context;
                (*frame.0).format = context.sample_fmt;
                (*frame.0).sample_rate = context.sample_rate;
                (*frame.0).nb_samples = count as i32;
                check(
                    ff::av_channel_layout_copy(&mut (*frame.0).ch_layout, &context.ch_layout),
                    "describe the sound",
                )
                .map_err(text)?;
                check(ff::av_frame_get_buffer(frame.0, 0), "reserve memory").map_err(text)?;
                let input = self.waiting[used * self.channels..].as_ptr().cast::<u8>();
                check(
                    ff::swr_convert(
                        self.converter,
                        (*frame.0).extended_data,
                        count as i32,
                        &input,
                        count as i32,
                    ),
                    "convert the sound",
                )
                .map_err(text)?;
                (*frame.0).pts = self.given;
            }
            self.given += count as i64;
            used += count;
            self.encoder.encode(writer, frame.0)?;
        }
        self.waiting.drain(..used * self.channels);
        Ok(())
    }
}

fn sample_format(encoder: &CStr) -> ff::AVSampleFormat {
    match encoder.to_bytes() {
        b"libmp3lame" => ff::AV_SAMPLE_FMT_FLTP,
        b"libopus" => ff::AV_SAMPLE_FMT_FLT,
        b"pcm_s24le" => ff::AV_SAMPLE_FMT_S32,
        _ => ff::AV_SAMPLE_FMT_S16,
    }
}

fn track(
    writer: &Writer,
    stream: Stream,
    encoder: &CStr,
    quality: Option<u8>,
) -> Result<Track, String> {
    let (rate, channels) = unsafe {
        let parameters = &*stream.parameters;
        (parameters.sample_rate, parameters.ch_layout.nb_channels)
    };
    let name = encoder.to_bytes();
    let rate = match name {
        b"libopus" => 48_000,
        b"libmp3lame" if rate != 44_100 => 48_000,
        _ => rate.max(8000),
    };
    // MP3 has two at most, and Opus needs care about which speaker is which beyond that.
    let channels = match name {
        b"libopus" | b"libmp3lame" => channels.clamp(1, 2),
        _ => channels.clamp(1, 8),
    };
    let from_stream = stream.index;
    let decoder = AudioDecoder::new(stream, rate as u32, channels as usize).map_err(text)?;
    let encoder_opened = Encoder::open(writer, &[encoder], |context, name| {
        context.sample_fmt = sample_format(name);
        context.sample_rate = rate;
        unsafe { ff::av_channel_layout_default(&mut context.ch_layout, channels) };
        context.time_base = ff::AVRational { num: 1, den: rate };
        context.bit_rate = bit_rate(name.to_bytes(), channels, quality);
    })?;
    let mut converter = null_mut();
    unsafe {
        let context = &*encoder_opened.context;
        check(
            ff::swr_alloc_set_opts2(
                &mut converter,
                &context.ch_layout,
                context.sample_fmt,
                rate,
                &context.ch_layout,
                ff::AV_SAMPLE_FMT_FLT,
                rate,
                0,
                null_mut(),
            ),
            "set up the sound conversion",
        )
        .map_err(text)?;
    }
    let track = Track {
        decoder,
        encoder: encoder_opened,
        from_stream,
        converter,
        rate: rate as u32,
        channels: channels as usize,
        waiting: Vec::new(),
        taken: 0,
        given: 0,
    };
    check(
        unsafe { ff::swr_init(track.converter) },
        "set up the sound conversion",
    )
    .map_err(text)?;
    Ok(track)
}

fn picture(
    input: &Input,
    writer: &Writer,
    stream: Stream,
    encoders: &[&CStr],
    encoding: Encoding,
) -> Result<Picture, String> {
    let from_stream = stream.index;
    // The size and colours of the video, known before the first picture is decoded.
    let (width, height, format, colours) = unsafe {
        let parameters = &*stream.parameters;
        let deep = ff::av_pix_fmt_desc_get(parameters.format)
            .as_ref()
            .is_some_and(|format| format.comp[0].depth > 8);
        let format = if deep {
            ff::AV_PIX_FMT_YUV420P10LE
        } else {
            ff::AV_PIX_FMT_YUV420P
        };
        let colours = (
            parameters.color_range,
            parameters.color_primaries,
            parameters.color_trc,
            parameters.color_space,
        );
        let side = |side: i32| u32::try_from(side).unwrap_or(0);
        let (width, height) = sized(
            side(parameters.width),
            side(parameters.height),
            encoding.largest,
        );
        (width, height, format, colours)
    };
    let shape = stream.pixel_shape;
    let rate = unsafe {
        let source = input.source(from_stream);
        ff::av_guess_frame_rate(input.context(), source, null_mut())
    };
    let turned = display_matrix(&stream);
    let decoder = VideoDecoder::software(stream).map_err(text)?;
    let encoder = Encoder::open(writer, encoders, |context, name| {
        context.width = width as i32;
        context.height = height as i32;
        context.pix_fmt = format;
        context.time_base = ff::AVRational { num: 1, den: TICKS };
        context.framerate = rate;
        context.sample_aspect_ratio = unsafe { ff::av_d2q(shape, 10_000) };
        context.gop_size = 250;
        (context.color_range, context.color_primaries) = (colours.0, colours.1);
        context.color_trc = colours.2;
        // Video stored as red, green and blue becomes brightness and colour here.
        context.colorspace = match colours.3 {
            ff::AVCOL_SPC_RGB => ff::AVCOL_SPC_BT709,
            other => other,
        };
        let set = |name: &CStr, value: &CStr| unsafe {
            ff::av_opt_set(context.priv_data, name.as_ptr(), value.as_ptr(), 0);
        };
        if let Ok(factor) = CString::new(rate_factor(encoding.quality).to_string()) {
            set(c"crf", &factor);
        }
        match name.to_bytes() {
            b"libsvtav1" => set(c"preset", c"8"),
            // Without these, it takes many times as long.
            _ => {
                set(c"cpu-used", c"6");
                set(c"row-mt", c"1");
                context.thread_count = 0;
            }
        }
    })?;
    if let Some(matrix) = turned {
        unsafe {
            let parameters = (**(*writer.0).streams.add(encoder.stream)).codecpar;
            let data = ff::av_packet_side_data_new(
                &mut (*parameters).coded_side_data,
                &mut (*parameters).nb_coded_side_data,
                ff::AV_PKT_DATA_DISPLAYMATRIX,
                matrix.len(),
                0,
            );
            if let Some(data) = data.as_ref() {
                std::ptr::copy_nonoverlapping(matrix.as_ptr(), data.data, matrix.len());
            }
        }
    }
    Ok(Picture {
        decoder,
        encoder,
        from_stream,
        size: (width, height),
        format,
        last: -1,
    })
}

/// How a video that a phone recorded has to be turned, as the file says it.
fn display_matrix(stream: &Stream) -> Option<Vec<u8>> {
    unsafe {
        let parameters = &*stream.parameters;
        let data = ff::av_packet_side_data_get(
            parameters.coded_side_data,
            parameters.nb_coded_side_data,
            ff::AV_PKT_DATA_DISPLAYMATRIX,
        )
        .as_ref()?;
        Some(std::slice::from_raw_parts(data.data, data.size).to_vec())
    }
}

/// Writes `output`, whose extension says what kind of file it is, from the main picture and sound
/// of `input`. Subtitles are left out. Replaces what is there, so give it a new name. `progress`
/// hears how much is done, from 0 to 1, and stops it by returning false.
pub fn convert(
    input: &Path,
    output: &Path,
    from: Option<f64>,
    to: Option<f64>,
    encoding: Encoding,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<(), String> {
    crate::check_libraries()?;
    let (from, to) = (from.unwrap_or(0.0).max(0.0), to.unwrap_or(f64::INFINITY));
    if to <= from {
        return Err("the end has to come after the start".into());
    }
    let mut source = Input::open(input).map_err(text)?;
    if source.duration().is_some_and(|length| from >= length) {
        return Err("the file ends before that start".into());
    }
    let sound = source.audio().map_err(text)?;
    let deep = sound
        .as_ref()
        .is_some_and(|stream| unsafe { (*stream.parameters).bits_per_raw_sample > 16 });
    let target = target(output, deep)?;
    let video = match target.video.is_empty() {
        true => None,
        false => source.video().map_err(text)?,
    };
    if video.is_none() && sound.is_none() {
        return Err("there is nothing in this file that the new one can hold".into());
    }

    let name = output
        .to_str()
        .and_then(|path| CString::new(format!("file:{path}")).ok())
        .ok_or("the new name can't be used")?;
    let mut writer = Writer(null_mut());
    let found =
        unsafe { ff::avformat_alloc_output_context2(&mut writer.0, null(), null(), name.as_ptr()) };
    if found < 0 || writer.0.is_null() {
        return Err("this kind of file can't be written".into());
    }
    let mut pictures = video
        .map(|stream| picture(&source, &writer, stream, target.video, encoding))
        .transpose()?;
    let mut sounds = sound
        .map(|stream| track(&writer, stream, target.sound, encoding.quality))
        .transpose()?;
    unsafe {
        check(
            ff::av_dict_copy(&mut (*writer.0).metadata, (*source.context()).metadata, 0),
            "copy the tags",
        )
        .map_err(text)?;
        check(
            ff::avio_open2(
                &mut (*writer.0).pb,
                name.as_ptr(),
                ff::AVIO_FLAG_WRITE as i32,
                null(),
                null_mut(),
            ),
            "create the file",
        )
        .map_err(text)?;
        check(
            ff::avformat_write_header(writer.0, null_mut()),
            "start the file",
        )
        .map_err(text)?;
    }

    let used: Vec<usize> = [
        pictures.as_ref().map(|p| p.from_stream),
        sounds.as_ref().map(|s| s.from_stream),
    ]
    .into_iter()
    .flatten()
    .collect();
    source.select(&used);
    if from > 0.0 {
        source.seek(from).map_err(text)?;
    }
    let end = source.duration().map_or(to, |length| to.min(length));
    let length = end - from;
    // The times of packets of one stream, so that the part done only goes up.
    let leads = pictures
        .as_ref()
        .map(|p| p.from_stream)
        .or(sounds.as_ref().map(|s| s.from_stream));
    let mut done = 0.0f64;
    let mut wants_pictures = pictures.is_some();
    let mut wants_sound = sounds.is_some();
    while wants_pictures || wants_sound {
        let Some(packet) = source.read().map_err(text)? else {
            break;
        };
        let stream = Packet::stream(&packet);
        if Some(stream) == leads
            && let Some(time) = source.time_of(&packet)
            && length.is_finite()
        {
            done = done.max(((time - from) / length).clamp(0.0, 1.0));
        }
        if !progress(done) {
            return Err("stopped".into());
        }
        if let Some(pictures) = pictures.as_mut().filter(|p| p.from_stream == stream) {
            if wants_pictures {
                pictures.decoder.push(Some(packet));
                wants_pictures = pictures.work(&writer, from, to)?;
            }
        } else if let Some(sounds) = sounds.as_mut().filter(|_| wants_sound) {
            sounds.decoder.push(Some(packet));
            wants_sound = sounds.work(&writer, from, to)?;
        }
    }
    // What is still inside the decoders and encoders.
    if let Some(pictures) = &mut pictures {
        if wants_pictures {
            pictures.decoder.push(None);
            pictures.work(&writer, from, to)?;
        }
        if pictures.last < 0 {
            return Err("that part of the file has no pictures".into());
        }
        pictures.encoder.encode(&writer, null())?;
    }
    if let Some(sounds) = &mut sounds {
        if wants_sound {
            sounds.decoder.push(None);
            sounds.work(&writer, from, to)?;
        }
        sounds.send(&writer, true)?;
        sounds.encoder.encode(&writer, null())?;
    }
    unsafe {
        check(ff::av_write_trailer(writer.0), "finish the file").map_err(text)?;
        check(ff::avio_closep(&mut (*writer.0).pb), "close the file").map_err(text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_stays_and_better_is_more() {
        assert_eq!(rate_factor(None), 32);
        assert_eq!(rate_factor(Some(100)), 1);
        assert_eq!(rate_factor(Some(1)), 62);
        assert_eq!(bit_rate(b"libopus", 2, None), 128_000);
        assert_eq!(bit_rate(b"libmp3lame", 2, None), 192_000);
        assert_eq!(bit_rate(b"libopus", 2, Some(25)), 64_000);
        assert_eq!(bit_rate(b"libmp3lame", 2, Some(100)), 320_000);
        assert_eq!(bit_rate(b"libmp3lame", 1, Some(1)), 32_000);
        assert_eq!(bit_rate(b"flac", 2, Some(10)), 0);
    }

    #[test]
    fn a_video_only_gets_smaller() {
        assert_eq!(sized(1920, 1080, None), (1920, 1080));
        assert_eq!(sized(1920, 1080, Some(720)), (1280, 720));
        assert_eq!(sized(1080, 1920, Some(720)), (720, 1280));
        assert_eq!(sized(640, 360, Some(720)), (640, 360));
        assert_eq!(sized(641, 361, None), (640, 360));
    }
}
