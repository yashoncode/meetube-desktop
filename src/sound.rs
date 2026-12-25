//! The sound's settings, and the libavfilter chain mpv shapes it with. Curves, levels and the
//! AutoEq format are MeeTube mobile's, so both sound alike.

use std::f64::consts::PI;
use std::fmt::Write;

/// Hz, an octave apart.
pub const BANDS: [f64; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const MAX_DB: f32 = 12.0;
/// One octave wide.
const BAND_Q: f64 = 1.41;
const RATE: f64 = 48000.0;

/// Where mobile's presets have their gains; the bands above take them from the line between.
const PRESET_HZ: [f64; 7] = [60.0, 150.0, 400.0, 1000.0, 2500.0, 6000.0, 14000.0];
pub const PRESETS: [(&str, [f64; 7]); 14] = [
    ("Flat", [0.0; 7]),
    ("Bass boost", [6.0, 4.0, 1.0, 0.0, 0.0, 0.0, 0.0]),
    ("Bass reducer", [-6.0, -4.0, -1.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 6.0]),
    ("Vocal", [-2.0, -1.0, 1.0, 3.0, 3.0, 1.0, 0.0]),
    ("Rock", [4.0, 2.0, -1.0, -1.0, 1.0, 3.0, 4.0]),
    ("Pop", [-1.0, 1.0, 3.0, 3.0, 1.0, -1.0, -1.0]),
    ("Jazz", [3.0, 2.0, 0.0, 1.0, -1.0, 2.0, 3.0]),
    ("Classical", [3.0, 2.0, -1.0, 0.0, 0.0, 2.0, 3.0]),
    ("Electronic", [5.0, 3.0, 0.0, -1.0, 1.0, 3.0, 4.0]),
    ("Hip hop", [5.0, 4.0, 1.0, -1.0, 0.0, 1.0, 2.0]),
    ("Acoustic", [3.0, 1.0, 1.0, 2.0, 2.0, 2.0, 1.0]),
    ("Loudness", [5.0, 2.0, 0.0, -1.0, 0.0, 2.0, 5.0]),
    // Laptops have no bass to give: what they can't play goes, what suggests it comes up.
    ("Small speakers", [-6.0, 3.0, 2.0, 0.0, 2.0, 3.0, 2.0]),
];

pub const OFF: usize = 0;
const CINEMA: usize = 3;
const WIDE: usize = 4;
pub const SPATIAL: [(&str, &str); 5] = [
    ("Off", "As it was recorded"),
    ("Slight", "A wider stage on headphones, close to the original"),
    ("Strong", "Wide and roomy, like speakers in front of you"),
    ("Cinema", "The widest and roomiest, with a deeper bass"),
    ("Wide", "Crisp and wide, with a little crossfeed"),
];

/// What the chain is made of; a libmpv without one of these plays the sound untouched.
const NEEDS: [&str; 16] = ["aresample", "aformat", "equalizer", "lowshelf", "highshelf", "volume", "alimiter", "acompressor", "stereotools", "pan", "aecho", "lowpass", "afir", "asplit", "amix", "adelay"];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sound {
    pub eq: bool,
    /// In `PRESETS`; none: `bands`, one's own.
    pub preset: Option<usize>,
    pub bands: [f32; 10],
    pub headphones: Option<Headphones>,
    /// Percent: 200 is what the ear hears as twice as loud.
    pub boost: f32,
    /// Loud parts down, quiet ones up.
    pub stable: bool,
    /// Loud videos down to YouTube's normal level.
    pub level: bool,
    pub spatial: usize,
    /// -1 left only, 1 right only.
    pub balance: f32,
    pub mono: bool,
    /// Semitones.
    pub pitch: f32,
    /// Voices stay as they are at other speeds.
    pub keep_pitch: bool,
    /// "" is the video's own.
    pub language: String,
    pub auto_dubs: bool,
    pub small: bool,
    pub audio_only: bool,
    /// mpv's name for the output and the one to show; none: the system's.
    pub device: Option<(String, String)>,
    pub exclusive: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self { eq: false, preset: Some(0), bands: [0.0; 10], headphones: None, boost: 100.0, stable: false, level: true, spatial: OFF, balance: 0.0, mono: false, pitch: 0.0, keep_pitch: true, language: String::new(), auto_dubs: false, small: false, audio_only: false, device: None, exclusive: false }
    }
}

