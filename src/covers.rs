//! Thumbnails and avatars: over the app's own connections, kept on disk between runs, decoded off
//! the UI thread. egui_extras' loader opens a new connection for every picture and forgets them all.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use egui::load::{ImageLoadResult, ImageLoader, ImagePoll, LoadError, SizeHint};
use egui::{ColorImage, Context, Rect};
use image::{RgbaImage, imageops};

/// On disk. The oldest go first.
const DISK: u64 = 200 << 20;
/// A video's picture can change under the same address.
const FRESH: Duration = Duration::from_secs(7 * 24 * 3600);
/// Pictures on the graphics card: past `MOST`, only the `KEEP` last drawn stay.
const MOST: usize = 260;
const KEEP: usize = 200;
/// Before a picture's address: a few pixels of it, for the glass on it.
const SOFT: &str = "soft:";

/// How many pictures in sight are on their way: those further down wait, not to share the line.
static WANTED: AtomicUsize = AtomicUsize::new(0);
/// The addresses with no picture: YouTube takes a video's down when it is deleted or made private.
static GONE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
/// While [`ahead`] asks.
static AHEAD: AtomicBool = AtomicBool::new(false);

enum Entry {
    /// And how often it failed before.
    Loading(u32),
    Ready(Arc<ColorImage>),
    /// When to ask again; never, if it isn't there.
    Failed(Option<Instant>, u32),
}

type Kept = Arc<Mutex<HashMap<String, Entry>>>;

struct Covers {
    http: reqwest::Client,
    dir: Option<PathBuf>,
    kept: Kept,
}

pub fn install(ctx: &Context, http: reqwest::Client, dir: Option<PathBuf>) {
    // The first pictures needn't wait for a connection.
    for host in ["https://i.ytimg.com/", "https://yt3.ggpht.com/"] {
        let head = http.head(host).timeout(Duration::from_secs(8));
        // `send` starts its timer at once, so inside the task: the tests' runtime has none.
        tokio::spawn(async { head.send().await });
    }
    if let Some(dir) = dir.clone() {
        tokio::task::spawn_blocking(move || {
            _ = std::fs::create_dir_all(&dir);
            // ponytail: only at the start; a run that brings in thousands of pictures goes over until the next.
            trim(&dir, DISK);
        });
    }
    // Decoded pixels go once they are on the graphics card.
    ctx.options_mut(|o| o.reduce_texture_memory = true);
    ctx.add_image_loader(Arc::new(Covers { http, dir, kept: Default::default() }));
}

impl ImageLoader for Covers {
    fn id(&self) -> &str {
        "meetube::covers"
    }

    fn load(&self, ctx: &Context, uri: &str, _: SizeHint) -> ImageLoadResult {
        // egui numbers the frames of what might move.
        let uri = egui::decode_animated_image_uri(uri).map_or(uri, |(uri, _)| uri);
        if uri.starts_with(SOFT) {
            return match self.kept.lock().unwrap().get(uri) {
                Some(Entry::Ready(image)) => Ok(ImagePoll::Ready { image: image.clone() }),
                _ => Ok(ImagePoll::Pending { size: None }),
            };
        }
        if !uri.starts_with("https://") && !uri.starts_with("http://") {
            return Err(LoadError::NotSupported);
        }
        let wait = {
            let mut kept = self.kept.lock().unwrap();
            let tries = match kept.get(uri) {
                Some(Entry::Ready(image)) => return Ok(ImagePoll::Ready { image: image.clone() }),
                Some(Entry::Loading(_)) => return Ok(ImagePoll::Pending { size: None }),
                Some(Entry::Failed(None, _)) => return Err(LoadError::Loading("not there".into())),
                Some(Entry::Failed(Some(again), tries)) => again.checked_duration_since(Instant::now()).map_or(Ok(*tries), Err),
                None => Ok(0),
            };
            if let Ok(tries) = tries {
                kept.insert(uri.to_owned(), Entry::Loading(tries));
            }
            tries.err()
        };
        if let Some(wait) = wait {
            // Only what is on screen gets here, so nothing else is asked for again.
            ctx.request_repaint_after(wait);
            return Err(LoadError::Loading("trying again soon".into()));
        }
        let wanted = usize::from(!AHEAD.load(Relaxed));
        WANTED.fetch_add(wanted, Relaxed);
        let job = job(self.http.clone(), self.dir.clone(), self.kept.clone(), uri.to_owned());
        let ctx = ctx.clone();
        tokio::spawn(async move {
            job.await;
            WANTED.fetch_sub(wanted, Relaxed);
            ctx.request_repaint();
        });
        Ok(ImagePoll::Pending { size: None })
    }

    /// egui calls this once a picture is on the graphics card; its soft copy may still be wanted.
    fn forget(&self, uri: &str) {
        self.kept.lock().unwrap().remove(uri);
    }

