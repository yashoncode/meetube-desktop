//! What MeeTune looks like: its rail, its pages, the bar and the large player, and in MeeTube the pill.

use super::meetune::{Act, LIBRARY, Repeat, Shown, View};
use super::*;
use crate::yt_music::{Card, FILTERS, Head, Item, Shape, Shelf, Song};
use browse::{bone, picture, quiet_hover, strip};

/// The bar with the song, and the room a page leaves for it.
const BAR: f32 = 80.0;
/// A song in a list, and how many are under each other in one that goes sideways.
const ROW: f32 = 60.0;
const DEEP: usize = 4;
/// The text under a card's picture.
const TEXT: f32 = 56.0;

/// The song that has the player, and whether it is heard.
struct Look {
    id: String,
    on: bool,
}

/// One line of text from `at`, cut to `w`. Where it is.
fn line(ui: &Ui, at: egui::Pos2, w: f32, text: &str, font: FontId, ink: Color32) -> Rect {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w);
    let galley = ui.painter().layout_job(job);
    let rect = Rect::from_min_size(at, galley.size());
    ui.painter().galley(at, galley, ink);
    rect
}

/// One that leads somewhere, brighter under the pointer, if `on`.
fn link(ui: &Ui, g: &Glass, id: egui::Id, at: egui::Pos2, w: f32, text: &str, size: f32, on: bool) -> bool {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(size), g.weak);
    let rect = Rect::from_min_size(at, vec2(galley.size().x.min(w), galley.size().y));
    let resp = on.then(|| named(ui.interact(rect, id, Sense::click()), text));
    let lit = resp.as_ref().is_some_and(|r| r.hovered() || r.has_focus());
    line(ui, at, w, text, FontId::proportional(size), if lit { g.text } else { g.weak });
    resp.is_some_and(|r| r.clicked())
}

fn page(id: &str, params: &str, title: &str) -> Act {
    Act::Open(View::Page { id: id.to_owned(), params: params.to_owned(), title: title.to_owned() })
}

fn cover(ui: &Ui, url: &str, rect: Rect, radius: u8) {
    let uv = if url.is_empty() { browse::FULL_UV } else { shorts::cover(ui, url, rect) };
    if url.is_empty() {
        let g = Glass::of(ui);
        ui.painter().rect_filled(rect, radius, g.surf);
        paint_icon(ui, icon::MEETUNE, rect.center(), rect.width() * 0.4, g.weak);
    } else {
        picture(ui, url, uv, rect, radius);
    }
}

/// The dots at `dots` while `resp` is under the pointer, and a song's menu. `at`: its place in the queue;
/// `here`: it is the one playing.
fn song_menu(ui: &mut Ui, g: &Glass, s: &Song, resp: &egui::Response, dots: Rect, at: Option<usize>, here: bool, acts: &mut Vec<Act>) {
    let more = named(ui.interact(dots, resp.id.with("more"), Sense::click()), "More options");
    g.state(ui.painter(), dots, dots.height() / 2.0, g.text, &more);
    if resp.contains_pointer() || more.has_focus() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&more)) {
        paint_icon(ui, icon::MORE, dots.center(), 20.0, g.weak);
    }
    egui::Popup::menu(&more).show(|ui| {
        if at.is_none() {
            if ui.button(tr("Play next")).clicked() {
                acts.push(Act::Queue(s.clone(), true));
            }
            if ui.button(tr("Add to queue")).clicked() {
                acts.push(Act::Queue(s.clone(), false));
            }
        }
        if ui.button(tr("Start radio")).clicked() {
            acts.push(Act::Song(s.clone()));
        }
        if !s.artist_id.is_empty() && ui.button(tr("Go to artist")).clicked() {
            acts.push(page(&s.artist_id, "", &s.artist));
        }
        if !s.album_id.is_empty() && ui.button(tr("Go to album")).clicked() {
            acts.push(page(&s.album_id, "", ""));
        }
        if ui.button(tr("Watch the video")).clicked() {
            acts.push(Act::Watch(s.clone()));
        }
        if ui.button(tr("Copy link")).clicked() {
            ui.ctx().copy_text(format!("https://music.youtube.com/watch?v={}", s.id));
        }
        if let Some(i) = at.filter(|_| !here)
            && ui.button(tr("Remove from the list")).clicked()
        {
            acts.push(Act::Remove(i));
        }
    });
}

/// A song as a row `w` wide. Whether it was clicked.
fn row(ui: &mut Ui, g: &Glass, s: &Song, w: f32, at: Option<usize>, look: &Look, acts: &mut Vec<Act>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW), Sense::click());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let resp = named(resp, &s.title);
    let here = look.id == s.id;
    let back = rect.shrink2(vec2(0.0, 1.0));
    if here {
        ui.painter().rect_filled(back, 10.0, g.surf);
    }
    quiet_hover(ui, g, back, 10.0, &resp);
    // Not in the queue, which is over the player's own colours.
    if at.is_none() && resp.contains_pointer() {
        acts.push(Act::Glow(s.pic.clone()));
    }
    let pic = Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(48.0, 48.0));
    cover(ui, &s.pic, pic, 6);
    if here || resp.contains_pointer() {
        // White on the picture, whatever the theme.
        ui.painter().rect_filled(pic, 6.0, Color32::from_black_alpha(130));
        paint_icon(ui, if here && look.on { icon::PAUSE } else { icon::PLAY }, pic.center(), 22.0, Color32::WHITE);
    }
    let left = pic.right() + 12.0;
    let mut right = rect.right() - 44.0;
    if !s.length.is_empty() && w > 300.0 {
        let time = ui.painter().layout_no_wrap(s.length.clone(), FontId::proportional(13.0), g.weak);
        right -= time.size().x + 8.0;
        ui.painter().galley(pos2(right + 4.0, rect.center().y - time.size().y / 2.0), time, g.weak);
    }
    line(ui, pos2(left, rect.top() + 11.0), right - left - 8.0, &s.title, glass::semibold(14.5), g.text);
    if link(ui, g, resp.id.with("artist"), pos2(left, rect.top() + 32.0), right - left - 8.0, &s.artist, 13.0, !s.artist_id.is_empty()) {
        acts.push(page(&s.artist_id, "", &s.artist));
    }
    let dots = Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(36.0, 36.0));
    song_menu(ui, g, s, &resp, dots, at, here, acts);
    // The second click of two would pause what the first one started.
    let clicked = resp.clicked() && !resp.double_clicked();
    if clicked && here {
        acts.push(Act::Toggle);
        return false;
    }
    clicked
}

