// VV in the program (Spider Paint's V V): V twice quickly (or /vv) turns the vector sketch on and off. In it a drag with the
// left button draws a stroke: on an object (it follows its surface) or beside it, on a virtual sphere round the target (made
// only by a stroke that starts beside the objects; faint blue circles show it, it is not part of the model). A stroke stays
// on what it started on. A click without a drag inside a closed shape fills it: a preview (green lines, nothing in the scene
// yet); Enter keeps it as an object of quads in the current material, Esc drops it (a second Esc leaves VV), Backspace takes
// the last stroke back. The view still turns with the right button and flies with the keys. The sketch is saved with the
// scene (`vvSketch`, as Spider Paint's), also when the scene is only a sketch. /sketch on | off shows or hides it.
use crate::app::App;
use crate::json::Json;
use crate::math::{add, cross, dot, len, mul, norm, sub, V3};
use crate::mesh::Mesh;
use crate::render::{Camera, Image};
use crate::term::Key;
use crate::vv::{self, Extrude, ExtrudeMode, Surface};
use std::time::Instant;

/// How near ends join: this many cells where it is drawn (Spider Paint: 14 pixels).
pub const TOL_CELLS: f64 = 1.6;

#[derive(Clone, Debug, PartialEq)]
pub enum Carrier {
    /// an object of the scene (its index, and its name to find it again)
    Object(usize, String),
    Sphere(V3, f64),
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub pts: Vec<V3>,
    pub carrier: Carrier,
}

#[derive(Clone, Debug)]
pub struct Under {
    pub point: V3,
    pub normal: V3,
    pub carrier: Carrier,
}

#[derive(Debug)]
struct Drawing {
    carrier: Carrier,
    pts: Vec<V3>,
    from: (usize, usize),
    at: Instant,
    start: Under,
}

#[derive(Default, Debug)]
pub struct Vv {
    pub on: bool,
    pub hidden: bool,
    pub strokes: Vec<Stroke>,
    drawing: Option<Drawing>,
    pub preview: Option<(Mesh, Under)>,
    pub sphere: Option<(V3, f64)>,
    pub tol: Option<f64>,
    pub cell: Option<f64>,
    pub extrude: Option<Extrude>,
    /// the height handle: the last fill kept, its height still to be set with a drag (and the one waiting in the preview)
    pub mark: Option<Mark>,
    pending: Option<Mark>,
    last_v: Option<Instant>,
    /// what VV said last (the tests read it)
    pub said: String,
}

/// A kept fill's height handle: the flat patch, how it is pushed out, how far; the handle stands on the patch's middle.
#[derive(Clone, Debug)]
pub struct Mark {
    pub obj: usize,
    pub patch: Mesh,
    pub mode: ExtrudeMode,
    pub dir: V3,
    pub center: V3,
    pub d: f64,
    pub foot: V3,
    pub n: V3,
    /// a drag: where it began (picture pixels) and the height then
    pub drag: Option<((f64, f64), f64)>,
}

impl Mark {
    pub fn mesh(&self) -> Mesh {
        if self.d.abs() < 1e-9 { self.patch.clone() } else { vv::extrude_patch(&self.patch, self.mode, self.d, self.dir, self.center) }
    }
}

impl App {
    /// The height handle's knob: the patch's middle, up its normal by the height and a little more.
    pub fn vv_knob(&self, cam: &Camera, img_w: usize) -> Option<(V3, V3)> {
        let m = self.vv.mark.as_ref()?;
        if !self.vv.on || self.scene.objects.get(m.obj).is_none() {
            return None;
        }
        let z = cam.to_view(m.foot)[2].max(cam.near);
        let gap = img_w as f64 * 0.07 * z / cam.k;
        let top = add(m.foot, mul(m.n, m.d.max(0.0)));
        Some((top, add(top, mul(m.n, gap))))
    }

