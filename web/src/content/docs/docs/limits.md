---
title: Known limits
description: What the app can't do yet.
---

The app is in development. This page says what to expect today.

## Systems

- **Windows** is the only system on which the app has been run.
- **macOS and Linux** are planned, but nothing has been tested there.
- **There is nothing to download yet,** so you have to [build the app](../build/). A Windows installer can be built from the source code, but it is not signed and not ready to give to others.

## Pictures

- **Camera RAW and HEIC** are recognised but can't be shown yet. In a folder with a RAW file beside each JPEG, every second step shows a message.
- **OpenEXR and Radiance HDR pictures lose their highlights.** Whatever is brighter than white shows as white.
- **Of a DDS texture only the first picture shows,** and a few old kinds are not supported.
- **Turning a picture is not saved.**
- **Colour profiles are ignored.**

## Subtitles

- **ASS subtitles need libass** for their fonts, positions, movement and karaoke. Without it they appear as simple text. [How to add it](../build/#styled-subtitles-optional)
- **Very elaborate ASS subtitles can lag behind the picture** in large windows. The video does not wait for them.
- **Closed captions** inside the picture of a broadcast are shown only in their older kind (CEA-608), in its main language. They can be shifted later, not earlier.
- **A `sub` file needs its `idx` file** beside it.

## Video

- **HDR is not supported.** There is no HDR output, and HDR videos are not adapted to ordinary displays.
- **Videos can't be zoomed or turned by hand.** Those that a phone filmed upright are shown upright.
- **Dragging the seek bar is slow** in long 4K videos.

## Playlists

- **You can't open several files at once.** A list whose songs are parts of one file, such as a cue sheet, can't be saved.
- **Internet addresses are left out.** A note says how many.
- **Playlists inside playlists are left out,** and automatic playlists of Windows Media Player can't be used.
- **There is a short pause between separate files.** Songs of a cue sheet that follow each other in one file have none.
- **Cover art is missing.** For a folder, the list shows file names instead of song titles.

## The app itself

- **Keyboard shortcuts can't be changed.**
- **The size of the window is not remembered.**
- **The start page shows no thumbnails** of what you opened last.
- **Screen readers can't read the interface.** Every button can be reached with the keyboard.
- **It uses more memory on Intel graphics:** 178 MB when idle, against 103 MB on an NVIDIA card in the same laptop.
