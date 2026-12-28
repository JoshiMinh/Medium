# Medium: roadmap

The only planned work, in four sessions. Only the portable version of session 3 is started. What is built, the rules and the targets are in the [plan](PLAN.md). Date: 2026-12-28. Owner: StackBase Inc.

Ideas that were in earlier plans and are not listed here are dropped.

## Session 1: Interface

- Redesign, starting with mock-ups. Mock-ups are approved before code.
- Command palette (Ctrl+K).
- Always-on-top mini window.
- Cover art and waveform for music.
- Changeable keyboard shortcuts.
- Screen reader support and translations.

## Session 2: File conversion and saving

The panels follow the design of session 1.

- Convert many files at once: format, quality, size, names and output folder.
- Conversion presets and a queue with progress, pause and cancel.
- Editing offers both **Copy** (the result goes to the clipboard) and **Save as new file**. The original is never overwritten.

## Session 3: Sound, HDR and Windows

- Better Windows sound output (native WASAPI).
- HDR video: HDR10 and HLG in, HDR output, and tone mapping on other displays. Needs an HDR display to check.
- Media keys and taskbar controls.
- Quick preview from Explorer.
- Portable version.
- Side-by-side compare.

### Where the code stands

- **Sound** already uses WASAPI: cpal opens it shared, event driven, with Windows converting the sample rate, and follows the default device. Native WASAPI has to add something to that.
- **HDR** is not handled. `frame.rs` reads the matrix and range, not the transfer or primaries, and `video.wgsl` writes the result straight to an 8-bit surface, so HDR10 looks washed out. The plan's linear 16-bit working space does not exist yet.
- **HDR output** is within reach: wgpu's DX12 backend offers a 16-bit float scRGB surface, and `prototypes/hdr-overlay` draws Slint over one. It has not been seen on an HDR display.

### Order

Each step is one or more commits that leave the app working.

| Step | Work | Where | Done when |
|---|---|---|---|
| 1. Portable | A marker file beside the program keeps settings, history and bookmarks in a folder there. The release also makes a zip | `platform`, `packaging/windows`, `release.yml` | A test shows that nothing goes to `%APPDATA%` with the marker; the zip starts on a clean machine |
| 2. Tone mapping | Read transfer, primaries and peak brightness; convert PQ and HLG; BT.2390 to SDR. SDR video keeps today's path. Seek bar pictures and thumbnails too | `media`, `render` | Reference values match in off-screen tests; 4K60 drops no more pictures than before |
| 3. HDR output | On an HDR display, a float surface; interface and subtitles at SDR white; follow the window between displays | `render`, `ui` | Checked by eye on an HDR display |
| 4. WASAPI | First move volume, night mode and timing out of the cpal callback so both outputs share them. Then our own output on Windows; cpal stays elsewhere | `audio`, `platform` | Sound and picture stay within 20 ms; unplugging and Bluetooth still recover |
| 5. Media keys, taskbar | System media controls (keys, also without focus, and the Windows overlay); thumbnail buttons and progress | `platform`, `app` | Keys work with another window in front; tried by hand |
| 6. Compare | Two pictures side by side with shared zoom and position | `render`, `app`, `ui` | Off-screen tests of both halves |
| 7. Quick preview | See the questions below | `platform`, `packaging/windows` | Depends on the choice |

Portable is first because it is small and independent. Tone mapping comes before HDR output because it can be tested without an HDR display and fixes what is wrong today. Preview is last because its design is open.

### Questions

| Question | Proposed | Needed by |
|---|---|---|
| What should native WASAPI improve? | An exclusive mode, off by default, for unchanged sample rate and no system mixing | Step 4 |
| What does compare take? | Pictures only; video later if wanted | Step 6 |
| What is quick preview? | "Quick preview" in Explorer's menu opens a small window that Escape closes. A Space key as on macOS needs a process that stays running; Explorer's preview pane means playing inside Explorer's host process | Step 7 |
| Session 3 before the redesign? | Yes for steps 1 to 5. Steps 6 and 7 add interface that session 1 would restyle | Step 6 |

### Checking

- Steps 1 to 7 are Windows work. GitHub's runners have no GPU and no sound device, so steps 3, 4, 5 and 7 need a Windows computer, and step 3 an HDR display.
- A changed shader needs `cargo run -p medium-ui --example record-shaders` on Windows (steps 2, 3 and possibly 6).

## Session 4: Release

- Try the features added in 0.8.0 by hand on Windows, including closed captions with hardware decoding.
- macOS and Linux versions. Needs a Mac and a Linux machine.
- Less idle memory and no dropped frames on Intel.
- Signing, automatic updates and winget.
- About page with all licences and Slint's notice.
- Name trademark check and HEVC patent review. Both block a public release ([plan, section 9](PLAN.md#9-legal-and-naming)).
