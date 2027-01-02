#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod challenge;
mod covers;
mod download;
mod glass;
mod instance;
mod kawarp;
mod lang;
mod loader;
mod lounge;
mod lyrics;
mod mpv;
mod pane;
mod playlists;
mod quic;
mod report;
mod session;
#[cfg(any(windows, target_os = "linux"))]
mod signin;
mod sound;
mod translate;
mod update;
#[cfg(windows)]
mod voice;
mod yt;
mod yt_browse;
mod yt_music;
mod yt_player;
mod yt_shorts;
mod yt_watch;

use std::path::{Path, PathBuf};

fn main() {
    // A process of its own, so it comes before the log and the one window rule.
    #[cfg(windows)]
    if let Some(a @ ("--sign-in" | "--renew")) = std::env::args().nth(1).as_deref() {
        signin::run(a == "--renew");
    }

    // Another place for the settings and history, to try things without touching one's own.
    let data: Option<PathBuf> = std::env::var_os("MEETUBE_DATA").map(Into::into).or_else(|| Some(eframe::storage_dir("meetube")?.join("app.ron")));
    // Entered for the app's whole run, so the UI thread can spawn requests.
    let rt = tokio::runtime::Runtime::new().expect("a tokio runtime");
    let _enter = rt.enter();
    let server = match &data {
        Some(d) => match instance::claim(d, &std::env::args().nth(1).unwrap_or_default()) {
            Some(server) => server,
            None => return,
        },
        None => None,
    };
    report::init(data.as_deref().and_then(Path::parent));
    if let Some(d) = &data {
        keep_backup(d);
    }
    let options = eframe::NativeOptions {
        // The icon is the one picked in Settings, set on the first frame (app/customize.rs).
        viewport: egui::ViewportBuilder::default().with_title("MeeTube").with_app_id("meetube").with_icon(egui::IconData::default()).with_inner_size([1360.0, 860.0]).with_min_inner_size([760.0, 520.0]),
        persistence_path: data,
        ..Default::default()
    };
    let run = eframe::run_native(
        "MeeTube",
        options,
        Box::new(|cc| {
            if let Some(s) = server {
                tokio::spawn(s.serve(cc.egui_ctx.clone()));
            }
            Ok(Box::new(app::App::new(cc)))
        }),
    );
    if let Err(e) = run {
        log::error!("no window: {e}");
        // The settings, with the language picked, come with the window.
        lang::speak("");
        report::fatal(&format!("{}\n\n{e}", lang::tr("MeeTube couldn't open its window. It draws with OpenGL, which the graphics driver has to offer: updating the driver usually helps.")));
        std::process::exit(1);
    }
}

/// eframe writes the settings and history over the old file, so a power cut halfway loses both.
/// A whole file is copied when the app starts; one cut short is replaced by that copy.
fn keep_backup(data: &Path) {
    let backup = data.with_extension("ron.bak");
    // The last thing eframe writes is the map's closing brace.
    let whole = |p: &Path| std::fs::read(p).is_ok_and(|b| b.trim_ascii_end().ends_with(b"}"));
    let copied = if whole(data) {
        std::fs::copy(data, &backup)
    } else if data.exists() && whole(&backup) {
        log::warn!("the settings file was cut short; back to the copy from the last start");
        std::fs::copy(&backup, data)
    } else {
        return;
    };
    if let Err(e) = copied {
        log::warn!("the settings' backup: {e}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_settings_file_cut_short_comes_back() {
        let dir = std::env::temp_dir().join(format!("meetube-backup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("app.ron");
        let start = |now: Option<&str>| {
            if let Some(s) = now {
                std::fs::write(&data, s).unwrap();
            }
            super::keep_backup(&data);
            std::fs::read_to_string(&data).ok()
        };
        assert_eq!(start(None), None);
        assert_eq!(start(Some("{\n \"a\": \"1\",\n}")).as_deref(), Some("{\n \"a\": \"1\",\n}"));
        assert_eq!(start(Some("{\n \"a\"")).as_deref(), Some("{\n \"a\": \"1\",\n}"));
        assert_eq!(start(Some("")).as_deref(), Some("{\n \"a\": \"1\",\n}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
