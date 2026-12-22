//! InnerTube's endless feed of Shorts, as youtube.com/shorts plays it.

use std::time::Duration;

use serde_json::{Value, json};

use crate::yt::{Kind, Page, Video, Yt, str_at};

impl Yt {
    /// Shorts to watch, one after the other: from the start, or on from `cont`.
    pub async fn shorts(&self, cont: Option<&str>) -> anyhow::Result<Page> {
        let mut page = match cont {
            Some(c) => entries(&self.web("reel/reel_watch_sequence", json!({"continuation": c})).await?),
            None => {
                let r = self.web("reel/reel_item_watch", json!({"playerRequest": {"videoId": ""}, "params": "CA8%3D", "disablePlayerResponse": true, "inputType": "REEL_WATCH_INPUT_TYPE_SEEDLESS"})).await?;
                let first = first(&r).ok_or_else(|| anyhow::anyhow!("YouTube gave no Shorts"))?;
                let mut p = entries(&self.web("reel/reel_watch_sequence", json!({"sequenceParams": r["sequenceContinuation"]})).await?);
                p.items.retain(|v| v.id != first.id);
                p.items.insert(0, first);
                p
            }
        };
        // The feed names few of them.
        let names: Vec<_> = page.items.iter().map(|v| v.title.is_empty().then(|| tokio::spawn(name(self.http.clone(), v.id.clone())))).collect();
        for (v, name) in page.items.iter_mut().zip(names) {
            if let Some(n) = name
                && let Ok(Some((title, channel, channel_id))) = n.await
            {
                (v.title, v.channel, v.channel_id) = (title, channel, channel_id);
            }
        }
        Ok(page)
    }
}

/// A Short's title, its channel and the channel's "@handle". Asked without the account.
async fn name(http: reqwest::Client, id: String) -> Option<(String, String, String)> {
    let url = format!("https://www.youtube.com/oembed?format=json&url=https://www.youtube.com/shorts/{id}");
    let r: Value = http.get(url).timeout(Duration::from_secs(3)).send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    let handle = r["author_url"].as_str().and_then(|u| u.split_once("/@")).map(|(_, h)| format!("@{h}")).unwrap_or_default();
    Some((str_at(&r["title"]), str_at(&r["author_name"]), handle))
}

/// The picture of its first moment, in its own shape.
pub fn still(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/frame0.jpg")
}

fn short(id: &str) -> Video {
    Video { kind: Kind::Short, id: id.to_owned(), pic: still(id), ..Default::default() }
}

/// The Short the feed starts with.
fn first(r: &Value) -> Option<Video> {
    let mut v = short(r.pointer("/replacementEndpoint/reelWatchEndpoint/videoId")?.as_str()?);
    let meta = r.pointer("/overlay/reelPlayerOverlayRenderer/playerOverlay/reelPlayerOverlayViewModel/metapanel/reelMetapanelViewModel/metadataItems");
    for m in meta.and_then(Value::as_array).into_iter().flatten() {
        if let Some(t) = m.pointer("/shortsVideoTitleViewModel/text/content") {
            v.title = str_at(t);
        } else if let Some(c) = m.pointer("/reelChannelBarViewModel/channelName/content") {
            v.channel = str_at(c);
            v.channel_id = v.channel.clone();
        }
    }
    Some(v)
}

/// What follows, without the ads.
fn entries(r: &Value) -> Page {
    let mut items: Vec<Video> = Vec::new();
    for e in r["entries"].as_array().into_iter().flatten() {
        let e = &e["command"]["reelWatchEndpoint"];
        let Some(id) = e["videoId"].as_str() else { continue };
        if e["adClientParams"]["isAd"] == true || items.iter().any(|v| v.id == id) {
            continue;
        }
        let d = &e["unserializedPrefetchData"]["playerResponse"]["videoDetails"];
        items.push(Video { title: str_at(&d["title"]), channel: str_at(&d["author"]), channel_id: str_at(&d["channelId"]), ..short(id) });
    }
    Page { items, cont: r.pointer("/continuationEndpoint/continuationCommand/token").and_then(Value::as_str).map(str::to_owned) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trimmed from real answers of 22 December 2026.
    #[test]
    fn the_feed_without_its_ads() {
        let r = json!({
            "replacementEndpoint": {"reelWatchEndpoint": {"videoId": "iN8Q4oweb88"}},
            "overlay": {"reelPlayerOverlayRenderer": {"playerOverlay": {"reelPlayerOverlayViewModel": {"metapanel": {"reelMetapanelViewModel": {"metadataItems": [
                {"reelChannelBarViewModel": {"channelName": {"content": "@Huuxi"}}},
                {"shortsVideoTitleViewModel": {"text": {"content": "Best customer service"}}}]}}}}}},
        });
        let v = first(&r).unwrap();
        assert_eq!((v.id.as_str(), v.title.as_str(), v.channel_id.as_str(), v.kind), ("iN8Q4oweb88", "Best customer service", "@Huuxi", Kind::Short));

        let entry = |e: Value| json!({"command": {"reelWatchEndpoint": e}});
        let details = json!({"playerResponse": {"videoDetails": {"title": "Pilot", "author": "Salo Mea", "channelId": "UCz44GGk3KtI0ARqKTGErhxQ"}}});
        let p = entries(&json!({
            "entries": [
                entry(json!({"videoId": "ycFlSHIjyXI", "unserializedPrefetchData": details})),
                entry(json!({"videoId": "SEp5JqfqtsY", "adClientParams": {"isAd": true}})),
                entry(json!({"videoId": "lyATjMMQLr8"})),
                entry(json!({"videoId": "ycFlSHIjyXI"})),
                {"command": {}}],
            "continuationEndpoint": {"continuationCommand": {"token": "GmYK", "request": "CONTINUATION_REQUEST_TYPE_REEL_WATCH_SEQUENCE"}},
        }));
        let got: Vec<_> = p.items.iter().map(|v| (v.id.as_str(), v.title.as_str(), v.channel.as_str())).collect();
        assert_eq!(got, [("ycFlSHIjyXI", "Pilot", "Salo Mea"), ("lyATjMMQLr8", "", "")]);
        assert_eq!(p.cont.as_deref(), Some("GmYK"));
    }
}
