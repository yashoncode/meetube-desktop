//! The loading spinners of MeeTube mobile, drawn by the painter: each is one of its animated
//! vector drawables (res/drawable/avd_*.xml), with the same shapes, colours, timings and easing.
//! The pick is `glass::tune().loader`; they ask for the next frame only while they can be seen.

use std::f32::consts::{PI, TAU};

use egui::{Color32, Mesh, Painter, Pos2, Rect, Response, Sense, Ui, Vec2, vec2};

use crate::glass;

/// In the order Settings shows them; the place in here is what is saved.
pub const NAMES: [&str; 8] = ["Frosted cookie", "Neon ring", "Frosted glass", "Cookie", "Liquid ring", "Glass orb", "Liquid blob", "Glass orbit"];

/// The picked loader in the page, `size` across.
pub fn show(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint(ui, glass::tune().loader, rect, ui.visuals().dark_mode);
    resp
}

/// The picked loader in the middle of a video, whatever the theme.
pub fn over(ui: &Ui, rect: Rect, size: f32) {
    paint(ui, glass::tune().loader, Rect::from_center_size(rect.center(), vec2(size, size)), true);
}

/// The loader `kind` filling `rect`; `dark`, on a dark ground.
pub fn paint(ui: &Ui, kind: usize, rect: Rect, dark: bool) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let mut p = ui.painter().clone();
    let mut t = ui.input(|i| i.time);
    if glass::tune().still {
        // Holds its shape and breathes: it still has to say that something is going on.
        p.multiply_opacity(0.75 + 0.25 * (t * 2.5).sin() as f32);
        t = 0.45;
    }
    draw(&p, kind, rect, t, dark);
    ui.ctx().request_repaint();
}

/// `kind` as it is `t` seconds in.
fn draw(p: &Painter, kind: usize, rect: Rect, t: f64, dark: bool) {
    // Every vector is square, its middle at 0, 0 here.
    let pen = |units: f32| Pen { p, c: rect.center(), k: rect.width().min(rect.height()) / units, turn: 0.0, aa: 1.0 / p.pixels_per_point() };
    let ink = if dark { Color32::WHITE } else { glass::of(false).text };
    match kind {
        1 => neon(&pen(24.0), t, ink),
        2 => {
            let pen = pen(24.0);
            disc(&pen, 12.0, dark);
            arc(&pen, t, 5.4, &[(1.15, 0xEB as f32 / 255.0)], Color32::WHITE);
        }
        3 => cookie(&pen(48.0), t, glass::accent()),
        4 => liquid_ring(&pen(256.0), t),
        5 => glass_orb(&pen(256.0), t),
        6 => liquid_blob(&pen(256.0), t),
        7 => glass_orbit(&pen(256.0), t),
        _ => {
            let pen = pen(48.0);
            disc(&pen, 24.0, dark);
            cookie(&Pen { k: pen.k * 0.6, ..pen }, t, Color32::from_white_alpha(0xEB));
        }
    }
}

// ---------------------------------------------------------------------- easing

/// How far into a loop of `secs` the time `t` is, 0 to 1.
fn turns(t: f64, secs: f64) -> f32 {
    (t / secs).rem_euclid(1.0) as f32
}

/// Android's repeatMode="reverse": up over `secs`, and back down the same way.
fn there_and_back(t: f64, secs: f64) -> f32 {
    1.0 - (turns(t, secs * 2.0) * 2.0 - 1.0).abs()
}

/// Android's accelerate_decelerate, also what an animator without one gets.
fn accelerate_decelerate(t: f32) -> f32 {
    (1.0 - (t * PI).cos()) / 2.0
}

/// Android's fast_out_slow_in: cubic-bezier(0.4, 0, 0.2, 1).
fn fast_out_slow_in(t: f32) -> f32 {
    let curve = |s: f32, a: f32, b: f32| 3.0 * s * (1.0 - s) * (1.0 - s) * a + 3.0 * s * s * (1.0 - s) * b + s * s * s;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let s = (lo + hi) / 2.0;
        if curve(s, 0.4, 0.2) < t { lo = s } else { hi = s }
    }
    curve((lo + hi) / 2.0, 0.0, 1.0)
}

