// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Draws SubStation subtitles, with their fonts, places, movements and drawings. The only crate
//! that uses libass.

mod drawing;
mod library;

use std::ffi::{CString, c_int};
use std::ptr::{NonNull, null, null_mut};

pub use drawing::Drawing;
use library::{Context, Functions, Renderer, Track, functions, ignore};

/// The most memory for drawn letters, in megabytes. By itself, libass takes 128 and more.
const CACHE: c_int = 32;

/// How many letters libass remembers.
const LETTERS: c_int = 4096;

/// What libass needs for an event besides its text, in bytes.
const EVENT: usize = 200;

/// Lets libass pick the way it finds the fonts of the system.
const AUTOMATIC: c_int = 1;

/// Why styled subtitles can't be drawn, or nothing if they can.
pub fn problem() -> Option<&'static str> {
    functions().err()
}

/// What the drawing depends on besides the time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Width and height of the picture in the window.
    pub size: (u32, u32),
    /// Width and height of the video.
    pub video: (u32, u32),
    /// How large the letters are. 1 is what the file wants.
    pub letters: f64,
    /// How far texts at the bottom move up, as a part of the height. Those that the file puts in
    /// an exact place stay there.
    pub raised: f64,
}

/// Something that must be given back to libass.
struct Owned<T> {
    pointer: NonNull<T>,
    release: unsafe extern "C" fn(*mut T),
}

impl<T> Owned<T> {
    fn new(pointer: *mut T, release: unsafe extern "C" fn(*mut T)) -> Result<Self, &'static str> {
        let pointer = NonNull::new(pointer).ok_or("libass has not enough memory")?;
        Ok(Self { pointer, release })
    }

    fn get(&self) -> *mut T {
        self.pointer.as_ptr()
    }
}

impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        unsafe { (self.release)(self.get()) };
    }
}

/// The subtitles of one file or stream.
pub struct Script {
    libass: &'static Functions,
    // Released in this order. The first two need the last one.
    track: Owned<Track>,
    renderer: Owned<Renderer>,
    _context: Owned<Context>,
    view: Option<View>,
    /// Nothing was visible the last time.
    is_empty: bool,
    /// When each added event ends, and how long its text is.
    events: Vec<(f64, usize)>,
}

// libass has no state outside of these, and one thread uses them at a time.
unsafe impl Send for Script {}

