//! Customization, as on MeeTube mobile: the look, the font, the app icon and the loader.

use std::sync::Mutex;

use egui::{Popup, PopupCloseBehavior, Role, Stroke, StrokeKind, WidgetInfo};

use super::browse::{section, setting};
use super::*;

const SWATCH_NAMES: [&str; 9] = ["Red", "Violet", "Teal", "Orange", "Blue", "Green", "Pink", "Honey", "Pearl"];
const ZOOMS: [f32; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];
/// The least a card is wide: small, medium, large.
const CARDS: [f32; 3] = [220.0, 300.0, 400.0];
const MINI: std::ops::RangeInclusive<u8> = 80..=140;

/// Serialized into the settings; what isn't there yet has its default.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Look {
    /// The dark theme on pure black.
    black: bool,
    pub(super) radius: u8,
    /// Less motion.
    still: bool,
    /// The place in `CARDS`.
    cards: usize,
    /// 0 bundled, 1 the system's, 2 `font_file`.
    font: usize,
    font_file: String,
    /// `glass::Tune::frost`, and its blur.
    frost: usize,
    blur: u8,
    /// None follows the accent.
    seek: Option<[u8; 3]>,
    /// The place in `seekhead::THUMBS`, and the file of "Your picture".
    thumb: usize,
    thumb_file: String,
    seek_glow: bool,
    /// The mini player's size in percent.
    mini: u8,
    /// Places in `ICONS`, `GROUNDS` and `loader::NAMES`.
    icon: usize,
    ground: usize,
    loader: usize,
}

impl Default for Look {
    fn default() -> Self {
        Self { black: false, radius: 12, still: false, cards: 1, font: 0, font_file: String::new(), frost: 0, blur: 13, seek: None, thumb: 0, thumb_file: String::new(), seek_glow: true, mini: 100, icon: 0, ground: 0, loader: 0 }
    }
}

impl Look {
    pub(super) fn mini_scale(&self) -> f32 {
        self.mini.clamp(*MINI.start(), *MINI.end()) as f32 / 100.0
    }

    fn tune(&self) -> glass::Tune {
        glass::Tune { radius: self.radius.min(24) as f32, black: self.black, still: self.still, frost: self.frost, blur: self.blur.clamp(4, 20) as f32, card: CARDS[self.cards.min(2)], seek: self.seek, loader: self.loader, thumb: self.thumb, seek_glow: self.seek_glow }
    }

    fn icon(&self) -> (&'static str, &'static [u8]) {
        let grounds = ICONS[self.icon.min(ICONS.len() - 1)].1;
        grounds[self.ground.min(grounds.len() - 1)]
    }
}

macro_rules! png {
    ($name:expr) => {
        (concat!("bytes://app-icon-", $name, ".png"), include_bytes!(concat!("../../assets/app-icons/", $name, ".png")).as_slice())
    };
}
macro_rules! floating {
    ($name:literal) => {
        &[png!(concat!($name, "_none")), png!(concat!($name, "_black")), png!(concat!($name, "_white")), png!(concat!($name, "_red")), png!(concat!($name, "_glass"))]
    };
}
/// AppIcon's icons: the name, and the picture on each of `GROUNDS`, or the one that fills its tile.
type Picture = (&'static str, &'static [u8]);
const ICONS: [(&str, &[Picture]); 13] = [
    ("Classic", floating!("default")),
    ("Black Heart", floating!("classic")),
    ("Fantasy", floating!("fantasy")),
    ("Glass Heart", floating!("glass_heart")),
    ("OG Glass", floating!("ruby")),
    ("OG Play", floating!("play")),
    ("OG Neon", floating!("play_dark")),
    ("Fiery Blaze", floating!("blaze")),
    ("Red CRT", &[png!("red_crt")]),
    ("Chrome Play", &[png!("chrome")]),
    ("Pixel Play", &[png!("pixel_play")]),
    ("Starry Night", &[png!("starry_night")]),
    ("GTA VI", &[png!("gta_vi")]),
];
const GROUNDS: [&str; 5] = ["None", "Black", "White", "Red", "Glass"];

