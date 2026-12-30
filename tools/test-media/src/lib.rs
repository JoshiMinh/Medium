// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Makes the files that tests and benchmarks play, with the `ffmpeg` program. It may be a GPL
//! build, because we only run it here and never ship it.
//!
//! Files are made once and kept in target/media.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub mod camera;
pub mod captions;
pub mod subtitles;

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

/// A white flash and a tone at every full second, in containers and codecs that keep time in
/// different ways.
pub const FLASH_AND_TONE: [Recipe; 3] = [
    recipe(
        "flash-aac.mp4",
        "-f lavfi -i color=black:s=320x180:r=50:d=5,drawbox=t=fill:color=white:enable=lt(mod(t\\,1)\\,0.1) \
         -f lavfi -i aevalsrc=0.8*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1):s=44100:d=5 \
         -c:v libx264 -bf 2 -pix_fmt yuv420p -c:a aac",
    ),
    recipe(
        "flash-opus.mkv",
        "-f lavfi -i color=black:s=320x180:r=50:d=5,drawbox=t=fill:color=white:enable=lt(mod(t\\,1)\\,0.1) \
         -f lavfi -i aevalsrc=0.8*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1):s=48000:d=5 \
         -c:v libx264 -bf 2 -pix_fmt yuv420p -c:a libopus",
    ),
    // Its timestamps do not start at zero.
    recipe(
        "flash-ac3.ts",
        "-f lavfi -i color=black:s=320x180:r=50:d=5,drawbox=t=fill:color=white:enable=lt(mod(t\\,1)\\,0.1) \
         -f lavfi -i aevalsrc=0.8*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1):s=48000:d=5 \
         -c:v libx264 -bf 2 -pix_fmt yuv420p -c:a ac3",
    ),
];
/// Four seconds with a keyframe every second, in containers that find a time in different ways.
pub const SEEKING: [Recipe; 6] = [
    recipe(
        "seek-h264.mp4",
        "-f lavfi -i testsrc2=s=320x180:r=25:d=4 -f lavfi -i sine=440:d=4 \
         -c:v libx264 -bf 2 -g 25 -pix_fmt yuv420p -c:a aac",
    ),
    recipe(
        "seek-hevc.mkv",
        "-f lavfi -i testsrc2=s=320x180:r=25:d=4 -f lavfi -i sine=440:d=4 \
         -c:v libx265 -x265-params log-level=error:keyint=25 -pix_fmt yuv420p -c:a libopus",
    ),
    recipe(
        "seek-h264.ts",
        "-f lavfi -i testsrc2=s=320x180:r=25:d=4 -f lavfi -i sine=440:d=4 \
         -c:v libx264 -bf 2 -g 25 -pix_fmt yuv420p -c:a ac3",
    ),
    recipe(
        "seek-mpeg2.mpg",
        "-f lavfi -i testsrc2=s=320x180:r=25:d=4 -f lavfi -i sine=440:d=4 \
         -c:v mpeg2video -bf 2 -g 25 -b:v 2M -c:a mp2",
    ),
    recipe(
        "seek-mpeg4.avi",
        "-f lavfi -i testsrc2=s=320x180:r=25:d=4 -f lavfi -i sine=440:d=4 \
         -c:v mpeg4 -g 25 -q:v 3 -c:a mp3",
    ),
    // No index at all.
    recipe(
        "seek-h264.h264",
        "-f lavfi -i testsrc2=s=320x180:r=25:d=4 -c:v libx264 -bf 0 -g 25 -pix_fmt yuv420p",
    ),
];
/// Four seconds with two sound tracks. The second one, in German, ends after one second.
pub const SHORT_TRACK: Recipe = recipe(
    "short-track.mkv",
    "-f lavfi -i testsrc2=s=320x180:r=50:d=4 -f lavfi -i sine=440:d=4 \
     -f lavfi -i sine=880:d=1 -map 0 -map 1 -map 2 -c:v libx264 -bf 2 -pix_fmt yuv420p \
     -c:a aac -metadata:s:a:0 language=eng -metadata:s:a:1 language=ger",
);
/// Twelve seconds with three sound tracks, whose tones are 440, 880 and 1760 Hz. The second one is
/// German.
pub const TRACKS: [Recipe; 2] = [
    recipe(
        "tracks.mkv",
        "-f lavfi -i testsrc2=s=320x180:r=50:d=12 -f lavfi -i sine=440:d=12 \
         -f lavfi -i sine=880:d=12 -f lavfi -i sine=1760:d=12 -map 0 -map 1 -map 2 -map 3 \
         -c:v libx264 -bf 2 -pix_fmt yuv420p -c:a:0 aac -c:a:1 libopus -c:a:2 flac \
         -metadata:s:a:0 language=eng -metadata:s:a:1 language=ger \
         -metadata:s:a:2 language=eng -metadata:s:a:2 title=Commentary",
    ),
    recipe(
        "tracks.ts",
        "-f lavfi -i testsrc2=s=320x180:r=50:d=12 -f lavfi -i sine=440:d=12 \
         -f lavfi -i sine=880:d=12 -f lavfi -i sine=1760:d=12 -map 0 -map 1 -map 2 -map 3 \
         -c:v libx264 -bf 2 -pix_fmt yuv420p -c:a:0 ac3 -c:a:1 mp2 -c:a:2 aac \
         -metadata:s:a:0 language=eng -metadata:s:a:1 language=ger",
    ),
];
/// As phones store a video that was filmed upright: wide pictures, and a note to turn them. The
/// left half is red and the right half blue.
pub const UPRIGHT: Recipe = recipe(
    "upright.mp4",
    "-noautorotate -display_rotation:v:0 -90 -f lavfi \
     -i color=red:s=640x360:r=25:d=2,drawbox=x=320:w=320:h=360:t=fill:color=blue \
     -c:v libx264 -pix_fmt yuv420p",
);
/// Sound without video.
pub const FLAC: Recipe = recipe(
    "tone-44khz-3s.flac",
    "-f lavfi -i sine=440:r=44100:d=3 -c:a flac",
);

