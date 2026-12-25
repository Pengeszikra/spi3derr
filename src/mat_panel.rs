// The material panel (P, or the HUD's …): the whole height on the right. A row with the pipette, the material's name, + (a
// copy as a new one) and ✕; the palette as squares; then the material's colour (hue, sat, light), its surface, what it makes of
// a mesh (wall, frame, organic, curve) and its shader (proc.rs) with that one's numbers. Everything is a press or a drag for
// the pointer; for the keys: ↑ ↓ the material, Tab the row, ← → its value, Enter paints.
use crate::app::App;
use crate::proc::{Proc, CLOUD, KINDS};
use crate::scene::Material;
use crate::term::{Cell, Grid, Key};
use crate::thick::{length_text, slider_to_thick, thick_to_slider};

const PANEL: [u8; 3] = [24, 26, 31];
const LIT: [u8; 3] = [38, 42, 50];
const TEXT: [u8; 3] = [214, 214, 206];
const DIM: [u8; 3] = [128, 132, 138];
const TEAL: [u8; 3] = [94, 214, 200];
const OFF: [u8; 3] = [52, 55, 62];
pub const WIDTH: usize = 34;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    Metal,
    Rough,
    Alpha,
    Emit,
    Soft,
    Wall,
    Frame,
    Organic,
    Curve,
    Shader,
    Seed,
    Scale,
    Amount,
    Edge,
    Hue,
    Sat,
    Light,
}

impl Row {
    fn label(self) -> &'static str {
        match self {
            Row::Hue => "hue",
            Row::Sat => "sat",
            Row::Light => "light",
            Row::Metal => "metal",
            Row::Rough => "rough",
            Row::Alpha => "alpha",
            Row::Emit => "emit",
            Row::Soft => "soft",
            Row::Wall => "wall",
            Row::Frame => "frame",
            Row::Organic => "organic",
            Row::Curve => "curve",
            Row::Shader => "shader",
            Row::Seed => "seed",
            Row::Scale => "scale",
            Row::Amount => "amount",
            Row::Edge => "edge",
        }
    }
    fn toggles(self) -> bool {
        matches!(self, Row::Frame | Row::Organic | Row::Curve)
    }
}

/// Where the parts of the panel are, in the picture's cells.
pub struct Geo {
    pub x: usize,
    pub w: usize,
    /// the squares: how many a row, the first one shown, the rows
    pub cols: usize,
    pub first: usize,
    pub rows: usize,
    pub props: usize,
}