    fn forget_all(&self) {
        self.kept.lock().unwrap().clear();
    }

    fn byte_size(&self) -> usize {
        self.kept.lock().unwrap().values().map(|e| if let Entry::Ready(i) = e { i.pixels.len() * 4 } else { 0 }).sum()
    }

    fn has_pending(&self) -> bool {
        self.kept.lock().unwrap().values().any(|e| matches!(e, Entry::Loading(_)))
    }
}

type Pair = (Arc<ColorImage>, Arc<ColorImage>);

async fn job(http: reqwest::Client, dir: Option<PathBuf>, kept: Kept, url: String) {
    // Storyboards are many, big, and seen once.
    let file = dir.filter(|_| !url.contains("/sb/")).map(|d| d.join(sha1_smol::Sha1::from(&url).digest().to_string()));
    let got = find(&http, file, &url).await;
    {
        let mut kept = kept.lock().unwrap();
        // Forgotten meanwhile.
        let Some(&Entry::Loading(tries)) = kept.get(&url) else { return };
        match got {
            Ok((image, soft)) => {
                kept.insert(format!("{SOFT}{url}"), Entry::Ready(soft));
                kept.insert(url, Entry::Ready(image));
            }
            Err(e) => {
                let gone = e.downcast_ref::<reqwest::Error>().and_then(reqwest::Error::status).is_some_and(|s| matches!(s.as_u16(), 404 | 410));
                log::debug!("{url}: {e:#}");
                if gone {
                    GONE.lock().unwrap().insert(url.clone());
                }
                let again = Instant::now() + Duration::from_secs(2 << tries.min(5)).min(Duration::from_secs(60));
                kept.insert(url, Entry::Failed((!gone).then_some(again), tries + 1));
            }
        }
    }
}

/// The picture: from the disk, else the network, else from the disk however old.
async fn find(http: &reqwest::Client, file: Option<PathBuf>, url: &str) -> anyhow::Result<Pair> {
    let (f, u) = (file.clone(), url.to_owned());
    let old = tokio::task::spawn_blocking(move || {
        let f = f?;
        let age = std::fs::metadata(&f).ok()?.modified().ok()?.elapsed().unwrap_or_default();
        Some((decode(&std::fs::read(&f).ok()?, &u).ok()?, age))
    })
    .await?;
    let old = match old {
        Some((pair, age)) if age < FRESH => return Ok(pair),
        old => old.map(|(pair, _)| pair),
    };
    let new = async {
        let mut got = match url.strip_suffix("/sddefault.jpg") {
            // Two thirds of the JPEG's bytes; the smaller ones gain little.
            Some(v) => get(http, &format!("{}/sddefault.webp", v.replace("/vi/", "/vi_webp/"))).await?,
            None => get(http, url).await?,
        };
        // Old videos have no big one.
        if got.status() == 404 && url.ends_with("/sddefault.jpg") {
            got = get(http, &url.replace("/sddefault.jpg", "/hqdefault.jpg")).await?;
        }
        let bytes = got.error_for_status()?.bytes().await?;
        let (b, u) = (bytes.clone(), url.to_owned());
        let pair = tokio::task::spawn_blocking(move || decode(&b, &u)).await??;
        if let Some(f) = file {
            tokio::task::spawn_blocking(move || {
                // Whole or not at all.
                let part = f.with_extension("part");
                if let Err(e) = std::fs::write(&part, &bytes).and_then(|()| std::fs::rename(&part, &f)) {
                    log::debug!("a picture couldn't be kept: {e}");
                }
            });
        }
        anyhow::Ok(pair)
    }
    .await;
    match (new, old) {
        (Err(_), Some(old)) => Ok(old),
        (new, _) => new,
    }
}

async fn get(http: &reqwest::Client, url: &str) -> reqwest::Result<reqwest::Response> {
    http.get(url).timeout(Duration::from_secs(15)).send().await
}

fn decode(bytes: &[u8], url: &str) -> anyhow::Result<Pair> {
    let img = image::load_from_memory(bytes)?.into_rgba8();
    let whole = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img);
    Ok((Arc::new(whole), Arc::new(soft(&img, url.ends_with("/hqdefault.jpg") || url.ends_with("/sddefault.jpg")))))
}

/// A few pixels of the picture without its bars, stretched over it a blur. The brightest are held
/// back, for white text to read on.
fn soft(img: &RgbaImage, bars: bool) -> ColorImage {
    let (w, h) = img.dimensions();
    let bar = if bars { h / 8 } else { 0 };
    let mut small = imageops::resize(&*imageops::crop_imm(img, 0, bar, w, h - 2 * bar), 32, 18, imageops::FilterType::Triangle);
    for p in small.pixels_mut() {
        let luma = 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
        let k = (140.0 / luma.max(1.0)).min(1.0);
        for c in &mut p.0[..3] {
            *c = (*c as f32 * k) as u8;
        }
    }
    ColorImage::from_rgba_unmultiplied([32, 18], &small)
}

