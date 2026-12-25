//! Videos kept as files: the page that lists them, and the button under a video.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use super::*;
use crate::download::{self, Progress, Want};

/// How many are fetched at the same time; the others wait.
const AT_ONCE: usize = 2;
/// The sizes an MP3 is offered in, in kilobits a second.
const MP3: [u32; 5] = [320, 256, 192, 128, 64];

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Item {
    video: Video,
    /// The picture's height; 0 for the sound alone.
    height: u32,
    /// The sound made an MP3 of this many kilobits a second; 0 as YouTube has it.
    #[serde(default)]
    mp3: u32,
    file: PathBuf,
    /// In bytes, once it is here.
    size: Option<u64>,
    error: Option<String>,
    #[serde(skip)]
    going: Option<Going>,
}

/// One on its way, or waiting for its turn.
struct Going {
    key: u64,
    progress: Arc<Progress>,
    task: tokio::task::AbortHandle,
}

pub(super) struct Downloads {
    /// The newest first.
    pub(super) items: Vec<Item>,
    turns: Arc<tokio::sync::Semaphore>,
}

impl Downloads {
    pub(super) fn new(items: Vec<Item>) -> Self {
        Self { items, turns: Arc::new(tokio::sync::Semaphore::new(AT_ONCE)) }
    }

    /// The best file there is of a video, to play in place of YouTube's streams.
    pub(super) fn streams(&self, id: &str) -> Option<Streams> {
        self.items.iter().filter(|i| i.video.id == id && i.size.is_some() && i.file.is_file()).max_by_key(|i| i.height).map(Item::streams)
    }
}

impl Item {
    fn streams(&self) -> Streams {
        let video = yt::VideoStream { url: self.file.to_string_lossy().into_owned(), height: self.height, fps: 30, ..Default::default() };
        // The sound is in the same file.
        Streams { videos: vec![video], audio: vec![yt::AudioTrack { default: true, ..Default::default() }], captions: Vec::new(), hls: None, short: self.video.short }
    }

    fn what(&self) -> String {
        match self.height {
            0 if self.mp3 > 0 => format!("MP3 {}", trf!("{} kbps", self.mp3)),
            0 => tr("Sound only").to_owned(),
            h => player::quality_label(h),
        }
    }
}

/// A size in words.
fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb < 1000.0 { trf!("{} MB", mb.max(1.0).round()) } else { trf!("{} GB", format!("{:.1}", mb / 1000.0)) }
}

/// `name` in `dir`, with a number if there is one already, on the disk or on its way there.
fn free(dir: &Path, name: &str, items: &[Item]) -> PathBuf {
    let (stem, end) = name.rsplit_once('.').unwrap_or((name, ""));
    let taken = |p: &PathBuf| p.exists() || items.iter().any(|i| i.file == *p);
    std::iter::once(dir.join(name)).chain((2..).map(|n| dir.join(format!("{stem} ({n}).{end}")))).find(|p| !taken(p)).unwrap_or_default()
}

/// Opens the folder `file` is in, with it picked.
fn show_in_folder(file: &Path) {
    #[cfg(windows)]
    let opened = {
        use std::os::windows::process::CommandExt;
        // Explorer has quotes of its own; a file's name can't have any.
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", file.display())).spawn()
    };
    #[cfg(target_os = "macos")]
    let opened = std::process::Command::new("open").arg("-R").arg(file).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let opened = std::process::Command::new("xdg-open").arg(file.parent().unwrap_or(file)).spawn();
    if let Err(e) = opened {
        log::warn!("the folder of {}: {e}", file.display());
    }
}

impl App {
    /// Keeps `v` as a file, its picture at most `height` tall (0: the sound alone, as an MP3 of `mp3` kbit/s, or 0 for as YouTube has it).
    pub(super) fn keep(&mut self, v: &Video, height: u32, mp3: u32) {
        let video = self.watches.get(&v.id).and_then(|w| w.as_ref().ok()).map_or_else(|| v.clone(), |w| filled(v, w));
        // The height it will have, when that is known already.
        let height = if height == 0 { 0 } else { self.streams.get(&v.id).and_then(|s| s.1.as_ref().ok()?.keepable(height)).map_or(height, |s| s.height) };
        if self.downloads.items.iter().any(|i| i.video.id == v.id && i.height == height && i.mp3 == mp3 && (i.going.is_some() || i.size.is_some() && i.file.is_file())) {
            return self.say("It is in Downloads already");
        }
        self.downloads.items.retain(|i| i.video.id != v.id || i.height != height || i.mp3 != mp3 || i.size.is_some());
        let title = if video.title.is_empty() { &video.id } else { &video.title };
        let file = free(&download::folder(), &download::file_name(title, height, mp3 > 0), &self.downloads.items);
        self.downloads.items.insert(0, Item { video, height, mp3, file, size: None, error: None, going: None });
        self.start_keeping(0);
        self.say("Downloading. It is in Downloads");
    }

