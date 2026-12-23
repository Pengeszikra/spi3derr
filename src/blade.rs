// The blade (Y Y), from Spider Paint / Spider-Diorama: a simple katana lying on the surface the cross points at. `.` sends
// it through the object it stands on, along the plane of its flat (through its foot): a closed solid is cut into closed
// halves (the cut gets a face of the current material), an open surface is only cut through. The smaller side goes, the
// bigger side stays. The katana itself is no part of the scene: it is drawn as lines over the picture.
use crate::math::*;
use crate::mesh::{EdgeEl, Face, PointEl, Mesh};
use std::collections::HashMap;

/// A katana `l` long lying with its edge on the surface at `f` (its foot: the cut's point), `n` up from the surface, `u`
/// along the blade (toward the tip): the blade (a slightly curved strip, sharp below, its spine above), the guard, the
/// grip and the cap. Local x along u, y along n, z across.
pub fn katana(f: V3, n: V3, u: V3, l: f64) -> Mesh {
    let w = cross(u, n);
    let p = |x: f64, y: f64, z: f64| add(f, add(mul(u, x), add(mul(n, y), mul(w, z))));
    let (x0, x1, nn) = (-0.3 * l, 0.5 * l, 12usize);
    let (hb, t) = (0.045 * l, 0.011 * l);
    let mut m = Mesh::default();
    let mut st = vec![];
    for k in 0..=nn {
        let s = k as f64 / nn as f64;
        let x = x0 + (x1 - x0) * s;
        let e = 0.2 * x * x / l; // the curve: the edge bulges down, lowest at the foot
        let tip = ((s - 0.875) / 0.125).max(0.0);
        let raise = hb * (1.0 - (1.0 - tip * tip).max(0.0).sqrt());
        let i = m.positions.len() as u32;
        let th = t / 2.0 * (1.0 - tip * 0.6);
        m.positions.extend([p(x, e + raise, 0.0), p(x, e + hb, th), p(x, e + hb, -th)]);
        st.push([i, i + 1, i + 2]);
    }
    let face = |v: Vec<u32>, c: &str| Face { v, color: Some(c.into()), ..Default::default() };
    for k in 0..nn {
        let ([e0, f0, b0], [e1, f1, b1]) = (st[k], st[k + 1]);
        m.faces.push(face(vec![e0, e1, f1, f0], "#d6dce2"));
        m.faces.push(face(vec![e0, b0, b1, e1], "#d6dce2"));
        m.faces.push(face(vec![f0, f1, b1, b0], "#aeb6bf"));
    }
    m.faces.push(face(st[0].to_vec(), "#aeb6bf"));
    // behind the guard the grip goes on along the blade's tangent there (rising backward)
    let slope = 0.4 * x0 / l;
    let back = norm(sub(mul(n, -slope), u));
    let up2 = norm(sub(n, mul(back, dot(n, back))));
    let base = p(x0, 0.2 * x0 * x0 / l + hb / 2.0, 0.0);
    let along = |d: f64, h: f64| add(base, add(mul(back, d), mul(up2, h)));
    let axes = [mul(back, -1.0), up2, w];
    for (size, at, c) in [
        ([0.012 * l, 0.11 * l, 0.085 * l], along(0.006 * l, 0.0), "#3d3128"),
        ([0.24 * l, 0.04 * l, 0.03 * l], along(0.132 * l, -0.004 * l), "#2a2a33"),
        ([0.014 * l, 0.046 * l, 0.036 * l], along(0.259 * l, -0.004 * l), "#8a6a3a"),
    ] {
        let b = m.positions.len() as u32;
        for k in 0..8 {
            let s = [if k & 1 == 0 { -0.5 } else { 0.5 }, if k & 2 == 0 { -0.5 } else { 0.5 }, if k & 4 == 0 { -0.5 } else { 0.5 }];
            m.positions.push(add(at, add(mul(axes[0], s[0] * size[0]), add(mul(axes[1], s[1] * size[1]), mul(axes[2], s[2] * size[2])))));
        }
        for q in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
            m.faces.push(face(q.iter().map(|&i| b + i).collect(), c));
        }
    }
    m
}

