//! YouTube Music for MeeTune: its pages, search, radio and lyrics. The requests are the ones
//! music.youtube.com makes, the way ytm-rs (now Aeri) by @grapedjuice asks them.

use std::time::Duration;

use serde_json::{Value, json};

use crate::yt::{WEB_UA, Yt, cont, cut_off, logged_out, send, str_at, text, walk};

const ORIGIN: &str = "https://music.youtube.com";
/// About as many songs of a long list as are put in the queue.
const QUEUE_MAX: usize = 1000;
const VERSION: &str = "1.20261201.01.00";
/// What a search can be narrowed to, and YouTube's names for it. The first is everything.
pub const FILTERS: [(&str, &str); 6] = [("All", ""), ("Songs", "II"), ("Videos", "IQ"), ("Albums", "IY"), ("Artists", "Ig"), ("Playlists", "Io")];

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub album_id: String,
    /// "3:22".
    pub length: String,
    pub pic: String,
    pub liked: bool,
}

/// An album, a playlist or an artist: something that opens a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub id: String,
    pub params: String,
    pub title: String,
    pub sub: String,
    pub pic: String,
    /// The playlist its play button plays.
    pub play: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Song(Song),
    Card(Card),
    /// A mood or a genre: a name and its colour.
    Mood(Card, u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shape {
    /// Pictures side by side, moving sideways.
    #[default]
    Strip,
    /// Pictures in rows, as many as fit.
    Grid,
    /// Songs side by side in columns.
    Columns,
    /// Songs one under the other.
    List,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    pub title: String,
    /// The page its title leads to: id and params.
    pub more: Option<(String, String)>,
    pub items: Vec<Item>,
    pub shape: Shape,
}

/// The top of an album, a playlist or an artist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub title: String,
    pub sub: String,
    /// Whose it is, and their page.
    pub by: (String, String),
    pub pic: String,
    pub play: String,
    /// An artist's channel, and whether the account is subscribed.
    pub channel: String,
    pub subscribed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub head: Option<Head>,
    /// What Home can be narrowed to: names and params.
    pub chips: Vec<(String, String)>,
    pub shelves: Vec<Shelf>,
    pub next: Option<String>,
}

impl Page {
    /// What came next goes on where this ended.
    pub fn append(&mut self, more: Page) {
        for s in more.shelves {
            match self.shelves.last_mut() {
                // More of the same list has no title of its own.
                Some(last) if s.title.is_empty() && last.shape == s.shape => last.items.extend(s.items),
                _ => self.shelves.push(s),
            }
        }
        self.next = more.next;
    }
}

impl Yt {
    /// YouTube Music's answer, to the account when there is one and it is taken.
    async fn music(&self, endpoint: &str, body: Value) -> anyhow::Result<Value> {
        self.music_in(crate::lang::hl(), endpoint, body).await
    }

    async fn music_in(&self, hl: &str, endpoint: &str, mut body: Value) -> anyhow::Result<Value> {
        let mut client = json!({"clientName": "WEB_REMIX", "clientVersion": VERSION, "hl": hl, "gl": "US"});
        let visitor = self.visitor().await?;
        client["visitorData"] = visitor.into();
        body["context"] = json!({"client": client});
        match self.music_once(endpoint, &body, visitor).await {
            Err(e) if cut_off(endpoint, &e) => self.music_once(endpoint, &body, visitor).await,
            r => r,
        }
    }

    async fn music_once(&self, endpoint: &str, body: &Value, visitor: &str) -> anyhow::Result<Value> {
        let req = || self.http.post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false")).header("X-Youtube-Client-Name", "67").header("X-Youtube-Client-Version", VERSION).header("X-Goog-Visitor-Id", visitor).json(body);
        if let Some((cookies, authorization)) = self.session.headers_for(ORIGIN) {
            let r = self.signed(req(), ORIGIN, &cookies, &authorization).await?;
            if r.status().is_success() {
                let r = r.json().await?;
                if !logged_out(&r) {
                    return Ok(r);
                }
            }
            // The rest of the app finds out whether the session is over; music goes on without it.
            log::warn!("{endpoint}: YouTube Music didn't take the session");
            // Without it these are only an invitation to sign in.
            if body["browseId"].as_str().is_some_and(|id| ["FEmusic_liked", "FEmusic_library", "FEmusic_history"].iter().any(|p| id.starts_with(p))) {
                anyhow::bail!("YouTube Music didn't take the session");
            }
        }
        Ok(send(req().header("User-Agent", WEB_UA).header("Origin", ORIGIN).timeout(Duration::from_secs(10))).await?.error_for_status()?.json().await?)
    }

