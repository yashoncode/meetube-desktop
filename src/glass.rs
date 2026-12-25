//! A quiet window: the page sits straight on it, with a hint of the video's colours. Glass is for
//! what floats: the search field and the controls over the video, which blur what is behind them.
//! Schibsted Grotesk and the icons are bundled; Segoe UI and Nirmala UI (Indian scripts) stand
//! behind the font, then any font of the system's (eframe's `system_fonts`).

use std::sync::{Arc, RwLock};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::lang::tr;
use egui::{Color32, CornerRadius, FontFamily, FontId, Mesh, Painter, Pos2, Rect, Response, Sense, Shadow, Stroke, StrokeKind, TextStyle, Theme, Ui, WidgetInfo, Role, pos2, vec2};

/// MeeTube red.
pub const DEFAULT_ACCENT: [u8; 3] = [0xF2, 0x1F, 0x2B];

/// The accents Settings offers: red, violet, teal, orange, blue, green, pink, honey, pearl.
pub const SWATCHES: [[u8; 3]; 9] = [DEFAULT_ACCENT, [0x7C, 0x4D, 0xFF], [0x00, 0xA6, 0xA6], [0xFF, 0x8A, 0x00], [0x2F, 0x7C, 0xF6], [0x43, 0xA0, 0x47], [0xE9, 0x1E, 0x8C], [0xFF, 0xC3, 0x00], [0xF2, 0xF2, 0xF7]];

/// Text and icons on the accent, in both themes.
pub const INK: Color32 = Color32::from_rgb(0x0C, 0x0B, 0x0E);

/// Panels, cards and pictures, unless Settings has another: `radius`.
pub const RADIUS: f32 = 12.0;
/// Between panels, and from them to the window's edge.
pub const GAP: f32 = 8.0;

/// What Customization changes, for what draws without the settings at hand.
#[derive(Clone, Copy)]
pub struct Tune {
    pub radius: f32,
    /// The dark theme on pure black.
    pub black: bool,
    /// Less motion.
    pub still: bool,
    /// The controls over a video: 0 frosted, 1 see-through, 2 solid, 3 only a shadow.
    pub frost: usize,
    /// How far the frost blurs, in points.
    pub blur: f32,
    /// A card is at least this wide.
    pub card: f32,
    /// The played part of the seek bar; none follows the accent.
    pub seek: Option<[u8; 3]>,
    /// The place in `loader::NAMES`.
    pub loader: usize,
    /// The seek bar's: the place in `seekhead::THUMBS`, and whether it glows.
    pub thumb: usize,
    pub seek_glow: bool,
}

static TUNE: RwLock<Tune> = RwLock::new(Tune { radius: RADIUS, black: false, still: false, frost: 0, blur: 13.0, card: 300.0, seek: None, loader: 0, thumb: 0, seek_glow: true });

pub fn tune() -> Tune {
    *TUNE.read().unwrap()
}

/// `style` has to follow.
pub fn set_tune(t: Tune) {
    *TUNE.write().unwrap() = t;
}

pub fn radius() -> f32 {
    tune().radius
}

/// The played part of the seek bar.
pub fn seek() -> Color32 {
    tune().seek.map_or_else(accent, |[r, g, b]| Color32::from_rgb(r, g, b))
}

/// The accent in use (one window, so one global).
static ACCENT: AtomicU32 = AtomicU32::new(0xF2_1F_2B);

/// `rgb`, lightened until `INK` reads on it. Whether that changed the accent.
pub fn set_accent(rgb: [u8; 3]) -> bool {
    let [r, g, b] = readable(rgb);
    let v = u32::from_be_bytes([0, r, g, b]);
    ACCENT.swap(v, Ordering::Relaxed) != v
}

