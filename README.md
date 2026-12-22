<img src="assets/logo.svg" alt="Medium logo" width="96">

# Medium

One small, fast app that opens any video, audio file or picture on Windows, macOS and Linux. No account, ads, subscription or telemetry.

Medium is a working name. It needs a trademark check before any public release.

## Status

Phase 0: testing the risky parts with throwaway prototypes. There is no usable app yet.

Results so far, on Windows:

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
| `assets/` | Logo, app icons and the icon build script |
| `docs/` | Technical plan and Phase 0 findings |
| `prototypes/` | Phase 0 experiments, not reused by the app |
| `third_party/` | Patched copy of `wgpu-hal`; see [third_party/README.md](third_party/README.md) |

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

## Licence

Not yet decided. The plan proposes proprietary freeware.
