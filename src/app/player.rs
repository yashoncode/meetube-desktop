//! The player over the video, as on youtube.com, and the mini player in the corner.

use egui::{Response, Role, TextureId, WidgetInfo};

use super::*;

pub(super) mod upnext;

/// The buttons' pills over the video, and the buttons in them.
const PILL: f32 = 44.0;
const TOOL: f32 = 40.0;
/// Between pills, and from them to the video's sides.
const SPACE: f32 = 8.0;
const EDGE: f32 = 12.0;
/// The autoplay switch with the room after it.
const SWITCH: f32 = 54.0;

/// What a control asks for, done once the frame's borrows are over.
enum Act {
    Toggle,
    Seek(f64),
    Next,
    /// No next video: the countdown ends.
    Stay,
    Prev,
    Mute,
    Volume(f64),
    Captions,
    Height(u32),
    Speed(f64),
    Sound,
    Mini,
    Cinema,
    Full,
    Open,
    Close,
    /// Into or out of picture in picture; out of it by its cross, paused.
    Pip,
    ClosePip,
    /// The captions of this name.
    Caption(String),
    Loop(bool),
    Sleep(Option<extras::Sleep>),
    /// The seek bar's frames are wanted.
    Board,
}

/// The video as drawn this frame: its texture and where it is.
#[derive(Clone, Copy)]
pub(super) struct Pic {
    tex: Option<TextureId>,
    rect: Rect,
}

impl Pic {
    /// A frosted pill (or circle) over it.
    fn frost(&self, ui: &Ui, rect: Rect) {
        glass::frost(ui.painter(), self.tex.map(|t| (t, self.rect)), rect, rect.height() / 2.0);
    }
}

struct Clock {
    pos: f64,
    dur: f64,
    buffered: f64,
    loading: bool,
}

impl Clock {
    fn of(p: &mpv::Player) -> Self {
        Self { pos: p.position(), dur: p.duration(), buffered: p.buffered(), loading: p.loading() && p.error.is_none() }
    }

    /// "1:23" and " / 4:56"; "Live" when it has no length.
    fn labels(&self) -> (String, String) {
        if self.dur > 0.0 {
            (hms(self.pos), format!(" / {}", hms(self.dur)))
        } else {
            (if self.loading { "0:00" } else { "Live" }.to_owned(), String::new())
        }
    }
}

