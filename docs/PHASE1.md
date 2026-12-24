# Phase 1 findings

Status: all 6 steps built (workspace, video, sound, pause and seeking, pictures, benchmark). Idle memory misses its target, and starting misses its targets on NVIDIA while the computer is busy.

Measured 2026-12-23 on the i7-11800H reference laptop (Intel UHD, RTX 3050 Ti) with FFmpeg 9.0.2. The window was 1280x720 and off-screen, so these numbers count pictures handed to Windows, not pictures seen on the display.

## Benchmark

The release build measured here compiled its shaders at every start, which was found only in Phase 2. The differences between the two GPUs probably come from the display, which seems to have been on Intel; see [PHASE2.md](PHASE2.md).

From `tools/bench` with `--minutes 10`, one GPU after the other. The computer was in use: the processor was 36% busy on average during the NVIDIA run and 26% during the Intel run, with moments near 100%. Times are the fastest and slowest of 5 warm starts, and the slowest counts.

| | Target | NVIDIA | Intel |
|---|---|---|---|
| Dropped, 10 minutes of 4K60 10-bit HEVC | 0 | 0 of 36,061 | 0 of 36,060 |
| Latest picture after its sound | 20 ms | **20.2 ms** | 7.2 ms |
| Longest time between pictures (16.7 ms is ideal) | not set | 35.3 ms | 22.7 ms |
| Gaps in the sound | 0 | 0 | 0 |
| Processor, 4K60 | under 5% | 0.6% | 0.5% |
| Window visible | under 400 ms | **376 to 1978 ms** | 72 to 184 ms |
| 1080p video, app closed | under 600 ms | **404 to 610 ms** | 101 to 107 ms |
| 1080p video, app already open | under 150 ms | 43 to 64 ms | 39 to 41 ms |
| 24-megapixel JPEG, app closed | under 500 ms | **420 to 604 ms** | 199 to 220 ms |
| Seek to a keyframe, 1080p | under 50 ms | 4 to 9 ms | 4 to 6 ms |
| Memory, idle | under 100 MB | **137 MB** | **114 MB** |
| Memory, 1080p60 | under 200 MB | 192 MB | 197 MB |
| Memory, 4K60 | not set | 317 MB | 543 MB |

- **Starting on NVIDIA depends on what else runs.** Earlier the same day, with less load, the same measurements gave 294 to 326 ms for the window, 322 to 348 ms for video and 344 to 413 ms for the JPEG. A repeat at 44% load was slower again, up to 1.6 s. Compared in turns under equal load, the final version was not slower than the one before the changes to thread priority.
- **Memory includes parts shared with other programs.** Not shared are 72 MB (NVIDIA) and 82 MB (Intel) when idle. Most of it belongs to the GPU driver. On the evening before, NVIDIA needed 93 MB instead of 137 MB; the reason is not known.
- **Not measured:** the first start after booting, the next picture in a folder (Phase 2) and the installer, which does not exist yet.

### How the dropped frames were fixed

The first 10-minute runs dropped 23 (NVIDIA) and 50 (Intel) pictures. Decoded pictures were waiting each time, but the drawing thread woke 10 to 29 ms late because other programs used the processor. The drawing and decoding threads now register with Windows as media playback (`Os::hurry_thread`), which lets them run first. With twice as many busy threads as cores, pictures were then at most 5.2 ms late, against 15.6 to 355 ms before.

## Video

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
- Not measured: the delay of the display and the loudspeakers, which needs a camera or a microphone. Not tested: more than two channels.
- **Changing the sound device works in a trial by hand.** When the device changed during a benchmark, probably Bluetooth headphones, Windows refused to open the default device again for over three minutes, and the video went on silently. The app now opens that device by its ID if this happens. A test shows that this way works. Changing the device while a video played then worked in a trial by hand on 2026-12-23. It is not known whether Windows refused the default device in that trial, so the original failure is not proven to be covered.

## Pause and seeking

A seek lands on the exact picture: decoding starts at the keyframe before it, and what comes before the requested time is not shown. Release build, one run each.

