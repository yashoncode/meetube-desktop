#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod glass;
mod mpv;
mod yt;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,meetube=info")).init();
    // Entered for the app's whole run, so the UI thread can spawn requests.
    let rt = tokio::runtime::Runtime::new().expect("a tokio runtime");
    let _enter = rt.enter();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("the app icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("MeeTube").with_app_id("meetube").with_icon(icon).with_inner_size([1360.0, 860.0]).with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("MeeTube", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