/// One headphone's correction, as AutoEq's ParametricEQ.txt has it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Headphones {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Peak,
    Low,
    High,
}

/// A biquad of the Audio EQ Cookbook, as libavfilter computes them too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    shape: Shape,
    hz: f64,
    db: f64,
    q: f64,
}

impl Biquad {
    /// Its gain in dB at `hz`.
    fn at(&self, hz: f64) -> f64 {
        let a = 10f64.powf(self.db / 40.0);
        let w0 = 2.0 * PI * self.hz / RATE;
        let (cos, alpha) = (w0.cos(), w0.sin() / (2.0 * self.q));
        let sq = 2.0 * a.sqrt() * alpha;
        let shelf = |c: f64| ([a * (a + 1.0 - (a - 1.0) * c + sq), 2.0 * a * (a - 1.0 - (a + 1.0) * c), a * (a + 1.0 - (a - 1.0) * c - sq)], [a + 1.0 + (a - 1.0) * c + sq, -2.0 * (a - 1.0 + (a + 1.0) * c), a + 1.0 + (a - 1.0) * c - sq]);
        let (b, d) = match self.shape {
            Shape::Peak => ([1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a]),
            Shape::Low => shelf(cos),
            // The low one mirrored: the middle terms change sign with the cosine.
            Shape::High => {
                let (b, d) = shelf(-cos);
                ([b[0], -b[1], b[2]], [d[0], -d[1], d[2]])
            }
        };
        let w = 2.0 * PI * hz / RATE;
        let power = |c: [f64; 3]| (c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos()).powi(2) + (c[1] * w.sin() + c[2] * (2.0 * w).sin()).powi(2);
        10.0 * (power(b) / power(d)).log10()
    }

    fn filter(&self) -> String {
        let name = ["equalizer", "lowshelf", "highshelf"][self.shape as usize];
        format!("{name}=f={}:t=q:w={}:g={}", self.hz, self.q, self.db)
    }
}

impl Headphones {
    /// The preamp and the filters; none when there are none in it.
    pub fn parse(&self) -> Option<(f64, Vec<Biquad>)> {
        let after = |t: &[&str], key: &str| t.iter().position(|w| *w == key).and_then(|i| t.get(i + 1)?.parse::<f64>().ok()).filter(|v| v.is_finite());
        let (mut preamp, mut filters) = (0.0, Vec::new());
        for line in self.text.lines() {
            let t: Vec<&str> = line.split_whitespace().collect();
            if t.first() == Some(&"Preamp:") {
                preamp = after(&t, "Preamp:").unwrap_or(0.0).clamp(-40.0, 0.0);
            }
            let shape = match t.get(2..4) {
                Some(["ON", "PK"]) => Shape::Peak,
                Some(["ON", "LS" | "LSC"]) => Shape::Low,
                Some(["ON", "HS" | "HSC"]) => Shape::High,
                _ => continue,
            };
            if let (Some(hz), Some(db), Some(q)) = (after(&t, "Fc"), after(&t, "Gain"), after(&t, "Q"))
                && (1.0..RATE / 2.0).contains(&hz)
                && (0.05..=30.0).contains(&q)
            {
                filters.push(Biquad { shape, hz, db: db.clamp(-40.0, 40.0), q });
            }
        }
        filters.truncate(32);
        (!filters.is_empty()).then_some((preamp, filters))
    }
}

/// A model in AutoEq's list.
pub struct Model {
    pub name: String,
    pub source: String,
    path: String,
    /// What a search looks in.
    pub words: String,
}

const AUTOEQ: &str = "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results/";

