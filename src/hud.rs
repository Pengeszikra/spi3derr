// The HUD (/hud, /hud off), as Spider Paint's: flat, see-through, drawn only by its labels and rims, in an ink that shows on
// the background. Two sticks at the bottom (left: W A S D, right: R F and the turn), not keys but levels, as a game
// controller's; between them one line of keys: Esc Tab | Q V T M G | 0 Spc | U … (… shows the rarer ones, ▾ folds the keys and
// the sticks away); at the top right Zz (zen) and Enter; at the top left the modes that are on, as letters on colours; on the
// right the materials used most (a tap: P mode, a click paints then), … the material panel (mat_panel.rs) and the pipette.
// The last row says quietly what is going on. The terminal starts without it, the window (--desk) with it.
//
// Everything is placed in cells (a cell is twice as high as wide, so a ring of r cells across is r / 2 rows high); the rims
// are drawn on the overlays' layer (sharp in a window), the labels in the cells. The pointer is taken in cells too (a
// window gives the fraction), so the same code serves the terminal's mouse and a window's.
use crate::app::{App, Kind};
use crate::edit::Mode;
use crate::render::Image;
use crate::term::{Cell, Grid, Key};
use std::time::Instant;

/// A stick at its rim: this many speed levels (Spider Paint's STICK_LEVEL); within DEAD of the middle: none.
pub const STICK_LEVEL: f64 = 6.0;
pub const DEAD: f64 = 0.12;
/// The right stick's sideways: the view turns this many degrees a second at the rim.
pub const TURN_RATE: f64 = 90.0;
/// A cell's background that lets the picture through (a window draws no box under such a label).
pub const CLEAR: [u8; 3] = [1, 2, 3];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grab {
    Stick(usize),
    Press,
}

#[derive(Default, Debug)]
pub struct Hud {
    pub on: bool,
    pub grab: Option<Grab>,
    /// where each stick is held, -1 … 1 across and up
    pub stick: [[f64; 2]; 2],
    /// the line of keys shows the rarer ones too (…); the keys and the sticks are folded away (▾); so are the squares (›)
    pub open: bool,
    pub folded: bool,
    pub side: bool,
    /// P mode: a click paints; the pipette: a click takes the material; the click before (the object, when)
    pub paint: bool,
    pub pick: bool,
    pub last_paint: Option<(usize, Instant)>,
    /// the material panel's slider being dragged, and the colour as it was set there (a grey keeps its hue)
    pub slide: Option<crate::mat_panel::Row>,
    pub hsv: Option<[f64; 3]>,
    /// the materials by how much they are used, for (the edits, the objects, the materials) then
    pub used: std::cell::RefCell<((u64, usize, usize), Vec<usize>)>,
    /// the c+D key with the gizmo on is "alt": the next drag of an arrow or the dot drags a copy
    pub alt: bool,
}

/// A ring in the picture's cells: the middle and the radius across (r / 2 rows up and down).
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

impl Ring {
    pub fn has(&self, x: f64, y: f64) -> bool {
        let (dx, dy) = ((x - self.cx) / self.r, (y - self.cy) / (self.r / 2.0));
        dx * dx + dy * dy <= 1.0
    }
}

/// A text button: its cells (x, y, w) and the key.
#[derive(Clone, Debug)]
pub struct Tag {
    pub label: &'static str,
    pub key: Key,
    pub x: usize,
    pub y: usize,
    pub w: usize,
}

#[derive(Clone, Debug)]
pub struct Layout {
    /// (none: folded away)
    pub sticks: Vec<Ring>,
    pub keys: Vec<Tag>,
    /// the bars between the groups of keys (x, y)
    pub bars: Vec<(usize, usize)>,
    pub top: Vec<Tag>,
    /// the squares: the material and its cell (x, y), two cells wide; then the panel's …, the pipette, and the fold
    pub swatches: Vec<(usize, usize, usize)>,
    pub more: (usize, usize),
    pub pip: (usize, usize),
    pub side: (usize, usize),
}

/// What the layout depends on besides the size.
#[derive(Clone, Copy, Default, Debug)]
pub struct Flags {
    pub open: bool,
    pub folded: bool,
    pub side: bool,
    pub gizmo: bool,
    pub blade: bool,
}

