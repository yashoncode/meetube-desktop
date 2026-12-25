//! Sound in Settings, and the same in a panel over the player: the equalizer and headphone
//! correction, the effects, and which sound plays where.

use std::cell::{Cell, OnceCell, RefCell};

use egui::{Response, Role, Stroke, WidgetInfo};

use super::browse::setting;
use super::*;
use crate::sound::{self as model, BANDS, Chain, Headphones, MAX_DB, Model, PRESETS, SPATIAL, Sound};

const TABS: [&str; 3] = ["Equalizer", "Effects", "Output"];
/// The languages people dub into, for "Audio language".
const LANGUAGES: [(&str, &str); 27] = [
    ("", "Original"),
    ("en", "English"),
    ("ar", "Arabic"),
    ("bn", "Bangla"),
    ("zh", "Chinese"),
    ("nl", "Dutch"),
    ("fr", "French"),
    ("de", "German"),
    ("hi", "Hindi"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("kn", "Kannada"),
    ("ko", "Korean"),
    ("ml", "Malayalam"),
    ("mr", "Marathi"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("pa", "Punjabi"),
    ("ru", "Russian"),
    ("es", "Spanish"),
    ("ta", "Tamil"),
    ("te", "Telugu"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("vi", "Vietnamese"),
];

enum Got {
    Models(anyhow::Result<Vec<Model>>),
    Correction(String, anyhow::Result<String>),
}

#[derive(Default)]
pub(super) struct SoundUi {
    /// The panel over the player.
    pub open: bool,
    tab: usize,
    /// What mpv was last given.
    pub(super) sent: RefCell<Option<Chain>>,
    /// Levels changed in the running filters, and when: the chain is to be built with them.
    unkept: Cell<Option<Instant>>,
    /// The filters this libmpv lacks.
    missing: OnceCell<Vec<&'static str>>,
    /// Whether it has `pitch`: asked once, since mpv may keep a frame waiting for the answer.
    pitch: OnceCell<bool>,
    /// The sound picked for one video: its id, the track's.
    pub(super) track: Option<(String, String)>,
    /// mpv's outputs, name and description, and when the list was last looked at.
    devices: Vec<(String, String)>,
    looked: Option<Instant>,
    picking: bool,
    query: String,
    models: Vec<Model>,
    /// The models `query` finds.
    found: Vec<usize>,
    status: &'static str,
    got: Option<Receiver<Got>>,
}

impl App {
    /// The sound `s` plays in `video`.
    pub(super) fn audio_of<'a>(&self, video: &str, s: &'a Streams) -> &'a yt::AudioTrack {
        let picked = self.sound.track.as_ref().filter(|(v, _)| v == video).map(|(_, t)| t.as_str());
        s.audio(picked, &self.settings.sound.language, self.settings.sound.auto_dubs)
    }

    pub(super) fn audio_url<'a>(&self, video: &str, s: &'a Streams) -> &'a str {
        let a = self.audio_of(video, s);
        if self.settings.sound.small { &a.small_url } else { &a.url }
    }

    /// The streams of the video playing.
    fn playing(&self) -> Option<(&str, &Streams)> {
        let id = &self.now.as_ref()?.video.id;
        Some((id, self.streams.get(id)?.1.as_ref().ok()?))
    }

    /// Gives mpv all of it. `keep`: see `Chain::apply`.
    pub(super) fn apply_sound(&self, p: &mpv::Player, keep: bool) {
        let s = &self.settings.sound;
        // Some of these start the output again: only what changed.
        let set = |name: &str, value: &str| {
            if p.get_string(name).is_some_and(|v| v != value) {
                log::debug!("{name}={value}");
                p.set(name, value);
            }
        };
        set("audio-pitch-correction", if s.keep_pitch { "yes" } else { "no" });
        set("pitch", &format!("{:.6}", 2f64.powf(s.pitch as f64 / 12.0)));
        let loud = self.playing().filter(|_| s.level).map_or(0.0, |(id, st)| self.audio_of(id, st).loudness.clamp(0.0, 20.0));
        set("volume-gain", &format!("{:.6}", 0.0 - loud));
        // An output that isn't there now would be silence.
        let device = s.device.as_ref().map(|d| d.0.as_str()).filter(|d| devices(p).iter().any(|(n, _)| n == d));
        set("audio-device", device.unwrap_or("auto"));
        set("audio-exclusive", if s.exclusive { "yes" } else { "no" });
        if (p.get_string("vid").as_deref() == Some("no")) != s.audio_only {
            p.set("vid", if s.audio_only { "no" } else { "auto" });
        }
        let missing = self.sound.missing.get_or_init(|| Chain::missing(p));
        let chain = if missing.is_empty() { Chain::new(s) } else { Chain::default() };
        let mut sent = self.sound.sent.borrow_mut();
        if sent.as_ref() != Some(&chain) || keep {
            let unkept = chain.apply(p, sent.as_ref(), keep);
            self.sound.unkept.set(unkept.then(Instant::now));
            *sent = Some(chain);
        }
    }

    /// The panel over the player, and what follows a drag: called every frame.
    pub(super) fn sound_panel(&mut self, ctx: &egui::Context) {
        self.take_autoeq();
        if let Some(at) = self.sound.unkept.get() {
            let wait = Duration::from_millis(300).saturating_sub(at.elapsed());
            if ctx.input(|i| i.pointer.any_down()) || !wait.is_zero() {
                ctx.request_repaint_after(wait.max(Duration::from_millis(50)));
            } else if let Some(Ok(p)) = &self.player {
                self.apply_sound(p, true);
            }
        }
        if !self.sound.open {
            return;
        }
        // Escape closes it first, then leaves full screen.
        if !matches!(self.page(), Page::Watch(_)) || (!egui::Popup::is_any_open(ctx) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))) {
            self.sound.open = false;
            return;
        }
        let win = ctx.content_rect();
        let size = vec2(460.0f32.min(win.width() - 32.0), (win.height() - 100.0).clamp(200.0, 620.0));
        let g = glass::of(ctx.global_style().visuals.dark_mode);
        let frame = egui::Frame::new().fill(g.solid).stroke(Stroke::new(1.0, g.line)).corner_radius(glass::RADIUS).shadow(ctx.global_style().visuals.window_shadow).inner_margin(20);
        egui::Window::new("Sound").title_bar(false).resizable(false).frame(frame).default_pos(pos2(win.right() - size.x - 24.0, win.top() + 64.0)).default_size(size).show(ctx, |ui| {
            ui.set_width(size.x - 40.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Sound")).font(glass::bold(20.0)).color(g.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if g.icon_button(ui, icon::CLOSE, 36.0, false, "Close").clicked() {
                        self.sound.open = false;
                    }
                });
            });
            egui::ScrollArea::vertical().max_height(size.y - 100.0).show(ui, |ui| self.sound_settings(ui));
        });
    }

    /// Every setting of the sound, heard as it changes.
    pub(super) fn sound_settings(&mut self, ui: &mut Ui) {
        let g = Glass::of(ui);
        let url = |app: &Self| app.playing().map(|(id, s)| app.audio_url(id, s).to_owned());
        let (was, was_url) = (self.settings.sound.clone(), url(self));
        if let Some(t) = g.track(ui, &TABS, self.sound.tab) {
            self.sound.tab = t;
        }
        ui.add_space(8.0);
        let missing = self.sound.missing.get().filter(|m| !m.is_empty() && self.sound.tab < 2);
        if let Some(m) = missing {
            ui.label(RichText::new(trf!("These are off: this libmpv was built without {}", m.join(", "))).color(g.weak));
        }
        let able = missing.is_none();
        ui.add_enabled_ui(able, |ui| match self.sound.tab {
            0 => self.equalizer(ui, &g),
            1 => self.effects(ui, &g),
            _ => self.output(ui, &g),
        });
        if self.settings.sound != Sound::default() {
            ui.add_space(8.0);
            if ui.button(tr("Reset sound to default")).clicked() {
                self.settings.sound = Sound::default();
                self.sound.track = None;
            }
        }
        if self.settings.sound != was {
            self.apply_audio();
        }
        // Another language or quality: the video goes on from where it is.
        if url(self) != was_url {
            self.replay();
        }
    }

    fn equalizer(&mut self, ui: &mut Ui, g: &Glass) {
        let s = &mut self.settings.sound;
        setting(ui, g, "Equalizer", "", 220.0, |ui| {
            g.switch(ui, &mut s.eq, "Equalizer");
            let names: Vec<&str> = PRESETS.iter().map(|p| p.0).chain(["Custom"]).collect();
            if s.eq && let Some(i) = choice(ui, "Preset", 150.0, &names, s.preset.unwrap_or(PRESETS.len()).min(PRESETS.len())) {
                s.preset = (i < PRESETS.len()).then_some(i);
            }
        });
        if s.eq {
            if let Some(bands) = eq_graph(ui, g, s) {
                (s.bands, s.preset) = (bands, None);
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Double click a band for 0")).font(FontId::proportional(13.0)).color(g.weak));
                if s.levels() != [0.0; 10] {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(tr("Reset")).clicked() {
                            (s.bands, s.preset) = ([0.0; 10], None);
                        }
                    });
                }
            });
            ui.add_space(8.0);
        }
        let name = s.headphones.as_ref().map(|h| h.name.clone());
        setting(ui, g, "Headphone correction", name.as_deref().unwrap_or("Off. Pick your headphones to make them sound neutral"), 150.0, |ui| {
            if name.is_some() && g.icon_button(ui, icon::CLOSE, 36.0, false, "Turn the correction off").clicked() {
                s.headphones = None;
            }
            if ui.button(tr(if self.sound.picking { "Done" } else if name.is_some() { "Change" } else { "Choose" })).clicked() {
                self.sound.picking = !self.sound.picking;
            }
        });
        if self.sound.picking {
            self.headphone_picker(ui, g);
        }
    }

    fn headphone_picker(&mut self, ui: &mut Ui, g: &Glass) {
        let ctx = ui.ctx().clone();
        let http = self.yt.http.clone();
        let s = &mut self.sound;
        if s.models.is_empty() && s.got.is_none() && s.status.is_empty() {
            s.status = "Loading the headphone list…";
            let http = http.clone();
            s.got = Some(ask(&ctx, async move { Got::Models(model::autoeq_models(&http).await) }));
        }
        let field = ui.add(egui::TextEdit::singleline(&mut s.query).hint_text(tr("Search headphones")).desired_width(f32::INFINITY).margin(vec2(14.0, 9.0)));
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, tr("Search headphones")));
        if field.changed() || (s.found.is_empty() && s.query.is_empty()) {
            let q = s.query.to_lowercase();
            s.found = s.models.iter().enumerate().filter(|(_, m)| q.split_whitespace().all(|w| m.words.contains(w))).map(|(i, _)| i).collect();
        }
        if !s.status.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr(s.status)).color(g.weak));
                if s.got.is_none() && s.models.is_empty() && ui.button(tr("Try again")).clicked() {
                    s.status = "";
                }
            });
        } else if s.found.is_empty() {
            ui.label(RichText::new(tr("No headphones by that name")).color(g.weak));
        }
        const ROW: f32 = 46.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt("headphones").max_height(ROW * 5.0).auto_shrink([false, true]).show_rows(ui, ROW, s.found.len(), |ui, rows| {
            for m in rows.filter_map(|i| s.models.get(*s.found.get(i)?)) {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                g.state(ui.painter(), rect, 10.0, g.text, &resp);
                for (text, font, color, y) in [(m.name.clone(), glass::semibold(14.0), g.text, 5.0), (trf!("Measured by {}", m.source), FontId::proportional(12.5), g.weak, 25.0)] {
                    let mut job = LayoutJob::simple_singleline(text, font, color);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 24.0);
                    ui.painter().galley(rect.min + vec2(12.0, y), ui.painter().layout_job(job), color);
                }
                if named(resp, &trf!("{}, measured by {}", m.name, m.source)).clicked() {
                    s.status = "Getting the correction…";
                    let (name, url, http) = (m.name.clone(), m.url(), http.clone());
                    s.got = Some(ask(&ctx, async move { Got::Correction(name, model::fetch(&http, &url).await) }));
                }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Profiles by AutoEq (github.com/jaakkopasanen/AutoEq)")).font(FontId::proportional(12.5)).color(g.weak));
        ui.spacing_mut().item_spacing.y = 8.0;
    }

    /// AutoEq's list or correction, once it is here.
    fn take_autoeq(&mut self) {
        let Some(got) = self.sound.got.as_ref().and_then(|r| r.try_recv().ok()) else { return };
        let s = &mut self.sound;
        (s.got, s.status) = (None, "");
        let failed = |e: &dyn std::fmt::Display| {
            log::warn!("AutoEq: {e:#}");
            "Couldn't reach AutoEq. Check the connection and try again"
        };
        match got {
            Got::Models(Ok(m)) => (s.models, s.found) = (m, Vec::new()),
            Got::Models(Err(e)) => s.status = failed(&e),
            Got::Correction(name, Ok(text)) => {
                let h = Headphones { name, text };
                if h.parse().is_some() {
                    self.settings.sound.headphones = Some(h);
                    self.sound.picking = false;
                    self.apply_audio();
                } else {
                    s.status = failed(&"no filters in the profile");
                }
            }
            Got::Correction(_, Err(e)) => s.status = failed(&e),
        }
    }

    fn effects(&mut self, ui: &mut Ui, g: &Glass) {
        let s = &mut self.settings.sound;
        level(ui, g, "Volume boost", "Up to twice as loud", &mut s.boost, 100.0..=200.0, 5.0, 100.0, |v| if v > 100.0 { format!("{v:.0}%") } else { tr("Off").to_owned() });
        setting(ui, g, "Stable volume", "Evens out the loud and quiet parts", 48.0, |ui| {
            g.switch(ui, &mut s.stable, "Stable volume");
        });
        setting(ui, g, "Even out loudness", "Turns loud videos down to YouTube's normal level", 48.0, |ui| {
            g.switch(ui, &mut s.level, "Even out loudness");
        });
        let at = s.spatial.min(SPATIAL.len() - 1);
        setting(ui, g, "Spatial sound", SPATIAL[at].1, 130.0, |ui| {
            if let Some(i) = choice(ui, "Spatial sound", 110.0, &SPATIAL.map(|l| l.0), at) {
                s.spatial = i;
            }
        });
        level(ui, g, "Balance", "", &mut s.balance, -1.0..=1.0, 0.05, 0.0, |v| match (v * 100.0).round() {
            0.0 => tr("Centre").to_owned(),
            v if v < 0.0 => trf!("{}% left", format!("{:.0}", -v)),
            v => trf!("{}% right", format!("{:.0}", v)),
        });
        setting(ui, g, "Mono", "The same sound in both ears", 48.0, |ui| {
            g.switch(ui, &mut s.mono, "Mono");
        });
        // mpv has `pitch` since 0.40, and shifts it with the filter that keeps it at other speeds.
        if s.keep_pitch && self.player.as_ref().is_none_or(|p| p.as_ref().is_ok_and(|p| *self.sound.pitch.get_or_init(|| p.get_string("pitch").is_some()))) {
            level(ui, g, "Pitch", "", &mut s.pitch, -6.0..=6.0, 0.5, 0.0, |v| if v == 0.0 { tr("Normal").to_owned() } else { trf!("{} semitones", format!("{:+}", v)) });
        }
        setting(ui, g, "Natural voice", "Keeps the pitch when you speed up or slow down", 48.0, |ui| {
            if g.switch(ui, &mut s.keep_pitch, "Natural voice").changed() {
                s.pitch = 0.0;
            }
        });
    }

    fn output(&mut self, ui: &mut Ui, g: &Glass) {
        if let Some((id, tracks, at)) = self.playing().filter(|(_, s)| s.audio.len() > 1).map(|(id, s)| (id.to_owned(), s.audio.iter().map(|a| (a.id.clone(), a.name.clone())).collect::<Vec<_>>(), s.audio.iter().position(|a| a.id == self.audio_of(id, s).id))) {
            let names: Vec<&str> = tracks.iter().map(|t| t.1.as_str()).collect();
            setting(ui, g, "Audio track", "Of the video playing", 210.0, |ui| {
                if let Some(i) = choice(ui, "Audio track", 190.0, &names, at.unwrap_or(0)) {
                    self.sound.track = Some((id, tracks[i].0.clone()));
                }
            });
        }
        let s = &mut self.settings.sound;
        setting(ui, g, "Audio language", "For videos dubbed into it", 150.0, |ui| {
            if let Some(i) = choice(ui, "Audio language", 130.0, &LANGUAGES.map(|l| l.1), LANGUAGES.iter().position(|l| l.0 == s.language).unwrap_or(0)) {
                s.language = LANGUAGES[i].0.to_owned();
                self.sound.track = None;
            }
        });
        if !s.language.is_empty() {
            setting(ui, g, "Auto-dubbed audio", "YouTube's AI voices too, not just dubs by people", 48.0, |ui| {
                g.switch(ui, &mut s.auto_dubs, "Auto-dubbed audio");
            });
        }
        setting(ui, g, "Audio quality", "Data saver uses less than half", 170.0, |ui| {
            if let Some(i) = g.track(ui, &["High", "Data saver"], s.small as usize) {
                s.small = i == 1;
            }
        });
        setting(ui, g, "Audio only", "Stops the picture, to save data", 48.0, |ui| {
            g.switch(ui, &mut s.audio_only, "Audio only");
        });
        if self.sound.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.sound.devices = self.player.as_ref().and_then(|p| p.as_ref().ok()).map(devices).unwrap_or_default();
        }
        self.sound.looked = Some(Instant::now());
        let mut names = vec!["System default"];
        names.extend(self.sound.devices.iter().map(|d| d.1.as_str()));
        let mut at = s.device.as_ref().map_or(Some(0), |d| self.sound.devices.iter().position(|(n, _)| *n == d.0).map(|i| i + 1));
        // Picked, and not plugged in now: the system's plays until it is.
        let gone = s.device.as_ref().filter(|_| at.is_none()).map(|d| trf!("{} isn't connected", d.1));
        if gone.is_some() {
            at = Some(0);
        }
        setting(ui, g, "Output", gone.as_deref().unwrap_or(""), 250.0, |ui| {
            if let Some(i) = choice(ui, "Output", 230.0, &names, at.unwrap_or(0)) {
                s.device = (i > 0).then(|| self.sound.devices[i - 1].clone());
            }
        });
        setting(ui, g, "Exclusive mode", "MeeTube alone uses the output; other apps go quiet", 48.0, |ui| {
            g.switch(ui, &mut s.exclusive, "Exclusive mode");
        });
    }
}

