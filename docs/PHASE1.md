# Phase 1 findings

Status: steps 1 to 3 of 6 done (workspace, video, sound). Measured 2026-12-23 on the i7-11800H reference laptop (Intel UHD, RTX 3050 Ti) with FFmpeg 9.0.2. The window was 1280x720 and off-screen, so these numbers count pictures handed to Windows, not pictures seen on the display. Other programs were running.

## Video

| | Target | NVIDIA | Intel |
|---|---|---|---|
| Dropped, 60 s of 4K60 10-bit HEVC | 0 | 0 of 3600 | 0 of 3600 |
| Longest gap between pictures (16.7 ms is ideal) | not set | 19.0 ms | 20.1 ms |
| Start to first picture, 1080p, 5 warm starts | 600 ms | 291 to 301 ms | 262 to 310 ms |
| Start to first picture, 4K, 1 start | 600 ms | 476 ms | 414 ms |
| Memory at 1080p, working set | 200 MB | 143 MB | **233 MB** |
| Memory with no file open, working set | 100 MB | 96 MB | **156 MB** |
| The same, private memory | not set | 160 MB | 181 MB |
| Peak private memory, 4K | not set | 611 MB | 599 MB |

Not measured yet: the 10 minute 4K60 run that dropped 1 (NVIDIA) and 14 (Intel) frames in Phase 0.

Decoded values equal software decoding exactly for H.264, AV1, 10-bit HEVC and three formats without hardware support, on both GPUs. Drawn pictures are also equal, except 10-bit HEVC on NVIDIA, which differs from software by at most 0.27 of one 8-bit step. Software keeps 10 bits at the bottom of 16, where the GPU rounds more when it blends colour samples.

## Sound

Sound is the master clock: the device reports when each sample will be heard, and pictures are shown when that time reaches them. Played muted, because tests must not disturb anyone.

| | Target | NVIDIA | Intel |
|---|---|---|---|
| Dropped, 32 s of 4K60 with sound | 0 | 0, twice | 0 |
| Latest picture after its sound | 20 ms | 3.3 and 8.1 ms | 4.2 ms |
| Times the device ran out of sound | 0 | 0 | 0 |

- Flashes and tones decoded from MP4 with AAC, Matroska with Opus and MPEG-TS with AC-3 match within 0.1 ms.
- Two copies playing 4K60 at the same time, one on each GPU, dropped 20 pictures (NVIDIA) and 1 (Intel) in 60 s, up to 71 ms late. Sound had no gaps.
- Not measured: the delay of the display and the loudspeakers, which needs a camera or a microphone. Not tested: unplugging the sound device, and more than two channels.

## Lessons

1. **A failing decoder can take the whole GPU with it.** FFmpeg 9.0.2 cannot decode 4K HEVC from NVIDIA's encoder with DX12 on NVIDIA. Windows then removes the DX12 device, which the renderer shares. Switching decoder is not enough: the app opens the GPU again and continues with DX11 decoding. The test file then shows all 120 pictures, the first after about 0.8 s.
2. **FFmpeg 9.0 keeps a reference to a DX12 device it was given,** although its header says it releases it. A lost GPU cannot be opened again while one reference is left. We release it ourselves in `crates/media/src/gpu/windows.rs`.
3. **Close decoders before the GPU.** wgpu unloads the DX12 library with its last object, so a decoder that is closed later crashes.
4. **Off-screen windows can still take focus.** Windows activates the next window when the active one closes. Background windows now carry the style that prevents it.

## Not done yet

- Pause, seeking and pictures: steps 4 and 5.
- Rotated videos play unrotated. HDR video is shown without tone mapping (Phase 4).
- FFmpeg 9.1: winget had no shared LGPL build on 2026-12-22.
- macOS and Linux: `core` and `platform` pass a type check for both, and `audio` for macOS. The other crates were not built there, because the FFmpeg and ALSA files for those systems are missing here. Nothing was run on them.
