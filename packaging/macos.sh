#!/usr/bin/env bash
# Builds MeeTube for macOS into target/dist: MeeTube.app with libmpv in it, in a disk image. Not signed by
# Apple: the first start has to be allowed in System Settings.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
# It runs on this macOS and later: Homebrew's libraries are made for it.
macos=$(sw_vers -productVersion | cut -d. -f1)
name=MeeTube-$version-macos$macos-$(uname -m)
dist=target/dist
app=$dist/image/MeeTube.app/Contents
rm -rf "$dist"
mkdir -p "$app/MacOS" "$app/Frameworks" "$app/Resources"

brew install mpv dylibbundler
cargo build --release --locked
cp target/release/meetube "$app/MacOS/"
cp LICENSE THIRD_PARTY.md assets/fonts/OFL.txt "$app/Resources/"

# libmpv, and all it needs that isn't the system's.
cp "$(brew --prefix mpv)/lib/libmpv.2.dylib" "$app/Frameworks/"
chmod u+w "$app/Frameworks/libmpv.2.dylib"
dylibbundler -of -b -x "$app/Frameworks/libmpv.2.dylib" -d "$app/Frameworks/" -p @loader_path/ < /dev/null
if otool -L "$app"/Frameworks/*.dylib | grep -E '^\s+(/opt/homebrew|/usr/local)'; then
    echo 'a library still points outside the app' >&2
    exit 1
fi

icons=$dist/icon.iconset
mkdir "$icons"
for s in 16 32 128 256 512; do
    sips -z $s $s assets/icon.png --out "$icons/icon_${s}x$s.png" > /dev/null
    sips -z $((s * 2)) $((s * 2)) assets/icon.png --out "$icons/icon_${s}x$s@2x.png" > /dev/null
done
iconutil -c icns "$icons" -o "$app/Resources/icon.icns"

cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>MeeTube</string>
<key>CFBundleIdentifier</key><string>io.github.yashoncode.meetube</string>
<key>CFBundleExecutable</key><string>meetube</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>$macos.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST

# Apple silicon runs nothing without at least this.
codesign --force --deep --sign - "$dist/image/MeeTube.app"
codesign --verify --deep "$dist/image/MeeTube.app"
ln -s /Applications "$dist/image/Applications"
# On GitHub's machines it is sometimes busy.
for i in 1 2 3 4 5; do
    hdiutil create -volname MeeTube -srcfolder "$dist/image" -ov -format UDZO "$dist/$name.dmg" && break
    [ "$i" = 5 ] && exit 1
    sleep 5
done
cd "$dist"
shasum -a 256 "$name.dmg" > "$name.dmg.sha256"
