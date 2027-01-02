//! InnerTube for browsing: search with filters and suggestions, channels with their tabs,
//! playlists and mixes. Unlike `yt::videos`, these lists hold channels and playlists too.

use std::time::Duration;

use serde_json::{Value, json};

use crate::yt::{Kind, Page, Video, Yt, cont, from_lockup, from_renderer, str_at, text, walk};

/// Search filters, as youtube.com has them: (name, value in the request).
pub const KINDS: [(&str, u8); 5] = [("Anything", 0), ("Videos", 1), ("Shorts", 9), ("Channels", 2), ("Playlists", 3)];
pub const DATES: [(&str, u8); 5] = [("Any time", 0), ("Today", 2), ("This week", 3), ("This month", 4), ("This year", 5)];
pub const LENGTHS: [(&str, u8); 4] = [("Any length", 0), ("Under 3 min", 4), ("3 to 20 min", 5), ("Over 20 min", 2)];
pub const ORDERS: [(&str, u8); 2] = [("Relevance", 0), ("Popularity", 3)];

/// Picks from [`KINDS`], [`DATES`], [`LENGTHS`] and [`ORDERS`], by place.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Filters(pub [usize; 4]);

impl Filters {
    pub fn shorts(&self) -> bool {
        self.0[0] == 2
    }

    /// The protobuf youtube.com sends: {1: order, 2: {1: date, 2: kind, 3: length}}, in base64.
    fn params(&self) -> String {
        let [kind, date, length, order] = self.0;
        let field = |n: u8, v: u8| if v == 0 { vec![] } else { vec![n << 3, v] };
        let inner = [field(1, DATES[date].1), field(2, KINDS[kind].1), field(3, LENGTHS[length].1)].concat();
        let mut out = field(1, ORDERS[order].1);
        if !inner.is_empty() {
            out.extend([0x12, inner.len() as u8]);
            out.extend(inner);
        }
        base64(&out)
    }
}

fn base64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = c.iter().fold(0u32, |n, &x| n << 8 | x as u32) << (8 * (3 - c.len()));
            (0..4).map(move |i| if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
        })
        .collect()
}

/// A titled row of cards; `playlist` is the one it shows, if it shows one.
#[derive(Default)]
pub struct Shelf {
    pub title: String,
    pub items: Vec<Video>,
    pub playlist: Option<String>,
}

#[derive(Default)]
pub struct Channel {
    pub id: String,
    pub title: String,
    pub avatar: String,
    pub banner: String,
    /// "@handle", "2.68M subscribers", "6.1K videos".
    pub meta: Vec<String>,
    /// (name, params) of the tabs that work here, and the one this is.
    pub tabs: Vec<(String, String)>,
    pub tab: usize,
    /// Asks for the About panel.
    pub about: Option<String>,
    /// Home's rows; the other tabs have a list instead.
    pub shelves: Vec<Shelf>,
    /// "Latest", "Popular" and "Oldest", each with its token.
    pub sorts: Vec<(String, String)>,
    pub page: Page,
}

#[derive(Default)]
pub struct About {
    pub description: String,
    /// Subscribers, views, videos, joined, country.
    pub facts: Vec<String>,
    /// (title, address without the scheme).
    pub links: Vec<(String, String)>,
}

pub struct Playlist {
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    /// "13 videos", "102,712 views".
    pub meta: Vec<String>,
    pub page: Page,
}

impl Yt {
    /// Search for anything. `more`: the next page of an earlier one.
    pub async fn find(&self, query: &str, filters: Filters, more: Option<&str>) -> anyhow::Result<Page> {
        let body = match more {
            Some(c) => json!({"continuation": c}),
            None => json!({"query": query, "params": filters.params()}),
        };
        Ok(page(&self.web("search", body).await?))
    }

