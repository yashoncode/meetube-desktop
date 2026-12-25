//! A phone as the remote: links it, does what it asks, and tells it what plays.

use super::*;
use crate::lounge::{Cmd, Lounge, Say, Told};

#[derive(Default)]
pub(super) struct Remote {
    lounge: Option<Lounge>,
    phones: Vec<String>,
    /// The box with the code is open; the code, once it is here.
    link: Option<Option<Result<String, String>>>,
    /// The list a phone sent, and the phone's name for it.
    sent: Vec<String>,
    list: String,
    /// What the phones were last told, and when.
    told: Option<(State, Instant)>,
    /// Where the video a phone sent is to start.
    pub(super) at: Option<(String, f64)>,
}

/// What plays, as the phones know it.
#[derive(Clone, PartialEq, Default)]
struct State {
    id: String,
    /// 1 plays, 2 is paused, 3 loads, 0 has ended.
    is: u8,
    at: f64,
    dur: f64,
    volume: u32,
    muted: bool,
    /// Whether there is one before it, and one after.
    turns: (bool, bool),
}

impl State {
    /// Whether a phone that heard `self` `ago` seconds since would show `now` wrongly.
    fn stale(&self, now: &State, ago: f64) -> bool {
        let at = self.at + if self.is == 1 { ago } else { 0.0 };
        self.id != now.id || self.is != now.is || (at - now.at).abs() > 2.0 || (self.dur > 0.0) != (now.dur > 0.0)
    }
}

fn file() -> Option<std::path::PathBuf> {
    Some(crate::session::data_dir()?.join("screen"))
}

impl App {
    /// Phones linked before can connect from the start.
    pub(super) fn wait_for_phones(&mut self) {
        if file().is_some_and(|f| f.exists()) {
            self.start_lounge();
        }
    }

    fn start_lounge(&mut self) {
        if self.remote.lounge.is_none()
            && let Some(f) = file()
        {
            let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
            self.remote.lounge = Some(Lounge::start(self.yt.http.clone(), f, move |c| {
                _ = tx.send(Msg::Phone(c));
                ctx.request_repaint();
            }));
        }
    }

    pub(super) fn obey_phone(&mut self, cmd: Cmd) {
        let playing = |app: &Self, on: bool| {
            if let Some(Ok(p)) = &app.player {
                p.set_paused(!on);
            }
        };
        // The phone plays the video: MeeTube comes with it.
        if self.tune.on && self.now.is_some() && matches!(cmd, Cmd::Resume | Cmd::Next | Cmd::Previous) {
            self.flip();
        }
        match cmd {
            Cmd::Phones(p) => {
                if let Some(new) = p.iter().find(|n| !self.remote.phones.contains(n)).or(p.last().filter(|_| p.len() > self.remote.phones.len())) {
                    self.say(trf!("{} is connected", new));
                    self.remote.link = None;
                    self.remote.told = None;
                }
                self.remote.phones = p;
            }
            Cmd::Code(c) => {
                if let Some(l) = &mut self.remote.link {
                    *l = Some(c);
                }
            }
            Cmd::Play { mut ids, index, at, list } => {
                self.remote.sent = ids.clone();
                let after = ids.split_off(index + 1);
                let Some(id) = ids.pop() else { return };
                self.remote.list = list;
                self.countdown = None;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                let video = |id: String| Video { id, ..Default::default() };
                if self.now.as_ref().is_some_and(|n| n.video.id == id) {
                    if let Some(Ok(p)) = &self.player {
                        p.seek(at);
                    }
                    playing(self, true);
                } else {
                    self.remote.at = Some((id.clone(), at));
                }
                self.leave_watch();
                self.queue.clear();
                self.open_there(Page::Watch(video(id)));
                self.queue.extend(after.into_iter().map(video));
            }
            Cmd::Add(ids) => ids.into_iter().for_each(|id| self.queue_add(Video { id, ..Default::default() })),
            Cmd::Resume if matches!(&self.player, Some(Ok(p)) if p.ended()) => self.toggle_play(),
            Cmd::Resume => playing(self, true),
            Cmd::Pause => playing(self, false),
            Cmd::Stop => {
                self.leave_watch();
                self.stop();
            }
            Cmd::Next => self.next_video(),
            Cmd::Previous => match self.now.as_ref().and_then(|n| self.sent_at(&n.video.id)) {
                Some(i) if i > 0 => {
                    let (ids, list) = (self.remote.sent.clone(), self.remote.list.clone());
                    self.obey_phone(Cmd::Play { ids, index: i - 1, at: 0.0, list });
                }
                _ => self.prev_video(),
            },
            Cmd::Seek(to) => {
                if let Some(Ok(p)) = &self.player {
                    p.seek(to);
                }
            }
            Cmd::Volume { to, by, muted } => {
                let s = &mut self.settings;
                s.volume = to.unwrap_or(s.volume + by).clamp(0.0, 100.0);
                s.muted = muted.unwrap_or(s.muted && to.is_none());
                self.apply_audio();
            }
            Cmd::Ask => self.remote.told = None,
        }
    }

