# Material glass: the desktop restyle

## Why
The first look (liquid glass over red, violet and blue blobs) reads busy. The user wants it
aesthetic, simple, minimal but unique: Material You shapes and tonal colour, one accent they
pick, and see-through surfaces. Approved from `mockup2.html` (2026-12-08). Plus a cinema mode
like YouTube's theater view.

## Goals
- One accent colour drives every highlight; the user picks it in Settings.
- Material 3 shapes: navigation rail with a pill indicator, a big search bar, filter chips,
  tonal and filled buttons, a connected Like and Dislike, an expressive seek bar, M3 switches
  and segmented buttons.
- Surfaces see-through over a backdrop: the accent glowing softly from two corners, and the
  colour of the video playing (watch page) or hovered (lists) rising behind everything.
- Cinema mode on the watch page.
- Right in both themes.

## Non-goals
- Real blur behind surfaces (egui can't cheaply): see-through and darkened instead.
- Watch progress bars on cards: history keeps no positions. Add when it does.
- Any change to playback, network, or what pages exist.

## Anti-goals
- Rainbow or several competing colours. Only the accent and the video's own colours.
- Anything slower: no per-frame work beyond what the page already paints.

## Approaches
1. **Restyle in place (picked).** The layout already has the mockup's skeleton (rail, top
   bar, chips, cards, action pills, floating player bar). Rework `glass.rs`'s colours and
   widgets and the few layout bits in `app.rs`. Smallest change, nothing to migrate.
2. A widget layer with M3 components as structs: more code for the same pixels.
3. Swap egui for a Material toolkit: no mature one for egui; a rewrite.

## The design
**Accent.** `Settings.accent: [u8; 3]`, default MeeTube red `#F21F2B`; seven swatches in
Settings > Appearance (red, violet, teal, orange, blue, green, pink). `glass.rs` keeps it in
one global (one window) that `Glass::of` reads. Derived tones: `container` (accent mixed into
the surface, ~30% dark / ~22% light) and `on_container` (accent lightened in dark, darkened
in light).

**Backdrop.** Base colour plus two soft accent glows (top left, bottom right). On the watch
page the playing video's ambient colours as now. On Home, Search and channel lists, the
hovered card's ambient colours fade in behind the page (the ambient fetch joins the 150 ms
hover prefetch) and fade out when the pointer leaves the cards.

**Rail.** Full height, flush left, see-through surface with a hairline on its right. At the
top an accent rounded-square tile with the heart (replaces the logo in the top bar). Home,
Saved, History: icon in a 56x32 pill (container colour when current, faint on hover), label
below. Settings at the bottom.

**Top bar.** Back, then the search bar (48 high, fully round, brighter surface, left
aligned, at most 560 wide), the theme button on the right.

**Chips.** Home's categories become M3 filter chips: 32 high, radius 8, outlined; the picked
one filled with the container colour and a check.

**Cards.** Thumb radius 14, the card lights up on hover (surface, radius 20), duration badge
radius 8. Up next rows the same way.

**Watch page actions.** Tonal buttons (container colour, 40 high, round): Browser, Share;
Like and Dislike as one connected pair; Save filled with the accent (tonal once saved).
Description and settings sections: see-through surface, outline, radius 20-24.

**Player.** One floating see-through bar over the bottom of the video, 56 high, round:
play/pause in an accent rounded square, next, volume, time; the seek bar fills the middle;
duration, captions, quality/speed, cinema, full screen. The seek bar is M3 expressive: a
thick track, played part in the accent, a small gap each side of a thin upright white
handle; read-ahead and SponsorBlock parts drawn on the track; time tip on hover.

**Cinema mode.** `Settings.cinema: bool`, toggled by the bar's cinema button and `T`. On:
the player spans the window under the top bar, edge to edge, no rounding, on black, at most
~78% of the window's height (letterboxed); the rail hides while on the watch page; title,
actions and description below in the content width, Up next below them (never the side
panel). Off: today's layout.

**Switches and segmented.** M3 switch (52x32 track, outlined when off; thumb grows and
shows a check when on). Segmented buttons outlined, the picked one in the container colour
with a check.

## Left to the builder
Exact alpha values, spacings and animation timings, tuned by eye in both themes.