    /// What YouTube's search field offers for `query`.
    pub async fn suggest(&self, query: &str) -> anyhow::Result<Vec<String>> {
        let v: Value = self.http.get("https://suggestqueries.google.com/complete/search").query(&[("client", "firefox"), ("ds", "yt"), ("hl", crate::lang::hl()), ("gl", "US"), ("oe", "utf-8"), ("q", query)]).timeout(Duration::from_secs(5)).send().await?.error_for_status()?.json().await?;
        Ok(v[1].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_owned)).collect())
    }

    /// A channel's tab (its `params`; Home without), or what `query` finds in the channel.
    /// `id` may be an "@handle".
    pub async fn channel(&self, id: &str, params: &str, query: Option<&str>) -> anyhow::Result<Channel> {
        let id = if id.starts_with('@') {
            let r = self.web("navigation/resolve_url", json!({"url": format!("https://www.youtube.com/{id}")})).await?;
            r["endpoint"]["browseEndpoint"]["browseId"].as_str().ok_or_else(|| anyhow::Error::msg(crate::trf!("There is no channel {}", id)))?.to_owned()
        } else {
            id.to_owned()
        };
        let mut body = json!({"browseId": id, "params": params});
        if let Some(q) = query {
            (body["query"], body["params"]) = (q.into(), "EgZzZWFyY2jyBgQKAloA".into());
        }
        channel(&self.web("browse", body).await?, id)
    }

    /// The account's Home, and the topics YouTube picked for it: their names, and where each starts.
    pub async fn home(&self) -> anyhow::Result<(Page, Vec<(String, String)>)> {
        let r = self.web("browse", json!({"browseId": "FEwhat_to_watch"})).await?;
        Ok((page(&r), topics(&r)))
    }

    /// More of any list `browse` gave: its next page, or the same in another order.
    pub async fn browse_more(&self, token: &str) -> anyhow::Result<Page> {
        Ok(page(&self.web("browse", json!({"continuation": token})).await?))
    }

    pub async fn about(&self, token: &str) -> anyhow::Result<About> {
        Ok(about(&self.web("browse", json!({"continuation": token})).await?))
    }

    /// A playlist, or a mix ("RD" and a video's id).
    pub async fn playlist(&self, id: &str) -> anyhow::Result<Playlist> {
        match id.strip_prefix("RD").filter(|v| v.len() == 11) {
            Some(video) => mix(&self.web("next", json!({"videoId": video, "playlistId": id})).await?),
            None => playlist(&self.web("browse", json!({"browseId": format!("VL{id}")})).await?, id),
        }
    }
}

/// What YouTube calls the page of the account's playlists.
pub const PLAYLISTS: &str = "FEplaylist_aggregation";

/// Everything in a response there is a card for, once each.
pub fn items(r: &Value) -> Vec<Video> {
    let mut out: Vec<Video> = Vec::new();
    walk(r, &mut |k, v| {
        let item = match k {
            "videoRenderer" => from_renderer(v),
            "playlistPanelVideoRenderer" => from_playlist_video(v),
            "playlistVideoRenderer" if v["isPlayable"] != false => from_playlist_video(v),
            "channelRenderer" | "gridChannelRenderer" => from_channel(v),
            "playlistRenderer" => from_playlist(v),
            "shortsLockupViewModel" => from_short(v),
            "lockupViewModel" => match v["contentType"].as_str().unwrap_or_default().trim_start_matches("LOCKUP_CONTENT_TYPE_") {
                "VIDEO" => from_lockup(v),
                "SHORT" => from_lockup(v).map(|s| Video { kind: Kind::Short, ..s }),
                "PLAYLIST" | "PODCAST" | "COURSE" | "ALBUM" => from_playlist_lockup(v),
                _ => None,
            },
            _ => None,
        };
        if let Some(item) = item.filter(|n| !out.iter().any(|o| o.id == n.id)) {
            out.push(item);
        }
    });
    out
}

pub fn page(r: &Value) -> Page {
    // A channel's header holds tokens of its own (the About panel's), and a playlist's next
    // page an empty `contents`.
    let list = if r["contents"].is_object() && !r["onResponseReceivedActions"].is_array() { &r["contents"] } else { r };
    let mut next = cont(list);
    walk(list, &mut |k, v| {
        if k == "continuationItemViewModel"
            && let Some(t) = v.pointer("/continuationCommand/innertubeCommand/continuationCommand/token").and_then(Value::as_str)
        {
            next = Some(t.to_owned());
        }
    });
    Page { items: items(list), cont: next }
}

fn link_id(v: &Value) -> String {
    str_at(&v["navigationEndpoint"]["browseEndpoint"]["browseId"])
}

/// The widest of a list of pictures, with its scheme.
fn pic(sources: &Value) -> String {
    let url = sources.as_array().and_then(|s| s.last()).map(|s| str_at(&s["url"])).unwrap_or_default();
    if url.starts_with("//") { format!("https:{url}") } else { url }
}

fn from_playlist_video(r: &Value) -> Option<Video> {
    let owner = r.pointer("/longBylineText/runs/0").unwrap_or(&r["shortBylineText"]["runs"][0]);
    Some(Video { id: r["videoId"].as_str()?.to_owned(), title: text(&r["title"]), channel: str_at(&owner["text"]), channel_id: link_id(owner), length: text(&r["lengthText"]), ..Default::default() })
}