    /// Which of the phone's list `id` is.
    fn sent_at(&self, id: &str) -> Option<usize> {
        self.remote.sent.iter().position(|s| s == id)
    }

    /// Tells the phones what changed. From `logic`, so minimised too.
    pub(super) fn tell_phones(&mut self) {
        let Some(lounge) = self.remote.lounge.as_ref().filter(|_| !self.remote.phones.is_empty()) else { return };
        let mut s = State { volume: self.settings.volume.min(100.0).round() as u32, muted: self.settings.muted, ..Default::default() };
        if let (Some(n), Some(Ok(p))) = (&self.now, &self.player) {
            let is = if p.ended() { 0 } else if !p.loaded() || p.loading() { 3 } else if p.paused() { 2 } else { 1 };
            (s.id, s.is, s.at, s.dur) = (n.video.id.clone(), is, p.position(), p.duration());
        }
        // One on its way, or that can't play: `now` is still the one before it.
        let wanted = if let Some(Page::Watch(v) | Page::Short(v)) = self.pages.last() { Some(v) } else { self.upcoming.as_ref() };
        if let Some(v) = wanted.filter(|v| v.id != s.id) {
            let failed = matches!(self.streams.get(&v.id), Some((_, Err(_))));
            (s.id, s.is, s.at, s.dur) = (v.id.clone(), if failed { 0 } else { 3 }, 0.0, 0.0);
        }
        let place = self.sent_at(&s.id);
        s.turns = (place.is_some_and(|i| i > 0) || !self.before.is_empty(), self.after().is_some());
        // Not each step of a drag: where it ends is what counts.
        const REST: Duration = Duration::from_millis(300);
        if let Some((t, at)) = &self.remote.told
            && (&t.id, t.is) == (&s.id, s.is)
            && at.elapsed() < REST
        {
            self.ctx.request_repaint_after(REST);
            return;
        }
        let (first, last) = match &self.remote.told {
            Some((t, at)) => (false, (t.clone(), at.elapsed().as_secs_f64())),
            None => (true, Default::default()),
        };
        let mut out: Vec<Told> = Vec::new();
        let louder = first || (last.0.volume, last.0.muted) != (s.volume, s.muted);
        let stale = first || last.0.stale(&s, last.1);
        if first || last.0.id != s.id {
            let mut f = Vec::new();
            if !s.id.is_empty() {
                f = self.place(&s);
                f.push(("videoId", s.id.clone()));
                if let Some(i) = place {
                    f.extend([("listId", self.remote.list.clone()), ("currentIndex", i.to_string())]);
                }
            }
            out.push(("nowPlaying", f));
        } else if stale {
            out.push(("onStateChange", self.place(&s)));
        }
        if first || last.0.turns != s.turns {
            out.push(("onHasPreviousNextChanged", vec![("hasPrevious", s.turns.0.to_string()), ("hasNext", s.turns.1.to_string())]));
        }
        if louder {
            out.push(("onVolumeChanged", vec![("volume", s.volume.to_string()), ("muted", s.muted.to_string())]));
        }
        if out.is_empty() {
            return;
        }
        out.into_iter().for_each(|t| lounge.say(Say::Tell(t)));
        if !stale {
            // The place they know stays the one to go by.
            (s.id, s.is, s.at, s.dur) = (last.0.id, last.0.is, last.0.at + if last.0.is == 1 { last.1 } else { 0.0 }, last.0.dur);
        }
        self.remote.told = Some((s, Instant::now()));
    }

