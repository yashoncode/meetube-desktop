# Redesign: design and stage 1 plan

## Why
The user wants a cooler look, taking ideas (not code: it is GPL) from Mochy Desktop, and in time
every function of YouTube's desktop site, in the native app. Approved 2026-12-22 from the
prototype "MeeTube desktop redesign" (https://claude.ai/artifact/1aBvegBJfrKdifYjWyjWaK), except
its bottom player bar: the user then asked for the player and mini player to be like real YouTube
on desktop, so this document wins over the prototype there.

## Stages
1. The new look on everything the app does today (this document).
2. Sign in on Google's own page in a window of its own (see below); real Home, Subscriptions, history,
   Watch later and Liked; like, dislike and subscribe.
3. Chapters, queue, playlists and mixes, seek previews, transcript, picture in picture.
4. Search suggestions and filters, channel tabs, full comments (posting may need a web sign-in).
5. Shorts, live chat, notifications.
6. Downloads, media keys.
Uploads, Studio, memberships and purchases open in the browser.

## Approaches
1. **Rework `glass.rs` and the layout in `app.rs` in place (picked).** Same egui, same player,
   same data. Smallest change.
2. A new UI beside the old one behind a switch: two looks to keep working.
3. A web view for the UI: loses "no browser inside".

## Minimal pass (2026-12-22, wins over everything below it)
The user found the first build ugly and not minimal. So: no panels, outlines or dividers, the
page sits straight on a neutral window with at most 10% of the video's (or hovered card's) colour
at the top. No hero, Surprise me, Watch again, or theme button (Settings has it). The rail is
icons only until opened (then names and channels), always icons while watching. Cards: picture,
title, one quiet line; the menu's dots show on hover. Watch page: icon-only Share, Browser and
Watch later. Glass only on what floats: search, and two frosted pills of player controls.

## Sign in (2026-12-22)

- The web sign in, as MeeTube mobile does it, not the TV code. `meetube --sign-in` is a second process
  with a WebView2 window on Google's page, in a private session that is gone with the window. It hands
  youtube.com's cookies to the app over a pipe. The app never sees the password.
- The session is kept in `session` beside the settings, encrypted by Windows for this user (DPAPI),
  and is sent only to www.youtube.com. Streams, SponsorBlock and Return YouTube Dislike stay signed out.
- YouTube answers a dead session as if nobody asked to sign in, so `loggedOut` in the answer ends it.
- Signed out, Watch later and History are kept on this computer; signed in, the account's are shown.
- Windows only for now. Elsewhere the buttons that need an account are not there.

## Stage 1 design
Sizes in points. The prototype is the reference for anything not written here.

**Surfaces: MeeTube's liquid glass** (asked for 2026-12-22, replacing the prototype's flat
panels; values from MeeTube mobile). Behind everything, a soft wash of colour: the playing
video's own on the watch page, the hovered card's in lists, else the accent glowing in from two
corners; it eases from one to the next in about 0.4 s. Over it panels of smoky glass: see-through,
a sheen from the top, a hairline edge lit along the top. Radius 12, 8 apart, 8 from the window's
edge; search, buttons and chips are pills. Text keeps 4.5:1 over the brightest and darkest
picture (tested). Controls over a video are frosted: the video behind them really is blurred.
Menus and the mini player's caption float over the page and are nearly solid, as egui cannot
blur what is under them. Ink on the accent is #0C0B0E. Colours are in `glass::of`.

**Accent.** Follows the playing video by default: the most vivid colour of its (already
fetched) ambient image, lightened until #0C0B0E reads on it at 4.5:1. Settings keeps the seven
colours as the other choice. Grey videos, and nothing playing, use the picked colour.

**Type and icons.** Schibsted Grotesk (OFL, bundled) 400, 600 and 700, Segoe UI and Nirmala
behind it. Icons are MeeTube mobile's, as SVG in `assets/icons`, drawn tinted.

**Rail.** A panel, 216 wide or 64 collapsed; collapsed by default on the watch page, and the
toggle is remembered for each of the two. Heart logo and name, toggle; Home, Watch later,
History; "Channels you watch" from history (at most 8, newest first); Settings at the bottom.
Shorts, Subscriptions and You join when their stages land. No dead buttons.

**Top row** (44 high, above the page): Back, search (at most 560), theme.

**Home.** Hero 304 high: the picture on the right fading into the panel, a reason line, title 38,
channel and length, Play, Surprise me (rolls through the list, lands on one), 4 dots. Then
"Watch again" (4 newest from history), the topics in one frosted track, and the grid.
With no videos yet the hero is a plain panel the same height, so nothing jumps.

**Cards.** 16:9 picture radius 12, length badge; below, round channel avatar (the first letter
when there is none), title in two lines, channel, then views and age, and a menu: Watch later,
Open in browser, Copy link.

**Player, as on youtube.com.** Controls over the bottom of the video, shown while the pointer
moves over it or it is paused, gone 2.5 s after the pointer rests. A soft dark fade behind them,
and each group in its own frosted pill, as YouTube's newest player has. The seek bar runs the full width above the buttons, 12 in from each side: 4 thick, 6 on
hover, with a round handle on hover; played in the accent, read-ahead lighter, SponsorBlock
parts marked, a time tip under the pointer. Under it, left: play, next, volume (its slider opens
on hover), "1:23 / 4:56". Right: autoplay switch, captions, settings (quality, speed), mini
player, cinema, full screen. Click plays and pauses, double click is full screen. The same
controls in every size, full screen included.

**Mini player, as on youtube.com.** Leaving the watch page, or the mini player button or `I`,
keeps the video playing in a floating card in the bottom right corner, 20 from the edges: 16:9
picture 400 wide (320 when the window is under 1000), radius 12, title and channel under it.
With the pointer over the picture it dims and shows: expand top left, close top right, -10, play
or pause and next in the middle, the time bottom left. A thin seek bar runs along the picture's
bottom edge, always visible, thicker on hover, and can be dragged. A click on the picture's
empty part, expand, or `I` goes back to the watch page. The card can be dragged and settles in
the nearest corner, which is remembered. Close stops the video. `I` on the watch page goes back
to the page before it, or Home.

**Watch page.** The video flush with the panel's top; title 24; channel, views; likes joined,
Share, Browser, Watch later. Side panel 344 wide with Up next, Comments and About (the
description), each with its own scroll. Under 1100 wide the panel's content goes below the video.

**Cinema.** YouTube's theater view, as today: the video on a black band the full width of the
window, the rail hidden, title, side panel's content and the rest below.

**Other pages.** Search, Channel, Watch later, History and Settings in the new look. Settings
gains the colour choice; nothing else is dropped.

**Keys** all stay; `I` is new.

## Limits
- Settings, history and saved videos from the last build load unchanged.
- One new cargo feature (`egui_extras/svg`); no new crate named in Cargo.toml.
- Nothing idle repaints; the video is rendered once a frame, at the size shown.
- `cargo test` passes and the release build has no warnings.

## Review focus
- An old settings file: every value kept, the new fields at their defaults.
- The accent from a black, white or grey picture; from a missing one.
- A late reply for a video no longer playing never sets the accent.
- Going from the watch page to Home and back, full screen and back, cinema and back: the video
  never stops, stretches, or shows in two places.
- The mini player dragged, then the window made smaller: it stays inside the window.
- A drag of the mini player or its seek bar never counts as a click that opens the video.
- Dragging the seek bar on either player never pauses.
- A window 900 x 600: no controls overlap, everything reachable.