fn from_channel(r: &Value) -> Option<Video> {
    let id = r["channelId"].as_str()?.to_owned();
    let title = text(&r["title"]);
    // In search the subscribers are where the videos should be, and the handle in their place.
    let subscribers = text(&r["subscriberCountText"]);
    let meta = if subscribers.starts_with('@') { text(&r["videoCountText"]) } else { subscribers };
    Some(Video { kind: Kind::Channel, channel_id: id.clone(), id, channel: title.clone(), title, pic: pic(&r["thumbnail"]["thumbnails"]), meta, ..Default::default() })
}

fn from_playlist(r: &Value) -> Option<Video> {
    let owner = &r["shortBylineText"]["runs"][0];
    let n = str_at(&r["videoCount"]);
    Some(Video { kind: Kind::Playlist, id: r["playlistId"].as_str()?.to_owned(), title: text(&r["title"]), channel: str_at(&owner["text"]), channel_id: link_id(owner), pic: pic(&r["thumbnails"][0]["thumbnails"]), length: crate::trf!("{} videos", n), ..Default::default() })
}

fn from_playlist_lockup(l: &Value) -> Option<Video> {
    let id = l["contentId"].as_str()?;
    let md = &l["metadata"]["lockupMetadataViewModel"];
    let first = &md["metadata"]["contentMetadataViewModel"]["metadataRows"][0]["metadataParts"];
    // On its own channel's page, and for a mix, no one is named.
    let owner = &first[0]["text"];
    let named = first.as_array().is_some_and(|p| p.len() > 1);
    let mut length = String::new();
    walk(&l["contentImage"], &mut |k, v| {
        if k == "thumbnailBadgeViewModel" && length.is_empty() {
            length = str_at(&v["text"]);
        }
    });
    // Other mixes open only from the video they were made for.
    if id.starts_with("RD") && id.len() != 13 && !id.starts_with("RDCLAK") {
        return None;
    }
    Some(Video {
        kind: Kind::Playlist,
        id: id.to_owned(),
        title: text(&md["title"]),
        channel: if named { text(owner) } else { String::new() },
        channel_id: if named { str_at(&owner["commandRuns"][0]["onTap"]["innertubeCommand"]["browseEndpoint"]["browseId"]) } else { String::new() },
        pic: pic(&l["contentImage"]["collectionThumbnailViewModel"]["primaryThumbnail"]["thumbnailViewModel"]["image"]["sources"]),
        length,
        ..Default::default()
    })
}

fn from_short(s: &Value) -> Option<Video> {
    let id = s["onTap"]["innertubeCommand"]["reelWatchEndpoint"]["videoId"].as_str().or(s["entityId"].as_str()?.strip_prefix("shorts-shelf-item-"))?;
    let o = &s["overlayMetadata"];
    let meta = Some(text(&o["secondaryText"])).filter(|t| !t.is_empty()).unwrap_or_else(|| text(&o["secondRow"]["metadataParts"][0]["text"]));
    Some(Video { kind: Kind::Short, id: id.to_owned(), title: text(&o["primaryText"]), pic: pic(&s["thumbnailViewModel"]["thumbnailViewModel"]["image"]["sources"]), meta, ..Default::default() })
}

/// The text parts of a page header, row by row.
fn header_parts(h: &Value) -> impl Iterator<Item = &Value> {
    h["metadata"]["contentMetadataViewModel"]["metadataRows"].as_array().into_iter().flatten().flat_map(|r| r["metadataParts"].as_array().into_iter().flatten())
}

fn header(r: &Value) -> anyhow::Result<&Value> {
    let h = &r["header"]["pageHeaderRenderer"]["content"]["pageHeaderViewModel"];
    if h.is_object() {
        return Ok(h);
    }
    let mut why = String::new();
    walk(&r["alerts"], &mut |k, v| {
        if k == "alertRenderer" {
            why = text(&v["text"]);
        }
    });
    anyhow::bail!(if why.is_empty() { "YouTube has no such page".into() } else { why })
}

