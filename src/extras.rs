// Spider Paint's smaller tools: the ruler (K), the freeze (;), a model of the scene taken up as the brush (Shift+M), the exact
// distance along an arrow of the gizmo (a double click on it: /by 2m, /by ++ 2m x 3), and commands: /ruler /freeze /light /glow
// /go /add /png /clear /drive-starship /palette /ver.
use crate::app::{App, Line, Tgt};
use crate::gizmo::{turn, Handle};
use crate::math::*;
use crate::mesh::Mesh;
use crate::render::{Camera, Image};
use crate::scene::Object;
use crate::term::{Cell, Grid, Key};
use crate::thick::parse_length;

const ROD: [u8; 3] = [255, 212, 59];
const DIMS: [u8; 3] = [116, 192, 252];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    End(usize),
    Rod,
}

/// The ruler: its ends, and what is dragged (the part, where from in the picture, the ends then).
#[derive(Clone, Debug)]
pub struct Ruler {
    pub ends: [V3; 2],
    pub drag: Option<(Part, (f64, f64), [V3; 2])>,
}

/// What /by does: along a line, longer along a line, round it (degrees); from the gizmo's handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    Move(V3),
    Size(V3),
    Turn(V3),
}

/// A round step (1 2 5 times a power of ten) at least x long.
fn nice(x: f64) -> f64 {
    let p = 10f64.powf(x.log10().floor());
    let m = x / p;
    p * if m <= 1.0 { 1.0 } else if m <= 2.0 { 2.0 } else if m <= 5.0 { 5.0 } else { 10.0 }
}
fn trimmed(v: f64) -> String {
    let s = if v >= 100.0 { format!("{v:.0}") } else if v >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}
/// A length as it reads: mm, cm, m or km.
pub fn length(d: f64) -> String {
    let (k, u) = if d < 0.01 { (1000.0, "mm") } else if d < 1.0 { (100.0, "cm") } else if d < 1000.0 { (1.0, "m") } else { (0.001, "km") };
    format!("{} {u}", trimmed(d * k))
}

/// "2", "-5cm", "++ 2m x 3": (copies, or 0: the model itself; the amount in metres, a factor or degrees)
fn parse_by(arg: &str) -> Option<(usize, f64)> {
    let a = arg.trim().to_lowercase().replace('×', "x");
    let copy = a.starts_with("++");
    let a = a.trim_start_matches("++").trim();
    let (a, n) = match a.rsplit_once('x') {
        Some((d, n)) => (d.trim(), n.trim().parse::<usize>().ok().filter(|n| (1..=500).contains(n))?),
        None => (a, 1),
    };
    let (sign, a) = a.strip_prefix('-').map(|r| (-1.0, r)).unwrap_or((1.0, a));
    let a = a.trim_end_matches('°').replace(' ', "");
    let v = a.parse::<f64>().ok().or_else(|| parse_length(&a)).filter(|v| v.is_finite())?;
    Some((if copy { n } else { 0 }, sign * v))
}

impl App {
    /// Cells of the picture to its pixels.
    fn px_per_cell(&self) -> f64 {
        if self.gpu { self.pick_scale.max(1) as f64 } else { 1.0 }
    }

    // ---- the ruler

    pub fn ruler_command(&mut self, arg: &str) {
        let on = match arg.trim() {
            "on" => true,
            "off" => false,
            _ => self.ruler.is_none(),
        };
        self.dirty = true;
        if !on {
            self.ruler = None;
            return self.note("ruler off");
        }
        let Some(fr) = self.frame.as_ref() else { return };
        let (at, up) = self.drop_point();
        let stuck = self.aim_hit().is_some_and(|h| h.0 >= 0);
        let (r, _, _) = self.cam.basis();
        // the other end: about a quarter of the view to the right, along the surface
        let right = if stuck { norm(sub(r, mul(up, dot(r, up)))) } else { r };
        let (a, b) = (fr.cam.project(at), fr.cam.project(add(at, right)));
        let px = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let l = if px > 1e-9 && a.2 > 0.0 { nice(fr.img.w as f64 / 8.0 / px) } else { 1.0 };
        self.ruler = Some(Ruler { ends: [at, add(at, mul(right, l))], drag: None });
        self.note(format!("ruler: {} · drag an end (it sticks to surfaces) or the rod · K or Esc puts it away", length(l)));
    }

