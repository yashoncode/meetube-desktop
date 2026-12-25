//! Comments as theater view has them, wide, under the description: sorted, filtered, and
//! written, answered and liked as the account.

use super::*;

/// What the box for a comment on the video itself goes by, among the ids of comments answered.
const NEW: &str = "";
/// A comment only shown until YouTube has it.
const LOCAL: &str = "local-";
const FILTERS: [&str; 4] = ["All", "By the creator", "Hearted by the creator", "With replies"];
/// How many pages a filter goes through by itself.
const PAGES: u8 = 3;
const PICTURE: f32 = 40.0;
/// From a picture to the text beside it.
const BESIDE: f32 = 16.0;

#[derive(Default)]
pub(super) struct Wide {
    /// What YouTube takes to add a comment.
    pub(super) create: Option<String>,
    /// What is being written, by the comment it answers.
    pub(super) drafts: HashMap<String, String>,
    filter: usize,
    find: String,
    filtering: bool,
    /// The pages it may still load by itself.
    pages: u8,
    /// How many were written here.
    written: usize,
    report: Option<Report>,
}

/// The form open to report a comment, once it is here, and the reason picked.
struct Report {
    id: String,
    form: Option<yt_watch::Form>,
    picked: Option<usize>,
}

pub(in crate::app) struct Rated {
    id: String,
    was: Option<bool>,
    now: Option<bool>,
    done: anyhow::Result<()>,
}

pub(in crate::app) struct Written {
    /// The box it was written in, the comment it stands under, and its id until now.
    draft: String,
    parent: Option<String>,
    local: String,
    text: String,
    done: anyhow::Result<Option<Box<Comment>>>,
}

impl Got {
    /// What to say when YouTube didn't take it, or took a report.
    pub(in crate::app) fn news(&self) -> Option<String> {
        if let Got::Reported(Ok(said)) = self {
            return Some(said.clone());
        }
        if let Got::Form(_, Err(e)) | Got::Reported(Err(e)) = self {
            return Some(trf!("The comment couldn't be reported: {}", tr(&format!("{:#}", e))));
        }
        let (Got::Rated(Rated { done: Err(e), .. }) | Got::Written(Written { done: Err(e), .. })) = self else { return None };
        Some(trf!("That didn't reach YouTube: {}", tr(&format!("{:#}", e))))
    }
}

impl Panel {
    fn comment_mut(&mut self, id: &str) -> Option<&mut Comment> {
        self.comments.items.iter_mut().chain(self.replies.values_mut().flat_map(|t| &mut t.items)).find(|c| c.id == id)
    }

    pub(super) fn rated(&mut self, r: Rated) {
        if r.done.is_err()
            && let Some(c) = self.comment_mut(&r.id).filter(|c| c.liked == r.now)
        {
            c.liked = r.was;
        }
    }

    /// No form: YouTube gave none.
    pub(super) fn form(&mut self, id: &str, form: Option<yt_watch::Form>) {
        let Some(r) = self.wide.report.as_mut().filter(|r| r.id == id) else { return };
        match form {
            Some(f) => r.form = Some(f),
            None => self.wide.report = None,
        }
    }

    pub(super) fn written(&mut self, w: Written) {
        let t = match &w.parent {
            Some(id) => self.replies.get_mut(id),
            None => Some(&mut self.comments),
        };
        // Gone when the other sort was picked meanwhile.
        if let Some((t, i)) = t.and_then(|t| t.items.iter().position(|c| c.id == w.local).map(|i| (t, i))) {
            match &w.done {
                Ok(None) => {}
                // YouTube's own copy came with a page meanwhile.
                Ok(Some(c)) if t.items.iter().any(|x| x.id == c.id) => drop(t.items.remove(i)),
                Ok(Some(c)) => t.items[i] = (**c).clone(),
                Err(_) => drop(t.items.remove(i)),
            }
        }
        if w.done.is_err() {
            if let Some(c) = w.parent.and_then(|id| self.comment_mut(&id)) {
                c.reply_count = add(&c.reply_count, -1);
            }
            self.wide.drafts.entry(w.draft).or_insert(w.text);
        }
    }
}