fn channel(r: &Value, id: String) -> anyhow::Result<Channel> {
    let h = header(r)?;
    let title = text(&h["title"]["dynamicTextViewModel"]["text"]);
    let (mut tabs, mut tab, mut content) = (Vec::new(), 0, &Value::Null);
    for t in r["contents"]["twoColumnBrowseResultsRenderer"]["tabs"].as_array().into_iter().flatten() {
        let (t, found) = if t["tabRenderer"].is_object() { (&t["tabRenderer"], false) } else { (&t["expandableTabRenderer"], true) };
        let name = str_at(&t["title"]);
        if t["content"].is_object() {
            (content, tab) = (&t["content"], tabs.len());
        }
        let params = str_at(&t["endpoint"]["browseEndpoint"]["params"]);
        let name = tab_name(&params).map_or(name, str::to_owned);
        // Posts have no place here yet, a shop and memberships are the browser's.
        if !found && !name.is_empty() && !["Posts", "Community", "Store", "Membership"].contains(&name.as_str()) {
            tabs.push((name, params));
        }
    }
    let (mut shelves, mut sorts) = (Vec::new(), Vec::new());
    walk(content, &mut |k, v| match k {
        "shelfRenderer" | "reelShelfRenderer" => {
            let items = items(v);
            if !items.is_empty() {
                let playlist = v["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().and_then(|b| b.strip_prefix("VL")).map(str::to_owned);
                shelves.push(Shelf { title: text(&v["title"]), items, playlist });
            }
        }
        "chipViewModel" => {
            if let Some(token) = v.pointer("/tapCommand/innertubeCommand/continuationCommand/token").and_then(Value::as_str) {
                sorts.push((str_at(&v["text"]), token.to_owned()));
            }
        }
        _ => {}
    });
    let mut about = None;
    walk(h, &mut |k, v| {
        if k == "continuationItemRenderer" {
            about = v.pointer("/continuationEndpoint/continuationCommand/token").and_then(Value::as_str).map(str::to_owned);
        }
    });
    Ok(Channel {
        id,
        title,
        avatar: str_at(&h["image"]["decoratedAvatarViewModel"]["avatar"]["avatarViewModel"]["image"]["sources"][0]["url"]),
        banner: pic(&h["banner"]["imageBannerViewModel"]["image"]["sources"]),
        meta: header_parts(h).map(|p| text(&p["text"])).filter(|t| !t.is_empty()).collect(),
        tabs,
        tab,
        about,
        page: if shelves.is_empty() { page(content) } else { Page::default() },
        shelves,
        sorts,
    })
}

/// "All", the one picked, leads nowhere and is left out.
fn topics(r: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    walk(r, &mut |k, v| {
        let token = match k {
            "chipCloudChipRenderer" => v.pointer("/navigationEndpoint/continuationCommand/token"),
            "chipViewModel" => v.pointer("/tapCommand/innertubeCommand/continuationCommand/token"),
            _ => return,
        };
        let (name, on) = (text(&v["text"]), v["isSelected"] == true || v["selected"] == true);
        if let Some(t) = token.and_then(Value::as_str).filter(|_| !on && !name.is_empty() && name != "All" && !out.iter().any(|o| o.0 == name)) {
            out.push((name, t.to_owned()));
        }
    });
    out
}

fn about(r: &Value) -> About {
    let mut a = &Value::Null;
    walk(r, &mut |k, v| {
        if k == "aboutChannelViewModel" {
            a = v;
        }
    });
    let links = a["links"].as_array().into_iter().flatten().map(|l| &l["channelExternalLinkViewModel"]);
    About {
        description: str_at(&a["description"]).trim().to_owned(),
        facts: ["subscriberCountText", "viewCountText", "videoCountText", "joinedDateText", "country"].map(|k| text(&a[k])).into_iter().filter(|s| !s.is_empty()).collect(),
        links: links.map(|l| (text(&l["title"]), text(&l["link"]))).filter(|(_, u)| !u.is_empty()).collect(),
    }
}

/// The English name of a channel's tab that is told apart from the others, whatever language it came in.
fn tab_name(params: &str) -> Option<&'static str> {
    // Base64 of "featured", "shorts", "posts", "community", "store" and "membership".
    let known = [("EghmZWF0dXJlZ", "Home"), ("EgZzaG9ydH", "Shorts"), ("EgVwb3N0c", "Posts"), ("Egljb21tdW5pdH", "Community"), ("EgVzdG9yZ", "Store"), ("EgptZW1iZXJzaGlw", "Membership")];
    known.iter().find(|k| params.starts_with(k.0)).map(|k| k.1)
}

