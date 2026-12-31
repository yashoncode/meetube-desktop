//! The pages one looks for videos on: Home, search, channels, playlists and Settings, with the
//! search field and its suggestions.

use std::hash::{BuildHasher, RandomState};

use egui::{Id, ScrollArea, TextEdit, Vec2, scroll_area::ScrollBarVisibility};

use super::*;
use crate::covers;
use crate::yt::Kind;
use crate::yt_browse::{About, Channel, DATES, KINDS, LENGTHS, ORDERS, Playlist, Shelf};

/// The About "tab", after the channel's own.
const ABOUT: usize = usize::MAX;
/// Where a page's title starts under the top row.
const TOP: f32 = 12.0;
pub(super) const RECENT_MAX: usize = 8;
/// The pages of Settings under their headings: icon, name, and what is there.
type Parts = &'static [(glass::Icon, &'static str, &'static str)];
const SETTINGS: &[(&str, Parts)] = &[
    ("Look", &[
        (icon::PALETTE, "Appearance", "Theme, colour, corners and cards"),
        (icon::GLOW, "Glow and motion", "Light round the window and the player, and previews"),
        (icon::SHAPES, "Icon and spinner", "The app's icon, and what turns while something loads"),
        (icon::LANGUAGE, "Language and text", "Language, font and the size of everything"),
    ]),
    ("Videos", &[
        (icon::PLAY, "Playback", "Quality, captions, sponsors and what plays next"),
        (icon::MINI, "Player", "Buttons, mini player and seek bar"),
        (icon::VOLUME, "Sound", "Equalizer, effects and output"),
    ]),
    ("Music", &[
        (icon::MEETUNE, "MeeTune", "Player styles, covers and lyrics"),
    ]),
    ("More", &[
        (icon::PHONE, "Phone", "Your phone as the remote"),
        (icon::INFO, "About", "Version, updates and licence"),
    ]),
];
/// Lists left behind that Back finds as they were, and for how long.
const KEPT_MAX: usize = 8;
const KEPT_FRESH: Duration = Duration::from_secs(1800);

/// What came for the list on show.
pub(super) enum Got {
    Channel(Channel),
    /// The channel's videos in another order.
    Sorted(yt::Page),
    About(About),
    Playlist(Playlist),
}

/// What is under the search field while it is typed in.
#[derive(Default)]
pub(super) struct Suggest {
    pub(super) open: bool,
    /// What `items` are for.
    of: String,
    items: Vec<String>,
    /// The one the arrow keys are on.
    at: Option<usize>,
}

/// An error in words for people.
pub(super) fn why(e: &anyhow::Error) -> String {
    log::warn!("a list: {e:?}");
    match e.downcast_ref::<reqwest::Error>() {
        Some(e) if e.is_connect() || e.is_timeout() => "YouTube can't be reached. Check your connection.".into(),
        Some(e) if e.status().is_some_and(|s| s.as_u16() == 429) => "YouTube wants a short break from this network.".into(),
        Some(_) => "YouTube's answer made no sense.".into(),
        None => format!("{e:#}"),
    }
}

/// Where what was typed or pasted leads: a link to its video, playlist or channel, else a search.
pub(super) fn target(q: &str) -> Page {
    let q = q.trim();
    let part = |mark: &str| q.split_once(mark).map(|(_, r)| r.split(['&', '?', '/', '#']).next().unwrap_or_default().to_owned()).filter(|r| !r.is_empty());
    let link = q.contains("youtube.com/") || q.contains("youtu.be/");
    if link && let Some(page) = linked(q) {
        return page;
    }
    if link && let Some(id) = part("list=") {
        return Page::Playlist { id, title: String::new() };
    }
    if link && let Some(id) = part("/channel/").or_else(|| part("/@").map(|h| format!("@{h}"))) {
        return Page::Channel { id, name: String::new() };
    }
    Page::Search(q.to_owned())
}

impl App {
    // ------------------------------------------------------------------ loading

    /// The list of the page just come to: as it was left, if that isn't long ago.
    pub(super) fn enter_list(&mut self, page: Page) {
        if let Page::Search(q) = &page {
            self.query = q.clone();
        }
        let forced = self.list_page.is_none();
        let old = std::mem::take(&mut self.list);
        if forced {
            self.list.filters = old.filters;
        }
        if let Some(p) = self.list_page.replace(page.clone()).filter(|_| !old.loading && old.error.is_none()) {
            self.kept.retain(|(k, _, _)| *k != p);
            self.kept.push((p, Instant::now(), old));
            if self.kept.len() > KEPT_MAX {
                self.kept.remove(0);
            }
        }
        match self.kept.iter().position(|(p, at, _)| !forced && *p == page && at.elapsed() < KEPT_FRESH) {
            Some(i) => self.list = self.kept.remove(i).2,
            None => self.reload(),
        }
    }

    fn browse(&self, fut: impl Future<Output = anyhow::Result<Got>> + Send + 'static) {
        let key = self.list.key;
        self.spawn(async move { Msg::Browse { key, got: fut.await } });
    }

    pub(super) fn load_channel(&self, id: String, params: String, query: Option<String>) {
        let yt = self.yt.clone();
        self.browse(async move { yt.channel(&id, &params, query.as_deref()).await.map(Got::Channel) });
    }

    pub(super) fn load_playlist(&self, id: String) {
        let yt = self.yt.clone();
        self.browse(async move { yt.playlist(&id).await.map(Got::Playlist) });
    }

    /// Empties the list under a channel's header, for what is asked for next.
    fn clear_under(&mut self) {
        self.next_key += 1;
        let l = &mut self.list;
        (l.key, l.loading, l.error, l.cont) = (self.next_key, true, None, None);
        l.items.clear();
        if let Some(c) = &mut l.channel {
            c.shelves.clear();
        }
    }

    fn channel_tab(&mut self, tab: usize) {
        self.clear_under();
        self.list.sort = 0;
        let Some(c) = &mut self.list.channel else { return };
        c.tab = tab;
        c.sorts.clear();
        let (yt, id, about) = (self.yt.clone(), c.id.clone(), c.about.clone());
        match c.tabs.get(tab).map(|(_, p)| p.clone()) {
            Some(params) => self.load_channel(id, params, None),
            None if self.list.about.is_some() => self.list.loading = false,
            None => self.browse(async move { yt.about(&about.unwrap_or_default()).await.map(Got::About) }),
        }
    }

    fn channel_sort(&mut self, i: usize) {
        let Some(c) = &self.list.channel else { return };
        let Some((_, token)) = c.sorts.get(i) else { return };
        // When Latest has no command of its own, opening Videos again restores it.
        let Some(token) = token.clone() else { return self.channel_tab(c.tab) };
        self.clear_under();
        self.list.sort = i;
        let yt = self.yt.clone();
        self.browse(async move { yt.browse_more(&token).await.map(Got::Sorted) });
    }

    pub(super) fn got(&mut self, got: anyhow::Result<Got>) {
        self.list.loading = false;
        match got {
            Ok(Got::Channel(mut c)) => {
                let page = std::mem::take(&mut c.page);
                if self.settings.hide_shorts {
                    if let Some(i) = c.tabs.iter().position(|t| t.0 == "Shorts") {
                        c.tabs.remove(i);
                        c.tab -= usize::from(c.tab > i);
                    }
                    c.shelves.iter_mut().for_each(|s| s.items.retain(|v| !v.is_short()));
                    c.shelves.retain(|s| !s.items.is_empty());
                }
                // Few channels lay out a Home; the others show their videos there.
                let next = (c.tabs.get(c.tab).is_some_and(|t| t.0 == "Home") && c.shelves.is_empty() && page.items.is_empty()).then_some(c.tab + 1).filter(|i| *i < c.tabs.len());
                self.list.channel = Some(c);
                match next {
                    Some(i) => self.channel_tab(i),
                    None => self.append(page, false),
                }
            }
            Ok(Got::Sorted(page)) => self.append(page, false),
            Ok(Got::About(a)) => self.list.about = Some(a),
            Ok(Got::Playlist(mut p)) => {
                let page = std::mem::take(&mut p.page);
                self.list.playlist = Some(p);
                self.append(page, false);
            }
            Err(e) => self.list.error = Some(why(&e)),
        }
    }

    /// Past the end of a page: enough for its last row to get out from behind the mini player, or MeeTune's pill.
    pub(super) fn end_space(&self, ui: &mut Ui) {
        ui.add_space(if self.now.is_some() { 330.0 } else if self.tune.started { 96.0 } else { 24.0 });
    }

    /// Plays `videos` one after the other.
    pub(super) fn play_all(&mut self, videos: Vec<Video>) {
        self.queue = videos.into();
        if let Some(v) = self.queue.pop_front() {
            self.open(Page::Watch(v));
        }
    }