    fn start_keeping(&mut self, i: usize) {
        self.next_key += 1;
        let key = self.next_key;
        let (sound, yt, turns, progress) = (&self.settings.sound, self.yt.clone(), self.downloads.turns.clone(), Arc::new(Progress::default()));
        let item = &mut self.downloads.items[i];
        let track = self.sound.track.as_ref().filter(|t| t.0 == item.video.id).map(|t| t.1.clone());
        let want = Want { id: item.video.id.clone(), height: item.height, mp3: item.mp3, track, language: sound.language.clone(), dubs: sound.auto_dubs };
        let (tx, ctx, to, p) = (self.tx.clone(), self.ctx.clone(), item.file.clone(), progress.clone());
        let task = tokio::spawn(async move {
            let _turn = turns.acquire().await;
            let done = download::fetch(&yt, &want, &to, &p).await.and_then(|()| Ok(std::fs::metadata(&to)?.len()));
            let _ = tx.send(Msg::Kept(key, done));
            ctx.request_repaint();
        });
        item.error = None;
        item.going = Some(Going { key, progress, task: task.abort_handle() });
    }

    pub(super) fn kept(&mut self, key: u64, done: anyhow::Result<u64>) {
        let Some(item) = self.downloads.items.iter_mut().find(|i| i.going.as_ref().is_some_and(|g| g.key == key)) else { return };
        item.going = None;
        match done {
            Ok(size) => {
                item.size = Some(size);
                log::info!("kept {} as {} bytes", item.video.id, size);
                self.say("Downloaded");
            }
            Err(e) => {
                let why = browse::why(&e);
                // What broke inside is for the log, where `why` put it.
                let plain = e.is::<reqwest::Error>() || e.is::<std::io::Error>() || why.starts_with(yt::REFUSED) || why == download::NO_FILE;
                item.error = Some(if plain { why } else { "The download didn't work".into() });
                self.say("The download didn't work");
            }
        }
    }

