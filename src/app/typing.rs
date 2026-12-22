//! MeeTube mobile's search glow. Opening the search lights the window's edges in Siri's colours,
//! turning once round it; typing keeps them lit, and the letters glow until a moment after the
//! last key.

use egui::epaint::TextShape;
use egui::layers::ShapeIdx;
use egui::{Mesh, Painter, Pos2, Shape};

use super::*;

const EDGE: [u32; 6] = [0xFF6A88, 0xFFB86B, 0xB45CFF, 0x5E9BFF, 0x4FD8FF, 0xFF6A88];
const LETTERS: [u32; 5] = [0xFF6A88, 0xFFB86B, 0xB45CFF, 0x5E9BFF, 0xFF6A88];
const HALO: Color32 = Color32::from_rgb(0xB4, 0x5C, 0xFF);
/// Once round the window, and once there and back along the field, in seconds.
const TURN: f32 = 1.4;
const SWEEP: f32 = 1.6;
/// How long it stays lit when the search opens, and after a key.
const OPENED: f64 = 0.77;
const TYPED: f64 = 0.9;

#[derive(Default)]
pub(super) struct SearchGlow {
    /// How lit the edges and the letters are, and until when they stay it.
    edge: f32,
    letters: f32,
    edge_until: f64,
    letters_until: f64,
    /// Where the colours are, in seconds.
    phase: f32,
    /// What the keys pressed lately add to the edges, and what shows of it.
    push: f32,
    swell: f32,
}

impl SearchGlow {
    pub(super) fn opened(&mut self, ctx: &egui::Context) {
        self.edge_until = self.edge_until.max(ctx.input(|i| i.time) + OPENED);
        ctx.request_repaint();
    }

    fn typed(&mut self, now: f64) {
        self.letters_until = now + TYPED;
        self.edge_until = now + TYPED;
        self.push = (self.push + 0.6).min(1.0);
    }

    /// One frame on. Whether anything still moves.
    fn step(&mut self, now: f64, dt: f32) -> bool {
        let to = |v: f32, lit: bool, up: f32, down: f32| if lit { (v + dt / up).min(1.0) } else { (v - dt / down).max(0.0) };
        self.edge = to(self.edge, now < self.edge_until, 0.21, 0.63);
        self.letters = to(self.letters, now < self.letters_until, 0.15, 0.6);
        self.push *= (-dt / 0.3).exp();
        self.swell += (self.push - self.swell) * (1.0 - (-dt / 0.06).exp());
        let moves = self.edge > 0.0 || self.letters > 0.0 || now < self.edge_until;
        if moves {
            self.phase = (self.phase + dt) % (TURN * SWEEP * 10.0);
        } else {
            *self = Self::default();
        }
        moves
    }

    /// Before anything of the frame is drawn.
    pub(super) fn frame(&mut self, ui: &Ui, on: bool) {
        if !on || glass::tune().still {
            *self = Self::default();
        } else if self.step(ui.input(|i| i.time), ui.input(|i| i.stable_dt.min(0.05))) {
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn edges(&self, p: &Painter, win: Rect) {
        if self.edge > 0.0 {
            // A phone is some 400 points wide.
            let size = (win.size().min_elem() / 400.0).clamp(1.0, 1.6) * (1.0 + 0.4 * self.swell);
            p.add(edge_mesh(win, size, self.phase / TURN, self.edge));
        }
    }

    /// Lights what the field `r` has drawn since `from`, a shape left free under it.
    pub(super) fn text(&mut self, ui: &Ui, from: ShapeIdx, r: &egui::Response, empty: bool) {
        if r.gained_focus() {
            self.opened(ui.ctx());
        }
        if r.changed() {
            self.typed(ui.input(|i| i.time));
            ui.ctx().request_repaint();
        }
        if self.letters <= 0.0 || empty {
            return;
        }
        let g = Glass::of(ui);
        let ground = glass::mix(g.base, HALO, 0.5);
        let stops = LETTERS.map(|c| glass::mix(g.text, readable(rgb(c), ground, g.dark), self.letters));
        let (left, width) = (r.rect.left(), r.rect.width());
        let shift = self.phase / SWEEP * 2.0;
        ui.ctx().graphics_mut(|layers| {
            let list = layers.entry(ui.layer_id());
            let mut halo = None;
            for i in from.0 + 1..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(i), |s| {
                    let Shape::Text(t) = &mut s.shape else { return };
                    halo = Some(halo_of(t, r.rect, self.letters));
                    let x0 = t.pos.x - left;
                    for row in &mut Arc::make_mut(&mut t.galley).rows {
                        let x0 = x0 + row.pos.x;
                        let v = &mut Arc::make_mut(&mut row.row).visuals;
                        // Not the selected ones, which are on the accent. Emoji keep their own colours.
                        for p in v.mesh.vertices[v.glyph_vertex_range.clone()].iter_mut().filter(|p| p.color != INK) {
                            p.color = along(&stops, mirror((x0 + p.pos.x) / width - shift));
                        }
                    }
                });
            }
            if let Some(halo) = halo {
                list.set(from, r.rect.expand2(vec2(20.0, 6.0)), halo);
            }
        });
    }
}

