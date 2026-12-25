//! Signing in and what an account adds: its button, its feeds, and what it likes and follows.

use super::*;

/// Where there is a sign-in window.
pub(super) const CAN_SIGN_IN: bool = cfg!(windows);

/// The account's own lists, as the rail has them: the icon, the same filled, the page's name, and what
/// YouTube calls it.
pub(super) const FEEDS: [(Icon, Icon, &str, &str); 4] = [
    (icon::SUBS, icon::SUBS_FILL, "Subscriptions", "FEsubscriptions"),
    (icon::BOOKMARK, icon::BOOKMARK_FILL, "Watch later", WATCH_LATER),
    (icon::LIKE, icon::LIKE_FILL, "Liked videos", "VLLL"),
    (icon::HISTORY, icon::HISTORY, "History", "FEhistory"),
];
const WATCH_LATER: &str = "VLWL";

impl App {
    pub(super) fn signed_in(&self) -> bool {
        self.yt.session.signed_in()
    }

    /// Opens Google's page in its own window, once.
    pub(super) fn sign_in(&mut self) {
        #[cfg(windows)]
        if !std::mem::replace(&mut self.signing_in, true) {
            self.spawn(async {
                Msg::SignedIn(tokio::task::spawn_blocking(crate::signin::ask).await.map_err(Into::into).flatten())
            });
        }
    }

    pub(super) fn signed_in_with(&mut self, cookies: anyhow::Result<Option<String>>) {
        self.signing_in = false;
        match cookies {
            Ok(Some(c)) if self.yt.session.sign_in(&c) => {
                self.account_changed();
                self.load_account();
            }
            Ok(None) => {}
            Ok(_) => self.say("YouTube gave no session. Try again."),
            Err(e) => self.say(format!("{e:#}")),
        }
    }

    pub(super) fn sign_out(&mut self) {
        self.yt.session.sign_out();
        self.account_changed();
    }

    /// What was fetched was for somebody else.
    fn account_changed(&mut self) {
        self.account = None;
        self.topics.clear();
        self.watches.clear();
        self.fetching.retain(|f| !f.starts_with('w'));
        self.later.clear();
        // Its comments say what the account may do with them.
        self.panel = Default::default();
        self.chip = if self.signed_in() || !self.history.is_empty() { FOR_YOU } else { TOPICS[0] }.to_owned();
        self.list_page = None;
        (self.list, self.kept) = Default::default();
        self.forget_shorts();
        self.pages.retain(|p| !matches!(p, Page::Feed(..)));
    }

    /// Who it is, and their Watch later.
    pub(super) fn load_account(&self) {
        let yt = self.yt.clone();
        self.spawn(async move { Msg::Account(yt.account().await) });
        let yt = self.yt.clone();
        self.spawn(async move { Msg::Later(yt.feed(WATCH_LATER).await.map(|p| p.items).unwrap_or_default()) });
    }

    /// Notices a session that YouTube ended.
    pub(super) fn follow_session(&mut self) {
        if self.account.is_some() && !self.signed_in() {
            self.session_over();
        }
    }

    pub(super) fn session_over(&mut self) {
        self.yt.session.rest();
        self.account_changed();
        self.say("YouTube ended the session. Sign in again.");
    }

    /// Watch later: the account's (its first page), or the one kept here.
    pub(super) fn saved(&self) -> &[Video] {
        if self.signed_in() { &self.later } else { &self.saved }
    }

    /// Onto Watch later, or off it.
    pub(super) fn toggle_saved(&mut self, v: &Video) {
        let signed_in = self.signed_in();
        let list = if signed_in { &mut self.later } else { &mut self.saved };
        let n = list.len();
        list.retain(|s| s.id != v.id);
        let on = list.len() == n;
        if on {
            list.insert(0, v.clone());
        }
        if signed_in {
            let (yt, id) = (self.yt.clone(), v.id.clone());
            self.change(v.id.clone(), async move { yt.watch_later(&id, on).await });
        }
    }

