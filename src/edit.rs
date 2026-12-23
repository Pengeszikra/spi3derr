// The geometry of editing: what a selection holds, extrude, delete, fill, flip, and turning / sizing / moving points
// (shared by the edit mode, Q, and the object tools outside it: G, R, S, M).
use crate::math::*;
use crate::mesh::{center_of, newell, Bounds, Face, Mesh};

/// 1 points · 2 lines · 3 faces (the keys of the edit mode)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Points,
    Lines,
    Faces,
}

/// A selection in the edit mode: point indices, lines (lower index first) or face indices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sel {
    pub points: Vec<u32>,
    pub lines: Vec<(u32, u32)>,
    pub faces: Vec<usize>,
}

impl Sel {
    pub fn is_empty(&self, m: Mode) -> bool {
        match m {
            Mode::Points => self.points.is_empty(),
            Mode::Lines => self.lines.is_empty(),
            Mode::Faces => self.faces.is_empty(),
        }
    }
    pub fn count(&self, m: Mode) -> usize {
        match m {
            Mode::Points => self.points.len(),
            Mode::Lines => self.lines.len(),
            Mode::Faces => self.faces.len(),
        }
    }
    pub fn clear(&mut self) {
        *self = Sel::default();
    }
}

pub fn line_key(a: u32, b: u32) -> (u32, u32) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Every line of the mesh once (the faces' sides).
pub fn lines(m: &Mesh) -> Vec<(u32, u32)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for f in &m.faces {
        let n = f.v.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let k = line_key(f.v[i], f.v[(i + 1) % n]);
            if k.0 != k.1 && seen.insert(k) {
                out.push(k);
            }
            if n == 2 {
                break;
            }
        }
    }
    // (an edge that is something by itself, with no face at it)
    out.extend(m.edges.iter().map(|e| line_key(e.v[0], e.v[1])).filter(|k| k.0 != k.1 && seen.insert(*k)));
    out
}

/// The lines a selection names: the lines themselves, those between the points, the outline of the faces.
pub fn lines_of(m: &Mesh, mode: Mode, s: &Sel) -> Vec<(u32, u32)> {
    match mode {
        Mode::Lines => s.lines.clone(),
        Mode::Points => lines(m).into_iter().filter(|l| s.points.contains(&l.0) && s.points.contains(&l.1)).collect(),
        Mode::Faces => {
            let mut c: std::collections::HashMap<(u32, u32), usize> = std::collections::HashMap::new();
            for f in s.faces.iter().filter_map(|&f| m.faces.get(f)) {
                for k in 0..f.v.len() {
                    *c.entry(line_key(f.v[k], f.v[(k + 1) % f.v.len()])).or_default() += 1;
                }
            }
            let mut v: Vec<(u32, u32)> = c.into_iter().filter(|x| x.1 == 1).map(|x| x.0).collect();
            v.sort();
            v
        }
    }
}

/// The face of a mesh a ray meets first (seen from either side).
pub fn face_under(m: &Mesh, o: V3, d: V3) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (fi, f) in m.faces.iter().enumerate() {
        for k in 1..f.v.len().saturating_sub(1) {
            let [a, b, c] = [f.v[0], f.v[k], f.v[k + 1]].map(|i| m.positions[i as usize]);
            let (e1, e2) = (sub(b, a), sub(c, a));
            let h = cross(d, e2);
            let det = dot(e1, h);
            if det.abs() < 1e-14 {
                continue;
            }
            let s = sub(o, a);
            let u = dot(s, h) / det;
            let q = cross(s, e1);
            let v = dot(d, q) / det;
            let t = dot(e2, q) / det;
            if u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && t > 1e-9 && best.is_none_or(|b| t < b.1) {
                best = Some((fi, t));
            }
        }
    }
    best.map(|b| b.0)
}

/// The points a selection moves.
pub fn points_of(m: &Mesh, mode: Mode, s: &Sel) -> Vec<u32> {
    let mut v: Vec<u32> = match mode {
        Mode::Points => s.points.clone(),
        Mode::Lines => s.lines.iter().flat_map(|l| [l.0, l.1]).collect(),
        Mode::Faces => s.faces.iter().filter_map(|&f| m.faces.get(f)).flat_map(|f| f.v.iter().copied()).collect(),
    };
    v.sort_unstable();
    v.dedup();
    v
}

pub fn select_all(m: &Mesh, mode: Mode) -> Sel {
    match mode {
        Mode::Points => Sel { points: (0..m.positions.len() as u32).collect(), ..Default::default() },
        Mode::Lines => Sel { lines: lines(m), ..Default::default() },
        Mode::Faces => Sel { faces: (0..m.faces.len()).collect(), ..Default::default() },
    }
}

