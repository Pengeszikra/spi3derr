// The gg gizmo, from Spider Paint / Spider-Diorama: a model standing on a surface, handled with the pointer, without keys.
// G G (two quick G) puts it on the model under the cross. It sits on the model's foot (where it stands on the surface
// below it, its up the surface's up there):
//   - the ring round the foot on the surface: drag along it to turn the model round the up (15° steps)
//   - the four arrows: drag to move along that line, the foot following the surface under it (up and down a slope)
//   - the dot in the middle (the foot): drag to slide it over the surface under the pointer (the up follows it)
//   - a dashed line up to a small circle: ▲ ▼ size it (a click: one step, a drag: freely); the circle's four arrows lean
//     it round its foot (a click: 5°)
// Alt + dragging an arrow or the dot drags a copy (the original stays); Ctrl+D puts a copy beside it on the surface and the
// gizmo goes onto the copy. Every drag is one undo step. Esc or Enter takes the gizmo off.
//
// The FREE gizmo (\ or ű switches between the two; G G puts on the one chosen last) does not stick to a surface: it sits in
// the middle of the model, with six arrows along the model's own axes (/gg global, [local]: the world's X Y Z instead).
//   - move (g): an arrow moves the model along its line, the dot in the plane of the picture
//   - turn + size (' or á): the rings turn it round an axis (15° steps), an arrow sizes it along its line (with the world's
//     axes: along X, Y or Z), the dot sizes it evenly
// x, y (and [Z]) keep the dot's drag to that axis; [+] or Ctrl+D puts a copy beside it; Alt + a move drags a copy.
// W A S D, the arrow keys, R and F stay the flight's.
use crate::app::App;
use crate::math::*;
use crate::mesh::Mesh;
use crate::render::{Camera, Image};
use crate::term::Key;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Ring,
    /// 0..4: +u, +w, -u, -w
    Arrow(usize),
    Dot,
    Grow,
    Shrink,
    /// 0..4 as the arrows
    Lean(usize),
    /// the free gizmo: an arrow (0 1 2: along the axes, 3 4 5: against them), a ring round an axis, the dot in the middle
    FAxis(usize),
    FRing(usize),
    FDot,
}

#[derive(Clone, Debug)]
pub struct Drag {
    pub handle: Handle,
    pub m0: (f64, f64),
    pub moved: bool,
    /// the model as it was: every object of it (aligned with Gg.objs)
    pub origs: Vec<Mesh>,
    pub f0: V3,
    pub n0: V3,
    pub u0: V3,
    /// the free gizmo: the middle, the model's axes and the gizmo's size as the drag began
    pub c0: V3,
    pub ax0: [V3; 3],
    pub r0: f64,
}

#[derive(Clone, Debug)]
pub struct Gg {
    /// the model: the object the gizmo was put on, and every object handled with it (its whole group; itself alone otherwise)
    pub obj: usize,
    pub objs: Vec<usize>,
    /// the foot, the up there, an axis on the surface (turns with the model)
    pub f: V3,
    pub n: V3,
    pub u: V3,
    pub drag: Option<Drag>,
    /// the free gizmo (it does not stick to a surface): the model's middle and its own axes (they turn with it)
    pub free: bool,
    pub c: V3,
    pub ax: [V3; 3],
    /// the free gizmo: the model's own axes (or the world's), its tool (move, or turn + size), the axis the dot keeps to
    pub local: bool,
    pub shape: bool,
    pub lock: Option<usize>,
}

/// What the gizmo looks like now: its size on the surface (R), the top circle's middle and radius.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub r: f64,
    pub top: V3,
    pub rt: f64,
}

/// The nearest hit of a ray on the scene's faces (skipping some objects): (object, point, the face's normal, distance).
pub fn ray_scene(objs: &[crate::scene::Object], o: V3, d: V3, skip: &[usize], max: f64) -> Option<(usize, V3, V3, f64)> {
    let d = norm(d);
    let mut best: Option<(usize, V3, V3, f64)> = None;
    for (i, ob) in objs.iter().enumerate() {
        if skip.contains(&i) || ob.ghost || ob.shown().faces.is_empty() {
            continue;
        }
        let ob = ob.shown();
        let b = ob.bounds();
        // the ray against the bounding sphere first
        let oc = sub(b.center, o);
        let t = dot(oc, d);
        let dd = dot(oc, oc) - t * t;
        if dd > b.radius * b.radius * 1.0001 + 1e-12 || t + b.radius < 0.0 {
            continue;
        }
        let p = &ob.positions;
        for f in &ob.faces {
            for k in 1..f.v.len().saturating_sub(1) {
                let (a, bb, c) = (p[f.v[0] as usize], p[f.v[k] as usize], p[f.v[k + 1] as usize]);
                let (e1, e2) = (sub(bb, a), sub(c, a));
                let h = cross(d, e2);
                let det = dot(e1, h);
                if det.abs() < 1e-14 {
                    continue;
                }
                let inv = 1.0 / det;
                let s = sub(o, a);
                let uu = dot(s, h) * inv;
                if !(-1e-9..=1.0 + 1e-9).contains(&uu) {
                    continue;
                }
                let q = cross(s, e1);
                let vv = dot(d, q) * inv;
                if vv < -1e-9 || uu + vv > 1.0 + 1e-9 {
                    continue;
                }
                let tt = dot(e2, q) * inv;
                if tt > 1e-9 && tt <= max && best.as_ref().is_none_or(|x| tt < x.3) {
                    let n = norm(cross(e1, e2));
                    best = Some((i, add(o, mul(d, tt)), n, tt));
                }
            }
        }
    }
    best
}

/// `v` turned round `axis` (through the origin) by `ang`.
pub(crate) fn turn(v: V3, axis: V3, ang: f64) -> V3 {
    rotate_about(v, [0.0; 3], axis, ang)
}

