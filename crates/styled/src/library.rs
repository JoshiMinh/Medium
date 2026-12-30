// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The functions of libass that we use. They are looked up while the program runs, so everything
//! else works without the library.

use std::ffi::{c_char, c_double, c_int, c_longlong, c_uchar, c_void};
use std::sync::OnceLock;

use libloading::{Library, library_filename};

/// Things that only libass looks into.
#[repr(C)]
pub struct Context(c_void);
#[repr(C)]
pub struct Renderer(c_void);
#[repr(C)]
pub struct Track(c_void);

/// A piece of the picture in one colour.
#[repr(C)]
pub struct Piece {
    pub width: c_int,
    pub height: c_int,
    /// Bytes from one row to the next. The last row can end earlier.
    pub stride: c_int,
    /// How much each pixel is covered.
    pub coverage: *const c_uchar,
    /// Red, green, blue and transparency, from the highest byte to the lowest.
    pub color: u32,
    pub x: c_int,
    pub y: c_int,
    pub next: *const Piece,
}

/// The last argument but one is a `va_list`. It fits into a pointer on every system we build for,
/// and nobody reads it.
type Listener = extern "C" fn(c_int, *const c_char, *const c_void, *mut c_void);

/// Other names of the library: as vcpkg builds it for Windows, on Linux, where the short name is
/// only for building programs, and where the app for macOS carries it.
const NAMES: [&str; 3] = [
    "ass-9.dll",
    "libass.so.9",
    "@executable_path/../Frameworks/libass.9.dylib",
];

/// Version 0.17 is the first with `ass_prune_events` in some of its releases, so that one may miss.
const OLDEST: c_int = 0x0170_0000;

macro_rules! functions {
    ($($name:ident: fn($($argument:ty),*) $(-> $result:ty)?;)*) => {
        pub struct Functions {
            $(pub $name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
            /// Forgets events that ended before a time in milliseconds. New in 0.17.4.
            pub ass_prune_events: Option<unsafe extern "C" fn(*mut Track, c_longlong)>,
            /// The functions exist only as long as this does.
            _library: Library,
        }

        impl Functions {
            /// # Safety
            /// The library must be libass.
            unsafe fn find(library: Library) -> Result<Self, libloading::Error> {
                unsafe {
                    Ok(Self {
                        $($name: *library.get(concat!(stringify!($name), "\0").as_bytes())?,)*
                        ass_prune_events: library.get(b"ass_prune_events\0").ok().map(|f| *f),
                        _library: library,
                    })
                }
            }
        }
    };
}

functions! {
    ass_library_version: fn() -> c_int;
    ass_library_init: fn() -> *mut Context;
    ass_library_done: fn(*mut Context);
    ass_set_message_cb: fn(*mut Context, Listener, *mut c_void);
    ass_set_extract_fonts: fn(*mut Context, c_int);
    ass_add_font: fn(*mut Context, *const c_char, *const c_char, c_int);
    ass_renderer_init: fn(*mut Context) -> *mut Renderer;
    ass_renderer_done: fn(*mut Renderer);
    ass_set_frame_size: fn(*mut Renderer, c_int, c_int);
    ass_set_storage_size: fn(*mut Renderer, c_int, c_int);
    ass_set_font_scale: fn(*mut Renderer, c_double);
    ass_set_line_position: fn(*mut Renderer, c_double);
    ass_set_cache_limits: fn(*mut Renderer, c_int, c_int);
    ass_set_fonts: fn(*mut Renderer, *const c_char, *const c_char, c_int, *const c_char, c_int);
    ass_render_frame: fn(*mut Renderer, *mut Track, c_longlong, *mut c_int) -> *const Piece;
    ass_new_track: fn(*mut Context) -> *mut Track;
    ass_free_track: fn(*mut Track);
    ass_read_memory: fn(*mut Context, *mut c_char, usize, *const c_char) -> *mut Track;
    ass_process_codec_private: fn(*mut Track, *const c_char, c_int);
    ass_process_chunk: fn(*mut Track, *const c_char, c_int, c_longlong, c_longlong);
    ass_flush_events: fn(*mut Track);
}

/// Loads libass at the first call. Says why if it can't be used.
pub fn functions() -> Result<&'static Functions, &'static str> {
    static FUNCTIONS: OnceLock<Result<Functions, String>> = OnceLock::new();
    let load = || {
        let library = unsafe { Library::new(library_filename("ass")) };
        let library = library.or_else(|problem| {
            let mut others = NAMES.iter().map(|name| unsafe { Library::new(name) });
            others.find_map(Result::ok).ok_or(problem)
        });
        let found = library.and_then(|library| unsafe { Functions::find(library) });
        let found = found.map_err(|e| format!("libass can't be loaded: {e}"))?;
        match unsafe { (found.ass_library_version)() } {
            version if version >= OLDEST => Ok(found),
            version => Err(format!("libass {version:x} is too old")),
        }
    };
    FUNCTIONS.get_or_init(load).as_ref().map_err(String::as_str)
}

/// libass would write its messages to the error output, some of them for every letter.
pub extern "C" fn ignore(_: c_int, _: *const c_char, _: *const c_void, _: *mut c_void) {}