/// Where everything is in a picture pw × ph cells; `mats`: the materials to show, the first ones first.
pub fn layout(pw: usize, ph: usize, mats: &[usize], fl: Flags) -> Layout {
    let (w, h) = (pw as f64, ph as f64);
    let ky = ph.saturating_sub(3); // (the last row: the quiet line)
    const BAR: (&str, Key) = ("|", Key::Esc);
    let mut items: Vec<(&'static str, Key)> = vec![];
    if !fl.folded {
        items.extend([("Esc", Key::Esc), ("Tab", Key::Tab), BAR]);
        items.extend([("Q", Key::Char('q')), ("V", Key::Char('v')), ("T", Key::Char('t')), ("M", Key::Char('m')), ("G", Key::Char('g')), BAR]);
        items.extend([("0", Key::Char('0')), ("Spc", Key::Char(' ')), BAR, ("U", Key::Char('u'))]);
        if fl.blade {
            items.push((".", Key::Char('.')));
        } else if fl.open {
            items.push(("blade", Key::Char('y')));
        }
        if fl.open || fl.gizmo {
            items.push(("c+D", Key::Ctrl('d')));
        }
        if fl.open {
            items.extend([("sh+X", Key::Char('X')), ("7", Key::Char('7'))]);
        }
        items.push(("…", Key::Esc));
    }
    items.push((if fl.folded { "▴" } else { "▾" }, Key::Esc));
    let total = |pad: usize| items.iter().map(|i| if i.0 == "|" { 1 } else { i.0.chars().count() + pad }).sum::<usize>();
    let rs = (w * 0.085).clamp(5.0, 14.0).min(h * 0.4);
    // between the sticks when there is room, else under them (closer together when even that is narrow)
    let room = pw.saturating_sub(2 * (2 * rs as usize + 5));
    let between = total(2) <= room;
    let pad = if between || total(2) <= pw { 2 } else { 1 };
    let sy = if between || fl.folded { h - 2.0 - rs / 2.0 } else { ky as f64 - 0.5 - rs / 2.0 };
    let sticks = if fl.folded { vec![] } else { vec![Ring { cx: 2.0 + rs, cy: sy, r: rs }, Ring { cx: w - 2.0 - rs, cy: sy, r: rs }] };
    let mut x = pw.saturating_sub(total(pad)) / 2;
    let (mut keys, mut bars) = (vec![], vec![]);
    for (label, key) in items {
        if label == "|" {
            bars.push((x, ky));
            x += 1;
            continue;
        }
        let n = label.chars().count() + pad;
        keys.push(Tag { label, key, x, y: ky, w: n });
        x += n;
    }
    let ew = 9; // " ↵ Enter "
    let zw = 4; // " Zz "
    let top = vec![
        Tag { label: "Zz", key: Key::Char('z'), x: pw.saturating_sub(ew + zw + 1), y: 1, w: zw },
        Tag { label: "↵ Enter", key: Key::Enter, x: pw.saturating_sub(ew + 1), y: 1, w: ew },
    ];
    // the squares, every other row, above the right stick
    let low = if fl.folded { ky as f64 } else { sy - rs / 2.0 - 1.0 };
    let n = if fl.side { 0 } else { mats.len().min(((low - 8.0) / 2.0).clamp(1.0, 7.0) as usize) };
    let sx = pw.saturating_sub(4);
    let y0 = ((low as usize).saturating_sub(n * 2 + 2) / 2).max(4);
    let swatches: Vec<_> = (0..n).map(|i| (mats[i], sx, y0 + i * 2)).collect();
    Layout { sticks, keys, bars, top, swatches, more: (sx, y0 + n * 2), pip: (sx, y0 + n * 2 + 1), side: (sx, y0 - 1) }
}

/// The ink that shows on the background: cream on a dark one, near black on a light one.
pub fn ink(bg: [u8; 3]) -> [u8; 3] {
    let l = 0.2126 * bg[0] as f64 + 0.7152 * bg[1] as f64 + 0.0722 * bg[2] as f64;
    if l > 140.0 { [28, 28, 26] } else { [242, 234, 211] }
}

/// Half way between the ink and the background: what should not call for attention.
pub fn half(c: [u8; 3], bg: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|k| ((c[k] as u16 * 3 + bg[k] as u16 * 2) / 5) as u8)
}

const TEAL: [u8; 3] = [64, 201, 186];
const SLEEPER: &str = "z z ╱╲(‿‿)╱╲";