/// A mood or a genre: its name, and its colour along the edge.
fn mood(ui: &mut Ui, g: &Glass, c: &Card, colour: u32, w: f32, acts: &mut Vec<Act>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let resp = named(resp, &c.title);
    let tile = rect.shrink2(vec2(0.0, 4.0));
    ui.painter().rect_filled(tile, 10.0, g.surf);
    let mut left = tile.left() + 16.0;
    if colour > 0 {
        let [_, r, green, b] = colour.to_be_bytes();
        ui.painter().with_clip_rect(tile.with_max_x(tile.left() + 5.0).intersect(ui.clip_rect())).rect_filled(tile, 10.0, Color32::from_rgb(r, green, b));
        left += 4.0;
    }
    g.state(ui.painter(), tile, 10.0, g.text, &resp);
    line(ui, pos2(left, tile.center().y - 9.0), tile.right() - left - 8.0, tr(&c.title), glass::semibold(14.5), g.text);
    if resp.clicked() {
        acts.push(page(&c.id, &c.params, &c.title));
    }
}

/// How high a card's picture is: a video's is wide, everything else has a square cover.
fn pic_height(items: &[Item], w: f32) -> f32 {
    let wide = items.iter().filter(|i| matches!(i, Item::Song(s) if s.pic.contains("ytimg."))).count();
    if wide * 2 > items.len() { w * 9.0 / 16.0 } else { w }
}

/// An album, a playlist, an artist or a video as a card.
fn card(ui: &mut Ui, g: &Glass, item: &Item, w: f32, pic_h: f32, look: &Look, acts: &mut Vec<Act>) {
    let (title, sub, url) = match item {
        Item::Song(s) => (&s.title, &s.artist, &s.pic),
        Item::Card(c) => (&c.title, &c.sub, &c.pic),
        Item::Mood(c, colour) => return mood(ui, g, c, *colour, w, acts),
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, pic_h + TEXT), Sense::click());
    let pic = Rect::from_min_size(rect.min, vec2(w, pic_h));
    if !ui.is_rect_visible(rect) {
        if !url.is_empty() {
            covers::ahead(ui, url, pic);
        }
        return;
    }
    let resp = named(resp, title);
    quiet_hover(ui, g, rect.expand(8.0), glass::radius() + 4.0, &resp);
    if resp.contains_pointer() {
        acts.push(Act::Glow(url.clone()));
    }
    let round = matches!(item, Item::Card(c) if c.id.starts_with("UC"));
    cover(ui, url, pic, if round { (w / 2.0) as u8 } else { glass::radius() as u8 });
    let top = pic.bottom() + 10.0;
    let room = if let Item::Song(_) = item { w - 34.0 } else { w };
    line(ui, pos2(rect.left(), top), room, title, glass::semibold(14.5), g.text);
    line(ui, pos2(rect.left(), top + 21.0), room, sub, FontId::proportional(13.0), g.weak);
    match item {
        Item::Song(s) => {
            if look.id == s.id {
                paint_play(ui, pic, look.on);
            }
            song_menu(ui, g, s, &resp, Rect::from_min_size(pos2(rect.right() - 30.0, top - 4.0), vec2(32.0, 32.0)), None, false, acts);
            if resp.clicked() && !resp.double_clicked() {
                acts.push(if look.id == s.id { Act::Toggle } else { Act::Song(s.clone()) });
            }
        }
        Item::Card(c) => {
            if !c.play.is_empty() {
                let r = play_spot(pic);
                let b = named(ui.interact(r, resp.id.with("play"), Sense::click()), "Play all");
                if resp.contains_pointer() || b.has_focus() {
                    paint_play(ui, pic, false);
                    g.state(ui.painter(), r, 20.0, INK, &b);
                }
                if b.clicked() {
                    acts.push(Act::List(c.play.clone(), false));
                }
            }
            if resp.clicked() {
                acts.push(page(&c.id, &c.params, &c.title));
            }
        }
        Item::Mood(..) => {}
    }
}

fn play_spot(pic: Rect) -> Rect {
    Rect::from_center_size(pic.max - vec2(30.0, 30.0), vec2(40.0, 40.0))
}

/// The round button in a picture's corner, on the accent.
fn paint_play(ui: &Ui, pic: Rect, on: bool) {
    let c = play_spot(pic).center();
    ui.painter().circle_filled(c, 20.0, glass::accent());
    paint_icon(ui, if on { icon::PAUSE } else { icon::PLAY }, c, 22.0, INK);
}

