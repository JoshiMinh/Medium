// Copyright © 2026 StackBase Inc. All rights reserved.
//
// The Slint half of the Phase 0 prototypes: an overlay drawn into a texture we own.

use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use slint::platform::femtovg_renderer::FemtoVGWGPURenderer;
use slint::platform::{Platform, PlatformError, Renderer, WindowAdapter, WindowEvent};
slint::slint! {
    #[edition = "1.19"]
    export component Overlay inherits Window {
        in property <float> progress: 0.3;
        in property <string> status: "";
        in-out property <bool> playing: true;
        in property <bool> show-text: true;
        in property <bool> markers: true;
        background: transparent;

        // Markers read back by --test.
        if root.markers: Rectangle { x: 10px; y: 10px; width: 30px; height: 30px; background: white; }
        if root.markers: Rectangle {
            x: parent.width * 0.9 - 20px; y: 10px; width: 40px; height: 40px;
            background: #00000080;
        }

        Rectangle {
            x: (parent.width - self.width) / 2;
            y: parent.height - self.height - 24px;
            width: min(parent.width - 48px, 720px);
            height: 84px;
            border-radius: 16px;
            background: #14161ccc;
            border-width: 1px;
            border-color: #ffffff22;

            touch := TouchArea { clicked => { root.playing = !root.playing; } }

            if root.show-text: Text {
                x: 20px; y: 14px;
                text: root.playing ? "Playing" : "Paused";
                color: white; font-size: 16px; font-weight: 600;
            }
            if root.show-text: Text {
                x: parent.width - self.width - 20px; y: 16px;
                text: root.status;
                color: #ffffffb0; font-size: 13px;
            }
            Rectangle {
                x: 20px; y: 54px; width: parent.width - 40px; height: 6px;
                border-radius: 3px; background: #ffffff30;
                Rectangle {
                    x: 0; width: parent.width * root.progress; height: 100%;
                    border-radius: 3px; background: touch.has-hover ? #8ab4ff : #5b8cff;
                }
            }
        }
    }
}

pub struct Adapter {
    pub window: slint::Window,
    pub renderer: FemtoVGWGPURenderer,
    pub size: Cell<slint::PhysicalSize>,
    pub dirty: Cell<bool>,
}

impl WindowAdapter for Adapter {
    fn window(&self) -> &slint::Window {
        &self.window
    }
    fn size(&self) -> slint::PhysicalSize {
        self.size.get()
    }
    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }
    fn request_redraw(&self) {
        self.dirty.set(true);
    }
}

struct SlintPlatform {
    adapter: Rc<Adapter>,
    start: Instant,
}

impl Platform for SlintPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.adapter.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

pub fn create_overlay(
    instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    size: slint::PhysicalSize,
    scale: f32,
    start: Instant,
) -> (Rc<Adapter>, Overlay) {
    let renderer = FemtoVGWGPURenderer::new(instance, device, queue).expect("slint renderer");
    let adapter = Rc::new_cyclic(|weak: &Weak<Adapter>| Adapter {
        window: slint::Window::new(weak.clone() as Weak<dyn WindowAdapter>),
        renderer,
        size: Cell::new(size),
        dirty: Cell::new(true),
    });
    let platform = SlintPlatform { adapter: adapter.clone(), start };
    slint::platform::set_platform(Box::new(platform)).expect("platform");
    let ui = Overlay::new().expect("ui");
    adapter.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
    adapter.window.dispatch_event(WindowEvent::Resized { size: size.to_logical(scale) });
    adapter.window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    (adapter, ui)
}