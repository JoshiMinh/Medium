# Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
#
# Writes what Scoop, winget and Chocolatey need to install a published release: bucket\medium.json,
# packaging\winget and packaging\chocolatey. It reads the checksums from GitHub, so it downloads
# nothing. Needs the GitHub CLI.
#
#   ./packaging/windows/manifests.ps1 -Version 1.0.0

#Requires -Version 7
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$repo = 'https://github.com/JoshiMinh/Medium'
$site = 'https://joshiminh.github.io/Medium/'
$summary = 'A free, small and fast video player, music player and photo viewer for Windows.'
$description = "$summary It opens video, audio and pictures, with no account, ads or telemetry."
# The identifiers in the three catalogues. They can't be changed once a package is accepted.
$wingetId = 'StackBase.Medium'
$chocoId = 'medium'

$release = gh api "repos/JoshiMinh/Medium/releases/tags/v$Version" | ConvertFrom-Json
function Get-Asset([string]$End) {
    $asset = @($release.assets | Where-Object name -EQ "Medium-$Version-$End")
    if ($asset.Count -ne 1 -or $asset[0].digest -notmatch '^sha256:[0-9a-f]{64}$') {
        throw "Release v$Version has no Medium-$Version-$End with a checksum."
    }
    @{ Url = $asset[0].browser_download_url; Hash = $asset[0].digest.Substring(7) }
}
$setup = Get-Asset 'setup.exe'
$zip = Get-Asset 'portable.zip'
$date = ([datetime]$release.published_at).ToUniversalTime().ToString('yyyy-MM-dd')

function Save([string]$Path, [string]$Text) {
    $file = Join-Path $root $Path
    New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
    Set-Content $file ($Text.Replace("`r`n", "`n").TrimEnd() + "`n") -NoNewline -Encoding utf8NoBOM
}

# Scoop takes the portable zip, and keeps its data folder across updates.
Save 'bucket\medium.json' ([ordered]@{
        version      = $Version
        description  = $summary
        homepage     = $site
        license      = [ordered]@{ identifier = 'GPL-3.0-only'; url = "$repo/blob/main/LICENSE" }
        architecture = @{ '64bit' = [ordered]@{ url = $zip.Url; hash = $zip.Hash } }
        extract_dir  = 'Medium'
        bin          = 'medium.com'
        shortcuts    = @(, @('medium.exe', 'Medium'))
        persist      = 'data'
        checkver     = @{ github = $repo }
        autoupdate   = @{ architecture = @{ '64bit' = @{ url = "$repo/releases/download/v`$version/Medium-`$version-portable.zip" } } }
    } | ConvertTo-Json -Depth 6)

$schema = '1.10.0'
function Save-Winget([string]$Suffix, [string]$Type, [string]$Body) {
    Save "packaging\winget\$wingetId$Suffix.yaml" @"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.$Type.$schema.schema.json
PackageIdentifier: $wingetId
PackageVersion: $Version
$($Body.Trim())
ManifestType: $Type
ManifestVersion: $schema
"@
}
Save-Winget '' 'version' 'DefaultLocale: en-US'
# The product code is the AppId of medium.iss, by which winget knows an installed copy.
Save-Winget '.installer' 'installer' @"
MinimumOSVersion: 10.0.19045.0
InstallerType: inno
Scope: user
UpgradeBehavior: install
ReleaseDate: $date
ProductCode: '{7B0E4C52-9D1A-4F6B-A3E8-2C5D91F04B17}_is1'
Installers:
- Architecture: x64
  InstallerUrl: $($setup.Url)
  InstallerSha256: $($setup.Hash.ToUpperInvariant())
"@
Save-Winget '.locale.en-US' 'defaultLocale' @"
PackageLocale: en-US
Publisher: StackBase, Inc.
PublisherUrl: $repo
PublisherSupportUrl: $repo/issues
PackageName: Medium
PackageUrl: $site
License: GPL-3.0-only
Copyright: Copyright © 2026 StackBase Inc.
ShortDescription: $summary
Description: $description
Moniker: medium-player
Tags:
- audio-player
- image-viewer
- media-player
- music-player
- photo-viewer
- video-player
ReleaseNotesUrl: $repo/releases/tag/v$Version
"@

Save 'packaging\chocolatey\medium.nuspec' @"
<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://schemas.microsoft.com/packaging/2015/06/nuspec.xsd">
  <metadata>
    <id>$chocoId</id>
    <version>$Version</version>
    <title>Medium</title>
    <authors>StackBase, Inc.</authors>
    <owners>JoshiMinh</owners>
    <projectUrl>$site</projectUrl>
    <projectSourceUrl>$repo</projectSourceUrl>
    <packageSourceUrl>$repo/tree/main/packaging/chocolatey</packageSourceUrl>
    <docsUrl>${site}docs/</docsUrl>
    <bugTrackerUrl>$repo/issues</bugTrackerUrl>
    <releaseNotes>$repo/releases/tag/v$Version</releaseNotes>
    <iconUrl>https://cdn.jsdelivr.net/gh/JoshiMinh/Medium@v$Version/assets/medium.png</iconUrl>
    <copyright>Copyright © 2026 StackBase Inc.</copyright>
    <tags>video-player music-player photo-viewer media-player image-viewer</tags>
    <summary>$summary</summary>
    <description>$description</description>
  </metadata>
  <files>
    <file src="tools\**" target="tools" />
  </files>
</package>
"@
Save 'packaging\chocolatey\tools\chocolateyinstall.ps1' @"
`$ErrorActionPreference = 'Stop'
Install-ChocolateyPackage -PackageName '$chocoId' -FileType 'exe' ``
    -SilentArgs '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-' ``
    -Url64bit '$($setup.Url)' ``
    -Checksum64 '$($setup.Hash)' -ChecksumType64 'sha256'
"@
"Wrote the manifests of $Version."
