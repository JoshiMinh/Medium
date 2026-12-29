---
title: Questions
description: Short answers about privacy, price, codecs and systems.
---

## Does it send anything about me?

No. There is no account and no telemetry. The app goes online only to look for updates: when you press **Check for updates**, or at each start if you turn on **Update automatically**. It asks GitHub for the newest release and sends nothing but that request, which shows GitHub your internet address like any visit does. The app keeps a history of what you opened, so it can go on where you stopped. It stays on your computer. You can clear it, remove one entry with the ✕ on its card or beside it in the list of <kbd>Ctrl+K</kbd>, turn it off in the settings, or press <kbd>Ctrl+P</kbd> for private mode, which records nothing. SVG pictures, which can point to other files, are never allowed to load them, so nobody learns that you looked at one.

## What does it cost?

Nothing. There is no advertising and no subscription.

## Do I need codec packs?

No. The app brings what it needs.

## Why does Windows warn me when I install it?

The installer isn't signed yet. Choose **More info**, then **Run anyway**. Download it only from [the releases of the project](https://github.com/JoshiMinh/Medium/releases).

## Does it change my files?

Only when you ask it to. You can [delete, rename and move files](../files/#sort-your-files), and take that back until you close the app. Editing and converting always save a new file. Turning a picture while viewing it changes the view, not the file.

## How do I report a problem?

Open an issue on GitHub, with the button at the top of this page. Say which file format it was, and what happened. The app prints measurements when it closes if you start it with `--stats`, which helps with slow playback.
