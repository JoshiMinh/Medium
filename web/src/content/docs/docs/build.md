---
title: Build from source
description: Build and run the app from its source code on Windows.
---

To use the app, [install it](../install/). These steps are for working on its source code, on Windows, the only system it has been run on.

## What you need

- **Rust**, the stable version for MSVC, from [rustup.rs](https://rustup.rs)
- **Visual Studio Build Tools** with the Windows SDK
- **LLVM**, because the build needs its `libclang`
- **FFmpeg**, version 9.1 or later, as a *shared LGPL* build that includes the headers

## Point to FFmpeg

Set `FFMPEG_DIR` to the folder of FFmpeg, and add its `bin` folder to `PATH`. Replace the path with yours:

```powershell
$env:FFMPEG_DIR = 'C:\ffmpeg'
$env:PATH += ";$env:FFMPEG_DIR\bin"
```

This lasts until you close the terminal, like every change to `PATH` on this page.

## Styled subtitles (optional)

ASS subtitles can have their own fonts, positions, movement and karaoke. To see them that way, a build of your own needs **libass**, version 0.17 or later. Without it, they appear as simple text. The releases already have it.

Install it with [vcpkg](https://vcpkg.io):

```powershell
vcpkg install libass:x64-windows
```

Then add its folder to `PATH`. Replace the path with that of your vcpkg:

```powershell
$env:PATH += ';C:\vcpkg\installed\x64-windows\bin'
```

## Build and run

In the folder of the source code:

```powershell
cargo run --release
```

The first build takes a while. To open a file right away, name it at the end:

```powershell
cargo run --release -- 'C:\Videos\film.mkv'
```

## Options

| Option | What it does |
|---|---|
| `--mute` | Starts without sound |
| `--gpu NAME` | Uses the graphics card with this in its name, for example `--gpu Intel` |
| `--stats` | Prints measurements when the app closes |
| `--exit-at-end` | Closes the app when the file ends |
| `--exit-after SECONDS` | Closes the app after this time |
| `--background` | Keeps the window off the screen, without sound. Meant for tests |

## If it does not work

- **"set FFMPEG_DIR to the folder of an LGPL shared FFmpeg build"** means that the variable is missing in this terminal. Set it as shown above.
- **Pictures open but videos do not:** Windows can't find the FFmpeg files. Check that the `bin` folder is in `PATH`. Of all pictures, only AVIF needs FFmpeg.
- **ASS subtitles appear as simple text:** Windows can't find libass, or it is older than 0.17. See [Styled subtitles](#styled-subtitles-optional).
