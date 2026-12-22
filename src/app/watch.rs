//! The watch page: the video and its details, and Up next, Comments, and the Transcript or a live
//! video's Chat beside it.

use super::player::hms;
use super::*;
use crate::yt_watch::{self, ChatMessage, ChatPage, Comment, CommentsPage, Go, Line, Rich};

mod comments;

/// The side panel's width, and the narrowest window that has one.
pub(super) const SIDE_W: f32 = 344.0;
pub(super) const SIDE_FROM: f32 = 1100.0;
/// What its tabs take at the top.
pub(super) const TABS_H: f32 = 48.0;

/// What the tabs show.
const UP_NEXT: usize = 0;
const COMMENTS: usize = 1;
const TRANSCRIPT: usize = 2;
const CHAT: usize = 3;
/// How tall a transcript or a chat is where the page itself scrolls.
const BOX_H: f32 = 420.0;
const CHAT_MAX: usize = 200;
/// What `Panel::open` has for the description and the chapters, next to comments' ids.
const DESCRIPTION: &str = "description";
const CHAPTERS: &str = "chapters";

/// Comments, or the replies to one.
#[derive(Default)]
struct Thread {
    items: Vec<Comment>,
    cont: Option<String>,
    loading: bool,
    error: Option<String>,
}

/// What the watch page of the video `id` has loaded and opened.
#[derive(Default)]
pub(super) struct Panel {
    pub(super) id: String,
    comments: Thread,
    /// Where Top and Newest start, how many comments there are, and whether Newest is picked.
    sorts: [Option<String>; 2],
    count: String,
    newest: bool,
    replies: HashMap<String, Thread>,
    replies_open: HashSet<String>,
    /// The long texts opened: comments by id, `DESCRIPTION` and `CHAPTERS`.
    open: HashSet<String>,
    transcript: Option<Result<Vec<Line>, String>>,
    find: String,
    /// The line last scrolled to.
    line: Option<usize>,
    chat: Vec<ChatMessage>,
    chat_next: Option<(String, Instant)>,
    chat_error: Option<String>,
    /// A request for the transcript or the chat is out.
    loading: bool,
    /// When the link was copied.
    copied: Option<f64>,
    /// The page goes back to the video.
    to_top: bool,
    /// What the wide comments have besides: filters, and what is being written.
    wide: comments::Wide,
}

/// What came in for it.
pub(super) enum Got {
    /// From `token`; `parent` is the comment these are replies to.
    Comments { parent: Option<String>, newest: bool, token: String, page: anyhow::Result<CommentsPage> },
    Transcript(anyhow::Result<Vec<Line>>),
    Chat(anyhow::Result<ChatPage>),
    /// The comment was liked or disliked, or wasn't.
    Rated(comments::Rated),
    /// A comment or a reply was written, or wasn't.
    Written(comments::Written),
    /// YouTube's form to report the comment of this id.
    Form(String, anyhow::Result<yt_watch::Form>),
    /// What YouTube said to a report.
    Reported(anyhow::Result<String>),
}

impl Panel {
    /// How many comments there are, once known.
    pub(super) fn count(&self) -> &str {
        &self.count
    }

    /// Share, which copies the link and says so for a moment.
    pub(super) fn copy_link(&mut self, share: &egui::Response, url: String) {
        let now = share.ctx.input(|i| i.time);
        if share.clicked() {
            share.ctx.copy_text(url);
            self.copied = Some(now);
        }
        if self.copied.is_some_and(|at| now - at < 1.5) {
            share.show_tooltip_text("Link copied");
            share.ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    pub(super) fn take(&mut self, got: Got) {
        match got {
            // The other sort was picked meanwhile.
            Got::Comments { newest, .. } if newest != self.newest => {}
            Got::Comments { parent, token, page, .. } => {
                let t = match parent {
                    Some(id) => self.replies.entry(id).or_default(),
                    None => &mut self.comments,
                };
                if !std::mem::take(&mut t.loading) {
                    return;
                }
                match page {
                    Ok(p) => {
                        // One just written may come again.
                        let new: Vec<_> = p.items.into_iter().filter(|c| t.items.iter().all(|x| x.id != c.id)).collect();
                        t.items.extend(new);
                        t.cont = p.cont;
                        if p.sorts[0].is_some() {
                            (self.sorts, self.count, self.wide.create) = (p.sorts, p.count, p.create);
                        }
                    }
                    Err(e) => (t.cont, t.error) = (Some(token), Some(format!("{e:#}"))),
                }
            }
            Got::Transcript(t) => {
                self.loading = false;
                self.transcript = Some(t.map_err(|e| format!("{e:#}")));
            }
            Got::Chat(page) => {
                self.loading = false;
                match page {
                    Ok(p) => {
                        self.chat.extend(p.items);
                        self.chat.drain(..self.chat.len().saturating_sub(CHAT_MAX));
                        self.chat_next = p.cont.map(|(token, wait)| (token, Instant::now() + wait));
                    }
                    Err(e) => self.chat_error = Some(format!("{e:#}")),
                }
            }
            Got::Rated(r) => self.rated(r),
            Got::Written(w) => self.written(w),
            Got::Form(id, f) => self.form(&id, f.ok()),
            Got::Reported(_) => {}
        }
    }
}

/// What was clicked in the comments.
enum Act {
    Go(Go),
    /// The whole of a long comment.
    More(String),
    /// Opens or closes the replies.
    Replies(String),
    /// The next comments, or replies to one.
    Load(Option<String>),
    /// Likes the comment, or dislikes it.
    Rate(String, bool),
    /// Opens a box to write in, by what it answers (`comments::NEW`: the video), with a start.
    Write(String, String),
    /// Closes it.
    Unwrite(String),
    /// Sends what is in it.
    Send(String),
    /// Opens YouTube's form to report it.
    Report(String),
}

/// The tallest the video gets: the top row stays above it and the title in sight below.
fn video_max_h(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() - 160.0).max(200.0)
}

/// The largest 16:9 in `w` by `max_h` that is so in whole pixels: the video would have a black line beside it.
fn fit_16_9(ui: &Ui, w: f32, max_h: f32) -> egui::Vec2 {
    let px = ui.pixels_per_point();
    vec2(16.0, 9.0) * (w / 16.0 * px).min(max_h / 9.0 * px).floor() / px
}

/// `add` in a column `w` wide, in the middle.
fn centred(ui: &mut Ui, w: f32, add: impl FnOnce(&mut Ui)) {
    let spacing = ui.spacing().item_spacing;
    let side = (ui.available_width() - w).max(0.0) / 2.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = spacing;
            ui.set_width(w);
            add(ui);
        });
    });
}

