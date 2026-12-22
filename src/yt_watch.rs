//! What the watch page adds to `yt`: comments and their replies, links in text, chapters, the
//! transcript and live chat.

use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use serde_json::{Value, json};

use crate::yt::{Yt, str_at, text, walk};

/// Where a link in a text goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    /// A second of the video the text is under.
    Seek(f64),
    Video(String),
    Channel { id: String, name: String },
    Search(String),
    Web(String),
}

/// A text, and the links in it by byte range, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rich {
    pub text: String,
    pub links: Vec<(Range<usize>, Go)>,
}

/// The watch page's own part of `yt::Watch`.
#[derive(Default)]
pub struct Extra {
    pub description: Rich,
    /// Start in seconds, and name.
    pub chapters: Vec<(f64, String)>,
    /// Where the live chat starts, while the video is live.
    pub chat: Option<String>,
}

#[derive(Debug, Default)]
pub struct Comment {
    pub id: String,
    pub author: String,
    pub channel_id: String,
    pub avatar: String,
    pub text: Rich,
    pub time: String,
    pub likes: String,
    /// How many replies ("16"), and where they start.
    pub reply_count: String,
    pub replies: Option<String>,
    /// "Pinned by @someone".
    pub pinned: String,
    /// By the video's own channel.
    pub creator: bool,
    /// "❤ by @someone", when the channel gave it a heart.
    pub heart: String,
}

#[derive(Default)]
pub struct CommentsPage {
    pub items: Vec<Comment>,
    pub cont: Option<String>,
    /// Where Top and Newest start, and how many there are ("5,283"); on the first page only.
    pub sorts: [Option<String>; 2],
    pub count: String,
}

/// One line of a transcript, from `at` seconds.
#[derive(Debug, PartialEq)]
pub struct Line {
    pub at: f64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub author: String,
    pub avatar: String,
    pub text: String,
    /// What a Super Chat paid.
    pub paid: String,
}

pub struct ChatPage {
    pub items: Vec<ChatMessage>,
    /// Where the next messages are, and how long to wait before asking.
    pub cont: Option<(String, Duration)>,
}

impl Yt {
    /// A page of the comments of `video`, or of the replies to one.
    pub async fn comments(&self, video: &str, token: &str) -> anyhow::Result<CommentsPage> {
        Ok(comments(&self.web("next", json!({"continuation": token})).await?, video))
    }

    /// The transcript, from a caption track's address.
    pub async fn transcript(&self, url: &str) -> anyhow::Result<Vec<Line>> {
        let r: Value = self.http.get(url.replace("&fmt=vtt", "&fmt=json3")).timeout(Duration::from_secs(10)).send().await?.error_for_status()?.json().await?;
        Ok(transcript(&r))
    }

    pub async fn chat(&self, token: &str) -> anyhow::Result<ChatPage> {
        Ok(chat(&self.web("live_chat/get_live_chat", json!({"continuation": token})).await?))
    }
}

/// From a `next` response for `video`, and the `attributedDescription` in it.
pub fn extra(r: &Value, description: &Value, video: &str) -> Extra {
    let mut out = Extra { description: rich(description, video), ..Default::default() };
    walk(r, &mut |k, v| match k {
        // The same chapters may be there a second time, made by YouTube: those start over.
        "chapterRenderer" => {
            if let Some(at) = v["timeRangeStartMillis"].as_f64().map(|ms| ms / 1000.0).filter(|at| out.chapters.last().is_none_or(|c| *at > c.0)) {
                out.chapters.push((at, text(&v["title"])));
            }
        }
        "liveChatRenderer" if v["isReplay"] != true => out.chat = v["continuations"][0]["reloadContinuationData"]["continuation"].as_str().map(str::to_owned),
        _ => {}
    });
    out
}

/// A text with its `commandRuns`, whose places count UTF-16 units.
fn rich(v: &Value, video: &str) -> Rich {
    let s = str_at(&v["content"]);
    let byte = |unit: u64| {
        let mut n = 0;
        s.char_indices().find(|(_, c)| {
            let here = n >= unit;
            n += c.len_utf16() as u64;
            here
        }).map_or(s.len(), |(i, _)| i)
    };
    let mut links: Vec<(Range<usize>, Go)> = v["commandRuns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let start = r["startIndex"].as_u64().unwrap_or(0);
            let at = byte(start)..byte(start + r["length"].as_u64()?);
            Some((at.clone(), go(&r["onTap"]["innertubeCommand"], &s[at], video)?))
        })
        .collect();
    links.sort_by_key(|(r, _)| r.start);
    let mut end = 0;
    links.retain(|(r, _)| r.start >= end && !r.is_empty() && { end = r.end; true });
    // Marks with no shape of their own (mentions come wrapped in them, emoji followed by them)
    // that the fonts here would draw as a gap or a box.
    let unseen = |c: &char| matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2060}' | '\u{feff}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}');
    let to = |i: usize| s[..i].chars().filter(|c| !unseen(c)).map(char::len_utf8).sum::<usize>();
    let links = links.into_iter().map(|(r, go)| (to(r.start)..to(r.end), go)).collect();
    Rich { text: s.chars().filter(|c| !unseen(c)).collect(), links }
}

