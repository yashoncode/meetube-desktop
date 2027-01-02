//! Shorts: the endless feed, and the page that plays one with its actions and comments beside it.

use egui::Id;

use super::*;
use crate::yt_browse::Shelf;
use crate::yt_shorts::still;

/// How long one takes to make way for the next.
const SLIDE: f64 = 0.42;
/// More are asked for when fewer than this follow.
const AHEAD: usize = 5;
/// Answers in a row with nothing new before the feed counts as over.
const DRY_MAX: u8 = 3;
/// The column of actions beside the video, and one of them with its label.
const COLUMN: f32 = 64.0;
const ACTION: f32 = 68.0;
/// The least room for what a Short is, beside it.
const INFO: f32 = 150.0;
/// The rows at the top of a still, and at its bottom, that YouTube leaves black: two, and the one they blur into.
const STILL_EDGE: f32 = 3.0;

#[derive(Default)]
pub(super) struct Feed {
    pub(super) items: Vec<Video>,
    cont: Option<String>,
    pub(super) loading: bool,
    error: Option<String>,
    dry: u8,
    /// The ones played: the rail and Home go on after them.
    seen: HashSet<String>,
    /// Of the request out.
    key: u64,
    comments: bool,
    /// Gemini has the comments' place.
    pub(super) ask: bool,
    /// Where the comments are: the wheel scrolls them there.
    panel: Option<Rect>,
    pointer: Option<egui::Pos2>,
    slide: Option<Slide>,
}

/// A second player. It plays the card under the pointer; and the next Short is open in it, paused on its first frame, and changes places with
/// the one playing when its turn comes. Then it has the last one's picture until that is out of sight.
pub(super) struct Spare {
    pub(super) player: mpv::Player,
    /// Whose picture it has.
    pub(super) of: String,
    /// The picture's and the sound's address, and where it starts.
    pub(super) what: (String, String, f64),
    /// What it was last given of the sound's settings (`SoundUi::sent` is the playing one's).
    sent: Option<crate::sound::Chain>,
}

impl Spare {
    pub(super) fn new(player: mpv::Player) -> Self {
        Self { player, of: String::new(), what: Default::default(), sent: None }
    }

    /// Whether it can play `id` at once.
    pub(super) fn ready(&self, id: &str) -> bool {
        !self.what.0.is_empty() && self.shows(id)
    }

    /// Whether it has `id`'s picture: to come, or the last one's.
    pub(super) fn shows(&self, id: &str) -> bool {
        self.of == id && self.player.loaded() && self.player.error.is_none() && !self.player.loading()
    }

    /// Changes places with `playing`, which has the picture of `last`.
    pub(super) fn swap(&mut self, playing: &mut mpv::Player, sound: &sound::SoundUi, last: String) {
        std::mem::swap(&mut self.player, playing);
        self.sent = sound.sent.replace(self.sent.take());
        self.player.set_paused(true);
        self.player.set_loop(false);
        (self.of, self.what) = (last, Default::default());
    }
}

/// From one Short to the next.
struct Slide {
    from: String,
    /// The one left before, still in sight when the last slide was cut short.
    before: Option<String>,
    /// The way: 1 is down.
    by: f32,
    at: f64,
    /// Where it begins: 0 is at `from`, 1 at the next.
    start: f32,
}

impl Slide {
    /// How far it is, as a spring from rest goes.
    fn place(&self, now: f64) -> f32 {
        let t = ((now - self.at) / SLIDE).clamp(0.0, 1.0) as f32;
        let gone = if t < 1.0 { 1.0 - (1.0 + 9.0 * t) * (-9.0 * t).exp() } else { 1.0 };
        self.start + (1.0 - self.start) * gone
    }

    /// Goes on from where `last`, if it was cut short, had got to.
    fn after(last: Option<Slide>, from: String, by: f32, now: f64) -> Self {
        let Some((left, l)) = last.map(|l| (1.0 - l.place(now), l)).filter(|l| l.0 > 0.0) else {
            return Self { from, before: None, by, at: now, start: 0.0 };
        };
        if l.by == by { Self { from, before: Some(l.from), by, at: now, start: -left.min(1.0) } } else { Self { from, before: None, by, at: now, start: left.min(1.0) } }
    }
}

impl Feed {
    fn fresh(&self) -> impl Iterator<Item = &Video> {
        self.items.iter().filter(|v| !self.seen.contains(&v.id))
    }

    /// Home's row of them.
    pub(super) fn shelf(&self) -> Shelf {
        Shelf { title: "Shorts".into(), items: self.fresh().take(20).cloned().collect(), playlist: None }
    }

    /// It won't go on by itself.
    fn stopped(&self) -> bool {
        self.error.is_some() || self.dry >= DRY_MAX
    }

    /// Takes in what is new. Whether anything was.
    fn add(&mut self, page: yt::Page, watched: &[Video]) -> bool {
        let n = self.items.len();
        for v in page.items {
            if !self.items.iter().chain(watched).any(|o| o.id == v.id) {
                self.items.push(v);
            }
        }
        self.cont = page.cont;
        self.items.len() > n
    }
}

