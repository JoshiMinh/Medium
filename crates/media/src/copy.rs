// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Writes a file from the compressed data of another one: a part of it, or some of its streams.
//! Nothing is decoded or encoded, so no quality is lost, and a part can only start on a keyframe.

use std::ffi::CString;
use std::path::Path;
use std::ptr::{null, null_mut};

use crate::error::{Error, allocated, check};
use crate::ff;
use crate::input::{Input, Packet};

/// Which streams to take along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Keep {
    /// Video, sound and subtitles.
    All,
    /// The main sound track alone.
    SoundOnly,
    /// Video and subtitles.
    NoSound,
}

/// What to copy. Times are in seconds from the start of the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub keep: Keep,
}

/// What was done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Copied {
    /// Where the copy really starts: at or before the time that was asked for.
    pub from: f64,
    /// Subtitles that the new kind of file can't hold.
    pub left_out: usize,
}

pub(crate) struct Writer(pub(crate) *mut ff::AVFormatContext);

impl Drop for Writer {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                ff::avio_closep(&mut (*self.0).pb);
                ff::avformat_free_context(self.0);
            }
        }
    }
}

/// One stream that is copied.
struct Track {
    from: usize,
    into: usize,
    kind: ff::AVMediaType,
    done: bool,
}

/// Writes `output`, whose extension says what kind of file it is. Replaces what is there, so give
/// it a new name.
pub fn copy(input: &Path, output: &Path, cut: Cut) -> Result<Copied, String> {
    crate::check_libraries()?;
    let from = cut.from.unwrap_or(0.0).max(0.0);
    if cut.to.is_some_and(|to| to <= from) {
        return Err("the end has to come after the start".into());
    }
    let mut source = Input::open(input).map_err(text)?;
    if source.duration().is_some_and(|length| from >= length) {
        return Err("the file ends before that start".into());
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

    let (mut tracks, left_out) = tracks(&source, &writer, cut.keep)?;
    if tracks.is_empty() {
        return Err("there is nothing to copy".into());
    }
    unsafe {
        let metadata = (*source.context()).metadata;
        check(
            ff::av_dict_copy(&mut (*writer.0).metadata, metadata, 0),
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

    let used: Vec<usize> = tracks.iter().map(|track| track.from).collect();
    source.select(&used);
    let has_video = tracks
        .iter()
        .any(|track| track.kind == ff::AVMEDIA_TYPE_VIDEO);
    // With video, the copy starts on the keyframe that is found. Otherwise where asked.
    let mut start = (from == 0.0 || !has_video).then_some(from);
    if from > 0.0 {
        source.seek(from).map_err(text)?;
    }
    // Packets that came before the first keyframe, until it says where the copy starts.
    let mut early = Vec::new();
    let mut written = 0u64;
    while tracks
        .iter()
        .any(|track| !track.done && track.kind != ff::AVMEDIA_TYPE_SUBTITLE)
    {
        let Some(packet) = source.read().map_err(text)? else {
            break;
        };
        if start.is_none() {
            let index = packet.stream();
            let is_video = tracks
                .iter()
                .any(|t| t.from == index && t.kind == ff::AVMEDIA_TYPE_VIDEO);
            match is_video {
                true if packet.is_key() => start = source.time(&packet),
                // Video before a keyframe can't be decoded.
                true => continue,
                false => {}
            }
        }
        early.push(packet);
        if start.is_none() {
            continue;
        }
        let begin = start.unwrap_or(from);
        for packet in early.drain(..) {
            let index = packet.stream();
            let Some(track) = tracks.iter_mut().find(|track| track.from == index) else {
                continue;
            };
            let time = source.time(&packet);
            // Sound and text from before the picture starts.
            if from > 0.0
                && track.kind != ff::AVMEDIA_TYPE_VIDEO
                && time.is_some_and(|time| time < begin - 0.001)
            {
                continue;
            }
            if cut.to.is_some_and(|to| time.is_some_and(|time| time >= to)) {
                // Pictures are stored in the order they are decoded in, which is not the order
                // they are shown in. Only the decoding time says that nothing earlier follows.
                let raw = packet.raw();
                let unit = unsafe { (*source.source(index)).time_base };
                let ordered = raw.dts != ff::MEDIUM_NO_TIME
                    && (raw.dts as f64 * f64::from(unit.num) / f64::from(unit.den)
                        - source.first_time())
                        >= cut.to.unwrap_or(f64::MAX);
                if track.kind != ff::AVMEDIA_TYPE_VIDEO || ordered || raw.dts == ff::MEDIUM_NO_TIME
                {
                    track.done = true;
                    continue;
                }
            }
            write(&source, &writer, packet, track, begin, from > 0.0)?;
            written += 1;
        }
    }
    if written == 0 {
        return Err("that part of the file is empty".into());
    }
    unsafe {
        check(ff::av_write_trailer(writer.0), "finish the file").map_err(text)?;
        check(ff::avio_closep(&mut (*writer.0).pb), "close the file").map_err(text)?;
    }
    Ok(Copied {
        from: start.unwrap_or(from),
        left_out,
    })
}

fn text(error: Error) -> String {
    error.to_string()
}

/// Makes a stream in the new file for each one that is wanted. Also counts the subtitles that the
/// new file can't hold.
fn tracks(source: &Input, writer: &Writer, keep: Keep) -> Result<(Vec<Track>, usize), String> {
    let main_sound = source.audio().map_err(text)?.map(|stream| stream.index);
    let (mut tracks, mut left_out) = (Vec::new(), 0);
    for index in 0..source.count() {
        unsafe {
            let stream = &*source.source(index);
            let parameters = &*stream.codecpar;
            let kind = parameters.codec_type;
            let is_cover = stream.disposition & ff::AV_DISPOSITION_ATTACHED_PIC as i32 != 0;
            let wanted = match kind {
                ff::AVMEDIA_TYPE_VIDEO => keep != Keep::SoundOnly && !is_cover,
                ff::AVMEDIA_TYPE_AUDIO => match keep {
                    Keep::All => true,
                    Keep::SoundOnly => Some(index) == main_sound,
                    Keep::NoSound => false,
                },
                ff::AVMEDIA_TYPE_SUBTITLE => keep != Keep::SoundOnly,
                _ => false,
            };
            if !wanted {
                continue;
            }
            // Zero is a clear no. Some kinds of file can't say, and fail when the header is written.
            if ff::avformat_query_codec((*writer.0).oformat, parameters.codec_id, 0) == 0 {
                if kind == ff::AVMEDIA_TYPE_SUBTITLE {
                    left_out += 1;
                    continue;
                }
                return Err("this kind of file can't hold that video or sound; try .mkv, or .mka for sound alone".into());
            }
            let new = allocated(ff::avformat_new_stream(writer.0, null())).map_err(text)?;
            check(
                ff::avcodec_parameters_copy((*new).codecpar, stream.codecpar),
                "copy the stream details",
            )
            .map_err(text)?;
            // The old kind of file may name the codec in a way that the new one does not know.
            (*(*new).codecpar).codec_tag = 0;
            (*new).time_base = stream.time_base;
            (*new).disposition = stream.disposition;
            check(
                ff::av_dict_copy(&mut (*new).metadata, stream.metadata, 0),
                "copy the tags",
            )
            .map_err(text)?;
            tracks.push(Track {
                from: index,
                into: (*new).index as usize,
                kind,
                done: false,
            });
        }
    }
    Ok((tracks, left_out))
}

/// Moves a packet to its stream and time in the new file.
fn write(
    source: &Input,
    writer: &Writer,
    packet: Packet,
    track: &Track,
    begin: f64,
    is_cut: bool,
) -> Result<(), String> {
    unsafe {
        let old = (*source.source(track.from)).time_base;
        let new = (**(*writer.0).streams.add(track.into)).time_base;
        let raw = &mut *packet.0;
        if is_cut {
            let seconds = begin + source.first_time();
            let shift = (seconds * f64::from(old.den) / f64::from(old.num)).round() as i64;
            for stamp in [&mut raw.pts, &mut raw.dts] {
                if *stamp != ff::MEDIUM_NO_TIME {
                    *stamp -= shift;
                }
            }
        }
        ff::av_packet_rescale_ts(packet.0, old, new);
        raw.stream_index = track.into as i32;
        raw.pos = -1;
        check(
            ff::av_interleaved_write_frame(writer.0, packet.0),
            "write the file",
        )
        .map_err(text)?;
    }
    Ok(())
}
