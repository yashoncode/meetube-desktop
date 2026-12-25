//! The window: the rail, the top row and the pages in flat panels over the tinted window, and
//! what they load. The player and the watch page are in the modules below.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::glow;
use egui::text::LayoutJob;
use egui::{Align, Align2, Color32, CursorIcon, FontId, Key, Layout, Rect, RichText, Sense, Ui, UiBuilder, pos2, vec2};

use crate::covers;
use crate::glass::{self, GAP, Glass, INK, Icon, icon, named, paint_icon};
use crate::lang::tr;
use crate::loader;
use crate::mpv;
use crate::trf;
use crate::yt::{self, Kind, Segment, Streams, THUMB_UV, Video, Watch, Yt};
use crate::update::Update;
use crate::yt_browse;
use crate::yt_player::{Board, Chapter};

mod account;
mod browse;
mod customize;
mod downloads;
#[cfg(windows)]
mod embed;
mod extras;
mod meetune;
mod meetune_look;
mod meetune_ui;
mod player;
mod queue;
mod remote;
mod seekhead;
mod shorts;
mod sound;
mod touchpad;
mod typing;
#[cfg(windows)]
mod voice;
mod watch;

const TOPICS: [&str; 8] = ["Music", "Gaming", "News", "Live", "Sports", "Podcasts", "Comedy", "Tech"];
const FOR_YOU: &str = "For you";
/// Between cards.
const CARD_GAP: f32 = 24.0;
/// Under a card's picture.
const CARD_TEXT: f32 = 74.0;
/// From a panel's sides to what is in it.
const PAD: f32 = 24.0;
/// The rail with its names.
const RAIL_W: f32 = 200.0;
/// Ambient mode's speeds: every how many seconds it looks at the video.
const AMBIENT: [(&str, f64); 4] = [("Instant", 0.1), ("Fast", 0.5), ("Normal", 2.0), ("Slow", 4.0)];
const HISTORY_MAX: usize = 300;
const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
/// Stream URLs last about six hours; a fetched set is used for less than that.
const STREAMS_FRESH: Duration = Duration::from_secs(4 * 3600);

#[derive(Clone, PartialEq)]
enum Page {
    Home,
    Search(String),
    Watch(Video),
    /// The feed of Shorts, until its first is here.
    Shorts,
    /// One of the Shorts of the feed, or of the list it was opened from.
    Short(Video),
    /// `id` may be an "@handle".
    Channel { id: String, name: String },
    Playlist { id: String, title: String },
    Saved,
    History,
    /// The videos kept as files.
    Downloads,
    /// One of the account's lists: its name, and what YouTube calls it.
    Feed(&'static str, &'static str),
    /// One of the pages of Settings by its name, or the list of them ("").
    Settings(&'static str),
}

enum Msg {
    List { key: u64, append: bool, page: anyhow::Result<yt::Page> },
    Shorts { key: u64, page: anyhow::Result<yt::Page> },
    /// The account's Home, and its topics.
    Home(u64, anyhow::Result<(yt::Page, Vec<(String, String)>)>),
    /// A channel or a playlist, or more of one.
    Browse { key: u64, got: anyhow::Result<browse::Got> },
    /// What the search field offers for what was typed.
    Suggest(String, Vec<String>),
    /// From the listen of this number.
    #[cfg(windows)]
    Voice(u64, crate::voice::Heard),
    Watch(String, anyhow::Result<Watch>),
    Streams(String, anyhow::Result<Streams>),
    /// The HLS streams to go on from `f64` seconds with.
    Hls(String, f64, anyhow::Result<Streams>),
    /// Comments, the transcript or live chat, for the watch page of a video.
    Panel(String, watch::Got),
    Segments(String, Vec<Segment>),
    Votes(String, (u64, u64)),
    Board(String, Option<Board>),
    /// A video's picture, a few pixels' worth (none: it failed).
    Wash(String, Option<egui::ColorImage>),
    /// The sign-in window closed, with the session's cookies unless it was given up.
    #[cfg_attr(not(windows), allow(dead_code))]
    SignedIn(anyhow::Result<Option<String>>),
    Account(anyhow::Result<yt::Account>),
    Later(Vec<Video>),
    /// Whether there is a newer version, and whether that was asked for in Settings.
    Update(anyhow::Result<Option<Update>>, bool),
    /// A phone asks for something.
    Phone(crate::lounge::Cmd),
    /// The download of this number is done: how large its file is.
    Kept(u64, anyhow::Result<u64>),
    /// Its installer, downloaded.
    Installer(anyhow::Result<std::path::PathBuf>),
    /// A like, a subscription or a save about this video got to YouTube, or didn't.
    Changed(String, anyhow::Result<()>),
    /// For MeeTune.
    Tune(meetune::Got),
}

/// The list Home, Search, a channel or a playlist shows, and where it got to.
#[derive(Default)]
struct List {
    key: u64,
    items: Vec<Video>,
    cont: Option<String>,
    /// The next page comes from `browse` (a channel), not `search`.
    browse: bool,
    loading: bool,
    error: Option<String>,
    /// The key it began with: a channel's other tabs keep the place on the page.
    top: u64,
    /// A search's.
    filters: yt_browse::Filters,
    /// The Shorts a search found, kept out of `items`.
    shorts: yt_browse::Shelf,
    /// How many results were here when the first of them came: their row goes no higher, or what is
    /// being read would jump.
    shorts_from: usize,
    channel: Option<yt_browse::Channel>,
    about: Option<yt_browse::About>,
    sort: usize,
    /// Typed in the channel's own search field, and whether `items` are what it found.
    find: String,
    found: bool,
    playlist: Option<yt_browse::Playlist>,
}

/// The video playing (on the watch page, or in the mini player).
struct Now {
    video: Video,
    height: u32,
    /// The quality picked in the player, for this video only.
    picked: Option<u32>,
    segments: Vec<Segment>,
    skipped: HashSet<usize>,
    /// "Skipped sponsor", and when it was said.
    toast: Option<(String, f64)>,
    ended: bool,
    /// Its picture's colours; the last video's until its own are in.
    wash: Option<egui::ColorImage>,
    /// The decoder it got is in the log, once.
    logged: bool,
    /// From its page opening to its first picture.
    took: Option<Duration>,
    chapters: Vec<Chapter>,
    /// The seek bar's frames: asked for when it is first pointed at.
    board: Option<Option<Board>>,
}

impl Now {
    fn new(video: Video) -> Self {
        Self { video, height: 0, picked: None, segments: Vec::new(), skipped: HashSet::new(), toast: None, ended: false, wash: None, logged: false, took: None, chapters: Vec::new(), board: None }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    /// Empty follows the system.
    language: String,
    volume: f64,
    muted: bool,
    speed: f64,
    max_height: u32,
    autoplay: bool,
    /// Seconds before the next video, 0 at once.
    next_delay: u8,
    sponsorblock: bool,
    captions: bool,
    /// The captions last picked, by name.
    caption: String,
    /// 0 follows the system, 1 dark, 2 light.
    theme: usize,
    /// The accent picked, and used when a video gives none.
    accent: [u8; 3],
    accent_from_video: bool,
    /// The window glows in the colours of the card under the pointer, and of the video being watched.
    card_glow: bool,
    /// A video plays in its card, without sound, while the pointer rests on it.
    preview: bool,
    /// The window's edges and the letters glow while the search is used.
    search_glow: bool,
    ambient: bool,
    /// How closely it follows the video: an index of `AMBIENT`.
    ambient_speed: usize,
    /// The watch page's player the full width of the window.
    cinema: bool,
    /// The rail with names and channels, not just icons.
    rail_open: bool,
    /// Where the mini player sits: bit 0 right, bit 1 bottom.
    mini_corner: u8,
    /// Customization.
    look: customize::Look,
    sound: crate::sound::Sound,
}

impl Default for Settings {
    fn default() -> Self {
        Self { language: String::new(), volume: 100.0, muted: false, speed: 1.0, max_height: 1080, autoplay: true, next_delay: 10, sponsorblock: true, captions: false, caption: String::new(), theme: 0, accent: glass::DEFAULT_ACCENT, cinema: false, accent_from_video: true, rail_open: false, mini_corner: 3, card_glow: true, preview: true, search_glow: true, ambient: true, ambient_speed: 1, look: Default::default(), sound: Default::default() }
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
    /// The lists of pages left, for Back.
    kept: Vec<(Page, Instant, List)>,
    suggest: browse::Suggest,
    #[cfg(windows)]
    voice: voice::Voice,
    search_glow: typing::SearchGlow,
    recent: Vec<String>,
    filters_open: bool,
    next_key: u64,
    /// What the watch page and the prefetch on hover fetched, by video.
    watches: HashMap<String, Result<Watch, String>>,
    streams: HashMap<String, (Instant, Result<Streams, String>)>,
    fetching: HashSet<String>,
    votes: HashMap<String, (u64, u64)>,
    panel: watch::Panel,
    feed: shorts::Feed,
    /// The colours of the cards hovered, by video (none: they couldn't be had).
    washes: HashMap<String, Option<egui::ColorImage>>,
    /// The card the window glows from, and when the pointer was last on it.
    glow: Option<(String, f64)>,
    /// The colours of the video being watched, when they were read, and where it was drawn.
    ambient: Option<egui::ColorImage>,
    ambient_at: f64,
    video_rect: Rect,
    backdrop: glass::Backdrop,
    /// The card under the pointer, and since when: held a moment, its video is fetched.
    hover: Option<(String, f64)>,
    /// When "Clear all" was first clicked: it asks for a second click.
    clearing: Option<f64>,
    /// Which of [`browse::ONLY`] History and a channel's search show.
    only: usize,
    /// The page drawn last frame.
    shown: Option<Page>,
    shown_at: Instant,
    player: Option<Result<mpv::Player, String>>,
    now: Option<Now>,
    /// The video to go on with in the mini player, once its streams are here.
    upcoming: Option<Video>,
    /// To the next video, after one ended.
    countdown: Option<player::upnext::Countdown>,
    fullscreen: bool,
    side_tab: usize,
    pointer_moved: f64,
    history: Vec<Video>,
    saved: Vec<Video>,
    /// The channels pinned to the rail, in its order, as a video of each.
    glide: extras::Glide,
    /// How often the screen the window is on shows a frame, and when that was last asked.
    hz: f32,
    hz_at: Option<Instant>,
    /// YouTube's own player and the video in it (none when it couldn't open), and where the page
    /// wants one.
    #[cfg(windows)]
    embed: Option<(String, Option<embed::Embed>)>,
    embed_at: Option<(String, Rect)>,
    pinned: Vec<Video>,
    settings: Settings,
    /// What YouTube picked for the account, as Home's chips, and where each starts.
    topics: Vec<(String, String)>,
    account: Option<yt::Account>,
    signing_in: bool,
    later: Vec<Video>,
    /// Something to tell, and since when.
    notice: Option<(String, f64)>,
    /// A newer version, and whether it is on its way (or being asked about).
    update: Option<Update>,
    updating: bool,
    /// Played before the related video.
    queue: VecDeque<Video>,
    /// What played before this video, the last one last.
    before: Vec<Video>,
    /// Where videos were left, the newest first.
    left: Vec<queue::Left>,
    /// Said over the video, and when: volume, speed, seeks.
    flash: Option<extras::Flash>,
    keys_open: bool,
    stats: bool,
    sleep: Option<extras::Sleep>,
    /// The window is only the video, small and on top.
    pip: bool,
    normal: Option<extras::Normal>,
    sound: sound::SoundUi,
    /// The next Short, open and waiting.
    spare: Option<shorts::Spare>,
    preview: Option<browse::Preview>,
    remote: remote::Remote,
    downloads: downloads::Downloads,
    tune: meetune::MeeTune,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = cc.egui_ctx.clone();
        egui_extras::install_image_loaders(&ctx);
        let yt = Yt::new();
        covers::install(&ctx, yt.http.clone(), crate::session::data_dir().filter(|_| !cfg!(test)).map(|d| d.join("covers")));
        let (tx, rx) = channel();
        let get = |key: &str| cc.storage.and_then(|s| s.get_string(key));
        let history: Vec<Video> = get("history").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let saved: Vec<Video> = get("saved").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let settings: Settings = get("settings").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        crate::lang::speak(&settings.language);
        let recent: Vec<String> = get("recent").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        tokio::spawn({
            let yt = yt.clone();
            async move { yt.warm().await }
        });
        tokio::spawn({
            let yt = yt.clone();
            async move { yt.keep_session().await }
        });
        let chip = if history.is_empty() && !yt.session.signed_in() { TOPICS[0] } else { FOR_YOU }.to_owned();
        let mut app = Self {
            yt,
            ctx,
            gl: cc.gl.clone(),
            tx,
            rx,
            // `meetube <link or id>` opens that video, channel or playlist; other words are searched for.
            pages: std::iter::once(Page::Home).chain(std::env::args().nth(1).map(|a| linked(&a).unwrap_or_else(|| browse::target(&a)))).collect(),
            query: String::new(),
            chip,
            list: List::default(),
            list_page: None,
            kept: Vec::new(),
            suggest: Default::default(),
            #[cfg(windows)]
            voice: Default::default(),
            search_glow: Default::default(),
            recent,
            filters_open: false,
            next_key: 0,
            watches: HashMap::new(),
            streams: HashMap::new(),
            fetching: HashSet::new(),
            votes: HashMap::new(),
            panel: Default::default(),
            feed: Default::default(),
            washes: HashMap::new(),
            glow: None,
            ambient: None,
            ambient_at: 0.0,
            video_rect: Rect::NOTHING,
            backdrop: Default::default(),
            hover: None,
            clearing: None,
            only: 0,
            shown: None,
            shown_at: Instant::now(),
            player: None,
            now: None,
            upcoming: None,
            countdown: None,
            fullscreen: false,
            side_tab: 0,
            pointer_moved: 0.0,
            history,
            saved,
            glide: Default::default(),
            hz: 60.0,
            hz_at: None,
            #[cfg(windows)]
            embed: None,
            embed_at: None,
            pinned: get("pinned").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
            settings,
            account: None,
            signing_in: false,
            later: Vec::new(),
            notice: None,
            topics: Vec::new(),
            spare: None,
            preview: None,
            remote: Default::default(),
            downloads: downloads::Downloads::new(get("downloads").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()),
            update: None,
            updating: false,
            queue: VecDeque::new(),
            before: Vec::new(),
            left: get("left").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
            flash: None,
            keys_open: false,
            stats: false,
            sleep: None,
            pip: false,
            normal: None,
            sound: Default::default(),
            tune: meetune::MeeTune::new(get("meetune"), get("meetune_recent")),
        };
        if !cfg!(test) {
            app.check_update(false);
            app.wait_for_phones();
        }
        app.apply_look();
        app.apply_fonts();
        app.apply_thumb();
        // Closed in full screen, the window is restored to it.
        app.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        if app.signed_in() {
            app.load_account();
        }
        app
    }