    // ------------------------------------------------------------------ the search field

    pub(super) fn focus_search(&mut self) {
        // The slash itself isn't typed.
        self.ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t == "/")));
        self.ctx.memory_mut(|m| m.request_focus(Id::unique("search")));
        self.suggest.open = true;
    }

    pub(super) fn search_for(&mut self, q: &str) {
        if self.tune.on {
            return self.tune_search(q);
        }
        let page = target(q);
        self.suggest.open = false;
        self.ctx.memory_mut(|m| m.surrender_focus(Id::unique("search")));
        if let Page::Search(q) = &page {
            if q.is_empty() {
                return;
            }
            self.query = q.clone();
            self.recent.retain(|r| r != q);
            self.recent.insert(0, q.clone());
            self.recent.truncate(RECENT_MAX);
            self.search_glow.opened(&self.ctx);
        }
        self.open(page);
    }

    pub(super) fn suggested(&mut self, of: String, items: Vec<String>) {
        if of == self.query {
            (self.suggest.of, self.suggest.items, self.suggest.at) = (of, items, None);
        }
    }

    pub(super) fn search_field(&mut self, ui: &mut Ui, field: Rect) {
        let g = Glass::of(ui);
        let id = Id::unique("search");
        let typing = ui.memory(|m| m.has_focus(id));
        let empty = self.query.is_empty();
        let shown: Vec<String> = if empty { self.recent.clone() } else { self.suggest.items.clone() };
        let list = self.suggest.open && !shown.is_empty();
        // Before the field sees them: it would move its cursor, or give up the focus.
        if typing && list {
            let n = shown.len();
            let (up, down) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)));
            let at = self.suggest.at;
            if down {
                self.suggest.at = at.map_or(Some(0), |a| Some(a + 1).filter(|a| *a < n));
            } else if up {
                self.suggest.at = at.map_or(Some(n - 1), |a| a.checked_sub(1));
            }
        }
        g.glass(ui.painter(), field, 22.0, g.surf);
        paint_icon(ui, icon::SEARCH, pos2(field.left() + 24.0, field.center().y), 18.0, g.weak);
        // The microphone's room.
        let mic = if cfg!(windows) { 36.0 } else { 0.0 };
        let edit = Rect::from_min_max(pos2(field.left() + 44.0, field.top() + 6.0), pos2(field.right() - 44.0 - mic, field.bottom() - 6.0));
        let under = ui.painter().add(egui::Shape::Noop);
        let r = ui.put(edit, TextEdit::singleline(&mut self.query).id(id).hint_text(tr("Search")).frame(egui::Frame::NONE).align(Align2::LEFT_CENTER).font(FontId::proportional(15.0)));
        self.search_glow.text(ui, under, &r, self.query.is_empty());
        if r.has_focus() {
            ui.painter().rect_stroke(field, 22.0, egui::Stroke::new(1.0, g.weak), egui::StrokeKind::Inside);
        }
        if !empty {
            let x = Rect::from_center_size(pos2(field.right() - 24.0 - mic, field.center().y), vec2(32.0, 32.0));
            if g.icon_button(&mut ui.new_child(UiBuilder::new().max_rect(x)), icon::CLOSE, 32.0, false, "Clear").clicked() {
                self.query.clear();
                self.focus_search();
            }
        }
        #[cfg(windows)]
        self.voice_search(ui, field, r.gained_focus() || r.clicked() || r.changed());
        if r.gained_focus() || r.clicked() || r.changed() {
            self.suggest.open = true;
        }
        if r.changed() {
            self.suggest.at = None;
            let (yt, of, tune) = (self.yt.clone(), self.query.clone(), self.tune.on);
            if !of.trim().is_empty() {
                self.spawn(async move { Msg::Suggest(of.clone(), if tune { yt.music_suggest(&of).await } else { yt.suggest(&of).await }.unwrap_or_default()) });
            }
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            let q = self.suggest.at.and_then(|a| shown.get(a)).unwrap_or(&self.query).clone();
            self.search_for(&q);
            return;
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Tab)) {
            self.suggest.open = false;
        }
        if !list || !self.suggest.open {
            return;
        }
        let rows = Rect::from_min_size(field.left_bottom() + vec2(0.0, 6.0), vec2(field.width(), shown.len() as f32 * 40.0 + 12.0));
        let (mut picked, mut forget) = (None, None);
        egui::Area::new(Id::unique("suggestions")).order(egui::Order::Foreground).fixed_pos(rows.min).show(ui.ctx(), |ui| {
            ui.allocate_rect(rows, Sense::click());
            ui.painter().add(ui.visuals().popup_shadow.as_shape(rows, 14));
            ui.painter().rect_filled(rows, 14.0, g.solid);
            for (i, s) in shown.iter().enumerate() {
                let row = Rect::from_min_size(rows.min + vec2(6.0, 6.0 + i as f32 * 40.0), vec2(rows.width() - 12.0, 40.0));
                let resp = named(ui.interact(row, ui.scope_id().with(i), Sense::click()), s);
                if self.suggest.at == Some(i) || resp.contains_pointer() {
                    ui.painter().rect_filled(row, 9.0, g.surf);
                }
                paint_icon(ui, if empty { icon::HISTORY } else { icon::SEARCH }, pos2(row.left() + 18.0, row.center().y), 16.0, g.weak);
                // What was typed is quiet, what the suggestion adds is not.
                let mut job = LayoutJob::default();
                let known = s.strip_prefix(self.query.as_str()).map_or(0, |_| self.query.len());
                job.append(&s[..known], 0.0, egui::TextFormat::simple(FontId::proportional(14.5), g.weak));
                job.append(&s[known..], 0.0, egui::TextFormat::simple(glass::semibold(14.5), g.text));
                job.wrap = egui::text::TextWrapping::truncate_at_width(row.width() - 80.0);
                let galley = ui.painter().layout_job(job);
                ui.painter().galley(pos2(row.left() + 38.0, row.center().y - galley.size().y / 2.0), galley, g.text);
                if empty {
                    let x = Rect::from_center_size(pos2(row.right() - 20.0, row.center().y), vec2(28.0, 28.0));
                    if g.icon_button(&mut ui.new_child(UiBuilder::new().id_salt(i).max_rect(x)), icon::CLOSE, 28.0, false, "Forget this search").clicked() {
                        forget = Some(i);
                    }
                }
                if resp.clicked() {
                    picked = Some(s.clone());
                }
            }
        });
        if let Some(i) = forget {
            self.recent.remove(i);
            self.suggest.at = None;
        } else if let Some(s) = picked {
            self.search_for(&s);
        } else if ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rows.contains(p) && !field.contains(p))) {
            self.suggest.open = false;
        }
    }

    // ------------------------------------------------------------------ pages

    pub(super) fn home(&mut self, ui: &mut Ui) {
        self.list_view(ui, |app, ui, hits| {
            pad(ui, |ui| {
                let g = Glass::of(ui);
                title(ui, &g, "Home");
                let chips: Vec<String> = app.chips().into_iter().map(str::to_owned).collect();
                let names: Vec<&str> = chips.iter().map(String::as_str).collect();
                let picked = chips.iter().position(|c| *c == app.chip).unwrap_or(0);
                // The first one's word lines up with the title, not its pill.
                sideways("chips").show(ui, |ui| {
                    if let Some(i) = g.track(ui, &names, picked) {
                        app.chip = chips[i].clone();
                        app.reload();
                    }
                });
                ui.add_space(20.0);
                if app.chip == FOR_YOU {
                    let ppp = ui.ctx().pixels_per_point();
                    // Without the ones YouTube has no picture of any more: they don't play either.
                    let lately: Vec<_> = app.history.iter().filter(|v| !(app.settings.hide_shorts && v.is_short()) && !covers::missing(&v.thumb_at(row_pic(LATELY_H).x * ppp).0)).take(12).collect();
                    let w = columns(ui.available_width(), glass::tune().card).1;
                    strip(ui, &g, "lately", "Watched lately", false, lately.len().div_ceil(2), w, 136.0, |ui, i| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            for v in lately.iter().skip(2 * i).take(2) {
                                row(ui, &g, v, w, LATELY_H, None, app.saved(), hits);
                            }
                        });
                    });
                    heading(ui, &g, FOR_YOU);
                }
            });
        });
    }

    /// The video of the card at `pic`, played in it once the pointer has rested there.
    pub(super) fn show_preview(&mut self, ui: &mut Ui, id: &str, pic: Rect, clip: Rect) {
        let now = ui.input(|i| i.time);
        if !self.settings.preview {
            return;
        }
        match &mut self.preview {
            Some(p) if p.id == id && now - p.seen < 0.3 => p.seen = now,
            p => *p = Some(Preview { id: id.to_owned(), since: now, seen: now }),
        }
        let since = self.preview.as_ref().map_or(now, |p| p.since);
        if now - since < RESTED {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(RESTED - (now - since)));
            return;
        }
        // A pointer at rest asks for no frames, and `seen` has to stay fresh.
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        let (Some(s), Some(gl)) = (&mut self.spare, &self.gl) else { return };
        // Taken even before it is shown: mpv waits for its first frame to be.
        let Some(tex) = s.player.render(gl, player::pixels(ui, pic)).filter(|_| s.of == id) else { return };
        let t = ui.ctx().animate_bool_with_time(Id::unique(("preview", id, since.to_bits())), s.shows(id), if glass::tune().still { 0.0 } else { 0.25 });
        if t > 0.0 {

            let mut child = ui.new_child(UiBuilder::new().max_rect(pic));
            child.set_clip_rect(clip);
            egui::Image::new((tex, pic.size())).corner_radius(glass::radius() as u8).tint(Color32::WHITE.gamma_multiply(t)).paint_at(&child, pic);
        }
    }

    /// The video to play in its card now.
    pub(super) fn previewed(&self) -> Option<&str> {
        // Time stands still while minimised.
        let (now, shown) = self.ctx.input(|i| (i.time, i.viewport().visible() != Some(false)));
        self.preview.as_ref().filter(|p| shown && now - p.seen < 0.3 && p.seen - p.since >= RESTED).map(|p| p.id.as_str())
    }

    pub(super) fn search_page(&mut self, ui: &mut Ui, q: &str) {
        self.list_view(ui, |app, ui, _| {
            pad(ui, |ui| {
                let g = Glass::of(ui);
                let on = app.list.filters.0.iter().filter(|f| **f > 0).count();
                let label = if on > 0 { trf!("Filters · {}", on) } else { tr("Filters").to_owned() };
                ui.add_space(TOP);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 44.0), Layout::right_to_left(Align::Center), |ui| {
                    if g.tonal(ui, Some(icon::FILTER), &label).clicked() {
                        app.filters_open = !app.filters_open;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(q).font(glass::bold(30.0)).color(g.text)).truncate());
                    });
                });
                ui.add_space(16.0);
                if !app.filters_open {
                    return;
                }
                let mut f = app.list.filters;
                for (i, (name, options)) in [("Type", &KINDS[..]), ("Uploaded", &DATES), ("Length", &LENGTHS), ("Sort by", &ORDERS)].into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(84.0, 30.0), Sense::hover());
                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(14.0), g.weak);
                        let mut on: Vec<usize> = (0..options.len()).collect();
                        on.retain(|o| options[*o].0 != "Shorts" || !app.settings.hide_shorts);
                        sideways(name).show(ui, |ui| {
                            if let Some(p) = words(ui, &g, &on.iter().map(|o| options[*o].0).collect::<Vec<_>>(), on.iter().position(|o| *o == f.0[i]).unwrap_or(0)) {
                                f.0[i] = on[p];
                            }
                        });
                    });
                }
                ui.add_space(20.0);
                if f != app.list.filters {
                    app.list.filters = f;
                    app.reload();
                }
            });
        });
    }

    /// The list that loads as it is scrolled, under what `header` draws the full width of the panel.
    pub(super) fn list_view(&mut self, ui: &mut Ui, header: impl FnOnce(&mut Self, &mut Ui, &mut Hits)) {
        let mut hits = Hits::default();
        // Home is where it was left, and so are the lists Back leads to; a new one starts from its top.
        let page = self.page();
        let key = if page == Page::Home { 0 } else { self.list.top };
        ScrollArea::vertical().id_salt(("list", key)).auto_shrink(false).show(ui, |ui| {
            header(self, ui, &mut hits);
            pad(ui, |ui| {
                let g = Glass::of(ui);
                let l = &self.list;
                let rows = matches!(page, Page::Playlist { .. });
                let pick = (l.found || matches!(page, Page::Feed("History", _))).then_some(self.only);
                let find = Some(l.find.trim().to_lowercase()).filter(|f| !f.is_empty() && matches!(page, Page::Feed(..)));
                let items = match &find {
                    Some(f) => l.items.iter().filter(|v| v.title.to_lowercase().contains(f)).cloned().collect(),
                    None => pick.map_or(l.items.as_slice().into(), |p| only(&l.items, p)),
                };
                let tall = l.filters.shorts() || l.channel.as_ref().is_some_and(|c| c.tabs.get(c.tab).is_some_and(|t| t.0 == "Shorts"));
                if let Some(a) = l.about.as_ref().filter(|_| l.channel.as_ref().is_some_and(|c| c.tab == ABOUT)) {
                    about(ui, &g, a);
                    return;
                }
                for (i, s) in l.channel.iter().flat_map(|c| &c.shelves).enumerate() {
                    shelf(ui, &g, i, s, self.saved(), &mut hits);
                }
                if rows {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (i, v) in l.items.iter().enumerate() {
                        row(ui, &g, v, ui.available_width(), 80.0, Some(i + 1), self.saved(), &mut hits);
                    }
                } else {
                    // Shorts come in one row: under Home's first videos, and after Search's best matches.
                    let home = page == Page::Home && !l.items.is_empty();
                    let feed = if home { self.feed.shelf() } else { Default::default() };
                    let shorts = if home { &feed } else { &l.shorts };
                    let coming = home && shorts.items.is_empty() && self.feed.loading;
                    let first = if shorts.items.is_empty() && !coming {
                        0
                    } else {
                        let cols = columns(ui.available_width(), glass::tune().card).0;
                        if home { cols } else { (2 * cols).max(l.shorts_from.next_multiple_of(cols)) }.min(items.len())
                    };
                    grid(ui, &items[..first], self.saved(), &mut hits);
                    if coming {
                        heading(ui, &g, "Shorts");
                        bones(ui, &g, false, true, 1);
                    } else if !shorts.items.is_empty() {
                        shelf(ui, &g, usize::MAX, shorts, self.saved(), &mut hits);
                    }
                    grid(ui, &items[first..], self.saved(), &mut hits);
                }
                let nothing = items.is_empty() && l.shorts.items.is_empty() && l.channel.as_ref().is_none_or(|c| c.shelves.is_empty());
                if let Some(e) = &l.error {
                    if notice(ui, &g, "This didn't load", e, Some("Try again")) {
                        // The next page alone, or everything.
                        self.list.error = None;
                        if self.list.cont.is_none() {
                            self.list_page = None;
                        }
                    }
                // A filter that finds little doesn't fetch a whole history looking.
                } else if l.loading || (l.cont.is_some() && (pick.unwrap_or(0) == 0 || l.items.len() < 1000)) {
                    let top = ui.cursor().top();
                    if nothing {
                        bones(ui, &g, rows, tall, 3);
                    } else {
                        ui.add_space(12.0);
                        ui.vertical_centered(|ui| loader::show(ui, 44.0));
                    }
                    // Before the end is in sight.
                    if !self.list.loading && top < ui.clip_rect().bottom() + 700.0 {
                        self.load_more();
                    }
                } else if nothing {
                    match page {
                        _ if find.is_some() => notice(ui, &g, "Nothing found", "Other words may help.", None),
                        Page::Search(_) => notice(ui, &g, "Nothing found", "Other words may help, or fewer filters.", None),
                        _ => notice(ui, &g, "Nothing here", "There is nothing in this list yet.", None),
                    };
                }
                self.end_space(ui);
            });
        });
        self.act(ui, hits);
    }

    /// The top of one of the account's lists.
    pub(super) fn feed_head(&mut self, ui: &mut Ui, name: &str) {
        pad(ui, |ui| {
            let g = Glass::of(ui);
            ui.add_space(20.0);
            ui.heading(tr(name));
            ui.add_space(14.0);
            match name {
                "History" => only_track(ui, &mut self.only),
                "Playlists" => {
                    find_field(ui, &g, 280.0_f32.min(ui.available_width()), &mut self.list.find, "Find a playlist");
                    ui.add_space(20.0);
                }
                "Subscriptions" if !self.list.items.is_empty() => {
                    let row = newest(&self.list.items);
                    let mut opened = None;
                    strip(ui, &g, "channels", "Channels", false, row.len(), 80.0, 96.0, |ui, i| {
                        let v = row[i];
                        let (r, _) = ui.allocate_exact_size(vec2(80.0, 96.0), Sense::hover());
                        let resp = named(ui.interact(r, ui.scope_id().with(("channel", &v.channel_id)), Sense::click()), &v.channel).on_hover_text(&v.channel);
                        g.state(ui.painter(), r, 14.0, g.text, &resp);
                        let c = pos2(r.center().x, r.top() + 36.0);
                        avatar(ui, &v.avatar, &v.channel, c, 56.0);
                        let new = !self.met.contains(&v.id) && !self.history.iter().any(|h| h.id == v.id);
                        if new {
                            let at = c + vec2(20.0, 20.0);
                            ui.painter().circle_filled(at, 8.0, g.solid);
                            ui.painter().circle_filled(at, 5.5, g.accent);
                        }
                        let mut job = LayoutJob::simple_singleline(v.channel.clone(), FontId::proportional(12.5), if new { g.text } else { g.weak });
                        job.wrap = egui::text::TextWrapping::truncate_at_width(74.0);
                        let galley = ui.painter().layout_job(job);
                        ui.painter().galley(pos2(c.x - galley.size().x / 2.0, r.top() + 72.0), galley, g.text);
                        if resp.clicked() {
                            opened = Some((v.id.clone(), Page::Channel { id: v.channel_id.clone(), name: v.channel.clone() }));
                        }
                    });
                    if let Some((video, page)) = opened {
                        // Enough for the newest of every channel followed; the oldest are forgotten.
                        self.met.push(video);
                        let over = self.met.len().saturating_sub(1000);
                        self.met.drain(..over);
                        self.open(page);
                    }
                }
                _ => {}
            }
        });
    }

    pub(super) fn channel_page(&mut self, ui: &mut Ui, name: &str) {
        self.list_view(ui, |app, ui, _| {
            pad(ui, |ui| {
                let g = Glass::of(ui);
                ui.add_space(TOP);
                let w = ui.available_width();
                let Some(c) = &app.list.channel else {
                    if app.list.error.is_none() {
                        head_bones(ui, &g, vec2(88.0, 88.0), 44.0, name);
                    }
                    return;
                };
                if !c.banner.is_empty() {
                    let (rect, _) = ui.allocate_exact_size(vec2(w, w / 6.2), Sense::hover());
                    picture(ui, &c.banner, FULL_UV, rect, glass::radius() as u8);
                    ui.add_space(16.0);
                }
                let me = Video { channel: c.title.clone(), channel_id: c.id.clone(), avatar: c.avatar.clone(), ..Default::default() };
                let mut pin = false;
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(88.0, 88.0), Sense::hover());
                    avatar(ui, &c.avatar, &c.title, dot.center(), 88.0);
                    ui.add_space(10.0);
                    let label = if app.pinned(&c.id) { "Unpin" } else { "Pin to sidebar" };
                    let room = ui.painter().layout_no_wrap(tr(label).to_owned(), glass::semibold(14.0), g.text).size().x + 84.0;
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - room.max(190.0));
                        ui.add_space(14.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.add(egui::Label::new(RichText::new(&c.title).font(glass::bold(30.0)).color(g.text)).truncate());
                        ui.add(egui::Label::new(RichText::new(c.meta.join("  ·  ")).size(14.0).color(g.weak)).truncate());
                    });
                    pin = g.tonal(ui, Some(icon::PIN), label).clicked();
                });
                ui.add_space(16.0);
                let mut names: Vec<&str> = c.tabs.iter().map(|t| if t.0 == "Home" { "All" } else { t.0.as_str() }).collect();
                if c.about.is_some() {
                    names.push("About");
                }
                let picked = if c.tab == ABOUT { c.tabs.len() } else if app.list.found { usize::MAX } else { c.tab };
                let sorts: Vec<&str> = c.sorts.iter().map(|s| s.0.as_str()).collect();
                let sort_by = |ui: &mut Ui| {
                    if c.tabs.get(c.tab).is_some_and(yt_browse::videos_tab) && !sorts.is_empty() {
                        sideways("sorts").show(ui, |ui| g.track(ui, &sorts, app.list.sort)).inner
                    } else {
                        words(ui, &g, &sorts, app.list.sort)
                    }
                };
                let (mut go, mut find, mut sort) = (None, false, None);
                // In a small window the tabs need their whole line; the field goes under them.
                let small = w < 720.0;
                if small {
                    sideways("tabs").show(ui, |ui| go = g.track(ui, &names, picked));
                }
                ui.horizontal(|ui| {
                    let field = 200.0;
                    let rest = w - field - ui.spacing().item_spacing.x;
                    ui.allocate_ui(vec2(rest, 36.0), |ui| {
                        ui.set_width(rest);
                        if small {
                            sort = sort_by(ui);
                        } else {
                            sideways("tabs").show(ui, |ui| go = g.track(ui, &names, picked));
                        }
                    });
                    let edit = find_field(ui, &g, field, &mut app.list.find, "In this channel");
                    find = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !app.list.find.trim().is_empty();
                });
                if !small && !sorts.is_empty() {
                    ui.add_space(8.0);
                    sort = sort_by(ui);
                }
                ui.add_space(20.0);
                if app.list.found && !app.settings.hide_shorts {
                    only_track(ui, &mut app.only);
                }
                if let Some(i) = go {
                    (app.list.found, app.list.find) = (false, String::new());
                    app.channel_tab(if i < names.len() - usize::from(c.about.is_some()) { i } else { ABOUT });
                } else if find {
                    let (id, q) = (c.id.clone(), app.list.find.trim().to_owned());
                    (app.list.found, app.only) = (true, 0);
                    app.clear_under();
                    if let Some(c) = &mut app.list.channel {
                        c.sorts.clear();
                    }
                    app.load_channel(id, String::new(), Some(q));
                } else if let Some(i) = sort {
                    app.channel_sort(i);
                }
                if pin {
                    app.toggle_pin(&me);
                }
            });
        });
    }

    pub(super) fn playlist_page(&mut self, ui: &mut Ui, name: &str) {
        self.list_view(ui, |app, ui, hits| {
            pad(ui, |ui| {
                let g = Glass::of(ui);
                ui.add_space(TOP);
                let pic = vec2(320.0, 180.0) * if ui.available_width() < 800.0 { 0.75 } else { 1.0 };
                let Some(p) = &app.list.playlist else {
                    if app.list.error.is_none() {
                        head_bones(ui, &g, pic, glass::radius(), name);
                    }
                    return;
                };
                let mut play = None;
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(pic, Sense::hover());
                    if let Some(v) = app.list.items.first() {
                        let (url, uv) = v.thumb_at(r.width() * ui.ctx().pixels_per_point());
                        picture(ui, &url, uv, r, glass::radius() as u8);
                    }
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let mut job = LayoutJob::simple(p.title.clone(), glass::bold(30.0), g.text, ui.available_width());
                        job.wrap.max_rows = 2;
                        let lines = ui.painter().layout_job(job);
                        ui.add_space(((pic.y - lines.size().y - 94.0) / 2.0).max(0.0));
                        ui.label(lines);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if !p.channel.is_empty() && link(ui, &g, &p.channel, 14.0, !p.channel_id.is_empty()) {
                                hits.open = Some(Video { kind: Kind::Channel, id: p.channel_id.clone(), title: p.channel.clone(), ..Default::default() });
                            }
                            let sep = if p.channel.is_empty() { "" } else { "  ·  " };
                            ui.add(egui::Label::new(RichText::new(format!("{sep}{}", p.meta.join("  ·  "))).color(g.weak)).truncate());
                        });
                        ui.add_space(8.0);
                        if !app.list.items.is_empty() {
                            ui.horizontal(|ui| {
                                if g.filled(ui, icon::PLAY, "Play all").clicked() {
                                    play = Some(app.list.items.clone());
                                }
                                if g.tonal(ui, Some(icon::SHUFFLE), "Shuffle").clicked() {
                                    // ponytail: shuffles what has loaded (100 a page); load the rest first if long lists matter.
                                    let (by, mut all) = (RandomState::new(), app.list.items.clone());
                                    all.sort_by_cached_key(|v| by.hash_one(&v.id));
                                    play = Some(all);
                                }
                            });
                        }
                    });
                });
                ui.add_space(24.0);
                if let Some(all) = play {
                    app.play_all(all);
                }
            });
        });
    }

    pub(super) fn language_picker(&mut self, ui: &mut Ui) {
        let picked = &mut self.settings.language;
        let was = picked.clone();
        let name = crate::lang::all().find(|l| l.0 == was).map_or(tr("System"), |l| l.1);
        let r = egui::ComboBox::from_id_salt("language").selected_text(name).width(196.0).height(420.0).show_ui(ui, |ui| {
            ui.selectable_value(picked, String::new(), tr("System"));
            for (code, name) in crate::lang::all() {
                ui.selectable_value(picked, code.to_owned(), name);
            }
        });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{}: {name}", tr("Language"))));
        if *picked != was {
            crate::lang::speak(picked);
            // What YouTube sent is in the language before.
            self.topics.clear();
            self.chip = if self.signed_in() || !self.history.is_empty() { FOR_YOU } else { TOPICS[0] }.to_owned();
            self.list_page = None;
            (self.list, self.kept) = Default::default();
            self.tune.views.iter_mut().for_each(|v| (v.page, v.error) = (None, None));
        }
    }

    /// The list of Settings' pages, or the one of them called `part`.
    pub(super) fn settings_page(&mut self, ui: &mut Ui, part: &'static str) {
        let g = Glass::of(ui);
        let was = self.settings.look.clone();
        egui::ScrollArea::vertical().id_salt(("settings", part)).auto_shrink(false).show(ui, |ui| {
            pad(ui, |ui| {
                ui.set_max_width(ui.available_width().min(720.0));
                title(ui, &g, if part.is_empty() { "Settings" } else { part });
                ui.add_space(6.0);
                match part {
                    "Appearance" => self.appearance_settings(ui, &g),
                    "Glow and motion" => self.glow_settings(ui, &g),
                    "Icon and spinner" => self.icon_settings(ui, &g),
                    "Language and text" => self.text_settings(ui, &g),
                    "Playback" => self.playback_settings(ui, &g),
                    "Player" => self.player_settings(ui, &g),
                    "Sound" => self.sound_settings(ui),
                    "MeeTune" => self.tune_settings(ui, &g),
                    "Phone" => self.phone_settings(ui, &g),
                    "About" => self.about(ui, &g),
                    _ => {
                        for (name, parts) in SETTINGS {
                            section(ui, &g, name, |ui| {
                                for &(icon, part, sub) in *parts {
                                    if settings_row(ui, &g, icon, part, sub, part == "About" && self.update.is_some()) {
                                        self.open(Page::Settings(part));
                                    }
                                }
                            });
                        }
                    }
                }
                self.end_space(ui);
            });
        });
        self.look_changed(ui, &was);
    }

    fn playback_settings(&mut self, ui: &mut Ui, g: &Glass) {
        section(ui, g, "Playback", |ui| {
            setting(ui, g, "Preferred quality", "Every video plays in this, or the nearest below it that the video has", 130.0, |ui| {
                let was = self.settings.max_height;
                egui::ComboBox::from_id_salt("pref-quality").selected_text(format!("{}p", self.settings.max_height)).width(96.0).show_ui(ui, |ui| {
                    for h in [2160, 1440, 1080, 720, 480, 360] {
                        ui.selectable_value(&mut self.settings.max_height, h, format!("{h}p"));
                    }
                });
                if self.settings.max_height != was && let Some(n) = &mut self.now {
                    n.picked = None;
                    self.replay();
                }
            });
            setting(ui, g, "Captions", "On for every video that has them", 48.0, |ui| {
                g.switch(ui, &mut self.settings.captions, "Captions");
            });
            setting(ui, g, "Skip sponsors", "Sponsors, self promotion and subscribe reminders, with SponsorBlock (sponsor.ajay.app)", 48.0, |ui| {
                g.switch(ui, &mut self.settings.sponsorblock, "Skip sponsors");
            });
            setting(ui, g, "Hide Shorts", "Not on Home, in Subscriptions, search, channels or Up next. A link to one opens as a normal video", 48.0, |ui| {
                let was = self.settings.hide_shorts;
                g.switch(ui, &mut self.settings.hide_shorts, "Hide Shorts");
                if self.settings.hide_shorts != was {
                    self.shorts_hidden();
                }
            });
        });
        section(ui, g, "Ask about this video", |ui| {
            setting(ui, g, "Ask button", "A sparkle next to Copy link: Gemini answers questions about the video", 48.0, |ui| {
                g.switch(ui, &mut self.settings.ask, "Ask button");
            });
            setting(ui, g, "Gemini API key", "Google gets it with your questions and the video's title, description and transcript, or its link", 240.0, |ui| {
                let field = TextEdit::singleline(&mut self.gemini).password(true).hint_text(tr("Paste your Gemini API key")).desired_width(220.0);
                if ui.add(field).changed() {
                    crate::session::keep_gemini(&mut self.gemini);
                }
            });
        });
        section(ui, g, "When a video ends", |ui| {
            setting(ui, g, "Autoplay", "The next video plays when one ends", 48.0, |ui| {
                g.switch(ui, &mut self.settings.autoplay, "Autoplay");
            });
            setting(ui, g, "Countdown to the next video", "Time to stay on the one that ended", 320.0, |ui| {
                let delays = player::upnext::DELAYS;
                let at = delays.iter().position(|d| *d == self.settings.next_delay).unwrap_or(delays.len());
                if let Some(i) = g.track(ui, &["Off", "5 s", "10 s", "15 s", "20 s"], at) {
                    self.settings.next_delay = delays[i];
                }
            });
        });
    }

    fn about(&mut self, ui: &mut Ui, g: &Glass) {
        let hw = self.player.as_ref().and_then(|p| p.as_ref().ok()).and_then(|p| p.get_string("hwdec-current")).filter(|s| !s.is_empty() && s != "no");
        ui.label(RichText::new(format!("MeeTube Desktop {}", env!("CARGO_PKG_VERSION"))).font(glass::semibold(15.0)).color(g.text));
        self.update_button(ui, g);
        let player = match (&self.player, hw) {
            (Some(Ok(_)), Some(hw)) => trf!("Player: libmpv, decoding on the GPU ({})", hw),
            (Some(Ok(_)), None) => "Player: libmpv".to_owned(),
            (Some(Err(e)), _) => trf!("Player: {}", e),
            (None, _) => "Player: starts with the first video".to_owned(),
        };
        ui.label(RichText::new(tr(&player)).color(g.weak));
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Created by Yashwanth")).color(g.text));
        ui.hyperlink_to("github.com/yashoncode/meetube-desktop", env!("CARGO_PKG_REPOSITORY"));
        ui.label(RichText::new(tr("Free software under the GNU General Public License, version 3")).color(g.weak));
    }
}