/// The keys the demo keeps (it only moves round).
fn in_demo(label: &str) -> bool {
    matches!(label, "Esc" | "Tab" | "Spc" | "▾" | "▴")
}

fn put(img: &mut Image, x: i64, y: i64, c: [u8; 3]) {
    let t = &mut img.touched;
    t[0] = t[0].min(x);
    t[1] = t[1].min(y);
    t[2] = t[2].max(x + 1);
    t[3] = t[3].max(y + 1);
    if x >= 0 && y >= 0 && (x as usize) < img.w && (y as usize) < img.h {
        img.rgb[y as usize * img.w + x as usize] = c;
    }
}

/// A ring on an image whose pixels are sx × sy a cell (the picture's own, or a window's finer layer).
fn ring(img: &mut Image, r: Ring, sx: f64, sy: f64, c: [u8; 3]) {
    let (cx, cy) = (r.cx * sx, r.cy * sy);
    let (rx, ry) = (r.r * sx, r.r / 2.0 * sy);
    let n = ((rx.max(ry)) * 7.0).max(24.0) as usize;
    let pen = ((sx.min(sy / 2.0)) / 6.0).round().max(1.0) as i64;
    for i in 0..n {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        let (x, y) = ((cx + rx * a.cos()) as i64, (cy + ry * a.sin()) as i64);
        for d in 0..pen {
            put(img, x + d, y, c);
            put(img, x, y + d, c);
        }
    }
}

impl App {
    /// The layout for the picture as it is now.
    pub fn hud_layout(&self) -> Layout {
        let (_, _, pw, ph) = self.pic_rect;
        let fl = Flags { open: self.hud.open, folded: self.hud.folded, side: self.hud.side, gizmo: self.gg.is_some(), blade: self.blade.is_some() };
        layout(pw - self.panel_w().min(pw), ph, &self.most_used(7), fl)
    }

    /// The materials most used in the scene, the current one always among them (then the palette's order).
    pub fn most_used(&self, n: usize) -> Vec<usize> {
        let key = (self.edits, self.scene.objects.len(), self.scene.palette.len());
        let mut memo = self.hud.used.borrow_mut();
        if memo.0 != key {
            let mut count: std::collections::HashMap<&str, usize> = Default::default();
            for o in &self.scene.objects {
                let m = &o.mesh;
                for x in m.faces.iter().map(|f| &f.mat).chain(m.edges.iter().map(|e| &e.mat)).chain(m.points.iter().map(|p| &p.mat)).flatten() {
                    *count.entry(x.as_str()).or_default() += 1;
                }
            }
            let mut order: Vec<usize> = (0..self.scene.palette.len()).collect();
            order.sort_by_key(|&i| std::cmp::Reverse(count.get(self.scene.palette[i].name.as_str()).copied().unwrap_or(0)));
            *memo = (key, order);
        }
        let mut out: Vec<usize> = memo.1.iter().copied().take(n).collect();
        if !out.contains(&self.mat) && n > 0 {
            out.truncate(n - 1);
            out.insert(0, self.mat);
        }
        out
    }

    pub fn hud_shown(&self) -> bool {
        self.hud.on && !self.help_on && self.picker.is_none() && self.pic_rect.2 >= 24 && self.pic_rect.3 >= 12
    }