/// An avatar's or banner's address for `px` pixels wide: they come in any size.
pub fn sized(url: &str, px: f32) -> String {
    let Some(at) = url.find("=s").or_else(|| url.find("=w")).filter(|_| url.starts_with("https://yt3.") || url.starts_with("https://lh3.")) else { return url.to_owned() };
    let (head, tail) = url.split_at(at + 2);
    // Few steps, so one size serves many places.
    let step = [48, 88, 176, 360, 720, 1138, 1707].into_iter().find(|s| *s as f32 >= px).unwrap_or(2560);
    format!("{head}{step}{}", tail.trim_start_matches(|c: char| c.is_ascii_digit()))
}

/// Whether `url` was asked for and isn't there. Not when it only failed to load.
pub fn missing(url: &str) -> bool {
    GONE.lock().unwrap().contains(url)
}

/// `url`'s soft copy, once there is one.
pub fn soft_of(ctx: &Context, url: &str) -> Option<egui::TextureId> {
    match ctx.try_load_texture(&format!("{SOFT}{url}"), Default::default(), Default::default()) {
        Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.id),
        _ => None,
    }
}

/// Has a picture near the screen loaded by the time it is scrolled to.
pub fn ahead(ui: &egui::Ui, url: &str, rect: Rect) {
    if WANTED.load(Relaxed) == 0 && ui.clip_rect().expand2(rect.size() * 1.5).intersects(rect) {
        seen(ui.ctx(), url);
        AHEAD.store(true, Relaxed);
        _ = ui.ctx().try_load_texture(url, Default::default(), Default::default());
        AHEAD.store(false, Relaxed);
    }
}

/// Notes that `url` is drawn now. A long list doesn't keep every picture it ever showed.
pub fn seen(ctx: &Context, url: &str) {
    static SEEN: LazyLock<Mutex<HashMap<String, f64>>> = LazyLock::new(Default::default);
    let now = ctx.input(|i| i.time);
    let gone = {
        let mut seen = SEEN.lock().unwrap();
        if let Some(at) = seen.get_mut(url) {
            *at = now;
            return;
        }
        seen.insert(url.to_owned(), now);
        if seen.len() <= MOST {
            return;
        }
        let mut all: Vec<_> = seen.iter().map(|(u, at)| (*at, u.clone())).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let gone: Vec<_> = all.into_iter().skip(KEEP).filter(|(at, _)| now - at > 2.0).map(|(_, u)| u).collect();
        for u in &gone {
            seen.remove(u);
        }
        gone
    };
    for u in gone {
        ctx.forget_image(&u);
        ctx.forget_image(&format!("{SOFT}{u}"));
    }
}

/// The oldest files go until the rest is well under `cap` bytes, if it is over it.
fn trim(dir: &Path, cap: u64) {
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), f.path())))).collect();
    let mut sum: u64 = files.iter().map(|f| f.1).sum();
    if sum <= cap {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if sum <= cap / 5 * 4 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            sum -= len;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_pictures_leave_the_disk_first() {
        let dir = std::env::temp_dir().join(format!("meetube-covers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..10u64 {
            let f = std::fs::File::create(dir.join(i.to_string())).unwrap();
            f.set_len(100).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs(1000 - i)).unwrap();
        }
        let left = || std::fs::read_dir(&dir).unwrap().count();
        trim(&dir, 1000);
        assert_eq!(left(), 10);
        trim(&dir, 900);
        assert_eq!(left(), 7);
        assert!(!dir.join("2").exists() && dir.join("3").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn avatars_come_as_big_as_they_are_drawn() {
        assert_eq!(sized("https://yt3.ggpht.com/a_b=s72-c-k", 110.0), "https://yt3.ggpht.com/a_b=s176-c-k");
        assert_eq!(sized("https://yt3.googleusercontent.com/x=w2560-fcrop64=1,0", 1142.0), "https://yt3.googleusercontent.com/x=w1707-fcrop64=1,0");
        assert_eq!(sized("https://i.ytimg.com/vi/x/oar2.jpg?a=s72", 110.0), "https://i.ytimg.com/vi/x/oar2.jpg?a=s72");
    }

    #[test]
    fn glass_is_never_too_bright_for_white_text_nor_dark_from_the_bars() {
        let img = RgbaImage::from_fn(480, 360, |_, y| image::Rgba(if (45..315).contains(&y) { [255; 4] } else { [0, 0, 0, 255] }));
        assert!(soft(&img, true).pixels.iter().all(|p| (135..=140).contains(&p.g())));
    }
}