/// Asks AutoEq; the answer arrives in the channel.
fn ask(ctx: &egui::Context, fut: impl Future<Output = Got> + Send + 'static) -> Receiver<Got> {
    let ((tx, rx), ctx) = (channel(), ctx.clone());
    tokio::spawn(async move {
        let _ = tx.send(fut.await);
        ctx.request_repaint();
    });
    rx
}

/// mpv's outputs but "auto", as (name, description).
pub(super) fn devices(p: &mpv::Player) -> Vec<(String, String)> {
    let list: Vec<HashMap<String, String>> = p.get_string("audio-device-list").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    list.into_iter().filter_map(|mut d| Some((d.remove("name")?, d.remove("description")?))).filter(|(n, _)| n != "auto").collect()
}

/// A drop-down; what was picked, when it changes.
fn choice(ui: &mut Ui, name: &str, w: f32, options: &[&str], at: usize) -> Option<usize> {
    let mut to = at;
    let r = egui::ComboBox::from_id_salt(name).selected_text(tr(options[at])).width(w).truncate().show_ui(ui, |ui| {
        for (i, o) in options.iter().enumerate() {
            ui.selectable_value(&mut to, i, tr(o));
        }
    });
    r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{}: {}", tr(name), tr(options[at]))));
    (to != at).then_some(to)
}