    /// The theme and the accent, as Settings has them.
    fn apply_theme(&self) {
        self.apply_accent();
        glass::style(&self.ctx);
        self.ctx.set_theme(match self.settings.theme {
            1 => egui::ThemePreference::Dark,
            2 => egui::ThemePreference::Light,
            _ => egui::ThemePreference::System,
        });
    }

    /// The accent from the video playing, or the one picked.
    fn apply_accent(&self) {
        let wash = if self.tune.on { self.tune.wash.as_ref().map(|w| &w.1) } else { self.now.as_ref().and_then(|n| n.wash.as_ref()) };
        let tint = wash.filter(|_| self.settings.accent_from_video).and_then(glass::vivid);
        if glass::set_accent(tint.unwrap_or(self.settings.accent)) {
            glass::style(&self.ctx);
        }
    }

    fn page(&self) -> Page {
        self.pages.last().cloned().unwrap_or(Page::Home)
    }

    fn open(&mut self, page: Page) {
        if self.fullscreen {
            self.set_fullscreen(false);
        }
        // Wherever it was found, a Short opens as one; but a queue plays on in one place.
        let page = match page {
            Page::Watch(v) if v.is_short() && self.queue.is_empty() => Page::Short(browse::plain(&v)),
            page => page,
        };
        if self.page() != page {
            self.pages.push(page);
        }
    }

    /// A top-level page from the rail: the stack starts again from Home.
    fn go(&mut self, page: Page) {
        self.pages.truncate(1);
        self.only = 0;
        if page != Page::Home {
            self.pages.push(page);
        }
    }

    fn back(&mut self) {
        if self.tune.on {
            self.tune_back();
        } else if self.fullscreen {
            self.set_fullscreen(false);
        } else if self.pages.len() > 1 {
            self.pages.pop();
        }
    }