    pub async fn music_page(&self, id: &str, params: &str) -> anyhow::Result<Page> {
        let mut body = json!({"browseId": id});
        if !params.is_empty() {
            body["params"] = params.into();
        }
        Ok(page(&self.music("browse", body).await?))
    }

    /// `filter` is an index of [`FILTERS`].
    pub async fn music_search(&self, q: &str, filter: usize) -> anyhow::Result<Page> {
        let mut body = json!({"query": q});
        if filter > 0 {
            body["params"] = format!("EgWKAQ{}AWoKEAkQBRAKEAMQBA%3D%3D", FILTERS[filter].1).into();
        }
        Ok(page(&self.music("search", body).await?))
    }

    /// More of a page of `endpoint`: "browse" or "search".
    pub async fn music_more(&self, endpoint: &str, token: &str) -> anyhow::Result<Page> {
        Ok(page(&self.music(endpoint, json!({"continuation": token})).await?))
    }

    pub async fn music_suggest(&self, q: &str) -> anyhow::Result<Vec<String>> {
        let r = self.music("music/get_search_suggestions", json!({"input": q})).await?;
        let mut out = Vec::new();
        walk(&r, &mut |k, v| {
            if k == "searchSuggestionRenderer" || k == "historySuggestionRenderer" {
                out.push(text(&v["suggestion"]));
            }
        });
        Ok(out)
    }

    /// The songs of a playlist or an album ("RDAMVM" and a song's id is its radio), as they are to
    /// be played.
    pub async fn music_queue(&self, song: &str, list: &str) -> anyhow::Result<Vec<Song>> {
        let mut body = json!({"playlistId": list, "isAudioOnly": true});
        if !song.is_empty() {
            body["videoId"] = song.into();
        }
        let (mut out, mut next) = queue(&self.music("next", body).await?);
        // A list comes in parts; a radio only ever goes on, and is asked for again.
        while let Some(t) = next.take().filter(|_| out.len() < QUEUE_MAX) {
            let (more, after) = queue(&self.music("next", json!({"continuation": t})).await?);
            if more.is_empty() {
                break;
            }
            out.extend(more);
            next = after;
        }
        Ok(out)
    }

    /// A song's lines and when each is sung, from LRCLIB. Empty when it has none.
    pub async fn lyrics(&self, song: &Song, secs: f64) -> anyhow::Result<Vec<(f64, String)>> {
        // Other languages may have the artist's name translated, and lyrics are filed under the real one.
        let real = match crate::lang::hl() {
            "en" => None,
            _ => self.music_in("en", "next", json!({"videoId": song.id})).await.ok().and_then(|r| queue(&r).0.into_iter().find(|s| s.id == song.id)),
        };
        let song = real.as_ref().unwrap_or(song);
        let req = self.http.get("https://lrclib.net/api/search").query(&[("track_name", plain(&song.title)), ("artist_name", song.artist.split([',', '&']).next().unwrap_or_default().trim())]).header("User-Agent", WEB_UA);
        let r: Value = req.timeout(Duration::from_secs(10)).send().await?.error_for_status()?.json().await?;
        let off = |v: &Value| (v["duration"].as_f64().unwrap_or(f64::MAX) - secs).abs();
        // Another cut of the song would run ahead of it, or behind.
        let near = r.as_array().into_iter().flatten().filter(|v| v["syncedLyrics"].is_string() && (secs == 0.0 || off(v) < 4.0));
        Ok(near.min_by(|a, b| off(a).total_cmp(&off(b))).map(|v| lrc(v["syncedLyrics"].as_str().unwrap_or_default())).unwrap_or_default())
    }

