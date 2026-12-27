# Medium: feature roadmap

Status: milestone 1 is built. The rest is proposed, not yet approved. Date: 2026-12-26. Owner: StackBase Inc.

This adds to the [technical plan](PLAN.md). The priorities stay: speed, light weight, functionality, then polish. Sizes are relative: S, M, L.

## Order

| # | Milestone | Size | Why here |
|---|---|---|---|
| 1 | New keys and playback speed | S to M | Asked for, and independent of the rest |
| 2 | Redesign: mock-ups | M | Tabs, editing and converting all need a place in the interface. Decide it once |
| 3 | Redesign: build, with tabs | L | Tabs change the title bar and the layout, so they belong to the redesign |
| 4 | Picture editing and picture conversion | M | No encoder licences, and it completes the replacement of Photos |
| 5 | Trimming and media conversion | L | Needs encoders, a bigger FFmpeg build and a licence check |

The plan puts macOS and Linux next, as Phase 3. These milestones come before it in this proposal. The cost is a larger port later, so every milestone must keep building on all three systems, with code for one system only in `crates/platform` and the named backends.

## 1. Keys and speed

Built on 2026-12-27.

| Key | Video and music | Pictures |
|---|---|---|
| A, D, tap | Jump back or forward, as far as the setting says | Previous or next file |
| D, hold | Play at 2x until released | Previous or next, repeating |
| A, hold | Jump back again and again | Previous or next, repeating |
| Shift+A, Shift+D | Slower or faster in steps of 0.25x, from 0.25x to 4x | Nothing |
| Left, Right | Previous or next file | Previous or next file; look around if enlarged |
| Up, Down | Volume, as now | As now |

- **Holding A does not play backwards.** Decoding in reverse is costly and stutters with most videos.
- **Speed keeps the pitch,** with Signalsmith Stretch as the plan says. The controls show the speed, and a click sets it back to 1x.
- **Sound track moves from A to B.**
- **A and D go by the place of the key,** so they also work on French and other layouts.
- **Page Up and Page Down stay** as a second way to change files.

How it works: the key table is in `crates/core/src/commands.rs`, tap and hold in `app/src/holding.rs`, and the stretching in `crates/audio/src/stretch.rs`. On a change of speed, the sound thread makes the sound that is not heard yet again from the last three seconds it decoded, so the pictures never wait and the file needs no jump.

Measured on the reference laptop with FFmpeg 9.1: 4K60 HEVC at 2x drops no pictures, has no sound gaps, and pictures stay within 26 ms of the sound.

## 2. Redesign: mock-ups

Mock-ups come before code, as in Phase 2. Proposed direction:

- Content first, as now: controls float and fade.
- One row at the top for tabs, file name and window buttons.
- One bottom bar with fewer buttons. Rare actions go to a "more" menu and the command palette (Ctrl+K).
- A side panel that opens on request for the queue, file information, editing and converting. Only one at a time.
- A filmstrip for pictures and thumbnails on the seek bar.
- One set of colours, sizes and motion for every page, dark and light.

Views to draw: start, video, music, picture, edit, convert, settings, each with two tabs open and in a narrow window.

Done when: the mock-ups are approved.

## 3. Redesign and tabs

- Each tab has its own file or playlist, position, zoom and chosen tracks.
- **Only one tab plays.** The others keep their state but no decoder and no decoded frames. Coming back opens the file again at the same place. Music can go on while one looks at pictures in another tab.
- Ctrl+T new tab, Ctrl+W close, Ctrl+Shift+T reopen, Ctrl+Tab and Ctrl+1 to 9 switch. Drag to reorder.
- A file opened from Explorer becomes a tab in the running window. This needs a single running instance. A setting keeps one window per file.
- Tabs come back after a restart, if the setting is on. Private tabs are never saved.
- On macOS and Linux the tab row sits below the title bar of the system.

Keys that change: Repeat moves from Ctrl+T to Ctrl+L, and "Full size" keeps 1 but gives up Ctrl+1.

