//! The liquid glass look: translucent panels with a hairline rim lit along the top and a soft
//! shadow, floating over a soft colourful backdrop (the video's own colours while watching).
//! Fonts and icons are the system's (Segoe UI, Segoe Fluent Icons): nothing bundled.

use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use egui::{Color32, CornerRadius, FontFamily, FontId, Mesh, Painter, Pos2, Rect, Response, RichText, Sense, Shadow, Stroke, StrokeKind, TextStyle, Theme, Ui, pos2, vec2};

/// MeeTube red.
pub const DEFAULT_ACCENT: [u8; 3] = [0xF2, 0x1F, 0x2B];

/// The accents Settings offers: red, violet, teal, orange, blue, green, pink.
pub const SWATCHES: [[u8; 3]; 7] = [DEFAULT_ACCENT, [0x7C, 0x4D, 0xFF], [0x00, 0xA6, 0xA6], [0xFF, 0x8A, 0x00], [0x2F, 0x7C, 0xF6], [0x43, 0xA0, 0x47], [0xE9, 0x1E, 0x8C]];

/// The accent the user picked (one window, so one global).
static ACCENT: AtomicU32 = AtomicU32::new(0xF2_1F_2B);

pub fn set_accent(rgb: [u8; 3]) {
    ACCENT.store(u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]), Ordering::Relaxed);
}

