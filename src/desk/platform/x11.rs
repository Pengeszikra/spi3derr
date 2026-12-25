// Linux: Xlib and GLX, opened with dlopen (libX11.so.6, libGL.so.1: no -dev packages, no crate). An OpenGL 3.3 core context
// through glXCreateContextAttribsARB; the keys through XLookupString, auto-repeat without the fake releases (Xkb).
use super::dl::Lib;
use super::{fold, Ev, Mods, Window};
use crate::term::Key;
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString};

type Display = c_void;
type XWin = c_ulong;

macro_rules! syms {
    ($s:ident from $lib:expr; $($name:ident: fn($($a:ty),*) -> $r:ty;)*) => {
        #[allow(non_snake_case)]
        struct $s { $($name: unsafe extern "C" fn($($a),*) -> $r,)* }
        impl $s {
            fn load(l: &Lib) -> Result<$s, String> {
                Ok($s { $($name: {
                    let p = l.sym(stringify!($name));
                    if p.is_null() { return Err(format!("no {}", stringify!($name))); }
                    unsafe { std::mem::transmute::<*const c_void, unsafe extern "C" fn($($a),*) -> $r>(p) }
                },)* })
            }
        }
    };
}

syms! { X from x;
    XOpenDisplay: fn(*const c_char) -> *mut Display;
    XDefaultScreen: fn(*mut Display) -> c_int;
    XRootWindow: fn(*mut Display, c_int) -> XWin;
    XCreateColormap: fn(*mut Display, XWin, *mut c_void, c_int) -> c_ulong;
    XCreateWindow: fn(*mut Display, XWin, c_int, c_int, c_uint, c_uint, c_uint, c_int, c_uint, *mut c_void, c_ulong, *mut c_ulong) -> XWin;
    XMapWindow: fn(*mut Display, XWin) -> c_int;
    XStoreName: fn(*mut Display, XWin, *const c_char) -> c_int;
    XInternAtom: fn(*mut Display, *const c_char, c_int) -> c_ulong;
    XSetWMProtocols: fn(*mut Display, XWin, *mut c_ulong, c_int) -> c_int;
    XPending: fn(*mut Display) -> c_int;
    XNextEvent: fn(*mut Display, *mut c_long) -> c_int;
    XLookupString: fn(*mut c_long, *mut c_char, c_int, *mut c_ulong, *mut c_void) -> c_int;
    XkbSetDetectableAutoRepeat: fn(*mut Display, c_int, *mut c_int) -> c_int;
    XFlush: fn(*mut Display) -> c_int;
    XFree: fn(*mut c_void) -> c_int;
}

syms! { G from gl;
    glXChooseFBConfig: fn(*mut Display, c_int, *const c_int, *mut c_int) -> *mut *mut c_void;
    glXGetVisualFromFBConfig: fn(*mut Display, *mut c_void) -> *mut c_void;
    glXGetProcAddressARB: fn(*const u8) -> *const c_void;
    glXMakeCurrent: fn(*mut Display, XWin, *mut c_void) -> c_int;
    glXSwapBuffers: fn(*mut Display, XWin) -> c_int;
}

type CreateContext = unsafe extern "C" fn(*mut Display, *mut c_void, *mut c_void, c_int, *const c_int) -> *mut c_void;
type SwapInterval = unsafe extern "C" fn(*mut Display, XWin, c_int);

pub struct XWindow {
    x: X,
    g: G,
    _libs: (Lib, Lib),
    dpy: *mut Display,
    win: XWin,
    wm_delete: c_ulong,
    size: (usize, usize),
    mods: Mods,
}