    /// A press on the height handle, its drag and its release; true when taken.
    fn vv_mark_mouse(&mut self, b: u32, release: bool) -> bool {
        let Some(fr) = self.frame.as_ref() else { return false };
        let (cam, iw) = (fr.cam, fr.img.w);
        let Some(p) = self.aim_px().map(|(x, y)| (x as f64 + 0.5, y as f64 + 0.5)) else { return false };
        let (motion, button) = (b & 32 != 0, b & 3);
        let dragging = self.vv.mark.as_ref().is_some_and(|m| m.drag.is_some());
        if !dragging {
            if motion || release || button != 0 || b & 64 != 0 {
                return false;
            }
            let Some((_, knob)) = self.vv_knob(&cam, iw) else { return false };
            let (x, y, z) = cam.project(knob);
            let reach = (iw as f64 * 0.025).max(2.5);
            if z <= cam.near || ((x - p.0).powi(2) + (y - p.1).powi(2)).sqrt() > reach {
                return false;
            }
            self.push_undo();
            let m = self.vv.mark.as_mut().unwrap();
            m.drag = Some((p, m.d));
            self.dirty = true;
            return true;
        }
        if release || (!motion && button == 3) {
            if let Some(m) = self.vv.mark.as_mut() {
                m.drag = None;
                let d = m.d;
                self.vv_say(format!("VV: the fill is {} high (drag the handle again, or leave VV)", crate::view::metres(d)));
            }
            return true;
        }
        if motion {
            let m = self.vv.mark.as_ref().unwrap();
            let (m0, d0) = m.drag.unwrap();
            let s0 = cam.project(m.foot);
            let z = cam.to_view(m.foot)[2].max(cam.near);
            let eps = z * 0.01;
            let q = cam.project(add(m.foot, mul(m.n, eps)));
            let sd = ((q.0 - s0.0) / eps, (q.1 - s0.1) / eps);
            let l2 = sd.0 * sd.0 + sd.1 * sd.1;
            let along = if l2 < 1e-12 { 0.0 } else { ((p.0 - m0.0) * sd.0 + (p.1 - m0.1) * sd.1) / l2 };
            let d = (d0 + along).max(0.0);
            let m = self.vv.mark.as_mut().unwrap();
            m.d = d;
            let mesh = m.mesh();
            let o = m.obj;
            self.scene.objects[o].mesh = mesh;
            self.dirty = true;
            return true;
        }
        true
    }

    /// What VV says is not shown (as Spider Paint's VV, it has no help text on the screen): only the tests read it, and
    /// a /vv command answers with it.
    fn vv_say(&mut self, s: impl Into<String>) {
        self.vv.said = s.into();
        self.dirty = true;
    }

    /// The sphere round the target (or the view's middle): where a stroke beside the objects lies.
    fn vv_sphere_now(&self) -> (V3, f64) {
        if let Some(crate::app::Tgt::Obj(i)) = self.target {
            if let Some(o) = self.scene.objects.get(i) {
                let b = o.mesh.bounds();
                return (b.center, b.radius.max(1e-3) * 1.15);
            }
        }
        let b = self.scene.bounds();
        if b.radius > 0.0 && self.scene.objects.iter().any(|o| !o.mesh.faces.is_empty()) {
            return (b.center, b.radius * 0.6);
        }
        // an empty scene: in front of the eye
        let d = self.unit * 20.0;
        (add(self.cam.eye, mul(self.cam.f(), d)), d * 0.5)
    }

    /// The picture pixel under the pointer and the picture's camera.
    fn vv_px(&self) -> Option<((usize, usize), Camera)> {
        let fr = self.frame.as_ref()?;
        Some((self.aim_px()?, fr.cam))
    }

