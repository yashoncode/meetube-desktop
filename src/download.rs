//! Keeping a video as a file: YouTube's picture and sound come as two fragmented MP4s, fetched a
//! piece at a time, and leave as one plain MP4 that any player opens.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use anyhow::{Context, ensure};
use tokio::io::AsyncWriteExt;

use crate::yt::{Streams, VISION_UA, Yt};

/// A longer request is slowed down to the video's own pace.
const PIECE: u64 = 10 << 20;
/// Failures in a row before a download is given up.
const TRIES: u32 = 6;

/// What to keep.
#[derive(Clone)]
pub struct Want {
    pub id: String,
    /// The picture at most this tall; 0 is the sound alone.
    pub height: u32,
    /// The sound alone made an MP3 of this many kilobits a second; 0 as YouTube has it.
    pub mp3: u32,
    /// The sound: see [`Streams::audio`].
    pub track: Option<String>,
    pub language: String,
    pub dubs: bool,
}

/// How much is here, of how much. 0 of 0 until YouTube has said.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

/// Why there is nothing to fetch.
pub const NO_FILE: &str = "YouTube has no file of this video to keep";

/// A file that goes when this does, unless it was renamed first.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Want {
    /// The addresses and sizes of the picture (unless only the sound is kept) and the sound.
    fn parts(&self, s: &Streams) -> anyhow::Result<Vec<(String, u64)>> {
        let a = s.audio(self.track.as_deref(), &self.language, self.dubs);
        ensure!(a.aac_size > 0, NO_FILE);
        let sound = (a.aac_url.clone(), a.aac_size);
        if self.height == 0 {
            return Ok(vec![sound]);
        }
        let v = s.keepable(self.height).context(NO_FILE)?;
        Ok(vec![(v.url.clone(), v.size), sound])
    }
}