    /// What stands at the video's Like and Dislike: how many there are, or their names where that
    /// isn't known. YouTube counts the likes, unless the uploader hides them.
    pub(super) fn votes(&self, id: &str) -> [String; 2] {
        let theirs = self.votes.get(id).filter(|v| v.0 > 0);
        let likes = self.watches.get(id).and_then(|w| w.as_ref().ok()).and_then(|w| w.likes).or(theirs.map(|v| v.0));
        [likes.map_or_else(|| tr("Like").to_owned(), short), theirs.map_or_else(|| tr("Dislike").to_owned(), |v| short(v.1))]
    }

    /// Likes the video on the watch page (`up`) or dislikes it; again, neither.
    pub(super) fn rate(&mut self, id: &str, up: bool) {
        if !self.signed_in() {
            return self.sign_in();
        }
        let Some(Ok(w)) = self.watches.get_mut(id) else { return };
        w.liked = if w.liked == Some(up) { None } else { Some(up) };
        let (yt, liked, video) = (self.yt.clone(), w.liked, id.to_owned());
        self.change(id.to_owned(), async move { yt.rate(&video, liked).await });
    }

    /// Subscribes to the channel of the video on the watch page, or no longer.
    pub(super) fn subscribe(&mut self, id: &str) {
        if !self.signed_in() {
            return self.sign_in();
        }
        let Some(Ok(w)) = self.watches.get_mut(id) else { return };
        w.subscribed = !w.subscribed;
        let (on, to) = (w.subscribed, w.channel_id.clone());
        // The channel's other videos say the same.
        for w in self.watches.values_mut().flatten().filter(|w| w.channel_id == to) {
            w.subscribed = on;
        }
        let yt = self.yt.clone();
        self.change(id.to_owned(), async move { yt.subscribe(&to, on).await });
    }

    /// Shown as done at once; when YouTube doesn't do it, `video` is asked about again.
    fn change(&self, video: String, does: impl Future<Output = anyhow::Result<()>> + Send + 'static) {
        self.spawn(async move { Msg::Changed(video, does.await) });
    }

    pub(super) fn changed(&mut self, video: &str, done: anyhow::Result<()>) {
        if let Err(e) = done {
            self.say(trf!("That didn't reach YouTube: {}", tr(&format!("{:#}", e))));
            self.watches.remove(video);
            if self.signed_in() {
                self.load_account();
            }
        }
    }

