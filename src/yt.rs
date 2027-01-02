//! InnerTube: the WEB client for lists, channels, comments and the watch page; the TV client (signed
//! in, see `challenge`) or else the visionOS one for streams. Plus SponsorBlock and Return YouTube Dislike.
//!
//! visionOS (Nov 2026) returns plain stream URLs for every format up to 4K, with neither a
//! signature to solve nor a PO token, as long as the request carries visitor data (without
//! it: LOGIN_REQUIRED, "confirm you're not a bot"). Mirrors yt-dlp's `visionos` client.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::session::{ORIGIN, Session};

pub(crate) const WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const WEB_VERSION: &str = "2.20261101.00.00";
pub const VISION_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
/// One of YouTube's own apps, as `player` is asked in its name.
struct Client {
    name: &'static str,
    number: &'static str,
    version: &'static str,
    device: &'static str,
    os: &'static str,
    os_version: &'static str,
    agent: &'static str,
}

/// Every format up to 4K, with plain addresses.
const VISION: Client = Client { name: "VISIONOS", number: "101", version: "1.02", device: "RealityDevice17,1", os: "visionOS", os_version: "26.5.23O471", agent: VISION_UA };
/// H.264 up to 1080p, but also what is made for kids, live or not, which visionOS is refused.
const PRODUCER: Client = Client { name: "IOS_PRODUCER", number: "92", version: "0.147.945", device: "iPhone16,2", os: "iPhone", os_version: "18.3.2.22D82", agent: "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)" };

/// Of its app for TVs, an old one: the new are given no addresses.
const TV_VERSION: &str = "5.20260707";
/// In place of an HLS playlist's address, before a video's id: ask for it as a guest.
const GUEST: &str = "guest:";
const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";

/// How the error starts when YouTube itself says no.
pub const REFUSED: &str = "YouTube says: ";
/// Search filter: sorted by views, uploaded this week. Home's topic chips.
pub const POPULAR_THIS_WEEK: &str = "CAMSAggD";

/// What a card stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    #[default]
    Video,
    Short,
    Channel,
    Playlist,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Video {
    pub kind: Kind,
    /// The picture of what isn't a plain video, whose own follows from its id.
    pub pic: String,
    pub id: String,
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub avatar: String,
    /// "12:34", "LIVE", or a playlist's "30 videos".
    pub length: String,
    /// "1.2M views · 3 days ago".
    pub meta: String,
    /// A Short, also where its card is a plain video's.
    pub short: bool,
}

impl Video {
    pub fn is_short(&self) -> bool {
        self.short || self.kind == Kind::Short
    }

    /// 480x360 with black bars: show it with [`THUMB_UV`].
    pub fn thumb(&self) -> String {
        format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", self.id)
    }

    /// The smallest picture that is sharp `px` pixels wide, and the part of it to show.
    pub fn thumb_at(&self, px: f32) -> (String, egui::Rect) {
        let (name, uv) = match px {
            ..=330.0 => ("mqdefault", egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0))),
            ..=520.0 => ("hqdefault", THUMB_UV),
            _ => ("sddefault", THUMB_UV),
        };
        (format!("https://i.ytimg.com/vi/{}/{name}.jpg", self.id), uv)
    }
}

/// The 16:9 picture inside `hqdefault`'s 4:3.
pub const THUMB_UV: egui::Rect = egui::Rect { min: egui::pos2(0.0, 0.125), max: egui::pos2(1.0, 0.875) };

#[derive(Default)]
pub struct Page {
    pub items: Vec<Video>,
    /// Token for the next page, if there is one.
    pub cont: Option<String>,
}

#[derive(Default)]
pub struct Watch {
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub avatar: String,
    pub subs: String,
    pub views: String,
    pub date: String,
    pub extra: crate::yt_watch::Extra,
    /// For the seek bar.
    pub chapters: Vec<crate::yt_player::Chapter>,
    pub related: Vec<Video>,
    /// Where the comments start.
    pub comments: Option<String>,
    /// What the account made of it: liked (or disliked), and subscribed to its channel.
    pub liked: Option<bool>,
    pub subscribed: bool,
    /// Those who like it; none where the uploader hides them.
    pub likes: Option<u64>,
    /// How many comments there are, as YouTube shortens it.
    pub comment_count: String,
}

/// Who is signed in.
pub struct Account {
    pub name: String,
    pub handle: String,
    pub avatar: String,
}

pub struct Caption {
    pub name: String,
    pub lang: String,
    pub url: String,
}

/// What SponsorBlock says to skip, in seconds.
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub category: String,
}

/// One rendition of the picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoStream {
    pub url: String,
    /// As YouTube names it, "1080p": see [`quality`].
    pub height: u32,
    pub fps: u32,
    /// "avc1", "vp9" or "av01".
    pub codec: String,
    /// In bytes; 0 when it isn't one file.
    pub size: u64,
}

/// One language of the sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioTrack {
    /// The best (Opus, itag 251, else AAC, 140), and the smallest for slow lines.
    pub url: String,
    pub small_url: String,
    /// The AAC, which goes in an MP4, and its bytes; 0 when there is none.
    pub aac_url: String,
    pub aac_size: u64,
    /// "en-US.4", and "English (US) original"; empty when the video has the one track.
    pub id: String,
    pub name: String,
    /// "original", "dubbed", "dubbed-auto" (YouTube's own voice), "descriptive".
    pub kind: String,
    pub default: bool,
    /// How much louder than YouTube's normal level, in dB.
    pub loudness: f64,
}

pub struct Streams {
    /// Every rendition, tallest first.
    pub videos: Vec<VideoStream>,
    /// The sound, the video's own language first. Never empty.
    pub audio: Vec<AudioTrack>,
    pub captions: Vec<Caption>,
    /// The same call's HLS master playlist, for networks that cut the direct links off at
    /// 1 MiB (HLS asks for a few seconds at a time). None once these streams are the HLS ones.
    /// An account's have `GUEST` and the id here: see `Yt::hls`.
    pub hls: Option<String>,
    /// Upright and at most three minutes: what YouTube calls a Short.
    pub short: bool,
}

impl Streams {
    /// The sound to play: the track picked for this video, else a dub in `lang` ("" is the
    /// original; YouTube's own voices only when `auto`), else the original.
    pub fn audio(&self, picked: Option<&str>, lang: &str, auto: bool) -> &AudioTrack {
        let speaks = |a: &&AudioTrack| !lang.is_empty() && a.id.split(['.', '-']).next() == Some(lang) && (a.default || a.kind == "original" || a.kind == "dubbed" || (auto && a.kind == "dubbed-auto"));
        let own = picked.and_then(|p| self.audio.iter().find(|a| a.id == p));
        own.or_else(|| self.audio.iter().find(speaks)).unwrap_or(&self.audio[0])
    }

    /// The tallest at most `max_height` (the smallest there is, if none). Of those as tall:
    /// H.264 up to 1080p (every GPU decodes it), VP9 above (then AV1), and the higher frame rate.
    pub fn pick(&self, max_height: u32) -> Option<&VideoStream> {
        let h = self.videos.iter().map(|v| v.height).filter(|&h| h <= max_height).max().or(self.videos.last().map(|v| v.height))?;
        let rank = |v: &VideoStream| {
            let codec = match (v.codec.as_str(), h <= 1080) {
                ("avc1", true) | ("vp9", false) => 2,
                ("vp9", true) | ("av01", false) => 1,
                _ => 0,
            };
            (codec, v.fps)
        };
        self.videos.iter().filter(|v| v.height == h).max_by_key(|v| rank(v))
    }

    /// The tallest at most `height` that goes in an MP4 (the smallest there is, if none). Of those as
    /// tall: H.264, which plays everywhere, then the higher frame rate.
    pub fn keepable(&self, height: u32) -> Option<&VideoStream> {
        let fits = || self.videos.iter().filter(|v| v.size > 0 && v.codec != "vp9");
        let h = fits().map(|v| v.height).filter(|&h| h <= height).max().or(fits().next_back().map(|v| v.height))?;
        fits().filter(|v| v.height == h).max_by_key(|v| (v.codec == "avc1", v.fps))
    }

    /// The heights on offer, tallest first.
    pub fn heights(&self) -> Vec<u32> {
        let mut h: Vec<u32> = self.videos.iter().map(|v| v.height).collect();
        h.dedup();
        h
    }
}