/// Fetches `want` into `to`, whose folder is made. Dropped halfway, it leaves nothing behind.
pub async fn fetch(yt: &Yt, want: &Want, to: &Path, progress: &Progress) -> anyhow::Result<()> {
    let dir = to.parent().context("no folder")?;
    std::fs::create_dir_all(dir).with_context(|| crate::trf!("{} can't be made", dir.display()))?;
    let parts = want.parts(&yt.streams(&want.id).await?)?;
    progress.done.store(0, Relaxed);
    progress.total.store(parts.iter().map(|p| p.1).sum(), Relaxed);
    let files: Vec<Temp> = (0..parts.len()).map(|i| Temp(to.with_added_extension(format!("{i}.part")))).collect();
    let one = |i: usize| part(yt, want, i, &parts, &files[i].0, progress);
    if parts.len() == 2 {
        tokio::try_join!(one(0), one(1))?;
    } else {
        one(0).await?;
    }
    let to_part = to.with_added_extension("part");
    let (kbps, title) = (want.mp3, to.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    // The files go along: when this is called off, they are let go of before they are deleted.
    let whole = tokio::task::spawn_blocking(move || -> anyhow::Result<Temp> {
        let whole = Temp(to_part);
        mux(&files.iter().map(|f| f.0.clone()).collect::<Vec<_>>(), &whole.0)?;
        if kbps == 0 {
            return Ok(whole);
        }
        let mp3 = Temp(whole.0.with_extension("part2"));
        crate::mpv::to_mp3(&title, kbps, &whole.0, &mp3.0).map_err(anyhow::Error::msg)?;
        Ok(mp3)
    })
    .await??;
    std::fs::rename(&whole.0, to)?;
    Ok(())
}

async fn part(yt: &Yt, want: &Want, i: usize, parts: &[(String, u64)], to: &Path, progress: &Progress) -> anyhow::Result<()> {
    let (mut url, size) = parts[i].clone();
    let mut file = tokio::fs::File::create(to).await?;
    let (mut at, mut failed) = (0, 0);
    while at < size {
        let before = at;
        let e = match piece(yt, &url, &mut at, size, &mut file, progress).await {
            Ok(()) => {
                failed = 0;
                continue;
            }
            Err(e) => e,
        };
        // A disk that is full stays full.
        ensure!(e.downcast_ref::<std::io::Error>().is_none(), e);
        failed = if at > before { 1 } else { failed + 1 };
        log::warn!("download {} at {at} of {size}: {e:#}", want.id);
        if failed >= TRIES {
            return Err(e);
        }
        tokio::time::sleep(Duration::from_secs(1 << failed.min(4))).await;
        // A link that was refused stays refused: others are asked for. The same file has the same size.
        if let Ok(s) = yt.streams(&want.id).await
            && let Some(p) = want.parts(&s).ok().and_then(|p| p.into_iter().nth(i)).filter(|p| p.1 == size)
        {
            url = p.0;
        }
    }
    file.flush().await?;
    Ok(())
}

/// The next piece from `at`, which goes up by what was written.
async fn piece(yt: &Yt, url: &str, at: &mut u64, size: u64, file: &mut tokio::fs::File, progress: &Progress) -> anyhow::Result<()> {
    const QUIET: Duration = Duration::from_secs(20);
    let end = (*at + PIECE).min(size);
    let get = yt.http.get(url).header("User-Agent", VISION_UA).header("Range", format!("bytes={at}-{}", end - 1));
    let mut r = tokio::time::timeout(QUIET, get.send()).await??;
    ensure!(r.status() == reqwest::StatusCode::PARTIAL_CONTENT, "YouTube answered {}", r.status());
    while *at < end {
        let bytes = tokio::time::timeout(QUIET, r.chunk()).await??.context("cut off")?;
        ensure!(*at + bytes.len() as u64 <= end, "more than was asked for");
        file.write_all(&bytes).await?;
        *at += bytes.len() as u64;
        progress.done.fetch_add(bytes.len() as u64, Relaxed);
    }
    Ok(())
}

/// `title` as a file's name, with what tells the copies of one video apart.
pub fn file_name(title: &str, height: u32, mp3: bool) -> String {
    let clean: String = title.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let name: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    let name = name.trim_matches(['.', ' ']);
    let name = if name.is_empty() { "Video" } else { name };
    match height {
        0 if mp3 => format!("{name}.mp3"),
        0 => format!("{name}.m4a"),
        h => format!("{name} [{h}p].mp4"),
    }
}

/// Where files go: "MeeTube" in the user's downloads.
pub fn folder() -> PathBuf {
    #[cfg(windows)]
    let own = windows::Storage::UserDataPaths::GetDefault().and_then(|p| p.Downloads()).ok().map(|p| PathBuf::from(p.to_os_string()));
    // ponytail: a Downloads renamed on Linux isn't followed; read XDG_DOWNLOAD_DIR if it is missed.
    #[cfg(not(windows))]
    let own: Option<PathBuf> = None;
    own.filter(|p| !p.as_os_str().is_empty()).or_else(|| Some(std::env::home_dir()?.join("Downloads"))).unwrap_or_default().join("MeeTube")
}

// ---------------------------------------------------------------------- MP4

struct Sample {
    size: u32,
    lasts: u32,
    /// Shown this much later than it is decoded.
    shift: i32,
    key: bool,
}

/// Samples that lie together in the file.
struct Run {
    at: u64,
    bytes: u64,
    samples: u32,
    /// When it starts, in the track's own time.
    time: u64,
}

struct Track {
    mvhd: Vec<u8>,
    trak: Vec<u8>,
    scale: u32,
    lasts: u64,
    samples: Vec<Sample>,
    runs: Vec<Run>,
}

fn be32(b: &[u8], at: usize) -> anyhow::Result<u32> {
    Ok(u32::from_be_bytes(b.get(at..at + 4).context("a short box")?.try_into()?))
}

fn be64(b: &[u8], at: usize) -> anyhow::Result<u64> {
    Ok(u64::from_be_bytes(b.get(at..at + 8).context("a short box")?.try_into()?))
}

/// The boxes in `b`: what each is called, and what is in it.
fn boxes(mut b: &[u8]) -> anyhow::Result<Vec<([u8; 4], &[u8])>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let size = be32(b, 0)? as usize;
        ensure!((8..=b.len()).contains(&size), "a box of a wrong size");
        out.push((b[4..8].try_into()?, &b[8..size]));
        b = &b[size..];
    }
    Ok(out)
}