impl Model {
    /// "- [Sennheiser HD 650](./oratory1990/over-ear/Sennheiser%20HD%20650) by oratory1990"
    pub fn list(index: &str) -> Vec<Self> {
        let read = |line: &str| {
            let (name, rest) = line.strip_prefix("- [")?.split_once("](./")?;
            let (path, source) = rest.rsplit_once(") by ")?;
            Some(Self { name: name.to_owned(), source: source.to_owned(), path: path.to_owned(), words: format!("{name} {source}").to_lowercase() })
        };
        index.lines().filter_map(read).collect()
    }

    /// Where its ParametricEQ.txt is.
    pub fn url(&self) -> String {
        format!("{AUTOEQ}{}/{}%20ParametricEQ.txt", self.path, self.path.rsplit('/').next().unwrap_or_default())
    }
}

/// AutoEq's list, kept beside the settings for two weeks; the old copy when it can't be fetched.
pub async fn autoeq_models(http: &reqwest::Client) -> anyhow::Result<Vec<Model>> {
    let file = crate::session::data_dir().map(|d| d.join("autoeq_index.md"));
    let kept = || file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let fresh = file.as_ref().and_then(|f| f.metadata().ok()?.modified().ok()?.elapsed().ok()).is_some_and(|age| age.as_secs() < 14 * 24 * 3600);
    let text = match kept().filter(|_| fresh) {
        Some(t) => t,
        None => match fetch(http, &format!("{AUTOEQ}INDEX.md")).await {
            Ok(t) => {
                if let Some(Err(e)) = file.as_ref().map(|f| std::fs::write(f, &t)) {
                    log::warn!("AutoEq's list couldn't be kept: {e}");
                }
                t
            }
            Err(e) => kept().ok_or(e)?,
        },
    };
    let models = Model::list(&text);
    anyhow::ensure!(!models.is_empty(), "AutoEq's list is empty");
    Ok(models)
}

pub async fn fetch(http: &reqwest::Client, url: &str) -> anyhow::Result<String> {
    Ok(http.get(url).timeout(std::time::Duration::from_secs(30)).send().await?.error_for_status()?.text().await?)
}

/// A preset's gains at the bands: straight between its points on a log scale, as an ear hears it.
fn preset_bands(points: &[f64; 7]) -> [f32; 10] {
    BANDS.map(|hz| {
        let i = PRESET_HZ.iter().position(|p| hz <= *p).unwrap_or(7);
        let db = match i {
            0 => points[0],
            7 => points[6],
            _ => points[i - 1] + (points[i] - points[i - 1]) * (hz / PRESET_HZ[i - 1]).ln() / (PRESET_HZ[i] / PRESET_HZ[i - 1]).ln(),
        };
        (db * 2.0).round() as f32 / 2.0
    })
}

impl Sound {
    /// The equalizer's gains: the preset's, or one's own.
    pub fn levels(&self) -> [f32; 10] {
        self.preset.and_then(|i| PRESETS.get(i)).map_or(self.bands, |p| preset_bands(&p.1)).map(|b| b.clamp(-MAX_DB, MAX_DB))
    }

    pub fn eq_filters(&self) -> [Biquad; 10] {
        let levels = self.levels();
        std::array::from_fn(|i| Biquad { shape: Shape::Peak, hz: BANDS[i], db: levels[i] as f64, q: BAND_Q })
    }

    /// The volume boost, in dB: +10 for twice as loud.
    pub fn boost_db(&self) -> f64 {
        10.0 * (self.boost.clamp(100.0, 200.0) as f64 / 100.0).log2()
    }
}

/// The gain in dB of filters one after another, at `hz`.
pub fn response(filters: &[Biquad], hz: f64) -> f64 {
    filters.iter().map(|f| f.at(hz)).sum()
}

/// A filter chain: what to give mpv's `af`, and the values in it that can be changed while it plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chain {
    graph: String,
    /// The same without the live values: chains alike here differ only in those.
    form: String,
    /// (filter, option, value)
    live: Vec<(String, &'static str, String)>,
}

