// The HUD (/hud, /hud off), as Spider Paint's: see-through buttons drawn only by their rim and label, in an ink that shows on
// the background. Two sticks at the bottom (left: W A S D, right: R F and the turn), not keys but levels, as a game
// controller's; between them the round keys (esc, U, tab, V, Q, 0, t, spc); at the top right zen and enter; at the top left
// the modes that are on, as letters on colours; on the right the first materials (a tap paints the face under the cross,
// a double tap the whole object; … the palette). The terminal starts without it, the window (--desk) with it.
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
    last_swatch: Option<(usize, Instant)>,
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

#[derive(Clone, Debug)]
pub struct Btn {
    pub label: &'static str,
    pub key: Key,
    pub ring: Ring,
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
    pub sticks: [Ring; 2],
    pub keys: Vec<Btn>,
    pub top: Vec<Tag>,
    /// the swatches: the material and its cell (x, y), two cells wide; then the palette's … (x, y)
    pub swatches: Vec<(usize, usize, usize)>,
    pub more: (usize, usize),
}

/// Where everything is in a picture pw × ph cells.
pub fn layout(pw: usize, ph: usize, mats: usize) -> Layout {
    let (w, h) = (pw as f64, ph as f64);
    let yb = h - 2.0; // (the last row: the bottom line may lie there)
    let rs = (w * 0.085).clamp(5.0, 14.0);
    let sy = yb - rs / 2.0;
    let sticks = [Ring { cx: 2.0 + rs, cy: sy, r: rs }, Ring { cx: w - 6.0 - rs, cy: sy, r: rs }];
    // the round keys: two organic rows of four between the sticks (above them when there is no room)
    let rb = 2.6;
    let step = 6.6;
    let room = sticks[1].cx - sticks[1].r - (sticks[0].cx + sticks[0].r);
    let (mid, base) = if room >= 4.0 * step + 1.0 { ((sticks[0].cx + sticks[1].cx) / 2.0, yb - 1.0) } else { (w / 2.0, sy - rs / 2.0 - 2.0) };
    // the top row (from Spider-Diorama): G (the gizmo), c+D (Ctrl+D; "alt" while the gizmo is on), YY (the blade), . (fill,
    // cut, stand)
    let rows: [[(&'static str, Key, f64); 4]; 3] = [
        [("G", Key::Char('g'), 0.2), ("c+D", Key::Ctrl('d'), -0.2), ("YY", Key::Char('y'), 0.2), (".", Key::Char('.'), 0.5)],
        [("U", Key::Char('u'), 0.3), ("Q", Key::Char('q'), -0.3), ("t", Key::Char('t'), 0.3), ("tab", Key::Tab, 0.6)],
        [("esc", Key::Esc, 0.4), ("V", Key::Char('v'), -0.2), ("0", Key::Char('0'), 0.4), ("spc", Key::Char(' '), 0.7)],
    ];
    let mut keys = vec![];
    for (ri, row) in rows.iter().enumerate() {
        for (ci, (label, key, dy)) in row.iter().enumerate() {
            let cx = mid + (ci as f64 - 1.5) * step + if ri == 2 { 1.2 } else if ri == 1 { -1.2 } else { 0.0 };
            let cy = base - [6.4, 3.2, 0.4][ri] + dy;
            keys.push(Btn { label, key: *key, ring: Ring { cx, cy, r: rb } });
        }
    }
    let ew = 7; // "[enter]"
    let zw = 5; // "[zen]"
    let top = vec![
        Tag { label: "zen", key: Key::Char('z'), x: pw.saturating_sub(ew + zw + 2), y: 1, w: zw },
        Tag { label: "enter", key: Key::Enter, x: pw.saturating_sub(ew + 1), y: 1, w: ew },
    ];
    let n = mats.min(8);
    let y0 = (ph / 2).saturating_sub(n + 1).max(3);
    let swatches = (0..n).map(|i| (i, pw.saturating_sub(3), y0 + i * 2)).collect();
    Layout { sticks, keys, top, swatches, more: (pw.saturating_sub(3), y0 + n * 2) }
}

/// The ink that shows on the background: cream on a dark one, near black on a light one.
pub fn ink(bg: [u8; 3]) -> [u8; 3] {
    let l = 0.2126 * bg[0] as f64 + 0.7152 * bg[1] as f64 + 0.0722 * bg[2] as f64;
    if l > 140.0 { [28, 28, 26] } else { [242, 234, 211] }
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
        layout(pw, ph, self.scene.palette.len())
    }

    fn hud_shown(&self) -> bool {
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
        if self.gpu {
            // (the terminal's half-cell pixels make the small rings blots: there the round keys are text, "(esc)")
            for b in &l.keys {
                ring(img, b.ring, sx, sy, c);
            }
        }
        // driving: a see-through steering wheel above the round keys, only its top showing, turned as the wheels are
        if let Some(car) = &self.car {
            let top = l.keys.iter().map(|b| b.ring.cy - b.ring.r / 2.0).fold(f64::INFINITY, f64::min);
            let (x0, x1) = l.keys.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, b| (a.0.min(b.ring.cx), a.1.max(b.ring.cx)));
            let r = ((x1 - x0) * 0.62).max(6.0);
            let (cx, cy) = ((x0 + x1) / 2.0 * sx, (top - 1.5 - r * 0.1) * sy);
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
        let label = |g: &mut Grid, x: usize, y: usize, s: &str| {
            for (i, ch) in s.chars().enumerate() {
                if x + i < g.w && y < g.h {
                    let bg = under(g, x + i, y);
                    g.set(x + i, y, Cell { fg: c, bg, ch, bold: true });
                }
            }
        };
        if self.zen {
            // zen: only a way back
            let t = &l.top[0];
            label(g, x0 + t.x, t.y, "[zen]");
            return;
        }
        for t in &l.top {
            label(g, x0 + t.x, t.y, &format!("[{}]", t.label));
        }
        for (i, s) in l.sticks.iter().enumerate() {
            let s_ = if i == 0 { "W A S D" } else { "R F turn" };
            let y = ((s.cy - s.r / 2.0).floor() - 1.0).max(0.0) as usize;
            label(g, x0 + (s.cx - s_.len() as f64 / 2.0).round().max(0.0) as usize, y, s_);
        }
        for b in &l.keys {
            let lb = if b.label == "c+D" && self.gg.is_some() { if self.hud.alt { "ALT" } else { "alt" } } else { b.label };
            let s = if self.gpu { lb.to_string() } else { format!("({lb})") };
            let n = s.chars().count() as f64;
            label(g, x0 + (b.ring.cx - n / 2.0).round().max(0.0) as usize, (b.ring.cy - 0.5).round().max(0.0) as usize, &s);
        }
        // the modes that are on, from the second row at the left (as vim's -- INSERT --)
        let mut x = x0 + 1;
        for (s, bg) in self.hud_modes() {
            for ch in format!(" {s} ").chars() {
                if x < g.w {
                    g.set(x, 1, Cell { fg: [17, 17, 17], bg, ch, bold: true });
                }
                x += 1;
            }
            x += 1;
        }
        // the swatches
        for &(m, sx, sy) in &l.swatches {
            let col = self.scene.palette.get(m).map(|p| crate::scene::hex_rgb(&p.color)).unwrap_or([128, 128, 128]);
            for d in 0..2 {
                if x0 + sx + d < g.w && sy < g.h {
                    g.set(x0 + sx + d, sy, Cell { fg: col, bg: col, ch: if m == self.mat { '◆' } else { ' ' }, bold: false });
                }
            }
            if m == self.mat && x0 + sx > 0 {
                let bg = under(g, x0 + sx - 1, sy);
                g.set(x0 + sx - 1, sy, Cell { fg: c, bg, ch: '›', bold: true });
            }
        }
        label(g, x0 + l.more.0, l.more.1, "…");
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
        if self.solo.is_some() {
            v.push(("/".into(), [206, 212, 218]));
        }
        if self.palette_open {
            v.push(("P".into(), [233, 196, 106]));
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
            v.push(("GG".into(), [255, 216, 168]));
        }
        if self.blade.is_some() {
            v.push(("blade".into(), [255, 169, 77]));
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
        let at = |t: &Tag| py.floor() as usize == t.y && px >= t.x as f64 && px < (t.x + t.w) as f64;
        if self.zen {
            if at(&l.top[0]) {
                self.hud.grab = Some(Grab::Press);
                self.key(Key::Char('z'));
                return true;
            }
            return false;
        }
        if let Some(t) = l.top.iter().find(|t| at(t)) {
            self.hud.grab = Some(Grab::Press);
            self.key(t.key);
            return true;
        }
        for (i, s) in l.sticks.iter().enumerate() {
            if s.has(px, py) {
                self.hud.grab = Some(Grab::Stick(i));
                self.hud_stick(i, (px - s.cx) / s.r, -(py - s.cy) / (s.r / 2.0));
                return true;
            }
        }
        if let Some(k) = l.keys.iter().find(|k| k.ring.has(px, py)) {
            self.hud.grab = Some(Grab::Press);
            match k.label {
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
                "YY" => self.toggle_blade(),
                _ => self.key(k.key),
            }
            return true;
        }
        let (cx, cy) = (px.floor() as usize, py.floor() as usize);
        if let Some(&(m, _, _)) = l.swatches.iter().find(|(_, sx, sy)| cy == *sy && (cx == *sx || cx == sx + 1)) {
            self.hud.grab = Some(Grab::Press);
            let now = Instant::now();
            let twice = matches!(self.hud.last_swatch, Some((i, t)) if i == m && now.duration_since(t).as_millis() < 380);
            self.hud.last_swatch = if twice { None } else { Some((m, now)) };
            self.mat = m;
            self.paint(twice);
            self.dirty = true;
            return true;
        }
        if cy == l.more.1 && (cx == l.more.0 || cx == l.more.0 + 1) {
            self.hud.grab = Some(Grab::Press);
            self.key(Key::Char('p'));
            return true;
        }
        false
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
        self.note(if self.hud.on { "HUD on: the sticks fly, the round keys press (/hud off)" } else { "HUD off" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_keeps_the_round_keys_between_the_sticks() {
        let l = layout(120, 40, 12);
        let (a, b) = (l.sticks[0], l.sticks[1]);
        for k in &l.keys {
            assert!(k.ring.cx - k.ring.r > a.cx + a.r && k.ring.cx + k.ring.r < b.cx + 0.1 - b.r + 0.0001 + 0.0, "{k:?}");
        }
        assert_eq!(l.keys.len(), 12);
        assert_eq!(l.swatches.len(), 8);
    }

    #[test]
    fn ink_shows_on_the_background() {
        assert_eq!(ink([10, 10, 10]), [242, 234, 211]);
        assert_eq!(ink([240, 240, 240]), [28, 28, 26]);
    }
}
