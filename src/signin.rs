//! Google's own sign-in page in a window of its own, run as `meetube --sign-in`. Its browser is kept
//! in the app's folder until signing out, as only it can renew the session (see `session::browser`):
//! `meetube --renew` opens youtube.com in it, unseen. All that is taken from it is youtube.com's
//! cookies, handed to the app that started it over a pipe. The password never leaves Google's page.

use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder};

const START: &str = "https://accounts.google.com/ServiceLogin?service=youtube&prompt=select_account&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26next%3D%252F";

/// Opens the window from the app. The `Cookie` header; none when it was closed.
pub fn ask() -> anyhow::Result<Option<String>> {
    // Another account may have been in it.
    if let Some(b) = crate::session::browser().filter(|b| b.exists())
        && let Err(e) = std::fs::remove_dir_all(b)
    {
        log::warn!("the last sign-in's browser couldn't be removed: {e}");
    }
    start("--sign-in")
}

/// Has the browser that signed in renew the session. The `Cookie` header; none when it is signed out.
pub fn renew() -> anyhow::Result<Option<String>> {
    start("--renew")
}

fn start(how: &str) -> anyhow::Result<Option<String>> {
    use std::os::windows::process::CommandExt;
    const NO_CONSOLE: u32 = 0x0800_0000;
    let out = std::process::Command::new(std::env::current_exe()?).args([how, crate::lang::tr("Sign in to YouTube")]).stderr(std::process::Stdio::inherit()).creation_flags(NO_CONSOLE).output()?;
    match out.status.code() {
        Some(0) => Ok(Some(String::from_utf8(out.stdout)?).filter(|s| !s.is_empty())),
        Some(LATE) => anyhow::bail!("youtube.com didn't open in time"),
        Some(REFUSED) => anyhow::bail!("Google didn't accept the sign in. Try again."),
        _ => anyhow::bail!("The sign in window couldn't open. It needs Microsoft's WebView2 Runtime."),
    }
}

const REFUSED: i32 = 3;
const LATE: i32 = 4;
/// How long youtube.com's page gets to renew the session: when there is nothing to renew, it doesn't say so.
const SETTLE: Duration = Duration::from_secs(12);

/// The window itself. Ends the process.
pub fn run(unseen: bool) -> ! {
    let code = window(unseen).unwrap_or_else(|e| {
        log::error!("sign in: {e}");
        1
    });
    std::process::exit(code)
}

fn window(unseen: bool) -> anyhow::Result<i32> {
    let events = EventLoop::<String>::with_user_event().build()?;
    let mut app = SignIn { proxy: events.create_proxy(), web: None, context: WebContext::new(crate::session::browser()), code: 0, unseen, before: None, until: unseen.then(|| Instant::now() + Duration::from_secs(40)), opened: false };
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
    /// Renewing, not signing in.
    unseen: bool,
    /// What it had when it was opened.
    before: Option<String>,
    /// When it is over, whatever came.
    until: Option<Instant>,
    /// youtube.com is there.
    opened: bool,
}

impl SignIn {
    fn cookies(&self) -> Vec<wry::cookie::Cookie<'static>> {
        self.web.as_ref().and_then(|(w, _)| w.cookies_for_url(crate::session::ORIGIN).ok()).unwrap_or_default()
    }
}

fn token(cookies: &[wry::cookie::Cookie<'static>]) -> Option<String> {
    cookies.iter().find(|c| c.name() == "__Secure-1PSIDTS").map(|c| c.value().to_owned())
}

impl ApplicationHandler<String> for SignIn {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.web.is_some() {
            return;
        }
        let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(image::DynamicImage::into_rgba8).and_then(|i| winit::window::Icon::from_rgba(i.to_vec(), i.width(), i.height()).ok());
        // Said by the app, which knows the language.
        let title = std::env::args().nth(2).unwrap_or_else(|| "Sign in to YouTube".into());
        let look = Window::default_attributes().with_title(title).with_window_icon(icon).with_inner_size(winit::dpi::LogicalSize::new(520.0, 720.0)).with_visible(!self.unseen);
        let proxy = self.proxy.clone();
        let opened = events.create_window(look).map_err(anyhow::Error::from).and_then(|w| {
            let web = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_general_autofill_enabled(false)
                .with_url(if self.unseen { crate::session::ORIGIN } else { START })
                .with_on_page_load_handler(move |event, url| {
                    if matches!(event, PageLoadEvent::Finished) {
                        let _ = proxy.send_event(url);
                    }
                })
                .build(&w)?;
            Ok((web, w))
        });
        match opened {
            Ok(web) => {
                self.web = Some(web);
                self.before = token(&self.cookies());
            }
            Err(e) => {
                log::error!("sign in: {e}");
                self.code = 1;
                events.exit();
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, url: String) {
        let Some(path) = url.strip_prefix(crate::session::ORIGIN) else { return };
        if path.starts_with("/oops") {
            self.code = REFUSED;
            events.exit();
            return;
        }
        let signed_in = self.cookies().iter().any(|c| matches!(c.name(), "SAPISID" | "__Secure-3PAPISID") && !c.value().is_empty());
        if self.opened || !signed_in && !self.unseen {
            return;
        }
        self.opened = true;
        if !signed_in {
            // Nothing to hand over.
            events.exit();
            return;
        }
        // The page still has to tie the session to this browser, or to renew it.
        self.until = Some(Instant::now() + if self.unseen { SETTLE } else { SETTLE / 2 });
        if let Some((_, w)) = &self.web {
            w.set_visible(false);
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let Some(until) = self.until.filter(|_| !events.exiting()) else { return };
        let now = Instant::now();
        if self.opened {
            let cookies = self.cookies();
            if self.unseen && token(&cookies) != self.before || now >= until {
                print!("{}", cookies.iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; "));
                events.exit();
                return;
            }
        } else if now >= until {
            self.code = LATE;
            events.exit();
            return;
        }
        events.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(500)));
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if event == WindowEvent::CloseRequested {
            events.exit();
        }
    }
}