/// The turn taking `a` onto `b` (both unit), as (axis, angle); none when they are the same.
fn turn_between(a: V3, b: V3) -> Option<(V3, f64)> {
    let c = cross(a, b);
    let s = len(c);
    let ang = s.atan2(dot(a, b));
    if ang.abs() < 1e-9 {
        return None;
    }
    let axis = if s < 1e-9 {
        let h = if a[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        norm(cross(a, h))
    } else {
        mul(c, 1.0 / s)
    };
    Some((axis, ang))
}

/// The plane's axis nearest `want`, square to `n`.
pub fn perp(n: V3, want: V3) -> V3 {
    let u = sub(want, mul(n, dot(want, n)));
    if len(u) > 1e-9 {
        return norm(u);
    }
    let h = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    norm(sub(h, mul(n, dot(h, n))))
}

fn dist2(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let l2 = vx * vx + vy * vy;
    let t = if l2 < 1e-9 { 0.0 } else { (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / l2).clamp(0.0, 1.0) };
    dist2(p, (a.0 + vx * t, a.1 + vy * t))
}

impl Gg {
    pub fn w(&self) -> V3 {
        cross(self.n, self.u)
    }
    pub fn axis(&self, k: usize) -> V3 {
        match k % 4 {
            0 => self.u,
            1 => self.w(),
            2 => mul(self.u, -1.0),
            _ => mul(self.w(), -1.0),
        }
    }
}

const INK: [u8; 3] = [255, 216, 168];
const HOT: [u8; 3] = [255, 169, 77];

impl App {
    /// The gizmo's size: from the model's footprint and height, never smaller than a few percent of the picture.
    pub fn gg_shape(&self, cam: &Camera, img_w: usize) -> Option<Shape> {
        let g = self.gg.as_ref()?;
        self.scene.objects.get(g.obj)?;
        let (mut h, mut wide) = (0.0f64, 0.0f64);
        for p in g.objs.iter().filter_map(|&i| self.scene.objects.get(i)).flat_map(|o| o.mesh.positions.iter()) {
            let d = sub(*p, g.f);
            let up = dot(d, g.n);
            h = h.max(up);
            wide = wide.max(len(sub(d, mul(g.n, up))));
        }
        let z = cam.to_view(g.f)[2].max(cam.near);
        let px_per_m = cam.k / z;
        let min_r = img_w as f64 * 0.045 / px_per_m;
        let r = (wide * 1.25).max(h * 0.3).max(min_r);
        // the top circle: small beside a wide model, a little above its top
        let rt = (r * 0.3).min((h * 0.35).max(min_r * 0.5));
        let top = add(g.f, mul(g.n, h * 1.1 + rt * 2.6));
        Some(Shape { r, top, rt })
    }

    /// ▲ ▼ on the picture: past the farthest lean arrow's tip, along the up as it shows on screen (so size and lean never
    /// sit on each other): (▼, ▲, the screen's up there, the triangles' size).
    fn gg_size_px(&self, cam: &Camera, img_w: usize) -> Option<((f64, f64), (f64, f64), (f64, f64), f64)> {
        let g = self.gg.as_ref()?;
        let s = self.gg_shape(cam, img_w)?;
        let (tx, ty, tz) = cam.project(s.top);
        if tz <= cam.near {
            return None;
        }
        let reach = (img_w as f64 * 0.022).max(2.5);
        let eps = cam.to_view(s.top)[2].max(cam.near) * 0.01;
        let (ux, uy, _) = cam.project(add(s.top, mul(g.n, eps)));
        let (mut sx, mut sy) = (ux - tx, uy - ty);
        let l = (sx * sx + sy * sy).sqrt();
        if l > 1e-9 {
            sx /= l;
            sy /= l;
        } else {
            (sx, sy) = (0.0, -1.0);
        }
        let mut far = reach * 2.0;
        for k in 0..4 {
            let (x, y, z) = cam.project(add(s.top, mul(g.axis(k), s.rt * 1.9)));
            if z > cam.near {
                far = far.max(((x - tx).powi(2) + (y - ty).powi(2)).sqrt());
            }
        }
        let at = |d: f64| (tx + sx * d, ty + sy * d);
        Some((at(far + reach * 1.8), at(far + reach * 4.2), (sx, sy), reach * 0.9))
    }

    /// The handles' places on the picture: (handle, screen point) and the ring's polyline.
    fn gg_handles(&self, cam: &Camera, img_w: usize) -> Option<(Vec<(Handle, (f64, f64))>, Vec<(f64, f64)>)> {
        let g = self.gg.as_ref()?;
        let s = self.gg_shape(cam, img_w)?;
        let pr = |p: V3| {
            let (x, y, z) = cam.project(p);
            (z > cam.near).then_some((x, y))
        };
        let mut hs = vec![];
        if let Some(p) = pr(g.f) {
            hs.push((Handle::Dot, p));
        }
        for k in 0..4 {
            if let Some(p) = pr(add(g.f, mul(g.axis(k), s.r * 1.4))) {
                hs.push((Handle::Arrow(k), p));
            }
            if let Some(p) = pr(add(s.top, mul(g.axis(k), s.rt * 1.7))) {
                hs.push((Handle::Lean(k), p));
            }
        }
        if let Some((dn, up, _, _)) = self.gg_size_px(cam, img_w) {
            hs.push((Handle::Shrink, dn));
            hs.push((Handle::Grow, up));
        }
        let ring: Vec<(f64, f64)> = (0..=48)
            .filter_map(|k| {
                let t = k as f64 / 48.0 * std::f64::consts::TAU;
                pr(add(g.f, add(mul(g.u, s.r * t.cos()), mul(g.w(), s.r * t.sin()))))
            })
            .collect();
        Some((hs, ring))
    }

    /// Where a handle is on the picture (picture pixels), if it is in view.
    pub fn gg_handle_px(&self, h: Handle) -> Option<(f64, f64)> {
        let fr = self.frame.as_ref()?;
        if self.gg.as_ref()?.free {
            let (hs, rings) = self.gg_free_handles(&fr.cam, fr.img.w)?;
            if let Handle::FRing(k) = h {
                // (a point of the ring away from the arrows)
                return rings.into_iter().find(|r| r.0 == k).and_then(|r| r.1.get(6).copied());
            }
            return hs.into_iter().find(|x| x.0 == h).map(|x| x.1);
        }
        let (hs, _) = self.gg_handles(&fr.cam, fr.img.w)?;
        hs.into_iter().find(|x| x.0 == h).map(|x| x.1)
    }

    /// The handle under a picture point (the nearest within reach), if any.
    pub fn gg_pick(&self, p: (f64, f64)) -> Option<Handle> {
        let fr = self.frame.as_ref()?;
        let reach = (fr.img.w as f64 * 0.022).max(2.5);
        if self.gg.as_ref()?.free {
            let (hs, rings) = self.gg_free_handles(&fr.cam, fr.img.w)?;
            let mut best: (f64, Option<Handle>) = (reach, None);
            for (h, q) in hs {
                let d = dist2(p, q);
                if d < best.0 {
                    best = (d, Some(h));
                }
            }
            if best.1.is_none() {
                for (k, line) in rings {
                    for w in line.windows(2) {
                        let d = seg_dist(p, w[0], w[1]);
                        if d < best.0 * 0.8 {
                            best = (d, Some(Handle::FRing(k)));
                        }
                    }
                }
            }
            return best.1;
        }
        let (hs, ring) = self.gg_handles(&fr.cam, fr.img.w)?;
        let mut best = (reach, None);
        for (h, q) in hs {
            // (on a tie the size wins, then the lean: a few pixels of preference)
            let d = dist2(p, q);
            let score = d - match h {
                Handle::Grow | Handle::Shrink => reach * 0.3,
                Handle::Lean(_) => reach * 0.15,
                _ => 0.0,
            };
            if d < reach && score < best.0 {
                best = (score, Some(h));
            }
        }
        if best.1.is_none() {
            for w in ring.windows(2) {
                let d = seg_dist(p, w[0], w[1]);
                if d < best.0 * 0.8 {
                    best = (d, Some(Handle::Ring));
                }
            }
        }
        best.1
    }

    /// G: the gizmo on this object (its group, the selection it is in).
    pub fn gg_on(&mut self, obj: usize) {
        // (a group is one model: the gizmo takes all of it)
        // (and so is what is selected: all of it)
        let objs = if self.sel.contains(&obj) { self.subjects() } else { self.unit_of(obj) };
        if self.locked_note(&objs) {
            return;
        }
        let Some(b) = self.bounds_of(&objs) else { return };
        // what it stands on: the nearest surface of another object straight below its middle, or below along -Y
        let mut n = [0.0, 1.0, 0.0];
        // the up of a planet: away from the middle of the biggest object it sits on
        if let Some((_, _, hn, _)) = ray_scene(&self.scene.objects, b.center, [0.0, -1.0, 0.0], &objs, b.radius * 4.0 + 1.0) {
            if hn[1] > 0.2 {
                n = hn;
            }
        } else if let Some(big) = self.scene.objects.iter().enumerate().filter(|(i, x)| !objs.contains(i) && !x.mesh.positions.is_empty()).max_by(|a, b| a.1.mesh.bounds().radius.partial_cmp(&b.1.mesh.bounds().radius).unwrap()) {
            let bb = big.1.mesh.bounds();
            if bb.radius > b.radius * 3.0 {
                let away = norm(sub(b.center, bb.center));
                if let Some((_, _, hn, _)) = ray_scene(&self.scene.objects, b.center, mul(away, -1.0), &objs, bb.radius * 2.0) {
                    n = if dot(hn, away) > 0.2 { hn } else { away };
                }
            }
        }
        // the foot: the model's lowest point along that up, under its middle
        let low = objs.iter().flat_map(|&i| self.scene.objects[i].shown().positions.iter()).map(|p| dot(sub(*p, b.center), n)).fold(f64::INFINITY, f64::min);
        let f = add(b.center, mul(n, low));
        let (r, _, _) = self.cam.basis();
        let u = perp(n, r);
        let (local, shape) = self.gg.as_ref().filter(|g| g.free).map(|g| (g.local, g.shape)).unwrap_or((true, false));
        self.gg = Some(Gg { obj, objs, f, n, u, drag: None, free: self.gg_free, c: b.center, ax: [u, n, cross(u, n)], local, shape, lock: None });
        let n = self.selected_units();
        let name = if self.sel.contains(&obj) && n > 1 { format!("{n} models") } else { self.unit_name(obj) };
        self.note(if self.gg_free { format!("free gizmo on {name} · \\ the standing one") } else { format!("gizmo on {name} · \\ the free one") });
    }

    /// G: the gizmo on the selection or on what is under the cross; nothing there: the free move (of the target).
    pub fn g_key(&mut self) {
        match self.sel.first().copied().or(self.aim_obj().filter(|&i| self.in_scope(i))) {
            Some(i) => {
                self.gg_on(i);
                self.g_at = self.gg.is_some().then(std::time::Instant::now);
            }
            None => self.start_tool(crate::app::Kind::Grab),
        }
    }

    pub fn gg_off(&mut self) {
        self.hud.alt = false;
        if self.gg.take().is_some() {
            self.note("gizmo off");
        }
    }

    /// The keys of the gizmo; true when used. \ (ű on a Hungarian keyboard) chooses between the two gizmos, on or off.
    pub fn gg_key(&mut self, k: Key) -> bool {
        if matches!(k, Key::Char('\\' | 'ű' | 'Ű')) {
            self.gg_switch();
            return true;
        }
        let Some(g) = self.gg.as_ref() else { return false };
        let free = g.free && g.drag.is_none();
        let (shape, busy) = (g.shape, g.drag.is_some());
        match k {
            Key::Esc | Key::Enter => self.gg_off(),
            Key::Ctrl('d') => self.gg_copy_beside(),
            // the free gizmo's tools: ' (á) turn + size, g move; x y keep the dot to an axis. (W A S D, the arrows, R and
            // F stay the flight's: s is "back" here as everywhere.)
            Key::Char('\'' | 'á' | 'Á') if free => self.gg_tool(true),
            // G: from turn + size back to move, else the gizmo goes; the second of a quick G G: the free move instead of it
            Key::Char('g') if !busy && !(self.store_open && self.store_focus) => {
                let quick = self.g_at.take().is_some_and(|t| t.elapsed().as_millis() < 450);
                if free && shape {
                    self.gg_tool(false);
                } else if quick {
                    self.gg_off();
                    self.start_tool(crate::app::Kind::Grab);
                } else {
                    self.gg_off();
                }
            }
            Key::Char(c @ ('x' | 'y')) if free => self.gg_lock(if c == 'x' { 0 } else { 1 }),
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// \, ű: the other gizmo (the standing one ↔ the free one); a gizmo that is on changes at once.
    pub fn gg_switch(&mut self) {
        self.gg_free = !self.gg_free;
        self.dirty = true;
        match self.gg.as_ref().map(|g| g.obj) {
            Some(obj) => self.gg_on(obj),
            None => self.note(if self.gg_free { "G puts on the free gizmo (\\ the standing one)" } else { "G puts on the standing gizmo (\\ the free one)" }),
        }
    }

    /// The free gizmo's tool: move, or turn + size.
    pub fn gg_tool(&mut self, shape: bool) {
        let Some(g) = self.gg.as_mut().filter(|g| g.free) else { return };
        g.shape = shape;
        self.dirty = true;
    }

    /// The free gizmo: the model's own axes or the world's.
    pub fn gg_frame(&mut self, local: bool) {
        let Some(g) = self.gg.as_mut().filter(|g| g.free) else { return };
        g.local = local;
        self.dirty = true;
    }

    /// x y z: the dot's drag keeps to that axis (again: free).
    pub fn gg_lock(&mut self, k: usize) {
        let Some(g) = self.gg.as_mut().filter(|g| g.free) else { return };
        g.lock = if g.lock == Some(k) { None } else { Some(k) };
        self.dirty = true;
    }

    /// /gg [free | stand | local | global | move | size | x | y | z | copy | off | an object's or a group's name]
    pub fn gg_command(&mut self, arg: &str) {
        match arg.trim() {
            "free" | "stand" => {
                if self.gg_free != (arg.trim() == "free") {
                    self.gg_switch();
                }
            }
            "" => match self.gg.as_ref().map(|g| g.obj).or(self.aim_obj()).or(match self.target {
                Some(crate::app::Tgt::Obj(i)) => Some(i),
                _ => None,
            }) {
                Some(i) if self.gg.is_some() => {
                    let _ = i;
                    self.gg_off()
                }
                Some(i) => self.gg_on(i),
                None => self.note("gg: put the cross on a model (or target one)"),
            },
            "off" => self.gg_off(),
            "copy" | "+" => self.gg_copy_beside(),
            // /gg name: the gizmo on that object or group
            name if self.scene.objects.iter().any(|o| o.name == name) || !self.group_members(name).is_empty() => {
                let i = self.scene.objects.iter().position(|o| o.name == name).unwrap_or_else(|| self.group_members(name)[0]);
                self.gg_on(i);
            }
            a if self.gg.as_ref().is_some_and(|g| g.free) => match a {
                "local" => self.gg_frame(true),
                "global" | "world" => self.gg_frame(false),
                "move" => self.gg_tool(false),
                "size" | "turn" | "shape" => self.gg_tool(true),
                "x" => self.gg_lock(0),
                "y" => self.gg_lock(1),
                "z" => self.gg_lock(2),
                _ => self.note("/gg free · stand · local · global · move · size · x · y · z · copy · off"),
            },
            _ => self.note("/gg free · stand (and with the free gizmo on: local · global · move · size · x · y · z) · copy · off"),
        }
    }

    /// The free gizmo's axes now: the model's own, or the world's.
    fn gg_axes(g: &Gg, own: [V3; 3]) -> [V3; 3] {
        if g.local { own } else { [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] }
    }

    /// The free gizmo's size in metres: the model's, never smaller than a few percent of the picture.
    pub fn gg_free_r(&self, cam: &Camera, img_w: usize) -> Option<f64> {
        let g = self.gg.as_ref()?;
        let b = self.bounds_of(&g.objs)?;
        let z = cam.to_view(g.c)[2].max(cam.near);
        Some((b.radius * 0.8).max(img_w as f64 * 0.07 / (cam.k / z)))
    }

    /// The free gizmo's handles on the picture, and its rings (turn + size only) as polylines.
    #[allow(clippy::type_complexity)]
    fn gg_free_handles(&self, cam: &Camera, img_w: usize) -> Option<(Vec<(Handle, (f64, f64))>, Vec<(usize, Vec<(f64, f64)>)>)> {
        let g = self.gg.as_ref()?;
        let r = self.gg_free_r(cam, img_w)?;
        let ax = Self::gg_axes(g, g.ax);
        let pr = |p: V3| {
            let (x, y, z) = cam.project(p);
            (z > cam.near).then_some((x, y))
        };
        let mut hs = vec![];
        if let Some(p) = pr(g.c) {
            hs.push((Handle::FDot, p));
        }
        for k in 0..6 {
            let a = mul(ax[k % 3], if k < 3 { 1.0 } else { -1.0 });
            if let Some(p) = pr(add(g.c, mul(a, r * 1.25))) {
                hs.push((Handle::FAxis(k), p));
            }
        }
        let mut rings = vec![];
        if g.shape {
            for k in 0..3 {
                let (a, b) = (ax[(k + 1) % 3], ax[(k + 2) % 3]);
                let line: Vec<(f64, f64)> = (0..=48)
                    .filter_map(|i| {
                        let t = i as f64 / 48.0 * std::f64::consts::TAU;
                        pr(add(g.c, add(mul(a, r * 0.85 * t.cos()), mul(b, r * 0.85 * t.sin()))))
                    })
                    .collect();
                rings.push((k, line));
            }
        }
        Some((hs, rings))
    }

    /// A drag of the free gizmo's held handle to the picture point `p`.
    fn gg_free_drag(&mut self, p: (f64, f64), g: &Gg, d: &Drag, cam: &Camera, img_w: usize) {
        let c0 = d.c0;
        let ax = Self::gg_axes(g, d.ax0);
        let s0 = cam.project(c0);
        // the drag measured along a world direction, in metres at the middle
        let along = |a: V3| -> f64 {
            let z = cam.to_view(c0)[2].max(cam.near);
            let eps = z * 0.01;
            let q = cam.project(add(c0, mul(a, eps)));
            let sd = ((q.0 - s0.0) / eps, (q.1 - s0.1) / eps);
            let l2 = sd.0 * sd.0 + sd.1 * sd.1;
            if l2 < 1e-12 { 0.0 } else { ((p.0 - d.m0.0) * sd.0 + (p.1 - d.m0.1) * sd.1) / l2 }
        };
        // the dot with an axis kept: as that axis' arrow
        let handle = match (d.handle, g.lock) {
            (Handle::FDot, Some(k)) => Handle::FAxis(k),
            (h, _) => h,
        };
        match handle {
            Handle::FAxis(k) => {
                let a = mul(ax[k % 3], if k < 3 { 1.0 } else { -1.0 });
                let t = along(a);
                if !g.shape {
                    let by = mul(a, t);
                    self.gg_set(&d.origs, |q| add(q, by));
                    if let Some(gm) = self.gg.as_mut() {
                        gm.c = add(c0, by);
                    }
                } else {
                    // the arrow's tip dragged twice as far from the middle: twice as long along that line
                    let reach = d.r0 * 1.25;
                    let f = ((reach + t) / reach).max(0.05);
                    let line = ax[k % 3];
                    self.gg_set(&d.origs, |q| add(q, mul(line, dot(sub(q, c0), line) * (f - 1.0))));
                }
            }
            Handle::FDot => {
                if !g.shape {
                    // in the plane of the picture, through the middle
                    let depth = dot(sub(c0, cam.eye), cam.f);
                    let at = |px: (f64, f64)| {
                        let ray = cam.ray(px.0, px.1);
                        add(cam.eye, mul(ray, depth / dot(ray, cam.f).max(1e-9)))
                    };
                    let by = sub(at(p), at(d.m0));
                    self.gg_set(&d.origs, |q| add(q, by));
                    if let Some(gm) = self.gg.as_mut() {
                        gm.c = add(c0, by);
                    }
                } else {
                    let k = (-(p.1 - d.m0.1) / (img_w as f64 * 0.25)).exp();
                    self.gg_set(&d.origs, |q| add(c0, mul(sub(q, c0), k)));
                }
            }
            Handle::FRing(k) => {
                let axis = ax[k % 3];
                let a0 = (d.m0.1 - s0.1).atan2(d.m0.0 - s0.0);
                let a1 = (p.1 - s0.1).atan2(p.0 - s0.0);
                let mut da = a1 - a0;
                while da > std::f64::consts::PI {
                    da -= std::f64::consts::TAU;
                }
                while da < -std::f64::consts::PI {
                    da += std::f64::consts::TAU;
                }
                let facing = if dot(axis, sub(cam.eye, c0)) >= 0.0 { 1.0 } else { -1.0 };
                let ang = ((-da * facing) / (15.0 * DEG)).round() * 15.0 * DEG;
                self.gg_set(&d.origs, |q| add(c0, turn(sub(q, c0), axis, ang)));
                if let Some(gm) = self.gg.as_mut() {
                    gm.ax = [turn(d.ax0[0], axis, ang), turn(d.ax0[1], axis, ang), turn(d.ax0[2], axis, ang)];
                }
            }
            _ => {}
        }
    }

    /// The free gizmo drawn on the picture: the axes in their colours (x red, y green, z blue).
    fn gg_free_marks(&self, img: &mut Image, cam: &Camera, img_w: usize) {
        let Some(g) = self.gg.as_ref() else { return };
        let Some(r) = self.gg_free_r(cam, img_w) else { return };
        let ax = Self::gg_axes(g, g.ax);
        let held = g.drag.as_ref().map(|d| d.handle);
        const AXIS: [[u8; 3]; 3] = [[255, 107, 107], [105, 219, 124], [116, 192, 252]];
        let wl = |img: &mut Image, a: V3, b: V3, c: [u8; 3]| crate::view::wline(img, cam, a, b, c, false);
        let view = norm(sub(g.c, cam.eye));
        for k in 0..6 {
            let a = mul(ax[k % 3], if k < 3 { 1.0 } else { -1.0 });
            let c = if held == Some(Handle::FAxis(k)) || (g.lock == Some(k % 3) && held == Some(Handle::FDot)) { HOT } else { AXIS[k % 3] };
            let (b0, tip) = (add(g.c, mul(a, r * 0.3)), add(g.c, mul(a, r * 1.25)));
            wl(img, b0, tip, c);
            let mut side = cross(a, view);
            if len(side) < 1e-6 {
                side = cam.r;
            }
            let side = norm(side);
            if g.shape {
                // a bar across the tip: it sizes along the line
                wl(img, add(tip, mul(side, r * 0.1)), sub(tip, mul(side, r * 0.1)), c);
            } else {
                let back = sub(tip, mul(a, r * 0.18));
                wl(img, tip, add(back, mul(side, r * 0.09)), c);
                wl(img, tip, sub(back, mul(side, r * 0.09)), c);
            }
        }
        if g.shape {
            for k in 0..3 {
                let (a, b) = (ax[(k + 1) % 3], ax[(k + 2) % 3]);
                let c = if held == Some(Handle::FRing(k)) { HOT } else { AXIS[k] };
                let at = |t: f64| add(g.c, add(mul(a, r * 0.85 * t.cos()), mul(b, r * 0.85 * t.sin())));
                for i in 0..48 {
                    wl(img, at(i as f64 / 48.0 * std::f64::consts::TAU), at((i + 1) as f64 / 48.0 * std::f64::consts::TAU), c);
                }
            }
        }
        // the dot: a small diamond on the picture (the kept axis' colour)
        let (x, y, z) = cam.project(g.c);
        if z > cam.near {
            let c = if held == Some(Handle::FDot) { HOT } else { g.lock.map(|k| AXIS[k]).unwrap_or(INK) };
            let t = (img_w as f64 * 0.012).max(1.5);
            let zz = cam.near * 1.0001;
            let pts = [(x, y - t), (x + t, y), (x, y + t), (x - t, y)];
            for i in 0..4 {
                let (a, b) = (pts[i], pts[(i + 1) % 4]);
                crate::view::line(img, (a.0, a.1, zz), (b.0, b.1, zz), c, false);
            }
        }
    }

    /// The gizmo's text on the cells (the picture starts at x0): one line of help at the top in the middle (not in zen, not
    /// on a narrow picture such as a phone's), and under it the free gizmo's keys for the pointer.
    /// (the third row: the status line and the HUD's own top row, its modes and [zen] [enter], are above it)
    pub fn gg_text(&self, g: &mut crate::term::Grid, x0: usize) {
        let Some(gg) = self.gg.as_ref() else { return };
        if self.zen || self.help_on || self.picker.is_some() {
            return;
        }
        let pw = g.w.saturating_sub(x0);
        let ink = crate::hud::ink(self.backdrop());
        let label = |g: &mut crate::term::Grid, x: usize, y: usize, s: &str, fg: [u8; 3]| {
            for (i, ch) in s.chars().enumerate() {
                if x + i < g.w && y < g.h {
                    let bg = if self.gpu { crate::hud::CLEAR } else { g.get(x + i, y).bg };
                    g.set(x + i, y, crate::term::Cell { fg, bg, ch, bold: true });
                }
            }
        };
        if pw >= 70 && !self.hud.on {
            let help = self.gg_help();
            let n = help.chars().count();
            let s: String = if n > pw.saturating_sub(2) { help.chars().take(pw.saturating_sub(2)).collect() } else { help };
            label(g, x0 + (pw.saturating_sub(s.chars().count())) / 2, 2, &s, ink);
        }
        if gg.free {
            for (s, x, y, on, _) in self.gg_tags(pw) {
                label(g, x0 + x, y, &s, if on { HOT } else { ink });
            }
        }
    }

    /// The one line of help of the gizmo that is on.
    pub fn gg_help(&self) -> String {
        match self.gg.as_ref() {
            Some(g) if g.free && g.shape => "free gizmo, turn + size · rings turn · bars size along a line · dot sizes evenly · g move · x y axis · \\ standing · Esc".into(),
            Some(g) if g.free => "free gizmo, move · arrows move along a line · dot moves freely · ' turn + size · x y axis · ^D copy · \\ standing · Esc".into(),
            Some(_) => "gizmo · ring turns · arrows move on the surface · dot slides · ▲ ▼ size · top arrows lean · ^D copy · \\ free · Esc".into(),
            None => String::new(),
        }
    }

    /// The free gizmo's keys for the pointer: (label, x, y in the picture's cells, lit, what it does).
    pub fn gg_tags(&self, pw: usize) -> Vec<(String, usize, usize, bool, &'static str)> {
        let Some(g) = self.gg.as_ref().filter(|g| g.free) else { return vec![] };
        let items: [(&str, bool, &'static str); 6] = [
            (if g.local { "[local]" } else { "[global]" }, false, "frame"),
            (if g.shape { "[turn+size]" } else { "[move]" }, false, "tool"),
            ("[+]", false, "copy"),
            ("[X]", g.lock == Some(0), "x"),
            ("[Y]", g.lock == Some(1), "y"),
            ("[Z]", g.lock == Some(2), "z"),
        ];
        let total: usize = items.iter().map(|i| i.0.chars().count() + 1).sum::<usize>() - 1;
        let mut x = pw.saturating_sub(total) / 2;
        let mut out = vec![];
        for (s, on, id) in items {
            out.push((s.to_string(), x, 3, on, id));
            x += s.chars().count() + 1;
        }
        out
    }

    /// A press on one of the free gizmo's keys (cells of the whole grid); true when it took it.
    pub fn gg_tag_mouse(&mut self, b: u32, x: usize, y: usize, release: bool) -> bool {
        if release || b & 32 != 0 || b & 64 != 0 || b & 3 != 0 || self.zen || !self.gg.as_ref().is_some_and(|g| g.free) {
            return false;
        }
        let (x0, _, pw, _) = self.pic_rect;
        let Some(id) = self.gg_tags(pw).into_iter().find(|t| y == t.2 && x >= x0 + t.1 && x < x0 + t.1 + t.0.chars().count()).map(|t| t.4) else { return false };
        let g = self.gg.as_ref().unwrap();
        match id {
            "frame" => self.gg_frame(!g.local),
            "tool" => self.gg_tool(!g.shape),
            "copy" => self.gg_copy_beside(),
            "x" => self.gg_lock(0),
            "y" => self.gg_lock(1),
            _ => self.gg_lock(2),
        }
        true
    }

    /// A copy of the gizmo's model (the whole group), same place; the gizmo goes onto it.
    pub(crate) fn gg_copy(&mut self) -> Option<usize> {
        let objs = self.gg.as_ref()?.objs.clone();
        let fresh = self.copy_objs(&objs);
        let first = *fresh.first()?;
        if let Some(g) = self.gg.as_mut() {
            g.obj = first;
            g.objs = fresh;
        }
        Some(first)
    }

    /// The gizmo's model as it stands now.
    pub(crate) fn gg_meshes(&self) -> Vec<Mesh> {
        self.gg.as_ref().map(|g| g.objs.iter().map(|&i| self.scene.objects[i].mesh.clone()).collect()).unwrap_or_default()
    }

    /// Every point of the model (as it was in `origs`) taken through `f`.
    pub(crate) fn gg_set(&mut self, origs: &[Mesh], f: impl Fn(V3) -> V3) {
        let Some(objs) = self.gg.as_ref().map(|g| g.objs.clone()) else { return };
        for (k, &i) in objs.iter().enumerate() {
            let (Some(o), Some(m0)) = (self.scene.objects.get_mut(i), origs.get(k)) else { continue };
            let mut m = m0.clone();
            for p in &mut m.positions {
                *p = f(*p);
            }
            o.mesh = m;
        }
    }

    /// Ctrl+D with the gizmo: a copy beside the model on the surface (along its own axis), the gizmo on the copy.
    pub fn gg_copy_beside(&mut self) {
        let Some(g) = self.gg.clone() else { return };
        let wide = g.objs.iter().flat_map(|&i| self.scene.objects[i].mesh.positions.iter()).map(|p| {
            let d = sub(*p, g.f);
            len(sub(d, mul(g.n, dot(d, g.n))))
        }).fold(0.0, f64::max);
        self.push_undo();
        let Some(i) = self.gg_copy() else { return };
        let origs = self.gg_meshes();
        if g.free {
            // beside it along its first axis, by its own width there (nothing to stand on)
            let a = Self::gg_axes(&g, g.ax)[0];
            let w = g.objs.iter().flat_map(|&i| self.scene.objects[i].mesh.positions.iter()).map(|p| dot(sub(*p, g.c), a).abs()).fold(0.0, f64::max);
            let by = mul(a, (w * 2.4).max(self.unit * 0.1));
            self.gg_set(&origs, |q| add(q, by));
            if let Some(gm) = self.gg.as_mut() {
                gm.c = add(g.c, by);
            }
        } else {
            let target = add(g.f, mul(g.u, (wide * 2.4).max(self.unit * 0.1)));
            self.gg_place(&origs, g.f, g.n, target);
        }
        let name = self.unit_name(i);
        self.note(format!("copy: {name} · the gizmo is on it"));
    }

    /// The model (as `orig`, standing at f0 with up n0) put down at `at`: dropped onto the surface under it (or left in the
    /// air there), turned so its up is the surface's.
    fn gg_place(&mut self, origs: &[Mesh], f0: V3, n0: V3, at: V3) {
        let probe = self.gg_probe(origs, n0);
        let skip = self.gg.as_ref().map(|g| g.objs.clone()).unwrap_or_default();
        let hit = ray_scene(&self.scene.objects, add(at, mul(n0, probe)), mul(n0, -1.0), &skip, probe * 2.0);
        let (f, n) = match hit {
            Some((_, p, hn, _)) if dot(hn, n0) > 0.0 => (p, hn),
            _ => (at, n0),
        };
        let rot = turn_between(n0, n);
        self.gg_set(origs, |p| {
            let mut q = sub(p, f0);
            if let Some((ax, ang)) = rot {
                q = turn(q, ax, ang);
            }
            add(f, q)
        });
        if let Some(g) = self.gg.as_mut() {
            let u = match rot {
                Some((ax, ang)) => turn(g.drag.as_ref().map(|d| d.u0).unwrap_or(g.u), ax, ang),
                None => g.drag.as_ref().map(|d| d.u0).unwrap_or(g.u),
            };
            g.f = f;
            g.n = n;
            g.u = perp(n, u);
        }
    }

    /// How far above the surface to look down from: the model's height and a bit.
    fn gg_probe(&self, origs: &[Mesh], n: V3) -> f64 {
        let pts = || origs.iter().flat_map(|m| m.positions.iter());
        let b = crate::mesh::Bounds::of_points(pts());
        let h = pts().map(|p| dot(sub(*p, b.center), n)).fold(0.0, f64::max) * 2.0;
        (h + b.radius).max(self.unit * 0.05).max(1e-3)
    }

    /// The mouse on the picture while the gizmo is on; true when the gizmo took it (a press on a handle, its drag, its
    /// release).
    pub fn gg_mouse(&mut self, b: u32, release: bool) -> bool {
        if self.gg.is_none() {
            return false;
        }
        let motion = b & 32 != 0;
        let wheel = b & 64 != 0;
        let button = b & 3;
        let alt = b & 8 != 0 || self.hud.alt;
        if wheel {
            return false;
        }
        let Some(p) = self.aim_px().map(|(x, y)| (x as f64 + 0.5, y as f64 + 0.5)) else { return false };
        let dragging = self.gg.as_ref().is_some_and(|g| g.drag.is_some());
        if !motion && !release && button == 0 && !dragging {
            let Some(h) = self.gg_pick(p) else { return false };
            let r0 = self.frame.as_ref().and_then(|fr| self.gg_free_r(&fr.cam, fr.img.w)).unwrap_or(1.0);
            self.push_undo();
            let moving = self.gg.as_ref().is_some_and(|g| !g.shape);
            if alt && (matches!(h, Handle::Arrow(_) | Handle::Dot) || (moving && matches!(h, Handle::FAxis(_) | Handle::FDot))) {
                self.gg_copy();
                self.hud.alt = false;
            }
            let origs = self.gg_meshes();
            let g = self.gg.as_mut().unwrap();
            g.drag = Some(Drag { handle: h, m0: p, moved: false, origs, f0: g.f, n0: g.n, u0: g.u, c0: g.c, ax0: g.ax, r0 });
            self.dirty = true;
            return true;
        }
        if !dragging {
            return false;
        }
        if motion && button == 0 {
            if let Some(d) = self.gg.as_mut().and_then(|g| g.drag.as_mut()) {
                if dist2(p, d.m0) > 0.6 {
                    d.moved = true;
                }
            }
            self.gg_drag_to(p);
            self.dirty = true;
            return true;
        }
        if release || (!motion && button == 3) {
            let d = self.gg.as_mut().and_then(|g| g.drag.take());
            if let Some(d) = d {
                if !d.moved {
                    // a double click on an arrow or a ring: the exact distance is typed (/by)
                    let twice = self.gg_click.take().is_some_and(|(h, t)| h == d.handle && t.elapsed().as_millis() < 450);
                    if twice && self.by_handle(d.handle) {
                        self.drop_undo();
                        return true;
                    }
                    self.gg_click = Some((d.handle, std::time::Instant::now()));
                    // a click: one step
                    match d.handle {
                        Handle::Grow => self.gg_size(&d, 1.1),
                        Handle::Shrink => self.gg_size(&d, 1.0 / 1.1),
                        Handle::Lean(k) => self.gg_lean(&d, k, 5.0 * DEG),
                        Handle::Arrow(_) | Handle::Dot | Handle::Ring | Handle::FAxis(_) | Handle::FRing(_) | Handle::FDot => {
                            // (nothing moved: no undo step for it)
                            if !self.undo_is_empty() {
                                self.drop_undo();
                            }
                        }
                    }
                }
            }
            self.dirty = true;
            return true;
        }
        true
    }

    fn gg_size(&mut self, d: &Drag, k: f64) {
        let f0 = d.f0;
        self.gg_set(&d.origs, |p| add(f0, mul(sub(p, f0), k)));
    }

    fn gg_lean(&mut self, d: &Drag, k: usize, ang: f64) {
        let a = match k % 4 {
            0 => d.u0,
            1 => cross(d.n0, d.u0),
            2 => mul(d.u0, -1.0),
            _ => mul(cross(d.n0, d.u0), -1.0),
        };
        let axis = norm(cross(d.n0, a));
        let f0 = d.f0;
        self.gg_set(&d.origs, |p| add(f0, turn(sub(p, f0), axis, ang)));
    }

    /// A drag of the held handle to the picture point `p`.
    fn gg_drag_to(&mut self, p: (f64, f64)) {
        let Some(g) = self.gg.clone() else { return };
        let Some(d) = g.drag.clone() else { return };
        let Some(fr) = self.frame.as_ref() else { return };
        let cam = fr.cam;
        let img_w = fr.img.w;
        if g.free {
            return self.gg_free_drag(p, &g, &d, &cam, img_w);
        }
        let s0 = cam.project(d.f0);
        let along = |a: V3| -> f64 {
            // the drag measured along a world direction, in metres at the foot
            let z = cam.to_view(d.f0)[2].max(cam.near);
            let eps = z * 0.01;
            let q = cam.project(add(d.f0, mul(a, eps)));
            let sd = ((q.0 - s0.0) / eps, (q.1 - s0.1) / eps);
            let l2 = sd.0 * sd.0 + sd.1 * sd.1;
            if l2 < 1e-12 { 0.0 } else { ((p.0 - d.m0.0) * sd.0 + (p.1 - d.m0.1) * sd.1) / l2 }
        };
        match d.handle {
            Handle::Arrow(k) => {
                let a = match k % 4 {
                    0 => d.u0,
                    1 => cross(d.n0, d.u0),
                    2 => mul(d.u0, -1.0),
                    _ => mul(cross(d.n0, d.u0), -1.0),
                };
                let at = add(d.f0, mul(a, along(a)));
                self.gg_place(&d.origs, d.f0, d.n0, at);
            }
            Handle::Dot => {
                let ray = cam.ray(p.0, p.1);
                if let Some((_, hp, _, _)) = ray_scene(&self.scene.objects, cam.eye, ray, &g.objs, f64::INFINITY) {
                    self.gg_place(&d.origs, d.f0, d.n0, hp);
                }
            }
            Handle::Ring => {
                let a0 = (d.m0.1 - s0.1).atan2(d.m0.0 - s0.0);
                let a1 = (p.1 - s0.1).atan2(p.0 - s0.0);
                let mut da = a1 - a0;
                while da > std::f64::consts::PI {
                    da -= std::f64::consts::TAU;
                }
                while da < -std::f64::consts::PI {
                    da += std::f64::consts::TAU;
                }
                let facing = if dot(d.n0, sub(cam.eye, d.f0)) >= 0.0 { 1.0 } else { -1.0 };
                let ang = ((-da * facing) / (15.0 * DEG)).round() * 15.0 * DEG;
                let (f0, n0) = (d.f0, d.n0);
                self.gg_set(&d.origs, |q| add(f0, turn(sub(q, f0), n0, ang)));
                if let Some(gm) = self.gg.as_mut() {
                    gm.u = turn(d.u0, d.n0, ang);
                }
            }
            Handle::Grow | Handle::Shrink => {
                // along the model's up as the picture shows it: away from where it stands it grows, towards it it shrinks
                // (so it is the same with the model seen upside down)
                let (sx, sy) = self.gg_size_px(&cam, img_w).map(|x| x.2).unwrap_or((0.0, -1.0));
                let k = (((p.0 - d.m0.0) * sx + (p.1 - d.m0.1) * sy) / (img_w as f64 * 0.25)).exp();
                self.gg_size(&d, k);
            }
            Handle::Lean(k) => {
                let a = match k % 4 {
                    0 => d.u0,
                    1 => cross(d.n0, d.u0),
                    2 => mul(d.u0, -1.0),
                    _ => mul(cross(d.n0, d.u0), -1.0),
                };
                let r = self.gg_shape(&cam, img_w).map(|s| s.r).unwrap_or(1.0);
                let ang = (along(a) / (r * 2.0)).clamp(-1.5, 1.5);
                self.gg_lean(&d, k, ang);
            }
            Handle::FAxis(_) | Handle::FRing(_) | Handle::FDot => {}
        }
    }

    /// The gizmo drawn on the picture.
    pub fn gg_marks(&self, img: &mut Image, cam: &Camera, img_w: usize) {
        let Some(g) = self.gg.as_ref() else { return };
        if g.free {
            return self.gg_free_marks(img, cam, img_w);
        }
        let Some(s) = self.gg_shape(cam, img_w) else { return };
        let held = g.drag.as_ref().map(|d| d.handle);
        let col = |h: Handle| if held == Some(h) { HOT } else { INK };
        let wl = |img: &mut Image, a: V3, b: V3, c: [u8; 3]| crate::view::wline(img, cam, a, b, c, false);
        let (u, w, n, f) = (g.u, g.w(), g.n, g.f);
        // the ring
        let at = |r: f64, t: f64, c: V3| add(c, add(mul(u, r * t.cos()), mul(w, r * t.sin())));
        for k in 0..48 {
            let (t0, t1) = (k as f64 / 48.0 * std::f64::consts::TAU, (k + 1) as f64 / 48.0 * std::f64::consts::TAU);
            wl(img, at(s.r, t0, f), at(s.r, t1, f), col(Handle::Ring));
        }
        // the arrows on the surface
        for k in 0..4 {
            let a = g.axis(k);
            let side = cross(n, a);
            let (b0, tip) = (add(f, mul(a, s.r * 1.1)), add(f, mul(a, s.r * 1.6)));
            let c = col(Handle::Arrow(k));
            wl(img, b0, tip, c);
            let back = sub(tip, mul(a, s.r * 0.18));
            wl(img, tip, add(back, mul(side, s.r * 0.1)), c);
            wl(img, tip, sub(back, mul(side, s.r * 0.1)), c);
        }
        // the dot (the foot): a small cross and ring
        let rd = s.r * 0.08;
        for k in 0..12 {
            let (t0, t1) = (k as f64 / 12.0 * std::f64::consts::TAU, (k + 1) as f64 / 12.0 * std::f64::consts::TAU);
            wl(img, at(rd, t0, f), at(rd, t1, f), col(Handle::Dot));
        }
        // the dashed line up, the top circle, ▲ ▼ and the lean arrows
        let base = add(f, mul(n, s.r * 0.12));
        let top0 = sub(s.top, mul(n, s.rt));
        let steps = 10;
        for k in (0..steps).step_by(2) {
            wl(img, lerp(base, top0, k as f64 / steps as f64), lerp(base, top0, (k + 1) as f64 / steps as f64), INK);
        }
        let side = |t: f64| add(s.top, add(mul(u, s.rt * t.cos()), mul(w, s.rt * t.sin())));
        for k in 0..24 {
            let (t0, t1) = (k as f64 / 24.0 * std::f64::consts::TAU, (k + 1) as f64 / 24.0 * std::f64::consts::TAU);
            wl(img, side(t0), side(t1), INK);
        }
        // ▲ ▼ on the picture, along its up, past the lean arrows; a dotted stalk from the circle to them
        if let Some((dn, up, (sx, sy), t)) = self.gg_size_px(cam, img_w) {
            let z = cam.near * 1.0001;
            let l2 = |img: &mut Image, a: (f64, f64), b: (f64, f64), c: [u8; 3]| crate::view::line(img, (a.0, a.1, z), (b.0, b.1, z), c, false);
            let tri = |img: &mut Image, c: (f64, f64), dir: f64, colr: [u8; 3]| {
                let (dx, dy) = (sx * dir, sy * dir);
                let tip = (c.0 + dx * t, c.1 + dy * t);
                let b1 = (c.0 - dx * t * 0.6 - dy * t * 0.8, c.1 - dy * t * 0.6 + dx * t * 0.8);
                let b2 = (c.0 - dx * t * 0.6 + dy * t * 0.8, c.1 - dy * t * 0.6 - dx * t * 0.8);
                l2(img, tip, b1, colr);
                l2(img, b1, b2, colr);
                l2(img, b2, tip, colr);
            };
            tri(img, dn, -1.0, col(Handle::Shrink));
            tri(img, up, 1.0, col(Handle::Grow));
            let (tx, ty, _) = cam.project(s.top);
            let r0 = ((dn.0 - tx).powi(2) + (dn.1 - ty).powi(2)).sqrt() - t * 1.6;
            let mut d = (r0 - t * 2.0).max(0.0);
            while d < r0 {
                l2(img, (tx + sx * d, ty + sy * d), (tx + sx * (d + 1.0).min(r0), ty + sy * (d + 1.0).min(r0)), INK);
                d += 3.0;
            }
        }
        for k in 0..4 {
            let a = g.axis(k);
            let sd = cross(n, a);
            let (b0, tip) = (add(s.top, mul(a, s.rt * 1.15)), add(s.top, mul(a, s.rt * 1.9)));
            let c = col(Handle::Lean(k));
            wl(img, b0, tip, c);
            let back = sub(tip, mul(a, s.rt * 0.3));
            wl(img, tip, add(back, mul(sd, s.rt * 0.18)), c);
            wl(img, tip, sub(back, mul(sd, s.rt * 0.18)), c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Object;

    #[test]
    fn a_ray_finds_the_nearest_face_and_skips_what_it_is_told() {
        let objs = vec![
            Object::new("a", Mesh::cube([2.0; 3], [0.0, 0.0, 0.0], "m", "#888888")),
            Object::new("b", Mesh::cube([2.0; 3], [0.0, 0.0, -5.0], "m", "#888888")),
        ];
        let h = ray_scene(&objs, [0.0, 0.0, 10.0], [0.0, 0.0, -1.0], &[], f64::INFINITY).unwrap();
        assert_eq!(h.0, 0);
        assert!((h.1[2] - 1.0).abs() < 1e-9 && (h.2[2] - 1.0).abs() < 1e-9);
        let h = ray_scene(&objs, [0.0, 0.0, 10.0], [0.0, 0.0, -1.0], &[0], f64::INFINITY).unwrap();
        assert_eq!(h.0, 1);
    }

    #[test]
    fn turn_between_takes_one_up_onto_another() {
        let (ax, ang) = turn_between([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]).unwrap();
        let v = turn([0.0, 1.0, 0.0], ax, ang);
        assert!(len(sub(v, [1.0, 0.0, 0.0])) < 1e-9);
        assert!(turn_between([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]).is_none());
    }
}
