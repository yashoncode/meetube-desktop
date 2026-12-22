//! Voice search: the microphone in the search field and the panel under it.

use super::*;
use crate::voice::{self, Error, Heard, Listen};

#[derive(Default)]
pub(super) struct Voice {
    /// Counts the listens: what an earlier one still says is passed over.
    key: u64,
    on: Option<Listen>,
    words: String,
    error: Option<Error>,
    /// The page it began on.
    page: Option<Page>,
    /// The video it paused.
    paused: Option<String>,
}

impl App {
    fn listen(&mut self) {
        self.close_voice();
        self.suggest.open = false;
        if let (Some(now), Some(Ok(p))) = (&self.now, &self.player)
            && !p.paused()
        {
            // At its end there is nothing to go on with.
            self.voice.paused = (!p.ended()).then(|| now.video.id.clone());
            p.set_paused(true);
        }
        self.voice.page = Some(self.page());
        let (key, tx, ctx) = (self.voice.key, std::sync::Mutex::new(self.tx.clone()), self.ctx.clone());
        self.voice.on = Some(voice::listen(Arc::new(move |heard| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(Msg::Voice(key, heard));
            }
            ctx.request_repaint();
        })));
    }

    /// Stops listening, or puts the error away.
    fn close_voice(&mut self) {
        let Voice { key, paused, .. } = std::mem::take(&mut self.voice);
        self.voice.key = key + 1;
        self.go_on_after(paused);
    }

    /// The video paused for listening plays on, unless another took its place.
    fn go_on_after(&self, paused: Option<String>) {
        if let (Some(id), Some(now), Some(Ok(p))) = (paused, &self.now, &self.player)
            && now.video.id == id
        {
            p.set_paused(false);
        }
    }

    pub(super) fn heard(&mut self, key: u64, heard: Heard) {
        if key != self.voice.key {
            return;
        }
        match heard {
            Heard::Words(w) => self.voice.words = w,
            Heard::Done(w) => {
                self.close_voice();
                self.query = w.clone();
                self.search_for(&w);
            }
            Heard::Failed(e) => {
                (self.voice.on, self.voice.error) = (None, Some(e));
                let paused = self.voice.paused.take();
                self.go_on_after(paused);
            }
        }
    }

    /// Another page, no search field to see, or a video that plays: it listens no more.
    pub(super) fn mind_voice(&mut self) {
        let playing = self.voice.on.is_some() && self.now.is_some() && matches!(&self.player, Some(Ok(p)) if !p.paused());
        if self.voice.page.as_ref().is_some_and(|p| *p != self.page()) || (self.voice.page.is_some() && (self.fullscreen || self.pip)) || playing {
            self.close_voice();
        }
    }

    /// Esc is the panel's before the search field, full screen or a menu sees it.
    pub(super) fn voice_esc(&mut self, input: &mut egui::RawInput) {
        let esc = |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::Escape, pressed: true, .. });
        if self.voice.page.is_some() && input.events.iter().any(esc) {
            input.events.retain(|e| !esc(e));
            self.close_voice();
        }
    }

    /// The button at the right in the search `field`, and what is under it. `typing` ends it.
    pub(super) fn voice_search(&mut self, ui: &mut Ui, field: Rect, typing: bool) {
        let g = Glass::of(ui);
        let on = self.voice.on.is_some();
        let at = Rect::from_center_size(pos2(field.right() - 24.0, field.center().y), vec2(32.0, 32.0));
        if g.icon_button(&mut ui.new_child(UiBuilder::new().id_salt("voice").max_rect(at)), icon::MIC, 32.0, on, if on { "Stop listening" } else { "Search by voice" }).clicked() {
            if on { self.close_voice() } else { self.listen() }
            return;
        }
        if self.voice.page.is_none() {
            return;
        }
        if typing {
            self.close_voice();
            return;
        }
        let error = self.voice.error;
        // A narrow window's field is too small for an error and its buttons.
        let win = ui.ctx().content_rect().shrink(GAP);
        let w = field.width().max(380.0).min(win.width());
        let x = (field.center().x - w / 2.0).clamp(win.left(), win.right() - w);
        let (left, wide) = (x + 76.0, w - 96.0);
        let text = |s: String, font: FontId, color: Color32| ui.painter().layout(s, font, color, wide);
        let (head, body) = match error {
            Some(e) => (text("Voice search".into(), glass::semibold(15.0), g.text), text(e.text().into(), FontId::proportional(14.0), g.text)),
            None => {
                let head = text("Listening…".into(), glass::semibold(15.0), g.text);
                let hint = if self.voice.words.is_empty() { "Say what to search for" } else { &self.voice.words };
                let color = if self.voice.words.is_empty() { g.weak } else { g.text };
                let mut body = text(hint.into(), FontId::proportional(16.0), color);
                // The latest words are the ones to see.
                let mut rest = hint;
                while body.rows.len() > 2 && let Some((_, r)) = rest.split_once(' ') {
                    rest = r;
                    body = text(format!("…{rest}"), FontId::proportional(16.0), color);
                }
                (head, body)
            }
        };
        let words = body.size().y;
        let h = 18.0 + head.size().y + 4.0 + words + if error.is_some() { 14.0 + 44.0 } else { 0.0 } + 18.0;
        let rect = Rect::from_min_size(pos2(x, field.bottom() + 6.0), vec2(w, h.max(80.0)));
        let still = glass::tune().still || ui.style().animation_time == 0.0;
        let (mut again, mut close) = (false, false);
        egui::Area::new(egui::Id::unique("voice")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ui.ctx(), |ui| {
            let resp = ui.allocate_rect(rect, Sense::hover());
            let said = format!("{} {}", head.text(), body.text());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
            let p = ui.painter();
            p.add(ui.visuals().popup_shadow.as_shape(rect, 22));
            // Nothing here can blur the page: seen through it, its words would mix with these.
            g.glass(p, rect, 22.0, g.solid);
            let mark = pos2(x + 40.0, rect.top() + 40.0);
            if error.is_none() {
                let beat = if still { 0.5 } else { (0.5 - 0.5 * (ui.input(|i| i.time) * std::f64::consts::TAU / 1.8).cos()) as f32 };
                p.circle_filled(mark, 20.0 + 7.0 * beat, glass::accent().gamma_multiply(0.30 - 0.15 * beat));
                p.circle_filled(mark, 19.0, glass::accent());
                if !still {
                    ui.ctx().request_repaint_after(Duration::from_millis(33));
                }
            } else {
                p.circle_filled(mark, 19.0, g.hov);
            }
            paint_icon(ui, icon::MIC, mark, 20.0, if error.is_none() { INK } else { g.weak });
            let y = rect.top() + 18.0;
            let under = y + head.size().y + 4.0;
            p.galley(pos2(left, y), head, g.text);
            p.galley(pos2(left, under), body, g.text);
            let Some(e) = error else { return };
            let row = Rect::from_min_size(pos2(left, under + words + 14.0), vec2(wide, 44.0));
            ui.scope_builder(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(page) = e.settings() && g.main(ui, "Open settings").clicked() {
                    // Not `open_url`: that is the browser's.
                    if let Err(e) = std::process::Command::new("explorer.exe").arg(page).spawn() {
                        log::warn!("settings: {e}");
                    }
                    close = true;
                }
                again = g.tonal(ui, None, "Try again").clicked();
            });
        });
        let outside = error.is_some() && ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p) && !field.contains(p)));
        if again {
            self.listen();
        } else if close || outside {
            self.close_voice();
        }
    }
}
