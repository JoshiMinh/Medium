---
title: Questions
description: Short answers about privacy, price, codecs and systems.
---

## Does it send anything about me?

No. There is no account and no telemetry. The app keeps a history of what you opened, so it can go on where you stopped. It stays on your computer. You can clear it, turn it off in the settings, or press <kbd>Ctrl+P</kbd> for private mode, which records nothing. SVG pictures, which can point to other files, are never allowed to load them, so nobody learns that you looked at one.

## What does it cost?

The plan is a free app without advertising or a subscription. The licence is not decided yet.

## Do I need codec packs?

No. The app brings what it needs through FFmpeg, which you add yourself when you build the app.

## When will there be an installer?

There is no date. A Windows installer can be built from the source code, but it is not signed and not ready to give to others.

## Does it change my files?

Only when you ask it to. You can [delete, rename and move files](../files/#sort-your-files), and take that back until you close the app. Turning a picture changes the view, not the file.

## How do I report a problem?

Open an issue on GitHub, with the button at the top of this page. Say which file format it was, and what happened. The app prints measurements when it closes if you start it with `--stats`, which helps with slow playback.