impl App {
    fn load_shorts(&mut self) {
        if std::mem::replace(&mut self.feed.loading, true) {
            return;
        }
        self.next_key += 1;
        (self.feed.key, self.feed.error) = (self.next_key, None);
        let (yt, key, cont) = (self.yt.clone(), self.next_key, self.feed.cont.clone());
        self.spawn(async move { Msg::Shorts { key, page: yt.shorts(cont.as_deref()).await } });
    }

    pub(super) fn got_shorts(&mut self, key: u64, page: anyhow::Result<yt::Page>) {
        if key != self.feed.key {
            return;
        }
        self.feed.loading = false;
        match page {
            Ok(p) => {
                if self.feed.add(p, &self.history) {
                    self.feed.dry = 0;
                    return;
                }
                // With no way on, it starts over: YouTube then has others.
                self.feed.dry += 1;
                if !self.feed.stopped() {
                    self.load_shorts();
                }
            }
            Err(e) => {
                let why = browse::why(&e);
                if let Some(Page::Short(v)) = self.pages.last()
                    && self.feed.items.last().is_some_and(|l| l.id == v.id)
                {
                    self.say(trf!("More Shorts didn't load. {}", tr(&why)));
                }
                self.feed.error = Some(why);
            }
        }
    }

    /// The feed is somebody else's now.
    pub(super) fn forget_shorts(&mut self) {
        self.feed = Feed { comments: self.feed.comments, ..Default::default() };
    }

    /// The setting that hides them was turned on or off: the lists come again, with or without.
    pub(super) fn shorts_hidden(&mut self) {
        self.forget_shorts();
        self.kept.clear();
        self.list_page = None;
        if self.settings.hide_shorts {
            if self.list.filters.shorts() {
                self.list.filters.0[0] = 0;
            }
            self.watches.values_mut().flatten().for_each(|w| w.related.retain(|v| !v.is_short()));
        }
    }

    /// Keeps the feed ahead of the page on show, and the next Shorts ready to play.
    pub(super) fn follow_shorts(&mut self) {
        let first = self.feed.fresh().next().map(browse::plain);
        if let (Some(p @ Page::Shorts), Some(v)) = (self.pages.last_mut(), first) {
            *p = Page::Short(v);
        }
        let more = match self.pages.last() {
            Some(Page::Shorts) => true,
            Some(Page::Short(v)) => {
                let id = v.id.clone();
                if self.reel(&id).0.is_empty() {
                    // Alone, or among videos: the feed goes on from it.
                    let at = self.feed.items.iter().position(|f| !self.feed.seen.contains(&f.id)).unwrap_or(self.feed.items.len());
                    self.feed.items.insert(at, Video { kind: Kind::Short, ..v.clone() });
                }
                if !self.feed.seen.contains(&id) {
                    self.feed.seen.insert(id.clone());
                }
                let (reel, feed) = self.reel(&id);
                let after: Vec<String> = reel.iter().skip_while(|s| s.id != id).skip(1).take(AHEAD).map(|s| s.id.clone()).collect();
                // One at a time, after this one's own.
                let mut ready = self.has_streams(&id);
                for next in after.iter().take(3) {
                    if ready {
                        self.fetch(next);
                    }
                    ready &= self.has_streams(next);
                }
                feed && after.len() < AHEAD
            }
            Some(Page::Home) => !self.settings.hide_shorts && !self.list.items.is_empty() && self.feed.fresh().count() < AHEAD,
            _ => false,
        };
        if more && !self.feed.loading && !self.feed.stopped() {
            self.load_shorts();
        }
        self.follow_spare();
    }