#[derive(Clone)]
pub struct Yt {
    pub http: reqwest::Client,
    visitor: Arc<tokio::sync::OnceCell<String>>,
    /// The one streams are asked for with: see `viewer`.
    viewer: Arc<tokio::sync::OnceCell<String>>,
    /// The one that is asked with since that was taken for a bot, and when another was last tried.
    fresh: Arc<std::sync::Mutex<(Option<String>, Option<Instant>)>>,
    /// When `player` last gave nothing over HTTP/3.
    quic: Arc<std::sync::Mutex<Option<Instant>>>,
    solver: crate::challenge::Solver,
    pub session: Session,
    /// YouTube has answered this session as an account: when it stops, the session is over.
    proven: Arc<AtomicBool>,
    /// When the browser last renewed the session; held while it does.
    renewed: Arc<tokio::sync::Mutex<Option<Instant>>>,
}

/// Sends `req`, once more if it's turned away: YouTube now and then answers 403 to what it accepts a moment later.
/// Not a comment that met a server error: it could be there twice.
pub(crate) async fn send(req: reqwest::RequestBuilder) -> reqwest::Result<reqwest::Response> {
    let again = req.try_clone();
    let writes = req.try_clone().and_then(|r| r.build().ok()).is_some_and(|r| r.url().path().contains("/comment/create_"));
    let r = req.send().await;
    let refused = match &r {
        Ok(r) => r.status() == reqwest::StatusCode::FORBIDDEN || !writes && r.status().is_server_error(),
        Err(e) => e.is_connect(),
    };
    match again {
        Some(again) if refused => {
            tokio::time::sleep(Duration::from_millis(400)).await;
            again.send().await
        }
        _ => r,
    }
}

/// Whether the connection broke off on the way, so that `endpoint` is to be asked again. The h2 crate ends one after 100
/// empty frames, which YouTube sends now and then: every connection comes to it, and takes along what is loading.
pub(crate) fn cut_off(endpoint: &str, e: &anyhow::Error) -> bool {
    // Only what changes nothing: the rest could be done twice.
    let reads = ["browse", "next", "search", "player", "visitor_id", "reel/", "account/", "navigation/", "live_chat/get_", "music/get_search"].iter().any(|r| endpoint.starts_with(r));
    let cut = reads && e.downcast_ref::<reqwest::Error>().is_some_and(|e| !e.is_timeout() && (e.is_body() || e.is_decode() || e.is_request()));
    if cut {
        log::info!("{endpoint}: cut off, asked again");
    }
    cut
}

impl Yt {
    pub fn new() -> Self {
        let http = reqwest::Client::builder().gzip(true).connect_timeout(Duration::from_secs(8)).pool_idle_timeout(Duration::from_secs(90)).build().expect("an HTTP client");
        Self { http, visitor: Default::default(), viewer: Default::default(), fresh: Default::default(), quic: Default::default(), solver: Default::default(), session: Session::load(), proven: Default::default(), renewed: Default::default() }
    }

    /// Visitor data and a warm connection, before the first click needs them.
    pub async fn warm(&self) {
        let player = async {
            if self.session.signed_in() {
                _ = self.solver.player(&self.http).await;
            }
        };
        if let (Err(e), ()) = tokio::join!(self.viewer(), player) {
            log::warn!("visitor data: {e:#}");
        }
    }

    /// Some visitors YouTube gives only the first minute of any video, for good: one it gives the rest too.
    async fn viewer(&self) -> anyhow::Result<&str> {
        let v = self
            .viewer
            .get_or_try_init(|| async {
                let mut v = self.visitor().await?.to_owned();
                for _ in 0..4 {
                    // An answer that never came says nothing against it.
                    if !self.walled(&v).await.unwrap_or(false) {
                        break;
                    }
                    log::warn!("YouTube gives this visitor only the first minute: asking for another");
                    v = self.new_visitor().await?;
                }
                anyhow::Ok(v)
            })
            .await?;
        Ok(v)
    }

    /// Whether the middle of a ten minute video is refused to `visitor`.
    async fn walled(&self, visitor: &str) -> anyhow::Result<bool> {
        let s = streams(&self.player("aqz-KE-bpKQ", &VISION, visitor).await?)?;
        let r = self.http.get(&s.audio[0].url).header("User-Agent", VISION_UA).header("Range", "bytes=5000000-5000099").timeout(Duration::from_secs(5)).send().await?;
        Ok(r.status() == reqwest::StatusCode::FORBIDDEN)
    }

    pub(crate) async fn visitor(&self) -> anyhow::Result<&str> {
        let v = self
            .visitor
            .get_or_try_init(|| self.new_visitor())
            .await?;
        Ok(v)
    }

    async fn new_visitor(&self) -> anyhow::Result<String> {
        let r: Value = self.post("visitor_id", json!({"context": web_context("")})).await?;
        r["responseContext"]["visitorData"].as_str().map(str::to_owned).ok_or_else(|| anyhow::anyhow!("no visitor data"))
    }

    pub(crate) async fn post(&self, endpoint: &str, body: Value) -> anyhow::Result<Value> {
        match self.post_once(endpoint, &body).await {
            Err(e) if cut_off(endpoint, &e) => self.post_once(endpoint, &body).await,
            r => r,
        }
    }

    async fn post_once(&self, endpoint: &str, body: &Value) -> anyhow::Result<Value> {
        let req = self.http.post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false")).header("User-Agent", WEB_UA).header("Origin", ORIGIN).timeout(Duration::from_secs(10)).json(body);
        Ok(send(req).await?.error_for_status()?.json().await?)
    }

    pub(crate) async fn web(&self, endpoint: &str, mut body: Value) -> anyhow::Result<Value> {
        if self.session.signed_in() {
            let answer = self.ask(endpoint, body.clone()).await?;
            if answer.as_ref().is_none_or(logged_out) {
                self.refused(endpoint).await;
                // After hours closed the session has run out, and is renewed while the first pages load:
                // what came before that is a stranger's, and their Home is empty.
                drop(self.renewed.lock().await);
                if self.session.signed_in()
                    && let Ok(Some(r)) = self.ask(endpoint, body).await
                    && !logged_out(&r)
                {
                    self.proven.store(true, Ordering::Relaxed);
                    return Ok(r);
                }
            } else {
                self.proven.store(true, Ordering::Relaxed);
            }
            return answer.ok_or_else(|| anyhow::anyhow!("YouTube asks to sign in again"));
        }
        body["context"] = web_context(self.visitor().await?);
        self.post(endpoint, body).await
    }

    /// YouTube's answer to the account; None when it refuses the session outright.
    async fn ask(&self, endpoint: &str, mut body: Value) -> anyhow::Result<Option<Value>> {
        let visitor = self.visitor().await?;
        body["context"] = web_context(visitor);
        match self.ask_once(endpoint, &body, visitor).await {
            Err(e) if cut_off(endpoint, &e) => self.ask_once(endpoint, &body, visitor).await,
            r => r,
        }
    }