/// The plane of the blade standing at `f` on a surface with up `n`, its length along `u`: through the foot, square to
/// the flat.
pub fn plane_normal(n: V3, u: V3) -> V3 {
    norm(cross(u, n))
}

/// Closed: every line of the mesh is used once each way.
pub fn closed(m: &Mesh) -> bool {
    let mut dir: HashMap<(u32, u32), i32> = HashMap::new();
    for f in &m.faces {
        for k in 0..f.v.len() {
            *dir.entry((f.v[k], f.v[(k + 1) % f.v.len()])).or_default() += 1;
        }
    }
    !m.faces.is_empty() && dir.iter().all(|(&(a, b), &c)| c == 1 && dir.get(&(b, a)) == Some(&1))
}

/// How much there is: the volume of a closed mesh, the area of an open one counted as a thin plate.
pub fn measure(m: &Mesh) -> f64 {
    let (mut vol, mut area) = (0.0, 0.0);
    for f in &m.faces {
        let p = m.face_points(f);
        for i in 1..p.len().saturating_sub(1) {
            vol += dot(p[0], cross(p[i], p[i + 1]));
            area += len(cross(sub(p[i], p[0]), sub(p[i + 1], p[0]))) / 2.0;
        }
    }
    if closed(m) { vol.abs() / 6.0 } else { area * m.bounds().radius.max(1e-9) * 1e-3 }
}

/// Ear clipping of a simple polygon, counter-clockwise (positive area); points standing on another one (the two sides of
/// a bridge into a hole) do not block an ear.
fn ear_clip(p: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = p.len();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = vec![];
    let cr = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let same = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12;
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n + 10 {
        guard += 1;
        let m = idx.len();
        let mut cut = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (p[ia], p[ib], p[ic]);
            if cr(a, b, c) <= 1e-15 {
                continue;
            }
            let blocked = idx.iter().any(|&j| {
                let q = p[j];
                j != ia && j != ib && j != ic && !same(q, a) && !same(q, b) && !same(q, c) && cr(a, b, q) >= 0.0 && cr(b, c, q) >= 0.0 && cr(c, a, q) >= 0.0
            });
            if blocked {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(i);
            cut = true;
            break;
        }
        if !cut {
            break;
        }
    }
    if idx.len() >= 3 {
        for k in 1..idx.len() - 1 {
            out.push([idx[0], idx[k], idx[k + 1]]);
        }
    }
    out
}

/// One side of a cut, compacted (the points nothing uses dropped).
fn compact(pos: &[V3], faces: Vec<Face>, edges: Vec<EdgeEl>, points: Vec<PointEl>) -> Mesh {
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut positions = vec![];
    let mut to = |i: u32| {
        *map.entry(i).or_insert_with(|| {
            positions.push(pos[i as usize]);
            (positions.len() - 1) as u32
        })
    };
    let faces = faces
        .into_iter()
        .map(|mut f| {
            for i in &mut f.v {
                *i = to(*i);
            }
            f
        })
        .collect();
    let edges = edges.into_iter().map(|e| EdgeEl { v: e.v.map(&mut to), c: e.c.map(|c| c.map(&mut to)), ..e }).collect();
    let points = points.into_iter().map(|p| PointEl { v: to(p.v), ..p }).collect();
    Mesh { positions, faces, edges, points, extra: vec![] }
}