    /// The account's picture and its menu, or Sign in, at the right end of `rect`. What is left of it.
    pub(super) fn account_button(&mut self, ui: &mut Ui, rect: Rect) -> Rect {
        if !CAN_SIGN_IN {
            return rect;
        }
        let g = Glass::of(ui);
        let mut child = ui.new_child(UiBuilder::new().id_salt("account").max_rect(rect).layout(Layout::right_to_left(Align::Center)));
        if !self.signed_in() {
            let r = g.tonal(&mut child, None, if self.signing_in { "Signing in…" } else { "Sign in" });
            if r.clicked() {
                self.sign_in();
            }
            return rect.with_max_x(r.rect.left() - GAP);
        }
        let (dot, resp) = child.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
        let name = self.account.as_ref().map_or("Your account", |a| a.name.as_str());
        let resp = named(resp, name).on_hover_text(name);
        g.state(ui.painter(), dot, 22.0, g.text, &resp);
        match &self.account {
            Some(a) => avatar(ui, &a.avatar, &a.name, dot.center(), 32.0),
            None => drop(ui.painter().circle_filled(dot.center(), 16.0, g.surf)),
        }
        // It turns only under the pointer: turning always would draw the whole window all the time.
        let id = resp.id.with("ring");
        let mut turn = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        if resp.hovered() && !glass::tune().still {
            turn = (turn + ui.input(|i| i.stable_dt.min(0.05)) / 2.5).fract();
            ui.data_mut(|d| d.insert_temp(id, turn));
            ui.ctx().request_repaint();
        }
        let lit = ui.ctx().animate_bool(id, resp.hovered());
        ui.painter().add(typing::ring(dot.center(), turn, lit));
        let mut out = false;
        egui::Popup::menu(&resp).show(|ui| {
            if let Some(a) = &self.account {
                ui.label(RichText::new(&a.name).font(glass::semibold(15.0)).color(g.text));
                if !a.handle.is_empty() {
                    ui.label(RichText::new(&a.handle).color(g.weak).size(13.0));
                }
                ui.separator();
            }
            if ui.button(tr("Manage on youtube.com")).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://www.youtube.com/account"));
            }
            out = ui.button(tr("Sign out")).clicked();
        });
        if out {
            self.sign_out();
        }
        rect.with_max_x(dot.left() - GAP)
    }

    /// Says `text` at the bottom of the window for a few seconds.
    pub(super) fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), self.ctx.input(|i| i.time)));
    }

    pub(super) fn check_update(&mut self, asked: bool) {
        self.updating = asked;
        let http = self.yt.http.clone();
        self.spawn(async move { Msg::Update(crate::update::check(&http).await, asked) });
    }

    pub(super) fn found_update(&mut self, found: anyhow::Result<Option<Update>>, asked: bool) {
        self.updating = false;
        match found {
            Ok(Some(u)) => {
                self.say(trf!("MeeTube {} is out. Update in Settings.", u.version));
                self.update = Some(u);
            }
            Ok(None) if asked => self.say("This is the newest version."),
            Ok(None) => {}
            Err(e) if asked => self.say(trf!("Couldn't look for updates: {}", tr(&format!("{:#}", e)))),
            Err(e) => log::warn!("updates: {e:#}"),
        }
    }

    pub(super) fn install_update(&mut self, setup: anyhow::Result<std::path::PathBuf>) {
        match setup.and_then(|f| Ok(crate::update::install(&f)?)) {
            // Its installer opens the new one.
            Ok(()) => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => {
                self.updating = false;
                self.say(trf!("The update didn't work: {}", tr(&format!("{:#}", e))));
            }
        }
    }

    /// The version in Settings: looks for a newer one, or gets it.
    pub(super) fn update_button(&mut self, ui: &mut Ui, g: &Glass) {
        ui.add_enabled_ui(!self.updating, |ui| match &self.update {
            Some(u) if self.updating => drop(g.tonal(ui, None, &trf!("Downloading {}…", u.version))),
            Some(u) => {
                if g.main(ui, &trf!("Update to {}", u.version)).clicked() {
                    if !u.installs() {
                        return ui.ctx().open_url(egui::OpenUrl::new_tab(crate::update::PAGE));
                    }
                    let (u, http) = (u.clone(), self.yt.http.clone());
                    self.updating = true;
                    self.spawn(async move { Msg::Installer(u.download(&http).await) });
                }
            }
            None => {
                if g.tonal(ui, None, if self.updating { "Looking…" } else { "Check for updates" }).clicked() {
                    self.check_update(true);
                }
            }
        });
    }

    pub(super) fn show_notice(&mut self, ctx: &egui::Context) {
        const SHOWN: f64 = 5.0;
        let Some((text, at)) = &self.notice else { return };
        let left = SHOWN - (ctx.input(|i| i.time) - at);
        if left <= 0.0 {
            self.notice = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_secs_f64(left));
        egui::Area::new(egui::Id::unique("notice")).order(egui::Order::Tooltip).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0)).interactable(false).show(ctx, |ui| {
            let g = Glass::of(ui);
            let text = ui.painter().layout(tr(text).to_owned(), glass::semibold(14.0), g.base, 480.0);
            let (rect, _) = ui.allocate_exact_size(text.size() + vec2(36.0, 22.0), Sense::hover());
            ui.painter().rect_filled(rect, 20.0, g.text);
            ui.painter().galley(rect.min + vec2(18.0, 11.0), text, g.base);
        });
    }
}