/// Points nobody uses go, the indices of the faces, the edges and the points follow (a sharp line with no face at it goes).
pub fn compact(m: &mut Mesh) {
    let mut used = vec![false; m.positions.len()];
    for f in &m.faces {
        for &i in &f.v {
            used[i as usize] = true;
        }
    }
    for e in m.edges.iter().filter(|e| e.mat.is_some() || e.c.is_some()) {
        for i in e.v.into_iter().chain(e.c.into_iter().flatten()) {
            used[i as usize] = true;
        }
    }
    for p in &m.points {
        used[p.v as usize] = true;
    }
    let mut map = vec![u32::MAX; m.positions.len()];
    let mut pos = vec![];
    for (i, p) in m.positions.iter().enumerate() {
        if used[i] {
            map[i] = pos.len() as u32;
            pos.push(*p);
        }
    }
    m.positions = pos;
    for f in &mut m.faces {
        for i in &mut f.v {
            *i = map[*i as usize];
        }
    }
    let was = Mesh { edges: std::mem::take(&mut m.edges), points: std::mem::take(&mut m.points), extra: std::mem::take(&mut m.extra), ..Default::default() };
    m.keep_elements(&was, |i| map.get(i as usize).copied());
}

/// Shift+M in the edit mode: the points (of the lines, the faces) become one in their middle; a face left with fewer than
/// three corners goes. How many points went.
pub fn merge(m: &mut Mesh, pts: &[u32]) -> usize {
    if pts.len() < 2 {
        return 0;
    }
    let mid = center_of(&pts.iter().map(|&i| m.positions[i as usize]).collect::<Vec<_>>());
    let to = pts[0];
    m.positions[to as usize] = mid;
    let map = |i: u32| if pts.contains(&i) { to } else { i };
    for f in &mut m.faces {
        for i in &mut f.v {
            *i = map(*i);
        }
        f.v.dedup();
        while f.v.len() > 1 && f.v.first() == f.v.last() {
            f.v.pop();
        }
    }
    m.faces.retain(|f| f.v.len() > 2);
    let was = Mesh { edges: std::mem::take(&mut m.edges), points: std::mem::take(&mut m.points), extra: std::mem::take(&mut m.extra), ..Default::default() };
    m.keep_elements(&was, |i| Some(map(i)));
    let mut seen = std::collections::HashSet::new();
    m.edges.retain(|e| e.v[0] != e.v[1] && seen.insert(line_key(e.v[0], e.v[1])));
    let mut seen = std::collections::HashSet::new();
    m.points.retain(|p| seen.insert(p.v));
    compact(m);
    pts.len() - 1
}

/// Shift+X in the edit mode: a point with the faces that use it, a line with the faces on it, a face alone.
pub fn delete(m: &mut Mesh, mode: Mode, s: &Sel) -> usize {
    let before = m.faces.len();
    let has_line = |f: &Face, l: (u32, u32)| {
        let n = f.v.len();
        (0..n).any(|i| line_key(f.v[i], f.v[(i + 1) % n]) == l)
    };
    let mut k = 0;
    m.faces.retain(|f| {
        let gone = match mode {
            Mode::Points => f.v.iter().any(|i| s.points.contains(i)),
            Mode::Lines => s.lines.iter().any(|&l| has_line(f, l)),
            Mode::Faces => s.faces.contains(&k),
        };
        k += 1;
        !gone
    });
    let els = m.edges.len() + m.points.len();
    match mode {
        Mode::Points => {
            let p = &s.points;
            m.edges.retain(|e| !e.v.iter().chain(e.c.iter().flatten()).any(|i| p.contains(i)));
            m.points.retain(|q| !p.contains(&q.v));
        }
        Mode::Lines => m.edges.retain(|e| !s.lines.contains(&line_key(e.v[0], e.v[1]))),
        Mode::Faces => {}
    }
    let els = els - m.edges.len() - m.points.len();
    compact(m);
    before - m.faces.len() + els
}

/// E on faces: the selected faces are pushed off the mesh on new points, a wall joins them to where they were (the
/// sides that only one selected face has). The selected faces keep their indices; returns the new points and the
/// faces' mean normal (the direction the grab after it follows).
pub fn extrude(m: &mut Mesh, faces: &[usize]) -> (Vec<u32>, V3) {
    let (pairs, n) = extrude_pairs(m, faces);
    let mut pts: Vec<u32> = pairs.iter().map(|p| p.1).collect();
    pts.sort_unstable();
    (pts, n)
}