/// A song with a cover inside and tags.
pub const COVERED: Recipe = recipe(
    "covered-3s.flac",
    "-f lavfi -i sine=440:r=44100:d=3 -f lavfi -i color=red:s=64x64:d=1 -map 0 -map 1 -frames:v 1 \
     -c:a flac -c:v png -disposition:v attached_pic -metadata artist=Tester -metadata album=Tones",
);

/// Long enough for the player to go on where one stopped, and small.
pub const LONG: Recipe = recipe(
    "long-400s.mp4",
    "-f lavfi -i testsrc2=s=64x36:r=5:d=400 -c:v libx264 -preset ultrafast -pix_fmt yuv420p",
);

/// The same still picture in every format, 300 by 200 pixels.
pub const STILLS: [Recipe; 7] = [
    recipe(
        "still.png",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1",
    ),
    recipe(
        "still.jpg",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -q:v 1 -pix_fmt yuvj444p",
    ),
    recipe(
        "still.webp",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -c:v libwebp -lossless 1 -pix_fmt bgra",
    ),
    // Without its own palette, ffmpeg uses 256 fixed colours.
    recipe(
        "still.gif",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 \
         -vf split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=none",
    ),
    recipe(
        "still.bmp",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -pix_fmt bgr24",
    ),
    recipe(
        "still.tiff",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -pix_fmt rgb24 -compression_algo deflate",
    ),
    recipe(
        "still.jxl",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -c:v libjxl -distance 0 -pix_fmt rgb24",
    ),
];
/// The picture of `STILLS` again, in the extended formats that ffmpeg can write. OpenEXR and
/// Radiance files hold amounts of light, so their colours are turned into those first.
pub const EXTENDED_STILLS: [Recipe; 10] = [
    recipe(
        "still.qoi",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -pix_fmt rgb24",
    ),
    recipe(
        "still.tga",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -pix_fmt bgr24",
    ),
    recipe(
        "still.ppm",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -pix_fmt rgb24",
    ),
    recipe(
        "still.pnm",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -c:v ppm -pix_fmt rgb24 -f image2",
    ),
    recipe(
        "still.pcx",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -pix_fmt rgb24",
    ),
    // With the 256 colours of a palette at its end.
    recipe(
        "palette.pcx",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 \
         -vf split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=none -pix_fmt pal8",
    ),
    recipe(
        "still.jp2",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -c:v libopenjpeg -pix_fmt rgb24",
    ),
    recipe(
        "still.j2k",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 -c:v libopenjpeg -format j2k -pix_fmt rgb24 -f image2",
    ),
    recipe(
        "still.exr",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 \
         -vf format=gbrpf32le,zscale=tin=iec61966-2-1:t=linear:pin=bt709:p=bt709:min=gbr:m=gbr \
         -pix_fmt gbrpf32le",
    ),
    recipe(
        "still.hdr",
        "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 \
         -vf format=gbrpf32le,zscale=tin=iec61966-2-1:t=linear:pin=bt709:p=bt709:min=gbr:m=gbr \
         -pix_fmt gbrpf32le",
    ),
];
/// The left half white and the right half black, in the forms with one channel.
pub const GREY_STILLS: [Recipe; 4] = [
    recipe(
        "halves.pgm",
        "-f lavfi -i color=black:s=30x20:r=1:d=1,drawbox=w=15:h=20:t=fill:color=white \
         -frames:v 1 -pix_fmt gray",
    ),
    // 16 bits.
    recipe(
        "halves-16.pgm",
        "-f lavfi -i color=black:s=30x20:r=1:d=1,drawbox=w=15:h=20:t=fill:color=white \
         -frames:v 1 -pix_fmt gray16be",
    ),
    recipe(
        "halves.pbm",
        "-f lavfi -i color=black:s=30x20:r=1:d=1,drawbox=w=15:h=20:t=fill:color=white \
         -frames:v 1 -pix_fmt monow",
    ),
    recipe(
        "halves.pcx",
        "-f lavfi -i color=black:s=30x20:r=1:d=1,drawbox=w=15:h=20:t=fill:color=white \
         -frames:v 1 -pix_fmt monob",
    ),
];
/// Half see-through grey. The file holds an eighth for each colour, which OpenEXR means as a quarter
/// multiplied by the opacity of a half.
pub const CLEAR_EXR: Recipe = recipe(
    "clear.exr",
    "-f lavfi -i color=black:s=30x20:r=1:d=1,format=gbrapf32le,geq=r=0.25:g=0.25:b=0.25:a=0.5 \
     -frames:v 1 -pix_fmt gbrapf32le",
);
/// An icon can't be larger than 256 pixels.
pub const ICON: Recipe = recipe(
    "icon.ico",
    "-f lavfi -i color=red:s=48x48:r=1:d=1 -frames:v 1 -c:v png -pix_fmt rgba",
);
/// Larger than the window of a test.
pub const WIDE_PICTURE: Recipe = recipe(
    "wide.png",
    "-f lavfi -i testsrc2=s=3840x2160:r=1:d=1 -frames:v 1",
);
/// The picture of `STILLS` again.
pub const AVIF: Recipe = recipe(
    "still.avif",
    "-f lavfi -i smptebars=s=300x200:r=1:d=1 -frames:v 1 \
     -c:v libaom-av1 -crf 1 -still-picture 1 -pix_fmt yuv444p",
);
/// Red, and half of it can be seen through.
pub const CLEAR_AVIF: Recipe = recipe(
    "clear.avif",
    "-f lavfi -i color=red@0.5:s=300x200:r=1:d=1,format=yuva444p \
     -filter_complex [0]split[a][b];[b]alphaextract[c] -map [a] -map [c] -frames:v 1 \
     -c:v libaom-av1 -crf 1 -still-picture 1 -pix_fmt:0 yuv444p",
);
/// The images of `MOVING` again.
pub const MOVING_AVIF: Recipe = recipe(
    "moving.avif",
    "-f lavfi -i color=black:s=64x48:r=5:d=1,format=rgb24,geq=r=N*50:g=N*50:b=N*50 \
     -c:v libaom-av1 -crf 5 -pix_fmt yuv444p",
);