impl App {
    /// The video, letterboxed by mpv, with its controls in frosted pills over the bottom.
    pub(super) fn player_view(&mut self, ui: &mut Ui, rect: Rect) {
        let resp = ui.interact(rect, ui.scope_id().with("player"), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr("Play or pause")));
        self.video_rect = rect;
        let now = ui.input(|i| i.time);
        // Not `resp.contains_pointer()`: that is false over the controls.
        // Beside it too in full screen, where a Short leaves room.
        let over = ui.rect_contains_pointer(if self.fullscreen { ui.max_rect() } else { rect });
        // Nor `is_moving()`, which misses a slow or short move.
        if over {
            self.pointer_moved = self.pointer_moved.max(now - ui.input(|i| i.pointer.time_since_last_movement()) as f64);
        }
        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        if let Some(Err(e)) = &self.player {
            message(ui, rect, e);
            return;
        }
        let Some(Ok(player)) = &mut self.player else { return };
        // The page's video is still loading: not the last one's picture and controls under its name.
        if let Some(page @ (Page::Watch(v) | Page::Short(v))) = self.pages.last()
            && self.now.as_ref().is_none_or(|n| n.video.id != v.id)
        {
            match self.streams.get(&v.id) {
                Some((_, Err(e))) => {
                    message(ui, rect, e);
                    // YouTube's own player takes over.
                    if e.starts_with(yt::REFUSED) {
                        self.embed_at = Some((v.id.clone(), rect.intersect(ui.clip_rect())));
                        #[cfg(windows)]
                        if !matches!(&self.embed, Some((id, _)) if *id == v.id) {
                            ui.ctx().request_repaint();
                        }
                    }
                }
                _ => {
                    if matches!(page, Page::Short(_)) {
                        shorts::paint_still(ui, &v.id, rect);
                    }
                    spinner(ui, rect);
                }
            }
            return;
        }
        // A file of the sound alone has none.
        let heard = self.settings.sound.audio_only || self.now.as_ref().is_some_and(|n| n.height == 0);
        let pic = picture(ui, player, self.gl.as_deref().filter(|_| !heard), rect, 0.into());
        // Its thumbnail stands in for the picture.
        if let Some(n) = self.now.as_ref().filter(|_| heard) {
            egui::Image::new(n.video.thumb()).uv(THUMB_UV).paint_at(ui, inside(rect));
        }
        let clock = Clock::of(player);
        // Until mpv has the first frame.
        if let (Some(Page::Short(v)), true) = (self.pages.last(), clock.loading && clock.pos < 0.05) {
            shorts::paint_still(ui, &v.id, rect);
        }
        let paused = player.paused();
        let error = player.error.as_ref();
        if let Some(e) = error {
            message(ui, rect, e);
        } else if clock.loading {
            spinner(ui, rect);
        }
        let Some(playing) = &self.now else { return };
        if let Some((text, at)) = &playing.toast
            && now - at < 3.0
        {
            let galley = ui.painter().layout_no_wrap(text.clone(), glass::semibold(14.0), Color32::WHITE);
            let r = Rect::from_min_size(rect.min + vec2(16.0, 16.0), galley.size() + vec2(54.0, 18.0));
            pic.frost(ui, r);
            paint_icon(ui, icon::NEXT, pos2(r.left() + 24.0, r.center().y), 18.0, Color32::WHITE);
            ui.painter().galley(r.min + vec2(40.0, 9.0), galley, Color32::WHITE);
            ui.ctx().request_repaint_after(Duration::from_secs_f64(3.0 - (now - at)));
        }
        self.paint_stats(ui, rect);
        let mut acts = Vec::new();
        // Both clicks of a double click count, so it ends playing or paused as it began. One that
        // closes a menu does only that.
        if resp.clicked() && !egui::Popup::is_any_open(ui.ctx()) {
            acts.push(Act::Toggle);
            if resp.double_clicked() {
                acts.push(Act::Full);
            }
        }
        // A control in use keeps them all up; one the pointer only rests on does not, or the click
        // that goes full screen would leave them over the video.
        let menu = self.video_menu(&resp);
        let busy = egui::Id::unique("player-busy");
        let rested = now - self.pointer_moved;
        let shown = paused || (over && rested < 2.5) || menu || ui.data(|d| d.get_temp(busy).unwrap_or(false));
        if !shown && over {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        } else if shown && !paused && rested < 2.5 {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(2.5 - rested));
        }
        let opacity = ui.ctx().animate_bool_with_time(egui::Id::unique("player-shown"), shown, 0.15);
        let in_use = opacity > 0.0 && {
            let mut child = ui.new_child(UiBuilder::new().id_salt("controls").max_rect(rect));
            child.set_opacity(opacity);
            self.controls(&mut child, pic, &clock, paused, &mut acts)
        };
        ui.data_mut(|d| d.insert_temp(busy, in_use));
        if let Some(n) = self.counting() {
            upnext::card(ui, pic, &n, false, &mut acts);
        }
        extras::paint_flash(&self.flash, ui, pic.tex.map(|t| (t, rect)), rect);
        self.player_acts(acts);
    }

    /// The seek bar and the buttons under it. Whether one is in use.
    fn controls(&mut self, ui: &mut Ui, pic: Pic, clock: &Clock, paused: bool, acts: &mut Vec<Act>) -> bool {
        let Some(playing) = &self.now else { return false };
        let g = Glass { accent: Color32::WHITE, ..glass::of(true) };
        let rect = pic.rect;
        glass::fade(ui.painter(), rect.with_min_y(rect.bottom() - 170.0f32.min(rect.height())), 0.0, Color32::TRANSPARENT, Color32::from_black_alpha(190));
        let inner = rect.shrink2(vec2(EDGE, 0.0));
        let y = rect.bottom() - EDGE - PILL / 2.0;
        let mut busy = false;
        let mut used = |r: &Response| busy |= r.has_focus() || r.is_pointer_button_down_on();

        let (seek, r) = seek_bar(ui, pic, Rect::from_center_size(pos2(rect.center().x, y - 35.0), vec2(inner.width(), 20.0)), clock, playing, true);
        used(&r);
        if (r.hovered() || r.is_pointer_button_down_on()) && playing.board.is_none() {
            acts.push(Act::Board);
        }
        acts.extend(seek.map(Act::Seek));

        let streams = self.streams.get(&playing.video.id).and_then(|(_, s)| s.as_ref().ok());
        let captions = streams.is_some_and(|s| !s.captions.is_empty());
        let (at, total) = clock.labels();
        let text = |s: String, c: Color32| ui.painter().layout_no_wrap(s, FontId::proportional(13.0), c);
        let (at, total) = (text(at, g.text), text(total, g.weak));
        let is_short = matches!(self.pages.last(), Some(Page::Short(_)));
        // Previous, once there is one and where there is plenty of room.
        let back = if !self.before.is_empty() && !is_short && inner.width() > 700.0 { PILL } else { 0.0 };
        let fit = Fit::new(inner.width() - back, at.size().x, total.size().x, captions, !self.fullscreen && !is_short);

        // One pill on the left: play, previous, next, volume (its slider slides out while it is pointed at or
        // in use) and the time.
        let vol = egui::Id::unique("volume-open");
        let open = ui.ctx().animate_bool_with_time(vol, ui.data(|d| d.get_temp(vol).unwrap_or(false)), 0.15);
        let time_w = if fit.time { at.size().x + if fit.total { total.size().x } else { 0.0 } + TIME_PAD } else { 0.0 };
        // The chapter's name, in what is left with the slider open.
        let room = inner.width() - fit.tools(captions) - 3.0 * PILL - back - fit.slider - EDGE - time_w - 2.0 * SPACE;
        let chapter = chapter_at(&playing.chapters, clock.pos).filter(|_| fit.total && room > 90.0).map(|c| {
            let mut job = LayoutJob::simple_singleline(format!("\u{b7}  {}", c.title), FontId::proportional(13.0), g.weak);
            job.wrap = egui::text::TextWrapping::truncate_at_width((room - 10.0).min(260.0));
            ui.painter().layout_job(job)
        });
        let chapter_w = chapter.as_ref().map_or(0.0, |c| c.size().x + 8.0);
        pic.frost(ui, Rect::from_min_size(pos2(inner.left(), y - PILL / 2.0), vec2(3.0 * PILL + back + (fit.slider + EDGE) * open + time_w + chapter_w, PILL)));
        let mut x = inner.left();
        let mut round = |ui: &Ui, icon: Icon, id: &str, tip: &str| {
            let r = Rect::from_min_size(pos2(x, y - PILL / 2.0), vec2(PILL, PILL));
            x = r.right();
            tool(ui, r, icon, id, tip, false)
        };
        let r = round(ui, if paused { icon::PLAY } else { icon::PAUSE }, "play", if paused { "Play (K)" } else { "Pause (K)" });
        used(&r);
        if r.clicked() {
            acts.push(Act::Toggle);
        }
        if back > 0.0 {
            let r = round(ui, icon::PREV, "prev", "Previous (Shift+P)");
            used(&r);
            if r.clicked() {
                acts.push(Act::Prev);
            }
        }
        let after = self.after().filter(|v| !is_short && !v.title.is_empty()).map(|v| trf!("Next: {} (Shift+N)", v.title));
        let r = round(ui, icon::NEXT, "next", after.as_deref().unwrap_or("Next (Shift+N)"));
        used(&r);
        if r.clicked() {
            acts.push(Act::Next);
        }

        let pill = Rect::from_min_size(pos2(x, y - PILL / 2.0), vec2(PILL + (fit.slider + EDGE) * open, PILL));
        let silent = self.settings.muted || self.settings.volume == 0.0;
        let mute = tool(ui, pill.with_max_x(pill.left() + PILL), if silent { icon::MUTE } else { icon::VOLUME }, "mute", if self.settings.muted { "Unmute (M)" } else { "Mute (M)" }, false);
        used(&mute);
        if mute.clicked() {
            acts.push(Act::Mute);
        }
        let mut keep = ui.rect_contains_pointer(pill) || mute.has_focus();
        if open > 0.0 {
            let (level, r) = volume_bar(ui, Rect::from_min_size(pos2(pill.left() + PILL, y - 14.0), vec2(fit.slider * open, 28.0)), if silent { 0.0 } else { self.settings.volume });
            used(&r);
            keep |= r.is_pointer_button_down_on() || r.has_focus();
            acts.extend(level.map(Act::Volume));
        }
        ui.data_mut(|d| d.insert_temp(vol, keep));
        if fit.time {
            let left = pill.right() + TIME_PAD / 2.0 - 4.0;
            if let Some(c) = chapter {
                ui.painter().galley(pos2(left + at.size().x + total.size().x + 8.0, y - c.size().y / 2.0), c, g.weak);
            }
            time(ui, pos2(left, y), at, total, fit.total);
        }

        // The right pill, from its right end.
        let pill = Rect::from_min_max(pos2(inner.right() - fit.tools(captions), y - PILL / 2.0), pos2(inner.right(), y + PILL / 2.0));
        pic.frost(ui, pill);
        let mut x = pill.right() - 4.0;
        let mut next = |w: f32| {
            x -= w;
            Rect::from_min_size(pos2(x, y - TOOL / 2.0), vec2(w, TOOL))
        };
        let r = tool(ui, next(TOOL), if self.fullscreen { icon::FULLSCREEN_EXIT } else { icon::FULLSCREEN }, "full", if self.fullscreen { "Exit full screen (F)" } else { "Full screen (F)" }, false);
        used(&r);
        if r.clicked() {
            acts.push(Act::Full);
        }
        if fit.cinema {
            let r = tool(ui, next(TOOL), icon::CINEMA, "cinema", "Cinema mode (T)", self.settings.cinema);
            used(&r);
            if r.clicked() {
                acts.push(Act::Cinema);
            }
        }
        let r = tool(ui, next(TOOL), icon::MINI, "mini", "Mini player (I)", false);
        used(&r);
        if r.clicked() {
            acts.push(Act::Mini);
        }
        let gear = tool(ui, next(TOOL), icon::SETTINGS, "gear", "Settings", false);
        used(&gear);
        let menu = egui::Popup::menu(&gear).align(egui::RectAlign::TOP_END).gap(EDGE).show(|ui| {
            let heights = streams.map(|s| s.heights()).unwrap_or_default();
            if !heights.is_empty() {
                ui.menu_button(trf!("Quality    {}", quality_label(playing.height)), |ui| {
                    for h in heights {
                        if ui.selectable_label(playing.height == h, quality_label(h)).clicked() && playing.height != h {
                            acts.push(Act::Height(h));
                        }
                    }
                });
            }
            // Neither has a page around the video to light.
            if is_short || !(self.settings.cinema || self.fullscreen) {
                ui.checkbox(&mut self.settings.ambient, tr("Ambient mode"));
            }
            ui.menu_button(trf!("Speed    {}x", self.settings.speed), |ui| {
                for s in SPEEDS {
                    if ui.selectable_label(self.settings.speed == s, format!("{s}x")).clicked() {
                        acts.push(Act::Speed(s));
                    }
                }
            });
            if let Some(s) = streams.filter(|_| captions) {
                let picked = pick_caption(s, &self.settings.caption).filter(|_| self.settings.captions).map(|c| c.name.as_str());
                ui.menu_button(trf!("Captions    {}", picked.unwrap_or(tr("Off"))), |ui| {
                    egui::ScrollArea::vertical().max_height((rect.height() - 120.0).clamp(120.0, 420.0)).show(ui, |ui| {
                        if ui.selectable_label(picked.is_none(), tr("Off")).clicked() && picked.is_some() {
                            acts.push(Act::Captions);
                        }
                        for c in &s.captions {
                            if ui.selectable_label(picked == Some(&c.name), &c.name).clicked() {
                                acts.push(Act::Caption(c.name.clone()));
                            }
                        }
                    });
                });
            }
            let left = match self.sleep {
                Some(extras::Sleep::At(t)) => trf!("{} min", t.saturating_duration_since(Instant::now()).as_secs().div_ceil(60)),
                Some(extras::Sleep::EndOfVideo) => tr("End of video").to_owned(),
                None => tr("Off").to_owned(),
            };
            ui.menu_button(trf!("Sleep timer    {}", left), |ui| {
                if ui.selectable_label(self.sleep.is_none(), tr("Off")).clicked() {
                    acts.push(Act::Sleep(None));
                }
                for m in [10, 15, 20, 30, 45, 60] {
                    if ui.button(trf!("{} minutes", m)).clicked() {
                        acts.push(Act::Sleep(Some(extras::Sleep::At(Instant::now() + Duration::from_secs(m * 60)))));
                    }
                }
                if ui.selectable_label(self.sleep == Some(extras::Sleep::EndOfVideo), tr("End of video")).clicked() {
                    acts.push(Act::Sleep(Some(extras::Sleep::EndOfVideo)));
                }
            });
            let looped = matches!(&self.player, Some(Ok(p)) if p.looped());
            if ui.selectable_label(looped, tr("Loop")).clicked() {
                acts.push(Act::Loop(!looped));
            }
            if ui.button(tr("Picture in picture    P")).clicked() {
                acts.push(Act::Pip);
            }
            if ui.button(tr("Sound")).clicked() {
                acts.push(Act::Sound);
            }
        });
        if captions {
            let on = self.settings.captions;
            let r = tool(ui, next(TOOL), if on { icon::CC } else { icon::CC_OFF }, "captions", if on { "Captions are on (C)" } else { "Captions are off (C)" }, on);
            used(&r);
            if r.clicked() {
                acts.push(Act::Captions);
            }
        }
        if fit.autoplay {
            let at = next(SWITCH);
            let on = self.settings.autoplay;
            let tip = if on { "Autoplay is on: the next video plays when this one ends" } else { "Autoplay is off: it stops when this one ends" };
            let mut child = ui.new_child(UiBuilder::new().id_salt("autoplay").max_rect(Rect::from_min_size(pos2(at.left() + 2.0, y - 14.0), vec2(48.0, 28.0))));
            // Glass on glass: a lighter pane with a rim of light.
            let pane = Glass { accent: Color32::from_white_alpha(44), weak: Color32::TRANSPARENT, ..g };
            let r = pane.switch(&mut child, &mut self.settings.autoplay, "Autoplay").on_hover_text(tr(tip));
            used(&r);
            // Its knob says what it is for.
            let t = child.ctx().animate_bool(r.id, self.settings.autoplay);
            let knob = pos2(egui::lerp(r.rect.left() + 14.0..=r.rect.right() - 14.0, t), r.rect.center().y);
            let (disc, ink) = if on { (Color32::from_white_alpha(235), super::INK) } else { (Color32::from_white_alpha(60), Color32::WHITE) };
            child.painter().rect_stroke(r.rect, 14.0, egui::Stroke::new(1.0, g.rim), egui::StrokeKind::Inside);
            child.painter().circle_filled(knob, 10.5, disc);
            paint_icon(&child, if on { icon::PLAY } else { icon::PAUSE }, knob, 14.0, ink);
        }
        busy || menu.is_some()
    }

    fn player_acts(&mut self, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Toggle => self.toggle_play(),
                Act::Seek(to) => {
                    if let Some(Ok(p)) = &self.player {
                        p.seek(to);
                    }
                }
                Act::Next => self.next_video(),
                Act::Stay => self.countdown = None,
                Act::Prev => self.prev_video(),
                Act::Mute => {
                    self.settings.muted = !self.settings.muted;
                    self.apply_audio();
                }
                Act::Volume(v) => {
                    (self.settings.volume, self.settings.muted) = (v, false);
                    self.apply_audio();
                }
                Act::Captions => self.toggle_captions(),
                Act::Height(h) => {
                    if let Some(n) = &mut self.now {
                        n.picked = Some(h);
                    }
                    self.replay();
                }
                Act::Speed(s) => {
                    self.settings.speed = s;
                    self.apply_audio();
                }
                Act::Sound => self.sound.open = !self.sound.open,
                Act::Mini => self.leave_watch(),
                Act::Cinema => self.settings.cinema = !self.settings.cinema,
                Act::Full => self.set_fullscreen(!self.fullscreen),
                Act::Open => {
                    if let Some(v) = self.now.as_ref().map(|n| n.video.clone()) {
                        self.open(Page::Watch(v));
                    }
                }
                Act::Close => self.stop(),
                Act::Pip => self.toggle_pip(),
                Act::ClosePip => {
                    self.toggle_pip();
                    if let Some(Ok(p)) = &self.player {
                        p.set_paused(true);
                    }
                }
                Act::Caption(name) => {
                    (self.settings.caption, self.settings.captions) = (name, false);
                    self.toggle_captions();
                }
                Act::Loop(on) => {
                    if let Some(Ok(p)) = &self.player {
                        p.set_loop(on);
                    }
                }
                Act::Sleep(s) => self.sleep = s,
                Act::Board => {
                    if let Some(n) = &mut self.now {
                        n.board = Some(None);
                        let (yt, id) = (self.yt.clone(), n.video.id.clone());
                        self.spawn(async move { Msg::Board(id.clone(), yt.board(&id).await.ok().flatten()) });
                    }
                }
            }
        }
    }

    /// The video playing, small, in a corner while you browse.
    pub(super) fn mini_player(&mut self, ctx: &egui::Context) {
        let next = self.counting();
        let Some(playing) = &self.now else { return };
        let win = ctx.content_rect();
        let w = if win.width() < 1000.0 { 320.0 } else { 400.0 } * self.settings.look.mini_scale();
        let size = vec2(w, w * 9.0 / 16.0 + 60.0);

        // Dragged, it follows the pointer from where it was grabbed; let go, it eases to the
        // nearest corner. When the window changes it stays put in its corner.
        let (grab_id, win_id) = (egui::Id::unique("mini-grab"), egui::Id::unique("mini-window"));
        let (pointer, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let grab: Option<egui::Vec2> = ctx.data(|d| d.get_temp(grab_id));
        let mut held = grab.zip(pointer).map(|(g, p)| keep_in(win, p - g, size));
        if grab.is_some() && !down {
            if let Some(r) = held.take() {
                self.settings.mini_corner = nearest_corner(win, r.center());
            }
            ctx.data_mut(|d| d.remove::<egui::Vec2>(grab_id));
        }
        let same = ctx.data_mut(|d| d.get_temp(win_id) == Some(win) || { d.insert_temp(win_id, win); false });
        let ease = if held.is_none() && same && !glass::tune().still { 0.2 } else { 0.0 };
        let to = held.unwrap_or_else(|| corner_rect(win, size, self.settings.mini_corner)).min;
        let at = pos2(ctx.animate_value_with_time(egui::Id::unique("mini-x"), to.x, ease), ctx.animate_value_with_time(egui::Id::unique("mini-y"), to.y, ease));

        let mut acts = Vec::new();
        egui::Area::new(egui::Id::unique("mini")).order(egui::Order::Middle).fixed_pos(keep_in(win, at, size).min).constrain(false).show(ctx, |ui| {
            let g = Glass::of(ui);
            let (card, _) = ui.allocate_exact_size(size, Sense::hover());
            // Under the controls, which take their own clicks and drags.
            let resp = named(ui.interact(card, ui.scope_id().with("card"), Sense::click_and_drag()), "Back to the video");
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = ui.input(|i| i.pointer.press_origin())
            {
                ui.data_mut(|d| d.insert_temp(grab_id, p - card.min));
            }
            if held.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            if resp.clicked() {
                acts.push(Act::Open);
            }
            let r = glass::radius();
            ui.painter().add(egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(if g.dark { 150 } else { 70 }) }.as_shape(card, r));
            g.glass(ui.painter(), card, r, g.solid);
            let rect = card.with_max_y(card.top() + w * 9.0 / 16.0);
            let top = egui::CornerRadius { nw: r as u8, ne: r as u8, sw: 0, se: 0 };
            ui.painter().rect_filled(rect, top, Color32::BLACK);
            for (text, font, color, y) in [(&playing.video.title, glass::semibold(14.0), g.text, 11.0), (&playing.video.channel, FontId::proportional(12.5), g.weak, 32.0)] {
                let mut job = LayoutJob::simple_singleline(text.clone(), font, color);
                job.wrap = egui::text::TextWrapping::truncate_at_width(w - 28.0);
                let galley = ui.painter().layout_job(job);
                ui.painter().galley(pos2(card.left() + 14.0, rect.bottom() + y), galley, color);
            }
            let Some(Ok(player)) = &mut self.player else { return };
            let heard = self.settings.sound.audio_only || playing.height == 0;
            let pic = picture(ui, player, self.gl.as_deref().filter(|_| !heard), rect, top);
            if heard {
                egui::Image::new(playing.video.thumb()).uv(THUMB_UV).corner_radius(top).paint_at(ui, rect);
            }
            let clock = Clock::of(player);

            small_controls(ui, pic, top, &clock, player, [(Act::Open, "Expand (I)"), (Act::Close, "Close")], next.as_ref(), &mut acts);
            let (seek, _) = seek_bar(ui, pic, rect.with_min_y(rect.bottom() - 14.0), &clock, playing, false);
            acts.extend(seek.map(Act::Seek));
            extras::paint_flash(&self.flash, ui, pic.tex.map(|t| (t, rect)), rect);
        });
        self.player_acts(acts);
    }

    /// Picture in picture: the window is the video, moved by dragging it.
    pub(super) fn pip_view(&mut self, ui: &mut Ui, rect: Rect) {
        let resp = named(ui.interact(rect, ui.scope_id().with("pip"), Sense::click_and_drag()), "Play or pause");
        if resp.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        let mut acts = Vec::new();
        if resp.double_clicked() {
            acts.push(Act::Pip);
        }
        if resp.clicked() {
            acts.push(Act::Toggle);
        }
        let next = self.counting();
        // Nothing left to show, as when the next video can't play: the window says why.
        let (Some(Ok(player)), Some(playing)) = (&mut self.player, &self.now) else { return self.toggle_pip() };
        let heard = self.settings.sound.audio_only || playing.height == 0;
        let pic = picture(ui, player, self.gl.as_deref().filter(|_| !heard), rect, 0.into());
        if let Some(n) = self.now.as_ref().filter(|_| heard) {
            egui::Image::new(n.video.thumb()).uv(THUMB_UV).paint_at(ui, inside(rect));
        }
        let clock = Clock::of(player);
        small_controls(ui, pic, 0.into(), &clock, player, [(Act::Pip, "Back to the window (P)"), (Act::ClosePip, "Close")], next.as_ref(), &mut acts);
        let (seek, _) = seek_bar(ui, pic, rect.with_min_y(rect.bottom() - 14.0), &clock, playing, false);
        acts.extend(seek.map(Act::Seek));
        extras::paint_flash(&self.flash, ui, pic.tex.map(|t| (t, rect)), rect);
        self.player_acts(acts);
    }
}

