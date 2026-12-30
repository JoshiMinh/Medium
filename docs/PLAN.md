# Medium: plan

The one planning document: what Medium is, what is built, and how it is made. It replaces the technical plan, the feature roadmap and the phase findings; their full text stays in the git history. Date: 2026-12-27. Owner: StackBase Inc.

What comes next is in the [roadmap](ROADMAP.md).

- [1. Product](#1-product)
- [2. Where things stand](#2-where-things-stand)
- [3. Architecture and rules](#3-architecture-and-rules)
- [4. Interface](#4-interface)
- [5. Formats](#5-formats)
- [6. Upcoming work](#6-upcoming-work)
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
| Playback | Video and sound in sync, hardware decoding with fallback to software, exact seeking, resume, speed 0.25x to 4x with pitch kept, night mode, zoom and turn, frame by frame both ways, repeating a part between two points, no video decoding while minimised | Seek bar dragging is slow in long 4K videos; a step back decodes again from the last keyframe; bare streams (`.h264`, `.hevc`) have no picture times, so no step back or repeat; moving pictures still decode while minimised; minimising a real window is not covered by tests; HDR10 and HLG are mapped to SDR on every display, not yet tried by hand |
| Keys | A and D jump, hold D for 2x, Shift+A and Shift+D change speed, comma and period step one picture, P marks a part to repeat | Keys can't be changed |
| Pictures | All core formats and the extended ones but HEIC (which add 0.44 MB to the installer), zoom to 32x, turning, filmstrip, neighbours decoded in advance | Turning is not saved; no colour profiles; no RAW or HEIC; above about 50 MP nothing is prepared. EXR and HDR are clipped at white; of a DDS file only the first picture, and a few old kinds of pixel are refused |
| Slideshow | F5 goes round the pictures of the folder or playlist, 1 to 60 s each (usually 5), with a short fade through black unless animations are off; Escape, editing, changing files or opening a video or music stops it | No crossfade; does not keep the display awake; not tried on Windows |
| Video and music details | I shows container, codecs, resolution, frame and bit rates, sample rate, channels, decoder and dropped pictures. A file or stream that can't be decoded is named with its codec and the reason; the other stream still plays | Not tried on Windows or with hardware decoding; damage in only part of a stream is not reported |
| Picture details | I shows a panel, beside the picture in windows from 880 wide, with camera, lens, exposure, date, place as GPS numbers, size and file size, from Exif in JPEG, TIFF, PNG and WebP | None from AVIF and JPEG XL; not tried on Windows |
| Chapters, sound | Marks on the seek bar and keys for chapters, sound delay up to 2 s, volume up to 200% | Not tried on Windows; chapters have no list |
| Editing from the command line | Crop, resize, turn, flip and convert pictures; cut, extract sound and remove sound without encoding | Only the colour profile is kept of a picture's details; muxers added to the trimmed FFmpeg, installer size not measured again; not tried on Windows |
| Command line | `help`, `info` (also as JSON), progress and Ctrl+C that leaves nothing behind, many files at once with `--out-dir`; on Windows `medium.com` lets a terminal wait and see failure | `medium.com` not tried in a real terminal; the installer adds its folder to `PATH` only as an option |
| Converting | Video to AV1 and Opus (MP4, MKV, WebM) and GIF; sound to MP3, Opus, FLAC, WAV; command line and panel; on the command line also a quality and a largest size | Progress only in the panel; CPU only; one sound track, no subtitles; encoders added to the trimmed FFmpeg, not yet built on Windows and installer size not measured |
| Seek bar pictures | A picture of the keyframe under the pointer, decoded on its own thread on the CPU | Not stored; may come late for 4K video; not tried on Windows |
| Many files | A page (C with no video or music open, or "Convert many files") for pictures, video or sound: add files or folders, format, quality, size, a name pattern, output folder, the queue, and presets kept in the settings file | Not yet tried by hand |
| Panels | Crop, turn, resize, adjust colours and save a picture; trim without encoding; conversions in a queue with progress, pause and cancel, which asks before quitting; Copy puts an edited picture or a trimmed file on the clipboard | Not tried on Windows; Copy, the queue and the page for many files not yet tried by hand; fields take no clipboard; cue songs not tried |
| Folders | Arrow keys through a folder; delete to the Recycle Bin, rename and move, with undo | Order does not follow File Explorer |
| Captions | Files and embedded tracks, ASS with libass, delay and size, closed captions inside the pictures | Closed captions: CEA-608 first field only (no CEA-708 alone), listed once the first one plays, can be shifted later but not earlier, not tried on Windows or with hardware decoding; `sub` without `idx`; libass is not in a package |
| Lyrics | From an `lrc` file beside the song or from its tags; timed lines follow the song, others are plain text; Y shows and hides | Synchronised ID3 frames (SYLT) are not read; no times for single words; not tried on Windows |
| Sound tracks | Switch while playing, preferred language | Short silence at each change |
| Lists | m3u, m3u8, pls, xspf, cue, wpl, asx, zpl; shuffle and repeat | Can be changed and saved as m3u8, but cue parts can't; no internet entries; no gap between songs has not been checked by ear |
| Settings and history | Settings in pages and a TOML file, changeable shortcuts (the Keyboard page, saved in `[shortcuts]`; Alt, Enter, Tab, Backspace and End can't be assigned, and Leave full screen keeps Escape), history (all of it or single entries can be removed), private mode | Panels have no thumbnails |
| Bookmarks | Ctrl+B in video and music, dots on the seek bar, the chapter keys go to them too, kept when Medium renames or moves a file | No list of them; lost if a file is renamed outside Medium; not tried on Windows |
| Command palette | Ctrl+K, and on Windows a field in the title bar: commands that need nothing else, and up to five recent files | Not tried on Windows; its place on screen is fixed in three files (title-bar.slint, lib.rs, title_bar.rs) |
| Music page | Cover from the file, or `cover`, `folder` or `front` (JPEG, PNG) beside it; artist, album, year and format; a waveform that is also the seek bar. The list shows only with two or more songs | With lyrics, or below 560 × 440, the ordinary seek bar takes over |
| Mini window | Ctrl+M: for videos, a 420 × 280 window that stays over the others | Not tried on Windows |
| High contrast | A theme in the settings, taken on by itself while Windows uses one: black, white and yellow | Not tried on Windows |
| First and error screens | A box to drop a file into and up to four recent ones; the error screen copies its details | The clipboard is not tried on Windows; elsewhere it needs `wl-copy` or `xclip` |
| Track menus | Subtitles and sound tracks are picked from a list; S and B still go on to the next one | |
| Languages | English and Vietnamese, after the system or the setting. One gettext file for each language (`crates/ui/lang`), read by the interface and by Rust | Messages from FFmpeg and Windows, and the command line, stay English |
| Quick preview | "Quick preview" in the Explorer menu opens a small window that Escape closes | Installer only; on Windows 11 under "Show more options" |
| Compare | Two pictures side by side, zoomed and moved together | Pictures only |
| Media keys, taskbar | Media keys also without focus, the Windows media overlay, taskbar buttons and progress | Windows only; not yet tried by hand |
| Window | Own title bar, full screen, above-normal priority while starting | No screen reader support; title bar of the system on macOS and Linux |
| Packaging | Windows installer and Explorer thumbnail DLL; portable zip that keeps its data beside the program; previews for Linux (AppImage, tar.gz) and macOS (disk image) | Not signed; zip not tried yet; previews not tried on a real desktop, without hardware decoding, media keys or opening files from Finder |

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
| Sound | cpal; on Windows our own WASAPI for exclusive mode | Apache-2.0 |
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
```

**Speed rules**

1. Interface and playback never block each other; they exchange only commands and events.
2. Sound is the master clock. The audio callback never allocates, locks or does I/O.
3. Decoded frames stay on the GPU. A fall back to system memory is visible in the statistics.
4. Every queue is bounded by bytes.
5. Nothing loads until needed. A picture never loads the audio engine or FFmpeg's video decoders.
6. Every seek carries a generation number, so stale frames are dropped.
7. Paused or minimised means close to zero CPU and GPU.

**One source for each fact:** the format registry (`crates/core/src/formats.rs`), the command registry (`commands.rs`), the settings schema (`settings.rs`), design tokens and one translation file for each language.

**Code rules:** OS code only in `platform` and the named backends (`app/tests/source_rules.rs`); one library per job; no GPL or AGPL (`cargo deny`); no copied code; new files carry the StackBase copyright line; tests never open a visible window or take focus.

**Hardware decoding:** Windows D3D12VA on the renderer's device, then D3D11VA, then software. macOS VideoToolbox to Metal (not proven in wgpu). Linux VA-API, or Vulkan Video on NVIDIA. A decoder error moves to the next without stopping playback. Decoding and drawing use the same GPU.

**Colour:** linear 16-bit float working space; SDR, wide gamut, HDR10 and HLG in; HDR out where the display supports it, otherwise tone mapping after ITU-R BT.2390; ICC profiles; checked with reference images.

## 4. Interface

- **Content first:** the window is the video or picture; controls are a floating bar, at most 880 wide, that fades. No permanent sidebar or ribbon.
- **One window that adapts:** video gets a seek bar with thumbnails, music cover art, waveform and queue, pictures a filmstrip and zoom.
- **Look:** layered surfaces with soft shadows and a glow from the artwork, the same on every system; system accent, light and dark. High contrast stays flat.
- **Two levels of settings.** Motion under 300 ms that never delays an action and respects reduced motion.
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

## 6. Upcoming work

Planned work is only what the [roadmap](ROADMAP.md) lists, in four phases.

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
| Installer | under 40 MB | 23.8 million bytes (2026-12-30); 49.6 MB before the trimmed FFmpeg | |
| Processes left when closed | none | none | |

- **Memory (2026-12-30, Windows, NVIDIA, private memory, not measured like the table):** with graphics memory reserved in 8 MB blocks, the start page went from about 210 to 185 MB and a 1080p video from 346 to 324 MB. Giving back the drawing textures after 2 s without a drawing saves 31 to 66 MB of graphics memory in a 4K window, nothing at 1080p. `desired_maximum_frame_latency = 1` was rejected: Intel dropped frames at 4K.
- **Program size (2026-12-30, Windows build of the CI):** `opt-level = "s"` for the app, its interface, text, graphics and window libraries took `medium.exe` from 36,359,680 to 30,437,888 bytes. **Its effect on start time and dropped frames is not checked yet.** Large icon pictures stored as PNG had saved 323 KB.
- **Not kept:** FFmpeg without dxva2 and libaom's decoder. Its five libraries came to 34,867,200 bytes on Windows, only 319,488 fewer than in 1.1.0.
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
| Redesign before macOS and Linux? | Yes, but keep every change building on all three | settled: the interface is rebuilt |
| Left and Right for video | Change files; A and D jump (built) | settled |
| Video conversion in 1.0 | Trim without re-encoding in 1.0, conversion after | settled: the roadmap has conversion |
| Source licence | Proprietary freeware, per StackBase policy | before the repository is public |
| Oldest systems | Windows 10 22H2, macOS 13, current Ubuntu LTS and Fedora | Roadmap step 4.7 |
| Test hardware | A Mac, a Linux machine with AMD or Intel graphics | Roadmap step 4.7 |
| Product name | Working name for now | before release |

Checked 2026-12-22: [FFmpeg legal checklist](https://ffmpeg.org/legal.html), [Slint licence](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md), [HEVC Advance overview](https://accessadvance.com/wp-content/uploads/2025/07/HEVC-Advance-Program-Overview-July-2026.pdf), [MEDIUM trademark](https://trademark.justia.com/858/93/medium-85893084.html), [Microsoft's codec list](https://support.microsoft.com/en-au/windows/codecs-in-media-player-d5c2cdcd-83a2-4805-abb0-c6888138e456).
