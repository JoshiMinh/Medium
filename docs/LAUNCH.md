# Launch plan

The repository is public, so this file is too once committed.

## Before posting

1. **Decide the name.** "Medium" is what medium.com is called, so a search for it will not find this app, and the trademark check is still open. A new name after the launch loses every link and mention. Change it first in `web/src/site.mjs`, the app and the repository.
2. **Publish the licence.** The app is under GPL 3.0 from the first release that carries `LICENSE`; earlier releases are not.
3. **Retake the screenshots** with your own files. They show a cartoon character and somebody else's video.
4. **Try the installer on a PC that never had it,** including the Windows warning.
5. **Record 20 seconds of the app:** drop a video, a song and a picture, one after another.

## Search engines, once

1. Add `https://joshiminh.github.io/Medium/` to [Google Search Console](https://search.google.com/search-console) as a "URL prefix" property. Verify it with the HTML file or meta tag it gives you.
2. There, under Sitemaps, submit `sitemap-index.xml`.
3. Do the same in [Bing Webmaster Tools](https://www.bing.com/webmasters), which can import from Google.
4. A `robots.txt` would not be read here, because the site is not at the root of its host. A domain of your own fixes that and keeps your links if the hosting changes.

## Where to post, in order

Links from other sites do more for search than tags on your own.

| When | Where | Note |
|---|---|---|
| Week 1 | Friends, 5 to 10 people | Fix what breaks before strangers see it |
| Week 2 | r/rust | Write about how it is built |
| Week 2 | Hacker News, "Show HN" | A weekday morning in the US. Stay to answer |
| Week 3 | r/software, r/windows, r/SideProject | Read each one's rules on self-promotion. One per day |
| Week 3 | [AlternativeTo](https://alternativeto.net) | List it beside VLC, mpv and IrfanView. People search there |
| Week 4 | [winget](https://github.com/microsoft/winget-pkgs) | `winget install` is a way people find and trust apps |
| Later | Product Hunt | Needs the video and a signed installer to do well |

Signing the installer removes the warning, which will otherwise cost many downloads.

## Drafts

Rewrite them in your own voice. They assume the name stays.

### Show HN

Title:

> Show HN: Medium – one small app for video, music and pictures on Windows

First comment:

> I wanted one fast app for any video, song or picture, without an account, ads or telemetry. It is written in Rust, with FFmpeg for decoding, wgpu for drawing and Slint for the interface. The installer is 24 MB.
>
> Known limits: Windows only so far, the installer is not signed, and camera RAW and HEIC do not show yet. I would like to hear which files fail to open.

### r/rust

Title:

> I built a media player and picture viewer in Rust with FFmpeg, wgpu and Slint

Body:

> Version 1.0 runs on Windows. Hardware-decoded frames reach the screen without a copy through the CPU, and Slint draws the interface over a video surface that the app owns. On my laptop (i7-11800H, RTX 3050 Ti), a 1080p video shows its first picture 388 ms after a closed start.
>
> What is not good yet: idle memory is above my target, and macOS and Linux are untested.
>
> Site: https://joshiminh.github.io/Medium/
> Code: https://github.com/JoshiMinh/Medium

### Short post, for X or LinkedIn

> I made a free app for Windows that opens video, music and pictures. Small, fast, no account, no ads, no telemetry. https://joshiminh.github.io/Medium/

## Afterwards

- Answer every issue within a day in the first two weeks.
- GitHub shows where visitors came from under Insights, Traffic, for 14 days only.
- Downloads per file: `gh release view v1.0.0 --json assets`