    /// The rims: the sticks (and their knobs), the round keys (view.rs calls it after the overlays, on their layer).
    pub fn hud_rims(&self, img: &mut Image) {
        if !self.hud_shown() || self.zen {
            return;
        }
        let (_, _, pw, ph) = self.pic_rect;
        let (sx, sy) = (img.w as f64 / pw as f64, img.h as f64 / ph as f64);
        let c = ink(self.backdrop());
        let l = self.hud_layout();
        for (i, s) in l.sticks.iter().enumerate() {
            ring(img, *s, sx, sy, c);
            let [x, y] = self.hud.stick[i];
            let k = Ring { cx: s.cx + x * s.r * 0.62, cy: s.cy - y * s.r * 0.31, r: s.r * 0.38 };
            ring(img, k, sx, sy, c);
        }
        // driving: a see-through steering wheel above the keys, only its top showing, turned as the wheels are
        if let Some(car) = &self.car {
            let top = l.keys.first().map(|k| k.y as f64).unwrap_or(ph as f64);
            let pw = (pw - self.panel_w().min(pw)) as f64;
            let r = (pw * 0.13).clamp(8.0, 18.0);
            let (cx, cy) = (pw / 2.0 * sx, (top - 0.5 + r * 0.1) * sy);
            let (rx, ry) = (r * sx, r / 2.0 * sy);
            let turn = car.steer * 100.0 * std::f64::consts::PI / 180.0;
            let pen = ((sx.min(sy / 2.0)) / 5.0).round().max(1.0) as i64;
            let dot = |img: &mut Image, a: f64, k: f64| {
                let (x, y) = ((cx + rx * k * a.sin()) as i64, (cy - ry * k * a.cos()) as i64);
                for d in 0..pen {
                    put(img, x + d, y, c);
                    put(img, x, y + d, c);
                }
            };
            // the rim, the upper half (its ends fade out below the middle), and a thicker grip ring inside it
            let n = ((rx.max(ry)) * 7.0).max(48.0) as usize;
            for i in 0..=n {
                let a = turn - 1.75 + 3.5 * i as f64 / n as f64;
                dot(img, a, 1.0);
                dot(img, a, 0.9);
            }
            // the top mark (where straight ahead is) and the two spokes toward the hub
            let ns = (rx.max(ry) * 0.8).max(10.0) as usize;
            for k in 0..=ns {
                let t = k as f64 / ns as f64;
                dot(img, turn, 0.9 - 0.45 * t);
                for side in [-1.0, 1.0] {
                    dot(img, turn + side * 1.45, 0.9 - 0.65 * t);
                }
            }
        }
    }

    /// The labels, the top buttons, the modes and the swatches (in the cells; the picture starts at x0).
    pub fn hud_text(&self, g: &mut Grid, x0: usize) {
        if !self.hud_shown() {
            return;
        }
        let c = ink(self.backdrop());
        let l = self.hud_layout();
        // over the picture: the terminal keeps the picture's colour under a label, a window draws no box (CLEAR)
        let under = |g: &Grid, x: usize, y: usize| if self.gpu { CLEAR } else { g.get(x, y).bg };
        let label = |g: &mut Grid, x: usize, y: usize, s: &str, c: [u8; 3]| {
            for (i, ch) in s.chars().enumerate() {
                if x + i < g.w && y < g.h {
                    let bg = under(g, x + i, y);
                    g.set(x + i, y, Cell { fg: c, bg, ch, bold: true });
                }
            }
        };
        if self.zen {
            // zen: only the sleeping spider in the corner, the way back
            if !self.in_demo() {
                let (x, y, _) = self.sleeper();
                label(g, x0 + x, y, SLEEPER, c);
            }
            return;
        }
        let demo = self.in_demo();
        let soft = half(c, self.backdrop());
        for t in &l.top {
            label(g, x0 + t.x + 1, t.y, t.label, c);
        }
        for (i, s) in l.sticks.iter().enumerate() {
            let s_ = if i == 0 { "W A S D" } else { "R F turn" };
            let y = ((s.cy - s.r / 2.0).floor() - 1.0).max(0.0) as usize;
            label(g, x0 + (s.cx - s_.len() as f64 / 2.0).round().max(0.0) as usize, y, s_, soft);
        }
        for b in l.keys.iter().filter(|b| !demo || in_demo(b.label)) {
            let s = if b.label == "c+D" && self.gg.is_some() { if self.hud.alt { "ALT" } else { "alt" } } else { b.label };
            let lit = match b.label {
                "Q" => self.edit.is_some(),
                "V" => self.vv.on,
                "T" => self.target.is_some(),
                "G" => self.gg.is_some(),
                "0" => self.pin.is_some(),
                "c+D" => self.hud.alt,
                "…" => self.hud.open,
                "." => true,
                _ => false,
            };
            label(g, x0 + b.x + (b.w - s.chars().count()) / 2, b.y, s, if lit { TEAL } else { c });
        }
        for &(x, y) in &l.bars {
            label(g, x0 + x, y, "│", soft);
        }
        // the modes that are on, from the second row at the left (as vim's -- INSERT --)
        let mut x = x0 + 1;
        for (s, bg) in self.hud_modes() {
            let fg = if ink(bg)[0] < 100 { [17, 17, 17] } else { [255, 255, 255] };
            for ch in format!(" {s} ").chars() {
                if x < g.w {
                    g.set(x, 1, Cell { fg, bg, ch, bold: true });
                }
                x += 1;
            }
            x += 1;
        }
        if demo || self.panel_w() > 0 {
            return;
        }
        for &(m, sx, sy) in &l.swatches {
            let col = self.scene.palette.get(m).map(|p| p.rgb()).unwrap_or([128, 128, 128]);
            for d in 0..2 {
                if x0 + sx + d < g.w && sy < g.h {
                    g.set(x0 + sx + d, sy, Cell { fg: col, bg: col, ch: ' ', bold: false });
                }
            }
            if m == self.mat {
                label(g, x0 + sx.saturating_sub(1), sy, "[", c);
                label(g, x0 + sx + 2, sy, "]", c);
            }
        }
        label(g, x0 + l.side.0, l.side.1, if self.hud.side { "‹" } else { "›" }, soft);
        if !self.hud.side {
            label(g, x0 + l.more.0, l.more.1, "…", c);
            label(g, x0 + l.pip.0, l.pip.1, "◉", if self.hud.pick { TEAL } else { c });
        }
    }

