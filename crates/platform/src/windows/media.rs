// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The media keys, the media overlay of Windows, and the buttons and progress of the taskbar.
//!
//! All of it belongs to the window and to its thread.

#![allow(unsafe_code)] // Direct calls to Windows.

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use windows::Foundation::TypedEventHandler;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TBPF_NOPROGRESS,
    TBPF_NORMAL, TBPF_PAUSED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED,
    THBN_CLICKED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON, ICONINFO, RegisterWindowMessageW,
    SM_CXSMICON, WM_COMMAND, WM_NCDESTROY,
};
use windows::core::{BOOL, HSTRING, factory, w};
use winit::window::Window;

use crate::{MediaButton, NowPlaying};

/// Any number that no other subclass of the window uses.
const ID: usize = 2;

/// The buttons under the preview of the taskbar, from left to right.
const PREVIOUS: u32 = 0;
const PLAY: u32 = 1;
const NEXT: u32 = 2;

/// What a full progress bar counts.
const WHOLE: u64 = 1000;

type Pressed = Arc<Mutex<Box<dyn Fn(MediaButton) + Send>>>;

fn press(pressed: &Pressed, button: MediaButton) {
    if let Ok(pressed) = pressed.lock() {
        pressed(button);
    }
}

struct Icons {
    previous: HICON,
    play: HICON,
    pause: HICON,
    next: HICON,
}

impl Drop for Icons {
    fn drop(&mut self) {
        for icon in [self.previous, self.play, self.pause, self.next] {
            let _ = unsafe { DestroyIcon(icon) };
        }
    }
}

struct State {
    window: HWND,
    pressed: Pressed,
    /// Windows says with this message that the window has its button in the taskbar.
    created: u32,
    taskbar: Option<ITaskbarList3>,
    icons: Option<Icons>,
    has_buttons: bool,
    shown: NowPlaying,
}

impl State {
    fn buttons(&self) -> Option<[THUMBBUTTON; 3]> {
        let icons = self.icons.as_ref()?;
        let media = self.shown.media.as_ref();
        let playing = media.is_some_and(|media| media.playing);
        let button = |id, icon, tip: &str, is_enabled: bool| {
            let mut button = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: id,
                hIcon: icon,
                dwFlags: if is_enabled {
                    THBF_ENABLED
                } else {
                    THBF_DISABLED
                },
                ..THUMBBUTTON::default()
            };
            for (place, unit) in button.szTip.iter_mut().zip(tip.encode_utf16()) {
                *place = unit;
            }
            button
        };
        let (icon, tip) = match playing {
            true => (icons.pause, "Pause"),
            false => (icons.play, "Play"),
        };
        Some([
            button(
                PREVIOUS,
                icons.previous,
                "Previous file",
                self.shown.can_step,
            ),
            button(PLAY, icon, tip, media.is_some()),
            button(NEXT, icons.next, "Next file", self.shown.can_step),
        ])
    }

    /// Adds the buttons, or changes them.
    fn show_buttons(&mut self) {
        let (Some(taskbar), Some(buttons)) = (&self.taskbar, self.buttons()) else {
            return;
        };
        if self.has_buttons {
            let _ = unsafe { taskbar.ThumbBarUpdateButtons(self.window, &buttons) };
        } else {
            self.has_buttons = unsafe { taskbar.ThumbBarAddButtons(self.window, &buttons) }.is_ok();
        }
    }

    fn show_progress(&self) {
        let Some(taskbar) = &self.taskbar else {
            return;
        };
        let media = self.shown.media.as_ref();
        let part = media.and_then(|media| Some((media.progress?, media.playing)));
        unsafe {
            match part {
                Some((part, playing)) => {
                    let state = if playing { TBPF_NORMAL } else { TBPF_PAUSED };
                    let _ = taskbar.SetProgressState(self.window, state);
                    let done = (part.clamp(0.0, 1.0) * WHOLE as f64).round() as u64;
                    let _ = taskbar.SetProgressValue(self.window, done, WHOLE);
                }
                None => {
                    let _ = taskbar.SetProgressState(self.window, TBPF_NOPROGRESS);
                }
            }
        }
    }
}

