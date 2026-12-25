//! What the player does beyond its bar: keys, what they say over the video, the right click menu,
//! Stats for nerds, the sleep timer, and picture in picture.

use egui::{Popup, ViewportCommand as Cmd, WindowLevel};

use super::player::hms;
use super::*;

const PIP: egui::Vec2 = vec2(480.0, 270.0);
/// `main` gives the window its least size; picture in picture is under it.
const MIN: egui::Vec2 = vec2(760.0, 520.0);

/// Said over the video, and when.
pub(super) type Flash = (Option<Icon>, String, f64);

/// When to pause for the night.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sleep {
    At(Instant),
    EndOfVideo,
}

/// The window as it was: where, how big, and whether maximised.
#[derive(Clone, Copy)]
pub(super) struct Normal {
    at: egui::Pos2,
    size: egui::Vec2,
    maximized: bool,
}

const KEYS: [(&str, &str); 19] = [
    ("Alt+←", "Back"),
    ("K or Space", "Play, pause"),
    ("← →", "Back, on 5 seconds"),
    ("J L", "Back, on 10 seconds"),
    ("0 – 9", "Jump to a tenth of the video"),
    ("Home End", "Start, end"),
    (", .", "Frame by frame, when paused"),
    ("< >", "Slower, faster"),
    ("↑ ↓", "Volume"),
    ("M", "Mute"),
    ("C", "Captions"),
    ("F", "Full screen"),
    ("T", "Cinema mode"),
    ("I", "Mini player"),
    ("P", "Picture in picture"),
    ("Shift+N", "Next video"),
    ("Shift+P", "Previous video"),
    ("Enter Esc", "Up next: play it now, cancel"),
    ("?", "This list"),
];

/// Use the modifiers at key-down. Consume repeats too so a held Alt+Left
/// neither walks the whole history nor seeks in the player.
pub(super) fn back_pressed(ctx: &egui::Context) -> bool {
    let mut back = false;
    ctx.input_mut(|i| i.events.retain(|e| {
        if let egui::Event::Key { key: Key::ArrowLeft, pressed: true, repeat, modifiers, .. } = e
            && modifiers.matches_exact(egui::Modifiers::ALT)
        {
            back |= !repeat;
            return false;
        }
        true
    }));
    back
}

/// Pressed just now, not held down, and not a shortcut with Ctrl or Alt.
pub(super) fn tapped(ctx: &egui::Context, k: Key) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if *key == k && !modifiers.command && !modifiers.alt)))
}

pub(super) fn paint_flash(flash: &Option<Flash>, ui: &mut Ui, pic: Option<(egui::TextureId, Rect)>, rect: Rect) {
    let Some((icon, text, at)) = flash else { return };
    let age = (ui.input(|i| i.time) - at) as f32;
    if age > 0.8 {
        return;
    }
    ui.ctx().request_repaint();
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.set_opacity(((0.8 - age) / 0.25).min(1.0));
    let p = child.painter();
    let galley = p.layout_no_wrap(tr(text).to_owned(), glass::semibold(18.0), Color32::WHITE);
    let ink = if icon.is_some() { 32.0 } else { 0.0 };
    let r = Rect::from_center_size(rect.center(), vec2(galley.size().x + ink + 40.0, 48.0));
    glass::frost(p, pic, r, 24.0);
    if let Some(i) = icon {
        paint_icon(&child, *i, pos2(r.left() + 30.0, r.center().y), 22.0, Color32::WHITE);
    }
    p.galley(pos2(r.left() + 20.0 + ink, r.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
}

/// Shift with the key just pressed, even when both are up again by the end of a slow frame.
pub(super) fn shifted(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, modifiers, .. } if modifiers.shift)))
}

impl App {
    /// Says `text` in the middle of the video for a moment.
    pub(super) fn flash(&mut self, icon: Option<Icon>, text: String) {
        self.flash = Some((icon, text, self.ctx.input(|i| i.time)));
    }