/// `count` and `by` more, unless it is one like "1.2K".
fn add(count: &str, by: i64) -> String {
    if count.is_empty() { Ok(0) } else { count.parse::<i64>() }.map_or_else(|_| count.to_owned(), |n| (n + by).to_string())
}

/// Whether `c` is one of `FILTERS[filter]` with `find` (in small letters) in it.
fn passes(c: &Comment, filter: usize, find: &str) -> bool {
    let kind = match filter {
        1 => c.creator,
        2 => !c.heart.is_empty(),
        3 => c.replies.is_some(),
        _ => true,
    };
    kind && (find.is_empty() || c.text.text.to_lowercase().contains(find) || c.author.to_lowercase().contains(find))
}

fn draft_id(of: &str) -> egui::Id {
    egui::Id::unique(("comment draft", of))
}

impl App {
    pub(super) fn rate_comment(&mut self, id: &str, up: bool) {
        if !self.signed_in() {
            return self.sign_in();
        }
        let Some(c) = self.panel.comment_mut(id) else { return };
        let (was, undo) = (c.liked, c.liked == Some(up));
        let Some(action) = c.acts[if up { 0 } else { 2 } + usize::from(undo)].clone() else {
            return self.say("YouTube doesn't take that for this comment.");
        };
        c.liked = if undo { None } else { Some(up) };
        let (yt, now, video, id) = (self.yt.clone(), c.liked, self.panel.id.clone(), id.to_owned());
        self.spawn(async move {
            let done = yt.act_on_comment(&action).await;
            Msg::Panel(video, Got::Rated(Rated { id, was, now, done }))
        });
    }

    pub(super) fn report_comment(&mut self, id: String) {
        if !self.signed_in() {
            return self.sign_in();
        }
        let Some(params) = self.panel.comment_mut(&id).and_then(|c| c.report.clone()) else { return };
        self.panel.wide.report = Some(Report { id: id.clone(), form: None, picked: None });
        let (yt, video) = (self.yt.clone(), self.panel.id.clone());
        self.spawn(async move { Msg::Panel(video, Got::Form(id, yt.report_form(&params).await)) });
    }