impl Chain {
    fn add(&mut self, text: &str) {
        self.graph += text;
        self.form += text;
    }

    /// The value of `option` of the filter just written; filter and option as `af-command` takes them.
    fn value(&mut self, filter: &str, option: &'static str, v: f64) {
        let v = format!("{v:.4}");
        self.graph += &v;
        self.live.push((filter.to_owned(), option, v));
    }

    /// The whole chain for `s`; empty when it leaves the sound alone.
    pub fn new(s: &Sound) -> Self {
        let mut c = Self::default();
        let phones = s.headphones.as_ref().and_then(Headphones::parse);
        let spatial = s.spatial.min(WIDE);
        if !s.eq && phones.is_none() && s.boost <= 100.0 && !s.stable && spatial == OFF && s.balance == 0.0 && !s.mono {
            return c;
        }
        c.add("aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo");
        let mut preamp = 0.0;
        if let Some((db, filters)) = &phones {
            preamp += db;
            for f in filters {
                c.add(&format!(",{}", f.filter()));
            }
        }
        if s.eq {
            let filters = s.eq_filters();
            for (i, f) in filters.iter().enumerate() {
                c.add(&format!(",equalizer@eq{i}=f={}:t=q:w={BAND_Q}:g=", f.hz));
                c.value(&format!("equalizer@eq{i}"), "g", f.db);
            }
            // Takes the loudest boost back, so a curve doesn't clip.
            preamp -= (0..120).map(|i| response(&filters, 20.0 * 1000f64.powf(i as f64 / 119.0))).fold(0.0, f64::max);
        }
        if s.eq || phones.is_some() {
            c.add(",volume@pre=volume=");
            c.value("volume@pre", "volume", 10f64.powf(preamp / 20.0));
        }
        if s.stable {
            // Mobile's compressor: slow enough not to pump, speech ends up where it was.
            c.add(",acompressor=threshold=-30dB:ratio=3:knee=2.512:makeup=2.512:attack=15:release=400:detection=peak:link=maximum");
        }
        if spatial == WIDE {
            // The stereo difference times 2.5, and the other ear 15 ms late and dulled.
            c.add(",asplit[wa][wb];[wa]pan=stereo|c0=1.435*c0-0.615*c1|c1=1.435*c1-0.615*c0[wd];[wb]pan=stereo|c0=0.164*c1|c1=0.164*c0,adelay=15:all=1,lowpass=f=2725:p=1[wx];[wd][wx]amix=inputs=2:normalize=0");
        } else if spatial != OFF {
            c.add(&room(spatial));
        }
        if s.mono {
            c.add(",pan=stereo|c0=0.5*c0+0.5*c1|c1=0.5*c0+0.5*c1");
        }
        if s.balance != 0.0 {
            c.add(",stereotools@bal=balance_out=");
            c.value("stereotools@bal", "balance_out", s.balance.clamp(-1.0, 1.0) as f64);
        }
        c.add(",alimiter@lim=limit=0.95:level=0:attack=5:release=80:latency=1:level_in=");
        c.value("alimiter@lim", "level_in", 10f64.powf(s.boost_db() / 20.0));
        c
    }

    fn af(&self) -> String {
        if self.graph.is_empty() { String::new() } else { format!("@sound:lavfi=[{}]", self.graph) }
    }

    /// Gives it to mpv, in place of `was`. The levels alone change in the filters that are
    /// running, unheard; anything else, and `keep`, builds the chain again (a faint tick), as mpv
    /// does from `af` itself after a seek. Whether the levels still have to be kept.
    pub fn apply(&self, p: &crate::mpv::Player, was: Option<&Self>, keep: bool) -> bool {
        if !keep && let Some(was) = was.filter(|w| w.form == self.form) {
            let changed = self.live.iter().zip(&was.live).filter(|(a, b)| a != b).map(|(a, _)| a);
            if changed.fold(true, |ok, (filter, option, v)| {
                log::debug!("{filter} {option}={v}");
                p.command(&["af-command", "sound", option, v, filter]) && ok
            }) {
                return self != was;
            }
        }
        log::debug!("af={}", self.af());
        p.set("af", &self.af());
        false
    }