    /// What is under the pointer for VV: an object's surface, or the virtual sphere (made now if `make`).
    fn vv_under(&mut self, want: Option<&Carrier>, make: bool) -> Option<Under> {
        let ((px, py), cam) = self.vv_px()?;
        if let Some((obj, face, p)) = self.hit_at(px, py) {
            if obj >= 0 && want.is_none_or(|w| matches!(w, Carrier::Object(i, _) if *i == obj as usize)) {
                let o = self.scene.objects[obj as usize].shown();
                let n = o.faces.get(face.max(0) as usize).map(|f| {
                    let q = |k: usize| o.positions[f.v[k] as usize];
                    let mut n = [0.0; 3];
                    for k in 1..f.v.len().saturating_sub(1) {
                        n = add(n, cross(sub(q(k), q(0)), sub(q(k + 1), q(0))));
                    }
                    crate::math::norm(n)
                });
                let mut n = n.unwrap_or([0.0, 1.0, 0.0]);
                if dot(n, sub(cam.eye, p)) < 0.0 {
                    n = mul(n, -1.0);
                }
                return Some(Under { point: p, normal: n, carrier: Carrier::Object(obj as usize, self.scene.objects[obj as usize].name.clone()) });
            }
        }
        if want.is_some_and(|w| !matches!(w, Carrier::Sphere(..))) {
            return None;
        }
        if self.vv.sphere.is_none() {
            if !make {
                return None;
            }
            self.vv.sphere = Some(self.vv_sphere_now());
        }
        let (c, r) = self.vv.sphere?;
        let d = cam.ray(px as f64 + 0.5, py as f64 + 0.5);
        let oc = sub(cam.eye, c);
        let b = dot(oc, d);
        let disc = b * b - (dot(oc, oc) - r * r);
        if disc < 0.0 {
            return None;
        }
        let (t1, t2) = (-b - disc.sqrt(), -b + disc.sqrt());
        let t = if t1 > 1e-9 { t1 } else if t2 > 1e-9 { t2 } else { return None };
        let p = add(cam.eye, mul(d, t));
        Some(Under { point: p, normal: mul(sub(p, c), 1.0 / r), carrier: Carrier::Sphere(c, r) })
    }

    /// One cell in model units where p is (the picture's scale).
    fn vv_cell_size(&self, p: V3) -> f64 {
        let Some(fr) = self.frame.as_ref() else { return self.unit };
        let s = if self.gpu { self.pick_scale.max(1) as f64 } else { 1.0 };
        let z = fr.cam.to_view(p)[2].max(1e-9);
        z * s / fr.cam.k
    }

    pub fn vv_set(&mut self, on: bool) {
        self.vv.on = on;
        self.vv.drawing = None;
        if !on {
            self.vv.preview = None;
        }
        self.vv_say(if on { "VV: on" } else { "VV: off" });
    }

    /// The keys VV takes (outside the edit mode). True: taken.
    pub fn vv_key(&mut self, k: Key) -> bool {
        match k {
            Key::Char('v' | 'V') => {
                let now = Instant::now();
                if self.vv.last_v.is_some_and(|t| now.duration_since(t).as_millis() < 350) {
                    self.vv.last_v = None;
                    self.vv_set(!self.vv.on);
                } else {
                    self.vv.last_v = Some(now);
                }
                true
            }
            Key::Enter if self.vv.on && self.vv.preview.is_some() => {
                self.vv_commit();
                true
            }
            Key::Esc if self.vv.on => {
                if self.vv.preview.take().is_some() {
                    self.vv_say("VV: the fill is dropped");
                } else {
                    self.vv_set(false);
                }
                true
            }
            // `.`: the fill under the pointer (the cross), as a click
            Key::Char('.') if self.vv.on => {
                match self.vv_under(None, false) {
                    Some(u) => self.vv_fill_at(u),
                    None => self.vv_say("VV: . fills inside a closed shape: point at it"),
                }
                true
            }
            Key::Backspace if self.vv.on && !self.vv.strokes.is_empty() => {
                self.vv.strokes.pop();
                self.vv_refill();
                self.vv_say(format!("VV: a stroke taken back ({} left)", self.vv.strokes.len()));
                true
            }
            _ => false,
        }
    }