/// The font or picture file picked in the system's dialog, which has a thread of its own.
static PICKED: Mutex<Option<String>> = Mutex::new(None);

impl App {
    /// The look the settings have, everywhere but the fonts and the icon.
    pub(super) fn apply_look(&self) {
        glass::set_tune(self.settings.look.tune());
        self.apply_theme();
    }

    /// The font picked, or the bundled one and why.
    pub(super) fn apply_fonts(&mut self) {
        let look = &self.settings.look;
        if let Err(e) = glass::fonts(&self.ctx, look.font, &look.font_file) {
            log::warn!("{}: {e}", look.font_file);
            self.settings.look.font = 0;
            self.say(trf!("{}. The app's own font is back.", tr(e)));
        }
    }

    /// The seek bar's picture, if one is picked; without it the thumb is the circle.
    pub(super) fn apply_thumb(&self) {
        let look = &self.settings.look;
        if look.thumb == seekhead::PICTURE
            && let Err(e) = seekhead::load(&self.ctx, &look.thumb_file)
        {
            log::warn!("{}: {e}", look.thumb_file);
        }
    }

    /// The window's and the taskbar's icon, when it isn't the one picked.
    pub(super) fn show_icon(&self, ctx: &egui::Context, frame: &eframe::Frame) {
        let (name, png) = self.settings.look.icon();
        let id = egui::Id::unique("app-icon");
        if ctx.data(|d| d.get_temp::<&str>(id)) == Some(name) {
            return;
        }
        let Some(window) = frame.winit_window() else { return };
        ctx.data_mut(|d| d.insert_temp(id, name));
        let Ok(img) = image::load_from_memory(png).map(|i| i.to_rgba8()) else { return };
        // At the size it is shown: Windows' own scaling is rough.
        let sized = |points: f64| {
            let px = (points * window.scale_factor()).round() as u32;
            image::imageops::resize(&img, px, px, image::imageops::FilterType::Lanczos3)
        };
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            let icon = |points| {
                let i = sized(points);
                winit::window::Icon::from_rgba(i.to_vec(), i.width(), i.height()).ok()
            };
            window.set_window_icon(icon(16.0));
            window.set_taskbar_icon(icon(32.0));
        }
        #[cfg(not(windows))]
        {
            let i = sized(64.0);
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(egui::IconData { width: i.width(), height: i.height(), rgba: i.to_vec() }))));
        }
    }

    /// Windows 11's title bar goes on from the page under it: the glow's colour, or the theme's.
    /// (Windows 10 keeps its own.)
    #[cfg(windows)]
    pub(super) fn colour_title_bar(&self, ctx: &egui::Context, frame: &eframe::Frame, g: &Glass) {
        use winit::platform::windows::{Color, WindowExtWindows};
        let id = egui::Id::unique("title-bar");
        let look = (self.backdrop.top(), g.text);
        if ctx.data(|d| d.get_temp(id)) == Some(look) {
            return;
        }
        let Some(window) = frame.winit_window() else { return };
        ctx.data_mut(|d| d.insert_temp(id, look));
        let c = |c: Color32| Color::from_rgb(c.r(), c.g(), c.b());
        window.set_title_background_color(Some(c(look.0)));
        window.set_border_color(Some(c(look.0)));
        window.set_title_text_color(c(look.1));
    }

    /// Theme, colour, and how things are shaped.
    pub(super) fn appearance_settings(&mut self, ui: &mut Ui, g: &Glass) {
        section(ui, g, "Theme and colour", |ui| {
            setting(ui, g, "Theme", "", 230.0, |ui| {
                if let Some(t) = g.track(ui, &["Light", "Dark", "System"], [2, 1, 0][self.settings.theme.min(2)]) {
                    self.settings.theme = [2, 1, 0][t];
                    self.apply_theme();
                }
            });
            setting(ui, g, "Pure black", "The dark theme on black, for OLED screens", 48.0, |ui| {
                g.switch(ui, &mut self.settings.look.black, "Pure black");
            });
            setting(ui, g, "Colour", "Follows the video playing, or stays the one picked here", 230.0, |ui| {
                if let Some(i) = g.track(ui, &["From the video", "Picked"], usize::from(!self.settings.accent_from_video)) {
                    self.settings.accent_from_video = i == 0;
                    self.apply_theme();
                }
            });
            if let Some(rgb) = swatches(ui, g, Some(self.settings.accent)) {
                self.settings.accent = rgb;
                self.settings.accent_from_video = false;
                self.apply_theme();
            }
        });
        let look = &mut self.settings.look;
        section(ui, g, "Look", |ui| {
            setting(ui, g, "Corners", "How round pictures, cards and menus are", 230.0, |ui| slider(ui, g, &mut look.radius, 0..=24, "", "Corners"));
            setting(ui, g, "Cards", "How large videos are in a list, and so how many fit side by side", 230.0, |ui| pick(ui, g, &["Small", "Medium", "Large"], &mut look.cards));
        });
        section(ui, g, "Start over", |ui| {
            setting(ui, g, "Reset look to default", "Theme, colours, sizes, font, player, spinner and icon", 130.0, |ui| self.reset_look(ui, g));
        });
    }

    pub(super) fn text_settings(&mut self, ui: &mut Ui, g: &Glass) {
        setting(ui, g, "Language", "", 230.0, |ui| self.language_picker(ui));
        ui.add_space(24.0);
        let look = &mut self.settings.look;
        section(ui, g, "Text", |ui| {
            let file = std::path::Path::new(&look.font_file).file_name().map(|n| n.to_string_lossy().into_owned());
            let sub = if look.font == 2 { file.clone().unwrap_or_default() } else { "Yours is a TTF or OTF file, which can be dropped here too".to_owned() };
            // Off Windows there is no telling which font is the system's, nor a dialog to ask with.
            let fonts: &[&str] = if cfg!(windows) { &["MeeTube", "System", "Your file"] } else { &["MeeTube", "Your file"] };
            let yours = fonts.len() - 1;
            setting(ui, g, "Font", &sub, 270.0, |ui| {
                if let Some(i) = g.track(ui, fonts, if look.font == 2 { yours } else { look.font }) {
                    match (i == yours, file.is_some()) {
                        (false, _) => look.font = i,
                        (true, true) => look.font = 2,
                        (true, false) => browse_file(ui.ctx().clone(), false),
                    }
                }
            });
            if look.font == 2 && cfg!(windows) {
                setting(ui, g, "Font file", "", 130.0, |ui| {
                    if g.tonal(ui, None, "Choose…").clicked() {
                        browse_file(ui.ctx().clone(), false);
                    }
                });
            }
            setting(ui, g, "Size of everything", "Ctrl with + and - does the same", 400.0, |ui| {
                let now = ui.ctx().zoom_factor();
                let at = ZOOMS.iter().position(|z| (z - now).abs() < 0.01).unwrap_or(ZOOMS.len());
                if let Some(i) = g.track(ui, &["80%", "90%", "100%", "110%", "125%", "150%"], at) {
                    ui.ctx().set_zoom_factor(ZOOMS[i]);
                }
            });
        });
    }

    pub(super) fn icon_settings(&mut self, ui: &mut Ui, g: &Glass) {
        let look = &mut self.settings.look;
        section(ui, g, "App icon", |ui| {
            ui.label(RichText::new(tr("For the window and the taskbar while MeeTube is open. Shortcuts keep the icon they came with.")).color(g.weak).size(13.0));
            ui.add_space(4.0);
            let ground = look.ground;
            if let Some(i) = tiles(ui, g, &ICONS.map(|i| i.0), look.icon, 94.0, 104.0, |ui, i, r| {
                let (name, png) = Look { icon: i, ground, ..Default::default() }.icon();
                egui::Image::from_bytes(name, png).paint_at(ui, Rect::from_center_size(r.center(), vec2(52.0, 52.0)));
            }) {
                look.icon = i;
            }
            if ICONS[look.icon.min(ICONS.len() - 1)].1.len() > 1 {
                setting(ui, g, "Icon background", "", 340.0, |ui| pick(ui, g, &GROUNDS, &mut look.ground));
            }
        });
        section(ui, g, "Loading spinner", |ui| {
            let picked = look.loader.min(loader::NAMES.len() - 1);
            if let Some(i) = tiles(ui, g, &loader::NAMES, picked, 150.0, 112.0, |ui, i, r| loader::paint(ui, i, Rect::from_center_size(r.center(), vec2(48.0, 48.0)), g.dark)) {
                look.loader = i;
            }
        });
    }

    pub(super) fn glow_settings(&mut self, ui: &mut Ui, g: &Glass) {
        section(ui, g, "Glow", |ui| {
            setting(ui, g, "Glow from cards", "The window takes the colours of the video under the pointer", 60.0, |ui| {
                g.switch(ui, &mut self.settings.card_glow, "Glow from cards");
            });
            setting(ui, g, "Search glow", "The window's edges and the letters light up while you search", 60.0, |ui| {
                g.switch(ui, &mut self.settings.search_glow, "Search glow");
            });
            setting(ui, g, "Ambient mode", "The colours of the video spread round the player", 60.0, |ui| {
                g.switch(ui, &mut self.settings.ambient, "Ambient mode");
            });
            if self.settings.ambient {
                setting(ui, g, "Glow speed", "How closely it follows the video", 330.0, |ui| {
                    if let Some(i) = g.track(ui, &super::AMBIENT.map(|(n, _)| n), self.settings.ambient_speed) {
                        self.settings.ambient_speed = i;
                    }
                });
            }
        });
        section(ui, g, "Motion", |ui| {
            setting(ui, g, "Preview on hover", "A video plays in its card, without sound, while the pointer rests on it", 60.0, |ui| {
                g.switch(ui, &mut self.settings.preview, "Preview on hover");
            });
            setting(ui, g, "Less motion", "Things appear at once, and the spinner stands still", 48.0, |ui| {
                g.switch(ui, &mut self.settings.look.still, "Less motion");
            });
        });
    }

    /// What lies over the video.
    pub(super) fn player_settings(&mut self, ui: &mut Ui, g: &Glass) {
        let look = &mut self.settings.look;
        section(ui, g, "Over the video", |ui| {
            setting(ui, g, "Buttons", "What is behind them", 370.0, |ui| pick(ui, g, &["Frosted", "See-through", "Solid", "Minimal"], &mut look.frost));
            if look.frost == 0 {
                setting(ui, g, "Blur", "How much the frost hides of the picture", 230.0, |ui| slider(ui, g, &mut look.blur, 4..=20, "", "Blur"));
            }
            setting(ui, g, "Size of the mini player", "", 230.0, |ui| slider(ui, g, &mut look.mini, MINI, "%", "Mini player's size"));
        });
        section(ui, g, "Seek bar", |ui| {
            setting(ui, g, "Colour", "The part already played", 230.0, |ui| {
                let mut own = usize::from(look.seek.is_some());
                pick(ui, g, &["The app's colour", "Its own"], &mut own);
                look.seek = (own == 1).then(|| look.seek.unwrap_or(glass::DEFAULT_ACCENT));
            });
            if look.seek.is_some()
                && let Some(rgb) = ui.push_id("seek", |ui| swatches(ui, g, look.seek)).inner
            {
                look.seek = Some(rgb);
            }
            let file = std::path::Path::new(&look.thumb_file).file_name().map(|n| n.to_string_lossy().into_owned());
            setting(ui, g, "Seek bar thumb", "Yours is a PNG, JPEG or WebP picture, which can be dropped here too", 0.0, |_| {});
            let picked = look.thumb.min(seekhead::THUMBS.len() - 1);
            let picked = ui.push_id("thumb", |ui| {
                tiles(ui, g, &seekhead::THUMBS, picked, 150.0, 84.0, |ui, thumb, r| {
                    let bar = Rect::from_center_size(r.center(), vec2(r.width() - 36.0, 4.0));
                    let head = pos2(bar.left() + bar.width() * 0.62, bar.center().y);
                    ui.painter().rect_filled(bar, 2.0, g.hov);
                    ui.painter().rect_filled(bar.with_max_x(head.x), 2.0, glass::seek());
                    seekhead::glow(ui.painter(), head, bar.left(), 1.0);
                    seekhead::thumb(ui, thumb, head, 7.0);
                })
            });
            match picked.inner {
                Some(seekhead::PICTURE) if file.is_none() => browse_file(ui.ctx().clone(), true),
                Some(i) => look.thumb = i,
                None => {}
            }
            if look.thumb == seekhead::PICTURE && cfg!(windows) {
                setting(ui, g, "Picture", &file.unwrap_or_default(), 130.0, |ui| {
                    if g.tonal(ui, None, "Choose…").clicked() {
                        browse_file(ui.ctx().clone(), true);
                    }
                });
            }
            setting(ui, g, "Seek bar glow", "A soft light where the played part ends", 48.0, |ui| {
                g.switch(ui, &mut look.seek_glow, "Seek bar glow");
            });
        });
    }

    /// Takes a font or a picture that was dropped or chosen, and puts a look changed since `was` to use.
    pub(super) fn look_changed(&mut self, ui: &mut Ui, was: &Look) {
        let dropped = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| ["ttf", "otf", "png", "jpg", "jpeg", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))).map(|p| p.to_string_lossy().into_owned()));
        if let Some(file) = dropped.or_else(|| PICKED.lock().unwrap().take()) {
            // One that isn't a font changes nothing.
            let font = std::path::Path::new(&file).extension().is_some_and(|e| ["ttf", "otf"].iter().any(|x| e.eq_ignore_ascii_case(x)));
            let ok = if font { glass::font_file(file.as_ref()).map(drop) } else { seekhead::load(ui.ctx(), &file) };
            let look = &mut self.settings.look;
            match ok {
                Ok(()) if font => (look.font, look.font_file) = (2, file),
                Ok(()) => (look.thumb, look.thumb_file) = (seekhead::PICTURE, file),
                Err(e) => self.say(e),
            }
        }
        if self.settings.look != *was {
            self.apply_look();
            if (self.settings.look.font, &self.settings.look.font_file) != (was.font, &was.font_file) {
                self.apply_fonts();
            }
        }
    }

    /// Asks for a second click within four seconds, as "Clear all" does.
    fn reset_look(&mut self, ui: &mut Ui, g: &Glass) {
        let (id, now) = (egui::Id::unique("reset-look"), ui.input(|i| i.time));
        let left = ui.data(|d| d.get_temp::<f64>(id)).map_or(0.0, |t| t + 4.0 - now);
        let r = g.tonal(ui, None, if left > 0.0 { "Reset?" } else { "Reset" });
        if left > 0.0 {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
        }
        if !r.clicked() || r.double_clicked() {
            return;
        }
        if left <= 0.0 {
            ui.data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_repaint();
            return;
        }
        ui.data_mut(|d| d.remove::<f64>(id));
        let d = Settings::default();
        (self.settings.look, self.settings.theme, self.settings.accent, self.settings.accent_from_video) = (d.look, d.theme, d.accent, d.accent_from_video);
        ui.ctx().set_zoom_factor(1.0);
        self.say("The look is back to its defaults");
    }
}