impl App {
    /// The video and its details; everything else is in the side
    /// panel, or below when there is none.
    pub(super) fn watch_page(&mut self, ui: &mut Ui, video: &Video, side: bool, behind: &glass::Backdrop) {
        let max_h = video_max_h(ui);
        self.scroller(("watch", &video.id)).show(ui, |ui| {
            pad(ui, |ui| {
                let size = fit_16_9(ui, ui.available_width(), max_h);
                centred(ui, size.x, |ui| {
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    self.player_view(ui, rect);
                    behind.round(ui.painter(), rect);
                    ui.add_space(12.0);
                    self.details(ui, video);
                    if !side {
                        ui.add_space(16.0);
                        self.tabs(ui, video);
                    }
                    ui.add_space(24.0);
                });
            });
        });
    }

    /// The page's own scroll, back at the video when a time in a text was clicked. Before anything
    /// is drawn, what was loaded for another video is let go.
    fn scroller(&mut self, id: (&str, &String)) -> egui::ScrollArea {
        self.panel_for(id.1);
        let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false);
        if std::mem::take(&mut self.panel.to_top) { area.vertical_scroll_offset(0.0) } else { area }
    }

    pub(super) fn panel_for(&mut self, id: &str) {
        if self.panel.id != id {
            self.panel = Panel { id: id.to_owned(), ..Default::default() };
        }
    }

    /// Theater view: the player is a black band the full width, the video in its middle; the rest
    /// below it, from edge to edge.
    pub(super) fn cinema_page(&mut self, ui: &mut Ui, video: &Video) {
        let max_h = video_max_h(ui);
        self.scroller(("cinema", &video.id)).show(ui, |ui| {
            let w = ui.available_width();
            let size = fit_16_9(ui, w, max_h);
            let (band, _) = ui.allocate_exact_size(vec2(w, size.y), Sense::hover());
            self.player_view(ui, band);
            ui.add_space(16.0);
            let col = w - 2.0 * PAD;
            centred(ui, col, |ui| {
                if col < 960.0 {
                    self.details(ui, video);
                    ui.add_space(24.0);
                    self.wide_comments(ui, video, false);
                    ui.add_space(16.0);
                    self.tabs(ui, video);
                    return;
                }
                let (gap, side) = (32.0, (col * 0.27).max(SIDE_W));
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (w, right) in [(col - side - gap, false), (side, true)] {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            ui.set_width(w);
                            if right {
                                self.tabs(ui, video);
                            } else {
                                self.details(ui, video);
                                ui.add_space(24.0);
                                self.wide_comments(ui, video, true);
                            }
                        });
                        if !right {
                            ui.add_space(gap);
                        }
                    }
                });
            });
        });
    }

    /// The side panel: the tabs stay put, what they show scrolls.
    pub(super) fn side_panel(&mut self, ui: &mut Ui, video: &Video) {
        let inner = ui.max_rect().shrink2(vec2(12.0, 0.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
        self.tab_row(&mut child, video);
        child.add_space(4.0);
        // These two scroll under what they keep at their top.
        if self.shown_tab(video) >= TRANSCRIPT {
            child.add_space(10.0);
            return self.tab(&mut child, video, f32::INFINITY);
        }
        egui::ScrollArea::vertical().id_salt(("side", self.side_tab, &video.id)).auto_shrink(false).show(&mut child, |ui| self.tab(ui, video, BOX_H));
    }

    fn tabs(&mut self, ui: &mut Ui, video: &Video) {
        self.tab_row(ui, video);
        ui.add_space(12.0);
        self.tab(ui, video, BOX_H);
    }

    /// The tabs this video has.
    fn tabs_of(&self, video: &Video) -> Vec<(usize, &'static str)> {
        let w = self.watches.get(&video.id).and_then(|w| w.as_ref().ok());
        let live = w.is_some_and(|w| w.extra.chat.is_some());
        let mut tabs = vec![(UP_NEXT, "Up next")];
        // In theater view they stand under the description.
        if !self.settings.cinema && w.is_some_and(|w| w.comments.is_some()) {
            tabs.push((COMMENTS, "Comments"));
        }
        if live {
            tabs.push((CHAT, "Chat"));
        } else if self.captions(&video.id).is_some() {
            tabs.push((TRANSCRIPT, "Transcript"));
        }
        tabs
    }

    fn captions(&self, id: &str) -> Option<&yt::Caption> {
        pick_caption(self.streams.get(id)?.1.as_ref().ok()?, &self.settings.caption)
    }

    fn tab_row(&mut self, ui: &mut Ui, video: &Video) {
        let (tabs, shown) = (self.tabs_of(video), self.shown_tab(video));
        let names: Vec<&str> = tabs.iter().map(|t| t.1).collect();
        if let Some(i) = Glass::of(ui).track(ui, &names, tabs.iter().position(|t| t.0 == shown).unwrap_or(0)) {
            self.side_tab = tabs[i].0;
        }
    }

    /// The tab picked; Up next for a video without it.
    fn shown_tab(&self, video: &Video) -> usize {
        self.tabs_of(video).into_iter().map(|t| t.0).find(|t| *t == self.side_tab).unwrap_or(UP_NEXT)
    }

    /// `max_h`: how tall a transcript or a chat may be.
    fn tab(&mut self, ui: &mut Ui, video: &Video, max_h: f32) {
        match self.shown_tab(video) {
            COMMENTS => self.comments_view(ui, video),
            TRANSCRIPT => return self.transcript_view(ui, video, max_h),
            CHAT => return self.chat_view(ui, video, max_h),
            _ => self.up_next(ui, video),
        }
        ui.add_space(16.0);
    }

    fn up_next(&mut self, ui: &mut Ui, video: &Video) {
        let w = match self.watches.get(&video.id) {
            Some(Ok(w)) => w,
            // The title says what went wrong.
            Some(Err(_)) => return,
            None => return related_bones(ui),
        };
        let mut hits = Hits::default();
        related_list(ui, &w.related, &self.saved, &mut hits);
        let now = ui.input(|i| i.time);
        self.hovering(hits.hovered, now);
        if let Some(v) = hits.save {
            self.toggle_saved(&v);
        }
        if let Some(v) = hits.open {
            self.open(Page::Watch(v));
        }
    }

    /// Title, channel, actions and description.
    fn details(&mut self, ui: &mut Ui, video: &Video) {
        let g = Glass::of(ui);
        let heading = |ui: &mut Ui, t: &str| ui.label(RichText::new(t).font(glass::bold(22.0)).color(g.text));
        let w = match self.watches.get(&video.id) {
            Some(Ok(w)) => w,
            Some(Err(e)) => {
                let e = e.clone();
                heading(ui, if video.title.is_empty() { "This video didn't load" } else { &video.title });
                if failed(ui, &e) {
                    self.watches.remove(&video.id);
                    self.streams.remove(&video.id);
                }
                return;
            }
            None => {
                if video.title.is_empty() {
                    bone(ui, 0.7, 24.0);
                } else {
                    heading(ui, &video.title);
                }
                bone(ui, 0.25, 14.0);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    dot(ui, 40.0);
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        bone(ui, 0.2, 14.0);
                        bone(ui, 0.14, 12.0);
                    });
                });
                ui.add_space(6.0);
                bone(ui, 0.9, 12.0);
                bone(ui, 0.6, 12.0);
                return;
            }
        };
        let full = filled(video, w);
        let (subs, views, date, liked, subscribed) = (w.subs.clone(), w.views.clone(), w.date.clone(), w.liked, w.subscribed);
        heading(ui, &full.title);
        ui.label(RichText::new([views, date].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ")).color(g.weak));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let name = one_line(ui, &full.channel, glass::semibold(15.0), g.text, (ui.max_rect().width() - 68.0).min(420.0));
            let subs = ui.painter().layout_no_wrap(subs, FontId::proportional(13.0), g.weak);
            let (rect, resp) = ui.allocate_exact_size(vec2(52.0 + name.size().x.max(subs.size().x) + 16.0, 44.0), Sense::click());
            let resp = named(resp, &full.channel);
            g.state(ui.painter(), rect, 22.0, g.text, &resp);
            avatar(ui, &full.avatar, &full.channel, pos2(rect.left() + 22.0, rect.center().y), 40.0);
            ui.painter().galley(pos2(rect.left() + 52.0, rect.top() + 4.0), name, g.text);
            ui.painter().galley(pos2(rect.left() + 52.0, rect.top() + 24.0), subs, g.weak);
            if !full.channel_id.is_empty() {
                self.pin_menu(&resp, &full);
            }
            if resp.clicked() && !full.channel_id.is_empty() {
                self.open(Page::Channel { id: full.channel_id.clone(), name: full.channel.clone() });
            }
            if account::CAN_SIGN_IN && !full.channel_id.is_empty() && if subscribed { g.tonal(ui, None, "Subscribed") } else { g.main(ui, "Subscribe") }.clicked() {
                self.subscribe(&video.id);
            }
            // The buttons stay together, under the channel when they don't fit beside it.
            let votes = self.votes.get(&video.id).map(|(l, d)| (short(*l), short(*d)));
            let room = ui.available_size_before_wrap().x;
            if room < 390.0 {
                ui.end_row();
            } else if self.settings.cinema {
                // At the column's right end, as on youtube.com.
                let w = votes.as_ref().map_or(0.0, |(l, d)| g.connected_w(ui, l) + g.connected_w(ui, d) + 8.0) + 3.0 * 44.0 + 2.0 * 8.0;
                ui.add_space((room - w - 1.0).max(0.0));
            }
            if let Some((likes, dislikes)) = votes {
                let (up, down) = (liked == Some(true), liked == Some(false));
                let [like, dislike] = g.connected(ui, [(if up { icon::LIKE_FILL } else { icon::LIKE }, &likes, if up { "Unlike" } else { "Like" }), (if down { icon::DISLIKE_FILL } else { icon::DISLIKE }, &dislikes, "Dislike (count from Return YouTube Dislike)")]);
                if account::CAN_SIGN_IN && (like.clicked() || dislike.clicked()) {
                    self.rate(&video.id, like.clicked());
                }
            }
            let url = format!("https://www.youtube.com/watch?v={}", video.id);
            let now = ui.input(|i| i.time);
            let share = g.icon_button(ui, icon::SHARE, 44.0, true, "Copy link");
            self.panel.copy_link(&share, url.clone());
            let mut copy = None;
            let saved = self.saved().iter().any(|s| s.id == video.id);
            if g.icon_button(ui, if saved { icon::BOOKMARK_FILL } else { icon::BOOKMARK }, 44.0, true, if saved { "Take it off Watch later" } else { "Watch later" }).clicked() {
                self.toggle_saved(&full);
            }
            let more = g.icon_button(ui, icon::MORE, 44.0, true, "More");
            let at = self.position_in(&video.id).filter(|at| *at >= 1.0);
            let transcript = self.tabs_of(video).iter().any(|t| t.0 == TRANSCRIPT);
            egui::Popup::menu(&more).show(|ui| {
                if ui.button("Copy link").clicked() {
                    copy = Some(url.clone());
                }
                if let Some(at) = at
                    && ui.button(format!("Copy link at {}", hms(at))).clicked()
                {
                    copy = Some(format!("{url}&t={}s", at as u64));
                }
                if ui.button("Open on youtube.com").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
                }
                if ui.button(if saved { "Remove from Watch later" } else { "Watch later" }).clicked() {
                    self.toggle_saved(&full);
                }
                if transcript && ui.button("Transcript").clicked() {
                    self.side_tab = TRANSCRIPT;
                }
            });
            if let Some(url) = copy {
                ui.ctx().copy_text(url);
                self.panel.copied = Some(now);
            }
        });
        ui.add_space(8.0);
        self.description(ui, &video.id);
    }

    /// How far `id` has played, if it is what plays.
    fn position_in(&self, id: &str) -> Option<f64> {
        self.now.as_ref().filter(|n| n.video.id == id).and(self.player.as_ref()?.as_ref().ok()).map(|p| p.position())
    }

    fn seek_in(&self, id: &str, to: f64) {
        if let (Some(_), Some(Ok(p))) = (self.position_in(id), &self.player) {
            p.seek(to);
        }
    }

    /// Follows a link in a text under the video.
    fn follow(&mut self, go: Go) {
        match go {
            Go::Seek(at) => {
                self.seek_in(&self.panel.id, at);
                self.panel.to_top = true;
            }
            Go::Video(id) => self.open(Page::Watch(Video { id, ..Default::default() })),
            Go::Channel { id, name } => self.open(Page::Channel { id, name }),
            Go::Search(q) => {
                self.query = q.clone();
                self.open(Page::Search(q));
            }
            Go::Web(url) => self.ctx.open_url(egui::OpenUrl::new_tab(url)),
        }
    }

    /// The first lines of the description, all of it once asked for; and the chapters.
    fn description(&mut self, ui: &mut Ui, id: &str) {
        let Some(Ok(w)) = self.watches.get(id) else { return };
        let (text, chapters) = (&w.extra.description, &w.extra.chapters);
        let (whole, listed) = (self.panel.open.contains(DESCRIPTION), self.panel.open.contains(CHAPTERS));
        let (mut followed, mut toggle) = (None, None);
        ui.spacing_mut().item_spacing.y = 6.0;
        let cut = if text.text.is_empty() { false } else {
            // Blank lines would take up the few there are.
            let flat = if whole { None } else { Some(Rich { text: text.text.replace('\n', " "), links: text.links.clone() }) };
            let (go, cut) = rich(ui, flat.as_ref().unwrap_or(text), 14.0, if whole { usize::MAX } else { 3 });
            followed = go;
            cut
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            if (whole || cut) && quiet(ui, if whole { "Show less" } else { "Show more" }).clicked() {
                toggle = Some(DESCRIPTION);
            }
            if !chapters.is_empty() && quiet(ui, &if listed { "Hide chapters".to_owned() } else { format!("{} chapters", chapters.len()) }).clicked() {
                toggle = Some(CHAPTERS);
            }
        });
        if listed {
            let g = Glass::of(ui);
            let at = self.position_in(id);
            let here = at.and_then(|at| chapters.iter().rposition(|c| c.0 <= at));
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (start, name)) in chapters.iter().enumerate() {
                if line_row(ui, &g, *start, name, here == Some(i)).clicked() {
                    followed = Some(Go::Seek(*start));
                }
            }
        }
        if let Some(k) = toggle {
            flip(&mut self.panel.open, k);
        }
        if let Some(go) = followed {
            self.follow(go);
        }
    }

    fn load_comments(&mut self, parent: Option<String>) {
        let t = match &parent {
            Some(id) => self.panel.replies.entry(id.clone()).or_default(),
            None => &mut self.panel.comments,
        };
        let Some(token) = t.cont.take().filter(|_| !t.loading) else { return };
        (t.loading, t.error) = (true, None);
        let (yt, id, newest) = (self.yt.clone(), self.panel.id.clone(), self.panel.newest);
        self.spawn(async move {
            let page = yt.comments(&id, &token).await;
            Msg::Panel(id, Got::Comments { parent, newest, token, page })
        });
    }

    /// The first page of them, once.
    fn first_comments(&mut self, video: &Video) {
        let Some(Ok(w)) = self.watches.get(&video.id) else { return };
        let first = &mut self.panel.comments;
        if first.items.is_empty() && first.cont.is_none() && !first.loading && self.panel.sorts[0].is_none() {
            first.cont = w.comments.clone();
            self.load_comments(None);
        }
    }

    pub(super) fn comments_view(&mut self, ui: &mut Ui, video: &Video) {
        let g = Glass::of(ui);
        if !matches!(self.watches.get(&video.id), Some(Ok(_))) {
            return;
        }
        self.first_comments(video);
        let mut sort = None;
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            let count = if self.panel.count.is_empty() { "Comments".to_owned() } else { format!("{} comments", self.panel.count) };
            ui.label(RichText::new(count).font(glass::semibold(15.0)).color(g.text));
            if self.panel.sorts[1].is_some() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for (newest, name) in [(true, "Newest"), (false, "Top")] {
                        if choice(ui, name, self.panel.newest == newest).clicked() && self.panel.newest != newest {
                            sort = Some(newest);
                        }
                    }
                });
            }
        });
        ui.add_space(8.0);
        let mut acts = Vec::new();
        for c in &self.panel.comments.items {
            lazily(ui, &c.id, |ui| comment(ui, c, &self.panel, 32.0, &mut acts));
        }
        let t = &self.panel.comments;
        if let Some(e) = &t.error {
            if failed(ui, e) {
                acts.push(Act::Load(None));
            }
        } else if t.loading || t.cont.is_some() {
            // They page on before the end of them is seen.
            let r = ui.vertical(|ui| (0..if t.items.is_empty() { 6 } else { 2 }).for_each(|_| comment_bones(ui, 32.0))).response;
            if !t.loading && nearly(ui, r.rect, AHEAD) {
                acts.push(Act::Load(None));
            }
        } else if t.items.is_empty() {
            ui.weak("No comments yet.");
        }
        if let Some(newest) = sort {
            return self.sort_comments(newest);
        }
        self.comment_acts(acts);
    }

    fn sort_comments(&mut self, newest: bool) {
        let p = &mut self.panel;
        p.newest = newest;
        p.comments = Thread { cont: p.sorts[usize::from(newest)].clone(), ..Default::default() };
        p.replies.clear();
        p.replies_open.clear();
        self.load_comments(None);
    }

    fn comment_acts(&mut self, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Go(go) => self.follow(go),
                Act::More(id) => flip(&mut self.panel.open, &id),
                Act::Load(parent) => self.load_comments(parent),
                Act::Replies(id) => {
                    flip(&mut self.panel.replies_open, &id);
                    if !self.panel.replies.contains_key(&id) {
                        let cont = find_comment(&self.panel, &id).and_then(|c| c.replies.clone());
                        self.panel.replies.insert(id.clone(), Thread { cont, ..Default::default() });
                        self.load_comments(Some(id));
                    }
                }
                Act::Rate(id, up) => self.rate_comment(&id, up),
                Act::Write(id, start) => self.write(id, start),
                Act::Unwrite(id) => drop(self.panel.wide.drafts.remove(&id)),
                Act::Send(id) => self.send_comment(&id),
                Act::Report(id) => self.report_comment(id),
            }
        }
    }

    /// The words, the one being said lit and kept in sight while the pointer is elsewhere.
    fn transcript_view(&mut self, ui: &mut Ui, video: &Video, max_h: f32) {
        if self.panel.transcript.is_none() && !self.panel.loading {
            let Some(url) = self.captions(&video.id).map(|c| c.url.clone()) else { return };
            self.panel.loading = true;
            let (yt, id) = (self.yt.clone(), video.id.clone());
            self.spawn(async move { Msg::Panel(id, Got::Transcript(yt.transcript(&url).await)) });
        }
        let g = Glass::of(ui);
        let at = self.position_in(&video.id);
        let panel = &mut self.panel;
        let lines = match &panel.transcript {
            Some(Ok(l)) => l,
            Some(Err(e)) => {
                if failed(ui, e) {
                    panel.transcript = None;
                }
                return;
            }
            None => return (0..12).for_each(|i| bone(ui, [0.9, 0.7, 0.8][i % 3], 14.0)),
        };
        if lines.is_empty() {
            ui.weak("This video's captions have no words.");
            return;
        }
        let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        ui.painter().rect_filled(field, 18.0, g.surf);
        paint_icon(ui, icon::SEARCH, pos2(field.left() + 18.0, field.center().y), 16.0, g.weak);
        let edit = Rect::from_min_max(pos2(field.left() + 34.0, field.top() + 4.0), field.max - vec2(12.0, 4.0));
        ui.put(edit, egui::TextEdit::singleline(&mut panel.find).hint_text("Find in transcript").frame(egui::Frame::NONE).align(Align2::LEFT_CENTER));
        ui.add_space(4.0);
        let find = panel.find.trim().to_lowercase();
        let here = at.and_then(|at| lines.iter().rposition(|l| l.at <= at));
        let mut to = None;
        let area = egui::ScrollArea::vertical().id_salt(("transcript", &video.id, find.is_empty())).auto_shrink([false, max_h.is_finite()]).min_scrolled_height(max_h.min(BOX_H)).max_height(max_h);
        area.show(ui, |ui| {
            // Someone reading elsewhere in it isn't pulled back.
            let reading = ui.rect_contains_pointer(ui.clip_rect());
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut none = true;
            for (i, l) in lines.iter().enumerate().filter(|(_, l)| find.is_empty() || l.text.to_lowercase().contains(&find)) {
                none = false;
                let on = here == Some(i);
                if on && panel.line != here && !reading && find.is_empty() {
                    panel.line = here;
                    ui.scroll_to_rect(Rect::from_min_size(ui.cursor().min, vec2(1.0, 28.0)), Some(Align::Center));
                }
                lazily(ui, i, |ui| {
                    if line_row(ui, &g, l.at, &l.text, on).clicked() {
                        to = Some(l.at);
                    }
                });
            }
            if none {
                ui.weak("Nothing found.");
            }
            ui.add_space(16.0);
        });
        if let Some(to) = to {
            self.seek_in(&video.id, to);
        }
    }

    /// A live video's chat, to read.
    fn chat_view(&mut self, ui: &mut Ui, video: &Video, max_h: f32) {
        let g = Glass::of(ui);
        let p = &self.panel;
        let token = match &p.chat_next {
            Some((token, at)) => {
                let wait = at.saturating_duration_since(Instant::now());
                ui.ctx().request_repaint_after(wait);
                wait.is_zero().then(|| token.clone())
            }
            None if p.chat.is_empty() => self.watches.get(&video.id).and_then(|w| w.as_ref().ok()?.extra.chat.clone()),
            None => None,
        };
        if let Some(token) = token.filter(|_| !p.loading && p.chat_error.is_none()) {
            self.panel.loading = true;
            let (yt, id) = (self.yt.clone(), video.id.clone());
            self.spawn(async move { Msg::Panel(id, Got::Chat(yt.chat(&token).await)) });
        }
        if let Some(e) = &self.panel.chat_error {
            if failed(ui, e) {
                (self.panel.chat_error, self.panel.chat_next) = (None, None);
                self.panel.chat.clear();
            }
            return;
        }
        if self.panel.chat.is_empty() {
            if self.panel.chat_next.is_some() {
                ui.weak("No messages yet.");
            } else {
                (0..8).for_each(|_| comment_bones(ui, 24.0));
            }
            return;
        }
        egui::ScrollArea::vertical().id_salt(("chat", &video.id)).auto_shrink([false, max_h.is_finite()]).min_scrolled_height(max_h.min(BOX_H)).max_height(max_h).stick_to_bottom(true).show(ui, |ui| {
            for m in &self.panel.chat {
                ui.horizontal_top(|ui| {
                    let c = dot(ui, 24.0);
                    avatar(ui, &m.avatar, &m.author, c, 24.0);
                    let mut job = LayoutJob::default();
                    job.append(&m.author, 0.0, egui::TextFormat::simple(glass::semibold(13.0), g.weak));
                    if !m.paid.is_empty() {
                        job.append(&m.paid, 8.0, egui::TextFormat::simple(glass::semibold(13.0), g.text));
                    }
                    job.append(&m.text, 8.0, egui::TextFormat::simple(FontId::proportional(14.0), g.text));
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        ui.label(job);
                    });
                });
            }
            ui.add_space(16.0);
        });
    }
}