/// The channel in a playlist's "by Someone", as YouTube writes that in `hl`.
fn owner<'a>(by: &'a str, hl: &str) -> &'a str {
    let (before, after) = match hl {
        "en" => ("by ", ""),
        "de" => ("von ", ""),
        "es" | "fr" | "ro" => ("de ", ""),
        "id" => ("oleh ", ""),
        "it" => ("di ", ""),
        "pl" => ("autor: ", ""),
        "pt-BR" => ("por ", ""),
        "tr" => ("", " tarafından"),
        "vi" => ("của ", ""),
        "uk" => ("власник: ", ""),
        "hi" => ("", " के ज़रिए"),
        "ja" => ("作成者: ", ""),
        "ko" => ("게시자: ", ""),
        "zh-CN" => ("创建者：", ""),
        "zh-TW" => ("由", "建立"),
        _ => ("", ""),
    };
    let by = by.strip_prefix(before).unwrap_or(by);
    by.strip_suffix(after).unwrap_or(by)
}

fn playlist_page(r: &Value, id: &str) -> Page {
    // Notices can precede the videos, and other playlists follow with a token of their own.
    let sections = &r["contents"]["twoColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"];
    for section in sections.as_array().into_iter().flatten() {
        let s = &section["itemSectionRenderer"];
        if s["targetId"] == id {
            return page(&s["contents"]);
        }
        for row in s["contents"].as_array().into_iter().flatten() {
            if let Some(list) = row.get("playlistVideoListRenderer") {
                return page(list);
            }
        }
    }
    page(&sections[0])
}

fn playlist(r: &Value, id: &str) -> anyhow::Result<Playlist> {
    let h = &r["header"]["playlistHeaderRenderer"];
    if h.is_object() {
        let by = &h["ownerText"];
        let meta = h["stats"].as_array().into_iter().flatten().map(text).collect();
        return Ok(Playlist { title: text(&h["title"]), channel: text(by), channel_id: link_id(&by["runs"][0]), meta, page: playlist_page(r, id) });
    }
    let h = header(r)?;
    let mut out = Playlist { title: text(&h["title"]["dynamicTextViewModel"]["text"]), channel: String::new(), channel_id: String::new(), meta: Vec::new(), page: playlist_page(r, id) };
    let mut first = true;
    for p in header_parts(h) {
        let by = &p["avatarStack"]["avatarStackViewModel"]["text"];
        match (text(by), text(&p["text"])) {
            (c, _) if !c.is_empty() => {
                out.channel_id = str_at(&by["commandRuns"][0]["onTap"]["innertubeCommand"]["browseEndpoint"]["browseId"]);
                out.channel = owner(&c, crate::lang::hl()).to_owned();
            }
            // The first is the word "Playlist".
            (_, t) if !t.is_empty() && (!std::mem::take(&mut first) || t.contains(|c: char| c.is_ascii_digit())) => out.meta.push(t),
            _ => {}
        }
    }
    Ok(out)
}