// ---------------------------------------------------------------------- widgets

/// How long the pointer rests on a card before its video plays there, in seconds.
const RESTED: f64 = 0.5;

/// The card under the pointer: its video, since when, and when it was last there.
pub(super) struct Preview {
    id: String,
    since: f64,
    seen: f64,
}

pub(super) const FULL_UV: Rect = Rect { min: egui::Pos2::ZERO, max: pos2(1.0, 1.0) };

/// A Short as the video it is: its tall picture has no place among videos.
pub(super) fn plain(v: &Video) -> Video {
    Video { kind: Kind::Video, pic: String::new(), short: true, ..v.clone() }
}

/// The page's name, large.
pub(super) fn title(ui: &mut Ui, g: &Glass, text: &str) {
    ui.add_space(TOP);
    ui.add(egui::Label::new(RichText::new(tr(text)).font(glass::bold(30.0)).color(g.text)).truncate());
    ui.add_space(14.0);
}

pub(super) fn heading(ui: &mut Ui, g: &Glass, text: &str) {
    ui.label(RichText::new(tr(text)).font(glass::bold(20.0)).color(g.text));
    ui.add_space(8.0);
}

pub(super) fn sideways(id: &str) -> ScrollArea {
    ScrollArea::horizontal().id_salt(id).scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
}

