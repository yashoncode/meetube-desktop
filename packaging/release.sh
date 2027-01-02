#!/usr/bin/env bash
# Puts dist/* onto the release of a tag, "v0.1.6", which the first of the systems to get here makes: a beta,
# out at once, before 1.0; after it a draft. The title and notes are CHANGELOG.md's section of that version,
# under links to the files that are there. Run by the workflows, on GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
tag=$1
version=${tag#v}
repo=https://github.com/$GH_REPO

# "0.1.6 Beta", as headed in the changelog.
name=$(tr -d '\r' < CHANGELOG.md | awk -v v="$version" '$1 == "##" && $2 == v {sub(/^## +/, ""); print; exit}')
changes=$(tr -d '\r' < CHANGELOG.md | awk -v v="$version" '$1 == "##" {on = $2 == v; next} on')
[ -n "$name" ] && [ -n "${changes//[[:space:]]/}" ] || { echo "::error::CHANGELOG.md says nothing about $version"; exit 1; }

files() { gh release view "$tag" --json assets --jq '.assets[].name' | sort; }

row() { # what it is for, the link's text, the end of the file's name
  local file
  file=$(grep -E -- "-$3\$" <<< "$have" | head -n 1) || return 0
  echo "| $1 | [$2]($repo/releases/download/$tag/$file) |"
}

notes() {
  echo "### Download"
  echo
  echo "| Your computer | File |"
  echo "| :-- | :-- |"
  row "**Windows 10 or 11**" setup.exe 'windows-x64-setup\.exe'
  row "**Windows, without installing**" zip 'windows-x64\.zip'
  row "**Linux** (64-bit)" tar.gz 'linux-x86_64\.tar\.gz'
  row "**Linux, in one file**" AppImage 'linux-x86_64\.AppImage'
  row "**Mac** (M1 or later)" dmg 'macos[0-9.]*-arm64\.dmg'
  row "**Mac with Intel**" dmg 'macos[0-9.]*-x86_64\.dmg'
  printf '\n%s\n\n' "$changes"
  case "$tag" in v0.*)
    printf '### 🧪 Beta builds\n\nThis is a beta, so tell me what breaks: [open an issue](%s/issues) or write in [t.me/meetubecommunity](https://t.me/meetubecommunity).\n\n' "$repo" ;;
  esac
  cat <<'END'
### Thanks

Thank you to everyone using MeeTube, and to my Community members for every bug report and idea. MeeTube is also on [Android phones](https://github.com/yashoncode/meetube) and [TV](https://github.com/yashoncode/meetube-tv). I'd love your help to keep it going: send a fix, share it with a friend, or [buy me a coffee](https://buymeacoffee.com/yashwynth). Come say hi at [t.me/meetubecom](https://t.me/meetubecom).
END
}

case "$tag" in
  v0.*) kind=--latest ;;
  *) kind=--draft ;;
esac
# Another system's may have made it a moment ago.
have=
gh release view "$tag" > /dev/null 2>&1 || gh release create "$tag" $kind --verify-tag --title "MeeTube Desktop $name" --notes "$(notes)" || sleep 5
gh release upload "$tag" dist/* --clobber

# Again if another system's files came meanwhile: the last to write has seen them all.
while now=$(files); [ "$now" != "$have" ]; do
  have=$now
  gh release edit "$tag" --notes "$(notes)"
done
