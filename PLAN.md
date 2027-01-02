# MeeTube Desktop: plan

MeeTube on Windows, macOS and Linux as one light native Rust app. egui draws every pixel, no
browser and no Electron, so it opens fast and stays small; libmpv plays the video on the GPU.

## Stack

| Layer | Choice | Why |
|:--|:--|:--|
| Window and UI | eframe / egui 0.37 (glow) | One immediate mode UI on all three desktops |
| Look | Liquid glass painted by egui | Translucent panels, a lit rim, soft shadows over a blurred backdrop |
| Fonts and icons | Schibsted Grotesk and SVG icons bundled; Segoe UI and Nirmala UI from the system behind them | Indian scripts render |
| Network | reqwest over HTTP/2 + tokio, InnerTube JSON | No scraping, no browser |
| Lists and pages | WEB client (`search`, `next`, `browse`) | Richest responses signed out |
| Streams | visionOS client `/player` | Plain URLs for every format up to 4K, no signature, no PO token |
| Streams, signed in | TV client `/player`, first | The account is no bot; no PO token, but the URLs' `n` takes YouTube's own script (`src/challenge.rs`) |
| Playback | libmpv, loaded at run time, drawing into a GL texture | GPU decoding, every codec, A/V sync, captions, speed |
| Thumbnails | egui_extras image loaders (http) | Built in |
| Settings, history, saved | eframe storage | Built in |

## What the probes found (2026-11-14)

- visionOS `/player` needs visitor data (`/youtubei/v1/visitor_id`); without it the answer is
  LOGIN_REQUIRED, "confirm you're not a bot".
- The TV client (TVHTML5 7.x) signed out: `/player` says UNPLAYABLE, Home is empty, search and
  `next` take as long as WEB's. It earns its place after sign in (M4), not before.
- Signed-out Home is empty on WEB and TV. Home is built from the app's own history instead:
  what each recent video suggests, taking turns, minus what was watched. Before there is any
  history, the topic chips show the most viewed videos of the week (search filter `CAMSAggD`).
- Some networks cut visionOS URLs off at 1 MiB; the HLS manifest from the same call still plays
  there, so that is the fallback.
- libmpv (shinchiro's Windows build) is 116 MB on disk (30 MB zipped). A build with only the
  decoders and protocols used here is about a fifth of that.

## Milestones

### M1. Core loop (done)
Window, search, Home, watch page, player, keys, history, `meetube <link>`.

### M2. Browse like YouTube
- Done: channel page (uploads), comments, likes and dislikes, share, open in browser, saved.
- Next: channel tabs (Shorts, Live, Playlists), comment replies, playlists and mixes with a
  queue, chapters on the seek bar, search filters, Shorts with wheel scrolling.

### M3. Player
- Done: libmpv with GPU decoding up to 4K (H.264, VP9, AV1), Opus, speed, captions,
  SponsorBlock, mini player, preload on hover, HLS fallback when the direct links fail or get cut off.
- Next: equalizer, volume up to 200%, DeArrow, synced lyrics, picture in picture
  as an always on top window, the trimmed libmpv build.

### M4. Account
- Sign in through a Google sign-in window (wry), cookies kept in the system keyring.
- Subscriptions, real Home recommendations, history, Watch later, liked videos, playlists; the
  TV client for these, as on the phone.
- Subscribe, like, save to playlist.

### M5. MeeTube look
- Done: liquid glass, light and dark themes, the heart icon.
- Next: YouTube mode, the accent picker, the full Settings of the phone app.

### M6. Desktop
- System media controls (souvlaki), taskbar buttons, tray, global media keys.
- Downloads up to 4K (video and audio fetched and muxed to MP4).
- Discord Rich Presence.
- Done: Windows installer and portable zip (`packaging/`), a draft release built by GitHub on a tag, one
  window, a log file.
- Next: self update, code signing, macOS dmg (its player can't draw yet: `gl_proc` in `mpv.rs` is
  EGL only), Linux tar.gz and deb.

## Layout

```
src/main.rs      window, icon, tokio runtime, the settings' backup
src/instance.rs  one window: a second start hands its link over
src/report.rs    log file, panics, message box
src/app.rs       pages and input; app/player.rs and app/watch.rs, the player and its page
src/glass.rs     the glass look: colours, panels, switches, fonts, icons
src/mpv.rs       libmpv loaded at run time, drawing into a texture
src/yt.rs        InnerTube, SponsorBlock, Return YouTube Dislike
```
