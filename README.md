# MeeTube Desktop

YouTube on your computer as a light native app with a liquid glass look. No ads, no browser
inside, written in Rust.

## Features

| | |
|:--|:--|
| Home | For you (what your recent videos suggest), and topic chips with the week's most viewed |
| Search | Endless results; a pasted youtube.com or youtu.be link plays that video |
| Watch page | Up next, description, comments, likes and dislikes (Return YouTube Dislike), save, share, open in the browser |
| Player | Decoding on the GPU through libmpv: H.264, VP9 and AV1 up to 4K, quality, speed, captions, volume, full screen, autoplay |
| Mini player | Keeps playing in the corner while you browse |
| SponsorBlock | Skips sponsors, self promotion and subscribe reminders, marked on the seek bar |
| Channels | Banner, avatar, subscribers and every upload |
| Library | Saved videos and History, kept between runs |
| Look | Liquid glass over the video's own colours; light, dark or the system's theme |
| Speed | A video held under the pointer loads before the click, so it starts at once |

Keys: Space or K play and pause, J and L skip 10 s, arrows skip 5 s, F full screen, Esc leaves
it, M mutes, C captions, Shift+N next video, the mouse back button goes back.

## Run

The player needs `libmpv-2.dll` next to `meetube.exe` (the `mpv-dev-x86_64` archive of the
Windows mpv builds has it).

```
cargo run -r                     # opens Home
target/release/meetube <link>    # opens that video
```

## Build

Rust 1.85 or newer.

```
cargo build -r
cargo test
```

What comes next is in [PLAN.md](PLAN.md).

## License

MIT. The player is [libmpv](https://mpv.io) (GPL or LGPL), loaded at run time. The approach
follows [ytm-rs](https://github.com/grapedjuice/ytm-rs).
