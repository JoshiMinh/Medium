---
title: Play video and music
description: 'Play MKV, MP4, WebM and music on Windows: subtitles, sound tracks, speed, frame by frame, trim and convert.'
---

Press <kbd>Space</kbd> to play or pause, and drag the bar to go to another moment. <kbd>A</kbd> and <kbd>D</kbd> jump back and forward, five seconds unless you change it in the settings, and <kbd>A</kbd> goes on jumping while it is held. The mouse wheel, <kbd>Up</kbd> and <kbd>Down</kbd> change the volume. The keys and the wheel go up to 200%, which is louder than the file itself; very loud parts can then sound rough. The slider ends at 100%.

Double click the video for full screen.

A video of at least five minutes, or a sound file of at least twenty, goes on where you stopped. It starts from the beginning if you had barely begun or had almost finished.

## Frame by frame

<kbd>.</kbd> shows the next picture of a video and <kbd>,</kbd> the one before. Both pause it. <kbd>Space</kbd> plays on from the picture you reached.

## Repeat a part

Press <kbd>P</kbd> where the part starts, and again where it ends. It then plays over and over. A third press stops repeating, and so does opening something else. If you jump past the end of the part, it plays on from there.

## A minimised window

Sound goes on. Pictures are not decoded until you bring the window back.

## Look ahead

Rest the pointer on the bar to see a small picture of that place. It is from the keyframe at or before it, so it can be a few seconds earlier than the time shown.

## Chapters

If a file has chapters, the bar shows a mark where each starts. <kbd>Ctrl+Right</kbd> goes to the next chapter and <kbd>Ctrl+Left</kbd> back.

## Speed

- **For a moment:** hold <kbd>D</kbd> to play at 2x, and let go to return.
- **For longer:** <kbd>Shift+D</kbd> plays faster and <kbd>Shift+A</kbd> slower, in steps of 0.25x, from 0.25x to 4x. The controls show the speed, and a click on it returns to the usual one.

Voices and music keep their pitch.

## Subtitles

Press <kbd>S</kbd> to go to the next subtitles. After the last ones, they are off.

| Where they come from | What to do |
|---|---|
| Inside the video | Nothing. Those marked as default or forced appear by themselves |
| A file with the name of the video, such as `film.srt` or `film.en.srt` | Keep it in the same folder. It appears by itself |
| Any other subtitle file | Drop it on the video |

- **Too early or too late?** <kbd>G</kbd> shows them 0.1 seconds earlier and <kbd>H</kbd> 0.1 seconds later. This starts again at zero with every file.
- **Too small?** <kbd>Ctrl+Up</kbd> makes them larger, <kbd>Ctrl+Down</kbd> smaller. The size is kept for the next start.
- **Your choice counts for the next videos too,** until you close the app.

[Formats](../formats/#subtitles) lists the kinds of subtitle files.

## Sound and picture apart

<kbd>K</kbd> makes the sound come 0.1 seconds later and <kbd>J</kbd> earlier, up to 2 seconds. This starts again at zero with every file.

## Zoom and turn

<kbd>+</kbd> and <kbd>-</kbd> enlarge and reduce a video, as do <kbd>Ctrl</kbd> and the mouse wheel. Drag it, or use the arrow keys, to look around. <kbd>0</kbd> fits it in the window again and <kbd>R</kbd> turns it. Nothing changes in the file.

## Night mode

<kbd>N</kbd> makes quiet speech louder and loud effects softer. It is also in the settings, under Sound.

## Trim and convert

Press <kbd>E</kbd>, or the pencil button, to trim. Drag the two ends of the strip, try the part with **Play the part**, choose what to keep and press **Save a copy**.

Press <kbd>C</kbd>, or the button with two arrows, to convert. Choose the kind of file and, if you like, the part. **Stop** ends a conversion and leaves no file.

The new file lies beside the original, which is never changed.

## Cut without loss

From a terminal, without opening a window:

```powershell
medium cut film.mp4 --from 1:00 --to 2:30 -o part.mp4
medium extract-audio film.mp4 -o sound.m4a
medium remove-audio film.mp4 -o silent.mp4
```

Nothing is encoded again, so this is quick and loses no quality, but a part of a video can only start on a keyframe, which can be a few seconds before the time you give. Nothing is overwritten.

## Convert

```powershell
medium convert film.mkv -o film.webm
medium convert film.mp4 -o sound.mp3
medium convert film.mp4 --from 1:00 --to 1:05 -o moment.gif
```

The new name says the kind of file. MP4, MKV and WebM get AV1 pictures, which takes a while, and Opus sound. Sound alone can be MP3, Opus, FLAC or WAV. A GIF is at most 30 seconds long and 480 pixels wide. Subtitles and all but the main sound track are left out. AAC, H.264 and HEVC are not offered.

A conversion shows how far it is. <kbd>Ctrl</kbd>+<kbd>C</kbd> stops it and leaves no half-written file.

## Ask about a file

```powershell
medium info film.mkv
medium info film.mkv --json
```

This says the length, codecs, resolution and more, and for a photo what the camera noted. `--json` gives the same for a script. `medium help` lists every tool.

## Sound tracks

If a file has more than one sound track, such as several languages, press <kbd>B</kbd> for the next one. The picture goes on without a break, and the sound pauses for a moment.

The track that the file marks as default plays first. Your choice counts for the next files too, until you close the app.
