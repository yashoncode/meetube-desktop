//! How MeeTune looks, as on the phone: the player's style, the cover, the seek bar and the lyrics,
//! and the page of Settings to pick them on.

use egui::{Mesh, Pos2, Shape, Stroke, TextureId, Vec2};

use super::browse::{section, setting, settings_row};
use super::customize::{pick, slider, tiles};
use super::*;

/// The player's styles.
pub(super) const GLACIER: usize = 1;
const GLASTIC: usize = 2;
pub(super) const MINIMAL: usize = 3;
const STYLES: [&str; 4] = ["MeeTune", "Glacier", "Glastic Glacier", "Minimal"];
/// The seek bar each begins with.
const SEEKS: [usize; 4] = [LINE, WAVE, WAVE, LINE];
/// The cover: a card, faded out at its edges, or a record, with a black rim or without.
const COVERS: [&str; 4] = ["Card", "Immersive", "Vinyl", "Vinyl Legacy"];
pub(super) const LINE: usize = 0;
const CAPSULE: usize = 1;
const WAVE: usize = 2;
/// How the line being sung lights up.
const MOTIONS: [&str; 5] = ["Classic", "Fade", "Grow", "Glow", "Focus"];
const FADE: usize = 1;
const GROW: usize = 2;
const GLOW: usize = 3;
const FOCUS: usize = 4;
const FONTS: [&str; 5] = ["App font", "Serif", "Condensed", "Monospace", "Handwritten"];
const SIZES: std::ops::RangeInclusive<u8> = 16..=44;
/// A turn of the record, in seconds: slow enough to look at the cover.
const TURN: f64 = 20.0;
/// What moves by itself is drawn this often.
const FRAME: Duration = Duration::from_millis(16);

/// Serialized with MeeTune's queue; what isn't there yet has its default.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Skin {
    /// Places in the lists above.
    style: usize,
    cover: usize,
    seek: usize,
    motion: usize,
    font: usize,
    size: u8,
    centred: bool,
    /// The window takes the cover's colours.
    pub(super) colours: bool,
}

impl Default for Skin {
    fn default() -> Self {
        Self { style: 0, cover: 0, seek: LINE, motion: FADE, font: 0, size: 21, centred: false, colours: true }
    }
}

/// The accent, `t` of it in the bar's own colour.
fn tone(g: &Glass, t: f32) -> Color32 {
    glass::mix(g.solid, g.accent, t)
}

fn turned(v: Vec2, angle: f32) -> Vec2 {
    egui::emath::Rot2::from_angle(angle) * v
}

impl Skin {
    pub(super) fn style(&self) -> usize {
        self.style.min(STYLES.len() - 1)
    }

    /// Glacier's layout, solid or in glass: a wide play button, and round ones beside it.
    pub(super) fn glacier(&self) -> bool {
        matches!(self.style(), GLACIER | GLASTIC)
    }

    pub(super) fn seek(&self) -> usize {
        self.seek.min(WAVE)
    }

    /// The bar's ground.
    pub(super) fn ground(&self, ui: &Ui, g: &Glass, bar: Rect, r: f32) {
        let p = ui.painter();
        match self.style() {
            GLACIER => {
                p.rect_filled(bar, r, tone(g, 0.16));
            }
            GLASTIC => g.glass(p, bar, r, tone(g, 0.07)),
            MINIMAL => {
                p.rect_filled(bar, r, g.solid);
            }
            _ => g.glass(p, bar, r, g.solid),
        }
    }

    /// What is behind play, and the ink on it.
    pub(super) fn play(&self, ui: &Ui, g: &Glass, r: Rect) -> Color32 {
        let round = r.height() / 2.0;
        match self.style() {
            GLACIER => ui.painter().rect_filled(r, round, g.accent),
            GLASTIC => ui.painter().rect_filled(r, round, g.accent.gamma_multiply(0.45)),
            MINIMAL => return g.text,
            _ => ui.painter().circle_filled(r.center(), round, g.accent),
        };
        if self.style() == GLASTIC { g.text } else { INK }
    }

