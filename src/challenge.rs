//! The puzzle in the addresses YouTube gives an account: their `n` has to be changed as its player's own script would,
//! or what they lead to is refused. yt-dlp's solver (`assets/ejs`) finds the function in that script, and QuickJS runs
//! both, out of reach of files and the network.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, anyhow, ensure};
use rquickjs::{CatchResultExt, Context, Runtime, context::EvalOptions};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::session::ORIGIN;

const SOLVER: &str = concat!(
    include_str!("../assets/ejs/lib.min.js"),
    "\nfunction require(name) { return (lib.lib ?? lib)[name]; }\nglobalThis.structuredClone ??= x => JSON.parse(JSON.stringify(x));\n",
    include_str!("../assets/ejs/core.min.js"),
    "\nJSON.stringify(jsc.default(JSON.parse(input)))"
);
/// Of `assets/ejs`: what an older one made of a script is not used.
const VERSION: &str = "0.9.0";

/// The player's script, with what the solver needs of it.
pub struct Player {
    id: String,
    /// What YouTube is told, so that it makes the puzzle for this script.
    pub sts: u32,
    code: String,
}

#[derive(Default)]
struct Kept {
    player: Option<Arc<Player>>,
    /// When YouTube was last asked for its script.
    asked: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct Solver(Arc<Mutex<Kept>>);

impl Solver {
    /// Takes some seconds with a script that is new, every few days; whoever comes meanwhile waits for it.
    pub async fn player(&self, http: &reqwest::Client) -> anyhow::Result<Arc<Player>> {
        let mut kept = self.0.lock().await;
        let wait = Duration::from_secs(if kept.player.is_some() { 6 * 3600 } else { 600 });
        if kept.asked.is_none_or(|at| at.elapsed() > wait) {
            kept.asked = Some(Instant::now());
            match fetch(http, kept.player.as_deref()).await {
                Ok(Some(p)) => kept.player = Some(Arc::new(p)),
                Ok(None) => {}
                Err(e) => log::warn!("YouTube's player script: {e:#}"),
            }
        }
        kept.player.clone().context("no player script to solve with")
    }
}

/// The script YouTube has now; None: `old` is it.
async fn fetch(http: &reqwest::Client, old: Option<&Player>) -> anyhow::Result<Option<Player>> {
    let get = async |path: &str| anyhow::Ok(http.get(format!("{ORIGIN}{path}")).timeout(Duration::from_secs(20)).send().await?.error_for_status()?.text().await?);
    let page = get("/iframe_api").await?;
    let id = page.split_once("player\\/").or(page.split_once("player/")).and_then(|(_, r)| r.get(..8)).filter(|id| id.bytes().all(|b| b.is_ascii_hexdigit())).context("its name is not on the page")?.to_owned();
    if old.is_some_and(|p| p.id == id) {
        return Ok(None);
    }
    let file = crate::session::data_dir().map(|d| d.join(format!("player-{id}-{VERSION}.js")));
    if let Some(text) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok())
        && let Some((sts, code)) = text.split_once('\n')
        && let Ok(sts) = sts.trim_start_matches('/').parse()
    {
        return Ok(Some(Player { id, sts, code: code.to_owned() }));
    }
    let script = get(&format!("/s/player/{id}/tv-player-ias.vflset/tv-player-ias.js")).await?;
    let sts = number_after(&script, "signatureTimestamp:").or(number_after(&script, "sts:")).context("it has no timestamp")?;
    let began = Instant::now();
    let mut answer = run(json!({"type": "player", "player": script, "requests": [], "output_preprocessed": true})).await?;
    let Value::String(code) = answer["preprocessed_player"].take() else { anyhow::bail!("nothing came of it") };
    log::info!("YouTube's player {id} made ready in {} ms", began.elapsed().as_millis());
    if let Some(f) = file {
        keep(&f, &format!("//{sts}\n{code}"));
    }
    Ok(Some(Player { id, sts, code }))
}

/// In place of those before it. Whole or not at all: it is run the next time.
fn keep(file: &PathBuf, text: &str) {
    let Some(dir) = file.parent() else { return };
    for old in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if old.file_name().to_str().is_some_and(|n| n.starts_with("player-") && (n.ends_with(".js") || n.ends_with(".js.new"))) {
            _ = std::fs::remove_file(old.path());
        }
    }
    let new = file.with_extension("js.new");
    if let Err(e) = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, file)) {
        log::warn!("the player script couldn't be kept: {e}");
    }
}

fn number_after(text: &str, name: &str) -> Option<u32> {
    text.match_indices(name).find_map(|(at, _)| {
        let rest = &text[at + name.len()..];
        rest[..rest.find(|c: char| !c.is_ascii_digit())?].parse().ok()
    })
}