    /// Off the watch page, to the page before it; the video goes on in the mini player.
    fn leave_watch(&mut self) {
        if self.fullscreen {
            self.set_fullscreen(false);
        }
        while self.pages.len() > 1 && matches!(self.pages.last(), Some(Page::Watch(_) | Page::Short(_))) {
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

    fn chips(&self) -> Vec<&str> {
        let mut c = if self.topics.is_empty() { TOPICS.to_vec() } else { self.topics.iter().map(|t| t.0.as_str()).collect() };
        if !self.history.is_empty() || self.signed_in() {
            c.insert(0, FOR_YOU);
        }
        c
    }

    // ------------------------------------------------------------------ loading

    /// Loads Home's chip, the search or the channel, from the top.
    fn reload(&mut self) {
        self.next_key += 1;
        let key = self.next_key;
        self.list = List { key, top: key, loading: true, filters: self.list.filters, ..Default::default() };
        let yt = self.yt.clone();
        match self.page() {
            Page::Search(q) => {
                let filters = self.list.filters;
                self.spawn(async move { Msg::List { key, append: false, page: yt.find(&q, filters, None).await } });
            }
            Page::Channel { id, .. } => {
                self.list.browse = true;
                self.load_channel(id, String::new(), None);
            }
            Page::Playlist { id, .. } => {
                self.list.browse = true;
                self.load_playlist(id);
            }
            Page::Home if self.chip == FOR_YOU && self.signed_in() => {
                self.list.browse = true;
                self.spawn(async move { Msg::Home(key, yt.home().await) });
            }
            Page::Feed(_, id) => {
                self.list.browse = true;
                self.spawn(async move { Msg::List { key, append: false, page: yt.feed(id).await } });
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
                    let page = if items.is_empty() { Err(anyhow::anyhow!("Couldn't reach YouTube. Check the connection.")) } else { Ok(yt::Page { items, cont: None }) };
                    Msg::List { key, append: false, page }
                });
            }
            Page::Home if let Some((_, token)) = self.topics.iter().find(|t| t.0 == self.chip) => {
                let token = token.clone();
                self.list.browse = true;
                self.spawn(async move { Msg::List { key, append: false, page: yt.browse_more(&token).await } });
            }
            Page::Home => {
                let topic = self.chip.clone();
                self.spawn(async move { Msg::List { key, append: false, page: yt.search(&topic, Some(yt::POPULAR_THIS_WEEK), None).await } });
            }
            _ => {}
        }
    }

    fn load_more(&mut self) {
        let Some(cont) = self.list.cont.clone() else { return };
        self.list.loading = true;
        let (yt, key, browse) = (self.yt.clone(), self.list.key, self.list.browse);
        self.spawn(async move {
            let page = if browse { yt.browse_more(&cont).await } else { yt.find("", Default::default(), Some(&cont)).await };
            Msg::List { key, append: true, page }
        });
    }

    /// The watch page's details and streams for `id`, unless already here or on the way.
    fn fetch(&mut self, id: &str) {
        if !self.watches.contains_key(id) && self.fetching.insert(format!("w{id}")) {
            let (yt, id) = (self.yt.clone(), id.to_owned());
            self.spawn(async move { Msg::Watch(id.clone(), yt.watch(&id).await) });
        }
        // One that failed is asked again after a while, not on every frame.
        let fresh = self.streams.get(id).is_some_and(|(at, s)| at.elapsed() < if s.is_ok() { STREAMS_FRESH } else { Duration::from_secs(15) });
        if !fresh && self.fetching.insert(format!("s{id}")) {
            let (yt, id) = (self.yt.clone(), id.to_owned());
            self.spawn(async move { Msg::Streams(id.clone(), yt.streams(&id).await) });
        }
    }

    /// Plays `video` from `at`, once its streams are here.
    fn play(&mut self, video: &Video, at: f64) {
        let sent = self.remote.at.take().filter(|s| s.0 == video.id && at == 0.0).map_or(at, |s| s.1);
        let at = if sent > 0.0 { sent } else { at };
        // Where it was left needs no more than the keyframe before it.
        let (at, exact) = if at > 0.0 { (at, true) } else { (self.resume_at(&video.id), false) };
        let Some((_, Ok(streams))) = self.streams.get(&video.id) else { return };
        let audio = self.audio_url(&video.id, streams).to_owned();
        let Some(Ok(player)) = &mut self.player else { return };
        let Some(v) = streams.pick(self.now.as_ref().filter(|n| n.video.id == video.id).and_then(|n| n.picked).unwrap_or(self.settings.max_height)) else { return };
        let what = (v.url.clone(), audio, at);
        if let Some(s) = self.spare.as_mut().filter(|s| s.ready(&video.id) && s.what == what) {
            let last = self.now.as_ref().map(|n| n.video.id.clone()).unwrap_or_default();
            s.swap(player, &self.sound, last);
        } else {
            player.load(&v.url, &what.1, at, exact);
        }
        player.set_paused(false);
        if self.settings.captions
            && let Some(c) = pick_caption(streams, &self.settings.caption)
        {
            player.add_subtitle(&c.url, &c.name);
        }
        let height = v.height;
        let same = self.now.as_ref().is_some_and(|n| n.video.id == video.id);
        if !same {
            let video = self.watches.get(&video.id).and_then(|w| w.as_ref().ok()).map_or_else(|| video.clone(), |w| filled(video, w));
            player.set_loop(false);
            let old = self.now.take();
            let wash = old.as_ref().and_then(|n| n.wash.clone());
            if let Some(o) = old {
                self.passed(o.video, &video.id);
            }
            self.ambient = None;
            let chapters = self.watches.get(&video.id).and_then(|w| w.as_ref().ok()).map(|w| w.chapters.clone()).unwrap_or_default();
            self.now = Some(Now { height, wash, chapters, ..Now::new(video.clone()) });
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
            self.fetch_wash(id);
        } else if let Some(n) = &mut self.now {
            n.height = height;
            n.ended = false;
        }
        self.apply_audio();
    }

    fn fetch_wash(&self, id: String) {
        let http = self.yt.http.clone();
        self.spawn(async move {
            Msg::Wash(id.clone(), ambient(&http, &id).await.ok())
        });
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
        self.upcoming = None;
        self.apply_accent();
    }