/// A row with a slider, drawn like the player's volume; a double click takes it to `rest`.
#[allow(clippy::too_many_arguments)]
fn level(ui: &mut Ui, g: &Glass, name: &str, sub: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f32, rest: f32, show: impl Fn(f32) -> String) {
    const W: f32 = 150.0;
    setting(ui, g, name, sub, W + 92.0, |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(W, 28.0), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::slider(true, *v as f64, tr(name)));
        let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 14.0, 4.0));
        let to = resp.interact_pointer_pos().map(|p| egui::remap_clamp(p.x, track.x_range(), range.clone())).map(|x| (x / step).round() * step);
        if let Some(to) = to.or_else(|| arrows(ui, &resp, false).map(|n| *v + n * step)) {
            *v = to.clamp(*range.start(), *range.end());
        }
        if resp.double_clicked() {
            *v = rest;
        }
        let x = |v: f32| egui::remap_clamp(v, range.clone(), track.x_range());
        let p = ui.painter();
        p.rect_filled(track, 2.0, g.hov);
        p.rect_filled(Rect::from_x_y_ranges(x(v.min(rest))..=x(v.max(rest)), track.y_range()), 2.0, g.accent);
        p.circle_filled(pos2(x(*v), track.center().y), 7.0, g.text);
        g.state(p, rect, 8.0, Color32::TRANSPARENT, &resp);
        resp.on_hover_cursor(CursorIcon::PointingHand);
        ui.label(RichText::new(show(*v)).font(FontId::proportional(13.0)).color(g.weak));
    });
}