pub struct MediaControls {
    state: Rc<RefCell<State>>,
    system: Option<SystemMediaTransportControls>,
}

impl MediaControls {
    /// Must be called on the window's thread, before the window is shown. `pressed` may be called
    /// on any thread.
    pub fn new(window: &Window, pressed: impl Fn(MediaButton) + Send + 'static) -> Option<Self> {
        let window = super::handle(window)?;
        let pressed: Pressed = Arc::new(Mutex::new(Box::new(pressed)));
        let state = Rc::new(RefCell::new(State {
            window,
            pressed: pressed.clone(),
            created: unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) },
            taskbar: None,
            icons: icons(),
            has_buttons: false,
            shown: NowPlaying::default(),
        }));
        let shared = Rc::into_raw(state.clone());
        if !unsafe { SetWindowSubclass(window, Some(receive), ID, shared as usize) }.as_bool() {
            drop(unsafe { Rc::from_raw(shared) });
        }
        let system = system_controls(window, pressed).ok();
        Some(Self { state, system })
    }

    pub fn show(&mut self, now: &NowPlaying) {
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return;
        };
        if state.shown == *now {
            return;
        }
        let before = std::mem::replace(&mut state.shown, now.clone());
        let key = |shown: &NowPlaying| {
            let playing = shown.media.as_ref().map(|media| media.playing);
            (playing, shown.can_step)
        };
        if key(&before) != key(now) {
            state.show_buttons();
        }
        state.show_progress();
        drop(state);
        let title = |shown: &NowPlaying| {
            let media = shown.media.as_ref();
            media.map(|media| (media.title.clone(), media.is_video))
        };
        if let Some(system) = &self.system
            && (title(&before) != title(now) || key(&before) != key(now))
        {
            // Without it, the media keys and the overlay do nothing, and all else works.
            let _ = describe(system, now);
        }
    }
}

fn system_controls(
    window: HWND,
    pressed: Pressed,
) -> windows::core::Result<SystemMediaTransportControls> {
    let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    let system: SystemMediaTransportControls = unsafe { interop.GetForWindow(window)? };
    system.SetIsEnabled(false)?;
    system.ButtonPressed(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            let button = match args.ok()?.Button()? {
                SystemMediaTransportControlsButton::Play => MediaButton::Play,
                SystemMediaTransportControlsButton::Pause
                | SystemMediaTransportControlsButton::Stop => MediaButton::Pause,
                SystemMediaTransportControlsButton::Previous => MediaButton::Previous,
                SystemMediaTransportControlsButton::Next => MediaButton::Next,
                _ => return Ok(()),
            };
            press(&pressed, button);
            Ok(())
        },
    ))?;
    Ok(system)
}

fn describe(system: &SystemMediaTransportControls, now: &NowPlaying) -> windows::core::Result<()> {
    let Some(media) = &now.media else {
        system.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        return system.SetIsEnabled(false);
    };
    system.SetIsEnabled(true)?;
    system.SetIsPlayEnabled(true)?;
    system.SetIsPauseEnabled(true)?;
    system.SetIsStopEnabled(true)?;
    system.SetIsPreviousEnabled(now.can_step)?;
    system.SetIsNextEnabled(now.can_step)?;
    system.SetPlaybackStatus(match media.playing {
        true => MediaPlaybackStatus::Playing,
        false => MediaPlaybackStatus::Paused,
    })?;
    let display = system.DisplayUpdater()?;
    let title = HSTRING::from(media.title.as_str());
    if media.is_video {
        display.SetType(MediaPlaybackType::Video)?;
        display.VideoProperties()?.SetTitle(&title)?;
    } else {
        display.SetType(MediaPlaybackType::Music)?;
        display.MusicProperties()?.SetTitle(&title)?;
    }
    display.Update()
}