    /// Results that came in, and the loads the page shown needs.
    fn pump(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::List { key, append, page } if key == self.list.key => {
                    self.list.loading = false;
                    match page {
                        Ok(p) => self.append(p, append),
                        Err(e) => self.list.error = Some(browse::why(&e)),
                    }
                }
                Msg::Home(key, home) if key == self.list.key => {
                    self.list.loading = false;
                    match home {
                        Ok((p, topics)) => {
                            self.topics = topics;
                            self.append(p, false);
                        }
                        Err(e) => self.list.error = Some(browse::why(&e)),
                    }
                }
                Msg::Browse { key, got } if key == self.list.key => self.got(got),
                Msg::Shorts { key, page } => self.got_shorts(key, page),
                Msg::Suggest(of, items) => self.suggested(of, items),
                Msg::Tune(got) => self.tune_got(got),
                #[cfg(windows)]
                Msg::Voice(key, heard) => self.heard(key, heard),
                Msg::Watch(id, w) => {
                    self.fetching.remove(&format!("w{id}"));
                    if let Ok(w) = &w {
                        // A video opened from a link gets its title and channel for History.
                        if let Some(h) = self.history.iter_mut().find(|h| h.id == id && h.title.is_empty()) {
                            *h = filled(h, w);
                        }
                        if let Some(n) = self.now.as_mut().filter(|n| n.video.id == id) {
                            n.chapters = w.chapters.clone();
                            if n.video.title.is_empty() {
                                n.video = filled(&n.video, w);
                            }
                        }
                    }
                    self.watches.insert(id, w.map_err(|e| format!("{e:#}")));
                }
                Msg::Streams(id, s) => {
                    self.fetching.remove(&format!("s{id}"));
                    if matches!(&s, Ok(s) if s.short) {
                        self.history.iter_mut().filter(|h| h.id == id).for_each(|h| h.short = true);
                    }
                    // Without YouTube, the file kept of it plays.
                    let s = s.or_else(|e| self.downloads.streams(&id).ok_or(e));
                    self.streams.insert(id, (Instant::now(), s.map_err(|e| format!("{e:#}"))));
                }
                Msg::Hls(id, at, s) => {
                    let video = self.now.as_ref().map(|n| n.video.clone()).filter(|v| v.id == id);
                    match s {
                        Ok(s) => {
                            self.streams.insert(id, (Instant::now(), Ok(s)));
                            if let Some(v) = video {
                                self.play(&v, at);
                                if self.tune.on || self.tune.playing {
                                    self.hush_video();
                                }
                            }
                        }
                        Err(e) => {
                            if let (Some(_), Some(Ok(p))) = (video, &mut self.player) {
                                p.error = Some(trf!("The video couldn't play, nor its HLS stream ({})", player::in_words(&format!("{:#}", e))));
                            }
                        }
                    }
                }
                Msg::Panel(id, got) => {
                    if let Some(e) = got.news() {
                        self.say(e);
                    }
                    if id == self.panel.id {
                        self.panel.take(got);
                    }
                }
                Msg::Segments(id, s) => {
                    if let Some(n) = self.now.as_mut().filter(|n| n.video.id == id) {
                        n.segments = s;
                    }
                }
                Msg::Board(id, b) => {
                    if let Some(n) = self.now.as_mut().filter(|n| n.video.id == id) {
                        n.board = Some(b);
                    }
                }
                Msg::Votes(id, v) => {
                    // Not known there, or not reached: asked again another time.
                    if v != (0, 0) {
                        self.votes.insert(id, v);
                    }
                }
                Msg::Wash(id, wash) => {
                    self.fetching.remove(&format!("a{id}"));
                    if let Some(n) = self.now.as_mut().filter(|n| n.video.id == id) {
                        n.wash = wash.clone();
                        self.apply_accent();
                    }
                    self.washes.insert(id, wash);
                }
                Msg::SignedIn(c) => self.signed_in_with(c),
                Msg::Account(Ok(a)) => {
                    self.account = self.signed_in().then_some(a);
                    // Just after signing in, YouTube Music may not have taken the session yet.
                    self.tune.signed = false;
                }
                Msg::Account(Err(e)) if self.signed_in() => log::warn!("account: {e:#}"),
                Msg::Account(Err(_)) => self.session_over(),
                Msg::Later(v) => self.later = v,
                Msg::Update(u, asked) => self.found_update(u, asked),
                Msg::Phone(c) => self.obey_phone(c),
                Msg::Kept(key, done) => self.kept(key, done),
                Msg::Installer(f) => self.install_update(f),
                Msg::Changed(id, done) => self.changed(&id, done),
                _ => {}
            }
        }
        self.follow_session();
        // ponytail: caches grow with what was hovered and watched; cleared wholesale at 400.
        if self.washes.len() > 2000 {
            self.washes.clear();
        }
        if self.watches.len() > 400 {
            self.watches.clear();
            self.streams.clear();
        }
        // `meetube <link>`, started while this window was open.
        if let Some(page) = crate::instance::link().and_then(|l| linked(&l)) {
            self.open_there(page);
        }
        // Its streams tell what a bare link or an old History entry doesn't.
        if self.queue.is_empty()
            && let Some(p @ Page::Watch(_)) = self.pages.last_mut()
            && let Page::Watch(v) = &*p
            && matches!(self.streams.get(&v.id), Some((_, Ok(s))) if s.short)
        {
            *p = Page::Short(browse::plain(v));
        }
        self.follow_shorts();
        let page = self.page();
        // Thumbnails decoded for the page left behind are let go: memory stays flat however
        // long the browsing (coming back fetches them again, quickly).
        if self.shown.as_ref() != Some(&page) {
            // A Short leads to the next, whose picture is wanted at once.
            if self.shown.as_ref().is_some_and(|s| !matches!((s, &page), (Page::Short(_), Page::Short(_)))) {
                self.ctx.forget_all_images();
            }
            self.shown = Some(page.clone());
            self.shown_at = Instant::now();
            self.clearing = None;
        }
        if matches!(page, Page::Home | Page::Search(_) | Page::Channel { .. } | Page::Playlist { .. } | Page::Feed(..)) && self.list_page.as_ref() != Some(&page) {
            self.enter_list(page.clone());
        }
        // MeeTune has the window: no video starts behind it.
        if self.tune.on {
            return;
        }
        if let Page::Watch(_) | Page::Short(_) = &page {
            self.upcoming = None;
        }
        // One that can't play says why on its watch page.
        if let Some(v) = self.upcoming.take_if(|v| matches!(self.streams.get(&v.id), Some((_, Err(_))))) {
            self.open(Page::Watch(v));
            return;
        }
        let wanted = if let Page::Watch(v) | Page::Short(v) = &page { Some(v) } else { self.upcoming.as_ref() };
        if let Some(v) = wanted.cloned() {
            self.fetch(&v.id);
            let playing = self.now.as_ref().is_some_and(|n| n.video.id == v.id);
            let waits = self.sliding() && !self.spare.as_ref().is_some_and(|s| s.ready(&v.id));
            if !playing && !waits && self.player.as_ref().is_some_and(|p| p.is_ok()) && matches!(self.streams.get(&v.id), Some((_, Ok(_)))) {
                let v = v.clone();
                self.play(&v, 0.0);
            } else if !playing
                && let Some(Ok(p)) = &self.player
                && !p.paused()
            {
                // The last one isn't heard while this one loads.
                p.set_paused(true);
            }
        }
    }

