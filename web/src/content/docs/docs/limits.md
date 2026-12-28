---
title: Known limits
description: What the app can't do yet.
---

This page says what to expect today.

## Systems

- **Windows** is the only system on which the app has been run.
- **macOS and Linux** are planned, but nothing has been tested there.
- **The app isn't signed yet,** so Windows may warn you when you [install it](../install/).

## Pictures

- **Camera RAW and HEIC** are recognised but can't be shown yet. In a folder with a RAW file beside each JPEG, every second step shows a message.
- **OpenEXR and Radiance HDR pictures lose their highlights.** Whatever is brighter than white shows as white.
- **Of a DDS texture only the first picture shows,** and a few old kinds are not supported.
- **Turning a picture while viewing it is not saved.** To keep it, use [Edit](../pictures/#edit-and-convert).
- **Colour profiles are ignored** when viewing.

## Subtitles

- **Very elaborate ASS subtitles can lag behind the picture** in large windows. The video does not wait for them.
- **Closed captions** inside the picture of a broadcast are shown only in their older kind (CEA-608), in its main language. They can be shifted later, not earlier.
- **A `sub` file needs its `idx` file** beside it.

## Video

- **There is no HDR output.** HDR10 and HLG videos are converted for an ordinary display.
- **Dragging the seek bar is slow** in long 4K videos.

## Playlists

- **A list whose songs are parts of one file,** such as a cue sheet, can't be saved.
- **Internet addresses are left out.** A note says how many.
- **Playlists inside playlists are left out,** and automatic playlists of Windows Media Player can't be used.
- **There is a short pause between separate files.** Songs of a cue sheet that follow each other in one file have none.

## The app itself

- **Screen readers can't read the interface.** Every button can be reached with the keyboard.
- **It uses more memory on Intel graphics:** 178 MB when idle, against 103 MB on an NVIDIA card in the same laptop.
