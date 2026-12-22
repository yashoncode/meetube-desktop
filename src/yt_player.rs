//! What the seek bar shows of a video: its chapters, and the small frames under the pointer.

use serde_json::{Value, json};

use crate::yt::{Yt, str_at, text, walk};

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub start: f64,
    pub title: String,
}

/// YouTube's storyboard at its largest: frames taken every so often, many to a sheet.
#[derive(Clone, Debug)]
pub struct Board {
    /// A sheet's address, with "$M" for its number.
    url: String,
    /// One frame's.
    pub size: egui::Vec2,
    count: usize,
    cols: usize,
    rows: usize,
    /// Seconds between frames; 0: they are spread evenly over the video.
    every: f64,
}

impl Yt {
    pub async fn chapters(&self, id: &str) -> anyhow::Result<Vec<Chapter>> {
        Ok(chapters(&self.web("next", json!({"videoId": id})).await?))
    }

    /// None for a video YouTube has made none for (very short or live).
    pub async fn board(&self, id: &str) -> anyhow::Result<Option<Board>> {
        // WEB gets no answer without a PO token; visionOS does, as for the streams.
        let client = json!({"clientName": "VISIONOS", "clientVersion": "1.02", "hl": "en", "gl": "US", "visitorData": self.visitor().await?});
        let r = self.post("player", json!({"context": {"client": client}, "videoId": id, "contentCheckOk": true, "racyCheckOk": true})).await?;
        Ok(r["storyboards"]["playerStoryboardSpecRenderer"]["spec"].as_str().and_then(Board::parse))
    }
}

impl Board {
    /// "address|level|level|…", a level being "width#height#frames#columns#rows#ms between#sheet name#signature".
    fn parse(spec: &str) -> Option<Self> {
        let mut parts = spec.split('|');
        let base = parts.next()?;
        let (level, last) = parts.enumerate().last()?;
        let f: Vec<&str> = last.split('#').collect();
        let [w, h, count, cols, rows, ms, name, sigh] = f[..] else { return None };
        let n = |s: &str| s.parse::<usize>().ok();
        let board = Self {
            url: format!("{}&sigh={sigh}", base.replace("$L", &level.to_string()).replace("$N", name)),
            size: egui::vec2(n(w)? as f32, n(h)? as f32),
            count: n(count)?,
            cols: n(cols)?,
            rows: n(rows)?,
            every: n(ms)? as f64 / 1000.0,
        };
        (board.count > 0 && board.cols > 0 && board.rows > 0 && board.size.min_elem() > 0.0).then_some(board)
    }

    /// The sheet with the frame at `t` of `dur` seconds, and where on it that is.
    pub fn at(&self, t: f64, dur: f64) -> (String, egui::Rect) {
        let every = if self.every > 0.0 { self.every } else { dur / self.count as f64 };
        let i = ((t / every.max(0.001)) as usize).min(self.count - 1);
        let sheet = i / (self.cols * self.rows);
        // The last sheet is cut down to the frames it has.
        let on = (self.count - sheet * self.cols * self.rows).min(self.cols * self.rows);
        let grid = egui::vec2(on.min(self.cols) as f32, on.div_ceil(self.cols) as f32);
        let i = i % (self.cols * self.rows);
        let cell = egui::Vec2::splat(1.0) / grid;
        let at = egui::pos2((i % self.cols) as f32, (i / self.cols) as f32);
        (self.url.replace("$M", &sheet.to_string()), egui::Rect::from_min_size((at.to_vec2() * cell).to_pos2(), cell))
    }
}

/// The player bar's own, else the chapters panel's, else the times in the description.
fn chapters(r: &Value) -> Vec<Chapter> {
    let (mut bar, mut panel, mut about) = (Vec::new(), Vec::new(), String::new());
    walk(r, &mut |k, v| match k {
        "markersMap" => {
            for list in v.as_array().into_iter().flatten().filter_map(|m| m["value"]["chapters"].as_array()) {
                if bar.is_empty() {
                    bar = list.iter().map(|c| &c["chapterRenderer"]).filter_map(|c| Some(Chapter { start: c["timeRangeStartMillis"].as_f64()? / 1000.0, title: text(&c["title"]) })).collect();
                }
            }
        }
        "macroMarkersListRenderer" if panel.is_empty() => {
            panel = v["contents"].as_array().into_iter().flatten().map(|c| &c["macroMarkersListItemRenderer"]).filter_map(|c| Some(Chapter { start: seconds(&text(&c["timeDescription"]))?, title: text(&c["title"]) })).collect();
        }
        "attributedDescription" if about.is_empty() => about = str_at(&v["content"]),
        _ => {}
    });
    [bar, panel].into_iter().find(|c| in_order(c)).unwrap_or_else(|| in_text(&about))
}