/// The related videos as compact rows.
fn related_list(ui: &mut Ui, items: &[Video], saved: &[Video], hits: &mut Hits) {
    let g = Glass::of(ui);
    ui.spacing_mut().item_spacing.y = 4.0;
    for v in items {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
        if !ui.is_rect_visible(rect) {
            covers::ahead(ui, &cover(ui, v, row_parts(rect).0.width()).0, rect);
            continue;
        }
        let resp = named(resp, &v.title);
        g.state(ui.painter(), rect, glass::radius(), g.text, &resp);
        // Not `hovered`: the menu's button is part of the row.
        if resp.contains_pointer() {
            hits.hovered = Some(v.id.clone());
        }
        let (pic, text) = row_parts(rect);
        thumb(ui, v, pic, glass::radius().min(10.0) as u8);
        let mut child = ui.new_child(UiBuilder::new().max_rect(text));
        // Text that can be selected would take the row's clicks.
        child.style_mut().interaction.selectable_labels = false;
        child.spacing_mut().item_spacing.y = 2.0;
        child.label(title_job(&child, &v.title, 14.0, g.text));
        // Clear of the menu's button.
        child.set_max_width(text.width() - 24.0);
        for line in [&v.channel, &v.meta] {
            child.add(egui::Label::new(RichText::new(line.trim()).color(g.weak).size(12.5)).truncate());
        }
        if resp.clicked() {
            hits.open = Some(v.clone());
        }
        // Over the row, so its clicks are its own.
        let dots = Rect::from_min_size(rect.max - vec2(34.0, 36.0), vec2(32.0, 32.0));
        let more = named(ui.interact(dots, resp.id.with("more"), Sense::click()), "More options");
        g.state(ui.painter(), dots, 16.0, g.text, &more);
        if resp.contains_pointer() || more.has_focus() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&more)) {
            paint_icon(ui, icon::MORE, dots.center(), 20.0, g.weak);
        }
        egui::Popup::menu(&more).show(|ui| {
            let url = format!("https://www.youtube.com/watch?v={}", v.id);
            if ui.button(if saved.iter().any(|s| s.id == v.id) { "Remove from Watch later" } else { "Watch later" }).clicked() {
                hits.save = Some(v.clone());
            }
            if ui.button("Open in browser").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
            }
            if ui.button("Copy link").clicked() {
                ui.ctx().copy_text(url);
            }
        });
    }
}