/// What a small video shows under the pointer: `corners`' two buttons (top left and right), -10,
/// play and next in the middle (or what is `next`, counting down), the time bottom left. And, at any time, that it loads or failed.
fn small_controls(ui: &mut Ui, pic: Pic, radius: egui::CornerRadius, clock: &Clock, player: &mpv::Player, corners: [(Act, &str); 2], next: Option<&upnext::Next>, acts: &mut Vec<Act>) {
    let (rect, paused) = (pic.rect, player.paused());
    let t = ui.ctx().animate_bool_with_time(egui::Id::unique("mini-shown"), ui.rect_contains_pointer(rect), 0.15);
    if t > 0.0 {
        let mut child = ui.new_child(UiBuilder::new().id_salt("mini-controls").max_rect(rect));
        child.set_opacity(t);
        let ui = &mut child;
        ui.painter().rect_filled(rect, radius, Color32::from_black_alpha(110));
        let circle = |ui: &Ui, center: egui::Pos2, size: f32| {
            let r = Rect::from_center_size(center, vec2(size, size));
            pic.frost(ui, r);
            r
        };
        let c = rect.center();
        for ((act, tip), (at, icon, id)) in corners.into_iter().zip([(rect.left_top() + vec2(28.0, 28.0), icon::EXPAND, "expand"), (rect.right_top() + vec2(-28.0, 28.0), icon::CLOSE, "close")]) {
            if tool(ui, circle(ui, at, 36.0), icon, id, tip, false).clicked() {
                acts.push(act);
            }
        }
        if next.is_none() {
            let r = circle(ui, c - vec2(66.0, 0.0), TOOL);
            if spot(ui, r, "back", "Back 10 seconds (J)").clicked() {
                acts.push(Act::Seek(clock.pos - 10.0));
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "-10", glass::semibold(13.0), Color32::WHITE);
        }
        if next.is_none() && !clock.loading && player.error.is_none() && tool(ui, circle(ui, c, 56.0), if paused { icon::PLAY } else { icon::PAUSE }, "play", if paused { "Play (K)" } else { "Pause (K)" }, false).clicked() {
            acts.push(Act::Toggle);
        }
        if next.is_none() && tool(ui, circle(ui, c + vec2(66.0, 0.0), TOOL), icon::NEXT, "next", "Next (Shift+N)", false).clicked() {
            acts.push(Act::Next);
        }
        let (at, total) = clock.labels();
        let text = |s: String| ui.painter().layout_no_wrap(s, FontId::proportional(12.0), Color32::WHITE);
        let (at, total) = (text(at), text(total));
        let pill = Rect::from_min_size(rect.left_bottom() + vec2(10.0, -38.0), vec2(at.size().x + total.size().x + 18.0, 24.0));
        pic.frost(ui, pill);
        time(ui, pos2(pill.left() + 9.0, pill.center().y), at, total, true);
    }
    if let Some(e) = &player.error {
        message(ui, rect.shrink2(vec2(0.0, 40.0)), e);
    } else if clock.loading {
        spinner(ui, rect);
    }
    if let Some(n) = next {
        upnext::card(ui, pic, n, true, acts);
    }
}