    /// Opens the next Short in the spare player, once this one plays and the last is out of sight.
    fn follow_spare(&mut self) {
        let Some(mut s) = self.spare.take() else { return };
        s.player.poll();
        match self.pages.last() {
            // An output held exclusively has room for one.
            Some(Page::Short(v)) if !self.settings.sound.exclusive => {
                // Only a card's preview loops here.
                if s.player.looped() {
                    s.player.stop();
                    s.player.set_loop(false);
                    (s.of, s.what) = Default::default();
                }
                let plays = self.now.as_ref().is_some_and(|n| n.video.id == v.id && n.took.is_some());
                let next = self.reel(&v.id).0.iter().skip_while(|r| r.id != v.id).nth(1).map(|n| n.id.clone());
                if let (true, false, Some(id)) = (plays, self.sliding(), next)
                    && let Some((_, Ok(streams))) = self.streams.get(&id)
                    && let Some(video) = streams.pick(self.settings.max_height)
                {
                    let what = (video.url.clone(), self.audio_url(&id, streams).to_owned(), self.resume_at(&id));
                    if s.of != id || s.what != what {
                        // Its output opens with these: set later, they would open it again.
                        let playing = self.sound.sent.replace(s.sent.take());
                        self.apply_audio_to(&s.player);
                        s.sent = self.sound.sent.replace(playing);
                        s.player.set_paused(true);
                        s.player.set_loop(false);
                        s.player.load(&what.0, &what.1, what.2, false);
                        (s.of, s.what) = (id, what);
                    }
                }
            }
            _ if let Some(id) = self.previewed() => {
                if s.of != id
                    && let Some((_, Ok(streams))) = self.streams.get(id)
                    && let Some(video) = streams.pick(480)
                {
                    // A live one can have its sound in with the picture.
                    s.player.set("mute", "yes");
                    // As a Short may have left them.
                    s.player.set("vid", "auto");
                    s.player.set("speed", "1");
                    s.player.load(&video.url, "", 0.0, false);
                    s.player.set_loop(true);
                    s.player.set_paused(false);
                    // Not `what`: it can't change places with the one playing, having no sound.
                    (s.of, s.what) = (id.to_owned(), Default::default());
                }
            }
            _ if !s.of.is_empty() => {
                s.player.stop();
                (s.of, s.what) = Default::default();
            }
            _ => {}
        }
        self.spare = Some(s);
    }

    fn has_streams(&self, id: &str) -> bool {
        matches!(self.streams.get(id), Some((_, Ok(_))))
    }

    /// The Shorts `id` is one of, where it was opened from, and whether that is the feed.
    fn reel(&self, id: &str) -> (&[Video], bool) {
        let l = &self.list;
        let shelves = l.channel.iter().flat_map(|c| &c.shelves).chain([&l.shorts]).map(|s| &s.items[..]);
        let mut all = shelves.chain([&l.items[..]]).map(|s| (s, false)).chain([(&self.feed.items[..], true)]);
        all.find(|(s, _)| s.iter().any(|v| v.id == id) && s.iter().all(Video::is_short)).unwrap_or_default()
    }

    /// To the next Short, or the one before.
    pub(super) fn short_step(&mut self, by: isize) {
        let Some(Page::Short(v)) = self.pages.last() else { return };
        let from = v.id.clone();
        let (reel, feed) = self.reel(&from);
        let Some(i) = reel.iter().position(|s| s.id == from) else {
            // Its list is gone: the feed goes on.
            if by > 0 {
                self.pages.pop();
                self.pages.push(Page::Shorts);
            }
            return;
        };
        let to = i.checked_add_signed(by).and_then(|i| reel.get(i)).map(browse::plain);
        // Every one of them keeps its picture until it is well out of the way.
        let past = i.checked_add_signed(-2 * by).and_then(|i| reel.get(i)).map(|v| still(&v.id));
        let last = i + 4 > reel.len();
        if last && !feed && !self.list.loading && self.list.shorts.items.is_empty() {
            self.load_more();
        }
        let Some(to) = to else {
            if feed && by > 0 {
                self.feed.dry = 0;
                self.load_shorts();
            }
            return;
        };
        if let Some(p) = past {
            self.ctx.forget_image(&p);
        }
        if !glass::tune().still && !self.pip {
            self.feed.slide = Some(Slide::after(self.feed.slide.take(), from, by as f32, self.ctx.input(|i| i.time)));
        }
        self.pages.pop();
        self.pages.push(Page::Short(to));
        self.ctx.request_repaint();
    }

    /// One Short is making way for the next, which waits to play.
    pub(super) fn sliding(&self) -> bool {
        self.feed.slide.as_ref().is_some_and(|s| self.ctx.input(|i| i.time) - s.at < SLIDE)
    }

    /// The arrow keys and the wheel move between Shorts.
    pub(super) fn short_keys(&mut self, ctx: &egui::Context) {
        let none = egui::Modifiers::NONE;
        // Where it was, when it has just left: a wheel's turn may come after that.
        let moved = |e: &egui::Event| if let egui::Event::PointerMoved(at) = e { Some(*at) } else { None };
        self.feed.pointer = ctx.input(|i| i.pointer.latest_pos().or_else(|| i.events.iter().rev().find_map(moved))).or(self.feed.pointer);
        let reading = self.feed.panel.zip(self.feed.pointer).is_some_and(|(p, at)| p.contains(at));
        let (up, down, wheel, now) = ctx.input_mut(|i| {
            let wheel: f32 = if reading { 0.0 } else { i.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum() };
            (i.consume_key(none, Key::ArrowUp), i.consume_key(none, Key::ArrowDown), wheel, i.time)
        });
        // One turn of the wheel, or one swipe on a touchpad, is one Short.
        let id = Id::unique("short-wheel");
        let last: f64 = ctx.data(|d| d.get_temp(id)).unwrap_or(-1.0);
        if wheel != 0.0 {
            ctx.data_mut(|d| d.insert_temp(id, now));
        }
        let turned = wheel != 0.0 && now - last > 0.25;
        if down || (turned && wheel < 0.0) {
            self.short_step(1);
        } else if up || (turned && wheel > 0.0) {
            self.short_step(-1);
        }
    }

