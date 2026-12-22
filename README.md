# MeeTube Desktop

YouTube on your computer as a light native app, written in Rust. No ads, no browser inside.

MeeTube is not affiliated with, or endorsed by, YouTube or Google.

## Features

| | |
|:--|:--|
| Home | Watched lately, For you (what your recent videos suggest), and topic chips |
| Search | Suggestions, recent searches, voice, filters; a pasted YouTube link opens its video, channel or playlist |
| Watch page | Up next, comments with replies, chapters, a transcript that follows the video, live chat to read |
| Player | GPU decoding through libmpv: H.264, VP9 and AV1 up to 4K; chapters and previews on the seek bar, queue, speed, captions, loop, sleep timer, full screen, cinema mode; goes on where you left off |
| Mini player | Keeps playing in a corner while you browse, or in a small window on top of the others |
| Shorts, playlists, channels | Shorts in a standing player; playlists with Play all and Shuffle; every channel tab, and channels pinned to the sidebar |
| Sound | Equalizer, headphone correction, volume boost, stable volume, spatial sound, balance, pitch, audio tracks, audio only, output device |
| Glow | The window takes the colours of the video under the pointer, and of the one playing |
| Look | Light, dark, pure black or the system's theme; any accent, loading spinner, window icon, font, corners and card size |
| Account | Your Home, subscriptions, likes, history and Watch later, once signed in; without, they stay on this computer |
| SponsorBlock | Skips sponsors, self promotion and subscribe reminders, marked on the seek bar |

Sign in opens Google's own page in a separate window; the app never sees your password and keeps only the YouTube session, encrypted by Windows for your user.

## Keys

| | |
|:--|:--|
| Space or K | Play, pause |
| J, L | 10 s back, forward |
| Left, Right | 5 s back, forward |
| 0 to 9, Home, End | A tenth of the video, its start, its end |
| `,` and `.` | Frame by frame, when paused |
| `<` and `>` | Slower, faster |
| Up, Down, M | Volume, mute |
| C | Captions |
| Shift+N, Shift+P | Next, previous video |
| F, Esc | Full screen, and out of it |
| T | Cinema mode |
| I, P | Mini player, picture in picture |
| / | Search |
| ? | This list |
| Mouse back button | Back |

## Install

Windows 10 or 11, 64 bit. From the releases page, either

- `MeeTube-…-setup.exe`, which installs for your user only and needs no admin, or
- `MeeTube-…-x64.zip`: unpack it anywhere and run `meetube.exe`.

The files aren't signed, so Windows SmartScreen may ask first; `SHA256SUMS.txt` has their
checksums. Playing video needs a graphics driver with OpenGL and Vulkan. Signing in needs the
WebView2 Runtime, which Windows 11 has.

`meetube <link>` opens that video, in the window already open if there is one.

There are no Linux or macOS downloads yet.

## Privacy

There is no telemetry and no MeeTube server. On your computer, in `%APPDATA%\meetube\data`:

- `app.ron`: settings, history and Watch later (`app.ron.bak`: the same, as of the last start).
- `meetube.log` and `meetube.old.log`: errors and which videos played, for this run and the one
  before. Links in it are cut to the site's name.

Uninstalling leaves that folder; delete it to remove everything.

What goes to others, who see your IP address as with any site:

- **YouTube (Google)**: searches, and the videos and channels you open. Holding the pointer on a
  video loads it ahead, and For you asks about the last four videos in your history.
- **Microsoft**: what you say in voice search. Windows does the recognition, and with its online speech
  recognition the sound goes to Microsoft. It listens only from the microphone button until you stop
  speaking or cancel. MeeTube never records or keeps the sound.
- **SponsorBlock** (sponsor.ajay.app): the id of each video you play. Off with Settings, Skip sponsors.
- **GitHub** (raw.githubusercontent.com): the list of headphones and the profile you pick, if you use Headphone correction.
- **Return YouTube Dislike** (returnyoutubedislikeapi.com): the id of each video you play.

## Build

Rust 1.95 or newer.

```
cargo test
cargo run -r
```

The player needs `libmpv-2.dll` next to `meetube.exe` (Linux: `libmpv.so.2` from the system). On
Windows, `packaging/windows.ps1` gets a pinned one, builds everything and puts the zip in
`target/dist`, with the installer too if Inno Setup 6 is there.

`MEETUBE_DATA=<file>` keeps the settings and history in another file, to try things out.

To release, set the version in `Cargo.toml` and push the tag `v<version>`. GitHub then builds for
Windows, Linux and macOS, each in a workflow of its own, and puts the downloads on a draft release. A build
can also be started by hand, or made here with `packaging/windows.ps1 -Installer`, `packaging/linux.sh` or
`packaging/macos.sh`. Once the draft is published, the app offers the new version to everyone who
has an older one.

What comes next is in [PLAN.md](PLAN.md).

## License

Created by [Yashwanth](https://github.com/yashoncode).

[GPL 3](LICENSE). The downloads include [libmpv](https://mpv.io), which is GPL too: see [THIRD_PARTY.md](THIRD_PARTY.md).
The approach follows [ytm-rs](https://github.com/grapedjuice/ytm-rs).
