<div align="center">

# MeeTube Desktop Changelog

Every MeeTube Desktop release, newest first.

</div>

| Version | Released | Highlights |
| :-- | :-- | :-- |
| [**0.1.7** Beta](#017-beta) | 2026-12-23 | Video plays on PCs without Vulkan |
| [**0.1.6** Beta](#016-beta) | 2026-12-23 | Downloads, 17 more languages |
| [**0.1.5** Beta](#015-beta) | 2026-12-23 | Hello, desktop |

## 0.1.7 Beta

> **Video on PCs without Vulkan**<br>
> 📅 2026-12-23

### 🐛 Fixes

- **"libmpv-2.dll didn't load":** on Windows PCs without Vulkan, like older ones and virtual machines, no video played. MeeTube now brings the missing file itself, so there is nothing to install.

## 0.1.6 Beta

> **Downloads**<br>
> 📅 2026-12-23

### ✨ Highlights

- **Downloads:** keep a video as an MP4 in the quality you pick, up to 8K, or only its sound as M4A or MP3 (64 to 320 kbps). The new Downloads page plays them without internet.
- **17 more languages:** MeeTube follows your computer's language, or pick one in Settings, Language and text.
- **Settings in pages:** Appearance, Playback, Sound and the rest each have a page of their own, and scrolling them is smoother.

### 🐛 Fixes

- **Likes and comments:** their counts now come from YouTube, so they no longer go missing on some videos and Shorts. Where the uploader hides the likes, the button says Like.
- **No more boxes for letters:** on Linux and Mac, text in Malayalam, Hindi, Japanese, Arabic and other scripts is now drawn with your system's fonts. On Linux you may need the Noto fonts.
- **Staying signed in:** on Windows, MeeTube now renews your sign-in while it runs. It used to end after about an hour. Sign in once more after this update.

## 0.1.5 Beta

> **Hello, desktop**<br>
> 📅 2026-12-23 · the first beta

### ✨ Highlights

- **MeeTube on your computer:** a light native app for Windows, Linux and Mac, with no ads and the same glass look as on your phone.
- **Your phone is the remote:** link MeeTube or YouTube on your phone with a code in Settings > Phone, then send videos to the PC and control them from the phone, like a TV.
- **Preview on hover:** rest the pointer on a video and it plays right there.
- **Up to 4K:** H.264, VP9 and AV1 play on your graphics card, with chapters and previews on the seek bar.
- **Shorts in their own player:** the next one starts at once, and on Home they sit in one row under the first videos.
- **Live streams:** church services and live streams made for kids play too, with live chat to read.
- **Comments:** replies, and a menu to report one or open its channel. Signed in, you can dislike and reply.
- **Your account (Windows for now):** sign in for your own Home with its topics, subscriptions, likes, history and Watch later.
- **Skip the sponsors:** SponsorBlock skips sponsors, self promotion and subscribe reminders, and dislike counts are back.
- **Sound your way:** equalizer, headphone profiles, volume boost, stable volume and spatial sound.
- **Smooth scrolling:** it keeps your screen's own pace, 144 Hz and more.
- **Glow and looks:** the window takes the colours of the video. Light, dark or pure black, with any accent colour.
- Mini player, picture in picture and cinema mode.
- Queue, captions, transcript, playback speed and a sleep timer.
- Voice search on Windows.

### Good to know

- Linux and Mac are brand new and little tested.
- Signing in works only on Windows for now.
- The files aren't signed. Windows SmartScreen may ask first. On a Mac, try to open the app once, then allow it in System Settings > Privacy & Security.
- Linux needs the system's libmpv: `libmpv2` on Debian and Ubuntu.
- The app tells you when the next beta is out. On Windows it installs it too; on Linux and Mac it opens the download page.
