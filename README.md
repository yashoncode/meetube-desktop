<h3><a href="https://github.com/yashoncode/meetube-desktop/releases"><img src=".github/assets/hero.webp" width="100%" alt="MeeTube Desktop. Just press play. Now on your PC. Windows, Linux and Mac."></a></h3>

<p align="center">YouTube on your computer, as a light native app. No ads.</p>

<p align="center"><a href="https://github.com/yashoncode/meetube-desktop/releases"><img src="https://img.shields.io/badge/Download-the%20beta-E50914?style=for-the-badge" height="44" alt="Download the beta"></a></p>

<p align="center">
<a href="https://github.com/yashoncode/meetube-desktop/releases"><img src="https://img.shields.io/badge/beta-0.2.5-8b5cf6?style=for-the-badge" height="22" alt="Beta 0.2.5"></a>
<a href="#which-file-do-i-pick"><img src="https://img.shields.io/badge/Windows%20%C2%B7%20Linux%20%C2%B7%20macOS-24292f?style=for-the-badge" height="22" alt="For Windows, Linux and macOS"></a>
<a href="https://ko-fi.com/yashwynth"><img src="https://img.shields.io/badge/Ko--fi-FF5E5B?style=for-the-badge&logo=kofi&logoColor=white" height="22" alt="Support on Ko-fi"></a>
<a href="https://buymeacoffee.com/yashwynth"><img src="https://img.shields.io/badge/Buy%20me%20a%20coffee-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=000000" height="22" alt="Buy me a coffee"></a>
<a href="https://boosty.to/yashwynth/"><img src="https://img.shields.io/badge/Boosty-F15F2C?style=for-the-badge&logo=boosty&logoColor=white" height="22" alt="Support on Boosty"></a>
</p>

<p align="center"><a href="https://github.com/yashoncode/meetube">Android phones</a> &nbsp;·&nbsp; <a href="https://github.com/yashoncode/meetube-tv">Android TV</a> &nbsp;·&nbsp; <a href="https://t.me/meetubecommunity">Telegram</a> &nbsp;·&nbsp; <a href="#every-feature">Every feature</a> &nbsp;·&nbsp; <a href="#support-meetube">Support</a></p>

<p><img src=".github/assets/watch.webp" width="100%" alt="No ads. Just the video. Sponsors skipped, dislikes back, up to 4K."></p>

<p><img src=".github/assets/browse.webp" width="100%" alt="Point at it. It plays. Rest on any video for a preview."></p>

<p><img src=".github/assets/swipe.webp" width="100%" alt="Shorts, made tall. The next one starts at once, and the glow follows the video."></p>

<p><img src=".github/assets/remote.webp" width="100%" alt="Your phone is the remote. Pick it on the phone, and it plays on the PC, like a TV."></p>

<h3 id="which-file-do-i-pick">Which file do I pick?</h3>

| Your computer | File |
|:--|:--|
| Windows 10 or 11, 64 bit | `MeeTube-…-windows-x64-setup.exe` |
| The same, without installing | `MeeTube-…-windows-x64.zip` |
| Linux, 64 bit (x86_64) | `MeeTube-…-linux-x86_64.tar.gz` |
| The same, in one file with libmpv inside | `MeeTube-…-linux-x86_64.AppImage` |
| Mac with Apple silicon (M1 or later), macOS 12 or later | `MeeTube-…-macos-arm64.dmg` |
| Mac with Intel, macOS 12 or later | `MeeTube-…-macos-x86_64.dmg` |

This is a beta. Linux and macOS are little tried, and **signing in doesn't work on macOS yet.**

<details>
<summary><b>How to install it</b></summary>
<br>

**Windows**

- The `setup.exe` installs for your user only and needs no admin.
- The `zip` needs no installing: unpack it anywhere and run `meetube.exe`.
- The files aren't signed, so Windows SmartScreen may ask first. `SHA256SUMS.txt` has their checksums.
- Signing in needs the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), which Windows 11 has.