/// Round the time in its pill, both sides together.
const TIME_PAD: f32 = 28.0;

/// The controls a video has the width for.
#[derive(Debug, PartialEq)]
struct Fit {
    total: bool,
    cinema: bool,
    autoplay: bool,
    time: bool,
    slider: f32,
}

impl Fit {
    /// For `room` between the video's sides, with the volume's slider open: dropped in turn, the
    /// total time, cinema, autoplay, some of the slider, the time.
    fn new(room: f32, at: f32, total: f32, captions: bool, cinema: bool) -> Self {
        let mut f = Self { total: true, cinema, autoplay: true, time: true, slider: 76.0 };
        let over = |f: &Self| {
            let time = if f.time { SPACE + TIME_PAD + at + if f.total { total } else { 0.0 } } else { 0.0 };
            3.0 * (PILL + SPACE) + f.slider + EDGE + time + f.tools(captions) - room
        };
        f.total = over(&f) <= 0.0;
        f.cinema &= over(&f) <= 0.0;
        f.autoplay = over(&f) <= 0.0;
        f.time = over(&f) <= 36.0;
        f.slider = (f.slider - over(&f).max(0.0)).max(40.0);
        f
    }

    /// The right pill's width.
    fn tools(&self, captions: bool) -> f32 {
        8.0 + TOOL * (3 + captions as u8 + self.cinema as u8) as f32 + if self.autoplay { SWITCH } else { 0.0 }
    }
}