    /// Until the feed has its first.
    pub(super) fn shorts_wait(&mut self, ui: &mut Ui) {
        let g = Glass::of(ui);
        let says = match &self.feed.error {
            Some(e) => Some(("Shorts didn't load", e.clone())),
            None if self.feed.stopped() => Some(("No more Shorts for now", "YouTube has nothing new to show.".to_owned())),
            None => None,
        };
        if let Some((title, text)) = says {
            if browse::notice(ui, &g, title, &text, Some("Try again")) {
                self.feed.dry = 0;
                self.load_shorts();
            }
            return;
        }
        let area = page_area(ui);
        browse::bone(ui, &g, video_in(area), glass::radius());
        loader::over(ui, video_in(area), 56.0);
    }

    /// One Short, its actions at its right, what it is at its left, and its comments when open.
    pub(super) fn short_page(&mut self, ui: &mut Ui, v: &Video, backdrop: &glass::Backdrop) {
        self.panel_for(&v.id);
        let g = Glass::of(ui);
        let area = page_area(ui);
        let mut stage = area;
        self.feed.ask &= self.settings.ask;
        self.feed.panel = (self.feed.comments || self.feed.ask).then(|| {
            // Narrower in a small window, so the video stays as tall as it is.
            let w = (area.width() - area.height() * 9.0 / 16.0 - COLUMN - 12.0 - 2.0 * GAP).clamp(240.0, watch::SIDE_W);
            let (left, right) = area.split_left_right_at_x(area.right() - w);
            stage = left.with_max_x(left.right() - GAP);
            right
        });
        let rect = video_in(stage);
        self.short_video(ui, v, area.with_max_x(stage.right()), rect, Some(backdrop));

        let (reel, feed) = self.reel(&v.id);
        let at = reel.iter().position(|s| s.id == v.id);
        let ends = [at.is_some_and(|i| i > 0), feed || at.is_none_or(|i| i + 1 < reel.len())];
        let column = Rect::from_min_max(pos2(rect.right() + 12.0, rect.top()), pos2(rect.right() + 12.0 + COLUMN, rect.bottom()));
        // At the right end, or over the actions where that is too near.
        let apart = stage.right() - 48.0 > column.right();
        let nav = if apart { pos2(stage.right() - 26.0, stage.center().y - 26.0) } else { pos2(column.center().x, column.top() + 22.0) };
        let mut step = 0;
        for (i, (icon, tip)) in [(icon::UP, "Previous"), (icon::DOWN, "Next")].into_iter().enumerate() {
            let r = Rect::from_center_size(nav + vec2(0.0, 52.0 * i as f32), vec2(44.0, 44.0));
            if ends[i] && g.icon_button(&mut ui.new_child(UiBuilder::new().id_salt(("short", i)).max_rect(r)), icon, 44.0, true, tip).clicked() {
                step = 2 * i as isize - 1;
            }
        }
        self.short_actions(ui, v, if apart { column } else { column.with_min_y(column.top() + 100.0) });
        let left = Rect::from_min_max(pos2(stage.left() + PAD, stage.top()), pos2(rect.left() - 24.0, rect.bottom()));
        let beside = left.width() >= INFO;
        if beside {
            self.short_info(ui, v, left.with_max_x(left.right().min(left.left() + 340.0)), true);
        }
        if let Some(panel) = self.feed.panel {
            let panel = panel.with_max_x(panel.right() - 12.0);
            if self.feed.ask {
                let ui = &mut ui.new_child(UiBuilder::new().id_salt("short-ask").max_rect(panel));
                self.feed.ask = !self.ask_head(ui, &v.id);
                ui.add_space(12.0);
                self.ask_view(ui, v, f32::INFINITY);
            } else {
                self.short_comments(ui, v, panel, beside);
            }
        }
        if step != 0 {
            self.short_step(step);
        }
    }