    /// What is behind back and next.
    pub(super) fn beside(&self, ui: &Ui, g: &Glass, c: Pos2, r: f32) {
        if self.glacier() {
            ui.painter().circle_filled(c, r, if self.style() == GLACIER { tone(g, 0.32) } else { g.accent.gamma_multiply(0.2) });
        }
    }

    /// The room for the cover's edges to fade out in.
    pub(super) fn immersive(&self) -> bool {
        self.cover == 1
    }

    pub(super) fn disc(&self) -> bool {
        self.cover >= 2
    }

    pub(super) fn radius(&self) -> f32 {
        if self.glacier() { glass::radius().max(28.0) } else { glass::radius() }
    }

    /// `pics` in `r`, each over the last, where they aren't a card. `on`: the record turns.
    pub(super) fn art(&self, ui: &Ui, g: &Glass, pics: &[(String, Rect)], r: Rect, on: bool) {
        let id = egui::Id::unique("tune-record");
        let now = ui.input(|i| i.time);
        let (mut angle, last) = ui.data(|d| d.get_temp::<(f64, f64)>(id)).unwrap_or((0.0, now));
        if on && self.disc() && !glass::tune().still {
            angle = (angle + (now - last).clamp(0.0, 0.1) / TURN * std::f64::consts::TAU) % std::f64::consts::TAU;
            ui.ctx().request_repaint_after(FRAME);
        }
        ui.data_mut(|d| d.insert_temp(id, (angle, now)));
        if self.disc() {
            ui.painter().circle_filled(r.center(), r.width() / 2.0, g.surf);
        }
        for (url, uv) in pics {
            let (tex, t) = browse::texture(ui, url, r);
            let Some(tex) = tex else { continue };
            let ink = Color32::WHITE.gamma_multiply(t);
            ui.painter().add(if self.disc() { round(tex, *uv, r, angle as f32, ink) } else { faded(tex, *uv, r, ink) });
        }
        if self.disc() {
            record(ui, r.center(), r.width() / 2.0, self.cover > 2);
        }
    }

    pub(super) fn centred(&self) -> bool {
        self.centred
    }

    pub(super) fn words(&self, words: &str, room: f32) -> LayoutJob {
        let room = if self.motion == GROW { room / 1.07 } else { room };
        let mut job = LayoutJob::simple(words.to_owned(), self.face(self.size.clamp(*SIZES.start(), *SIZES.end()) as f32), Color32::PLACEHOLDER, room);
        job.halign = if self.centred { Align::Center } else { Align::Min };
        job
    }

    fn face(&self, size: f32) -> FontId {
        match self.font.checked_sub(1).and_then(|i| glass::LYRIC_FONTS.get(i)) {
            Some((name, ..)) => FontId::new(size, egui::FontFamily::Name((*name).into())),
            None => glass::bold(size),
        }
    }

    /// How long a line takes to light up.
    fn lights(&self) -> f32 {
        match self.motion {
            _ if glass::tune().still => 0.0,
            FADE => 0.42,
            GROW | GLOW | FOCUS => 0.3,
            _ => 0.0,
        }
    }

    /// Line `far` from the one sung now (None: no line is, or someone is reading), its words from `at`.
    pub(super) fn sing(&self, ui: &Ui, g: &Glass, id: egui::Id, at: Pos2, galley: Arc<egui::Galley>, sung: bool, far: Option<usize>) {
        let lit = ui.ctx().animate_bool_with_time(id.with("lit"), sung, self.lights());
        let mut ink = glass::mix(g.weak, g.text, lit).gamma_multiply(egui::lerp(0.75..=1.0, lit));
        if self.motion == FOCUS {
            let to = far.map_or(1.0, |far| (1.0 - 0.3 * far as f32).max(0.25));
            ink = ink.gamma_multiply(ui.ctx().animate_value_with_time(id.with("far"), to, self.lights()));
        }
        if self.motion == GLOW && lit > 0.0 {
            for (r, a) in [(1.5, 0.12), (3.0, 0.08), (5.5, 0.05)] {
                for i in 0..8 {
                    let off = r * Vec2::angled(i as f32 / 8.0 * std::f32::consts::TAU);
                    ui.painter().galley(at + off, galley.clone(), g.accent.gamma_multiply(a * lit));
                }
            }
        }
        let mid = at + vec2(0.0, galley.size().y / 2.0);
        let mut text = egui::epaint::TextShape::new(at, galley, ink);
        if self.motion == GROW && lit > 0.0 {
            use egui::emath::TSTransform as T;
            text.transform(T::from_translation(mid.to_vec2()) * T::from_scaling(1.0 + 0.07 * lit) * T::from_translation(-mid.to_vec2()));
        }
        ui.painter().add(text);
    }
}

