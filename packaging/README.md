# Package managers

`windows/manifests.ps1 -Version X.Y.Z` writes the manifests of a published release. Publishing a release runs it, and keeps the winget and Chocolatey files with the run as `packages`.

## Scoop

Nothing to send. `bucket/medium.json` on `main` is the package, and the release workflow updates it.

```powershell
scoop bucket add medium https://github.com/JoshiMinh/Medium
scoop install medium/medium
```

## winget

The package goes to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) as a pull request, and Microsoft asks you to accept its contributor agreement on the first one.

```powershell
winget install wingetcreate
winget validate --manifest packaging/winget
wingetcreate submit packaging/winget
```

After it is accepted: `winget install StackBase.Medium`.

## Chocolatey

Make an account on [community.chocolatey.org](https://community.chocolatey.org), and take your API key from the account page. Then, with the `.nupkg` of the release:

```powershell
choco apikey add --source https://push.chocolatey.org/ --key YOUR_KEY
choco push medium.1.0.0.nupkg --source https://push.chocolatey.org/
```

A moderator reviews the package, which can take days or weeks. After that: `choco install medium`.

## Before the first submission

The identifiers `StackBase.Medium` and `medium`, set in `manifests.ps1`, stay for good. Settle the name and the licence first.