    /// A cover's colours, a few pixels' worth.
    pub async fn cover_colours(&self, pic: &str) -> anyhow::Result<egui::ColorImage> {
        let bytes = self.http.get(crate::covers::sized(pic, 88.0)).timeout(Duration::from_secs(8)).send().await?.error_for_status()?.bytes().await?;
        let img = image::load_from_memory(&bytes)?.resize_exact(16, 9, image::imageops::FilterType::Triangle).to_rgba8();
        Ok(egui::ColorImage::from_rgba_unmultiplied([16, 9], img.as_raw()))
    }
}

/// A title without its "(Official Video)" or "[4K]", which no lyrics are filed under.
fn plain(title: &str) -> &str {
    let end = title.find(['(', '[']).filter(|&i| i > 0).unwrap_or(title.len());
    title[..end].trim()
}

fn lrc(s: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    for line in s.lines() {
        let (mut rest, mut at) = (line.trim(), Vec::new());
        while let Some((stamp, r)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            rest = r.trim();
            if let Some((m, s)) = stamp.split_once(':')
                && let (Ok(m), Ok(s)) = (m.parse::<f64>(), s.parse::<f64>())
            {
                at.push(m * 60.0 + s);
                at.retain(|t| t.is_finite() && *t >= 0.0);
            }
        }
        out.extend(at.into_iter().map(|t| (t, rest.to_owned())));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

const BROWSE: &str = "/navigationEndpoint/browseEndpoint";

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// The largest picture under `v`, in the form `covers::sized` can ask any size of.
fn pic(v: &Value) -> String {
    let mut out = String::new();
    walk(v, &mut |k, t| {
        if k == "thumbnails"
            && out.is_empty()
            && let Some(u) = t.as_array().and_then(|t| t.last()).and_then(|t| t["url"].as_str())
        {
            let hosted = u.starts_with("https://yt3.") || u.starts_with("https://lh3.");
            out = u.rfind("=w").or_else(|| u.rfind("=s")).filter(|_| hosted).map_or_else(|| u.to_owned(), |i| format!("{}=s544", &u[..i]));
        }
    });
    out
}

/// The playlist the play button under `v` plays.
fn play(v: &Value) -> String {
    let mut out = String::new();
    walk(v, &mut |k, b| {
        if k == "playNavigationEndpoint" && out.is_empty() {
            out = str_at(if b["watchPlaylistEndpoint"].is_object() { &b["watchPlaylistEndpoint"]["playlistId"] } else { &b["watchEndpoint"]["playlistId"] });
        }
    });
    out
}

/// `s` when it is a length such as "3:20", which Indonesian writes "3.20".
fn time(s: &str) -> Option<String> {
    let mut parts = s.split([':', '.']);
    let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    let first = parts.next().is_some_and(|p| !p.is_empty() && digits(p));
    (first && s.contains([':', '.']) && parts.all(|p| p.len() == 2 && digits(p))).then(|| s.replace('.', ":"))
}

/// "Song", "Video" and "Episode" in every language of the app.
#[rustfmt::skip]
const KINDS: &[&str] = &[
    "Song", "Video", "Episode", "Titel", "Folge", "Canción", "Vídeo", "Episodio", "Titre", "Vidéo", "Épisode", "Lagu", "Brano", "Puntata", "Utwór", "Film", "Odcinek",
    "Música", "Episódio", "Melodie", "Videoclip", "Episod", "Şarkı", "Bölüm", "Bài hát", "Tập podcast", "Композиция", "Видео", "Выпуск", "Пісня", "Відео", "Серія",
    "गाना", "वीडियो", "एपिसोड", "曲", "動画", "エピソード", "노래", "동영상", "에피소드", "歌曲", "视频", "分集", "影片", "單集",
];

/// Whether `s` says how often a song was played. Only English has the word at its end, elsewhere the number tells.
fn is_count(s: &str, hl: &str) -> bool {
    if hl == "en" { s.ends_with(" plays") || s.ends_with(" views") } else { s.contains(|c: char| c.is_ascii_digit()) }
}

/// Fills in who made `s`, its album and its length, from texts like "Song • The Weeknd • 3:20".
fn credits<'a>(s: &mut Song, texts: impl Iterator<Item = &'a Value>) {
    let mut unlinked = String::new();
    for part in texts.flat_map(|t| list(&t["runs"]).split(|r| r["text"].as_str().is_some_and(|t| t.trim() == "•"))) {
        let words: String = part.iter().filter_map(|r| r["text"].as_str()).collect();
        let id = part.iter().find_map(|r| r.pointer(BROWSE)?["browseId"].as_str()).unwrap_or_default();
        if let Some(t) = time(&words) {
            s.length = t;
        } else if id.starts_with("MPRE") {
            s.album_id = id.to_owned();
        } else if s.artist.is_empty() && id.starts_with("UC") {
            (s.artist, s.artist_id) = (words, id.to_owned());
        } else if unlinked.is_empty() && !words.is_empty() && !KINDS.contains(&words.as_str()) && !is_count(&words, crate::lang::hl()) {
            unlinked = words;
        }
    }
    if s.artist.is_empty() {
        s.artist = unlinked;
    }
}

fn card(v: &Value, title: String, sub: String, to: &Value) -> Option<Item> {
    let id = str_at(&to["browseId"]);
    (!id.is_empty() && !title.is_empty()).then(|| Item::Card(Card { id, params: str_at(&to["params"]), title, sub, pic: pic(&v["thumbnail"]), play: play(&v["overlay"]) }))
}

/// Whether the account likes what `v` is about.
fn liked(v: &Value) -> bool {
    let mut on = false;
    walk(v, &mut |k, b| on |= k == "likeButtonRenderer" && b["likeStatus"] == "LIKE");
    on
}

/// A row: a song, or in a search also an artist, an album or a playlist.
fn row(v: &Value) -> Option<Item> {
    let cols: Vec<&Value> = list(&v["flexColumns"]).iter().map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"]).collect();
    let name = *cols.first()?;
    let id = v["playlistItemData"]["videoId"].as_str().or_else(|| name["runs"][0]["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str());
    // Gone, or not to be had here: it wouldn't play.
    if v["musicItemRendererDisplayPolicy"].as_str().is_some_and(|p| p.contains("GREY_OUT")) {
        return None;
    }
    let Some(id) = id else {
        let sub = cols[1..].iter().map(|c| text(c)).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" • ");
        return card(v, text(name), sub, v.pointer(BROWSE)?);
    };
    let mut s = Song { id: id.to_owned(), title: text(name), pic: pic(&v["thumbnail"]), liked: liked(&v["menu"]), ..Default::default() };
    credits(&mut s, cols[1..].iter().copied().chain(list(&v["fixedColumns"]).iter().map(|c| &c["musicResponsiveListItemFixedColumnRenderer"]["text"])));
    Some(Item::Song(s))
}

fn item(v: &Value) -> Option<Item> {
    let (kind, v) = v.as_object()?.iter().find(|(k, _)| k.starts_with("music"))?;
    match kind.as_str() {
        "musicResponsiveListItemRenderer" => row(v),
        "musicTwoRowItemRenderer" => {
            let (title, nav) = (text(&v["title"]), &v["navigationEndpoint"]);
            if let Some(id) = nav["watchEndpoint"]["videoId"].as_str() {
                let mut s = Song { id: id.to_owned(), title, pic: pic(&v["thumbnailRenderer"]), ..Default::default() };
                credits(&mut s, std::iter::once(&v["subtitle"]));
                return Some(Item::Song(s));
            }
            match card(v, title, text(&v["subtitle"]), &nav["browseEndpoint"])? {
                Item::Card(c) => Some(Item::Card(Card { pic: pic(&v["thumbnailRenderer"]), play: play(&v["thumbnailOverlay"]), ..c })),
                other => Some(other),
            }
        }
        // An episode of a podcast.
        "musicMultiRowListItemRenderer" => {
            let mut s = Song { id: str_at(&v["onTap"]["watchEndpoint"]["videoId"]), title: text(&v["title"]), pic: pic(&v["thumbnail"]), ..Default::default() };
            credits(&mut s, std::iter::once(&v["subtitle"]));
            (!s.id.is_empty()).then_some(Item::Song(s))
        }
        "musicNavigationButtonRenderer" => {
            let to = &v["clickCommand"]["browseEndpoint"];
            let c = Card { id: str_at(&to["browseId"]), params: str_at(&to["params"]), title: text(&v["buttonText"]), ..Default::default() };
            (!c.id.is_empty()).then(|| Item::Mood(c, v["solid"]["leftStripeColor"].as_u64().unwrap_or(0) as u32))
        }
        _ => None,
    }
}

fn shelves(v: &Value, out: &mut Page) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| shelves(x, out)),
        Value::Object(m) => {
            for (k, v) in m {
                let mut s = Shelf::default();
                match k.as_str() {
                    "musicCarouselShelfRenderer" => {
                        let head = &v["header"]["musicCarouselShelfBasicHeaderRenderer"];
                        s.title = text(&head["title"]);
                        s.more = more(&head["title"]["runs"][0]["navigationEndpoint"]);
                    }
                    "musicShelfRenderer" | "musicPlaylistShelfRenderer" | "musicShelfContinuation" | "musicPlaylistShelfContinuation" => {
                        s.title = text(&v["title"]);
                        s.more = more(&v["title"]["runs"][0]["navigationEndpoint"]).or_else(|| more(&v["bottomEndpoint"]));
                        s.shape = Shape::List;
                    }
                    "gridRenderer" | "gridContinuation" => {
                        s.title = text(&v["header"]["gridHeaderRenderer"]["title"]);
                        s.shape = Shape::Grid;
                    }
                    "appendContinuationItemsAction" => s.shape = Shape::List,
                    // A search has each of its finds in a section of its own.
                    "itemSectionRenderer" if list(&v["contents"]).iter().any(|c| c["musicResponsiveListItemRenderer"].is_object()) => s.shape = Shape::List,
                    // A search's best match, with its picture, over what belongs to it.
                    "musicCardShelfRenderer" => {
                        s.shape = Shape::List;
                        let nav = if v["onTap"].is_object() { &v["onTap"] } else { &v["title"]["runs"][0]["navigationEndpoint"] };
                        let (title, id) = (text(&v["title"]), str_at(&nav["watchEndpoint"]["videoId"]));
                        if id.is_empty() {
                            s.items.extend(card(v, title, text(&v["subtitle"]), &nav["browseEndpoint"]));
                        } else {
                            let mut song = Song { id, title, pic: pic(&v["thumbnail"]), ..Default::default() };
                            credits(&mut song, std::iter::once(&v["subtitle"]));
                            s.items.push(Item::Song(song));
                        }
                    }
                    "nextContinuationData" => {
                        out.next = v["continuation"].as_str().map(str::to_owned).or(out.next.take());
                        continue;
                    }
                    "header" | "menu" | "responseContext" => continue,
                    _ => {
                        shelves(v, out);
                        continue;
                    }
                }
                let items = [&v["contents"], &v["items"], &v["continuationItems"]];
                s.items.extend(items.into_iter().flat_map(list).filter_map(item));
                if s.shape == Shape::Strip && s.items.iter().all(|i| matches!(i, Item::Song(_))) && list(&v["contents"]).iter().any(|c| c["musicResponsiveListItemRenderer"].is_object()) {
                    s.shape = Shape::Columns;
                }
                // The songs under an artist don't say whose they are.
                if let Some(Item::Card(c)) = s.items.first().filter(|_| k == "musicCardShelfRenderer").cloned() {
                    for i in &mut s.items {
                        if let Item::Song(s) = i
                            && s.artist.is_empty()
                            && c.id.starts_with("UC")
                        {
                            (s.artist, s.artist_id) = (c.title.clone(), c.id.clone());
                        }
                    }
                }
                match out.shelves.last_mut().filter(|l| k == "itemSectionRenderer" && l.title.is_empty() && l.shape == Shape::List) {
                    Some(last) => last.items.extend(s.items),
                    None if !s.items.is_empty() => out.shelves.push(s),
                    None => {}
                }
                shelves(&v["continuations"], out);
            }
        }
        _ => {}
    }
}