/// The `n` in an address, a file's or a playlist's.
fn puzzle(url: &str) -> Option<&str> {
    let (rest, end) = ["?n=", "&n="].iter().find_map(|k| Some((url.split_once(k)?.1, '&'))).or_else(|| Some((url.split_once("/n/")?.1, '/')))?;
    rest.split(end).next().filter(|n| !n.is_empty())
}

/// Solves every address in `r`, an answer to a request that had `player.sts`.
pub async fn solve(player: &Player, r: &mut Value) -> anyhow::Result<()> {
    let data = &mut r["streamingData"];
    let mut urls: Vec<&mut Value> = Vec::new();
    for (key, v) in data.as_object_mut().into_iter().flatten() {
        match key.as_str() {
            "adaptiveFormats" => urls.extend(v.as_array_mut().into_iter().flatten().filter_map(|f| f.get_mut("url"))),
            "hlsManifestUrl" => urls.push(v),
            _ => {}
        }
    }
    let mut all: Vec<String> = urls.iter().filter_map(|u| puzzle(u.as_str()?)).map(str::to_owned).collect();
    all.sort();
    all.dedup();
    if all.is_empty() {
        return Ok(());
    }
    // shortcut: reads the script anew for each video (0.3 s), keep a QuickJS with it open if the start is to be faster.
    let answer = run(json!({"type": "preprocessed", "preprocessed_player": player.code, "requests": [{"type": "n", "challenges": all}]})).await?;
    let solved = &answer["responses"][0];
    ensure!(solved["type"] == "result", "not solved: {}", solved["error"].as_str().unwrap_or_default());
    for u in urls {
        let Some((url, n)) = u.as_str().and_then(|u| Some((u, puzzle(u)?))) else { continue };
        let s = solved["data"][n].as_str().filter(|s| !s.is_empty()).context("one was left out")?;
        let at = n.as_ptr() as usize - url.as_ptr() as usize;
        *u = format!("{}{s}{}", &url[..at], &url[at + n.len()..]).into();
    }
    Ok(())
}

/// The solver's answer to `input`, from a thread with the stack that reading a script this big takes.
async fn run(input: Value) -> anyhow::Result<Value> {
    let (tell, told) = tokio::sync::oneshot::channel();
    std::thread::Builder::new().name("player script".into()).stack_size(16 << 20).spawn(move || _ = tell.send(evaluate(&input.to_string())))?;
    told.await?
}

fn evaluate(input: &str) -> anyhow::Result<Value> {
    let (runtime, began) = (Runtime::new()?, Instant::now());
    runtime.set_max_stack_size(12 << 20);
    runtime.set_memory_limit(1 << 30);
    runtime.set_interrupt_handler(Some(Box::new(move || began.elapsed() > Duration::from_secs(40))));
    Context::full(&runtime)?.with(|ctx| {
        ctx.globals().set("input", input)?;
        let mut sloppy = EvalOptions::default();
        sloppy.strict = false;
        let answer: String = ctx.eval_with_options(SOLVER, sloppy).catch(&ctx).map_err(|e| anyhow!("{e}"))?;
        Ok(serde_json::from_str(&answer)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puzzles_are_found_in_addresses() {
        assert_eq!(puzzle("https://a/videoplayback?expire=1&n=Ab-c_9&ip=1"), Some("Ab-c_9"));
        assert_eq!(puzzle("https://a/videoplayback?n=Abc"), Some("Abc"));
        assert_eq!(puzzle("https://a/api/manifest/hls_variant/expire/1/n/Abc/ip/1"), Some("Abc"));
        assert_eq!(puzzle("https://a/videoplayback?sn=1&mn=2"), None);
        assert_eq!(number_after("a.sts:x,b={signatureTimestamp:20802,c", "signatureTimestamp:"), Some(20802));
    }

    #[tokio::test]
    async fn every_address_gets_its_own_answer() {
        let player = Player { id: String::new(), sts: 0, code: "_result.n = n => [...n].reverse().join('')".into() };
        let mut r = json!({"streamingData": {"adaptiveFormats": [{"url": "https://a/v?n=abc&x=1"}, {"url": "https://a/v?x=1&n=def"}, {"url": "https://a/v"}], "hlsManifestUrl": "https://a/n/ghi/x"}});
        solve(&player, &mut r).await.unwrap();
        assert_eq!(r, json!({"streamingData": {"adaptiveFormats": [{"url": "https://a/v?n=cba&x=1"}, {"url": "https://a/v?x=1&n=fed"}, {"url": "https://a/v"}], "hlsManifestUrl": "https://a/n/ihg/x"}}));
        // Nor does a script that is no good hang or bring the app down.
        let bad = Player { id: String::new(), sts: 0, code: "throw 1".into() };
        assert!(solve(&bad, &mut r).await.is_err());
    }
}