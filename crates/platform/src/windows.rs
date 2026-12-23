// Copyright © 2026 StackBase Inc. All rights reserved.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_EX_NOACTIVATE,
};
use windows::core::w;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::keyboard::ModifiersState;
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Window, WindowAttributes};

use crate::{Place, Platform};

pub struct Os;

/// The icon the app's build script puts in the program, at the exact size Windows draws it.
fn icon(events: &ActiveEventLoop, size: f64) -> Option<Icon> {
    let scale = events.primary_monitor().map_or(1.0, |m| m.scale_factor());
    let pixels = (size * scale).round() as u32;
    Icon::from_resource(1, Some(PhysicalSize::new(pixels, pixels))).ok()
}

impl Platform for Os {
    fn prepare<T: 'static>(_: &mut EventLoopBuilder<T>, _: Place) {}

    fn window(
        events: &ActiveEventLoop,
        attributes: WindowAttributes,
        place: Place,
    ) -> WindowAttributes {
        let attributes = attributes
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
        let handle = window.window_handle().map(|h| h.as_raw());
        let (Place::Background, Ok(RawWindowHandle::Win32(handle))) = (place, handle) else {
            return window.set_visible(true);
        };
        let handle = HWND(handle.hwnd.get() as *mut _);
        // When the active window closes, Windows activates the next one, wherever it is. This style
        // prevents that. winit can't set it, and would remove it if it showed the window.
        unsafe {
            let style = GetWindowLongPtrW(handle, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize;
            SetWindowLongPtrW(handle, GWL_EXSTYLE, style);
            let how = SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            let _ = SetWindowPos(handle, Some(HWND_BOTTOM), 0, 0, 0, 0, how);
        }
    }

    #[allow(unsafe_code)] // A direct call to Windows.
    fn hurry_thread() {
        // Windows keeps a group of settings for media players. They end with the thread. Without
        // them, playback works but may stutter.
        let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Playback"), &mut 0) };
    }

    fn primary_key(keys: ModifiersState) -> bool {
        keys.control_key()
    }
}
