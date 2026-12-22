# Phase 0 findings

Status: Windows part done except the items under Remaining. Measured 2026-12-22 on an i7-11800H laptop (Intel UHD, RTX 3050 Ti), 1080p display at 146 Hz, 1280x720 window. Single runs or small samples: good for spotting problems, not for marketing claims.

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

Prototype: `prototypes/startup`. The GPU, the file and the window open at the same time, and video never waits for Slint.

Time from the start of `main`, 1080p H.264. Windows needs another 20 to 35 ms before that.

| | NVIDIA | Intel | Target |
|---|---|---|---|
| Video on screen | 300 ms | 288 ms | under 600 ms |
| Interface visible | 300 ms | 288 ms | under 400 ms |
| Interface, first start after installing | about 465 ms | about 405 ms | none set |

Medians of 8 warm runs (ranges 296 to 313 and 281 to 297) and 4 first starts. A first start is imitated by running the program under a new name, because the driver then converts all shaders again.

How each change helped, as measured at the time:

| Change | Interface on NVIDIA | Interface on Intel |
|---|---|---|
| Work overlaps, video first | 544 ms | 720 ms |
| Only one GPU opened | 499 ms | 507 ms |
| Shaders compiled in advance, surface set up on the render thread | 324 ms | 284 ms |

### What we learned

1. **Compile shaders in advance.** Slint's main shader took 160 to 200 ms to compile at every start, even with Microsoft's faster DXC compiler. The compiled shaders are now part of the program (`prototypes/shader-store`, 83 KB). Shader model 5.1 is enough and one set works on both GPUs, so **DXC is not shipped**, which saves 15 MB before compression.
2. **Open only one GPU.** wgpu 30 and 31.0.1 open every GPU in the machine first. This and the previous point need a small patched copy of wgpu, described in [third_party](../third_party/README.md). Opening all GPUs in parallel does not help.
3. **Turn off wgpu's indirect draw checks.** We make no indirect draws. With the checks on, Intel's first start takes about 1620 ms instead of 405 ms, in 4 of 4 runs each. Opening the GPU gets about 310 ms faster. The rest is saved in Slint's first drawing, and we do not know why.
4. **Set up the window surface on the render thread.** On Intel it takes about 200 ms, because the only active display is attached to the NVIDIA GPU and Windows loads that driver to show the picture. Decoding without a window never loads it. Using the GPU the display is attached to may therefore be the better default. Not tested with a display attached to Intel.

## Long playback

4K60 HEVC 10-bit for 10 minutes, about 41 Mbit/s, with the interface animating and the PC in normal use:

| | NVIDIA | Intel | Target |
|---|---|---|---|
| Dropped frames of 36,000 | 1 | 14 | 0 |
| Longest gap | 24.9 ms | 41.2 ms | none set |
| CPU, whole machine | 0.6% | 1.1% | under 5% |
| Memory | 292 MB | 669 MB | not set for 4K |

At every drop, 2 or 3 decoded frames were ready, and the program was waiting 19 to 41 ms for Windows to free the next picture. So the decoder is not the limit. Intel's drops came in short bursts. Its extra handover to the display's GPU is a possible cause, not a proven one.

Ideas for Phase 1: give each frame a presentation time instead of drawing at every refresh, and draw only when the picture or interface changes.

### Not proven

- These runs used a window outside the desktop. Startup times matched earlier visible runs, but a visible or fullscreen window may drop fewer or more frames.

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

1. Repeat with FFmpeg 9.1, as an LGPL build.
2. Validate frame sharing with the DX12 debug layer.
3. Remove the last dropped frames in long 4K playback.
4. Bring idle memory under target.
5. Verify HDR on a real HDR display.
6. Test the Metal and Linux import paths.

Items 1 and 2 need something installed first. Items 3 and 4 belong to the Phase 1 engine. Items 5 and 6 need other hardware. None of them blocks Phase 1 on Windows.