/// `whole`: a song plays the list it is in, not its own radio.
fn shelf(ui: &mut Ui, g: &Glass, i: usize, s: &Shelf, whole: bool, look: &Look, acts: &mut Vec<Act>) {
    let full = ui.available_width();
    let open = |acts: &mut Vec<Act>| acts.extend(s.more.as_ref().map(|(id, params)| page(id, params, &s.title)));
    let moods = matches!(s.items.first(), Some(Item::Mood(..)));
    let songs = || s.items.iter().filter_map(|i| if let Item::Song(s) = i { Some(s.clone()) } else { None }).collect::<Vec<_>>();
    match s.shape {
        Shape::Columns | Shape::Strip if moods || s.shape == Shape::Columns => {
            let w = if moods { 220.0 } else { 360.0f32.min(full) };
            let h = ROW * s.items.len().min(DEEP) as f32;
            if strip(ui, g, ("tune", i), &s.title, s.more.is_some(), s.items.len().div_ceil(DEEP), w, h, |ui, c| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for item in s.items.iter().skip(c * DEEP).take(DEEP) {
                        one(ui, g, item, w, None, &songs, look, acts);
                    }
                });
            }) {
                open(acts);
            }
        }
        Shape::Columns | Shape::Strip => {
            let wide = pic_height(&s.items, 100.0) < 100.0;
            let w = browse::columns(full, if wide { 250.0 } else { 170.0 }).1;
            let h = pic_height(&s.items, w);
            if strip(ui, g, ("tune", i), &s.title, s.more.is_some(), s.items.len(), w, h + TEXT, |ui, n| card(ui, g, &s.items[n], w, h, look, acts)) {
                open(acts);
            }
        }
        Shape::Grid => {
            if !s.title.is_empty() {
                browse::heading(ui, g, &s.title);
            }
            let (n, w) = browse::columns(full, if moods { 200.0 } else { 170.0 });
            let h = pic_height(&s.items, w);
            for items in s.items.chunks(n) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = CARD_GAP;
                    for item in items {
                        card(ui, g, item, w, h, look, acts);
                    }
                });
                ui.add_space(if moods { 0.0 } else { 16.0 });
            }
            ui.add_space(24.0);
        }
        Shape::List => {
            if !s.title.is_empty() {
                browse::heading(ui, g, &s.title);
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut n = 0;
            for item in &s.items {
                one(ui, g, item, full, whole.then_some(n), &songs, look, acts);
                n += matches!(item, Item::Song(_)) as usize;
            }
            if s.more.is_some() {
                ui.add_space(8.0);
                if g.tonal(ui, None, "Show more").clicked() {
                    open(acts);
                }
            }
            ui.add_space(28.0);
        }
    }
}

/// One thing of a list, as a row. `at`: its place among `songs`, if it plays them all.
fn one(ui: &mut Ui, g: &Glass, item: &Item, w: f32, at: Option<usize>, songs: &impl Fn() -> Vec<Song>, look: &Look, acts: &mut Vec<Act>) {
    match item {
        Item::Song(s) => {
            if row(ui, g, s, w, None, look, acts) {
                acts.push(at.map_or_else(|| Act::Song(s.clone()), |at| Act::Play(songs(), at)));
            }
        }
        Item::Mood(c, colour) => mood(ui, g, c, *colour, w, acts),
        Item::Card(c) => {
            let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW), Sense::click());
            if !ui.is_rect_visible(rect) {
                return;
            }
            let resp = named(resp, &c.title);
            quiet_hover(ui, g, rect.shrink2(vec2(0.0, 1.0)), 10.0, &resp);
            if resp.contains_pointer() {
                acts.push(Act::Glow(c.pic.clone()));
            }
            let pic = Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(48.0, 48.0));
            cover(ui, &c.pic, pic, if c.id.starts_with("UC") { 24 } else { 6 });
            let left = pic.right() + 12.0;
            line(ui, pos2(left, rect.top() + 11.0), rect.right() - left - 8.0, &c.title, glass::semibold(14.5), g.text);
            line(ui, pos2(left, rect.top() + 32.0), rect.right() - left - 8.0, &c.sub, FontId::proportional(13.0), g.weak);
            if resp.clicked() {
                acts.push(page(&c.id, &c.params, &c.title));
            }
        }
    }
}

/// The top of an album, a playlist or an artist. `all`: nothing comes after its `songs`.
fn head(ui: &mut Ui, g: &Glass, h: &Head, any: bool, songs: &impl Fn() -> Vec<Song>, all: bool, acts: &mut Vec<Act>) {
    let size = if ui.available_width() < 760.0 { 160.0 } else { 208.0 };
    ui.add_space(20.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
    let pic = Rect::from_min_size(rect.min, vec2(size, size));
    cover(ui, &h.pic, pic, if h.channel.is_empty() { glass::radius() as u8 } else { (size / 2.0) as u8 });
    let (left, room) = (pic.right() + 28.0, rect.width() - size - 28.0);
    let mut y = rect.center().y - if h.by.0.is_empty() { 62.0 } else { 74.0 };
    y = line(ui, pos2(left, y), room, &h.title, glass::bold(30.0), g.text).bottom() + 4.0;
    if !h.by.0.is_empty() {
        if link(ui, g, ui.scope_id().with("by"), pos2(left, y), room, &h.by.0, 14.5, !h.by.1.is_empty()) {
            acts.push(page(&h.by.1, "", &h.by.0));
        }
        y += 24.0;
    }
    y = line(ui, pos2(left, y), room, &h.sub, FontId::proportional(13.0), g.weak).bottom() + 16.0;
    let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(left, y), vec2(room, 44.0))).layout(Layout::left_to_right(Align::Center)));
    child.spacing_mut().item_spacing.x = 8.0;
    // A list that is all here plays as it is; of a longer one, YouTube has the rest.
    let whole = all || h.play.is_empty();
    if any || !h.play.is_empty() {
        let play = g.filled(&mut child, icon::PLAY, "Play all");
        let mix = if room < 440.0 { g.icon_button(&mut child, icon::SHUFFLE, 44.0, false, "Shuffle") } else { g.tonal(&mut child, Some(icon::SHUFFLE), "Shuffle") };
        for (button, shuffle) in [(play, false), (mix, true)] {
            if button.clicked() {
                if whole && any {
                    acts.push(if shuffle { Act::Shuffled(songs()) } else { Act::Play(songs(), 0) });
                } else {
                    acts.push(Act::List(h.play.clone(), shuffle));
                }
            }
        }
    }
    if !h.channel.is_empty() && g.tonal(&mut child, None, if h.subscribed { "Subscribed" } else { "Subscribe" }).clicked() {
        acts.push(Act::Subscribe(h.channel.clone(), !h.subscribed));
    }
    ui.add_space(24.0);
}