Done when: 10 open tabs add less than 5 MB of memory over one tab, and switching to a video takes under 150 ms.

## 4. Picture editing and conversion

Editing is for quick fixes, done in a few seconds.

| In | Out |
|---|---|
| Crop with fixed ratios, straighten | Layers and masks |
| Rotate and flip, saved to the file | Brushes and retouching |
| Resize | Filter packs |
| Brightness, contrast, saturation, warmth, auto | Curves, levels, colour grading |
| Arrows, boxes, text, blur or hide an area | Generating or removing objects |
| Remove location and other metadata | Project files |

- Undo and redo. Nothing changes on disk until saving.
- "Save a copy" is the default. Replacing the original asks first and keeps the colour profile and metadata.
- JPEG rotation and crop are lossless where the block grid allows (libjpeg-turbo).
- **Convert to:** JPEG, PNG, WebP, TIFF, BMP, ICO at first; AVIF and JPEG XL after measuring what their encoders add to the program. Lossy WebP needs libwebp.
- **Many files at once:** format, quality, largest side, name pattern, output folder.

Done when: saved files match reference images, and no test can lose an original, also when the disk is full or the program is killed.

## 5. Trimming and media conversion

Editing means one file and a range, not a timeline with clips.

- **Trim or cut out a part without re-encoding.** Instant and without quality loss, but cuts fall on keyframes, and the seek bar shows them.
- **Exact cut** re-encodes, and says so.
- Extract the sound, remove a sound track, save the current frame as a picture.
- **Convert with presets** ("Plays everywhere", "Smaller file", "Sound only", "GIF"), with format, quality and resolution behind "Advanced".
- A queue with progress, pause and cancel. It runs at low priority and never overwrites a file.

Encoders, all chosen to keep GPL code out:

| Output | Encoder |
|---|---|
| H.264, HEVC | Hardware or the operating system only. Not x264 or x265 |
| AV1 | Hardware, else SVT-AV1 |
| VP9 | libvpx |
| AAC | Operating system, else FFmpeg's own |
| Opus, FLAC, WAV, MP3 | libopus, FFmpeg, FFmpeg, LAME |

Before release: a patent check for H.264, HEVC and AAC encoding (plan, section 9). The installer target of under 40 MB must be measured again, and encoders load only when used.

Done when: each preset gives a file that Medium and the Windows player open, sound and picture stay within 20 ms, and playback drops no frames while a conversion runs.

## Also suggested

| Suggestion | With | Size |
|---|---|---|
| Delete to the Recycle Bin, rename and move to a folder while browsing, with undo. Built on 2026-12-27 | 1 | S |
| Frame by frame with , and . | 1 | S |
| Repeat a part between two points (A-B loop) | 1 | S |
| Command palette, Ctrl+K | 3 | M |
| Filmstrip and seek bar thumbnails | 3 | M |
| File information panel, with why a file won't play | 3 | S |
| Small always-on-top window | 3 | S |
| Remember the size and place of the window | 3 | S |
| Copy the picture or frame to the clipboard | 4 | S |
| "Convert with Medium" in the Explorer menu | 5 | M |

Later: compare two files side by side, night mode, quick preview from Explorer, speech-to-text subtitles.

Still not planned: a multi-clip video editor, effects and transitions, accounts, cloud, AI chat, downloading from streaming sites.

## Already open

These stay on the list and are not moved by this roadmap: idle memory above 100 MB, dropped frames on Intel, HDR output, camera RAW and extended formats, closed captions, screen reader support, and the Slint notice before a release.

## To decide

| Question | Proposed |
|---|---|
| Redesign before macOS and Linux? | Yes |
| Should Left and Right change files for video too? They skip 5 s today | Yes, A and D take over jumping |
| What must change in the look? | The direction in section 2, to be adjusted on the mock-ups |
| Video conversion in 1.0? | Trim without re-encoding in 1.0, full conversion after |