    async fn ask_once(&self, endpoint: &str, body: &Value, visitor: &str) -> anyhow::Result<Option<Value>> {
        let (cookies, authorization) = self.session.headers().ok_or_else(|| anyhow::anyhow!("signed out"))?;
        let req = self.http.post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false")).header("X-Youtube-Client-Name", "1").header("X-Youtube-Client-Version", WEB_VERSION).header("X-Goog-Visitor-Id", visitor).json(body);
        let r = self.signed(req, ORIGIN, &cookies, &authorization).await?;
        if r.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Ok(None);
        }
        Ok(Some(r.error_for_status()?.json().await?))
    }

    /// `endpoint` didn't know a session that worked until now. That can be a slip of YouTube's, so
    /// it is over only when YouTube, asked whose it is, says nobody's each time. (A new one may
    /// need a moment: see `account`.)
    async fn refused(&self, endpoint: &str) {
        if !self.proven.swap(false, Ordering::Relaxed) {
            return;
        }
        for wait in [0, 2000, 5000] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            // Most likely it only ran out, while the computer slept.
            if let Err(e) = self.renew().await {
                log::warn!("the session couldn't be renewed: {e:#}");
            }
            match self.ask("account/account_menu", json!({})).await {
                Ok(Some(r)) if !logged_out(&r) => {
                    log::warn!("{endpoint}: answered as if signed out, but the session is good");
                    return self.proven.store(true, Ordering::Relaxed);
                }
                Ok(_) => {}
                // No answer is no proof.
                Err(e) => {
                    log::warn!("{endpoint}: answered as if signed out; asking again failed: {e:#}");
                    return self.proven.store(true, Ordering::Relaxed);
                }
            }
        }
        log::warn!("{endpoint}: YouTube ended the session; it had {}", self.session.names());
        self.session.rest();
    }

    /// Keeps the session from running out, as an open tab of youtube.com does: Google takes its
    /// cookies for a while only, unless they are changed for new ones.
    pub async fn keep_session(&self) {
        if !self.session.signed_in() {
            crate::session::forget_browser();
        }
        loop {
            if self.session.signed_in() {
                match self.renew().await {
                    Ok(new) => log::info!("the session is {}", if new { "renewed" } else { "as it was" }),
                    Err(e) => log::warn!("the session couldn't be renewed: {e:#}"),
                }
            }
            // The browser is heavier than a request, and one refused in between brings it at once.
            let kept = crate::session::browser().is_some_and(|b| b.exists());
            tokio::time::sleep(Duration::from_secs(if kept { 1800 } else { 600 })).await;
        }
    }

    /// Whether there were new cookies.
    async fn renew(&self) -> anyhow::Result<bool> {
        const ROTATE: &str = "https://accounts.youtube.com/RotateCookies";
        let mut last = self.renewed.lock().await;
        let (cookies, _) = self.session.headers().ok_or_else(|| anyhow::anyhow!("signed out"))?;
        // By the browser that signed in: Google gives only that one new cookies.
        #[cfg(any(windows, target_os = "linux"))]
        if crate::session::browser().is_some_and(|b| b.exists()) {
            if last.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                return Ok(false);
            }
            let from = Instant::now();
            let new = tokio::task::spawn_blocking(crate::signin::renew).await?;
            *last = Some(Instant::now());
            let new = new?.ok_or_else(|| anyhow::anyhow!("the browser is signed out"))?;
            log::info!("the browser renewed the session in {:.1} s", from.elapsed().as_secs_f32());
            return Ok(self.session.replace(&cookies, &new));
        }
        *last = Some(Instant::now());
        // What youtube.com's own page sends the first time.
        let req = self.http.post(ROTATE).header("User-Agent", WEB_UA).header("Origin", "https://accounts.youtube.com").header("Cookie", &cookies).timeout(Duration::from_secs(10)).json(&json!([null, "-0000000000000000000", 1]));
        let r = send(req).await?.error_for_status()?;
        let new: Vec<&str> = r.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).collect();
        self.session.renew(&cookies, new.iter().copied());
        let names: Vec<&str> = new.iter().filter_map(|c| c.split('=').next()).collect();
        log::info!("renewing the session: {}, new {names:?}", r.status());
        Ok(names.iter().any(|n| n.ends_with("PSIDTS")))
    }

    /// Sends `req`, which must be to youtube.com, as the account, from a page of `origin`.
    pub(crate) async fn signed(&self, req: reqwest::RequestBuilder, origin: &str, cookies: &str, authorization: &str) -> anyhow::Result<reqwest::Response> {
        let r = req.header("User-Agent", WEB_UA).header("Origin", origin).header("X-Origin", origin).header("Referer", format!("{origin}/")).header("X-Goog-AuthUser", "0").header("Cookie", cookies).header("Authorization", authorization).timeout(Duration::from_secs(10));
        let r = send(r).await?;
        // A refusal clears cookies the session may still need.
        if r.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Ok(r);
        }
        self.session.renew(cookies, r.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()));
        Ok(r)
    }

    // ------------------------------------------------------------------ the account

    /// Asked a few times: just after signing in, the session takes a moment to count. One that still
    /// doesn't is signed out.
    pub async fn account(&self) -> anyhow::Result<Account> {
        let mut last = Err(anyhow::anyhow!("YouTube didn't say whose account this is"));
        for wait in [0, 1500, 1500] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            if wait > 0 {
                _ = self.renew().await;
            }
            last = self.ask("account/account_menu", json!({})).await;
            if let Some(a) = last.as_ref().ok().and_then(Option::as_ref).and_then(account) {
                self.proven.store(true, Ordering::Relaxed);
                return Ok(a);
            }
        }
        if last?.is_none_or(|r| logged_out(&r)) {
            log::warn!("YouTube doesn't know the session; it had {}", self.session.names());
            self.session.rest();
        }
        anyhow::bail!("YouTube didn't take the sign in")
    }

    /// One of the account's lists: "FEsubscriptions", "VLWL"...
    pub async fn feed(&self, id: &str) -> anyhow::Result<Page> {
        let r = self.web("browse", json!({"browseId": id})).await?;
        Ok(if id == crate::yt_browse::PLAYLISTS { crate::yt_browse::page(&r) } else { page(&r) })
    }

    /// Liked, disliked, or neither again.
    pub async fn rate(&self, id: &str, liked: Option<bool>) -> anyhow::Result<()> {
        let to = match liked {
            Some(true) => "like/like",
            Some(false) => "like/dislike",
            None => "like/removelike",
        };
        self.change(to, json!({"target": {"videoId": id}})).await
    }

    pub async fn subscribe(&self, channel: &str, on: bool) -> anyhow::Result<()> {
        self.change(if on { "subscription/subscribe" } else { "subscription/unsubscribe" }, json!({"channelIds": [channel]})).await
    }

    /// Onto the account's Watch later, or off it.
    pub async fn watch_later(&self, id: &str, on: bool) -> anyhow::Result<()> {
        let action = if on { json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": id}) } else { json!({"action": "ACTION_REMOVE_VIDEO_BY_VIDEO_ID", "removedVideoId": id}) };
        let r = self.change_with("browse/edit_playlist", json!({"playlistId": "WL", "actions": [action]})).await?;
        anyhow::ensure!(r["status"] != "STATUS_FAILED", "YouTube didn't change Watch later");
        Ok(())
    }

    async fn change(&self, endpoint: &str, body: Value) -> anyhow::Result<()> {
        self.change_with(endpoint, body).await.map(drop)
    }

    pub(crate) async fn change_with(&self, endpoint: &str, body: Value) -> anyhow::Result<Value> {
        let r = self.web(endpoint, body).await?;
        anyhow::ensure!(self.session.signed_in(), "Sign in to YouTube again");
        Ok(r)
    }

    /// Puts the video in the account's history, as the web player does when one starts.
    pub async fn seen(&self, id: &str) -> anyhow::Result<()> {
        let r = self.web("player", json!({"videoId": id})).await?;
        let url = r.pointer("/playbackTracking/videostatsPlaybackUrl/baseUrl").and_then(Value::as_str).ok_or_else(|| anyhow::anyhow!("nowhere to say so"))?;
        // Given for s.youtube.com; the site itself takes it too, and the session goes nowhere else.
        let query = url.split_once("/api/stats/playback?").map(|(_, q)| q).ok_or_else(|| anyhow::anyhow!("an address of another kind"))?;
        let Some((cookies, authorization)) = self.session.headers() else { return Ok(()) };
        self.signed(self.http.get(format!("{ORIGIN}/api/stats/playback?{query}&ver=2&cpn={}", nonce())), ORIGIN, &cookies, &authorization).await?.error_for_status()?;
        Ok(())
    }

    /// `params`: a search filter such as [`POPULAR_THIS_WEEK`]. `cont`: the next page of an earlier search.
    pub async fn search(&self, query: &str, params: Option<&str>, cont: Option<&str>) -> anyhow::Result<Page> {
        let body = match cont {
            Some(c) => json!({"continuation": c}),
            None => json!({"query": query, "params": params.unwrap_or_default()}),
        };
        Ok(page(&self.web("search", body).await?))
    }

    pub async fn watch(&self, id: &str) -> anyhow::Result<Watch> {
        let r = self.web("next", json!({"videoId": id})).await?;
        let (mut primary, mut secondary) = (&Value::Null, &Value::Null);
        walk(&r, &mut |k, v| match k {
            "videoPrimaryInfoRenderer" => primary = v,
            "videoSecondaryInfoRenderer" => secondary = v,
            _ => {}
        });
        let owner = &secondary["owner"]["videoOwnerRenderer"];
        let mut comments = None;
        walk(&r, &mut |k, v| match k {
            // The page's own; the phone layout's panel has another, without the sorting.
            "itemSectionRenderer" if comments.is_none() && v["sectionIdentifier"] == "comment-item-section" => comments = cont(v),
            _ => {}
        });
        let (liked, subscribed) = opinions(&r);
        let (likes, comment_count) = counts(&r);
        Ok(Watch {
            likes,
            comment_count,
            liked,
            subscribed,
            title: text(&primary["title"]),
            channel: text(&owner["title"]),
            channel_id: str_at(&owner["navigationEndpoint"]["browseEndpoint"]["browseId"]),
            avatar: owner["thumbnail"]["thumbnails"][0]["url"].as_str().unwrap_or_default().to_owned(),
            subs: text(&owner["subscriberCountText"]),
            views: text(&primary["viewCount"]["videoViewCountRenderer"]["viewCount"]),
            date: text(&primary["relativeDateText"]),
            extra: crate::yt_watch::extra(&r, &secondary["attributedDescription"], id),
            chapters: crate::yt_player::chapters(&r),
            related: videos(&r),
            comments,
        })
    }

    /// The parts of `kinds` in it, a JSON list of SponsorBlock's names.
    pub async fn segments(&self, id: &str, kinds: &str) -> anyhow::Result<Vec<Segment>> {
        let url = format!("https://sponsor.ajay.app/api/skipSegments?videoID={id}&categories={kinds}");
        let r = self.http.get(url).timeout(Duration::from_secs(8)).send().await?;
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let v: Value = r.error_for_status()?.json().await?;
        Ok(v.as_array().into_iter().flatten().filter_map(|s| Some(Segment { start: s["segment"][0].as_f64()?, end: s["segment"][1].as_f64()?, category: str_at(&s["category"]) })).collect())
    }

    /// Likes and dislikes, from Return YouTube Dislike.
    pub async fn votes(&self, id: &str) -> anyhow::Result<(u64, u64)> {
        let v: Value = self.http.get(format!("https://returnyoutubedislikeapi.com/votes?videoId={id}")).timeout(Duration::from_secs(8)).send().await?.error_for_status()?.json().await?;
        Ok((v["likes"].as_u64().unwrap_or(0), v["dislikes"].as_u64().unwrap_or(0)))
    }

    /// Related videos only: Home's recommendations from what was watched.
    pub async fn related(&self, id: &str) -> anyhow::Result<Vec<Video>> {
        Ok(videos(&self.web("next", json!({"videoId": id})).await?))
    }

    /// As the account, if there is one: it is given the most, and is no bot. Else as a guest.
    pub async fn streams(&self, id: &str) -> anyhow::Result<Streams> {
        if let Some((cookies, authorization)) = self.session.headers() {
            match self.account_streams(id, &cookies, &authorization).await {
                Ok(s) => return Ok(s),
                Err(e) => log::warn!("{id}: as the account: {e:#}; asking as a guest"),
            }
        }
        self.guest_streams(id).await
    }

    /// As YouTube's app for TVs, the one that still gives an account addresses, and wants no more proof than its cookies.
    async fn account_streams(&self, id: &str, cookies: &str, authorization: &str) -> anyhow::Result<Streams> {
        let player = self.solver.player(&self.http).await?;
        let body = json!({
            "context": {"client": {"clientName": "TVHTML5", "clientVersion": TV_VERSION, "hl": "en", "gl": "US"}},
            "videoId": id,
            "contentCheckOk": true,
            "racyCheckOk": true,
            "playbackContext": {"contentPlaybackContext": {"html5Preference": "HTML5_PREF_WANTS", "signatureTimestamp": player.sts}},
        });
        let request = || {
            self.http
                .post(PLAYER)
                .header("User-Agent", "Mozilla/5.0 (ChromiumStylePlatform) Cobalt/Version")
                .header("X-YouTube-Client-Name", "7")
                .header("X-YouTube-Client-Version", TV_VERSION)
                .header("Origin", ORIGIN)
                .header("X-Origin", ORIGIN)
                .header("X-Goog-AuthUser", "0")
                .header("Cookie", cookies)
                .header("Authorization", authorization)
                .timeout(Duration::from_secs(10))
                .json(&body)
        };
        let mut r = match self.over_quic(id, request()).await {
            Some(r) => r,
            None => send(request()).await?.error_for_status()?.json().await?,
        };
        let status = &r["playabilityStatus"];
        anyhow::ensure!(status["status"] == "OK", "{}", status["reason"].as_str().unwrap_or("no streams"));
        anyhow::ensure!(!live(&r), "live: a guest has its playlist");
        crate::challenge::solve(&player, &mut r).await?;
        // Should these fail while they play, a guest's take over, and then the HLS of those.
        Ok(Streams { hls: Some(format!("{GUEST}{id}")), ..streams(&r)? })
    }

    async fn guest_streams(&self, id: &str) -> anyhow::Result<Streams> {
        let first = self.viewer().await?;
        let mut visitor = self.fresh.lock().unwrap().0.clone().unwrap_or_else(|| first.to_owned());
        let mut r = self.player(id, &VISION, &visitor).await?;
        if bot(&r)
            && let Some((v, p)) = self.as_another(id).await
        {
            (visitor, r) = (v, p);
        }
        // Made for kids, or a live video it has no playlist for (many a church's): the other client plays those.
        // And now and then it is a bot to the one and not to the other.
        if r["playabilityStatus"]["status"] == "UNPLAYABLE" || bot(&r) || live(&r) && hls_url(&r).is_none() {
            match self.player(id, &PRODUCER, &visitor).await {
                Ok(p) if p["playabilityStatus"]["status"] == "OK" => r = p,
                Ok(_) => {}
                Err(e) => log::warn!("{id}: the other client: {e:#}"),
            }
        }
        let status = &r["playabilityStatus"];
        anyhow::ensure!(status["status"] == "OK", "{REFUSED}{}", status["reason"].as_str().unwrap_or("This video can't be played here"));
        // A live video's direct links, if it has any, hold a few seconds each; its HLS goes on.
        match hls_url(&r) {
            Some(url) if live(&r) => self.hls(url, captions(&r)).await,
            _ => streams(&r),
        }
    }

    /// Asks for the video as a new visitor, as the old one is taken for a bot (as on many a VPN). It is
    /// kept if that does it; if not, the address is the trouble and no more are asked for in a while.
    async fn as_another(&self, id: &str) -> Option<(String, Value)> {
        {
            let mut fresh = self.fresh.lock().unwrap();
            if fresh.1.is_some_and(|at| at.elapsed() < Duration::from_secs(600)) {
                return None;
            }
            fresh.1 = Some(Instant::now());
        }
        log::warn!("{id}: YouTube takes this visitor for a bot: asking as another");
        let v = self.new_visitor().await.ok()?;
        let r = self.player(id, &VISION, &v).await.ok().filter(|r| !bot(r))?;
        *self.fresh.lock().unwrap() = (Some(v.clone()), None);
        Some((v, r))
    }

    /// Over HTTP/3, as browsers do: from some addresses, many a VPN's, YouTube takes for a bot whoever asks over TCP.
    async fn player(&self, id: &str, c: &Client, visitor: &str) -> anyhow::Result<Value> {
        if let Some(r) = self.over_quic(id, self.player_request(id, c, visitor)).await {
            return Ok(r);
        }
        match self.player_once(id, c, visitor).await {
            Err(e) if cut_off("player", &e) => self.player_once(id, c, visitor).await,
            r => r,
        }
    }

    /// The answer to `req` over HTTP/3, unless that failed a while ago. None: it is a bot there too, or UDP does not get through.
    async fn over_quic(&self, id: &str, req: reqwest::RequestBuilder) -> Option<Value> {
        if self.quic.lock().unwrap().is_some_and(|at| at.elapsed() < Duration::from_secs(600)) {
            return None;
        }
        let ask = async {
            let r: Value = crate::quic::send(req.build()?).await?.error_for_status()?.json().await?;
            anyhow::ensure!(!bot(&r), "a bot there too");
            anyhow::Ok(r)
        };
        match tokio::time::timeout(Duration::from_secs(10), ask).await.unwrap_or_else(|_| Err(anyhow::anyhow!("no answer"))) {
            Ok(r) => Some(r),
            Err(e) => {
                log::warn!("{id}: over HTTP/3: {e:#}");
                *self.quic.lock().unwrap() = Some(Instant::now());
                None
            }
        }
    }

    async fn player_once(&self, id: &str, c: &Client, visitor: &str) -> anyhow::Result<Value> {
        Ok(self.player_request(id, c, visitor).send().await?.error_for_status()?.json().await?)
    }

    fn player_request(&self, id: &str, c: &Client, visitor: &str) -> reqwest::RequestBuilder {
        let body = json!({
            "context": {"client": {
                "clientName": c.name,
                "clientVersion": c.version,
                "deviceMake": "Apple",
                "deviceModel": c.device,
                "userAgent": c.agent,
                "osName": c.os,
                "osVersion": c.os_version,
                "hl": "en",
                "gl": "US",
                "visitorData": visitor,
            }},
            "videoId": id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        });
        self.http
            .post(PLAYER)
            .header("User-Agent", c.agent)
            .header("X-YouTube-Client-Name", c.number)
            .header("X-YouTube-Client-Version", c.version)
            .header("X-Goog-Visitor-Id", visitor)
            .header("Origin", "https://www.youtube.com")
            .timeout(Duration::from_secs(10))
            .json(&body)
    }

    /// The renditions of an HLS master playlist, as streams to play in place of the direct ones.
    pub async fn hls(&self, url: &str, captions: Vec<Caption>) -> anyhow::Result<Streams> {
        if let Some(id) = url.strip_prefix(GUEST) {
            return Box::pin(self.guest_streams(id)).await;
        }
        let master = self.http.get(url).header("User-Agent", VISION_UA).timeout(Duration::from_secs(10)).send().await?.error_for_status()?.text().await?;
        Ok(Streams { captions, ..hls_streams(&master)? })
    }
}

