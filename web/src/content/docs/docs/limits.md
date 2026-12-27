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

- **Camera RAW and HEIC** are recognised but can't be shown yet. In a folder with a RAW file beside each JPEG, every second step shows a message.
- **OpenEXR and Radiance HDR pictures lose their highlights.** Whatever is brighter than white shows as white.
- **Of a DDS texture only the first picture shows,** and a few old kinds are not supported.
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

## Playlists

- **You can't make, change or save a playlist,** or open several files at once.
- **Internet addresses are left out.** A note says how many.
- **Playlists inside playlists are left out,** and automatic playlists of Windows Media Player can't be used.
- **There is a short pause between separate files.** Songs of a cue sheet that follow each other in one file have none.
- **Cover art is missing.** For a folder, the list shows file names instead of song titles.

## The app itself

- **There are no settings.**
- **The volume, shuffle and repeat are not remembered** between starts.
- **Screen readers can't read the interface.** Every button can be reached with the keyboard.
- **It uses more memory on Intel graphics:** 178 MB when idle, against 103 MB on an NVIDIA card in the same laptop.
