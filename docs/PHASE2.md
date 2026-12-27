# Phase 2 findings

Status: the basic controls, our own title bar on Windows, folder browsing, all core picture formats, subtitles, sound tracks, zoom for pictures, the filmstrip below them, playlists, settings, history and resume work.

## Basic controls

The design follows the approved mock-ups. Three things differ for now:

- **An "Open file" button is among the controls,** because the command palette does not exist yet.
- **Buttons for missing functions are left out:** speed, night mode, picture details and more.
- **Dragging the seek bar shows exact pictures,** one after the other as fast as they can be decoded. In long 4K videos that is slow; keyframes first would be faster.

### How it works

- `crates/ui` is the only crate that uses Slint. The app gives it a `View` and gets back commands of the registry.
- The interface has its own thread (`app/src/controls.rs`). It draws into a texture, and the render thread lays that over the picture. A video never waits for the interface.
- A new interface layer waits for the next picture if that comes within 20 ms. Otherwise a 60 Hz display would have to show both, and the picture would be late.
- When the controls have faded out, there is no layer at all.
- The window appears only when the interface is drawn, so the start screen never flashes black. With a file, the window does not wait.
- Volume follows a cubic curve and changes over at most 20 ms, so it does not click.
- **The pointer shows what it can do:** a hand over what can be clicked, a text cursor in the search, and over an enlarged picture an open hand that closes while dragging. The buttons of the title bar keep the arrow, as in Windows. Slint tells the shape only through an internal interface, so `i-slint-core` is fixed to the version of Slint in use. `crates/ui/tests/pages.rs` checks the shapes; how they look in a visible window has not been tried.

## Title bar

On Windows the interface draws the title bar, as in the mock-ups. The content fills the whole window, and over videos and pictures the bar fades out with the controls. In full screen only the file name is left.

- **Windows still does the work.** Medium tells it which part of the window is the bar, a button or an edge (`crates/platform/src/windows/title_bar.rs`). Moving, snapping, the double click, the window menu and the layouts at the maximise button then come from Windows itself.
- **The interface and Windows use the same measures,** so what one sees is what one hits.
- **Windows rounds the corners and draws the shadow.** Content reaches the top edge without the dark line that winit's own way leaves there.
- **The edges lie inside the window:** 6 units wide, and 2 over the buttons. A maximised window has none, so the corner of the display closes it.

Limits:

- **macOS and Linux keep the title bar of the system.** The interface can already leave out its own.
- **ASS subtitles at the top can lie under the bar** while it is visible. Simple subtitles move below it.
- **A taskbar that hides itself may not come up** while the window is maximised, because the content covers the whole display. That was not tried.

## Folder browsing

Opening one file makes the rest of its folder reachable, with buttons, the left and right arrow keys or Page Up and Page Down. A and D jump within a video or song.

