//! MeeTune: YouTube Music in MeeTube's window, with its own search, pages and player. This is what
//! it knows and plays, and the switch between the two; `meetune_ui` draws it.

use super::*;
use crate::sound::{Chain, Sound};
use crate::yt_music::{self as ym, Song};

/// A song's lines, and when each is sung.
type Words = Vec<(f64, String)>;
/// The library's tabs, and their pages.
pub(super) const LIBRARY: [(&str, &str); 4] = [("Playlists", "FEmusic_liked_playlists"), ("Albums", "FEmusic_liked_albums"), ("Artists", "FEmusic_library_corpus_track_artists"), ("History", "FEmusic_history")];
/// Songs that failed one after another before it stops trying the next.
const FAILS_MAX: usize = 3;
/// How long each half of the switch takes, as on the phone.
const LEAVE: f64 = 0.19;
const ARRIVE: f64 = 0.16;

/// What is there again when MeeTube next starts.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Kept {
    pub(super) queue: Vec<Song>,
    pub(super) at: usize,
    pub(super) pos: f64,
    pub(super) repeat: Repeat,
    /// Goes on with the last song's radio.
    pub(super) autoplay: bool,
    /// The middle of the pill, as parts of the window.
    pub(super) pill: Option<[f32; 2]>,
    pub(super) skin: super::meetune_look::Skin,
}

