// Copyright © 2026 StackBase Inc. All rights reserved.

//! Makes the files that tests and benchmarks play, with the `ffmpeg` program. It may be a GPL
//! build, because we only run it here and never ship it.
//!
//! Files are made once and kept in target/media.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// A file to make: its name, and what ffmpeg needs to make it.
pub struct Recipe {
    pub name: &'static str,
    pub arguments: &'static str,
}

const fn recipe(name: &'static str, arguments: &'static str) -> Recipe {
    Recipe { name, arguments }
}

pub const H264: Recipe = recipe(
    "h264-1080p-60fps-10s.mp4",
    "-f lavfi -i testsrc2=s=1920x1080:r=60:d=10 -f lavfi -i sine=440:d=10 \
     -c:v libx264 -preset veryfast -bf 3 -g 120 -pix_fmt yuv420p -c:a aac",
);
pub const AV1: Recipe = recipe(
    "av1-1080p-30fps-2s.mkv",
    "-f lavfi -i testsrc2=s=1920x1080:r=30:d=2 -c:v libsvtav1 -preset 10 -pix_fmt yuv420p",
);
pub const HEVC_10_BIT: Recipe = recipe(
    "hevc-10bit-4k-60fps-10s.mkv",
    "-f lavfi -i testsrc2=s=3840x2160:r=60:d=10 -c:v libx265 -preset ultrafast \
     -x265-params log-level=error -b:v 40M -pix_fmt yuv420p10le",
);
/// FFmpeg 9.0 can't decode this with DX12 on NVIDIA. Needs an NVIDIA GPU to make.
pub const HEVC_NVIDIA: Recipe = recipe(
    "hevc-nvidia-4k-60fps-2s.mp4",
    "-f lavfi -i testsrc2=s=3840x2160:r=60:d=2 -c:v hevc_nvenc -b:v 40M -pix_fmt yuv420p",
);
/// No GPU decodes this one.
pub const MPEG4: Recipe = recipe(
    "mpeg4-360p-25fps-2s.avi",
    "-f lavfi -i testsrc2=s=640x360:r=25:d=2 -c:v mpeg4 -q:v 3",
);
/// Packed RGB, which must be converted before drawing.
pub const PACKED_RGB: Recipe = recipe(
    "rgb-360p-25fps-1s.avi",
    "-f lavfi -i testsrc2=s=640x360:r=25:d=1 -c:v rawvideo -pix_fmt bgr24",
);
/// Colour at full resolution with 10 bits, which hardware rarely supports.
pub const YUV444_10_BIT: Recipe = recipe(
    "ffv1-444-10bit-360p-25fps-1s.mkv",
    "-f lavfi -i testsrc2=s=640x360:r=25:d=1 -c:v ffv1 -pix_fmt yuv444p10le",
);

impl Recipe {
    /// The path of the file, made now if it is missing. Fails with ffmpeg's own words, for
    /// example if this computer lacks the encoder.
    pub fn file(&self) -> Result<PathBuf, String> {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/media");
        let path = folder.join(self.name);
        if path.exists() {
            return Ok(path);
        }
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        // Tests run at the same time, so each one writes its own file and then renames it.
        let id = format!("{}-{:?}", std::process::id(), std::thread::current().id());
        let unfinished = folder.join(format!("unfinished-{id}-{}", self.name));
        let mut problem = String::from("ffmpeg is not installed");
        // An LGPL ffmpeg may come first in the path but lacks some encoders.
        for folder in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            let program = folder.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
            if !program.is_file() {
                continue;
            }
            let output = Command::new(program)
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(self.arguments.split_whitespace())
                .arg(&unfinished)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| e.to_string())?;
            if output.status.success() {
                return match fs::rename(&unfinished, &path) {
                    Err(error) if !path.exists() => Err(error.to_string()),
                    _ => Ok(path),
                };
            }
            problem = String::from_utf8_lossy(&output.stderr).into_owned();
            let _ = fs::remove_file(&unfinished);
        }
        Err(problem)
    }
}