pub fn accent() -> Color32 {
    let [_, r, g, b] = ACCENT.load(Ordering::Relaxed).to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// Material's tonal roles from one accent: the container (the accent mixed into the surface,
/// a little see-through) and the colour of text and icons on it, kept at 4.5:1 or better.
pub fn tones(accent: Color32, dark: bool) -> (Color32, Color32) {
    let base = of_accent(dark, Color32::BLACK).base;
    let surface = if dark { Color32::from_rgb(44, 42, 50) } else { Color32::WHITE };
    let container = mix(surface, accent, if dark { 0.30 } else { 0.22 }).gamma_multiply(if dark { 0.86 } else { 0.9 });
    let shown = over(container, base);
    let toward = if dark { Color32::WHITE } else { Color32::BLACK };
    let mut t = 0.35;
    let mut on = mix(accent, toward, t);
    while contrast(on, shown) < 4.5 && t < 1.0 {
        t += 0.05;
        on = mix(accent, toward, t);
    }
    (container, on)
}

/// `a` turned `t` of the way to `b` (opaque colours).
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// `top` (premultiplied, maybe see-through) painted over opaque `base`.
pub fn over(top: Color32, base: Color32) -> Color32 {
    let k = 1.0 - top.a() as f32 / 255.0;
    let c = |t: u8, b: u8| (t as f32 + b as f32 * k).round().min(255.0) as u8;
    Color32::from_rgb(c(top.r(), base.r()), c(top.g(), base.g()), c(top.b(), base.b()))
}

/// WCAG contrast of two opaque colours.
fn contrast(a: Color32, b: Color32) -> f32 {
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

pub mod icon {
    pub const HOME: &str = "\u{E80F}";
    pub const HOME_FILL: &str = "\u{EA8A}";
    pub const SEARCH: &str = "\u{E721}";
    pub const BACK: &str = "\u{E72B}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const PLAY: &str = "\u{F5B0}";
    pub const PAUSE: &str = "\u{F8AE}";
    pub const NEXT: &str = "\u{F8AD}";
    pub const FULL: &str = "\u{E740}";
    pub const EXIT_FULL: &str = "\u{E73F}";
    pub const VOLUME: &str = "\u{E767}";
    pub const MUTE: &str = "\u{E74F}";
    pub const LIKE: &str = "\u{E8E1}";
    pub const DISLIKE: &str = "\u{E8E0}";
    pub const SHARE: &str = "\u{E72D}";
    pub const SAVE: &str = "\u{E734}";
    pub const SAVED: &str = "\u{E735}";
    pub const CC: &str = "\u{E7F0}";
    pub const CLOSE: &str = "\u{E711}";
    pub const GLOBE: &str = "\u{E774}";
    pub const COMMENT: &str = "\u{E90A}";
    pub const SUN: &str = "\u{E706}";
    pub const MOON: &str = "\u{E708}";
    pub const SKIP: &str = "\u{EB9D}";
}

pub fn icon(glyph: &str, size: f32) -> RichText {
    RichText::new(glyph).family(FontFamily::Name("icons".into())).size(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// The colours of one theme.
#[derive(Clone, Copy)]
pub struct Glass {
    pub dark: bool,
    pub base: Color32,
    pub fill: Color32,
    pub hover: Color32,
    /// The selected tab or chip, a lens on the glass.
    pub lens: Color32,
    pub edge: Color32,
    pub rim: Color32,
    pub shadow: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    /// The accent mixed into the surface: the current page's pill, the picked chip.
    pub container: Color32,
    /// Text and icons on `container`.
    pub on_container: Color32,
}

pub fn of(dark: bool) -> Glass {
    let accent = accent();
    let (container, on_container) = tones(accent, dark);
    Glass { accent, container, on_container, ..of_accent(dark, accent) }
}

fn of_accent(dark: bool, accent: Color32) -> Glass {
    let c = Color32::from_rgba_unmultiplied;
    let (container, on_container) = (accent, Color32::WHITE);
    if dark {
        Glass {
            dark,
            base: Color32::from_rgb(9, 9, 13),
            fill: c(42, 42, 48, 150),
            hover: c(70, 70, 78, 170),
            lens: c(255, 255, 255, 34),
            edge: c(255, 255, 255, 26),
            rim: c(255, 255, 255, 72),
            shadow: c(0, 0, 0, 96),
            text: Color32::from_rgb(245, 245, 247),
            weak: Color32::from_rgb(160, 160, 170),
            accent,
            container,
            on_container,
        }
    } else {
        Glass {
            dark,
            base: Color32::from_rgb(240, 240, 245),
            fill: c(255, 255, 255, 170),
            hover: c(255, 255, 255, 225),
            lens: c(0, 0, 0, 18),
            edge: c(0, 0, 0, 18),
            rim: c(255, 255, 255, 235),
            shadow: c(20, 20, 40, 26),
            text: Color32::from_rgb(28, 28, 30),
            weak: Color32::from_rgb(104, 104, 112),
            accent,
            container,
            on_container,
        }
    }
}

/// Glass over the video: dark in both themes, like the controls of any player.
pub const OVER_VIDEO: Glass = Glass {
    dark: true,
    base: Color32::BLACK,
    fill: Color32::from_rgba_premultiplied(14, 14, 16, 165),
    hover: Color32::from_rgba_premultiplied(40, 40, 44, 190),
    lens: Color32::from_rgba_premultiplied(40, 40, 40, 40),
    edge: Color32::from_rgba_premultiplied(30, 30, 30, 30),
    rim: Color32::from_rgba_premultiplied(70, 70, 70, 70),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 60),
    text: Color32::WHITE,
    weak: Color32::from_rgb(200, 200, 205),
    accent: Color32::from_rgb(DEFAULT_ACCENT[0], DEFAULT_ACCENT[1], DEFAULT_ACCENT[2]),
    container: Color32::from_rgba_premultiplied(40, 40, 40, 40),
    on_container: Color32::WHITE,
};

impl Glass {
    pub fn of(ui: &Ui) -> Self {
        of(ui.visuals().dark_mode)
    }

    fn shadow(&self) -> Shadow {
        Shadow { offset: [0, 6], blur: 24, spread: 0, color: self.shadow }
    }

    /// A glass surface: soft shadow, translucent `fill`, lit rim.
    pub fn paint(&self, p: &Painter, rect: Rect, radius: f32, fill: Color32) {
        let r = CornerRadius::from(radius);
        p.add(self.shadow().as_shape(rect, r));
        p.rect_filled(rect, r, fill);
        self.rim(p, rect, radius);
    }

    /// The hairline edge, brighter along the top, where glass catches the light.
    pub fn rim(&self, p: &Painter, rect: Rect, radius: f32) {
        let r = CornerRadius::from(radius);
        p.rect_stroke(rect, r, Stroke::new(1.0, self.edge), StrokeKind::Inside);
        let top = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + radius.clamp(10.0, rect.height() * 0.5)));
        p.with_clip_rect(top.intersect(p.clip_rect())).rect_stroke(rect, r, Stroke::new(1.0, self.rim), StrokeKind::Inside);
    }

    /// A glass card around what `add` lays out.
    pub fn card<R>(&self, ui: &mut Ui, radius: u8, margin: i8, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
        let r = egui::Frame::new().fill(self.fill).corner_radius(radius).inner_margin(margin).shadow(self.shadow()).show(ui, add);
        self.rim(ui.painter(), r.response.rect, radius as f32);
        r
    }

    /// The colour behind the glass: soft blobs of the accent, violet and blue over the base,
    /// or the video's own colours (`ambient`, a few pixels stretched over the window).
    pub fn backdrop(&self, p: &Painter, rect: Rect, ambient: Option<egui::TextureId>) {
        p.rect_filled(rect, 0.0, self.base);
        if let Some(tex) = ambient {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(tex, rect, uv, Color32::WHITE.gamma_multiply(if self.dark { 0.42 } else { 0.38 }));
            return;
        }
        let strength = if self.dark { 0.30 } else { 0.17 };
        let s = rect.width().max(rect.height());
        for (x, y, r, c) in [(0.05, 0.0, 0.55, self.accent), (0.95, 0.12, 0.5, Color32::from_rgb(124, 58, 237)), (0.55, 1.05, 0.6, Color32::from_rgb(37, 99, 235))] {
            blob(p, pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height()), r * s, c.gamma_multiply(strength));
        }
    }

    /// A round glass button with an icon; `on` tints it with the accent.
    pub fn icon_button(&self, ui: &mut Ui, glyph: &str, size: f32, on: bool) -> Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let fill = if resp.hovered() { self.hover } else { self.fill };
        self.paint(ui.painter(), rect, size / 2.0, fill);
        let color = if on { self.accent } else { self.text };
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, FontId::new(size * 0.42, FontFamily::Name("icons".into())), color);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// A glass pill with an optional icon and a label.
    pub fn pill(&self, ui: &mut Ui, glyph: Option<&str>, label: &str, on: bool) -> Response {
        let font = FontId::proportional(14.0);
        let galley = ui.painter().layout_no_wrap(label.to_owned(), font, if on { Color32::WHITE } else { self.text });
        let icon_w = if glyph.is_some() { 24.0 } else { 0.0 };
        let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + icon_w + 30.0, 36.0), Sense::click());
        let fill = match (on, resp.hovered()) {
            (true, _) => self.accent,
            (false, true) => self.hover,
            (false, false) => self.fill,
        };
        self.paint(ui.painter(), rect, 18.0, fill);
        let mut x = rect.left() + 15.0;
        if let Some(g) = glyph {
            ui.painter().text(pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, g, FontId::new(15.0, FontFamily::Name("icons".into())), if on { Color32::WHITE } else { self.text });
            x += icon_w;
        }
        ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, self.text);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// An iOS-style switch.
    pub fn switch(&self, ui: &mut Ui, on: &mut bool) -> Response {
        let (rect, mut resp) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool(resp.id, *on);
        let track = if *on { self.accent } else { self.lens.gamma_multiply(2.0) };
        ui.painter().rect_filled(rect, 13.0, track);
        self.rim(ui.painter(), rect, 13.0);
        let knob = pos2(egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, t), rect.center().y);
        ui.painter().add(Shadow { offset: [0, 2], blur: 6, spread: 0, color: Color32::from_black_alpha(60) }.as_shape(Rect::from_center_size(knob, vec2(22.0, 22.0)), 11));
        ui.painter().circle_filled(knob, 11.0, Color32::WHITE);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// A segmented control on a glass track; the option picked, when it changes.
    pub fn segmented(&self, ui: &mut Ui, options: &[&str], picked: usize) -> Option<usize> {
        let font = FontId::proportional(14.0);
        let galleys: Vec<_> = options.iter().map(|o| ui.painter().layout_no_wrap((*o).to_owned(), font.clone(), self.text)).collect();
        let w: f32 = galleys.iter().map(|g| g.size().x + 28.0).sum::<f32>() + 8.0;
        let (rect, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
        self.paint(ui.painter(), rect, 19.0, self.fill);
        let mut x = rect.left() + 4.0;
        let mut out = None;
        for (i, g) in galleys.into_iter().enumerate() {
            let seg = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(g.size().x + 28.0, 30.0));
            let resp = ui.interact(seg, ui.scope_id().with(("seg", options[i])), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if i == picked {
                self.paint(ui.painter(), seg, 15.0, if self.dark { self.lens } else { Color32::WHITE });
            } else if resp.hovered() {
                ui.painter().rect_filled(seg, 15.0, self.lens);
            }
            ui.painter().galley(seg.center() - g.size() / 2.0, g, self.text);
            if resp.clicked() && i != picked {
                out = Some(i);
            }
            x = seg.right();
        }
        out
    }
}