impl Default for Kept {
    fn default() -> Self {
        Self { queue: Vec::new(), at: 0, pos: 0.0, repeat: Repeat::Off, autoplay: true, pill: None, skin: Default::default() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum View {
    Home,
    Explore,
    Library,
    Search(String),
    Settings,
    Page { id: String, params: String, title: String },
}

/// A view opened, and what came for it.
pub(super) struct Shown {
    pub(super) key: u64,
    pub(super) view: View,
    /// Which of its chips, filters or tabs is picked.
    pub(super) chip: usize,
    pub(super) chips: Vec<(String, String)>,
    pub(super) page: Option<ym::Page>,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
}

pub(super) enum Got {
    /// The page of the view `0`; true: more of it.
    Page(u64, bool, anyhow::Result<ym::Page>),
    Streams(String, anyhow::Result<Streams>),
    Hls(String, anyhow::Result<Streams>),
    /// Songs for the queue of turn `0`: a list to play (shuffled?), or a radio to go on with.
    List(u64, Option<bool>, anyhow::Result<Vec<Song>>),
    Lyrics(String, anyhow::Result<Words>),
    Wash(String, Option<egui::ColorImage>),
    /// A like that was sent for a song, and what it was before.
    Liked(String, bool, anyhow::Result<()>),
}

pub(super) enum Act {
    /// These, from this one on.
    Play(Vec<Song>, usize),
    Shuffled(Vec<Song>),
    /// A song, then its radio.
    Song(Song),
    /// A whole list, by its id; true: shuffled.
    List(String, bool),
    Jump(usize),
    Remove(usize),
    /// Into the queue; true: next.
    Queue(Song, bool),
    Open(View),
    Chip(usize),
    Watch(Song),
    Like(String),
    Subscribe(String, bool),
    SignIn,
    Retry,
    Toggle,
    Next,
    Prev,
    Seek(f64),
    Volume(f64),
    Mute,
    Shuffle,
    Repeat,
    Autoplay,
    /// The pointer is on this cover: the window glows in its colours.
    Glow(String),
    /// The large player, on this tab; again: closed.
    Player(usize),
}

#[derive(Default)]
pub(super) struct MeeTune {
    /// It has the window, not MeeTube.
    pub(super) on: bool,
    pub(super) kept: Kept,
    /// The search field's of whichever of the two hasn't the window.
    query: String,
    recent: Vec<String>,
    suggest: browse::Suggest,
    pub(super) views: Vec<Shown>,
    next_key: u64,
    /// Whether `views` were fetched for an account.
    pub(super) signed: bool,
    player: Option<Result<mpv::Player, String>>,
    /// The filters are all in this libmpv.
    whole: bool,
    /// It is to be heard, now or once it is here.
    pub(super) playing: bool,
    /// Something played since the start: there is a pill in MeeTube.
    pub(super) started: bool,
    /// The song the player has.
    loaded: String,
    streams: HashMap<String, (Instant, Result<Streams, String>)>,
    asked: HashSet<String>,
    fails: usize,
    /// Goes up with every new queue: an answer for the last one is late.
    turn: u64,
    /// The song whose radio was last asked for, and whether it is on its way.
    radio: (String, bool),
    seen: String,
    /// The volume, the mute, the sound and the song's loudness the player was given.
    heard: Option<(f64, bool, Sound, f64)>,
    chain: Option<Chain>,
    unkept: Option<Instant>,
    /// A video was playing, last frame.
    video: bool,
    /// The song's lines, once asked for; none: they didn't load.
    pub(super) lyrics: Option<(String, Option<Words>)>,
    /// The cover's colours, by song.
    pub(super) wash: Option<(String, egui::ColorImage)>,
    /// The large player, and its tab.
    pub(super) open: bool,
    pub(super) tab: usize,
    /// The line the lyrics are on.
    pub(super) line: Option<usize>,
    /// The switch: since when this half of it runs, and whether it is the second.
    flip: Option<(Option<f64>, bool)>,
    /// The page to open in MeeTube once it has the window.
    after: Option<Page>,
}

impl MeeTune {
    pub(super) fn new(kept: Option<String>, recent: Option<String>) -> Self {
        let mut kept: Kept = kept.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        kept.at = kept.at.min(kept.queue.len().saturating_sub(1));
        Self { kept, recent: recent.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(), ..Default::default() }
    }

    pub(super) fn song(&self) -> Option<&Song> {
        self.kept.queue.get(self.kept.at)
    }

    /// The player, while it has the song shown.
    pub(super) fn player(&self) -> Option<&mpv::Player> {
        self.player.as_ref()?.as_ref().ok().filter(|_| self.song().is_some_and(|s| s.id == self.loaded))
    }

    /// Where the song is, and how long it is.
    pub(super) fn clock(&self) -> (f64, f64) {
        let known = self.song().map_or(0.0, |s| secs(&s.length));
        match self.player().filter(|p| p.loaded()) {
            Some(p) => (p.position(), if p.duration() > 0.0 { p.duration() } else { known }),
            None => (self.kept.pos, known),
        }
    }

    /// Another place in the queue; false: there is none that way.
    fn step(&mut self, by: isize) -> bool {
        let n = self.kept.queue.len();
        let to = match self.kept.at.checked_add_signed(by) {
            Some(to) if to < n => to,
            _ if self.kept.repeat == Repeat::All && n > 0 => if by > 0 { 0 } else { n - 1 },
            _ => return false,
        };
        self.jump(to);
        true
    }

    fn jump(&mut self, to: usize) {
        (self.kept.at, self.kept.pos, self.line) = (to, 0.0, None);
        // The same song again, or another place of it.
        if self.song().is_some_and(|s| s.id == self.loaded) {
            self.loaded.clear();
        }
    }

    /// The radio's songs that aren't in the queue already, at its end.
    fn extend(&mut self, songs: Vec<Song>) {
        let had: HashSet<String> = self.kept.queue.iter().map(|s| s.id.clone()).collect();
        self.kept.queue.extend(songs.into_iter().filter(|s| !had.contains(&s.id)));
        // What played long ago leaves, or it would grow for ever.
        let old = self.kept.at.saturating_sub(100);
        self.kept.queue.drain(..old);
        self.kept.at -= old;
    }

    fn like(&mut self, id: &str, on: bool) {
        self.kept.queue.iter_mut().filter(|s| s.id == id).for_each(|s| s.liked = on);
    }

    /// The two lists of searches as they are to be kept: MeeTube's, then MeeTune's.
    pub(super) fn recents<'a>(&'a self, field: &'a Vec<String>) -> [&'a Vec<String>; 2] {
        if self.on { [&self.recent, field] } else { [field, &self.recent] }
    }

    pub(super) fn destroy(&mut self, gl: Option<&glow::Context>) {
        if let Some(Ok(p)) = &mut self.player {
            p.destroy(gl);
        }
    }
}

/// "3:22" in seconds.
fn secs(s: &str) -> f64 {
    s.split(':').fold(0.0, |t, p| t * 60.0 + p.parse::<f64>().unwrap_or(0.0))
}

fn shuffled(mut songs: Vec<Song>) -> Vec<Song> {
    use std::hash::BuildHasher;
    let by = std::hash::RandomState::new();
    songs.sort_by_cached_key(|s| by.hash_one(&s.id));
    songs
}

impl App {
    // ------------------------------------------------------------------ the switch

    /// To the other of the two. Pressed again on the way, nothing.
    pub(super) fn flip(&mut self) {
        if self.tune.flip.is_none() {
            self.tune.flip = Some((None, false));
            self.ctx.request_repaint();
        }
    }

    /// Goes through the switch: what leaves blurs away, what comes clears up. Before the window is drawn.
    pub(super) fn tune_switch(&mut self, ctx: &egui::Context) {
        let Some((since, second)) = self.tune.flip else { return };
        if glass::tune().still {
            self.tune.flip = None;
            return self.swap();
        }
        let now = ctx.input(|i| i.time);
        // The first frame of the other one takes a while; its time starts after it.
        let since = since.unwrap_or(now);
        let t = ((now - since) / if second { ARRIVE } else { LEAVE }).min(1.0) as f32;
        self.tune.flip = Some((Some(since), second));
        if t >= 1.0 && second {
            self.tune.flip = None;
            return;
        }
        if t >= 1.0 {
            self.tune.flip = Some((None, true));
            self.swap();
        }
        let far = if second { (1.0 - t) * (1.0 - t) } else { t * t };
        let win = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("flip")));
        // Four times smaller by this and back is a blur of about 22 points at its most.
        let by = (22.0 * far * ctx.pixels_per_point()).max(1.0).powf(0.25);
        if by > 1.02 {
            let blur = eframe::egui_glow::CallbackFn::new(move |info, painter| blur(painter.gl(), info.screen_size_px, by));
            p.add(egui::PaintCallback { rect: win, callback: Arc::new(blur) });
        }
        p.rect_filled(win, 0.0, glass::of(ctx.global_style().visuals.dark_mode).base.gamma_multiply(0.75 * far));
        ctx.request_repaint();
    }

    fn swap(&mut self) {
        let t = &mut self.tune;
        t.on = !t.on;
        std::mem::swap(&mut self.query, &mut t.query);
        std::mem::swap(&mut self.recent, &mut t.recent);
        std::mem::swap(&mut self.suggest, &mut t.suggest);
        (self.suggest.open, self.sound.open) = (false, false);
        (self.hover, self.glow, self.preview) = (None, None, None);
        if self.tune.on {
            self.hush_video();
            if self.tune.views.is_empty() {
                self.tune_go(View::Home);
            }
        } else if let Some(page) = self.tune.after.take() {
            if matches!(page, Page::Settings(_)) { self.go(page) } else { self.open(page) }
        }
        self.apply_accent();
    }