// ---------------------------------------------------------------------- drawing

/// Draws in a vector's own units around `c`, turned by `turn`.
#[derive(Clone, Copy)]
struct Pen<'a> {
    p: &'a Painter,
    c: Pos2,
    /// Points to a unit.
    k: f32,
    turn: f32,
    /// A pixel, in points: what an edge fades out over.
    aa: f32,
}

impl Pen<'_> {
    fn at(&self, v: Vec2) -> Pos2 {
        self.c + egui::emath::Rot2::from_angle(self.turn) * v * self.k
    }

    /// The same, turned by `turns` of a circle.
    fn turned(&self, turns: f32) -> Self {
        Self { turn: self.turn + turns * TAU, ..*self }
    }

    /// Fills `edge`, any outline `mid` sees all of, in rings, so that `color` can be a gradient.
    fn fill(&self, edge: &[Vec2], mid: Vec2, color: impl Fn(Vec2) -> Color32) {
        const RINGS: u32 = 8;
        let n = edge.len() as u32;
        let half = self.aa / self.k / 2.0;
        let mut m = Mesh::default();
        m.colored_vertex(self.at(mid), color(mid));
        for ring in 1..=RINGS + 1 {
            for e in edge {
                let out = *e - mid;
                let v = if ring > RINGS { *e + out.normalized() * half } else { mid + (out - out.normalized() * half) * (ring as f32 / RINGS as f32) };
                m.colored_vertex(self.at(v), if ring > RINGS { Color32::TRANSPARENT } else { color(v) });
            }
            for i in 0..n {
                let (a, b) = (1 + (ring - 1) * n + i, 1 + (ring - 1) * n + (i + 1) % n);
                if ring == 1 {
                    m.add_triangle(0, a, b);
                } else {
                    m.add_triangle(a - n, a, b);
                    m.add_triangle(a - n, b, b - n);
                }
            }
        }
        self.p.add(m);
    }

    /// The round-ended stroke `w` wide along a circle of `r`, from `a` to `b` of the way round it
    /// clockwise from the top; the whole circle when they are 1 apart.
    fn stroke(&self, mid: Vec2, r: f32, w: f32, [a, b]: [f32; 2], color: impl Fn(Vec2) -> Color32) {
        // Thinner than a pixel, it is a pixel, fainter.
        let px = self.aa / self.k;
        let (w, faint) = (w.max(px), (w / px).min(1.0));
        let (half, cap) = (w / 2.0, w / 2.0 / r);
        let mut steps: Vec<(f32, f32)> = Vec::new();
        let (from, to) = (a * TAU, b * TAU);
        let ends: Vec<(f32, f32)> = if b - a < 0.999 { (0..7).map(|i| (i as f32 / 7.0 * PI / 2.0).sin_cos()).collect() } else { Vec::new() };
        steps.extend(ends.iter().map(|(s, c)| (from - cap * c, half * s)));
        let n = ((b - a) * 72.0).ceil().max(2.0) as usize;
        steps.extend((0..=n).map(|i| (from + (to - from) * i as f32 / n as f32, half)));
        steps.extend(ends.iter().rev().map(|(s, c)| (to + cap * c, half * s)));
        let mut m = Mesh::default();
        for (i, (angle, half)) in steps.into_iter().enumerate() {
            let out = round(angle);
            let core = (half - px / 2.0).max(0.0);
            for (d, clear) in [(half + px / 2.0, true), (core, false), (-core, false), (-half - px / 2.0, true)] {
                let v = mid + out * (r + d);
                m.colored_vertex(self.at(v), if clear { Color32::TRANSPARENT } else { color(v).gamma_multiply(faint) });
            }
            if i > 0 {
                let k = 4 * i as u32;
                for j in k..k + 3 {
                    m.add_triangle(j - 4, j, j + 1);
                    m.add_triangle(j - 4, j + 1, j - 3);
                }
            }
        }
        self.p.add(m);
    }
}

