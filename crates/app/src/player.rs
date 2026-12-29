use anyhow::{Context as _, Result, bail};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::RenderImage;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

type Handle = *mut c_void;

#[repr(C)]
struct Param {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct RawEvent {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *mut c_void,
}

const EVENT_SHUTDOWN: c_int = 1;
const EVENT_PLAYBACK_RESTART: c_int = 21;
const FORMAT_FLAG: c_int = 3;
const FORMAT_DOUBLE: c_int = 5;
const UPDATE_FRAME: u64 = 1;

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* _lib: libloading::Library }
        impl Api {
            fn load(path: &Path) -> Result<Self> {
                unsafe {
                    let lib = libloading::Library::new(path)
                        .with_context(|| format!("could not load {}", path.display()))?;
                    Ok(Self { $($name: *lib.get(concat!("mpv_", stringify!($name)).as_bytes())?,)* _lib: lib })
                }
            }
        }
    };
}

api! {
    create: fn() -> Handle;
    initialize: fn(Handle) -> c_int;
    terminate_destroy: fn(Handle);
    set_option_string: fn(Handle, *const c_char, *const c_char) -> c_int;
    command_async: fn(Handle, u64, *const *const c_char) -> c_int;
    get_property: fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
    set_property_async: fn(Handle, u64, *const c_char, c_int, *mut c_void) -> c_int;
    wait_event: fn(Handle, f64) -> *mut RawEvent;
    wakeup: fn(Handle);
    render_context_create: fn(*mut Handle, Handle, *mut Param) -> c_int;
    render_context_set_update_callback: fn(Handle, unsafe extern "C" fn(*mut c_void), *mut c_void);
    render_context_update: fn(Handle) -> u64;
    render_context_render: fn(Handle, *mut Param) -> c_int;
    render_context_free: fn(Handle);
}

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<RenderImage>>>,
    size: Mutex<(u32, u32)>,
    wake: Mutex<bool>,
    waker: Condvar,
    stop: AtomicBool,
}

impl Shared {
    fn wake(&self) {
        *self.wake.lock().unwrap() = true;
        self.waker.notify_one();
    }
}

#[derive(Clone, Copy)]
struct Ptr(Handle);
unsafe impl Send for Ptr {}
unsafe impl Sync for Ptr {}

pub struct Player {
    api: Arc<Api>,
    mpv: Ptr,
    shared: Arc<Shared>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Player {
    pub fn new(dll: &Path) -> Result<(Self, UnboundedReceiver<()>)> {
        let api = Arc::new(Api::load(dll)?);
        let shared = Arc::new(Shared { size: Mutex::new((1280, 720)), ..Default::default() });
        let mpv = unsafe {
            let h = (api.create)();
            if h.is_null() {
                bail!("mpv did not start");
            }
            for (k, v) in [
                (c"vo", c"libmpv"),
                (c"hwdec", c"auto-copy"),
                (c"keep-open", c"always"),
                (c"pause", c"yes"),
                (c"osd-level", c"0"),
                (c"config", c"no"),
                (c"load-scripts", c"no"),
                (c"ytdl", c"no"),
                (c"sub-auto", c"no"),
            ] {
                (api.set_option_string)(h, k.as_ptr(), v.as_ptr());
            }
            if (api.initialize)(h) < 0 {
                bail!("mpv did not initialise");
            }
            Ptr(h)
        };
        let (tx, rx) = unbounded();
        let render = {
            let (api, shared, tx) = (api.clone(), shared.clone(), tx.clone());
            std::thread::Builder::new().name("video".into()).spawn(move || render_loop(api, mpv, shared, tx))?
        };
        let events = {
            let (api, shared) = (api.clone(), shared.clone());
            std::thread::Builder::new().name("video events".into()).spawn(move || event_loop(api, mpv, shared, tx))?
        };
        Ok((Self { api, mpv, shared, threads: vec![render, events] }, rx))
    }

    fn command(&self, args: &[&str]) {
        let c: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap_or_default()).collect();
        let mut p: Vec<*const c_char> = c.iter().map(|a| a.as_ptr()).collect();
        p.push(std::ptr::null());
        unsafe { (self.api.command_async)(self.mpv.0, 0, p.as_ptr()) };
    }

    pub fn open(&self, file: &Path, at: f64) {
        self.command(&["loadfile", &file.to_string_lossy(), "replace", "-1", &format!("start={at}")]);
    }

    pub fn seek(&self, to: f64, exact: bool) {
        self.command(&["seek", &format!("{to:.3}"), if exact { "absolute+exact" } else { "absolute+keyframes" }]);
    }

    fn set(&self, name: &str, value: &str) {
        self.command(&["set", name, value]);
    }

    pub fn speed(&self, times: f64) {
        self.set("speed", &times.to_string());
    }