/// How many cards at least `min` wide fit in `w`, and how wide that makes them.
pub(super) fn columns(w: f32, min: f32) -> (usize, f32) {
    let n = ((w + CARD_GAP) / (min + CARD_GAP)).floor().max(1.0);
    (n as usize, (w - CARD_GAP * (n - 1.0)) / n)
}

/// Options in a line of plain words, the picked one bright. The one picked, when it changes.
fn words(ui: &mut Ui, g: &Glass, options: &[&str], picked: usize) -> Option<usize> {
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        for (i, o) in options.iter().enumerate() {
            let on = i == picked;
            let galley = ui.painter().layout_no_wrap(tr(o).to_owned(), glass::semibold(14.0), Color32::PLACEHOLDER);
            let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x, 30.0), Sense::click());
            g.state(ui.painter(), r.expand2(vec2(9.0, 0.0)), 15.0, g.text, &resp);
            ui.painter().galley(pos2(r.left(), r.center().y - galley.size().y / 2.0), galley, if on || resp.hovered() { g.text } else { g.weak });
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, tr(o)));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
                out = Some(i);
            }
        }
    });
    out
}

/// A name that leads somewhere, brighter under the pointer.
pub(super) fn link(ui: &mut Ui, g: &Glass, text: &str, size: f32, on: bool) -> bool {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), Color32::PLACEHOLDER);
    job.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width());
    let galley = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(galley.size(), if on { Sense::click() } else { Sense::hover() });
    ui.painter().galley(r.min, galley, if on && (resp.hovered() || resp.has_focus()) { g.text } else { g.weak });
    on && named(resp, text).clicked()
}

