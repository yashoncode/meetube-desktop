//! The window: a glass top bar and side rail over a soft backdrop, the pages, the player and
//! the mini player that keeps playing while you browse.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::glow;
use egui::text::LayoutJob;
use egui::{Align, Align2, Color32, CursorIcon, FontId, Key, Layout, Rect, RichText, Sense, Ui, UiBuilder, pos2, vec2};

use crate::glass::{self, Glass, OVER_VIDEO, icon};
use crate::mpv;
use crate::yt::{self, Comment, Segment, Streams, THUMB_UV, Video, Watch, Yt};

const TOPICS: [&str; 8] = ["Music", "Gaming", "News", "Live", "Sports", "Podcasts", "Comedy", "Tech"];
const FOR_YOU: &str = "For you";
const CARD_MIN: f32 = 290.0;
const GAP: f32 = 18.0;
const HISTORY_MAX: usize = 300;
const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
/// Stream URLs last about six hours; a fetched set is used for less than that.
const STREAMS_FRESH: Duration = Duration::from_secs(4 * 3600);

#[derive(Clone, PartialEq)]
enum Page {
    Home,
    Search(String),
    Watch(Video),
    Channel { id: String, name: String },
    Saved,
    History,
    Settings,
}

enum Msg {
    List { key: u64, append: bool, page: anyhow::Result<yt::Page> },
    Channel { key: u64, channel: anyhow::Result<yt::Channel> },
    Watch(String, anyhow::Result<Watch>),
    Streams(String, anyhow::Result<Streams>),
    /// The HLS streams to go on from `f64` seconds with.
    Hls(String, f64, anyhow::Result<Streams>),
    Comments { id: String, append: bool, page: anyhow::Result<(Vec<Comment>, Option<String>)> },
    Segments(String, Vec<Segment>),
    Votes(String, (u64, u64)),
    Ambient(String, egui::ColorImage),
}

/// The list Home, Search or a channel shows, and where it got to.
#[derive(Default)]
struct List {
    key: u64,
    items: Vec<Video>,
    cont: Option<String>,
    /// The next page comes from `browse` (a channel), not `search`.
    browse: bool,
    loading: bool,
    error: Option<String>,
}

struct ChannelHead {
    title: String,
    avatar: String,
    banner: String,
    meta: String,
}

#[derive(Default)]
struct Comments {
    id: String,
    items: Vec<Comment>,
    cont: Option<String>,
    loading: bool,
}

/// The video playing (on the watch page, or in the mini player).
struct Now {
    video: Video,
    height: u32,
    segments: Vec<Segment>,
    skipped: HashSet<usize>,
    /// "Skipped sponsor", and when it was said.
    toast: Option<(String, f64)>,
    ended: bool,
    /// The decoder it got is in the log, once.
    logged: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    volume: f64,
    muted: bool,
    speed: f64,
    max_height: u32,
    autoplay: bool,
    sponsorblock: bool,
    captions: bool,
    /// 0 follows the system, 1 dark, 2 light.
    theme: usize,
    accent: [u8; 3],
    /// The watch page's player the full width of the window.
    cinema: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { volume: 100.0, muted: false, speed: 1.0, max_height: 1080, autoplay: true, sponsorblock: true, captions: false, theme: 0, accent: glass::DEFAULT_ACCENT, cinema: false }
    }
}