pub fn accent() -> Color32 {
    let [_, r, g, b] = ACCENT.load(Ordering::Relaxed).to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// The lightest touch of white that gets `INK` to 4.5:1 on `rgb`.
fn readable(rgb: [u8; 3]) -> [u8; 3] {
    let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let mut out = c;
    let mut t = 0.0;
    while contrast(INK, out) < 4.5 && t < 1.0 {
        t += 0.05;
        out = mix(c, Color32::WHITE, t);
    }
    [out.r(), out.g(), out.b()]
}

/// The most vivid colour of a picture, as an accent; none for a grey, black, white or empty one.
pub fn vivid(img: &egui::ColorImage) -> Option<[u8; 3]> {
    let chroma = |c: &Color32| c.r().max(c.g()).max(c.b()) - c.r().min(c.g()).min(c.b());
    let c = img.pixels.iter().filter(|c| c.a() == 255).max_by_key(|c| chroma(c)).filter(|c| chroma(c) >= 28)?;
    // A dark one is brightened before any white goes in, so it stays a colour.
    let k = (210.0 / c.r().max(c.g()).max(c.b()) as f32).max(1.0);
    Some(readable([c.r(), c.g(), c.b()].map(|v| (v as f32 * k).min(255.0) as u8)))
}

/// `a` turned `t` of the way to `b` (opaque colours).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// WCAG contrast of two opaque colours.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// MeeTube mobile's icons, white, tinted when painted.
#[derive(Clone, Copy)]
pub struct Icon(&'static str, &'static [u8]);

macro_rules! icons {
    ($($name:ident $file:literal)*) => {
        pub mod icon {
            use super::Icon;
            $(#[cfg_attr(not(windows), allow(dead_code))]
            pub const $name: Icon = Icon(concat!("bytes://", $file, ".svg"), include_bytes!(concat!("../assets/icons/", $file, ".svg")));)*
        }
    };
}
icons! {
    BACK "back"
    BOOKMARK "bookmark"
    BOOKMARK_FILL "bookmark_fill"
    CC "cc"
    CC_OFF "cc_off"
    CINEMA "cinema"
    CLOSE "close"
    COMMENT "comment"
    DISLIKE "dislike"
    DISLIKE_FILL "dislike_fill"
    DOWN "down"
    DOWNLOAD "download"
    EXPAND "expand"
    EXPLORE "explore"
    FILTER "filter"
    FORWARD "forward"
    FULLSCREEN "fullscreen"
    FULLSCREEN_EXIT "fullscreen_exit"
    HEART "heart"
    HEART_LINE "heart_line"
    HISTORY "history"
    GLOW "glow"
    HOME "home"
    HOME_FILL "home_fill"
    INFO "info"
    LANGUAGE "language"
    LIBRARY "library"
    LIKE "like"
    LIKE_FILL "like_fill"
    LYRICS "lyrics"
    MEETUBE "meetube"
    MEETUNE "meetune"
    MIC "mic"
    MINI "mini"
    MORE "more"
    MUTE "mute"
    NEXT "next"
    PALETTE "palette"
    PAUSE "pause"
    PHONE "phone"
    PIN "pin"
    PLAY "play"
    PLAYLIST "playlist"
    PREV "prev"
    QUEUE "queue"
    RAIL "rail"
    REPEAT "repeat"
    REPEAT_ONE "repeat_one"
    SEARCH "search"
    SETTINGS "settings"
    SHARE "share"
    SHAPES "shapes"
    SHORTS "shorts"
    SHORTS_FILL "shorts_fill"
    SHUFFLE "shuffle"
    SORT "sort"
    UP "up"
    SUBS "subs"
    SUBS_FILL "subs_fill"
    VOLUME "volume"
}

/// `icon` in `color`, `size` across.
pub fn paint_icon(ui: &Ui, icon: Icon, center: Pos2, size: f32, color: Color32) {
    egui::Image::from_bytes(icon.0, icon.1).tint(color).paint_at(ui, Rect::from_center_size(center, vec2(size, size)));
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// The colours of one theme.
#[derive(Clone, Copy)]
pub struct Glass {
    pub dark: bool,
    pub base: Color32,
    /// The panel's colour with nothing behind it: menus, and what floats over the page.
    pub solid: Color32,
    /// Buttons, cards and fields on a panel.
    pub surf: Color32,
    /// Those under the pointer, and the picked item of a list.
    pub hov: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub line: Color32,
    /// The edge where glass catches the light, along the top.
    pub rim: Color32,
    /// The light on glass, fading out downwards.
    pub sheen: Color32,
    /// For fills, with `INK` on them; too light for text on a light panel.
    pub accent: Color32,
}

pub fn of(dark: bool) -> Glass {
    let c = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let (w, k) = (Color32::from_white_alpha, Color32::from_black_alpha);
    if dark {
        let (base, solid) = if tune().black { (0x000000, 0x0E0E10) } else { (0x0E0E11, 0x18181C) };
        Glass { dark, base: c(base), solid: c(solid), surf: w(15), hov: w(26), text: c(0xF4F3F5), weak: c(0xBAB8C1), line: w(15), rim: w(30), sheen: w(9), accent: accent() }
    } else {
        Glass { dark, base: c(0xF7F7F9), solid: Color32::WHITE, surf: k(13), hov: k(24), text: c(0x17161A), weak: c(0x504E58), line: k(23), rim: w(235), sheen: w(90), accent: accent() }
    }
}

/// The colour the window takes from `px` of a picture: as much of it as the text over it can stand.
fn glow(g: &Glass, px: Color32) -> Color32 {
    let over = |top: Color32, base: Color32| mix(base, Color32::from_rgb(if g.dark { 255 } else { 0 }, if g.dark { 255 } else { 0 }, if g.dark { 255 } else { 0 }), top.a() as f32 / 255.0);
    let mut t = 0.46;
    loop {
        let c = mix(g.base, px, t);
        if t <= 0.02 || (contrast(g.weak, over(g.surf, c)) >= 4.5 && contrast(g.text, over(g.hov, c)) >= 4.5) {
            return c;
        }
        t -= 0.02;
    }
}

/// The picture's cells the window's light is made of.
const CELLS: [usize; 2] = [16, 9];
const COUNT: usize = CELLS[0] * CELLS[1];

/// The window itself: the base, lit by a picture blurred across it, that eases into the next one.
pub struct Backdrop {
    rect: Option<Rect>,
    base: Color32,
    cells: [[f32; 3]; COUNT],
    /// The video the light comes from: strongest round it, gone further off. None: all over.
    from: Option<Rect>,
}

impl Default for Backdrop {
    fn default() -> Self {
        Self { rect: None, base: Color32::BLACK, cells: [[0.0; 3]; COUNT], from: None }
    }
}

impl Backdrop {
    /// Moves toward `picture`, most of the way in `ease` seconds, and paints over `rect`.
    pub fn show(&mut self, ui: &Ui, g: &Glass, rect: Rect, picture: Option<&egui::ColorImage>, from: Option<Rect>, ease: f32) {
        let to = picture.filter(|i| i.size[0] * i.size[1] > 1).map_or([g.base; COUNT], |i| soft(i).map(|c| glow(g, c)));
        let to = to.map(|c| [c.r(), c.g(), c.b()].map(f32::from));
        let far = self.cells.iter().flatten().zip(to.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        // Another theme is there at once.
        if self.rect.is_none() || self.base != g.base || far < 1.0 || tune().still {
            self.cells = to;
        } else {
            let step = 1.0 - (-ui.input(|i| i.stable_dt.min(0.1)) * 2.0 / ease).exp();
            for (a, b) in self.cells.iter_mut().flatten().zip(to.iter().flatten()) {
                *a += (b - *a) * step;
            }
            ui.ctx().request_repaint();
        }
        (self.rect, self.base, self.from) = (Some(rect), g.base, from);
        if self.cells.iter().all(|c| *c == [g.base.r(), g.base.g(), g.base.b()].map(f32::from)) {
            ui.painter().rect_filled(rect, 0.0, g.base);
            return;
        }
        const COLS: u32 = 48;
        const ROWS: u32 = 32;
        let mut m = Mesh::default();
        for y in 0..=ROWS {
            for x in 0..=COLS {
                let at = pos2(egui::lerp(rect.x_range(), x as f32 / COLS as f32), egui::lerp(rect.y_range(), y as f32 / ROWS as f32));
                m.colored_vertex(at, self.at(at));
                if x > 0 && y > 0 {
                    let k = y * (COLS + 1) + x;
                    m.add_triangle(k - COLS - 2, k - COLS - 1, k);
                    m.add_triangle(k - COLS - 2, k, k - 1);
                }
            }
        }
        ui.painter().add(m);
    }

    /// Rounds off what was just painted at `rect`, by painting itself back over the corners.
    pub fn round(&self, p: &Painter, rect: Rect) {
        let mut m = Mesh::default();
        let radius = radius();
        for (corner, x, y) in [(rect.left_top(), 1.0, 1.0), (rect.right_top(), -1.0, 1.0), (rect.right_bottom(), -1.0, -1.0), (rect.left_bottom(), 1.0, -1.0)] {
            const N: u32 = 8;
            let first = m.vertices.len() as u32;
            m.colored_vertex(corner, self.at(corner));
            for i in 0..=N {
                let (s, c) = (i as f32 / N as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
                let at = corner + vec2(x * radius * (1.0 - s), y * radius * (1.0 - c));
                m.colored_vertex(at, self.at(at));
                if i > 0 {
                    m.add_triangle(first, first + i, first + i + 1);
                }
            }
        }
        p.add(m);
    }

    /// Eases what scrolls out at the top of `rect` away, rather than cutting it off.
    pub fn fade_top(&self, p: &Painter, rect: Rect) {
        let mut m = Mesh::default();
        const COLS: u32 = 32;
        for i in 0..=COLS {
            let at = pos2(egui::lerp(rect.x_range(), i as f32 / COLS as f32), rect.top());
            m.colored_vertex(at, self.at(at));
            m.colored_vertex(at + vec2(0.0, 14.0), Color32::TRANSPARENT);
            if i > 0 {
                let k = 2 * i;
                m.add_triangle(k - 2, k, k - 1);
                m.add_triangle(k, k + 1, k - 1);
            }
        }
        p.add(m);
    }

    /// Its colour along the window's top edge, as one.
    #[cfg(windows)]
    pub fn top(&self) -> Color32 {
        let Some(rect) = self.rect else { return self.base };
        const N: usize = 16;
        let mut sum = [0; 3];
        for i in 0..=N {
            let c = self.at(pos2(egui::lerp(rect.x_range(), i as f32 / N as f32), rect.top()));
            for (s, v) in sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
                *s += v as usize;
            }
        }
        let [r, g, b] = sum.map(|s| (s / (N + 1)) as u8);
        Color32::from_rgb(r, g, b)
    }

    /// Its colour at a point of the window.
    fn at(&self, p: Pos2) -> Color32 {
        let Some(rect) = self.rect else { return self.base };
        let on = self.from.unwrap_or(rect);
        let cell = |t: f32, n: usize| {
            let x = (t.clamp(0.0, 1.0) * n as f32 - 0.5).clamp(0.0, n as f32 - 1.0);
            (x as usize, (x as usize + 1).min(n - 1), x.fract())
        };
        let (x0, x1, fx) = cell((p.x - on.left()) / on.width(), CELLS[0]);
        let (y0, y1, fy) = cell((p.y - on.top()) / on.height(), CELLS[1]);
        // How far the light has come, over about a third of the window.
        let left = self.from.map_or(1.0, |r| (-(r.distance_to_pos(p) / (rect.height() * 0.34)).powi(2)).exp());
        let base = [self.base.r(), self.base.g(), self.base.b()].map(f32::from);
        let [r, g, b] = std::array::from_fn(|i| {
            let row = |y: usize| egui::lerp(self.cells[y * CELLS[0] + x0][i]..=self.cells[y * CELLS[0] + x1][i], fx);
            egui::lerp(base[i]..=egui::lerp(row(y0)..=row(y1), fy), left).round() as u8
        });
        Color32::from_rgb(r, g, b)
    }
}

/// `img` as the window's cells: blurred, its colours a little stronger.
fn soft(img: &egui::ColorImage) -> [Color32; COUNT] {
    let [w, h] = img.size;
    std::array::from_fn(|i| {
        let (x, y) = ((i % CELLS[0]) * w / CELLS[0], (i / CELLS[0]) * h / CELLS[1]);
        let mut sum = [0.0f32; 3];
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = img[(x.saturating_add_signed(dx).min(w - 1), y.saturating_add_signed(dy).min(h - 1))];
                for (s, v) in sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
                    *s += v as f32 / 9.0;
                }
            }
        }
        let grey = sum.iter().sum::<f32>() / 3.0;
        let [r, g, b] = sum.map(|v| (grey + (v - grey) * 1.5).clamp(0.0, 255.0) as u8);
        Color32::from_rgb(r, g, b)
    })
}

