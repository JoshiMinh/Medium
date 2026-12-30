---
title: Code signing policy
description: Who may publish Medium, and how its files are signed.
---

Medium's files are **not signed yet**. This is the policy under which they will be.

## Where the files come from

Releases are built by [GitHub Actions](https://github.com/JoshiMinh/Medium/actions/workflows/release.yml)
from the source in [JoshiMinh/Medium](https://github.com/JoshiMinh/Medium), which is under the
[GPL 3.0](https://github.com/JoshiMinh/Medium/blob/main/LICENSE). Only files built that way from that
source are signed. Libraries of other projects, such as FFmpeg, are not signed as ours.

## Who does what

- **Authors and reviewers:** [JoshiMinh](https://github.com/JoshiMinh). Changes from anyone else are
  reviewed before they are merged.
- **Approvers:** [JoshiMinh](https://github.com/JoshiMinh). Each signing request is approved by hand.

## Privacy

See the [privacy page](../privacy/).

## Removing Medium

Use **Installed apps** in the settings of Windows. For the portable copy, delete its folder.