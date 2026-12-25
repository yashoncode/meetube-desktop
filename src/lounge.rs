//! The app as a television: a phone's MeeTube, or YouTube, links with a code and sends its videos
//! here. It goes through YouTube's own service for televisions, so nothing is opened on the network.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;

const API: &str = "https://www.youtube.com/api/lounge";
const NAME: &str = "MeeTube PC";
/// YouTube says something at least this often.
const SILENCE: Duration = Duration::from_secs(60);

/// What a phone asks for.
#[derive(Debug, PartialEq)]
pub enum Cmd {
    /// The names of the phones connected now.
    Phones(Vec<String>),
    Play { ids: Vec<String>, index: usize, at: f64, list: String },
    Add(Vec<String>),
    Resume,
    Pause,
    Stop,
    Next,
    Previous,
    Seek(f64),
    Volume { to: Option<f64>, by: f64, muted: Option<bool> },
    /// What is playing, and how loud.
    Ask,
    /// The code asked for here.
    Code(Result<String, String>),
}

pub type Told = (&'static str, Vec<(&'static str, String)>);

pub enum Say {
    Tell(Told),
    /// Asks for a code to link a phone with.
    Code,
}

/// Talks to the phones until it is dropped.
pub struct Lounge(UnboundedSender<Say>);

impl Lounge {
    pub fn start(http: reqwest::Client, file: PathBuf, on: impl Fn(Cmd) + Send + Sync + 'static) -> Self {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(run(http, file, rx, on));
        Self(tx)
    }

    pub fn say(&self, s: Say) {
        _ = self.0.send(s);
    }
}

/// What YouTube knows this app by: phones linked with it find it again.
#[derive(serde::Serialize, serde::Deserialize)]
struct Screen {
    id: String,
    secret: Option<String>,
    device: String,
}

async fn run(http: reqwest::Client, file: PathBuf, mut rx: UnboundedReceiver<Say>, on: impl Fn(Cmd)) {
    let mut wait = Duration::from_secs(5);
    // A code that was asked for before there was a connection.
    let mut code = false;
    loop {
        let began = Instant::now();
        let Err(e) = connected(&http, &file, &mut rx, &mut code, &on).await else { return };
        log::warn!("phones: {e:#}");
        on(Cmd::Phones(Vec::new()));
        if std::mem::take(&mut code) {
            on(Cmd::Code(Err("Couldn't reach YouTube. Try again.".into())));
        }
        if began.elapsed() > Duration::from_secs(120) {
            wait = Duration::from_secs(5);
        }
        let until = Instant::now() + wait;
        wait = (wait * 2).min(Duration::from_secs(60));
        loop {
            match tokio::time::timeout_at(until, rx.recv()).await {
                Err(_) => break,
                Ok(None) => return,
                Ok(Some(Say::Code)) => {
                    code = true;
                    break;
                }
                Ok(Some(Say::Tell(_))) => {}
            }
        }
    }
}