/// Clockwise from the top.
fn round(angle: f32) -> Vec2 {
    vec2(angle.sin(), -angle.cos())
}

fn circle(mid: Vec2, r: f32) -> Vec<Vec2> {
    (0..64).map(|i| mid + round(i as f32 / 64.0 * TAU) * r).collect()
}

/// An ellipse `rx` by `ry`, turned by `deg`.
fn ellipse(mid: Vec2, rx: f32, ry: f32, deg: f32) -> Vec<Vec2> {
    let turn = egui::emath::Rot2::from_angle(deg.to_radians());
    (0..48).map(|i| mid + turn * (round(i as f32 / 48.0 * TAU) * vec2(rx, ry))).collect()
}

/// #AARRGGBB, as the drawables have it.
fn color(v: u32) -> Color32 {
    let [a, r, g, b] = v.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// A gradient of `(offset, colour)` stops, at `t`.
fn stops(list: &[(f32, u32)], t: f32) -> Color32 {
    let i = list.iter().rposition(|s| s.0 <= t).unwrap_or(0);
    let (a, b) = (list[i], list[(i + 1).min(list.len() - 1)]);
    color(a.1).lerp_to_gamma(color(b.1), ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0))
}

/// The gradient `list` along the line from `a` to `b`.
fn linear(list: &'static [(f32, u32)], a: Vec2, b: Vec2) -> impl Fn(Vec2) -> Color32 {
    move |v| stops(list, (v - a).dot(b - a) / (b - a).length_sq())
}

// ---------------------------------------------------------------------- the loaders

/// The frosted loaders' glass: a dim base so white reads on anything, a frosted tint, a light
/// from the top and a hairline rim. On a light page the base is deeper, or white wouldn't.
fn disc(pen: &Pen, r: f32, dark: bool) {
    let edge = circle(Vec2::ZERO, r);
    pen.fill(&edge, Vec2::ZERO, |_| color(if dark { 0x47000000 } else { 0x80000000 }));
    pen.fill(&edge, Vec2::ZERO, |v| Color32::from_white_alpha(0x1A).lerp_to_gamma(Color32::from_white_alpha(0x3C), 0.5 - v.y / r / 2.0));
    pen.stroke(Vec2::ZERO, r * 0.9875, r * 0.025, [0.0, 1.0], |_| color(0x40FFFFFF));
}

/// The cookie's outline: nine lobes at 0, a four-leaf clover at 1 (the drawable's two paths are
/// these 96 points, r = R (1 + a cos k0)).
fn cookie_edge(morph: f32) -> Vec<Vec2> {
    let shape = |r: f32, a: f32, lobes: f32, angle: f32| round(angle) * r * (1.0 + a * (lobes * angle).cos());
    (0..96).map(|i| i as f32 / 96.0 * TAU).map(|o| shape(15.5, 0.09, 9.0, o) * (1.0 - morph) + shape(14.5, 0.17, 4.0, o) * morph).collect()
}

/// Turns once in 1.4 s, while it morphs there and back, 0.7 s each way.
fn cookie(pen: &Pen, t: f64, fill: Color32) {
    pen.turned(accelerate_decelerate(turns(t, 1.4))).fill(&cookie_edge(fast_out_slow_in(there_and_back(t, 0.7))), Vec2::ZERO, |_| fill);
}