pub struct App {
    yt: Yt,
    ctx: egui::Context,
    gl: Option<Arc<glow::Context>>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pages: Vec<Page>,
    query: String,
    chip: String,
    list: List,
    list_page: Option<Page>,
    channel: Option<ChannelHead>,
    next_key: u64,
    /// What the watch page and the prefetch on hover fetched, by video.
    watches: HashMap<String, Result<Watch, String>>,
    streams: HashMap<String, (Instant, Result<Streams, String>)>,
    fetching: HashSet<String>,
    votes: HashMap<String, (u64, u64)>,
    comments: Comments,
    ambient: Option<(String, egui::TextureHandle)>,
    /// The hovered card's colours, apart from the playing video's so neither evicts the other.
    hover_ambient: Option<(String, egui::TextureHandle)>,
    /// The pointer was on a list's card last frame: the hover tint shows.
    card_hovered: bool,
    /// The card under the pointer, and since when: held a moment, its video is fetched.
    hover: Option<(String, f64)>,
    /// The page drawn last frame.
    shown: Option<Page>,
    player: Option<Result<mpv::Player, String>>,
    now: Option<Now>,
    fullscreen: bool,
    description_open: bool,
    pointer_moved: f64,
    history: Vec<Video>,
    saved: Vec<Video>,
    settings: Settings,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = cc.egui_ctx.clone();
        egui_extras::install_image_loaders(&ctx);
        glass::fonts(&ctx);
        let (tx, rx) = channel();
        let get = |key: &str| cc.storage.and_then(|s| s.get_string(key));
        let history: Vec<Video> = get("history").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let saved: Vec<Video> = get("saved").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let settings: Settings = get("settings").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let yt = Yt::new();
        tokio::spawn({
            let yt = yt.clone();
            async move { yt.warm().await }
        });
        let app = Self {
            yt,
            ctx,
            gl: cc.gl.clone(),
            tx,
            rx,
            // `meetube <link or id>` opens that video.
            pages: std::iter::once(Page::Home).chain(std::env::args().nth(1).and_then(|a| video_id(&a)).map(|id| Page::Watch(Video { id, ..Default::default() }))).collect(),
            query: String::new(),
            chip: if history.is_empty() { TOPICS[0] } else { FOR_YOU }.to_owned(),
            list: List::default(),
            list_page: None,
            channel: None,
            next_key: 0,
            watches: HashMap::new(),
            streams: HashMap::new(),
            fetching: HashSet::new(),
            votes: HashMap::new(),
            comments: Comments::default(),
            ambient: None,
            hover_ambient: None,
            card_hovered: false,
            hover: None,
            shown: None,
            player: None,
            now: None,
            fullscreen: false,
            description_open: false,
            pointer_moved: 0.0,
            history,
            saved,
            settings,
        };
        app.apply_theme();
        app
    }

    /// The theme and the accent, as Settings has them.
    fn apply_theme(&self) {
        glass::set_accent(self.settings.accent);
        glass::style(&self.ctx);
        self.ctx.set_theme(match self.settings.theme {
            1 => egui::ThemePreference::Dark,
            2 => egui::ThemePreference::Light,
            _ => egui::ThemePreference::System,
        });
    }

    fn page(&self) -> Page {
        self.pages.last().cloned().unwrap_or(Page::Home)
    }

    fn open(&mut self, page: Page) {
        if self.fullscreen {
            self.set_fullscreen(false);
        }
        if self.page() != page {
            self.pages.push(page);
        }
    }

    /// A top-level page from the rail: the stack starts again from Home.
    fn go(&mut self, page: Page) {
        self.pages.truncate(1);
        if page != Page::Home {
            self.pages.push(page);
        }
    }

    fn back(&mut self) {
        if self.fullscreen {
            self.set_fullscreen(false);
        } else if self.pages.len() > 1 {
            self.pages.pop();
        }
    }

    fn spawn(&self, fut: impl Future<Output = Msg> + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        tokio::spawn(async move {
            let _ = tx.send(fut.await);
            ctx.request_repaint();
        });
    }

    fn chips(&self) -> Vec<&'static str> {
        let mut c = TOPICS.to_vec();
        if !self.history.is_empty() {
            c.insert(0, FOR_YOU);
        }
        c
    }

    // ------------------------------------------------------------------ loading

    /// Loads Home's chip, the search or the channel, from the top.
    fn reload(&mut self) {
        self.next_key += 1;
        let key = self.next_key;
        self.list = List { key, loading: true, ..Default::default() };
        let yt = self.yt.clone();
        match self.page() {
            Page::Search(q) => self.spawn(async move { Msg::List { key, append: false, page: yt.search(&q, None, None).await } }),
            Page::Channel { id, .. } => {
                self.channel = None;
                self.list.browse = true;
                self.spawn(async move { Msg::Channel { key, channel: yt.channel(&id).await } });
            }
            Page::Home if self.chip == FOR_YOU => {
                let seeds: Vec<String> = self.history.iter().take(4).map(|v| v.id.clone()).collect();
                let seen: HashSet<String> = self.history.iter().map(|v| v.id.clone()).collect();
                self.spawn(async move {
                    let tasks: Vec<_> = seeds
                        .into_iter()
                        .map(|id| {
                            let yt = yt.clone();
                            tokio::spawn(async move { yt.related(&id).await })
                        })
                        .collect();
                    let mut lists = Vec::new();
                    for t in tasks {
                        if let Ok(Ok(l)) = t.await {
                            lists.push(l.into_iter());
                        }
                    }
                    // Taking turns between what each video suggests, nothing already watched.
                    let mut items: Vec<Video> = Vec::new();
                    while !lists.is_empty() {
                        lists.retain_mut(|l| match l.next() {
                            Some(v) => {
                                if !seen.contains(&v.id) && !items.iter().any(|o| o.id == v.id) {
                                    items.push(v);
                                }
                                true
                            }
                            None => false,
                        });
                    }
                    let page = if items.is_empty() { Err(anyhow::anyhow!("Nothing to suggest yet")) } else { Ok(yt::Page { items, cont: None }) };
                    Msg::List { key, append: false, page }
                });
            }
            Page::Home => {
                let topic = self.chip.clone();
                self.spawn(async move { Msg::List { key, append: false, page: yt.search(&topic, Some(yt::POPULAR_THIS_WEEK), None).await } });
            }
            _ => {}
        }
    }

    fn load_more(&mut self) {
        let Some(cont) = self.list.cont.take() else { return };
        self.list.loading = true;
        let (yt, key, browse) = (self.yt.clone(), self.list.key, self.list.browse);
        self.spawn(async move {
            let page = if browse { yt.browse_more(&cont).await } else { yt.search("", None, Some(&cont)).await };
            Msg::List { key, append: true, page }
        });
    }

    /// The watch page's details and streams for `id`, unless already here or on the way.
    fn fetch(&mut self, id: &str) {
        if !self.watches.contains_key(id) && self.fetching.insert(format!("w{id}")) {
            let (yt, id) = (self.yt.clone(), id.to_owned());
            self.spawn(async move { Msg::Watch(id.clone(), yt.watch(&id).await) });
        }
        let fresh = self.streams.get(id).is_some_and(|(at, s)| s.is_ok() && at.elapsed() < STREAMS_FRESH);
        if !fresh && self.fetching.insert(format!("s{id}")) {
            let (yt, id) = (self.yt.clone(), id.to_owned());
            self.spawn(async move { Msg::Streams(id.clone(), yt.streams(&id).await) });
        }
    }

    fn load_comments(&mut self, id: &str) {
        let first = self.comments.id != id;
        if first {
            self.comments = Comments { id: id.to_owned(), cont: self.watches.get(id).and_then(|w| w.as_ref().ok()).and_then(|w| w.comments.clone()), ..Default::default() };
        }
        let Some(token) = self.comments.cont.take() else { return };
        self.comments.loading = true;
        let (yt, id) = (self.yt.clone(), id.to_owned());
        self.spawn(async move { Msg::Comments { page: yt.comments(&token).await, id, append: !first } });
    }

    /// Plays `video` from `at`, once its streams are here.
    fn play(&mut self, video: &Video, at: f64) {
        let Some((_, Ok(streams))) = self.streams.get(&video.id) else { return };
        let Some(Ok(player)) = &mut self.player else { return };
        let Some(v) = streams.pick(self.settings.max_height) else { return };
        player.load(&v.url, &streams.audio_url, at);
        player.set_paused(false);
        if self.settings.captions
            && let Some(c) = pick_caption(streams)
        {
            player.add_subtitle(&c.url, &c.name);
        }
        let height = v.height;
        let same = self.now.as_ref().is_some_and(|n| n.video.id == video.id);
        if !same {
            let video = self.watches.get(&video.id).and_then(|w| w.as_ref().ok()).map_or_else(|| video.clone(), |w| filled(video, w));
            self.now = Some(Now { video: video.clone(), height, segments: Vec::new(), skipped: HashSet::new(), toast: None, ended: false, logged: false });
            self.remember(&video);
            let id = video.id.clone();
            if self.settings.sponsorblock {
                let (yt, id) = (self.yt.clone(), id.clone());
                self.spawn(async move { Msg::Segments(id.clone(), yt.segments(&id).await.unwrap_or_default()) });
            }
            if !self.votes.contains_key(&id) {
                let (yt, id) = (self.yt.clone(), id.clone());
                self.spawn(async move { Msg::Votes(id.clone(), yt.votes(&id).await.unwrap_or_default()) });
            }
            let http = self.yt.http.clone();
            self.spawn(async move {
                let img = ambient(&http, &id).await.unwrap_or_else(|_| egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]));
                Msg::Ambient(id, img)
            });
        } else if let Some(n) = &mut self.now {
            n.height = height;
            n.ended = false;
        }
    }

    fn remember(&mut self, v: &Video) {
        let v = self.watches.get(&v.id).and_then(|w| w.as_ref().ok()).map(|w| filled(v, w)).unwrap_or_else(|| v.clone());
        self.history.retain(|h| h.id != v.id);
        self.history.insert(0, v);
        self.history.truncate(HISTORY_MAX);
    }

    fn stop(&mut self) {
        if let Some(Ok(p)) = &mut self.player {
            p.stop();
        }
        self.now = None;
        self.ambient = None;
    }

    /// Results that came in, and the loads the page shown needs.
    fn pump(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::List { key, append, page } if key == self.list.key => {
                    self.list.loading = false;
                    match page {
                        Ok(p) => self.append(p, append),
                        Err(e) => self.list.error = Some(format!("{e:#}")),
                    }
                }
                Msg::Channel { key, channel } if key == self.list.key => {
                    self.list.loading = false;
                    match channel {
                        Ok(c) => {
                            self.channel = Some(ChannelHead { title: c.title, avatar: c.avatar, banner: c.banner, meta: c.meta.join("  ·  ") });
                            self.append(c.videos, false);
                        }
                        Err(e) => self.list.error = Some(format!("{e:#}")),
                    }
                }
                Msg::Watch(id, w) => {
                    self.fetching.remove(&format!("w{id}"));
                    if let Ok(w) = &w {
                        // A video opened from a link gets its title and channel for History.
                        if let Some(h) = self.history.iter_mut().find(|h| h.id == id && h.title.is_empty()) {
                            *h = filled(h, w);
                        }
                        if let Some(n) = self.now.as_mut().filter(|n| n.video.id == id && n.video.title.is_empty()) {
                            n.video = filled(&n.video, w);
                        }
                    }
                    self.watches.insert(id, w.map_err(|e| format!("{e:#}")));
                }
                Msg::Streams(id, s) => {
                    self.fetching.remove(&format!("s{id}"));
                    self.streams.insert(id, (Instant::now(), s.map_err(|e| format!("{e:#}"))));
                }
                Msg::Hls(id, at, s) => {
                    let video = self.now.as_ref().map(|n| n.video.clone()).filter(|v| v.id == id);
                    match s {
                        Ok(s) => {
                            self.streams.insert(id, (Instant::now(), Ok(s)));
                            if let Some(v) = video {
                                self.play(&v, at);
                            }
                        }
                        Err(e) => {
                            if let (Some(_), Some(Ok(p))) = (video, &mut self.player) {
                                p.error = Some(format!("The video couldn't play, nor its HLS stream ({e:#})"));
                            }
                        }
                    }
                }
                Msg::Comments { id, append, page } if id == self.comments.id => {
                    self.comments.loading = false;
                    if let Ok((items, cont)) = page {
                        if !append {
                            self.comments.items.clear();
                        }
                        self.comments.items.extend(items);
                        self.comments.cont = cont;
                    }
                }
                Msg::Segments(id, s) => {
                    if let Some(n) = self.now.as_mut().filter(|n| n.video.id == id) {
                        n.segments = s;
                    }
                }
                Msg::Votes(id, v) => {
                    self.votes.insert(id, v);
                }
                Msg::Ambient(id, img) => {
                    self.fetching.remove(&format!("a{id}"));
                    let tex = || self.ctx.load_texture("ambient", img.clone(), egui::TextureOptions::LINEAR);
                    if self.hover.as_ref().is_some_and(|(h, _)| *h == id) {
                        self.hover_ambient = Some((id.clone(), tex()));
                    }
                    if self.now.as_ref().is_some_and(|n| n.video.id == id) {
                        self.ambient = Some((id, tex()));
                    }
                }
                _ => {}
            }
        }
        // ponytail: caches grow with what was hovered and watched; cleared wholesale at 400.
        if self.watches.len() > 400 {
            self.watches.clear();
            self.streams.clear();
        }
        let page = self.page();
        // Thumbnails decoded for the page left behind are let go: memory stays flat however
        // long the browsing (coming back fetches them again, quickly).
        if self.shown.as_ref() != Some(&page) {
            if self.shown.is_some() {
                self.ctx.forget_all_images();
            }
            self.shown = Some(page.clone());
        }
        if matches!(page, Page::Home | Page::Search(_) | Page::Channel { .. }) && self.list_page.as_ref() != Some(&page) {
            self.list_page = Some(page.clone());
            self.reload();
        }
        if let Page::Watch(v) = &page {
            self.fetch(&v.id);
            let playing = self.now.as_ref().is_some_and(|n| n.video.id == v.id);
            if !playing && self.player.as_ref().is_some_and(|p| p.is_ok()) && matches!(self.streams.get(&v.id), Some((_, Ok(_)))) {
                let v = v.clone();
                self.description_open = false;
                self.play(&v, 0.0);
            }
        }
    }

    fn append(&mut self, p: yt::Page, append: bool) {
        if !append {
            self.list.items.clear();
        }
        for v in p.items {
            if !self.list.items.iter().any(|o| o.id == v.id) {
                self.list.items.push(v);
            }
        }
        self.list.cont = p.cont;
    }

    /// SponsorBlock's skips, and on to the next video at the end.
    fn follow_playback(&mut self) {
        let (Some(Ok(player)), Some(now)) = (&mut self.player, &mut self.now) else { return };
        player.poll();
        // The direct links failed: once per video, the same call's HLS takes over from there.
        if player.error.is_some()
            && let Some((_, Ok(s))) = self.streams.get_mut(&now.video.id)
            && let Some(url) = s.hls.take()
        {
            let (yt, id, at, captions) = (self.yt.clone(), now.video.id.clone(), player.last_position(), std::mem::take(&mut s.captions));
            // Kept set (so the cut isn't taken for the end) until the HLS load clears it.
            let why = player.error.replace("Trying another way to play it…".into());
            log::warn!("{id}: {}; trying HLS from {at:.0} s", why.unwrap_or_default());
            self.spawn(async move { Msg::Hls(id, at, yt.hls(&url, captions).await) });
            return;
        }
        let pos = player.position();
        if !now.logged && pos > 1.0 {
            now.logged = true;
            log::info!("{}: {}p, decoder {}", now.video.id, now.height, player.get_string("hwdec-current").unwrap_or_default());
        }
        if self.settings.sponsorblock
            && let Some((i, s)) = now.segments.iter().enumerate().find(|(i, s)| pos >= s.start && pos < s.end - 0.5 && !now.skipped.contains(i))
        {
            player.seek(s.end);
            now.toast = Some((format!("Skipped {}", s.category.replace("selfpromo", "self promotion")), self.ctx.input(|i| i.time)));
            now.skipped.insert(i);
        }
        if player.ended() && !now.ended {
            now.ended = true;
            let next = self.watches.get(&now.video.id).and_then(|w| w.as_ref().ok()).and_then(|w| w.related.first().cloned());
            if let (true, Some(next)) = (self.settings.autoplay, next) {
                if matches!(self.page(), Page::Watch(_)) {
                    self.pages.pop();
                }
                self.open(Page::Watch(next));
            }
        }
    }

    fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            self.back();
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        if pressed(Key::Escape) && self.fullscreen {
            self.set_fullscreen(false);
        }
        if self.now.is_none() {
            return;
        }
        if pressed(Key::F) {
            if !matches!(self.page(), Page::Watch(_)) {
                let v = self.now.as_ref().map(|n| n.video.clone()).unwrap_or_default();
                self.open(Page::Watch(v));
            }
            self.set_fullscreen(!self.fullscreen);
        }
        if pressed(Key::T) && matches!(self.page(), Page::Watch(_)) {
            self.settings.cinema = !self.settings.cinema;
        }
        if pressed(Key::M) {
            self.settings.muted = !self.settings.muted;
            self.apply_audio();
        }
        if ctx.input(|i| i.modifiers.shift && i.key_pressed(Key::N)) {
            self.next_video();
        }
        let Some(Ok(p)) = &self.player else { return };
        if pressed(Key::Space) || pressed(Key::K) {
            p.toggle();
        }
        for (k, by) in [(Key::ArrowLeft, -5.0), (Key::ArrowRight, 5.0), (Key::J, -10.0), (Key::L, 10.0)] {
            if pressed(k) {
                p.seek(p.position() + by);
            }
        }
    }

    fn next_video(&mut self) {
        let Some(now) = &self.now else { return };
        if let Some(next) = self.watches.get(&now.video.id).and_then(|w| w.as_ref().ok()).and_then(|w| w.related.first().cloned()) {
            if matches!(self.page(), Page::Watch(_)) {
                self.pages.pop();
            }
            self.open(Page::Watch(next));
        }
    }

    fn apply_audio(&self) {
        if let Some(Ok(p)) = &self.player {
            p.set("volume", &format!("{:.0}", self.settings.volume));
            p.set("mute", if self.settings.muted { "yes" } else { "no" });
            p.set("speed", &format!("{}", self.settings.speed));
        }
    }

    /// Another quality, from where the video is.
    fn set_height(&mut self, h: u32) {
        self.settings.max_height = h;
        let Some(now) = &self.now else { return };
        let (video, at) = (now.video.clone(), self.player.as_ref().and_then(|p| p.as_ref().ok()).map_or(0.0, |p| p.position()));
        let paused = self.player.as_ref().and_then(|p| p.as_ref().ok()).is_some_and(|p| p.paused());
        self.play(&video, at);
        if let Some(Ok(p)) = &self.player {
            p.set_paused(paused);
        }
    }

    fn toggle_captions(&mut self) {
        self.settings.captions = !self.settings.captions;
        let Some(now) = &self.now else { return };
        let Some(Ok(p)) = &self.player else { return };
        if !self.settings.captions {
            p.set("sid", "no");
        } else if let Some((_, Ok(s))) = self.streams.get(&now.video.id)
            && let Some(c) = pick_caption(s)
        {
            p.add_subtitle(&c.url, &c.name);
        }
    }

    // ------------------------------------------------------------------ chrome

    fn top_bar(&mut self, ui: &mut Ui) {
        let g = Glass::of(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if self.pages.len() > 1 && g.icon_button(ui, icon::BACK, 38.0, false).on_hover_text("Back").clicked() {
                self.back();
            }
            // Material's search bar: big, round, a brighter surface.
            let w = (ui.available_width() - 74.0).clamp(200.0, 560.0);
            let (rect, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
            ui.painter().rect_filled(rect, 24.0, g.hover);
            ui.painter().rect_stroke(rect, 24.0, egui::Stroke::new(1.0, g.outline()), egui::StrokeKind::Inside);
            ui.painter().text(pos2(rect.left() + 20.0, rect.center().y), Align2::LEFT_CENTER, icon::SEARCH, FontId::new(16.0, egui::FontFamily::Name("icons".into())), g.text);
            let edit = Rect::from_min_max(pos2(rect.left() + 50.0, rect.top() + 6.0), pos2(rect.right() - 18.0, rect.bottom() - 6.0));
            let r = ui.put(edit, egui::TextEdit::singleline(&mut self.query).hint_text("Search MeeTube").frame(egui::Frame::NONE).align(Align2::LEFT_CENTER).font(FontId::proportional(15.0)));
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.query.trim().is_empty() {
                // A pasted link plays that video; anything else is a search.
                let page = match video_id(&self.query).filter(|_| self.query.contains('/')) {
                    Some(id) => Page::Watch(Video { id, ..Default::default() }),
                    None => Page::Search(self.query.trim().to_owned()),
                };
                self.open(page);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dark = ui.visuals().dark_mode;
                if g.icon_button(ui, if dark { icon::SUN } else { icon::MOON }, 38.0, false).on_hover_text(if dark { "Light theme" } else { "Dark theme" }).clicked() {
                    self.settings.theme = if dark { 2 } else { 1 };
                    self.apply_theme();
                }
            });
        });
    }

    fn rail(&mut self, ui: &mut Ui) {
        let g = Glass::of(ui);
        let page = self.page();
        // Material's navigation rail: the full height, see-through, a hairline on its right.
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, g.fill);
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), egui::Stroke::new(1.0, g.outline()));
        // The heart on an accent tile, level with the search bar; it goes Home.
        let tile = Rect::from_center_size(pos2(rect.center().x, rect.top() + 38.0), vec2(40.0, 40.0));
        let resp = ui.interact(tile, ui.scope_id().with("logo"), Sense::click()).on_hover_text("Home").on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(tile, 14.0, g.accent);
        ui.painter().text(tile.center(), Align2::CENTER_CENTER, icon::HEART, FontId::new(18.0, egui::FontFamily::Name("icons".into())), glass::on_accent(g.accent));
        if resp.clicked() {
            self.go(Page::Home);
        }
        let items: [(&str, &str, &str, Page); 3] = [(icon::HOME, icon::HOME_FILL, "Home", Page::Home), (icon::SAVE, icon::SAVED, "Saved", Page::Saved), (icon::HISTORY, icon::HISTORY, "History", Page::History)];
        let h = 64.0;
        let mut y = tile.bottom() + 22.0;
        for (glyph, filled_glyph, label, target) in items {
            let on = page == target;
            if rail_item(ui, &g, Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), h)), if on { filled_glyph } else { glyph }, label, on).clicked() {
                self.go(target);
            }
            y += h;
        }
        let settings = Rect::from_min_size(pos2(rect.left(), rect.bottom() - h - 12.0), vec2(rect.width(), h));
        if rail_item(ui, &g, settings, icon::SETTINGS, "Settings", page == Page::Settings).clicked() {
            self.go(Page::Settings);
        }
    }

    // ------------------------------------------------------------------ pages

    fn home(&mut self, ui: &mut Ui) {
        let g = Glass::of(ui);
        let chips = self.chips();
        let picked = chips.iter().position(|c| *c == self.chip).unwrap_or(0);
        egui::ScrollArea::horizontal().id_salt("chips").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, c) in chips.iter().enumerate() {
                    if g.chip(ui, c, i == picked).clicked() && i != picked {
                        self.chip = (*c).to_owned();
                        self.reload();
                    }
                }
            });
        });
        ui.add_space(14.0);
        self.list_view(ui, None);
    }

    fn list_view(&mut self, ui: &mut Ui, header: Option<&dyn Fn(&mut Ui)>) {
        let mut picked = None;
        let now = ui.input(|i| i.time);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if let Some(h) = header {
                h(ui);
            }
            let (p, hovered) = grid(ui, &self.list.items);
            picked = p;
            self.card_hovered = hovered.is_some();
            self.hovering(hovered, now);
            if let Some(e) = &self.list.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
                if ui.button("Try again").clicked() {
                    self.list_page = None;
                }
            } else if self.list.loading || self.list.cont.is_some() {
                let r = ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(28.0).color(glass::accent()))).inner;
                if !self.list.loading && ui.is_rect_visible(r.rect) {
                    self.load_more();
                }
                ui.add_space(24.0);
            } else if self.list.items.is_empty() {
                ui.weak("Nothing here.");
            }
        });
        if let Some(v) = picked {
            self.open(Page::Watch(v));
        }
    }

    fn library(&mut self, ui: &mut Ui, saved: bool) {
        ui.horizontal(|ui| {
            ui.heading(if saved { "Saved" } else { "History" });
            let list = if saved { &mut self.saved } else { &mut self.history };
            if !list.is_empty() && Glass::of(ui).tonal(ui, None, "Clear all").clicked() {
                list.clear();
            }
        });
        ui.add_space(14.0);
        let now = ui.input(|i| i.time);
        let mut picked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let items = if saved { &self.saved } else { &self.history };
            let (p, hovered) = grid(ui, items);
            let empty = items.is_empty();
            picked = p;
            self.hovering(hovered, now);
            if empty {
                ui.weak(if saved { "Videos you save show up here (the star on a video)." } else { "Videos you watch show up here." });
            }
        });
        if let Some(v) = picked {
            self.open(Page::Watch(v));
        }
    }

    fn channel_page(&mut self, ui: &mut Ui, name: &str) {
        let head = self.channel.as_ref().map(|c| (c.title.clone(), c.avatar.clone(), c.banner.clone(), c.meta.clone()));
        let name = name.to_owned();
        let header = move |ui: &mut Ui| {
            let g = Glass::of(ui);
            let Some((title, avatar, banner, meta)) = &head else {
                ui.heading(&name);
                ui.add_space(12.0);
                return;
            };
            if !banner.is_empty() {
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(vec2(w, (w / 6.2).max(90.0)), Sense::hover());
                egui::Image::new(banner).corner_radius(22).paint_at(ui, rect);
                g.rim(ui.painter(), rect, 22.0);
                ui.add_space(16.0);
            }
            ui.horizontal(|ui| {
                if !avatar.is_empty() {
                    ui.add(egui::Image::new(avatar).fit_to_exact_size(vec2(76.0, 76.0)).corner_radius(38));
                }
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(title).font(glass::semibold(26.0)).color(g.text));
                    ui.label(RichText::new(meta).color(g.weak));
                });
            });
            ui.add_space(22.0);
        };
        self.list_view(ui, Some(&header));
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        let g = Glass::of(ui);
        ui.heading("Settings");
        ui.add_space(14.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(720.0);
            let row = |ui: &mut Ui, title: &str, sub: &str, add: &mut dyn FnMut(&mut Ui)| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).color(g.text).size(15.0));
                        if !sub.is_empty() {
                            ui.label(RichText::new(sub).color(g.weak).size(12.5));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| add(ui));
                });
                ui.add_space(10.0);
            };
            section(ui, &g, "Appearance", |ui| {
                row(ui, "Theme", "", &mut |ui| {
                    if let Some(t) = g.segmented(ui, &["Light", "Dark", "System"], [2, 1, 0][self.settings.theme.min(2)]) {
                        self.settings.theme = [2, 1, 0][t];
                        self.apply_theme();
                    }
                });
                row(ui, "Accent", "The colour of everything picked, playing or on", &mut |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    // Right to left: reversed, so the swatches read in order.
                    for rgb in glass::SWATCHES.iter().rev() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                        ui.painter().circle_filled(rect.center(), 13.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                        if self.settings.accent == *rgb {
                            ui.painter().circle_stroke(rect.center(), 16.0, egui::Stroke::new(2.0, g.text));
                        }
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            self.settings.accent = *rgb;
                            self.apply_theme();
                        }
                    }
                });
            });
            section(ui, &g, "Playback", |ui| {
                row(ui, "Preferred quality", "The tallest picture at most this; less if the video has no such", &mut |ui| {
                    egui::ComboBox::from_id_salt("pref-quality").selected_text(format!("{}p", self.settings.max_height)).width(96.0).show_ui(ui, |ui| {
                        for h in [2160, 1440, 1080, 720, 480, 360] {
                            ui.selectable_value(&mut self.settings.max_height, h, format!("{h}p"));
                        }
                    });
                });
                row(ui, "Autoplay", "The next video plays when one ends", &mut |ui| {
                    g.switch(ui, &mut self.settings.autoplay);
                });
                row(ui, "Captions", "On for every video that has them", &mut |ui| {
                    g.switch(ui, &mut self.settings.captions);
                });
            });
            section(ui, &g, "SponsorBlock", |ui| {
                row(ui, "Skip sponsors", "Sponsors, self promotion and subscribe reminders, from sponsor.ajay.app", &mut |ui| {
                    g.switch(ui, &mut self.settings.sponsorblock);
                });
            });
            let hw = self.player.as_ref().and_then(|p| p.as_ref().ok()).and_then(|p| p.get_string("hwdec-current")).filter(|s| !s.is_empty() && s != "no");
            section(ui, &g, "About", |ui| {
                ui.label(RichText::new(format!("MeeTube Desktop {}", env!("CARGO_PKG_VERSION"))).color(g.text));
                let player = match (&self.player, hw) {
                    (Some(Ok(_)), Some(hw)) => format!("Player: libmpv, decoding on the GPU ({hw})"),
                    (Some(Ok(_)), None) => "Player: libmpv".to_owned(),
                    (Some(Err(e)), _) => format!("Player: {e}"),
                    (None, _) => "Player: starts with the first video".to_owned(),
                };
                ui.label(RichText::new(player).color(g.weak));
            });
        });
    }

    fn watch_page(&mut self, ui: &mut Ui, video: &Video) {
        let wide = ui.available_width() > 1100.0;
        let window_h = ui.ctx().content_rect().height();
        let watch = self.watches.get(&video.id).map(|w| w.as_ref().map(|w| w.related.clone()).map_err(Clone::clone));
        let related = match &watch {
            Some(Ok(r)) => r.as_slice(),
            _ => &[],
        };
        let mut picked = None;
        let now = ui.input(|i| i.time);
        if self.settings.cinema {
            // The video on a black band the full width, letterboxed; under it the page, centred.
            egui::ScrollArea::vertical().id_salt("watch").auto_shrink(false).show(ui, |ui| {
                let w = ui.available_width();
                let h = (w * 9.0 / 16.0).min(window_h * 0.78);
                let (band, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                ui.painter().rect_filled(band, 0.0, Color32::BLACK);
                self.player_view(ui, Rect::from_center_size(band.center(), vec2((h * 16.0 / 9.0).min(w), h)), 0.0);
                ui.add_space(16.0);
                let col = (w - 44.0).min(1280.0);
                let beside = col > 1000.0;
                ui.horizontal_top(|ui| {
                    ui.add_space((w - col) / 2.0);
                    let main = if beside { col - 412.0 } else { col };
                    ui.allocate_ui_with_layout(vec2(main, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(main);
                        picked = self.details(ui, video);
                        if !beside {
                            ui.add_space(18.0);
                            picked = picked.take().or(self.up_next(ui, related, now));
                        }
                        ui.add_space(18.0);
                        self.comments_view(ui, &video.id);
                    });
                    if beside {
                        ui.add_space(14.0);
                        ui.allocate_ui_with_layout(vec2(390.0, 0.0), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(390.0);
                            picked = picked.take().or(self.up_next(ui, related, now));
                        });
                    }
                });
            });
        } else {
            if wide {
                egui::Panel::right("related").resizable(false).show_separator_line(false).exact_size(390.0).frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 22, ..Default::default() })).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("related").auto_shrink(false).show(ui, |ui| picked = self.up_next(ui, related, now));
                });
            }
            egui::ScrollArea::vertical().id_salt("watch").auto_shrink(false).show(ui, |ui| {
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(vec2(w, (w * 9.0 / 16.0).min(window_h * 0.74)), Sense::hover());
                self.player_view(ui, rect, 22.0);
                ui.add_space(16.0);
                if let Some(v) = self.details(ui, video) {
                    picked = Some(v);
                }
                if !wide {
                    ui.add_space(18.0);
                    picked = picked.take().or(self.up_next(ui, related, now));
                }
                ui.add_space(18.0);
                self.comments_view(ui, &video.id);
            });
        }
        if let Some(v) = picked {
            self.open(Page::Watch(v));
        }
    }

    /// "Up next" and its list. The video picked.
    fn up_next(&mut self, ui: &mut Ui, related: &[Video], now: f64) -> Option<Video> {
        if related.is_empty() {
            return None;
        }
        ui.label(RichText::new("Up next").font(glass::semibold(17.0)).color(Glass::of(ui).text));
        ui.add_space(8.0);
        let (picked, hovered) = related_list(ui, related);
        self.hovering(hovered, now);
        picked
    }

    /// Title, channel, actions and description. A video picked (none here, but a channel opens).
    fn details(&mut self, ui: &mut Ui, video: &Video) -> Option<Video> {
        let g = Glass::of(ui);
        let w = match self.watches.get(&video.id) {
            Some(Ok(w)) => w,
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return None;
            }
            None => {
                ui.label(RichText::new(&video.title).font(glass::semibold(21.0)).color(g.text));
                ui.add(egui::Spinner::new().color(g.accent));
                return None;
            }
        };
        let (title, channel, channel_id, avatar, subs) = (w.title.clone(), w.channel.clone(), w.channel_id.clone(), w.avatar.clone(), w.subs.clone());
        let (views, date, description) = (w.views.clone(), w.date.clone(), w.description.clone());
        let full = filled(video, w);
        ui.label(RichText::new(&title).font(glass::semibold(21.0)).color(g.text));
        ui.add_space(10.0);
        let mut open_channel = false;
        ui.horizontal(|ui| {
            let r = ui
                .scope_builder(UiBuilder::new().sense(Sense::click()), |ui| {
                    ui.horizontal(|ui| {
                        if !avatar.is_empty() {
                            ui.add(egui::Image::new(&avatar).fit_to_exact_size(vec2(42.0, 42.0)).corner_radius(21));
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&channel).font(glass::semibold(15.5)).color(g.text));
                            ui.label(RichText::new(&subs).color(g.weak).size(12.5));
                        });
                    });
                })
                .response
                .on_hover_cursor(CursorIcon::PointingHand);
            open_channel = r.clicked() && !channel_id.is_empty();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let url = format!("https://www.youtube.com/watch?v={}", video.id);
                if g.tonal(ui, Some(icon::GLOBE), "Browser").on_hover_text("Open on youtube.com").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
                }
                if g.tonal(ui, Some(icon::SHARE), "Share").on_hover_text("Copy the link").clicked() {
                    ui.ctx().copy_text(url);
                }
                let saved = self.saved.iter().any(|s| s.id == video.id);
                let save = if saved { g.tonal(ui, Some(icon::SAVED), "Saved") } else { g.filled(ui, Some(icon::SAVE), "Save") };
                if save.clicked() {
                    if saved {
                        self.saved.retain(|s| s.id != video.id);
                    } else {
                        self.saved.insert(0, full.clone());
                    }
                }
                if let Some((likes, dislikes)) = self.votes.get(&video.id) {
                    g.connected(ui, [(icon::LIKE, &short(*likes), "Likes"), (icon::DISLIKE, &short(*dislikes), "Dislikes (Return YouTube Dislike)")]);
                }
            });
        });
        if open_channel {
            self.open(Page::Channel { id: channel_id, name: channel });
        }
        ui.add_space(12.0);
        let open = self.description_open;
        let r = g
            .card(ui, 20, 16, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("{views}  ·  {date}")).font(glass::semibold(14.0)).color(g.text));
                let mut job = LayoutJob::simple(description, FontId::proportional(14.0), g.text, ui.available_width());
                if !open {
                    job.wrap.max_rows = 3;
                }
                ui.label(job);
                ui.label(RichText::new(if open { "Show less" } else { "...more" }).color(g.weak));
            })
            .response
            .interact(Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if r.clicked() {
            self.description_open = !open;
        }
        None
    }

    fn comments_view(&mut self, ui: &mut Ui, id: &str) {
        let g = Glass::of(ui);
        let Some(Ok(w)) = self.watches.get(id) else { return };
        if w.comments.is_none() {
            return;
        }
        let count = w.comment_count.clone();
        ui.horizontal(|ui| {
            ui.label(glass::icon(icon::COMMENT, 17.0).color(g.text));
            ui.label(RichText::new(format!("Comments  {count}")).font(glass::semibold(17.0)).color(g.text));
        });
        ui.add_space(10.0);
        let mine = self.comments.id == id;
        if mine {
            for c in &self.comments.items {
                ui.horizontal_top(|ui| {
                    ui.add(egui::Image::new(&c.avatar).fit_to_exact_size(vec2(36.0, 36.0)).corner_radius(18));
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&c.author).font(glass::semibold(13.5)).color(g.text));
                            ui.label(RichText::new(&c.time).color(g.weak).size(12.5));
                        });
                        ui.label(RichText::new(&c.text).color(g.text));
                        let mut meta = format!("{}  {}", icon::LIKE, c.likes);
                        if !c.replies.is_empty() && c.replies != "0" {
                            meta += &format!("      {} replies", c.replies);
                        }
                        ui.label(RichText::new(meta).color(g.weak).size(12.5).family(egui::FontFamily::Name("icons".into())));
                    });
                });
                ui.add_space(12.0);
            }
        }
        // The comments load when this is scrolled to, and page on from there.
        if !mine || self.comments.loading || self.comments.cont.is_some() {
            let r = ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(24.0).color(glass::accent()))).inner;
            if ui.is_rect_visible(r.rect) && !(mine && self.comments.loading) {
                self.load_comments(id);
            }
        }
        ui.add_space(30.0);
    }

    /// The video, letterboxed by mpv, with its controls in a glass capsule over the bottom.
    fn player_view(&mut self, ui: &mut Ui, rect: Rect, radius: f32) {
        let resp = ui.interact(rect, ui.scope_id().with("player"), Sense::click());
        let now = ui.input(|i| i.time);
        if resp.contains_pointer() && ui.input(|i| i.pointer.is_moving()) {
            self.pointer_moved = now;
        }
        let g = Glass::of(ui);
        if radius > 0.0 {
            ui.painter().add(egui::Shadow { offset: [0, 14], blur: 40, spread: 0, color: g.shadow.gamma_multiply(1.6) }.as_shape(rect, radius as u8));
        }
        ui.painter().rect_filled(rect, radius, Color32::BLACK);
        let ppp = ui.ctx().pixels_per_point();
        if let Some(Err(e)) = &self.player {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, e, FontId::proportional(15.0), Color32::WHITE);
            return;
        }
        if resp.double_clicked() && self.now.is_some() {
            self.set_fullscreen(!self.fullscreen);
        }
        let (gl, settings) = (self.gl.clone(), &self.settings);
        let Some(Ok(player)) = &mut self.player else { return };
        let playing_here = self.now.is_some();
        if let (Some(gl), true) = (&gl, playing_here) {
            let size = [(rect.width() * ppp).round() as i32, (rect.height() * ppp).round() as i32];
            if let Some(tex) = player.render(gl, size) {
                egui::Image::new((tex, rect.size())).corner_radius(radius).paint_at(ui, rect);
            }
        }
        let error = player.error.clone();
        let loading = playing_here && player.loading() && error.is_none();
        let stream_error = match self.pages.last() {
            Some(Page::Watch(v)) => match self.streams.get(&v.id) {
                Some((_, Err(e))) => Some(e.clone()),
                _ => None,
            },
            _ => None,
        };
        if let Some(e) = error.or(stream_error) {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, e, FontId::proportional(15.0), Color32::WHITE);
        } else if loading || !playing_here {
            let s = 40.0;
            egui::Spinner::new().size(s).color(Color32::WHITE).paint_at(ui, Rect::from_center_size(rect.center(), vec2(s, s)));
        }
        g.rim(ui.painter(), rect, radius);
        if !playing_here {
            return;
        }
        if resp.clicked() && !resp.double_clicked() {
            player.toggle();
        }
        let paused = player.paused();
        if let Some(now_playing) = &self.now
            && let Some((text, at)) = &now_playing.toast
            && now - at < 3.0
        {
            let galley = ui.painter().layout_no_wrap(format!("{}  {text}", icon::SKIP), FontId::new(14.0, egui::FontFamily::Name("icons".into())), Color32::WHITE);
            let r = Rect::from_min_size(rect.min + vec2(16.0, 16.0), galley.size() + vec2(28.0, 16.0));
            OVER_VIDEO.paint(ui.painter(), r, r.height() / 2.0, OVER_VIDEO.fill);
            ui.painter().galley(r.min + vec2(14.0, 8.0), galley, Color32::WHITE);
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if paused && !loading {
            let c = Rect::from_center_size(rect.center(), vec2(72.0, 72.0));
            OVER_VIDEO.paint(ui.painter(), c, 36.0, OVER_VIDEO.fill);
            ui.painter().text(c.center() + vec2(2.0, 0.0), Align2::CENTER_CENTER, icon::PLAY, FontId::new(28.0, egui::FontFamily::Name("icons".into())), Color32::WHITE);
        }
        let shown = paused || (resp.contains_pointer() && now - self.pointer_moved < 2.5);
        if !shown {
            if resp.contains_pointer() {
                ui.ctx().set_cursor_icon(CursorIcon::None);
            }
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(400));
        let (pos, dur, buffered) = (player.position(), player.duration(), player.buffered());
        let segments: Vec<(f64, f64)> = self.now.as_ref().map(|n| n.segments.iter().map(|s| (s.start, s.end)).collect()).unwrap_or_default();
        scrim(ui.painter(), rect, radius, 150.0f32.min(rect.height() * 0.6));
        // One frosted bar 14 in from the video's edges: play, next, volume, the time, the seek bar
        // filling the middle, then the length, captions, quality and speed, cinema, full screen.
        let bar = Rect::from_min_max(pos2(rect.left() + 14.0, rect.bottom() - 70.0), pos2(rect.right() - 14.0, rect.bottom() - 14.0));
        ui.painter().rect_filled(bar, 28.0, FROST);
        OVER_VIDEO.rim(ui.painter(), bar, 28.0);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut inner;
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        let w = &mut ui.visuals_mut().widgets;
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.bg_stroke = egui::Stroke::NONE;
            s.corner_radius = egui::CornerRadius::same(255);
        }
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.hovered.weak_bg_fill = Color32::from_white_alpha(30);
        w.active.weak_bg_fill = Color32::from_white_alpha(40);
        w.open.weak_bg_fill = Color32::from_white_alpha(30);
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().interact_size.y = 40.0;
        let mut action = None;
        let mut seek = None;
        let (mut new_height, mut new_speed) = (None, None);
        let vol_hover = egui::Id::unique("volume-hover");
        let vol_open = ui.ctx().animate_bool(egui::Id::unique("volume-open"), ui.data(|d| d.get_temp(vol_hover).unwrap_or(false)));
        let btn = |ui: &mut Ui, glyph: &str, tip: &str, color: Color32| ui.add(egui::Button::new(glass::icon(glyph, 17.0).color(color)).min_size(vec2(40.0, 40.0))).on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand).clicked();
        // Play and pause in an accent square.
        let (sq, sq_resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
        let sq_resp = sq_resp.on_hover_text(if paused { "Play (K)" } else { "Pause (K)" }).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(sq, 14.0, g.accent);
        if sq_resp.hovered() {
            ui.painter().rect_filled(sq, 14.0, glass::on_accent(g.accent).gamma_multiply(0.12));
        }
        ui.painter().text(sq.center() + vec2(if paused { 1.0 } else { 0.0 }, 0.0), Align2::CENTER_CENTER, if paused { icon::PLAY } else { icon::PAUSE }, FontId::new(16.0, egui::FontFamily::Name("icons".into())), glass::on_accent(g.accent));
        if sq_resp.clicked() {
            player.toggle();
        }
        if btn(ui, icon::NEXT, "Next (Shift+N)", Color32::WHITE) {
            action = Some("next");
        }
        let vol = ui.horizontal(|ui| {
            let mute = btn(ui, if settings.muted || settings.volume == 0.0 { icon::MUTE } else { icon::VOLUME }, "Mute (M)", Color32::WHITE);
            (mute, volume_bar(ui, if settings.muted { 0.0 } else { settings.volume }, 76.0 * vol_open))
        });
        ui.data_mut(|d| d.insert_temp(vol_hover, vol.response.contains_pointer()));
        if vol.inner.0 {
            action = Some("mute");
        }
        let new_volume = vol.inner.1;
        ui.add_space(6.0);
        ui.label(RichText::new(hms(pos)).size(13.5));
        ui.add_space(8.0);
        // Right to left: full screen goes in from the right edge, the seek bar takes what is left.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if btn(ui, if self.fullscreen { icon::EXIT_FULL } else { icon::FULL }, "Full screen (F)", Color32::WHITE) {
                action = Some("full");
            }
            if btn(ui, icon::CINEMA, "Cinema mode (T)", if settings.cinema { g.accent } else { Color32::WHITE }) {
                action = Some("cinema");
            }
            let heights = self.now.as_ref().and_then(|n| self.streams.get(&n.video.id)).and_then(|(_, s)| s.as_ref().ok()).map(|s| s.heights()).unwrap_or_default();
            let current = self.now.as_ref().map_or(0, |n| n.height);
            ui.menu_button(glass::icon(icon::SETTINGS, 17.0).color(Color32::WHITE), |ui| {
                ui.visuals_mut().override_text_color = None;
                ui.menu_button(format!("Quality    {}", quality_label(current)), |ui| {
                    for h in heights {
                        if ui.selectable_label(current == h, quality_label(h)).clicked() && current != h {
                            new_height = Some(h);
                        }
                    }
                });
                ui.menu_button(format!("Speed    {}x", settings.speed), |ui| {
                    for s in SPEEDS {
                        if ui.selectable_label(settings.speed == s, format!("{s}x")).clicked() {
                            new_speed = Some(s);
                        }
                    }
                });
            })
            .response
            .on_hover_text("Quality and speed")
            .on_hover_cursor(CursorIcon::PointingHand);
            let has_captions = self.now.as_ref().and_then(|n| self.streams.get(&n.video.id)).and_then(|(_, s)| s.as_ref().ok()).is_some_and(|s| !s.captions.is_empty());
            if has_captions && btn(ui, icon::CC, "Captions (C)", if settings.captions { g.accent } else { Color32::WHITE }) {
                action = Some("captions");
            }
            ui.add_space(6.0);
            ui.label(RichText::new(hms(dur)).size(13.5));
            ui.add_space(8.0);
            seek = seek_bar(ui, pos, dur, buffered, &segments, g.accent);
        });
        if let Some(to) = seek {
            player.seek(to);
        }
        if let Some(v) = new_volume {
            (self.settings.volume, self.settings.muted) = (v, false);
            self.apply_audio();
        }
        if let Some(s) = new_speed {
            self.settings.speed = s;
            self.apply_audio();
        }
        if let Some(h) = new_height {
            self.set_height(h);
        }
        match action {
            Some("next") => self.next_video(),
            Some("mute") => {
                self.settings.muted = !self.settings.muted;
                self.apply_audio();
            }
            Some("full") => self.set_fullscreen(!self.fullscreen),
            Some("captions") => self.toggle_captions(),
            Some("cinema") => self.settings.cinema = !self.settings.cinema,
            _ => {}
        }
    }

    /// The video playing, small, in the corner while you browse.
    fn mini_player(&mut self, ctx: &egui::Context) {
        let Some(now) = &self.now else { return };
        let title = now.video.title.clone();
        let video = now.video.clone();
        let g = of_ctx(ctx);
        let mut action = None;
        egui::Area::new(egui::Id::unique("mini")).anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            let w = 360.0;
            let (rect, _) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0 + 56.0), Sense::hover());
            g.paint(ui.painter(), rect, 22.0, g.hover);
            let video_rect = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(w - 16.0, (w - 16.0) * 9.0 / 16.0));
            let resp = ui.interact(video_rect, ui.scope_id().with("mini-video"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Back to the video");
            let ppp = ui.ctx().pixels_per_point();
            if let (Some(gl), Some(Ok(p))) = (&self.gl, &mut self.player) {
                ui.painter().rect_filled(video_rect, 16.0, Color32::BLACK);
                if let Some(tex) = p.render(gl, [(video_rect.width() * ppp) as i32, (video_rect.height() * ppp) as i32]) {
                    egui::Image::new((tex, video_rect.size())).corner_radius(16).paint_at(ui, video_rect);
                }
            }
            if resp.clicked() {
                action = Some("open");
            }
            let row = Rect::from_min_max(pos2(rect.left() + 16.0, video_rect.bottom() + 6.0), pos2(rect.right() - 10.0, rect.bottom() - 6.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center)));
            let paused = self.player.as_ref().and_then(|p| p.as_ref().ok()).is_some_and(|p| p.paused());
            let btn = |ui: &mut Ui, glyph: &str| ui.add(egui::Button::new(glass::icon(glyph, 16.0).color(g.text)).frame(false).min_size(vec2(32.0, 30.0))).on_hover_cursor(CursorIcon::PointingHand).clicked();
            if btn(&mut child, icon::CLOSE) {
                action = Some("close");
            }
            if btn(&mut child, icon::NEXT) {
                action = Some("next");
            }
            if btn(&mut child, if paused { icon::PLAY } else { icon::PAUSE }) {
                action = Some("toggle");
            }
            let job = LayoutJob::simple_singleline(title, FontId::proportional(14.0), g.text);
            child.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(job).truncate()));
        });
        match action {
            Some("open") => self.open(Page::Watch(video)),
            Some("close") => self.stop(),
            Some("next") => {
                self.next_video();
            }
            Some("toggle") => {
                if let Some(Ok(p)) = &self.player {
                    p.toggle();
                }
            }
            _ => {}
        }
    }

    /// A card held under the pointer for 150 ms has its video fetched, so a click plays at once.
    fn hovering(&mut self, id: Option<String>, now: f64) {
        let Some(id) = id else { return };
        match &self.hover {
            Some((h, since)) if *h == id => {
                if now - since > 0.15 {
                    self.fetch(&id);
                    // On lists the page takes the card's colours (ponytail: one slot, fetched
                    // again on a second visit; a small cache if hovering back and forth shows).
                    let list = matches!(self.page(), Page::Home | Page::Search(_) | Page::Channel { .. });
                    if list && self.hover_ambient.as_ref().is_none_or(|(h, _)| *h != id) && self.fetching.insert(format!("a{id}")) {
                        let http = self.yt.http.clone();
                        self.spawn(async move {
                            let img = ambient(&http, &id).await.unwrap_or_else(|_| egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]));
                            Msg::Ambient(id, img)
                        });
                    }
                }
            }
            _ => {
                self.hover = Some((id, now));
                self.ctx.request_repaint_after(Duration::from_millis(160));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // mpv starts with the first video looked at, held, or opened.
        let wants_player = self.hover.is_some() || matches!(self.page(), Page::Watch(_));
        if self.player.is_none() && wants_player {
            self.player = Some(mpv::Player::new(&ctx));
            self.apply_audio();
        }
        if let (Some(Ok(p)), Some(gl)) = (&mut self.player, &self.gl) {
            p.attach(gl, frame);
        }
        self.pump();
        self.follow_playback();
        self.keys(&ctx);
        if ctx.input(|i| i.key_pressed(Key::C)) && !ctx.egui_wants_keyboard_input() && self.now.is_some() {
            self.toggle_captions();
        }
        let page = self.page();
        let g = Glass::of(ui);
        let ambient = match (&page, &self.ambient, &self.now) {
            (Page::Watch(v), Some((id, tex)), Some(n)) if *id == v.id && n.video.id == v.id => Some((tex.id(), 1.0)),
            (Page::Watch(_), ..) => None,
            _ => self.hover_ambient.as_ref().map(|(id, tex)| {
                let on = self.card_hovered && self.hover.as_ref().is_some_and(|(h, _)| h == id);
                (tex.id(), ctx.animate_bool_with_time(egui::Id::unique("hover-tint"), on, 0.4))
            }),
        };
        g.backdrop(ui.painter(), ctx.content_rect(), ambient.filter(|(_, a)| *a > 0.0));
        self.card_hovered = false;
        if self.fullscreen {
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| {
                let rect = ui.max_rect();
                self.player_view(ui, rect, 0.0);
            });
            return;
        }
        // Cinema mode: no rail, and the watch page runs edge to edge.
        let cinema = self.settings.cinema && matches!(page, Page::Watch(_));
        if !cinema {
            egui::Panel::left("rail").resizable(false).show_separator_line(false).exact_size(88.0).frame(egui::Frame::NONE).show(ui, |ui| self.rail(ui));
        }
        let side: i8 = if cinema { 0 } else { 22 };
        egui::Panel::top("top").show_separator_line(false).frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 22, right: 18, top: 14, bottom: 10 })).show(ui, |ui| self.top_bar(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(egui::Margin { left: side, right: side, top: 10, bottom: 0 })).show(ui, |ui| match &page {
            Page::Home => self.home(ui),
            Page::Search(q) => {
                ui.label(RichText::new(format!("Results for \u{201c}{q}\u{201d}")).font(glass::semibold(20.0)).color(g.text));
                ui.add_space(12.0);
                self.list_view(ui, None);
            }
            Page::Watch(v) => self.watch_page(ui, v),
            Page::Channel { name, .. } => self.channel_page(ui, name),
            Page::Saved => self.library(ui, true),
            Page::History => self.library(ui, false),
            Page::Settings => self.settings_page(ui),
        });
        if !matches!(page, Page::Watch(_)) {
            self.mini_player(&ctx);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        for (key, value) in [("history", serde_json::to_string(&self.history)), ("saved", serde_json::to_string(&self.saved)), ("settings", serde_json::to_string(&self.settings))] {
            if let Ok(v) = value {
                storage.set_string(key, v);
            }
        }
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let Some(Ok(p)) = &mut self.player {
            p.destroy(gl);
        }
    }
}