pub(super) fn pixels(ui: &Ui, rect: Rect) -> [i32; 2] {
    let ppp = ui.ctx().pixels_per_point();
    [(rect.width() * ppp).round() as i32, (rect.height() * ppp).round() as i32]
}

/// mpv's frame at `rect`, in the screen's own pixels.
pub(super) fn picture(ui: &Ui, player: &mut mpv::Player, gl: Option<&glow::Context>, rect: Rect, corners: egui::CornerRadius) -> Pic {
    let tex = gl.and_then(|gl| player.render(gl, pixels(ui, rect)));
    if let Some(t) = tex {
        egui::Image::new((t, rect.size())).corner_radius(corners).paint_at(ui, rect);
    }
    Pic { tex, rect }
}

/// Where a 16:9 picture goes in the middle of `rect`.
fn inside(rect: Rect) -> Rect {
    let w = rect.width().min(rect.height() * 16.0 / 9.0);
    Rect::from_center_size(rect.center(), vec2(w, w * 9.0 / 16.0))
}

/// What went wrong with a video, in the language spoken now.
pub(super) fn in_words(e: &str) -> String {
    match e.strip_prefix(yt::REFUSED) {
        Some(why) => trf!("YouTube says: {}", tr(why)),
        None => tr(e).to_owned(),
    }
}