**Linux**

- Unpack the `tar.gz` and run `meetube`.
- It needs the system's libmpv: `libmpv2` on Debian and Ubuntu. The `AppImage` has its own: allow it to run (`chmod +x`) and open it.
- Desktop media controls can show and control MeeTube and MeeTune through MPRIS on the session bus. With [playerctl](https://github.com/altdesktop/playerctl), try `playerctl -p meetube play-pause` or `playerctl -p meetube metadata`.
- Signing in needs WebKitGTK 4.1, which many systems have: `libwebkit2gtk-4.1-0` on Debian and Ubuntu, `webkit2gtk4.1` on Fedora, `webkit2gtk-4.1` on Arch. Keep `meetube-signin` next to `meetube`.
- Other scripts, like Malayalam or Japanese, are drawn with your system's fonts. If you see boxes, install the Noto fonts: `fonts-noto-core` and `fonts-noto-cjk` on Debian and Ubuntu.

**macOS**

- Open the `dmg` and drag MeeTube to Applications.
- It isn't signed by Apple: after the first try to open it, allow it in System Settings > Privacy & Security.

Playing video needs a graphics driver with OpenGL. The Linux and macOS files each have a `.sha256` beside them.

The app offers each new version, betas too. They are also on the releases page and on [Telegram](https://t.me/meetubecommunity).

</details>

<h3 id="phone-and-tv">On your phone and TV too</h3>

[MeeTube](https://github.com/yashoncode/meetube) for Android phones, [MeeTube TV](https://github.com/yashoncode/meetube-tv) for the couch.

**Use your phone as the remote:** on the PC, Settings > Phone > Link a phone. On the phone, Settings > Link with TV code.

<h3 id="meetube-tv"><a href="https://github.com/yashoncode/meetube-tv"><img src="https://raw.githubusercontent.com/yashoncode/meetube/HEAD/.github/assets/meetube/readme/tv.webp" width="100%" alt="Now on the big screen. MeeTube TV, for Android TV and Google TV. Same glass, made for the couch. Get MeeTube TV."></a></h3>

<h3 id="community"><a href="https://t.me/meetubecommunity"><img src="https://raw.githubusercontent.com/yashoncode/meetube/HEAD/.github/assets/meetube/readme/community.webp" width="100%" alt="Come say hi. Help, ideas and new releases first. Join us on Telegram."></a></h3>

<h3 id="every-feature">The details</h3>

<details>
<summary><b>Every feature</b></summary>
<br>

| | |
|:--|:--|
| Home | Watched lately, For you (what your recent videos suggest), and topic chips |
| Search | Suggestions, recent searches, voice (on Windows), filters; a pasted YouTube link opens its video, channel or playlist |
| Watch page | Up next, comments with replies, chapters, a transcript that follows the video, live chat to read |
| Ask about this video | Gemini answers questions about the video with your own free API key, and the times in its answers jump to that moment |
| Player | GPU decoding through libmpv: H.264, VP9 and AV1 up to 4K; chapters and previews on the seek bar, queue, speed, captions, loop, sleep timer, full screen, cinema mode; goes on where you left off |
| Mini player | Keeps playing in a corner while you browse, or in a small window on top of the others |
| Shorts, playlists, channels | Shorts in a standing player, or none at all (Settings, Playback, Hide Shorts); playlists with Play all and Shuffle, and any video, Short or song saved to yours; every channel tab, and channels pinned to the sidebar |
| MeeTune | YouTube Music in the same window: its Home, search, whole library, radio, a queue you can drag, comments and downloads. Lyrics in time, word by word where they exist, with a translation or Latin letters under them. MeeTube's own glass look, or one of 30 themes, or a theme file of yours. Crossfade, skipped silence, skipping what isn't music, a full screen and a mini player, ListenBrainz; a song goes on in a small pill when you switch back |
| Phone | Link MeeTube or YouTube on your phone with a code, send videos here and control them from there |
| Sound | Equalizer, headphone correction, volume boost, stable volume, spatial sound, balance, pitch, audio tracks, audio only, output device |
| Glow | The window takes the colours of the video under the pointer, and of the one playing |
| Downloads | Keep a video as an MP4 in the quality you pick, up to 8K, or only its sound as M4A or MP3 (64 to 320 kbps); it plays from the Downloads page without internet |
| Look | Light, dark, pure black or the system's theme; any accent, loading spinner, window icon, font, corners and card size; menus in liquid glass, frosted, tinted, see-through, solid or AMOLED, as transparent and soft as you like |
| Account (Windows) | Your Home, subscriptions with a row of the channels that posted last, playlists, likes, history and Watch later, once signed in; without, they stay on this computer |
| Languages | English and 17 more; follows your computer, or pick one in Settings |
| SponsorBlock | Skips sponsors, self promotion and subscribe reminders, marked on the seek bar |

`meetube <link>` opens that video, in the window already open if there is one.

</details>

<details>
<summary><b>Keyboard shortcuts</b></summary>
<br>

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
| Alt+Left, mouse back button | Back |
| Ctrl+K, F, P, F5 in MeeTune | List of commands, full screen, mini player, reload |
| Media keys (on Windows) | Play, pause, next, previous |

</details>

<details>
<summary><b>Privacy</b></summary>
<br>

There is no telemetry and no MeeTube server.

Sign in opens Google's own page in a separate window. The app never sees your password. It keeps the YouTube session, encrypted by Windows for your user (on Linux in files that only your user can read), and that window's browser, as Google lets only the browser that signed in renew the session. The app opens youtube.com in it now and then, unseen. Signing out removes both.

**On your computer**, in `%APPDATA%\meetube\data` (Linux: `~/.local/share/meetube`, macOS: `~/Library/Application Support/meetube`):

- `app.ron`: settings, history and Watch later (`app.ron.bak`: the same, as of the last start).
- `session` and `browser`: the YouTube session and the browser that renews it, while signed in.
- `player-….js`: YouTube's player script, made ready for videos played as your account.
- `gemini`: your Gemini API key, once you paste one, kept as the session is; `ask`: the chats you save.
- `screen`: what linked phones find this app by, once you link one.
- `meetube.log` and `meetube.old.log`: errors and which videos played, for this run and the one before. Links in it are cut to the site's name.

Uninstalling leaves that folder; delete it to remove everything.

**What goes to others**, who see your IP address as with any site:

- **YouTube (Google)**: searches, and the videos and channels you open. Holding the pointer on a video loads it ahead, and For you asks about the last four videos in your history. A linked phone reaches the app through YouTube's own service for TVs.
- **Microsoft**: what you say in voice search. Windows does the recognition, and with its online speech recognition the sound goes to Microsoft. It listens only from the microphone button until you stop speaking or cancel. MeeTube never records or keeps the sound.
- **Gemini** (Google): only once you paste your own API key, and only for a video you open Ask on: the key, your questions, and the video's title, description and transcript, or its link. Off with Settings, Playback, Ask button.
- **SponsorBlock** (sponsor.ajay.app): the id of each video you play. Off with Settings, Playback, Skip sponsors. Songs in MeeTune only while Skip what isn't music is on.
- **Return YouTube Dislike** (returnyoutubedislikeapi.com): the id of each video you play.
- **Lyrics**: the title, artist and length of a song when you open its lyrics, to Lastwave (clashgram.org). If it has none in time, also to LRCLIB (lrclib.net) and LyricsPlus (lyricsplus.binimum.org).
- **Google Translate** (translate.googleapis.com, clients5.google.com): the lyrics of a song, only while Translation or Latin letters is on.
- **ListenBrainz** (api.listenbrainz.org): the title, artist and link of the songs you play, only once you paste your own token in MeeTune's settings.
- **GitHub**: the app asks for its newest version when it starts (api.github.com). The list of headphones and the profile you pick, if you use Headphone correction (raw.githubusercontent.com).

</details>

<details>
<summary><b>Build it yourself</b></summary>
<br>

Written in Rust, 1.95 or newer.

```
git clone https://github.com/yashoncode/meetube-desktop
cd meetube-desktop
cargo test
cargo run -r
```

On Linux, install `libwebkit2gtk-4.1-dev` first and use `cargo build -r --workspace`, which makes the sign-in window too.

The player needs `libmpv-2.dll` next to `meetube.exe` (Linux: `libmpv.so.2` from the system), and that needs `vulkan-1.dll`, from the graphics driver or next to it. On Windows, `packaging/windows.ps1` gets pinned ones, builds everything and puts the zip in `target/dist`, with the installer too if Inno Setup 6 is there.

`MEETUBE_DATA=<file>` keeps the settings and history in another file, to try things out.

To release, set the version in `Cargo.toml`, add its part to the top of [CHANGELOG.md](CHANGELOG.md) (`## 0.1.6 Beta`), which becomes the title and notes of the release, and push the tag `v<version>`. GitHub then builds for Windows and Linux, each in a workflow of its own, and puts the downloads on the release: a beta before 1.0, out at once and offered by the app; after it a draft. The Mac's are built on Codemagic (`codemagic.yaml`), started by hand on `main` once the version is pushed, and added to the release after. A build can also be started by hand, or made here with `packaging/windows.ps1 -Installer`, `packaging/linux.sh` (then `packaging/appimage.sh`) or `packaging/macos.sh`. Once a draft is published, the app offers the new version to everyone who has an older one.

What comes next is in [PLAN.md](PLAN.md).

</details>

<details>
<summary><b>The people behind it</b></summary>
<br>

Created by [Yashwanth](https://github.com/yashoncode). The approach, and MeeTune's way to YouTube Music, follow [ytm-rs](https://github.com/grapedjuice/ytm-rs) by @grapedjuice. Video plays through [libmpv](https://mpv.io), which the Windows and macOS downloads and the AppImage include and which is GPL too. Headphone profiles come from [AutoEq](https://github.com/jaakkopasanen/AutoEq) by @jaakkopasanen. The rest is in [THIRD_PARTY.md](THIRD_PARTY.md).

</details>

<br>

<h3 id="support-meetube"><a href="https://buymeacoffee.com/yashwynth"><img src="https://raw.githubusercontent.com/yashoncode/meetube/HEAD/.github/assets/meetube/readme/support.webp" width="100%" alt="Skipped the ads? Buy me a coffee. No ads means no ad money. Your coffee keeps MeeTube going. QR code to the Buy Me a Coffee page."></a></h3>

<p align="center">
<a href="https://buymeacoffee.com/yashwynth"><img src="https://raw.githubusercontent.com/yashoncode/meetube/HEAD/.github/assets/meetube/readme/coffee.webp" height="52" alt="Buy me a coffee"></a>
<a href="https://ko-fi.com/yashwynth"><img src="https://raw.githubusercontent.com/yashoncode/meetube/HEAD/.github/assets/meetube/readme/tea.webp" height="52" alt="Buy me a tea on Ko-fi"></a>
</p>

<p align="center">No money? A star or a share helps just as much. Thank you.<br><sub>In India? UPI: <code>yashwynth@slc</code> or <a href="https://github.com/yashoncode/meetube/blob/HEAD/.github/assets/meetube/upi-qr.jpeg">scan the QR</a>.</sub><br><sub>In Russia? Use <a href="https://boosty.to/yashwynth/">Boosty</a>. Из России можно поддержать на <a href="https://boosty.to/yashwynth/">Boosty</a>.</sub></p>

<p align="center"><sub>Not affiliated with, or endorsed by, YouTube or Google. <a href="LICENSE">GPLv3</a> © 2026 yashoncode. <a href="THIRD_PARTY.md">Other notices</a>.</sub></p>