/// One connection, until it is over: with an error, or because the app let go.
async fn connected(http: &reqwest::Client, file: &Path, rx: &mut UnboundedReceiver<Say>, code: &mut bool, on: &impl Fn(Cmd)) -> anyhow::Result<()> {
    let (screen, token) = screen(http, file).await?;
    let mut common = vec![
        ("device", "LOUNGE_SCREEN".to_owned()),
        ("id", screen.device.clone()),
        ("name", NAME.into()),
        ("app", "lb-v4".into()),
        ("theme", "cl".into()),
        ("cst", "m".into()),
        ("capabilities", "dsp,mic,dpa".into()),
        ("mdxVersion", "2".into()),
        ("loungeIdToken", token.clone()),
        ("VER", "8".into()),
        ("v", "2".into()),
        ("t", "1".into()),
        ("zx", crate::yt::nonce()),
    ];
    if let Some(s) = &screen.secret {
        common.extend([("screenIdSecret", s.clone()), ("enforce_screen_id_secret_validation", "true".into())]);
    }
    let bind = format!("{API}/bc/bind");
    let mut rid = 10_000u32;
    let first = ask(http.post(&bind).query(&common).query(&[("RID", rid.to_string()), ("CVER", "1".into())]).form(&[("count", "0")])).await?;
    let mut heard = Heard { buf: first.into_bytes(), ..Default::default() };
    let mut phones = Vec::new();
    heard.take(&mut phones, on);
    anyhow::ensure!(!heard.sid.is_empty() && !heard.gsid.is_empty(), "no channel");
    let mut said = 0;
    if std::mem::take(code) {
        on(Cmd::Code(link_code(http, &screen, &token).await));
    }
    loop {
        let opened = Instant::now();
        let stream = [("RID", "rpc".to_owned()), ("CI", "0".into()), ("SID", heard.sid.clone()), ("gsessionid", heard.gsid.clone()), ("AID", heard.aid.to_string()), ("TYPE", "xmlhttp".into())];
        // Packed, it would come in lumps.
        let req = http.get(&bind).header("Accept-Encoding", "identity").query(&common).query(&stream);
        let mut r = send(req).await?;
        heard.buf.clear();
        loop {
            tokio::select! {
                chunk = tokio::time::timeout(SILENCE, r.chunk()) => match chunk {
                    Ok(Ok(Some(b))) => {
                        heard.buf.extend_from_slice(&b);
                        heard.take(&mut phones, on);
                        anyhow::ensure!(!heard.over, "YouTube closed the channel");
                    }
                    // It ends every few minutes, and goes on in another.
                    _ => break,
                },
                say = rx.recv() => match say {
                    None => return Ok(()),
                    Some(Say::Code) => on(Cmd::Code(link_code(http, &screen, &token).await)),
                    Some(Say::Tell((name, fields))) => {
                        rid += 1;
                        let mut form = vec![("count".to_owned(), "1".to_owned()), ("ofs".into(), said.to_string()), ("req0__sc".into(), name.to_owned())];
                        form.extend(fields.into_iter().map(|(k, v)| (format!("req0_{k}"), v)));
                        said += 1;
                        let to = [("SID", heard.sid.clone()), ("gsessionid", heard.gsid.clone()), ("RID", rid.to_string()), ("AID", heard.aid.to_string())];
                        ask(http.post(&bind).query(&common).query(&to).form(&form)).await?;
                    }
                },
            }
        }
        if opened.elapsed() < Duration::from_secs(1) {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

/// The answer's text. No address in the error: the token is in it.
async fn ask(req: reqwest::RequestBuilder) -> anyhow::Result<String> {
    let r = send(req.timeout(Duration::from_secs(15))).await?;
    Ok(r.text().await.map_err(reqwest::Error::without_url)?)
}

/// Sends it, again too where only the network failed: a new channel would lose what the phones say meanwhile.
async fn send(req: reqwest::RequestBuilder) -> anyhow::Result<reqwest::Response> {
    let mut left = 3;
    loop {
        let again = req.try_clone().ok_or_else(|| anyhow::anyhow!("can't be sent twice"))?;
        let e = match tokio::time::timeout(SILENCE, again.send()).await {
            Ok(Ok(r)) => match r.error_for_status() {
                Ok(r) => return Ok(r),
                Err(e) if e.status().is_some_and(|s| s.is_client_error()) => return Err(e.without_url().into()),
                Err(e) => e.without_url().into(),
            },
            Ok(Err(e)) => e.without_url().into(),
            Err(e) => anyhow::Error::from(e),
        };
        if left == 0 {
            return Err(e);
        }
        left -= 1;
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// The screen kept in `file`, or a new one where YouTube knows it no more; and a token for it.
async fn screen(http: &reqwest::Client, file: &Path) -> anyhow::Result<(Screen, String)> {
    let kept = std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Screen>(&b).ok());
    if let Some(s) = kept {
        let r = http.post(format!("{API}/pairing/get_lounge_token_batch")).form(&[("screen_ids", &s.id)]).timeout(Duration::from_secs(15)).send().await?;
        if r.status().is_success() {
            if let Some(t) = token(&r.json().await?) {
                return Ok((s, t));
            }
        } else {
            anyhow::ensure!([400, 404].contains(&r.status().as_u16()), "no token: {}", r.status());
        }
        log::warn!("phones: YouTube forgot this screen; they have to be linked again");
    }
    let r: Value = serde_json::from_str(&ask(http.get(format!("{API}/pairing/generate_screen_id?enable_screen_id_secret_generation=true"))).await?)?;
    let id = r["screenId"].as_str().ok_or_else(|| anyhow::anyhow!("no screen"))?.to_owned();
    let s = Screen { id, secret: r["screenIdSecret"].as_str().map(str::to_owned), device: format!("{}{}", crate::yt::nonce(), crate::yt::nonce()) };
    let r = serde_json::from_str(&ask(http.post(format!("{API}/pairing/get_lounge_token_batch")).form(&[("screen_ids", &s.id)])).await?)?;
    let t = token(&r).ok_or_else(|| anyhow::anyhow!("no token"))?;
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(file, serde_json::to_vec(&s)?)?;
    Ok((s, t))
}

fn token(r: &Value) -> Option<String> {
    r["screens"][0]["loungeToken"].as_str().map(str::to_owned)
}

async fn link_code(http: &reqwest::Client, s: &Screen, token: &str) -> Result<String, String> {
    let mut form = vec![("lounge_token", token), ("screen_id", &s.id), ("access_type", "permanent"), ("app", "lb-v4"), ("device_id", &s.device), ("screen_name", NAME)];
    form.extend(s.secret.as_deref().map(|x| ("screenIdSecret", x)));
    let code = ask(http.post(format!("{API}/pairing/get_pairing_code?ctx=pair")).form(&form)).await.map_err(|e| {
        log::warn!("no code: {e:#}");
        "YouTube gave no code.".to_owned()
    })?;
    let digits: Vec<char> = code.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() { Err("YouTube gave no code.".into()) } else { Ok(digits.chunks(3).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")) }
}

/// What came in on the channel, and how far it was read.
#[derive(Default)]
struct Heard {
    buf: Vec<u8>,
    sid: String,
    gsid: String,
    aid: i64,
    over: bool,
}

impl Heard {
    /// Hands on every whole message in `buf`: each is its length on a line, then a list.
    fn take(&mut self, phones: &mut Vec<(String, String)>, on: &impl Fn(Cmd)) {
        while let Some(start) = self.buf.iter().position(|b| *b == b'[') {
            let mut it = serde_json::Deserializer::from_slice(&self.buf[start..]).into_iter::<Value>();
            let list = match it.next() {
                Some(Ok(v)) => v,
                Some(Err(e)) if !e.is_eof() => {
                    self.over = true;
                    return;
                }
                // The rest is on its way.
                _ => return,
            };
            let end = start + it.byte_offset();
            self.buf.drain(..end);
            for m in list.as_array().into_iter().flatten() {
                let Some(id) = m[0].as_i64() else { continue };
                let (name, with) = (m[1][0].as_str().unwrap_or_default(), &m[1][1]);
                match name {
                    "c" => self.sid = with.as_str().unwrap_or_default().to_owned(),
                    "S" => self.gsid = with.as_str().unwrap_or_default().to_owned(),
                    "stop" => self.over = true,
                    // Heard before.
                    _ if id <= self.aid => continue,
                    _ => {
                        if let Some(c) = command(name, with, phones) {
                            on(c);
                        }
                    }
                }
                self.aid = self.aid.max(id);
            }
        }
    }
}

/// A message from a phone. `phones`: the ids and names of those here.
fn command(name: &str, with: &Value, phones: &mut Vec<(String, String)>) -> Option<Cmd> {
    let text = |k: &str| with[k].as_str().unwrap_or_default().to_owned();
    let number = |k: &str| with[k].as_str().and_then(|s| s.parse::<f64>().ok()).or(with[k].as_f64()).filter(|n| n.is_finite());
    let ids = || -> Vec<String> {
        let all = [text("videoIds"), text("videoId")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
        all.split(',').filter(|i| i.len() == 11 && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).take(200).map(str::to_owned).collect()
    };
    let names = |p: &[(String, String)]| Some(Cmd::Phones(p.iter().map(|p| p.1.clone()).collect()));
    Some(match name {
        "loungeStatus" => {
            let all: Value = serde_json::from_str(&text("devices")).unwrap_or(json!([]));
            *phones = all.as_array().into_iter().flatten().filter(|d| d["type"] == "REMOTE_CONTROL").map(|d| (d["id"].as_str().unwrap_or_default().to_owned(), d["name"].as_str().unwrap_or(crate::lang::tr("Phone")).to_owned())).collect();
            return names(phones);
        }
        "remoteConnected" => {
            phones.retain(|p| p.0 != text("id"));
            phones.push((text("id"), text("name")));
            return names(phones);
        }
        "remoteDisconnected" => {
            phones.retain(|p| p.0 != text("id"));
            return names(phones);
        }
        "setPlaylist" | "setVideo" => {
            let ids = ids();
            let one = text("videoId");
            // The index is of the whole list: what it names wins.
            let index = ids.iter().position(|i| *i == one).unwrap_or(number("currentIndex").unwrap_or(0.0).max(0.0) as usize);
            if index >= ids.len() {
                return None;
            }
            Cmd::Play { ids, index, at: number("currentTime").unwrap_or(0.0).max(0.0), list: text("listId") }
        }
        "addVideo" => Cmd::Add(ids()),
        "play" => Cmd::Resume,
        "pause" => Cmd::Pause,
        "stopVideo" => Cmd::Stop,
        "next" => Cmd::Next,
        "previous" => Cmd::Previous,
        "seekTo" => Cmd::Seek(number("newTime").or(number("currentTime"))?.max(0.0)),
        "setVolume" => Cmd::Volume { to: number("volume").map(|v| v.clamp(0.0, 100.0)), by: number("delta").unwrap_or(0.0), muted: with["muted"].as_str().map(|m| m == "true") },
        "mute" | "unMute" => Cmd::Volume { to: None, by: 0.0, muted: Some(name == "mute") },
        "getNowPlaying" | "getVolume" => Cmd::Ask,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn hears_a_phone_in_pieces_and_once() {
        let got = RefCell::new(Vec::new());
        let on = |c| got.borrow_mut().push(c);
        let (mut h, mut phones) = (Heard::default(), Vec::new());
        let all = concat!(
            "99\n[[0,[\"c\",\"SID1\",\"\",8]]\n,[1,[\"S\",\"GS\"]]\n]\n",
            "9\n[[2,[\"remoteConnected\",{\"id\":\"p\",\"name\":\"Ann's phone\"}]]\n]\n",
            "9\n[[3,[\"noop\"]]]9\n[[4,[\"setPlaylist\",{\"videoIds\":\"aaaaaaaaaaa,bad,bbbbbbbbbbb\",\"videoId\":\"bbbbbbbbbbb\",\"currentIndex\":\"2\",\"currentTime\":\"30.5\",\"listId\":\"L\"}]]]",
            "9\n[[4,[\"pause\"]]]9\n[[5,[\"seekTo\",{\"newTime\":\"95.5\"}]],[6,[\"setVolume\",{\"volume\":\"40\",\"muted\":\"false\"}]]]"
        );
        for b in all.as_bytes().chunks(7) {
            h.buf.extend_from_slice(b);
            h.take(&mut phones, &on);
        }
        assert_eq!((h.sid.as_str(), h.gsid.as_str(), h.aid, h.over), ("SID1", "GS", 6, false));
        let play = Cmd::Play { ids: vec!["aaaaaaaaaaa".into(), "bbbbbbbbbbb".into()], index: 1, at: 30.5, list: "L".into() };
        assert_eq!(*got.borrow(), [Cmd::Phones(vec!["Ann's phone".into()]), play, Cmd::Seek(95.5), Cmd::Volume { to: Some(40.0), by: 0.0, muted: Some(false) }]);
    }
}