// ---------------------------------------------------------------------- widgets

fn of_ctx(ctx: &egui::Context) -> Glass {
    glass::of(ctx.global_style().visuals.dark_mode)
}

fn section(ui: &mut Ui, g: &Glass, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(title).font(glass::semibold(15.0)).color(g.weak));
    ui.add_space(6.0);
    g.card(ui, 20, 18, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(20.0);
}

/// A rail destination: the icon in a pill (the container colour when current), the label under.
fn rail_item(ui: &mut Ui, g: &Glass, rect: Rect, glyph: &str, label: &str, on: bool) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(("rail", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let pill = Rect::from_center_size(pos2(rect.center().x, rect.top() + 20.0), vec2(56.0, 32.0));
    if on {
        ui.painter().rect_filled(pill, 16.0, g.container);
    } else if resp.hovered() {
        ui.painter().rect_filled(pill, 16.0, g.text.gamma_multiply(0.08));
    }
    let color = if on { g.on_container } else { g.text };
    ui.painter().text(pill.center(), Align2::CENTER_CENTER, glyph, FontId::new(19.0, egui::FontFamily::Name("icons".into())), color);
    let font = if on { glass::semibold(12.0) } else { FontId::proportional(12.0) };
    ui.painter().text(pos2(rect.center().x, pill.bottom() + 12.0), Align2::CENTER_CENTER, label, font, if on { g.text } else { g.weak });
    resp
}

/// Cards in as many columns as fit: the one clicked, and the one under the pointer.
fn grid(ui: &mut Ui, items: &[Video]) -> (Option<Video>, Option<String>) {
    let w = ui.available_width();
    let cols = ((w + GAP) / (CARD_MIN + GAP)).floor().max(1.0) as usize;
    let card_w = (w - GAP * (cols - 1) as f32) / cols as f32;
    let (mut picked, mut hovered) = (None, None);
    for row in items.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for v in row {
                let r = card(ui, v, card_w);
                if r.hovered() {
                    hovered = Some(v.id.clone());
                }
                if r.clicked() {
                    picked = Some(v.clone());
                }
            }
        });
        ui.add_space(GAP);
    }
    (picked, hovered)
}