const ROW_H: f32 = 86.0;

/// Where the picture and the text of a compact row go.
fn row_parts(rect: Rect) -> (Rect, Rect) {
    let pic = Rect::from_min_size(rect.min + vec2(4.0, 6.0), vec2(132.0, 74.0));
    (pic, Rect::from_min_max(pos2(pic.right() + 12.0, rect.top() + 7.0), rect.max - vec2(4.0, 2.0)))
}

fn related_bones(ui: &mut Ui) {
    let g = Glass::of(ui);
    ui.spacing_mut().item_spacing.y = 4.0;
    for _ in 0..8 {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
        let (pic, text) = row_parts(rect);
        ui.painter().rect_filled(pic, 10.0, g.surf);
        for (y, w) in [(4.0, 1.0), (24.0, 0.7), (48.0, 0.5)] {
            ui.painter().rect_filled(Rect::from_min_size(text.min + vec2(0.0, y), vec2(text.width() * w, 12.0)), 6.0, g.surf);
        }
    }
}

/// Where a line of text will be, `w` of the width there is.
fn bone(ui: &mut Ui, w: f32, h: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() * w, h), Sense::hover());
    ui.painter().rect_filled(rect, h / 2.0, Glass::of(ui).surf);
}

/// Where a round picture goes: its middle.
fn dot(ui: &mut Ui, size: f32) -> egui::Pos2 {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, Glass::of(ui).surf);
    rect.center()
}