/// The cut face of one side: the side's open rim (all on the plane) chained into loops, holes bridged into the loop round
/// them, each loop ear-clipped in the plane; facing `out`.
fn caps(pos: &[V3], faces: &[Face], n: V3, out: V3, style: &Face) -> Vec<Face> {
    let mut dir: HashMap<(u32, u32), ()> = HashMap::new();
    for f in faces {
        for k in 0..f.v.len() {
            dir.insert((f.v[k], f.v[(k + 1) % f.v.len()]), ());
        }
    }
    // the rim: lines with no partner, turned round (the cap runs the other way to the faces it borders)
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(a, b) in dir.keys() {
        if !dir.contains_key(&(b, a)) {
            next.entry(b).or_default().push(a);
        }
    }
    let mut loops: Vec<Vec<u32>> = vec![];
    while let Some(&start) = next.iter().find(|(_, v)| !v.is_empty()).map(|(k, _)| k) {
        let mut lp = vec![start];
        let mut at = start;
        loop {
            let Some(v) = next.get_mut(&at) else { break };
            let Some(nx) = v.pop() else { break };
            if nx == start {
                break;
            }
            lp.push(nx);
            at = nx;
            if lp.len() > pos.len() + 2 {
                break;
            }
        }
        if lp.len() >= 3 {
            loops.push(lp);
        }
    }
    // the plane's 2D frame, its normal along `out`
    let helper = if n[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let e1 = norm(cross(helper, out));
    let e2 = cross(out, e1);
    let flat = |i: u32| (dot(pos[i as usize], e1), dot(pos[i as usize], e2));
    let area2 = |lp: &[u32]| {
        let mut a = 0.0;
        for k in 0..lp.len() {
            let (p, q) = (flat(lp[k]), flat(lp[(k + 1) % lp.len()]));
            a += p.0 * q.1 - q.0 * p.1;
        }
        a
    };
    let inside = |pt: (f64, f64), lp: &[u32]| {
        let mut c = false;
        for k in 0..lp.len() {
            let (a, b) = (flat(lp[k]), flat(lp[(k + 1) % lp.len()]));
            if (a.1 > pt.1) != (b.1 > pt.1) && pt.0 < a.0 + (b.0 - a.0) * (pt.1 - a.1) / (b.1 - a.1) {
                c = !c;
            }
        }
        c
    };
    // counter-clockwise (seen from `out`): outer rims; clockwise: holes
    let (mut outers, holes): (Vec<Vec<u32>>, Vec<Vec<u32>>) = loops.into_iter().partition(|l| area2(l) > 0.0);
    for h in holes {
        let Some(oi) = outers.iter().position(|o| inside(flat(h[0]), o)) else { continue };
        // bridge: the hole's rightmost point to the nearest point of the outer rim
        let (hk, _) = h.iter().enumerate().max_by(|a, b| flat(*a.1).0.partial_cmp(&flat(*b.1).0).unwrap()).unwrap();
        let hp = flat(h[hk]);
        let o = &outers[oi];
        let (ok, _) = o
            .iter()
            .enumerate()
            .map(|(k, &i)| (k, { let q = flat(i); (q.0 - hp.0).powi(2) + (q.1 - hp.1).powi(2) }))
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .unwrap();
        let mut merged: Vec<u32> = o[..=ok].to_vec();
        for j in 0..=h.len() {
            merged.push(h[(hk + j) % h.len()]);
        }
        merged.push(o[ok]);
        merged.extend_from_slice(&o[ok + 1..]);
        outers[oi] = merged;
    }
    let mut out_faces = vec![];
    for lp in outers {
        let pts: Vec<(f64, f64)> = lp.iter().map(|&i| flat(i)).collect();
        for t in ear_clip(&pts) {
            let v = vec![lp[t[0]], lp[t[1]], lp[t[2]]];
            let tn = cross(sub(pos[v[1] as usize], pos[v[0] as usize]), sub(pos[v[2] as usize], pos[v[0] as usize]));
            let v = if dot(tn, out) < 0.0 { vec![v[0], v[2], v[1]] } else { v };
            out_faces.push(Face { v, ..style.clone() });
        }
    }
    out_faces
}

/// The mesh cut by the plane through `at` with normal `n`: (the side n points to, the other side); either may be empty.
/// A closed mesh gives closed halves (the cut face in `style`'s material); an open one is only split.
pub fn cut(m: &Mesh, at: V3, n: V3, style: &Face) -> Result<(Mesh, Mesh), String> {
    let n = norm(n);
    let eps = 1e-9 * m.bounds().radius.max(1.0);
    let d: Vec<f64> = m.positions.iter().map(|p| dot(sub(*p, at), n)).collect();
    if d.iter().all(|&x| x >= -eps) || d.iter().all(|&x| x <= eps) {
        return Err("the blade does not go through it".into());
    }
    let solid = closed(m);
    let mut pos = m.positions.clone();
    let mut cuts: HashMap<(u32, u32), u32> = HashMap::new();
    let mut at_cut = |pos: &mut Vec<V3>, i: u32, j: u32| -> u32 {
        let key = if i < j { (i, j) } else { (j, i) };
        *cuts.entry(key).or_insert_with(|| {
            let t = d[i as usize] / (d[i as usize] - d[j as usize]);
            pos.push(lerp(m.positions[i as usize], m.positions[j as usize], t));
            (pos.len() - 1) as u32
        })
    };
    let (mut front, mut back) = (vec![], vec![]);
    for f in &m.faces {
        let ds: Vec<f64> = f.v.iter().map(|&i| d[i as usize]).collect();
        if ds.iter().all(|&x| x >= -eps) {
            front.push(f.clone());
            continue;
        }
        if ds.iter().all(|&x| x <= eps) {
            back.push(f.clone());
            continue;
        }
        let (mut fp, mut bp) = (vec![], vec![]);
        for k in 0..f.v.len() {
            let (i, j) = (f.v[k], f.v[(k + 1) % f.v.len()]);
            let (di, dj) = (d[i as usize], d[j as usize]);
            if di >= -eps {
                fp.push(i);
            }
            if di <= eps {
                bp.push(i);
            }
            if (di > eps && dj < -eps) || (di < -eps && dj > eps) {
                let x = at_cut(&mut pos, i, j);
                fp.push(x);
                bp.push(x);
            }
        }
        if fp.len() >= 3 {
            front.push(Face { v: fp, ..f.clone() });
        }
        if bp.len() >= 3 {
            back.push(Face { v: bp, ..f.clone() });
        }
    }
    // the rods, sharp lines and balls: each on its side, a line across the blade in two (a curve there goes straight)
    let (mut fe, mut be) = (vec![], vec![]);
    for e in &m.edges {
        let [i, j] = e.v;
        let (di, dj) = (d[i as usize], d[j as usize]);
        if (di > eps && dj < -eps) || (di < -eps && dj > eps) {
            let x = at_cut(&mut pos, i, j);
            let half = |i: u32| EdgeEl { v: [i, x], c: None, ..e.clone() };
            let (a, b) = if di > 0.0 { (i, j) } else { (j, i) };
            fe.push(half(a));
            be.push(half(b));
        } else if di >= -eps && dj >= -eps {
            fe.push(e.clone());
        } else {
            be.push(e.clone());
        }
    }
    let (fp, bp): (Vec<PointEl>, Vec<PointEl>) = m.points.iter().cloned().partition(|p| d[p.v as usize] >= -eps);
    if solid {
        let cf = caps(&pos, &front, n, mul(n, -1.0), style);
        let cb = caps(&pos, &back, n, n, style);
        front.extend(cf);
        back.extend(cb);
    }
    Ok((compact(&pos, front, fe, fp), compact(&pos, back, be, bp)))
}

// ---- the blade in the workshop

use crate::app::App;
use crate::render::{Camera, Image};
use crate::term::Key;

/// The blade while it is out: it lies where the cross points at a surface, turned `turn` radians round the surface's up
/// from across the view.
#[derive(Clone, Debug, Default)]
pub struct Blade {
    pub turn: f64,
}

/// Where the blade lies now: its foot, the surface's up, its length's way, its length, and the object under it.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub at: V3,
    pub n: V3,
    pub u: V3,
    pub l: f64,
    pub obj: usize,
}