/// A rounded rectangle fading from `top` to `bottom`.
pub fn fade(p: &Painter, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    p.add(fade_mesh(rect, radius, top, bottom));
}

fn fade_mesh(rect: Rect, radius: f32, top: Color32, bottom: Color32) -> Mesh {
    const ROWS: u32 = 20;
    let radius = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let mut m = Mesh::default();
    for i in 0..=ROWS {
        // Rows close up toward both ends, where the corners curve.
        let t = (1.0 - (i as f32 / ROWS as f32 * std::f32::consts::PI).cos()) / 2.0;
        let y = rect.top() + rect.height() * t;
        let dy = (radius - (y - rect.top())).max(radius - (rect.bottom() - y)).max(0.0);
        let inset = radius - (radius * radius - dy * dy).max(0.0).sqrt();
        let c = top.lerp_to_gamma(bottom, t);
        m.colored_vertex(pos2(rect.left() + inset, y), c);
        m.colored_vertex(pos2(rect.right() - inset, y), c);
        if i > 0 {
            let k = 2 * i;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    m
}

/// Frosted glass over the video (`tex`, drawn at `video`): what is behind it blurred, a smoky
/// tint that keeps white readable, a sheen and a lit rim. Without a picture, the tint alone.
/// Settings can have it see-through, solid, or only a shadow.
pub fn frost(p: &Painter, video: Option<(egui::TextureId, Rect)>, rect: Rect, radius: f32) {
    let t = tune();
    let video = video.filter(|_| t.frost == 0);
    match t.frost {
        2 => {
            p.rect_filled(rect, radius, Color32::from_rgb(24, 24, 28));
            return;
        }
        3 => {
            let inner = rect.shrink(rect.height() * 0.2);
            p.add(Shadow { offset: [0, 0], blur: 22, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(inner, radius));
            return;
        }
        _ => {}
    }
    if let Some((tex, v)) = video {
        // The picture drawn over itself, each copy a little aside: their average is the blur.
        const TAPS: u32 = 20;
        for i in 0..TAPS {
            let d = egui::Vec2::angled(i as f32 * 2.4) * t.blur * ((i as f32 + 0.5) / TAPS as f32).sqrt();
            let uv = |q: Pos2| pos2(((q.x + d.x - v.left()) / v.width()).clamp(0.0, 1.0), ((q.y + d.y - v.top()) / v.height()).clamp(0.0, 1.0));
            p.add(egui::epaint::RectShape::filled(rect, radius, Color32::from_white_alpha((255.0 / (i + 1) as f32).round() as u8)).with_texture(tex, Rect::from_min_max(uv(rect.min), uv(rect.max))));
        }
    }
    smoke(p, rect, radius, Color32::from_black_alpha(if video.is_some() { 115 } else { 150 }));
}

/// The pill under a label on a picture. `soft` is the picture's few pixels, the part of them under
/// the pill, and how far it has faded in: one quad, as there can be dozens on a page.
pub fn pill(p: &Painter, soft: Option<(egui::TextureId, Rect, f32)>, rect: Rect, live: bool) {
    let r = rect.height() / 2.0;
    let mut clear = 0.0;
    if let Some((tex, uv, t)) = soft {
        clear = t;
        p.add(egui::epaint::RectShape::filled(rect, r, Color32::WHITE.gamma_multiply(t)).with_texture(tex, uv));
    }
    smoke(p, rect, r, if live { Color32::from_rgba_unmultiplied(211, 47, 47, 204) } else { Color32::from_black_alpha(egui::lerp(150.0..=64.0, clear) as u8) });
    p.rect_stroke(rect, r, Stroke::new(1.0, Color32::from_white_alpha(40)), StrokeKind::Inside);
}

/// A tint, the light on it and its rim.
fn smoke(p: &Painter, rect: Rect, radius: f32, tint: Color32) {
    p.rect_filled(rect, radius, tint);
    fade(p, rect, radius, Color32::from_white_alpha(16), Color32::from_white_alpha(4));
    rim(p, rect, radius, Color32::from_white_alpha(18), Color32::from_white_alpha(40));
}

/// A hairline edge, `lit` along the top.
fn rim(p: &Painter, rect: Rect, radius: f32, line: Color32, lit: Color32) {
    p.rect_stroke(rect, radius, Stroke::new(1.0, line), StrokeKind::Inside);
    let top = rect.with_max_y(rect.top() + radius.clamp(6.0, 14.0).min(rect.height() / 2.0));
    p.with_clip_rect(top.intersect(p.clip_rect())).rect_stroke(rect, radius, Stroke::new(1.0, lit), StrokeKind::Inside);
}

impl Glass {
    pub fn of(ui: &Ui) -> Self {
        of(ui.visuals().dark_mode)
    }

    /// Glass: `fill`, the light on it, the rim.
    pub fn glass(&self, p: &Painter, rect: Rect, radius: f32, fill: Color32) {
        p.rect_filled(rect, radius, fill);
        fade(p, rect.with_max_y(rect.top() + rect.height().min(90.0)), radius, self.sheen, Color32::TRANSPARENT);
        rim(p, rect, radius, self.line, self.rim);
    }

    /// `ink` faintly over what is hovered or pressed, and a ring round what the keyboard is on.
    pub fn state(&self, p: &Painter, rect: Rect, r: impl Into<CornerRadius>, ink: Color32, resp: &Response) {
        let r = r.into();
        if resp.hovered() {
            p.rect_filled(rect, r, ink.gamma_multiply(if resp.is_pointer_button_down_on() { 0.14 } else { 0.08 }));
        }
        if resp.has_focus() {
            p.rect_stroke(rect, r, Stroke::new(2.0, self.text), StrokeKind::Inside);
        }
    }

    /// A round icon button; `on` gives it a surface. `tip` names it.
    pub fn icon_button(&self, ui: &mut Ui, icon: Icon, size: f32, on: bool, tip: &str) -> Response {
        let tip = tr(tip);
        let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        if on {
            // Not a rounded rectangle: at some places those show a seam.
            ui.painter().circle_filled(rect.center(), size / 2.0, self.hov);
        }
        self.state(ui.painter(), rect, size / 2.0, self.text, &resp);
        paint_icon(ui, icon, rect.center(), (size * 0.5).round(), self.text);
        named(resp, tip).on_hover_text(tip)
    }

    /// A button in `rect`: icon and label in `ink` on `fill`.
    fn button_at(&self, ui: &Ui, rect: Rect, resp: &Response, icon: Option<Icon>, label: &str, fill: Color32, ink: Color32, r: CornerRadius) {
        let p = ui.painter();
        p.rect_filled(rect, r, fill);
        self.state(p, rect, r, ink, resp);
        let galley = p.layout_no_wrap(label.to_owned(), semibold(14.0), ink);
        let mut x = rect.center().x - (galley.size().x + if icon.is_some() { 28.0 } else { 0.0 }) / 2.0;
        if let Some(i) = icon {
            paint_icon(ui, i, pos2(x + 10.0, rect.center().y), 20.0, ink);
            x += 28.0;
        }
        p.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
    }

    /// A quiet button.
    pub fn tonal(&self, ui: &mut Ui, icon: Option<Icon>, label: &str) -> Response {
        let label = tr(label);
        let w = ui.painter().layout_no_wrap(label.to_owned(), semibold(14.0), self.text).size().x + if icon.is_some() { 28.0 } else { 0.0 } + 36.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
        self.button_at(ui, rect, &resp, icon, label, self.surf, self.text, CornerRadius::same(22));
        named(resp, label)
    }

    /// The one button on a page that matters most.
    pub fn main(&self, ui: &mut Ui, label: &str) -> Response {
        let label = tr(label);
        let w = ui.painter().layout_no_wrap(label.to_owned(), semibold(14.0), self.text).size().x + 36.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
        self.button_at(ui, rect, &resp, None, label, self.text, self.base, CornerRadius::same(22));
        named(resp, label)
    }

    /// The page's main button, on the accent.
    pub fn filled(&self, ui: &mut Ui, icon: Icon, label: &str) -> Response {
        let label = tr(label);
        let w = ui.painter().layout_no_wrap(label.to_owned(), semibold(14.0), INK).size().x + 28.0 + 36.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
        self.button_at(ui, rect, &resp, Some(icon), label, self.accent, INK, CornerRadius::same(22));
        named(resp, label)
    }

    /// The width of the half of `connected` that says `label`.
    pub fn connected_w(&self, ui: &Ui, label: &str) -> f32 {
        ui.painter().layout_no_wrap(label.to_owned(), semibold(14.0), self.text).size().x + 28.0 + 32.0
    }

    /// Two buttons joined into one, a hairline between: each is (icon, label, tooltip).
    pub fn connected(&self, ui: &mut Ui, items: [(Icon, &str, &str); 2]) -> [Response; 2] {
        let ws = items.map(|(_, l, _)| self.connected_w(ui, l));
        let (rect, _) = ui.allocate_exact_size(vec2(ws[0] + ws[1], 44.0), Sense::hover());
        let (left, right) = rect.split_left_right_at_x(rect.left() + ws[0]);
        let corners = [CornerRadius { nw: 22, sw: 22, ne: 0, se: 0 }, CornerRadius { nw: 0, sw: 0, ne: 22, se: 22 }];
        let out = [0, 1].map(|i| {
            let (icon, label, tip) = (items[i].0, items[i].1, tr(items[i].2));
            let half = [left, right][i];
            let resp = ui.interact(half, ui.scope_id().with(("connected", i)), Sense::click());
            self.button_at(ui, half, &resp, Some(icon), label, self.surf, self.text, corners[i]);
            named(resp, tip).on_hover_text(tip)
        });
        ui.painter().vline(left.right(), rect.shrink2(vec2(0.0, 12.0)).y_range(), Stroke::new(1.0, self.line));
        out
    }

    /// A switch: outlined with a small thumb when off, the accent when on.
    pub fn switch(&self, ui: &mut Ui, on: &mut bool, label: &str) -> Response {
        let (rect, mut resp) = ui.allocate_exact_size(vec2(48.0, 28.0), Sense::click());
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool(resp.id, *on);
        let p = ui.painter();
        p.rect_filled(rect, 14.0, if *on { self.accent } else { self.surf });
        if !*on {
            p.rect_stroke(rect, 14.0, Stroke::new(1.5, self.weak), StrokeKind::Inside);
        }
        self.state(p, rect, 14.0, self.text, &resp);
        let knob = pos2(egui::lerp(rect.left() + 14.0..=rect.right() - 14.0, t), rect.center().y);
        p.circle_filled(knob, egui::lerp(7.0..=10.0, t), if *on { INK } else { self.weak });
        let on = *on;
        resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, tr(label)));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// Options side by side, the picked one on a pill. The one picked, when it changes.
    pub fn track(&self, ui: &mut Ui, options: &[&str], picked: usize) -> Option<usize> {
        let ws: Vec<f32> = options.iter().map(|o| ui.painter().layout_no_wrap(tr(o).to_owned(), semibold(14.0), self.text).size().x + 28.0).collect();
        let (rect, _) = ui.allocate_exact_size(vec2(ws.iter().sum::<f32>(), 36.0), Sense::hover());
        let mut x = rect.left();
        let mut out = None;
        for (i, w) in ws.into_iter().enumerate() {
            let seg = Rect::from_min_size(pos2(x, rect.top()), vec2(w, 36.0));
            let resp = ui.interact(seg, ui.scope_id().with(("track", options[i])), Sense::click());
            let on = i == picked;
            if on {
                ui.painter().rect_filled(seg, 18.0, self.hov);
            }
            let ink = if on || resp.hovered() { self.text } else { self.weak };
            self.state(ui.painter(), seg, 18.0, ink, &resp);
            ui.painter().text(seg.center(), egui::Align2::CENTER_CENTER, tr(options[i]), semibold(14.0), ink);
            resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, tr(options[i])));
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                out = Some(i);
            }
            x = seg.right();
        }
        out
    }
}