/// A page to come, in about the shape it will have.
fn bones(ui: &mut Ui, g: &Glass, rows: bool) {
    let full = ui.available_width();
    if rows {
        for _ in 0..8 {
            let (r, _) = ui.allocate_exact_size(vec2(full, ROW), Sense::hover());
            bone(ui, g, Rect::from_min_size(r.min + vec2(8.0, 6.0), vec2(48.0, 48.0)), 6.0);
            bone(ui, g, Rect::from_min_size(r.min + vec2(68.0, 13.0), vec2(220.0, 13.0)), 5.0);
            bone(ui, g, Rect::from_min_size(r.min + vec2(68.0, 35.0), vec2(130.0, 11.0)), 5.0);
        }
        return;
    }
    let (n, w) = browse::columns(full, 170.0);
    for _ in 0..2 {
        let (r, _) = ui.allocate_exact_size(vec2(full, w + TEXT + 62.0), Sense::hover());
        bone(ui, g, Rect::from_min_size(r.min + vec2(0.0, 6.0), vec2(180.0, 20.0)), 6.0);
        for i in 0..n {
            let at = r.min + vec2(i as f32 * (w + CARD_GAP), 38.0);
            bone(ui, g, Rect::from_min_size(at, vec2(w, w)), glass::radius());
            bone(ui, g, Rect::from_min_size(at + vec2(0.0, w + 13.0), vec2(w * 0.7, 13.0)), 5.0);
        }
    }
}

/// A line to drag along `rect`, `at` of it filled with `ink`, drawn as `kind` (`on`: it moves). The place while held, and whether it was let go.
fn slider(ui: &Ui, g: &Glass, rect: Rect, name: &str, at: f32, ink: Color32, kind: usize, on: bool) -> (Option<f32>, bool) {
    // Not for the keyboard's focus: the arrows work from anywhere.
    let resp = ui.interact(rect, ui.scope_id().with(name), Sense::CLICK | Sense::DRAG).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::slider(true, at as f64, tr(name)));
    let held = resp.interact_pointer_pos().map(|p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    let at = held.unwrap_or(at).clamp(0.0, 1.0);
    meetune_look::track(ui, g, kind, rect, at, ink, on);
    if resp.hovered() || held.is_some() {
        ui.painter().circle_filled(pos2(rect.left() + rect.width() * at, rect.center().y), 6.0, ink);
    }
    (held, resp.drag_stopped() || resp.clicked())
}

/// A button at `center`.
fn button(ui: &mut Ui, g: &Glass, i: Icon, center: egui::Pos2, size: f32, on: bool, tip: &str) -> bool {
    let rect = Rect::from_center_size(center, vec2(size, size));
    g.icon_button(&mut ui.new_child(UiBuilder::new().id_salt(tip).max_rect(rect)), i, size, on, tip).clicked()
}

fn shadow(ui: &Ui, g: &Glass, rect: Rect, r: f32) {
    ui.painter().add(egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(if g.dark { 150 } else { 70 }) }.as_shape(rect, r));
}

impl App {
    fn look(&self) -> Look {
        Look { id: self.tune.song().map(|s| s.id.clone()).unwrap_or_default(), on: self.tune.playing }
    }

    /// The rail's way to the other of the two.
    pub(super) fn flip_item(&mut self, ui: &mut Ui, g: &Glass, rect: Rect, open: f32) {
        let (mark, name) = if self.tune.on { (icon::MEETUBE, "MeeTube") } else { (icon::MEETUNE, "MeeTune") };
        if rail_item(ui, g, rect, name, false, open, |ui, c, ink| paint_icon(ui, mark, c, 22.0, ink)).clicked() {
            self.flip();
        }
    }

