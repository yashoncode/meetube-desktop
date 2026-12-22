//! One window per settings file: started again, `meetube <link>` hands the link to the window
//! already open and ends. Two would also save their histories over each other.

use std::sync::Mutex;

/// What another start handed over, until the window takes it.
static LINK: Mutex<Option<String>> = Mutex::new(None);

/// The link to open, once.
pub fn link() -> Option<String> {
    LINK.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The pipe that makes this the one running, or none when there can't be one.
// ponytail: Windows only; tokio's UnixListener does the same when Linux and macOS are released.
#[cfg(windows)]
pub use windows::claim;

#[cfg(windows)]
mod windows {
    use std::io::{Read, Write};
    use std::path::Path;
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    const LINK_MAX: usize = 2048;

    pub struct Server {
        name: String,
        pipe: NamedPipeServer,
    }

    /// This process as the one for `data`; none if another is and took `link` (empty: only come
    /// to the front). One that doesn't answer is hung or closing, so this one opens anyway.
    pub fn claim(data: &Path, link: &str) -> Option<Option<Server>> {
        let name = format!(r"\\.\pipe\meetube-{}", sha1_smol::Sha1::from(data.to_string_lossy().to_lowercase()).digest());
        match ServerOptions::new().first_pipe_instance(true).create(&name) {
            Ok(pipe) => Some(Some(Server { name, pipe })),
            Err(_) if hand_over(name, link.chars().take(LINK_MAX / 4).collect()) => None,
            Err(_) => Some(None),
        }
    }

    fn hand_over(name: String, link: String) -> bool {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn AllowSetForegroundWindow(pid: u32) -> i32;
        }
        // SAFETY: a plain call. Windows lets the process just started come to the front, and that
        // one may pass it on (u32::MAX: to any).
        unsafe { AllowSetForegroundWindow(u32::MAX) };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let took = || -> std::io::Result<bool> {
                let mut pipe = std::fs::OpenOptions::new().read(true).write(true).open(&name)?;
                pipe.write_all(format!("{link}\n").as_bytes())?;
                let mut ok = [0];
                pipe.read_exact(&mut ok)?;
                Ok(true)
            };
            let _ = tx.send(took().unwrap_or(false));
        });
        // The other has 3 s to show it; a process that is suspended says nothing at all.
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false)
    }

    impl Server {
        /// Takes links for as long as the app runs.
        pub async fn serve(mut self, ctx: egui::Context) {
            loop {
                if self.pipe.connect().await.is_ok() {
                    let _ = tokio::time::timeout(Duration::from_secs(4), take(&mut self.pipe, &ctx)).await;
                }
                // The next one's pipe before this one goes: the name is never free.
                match ServerOptions::new().create(&self.name) {
                    Ok(next) => self.pipe = next,
                    Err(e) => return log::warn!("no more links from other starts: {e}"),
                }
            }
        }
    }

    /// Reads a link, has the window open it, and says so once it did.
    async fn take(pipe: &mut NamedPipeServer, ctx: &egui::Context) -> std::io::Result<()> {
        let mut line = Vec::new();
        while !line.ends_with(b"\n") && line.len() < LINK_MAX {
            if pipe.read_buf(&mut line).await? == 0 {
                return Ok(());
            }
        }
        let set = |v| *super::LINK.lock().unwrap_or_else(|e| e.into_inner()) = v;
        set(Some(String::from_utf8_lossy(&line).trim().to_owned()));
        for cmd in [egui::ViewportCommand::Minimized(false), egui::ViewportCommand::Focus] {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, cmd);
        }
        for _ in 0..60 {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            tokio::time::sleep(Duration::from_millis(50)).await;
            if super::LINK.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                pipe.write_all(b"1").await?;
                return pipe.flush().await;
            }
        }
        set(None);
        Ok(())
    }
}
