# Material glass Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Restyle the desktop app as Material glass (one user-picked accent, M3 shapes, see-through surfaces) and add cinema mode.

**Architecture:** Restyle in place. `src/glass.rs` owns colours, the accent and every widget; `src/app.rs` keeps its layout and swaps in the new widgets, plus the cinema layout of the watch page.

**Tech Stack:** Rust 2024, eframe/egui 0.37 (glow), Segoe UI and Segoe Fluent Icons from the system.

**Spec:** `docs/superpowers/specs/2026-12-08-material-glass-design.md`

## Global Constraints
- Default accent `#F21F2B`; swatches: red `#F21F2B`, violet `#7C4DFF`, teal `#00A6A6`, orange `#FF8A00`, blue `#2F7CF6`, green `#43A047`, pink `#E91E8C`.
- No real blur; no new dependencies; no new per-frame work beyond today's.
- Both themes right; nothing hard-coded white/black except over the video.
- `cargo test` passes and `cargo build --release` has no warnings after every task.

## Review Focus
- Settings saved by the previous build (no `accent`, no `cinema`) load with every other value kept. Test in Task 1.
- An accent too light or too dark still gives readable `on_container` text in both themes. Test in Task 1.
- Hover tint never shows for a card the pointer has left; a slow ambient reply for an old card is dropped. Checked in Task 2 by the id filter on `Msg::Ambient`.
- Cinema mode with the window narrower than 1100 or very short: the player stays 16:9 inside ~78% of the height. Checked by eye in Task 5.
- Pressing `T` while typing in search does nothing (keys already return on `egui_wants_keyboard_input`). Checked in Task 5.

---

### Task 1: The accent

**Files:** Modify `src/glass.rs`, `src/app.rs` (Settings, settings page, every `ACCENT` use)

**Interfaces:**
- Produces: `glass::set_accent([u8; 3])`, `glass::accent() -> Color32`, `glass::tones(accent: Color32, dark: bool) -> (Color32, Color32)` (container, on_container), fields `Glass.accent`, `Glass.container`, `Glass.on_container`, `glass::SWATCHES: [[u8; 3]; 7]`, `Settings.accent: [u8; 3]`.

- [ ] Step 1: tests in `glass.rs`: `tones_keep_text_readable` (for every swatch plus `[250,250,250]` and `[10,10,10]`, both themes: contrast of `on_container` against `container` composited on the theme base is at least 4.5); in `app.rs`: `old_settings_load` (`{"volume":40.0,"theme":2}` parses, volume 40, theme 2, accent `[0xF2,0x1F,0x2B]`, cinema false).
- [ ] Step 2: run `cargo test`: both fail to compile.
- [ ] Step 3: accent in a `static AtomicU32`; `Glass::of`/`glass::of` read it. Container: accent over the surface at 30% (dark) / 22% (light); on_container: accent mixed toward white (dark) or black (light) until contrast holds. Replace every `ACCENT` const use with `g.accent` (remove the const). Settings > Appearance gets an "Accent" row of seven 26-point round swatches, the picked one ringed in `g.text`; picking calls `set_accent`. Call `set_accent` at startup from loaded settings.
- [ ] Step 4: `cargo test`, `cargo build --release`: pass, no warnings.
- [ ] Step 5: commit.

### Task 2: Backdrop and hover tint

**Files:** Modify `src/glass.rs` (`backdrop`), `src/app.rs` (`hovering`, `Msg::Ambient` handling, `ui`)

**Interfaces:**
- Consumes: `Glass.accent`.
- Produces: `Glass::backdrop(&self, p, rect, ambient: Option<(TextureId, f32)>)`, the f32 being opacity 0..1.

- [ ] Step 1: backdrop = base + two accent blobs (top left 0.55, bottom right 0.45 of the larger side; strength 0.30 dark / 0.17 light); violet and blue go. Ambient image drawn over at its opacity times today's 0.42 / 0.38.
- [ ] Step 2: `hovering` spawns the ambient fetch with the prefetch (once per id, keyed in `fetching` as `a{id}`). `Msg::Ambient` kept when the id is playing or is the current hover. On list pages the tint's opacity is `ctx.animate_bool("hover-tint", hover is on a card and its ambient is here)` over 0.4 s; on the watch page 1.0.
- [ ] Step 3: `cargo build --release`, run, check both themes by eye; commit.

