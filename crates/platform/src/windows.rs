// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

pub mod media;
pub mod sound;
mod title_bar;
mod updates;

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use medium_core::{Look, PRODUCT_NAME};
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::SetDllDirectoryW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, AvSetMmThreadCharacteristicsW, GetCurrentProcess,
    GetPriorityClass, NORMAL_PRIORITY_CLASS, SetPriorityClass,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_EX_NOACTIVATE,
};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};
use windows::core::{PCWSTR, w};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::keyboard::ModifiersState;
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Theme, Window, WindowAttributes};

use crate::clipboard::drop_files;
use crate::{Clip, Place, Platform, TitleBar, folder};

pub struct Os;

/// The icon the app's build script puts in the program, at the exact size Windows draws it.
fn icon(events: &ActiveEventLoop, size: f64) -> Option<Icon> {
    let scale = events.primary_monitor().map_or(1.0, |m| m.scale_factor());
    let pixels = (size * scale).round() as u32;
    Icon::from_resource(1, Some(PhysicalSize::new(pixels, pixels))).ok()
}

fn handle(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Replaces what is on the clipboard with these formats of one thing.
#[allow(unsafe_code)] // Direct calls to Windows.
fn set_clipboard(window: &Window, formats: &[(u32, &[u8])]) -> bool {
    let Some(window) = handle(window) else {
        return false;
    };
    // Another program may hold the clipboard just now.
    if unsafe { OpenClipboard(Some(window)) }.is_err() {
        return false;
    }
    let set = |format: u32, data: &[u8]| unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let at = GlobalLock(memory).cast::<u8>();
        if at.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), at, data.len());
        // Says that it is still locked by returning an error, which is none.
        let _ = GlobalUnlock(memory);
        // From now on it belongs to Windows, unless it refuses it.
        if let Err(problem) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(problem);
        }
        Ok(())
    };
    let copy = || -> windows::core::Result<()> {
        unsafe { EmptyClipboard()? };
        formats
            .iter()
            .try_for_each(|(format, data)| set(*format, data))
    };
    let copied = copy();
    let _ = unsafe { CloseClipboard() };
    copied.is_ok()
}

impl Platform for Os {
    const DRAWS_TITLE_BAR: bool = true;
    const PRIMARY_KEY: &'static str = "Ctrl";

