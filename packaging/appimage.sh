#!/usr/bin/env bash
# Makes one file of what linux.sh built, MeeTube-…-x86_64.AppImage in target/dist, with this system's libmpv
# and all it needs inside. The app takes the computer's own libmpv where there is one (src/mpv.rs). WebKitGTK,
# for signing in, stays the system's: it can't be moved.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(tr -d '\r' < Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
name=MeeTube-$version-linux-x86_64
dist=$PWD/target/dist
tools=$PWD/target/appimage
app=$tools/AppDir
mkdir -p "$tools"
rm -rf "$app"

get() { # the file's name, its SHA-256, its address
    echo "$2  $tools/$1" | sha256sum -c --status 2> /dev/null || curl -fsSL --retry 5 -o "$tools/$1" "$3"
    echo "$2  $tools/$1" | sha256sum -c -
    chmod +x "$tools/$1"
}
github=https://github.com
get linuxdeploy c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d $github/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage
get appimagetool ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 $github/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
get runtime 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d $github/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64

# These tools are AppImages too; GitHub's machines can't mount them.
export APPIMAGE_EXTRACT_AND_RUN=1
mpv=$(ldconfig -p | awk '$1 == "libmpv.so.2" && /x86-64/ && !n++ {print $NF}')
[ -n "$mpv" ] || { echo "libmpv.so.2 isn't installed" >&2; exit 1; }
# Its own strip and patchelf are too old for the libraries of newer systems: PATCHELF=/usr/bin/patchelf there
# (0.19; Ubuntu 24.04's 0.18 breaks libraries itself).
NO_STRIP=1 "$tools/linuxdeploy" --appdir "$app" --executable "$dist/$name/meetube" --library "$mpv" --desktop-file packaging/meetube.desktop --icon-file assets/icon.png --icon-filename meetube

# After linuxdeploy, which would add WebKitGTK without the programs it starts, and has made its copy of the app
# look for every library inside first.
mkdir -p "$app/usr/share/doc/meetube"
cp "$dist/$name/meetube" "$dist/$name/meetube-signin" "$app/usr/bin"
cp "$dist/$name"/{LICENSE,*.md,*.txt} "$app/usr/share/doc/meetube"

# The player has to load from inside.
python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$app/usr/lib/libmpv.so.2"

ARCH=x86_64 "$tools/appimagetool" --no-appstream --runtime-file "$tools/runtime" "$app" "$dist/$name.AppImage"
cd "$dist"
sha256sum "$name.AppImage" > "$name.AppImage.sha256"