impl App {
    pub fn blade_pose(&self) -> Option<Pose> {
        let b = self.blade.as_ref()?;
        let (o, f, at) = self.aim_hit()?;
        if o < 0 || f < 0 {
            return None;
        }
        let ob = self.scene.objects.get(o as usize)?.shown();
        let face = ob.faces.get(f as usize)?;
        let mut n = [0.0; 3];
        let p = ob.face_points(face);
        for k in 0..p.len() {
            let (a, c) = (p[k], p[(k + 1) % p.len()]);
            n[0] += (a[1] - c[1]) * (a[2] + c[2]);
            n[1] += (a[2] - c[2]) * (a[0] + c[0]);
            n[2] += (a[0] - c[0]) * (a[1] + c[1]);
        }
        if len(n) < 1e-12 {
            return None;
        }
        let n = norm(n);
        let (r, _, f) = self.cam.basis();
        let mut u = cross(n, f);
        if len(u) < 1e-6 {
            u = sub(r, mul(n, dot(r, n)));
        }
        let u = rotate_about(norm(u), [0.0; 3], n, b.turn);
        let dist = len(sub(at, self.cam.eye));
        let l = (ob.bounds().radius * 1.6).min(dist * 0.6).max(0.05 * self.unit.max(1e-3));
        Some(Pose { at, n, u, l, obj: o as usize })
    }