fn child<'a>(b: &'a [u8], kind: &[u8; 4]) -> anyhow::Result<&'a [u8]> {
    boxes(b)?.into_iter().find(|c| c.0 == *kind).map(|c| c.1).with_context(|| format!("no {}", String::from_utf8_lossy(kind)))
}

fn boxed(kind: &[u8; 4], inside: &[u8]) -> Vec<u8> {
    [&(inside.len() as u32 + 8).to_be_bytes(), &kind[..], inside].concat()
}

/// `b` with what `change` makes of each box in it.
fn rebuilt(b: &[u8], mut change: impl FnMut(&[u8; 4], &[u8]) -> anyhow::Result<Vec<u8>>) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    for (kind, inside) in boxes(b)? {
        out.extend(boxed(&kind, &change(&kind, inside)?));
    }
    Ok(out)
}

/// Writes how long it lasts, `at` bytes in (`at1` in the 64 bit kind of the box).
fn set_lasts(b: &mut [u8], at: usize, at1: usize, lasts: u64) -> anyhow::Result<()> {
    if b.first() == Some(&1) {
        b.get_mut(at1..at1 + 8).context("a short box")?.copy_from_slice(&lasts.to_be_bytes());
    } else {
        b.get_mut(at..at + 4).context("a short box")?.copy_from_slice(&u32::try_from(lasts).unwrap_or(u32::MAX).to_be_bytes());
    }
    Ok(())
}

/// The track in a fragmented MP4.
fn track(f: &mut (impl Read + Seek)) -> anyhow::Result<Track> {
    let len = f.seek(SeekFrom::End(0))?;
    let (mut at, mut t, mut usual) = (0, None::<Track>, [0u32; 3]);
    while at < len {
        f.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        f.read_exact(&mut head[..8])?;
        let (mut size, mut start) = (u64::from(be32(&head, 0)?), 8);
        if size == 1 {
            f.read_exact(&mut head[8..])?;
            (size, start) = (be64(&head, 8)?, 16);
        }
        ensure!(size >= start && size <= len - at, "the file is cut short");
        let mut inside = || -> anyhow::Result<Vec<u8>> {
            ensure!(size < 64 << 20, "a box of a wrong size");
            let mut b = vec![0; (size - start) as usize];
            f.read_exact(&mut b)?;
            Ok(b)
        };
        match &head[4..8] {
            b"moov" => {
                let moov = inside()?;
                let trak = child(&moov, b"trak")?.to_vec();
                let mdhd = child(child(&trak, b"mdia")?, b"mdhd")?;
                let scale = be32(mdhd, if mdhd.first() == Some(&1) { 20 } else { 12 })?;
                ensure!(scale > 0, "no time scale");
                if let Ok(trex) = child(&moov, b"mvex").and_then(|m| child(m, b"trex")) {
                    usual = [be32(trex, 12)?, be32(trex, 16)?, be32(trex, 20)?];
                }
                t = Some(Track { mvhd: child(&moov, b"mvhd")?.to_vec(), trak, scale, lasts: 0, samples: Vec::new(), runs: Vec::new() });
            }
            b"moof" => fragment(t.as_mut().context("no moov")?, &inside()?, at, usual)?,
            _ => {}
        }
        at += size;
    }
    let t = t.context("no moov")?;
    ensure!(!t.samples.is_empty(), "nothing in the file");
    Ok(t)
}

