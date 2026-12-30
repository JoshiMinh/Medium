// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Makes a title bar that the interface draws behave like the one of Windows.
//!
//! Windows asks where in the window the pointer is. The right answers bring everything that people
//! expect: moving and snapping the window, a double click, the menu, the layouts that appear at
//! the maximise button, and changing its size at the edges.
//!
//! For Windows, the bar is then no longer a part of the content, and winit would not hear of the
//! pointer there. So this passes such messages on as ordinary ones.

#![allow(unsafe_code)] // Direct calls to Windows.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TRACKMOUSEEVENT_FLAGS, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClientRect, GetCursorPos, GetWindowLongPtrW, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTCLOSE, HTLEFT, HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, IsZoomed, WINDOW_STYLE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WS_THICKFRAME, WindowFromPoint,
};
use windows::core::BOOL;
use winit::window::Window;

use crate::TitleBar;

/// The width of the edges that change the size of the window, and how far a corner reaches along
/// them. Over the buttons, the edge is narrower, so that they are easy to hit.
const EDGE: f64 = 6.0;
const CORNER: f64 = 14.0;
const EDGE_OVER_BUTTONS: f64 = 2.0;

/// Any number. It only has to be the same everywhere.
const ID: usize = 1;

struct Shared {
    bar: Cell<TitleBar>,
    /// winit was told that the pointer is over the content, but it is over the bar.
    is_over_bar: Cell<bool>,
}

thread_local! {
    /// The windows of this thread that have the bar, and what their procedure reads. Windows could
    /// tell with `GetWindowSubclass`, but the library that the program loads has no function of
    /// that name, and the program would not start.
    static INSTALLED: RefCell<Vec<(usize, *const Shared)>> = const { RefCell::new(Vec::new()) };
}

/// Whether the search field or the back button is there. They take clicks like the content.
fn is_control(bar: TitleBar, (x, y): (f64, f64), width: f64) -> bool {
    let (field, least) = bar.search;
    let left = (width - field) / 2.0;
    let is_search = width >= least && (left..left + field).contains(&x);
    let is_back = (4.0..4.0 + bar.back).contains(&x);
    (is_search || is_back) && (4.0..bar.height - 4.0).contains(&y)
}

/// What is at a place, as Windows calls it. All in units without the scale of the display.
fn area(bar: TitleBar, (x, y): (f64, f64), (width, height): (f64, f64), has_edges: bool) -> u32 {
    let is_in_bar = y < bar.height;
    let button = ((width - x) / bar.button_width).floor();
    let button = (is_in_bar && (0.0..3.0).contains(&button)).then_some(button as u32);
    if has_edges {
        let edge = if button.is_some() {
            EDGE_OVER_BUTTONS
        } else {
            EDGE
        };
        let is_near = |distance: f64, limit: f64| distance < limit;
        let [left, right, top, bottom] =
            [x, width - x, y, height - y].map(|distance| (distance, is_near(distance, edge)));
        let across = left.1 || right.1;
        let along = top.1 || bottom.1;
        // At a corner, one of the two edges must be touched, and the other must be near.
        let reach = |edge: (f64, bool)| edge.1 || (across || along) && is_near(edge.0, CORNER);
        let found = match (reach(left), reach(right), reach(top), reach(bottom)) {
            (true, _, true, _) => Some(HTTOPLEFT),
            (_, true, true, _) if button.is_none() || across && along => Some(HTTOPRIGHT),
            (true, _, _, true) => Some(HTBOTTOMLEFT),
            (_, true, _, true) => Some(HTBOTTOMRIGHT),
            _ if left.1 => Some(HTLEFT),
            _ if right.1 => Some(HTRIGHT),
            _ if top.1 => Some(HTTOP),
            _ if bottom.1 => Some(HTBOTTOM),
            _ => None,
        };
        if let Some(found) = found {
            return found;
        }
    }
    match button {
        Some(0) => HTCLOSE,
        Some(1) => HTMAXBUTTON,
        Some(_) => HTMINBUTTON,
        None if is_in_bar && !is_control(bar, (x, y), width) => HTCAPTION,
        None => HTCLIENT,
    }
}