/// What went wrong, in the middle of the video.
fn message(ui: &Ui, rect: Rect, text: &str) {
    let mut job = LayoutJob::simple(in_words(text), FontId::proportional(15.0), Color32::WHITE, (rect.width() - 48.0).max(80.0));
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(rect.center() - vec2(0.0, galley.size().y / 2.0), galley, Color32::WHITE);
}

fn spinner(ui: &Ui, rect: Rect) {
    loader::over(ui, rect, 56.0);
}

/// "1:23 / 4:56" from its left middle.
fn time(ui: &Ui, at: egui::Pos2, pos: Arc<egui::Galley>, total: Arc<egui::Galley>, show_total: bool) {
    let (w, h) = (pos.size().x, pos.size().y);
    ui.painter().galley(at - vec2(0.0, h / 2.0), pos, Color32::WHITE);
    if show_total {
        ui.painter().galley(at + vec2(w, -h / 2.0), total, Color32::WHITE);
    }
}

/// A round target on the glass, named by its tip. `id` stays when the tip changes.
fn spot(ui: &Ui, rect: Rect, id: &str, tip: &str) -> Response {
    let resp = named(ui.interact(rect, ui.scope_id().with(id), Sense::click()), tip);
    glass::of(true).state(ui.painter(), rect, rect.height() / 2.0, Color32::WHITE, &resp);
    resp.on_hover_text(tr(tip))
}

/// One with a white icon, underlined when `on`.
fn tool(ui: &Ui, rect: Rect, icon: Icon, id: &str, tip: &str, on: bool) -> Response {
    let resp = spot(ui, rect, id, tip);
    paint_icon(ui, icon, rect.center(), (rect.height() * 0.55).round(), Color32::WHITE);
    if on {
        ui.painter().rect_filled(Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 6.0), vec2(16.0, 2.0)), 1.0, Color32::WHITE);
    }
    resp
}