    /// The mouse in VV: a left drag draws, a click fills. True: taken.
    pub fn vv_mouse(&mut self, b: u32, release: bool) -> bool {
        if !self.vv.on || self.edit.is_some() || self.tool.is_some() {
            self.vv.drawing = None;
            return false;
        }
        if self.vv.drawing.is_none() && self.vv_mark_mouse(b, release) {
            return true;
        }
        let (motion, wheel, button) = (b & 32 != 0, b & 64 != 0, b & 3);
        let Some(m) = self.mouse else { return false };
        if let Some(d) = self.vv.drawing.as_ref() {
            let want = d.carrier.clone();
            if release {
                let d = self.vv.drawing.take().unwrap();
                let moved = (m.0 as i64 - d.from.0 as i64).abs().max((m.1 as i64 - d.from.1 as i64).abs());
                if moved == 0 && d.at.elapsed().as_millis() < 500 {
                    self.vv_fill_at(d.start);
                    return true;
                }
                let mut pts = d.pts;
                if let Some(u) = self.vv_under(Some(&want), false) {
                    pts.push(u.point);
                }
                if pts.len() >= 2 {
                    self.vv.strokes.push(Stroke { pts, carrier: d.carrier });
                    self.vv_refill();
                }
                return true;
            }
            if motion {
                if let Some(u) = self.vv_under(Some(&want), false) {
                    let step = self.vv_cell_size(u.point) * 0.3;
                    let d = self.vv.drawing.as_mut().unwrap();
                    if d.pts.last().is_none_or(|l| len(sub(u.point, *l)) > step) {
                        d.pts.push(u.point);
                    }
                }
            }
            return true;
        }
        if motion || wheel || release || button != 0 || b & (4 | 8 | 16) != 0 {
            return false;
        }
        let Some(u) = self.vv_under(None, true) else { return false };
        self.vv.drawing = Some(Drawing { carrier: u.carrier.clone(), pts: vec![u.point], from: m, at: Instant::now(), start: u });
        true
    }

    /// The carrier as the fill sees it: a sphere (the virtual one, or an object that is one), else the object's mesh.
    fn vv_surface(&self, u: &Under) -> Option<Surface> {
        match &u.carrier {
            Carrier::Sphere(c, r) => Some(Surface::Sphere { center: *c, radius: *r }),
            Carrier::Object(i, name) => {
                let o = self.scene.objects.get(*i).filter(|o| &o.name == name)?;
                let p = &o.mesh.positions;
                if p.len() >= 8 {
                    if let Some((c, r, rms)) = vv::fit_sphere(p) {
                        if rms < 2e-3 {
                            return Some(Surface::Sphere { center: c, radius: r });
                        }
                    }
                }
                Some(Surface::Mesh { raycast: vv::mesh_raycast(o.shown()), toward: Some(u.normal) })
            }
        }
    }

