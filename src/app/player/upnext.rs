//! Up next: the card that counts down over a video that ended, as on MeeTube mobile.

use super::*;

/// The lengths to pick from, in seconds; 0 goes on at once.
pub(in crate::app) const DELAYS: [u8; 5] = [0, 5, 10, 15, 20];

/// Since which video ended, and until when.
#[derive(Clone)]
pub(in crate::app) struct Countdown {
    id: String,
    until: Instant,
    total: Duration,
}

impl Countdown {
    fn left(&self, now: Instant) -> Duration {
        self.until.saturating_duration_since(now)
    }
}

/// What the card shows this frame.
pub(super) struct Next {
    video: Video,
    left: f32,
    total: f32,
}

impl Next {
    /// 3, 2, 1.
    fn secs(&self) -> f32 {
        self.left.ceil()
    }

    /// 1 at first, 0 at the end; second by second without motion.
    fn part(&self) -> f32 {
        let left = if glass::tune().still { self.secs() } else { self.left };
        left / self.total
    }
}

impl App {
    /// The video played to its end with something to go on with.
    pub(in crate::app) fn over(&mut self, now: Instant) {
        let total = Duration::from_secs(self.settings.next_delay as u64);
        if total.is_zero() || self.after().is_none() {
            return self.next_video();
        }
        self.countdown = self.now.as_ref().map(|n| Countdown { id: n.video.id.clone(), until: now + total, total });
    }

    /// Goes on when the time is up, unless the video was wound back (no longer `ended`), left or
    /// has nothing after it any more. From `logic`, so minimised too.
    pub(in crate::app) fn count_down(&mut self, ended: bool, now: Instant) {
        let Some(c) = &self.countdown else { return };
        let same = self.now.as_ref().is_some_and(|n| n.video.id == c.id) && self.upcoming.is_none() && !matches!(self.pages.last(), Some(Page::Watch(v) | Page::Short(v)) if v.id != c.id);
        let wanted = self.settings.autoplay || !self.queue.is_empty();
        let next = self.after().filter(|_| ended && same && wanted).map(|v| v.id.clone());
        let left = c.left(now);
        match next {
            None => self.countdown = None,
            Some(_) if left.is_zero() => self.next_video(),
            Some(id) => {
                // Here by then, so it starts at once.
                self.fetch(&id);
                self.ctx.request_repaint_after(left);
            }
        }
    }

    pub(super) fn counting(&self) -> Option<Next> {
        let c = self.countdown.as_ref()?;
        Some(Next { video: self.after()?.clone(), left: c.left(Instant::now()).as_secs_f32(), total: c.total.as_secs_f32() })
    }
}

/// The card over `pic`, and its buttons' acts; `small` in the mini player and picture in picture.
pub(super) fn card(ui: &mut Ui, pic: Pic, next: &Next, small: bool, acts: &mut Vec<Act>) {
    let still = glass::tune().still;
    if still {
        ui.ctx().request_repaint_after(Duration::from_secs_f32((next.left - next.secs() + 1.0).max(0.01)));
    } else {
        ui.ctx().request_repaint();
    }
    let full = !small && pic.rect.width() >= 520.0 && pic.rect.height() >= 300.0;
    let size = if full { vec2(420.0, 154.0) } else { vec2((pic.rect.width() - 24.0).min(320.0), 52.0) };
    let shown = if still { 1.0 } else { ((next.total - next.left) / 0.2).clamp(0.0, 1.0) };
    // Clear of the seek bar and the buttons.
    let y = if small { pic.rect.center().y } else { pic.rect.center().y.min(pic.rect.bottom() - 92.0 - size.y / 2.0) };
    let card = Rect::from_center_size(pos2(pic.rect.center().x, y + 8.0 * (1.0 - shown)).round(), size);
    let mut child = ui.new_child(UiBuilder::new().id_salt("up-next").max_rect(card));
    child.set_opacity(shown);
    let ui = &mut child;
    // A click beside its buttons isn't one on the video.
    ui.interact(card, ui.scope_id().with("card"), Sense::click_and_drag());
    let radius = if full { glass::radius().clamp(12.0, 20.0) } else { 26.0 };
    glass::frost(ui.painter(), pic.tex.map(|t| (t, pic.rect)), card, radius);
    if glass::tune().frost == 3 {
        // Its shadow alone is too little under this much text.
        ui.painter().rect_filled(card, radius, Color32::from_black_alpha(150));
    }
    if full { large(ui, card, radius, next, acts) } else { compact(ui, card, next, acts) }
}

