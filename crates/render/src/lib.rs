// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Draws decoded pictures on the GPU.

mod color;
mod compositor;
mod gpu;
mod lens;
mod screen;

pub use compositor::{Compositor, Content, Overlay, Picture, PreparedLayer};
pub use gpu::{Gpu, GpuChoice, compiled_shaders};
pub use lens::{Lens, Room, Shape, half_width};
pub use screen::Screen;
/// Something that lies over the picture and covers the whole window, such as the interface. Its
/// colours are already multiplied by their opacity.
pub use wgpu::Texture as Layer;