/// The way each point of a region of faces goes when it is pushed out (as Spider Paint's E): a flat region (all its faces
/// facing one way) has one normal, returned as None (the grab follows the mean normal, X Y Z can lock it); a curved one gives
/// every point its own: the mean of the selected faces round it, longer where faces meet at an angle, so every face moves out
/// by the same distance (a band of faces round a barrel rises as a hoop). Keyed by the point (the old index).
pub fn push_dirs(m: &Mesh, faces: &[usize]) -> Option<std::collections::HashMap<u32, V3>> {
    use std::collections::HashMap;
    let fns: Vec<V3> = faces.iter().map(|&fi| norm(newell(&m.face_points(&m.faces[fi])))).collect();
    let mut sum = [0.0; 3];
    for n in &fns {
        sum = add(sum, *n);
    }
    let avg = norm(sum);
    if len(sum) > 1e-9 && fns.iter().all(|n| dot(*n, avg) > 0.9998) {
        return None;
    }
    let mut acc: HashMap<u32, V3> = HashMap::new();
    for (k, &fi) in faces.iter().enumerate() {
        for &v in &m.faces[fi].v {
            let e = acc.entry(v).or_insert([0.0; 3]);
            *e = add(*e, fns[k]);
        }
    }
    let mut out = HashMap::new();
    for (v, t) in acc {
        let d = norm(t);
        let (mut c, mut n) = (0.0, 0.0);
        for (k, &fi) in faces.iter().enumerate() {
            if m.faces[fi].v.contains(&v) {
                c += dot(d, fns[k]);
                n += 1.0;
            }
        }
        let cos = (if n > 0.0 { c / n } else { 1.0 }).max(0.35);
        out.insert(v, mul(d, 1.0 / cos));
    }
    Some(out)
}

/// extrude, returning (old point, its new copy) pairs.
pub fn extrude_pairs(m: &mut Mesh, faces: &[usize]) -> (Vec<(u32, u32)>, V3) {
    use std::collections::HashMap;
    let mut count: HashMap<(u32, u32), usize> = HashMap::new();
    for &fi in faces {
        let f = &m.faces[fi];
        let n = f.v.len();
        for i in 0..n {
            *count.entry(line_key(f.v[i], f.v[(i + 1) % n])).or_default() += 1;
        }
    }
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut normal = [0.0; 3];
    let mut walls = vec![];
    for &fi in faces {
        let f = m.faces[fi].clone();
        normal = add(normal, newell(&m.face_points(&f)));
        let n = f.v.len();
        for i in 0..n {
            let (a, b) = (f.v[i], f.v[(i + 1) % n]);
            if count[&line_key(a, b)] == 1 {
                walls.push((a, b, f.mat.clone(), f.color.clone()));
            }
        }
        for &i in &f.v {
            map.entry(i).or_insert_with(|| {
                m.positions.push(m.positions[i as usize]);
                (m.positions.len() - 1) as u32
            });
        }
    }
    for &fi in faces {
        for i in &mut m.faces[fi].v {
            *i = map[i];
        }
    }
    // (an edge or a point inside the region goes out with it)
    for e in &mut m.edges {
        if count.get(&line_key(e.v[0], e.v[1])).is_some_and(|n| *n > 1) {
            e.v = e.v.map(|i| map[&i]);
        }
    }
    let left: std::collections::HashSet<u32> = m.faces.iter().enumerate().filter(|(i, _)| !faces.contains(i)).flat_map(|(_, f)| f.v.iter().copied()).chain(walls.iter().flat_map(|w| [w.0, w.1])).collect();
    for p in &mut m.points {
        if let Some(&n) = map.get(&p.v).filter(|_| !left.contains(&p.v)) {
            p.v = n;
        }
    }
    // a wall face keeps the winding of the face it came from: (a, b) along it, so (b, a, a', b') looks outward
    for (a, b, mat, color) in walls {
        m.faces.push(Face { v: vec![a, b, map[&b], map[&a]], mat, color, extra: vec![] });
    }
    let mut pairs: Vec<(u32, u32)> = map.into_iter().collect();
    pairs.sort_unstable();
    (pairs, norm(normal))
}