/// A soft round glow: the colour at the centre fading out to nothing at radius `r`.
pub fn blob(p: &Painter, c: Pos2, r: f32, color: Color32) {
    const N: u32 = 48;
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    // A ring at 45% of the way out keeps the fall-off soft rather than a straight cone.
    let mid = color.gamma_multiply(0.42);
    for i in 0..N {
        let a = i as f32 / N as f32 * TAU;
        let d = vec2(a.cos(), a.sin());
        m.colored_vertex(c + d * r * 0.45, mid);
        m.colored_vertex(c + d * r, Color32::TRANSPARENT);
    }
    for i in 0..N {
        let j = (i + 1) % N;
        let (mi, ri, mj, rj) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * j, 2 + 2 * j);
        m.add_triangle(0, mi, mj);
        m.add_triangle(mi, ri, mj);
        m.add_triangle(ri, rj, mj);
    }
    p.add(m);
}

/// Segoe UI, its semibold, the Fluent icons and Nirmala UI (Indian scripts) from the system.
pub fn fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let mut have = |name: &str, files: &[&str]| -> bool {
        #[cfg(windows)]
        for f in files {
            if let Ok(bytes) = std::fs::read(std::path::Path::new(r"C:\Windows\Fonts").join(f)) {
                defs.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
                return true;
            }
        }
        let _ = (name, files);
        false
    };
    let ui = have("ui", &["segoeui.ttf"]);
    let semi = have("semibold", &["seguisb.ttf"]);
    let icons = have("icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let indic = have("indic", &["Nirmala.ttc", "NirmalaUI.ttf"]);
    let prop = defs.families.entry(FontFamily::Proportional).or_default();
    if ui {
        prop.insert(0, "ui".into());
    }
    if indic {
        prop.push("indic".into());
    }
    let prop = prop.clone();
    let named = |first: Option<&str>| first.into_iter().map(str::to_owned).chain(prop.iter().cloned()).collect::<Vec<_>>();
    defs.families.insert(FontFamily::Name("semibold".into()), named(semi.then_some("semibold")));
    defs.families.insert(FontFamily::Name("icons".into()), named(icons.then_some("icons")));
    ctx.set_fonts(defs);
}