/// Each variant of YouTube's master playlist is the picture alone; the sound is an audio group
/// (`#EXT-X-MEDIA`) of its own, so a variant and its group play as a pair, like DASH.
fn hls_streams(master: &str) -> anyhow::Result<Streams> {
    let mut audio: Vec<(String, AudioTrack)> = Vec::new();
    let mut videos = Vec::new();
    let mut lines = master.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if let Some(a) = line.strip_prefix("#EXT-X-MEDIA:").map(attrs) {
            if a.get("TYPE") == Some(&"AUDIO")
                && let (Some(g), Some(u)) = (a.get("GROUP-ID"), a.get("URI"))
            {
                let get = |k: &str| a.get(k).copied().unwrap_or_default().to_owned();
                let id = get("YT-EXT-AUDIO-CONTENT-ID");
                let name = if id.is_empty() { String::new() } else { get("NAME") };
                let kind = name.rsplit_once(" - ").map_or("", |n| n.1).to_owned();
                let loudness = a.get("YT-EXT-ABSOLUTE-LOUDNESS").and_then(|l| l.parse::<f64>().ok()).map_or(0.0, |l| l + 14.0);
                audio.push((g.to_string(), AudioTrack { url: u.to_string(), small_url: u.to_string(), aac_url: String::new(), aac_size: 0, id, name, default: a.get("DEFAULT") == Some(&"YES") || kind == "original", kind, loudness }));
            }
        } else if let Some(a) = line.strip_prefix("#EXT-X-STREAM-INF:").map(attrs) {
            let url = lines.next().unwrap_or_default();
            let height = a.get("RESOLUTION").and_then(|r| r.split_once('x')).and_then(|(w, h)| Some(quality(w.parse().ok()?, h.parse().ok()?)));
            let codec = a.get("CODECS").and_then(|c| ["avc1", "vp09", "av01"].into_iter().find(|k| c.starts_with(k)));
            if let (Some(height), Some(codec), Some(group)) = (height, codec, a.get("AUDIO")) {
                let fps = a.get("FRAME-RATE").and_then(|f| f.parse::<f32>().ok()).unwrap_or(30.0).round() as u32;
                videos.push((VideoStream { url: url.to_owned(), height, fps, codec: codec.replace("vp09", "vp9"), size: 0 }, group.to_string()));
            }
        }
    }
    videos.sort_by_key(|(v, _)| std::cmp::Reverse((v.height, v.fps)));
    // The tallest variants carry the better of the audio groups (AAC over HE-AAC).
    let group = videos.first().map(|(_, g)| g.clone()).unwrap_or_default();
    let small = |id: &str| audio.iter().find(|(g, a)| *g != group && a.id == id).map(|(_, a)| a.url.clone());
    let mut audio: Vec<AudioTrack> = audio.iter().filter(|(g, _)| *g == group).map(|(_, a)| AudioTrack { small_url: small(&a.id).unwrap_or_else(|| a.url.clone()), ..a.clone() }).collect();
    anyhow::ensure!(!audio.is_empty(), "no HLS streams");
    audio.sort_by_key(|a| !a.default);
    Ok(Streams { videos: videos.into_iter().map(|(v, _)| v).collect(), audio, captions: Vec::new(), hls: None, short: false })
}

