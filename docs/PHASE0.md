# Phase 0 findings

Status: in progress. Measured 2026-12-22 on an i7-11800H laptop (Intel UHD, RTX 3050 Ti), 1080p display at 146 Hz, 1280x720 window. Single runs or small samples: good for spotting problems, not for marketing claims.

| Question | Answer |
|---|---|
| Can Slint draw over a video surface we own? | **Yes.** Correct pixel values and smooth on both GPUs |
| Can we output HDR (scRGB) from that surface? | **Surface yes, display not verified.** The attached display reports no HDR |
| Is a hardware-decoded frame usable without a CPU copy? | **Yes.** Identical to software decoding on both GPUs |
| Metal and Linux import paths | **Not tested yet.** Needs those machines |
| UI framework | **Slint confirmed** for Windows; iced fallback not needed so far |

## Slint over HDR

Prototype: `prototypes/hdr-overlay`. Slint renders to a transparent texture through its public `FemtoVGWGPURenderer::render_to_texture`. We blend it over a 16-bit float scRGB surface.

| Measure | NVIDIA | Intel |
|---|---|---|
| Late frames of 500, animated UI (two runs) | 0 and 1 | 0 and 2 |
| Late frames of 500, idle UI (two runs) | 0 and 0 | 0 and 2 |
| UI redraws while idle | 0 | 0 |
| CPU time per UI redraw, median | 0.29 to 0.32 ms | 0.38 to 0.41 ms |

The second run was after the memory change below, with other programs open. The late frames also appear when the UI is idle, so the UI is probably not the cause. The zero dropped frames target still needs a longer run on a quiet machine.

Pixel values read back from the GPU matched for 80 to 1000 nit video, opaque UI, and half-transparent UI over 1000 nits, within 1%.

Run it with `cargo run --release -p hdr-overlay -- --test` in `prototypes`. It exits with an error if a pixel check fails.

## Hardware decoding

Prototype: `prototypes/hw-decode`. FFmpeg's D3D12VA decoder runs on the same DX12 device as wgpu. We wrap its texture directly and the GPU waits on the decoder's fence, so no pixel data passes through the CPU.

**Accuracy:** 15 frames per file compared with software decoding, every luma and chroma value.

| File | NVIDIA | Intel |
|---|---|---|
| 1080p H.264 with B-frames | 0 differences | 0 differences |
| 1080p AV1 | 0 differences | 0 differences |
| 4K HEVC 10-bit (x265) | 0 differences | 0 differences |
| 4K HEVC (NVIDIA encoder) | **fails to decode, see below** | 0 differences |

**Playback**, 4K60 HEVC 10-bit at about 40 Mbit/s, 10 seconds, no audio or Slint yet:

| Measure | Target | NVIDIA | Intel |
|---|---|---|---|
| Dropped frames of 600, two runs | 0 in 10 minutes | 1 and 0 | 0 and 3 |
| CPU, whole machine | under 5% | 0.5 to 0.9% | 1.3 to 1.6% |
| Peak memory | not set for 4K | 282 to 295 MB | 634 to 653 MB |
| Start to first frame | 600 ms from double-click | 447 ms | 789 ms |

For 1080p, peak memory was 163 to 169 MB on NVIDIA and 259 MB on Intel, against a 200 MB target.

### What we learned

1. **Use FFmpeg 9.1 or later.** FFmpeg 9.0.2 fails on 4K HEVC from NVIDIA's encoder when decoding with DX12 on NVIDIA. FFmpeg's own program fails the same way, and 9.1 plays the same files. This matters because recording software commonly uses that encoder.
2. **Keep a fallback chain.** D3D11VA, Vulkan and CUDA all decoded the failing file. A hardware error must switch decoder, not stop playback.
3. **Shut down in order.** Closing the app while the decoder was still releasing its resources crashed it. Finishing GPU work, returning frames, then closing the decoder fixed it: 11 clean exits in a row in play mode.
4. **Frame pools dominate 4K memory.** Each 4K 10-bit frame is about 25 MB. We should hold as few as smooth playback allows.
5. **FFmpeg must be trimmed.** The three libraries we use are 110 MB in this full build, against a 40 MB installer target.

### Not proven