/// A soft spot of light behind each letter. They run into one another.
fn halo_of(t: &TextShape, seen: Rect, lit: f32) -> Shape {
    /// How far out, and how much light is left there.
    const RINGS: [(f32, f32); 4] = [(0.3, 0.80), (0.55, 0.42), (0.8, 0.12), (1.0, 0.0)];
    const ROUND: u32 = 16;
    let mut m = Mesh::default();
    for row in &t.galley.rows {
        for l in row.glyphs.iter().filter(|l| !l.chr.is_whitespace()) {
            let at = t.pos + row.pos.to_vec2() + vec2(l.pos.x + l.advance_width / 2.0, row.size.y / 2.0);
            if !seen.x_range().contains(at.x) {
                continue;
            }
            let first = m.vertices.len() as u32;
            m.colored_vertex(at, HALO.gamma_multiply(0.12 * lit));
            for (k, (d, a)) in RINGS.into_iter().enumerate() {
                for i in 0..ROUND {
                    m.colored_vertex(at + egui::Vec2::angled(i as f32 / ROUND as f32 * std::f32::consts::TAU) * 20.0 * d, HALO.gamma_multiply(0.12 * a * lit));
                    let (row, next) = (first + 1 + k as u32 * ROUND, (i + 1) % ROUND);
                    if k == 0 {
                        m.add_triangle(first, row + i, row + next);
                    } else {
                        m.add_triangle(row - ROUND + i, row - ROUND + next, row + i);
                        m.add_triangle(row - ROUND + next, row + next, row + i);
                    }
                }
            }
        }
    }
    m.into()
}

/// A line along the edges of `win` and a soft halo inside it, the colours `turn` of the way round.
fn edge_mesh(win: Rect, size: f32, turn: f32, lit: f32) -> Mesh {
    /// How far in, and how much of the colour is there: a blurred stroke, cut off by the edge.
    const RINGS: [(f32, f32); 11] = [(0.0, 1.0), (2.0, 1.0), (3.2, 0.44), (6.0, 0.39), (9.0, 0.30), (12.0, 0.21), (15.0, 0.13), (18.0, 0.074), (22.0, 0.028), (26.0, 0.008), (31.0, 0.0)];
    const CURVE: usize = 8;
    const SIDE: usize = 24;
    const ROUND: usize = 4 * (CURVE + SIDE);
    let stops = EDGE.map(rgb);
    let mut m = Mesh::default();
    for (k, (d, a)) in RINGS.into_iter().enumerate() {
        // The line stays a line, only the halo grows.
        let d = if k < 3 { d } else { d * size };
        let rect = win.shrink(d);
        // The window's own corners are round, or not when it is maximised: the outermost ring fills them.
        let r = if k == 0 { 0.0 } else { 8.0 + d };
        let corners = [(rect.right_bottom(), -1.0, -1.0), (rect.left_bottom(), 1.0, -1.0), (rect.left_top(), 1.0, 1.0), (rect.right_top(), -1.0, 1.0)].map(|(c, x, y)| c + vec2(x, y) * r);
        for i in 0..ROUND {
            let (n, j) = (i / (CURVE + SIDE), i % (CURVE + SIDE));
            let on = |n: usize, t: f32| corners[n % 4] + egui::Vec2::angled((n as f32 + t) * std::f32::consts::FRAC_PI_2) * r;
            let at = if j <= CURVE { on(n, j as f32 / CURVE as f32) } else { on(n, 1.0).lerp(on(n + 1, 0.0), (j - CURVE) as f32 / SIDE as f32) };
            let c = along(&stops, ((at - win.center()).angle() / std::f32::consts::TAU - turn).rem_euclid(1.0));
            m.colored_vertex(at, c.gamma_multiply(a * lit));
            if k > 0 {
                let (row, next) = ((k * ROUND) as u32, ((i + 1) % ROUND) as u32);
                let (i, above) = (i as u32, row - ROUND as u32);
                m.add_triangle(above + i, above + next, row + i);
                m.add_triangle(above + next, row + next, row + i);
            }
        }
    }
    m
}