/// Windows calls this for every message, before winit gets it.
unsafe extern "system" fn receive(
    window: HWND,
    message: u32,
    what: WPARAM,
    place: LPARAM,
    _: usize,
    shared: usize,
) -> LRESULT {
    let pass_on = || unsafe { DefSubclassProc(window, message, what, place) };
    let pointer = shared as *const RefCell<State>;
    if message == WM_NCDESTROY {
        // The last message. Nothing calls this afterwards.
        unsafe {
            let _: BOOL = RemoveWindowSubclass(window, Some(receive), ID);
            drop(Rc::from_raw(pointer));
        }
        return pass_on();
    }
    // `new` made it, and it lives until the message above.
    let state = unsafe { &*pointer };
    // Windows can send messages while the taskbar is being changed, which is not for this.
    let Ok(mut state) = state.try_borrow_mut() else {
        return pass_on();
    };
    if message == state.created {
        let made: windows::core::Result<ITaskbarList3> =
            unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_ALL) };
        state.taskbar = made.ok().filter(|list| unsafe { list.HrInit() }.is_ok());
        state.has_buttons = false;
        state.show_buttons();
        state.show_progress();
    } else if message == WM_COMMAND && (what.0 >> 16) as u32 == THBN_CLICKED {
        let button = match (what.0 & 0xFFFF) as u32 {
            PREVIOUS => Some(MediaButton::Previous),
            PLAY => Some(MediaButton::PlayOrPause),
            NEXT => Some(MediaButton::Next),
            _ => None,
        };
        if let Some(button) = button {
            press(&state.pressed, button);
            return LRESULT(0);
        }
    }
    drop(state);
    pass_on()
}

/// Draws the icons in the colour of text, so that they show on light and dark taskbars.
fn icons() -> Option<Icons> {
    let color = UISettings::new()
        .and_then(|settings| settings.GetColorValue(UIColorType::Foreground))
        .map_or([255; 3], |c| [c.R, c.G, c.B]);
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    // Shapes in parts of the side. A triangle points right from x 0.3 to 0.75.
    let triangle = |x: f32, y: f32, from: f32, to: f32| {
        x >= from && x <= to && (y - 0.5).abs() <= 0.3 * (to - x) / (to - from)
    };
    let bar = |x: f32, y: f32, from: f32, to: f32| x >= from && x <= to && (y - 0.5).abs() <= 0.3;
    let make = |shape: &dyn Fn(f32, f32) -> bool| icon(size, color, shape);
    Some(Icons {
        previous: make(&|x, y| bar(x, y, 0.2, 0.32) || triangle(1.0 - x, y, 0.2, 0.66))?,
        play: make(&|x, y| triangle(x, y, 0.28, 0.82))?,
        pause: make(&|x, y| bar(x, y, 0.26, 0.42) || bar(x, y, 0.58, 0.74))?,
        next: make(&|x, y| triangle(x, y, 0.2, 0.66) || bar(x, y, 0.68, 0.8))?,
    })
}

/// An icon of one colour where `shape` says so, with smooth edges.
fn icon(size: i32, [r, g, b]: [u8; 3], shape: &dyn Fn(f32, f32) -> bool) -> Option<HICON> {
    let header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            // Rows from the top.
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let color = CreateDIBSection(None, &header, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let side = size as usize;
        // Windows made it with this many pixels.
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), side * side);
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (i % side, i / side);
            let inside = (0..16)
                .filter(|part| {
                    let at = |whole: usize, part: i32| {
                        (whole as f32 + (part as f32 + 0.5) / 4.0) / side as f32
                    };
                    shape(at(x, part % 4), at(y, part / 4))
                })
                .count();
            *pixel = [b, g, r, (inside * 255 / 16) as u8];
        }
        // The transparency is in the colours, so this stays empty.
        let empty = vec![0_u8; side.div_ceil(16) * 2 * side];
        let mask = CreateBitmap(size, size, 1, 1, Some(empty.as_ptr().cast()));
        let parts = ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..ICONINFO::default()
        };
        let icon = CreateIconIndirect(&parts);
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon.ok()
    }
}
