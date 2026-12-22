//! YouTube's own embedded player, for the few videos it lets nothing else play (children's, mostly):
//! a private web view laid over the place of the picture.

use super::*;
use std::sync::Mutex;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

/// In the player: says when the video ends, and which of the app's own keys were pressed.
const SCRIPT: &str = "
if (parent !== window) {
    addEventListener('ended', () => parent.postMessage('ended', '*'), true);
    addEventListener('keydown', e => {
        if (['f', 't', 'Escape'].includes(e.key) && !e.ctrlKey && !e.altKey) {
            e.stopImmediatePropagation();
            parent.postMessage(e.key, '*');
        }
    }, true);
}";

/// The page round it: YouTube plays only in a page that says who it is.
const PAGE: &str = "<!doctype html><meta name=referrer content=strict-origin-when-cross-origin>
<style>html, body, iframe { margin: 0; border: 0; width: 100%; height: 100%; background: #000; overflow: hidden; display: block }</style>
<iframe allow='autoplay; encrypted-media' src='https://www.youtube.com/embed/{id}?autoplay=1&fs=0&rel=0&mute={mute}'></iframe>
<script>addEventListener('message', e => { if (typeof e.data === 'string' && e.data.length < 10) ipc.postMessage(e.data) })</script>";

pub(super) struct Embed {
    // Before the context it was made in.
    web: WebView,
    _context: WebContext,
    said: Arc<Mutex<Vec<String>>>,
    at: Option<Rect>,
}

impl Embed {
    fn new(ctx: &egui::Context, frame: &eframe::Frame, id: &str, muted: bool) -> anyhow::Result<Self> {
        let mut context = WebContext::new(Some(std::env::temp_dir().join("meetube-player")));
        let said = Arc::new(Mutex::new(Vec::new()));
        let page = PAGE.replace("{id}", id).replace("{mute}", if muted { "1" } else { "0" });
        let web = WebViewBuilder::new_with_web_context(&mut context)
            .with_incognito(true)
            .with_autoplay(true)
            .with_visible(false)
            .with_focused(false)
            .with_background_color((0, 0, 0, 255))
            .with_initialization_script_for_main_only(SCRIPT, false)
            .with_custom_protocol("meetube".into(), move |_, _| wry::http::Response::builder().header("Content-Type", "text/html").body(page.clone().into_bytes().into()).expect("a page"))
            .with_https_scheme(true)
            .with_url("meetube://player/")
            .with_ipc_handler({
                let (said, ctx) = (said.clone(), ctx.clone());
                move |r| {
                    said.lock().unwrap().push(r.into_body());
                    ctx.request_repaint();
                }
            })
            .with_navigation_handler(|url| url.starts_with("https://meetube.") || url.starts_with("meetube:"))
            .with_new_window_req_handler({
                let ctx = ctx.clone();
                move |url, _| {
                    if url.starts_with("https://") {
                        ctx.open_url(egui::OpenUrl::new_tab(url));
                    }
                    NewWindowResponse::Deny
                }
            })
            .build_as_child(frame)?;
        Ok(Self { web, _context: context, said, at: None })
    }
}

impl App {
    /// Puts the embedded player where the page drew the last frame's place for it, or ends it.
    pub(super) fn place_embed(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some((id, rect)) = self.embed_at.take() else {
            self.embed = None;
            return;
        };
        if !matches!(&self.embed, Some((i, _)) if *i == id) {
            let made = Embed::new(ctx, frame, &id, self.settings.muted);
            self.embed = Some((id, made.inspect_err(|e| log::warn!("the embedded player: {e:#}")).ok()));
        }
        let Some((_, Some(e))) = &mut self.embed else { return };
        // What the app draws can't be over it: out of the way of menus.
        let at = Some(rect).filter(|r| r.height() > 120.0 && !egui::Popup::is_any_open(ctx));
        if e.at != at {
            if let Some(r) = at {
                let r = r * ctx.pixels_per_point();
                let _ = e.web.set_bounds(wry::Rect { position: PhysicalPosition::new(r.left().round() as i32, r.top().round() as i32).into(), size: PhysicalSize::new(r.width().round() as u32, r.height().round() as u32).into() });
            }
            let _ = e.web.set_visible(at.is_some());
            e.at = at;
        }
        let said = std::mem::take(&mut *e.said.lock().unwrap());
        for s in said {
            match s.as_str() {
                "ended" if self.settings.autoplay || !self.queue.is_empty() => self.next_video(),
                "f" => self.set_fullscreen(!self.fullscreen),
                "Escape" if self.fullscreen => self.set_fullscreen(false),
                "t" => self.settings.cinema = !self.settings.cinema,
                _ => {}
            }
        }
    }
}
