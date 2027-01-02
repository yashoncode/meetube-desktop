# Third party parts

MeeTube Desktop's own code is GPL 3 ([LICENSE](LICENSE)). What it ships with or is built from has its
own licences:

| Part | Licence | Where it is |
|:--|:--|:--|
| [libmpv](https://mpv.io) with FFmpeg, libass, libplacebo, x264, x265 and others inside | GPL (see below) | `libmpv-2.dll`, a file of its own in the Windows downloads, loaded at run time. Not in this repository. |
| [Vulkan loader](https://github.com/KhronosGroup/Vulkan-Loader), LunarG's build | Apache 2.0 and MIT | `vulkan-1.dll` in the Windows downloads, text in `licenses/vulkan-loader.txt`. Not in this repository. |
| [Schibsted Grotesk](https://github.com/schibsted/schibsted-grotesk) | SIL Open Font License 1.1, [text](assets/fonts/OFL.txt) | `assets/fonts`, inside the exe |
| egui's fallback fonts (Ubuntu Light, Noto Emoji, emoji-icon-font, Hack) | Ubuntu Font Licence 1.0, OFL 1.1, MIT, and Hack's own (MIT and Bitstream Vera) | In the `epaint_default_fonts` crate, inside the exe |
| Google's [Material Icons](https://github.com/google/material-design-icons) | Apache 2.0 | `bookmark`, `bookmark_fill`, `cc`, `cc_off`, `close`, `dislike`, `explore`, `fullscreen`, `fullscreen_exit`, `heart_line`, `library`, `like`, `lyrics`, `meetune`, `more`, `mute`, `queue`, `repeat`, `repeat_one`, `search`, `settings` and `volume` in `assets/icons`, inside the exe |
| The other icons | From the MeeTube phone app or drawn for this one. Where `home`, `home_fill` and `history` came from before that is not on record. | `assets/icons`, inside the exe |
| [MIT KEMAR HRTF measurements](https://sound.media.mit.edu/resources/KEMAR.html) (compact set) | © 1994 MIT Media Laboratory, Bill Gardner and Keith Martin; free to use with credit | `assets/kemar.txt`, derived from it for Spatial sound, inside the exe |
| [AutoEq](https://github.com/jaakkopasanen/AutoEq) headphone profiles | MIT | Not included: fetched when you pick your headphones |
| [Aeri](https://github.com/grapedjuice/aeri) | GPL 3 | MeeTune's 30 themes in `assets/themes` and what reads and draws them (`src/app/meetune_theme.rs`), inside the exe. Most are adapted from the [Better Lyrics](https://github.com/better-lyrics) theme store; each file names its source and who made it: a-dogann, adaliea, adidotzip, Al Farrizi, ankit008-mishra, boidushya, chengggit, decipher3114, drago-oo, MatiuxXcd, mukeenanyafiq, noah, notacoderlols, olafix52, semicolonhope, snw-mint, thejosuep, tposejank, WolftheE, Xtremerspro. |
| [Kawarp](https://github.com/better-lyrics/kawarp) | MIT, © 2026 Better Lyrics | The moving cover behind some of the themes, ported in `src/kawarp.rs`, inside the exe |
| [yt-dlp/ejs](https://github.com/yt-dlp/ejs) 0.9.0, with [meriyah](https://github.com/meriyah/meriyah) and [astring](https://github.com/davidbonnet/astring) inside | Unlicense, ISC and MIT | `assets/ejs`, inside the exe: reads YouTube's player script for `src/challenge.rs` |
| Rust crates (egui, reqwest, tokio, wry and what they use) | Mostly MIT, Apache 2.0 or both; a few BSD, ISC, Zlib, Boost, Unicode and CDLA Permissive | Inside the exe. `licenses/rust-crates.txt` in the Windows downloads names every crate, its licence and its source, with the licence text where the crate comes with one. |

Segoe UI, Nirmala UI and the other Windows fonts are read from the computer, not shipped.

## libmpv

The DLL is shinchiro's Windows build, `mpv-dev-x86_64-20261108-git-55d3feb45c.7z` from
[SourceForge](https://sourceforge.net/projects/mpv-player-windows/files/libmpv/), unchanged.
`packaging/windows.ps1` downloads it and checks its SHA-256.

mpv is GPL 2 or later, and this build has GPL parts such as x264 and x265 in it. The downloads
carry the GPL 3 text (`licenses/libmpv-GPL-3.0.txt`). MeeTube's own code is GPL 3 too,
so a download as a whole is passed on under the GPL 3.

Source: [mpv at 55d3feb45c](https://github.com/mpv-player/mpv/tree/55d3feb45c), and the
[build scripts](https://github.com/shinchiro/mpv-winbuild-cmake) that fetch and build everything
else in it. The DLL can be replaced with any other libmpv 2 build.

The macOS downloads have libmpv 0.42.0 with FFmpeg 9.0.2 and the other libraries it needs, each a file of its own
in `MeeTube.app/Contents/Frameworks`, as the [IINA](https://github.com/iina/iina) player shipped them at
`iina.io/dylibs`. `packaging/macos.sh` takes them from MeeTube 0.1.6 and checks its SHA-256. They are GPL too.
Source: [mpv 0.42.0](https://github.com/mpv-player/mpv/tree/v0.42.0), [FFmpeg](https://ffmpeg.org/download.html),
and IINA's repository for how they are built.

The Linux AppImage has Ubuntu 24.04's `libmpv2` package and the libraries it needs, unchanged but for where they look
for each other, each a file of its own in `usr/lib`. They are GPL too. `packaging/appimage.sh` puts them there. Source:
[mpv](https://packages.ubuntu.com/source/noble/mpv) and [FFmpeg](https://packages.ubuntu.com/source/noble/ffmpeg) in Ubuntu.

## Services

SponsorBlock's data is [CC BY-NC-SA 4.0](https://github.com/ajayyy/SponsorBlock/wiki/Database-and-API-License),
from [sponsor.ajay.app](https://sponsor.ajay.app). Dislike counts come from
[Return YouTube Dislike](https://returnyoutubedislike.com). MeeTune's lyrics come from
[Lastwave](https://clashgram.org), [LRCLIB](https://lrclib.net), LyricsPlus and YouTube Music.