    /// The video, or the last one going and this one coming. `backdrop` rounds it, but not in full screen.
    pub(super) fn short_video(&mut self, ui: &mut Ui, v: &Video, clip: Rect, rect: Rect, backdrop: Option<&glass::Backdrop>) {
        // The pictures of its neighbours are there before they are.
        let reel = self.reel(&v.id).0;
        for i in reel.iter().position(|s| s.id == v.id).into_iter().flat_map(|i| [i.checked_sub(1), Some(i + 1)]).flatten() {
            if let Some(n) = reel.get(i) {
                _ = size_of(ui, &still(&n.id));
            }
        }
        if !self.sliding() {
            if self.feed.slide.take().is_some() {
                // It may play now.
                ui.ctx().request_repaint();
            }
            let rect = if backdrop.is_none() && self.settings.ambient { shape(ui, &v.id, rect) } else { rect };
            self.player_view(ui, rect);
            if let Some(b) = backdrop {
                b.round(ui.painter(), rect);
            }
            // Out of sight, for its first frame to be there: mpv waits for it to be taken.
            if let (Some(s), Some(gl)) = (&mut self.spare, &self.gl) {
                s.player.render(gl, player::pixels(ui, rect));
            }
            return;
        }
        let Some(s) = &self.feed.slide else { return };
        let mut child = ui.new_child(UiBuilder::new().max_rect(clip));
        child.set_clip_rect(clip.intersect(ui.clip_rect()));
        let (far, place) = (rect.height() + 16.0, s.place(ui.input(|i| i.time)));
        for (id, n) in [(s.before.as_ref(), -1.0), (Some(&s.from), 0.0), (Some(&v.id), 1.0)] {
            let Some(id) = id else { continue };
            let r = if backdrop.is_none() && self.settings.ambient { shape(ui, id, rect) } else { rect };
            let r = r.translate(vec2(0.0, s.by * far * (n - place)));
            child.painter().rect_filled(r, 0.0, Color32::BLACK);
            let spare = self.spare.as_mut().filter(|s| s.shows(id));
            match &mut self.player {
                // Its last moment; mpv keeps it until the next one is loaded. Left before its first, mpv has another's.
                Some(Ok(p)) if self.now.as_ref().is_some_and(|n| n.video.id == *id && n.took.is_some()) => drop(player::picture(&child, p, self.gl.as_deref(), r, 0.into())),
                _ if let Some(s) = spare => drop(player::picture(&child, &mut s.player, self.gl.as_deref(), r, 0.into())),
                _ => paint_still(&child, id, r),
            }
            if let Some(b) = backdrop {
                b.round(child.painter(), r);
            }
        }
        ui.ctx().request_repaint();
    }

    /// Like, Dislike, Comments, Share, Save and Download, from the bottom of `column` up.
    fn short_actions(&mut self, ui: &mut Ui, v: &Video, column: Rect) {
        let g = Glass::of(ui);
        // Where they are packed close, without their labels.
        let n = 5.0 + account::CAN_SIGN_IN as u8 as f32 + self.settings.ask as u8 as f32;
        let each = (column.height() / n).min(ACTION);
        let mut top = column.bottom() - n * each;
        let mut action = |icon, tip: &str, label: &str, id: &str| {
            let r = Rect::from_min_size(pos2(column.center().x - 22.0, top), vec2(44.0, 44.0));
            if each > 62.0 {
                ui.painter().text(pos2(column.center().x, top + 47.0), Align2::CENTER_TOP, tr(label), FontId::proportional(12.0), g.weak);
            }
            top += each;
            g.icon_button(&mut ui.new_child(UiBuilder::new().id_salt(id).max_rect(r)), icon, 44.0, true, tip)
        };
        let liked = self.watches.get(&v.id).and_then(|w| w.as_ref().ok()).and_then(|w| w.liked);
        let (up, down) = (liked == Some(true), liked == Some(false));
        let [likes, dislikes] = self.votes(&v.id);
        let like = action(if up { icon::LIKE_FILL } else { icon::LIKE }, if up { "Unlike" } else { "Like" }, &likes, "like");
        let dislike = action(if down { icon::DISLIKE_FILL } else { icon::DISLIKE }, "Dislike (count from Return YouTube Dislike)", &dislikes, "dislike");
        // The exact count comes with the comments.
        let count = match self.panel.count() {
            "" => self.watches.get(&v.id).and_then(|w| w.as_ref().ok()).map_or("", |w| &w.comment_count),
            n => n,
        };
        let comments = action(icon::COMMENT, if self.feed.comments && !self.feed.ask { "Hide comments" } else { "Comments" }, if count.is_empty() { "Comments" } else { count }, "comments");
        let share = action(icon::SHARE, "Copy link", "Share", "share");
        let save = account::CAN_SIGN_IN && action(icon::BOOKMARK, "Save to playlist", "Save", "save").clicked();
        let keep = action(icon::DOWNLOAD, "Download", "Download", "keep").clicked();
        let ask = self.settings.ask && action(icon::ASK, "Ask about this video", "Ask", "ask").clicked();
        if account::CAN_SIGN_IN && (like.clicked() || dislike.clicked()) {
            self.rate(&v.id, like.clicked());
        }
        if save {
            self.save_to(vec![v.id.clone()], "");
        }
        if keep {
            let full = self.watches.get(&v.id).and_then(|w| w.as_ref().ok()).map_or_else(|| v.clone(), |w| filled(v, w));
            self.keep(&full, self.settings.max_height, 0);
        }
        if comments.clicked() {
            self.feed.comments = self.feed.ask || !self.feed.comments;
            self.feed.ask = false;
        }
        if ask {
            self.feed.ask = !self.feed.ask;
        }
        self.panel.copy_link(&share, format!("https://www.youtube.com/shorts/{}", v.id));
    }

