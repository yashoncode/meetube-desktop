//! InnerTube: the WEB client for lists, channels, comments and the watch page; the visionOS
//! client for streams. Plus SponsorBlock and Return YouTube Dislike.
//!
//! visionOS (Nov 2026) returns plain stream URLs for every format up to 4K, with neither a
//! signature to solve nor a PO token, as long as the request carries visitor data (without
//! it: LOGIN_REQUIRED, "confirm you're not a bot"). Mirrors yt-dlp's `visionos` client.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

const WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const WEB_VERSION: &str = "2.20261101.00.00";
pub const VISION_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
/// Search filter: sorted by views, uploaded this week. Home's topic chips.
pub const POPULAR_THIS_WEEK: &str = "CAMSAggD";

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub avatar: String,
    /// "12:34", empty for live.
    pub length: String,
    /// "1.2M views · 3 days ago".
    pub meta: String,
}

impl Video {
    /// 480x360 with black bars: show it with [`THUMB_UV`].
    pub fn thumb(&self) -> String {
        format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", self.id)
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
    pub description: String,
    pub related: Vec<Video>,
    /// Where the comments start, and how many there are ("5,243").
    pub comments: Option<String>,
    pub comment_count: String,
}

pub struct Comment {
    pub author: String,
    pub avatar: String,
    pub text: String,
    pub time: String,
    pub likes: String,
    pub replies: String,
}

pub struct Channel {
    pub title: String,
    pub avatar: String,
    pub banner: String,
    /// "@handle", "2.68M subscribers", "6.1K videos".
    pub meta: Vec<String>,
    pub videos: Page,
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
#[derive(Clone, Debug, PartialEq)]
pub struct VideoStream {
    pub url: String,
    pub height: u32,
    pub fps: u32,
    /// "avc1", "vp9" or "av01".
    pub codec: String,
}

pub struct Streams {
    /// Every rendition, tallest first.
    pub videos: Vec<VideoStream>,
    /// Opus (itag 251) where there is one, else AAC (140).
    pub audio_url: String,
    pub captions: Vec<Caption>,
    /// The same call's HLS master playlist, for networks that cut the direct links off at
    /// 1 MiB (HLS asks for a few seconds at a time). None once these streams are the HLS ones.
    pub hls: Option<String>,
}

impl Streams {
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
}

impl Yt {
    pub fn new() -> Self {
        let http = reqwest::Client::builder().gzip(true).connect_timeout(Duration::from_secs(8)).pool_idle_timeout(Duration::from_secs(90)).build().expect("an HTTP client");
        Self { http, visitor: Default::default() }
    }

    /// Visitor data and a warm connection, before the first click needs them.
    pub async fn warm(&self) {
        if let Err(e) = self.visitor().await {
            log::warn!("visitor data: {e:#}");
        }
    }

    async fn visitor(&self) -> anyhow::Result<&str> {
        let v = self
            .visitor
            .get_or_try_init(|| async {
                let r: Value = self.post("visitor_id", json!({"context": web_context("")})).await?;
                r["responseContext"]["visitorData"].as_str().map(str::to_owned).ok_or_else(|| anyhow::anyhow!("no visitor data"))
            })
            .await?;
        Ok(v)
    }