/// At least two, from the start, each after the one before.
fn in_order(c: &[Chapter]) -> bool {
    c.len() > 1 && c[0].start < 1.0 && c.windows(2).all(|w| w[0].start < w[1].start)
}

/// "0:00 Intro" lines, by YouTube's rules: from 0:00, three or more, in order.
fn in_text(about: &str) -> Vec<Chapter> {
    let mut out = Vec::new();
    for line in about.lines() {
        let time = |w: &str| seconds(w.trim_matches(|c: char| !c.is_ascii_digit()));
        let Some((word, start)) = line.split_whitespace().find_map(|w| Some((w, time(w)?))) else { continue };
        let title = line.replacen(word, "", 1);
        let title = title.trim().trim_matches(|c: char| c.is_whitespace() || "-–—:|•·".contains(c));
        if !title.is_empty() {
            out.push(Chapter { start, title: title.to_owned() });
        }
    }
    if out.len() > 2 && in_order(&out) { out } else { Vec::new() }
}

/// "1:02:03" or "4:05".
fn seconds(s: &str) -> Option<f64> {
    let parts: Vec<u32> = s.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (matches!(parts.len(), 2 | 3) && parts[1..].iter().all(|p| *p < 60)).then(|| parts.iter().fold(0.0, |a, p| a * 60.0 + *p as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(r: Value) -> Vec<(f64, String)> {
        chapters(&r).into_iter().map(|c| (c.start, c.title)).collect()
    }

    #[test]
    fn chapters_from_the_bar_the_panel_or_the_description() {
        let bar = |s: u64, t: &str| json!({"chapterRenderer": {"title": {"simpleText": t}, "timeRangeStartMillis": s}});
        let panel = json!({"macroMarkersListRenderer": {"contents": [
            {"macroMarkersListItemRenderer": {"title": {"simpleText": "P1"}, "timeDescription": {"simpleText": "0:00"}}},
            {"macroMarkersListItemRenderer": {"title": {"simpleText": "P2"}, "timeDescription": {"simpleText": "1:02:03"}}}]}});
        let map = json!({"markersMap": [{"key": "HEATSEEKER", "value": {}}, {"key": "AUTO_CHAPTERS", "value": {"chapters": [bar(0, "One"), bar(90500, "Two")]}}]});
        assert_eq!(found(json!([panel, map])), [(0.0, "One".into()), (90.5, "Two".into())]);
        assert_eq!(found(panel), [(0.0, "P1".into()), (3723.0, "P2".into())]);
        let about = |s: &str| found(json!({"attributedDescription": {"content": s}}));
        assert_eq!(about("Hi\n0:00 - Intro\n(1:30) The: thing\nMiddle part 12:05\nhttps://x.y/a:b"), [(0.0, "Intro".into()), (90.0, "The: thing".into()), (725.0, "Middle part".into())]);
        // Not from the start, too few, or out of order: only times someone mentions.
        for s in ["1:00 a\n2:00 b\n3:00 c", "0:00 a\n1:00 b", "0:00 a\n3:00 b\n2:00 c", "at 10:99 we met"] {
            assert_eq!(about(s), [], "{s}");
        }
    }

    #[test]
    fn storyboard_frames() {
        let b = Board::parse("https://i/sb/x/storyboard3_L$L/$N.jpg?sqp=q|48#27#100#10#10#0#default#rs$A|160#90#128#5#5#5000#M$M#rs$B").unwrap();
        assert_eq!(b.at(0.0, 635.0), ("https://i/sb/x/storyboard3_L1/M0.jpg?sqp=q&sigh=rs$B".into(), egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(0.2, 0.2))));
        // Frame 33 is the ninth of the second sheet: second row, fourth.
        let (url, uv) = b.at(167.0, 635.0);
        assert!(url.contains("/M1.jpg") && (uv.min - egui::pos2(0.6, 0.2)).length() < 1e-5, "{url} {uv}");
        // The last sheet has three frames, so is 3 by 1; past the end is the last frame.
        let (url, uv) = b.at(9999.0, 635.0);
        assert!(url.contains("/M5.jpg") && (uv.max - egui::pos2(1.0, 1.0)).length() < 1e-5 && uv.min.y == 0.0, "{url} {uv}");
        let even = Board::parse("u$N|48#27#100#10#10#0#default#s").unwrap();
        assert_eq!(even.at(50.0, 100.0).1.min, egui::pos2(0.0, 0.5));
        assert!(Board::parse("u|1#2#0#1#1#1#a#b").is_none() && Board::parse("u").is_none());
    }
}