### Task 3: Rail, top bar, chips, cards, buttons

**Files:** Modify `src/glass.rs` (`chip`, `tonal`, `filled`, `connected`, `switch`, `segmented`, `card`), `src/app.rs` (`top_bar`, `rail`, `rail_item`, `home`, `card`, `thumb`, `related_list`, `details`, `section`, `library`)

**Interfaces:**
- Consumes: `Glass.container`, `Glass.on_container`, `Glass.accent`.
- Produces: `Glass::chip(ui, label, on) -> Response`, `Glass::tonal(ui, glyph: Option<&str>, label, on) -> Response`, `Glass::filled(ui, glyph: Option<&str>, label) -> Response`, `Glass::connected(ui, [(glyph, label, tip); 2]) -> [Response; 2]`.

- [ ] Step 1: rail full height, flush left, `g.fill` surface, 1-point hairline right; accent 40x40 radius-14 tile with the heart on top (clicks Home); destinations: 56x32 pill (container when current, faint on hover), icon in `on_container` when current, label under. Top bar loses the logo; search 48 high, radius 24, `g.hover` surface, left aligned, at most 560.
- [ ] Step 2: Home's `segmented` becomes a row of `chip`s (32 high, radius 8, 1-point outline; picked: container fill, check glyph `\u{E73E}`, semibold). `segmented` restyled M3 (outlined, picked container + check). `switch` M3 (52x32; off: outline track, 16-point thumb in `g.weak`; on: accent track, 24-point thumb with a check in accent).
- [ ] Step 3: cards: hover surface radius 20 (expand 8), thumb radius 14, badge radius 8. Up next rows the same, thumb radius 12. Watch actions: Browser, Share `tonal`; Like/Dislike `connected` (outer corners round, inner radius 6, 2-point gap); Save `filled` (accent, white text), `tonal` with the filled icon once saved. Description and settings sections: `g.fill` surface, 1-point outline, radius 20.
- [ ] Step 4: `cargo build --release`, run, check Home, Search, a channel, watch page, Saved, History and Settings in both themes; commit.

### Task 4: Player bar and seek bar

**Files:** Modify `src/app.rs` (`player_view` controls, `seek_bar`, `frost`, `volume_bar`, mini player)

**Interfaces:**
- Produces: `seek_bar(ui, pos, dur, buffered, segments, accent: Color32) -> Option<f64>` (same return as today).

- [ ] Step 1: test `seek_fraction_clamps` for the extracted pure `fn frac(t: f64, dur: f64) -> f32` (dur 0 gives 0; t past dur gives 1; negative gives 0). Run: fails, then extract and pass.
- [ ] Step 2: one bar, 56 high, radius 28, `FROST` fill, 14 in from the video's edges: play/pause in a 40x40 radius-14 accent square, next, volume (expanding as today), `pos` time; seek bar fills the middle; `dur`, captions (accent when on), quality/speed menu, cinema (`\u{E799}`, accent when on), full screen.
- [ ] Step 3: seek bar: track 12 high (16 while hovered or dragged); played part accent, rounded left; 4-point gap each side of a 4x(track+10) white handle; rest white at alpha 55, read-ahead at alpha 80; SponsorBlock parts green on the track; time tip kept. Mini player surface `g.hover`.
- [ ] Step 4: `cargo test`, `cargo build --release`, play a video, seek by click and drag; commit.

### Task 5: Cinema mode

**Files:** Modify `src/app.rs` (`Settings`, `keys`, `ui`, `watch_page`)

**Interfaces:**
- Consumes: the cinema button from Task 4 (`action = Some("cinema")`).
- Produces: `Settings.cinema: bool`.

- [ ] Step 1: `T` and the cinema button flip `settings.cinema`.
- [ ] Step 2: in `ui`, on a watch page with cinema on, skip the rail panel. In `watch_page`, cinema on: a black band the full central width (negative of the panel's side margins) holding the player letterboxed 16:9, height at most 78% of the window, radius 0; below, details and comments at most 1280 wide, centred; Up next under the details (never the side panel).
- [ ] Step 3: `cargo build --release`, run: toggle with T and the button, on a wide and a narrow window, both themes; commit.
