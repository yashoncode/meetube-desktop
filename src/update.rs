//! New versions, from the releases on GitHub: found when the app starts, installed when asked.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

const LATEST: &str = "https://api.github.com/repos/yashoncode/meetube-desktop/releases/latest";
pub const PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    /// The installer's address and its SHA-256; none where the app can't install it itself.
    installer: Option<(String, String)>,
}

/// The newest release, if it is newer than this app.
pub async fn check(http: &reqwest::Client) -> anyhow::Result<Option<Update>> {
    let r = http.get(LATEST).header("User-Agent", "MeeTube").timeout(Duration::from_secs(10)).send().await?;
    // None has been released yet.
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(newer(&r.error_for_status()?.json().await?, env!("CARGO_PKG_VERSION")))
}

fn newer(release: &Value, than: &str) -> Option<Update> {
    let version = release["tag_name"].as_str()?.trim_start_matches('v');
    if number(version)? <= number(than)? {
        return None;
    }
    let installer = release["assets"].as_array().into_iter().flatten().filter(|_| cfg!(windows)).find_map(|a| {
        let url = a["browser_download_url"].as_str().filter(|u| u.starts_with(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/download/")) && u.ends_with("-windows-x64-setup.exe"))?;
        Some((url.to_owned(), a["digest"].as_str()?.strip_prefix("sha256:")?.to_owned()))
    });
    Some(Update { version: version.to_owned(), installer })
}

fn number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let n = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(n)
}

impl Update {
    pub fn installs(&self) -> bool {
        self.installer.is_some()
    }

    /// Downloads the installer, and keeps it only if it is the file GitHub was given.
    pub async fn download(&self, http: &reqwest::Client) -> anyhow::Result<PathBuf> {
        let (url, sha) = self.installer.as_ref().ok_or_else(|| anyhow::anyhow!("this release has no installer"))?;
        let bytes = http.get(url).header("User-Agent", "MeeTube").timeout(Duration::from_secs(900)).send().await?.error_for_status()?.bytes().await?;
        let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        anyhow::ensure!(got.eq_ignore_ascii_case(sha), "the download is damaged");
        let to = std::env::temp_dir().join(format!("MeeTube-{}-setup.exe", self.version));
        std::fs::write(&to, &bytes)?;
        Ok(to)
    }
}

/// Starts the installer, which opens the app again when it is done: this one has to close now.
pub fn install(setup: &Path) -> std::io::Result<()> {
    std::process::Command::new(setup).args(["/SP-", "/SILENT", "/NORESTART", "/CLOSEAPPLICATIONS"]).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_newer_release_with_its_own_installer() {
        let file = |url: &str| json!({"browser_download_url": url, "digest": "sha256:ab"});
        let ours = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/download/v0.10.0/MeeTube-0.10.0-windows-x64-setup.exe");
        let release = |tag: &str, url: &str| json!({"tag_name": tag, "assets": [file("https://x/SHA256SUMS.txt"), file(url)]});
        let u = newer(&release("v0.10.0", ours), "0.9.9").unwrap();
        assert_eq!((u.version.as_str(), u.installs()), ("0.10.0", cfg!(windows)));
        assert!(!newer(&release("v0.10.0", "https://evil.example/a-windows-x64-setup.exe"), "0.9.9").unwrap().installs());
        for (tag, have) in [("v0.9.9", "0.9.9"), ("v0.9.8", "0.9.9"), ("nightly", "0.9.9"), ("v1.0", "0.9.9")] {
            assert_eq!(newer(&release(tag, ours), have), None, "{tag}");
        }
    }
}
