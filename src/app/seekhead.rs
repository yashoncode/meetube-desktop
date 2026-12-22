//! Where the played part of a seek bar ends: its thumb and its light.

use egui::{Mesh, Pos2, Shape, Stroke, TextureHandle};

use super::*;

pub(super) const THUMBS: [&str; 6] = ["Circle", "Handle", "Heart", "Diamond", "None", "Your picture"];
/// The place of "Your picture" in it.
pub(super) const PICTURE: usize = 5;

fn picture_id() -> egui::Id {
    egui::Id::unique("seek-thumb")
}

/// The user's picture, small, for `thumb` to draw. One that can't be read changes nothing.
pub(super) fn load(ctx: &egui::Context, file: &str) -> Result<(), &'static str> {
    // ponytail: read where it is and held still; phone GIFs move, for which `image` needs its gif feature.
    const MAX: u64 = 20 << 20;
    let len = std::fs::metadata(file).map_err(|_| "The seek bar's picture isn't there any more")?.len();
    if len > MAX {
        return Err("A picture for the seek bar can be 20 MB at most");
    }
    let bytes = std::fs::read(file).map_err(|_| "That picture can't be read")?;
    let img = image::load_from_memory(&bytes).map_err(|_| "That isn't a PNG, JPEG or WebP picture")?.thumbnail(128, 128).to_rgba8();
    let img = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img);
    let tex = ctx.load_texture("seek-thumb", img, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
    ctx.data_mut(|d| d.insert_temp(picture_id(), tex));
    Ok(())
}

/// The thumb at `kind` in `THUMBS`, `r` the circle's radius.
pub(super) fn thumb(ui: &Ui, kind: usize, c: Pos2, r: f32) {
    let (p, color) = (ui.painter(), glass::seek());
    match kind {
        1 => {
            p.rect_filled(Rect::from_center_size(c, vec2(0.75, 2.6) * r), r, color);
        }
        2 => paint_icon(ui, icon::HEART, c, r * 3.0, color),
        3 => {
            let r = r * 1.25;
            p.add(Shape::convex_polygon(vec![c - vec2(0.0, r), c + vec2(r, 0.0), c + vec2(0.0, r), c - vec2(r, 0.0)], color, Stroke::NONE));
        }
        4 => {}
        n => match ui.data(|d| d.get_temp::<TextureHandle>(picture_id())).filter(|_| n == PICTURE) {
            Some(t) => {
                let size = t.size_vec2();
                p.image(t.id(), Rect::from_center_size(c, size * (r * 4.0 / size.max_elem())), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                p.circle_filled(c, r, color);
            }
        },
    }
}

/// The light round the end `c` of a played part that began at `from`: mobile's oval, drawn out
/// into a tail behind. `k` is its size.
pub(super) fn glow(p: &egui::Painter, c: Pos2, from: f32, k: f32) {
    if !glass::tune().seek_glow {
        return;
    }
    // A bell rather than a straight ramp: no visible edge.
    const FADE: [(f32, f32); 5] = [(0.2, 0.78), (0.4, 0.45), (0.6, 0.2), (0.8, 0.06), (1.0, 0.0)];
    const N: u32 = 32;
    let color = glass::seek().gamma_multiply(0.85);
    let (ahead, behind) = (22.0 * k, (64.0 * k).min(c.x - from).max(22.0 * k));
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    for (ring, (out, light)) in (0..).zip(FADE) {
        for i in 0..N {
            let way = egui::Vec2::angled(i as f32 / N as f32 * std::f32::consts::TAU) * out;
            m.colored_vertex(c + way * vec2(if way.x < 0.0 { behind } else { ahead }, 15.0 * k), color.gamma_multiply(light));
            let (a, b) = (1 + ring * N + i, 1 + ring * N + (i + 1) % N);
            if ring == 0 {
                m.add_triangle(0, a, b);
            } else {
                m.add_triangle(a - N, a, b);
                m.add_triangle(a - N, b, b - N);
            }
        }
    }
    p.add(m);
}