/// `n` things side by side under a title, with arrows that move them on. Whether the title,
/// if it is a link, was clicked.
pub(super) fn strip(ui: &mut Ui, g: &Glass, id: impl std::hash::Hash + std::fmt::Debug, name: &str, linked: bool, n: usize, w: f32, h: f32, mut add: impl FnMut(&mut Ui, usize)) -> bool {
    let id = ui.scope_id().with(id);
    let full = ui.available_width();
    let at: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let end = (n as f32 * (w + CARD_GAP) - CARD_GAP - full).max(0.0);
    let (bar, _) = ui.allocate_exact_size(vec2(full, 32.0), Sense::hover());
    let room = bar.width() - if end > 1.0 { 90.0 } else { 0.0 };
    let mut job = LayoutJob::simple_singleline(tr(name).to_owned(), glass::bold(20.0), g.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room - 24.0);
    let galley = ui.painter().layout_job(job);
    let label = Rect::from_min_size(pos2(bar.left(), bar.center().y - galley.size().y / 2.0), galley.size());
    ui.painter().galley(label.min, galley, g.text);
    let mut clicked = false;
    if linked {
        let r = named(ui.interact(label.with_max_x(label.right() + 22.0), id.with("title"), Sense::click()), name);
        paint_icon(ui, icon::FORWARD, pos2(label.right() + 13.0, label.center().y + 1.0), 16.0, if r.hovered() || r.has_focus() { g.text } else { g.weak });
        clicked = r.clicked();
    }
    let mut step = 0.0;
    if end > 1.0 {
        for (i, (icon, tip, on)) in [(icon::BACK, "Previous", at > 1.0), (icon::FORWARD, "Next", at < end - 1.0)].into_iter().enumerate() {
            let r = Rect::from_center_size(pos2(bar.right() - 50.0 + 36.0 * i as f32, bar.center().y), vec2(32.0, 32.0));
            if !on {
                paint_icon(ui, icon, r.center(), 16.0, g.weak.gamma_multiply(0.35));
            } else if g.icon_button(&mut ui.new_child(UiBuilder::new().id_salt((id, i)).max_rect(r)), icon, 32.0, false, tip).clicked() {
                step = (1.0 - 2.0 * i as f32) * ((full + CARD_GAP) / (w + CARD_GAP)).floor().max(1.0) * (w + CARD_GAP);
            }
        }
    }
    ui.add_space(6.0);
    // Room for the fill under a hovered card at either end.
    let room = egui::Margin::symmetric(12, 0);
    egui::Frame::new().outer_margin(egui::Margin::symmetric(-12, 0)).show(ui, |ui| {
        let out = ScrollArea::horizontal().id_salt(id).content_margin(room).scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            if step != 0.0 {
                ui.scroll_with_delta_animation(vec2(step, 0.0), egui::style::ScrollAnimation::duration(0.3));
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = CARD_GAP;
                for i in 0..n {
                    let r = Rect::from_min_size(ui.cursor().min, vec2(w, h));
                    // What is out of sight only takes its place; the next one's picture is fetched.
                    if ui.is_rect_visible(r.expand(w)) {
                        ui.allocate_ui(vec2(w, h), |ui| add(ui, i));
                    } else {
                        ui.allocate_space(r.size());
                    }
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(id, out.state.clamped_offset().x));
    });
    ui.add_space(24.0);
    clicked
}

/// A row of cards that moves sideways.
fn shelf(ui: &mut Ui, g: &Glass, i: usize, s: &Shelf, saved: &[Video], hits: &mut Hits) {
    let w = card_width(ui.available_width(), &s.items);
    if strip(ui, g, ("shelf", i), &s.title, s.playlist.is_some(), s.items.len(), w, card_height(&s.items, w), |ui, i| card(ui, &s.items[i], w, saved, hits))
        && let Some(id) = &s.playlist
    {
        hits.open = Some(Video { kind: Kind::Playlist, id: id.clone(), title: s.title.clone(), ..Default::default() });
    }
}

const ONLY: [&str; 3] = ["All", "Videos", "Shorts"];

pub(super) fn only_track(ui: &mut Ui, picked: &mut usize) {
    if let Some(i) = Glass::of(ui).track(ui, &ONLY, *picked) {
        *picked = i;
    }
    ui.add_space(20.0);
}

/// The newest video of each channel in a list that begins with the newest.
fn newest(items: &[Video]) -> Vec<&Video> {
    let mut seen = std::collections::HashSet::new();
    items.iter().filter(|v| !v.channel_id.is_empty() && seen.insert(v.channel_id.as_str())).collect()
}

/// A round search field for what is on the page.
fn find_field(ui: &mut Ui, g: &Glass, w: f32, text: &mut String, hint: &str) -> egui::Response {
    let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
    ui.painter().rect_filled(r, 18.0, g.surf);
    paint_icon(ui, icon::SEARCH, pos2(r.left() + 20.0, r.center().y), 16.0, g.weak);
    let edit = ui.put(Rect::from_min_max(r.min + vec2(36.0, 4.0), r.max - vec2(12.0, 4.0)), TextEdit::singleline(text).id(Id::unique("find")).hint_text(tr(hint)).frame(egui::Frame::NONE).align(Align2::LEFT_CENTER));
    if edit.has_focus() {
        ui.painter().rect_stroke(r, 18.0, egui::Stroke::new(1.0, g.weak), egui::StrokeKind::Inside);
    }
    edit
}

/// Those of `items` that `ONLY`'s `pick` is for. Among videos a Short's card lies down too.
pub(super) fn only(items: &[Video], pick: usize) -> std::borrow::Cow<'_, [Video]> {
    let flat = |v: &Video| if v.kind == Kind::Short { plain(v) } else { v.clone() };
    match pick {
        0 if items.iter().all(|v| v.kind != Kind::Short) => items.into(),
        0 => items.iter().map(flat).collect(),
        1 => items.iter().filter(|v| v.kind == Kind::Video && !v.short).cloned().collect(),
        _ => items.iter().filter(|v| v.is_short()).map(flat).collect(),
    }
}

