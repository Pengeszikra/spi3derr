// macOS: Cocoa through the Objective-C runtime (objc_msgSend, no crate), an NSOpenGLView with an OpenGL 3.2+ core context
// (4.1 on Apple silicon, through Metal). The events are taken from the queue each frame (nextEventMatchingMask), so nothing is
// subclassed: the keys never reach the window (no beep), the rest (the title bar, the menu, resizing) goes on to Cocoa.
use super::dl::Lib;
use super::{fold, Ev, Mods, Window};
use crate::term::Key;
use std::ffi::{c_char, c_void, CStr, CString};

type Id = *mut c_void;
type Sel = *const c_void;
const NIL: Id = std::ptr::null_mut();

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Size {
    w: f64,
    h: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Rect {
    o: Point,
    s: Size,
}

#[cfg_attr(target_os = "macos", link(name = "objc"))]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
}

fn class(name: &str) -> Id {
    let c = CString::new(name).unwrap();
    unsafe { objc_getClass(c.as_ptr()) }
}
fn sel(name: &str) -> Sel {
    let c = CString::new(name).unwrap();
    unsafe { sel_registerName(c.as_ptr()) }
}

// objc_msgSend called with the exact type of each message (arm64 has no varargs here)
unsafe fn m0<R>(o: Id, s: &str) -> R {
    let f: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    f(o, sel(s))
}
unsafe fn m1<A, R>(o: Id, s: &str, a: A) -> R {
    let f: unsafe extern "C" fn(Id, Sel, A) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    f(o, sel(s), a)
}
unsafe fn m2<A, B, R>(o: Id, s: &str, a: A, b: B) -> R {
    let f: unsafe extern "C" fn(Id, Sel, A, B) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    f(o, sel(s), a, b)
}
unsafe fn m3<A, B, C, R>(o: Id, s: &str, a: A, b: B, c: C) -> R {
    let f: unsafe extern "C" fn(Id, Sel, A, B, C) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    f(o, sel(s), a, b, c)
}
unsafe fn m4<A, B, C, D, R>(o: Id, s: &str, a: A, b: B, c: C, d: D) -> R {
    let f: unsafe extern "C" fn(Id, Sel, A, B, C, D) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    f(o, sel(s), a, b, c, d)
}
/// A message that answers an NSRect (32 bytes: on x86_64 through objc_msgSend_stret, on arm64 the plain one).
unsafe fn rect0(o: Id, s: &str) -> Rect {
    #[cfg(target_arch = "x86_64")]
    {
        let f: unsafe extern "C" fn(Id, Sel) -> Rect = std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
        f(o, sel(s))
    }
    #[cfg(not(target_arch = "x86_64"))]
    m0(o, s)
}
unsafe fn rect1(o: Id, s: &str, r: Rect) -> Rect {
    #[cfg(target_arch = "x86_64")]
    {
        let f: unsafe extern "C" fn(Id, Sel, Rect) -> Rect = std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
        f(o, sel(s), r)
    }
    #[cfg(not(target_arch = "x86_64"))]
    m1(o, s, r)
}