    /// Whose it is, with Subscribe, and what it is called; `low`: at the bottom of `rect`. How tall that is.
    fn short_info(&mut self, ui: &mut Ui, v: &Video, rect: Rect, low: bool) -> f32 {
        let g = Glass::of(ui);
        let w = self.watches.get(&v.id).and_then(|w| w.as_ref().ok());
        let full = w.map_or_else(|| v.clone(), |w| filled(v, w));
        let line = w.map(|w| [w.views.as_str(), w.date.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ")).unwrap_or_default();
        // Known only once the details are here.
        let subscribed = w.filter(|w| account::CAN_SIGN_IN && !w.channel_id.is_empty()).map(|w| w.subscribed);
        // Its place is kept until then.
        let button = if w.is_some() && subscribed.is_none() { 4.0 } else { 56.0 };
        let mut job = LayoutJob::simple(full.title.clone(), glass::semibold(17.0), g.text, rect.width());
        job.wrap.max_rows = 4;
        let title = ui.painter().layout_job(job);
        let line = ui.painter().layout(line, FontId::proportional(13.0), g.weak, rect.width());
        let h = 52.0 + button + title.size().y + 6.0 + line.size().y;
        let mut at = if low { rect.left_bottom() - vec2(0.0, h) } else { rect.min };
        if !full.channel.is_empty() {
            let name = watch::one_line(ui, &full.channel, glass::semibold(15.0), g.text, rect.width() - 64.0);
            let row = Rect::from_min_size(at, vec2(52.0 + name.size().x + 12.0, 44.0));
            let resp = ui.interact(row, ui.scope_id().with("short-channel"), if full.channel_id.is_empty() { Sense::hover() } else { Sense::click() });
            avatar(ui, &full.avatar, &full.channel, pos2(at.x + 20.0, row.center().y), 40.0);
            ui.painter().galley(pos2(at.x + 52.0, row.center().y - name.size().y / 2.0), name, g.text);
            if !full.channel_id.is_empty() {
                let resp = named(resp, &full.channel);
                g.state(ui.painter(), row, 22.0, g.text, &resp);
                self.pin_menu(&resp, &full);
                if resp.clicked() {
                    self.open(Page::Channel { id: full.channel_id.clone(), name: full.channel.clone() });
                }
            }
        }
        at.y += 52.0;
        if let Some(on) = subscribed {
            let mut child = ui.new_child(UiBuilder::new().id_salt("short-subscribe").max_rect(Rect::from_min_size(at, vec2(rect.width(), 44.0))));
            if if on { g.tonal(&mut child, None, "Subscribed") } else { g.main(&mut child, "Subscribe") }.clicked() {
                self.subscribe(&v.id);
            }
        }
        at.y += button;
        let below = at + vec2(0.0, title.size().y + 6.0);
        ui.new_child(UiBuilder::new().id_salt("short-title").max_rect(Rect::from_min_size(at, title.size()))).label(title);
        ui.painter().galley(below, line, g.weak);
        h
    }

    /// The comments beside it; `named`: what it is stands elsewhere.
    fn short_comments(&mut self, ui: &mut Ui, v: &Video, rect: Rect, named: bool) {
        let g = Glass::of(ui);
        let mut child = ui.new_child(UiBuilder::new().id_salt("short-comments").max_rect(rect));
        child.set_clip_rect(rect.expand2(vec2(8.0, 0.0)).intersect(ui.clip_rect()));
        let ui = &mut child;
        ui.horizontal(|ui| {
            ui.set_min_height(44.0);
            ui.label(RichText::new(tr("Comments")).font(glass::bold(20.0)).color(g.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if g.icon_button(ui, icon::CLOSE, 44.0, false, "Close comments").clicked() {
                    self.feed.comments = false;
                }
            });
        });
        egui::ScrollArea::vertical().id_salt(("short-comments", &v.id)).auto_shrink(false).show(ui, |ui| {
            if !named {
                // It scrolls away: a small window has little room for both.
                let at = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width() - 8.0, 0.0));
                let h = self.short_info(ui, v, at, false);
                ui.add_space(h + 20.0);
            }
            match self.watches.get(&v.id) {
                None => (0..6).for_each(|_| watch::comment_bones(ui, 32.0)),
                Some(Err(e)) => {
                    if watch::failed(ui, e) {
                        self.watches.remove(&v.id);
                    }
                }
                Some(Ok(w)) if w.comments.is_none() => drop(ui.weak(tr("Comments are turned off."))),
                Some(Ok(_)) => self.comments_view(ui, v),
            }
        });
    }
}

fn page_area(ui: &Ui) -> Rect {
    ui.max_rect().with_max_y(ui.max_rect().bottom() - 16.0)
}

/// Where a Short stands in `stage`: the middle, or as near as what it is and its actions let it be.
fn video_in(stage: Rect) -> Rect {
    let beside = COLUMN + 12.0;
    let w = (stage.height() * 9.0 / 16.0).min(stage.width() - beside);
    let h = (w * 16.0 / 9.0).min(stage.height());
    let x = stage.center().x.max((stage.left() + PAD + INFO + 25.0 + w / 2.0).min(stage.center().x + 60.0)).min(stage.right() - beside - w / 2.0);
    Rect::from_center_size(pos2(x, stage.center().y), vec2(w, h))
}