/// How many steps the arrows ask of a slider the keyboard is on: up and down, or left and right.
fn arrows(ui: &Ui, resp: &Response, upright: bool) -> Option<f32> {
    if !resp.has_focus() {
        return None;
    }
    ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: !upright, vertical_arrows: upright, ..Default::default() }));
    let (more, less) = if upright { (Key::ArrowUp, Key::ArrowDown) } else { (Key::ArrowRight, Key::ArrowLeft) };
    let n = ui.input(|i| i.num_presses(more) as f32 - i.num_presses(less) as f32);
    (n != 0.0).then_some(n)
}

/// The equalizer's bands over the curve they make. The new levels, when one was moved.
fn eq_graph(ui: &mut Ui, g: &Glass, s: &Sound) -> Option<[f32; 10]> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
    let (levels, filters) = (s.levels(), s.eq_filters());
    ui.painter().rect_filled(rect, 14.0, g.surf);
    let plot = Rect::from_min_max(rect.min + vec2(34.0, 24.0), rect.max - vec2(10.0, 34.0));
    let y = |db: f32| egui::remap_clamp(db, -MAX_DB..=MAX_DB, plot.bottom_up_range());
    let small = FontId::proportional(12.0);
    for db in [MAX_DB, 0.0, -MAX_DB] {
        ui.painter().hline(plot.x_range(), y(db), Stroke::new(1.0, g.line));
        ui.painter().text(pos2(plot.left() - 8.0, y(db)), Align2::RIGHT_CENTER, if db == 0.0 { "0".into() } else { format!("{db:+}") }, small.clone(), g.weak);
    }
    // An octave to a band, so the curve's scale is the bands'.
    let step = plot.width() / BANDS.len() as f32;
    let mut mesh = egui::Mesh::default();
    let line: Vec<egui::Pos2> = (0..=plot.width() as usize / 3)
        .map(|i| {
            let x = i as f32 * 3.0;
            let at = pos2(plot.left() + x, y(model::response(&filters, BANDS[0] * 2f64.powf((x / step) as f64 - 0.5)) as f32));
            let n = 2 * i as u32;
            for p in [at, pos2(at.x, y(0.0))] {
                mesh.colored_vertex(p, g.accent.gamma_multiply(0.22));
            }
            if i > 0 {
                mesh.add_triangle(n - 2, n - 1, n);
                mesh.add_triangle(n - 1, n, n + 1);
            }
            at
        })
        .collect();
    ui.painter().add(mesh);
    ui.painter().add(egui::Shape::line(line, Stroke::new(2.0, g.accent)));
    let mut out = None;
    for (i, hz) in BANDS.into_iter().enumerate() {
        let x = plot.left() + (i as f32 + 0.5) * step;
        let label = if hz < 1000.0 { format!("{hz}") } else { format!("{}k", hz / 1000.0) };
        let hit = Rect::from_center_size(pos2(x, plot.center().y), vec2(step - 2.0, plot.height() + 24.0));
        let resp = ui.interact(hit, ui.scope_id().with(("band", i)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeVertical);
        resp.widget_info(|| WidgetInfo::slider(true, levels[i] as f64, format!("{label} hertz, decibels")));
        let mut to = resp.interact_pointer_pos().map(|p| (egui::remap_clamp(p.y, plot.bottom_up_range(), -MAX_DB..=MAX_DB) * 2.0).round() / 2.0);
        to = to.or_else(|| arrows(ui, &resp, true).map(|n| (levels[i] + n * 0.5).clamp(-MAX_DB, MAX_DB)));
        if resp.double_clicked() {
            to = Some(0.0);
        }
        let v = to.unwrap_or(levels[i]);
        if v != levels[i] {
            let mut all = levels;
            all[i] = v;
            out = Some(all);
        }
        let used = resp.hovered() || resp.has_focus() || resp.is_pointer_button_down_on();
        let p = ui.painter();
        p.vline(x, plot.y_range(), Stroke::new(1.0, if used { g.weak } else { g.line }));
        p.circle_filled(pos2(x, y(v)), if used { 8.0 } else { 6.5 }, g.text);
        if resp.has_focus() {
            p.circle_stroke(pos2(x, y(v)), 11.0, Stroke::new(2.0, g.text));
        }
        p.text(pos2(x, rect.bottom() - 14.0), Align2::CENTER_CENTER, label, small.clone(), g.weak);
        if used {
            p.text(pos2(x, rect.top() + 11.0), Align2::CENTER_CENTER, format!("{v:+.1}"), glass::semibold(12.5), g.text);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_drags_steps_and_double_clicks_to_zero() {
        let ctx = egui::Context::default();
        let mut s = Sound { eq: true, preset: Some(5), ..Default::default() };
        let (mut t, mut rect) = (0.0, Rect::NOTHING);
        let mut frames = |s: &mut Sound, dt: f64, steps: Vec<Vec<egui::Event>>| {
            for events in steps {
                t += dt;
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420.0, 300.0))), time: Some(t), events, ..Default::default() };
                ctx.run_ui(input, |ui| {
                    rect = ui.available_rect_before_wrap();
                    if let Some(b) = eq_graph(ui, &glass::of(true), s) {
                        (s.bands, s.preset) = (b, None);
                    }
                })
                .textures_delta
                .clear();
            }
            rect
        };
        let r = frames(&mut s, 0.05, vec![vec![], vec![]]);
        let plot = Rect::from_min_max(r.min + vec2(34.0, 24.0), pos2(r.right() - 10.0, r.top() + 186.0));
        // The 1 kHz band, at so many dB.
        let at = |db: f32| pos2(plot.left() + 5.5 * plot.width() / 10.0, plot.center().y - db / MAX_DB * plot.height() / 2.0);
        let mv = |p| vec![egui::Event::PointerMoved(p)];
        let press = |p, pressed| vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }];
        let rock = s.levels();
        frames(&mut s, 0.05, vec![mv(at(0.0)), press(at(0.0), true), mv(at(4.0)), mv(at(6.0)), press(at(6.0), false)]);
        // The preset's other bands stay, as one's own.
        assert_eq!((s.preset, s.bands[5], s.bands[0], s.bands[9]), (None, 6.0, rock[0], rock[9]));
        frames(&mut s, 0.5, vec![mv(at(6.0)), vec![]]);
        frames(&mut s, 0.05, vec![press(at(6.0), true), press(at(6.0), false), press(at(6.0), true), press(at(6.0), false), vec![]]);
        assert_eq!(s.bands[5], 0.0);
        // By the keyboard: the first band is one Tab away.
        let key = |key| vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }];
        frames(&mut s, 0.5, vec![key(Key::Tab), vec![], key(Key::ArrowUp), key(Key::ArrowUp), vec![]]);
        assert_eq!(s.bands[0], rock[0] + 1.0);
    }
}