/// The system's dialog for a font, or a picture; the answer is in `PICKED`.
fn browse_file(ctx: egui::Context, picture: bool) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let (filter, title) = if picture { (format!("{}\0*.png;*.jpg;*.jpeg;*.webp\0\0", tr("Pictures (PNG, JPEG, WebP)")), format!("{}\0", tr("Choose a picture"))) } else { (format!("{}\0*.ttf;*.otf\0\0", tr("Fonts (TTF, OTF)")), format!("{}\0", tr("Choose a font"))) };
        let (filter, title, mut file) = (wide(&filter), wide(&title), vec![0u16; 1024]);
        let mut ask = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            lpstrFilter: filter.as_ptr(),
            lpstrTitle: title.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        // SAFETY: the strings end in zeros and outlive the call; `file` is as long as it says.
        if unsafe { GetOpenFileNameW(&mut ask) } != 0 {
            let end = file.iter().position(|c| *c == 0).unwrap_or(file.len());
            *PICKED.lock().unwrap() = Some(String::from_utf16_lossy(&file[..end]));
            ctx.request_repaint();
        }
    });
    #[cfg(not(windows))]
    drop((ctx, picture));
}

/// `Glass::track` that sets `at`.
pub(super) fn pick(ui: &mut Ui, g: &Glass, options: &[&str], at: &mut usize) {
    if let Some(i) = g.track(ui, options, (*at).min(options.len() - 1)) {
        *at = i;
    }
}

