//! libmpv, loaded at run time: streaming, decoding on the GPU (H.264, VP9, AV1 up to 4K),
//! sound, A/V sync, captions. It draws each frame into a GL texture the window shows like any
//! image, so glass and controls sit on top of the video with no copies through the CPU.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use eframe::glow::{self, HasContext};

#[cfg(windows)]
const LIB: &[&str] = &["libmpv-2.dll"];
#[cfg(target_os = "macos")]
/// The one in the app, or Homebrew's.
const LIB: &[&str] = &["@executable_path/../Frameworks/libmpv.2.dylib", "/opt/homebrew/lib/libmpv.2.dylib", "/usr/local/lib/libmpv.2.dylib", "libmpv.2.dylib"];
#[cfg(all(unix, not(target_os = "macos")))]
const LIB: &[&str] = &["libmpv.so.2"];

const FORMAT_STRING: c_int = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_DOUBLE: c_int = 5;
const EVENT_NONE: c_int = 0;
const EVENT_SHUTDOWN: c_int = 1;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
#[cfg(target_os = "linux")]
const EVENT_PLAYBACK_RESTART: c_int = 21;
const END_FILE_EOF: c_int = 0;
const END_FILE_ERROR: c_int = 4;
const RENDER_API_TYPE: c_int = 1;
const RENDER_OPENGL_INIT_PARAMS: c_int = 2;
const RENDER_OPENGL_FBO: c_int = 3;
const RENDER_FLIP_Y: c_int = 4;
const RENDER_BLOCK_FOR_TARGET_TIME: c_int = 12;
const RENDER_UPDATE_FRAME: u64 = 1;

/// Light and quick: bilinear scaling, the GPU decoder where there is one, a 20 s read-ahead.
const OPTIONS: &[(&str, &str)] = &[
    ("vo", "libmpv"),
    ("hwdec", "auto-safe"),
    ("profile", "fast"),
    ("keep-open", "yes"),
    ("idle", "yes"),
    ("ytdl", "no"),
    ("osc", "no"),
    ("load-scripts", "no"),
    ("input-default-bindings", "no"),
    ("cache", "yes"),
    ("demuxer-max-bytes", "64MiB"),
    ("demuxer-max-back-bytes", "16MiB"),
    ("demuxer-readahead-secs", "20"),
    ("stream-lavf-o", "reconnect=1,reconnect_delay_max=4"),
    // YouTube slows down a request for a whole file to little more than it plays at; a piece it sends at once.
    ("curl-max-request-size", "1MiB"),
    ("network-timeout", "15"),
    ("audio-client-name", "MeeTube"),
    ("volume-max", "200"),
    ("sub-font-size", "40"),
    ("sub-border-size", "2.5"),
    ("user-agent", crate::yt::VISION_UA),
];

#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    reply: u64,
    data: *mut c_void,
}

#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct GlInit {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    ctx: *mut c_void,
}

#[repr(C)]
struct Fbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

type Callback = Option<unsafe extern "C" fn(*mut c_void)>;

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Api {
            _lib: libloading::Library,
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }

        impl Api {
            fn load() -> Result<Self, libloading::Error> {
                // SAFETY: libmpv's C API with the signatures of client.h and render.h (API 2.x).
                unsafe {
                    let lib = LIB[1..].iter().fold(libloading::Library::new(LIB[0]), |lib, name| lib.or_else(|_| libloading::Library::new(name)))?;
                    $(let $name = *lib.get::<unsafe extern "C" fn($($arg),*) $(-> $ret)?>(concat!("mpv_", stringify!($name), "\0").as_bytes())?;)*
                    Ok(Self { _lib: lib, $($name,)* })
                }
            }
        }
    };
}