fn more(nav: &Value) -> Option<(String, String)> {
    Some((nav["browseEndpoint"]["browseId"].as_str()?.to_owned(), str_at(&nav["browseEndpoint"]["params"])))
}

fn page(r: &Value) -> Page {
    let mut out = Page::default();
    walk(r, &mut |k, v| match k {
        "chipCloudChipRenderer" => {
            if let Some(p) = v.pointer("/navigationEndpoint/browseEndpoint/params").and_then(Value::as_str) {
                out.chips.push((text(&v["text"]), p.to_owned()));
            }
        }
        "musicResponsiveHeaderRenderer" | "musicImmersiveHeaderRenderer" | "musicVisualHeaderRenderer" | "musicDetailHeaderRenderer" if out.head.is_none() => {
            let by = &v["straplineTextOne"];
            let sub = &v["subscriptionButton"]["subscribeButtonRenderer"];
            let lines = [text(&v["subtitle"]), text(&v["secondSubtitle"]), text(&sub["longSubscriberCountText"])];
            out.head = Some(Head {
                title: text(&v["title"]),
                sub: lines.into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" • "),
                by: (text(by), str_at(&by["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"])),
                pic: pic(&v["thumbnail"]),
                play: play(&v["buttons"]),
                channel: str_at(&sub["channelId"]),
                subscribed: sub["subscribed"] == true,
            });
        }
        _ => {}
    });
    for part in ["contents", "continuationContents", "onResponseReceivedActions"] {
        // A page that goes on also repeats an empty frame of itself.
        shelves(&r[part], &mut out);
    }
    out.next = out.next.take().or_else(|| cont(r));
    // An album's songs come without its cover and, when they are all its artist's, without a name.
    if let Some(h) = &out.head
        && h.channel.is_empty()
    {
        for i in out.shelves.iter_mut().filter(|s| s.shape == Shape::List).flat_map(|s| &mut s.items) {
            if let Item::Song(s) = i {
                if s.pic.is_empty() {
                    s.pic = h.pic.clone();
                }
                if s.artist.is_empty() {
                    (s.artist, s.artist_id) = h.by.clone();
                }
            }
        }
    }
    out
}