/// Adds the samples a `moof` at `moof_at` lists; `usual` is what they are when it doesn't say.
fn fragment(t: &mut Track, moof: &[u8], moof_at: u64, [mut lasts, mut size, mut flags]: [u32; 3]) -> anyhow::Result<()> {
    let traf = child(moof, b"traf")?;
    let tfhd = child(traf, b"tfhd")?;
    let (has, mut p, mut base) = (be32(tfhd, 0)?, 8, moof_at);
    if has & 0x1 != 0 {
        base = be64(tfhd, p)?;
        p += 8;
    }
    if has & 0x2 != 0 {
        p += 4;
    }
    for (bit, v) in [(0x8, &mut lasts), (0x10, &mut size), (0x20, &mut flags)] {
        if has & bit != 0 {
            *v = be32(tfhd, p)?;
            p += 4;
        }
    }
    if let Ok(tfdt) = child(traf, b"tfdt") {
        let time = if tfdt.first() == Some(&1) { be64(tfdt, 4)? } else { be32(tfdt, 4)?.into() };
        // A hole is filled by the picture before it, or the sound would run ahead.
        if let Some(last) = t.samples.last_mut().filter(|_| time > t.lasts) {
            last.lasts = last.lasts.saturating_add(u32::try_from(time - t.lasts)?);
            t.lasts = time;
        }
    }
    let mut next = base;
    for (_, trun) in boxes(traf)?.into_iter().filter(|b| b.0 == *b"trun") {
        let (has, n, mut p) = (be32(trun, 0)?, be32(trun, 4)?, 8);
        let mut field = |bit: u32| -> anyhow::Result<Option<u32>> {
            if has & bit == 0 {
                return Ok(None);
            }
            p += 4;
            be32(trun, p - 4).map(Some)
        };
        let at = field(0x1)?.map_or(Some(next), |o| base.checked_add_signed((o as i32).into())).context("a wrong offset")?;
        let first = field(0x4)?;
        let mut run = Run { at, bytes: 0, samples: n, time: t.lasts };
        for i in 0..n {
            let s = Sample {
                lasts: field(0x100)?.unwrap_or(lasts),
                size: field(0x200)?.unwrap_or(size),
                key: field(0x400)?.or(first.filter(|_| i == 0)).unwrap_or(flags) & 0x10000 == 0,
                shift: field(0x800)?.unwrap_or(0) as i32,
            };
            run.bytes += u64::from(s.size);
            t.lasts += u64::from(s.lasts);
            t.samples.push(s);
        }
        next = at + run.bytes;
        t.runs.push(run);
    }
    Ok(())
}

/// One row for each stretch of equal values: how many, and which.
fn stretches(values: impl Iterator<Item = u32>) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for v in values {
        match out.last_mut() {
            Some(l) if l.1 == v => l.0 += 1,
            _ => out.push((1, v)),
        }
    }
    out
}

fn table(kind: &[u8; 4], version: u8, rows: usize, words: impl Iterator<Item = u32>) -> Vec<u8> {
    let head = [u32::from(version) << 24, rows as u32];
    boxed(kind, &head.into_iter().chain(words).flat_map(u32::to_be_bytes).collect::<Vec<_>>())
}