/// A slider with its number on the left.
pub(super) fn slider(ui: &mut Ui, g: &Glass, value: &mut u8, range: std::ops::RangeInclusive<u8>, unit: &str, name: &str) {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(170.0, 36.0), Sense::click_and_drag());
    let (lo, hi) = (*range.start() as f32, *range.end() as f32);
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 20.0, 4.0));
    let mut v = *value as f32;
    if let Some(p) = resp.interact_pointer_pos() {
        v = egui::remap_clamp(p.x, track.x_range(), lo..=hi);
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        v += ui.input(|i| i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
    }
    let v = v.clamp(lo, hi).round() as u8;
    if v != *value {
        *value = v;
        resp.mark_changed();
    }
    let x = egui::remap_clamp(v as f32, lo..=hi, track.x_range());
    let p = ui.painter();
    p.rect_filled(track, 2.0, g.hov);
    p.rect_filled(track.with_max_x(x), 2.0, g.accent);
    p.circle_filled(pos2(x, track.center().y), if resp.hovered() || resp.dragged() { 9.0 } else { 8.0 }, g.accent);
    if resp.has_focus() {
        p.circle_stroke(pos2(x, track.center().y), 12.0, Stroke::new(2.0, g.text));
    }
    resp.widget_info(|| WidgetInfo::slider(true, v as f64, tr(name)));
    resp.on_hover_cursor(CursorIcon::PointingHand);
    ui.label(RichText::new(format!("{v}{unit}")).font(glass::semibold(14.0)).color(g.weak));
}

