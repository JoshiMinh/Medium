# Medium: roadmap

The only planned work, in four sessions. What is built, the rules and the targets are in the [plan](PLAN.md). Date: 2026-12-28. Owner: StackBase Inc.

| Session | Status |
|---|---|
| 1. Interface | ✅ Written, released in 0.8.0. Last part still to be tried by hand |
| 2. File conversion and saving | ✅ Written, released in 0.9.0. Still to be tried by hand |
| 3. Sound and Windows | ✅ Written, released in 0.8.0. Still to be tried by hand |
| 4. Release | ⬜ Not started |

Ideas that were in earlier plans and are not listed here are dropped.

## Session 1: Interface

- Try the last part by hand on Windows.

## Session 2: File conversion and saving

The panels follow the design of session 1.

- Convert many files at once in the app: format, quality, size, names and output folder. The command line does this already.
- Conversion presets and a queue with progress, pause and cancel.
- Editing offers both **Copy** (the result goes to the clipboard) and **Save as new file**. The original is never overwritten.

### Where the code stands

- **Many files** work on their own page (`app/src/batching.rs`), with presets (`crates/core/src/presets.rs`), and on the command line (`app/src/tools/batch.rs`).
- **The panels** never save over a file. Pictures and trimmed copies are saved one at a time; conversions wait in a queue (`app/src/converting.rs`) that goes on when the panel closes.
- **Quality and size** of video and sound can be set on the command line (`Encoding` in `crates/media/src/encode.rs`). The size is that of the shorter side, so an upright video at 720 is 720 wide. The page for many files offers them; the Convert panel of one file does not.
- **Clipboard:** text, and since step 1 pictures and files (`Platform::copy`). All five steps are written and released in 0.9.0; ✅ means written, not tried by hand.

### Order

Each step is one or more commits that leave the app working.

| Step | Work | Where | Done when |
|---|---|---|---|
| ✅ 1. Copy | **Copy** beside **Save as new file** in the edit and trim panels. An edited picture goes to the clipboard as a picture; a trimmed file is written to a temporary folder of Medium, goes to the clipboard as a file, and is removed at a later start | `platform`, `app`, `ui` | Tests of the clipboard data and of the clean-up; pasting into Explorer, Paint and a chat app tried by hand |
| ✅ 2. Quality and size | Quality for video, Opus and MP3; a largest height for video. The usual values stay as now. The command line gets them too (`--quality`, `--max`) | `media`, `app` (tools) | Tests show the asked size, and that lower quality gives a smaller file |
| ✅ 3. Queue | A list of jobs run one at a time on its own thread, with progress of each and of all, pause, resume, cancel of one or all. It goes on when the panel closes or another file opens. The Convert panel uses it | `core` (the list), `app` | Tests of order, pause, cancel and failure: one failed file does not stop the rest, and no half-finished file stays |
| ✅ 4. Many files | A page to add files or a folder (dialog or drop), choose format, quality, size, names and output folder, and watch the queue. Names keep the original or follow a pattern with `{name}` and `{n}`; a taken name gets a number. English and Vietnamese | `platform` (choose many), `app`, `ui` | Off-screen page tests; a batch of 100 mixed pictures tried by hand while a video plays without dropped pictures |
| ✅ 5. Presets | Save the choices under a name, pick, rename and remove; kept in the settings file, so the portable version carries them | `core` (settings), `app`, `ui` | A preset is still there after a restart; a damaged entry is skipped |

Copy is first because it is small and independent. Steps 2 and 3 come before the page, which needs both.

### Proposed choices

- **Size** of a video is a largest height (1080, 720 or 480), not a target file size.
- **One batch holds one kind:** pictures, video or sound, so one set of choices fits all of it.
- **The queue is not kept** between starts. Quitting with jobs left asks first.
- **Not included:** hardware encoding, subtitles or more than one sound track, moving pictures.

### Checking

- Steps 2, 3 and 5 are covered by automatic tests. The clipboard and the file dialog need a Windows computer.
- Session 1's design has to stretch to the new page: the repository holds no mock-up of it.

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
| ✅ 1. Portable | A marker file beside the program keeps settings, history and bookmarks in a folder there. The release also makes a zip | `platform`, `packaging/windows`, `release.yml` | A test shows that nothing goes to `%APPDATA%` with the marker; the zip starts on a clean machine |
| ✅ 2. WASAPI | Volume, night mode and timing in one mixer for all outputs. Our own WASAPI output for exclusive mode, a setting that is off; cpal stays for shared sound, which it already does with WASAPI | `audio`, `platform` | Sound and picture stay within 20 ms; unplugging and Bluetooth still recover |
| ✅ 3. Media keys, taskbar | System media controls (keys, also without focus, and the Windows overlay); thumbnail buttons and progress | `platform`, `app` | Keys work with another window in front; tried by hand |
| ✅ 4. Compare | Two pictures side by side with shared zoom and position | `render`, `app`, `ui` | Off-screen tests of both halves |
| ✅ 5. Quick preview | "Quick preview" in Explorer's menu opens a small window that Escape closes | `app`, `packaging/windows` | The menu entry of an installed Medium opens it; tried by hand |

Portable is first because it is small and independent.

### Checking

- All of it is Windows work. GitHub's runners have no GPU and no sound device, so steps 2, 3 and 5 need a Windows computer.
- A changed shader needs `cargo run -p medium-ui --example record-shaders` on Windows.

## Session 4: Release

- Try the features added in 0.8.0 and 0.9.0 by hand on Windows, including closed captions with hardware decoding.
- macOS and Linux versions. Needs a Mac and a Linux machine.
- Less idle memory and no dropped frames on Intel.
- Signing, automatic updates and winget.
- About page with all licences and Slint's notice.
- Name trademark check and HEVC patent review. Both block a public release ([plan, section 9](PLAN.md#9-legal-and-naming)).
