# Medium: plan

The one planning document: what Medium is, what is built, and what is left. It replaces the technical plan, the feature roadmap and the phase findings; their full text stays in the git history. Date: 2026-12-27. Owner: StackBase Inc.

Work is split into **tracks** that separate sessions can do at the same time, not into phases.

- [1. Product](#1-product)
- [2. Where things stand](#2-where-things-stand)
- [3. Architecture and rules](#3-architecture-and-rules)
- [4. Interface](#4-interface)
- [5. Formats](#5-formats)
- [6. Work tracks](#6-work-tracks)
- [7. Performance targets and measurements](#7-performance-targets-and-measurements)
- [8. Lessons](#8-lessons)
- [9. Legal and naming](#9-legal-and-naming)
- [10. Decisions](#10-decisions)

## 1. Product

One small, fast app that opens any video, audio file or picture on Windows, macOS and Linux. No account, ads, subscription or telemetry. On Windows it replaces Media Player, legacy Windows Media Player and Photos.

| Weakness of the Windows apps | Medium |
|---|---|
| Media Player idles at about 377 MB, the legacy player at 103 MB (one publication's test) | Under 100 MB idle |
| HEVC needs a paid Store extension; MPEG-2, VP9, AV1 and Ogg come as extensions | Works on first launch, no codec packs (HEVC subject to section 9) |
| Dolby Digital is no longer included from Windows 11 24H2 | Built in |
| The modern player opens videos slower than the legacy one | First frame time blocks a release |
| Separate apps for pictures and media | One app, one set of shortcuts |

**Priorities,** in this order when they conflict: speed, light weight, functionality, then polish.

**From the ground up** means we write the player: sync, buffering, rendering, colour, sound, subtitle logic, playlists and interface. We do not write codecs (FFmpeg, dav1d and libass are libraries), and we do not embed or port libmpv or libVLC.

**Not planned:** a multi-clip video editor, effects and transitions, accounts, cloud, AI chat, downloading from streaming sites, disc menus, DRM streams, plugins, mobile.

## 2. Where things stand

### Built (Windows)

| Area | What works | Known limits |
|---|---|---|
| Playback | Video and sound in sync, hardware decoding with fallback to software, exact seeking, resume, speed 0.25x to 4x with pitch kept, night mode, zoom and turn, frame by frame both ways, repeating a part between two points, no video decoding while minimised | Seek bar dragging is slow in long 4K videos; a step back decodes again from the last keyframe; bare streams (`.h264`, `.hevc`) have no picture times, so no step back or repeat; moving pictures still decode while minimised; minimising a real window is not covered by tests; no HDR tone mapping |
| Keys | A and D jump, hold D for 2x, Shift+A and Shift+D change speed, comma and period step one picture, P marks a part to repeat | Keys can't be changed |
| Pictures | All core formats and the extended ones but HEIC (which add 0.44 MB to the installer), zoom to 32x, turning, filmstrip, neighbours decoded in advance | Turning is not saved; no colour profiles; no RAW or HEIC; above about 50 MP nothing is prepared. EXR and HDR are clipped at white; of a DDS file only the first picture, and a few old kinds of pixel are refused |
| Slideshow | F5 goes round the pictures of the folder or playlist, 1 to 60 s each (usually 5), with a short fade through black unless animations are off; Escape, editing, changing files or opening a video or music stops it | No crossfade; does not keep the display awake; not tried on Windows |
| Video and music details | I shows container, codecs, resolution, frame and bit rates, sample rate, channels, decoder and dropped pictures. A file or stream that can't be decoded is named with its codec and the reason; the other stream still plays | Not tried on Windows or with hardware decoding; damage in only part of a stream is not reported |
| Picture details | I shows a panel with camera, lens, exposure, date, place as GPS numbers, size and file size, from Exif in JPEG, TIFF, PNG and WebP | None from AVIF and JPEG XL; not tried on Windows |
| Chapters, sound | Marks on the seek bar and keys for chapters, sound delay up to 2 s, volume up to 200% | Not tried on Windows; chapters have no list |
| Editing from the command line | Crop, resize, turn, flip and convert pictures; cut, extract sound and remove sound without encoding | Only the colour profile is kept of a picture's details; muxers added to the trimmed FFmpeg, installer size not measured again; not tried on Windows |
| Converting | Video to AV1 and Opus (MP4, MKV, WebM) and GIF; sound to MP3, Opus, FLAC, WAV; command line and panel | Progress only in the panel; CPU only; one sound track, no subtitles; encoders added to the trimmed FFmpeg, not yet built on Windows and installer size not measured |
| Seek bar pictures | A picture of the keyframe under the pointer, decoded on its own thread on the CPU | Not stored; may come late for 4K video; not tried on Windows |
| Panels | Crop, turn, resize, adjust colours and save a picture; trim without encoding; convert with progress and Stop | Not tried on Windows; fields take no clipboard; cue songs not tried |
| Folders | Arrow keys through a folder; delete to the Recycle Bin, rename and move, with undo | Order does not follow File Explorer |
| Captions | Files and embedded tracks, ASS with libass, delay and size, closed captions inside the pictures | Closed captions: CEA-608 first field only (no CEA-708 alone), listed once the first one plays, can be shifted later but not earlier, not tried on Windows or with hardware decoding; `sub` without `idx`; libass is not in a package |
| Lyrics | From an `lrc` file beside the song or from its tags; timed lines follow the song, others are plain text; Y shows and hides | Synchronised ID3 frames (SYLT) are not read; no times for single words; not tried on Windows |
| Sound tracks | Switch while playing, preferred language | Short silence at each change |
| Lists | m3u, m3u8, pls, xspf, cue, wpl, asx, zpl; shuffle and repeat | Can be changed and saved as m3u8, but cue parts can't; no internet entries; no gap between songs has not been checked by ear |
| Settings and history | Settings page and TOML file, history, private mode | Panels have no thumbnails |
| Bookmarks | Ctrl+B in video and music, dots on the seek bar, the chapter keys go to them too, kept when Medium renames or moves a file | No list of them; lost if a file is renamed outside Medium; not tried on Windows |
| Window | Own title bar, full screen, above-normal priority while starting | No screen reader support; title bar of the system on macOS and Linux |
| Packaging | Windows installer and Explorer thumbnail DLL | Not signed, Slint notice missing |

### In progress

| What | Where | State |
|---|---|---|
| Keys, speed, delete, rename and move | `main` | Committed |
| Smaller installer (measured 2026-12-27, NVIDIA): trimmed FFmpeg 9.1, full link-time optimisation, DX12 only, previews before decoding, large JPEGs decoded at reduced size. Installer 18.1 MB from 49.6, installed 55 MB from 155. Strip filled: with previews 334 ms from 658, without 2.4 s from 2.8 (aim was 1.2). Next picture while thumbnails are made 21 ms from 28. Start and memory unchanged | `main` | Merged. Before the merge, all 292 tests passed with the trimmed FFmpeg and 88 formats matched; installer itself not run. Open: keep reduced JPEG decoding, which missed its aim |

## 3. Architecture and rules

| Layer | Choice | Licence |
|---|---|---|
| Language | Rust | n/a |
| Containers and codecs | FFmpeg 9.1 or later, our own trimmed LGPL build, dynamically linked | LGPL-2.1+ |
| AV1 and AVIF | dav1d | BSD-2 |
| GPU | wgpu 30 (pinned until Slint moves), our own shaders | MIT/Apache-2.0 |
| Interface | Slint (iced is the fallback) | Royalty-free, attribution required |
| Sound | cpal; native WASAPI later | Apache-2.0 |
| Speed without pitch change | Signalsmith Stretch | MIT |
| Styled subtitles | libass, dynamic because of FriBidi | ISC / LGPL |
| Pictures | `image`, `jxl`, `resvg`; `image_dds`, `hayro-jpeg2000`, `pcx`; LibRaw (dynamic) for RAW | MIT/Apache, BSD-3, LGPL or CDDL |
| Local data | TOML settings, a text file for history | MIT/Apache-2.0 |

```
 file or URL -> reader -> demuxer -> video decoder -> frame queue -.
                                  -> audio decoder -> audio engine -+-> clock
                                  -> subtitles ----> cue store ----'     |
 picture ------> image decoder ------------------------------------> compositor -> display
 interface -> texture ----------------------------------------------'
```

```
app/          the one program
crates/       core, media (only FFmpeg), render, audio, subtitles, styled (only libass),
              images, platform (only OS code), ui (only Slint), thumbnails
packaging/    installers
tools/        bench, test-media
third_party/  patched crates and their reasons
prototypes/   Phase 0 experiments, not reused
```

**Speed rules**

1. Interface and playback never block each other; they exchange only commands and events.
2. Sound is the master clock. The audio callback never allocates, locks or does I/O.
3. Decoded frames stay on the GPU. A fall back to system memory is visible in the statistics.
4. Every queue is bounded by bytes.
5. Nothing loads until needed. A picture never loads the audio engine or FFmpeg's video decoders.
6. Every seek carries a generation number, so stale frames are dropped.
7. Paused or minimised means close to zero CPU and GPU.

**One source for each fact:** the format registry (`crates/core/src/formats.rs`), the command registry (`commands.rs`), the settings schema (`settings.rs`), design tokens and, later, one translation catalogue.

**Code rules:** OS code only in `platform` and the named backends (`app/tests/source_rules.rs`); one library per job; no GPL or AGPL (`cargo deny`); no copied code; new files carry the StackBase copyright line; tests never open a visible window or take focus.

**Hardware decoding:** Windows D3D12VA on the renderer's device, then D3D11VA, then software. macOS VideoToolbox to Metal (not proven in wgpu). Linux VA-API, or Vulkan Video on NVIDIA. A decoder error moves to the next without stopping playback. Decoding and drawing use the same GPU.

**Colour:** linear 16-bit float working space; SDR, wide gamut, HDR10 and HLG in; HDR out where the display supports it, otherwise tone mapping after ITU-R BT.2390; ICC profiles; checked with reference images.

## 4. Interface

- **Content first:** the window is the video or picture; controls float and fade. No permanent sidebar or ribbon.
- **One window that adapts:** video gets a seek bar with thumbnails, music cover art, waveform and queue, pictures a filmstrip and zoom.
- **Native:** Mica on Windows 11, vibrancy on macOS, plain surfaces on Linux; system accent, light and dark.
- **Two levels of settings.** Motion under 200 ms that never delays an action and respects reduced motion.
- **Accessible:** full keyboard use, screen reader labels, high contrast, scaling to 200%.
- **First start** opens to a drop area with recent files. No tour, no sign-in.

## 5. Formats

Files are identified by content, not name. **Core** is tested on every change and offered as a file association. **Extended** uses the same code and is tested less. **Later** needs extra work. A test (`formats.rs`) holds these tables and the registry together.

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
| Later | mod, xm, it, s3m (libopenmpt), mid (needs an instrument set) |

### Pictures

| Tier | Extensions |
|---|---|
| Core | jpg, jpeg, jfif, png, apng, gif, webp, avif, bmp, tif, tiff, ico, svg, svgz, jxl |
| Extended | heic, heif (subject to section 9), jp2, j2k, qoi, tga, dds, exr, hdr, pnm, ppm, pgm, pbm, pcx, cur |
| Camera RAW | dng, cr2, cr3, nef, nrw, arw, sr2, orf, rw2, raf, pef, srw, 3fr, iiq, x3f |
| Later | psd, kra and ora (flattened), cbz comic books, Ultra HDR JPEG, motion photos |

RAW shows the embedded preview first, then the full decode on zoom. HEIC goes through the OS or FFmpeg, not libheif.

### Subtitles, lyrics, playlists, network

| Type | Extensions |
|---|---|
| Subtitles | srt, ass, ssa, vtt, sub/idx, sup, smi, ttml, dfxp, sbv; embedded text, PGS, VobSub and closed captions |
| Lyrics | lrc, embedded tags |
| Playlists | m3u, m3u8, pls, xspf, cue; wpl, asx and zpl, so Windows Media Player users keep theirs |

Network, for 1.0: HTTP(S), HLS, DASH, RTSP. Mounted drives work already. Later: SMB, DLNA.

## 6. Work tracks

Each track is meant for one session in its own git worktree. Sizes: S, M, L. **New** marks an idea that was not in the earlier plans; new items are proposals.

### How to run tracks side by side

- One session per track, one branch per session, merged often.
- `app/src/main.rs`, `crates/ui/ui/main.slint`, `commands.rs` and `settings.rs` are touched by many tracks. Keep changes there small, put the work in a new module, and merge the smallest change first.
- A release build or test run slows the others' timings. Measure only on a calm computer.

| Track | Owns | Size | Can start | Waits for |
|---|---|---|---|---|
| A. Finish what is open | the two open branches | S | now | nothing |
| B. Size, speed and memory | `packaging/windows`, build settings, `bench` | M | after A | nothing |
| C. Playback | `media`, `audio`, `player.rs` | M | now | nothing |
| D. Picture formats and colour | `images`, new decoders | L | now | nothing |
| E. HDR and video colour | `render` | L | now | an HDR display to verify |
| F. Redesign | `ui`, `app` | L | mock-ups now | approved mock-ups |
| G. Editing and converting | new `edit` and `convert` crates | L | engine now | F for the panels |
| H. Library, playlists and network | `core`, `subtitles` | M | now | nothing |
| I. Windows integration | `platform`, `thumbnails` | M | now | nothing |
| J. macOS and Linux | OS backends, packaging | L | now | a Mac and a Linux machine |
| K. Release readiness | `.github`, licences, translations, fuzzing | M | now | legal answers |

Good first set to run together: C, D, H, K and the mock-ups of F. They share almost no files.

### A. Finish what is open

- Fix window tests that fail on a busy computer (deleting a playing video, styled subtitles, repeat and shuffle).
- Finish its checks: tests with the development and the trimmed FFmpeg, one sample of every format, installer size, a run of the packaged program without FFmpeg in `PATH`, timings before and after.
- Show the list of decoders, demuxers and protocols that the trimmed build lacks (vendor decoders, Japanese captions and teletext, AVS3, tracker music, all network protocols), before shipping it. Track H needs the protocols back.
- Fix the crash of video decoding tests under load.

Done when: one branch, all checks pass, installer under 40 MB, measured.

### B. Size, speed and memory

- Idle memory under 100 MB (103 MB on NVIDIA, 178 MB on Intel when last measured; a bare DX12 program on Intel already uses 104 MB, so decide on a target for each GPU).
- No dropped pictures on Intel over 10 minutes of 4K60; give each frame a presentation time and draw only on change.
- Next picture under 50 ms on a busy Intel: upload neighbours to the GPU in advance.
- Hold fewer frames for 4K (about 25 MB each).
- Word-breaking tables of the text engine are about 3 MB of the program; removing them breaks lines worse in Thai, Khmer and similar. Owner's decision.
- Explain the single starts of about 1 s on a calm computer.
- **New:** a performance check in CI that fails on a regression over 10%.

Done when: every target in section 7 is met or changed by decision.

### C. Playback

- Keep the seek bar pictures once made, and show keyframes first while dragging (S).
- Sound output over native WASAPI, exclusive mode later; test more than two channels (M).
- **New:** loudness matching between files (S).
- **New:** a "why won't this play?" panel naming the codec and reason, with dropped frame counts (S). Built, on the key I; not tried on Windows.

Done when: each has tests and playback targets still hold.

### D. Picture formats and colour

- Camera RAW: embedded preview, then LibRaw on zoom (L). A RAW beside a JPEG must no longer show a message.
- HEIC and HEIF, once section 9 allows it (M). The other extended formats are built.
- Extended formats, what is left: tone mapping of EXR and HDR (with E); DDS kinds R5G6B5, L8 and A8L8, and coding the light of BC6H and other floating point textures, which look too dark (S).
- ICC colour profiles and more than 8 bits (M).
- AVIF made of tiles; more than the first page of TIFF and first image of moving JPEG XL (S).
- Tiles for very large pictures (M).
- Later tier: psd, kra, ora, cbz, Ultra HDR, motion photos.
- **New:** picture details panel: camera, lens, exposure, date, place (S). Built; Exif of AVIF and JPEG XL is left.
- **New:** slideshow with a set time and simple transitions (S). Built (F5): a set time per picture and a short fade through black; not tried on Windows.

Done when: reference images match and damaged files never crash.

### E. HDR and video colour

- Linear 16-bit working space, wide gamut, HDR10 and HLG input (M).
- HDR output through scRGB, and tone mapping after BT.2390 otherwise (M).
- Colour matrix of ASS subtitles (S).
- Check frame sharing with the DX12 debug layer (S).

Done when: reference images pass and a real HDR display looks right.

### F. Redesign

Mock-ups first: one top row for name and window buttons; one bottom bar with fewer buttons; rare actions in a "more" menu and a command palette; one side panel at a time for queue, information, editing or converting. Draw start, video, music, picture, edit, convert and settings, also in a narrow window.

Then build:

- Command palette (Ctrl+K), with values, such as "speed 1.5".
- A small always-on-top window.
- Cover art and waveform for music; thumbnails on the start panels.
- **New:** changeable keyboard shortcuts, from the command registry.

Done when: mock-ups are approved; switching to a video takes under 150 ms.

### G. Editing and converting

The engine can be built and tested without an interface; the panels come with F.

Built: cropping, turning, flipping, resizing, brightness, contrast and saturation, and saving a copy; converting pictures, video and sound; trimming without re-encoding, extracting and removing sound. See section 2.

**Pictures, left:** straighten; warmth and auto; arrows, boxes, text, blur an area; undo and redo; replacing the original, which asks first; keeping a picture's other details or removing them by choice (a saved copy now keeps only the colour profile); lossless JPEG rotation and crop where the block grid allows; AVIF and JPEG XL output after measuring their size; many files at once, with name pattern and output folder.

**Video and sound, left:** exact cut that re-encodes and says so; save the frame. Presets ("Plays everywhere", "Smaller file", "Sound only", "GIF") with details under "Advanced". A queue with pause, at low priority.

| Output | Encoder |
|---|---|
| H.264, HEVC | Hardware or OS only, not x264 or x265 |
| AV1 | Hardware, else SVT-AV1 |
| VP9 | libvpx |
| AAC | OS, else FFmpeg's own |
| Opus, FLAC, WAV, MP3 | libopus, FFmpeg, FFmpeg, LAME |

Also: copy the picture or frame to the clipboard; **new:** combine pictures into one PDF. Encoders load only when used, and the installer is measured again.

Done when: saved files match references; no test can lose an original, also on a full disk or a killed program; each preset plays in Medium and the Windows player with sound within 20 ms.

### H. Library, playlists and network

- Open several files at once.
- Internet addresses: HTTP(S), HLS, DASH, RTSP. Needs TLS in the FFmpeg build and a security review.
- A list of everything opened, with removal of single entries; follow moved files.
- Order as File Explorer shows it.
- Music library with tag reading, only if users ask.
- **New:** search the folder or playlist by name.
- **New:** star or rate files while browsing, and move the chosen ones together.

### I. Windows integration

- A way from the Settings page to the default apps of Windows. File types are already registered by the installer.
- System media controls, media keys, taskbar buttons and progress, lock screen art.
- Quick preview: a hotkey in Explorer shows the file. Needs a small resident helper, so it is off by default.
- Explorer thumbnails for more formats; "Convert with Medium" in the menu (with G).
- Portable version that keeps settings beside the program.
- Ship libass, HarfBuzz, FreeType and FriBidi with their licences.
- **New:** "compare" two files side by side in step (S to M).

### J. macOS and Linux

- Build `media`, `render` and `ui` there; `core`, `images` and `platform` pass a type check, nothing has run.
- Hardware decoding paths; keep the title bar of the system.
- Packages: macOS universal DMG; Linux Flatpak and AppImage; one format registry feeds `Info.plist` and MIME files.
- CI on all three systems.

Done when: the same test set passes on all three.

### K. Release readiness

- CI that builds and tests the app: `.github/workflows/app.yml`, last passed before the newest features. Its runners have no GPU or sound device, so `.github/test.ps1` leaves out the tests that need one. `.github/workflows/release.yml` adds the installer to a published release, not yet run.
- Screen reader support (Slint offers it only through its own window code).
- Translations from one catalogue.
- Signing, updates, winget.
- Fuzzing of every parser we write.
- About page with Slint's notice and all licences; the legal items of section 9.
- **New:** a crash report written to a local file, sent only if the user chooses.

Done when: a signed public 1.0.

### Later ideas

Speech-to-text subtitles on the device as an optional download; **new:** subtitle search by file beside folders already used; **new:** casting to a television, if asked for.

## 7. Performance targets and measurements

Reference: i7-11800H laptop, Intel UHD and RTX 3050 Ti. A regression over 10% blocks a release. Compare with Media Player, Photos, VLC and mpv on the same files before claiming to be faster.

Last full benchmark: 2026-12-23, release build, 1280x720 off-screen, computer 29% busy, slowest of 5 warm starts. Later runs are noted.

| Measure | Target | NVIDIA | Intel |
|---|---|---|---|
| Window with the start screen | under 400 ms | 296 to 497 ms (calm, 2026-12-27: about 300) | 258 to 298 ms |
| 1080p video, app closed | under 600 ms | 310 to 388 ms | 300 to 336 ms |
| 1080p video, app open | under 150 ms | 55 to 73 ms | 47 to 111 ms |
| 24 MP JPEG, app closed | under 500 ms | 309 to 409 ms | 308 to 333 ms |
| Next picture, prepared | under 50 ms | 19 to 39 ms | 24 to 63 ms |
| Seek to a keyframe, 1080p | under 50 ms | 5 to 10 ms | 3 to 10 ms |
| Dropped, 4K60 HDR, 10 minutes | 0 | 0 (2026-12-23) | 0 to 14 |
| CPU, 4K60 | under 5% | 0.5% | 0.6% |
| Memory, idle | under 100 MB | **103 MB** | **178 MB** |
| Memory, 1080p60 | under 200 MB | 166 MB | **265 MB** |
| Sound and picture apart | 20 ms | 3 to 20 ms | 4 to 7 ms |
| Installer | under 40 MB | 18.1 MB 49.6 MB before the trimmed FFmpeg | |
| Processes left when closed | none | none | |

- **Start time is mostly the driver:** creating the first DirectX 12 device takes about 0.25 s on NVIDIA, also in an empty program. The GPU already opens before the window.
- **Filmstrip (2026-12-27, before `smaller-installer`):** 11 thumbnails of 24 MP photos in 3.0 s without stored previews, 0.65 s with; next picture 5 to 9 ms slower meanwhile.
- **Not measured:** first start after booting, a real display, a 4K window, camera photos, folders with thousands of files, network drives, macOS and Linux.
- **Not tested by automatic tests:** real full screen, file dialog, dropping files, sound as heard, anything that needs a visible window. Tests that depend on time can fail on an overloaded computer.

## 8. Lessons

1. Use FFmpeg 9.1 or later: 9.0.2 fails on 4K HEVC from NVIDIA's encoder with DX12, and recorders use that encoder.
2. A failing decoder can remove the GPU. Open the GPU again and continue with the next decoder. FFmpeg 9.0 keeps a reference to the device, which we release ourselves.
3. Close decoders before the GPU. wgpu can panic if the GPU is lost during a copy; the render thread catches it.
4. After a panic Slint can't be used again on that thread, so the interface thread ends with the lost GPU.
5. Compile shaders in advance, without debug information, so they fit the build that ships. Open only one GPU. Turn off indirect draw checks.
6. FFmpeg's import libraries can't delay loading; `medium-media` makes its own from the `.def` files. A missing library names itself and pictures still open.
7. Drawing and decoding threads register as media playback, or busy computers drop pictures.
8. Off-screen windows can still take focus unless styled not to.
9. Restoring a source file with its old date makes cargo keep the previous build.

## 9. Legal and naming

Not legal advice. **Blocker** means needed before public release.

1. **Name, blocker.** A Medium Corporation holds live US registrations for MEDIUM in class 9, software. The name is also hard to search for. Get a trademark check; the product name is one constant.
2. **HEVC and HEIC patents, blocker.** Access Advance licenses software HEVC decoders, and how a free download or the OS decoder is treated is unclear. Prefer OS or hardware decoding and keep software HEVC separable. Other codecs and any encoder need the same check.
3. **FFmpeg (LGPL).** No GPL or nonfree switches, dynamic linking, publish the exact source and build line, credit it, don't forbid reverse engineering.
4. **Excluded as GPL:** libdvdcss, libdvdread, libdvdnav, Rubber Band, x264, x265, libmpv's default build.
5. **Slint** needs its attribution in the About page or on the download page.
6. **Default apps on Windows** are confirmed by the user; Medium registers formats and opens the Settings page.

## 10. Decisions

| Question | Proposed | Needed by |
|---|---|---|
| Redesign before macOS and Linux? | Yes, but keep every change building on all three | Track F |
| Left and Right for video | Change files; A and D jump (built) | settled |
| Video conversion in 1.0 | Trim without re-encoding in 1.0, conversion after | Track G |
| Source licence | Proprietary freeware, per StackBase policy | before the repository is public |
| Oldest systems | Windows 10 22H2, macOS 13, current Ubuntu LTS and Fedora | Track J |
| Test hardware | A Mac, a Linux machine with AMD or Intel graphics, an HDR display | Tracks E and J |
| Product name | Working name for now | before release |

Checked 2026-12-22: [FFmpeg legal checklist](https://ffmpeg.org/legal.html), [Slint licence](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md), [HEVC Advance overview](https://accessadvance.com/wp-content/uploads/2025/07/HEVC-Advance-Program-Overview-July-2026.pdf), [MEDIUM trademark](https://trademark.justia.com/858/93/medium-85893084.html), [Microsoft's codec list](https://support.microsoft.com/en-au/windows/codecs-in-media-player-d5c2cdcd-83a2-4805-abb0-c6888138e456).