    fn append(&mut self, p: yt::Page, append: bool) {
        if !append {
            self.list.items.clear();
        }
        // The account's Home has them in a row of their own, as YouTube has: the feed's, these first.
        let home = self.list.browse && self.list_page == Some(Page::Home);
        let shorts = self.list.browse && !home || self.list.filters.shorts();
        let before = self.list.items.len();
        let mut at = if append { self.feed.items.len() } else { 0 };
        for mut v in p.items {
            if v.kind == Kind::Short && !shorts {
                if home && !self.feed.items.iter().any(|o| o.id == v.id) {
                    self.feed.items.insert(at, v);
                    at += 1;
                    continue;
                }
                // Home's topics are for videos.
                if matches!(self.list_page, Some(Page::Search(_))) && !self.list.shorts.items.iter().any(|o| o.id == v.id) {
                    if self.list.shorts.items.is_empty() {
                        self.list.shorts_from = before;
                    }
                    self.list.shorts.title = "Shorts".into();
                    self.list.shorts.items.push(v);
                }
                continue;
            }
            // A channel's own videos come without its name and picture.
            if let (true, Some(c)) = (v.channel.is_empty() && matches!(v.kind, Kind::Video | Kind::Short), &self.list.channel) {
                (v.channel, v.channel_id, v.avatar) = (c.title.clone(), c.id.clone(), c.avatar.clone());
            }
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
        if player.loaded() {
            queue::note(&mut self.left, &now.video.id, player.position(), player.duration());
        }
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
        if now.took.is_none() && player.loaded() && !player.loading() {
            now.took = Some(self.shown_at.elapsed());
        }
        if !now.logged
            && now.took.is_some()
            && let Some(decoder) = player.get_string("hwdec-current").filter(|d| pos > 1.0 && !d.is_empty())
        {
            now.logged = true;
            if self.yt.session.signed_in() {
                let (yt, id) = (self.yt.clone(), now.video.id.clone());
                tokio::spawn(async move {
                    if let Err(e) = yt.seen(&id).await {
                        log::warn!("history: {:#}", e);
                    }
                });
            }
            log::info!("{}: {}p, decoder {}, first picture after {} ms", now.video.id, now.height, decoder, now.took.unwrap_or_default().as_millis());
        }
        if self.settings.sponsorblock
            && player.loaded()
            && let Some((i, s)) = now.segments.iter().enumerate().find(|(i, s)| pos >= s.start && pos < s.end - 0.5 && !now.skipped.contains(i))
        {
            player.seek(s.end);
            now.toast = Some((trf!("Skipped {}", tr(&s.category.replace("selfpromo", "self promotion"))), self.ctx.input(|i| i.time)));
            now.skipped.insert(i);
        }
        if player.ended() && matches!(self.pages.last(), Some(Page::Short(_))) {
            // Shorts go round.
            player.seek(0.0);
            player.set_paused(false);
            return;
        }
        if matches!(self.sleep, Some(extras::Sleep::At(t)) if Instant::now() >= t) {
            self.sleep = None;
            self.countdown = None;
            player.set_paused(true);
        }
        let ended = player.ended();
        // Every time it ends: it may have been wound back.
        if ended && !std::mem::replace(&mut now.ended, ended) {
            if self.sleep.take_if(|s| *s == extras::Sleep::EndOfVideo).is_none() && (self.settings.autoplay || !self.queue.is_empty()) {
                self.over(Instant::now());
            }
        } else {
            now.ended = ended;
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
        // Its own Esc closes it; no other key reaches the video behind it.
        if self.keys_open {
            return;
        }
        if !egui::Popup::is_any_open(ctx) && ctx.memory(|m| m.is_above_modal_layer(egui::LayerId::background())) && extras::back_pressed(ctx) {
            self.back();
            return;
        }
        if self.tune.on {
            return self.tune_keys(ctx);
        }
        if let Page::Short(_) = self.page() {
            self.short_keys(ctx);
        }
        let pressed = |k: Key| extras::tapped(ctx, k);
        if self.countdown.is_some() && !egui::Popup::is_any_open(ctx) {
            if pressed(Key::Escape) {
                self.countdown = None;
                return;
            }
            // A button the keyboard is on takes it as its click.
            if pressed(Key::Enter) && ctx.memory(|m| m.focused().is_none()) {
                self.next_video();
                return;
            }
        }
        // One that closes a menu does only that.
        if pressed(Key::Escape) && !egui::Popup::is_any_open(ctx) {
            if self.fullscreen {
                self.set_fullscreen(false);
            } else if self.pip {
                self.toggle_pip();
            }
        }
        if pressed(Key::Slash) && !self.fullscreen {
            self.focus_search();
        }
        if pressed(Key::T) && !self.fullscreen && !self.pip && matches!(self.page(), Page::Watch(_)) {
            self.settings.cinema = !self.settings.cinema;
        }
        if self.now.is_none() {
            return;
        }
        if pressed(Key::F) {
            if self.pip {
                self.toggle_pip();
            }
            if !matches!(self.page(), Page::Watch(_) | Page::Short(_)) {
                let v = self.now.as_ref().map(|n| n.video.clone()).unwrap_or_default();
                self.open(Page::Watch(v));
            }
            self.set_fullscreen(!self.fullscreen);
        }
        if pressed(Key::I) && !self.pip {
            match (self.page(), &self.now) {
                (Page::Watch(_) | Page::Short(_), _) => self.leave_watch(),
                (_, Some(n)) => {
                    let v = n.video.clone();
                    self.open(Page::Watch(v));
                }
                _ => {}
            }
        }
        if pressed(Key::N) && extras::shifted(ctx) {
            self.next_video();
        }
        if pressed(Key::C) {
            self.toggle_captions();
        }
        self.player_keys(ctx);
    }

    /// On to `next`, wherever the video plays: the watch page or the mini player.
    fn go_on(&mut self, next: Video) {
        match self.pages.last_mut() {
            Some(Page::Short(_)) => self.short_step(1),
            Some(p @ Page::Watch(_)) => *p = Page::Watch(next),
            _ => self.upcoming = Some(next),
        }
    }

    fn apply_audio(&self) {
        if let Some(Ok(p)) = &self.player {
            self.apply_audio_to(p);
        }
    }

    fn apply_audio_to(&self, p: &mpv::Player) {
        p.set("volume", &format!("{:.0}", self.settings.volume));
        p.set("mute", if self.settings.muted { "yes" } else { "no" });
        p.set("speed", &format!("{}", self.settings.speed));
        self.apply_sound(p, false);
    }

    /// The video again from where it is, in the quality and sound now wanted.
    fn replay(&mut self) {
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
            && let Some(c) = pick_caption(s, &self.settings.caption)
        {
            p.add_subtitle(&c.url, &c.name);
        }
    }

    // ------------------------------------------------------------------ chrome

    /// Back and the search field, above the page.
    fn top_row(&mut self, ui: &mut Ui, rect: Rect) {
        let g = Glass::of(ui);
        let rect = self.account_button(ui, rect);
        let mut x = rect.left();
        if if self.tune.on { self.tune_can_back() } else { self.pages.len() > 1 } {
            if g.icon_button(&mut ui.new_child(UiBuilder::new().max_rect(rect)), icon::BACK, 44.0, false, "Back").clicked() {
                self.back();
            }
            x += 44.0 + GAP;
        }
        // In the middle, or as near as Back and the account at the right let it be.
        let w = 480.0f32.min(rect.right() - 60.0 - x);
        self.search_field(ui, Rect::from_min_size(pos2((rect.center().x - w / 2.0).max(x), rect.top()), vec2(w, rect.height())));
    }

    /// The rail: the pages, the pinned channels and Settings; `open` (0 to 1), their names too.
    fn rail(&mut self, ui: &mut Ui, open: f32) {
        if self.tune.on {
            return self.tune_rail(ui, open);
        }
        let g = Glass::of(ui);
        let page = self.page();
        let rect = ui.max_rect();
        let mut y = rect.top();
        if g.icon_button(ui, icon::RAIL, 44.0, false, if self.settings.rail_open { "Icons only" } else { "Show names" }).clicked() {
            self.settings.rail_open = !self.settings.rail_open;
        }
        y += 44.0 + PAD;
        let mut rows = vec![(icon::HOME, icon::HOME_FILL, "Home", Page::Home), (icon::SHORTS, icon::SHORTS_FILL, "Shorts", Page::Shorts)];
        if self.signed_in() {
            rows.extend(account::FEEDS.map(|(off, on, name, id)| (off, on, name, Page::Feed(name, id))));
        } else {
            rows.extend([(icon::BOOKMARK, icon::BOOKMARK_FILL, "Watch later", Page::Saved), (icon::HISTORY, icon::HISTORY, "History", Page::History)]);
        }
        rows.push((icon::DOWNLOAD, icon::DOWNLOAD, "Downloads", Page::Downloads));
        for (off, on, label, target) in rows {
            let here = page == target || (target == Page::Shorts && matches!(page, Page::Short(_)));
            let row = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 44.0));
            if rail_item(ui, &g, row, label, here, open, |ui, c, ink| paint_icon(ui, if here { on } else { off }, c, 22.0, ink)).clicked() {
                self.go(target);
            }
            y += 48.0;
        }
        let settings = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 44.0), rect.max);
        if rail_item(ui, &g, settings, "Settings", matches!(page, Page::Settings(_)), open, |ui, c, ink| {
            paint_icon(ui, icon::SETTINGS, c, 22.0, ink);
            if self.update.is_some() {
                ui.painter().circle_filled(c + vec2(9.0, -9.0), 4.0, g.accent);
            }
        }).clicked() {
            self.go(Page::Settings(""));
        }
        let tune = settings.translate(vec2(0.0, -48.0));
        self.flip_item(ui, &g, tune, open);
        let channels = self.pinned.clone();
        if channels.is_empty() {
            return;
        }
        y += PAD;
        let area = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), tune.top() - 8.0));
        if area.height() < 44.0 {
            return;
        }
        let mut picked = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(area));
        egui::ScrollArea::vertical().id_salt("channels").auto_shrink(false).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for v in &channels {
                let (row, _) = ui.allocate_exact_size(vec2(rect.width(), 44.0), Sense::hover());
                let here = matches!(&page, Page::Channel { id, .. } if *id == v.channel_id);
                let resp = ui.push_id(&v.channel_id, |ui| rail_item(ui, &g, row, &v.channel, here, open, |ui, c, _| avatar(ui, &v.avatar, &v.channel, c, 30.0))).inner;
                self.pin_menu(&resp, v);
                if open == 1.0 {
                    // Over the row, so it takes the click there.
                    let r = Rect::from_center_size(pos2(row.right() - 22.0, row.center().y), vec2(36.0, 36.0));
                    let off = named(ui.interact(r, ui.scope_id().with(("unpin", &v.channel_id)), Sense::click()), "Unpin from sidebar");
                    if ui.rect_contains_pointer(row) || off.has_focus() {
                        g.state(ui.painter(), r, 18.0, g.text, &off);
                        paint_icon(ui, icon::PIN, r.center(), 18.0, if off.hovered() { g.text } else { g.weak });
                    }
                    if off.on_hover_text(tr("Unpin from sidebar")).clicked() {
                        self.toggle_pin(v);
                    }
                }
                if resp.clicked() {
                    picked = Some(Page::Channel { id: v.channel_id.clone(), name: v.channel.clone() });
                }
            }
        });
        if let Some(p) = picked {
            self.go(p);
        }
    }

    fn pinned(&self, channel: &str) -> bool {
        self.pinned.iter().any(|c| c.channel_id == channel)
    }

    /// `v`'s channel onto the rail, after the ones there, or off it.
    fn toggle_pin(&mut self, v: &Video) {
        if self.pinned(&v.channel_id) {
            self.pinned.retain(|c| c.channel_id != v.channel_id);
        } else if !v.channel_id.is_empty() {
            self.pinned.push(Video { channel: v.channel.clone(), channel_id: v.channel_id.clone(), avatar: v.avatar.clone(), ..Default::default() });
        }
    }

    /// Pinning `v`'s channel, and its place among the pinned, with a right click on `resp`.
    fn pin_menu(&mut self, resp: &egui::Response, v: &Video) {
        resp.context_menu(|ui| {
            let at = self.pinned.iter().position(|c| c.channel_id == v.channel_id);
            if ui.button(tr(if at.is_some() { "Unpin from sidebar" } else { "Pin to sidebar" })).clicked() {
                self.toggle_pin(v);
                return;
            }
            let Some(at) = at else { return };
            if at > 0 && ui.button(tr("Move up")).clicked() {
                self.pinned.swap(at, at - 1);
            }
            if at + 1 < self.pinned.len() && ui.button(tr("Move down")).clicked() {
                self.pinned.swap(at, at + 1);
            }
        });
    }

    // ------------------------------------------------------------------ pages

    /// Does what was asked of a list's cards.
    fn act(&mut self, ui: &mut Ui, hits: Hits) {
        if let Some((id, (pic, clip))) = hits.hovered.as_ref().zip(hits.pic) {
            self.show_preview(ui, id, pic, clip);
        }
        self.hovering(hits.hovered, ui.input(|i| i.time));
        if let Some(v) = hits.save {
            self.toggle_saved(&v);
        }
        if let Some(v) = hits.keep {
            self.keep(&v, self.settings.max_height, 0);
        }
        if let Some((v, next)) = hits.queue {
            if next { self.queue_next(v) } else { self.queue_add(v) }
        }
        if let Some(v) = hits.open {
            self.queue.clear();
            self.open(match v.kind {
                Kind::Channel => Page::Channel { id: v.id, name: v.title },
                Kind::Playlist => Page::Playlist { id: v.id, title: v.title },
                Kind::Short => Page::Short(browse::plain(&v)),
                Kind::Video => Page::Watch(v),
            });
        }
    }

    fn library(&mut self, ui: &mut Ui, saved: bool) {
        let mut hits = Hits::default();
        egui::ScrollArea::vertical().id_salt(("library", saved)).auto_shrink(false).show(ui, |ui| {
            pad(ui, |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.set_min_height(44.0);
                    ui.label(RichText::new(tr(if saved { "Watch later" } else { "History" })).font(glass::bold(30.0)));
                    let list = if saved { &mut self.saved } else { &mut self.history };
                    if list.is_empty() {
                        return;
                    }
                    let now = ui.input(|i| i.time);
                    let left = self.clearing.map_or(0.0, |t| t + 4.0 - now);
                    let r = Glass::of(ui).tonal(ui, None, if left > 0.0 { "Clear all?" } else { "Clear all" });
                    if left > 0.0 {
                        ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
                    }
                    // A double click isn't an answer.
                    if r.clicked() && !r.double_clicked() {
                        if left > 0.0 {
                            list.clear();
                            self.clearing = None;
                            // Home suggested from what is gone now.
                            if !saved && self.chip == FOR_YOU {
                                self.chip = TOPICS[0].to_owned();
                                self.list_page = None;
                                self.kept.clear();
                            }
                        } else {
                            self.clearing = Some(now);
                            ui.ctx().request_repaint();
                        }
                    }
                });
                ui.add_space(14.0);
                if !saved && !self.history.is_empty() {
                    browse::only_track(ui, &mut self.only);
                }
                let items = if saved { self.saved.as_slice().into() } else { browse::only(&self.history, self.only) };
                grid(ui, &items, self.saved(), &mut hits);
                if items.is_empty() {
                    ui.weak(tr(if saved { "Videos you save show up here from a card's menu or the watch page." } else { ["Videos you watch show up here.", "No videos here yet.", "No Shorts here yet."][self.only] }));
                }
                self.end_space(ui);
            });
        });
        self.act(ui, hits);
    }

    /// A card held under the pointer for 150 ms has its video fetched, so a click plays at once.
    fn hovering(&mut self, id: Option<String>, now: f64) {
        let Some(id) = id else { return };
        if self.settings.card_glow {
            if !self.washes.contains_key(&id) && self.fetching.insert(format!("a{id}")) {
                self.fetch_wash(id.clone());
            }
            self.glow = Some((id.clone(), now));
        }
        match &self.hover {
            Some((h, since)) if *h == id => {
                if now - since > 0.15 {
                    self.fetch(&id);
                }
            }
            _ => {
                self.hover = Some((id, now));
                self.ctx.request_repaint_after(Duration::from_millis(160));
            }
        }
    }

    /// The window under everything, lit by the video being watched or the card under the pointer.
    fn light(&mut self, ui: &Ui, g: &Glass, win: Rect, watching: bool) {
        let now = ui.input(|i| i.time);
        let (every, mut picture, mut from, mut ease) = (AMBIENT[self.settings.ambient_speed.min(AMBIENT.len() - 1)].1, None, None, 0.35);
        if watching && self.settings.ambient {
            if let (Some(Ok(p)), Some(gl), Some(n)) = (&mut self.player, &self.gl, &self.now) {
                if now - self.ambient_at >= every && !p.loading() && !(p.paused() && self.ambient.is_some()) {
                    self.ambient_at = now;
                    self.ambient = p.colours(gl);
                }
                // Its thumbnail's until it shows.
                picture = self.ambient.as_ref().or(n.wash.as_ref());
            }
            (from, ease) = (Some(self.video_rect), (every as f32 * 1.2).max(0.35));
        } else {
            if self.tune.on {
                picture = self.tune.wash.as_ref().map(|w| &w.1).filter(|_| self.tune.kept.skin.colours);
            }
            // It stays between one card and the next.
            const HOLD: f64 = 0.4;
            if let Some((id, at)) = self.glow.as_ref().filter(|(_, at)| self.settings.card_glow && now - at < HOLD) {
                picture = self.washes.get(id).and_then(Option::as_ref).or(picture);
                ui.ctx().request_repaint_after(Duration::from_secs_f64(HOLD - (now - at)));
            }
        }
        self.backdrop.show(ui, g, win, picture, from, ease);
    }
}