impl Track {
    /// Its tables, now that it is in one piece, with its runs at `at`.
    fn stbl(&self, old: &[u8], at: &[u64]) -> anyhow::Result<Vec<u8>> {
        let mut out = boxed(b"stsd", child(old, b"stsd")?);
        let times = stretches(self.samples.iter().map(|s| s.lasts));
        out.extend(table(b"stts", 0, times.len(), times.iter().flat_map(|r| [r.0, r.1])));
        if self.samples.iter().any(|s| s.shift != 0) {
            let shifts = stretches(self.samples.iter().map(|s| s.shift as u32));
            let below = self.samples.iter().any(|s| s.shift < 0);
            out.extend(table(b"ctts", below.into(), shifts.len(), shifts.iter().flat_map(|r| [r.0, r.1])));
        }
        if self.samples.iter().any(|s| !s.key) {
            let keys: Vec<u32> = (1..).zip(&self.samples).filter(|s| s.1.key).map(|s| s.0).collect();
            out.extend(table(b"stss", 0, keys.len(), keys.iter().copied()));
        }
        let mut chunks: Vec<[u32; 3]> = Vec::new();
        for (i, r) in (1..).zip(&self.runs) {
            if chunks.last().is_none_or(|c| c[1] != r.samples) {
                chunks.push([i, r.samples, 1]);
            }
        }
        out.extend(table(b"stsc", 0, chunks.len(), chunks.iter().flatten().copied()));
        // Its second word is a size they all share; none do.
        out.extend(table(b"stsz", 0, 0, std::iter::once(self.samples.len() as u32).chain(self.samples.iter().map(|s| s.size))));
        out.extend(table(b"co64", 0, at.len(), at.iter().flat_map(|a| [(a >> 32) as u32, *a as u32])));
        Ok(out)
    }

    fn trak(&self, id: u32, scale: u32, at: &[u64]) -> anyhow::Result<Vec<u8>> {
        let lasts = self.lasts_in(scale);
        let inside = rebuilt(&self.trak, |kind, b| {
            let mut b = b.to_vec();
            match kind {
                b"tkhd" => {
                    let to = if b.first() == Some(&1) { 20 } else { 12 };
                    b.get_mut(to..to + 4).context("a short box")?.copy_from_slice(&id.to_be_bytes());
                    set_lasts(&mut b, 20, 28, lasts)?;
                }
                b"edts" => {
                    b = rebuilt(&b, |_, e| {
                        let mut e = e.to_vec();
                        let last = (be32(&e, 4)? as usize).checked_sub(1).context("an empty list")?;
                        set_lasts(&mut e, 8 + last * 12, 8 + last * 20, lasts)?;
                        Ok(e)
                    })?;
                }
                b"mdia" => {
                    b = rebuilt(&b, |kind, b| {
                        let mut b = b.to_vec();
                        match kind {
                            b"mdhd" => set_lasts(&mut b, 16, 24, self.lasts)?,
                            b"minf" => b = rebuilt(&b, |kind, b| if kind == b"stbl" { self.stbl(b, at) } else { Ok(b.to_vec()) })?,
                            _ => {}
                        }
                        Ok(b)
                    })?;
                }
                _ => {}
            }
            Ok(b)
        })?;
        Ok(boxed(b"trak", &inside))
    }

    fn lasts_in(&self, scale: u32) -> u64 {
        (u128::from(self.lasts) * u128::from(scale) / u128::from(self.scale)) as u64
    }
}