/// The related videos as compact rows: the one clicked, and the one under the pointer.
fn related_list(ui: &mut Ui, items: &[Video]) -> (Option<Video>, Option<String>) {
    let g = Glass::of(ui);
    let (mut picked, mut hovered) = (None, None);
    for v in items {
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 104.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect.expand(4.0), 16.0, g.hover);
            hovered = Some(v.id.clone());
        }
        let thumb_rect = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(170.0, 96.0));
        thumb(ui, v, thumb_rect, 12);
        let text = Rect::from_min_max(pos2(thumb_rect.right() + 12.0, rect.top() + 4.0), rect.max - vec2(4.0, 4.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(text));
        child.spacing_mut().item_spacing.y = 3.0;
        child.label(title_job(&child, &v.title, 14.5, g.text));
        child.label(RichText::new(&v.channel).color(g.weak).size(12.5));
        child.label(RichText::new(&v.meta).color(g.weak).size(12.5));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            picked = Some(v.clone());
        }
        ui.add_space(6.0);
    }
    (picked, hovered)
}

fn card(ui: &mut Ui, v: &Video, w: f32) -> egui::Response {
    let g = Glass::of(ui);
    let thumb_h = w * 9.0 / 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, thumb_h + 92.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect.expand(8.0), 20.0, g.hover);
    }
    thumb(ui, v, Rect::from_min_size(rect.min, vec2(w, thumb_h)), 14);
    let text = Rect::from_min_max(pos2(rect.left() + 4.0, rect.top() + thumb_h + 12.0), rect.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(text));
    child.horizontal_top(|ui| {
        if !v.avatar.is_empty() {
            ui.add(egui::Image::new(&v.avatar).fit_to_exact_size(vec2(36.0, 36.0)).corner_radius(18));
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(title_job(ui, &v.title, 15.0, g.text));
            ui.label(RichText::new(&v.channel).color(g.weak).size(13.0));
            ui.label(RichText::new(&v.meta).color(g.weak).size(13.0));
        });
    });
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn thumb(ui: &mut Ui, v: &Video, rect: Rect, radius: u8) {
    egui::Image::new(v.thumb()).uv(THUMB_UV).corner_radius(radius).paint_at(ui, rect);
    Glass::of(ui).rim(ui.painter(), rect, radius as f32);
    if !v.length.is_empty() {
        let galley = ui.painter().layout_no_wrap(v.length.clone(), glass::semibold(12.0), Color32::WHITE);
        let badge = Rect::from_min_size(rect.right_bottom() - galley.size() - vec2(18.0, 14.0), galley.size() + vec2(12.0, 6.0));
        ui.painter().rect_filled(badge, 8.0, OVER_VIDEO.fill);
        ui.painter().galley(badge.min + vec2(6.0, 3.0), galley, Color32::WHITE);
    }
}