impl eframe::App for App {
    /// A mouse's wheel glides. Shorts count its turns, Ctrl zooms, and motion may be turned off.
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        #[cfg(windows)]
        self.voice_esc(input);
        // egui takes every screen for one of 60 Hz: what moves would begin with a jump on a faster one.
        input.predicted_dt = 1.0 / self.hz;
        if matches!(self.pages.last(), Some(Page::Short(_))) || ctx.global_style().scroll_animation.duration.max == 0.0 {
            self.glide.touchpad = Default::default();
        } else if self.glide.step(input) {
            ctx.request_repaint();
        }
    }

    /// Here and not in `ui`: it runs minimised too, where the next video has to start as well.
    fn logic(&mut self, _: &egui::Context, frame: &mut eframe::Frame) {
        if self.hz_at.is_none_or(|at| at.elapsed() > Duration::from_secs(1)) {
            self.hz_at = Some(Instant::now());
            let hz = frame.winit_window().and_then(|w| w.current_monitor()?.refresh_rate_millihertz());
            self.hz = hz.map_or(60.0, |mhz| (mhz as f32 / 1000.0).clamp(24.0, 1000.0));
        }
        self.pump();
        self.follow_playback();
        self.tune_follow();
        #[cfg(windows)]
        self.mind_voice();
        let ended = matches!(&self.player, Some(Ok(p)) if p.ended());
        self.count_down(ended, Instant::now());
        self.tell_phones();
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tune_switch(&ctx);
        self.tune_player(&ctx);
        // mpv starts with the first video looked at, held, or opened.
        let wants_player = self.hover.is_some() || self.upcoming.is_some() || matches!(self.page(), Page::Watch(_) | Page::Shorts | Page::Short(_) | Page::Settings(_));
        if self.player.is_none() && wants_player {
            self.player = Some(mpv::Player::new(&ctx));
            self.apply_audio();
            // The video waiting for it.
            ctx.request_repaint();
        }
        if let (Some(Ok(p)), Some(gl)) = (&mut self.player, &self.gl) {
            p.attach(gl, frame);
        }
        // Once the first Short plays, so it isn't held up.
        if self.spare.is_none()
            && (self.previewed().is_some() || matches!(self.page(), Page::Short(_)) && self.now.as_ref().is_some_and(|n| n.took.is_some()))
            && let (Some(Ok(_)), Some(gl), Ok(mut p)) = (&self.player, &self.gl, mpv::Player::new(&ctx))
        {
            p.attach(gl, frame);
            self.spare = Some(shorts::Spare::new(p));
        }
        self.show_icon(&ctx, frame);
        #[cfg(windows)]
        self.place_embed(&ctx, frame);
        self.note_window(&ctx);
        self.sound_panel(&ctx);
        self.keys(&ctx);
        self.overlays(&ctx);
        // MeeTune is laid out as Home is.
        let page = if self.tune.on { Page::Home } else { self.page() };
        let g = Glass::of(ui);
        let win = ctx.content_rect();
        // Closed while minimised, it was saved with no size: smaller than it can be made by hand.
        // Closed in picture in picture, it was saved as that.
        if win.width() < 500.0 && ctx.cumulative_frame_nr() < 20 && ctx.input(|i| i.viewport().minimized) != Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(1360.0, 860.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(60.0, 40.0)));
        }
        if self.pip {
            self.pip_view(ui, win);
            return;
        }
        if self.fullscreen {
            ui.painter().rect_filled(win, 0.0, Color32::BLACK);
            match &page {
                Page::Short(v) => {
                    if self.settings.ambient {
                        // On black in either theme, as full screen is.
                        self.light(ui, &Glass { base: Color32::BLACK, ..glass::of(true) }, win, true);
                    }
                    self.short_video(ui, v, win, win, None);
                }
                _ => self.player_view(ui, win),
            }
            return;
        }
        let watching = matches!(page, Page::Watch(_));
        let cinema = self.settings.cinema && watching;
        // Theater view is plain: its band is black.
        self.light(ui, &g, win, (watching && !cinema) || matches!(page, Page::Short(_)));
        #[cfg(windows)]
        self.colour_title_bar(&ctx, frame, &g);
        let backdrop = std::mem::take(&mut self.backdrop);
        self.search_glow.frame(ui, self.settings.search_glow);
        // Over a page's cards, but under a video and its controls.
        let video = matches!(page, Page::Watch(_) | Page::Short(_));
        if video {
            self.search_glow.edges(ui.painter(), win);
        }

        let mut area = win.shrink(GAP);
        let opened = ctx.animate_bool_with_time_and_easing(egui::Id::unique("rail-open"), self.settings.rail_open, if glass::tune().still { 0.0 } else { 0.32 }, egui::emath::easing::cubic_out);
        if !cinema {
            // A small window has no room for the names beside a Short.
            let open = if watching || (win.width() < 1000.0 && matches!(page, Page::Short(_))) { 0.0 } else { opened };
            let (rail, rest) = area.split_left_right_at_x(area.left() + egui::lerp(44.0..=RAIL_W, open));
            bare(ui, "rail", rail, |ui| self.rail(ui, open));
            area = rest.with_min_x(rest.left() + GAP);
        }
        let mut side = None;
        if watching && !cinema && win.width() >= watch::SIDE_FROM {
            let (rest, s) = area.split_left_right_at_x(area.right() - watch::SIDE_W);
            side = Some(s);
            area = rest.with_max_x(rest.right() - GAP);
        }
        self.top_row(ui, area.with_max_y(area.top() + 44.0));
        area.min.y += 44.0 + GAP;
        area.max.y = win.bottom();
        if let (true, Page::Watch(v)) = (cinema, &page) {
            // Theater view: edge to edge, no panel.
            let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_x_y_ranges(win.x_range(), area.top()..=win.bottom())));
            child.set_clip_rect(child.max_rect());
            self.cinema_page(&mut child, v);
            self.backdrop = backdrop;
            return;
        }
        bare(ui, "page", area, |ui| match &page {
            Page::Home if self.tune.on => self.tune_page(ui),
            Page::Home => self.home(ui),
            Page::Search(q) => self.search_page(ui, q),
            Page::Playlist { title, .. } => self.playlist_page(ui, title),
            Page::Feed(name, _) => self.list_view(ui, |app, ui, _| {
                pad(ui, |ui| {
                    ui.add_space(20.0);
                    ui.heading(tr(name));
                    ui.add_space(14.0);
                    if *name == "History" {
                        browse::only_track(ui, &mut app.only);
                    }
                });
            }),
            Page::Watch(v) => self.watch_page(ui, v, side.is_some(), &backdrop),
            Page::Shorts => self.shorts_wait(ui),
            Page::Short(v) => self.short_page(ui, v, &backdrop),
            Page::Channel { name, .. } => self.channel_page(ui, name),
            Page::Saved => self.library(ui, true),
            Page::History => self.library(ui, false),
            Page::Downloads => self.downloads_page(ui),
            Page::Settings(part) => self.settings_page(ui, part),
        });
        if !watching && !matches!(page, Page::Short(_)) {
            backdrop.fade_top(ui.painter(), area);
        }
        if let (Some(rect), Page::Watch(v)) = (side, &page) {
            bare(ui, "side", rect, |ui| self.side_panel(ui, v));
            backdrop.fade_top(ui.painter(), rect.with_min_y(rect.top() + watch::TABS_H));
        }
        if !video {
            self.search_glow.edges(ui.painter(), win);
        }
        self.backdrop = backdrop;
        if self.tune.on {
            self.tune_bar(&ctx, area);
        } else if !watching && !matches!(page, Page::Short(_)) {
            self.mini_player(&ctx);
            self.tune_pill(&ctx);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let [tube, tune] = self.tune.recents(&self.recent);
        for (key, value) in [("history", serde_json::to_string(&self.history)), ("saved", serde_json::to_string(&self.saved)), ("pinned", serde_json::to_string(&self.pinned)), ("left", serde_json::to_string(&self.left)), ("recent", serde_json::to_string(tube)), ("meetune_recent", serde_json::to_string(tune)), ("meetune", serde_json::to_string(&self.tune.kept)), ("downloads", serde_json::to_string(&self.downloads.items)), ("settings", serde_json::to_string(&self.settings))] {
            if let Ok(v) = value {
                storage.set_string(key, v);
            }
        }
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let Some(Ok(p)) = &mut self.player {
            p.destroy(gl);
        }
        if let Some(s) = &mut self.spare {
            s.player.destroy(gl);
        }
        self.tune.destroy(gl);
    }
}