- Reading a frame while the decoder still uses it as a reference gives correct pixels here, but we have not validated it with Microsoft's DX12 debug layer, which is not installed on this machine.
- The test videos are generated patterns, not real footage.

To run it, set `FFMPEG_DIR` to an LGPL shared build, add its `bin` folder to `PATH`, then `cargo run --release -p hw-decode -- verify FILE` or `play FILE`.

## Startup

Prototype: `prototypes/startup`. The GPU, the file and the window open at the same time. Video starts as soon as a frame is ready, and Slint loads afterwards without holding it up.

1080p H.264, DXC shader compiler, counted from the start of `main`. Windows needs another 20 to 35 ms before that. "Before" is wgpu as published, "after" uses our patch that opens only one GPU.

| Step | NVIDIA before | NVIDIA after | Intel before | Intel after | Target |
|---|---|---|---|---|---|
| Video on screen, quiet PC | 382 ms | 335 ms | 538 ms | 328 ms | under 600 ms |
| Video on screen, other apps busy | 502 ms | 410 ms | 664 ms | 375 ms | under 600 ms |
| Interface visible, quiet PC | 544 ms | 499 ms | 720 ms | 507 ms | under 400 ms |
| Interface visible, other apps busy | 704 ms | 626 ms | 889 ms | 608 ms | under 400 ms |

Medians of 6 runs (quiet, with an early version of the patch) and 8 runs (busy, final version). In the busy set the slowest single Intel run took 873 ms. Video typically meets its target on a warm start. The interface does not yet. 4K60 HEVC with the final patch took 426 ms on NVIDIA and 341 ms on Intel, one run each.

### What we learned

1. **Ship DXC.** With Windows' default compiler (FXC) the first prototype took 1130 to 1340 ms on NVIDIA and 1600 to 1870 ms on Intel. The two DXC DLLs add 15 MB before compression, which matters for the 40 MB installer target.
2. **Show video first.** The interface appears about 160 to 230 ms after the video, and no frame was dropped while Slint loaded.
3. **wgpu opens every GPU in the machine.** wgpu 30 and 31.0.1 have no way to open only one, so we carry a small patch in [third_party](../third_party/README.md). wgpu has since added its own version, not released yet. Opening all GPUs in parallel does not help.
4. **The first run is much slower.** The first Intel run after a build took 1713 ms, against about 600 ms afterwards. The likely cause is the driver compiling shaders it has not seen before. Not investigated, and it is what a new user would see first.
5. **Intel spends about 170 to 210 ms on its first present**, NVIDIA under 10 ms. The only active display is attached to the NVIDIA GPU, and Windows loads the NVIDIA driver during exactly that step. Decoding without a window never loads it. Using the GPU the display is attached to may therefore be the better default. Not tested with a display attached to Intel.

### Not proven

- Playing 4K60 on Intel for 5 seconds dropped 5 of 301 frames in one run and none in the next. The target needs a 10 minute run.
- These runs used a window outside the desktop. NVIDIA and Intel times matched earlier visible runs within normal variation.

Prototype windows open outside the desktop and never take focus, so tests do not disturb whoever is using the computer. Add `--visible` to see them.

## Memory: also above target

| App, no video loaded | Working set |
|---|---|
| Prototype, wgpu defaults | 172 MB NVIDIA, 368 MB Intel |
| Prototype, `MemoryHints::MemoryUsage` | 113 MB NVIDIA, 202 MB Intel |
| mpv idle | 104 MB |
| Photos with a 24 MP JPEG | 320 to 341 MB, two processes |
| mpv playing 1080p60 H.264, for reference | 251 MB |

The target is under 100 MB idle. Integrated GPUs share system memory, so the target probably needs separate figures for each GPU type. Decide after the decoding test.

The new Windows Media Player is not installed on this machine, so it was not measured.

## Remaining

1. Bring the interface under 400 ms.
2. Measure and shorten the first run after installation.
3. Validate frame sharing with the DX12 debug layer.
4. Repeat with FFmpeg 9.1.
5. Play 4K60 for 10 minutes on Intel and find any dropped frames.
6. Verify HDR on a real HDR display.
7. Test the Metal and Linux import paths.

Items 1 to 5 can be done on this machine. Items 6 and 7 need other hardware and do not block Phase 1 on Windows.