    fn ruler_pick(&self, p: (f64, f64)) -> Option<Part> {
        let (r, fr) = (self.ruler.as_ref()?, self.frame.as_ref()?);
        let s = self.px_per_cell();
        let [a, b] = r.ends.map(|e| fr.cam.project(e));
        let near = |x: f64, y: f64| ((p.0 - x).powi(2) + (p.1 - y).powi(2)).sqrt();
        for (i, e) in [a, b].iter().enumerate() {
            if e.2 > 0.0 && near(e.0, e.1) < 2.0 * s {
                return Some(Part::End(i));
            }
        }
        if a.2 <= 0.0 || b.2 <= 0.0 {
            return None;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        (near(a.0 + dx * t, a.1 + dy * t) < 1.2 * s).then_some(Part::Rod)
    }

    /// The pointer on the ruler; true: it took it.
    pub(crate) fn ruler_mouse(&mut self, b: u32, release: bool) -> bool {
        if self.ruler.is_none() || b & 64 != 0 {
            return false;
        }
        let Some(p) = self.aim_px().map(|(x, y)| (x as f64 + 0.5, y as f64 + 0.5)) else { return false };
        let motion = b & 32 != 0;
        let held = self.ruler.as_ref().and_then(|r| r.drag);
        self.dirty = true;
        match held {
            None => {
                if motion || release || b & 3 != 0 {
                    return false;
                }
                let Some(part) = self.ruler_pick(p) else { return false };
                let r = self.ruler.as_mut().unwrap();
                r.drag = Some((part, p, r.ends));
            }
            Some(_) if release || (motion && b & 3 == 3) => {
                let r = self.ruler.as_mut().unwrap();
                r.drag = None;
                let l = length(len(sub(r.ends[1], r.ends[0])));
                self.note(format!("ruler: {l}"));
            }
            Some((part, m0, ends)) => {
                let on = self.aim_hit().filter(|h| h.0 >= 0).map(|h| h.2);
                let Some(cam) = self.frame.as_ref().map(|f| f.cam) else { return true };
                // across the view, as deep as the point is
                let shift = |e: V3| {
                    let depth = dot(sub(e, cam.eye), cam.f);
                    let at = |q: (f64, f64)| {
                        let ray = cam.ray(q.0, q.1);
                        mul(ray, depth / dot(ray, cam.f).max(1e-9))
                    };
                    sub(at(p), at(m0))
                };
                let r = self.ruler.as_mut().unwrap();
                match part {
                    Part::End(i) => r.ends[i] = on.unwrap_or_else(|| add(ends[i], shift(ends[i]))),
                    Part::Rod => {
                        let by = shift(mul(add(ends[0], ends[1]), 0.5));
                        r.ends = ends.map(|e| add(e, by));
                    }
                }
            }
        }
        true
    }

    /// The rod with its ticks (the major ones where the numbers are).
    pub(crate) fn ruler_marks(&self, img: &mut Image, cam: &Camera, k: f64) {
        let Some(r) = self.ruler.as_ref() else { return };
        let Some((step, up)) = self.ruler_scale(cam, k) else { return };
        let [a, b] = r.ends;
        let l = len(sub(b, a));
        let z = cam.near * 1.0001;
        let seg = |img: &mut Image, p: (f64, f64), q: (f64, f64)| crate::view::line(img, (p.0, p.1, z), (q.0, q.1, z), ROD, false);
        let at = |d: f64| {
            let p = cam.project(lerp(a, b, d / l));
            (p.0, p.1)
        };
        seg(img, at(0.0), at(l));
        let small = step / 5.0;
        for i in 0..=((l / small) as usize).min(2000) {
            let p = at(i as f64 * small);
            let h = if i % 5 == 0 { 2.2 } else { 1.0 } * k;
            seg(img, p, (p.0 + up.0 * h, p.1 + up.1 * h));
        }
        for e in [at(0.0), at(l)] {
            for i in 0..16 {
                let t = |i: usize| i as f64 / 16.0 * std::f64::consts::TAU;
                let c = |i: usize| (e.0 + 0.9 * k * t(i).cos(), e.1 + 0.9 * k * t(i).sin());
                seg(img, c(i), c(i + 1));
            }
        }
    }

    /// The ruler's major step and the side of the rod that is up on the screen; `k`: pixels a cell.
    fn ruler_scale(&self, cam: &Camera, k: f64) -> Option<(f64, (f64, f64))> {
        let r = self.ruler.as_ref()?;
        let [a, b] = r.ends.map(|e| cam.project(e));
        let l = len(sub(r.ends[1], r.ends[0]));
        if a.2 <= 0.0 || b.2 <= 0.0 || l <= 0.0 {
            return None;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let sl = (dx * dx + dy * dy).sqrt().max(1e-6);
        let n = (-dy / sl, dx / sl);
        let up = if n.1 > 0.0 { (-n.0, -n.1) } else { n };
        Some((nice(l * (9.0 * k / sl).min(1.0)), up))
    }

    /// The ruler's numbers and length in the cells, and with a target its size.
    pub(crate) fn ruler_text(&self, g: &mut Grid, x0: usize) {
        let (Some(r), Some(fr)) = (self.ruler.as_ref(), self.frame.as_ref()) else { return };
        if self.help_on || self.picker.is_some() {
            return;
        }
        let k = self.px_per_cell();
        let (cam, w, h) = (&fr.cam, g.w, g.h);
        let put = |g: &mut Grid, x: f64, y: f64, s: &str, fg: [u8; 3]| {
            let x = (x / k - s.chars().count() as f64 / 2.0).round();
            let y = (y / k / 2.0).floor();
            for (i, ch) in s.chars().enumerate() {
                let cx = x0 as f64 + x + i as f64;
                if cx >= x0 as f64 && y >= 0.0 && (cx as usize) < w && (y as usize) < h {
                    let (cx, y) = (cx as usize, y as usize);
                    let bg = if self.gpu { crate::hud::CLEAR } else { g.get(cx, y).bg };
                    g.set(cx, y, Cell { fg, bg, ch, bold: true });
                }
            }
        };
        if let Some((step, up)) = self.ruler_scale(cam, k) {
            let [a, b] = r.ends;
            let l = len(sub(b, a));
            let (f, unit) = if step < 0.01 { (1000.0, "mm") } else if step < 1.0 { (100.0, "cm") } else if step < 1000.0 { (1.0, "m") } else { (0.001, "km") };
            for i in 0..=((l / step + 1e-6) as usize).min(200) {
                let p = cam.project(lerp(a, b, i as f64 * step / l));
                let s = if i == 0 { unit.to_string() } else { trimmed(i as f64 * step * f) };
                put(g, p.0 + up.0 * 4.0 * k, p.1 + up.1 * 4.0 * k, &s, ROD);
            }
            let m = cam.project(mul(add(a, b), 0.5));
            put(g, m.0 - up.0 * 3.0 * k, m.1 - up.1 * 3.0 * k, &format!(" {} ", length(l)), ROD);
        }
        // the target's size, on three edges of its box
        if let Some(bb) = self.target.and_then(|t| if let Tgt::Obj(i) = t { self.unit_bounds(i) } else { None }) {
            let c = mul(add(bb.min, bb.max), 0.5);
            for (ax, name) in ["x", "y", "z"].iter().enumerate() {
                let mut p = bb.min.map(|_| 0.0);
                for j in 0..3 {
                    // (the edge on the eye's side, the lower one)
                    p[j] = if j == ax { c[j] } else if j == 1 || cam.eye[j] < c[j] { bb.min[j] } else { bb.max[j] };
                }
                let q = cam.project(p);
                if q.2 > 0.0 {
                    put(g, q.0, q.1, &format!("{name} {}", length(bb.max[ax] - bb.min[ax])), DIMS);
                }
            }
        }
    }

    // ---- the freeze

    pub fn freeze(&mut self, on: bool) {
        self.frozen = on;
        if on {
            self.vel = [0.0; 3];
            if let Some(s) = self.ship.as_mut() {
                s.stop();
            }
        }
        self.note(if on { "frozen: everything stands still (; again: it goes on)" } else { "it goes on" });
    }

    // ---- the brush from the scene (Shift+M)

    pub fn take_brush(&mut self) {
        let Some(i) = self.aim_obj().filter(|&i| self.in_scope(i)) else {
            self.brush = None;
            return self.note("M puts a prism down again");
        };
        let unit = self.unit_of(i);
        let Some(b) = self.bounds_of(&unit) else { return };
        let foot = [b.center[0], b.min[1], b.center[2]];
        let objs: Vec<Object> = unit
            .iter()
            .map(|&i| {
                let mut o = self.scene.objects[i].clone();
                o.mesh.translate(mul(foot, -1.0));
                o
            })
            .collect();
        let name = self.unit_name(i);
        self.imported = Some((objs, vec![], name.clone()));
        self.brush = Some("import:last".into());
        self.note(format!("M puts down copies of {name} (Shift+M over nothing: the prism)"));
    }

    // ---- the exact distance (a double click on an arrow or a ring of the gizmo)

    pub(crate) fn by_handle(&mut self, h: Handle) -> bool {
        let Some(g) = self.gg.as_ref() else { return false };
        let ax = if g.local { g.ax } else { [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] };
        let by = match h {
            Handle::FAxis(k) if g.shape => By::Size(ax[k % 3]),
            Handle::FAxis(k) => By::Move(mul(ax[k % 3], if k < 3 { 1.0 } else { -1.0 })),
            Handle::FRing(k) => By::Turn(ax[k % 3]),
            Handle::Arrow(k) => By::Move(g.axis(k)),
            Handle::Ring => By::Turn(g.n),
            _ => return false,
        };
        self.by = Some(by);
        self.line = Line::Prompt { text: "/by ".into(), hist: None };
        self.dirty = true;
        true
    }

    pub fn by_command(&mut self, arg: &str) {
        let Some(g) = self.gg.clone() else { return self.note("/by: G puts the gizmo on a model, a double click on its arrow opens this box") };
        let by = self.by.unwrap_or(By::Move(if g.free { g.ax[0] } else { g.u }));
        let Some((copies, v)) = parse_by(arg).filter(|x| x.1 != 0.0) else {
            return self.note(match by {
                By::Move(_) => "/by 2 · 5cm · -1.5m · ++ 2m (a copy) · ++ 2m x 3 (three copies)",
                By::Size(_) => "/by 1.5 (times as long along that line)",
                By::Turn(_) => "/by 45 (degrees)",
            });
        };
        if matches!(by, By::Size(_)) && v <= 0.0 {
            return self.note("/by 1.5 (times as long along that line)");
        }
        self.push_undo();
        let c = if g.free { g.c } else { g.f };
        for _ in 0..copies.max(1) {
            if copies > 0 {
                self.gg_copy();
            }
            let origs = self.gg_meshes();
            match by {
                By::Move(a) => {
                    let d = mul(a, v);
                    self.gg_set(&origs, |p| add(p, d));
                    if let Some(g) = self.gg.as_mut() {
                        (g.c, g.f) = (add(g.c, d), add(g.f, d));
                    }
                }
                By::Size(a) => self.gg_set(&origs, |p| add(p, mul(a, dot(sub(p, c), a) * (v - 1.0)))),
                By::Turn(a) => {
                    let t = v * DEG;
                    self.gg_set(&origs, |p| add(c, turn(sub(p, c), a, t)));
                    if let Some(g) = self.gg.as_mut() {
                        g.ax = g.ax.map(|x| turn(x, a, t));
                        g.u = turn(g.u, a, t);
                    }
                }
            }
        }
        self.dirty = true;
        let what = match by {
            By::Move(_) => length(v.abs()),
            By::Size(_) => format!("× {v}"),
            By::Turn(_) => format!("{v}°"),
        };
        self.note(match copies {
            0 => what,
            1 => format!("a copy {what} further"),
            n => format!("{n} copies, {what} apart"),
        });
    }

    // ---- the commands

    /// The commands of this file; true: it was one of them.
    pub(crate) fn extra_command(&mut self, cmd: &str, arg: &str) -> bool {
        let arg = arg.trim();
        let flip = |now: bool| match arg {
            "on" => true,
            "off" => false,
            _ => !now,
        };
        match cmd {
            "ruler" => self.ruler_command(arg),
            "freeze" => self.freeze(flip(self.frozen)),
            "light" => {
                self.scene.light = flip(self.scene.light);
                self.note(if self.scene.light { "light on" } else { "light off: only what glows shows" });
            }
            "glow" => {
                self.scene.glow = flip(self.scene.glow);
                self.note(if self.scene.glow { "glow on: emitting faces light what is near them" } else { "glow off" });
            }
            "palette" => {
                self.palette_open = flip(self.palette_open);
                self.dirty = true;
            }
            "by" => self.by_command(arg),
            "clear" => self.vv_command("clear"),
            "drive-starship" | "starship" => self.command("/vehicle starship"),
            "ver" | "version" => self.note(format!("spi3derr {}", env!("CARGO_PKG_VERSION"))),
            "go" => self.go_command(arg),
            "add" => self.add_command(arg),
            "png" => self.png_command(arg),
            _ => return false,
        }
        true
    }

    /// /go name: a target; /go x y z: the camera flies there.
    fn go_command(&mut self, arg: &str) {
        let v: Vec<f64> = arg.split([' ', ',']).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).filter(|v: &f64| v.is_finite()).collect();
        if let [x, y, z] = v[..] {
            self.target = None;
            self.pin = None;
            self.vel = [0.0; 3];
            self.cam.eye = [x, y, z];
            self.dirty = true;
            return self.note(format!("at {x} {y} {z}"));
        }
        if arg.is_empty() {
            return self.note("/go name (a target) · /go x y z (a place)");
        }
        self.find(arg);
    }

    /// /add prism · box · cylinder · cone · pyramid · sphere [size]: at the cross, in the current material, with the gizmo.
    fn add_command(&mut self, arg: &str) {
        let mut w = arg.split_whitespace();
        let kind = w.next().unwrap_or("").to_lowercase();
        let s = w.next().and_then(parse_length).filter(|s| *s > 0.0).unwrap_or(1.0);
        let mesh = match kind.as_str() {
            "box" | "cube" => Mesh::cube([s; 3], [0.0, s / 2.0, 0.0], "", ""),
            "prism" => crate::proc::cone([0.0; 3], s / 2.0, s / 2.0, s, 6),
            "cylinder" => crate::proc::cone([0.0; 3], s / 2.0, s / 2.0, s, 32),
            "cone" => crate::proc::cone([0.0; 3], s / 2.0, 0.0, s, 32),
            "pyramid" => crate::proc::cone([0.0; 3], s * std::f64::consts::FRAC_1_SQRT_2, 0.0, s, 4),
            "sphere" | "ball" => crate::proc::ball([0.0, s / 2.0, 0.0], [s / 2.0; 3], 16),
            _ => return self.note("/add prism · box · cylinder · cone · pyramid · sphere, then a size if not 1 m: /add cone 2.5"),
        };
        let mut o = Object::new(&kind, mesh);
        let m = self.scene.palette[self.mat].clone();
        for f in &mut o.mesh.faces {
            (f.mat, f.color) = (Some(m.name.clone()), Some(m.color.clone()));
        }
        self.imported = Some((vec![o], vec![], kind.clone()));
        self.brush = Some("import:last".into());
        self.put_brush();
        if !self.scene.objects.is_empty() {
            self.gg_on(self.scene.objects.len() - 1);
        }
        self.note(format!("{kind} put down in {} · the gizmo moves it · M puts down more", m.name));
    }

    /// /png [width] [file]: the picture of the view.
    fn png_command(&mut self, arg: &str) {
        let (nums, names): (Vec<&str>, Vec<&str>) = arg.split_whitespace().partition(|w| w.parse::<f64>().is_ok());
        let w = nums.first().and_then(|n| n.parse::<f64>().ok()).unwrap_or(1600.0).clamp(64.0, 4096.0) as usize;
        let (_, _, pw, ph) = self.pic_rect;
        let h = if pw > 0 { (w * ph * 2 / pw).clamp(32, 4096) } else { w * 2 / 3 };
        let base = if names.is_empty() { self.scene.name.replace([' ', '/'], "-") } else { names.join("-") };
        let mut path = format!("{}.png", base.trim_end_matches(".png"));
        if names.is_empty() {
            // (a name of its own is not written over)
            let mut n = 2;
            while std::path::Path::new(&path).exists() {
                path = format!("{base}-{n}.png");
                n += 1;
            }
        }
        let png = crate::mcp::picture(self, w, h);
        self.note(match std::fs::write(&path, &png) {
            Ok(()) => format!("saved {path} ({w} × {h}, {} kB)", png.len() / 1024),
            Err(e) => format!("{path}: {e}"),
        });
    }

    /// The keys of this file; true: it was one of them.
    pub(crate) fn extra_key(&mut self, k: Key) -> bool {
        match k {
            Key::Char('k') => self.ruler_command(""),
            Key::Char('M') => self.take_brush(),
            Key::Char('e') => self.command("/edges"),
            // , : the material of the surface under the cross, in the panel
            Key::Char(',') => {
                self.pick_material();
                self.palette_open = true;
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut a = App::new(crate::app::load_scene("globe").unwrap(), crate::store::Store::open(None));
        a.draw(120, 40);
        a
    }

    #[test]
    fn amounts_read() {
        assert_eq!(parse_by("2"), Some((0, 2.0)));
        assert_eq!(parse_by("-5cm"), Some((0, -0.05)));
        assert_eq!(parse_by("++ 2m"), Some((1, 2.0)));
        assert_eq!(parse_by("++ 2m x 3"), Some((3, 2.0)));
        assert_eq!(parse_by("wide"), None);
        assert_eq!((length(0.05), length(1.5), length(2500.0)), ("5 cm".into(), "1.5 m".into(), "2.5 km".into()));
        assert_eq!((nice(0.3), nice(7.0)), (0.5, 10.0));
    }

    #[test]
    fn the_ruler_comes_is_dragged_and_goes() {
        let mut a = app();
        a.key(Key::Char('k'));
        a.draw(120, 40);
        let ends = a.ruler.as_ref().unwrap().ends;
        let p = a.frame.as_ref().unwrap().cam.project(ends[1]);
        let (x, y) = (p.0 as usize, p.1 as usize / 2);
        a.mouse_ev(35, x, y, false);
        a.mouse_ev(0, x, y, false);
        assert!(a.ruler.as_ref().unwrap().drag.is_some());
        a.mouse_ev(32, x + 6, y - 4, false);
        a.mouse_ev(0, x + 6, y - 4, true);
        let now = a.ruler.as_ref().unwrap();
        assert!(now.drag.is_none() && now.ends[0] == ends[0] && now.ends[1] != ends[1]);
        a.key(Key::Esc);
        assert!(a.ruler.is_none());
    }

    #[test]
    fn exact_steps_copies_and_the_freeze() {
        let mut a = app();
        a.command("/new");
        a.draw(120, 40);
        a.command("/add box 2");
        assert_eq!(a.scene.objects.len(), 1);
        let x0 = a.scene.objects[0].mesh.bounds().center;
        a.by = Some(By::Move([1.0, 0.0, 0.0]));
        a.command("/by 5cm");
        assert!((a.scene.objects[0].mesh.bounds().center[0] - x0[0] - 0.05).abs() < 1e-9);
        a.command("/by ++ 3m x 3");
        assert_eq!(a.scene.objects.len(), 4);
        assert!((a.scene.objects[3].mesh.bounds().center[0] - x0[0] - 9.05).abs() < 1e-9);
        a.undo();
        assert_eq!(a.scene.objects.len(), 1);
        // frozen nothing flies
        a.gg_off();
        a.key(Key::Char(';'));
        assert!(a.frozen);
        a.key(Key::Char('w'));
        let eye = a.cam.eye;
        a.tick(0.5);
        assert_eq!(a.cam.eye, eye);
        a.last_key = None;
        a.key(Key::Char(';'));
        a.tick(0.5);
        assert_ne!(a.cam.eye, eye);
    }

    #[test]
    fn shift_m_takes_a_model_up_and_m_puts_down_more() {
        let mut a = app();
        let n = a.scene.objects.len();
        a.key(Key::Char('M'));
        assert_eq!(a.brush.as_deref(), Some("import:last"));
        a.key(Key::Char('m'));
        assert!(a.scene.objects.len() > n);
        a.command("/new");
        a.draw(120, 40);
        a.key(Key::Char('M'));
        assert!(a.brush.is_none());
    }
}