/// Five images of 0.2 seconds each. The brightness goes up with every image.
pub const MOVING: [Recipe; 3] = [
    recipe(
        "moving.gif",
        "-f lavfi -i color=black:s=64x48:r=5:d=1,format=rgb24,geq=r=N*50:g=N*50:b=N*50 -loop 0 \
         -vf split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=none",
    ),
    recipe(
        "moving.apng",
        "-f lavfi -i color=black:s=64x48:r=5:d=1,format=rgb24,geq=r=N*50:g=N*50:b=N*50 -f apng -plays 0",
    ),
    recipe(
        "moving.webp",
        "-f lavfi -i color=black:s=64x48:r=5:d=1,format=rgb24,geq=r=N*50:g=N*50:b=N*50 \
         -c:v libwebp_anim -lossless 1 -loop 0",
    ),
];

/// A photo of 24 million pixels.
pub const PHOTO: Recipe = recipe(
    "photo-24mp.jpg",
    "-f lavfi -i testsrc2=s=6000x4000:r=1:d=1,noise=alls=20 -frames:v 1 -q:v 3 -pix_fmt yuvj420p",
);
/// What a camera stores in a photo as its preview.
pub const SMALL_PHOTO: Recipe = recipe(
    "photo-160x120.jpg",
    "-f lavfi -i testsrc2=s=160x120:r=1:d=1 -frames:v 1 -pix_fmt yuvj420p",
);

