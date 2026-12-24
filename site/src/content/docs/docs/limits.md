---
title: Known limits
description: What the app can't do yet.
---

The app is in development. This page says what to expect today.

## Systems

- **Windows** is the only system on which the app has been run.
- **macOS and Linux** are planned, but nothing has been tested there.
- **There is no installer,** so you have to [build it](../build/).

## Pictures

- **Camera RAW, HEIC and other less common formats** are recognised but can't be shown yet. In a folder with a RAW file beside each JPEG, every second step shows a message.
- **Turning a picture is not saved.**
- **Colour profiles are ignored.**

## Subtitles

- **ASS subtitles need libass** for their fonts, positions, movement and karaoke. Without it they appear as simple text. [How to add it](../build/#styled-subtitles-optional)
- **Very elaborate ASS subtitles can lag behind the picture** in large windows. The video does not wait for them.
- **Closed captions** inside the picture of a broadcast are not shown.
- **A `sub` file needs its `idx` file** beside it.

## Video

- **HDR output is not there yet.**
- **Videos can't be zoomed or turned by hand.** Those that a phone filmed upright are shown upright.
- **Playing speed can't be changed.**

## The app itself

- **No playlists and no settings.**
- **The volume is not remembered** between starts.
- **Screen readers can't read the interface.** Every button can be reached with the keyboard.
- **It uses more memory on Intel graphics:** 178 MB when idle, against 103 MB on an NVIDIA card in the same laptop.
