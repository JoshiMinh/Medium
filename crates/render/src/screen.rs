// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The window's surface. Belongs to the render thread: setting it up can take 200 ms when the
//! display is attached to another GPU.

use std::sync::Arc;
use std::time::Duration;

use medium_images::Image;
use wgpu::CurrentSurfaceTexture;

use crate::Layer;
use crate::compositor::{Compositor, Content, Overlay, Picture, PreparedLayer, PreparedOverlay};
use crate::gpu::Gpu;
use crate::lens::Lens;

pub struct Screen {
    gpu: Arc<Gpu>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    compositor: Compositor,
    picture: Option<Picture>,
    lens: Lens,
    /// Pixels at the right that the picture leaves free.
    side: u32,
    overlay: Option<PreparedOverlay>,
    layer: Option<PreparedLayer>,
    /// Whether the surface has the size of `config`.
    is_configured: bool,
}

/// Each try is a millisecond apart, and the interface draws for a few at most.
const CONFIGURE_TRIES: u32 = 100;

impl Screen {
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

    pub fn new(
        gpu: Arc<Gpu>,
        surface: wgpu::Surface<'static>,
        size: (u32, u32),
    ) -> Result<Self, String> {
        let mut config = surface
            .get_default_config(&gpu.adapter, size.0.max(1), size.1.max(1))
            .ok_or("this GPU can't draw in the window")?;
        config.format = Self::FORMAT;
        // Every picture is presented once, at its time. Mailbox shows it at the next refresh
        // without making us wait for the ones before it. Fifo is the fallback every GPU has.
        let modes = surface.get_capabilities(&gpu.adapter).present_modes;
        config.present_mode = if modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        let mut screen = Self {
            compositor: Compositor::new(&gpu, Self::FORMAT),
            gpu,
            surface,
            config,
            picture: None,
            lens: Lens::default(),
            side: 0,
            overlay: None,
            layer: None,
            is_configured: false,
        };
        screen.configure();
        Ok(screen)
    }

    /// A minimised window has no size. Its surface stays as it was.
    pub fn resize(&mut self, (width, height): (u32, u32)) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.configure();
        }
    }

    /// Gives the surface the wanted size. wgpu refuses while another thread gives the GPU work, as
    /// the interface does while the window is resized. That is no fault of the GPU, so we try again.
    fn configure(&mut self) {
        for _ in 0..CONFIGURE_TRIES {
            let scope = self
                .gpu
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation);
            self.surface.configure(&self.gpu.device, &self.config);
            self.is_configured = pollster::block_on(scope.pop()).is_none();
            if self.is_configured {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Sets the picture to draw, or none.
    pub fn show(&mut self, content: Option<Content>) -> Result<(), String> {
        self.picture = match content {
            Some(content) => Some(self.compositor.prepare(&self.gpu, content)?),
            None => None,
        };
        Ok(())
    }

    /// Sets the image to show beside the picture, or none.
    pub fn compare(&mut self, image: Option<Image>) {
        self.compositor.compare(image);
    }

    /// Sets how the picture is looked at.
    pub fn look(&mut self, lens: Lens) {
        self.lens = lens;
    }

    /// Keeps the picture out of this many pixels at the right.
    pub fn reserve(&mut self, side: u32) {
        self.side = side;
    }

    /// Sets what lies on the picture and belongs to it, or nothing.
    pub fn lay_on(&mut self, overlay: Option<&Overlay>) {
        self.overlay = overlay.map(|overlay| self.compositor.prepare_overlay(overlay));
    }

    /// Sets what lies over the picture, or nothing.
    pub fn cover(&mut self, layer: Option<&Layer>) {
        self.layer = layer.map(|layer| self.compositor.prepare_layer(layer));
    }

    /// Whether the GPU must be opened again. `Gpu::problem` says why.
    pub fn has_problem(&self) -> bool {
        self.gpu.problem().is_some()
    }

    /// Draws the picture and its cover. Returns whether it reached the window, which may be hidden or changing.
    pub fn draw(&mut self, before_present: impl FnOnce()) -> bool {
        use CurrentSurfaceTexture as Current;
        if !self.is_configured {
            self.configure();
            if !self.is_configured {
                return false;
            }
        }
        let mut current = self.surface.get_current_texture();
        if matches!(current, Current::Outdated | Current::Lost) {
            self.configure();
            current = self.surface.get_current_texture();
        }
        let (Current::Success(target) | Current::Suboptimal(target)) = current else {
            return false;
        };
        let view = target.texture.create_view(&Default::default());
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let size = (
            self.config.width.saturating_sub(self.side).max(1),
            self.config.height,
        );
        let picture = self.picture.as_ref().map(|picture| (picture, &self.lens));
        let (overlay, layer) = (self.overlay.as_ref(), self.layer.as_ref());
        self.compositor
            .draw(&mut encoder, &view, size, picture, overlay, layer);
        self.gpu.queue.submit([encoder.finish()]);
        before_present();
        self.gpu.queue.present(target);
        true
    }
}

impl Drop for Screen {
    /// Gives every frame back, so the decoder may close afterwards.
    fn drop(&mut self) {
        self.picture = None;
        self.gpu.finish();
    }
}