    /// YouTube's reasons to report a comment, over the page.
    pub(super) fn report_form(&mut self, ui: &mut Ui) {
        let Some(r) = &mut self.panel.wide.report else { return };
        let g = Glass::of(ui);
        let (mut send, mut close) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("report")).frame(egui::Frame::popup(ui.style()).inner_margin(24)).show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(tr("Report comment")).font(glass::bold(18.0)));
            ui.add_space(8.0);
            let Some(f) = &r.form else {
                ui.vertical_centered(|ui| crate::loader::show(ui, 40.0));
                return;
            };
            if !f.note.is_empty() {
                ui.weak(&f.note);
                ui.add_space(4.0);
            }
            egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 260.0).max(120.0)).show(ui, |ui| {
                for (i, reason) in f.reasons.iter().enumerate() {
                    ui.radio_value(&mut r.picked, Some(i), &reason.text);
                }
            });
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 44.0), Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                send = ui.add_enabled_ui(r.picked.is_some(), |ui| g.main(ui, "Report")).inner.clicked();
                close = g.tonal(ui, None, "Cancel").clicked();
            });
        });
        if !(send || close || modal.should_close()) {
            return;
        }
        if let Some(Report { form: Some(form), picked: Some(picked), .. }) = self.panel.wide.report.take().filter(|_| send) {
            let (yt, video) = (self.yt.clone(), self.panel.id.clone());
            self.spawn(async move { Msg::Panel(video, Got::Reported(yt.report(&form, picked).await)) });
        }
    }

    /// Opens the box to answer the comment `of`, beginning with `start`.
    pub(super) fn write(&mut self, of: String, start: String) {
        if !self.signed_in() {
            return self.sign_in();
        }
        self.ctx.memory_mut(|m| m.request_focus(draft_id(&of)));
        self.panel.wide.drafts.entry(of).or_insert(start);
    }

    pub(super) fn send_comment(&mut self, of: &str) {
        let p = &mut self.panel;
        let token = if of == NEW { p.wide.create.clone() } else { find_comment(p, of).and_then(|c| c.reply.clone()) };
        // Taken out of its box at once: a second click finds nothing to send.
        let (Some(token), Some(text)) = (token, p.wide.drafts.remove(of)) else { return };
        let text = text.trim().to_owned();
        // Replies to a reply stand in the same list.
        let parent = (of != NEW).then(|| p.replies.iter().find(|(_, t)| t.items.iter().any(|c| c.id == of)).map_or(of, |(id, _)| id).to_owned());
        p.wide.written += 1;
        let local = format!("{LOCAL}{}", p.wide.written);
        let me = self.account.as_ref();
        let shown = Comment {
            id: local.clone(),
            author: me.map_or("You", |a| if a.handle.is_empty() { &a.name } else { &a.handle }).to_owned(),
            avatar: me.map(|a| a.avatar.clone()).unwrap_or_default(),
            text: Rich { text: text.clone(), links: Vec::new() },
            time: "Just now".to_owned(),
            ..Default::default()
        };
        if let Some(id) = &parent {
            let p = &mut self.panel;
            p.replies_open.insert(id.clone());
            if let Some(c) = p.comment_mut(id) {
                c.reply_count = add(&c.reply_count, 1);
            }
            if !p.replies.contains_key(id) {
                let cont = find_comment(p, id).and_then(|c| c.replies.clone());
                p.replies.insert(id.clone(), Thread { cont, ..Default::default() });
                self.load_comments(Some(id.clone()));
            }
        }
        let p = &mut self.panel;
        parent.as_ref().and_then(|id| p.replies.get_mut(id)).unwrap_or(&mut p.comments).items.insert(0, shown);
        let (yt, video, draft) = (self.yt.clone(), p.id.clone(), of.to_owned());
        self.spawn(async move {
            let done = yt.write_comment(&video, &token, parent.is_some(), &text).await.map(|c| c.map(Box::new));
            Msg::Panel(video, Got::Written(Written { draft, parent, local, text, done }))
        });
    }

    /// `endless`: they page on by themselves; not where something stands below them.
    pub(super) fn wide_comments(&mut self, ui: &mut Ui, video: &Video, endless: bool) {
        if !matches!(self.watches.get(&video.id), Some(Ok(w)) if w.comments.is_some()) {
            return;
        }
        let g = Glass::of(ui);
        self.report_form(ui);
        // Asked for a little before they are in sight.
        if ui.cursor().top() < ui.clip_rect().bottom() + 400.0 {
            self.first_comments(video);
        }
        let signed_in = self.signed_in();
        let mut acts = Vec::new();
        let sort = self.comments_head(ui, &g);
        ui.add_space(12.0);
        let mut drafts = std::mem::take(&mut self.panel.wide.drafts);
        // Signed in, there is no box where YouTube takes no comments.
        if account::CAN_SIGN_IN && (!signed_in || self.panel.wide.create.is_some()) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = BESIDE;
                let at = ui.allocate_exact_size(vec2(PICTURE, PICTURE), Sense::hover()).0.center();
                match &self.account {
                    Some(a) => avatar(ui, &a.avatar, &a.name, at, PICTURE),
                    None => {
                        ui.painter().circle_filled(at, PICTURE / 2.0, g.surf);
                        ui.painter().circle_filled(at - vec2(0.0, 5.0), 5.5, g.weak);
                        ui.painter().add(egui::epaint::EllipseShape::filled(at + vec2(0.0, 9.0), vec2(10.0, 6.0), g.weak));
                    }
                }
                ui.vertical(|ui| match drafts.get_mut(NEW) {
                    Some(text) => write_box(ui, NEW, text, "Comment", &mut acts),
                    None => {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), PICTURE), Sense::click());
                        let ink = if resp.hovered() || resp.has_focus() { g.text } else { g.weak };
                        ui.painter().text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, tr("Add a comment…"), FontId::proportional(14.0), ink);
                        ui.painter().hline(rect.x_range(), rect.bottom() - 2.0, egui::Stroke::new(1.0, if ink == g.text { g.text } else { g.hov }));
                        let resp = named(resp, "Add a comment").on_hover_cursor(CursorIcon::Text);
                        if if signed_in { resp } else { resp.on_hover_text(tr("Sign in to comment")) }.clicked() {
                            acts.push(Act::Write(NEW.to_owned(), String::new()));
                        }
                    }
                });
            });
            ui.add_space(12.0);
        }
        let w = &mut self.panel.wide;
        if let Some(i) = g.track(ui, &FILTERS, w.filter) {
            (w.filter, w.pages) = (i, PAGES);
        }
        ui.add_space(12.0);
        let find = w.find.trim().to_lowercase();
        let filtering = w.filter != 0 || !find.is_empty();
        if std::mem::replace(&mut w.filtering, filtering) != filtering {
            w.pages = if filtering { PAGES } else { 0 };
        }
        let p = &self.panel;
        let mut rows = Rows { panel: p, video: &video.id, signed_in, drafts: &mut drafts, acts: &mut acts };
        let mut none = true;
        for c in p.comments.items.iter().filter(|c| c.id.starts_with(LOCAL) || passes(c, p.wide.filter, &find)) {
            none = false;
            lazily(ui, &c.id, |ui| rows.comment(ui, c, PICTURE));
        }
        let t = &p.comments;
        let (more, mut pages) = (t.cont.is_some() && !t.loading, p.wide.pages);
        if none && filtering && !t.loading && (!more || pages == 0) {
            ui.weak(tr(if more { "None among the comments loaded so far." } else { "No comments like that." }));
            ui.add_space(8.0);
        }
        if let Some(e) = &t.error {
            if failed(ui, e) {
                acts.push(Act::Load(None));
            }
        } else if t.loading || more && (pages > 0 || endless && !filtering) {
            let r = ui.vertical(|ui| (0..if t.items.is_empty() { 6 } else { 2 }).for_each(|_| comment_bones(ui, PICTURE))).response;
            if more && nearly(ui, r.rect, if filtering { 0.0 } else { AHEAD }) {
                pages = pages.saturating_sub(1);
                acts.push(Act::Load(None));
            }
        } else if more {
            if g.tonal(ui, None, "Load more comments").clicked() {
                pages = if filtering { PAGES } else { 1 };
            }
        } else if t.items.is_empty() && !p.sorts.iter().all(Option::is_none) {
            ui.weak(tr("No comments yet."));
        }
        (self.panel.wide.pages, self.panel.wide.drafts) = (pages, drafts);
        if let Some(newest) = sort {
            return self.sort_comments(newest);
        }
        self.comment_acts(acts);
    }

    /// How many there are, Sort by, and the field that searches them. The order picked, if it changes.
    fn comments_head(&mut self, ui: &mut Ui, g: &Glass) -> Option<bool> {
        let p = &mut self.panel;
        let mut sort = None;
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.label(RichText::new(trf!("{} Comments", p.count).trim_start()).font(glass::bold(20.0)).color(g.text));
            if p.sorts[1].is_some() {
                let resp = word(ui, g, Some((icon::SORT, true)), "Sort by");
                egui::Popup::menu(&resp).width(340.0).show(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (newest, name, what) in [(false, "Top", "Show featured comments"), (true, "Newest", "Show recent comments, including potential spam")] {
                        let on = p.newest == newest;
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(340.0), 60.0), Sense::click());
                        if on {
                            ui.painter().rect_filled(rect, 8.0, g.hov);
                        }
                        g.state(ui.painter(), rect, 8.0, g.text, &resp);
                        ui.painter().text(rect.min + vec2(14.0, 11.0), Align2::LEFT_TOP, tr(name), glass::semibold(14.0), g.text);
                        ui.painter().text(rect.min + vec2(14.0, 32.0), Align2::LEFT_TOP, tr(what), FontId::proportional(12.5), g.weak);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, tr(name)));
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            ui.close();
                            sort = (!on).then_some(newest);
                        }
                    }
                });
            }
            let w = ui.available_width().min(260.0);
            ui.add_space(ui.available_width() - w);
            let (field, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
            ui.painter().rect_filled(field, 18.0, g.surf);
            paint_icon(ui, icon::SEARCH, pos2(field.left() + 18.0, field.center().y), 16.0, g.weak);
            let edit = Rect::from_min_max(pos2(field.left() + 34.0, field.top() + 4.0), field.max - vec2(12.0, 4.0));
            ui.put(edit, egui::TextEdit::singleline(&mut p.wide.find).hint_text(tr("Search comments")).frame(egui::Frame::NONE).align(Align2::LEFT_CENTER));
        });
        sort
    }
}