/// A row of colours, and any other from a picker. The one picked, when it changes.
pub(super) fn swatches(ui: &mut Ui, g: &Glass, picked: Option<[u8; 3]>) -> Option<[u8; 3]> {
    let colour = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let dot = |ui: &mut Ui, on: bool, name: &str| {
            let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
            g.state(ui.painter(), rect, 18.0, g.text, &resp);
            if on {
                ui.painter().circle_stroke(rect.center(), 15.0, Stroke::new(2.0, g.text));
            }
            resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, tr(name)));
            (rect.center(), resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tr(name)))
        };
        for (rgb, name) in glass::SWATCHES.into_iter().zip(SWATCH_NAMES) {
            let (c, resp) = dot(ui, picked == Some(rgb), name);
            ui.painter().circle_filled(c, 12.0, colour(rgb));
            // On the light page Pearl is nearly the page.
            ui.painter().circle_stroke(c, 12.0, Stroke::new(1.0, g.line));
            if resp.clicked() {
                out = Some(rgb);
            }
        }
        let own = picked.filter(|p| !glass::SWATCHES.contains(p));
        let (c, resp) = dot(ui, own.is_some(), "Any colour");
        let mut wheel = egui::Mesh::default();
        wheel.colored_vertex(c, own.map_or(Color32::WHITE, colour));
        for i in 0..=48u32 {
            let hue = i as f32 / 48.0;
            wheel.colored_vertex(c + 11.5 * egui::Vec2::angled(hue * std::f32::consts::TAU), own.map_or_else(|| egui::ecolor::Hsva::new(hue, 0.8, 1.0, 1.0).into(), colour));
            if i > 0 {
                wheel.add_triangle(0, i, i + 1);
            }
        }
        ui.painter().add(wheel);
        Popup::from_toggle_button_response(&resp).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.spacing_mut().slider_width = 240.0;
            let now = picked.unwrap_or(glass::DEFAULT_ACCENT);
            let mut c = colour(now);
            if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
                out = Some([c.r(), c.g(), c.b()]);
            }
            // What is being typed stays as typed until it is a colour.
            let id = ui.scope_id().with("hex");
            let hex = |[r, g, b]: [u8; 3]| format!("#{r:02X}{g:02X}{b:02X}");
            let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| hex(now));
            let edit = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0).char_limit(7));
            if edit.changed()
                && let Some(rgb) = parse_hex(&text)
            {
                out = Some(rgb);
            }
            if edit.has_focus() {
                ui.data_mut(|d| d.insert_temp(id, text));
            } else {
                ui.data_mut(|d| d.remove::<String>(id));
            }
        });
    });
    out.filter(|o| picked != Some(*o))
}