fn title_job(ui: &Ui, title: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::simple(title.to_owned(), glass::semibold(size), color, ui.available_width());
    job.wrap.max_rows = 2;
    job
}

/// How far through `dur` the time `t` is, 0 to 1.
fn frac(t: f64, dur: f64) -> f32 {
    if dur > 0.0 { (t / dur).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

/// Material's expressive seek bar: a thick track, played in `accent`, a gap either side of an
/// upright white handle, read ahead brighter than the rest, SponsorBlock's parts in green.
/// Where it was dragged or clicked to, once let go.
fn seek_bar(ui: &mut Ui, pos: f64, dur: f64, buffered: f64, segments: &[(f64, f64)], accent: Color32) -> Option<f64> {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let at = resp.interact_pointer_pos().map(|p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64);
    let played = match at {
        Some(f) if resp.dragged() => f as f32,
        _ => frac(pos, dur),
    };
    let active = resp.hovered() || resp.dragged();
    let h = if active { 16.0 } else { 12.0 };
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), h));
    let x = |f: f32| track.left() + track.width() * f;
    let (head, gap, end) = (x(played), 4.0, (h / 2.0) as u8);
    let part = |a: f32, b: f32| Rect::from_min_max(pos2(a, track.top()), pos2(b, track.bottom()));
    let p = ui.painter();
    let (left, right) = (head - gap - 2.0, head + gap + 2.0);
    if right < track.right() {
        p.rect_filled(part(right, track.right()), egui::CornerRadius { nw: 2, sw: 2, ne: end, se: end }, Color32::from_white_alpha(55));
        let read = x(frac(buffered, dur));
        if read > right {
            p.rect_filled(part(right, read.min(track.right())), egui::CornerRadius { nw: 2, sw: 2, ne: 2, se: 2 }, Color32::from_white_alpha(80));
        }
    }
    if left > track.left() {
        p.rect_filled(part(track.left(), left), egui::CornerRadius { nw: end, sw: end, ne: 2, se: 2 }, accent);
    }
    // SponsorBlock's parts on the track, kept out of the gap round the handle.
    for (s, e) in segments {
        let (s, e) = (x(frac(*s, dur)), x(frac(*e, dur)));
        for (a, b) in [(s, e.min(left)), (s.max(right), e)] {
            if b > a {
                p.rect_filled(part(a, b), 2.0, Color32::from_rgb(0, 212, 0));
            }
        }
    }
    p.rect_filled(Rect::from_center_size(pos2(head, track.center().y), vec2(4.0, h + 10.0)), 2.0, Color32::WHITE);
    if let Some(hover) = resp.hover_pos().filter(|_| dur > 0.0) {
        let t = ((hover.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * dur;
        let galley = p.layout_no_wrap(hms(t), FontId::proportional(12.5), Color32::WHITE);
        let tip = Rect::from_center_size(pos2(hover.x, rect.top() - 26.0), galley.size() + vec2(14.0, 6.0));
        OVER_VIDEO.paint(p, tip, tip.height() / 2.0, OVER_VIDEO.fill);
        p.galley(tip.min + vec2(7.0, 3.0), galley, Color32::WHITE);
    }
    let done = resp.drag_stopped() || resp.clicked();
    at.filter(|_| done && dur > 0.0).map(|f| f * dur).map(|t| t.min(dur - 0.5))
}

/// Smoked glass for the control bar over the video.
const FROST: Color32 = Color32::from_rgba_premultiplied(22, 22, 24, 110);

/// A thin volume bar like the seek bar, `width` wide (none at 0). The new level while it is
/// pressed or dragged.
fn volume_bar(ui: &mut Ui, vol: f64, width: f32) -> Option<f64> {
    if width < 1.0 {
        return None;
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 12.0, 4.0));
    let level = resp.interact_pointer_pos().map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * 100.0);
    let x = track.left() + track.width() * (level.unwrap_or(vol) / 100.0) as f32;
    let p = ui.painter();
    p.rect_filled(track, 2.0, Color32::from_white_alpha(60));
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), 2.0, Color32::WHITE);
    if resp.hovered() || resp.dragged() {
        p.circle_filled(pos2(x, track.center().y), 6.0, Color32::WHITE);
    }
    level.filter(|_| resp.is_pointer_button_down_on() || resp.clicked())
}