    pub(super) fn player_keys(&mut self, ctx: &egui::Context) {
        let tap = |k: Key| tapped(ctx, k);
        let shift = shifted(ctx);
        if tap(Key::Questionmark) || (shift && tap(Key::Slash)) {
            self.keys_open = true;
        }
        if tap(Key::P) {
            if shift { self.prev_video() } else { self.toggle_pip() }
        }
        // A button the keyboard is on takes the space bar as its click.
        if tap(Key::K) || (tap(Key::Space) && ctx.memory(|m| m.focused().is_none())) {
            self.toggle_play();
        }
        // Held down, these go on.
        let n = |k: Key| ctx.input(|i| if i.modifiers.command || i.modifiers.alt { 0 } else { i.num_presses(k) }) as f64;
        let louder = n(Key::ArrowUp) - n(Key::ArrowDown);
        if louder != 0.0 {
            (self.settings.volume, self.settings.muted) = ((self.settings.volume + 5.0 * louder).clamp(0.0, 100.0), false);
            self.apply_audio();
            self.flash_volume();
        }
        if tap(Key::M) {
            self.settings.muted = !self.settings.muted;
            self.apply_audio();
            self.flash_volume();
        }
        let (slower, faster) = (tap(Key::Comma), tap(Key::Period));
        if shift && (slower || faster) {
            let i = SPEEDS.iter().position(|s| *s == self.settings.speed).unwrap_or(3);
            self.settings.speed = SPEEDS[if faster { (i + 1).min(SPEEDS.len() - 1) } else { i.saturating_sub(1) }];
            self.apply_audio();
            self.flash(None, format!("{}x", self.settings.speed));
        }
        let Some(Ok(p)) = &self.player else { return };
        let frames = n(Key::Period) - n(Key::Comma);
        if !shift && frames != 0.0 && p.paused() {
            p.step(frames);
        }
        let by = 5.0 * (n(Key::ArrowRight) - n(Key::ArrowLeft)) + 10.0 * (n(Key::L) - n(Key::J));
        let dur = p.duration();
        let tenth = [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().position(tap).map(|i| dur * i as f64 / 10.0);
        let to = tenth.or(tap(Key::Home).then_some(0.0)).or(tap(Key::End).then_some(dur - 0.5)).filter(|_| dur > 0.0);
        if let Some(to) = to {
            p.seek(to);
            self.flash(None, hms(to));
        } else if by != 0.0 {
            p.seek_by(by);
            self.flash(None, trf!("{} s", if by > 0.0 { format!("+{by}") } else { format!("\u{2212}{}", -by) }));
        }
    }

    fn flash_volume(&mut self) {
        let silent = self.settings.muted || self.settings.volume == 0.0;
        self.flash(Some(if silent { icon::MUTE } else { icon::VOLUME }), if self.settings.muted { "Muted".into() } else { format!("{:.0}%", self.settings.volume) });
    }

    pub(super) fn toggle_play(&self) {
        let Some(Ok(p)) = &self.player else { return };
        // At the end, from the start again: seeking off the end plays.
        if p.ended() { p.seek(0.0) } else { p.toggle() }
    }

    /// The list of keys, and the notice, over everything.
    pub(super) fn overlays(&mut self, ctx: &egui::Context) {
        if self.keys_open {
            let r = egui::Modal::new(egui::Id::unique("keys")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(24)).show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 0.0;
                ui.label(RichText::new(tr("Keys")).font(glass::bold(18.0)));
                ui.add_space(8.0);
                egui::Grid::new("keys").num_columns(2).spacing([28.0, 6.0]).show(ui, |ui| {
                    for (key, does) in KEYS {
                        ui.label(RichText::new(tr(key)).font(glass::semibold(14.0)));
                        ui.weak(tr(does));
                        ui.end_row();
                    }
                });
            });
            self.keys_open = !r.should_close();
        }
        self.link_box(ctx);
        self.show_notice(ctx);
    }

    /// Right click on the video. Whether it is open.
    pub(super) fn video_menu(&mut self, resp: &egui::Response) -> bool {
        let Some(id) = self.now.as_ref().map(|n| n.video.id.clone()) else { return false };
        let (looped, at) = match &self.player {
            Some(Ok(p)) => (p.looped(), p.position() as u64),
            _ => (false, 0),
        };
        let mut copied = None;
        let open = Popup::context_menu(resp).show(|ui| {
            if ui.selectable_label(looped, tr("Loop")).clicked()
                && let Some(Ok(p)) = &self.player
            {
                p.set_loop(!looped);
            }
            let url = format!("https://youtu.be/{id}");
            if ui.button(tr("Copy link")).clicked() {
                copied = Some(url.clone());
            }
            if ui.button(tr("Copy link at current time")).clicked() {
                copied = Some(format!("{url}?t={at}"));
            }
            if ui.selectable_label(self.stats, tr("Stats for nerds")).clicked() {
                self.stats = !self.stats;
            }
        });
        let open = open.is_some();
        if let Some(url) = copied {
            self.ctx.copy_text(url);
            self.say("Link copied");
        }
        open
    }

    pub(super) fn paint_stats(&self, ui: &Ui, rect: Rect) {
        let (true, Some(Ok(p)), Some(now)) = (self.stats, &self.player, &self.now) else { return };
        let get = |k: &str| p.get_string(k).filter(|s| !s.is_empty()).unwrap_or_else(|| "–".into());
        let num = |k: &str| get(k).parse::<f64>().map_or("–".into(), |v| format!("{v:.1}"));
        let ppp = ui.ctx().pixels_per_point();
        let hw = get("hwdec-current");
        let lines = [
            ("Video", now.video.id.clone()),
            ("Resolution", trf!("{}×{} at {} fps", get("width"), get("height"), num("container-fps"))),
            ("Shown at", format!("{:.0}×{:.0}", rect.width() * ppp, rect.height() * ppp)),
            ("Codecs", format!("{} / {}", get("video-format"), get("audio-codec-name"))),
            ("Decoder", if matches!(hw.as_str(), "no" | "–") { "CPU".into() } else { format!("GPU ({hw})") }),
            ("Dropped frames", trf!("{} shown late, {} not decoded", get("frame-drop-count"), get("decoder-frame-drop-count"))),
            ("Cache", trf!("{} s", num("demuxer-cache-duration"))),
        ];
        let font = FontId::proportional(12.5);
        let mut text = LayoutJob::default();
        let mut names = LayoutJob::default();
        for (i, (k, v)) in lines.into_iter().enumerate() {
            let nl = if i > 0 { "\n" } else { "" };
            names.append(&format!("{nl}{}", tr(k)), 0.0, egui::TextFormat::simple(font.clone(), Color32::from_gray(190)));
            text.append(&format!("{nl}{v}"), 0.0, egui::TextFormat::simple(font.clone(), Color32::WHITE));
        }
        let (names, text) = (ui.painter().layout_job(names), ui.painter().layout_job(text));
        let col = names.size().x + 18.0;
        // Under where "Skipped sponsor" shows.
        let r = Rect::from_min_size(rect.min + vec2(16.0, 62.0), vec2(col + text.size().x, text.size().y) + vec2(28.0, 22.0));
        ui.painter().rect_filled(r, 10.0, Color32::from_black_alpha(190));
        ui.painter().galley(r.min + vec2(14.0, 11.0), names, Color32::WHITE);
        ui.painter().galley(r.min + vec2(14.0 + col, 11.0), text, Color32::WHITE);
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    // ------------------------------------------------------------------ picture in picture

    /// Remembers the window as it is in ordinary use, to put it back so.
    pub(super) fn note_window(&mut self, ctx: &egui::Context) {
        if self.fullscreen || self.pip {
            return;
        }
        ctx.input(|i| {
            let v = i.viewport();
            if v.fullscreen == Some(true) || v.minimized == Some(true) {
                return;
            }
            let maximized = v.maximized == Some(true);
            // Just maximised, or about to be, it can be that size before it says so.
            if !maximized && v.monitor_size.zip(v.outer_rect).is_some_and(|(m, o)| o.width() >= m.x && o.height() >= m.y * 0.9) {
                return;
            }
            if let (Some(o), Some(inner)) = (v.outer_rect, v.inner_rect)
                && (inner.width() >= MIN.x - 1.0 || self.normal.is_none())
            {
                // Maximised, it keeps the size it goes back to.
                let before = self.normal.filter(|_| maximized);
                self.normal = Some(Normal { at: before.map_or(o.min, |n| n.at), size: before.map_or(inner.size(), |n| n.size), maximized });
            }
        });
    }

    /// The window shrinks to the video, on top of every other; or goes back to what it was.
    pub(super) fn toggle_pip(&mut self) {
        let Some(n) = self.normal.filter(|_| self.now.is_some()) else { return };
        let send = |cmds: Vec<Cmd>| cmds.into_iter().for_each(|c| self.ctx.send_viewport_cmd(c));
        if self.pip {
            send(vec![Cmd::WindowLevel(WindowLevel::Normal), Cmd::Decorations(true), Cmd::InnerSize(n.size), Cmd::OuterPosition(n.at), Cmd::MinInnerSize(MIN)]);
            if n.maximized {
                send(vec![Cmd::Maximized(true)]);
            }
        } else {
            // In the bottom right of the screen the window is on, or of the window.
            let corner = self.ctx.input(|i| i.viewport().outer_rect).map_or(n.at + n.size, |r| r.max);
            send(vec![Cmd::Fullscreen(false), Cmd::Maximized(false), Cmd::MinInnerSize(vec2(240.0, 135.0)), Cmd::Decorations(false), Cmd::InnerSize(PIP), Cmd::OuterPosition(corner - PIP - vec2(24.0, 24.0)), Cmd::WindowLevel(WindowLevel::AlwaysOnTop)]);
            self.fullscreen = false;
        }
        self.pip = !self.pip;
    }
}