/// How far through `dur` the time `t` is, 0 to 1.
fn frac(t: f64, dur: f64) -> f32 {
    if dur > 0.0 { (t / dur).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

/// YouTube's seek bar along the middle of `rect`, `big` or the mini player's: played in the
/// accent, read ahead lighter, gaps between chapters, SponsorBlock's parts in green; the time,
/// the chapter and (when big) the frame under the pointer.
/// Where it was dragged or clicked to, once let go.
fn seek_bar(ui: &Ui, pic: Pic, rect: Rect, clock: &Clock, playing: &Now, big: bool) -> (Option<f64>, Response) {
    let dur = clock.dur;
    // Not for the keyboard's focus: the arrows, J and L seek from anywhere.
    let resp = ui.interact(rect, ui.scope_id().with("seek"), Sense::CLICK | Sense::DRAG).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::slider(dur > 0.0, clock.pos, tr("Seek")));
    let held = resp.interact_pointer_pos().map(|p| frac((p.x - rect.left()) as f64, rect.width() as f64)).filter(|_| dur > 0.0);
    let active = dur > 0.0 && (resp.hovered() || resp.is_pointer_button_down_on());
    let h = 3.0 + big as u8 as f32 + if active { 2.0 } else { 0.0 };
    // The mini player's lies on the picture's bottom edge, the big one in the middle of its room.
    let y = if rect.bottom() == pic.rect.bottom() { rect.bottom() - h / 2.0 } else { rect.center().y };
    let x = |f: f32| rect.left() + rect.width() * f;
    let part = |a: f32, b: f32| Rect::from_x_y_ranges(x(a)..=x(b), y - h / 2.0..=y + h / 2.0);
    let played = held.unwrap_or(frac(clock.pos, dur));
    let p = ui.painter();
    let starts: Vec<f32> = playing.chapters.iter().map(|c| frac(c.start, dur)).filter(|f| *f > 0.0 && *f < 1.0).collect();
    let ends = starts.iter().copied().chain([1.0]);
    for (a, b) in std::iter::once(0.0).chain(starts.iter().copied()).zip(ends) {
        // Up to the gap before the next chapter; one too short for a gap keeps a sliver.
        let shape = |to: f32, color: Color32| {
            let end = if b < 1.0 { (x(b) - 2.5).max(x(a) + 1.0) } else { x(1.0) };
            let r = part(a, to.min(b));
            if to > a {
                p.rect_filled(r.with_max_x(r.right().min(end)), if starts.is_empty() { h / 2.0 } else { 1.0 }, color);
            }
        };
        shape(1.0, Color32::from_white_alpha(70));
        shape(frac(clock.buffered, dur), Color32::from_white_alpha(90));
        shape(played, glass::seek());
    }
    for s in &playing.segments {
        p.rect_filled(part(frac(s.start, dur), frac(s.end, dur)), 0.0, Color32::from_rgb(0, 212, 0));
    }
    let head = pos2(x(played), y);
    if played > 0.0 && played < 1.0 {
        seekhead::glow(&p.with_clip_rect(pic.rect.intersect(p.clip_rect())), head, rect.left(), if big { 1.0 } else { 0.7 });
        p.circle_filled(head, h / 2.0, glass::seek());
    }
    // The big one's is there as long as the controls are.
    if active || (big && dur > 0.0) {
        seekhead::thumb(ui, glass::tune().thumb, head, if active { 8.0 } else { 6.5 });
    }
    if let Some(f) = held.or(resp.hover_pos().filter(|_| dur > 0.0).map(|p| frac((p.x - rect.left()) as f64, rect.width() as f64))) {
        let t = f as f64 * dur;
        let mut job = LayoutJob::default();
        if let Some(c) = chapter_at(&playing.chapters, t) {
            job.append(&format!("{}   ", c.title), 0.0, egui::TextFormat::simple(FontId::proportional(12.5), Color32::WHITE));
        }
        let galley = {
            // The name gives way, not the time.
            let time = p.layout_no_wrap(hms(t), glass::semibold(12.5), Color32::WHITE);
            job.wrap = egui::text::TextWrapping::truncate_at_width(if job.is_empty() { 0.0 } else { 240.0 });
            (p.layout_job(job), time)
        };
        let size = vec2(galley.0.size().x + galley.1.size().x, galley.1.size().y) + vec2(18.0, 8.0);
        let area = pic.rect.shrink(EDGE.min(rect.left() - pic.rect.left()).max(4.0));
        let tip = keep_in(area, pos2(x(f) - size.x / 2.0, y - 14.0 - size.y), size);
        pic.frost(ui, tip);
        p.galley(tip.min + vec2(9.0, 4.0), galley.0.clone(), Color32::WHITE);
        p.galley(tip.min + vec2(9.0 + galley.0.size().x, 4.0), galley.1, Color32::WHITE);
        if let Some(b) = playing.board.iter().flatten().next().filter(|_| big) {
            let (sheet, uv) = b.at(t, dur);
            let size = b.size * (208.0 / b.size.x).min(117.0 / b.size.y);
            let r = keep_in(area, pos2(x(f) - size.x / 2.0, tip.top() - 8.0 - size.y), size);
            p.rect_filled(r, 10.0, Color32::from_black_alpha(150));
            egui::Image::new(sheet).uv(uv).show_loading_spinner(false).corner_radius(10).paint_at(ui, r);
            p.rect_stroke(r, 10.0, egui::Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Inside);
        }
    }
    let done = resp.drag_stopped() || resp.clicked();
    (held.filter(|_| done).map(|f| (f as f64 * dur).min(dur - 0.5)), resp)
}

/// The chapter `t` seconds in.
fn chapter_at(chapters: &[Chapter], t: f64) -> Option<&Chapter> {
    chapters.iter().rev().find(|c| c.start <= t)
}

/// The volume's slider in `rect`. The new level, 0 to 100, while it is pressed or dragged, or
/// from the arrows when the keyboard is on it.
fn volume_bar(ui: &Ui, rect: Rect, vol: f64) -> (Option<f64>, Response) {
    let resp = ui.interact(rect, ui.scope_id().with("volume"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::slider(true, vol, tr("Volume")));
    let track = Rect::from_center_size(rect.center(), vec2((rect.width() - 14.0).max(1.0), 4.0));
    let mut level = resp.interact_pointer_pos().map(|p| frac((p.x - track.left()) as f64, track.width() as f64) as f64 * 100.0);
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let by = ui.input(|i| i.num_presses(Key::ArrowRight) as f64 - i.num_presses(Key::ArrowLeft) as f64) * 5.0;
        level = level.or((by != 0.0).then_some((vol + by).clamp(0.0, 100.0)));
    }
    let x = track.left() + track.width() * (level.unwrap_or(vol) / 100.0) as f32;
    let p = ui.painter();
    p.rect_filled(track, 2.0, Color32::from_white_alpha(70));
    p.rect_filled(track.with_max_x(x), 2.0, Color32::WHITE);
    p.circle_filled(pos2(x, track.center().y), 6.0, Color32::WHITE);
    glass::of(true).state(p, rect, 8.0, Color32::TRANSPARENT, &resp);
    (level, resp)
}

/// A box of `size` at `at`, moved into `area` (from its top left when it is too big for it).
fn keep_in(area: Rect, at: egui::Pos2, size: egui::Vec2) -> Rect {
    Rect::from_min_size(at.min(area.max - size).max(area.min), size)
}

/// Where the mini player rests in a corner: bit 0 right, bit 1 bottom.
fn corner_rect(win: Rect, size: egui::Vec2, corner: u8) -> Rect {
    let area = win.shrink(20.0);
    let at = pos2(if corner & 1 != 0 { area.right() - size.x } else { area.left() }, if corner & 2 != 0 { area.bottom() - size.y } else { area.top() });
    keep_in(win, at, size)
}

fn nearest_corner(win: Rect, p: egui::Pos2) -> u8 {
    (p.x >= win.center().x) as u8 | (((p.y >= win.center().y) as u8) << 1)
}

pub(super) fn quality_label(h: u32) -> String {
    match h {
        4320 => "8K".into(),
        2160 => "4K".into(),
        0 => tr("Auto").to_owned(),
        h => format!("{h}p"),
    }
}

pub(super) fn hms(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_fraction_clamps() {
        assert_eq!((frac(5.0, 0.0), frac(30.0, 20.0), frac(-3.0, 20.0), frac(5.0, 20.0)), (0.0, 1.0, 0.0, 0.25));
    }

    #[test]
    fn mini_player_settles_in_the_nearest_corner_and_stays_inside() {
        let (win, size) = (Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0)), vec2(400.0, 285.0));
        for corner in 0..4 {
            let r = corner_rect(win, size, corner);
            assert!(win.shrink(19.9).contains_rect(r), "{corner}: {r}");
            assert_eq!(nearest_corner(win, r.center()), corner);
        }
        assert_eq!(corner_rect(win, size, 3).max, pos2(980.0, 580.0));
        assert_eq!(keep_in(win, pos2(900.0, -50.0), size).min, pos2(600.0, 0.0));
        // A window smaller than the card.
        assert_eq!(keep_in(win, pos2(50.0, 50.0), vec2(1200.0, 700.0)).min, win.min);
    }

    #[test]
    fn controls_fit_the_video() {
        let used = |f: &Fit, at: f32, total: f32, captions| 3.0 * (PILL + SPACE) + f.slider + EDGE + f.tools(captions) + if f.time { SPACE + TIME_PAD + at + if f.total { total } else { 0.0 } } else { 0.0 };
        assert_eq!(Fit::new(900.0, 48.0, 62.0, true, true), Fit { total: true, cinema: true, autoplay: true, time: true, slider: 76.0 });
        // 480 wide, hours long, with captions; then the total goes before cinema, and that before autoplay.
        for room in [456.0, 500.0, 540.0, 580.0, 620.0, 660.0] {
            let f = Fit::new(room, 48.0, 62.0, true, true);
            assert!(used(&f, 48.0, 62.0, true) <= room, "{room}: {f:?}");
            assert!(f.total <= f.cinema && f.cinema <= f.autoplay && f.autoplay <= f.time, "{room}: {f:?}");
        }
        assert!(!Fit::new(900.0, 48.0, 62.0, true, false).cinema);
    }

    fn app(ctx: &egui::Context) -> App {
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc);
        app.pages.truncate(1);
        app.now = Some(Now::new(Video { id: "x".into(), title: "A title".into(), ..Default::default() }));
        app
    }

    /// Runs frames of `show`, one for each step's events.
    fn frames(ctx: &egui::Context, size: egui::Vec2, t: &mut f64, steps: Vec<Vec<egui::Event>>, mut show: impl FnMut(&mut Ui)) {
        for events in steps {
            *t += 0.05;
            ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), time: Some(*t), events, ..Default::default() }, |ui| show(ui)).textures_delta.clear();
        }
    }

    fn press(p: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    #[test]
    fn a_drag_moves_the_mini_player_and_a_click_opens_it() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let (win, mut t) = (vec2(1200.0, 800.0), 0.0);
        let on = |app: &App| corner_rect(Rect::from_min_size(egui::Pos2::ZERO, win), vec2(400.0, 285.0), app.settings.mini_corner);
        let caption = on(&app).left_bottom() + vec2(60.0, -20.0);
        let to = pos2(150.0, 200.0);
        let mv = egui::Event::PointerMoved;
        frames(&ctx, win, &mut t, vec![vec![], vec![], vec![mv(caption)], vec![press(caption, true)], vec![mv(caption - vec2(40.0, 40.0))], vec![mv(to)], vec![], vec![press(to, false)], vec![], vec![], vec![], vec![], vec![], vec![], vec![]], |ui| app.mini_player(ui.ctx()));
        assert_eq!((app.settings.mini_corner, app.pages.len()), (0, 1));
        let at = egui::AreaState::load(&ctx, egui::Id::unique("mini")).unwrap().rect();
        assert!((at.min - on(&app).min).length() < 1.0, "{at}");
        let caption = at.left_bottom() + vec2(60.0, -20.0);
        frames(&ctx, win, &mut t, vec![vec![mv(caption)], vec![press(caption, true)], vec![press(caption, false)]], |ui| app.mini_player(ui.ctx()));
        assert!(matches!(app.page(), Page::Watch(_)));
    }

    #[test]
    fn a_channel_is_pinned_from_its_page_and_moved_from_the_rail() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        app.pinned.clear();
        let channel = |id: &str| Video { channel: id.into(), channel_id: id.into(), ..Default::default() };
        app.list.channel = Some(yt_browse::Channel { id: "UC1".into(), title: "UC1".into(), ..Default::default() });
        app.list_page = Some(Page::Channel { id: "UC1".into(), name: "UC1".into() });
        let (win, mut t) = (vec2(1200.0, 800.0), 0.0);
        // Where the button is: found by its name.
        ctx.enable_accesskit();
        let mut at = None;
        for _ in 0..3 {
            t += 0.05;
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, win)), time: Some(t), ..Default::default() }, |ui| app.channel_page(ui, "UC1"));
            out.textures_delta.clear();
            at = out.platform_output.accesskit_update.iter().flat_map(|u| &u.nodes).find(|(_, n)| n.label() == Some("Pin to sidebar")).and_then(|(_, n)| n.bounds()).map(|b| pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32));
        }
        let at = at.expect("the button");
        frames(&ctx, win, &mut t, vec![vec![egui::Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)], vec![]], |ui| app.channel_page(ui, "UC1"));
        assert!(app.pinned("UC1"));
        app.toggle_pin(&channel("UC2"));
        app.toggle_pin(&channel(""));
        assert_eq!(app.pinned.len(), 2);
        app.toggle_pin(&channel("UC1"));
        assert!(app.pinned("UC2") && !app.pinned("UC1"));
    }
}