/// A dark fade up from the bottom of the video so the controls read over any picture.
/// Its rows follow the rounded corners, so nothing spills past them.
fn scrim(p: &egui::Painter, rect: Rect, radius: f32, height: f32) {
    const ROWS: u32 = 24;
    let mut m = egui::Mesh::default();
    for i in 0..=ROWS {
        let t = i as f32 / ROWS as f32;
        let y = rect.bottom() - height * (1.0 - t);
        let dy = y - (rect.bottom() - radius);
        let inset = if dy > 0.0 { radius - (radius * radius - dy * dy).max(0.0).sqrt() } else { 0.0 };
        let c = Color32::from_black_alpha((t.powf(1.5) * 190.0) as u8);
        m.colored_vertex(pos2(rect.left() + inset, y), c);
        m.colored_vertex(pos2(rect.right() - inset, y), c);
        if i > 0 {
            let k = 2 * i;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(m);
}

fn quality_label(h: u32) -> String {
    match h {
        2160 => "4K".into(),
        1440 => "1440p".into(),
        0 => "Auto".into(),
        h => format!("{h}p"),
    }
}

fn pick_caption(s: &Streams) -> Option<&yt::Caption> {
    s.captions.iter().find(|c| c.lang == "en").or(s.captions.first())
}

/// `v` with the title, channel and avatar the watch page knows.
fn filled(v: &Video, w: &Watch) -> Video {
    Video { title: w.title.clone(), channel: w.channel.clone(), channel_id: w.channel_id.clone(), avatar: w.avatar.clone(), ..v.clone() }
}

/// The video's colours, a few pixels' worth: stretched over the window, a soft wash of them.
async fn ambient(http: &reqwest::Client, id: &str) -> anyhow::Result<egui::ColorImage> {
    let bytes = http.get(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")).timeout(Duration::from_secs(8)).send().await?.error_for_status()?.bytes().await?;
    let img = image::load_from_memory(&bytes)?.resize_exact(10, 6, image::imageops::FilterType::Triangle).to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied([10, 6], img.as_raw()))
}

fn short(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}K", n as f64 / 1e3).replace(".0K", "K"),
        _ => format!("{:.1}M", n as f64 / 1e6).replace(".0M", "M"),
    }
}