/// The wheel's notches, run off as a browser does: 100 points each, easing in and out over a fifth
/// of a second. egui's own way is 40 of them at a jerk.
#[derive(Default)]
pub(super) struct Glide {
    pub(super) touchpad: super::touchpad::Touchpad,
    left: egui::Vec2,
    speed: egui::Vec2,
    modifiers: egui::Modifiers,
    at: f64,
    /// How fast it is run off: a touchpad's moves only just enough to fill the frames between them.
    pull: f32,
}

impl Glide {
    /// Takes the notches out of `input` and puts this frame's part of the way in. Whether there is more.
    pub(super) fn step(&mut self, input: &mut egui::RawInput) -> bool {
        const NOTCH: f32 = 100.0;
        const WHEEL: f32 = 18.0;
        const TOUCHPAD: f32 = 45.0;
        let now = input.time.unwrap_or(self.at + input.predicted_dt as f64);
        if !input.focused {
            self.touchpad = Default::default();
        } else if let Some(more) = self.touchpad.step(input, now) {
            (self.left, self.speed) = Default::default();
            self.at = now;
            return more;
        }
        let still = self.left == egui::Vec2::ZERO;
        input.events.retain(|e| {
            let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, modifiers, .. } = e else { return true };
            if modifiers.ctrl || modifiers.command {
                return true;
            }
            self.modifiers = *modifiers;
            // Windows gives a touchpad's moves as bits of a notch, and fewer of them than there are frames.
            self.pull = if delta.length() < 0.99 { TOUCHPAD } else { WHEEL };
            // Turned back: at once.
            if self.left.dot(*delta) < 0.0 {
                (self.left, self.speed) = Default::default();
            }
            self.left += *delta * NOTCH;
            false
        });
        // Whole frames of the screen: the clock wavers around them, and that would show.
        let frame = input.predicted_dt;
        let dt = if still { frame } else { ((now - self.at) as f32 / frame).round().max(1.0) * frame }.min(0.05);
        self.at = now;
        // A spring that never swings past, solved exactly, so any frame rate goes the same way.
        let (fade, push) = ((-self.pull * dt).exp(), (self.left * self.pull - self.speed) * dt);
        let mut left = (self.left + push) * fade;
        self.speed = (self.speed + push * self.pull) * fade;
        if left.length() < 0.5 {
            (left, self.speed) = Default::default();
        }
        let way = self.left - left;
        self.left = left;
        if way == egui::Vec2::ZERO {
            return false;
        }
        // Longer ones egui would smooth again.
        let n = (way.length() / 7.0).ceil().max(1.0);
        let part = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: way / n, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: self.modifiers };
        input.events.extend(std::iter::repeat_n(part, n as usize));
        self.left != egui::Vec2::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_glides_all_its_way_and_a_touchpad_follows_closely() {
        let mut g = Glide::default();
        let mut t = 0.0;
        // How far it goes in a frame, with the wheel turned by `lines`.
        let mut frame = |lines: f32| {
            t += 1.0 / 144.0;
            let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, lines), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Default::default() };
            let mut input = egui::RawInput { time: Some(t), predicted_dt: 1.0 / 144.0, events: if lines == 0.0 { vec![] } else { vec![wheel] }, ..Default::default() };
            let more = g.step(&mut input);
            let way: f32 = input.events.iter().map(|e| if let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } = e { assert!(delta.y.abs() < 8.0); delta.y } else { 0.0 }).sum();
            (way, more)
        };
        let mut ways = vec![frame(-1.0).0];
        while ways.len() < 200 {
            let (way, more) = frame(0.0);
            ways.push(way);
            if !more {
                break;
            }
        }
        assert!((ways.iter().sum::<f32>() + 100.0).abs() < 0.01 && (30..72).contains(&ways.len()), "{ways:?}");
        // In and out, never back, and no frame a jump.
        assert!(ways[0] > -2.0 && ways.iter().all(|w| (-6.0..=0.0).contains(w)), "{ways:?}");
        // Moves every other frame come out even, and stop with the fingers.
        let ways: Vec<f32> = (0..60).map(|i| frame(if i % 2 == 0 { -0.1 } else { 0.0 }).0).collect();
        assert!(ways[20..].iter().all(|w| (-6.0..=-4.0).contains(w)), "{ways:?}");
        let rest: Vec<f32> = (0..40).map(|_| frame(0.0).0).collect();
        assert!((ways.iter().chain(&rest).sum::<f32>() + 300.0).abs() < 0.6, "{rest:?}");
    }

    #[test]
    fn alt_left_goes_back_once_and_respects_focus_and_modifiers() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let ctx = egui::Context::default();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        app.go(Page::History);
        app.open(Page::Saved);
        let press = |app: &mut App, modifiers, typing, release| {
            let key = |pressed| egui::Event::Key { key: Key::ArrowLeft, physical_key: None, pressed, repeat: false, modifiers };
            let mut events = vec![key(true)];
            if release {
                events.push(key(false));
            }
            ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                if typing {
                    ui.text_edit_singleline(&mut app.query).request_focus();
                }
                app.keys(ui.ctx());
            }).textures_delta.clear();
        };
        let alt = egui::Modifiers::ALT;
        press(&mut app, egui::Modifiers::NONE, false, true);
        press(&mut app, alt | egui::Modifiers::SHIFT, false, true);
        assert!(app.page() == Page::Saved);
        press(&mut app, alt, false, false);
        press(&mut app, alt, false, true);
        assert!(app.page() == Page::History);
        app.keys_open = true;
        press(&mut app, alt, false, true);
        app.keys_open = false;
        press(&mut app, alt, true, true);
        assert!(app.page() == Page::History);
    }

    #[test]
    fn keys_change_speed_and_volume_and_open_the_list() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let ctx = egui::Context::default();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        app.now = Some(Now::new(Video::default()));
        let mut press = |key: Key, modifiers: egui::Modifiers| {
            for pressed in [true, true, false] {
                let events = vec![egui::Event::ModifiersChanged(modifiers), egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }];
                ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| app.keys(ui.ctx())).textures_delta.clear();
            }
            (app.settings.speed, app.settings.volume, app.settings.muted, app.keys_open)
        };
        let shift = egui::Modifiers::SHIFT;
        assert_eq!(press(Key::Period, shift), (1.25, 100.0, false, false));
        press(Key::Comma, shift);
        assert_eq!(press(Key::Comma, shift), (0.75, 100.0, false, false));
        // Held, the volume goes on; mute does not flicker, nor listen to Ctrl+M.
        assert_eq!(press(Key::ArrowDown, Default::default()).1, 90.0);
        assert!(press(Key::M, Default::default()).2 && press(Key::M, egui::Modifiers::COMMAND).2);
        assert!(press(Key::Slash, shift).3);
    }
}