/// Google's colours in a glowing ring round a picture 32 wide, `turn` of the way round; `lit` more when hovered.
pub(super) fn ring(c: Pos2, turn: f32, lit: f32) -> Mesh {
    const GOOGLE: [u32; 5] = [0xEA4335, 0xFBBC05, 0x34A853, 0x4285F4, 0xEA4335];
    /// How far out, and how much of the colour is there: a line with soft sides, and its halo.
    const RINGS: [(f32, f32); 7] = [(16.8, 0.0), (17.5, 1.0), (19.3, 1.0), (20.0, 0.45), (21.5, 0.22), (23.5, 0.07), (26.0, 0.0)];
    const ROUND: u32 = 72;
    let stops = GOOGLE.map(rgb);
    let mut m = Mesh::default();
    for (k, (r, a)) in (0..).zip(RINGS) {
        let a = if k > 2 { a * (1.0 + 0.6 * lit) } else { a };
        for i in 0..ROUND {
            let t = i as f32 / ROUND as f32;
            m.colored_vertex(c + r * egui::Vec2::angled((t + turn) * std::f32::consts::TAU), along(&stops, t).gamma_multiply(a));
            if k > 0 {
                let (row, next) = (k * ROUND, (i + 1) % ROUND);
                let above = row - ROUND;
                m.add_triangle(above + i, above + next, row + i);
                m.add_triangle(above + next, row + next, row + i);
            }
        }
    }
    m
}

fn rgb(v: u32) -> Color32 {
    let [_, r, g, b] = v.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// The colour `t` (0 to 1) of the way through `stops`.
fn along(stops: &[Color32], t: f32) -> Color32 {
    let x = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (x as usize).min(stops.len() - 2);
    glass::mix(stops[i], stops[i + 1], x - i as f32)
}

/// There and back again.
fn mirror(t: f32) -> f32 {
    1.0 - (t.rem_euclid(2.0) - 1.0).abs()
}

/// `c`, darker or lighter until it reads on `ground`.
fn readable(c: Color32, ground: Color32, dark: bool) -> Color32 {
    let to = if dark { Color32::WHITE } else { Color32::BLACK };
    (0..=20).map(|i| glass::mix(c, to, i as f32 / 20.0)).find(|c| glass::contrast(*c, ground) >= 4.5).unwrap_or(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lights_up_settles_and_rests() {
        let mut s = SearchGlow::default();
        assert!(!s.step(0.0, 0.016));
        s.typed(0.0);
        let mut now = 0.0;
        let mut tick = |s: &mut SearchGlow, until: f64| {
            let mut moves = true;
            while now < until {
                now += 0.016;
                moves = s.step(now, 0.016);
            }
            moves
        };
        assert!(tick(&mut s, 0.3) && s.letters == 1.0 && s.edge == 1.0 && s.swell > 0.0);
        assert!(tick(&mut s, 1.2) && s.letters > 0.0 && s.letters < 1.0);
        assert!(!tick(&mut s, 1.7) && s.edge == 0.0 && s.phase == 0.0);
    }

    #[test]
    fn letters_read_in_both_themes() {
        for dark in [true, false] {
            let ground = glass::mix(glass::of(dark).base, HALO, 0.5);
            assert!(LETTERS.iter().all(|c| glass::contrast(readable(rgb(*c), ground, dark), ground) >= 4.5));
        }
    }

    #[test]
    fn the_glow_stays_at_the_edges() {
        let win = Rect::from_min_size(egui::Pos2::ZERO, vec2(760.0, 520.0));
        let m = edge_mesh(win, 1.6, 0.3, 1.0);
        assert!(m.is_valid() && m.vertices.iter().all(|v| win.expand(0.01).contains(v.pos) && !win.shrink(70.0).contains(v.pos)));
        assert!((mirror(0.25), mirror(1.25), mirror(-0.25)) == (0.25, 0.75, 0.25));
    }

    #[test]
    fn selected_letters_stay_readable() {
        let ctx = egui::Context::default();
        glass::style(&ctx);
        let id = egui::Id::unique("field");
        ctx.memory_mut(|m| m.request_focus(id));
        let (mut text, mut glow) = (String::new(), SearchGlow { letters: 1.0, ..Default::default() });
        let mut colours = |event: egui::Event| {
            let mut out = ctx.run_ui(egui::RawInput { events: vec![event], ..Default::default() }, |ui| {
                let under = ui.painter().add(Shape::Noop);
                let r = ui.add(egui::TextEdit::singleline(&mut text).id(id));
                glow.text(ui, under, &r, false);
            });
            out.textures_delta.clear();
            let galley = out.shapes.iter().find_map(|s| if let Shape::Text(t) = &s.shape { Some(t.galley.clone()) } else { None }).unwrap();
            let v = &galley.rows[0].visuals;
            v.mesh.vertices[v.glyph_vertex_range.clone()].iter().map(|p| p.color).collect::<HashSet<_>>()
        };
        let typed = colours(egui::Event::Text("lofi".into()));
        assert!(typed.len() > 2 && !typed.contains(&INK));
        let all = egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND };
        assert_eq!(colours(all), HashSet::from([INK]));
    }
}