/// A word to press on a pill that shows under the pointer, with an icon before it (true) or after.
fn word(ui: &mut Ui, g: &Glass, with: Option<(Icon, bool)>, label: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(tr(label).to_owned(), glass::semibold(14.0), g.text);
    let extra = if with.is_some() { 28.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + extra + 24.0, 36.0), Sense::click());
    g.state(ui.painter(), rect, 18.0, g.text, &resp);
    let before = if with.is_some_and(|w| w.1) { extra } else { 0.0 };
    if let Some((icon, first)) = with {
        paint_icon(ui, icon, pos2(if first { rect.left() + 22.0 } else { rect.right() - 22.0 }, rect.center().y), 20.0, g.text);
    }
    ui.painter().galley(pos2(rect.left() + 12.0 + before, rect.center().y - galley.size().y / 2.0), galley, g.text);
    named(resp, label)
}

/// A row of buttons begun `by` to the left: the first's icon or word, not its round, is in line with the text.
fn outdent<R>(ui: &mut Ui, by: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (mut row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    row.min.x -= by;
    add(&mut ui.new_child(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center))))
}

/// A box that grows with `text`, and its buttons.
fn write_box(ui: &mut Ui, of: &str, text: &mut String, send: &str, acts: &mut Vec<Act>) {
    let g = Glass::of(ui);
    ui.spacing_mut().item_spacing.y = 8.0;
    let edit = egui::TextEdit::multiline(text).id(draft_id(of)).desired_rows(1).desired_width(f32::INFINITY).hint_text(tr(if of == NEW { "Add a comment…" } else { "Add a reply…" })).frame(egui::Frame::NONE).margin(vec2(0.0, 11.0));
    let r = ui.add(edit).rect;
    ui.painter().hline(r.x_range(), r.bottom(), egui::Stroke::new(1.5, g.text));
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 44.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if ui.add_enabled_ui(!text.trim().is_empty(), |ui| g.main(ui, send)).inner.clicked() {
            acts.push(Act::Send(of.to_owned()));
        }
        if g.tonal(ui, None, "Cancel").clicked() {
            acts.push(Act::Unwrite(of.to_owned()));
        }
    });
}