    /// Y Y: the blade out, or away.
    pub fn toggle_blade(&mut self) {
        if self.blade.take().is_some() {
            return self.note("blade away");
        }
        if self.edit.is_some() {
            return self.note("the blade works outside the edit mode: Q out, then Y Y");
        }
        if self.vv.on {
            self.vv.on = false;
        }
        self.blade = Some(Blade::default());
        self.note("blade: it lies where the cross points · , < > turn it · . cuts (the smaller part goes) · Esc or Y Y: away");
    }

    /// The keys while the blade is out; true when used.
    pub fn blade_key(&mut self, k: Key) -> bool {
        let Some(b) = self.blade.as_mut() else { return false };
        match k {
            Key::Char('.') => self.blade_cut(),
            Key::Char(',') => b.turn += 15.0 * DEG,
            Key::Char('<') => b.turn += 90.0 * DEG,
            Key::Char('>') => b.turn -= 90.0 * DEG,
            Key::Esc => {
                self.blade = None;
                self.note("blade away");
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// `.`: the blade goes down through the object it lies on; the smaller side goes.
    pub fn blade_cut(&mut self) {
        let Some(p) = self.blade_pose() else { return self.note("blade: point the cross at a surface to cut") };
        if self.locked_note(&[p.obj]) {
            return;
        }
        let m = self.scene.palette.get(self.mat).cloned();
        let style = Face { mat: m.as_ref().map(|m| m.name.clone()), color: m.as_ref().map(|m| m.color.clone()), ..Default::default() };
        let mesh = self.scene.objects[p.obj].mesh.clone();
        match cut(&mesh, p.at, plane_normal(p.n, p.u), &style) {
            Err(e) => self.note(format!("blade: not cut ({e})")),
            Ok((f, b)) => {
                let (keep, gone) = if f.faces.is_empty() || b.faces.is_empty() {
                    return self.note("blade: not cut (the blade does not go through it)");
                } else if measure(&f) >= measure(&b) {
                    (f, b)
                } else {
                    (b, f)
                };
                self.push_undo();
                let pieces = gone.faces.len();
                self.scene.objects[p.obj].mesh = keep;
                self.after_change();
                self.note(format!("blade: cut, the smaller part ({pieces} faces) thrown away · . cuts again · U takes it back · Esc: away"));
            }
        }
    }

    /// The blade drawn as steel lines on the picture.
    pub fn blade_marks(&self, img: &mut Image, cam: &Camera, pose: Option<Pose>) {
        let Some(p) = pose else { return };
        let k = katana(p.at, p.n, p.u, p.l);
        let mut seen = std::collections::HashSet::new();
        for f in &k.faces {
            let c = match f.color.as_deref() {
                Some("#d6dce2") | Some("#aeb6bf") => [214, 220, 226],
                _ => [170, 130, 90],
            };
            for j in 0..f.v.len() {
                let (a, b) = (f.v[j], f.v[(j + 1) % f.v.len()]);
                if seen.insert(if a < b { (a, b) } else { (b, a) }) {
                    crate::view::wline(img, cam, k.positions[a as usize], k.positions[b as usize], c, false);
                }
            }
        }
        // the cut's line on the surface: where the plane crosses it, along the blade
        crate::view::wline(img, cam, sub(p.at, mul(p.u, p.l * 0.6)), add(p.at, mul(p.u, p.l * 0.6)), [255, 169, 77], false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> Face {
        Face { mat: Some("cut".into()), color: Some("#ff0000".into()), ..Default::default() }
    }

    #[test]
    fn a_cube_cut_off_centre_gives_two_closed_boxes_and_the_bigger_is_the_bigger() {
        let m = Mesh::cube([2.0; 3], [0.0; 3], "steel", "#888888");
        let (f, b) = cut(&m, [0.5, 0.0, 0.0], [1.0, 0.0, 0.0], &style()).unwrap();
        assert!(closed(&f) && closed(&b));
        assert!((measure(&f) - 0.5 * 4.0).abs() < 1e-9, "{}", measure(&f));
        assert!((measure(&b) - 1.5 * 4.0).abs() < 1e-9, "{}", measure(&b));
        assert!(f.faces.iter().any(|x| x.mat.as_deref() == Some("cut")));
    }

    #[test]
    fn a_ring_cut_across_keeps_its_hole_closed() {
        // a square tube (a frame) along z, cut across z: the cut face is a square with a square hole
        let mut m = Mesh::default();
        let (o, i) = (2.0, 1.0);
        let ring = |r: f64, z: f64| vec![[-r, -r, z], [r, -r, z], [r, r, z], [-r, r, z]];
        for (r, z) in [(o, -1.0), (o, 1.0), (i, -1.0), (i, 1.0)] {
            m.positions.extend(ring(r, z));
        }
        let q = |a: u32, b: u32, c: u32, d: u32| Face { v: vec![a, b, c, d], ..Default::default() };
        for k in 0..4u32 {
            let k1 = (k + 1) % 4;
            m.faces.push(q(k, k1, 4 + k1, 4 + k)); // outside
            m.faces.push(q(8 + k1, 8 + k, 12 + k, 12 + k1)); // inside
            m.faces.push(q(k1, k, 8 + k, 8 + k1)); // the end at z = -1
            m.faces.push(q(4 + k, 4 + k1, 12 + k1, 12 + k)); // the end at z = 1
        }
        assert!(closed(&m));
        let v0 = measure(&m);
        let (f, b) = cut(&m, [0.0, 0.0, 0.3], [0.0, 0.0, 1.0], &style()).unwrap();
        assert!(closed(&f) && closed(&b));
        assert!((measure(&f) + measure(&b) - v0).abs() < 1e-9);
        assert!((measure(&f) - 12.0 * 0.7).abs() < 1e-9, "{}", measure(&f));
    }

    #[test]
    fn an_open_sheet_is_only_split_and_a_miss_says_so() {
        let mut m = Mesh::default();
        m.positions = vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
        m.faces.push(Face { v: vec![0, 3, 2, 1], ..Default::default() });
        let (f, b) = cut(&m, [0.5, 0.0, 0.0], [1.0, 0.0, 0.0], &style()).unwrap();
        assert_eq!((f.faces.len(), b.faces.len()), (1, 1));
        assert!(cut(&m, [5.0, 0.0, 0.0], [1.0, 0.0, 0.0], &style()).is_err());
    }

    #[test]
    fn the_katana_lies_on_the_surface_along_u() {
        let k = katana([0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 1.0);
        let b = k.bounds();
        assert!(b.min[1] > -0.06 && b.min[1] < 0.03, "{:?}", b.min);
        assert!(b.max[0] > 0.45 && b.min[0] < -0.5, "{:?}", b);
    }
}
