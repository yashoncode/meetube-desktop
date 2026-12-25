//! The languages MeeTube speaks: each a file in `assets/lang`, from the English text to its own.
//! What a file lacks shows in English.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

type Table = HashMap<&'static str, &'static str>;

macro_rules! languages {
    ($($code:literal $name:literal),* $(,)?) => {
        /// Code, name in the language itself, and texts.
        const LANGUAGES: &[(&str, &str, &str)] = &[$(($code, $name, include_str!(concat!("../assets/lang/", $code, ".json")))),*];
    };
}
languages! {
    "de" "Deutsch", "es" "Español", "fr" "Français", "id" "Bahasa Indonesia", "it" "Italiano", "pl" "Polski", "pt-BR" "Português (Brasil)", "ro" "Română",
    "tr" "Türkçe", "vi" "Tiếng Việt", "ru" "Русский", "uk" "Українська", "hi" "हिन्दी", "ja" "日本語", "ko" "한국어", "zh-CN" "简体中文", "zh-TW" "繁體中文",
}

static TABLES: [OnceLock<Table>; LANGUAGES.len()] = [const { OnceLock::new() }; LANGUAGES.len()];
/// The place in `LANGUAGES`, past its end for English.
static NOW: AtomicUsize = AtomicUsize::new(usize::MAX);

fn table(i: usize) -> Option<&'static Table> {
    let text = LANGUAGES.get(i)?.2;
    Some(TABLES[i].get_or_init(|| {
        let all: HashMap<String, String> = serde_json::from_str(text).unwrap_or_default();
        all.into_iter().map(|(k, v)| (&*k.leak(), &*v.leak())).collect()
    }))
}

/// Code and name of each, English first.
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    std::iter::once(("en", "English")).chain(LANGUAGES.iter().map(|l| (l.0, l.1)))
}

/// Speaks `code` from now on, or the system's language when that is empty.
pub fn speak(code: &str) {
    let i = if code.is_empty() { system().iter().find_map(|l| find(l)) } else { find(code) };
    NOW.store(i.unwrap_or(usize::MAX), Relaxed);
}

/// The language spoken now, as YouTube names it too.
pub fn hl() -> &'static str {
    LANGUAGES.get(NOW.load(Relaxed)).map_or("en", |l| l.0)
}

/// The place of a locale such as "pt-PT" or "zh-Hant-HK"; past the end for English.
fn find(locale: &str) -> Option<usize> {
    let l = locale.split(['.', '@']).next()?.replace('_', "-").to_lowercase();
    let first = l.split('-').next()?;
    let code = match first {
        "en" => return Some(usize::MAX),
        "zh" if ["hant", "tw", "hk", "mo"].iter().any(|x| l.split('-').any(|p| p == *x)) => "zh-TW",
        "zh" => "zh-CN",
        "pt" => "pt-BR",
        other => other,
    };
    LANGUAGES.iter().position(|x| x.0 == code)
}

/// The system's languages, the preferred one first.
fn system() -> Vec<String> {
    #[cfg(windows)]
    return windows::System::UserProfile::GlobalizationPreferences::Languages().map(|l| l.into_iter().map(|s| s.to_string()).collect()).unwrap_or_default();
    #[cfg(not(windows))]
    return ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).filter(|v| !v.is_empty()).take(1).collect();
}

/// `text` in the language spoken now.
pub fn tr(text: &str) -> &str {
    table(NOW.load(Relaxed)).and_then(|t| t.get(text)).copied().unwrap_or(text)
}

/// `text` in the language spoken now, its `{}`s filled in with `with`, in order.
pub fn fill(text: &str, with: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut with = with.iter();
    for (i, part) in tr(text).split("{}").enumerate() {
        if i > 0 && let Some(w) = with.next() {
            out += &w.to_string();
        }
        out += part;
    }
    out
}

/// `format!` in the language spoken now: only plain `{}`s, in the same order in every language.
#[macro_export]
macro_rules! trf {
    ($text:literal $(, $with:expr)* $(,)?) => { $crate::lang::fill($text, &[$(&$with as &dyn std::fmt::Display),*]) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_finds_its_language() {
        let code = |l: &str| find(l).map(|i| LANGUAGES.get(i).map_or("en", |x| x.0));
        for (l, c) in [("en-IN", Some("en")), ("pt-PT", Some("pt-BR")), ("zh-Hant-HK", Some("zh-TW")), ("zh_CN.UTF-8", Some("zh-CN")), ("de-AT", Some("de")), ("sw", None)] {
            assert_eq!(code(l), c, "{l}");
        }
    }

    /// Each has every text, with as many `{}`s, and what the source asks for is among them.
    #[test]
    fn every_language_is_whole() {
        let texts: serde_json::Value = serde_json::from_str(include_str!("../assets/lang/texts.json")).unwrap();
        let texts: Vec<&str> = texts.as_array().unwrap().iter().filter_map(|t| t.as_str()).collect();
        for (i, l) in LANGUAGES.iter().enumerate() {
            let t = table(i).unwrap();
            for k in &texts {
                let v = t.get(k).unwrap_or_else(|| panic!("{}: nothing for {k:?}", l.0));
                assert!(!v.is_empty() && v.matches("{}").count() == k.matches("{}").count(), "{}: {k:?} is {v:?}", l.0);
            }
            assert_eq!(t.len(), texts.len(), "{}", l.0);
        }
        fn sources(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
                if f.is_dir() { sources(&f, out) } else { out.push(std::fs::read_to_string(f).unwrap().replace("\r\n", "\n")) }
            }
        }
        let mut all = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        for s in all.iter().map(|s| s.split("#[cfg(test)]\nmod tests").next().unwrap()) {
            for start in [concat!("tr", "(\""), concat!("trf", "!(\"")] {
                // Not the end of another name, as in `cstr`.
                for (at, _) in s.match_indices(start).filter(|m| !s[..m.0].ends_with(char::is_alphanumeric)) {
                    let text = s[at + start.len()..].split('"').next().unwrap();
                    assert!(texts.contains(&text), "{text:?} isn't in texts.json");
                }
            }
        }
    }
}
