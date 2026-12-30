#!/usr/bin/env bash
# Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
#
# Builds the preview for macOS, the app in a disk image, for the processor of this Mac, and leaves
# it in target/package. Needs the FFmpeg of build-ffmpeg.sh, vcpkg with VCPKG_ROOT set (libass is
# built here), jq, and what the README lists for building.
#
# The app is signed without a certificate, so macOS warns about it.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
. packaging/ffmpeg.txt
case "$(uname -m)" in
    arm64) arch=arm64 ffmpeg_arch=arm64 triplet=arm64-osx-medium-dynamic ;;
    *) arch=x86_64 ffmpeg_arch=x64 triplet=x64-osx-medium-dynamic ;;
esac
export FFMPEG_DIR=${FFMPEG_DIR:-$root/target/ffmpeg/ffmpeg-$version-lgpl-macos-$ffmpeg_arch}
VCPKG_ROOT=${VCPKG_ROOT:-${VCPKG_INSTALLATION_ROOT:-}}

# libass and what it needs. It stays in target/libass for the next build.
libass="$root/target/libass"
if [ ! -e "$libass/$triplet/lib/libass.9.dylib" ]; then
    "$VCPKG_ROOT/vcpkg" install libass --triplet="$triplet" \
        --overlay-triplets="$root/packaging/unix/triplets" --x-install-root="$libass"
fi

export MACOSX_DEPLOYMENT_TARGET=13.0
export RUSTFLAGS='-C link-arg=-Wl,-rpath,@executable_path/../Frameworks'
cargo build --release --locked -p medium

app_version=$(cargo metadata --no-deps --format-version 1 |
    jq -r '.packages[] | select(.name == "medium") | .version')
package=target/package
dmg="$package/dmg"
app="$dmg/Medium.app"
rm -rf "$dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources/licences"

cp target/release/medium "$app/Contents/MacOS/"
for library in avutil swresample swscale avcodec avformat; do
    cp -a "$FFMPEG_DIR/lib/lib$library".*.dylib "$app/Contents/Frameworks/"
done
cp -a "$libass/$triplet"/lib/*.dylib "$app/Contents/Frameworks/"
test -e "$app/Contents/Frameworks/libass.9.dylib"

cp assets/medium.icns "$app/Contents/Resources/"
licences="$app/Contents/Resources/licences"
cp LICENSE "$licences/medium.txt"
cp "$FFMPEG_DIR/LICENSE.txt" "$licences/ffmpeg.txt"
cp "$FFMPEG_DIR"/licences/*.txt "$licences/"
cp crates/ui/ui/fonts/LICENSE.txt "$licences/inter.txt"
for notice in "$libass/$triplet"/share/*/copyright; do
    port=$(basename "$(dirname "$notice")")
    cp "$notice" "$licences/$port.txt"
done

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Medium</string>
    <key>CFBundleIdentifier</key><string>com.stackbase.medium</string>
    <key>CFBundleExecutable</key><string>medium</string>
    <key>CFBundleIconFile</key><string>medium</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$app_version</string>
    <key>CFBundleVersion</key><string>$app_version</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSHumanReadableCopyright</key><string>Copyright © 2026 StackBase Inc.</string>
</dict>
</plist>
PLIST

# Apple silicon runs nothing unsigned.
codesign --force --sign - "$app/Contents/Frameworks/"*.dylib
codesign --force --sign - "$app"

# It starts, and finds its libraries.
check=$(mktemp -d)
"$app/Contents/MacOS/medium" convert assets/medium.png -o "$check/check.jpg"
test -s "$check/check.jpg"
rm -rf "$check"

ln -s /Applications "$dmg/Applications"
image="$package/Medium-$app_version-macos-$arch-preview.dmg"
hdiutil create -volname Medium -srcfolder "$dmg" -ov -format UDZO "$image"
ls -l "$image"
