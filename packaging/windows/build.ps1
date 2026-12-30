# Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
#
# Builds the Windows installer and the portable zip, and leaves them in target\package.
# Needs what the README lists for running the app, and Inno Setup 6.3 or later.

#Requires -Version 7
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = (Resolve-Path "$PSScriptRoot\..\..").Path
Set-Location $root

# The small FFmpeg of build-ffmpeg.ps1 comes first. FFMPEG_DIR is often a full build, which makes the
# installer more than twice as large.
$trimmed = Get-ChildItem "$root\target\ffmpeg\ffmpeg-*-lgpl-x64" -Directory -ErrorAction Ignore |
    Sort-Object Name | Select-Object -Last 1
if ($trimmed) { $env:FFMPEG_DIR = $trimmed.FullName }
else { Write-Warning 'No build of build-ffmpeg.ps1 in target\ffmpeg: the installer will be large.' }
if (-not $env:FFMPEG_DIR) { throw 'Set FFMPEG_DIR to the folder of an LGPL shared FFmpeg build.' }
"FFmpeg: $env:FFMPEG_DIR"

$inno = @(
    (Get-Command iscc -ErrorAction Ignore).Source
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 7\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $inno) { throw 'Inno Setup is missing: winget install JRSoftware.InnoSetup' }

cargo build --release -p medium -p medium-thumbnails -p medium-launcher

$package = "$root\target\package"
$folder = "$package\Medium"
if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
New-Item -ItemType Directory -Force "$folder\licences" | Out-Null

Copy-Item target\release\medium.exe, target\release\medium_thumbnails.dll, assets\medium-file.ico $folder
# Terminals find a .com before an .exe, and wait for it (crates\launcher).
Copy-Item target\release\medium-launcher.exe "$folder\medium.com"

# FFmpeg: only the libraries that the app loads (crates\media\build.rs).
foreach ($name in 'avutil', 'swresample', 'swscale', 'avcodec', 'avformat') {
    $library = @(Get-ChildItem "$env:FFMPEG_DIR\bin\$name-*.dll")
    if ($library.Count -ne 1) { throw "Expected one $name library in $env:FFMPEG_DIR\bin." }
    Copy-Item $library[0] $folder
}
$notice = "$env:FFMPEG_DIR\LICENSE.txt"
if (Test-Path $notice) { Copy-Item $notice "$folder\licences\ffmpeg.txt" }
else { Write-Warning "No LICENSE.txt in FFMPEG_DIR: the package has no FFmpeg licence." }

# The licence of Medium itself.
Copy-Item "$root\LICENSE" "$folder\licences\medium.txt"

# The font of the interface, which is built into the program.
Copy-Item "$root\crates\ui\ui\fonts\LICENSE.txt" "$folder\licences\inter.txt"

# What the libraries that FFmpeg links into itself ask to be shown.
if (Test-Path "$env:FFMPEG_DIR\licences") {
    Copy-Item "$env:FFMPEG_DIR\licences\*.txt" "$folder\licences"
}

$version = (Get-Item "$folder\avcodec-*.dll").VersionInfo.ProductVersion
if ($version -match '^n?(\d+\.\d+)' -and [version]$Matches[1] -lt [version]'9.1') {
    Write-Warning "FFmpeg $($Matches[1]) fails on some 4K HEVC (docs\PLAN.md). Use 9.1 or later."
}

# libass and what it needs. Without them, ASS subtitles appear as simple text.
$vcpkg = "$env:VCPKG_ROOT\installed\x64-windows"
if ($env:VCPKG_ROOT -and (Test-Path "$vcpkg\bin\ass-9.dll")) {
    foreach ($name in 'ass-9', 'freetype', 'fribidi-0', 'harfbuzz', 'libpng16', 'bz2',
        'brotlidec', 'brotlicommon') {
        Copy-Item "$vcpkg\bin\$name.dll" $folder
    }
    # zlib's DLL is z.dll in 1.3.2 and libz.dll in 1.4, and vcpkg's version is not pinned.
    $zlib = @(Get-Item "$vcpkg\bin\z.dll", "$vcpkg\bin\libz.dll" -ErrorAction Ignore)
    if ($zlib.Count -ne 1) { throw "Expected one zlib library in $vcpkg\bin." }
    Copy-Item $zlib[0] $folder
    foreach ($port in 'libass', 'freetype', 'fribidi', 'harfbuzz', 'libpng', 'zlib', 'bzip2', 'brotli') {
        Copy-Item "$vcpkg\share\$port\copyright" "$folder\licences\$port.txt"
    }
} else {
    Write-Warning 'libass not found under VCPKG_ROOT: ASS subtitles will appear as simple text.'
}

# The C runtime, so that nothing else has to be installed first.
Copy-Item "$env:SystemRoot\System32\vcruntime140.dll", "$env:SystemRoot\System32\vcruntime140_1.dll" $folder

$types = "$package\file-types.iss"
cargo run --release --quiet -p medium-core --example file-types |
    Set-Content -Encoding utf8BOM $types

$appVersion = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object name -EQ 'medium' | Select-Object -ExpandProperty version

& $inno /Qp "/DVersion=$appVersion" "/DFolder=$folder" "/DTypes=$types" "$PSScriptRoot\medium.iss"

# The portable version: the same program with the file that makes it keep its data beside itself
# (crates\platform\src\lib.rs). What only the installer registers with Explorer is left out.
$portable = "$package\portable\Medium"
if (Test-Path "$package\portable") { Remove-Item -Recurse -Force "$package\portable" }
New-Item -ItemType Directory -Force "$package\portable" | Out-Null
Copy-Item -Recurse $folder $portable
Remove-Item "$portable\medium_thumbnails.dll", "$portable\medium-file.ico"
Set-Content "$portable\portable.txt" -Encoding utf8 @'
While this file is beside medium.exe, Medium keeps its settings, history and bookmarks in the
"data" folder here. To update, unpack a newer zip over this folder.
'@
$zip = "$package\Medium-$appVersion-portable.zip"
Compress-Archive -Path $portable -DestinationPath $zip -CompressionLevel Optimal -Force

foreach ($made in "$package\Medium-$appVersion-setup.exe", $zip) {
    $file = Get-Item $made
    '{0} ({1:N1} MB)' -f $file.FullName, ($file.Length / 1MB)
}
