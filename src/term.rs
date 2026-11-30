// The terminal, with nothing but std: raw mode through `stty`, the size through ioctl (stty as the fallback), the keys
// and the mouse (SGR reports) parsed on a reader thread, and the screen written as changed runs of cells.
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Alt(char),
    Enter,
    Esc,
    Backspace,
    Delete,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    ShiftUp,
    ShiftDown,
    ShiftLeft,
    ShiftRight,
    PageUp,
    PageDown,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    Key(Key),
    /// b: the SGR button code (0 left, 2 right, +32 motion, 64/65 wheel; +4 shift, +8 alt, +16 ctrl), x / y from 1
    Mouse { b: u32, x: usize, y: usize, release: bool },
    Paste(char),
}

pub struct Raw {
    saved: Option<String>,
}

pub const MOUSE_ON: &str = "\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h";
pub const MOUSE_OFF: &str = "\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l";

impl Raw {
    /// The other screen, no cursor, the mouse reported, keys one at a time (Ctrl+C included: the program quits on it).
    pub fn enter() -> Raw {
        let saved = Command::new("stty").arg("-g").stdin(Stdio::inherit()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        let _ = Command::new("stty").args(["raw", "-echo"]).stdin(Stdio::inherit()).status();
        let mut out = std::io::stdout();
        let _ = write!(out, "\x1b[?1049h\x1b[?25l{MOUSE_ON}\x1b[?2004h\x1b[2J");
        let _ = out.flush();
        Raw { saved }
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        let mut out = std::io::stdout();
        let _ = write!(out, "\x1b[0m\x1b[?2004l{MOUSE_OFF}\x1b[?25h\x1b[?1049l");
        let _ = out.flush();
        match &self.saved {
            Some(s) => {
                let _ = Command::new("stty").arg(s).stdin(Stdio::inherit()).status();
            }
            None => {
                let _ = Command::new("stty").arg("sane").stdin(Stdio::inherit()).status();
            }
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Winsize {
    row: u16,
    col: u16,
    xpixel: u16,
    ypixel: u16,
}

#[cfg(unix)]
extern "C" {
    fn ioctl(fd: i32, request: std::ffi::c_ulong, ...) -> i32;
}

#[cfg(target_os = "linux")]
const TIOCGWINSZ: std::ffi::c_ulong = 0x5413;
#[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "ios"))]
const TIOCGWINSZ: std::ffi::c_ulong = 0x40087468;

/// (columns, rows) of the terminal.
pub fn size() -> (usize, usize) {
    #[cfg(all(unix, any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "ios")))]
    {
        let mut ws = Winsize::default();
        for fd in [1, 0, 2] {
            // SAFETY: TIOCGWINSZ writes one struct winsize into the pointer we pass, which lives on this stack frame.
            let r = unsafe { ioctl(fd, TIOCGWINSZ, &mut ws as *mut Winsize) };
            if r == 0 && ws.col > 0 && ws.row > 0 {
                return (ws.col as usize, ws.row as usize);
            }
        }
    }
    if let Ok(o) = Command::new("stty").arg("size").stdin(Stdio::inherit()).output() {
        let s = String::from_utf8_lossy(&o.stdout);
        let mut it = s.split_whitespace().filter_map(|x| x.parse::<usize>().ok());
        if let (Some(r), Some(c)) = (it.next(), it.next()) {
            return (c, r);
        }
    }
    (std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).unwrap_or(100), std::env::var("LINES").ok().and_then(|c| c.parse().ok()).unwrap_or(30))
}

/// The keys and the mouse, read on their own thread.
pub fn events() -> Receiver<Ev> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut buf = [0u8; 4096];
        let mut pending: Vec<u8> = vec![];
        let mut pasting = false;
        loop {
            let n = match stdin.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
            pending.extend_from_slice(&buf[..n]);
            let (evs, rest) = parse(&pending, &mut pasting);
            pending = rest;
            for e in evs {
                if tx.send(e).is_err() {
                    return;
                }
            }
        }
    });
    rx
}

