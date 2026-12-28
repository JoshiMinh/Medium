# Medium: roadmap

The only planned work, in four sessions. Session 3 is written. It has not been tried on Windows, and its last two steps have not been compiled. What is built, the rules and the targets are in the [plan](PLAN.md). Date: 2026-12-28. Owner: StackBase Inc.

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

- Convert many files at once in the app: format, quality, size, names and output folder. The command line does this already.
- Conversion presets and a queue with progress, pause and cancel.
- Editing offers both **Copy** (the result goes to the clipboard) and **Save as new file**. The original is never overwritten.

## Session 3: Sound and Windows

- Better Windows sound output (native WASAPI).
- Media keys and taskbar controls.
- Quick preview from Explorer.
- Portable version.
- Side-by-side compare.

### Where the code stands

- **Sound** already uses WASAPI: cpal opens it shared, event driven, with Windows converting the sample rate, and follows the default device. Native WASAPI has to add something to that.

### Order

Each step is one or more commits that leave the app working.

| Step | Work | Where | Done when |
|---|---|---|---|
| 1. Portable | A marker file beside the program keeps settings, history and bookmarks in a folder there. The release also makes a zip | `platform`, `packaging/windows`, `release.yml` | A test shows that nothing goes to `%APPDATA%` with the marker; the zip starts on a clean machine |
| 2. WASAPI | Volume, night mode and timing in one mixer for all outputs. Our own WASAPI output for exclusive mode, a setting that is off; cpal stays for shared sound, which it already does with WASAPI | `audio`, `platform` | Sound and picture stay within 20 ms; unplugging and Bluetooth still recover |
| 3. Media keys, taskbar | System media controls (keys, also without focus, and the Windows overlay); thumbnail buttons and progress | `platform`, `app` | Keys work with another window in front; tried by hand |
| 4. Compare | Two pictures side by side with shared zoom and position | `render`, `app`, `ui` | Off-screen tests of both halves |
| 5. Quick preview | "Quick preview" in Explorer's menu opens a small window that Escape closes | `app`, `packaging/windows` | The menu entry of an installed Medium opens it; tried by hand |

Portable is first because it is small and independent.

### Checking

- All of it is Windows work. GitHub's runners have no GPU and no sound device, so steps 2, 3 and 5 need a Windows computer.
- A changed shader needs `cargo run -p medium-ui --example record-shaders` on Windows. The stored shaders are out of date now.

## Session 4: Release

- Try the features added in 0.8.0 by hand on Windows, including closed captions with hardware decoding.
- macOS and Linux versions. Needs a Mac and a Linux machine.
- Less idle memory and no dropped frames on Intel.
- Signing, automatic updates and winget.
- About page with all licences and Slint's notice.
- Name trademark check and HEVC patent review. Both block a public release ([plan, section 9](PLAN.md#9-legal-and-naming)).