// ---------------------------------------------------------------------- widgets

/// `add`, in from the panel's sides.
fn pad<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(PAD as i8, 0)).show(ui, add).inner
}

/// Draws `add` in `rect`, and nothing outside it.
fn bare(ui: &mut Ui, id: &str, rect: Rect, add: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child);
}

/// A row of the rail: what `mark` draws, and the label as far as the rail is `open`.
fn rail_item(ui: &mut Ui, g: &Glass, rect: Rect, label: &str, on: bool, open: f32, mark: impl FnOnce(&Ui, egui::Pos2, Color32)) -> egui::Response {
    let resp = named(ui.interact(rect, ui.scope_id().with(("rail", label)), Sense::click()), label);
    if on {
        ui.painter().rect_filled(rect, 22.0, g.hov);
    }
    g.state(ui.painter(), rect, 22.0, g.text, &resp);
    let ink = if on || resp.hovered() { g.text } else { g.weak };
    mark(ui, pos2(rect.left() + 22.0, rect.center().y), ink);
    if open == 0.0 {
        return resp.on_hover_text(tr(label));
    }
    // The names come in from the left, one after another down the rail.
    let t = (open * 1.6 - (rect.top() / 1200.0).min(0.6)).clamp(0.0, 1.0);
    let mut job = LayoutJob::simple_singleline(tr(label).to_owned(), glass::semibold(14.0), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(RAIL_W - 90.0);
    let galley = ui.painter().layout_job(job);
    let at = pos2(rect.left() + 50.0 - 14.0 * (1.0 - t), rect.center().y - galley.size().y / 2.0);
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).add(egui::epaint::TextShape::new(at, galley, ink).with_opacity_factor(t));
    resp
}

/// A channel's round picture, over its first letter until (or unless) there is one.
fn avatar(ui: &Ui, url: &str, name: &str, center: egui::Pos2, size: f32) {
    const COLOURS: [Color32; 5] = [Color32::from_rgb(0xFF, 0x6F, 0xB1), Color32::from_rgb(0xFF, 0x9A, 0x62), Color32::from_rgb(0x4E, 0xC9, 0xC0), Color32::from_rgb(0xE6, 0xBC, 0x7E), Color32::from_rgb(0xA7, 0x8B, 0xFA)];
    ui.painter().circle_filled(center, size / 2.0, COLOURS[name.bytes().map(usize::from).sum::<usize>() % COLOURS.len()]);
    let letter: String = name.chars().find(|c| c.is_alphanumeric()).into_iter().flat_map(char::to_uppercase).collect();
    ui.painter().text(center, Align2::CENTER_CENTER, letter, glass::semibold(size * 0.42), INK);
    if !url.is_empty() {
        browse::fade_in(ui, url, browse::FULL_UV, Rect::from_center_size(center, vec2(size, size)), (size / 2.0) as u8, Color32::TRANSPARENT);
    }
}

/// What the pointer did on a list's cards.
#[derive(Default)]
struct Hits {
    open: Option<Video>,
    /// Onto Watch later, or off it.
    save: Option<Video>,
    /// Into the queue; true: at its front.
    queue: Option<(Video, bool)>,
    /// Onto the disk.
    keep: Option<Video>,
    hovered: Option<String>,
    /// The picture of the card under the pointer, and the part of the window it may be in.
    pic: Option<(Rect, Rect)>,
}

/// Cards in as many columns as fit. `saved` is what Watch later holds.
fn grid(ui: &mut Ui, items: &[Video], saved: &[Video], hits: &mut Hits) {
    let w = ui.available_width();
    let card_w = browse::card_width(w, items);
    let cols = ((w + CARD_GAP) / (card_w + CARD_GAP)).round() as usize;
    for row in items.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            for v in row {
                card(ui, v, card_w, saved, hits);
            }
        });
        ui.add_space(CARD_GAP);
    }
}