    /// The button under a video: what it can be kept as, and how far that is.
    pub(super) fn download_button(&mut self, ui: &mut Ui, g: &Glass, v: &Video) {
        let r = g.icon_button(ui, icon::DOWNLOAD, 44.0, true, "Download");
        if let Some(p) = self.downloads.items.iter().filter(|i| i.video.id == v.id).find_map(|i| i.going.as_ref()) {
            let c = r.rect.center();
            let to = part(&p.progress).max(0.02) * std::f32::consts::TAU;
            let arc = (0..=48).map(|i| c + 21.0 * egui::Vec2::angled(to * i as f32 / 48.0 - std::f32::consts::FRAC_PI_2)).collect();
            ui.painter().add(egui::Shape::line(arc, egui::Stroke::new(2.5, g.accent)));
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        let mut picked = None;
        egui::Popup::menu(&r).show(|ui| {
            let streams = self.streams.get(&v.id).and_then(|s| s.1.as_ref().ok());
            let sound = streams.map_or(0, |s| self.audio_of(&v.id, s).aac_size);
            let Some(s) = streams.filter(|_| sound > 0) else {
                ui.weak(tr("This video can't be downloaded"));
                return;
            };
            let mut heights = s.heights();
            heights.retain(|h| s.keepable(*h).is_some_and(|k| k.height == *h));
            for h in heights {
                let size = s.keepable(h).map_or(0, |k| k.size) + sound;
                if ui.button(format!("{}  ·  {}", player::quality_label(h), megabytes(size))).clicked() {
                    picked = Some((h, 0));
                }
            }
            if ui.button(format!("{}  ·  {}", tr("Sound only"), megabytes(sound))).clicked() {
                picked = Some((0, 0));
            }
            ui.menu_button("MP3", |ui| {
                for kbps in MP3 {
                    // The sound YouTube has is of 128.
                    if ui.button(format!("{}  ·  {}", trf!("{} kbps", kbps), megabytes(sound * u64::from(kbps) / 128))).clicked() {
                        picked = Some((0, kbps));
                    }
                }
            });
        });
        if let Some((h, mp3)) = picked {
            self.keep(v, h, mp3);
        }
    }

    pub(super) fn downloads_page(&mut self, ui: &mut Ui) {
        #[derive(Clone, Copy)]
        enum Do {
            Play,
            Again,
            Show,
            /// Off the list, with its file.
            Remove,
        }
        let mut asked = None;
        egui::ScrollArea::vertical().id_salt("downloads").auto_shrink(false).show(ui, |ui| {
            pad(ui, |ui| {
                let g = Glass::of(ui);
                browse::title(ui, &g, "Downloads");
                if self.downloads.items.is_empty() {
                    ui.weak(tr("Videos you download show up here, and play without the internet."));
                }
                ui.spacing_mut().item_spacing.y = 4.0;
                for (i, item) in self.downloads.items.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 88.0), Sense::click());
                        if !ui.is_rect_visible(rect) {
                            return;
                        }
                        let resp = named(resp, &item.video.title);
                        let here = item.size.is_some() && item.file.is_file();
                        browse::quiet_hover(ui, &g, rect.expand2(vec2(6.0, 0.0)), 10.0, &resp);
                        if resp.clicked() && here {
                            asked = Some((i, Do::Play));
                        }
                        let pic = Rect::from_min_size(rect.min + vec2(0.0, 5.0), vec2(78.0 * 16.0 / 9.0, 78.0));
                        thumb(ui, &item.video, pic, 7);
                        let end = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(44.0, 44.0));
                        let mut right = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(pic.right(), end.top()), pos2(rect.right(), end.bottom()))).layout(Layout::right_to_left(Align::Center)));
                        if item.going.is_some() {
                            if g.icon_button(&mut right, icon::CLOSE, 40.0, false, "Cancel").clicked() {
                                asked = Some((i, Do::Remove));
                            }
                        } else {
                            let more = g.icon_button(&mut right, icon::MORE, 40.0, false, "More options");
                            egui::Popup::menu(&more).show(|ui| {
                                if here && ui.button(tr("Show in folder")).clicked() {
                                    asked = Some((i, Do::Show));
                                }
                                if ui.button(tr(if here { "Delete the file" } else { "Remove from the list" })).clicked() {
                                    asked = Some((i, Do::Remove));
                                }
                            });
                            if !here && g.tonal(&mut right, None, "Try again").clicked() {
                                asked = Some((i, Do::Again));
                            }
                        }
                        let left = right.min_rect().left() - 12.0;
                        let mut text = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(pic.right() + 14.0, rect.top() + 12.0), pos2(left, rect.bottom()))).layout(Layout::top_down(Align::Min)));
                        text.style_mut().interaction.selectable_labels = false;
                        text.spacing_mut().item_spacing.y = 3.0;
                        let mut line = |t: &str, font: FontId, ink: Color32| drop(text.add(egui::Label::new(RichText::new(t).font(font).color(ink)).truncate()));
                        line(&item.video.title, glass::semibold(15.0), g.text);
                        line(&item.video.channel, FontId::proportional(13.0), g.weak);
                        let state = match (&item.going, item.size, &item.error) {
                            (Some(p), ..) => match p.progress.total.load(Relaxed) {
                                0 => tr("Waiting…").to_owned(),
                                all => format!("{} / {}", megabytes(p.progress.done.load(Relaxed)), megabytes(all)),
                            },
                            (_, Some(size), _) if here => megabytes(size),
                            (_, Some(_), _) => tr("The file isn't there any more").to_owned(),
                            (_, _, Some(e)) => player::in_words(e),
                            _ => tr("It was stopped when MeeTube closed").to_owned(),
                        };
                        line(&format!("{}  ·  {state}", item.what()), FontId::proportional(13.0), g.weak);
                        if let Some(p) = &item.going {
                            let bar = Rect::from_min_max(pos2(pic.right() + 14.0, rect.bottom() - 10.0), pos2(left, rect.bottom() - 6.0));
                            ui.painter().rect_filled(bar, 2.0, g.hov);
                            ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * part(&p.progress)), 2.0, g.accent);
                            ui.ctx().request_repaint_after(Duration::from_millis(250));
                        }
                    });
                }
                self.end_space(ui);
            });
        });
        let Some((i, what)) = asked else { return };
        match what {
            Do::Play => {
                let item = &self.downloads.items[i];
                let v = item.video.clone();
                self.streams.insert(v.id.clone(), (Instant::now(), Ok(item.streams())));
                self.queue.clear();
                self.open(Page::Watch(v));
            }
            Do::Again => {
                self.downloads.items[i].size = None;
                self.start_keeping(i);
            }
            Do::Show => show_in_folder(&self.downloads.items[i].file),
            Do::Remove => {
                let item = &self.downloads.items[i];
                if item.size.is_some() && item.file.is_file() {
                    // Windows doesn't let go of a file that plays.
                    if self.now.as_ref().is_some_and(|n| n.video.id == item.video.id) {
                        self.stop();
                    }
                    if let Err(e) = std::fs::remove_file(&self.downloads.items[i].file) {
                        log::warn!("a download: {e}");
                        return self.say("The file couldn't be deleted. Another program may be using it.");
                    }
                }
                let item = self.downloads.items.remove(i);
                if let Some(g) = item.going {
                    g.task.abort();
                }
                self.streams.remove(&item.video.id);
            }
        }
    }
}

fn part(p: &Progress) -> f32 {
    p.done.load(Relaxed) as f32 / p.total.load(Relaxed).max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("meetube-free-{}", std::process::id()));
        let item = |file: PathBuf| Item { video: Video::default(), height: 0, mp3: 0, file, size: None, error: None, going: None };
        assert_eq!(free(&dir, "a.b.mp4", &[]), dir.join("a.b.mp4"));
        assert_eq!(free(&dir, "a.b.mp4", &[item(dir.join("a.b.mp4"))]), dir.join("a.b (2).mp4"));
        assert_eq!([megabytes(10), megabytes(52_400_000), megabytes(2_340_000_000)], ["1 MB", "52 MB", "2.3 GB"]);
        // One the app was closed over is there after, to be tried again.
        let s = serde_json::to_string(&[item(dir)]).unwrap();
        let back: Vec<Item> = serde_json::from_str(&s).unwrap();
        assert!(back[0].going.is_none() && back[0].size.is_none());
    }
}