/// An HLS tag's attributes: KEY=value or KEY="quoted, with commas".
fn attrs(s: &str) -> HashMap<&str, &str> {
    let mut out = HashMap::new();
    let mut rest = s;
    while let Some((key, after)) = rest.split_once('=') {
        let (value, next) = match after.strip_prefix('"') {
            Some(q) => q.split_once('"').map(|(v, n)| (v, n.trim_start_matches(','))).unwrap_or((q, "")),
            None => after.split_once(',').unwrap_or((after, "")),
        };
        out.insert(key, value);
        rest = next;
    }
    out
}

fn web_context(visitor: &str) -> Value {
    json!({"client": {"clientName": "WEB", "clientVersion": WEB_VERSION, "hl": crate::lang::hl(), "gl": "US", "visitorData": visitor}})
}

/// Every language once, the original first. YouTube lists the dubs before it, and a copy of each
/// format with the loud and quiet parts evened out (`isDrc`), which Stable volume does here.
fn audio_tracks(formats: &[Value]) -> Vec<AudioTrack> {
    let mut out: Vec<AudioTrack> = Vec::new();
    let pick = |id: &Value, itags: &[u64]| itags.iter().find_map(|i| formats.iter().find(|f| f["itag"] == *i && f["audioTrack"]["id"] == *id && f["isDrc"] != true && f["url"].is_string()));
    for f in formats.iter().filter(|f| f["itag"] == 251 || f["itag"] == 140) {
        let track = &f["audioTrack"];
        let id = str_at(&track["id"]);
        if out.iter().any(|a| a.id == id) {
            continue;
        }
        let Some(best) = pick(&track["id"], &[251, 140]) else { continue };
        let url = str_at(&best["url"]);
        let kind = url.split_once("acont%3D").map_or("", |(_, k)| k.split(['%', '&']).next().unwrap_or_default()).to_owned();
        let small_url = pick(&track["id"], &[249, 250, 139]).map_or_else(|| url.clone(), |f| str_at(&f["url"]));
        let aac = pick(&track["id"], &[140]);
        let mut name = str_at(&track["displayName"]);
        if kind == "dubbed-auto" && !name.contains("auto") {
            name += " (auto-dubbed)";
        }
        out.push(AudioTrack { url, small_url, aac_url: aac.map(|f| str_at(&f["url"])).unwrap_or_default(), aac_size: aac.map_or(0, bytes), id, name, kind, default: track["audioIsDefault"] != false, loudness: best["loudnessDb"].as_f64().unwrap_or(0.0) });
    }
    out.sort_by_key(|a| !a.default);
    out
}

