# Medium: technical plan

Status: revision 2, approved. Phase 1 built, with idle memory above target, see [PHASE1.md](PHASE1.md); Phase 0 results in [PHASE0.md](PHASE0.md).
Date: 2026-12-22. Owner: StackBase Inc.

**Changed in this revision:** Rust is decided. Scope is Windows, macOS and Linux; mobile is out of the plan. Added the Windows replacement goal (section 1), interface direction (4), full format list (5), rules against duplicate code (3) and ranked suggestions (6).

## 1. Product

One small, fast app that opens any video, audio file or picture on Windows, macOS and Linux. No account, ads, subscription or telemetry.

On Windows it replaces three built-in apps at once: Media Player, legacy Windows Media Player and Photos.

### What the Windows apps get wrong, and our answer

| Weakness | Medium |
|---|---|
| Media Player idles at about 377 MB of memory, against 103 MB for the legacy player (one publication's test, hardware not stated) | Under 100 MB idle |
| HEVC needs a $0.99 Store extension. MPEG-2, VP9, AV1 and Ogg support also come as Store extensions | Works on first launch, no codec packs (HEVC subject to section 9) |
| Dolby Digital (AC-3) is no longer included with Windows from 11 24H2 | Built in |
| The modern player opens videos noticeably slower than the legacy one | First frame time is a release-blocking measurement |
| Separate apps for pictures and media | One app, one set of shortcuts |
| Legacy player is losing features, such as captions in a recent Insider build | One maintained app, and it imports Windows playlists |

Microsoft is improving Photos: a September 2026 update claims loading almost twice as fast. We should measure against current versions, not old complaints.

### Principles

Priorities, in order when they conflict: **speed, light weight, functionality**, then polish.

**From the ground up** means we write the player: sync, buffering, rendering, colour, audio engine, subtitle logic, playlists and interface. We do not write codecs; FFmpeg, dav1d and libass are libraries. We do not embed libmpv or libVLC or port their code.

**Not in 1.0:** transcoding, video editing, media server, casting, DRM streams, disc menus, plugins, mobile. The [feature roadmap](ROADMAP.md) proposes to change the first two to simple trimming and conversion; until it is approved, this line stands.

## 2. Stack

| Layer | Choice | Licence |
|---|---|---|
| Language | Rust | n/a |
| Containers and codecs | FFmpeg 9.1 or later, our own trimmed LGPL build, dynamically linked | LGPL-2.1+ |
| AV1 and AVIF | dav1d | BSD-2 |
| GPU | wgpu (DX12, Metal, Vulkan), our own shaders | MIT/Apache-2.0 |
| Interface | Slint | Royalty-free licence, attribution required |
| Audio output | cpal first, native WASAPI later | Apache-2.0 |
| Speed change without pitch shift | Signalsmith Stretch | MIT |
| Styled subtitles | libass, dynamic because of its FriBidi dependency | ISC / LGPL |
| Common images | `image` crate | MIT/Apache-2.0 |
| JPEG XL | `jxl`, a pure Rust decoder | BSD-3 |
| SVG | `resvg` | MIT/Apache-2.0 |
| Camera RAW | Embedded preview first, LibRaw (dynamic) for full decoding | LGPL-2.1 or CDDL |
| Local data | A text file of our own for history (SQLite if a library needs it), TOML for settings | MIT/Apache-2.0 (toml) |

### Interface framework

| Framework | For | Against |
|---|---|---|
| **Slint (recommended)** | Compiled UI, small runtime, native menus, tray icon and accessibility on all three OSes, can render to a texture we control, live preview while designing | Own markup language, attribution required, HDR overlay unproven |
| **iced (fallback)** | Pure Rust, draws with wgpu like we do, permissive licence | Pre-1.0, more work for accessibility and native feel |
| **GPUI** | Very fast, proven by the Zed editor | API shaped around Zed, uses its own renderer, so sharing the GPU with video is harder |
| **egui** | Simplest to combine with video | Looks like a developer tool; a modern interface takes heavy styling |
| **Tauri** | Easiest route to a modern look | Web view beside the video path: heavier, less frame control |

**Main technical risk:** Slint does not document this exact setup over HDR video. We own the window's swapchain, draw video ourselves, and lay the UI on top as a texture. Phase 0 confirmed this works on Windows. If macOS or Linux disagrees, only the `ui` crate changes to iced and the engine is kept.

wgpu is at 31.0.1 but Slint 1.19 supports wgpu 30, so we pin 30 until Slint moves.

## 3. Architecture

```
 file / URL ─► reader ─► demuxer ─┬─► video decoder ─► frame queue ─┐
                                  ├─► audio decoder ─► audio engine ─┼─► master clock
                                  └─► subtitles ─► cue store ────────┤
 picture ───► image decoder ─► tiles ───────────────────────────────►┤
                                                                     ▼
              UI ─► texture ─────────────────────────────► compositor ─► display
              ▲
              └── events ◄── player core ◄── commands ◄── UI, shortcuts, media keys, CLI
```

Pictures and video share one compositor, so zoom, pan, rotation, colour management, HDR and screenshots are each written once.

Rules that keep it fast:

1. The UI and playback never block each other. They exchange only commands and events.
2. Audio is the master clock. The audio callback never allocates, locks or does I/O.
3. Decoded frames stay on the GPU. Falling back to system memory is shown in the stats overlay.
4. Every queue is bounded by bytes.
5. Nothing loads until needed. Opening a picture never loads the audio engine or the video decoders.
6. Every seek carries a generation number, so stale frames are discarded.
7. Paused or minimised means close to zero CPU and GPU use.

### Hardware decoding

| OS | Decoder | Fallback |
|---|---|---|
| Windows | D3D12VA on the renderer's own DX12 device | D3D11VA, then software |
| macOS | VideoToolbox to Metal | Software |
| Linux | VA-API, Vulkan Video on NVIDIA | Software |

The Windows path is confirmed. A decoder error must move to the next fallback without stopping playback. The Metal import path is not confirmed in wgpu's documentation and still needs a test on a Mac. On two-GPU laptops, decoding and rendering must use the same GPU.

### Colour and HDR

Linear 16-bit float working space. SDR, wide gamut, HDR10 and HLG input. HDR output where the OS and display support it; otherwise our own tone mapping based on ITU-R BT.2390. ICC profiles for pictures and SDR video. Verified with reference images in tests.

### No duplicate code

One repository, one Cargo workspace, one application. Each fact lives in one place and everything else is generated from or reads it:

| Single source | Used by |
|---|---|
| **Format registry** | Decoder choice, open dialogs, folder browsing, Windows associations, macOS `Info.plist`, Linux MIME file, user documentation |
| **Command registry** | Menus, buttons, shortcuts, media keys, command palette, CLI |
| **Settings schema** | Storage, settings screen, defaults, CLI flags |
| **Design tokens** | Every colour, size and animation, light and dark |
| **Translation catalogue** | All text on all platforms |

Enforced automatically, not by good intentions:

- OS-specific code (`cfg(target_os)`) is allowed only in `platform` and in named decoder and audio backends. CI fails if it appears elsewhere.
- Each OS backend implements the same Rust trait and passes the same shared tests.
- One library per job. `cargo-deny` rejects duplicate dependency versions, GPL and AGPL licences, and known vulnerabilities.
- Shared code is extracted at the second real use, not in advance. Too many abstractions also make an app heavy.

```
Medium/
  app/            the one executable for all three OSes
  assets/         logo.svg (the only hand-edited source), app icons, build-icons.ps1
  crates/
    core/         state, commands, events, clock, playlists, format registry
    media/        reading, demuxing, decoding; the only crate touching FFmpeg
    render/       compositor, shaders, colour, HDR
    audio/        mixing, resampling, speed, output
    subtitles/    parsing, styling
    images/       picture decoding, tiling, metadata
    platform/     all OS integration
    ui/           interface; replaceable without touching the rest
  packaging/      installers, generated from the format registry
  tools/
    bench/        performance tests
    test-media/   makes the files for tests
  third_party/    FFmpeg build recipe and licence texts
  docs/
```

## 4. Interface

**Content first.** The window is the video or picture. Controls float over it and fade out after a moment. No permanent sidebar, no ribbon.

- **One window that adapts.** Video gets a seek bar with thumbnails. Music gets cover art, waveform and queue. Pictures get a filmstrip and zoom. Same layout grid, buttons and shortcuts in all three.
- **Native touches:** Mica on Windows 11, vibrancy on macOS, a plain solid surface on Linux; system accent colour, light and dark, correct window buttons on each OS.
- **Command palette** (Ctrl+K): type "subtitle delay" or "speed 1.5" instead of searching menus.
- **Two levels of settings:** a short page for most people, and a searchable advanced page.
- **Motion** under 200 ms, never delays an action, and respects the system's reduced motion setting.
- **Accessible:** full keyboard use, screen reader labels, high contrast, scaling to 200%.
- **First launch:** opens straight to a drop area with recent files. No welcome tour, no sign-in.

Mock-ups of the video, music and picture views come before UI work in Phase 2.

## 5. Formats

Files are identified by content, not extension, so a wrongly named file still opens. **Core** is tested on every change and offered as a file association. **Extended** plays through the same code but is tested less often. **Later** needs extra work.

### Video

| Tier | Extensions |
|---|---|
| Core | mp4, m4v, mov, mkv, webm, avi, wmv, asf, flv, ts, m2ts, mts, mpg, mpeg, vob, 3gp, 3g2, ogv |
| Extended | f4v, qt, m2v, m1v, mpv, divx, ogm, mxf, dv, rm, rmvb, wtv, dvr-ms, mjpeg, y4m, ivf, obu, h264, hevc, nut, gxf, amv, bik, smk |
| Later | iso and Blu-ray folders (unencrypted, main title only), insv and other 360° video |

Codecs: H.264, HEVC, AV1, VP8, VP9, MPEG-1/2/4, VC-1, WMV, Theora, ProRes, DNxHD, MJPEG, FFV1. Later: VVC.

### Audio

| Tier | Extensions |
|---|---|
| Core | mp3, m4a, aac, flac, wav, wma, ogg, oga, opus, aiff, aif, m4b, mka, ac3 |
| Extended | alac, eac3, dts, thd, ape, wv, tta, tak, mpc, mp2, caf, au, w64, rf64, amr, awb, dsf, dff, ra, spx, voc, shn |
| Later | mod, xm, it, s3m (libopenmpt, BSD); mid (needs a bundled instrument set) |

### Pictures

| Tier | Extensions |
|---|---|
| Core | jpg, jpeg, jfif, png, apng, gif, webp, avif, bmp, tif, tiff, ico, svg, svgz, jxl |
| Extended | heic, heif (subject to section 9), jp2, j2k, qoi, tga, dds, exr, hdr, pnm, ppm, pgm, pbm, pcx, cur |
| Camera RAW | dng, cr2, cr3, nef, nrw, arw, sr2, orf, rw2, raf, pef, srw, 3fr, iiq, x3f |
| Later | psd (flattened), kra and ora (flattened), cbz comic books, Ultra HDR JPEG, motion photos |

RAW files show their embedded preview immediately, then the full decode if the user zooms. HEIC goes through the OS or FFmpeg rather than libheif, whose own project page reports 89 security advisories in 2026.

### Subtitles, lyrics and playlists

| Type | Extensions |
|---|---|
| Subtitles | srt, ass, ssa, vtt, sub/idx, sup, smi, ttml, dfxp, sbv; embedded text, PGS, VobSub and closed captions |
| Lyrics | lrc, embedded tags |
| Playlists | m3u, m3u8, pls, xspf, cue; **wpl, asx and zpl**, so Windows Media Player users keep their playlists |

### Network

HTTP(S), HLS, DASH and RTSP in 1.0. Files on network drives already mounted by the OS work from the start. Later: direct SMB, DLNA.

## 6. Suggestions

Ideas beyond the brief, ranked by value for effort.

### Put in 1.0

| Suggestion | Why |
|---|---|
| **Quick preview:** select a file in Explorer, press a hotkey, see it, press again to close | Windows has no built-in equal of macOS Quick Look. Makes Medium a daily habit |
| **Folder as playlist:** open one file, arrow keys move through the rest, preloaded | Biggest single improvement for picture viewing |
| **Seek bar thumbnails**, made on demand and cached | Expected in a modern player |
| **Night mode:** evens out quiet speech and loud effects | Cheap to build, constantly useful |
| **Resume and history**, with a private mode that records nothing | Useful, and honest about privacy |
| **"Why won't this play?"** panel naming the exact codec and reason, plus stats for dropped frames | Windows says little more than "can't open" |
| **System media controls** and media keys, taskbar buttons, lock screen art | Small work, feels native |
| **Portable version** for Windows | Lightweight users expect it |

### Soon after 1.0

| Suggestion | Why |
|---|---|
| **Explorer thumbnails** for MKV, WebM, FLAC covers, RAW, JXL and others | Strong reason to install. Runs inside Explorer, so it must be extremely stable first |
| **Simple picture edits:** crop, rotate, resize, convert, strip location data | Needed to fully replace Photos |
| **Trim and export without re-encoding** | Instant, and no encoder licences |
| **Side-by-side compare** for two pictures or videos in sync | Useful to creators, rare in free apps |
| **On-device speech-to-text subtitles**, optional download | Strong feature; optional keeps the app small |
| **Music library** with tag reading | Only if users ask; it can bloat the app |

### Advise against

| Idea | Why not |
|---|---|
| Built-in codec packs or plugin store in 1.0 | Security risk and support load |
| Cloud sync, accounts, AI chat | The clutter people dislike in the Windows apps |
| Downloading from streaming sites | Breaks their terms and puts store listings at risk |
| Full video editor | A different product |

## 7. Performance targets

Proposed goals, not measurements. Phase 0 sets the baseline and we adjust once. Reference machine: i7-11800H laptop, Intel UHD and RTX 3050 Ti.

| Measure | Target |
|---|---|
| Cold start to usable window | under 400 ms |
| Double-click a video to first frame, app closed | under 600 ms |
| Same, app already open | under 150 ms |
| Double-click a 24 MP JPEG to visible, app closed | under 500 ms |
| Next picture in folder, preloaded | under 50 ms |
| Seek to keyframe, 1080p | under 50 ms |
| Dropped frames, 4K60 HDR, hardware decoding, 10 minutes | 0 |
| CPU for the same file | under 5% |
| Memory, idle | under 100 MB |
| Memory, 1080p playback | under 200 MB |
| Audio to video sync error | within 20 ms |
| Installer | under 40 MB |
| Background processes when closed | none |

Quick preview needs a small resident helper for its hotkey. It is therefore off by default, and is the one exception to the last row.

From Phase 1, a regression over 10% on the reference machine blocks a release. Media Player, Photos, VLC and mpv are measured on the same machine with the same files, so any claim of being faster is backed by data.

## 8. Phases

Each phase ends with something that runs and must meet its exit test.

| Phase | Work | Exit test |
|---|---|---|
| **0. Prove the risky parts** | Throwaway programs: hardware-decoded frame without a CPU copy, HDR output, Slint over that video. Measure the Windows apps | Works on Windows with a baseline; Metal and Linux paths confirmed or a fallback chosen; UI framework final |
| **1. Engine** | Registries, reader, decode, clock, audio, seeking, picture display, plain window. Builds on all three OSes from the first commit. `app/` uses the icons in `assets/`: `medium.ico` embedded on Windows, `medium.icns` in the macOS bundle, `logo.svg` and `medium.png` on Linux | Test set plays in sync; speed targets met on Windows |
| **2. Usable app** | Mock-ups, then the interface, subtitles, tracks, playlists, folder browsing, settings | Replaces Media Player and Photos for daily local files |
| **3. macOS and Linux** | Hardware decoding, packaging, native touches | Same test set passes on all three |
| **4. Colour, HDR, more formats** | HDR output, tone mapping, ICC, RAW, extended formats, network streams | Reference images pass; correct on real displays |
| **5. Release** | 1.0 suggestions, accessibility, translations, signing, updates, fuzzing, legal checks | Public 1.0 |

macOS and Linux now come before HDR, because all three are launch platforms and late porting is where duplicate code usually appears.

**Packages:** Windows installer, portable zip and winget; macOS universal DMG; Linux Flatpak and AppImage.

**Testing:** generated and freely licensed sample files including damaged ones; unit tests; image comparison for colour; fuzzing of every parser we write; CI on all three OSes. HDR, macOS and Linux graphics also need real hardware.

## 9. Legal and naming

Not legal advice. **Blocker** means needed before public release, not before Phase 0.

1. **Name: blocker.** A Medium Corporation (medium.com) holds live US registrations for MEDIUM that include class 9, the software class. The name is also hard to search for. Keep it as the working name, get a trademark check, and store the product name in one constant.
2. **HEVC and HEIC patents: blocker.** Access Advance licenses HEVC decoders in software. Its July 2026 overview describes a royalty per copy "sold" and a $25,000 yearly credit for compliant licensees, but does not say how a free download, or use of the operating system's decoder, is treated. Plan: prefer the OS or hardware decoder, and make software HEVC a separable component. Our "no codec packs" promise depends on this answer. Other codecs need the same check.
3. **FFmpeg (LGPL).** No `--enable-gpl` or `--enable-nonfree`, dynamic linking, publish the exact matching source and build line, credit it in the About box and licence, and do not forbid reverse engineering.
4. **Excluded as GPL:** libdvdcss, libdvdread, libdvdnav, Rubber Band, x264, x265, libmpv's default build. Hence no DVD menus.
5. **Slint** needs its attribution in the About screen or on the download page.
6. **Setting defaults on Windows.** Windows requires the user to confirm default apps, so Medium registers its formats and opens the right Settings page.

## 10. Decisions

| Decision | Proposed default | Needed by |
|---|---|---|
| UI framework | Slint, iced as fallback | Now, confirmed in Phase 0 |
| Source licence | Proprietary freeware, matching StackBase policy. Open source would build trust but is hard to reverse | Before the repository is public |
| Oldest OS versions | Windows 10 22H2, macOS 13, current Ubuntu LTS and Fedora | Phase 1 |
| 1.0 suggestions | All eight in section 6 | Phase 2 |
| Test hardware | A Mac, a Linux machine with AMD or Intel graphics, an HDR display | Phases 3 and 4 |
| Product name | Working name for now | Before public release |

**Tools, installed 2026-12-22:** Rust (stable, MSVC), Visual Studio Build Tools with the Windows SDK, and LLVM/libclang. The `ffmpeg` on the development machine is a GPL build. It may be used to make test files but must not be linked or shipped.

## 11. Sources

Checked 2026-12-22.

- Windows apps: [Media Player memory test and HEVC price](https://windowslatest.com/2026/08/19/windows-11-is-breaking-legacy-media-player-features-to-push-you-to-a-modern-app-that-uses-3x-more-ram/), [opening speed](https://www.windowslatest.com/2026/06/16/microsoft-reveals-windows-11s-media-player-isnt-dead-but-legacy-still-opens-videos-instantly/), [Photos update](https://www.windowslatest.com/2026/09/04/microsoft-just-made-windows-11s-photo-viewer-less-annoying-and-its-noticeably-faster/), [Microsoft's codec list](https://support.microsoft.com/en-au/windows/codecs-in-media-player-d5c2cdcd-83a2-4805-abb0-c6888138e456)
- wgpu: [releases](https://github.com/gfx-rs/wgpu/releases), [surface colour spaces](https://docs.rs/wgpu/latest/wgpu/enum.SurfaceColorSpace.html)
- Interface: [Slint licence](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md), [Slint platform API](https://docs.rs/slint/latest/slint/platform/index.html), [framework comparison](https://ruststudio.org/rust-gui-framework-comparison)
- FFmpeg: [legal checklist](https://ffmpeg.org/legal.html), [9.1 release](https://phoronix.com/news/FFmpeg-9.1-Released)
- Pictures: [jxl](https://lib.rs/crates/jxl), [image](https://lib.rs/crates/image), [resvg](https://lib.rs/crates/resvg), [libheif](https://github.com/strukturag/libheif), [LibRaw binding](https://github.com/Kilerd/libraw-rs)
- Legal: [HEVC Advance overview, July 2026](https://accessadvance.com/wp-content/uploads/2025/07/HEVC-Advance-Program-Overview-July-2026.pdf), [MEDIUM trademark, serial 85893084](https://trademark.justia.com/858/93/medium-85893084.html)

The format lists, and the licences of dav1d, cpal, libass, SQLite and libopenmpt, are from general knowledge. Formats are confirmed by the Phase 1 test set, and licences by the automated gate when each library is added. Framework judgements beyond the linked facts are our assessment.
