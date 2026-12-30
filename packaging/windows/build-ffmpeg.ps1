# Copyright © 2026 StackBase Inc. All rights reserved.
#
# Builds the FFmpeg libraries that the installer ships: LGPL, shared, with decoders, without filters,
# devices or network, and with only the encoders and muxers that cutting and converting use. No
# encoder is for a format with patents to license. The result is in target\ffmpeg, laid out as
# FFMPEG_DIR expects.
#
# Needs Git for Windows (for its shell), GCC with mingw32-make and pkgconf (WinLibs has all three),
# nasm, and vcpkg with VCPKG_ROOT set and these installed:
#   vcpkg install dav1d:x64-mingw-static-release zlib:x64-mingw-static-release
#       bzip2:x64-mingw-static-release mp3lame:x64-mingw-static-release
#       opus:x64-mingw-static-release aom:x64-mingw-static-release --host-triplet=x64-windows
#       --overlay-triplets=packaging\windows\triplets
# The overlay builds libaom without its decoder, which dav1d replaces.

#Requires -Version 7
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$pinned = Get-Content -Raw "$root\packaging\ffmpeg.txt" | ConvertFrom-StringData
$version = $pinned.version
$hash = $pinned.sha256
$address = "https://ffmpeg.org/releases/ffmpeg-$version.tar.xz"

$folder = "$root\target\ffmpeg"
$output = "$folder\ffmpeg-$version-lgpl-x64"
$work = "$folder\work"

foreach ($tool in 'git', 'gcc', 'mingw32-make', 'pkgconf', 'nasm') {
    if (-not (Get-Command $tool -ErrorAction Ignore)) { throw "$tool is missing from PATH." }
}
# Git for Windows: <root>\mingw64\libexec\git-core
$git = (Resolve-Path "$(git --exec-path)\..\..\..").Path
$bash = "$git\bin\bash.exe"
if (-not (Test-Path $bash)) { throw "No bash at $bash." }
$deps = "$env:VCPKG_ROOT\installed\x64-mingw-static-release"
if (-not (Test-Path "$deps\lib\libdav1d.a")) {
    throw 'dav1d is missing: see the vcpkg line at the top of this script.'
}

New-Item -ItemType Directory -Force $folder | Out-Null
$archive = "$folder\ffmpeg-$version.tar.xz"
if (-not (Test-Path $archive)) { Invoke-WebRequest $address -OutFile $archive }
$found = (Get-FileHash $archive -Algorithm SHA256).Hash
if ($found -ne $hash) { throw "$archive has SHA-256 $found, not $hash. Delete it and try again." }

if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force $work, "$work\deps" | Out-Null
& "$env:SystemRoot\System32\tar.exe" -xf $archive -C $work
$source = "$work\ffmpeg-$version"

# A copy next to the source, so that the configure line, which the libraries keep, names no folder
# of this computer.
Copy-Item -Recurse "$deps\include", "$deps\lib" "$work\deps"
# FFmpeg asks for -lz, and newer builds of zlib name the static library otherwise.
if (Test-Path "$work\deps\lib\libzs.a") { Copy-Item "$work\deps\lib\libzs.a" "$work\deps\lib\libz.a" }
# FFmpeg asks for -lmp3lame, and LAME's static library can be named otherwise.
if (Test-Path "$work\deps\lib\libmp3lame-static.a") {
    Copy-Item "$work\deps\lib\libmp3lame-static.a" "$work\deps\lib\libmp3lame.a"
}

$options = @(
    '--arch=x86_64', '--target-os=mingw32', '--prefix=../install'
    '--enable-shared', '--disable-static'
    # Nothing is used just because this computer has it.
    '--disable-autodetect'
    '--disable-programs', '--disable-doc', '--disable-debug', '--disable-network'
    '--disable-avdevice', '--disable-avfilter', '--disable-encoders', '--disable-muxers'
    '--enable-libmp3lame', '--enable-libopus', '--enable-libaom'
    # libaom only encodes: dav1d decodes AV1.
    '--disable-decoder=libaom_av1'
    '--enable-encoder=libmp3lame,libopus,libaom_av1,flac,pcm_s16le,pcm_s24le'
    '--enable-muxer=mp4,mov,ipod,matroska,matroska_audio,webm,mp3,flac,wav,ogg,opus,adts,ac3'
    '--enable-w32threads', '--enable-d3d11va', '--enable-d3d12va'
    '--enable-zlib', '--enable-bzlib', '--enable-libdav1d'
    '--pkg-config=pkgconf', '--pkg-config-flags=--static'
    '--extra-cflags=-I../deps/include'
    '--extra-ldflags=-L../deps/lib -static -static-libgcc'
)
$line = ($options | ForEach-Object { "'$_'" }) -join ' '

$script = @"
set -e
export PATH="`$(cygpath -u "`$1"):/usr/bin"
export PKG_CONFIG_PATH="../deps/lib/pkgconfig"
./configure $line
mingw32-make -j$([Environment]::ProcessorCount)
# Without V=1, one command names every header twice, is too long for Windows, and copies nothing.
mingw32-make install V=1
"@
Set-Content "$work\build.sh" ($script -replace "`r", '') -NoNewline
$tools = Split-Path (Get-Command gcc).Source
Push-Location $source
try { & $bash --noprofile --norc ../build.sh $tools } finally { Pop-Location }

$config = Get-Content -Raw "$source\config.h"
foreach ($flag in 'CONFIG_GPL', 'CONFIG_NONFREE', 'CONFIG_VERSION3') {
    if ($config -notmatch "#define $flag 0") { throw "$flag is not off: this is not an LGPL build." }
}
# Closed captions inside the pictures need this decoder. It is on with all the others, and must stay.
$components = Get-Content -Raw "$source\config_components.h"
if ($components -notmatch '#define CONFIG_CCAPTION_DECODER 1') {
    throw 'The decoder of closed captions (cc_dec) is not enabled.'
}

foreach ($name in 'avcodec', 'avformat', 'avutil', 'swresample', 'swscale') {
    if (-not (Test-Path "$work\install\include\lib$name\version.h")) {
        throw "The headers of lib$name were not installed."
    }
}
if (Test-Path $output) { Remove-Item -Recurse -Force $output }
Move-Item "$work\install" $output
$notice = @(
    "FFmpeg $version, built without changes to its source, under the LGPL 2.1 or later."
    "Source: $address"
    "SHA-256: $hash"
    "configure $line"
    ''
    Get-Content -Raw "$source\COPYING.LGPLv2.1"
)
Set-Content "$output\LICENSE.txt" $notice
New-Item -ItemType Directory -Force "$output\licences" | Out-Null
foreach ($port in 'dav1d', 'zlib', 'bzip2', 'mp3lame', 'opus', 'aom') {
    Copy-Item "$env:VCPKG_ROOT\installed\x64-mingw-static-release\share\$port\copyright" `
        "$output\licences\$port.txt"
}

Get-ChildItem "$output\bin\*.dll" | ForEach-Object { '{0,12:n0}  {1}' -f $_.Length, $_.Name }
"FFMPEG_DIR = $output"
