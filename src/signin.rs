//! Google's own sign-in page in a window of its own, run as `meetube --sign-in`. It is a private
//! session (WebView2's InPrivate), gone with the window; all that is taken from it is youtube.com's
//! cookies, handed to the app that started it over a pipe. The password never leaves Google's page.

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder};

const START: &str = "https://accounts.google.com/ServiceLogin?service=youtube&prompt=select_account&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26next%3D%252F";

/// Opens the window from the app. The `Cookie` header; none when it was closed.
pub fn ask() -> anyhow::Result<Option<String>> {
    use std::os::windows::process::CommandExt;
    const NO_CONSOLE: u32 = 0x0800_0000;
    let out = std::process::Command::new(std::env::current_exe()?).arg("--sign-in").stderr(std::process::Stdio::inherit()).creation_flags(NO_CONSOLE).output()?;
    match out.status.code() {
        Some(0) => Ok(Some(String::from_utf8(out.stdout)?).filter(|s| !s.is_empty())),
        Some(REFUSED) => anyhow::bail!("Google didn't accept the sign in. Try again."),
        _ => anyhow::bail!("The sign in window couldn't open. It needs Microsoft's WebView2 Runtime."),
    }
}

const REFUSED: i32 = 3;

/// The window itself. Ends the process.
pub fn run() -> ! {
    let code = window().unwrap_or_else(|e| {
        log::error!("sign in: {e}");
        1
    });
    std::process::exit(code)
}

fn window() -> anyhow::Result<i32> {
    let events = EventLoop::<String>::with_user_event().build()?;
    let mut app = SignIn { proxy: events.create_proxy(), web: None, context: WebContext::new(Some(std::env::temp_dir().join("meetube-sign-in"))), code: 0 };
    events.run_app(&mut app)?;
    Ok(app.code)
}

struct SignIn {
    /// Tells of pages as they finish: their cookies can't be read from inside the web view's own call.
    proxy: EventLoopProxy<String>,
    // The web view goes before the window it is in.
    web: Option<(WebView, Window)>,
    context: WebContext,
    code: i32,
}

impl ApplicationHandler<String> for SignIn {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.web.is_some() {
            return;
        }
        let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(image::DynamicImage::into_rgba8).and_then(|i| winit::window::Icon::from_rgba(i.to_vec(), i.width(), i.height()).ok());
        let look = Window::default_attributes().with_title("Sign in to YouTube").with_window_icon(icon).with_inner_size(winit::dpi::LogicalSize::new(520.0, 720.0));
        let proxy = self.proxy.clone();
        let opened = events.create_window(look).map_err(anyhow::Error::from).and_then(|w| {
            let web = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_incognito(true)
                .with_url(START)
                .with_on_page_load_handler(move |event, url| {
                    if matches!(event, PageLoadEvent::Finished) {
                        let _ = proxy.send_event(url);
                    }
                })
                .build(&w)?;
            Ok((web, w))
        });
        match opened {
            Ok(web) => self.web = Some(web),
            Err(e) => {
                log::error!("sign in: {e}");
                self.code = 1;
                events.exit();
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, url: String) {
        let Some(path) = url.strip_prefix(crate::session::ORIGIN) else { return };
        let Some((web, _)) = &self.web else { return };
        if path.starts_with("/oops") {
            self.code = REFUSED;
            events.exit();
            return;
        }
        let cookies = web.cookies_for_url(crate::session::ORIGIN).unwrap_or_default();
        if cookies.iter().any(|c| matches!(c.name(), "SAPISID" | "__Secure-3PAPISID") && !c.value().is_empty()) {
            print!("{}", cookies.iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; "));
            events.exit();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if event == WindowEvent::CloseRequested {
            events.exit();
        }
    }
}