impl XWindow {
    pub fn new(title: &str, w: usize, h: usize) -> Result<XWindow, String> {
        let xl = Lib::open(&["libX11.so.6", "libX11.so"]).ok_or("no libX11")?;
        let gl = Lib::open(&["libGL.so.1", "libGL.so"]).ok_or("no libGL")?;
        let x = X::load(&xl)?;
        let g = G::load(&gl)?;
        unsafe {
            let dpy = (x.XOpenDisplay)(std::ptr::null());
            if dpy.is_null() {
                return Err("no X display (DISPLAY)".into());
            }
            let screen = (x.XDefaultScreen)(dpy);
            let root = (x.XRootWindow)(dpy, screen);
            // GLX_X_RENDERABLE, GLX_DRAWABLE_TYPE window, GLX_RENDER_TYPE rgba, GLX_X_VISUAL_TYPE truecolor, 8 8 8 8, depth 24,
            // double buffered
            // (+ 4× multisampling, as the browser's canvas has; without it if there is none)
            let attrs: [c_int; 27] = [0x8012, 1, 0x8010, 1, 0x8011, 1, 0x22, 0x8002, 8, 8, 9, 8, 10, 8, 11, 8, 12, 24, 5, 1, 100000, 1, 100001, 4, 0, 0, 0];
            let mut n = 0;
            let mut cfgs = (g.glXChooseFBConfig)(dpy, screen, attrs.as_ptr(), &mut n);
            if cfgs.is_null() || n == 0 {
                let plain: [c_int; 21] = [0x8012, 1, 0x8010, 1, 0x8011, 1, 0x22, 0x8002, 8, 8, 9, 8, 10, 8, 11, 8, 12, 24, 5, 1, 0];
                cfgs = (g.glXChooseFBConfig)(dpy, screen, plain.as_ptr(), &mut n);
            }
            if cfgs.is_null() || n == 0 {
                return Err("no GLX frame buffer config".into());
            }
            let cfg = *cfgs;
            (x.XFree)(cfgs as *mut c_void);
            let vi = (g.glXGetVisualFromFBConfig)(dpy, cfg);
            if vi.is_null() {
                return Err("no visual".into());
            }
            let visual = *(vi as *mut *mut c_void);
            let depth = *((vi as *mut u8).add(20) as *mut c_int);
            let cmap = (x.XCreateColormap)(dpy, root, visual, 0);
            let mut swa = [0 as c_ulong; 14];
            swa[3] = 0; // border_pixel
            swa[9] = (1 | 2 | 4 | 8 | 1 << 6 | 1 << 15 | 1 << 17 | 1 << 21) as c_ulong; // keys, buttons, motion, expose, structure, focus
            swa[12] = cmap;
            let win = (x.XCreateWindow)(dpy, root, 0, 0, w as c_uint, h as c_uint, 0, depth, 1, visual, (1 << 3) | (1 << 11) | (1 << 13), swa.as_mut_ptr());
            (x.XFree)(vi);
            let t = CString::new(title).unwrap();
            (x.XStoreName)(dpy, win, t.as_ptr());
            let del = CString::new("WM_DELETE_WINDOW").unwrap();
            let mut wm_delete = (x.XInternAtom)(dpy, del.as_ptr(), 0);
            (x.XSetWMProtocols)(dpy, win, &mut wm_delete, 1);
            (x.XMapWindow)(dpy, win);
            (x.XkbSetDetectableAutoRepeat)(dpy, 1, std::ptr::null_mut());
            let cc = (g.glXGetProcAddressARB)(c"glXCreateContextAttribsARB".as_ptr() as *const u8);
            if cc.is_null() {
                return Err("no glXCreateContextAttribsARB".into());
            }
            let cc: CreateContext = std::mem::transmute(cc);
            // GLX_CONTEXT_MAJOR 3, MINOR 3, PROFILE_MASK core
            let ca: [c_int; 7] = [0x2091, 3, 0x2092, 3, 0x9126, 1, 0];
            let ctx = cc(dpy, cfg, std::ptr::null_mut(), 1, ca.as_ptr());
            if ctx.is_null() {
                return Err("no OpenGL 3.3 core context".into());
            }
            (g.glXMakeCurrent)(dpy, win, ctx);
            let si = (g.glXGetProcAddressARB)(c"glXSwapIntervalEXT".as_ptr() as *const u8);
            if !si.is_null() {
                let si: SwapInterval = std::mem::transmute(si);
                si(dpy, win, 1);
            }
            (x.XFlush)(dpy);
            Ok(XWindow { x, g, _libs: (xl, gl), dpy, win, wm_delete, size: (w, h), mods: Mods::default() })
        }
    }