fn large(ui: &mut Ui, card: Rect, radius: f32, next: &Next, acts: &mut Vec<Act>) {
    let weak = glass::of(true).weak;
    let v = &next.video;
    let inner = card.shrink(14.0);
    let thumb = Rect::from_min_size(inner.min, vec2(128.0, 72.0));
    browse::picture(ui, &v.thumb(), THUMB_UV, thumb, glass::radius().min(10.0) as u8);
    let mut at = pos2(thumb.right() + 12.0, inner.top() - 1.0);
    for (text, font, color, rows) in [(trf!("Up next in {}", next.secs()), FontId::proportional(12.5), weak, 1), (v.title.clone(), glass::semibold(14.5), Color32::WHITE, 2), (v.channel.clone(), FontId::proportional(12.5), weak, 1)] {
        let galley = text_in(ui, text, font, color, inner.right() - at.x, rows);
        let h = galley.size().y;
        ui.painter().galley(at, galley, color);
        at.y += h + 2.0;
    }
    const GAP: f32 = 8.0;
    let w = (inner.width() - 2.0 * GAP) / 3.0;
    for (i, (act, label)) in [(Act::Stay, "Cancel"), (Act::Toggle, "Replay"), (Act::Next, "Play now")].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(inner.left() + i as f32 * (w + GAP), thumb.bottom() + 13.0), vec2(w, 36.0));
        let (fill, g) = if i == 2 { (Color32::WHITE, glass::of(false)) } else { (Color32::from_white_alpha(34), glass::of(true)) };
        let resp = named(ui.interact(r, ui.scope_id().with(label), Sense::click()), label);
        let p = ui.painter();
        p.rect_filled(r, 18.0, fill);
        g.state(p, r, 18.0, g.text, &resp);
        p.text(r.center(), Align2::CENTER_CENTER, tr(label), glass::semibold(14.0), g.text);
        if resp.clicked() {
            acts.push(act);
        }
    }
    // The card's own bottom edge, so it ends on the round corners.
    let bar = card.with_min_y(card.bottom() - 3.0).with_max_x(card.left() + card.width() * next.part());
    ui.painter().with_clip_rect(bar).rect_filled(card, radius, glass::seek());
}

fn compact(ui: &mut Ui, card: Rect, next: &Next, acts: &mut Vec<Act>) {
    let y = card.center().y;
    let ring = pos2(card.left() + 26.0, y);
    let p = ui.painter();
    p.circle_stroke(ring, 16.0, egui::Stroke::new(2.5, Color32::from_white_alpha(50)));
    let turn = next.part() * std::f32::consts::TAU;
    p.line((0..=48).map(|i| ring + 16.0 * egui::Vec2::angled(turn * i as f32 / 48.0 - std::f32::consts::FRAC_PI_2)).collect(), egui::Stroke::new(2.5, glass::seek()));
    p.text(ring, Align2::CENTER_CENTER, next.secs(), glass::semibold(13.0), Color32::WHITE);
    let left = ring.x + 26.0;
    let room = card.right() - 80.0 - left;
    if room > 40.0 {
        for (text, font, color, top) in [(tr("Up next"), FontId::proportional(11.5), glass::of(true).weak, -17.0), (next.video.title.as_str(), glass::semibold(13.0), Color32::WHITE, -2.0)] {
            let galley = text_in(ui, text.to_owned(), font, color, room, 1);
            ui.painter().galley(pos2(left, y + top), galley, color);
        }
    }
    for (act, icon, x, tip) in [(Act::Next, icon::PLAY, 58.0, "Play now (Enter)"), (Act::Stay, icon::CLOSE, 24.0, "Cancel (Esc)")] {
        if tool(ui, Rect::from_center_size(pos2(card.right() - x, y), vec2(34.0, 34.0)), icon, tip, tip, false).clicked() {
            acts.push(act);
        }
    }
}

/// `text` cut off after `rows` lines `w` wide.
fn text_in(ui: &Ui, text: String, font: FontId, color: Color32, w: f32, rows: usize) -> Arc<egui::Galley> {
    let mut job = LayoutJob::simple(text, font, color, w);
    (job.wrap.max_rows, job.wrap.break_anywhere) = (rows, rows == 1);
    ui.painter().layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_to_the_next_unless_something_else_happens() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let v = |id: &str| Video { id: id.into(), ..Default::default() };
        let (t, sec) = (Instant::now(), Duration::from_secs(1));
        let start = |app: &mut App| {
            app.pages.truncate(1);
            (app.now, app.upcoming, app.settings.autoplay, app.settings.next_delay) = (Some(Now::new(v("a"))), None, true, 10);
            app.queue = [v("b")].into();
            app.over(t);
            app.count_down(true, t + 9 * sec);
            assert!(app.countdown.is_some() && app.upcoming.is_none());
        };
        start(&mut app);
        let c = app.countdown.clone().unwrap();
        let next = |at| Next { video: v("b"), left: c.left(at).as_secs_f32(), total: 10.0 };
        assert_eq!([t, t + sec / 2, t + 9 * sec, t + 11 * sec].map(|at| next(at).secs()), [10.0, 10.0, 1.0, 0.0]);
        assert!((next(t + 5 * sec).part() - 0.5).abs() < 0.01);
        // Its time is up.
        app.count_down(true, t + 10 * sec);
        assert_eq!((app.upcoming.as_ref().map(|v| v.id.as_str()), app.queue.len()), (Some("b"), 0));
        assert!(app.countdown.is_none());

        type Ends = (&'static str, fn(&mut App));
        let ends: [Ends; 5] = [
            ("nothing left", |a| a.queue.clear()),
            ("another opened", |a| a.pages.push(Page::Watch(Video { id: "x".into(), ..Default::default() }))),
            ("another on its way", |a| a.upcoming = Some(Default::default())),
            ("closed", |a| a.now = None),
            ("next pressed", |a| a.next_video()),
        ];
        for (why, act) in ends {
            start(&mut app);
            act(&mut app);
            app.count_down(true, t + 9 * sec);
            assert!(app.countdown.is_none(), "{why}");
        }
        // Wound back.
        start(&mut app);
        app.count_down(false, t + 10 * sec);
        assert!(app.countdown.is_none() && app.upcoming.is_none() && app.queue.len() == 1);
        // Off: at once. And what is queued goes on without autoplay.
        (app.settings.next_delay, app.settings.autoplay) = (0, false);
        app.over(t);
        assert!(app.countdown.is_none() && app.upcoming.is_some());
        start(&mut app);
        app.settings.autoplay = false;
        app.count_down(true, t + 9 * sec);
        assert!(app.countdown.is_some());
    }
}