/// What the rows need.
pub(super) struct Rows<'a> {
    pub(super) panel: &'a Panel,
    pub(super) video: &'a str,
    pub(super) signed_in: bool,
    pub(super) drafts: &'a mut HashMap<String, String>,
    pub(super) acts: &'a mut Vec<Act>,
}

impl Rows<'_> {
    /// A comment, its picture `size` across, the box to answer it, and its replies when they are open.
    pub(super) fn comment(&mut self, ui: &mut Ui, c: &Comment, size: f32) {
        let g = Glass::of(ui);
        let local = c.id.starts_with(LOCAL);
        let channel = Go::Channel { id: c.channel_id.clone(), name: c.author.trim_start_matches('@').to_owned() };
        let start = ui.cursor().min;
        let right = start.x + ui.available_width();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = BESIDE;
            let (at, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
            avatar(ui, &c.avatar, c.author.trim_start_matches('@'), at.center(), size);
            let mut go = named(resp, &c.author).clicked();
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if !c.pinned.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (at, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        paint_icon(ui, icon::PIN, at.center(), 14.0, g.weak);
                        ui.label(RichText::new(&c.pinned).color(g.weak).size(12.5));
                    });
                }
                go |= name_row(ui, &g, c);
                ui.scope(|ui| {
                    // Clear of the dots.
                    ui.set_max_width(ui.available_width() - 48.0);
                    let whole = self.panel.open.contains(&c.id);
                    let (to, cut) = rich(ui, &c.text, 14.0, if whole { usize::MAX } else { 4 });
                    self.acts.extend(to.map(Act::Go));
                    if (cut || whole) && quiet(ui, if whole { "Show less" } else { "Read more" }).clicked() {
                        self.acts.push(Act::More(c.id.clone()));
                    }
                });
                if !local {
                    self.buttons(ui, &g, c);
                    self.dots(ui, &g, c, Rect::from_min_max(start, pos2(right, ui.min_rect().bottom())));
                }
                if let Some(text) = self.drafts.get_mut(&c.id) {
                    write_box(ui, &c.id, text, "Reply", self.acts);
                }
                self.replies(ui, &g, c, pos2(at.center().x, at.bottom() + 8.0));
            });
            if go && !c.channel_id.is_empty() {
                self.acts.push(Act::Go(channel));
            }
        });
        ui.add_space(if size < 32.0 { 4.0 } else { 12.0 });
    }

    /// Like, dislike, the creator's heart, Reply.
    fn buttons(&mut self, ui: &mut Ui, g: &Glass, c: &Comment) {
        outdent(ui, 9.0, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (up, down) = (c.liked == Some(true), c.liked == Some(false));
            if g.icon_button(ui, if up { icon::LIKE_FILL } else { icon::LIKE }, 36.0, false, if up { "Unlike" } else { "Like" }).clicked() {
                self.acts.push(Act::Rate(c.id.clone(), true));
            }
            let likes = if up { &c.likes_liked } else { &c.likes };
            if !likes.is_empty() && likes != "0" {
                ui.label(RichText::new(likes).color(g.weak).size(12.5));
            }
            if g.icon_button(ui, if down { icon::DISLIKE_FILL } else { icon::DISLIKE }, 36.0, false, if down { "Remove dislike" } else { "Dislike" }).clicked() {
                self.acts.push(Act::Rate(c.id.clone(), false));
            }
            if !c.heart.is_empty() {
                ui.add_space(6.0);
                let (at, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                avatar(ui, &c.heart_pic, c.heart.rsplit('@').next().unwrap_or_default(), at.center(), 24.0);
                paint_icon(ui, icon::HEART, at.max - vec2(3.0, 3.0), 14.0, Color32::from_rgb(0xF2, 0x3F, 0x4B));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &c.heart));
                resp.on_hover_text(&c.heart);
                ui.add_space(6.0);
            }
            // Signed in, it is only there where YouTube takes a reply.
            if account::CAN_SIGN_IN && (!self.signed_in || c.reply.is_some()) && word(ui, g, None, "Reply").clicked() {
                let answered = self.panel.replies.values().any(|t| t.items.iter().any(|r| r.id == c.id));
                self.acts.push(Act::Write(c.id.clone(), if answered { format!("{} ", c.author) } else { String::new() }));
            }
        });
    }

    /// The menu, in the corner of `row`: brighter while the pointer is on it.
    fn dots(&mut self, ui: &mut Ui, g: &Glass, c: &Comment, row: Rect) {
        let rect = Rect::from_min_size(pos2(row.right() - 36.0, row.top()), vec2(36.0, 36.0));
        let more = named(ui.interact(rect, ui.scope_id().with("more"), Sense::click()), "More");
        g.state(ui.painter(), rect, 18.0, g.text, &more);
        let lit = ui.rect_contains_pointer(row) || more.has_focus() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&more));
        paint_icon(ui, icon::MORE, rect.center(), 20.0, if lit { g.text } else { g.weak });
        egui::Popup::menu(&more).show(|ui| {
            if !c.channel_id.is_empty() && ui.button(tr("Open channel")).clicked() {
                self.acts.push(Act::Go(Go::Channel { id: c.channel_id.clone(), name: c.author.trim_start_matches('@').to_owned() }));
            }
            if ui.button(tr("Copy text")).clicked() {
                ui.ctx().copy_text(c.text.text.clone());
            }
            if ui.button(tr("Copy link")).clicked() {
                ui.ctx().copy_text(format!("https://www.youtube.com/watch?v={}&lc={}", self.video, c.id));
            }
            // Signed in, it is only there where YouTube takes a report: not on one's own.
            if account::CAN_SIGN_IN && (!self.signed_in || c.report.is_some()) && ui.button(tr("Report")).clicked() {
                self.acts.push(Act::Report(c.id.clone()));
            }
        });
    }

    /// The line from the picture at `from` down to how many replies there are, and those.
    fn replies(&mut self, ui: &mut Ui, g: &Glass, c: &Comment, from: egui::Pos2) {
        let t = self.panel.replies.get(&c.id);
        if c.replies.is_none() && t.is_none_or(|t| t.items.is_empty()) {
            return;
        }
        let open = self.panel.replies_open.contains(&c.id);
        let label = if c.reply_count == "1" { tr("1 reply").to_owned() } else { trf!("{} replies", c.reply_count).trim_start().to_owned() };
        let r = outdent(ui, 12.0, |ui| word(ui, g, Some((if open { icon::UP } else { icon::DOWN }, false)), &label));
        if r.clicked() {
            self.acts.push(Act::Replies(c.id.clone()));
        }
        let (line, to) = (egui::Stroke::new(1.5, g.hov), pos2(from.x + 14.0, r.rect.center().y));
        ui.painter().vline(from.x, from.y..=to.y - 14.0, line);
        ui.painter().add(egui::epaint::QuadraticBezierShape::from_points_stroke([pos2(from.x, to.y - 14.0), pos2(from.x, to.y), to], false, Color32::TRANSPARENT, line));
        let Some(t) = t.filter(|_| open) else { return };
        ui.add_space(6.0);
        for r in &t.items {
            lazily(ui, &r.id, |ui| self.comment(ui, r, 24.0));
        }
        if t.loading {
            comment_bones(ui, 24.0);
        } else if let Some(e) = &t.error {
            if failed(ui, e) {
                self.acts.push(Act::Load(Some(c.id.clone())));
            }
        } else if t.cont.is_some() && quiet(ui, "Show more replies").clicked() {
            self.acts.push(Act::Load(Some(c.id.clone())));
        }
    }
}