/// F: the points become one new face, wound to look away from the middle of the object; its material from a neighbour.
pub fn fill(m: &mut Mesh, pts: &[u32]) -> Option<usize> {
    if pts.len() < 3 {
        return None;
    }
    let p: Vec<V3> = pts.iter().map(|&i| m.positions[i as usize]).collect();
    let c = center_of(&p);
    // the plane: the normal of the points taken round their middle (Newell over the angle order in a rough plane)
    let mut n = [0.0; 3];
    for i in 0..p.len() {
        n = add(n, cross(sub(p[i], c), sub(p[(i + 1) % p.len()], c)));
    }
    if len(n) < 1e-12 {
        n = [0.0, 1.0, 0.0];
    }
    let n = norm(n);
    let a = norm(if n[0].abs() < 0.9 { cross(n, [1.0, 0.0, 0.0]) } else { cross(n, [0.0, 1.0, 0.0]) });
    let b = cross(n, a);
    let mut order: Vec<usize> = (0..pts.len()).collect();
    order.sort_by(|&i, &j| {
        let ai = dot(sub(p[i], c), b).atan2(dot(sub(p[i], c), a));
        let aj = dot(sub(p[j], c), b).atan2(dot(sub(p[j], c), a));
        ai.partial_cmp(&aj).unwrap()
    });
    let mut v: Vec<u32> = order.iter().map(|&i| pts[i]).collect();
    let mid = m.bounds().center;
    if dot(newell(&v.iter().map(|&i| m.positions[i as usize]).collect::<Vec<_>>()), sub(c, mid)) < 0.0 {
        v.reverse();
    }
    let near = m.faces.iter().find(|f| f.v.iter().any(|i| pts.contains(i))).or(m.faces.first());
    let (mat, color) = near.map(|f| (f.mat.clone(), f.color.clone())).unwrap_or((None, None));
    m.faces.push(Face { v, mat, color, extra: vec![] });
    Some(m.faces.len() - 1)
}

/// Alt+N / N: the faces turn round (their winding reversed).
pub fn flip(m: &mut Mesh, faces: &[usize]) {
    for &f in faces {
        if let Some(f) = m.faces.get_mut(f) {
            f.v.reverse();
        }
    }
}

// ---- moving points: the transforms of G, R, S (applied to the points as they were when the tool started)

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Xf {
    Move(V3),
    /// pivot, unit axis, angle (radians)
    Turn(V3, V3, f64),
    /// pivot, factors per axis
    Size(V3, V3),
}

pub fn apply(x: Xf, p: V3) -> V3 {
    match x {
        Xf::Move(d) => add(p, d),
        Xf::Turn(c, a, t) => rotate_about(p, c, a, t),
        Xf::Size(c, k) => [c[0] + (p[0] - c[0]) * k[0], c[1] + (p[1] - c[1]) * k[1], c[2] + (p[2] - c[2]) * k[2]],
    }
}

pub fn transform(m: &mut Mesh, x: Xf) {
    for p in &mut m.positions {
        *p = apply(x, *p);
    }
    if let Xf::Size(_, k) = x {
        // a mirror (an odd number of negative factors) turns every face inside out: wind them back
        if k[0] * k[1] * k[2] < 0.0 {
            for f in &mut m.faces {
                f.v.reverse();
            }
        }
    }
}

/// A model kept with its foot (the middle of the bottom of its box) at the origin, put down at `at` standing on a
/// surface whose normal is `up` (its own up turned to it).
pub fn place(model: &Mesh, at: V3, up: V3) -> Mesh {
    let mut m = model.clone();
    let up = norm(up);
    let y = [0.0, 1.0, 0.0];
    let c = dot(y, up).clamp(-1.0, 1.0);
    if c < 0.999_999 {
        let axis = if c < -0.999_999 { [1.0, 0.0, 0.0] } else { norm(cross(y, up)) };
        transform(&mut m, Xf::Turn([0.0; 3], axis, c.acos()));
    }
    transform(&mut m, Xf::Move(at));
    m
}