/// Bytes -> events; what is left over (a sequence cut in two) comes back to be read with the next bytes.
pub fn parse(b: &[u8], pasting: &mut bool) -> (Vec<Ev>, Vec<u8>) {
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"\x1b[200~") {
            *pasting = true;
            i += 6;
            continue;
        }
        if b[i..].starts_with(b"\x1b[201~") {
            *pasting = false;
            i += 6;
            continue;
        }
        let c = b[i];
        if c == 0x1b {
            if i + 1 >= b.len() {
                out.push(Ev::Key(Key::Esc));
                i += 1;
                continue;
            }
            let n = b[i + 1];
            if n == b'[' || n == b'O' {
                // CSI / SS3: parameters up to a final byte
                let mut j = i + 2;
                while j < b.len() && !(0x40..=0x7e).contains(&b[j]) {
                    j += 1;
                }
                if j >= b.len() {
                    if j - i > 32 {
                        i = j; // (garbage)
                        continue;
                    }
                    return (out, b[i..].to_vec()); // (cut in two: wait for the rest)
                }
                let params = std::str::from_utf8(&b[i + 2..j]).unwrap_or("");
                let fin = b[j] as char;
                i = j + 1;
                if let Some(rest) = params.strip_prefix('<') {
                    let v: Vec<usize> = rest.split(';').filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 3 {
                        out.push(Ev::Mouse { b: v[0] as u32, x: v[1], y: v[2], release: fin == 'm' });
                    }
                    continue;
                }
                let shift = params.ends_with(";2");
                let k = match (fin, params) {
                    ('A', _) if shift => Some(Key::ShiftUp),
                    ('B', _) if shift => Some(Key::ShiftDown),
                    ('C', _) if shift => Some(Key::ShiftRight),
                    ('D', _) if shift => Some(Key::ShiftLeft),
                    ('A', _) => Some(Key::Up),
                    ('B', _) => Some(Key::Down),
                    ('C', _) => Some(Key::Right),
                    ('D', _) => Some(Key::Left),
                    ('H', _) => Some(Key::Home),
                    ('F', _) => Some(Key::End),
                    ('Z', _) => Some(Key::BackTab),
                    ('~', "1") | ('~', "7") => Some(Key::Home),
                    ('~', "4") | ('~', "8") => Some(Key::End),
                    ('~', "3") => Some(Key::Delete),
                    ('~', "5") => Some(Key::PageUp),
                    ('~', "6") => Some(Key::PageDown),
                    _ => None,
                };
                if let Some(k) = k {
                    out.push(Ev::Key(k));
                }
                continue;
            }
            // Alt + a key
            let (ch, l) = utf8_at(&b[i + 1..]);
            if l == 0 {
                return (out, b[i..].to_vec());
            }
            out.push(Ev::Key(if ch == '\x1b' { Key::Esc } else { Key::Alt(ch) }));
            i += 1 + l;
            continue;
        }
        let (ch, l) = utf8_at(&b[i..]);
        if l == 0 {
            return (out, b[i..].to_vec());
        }
        i += l;
        if *pasting {
            out.push(Ev::Paste(if ch == '\r' { '\n' } else { ch }));
            continue;
        }
        out.push(Ev::Key(match ch {
            '\r' | '\n' => Key::Enter,
            '\t' => Key::Tab,
            '\x7f' | '\x08' => Key::Backspace,
            c if (c as u32) < 0x20 => Key::Ctrl((b'a' + c as u8 - 1) as char),
            c => Key::Char(c),
        }));
    }
    (out, vec![])
}

fn utf8_at(b: &[u8]) -> (char, usize) {
    let l = match b.first() {
        None => return ('\0', 0),
        Some(c) if *c < 0x80 => 1,
        Some(c) if *c >= 0xf0 => 4,
        Some(c) if *c >= 0xe0 => 3,
        _ => 2,
    };
    if b.len() < l {
        return ('\0', 0);
    }
    match std::str::from_utf8(&b[..l]) {
        Ok(s) => (s.chars().next().unwrap_or('\u{fffd}'), l),
        Err(_) => ('\u{fffd}', 1),
    }
}

// ---- the screen: a grid of cells, written as the runs that changed since the last frame
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    pub ch: char,
    pub bold: bool,
}

impl Cell {
    pub const fn blank(bg: [u8; 3]) -> Cell {
        Cell { fg: [200, 200, 200], bg, ch: ' ', bold: false }
    }
}

#[derive(Clone)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
}

impl Grid {
    pub fn new(w: usize, h: usize, bg: [u8; 3]) -> Grid {
        Grid { w, h, cells: vec![Cell::blank(bg); w * h] }
    }
    pub fn set(&mut self, x: usize, y: usize, c: Cell) {
        if x < self.w && y < self.h {
            self.cells[y * self.w + x] = c;
        }
    }
    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.w + x]
    }
    /// text from (x, y), clipped at `max` cells; returns the cells written
    pub fn text(&mut self, x: usize, y: usize, s: &str, fg: [u8; 3], bg: [u8; 3], max: usize) -> usize {
        let mut n = 0;
        for ch in s.chars() {
            if n >= max || x + n >= self.w {
                break;
            }
            self.set(x + n, y, Cell { fg, bg, ch, bold: false });
            n += 1;
        }
        n
    }
    pub fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, bg: [u8; 3]) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                self.set(xx, yy, Cell::blank(bg));
            }
        }
    }
    /// a line of ANSI-coloured text (the markdown renderer's output) into cells, from column x
    pub fn ansi(&mut self, x: usize, y: usize, s: &str, bg: [u8; 3], max: usize) {
        let mut fg = [210, 212, 204];
        let mut cbg = bg;
        let mut bold = false;
        let mut n = 0;
        let mut it = s.chars().peekable();
        while let Some(ch) = it.next() {
            if ch == '\x1b' && it.peek() == Some(&'[') {
                it.next();
                let mut p = String::new();
                for c in it.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                    p.push(c);
                }
                let v: Vec<i64> = p.split(';').map(|x| x.parse().unwrap_or(0)).collect();
                let mut k = 0;
                while k < v.len() {
                    match v[k] {
                        0 => {
                            fg = [210, 212, 204];
                            cbg = bg;
                            bold = false;
                        }
                        1 => bold = true,
                        2 => fg = [130, 134, 128],
                        22 => bold = false,
                        39 => fg = [210, 212, 204],
                        49 => cbg = bg,
                        38 | 48 if v.get(k + 1) == Some(&2) && k + 4 < v.len() => {
                            let c = [v[k + 2] as u8, v[k + 3] as u8, v[k + 4] as u8];
                            if v[k] == 38 {
                                fg = c;
                            } else {
                                cbg = c;
                            }
                            k += 4;
                        }
                        _ => {}
                    }
                    k += 1;
                }
                continue;
            }
            if n >= max || x + n >= self.w {
                break;
            }
            self.set(x + n, y, Cell { fg, bg: cbg, ch, bold });
            n += 1;
        }
    }
}