    /// To MeeTube, on `page`.
    pub(super) fn tune_leave_for(&mut self, page: Page) {
        self.tune.after = Some(page);
        // On its way out already, it takes the page along.
        if !matches!(self.tune.flip, Some((_, false))) {
            self.tune.flip = Some((None, false));
            self.ctx.request_repaint();
        }
    }

    /// Opens `page` in MeeTube, which gets the window first if MeeTune has it or is about to.
    pub(super) fn open_there(&mut self, page: Page) {
        if self.tune.on {
            return self.tune_leave_for(page);
        }
        self.tune.flip = None;
        self.open(page);
    }

    /// YouTube's own player is on show, which only YouTube's page can pause.
    fn embedded(&self) -> bool {
        #[cfg(windows)]
        return matches!(&self.embed, Some((_, Some(_))));
        #[cfg(not(windows))]
        false
    }

    /// The video stops for the music; it isn't followed by the next one either.
    pub(super) fn hush_video(&mut self) {
        (self.countdown, self.upcoming, self.tune.video) = (None, None, self.embedded());
        if let Some(Ok(p)) = &self.player
            && !p.paused()
        {
            p.set_paused(true);
        }
    }

    // ------------------------------------------------------------------ views

    /// A view from the rail: the stack starts again from Home.
    pub(super) fn tune_go(&mut self, view: View) {
        self.tune.open = false;
        if view == View::Home && self.tune.views.len() == 1 {
            self.tune.views.clear();
        }
        self.tune.views.truncate(1);
        if self.tune.views.is_empty() {
            self.tune_open(View::Home);
        }
        if view != View::Home {
            self.tune_open(view);
        }
    }

    fn tune_open(&mut self, view: View) {
        self.tune.open = false;
        if self.tune.views.last().is_none_or(|v| v.view != view) {
            self.tune.next_key += 1;
            self.tune.views.push(Shown { key: self.tune.next_key, view, chip: 0, chips: Vec::new(), page: None, loading: false, error: None });
        }
    }

    pub(super) fn tune_can_back(&self) -> bool {
        self.tune.open || self.tune.views.len() > 1
    }

    pub(super) fn tune_back(&mut self) {
        if !std::mem::take(&mut self.tune.open) && self.tune.views.len() > 1 {
            self.tune.views.pop();
        }
    }

