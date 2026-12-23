<img src="assets/logo.svg" alt="Medium logo" width="96">

# Medium

One small, fast app that opens any video, audio file or picture on Windows, macOS and Linux. No account, ads, subscription or telemetry.

Medium is a working name. It needs a trademark check before any public release.

## Status

Phase 1: the engine works on Windows. Playing 4K60 for 10 minutes drops no frames on NVIDIA or Intel. Idle memory is still above target. The app opens a plain window and plays video and sound in sync, with video decoded by the GPU where possible. Drop a file on the window to open it. Space pauses, the left and right arrows skip five seconds, and Home goes to the start. Pictures work too: JPEG, PNG, WebP and GIF. Measurements are in [docs/PHASE1.md](docs/PHASE1.md).

Phase 0 results, on Windows:

- Slint can draw its interface over a video surface that we own.
- Hardware-decoded frames can be used without copying them through the CPU.
- On a warm start, video and interface both appear in about 0.3 seconds, within target.
- Playing 4K60 for 10 minutes drops 1 frame on NVIDIA and 14 on Intel. The target is 0.
- Idle memory is above target.
- HDR output has not been verified on an HDR display.
- macOS and Linux have not been tested.

Details are in [docs/PHASE0.md](docs/PHASE0.md).

## Goals

Priorities, in order when they conflict: speed, light weight, functionality, then polish.

On Windows, Medium is meant to replace Media Player, Windows Media Player and Photos.

## Stack

| Part | Choice |
|---|---|
| Language | Rust |
| Containers and codecs | FFmpeg 9.1 or later (LGPL build), dav1d |
| Graphics | wgpu |
| Interface | Slint |

## Repository

| Path | Contents |
|---|---|
| `app/` | The program |
| `crates/core/` | Format and command registries, clock |
| `crates/images/` | Decoding of picture files |
| `crates/media/` | Reading and decoding. The only crate that uses FFmpeg |
| `crates/audio/` | Sound output, and the clock that playback follows |
| `crates/render/` | Drawing with the GPU |
| `crates/platform/` | Everything specific to one operating system |
| `assets/` | Logo, app icons and the icon build script |
| `docs/` | Technical plan and findings of each phase |
| `tools/bench/` | Measures the app against the targets of the plan |
| `tools/test-media/` | Makes the videos that tests play |
| `prototypes/` | Phase 0 experiments, not reused by the app |
| `third_party/` | Patched copy of `wgpu-hal`; see [third_party/README.md](third_party/README.md) |

## Running the app

You need:

- Rust (stable, MSVC) and Visual Studio Build Tools with the Windows SDK
- LLVM, for libclang
- An FFmpeg LGPL shared build. Set `FFMPEG_DIR` to its folder and add its `bin` folder to `PATH`

```powershell
cargo run --release -- FILE
```

`--background` keeps the window off the desktop and never takes focus or makes a sound. `--mute` only silences it. `--exit-after SECONDS` and `--exit-at-end` close it again. `--gpu NAME` picks a GPU by part of its name, and `--stats` prints measurements when the app closes.

Checks before each commit. The tests use background windows only, and need an `ffmpeg` program with x264, x265 and SVT-AV1 to make their videos:

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
cargo deny check
```

To measure the release build against the targets, close other programs and run this. Ten minutes of 4K video take about 3 GB in `target/media`, and the whole run about 24 minutes. Without `--minutes` it takes about 5:

```powershell
cargo run --release -p bench -- --minutes 10
```

After changing a shader or updating wgpu, rebuild the compiled shaders. A test fails if you forget:

```powershell
cargo run -p medium-render --example record-shaders
```

## Running the prototypes

You need Rust (stable, MSVC), Visual Studio Build Tools with the Windows SDK, and LLVM for libclang. Run these commands in `prototypes/`.

Interface drawn over an HDR surface, with pixel checks:

```powershell
cargo run --release -p hdr-overlay -- --test
```

Hardware decoding also needs an FFmpeg LGPL shared build. Set `FFMPEG_DIR` to its folder and add its `bin` folder to `PATH`, then replace `FILE` with a video file:

```powershell
cargo run --release -p hw-decode -- verify FILE
```

## Icons

`assets/logo.svg` is the source for all icons. After changing it, rebuild them (needs ImageMagick and PowerShell 7):

```powershell
./assets/build-icons.ps1
```

| File | Use |
|---|---|
| `assets/medium.ico` | Windows |
| `assets/medium.icns` | macOS |
| `assets/medium.png`, `assets/logo.svg` | Linux |

## Documentation

- [Technical plan](docs/PLAN.md)
- [Phase 0 findings](docs/PHASE0.md)
- [Phase 1 findings](docs/PHASE1.md)

## Licence

Not yet decided. The plan proposes proprietary freeware.