- **Order:** by name, as a person would sort: capitals don't matter and 2 comes before 10. It does not follow how a File Explorer window is sorted.
- **What belongs together:** pictures and videos, as cameras store them. Music stays apart, because albums often come with a cover. Hidden files that start with a dot are left out.
- **Both ends stop.** Only music can start again from the other side, if one asks for that. See [Playlists](#playlists).
- **Music goes on with the next song by itself.** Pictures don't, and videos only if a setting says so.
- **The next and previous pictures are decoded in advance,** first the one in the direction of travel, one at a time (`app/src/preloads.rs`). Together they may take 200 MB. Videos are not prepared.
- **The folder is read again with every file,** in the background, so new and deleted files are noticed.
- **A file that can't be opened shows a message,** and one can go on from there.

Limits:

- **Pictures of more than about 50 megapixels are not prepared,** because one alone would take more than the 200 MB.
- **Camera RAW, HEIC and the other extended formats are in the list but can't be shown yet.** A folder with a RAW file beside each JPEG shows a message at every second step.

## Filmstrip

Below a picture, a row of thumbnails shows the files beside it, as in the mock-ups. The open one is larger, outlined and in the middle, and the others are dimmed. A window 1280 wide shows 11.

- **When it shows:** with a picture among two or more files, in a window at least 480 high. It fades with the controls, and they stay while the pointer is on it.
- **Mouse:** a click opens a file. The wheel over the strip moves along the folder without opening anything, until another file is open. Elsewhere the wheel still enlarges the picture.
- **Keyboard:** the arrow keys, Page Up and Page Down work as before, and the strip follows. Tab reaches the thumbnails after the buttons, Enter opens one, and the keyboard stays on that file.
- **Videos get a play symbol** instead of a frame of theirs.
- **Off:** the key T, or the setting "Thumbnails under pictures".
- **Camera pictures show the small preview stored in them** (Exif), so nothing large is decoded. It is not used if it stands upright where the picture lies flat, or if it is shorter than 120 pixels on its longer side. Pictures of up to 4 megapixels are always decoded as a whole.
- **Other pictures are decoded and shrunk** by one thread, only those that the strip shows, the nearest first (`app/src/filmstrip.rs`). It waits for the open picture and the ones decoded in advance, so only one picture at a time is decoded in the background.
- **Thumbnails are kept in memory only,** at most 16 MB. Nothing is written to disk. A changed file gets a new one.

Limits:

- **Stored previews can be soft or old:** soft on displays with a high scale, and old if an editor changed the picture and left the preview.
- **Some files have a plain place:** pictures that would take more than 200 MB decoded, and files that can't be shown.
- **A thumbnail that has been started is finished,** also if the strip has moved on or another file is being opened.
- **The row lies 12 pixels higher than in the mock-up,** so that the names of the buttons fit below it.

## Picture formats

Every format that the plan calls core now opens, whatever the file is called.

| Format | Decoded by |
|---|---|
| JPEG, PNG, WebP, GIF, BMP, TIFF, icons | `image` |
| JPEG XL | `jxl`, which Chrome and Firefox use too |
| SVG, also compressed | `resvg`, which Slint uses too |
| AVIF | FFmpeg, with dav1d. The app joins the two, so `crates/images` stays free of FFmpeg |

- **SVG files are drawn on white,** like in a browser, 2,560 pixels on the longer side. Most are black drawings on nothing and would be invisible on black.
- **SVG files never open other files.** A path to a server would tell it who looks at the picture, and Windows would try to sign in there. Compressed ones may not grow beyond 64 MB.
- **AVIF can be see-through, turned and moving.** Only AVIF needs the FFmpeg files. Every other picture opens without them.

Limits:

- **AVIF files made of tiles show a message.** This has no test, because none of our programs can make such a file.
- **Moving JPEG XL shows its first image, and a TIFF with several pages its first page.** Icons show one of their sizes.
- **Colour profiles and HDR are ignored,** as for all pictures so far. That is Phase 4.

Time to open the same noisy photo of 24 megapixels while the window is open, 3 runs on NVIDIA. The plan has no target for these:

| Format | Time |
|---|---|
| BMP | 166 to 283 ms |
| AVIF | 203 to 240 ms |
| JPEG | 229 to 251 ms |
| PNG | 372 to 449 ms |
| TIFF, LZW | 640 to 875 ms |
| JPEG XL | 761 to 1,447 ms |
| SVG, 2,000 circles | 264 to 305 ms |
| SVG with text | 204 to 248 ms |

- **AVIF took 877 to 960 ms at first,** because FFmpeg decoded every picture twice to find out more about it.
- **The program grew from 19.2 to 24.6 MB.** The code of JPEG XL for AVX-512 is left out, which saves 0.4 MB.
- **Memory did not change:** 104 MB idle in both versions.
- **Starting shows no consistent change, but the computer was too busy to be sure.** Middle times of the start screen before and after, in turns: 312 and 346 ms, 594 and 569 ms, 657 and 602 ms. The last comparison also counted processor time: 648 and 609 ms.

## Subtitles

Videos show subtitles from inside the file, from files beside it, and from files that the user opens or drops on the video.

| Source | Read by |
|---|---|
| `srt`, `vtt`, `sbv`, `ass`, `ssa`, `smi`, `ttml`, `dfxp` | `crates/subtitles`, by content and not by name |
| Text inside videos | FFmpeg, then the same styles |
| Drawings: Blu-ray, DVD and television, `sup`, `idx` with `sub` | FFmpeg |

- **What appears by itself:** a file with the name of the video, such as `film.srt` or `film.en.srt`. Otherwise what the video marks as default or forced. After that, the choice of the user counts for the next videos too, until the program closes.
- **The button and the S key** go to the next subtitles and end with none. A short note says which.
- **Delay and size** have keys. The delay starts again at zero with every file.
- **Bold, italic, underlined, struck out and coloured text** is shown, at the top, in the middle or at the bottom. Text moves up while the controls are visible.
- **Old files in other encodings** are recognised by guessing.
- **Subtitles inside a video are read apart from playback,** by a second reader that opens the file again (`app/src/subtitles.rs`). It stays 30 s ahead and keeps at most about 32 MB of drawings. Changing subtitles never disturbs the video.
- **Text is drawn with normal weight and an outline.** The mock-ups use semi-bold, which Slint can't set for text with styles.

Limits:

- **Closed captions inside the picture stream are not shown,** although the plan lists them.
- **A `sub` file without its `idx` can't be read.** That includes MicroDVD, a text format with the same ending.
- **After a jump, a text inside a video that began more than about 10 s earlier can be missing.**

### ASS subtitles

ASS files, and ASS subtitles inside MKV files, appear with their own fonts, places, movement, karaoke and drawings. `libass` draws them.

- **`crates/styled` is the only crate that uses libass.** It loads the library when the first such file opens. If it is missing or older than 0.17, these subtitles appear as simple text, as before.
- **Each picture gets its own drawing.** A thread draws for the pictures that wait for their time, up to three ahead (`app/src/overlays.rs`). If it is late, the picture comes without waiting, and the drawing follows.
- **Fonts inside the file are used,** both those attached to MKV files and those inside ASS files.
- **Delay, size and room for the controls work too.** Text with an exact place stays there.
- **Drawn for the size of the window,** so text stays sharp.
- **Windows no longer looks for libraries in the current folder.** That can be the folder of the video, so a file named like a missing library could have run as part of Medium. This covers FFmpeg as well.

Limits:

- **Colours can differ slightly** in files whose colours were chosen for another colour matrix (`YCbCr Matrix`).
- **Text jumps when the controls appear.** Simple text does the same.
- **Very elaborate files lag behind the picture** in large windows. See the measurements.
- **The libass files are not part of a package yet.** `ass-9.dll`, `harfbuzz.dll`, `freetype.dll`, `fribidi-0.dll` and what they need must ship with their licences. FriBidi is LGPL and stays a file of its own.

## Sound tracks

The B key and a button go to the next sound track of a file, and from the last one to the first. A short note names it. The button appears only if there is more than one.

- **The picture goes on.** The reader keeps the packets of all sound tracks around the current time (`crates/media/src/reader.rs`), so a change needs no jump in the file. The new decoder starts at the current time, and the usual clock counts until its sound is ready.
- **At first, the track that the file marks as default plays,** otherwise the first one. Until now it was the one with the most data, which could be another language.
- **The choice counts for the next files too,** by its name, until the program closes.
- **Memory stays bounded.** All tracks share the limit of 128 MB for packets, and those not in use keep about 3 s behind the current time.
- **Tracks that FFmpeg can't decode are left out.**

Limits:

- **There is a short silence at each change,** while the new track is prepared and the device takes its first samples.
- **In a file without video, a change to a track that is already over ends playback.**

## Playlists

Medium opens m3u, m3u8, pls, xspf, cue, wpl, asx and zpl files like any other file: with the button, by dropping, or from the command line. The player then goes through the list instead of the folder.

- **Music shows the list beside the title,** as in the mock-ups, for a folder with music too. A click plays a song, and the wheel moves the list. Beside the list, the wheel still changes the volume. Below 880 px of width there is no room for it.
- **What goes on by itself:** everything in a playlist, videos included, and folders with music. Videos and pictures in a folder still stop.
- **Shuffle and repeat** have buttons and the keys of Windows Media Player, Ctrl+H and Ctrl+T. Repeat goes from off to all, to only this one, and back. The next start remembers both. See [Settings](#settings). Shuffling plays everything once, and the previous button goes back the same way.
- **A cue sheet divides one file into songs.** Each has its own title, time and seek bar. Songs that follow each other in the file play on without a jump, so there is no gap. If the sheet names a `wav` file that is gone, a file with the same name and another music extension takes its place.
- **Missing or broken files are passed over** when they come next by themselves. Someone who asks for one sees what is wrong. If nothing opens, the last problem is shown, so a repeating list comes to an end.
- **The content decides the format,** except for cue sheets. The readers (`crates/core/src/playlist.rs`) accept what other programs write wrongly: tags in any case, a lone `&`, paths written like addresses, and old encodings.
- **One list for all.** `crates/core/src/queue.rs` holds the order for folders and playlists. The interface makes only the visible rows, so the length does not matter.

Limits:

- **Addresses on the internet are left out,** and a note says how many. Playing them belongs to the network part of the plan. An `m3u8` file that describes a video stream says so.
- **Automatic playlists of Windows Media Player** contain rules instead of files, and Medium says that it can't use them.
- **Playlists inside playlists are left out.** Otherwise a list that names itself would never end.
- **There is a short pause between separate files,** because the next one is opened only after the last one has ended.
- **A list can't be changed or saved.** Several files can't be opened at once either.
- **The list shows lengths only if the playlist gives them,** and file names for folders. Cover art, titles from the files themselves and the waveform of the mock-up are missing.
- **Videos and pictures don't show the list,** as in the mock-ups. The buttons and keys work.
- **A playlist can name a file on another computer.** Windows then contacts that computer, as it does for every other program. Be careful with playlists from strangers.

## Settings

A page opens with its button or Ctrl+comma, and closes with "Done", Escape or the same keys. The mock-ups have no such page, so its design is new and follows their style.

- **Two levels,** as planned: ten settings that many people need, and three more behind "Show all settings". The search looks through all of them, by title, description and section.
- **Everything counts at once.** There is no button for saving. What is not as usual has a button that sets it back.
- **A video pauses while the page is open,** because nobody sees it, and then goes on. Music plays on.
- **Volume, shuffle and repeat are remembered,** unless one turns that off. Muting and the repeating of one song are not, because both would surprise the next day.
- **The preferred languages** decide which sound track and which subtitles come first. A choice in the player still wins.
- **Everything works with the keyboard:** Tab, Enter, Space and the arrow keys. While the page is open, letters only write into the search and never control what plays behind it.

The file is `settings.toml` in `%APPDATA%\Medium` on Windows, `~/Library/Application Support/Medium` on macOS and `~/.config/medium` on Linux.

- **It may be edited by hand.** Only values that changed are written, one second after the last change and when closing. Comments and unknown names stay.
- **A file that can't be read is never overwritten.** Medium then says which line is wrong and uses the usual settings. One wrong value does not spoil the others.
- **Two windows don't undo each other's changes.** Each reads the file again before it writes. The new file is complete before it replaces the old one.
- **One list for all:** `crates/core/src/settings.rs` describes every setting once. The page, the file and `--set` follow from it.
- **`--set NAME=VALUE` counts for one run,** and `--settings FILE` uses another file. In the background Medium has no file unless one is named, so tests can't change what the user has set.

Limits:

- **Another open window notices changes only after a new start.**
- **Keyboard shortcuts can't be changed yet,** and the GPU can only be chosen with `--gpu`.
- **There is no portable version** that keeps its settings beside the program.
- **The size and place of the window are not remembered.**

## History and resume

Medium remembers what was opened. A long video goes on where one stopped, and the three panels of the start page show the last video, music and pictures. One click opens one again.

**Going on:**

| What | Goes on where one stopped |
|---|---|
| Video of 5 minutes or more | Yes. A note says so, and Home starts over |
| Shorter video | No |
| Stopped in the first 30 s, or in the last 5% (at least 30 s) | No |
| Song | No, a song is heard from its start |
| Sound of 20 minutes or more, such as a book or a mix | Yes, like a video |
| Playlist | From the top, unless one stopped inside a film or long recording of it |
| Folder of music or pictures | Its panel opens the song or picture shown last |
| File that starts by itself after another | No |

**Privacy.** Everything stays in one file on this computer.

- **Private mode** (Ctrl+P, a button on the start and settings pages, or `--private`) records nothing, hides the recent files and doesn't go on anywhere. It also leaves the remembered volume, shuffle and repeat as they were. It counts for one window until turned off or closed, and the title says so. A file opened in it stays unrecorded even after it ends.
- **"Clear history"** asks for a second click, and also removes the copies of damaged files.
- **"Remember what I opened"** turns the history off. What was kept stays in the file until cleared, but isn't shown or used.

The file is `history.txt` in `%LOCALAPPDATA%\Medium` on Windows, `~/Library/Application Support/Medium` on macOS and `~/.config/medium` on Linux. In the background Medium has none unless `--history FILE` names one.

- **It is a text file, not the SQLite database of the plan.** SQLite was tried: its licence is fine and `cargo deny` accepts it, but it added 1.75 MB to the program and read 600 entries in 0.83 ms against 0.12 ms. A list that is read whole and holds 200 entries of each kind needs no database. A media library may need one later.
- **Two windows don't undo each other's changes.** A window writes only what happened in it, to the file as it is then, while it holds a lock. The new file is complete before it replaces the old one.
- **A crash loses at most 10 s of the position.**
- **A damaged line loses only its own entry,** and a copy of the file is kept beside it (`history.damaged`). A file of a newer Medium is left alone.
- **The start waits for no file.** The panels are filled from the history alone, and whether the files are still there is checked after the window has appeared, each on its own thread. A missing one says "Not found". Opening it forgets it if its folder is still there, and keeps it if a drive or folder is missing.

Limits:

- **Windows keeps its own lists of recent files,** for example of what was opened from Explorer. Medium neither sees nor clears them.
- **The file is not encrypted,** and clearing it does not wipe the disk.
- **A file that was moved or renamed outside Medium is not found again.**
- **Only the newest of each kind is shown.** There is no list of everything, and single entries can't be removed.
- **The panels have no thumbnails or cover art.**
- **Windows narrower than 960 or lower than 480 units show no panels,** as before, and there is no way back to the start page after opening a file. Private mode and clearing are also on the settings page.

## Zoom, moving and turning

Pictures can be enlarged up to 32 times, moved and turned by quarters.

- **Ways to do it:** buttons, a slider, keys, dragging, and the mouse wheel, which keeps the point under the pointer in place. The arrow keys look around while a part of the picture is outside the window, and go through the folder otherwise.
- **100% is exact:** each pixel of the picture is one of the display, whatever the scale of Windows. Steps stop at 100% on the way.
- **Every file starts whole and unturned.** A picture can't be made smaller than that.
- **All geometry is in one place,** `crates/render/src/lens.rs`. The renderer and the interface both ask it. Zooming only changes which part of the texture is drawn, so nothing is decoded or copied again.
- **Videos that phones filmed upright now play upright.** The same code turns them while drawing.

Limits:

- **Turning is only a view.** It is not saved to the file.
- **Videos can't be zoomed or turned by hand.** The renderer could do it, but there are no commands for it.
- **There are no touch gestures.**

## Measurements

From `tools/bench` with `--minutes 1` on 2026-12-23, on the i7-11800H reference laptop (Intel UHD, RTX 3050 Ti). The window was 1280x720 and off-screen. The computer was 29% busy on average, with moments at 100%. Times are the fastest and slowest of 5 warm starts, and the slowest counts. "Before" is Phase 1, without an interface and under a similar load.

| | Target | NVIDIA | Before | Intel | Before |
|---|---|---|---|---|---|
| Window with the start screen | under 400 ms | **296 to 497 ms** | 376 to 1978 ms | 258 to 298 ms | 72 to 184 ms |
| 1080p video, app closed | under 600 ms | 310 to 388 ms | 404 to 610 ms | 300 to 336 ms | 101 to 107 ms |
| 1080p video, app already open | under 150 ms | 55 to 73 ms | 43 to 64 ms | 47 to 111 ms | 39 to 41 ms |
| 24-megapixel JPEG, app closed | under 500 ms | 309 to 409 ms | 420 to 604 ms | 308 to 333 ms | 199 to 220 ms |
| Seek to a keyframe, 1080p | under 50 ms | 5 to 10 ms | 4 to 9 ms | 3 to 10 ms | 4 to 6 ms |
| Memory, idle | under 100 MB | **103 MB** | 137 MB | **178 MB** | 114 MB |
| Memory, 1080p60 | under 200 MB | 166 MB | 192 MB | **265 MB** | 197 MB |
| Memory, 4K60 | not set | 287 MB | 317 MB | 604 MB | 543 MB |
| Dropped, 1 minute of 4K60 10-bit HEVC | 0 | 0 of 3,658 | | 0 of 3,658 | |
| Processor, 4K60 | under 5% | 0.5% | 0.6% | 0.6% | 0.5% |

### Folder browsing

Measured later the same day with three photos of 24 megapixels. Times run from the key press until the picture is drawn, and the picture was already decoded.

| | Target | NVIDIA | Intel |
|---|---|---|---|
| Next picture, benchmark (5 runs) | under 50 ms | 20 to 39 ms | **28 to 52 ms** |
| Next picture, final version, calm computer (3 and 6 runs) | under 50 ms | 19 to 21 ms | 24 to 44 ms |
| Next picture, final version, computer 77% busy (8 runs) | under 50 ms | | **25 to 63 ms** |
| Memory with both neighbours decoded | not set | 306 MB | 417 MB |

- **Intel misses the target when the computer is busy.** The 96 MB of pixels are copied to the GPU only after the key press. Copying them in advance would avoid that, but needs more GPU memory. That is not built.
- **Decoding in advance waits until the current picture is visible.** The benchmark and memory rows are from just before that change. It gained little: the middle of 6 runs on Intel went from 44 to 42 ms.
- **Opening files did not become slower.** The benchmark also showed 277 ms for a video in an open window and 1,003 ms for a JPEG on Intel, both over target. In turns with the version before, under the same load, the old one had outliers as large (537 and 1,207 ms). On a calm computer the new version took 54 to 122 ms and 304 to 383 ms.
- **Not measured:** folders with thousands of files, and slow or network drives.

### Subtitles

4K60 10-bit HEVC with sound, controls hidden after a moment, and two lines of text that come or go every 0.1 to 0.4 s. Release build on 2026-12-24, hidden window, computer mostly idle.

| | NVIDIA | Intel |
|---|---|---|
| Dropped with subtitles, 14 s | 0 of 815 | 0 of 836 |
| Dropped without, 14 s | 0 of 837 | 0 of 836 |
| Private memory with and without | 707 and 709 MB | 599 and 597 MB |
| Text ready after its time, at most | 31 ms | 23 ms |

- **One run on NVIDIA had a gap of 317 ms between two pictures.** It had subtitles. Five more runs of 7 s with subtitles had no gap above 21 ms, the same as without. The cause is not known.
- **The program has 24.7 MB,** 0.1 MB more than before.
- **Not measured:** drawn subtitles with 4K60, long films, and network drives, where reading the file twice could matter.

### ASS subtitles

4K60 10-bit HEVC with sound for 11 s, in a hidden window of 1600x900. "Ordinary" has two lines that fade and a turned sign, new every second. "Extreme" has 12 blurred signs that move and turn the whole time, and karaoke. Release build on 2026-12-24. **Another program kept the processor 26 to 100% busy.**

| | NVIDIA | Intel |
|---|---|---|
| Dropped: plain, ordinary, extreme | 0, **3**, 0 | 0, 0, **1** |
| Drawings that came late: ordinary, extreme | 1 of 196, 33 of 630 | 0 of 200, 89 of 632 |
| Slowest drawing: ordinary, extreme | 10 and 60 ms | 13 and 90 ms |
| Private memory: plain, ordinary, extreme | 567, 641 and 703 MB | 626, 678 and 749 MB |
| Processor time: plain, ordinary, extreme | 2.1, 2.2 and 8.2 s | 2.2, 2.8 and 10.4 s |

- **The dropped pictures don't seem to come from the subtitles.** With ordinary styling on NVIDIA, 2 of the first 4 runs had one gap of about 70 ms. In 5 more runs of 13 s in turns with the plain video, styling dropped nothing, and the plain video once dropped 4 pictures. There, the time was lost while drawing the video itself. The cause is not known, and a calm computer was not available.
- **Drawing alone,** without a video: the extreme file takes 12 ms in the middle and 60 ms at most for 1600x900, and 54 and 276 ms for 3840x2160. In a 4K window it can't keep up with 60 pictures a second. The video still does not wait for it.
- **One texture is kept for all drawings.** With a new one each time, pictures came up to 9 to 12 ms after their time instead of 6 ms (extreme file, NVIDIA, 3 runs each).
- **Starting shows no consistent change.** This version and the one before, in turns, middle of 6 runs on NVIDIA and Intel: start screen 516 and 719 ms against 792 and 579 ms, photo 499 and 668 ms against 414 and 990 ms, video 548 and 642 ms against 718 and 646 ms. The ranges overlap widely, and most of these starts are over target in both versions.
- **Memory without ASS subtitles did not change,** and the program grew by 0.07 MB to 26.30 MB. The library files are not counted: 2.8 MB with those they need.
- **Not measured:** a 4K window, and long films.

### Sound tracks

20 s of 4K60 10-bit HEVC with two AAC tracks. Seven changes in 9 s, against none, in turns, two runs each. Release build on 2026-12-24, hidden window, computer mostly idle.

| | NVIDIA | Intel |
|---|---|---|
| Dropped with changes | 0 of 535 and 0 of 537 | 0 of 535 and 0 of 536 |
| Longest time between two pictures, with changes | 25 and 31 ms | 19 ms |
| The same without changes | 19 and 20 ms | 18 and 20 ms |
| Slowest change, until the new sound is ready for the device | 19 and 22 ms | 8 and 14 ms |

- **At first, a change dropped up to 3 pictures.** The clock ran ahead by the delay of the sound device, 20 to 40 ms, until the device asked for the new sound. It now counts that delay from the start.
- **A second track costs little memory:** 699 and 727 MB of private memory, against 664 and 726 MB for a similar file with one track. The runs differ more among themselves.
- **On a busy computer it is slower.** While a release build ran, one change took 183 ms, with 208 ms between two pictures.
- **Not measured:** many tracks with high data rates, such as TrueHD, and when the sound really leaves the loudspeaker.

### Playlists

Release build on 2026-12-24, on the reference laptop, off-screen.

| Playlist, 3 runs on NVIDIA | 1 entry | 100 | 100,000 (8 MB) |
|---|---|---|---|
| Start until the window is visible | 373 to 717 ms | 310 to 574 ms | 320 to 519 ms |
| Private memory | 181 to 182 MB | 195 to 205 MB | 221 MB |

- **The length of a list makes no difference that these runs could show.** The computer was busy, so the times vary more than that.
- **There were no sound gaps** between the songs of a cue sheet, not even with 23 songs of 0.1 s in a row.
- **4K60 10-bit HEVC is as smooth as before:** 0 dropped in 4 runs of 7 s on each GPU, and also 0 with the version before.
- **On an overloaded computer, both versions drop pictures.** At 96 to 100% load on Intel, three runs of the version before dropped 2, 2 and 0, and three of this one 2, 0 and 12. One more run of this one dropped 4. These are too few runs to tell whether the two differ under such a load.
- **Starting and memory did not get worse.** In turns with the version before, 3 runs each at about 92% load, the middle times were lower in all six cases, which must be chance. Private memory differs by at most 2 MB.
- **The program grew by 0.38 MB,** from 26.30 to 26.68 MB.
- **Not measured:** the pause between two separate files. The next file is opened only when the last one has ended, so albums without pauses have one.

### Settings

Release build on 2026-12-24, off-screen and on a calm computer, in turns with the version before. Middle of 7 starts, with the fastest and slowest.

| | NVIDIA | Before | Intel | Before |
|---|---|---|---|---|
| Window with the start screen | 304 ms (290 to 319) | 320 ms (292 to 422) | 272 ms (268 to 359) | 277 ms (272 to 320) |
| 1080p video, app closed | 331 ms (315 to 381) | 327 ms (311 to 362) | 299 ms (290 to 317) | 328 ms (293 to 365) |
| Private memory, start screen | 157 MB | 157 MB | 205 MB | 206 MB |

- **Reading the file costs no time that these runs could show.** With and without a file, 6 starts each took 286 to 328 ms and 293 to 316 ms. One earlier start with a file took 990 ms, and none of these 24 starts did. The cause is not known.
- **4K60 10-bit HEVC on NVIDIA:** 0 dropped in 2 runs of 6 s, as before.
- **On Intel, both versions drop a few pictures now and then.** In 6 runs each, this version dropped 3 pictures in one run, and the version before 1 and 4 in two runs. All the others dropped nothing.
- **The open page takes 6 MB** and about 1% of one processor core, because the text cursor blinks. The start screen takes 0.3%.
- **The program grew by 1.41 MB,** from 26.68 to 28.09 MB. That includes the library that reads and writes TOML files, and the parts of Slint for writing text.

### Title bar

Release build on 2026-12-24, off-screen and on a calm computer, in turns with the version before. Middle of 7 starts, with the fastest and slowest.

| | NVIDIA | Before | Intel | Before |
|---|---|---|---|---|
| Window with the start screen | 304 ms (294 to **472**) | 325 ms (292 to 354) | 269 ms (255 to **900**) | 274 ms (266 to 340) |
| 1080p video, app closed | 325 ms (305 to 363) | 336 ms (328 to 345) | 289 ms (282 to 339) | 298 ms (290 to 332) |
| Private memory, start screen | 158 MB | 157 MB | 206 MB | 204 MB |

- **One start took 900 ms and one 472 ms,** both with the start screen. The settings step also had a single start of 990 ms, before the title bar existed. The cause is not known.
- **4K60 10-bit HEVC:** 0 dropped in 3 runs of 6 s on each GPU, in both versions.
- **The program grew by 0.19 MB,** from 28.09 to 28.28 MB.

### History and resume

Release build on 2026-12-25, off-screen, in turns with the version before. The computer was between 9 and 66% busy. Middle of 10 starts, with the fastest and slowest.

| Start screen, NVIDIA | Before | Now, empty history | Now, 600 entries |
|---|---|---|---|
| Window | 581 ms (347 to **1,287**) | 522 ms (355 to **1,434**) | 529 ms (347 to **1,366**) |
| Private memory | 243 MB | 245 MB | 249 MB |

| 4K60 10-bit HEVC with sound, 25 s | NVIDIA | Before | Intel | Before |
|---|---|---|---|---|
| Runs with dropped pictures | 1 of 10 (4 pictures) | 0 of 10 | 0 of 3 | 0 of 3 |
| Private memory | 715 MB | 716 MB | 575 MB | 596 MB |

| 4K60, 4 runs of 8 s | NVIDIA, from the start | Going on at 5:00 | Intel, from the start | Going on at 5:00 |
|---|---|---|---|---|
| First picture | 558 ms | 526 ms | 154 ms | 176 ms |
| Private memory | 684 MB | 715 MB | 560 MB | 604 MB |

- **Starting took as long as before.** Slow starts of more than a second happened in both versions. Their cause was found later, see "Slow starts".
- **The 4 MB for a full history are the filled panels,** not the entries: with 3 entries it was 249 MB too.
- **The extra memory after going on comes from the jump.** The version before used 772 MB on NVIDIA and 653 MB on Intel after a jump to the same place by hand.
- **The one run with 4 dropped pictures** is no more than the version before lost now and then on other days, but these runs can't rule out a difference.
- **The program grew by 0.54 MB,** from 28.28 to 28.83 MB.

### Slow starts

Single starts of 1 s or more turned up in many of the measurements here. Release builds on 2026-12-26.

**Cause on a busy computer.** Opening the NVIDIA GPU takes about 0.35 s of processor time on one thread, mostly in the driver. While other programs keep the processors busy, that thread waits for its turn.

**Change.** Medium asks Windows for the priority "above normal" while it starts. It gives it up once the window shows what was asked for, after 10 s at the latest. A program that was started with another priority keeps it.

Start screen on NVIDIA, the versions without and with the change in turns. Middle start, with the fastest and slowest.

| Computer | Starts of each | Before | Now |
|---|---|---|---|
| Calm | 40 | 317 ms (295 to 400) | 308 ms (286 to 356) |
| Medium kept to 4 of 16 processors, otherwise calm | 30 | 344 ms (315 to 434) | 338 ms (313 to 410) |
| The same, with 6 other programs busy on those 4 | 14 | **2,685 ms** (1,823 to 10,825) | **588 ms** (557 to 949) |

- **While Medium starts, other programs get less of the processors.**
- **Not helped:** programs of a higher priority, and the time Windows needs to load Medium before it runs. That is about 30 ms, but was up to 1.4 s on a busy computer, and no time here contains it.
- **Not explained:** single starts of about 1 s on a calm computer, as under "Settings" and "Title bar". None of 70 calm starts was that slow.
- **Not measured:** Intel under load. macOS and Linux keep their usual priority.

### Zoom

A photo of 24 megapixels, with mouse messages to a hidden window. Release build on 2026-12-24.

| | NVIDIA | Intel |
|---|---|---|
| Slowest step of zooming or dragging, until it is drawn | 8.0 ms | 6.0 ms |
| Dropped, 9 s of 4K60 10-bit HEVC | 0 of 537 | 0 of 536 |

- **Starting and memory did not change.** This version and the one before, in turns, middle of 6 runs on NVIDIA and Intel: start screen 616 and 584 ms against 639 and 634 ms, photo 620 and 894 ms against 661 and 1,204 ms, video 648 and 703 ms against 675 and 658 ms. Private memory differs by at most 7 MB. The ranges overlap widely.
- **All these starts are over target, in both versions.** The computer was slower than on the day of the benchmark. The benchmark was not repeated.
- **The program grew by 0.26 MB,** from 25.98 to 26.24 MB.
- **Not measured:** how smooth zooming looks on a real display.

### Controls and Intel

With the controls visible for 40 s of 4K60 with sound, nothing was dropped either (0 of 2,398 on each GPU), and no picture came more than 4.1 ms late.

- **The two "Before" columns can't be compared with these runs.** Today the main display is on NVIDIA. To show a window of the Intel GPU there, Windows also loads the NVIDIA driver, as the list of loaded libraries shows, and creating the swap chain takes about 195 ms instead of 4 ms. Phase 1 started slowly on NVIDIA and fast on Intel, so its display was probably on Intel. The benchmark now prints which GPU has the main display.
- **The interface did not make starting slower.** Phase 1 and this version in turns on Intel, middle of 6 runs: start screen 270 and 263 ms, video 298 and 312 ms, 24-megapixel JPEG 383 and 420 ms. The ranges overlap.
- **The interface costs 25 to 28 MB on Intel:** 150 and 178 MB idle, 236 and 263 MB with 1080p video. About 17 MB are textures and buffers for a 1280x720 window, and they grow with the window.
- **Intel can't reach 100 MB when idle.** A program that only opens the Intel GPU through DX12 already uses 104 MB.
- **Medium chooses the GPU that has the main display,** so this extra cost appears only with `--gpu`, or probably when the window is on a display of the other GPU.
- **Not measured:** 10 minutes of 4K60 with the interface, the first start after booting, and Intel with the main display on Intel.

### Filmstrip

Release build on 2026-12-27 on NVIDIA, a 1280x720 window off the desktop, in turns with the same source without the filmstrip. Times are the middle and the range of 7 runs, with other programs taking 11 to 27% of the processors. The folders hold 12 photos of 24 megapixels.

| | Before | With the strip |
|---|---|---|
| Start screen visible | 311 ms (298 to 517) | 305 ms (291 to 345) |
| First picture, one photo in its folder | 322 ms (315 to 487) | 361 ms (324 to 439) |
| First picture, one of 12 photos | 380 ms (317 to 453) | 324 ms (312 to 374) |
| Next picture, while thumbnails are made | 23 ms (22 to 26) | 32 ms (26 to 35) |
| Next picture, afterwards (5 runs) | 28 ms (23 to 32) | 30 ms (23 to 32) |
| A picture not decoded in advance, while thumbnails are made | 181 ms (175 to 198) | 188 ms (180 to 228) |
| The same, afterwards (5 runs) | 186 ms (184 to 190) | 199 ms (184 to 235) |

Until all 11 thumbnails are there, from the request to open the file, 5 runs:

| Folder | Time |
|---|---|
| 24 megapixels without a stored preview | 2.97 s (2.92 to 3.61) |
| 24 megapixels with a stored preview | 0.65 s (0.64 to 0.74), mostly spent on the open photo and the two decoded in advance |
| Small pictures | 0.31 s (0.30 to 0.32) |

Memory, private and total, the middle of 3 runs:

| | Before | With the strip | Strip switched off |
|---|---|---|---|
| Idle | 63 and 109 MB | 63 and 109 MB | |
| A photo among 12, without previews | 360 and 407 MB | 363 and 410 MB | 360 and 407 MB |
| A photo among 12, with previews | 360 and 407 MB | 361 and 409 MB | 360 and 407 MB |

- **Start times show no consistent change.** The ranges overlap, and another round of runs had the differences the other way round.
- **The next picture takes 5 to 9 ms longer while thumbnails are made,** because decoding them takes processor time. Two rounds showed it. It stays under the 50 ms target.
- **The thumbnails take little:** 1.3 MB for 11, or 0.7 MB from previews. At rest the processor is not used, as before.
- **Clipping the corners in Slint cost about 2 MB for every thumbnail,** more than 20 MB for 11. They are now rounded in the pixels.
- **The program grew by 0.29 MB,** from 28.85 to 29.13 MB.
- **Not measured:** Intel, a 4K window, folders with thousands of files, photos from real cameras, and the first start after booting.

## Tests

- `crates/ui/tests/pages.rs` uses the interface without a window: clicks, a double click, dragging, the keyboard, and every page in dark and light at three sizes.
- `crates/render/tests/decoding.rs` checks that the layer blends correctly over a picture on both GPUs.
- `app/tests/window.rs` runs the real program in the background. Volume, full screen, all pages, a start without FFmpeg, going through folders, subtitles and sound tracks are covered.
- `crates/subtitles` reads 36,000 randomly damaged files in its tests without a crash. `crates/media/tests/subtitles.rs` reads text and drawings from MKV, MP4 and TS files, `sup` and `idx`.
- Mouse messages sent to the hidden window on 2026-12-23 worked for mute, volume, pause, a double click, the wheel and dragging the seek bar. That was a trial by hand, not an automatic test.
- **Not tested:** the real full screen, the file dialog, dropping a file, and how the volume sounds. They need a visible window or sound. On macOS and Linux nothing was run.
- `crates/render/src/lens.rs` tests the geometry alone, and all 8 orientations of the Exif standard against the image library. `crates/render/tests/decoding.rs` compares enlarged and turned pictures pixel by pixel on both GPUs, and plays a video that was filmed upright.
- The wheel and dragging were tried on 2026-12-24 with mouse messages to the hidden window, on both GPUs. The picture ended where the calculation puts it, within 0.001 of its size. That was a trial by hand too.
- `crates/styled/tests/drawing.rs` checks places, colours, movement, size and embedded fonts of ASS subtitles, and draws 300 damaged files. `crates/render/tests/decoding.rs` compares the result over a picture pixel by pixel on both GPUs. `app/tests/window.rs` counts the drawings while the real program plays, and runs it without libass. The tests that need libass skip themselves if it is missing.
- `crates/core/src/playlist.rs` reads every playlist format in its tests, and 12,000 randomly damaged ones, each as a cue sheet and as any other format. `app/tests/window.rs` plays lists with missing and broken files, cue sheets, shuffled and repeated songs, and videos in a list.
- The wheel and a click in the list were tried with mouse messages to the hidden window, on both GPUs. The right song played. That was a trial by hand.
- **Tests that depend on time can fail on an overloaded computer.** With the tests of the renderer running beside them, 2 of the 48 window tests failed on 2026-12-24. Alone, all 48 passed. The version before starts the next song just as late.
- **No playlists of real programs were tested.** The test files follow the descriptions of the formats and known habits of Windows Media Player, Winamp and VLC.
- `crates/ui/tests/pages.rs` changes settings with the pointer and the keyboard, and `app/tests/window.rs` with real files: broken ones, what is remembered, and what most settings do. `crates/core/src/settings.rs` checks that comments and unknown names stay.
- **The settings page was tried with key and mouse messages to the hidden window,** on both GPUs. That was a trial by hand. It found that the space bar could start the paused video behind the page, and that keys pressed quickly after a search could get lost. Both are fixed.
- `crates/platform/src/windows/title_bar.rs` tests every part of the window alone, and `crates/ui/tests/pages.rs` the bar on five pages, also that nothing below it can be clicked.
- **The buttons of the title bar were tried with mouse messages to the hidden window,** on both GPUs. Close ended the program, maximise switched, and letting go beside a button did nothing. That was a trial by hand.
- **Not tested for the title bar:** really maximising and minimising, moving, snapping, the layouts at the maximise button, the double click, the shadow, hovering, and displays with different scales. All of them would appear on the screen.
- **The usual place of the settings file was not used in any run,** because background windows have no file of their own. A test only checks that the folder is a sensible one.
- `crates/media/tests/tracks.rs` tells sound tracks apart by their tones, also when changes and jumps come at the same moment.
- `crates/core/src/history.rs` tests the rules for going on and reads 20,000 randomly damaged histories. `app/src/history.rs` writes from 8 threads at once and meets a held lock, damaged files and a newer one.
- `crates/ui/tests/pages.rs` opens the panels of the start page and the buttons below them by click and by keyboard. `app/tests/window.rs` runs the real program with history files of its own: going on, private mode, clearing, a missing file, a playlist, two windows at once, and a program that is killed.
- **Not tested for the history:** a removed or network drive, a crash or power cut in the middle of writing, the usual place of the file, and the new pages in a visible window.
- `crates/platform` checks that only a start at the usual priority gets a higher one, and gives it back. That the running program does so was watched by hand, for the start screen, a video, a song, a picture and a missing file.
- **The filmstrip:** `crates/images/src/thumbnail.rs` tests cropping and stored previews, also damaged ones. `app/src/filmstrip.rs` tests which files are shown, scrolling, the order in which thumbnails are made and the memory limit. `crates/ui/tests/pages.rs` clicks the strip, turns the wheel over it and uses the keyboard, and `app/tests/window.rs` opens folders with the real program.
- **The mouse on the strip was tried with messages to the hidden window,** on NVIDIA. A click on either side opened that file, the wheel over the strip moved it both ways, and over the picture it still enlarged. That was a trial by hand.
- **Not tested for the filmstrip:** a visible window, so hovering and how it moves; that the controls stay while the pointer rests on it; display scales other than 100%; macOS and Linux.

## Lessons

1. **Slint can't be used again on a thread where it panicked.** If the GPU is lost while Slint draws, it panics and leaves a pointer to freed memory behind. Catching the panic is not enough: the next use crashed in 7 of 8 runs. The interface now has a thread that ends with the lost GPU, and 8 of 8 runs recovered. `plays_a_file_that_breaks_the_decoder` covers it.
2. **A missing FFmpeg file no longer ends the program.** `medium_media::check_libraries` loads each file before the first use and names the one that fails. Pictures open without FFmpeg.

3. **Ready-made shaders must fit the build that ships.** Development builds of wgpu add debug information to shaders, so shaders recorded by one did not fit a release build. Every release start compiled all of them, and the start screen took 1.0 to 1.4 s. Phase 1 had the same fault without anyone noticing, because the test runs in a development build. Debug information is now off everywhere, the shaders shrank from 510 to 88 KB, and the benchmark checks the release build.

## Not done yet

- Camera RAW and the extended picture formats.
- Closed captions.
- Screen readers can't read the interface. Slint supports them only through its own window code, which we do not use.
- Playlists can't be made or changed.
- The notice that Slint's licence asks for must be in the app or on the download page before a release.