    /// The sleeping spider's cells (x, y, w).
    fn sleeper(&self) -> (usize, usize, usize) {
        let (_, _, pw, ph) = self.pic_rect;
        let n = SLEEPER.chars().count();
        ((pw - self.panel_w().min(pw)).saturating_sub(n + 1), ph.saturating_sub(2), n)
    }

    /// The last row with the HUD on: the note, else what goes on (left) and the scene (right), quietly.
    pub fn quiet_line(&self, g: &mut Grid, x0: usize) {
        let y = g.h - 1;
        let soft = half(ink(self.backdrop()), self.backdrop());
        let end = (x0 + self.pic_rect.2).saturating_sub(self.panel_w() + 1);
        let put = |g: &mut Grid, x: usize, s: &str, fg: [u8; 3]| {
            for (i, ch) in s.chars().enumerate().take_while(|(i, _)| x + i < end) {
                let bg = if self.gpu { CLEAR } else { g.get(x + i, y).bg };
                g.set(x + i, y, Cell { fg, bg, ch, bold: false });
            }
        };
        if let crate::app::Line::Note { text, until } = &self.line {
            if *until > Instant::now() {
                return put(g, x0 + 1, text, ink(self.backdrop()));
            }
        }
        let left = self.quiet_text();
        let right = format!("{} objects · {} faces · {:.0} fps", self.scene.objects.len(), self.scene.face_count(), self.fps);
        let n = right.chars().count();
        put(g, x0 + 1, &left, soft);
        if x0 + 1 + left.chars().count() + 3 + n < end {
            put(g, end - n, &right, soft);
        }
    }

    /// The modes that are on: their letters and colours.
    pub fn hud_modes(&self) -> Vec<(String, [u8; 3])> {
        let mut v = vec![];
        if let Some(e) = &self.edit {
            v.push(("Q".into(), [255, 107, 53]));
            let m = match e.mode {
                Mode::Points => "1",
                Mode::Lines => "2",
                Mode::Faces => "3",
            };
            v.push((m.into(), [116, 192, 252]));
        }
        if self.pin.is_some() {
            v.push(("0".into(), [105, 219, 124]));
        }
        if self.target.is_some() {
            v.push(("T".into(), [59, 201, 219]));
        }
        if self.vv.on {
            v.push(("VV".into(), [255, 146, 43]));
        }
        if let Some(t) = &self.tool {
            let s = match t.kind {
                Kind::Grab => "G",
                Kind::Turn => "R",
                Kind::Size => "S",
                Kind::Bevel => "^B",
            };
            v.push((s.into(), [255, 135, 135]));
        }
        if self.frozen {
            v.push((";".into(), [222, 226, 230]));
        }
        if self.solo.is_some() {
            v.push(("/".into(), [206, 212, 218]));
        }
        if self.hud.pick {
            v.push(("I".into(), [252, 194, 215]));
        }
        if self.hud.paint {
            v.push(("P".into(), self.scene.palette[self.mat].rgb()));
        }
        if let Some(b) = &self.brush {
            let n = self.store.get(b).map(|i| i.name.as_str()).or(self.imported.as_ref().map(|i| i.2.as_str())).unwrap_or("copy");
            v.push((format!("M {n}"), [233, 196, 106]));
        }
        if self.store_open {
            v.push(("7".into(), [177, 151, 252]));
        }
        if self.car.is_some() {
            v.push(("CAR".into(), [105, 219, 124]));
        }
        if self.walk.is_some() {
            v.push(("WALK".into(), [140, 233, 154]));
        }
        if self.gg.is_some() {
            v.push(("G".into(), [255, 216, 168]));
        }
        if self.blade.is_some() {
            v.push(("blade".into(), [255, 169, 77]));
        }
        if self.ship.is_some() && self.car.is_none() {
            v.push(("starship".into(), [165, 216, 255]));
        }
        if self.stand.is_some() {
            v.push(("stand".into(), [195, 250, 232]));
        }
        if self.in_demo() {
            v.push(("demo".into(), [255, 212, 59]));
        }
        let m = &self.scene.palette[self.mat];
        if m.organic {
            v.push(("organic".into(), [201, 141, 107]));
        }
        if m.curve > 0.0 {
            v.push(("curve".into(), [142, 202, 230]));
        }
        v
    }