/// The meshes moved so the foot of them all is at the origin.
pub fn to_origin(meshes: &mut [Mesh]) {
    let mut b: Option<Bounds> = None;
    for m in meshes.iter() {
        if m.positions.is_empty() {
            continue;
        }
        let mb = m.bounds();
        b = Some(b.map_or(mb, |a| Bounds::union(&a, &mb)));
    }
    if let Some(b) = b {
        let f = b.foot();
        for m in meshes.iter_mut() {
            m.translate(mul(f, -1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn closed(m: &Mesh) -> bool {
        // every line is used by exactly two faces, once each way
        let mut c = std::collections::HashMap::new();
        for f in &m.faces {
            for i in 0..f.v.len() {
                *c.entry((f.v[i], f.v[(i + 1) % f.v.len()])).or_insert(0) += 1;
            }
        }
        c.iter().all(|(&(a, b), &n)| n == 1 && c.get(&(b, a)) == Some(&1))
    }
    #[test]
    fn a_band_round_a_barrel_rises_as_a_hoop() {
        // a 12-sided tube, three rows of quads: the middle row pushed out along its own normals
        let n = 12;
        let mut m = Mesh::default();
        for y in [0.0, 0.4, 0.6, 1.0] {
            for i in 0..n {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                m.positions.push([0.5 * a.cos(), y, 0.5 * a.sin()]);
            }
        }
        for r in 0..3u32 {
            for i in 0..n as u32 {
                let (a, b) = (r * n as u32 + i, r * n as u32 + (i + 1) % n as u32);
                m.faces.push(Face { v: vec![a, a + n as u32, b + n as u32, b], mat: Some("wood".into()), color: Some("#a86".into()), extra: vec![] });
            }
        }
        let band: Vec<usize> = (n..2 * n).collect();
        let dirs = push_dirs(&m, &band).expect("a curved region has its own normals");
        let (pairs, _) = extrude_pairs(&mut m, &band);
        assert_eq!(m.faces.len(), 3 * n + 2 * n); // only the band's two outlines get walls
        for (old, new) in pairs {
            m.positions[new as usize] = add(m.positions[new as usize], mul(dirs[&old], 0.1));
            let p = m.positions[new as usize];
            let r = (p[0] * p[0] + p[2] * p[2]).sqrt();
            assert!((r - (0.5 + 0.1 / (std::f64::consts::PI / n as f64).cos())).abs() < 1e-9, "r = {r}");
        }
        // one face: flat, the grab follows its normal
        let mut c = Mesh::cube([1.0; 3], [0.0; 3], "wood", "#fff");
        assert!(push_dirs(&c, &[0]).is_none());
        let _ = extrude(&mut c, &[0]);
    }
    #[test]
    fn extrude_keeps_it_closed_and_outward() {
        let mut m = Mesh::cube([1.0; 3], [0.0; 3], "wood", "#fff");
        let top = m.faces.iter().position(|f| newell(&m.face_points(f))[1] > 0.9).unwrap();
        let (pts, n) = extrude(&mut m, &[top]);
        assert_eq!(pts.len(), 4);
        assert!((n[1] - 1.0).abs() < 1e-9);
        for &p in &pts {
            m.positions[p as usize][1] += 1.0;
        }
        compact(&mut m);
        assert_eq!(m.faces.len(), 10);
        assert!(closed(&m));
        let c = m.bounds().center;
        for f in &m.faces {
            let pts = m.face_points(f);
            assert!(dot(newell(&pts), sub(center_of(&pts), c)) > 0.0);
        }
        assert!((m.bounds().max[1] - 1.5).abs() < 1e-9);
    }
    #[test]
    fn delete_and_fill_close_the_hole_again() {
        let mut m = Mesh::cube([1.0; 3], [0.0; 3], "wood", "#fff");
        let top = m.faces.iter().position(|f| newell(&m.face_points(f))[1] > 0.9).unwrap();
        let ring = m.faces[top].v.clone();
        delete(&mut m, Mode::Faces, &Sel { faces: vec![top], ..Default::default() });
        assert_eq!(m.faces.len(), 5);
        let f = fill(&mut m, &ring).unwrap();
        assert!(newell(&m.face_points(&m.faces[f]))[1] > 0.9);
        assert!(closed(&m));
        // a point takes its three faces with it
        delete(&mut m, Mode::Points, &Sel { points: vec![0], ..Default::default() });
        assert_eq!(m.faces.len(), 3);
    }
    #[test]
    fn lines_once_each() {
        let m = Mesh::cube([1.0; 3], [0.0; 3], "wood", "#fff");
        assert_eq!(lines(&m).len(), 12);
        assert_eq!(points_of(&m, Mode::Faces, &Sel { faces: vec![0, 1], ..Default::default() }).len(), 8);
    }
    #[test]
    fn place_stands_on_a_wall() {
        let mut m = Mesh::cube([1.0, 2.0, 1.0], [0.0; 3], "wood", "#fff");
        to_origin(std::slice::from_mut(&mut m));
        assert_eq!(m.bounds().foot(), [0.0; 3]);
        let p = place(&m, [5.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        let b = p.bounds();
        assert!((b.min[0] - 5.0).abs() < 1e-9 && (b.max[0] - 7.0).abs() < 1e-9);
        let mut q = m.clone();
        transform(&mut q, Xf::Size([0.0; 3], [-1.0, 1.0, 1.0]));
        let c = q.bounds().center;
        for f in &q.faces {
            let pts = q.face_points(f);
            assert!(dot(newell(&pts), sub(center_of(&pts), c)) > 0.0);
        }
    }
}
