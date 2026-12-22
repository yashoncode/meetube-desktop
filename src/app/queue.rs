//! What plays after and before the video playing, and where each video was left.

use super::*;

const LEFT_MAX: usize = 500;

/// Where a video was left, and its length, in seconds.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Left {
    id: String,
    at: f32,
    dur: f32,
}

impl App {
    /// To play right after this video.
    pub(super) fn queue_next(&mut self, v: Video) {
        self.enqueue(v, true);
    }

    /// To play after everything already queued.
    pub(super) fn queue_add(&mut self, v: Video) {
        self.enqueue(v, false);
    }

    fn enqueue(&mut self, v: Video, first: bool) {
        // With nothing playing there is nothing to wait for: it starts in the mini player.
        if self.now.is_none() && self.upcoming.is_none() && !matches!(self.page(), Page::Watch(_)) {
            self.go_on(v);
            return;
        }
        self.queue.retain(|q| q.id != v.id);
        if first { self.queue.push_front(v) } else { self.queue.push_back(v) }
        self.say(if first { "Plays next" } else { "Added to queue" });
    }

    /// What Next plays: the queue's first, else the first related video.
    pub(super) fn after(&self) -> Option<&Video> {
        // The page's own when it can't play: `now` is still the one before it.
        let id = match self.pages.last() {
            Some(Page::Watch(v)) => &v.id,
            _ => &self.now.as_ref()?.video.id,
        };
        self.queue.front().or_else(|| self.watches.get(id)?.as_ref().ok()?.related.first())
    }

    pub(super) fn next_video(&mut self) {
        self.countdown = None;
        if matches!(self.pages.last(), Some(Page::Short(_))) {
            return self.short_step(1);
        }
        if let Some(next) = self.after().cloned() {
            self.queue.pop_front();
            self.go_on(next);
            // `pump` starts it, and minimised nothing else would wake it.
            self.ctx.request_repaint();
        }
    }

    /// Back to the video before; Next then returns to this one.
    pub(super) fn prev_video(&mut self) {
        if matches!(self.pages.last(), Some(Page::Short(_))) {
            return self.short_step(-1);
        }
        if let (Some(Page::Watch(v)), Some(now)) = (self.pages.last(), &self.now)
            && v.id != now.video.id
            && matches!(self.streams.get(&v.id), Some((_, Err(_))))
        {
            // From one that can't play: the one before it is only paused.
            let back = now.video.clone();
            self.go_on(back);
            self.toggle_play();
            return;
        }
        let (Some(v), Some(now)) = (self.before.last().cloned(), &self.now) else { return };
        if self.queue.front().is_none_or(|q| q.id != now.video.id) {
            self.queue.push_front(now.video.clone());
        }
        self.go_on(v);
    }

    /// `next` takes over from `old`, which Previous goes back to.
    pub(super) fn passed(&mut self, old: Video, next: &str) {
        if self.before.last().is_some_and(|b| b.id == next) {
            self.before.pop();
        } else {
            self.before.push(old);
            if self.before.len() > 50 {
                self.before.remove(0);
            }
        }
    }

    fn left(&self, id: &str) -> Option<&Left> {
        self.left.iter().find(|l| l.id == id)
    }

    /// How much of a video was watched, 0 to 1; none if it never was.
    #[allow(dead_code)] // For the cards' progress line.
    pub(super) fn progress(&self, id: &str) -> Option<f32> {
        self.left(id).map(|l| (l.at / l.dur).clamp(0.0, 1.0))
    }

    /// Where to go on from: the start for one barely begun or all but finished.
    pub(super) fn resume_at(&self, id: &str) -> f64 {
        self.left(id).filter(|l| l.at > 5.0 && l.at < l.dur - 10.0 && l.at < l.dur * 0.97).map_or(0.0, |l| l.at as f64)
    }
}

/// Notes where the video playing is, the newest first.
pub(super) fn note(left: &mut Vec<Left>, id: &str, at: f64, dur: f64) {
    if dur <= 0.0 {
        return;
    }
    if left.first().is_none_or(|l| l.id != id) {
        left.retain(|l| l.id != id);
        left.insert(0, Left { id: id.to_owned(), at: 0.0, dur: 1.0 });
        left.truncate(LEFT_MAX);
    }
    (left[0].at, left[0].dur) = (at as f32, dur as f32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_plays_before_related_and_previous_goes_back() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let v = |id: &str| Video { id: id.into(), ..Default::default() };
        // As `play` does when the streams are here.
        let play = |app: &mut App| {
            let v = app.upcoming.take().unwrap();
            if let Some(n) = app.now.take() {
                app.passed(n.video, &v.id);
            }
            app.watches.insert(v.id.clone(), Ok(Watch { related: vec![Video { id: "related".into(), ..Default::default() }], ..Default::default() }));
            app.now = Some(Now::new(v));
        };
        let id = |app: &App| app.now.as_ref().unwrap().video.id.clone();
        app.pages.truncate(1);
        app.queue_add(v("a"));
        assert!(app.queue.is_empty());
        play(&mut app);
        app.queue_add(v("c"));
        app.queue_next(v("b"));
        app.queue_add(v("c"));
        for want in ["b", "c", "related"] {
            app.next_video();
            play(&mut app);
            assert_eq!(id(&app), want);
        }
        app.prev_video();
        app.prev_video(); // pressed again before it plays
        play(&mut app);
        assert_eq!((id(&app).as_str(), app.queue.len()), ("c", 1));
        app.prev_video();
        play(&mut app);
        assert_eq!(id(&app), "b");
        for want in ["c", "related"] {
            app.next_video();
            play(&mut app);
            assert_eq!(id(&app), want);
        }
        assert!(app.queue.is_empty());
    }

    #[test]
    fn a_video_goes_on_from_where_it_was_left() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        for (id, at) in [("a", 50.0), ("b", 2.0), ("c", 99.0), ("a", 60.0)] {
            note(&mut app.left, id, at, 100.0);
        }
        note(&mut app.left, "live", 9.0, 0.0);
        assert_eq!(app.left.len(), 3);
        assert_eq!((app.progress("a"), app.progress("x")), (Some(0.6), None));
        assert_eq!(["a", "b", "c", "x"].map(|id| app.resume_at(id)), [60.0, 0.0, 0.0, 0.0]);
        for i in 0..600 {
            note(&mut app.left, &i.to_string(), 1.0, 9.0);
        }
        assert_eq!(app.left.len(), LEFT_MAX);
    }
}
