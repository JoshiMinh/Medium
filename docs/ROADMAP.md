# Medium: roadmap

One plan for all the work that is left, to be done in one session, in the order below. What is built, the rules and the targets are in the [plan](PLAN.md). Work that is not listed here is not planned. Date: 2026-12-28. Owner: StackBase Inc.

**Who:** **C** is Claude alone. **C+O** needs the owner at the computer: to look, listen, plug or unplug. **O** only the owner can do, or needs something this computer does not have.

## Rules while working

- One or more commits for each step, each leaving the app working on Windows, macOS and Linux.
- Fixes come before speed. Nothing new is added until phase 4.
- Tests run off-screen and never take focus. Anything that shows a window waits for the owner's agreement.
- A changed shader needs `cargo run -p medium-ui --example record-shaders` on Windows.
- A problem found by hand is fixed, or written down as a known limit in the [plan](PLAN.md#2-where-things-stand).
- A step is ticked only when its "done when" has been seen to hold.

## Phase 1: stable

| | Step | Who | Where | Done when |
|---|---|---|---|---|
| ☐ | 1.1 Find why `volume_shuffle_and_repeat_are_remembered` hung for 29 minutes on `main`; it may be a real hang of the app. Fix it. Likely cause, now changed: closing waited for interface frames that had piled up on a slow GPU; one is now drawn at a time | C | `app/tests`, `app` | Cause known and fixed |
| ☐ | 1.2 Find why `the_settings_page_stays_open_when_the_next_song_starts` failed in the same run: the app or the timing. Fix it | C | `app/tests`, `app` | The whole suite passes three times in a row on Windows |
| ☐ | 1.3 Force a panic on each thread of the running app, and check private mode leaves out file names | C+O | `app/src/crashes.rs` | Each leaves a readable entry in `crash.log` |
| ☐ | 1.4 Raise the damaged video and sound samples from 600 to thousands | C | `crates/media/tests/damaged.rs` | Nothing crashes; a broken file in a batch fails alone |

Both tests of 1.1 and 1.2 passed 25 times in a row on Linux, so look on Windows. A window test is stopped after three minutes and shows what the program printed; a run that hangs while closing says at which step.

## Phase 2: tried by hand

Build the installer and the portable zip first (`packaging/windows/build.ps1`), and try these on them.

| | What to try | Who | Passes when |
|---|---|---|---|
| ☐ | Interface: mini window, track menus, first and error screens, rounded panels, Vietnamese, command palette, high contrast | C+O | Each looks and works as designed |
| ☐ | Panels: crop, turn, resize, colours, save; trim; queue pause and cancel; quitting with jobs left | C+O | The original is never overwritten; quitting asks first |
| ☐ | **Copy** of an edited picture and of a trimmed file, pasted into Explorer, Paint and a chat app; the temporary file is gone at a later start | C+O | All three paste; clean-up happens |
| ☐ | A batch of 100 mixed pictures while a video plays; a preset after a restart | C+O | No dropped pictures; the preset is there |
| ☐ | Media keys with another window in front, the Windows media overlay, taskbar buttons and progress | C+O | All respond |
| ☐ | Exclusive sound; unplugging and Bluetooth | C+O | Sound recovers; sound and picture stay within 20 ms |
| ☐ | Portable zip on a clean machine | C+O | It starts, and nothing goes to `%APPDATA%` |
| ☐ | "Quick preview" from the menu of an installed Medium | C+O | Opens, and Escape closes it |
| ☐ | Command line: tick the tool in setup, then `medium` in a new terminal, and again after an update without it and after uninstalling; editing and converting commands | C+O | A terminal waits and sees failure; `PATH` holds Medium only while the tool is installed |
| ☐ | Converting video, GIF and sound with the built FFmpeg; installer size measured again | C | Every format converts; installer under 40 MB |
| ☐ | HDR10 and HLG, closed captions with hardware decoding, chapters, lyrics, bookmarks, picture and media details, slideshow, seek bar pictures, compare | C+O | Each works or is a known limit |
| ☐ | A lost GPU | C+O | Playback continues, or the app ends with a crash record |

## Phase 3: fast

| | Step | Who | Where | Done when |
|---|---|---|---|---|
| ☐ | 3.1 Run the benchmarks and compare with the [targets and last results](PLAN.md#7-performance-targets-and-measurements); add converting 100 pictures while a video plays. Compare with Media Player, Photos, VLC and mpv before claiming to be faster | C+O | `tools/bench` | New numbers in the plan; anything over 10% worse is listed |
| ☐ | 3.2 Speed up what 3.1 shows. Expected: rows only for what is visible and updates only of what changed on the page for many files; keyframes first when dragging the seek bar in long 4K videos; keep decoded frames for stepping back; less idle memory and no dropped frames on Intel | C | `ui`, `app`, `media`, `render` | The measured numbers meet their targets |
| ☐ | 3.3 Split the Windows tests (now over 40 minutes) into jobs that run side by side, and run them on pushes to `main` too | C | `.github` | Under 20 minutes, and every change on `main` is tested |

## Phase 4: release

| | Step | Who | Done when |
|---|---|---|---|
| ☐ | 4.1 Complete the About page in the settings with all licences. It has Slint's notice and names the main libraries | C | It lists every shipped library; `cargo deny` passes |
| ☐ | 4.2 Automatic updates | C | An older build updates itself to a newer one |
| ☐ | 4.3 Signing. The owner gets the certificate; then the release signs the installer and the program | O, then C | Windows shows the publisher's name |
| ☐ | 4.4 winget. Submitted only after the owner agrees | C+O | `winget install` works |
| ☐ | 4.5 Name trademark check | O | **Blocks a public release** ([plan, section 9](PLAN.md#9-legal-and-naming)) |
| ☐ | 4.6 HEVC and HEIC patent review, and the same check for other codecs and encoders | O | **Blocks a public release** |
| ☐ | 4.7 macOS and Linux versions. Releases build previews (`packaging/unix`), which nobody has tried on a real desktop. Needs a Mac and a Linux machine with AMD or Intel graphics | O, then C | Both build, open the core formats and pass the tests |

## Finished when

Every box above is ticked, or its row says why it cannot be: **O** steps that wait for the owner or for hardware are reported at the end of the session and stay open here.