    fn place(&self, s: &State) -> Vec<(&'static str, String)> {
        let secs = |n: f64| format!("{n:.3}");
        vec![("currentTime", secs(s.at)), ("duration", secs(s.dur)), ("state", s.is.to_string()), ("loadedTime", secs(s.at)), ("seekableStartTime", "0".into()), ("seekableEndTime", secs(s.dur))]
    }

    pub(super) fn phone_settings(&mut self, ui: &mut Ui, g: &Glass) {
        let names = self.remote.phones.join(", ");
        let sub = if names.is_empty() { "Send videos here from MeeTube or YouTube on your phone, and control them from there".to_owned() } else { trf!("Connected: {}", names) };
        browse::setting(ui, g, "Use your phone as the remote", &sub, 150.0, |ui| {
            if g.tonal(ui, None, "Link a phone").clicked() {
                self.start_lounge();
                self.ask_code();
            }
        });
        if self.remote.lounge.is_some() {
            browse::setting(ui, g, "Linked phones", "They can connect whenever MeeTube is open here", 150.0, |ui| {
                if g.tonal(ui, None, "Unlink all").clicked() {
                    // Without its name at YouTube nobody finds it.
                    match file().map(std::fs::remove_file) {
                        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => self.say(trf!("The phones couldn't be unlinked: {}", e)),
                        _ => {
                            self.remote = Default::default();
                            self.say("No phone is linked any more");
                        }
                    }
                }
            });
        }
    }

    fn ask_code(&mut self) {
        self.remote.link = Some(None);
        if let Some(l) = &self.remote.lounge {
            l.say(Say::Code);
        }
    }

    /// The box with the code to type on the phone.
    pub(super) fn link_box(&mut self, ctx: &egui::Context) {
        let Some(link) = &self.remote.link else { return };
        let g = glass::of(ctx.global_style().visuals.dark_mode);
        let (mut again, mut close) = (false, false);
        let r = egui::Modal::new(egui::Id::unique("link phone")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(24)).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(tr("Link a phone")).font(glass::bold(18.0)));
            ui.add_space(8.0);
            ui.label(tr("MeeTube on the phone: Settings, then Link with TV code."));
            ui.label(tr("YouTube on the phone: Settings, Watch on TV, Enter TV code."));
            ui.add_space(16.0);
            ui.vertical_centered(|ui| match link {
                None => drop(crate::loader::show(ui, 40.0)),
                Some(Ok(c)) => drop(ui.label(RichText::new(c).font(glass::bold(34.0)).color(g.text))),
                Some(Err(e)) => drop(ui.label(tr(e))),
            });
            ui.add_space(16.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 44.0), Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                close = g.tonal(ui, None, "Close").clicked();
                again = link.is_some() && g.tonal(ui, None, "New code").clicked();
            });
        });
        if again {
            self.ask_code();
        } else if close || r.should_close() {
            self.remote.link = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_hear_of_jumps_but_not_of_playing_on() {
        let s = State { id: "a".into(), is: 1, at: 10.0, dur: 100.0, ..Default::default() };
        assert!(!s.stale(&State { at: 40.5, ..s.clone() }, 30.0));
        assert!(s.stale(&State { at: 70.0, ..s.clone() }, 30.0) && s.stale(&State { is: 2, at: 40.0, ..s.clone() }, 30.0));
        let paused = State { is: 2, ..s.clone() };
        assert!(!paused.stale(&paused, 60.0) && paused.stale(&State { id: "b".into(), ..paused.clone() }, 0.0));
    }
}