    pub(super) fn tune_rail(&mut self, ui: &mut Ui, open: f32) {
        let g = Glass::of(ui);
        let rect = ui.max_rect();
        if g.icon_button(ui, icon::RAIL, 44.0, false, if self.settings.rail_open { "Icons only" } else { "Show names" }).clicked() {
            self.settings.rail_open = !self.settings.rail_open;
        }
        let mut y = rect.top() + 44.0 + PAD;
        let here = self.tune.views.get(1).or(self.tune.views.first()).map(|v| v.view.clone());
        for (off, on, name, view) in [(icon::HOME, icon::HOME_FILL, "Home", View::Home), (icon::EXPLORE, icon::EXPLORE, "Explore", View::Explore), (icon::LIBRARY, icon::LIBRARY, "Library", View::Library)] {
            let here = here.as_ref() == Some(&view);
            let row = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 44.0));
            if rail_item(ui, &g, row, name, here, open, |ui, c, ink| paint_icon(ui, if here { on } else { off }, c, 22.0, ink)).clicked() {
                self.tune_go(view);
            }
            y += 48.0;
        }
        let settings = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 44.0), rect.max);
        self.flip_item(ui, &g, settings.translate(vec2(0.0, -48.0)), open);
        if rail_item(ui, &g, settings, "Settings", here == Some(View::Settings), open, |ui, c, ink| paint_icon(ui, icon::SETTINGS, c, 22.0, ink)).clicked() {
            self.tune_go(View::Settings);
        }
    }

    pub(super) fn tune_page(&mut self, ui: &mut Ui) {
        if self.tune.open {
            return self.tune_large(ui);
        }
        self.tune_load(false);
        let (g, look, signed) = (Glass::of(ui), self.look(), self.signed_in());
        let Some(v) = self.tune.views.pop() else { return };
        let mut acts = Vec::new();
        let out = egui::ScrollArea::vertical().id_salt(("tune", v.key)).auto_shrink(false).show(ui, |ui| {
            pad(ui, |ui| {
                if v.view == View::Settings {
                    ui.set_max_width(ui.available_width().min(720.0));
                    browse::title(ui, &g, "Settings");
                    ui.add_space(6.0);
                    self.tune_settings(ui, &g);
                } else {
                    view(ui, &g, &v, signed, &look, &mut acts);
                }
                ui.add_space(BAR + 2.0 * GAP + 16.0);
            });
        });
        let more = v.page.as_ref().is_some_and(|p| p.next.is_some()) && out.state.clamped_offset().y + out.inner_rect.height() * 2.0 > out.content_size.y;
        self.tune.views.push(v);
        if more {
            self.tune_load(true);
        }
        self.tune_acts(acts);
    }

    /// The bar over the bottom of `area`: the song, its buttons, where it is and how loud.
    pub(super) fn tune_bar(&mut self, ctx: &egui::Context, area: Rect) {
        let Some(s) = self.tune.song().cloned() else { return };
        let (at, dur) = self.tune.clock();
        let loading = self.tune.playing && self.tune.player().is_none_or(|p| !p.loaded());
        let w = (area.width() - 2.0 * PAD).min(1100.0);
        let skin = self.tune.kept.skin.clone();
        let bar = Rect::from_min_size(pos2(area.center().x - w / 2.0, ctx.content_rect().bottom() - GAP - BAR), vec2(w, BAR));
        let mut acts = Vec::new();
        egui::Area::new(egui::Id::unique("tune-bar")).order(egui::Order::Middle).fixed_pos(bar.min).constrain(false).show(ctx, |ui| {
            let g = Glass::of(ui);
            // Clicks end here, but the keyboard has nothing to do with it.
            ui.allocate_rect(bar, Sense::CLICK);
            if skin.style() != meetune_look::MINIMAL {
                shadow(ui, &g, bar, 18.0);
            }
            skin.ground(ui, &g, bar, 18.0);
            let mid = bar.center().y;
            // The song, which opens the large player.
            let wide = w >= 900.0;
            let small = w < 560.0;
            let side = (w / 2.0 - 114.0).clamp(190.0, 270.0);
            let left = Rect::from_min_max(bar.min + vec2(8.0, 8.0), pos2(bar.left() + side, bar.bottom() - 8.0));
            let resp = named(ui.interact(left.with_max_x(left.right() - 44.0), ui.scope_id().with("song"), Sense::click()), "Player").on_hover_text(&s.title);
            let pic = Rect::from_min_size(left.min + vec2(4.0, 4.0), vec2(56.0, 56.0));
            cover(ui, &s.pic, pic, 10);
            if resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(pic, 10.0, Color32::from_black_alpha(130));
                paint_icon(ui, if self.tune.open { icon::DOWN } else { icon::UP }, pic.center(), 24.0, Color32::WHITE);
            }
            let (x, room) = (pic.right() + 12.0, left.right() - pic.right() - 58.0);
            line(ui, pos2(x, mid - 19.0), room, &s.title, glass::semibold(14.5), g.text);
            line(ui, pos2(x, mid + 2.0), room, &s.artist, FontId::proportional(13.0), g.weak);
            if resp.clicked() {
                acts.push(Act::Player(self.tune.tab));
            }
            if button(ui, &g, if s.liked { icon::HEART } else { icon::HEART_LINE }, pos2(left.right() - 22.0, mid), 40.0, false, "Like") {
                acts.push(Act::Like(s.id.clone()));
            }
            // How loud, the words and the queue.
            let mut x = bar.right() - 28.0;
            if wide {
                let r = Rect::from_center_size(pos2(x - 40.0, mid), vec2(88.0, 24.0));
                let (held, _) = slider(ui, &g, r, "Volume", if self.settings.muted { 0.0 } else { self.settings.volume as f32 / 100.0 }, g.text, meetune_look::LINE, false);
                acts.extend(held.map(|v| Act::Volume((v * 100.0).round() as f64)));
                x = r.left() - 28.0;
            }
            if button(ui, &g, if self.settings.muted || self.settings.volume == 0.0 { icon::MUTE } else { icon::VOLUME }, pos2(x, mid), 40.0, false, "Mute") {
                acts.push(Act::Mute);
            }
            for (i, mark, tip) in [(0, icon::QUEUE, "Up next"), (1, icon::LYRICS, "Lyrics")] {
                x -= 42.0;
                if button(ui, &g, mark, pos2(x, mid), 40.0, self.tune.open && self.tune.tab == i, tip) {
                    acts.push(Act::Player(i));
                }
            }
            // In the middle, between the two.
            let space = Rect::from_min_max(pos2(left.right() + 12.0, bar.top()), pos2(x - 32.0, bar.bottom()));
            // Glacier's play is wider than it is high.
            let more = if skin.glacier() { 8.0 } else { 0.0 };
            let reach = more + if small { 62.0 } else { 104.0 };
            let c = pos2(bar.center().x.clamp(space.left() + reach, (space.right() - reach).max(space.left() + reach)), bar.top() + 28.0);
            let repeat = self.tune.kept.repeat;
            for (i, mark, on, tip, act) in [
                (-2.0f32, icon::SHUFFLE, false, "Shuffle", Act::Shuffle),
                (-1.0, icon::PREV, false, "Previous", Act::Prev),
                (1.0, icon::NEXT, false, "Next", Act::Next),
                (2.0, if repeat == Repeat::One { icon::REPEAT_ONE } else { icon::REPEAT }, repeat != Repeat::Off, "Repeat", Act::Repeat),
            ] {
                let at = c + vec2(i * 42.0 + more * i.signum(), 0.0);
                if i.abs() < 2.0 {
                    skin.beside(ui, &g, at, 18.0);
                }
                if (!small || i.abs() < 2.0) && button(ui, &g, mark, at, 36.0, on, tip) {
                    acts.push(act);
                }
            }
            let play = Rect::from_center_size(c, vec2(40.0 + 2.0 * more, 40.0));
            let resp = named(ui.interact(play, ui.scope_id().with("play"), Sense::click()), "Play or pause").on_hover_text(tr("Play or pause"));
            let ink = skin.play(ui, &g, play);
            g.state(ui.painter(), play, 20.0, ink, &resp);
            if loading {
                loader::over(ui, play, 24.0);
            } else {
                paint_icon(ui, if self.tune.playing { icon::PAUSE } else { icon::PLAY }, c, if skin.style() == meetune_look::MINIMAL { 32.0 } else { 24.0 }, ink);
            }
            if resp.clicked() {
                acts.push(Act::Toggle);
            }
            let half = (c.x - space.left()).min(space.right() - c.x).clamp(90.0, 260.0);
            let y = bar.bottom() - 17.0;
            let r = Rect::from_center_size(pos2(c.x, y), vec2(2.0 * half - 96.0, 20.0));
            let (held, done) = slider(ui, &g, r, "Seek", if dur > 0.0 { (at / dur) as f32 } else { 0.0 }, glass::seek(), skin.seek(), self.tune.playing && !loading);
            let to = held.map(|f| f as f64 * dur);
            for (x, align, t) in [(r.left() - 8.0, Align2::RIGHT_CENTER, to.unwrap_or(at)), (r.right() + 8.0, Align2::LEFT_CENTER, dur)] {
                ui.painter().text(pos2(x, y), align, player::hms(t), FontId::proportional(12.0), g.weak);
            }
            if done && dur > 0.0 {
                acts.extend(to.map(|t| Act::Seek(t.min(dur - 0.5))));
            }
        });
        self.tune_acts(acts);
    }

    /// The large player: the cover, and beside it what comes next or the words.
    fn tune_large(&mut self, ui: &mut Ui) {
        let g = Glass::of(ui);
        let Some(s) = self.tune.song().cloned() else {
            self.tune.open = false;
            return;
        };
        let look = self.look();
        let mut acts = Vec::new();
        let area = ui.max_rect().shrink2(vec2(PAD, 0.0)).with_max_y(ui.max_rect().bottom() - BAR - 2.0 * GAP);
        // A video's picture is wide, and drawn in its own size over the small one of the lists.
        let video = s.pic.contains("ytimg.");
        let skin = self.tune.kept.skin.clone();
        let wide = if video && !skin.disc() { 9.0 / 16.0 } else { 1.0 };
        // What fades out at the edges can be larger.
        let size = (area.width() * if skin.immersive() { 0.46 } else { 0.42 }).min((area.height() - if skin.immersive() { 80.0 } else { 110.0 }) / wide).clamp(140.0, if skin.immersive() { 720.0 } else { 520.0 });
        let left = area.with_max_x(area.left() + (area.width() * 0.44).max(size));
        let pic = Rect::from_center_size(pos2(left.center().x, left.center().y - 36.0), vec2(size, size * wide));
        let large = video.then(|| Video { id: s.id.clone(), ..Default::default() }.thumb_at(size * ui.ctx().pixels_per_point()));
        if (skin.immersive() || skin.disc()) && !s.pic.is_empty() {
            if skin.disc() {
                shadow(ui, &g, pic, size / 2.0);
            }
            let mut pics = vec![(s.pic.clone(), shorts::cover(ui, &s.pic, pic))];
            // The middle of a wide one, on the round record.
            pics.extend(large.map(|(url, uv)| (url, if skin.disc() { Rect::from_center_size(uv.center(), uv.size() * vec2(9.0 / 16.0, 1.0)) } else { uv })));
            skin.art(ui, &g, &pics, pic, self.tune.playing);
        } else {
            let r = skin.radius();
            shadow(ui, &g, pic, r);
            cover(ui, &s.pic, pic, r as u8);
            if let Some((url, uv)) = large {
                browse::fade_in(ui, &url, uv, pic, r as u8, Color32::TRANSPARENT);
            }
        }
        line(ui, pic.left_bottom() + vec2(0.0, 18.0), size, &s.title, glass::bold(22.0), g.text);
        if link(ui, &g, ui.scope_id().with("by"), pic.left_bottom() + vec2(0.0, 50.0), size, &s.artist, 15.0, !s.artist_id.is_empty()) {
            acts.push(page(&s.artist_id, "", &s.artist));
        }
        let right = Rect::from_min_max(pos2(left.right() + 28.0, area.top() + 8.0), pos2(area.right(), ui.max_rect().bottom()));
        let mut ui = ui.new_child(UiBuilder::new().id_salt("large").max_rect(right));
        ui.set_clip_rect(right.expand2(vec2(12.0, 0.0)).intersect(ui.clip_rect()));
        ui.horizontal(|ui| {
            if let Some(i) = g.track(ui, &["Up next", "Lyrics"], self.tune.tab) {
                (self.tune.tab, self.tune.line) = (i, None);
            }
            if self.tune.tab == 0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut on = self.tune.kept.autoplay;
                    if g.switch(ui, &mut on, "Autoplay").on_hover_text(tr("Autoplay")).changed() {
                        acts.push(Act::Autoplay);
                    }
                    if ui.available_width() > 90.0 {
                        ui.label(RichText::new(tr("Autoplay")).color(g.weak));
                    }
                });
            }
        });
        ui.add_space(10.0);
        let end = BAR + 2.0 * GAP + 16.0;
        if self.tune.tab == 0 {
            egui::ScrollArea::vertical().id_salt("tune-queue").auto_shrink(false).show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let w = ui.available_width() - 12.0;
                for (i, s) in self.tune.kept.queue.iter().enumerate().skip(self.tune.kept.at) {
                    // The same song can be in it twice; one of them plays.
                    let look = if i == self.tune.kept.at { &look } else { &Look { id: String::new(), on: false } };
                    if ui.push_id(i, |ui| row(ui, &g, s, w, Some(i), look, &mut acts)).inner {
                        acts.push(Act::Jump(i));
                    }
                }
                ui.add_space(end);
            });
        } else {
            self.tune_lyrics();
            self.words(&mut ui, &g, &s, end, &mut acts);
        }
        self.tune_acts(acts);
    }

    /// The words, the line sung now bright and in the middle.
    fn words(&mut self, ui: &mut Ui, g: &Glass, s: &Song, end: f32, acts: &mut Vec<Act>) {
        let Some((_, lines)) = self.tune.lyrics.as_ref().filter(|l| l.0 == s.id) else {
            ui.add_space(80.0);
            ui.vertical_centered(|ui| loader::show(ui, 44.0));
            return;
        };
        let Some(lines) = lines else {
            if browse::notice(ui, g, "This didn't load", "", Some("Try again")) {
                self.tune.lyrics = None;
            }
            return;
        };
        if lines.is_empty() {
            browse::notice(ui, g, "No lyrics for this song", "", None);
            return;
        }
        let (at, skin) = (self.tune.clock().0, self.tune.kept.skin.clone());
        // Said a moment before it is sung, so it is read in time.
        let now = lines.partition_point(|l| l.0 <= at + 0.25).checked_sub(1);
        egui::ScrollArea::vertical().id_salt(("tune-words", &s.id)).auto_shrink(false).show(ui, |ui| {
            // Someone reading elsewhere in it isn't pulled back.
            let reading = ui.rect_contains_pointer(ui.clip_rect());
            ui.spacing_mut().item_spacing.y = 6.0;
            for (i, (t, words)) in lines.iter().enumerate() {
                let words = if words.is_empty() { "♪" } else { words };
                let room = ui.available_width() - 28.0;
                let galley = ui.painter().layout_job(skin.words(words, room));
                let (r, resp) = ui.allocate_exact_size(vec2(if skin.centred() { room } else { galley.size().x }, galley.size().y) + vec2(16.0, 10.0), Sense::click());
                let resp = named(resp, words);
                g.state(ui.painter(), r, 8.0, g.text, &resp);
                let from = pos2(if skin.centred() { r.center().x } else { r.left() + 8.0 }, r.top() + 5.0);
                skin.sing(ui, g, resp.id, from, galley, Some(i) == now, now.filter(|_| !reading).map(|n| n.abs_diff(i)));
                if Some(i) == now && self.tune.line != now && !reading {
                    self.tune.line = now;
                    ui.scroll_to_rect(r, Some(Align::Center));
                }
                if resp.clicked() {
                    acts.push(Act::Seek(*t));
                }
            }
            ui.add_space(end + 80.0);
        });
        if let Some(next) = lines.get(now.map_or(0, |n| n + 1)).filter(|_| self.tune.playing) {
            ui.ctx().request_repaint_after(Duration::from_secs_f64((next.0 - at - 0.25).clamp(0.03, 60.0)));
        }
    }

    /// In MeeTube, the song goes on in a small pill: dragged where it is wanted, off an edge to be done with it.
    pub(super) fn tune_pill(&mut self, ctx: &egui::Context) {
        if !self.tune.started {
            return;
        }
        let Some(s) = self.tune.song().cloned() else { return };
        let (win, size) = (ctx.content_rect(), vec2(112.0, 56.0));
        let rail = if self.settings.rail_open { RAIL_W } else { 44.0 };
        let home = pos2(win.left() + 2.0 * GAP + rail + PAD + size.x / 2.0, win.bottom() - PAD - size.y / 2.0);
        let spot = self.tune.kept.pill.map_or(home, |[x, y]| win.lerp_inside(vec2(x, y)));
        let drag_id = egui::Id::unique("tune-drag");
        let dragged: Option<egui::Vec2> = ctx.data(|d| d.get_temp(drag_id));
        // Let go near an edge or in a smaller window, it is whole again.
        let rest = win.shrink2(size / 2.0 + vec2(4.0, 4.0)).clamp(spot);
        let mid = rest + dragged.unwrap_or_default();
        let (at, dur) = self.tune.clock();
        let (mut back, mut toggle, mut moved, mut let_go) = (false, false, None, false);
        egui::Area::new(egui::Id::unique("tune-pill")).order(egui::Order::Middle).fixed_pos(mid - size / 2.0).constrain(false).show(ctx, |ui| {
            let g = Glass::of(ui);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let resp = named(ui.interact(rect, ui.scope_id().with("pill"), Sense::click_and_drag()), "MeeTune");
            shadow(ui, &g, rect, size.y / 2.0);
            g.glass(ui.painter(), rect, size.y / 2.0, g.solid);
            g.state(ui.painter(), rect, size.y / 2.0, g.text, &resp);
            let play = Rect::from_center_size(rect.left_center() + vec2(28.0, 0.0), vec2(42.0, 42.0));
            let b = named(ui.interact(play, ui.scope_id().with("play"), Sense::click()), "Play or pause");
            g.state(ui.painter(), play, 21.0, g.text, &b);
            ui.painter().circle_stroke(play.center(), 19.0, egui::Stroke::new(2.5, g.hov));
            let done = if dur > 0.0 { (at / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
            if done > 0.0 {
                let arc = (0..=48).map(|i| play.center() + 19.0 * egui::Vec2::angled((i as f32 / 48.0 * done - 0.25) * std::f32::consts::TAU)).collect();
                ui.painter().add(egui::Shape::line(arc, egui::Stroke::new(2.5, glass::seek())));
            }
            paint_icon(ui, if self.tune.playing { icon::PAUSE } else { icon::PLAY }, play.center(), 20.0, g.text);
            cover(ui, &s.pic, Rect::from_center_size(rect.right_center() - vec2(28.0, 0.0), vec2(42.0, 42.0)), 21);
            toggle = b.clicked();
            back = resp.clicked();
            if resp.dragged() {
                moved = ui.input(|i| Some(i.pointer.interact_pos()? - i.pointer.press_origin()?));
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            let_go = resp.drag_stopped();
            if !resp.dragged() {
                resp.on_hover_text(format!("{}\n{}", s.title, s.artist));
            }
        });
        if let Some(by) = moved {
            ctx.data_mut(|d| d.insert_temp(drag_id, by));
        }
        if let_go {
            ctx.data_mut(|d| d.remove::<egui::Vec2>(drag_id));
            // The mouse can't go past the edge of a maximised window, so touching it is enough.
            if win.shrink(8.0).contains(mid) && ctx.pointer_interact_pos().is_none_or(|p| win.shrink(4.0).contains(p)) {
                self.tune.kept.pill = Some([(mid.x - win.left()) / win.width(), (mid.y - win.top()) / win.height()]);
            } else {
                self.tune_pause();
                self.tune.started = false;
            }
        }
        if toggle {
            self.tune_acts(vec![Act::Toggle]);
        } else if back {
            self.flip();
        }
    }
}

fn view(ui: &mut Ui, g: &Glass, v: &Shown, signed: bool, look: &Look, acts: &mut Vec<Act>) {
    let mut track = |ui: &mut Ui, names: &[&str]| {
        browse::sideways("tune-chips").show(ui, |ui| acts.extend(g.track(ui, names, v.chip).map(Act::Chip)));
        ui.add_space(18.0);
    };
    match &v.view {
        View::Home if !v.chips.is_empty() => {
            ui.add_space(6.0);
            let names: Vec<&str> = std::iter::once("All").chain(v.chips.iter().map(|c| c.0.as_str())).collect();
            track(ui, &names);
        }
        View::Home => ui.add_space(12.0),
        View::Explore => browse::title(ui, g, "Explore"),
        View::Library => {
            browse::title(ui, g, "Library");
            if !signed {
                if browse::notice(ui, g, "Sign in", "Your playlists, albums and artists from YouTube Music show up here.", Some("Sign in")) {
                    acts.push(Act::SignIn);
                }
                return;
            }
            track(ui, &LIBRARY.map(|l| l.0));
        }
        View::Search(_) => {
            ui.add_space(6.0);
            track(ui, &FILTERS.map(|f| f.0));
        }
        View::Page { title, .. } if v.page.as_ref().is_none_or(|p| p.head.is_none()) => browse::title(ui, g, if title.is_empty() { " " } else { title }),
        View::Page { .. } | View::Settings => {}
    }
    if let Some(e) = &v.error {
        if browse::notice(ui, g, "This didn't load", e, Some("Try again")) {
            acts.push(Act::Retry);
        }
        return;
    }
    let Some(p) = &v.page else {
        return bones(ui, g, matches!(v.view, View::Search(_) | View::Page { .. }));
    };
    if let Some(h) = &p.head {
        let songs = || p.shelves.iter().filter(|s| s.shape == Shape::List).flat_map(|s| &s.items).filter_map(|i| if let Item::Song(s) = i { Some(s) } else { None });
        head(ui, g, h, songs().next().is_some(), &|| songs().cloned().collect(), p.next.is_none(), acts);
    }
    if p.shelves.is_empty() {
        browse::notice(ui, g, "Nothing here", "", None);
    }
    for (i, s) in p.shelves.iter().enumerate() {
        shelf(ui, g, i, s, p.head.is_some(), look, acts);
    }
    if p.next.is_some() {
        ui.vertical_centered(|ui| loader::show(ui, 32.0));
    }
}