/// How big `url`'s picture is, once it is here.
fn size_of(ui: &Ui, url: &str) -> Option<egui::Vec2> {
    match ui.ctx().try_load_texture(url, Default::default(), Default::default()) {
        Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.size),
        _ => None,
    }
}

/// The Short's first moment, all of it, in the middle of `rect`.
pub(super) fn paint_still(ui: &Ui, id: &str, rect: Rect) {
    let url = still(id);
    if let Some(s) = size_of(ui, &url) {
        let edge = STILL_EDGE / s.y;
        egui::Image::new(url).uv(Rect::from_min_max(pos2(0.0, edge), pos2(1.0, 1.0 - edge))).paint_at(ui, shape(ui, id, rect));
    }
}

/// A Short's shape by the `size` of its still, whose whole pixels are a little off 9:16.
fn still_shape(size: egui::Vec2) -> egui::Vec2 {
    let s = size - vec2(0.0, 2.0 * STILL_EDGE);
    if (s.x / s.y * 16.0 / 9.0 - 1.0).abs() < 0.01 { vec2(9.0, 16.0) } else { s }
}

/// The most of `rect` a Short takes in its own shape: the rest is for its light.
fn shape(ui: &Ui, id: &str, rect: Rect) -> Rect {
    let s = size_of(ui, &still(id)).map_or(vec2(9.0, 16.0), still_shape);
    Rect::from_center_size(rect.center(), s * (rect.width() / s.x).min(rect.height() / s.y))
}