fn hms(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The video in a youtube.com or youtu.be link, or a bare id.
fn video_id(s: &str) -> Option<String> {
    let s = s.trim();
    let id = s.split_once("v=").map(|(_, r)| r).or_else(|| s.split_once("youtu.be/").map(|(_, r)| r)).or_else(|| s.split_once("/shorts/").map(|(_, r)| r)).unwrap_or(s);
    let id: String = id.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    (id.len() == 11).then_some(id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn seek_fraction_clamps() {
        assert_eq!((super::frac(5.0, 0.0), super::frac(30.0, 20.0), super::frac(-3.0, 20.0), super::frac(5.0, 20.0)), (0.0, 1.0, 0.0, 0.25));
    }

    #[test]
    fn old_settings_load() {
        let s: super::Settings = serde_json::from_str(r#"{"volume":40.0,"theme":2}"#).unwrap();
        assert_eq!((s.volume, s.theme, s.accent, s.cinema), (40.0, 2, [0xF2, 0x1F, 0x2B], false));
    }

    #[test]
    fn links_and_ids() {
        for s in ["aqz-KE-bpKQ", "https://www.youtube.com/watch?v=aqz-KE-bpKQ&t=3", "https://youtu.be/aqz-KE-bpKQ?si=x", "youtube.com/shorts/aqz-KE-bpKQ"] {
            assert_eq!(super::video_id(s).as_deref(), Some("aqz-KE-bpKQ"), "{s}");
        }
        assert_eq!(super::video_id("lofi"), None);
    }

    #[test]
    fn short_counts() {
        assert_eq!([super::short(999), super::short(1_000), super::short(25_300), super::short(4_200_000)], ["999", "1K", "25.3K", "4.2M"]);
    }
}
