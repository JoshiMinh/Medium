<img src="assets/logo.svg" alt="Medium logo" width="96">

# Medium

One small, fast app that opens any video, audio file or picture on Windows, macOS and Linux. No account, ads, subscription or telemetry.

[Website](https://joshiminh.github.io/Medium/) · [Download](https://github.com/JoshiMinh/Medium/releases/latest) · [Documentation](https://joshiminh.github.io/Medium/docs/)

Medium is a working name. It still needs a trademark check.

![The start page, with recently opened files](web/src/assets/screenshots/home.png)

| Video | Music | Pictures |
|---|---|---|
| ![A video playing, with the controls below it](web/src/assets/screenshots/video.jpg) | ![The music page with a waveform and a list of songs](web/src/assets/screenshots/music.png) | ![A picture with thumbnails of its folder below](web/src/assets/screenshots/pictures.jpg) |

## Status

Version 1.0 runs on Windows. Medium plays video and sound in sync, with video decoded by the GPU where possible, and shows JPEG, PNG, WebP, GIF, AVIF, JPEG XL, TIFF, BMP, SVG and icon files, and also JPEG 2000, QOI, TGA, DDS, OpenEXR, Radiance HDR, Netpbm, PCX and cursor files. From an open file you can go through the rest of its folder, and below a picture, thumbnails of the files beside it open any of them with one click. Videos show subtitles, from inside the file or from a file beside it, ASS subtitles with all their styles, and the closed captions that television puts inside the pictures. You can choose between the sound tracks of a file. Pictures can be enlarged, moved and turned. Playlists of the usual formats and cue sheets open too, and music can be shuffled and repeated. A settings page changes how all of this behaves, and Medium remembers the volume. A long video goes on where you stopped, the start page shows what you opened last, and a private mode records nothing. Idle memory is still above target. Measurements are in the [plan](docs/PLAN.md#7-performance-targets-and-measurements).

Open a file with the button, with Ctrl+O, or by dropping it on the window.

| Key | Action |
|---|---|
| Space | Play or pause |
| Left, Right, or Page Up, Page Down | Previous or next file in the folder or playlist. An enlarged picture is looked around with Left and Right |
| A, D | Jump back or forward five seconds, or as far as the settings say. Hold D to play at 2x until you let go. With a picture: previous or next file |
| Shift+A, Shift+D | Play slower or faster, from 0.25x to 4x, at the same pitch |
| Ctrl+H, Ctrl+T | Shuffle or repeat music and playlists |
| Delete | Move the file to the Recycle Bin and show the next one |
| F2 | Rename the file. It keeps its extension |
| F6, Shift+F6 | Move the file to a folder, or to the same folder as the last one |
| Ctrl+Z | Undo a delete, rename or move |
| , and . | Pause, and show the picture of a video before or after this one |
| P | Repeat a part: press where it starts, again where it ends, and a third time to stop |
| Home | Go to the start |
| J, K | Sound 0.1 seconds earlier or later |
| E | Edit the picture, or trim the video or music |
| C | Convert the video or music |
| N | Night mode: quiet speech louder, loud effects softer |
| +, -, R | Enlarge, reduce or turn a video or picture (Ctrl and the wheel zoom a video) |
| Ctrl+B | Bookmark this place in a video or music, or remove the bookmark within 2 seconds |
| Ctrl+Left, Ctrl+Right | Previous or next chapter or bookmark |
| Up, Down, mouse wheel | Volume, up to 200%. With a picture, the wheel enlarges at the pointer, and dragging moves the picture |
| + and -, 0, 1 | Enlarge or reduce a picture, fit it to the window, show it at full size |
| R, L | Turn a picture right or left |
| T | Show or hide the thumbnails below pictures. The wheel over them moves along the folder |
| I | Show or hide the details of the file. Of a picture: camera, exposure, date, place, size. Of video and music: container, codecs, resolution, rates, decoder, dropped pictures, and why a part can't be played |
| M | Mute |
| B | Next sound track |
| S | Next subtitles, or none |
| Y | Show or hide the lyrics of music, from an `.lrc` file beside it or from its tags |
| G, H | Subtitles 0.1 seconds earlier or later |
| Ctrl+Up, Ctrl+Down | Larger or smaller subtitles |
| V | Compare the picture with another one beside it, or stop. Both are zoomed and moved together, and the keys for the next and previous file change the one on the right |
| F5 | Start or stop a slideshow of the pictures in the folder or playlist. Each stays five seconds, or as long as the settings say |
| F, F11, double click | Full screen. On the title bar, a double click maximises the window |
| Escape | Stop the slideshow, leave full screen, or else close the file and go back to the start page |
| Ctrl+comma | Settings |
| Ctrl+P | Private mode: nothing is remembered |
| Tab, Enter | Move between buttons and press one |

The arrow at the top left of an open file goes back to the start page, and Medium keeps your place in the file. The settings have a switch for a search field at the top that opens the command palette; it is off at first, and Ctrl+K opens the palette either way.

In the app, the panels behind E and C crop, turn, resize, trim and convert, and always save a new file. Without opening a window, `medium convert`, `crop`, `resize`, `rotate` and `flip` change pictures, and `medium cut`, `extract-audio` and `remove-audio` copy parts of videos and music without encoding them again. `medium convert` also makes MP4, MKV, WebM (all with AV1 and Opus), GIF, MP3, Opus, FLAC and WAV files from video and music. `medium info` says what a file is made of, with `--json` for scripts, and `medium help` lists every tool. With `--out-dir` in place of `-o`, one command changes many files. They never overwrite a file. See [pictures](web/src/content/docs/docs/pictures.md) and [video](web/src/content/docs/docs/video.md).

The settings are in `settings.toml`, in `%APPDATA%\Medium` on Windows, `~/Library/Application Support/Medium` on macOS and `~/.config/medium` on Linux. You can also edit the file by hand while Medium is closed.

A file named `portable.txt` beside the program makes it portable: settings, history and bookmarks are then in a `data` folder beside it. The history holds full paths, so on a drive whose letter changes it does not find the files again. Windows and drivers may still keep traces of their own.

Otherwise, what you opened, and where you stopped, is in `history.txt`, in `%LOCALAPPDATA%\Medium` on Windows and beside the settings elsewhere. It never leaves your computer. Bookmarks are in `bookmarks.txt` beside it, and follow a file that Medium renames or moves; at most 200 files have them, 200 each. "Clear history" on the start or settings page empties both, and the setting "Remember what I opened" turns both off.

Phase 0 results, on Windows:

- Slint can draw its interface over a video surface that we own.
- Hardware-decoded frames can be used without copying them through the CPU.
- On a warm start, video and interface both appear in about 0.3 seconds, within target.
- Playing 4K60 for 10 minutes drops 1 frame on NVIDIA and 14 on Intel. The target is 0.
- Idle memory is above target.
- HDR output has not been verified on an HDR display.
- macOS and Linux have not been tested.

Details are in [docs/PLAN.md](docs/PLAN.md#8-lessons).

## Goals

Priorities, in order when they conflict: speed, light weight, functionality, then polish.

On Windows, Medium is meant to replace Media Player, Windows Media Player and Photos.

## Stack

| Part | Choice |
|---|---|
| Language | Rust |
| Containers and codecs | FFmpeg 9.1 or later (LGPL build), dav1d |
| Graphics | wgpu |
| Interface | Slint |
| Styled subtitles | libass, loaded only when needed |

## Repository

| Path | Contents |
|---|---|
| `app/` | The program |
| `crates/core/` | Format, command and settings registries, folders, playlists, clock |
| `crates/images/` | Decoding of picture files |
| `crates/subtitles/` | Reading of subtitle files and their simple styles |
| `crates/styled/` | Drawing of ASS subtitles with all their styles. The only crate that uses libass |
| `crates/edit/` | Changing and saving pictures |
| `crates/media/` | Reading, decoding and copying. The only crate that uses FFmpeg |
| `crates/audio/` | Sound output, and the clock that playback follows |
| `crates/render/` | Drawing with the GPU |
| `crates/ui/` | The interface. The only crate that uses Slint |
| `crates/platform/` | Everything specific to one operating system |
| `assets/` | Logo, app icons and the icon build script |
| `docs/` | Technical plan and findings of each phase |
| `web/` | The website: landing page and user documentation |
| `tools/bench/` | Measures the app against the targets of the plan |
| `tools/test-media/` | Makes the videos that tests play |
| `prototypes/` | Phase 0 experiments, not reused by the app |
| `third_party/` | Patched copies of `wgpu-hal` and Slint's renderer; see [third_party/README.md](third_party/README.md) |

## Running the app

You need:

- Rust (stable, MSVC) and Visual Studio Build Tools with the Windows SDK
- LLVM, for libclang
- An FFmpeg LGPL shared build. Set `FFMPEG_DIR` to its folder and add its `bin` folder to `PATH`
- For the full styles of ASS subtitles, libass 0.17 or later. On Windows, install it with `vcpkg install libass:x64-windows` and add `installed\x64-windows\bin` in the folder of vcpkg to `PATH`. Without it, the app shows these subtitles as simple text, and their tests skip themselves

```powershell
cargo run --release -- FILE
```

`--background` keeps the window off the desktop and never takes focus or makes a sound. `--mute` only silences it. `--exit-after SECONDS` and `--exit-at-end` close it again. `--gpu NAME` picks a GPU by part of its name, `--set NAME=VALUE` changes a setting for this run, `--settings FILE` uses another settings file, `--history FILE` another history (in the background there is none without it), `--private` starts in private mode, and `--stats` prints measurements when the app closes.

Checks before each commit. The tests use background windows only, and need an `ffmpeg` program with x264, x265 and SVT-AV1 to make their videos:

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
cargo deny check
```

To look at every page of the interface without opening a window, draw them into a folder:

```powershell
cargo run -p medium-ui --example draw-pages -- target/pages
```

To measure the release build against the targets, close other programs and run this. Ten minutes of 4K video take about 3 GB in `target/media`, and the whole run about 24 minutes. Without `--minutes` it takes about 5:

```powershell
cargo run --release -p bench -- --minutes 10
```

After changing a shader or updating wgpu or Slint, rebuild the compiled shaders. A test fails if you forget:

```powershell
cargo run -p medium-ui --example record-shaders
```

## Building the Windows installer

First build the FFmpeg that the installer ships. It has decoders but no encoders, muxers, filters or network, which makes it about a fifth as large as a full build. You need Git for Windows, GCC with `mingw32-make` and `pkgconf` (`winget install BrechtSanders.WinLibs.POSIX.UCRT`), nasm, and vcpkg with `VCPKG_ROOT` set:

```powershell
vcpkg install dav1d:x64-mingw-static-release zlib:x64-mingw-static-release bzip2:x64-mingw-static-release mp3lame:x64-mingw-static-release opus:x64-mingw-static-release aom:x64-mingw-static-release --host-triplet=x64-windows
```

```powershell
./packaging/windows/build-ffmpeg.ps1
```

It downloads FFmpeg's source, checks that it is the pinned file, and leaves the libraries in `target\ffmpeg`. Then, besides what running the app needs, you need Inno Setup 6.3 or later (`winget install JRSoftware.InnoSetup`):

```powershell
./packaging/windows/build.ps1
```

It takes the FFmpeg of `target\ffmpeg` if there is one, and `FFMPEG_DIR` otherwise.

On GitHub, publishing a release does this and adds the installer and the zip to the release (`.github/workflows/release.yml`). The tag is the version in `Cargo.toml` with a `v` in front, such as `v1.0.0`.

It leaves the installer, a portable zip and the collected program in `target\package`. The zip holds the program with `portable.txt`, without what the installer registers with Explorer. The installer is for the current user and offers Medium for the core extensions of the format registry. Files that Windows opens with Medium get the logo without its tile, and SVG files get thumbnails in Explorer from a small DLL (`crates/thumbnails`), because Windows has none for them. Videos, music and pictures also get "Quick preview" in their menu (on Windows 11 under "Show more options"): a small window that Escape closes, which keeps nothing in the history. Windows lets only the user choose the default app, under Settings, Default apps. Setup can also add the command-line tool: an option, unchecked at first, that installs `medium.com` and adds Medium to the `PATH` of the user, so that `medium` works in a terminal. The zip holds `medium.com` in any case. A shortcut on the desktop is another option, and removing Medium asks whether to delete the settings, history and bookmarks too; keeping them is the default. `assets/build-icons.ps1` makes the images of the setup.

The installer is not signed yet, so Windows warns before running it. The legal questions of the [plan](docs/PLAN.md#9-legal-and-naming) are still open.

## Building the previews for Linux and macOS

A release also carries an AppImage and a tar.gz for Linux, and a disk image for Macs with Apple silicon and with Intel processors. They are previews: nobody has tried them on a real desktop. Video is decoded by the processor, there are no media keys, macOS does not open files from Finder, and the app is not signed. The Release workflow builds them with the scripts of `packaging/unix`, which first build the same FFmpeg as for Windows:

```sh
bash packaging/unix/build-ffmpeg.sh
bash packaging/unix/package-linux.sh    # or package-macos.sh
```

Both need vcpkg with `VCPKG_ROOT` set. What else they need is named at the top of each script, and the packages that Ubuntu needs are in `.github/workflows/release.yml`.

## Running the prototypes

You need Rust (stable, MSVC), Visual Studio Build Tools with the Windows SDK, and LLVM for libclang. Run these commands in `prototypes/`.

Interface drawn over an HDR surface, with pixel checks:

```powershell
cargo run --release -p hdr-overlay -- --test
```

Hardware decoding also needs an FFmpeg LGPL shared build. Set `FFMPEG_DIR` to its folder and add its `bin` folder to `PATH`, then replace `FILE` with a video file:

```powershell
cargo run --release -p hw-decode -- verify FILE
```

## Website

The website in `web/` is at [joshiminh.github.io/Medium](https://joshiminh.github.io/Medium/): the landing page with the downloads at `/`, and the documentation at `/docs/`. Its screenshots go in `web/src/assets/screenshots`. It uses Astro with Starlight and needs Node.js 22.23.4 or later and pnpm. It reads the format and shortcut lists from `crates/core`, so they never need copying. The name and address are in `web/src/site.mjs`.

```powershell
pnpm install
pnpm dev
```

Before each commit that changes it:

```powershell
pnpm check
pnpm build
```

A push to `main` that changes the site publishes it to GitHub Pages (`.github/workflows/web.yml`).

## Icons

`assets/logo.svg` is the source for all icons. After changing it, rebuild them (needs ImageMagick and PowerShell 7):

```powershell
./assets/build-icons.ps1
```

| File | Use |
|---|---|
| `assets/medium.ico` | Windows |
| `assets/medium.icns` | macOS |
| `assets/medium.png`, `assets/logo.svg` | Linux |

## Documentation

- [Plan](docs/PLAN.md): what is built, measurements, and the work left, in tracks

## Licence

Not yet decided. The plan proposes proprietary freeware.
