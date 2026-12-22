// Copyright © 2026 StackBase Inc. All rights reserved.

//! The window's surface. Belongs to the render thread: setting it up can take 200 ms when the
//! display is attached to another GPU.

use std::sync::Arc;

use medium_media::Frame;
use wgpu::CurrentSurfaceTexture;

use crate::compositor::{Compositor, Picture};
use crate::gpu::Gpu;

pub struct Screen {
    gpu: Arc<Gpu>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    compositor: Compositor,
    picture: Option<Picture>,
}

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
        surface.configure(&gpu.device, &config);
        Ok(Self {
            compositor: Compositor::new(&gpu, Self::FORMAT),
            gpu,
            surface,
            config,
            picture: None,
        })
    }

    /// A minimised window has no size. Its surface stays as it was.
    pub fn resize(&mut self, (width, height): (u32, u32)) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(&self.gpu.device, &self.config);
        }
    }

    /// Sets the picture to draw, or none.
    pub fn show(&mut self, frame: Option<Frame>) -> Result<(), String> {
        self.picture = match frame {
            Some(frame) => Some(self.compositor.prepare(&self.gpu, frame)?),
            None => None,
        };
        Ok(())
    }

    /// Whether the GPU must be opened again. `Gpu::problem` says why.
    pub fn has_problem(&self) -> bool {
        self.gpu.problem().is_some()
    }

    /// Draws the picture. Returns whether it reached the window, which may be hidden or changing.
    pub fn draw(&mut self, before_present: impl FnOnce()) -> bool {
        use CurrentSurfaceTexture as Current;
        let mut current = self.surface.get_current_texture();
        if matches!(current, Current::Outdated | Current::Lost) {
            self.surface.configure(&self.gpu.device, &self.config);
            current = self.surface.get_current_texture();
        }
        let (Current::Success(target) | Current::Suboptimal(target)) = current else {
            return false;
        };
        let view = target.texture.create_view(&Default::default());
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let size = (self.config.width, self.config.height);
        self.compositor
            .draw(&mut encoder, &view, size, self.picture.as_ref());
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