/// animator/neon_arc: its head runs out, then its tail catches up, while all of it turns. In
/// `strokes` of (width, opacity).
fn arc(pen: &Pen, t: f64, r: f32, strokes: &[(f32, f32)], ink: Color32) {
    let (turn, eased) = (turns(t, 1.3), accelerate_decelerate(turns(t, 1.3)));
    let head = 0.1 + 0.75 * fast_out_slow_in((eased * 2.0).min(1.0));
    let tail = 0.75 * fast_out_slow_in((eased * 2.0 - 1.0).max(0.0));
    for (w, alpha) in strokes {
        pen.turned(turn * 1.25).stroke(Vec2::ZERO, r, *w, [tail, head], |_| ink.gamma_multiply(*alpha));
    }
}

fn neon(pen: &Pen, t: f64, ink: Color32) {
    pen.stroke(Vec2::ZERO, 8.0, 2.4, [0.0, 1.0], |_| ink.gamma_multiply(0.15));
    arc(pen, t, 8.0, &[(8.0, 0.12), (6.2, 0.22), (4.8, 0.45), (2.8, 0.9), (1.2, 1.0)], ink);
}

fn liquid_ring(pen: &Pen, t: f64) {
    const RAINBOW: &[(f32, u32)] = &[(0.0, 0xFAFFFFFF), (0.22, 0xFF48DFFF), (0.48, 0xFFFF4C24), (0.72, 0xFFFFCF43), (1.0, 0xFF237BFF)];
    const LIGHT: &[(f32, u32)] = &[(0.0, 0xE6FFFFFF), (0.45, 0x14FFFFFF), (1.0, 0xA6FFFFFF)];
    let (a, b, trim) = (Vec2::splat(-79.0), Vec2::splat(79.0), [0.0, 0.786]);
    let turn = turns(t, 2.2);
    pen.stroke(Vec2::ZERO, 79.0, 23.0, [0.0, 1.0], |_| color(0x3DFF6B25));
    pen.turned(turn).stroke(Vec2::ZERO, 79.0, 31.0, trim, |_| color(0x2648DFFF));
    pen.turned(turn).stroke(Vec2::ZERO, 79.0, 17.0, trim, linear(RAINBOW, a, b));
    pen.turned(-turn).stroke(Vec2::ZERO, 79.0, 3.0, trim, linear(LIGHT, a, b));
    pen.stroke(Vec2::ZERO, 58.0, 2.0, [0.0, 1.0], |_| color(0x408DEAFF));
}

