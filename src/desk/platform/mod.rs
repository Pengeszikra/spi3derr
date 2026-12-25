// The window, with nothing but std: Cocoa through the Objective-C runtime on macOS, Xlib + GLX on Linux (both opened with
// dlopen when a window is asked for, so the terminal program never loads them), each giving an OpenGL 3.3 core context and the same few events.
use crate::term::Key;
use std::ffi::c_void;

pub enum Ev {
    /// a key, already as spi3derr's keys (with Shift / Ctrl / Alt folded in); `down` false: let go
    Key { key: Key, down: bool },
    /// the pointer, in the picture's pixels from the top left
    Move { x: f64, y: f64 },
    /// 0 left, 1 middle, 2 right
    Button { b: u32, down: bool },
    /// up > 0
    Wheel(f64),
    Close,
}

#[derive(Clone, Copy, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

pub trait Window {
    fn poll(&mut self) -> Vec<Ev>;
    /// the drawable size in pixels
    fn size(&self) -> (usize, usize);
    /// pixels per point (2 on a Retina screen)
    fn scale(&self) -> f64;
    fn mods(&self) -> Mods;
    fn swap(&mut self);
    fn proc_address(&self, name: &str) -> *const c_void;
    fn set_title(&mut self, title: &str);
}

/// Shift, Ctrl and Alt on a key: the arrows and Tab get their Shift forms, Ctrl + a letter is Ctrl(letter).
pub fn fold(key: Key, m: Mods) -> Key {
    match (key, m.shift) {
        (Key::Up, true) => Key::ShiftUp,
        (Key::Down, true) => Key::ShiftDown,
        (Key::Left, true) => Key::ShiftLeft,
        (Key::Right, true) => Key::ShiftRight,
        (Key::Tab, true) => Key::BackTab,
        (Key::Char(c), _) if m.ctrl && c.is_ascii_alphabetic() => Key::Ctrl(c.to_ascii_lowercase()),
        (Key::Char(c), _) if m.alt => Key::Alt(c),
        (k, _) => k,
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", feature = "mac-check"))]
pub mod dl {
    use std::ffi::{c_char, c_int, c_void, CString};
    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    extern "C" {
        fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    pub struct Lib(*mut c_void);
    impl Lib {
        pub fn open(names: &[&str]) -> Option<Lib> {
            names.iter().find_map(|n| {
                let c = CString::new(*n).ok()?;
                let h = unsafe { dlopen(c.as_ptr(), 2 /* RTLD_NOW */) };
                (!h.is_null()).then_some(Lib(h))
            })
        }
        pub fn sym(&self, name: &str) -> *const c_void {
            let c = CString::new(name).unwrap();
            unsafe { dlsym(self.0, c.as_ptr()) as *const c_void }
        }
    }
}

#[cfg(target_os = "linux")]
mod x11;
#[cfg(any(target_os = "macos", feature = "mac-check"))]
#[allow(dead_code)]
pub mod mac;

pub fn open(title: &str, w: usize, h: usize) -> Result<Box<dyn Window>, String> {
    #[cfg(target_os = "macos")]
    return mac::MacWindow::new(title, w, h).map(|w| Box::new(w) as Box<dyn Window>);
    #[cfg(target_os = "linux")]
    return x11::XWindow::new(title, w, h).map(|w| Box::new(w) as Box<dyn Window>);
    #[allow(unreachable_code)]
    Err(format!("there is no window for this system yet ({title} {w}×{h})"))
}
