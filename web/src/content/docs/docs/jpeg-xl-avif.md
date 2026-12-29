---
title: Open JPEG XL and AVIF files on Windows
description: View .jxl and .avif pictures on Windows with a free viewer, without codec extensions, and convert them to JPEG or PNG.
---

The app opens JPEG XL (`.jxl`) and AVIF (`.avif`) pictures by itself. You need no codec extension. [Install it](../install/), then drop the file on the window.

The other pictures of the folder are then one key away: <kbd>Right</kbd> and <kbd>Left</kbd>.

## Convert to JPEG or PNG

In the window, press <kbd>E</kbd>, choose JPEG or PNG and press **Save a copy**. From a terminal, with the [command-line tool](../install/#command-line-tool):

```powershell
medium convert photo.jxl -o photo.jpg --quality 90
medium convert *.avif --to-format png --out-dir converted
```

The original stays as it was. The colour profile is kept, but other details, such as the camera and the place, are not.

## Limits

- An animated AVIF moves. An animated JPEG XL shows its first image.
- HEIC photos, such as those of an iPhone, can't be shown yet. See [Known limits](../limits/).