/// The escape codes that turn `prev` into `next` on screen (all of it when the size changed).
pub fn diff(prev: Option<&Grid>, next: &Grid) -> String {
    let mut out = String::with_capacity(next.w * next.h);
    let full = prev.is_none_or(|p| p.w != next.w || p.h != next.h);
    for y in 0..next.h {
        let mut x = 0;
        while x < next.w {
            let same = |x: usize| !full && prev.unwrap().cells[y * next.w + x] == next.cells[y * next.w + x];
            if same(x) {
                x += 1;
                continue;
            }
            // a run: up to the last changed cell followed by more than 4 unchanged ones (a cursor jump costs as much)
            let mut end = x + 1;
            let mut quiet = 0;
            let mut k = x + 1;
            while k < next.w && quiet <= 4 {
                if same(k) {
                    quiet += 1;
                } else {
                    quiet = 0;
                    end = k + 1;
                }
                k += 1;
            }
            out.push_str(&format!("\x1b[{};{}H", y + 1, x + 1));
            let mut fg: Option<[u8; 3]> = None;
            let mut bg: Option<[u8; 3]> = None;
            let mut bold = false;
            for k in x..end {
                let c = next.cells[y * next.w + k];
                if c.bold != bold {
                    out.push_str(if c.bold { "\x1b[1m" } else { "\x1b[22m" });
                    bold = c.bold;
                }
                if c.ch != ' ' && fg != Some(c.fg) {
                    out.push_str(&format!("\x1b[38;2;{};{};{}m", c.fg[0], c.fg[1], c.fg[2]));
                    fg = Some(c.fg);
                }
                if bg != Some(c.bg) {
                    out.push_str(&format!("\x1b[48;2;{};{};{}m", c.bg[0], c.bg[1], c.bg[2]));
                    bg = Some(c.bg);
                }
                out.push(c.ch);
            }
            out.push_str("\x1b[0m");
            x = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_and_mouse() {
        let mut p = false;
        let (e, rest) = parse(b"a\x1b[A\x1b[<0;10;5M\x1b[<0;10;5m\r\x03\x1b[1;2C\x1b[Z\x1b", &mut p);
        assert_eq!(rest, b"");
        assert_eq!(e[0], Ev::Key(Key::Char('a')));
        assert_eq!(e[1], Ev::Key(Key::Up));
        assert_eq!(e[2], Ev::Mouse { b: 0, x: 10, y: 5, release: false });
        assert_eq!(e[3], Ev::Mouse { b: 0, x: 10, y: 5, release: true });
        assert_eq!(e[4], Ev::Key(Key::Enter));
        assert_eq!(e[5], Ev::Key(Key::Ctrl('c')));
        assert_eq!(e[6], Ev::Key(Key::ShiftRight));
        assert_eq!(e[7], Ev::Key(Key::BackTab));
        assert_eq!(e[8], Ev::Key(Key::Esc));
        let (e, rest) = parse(b"\x1b[<0;1", &mut p);
        assert!(e.is_empty() && rest == b"\x1b[<0;1");
        let (e, _) = parse("é\x1b[200~x\ry\x1b[201~".as_bytes(), &mut p);
        assert_eq!(e, vec![Ev::Key(Key::Char('é')), Ev::Paste('x'), Ev::Paste('\n'), Ev::Paste('y')]);
    }
    #[test]
    fn only_changes_are_written() {
        let a = Grid::new(10, 3, [0, 0, 0]);
        let mut b = a.clone();
        assert_eq!(diff(Some(&a), &b), "");
        b.text(2, 1, "hi", [255, 0, 0], [0, 0, 0], 10);
        let d = diff(Some(&a), &b);
        assert!(d.starts_with("\x1b[2;3H") && d.contains("hi"));
        assert!(diff(None, &b).matches('H').count() >= 3);
    }
}