fn card(ui: &mut Ui, v: &Video, w: f32, saved: &[Video], hits: &mut Hits) {
    let g = Glass::of(ui);
    let thumb_h = browse::picture_height(v.kind == Kind::Short, w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, thumb_h + CARD_TEXT), Sense::click());
    if !ui.is_rect_visible(rect) {
        covers::ahead(ui, &cover(ui, v, w).0, rect);
        return;
    }
    let resp = named(resp, &v.title);
    // Not `hovered`: the menu's button is part of the card.
    if resp.contains_pointer() && matches!(v.kind, Kind::Video | Kind::Short) {
        hits.hovered = Some(v.id.clone());
        hits.pic = Some((rect.with_max_y(rect.top() + thumb_h), ui.clip_rect()));
    }
    browse::quiet_hover(ui, &g, rect.expand(8.0), glass::radius() + 4.0, &resp);
    if resp.clicked() {
        hits.open = Some(v.clone());
    }
    let pic = Rect::from_min_size(rect.min, vec2(w, thumb_h));
    if v.kind == Kind::Channel {
        // As round as on its page, its name under it in the middle.
        avatar(ui, &v.pic, &v.title, pic.center(), thumb_h * 0.86);
        let mut text = ui.new_child(UiBuilder::new().max_rect(rect.with_min_y(pic.bottom() + 12.0)).layout(Layout::top_down(Align::Center)));
        text.style_mut().interaction.selectable_labels = false;
        text.spacing_mut().item_spacing.y = 3.0;
        text.add(egui::Label::new(RichText::new(&v.title).font(glass::semibold(15.0)).color(g.text)).truncate());
        text.add(egui::Label::new(RichText::new(&v.meta).color(g.weak).size(13.0)).truncate());
        return;
    }
    thumb(ui, v, pic, glass::radius() as u8);
    let top = rect.top() + thumb_h + 12.0;
    let mut text = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right() - 34.0, rect.bottom()))).layout(Layout::top_down(Align::Min)));
    // Text that can be selected would take the card's clicks.
    text.style_mut().interaction.selectable_labels = false;
    text.spacing_mut().item_spacing.y = 3.0;
    text.label(title_job(&text, &v.title, 15.0, g.text));
    browse::byline(&mut text, &g, v, hits);
    let dots = Rect::from_min_size(pos2(rect.right() - 30.0, top - 4.0), vec2(32.0, 32.0));
    card_menu(ui, v, saved, hits, &resp, dots);
}

/// The dots at `dots`, shown while the card `resp` is under the pointer, and their menu.
fn card_menu(ui: &mut Ui, v: &Video, saved: &[Video], hits: &mut Hits, resp: &egui::Response, dots: Rect) {
    let g = Glass::of(ui);
    // Over the card, so its clicks are its own.
    let more = named(ui.interact(dots, resp.id.with("more"), Sense::click()), "More options");
    g.state(ui.painter(), dots, 16.0, g.text, &more);
    if resp.contains_pointer() || more.has_focus() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&more)) {
        paint_icon(ui, icon::MORE, dots.center(), 20.0, g.weak);
    }
    egui::Popup::menu(&more).show(|ui| {
        let list = v.kind == Kind::Playlist;
        let url = format!("https://www.youtube.com/{}={}", if list { "playlist?list" } else { "watch?v" }, v.id);
        if !list {
            if ui.button(tr("Play next")).clicked() {
                hits.queue = Some((v.clone(), true));
            }
            if ui.button(tr("Add to queue")).clicked() {
                hits.queue = Some((v.clone(), false));
            }
        }
        if !list && ui.button(tr(if saved.iter().any(|s| s.id == v.id) { "Remove from Watch later" } else { "Watch later" })).clicked() {
            hits.save = Some(v.clone());
        }
        if !list && v.length != "LIVE" && ui.button(tr("Download")).clicked() {
            hits.keep = Some(v.clone());
        }
        if ui.button(tr("Open in browser")).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
        }
        if ui.button(tr("Copy link")).clicked() {
            ui.ctx().copy_text(url);
        }
    });
}

/// The picture for `v` at `w` points wide, and the part of it to show.
fn cover(ui: &Ui, v: &Video, w: f32) -> (String, Rect) {
    if v.pic.is_empty() { v.thumb_at(w * ui.ctx().pixels_per_point()) } else { (v.pic.clone(), browse::FULL_UV) }
}

fn length_text(v: &Video) -> String {
    if v.length == "LIVE" { tr("Live").to_uppercase() } else { v.length.clone() }
}

fn thumb(ui: &mut Ui, v: &Video, rect: Rect, radius: u8) {
    let (url, uv) = cover(ui, v, rect.width());
    let uv = if v.pic.is_empty() { uv } else { shorts::cover(ui, &url, rect) };
    let shown = browse::picture(ui, &url, uv, rect, radius);
    if !v.length.is_empty() {
        let galley = ui.painter().layout_no_wrap(length_text(v), glass::semibold(12.0), Color32::WHITE);
        let badge = Rect::from_min_size(rect.right_bottom() - galley.size() - vec2(22.0, 12.0), galley.size() + vec2(16.0, 6.0));
        let badge = if v.kind == Kind::Playlist { badge.with_min_x(badge.left() - 18.0) } else { badge };
        let part = |p: egui::Pos2| pos2((p.x - rect.left()) / rect.width(), (p.y - rect.top()) / rect.height());
        let soft = covers::soft_of(ui.ctx(), &url).map(|tex| (tex, Rect::from_min_max(part(badge.min), part(badge.max)), shown));
        glass::pill(ui.painter(), soft, badge, v.length == "LIVE");
        if v.kind == Kind::Playlist {
            paint_icon(ui, icon::PLAYLIST, badge.left_center() + vec2(15.0, 0.5), 14.0, Color32::WHITE);
        }
        ui.painter().galley(badge.max - galley.size() - vec2(8.0, 3.0), galley, Color32::WHITE);
    }
}

fn title_job(ui: &Ui, title: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::simple(title.to_owned(), glass::semibold(size), color, ui.available_width());
    job.wrap.max_rows = 2;
    job
}

/// The captions called `name`, else English, else whatever there is.
fn pick_caption<'a>(s: &'a Streams, name: &str) -> Option<&'a yt::Caption> {
    s.captions.iter().find(|c| c.name == name).or(s.captions.iter().find(|c| c.lang == "en")).or(s.captions.first())
}

/// `v` with the title, channel and avatar the watch page knows.
fn filled(v: &Video, w: &Watch) -> Video {
    // It names no one channel for a video that several share.
    let (channel, channel_id) = if w.channel.is_empty() { (&v.channel, &v.channel_id) } else { (&w.channel, &w.channel_id) };
    Video { title: w.title.clone(), channel: channel.clone(), channel_id: channel_id.clone(), avatar: w.avatar.clone(), ..v.clone() }
}

/// The video's picture, a few pixels' worth.
async fn ambient(http: &reqwest::Client, id: &str) -> anyhow::Result<egui::ColorImage> {
    let bytes = http.get(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")).timeout(Duration::from_secs(8)).send().await?.error_for_status()?.bytes().await?;
    let img = image::load_from_memory(&bytes)?.resize_exact(16, 9, image::imageops::FilterType::Triangle).to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied([16, 9], img.as_raw()))
}

fn short(n: u64) -> String {
    let tenth = |v: f64| format!("{v:.1}").trim_end_matches(".0").to_owned();
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => trf!("{}K", tenth(n as f64 / 1e3)),
        _ => trf!("{}M", tenth(n as f64 / 1e6)),
    }
}

/// The page of the video or the Short that `s` links to.
fn linked(s: &str) -> Option<Page> {
    let v = Video { id: video_id(s)?, short: s.contains("/shorts/"), ..Default::default() };
    Some(if v.short { Page::Short(v) } else { Page::Watch(v) })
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
    fn old_settings_load() {
        let s: super::Settings = serde_json::from_str(r#"{"volume":40.0,"theme":2}"#).unwrap();
        assert_eq!((s.volume, s.theme, s.accent, s.cinema), (40.0, 2, [0xF2, 0x1F, 0x2B], false));
        assert_eq!((s.accent_from_video, s.rail_open, s.mini_corner), (true, false, 3));
        assert!(s.look == Default::default());
        let s: super::Settings = serde_json::from_str(r#"{"look":{"radius":4}}"#).unwrap();
        assert_eq!((s.volume, s.look.radius, s.look.mini_scale()), (100.0, 4, 1.0));
    }

    #[test]
    fn links_and_ids() {
        for s in ["aqz-KE-bpKQ", "https://www.youtube.com/watch?v=aqz-KE-bpKQ&t=3", "https://youtu.be/aqz-KE-bpKQ?si=x", "youtube.com/shorts/aqz-KE-bpKQ"] {
            assert_eq!(super::video_id(s).as_deref(), Some("aqz-KE-bpKQ"), "{s}");
        }
        assert_eq!(super::video_id("lofi"), None);
        assert!(matches!(super::linked("youtube.com/shorts/aqz-KE-bpKQ"), Some(super::Page::Short(_))));
    }

    #[test]
    fn short_counts() {
        assert_eq!([super::short(999), super::short(1_000), super::short(25_300), super::short(4_200_000)], ["999", "1K", "25.3K", "4.2M"]);
    }
}