    /// The pointer on the HUD (cells, the picture's own; a window gives the fraction). True: the HUD took it.
    pub fn hud_mouse(&mut self, b: u32, x: usize, y: usize, release: bool) -> bool {
        if !self.hud_shown() {
            self.hud.grab = None;
            return false;
        }
        let motion = b & 32 != 0;
        let wheel = b & 64 != 0;
        let button = b & 3;
        let (fx, fy) = match (self.gpu, self.fine) {
            (true, Some(f)) => f,
            _ => (x as f64 + 0.5, y as f64 + 0.5),
        };
        let (px, py) = (fx - self.pic_rect.0 as f64, fy - self.pic_rect.1 as f64);
        // a stick held: it follows until let go
        if let Some(Grab::Stick(i)) = self.hud.grab {
            if release || (motion && button == 3) {
                self.hud_stick(i, 0.0, 0.0);
                self.hud.grab = None;
            } else {
                let s = self.hud_layout().sticks[i];
                self.hud_stick(i, (px - s.cx) / s.r, -(py - s.cy) / (s.r / 2.0));
            }
            return true;
        }
        if self.hud.grab == Some(Grab::Press) {
            if release {
                self.hud.grab = None;
            }
            return true;
        }
        if wheel || motion || release || button != 0 {
            return false;
        }
        let l = self.hud_layout();
        let (cx, cy) = (px.floor().max(0.0) as usize, py.floor().max(0.0) as usize);
        let at = |t: &Tag| cy == t.y && cx >= t.x && cx < t.x + t.w;
        if self.zen {
            let (sx, sy, sw) = self.sleeper();
            if cy == sy && cx >= sx && cx < sx + sw && !self.in_demo() {
                self.hud.grab = Some(Grab::Press);
                self.zen = false;
                return true;
            }
            return false;
        }
        if let Some(t) = l.top.iter().find(|t| at(t)) {
            self.hud.grab = Some(Grab::Press);
            self.key(t.key);
            return true;
        }
        if let Some(k) = l.keys.iter().find(|k| at(k)).filter(|k| !self.in_demo() || in_demo(k.label)) {
            self.hud.grab = Some(Grab::Press);
            match k.label {
                "…" => self.hud.open = !self.hud.open,
                "▾" | "▴" => {
                    self.hud.folded = !self.hud.folded;
                    for i in 0..2 {
                        self.hud_stick(i, 0.0, 0.0);
                    }
                }
                // G: the gizmo on the model under the cross (again: off)
                "G" => match self.gg.as_ref().map(|g| g.obj).or(self.aim_obj()) {
                    Some(i) if self.gg.as_ref().is_some_and(|g| g.objs.contains(&i)) => self.gg_off(),
                    Some(i) => self.gg_on(i),
                    None => self.note("G: put the cross on a model"),
                },
                // c+D: Ctrl+D; with the gizmo on, alt: the next drag of an arrow or the dot drags a copy
                "c+D" if self.gg.is_some() => {
                    self.hud.alt = !self.hud.alt;
                    self.note(if self.hud.alt { "alt: the next drag of an arrow or the dot drags a copy" } else { "alt off" });
                }
                "blade" => self.toggle_blade(),
                _ => self.key(k.key),
            }
            return true;
        }
        for (i, s) in l.sticks.iter().enumerate() {
            if s.has(px, py) {
                self.hud.grab = Some(Grab::Stick(i));
                self.hud_stick(i, (px - s.cx) / s.r, -(py - s.cy) / (s.r / 2.0));
                return true;
            }
        }
        if self.in_demo() || self.panel_w() > 0 {
            return false;
        }
        let on = |(x, y): (usize, usize)| cy == y && (cx == x || cx == x + 1);
        if on(l.side) {
            self.hud.side = !self.hud.side;
        } else if self.hud.side {
            return false;
        } else if let Some(&(m, _, _)) = l.swatches.iter().find(|(_, x, y)| on((*x, *y))) {
            self.swatch_tap(m);
        } else if on(l.more) {
            self.palette_open = true;
        } else if on(l.pip) {
            self.pipette();
        } else {
            return false;
        }
        self.hud.grab = Some(Grab::Press);
        self.dirty = true;
        true
    }

