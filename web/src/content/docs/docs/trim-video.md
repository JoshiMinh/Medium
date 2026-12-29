---
title: Trim a video without re-encoding
description: Cut a part out of a video on Windows quickly and with no loss of quality, in a window or from a terminal. Free, with no watermark.
---

A trim without re-encoding copies the picture and sound as they are. It takes seconds and loses no quality. The original file stays as it was.

## In the window

1. Open the video.
2. Press <kbd>E</kbd>, or the pencil button.
3. Drag the two ends of the strip, and try the part with **Play the part**.
4. Choose what to keep and press **Save a copy**. The new file lies beside the original.

## From a terminal

```powershell
medium cut film.mp4 --from 1:00 --to 2:30 -o part.mp4
```

The `medium` command is an [option of the installer](../install/#command-line-tool).

## Why the part can start a few seconds early

Without re-encoding, a part can only start on a keyframe: a picture that is stored whole. The cut moves back to the keyframe before the time you give.

## Related

- [Save only the sound, or remove it](../video/#cut-without-loss)
- [Convert to another format](../video/#convert)