fn mix(r: &Value) -> anyhow::Result<Playlist> {
    let p = &r["contents"]["twoColumnWatchNextResults"]["playlist"]["playlist"];
    let items = items(&p["contents"]);
    anyhow::ensure!(!items.is_empty(), "YouTube has no mix here");
    Ok(Playlist { title: str_at(&p["title"]), channel: "YouTube".into(), channel_id: String::new(), meta: vec![crate::trf!("{} videos", items.len())], page: Page { items, cont: None } })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Samples trimmed from YouTube's answers, with variations for the same page.

    #[test]
    fn other_languages_are_read_too() {
        for (by, hl) in [("by A B", "en"), ("A B", "ru"), ("власник: A B", "uk"), ("A B tarafından", "tr"), ("由A B建立", "zh-TW")] {
            assert_eq!(owner(by, hl), "A B", "{hl}");
        }
        assert_eq!((tab_name("EghmZWF0dXJlZPIGBAoCMgA%3D"), tab_name("EgZzaG9ydHPyBgUKA5oBAA%3D%3D"), tab_name("EgZ2aWRlb3PyBgQKAjoA")), (Some("Home"), Some("Shorts"), None));
        let c = from_channel(&json!({"channelId": "UC1", "title": {"simpleText": "One"}, "subscriberCountText": {"simpleText": "@one"}, "videoCountText": {"simpleText": "1,26 млн подписчиков"}}));
        assert_eq!(c.unwrap().meta, "1,26 млн подписчиков");
    }

    #[test]
    fn filters_are_what_the_site_sends() {
        for (f, want) in [([0, 0, 0, 0], ""), ([1, 0, 0, 0], "EgIQAQ=="), ([2, 0, 0, 0], "EgIQCQ=="), ([0, 0, 1, 0], "EgIYBA=="), ([0, 1, 0, 0], "EgIIAg=="), ([0, 0, 0, 1], "CAM="), ([0, 2, 0, 1], "CAMSAggD"), ([1, 4, 3, 1], "CAMSBggFEAEYAg==")] {
            assert_eq!(Filters(f).params(), want, "{f:?}");
        }
    }

    #[test]
    fn search_has_channels_playlists_and_shorts() {
        let by = |name: &str, id: &str| json!({"runs": [{"text": name, "navigationEndpoint": {"browseEndpoint": {"browseId": id}}}]});
        let lockup = |id: &str, kind: &str, parts: Value| json!({"lockupViewModel": {"contentId": id, "contentType": format!("LOCKUP_CONTENT_TYPE_{kind}"),
            "contentImage": {"collectionThumbnailViewModel": {"primaryThumbnail": {"thumbnailViewModel": {"image": {"sources": [{"url": "small"}, {"url": "big"}]}, "overlays": [{"thumbnailOverlayBadgeViewModel": {"thumbnailBadges": [{"thumbnailBadgeViewModel": {"text": "30 videos"}}]}}]}}}},
            "metadata": {"lockupMetadataViewModel": {"title": {"content": "List"}, "metadata": {"contentMetadataViewModel": {"metadataRows": [{"metadataParts": parts}]}}}}}});
        let r = json!({"contents": {"x": [
            {"channelRenderer": {"channelId": "UC1", "title": {"simpleText": "Blender"}, "thumbnail": {"thumbnails": [{"url": "//yt3/s88"}, {"url": "//yt3/s176"}]}, "videoCountText": {"simpleText": "1.26M subscribers"}, "subscriberCountText": {"simpleText": "@BlenderOfficial"}}},
            lockup("PL1", "PLAYLIST", json!([{"text": {"content": "Harsh", "commandRuns": [{"onTap": {"innertubeCommand": {"browseEndpoint": {"browseId": "UC2"}}}}]}}, {"text": {"content": "Playlist"}}])),
            lockup("RDgGnGSKKsATM", "PLAYLIST", json!([{"text": {"content": "Harsh, Masoom and more"}}])),
            lockup("RDEMabc", "PLAYLIST", json!([])),
            {"shortsLockupViewModel": {"entityId": "shorts-shelf-item-ljj8nhLYt6A", "overlayMetadata": {"primaryText": {"content": "Short"}, "secondRow": {"metadataParts": [{"text": {"content": "15K views"}}]}},
                "thumbnailViewModel": {"thumbnailViewModel": {"image": {"sources": [{"url": "tall"}]}}}}},
            {"playlistRenderer": {"playlistId": "PL2", "title": {"simpleText": "Durian"}, "videoCount": "32", "thumbnails": [{"thumbnails": [{"url": "p"}]}], "shortBylineText": by("Blender", "UC1")}}
        ]}});
        let p = page(&r).items;
        let got: Vec<_> = p.iter().map(|v| (v.kind, v.id.as_str(), v.title.as_str(), v.channel.as_str(), v.channel_id.as_str(), v.pic.as_str(), v.length.as_str(), v.meta.as_str())).collect();
        assert_eq!(got, [
            (Kind::Channel, "UC1", "Blender", "Blender", "UC1", "https://yt3/s176", "", "1.26M subscribers"),
            (Kind::Playlist, "PL1", "List", "Harsh", "UC2", "big", "30 videos", ""),
            (Kind::Playlist, "RDgGnGSKKsATM", "List", "", "", "big", "30 videos", ""),
            (Kind::Short, "ljj8nhLYt6A", "Short", "", "", "tall", "", "15K views"),
            (Kind::Playlist, "PL2", "Durian", "Blender", "UC1", "p", "32 videos", ""),
        ]);
    }

    #[test]
    fn a_channel_has_tabs_sorts_shelves_and_its_own_token() {
        let more = |t: &str| json!({"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": t}}}});
        let tab = |name: &str| json!({"tabRenderer": {"title": name, "endpoint": {"browseEndpoint": {"params": format!("p{name}")}}}});
        let chip = |name: &str| json!({"chipViewModel": {"text": name, "tapCommand": {"innertubeCommand": {"continuationCommand": {"token": format!("t{name}")}}}}});
        let head = json!({"pageHeaderRenderer": {"content": {"pageHeaderViewModel": {"title": {"dynamicTextViewModel": {"text": {"content": "Blender"}}},
            "metadata": {"contentMetadataViewModel": {"metadataRows": [{"metadataParts": [{"text": {"content": "@Blender"}}]}, {"metadataParts": [{"text": {"content": "1.26M subscribers"}}]}]}}, "description": more("about")}}}});
        let mut videos = tab("Videos");
        videos["tabRenderer"]["content"] = json!({"richGridRenderer": {"header": {"chipBarViewModel": {"chips": [chip("Latest"), chip("Popular")]}}, "contents": [{"videoRenderer": {"videoId": "aaaaaaaaaaa"}}, more("list")]}});
        let c = channel(&json!({"contents": {"twoColumnBrowseResultsRenderer": {"tabs": [tab("Home"), videos, tab("Posts"), {"expandableTabRenderer": {"title": "Search"}}]}}, "header": head}), "UC1".into()).unwrap();
        assert_eq!((c.title.as_str(), c.tab, c.page.cont.as_deref(), c.about.as_deref(), c.page.items.len()), ("Blender", 1, Some("list"), Some("about"), 1));
        assert_eq!(c.tabs, [("Home".into(), "pHome".into()), ("Videos".into(), "pVideos".into())]);
        assert_eq!(c.sorts[1], ("Popular".into(), "tPopular".into()));
        assert_eq!(c.meta, ["@Blender", "1.26M subscribers"]);

        let mut home = tab("Home");
        home["tabRenderer"]["content"] = json!({"x": [{"shelfRenderer": {"title": {"runs": [{"text": "Films", "navigationEndpoint": {"browseEndpoint": {"browseId": "VLPL9"}}}]}, "content": {"videoRenderer": {"videoId": "bbbbbbbbbbb"}}}}]});
        let c = channel(&json!({"contents": {"twoColumnBrowseResultsRenderer": {"tabs": [home]}}, "header": head}), "UC1".into()).unwrap();
        assert_eq!((c.shelves[0].title.as_str(), c.shelves[0].playlist.as_deref(), c.shelves[0].items.len(), c.page.items.len()), ("Films", Some("PL9"), 1, 0));

        let a = about(&json!({"aboutChannelViewModel": {"description": "Hi", "viewCountText": "5 views", "joinedDateText": {"content": "Joined May 29, 2008"}, "links": [{"channelExternalLinkViewModel": {"title": {"content": "Fund"}, "link": {"content": "fund.blender.org"}}}]}}));
        assert_eq!((a.description.as_str(), a.facts, a.links), ("Hi", vec!["5 views".to_owned(), "Joined May 29, 2008".into()], vec![("Fund".to_owned(), "fund.blender.org".to_owned())]));
    }

    #[test]
    fn playlists_and_mixes() {
        let more = |t: &str| json!({"continuationItemViewModel": {"continuationCommand": {"innertubeCommand": {"continuationCommand": {"token": t}}}}});
        let video = |id: &str| json!({"lockupViewModel": {"contentId": id, "contentType": "LOCKUP_CONTENT_TYPE_VIDEO", "metadata": {"lockupMetadataViewModel": {"metadata": {"contentMetadataViewModel": {"metadataRows": []}}}}}});
        let r = json!({"contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [{"itemSectionRenderer": {"contents": [video("aaaaaaaaaaa"), more("next")]}}, more("other playlists")]}}}}]}},
            "header": {"pageHeaderRenderer": {"content": {"pageHeaderViewModel": {"title": {"dynamicTextViewModel": {"text": {"content": "Stories"}}}, "metadata": {"contentMetadataViewModel": {"metadataRows": [
                {"metadataParts": [{"avatarStack": {"avatarStackViewModel": {"text": {"content": "by Google", "commandRuns": [{"onTap": {"innertubeCommand": {"browseEndpoint": {"browseId": "UCg"}}}}]}}}}]},
                {"metadataParts": [{"text": {"content": "Playlist"}}, {"text": {"content": "13 videos"}}]}]}}}}}}});
        let p = playlist(&r, "PL1").unwrap();
        assert_eq!((p.title.as_str(), p.channel.as_str(), p.channel_id.as_str(), p.page.items.len(), p.page.cont.as_deref()), ("Stories", "Google", "UCg", 1, Some("next")));
        assert_eq!(p.meta, ["13 videos"]);
        let p = page(&json!({"contents": {"x": {}}, "onResponseReceivedActions": [{"appendContinuationItemsAction": {"continuationItems": [video("bbbbbbbbbbb"), more("third")]}}]}));
        assert_eq!((p.items[0].id.as_str(), p.cont.as_deref()), ("bbbbbbbbbbb", Some("third")));
        assert_eq!(playlist(&json!({"alerts": [{"alertRenderer": {"text": {"simpleText": "The playlist does not exist."}}}]}), "PL1").err().unwrap().to_string(), "The playlist does not exist.");

        let m = json!({"contents": {"twoColumnWatchNextResults": {"playlist": {"playlist": {"title": "Mix - One", "contents": [{"playlistPanelVideoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"simpleText": "One"}, "lengthText": {"simpleText": "3:06"},
            "longBylineText": {"runs": [{"text": "GSC", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC3"}}}]}}}]}}}}});
        let m = mix(&m).unwrap();
        let v = &m.page.items[0];
        assert_eq!((m.title.as_str(), v.title.as_str(), v.channel.as_str(), v.channel_id.as_str(), v.length.as_str()), ("Mix - One", "One", "GSC", "UC3", "3:06"));
    }

    #[test]
    fn playlist_header_with_video_cards() {
        let list = |rows: Value| json!({"header": {"playlistHeaderRenderer": {
            "title": {"simpleText": "Full Modern React Tutorial"},
            "ownerText": {"runs": [{"text": "Net Ninja", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC1"}}}]},
            "stats": [{"runs": [{"text": "32"}, {"text": " videos"}]}, {"simpleText": "7,926,154 views"}]
        }}, "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
            {"itemSectionRenderer": {"contents": [{"messageRenderer": {}}]}},
            {"itemSectionRenderer": {"targetId": "PL1", "contents": rows}},
            {"itemSectionRenderer": {"contents": [{"playlistRenderer": {"playlistId": "PL2"}}]}}
        ]}}}}]}}});
        let rows = json!([{"lockupViewModel": {"contentId": "a", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
            "metadata": {"lockupMetadataViewModel": {"metadata": {"contentMetadataViewModel": {"metadataRows": []}}}}}}]);
        let p = playlist(&list(rows), "PL1").unwrap();
        assert_eq!((p.title.as_str(), p.channel.as_str(), p.channel_id.as_str()), ("Full Modern React Tutorial", "Net Ninja", "UC1"));
        assert_eq!(p.meta, ["32 videos", "7,926,154 views"]);
        assert_eq!(p.page.items.len(), 1);
        assert_eq!(p.page.items[0].id, "a");

        assert!(playlist(&list(json!([])), "PL1").unwrap().page.items.is_empty());
    }

    #[test]
    fn playlist_rows_after_a_notice_and_on_the_next_page() {
        let row = |id: &str| json!({"playlistVideoRenderer": {"videoId": id, "title": {"runs": [{"text": "One"}]}, "lengthText": {"simpleText": "3:06"},
            "shortBylineText": {"runs": [{"text": "GSC", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC3"}}}]}}});
        let more = |t: &str| json!({"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": t}}}});
        let r = json!({"header": {"pageHeaderRenderer": {"content": {"pageHeaderViewModel": {"title": {"dynamicTextViewModel": {"text": {"content": "Personal"}}}}}}},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
                {"itemSectionRenderer": {"contents": [{"messageRenderer": {}}]}},
                {"itemSectionRenderer": {"contents": [{"playlistVideoListRenderer": {"contents": [row("a"), {"playlistVideoRenderer": {"videoId": "b", "isPlayable": false}}, more("next")]}}]}},
                more("other playlists")
            ]}}}}]}}});
        let p = playlist(&r, "PL1").unwrap();
        assert_eq!((p.page.items.len(), p.page.cont.as_deref()), (1, Some("next")));
        let v = &p.page.items[0];
        assert_eq!((v.id.as_str(), v.title.as_str(), v.channel.as_str(), v.channel_id.as_str(), v.length.as_str()), ("a", "One", "GSC", "UC3", "3:06"));
        let p = page(&json!({"onResponseReceivedActions": [{"appendContinuationItemsAction": {"continuationItems": [row("c")]}}]}));
        assert_eq!(p.items[0].id, "c");
    }

    #[test]
    fn home_has_the_accounts_topics() {
        let old = |name: &str, on: bool| json!({"chipCloudChipRenderer": {"text": {"runs": [{"text": name}]}, "isSelected": on, "navigationEndpoint": {"continuationCommand": {"token": format!("t{name}")}}}});
        let new = json!({"chipViewModel": {"text": "Mixes", "tapCommand": {"innertubeCommand": {"continuationCommand": {"token": "tMixes"}}}}});
        let r = json!({"richGridRenderer": {"header": {"feedFilterChipBarRenderer": {"contents": [old("All", true), old("Gospel music", false), old("Gospel music", false), new, {"chipCloudChipRenderer": {"text": {"simpleText": "No way on"}}}]}}}});
        let t = |n: &str| (n.to_owned(), format!("t{n}"));
        assert_eq!(topics(&r), [t("Gospel music"), t("Mixes")]);
    }
}