/// Shorts stand, everything else lies.
fn tall(items: &[Video]) -> bool {
    items.first().is_some_and(|v| v.kind == Kind::Short)
}

const SHORT_MIN: f32 = 184.0;

pub(super) fn card_width(w: f32, items: &[Video]) -> f32 {
    columns(w, if tall(items) { SHORT_MIN } else { glass::tune().card }).1
}

pub(super) fn picture_height(short: bool, w: f32) -> f32 {
    if short { w * 16.0 / 9.0 } else { w * 9.0 / 16.0 }
}

fn card_height(items: &[Video], w: f32) -> f32 {
    picture_height(tall(items), w) + CARD_TEXT
}

/// A row's height under Watched lately.
const LATELY_H: f32 = 64.0;

/// The picture's size in a row `h` high.
fn row_pic(h: f32) -> Vec2 {
    vec2((h - 10.0) * 16.0 / 9.0, h - 10.0)
}

/// A video in one line: its number, if it has one, picture, title and channel, and length.
fn row(ui: &mut Ui, g: &Glass, v: &Video, w: f32, h: f32, n: Option<usize>, saved: &[Video], hits: &mut Hits) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let size = row_pic(h);
    let (url, uv) = v.thumb_at(size.x * ui.ctx().pixels_per_point());
    if !ui.is_rect_visible(rect) {
        covers::ahead(ui, &url, rect);
        return;
    }
    let resp = named(resp, &v.title);
    if resp.contains_pointer() {
        hits.hovered = Some(v.id.clone());
    }
    if resp.clicked() {
        hits.open = Some(v.clone());
    }
    // Rows reach a little out of the column, so their pictures stay on its edge.
    let back = if n.is_some() { rect } else { rect.expand2(vec2(6.0, 0.0)) };
    quiet_hover(ui, g, back, 10.0, &resp);
    let mut x = rect.left();
    if let Some(n) = n {
        ui.painter().text(pos2(x + 18.0, rect.center().y), Align2::CENTER_CENTER, n, FontId::proportional(14.0), g.weak);
        x += 44.0;
    }
    let pic = Rect::from_min_size(pos2(x, rect.top() + 5.0), size);
    picture(ui, &url, uv, pic, 7);
    let dots = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(32.0, 32.0));
    let length = ui.painter().layout_no_wrap(super::length_text(v), FontId::proportional(13.0), g.weak);
    let end = dots.left() - if n.is_some() { 72.0 } else { 4.0 };
    if n.is_some() {
        ui.painter().galley(pos2(dots.left() - 12.0 - length.size().x, rect.center().y - length.size().y / 2.0), length, g.weak);
    }
    let mut text = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(pic.right() + 14.0, rect.center().y - 19.0), pos2(end, rect.bottom()))).layout(Layout::top_down(Align::Min)));
    text.style_mut().interaction.selectable_labels = false;
    text.spacing_mut().item_spacing.y = 2.0;
    text.add(egui::Label::new(RichText::new(&v.title).font(glass::semibold(if n.is_some() { 15.0 } else { 14.0 })).color(g.text)).truncate());
    // The small ones are for videos seen before: whose they are is enough.
    byline(&mut text, g, &Video { meta: if n.is_some() { v.meta.clone() } else { String::new() }, ..v.clone() }, hits);
    card_menu(ui, v, saved, hits, &resp, dots);
}

