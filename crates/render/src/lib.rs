// Copyright © 2026 StackBase Inc. All rights reserved.

//! Draws decoded pictures on the GPU.

mod color;
mod compositor;
mod gpu;
mod screen;

pub use compositor::{Compositor, Content, Picture};
pub use gpu::{Gpu, GpuChoice, compiled_shaders};
pub use screen::Screen;