fn go(cmd: &Value, label: &str, video: &str) -> Option<Go> {
    if let Some(id) = cmd["watchEndpoint"]["videoId"].as_str() {
        return Some(if id == video { Go::Seek(cmd["watchEndpoint"]["startTimeSeconds"].as_f64().unwrap_or(0.0)) } else { Go::Video(id.to_owned()) });
    }
    if let Some(id) = cmd["reelWatchEndpoint"]["videoId"].as_str() {
        return Some(Go::Video(id.to_owned()));
    }
    let browse = cmd["browseEndpoint"]["browseId"].as_str().unwrap_or_default();
    if browse.starts_with("UC") {
        return Some(Go::Channel { id: browse.to_owned(), name: label.trim_matches(|c: char| c.is_whitespace() || "@/\u{200b}".contains(c)).to_owned() });
    }
    let url = cmd["urlEndpoint"]["url"].as_str().or(cmd["commandMetadata"]["webCommandMetadata"]["url"].as_str())?;
    if url.starts_with("/hashtag/") {
        return Some(Go::Search(label.trim().to_owned()));
    }
    let url = reqwest::Url::parse("https://www.youtube.com").and_then(|base| base.join(url)).ok()?;
    let query = |k: &str| url.query_pairs().find(|(q, _)| q == k).map(|(_, v)| v.into_owned());
    // youtube.com/redirect only counts the click.
    let to = if url.path() == "/redirect" { query("q")? } else { url.to_string() };
    // Whoever wrote the text wrote this address: nothing but the web is opened.
    (to.starts_with("https://") || to.starts_with("http://")).then_some(Go::Web(to))
}

fn comments(r: &Value, video: &str) -> CommentsPage {
    let mut out = CommentsPage::default();
    let (mut entities, mut hearted) = (HashMap::new(), HashMap::new());
    walk(r, &mut |k, v| match k {
        "commentEntityPayload" => drop(entities.insert(str_at(&v["properties"]["commentId"]), v)),
        "engagementToolbarStateEntityPayload" => drop(hearted.insert(str_at(&v["key"]), v["heartState"] == "TOOLBAR_HEART_STATE_HEARTED")),
        "commentsHeaderRenderer" => out.count = text(&v["countText"]).split(' ').next().unwrap_or_default().to_owned(),
        "sortFilterSubMenuRenderer" => out.sorts = [0, 1].map(|i| token(&v["subMenuItems"][i])),
        _ => {}
    });
    walk(r, &mut |k, v| {
        for item in v.as_array().filter(|_| k == "continuationItems").into_iter().flatten() {
            let thread = &item["commentThreadRenderer"];
            let model = if thread.is_null() { &item["commentViewModel"] } else { &thread["commentViewModel"]["commentViewModel"] };
            if let Some(e) = model["commentId"].as_str().and_then(|id| entities.get(id)) {
                let (p, a, t) = (&e["properties"], &e["author"], &e["toolbar"]);
                let name = str_at(&a["displayName"]);
                out.items.push(Comment {
                    id: str_at(&p["commentId"]),
                    // A few channels have no name here, only their address.
                    author: if name.is_empty() { str_at(a.pointer("/channelCommand/innertubeCommand/browseEndpoint/canonicalBaseUrl").unwrap_or(&Value::Null)).trim_start_matches('/').to_owned() } else { name },
                    channel_id: str_at(&a["channelId"]),
                    avatar: str_at(&a["avatarThumbnailUrl"]),
                    text: rich(&p["content"], video),
                    time: str_at(&p["publishedTime"]),
                    likes: str_at(&t["likeCountNotliked"]).trim().to_owned(),
                    reply_count: str_at(&t["replyCount"]),
                    replies: token(&thread["replies"]),
                    pinned: text(&model["pinnedText"]),
                    creator: a["isCreator"] == true,
                    heart: if hearted.get(&str_at(&model["toolbarStateKey"])) == Some(&true) { str_at(&t["heartActiveTooltip"]) } else { String::new() },
                });
            } else if let Some(t) = token(&item["continuationItemRenderer"]) {
                out.cont = Some(t);
            }
        }
    });
    out
}

