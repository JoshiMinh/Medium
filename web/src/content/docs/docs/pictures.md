---
title: View pictures
description: 'A photo viewer for Windows: zoom, turn, go through a folder, crop, resize and convert pictures.'
---

Every picture starts whole. It can't be made smaller than that.

## Zoom

| To do this | Use |
|---|---|
| Zoom in and out | <kbd>+</kbd> and <kbd>-</kbd>, the slider, or the mouse wheel, which zooms at the pointer |
| Show the whole picture | <kbd>0</kbd> |
| Show it at full size | <kbd>1</kbd> |
| Look around | Drag, or use the arrow keys |

At 100%, each pixel of the picture is exactly one pixel of your display, whatever the scale in Windows. You can zoom in up to 32 times.

## Turn

Press <kbd>R</kbd> to turn a picture right and <kbd>L</kbd> to turn it left. This changes only the view. The file stays as it is.

## Go through a folder

<kbd>Right</kbd> and <kbd>Left</kbd> go to the next and previous picture. While part of a picture is outside the window they look around instead, and <kbd>Page Down</kbd> and <kbd>Page Up</kbd> still change the picture.

The pictures before and after are prepared in advance, up to about 50 megapixels each. Larger ones open when you get to them.

## Good to know

- **SVG files are drawn on white,** like in a browser.
- **Animated** GIF, PNG, WebP and AVIF pictures move. An animated JPEG XL shows its first image.
- **A TIFF with several pages** shows the first one.

## Edit and convert

Press <kbd>E</kbd>, or the pencil button. Drag on the picture to crop it, choose a ratio, turn or mirror it, set brightness, contrast and saturation, type a new width or height, choose JPEG, PNG or WebP and press **Save a copy**. The new file lies beside the original.

From a terminal, without opening a window:

```powershell
medium convert photo.png -o photo.jpg --quality 85
medium crop photo.jpg --ratio 16:9 -o wide.jpg
medium crop photo.jpg --rect 0,0,800,600 -o corner.png
medium resize photo.jpg --max 1600 -o small.jpg
medium rotate photo.jpg 90 -o turned.jpg
medium flip photo.jpg horizontal -o mirrored.jpg
medium adjust photo.jpg --brightness 10 --saturation -20 -o soft.jpg
```

To change many files at once, give a folder with `--out-dir` in place of `-o`. `*` stands for any letters. A file that fails does not stop the others.

```powershell
medium convert *.png --to-format jpg --out-dir converted
medium resize *.jpg --max 1600 --out-dir small
```

The new name says the format: JPEG, PNG, WebP (without loss), TIFF, BMP or ICO. Nothing is overwritten. The colour profile is kept, but other details, such as the camera and the place, are not. A JPEG that is saved again loses a little quality.