    pub(super) fn tune_search(&mut self, q: &str) {
        let q = q.trim();
        self.suggest.open = false;
        self.ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique("search")));
        if q.is_empty() {
            return;
        }
        self.query = q.to_owned();
        self.recent.retain(|r| r != q);
        self.recent.insert(0, q.to_owned());
        self.recent.truncate(browse::RECENT_MAX);
        self.search_glow.opened(&self.ctx);
        self.tune_open(View::Search(q.to_owned()));
    }

    /// Fetches what the view on show needs, or (`more`) what comes after it.
    pub(super) fn tune_load(&mut self, more: bool) {
        // Another account, another library and Home.
        if std::mem::replace(&mut self.tune.signed, self.yt.session.signed_in()) != self.tune.signed {
            self.tune.views.iter_mut().for_each(|v| (v.page, v.error) = (None, None));
            if !self.tune.signed {
                self.tune.kept.queue.iter_mut().for_each(|s| s.liked = false);
            }
        }
        let signed = self.tune.signed;
        let Some(v) = self.tune.views.last_mut() else { return };
        if v.loading || (!more && (v.page.is_some() || v.error.is_some())) || (v.view == View::Library && !signed) || v.view == View::Settings {
            return;
        }
        let next = v.page.as_ref().and_then(|p| p.next.clone());
        if more && next.is_none() {
            return;
        }
        v.loading = true;
        let (yt, key, chip, view) = (self.yt.clone(), v.key, v.chip, v.view.clone());
        let params = chip.checked_sub(1).and_then(|i| v.chips.get(i)).map(|c| c.1.clone()).unwrap_or_default();
        self.spawn(async move {
            let got = match (next.filter(|_| more), view) {
                (Some(t), View::Search(_)) => yt.music_more("search", &t).await,
                (Some(t), _) => yt.music_more("browse", &t).await,
                (None, View::Home) => yt.music_page("FEmusic_home", &params).await,
                (None, View::Explore) => yt.music_page("FEmusic_explore", "").await,
                (None, View::Library) => yt.music_page(LIBRARY[chip].1, "").await,
                (None, View::Settings) => unreachable!("it has nothing to fetch"),
                (None, View::Search(q)) => yt.music_search(&q, chip).await,
                (None, View::Page { id, params, .. }) => yt.music_page(&id, &params).await,
            };
            Msg::Tune(Got::Page(key, more, got))
        });
    }

    pub(super) fn tune_got(&mut self, got: Got) {
        match got {
            Got::Page(key, more, got) => {
                let Some(v) = self.tune.views.iter_mut().find(|v| v.key == key) else { return };
                v.loading = false;
                match got {
                    Ok(p) if more => {
                        if let Some(page) = &mut v.page {
                            page.append(p);
                        }
                    }
                    Ok(p) => {
                        if !p.chips.is_empty() && v.view == View::Home && v.chip == 0 {
                            v.chips = p.chips.clone();
                        }
                        v.page = Some(p);
                    }
                    // What is there stays; it just doesn't go on.
                    Err(e) if more => {
                        log::warn!("MeeTune: {e:#}");
                        if let Some(p) = &mut v.page {
                            p.next = None;
                        }
                    }
                    Err(e) => v.error = Some(browse::why(&e)),
                }
            }
            Got::Streams(id, s) => {
                self.tune.asked.remove(&id);
                self.tune.streams.insert(id, (Instant::now(), s.map_err(|e| format!("{e:#}"))));
            }
            Got::Hls(id, s) => {
                self.tune.streams.insert(id.clone(), (Instant::now(), s.map_err(|e| format!("{e:#}"))));
                if self.tune.loaded == id {
                    self.tune.loaded.clear();
                }
            }
            Got::List(turn, _, _) if turn != self.tune.turn => {}
            Got::List(_, None, songs) => {
                self.tune.radio.1 = false;
                match songs {
                    Ok(s) => self.tune.extend(s),
                    Err(e) => log::warn!("radio: {e:#}"),
                }
            }
            Got::List(_, Some(shuffle), Ok(s)) if !s.is_empty() => self.tune_start(if shuffle { shuffled(s) } else { s }, 0),
            Got::List(_, _, Ok(_)) => self.say(tr("Nothing here")),
            Got::List(_, _, Err(e)) => self.say(tr(&browse::why(&e)).to_owned()),
            Got::Lyrics(id, lines) => {
                self.tune.asked.remove(&format!("lyrics {id}"));
                if self.tune.song().is_some_and(|s| s.id == id) {
                    self.tune.lyrics = Some((id, lines.inspect_err(|e| log::warn!("lyrics: {e:#}")).ok()));
                }
            }
            Got::Wash(id, img) => {
                if let Some(img) = img.filter(|_| self.tune.song().is_some_and(|s| s.id == id)) {
                    self.tune.wash = Some((id, img));
                    self.apply_accent();
                }
            }
            Got::Liked(id, was, done) => {
                if let Err(e) = done {
                    self.tune.like(&id, was);
                    self.say(tr(&browse::why(&e)).to_owned());
                }
            }
        }
    }

    // ------------------------------------------------------------------ playing

    fn tune_start(&mut self, queue: Vec<Song>, at: usize) {
        let t = &mut self.tune;
        t.turn += 1;
        t.radio = Default::default();
        // The song that plays goes on, in its new queue.
        let same = queue.get(at).is_some_and(|s| s.id == t.loaded);
        t.kept.queue = queue;
        t.kept.at = at;
        if !same {
            (t.kept.pos, t.line) = (0.0, None);
        }
        self.tune_resume();
    }

    fn tune_resume(&mut self) {
        if self.tune.song().is_none() {
            return;
        }
        self.hush_video();
        (self.tune.playing, self.tune.started, self.tune.fails) = (true, true, 0);
        self.tune.streams.retain(|_, s| s.1.is_ok());
        if let Some(p) = self.tune.player() {
            // Seeking off the end plays.
            if p.ended() {
                p.seek(self.tune.kept.pos);
            }
            p.set_paused(false);
        }
    }

    pub(super) fn tune_pause(&mut self) {
        self.tune.playing = false;
        if let Some(p) = self.tune.player() {
            p.set_paused(true);
        }
    }

    /// mpv needs the window's GL context, which is there while it is drawn.
    pub(super) fn tune_player(&mut self, ctx: &egui::Context) {
        if self.tune.player.is_none() && self.tune.playing {
            let p = mpv::Player::new(ctx);
            if let Ok(p) = &p {
                self.tune.whole = Chain::missing(p).is_empty();
                p.set("vid", "no");
            }
            self.tune.player = Some(p);
            ctx.request_repaint();
        }
    }

    /// Loads the song, goes on to the next one, keeps the queue going. Minimised too.
    pub(super) fn tune_follow(&mut self) {
        if self.tune.playing {
            self.ctx.request_repaint_after(Duration::from_millis(500));
            if matches!(self.sleep, Some(extras::Sleep::At(t)) if Instant::now() >= t) {
                self.sleep = None;
                self.tune_pause();
            }
        }
        // Whichever was started last is the one heard.
        let video = self.embedded() || self.now.is_some() && matches!(&self.player, Some(Ok(p)) if !p.paused());
        if video && !self.tune.video && self.tune.playing {
            self.tune_pause();
        }
        self.tune.video = video;
        // A device taken for one player alone has no room for the other's: let go first, then taken.
        if self.settings.sound.exclusive
            && let (Some(Ok(video)), Some(Ok(song))) = (&self.player, &self.tune.player)
        {
            let pair = if self.tune.playing { [(video, "no"), (song, "yes")] } else { [(song, "no"), (video, "yes")] };
            for (p, own) in pair {
                if p.get_string("audio-exclusive").is_some_and(|v| v != own) {
                    p.set("audio-exclusive", own);
                }
            }
        }
        let Some(song) = self.tune.song().cloned() else { return };
        if self.tune.wash.as_ref().is_none_or(|w| w.0 != song.id) && (self.tune.on || self.tune.started) && self.tune.asked.insert(format!("wash {}", song.id)) {
            let (yt, id, pic) = (self.yt.clone(), song.id.clone(), song.pic.clone());
            self.tune.asked.retain(|a| !a.starts_with("wash ") || a.ends_with(&id));
            self.spawn(async move { Msg::Tune(Got::Wash(id, yt.cover_colours(&pic).await.ok())) });
        }
        if !self.tune.playing && self.tune.loaded != song.id {
            return;
        }
        let (small, exact) = (self.settings.sound.small, self.tune.kept.pos > 0.0);
        let signed = self.signed_in();
        if self.tune.loaded != song.id {
            // The last one isn't heard while this one loads.
            if let Some(Ok(p)) = &self.tune.player
                && !p.paused()
            {
                p.set_paused(true);
            }
            self.tune_fetch(&song.id);
            let t = &mut self.tune;
            match (&mut t.player, t.streams.get(&song.id)) {
                (Some(Err(e)), _) => {
                    let e = e.clone();
                    t.playing = false;
                    self.say(e);
                }
                (Some(Ok(p)), Some((_, Ok(s)))) => {
                    let a = &s.audio[0];
                    p.load(if small && !a.small_url.is_empty() { &a.small_url } else { &a.url }, "", t.kept.pos, exact);
                    p.set_paused(false);
                    t.loaded = song.id;
                    self.tune_sound();
                }
                (_, Some((_, Err(e)))) if !t.asked.contains(&song.id) => {
                    log::warn!("{}: {e}", song.id);
                    self.tune_failed();
                }
                _ => {}
            }
            return;
        }
        let t = &mut self.tune;
        let Some(Ok(p)) = &mut t.player else { return };
        p.poll();
        if let Some(why) = p.error.take() {
            log::warn!("{}: {why}", song.id);
            self.ctx.request_repaint();
            t.kept.pos = p.last_position();
            let hls = t.streams.get_mut(&song.id).and_then(|(at, s)| s.as_mut().ok().filter(|_| at.elapsed() < Duration::from_secs(3600)).map(|s| s.hls.take()));
            match hls {
                // Its links are old: new ones.
                None => {
                    t.streams.remove(&song.id);
                    t.loaded.clear();
                }
                // The direct link failed: the same call's HLS takes over from there.
                Some(Some(url)) => {
                    let (yt, id) = (self.yt.clone(), song.id);
                    self.spawn(async move { Msg::Tune(Got::Hls(id, yt.hls(&url, Vec::new()).await)) });
                }
                Some(None) => self.tune_failed(),
            }
            return;
        }
        if !p.loaded() || p.loading() {
            return;
        }
        let ended = p.ended();
        // Over, it starts again from the top.
        t.kept.pos = if ended { 0.0 } else { p.position() };
        // One that breaks off after its first seconds doesn't count as played.
        if ended || t.kept.pos > 10.0 {
            t.fails = 0;
        }
        self.tune_sound();
        let t = &mut self.tune;
        if t.kept.pos > 1.0 && t.seen != song.id {
            t.seen = song.id.clone();
            if signed {
                let (yt, id) = (self.yt.clone(), song.id.clone());
                tokio::spawn(async move {
                    if let Err(e) = yt.seen(&id).await {
                        log::warn!("history: {e:#}");
                    }
                });
            }
            // The next one is to start at once.
            if let Some(next) = t.kept.queue.get(t.kept.at + 1).map(|s| s.id.clone()) {
                self.tune_fetch(&next);
            }
        }
        let t = &mut self.tune;
        if t.kept.autoplay
            && t.kept.repeat == Repeat::Off
            && t.kept.at + 2 >= t.kept.queue.len()
            && !t.radio.1
            && let Some(last) = t.kept.queue.last().map(|s| s.id.clone()).filter(|l| *l != t.radio.0)
        {
            t.radio = (last.clone(), true);
            let (yt, turn) = (self.yt.clone(), t.turn);
            self.spawn(async move { Msg::Tune(Got::List(turn, None, yt.music_queue(&last, &format!("RDAMVM{last}")).await)) });
        }
        if ended && self.tune.playing {
            let t = &mut self.tune;
            if t.kept.repeat == Repeat::One {
                t.jump(t.kept.at);
            } else if !t.step(1) && !t.radio.1 {
                t.playing = false;
            }
            if self.tune.loaded.is_empty() || self.tune.song().is_some_and(|s| s.id != self.tune.loaded) {
                self.ctx.request_repaint();
            }
        }
    }

    fn tune_fetch(&mut self, id: &str) {
        let fresh = self.tune.streams.get(id).is_some_and(|(at, s)| at.elapsed() < if s.is_ok() { STREAMS_FRESH } else { Duration::from_secs(15) });
        if !fresh && self.tune.asked.insert(id.to_owned()) {
            let (yt, id) = (self.yt.clone(), id.to_owned());
            self.spawn(async move { Msg::Tune(Got::Streams(id.clone(), yt.streams(&id).await)) });
        }
    }

    /// The song can't be played: says so, and goes on unless nothing seems to.
    fn tune_failed(&mut self) {
        self.tune.fails += 1;
        self.tune.loaded.clear();
        self.say(tr("This song couldn't play"));
        if self.tune.fails >= FAILS_MAX || !self.tune.step(1) {
            self.tune.playing = false;
        }
        self.ctx.request_repaint();
    }

    /// Gives the player the volume and the sound that Settings has, when they changed.
    fn tune_sound(&mut self) {
        let t = &mut self.tune;
        let Some(Ok(p)) = &t.player else { return };
        let (volume, muted, s) = (self.settings.volume, self.settings.muted, &self.settings.sound);
        let loud = t.streams.get(&t.loaded).and_then(|s| s.1.as_ref().ok()).filter(|_| s.level).map_or(0.0, |s| s.audio[0].loudness.clamp(0.0, 20.0));
        if t.heard.as_ref().is_some_and(|h| h.0 == volume && h.1 == muted && h.2 == *s && h.3 == loud) {
            // The levels a drag changed in the running filters, for good.
            if t.unkept.take_if(|at| at.elapsed() > Duration::from_secs(1)).is_some()
                && let Some(c) = &t.chain
            {
                c.apply(p, None, true);
            }
            return;
        }
        let set = |name: &str, value: &str| {
            if p.get_string(name).is_some_and(|v| v != value) {
                p.set(name, value);
            }
        };
        p.set("volume", &format!("{volume:.0}"));
        p.set("mute", if muted { "yes" } else { "no" });
        set("audio-pitch-correction", if s.keep_pitch { "yes" } else { "no" });
        set("pitch", &format!("{:.6}", 2f64.powf(s.pitch as f64 / 12.0)));
        set("volume-gain", &format!("{:.6}", 0.0 - loud));
        let device = s.device.as_ref().map(|d| d.0.as_str()).filter(|d| sound::devices(p).iter().any(|(n, _)| n == d));
        set("audio-device", device.unwrap_or("auto"));
        set("audio-exclusive", if s.exclusive { "yes" } else { "no" });
        let chain = if t.whole { Chain::new(s) } else { Chain::default() };
        if t.chain.as_ref() != Some(&chain) {
            t.unkept = chain.apply(p, t.chain.as_ref(), false).then(Instant::now);
            t.chain = Some(chain);
        }
        t.heard = Some((volume, muted, s.clone(), loud));
    }

    pub(super) fn tune_lyrics(&mut self) {
        let secs = self.tune.clock().1;
        let Some(song) = self.tune.song().cloned() else { return };
        // How long it is tells its lyrics from another cut's.
        if secs == 0.0 && self.tune.playing {
            return;
        }
        if self.tune.lyrics.as_ref().is_some_and(|l| l.0 == song.id) || !self.tune.asked.insert(format!("lyrics {}", song.id)) {
            return;
        }
        let yt = self.yt.clone();
        self.spawn(async move {
            let lines = yt.lyrics(&song, secs).await;
            Msg::Tune(Got::Lyrics(song.id, lines))
        });
    }

    // ------------------------------------------------------------------ what was pressed

    pub(super) fn tune_acts(&mut self, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Play(songs, at) => self.tune_start(songs, at),
                Act::Shuffled(songs) => self.tune_start(shuffled(songs), 0),
                Act::Song(s) => self.tune_start(vec![s], 0),
                Act::List(id, shuffle) => {
                    self.tune.turn += 1;
                    self.tune.radio = Default::default();
                    let (yt, turn) = (self.yt.clone(), self.tune.turn);
                    self.spawn(async move { Msg::Tune(Got::List(turn, Some(shuffle), yt.music_queue("", &id).await)) });
                }
                Act::Jump(i) => {
                    self.tune.jump(i);
                    self.tune_resume();
                }
                Act::Remove(i) => {
                    let k = &mut self.tune.kept;
                    if i != k.at && i < k.queue.len() {
                        k.queue.remove(i);
                        k.at -= (i < k.at) as usize;
                    }
                }
                Act::Queue(s, next) => {
                    let k = &mut self.tune.kept;
                    if k.queue.is_empty() {
                        self.tune_start(vec![s], 0);
                    } else {
                        let at = if next { k.at + 1 } else { k.queue.len() };
                        k.queue.insert(at, s);
                    }
                }
                Act::Open(v) => self.tune_open(v),
                Act::Chip(i) => {
                    if let Some(v) = self.tune.views.last_mut() {
                        // Under another key: what is on its way for the last one is late.
                        self.tune.next_key += 1;
                        (v.key, v.chip, v.page, v.error, v.loading) = (self.tune.next_key, i, None, None, false);
                    }
                }
                Act::Watch(s) => {
                    self.tune_leave_for(Page::Watch(Video { id: s.id, title: s.title, channel: s.artist, channel_id: s.artist_id, length: s.length, ..Default::default() }));
                }
                Act::Like(id) if !self.signed_in() => {
                    log::debug!("{id}: a like needs an account");
                    self.sign_in();
                }
                Act::Like(id) => {
                    let was = self.tune.kept.queue.iter().any(|s| s.id == id && s.liked);
                    self.tune.like(&id, !was);
                    let yt = self.yt.clone();
                    self.spawn(async move {
                        let done = yt.rate(&id, (!was).then_some(true)).await;
                        Msg::Tune(Got::Liked(id, was, done))
                    });
                }
                Act::Subscribe(..) if !self.signed_in() => self.sign_in(),
                Act::Subscribe(channel, on) => {
                    if let Some(h) = self.tune.views.last_mut().and_then(|v| v.page.as_mut()?.head.as_mut()) {
                        h.subscribed = on;
                    }
                    let yt = self.yt.clone();
                    self.spawn(async move { Msg::Changed(String::new(), yt.subscribe(&channel, on).await) });
                }
                Act::SignIn => self.sign_in(),
                Act::Retry => {
                    if let Some(v) = self.tune.views.last_mut() {
                        v.error = None;
                    }
                }
                Act::Toggle => if self.tune.playing { self.tune_pause() } else { self.tune_resume() },
                Act::Glow(pic) => {
                    if self.settings.card_glow && !pic.is_empty() {
                        if !self.washes.contains_key(&pic) && self.fetching.insert(format!("a{pic}")) {
                            let (yt, pic) = (self.yt.clone(), pic.clone());
                            self.spawn(async move {
                                let wash = yt.cover_colours(&pic).await.ok();
                                Msg::Wash(pic, wash)
                            });
                        }
                        self.glow = Some((pic, self.ctx.input(|i| i.time)));
                    }
                }
                Act::Next => {
                    if self.tune.step(1) {
                        self.tune_resume();
                    }
                }
                Act::Prev => {
                    // Well into it, from its start.
                    if self.tune.clock().0 > 3.0 || !self.tune.step(-1) {
                        self.tune_acts(vec![Act::Seek(0.0)]);
                    }
                    self.tune_resume();
                }
                Act::Seek(to) => {
                    self.tune.kept.pos = to;
                    match self.tune.player() {
                        Some(p) if p.ended() => self.tune_resume(),
                        Some(p) => p.seek(to),
                        None => {}
                    }
                }
                Act::Volume(v) => {
                    (self.settings.volume, self.settings.muted) = (v.clamp(0.0, 100.0), false);
                    self.tune_sound();
                    self.apply_audio();
                }
                Act::Mute => {
                    self.settings.muted = !self.settings.muted;
                    self.tune_sound();
                    self.apply_audio();
                }
                Act::Shuffle => {
                    let k = &mut self.tune.kept;
                    let rest = k.queue.split_off((k.at + 1).min(k.queue.len()));
                    k.queue.extend(shuffled(rest));
                }
                Act::Repeat => {
                    self.tune.kept.repeat = match self.tune.kept.repeat {
                        Repeat::Off => Repeat::All,
                        Repeat::All => Repeat::One,
                        Repeat::One => Repeat::Off,
                    }
                }
                Act::Autoplay => self.tune.kept.autoplay = !self.tune.kept.autoplay,
                Act::Player(tab) => {
                    self.tune.open = !self.tune.open || self.tune.tab != tab;
                    (self.tune.tab, self.tune.line) = (tab, None);
                }
            }
        }
    }

    pub(super) fn tune_keys(&mut self, ctx: &egui::Context) {
        let tap = |k: Key| extras::tapped(ctx, k);
        let shift = extras::shifted(ctx);
        if tap(Key::Escape) && !egui::Popup::is_any_open(ctx) {
            self.tune.open = false;
        }
        if tap(Key::Slash) && !shift {
            self.focus_search();
        }
        if self.tune.song().is_none() {
            return;
        }
        let mut acts = Vec::new();
        let n = |k: Key| ctx.input(|i| if i.modifiers.command || i.modifiers.alt { 0 } else { i.num_presses(k) }) as f64;
        // A button the keyboard is on takes the space bar as its click.
        if tap(Key::K) || (tap(Key::Space) && ctx.memory(|m| m.focused().is_none())) {
            acts.push(Act::Toggle);
        }
        if shift && tap(Key::N) {
            acts.push(Act::Next);
        }
        if shift && tap(Key::P) {
            acts.push(Act::Prev);
        }
        if tap(Key::M) {
            acts.push(Act::Mute);
        }
        let louder = n(Key::ArrowUp) - n(Key::ArrowDown);
        if louder != 0.0 {
            acts.push(Act::Volume(self.settings.volume + 5.0 * louder));
        }
        let by = 5.0 * (n(Key::ArrowRight) - n(Key::ArrowLeft)) + 10.0 * (n(Key::L) - n(Key::J));
        if by != 0.0 {
            let (at, dur) = self.tune.clock();
            acts.push(Act::Seek((at + by).clamp(0.0, (dur - 0.5).max(0.0))));
        }
        self.tune_acts(acts);
    }
}