/// The first continuation in `v`.
fn token(v: &Value) -> Option<String> {
    let mut out = None;
    walk(v, &mut |k, v| {
        if k == "continuationCommand" && out.is_none() {
            out = v["token"].as_str().map(str::to_owned);
        }
    });
    out
}

/// A caption track as `json3`: events of words, some of them only line breaks.
fn transcript(r: &Value) -> Vec<Line> {
    let line = |e: &Value| {
        let words: String = e["segs"].as_array()?.iter().filter_map(|s| s["utf8"].as_str()).collect::<String>().replace(['\u{200b}', '\u{feff}'], "");
        let text = words.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then(|| Line { at: e["tStartMs"].as_f64().unwrap_or(0.0) / 1000.0, text })
    };
    let mut out: Vec<Line> = r["events"].as_array().into_iter().flatten().filter_map(line).collect();
    // Styled captions have each line twice, one the other's shadow.
    out.dedup();
    out
}

fn chat(r: &Value) -> ChatPage {
    let c = &r["continuationContents"]["liveChatContinuation"];
    let mut items = Vec::new();
    walk(&c["actions"], &mut |k, v| {
        if matches!(k, "liveChatTextMessageRenderer" | "liveChatPaidMessageRenderer") {
            let runs = v["message"]["runs"].as_array().into_iter().flatten();
            items.push(ChatMessage {
                author: text(&v["authorName"]),
                avatar: str_at(&v["authorPhoto"]["thumbnails"][0]["url"]),
                // A channel's own emoji is a picture: its name stands in for it.
                text: runs.map(|r| match &r["emoji"] {
                    Value::Null => str_at(&r["text"]),
                    e if e["isCustomEmoji"] == true => str_at(&e["shortcuts"][0]),
                    e => str_at(&e["emojiId"]),
                }).collect(),
                paid: text(&v["purchaseAmountText"]),
            });
        }
    });
    let next = c["continuations"][0].as_object().and_then(|o| o.values().next());
    let cont = next.and_then(|n| Some((n["continuation"].as_str()?.to_owned(), Duration::from_millis(n["timeoutMs"].as_u64().unwrap_or(5000).clamp(1000, 10_000)))));
    ChatPage { items, cont }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(start: usize, len: usize, cmd: Value) -> Value {
        json!({"startIndex": start, "length": len, "onTap": {"innertubeCommand": cmd}})
    }

    #[test]
    fn links_are_split_out_of_text() {
        // An emoji is two UTF-16 units, four bytes.
        let v = json!({"content": "😀 1:02 \u{200b} https://x.org/a... @Al #tag evil next", "commandRuns": [
            run(10, 18, json!({"urlEndpoint": {"url": "https://www.youtube.com/redirect?event=c&q=https%3A%2F%2Fx.org%2Fa%3Fb%3D1&v=me"}})),
            run(3, 4, json!({"watchEndpoint": {"videoId": "me", "startTimeSeconds": 62}})),
            run(29, 3, json!({"browseEndpoint": {"browseId": "UC1"}})),
            run(33, 4, json!({"commandMetadata": {"webCommandMetadata": {"url": "/hashtag/tag"}}, "browseEndpoint": {"browseId": "FEhashtag"}})),
            run(38, 4, json!({"urlEndpoint": {"url": "https://www.youtube.com/redirect?q=file%3A%2F%2F%2Fc"}})),
            run(43, 99, json!({"watchEndpoint": {"videoId": "other"}})),
        ]});
        let r = rich(&v, "me");
        let got: Vec<_> = r.links.iter().map(|(at, go)| (&r.text[at.clone()], go.clone())).collect();
        assert_eq!(got, [
            ("1:02", Go::Seek(62.0)),
            ("https://x.org/a...", Go::Web("https://x.org/a?b=1".into())),
            ("@Al", Go::Channel { id: "UC1".into(), name: "Al".into() }),
            ("#tag", Go::Search("#tag".into())),
            ("next", Go::Video("other".into())),
        ]);
    }

    #[test]
    fn comments_with_badges_and_replies() {
        let next = |t: &str| json!({"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": t}}}});
        let entity = |id: &str, name: &str, creator: bool| json!({"payload": {"commentEntityPayload": {"properties": {"commentId": id, "content": {"content": "Hi"}, "publishedTime": "1 day ago"},
            "author": {"channelId": "UC1", "displayName": name, "isCreator": creator, "channelCommand": {"innertubeCommand": {"browseEndpoint": {"canonicalBaseUrl": "/root"}}}},
            "toolbar": {"likeCountNotliked": "2K", "replyCount": "16", "heartActiveTooltip": "❤ by @me"}}}});
        let r = json!({
            "onResponseReceivedEndpoints": [
                {"reloadContinuationItemsCommand": {"continuationItems": [{"commentsHeaderRenderer": {"countText": {"runs": [{"text": "5,283"}, {"text": " Comments"}]}, "sortMenu": {"sortFilterSubMenuRenderer": {"subMenuItems": [
                    {"serviceEndpoint": {"continuationCommand": {"token": "top"}}}, {"serviceEndpoint": {"continuationCommand": {"token": "new"}}}]}}}}]}},
                {"reloadContinuationItemsCommand": {"continuationItems": [
                    {"commentThreadRenderer": {"replies": {"commentRepliesRenderer": {"contents": [next("replies")]}},
                        "commentViewModel": {"commentViewModel": {"commentId": "a", "toolbarStateKey": "s", "pinnedText": "Pinned by @me"}}}},
                    {"commentViewModel": {"commentId": "b"}},
                    {"continuationItemRenderer": {"button": {"buttonRenderer": {"command": {"continuationCommand": {"token": "more"}}}}}}]}}],
            "frameworkUpdates": {"entityBatchUpdate": {"mutations": [entity("b", "", false), entity("a", "@me", true),
                {"payload": {"engagementToolbarStateEntityPayload": {"key": "s", "heartState": "TOOLBAR_HEART_STATE_HEARTED"}}}]}}
        });
        let p = comments(&r, "v");
        assert_eq!((p.cont.as_deref(), p.sorts[0].as_deref(), p.sorts[1].as_deref()), (Some("more"), Some("top"), Some("new")));
        assert_eq!(p.count, "5,283");
        let (a, b) = (&p.items[0], &p.items[1]);
        assert_eq!((a.author.as_str(), a.creator, a.pinned.as_str(), a.heart.as_str(), a.replies.as_deref(), a.reply_count.as_str()), ("@me", true, "Pinned by @me", "❤ by @me", Some("replies"), "16"));
        assert_eq!((b.author.as_str(), b.creator, b.pinned.as_str(), b.heart.as_str(), b.replies.as_deref()), ("root", false, "", "", None));
    }

    #[test]
    fn chapters_once_and_no_chat_for_a_replay() {
        let ch = |ms: u64, t: &str| json!({"chapterRenderer": {"title": {"simpleText": t}, "timeRangeStartMillis": ms}});
        let r = json!({"a": [ch(0, "Intro"), ch(62_500, "Two"), ch(0, "Auto")], "liveChatRenderer": {"isReplay": true, "continuations": [{"reloadContinuationData": {"continuation": "x"}}]}});
        let e = extra(&r, &Value::Null, "v");
        assert_eq!(e.chapters, [(0.0, "Intro".into()), (62.5, "Two".into())]);
        assert_eq!(e.chat, None);
    }

    #[test]
    fn transcript_lines_from_json3() {
        let r = json!({"events": [{"tStartMs": 0, "dDurationMs": 9}, {"tStartMs": 160, "segs": [{"utf8": "hi"}, {"utf8": " \u{200b}every\none"}]}, {"tStartMs": 160, "segs": [{"utf8": "hi every one"}]}, {"tStartMs": 900, "aAppend": 1, "segs": [{"utf8": "\n"}]}]});
        assert_eq!(transcript(&r), [Line { at: 0.16, text: "hi every one".into() }]);
    }

    #[test]
    fn chat_messages_and_the_wait() {
        let r = json!({"continuationContents": {"liveChatContinuation": {
            "continuations": [{"invalidationContinuationData": {"timeoutMs": 60000, "continuation": "c"}}],
            "actions": [{"addChatItemAction": {"item": {"liveChatPaidMessageRenderer": {"authorName": {"simpleText": "@a"}, "purchaseAmountText": {"simpleText": "$5"},
                "message": {"runs": [{"text": "Hi "}, {"emoji": {"emojiId": "🔥"}}, {"emoji": {"emojiId": "UC/x", "isCustomEmoji": true, "shortcuts": [":wave:"]}}]}}}}}]}}});
        let p = chat(&r);
        assert_eq!(p.items, [ChatMessage { author: "@a".into(), avatar: String::new(), text: "Hi 🔥:wave:".into(), paid: "$5".into() }]);
        assert_eq!(p.cont, Some(("c".into(), Duration::from_secs(10))));
    }
}