/// The channel, which leads to its page, then views and age, quieter.
pub(super) fn byline(ui: &mut Ui, g: &Glass, v: &Video, hits: &mut Hits) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        // Several people share some videos; no one page is theirs.
        if !v.channel.is_empty() && link(ui, g, &v.channel, 13.0, !v.channel_id.is_empty()) {
            hits.open = Some(Video { kind: Kind::Channel, id: v.channel_id.clone(), title: v.channel.clone(), ..Default::default() });
        }
        if !v.meta.is_empty() {
            let sep = if v.channel.is_empty() { "" } else { "  ·  " };
            ui.add(egui::Label::new(RichText::new(format!("{sep}{}", v.meta)).color(g.weak).size(13.0)).truncate());
        }
    });
}

/// A faint fill that fades in under what the pointer is on, and the keyboard's ring.
pub(super) fn quiet_hover(ui: &Ui, g: &Glass, rect: Rect, radius: f32, resp: &egui::Response) {
    let t = ui.ctx().animate_bool_with_time(resp.id.with("over"), resp.contains_pointer(), 0.15);
    if t > 0.0 {
        ui.painter().rect_filled(rect, radius, g.surf.gamma_multiply(t * 0.8));
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, radius, egui::Stroke::new(2.0, g.text), egui::StrokeKind::Inside);
    }
}

/// A picture that fades in over its placeholder, and how far it has.
pub(super) fn picture(ui: &Ui, url: &str, uv: Rect, rect: Rect, radius: u8) -> f32 {
    fade_in(ui, url, uv, rect, radius, Glass::of(ui).surf)
}

/// A picture that fades in over `under`.
pub(super) fn fade_in(ui: &Ui, url: &str, uv: Rect, rect: Rect, radius: u8, under: Color32) -> f32 {
    let (tex, t) = texture(ui, url, rect);
    if t < 1.0 {
        ui.painter().rect_filled(rect, radius, under);
    }
    if let Some(tex) = tex {
        egui::Image::new((tex, rect.size())).uv(uv).corner_radius(radius).tint(Color32::WHITE.gamma_multiply(t)).paint_at(ui, rect);
    }
    t
}

/// A picture in the size for `rect`, once it is there, and how far it has faded in.
pub(super) fn texture(ui: &Ui, url: &str, rect: Rect) -> (Option<egui::TextureId>, f32) {
    let url = &covers::sized(url, rect.width() * ui.ctx().pixels_per_point());
    covers::seen(ui.ctx(), url);
    // Not by `Image::new`: that takes every WebP for an animation, under another name than `ahead`'s.
    let tex = ui.ctx().try_load_texture(url, Default::default(), Default::default()).ok().and_then(|t| t.texture_id());
    (tex, ui.ctx().animate_bool_with_time(Id::unique(("picture", url)), tex.is_some(), if glass::tune().still { 0.0 } else { 0.2 }))
}

/// A placeholder; a soft light passes over all of them together.
pub(super) fn bone(ui: &Ui, g: &Glass, rect: Rect, radius: f32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let wave = (ui.input(|i| i.time) as f32 * 3.2 - (rect.center().x + rect.center().y * 0.5) / 260.0).sin();
    ui.painter().rect_filled(rect, radius, g.surf.gamma_multiply(0.8 + 0.25 * wave));
    ui.ctx().request_repaint();
}

/// `lines` rows of cards (or of a playlist) to come, in the shape they will have.
fn bones(ui: &mut Ui, g: &Glass, rows: bool, tall: bool, lines: usize) {
    let full = ui.available_width();
    if rows {
        for _ in 0..lines * 3 {
            let (r, _) = ui.allocate_exact_size(vec2(full, 80.0), Sense::hover());
            let pic = Rect::from_min_size(r.min + vec2(44.0, 5.0), vec2(70.0 * 16.0 / 9.0, 70.0));
            bone(ui, g, pic, 7.0);
            text_bones(ui, g, pos2(pic.right() + 14.0, r.center().y - 17.0), 320.0f32.min(full * 0.4));
        }
        return;
    }
    let (cols, w) = columns(full, if tall { SHORT_MIN } else { glass::tune().card });
    let h = picture_height(tall, w);
    for _ in 0..lines {
        let (r, _) = ui.allocate_exact_size(vec2(full, h + CARD_TEXT), Sense::hover());
        for i in 0..cols {
            let at = r.min + vec2(i as f32 * (w + CARD_GAP), 0.0);
            bone(ui, g, Rect::from_min_size(at, vec2(w, h)), glass::radius());
            text_bones(ui, g, at + vec2(0.0, h + 15.0), w * 0.8);
        }
        ui.add_space(CARD_GAP);
    }
}

fn text_bones(ui: &Ui, g: &Glass, at: egui::Pos2, w: f32) {
    bone(ui, g, Rect::from_min_size(at, vec2(w, 14.0)), 5.0);
    bone(ui, g, Rect::from_min_size(at + vec2(0.0, 23.0), vec2(w * 0.6, 11.0)), 5.0);
}

/// The top of a channel or a playlist to come; its name may be known.
fn head_bones(ui: &mut Ui, g: &Glass, pic: Vec2, radius: f32, name: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), pic.y), Sense::hover());
    bone(ui, g, Rect::from_min_size(r.min, pic), radius);
    let at = r.min + vec2(pic.x + 24.0, pic.y / 2.0 - 30.0);
    if name.is_empty() {
        bone(ui, g, Rect::from_min_size(at + vec2(0.0, 4.0), vec2(260.0, 26.0)), 8.0);
    } else {
        ui.painter().with_clip_rect(r).text(at, Align2::LEFT_TOP, name, glass::bold(30.0), g.text);
    }
    bone(ui, g, Rect::from_min_size(at + vec2(0.0, 48.0), vec2(180.0, 12.0)), 5.0);
    ui.add_space(24.0);
}

/// Something to say in place of a list. Whether its button was clicked.
pub(super) fn notice(ui: &mut Ui, g: &Glass, title: &str, text: &str, button: Option<&str>) -> bool {
    ui.vertical_centered(|ui| {
        ui.add_space(72.0);
        ui.label(RichText::new(tr(title)).font(glass::bold(20.0)).color(g.text));
        ui.label(RichText::new(tr(text)).color(g.weak));
        ui.add_space(8.0);
        let clicked = button.is_some_and(|b| g.tonal(ui, None, b).clicked());
        ui.add_space(40.0);
        clicked
    })
    .inner
}

fn about(ui: &mut Ui, g: &Glass, a: &About) {
    ui.set_max_width(ui.available_width().min(760.0));
    if !a.description.is_empty() {
        ui.label(RichText::new(&a.description).size(15.0).line_height(Some(23.0)).color(g.text));
        ui.add_space(20.0);
    }
    for f in &a.facts {
        ui.label(RichText::new(f).color(g.weak));
    }
    if !a.links.is_empty() {
        ui.add_space(20.0);
        heading(ui, g, "Links");
    }
    for (name, url) in &a.links {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(RichText::new(name).color(g.text));
            if link(ui, g, url, 14.0, true) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://{}", url.trim_start_matches("https://"))));
            }
        });
    }
    ui.add_space(24.0);
}

/// A titled group of Settings.
pub(super) fn section(ui: &mut Ui, g: &Glass, title: &str, add: impl FnOnce(&mut Ui)) {
    heading(ui, g, title);
    add(ui);
    ui.add_space(32.0);
}