| Time until the picture is handed to Windows | Target | NVIDIA | Intel |
|---|---|---|---|
| 1080p60 H.264, 3 pictures after a keyframe | 50 ms | 10 ms | 8 ms |
| 1080p60 H.264, 114 pictures after a keyframe | none | 209 ms | 142 ms |
| 4K60 10-bit HEVC, 123 pictures after a keyframe | none | 345 ms | 346 ms |
| 4K60 10-bit HEVC, 224 pictures after a keyframe | none | 577 ms | 629 ms |
| CPU time used in 5 s of pause | close to 0 | 0 ms | 16 ms |

- Pictures after a seek equal those from playing up to that point in MP4, Matroska, MPEG-TS, MPEG-PS, AVI and raw H.264. After hardware seeks they equal software decoding on both GPUs.
- MPEG-TS and MPEG-PS find a packet near the time instead of a keyframe, so `Input::seek` checks for one and goes further back if needed.
- After a seek, FFmpeg prints "Could not get surface index" for HEVC. The pictures are still correct.
- Not done: a minimised window still decodes and draws. Dragging a future seek bar should show keyframes first, because exact 4K seeks are too slow for that.

## Pictures

JPEG, PNG, WebP and GIF, still and moving, through the `image` crate. Photos are turned as the camera noted. Files now open while the GPU is still starting.

| | Target | NVIDIA | Intel |
|---|---|---|---|
| 24-megapixel JPEG to first picture, 5 warm starts | 500 ms | 304 to 429 ms | 294 to 329 ms |
| Small PNG, 5 warm starts | none | 267 to 321 ms | 262 to 339 ms |
| Memory with the 24-megapixel JPEG open, private / working set | none | 384 / 196 MB | 420 / 393 MB |

- PNG, WebP and GIF decode to equal pixels, and are drawn exactly on both GPUs. JPEG at the best quality is 1.4 steps of 255 away on average.
- Pictures larger than the window are drawn from smaller versions made by the GPU, so fine patterns do not flicker.
- Drawn up to 16384 by 8192 pixels. Sides longer than 16384 are reduced after decoding.
- Damaged files show an error or the part that is intact.
- Not done: other formats of the registry, colour profiles and more than 8 bits (Phase 4), tiles and zoom (Phase 2).

## Lessons

1. **A failing decoder can take the whole GPU with it.** FFmpeg 9.0.2 cannot decode 4K HEVC from NVIDIA's encoder with DX12 on NVIDIA. Windows then removes the DX12 device, which the renderer shares. Switching decoder is not enough: the app opens the GPU again and continues with DX11 decoding. The test file then shows all 120 pictures, the first after about 0.8 s.
2. **FFmpeg 9.0 keeps a reference to a DX12 device it was given,** although its header says it releases it. A lost GPU cannot be opened again while one reference is left. We release it ourselves in `crates/media/src/gpu/windows.rs`.
3. **Close decoders before the GPU.** wgpu unloads the DX12 library with its last object, so a decoder that is closed later crashes.
4. **Off-screen windows can still take focus.** Windows activates the next window when the active one closes. Background windows now carry the style that prevents it.
5. **wgpu panics if the GPU is lost while it copies data.** It happened once in many runs under load. The render thread catches it and opens the GPU again. Proven with a panic put in by hand, because the real one could not be repeated in 36 tries.
6. **The import libraries shipped with this FFmpeg build cannot load its DLLs late.** The build script of `medium-media` makes new ones from the `.def` files. FFmpeg now loads with the first video or sound, not at every start.
7. **The GPU can be ready before the window.** Drawing then started twice, and the second surface for the same window failed. Forced by hand, 8 of 8 starts failed before the fix and none after. No automatic test covers it.

## Not done yet

- Rotated videos play unrotated (solved in Phase 2). HDR video is shown without tone mapping (Phase 4).
- FFmpeg 9.1: winget had no shared LGPL build on 2026-12-23.
- macOS and Linux: `core`, `images` and `platform` pass a type check for both, and `audio` for macOS. The other crates were not built there, because the FFmpeg and ALSA files for those systems are missing here. Nothing was run on them.