/// The author, on a pill when it is the creator, the tick and the time. Whether the name was clicked.
fn name_row(ui: &mut Ui, g: &Glass, c: &Comment) -> bool {
    let time = ui.painter().layout_no_wrap(c.time.clone(), FontId::proportional(12.5), g.weak);
    let pill = if c.creator { 8.0 } else { 0.0 };
    let ink = if c.creator { g.base } else { g.text };
    let tick = if c.verified { 18.0 } else { 0.0 };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let name = one_line(ui, &c.author, glass::semibold(13.0), ink, row.width() - time.size().x - 56.0 - 2.0 * pill - tick);
    let tag = Rect::from_min_size(row.min, vec2(name.size().x + 2.0 * pill + tick, 20.0));
    let p = ui.painter();
    if c.creator {
        p.rect_filled(tag, 10.0, g.text);
    }
    if c.verified {
        let at = pos2(tag.right() - pill - 6.0, tag.center().y);
        p.line(vec![at + vec2(-4.0, 0.5), at + vec2(-1.0, 3.5), at + vec2(4.5, -3.0)], egui::Stroke::new(1.5, if c.creator { ink } else { g.weak }));
    }
    let resp = named(ui.interact(tag, ui.scope_id().with("author"), Sense::click()), &c.author);
    ui.painter().galley(pos2(tag.left() + pill, tag.center().y - name.size().y / 2.0), name, ink);
    ui.painter().galley(pos2(tag.right() + 8.0, tag.center().y - time.size().y / 2.0), time, g.weak);
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: &str) -> Comment {
        Comment { id: id.into(), author: "@Ann".into(), text: Rich { text: "Nice Song".into(), links: Vec::new() }, ..Default::default() }
    }

    #[test]
    fn filters() {
        let c = Comment { creator: true, ..comment("a") };
        assert!(passes(&c, 0, "") && passes(&c, 1, "song") && passes(&c, 0, "@ann"));
        assert!(!passes(&c, 1, "other") && !passes(&c, 2, "") && !passes(&c, 3, ""));
    }

    #[test]
    fn what_youtube_refuses_is_put_back() {
        let mut p = Panel::default();
        p.comments.items = vec![Comment { liked: Some(true), reply_count: "3".into(), ..comment("a") }];
        p.rated(Rated { id: "a".into(), was: None, now: Some(true), done: Err(anyhow::anyhow!("no")) });
        assert_eq!(p.comments.items[0].liked, None);
        p.replies.insert("a".into(), Thread { items: vec![comment("local-1"), comment("local-2")], ..Default::default() });
        let wrote = |local: &str, done| Written { draft: "a".into(), parent: Some("a".into()), local: local.into(), text: "Hi".into(), done };
        p.written(wrote("local-1", Ok(Some(Box::new(comment("real"))))));
        p.written(wrote("local-2", Err(anyhow::anyhow!("no"))));
        assert_eq!(p.replies["a"].items.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["real"]);
        assert_eq!((p.comments.items[0].reply_count.as_str(), p.wide.drafts["a"].as_str()), ("2", "Hi"));
        assert_eq!(add("1.2K", 1), "1.2K");
    }

    /// Scrolled down and up again, everything stays where it was: nothing in sight jumps.
    #[test]
    fn nothing_moves_by_itself_while_scrolling() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _enter = rt.enter();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()));
        let video = Video { id: "v".into(), ..Default::default() };
        app.watches.insert("v".into(), Ok(Watch { comments: Some("first".into()), ..Default::default() }));
        app.panel_for("v");
        let words = |n: usize| "Some words \u{1F600} of a comment, again and again. ".repeat(n);
        let c = |id: String, n: usize| Comment { text: Rich { text: words(n), links: Vec::new() }, avatar: String::new(), likes: "3".into(), author: format!("@Ann{id}"), ..comment(&id) };
        app.panel.sorts = [Some("top".into()), Some("new".into())];
        app.panel.comments.items = (0..60).map(|i| Comment { replies: (i % 3 == 0).then(|| "r".into()), reply_count: "4".into(), pinned: if i == 0 { "Pinned".into() } else { String::new() }, ..c(format!("c{i}"), 1 + i % 17) }).collect();
        app.panel.replies.insert("c6".into(), Thread { items: (0..12).map(|i| c(format!("r{i}"), 1 + i % 9)).collect(), ..Default::default() });
        app.panel.replies_open.insert("c6".into());
        let ctx = app.ctx.clone();
        let mut now = 0.0;
        for wide in [true, false] {
            app.panel.to_top = true;
            app.panel.comments.items.truncate(60);
            let mut before: HashMap<String, f32> = HashMap::new();
            let mut followed = 0;
            app.panel.comments.loading = true;
            for frame in 0..400 {
                now += 1.0 / 60.0;
                let down = frame < 200;
                if frame == 100 {
                    // The next page comes.
                    app.panel.comments.loading = false;
                    app.panel.comments.items.extend((60..80).map(|i| c(format!("c{i}"), 1 + i % 17)));
                }
                let turn = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, if down { -1.0 } else { 1.0 }), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Default::default() };
                let mut input = egui::RawInput {
                    time: Some(now),
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1500.0, 800.0))),
                    events: vec![egui::Event::PointerMoved(pos2(300.0, 350.0))],
                    ..Default::default()
                };
                if frame % 6 == 0 {
                    input.events.push(turn);
                }
                app.glide.step(&mut input);
                let mut out = ctx.run_ui(input, |ui| {
                    if wide {
                        return app.cinema_page(ui, &video);
                    }
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| app.comments_view(ui, &video));
                });
                out.textures_delta.clear();
                let mut at = HashMap::new();
                for s in &out.shapes {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.text().starts_with("@Ann")
                    {
                        at.insert(t.galley.text().to_owned(), t.pos.y);
                    }
                }
                let by: Vec<f32> = at.iter().filter_map(|(k, y)| before.get(k).map(|b| y - b)).collect();
                followed += by.len();
                if frame > 5 && let Some(first) = by.first() {
                    assert!(by.iter().all(|d| (d - first).abs() < 1.1), "wide {wide}, frame {frame}: rows part: {by:?}");
                    assert!(if (200..212).contains(&frame) { true } else if down { *first <= 0.5 } else { *first >= -0.5 }, "wide {wide}, frame {frame}: jumps by {first}");
                    assert!(first.abs() < 60.0, "wide {wide}, frame {frame}: leaps by {first}");
                }
                before = at;
            }
            assert!(followed > 1000, "only {followed} seen");
        }
    }
}