/// The picture in a circle, turned.
fn round(tex: TextureId, uv: Rect, r: Rect, angle: f32, ink: Color32) -> Shape {
    const N: u32 = 96;
    let mut m = Mesh::with_texture(tex);
    m.vertices.push(egui::epaint::Vertex { pos: r.center(), uv: uv.center(), color: ink });
    for i in 0..=N {
        let to = Vec2::angled(i as f32 / N as f32 * std::f32::consts::TAU);
        m.vertices.push(egui::epaint::Vertex { pos: r.center() + r.width() / 2.0 * turned(to, angle), uv: uv.center() + uv.size() / 2.0 * to, color: ink });
        if i > 0 {
            m.add_triangle(0, i, i + 1);
        }
    }
    Shape::mesh(m)
}

/// The picture fading out towards its edges.
fn faded(tex: TextureId, uv: Rect, r: Rect, ink: Color32) -> Shape {
    const N: u32 = 24;
    let edge = |t: f32, wide: f32| {
        let t = (t.min(1.0 - t) / wide).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mut m = Mesh::with_texture(tex);
    for y in 0..=N {
        for x in 0..=N {
            let t = vec2(x as f32, y as f32) / N as f32;
            m.vertices.push(egui::epaint::Vertex { pos: r.lerp_inside(t), uv: uv.lerp_inside(t), color: ink.gamma_multiply(edge(t.x, 0.16) * edge(t.y, 0.2)) });
            if x > 0 && y > 0 {
                let k = y * (N + 1) + x;
                m.add_triangle(k - N - 2, k - N - 1, k);
                m.add_triangle(k - N - 2, k, k - 1);
            }
        }
    }
    Shape::mesh(m)
}

/// What makes a round picture a record: its edge and hole, or (`rim`) black vinyl with its grooves.
fn record(ui: &Ui, c: Pos2, r: f32, rim: bool) {
    let (p, black, light) = (ui.painter(), Color32::from_rgb(0x0A, 0x0A, 0x0D), Color32::from_white_alpha);
    if rim {
        p.circle_stroke(c, r * 0.8, Stroke::new(r * 0.2, Color32::from_rgb(0x14, 0x14, 0x18)));
        for i in 0..4 {
            p.circle_stroke(c, r * (0.83 + 0.045 * i as f32), Stroke::new(0.75, light(31)));
        }
        p.circle_filled(c, r * 0.135, light(66));
        p.circle_filled(c, r * 0.085, black);
    } else {
        p.circle_stroke(c, r - 0.75, Stroke::new(1.5, light(41)));
        p.circle_filled(c, r * 0.065, black);
    }
}

/// The line of a slider along the middle of `r`, `at` of it played. `on`: the wave flows.
pub(super) fn track(ui: &Ui, g: &Glass, kind: usize, r: Rect, at: f32, ink: Color32, on: bool) {
    let (p, mid, x) = (ui.painter(), r.center().y, r.left() + r.width() * at);
    let bar = |high: f32| Rect::from_center_size(r.center(), vec2(r.width(), high));
    match kind {
        CAPSULE => {
            let bar = bar((r.height() * 0.6).min(12.0));
            p.rect_filled(bar, bar.height() / 2.0, g.hov);
            // Whole, and only what is played of it seen: a short one has no odd corners.
            p.with_clip_rect(bar.with_max_x(x).intersect(p.clip_rect())).rect_filled(bar, bar.height() / 2.0, ink);
        }
        WAVE => {
            p.rect_filled(bar(3.0).with_min_x(x), 1.5, g.hov);
            // One wave in 1.5 seconds, towards the head.
            let flow = if on && !glass::tune().still { ui.input(|i| i.time % 1.5) as f32 / 1.5 } else { 0.0 };
            if on && !glass::tune().still {
                ui.ctx().request_repaint_after(FRAME);
            }
            let n = ((x - r.left()) / 2.0).ceil().max(1.0) as usize;
            let points = (0..=n).map(|i| {
                let px = egui::lerp(r.left()..=x, i as f32 / n as f32);
                pos2(px, mid + 3.0 * (((px - r.left()) / 24.0 - flow) * std::f32::consts::TAU).sin())
            });
            p.add(Shape::line(points.collect(), Stroke::new(3.0, ink)));
            p.circle_filled(pos2(x, mid), 5.5, ink);
        }
        _ => {
            p.rect_filled(bar(4.0), 2.0, g.hov);
            p.rect_filled(bar(4.0).with_max_x(x), 2.0, ink);
        }
    }
}

/// A small bar in `skin`'s style.
fn small_bar(ui: &Ui, g: &Glass, skin: &Skin, r: Rect) {
    let bar = Rect::from_center_size(r.center(), vec2((r.width() - 24.0).min(190.0), 46.0));
    skin.ground(ui, g, bar, 12.0);
    ui.painter().rect_filled(Rect::from_min_size(bar.min + vec2(8.0, 8.0), vec2(30.0, 30.0)), 7.0, g.hov);
    let c = bar.center() + vec2(12.0, -7.0);
    let ink = skin.play(ui, g, Rect::from_center_size(c, vec2(if skin.glacier() { 30.0 } else { 20.0 }, 20.0)));
    paint_icon(ui, icon::PLAY, c, if skin.style() == MINIMAL { 18.0 } else { 12.0 }, ink);
    for (x, mark) in [(-28.0, icon::PREV), (28.0, icon::NEXT)] {
        skin.beside(ui, g, c + vec2(x, 0.0), 9.0);
        paint_icon(ui, mark, c + vec2(x, 0.0), 12.0, g.text);
    }
    track(ui, g, skin.seek(), Rect::from_center_size(pos2(c.x, bar.bottom() - 10.0), vec2(bar.width() - 74.0, 10.0)), 0.5, glass::seek(), false);
}

/// Three lines sung in turn, lit up as `motion` does.
fn small_lyrics(ui: &Ui, g: &Glass, motion: usize, r: Rect) {
    const EACH: f64 = 1.4;
    let still = glass::tune().still;
    let time = if still { EACH * 1.9 } else { ui.input(|i| i.time) };
    let (sung, t) = ((time / EACH) as usize % 3, (time % EACH) as f32);
    for (i, w) in [0.56f32, 0.72, 0.46].into_iter().enumerate() {
        let eased = |over: f32| if i == sung { (t / over).min(1.0) } else if i == (sung + 2) % 3 { 1.0 - (t / over).min(1.0) } else { 0.0 };
        let lit = match motion {
            FADE => eased(0.42),
            GROW | GLOW | FOCUS => eased(0.3),
            _ => f32::from(i == sung),
        };
        let big = if motion == GROW { 1.0 + 0.16 * lit } else { 1.0 };
        let left = pos2(r.left() + r.width() * 0.14, r.center().y + (i as f32 - 1.0) * 17.0);
        let line = Rect::from_min_size(left - vec2(0.0, 4.0 * big), vec2(r.width() * w * big, 8.0 * big));
        if motion == GLOW && lit > 0.0 {
            ui.painter().add(egui::Shadow { offset: [0, 0], blur: 12, spread: 2, color: g.accent.gamma_multiply(0.8 * lit) }.as_shape(line, 4.0));
        }
        let dim = if motion == FOCUS { egui::lerp(if i.abs_diff(sung) > 1 { 0.18..=1.0 } else { 0.4..=1.0 }, lit) } else { 1.0 };
        ui.painter().rect_filled(line, 4.0, glass::mix(g.base, g.text, egui::lerp(0.35..=1.0, lit)).gamma_multiply(dim));
    }
    if !still && ui.is_rect_visible(r) {
        ui.ctx().request_repaint_after(FRAME);
    }
}

impl App {
    /// MeeTune's own settings: a page in MeeTune, and one of MeeTube's Settings.
    pub(super) fn tune_settings(&mut self, ui: &mut Ui, g: &Glass) {
        let pic = self.tune.song().map(|s| s.pic.clone()).filter(|p| !p.is_empty());
        let skin = &mut self.tune.kept.skin;
        section(ui, g, "Player", |ui| {
            setting(ui, g, "Style", "", 0.0, |_| {});
            if let Some(i) = ui.push_id("style", |ui| tiles(ui, g, &STYLES, skin.style(), 160.0, 106.0, |ui, i, r| small_bar(ui, g, &Skin { style: i, seek: SEEKS[i], ..Default::default() }, r))).inner {
                (skin.style, skin.seek) = (i, SEEKS[i]);
            }
            ui.add_space(10.0);
            setting(ui, g, "Cover", "", 0.0, |_| {});
            let picked = skin.cover.min(COVERS.len() - 1);
            if let Some(i) = ui.push_id("cover", |ui| tiles(ui, g, &COVERS, picked, 130.0, 122.0, |ui, i, r| {
                let r = Rect::from_center_size(r.center() + vec2(0.0, 2.0), vec2(74.0, 74.0));
                let look = Skin { cover: i, ..Default::default() };
                match &pic {
                    Some(url) if i > 0 => look.art(ui, g, &[(url.clone(), shorts::cover(ui, url, r))], r, false),
                    Some(url) => drop(browse::picture(ui, url, shorts::cover(ui, url, r), r, 10)),
                    None if look.disc() => {
                        ui.painter().circle_filled(r.center(), 37.0, g.accent);
                        record(ui, r.center(), 37.0, i > 2);
                    }
                    None if i > 0 => glass::fade(ui.painter(), r, 0.0, g.accent, Color32::TRANSPARENT),
                    None => drop(ui.painter().rect_filled(r, 10.0, g.accent)),
                }
            })).inner {
                skin.cover = i;
            }
            ui.add_space(10.0);
            setting(ui, g, "Seek bar", "", 0.0, |_| {});
            let picked = skin.seek();
            if let Some(i) = ui.push_id("seek", |ui| tiles(ui, g, &["Line", "Capsule", "Wave"], picked, 160.0, 74.0, |ui, i, r| {
                track(ui, g, i, Rect::from_center_size(r.center(), vec2(r.width() - 40.0, 20.0)), 0.6, glass::seek(), i == picked);
            })).inner {
                skin.seek = i;
            }
            ui.add_space(10.0);
            setting(ui, g, "Cover colours", "The window takes the colours of the cover", 60.0, |ui| {
                g.switch(ui, &mut skin.colours, "Cover colours");
            });
        });
        section(ui, g, "Lyrics", |ui| {
            setting(ui, g, "Animation", "", 0.0, |_| {});
            if let Some(i) = ui.push_id("motion", |ui| tiles(ui, g, &MOTIONS, skin.motion.min(FOCUS), 120.0, 104.0, |ui, i, r| small_lyrics(ui, g, i, r))).inner {
                skin.motion = i;
            }
            ui.add_space(10.0);
            setting(ui, g, "Font", "", 0.0, |_| {});
            if let Some(i) = ui.push_id("font", |ui| tiles(ui, g, &FONTS, skin.font.min(FONTS.len() - 1), 120.0, 84.0, |ui, i, r| {
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "Aa", Skin { font: i, ..Default::default() }.face(26.0), g.text);
            })).inner {
                skin.font = i;
            }
            ui.add_space(10.0);
            setting(ui, g, "Text size", "", 230.0, |ui| slider(ui, g, &mut skin.size, SIZES, "", "Text size"));
            setting(ui, g, "Alignment", "", 230.0, |ui| {
                let mut at = usize::from(skin.centred);
                pick(ui, g, &["Left", "Centre"], &mut at);
                skin.centred = at == 1;
            });
        });
        section(ui, g, "Playback", |ui| {
            setting(ui, g, "Autoplay", "When the queue ends, songs like the last one go on", 60.0, |ui| {
                g.switch(ui, &mut self.tune.kept.autoplay, "Autoplay");
            });
        });
        if self.tune.on && settings_row(ui, g, icon::SETTINGS, "All settings", "Quality, sound, phone and the rest of MeeTube", false) {
            self.tune_leave_for(Page::Settings(""));
        }
    }
}