/// "#RRGGBB", with or without the #.
fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let [_, r, g, b] = v.to_be_bytes();
    Some([r, g, b])
}

/// A tile for each of `names`, at least `min` wide and `h` high: what `paint` draws, the name
/// under it. The one picked, when it changes.
pub(super) fn tiles(ui: &mut Ui, g: &Glass, names: &[&str], picked: usize, min: f32, h: f32, paint: impl Fn(&Ui, usize, Rect)) -> Option<usize> {
    const SPACE: f32 = 8.0;
    let room = ui.available_width();
    let cols = ((room + SPACE) / (min + SPACE)).floor().max(1.0);
    let w = (room - SPACE * (cols - 1.0)) / cols;
    let (cols, rows) = (cols as usize, names.len().div_ceil(cols as usize));
    let (all, _) = ui.allocate_exact_size(vec2(room, rows as f32 * (h + SPACE) - SPACE), Sense::hover());
    let mut out = None;
    for (i, name) in names.iter().enumerate() {
        let tile = Rect::from_min_size(all.min + vec2((i % cols) as f32 * (w + SPACE), (i / cols) as f32 * (h + SPACE)), vec2(w, h));
        let on = i == picked;
        let resp = ui.interact(tile, ui.scope_id().with(("tile", *name)), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, tr(name)));
        let (p, r) = (ui.painter(), glass::radius());
        p.rect_filled(tile, r, g.surf);
        g.state(p, tile, r, g.text, &resp);
        if on {
            p.rect_stroke(tile, r, Stroke::new(2.0, g.text), StrokeKind::Inside);
        }
        paint(ui, i, tile.with_max_y(tile.bottom() - 26.0).translate(vec2(0.0, 3.0)));
        p.text(pos2(tile.center().x, tile.bottom() - 17.0), Align2::CENTER_CENTER, tr(name), FontId::proportional(12.5), if on { g.text } else { g.weak });
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
            out = Some(i);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_square_picture_on_every_ground() {
        for icon in 0..ICONS.len() + 1 {
            for ground in 0..GROUNDS.len() + 1 {
                let (name, png) = Look { icon, ground, ..Default::default() }.icon();
                let img = image::load_from_memory(png).unwrap();
                assert_eq!((img.width(), img.height()), (160, 160), "{name}");
            }
        }
    }

    #[test]
    fn settings_out_of_range_still_draw() {
        let l: Look = serde_json::from_str(r#"{"radius":255,"cards":9,"frost":9,"blur":0,"mini":0,"icon":99,"ground":99,"loader":99,"thumb":99,"new":1}"#).unwrap();
        let t = l.tune();
        assert_eq!((t.radius, t.card, t.blur, l.mini_scale()), (24.0, 400.0, 4.0, 0.8));
        assert_eq!(l.icon().0, "bytes://app-icon-gta_vi.png");
        // Settings from before these were there.
        assert!(l.seek_glow && l.thumb_file.is_empty());
        assert_eq!(serde_json::from_str::<Settings>(r#"{"autoplay":true}"#).unwrap().next_delay, 10);
    }

    #[test]
    fn hex_colours() {
        assert_eq!([parse_hex("#00C2B8"), parse_hex("ff8a00 "), parse_hex("#12345"), parse_hex("+12345")], [Some([0, 0xC2, 0xB8]), Some([0xFF, 0x8A, 0]), None, None]);
    }
}