/// A format's size.
fn bytes(f: &Value) -> u64 {
    f["contentLength"].as_str().and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// The "p" of a picture: a tall one's is its width, and a wide film's that of the 16:9 it fits in.
fn quality(w: u32, h: u32) -> u32 {
    w.min(h).max((w.max(h) * 9 + 8) / 16)
}

/// YouTube wants a sign in "to confirm you're not a bot", rather than for the video's own sake.
fn bot(r: &Value) -> bool {
    let s = &r["playabilityStatus"];
    s["status"] == "LOGIN_REQUIRED" && s["reason"].as_str().is_some_and(|r| r.contains("bot"))
}

/// The same, of the error that came of it.
pub fn took_for_bot(e: &str) -> bool {
    e.starts_with(REFUSED) && e.contains("not a bot")
}

fn live(r: &Value) -> bool {
    r["videoDetails"]["isLive"] == true
}

fn hls_url(r: &Value) -> Option<&str> {
    r["streamingData"]["hlsManifestUrl"].as_str()
}

fn captions(r: &Value) -> Vec<Caption> {
    r["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| Some(Caption { name: text(&c["name"]), lang: str_at(&c["languageCode"]), url: format!("{}&fmt=vtt", c["baseUrl"].as_str()?) }))
        .collect()
}

fn streams(r: &Value) -> anyhow::Result<Streams> {
    let formats = r["streamingData"]["adaptiveFormats"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut videos: Vec<VideoStream> = formats
        .iter()
        .filter_map(|f| {
            let mime = f["mimeType"].as_str()?;
            let codec = ["avc1", "vp9", "av01"].into_iter().find(|c| mime.contains(c))?;
            Some(VideoStream { url: f["url"].as_str()?.to_owned(), height: quality(f["width"].as_u64().unwrap_or(0) as u32, f["height"].as_u64()? as u32), fps: f["fps"].as_u64().unwrap_or(30) as u32, codec: codec.to_owned(), size: bytes(f) })
        })
        .collect();
    videos.sort_by_key(|v| std::cmp::Reverse((v.height, v.fps)));    anyhow::ensure!(!videos.is_empty(), "no video streams");
    let audio = audio_tracks(formats);
    anyhow::ensure!(!audio.is_empty(), "no audio stream");
    let upright = formats.iter().find_map(|f| Some(f["height"].as_u64()? > f["width"].as_u64()?)).unwrap_or(false);
    let secs = r["videoDetails"]["lengthSeconds"].as_str().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    Ok(Streams {
        videos,
        audio,
        captions: captions(r),
        short: upright && (1..=180).contains(&secs),
        hls: hls_url(r).map(str::to_owned),
    })
}

/// The last "load more" token in `v`: the one for the list itself (comment threads' reply
/// tokens and tab tokens come before it).
pub(crate) fn cont(v: &Value) -> Option<String> {
    let mut token = None;
    walk(v, &mut |k, v| {
        if k == "continuationItemRenderer"
            && let Some(t) = v.pointer("/continuationEndpoint/continuationCommand/token").and_then(Value::as_str)
        {
            token = Some(t.to_owned());
        }
    });
    token
}

/// Every object in `v`, depth first, with the key it sits under.
pub(crate) fn walk<'a>(v: &'a Value, f: &mut impl FnMut(&str, &'a Value)) {
    match v {
        Value::Object(m) => m.iter().for_each(|(k, x)| {
            f(k, x);
            walk(x, f)
        }),
        Value::Array(a) => a.iter().for_each(|x| walk(x, f)),
        _ => {}
    }
}

/// Runs, simpleText or a view model's content, as one string.
pub(crate) fn text(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str().or(v["content"].as_str()).or(v.as_str()) {
        return s.to_owned();
    }
    v["runs"].as_array().map(|r| r.iter().filter_map(|r| r["text"].as_str()).collect()).unwrap_or_default()
}

pub(crate) fn str_at(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

pub(crate) fn logged_out(r: &Value) -> bool {
    r["responseContext"]["mainAppWebResponseContext"]["loggedOut"] == true
}

fn account(r: &Value) -> Option<Account> {
    let mut out = None;
    walk(r, &mut |k, v| {
        if k == "activeAccountHeaderRenderer" && out.is_none() {
            let (name, handle) = (text(&v["accountName"]), text(&v["channelHandle"]));
            out = Some(Account { name: if name.is_empty() { handle.clone() } else { name }, handle, avatar: v["accountPhoto"]["thumbnails"].as_array().and_then(|t| t.last()).map(|t| str_at(&t["url"])).unwrap_or_default() }).filter(|a| !a.name.is_empty());
        }
    });
    out
}

/// Those who like the video of a watch page, and how many comments it has.
fn counts(r: &Value) -> (Option<u64>, String) {
    let (mut likes, mut comments) = (None, String::new());
    walk(r, &mut |k, v| match k {
        // "like this video along with 26,017 other people", or only "Like".
        "likeButtonViewModel" if likes.is_none() => {
            let says = v.pointer("/toggleButtonViewModel/toggleButtonViewModel/defaultButtonViewModel/buttonViewModel/accessibilityText").and_then(Value::as_str);
            likes = says.and_then(|s| s.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok());
        }
        "engagementPanelSectionListRenderer" if v["panelIdentifier"] == "engagement-panel-comments-section" => comments = text(&v["header"]["engagementPanelTitleHeaderRenderer"]["contextualInfo"]),
        _ => {}
    });
    (likes, comments)
}

/// Whether the account liked (or disliked) the video of a watch page, and follows its channel.
fn opinions(r: &Value) -> (Option<bool>, bool) {
    let (mut like, mut subscribed) = (None, None);
    walk(r, &mut |k, v| match k {
        "likeStatusEntity" if like.is_none() => like = v["likeStatus"].as_str(),
        "subscribeButtonRenderer" | "subscriptionStateEntity" if subscribed.is_none() => subscribed = v["subscribed"].as_bool(),
        _ => {}
    });
    (like.filter(|s| *s != "INDIFFERENT").map(|s| s == "LIKE"), subscribed == Some(true))
}

/// The id the web player makes up for each time a video is played.
pub(crate) fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let n = [(); 2].map(|_| std::collections::hash_map::RandomState::new().build_hasher().finish());
    (0..16).map(|i| ABC[(n[i / 8] >> (i % 8 * 8)) as usize & 63] as char).collect()
}

fn page(r: &Value) -> Page {
    Page { items: videos(r), cont: cont(r) }
}

/// The videos anywhere in a response: classic `videoRenderer`s (search) and
/// `lockupViewModel`s (related, channels), once each.
fn videos(r: &Value) -> Vec<Video> {
    let mut out: Vec<Video> = Vec::new();
    walk(r, &mut |k, v| {
        let video = match k {
            "videoRenderer" => from_renderer(v),
            "lockupViewModel" if v["contentType"] == "LOCKUP_CONTENT_TYPE_VIDEO" => from_lockup(v),
            _ => None,
        };
        if let Some(video) = video.filter(|n| !out.iter().any(|o| o.id == n.id)) {
            out.push(video);
        }
    });
    out
}

pub(crate) fn from_renderer(r: &Value) -> Option<Video> {
    let owner = &r["ownerText"]["runs"][0];
    let meta = [text(&r["shortViewCountText"]), text(&r["publishedTimeText"])];
    Some(Video {
        id: r["videoId"].as_str()?.to_owned(),
        title: text(&r["title"]),
        channel: str_at(&owner["text"]),
        channel_id: str_at(&owner["navigationEndpoint"]["browseEndpoint"]["browseId"]),
        avatar: str_at(&r["channelThumbnailSupportedRenderers"]["channelThumbnailWithLinkRenderer"]["thumbnail"]["thumbnails"][0]["url"]),
        length: if r["badges"].to_string().contains("LIVE_NOW") { "LIVE".into() } else { text(&r["lengthText"]) },
        meta: meta.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · "),
        short: r["navigationEndpoint"]["reelWatchEndpoint"].is_object(),
        ..Default::default()
    })
}

pub(crate) fn from_lockup(l: &Value) -> Option<Video> {
    let md = &l["metadata"]["lockupMetadataViewModel"];
    let rows = md["metadata"]["contentMetadataViewModel"]["metadataRows"].as_array()?;
    let parts = |i: usize| -> Vec<String> { rows.get(i).and_then(|r| r["metadataParts"].as_array()).map(|p| p.iter().map(|p| text(&p["text"])).collect()).unwrap_or_default() };
    // On a channel's own page the row with its name is left out.
    let named = rows.len() > 1;
    let avatar = &md["image"]["decoratedAvatarViewModel"];
    let mut length = String::new();
    walk(&l["contentImage"], &mut |k, v| {
        if k == "thumbnailBadgeViewModel" && length.is_empty() {
            length = if v["badgeStyle"] == "THUMBNAIL_OVERLAY_BADGE_STYLE_LIVE" { "LIVE".into() } else { str_at(&v["text"]) };
        }
    });
    Some(Video {
        id: l["contentId"].as_str()?.to_owned(),
        title: text(&md["title"]),
        channel: if named { parts(0).join(" · ") } else { String::new() },
        channel_id: str_at(&avatar["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"]["browseEndpoint"]["browseId"]),
        avatar: str_at(&avatar["avatar"]["avatarViewModel"]["image"]["sources"][0]["url"]),
        length,
        meta: parts(usize::from(named)).join(" · "),
        short: l["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"]["reelWatchEndpoint"].is_object(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_check_is_not_any_sign_in() {
        let r = |why: &str| json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": why}});
        let (asked, age) = ("Sign in to confirm you’re not a bot", "Sign in to confirm your age");
        assert!(bot(&r(asked)) && !bot(&r(age)));
        assert!(took_for_bot(&format!("{REFUSED}{asked}")) && !took_for_bot(&format!("{REFUSED}{age}")));
    }

    #[test]
    fn pictures_are_no_bigger_than_needed() {
        let v = Video { id: "x".into(), ..Default::default() };
        for (px, name, uv) in [(210.0, "mqdefault", 1.0), (450.0, "hqdefault", 0.875), (556.0, "sddefault", 0.875)] {
            let (url, part) = v.thumb_at(px);
            assert!(url.contains(name) && part.max.y == uv, "{px}: {url}");
        }
    }

    #[tokio::test]
    async fn a_request_turned_away_is_sent_once_more() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for status in ["403 Forbidden", "200 OK"] {
                let (mut s, _) = server.accept().unwrap();
                let _ = s.read(&mut [0; 4096]);
                write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            }
        });
        assert_eq!(send(reqwest::Client::new().post(url).body("a")).await.unwrap().status(), 200);
    }

    #[tokio::test]
    async fn an_answer_cut_off_is_asked_for_again_unless_it_writes() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for head in ["200 OK\r\nContent-Length: 7", "404 Not Found\r\nContent-Length: 0"] {
                let (mut s, _) = server.accept().unwrap();
                let _ = s.read(&mut [0; 4096]);
                write!(s, "HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").unwrap();
            }
        });
        let get = async || anyhow::Error::from(match reqwest::get(&url).await.unwrap().error_for_status() {
            Ok(r) => r.json::<Value>().await.unwrap_err(),
            Err(e) => e,
        });
        let cut = get().await;
        assert!(cut_off("browse", &cut) && !cut_off("comment/create_comment", &cut));
        assert!(!cut_off("browse", &get().await)); // an answer, if not a good one
    }

    #[test]
    fn both_list_shapes_parse_and_repeat_once() {
        let r = json!({"a": [
            {"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"runs": [{"text": "One"}]}, "lengthText": {"simpleText": "1:02"},
                "ownerText": {"runs": [{"text": "Chan", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC1"}}}]},
                "shortViewCountText": {"simpleText": "5 views"}, "publishedTimeText": {"simpleText": "1 day ago"}}},
            {"lockupViewModel": {"contentId": "bbbbbbbbbbb", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                "contentImage": {"thumbnailViewModel": {"overlays": [{"thumbnailBottomOverlayViewModel": {"badges": [{"thumbnailBadgeViewModel": {"text": "11:46"}}]}}]}},
                "metadata": {"lockupMetadataViewModel": {"title": {"content": "Two"}, "metadata": {"contentMetadataViewModel": {"metadataRows": [
                    {"metadataParts": [{"text": {"content": "Other"}}]}, {"metadataParts": [{"text": {"content": "10M"}}, {"text": {"content": "11mo ago"}}]}]}}}}}},
            {"lockupViewModel": {"contentId": "ccccccccccc", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO", "metadata": {"lockupMetadataViewModel": {"metadata": {"contentMetadataViewModel": {"metadataRows": [
                {"metadataParts": [{"text": {"content": "7K views"}}]}]}}}}}},
            {"lockupViewModel": {"contentId": "PLx", "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST"}},
            {"videoRenderer": {"videoId": "aaaaaaaaaaa"}},
            {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "next"}}}}
        ]});
        let p = page(&r);
        assert_eq!(p.cont.as_deref(), Some("next"));
        assert_eq!(p.items.len(), 3);
        assert_eq!((p.items[2].channel.as_str(), p.items[2].meta.as_str()), ("", "7K views"));
        let (a, b) = (&p.items[0], &p.items[1]);
        assert_eq!((a.title.as_str(), a.channel.as_str(), a.channel_id.as_str(), a.length.as_str(), a.meta.as_str()), ("One", "Chan", "UC1", "1:02", "5 views · 1 day ago"));
        assert_eq!((b.title.as_str(), b.channel.as_str(), b.length.as_str(), b.meta.as_str()), ("Two", "Other", "11:46", "10M · 11mo ago"));
    }

    #[test]
    fn reads_the_account_and_its_opinions() {
        let r = json!({"actions": [{"openPopupAction": {"popup": {"multiPageMenuRenderer": {"header": {"activeAccountHeaderRenderer": {
            "accountName": {"simpleText": "Someone"}, "channelHandle": {"simpleText": "@someone"}, "accountPhoto": {"thumbnails": [{"url": "s"}, {"url": "l"}]}}}}}}}]});
        let a = account(&r).unwrap();
        assert_eq!((a.name.as_str(), a.handle.as_str(), a.avatar.as_str()), ("Someone", "@someone", "l"));
        assert!(account(&json!({"actions": []})).is_none());

        let says = |s: &str, on: bool| opinions(&json!([{"likeButtonViewModel": {"likeStatusEntity": {"likeStatus": s}}}, {"subscribeButtonRenderer": {"subscribed": on}}]));
        assert_eq!([says("LIKE", true), says("DISLIKE", false), says("INDIFFERENT", false)], [(Some(true), true), (Some(false), false), (None, false)]);
        assert_eq!(opinions(&json!({})), (None, false));

        let page = |says: &str| json!({
            "a": {"likeButtonViewModel": {"likeButtonViewModel": {"toggleButtonViewModel": {"toggleButtonViewModel": {"defaultButtonViewModel": {"buttonViewModel": {"title": "26K", "accessibilityText": says}}}}}}},
            "engagementPanels": [{"engagementPanelSectionListRenderer": {"panelIdentifier": "engagement-panel-comments-section", "header": {"engagementPanelTitleHeaderRenderer": {"contextualInfo": {"runs": [{"text": "4.6K"}]}}}}}]});
        assert_eq!(counts(&page("like this video along with 26,017 other people")), (Some(26017), "4.6K".to_owned()));
        assert_eq!(counts(&page("Like")).0, None);

        assert!(nonce().len() == 16 && nonce() != nonce());
    }

    /// Asks YouTube: `MEETUBE_DATA=<some folder>/app.ron cargo test -- --ignored`, as it writes the session.
    #[ignore]
    #[tokio::test]
    async fn a_session_youtube_refuses_is_signed_out_and_the_answer_still_comes() {
        assert!(std::env::var_os("MEETUBE_DATA").is_some());
        let yt = Yt::new();
        assert!(yt.session.sign_in("SID=no; SAPISID=no/no; __Secure-3PAPISID=no/no") && Yt::new().session.signed_in());
        assert!(!yt.search("lofi", None, None).await.unwrap().items.is_empty());
        assert!(yt.rate("aqz-KE-bpKQ", Some(true)).await.is_err());
        // Not on the first word against it.
        assert!(yt.session.signed_in());
        assert!(yt.account().await.is_err());
        // Kept for the next start, all the same.
        assert!(!yt.session.signed_in() && Yt::new().session.signed_in());
    }

    /// Asks YouTube, over HTTP/3 alone.
    #[ignore]
    #[tokio::test]
    async fn streams_come_over_http3() {
        let yt = Yt::new();
        let visitor = yt.new_visitor().await.unwrap();
        let r = yt.over_quic("", yt.player_request("aqz-KE-bpKQ", &VISION, &visitor)).await.expect("an answer over UDP, and not that it is a bot");
        assert!(super::streams(&r).unwrap().pick(1080).is_some());
    }

    /// Asks YouTube as the account whose `session` is beside `MEETUBE_DATA`, and for the middle of what it gives.
    #[ignore]
    #[tokio::test]
    async fn an_account_has_streams() {
        let yt = Yt::new();
        let (cookies, authorization) = yt.session.headers().expect("a session");
        for over_tcp in [false, true] {
            *yt.quic.lock().unwrap() = over_tcp.then(Instant::now);
            let began = Instant::now();
            let s = yt.account_streams("aqz-KE-bpKQ", &cookies, &authorization).await.unwrap();
            println!("over TCP {over_tcp}: {} ms, {:?}, {} captions, HLS {}", began.elapsed().as_millis(), s.heights(), s.captions.len(), s.hls.is_some());
            for url in [&s.pick(2160).unwrap().url, &s.audio[0].url] {
                let r = yt.http.get(url).header("User-Agent", VISION_UA).header("Range", "bytes=5000000-5000099").send().await.unwrap();
                assert_eq!(r.status(), 206);
            }
            assert!(yt.hls(&s.hls.unwrap(), Vec::new()).await.is_ok_and(|s| !s.hls.unwrap_or_default().starts_with(GUEST)) || over_tcp);
        }
    }

    /// Asks YouTube: live now and made for kids, which visionOS is refused, and one it isn't.
    #[ignore]
    #[tokio::test]
    async fn live_videos_have_streams() {
        let yt = Yt::new();
        let mut kids = 0;
        for q in ["kids songs live cartoon", "church live service"] {
            for v in yt.search(q, Some("EgJAAQ=="), None).await.unwrap().items.iter().filter(|v| v.kind == Kind::Video).take(4) {
                let s = yt.streams(&v.id).await.unwrap_or_else(|e| panic!("{} {}: {e:#}", v.id, v.title));
                assert!(s.pick(1080).is_some() && !s.audio[0].url.is_empty());
                kids += u32::from(yt.player(&v.id, &VISION, yt.viewer().await.unwrap()).await.unwrap()["playabilityStatus"]["status"] == "UNPLAYABLE");
            }
        }
        assert!(kids > 0, "none of these was made for kids");
    }

    #[test]
    fn picks_h264_to_1080_vp9_above_and_opus() {
        let f = |itag: u64, codec: &str, h: u64, fps: u64| json!({"itag": itag, "mimeType": format!("video/x; codecs=\"{codec}\""), "width": h * 16 / 9, "height": h, "fps": fps, "url": format!("u{itag}")});
        let r = json!({"streamingData": {"adaptiveFormats": [f(315, "vp9", 2160, 60), f(401, "av01.0.12M.08", 2160, 60), f(299, "avc1.64002A", 1080, 60), f(303, "vp9", 1080, 60),
            f(137, "avc1.640028", 1080, 30), f(136, "avc1.4D401F", 720, 30), {"itag": 140, "url": "aac"}, {"itag": 251, "url": "opus", "approxDurationMs": "2500"}]},
            "captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [{"baseUrl": "c?v=1", "name": {"simpleText": "English"}, "languageCode": "en"}]}}});
        let s = streams(&r).unwrap();
        assert_eq!(s.pick(4320).unwrap().url, "u315");
        assert_eq!(s.pick(1080).unwrap().url, "u299");
        assert_eq!(s.pick(720).unwrap().url, "u136");
        assert_eq!(s.pick(144).unwrap().url, "u136"); // nothing that small: the smallest there is
        assert_eq!(s.heights(), [2160, 1080, 720]);
        assert_eq!(s.audio(None, "", false).url, "opus");
        assert_eq!(s.captions[0].url, "c?v=1&fmt=vtt");
    }

    #[test]
    fn quality_is_named_as_youtube_does() {
        let sizes = [(1920, 1080), (3840, 2160), (854, 480), (426, 240), (256, 144), (1440, 1080), (2560, 1066), (1920, 800), (1080, 1920), (720, 1280)];
        assert_eq!(sizes.map(|(w, h)| quality(w, h)), [1080, 2160, 480, 240, 144, 1080, 1440, 1080, 1080, 720]);
    }

    #[test]
    fn a_dubbed_video_starts_in_its_own_language() {
        // As YouTube answers for a dubbed video: the dubs first, the original last.
        let f = |itag: u64, id: &str, kind: &str, drc: bool| json!({"itag": itag, "url": format!("{itag}{}?xtags=acont%3D{kind}%3Alang%3Dx&a=1", if drc { "drc" } else { "" }), "isDrc": drc, "loudnessDb": 1.5, "audioTrack": {"id": id, "displayName": id, "audioIsDefault": kind == "original"}});
        let r = json!({"streamingData": {"adaptiveFormats": [{"itag": 136, "mimeType": "video/mp4; codecs=\"avc1\"", "height": 720, "url": "v"},
            f(249, "ar.3", "dubbed", false), f(251, "ar.3", "dubbed", false), f(251, "fr.10", "dubbed-auto", false), f(251, "en-US.4", "original", true), f(251, "en-US.4", "original", false)]}});
        let s = streams(&r).unwrap();
        assert_eq!(s.audio.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["en-US.4", "ar.3", "fr.10"]);
        let id = |picked, lang, auto| s.audio(picked, lang, auto).id.as_str();
        assert_eq!([id(None, "", true), id(None, "ar", false), id(None, "fr", false), id(None, "fr", true), id(None, "de", true), id(Some("fr.10"), "ar", false)], ["en-US.4", "ar.3", "en-US.4", "fr.10", "en-US.4", "fr.10"]);
        assert!(s.audio[0].url.starts_with("251?") && s.audio[1].small_url.starts_with("249?") && s.audio[0].loudness == 1.5);
    }

    #[test]
    fn reads_hls_master_as_video_and_audio_pairs() {
        // Trimmed from a real visionOS master playlist (Dec 2026), CRLF line ends and all.
        let m = "#EXTM3U\r\n\
            #EXT-X-MEDIA:URI=\"a233\",TYPE=AUDIO,GROUP-ID=\"233\",NAME=\"Default\",DEFAULT=YES\r\n\
            #EXT-X-MEDIA:URI=\"a234\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"Default\",DEFAULT=YES\r\n\
            #EXT-X-STREAM-INF:BANDWIDTH=310508,CODECS=\"avc1.4D4015,mp4a.40.5\",RESOLUTION=426x240,FRAME-RATE=30,AUDIO=\"233\"\r\nv240\r\n\
            #EXT-X-STREAM-INF:BANDWIDTH=7206106,CODECS=\"avc1.64002A,mp4a.40.2\",RESOLUTION=1920x1080,FRAME-RATE=60,AUDIO=\"234\",CLOSED-CAPTIONS=NONE\r\nv1080h\r\n\
            #EXT-X-STREAM-INF:BANDWIDTH=5511180,CODECS=\"vp09.00.41.08,mp4a.40.2\",RESOLUTION=1920x1080,FRAME-RATE=60,AUDIO=\"234\"\r\nv1080v\r\n\
            #EXT-X-STREAM-INF:BANDWIDTH=27993679,CODECS=\"vp09.00.51.08,mp4a.40.2\",RESOLUTION=3840x2160,FRAME-RATE=60,AUDIO=\"234\"\r\nv2160\r\n";
        let s = hls_streams(m).unwrap();
        assert_eq!(s.heights(), [2160, 1080, 240]);
        assert_eq!(s.audio(None, "", false).url, "a234");
        // A dubbed one: no track is the default, and the original comes last.
        let dubbed = m.replace("#EXTM3U\r\n", "#EXTM3U\r\n#EXT-X-MEDIA:URI=\"ar234\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"Arabic - dubbed\",YT-EXT-AUDIO-CONTENT-ID=\"ar.3\",DEFAULT=NO\r\n").replace("NAME=\"Default\",DEFAULT=YES", "NAME=\"American English - original\",YT-EXT-AUDIO-CONTENT-ID=\"en-US.4\",YT-EXT-ABSOLUTE-LOUDNESS=-12.340,DEFAULT=NO");
        let d = hls_streams(&dubbed).unwrap();
        let own = d.audio(None, "", false);
        assert_eq!((own.url.as_str(), own.small_url.as_str(), d.audio(None, "ar", false).url.as_str()), ("a234", "a233", "ar234"));
        assert!((own.loudness - 1.66).abs() < 1e-9);
        assert_eq!(s.pick(4320).unwrap().url, "v2160");
        assert_eq!(s.pick(1080).unwrap().url, "v1080h");
        assert_eq!(s.pick(720).unwrap().url, "v240");
        assert!(s.hls.is_none());
    }
}