pub fn hsv_of(c: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, if hi == 0.0 { 0.0 } else { d / hi }, hi]
}
pub fn hex_of([h, s, v]: [f64; 3]) -> String {
    let f = |n: f64| {
        let k = (n + h / 60.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", f(5.0), f(3.0), f(1.0))
}

fn scale_max(p: &Proc) -> f64 {
    if p.volume() { 0.4 } else { 2.0 }
}

impl App {
    /// The panel's width over the picture (0: closed).
    pub fn panel_w(&self) -> usize {
        if self.palette_open && !self.help_on && self.picker.is_none() { WIDTH.min(self.pic_rect.2) } else { 0 }
    }

    pub fn mat_rows(&self) -> Vec<Row> {
        use Row::*;
        let mut v = vec![Metal, Rough, Alpha, Emit, Soft, Wall, Frame, Organic, Curve, Shader];
        if let Some(p) = self.scene.palette[self.mat].proc() {
            v.extend([Seed, Scale, Amount]);
            if p.edges() {
                v.push(Edge);
            }
        }
        v.extend([Hue, Sat, Light]);
        v
    }

    fn hsv(&self) -> [f64; 3] {
        let m = &self.scene.palette[self.mat];
        // (a grey has no hue of its own: the one it was set with stays)
        self.hud.hsv.filter(|h| hex_of(*h) == m.color.to_lowercase()).unwrap_or_else(|| hsv_of(m.rgb()))
    }

    /// A row's place (0 … 1) and its value as text.
    fn row_value(&self, r: Row) -> (f64, String) {
        let m = &self.scene.palette[self.mat];
        let [h, s, v] = self.hsv();
        let p = m.proc();
        let two = |v: f64| (v, format!("{v:.2}"));
        match (r, p) {
            (Row::Hue, _) => (h / 360.0, format!("{h:.0}°")),
            (Row::Sat, _) => two(s),
            (Row::Light, _) => two(v),
            (Row::Metal, _) => two(m.metal),
            (Row::Rough, _) => two(m.rough),
            (Row::Alpha, _) => two(m.alpha),
            (Row::Emit, _) => (m.emit / 5.0, format!("{:.2}", m.emit)),
            (Row::Soft, _) => two(m.soft),
            (Row::Wall, _) => (thick_to_slider(m.thick), length_text(m.thick)),
            (Row::Frame, _) => (f64::from(u8::from(m.frame)), if m.frame { "on" } else { "off" }.into()),
            (Row::Organic, _) => two(m.blend),
            (Row::Curve, _) => two(m.curve),
            (Row::Shader, p) => (0.0, p.map(|p| p.name()).unwrap_or("--").into()),
            (Row::Seed, Some(p)) => (p.seed as f64 / 99.0, p.seed.to_string()),
            (Row::Scale, Some(p)) => (p.scale / scale_max(&p), format!("{:.3}", p.scale)),
            (Row::Amount, Some(p)) => two(p.amount),
            (Row::Edge, Some(p)) => (p.edge / 0.5, format!("{:.3}", p.edge)),
            _ => (0.0, String::new()),
        }
    }
    fn row_on(&self, r: Row) -> bool {
        let m = &self.scene.palette[self.mat];
        match r {
            Row::Frame => m.frame,
            Row::Organic => m.organic,
            Row::Curve => m.curve > 0.0,
            _ => true,
        }
    }

    /// A row's value from its place (0 … 1); no undo step of its own.
    fn row_set(&mut self, r: Row, t: f64) {
        let t = t.clamp(0.0, 1.0);
        let fine = (t * 100.0).round() / 100.0;
        if matches!(r, Row::Hue | Row::Sat | Row::Light) {
            let mut h = self.hsv();
            match r {
                Row::Hue => h[0] = (t * 359.0).round(),
                Row::Sat => h[1] = fine,
                _ => h[2] = fine,
            }
            self.hud.hsv = Some(h);
            return self.recolour(self.mat, &hex_of(h));
        }
        let m = &mut self.scene.palette[self.mat];
        let proc = m.proc();
        match r {
            Row::Metal => m.metal = fine,
            Row::Rough => m.rough = fine,
            Row::Alpha => m.alpha = fine,
            Row::Emit => m.emit = (t * 50.0).round() / 10.0,
            Row::Soft => m.soft = fine,
            Row::Wall => m.thick = if t < 0.0005 { 0.0 } else { slider_to_thick(t) },
            Row::Organic => m.blend = fine,
            Row::Curve => m.curve = fine,
            Row::Seed | Row::Scale | Row::Amount | Row::Edge => {
                let Some(mut p) = proc else { return };
                match r {
                    Row::Seed => p.seed = (t * 99.0).round() as u32,
                    Row::Scale => p.scale = (t * scale_max(&p) * 1000.0).round().max(20.0) / 1000.0,
                    Row::Amount => p.amount = fine,
                    _ => p.edge = (t * 500.0).round().max(5.0) / 1000.0,
                }
                m.set_proc(Some(p));
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// The row's switch.
    fn row_toggle(&mut self, r: Row) {
        match r {
            Row::Frame => self.command("/frame"),
            Row::Organic => self.command("/organic"),
            Row::Curve => self.command("/curve"),
            _ => {}
        }
    }

    /// The next (or the one before) of the shaders, -- among them.
    fn shader_step(&mut self, d: i64) {
        let now = self.scene.palette[self.mat].proc();
        let n = KINDS.len() as i64 + 1;
        let k = (now.map(|p| p.kind as i64).unwrap_or(0) + d).rem_euclid(n);
        let next = (k > 0).then(|| {
            let fresh = Proc::new(KINDS[k as usize - 1]).unwrap();
            now.map(|o| Proc { kind: fresh.kind, ..o }).unwrap_or(fresh)
        });
        self.set_proc(next);
        let s = next.map(|p| p.name()).unwrap_or("none");
        self.note(format!("shader: {s}{}", if next.is_some_and(|p| p.kind >= CLOUD) { " (fills a closed mesh with voxels)" } else { "" }));
    }

    /// A palette colour changed: with it the colours the faces keep beside its name.
    pub(crate) fn recolour(&mut self, k: usize, hex: &str) {
        self.scene.palette[k].color = hex.to_string();
        let name = self.scene.palette[k].name.clone();
        for o in &mut self.scene.objects {
            for f in o.mesh.faces.iter_mut().filter(|f| f.mat.as_deref() == Some(&name)) {
                f.color = Some(hex.to_string());
            }
            let els = o.mesh.edges.iter_mut().map(|e| (&e.mat, &mut e.color)).chain(o.mesh.points.iter_mut().map(|p| (&p.mat, &mut p.color)));
            for (_, c) in els.filter(|x| x.0.as_deref() == Some(&name)) {
                *c = None;
            }
        }
        self.dirty = true;
    }

    /// A new material, a copy of the current one, and it is the current one then.
    pub(crate) fn mat_copy(&mut self) {
        self.push_undo();
        let mut n = self.scene.palette.len();
        while self.scene.material(&format!("m{n}")).is_some() {
            n += 1;
        }
        let m = Material { name: format!("m{n}"), ..self.scene.palette[self.mat].clone() };
        self.note(format!("new material {}", m.name));
        self.scene.palette.push(m);
        self.mat = self.scene.palette.len() - 1;
        self.dirty = true;
    }

    /// A square of the palette pressed (the panel's, the HUD's): that is the current material and P mode is on, in the edit mode
    /// what is picked takes it at once; the same one again: P mode ends.
    pub fn swatch_tap(&mut self, i: usize) {
        if i >= self.scene.palette.len() {
            return;
        }
        if self.hud.paint && i == self.mat {
            return self.paint_mode(false);
        }
        self.mat = i;
        self.paint_mode(true);
        if self.edit.as_ref().is_some_and(|e| !e.sel.is_empty(e.mode)) {
            self.paint_picked();
        } else {
            let n = self.scene.palette[i].name.clone();
            self.note(format!("paint: {n} · a click paints a face, a second one the whole model · Esc ends it"));
        }
    }

    pub fn paint_mode(&mut self, on: bool) {
        self.hud.paint = on;
        self.hud.pick = false;
        self.hud.last_paint = None;
        if on && self.vv.on {
            self.vv_command("off");
        }
        self.dirty = true;
    }

    /// The pipette: the next click takes the material of the face.
    pub fn pipette(&mut self) {
        let on = !self.hud.pick;
        self.hud.paint = false;
        self.hud.pick = on;
        self.note(if on { "pipette: click a face to take its material" } else { "pipette off" });
    }

    /// A click on the view in P mode or with the pipette; true: it was that.
    pub(crate) fn paint_click(&mut self) -> bool {
        if self.hud.pick {
            if self.aim_hit().is_some_and(|h| h.0 >= 0) {
                let was = self.mat;
                self.pick_material();
                let _ = was;
                self.hud.pick = false;
                self.hud.paint = true;
            } else {
                self.note("nothing under the cross");
            }
            return true;
        }
        if !self.hud.paint {
            return false;
        }
        let Some((o, _, _)) = self.aim_hit().filter(|h| h.0 >= 0) else { return true };
        let now = std::time::Instant::now();
        let twice = self.hud.last_paint.is_some_and(|(i, t)| i == o as usize && now.duration_since(t).as_millis() < 450);
        self.hud.last_paint = if twice { None } else { Some((o as usize, now)) };
        self.paint(twice);
        true
    }

    fn geo(&self, pw: usize, ph: usize) -> Geo {
        let w = WIDTH.min(pw);
        let cols = (w.saturating_sub(2) / 3).max(1);
        let n = self.scene.palette.len() + 1; // (the last square: +)
        let all = n.div_ceil(cols);
        let room = ph.saturating_sub(self.mat_rows().len() + 6).clamp(1, 8);
        let rows = all.min(room);
        let first = (self.mat / cols).saturating_sub(rows / 2).min(all - rows) * cols;
        Geo { x: pw - w, w, cols, first, rows, props: 2 + rows + 1 }
    }

    pub(crate) fn material_panel(&self, g: &mut Grid, x0: usize, pw: usize, ph: usize) {
        let geo = self.geo(pw, ph);
        let (px, w) = (x0 + geo.x, geo.w);
        let pal = &self.scene.palette;
        let m = &pal[self.mat];
        let put = |g: &mut Grid, x: usize, y: usize, s: &str, fg: [u8; 3], bg: [u8; 3]| {
            g.text(x, y, s, fg, bg, s.chars().count());
        };
        g.fill(px, 0, w, ph, PANEL);
        put(g, px + 1, 0, "◉", if self.hud.pick { TEAL } else { TEXT }, PANEL);
        put(g, px + 4, 0, &m.name.chars().take(w.saturating_sub(12)).collect::<String>(), TEXT, PANEL);
        put(g, px + w - 6, 0, "+", TEXT, PANEL);
        put(g, px + w - 2, 0, "✕", TEXT, PANEL);
        for k in 0..geo.rows * geo.cols {
            let i = geo.first + k;
            let (x, y) = (px + 1 + (k % geo.cols) * 3, 2 + k / geo.cols);
            if i == pal.len() {
                put(g, x, y, "+ ", DIM, PANEL);
            }
            let Some(p) = pal.get(i) else { break };
            let c = p.rgb();
            let ink = crate::hud::ink(c);
            for d in 0..2 {
                g.set(x + d, y, Cell { fg: ink, bg: c, ch: if i == self.mat { ['▸', '◂'][d] } else { ' ' }, bold: true });
            }
        }
        for (k, r) in self.mat_rows().into_iter().enumerate() {
            let y = geo.props + k;
            if y + 2 >= ph {
                break;
            }
            let bg = if k == self.prop { LIT } else { PANEL };
            g.fill(px, y, w, 1, bg);
            let on = self.row_on(r);
            let (t, text) = self.row_value(r);
            put(g, px + 1, y, r.label(), if k == self.prop { TEXT } else { DIM }, bg);
            if r.toggles() {
                put(g, px + 9, y, if on { "■" } else { "□" }, if on { TEAL } else { DIM }, bg);
            }
            if r == Row::Shader {
                put(g, px + 9, y, "‹", TEXT, bg);
                put(g, px + 11, y, &text, if m.proc().is_some() { TEAL } else { TEXT }, bg);
                put(g, px + w - 2, y, "›", TEXT, bg);
                continue;
            }
            if r == Row::Frame {
                continue;
            }
            let (bx, bw) = bar(w);
            let at = (t.clamp(0.0, 1.0) * (bw - 1) as f64).round() as usize;
            for i in 0..bw {
                let fg = match r {
                    Row::Hue => crate::scene::hex_rgb(&hex_of([i as f64 / bw as f64 * 360.0, 0.75, 0.9])),
                    _ if i <= at && on && t > 0.0 => [230, 196, 120],
                    _ => OFF,
                };
                let (ch, fg) = if i == at { ('●', if on { TEXT } else { DIM }) } else { ('─', fg) };
                g.set(px + bx + i, y, Cell { fg, bg, ch, bold: true });
            }
            put(g, px + bx + bw + 1, y, &text.chars().take(8).collect::<String>(), if on { TEXT } else { DIM }, bg);
        }
        if ph > geo.props + self.mat_rows().len() + 2 {
            put(g, px + 1, ph - 1, "↑↓ material · Tab ←→ value · Esc", DIM, PANEL);
        }
    }

    /// The pointer on the panel (cells of the whole grid); true: the panel took it.
    pub(crate) fn panel_mouse(&mut self, b: u32, x: usize, y: usize, release: bool) -> bool {
        let (x0, _, pw, ph) = self.pic_rect;
        let (motion, wheel, button) = (b & 32 != 0, b & 64 != 0, b & 3);
        let geo = self.geo(pw, ph);
        let px = x as f64 - (x0 + geo.x) as f64;
        let (bx, bw) = bar(geo.w);
        let fx = self.fine.filter(|_| self.gpu).map(|f| f.0 - (x0 + geo.x) as f64).unwrap_or(px + 0.5);
        let place = (fx - bx as f64 - 0.5) / (bw - 1) as f64;
        if let Some(r) = self.hud.slide {
            if release || (motion && button == 3) {
                self.hud.slide = None;
            } else {
                self.row_set(r, place);
            }
            return true;
        }
        if self.panel_w() == 0 || self.drag.is_some() || px < 0.0 {
            return false;
        }
        let px = px as usize;
        let rows = self.mat_rows();
        if wheel {
            let n = self.scene.palette.len();
            self.mat = if button == 0 { self.mat + n - 1 } else { self.mat + 1 } % n;
            return true;
        }
        if motion || release || button != 0 {
            return true;
        }
        if y == 0 {
            match px {
                0..=2 => self.pipette(),
                _ if px >= geo.w - 3 => self.palette_open = false,
                _ if px >= geo.w - 7 => self.mat_copy(),
                _ => {}
            }
        } else if y >= 2 && y < 2 + geo.rows && px >= 1 {
            let i = geo.first + (y - 2) * geo.cols + ((px - 1) / 3).min(geo.cols - 1);
            if i == self.scene.palette.len() {
                self.mat_copy();
            } else {
                self.swatch_tap(i);
            }
        } else if let Some(&r) = y.checked_sub(geo.props).and_then(|k| rows.get(k)) {
            self.prop = y - geo.props;
            if r == Row::Shader {
                self.shader_step(if px < geo.w / 2 { -1 } else { 1 });
            } else if r.toggles() && (px < bx || r == Row::Frame) {
                self.row_toggle(r);
            } else if px >= bx {
                self.push_undo();
                self.hud.slide = Some(r);
                self.row_set(r, place);
            }
        }
        true
    }

    pub(crate) fn palette_key(&mut self, k: Key) -> bool {
        let n = self.scene.palette.len();
        let rows = self.mat_rows();
        self.prop = self.prop.min(rows.len() - 1);
        match k {
            Key::Up => self.mat = (self.mat + n - 1) % n,
            Key::Down => self.mat = (self.mat + 1) % n,
            Key::Tab => self.prop = (self.prop + 1) % rows.len(),
            Key::BackTab => self.prop = (self.prop + rows.len() - 1) % rows.len(),
            Key::Left | Key::Right | Key::ShiftLeft | Key::ShiftRight => {
                let up = matches!(k, Key::Right | Key::ShiftRight);
                let far = matches!(k, Key::ShiftLeft | Key::ShiftRight);
                let r = rows[self.prop];
                match r {
                    Row::Shader => self.shader_step(if up { 1 } else { -1 }),
                    Row::Frame => self.row_toggle(r),
                    _ => {
                        let step = match r {
                            Row::Wall => if far { 0.1 } else { 0.02 },
                            Row::Seed => if far { 10.0 / 99.0 } else { 1.0 / 99.0 },
                            Row::Hue | Row::Scale | Row::Edge => if far { 0.1 } else { 0.02 },
                            _ => if far { 0.25 } else { 0.05 },
                        };
                        let t = self.row_value(r).0;
                        self.push_undo();
                        if r == Row::Wall && t == 0.0 && up {
                            // (from none it starts at 1 cm)
                            self.scene.palette[self.mat].thick = 0.01;
                        } else {
                            self.row_set(r, t + if up { step } else { -step });
                        }
                    }
                }
            }
            Key::Enter if self.edit.as_ref().is_some_and(|e| !e.sel.is_empty(e.mode)) => self.paint_picked(),
            Key::Enter => self.paint(false),
            Key::Esc | Key::Char('p') => self.palette_open = false,
            _ => return false,
        }
        self.dirty = true;
        true
    }
}

/// The sliders: where they start in the panel and how long they are.
fn bar(w: usize) -> (usize, usize) {
    (11, w.saturating_sub(21).max(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_go_there_and_back() {
        for c in ["#c8643c", "#000000", "#ffffff", "#12ab9f", "#0000ff", "#7f7f7f"] {
            assert_eq!(hex_of(hsv_of(crate::scene::hex_rgb(c))), c);
        }
    }

    #[test]
    fn the_panel_is_worked_with_the_pointer_and_p_mode_paints() {
        let mut a = App::new(crate::app::load_scene("globe").unwrap(), crate::store::Store::open(None));
        a.command("/hud on");
        a.draw(120, 44);
        a.key(Key::Char('p'));
        a.draw(120, 44);
        let geo = a.geo(120, 44);
        // the rough slider dragged to its end, one undo step
        let y = geo.props + a.mat_rows().iter().position(|r| *r == Row::Rough).unwrap();
        let (bx, bw) = bar(geo.w);
        a.mouse_ev(0, geo.x + bx, y, false);
        assert_eq!(a.scene.palette[a.mat].rough, 0.0);
        a.mouse_ev(32, geo.x + bx + bw - 1, y, false);
        a.mouse_ev(0, geo.x + bx + bw - 1, y, true);
        assert_eq!(a.scene.palette[a.mat].rough, 1.0);
        a.undo();
        assert!(a.scene.palette[a.mat].rough < 1.0);
        // the shader's ›: rust, and its rows come
        let y = geo.props + a.mat_rows().iter().position(|r| *r == Row::Shader).unwrap();
        a.mouse_ev(0, geo.x + geo.w - 2, y, false);
        a.mouse_ev(0, geo.x + geo.w - 2, y, true);
        assert_eq!(a.scene.palette[a.mat].proc().unwrap().name(), "rust");
        assert!(a.mat_rows().contains(&Row::Edge));
        // a square: P mode; a click on the globe paints that face, Esc ends the mode (and not the panel)
        let i = if a.mat == 0 { 1 } else { 0 };
        let geo = a.geo(120, 44);
        a.mouse_ev(0, geo.x + 1 + (i % geo.cols) * 3, 2 + i / geo.cols, false);
        a.mouse_ev(0, geo.x + 1 + (i % geo.cols) * 3, 2 + i / geo.cols, true);
        assert!(a.hud.paint && a.mat == i);
        let name = a.scene.palette[i].name.clone();
        let count = |a: &App| a.scene.objects.iter().flat_map(|o| &o.mesh.faces).filter(|f| f.mat.as_deref() == Some(&name)).count();
        let n = count(&a);
        a.mouse_ev(35, 58, 20, false);
        a.mouse_ev(0, 58, 20, false);
        a.mouse_ev(0, 58, 20, true);
        assert_ne!(count(&a), n);
        a.key(Key::Esc);
        assert!(!a.hud.paint && a.palette_open);
    }
}