    /// A stick held at (x, y) (-1 … 1 across and up): the speed levels, as Spider Paint's hudLevel (the left: sideways and
    /// forward; the right: up, and its sideways turns the view); within DEAD of the middle, none.
    pub fn hud_stick(&mut self, i: usize, x: f64, y: f64) {
        let l = (x * x + y * y).sqrt();
        let (x, y) = if l > 1.0 { (x / l, y / l) } else { (x, y) };
        self.hud.stick[i] = [x, y];
        let lv = |v: f64| if v.abs() < DEAD { 0.0 } else { v * STICK_LEVEL };
        if let Some(sh) = self.ship.as_mut().filter(|_| self.car.is_none()) {
            // the starship: its own levels
            if i == 0 {
                sh.r = lv(x).round() as i32;
                sh.f = lv(y).round() as i32;
            } else {
                sh.u = lv(y).round() as i32;
            }
        } else if i == 0 {
            self.vel[0] = lv(x) * self.unit;
            self.vel[2] = lv(y) * self.unit;
        } else {
            self.vel[1] = lv(y) * self.unit;
        }
        self.dirty = true;
    }

    /// Time passes for the HUD: the right stick's sideways turns the view. True: it did.
    pub fn hud_tick(&mut self, dt: f64) -> bool {
        let x = self.hud.stick[1][0];
        if !self.hud.on || x.abs() < DEAD {
            return false;
        }
        self.turn(x * TURN_RATE * crate::math::DEG * dt, 0.0);
        true
    }

    /// /hud, /hud on, /hud off
    pub fn hud_command(&mut self, arg: &str) {
        self.hud.on = match arg.trim() {
            "on" => true,
            "off" => false,
            _ => !self.hud.on,
        };
        if !self.hud.on {
            for i in 0..2 {
                if self.hud.stick[i] != [0.0, 0.0] {
                    self.hud_stick(i, 0.0, 0.0);
                }
            }
            self.hud.grab = None;
        }
        self.note(if self.hud.on { "HUD on: the sticks fly, the keys press (/hud off)" } else { "HUD off" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_are_one_line_between_the_sticks_or_under_them() {
        let mats: Vec<usize> = (0..12).collect();
        let l = layout(120, 40, &mats, Flags::default());
        let (a, b) = (l.sticks[0], l.sticks[1]);
        assert!(l.keys.iter().all(|k| k.y == 37 && k.x as f64 > a.cx + a.r && ((k.x + k.w) as f64) < b.cx - b.r));
        assert_eq!(l.keys.iter().map(|k| k.label).collect::<String>(), "EscTabQVTMG0SpcU…▾");
        assert_eq!(l.swatches.len(), 7);
        assert!(l.pip.1 < (b.cy - b.r / 2.0) as usize);
        // the rarer ones, on a narrow picture: under the sticks, all of it seen
        let l = layout(60, 30, &mats, Flags { open: true, ..Default::default() });
        assert!(l.keys.iter().all(|k| k.x + k.w <= 60));
        assert!(l.sticks.iter().all(|s| s.cy + s.r / 2.0 <= l.keys[0].y as f64));
        // folded: only the way back
        let l = layout(120, 40, &mats, Flags { folded: true, ..Default::default() });
        assert!(l.sticks.is_empty() && l.keys.len() == 1);
    }

    #[test]
    fn ink_shows_on_the_background() {
        assert_eq!(ink([10, 10, 10]), [242, 234, 211]);
        assert_eq!(ink([240, 240, 240]), [28, 28, 26]);
    }
}