    pub fn vv_fill_at(&mut self, u: Under) {
        let strokes: Vec<Vec<V3>> = self.vv.strokes.iter().filter(|s| s.carrier == u.carrier).map(|s| s.pts.clone()).collect();
        if strokes.is_empty() {
            return self.vv_say("VV: no strokes on this surface yet");
        }
        let Some(surface) = self.vv_surface(&u) else { return };
        let all: Vec<V3> = strokes.iter().flatten().copied().collect();
        let lo = [0, 1, 2].map(|i| all.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min));
        let hi = [0, 1, 2].map(|i| all.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max));
        let extent = len(sub(hi, lo));
        let tol = self.vv.tol.unwrap_or_else(|| self.vv_cell_size(u.point) * TOL_CELLS);
        let cell = self.vv.cell.unwrap_or((tol * 1.2).max(extent / 14.0));
        let center = match &surface {
            Surface::Sphere { center, .. } => Some(*center),
            _ => None,
        };
        let ex = self.vv.extrude.map(|e| Extrude { center: if e.mode == ExtrudeMode::Radial { center.or(e.center) } else { e.center }, ..e });
        let mat = self.scene.palette.get(self.mat).map(|m| m.name.clone());
        let t0 = Instant::now();
        let sphere_c = center;
        match vv::vv_fill(surface, &strokes, u.point, tol, None, cell, None, None, mat).map(|mut f| {
            // the flat patch kept for the height handle; the extrusion (if /vv extrude asks for one) made from it
            let patch = f.mesh.clone();
            let mut n = [0.0; 3];
            for fc in &patch.faces {
                let q = patch.face_points(fc);
                for k in 1..q.len().saturating_sub(1) {
                    n = add(n, cross(sub(q[k], q[0]), sub(q[k + 1], q[0])));
                }
            }
            let n = if len(n) > 1e-12 { norm(n) } else { [0.0, 1.0, 0.0] };
            let foot = mul(patch.positions.iter().fold([0.0; 3], |t, p| add(t, *p)), 1.0 / patch.positions.len().max(1) as f64);
            let mode = ex.map(|e| e.mode).unwrap_or(if sphere_c.is_some() { ExtrudeMode::Radial } else { ExtrudeMode::Normal });
            let dir = ex.and_then(|e| e.direction).unwrap_or(n);
            let ctr = ex.and_then(|e| e.center).or(sphere_c).unwrap_or(u.point);
            let mk = Mark { obj: usize::MAX, patch, mode, dir, center: ctr, d: ex.map(|e| e.distance).unwrap_or(0.0), foot, n, drag: None };
            f.mesh = mk.mesh();
            (f, mk)
        }) {
            Err(e) => {
                self.vv.preview = None;
                self.vv_say(format!("VV: {e}"));
            }
            Ok((f, _)) if !f.check.ok => {
                self.vv.preview = None;
                self.vv_say(format!("VV: the quads failed the check ({}); try /vv cell", f.check.problems.first().cloned().unwrap_or_default()));
            }
            Ok((f, mk)) => {
                self.vv.pending = Some(mk);
                let ms = t0.elapsed().as_millis();
                let holes = if f.holes > 0 { format!(", {} hole(s)", f.holes) } else { String::new() };
                self.vv.preview = Some((f.mesh, u));
                self.vv_say(format!("VV: {} quads{holes} ({ms} ms): Enter keeps it, Esc drops it", f.quads));
            }
        }
        self.dirty = true;
    }

    /// The preview follows the sketch.
    fn vv_refill(&mut self) {
        if let Some((_, u)) = self.vv.preview.take() {
            self.vv_fill_at(u);
        }
    }

    pub fn vv_commit(&mut self) -> bool {
        let Some((mesh, _)) = self.vv.preview.take() else { return false };
        self.push_undo();
        let mut n = 1;
        while self.scene.objects.iter().any(|o| o.name == format!("vv-{n}")) {
            n += 1;
        }
        let name = format!("vv-{n}");
        self.scene.objects.push(crate::scene::Object::new(&name, mesh));
        self.vv.mark = self.vv.pending.take().map(|m| Mark { obj: self.scene.objects.len() - 1, ..m });
        self.vv_say(format!("VV: kept as {name} (a plain mesh of quads: Q edits it) · drag the handle on it to set its height"));
        self.dirty = true;
        true
    }

    pub fn vv_clear(&mut self) {
        self.vv.mark = None;
        self.vv.strokes.clear();
        self.vv.drawing = None;
        self.vv.preview = None;
        self.vv.sphere = None;
    }

    /// The sketch as Spider Paint saves it: { strokes: [{ pts, carrier: { kind: object, name } | { kind: sphere, center, radius } }] }
    pub fn vv_json(&self) -> Option<Json> {
        let num = |v: f64| Json::Num((v * 1e6).round() / 1e6);
        let p3 = |p: &V3| Json::Arr(p.iter().map(|v| num(*v)).collect());
        let strokes: Vec<Json> = self
            .vv
            .strokes
            .iter()
            .filter_map(|s| {
                let carrier = match &s.carrier {
                    Carrier::Object(i, name) => {
                        let o = self.scene.objects.get(*i).filter(|o| &o.name == name)?;
                        Json::obj_from(vec![("kind", Json::str_of("object")), ("name", Json::str_of(&o.name))])
                    }
                    Carrier::Sphere(c, r) => Json::obj_from(vec![("kind", Json::str_of("sphere")), ("center", p3(c)), ("radius", num(*r))]),
                };
                Some(Json::obj_from(vec![("pts", Json::Arr(s.pts.iter().map(p3).collect())), ("carrier", carrier)]))
            })
            .collect();
        if strokes.is_empty() { None } else { Some(Json::obj_from(vec![("strokes", Json::Arr(strokes))])) }
    }

    /// The sketch a scene brings.
    pub fn vv_load(&mut self, j: &Json) {
        let v3 = |a: &Json| -> Option<V3> {
            let a = a.arr();
            Some([a.first()?.num()?, a.get(1)?.num()?, a.get(2)?.num()?])
        };
        for s in j.get("strokes").arr() {
            let pts: Vec<V3> = s.get("pts").arr().iter().filter_map(v3).collect();
            if pts.len() < 2 {
                continue;
            }
            let c = s.get("carrier");
            let carrier = match c.get("kind").str() {
                Some("object") => {
                    let name = c.get("name").str().unwrap_or("");
                    let Some(i) = self.scene.objects.iter().position(|o| o.name == name) else { continue };
                    Carrier::Object(i, name.to_string())
                }
                Some("sphere") => {
                    let (Some(cc), Some(r)) = (v3(c.get("center")), c.get("radius").num()) else { continue };
                    self.vv.sphere.get_or_insert((cc, r));
                    Carrier::Sphere(cc, r)
                }
                _ => continue,
            };
            self.vv.strokes.push(Stroke { pts, carrier });
        }
    }

    /// The strokes (orange), the stroke being drawn, the preview (green), the virtual sphere (faint blue circles).
    pub fn vv_marks(&self, img: &mut Image, cam: &Camera) {
        if self.vv.hidden || (!self.vv.on && self.vv.strokes.is_empty()) {
            return;
        }
        if self.vv.on {
            if let Some((c, r)) = self.vv.sphere {
                for (a, b) in [([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0])] {
                    let at = |t: f64| add(c, mul(add(mul(a, t.cos()), mul(b, t.sin())), r));
                    for k in 0..48 {
                        let (t0, t1) = (k as f64 / 48.0 * std::f64::consts::TAU, (k + 1) as f64 / 48.0 * std::f64::consts::TAU);
                        crate::view::wline(img, cam, at(t0), at(t1), [64, 96, 126], false);
                    }
                }
            }
        }
        let orange = if self.vv.on { [255, 146, 43] } else { [170, 110, 60] };
        for s in self.vv.strokes.iter().map(|s| &s.pts).chain(self.vv.drawing.as_ref().map(|d| &d.pts)) {
            for w in s.windows(2) {
                crate::view::wline(img, cam, w[0], w[1], orange, false);
            }
        }
        // the height handle on the last fill kept: a line up its normal and a knob
        if let Some((top, knob)) = self.vv_knob(cam, img.w) {
            let m = self.vv.mark.as_ref().unwrap();
            let c = if m.drag.is_some() { [255, 169, 77] } else { [255, 216, 168] };
            crate::view::wline(img, cam, m.foot, knob, c, false);
            let (r, u) = (cam.r, cam.u);
            let z = cam.to_view(knob)[2].max(cam.near);
            let k = img.w as f64 * 0.012 * z / cam.k;
            let pts = [add(knob, mul(u, k)), add(knob, mul(r, k)), sub(knob, mul(u, k)), sub(knob, mul(r, k))];
            for i in 0..4 {
                crate::view::wline(img, cam, pts[i], pts[(i + 1) % 4], c, false);
            }
            let _ = top;
        }
        if let Some((m, _)) = &self.vv.preview {
            let mut seen = std::collections::HashSet::new();
            for f in &m.faces {
                for k in 0..f.v.len() {
                    let (a, b) = (f.v[k], f.v[(k + 1) % f.v.len()]);
                    if seen.insert(if a < b { (a, b) } else { (b, a) }) {
                        crate::view::wline(img, cam, m.positions[a as usize], m.positions[b as usize], [64, 192, 87], false);
                    }
                }
            }
        }
    }

    /// /vv [on | off | clear | tol x | cell x | radius r | sphere | extrude d [radial | normal | directional] | extrude off]
    pub fn vv_command(&mut self, arg: &str) {
        let w: Vec<&str> = arg.split_whitespace().collect();
        let num = |x: Option<&&str>| x.and_then(|x| x.parse::<f64>().ok()).filter(|v| *v > 0.0);
        match w.first().copied() {
            None => self.vv_set(!self.vv.on),
            Some("on") => self.vv_set(true),
            Some("off") => self.vv_set(false),
            Some("clear") => {
                self.vv_clear();
                self.vv_say("VV: the sketch is forgotten");
            }
            Some("tol" | "tolerance") => {
                self.vv.tol = if w.get(1) == Some(&"auto") { None } else { num(w.get(1)) };
                self.vv_say(format!("VV: tolerance {}", self.vv.tol.map(|v| v.to_string()).unwrap_or(format!("auto ({TOL_CELLS} cells)"))));
            }
            Some("cell") => {
                self.vv.cell = if w.get(1) == Some(&"auto") { None } else { num(w.get(1)) };
                self.vv_say(format!("VV: cell {}", self.vv.cell.map(|v| v.to_string()).unwrap_or("auto".into())));
            }
            Some("radius") => {
                if let Some(r) = num(w.get(1)) {
                    let c = self.vv.sphere.map(|s| s.0).unwrap_or_else(|| self.vv_sphere_now().0);
                    self.vv.sphere = Some((c, r));
                }
                self.vv_say(format!("VV: sphere radius {}", self.vv.sphere.map(|s| s.1).unwrap_or(0.0)));
            }
            Some("sphere") => {
                self.vv.sphere = Some(self.vv_sphere_now());
                self.vv_say(format!("VV: the sphere round the target (radius {:.3})", self.vv.sphere.unwrap().1));
            }
            Some("extrude") => {
                let d = w.get(1).and_then(|x| x.parse::<f64>().ok()).filter(|v| *v != 0.0);
                match (w.get(1).copied(), d) {
                    (None | Some("off"), _) => {
                        self.vv.extrude = None;
                        self.vv_say("VV: no extrusion");
                    }
                    (_, Some(d)) => {
                        let mode = match w.get(2).copied() {
                            Some("radial") => ExtrudeMode::Radial,
                            Some("directional") => ExtrudeMode::Directional,
                            _ => ExtrudeMode::Normal,
                        };
                        self.vv.extrude = Some(Extrude { mode, distance: d, direction: (mode == ExtrudeMode::Directional).then_some([0.0, 1.0, 0.0]), center: None });
                        self.vv_refill();
                        self.vv_say(format!("VV: the fill is extruded {d} ({mode:?})").to_lowercase().replace("vv:", "VV:"));
                    }
                    _ => self.vv_say("VV: /vv extrude <distance> [radial | normal | directional]"),
                }
            }
            _ => self.vv_say("VV: /vv [on | off | clear | tol <x> | cell <x> | radius <r> | sphere | extrude <d> [radial | normal | directional] | extrude off]"),
        }
        let said = self.vv.said.clone();
        self.note(said); // (the answer to the command typed)
    }

    /// /sketch on | off: the sketch shown or hidden (hidden it stays and is saved).
    pub fn sketch_command(&mut self, arg: &str) {
        self.vv.hidden = match arg.trim() {
            "on" => false,
            "off" => true,
            _ => !self.vv.hidden,
        };
        let n = self.vv.strokes.len();
        self.note(format!("sketch: {}{}", if self.vv.hidden { "hidden" } else { "shown" }, if n > 0 { format!(" ({n} strokes)") } else { String::new() }));
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::scene::Scene;
    use crate::term::Key;

    fn app() -> App {
        let mut a = App::new(Scene::empty("vv"), crate::store::Store::open(None));
        a.draw(100, 34);
        a
    }

    #[test]
    fn v_v_draws_on_the_virtual_sphere_a_click_fills_enter_keeps() {
        let mut a = app();
        a.key(Key::Char('v'));
        a.key(Key::Char('v'));
        assert!(a.vv.on);
        a.draw(100, 34);
        let (x0, w, h) = (a.pic_rect.0, a.pic_rect.2, a.pic_rect.3);
        let (cx, cy) = (x0 + w / 2, h / 2);
        // four strokes, a rough square round the middle (the ends do not quite meet)
        let sq = [((cx - 14, cy - 6), (cx + 15, cy - 6)), ((cx + 14, cy - 7), (cx + 14, cy + 7)), ((cx + 15, cy + 6), (cx - 13, cy + 6)), ((cx - 14, cy + 7), (cx - 14, cy - 5))];
        for ((x1, y1), (x2, y2)) in sq {
            a.mouse_ev(0, x1, y1, false);
            for k in 1..=8 {
                let (x, y) = ((x1 as f64 + (x2 as f64 - x1 as f64) * k as f64 / 8.0).round() as usize, (y1 as f64 + (y2 as f64 - y1 as f64) * k as f64 / 8.0).round() as usize);
                a.mouse_ev(32, x, y, false);
            }
            a.mouse_ev(0, x2, y2, true);
        }
        assert_eq!(a.vv.strokes.len(), 4, "{}", a.vv.said);
        assert!(matches!(a.vv.strokes[0].carrier, super::Carrier::Sphere(..)));
        // `.` with the pointer inside: the preview (as a click)
        a.mouse_ev(35, cx, cy, false);
        a.key(Key::Char('.'));
        assert!(a.vv.preview.is_some(), "{}", a.vv.said);
        a.vv.preview = None;
        // a click inside: the preview
        a.mouse_ev(0, cx, cy, false);
        a.mouse_ev(0, cx, cy, true);
        assert!(a.vv.preview.is_some(), "{}", a.vv.said);
        let n = a.scene.objects.len();
        a.key(Key::Enter);
        assert_eq!(a.scene.objects.len(), n + 1);
        assert!(a.scene.objects.last().unwrap().name.starts_with("vv-"));
        assert!(a.scene.objects.last().unwrap().mesh.faces.iter().all(|f| f.v.len() == 4));
        // the height handle: dragged along the fill's normal, it pushes the fill out into a closed solid; U takes it back
        let o = a.scene.objects.len() - 1;
        a.draw(100, 32);
        let flat = a.scene.objects[o].mesh.faces.len();
        let (cam, iw) = { let f = a.frame.as_ref().unwrap(); (f.cam, f.img.w) };
        let (_, knob) = a.vv_knob(&cam, iw).expect("the handle stands on the kept fill");
        let (kx, ky, _) = cam.project(knob);
        let m = a.vv.mark.as_ref().unwrap();
        let tip = cam.project(crate::math::add(m.foot, crate::math::mul(m.n, 0.01)));
        let s0 = cam.project(m.foot);
        let (dx, dy) = (tip.0 - s0.0, tip.1 - s0.1);
        let l = (dx * dx + dy * dy).sqrt();
        let cell = |x: f64, y: f64| (a.pic_rect.0 + x as usize, (y / 2.0) as usize);
        let (x0, y0) = cell(kx, ky);
        let (x1, y1) = cell(kx + dx / l * 8.0, ky + dy / l * 8.0);
        a.mouse_ev(0, x0, y0, false);
        assert!(a.vv.mark.as_ref().unwrap().drag.is_some(), "the knob is taken");
        a.mouse_ev(32, x1, y1, false);
        a.mouse_ev(3, x1, y1, true);
        let h = a.vv.mark.as_ref().unwrap().d;
        assert!(h > 0.0, "{h}");
        assert!(a.scene.objects[o].mesh.faces.len() > flat, "pushed out");
        assert!(crate::blade::closed(&a.scene.objects[o].mesh), "a closed solid");
        a.key(Key::Char('u'));
        assert_eq!(a.scene.objects[o].mesh.faces.len(), flat);
        // saved with the scene, back with it
        let j = a.vv_json().unwrap();
        let mut b = app();
        b.vv_load(&j);
        assert_eq!(b.vv.strokes.len(), 4);
        // /sketch off hides it, Esc leaves VV
        a.command("/sketch off");
        assert!(a.vv.hidden);
        a.key(Key::Esc);
        assert!(!a.vv.on);
    }
}
