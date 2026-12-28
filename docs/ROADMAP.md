# Medium: roadmap

The only planned work, in four sessions. Session 1 is under way: the mock-ups are approved, and the floating control bar, icons on the panel buttons, the command palette, the settings pages and changeable shortcuts are built. What is built, the rules and the targets are in the [plan](PLAN.md). Date: 2026-12-28. Owner: StackBase Inc.

Ideas that were in earlier plans and are not listed here are dropped.

## Session 1: Interface

- Redesign, starting with mock-ups. Mock-ups are approved before code.
- Always-on-top mini window.
- Cover art and waveform for music.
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

## Session 4: Release

- Try the features added in 0.8.0 by hand on Windows, including closed captions with hardware decoding.
- macOS and Linux versions. Needs a Mac and a Linux machine.
- Less idle memory and no dropped frames on Intel.
- Signing, automatic updates and winget.
- About page with all licences and Slint's notice.
- Name trademark check and HEVC patent review. Both block a public release ([plan, section 9](PLAN.md#9-legal-and-naming)).
