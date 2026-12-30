#!/usr/bin/env bash
# Copyright © 2026 StackBase Inc. All rights reserved.
#
# The same FFmpeg as packaging/windows/build-ffmpeg.ps1, for Linux and macOS: LGPL, shared, with
# decoders, without filters, devices or network, and with only the encoders and muxers that cutting
# and converting use. The result is in target/ffmpeg, laid out as FFMPEG_DIR expects.
#
# Needs a C compiler, make, pkg-config, nasm on x86_64, what vcpkg needs to build LAME (autoconf,
# automake, libtool), and vcpkg with VCPKG_ROOT set.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
# Sets version and sha256.
. "$root/packaging/ffmpeg.txt"

case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) system=linux arch=x64 triplet=x64-linux-medium ;;
    Darwin-arm64) system=macos arch=arm64 triplet=arm64-osx-medium ;;
    Darwin-x86_64) system=macos arch=x64 triplet=x64-osx-medium ;;
    *)
        echo "There is no FFmpeg build for $(uname -s) on $(uname -m)." >&2
        exit 1
        ;;
esac
VCPKG_ROOT=${VCPKG_ROOT:-${VCPKG_INSTALLATION_ROOT:-}}
if [ ! -x "$VCPKG_ROOT/vcpkg" ]; then
    echo 'Set VCPKG_ROOT to the folder of vcpkg.' >&2
    exit 1
fi

folder="$root/target/ffmpeg"
output="$folder/ffmpeg-$version-lgpl-$system-$arch"
work="$folder/work"
address="https://ffmpeg.org/releases/ffmpeg-$version.tar.xz"
mkdir -p "$folder"
archive="$folder/ffmpeg-$version.tar.xz"
[ -f "$archive" ] || curl -fsSL --retry 5 -o "$archive" "$address"
found=$(shasum -a 256 "$archive" | cut -d' ' -f1)
expected=$(echo "$sha256" | tr 'A-F' 'a-f')
if [ "$found" != "$expected" ]; then
    echo "$archive has SHA-256 $found, not $expected. Delete it and try again." >&2
    exit 1
fi

"$VCPKG_ROOT/vcpkg" install dav1d zlib bzip2 mp3lame opus aom \
    --triplet="$triplet" --overlay-triplets="$root/packaging/unix/triplets" \
    --x-install-root="$folder/vcpkg"
deps="$folder/vcpkg/$triplet"

rm -rf "$work"
mkdir -p "$work/deps"
tar -xf "$archive" -C "$work"
source_folder="$work/ffmpeg-$version"
# A copy next to the source, so that the configure line, which the libraries keep, names no folder
# of this computer.
cp -R "$deps/include" "$deps/lib" "$work/deps/"
# FFmpeg asks for -lz and -lmp3lame, and these static libraries can be named otherwise.
if [ -f "$work/deps/lib/libzs.a" ]; then cp "$work/deps/lib/libzs.a" "$work/deps/lib/libz.a"; fi
if [ -f "$work/deps/lib/libmp3lame-static.a" ]; then
    cp "$work/deps/lib/libmp3lame-static.a" "$work/deps/lib/libmp3lame.a"
fi

options=(
    --prefix=../install
    --enable-shared --disable-static
    # Nothing is used just because this computer has it.
    --disable-autodetect
    --disable-programs --disable-doc --disable-debug --disable-network
    --disable-avdevice --disable-avfilter --disable-encoders --disable-muxers
    --enable-libmp3lame --enable-libopus --enable-libaom
    # libaom only encodes: dav1d decodes AV1.
    --disable-decoder=libaom_av1
    --enable-encoder=libmp3lame,libopus,libaom_av1,flac,pcm_s16le,pcm_s24le
    --enable-muxer=mp4,mov,ipod,matroska,matroska_audio,webm,mp3,flac,wav,ogg,opus,adts,ac3
    --enable-pthreads
    --enable-zlib --enable-bzlib --enable-libdav1d
    --pkg-config=pkg-config --pkg-config-flags=--static
    --extra-cflags=-I../deps/include
    --extra-ldflags=-L../deps/lib
)
if [ "$system" = macos ]; then
    # The app finds the libraries from its own place.
    options+=(
        --install-name-dir=@rpath
        --extra-cflags=-mmacosx-version-min=13.0
        --extra-ldflags=-mmacosx-version-min=13.0
    )
fi

(
    cd "$source_folder"
    PKG_CONFIG_LIBDIR=../deps/lib/pkgconfig ./configure "${options[@]}"
    make -j"$(getconf _NPROCESSORS_ONLN)"
    make install
)

for flag in CONFIG_GPL CONFIG_NONFREE CONFIG_VERSION3; do
    if ! grep -q "#define $flag 0" "$source_folder/config.h"; then
        echo "$flag is not off: this is not an LGPL build." >&2
        exit 1
    fi
done
# Closed captions inside the pictures need this decoder. It is on with all the others, and must stay.
if ! grep -q '#define CONFIG_CCAPTION_DECODER 1' "$source_folder/config_components.h"; then
    echo 'The decoder of closed captions (cc_dec) is not enabled.' >&2
    exit 1
fi

rm -rf "$output"
mv "$work/install" "$output"
{
    echo "FFmpeg $version, built without changes to its source, under the LGPL 2.1 or later."
    echo "Source: $address"
    echo "SHA-256: $sha256"
    echo "configure ${options[*]}"
    echo
    cat "$source_folder/COPYING.LGPLv2.1"
} > "$output/LICENSE.txt"
mkdir -p "$output/licences"
for port in dav1d zlib bzip2 mp3lame opus aom; do
    cp "$deps/share/$port/copyright" "$output/licences/$port.txt"
done

echo "FFMPEG_DIR=$output"