/// A row that opens a page of Settings, with a `dot` when there is something new. Whether it was clicked.
pub(super) fn settings_row(ui: &mut Ui, g: &Glass, icon: glass::Icon, name: &str, sub: &str, dot: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
    let resp = named(resp, name).on_hover_cursor(CursorIcon::PointingHand);
    let row = r.expand2(vec2(12.0, 0.0));
    quiet_hover(ui, g, row, 16.0, &resp);
    let c = pos2(r.left() + 20.0, r.center().y);
    ui.painter().circle_filled(c, 20.0, g.hov);
    paint_icon(ui, icon, c, 20.0, g.text);
    if dot {
        ui.painter().circle_filled(c + vec2(14.0, -14.0), 4.0, g.accent);
    }
    let mut job = LayoutJob::default();
    job.wrap.max_width = r.width() - 96.0;
    job.append(tr(name), 0.0, egui::TextFormat::simple(glass::semibold(15.0), g.text));
    job.append(&format!("\n{}", tr(sub)), 0.0, egui::TextFormat::simple(FontId::proportional(13.0), g.weak));
    let text = ui.painter().layout_job(job);
    ui.painter().galley(pos2(r.left() + 56.0, r.center().y - text.size().y / 2.0), text, g.text);
    paint_icon(ui, icon::FORWARD, pos2(r.right() - 10.0, r.center().y), 16.0, g.weak);
    resp.clicked()
}

/// A row of Settings: its name, what it does, and `add`'s control (`w` wide) at the right.
pub(super) fn setting(ui: &mut Ui, g: &Glass, title: &str, sub: &str, w: f32, add: impl FnOnce(&mut Ui)) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - w - 16.0).max(80.0);
    job.append(tr(title), 0.0, egui::TextFormat::simple(glass::semibold(15.0), g.text));
    if !sub.is_empty() {
        job.append(&format!("\n{}", tr(sub)), 0.0, egui::TextFormat::simple(FontId::proportional(13.0), g.weak));
    }
    let text = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), text.size().y.max(46.0)), Sense::hover());
    ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(rect.left(), rect.center().y - text.size().y / 2.0), text.size()))).label(text);
    add(&mut ui.new_child(UiBuilder::new().id_salt(title).max_rect(rect).layout(Layout::right_to_left(Align::Center))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_go_by_their_newest_video() {
        let v = |id: &str, channel: &str| Video { id: id.into(), channel_id: channel.into(), ..Default::default() };
        let all = [v("1", "a"), v("2", "b"), v("3", "a"), v("4", ""), v("5", "c")];
        assert_eq!(newest(&all).iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["1", "2", "5"]);
    }

    #[test]
    fn changing_video_order_starts_a_new_list() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let page = |id: &str| yt::Page { items: vec![Video { id: id.into(), ..Default::default() }], cont: Some(format!("more-{id}")) };
        app.list.browse = true;
        app.got(Ok(Got::Channel(Channel {
            tabs: vec![("Videos".into(), "videos".into())],
            sorts: vec![("Latest".into(), None), ("Popular".into(), Some("popular".into())), ("Oldest".into(), Some("oldest".into()))],
            page: page("latest"),
            ..Default::default()
        })));
        for (i, id) in [(1, "popular"), (2, "oldest"), (0, "latest")] {
            let key = app.list.key;
            app.channel_sort(i);
            assert!(app.list.key > key && app.list.loading && app.list.items.is_empty() && app.list.cont.is_none());
            assert_eq!(app.list.sort, i);
            if i != 0 {
                app.got(Ok(Got::Sorted(page(id))));
                assert_eq!(app.list.items[0].id, id);
                assert_eq!(app.list.cont, Some(format!("more-{id}")));
            }
        }
    }

    #[test]
    fn what_is_typed_or_pasted_leads_somewhere() {
        let v = |id: &str| Page::Watch(Video { id: id.into(), ..Default::default() });
        let list = |id: &str| Page::Playlist { id: id.into(), title: String::new() };
        let chan = |id: &str| Page::Channel { id: id.into(), name: String::new() };
        for (q, page) in [
            (" lofi beats ", Page::Search("lofi beats".into())),
            ("aqz-KE-bpKQ", Page::Search("aqz-KE-bpKQ".into())),
            ("AC/DC", Page::Search("AC/DC".into())),
            ("https://www.youtube.com/watch?v=aqz-KE-bpKQ&list=PL1", v("aqz-KE-bpKQ")),
            ("https://youtu.be/aqz-KE-bpKQ", v("aqz-KE-bpKQ")),
            ("https://www.youtube.com/playlist?list=PLBCF2DAC6FFB574DE&si=x", list("PLBCF2DAC6FFB574DE")),
            ("youtube.com/@BlenderOfficial/videos", chan("@BlenderOfficial")),
            ("https://www.youtube.com/channel/UC123?x", chan("UC123")),
        ] {
            assert!(target(q) == page, "{q}");
        }
    }

    #[test]
    fn play_all_goes_down_the_list_until_something_else_is_opened() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        app.pages.truncate(1);
        let v = |id: &str| Video { id: id.into(), ..Default::default() };
        app.play_all(["a", "b", "c"].map(v).into());
        assert!(app.page() == Page::Watch(v("a")));
        app.now = Some(Now::new(v("a")));
        app.next_video();
        assert!(app.page() == Page::Watch(v("b")) && app.queue.len() == 1);
    }

    #[test]
    fn cards_fill_the_width() {
        for (w, n) in [(250.0, 1), (623.0, 1), (624.0, 2), (1340.0, 4)] {
            let (cols, card) = columns(w, glass::tune().card);
            assert_eq!(cols, n);
            assert!((cols as f32 * (card + CARD_GAP) - CARD_GAP - w).abs() < 0.01);
        }
    }

    /// Results go on below: what is in sight stays, also when the next ones bring Shorts.
    #[test]
    fn more_results_move_nothing() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let v = |i: usize, kind| Video { kind, id: format!("v{i}"), title: format!("T{i}"), ..Default::default() };
        app.pages.push(Page::Search("q".into()));
        app.list_page = Some(Page::Search("q".into()));
        app.append(yt::Page { items: (0..20).map(|i| v(i, Kind::Video)).collect(), cont: None }, false);
        let ctx = app.ctx.clone();
        let mut before: HashMap<String, f32> = HashMap::new();
        let mut followed = 0;
        for frame in 0..200 {
            if frame == 60 {
                app.append(yt::Page { items: (20..60).map(|i| v(i, if i % 4 == 0 { Kind::Short } else { Kind::Video })).collect(), cont: None }, true);
            }
            let mut input = egui::RawInput { time: Some(frame as f64 / 60.0), screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1300.0, 800.0))), events: vec![egui::Event::PointerMoved(pos2(300.0, 350.0))], ..Default::default() };
            if frame % 8 == 0 && !(50..75).contains(&frame) {
                input.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -1.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Default::default() });
            }
            app.glide.step(&mut input);
            let mut out = ctx.run_ui(input, |ui| app.search_page(ui, "q"));
            out.textures_delta.clear();
            let titles = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t.galley.text().to_owned(), t.pos.y)) } else { None });
            let at: HashMap<String, f32> = titles.filter(|(t, _)| t.starts_with('T') && t[1..].parse::<usize>().is_ok()).collect();
            let by: Vec<f32> = at.iter().filter_map(|(k, y)| before.get(k).map(|b| y - b)).collect();
            followed += by.len();
            if frame > 5 {
                assert!(by.iter().all(|d| (d - by[0]).abs() < 1.1 && (-60.0..=0.5).contains(d)), "frame {frame}: {by:?}");
            }
            before = at;
        }
        assert!(followed > 500 && app.list.shorts.items.len() == 10, "{followed}");
    }

    #[test]
    fn a_click_on_home_loads_it_again() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        app.pages.truncate(1);
        app.pump();
        // From Home itself, from a page that has no list, and from another list.
        for from in [Page::Home, Page::Downloads, Page::Search("q".into())] {
            app.list.items = vec![Video::default()];
            app.list.loading = false;
            let was = app.list.key;
            if from != Page::Home {
                app.open(from);
                app.pump();
                // Back shows what was there.
                app.back();
                app.pump();
                assert!(app.list.key == was && app.list.items.len() == 1);
                app.pages.push(Page::Search("q".into()));
                app.pump();
            }
            app.go(Page::Home);
            app.pump();
            assert!(app.list.key > was && app.list.loading && app.list.items.is_empty());
        }
    }

    #[test]
    fn homes_shorts_are_in_their_row() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let page = |ids: std::ops::Range<usize>| yt::Page { items: ids.map(|i| Video { kind: if i % 3 == 0 { Kind::Short } else { Kind::Video }, id: format!("v{i}"), ..Default::default() }).collect(), cont: None };
        app.list_page = Some(Page::Home);
        app.list.browse = true;
        app.feed.items = vec![Video { kind: Kind::Short, id: "fed".into(), ..Default::default() }];
        app.append(page(0..6), false);
        app.append(page(6..9), true);
        let ids = |l: &[Video]| l.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        assert_eq!((ids(&app.feed.items), ids(&app.list.items)), (["v0", "v3", "fed", "v6"].map(String::from).to_vec(), ["v1", "v2", "v4", "v5", "v7", "v8"].map(String::from).to_vec()));
    }
}
