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

## Startup: a problem, with known causes

| Setup | Start to first frame |
|---|---|
| Default shader compiler (FXC), NVIDIA | 1130 to 1340 ms |
| Default, Intel | 1600 to 1870 ms |
| DXC compiler, NVIDIA | about 600 ms (867 ms on the first run) |
| DXC compiler, Intel | about 800 ms (1690 ms on the first run) |

The target is 400 ms. Where the time goes, and what to do:

1. **Compiling Slint's shaders:** about 730 ms with FXC, 170 ms with DXC. Ship DXC. The two DLLs add 15 MB before compression, which matters for the 40 MB installer target.
2. **Finding the GPU:** about 300 ms, because wgpu opens every GPU in the machine. Open only the one we need through wgpu's lower-level interface.
3. **Show the video before the UI.** The first video frame does not need Slint, so the UI can finish preparing just after it.

Fonts are not a problem at 13 ms.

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

1. Startup: open only the GPU we need, and show the video before the UI.
2. Validate frame sharing with the DX12 debug layer.
3. Repeat with FFmpeg 9.1.
4. Verify HDR on a real HDR display.
5. Test the Metal and Linux import paths.

Items 1 to 3 can be done on this machine. Items 4 and 5 need other hardware and do not block Phase 1 on Windows.