/// Puts the tracks of the fragmented MP4s `from` into one plain MP4, its index in front.
fn mux(from: &[PathBuf], to: &Path) -> anyhow::Result<()> {
    let mut files = from.iter().map(|p| Ok(BufReader::new(File::open(p)?))).collect::<anyhow::Result<Vec<_>>>()?;
    let tracks = files.iter_mut().map(track).collect::<anyhow::Result<Vec<_>>>()?;
    // Picture and sound that go together lie together.
    let mut order: Vec<(f64, usize, &Run)> = tracks.iter().enumerate().flat_map(|(i, t)| t.runs.iter().map(move |r| (r.time as f64 / f64::from(t.scale), i, r))).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    let mut mvhd = tracks[0].mvhd.clone();
    let scale = be32(&mvhd, if mvhd.first() == Some(&1) { 20 } else { 12 })?;
    set_lasts(&mut mvhd, 16, 24, tracks.iter().map(|t| t.lasts_in(scale)).max().unwrap_or(0))?;
    let next = mvhd.len().checked_sub(4).context("a short box")?;
    mvhd[next..].copy_from_slice(&(tracks.len() as u32 + 1).to_be_bytes());

    let ftyp = boxed(b"ftyp", if tracks.len() == 1 { b"M4A \0\0\0\0M4A mp42isom" } else { b"isom\0\0\x02\0isomiso2mp41" });
    let moov = |start: u64| -> anyhow::Result<Vec<u8>> {
        let (mut at, mut places) = (start, vec![Vec::new(); tracks.len()]);
        for (_, i, r) in &order {
            places[*i].push(at);
            at += r.bytes;
        }
        let mut inside = boxed(b"mvhd", &mvhd);
        for (i, t) in tracks.iter().enumerate() {
            inside.extend(t.trak(i as u32 + 1, scale, &places[i])?);
        }
        Ok(boxed(b"moov", &inside))
    };
    // Where things lie doesn't change how long the index is.
    let start = (ftyp.len() + moov(0)?.len() + 16) as u64;
    let mut out = BufWriter::with_capacity(1 << 20, File::create(to)?);
    out.write_all(&ftyp)?;
    out.write_all(&moov(start)?)?;
    out.write_all(&[0, 0, 0, 1])?;
    out.write_all(b"mdat")?;
    out.write_all(&(order.iter().map(|o| o.2.bytes).sum::<u64>() + 16).to_be_bytes())?;
    for (_, i, r) in &order {
        files[*i].seek(SeekFrom::Start(r.at))?;
        let n = std::io::copy(&mut files[*i].by_ref().take(r.bytes), &mut out)?;
        ensure!(n == r.bytes, "the file is cut short");
    }
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|w| w.to_be_bytes()).collect()
    }

    /// A track of `runs`, each the bytes of its samples, two ticks long.
    fn fragmented(scale: u32, runs: &[&[&str]]) -> Vec<u8> {
        let stbl = boxed(b"stbl", &[boxed(b"stsd", b"codec"), boxed(b"stts", &words(&[0, 0]))].concat());
        let mdia = boxed(b"mdia", &[boxed(b"mdhd", &words(&[0, 0, 0, scale, 0, 0])), boxed(b"minf", &stbl)].concat());
        let edts = boxed(b"edts", &boxed(b"elst", &words(&[0, 1, 0, 0, 1 << 16])));
        let trak = boxed(b"trak", &[boxed(b"tkhd", &words(&[3, 0, 0, 1, 0, 0, 0])), edts, mdia].concat());
        let trex = boxed(b"mvex", &boxed(b"trex", &words(&[0, 1, 1, 2, 0, 0x10000])));
        let mut out = [boxed(b"ftyp", b"dash"), boxed(b"moov", &[boxed(b"mvhd", &words(&[0, 0, 0, 1000, 0, 2])), trak, trex].concat())].concat();
        for r in runs {
            let moof = |data: u32| {
                // The first is a key frame; each says its size and when it is shown.
                let trun: Vec<u32> = [0xA05, r.len() as u32, data, 0].into_iter().chain(r.iter().flat_map(|s| [s.len() as u32, 1])).collect();
                boxed(b"moof", &boxed(b"traf", &[boxed(b"tfhd", &words(&[0x20000, 1])), boxed(b"trun", &words(&trun))].concat()))
            };
            out.extend(moof(moof(0).len() as u32 + 8));
            out.extend(boxed(b"mdat", r.concat().as_bytes()));
        }
        out
    }

    #[test]
    fn two_fragmented_files_become_a_plain_one() {
        let dir = std::env::temp_dir().join(format!("meetube-mux-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (v, a, to) = (dir.join("v"), dir.join("a"), dir.join("out"));
        std::fs::write(&v, fragmented(10, &[&["KEY1", "p1"], &["KEY2", "p2", "p3"]])).unwrap();
        std::fs::write(&a, fragmented(20, &[&["a1", "a2"], &["a3", "a4"]])).unwrap();
        mux(&[v.clone(), a], &to).unwrap();
        let out = std::fs::read(&to).unwrap();
        let moov = child(&out[..out.len() - 16 - 22], b"moov").unwrap();
        assert_eq!(be32(child(moov, b"mvhd").unwrap(), 16).unwrap(), 1000);
        let traks: Vec<&[u8]> = boxes(moov).unwrap().into_iter().filter(|b| b.0 == *b"trak").map(|b| b.1).collect();
        assert_eq!(traks.len(), 2);
        let read = |trak: &[u8]| {
            let stbl = ["mdia", "minf", "stbl"].iter().fold(trak.to_vec(), |b, k| child(&b, k.as_bytes().try_into().unwrap()).unwrap().to_vec());
            let t = |k: &[u8; 4]| child(&stbl, k).unwrap().chunks(4).map(|w| u32::from_be_bytes(w.try_into().unwrap())).collect::<Vec<_>>();
            assert_eq!(child(&stbl, b"stsd").unwrap(), b"codec");
            let (sizes, places) = (t(b"stsz"), t(b"co64"));
            // Each chunk's first bytes, where the index says it is.
            let firsts: Vec<String> = places[2..].chunks(2).map(|p| String::from_utf8_lossy(&out[p[1] as usize..][..2]).into_owned()).collect();
            (t(b"stts"), t(b"stss"), t(b"stsc"), sizes[2..].to_vec(), firsts.join(" "))
        };
        assert_eq!(read(traks[0]), (vec![0, 1, 5, 2], vec![0, 2, 1, 3], vec![0, 2, 1, 2, 1, 2, 3, 1], vec![5, 4, 2, 4, 2, 2], "KE KE".to_owned()));
        assert_eq!(read(traks[1]).4, "a1 a3");
        assert_eq!(be32(child(traks[1], b"tkhd").unwrap(), 12).unwrap(), 2);
        assert_eq!(&out[out.len() - 22..], b"KEY1p1a1a2a3a4KEY2p2p3");
        // One that broke off isn't taken for a whole one.
        let cut = std::fs::read(&v).unwrap();
        std::fs::write(&v, &cut[..cut.len() - 3]).unwrap();
        assert!(mux(&[v], &to).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Asks YouTube which qualities of 8K videos can be kept.
    #[ignore]
    #[tokio::test]
    async fn keeps_8k() {
        let mut tallest = 0;
        for id in ["1La4QzGeaaQ", "zCLOJ9j1k2Y", "Zv11L-ZfrSg"] {
            match Yt::new().streams(id).await {
                Ok(s) => {
                    println!("{id} {:?}", s.videos.iter().map(|v| (v.height, v.codec.as_str(), v.fps, v.size >> 20)).collect::<Vec<_>>());
                    tallest = tallest.max(s.keepable(4320).map_or(0, |v| v.height));
                }
                Err(e) => println!("{id} {e:#}"),
            }
        }
        assert_eq!(tallest, 4320);
    }

    /// Asks YouTube, and leaves the files in the temporary folder: `cargo test keeps -- --ignored`.
    #[ignore]
    #[tokio::test]
    async fn keeps_a_real_video_and_its_sound() {
        for (height, mp3) in [(360, 0), (0, 0), (0, 320)] {
            let want = Want { id: "aqz-KE-bpKQ".into(), height, mp3, track: None, language: String::new(), dubs: false };
            let (to, p) = (std::env::temp_dir().join(file_name("meetube test", height, mp3 > 0)), Progress::default());
            fetch(&Yt::new(), &want, &to, &p).await.unwrap();
            assert_eq!(p.done.load(Relaxed), p.total.load(Relaxed));
            println!("{} {}", to.display(), std::fs::metadata(&to).unwrap().len());
        }
    }

    #[test]
    fn titles_make_file_names() {
        assert_eq!(file_name("AC/DC: \"Live\"?  ", 1080, false), "AC DC Live [1080p].mp4");
        assert_eq!(file_name("...", 0, true), "Video.mp3");
        assert_eq!(file_name(&"é".repeat(300), 0, false).chars().count(), 104);
    }
}