fn nsstring(s: &str) -> Id {
    unsafe {
        let o: Id = m0(class("NSString"), "alloc");
        m3(o, "initWithBytes:length:encoding:", s.as_ptr() as *const c_void, s.len() as u64, 4u64)
    }
}
fn rust_string(s: Id) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe {
        let p: *const c_char = m0(s, "UTF8String");
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

pub struct MacWindow {
    app: Id,
    window: Id,
    view: Id,
    ctx: Id,
    gl: Lib,
    /// NSDefaultRunLoopMode
    mode: Id,
    /// (its classes stay while the window does)
    _appkit: Lib,
    size: (usize, usize),
    points: (f64, f64),
    scale: f64,
    mods: Mods,
}

impl MacWindow {
    pub fn new(title: &str, w: usize, h: usize) -> Result<MacWindow, String> {
        // the frameworks are opened here, not linked: the terminal program and the MCP server start without them
        let appkit = Lib::open(&["/System/Library/Frameworks/AppKit.framework/AppKit"]).ok_or("no AppKit framework")?;
        let foundation = Lib::open(&["/System/Library/Frameworks/Foundation.framework/Foundation"]).ok_or("no Foundation framework")?;
        let gl = Lib::open(&["/System/Library/Frameworks/OpenGL.framework/OpenGL"]).ok_or("no OpenGL framework")?;
        let mode = foundation.sym("NSDefaultRunLoopMode") as *const Id;
        if mode.is_null() {
            return Err("no NSDefaultRunLoopMode".into());
        }
        unsafe {
            let mode = *mode;
            let app: Id = m0(class("NSApplication"), "sharedApplication");
            let _: u8 = m1(app, "setActivationPolicy:", 0i64); // regular: a Dock icon, a menu bar
            // the menu: spi3derr → Quit (⌘Q)
            let bar: Id = m0(class("NSMenu"), "new");
            let item: Id = m0(class("NSMenuItem"), "new");
            let _: () = m1(bar, "addItem:", item);
            let _: () = m1(app, "setMainMenu:", bar);
            let menu: Id = m0(class("NSMenu"), "new");
            let quit: Id = m0(class("NSMenuItem"), "alloc");
            let quit: Id = m3(quit, "initWithTitle:action:keyEquivalent:", nsstring("Quit spi3derr"), sel("terminate:"), nsstring("q"));
            let _: () = m1(menu, "addItem:", quit);
            let _: () = m1(item, "setSubmenu:", menu);

            let frame = Rect { o: Point { x: 0.0, y: 0.0 }, s: Size { w: w as f64, h: h as f64 } };
            let window: Id = m0(class("NSWindow"), "alloc");
            // titled | closable | miniaturizable | resizable, buffered
            let window: Id = m4(window, "initWithContentRect:styleMask:backing:defer:", frame, 15u64, 2u64, 0u8);
            if window.is_null() {
                return Err("no NSWindow".into());
            }
            let _: () = m1(window, "setReleasedWhenClosed:", 0u8);
            let _: () = m1(window, "setTitle:", nsstring(title));
            let _: () = m1(window, "setAcceptsMouseMovedEvents:", 1u8);
            let _: () = m0(window, "center");

            // NSOpenGLPFAOpenGLProfile 3.2 core, colour 24, alpha 8, depth 24, double buffered, accelerated, 4× multisampled
            // (as the browser's canvas; without it if refused)
            let attrs: [u32; 17] = [99, 0x3200, 8, 24, 11, 8, 12, 24, 5, 73, 59, 55, 1, 56, 4, 0, 0];
            let plain: [u32; 12] = [99, 0x3200, 8, 24, 11, 8, 12, 24, 5, 73, 0, 0];
            let pf: Id = m0(class("NSOpenGLPixelFormat"), "alloc");
            let mut pf: Id = m1(pf, "initWithAttributes:", attrs.as_ptr());
            if pf.is_null() {
                let p2: Id = m0(class("NSOpenGLPixelFormat"), "alloc");
                pf = m1(p2, "initWithAttributes:", plain.as_ptr());
            }
            if pf.is_null() {
                return Err("no OpenGL 3.2 core pixel format".into());
            }
            let view: Id = m0(class("NSOpenGLView"), "alloc");
            let view: Id = m2(view, "initWithFrame:pixelFormat:", frame, pf);
            let _: () = m1(view, "setWantsBestResolutionOpenGLSurface:", 1u8);
            let _: () = m1(window, "setContentView:", view);
            let ctx: Id = m0(view, "openGLContext");
            if ctx.is_null() {
                return Err("no OpenGL context".into());
            }
            let _: () = m0(ctx, "makeCurrentContext");
            let one: i32 = 1;
            let _: () = m2(ctx, "setValues:forParameter:", &one as *const i32, 222i64); // swap interval: vsync

            let _: () = m1(window, "makeKeyAndOrderFront:", NIL);
            let _: () = m1(ctx, "setView:", view); // (the context draws into the view from the first frame, before any drawRect)
            let _: () = m0(app, "finishLaunching");
            let _: () = m1(app, "activateIgnoringOtherApps:", 1u8);
            let mut me = MacWindow { app, window, view, ctx, gl, mode, _appkit: appkit, size: (w, h), points: (w as f64, h as f64), scale: 1.0, mods: Mods::default() };
            me.measure();
            Ok(me)
        }
    }

    fn measure(&mut self) {
        unsafe {
            let b = rect0(self.view, "bounds");
            let px = rect1(self.view, "convertRectToBacking:", b);
            let size = (px.s.w.round().max(1.0) as usize, px.s.h.round().max(1.0) as usize);
            self.points = (b.s.w, b.s.h);
            self.scale = if b.s.w > 0.0 { px.s.w / b.s.w } else { 1.0 };
            if size != self.size {
                self.size = size;
                let _: () = m0(self.ctx, "update");
            }
        }
    }

    fn key_of(&mut self, ev: Id) -> Option<Key> {
        unsafe {
            let code: u16 = m0(ev, "keyCode");
            let flags: u64 = m0(ev, "modifierFlags");
            let m = Mods { shift: flags & (1 << 17) != 0, ctrl: flags & (1 << 18) != 0 || flags & (1 << 20) != 0, alt: flags & (1 << 19) != 0 };
            self.mods = m;
            let named = match code {
                123 => Some(Key::Left),
                124 => Some(Key::Right),
                125 => Some(Key::Down),
                126 => Some(Key::Up),
                116 => Some(Key::PageUp),
                121 => Some(Key::PageDown),
                115 => Some(Key::Home),
                119 => Some(Key::End),
                36 | 76 => Some(Key::Enter),
                53 => Some(Key::Esc),
                51 => Some(Key::Backspace),
                117 => Some(Key::Delete),
                48 => Some(Key::Tab),
                _ => None,
            };
            if let Some(k) = named {
                return Some(fold(k, Mods { ctrl: false, ..m }));
            }
            // ⌘ / Ctrl + a letter: Ctrl(letter); Alt: the letter itself (Alt on a Mac types other characters: those come as text)
            if m.ctrl {
                let c = rust_string(m0(ev, "charactersIgnoringModifiers")).chars().next()?;
                return Some(fold(Key::Char(c), m));
            }
            let c = rust_string(m0(ev, "characters")).chars().next()?;
            if (c as u32) < 0x20 || (0xF700..0xF900).contains(&(c as u32)) {
                return None; // (function keys: private use area)
            }
            Some(Key::Char(c))
        }
    }
}

impl Window for MacWindow {
    fn poll(&mut self) -> Vec<Ev> {
        let mut out = vec![];
        unsafe {
            let pool: Id = m0(class("NSAutoreleasePool"), "new");
            let past: Id = m0(class("NSDate"), "distantPast");
            loop {
                let ev: Id = m4(self.app, "nextEventMatchingMask:untilDate:inMode:dequeue:", u64::MAX, past, self.mode, 1u8);
                if ev.is_null() {
                    break;
                }
                let ty: u64 = m0(ev, "type");
                let mine = {
                    let w: Id = m0(ev, "window");
                    w == self.window
                };
                let flags: u64 = m0(ev, "modifierFlags");
                let mut forward = true;
                match ty {
                    10 | 11 => {
                        // ⌘Q, ⌘W, ⌘H… are the menu's: on to Cocoa
                        let cmd = flags & (1 << 20) != 0;
                        let ch = rust_string(m0(ev, "charactersIgnoringModifiers"));
                        if cmd && matches!(ch.as_str(), "q" | "w" | "h" | "m") {
                            if ch == "w" && ty == 10 {
                                out.push(Ev::Close);
                            }
                        } else {
                            forward = false;
                            if let Some(k) = self.key_of(ev) {
                                out.push(Ev::Key { key: k, down: ty == 10 });
                            }
                        }
                    }
                    12 => {
                        self.mods = Mods { shift: flags & (1 << 17) != 0, ctrl: flags & (1 << 18) != 0 || flags & (1 << 20) != 0, alt: flags & (1 << 19) != 0 };
                    }
                    1..=7 | 25..=27 if mine => {
                        let p: Point = m0(ev, "locationInWindow");
                        // (the window's points from the bottom left → the picture's pixels from the top left)
                        out.push(Ev::Move { x: p.x * self.scale, y: (self.points.1 - p.y) * self.scale });
                        match ty {
                            1 => out.push(Ev::Button { b: 0, down: true }),
                            2 => out.push(Ev::Button { b: 0, down: false }),
                            3 => out.push(Ev::Button { b: 2, down: true }),
                            4 => out.push(Ev::Button { b: 2, down: false }),
                            25 => out.push(Ev::Button { b: 1, down: true }),
                            26 => out.push(Ev::Button { b: 1, down: false }),
                            _ => {}
                        }
                        self.mods = Mods { shift: flags & (1 << 17) != 0, ctrl: flags & (1 << 18) != 0, alt: flags & (1 << 19) != 0 };
                    }
                    22 if mine => {
                        let dy: f64 = m0(ev, "scrollingDeltaY");
                        let precise: u8 = m0(ev, "hasPreciseScrollingDeltas");
                        let dy = if precise != 0 { dy / 10.0 } else { dy };
                        if dy != 0.0 {
                            out.push(Ev::Wheel(dy));
                        }
                    }
                    _ => {}
                }
                if forward {
                    let _: () = m1(self.app, "sendEvent:", ev);
                }
            }
            let _: () = m0(self.app, "updateWindows");
            let visible: u8 = m0(self.window, "isVisible");
            let mini: u8 = m0(self.window, "isMiniaturized");
            if visible == 0 && mini == 0 {
                out.push(Ev::Close); // (the red button: the window is gone)
            }
            let _: () = m0(pool, "drain");
        }
        self.measure();
        out
    }
    fn size(&self) -> (usize, usize) {
        self.size
    }
    fn scale(&self) -> f64 {
        self.scale
    }
    fn mods(&self) -> Mods {
        self.mods
    }
    fn swap(&mut self) {
        unsafe {
            let _: () = m0(self.ctx, "flushBuffer");
        }
    }
    fn proc_address(&self, name: &str) -> *const c_void {
        self.gl.sym(name)
    }
    fn set_title(&mut self, title: &str) {
        unsafe {
            let _: () = m1(self.window, "setTitle:", nsstring(title));
        }
    }
}