fn glass_orb(pen: &Pen, t: f64) {
    const BALL: &[(f32, u32)] = &[(0.0, 0xF2FFFFFF), (0.16, 0xBF8CECFF), (0.43, 0xE6FF5B24), (0.68, 0xFF071323), (0.86, 0xFF166DFF), (1.0, 0xCCFFFFFF)];
    const EDGE: &[(f32, u32)] = &[(0.0, 0xFFFFFFFF), (0.35, 0xFF42DFFF), (0.7, 0xFFFF742D), (1.0, 0xFFFFFFFF)];
    // The swirl's two sides, tip to tip.
    const OUTER: [[f32; 2]; 7] = [[184.0, 83.0], [157.0, 47.0], [93.0, 53.0], [78.0, 91.0], [69.0, 163.0], [128.0, 207.0], [164.0, 170.0]];
    const INNER: [[f32; 2]; 7] = [[184.0, 83.0], [149.0, 69.0], [112.0, 91.0], [105.0, 126.0], [98.0, 158.0], [126.0, 182.0], [164.0, 170.0]];
    let breath = 0.935 + 0.13 * (1.0 - (accelerate_decelerate(turns(t, 1.8)) * 2.0 - 1.0).abs());
    let ball = Pen { k: pen.k * breath, ..*pen };
    ball.stroke(Vec2::ZERO, 77.0, 19.0, [0.0, 1.0], |_| color(0x2E42DFFF));
    ball.fill(&circle(Vec2::ZERO, 77.0), Vec2::ZERO, |v| stops(BALL, (v - vec2(-30.8, -40.0)).length() / 120.0));
    ball.stroke(Vec2::ZERO, 77.0, 5.0, [0.0, 1.0], linear(EDGE, Vec2::splat(-77.0), Vec2::splat(77.0)));
    let swirl = pen.turned(turns(t, 4.0));
    let mut m = Mesh::default();
    for (i, (a, b)) in curve(&OUTER).into_iter().zip(curve(&INNER)).enumerate() {
        m.colored_vertex(swirl.at(a), color(0x38FFFFFF));
        m.colored_vertex(swirl.at(b), color(0x38FFFFFF));
        if i > 0 {
            let k = 2 * i as u32;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }
    pen.p.add(m);
    let shine = vec2(-27.0, -46.0);
    pen.fill(&ellipse(shine, 22.0, 10.0, -35.0), shine, |_| color(0x7AFFFFFF));
}

/// The points along joined cubic curves, around the middle of a 256 vector: a start, then two
/// handles and an end for each.
fn curve(points: &[[f32; 2]]) -> Vec<Vec2> {
    const STEPS: usize = 12;
    let at = |i: usize| vec2(points[i][0] - 128.0, points[i][1] - 128.0);
    let mut out = vec![at(0)];
    for s in (0..points.len() - 1).step_by(3) {
        out.extend((1..=STEPS).map(|i| i as f32 / STEPS as f32).map(|t| {
            let u = 1.0 - t;
            at(s) * u * u * u + at(s + 1) * 3.0 * u * u * t + at(s + 2) * 3.0 * u * t * t + at(s + 3) * t * t * t
        }));
    }
    out
}

fn liquid_blob(pen: &Pen, t: f64) {
    const FROM: [[f32; 2]; 22] = [[128.0, 40.0], [158.0, 36.0], [166.0, 74.0], [188.0, 79.0], [219.0, 87.0], [225.0, 121.0], [202.0, 143.0], [185.0, 160.0], [193.0, 195.0], [164.0, 207.0], [133.0, 220.0], [112.0, 194.0], [88.0, 201.0], [56.0, 210.0], [35.0, 183.0], [49.0, 153.0], [61.0, 128.0], [35.0, 105.0], [56.0, 80.0], [75.0, 57.0], [101.0, 44.0], [128.0, 40.0]];
    const TO: [[f32; 2]; 22] = [[128.0, 35.0], [159.0, 48.0], [177.0, 48.0], [195.0, 78.0], [216.0, 111.0], [196.0, 128.0], [208.0, 153.0], [222.0, 185.0], [185.0, 215.0], [155.0, 201.0], [127.0, 188.0], [111.0, 218.0], [82.0, 195.0], [51.0, 171.0], [67.0, 146.0], [48.0, 122.0], [27.0, 95.0], [62.0, 65.0], [89.0, 70.0], [108.0, 73.0], [108.0, 27.0], [128.0, 35.0]];
    const FILL: &[(f32, u32)] = &[(0.0, 0xFFFFFFFF), (0.2, 0xFF36DFFF), (0.48, 0xFFFF4A20), (0.72, 0xFFFFC943), (1.0, 0xFF126BFF)];
    let m = fast_out_slow_in(there_and_back(t, 1.2));
    let points: [[f32; 2]; 22] = std::array::from_fn(|i| [0, 1].map(|j| egui::lerp(FROM[i][j]..=TO[i][j], m)));
    let mut edge = curve(&points);
    edge.pop();
    let sway = pen.turned(m * 12.0 / 360.0);
    let line = |w: f32, c: u32| {
        pen.p.add(egui::Shape::closed_line(edge.iter().map(|v| sway.at(*v)).collect(), egui::Stroke::new(w * pen.k, color(c))));
    };
    line(16.0, 0x3036DFFF);
    sway.fill(&edge, Vec2::ZERO, linear(FILL, Vec2::splat(-93.0), vec2(94.0, 90.0)));
    line(3.0, 0xD9FFFFFF);
    let shine = vec2(-36.0, -45.0);
    pen.fill(&ellipse(shine, 23.0, 9.0, -28.0), shine, |_| color(0x73FFFFFF));
}

fn glass_orbit(pen: &Pen, t: f64) {
    const BEAD: &[(f32, u32)] = &[(0.0, 0xFFFFFFFF), (0.25, 0xFF36DFFF), (0.6, 0xFFFF5A20), (1.0, 0xFFFFDC56)];
    pen.stroke(Vec2::ZERO, 68.0, 2.0, [0.0, 1.0], |_| color(0x6648CFFF));
    let pen = pen.turned(turns(t, 2.5));
    for (x, y, r) in [(0.0, -68.0, 17.0), (59.0, -34.0, 10.0), (59.0, 34.0, 14.0), (0.0, 68.0, 9.0), (-59.0, 34.0, 16.0), (-59.0, -34.0, 9.0)] {
        let mid = vec2(x, y);
        pen.fill(&circle(mid, r + 5.0), mid, |_| color(0x3336DFFF));
        pen.fill(&circle(mid, r), mid, linear(BEAD, mid - Vec2::splat(r), mid + Vec2::splat(r)));
        pen.stroke(mid, r, 2.0, [0.0, 1.0], |_| Color32::WHITE);
    }
    for (x, y, r) in [(-5.0, -74.0, 4.0), (54.0, -39.0, 2.5), (54.0, 29.0, 3.0)] {
        pen.fill(&circle(vec2(x, y), r), vec2(x, y), |_| color(0xB3FFFFFF));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cookie_is_the_drawables_path() {
        // Points of avd_frosted_cookie.xml's valueFrom and valueTo, in its 48 units.
        let on = |morph: f32, i: usize, x: f32, y: f32| {
            let at = cookie_edge(morph)[i] + vec2(24.0, 24.0);
            assert!((at - vec2(x, y)).length() < 0.02, "{morph} {i}: {at} is not {x},{y}");
        };
        for (i, x, y) in [(0, 24.0, 7.11), (5, 28.54, 10.62), (12, 35.66, 12.34), (24, 39.5, 24.0), (48, 24.0, 38.11), (72, 8.5, 24.0), (95, 22.91, 7.38)] {
            on(0.0, i, x, y);
        }
        for (i, x, y) in [(0, 24.0, 7.04), (4, 28.07, 8.8), (12, 32.51, 15.49), (24, 40.97, 24.0), (36, 32.51, 32.51), (95, 22.9, 7.16)] {
            on(1.0, i, x, y);
        }
        // Half way is the middle of the two, as Android blends paths.
        on(0.5, 12, (35.66 + 32.51) / 2.0, (12.34 + 15.49) / 2.0);
    }

    #[test]
    fn eases_as_android_does() {
        for f in [fast_out_slow_in, accelerate_decelerate] {
            assert!(f(0.0).abs() < 1e-3 && (f(1.0) - 1.0).abs() < 1e-3);
            assert!((1..=100).all(|i| f(i as f32 / 100.0) >= f((i - 1) as f32 / 100.0)));
        }
        assert!((fast_out_slow_in(0.5) - 0.7756).abs() < 1e-3, "{}", fast_out_slow_in(0.5));
        assert_eq!(accelerate_decelerate(0.5), 0.5);
        let morph = [0.0, 0.35, 0.7, 1.05, 1.4].map(|t| (there_and_back(t, 0.7) * 100.0).round());
        assert_eq!(morph, [0.0, 50.0, 100.0, 50.0, 0.0]);
    }

    #[test]
    fn gradients_reach_their_stops() {
        const G: &[(f32, u32)] = &[(0.0, 0xFF000000), (0.5, 0xFFFF0000), (1.0, 0xFFFFFFFF)];
        assert_eq!([-1.0, 0.0, 0.5, 1.0, 2.0].map(|t| stops(G, t)), [Color32::BLACK, Color32::BLACK, Color32::from_rgb(255, 0, 0), Color32::WHITE, Color32::WHITE]);
    }
}