/// The songs of a queue, and where it goes on.
fn queue(r: &Value) -> (Vec<Song>, Option<String>) {
    let (mut out, mut next) = (Vec::new(), None);
    walk(r, &mut |k, v| {
        if k != "playlistPanelRenderer" && k != "playlistPanelContinuation" {
            return;
        }
        next = v.pointer("/continuations/0/nextContinuationData/continuation").and_then(Value::as_str).map(str::to_owned);
        for v in list(&v["contents"]) {
            // One that is there as a song and as a video is in it once, as what the list has.
            let v = v.pointer("/playlistPanelVideoWrapperRenderer/primaryRenderer").unwrap_or(v);
            let v = &v["playlistPanelVideoRenderer"];
            let mut s = Song { id: str_at(&v["videoId"]), title: text(&v["title"]), pic: pic(&v["thumbnail"]), length: time(&text(&v["lengthText"])).unwrap_or_default(), liked: liked(&v["menu"]), ..Default::default() };
            credits(&mut s, std::iter::once(&v["longBylineText"]));
            if !s.id.is_empty() && !out.iter().any(|o: &Song| o.id == s.id) {
                out.push(s);
            }
        }
    });
    (out, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: &str, id: &str) -> Value {
        json!({"text": t, "navigationEndpoint": {"browseEndpoint": {"browseId": id}}})
    }

    fn line(cols: &[Value], id: &str) -> Value {
        let cols: Vec<Value> = cols.iter().map(|c| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": c}}})).collect();
        json!({"musicResponsiveListItemRenderer": {"flexColumns": cols, "playlistItemData": {"videoId": id}}})
    }

    #[test]
    fn a_page_is_its_shelves() {
        let dot = json!({"text": " • "});
        let cover = json!({"thumbnail": {"thumbnails": [{"url": "https://yt3.googleusercontent.com/a=w60-h60-l90-rj"}]}});
        let r = json!({
            "contents": {"sectionListRenderer": {"contents": [
                {"musicCarouselShelfRenderer": {
                    "header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"runs": [run("Quick picks", "VLx")]}}},
                    "contents": [line(&[json!([{"text": "A"}]), json!([{"text": "Song"}, dot, run("Who", "UC1"), dot, {"text": "3:20"}])], "a")]}},
                {"musicCarouselShelfRenderer": {"contents": [{"musicTwoRowItemRenderer": {
                    "title": {"runs": [{"text": "An album"}]}, "subtitle": {"runs": [{"text": "Album"}]}, "thumbnailRenderer": {"musicThumbnailRenderer": cover},
                    "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_1"}},
                    "thumbnailOverlay": {"x": {"playNavigationEndpoint": {"watchPlaylistEndpoint": {"playlistId": "OL1"}}}}}}]}}],
                "continuations": [{"nextContinuationData": {"continuation": "T"}}]}}
        });
        let mut p = page(&r);
        assert_eq!(p.shelves.iter().map(|s| s.shape).collect::<Vec<_>>(), [Shape::Columns, Shape::Strip]);
        assert_eq!((p.shelves[0].more.as_ref().unwrap().0.as_str(), p.next.as_deref()), ("VLx", Some("T")));
        assert_eq!(p.shelves[0].items[0], Item::Song(Song { id: "a".into(), title: "A".into(), artist: "Who".into(), artist_id: "UC1".into(), length: "3:20".into(), ..Default::default() }));
        let Item::Card(c) = &p.shelves[1].items[0] else { panic!() };
        assert_eq!((c.play.as_str(), c.pic.as_str()), ("OL1", "https://yt3.googleusercontent.com/a=s544"));
        p.append(Page { shelves: vec![Shelf { items: vec![Item::Card(c.clone())], ..Default::default() }], ..Default::default() });
        assert_eq!((p.shelves.len(), p.shelves[1].items.len(), p.next), (2, 2, None));
    }

    #[test]
    fn a_search_is_one_list_under_its_best_match() {
        let find = |t: &str| json!({"itemSectionRenderer": {"contents": [line(&[json!([{"text": t}]), json!([{"text": "Song"}, {"text": " • "}, run("Who", "UC1")])], t)]}});
        let top = json!({"musicCardShelfRenderer": {"title": {"runs": [{"text": "Best"}]}, "onTap": {"browseEndpoint": {"browseId": "UC2"}},
            "contents": [line(&[json!([{"text": "Hit"}]), json!([{"text": "Song"}, {"text": " • "}, {"text": "6:37"}]), json!([{"text": "5M plays"}])], "h")]}});
        let p = page(&json!({"contents": [top, find("a"), {"itemSectionRenderer": {"contents": [{"messageRenderer": {}}]}}, find("b")]}));
        let who: Vec<_> = p.shelves[0].items[1..].iter().map(|i| if let Item::Song(s) = i { (s.id.as_str(), s.artist.as_str(), s.length.as_str()) } else { panic!() }).collect();
        assert_eq!((p.shelves.len(), who), (1, vec![("h", "Best", "6:37"), ("a", "Who", ""), ("b", "Who", "")]));
    }

    #[test]
    fn an_albums_songs_take_its_cover_and_its_artist() {
        let r = json!({
            "contents": [{"musicResponsiveHeaderRenderer": {"title": {"runs": [{"text": "LP"}]}, "straplineTextOne": {"runs": [run("Who", "UC1")]},
                "thumbnail": {"thumbnails": [{"url": "https://yt3.ggpht.com/a=s60"}]}}},
                {"musicShelfRenderer": {"contents": [line(&[json!([{"text": "A"}]), json!([]), json!([{"text": "2M plays"}])], "a")]}}]
        });
        let p = page(&r);
        let Item::Song(s) = &p.shelves[0].items[0] else { panic!() };
        assert_eq!((s.artist.as_str(), s.pic.as_str()), ("Who", "https://yt3.ggpht.com/a=s544"));
    }

    #[test]
    fn a_queue_has_each_song_once_and_goes_on() {
        let song = |id: &str| json!({"playlistPanelVideoRenderer": {"videoId": id, "menu": {"likeButtonRenderer": {"likeStatus": if id == "b" { "LIKE" } else { "INDIFFERENT" }}}}});
        let r = json!({"playlistPanelRenderer": {
            "contents": [song("a"), {"playlistPanelVideoWrapperRenderer": {"primaryRenderer": song("b"), "counterpart": [{"counterpartRenderer": song("c")}]}}, song("a")],
            "continuations": [{"nextContinuationData": {"continuation": "T"}}]}});
        let (songs, next) = queue(&r);
        assert_eq!((songs.iter().map(|s| (s.id.as_str(), s.liked)).collect::<Vec<_>>(), next.as_deref()), (vec![("a", false), ("b", true)], Some("T")));
    }

    #[test]
    fn other_languages_are_read_too() {
        assert_eq!((time("6.10"), time("1.11.45"), time("3:20")), (Some("6:10".into()), Some("1:11:45".into()), Some("3:20".into())));
        assert_eq!((time("1.234"), time("2019"), time("3:20 x")), (None, None, None));
        assert!(is_count("716 просмотров", "ru") && is_count("조회수 716회", "ko") && !is_count("Дайте танк (!)", "ru"));
        assert!(is_count("3K plays", "en") && !is_count("Blink-182", "en"));
        let mut s = Song::default();
        credits(&mut s, [json!({"runs": [{"text": "Видео"}, {"text": " • "}, {"text": "Кино"}, {"text": " • "}, {"text": "4:46"}]})].iter());
        assert_eq!((s.artist.as_str(), s.length.as_str()), ("Кино", "4:46"));
    }

    #[test]
    fn lyrics_are_lines_in_time() {
        assert_eq!(lrc("[ar: Who]\n[00:12.50] One\n[01:02.00][00:01.00]Two\nno time\n[00:nan] x\n[-1:00] y"), [(1.0, "Two".to_owned()), (12.5, "One".into()), (62.0, "Two".into())]);
        assert_eq!((plain("Song (Official Video)"), plain("(What) Now")), ("Song", "(What) Now"));
    }

    /// Asks YouTube Music: `cargo test music_answers -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "asks YouTube"]
    async fn music_answers() {
        let yt = Yt::new();
        let home = yt.music_page("FEmusic_home", "").await.unwrap();
        println!("home {:?}, {} chips", home.shelves.iter().map(|s| (&s.title, s.shape, s.items.len())).collect::<Vec<_>>(), home.chips.len());
        assert!(!home.shelves.is_empty() && !home.chips.is_empty());
        let more = yt.music_more("browse", home.next.as_deref().unwrap()).await.unwrap();
        println!("more {:?}", more.shelves.iter().map(|s| (&s.title, s.items.len())).collect::<Vec<_>>());
        assert!(!more.shelves.is_empty());
        for (f, (name, _)) in FILTERS.iter().enumerate() {
            let p = yt.music_search("daft punk", f).await.unwrap();
            println!("{name}: {:?} {:?}", p.shelves.iter().map(|s| (&s.title, s.items.len())).collect::<Vec<_>>(), p.shelves[0].items[0]);
            if let Some(t) = p.next.filter(|_| f == 1) {
                assert!(!yt.music_more("search", &t).await.unwrap().shelves.is_empty());
            }
        }
        for id in ["FEmusic_explore", "FEmusic_moods_and_genres", "FEmusic_charts", "FEmusic_new_releases", "UC0WP5P-ufpRfjbNrmOWwLBQ", "VLRDCLAK5uy_kOeihDkxwRjMxrIyvzrY3K-iUiWeaxZhY"] {
            let p = yt.music_page(id, "").await.unwrap();
            println!("{id}: {:?} {:?}", p.head, p.shelves.iter().map(|s| (&s.title, s.shape, s.items.len(), &s.items[0])).collect::<Vec<_>>());
            assert!(!p.shelves.is_empty(), "{id}");
        }
        assert!(!yt.music_suggest("blind").await.unwrap().is_empty());
        let mut lists = Vec::new();
        for s in yt.music_search("best 500 songs", 5).await.unwrap().shelves {
            lists.extend(s.items.into_iter().filter_map(|i| if let Item::Card(c) = i { Some(c.id) } else { None }));
        }
        let mut sizes = Vec::new();
        for l in lists.iter().take(6) {
            sizes.push(yt.music_queue("", l.trim_start_matches("VL")).await.map_or(0, |q| q.len()));
        }
        println!("lists {sizes:?}");
        assert!(sizes.iter().any(|n| *n > 200), "a long list is all there: {sizes:?}");
        let radio = yt.music_queue("J7p4bzqLvCw", "RDAMVMJ7p4bzqLvCw").await.unwrap();
        println!("radio {} {:?}", radio.len(), radio[1]);
        assert!(radio.len() > 20 && !radio[1].artist.is_empty() && !radio[1].length.is_empty());
        assert!(yt.lyrics(&radio[0], 200.0).await.unwrap().len() > 10);
        assert!(yt.streams(&radio[1].id).await.unwrap().audio[0].url.starts_with("https"));
    }
}