    #[allow(unsafe_code)] // A direct call to Windows.
    fn prepare<T: 'static>(_: &mut EventLoopBuilder<T>, _: Place) {
        // Otherwise a missing library is also looked for in the current folder. That is where the
        // opened video is, so a file beside it could run as part of this program.
        if let Err(problem) = unsafe { SetDllDirectoryW(w!("")) } {
            debug_assert!(false, "{problem}");
        }
    }

    fn window(
        events: &ActiveEventLoop,
        attributes: WindowAttributes,
        place: Place,
    ) -> WindowAttributes {
        let attributes = attributes
            .with_decorations(false)
            .with_window_icon(icon(events, 16.0))
            .with_taskbar_icon(icon(events, 32.0));
        match place {
            Place::Desktop => attributes,
            Place::Background => attributes
                .with_position(PhysicalPosition::new(-20_000, -20_000))
                .with_active(false)
                .with_skip_taskbar(true),
        }
    }

    #[allow(unsafe_code)] // Direct calls to Windows, which winit doesn't offer.
    fn show(window: &Window, place: Place) {
        let (Place::Background, Some(handle)) = (place, handle(window)) else {
            return window.set_visible(true);
        };
        // When the active window closes, Windows activates the next one, wherever it is. This style
        // prevents that. winit can't set it, and would remove it if it showed the window.
        unsafe {
            let style = GetWindowLongPtrW(handle, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize;
            SetWindowLongPtrW(handle, GWL_EXSTYLE, style);
            let how = SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            let _ = SetWindowPos(handle, Some(HWND_BOTTOM), 0, 0, 0, 0, how);
        }
    }

    fn add_title_bar(window: &Window, bar: TitleBar) {
        title_bar::install(window, bar);
    }

    fn look(window: &Window) -> Look {
        let settings = UISettings::new().ok();
        let accent = |kind| {
            let color = settings.as_ref()?.GetColorValue(kind).ok()?;
            Some([color.R, color.G, color.B])
        };
        // The shades that Windows itself uses on dark and light backgrounds.
        let accents = accent(UIColorType::AccentLight2).zip(accent(UIColorType::AccentDark1));
        let motion = settings.as_ref().and_then(|s| s.AnimationsEnabled().ok());
        Look {
            dark: window.theme() != Some(Theme::Light),
            accents: accents.map(|(dark, light)| [dark, light]),
            motion: motion.unwrap_or(true),
            contrast: has_high_contrast(),
        }
    }

    fn copy_text(window: &Window, text: &str) -> bool {
        let wide: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        set_clipboard(window, &[(CF_UNICODETEXT.0.into(), &wide)])
    }

    #[allow(unsafe_code)] // A direct call to Windows.
    fn copy(window: &Window, clip: &Clip) -> bool {
        let register = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
        match clip {
            Clip::Picture { png, dib } => {
                let formats = [
                    (register(w!("PNG")), png.as_slice()),
                    (CF_DIB.0.into(), dib.as_slice()),
                ];
                set_clipboard(window, &formats)
            }
            Clip::File(path) => {
                let path: Vec<u16> = path.as_os_str().encode_wide().collect();
                // Pasting copies the file, and never moves it away.
                let effect = 1u32.to_le_bytes();
                let formats = [
                    (CF_HDROP.0.into(), &drop_files(&path)[..]),
                    (register(w!("Preferred DropEffect")), &effect[..]),
                ];
                set_clipboard(window, &formats)
            }
        }
    }

    #[allow(unsafe_code)] // A direct call to Windows.
    fn language() -> Option<String> {
        // As long as Windows says such a name can be.
        let mut name = [0u16; 85];
        let length = unsafe { GetUserDefaultLocaleName(&mut name) };
        // The end of the text counts too.
        let length = usize::try_from(length).ok()?.checked_sub(1)?;
        String::from_utf16(name.get(..length)?).ok()
    }

    fn settings_folder() -> Option<PathBuf> {
        Some(folder("APPDATA")?.join(PRODUCT_NAME))
    }

    /// The other folder of the user may be copied to a server, with all that is in it.
    fn history_folder() -> Option<PathBuf> {
        Some(folder("LOCALAPPDATA")?.join(PRODUCT_NAME))
    }

    #[allow(unsafe_code)] // A direct call to Windows.
    fn hurry_thread() {
        // Windows keeps a group of settings for media players. They end with the thread. Without
        // them, playback works but may stutter.
        let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Playback"), &mut 0) };
    }

    // A program with a window gets no console by itself. Output that is redirected stays so.
    #[allow(unsafe_code)] // A direct call to Windows.
    fn use_console() {
        // Fails if there is no console, and then there is nobody to tell.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }

    // Opening an NVIDIA GPU takes a third of a second of processor time. At the usual priority,
    // that can take seconds while other programs keep the processors busy.
    #[allow(unsafe_code)] // Direct calls to Windows.
    fn hurry_start() -> bool {
        unsafe {
            let program = GetCurrentProcess();
            GetPriorityClass(program) == NORMAL_PRIORITY_CLASS.0
                && SetPriorityClass(program, ABOVE_NORMAL_PRIORITY_CLASS).is_ok()
        }
    }

    #[allow(unsafe_code)] // Direct calls to Windows.
    fn end_start() {
        let _ = unsafe { SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS) };
    }

    fn primary_key(keys: ModifiersState) -> bool {
        keys.control_key()
    }

    const CAN_UPDATE: bool = true;

    fn is_installed() -> bool {
        updates::is_installed()
    }

    fn fetch(address: &str, to: &mut dyn std::io::Write, most: u64) -> Result<(), String> {
        updates::fetch(address, to, most)
    }

    fn sha256(data: &[u8]) -> Option<[u8; 32]> {
        updates::sha256(data)
    }

    fn run_setup(setup: &Path, reopen: bool) -> Result<(), String> {
        updates::run_setup(setup, reopen)
    }

    fn open_address(address: &str) {
        updates::open_address(address);
    }

    fn mark_running() {
        updates::mark_running();
    }

    fn others_are_running() -> bool {
        updates::others_are_running()
    }
}

/// Whether the user turned on a high contrast theme.
#[allow(unsafe_code)] // A direct call to Windows.
fn has_high_contrast() -> bool {
    let size = size_of::<HIGHCONTRASTW>() as u32;
    let mut info = HIGHCONTRASTW {
        cbSize: size,
        ..Default::default()
    };
    let at = (&raw mut info).cast::<c_void>();
    let asked =
        unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, Some(at), Default::default()) };
    asked.is_ok() && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}