api! {
    create: fn() -> *mut c_void;
    initialize: fn(*mut c_void) -> c_int;
    terminate_destroy: fn(*mut c_void);
    set_option_string: fn(*mut c_void, *const c_char, *const c_char) -> c_int;
    set_property_string: fn(*mut c_void, *const c_char, *const c_char) -> c_int;
    get_property: fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int;
    command: fn(*mut c_void, *mut *const c_char) -> c_int;
    free: fn(*mut c_void);
    wait_event: fn(*mut c_void, f64) -> *mut Event;
    set_wakeup_callback: fn(*mut c_void, Callback, *mut c_void);
    error_string: fn(c_int) -> *const c_char;
    render_context_create: fn(*mut *mut c_void, *mut c_void, *mut RenderParam) -> c_int;
    render_context_set_update_callback: fn(*mut c_void, Callback, *mut c_void);
    render_context_update: fn(*mut c_void) -> u64;
    render_context_render: fn(*mut c_void, *mut RenderParam) -> c_int;
    render_context_free: fn(*mut c_void);
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn error(api: &Api, code: c_int) -> String {
    // SAFETY: mpv_error_string returns a static string for any code.
    unsafe { CStr::from_ptr((api.error_string)(code)) }.to_string_lossy().into_owned()
}

/// mpv's threads ask for a repaint: a new frame, or news (an event, a property changed).
unsafe extern "C" fn repaint(ctx: *mut c_void) {
    // SAFETY: `ctx` is the Player's boxed egui::Context, alive until mpv is torn down.
    unsafe { (*(ctx as *const egui::Context)).request_repaint() }
}

#[cfg(windows)]
unsafe extern "C" fn gl_proc(_: *mut c_void, name: *const c_char) -> *mut c_void {
    static GL: OnceLock<Option<libloading::Library>> = OnceLock::new();
    // SAFETY: opengl32.dll is the system's; its functions are looked up by name.
    unsafe {
        let Some(gl) = GL.get_or_init(|| libloading::Library::new("opengl32.dll").ok()) else { return null_mut() };
        // Extensions and GL 1.2+ come from wglGetProcAddress; GL 1.1 only from the DLL itself.
        if let Ok(wgl) = gl.get::<unsafe extern "system" fn(*const c_char) -> *mut c_void>(b"wglGetProcAddress\0") {
            let p = wgl(name);
            if !matches!(p as isize, -1..=3) {
                return p;
            }
        }
        gl.get::<*mut c_void>(CStr::from_ptr(name).to_bytes_with_nul()).map(|s| *s).unwrap_or(null_mut())
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn gl_proc(_: *mut c_void, name: *const c_char) -> *mut c_void {
    static GL: OnceLock<Option<libloading::Library>> = OnceLock::new();
    // SAFETY: the system's OpenGL, which the window draws with; it has every function by name.
    unsafe {
        let Some(gl) = GL.get_or_init(|| libloading::Library::new("/System/Library/Frameworks/OpenGL.framework/OpenGL").ok()) else { return null_mut() };
        gl.get::<*mut c_void>(CStr::from_ptr(name).to_bytes_with_nul()).map(|s| *s).unwrap_or(null_mut())
    }
}

// ponytail: EGL only (Wayland, and X11 through glutin's EGL); GLX when someone runs there.
#[cfg(not(any(windows, target_os = "macos")))]
unsafe extern "C" fn gl_proc(_: *mut c_void, name: *const c_char) -> *mut c_void {
    static EGL: OnceLock<Option<libloading::Library>> = OnceLock::new();
    // SAFETY: eglGetProcAddress from the system's libEGL.
    unsafe {
        let Some(egl) = EGL.get_or_init(|| libloading::Library::new("libEGL.so.1").ok()) else { return null_mut() };
        egl.get::<unsafe extern "C" fn(*const c_char) -> *mut c_void>(b"eglGetProcAddress\0").map(|f| f(name)).unwrap_or(null_mut())
    }
}

/// The texture mpv draws into, at the size it is shown.
struct Target {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    size: [i32; 2],
    id: egui::TextureId,
    /// What `colours` shrinks the picture into, once asked.
    small: Option<(glow::Texture, glow::Framebuffer)>,
}

/// One mpv, reused for every video.
pub struct Player {
    api: &'static Api,
    mpv: *mut c_void,
    render: *mut c_void,
    target: Option<Target>,
    /// Handed to mpv's callbacks; outlives them (dropped after mpv is).
    _wake: Box<egui::Context>,
    /// Why the last video stopped, if it failed.
    pub error: Option<String>,
    /// Where it was and how long it is, as last seen: tells a stream cut off from a real end.
    seen: (f64, f64),
    /// Changes when playback resumes after a load or seek, including seeks from the UI.
    #[cfg(target_os = "linux")]
    pub restarts: u64,
    /// The video asked for is the one mpv has: until then what it says is about the last one.
    loaded: bool,
    /// Where it was asked to start, until it has.
    from: Option<f64>,
    /// mpv fills the texture (`fills`).
    filled: bool,
}

/// Whether a picture of `aspect` is as good as the shape of `size`: mpv rounds down, and leaves a black line beside it.
fn fills(aspect: f64, size: [i32; 2]) -> bool {
    (aspect * size[1] as f64 / size[0] as f64 - 1.0).abs() < 0.005
}

/// Where a video was cut off, if it was: refused what comes next, mpv says it is at the end, and
/// refused the place it was to start `from`, it plays from the beginning.
fn cut(from: Option<f64>, pos: f64, dur: f64, eof: bool) -> Option<f64> {
    // The keyframe before `from` is a few seconds away at most.
    from.filter(|f| pos + 30.0 < *f).or((eof && dur - pos > 5.0).then_some(pos))
}

/// libmpv, loaded once.
fn api() -> Result<&'static Api, String> {
    API.get_or_init(|| Api::load().map_err(|e| crate::trf!("The video player, {}, didn't load. It, or a file it needs, is missing. ({})", LIB[LIB.len() - 1], e))).as_ref().map_err(Clone::clone)
}

/// Loads libmpv off the UI thread: a quarter of a second from a cold disk, which would show.
pub fn load() {
    std::thread::spawn(api);
}

impl Player {
    /// Needs the window's GL context current (it is, during `App::ui`).
    pub fn new(ctx: &egui::Context) -> Result<Self, String> {
        let api = api()?;
        // SAFETY: the calls follow client.h and render.h: options before initialize, the render
        // context created on the thread whose GL context is current, freed before the handle.
        unsafe {
            let mpv = (api.create)();
            if mpv.is_null() {
                return Err(crate::lang::tr("libmpv couldn't start").into());
            }
            for (k, v) in OPTIONS {
                let r = (api.set_option_string)(mpv, cstr(k).as_ptr(), cstr(v).as_ptr());
                if r < 0 {
                    log::warn!("mpv: option {k}={v}: {}", error(api, r));
                }
            }
            let r = (api.initialize)(mpv);
            if r < 0 {
                (api.terminate_destroy)(mpv);
                return Err(crate::trf!("libmpv couldn't start: {}", error(api, r)));
            }
            let wake = Box::new(ctx.clone());
            let wake_ptr = &*wake as *const egui::Context as *mut c_void;
            (api.set_wakeup_callback)(mpv, Some(repaint), wake_ptr);
            let mut init = GlInit { get_proc_address: gl_proc, ctx: null_mut() };
            let mut params = [
                RenderParam { kind: RENDER_API_TYPE, data: c"opengl".as_ptr() as *mut c_void },
                RenderParam { kind: RENDER_OPENGL_INIT_PARAMS, data: &mut init as *mut GlInit as *mut c_void },
                RenderParam { kind: 0, data: null_mut() },
            ];
            let mut render = null_mut();
            let r = (api.render_context_create)(&mut render, mpv, params.as_mut_ptr());
            if r < 0 {
                (api.terminate_destroy)(mpv);
                return Err(crate::trf!("mpv can't draw in this window: {}", error(api, r)));
            }
            (api.render_context_set_update_callback)(render, Some(repaint), wake_ptr);
            Ok(Self {
                api, mpv, render, target: None, _wake: wake, error: None, seen: (0.0, 0.0), loaded: false, from: None, filled: false,
                #[cfg(target_os = "linux")]
                restarts: 0,
            })
        }
    }

    /// Whether mpv took it.
    pub fn command(&self, args: &[&str]) -> bool {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).chain([null()]).collect();
        // SAFETY: a NULL-terminated array of C strings that outlive the call.
        let r = unsafe { (self.api.command)(self.mpv, ptrs.as_mut_ptr()) };
        if r < 0 {
            log::warn!("mpv: {}: {}", args[0], error(self.api, r));
        }
        r >= 0
    }

    /// Whether mpv took it.
    pub fn set(&self, name: &str, value: &str) -> bool {
        // SAFETY: two C strings that outlive the call.
        let r = unsafe { (self.api.set_property_string)(self.mpv, cstr(name).as_ptr(), cstr(value).as_ptr()) };
        if r < 0 {
            log::warn!("mpv: {name}={value}: {}", error(self.api, r));
        }
        r >= 0
    }

    fn get<T: Default>(&self, name: &str, format: c_int) -> Option<T> {
        let mut v = T::default();
        // SAFETY: `format` matches T at every call site (f64 DOUBLE, c_int FLAG).
        let r = unsafe { (self.api.get_property)(self.mpv, cstr(name).as_ptr(), format, &mut v as *mut T as *mut c_void) };
        (r >= 0).then_some(v)
    }

    fn get_f64(&self, name: &str) -> Option<f64> {
        self.get(name, FORMAT_DOUBLE)
    }

    fn get_flag(&self, name: &str) -> bool {
        self.get::<c_int>(name, FORMAT_FLAG).is_some_and(|f| f != 0)
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        let mut p: *mut c_char = null_mut();
        // SAFETY: mpv hands back a string we own and free with mpv_free.
        unsafe {
            if (self.api.get_property)(self.mpv, cstr(name).as_ptr(), FORMAT_STRING, &mut p as *mut *mut c_char as *mut c_void) < 0 || p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.free)(p as *mut c_void);
            Some(s)
        }
    }

    /// Plays a DASH pair: the picture from `video`, the sound from `audio` (or none), from `at` seconds. Unless
    /// `exact`, from the keyframe before it: decoding from there up to `at` takes a second or more.
    pub fn load(&mut self, video: &str, audio: &str, at: f64, exact: bool) {
        self.error = None;
        self.seen = (at, 0.0);
        self.loaded = false;
        self.from = Some(at);
        self.command(&["change-list", "audio-files", "clr", ""]);
        if !audio.is_empty() {
            self.command(&["change-list", "audio-files", "append", audio]);
        }
        // Not as `loadfile`'s options: mpv 0.38 moved them behind another argument.
        self.set("start", &format!("{at:.2}"));
        self.set("hr-seek", if exact { "default" } else { "no" });
        self.command(&["loadfile", video, "replace"]);
    }

    pub fn stop(&mut self) {
        self.command(&["stop"]);
    }

    pub fn add_subtitle(&self, url: &str, title: &str) {
        self.command(&["sub-add", url, "select", title]);
    }

    pub fn position(&self) -> f64 {
        self.get_f64("time-pos").unwrap_or(0.0)
    }

    pub fn duration(&self) -> f64 {
        self.get_f64("duration").unwrap_or(0.0)
    }

    /// How far ahead of the start the read-ahead reaches, in seconds of the video.
    pub fn buffered(&self) -> f64 {
        self.position() + self.get_f64("demuxer-cache-duration").unwrap_or(0.0)
    }

    pub fn paused(&self) -> bool {
        self.get_flag("pause")
    }

    pub fn set_paused(&self, paused: bool) {
        self.set("pause", if paused { "yes" } else { "no" });
    }

    pub fn toggle(&self) {
        self.set_paused(!self.paused());
    }

    /// Waiting on the network, or on the first frame of a new video.
    pub fn loading(&self) -> bool {
        self.get_flag("paused-for-cache") || self.get_flag("seeking") || self.get_f64("time-pos").is_none()
    }

    pub fn ended(&self) -> bool {
        self.loaded && self.error.is_none() && self.get_flag("eof-reached")
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub fn looped(&self) -> bool {
        self.get_string("loop-file").is_some_and(|l| l != "no")
    }

    pub fn set_loop(&self, on: bool) {
        self.set("loop-file", if on { "inf" } else { "no" });
    }

    /// So many frames on, or back. A seek: mpv's own frame-step leaves it playing until the next
    /// frame is drawn, which held down never settles.
    pub fn step(&self, frames: f64) {
        self.seek_by(frames / self.get_f64("container-fps").filter(|f| *f > 0.0).unwrap_or(30.0));
    }

    /// Where the video was when it last played.
    pub fn last_position(&self) -> f64 {
        self.seen.0
    }

    /// Reuse the readings from poll for desktop media controls.
    #[cfg(target_os = "linux")]
    pub fn clock(&self) -> (f64, f64) {
        self.seen
    }

    pub fn seek(&self, to: f64) {
        self.seek_as(to.max(0.0), "absolute+exact");
    }

    /// Presses in quick succession add up.
    pub fn seek_by(&self, by: f64) {
        self.seek_as(by, "relative+exact");
    }

    fn seek_as(&self, secs: f64, how: &str) {
        // mpv pauses at the end; off it again, the video plays.
        let ended = self.ended();
        self.command(&["seek", &format!("{secs:.3}"), how]);
        if ended {
            self.set_paused(false);
        }
    }

    /// Takes in what mpv has to say; keeps the reason a video failed.
    pub fn poll(&mut self) {
        if self.loaded
            && let (Some(p), Some(d)) = (self.get_f64("time-pos"), self.get_f64("duration"))
        {
            self.seen = (p, d);
        }
        loop {
            // SAFETY: mpv_wait_event returns a valid event, owned by mpv until the next call.
            let e = unsafe { &*(self.api.wait_event)(self.mpv, 0.0) };
            match e.id {
                EVENT_NONE => break,
                EVENT_FILE_LOADED => self.loaded = true,
                #[cfg(target_os = "linux")]
                EVENT_PLAYBACK_RESTART => self.restarts = self.restarts.wrapping_add(1),
                EVENT_END_FILE if !e.data.is_null() => {
                    // SAFETY: an END_FILE event's data is an mpv_event_end_file.
                    let end = unsafe { &*(e.data as *const EndFile) };
                    let (pos, dur) = self.seen;
                    if end.reason == END_FILE_ERROR {
                        self.error = Some(crate::trf!("The video couldn't play ({})", error(self.api, end.error)));
                    } else if end.reason == END_FILE_EOF && dur - pos > 5.0 {
                        // The connection was cut and reconnecting didn't help.
                        self.error = Some(crate::trf!("The video stopped at {} s of {}", pos.round(), dur.round()));
                    }
                }
                _ => {}
            }
        }
        if self.loaded && self.error.is_none() && !self.get_flag("seeking") && let Some(pos) = self.get_f64("time-pos") {
            let dur = self.duration();
            if let Some(at) = cut(self.from.take(), pos, dur, self.get_flag("eof-reached")) {
                self.error = Some(crate::trf!("The video stopped at {} s of {}", at.round(), dur.round()));
                (self.seen, self.loaded) = ((at, dur), false);
                self.set_paused(true);
            }
        }
    }

    /// Makes the texture mpv draws into, once (egui learns of it through `frame`).
    pub fn attach(&mut self, gl: &glow::Context, frame: &mut eframe::Frame) {
        if self.target.is_some() {
            return;
        }
        // SAFETY: the window's GL context is current during `App::ui`.
        unsafe {
            let (Ok(tex), Ok(fbo)) = (gl.create_texture(), gl.create_framebuffer()) else { return };
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            let id = frame.register_native_glow_texture(tex);
            self.target = Some(Target { fbo, tex, size: [0, 0], id, small: None });
        }
    }

    /// Draws the frame due into the texture, `size` pixels big; the texture to show it with.
    pub fn render(&mut self, gl: &glow::Context, size: [i32; 2]) -> Option<egui::TextureId> {
        let size = [size[0].clamp(16, 8192), size[1].clamp(16, 8192)];
        let fill = self.get_f64("video-params/aspect").is_some_and(|a| fills(a, size));
        if std::mem::replace(&mut self.filled, fill) != fill {
            self.set("panscan", if fill { "1" } else { "0" });
        }
        // SAFETY: the window's GL context is current during `App::ui`; the default framebuffer is
        // bound again after mpv draws (egui sets the rest of its state before it paints).
        unsafe {
            let t = self.target.as_mut()?;
            let resized = t.size != size;
            if resized {
                gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size[0], size[1], 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(t.tex), 0);
                t.size = size;
            }
            let due = (self.api.render_context_update)(self.render) & RENDER_UPDATE_FRAME != 0;
            if due || resized {
                let mut fbo = Fbo { fbo: t.fbo.0.get() as c_int, w: size[0], h: size[1], internal_format: 0 };
                let (mut flip, mut block): (c_int, c_int) = (0, 0);
                let mut params = [
                    RenderParam { kind: RENDER_OPENGL_FBO, data: &mut fbo as *mut Fbo as *mut c_void },
                    RenderParam { kind: RENDER_FLIP_Y, data: &mut flip as *mut c_int as *mut c_void },
                    // Never hold the UI thread waiting for a frame's time.
                    RenderParam { kind: RENDER_BLOCK_FOR_TARGET_TIME, data: &mut block as *mut c_int as *mut c_void },
                    RenderParam { kind: 0, data: null_mut() },
                ];
                (self.api.render_context_render)(self.render, params.as_mut_ptr());
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            }
            Some(t.id)
        }
    }

    /// The picture last drawn, as 16x9 pixels. It is shrunk into a small texture of its own: mipmaps on
    /// the one mpv draws into would be left at the old size when it is resized (#11).
    pub fn colours(&mut self, gl: &glow::Context) -> Option<egui::ColorImage> {
        const LEVEL: i32 = 3;
        const W: i32 = 16 << LEVEL;
        const H: i32 = 9 << LEVEL;
        let t = self.target.as_mut().filter(|t| t.size != [0, 0])?;
        // Older ones have no blit.
        if gl.version().major < 3 {
            return None;
        }
        let mut px = [0u8; 16 * 9 * 4];
        // SAFETY: as in `render`; `px` holds the whole level that is read.
        unsafe {
            let (tex, fbo) = match t.small {
                Some(small) => small,
                None => {
                    let (tex, fbo) = (gl.create_texture().ok()?, gl.create_framebuffer().ok()?);
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, LEVEL);
                    for level in 0..=LEVEL {
                        gl.tex_image_2d(glow::TEXTURE_2D, level, glow::RGBA8 as i32, W >> level, H >> level, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                    }
                    *t.small.insert((tex, fbo))
                }
            };
            let level = |at| gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), at);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            level(0);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.fbo));
            // egui leaves its clip on, and a blit obeys it.
            gl.disable(glow::SCISSOR_TEST);
            gl.blit_framebuffer(0, 0, t.size[0], t.size[1], 0, 0, W, H, glow::COLOR_BUFFER_BIT, glow::LINEAR);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            level(LEVEL);
            let whole = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            if whole {
                gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
                gl.read_pixels(0, 0, 16, 9, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px)));
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            whole.then(|| egui::ColorImage::from_rgb([16, 9], &px.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>()))
        }
    }

    /// Frees mpv's GL side; call while the GL context is current (`App::on_exit`).
    pub fn destroy(&mut self, gl: Option<&glow::Context>) {
        // SAFETY: the render context goes before the handle, as render.h requires.
        unsafe {
            if !self.render.is_null() {
                (self.api.render_context_free)(self.render);
                self.render = null_mut();
            }
            if let (Some(gl), Some(t)) = (gl, self.target.take()) {
                gl.delete_framebuffer(t.fbo);
                gl.delete_texture(t.tex);
                if let Some((tex, fbo)) = t.small {
                    gl.delete_framebuffer(fbo);
                    gl.delete_texture(tex);
                }
            }
            if !self.mpv.is_null() {
                (self.api.terminate_destroy)(self.mpv);
                self.mpv = null_mut();
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.destroy(None);
    }
}

/// Runs the file `from` through the filters `af` into the WAV `to`, as fast as it goes, unheard.
#[cfg(test)]
pub fn process(af: &str, from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    run(&[("vo", "null"), ("ao", "pcm"), ("ao-pcm-file", &to.to_string_lossy()), ("audio-format", "float"), ("af", af)], from)
}

/// Makes the MP3 `to` of the sound in `from`, of `kbps` kilobits a second, with `title` in it.
pub fn to_mp3(title: &str, kbps: u32, from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    let title = format!("title=%{}%{title}", title.len());
    run(&[("o", &to.to_string_lossy()), ("of", "mp3"), ("oac", "libmp3lame"), ("oacopts", &format!("b={kbps}k")), ("vid", "no"), ("ocopy-metadata", "no"), ("oset-metadata", &title)], from)?;
    // Without the encoder there is no word of it, and no sound.
    if std::fs::metadata(to).is_ok_and(|m| m.len() > 1000) { Ok(()) } else { Err("the MP3 couldn't be made".into()) }
}

/// Plays `from` to its end in a player of its own, set up with `options`.
fn run(options: &[(&str, &str)], from: &std::path::Path) -> Result<(), String> {
    let api = api()?;
    // SAFETY: as in `Player::new`: options, then initialize, then commands, on a handle of its own.
    unsafe {
        let mpv = (api.create)();
        for (k, v) in options.iter().chain(&[("idle", "yes")]) {
            if (api.set_option_string)(mpv, cstr(k).as_ptr(), cstr(v).as_ptr()) < 0 {
                (api.terminate_destroy)(mpv);
                return Err(format!("{k}={v}"));
            }
        }
        let code = (api.initialize)(mpv);
        if code < 0 {
            (api.terminate_destroy)(mpv);
            return Err(error(api, code));
        }
        let (load, file) = (cstr("loadfile"), cstr(&from.to_string_lossy()));
        (api.command)(mpv, [load.as_ptr(), file.as_ptr(), null()].as_mut_ptr());
        loop {
            let e = &*(api.wait_event)(mpv, -1.0);
            if e.id == EVENT_END_FILE || e.id == EVENT_SHUTDOWN {
                let ok = e.id == EVENT_END_FILE && (*(e.data as *const EndFile)).reason == END_FILE_EOF;
                (api.terminate_destroy)(mpv);
                return if ok { Ok(()) } else { Err("it didn't play".into()) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// Without it mpv says "not supported", and no video plays. Linux has it only with a graphics driver.
    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn mpv_finds_opengl() {
        // SAFETY: a name that ends in NUL; what is found isn't called.
        let has = |name: &std::ffi::CStr| !unsafe { super::gl_proc(std::ptr::null_mut(), name.as_ptr()) }.is_null();
        assert!(has(c"glGetString") && has(c"glDrawArrays"));
        assert!(cfg!(windows) || has(c"glGenFramebuffers") && has(c"glGetStringi"));
        assert!(!has(c"glNoSuchThing"));
    }

    #[test]
    fn only_a_picture_of_the_same_shape_fills() {
        let (tall, wide) = (9.0 / 16.0, 16.0 / 9.0);
        assert!(super::fills(tall, [442, 785]) && super::fills(wide, [1279, 720]));
        assert!(!super::fills(wide, [442, 785]) && !super::fills(4.0 / 3.0, [1280, 720]));
    }

    #[test]
    fn a_video_cut_off_is_told_from_one_that_ended() {
        let cut = super::cut;
        assert_eq!(cut(None, 145.0, 213.0, true), Some(145.0));
        assert_eq!(cut(None, 212.0, 213.0, true), None);
        assert_eq!(cut(None, 145.0, 213.0, false), None);
        // Asked to go on from 150 s: at 3 s it began again, at 143 s that is the keyframe.
        assert_eq!(cut(Some(150.0), 3.0, 213.0, false), Some(150.0));
        assert_eq!(cut(Some(150.0), 143.0, 213.0, false), None);
    }
}