    fn key(&mut self, ev: &mut [c_long; 24], down: bool) -> Option<Key> {
        let mut buf = [0 as c_char; 16];
        let mut ks: c_ulong = 0;
        let n = unsafe { (self.x.XLookupString)(ev.as_mut_ptr(), buf.as_mut_ptr(), 16, &mut ks, std::ptr::null_mut()) };
        let state = unsafe { *((ev.as_ptr() as *const u8).add(80) as *const c_uint) };
        let m = Mods { shift: state & 1 != 0, ctrl: state & 4 != 0, alt: state & 8 != 0 };
        let named = match ks {
            0xff51 => Some(Key::Left),
            0xff52 => Some(Key::Up),
            0xff53 => Some(Key::Right),
            0xff54 => Some(Key::Down),
            0xff55 => Some(Key::PageUp),
            0xff56 => Some(Key::PageDown),
            0xff50 => Some(Key::Home),
            0xff57 => Some(Key::End),
            0xff0d | 0xff8d => Some(Key::Enter),
            0xff1b => Some(Key::Esc),
            0xff08 => Some(Key::Backspace),
            0xffff => Some(Key::Delete),
            0xff09 => Some(Key::Tab),
            0xfe20 => Some(Key::BackTab),
            _ => None,
        };
        let k = if let Some(k) = named {
            k
        } else if m.ctrl && (0x61..=0x7a).contains(&ks) {
            Key::Ctrl(ks as u8 as char)
        } else {
            // (ő ű of a Hungarian keyboard are Latin-2 keysyms: ű switches the gizmo)
            let c = if let Some(c) = match ks {
                0x1fb => Some('ű'),
                0x1db => Some('Ű'),
                0x1f5 => Some('ő'),
                0x1d5 => Some('Ő'),
                _ => None,
            } {
                Some(c)
            } else if (0x20..0x100).contains(&ks) {
                char::from_u32(ks as u32)
            } else if ks & 0xff00_0000 == 0x0100_0000 {
                char::from_u32((ks & 0xff_ffff) as u32)
            } else if n > 0 {
                let b: Vec<u8> = buf[..n as usize].iter().map(|c| *c as u8).collect();
                String::from_utf8_lossy(&b).chars().next()
            } else {
                None
            }?;
            Key::Char(c)
        };
        if down {
            self.mods = m;
        }
        Some(if matches!(k, Key::Ctrl(_)) { k } else { fold(k, Mods { ctrl: false, ..m }) })
    }
}

impl Window for XWindow {
    fn poll(&mut self) -> Vec<Ev> {
        let mut out = vec![];
        unsafe {
            while (self.x.XPending)(self.dpy) > 0 {
                let mut ev = [0 as c_long; 24];
                (self.x.XNextEvent)(self.dpy, ev.as_mut_ptr());
                let ty = ev[0] as c_int;
                let b = ev.as_ptr() as *const u8;
                let int_at = |o: usize| *(b.add(o) as *const c_int);
                match ty {
                    2 | 3 => {
                        if let Some(k) = self.key(&mut ev, ty == 2) {
                            out.push(Ev::Key { key: k, down: ty == 2 });
                        }
                    }
                    4 | 5 => {
                        let state = int_at(80) as u32;
                        self.mods = Mods { shift: state & 1 != 0, ctrl: state & 4 != 0, alt: state & 8 != 0 };
                        match int_at(84) {
                            4 if ty == 4 => out.push(Ev::Wheel(1.0)),
                            5 if ty == 4 => out.push(Ev::Wheel(-1.0)),
                            1 => out.push(Ev::Button { b: 0, down: ty == 4 }),
                            2 => out.push(Ev::Button { b: 1, down: ty == 4 }),
                            3 => out.push(Ev::Button { b: 2, down: ty == 4 }),
                            _ => {}
                        }
                    }
                    6 => out.push(Ev::Move { x: int_at(64) as f64, y: int_at(68) as f64 }),
                    22 => {
                        let (w, h) = (int_at(56).max(1) as usize, int_at(60).max(1) as usize);
                        self.size = (w, h);
                    }
                    33 => {
                        if ev[7] as c_ulong == self.wm_delete {
                            out.push(Ev::Close);
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }
    fn size(&self) -> (usize, usize) {
        self.size
    }
    fn scale(&self) -> f64 {
        std::env::var("SPI3DESKER_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0)
    }
    fn mods(&self) -> Mods {
        self.mods
    }
    fn swap(&mut self) {
        unsafe { (self.g.glXSwapBuffers)(self.dpy, self.win) };
    }
    fn proc_address(&self, name: &str) -> *const c_void {
        let c = CString::new(name).unwrap();
        unsafe { (self.g.glXGetProcAddressARB)(c.as_ptr() as *const u8) }
    }
    fn set_title(&mut self, title: &str) {
        let t = CString::new(title).unwrap_or_default();
        unsafe {
            (self.x.XStoreName)(self.dpy, self.win, t.as_ptr());
        }
    }
}