/// A click target's name for screen readers, and the hand over it.
pub fn named(resp: Response, name: &str) -> Response {
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr(name)));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The largest font file taken, as on mobile: those with Chinese run to 20 MB.
const FONT_MAX: u64 = 30 << 20;

/// The user's font file, if it is one that can be drawn with (egui panics over one that isn't).
pub fn font_file(path: &std::path::Path) -> Result<Vec<u8>, &'static str> {
    use skrifa::MetadataProvider;
    let meta = std::fs::metadata(path).map_err(|_| "The font file isn't there any more")?;
    if !meta.is_file() || meta.len() > FONT_MAX {
        return Err("A font file can be 30 MB at most");
    }
    let bytes = std::fs::read(path).map_err(|_| "The font file can't be read")?;
    let draws = skrifa::FontRef::from_index(&bytes, 0).is_ok_and(|f| {
        let outlines = f.outline_glyphs();
        f.metrics(skrifa::instance::Size::unscaled(), skrifa::instance::LocationRef::default()).units_per_em > 0 && "Aa0".chars().all(|c| f.charmap().map(c).is_some_and(|g| outlines.get(g).is_some()))
    });
    if draws { Ok(bytes) } else { Err("That file isn't a font with letters in it (TTF or OTF)") }
}

/// `pick`: 0 Schibsted Grotesk, bundled in three weights, 1 the system's own, 2 the font in
/// `file`; the system's fonts stand behind it. What is wrong with the file, the bundled font then.
pub fn fonts(ctx: &egui::Context, pick: usize, file: &str) -> Result<(), &'static str> {
    let own = if pick == 2 { font_file(file.as_ref()).map(Some) } else { Ok(None) };
    let mut defs = egui::FontDefinitions::default();
    let mut rest = Vec::new();
    #[cfg(windows)]
    for (name, files) in [("ui", ["segoeui.ttf", ""]), ("indic", ["Nirmala.ttc", "NirmalaUI.ttf"]), ("thai", ["LeelawUI.ttf", ""]), ("han", ["msyh.ttc", ""]), ("hangul", ["malgun.ttf", ""])] {
        if let Some(bytes) = files.iter().find_map(|f| std::fs::read(std::path::Path::new(r"C:\Windows\Fonts").join(f)).ok()) {
            defs.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            rest.push(name.to_owned());
        }
    }
    rest.extend(defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    for (family, name, bytes) in [
        (FontFamily::Proportional, "sg400", &include_bytes!("../assets/fonts/SchibstedGrotesk-400.ttf")[..]),
        (FontFamily::Name("semibold".into()), "sg600", &include_bytes!("../assets/fonts/SchibstedGrotesk-600.ttf")[..]),
        (FontFamily::Name("bold".into()), "sg700", &include_bytes!("../assets/fonts/SchibstedGrotesk-700.ttf")[..]),
    ] {
        let system = [("sg400", "segoeui.ttf"), ("sg600", "seguisb.ttf"), ("sg700", "segoeuib.ttf")].into_iter().find(|s| s.0 == name && pick == 1).and_then(|s| std::fs::read(std::path::Path::new(r"C:\Windows\Fonts").join(s.1)).ok());
        let mut font = match &own {
            Ok(Some(bytes)) => egui::FontData::from_owned(bytes.clone()),
            _ => system.map_or_else(|| egui::FontData::from_static(bytes), egui::FontData::from_owned),
        };
        // One file has every weight when it is a variable font.
        if let Some(axis) = font.variation_axes().iter().find(|a| a.tag == egui::epaint::text::Tag::new(b"wght")) {
            let weight = name[2..].parse().unwrap_or(400.0);
            font.tweak.coords.push(b"wght", axis.range.clamp(weight));
        }
        defs.font_data.insert(name.to_owned(), Arc::new(font));
        defs.families.insert(family, std::iter::once(name.to_owned()).chain(rest.iter().cloned()).collect());
    }
    // The lyrics' fonts; one that isn't here is the app's own.
    let fonts = LYRIC_FONTS.map(|(name, files, axes)| {
        let data = files.iter().find_map(|f| std::fs::read(f).ok()).map(|bytes| {
            let mut font = egui::FontData::from_owned(bytes);
            for (tag, v) in axes {
                if let Some(axis) = font.variation_axes().iter().find(|a| a.tag == egui::epaint::text::Tag::new(tag)) {
                    font.tweak.coords.push(*tag, axis.range.clamp(*v));
                }
            }
            font
        });
        (name, data)
    });
    for (name, data) in fonts {
        let own = data.map(|d| {
            defs.font_data.insert(name.to_owned(), Arc::new(d));
            name.to_owned()
        });
        defs.families.insert(FontFamily::Name(name.into()), own.into_iter().chain(["sg700".to_owned()]).chain(rest.iter().cloned()).collect());
    }
    ctx.set_fonts(defs);
    own.map(|_| ())
}