    pub fn volume(&self, v: f64) {
        self.set("volume", &format!("{:.0}", v * 100.0));
    }

    pub fn repeat(&self, part: Option<(f64, f64)>) {
        let (a, b) = part.map_or(("no".into(), "no".into()), |(a, b)| (format!("{a:.3}"), format!("{b:.3}")));
        self.set("ab-loop-a", &a);
        self.set("ab-loop-b", &b);
    }

    pub fn frame_step(&self, forward: bool) {
        self.command(&[if forward { "frame-step" } else { "frame-back-step" }]);
    }

    fn flag(&self, name: &CStr, on: bool) {
        let mut v = on as c_int;
        unsafe {
            (self.api.set_property_async)(self.mpv.0, 0, name.as_ptr(), FORMAT_FLAG, (&raw mut v).cast());
        }
    }

    pub fn pause(&self, on: bool) {
        self.flag(c"pause", on);
    }

    pub fn mute(&self, on: bool) {
        self.flag(c"mute", on);
    }

    fn number(&self, name: &CStr) -> Option<f64> {
        let mut v = 0f64;
        let r = unsafe { (self.api.get_property)(self.mpv.0, name.as_ptr(), FORMAT_DOUBLE, (&raw mut v).cast()) };
        (r >= 0).then_some(v)
    }

    pub fn time(&self) -> Option<f64> {
        self.number(c"time-pos")
    }

    pub fn duration(&self) -> Option<f64> {
        self.number(c"duration")
    }

    pub fn resize(&self, w: u32, h: u32) {
        let mut s = self.shared.size.lock().unwrap();
        if *s != (w, h) && w > 0 && h > 0 {
            *s = (w, h);
            drop(s);
            self.shared.wake();
        }
    }

    pub fn frame(&self) -> Option<Arc<RenderImage>> {
        self.shared.latest.lock().unwrap().clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake();
        unsafe { (self.api.wakeup)(self.mpv.0) };
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        unsafe { (self.api.terminate_destroy)(self.mpv.0) };
    }
}

unsafe extern "C" fn on_update(shared: *mut c_void) {
    unsafe { &*(shared as *const Shared) }.wake();
}

fn render_loop(api: Arc<Api>, mpv: Ptr, shared: Arc<Shared>, tx: UnboundedSender<()>) {
    let mut ctx: Handle = std::ptr::null_mut();
    let mut params =
        [Param { kind: 1, data: c"sw".as_ptr() as *mut c_void }, Param { kind: 0, data: std::ptr::null_mut() }];
    unsafe {
        if (api.render_context_create)(&mut ctx, mpv.0, params.as_mut_ptr()) < 0 {
            eprintln!("mpv could not create a renderer");
            return;
        }
        (api.render_context_set_update_callback)(ctx, on_update, Arc::as_ptr(&shared) as *mut c_void);
    }
    let mut drawn = (0, 0);
    while !shared.stop.load(Relaxed) {
        {
            let mut w = shared.wake.lock().unwrap();
            while !*w {
                w = shared.waker.wait(w).unwrap();
            }
            *w = false;
        }
        let size = *shared.size.lock().unwrap();
        unsafe {
            if (api.render_context_update)(ctx) & UPDATE_FRAME == 0 && size == drawn {
                continue;
            }
            let (w, h) = size;
            let mut stride = w as usize * 4;
            let mut dims = [w as c_int, h as c_int];
            let mut buf = vec![0u8; stride * h as usize];
            let mut wait: c_int = 0;
            let mut p = [
                Param { kind: 17, data: dims.as_mut_ptr().cast() },
                Param { kind: 18, data: c"bgr0".as_ptr() as *mut c_void },
                Param { kind: 19, data: (&raw mut stride).cast() },
                Param { kind: 20, data: buf.as_mut_ptr().cast() },
                Param { kind: 12, data: (&raw mut wait).cast() },
                Param { kind: 0, data: std::ptr::null_mut() },
            ];
            if (api.render_context_render)(ctx, p.as_mut_ptr()) < 0 {
                continue;
            }
            drawn = size;
            for px in buf.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            let Some(img) = image::RgbaImage::from_raw(w, h, buf) else { continue };
            let img = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(img)]));
            *shared.latest.lock().unwrap() = Some(img);
        }
        let _ = tx.unbounded_send(());
    }
    unsafe { (api.render_context_free)(ctx) };
}

fn event_loop(api: Arc<Api>, mpv: Ptr, shared: Arc<Shared>, tx: UnboundedSender<()>) {
    while !shared.stop.load(Relaxed) {
        let id = unsafe { (*(api.wait_event)(mpv.0, 1.0)).id };
        match id {
            EVENT_SHUTDOWN => break,
            EVENT_PLAYBACK_RESTART => {
                let _ = tx.unbounded_send(());
            }
            _ => {}
        }
    }
}