pub(super) fn comment_bones(ui: &mut Ui, size: f32) {
    ui.horizontal_top(|ui| {
        dot(ui, size);
        ui.vertical(|ui| {
            bone(ui, 0.4, 12.0);
            bone(ui, 0.9, 12.0);
            bone(ui, 0.6, 12.0);
        });
    });
    ui.add_space(12.0);
}

/// What went wrong, and whether Try again was clicked.
pub(super) fn failed(ui: &mut Ui, e: &str) -> bool {
    ui.label(RichText::new(e).color(Glass::of(ui).weak));
    Glass::of(ui).tonal(ui, None, "Try again").clicked()
}

/// Puts `k` in `set`, or takes it out.
fn flip(set: &mut HashSet<String>, k: &str) {
    if !set.remove(k) {
        set.insert(k.to_owned());
    }
}

/// How far below what is in sight the next comments are asked for: a page of them takes about a second.
const AHEAD: f32 = 2000.0;

/// Whether `rect` is in sight, or will be `by` further.
fn nearly(ui: &Ui, rect: Rect, by: f32) -> bool {
    ui.clip_rect().expand2(vec2(0.0, by)).intersects(rect)
}

/// Draws `add` only when it is in sight, or soon will be (its pictures are there by then), once its
/// height is known.
fn lazily(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    let key = ui.scope_id().with(("height", &id));
    let w = ui.available_width();
    if let Some((for_w, h)) = ui.data(|d| d.get_temp::<(f32, f32)>(key))
        && for_w == w
        && !nearly(ui, Rect::from_min_size(ui.cursor().min, vec2(w, h)), 500.0)
    {
        ui.allocate_exact_size(vec2(w, h), Sense::hover());
        return;
    }
    let h = ui.push_id(id, |ui| ui.vertical(add)).response.rect.height();
    ui.data_mut(|d| d.insert_temp(key, (w, h)));
}

