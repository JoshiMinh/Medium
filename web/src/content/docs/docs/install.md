---
title: Install
description: 'Download for Windows 10 and 11: installer, portable zip or Scoop.'
---

You need Windows 10 22H2 or later. [Download the newest release](https://github.com/JoshiMinh/Medium/releases/latest).

## Installer

Run the file that ends in `-setup.exe`. It installs for your account only, so it needs no administrator.

The app isn't signed yet, so Windows may say that it protected your PC. Choose **More info**, then **Run anyway**.

After installing:

- The app is offered under **Open with** for videos, music and pictures. Windows lets only you choose it as the default, under **Settings**, **Default apps**.
- Videos, music and pictures have **Quick preview** in their menu: a small window that <kbd>Escape</kbd> closes, and that keeps nothing in the history. On Windows 11 it is under **Show more options**.
- Its last page can start the app. A shortcut on the desktop is an option, unchecked at first.

See the [code signing policy](../signing/).

## Scoop

With [Scoop](https://scoop.sh), this installs the portable version and keeps your settings across updates:

```powershell
scoop bucket add medium https://github.com/JoshiMinh/Medium
scoop install medium/medium
```

Update it with `scoop update medium`.

## Command-line tool

Setup has an option, unchecked at first, that adds the `medium` command to your terminal. Open a new terminal after installing, and try:

```powershell
medium help
```

## Portable

Unzip the file that ends in `-portable.zip` and run `medium.exe`. Settings, history and bookmarks are in a `data` folder beside it, so the whole folder can live on a USB drive. It adds nothing to Explorer.

## Update or remove

To update, run the newer installer. Or let an installed copy do it: **Check for updates** on the About page of the settings looks once, and **Update automatically** there, off at first, looks at every start, downloads a newer version from GitHub and installs it. If a file is open, it installs when you close the app. To remove the app, use **Installed apps** in the settings of Windows. It asks whether to delete your settings, history and bookmarks too, and keeps them unless you say yes.