/// Must be called on the window's thread.
pub fn install(window: &Window, bar: TitleBar) {
    let Some(handle) = super::handle(window) else {
        return;
    };
    let key = handle.0 as usize;
    let installed = INSTALLED.with_borrow(|all| all.iter().find(|one| one.0 == key).copied());
    // Installed before: only the places of the things in the bar changed.
    if let Some((_, shared)) = installed {
        // It is in the list until the last message of the window, and only this thread gets that.
        unsafe { &*shared }.bar.set(bar);
        return;
    }
    let shared = Box::new(Shared {
        bar: Cell::new(bar),
        is_over_bar: Cell::new(false),
    });
    unsafe {
        // Without a frame of its own, the window would lose its shadow. Nobody sees this line,
        // because the content lies over it.
        let line = MARGINS {
            cyTopHeight: 1,
            ..MARGINS::default()
        };
        let _ = DwmExtendFrameIntoClientArea(handle, &line);
        // Fails before Windows 11, where all corners are square.
        let corners = DWMWCP_ROUND;
        let size = size_of_val(&corners) as u32;
        let corners = (&raw const corners).cast::<c_void>();
        let _ = DwmSetWindowAttribute(handle, DWMWA_WINDOW_CORNER_PREFERENCE, corners, size);
        let shared = Box::into_raw(shared);
        if SetWindowSubclass(handle, Some(receive), ID, shared as usize).as_bool() {
            INSTALLED.with_borrow_mut(|all| all.push((key, shared.cast_const())));
        } else {
            drop(Box::from_raw(shared));
        }
    }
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
    let pass_on = |message, what, place| unsafe { DefSubclassProc(window, message, what, place) };
    let pointer = shared as *mut Shared;
    if message == WM_NCDESTROY {
        // The last message. Nothing calls this afterwards.
        INSTALLED.with_borrow_mut(|all| all.retain(|one| one.0 != window.0 as usize));
        unsafe {
            let _: BOOL = RemoveWindowSubclass(window, Some(receive), ID);
            drop(Box::from_raw(pointer));
        }
        return pass_on(message, what, place);
    }
    // `install` made it, and it lives until the message above. winit can call this again from
    // within `pass_on`, so nothing here may borrow it mutably.
    let shared = unsafe { &*pointer };
    let button = what.0 as u32;
    let is_button = matches!(button, HTMINBUTTON | HTMAXBUTTON | HTCLOSE);
    match message {
        WM_NCHITTEST => LRESULT(hit(window, shared.bar.get(), position(place)) as isize),
        WM_NCMOUSEMOVE if is_button || button == HTCAPTION => {
            shared.is_over_bar.set(true);
            track(window, TME_LEAVE | TME_NONCLIENT);
            let place = in_window(window, position(place));
            pass_on(WM_MOUSEMOVE, WPARAM(0), place);
            LRESULT(0)
        }
        WM_NCMOUSELEAVE if shared.is_over_bar.get() => {
            // If the pointer only went to the content, an ordinary movement follows.
            if !is_pointer_over(window) {
                shared.is_over_bar.set(false);
                pass_on(WM_MOUSELEAVE, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        // winit asked for this when it heard of the pointer. It means the content.
        WM_MOUSELEAVE if shared.is_over_bar.get() => LRESULT(0),
        WM_MOUSEMOVE if shared.is_over_bar.replace(false) => {
            // winit believes that the pointer never left, so it doesn't ask again.
            track(window, TME_LEAVE);
            pass_on(message, what, place)
        }
        // Windows would draw its own buttons.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if is_button => {
            let place = in_window(window, position(place));
            pass_on(WM_LBUTTONDOWN, WPARAM(0), place);
            LRESULT(0)
        }
        WM_NCLBUTTONUP if is_button => {
            let place = in_window(window, position(place));
            pass_on(WM_LBUTTONUP, WPARAM(0), place);
            LRESULT(0)
        }
        _ => pass_on(message, what, place),
    }
}

/// Two signed numbers. Displays left of the main one have negative positions.
fn position(place: LPARAM) -> POINT {
    POINT {
        x: i32::from(place.0 as i16),
        y: i32::from((place.0 >> 16) as i16),
    }
}

/// The same place on the display, counted from the top left of the content.
fn in_window(window: HWND, mut at: POINT) -> LPARAM {
    unsafe {
        let _ = ScreenToClient(window, &mut at);
    }
    LPARAM((at.x as u16 as u32 | (at.y as u16 as u32) << 16) as isize)
}

fn hit(window: HWND, bar: TitleBar, mut at: POINT) -> u32 {
    let mut size = RECT::default();
    let (scale, style, is_maximised) = unsafe {
        let _ = ScreenToClient(window, &mut at);
        let _ = GetClientRect(window, &mut size);
        (
            f64::from(GetDpiForWindow(window)) / 96.0,
            WINDOW_STYLE(GetWindowLongPtrW(window, GWL_STYLE) as u32),
            IsZoomed(window).as_bool(),
        )
    };
    // A window that fills the screen has no frame, and no bar either.
    if !style.contains(WS_THICKFRAME) || scale == 0.0 {
        return HTCLIENT;
    }
    // The middle of the pixel.
    let at = [at.x, at.y].map(|value| (f64::from(value) + 0.5) / scale);
    let size = (
        f64::from(size.right) / scale,
        f64::from(size.bottom) / scale,
    );
    area(bar, at.into(), size, !is_maximised)
}

/// Asks Windows to say when the pointer leaves.
fn track(window: HWND, what: TRACKMOUSEEVENT_FLAGS) {
    let mut request = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: what,
        hwndTrack: window,
        dwHoverTime: 0,
    };
    // Without an answer, a button only looks touched for too long.
    let _ = unsafe { TrackMouseEvent(&mut request) };
}

fn is_pointer_over(window: HWND) -> bool {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at).is_ok() && WindowFromPoint(at) == window }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR: TitleBar = TitleBar {
        height: 40.0,
        button_width: 46.0,
        search: (320.0, 720.0),
        back: 0.0,
    };
    const SIZE: (f64, f64) = (1280.0, 720.0);

    #[test]
    fn windows_knows_every_part_of_the_window() {
        for (x, y, expected) in [
            // The search field, and the bar around it.
            (640.0, 20.0, HTCLIENT),
            (481.0, 20.0, HTCLIENT),
            (479.0, 20.0, HTCAPTION),
            (801.0, 20.0, HTCAPTION),
            (640.0, 39.5, HTCAPTION),
            (640.0, 40.5, HTCLIENT),
            (640.0, 360.0, HTCLIENT),
            (1141.5, 20.0, HTCAPTION),
            (1142.5, 20.0, HTMINBUTTON),
            (1188.5, 20.0, HTMAXBUTTON),
            (1234.5, 20.0, HTCLOSE),
            (1277.0, 20.0, HTCLOSE),
            (1257.0, 3.0, HTCLOSE),
            (1257.0, 41.0, HTCLIENT),
            // The edges, and the corners along both sides.
            (640.0, 1.0, HTTOP),
            (1211.0, 1.0, HTTOP),
            (1279.0, 20.0, HTRIGHT),
            (1279.0, 1.0, HTTOPRIGHT),
            (1.0, 360.0, HTLEFT),
            (1279.0, 360.0, HTRIGHT),
            (640.0, 719.0, HTBOTTOM),
            (1.0, 1.0, HTTOPLEFT),
            (10.0, 1.0, HTTOPLEFT),
            (1.0, 10.0, HTTOPLEFT),
            (1.0, 719.0, HTBOTTOMLEFT),
            (1270.0, 719.0, HTBOTTOMRIGHT),
            (1279.0, 710.0, HTBOTTOMRIGHT),
            // Near a corner, but at no edge.
            (10.0, 10.0, HTCAPTION),
            (10.0, 710.0, HTCLIENT),
        ] {
            assert_eq!(area(BAR, (x, y), SIZE, true), expected, "{x}, {y}");
        }
    }

    #[test]
    fn the_things_in_the_bar_can_change() {
        let bar = TitleBar {
            search: (0.0, 720.0),
            back: 40.0,
            ..BAR
        };
        for (x, y, expected) in [
            // The back button, and the bar around it.
            (20.0, 20.0, HTCLIENT),
            (45.0, 20.0, HTCAPTION),
            (20.0, 38.0, HTCAPTION),
            // No search field, so the middle moves the window.
            (640.0, 20.0, HTCAPTION),
        ] {
            assert_eq!(area(bar, (x, y), SIZE, true), expected, "{x}, {y}");
        }
    }

    #[test]
    fn a_maximised_window_has_no_edges() {
        for (x, y, expected) in [
            // People throw the pointer into the corner to close a window.
            (1279.5, 0.5, HTCLOSE),
            (0.5, 0.5, HTCAPTION),
            (0.5, 719.5, HTCLIENT),
        ] {
            assert_eq!(area(BAR, (x, y), SIZE, false), expected, "{x}, {y}");
        }
    }

    #[test]
    fn positions_can_be_negative() {
        let place = LPARAM(((-300_i16 as u16 as u32) << 16 | (-20_000_i16 as u16 as u32)) as isize);
        let at = position(place);
        assert_eq!((at.x, at.y), (-20_000, -300));
    }
}