impl Recipe {
    /// The path of the file, made now if it is missing. Fails with ffmpeg's own words, for
    /// example if this computer lacks the encoder.
    pub fn file(&self) -> Result<PathBuf, String> {
        make(self.name, self.arguments.split_whitespace())
    }

    /// The same video again and again, with a tone. The video is copied, so this is fast.
    pub fn repeated(&self, times: u32) -> Result<PathBuf, String> {
        let file = self.file()?;
        let (again, file) = ((times - 1).to_string(), file.to_string_lossy());
        let video = ["-stream_loop", &again, "-i", &file];
        let sound = ["-f", "lavfi", "-i", "sine=440:r=44100"];
        let result = ["-c:v", "copy", "-c:a", "aac", "-shortest"];
        let arguments = [&video[..], &sound, &result].concat();
        make(&format!("{times}-times-{}", self.name), arguments)
    }
}

/// Makes a folder with copies of files, named as given.
pub fn folder(name: &str, files: &[(&str, &Recipe)]) -> Result<PathBuf, String> {
    let folder = media().join(name);
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    for (name, recipe) in files {
        let (from, to) = (recipe.file()?, folder.join(name));
        if !to.exists() {
            fs::copy(from, to).map_err(|e| e.to_string())?;
        }
    }
    Ok(folder)
}

fn media() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/media")
}

/// A number from the lines that `medium --stats` prints.
pub fn number(text: &str, name: &str) -> Option<f64> {
    let mut lines = text.lines();
    let value = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))?;
    value.split(' ').next()?.parse().ok()
}

fn make<'a>(
    name: &str,
    arguments: impl IntoIterator<Item = &'a str> + Clone,
) -> Result<PathBuf, String> {
    let folder = media();
    let path = folder.join(name);
    if path.exists() {
        return Ok(path);
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    // Tests run at the same time, so each one writes its own file and then renames it.
    let id = format!("{}-{:?}", std::process::id(), std::thread::current().id());
    let unfinished = folder.join(format!("unfinished-{id}-{name}"));
    let mut problem = String::from("ffmpeg is not installed");
    // An LGPL ffmpeg may come first in the path but lacks some encoders.
    for folder in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        let program = folder.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
        if !program.is_file() {
            continue;
        }
        let output = Command::new(program)
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(arguments.clone())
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