/// Blurs what is drawn so far: smaller by `by` four times, then back up through the same steps.
fn blur(gl: &glow::Context, [w, h]: [u32; 2], by: f32) {
    use glow::HasContext;
    // SAFETY: egui calls it while it paints, with the window's GL context current; everything made
    // here is deleted here, and what was bound is bound again.
    unsafe {
        let window = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
        gl.disable(glow::SCISSOR_TEST);
        let mut steps = vec![(window, None, w as i32, h as i32)];
        for i in 1..=4 {
            let (w, h) = ((w as f32 / by.powi(i)).round().max(1.0) as i32, (h as f32 / by.powi(i)).round().max(1.0) as i32);
            let (Ok(tex), Ok(fbo)) = (gl.create_texture(), gl.create_framebuffer()) else { break };
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
            steps.push((Some(fbo), Some(tex), w, h));
        }
        let down = (1..steps.len()).map(|i| (i - 1, i));
        for (from, to) in down.clone().chain(down.rev().map(|(a, b)| (b, a))) {
            let (a, b) = (&steps[from], &steps[to]);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, a.0);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, b.0);
            gl.blit_framebuffer(0, 0, a.2, a.3, 0, 0, b.2, b.3, glow::COLOR_BUFFER_BIT, glow::LINEAR);
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, window);
        for (fbo, tex, ..) in &steps[1..] {
            fbo.iter().for_each(|f| gl.delete_framebuffer(*f));
            tex.iter().for_each(|t| gl.delete_texture(*t));
        }
        gl.enable(glow::SCISSOR_TEST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Song {
        Song { id: id.into(), title: id.to_uppercase(), artist: "Who".into(), artist_id: "UC1".into(), length: "3:20".into(), ..Default::default() }
    }

    fn app() -> App {
        App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()))
    }

    #[test]
    fn the_queue_steps_goes_round_and_grows() {
        let mut t = MeeTune::default();
        t.kept.queue = ["a", "b"].map(song).to_vec();
        assert!(!t.step(-1) && t.step(1) && !t.step(1));
        t.kept.repeat = Repeat::All;
        assert!(t.step(1) && t.kept.at == 0 && t.step(-1) && t.kept.at == 1);
        t.extend(["a", "c"].map(song).to_vec());
        assert_eq!(t.kept.queue.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!((secs("3:22"), secs("1:00:01"), secs("")), (202.0, 3601.0, 0.0));
        // What was kept comes back; what a newer version adds or another wrote doesn't break it.
        let t = MeeTune::new(Some(r#"{"queue":[{"id":"a"}],"at":7}"#.into()), None);
        assert!(t.kept.at == 0 && t.kept.autoplay && !t.playing);
    }

    #[tokio::test]
    async fn each_side_keeps_its_own_search_and_the_video_is_left_alone() {
        let mut app = app();
        (app.query, app.recent) = ("video".into(), vec!["video".into()]);
        app.pages.push(Page::Watch(Video { id: "v".into(), ..Default::default() }));
        app.swap();
        assert!(app.tune.on && app.query.is_empty() && app.recent.is_empty());
        app.pump();
        assert!(!app.fetching.contains("sv"), "the page behind MeeTune loads nothing");
        app.tune_search(" song ");
        assert_eq!(app.tune.recents(&app.recent), [&vec!["video".to_owned()], &vec!["song".to_owned()]]);
        assert!(app.tune_can_back());
        app.back();
        assert_eq!((app.tune.views.len(), app.pages.len()), (1, 2));
        app.swap();
        assert_eq!((app.query.as_str(), app.tune.recents(&app.recent)[1][0].as_str()), ("video", "song"));
        app.pump();
        assert!(app.fetching.contains("sv"));
        // A link opened meanwhile takes the window back, whichever way the switch was going.
        for flip in [None, Some((None, false)), Some((None, true))] {
            (app.tune.on, app.tune.flip) = (true, flip);
            app.open_there(Page::Shorts);
            assert!(app.tune.flip == Some((None, false)) && app.tune.after.is_some());
            app.swap();
            assert!(!app.tune.on && app.page() == Page::Shorts && app.tune.after.is_none());
        }
    }

    /// Every page, the bar, the large player and the pill, in both themes and the smallest window.
    #[tokio::test]
    async fn everything_is_drawn() {
        let mut app = app();
        let ctx = app.ctx.clone();
        app.swap();
        let card = ym::Card { id: "MPREb_1".into(), title: "LP".into(), sub: "Album".into(), play: "OL".into(), ..Default::default() };
        let mood = ym::Item::Mood(card.clone(), 0xFF00_FF00);
        let songs: Vec<ym::Item> = (0..9).map(|i| ym::Item::Song(song(&format!("s{i}")))).collect();
        let shelves = [ym::Shape::Strip, ym::Shape::Grid, ym::Shape::Columns, ym::Shape::List].into_iter().flat_map(|shape| {
            [songs.clone(), vec![ym::Item::Card(card.clone()); 9], vec![mood.clone(); 9]].map(|items| ym::Shelf { title: "T".into(), more: Some(("a".into(), String::new())), items, shape })
        });
        let page = ym::Page { shelves: shelves.collect(), chips: vec![("Chill".into(), "p".into())], ..Default::default() };
        let key = app.tune.views[0].key;
        app.tune_got(Got::Page(key, false, Ok(page.clone())));
        app.tune.kept.queue = ["a", "b"].map(song).to_vec();
        app.tune.lyrics = Some(("a".into(), Some(vec![(0.0, "One".into()), (5.0, "Two".into())])));
        let mut time = 0.0;
        for dark in [true, false] {
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            for (size, step) in [(vec2(760.0, 520.0), 0), (vec2(1400.0, 900.0), 1), (vec2(900.0, 600.0), 2), (vec2(900.0, 600.0), 3), (vec2(900.0, 600.0), 4)] {
                (app.tune.open, app.tune.tab) = (matches!(step, 1 | 2), step % 2);
                if step == 3 {
                    app.tune_open(View::Page { id: "VL".into(), params: String::new(), title: "P".into() });
                    let head = ym::Head { title: "P".into(), by: ("Who".into(), "UC1".into()), channel: "UC1".into(), ..Default::default() };
                    let key = app.tune.next_key;
                    app.tune_got(Got::Page(key, false, Ok(ym::Page { head: Some(head), ..page.clone() })));
                }
                app.tune.started = step == 4;
                // Another look each time.
                app.tune.kept.skin = serde_json::from_str(&format!(r#"{{"style":{step},"cover":{},"seek":{step},"motion":{step},"font":{step},"centred":{dark}}}"#, step + usize::from(dark))).unwrap();
                if step == 0 {
                    app.tune_go(View::Settings);
                }
                for _ in 0..3 {
                    time += 0.1;
                    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)), time: Some(time), ..Default::default() };
                    let mut out = ctx.run_ui(input, |ui| {
                        let area = Rect::from_min_size(pos2(0.0, 0.0), size);
                        if step == 4 {
                            return app.tune_pill(ui.ctx());
                        }
                        app.rail(&mut ui.new_child(UiBuilder::new().max_rect(area.with_max_x(200.0))), 1.0);
                        app.tune_page(&mut ui.new_child(UiBuilder::new().max_rect(area.with_min_x(200.0))));
                        app.tune_bar(ui.ctx(), area.with_min_x(200.0));
                    });
                    out.textures_delta.clear();
                    assert!(out.shapes.len() > if step == 4 { 3 } else { 20 }, "{step}: {}", out.shapes.len());
                }
            }
            app.tune_back();
            app.tune_back();
        }
        assert!(app.tune.views.len() == 1 && !app.tune.playing, "drawing presses nothing");
    }
}
