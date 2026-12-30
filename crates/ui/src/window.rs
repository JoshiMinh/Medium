// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Connects Slint to textures of ours instead of a window of its own.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use i_slint_core::InternalToken;
use i_slint_core::cursor::{MouseCursorHandling, MouseCursorInner};
use i_slint_core::items::BuiltInMouseCursor;
use i_slint_core::window::WindowAdapterInternal;
use medium_render::{Gpu, Layer};
use slint::PhysicalSize;
use slint::platform::femtovg_renderer::FemtoVGWGPURenderer;
use slint::platform::{Platform, PlatformError, Renderer, WindowAdapter};

use crate::Cursor;

struct Connection {
    canvas: Rc<Canvas>,
    started: Instant,
}

impl Platform for Connection {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.canvas.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.started.elapsed()
    }
}

/// Prepares the canvas for the component that this thread will create.
pub fn open(gpu: &Gpu) -> Result<Rc<Canvas>, String> {
    let (instance, device) = (gpu.instance.clone(), gpu.device.clone());
    let renderer = FemtoVGWGPURenderer::new(instance, device.clone(), gpu.queue.clone())
        .map_err(|e| e.to_string())?;
    let queue = gpu.queue.clone();
    let canvas = Rc::new_cyclic(|canvas: &Weak<Canvas>| Canvas {
        window: slint::Window::new(canvas.clone()),
        renderer,
        device,
        queue,
        busy: Arc::default(),
        size: Cell::default(),
        changed: Cell::new(true),
        cursor: Cell::default(),
        spare: RefCell::default(),
        shown: RefCell::default(),
    });
    let connection = Connection {
        canvas: canvas.clone(),
        started: Instant::now(),
    };
    slint::platform::set_platform(Box::new(connection)).map_err(|e| e.to_string())?;
    Ok(canvas)
}

pub struct Canvas {
    window: slint::Window,
    renderer: FemtoVGWGPURenderer,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The GPU has not finished the last drawing.
    busy: Arc<AtomicBool>,
    size: Cell<PhysicalSize>,
    changed: Cell<bool>,
    cursor: Cell<Cursor>,
    /// Slint may send its drawing to the GPU in several pieces, and the render thread must not
    /// show half of it. So there are two textures that take turns.
    spare: RefCell<Option<Layer>>,
    shown: RefCell<Option<Layer>>,
}

impl WindowAdapter for Canvas {
    fn window(&self) -> &slint::Window {
        &self.window
    }

    fn size(&self) -> PhysicalSize {
        self.size.get()
    }

    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }

    fn request_redraw(&self) {
        self.changed.set(true);
    }

    fn internal(&self, _: InternalToken) -> Option<&dyn WindowAdapterInternal> {
        Some(self)
    }
}

impl WindowAdapterInternal for Canvas {
    fn set_mouse_cursor(&self, cursor: MouseCursorInner) -> MouseCursorHandling {
        self.cursor.set(match cursor {
            MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer) => Cursor::Hand,
            MouseCursorInner::BuiltIn(BuiltInMouseCursor::Text) => Cursor::Text,
            MouseCursorInner::BuiltIn(BuiltInMouseCursor::Grab) => Cursor::Grab,
            MouseCursorInner::BuiltIn(BuiltInMouseCursor::Grabbing) => Cursor::Grabbing,
            _ => Cursor::Arrow,
        });
        // The system shows it, not the drawing.
        MouseCursorHandling::Platform
    }
}

impl Canvas {
    pub fn set_size(&self, size: PhysicalSize) {
        self.size.set(size);
        self.changed.set(true);
    }

    /// What the pointer should look like where it is.
    pub fn cursor(&self) -> Cursor {
        self.cursor.get()
    }

    /// Whether something waits to be drawn.
    pub fn has_changed(&self) -> bool {
        self.changed.get()
    }

    /// Whether the GPU still works on the last drawing.
    pub fn is_busy(&self) -> bool {
        if !self.busy.load(Ordering::Acquire) {
            return false;
        }
        // Runs what waits for the GPU, without waiting itself. A lost GPU has nothing left to do.
        self.device.poll(wgpu::PollType::Poll).is_ok() && self.busy.load(Ordering::Acquire)
    }

    /// Draws if anything changed.
    pub fn draw(&self) -> Result<Option<Layer>, String> {
        if !self.changed.replace(false) {
            return Ok(None);
        }
        let size = wgpu::Extent3d {
            width: self.size.get().width,
            height: self.size.get().height,
            depth_or_array_layers: 1,
        };
        let spare = self.spare.take().filter(|texture| texture.size() == size);
        let texture = spare.unwrap_or_else(|| self.new_texture(size));
        self.renderer
            .render_to_texture(&texture)
            .map_err(|e| e.to_string())?;
        self.busy.store(true, Ordering::Release);
        let busy = self.busy.clone();
        self.queue
            .on_submitted_work_done(move || busy.store(false, Ordering::Release));
        self.spare
            .replace(self.shown.replace(Some(texture.clone())));
        Ok(Some(texture))
    }

    /// Lets go of both textures. The one that is on screen stays until the screen lets go of it.
    pub fn rest(&self) {
        self.spare.take();
        self.shown.take();
        // Frees them now. Without a new drawing nothing else would.
        let _ = self.device.poll(wgpu::PollType::Poll);
    }

    fn new_texture(&self, size: wgpu::Extent3d) -> Layer {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("interface"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }
}
