<div align="center">

<img src="assets/logo.svg" alt="Medium logo" width="96">

# Medium

A free, small and fast video player, music player and photo viewer for Windows. No account, ads, subscription or telemetry. It goes online only to look for updates, when you ask it to.

[Website](https://joshiminh.github.io/Medium/) · [Download](https://github.com/JoshiMinh/Medium/releases/latest) · [Documentation](https://joshiminh.github.io/Medium/docs/)

</div>

![The start page, with recently opened files](web/src/assets/screenshots/home.png)

| Video | Music | Pictures |
|---|---|---|
| ![A video playing, with the controls below it](web/src/assets/screenshots/video.jpg) | ![The music page with a waveform and a list of songs](web/src/assets/screenshots/music.png) | ![A picture with thumbnails of its folder below](web/src/assets/screenshots/pictures.jpg) |

## Features

- **Video:** decoded by the graphics card where possible, with subtitles, sound tracks, chapters and speeds from 0.25x to 4x.
- **Music:** playlists, shuffle, repeat, cover art and lyrics.
- **Pictures:** JPEG, PNG, WebP, GIF, AVIF, JPEG XL, SVG and more. Zoom, compare two side by side, or run a slideshow.
- **Editing:** crop and resize pictures, trim video and music without re-encoding, and convert. The original file is not changed.
- **Private:** history stays on your computer, and private mode records nothing.

See [every format it opens](https://joshiminh.github.io/Medium/docs/formats/) and the [known limits](https://joshiminh.github.io/Medium/docs/limits/).

## Install

Medium needs Windows 10 22H2 or later.

**Installer:** download the file that ends in `-setup.exe` from the [newest release](https://github.com/JoshiMinh/Medium/releases/latest) and run it. It needs no administrator. It is not signed yet, so Windows may warn you: choose **More info**, then **Run anyway**.

**Portable:** download the file that ends in `-portable.zip`, unzip it and run `medium.exe`.

**Scoop:**

```powershell
scoop bucket add medium https://github.com/JoshiMinh/Medium
scoop install medium/medium
```

See the [code signing policy](https://joshiminh.github.io/Medium/docs/signing/).

Older versions are on the [Releases page](https://github.com/JoshiMinh/Medium/releases). Releases may also carry untested previews for Linux and macOS.

## Build from source

Medium is written in Rust, with FFmpeg, wgpu and Slint. You need:

- Rust (stable, MSVC) and Visual Studio Build Tools with the Windows SDK
- LLVM, for libclang
- An FFmpeg 9.1 or later LGPL shared build, with `FFMPEG_DIR` set to its folder and its `bin` folder in `PATH`
- Optional, for full ASS subtitle styles: libass (`vcpkg install libass:x64-windows`, with `installed\x64-windows\bin` in `PATH`)

```powershell
cargo run --release -- FILE
```

Run the checks before a commit. The tests need an `ffmpeg` program with x264, x265 and SVT-AV1.

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
cargo deny check
```

To build the installer, see the scripts in [packaging/windows](packaging/windows). More on the design is in the [plan](docs/PLAN.md).

## Licence

Medium is free software under the [GNU General Public License, version 3](LICENSE). Releases include FFmpeg under the LGPL and other libraries under their own licences, which are in the `licences` folder of the program.