/// A word to click: quiet, lit under the pointer.
fn quiet(ui: &mut Ui, label: &str) -> egui::Response {
    choice(ui, label, false)
}

/// One of a few words to pick from.
fn choice(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    let g = Glass::of(ui);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), glass::semibold(13.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x, 24.0), Sense::click());
    let ink = if on || resp.hovered() || resp.has_focus() { g.text } else { g.weak };
    ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, ink);
    named(resp, label)
}

pub(super) fn one_line(ui: &Ui, text: &str, font: FontId, color: Color32, w: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
    ui.painter().layout_job(job)
}

/// A line that starts at a time: of the transcript, or a chapter.
fn line_row(ui: &mut Ui, g: &Glass, at: f64, text: &str, on: bool) -> egui::Response {
    const TIME_W: f32 = 54.0;
    let ink = if on { g.text } else { g.weak };
    let w = ui.available_width();
    let galley = ui.painter().layout(text.to_owned(), if on { glass::semibold(14.0) } else { FontId::proportional(14.0) }, ink, w - TIME_W - 6.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, galley.size().y + 12.0), Sense::click());
    g.state(ui.painter(), rect, 8.0, g.text, &resp);
    ui.painter().text(rect.min + vec2(6.0, 7.0), Align2::LEFT_TOP, hms(at), FontId::proportional(12.5), ink);
    ui.painter().galley(rect.min + vec2(TIME_W, 6.0), galley, ink);
    named(resp, text)
}

