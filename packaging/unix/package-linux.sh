#!/usr/bin/env bash
# Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
#
# Builds the preview for Linux, an AppImage and a tar.gz, and leaves them in target/package. Needs
# the FFmpeg of build-ffmpeg.sh, libass as the system installs it (Debian and Ubuntu: libass9),
# mksquashfs, jq, and what the README lists for building.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
. packaging/ffmpeg.txt
export FFMPEG_DIR=${FFMPEG_DIR:-$root/target/ffmpeg/ffmpeg-$version-lgpl-linux-x64}

# The program looks for its libraries in ../lib, also for those that the libraries need.
export RUSTFLAGS='-C link-arg=-Wl,--disable-new-dtags -C link-arg=-Wl,-rpath,$ORIGIN/../lib'
cargo build --release --locked -p medium

app_version=$(cargo metadata --no-deps --format-version 1 |
    jq -r '.packages[] | select(.name == "medium") | .version')
package=target/package
name="Medium-$app_version-linux-x86_64"
folder="$package/$name"
rm -rf "$folder"
mkdir -p "$folder"/bin "$folder"/lib "$folder"/share/applications "$folder"/share/licences \
    "$folder"/share/icons/hicolor/256x256/apps "$folder"/share/icons/hicolor/scalable/apps

cp target/release/medium "$folder/bin/"
for library in avutil swresample swscale avcodec avformat; do
    cp -a "$FFMPEG_DIR/lib/lib$library.so".* "$folder/lib/"
done
# libass, and the one library that it needs and a desktop may lack. The others come with desktops.
libass=$(/sbin/ldconfig -p | awk '$1 == "libass.so.9" { print $NF; exit }')
if [ -z "$libass" ]; then
    echo 'libass is not installed.' >&2
    exit 1
fi
cp -L "$libass" "$folder/lib/libass.so.9"
unibreak=$(ldd "$libass" | awk '/libunibreak/ { print $3; exit }')
if [ -n "$unibreak" ]; then cp -L "$unibreak" "$folder/lib/"; fi

cp LICENSE "$folder/share/licences/medium.txt"
cp "$FFMPEG_DIR/LICENSE.txt" "$folder/share/licences/ffmpeg.txt"
cp "$FFMPEG_DIR"/licences/*.txt "$folder/share/licences/"
cp crates/ui/ui/fonts/LICENSE.txt "$folder/share/licences/inter.txt"
cp /usr/share/doc/libass9/copyright "$folder/share/licences/libass.txt"
for notice in /usr/share/doc/libunibreak*/copyright; do
    cp "$notice" "$folder/share/licences/libunibreak.txt"
done

cargo run --release --locked --quiet -p medium-core --example file-types -- desktop \
    > "$folder/share/applications/medium.desktop"
cp assets/medium.png "$folder/share/icons/hicolor/256x256/apps/medium.png"
cp assets/logo.svg "$folder/share/icons/hicolor/scalable/apps/medium.svg"

tar -C "$package" -czf "$package/$name-preview.tar.gz" "$name"

# An AppImage is a small program, the runtime, followed by the files as a squashfs image.
runtime="$package/runtime-x86_64"
runtime_tag=20251108
runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
curl -fsSL --retry 5 -o "$runtime" \
    "https://github.com/AppImage/type2-runtime/releases/download/$runtime_tag/runtime-x86_64"
echo "$runtime_sha256  $runtime" | sha256sum --check --quiet

tree="$package/Medium.AppDir"
rm -rf "$tree"
mkdir -p "$tree"
cp -a "$folder" "$tree/usr"
ln -s usr/bin/medium "$tree/AppRun"
cp "$folder/share/applications/medium.desktop" "$tree/medium.desktop"
cp assets/medium.png "$tree/medium.png"
ln -s medium.png "$tree/.DirIcon"
cat > "$tree/usr/share/licences/appimage-runtime.txt" <<NOTICE
The AppImage starts with the runtime of https://github.com/AppImage/type2-runtime/tree/$runtime_tag
(MIT), which includes squashfuse (BSD) and libfuse (LGPL 2.1). Their source is named there.
NOTICE
image="$package/$name-preview.AppImage"
rm -f "$package/image.squashfs"
mksquashfs "$tree" "$package/image.squashfs" -root-owned -noappend -comp zstd -quiet
cat "$runtime" "$package/image.squashfs" > "$image"
chmod +x "$image"
rm "$package/image.squashfs" "$runtime"

# It starts, and finds its libraries.
check=$(mktemp -d)
APPIMAGE_EXTRACT_AND_RUN=1 "$image" convert assets/medium.png -o "$check/check.jpg"
test -s "$check/check.jpg"
rm -rf "$check"
ls -l "$package"/*-preview.*
