#!/usr/bin/env bash
# Builds MeeTube for macOS into target/dist: MeeTube.app with libmpv in it, in a disk image. Not signed by
# Apple: the first start has to be allowed in System Settings.
# For this Mac's kind, or the one named: arm64 or x86_64. Apple silicon needs Rosetta to try the Intel one.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
arch=${1:-$(uname -m)}
# libmpv and all it needs, as the IINA player ships them: Homebrew has none for Intel any more. IINA keeps only
# the newest. When it has newer ones the sum is another: try the app with them, then put the new sum here.
case "$arch" in
    arm64) target=aarch64-apple-darwin sum=b7b76c4ad98cb57d232abb6c1abd4eb4bc6334b0ef9d85bceeb695e0b57971ce ;;
    x86_64) target=x86_64-apple-darwin sum=b36e1396d8a1a5e9a2d39caae846467cb944e8f302e3f4e042d6290fa6a1ea0d ;;
    *) echo "no such Mac: $arch" >&2; exit 1 ;;
esac
# What those libraries are made for.
export MACOSX_DEPLOYMENT_TARGET=12.0
name=MeeTube-$version-macos-$arch
dist=target/dist
app=$dist/image/MeeTube.app/Contents
rm -rf "$dist/image" "$dist/icon.iconset" "$dist/$name".*
mkdir -p "$app/MacOS" "$app/Frameworks" "$app/Resources"

libs=https://iina.io/dylibs/$arch
curl -fsS --retry 5 "$libs/filelist.txt" | tr -d '\r' | grep -E '^lib[A-Za-z0-9_.-]+\.dylib$' | sed "s|^|$libs/|" |
    (cd "$app/Frameworks" && xargs curl -fsS --retry 5 --remote-name-all)
got=$(cd "$app/Frameworks" && ls | LC_ALL=C sort | xargs cat | shasum -a 256 | cut -d' ' -f1)
if [ "$got" != "$sum" ]; then
    echo "IINA's libraries for $arch are not the ones tried: $got" >&2
    exit 1
fi
# They look for each other beside this one.
install_name_tool -add_rpath @loader_path/ "$app/Frameworks/libmpv.2.dylib"

rustup target add "$target"
cargo build --release --locked --target "$target"
cp "target/$target/release/meetube" "$app/MacOS/"
cp LICENSE THIRD_PARTY.md assets/fonts/OFL.txt "$app/Resources/"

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
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST

# Apple silicon runs nothing without at least this.
codesign --force --deep --sign - "$dist/image/MeeTube.app"
codesign --verify --deep "$dist/image/MeeTube.app"
# The player has to load from inside the app.
cc -arch "$arch" -x c -o "$dist/load" - <<'C'
#include <dlfcn.h>
#include <stdio.h>
int main(int n, char **a) {
    if (n == 2 && dlopen(a[1], RTLD_NOW)) return 0;
    fprintf(stderr, "%s\n", dlerror());
    return 1;
}
C
"$dist/load" "$PWD/$app/Frameworks/libmpv.2.dylib"
ln -s /Applications "$dist/image/Applications"
# On GitHub's machines it is sometimes busy.
for i in 1 2 3 4 5; do
    hdiutil create -volname MeeTube -srcfolder "$dist/image" -ov -format UDZO "$dist/$name.dmg" && break
    [ "$i" = 5 ] && exit 1
    sleep 5
done
cd "$dist"
shasum -a 256 "$name.dmg" > "$name.dmg.sha256"