/// A text with links in it, in at most `rows`: the link clicked, and whether some of it was cut.
fn rich(ui: &mut Ui, r: &Rich, size: f32, rows: usize) -> (Option<Go>, bool) {
    let g = Glass::of(ui);
    let font = FontId::proportional(size);
    let link = if g.dark { Color32::from_rgb(0x8A, 0xB4, 0xF8) } else { Color32::from_rgb(0x0B, 0x57, 0xD0) };
    let mut job = LayoutJob::default();
    let mut end = 0;
    for (at, _) in &r.links {
        job.append(&r.text[end..at.start], 0.0, egui::TextFormat::simple(font.clone(), g.text));
        job.append(&r.text[at.clone()], 0.0, egui::TextFormat::simple(font.clone(), link));
        end = at.end;
    }
    job.append(&r.text[end..], 0.0, egui::TextFormat::simple(font, g.text));
    job.wrap.max_rows = rows;
    let (pos, galley, resp) = egui::Label::new(job).selectable(true).layout_in_ui(ui);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &r.text));
    let cut = galley.elided;
    let over = resp.interact_pointer_pos().or(resp.hover_pos()).and_then(|p| {
        let c = galley.cursor_from_pos(p - pos);
        // Past the end of a line it gives the line's last letter.
        let near = galley.pos_from_cursor(c).expand2(vec2(size, 4.0)).contains(p - pos.to_vec2());
        let i = r.text.char_indices().nth(c.index.0).map_or(r.text.len(), |(i, _)| i);
        r.links.iter().find(|(at, _)| near && at.contains(&i))
    });
    egui::text_selection::LabelSelectionState::label_text_selection(ui, &resp, pos, galley, g.text, egui::Stroke::NONE);
    if over.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    (over.filter(|_| resp.clicked()).map(|(_, go)| go.clone()), cut)
}