/// A lyrics font: its family, the first of its files that is there, and the axes it is set to.
type LyricFont = (&'static str, &'static [&'static str], &'static [(&'static [u8; 4], f32)]);
/// The lyrics' fonts after the app's own, from what Windows, macOS and most Linux systems have.
pub const LYRIC_FONTS: [LyricFont; 4] = [
    ("lyrics-serif", &[r"C:\Windows\Fonts\georgiab.ttf", "/System/Library/Fonts/Supplemental/Georgia Bold.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf"], &[]),
    ("lyrics-condensed", &[r"C:\Windows\Fonts\bahnschrift.ttf", "/System/Library/Fonts/Supplemental/Arial Narrow Bold.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed-Bold.ttf"], &[(b"wdth", 75.0), (b"wght", 700.0)]),
    ("lyrics-mono", &[r"C:\Windows\Fonts\consolab.ttf", "/System/Library/Fonts/Supplemental/Courier New Bold.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"], &[]),
    ("lyrics-hand", &[r"C:\Windows\Fonts\segoeprb.ttf", "/System/Library/Fonts/Supplemental/Bradley Hand Bold.ttf"], &[]),
];

pub fn style(ctx: &egui::Context) {
    let t = tune();
    let menu = (t.radius + 2.0).min(14.0) as u8;
    for theme in [Theme::Dark, Theme::Light] {
        let g = of(theme == Theme::Dark);
        ctx.style_mut_of(theme, |s| {
            for (style, font) in [
                (TextStyle::Body, FontId::proportional(14.0)),
                (TextStyle::Button, FontId::proportional(14.0)),
                (TextStyle::Small, FontId::proportional(12.0)),
                (TextStyle::Heading, bold(24.0)),
            ] {
                s.text_styles.insert(style, font);
            }
            s.spacing.button_padding = vec2(14.0, 7.0);
            s.spacing.item_spacing = vec2(10.0, 8.0);
            s.spacing.interact_size.y = 32.0;
            (s.animation_time, s.scroll_animation) = if t.still { (0.0, egui::style::ScrollAnimation::none()) } else { (0.2, Default::default()) };
            let v = &mut s.visuals;
            v.panel_fill = Color32::TRANSPARENT;
            v.window_fill = g.solid;
            v.window_stroke = Stroke::new(1.0, g.rim.gamma_multiply(if g.dark { 0.7 } else { 0.0 }));
            v.window_corner_radius = menu.into();
            v.menu_corner_radius = menu.into();
            v.window_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if g.dark { 120 } else { 40 }) };
            v.popup_shadow = v.window_shadow;
            v.extreme_bg_color = g.surf;
            v.text_edit_bg_color = Some(g.surf);
            v.faint_bg_color = g.hov;
            v.weak_text_color = Some(g.weak);
            v.selection.bg_fill = g.accent;
            v.selection.stroke = Stroke::new(1.0, INK);
            v.hyperlink_color = g.text;
            v.widgets.noninteractive.fg_stroke.color = g.text;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, g.line);
            for (w, fill) in [(&mut v.widgets.inactive, g.surf), (&mut v.widgets.hovered, g.hov), (&mut v.widgets.active, g.hov), (&mut v.widgets.open, g.hov)] {
                w.bg_fill = fill;
                w.weak_bg_fill = fill;
                w.bg_stroke = Stroke::new(1.0, g.line);
                w.corner_radius = menu.min(8).into();
                w.fg_stroke.color = g.text;
                w.expansion = 0.0;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(px: &[[u8; 3]]) -> egui::ColorImage {
        egui::ColorImage::new([px.len(), 1], px.iter().map(|c| Color32::from_rgb(c[0], c[1], c[2])).collect())
    }

    fn over(top: Color32, base: Color32) -> Color32 {
        let k = 1.0 - top.a() as f32 / 255.0;
        let c = |t: u8, b: u8| (t as f32 + b as f32 * k).round().min(255.0) as u8;
        Color32::from_rgb(c(top.r(), base.r()), c(top.g(), base.g()), c(top.b(), base.b()))
    }

    #[test]
    fn text_reads_on_every_accent() {
        let videos = [vec![[200, 20, 20], [90, 90, 90]], vec![[40, 0, 0]], vec![[0, 0, 255]]].map(|px| vivid(&img(&px)).unwrap());
        for rgb in SWATCHES.into_iter().chain([[0, 0, 0], [255, 255, 255]]).map(readable).chain(videos) {
            let c = contrast(INK, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            assert!(c >= 4.5, "{rgb:?}: {c:.2}");
        }
        // On glass over the brightest and the darkest picture there can be.
        for g in [of(true), of(false)] {
            for px in [Color32::WHITE, Color32::BLACK] {
                let panel = glow(&g, px);
                for (name, ink, on) in [("text", g.text, over(g.hov, panel)), ("weak", g.weak, over(g.surf, panel)), ("weak on panel", g.weak, panel)] {
                    let c = contrast(ink, on);
                    assert!(c >= 4.5, "dark={} {name} over {px:?}: {c:.2}", g.dark);
                }
            }
        }
    }

    #[test]
    fn the_light_is_the_pictures_and_fades_away_from_the_video() {
        let picture = egui::ColorImage::new([2, 1], vec![Color32::from_rgb(220, 0, 0), Color32::from_rgb(0, 0, 220)]);
        let (g, rect) = (of(true), Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0)));
        let mut b = Backdrop { rect: Some(rect), base: g.base, ..Default::default() };
        b.cells = soft(&picture).map(|c| glow(&g, c)).map(|c| [c.r(), c.g(), c.b()].map(f32::from));
        let (l, r) = (b.at(pos2(5.0, 300.0)), b.at(pos2(995.0, 300.0)));
        assert!(l.r() > l.b() + 20 && r.b() > r.r() + 20, "{l:?} {r:?}");
        b.from = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 170.0)));
        assert!(b.at(pos2(5.0, 175.0)).r() > g.base.r() + 40);
        assert_eq!(b.at(pos2(995.0, 595.0)), g.base);
    }

    #[test]
    fn only_a_font_is_taken_for_one() {
        let dir = std::env::temp_dir().join(format!("meetube-font-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let whole = include_bytes!("../assets/fonts/SchibstedGrotesk-400.ttf");
        let takes = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            font_file(&dir.join(name)).is_ok()
        };
        assert!(takes("whole.ttf", whole));
        assert!(!takes("cut.ttf", &whole[..whole.len() / 3]));
        assert!(!takes("text.ttf", b"not a font at all"));
        assert!(!takes("empty.ttf", b""));
        assert!(font_file(&dir).is_err() && font_file(&dir.join("gone.ttf")).is_err());
        // Refused, the bundled font is there all the same.
        let ctx = egui::Context::default();
        assert!(fonts(&ctx, 2, dir.join("cut.ttf").to_str().unwrap()).is_err());
        ctx.run_ui(Default::default(), |ui| {
            ui.label(egui::RichText::new("Aa").font(bold(20.0)));
        }).textures_delta.clear();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Comments come in every script. On Linux it takes the fonts-noto packages.
    #[test]
    #[ignore = "depends on the fonts of this computer"]
    fn the_systems_fonts_draw_every_script() {
        let ctx = egui::Context::default();
        ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        fonts(&ctx, 0, "").unwrap();
        ctx.run_ui(Default::default(), |ui| {
            for font in [FontId::proportional(14.0), semibold(14.0), bold(14.0)] {
                let missing: String = "മதहతಕবગਸกعא日这한".chars().filter(|c| !ui.fonts_mut(|f| f.has_glyph(&font, *c))).collect();
                assert!(missing.is_empty(), "{font:?}: {missing}");
            }
        }).textures_delta.clear();
    }

    #[test]
    fn vivid_picks_the_colour_and_leaves_grey_alone() {
        let red = vivid(&img(&[[200, 20, 20], [90, 90, 90], [60, 60, 70]])).unwrap();
        assert!(red[0] > red[1] && red[0] > red[2], "{red:?}");
        for grey in [vec![[0, 0, 0]], vec![[255, 255, 255]], vec![[120, 122, 118]], vec![]] {
            assert_eq!(vivid(&img(&grey)), None, "{grey:?}");
        }
        // What a failed fetch sends.
        assert_eq!(vivid(&egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT])), None);
    }
}