/// The part of `url`'s picture that fills `rect` without being stretched.
pub(super) fn cover(ui: &Ui, url: &str, rect: Rect) -> Rect {
    let s = size_of(ui, url).unwrap_or(rect.size());
    let (pic, to) = (s.x / s.y, rect.width() / rect.height());
    Rect::from_center_size(pos2(0.5, 0.5), vec2((to / pic).min(1.0), (pic / to).min(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feed_goes_on_and_offers_nothing_twice() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let v = |id: &str| Video { kind: Kind::Short, id: id.into(), ..Default::default() };
        let page = |ids: &[&str]| yt::Page { items: ids.iter().map(|i| v(i)).collect(), cont: None };
        app.history = vec![v("old")];
        app.go(Page::Shorts);
        app.follow_shorts();
        assert!(app.feed.loading);
        app.got_shorts(app.feed.key, Ok(page(&["old", "a", "b"])));
        app.feed.add(page(&["b", "a", "c"]), &app.history);
        assert_eq!(app.feed.items.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        let shown = |app: &App| if let Page::Short(v) = app.page() { v.id } else { String::new() };
        app.follow_shorts();
        assert_eq!(shown(&app), "a");
        app.short_step(1);
        app.follow_shorts();
        assert_eq!(shown(&app), "b");
        app.short_step(-1);
        assert_eq!(shown(&app), "a");
        // Coming back goes on after the ones seen.
        app.go(Page::Shorts);
        app.follow_shorts();
        assert_eq!(shown(&app), "c");
        // Nothing new, over and over: it stops asking.
        for _ in 0..DRY_MAX {
            app.got_shorts(app.feed.key, Ok(page(&["a"])));
        }
        assert!(app.feed.stopped() && !app.feed.loading);
    }

    #[test]
    fn a_still_has_the_shape_of_its_video() {
        assert_eq!(still_shape(vec2(268.0, 480.0)), vec2(9.0, 16.0));
        assert_eq!(still_shape(vec2(480.0, 486.0)), vec2(480.0, 480.0));
    }

    #[test]
    fn a_slide_cut_short_goes_on_from_where_it_was() {
        let s = Slide::after(None, "a".into(), 1.0, 0.0);
        assert!(s.place(0.0) == 0.0 && s.place(0.01) < 0.05 && s.place(SLIDE * 0.99) > 0.99 && s.place(SLIDE) == 1.0);
        let at = s.place(0.1);
        // On down: `b` is as far off as it was, and `a` still there.
        let on = Slide::after(Some(s), "b".into(), 1.0, 0.1);
        assert!((on.place(0.1) - (at - 1.0)).abs() < 1e-5 && on.before.as_deref() == Some("a"));
        // Back up: what is left of the way down is already behind.
        let back = Slide::after(Some(Slide::after(None, "a".into(), 1.0, 0.0)), "b".into(), -1.0, 0.1);
        assert!((back.place(0.1) - (1.0 - at)).abs() < 1e-5 && back.before.is_none());
        // Over: nothing to go on from.
        assert_eq!(Slide::after(Some(back), "a".into(), 1.0, 9.0).start, 0.0);
    }

    #[test]
    fn a_short_opens_as_one_from_anywhere_and_leads_to_the_feed() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let v = |id: &str, short| Video { id: id.into(), short, ..Default::default() };
        // As History keeps it, between videos.
        app.list.items = vec![v("x", false), v("s", true), v("y", false)];
        assert_eq!([0, 1, 2].map(|p| browse::only(&app.list.items, p).len()), [3, 2, 1]);
        app.feed.items = vec![Video { kind: Kind::Short, ..v("f", false) }];
        app.open(Page::Watch(v("x", false)));
        assert!(matches!(app.page(), Page::Watch(_)));
        app.open(Page::Watch(v("s", true)));
        app.follow_shorts();
        for (by, on) in [(1, "f"), (-1, "s")] {
            app.short_step(by);
            assert!(matches!(app.page(), Page::Short(v) if v.id == on));
        }
        // One nobody said was a Short, until its streams came.
        app.go(Page::Home);
        app.open(Page::Watch(v("old", false)));
        let s = yt::Streams { videos: vec![], audio: vec![], captions: vec![], hls: None, short: true };
        app.streams.insert("old".into(), (std::time::Instant::now(), Ok(s)));
        app.pump();
        assert!(matches!(app.page(), Page::Short(v) if v.id == "old"));
    }

    #[test]
    fn hidden_they_are_nowhere_but_in_the_users_own_lists() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let v = |id: &str, kind, short| Video { id: id.into(), kind, short, ..Default::default() };
        let mix = || vec![v("a", Kind::Video, false), v("s", Kind::Short, false), v("t", Kind::Video, true)];
        app.watches.insert("w".into(), Ok(yt::Watch { related: mix(), ..Default::default() }));
        app.feed.items = mix();
        app.list.filters.0[0] = 2;
        app.settings.hide_shorts = true;
        app.shorts_hidden();
        assert!(app.feed.items.is_empty() && !app.list.filters.shorts() && app.watches["w"].as_ref().unwrap().related.len() == 1);
        for (page, left) in [(Page::Home, 1), (Page::Search("q".into()), 1), (Page::Feed("Subscriptions", "FEsubscriptions"), 1), (Page::Feed("History", "FEhistory"), 3), (Page::Playlist { id: "p".into(), title: String::new() }, 3)] {
            app.list.browse = !matches!(page, Page::Search(_));
            app.list_page = Some(page);
            app.append(yt::Page { items: mix(), cont: None }, false);
            assert!(app.list.items.len() == left && app.list.shorts.items.is_empty() && app.feed.items.is_empty());
        }
        // A channel has neither their tab nor their shelf.
        app.list_page = Some(Page::Channel { id: "c".into(), name: String::new() });
        let tab = |n: &str| (n.to_owned(), String::new());
        let shelf = |items| Shelf { items, ..Default::default() };
        let c = crate::yt_browse::Channel { tabs: vec![tab("Home"), tab("Shorts"), tab("Videos")], tab: 2, shelves: vec![shelf(mix()), shelf(mix().split_off(1))], ..Default::default() };
        app.got(Ok(browse::Got::Channel(c)));
        let c = app.list.channel.as_ref().unwrap();
        assert!(c.tabs.len() == 2 && c.tabs[c.tab].0 == "Videos" && c.shelves.len() == 1 && c.shelves[0].items.len() == 1);
        // A link to one is a video, and stays one when its streams say what it is.
        let s = yt::Streams { videos: vec![], audio: vec![], captions: vec![], hls: None, short: true };
        app.streams.insert("aqz-KE-bpKQ".into(), (std::time::Instant::now(), Ok(s)));
        app.open(linked("youtube.com/shorts/aqz-KE-bpKQ").unwrap());
        for _ in 0..2 {
            app.pump();
            assert!(matches!(app.page(), Page::Watch(v) if v.id == "aqz-KE-bpKQ"));
        }
        // Shown again: the lists come anew.
        app.settings.hide_shorts = false;
        app.shorts_hidden();
        assert!(app.list_page.is_none());
    }

    #[test]
    fn the_wheel_scrolls_the_comments_and_steps_elsewhere() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let v = |id: &str| Video { kind: Kind::Short, id: id.into(), ..Default::default() };
        app.feed.items = vec![v("a"), v("b")];
        app.go(Page::Short(v("a")));
        app.feed.panel = Some(Rect::from_min_max(pos2(100.0, 0.0), pos2(200.0, 100.0)));
        let ctx = app.ctx.clone();
        for (time, x, on) in [(1.0, 150.0, "a"), (2.0, 50.0, "b")] {
            let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -1.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Default::default() };
            let input = egui::RawInput { time: Some(time), events: vec![egui::Event::PointerMoved(pos2(x, 50.0)), egui::Event::PointerGone, wheel], ..Default::default() };
            ctx.run_ui(input, |ui| app.short_keys(ui.ctx())).textures_delta.clear();
            assert!(matches!(app.page(), Page::Short(v) if v.id == on));
        }
    }
}
