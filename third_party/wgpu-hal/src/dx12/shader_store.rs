// Added by StackBase Inc. for Medium, 2026. See third_party/README.md.

use alloc::{format, string::String, vec::Vec};
use std::sync::OnceLock;

/// Lets the app supply compiled shaders, and see the ones that had to be compiled.
///
/// The key holds the whole shader source and every compiler setting, so a stored shader can
/// only be used for exactly the input it was compiled from.
pub struct ShaderStore {
    pub load: fn(key: &str) -> Option<Vec<u8>>,
    pub compiled: fn(key: &str, bytecode: &[u8]),
}

/// Set before creating the first device. Unset, shaders are compiled as in published wgpu.
pub static SHADER_STORE: OnceLock<ShaderStore> = OnceLock::new();

pub(super) fn key(
    device: &super::Device,
    source: &str,
    entry_point: &str,
    full_stage: &str,
) -> String {
    let debug = device
        .shared
        .private_caps
        .instance_flags
        .contains(wgt::InstanceFlags::DEBUG);
    let small_types = device
        .features
        .intersects(wgt::Features::SHADER_F16 | wgt::Features::SHADER_I16);
    format!("{full_stage} {entry_point} debug={debug} 16bit={small_types}\n{source}")
}
