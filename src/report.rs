//! What a release build, which has no console, can still say: a log file next to the settings,
//! and a message box when it can't go on.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The most one run writes: a fault that repeats all night doesn't fill the disk.
const LOG_MAX: usize = 4 << 20;

static LOG: OnceLock<PathBuf> = OnceLock::new();

/// Logs to `meetube.log` in `dir` (the last run's is kept as `meetube.old.log`) and to stderr, and
/// has a panic end up there too. One on the main thread, which ends the app, also shows a message.
pub fn init(dir: Option<&Path>) {
    let file = dir.and_then(|d| {
        let path = d.join("meetube.log");
        let _ = std::fs::create_dir_all(d);
        let _ = std::fs::rename(&path, d.join("meetube.old.log"));
        let f = File::create(&path).ok()?;
        let _ = LOG.set(path);
        Some(f)
    });
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,meetube=info")).target(env_logger::Target::Pipe(Box::new(Log { file, left: LOG_MAX }))).init();
    std::panic::set_hook(Box::new(|info| {
        log::error!("{info}");
        if std::thread::current().name() == Some("main") {
            fatal(crate::lang::tr("MeeTube ran into a bug and has to close. Your history and settings are kept."));
        }
    }));
}

/// Says why the app can't go on, and where the log is.
pub fn fatal(why: &str) {
    let text = LOG.get().map_or(why.to_owned(), |p| format!("{why}\n\n{}\n{}", crate::lang::tr("What happened is in"), p.display()));
    // From a thread of its own: the box's message loop must not call into this one's window.
    #[cfg(windows)]
    let _ = std::thread::spawn(move || {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        const ICON_ERROR: u32 = 0x10;
        const FOREGROUND: u32 = 0x1_0000;
        // SAFETY: two NUL-terminated strings that outlive the call; no owner window.
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(&text).as_ptr(), wide("MeeTube").as_ptr(), ICON_ERROR | FOREGROUND) }
    })
    .join();
    #[cfg(not(windows))]
    eprintln!("{text}");
}

struct Log {
    file: Option<File>,
    left: usize,
}

impl Write for Log {
    /// One record a call, as env_logger's pipe hands them over.
    fn write(&mut self, record: &[u8]) -> io::Result<usize> {
        let line = redact(&String::from_utf8_lossy(record));
        // Neither may fail the other: there is no stderr without a console.
        let _ = io::stderr().write_all(line.as_bytes());
        if let Some(f) = self.file.as_mut().filter(|_| line.len() <= self.left) {
            self.left -= line.len();
            let _ = f.write_all(line.as_bytes());
        }
        Ok(record.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `s` with every URL cut after its host: stream links carry the network's address and a
/// signature, and errors quote them whole.
fn redact(s: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(i) = rest.find("://") {
        let end = |from: usize, stop: &dyn Fn(char) -> bool| rest[from..].find(stop).map_or(rest.len(), |n| from + n);
        let url = end(i + 3, &|c| c.is_whitespace() || "\"'<>()[]{}".contains(c));
        // Of `user:password@host`, not even the user.
        let host = end(i + 3, &|c| !c.is_ascii_alphanumeric() && c != '.' && c != '-').min(url);
        let host = if rest[host..url].split('/').next().is_some_and(|a| a.contains('@')) { i + 3 } else { host };
        out.push_str(&rest[..host]);
        if host < url {
            out.push('…');
        }
        rest = &rest[url..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_keeps_no_links() {
        assert_eq!(redact("error for url (https://rr1.googlevideo.com/videoplayback?ip=1.2.3.4&sig=x) twice: http://a.b/c"), "error for url (https://rr1.googlevideo.com…) twice: http://a.b…");
        assert_eq!(redact("proxy http://me:secret@10.0.0.1:8080, https://youtube.com"), "proxy http://… https://youtube.com");
        assert_eq!(redact("no link: 5 s"), "no link: 5 s");
        assert_eq!(redact("cut ://"), "cut ://");
    }

    #[test]
    fn a_run_writes_so_much_and_no_more() {
        let path = std::env::temp_dir().join(format!("meetube-log-{}", std::process::id()));
        let mut log = Log { file: File::create(&path).ok(), left: 10 };
        for r in ["12345\n", "too long\n", "123\n"] {
            log.write_all(r.as_bytes()).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "12345\n123\n");
        std::fs::remove_file(path).unwrap();
    }
}