fn find_comment<'a>(panel: &'a Panel, id: &str) -> Option<&'a Comment> {
    panel.comments.items.iter().chain(panel.replies.values().flat_map(|t| &t.items)).find(|c| c.id == id)
}

/// A comment, its picture `size` across, and the replies to it when they are open.
fn comment(ui: &mut Ui, c: &Comment, panel: &Panel, size: f32, acts: &mut Vec<Act>) {
    let g = Glass::of(ui);
    let channel = |acts: &mut Vec<Act>| acts.push(Act::Go(Go::Channel { id: c.channel_id.clone(), name: c.author.trim_start_matches('@').to_owned() }));
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (at, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        avatar(ui, &c.avatar, c.author.trim_start_matches('@'), at.center(), size);
        if named(resp, &c.author).clicked() {
            channel(acts);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if !c.pinned.is_empty() {
                ui.label(RichText::new(&c.pinned).color(g.weak).size(12.5));
            }
            // The name, and the time after it.
            let time = ui.painter().layout_no_wrap(c.time.clone(), FontId::proportional(12.5), g.weak);
            let pill = if c.creator { 8.0 } else { 0.0 };
            let name = one_line(ui, &c.author, glass::semibold(13.0), g.text, ui.available_width() - time.size().x - 8.0 - 2.0 * pill);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
            let tag = Rect::from_min_size(row.min, vec2(name.size().x + 2.0 * pill, 18.0));
            if c.creator {
                ui.painter().rect_filled(tag.expand2(vec2(0.0, 1.0)), 10.0, g.hov);
            }
            let resp = named(ui.interact(tag, ui.scope_id().with("author"), Sense::click()), &c.author);
            ui.painter().galley(pos2(tag.left() + pill, tag.center().y - name.size().y / 2.0), name, g.text);
            ui.painter().galley(pos2(tag.right() + 8.0, tag.center().y - time.size().y / 2.0), time, g.weak);
            if resp.clicked() {
                channel(acts);
            }
            let whole = panel.open.contains(&c.id);
            let (go, cut) = rich(ui, &c.text, 14.0, if whole { usize::MAX } else { 4 });
            acts.extend(go.map(Act::Go));
            if (cut || whole) && quiet(ui, if whole { "Show less" } else { "Read more" }).clicked() {
                acts.push(Act::More(c.id.clone()));
            }
            let open = panel.replies_open.contains(&c.id);
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                let (at, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                paint_icon(ui, icon::LIKE, at.center(), 15.0, g.weak);
                ui.label(RichText::new(if c.likes == "0" { "" } else { &c.likes }).color(g.weak).size(12.5));
                if !c.heart.is_empty() {
                    ui.add_space(8.0);
                    let (at, resp) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                    paint_icon(ui, icon::HEART, at.center(), 15.0, Color32::from_rgb(0xF2, 0x3F, 0x4B));
                    resp.on_hover_text(&c.heart);
                }
                if c.replies.is_some() {
                    ui.add_space(10.0);
                    let label = match (open, c.reply_count.as_str()) {
                        (true, _) => "Hide replies".to_owned(),
                        (_, "1") => "1 reply".to_owned(),
                        (_, n) => format!("{n} replies"),
                    };
                    if quiet(ui, &label).clicked() {
                        acts.push(Act::Replies(c.id.clone()));
                    }
                }
            });
            let Some(t) = panel.replies.get(&c.id).filter(|_| open) else { return };
            ui.add_space(6.0);
            for r in &t.items {
                ui.push_id(&r.id, |ui| comment(ui, r, panel, 24.0, acts));
            }
            if t.loading {
                comment_bones(ui, 24.0);
            } else if let Some(e) = &t.error {
                if failed(ui, e) {
                    acts.push(Act::Load(Some(c.id.clone())));
                }
            } else if t.cont.is_some() && quiet(ui, "Show more replies").clicked() {
                acts.push(Act::Load(Some(c.id.clone())));
            }
        });
    });
    ui.add_space(if size < 32.0 { 2.0 } else { 6.0 });
}