pub fn style(ctx: &egui::Context) {
    for theme in [Theme::Dark, Theme::Light] {
        let g = of(theme == Theme::Dark);
        ctx.style_mut_of(theme, |s| {
            for (style, font) in [
                (TextStyle::Body, FontId::proportional(14.5)),
                (TextStyle::Button, FontId::proportional(14.5)),
                (TextStyle::Small, FontId::proportional(12.5)),
                (TextStyle::Heading, semibold(22.0)),
            ] {
                s.text_styles.insert(style, font);
            }
            s.spacing.button_padding = vec2(14.0, 7.0);
            s.spacing.item_spacing = vec2(10.0, 8.0);
            s.spacing.interact_size.y = 30.0;
            let v = &mut s.visuals;
            v.panel_fill = Color32::TRANSPARENT;
            v.window_fill = if g.dark { Color32::from_rgba_unmultiplied(30, 30, 35, 242) } else { Color32::from_rgba_unmultiplied(252, 252, 254, 246) };
            v.window_stroke = Stroke::new(1.0, g.edge);
            v.window_corner_radius = 18.into();
            v.menu_corner_radius = 14.into();
            v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: g.shadow };
            v.popup_shadow = v.window_shadow;
            v.extreme_bg_color = g.fill;
            v.text_edit_bg_color = Some(g.fill);
            v.faint_bg_color = g.lens;
            v.weak_text_color = Some(g.weak);
            v.selection.bg_fill = g.accent.gamma_multiply(0.8);
            v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
            v.hyperlink_color = if g.dark { Color32::from_rgb(255, 128, 128) } else { Color32::from_rgb(196, 20, 30) };
            v.widgets.noninteractive.fg_stroke.color = g.text;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, g.edge);
            for (w, fill) in [(&mut v.widgets.inactive, g.fill), (&mut v.widgets.hovered, g.hover), (&mut v.widgets.active, g.hover), (&mut v.widgets.open, g.hover)] {
                w.bg_fill = fill;
                w.weak_bg_fill = fill;
                w.bg_stroke = Stroke::new(1.0, g.edge);
                w.corner_radius = 255.into();
                w.fg_stroke.color = g.text;
                w.expansion = 0.0;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_keep_text_readable() {
        for rgb in SWATCHES.iter().copied().chain([[250, 250, 250], [10, 10, 10]]) {
            for dark in [true, false] {
                let accent = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let (container, on) = tones(accent, dark);
                let shown = over(container, of(dark).base);
                assert!(contrast(on, shown) >= 4.5, "{rgb:?} dark={dark}: {:.2}", contrast(on, shown));
            }
        }
    }
}