impl Script {
    /// Reads a whole file.
    pub fn read(text: &str) -> Result<Self, &'static str> {
        functions()?;
        Self::new(&[], |libass, context| {
            // Gets a copy, because libass writes into it.
            let mut bytes = text.as_bytes().to_vec();
            unsafe {
                (libass.ass_read_memory)(context, bytes.as_mut_ptr().cast(), bytes.len(), null())
            }
        })
        .map_err(|_| "these subtitles can't be read")
    }

    /// Prepares subtitles whose events come one by one. The header has the styles.
    pub fn with_header(header: &str, fonts: &[(String, &[u8])]) -> Result<Self, &'static str> {
        Self::new(fonts, |libass, context| unsafe {
            let track = (libass.ass_new_track)(context);
            if !track.is_null() {
                let length = c_int::try_from(header.len()).unwrap_or(0);
                (libass.ass_process_codec_private)(track, header.as_ptr().cast(), length);
            }
            track
        })
    }

    fn new(
        fonts: &[(String, &[u8])],
        track: impl FnOnce(&Functions, *mut Context) -> *mut Track,
    ) -> Result<Self, &'static str> {
        let libass = functions()?;
        unsafe {
            let context = Owned::new((libass.ass_library_init)(), libass.ass_library_done)?;
            (libass.ass_set_message_cb)(context.get(), ignore, null_mut());
            // Files can bring fonts too.
            (libass.ass_set_extract_fonts)(context.get(), 1);
            for (name, data) in fonts {
                let name = CString::new(name.replace('\0', "")).unwrap_or_default();
                if let Ok(length) = c_int::try_from(data.len()) {
                    (libass.ass_add_font)(
                        context.get(),
                        name.as_ptr(),
                        data.as_ptr().cast(),
                        length,
                    );
                }
            }
            let track = Owned::new(track(libass, context.get()), libass.ass_free_track)?;
            let renderer = Owned::new(
                (libass.ass_renderer_init)(context.get()),
                libass.ass_renderer_done,
            )?;
            (libass.ass_set_cache_limits)(renderer.get(), LETTERS, CACHE);
            // The fonts are looked at now, not when the first text comes.
            let family = c"sans-serif".as_ptr();
            (libass.ass_set_fonts)(renderer.get(), null(), family, AUTOMATIC, null(), 1);
            Ok(Self {
                libass,
                track,
                renderer,
                _context: context,
                view: None,
                is_empty: true,
                events: Vec::new(),
            })
        }
    }

    /// Adds an event as Matroska stores it, with times in seconds. One that is already there
    /// changes nothing.
    pub fn add(&mut self, text: &str, start: f64, end: f64) {
        let (start, length) = (milliseconds(start), milliseconds(end - start));
        if let Ok(size) = c_int::try_from(text.len()) {
            let track = self.track.get();
            let event = text.as_ptr().cast();
            unsafe { (self.libass.ass_process_chunk)(track, event, size, start, length) };
            self.events.push((end, text.len()));
        }
    }

    /// Forgets all events.
    pub fn clear(&mut self) {
        unsafe { (self.libass.ass_flush_events)(self.track.get()) };
        self.events.clear();
    }

    /// How much memory the added events need, roughly.
    pub fn bytes(&self) -> usize {
        self.events.iter().map(|(_, length)| length + EVENT).sum()
    }

    /// Forgets the events that ended before a time. Older versions of libass can't, and keep
    /// them.
    pub fn forget_before(&mut self, time: f64) {
        if let Some(prune) = self.libass.ass_prune_events {
            unsafe { prune(self.track.get(), milliseconds(time)) };
            self.events.retain(|(end, _)| *end > time);
        }
    }

    /// Draws what is visible at a time in seconds. Returns nothing if that looks the same as the
    /// time before.
    pub fn draw(&mut self, time: f64, view: &View) -> Option<Option<Drawing>> {
        let (libass, renderer) = (self.libass, self.renderer.get());
        let is_same_view = self.view.replace(*view) == Some(*view);
        let mut change = 0;
        unsafe {
            if !is_same_view {
                let size = |(width, height): (u32, u32)| (width as c_int, height as c_int);
                let ((width, height), video) = (size(view.size), size(view.video));
                (libass.ass_set_frame_size)(renderer, width, height);
                (libass.ass_set_storage_size)(renderer, video.0, video.1);
                (libass.ass_set_font_scale)(renderer, view.letters);
                (libass.ass_set_line_position)(renderer, view.raised.clamp(0.0, 1.0) * 100.0);
            }
            let time = milliseconds(time);
            let mut next =
                (libass.ass_render_frame)(renderer, self.track.get(), time, &mut change).as_ref();
            // Without anything visible, libass may still compare with the last image it drew.
            let is_empty = next.is_none();
            let was_empty = std::mem::replace(&mut self.is_empty, is_empty);
            let is_same = is_empty == was_empty && (is_empty || change == 0);
            if is_same && is_same_view {
                return None;
            }
            let mut pieces = Vec::new();
            while let Some(piece) = next {
                next = piece.next.as_ref();
                pieces.extend(describe(piece));
            }
            Some(drawing::join(&pieces, view.size))
        }
    }
}

/// # Safety
/// The piece must come from libass. It stays valid until the next frame.
unsafe fn describe(piece: &library::Piece) -> Option<drawing::Piece<'_>> {
    let positive = |number: c_int| usize::try_from(number).ok().filter(|number| *number > 0);
    let (width, height) = (positive(piece.width)?, positive(piece.height)?);
    let stride = positive(piece.stride).filter(|stride| *stride >= width)?;
    if piece.coverage.is_null() {
        return None;
    }
    // The last row can be shorter.
    let length = stride * (height - 1) + width;
    let [red, green, blue, transparency] = piece.color.to_be_bytes();
    Some(drawing::Piece {
        x: piece.x,
        y: piece.y,
        width,
        height,
        stride,
        coverage: unsafe { std::slice::from_raw_parts(piece.coverage, length) },
        color: [red, green, blue, 255 - transparency],
    })
}

fn milliseconds(time: f64) -> i64 {
    // Rounds, and turns everything too large into the largest number.
    (time * 1000.0).round() as i64
}