    async fn post(&self, endpoint: &str, body: Value) -> anyhow::Result<Value> {
        Ok(self
            .http
            .post(format!("https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false"))
            .header("User-Agent", WEB_UA)
            .header("Origin", "https://www.youtube.com")
            .timeout(Duration::from_secs(10))
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    async fn web(&self, endpoint: &str, mut body: Value) -> anyhow::Result<Value> {
        body["context"] = web_context(self.visitor().await?);
        self.post(endpoint, body).await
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
        let mut comment_count = String::new();
        walk(&r, &mut |k, v| match k {
            "itemSectionRenderer" if v["sectionIdentifier"] == "comment-item-section" => comments = cont(v),
            "commentsEntryPointHeaderRenderer" => comment_count = text(&v["commentCount"]),
            _ => {}
        });
        Ok(Watch {
            title: text(&primary["title"]),
            channel: text(&owner["title"]),
            channel_id: str_at(&owner["navigationEndpoint"]["browseEndpoint"]["browseId"]),
            avatar: owner["thumbnail"]["thumbnails"][0]["url"].as_str().unwrap_or_default().to_owned(),
            subs: text(&owner["subscriberCountText"]),
            views: text(&primary["viewCount"]["videoViewCountRenderer"]["viewCount"]),
            date: text(&primary["relativeDateText"]),
            description: text(&secondary["attributedDescription"]),
            related: videos(&r),
            comments,
            comment_count,
        })
    }

    /// A page of top-level comments, and where the next one starts.
    pub async fn comments(&self, token: &str) -> anyhow::Result<(Vec<Comment>, Option<String>)> {
        let r = self.web("next", json!({"continuation": token})).await?;
        let mut out = Vec::new();
        walk(&r, &mut |k, v| {
            if k == "commentEntityPayload" {
                let (p, a, t) = (&v["properties"], &v["author"], &v["toolbar"]);
                out.push(Comment {
                    author: str_at(&a["displayName"]),
                    avatar: str_at(&a["avatarThumbnailUrl"]),
                    text: str_at(&p["content"]["content"]),
                    time: str_at(&p["publishedTime"]),
                    likes: str_at(&t["likeCountNotliked"]),
                    replies: str_at(&t["replyCount"]),
                });
            }
        });
        Ok((out, cont(&r)))
    }

    /// A channel's header and its newest uploads.
    pub async fn channel(&self, id: &str) -> anyhow::Result<Channel> {
        let r = self.web("browse", json!({"browseId": id, "params": "EgZ2aWRlb3PyBgQKAjoA"})).await?;
        let mut h = &Value::Null;
        walk(&r, &mut |k, v| {
            if k == "pageHeaderViewModel" {
                h = v;
            }
        });
        let meta = h["metadata"]["contentMetadataViewModel"]["metadataRows"]
            .as_array()
            .map(|rows| rows.iter().flat_map(|r| r["metadataParts"].as_array().into_iter().flatten()).map(|p| text(&p["text"])).collect())
            .unwrap_or_default();
        let mut videos = page(&r);
        let title = text(&h["title"]["dynamicTextViewModel"]["text"]);
        for v in videos.items.iter_mut().filter(|v| v.channel.is_empty()) {
            (v.channel, v.channel_id) = (title.clone(), id.to_owned());
        }
        Ok(Channel {
            avatar: str_at(&h["image"]["decoratedAvatarViewModel"]["avatar"]["avatarViewModel"]["image"]["sources"][0]["url"]),
            banner: h["banner"]["imageBannerViewModel"]["image"]["sources"].as_array().and_then(|s| s.last()).map(|s| str_at(&s["url"])).unwrap_or_default(),
            title,
            meta,
            videos,
        })
    }

    /// The next page of a channel's videos.
    pub async fn browse_more(&self, token: &str) -> anyhow::Result<Page> {
        Ok(page(&self.web("browse", json!({"continuation": token})).await?))
    }

    pub async fn segments(&self, id: &str) -> anyhow::Result<Vec<Segment>> {
        let url = format!(r#"https://sponsor.ajay.app/api/skipSegments?videoID={id}&categories=["sponsor","selfpromo","interaction"]"#);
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

    pub async fn streams(&self, id: &str) -> anyhow::Result<Streams> {
        let visitor = self.visitor().await?;
        let body = json!({
            "context": {"client": {
                "clientName": "VISIONOS",
                "clientVersion": "1.02",
                "deviceMake": "Apple",
                "deviceModel": "RealityDevice17,1",
                "userAgent": VISION_UA,
                "osName": "visionOS",
                "osVersion": "26.5.23O471",
                "hl": "en",
                "gl": "US",
                "visitorData": visitor,
            }},
            "videoId": id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        });
        let r: Value = self
            .http
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("User-Agent", VISION_UA)
            .header("X-YouTube-Client-Name", "101")
            .header("X-YouTube-Client-Version", "1.02")
            .header("X-Goog-Visitor-Id", visitor)
            .header("Origin", "https://www.youtube.com")
            .timeout(Duration::from_secs(10))
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let status = &r["playabilityStatus"];
        anyhow::ensure!(status["status"] == "OK", "{}: {}", status["status"].as_str().unwrap_or("UNPLAYABLE"), status["reason"].as_str().unwrap_or("no reason given"));
        streams(&r)
    }

    /// The renditions of an HLS master playlist, as streams to play in place of the direct ones.
    pub async fn hls(&self, url: &str, captions: Vec<Caption>) -> anyhow::Result<Streams> {
        let master = self.http.get(url).header("User-Agent", VISION_UA).timeout(Duration::from_secs(10)).send().await?.error_for_status()?.text().await?;
        Ok(Streams { captions, ..hls_streams(&master)? })
    }
}

/// Each variant of YouTube's master playlist is the picture alone; the sound is an audio group
/// (`#EXT-X-MEDIA`) of its own, so a variant and its group play as a pair, like DASH.
fn hls_streams(master: &str) -> anyhow::Result<Streams> {
    let mut audio = HashMap::new();
    let mut videos = Vec::new();
    let mut lines = master.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if let Some(a) = line.strip_prefix("#EXT-X-MEDIA:").map(attrs) {
            if a.get("TYPE") == Some(&"AUDIO")
                && let (Some(g), Some(u)) = (a.get("GROUP-ID"), a.get("URI"))
            {
                audio.insert(g.to_string(), u.to_string());
            }
        } else if let Some(a) = line.strip_prefix("#EXT-X-STREAM-INF:").map(attrs) {
            let url = lines.next().unwrap_or_default();
            let height = a.get("RESOLUTION").and_then(|r| r.split_once('x')?.1.parse().ok());
            let codec = a.get("CODECS").and_then(|c| ["avc1", "vp09", "av01"].into_iter().find(|k| c.starts_with(k)));
            if let (Some(height), Some(codec), Some(group)) = (height, codec, a.get("AUDIO")) {
                let fps = a.get("FRAME-RATE").and_then(|f| f.parse::<f32>().ok()).unwrap_or(30.0).round() as u32;
                videos.push((VideoStream { url: url.to_owned(), height, fps, codec: codec.replace("vp09", "vp9") }, group.to_string()));
            }
        }
    }
    videos.sort_by_key(|(v, _)| std::cmp::Reverse((v.height, v.fps)));
    // The tallest variants carry the better of the audio groups (AAC over HE-AAC).
    let audio_url = videos.first().and_then(|(_, g)| audio.get(g)).cloned().ok_or_else(|| anyhow::anyhow!("no HLS streams"))?;
    Ok(Streams { videos: videos.into_iter().map(|(v, _)| v).collect(), audio_url, captions: Vec::new(), hls: None })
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
    json!({"client": {"clientName": "WEB", "clientVersion": WEB_VERSION, "hl": "en", "gl": "US", "visitorData": visitor}})
}

fn streams(r: &Value) -> anyhow::Result<Streams> {
    let formats = r["streamingData"]["adaptiveFormats"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut videos: Vec<VideoStream> = formats
        .iter()
        .filter_map(|f| {
            let mime = f["mimeType"].as_str()?;
            let codec = ["avc1", "vp9", "av01"].into_iter().find(|c| mime.contains(c))?;
            Some(VideoStream { url: f["url"].as_str()?.to_owned(), height: f["height"].as_u64()? as u32, fps: f["fps"].as_u64().unwrap_or(30) as u32, codec: codec.to_owned() })
        })
        .collect();
    videos.sort_by_key(|v| std::cmp::Reverse((v.height, v.fps)));    anyhow::ensure!(!videos.is_empty(), "no video streams");
    let audio = [251, 140].iter().find_map(|i| formats.iter().find(|f| f["itag"] == *i && f["url"].is_string())).ok_or_else(|| anyhow::anyhow!("no audio stream"))?;
    let captions = r["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| Some(Caption { name: text(&c["name"]), lang: str_at(&c["languageCode"]), url: format!("{}&fmt=vtt", c["baseUrl"].as_str()?) }))
        .collect();
    Ok(Streams {
        videos,
        audio_url: str_at(&audio["url"]),
        captions,
        hls: r["streamingData"]["hlsManifestUrl"].as_str().map(str::to_owned),
    })
}

/// The last "load more" token in `v`: the one for the list itself (comment threads' reply
/// tokens and tab tokens come before it).
fn cont(v: &Value) -> Option<String> {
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
fn walk<'a>(v: &'a Value, f: &mut impl FnMut(&str, &'a Value)) {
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
fn text(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str().or(v["content"].as_str()).or(v.as_str()) {
        return s.to_owned();
    }
    v["runs"].as_array().map(|r| r.iter().filter_map(|r| r["text"].as_str()).collect()).unwrap_or_default()
}

fn str_at(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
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

fn from_renderer(r: &Value) -> Option<Video> {
    let owner = &r["ownerText"]["runs"][0];
    let meta = [text(&r["shortViewCountText"]), text(&r["publishedTimeText"])];
    Some(Video {
        id: r["videoId"].as_str()?.to_owned(),
        title: text(&r["title"]),
        channel: str_at(&owner["text"]),
        channel_id: str_at(&owner["navigationEndpoint"]["browseEndpoint"]["browseId"]),
        avatar: str_at(&r["channelThumbnailSupportedRenderers"]["channelThumbnailWithLinkRenderer"]["thumbnail"]["thumbnails"][0]["url"]),
        length: text(&r["lengthText"]),
        meta: meta.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · "),
    })
}

fn from_lockup(l: &Value) -> Option<Video> {
    let md = &l["metadata"]["lockupMetadataViewModel"];
    let rows = md["metadata"]["contentMetadataViewModel"]["metadataRows"].as_array()?;
    let parts = |i: usize| -> Vec<String> { rows.get(i).and_then(|r| r["metadataParts"].as_array()).map(|p| p.iter().map(|p| text(&p["text"])).collect()).unwrap_or_default() };
    let avatar = &md["image"]["decoratedAvatarViewModel"];
    let mut length = String::new();
    walk(&l["contentImage"], &mut |k, v| {
        if k == "thumbnailBadgeViewModel" && length.is_empty() {
            length = str_at(&v["text"]);
        }
    });
    Some(Video {
        id: l["contentId"].as_str()?.to_owned(),
        title: text(&md["title"]),
        channel: parts(0).join(" · "),
        channel_id: str_at(&avatar["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"]["browseEndpoint"]["browseId"]),
        avatar: str_at(&avatar["avatar"]["avatarViewModel"]["image"]["sources"][0]["url"]),
        length,
        meta: parts(1).join(" · "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            {"lockupViewModel": {"contentId": "PLx", "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST"}},
            {"videoRenderer": {"videoId": "aaaaaaaaaaa"}},
            {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "next"}}}}
        ]});
        let p = page(&r);
        assert_eq!(p.cont.as_deref(), Some("next"));
        assert_eq!(p.items.len(), 2);
        let (a, b) = (&p.items[0], &p.items[1]);
        assert_eq!((a.title.as_str(), a.channel.as_str(), a.channel_id.as_str(), a.length.as_str(), a.meta.as_str()), ("One", "Chan", "UC1", "1:02", "5 views · 1 day ago"));
        assert_eq!((b.title.as_str(), b.channel.as_str(), b.length.as_str(), b.meta.as_str()), ("Two", "Other", "11:46", "10M · 11mo ago"));
    }

    #[test]
    fn picks_h264_to_1080_vp9_above_and_opus() {
        let f = |itag: u64, codec: &str, h: u64, fps: u64| json!({"itag": itag, "mimeType": format!("video/x; codecs=\"{codec}\""), "height": h, "fps": fps, "url": format!("u{itag}")});
        let r = json!({"streamingData": {"adaptiveFormats": [f(315, "vp9", 2160, 60), f(401, "av01.0.12M.08", 2160, 60), f(299, "avc1.64002A", 1080, 60), f(303, "vp9", 1080, 60),
            f(137, "avc1.640028", 1080, 30), f(136, "avc1.4D401F", 720, 30), {"itag": 140, "url": "aac"}, {"itag": 251, "url": "opus", "approxDurationMs": "2500"}]},
            "captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [{"baseUrl": "c?v=1", "name": {"simpleText": "English"}, "languageCode": "en"}]}}});
        let s = streams(&r).unwrap();
        assert_eq!(s.pick(4320).unwrap().url, "u315");
        assert_eq!(s.pick(1080).unwrap().url, "u299");
        assert_eq!(s.pick(720).unwrap().url, "u136");
        assert_eq!(s.pick(144).unwrap().url, "u136"); // nothing that small: the smallest there is
        assert_eq!(s.heights(), [2160, 1080, 720]);
        assert_eq!(s.audio_url, "opus");
        assert_eq!(s.captions[0].url, "c?v=1&fmt=vtt");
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
        assert_eq!(s.audio_url, "a234");
        assert_eq!(s.pick(4320).unwrap().url, "v2160");
        assert_eq!(s.pick(1080).unwrap().url, "v1080h");
        assert_eq!(s.pick(720).unwrap().url, "v240");
        assert!(s.hls.is_none());
    }
}