    /// The filters this libmpv lacks. Asked before anything plays: mpv would put them in the way.
    pub fn missing(p: &crate::mpv::Player) -> Vec<&'static str> {
        let missing = NEEDS.into_iter().filter(|f| !p.set("af", f)).collect();
        p.set("af", "");
        missing
    }
}

/// Mobile's Light, Strong and Cinema: a head model (MIT KEMAR: two speakers in front of you) on the
/// middle and the sides, wider above the bass, and a small room that differs per ear.
fn room(level: usize) -> String {
    let (w, bass) = [(0.5, 0.0), (1.0, 0.0), (1.3, 1.0)][level.clamp(1, CINEMA) - 1];
    // Its samples as a source's expression, in brackets by sixteen: a sum of over a hundred is too deep.
    let sum = |taps: &[(usize, &str)]| format!("({})", taps.iter().map(|(i, v)| format!("{v}*eq(n,{i})")).collect::<Vec<_>>().join("+"));
    let ir = include_str!("../assets/kemar.txt").lines().map(|l| l.split(' ').enumerate().collect::<Vec<_>>().chunks(16).map(sum).collect::<Vec<_>>().join("+")).collect::<Vec<_>>().join("|");
    let mut g = format!(",pan=stereo|c0=0.5*c0+0.5*c1|c1=0.5*c0-0.5*c1,highshelf=f=200:p=1:c=FR:g={:.3}[ms];", 20.0 * f64::log10(1.0 + 0.9 * w));
    let _ = write!(g, "aevalsrc='{ir}':s=48000:d=0.00333[ir];[ms][ir]afir=irnorm=-1:irlink=0");
    if bass > 0.0 {
        g += ",lowshelf=f=110:p=1:c=FL:g=5";
    }
    let wet = 0.6 * w;
    let _ = write!(g, ",asplit=3[md][ra][rb];[md]pan=stereo|c0=c0+c1|c1=c0-c1[dry];");
    let _ = write!(g, "[ra]lowpass=f=4000:p=1,aecho=0:1:8.3|14.9|22.11|33.71:0.3|0.22|0.16|0.11,pan=stereo|c0={wet:.3}*c0|c1=0*c0[l];");
    let _ = write!(g, "[rb]lowpass=f=4000:p=1,aecho=0:1:10.11|17.3|26.9|38.9:0.3|0.22|0.16|0.11,pan=stereo|c0=0*c0|c1={wet:.3}*c0[r];");
    let _ = write!(g, "[dry][l][r]amix=inputs=3:normalize=0,volume={:.4}", 1.0 / (1.0 + 0.3 * w + 0.3 * bass));
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(name: &str, x: &[[f64; 2]]) -> std::path::PathBuf {
        let data: Vec<u8> = x.iter().flatten().flat_map(|v| (*v as f32).to_le_bytes()).collect();
        let mut out = b"RIFF".to_vec();
        out.extend((36 + data.len() as u32).to_le_bytes());
        out.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
        out.extend(48000u32.to_le_bytes());
        out.extend((48000u32 * 8).to_le_bytes());
        out.extend(b"\x08\0\x20\0data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        let f = std::env::temp_dir().join(format!("meetube-{}-{name}.wav", std::process::id()));
        std::fs::write(&f, out).unwrap();
        f
    }

    /// `x` through the chain for `s`, by libmpv itself, faster than it sounds and unheard.
    fn play(name: &str, s: &Sound, x: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let (from, to) = (wav(name, x), std::env::temp_dir().join(format!("meetube-{}-{name}-out.wav", std::process::id())));
        crate::mpv::process(&Chain::new(s).af(), &from, &to).unwrap();
        let b = std::fs::read(&to).unwrap();
        let _ = (std::fs::remove_file(from), std::fs::remove_file(to));
        let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        let v: Vec<f64> = b[at..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c) as f64).collect();
        v.as_chunks::<2>().0.to_vec()
    }

    const SECOND: usize = 48000;

    /// Sines at `hz`, `amp` each, two seconds.
    fn tones(hz: &[f64], l: f64, r: f64) -> Vec<[f64; 2]> {
        (0..2 * SECOND).map(|i| hz.iter().map(|f| (2.0 * PI * f * i as f64 / RATE).sin()).sum::<f64>()).map(|v| [v * l, v * r]).collect()
    }

    /// Goertzel over the second second: how much of `hz` there is in a channel.
    fn amp(x: &[[f64; 2]], ch: usize, hz: f64) -> f64 {
        let k = 2.0 * (2.0 * PI * hz / RATE).cos();
        let (a, b) = x[SECOND..2 * SECOND].iter().fold((0.0, 0.0), |(a, b), v| (v[ch] + k * a - b, a));
        (a * a + b * b - k * a * b).sqrt() / (SECOND as f64 / 2.0)
    }

    fn db(a: f64) -> f64 {
        20.0 * a.log10()
    }

    fn hd650() -> Headphones {
        let text = "Preamp: -6.1 dB\nFilter 1: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.70\nFilter 2: ON PK Fc 8800 Hz Gain 5.1 dB Q 1.42\nFilter 3: ON PK Fc 118 Hz Gain -3.1 dB Q 0.50\nFilter 6: ON HSC Fc 10000 Hz Gain -2.1 dB Q 0.70\nFilter 7: OFF PK Fc 1 Hz Gain 1 dB Q 1\nFilter 8: ON PK Fc 9e9 Hz Gain 1 dB Q 1\n";
        Headphones { name: "Sennheiser HD 650".into(), text: text.into() }
    }

    #[test]
    fn reads_autoeq() {
        let (preamp, filters) = hd650().parse().unwrap();
        assert_eq!((preamp, filters.len()), (-6.1, 4));
        assert_eq!(filters[3], Biquad { shape: Shape::High, hz: 10000.0, db: -2.1, q: 0.7 });
        assert!(Headphones { name: String::new(), text: "404: Not Found".into() }.parse().is_none());
        let m = Model::list("# Index\n- [1MORE Aero (ANC Off)](./HypetheSonics/in-ear/1MORE%20Aero%20(ANC%20Off)) by HypetheSonics on GRAS RA0045\n");
        assert_eq!((m[0].name.as_str(), m[0].source.as_str()), ("1MORE Aero (ANC Off)", "HypetheSonics on GRAS RA0045"));
        assert!(m[0].url().ends_with("/results/HypetheSonics/in-ear/1MORE%20Aero%20(ANC%20Off)/1MORE%20Aero%20(ANC%20Off)%20ParametricEQ.txt"));
    }

    #[test]
    fn a_chain_only_when_there_is_something_to_do() {
        assert_eq!(Chain::new(&Sound::default()).af(), "");
        let eq = |b| Chain::new(&Sound { eq: true, preset: None, bands: [b; 10], ..Default::default() });
        // Dragging changes levels, not the chain.
        assert!(eq(1.0).form == eq(2.0).form && eq(1.0) != eq(2.0));
        assert_ne!(eq(1.0).form, Chain::new(&Sound { mono: true, ..Default::default() }).form);
        assert_eq!(preset_bands(&PRESETS[1].1), [6.0, 6.0, 4.5, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(Sound { boost: 200.0, ..Default::default() }.boost_db(), 10.0);
        // Old settings, and ones from a build with more presets.
        let s: Sound = serde_json::from_str(r#"{"preset":99,"spatial":77}"#).unwrap();
        assert!(s.levels() == [0.0; 10] && !Chain::new(&s).af().is_empty());
    }

    // The rest measures the sound: `cargo test -- --ignored heard`, with libmpv on the PATH.

    #[test]
    #[ignore = "needs libmpv"]
    fn heard_equalizer_and_headphones_follow_their_curves() {
        let hz = [40.0, 62.0, 105.0, 250.0, 500.0, 1000.0, 3000.0, 8000.0, 8800.0, 12000.0, 16000.0];
        let x = tones(&hz, 0.02, 0.02);
        for s in [
            Sound { eq: true, preset: None, bands: [6.0, 3.0, 0.0, -4.0, 0.0, 9.0, -12.0, 2.0, 5.0, -6.0], ..Default::default() },
            Sound { eq: true, preset: Some(1), ..Default::default() },
            Sound { headphones: Some(hd650()), ..Default::default() },
            Sound { eq: true, preset: Some(5), headphones: Some(hd650()), ..Default::default() },
        ] {
            let y = play("eq", &s, &x);
            let phones = s.headphones.as_ref().and_then(Headphones::parse).unwrap_or_default();
            let eq = if s.eq { s.eq_filters().to_vec() } else { Vec::new() };
            let top = (0..2000).map(|i| response(&eq, 20.0 + 10.0 * i as f64)).fold(0.0, f64::max);
            for f in hz {
                let (got, want) = (db(amp(&y, 0, f) / 0.02), response(&phones.1, f) + response(&eq, f) + phones.0 - top);
                println!("{f:>6} Hz: {got:>6.2} dB, the curve says {want:>6.2}");
                assert!((got - want).abs() < 0.1, "{f} Hz");
            }
        }
    }

    #[test]
    #[ignore = "needs libmpv"]
    fn heard_boost_is_louder_and_never_clips() {
        for (boost, want) in [(125.0, 3.22), (150.0, 5.85), (200.0, 10.0)] {
            let s = Sound { boost, ..Default::default() };
            let quiet = db(amp(&play("quiet", &s, &tones(&[1000.0], 0.1, 0.1)), 0, 1000.0) / 0.1);
            let y = play("loud", &s, &tones(&[100.0, 1000.0], 0.49, 0.49));
            let peak = y.iter().flatten().fold(0.0, |m: f64, v| m.max(v.abs()));
            let bent = db(amp(&y, 0, 3000.0) / amp(&y, 0, 1000.0));
            println!("{boost}%: quiet {quiet:+.2} dB, loud peaks at {peak:.3}, third harmonic {bent:.0} dB");
            assert!((quiet - want).abs() < 0.05 && peak <= 0.96 && bent < -40.0);
        }
    }

    #[test]
    #[ignore = "needs libmpv"]
    fn heard_stable_volume_brings_loud_and_quiet_together() {
        let s = Sound { stable: true, ..Default::default() };
        let level = |a: f64| db(amp(&play("stable", &s, &tones(&[1000.0], a, a)), 0, 1000.0));
        let (quiet, loud) = (level(0.02), level(0.8));
        println!("-34 dB comes out at {quiet:.1}, -1.9 dB at {loud:.1}");
        assert!(loud - quiet < 15.0 && quiet > -28.0 && loud < -8.0);
        // One steady level inside a tone: nothing pumps.
        let y = play("pump", &s, &tones(&[1000.0], 0.5, 0.5));
        let peaks: Vec<f64> = y[SECOND..2 * SECOND].chunks(480).map(|c| c.iter().map(|v| v[0].abs()).fold(0.0, f64::max)).collect();
        let (lo, hi) = peaks.iter().fold((9.0, 0.0), |(l, h): (f64, f64), v| (l.min(*v), h.max(*v)));
        println!("ripple {:.2} dB", db(hi / lo));
        assert!(db(hi / lo) < 0.3);
    }

    #[test]
    #[ignore = "needs libmpv"]
    fn heard_balance_and_mono() {
        // 1 kHz on the left, 3 kHz on the right.
        let x: Vec<[f64; 2]> = tones(&[1000.0], 0.2, 0.0).iter().zip(tones(&[3000.0], 0.0, 0.2)).map(|(a, b)| [a[0], b[1]]).collect();
        let at = |y: &[[f64; 2]]| [amp(y, 0, 1000.0), amp(y, 0, 3000.0), amp(y, 1, 1000.0), amp(y, 1, 3000.0)].map(|v| (v / 0.2 * 100.0).round() / 100.0);
        assert_eq!(at(&play("bal", &Sound { balance: 0.5, ..Default::default() }, &x)), [0.5, 0.0, 0.0, 1.0]);
        assert_eq!(at(&play("bal", &Sound { balance: -1.0, ..Default::default() }, &x)), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(at(&play("mono", &Sound { mono: true, ..Default::default() }, &x)), [0.5; 4]);
    }

    /// Against the same sums done here, sample by sample, as mobile does them.
    #[test]
    #[ignore = "needs libmpv"]
    fn heard_spatial_is_mobiles() {
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f64 / (1 << 24) as f64 * 0.1 - 0.05
        };
        let x: Vec<[f64; 2]> = (0..SECOND).map(|_| [noise(), noise()]).collect();
        let ir: Vec<Vec<f64>> = include_str!("../assets/kemar.txt").lines().map(|l| l.split(' ').map(|v| v.parse().unwrap()).collect()).collect();
        let pole = |hz: f64| (-2.0 * PI * hz / RATE).exp();
        for level in 1..=WIDE {
            let y = play("space", &Sound { spatial: level, ..Default::default() }, &x);
            let (w, bass) = [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (1.3, 1.0), (0.0, 0.0)][level];
            let (mut feed, mut side_low, mut bass_low, mut room_low) = ([0.0; 2], 0.0, 0.0, 0.0);
            let (mut mids, mut sides, mut rooms) = (Vec::new(), Vec::new(), Vec::new());
            let mut want = Vec::new();
            for i in 0..x.len() {
                let [l, r] = x[i];
                if level == WIDE {
                    let late = if i >= 720 { x[i - 720] } else { [0.0; 2] };
                    feed = [feed[0] + 0.3 * (late[1] - feed[0]), feed[1] + 0.3 * (late[0] - feed[1])];
                    let (m, s) = ((l + r) / 2.0, (l - r) * 1.25);
                    want.push([(m + s + 0.2 * feed[0]) * 0.82, (m - s + 0.2 * feed[1]) * 0.82]);
                    continue;
                }
                let side = (l - r) / 2.0;
                side_low = side + (side_low - side) * pole(200.0);
                mids.push((l + r) / 2.0);
                sides.push(side_low + (side - side_low) * (1.0 + 0.9 * w));
                let fir = |h: &[f64], v: &[f64]| h.iter().zip(v.iter().rev()).map(|(a, b)| a * b).sum::<f64>();
                let (mut mid, wide) = (fir(&ir[0], &mids), fir(&ir[1], &sides));
                bass_low = mid + (bass_low - mid) * pole(110.0);
                mid += bass_low * 0.78 * bass;
                room_low = mid + (room_low - mid) * pole(4000.0);
                rooms.push(room_low);
                let room = |ms: [f64; 4]| ms.iter().zip([0.3, 0.22, 0.16, 0.11]).map(|(t, g)| i.checked_sub((t * 48.0).round() as usize).map_or(0.0, |j: usize| rooms[j] * g)).sum::<f64>();
                let k = 1.0 / (1.0 + 0.3 * w + 0.3 * bass);
                want.push([(mid + wide + room([8.3, 14.9, 22.1, 33.7]) * 0.6 * w) * k, (mid - wide + room([10.1, 17.3, 26.9, 38.9]) * 0.6 * w) * k]);
            }
            let power = |v: &mut dyn Iterator<Item = f64>| v.map(|v| v * v).sum::<f64>();
            let off = power(&mut want.iter().zip(&y).skip(4800).flat_map(|(a, b)| [a[0] - b[0], a[1] - b[1]]));
            let all = power(&mut want.iter().skip(4800).flatten().copied());
            println!("{}: {:.0} dB from mobile's", SPATIAL[level].0, 10.0 * (off / all).log10());
            assert!(off / all < 0.003 && (x.len()..x.len() + 4800).contains(&y.len()), "{}: {} of {}", SPATIAL[level].0, y.len(), x.len());
        }
    }
}
