// Mesh = { positions: [[x, y, z]…], faces: [{ v: [i, j, k…], mat?, color? }] } as in the 3Draft engine: faces are CCW
// seen from outside, a face names a palette material and keeps its colour as a fallback.
use crate::json::Json;
use crate::math::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub v: Vec<u32>,
    pub mat: Option<String>,
    pub color: Option<String>,
    /// other keys of the face in the file (kept on save)
    pub extra: Vec<(String, Json)>,
}

/// An edge that is something by itself (the file's mesh.edges): a rod of its material, a sharp line of a curved surface
/// (`crease`), a curve (`c`: its two control points).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgeEl {
    pub v: [u32; 2],
    pub mat: Option<String>,
    pub color: Option<String>,
    pub crease: bool,
    pub c: Option<[u32; 2]>,
    pub extra: Vec<(String, Json)>,
}

/// A point that is something by itself (mesh.points): a ball of its material.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointEl {
    pub v: u32,
    pub mat: Option<String>,
    pub color: Option<String>,
    pub extra: Vec<(String, Json)>,
}

impl EdgeEl {
    pub fn says_something(&self) -> bool {
        self.mat.is_some() || self.crease || self.c.is_some() || !self.extra.is_empty()
    }
    fn from_json(j: &Json, n: u32) -> Option<EdgeEl> {
        let pair = |j: &Json| -> Option<[u32; 2]> {
            let a: Vec<u32> = j.arr().iter().filter_map(|i| i.num()).filter(|i| *i >= 0.0 && *i < n as f64).map(|i| i as u32).collect();
            (j.arr().len() == 2 && a.len() == 2).then(|| [a[0], a[1]])
        };
        let mut e = EdgeEl { v: pair(j.get("v"))?, ..Default::default() };
        for (k, x) in j.obj() {
            match (k.as_str(), x) {
                ("v", _) => {}
                ("mat", Json::Str(s)) => e.mat = Some(s.clone()),
                ("color", Json::Str(s)) => e.color = Some(s.clone()),
                ("crease", Json::Bool(b)) => e.crease = *b,
                ("c", c) if pair(c).is_some() => e.c = pair(c),
                _ => e.extra.push((k.clone(), x.clone())),
            }
        }
        Some(e)
    }
    fn to_json(&self) -> Json {
        let two = |v: [u32; 2]| Json::Arr(v.iter().map(|&i| Json::Num(i as f64)).collect());
        let mut kv = vec![("v".to_string(), two(self.v))];
        kv.extend(self.mat.iter().map(|m| ("mat".to_string(), Json::str_of(m))));
        kv.extend(self.color.iter().map(|m| ("color".to_string(), Json::str_of(m))));
        if self.crease {
            kv.push(("crease".into(), Json::Bool(true)));
        }
        kv.extend(self.c.iter().map(|&c| ("c".to_string(), two(c))));
        kv.extend(self.extra.iter().cloned());
        Json::Obj(kv)
    }
}

impl PointEl {
    fn from_json(j: &Json, n: u32) -> Option<PointEl> {
        let v = j.get("v").num().filter(|i| *i >= 0.0 && *i < n as f64)? as u32;
        let mut p = PointEl { v, ..Default::default() };
        for (k, x) in j.obj() {
            match (k.as_str(), x) {
                ("v", _) => {}
                ("mat", Json::Str(s)) => p.mat = Some(s.clone()),
                ("color", Json::Str(s)) => p.color = Some(s.clone()),
                _ => p.extra.push((k.clone(), x.clone())),
            }
        }
        Some(p)
    }
    fn to_json(&self) -> Json {
        let mut kv = vec![("v".to_string(), Json::Num(self.v as f64))];
        kv.extend(self.mat.iter().map(|m| ("mat".to_string(), Json::str_of(m))));
        kv.extend(self.color.iter().map(|m| ("color".to_string(), Json::str_of(m))));
        kv.extend(self.extra.iter().cloned());
        Json::Obj(kv)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<V3>,
    pub faces: Vec<Face>,
    pub edges: Vec<EdgeEl>,
    pub points: Vec<PointEl>,
    /// other keys of the mesh in the file (kept on save)
    pub extra: Vec<(String, Json)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: V3,
    pub max: V3,
    pub center: V3,
    pub radius: f64,
}

impl Bounds {
    pub fn empty() -> Bounds {
        Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3], center: [0.0; 3], radius: 0.0 }
    }
    pub fn of_points<'a>(pts: impl Iterator<Item = &'a V3> + Clone) -> Bounds {
        let mut b = Bounds::empty();
        for p in pts.clone() {
            for a in 0..3 {
                b.min[a] = b.min[a].min(p[a]);
                b.max[a] = b.max[a].max(p[a]);
            }
        }
        if b.min[0] > b.max[0] {
            return Bounds { min: [0.0; 3], max: [0.0; 3], center: [0.0; 3], radius: 0.0 };
        }
        b.center = mul(add(b.min, b.max), 0.5);
        b.radius = pts.map(|p| len(sub(*p, b.center))).fold(0.0, f64::max);
        b
    }
    pub fn union(a: &Bounds, b: &Bounds) -> Bounds {
        if a.radius == 0.0 && a.min == a.max && a.min == [0.0; 3] {
            return *b;
        }
        let min = [a.min[0].min(b.min[0]), a.min[1].min(b.min[1]), a.min[2].min(b.min[2])];
        let max = [a.max[0].max(b.max[0]), a.max[1].max(b.max[1]), a.max[2].max(b.max[2])];
        let center = mul(add(min, max), 0.5);
        Bounds { min, max, center, radius: len(sub(max, min)) / 2.0 }
    }
    /// the middle of the bottom face of the box (the "foot": what a placed thing stands on, what it turns about)
    pub fn foot(&self) -> V3 {
        [self.center[0], self.min[1], self.center[2]]
    }
    pub fn size(&self) -> V3 {
        sub(self.max, self.min)
    }
    pub fn contains(&self, p: V3) -> bool {
        (0..3).all(|a| p[a] >= self.min[a] && p[a] <= self.max[a])
    }
}

impl Mesh {
    pub fn bounds(&self) -> Bounds {
        Bounds::of_points(self.positions.iter())
    }
    pub fn face_points(&self, f: &Face) -> Vec<V3> {
        f.v.iter().map(|&i| self.positions[i as usize]).collect()
    }
    pub fn translate(&mut self, d: V3) {
        for p in &mut self.positions {
            *p = add(*p, d);
        }
    }
    pub fn append(&mut self, other: &Mesh) {
        let off = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        for f in &other.faces {
            self.faces.push(Face { v: f.v.iter().map(|i| i + off).collect(), ..f.clone() });
        }
        self.edges.extend(other.edges.iter().map(|e| EdgeEl { v: e.v.map(|i| i + off), c: e.c.map(|c| c.map(|i| i + off)), ..e.clone() }));
        self.points.extend(other.points.iter().map(|p| PointEl { v: p.v + off, ..p.clone() }));
    }

    /// The edges and points of `from` that are still there when its points became `map` (u32::MAX or none: gone).
    pub fn keep_elements(&mut self, from: &Mesh, map: impl Fn(u32) -> Option<u32>) {
        let map = |i: u32| map(i).filter(|&k| k != u32::MAX);
        let two = |v: [u32; 2]| Some([map(v[0])?, map(v[1])?]);
        self.edges = from.edges.iter().filter_map(|e| Some(EdgeEl { v: two(e.v)?, c: match e.c { Some(c) => Some(two(c)?), None => None }, ..e.clone() })).collect();
        self.points = from.points.iter().filter_map(|p| Some(PointEl { v: map(p.v)?, ..p.clone() })).collect();
        self.extra = from.extra.clone();
    }

    /// The names of the materials it uses, its edges' and points' too (each once).
    pub fn materials(&self) -> Vec<&str> {
        let mut out: Vec<&str> = vec![];
        let all = self.faces.iter().map(|f| &f.mat).chain(self.edges.iter().map(|e| &e.mat)).chain(self.points.iter().map(|p| &p.mat));
        for m in all.filter_map(|m| m.as_deref()) {
            if out.last() != Some(&m) && !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }

    /// A box `size` big centred on `at`, every face in `mat` (with `color` as its fallback).
    pub fn cube(size: V3, at: V3, mat: &str, color: &str) -> Mesh {
        let h = mul(size, 0.5);
        let p = |x: f64, y: f64, z: f64| [at[0] + x * h[0], at[1] + y * h[1], at[2] + z * h[2]];
        let positions = vec![p(-1., -1., -1.), p(1., -1., -1.), p(1., 1., -1.), p(-1., 1., -1.), p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.)];
        let quads = [[4, 5, 6, 7], [1, 0, 3, 2], [1, 2, 6, 5], [0, 4, 7, 3], [3, 7, 6, 2], [0, 1, 5, 4]];
        let faces = quads.iter().map(|q| Face { v: q.to_vec(), mat: Some(mat.into()), color: Some(color.into()), extra: vec![] }).collect();
        Mesh { positions, faces, ..Default::default() }
    }

    /// A prism from a convex footprint [[x, z]…] on y = `y`, `height` tall (top, bottom, then a quad per edge).
    pub fn prism(polygon: &[[f64; 2]], y: f64, height: f64, mat: &str, color: &str) -> Mesh {
        let mut pts: Vec<[f64; 2]> = polygon.to_vec();
        let n = pts.len();
        let mut area = 0.0;
        for i in 0..n {
            area += pts[i][1] * pts[(i + 1) % n][0] - pts[i][0] * pts[(i + 1) % n][1];
        }
        if area < 0.0 {
            pts.reverse();
        }
        let mut positions: Vec<V3> = pts.iter().map(|p| [p[0], y, p[1]]).collect();
        positions.extend(pts.iter().map(|p| [p[0], y + height, p[1]]));
        let face = |v: Vec<u32>| Face { v, mat: Some(mat.into()), color: Some(color.into()), extra: vec![] };
        let n32 = n as u32;
        let mut faces = vec![face((0..n32).map(|i| n32 + i).collect()), face((0..n32).rev().collect())];
        for i in 0..n32 {
            faces.push(face(vec![i, (i + 1) % n32, n32 + (i + 1) % n32, n32 + i]));
        }
        Mesh { positions, faces, ..Default::default() }
    }

    pub fn from_json(j: &Json) -> Option<Mesh> {
        Mesh::from_json_in(j, &std::collections::HashMap::new())
    }

    /// A mesh of a scene file, v1 / v2 ({ positions, faces: [{ v, mat, color }] }) or v3 (spider-paint's src/scene-pack.js:
    /// { pos: flat, faces: [[i…]], mats, faceMats: runs [material index, count], faceColors: { i: colour | null }, faceExtra });
    /// `colors`: the palette's colour of each material (a v3 face without a colour of its own gets its material's).
    pub fn from_json_in(j: &Json, colors: &std::collections::HashMap<String, String>) -> Option<Mesh> {
        if let Json::Arr(pos) = j.get("pos") {
            let positions: Vec<V3> = pos.chunks_exact(3).map(|c| [c[0].f(0.0), c[1].f(0.0), c[2].f(0.0)]).collect();
            if positions.is_empty() {
                return None;
            }
            let n = positions.len() as u32;
            let mats: Vec<&str> = j.get("mats").arr().iter().map(|m| m.str().unwrap_or("")).collect();
            let mut mat_of: Vec<i64> = vec![];
            for run in j.get("faceMats").arr().chunks_exact(2) {
                let (m, k) = (run[0].f(-1.0) as i64, run[1].f(0.0).max(0.0) as usize);
                mat_of.extend(std::iter::repeat(m).take(k));
            }
            let fc = j.get("faceColors");
            let fx = j.get("faceExtra");
            let mut faces = vec![];
            for (i, f) in j.get("faces").arr().iter().enumerate() {
                let v: Vec<u32> = f.arr().iter().filter_map(|i| i.num()).map(|i| i as u32).filter(|&i| i < n).collect();
                if v.len() < 2 {
                    continue;
                }
                let mi = mat_of.get(i).copied().unwrap_or(-1);
                let mat = if mi >= 0 { mats.get(mi as usize).map(|m| m.to_string()) } else { None };
                let key = i.to_string();
                let color = match fc.obj().iter().find(|(k, _)| *k == key) {
                    Some((_, c)) => c.str().map(String::from), // (null: none)
                    None => mat.as_ref().and_then(|m| colors.get(m).cloned()),
                };
                let extra = fx.get(&key).obj().to_vec();
                faces.push(Face { v, mat, color, extra });
            }
            return Some(Mesh { positions, faces, ..Default::default() }.with_rest(j, &["pos", "faces", "mats", "faceMats", "faceColors", "faceExtra"]));
        }
        let positions: Vec<V3> = j.get("positions").arr().iter().filter_map(|p| p.vec3()).collect();
        if positions.is_empty() {
            return None;
        }
        let n = positions.len() as u32;
        let mut faces = vec![];
        for f in j.get("faces").arr() {
            let v: Vec<u32> = f.get("v").arr().iter().filter_map(|i| i.num()).map(|i| i as u32).filter(|&i| i < n).collect();
            if v.len() < 2 {
                continue;
            }
            let mut face = Face { v, ..Default::default() };
            for (k, x) in f.obj() {
                match k.as_str() {
                    "v" => {}
                    "mat" => face.mat = x.str().map(String::from),
                    "color" => face.color = x.str().map(String::from),
                    _ => face.extra.push((k.clone(), x.clone())),
                }
            }
            faces.push(face);
        }
        Some(Mesh { positions, faces, ..Default::default() }.with_rest(j, &["positions", "faces"]))
    }

    /// The mesh's other keys: its edges and points, and what this program does not know (kept as it is).
    fn with_rest(mut self, j: &Json, known: &[&str]) -> Mesh {
        let n = self.positions.len() as u32;
        self.edges = j.get("edges").arr().iter().filter_map(|e| EdgeEl::from_json(e, n)).collect();
        self.points = j.get("points").arr().iter().filter_map(|p| PointEl::from_json(p, n)).collect();
        self.extra = j.obj().iter().filter(|(k, _)| !known.contains(&k.as_str()) && k != "edges" && k != "points").cloned().collect();
        self
    }
    fn rest_json(&self) -> Vec<(&str, Json)> {
        let mut kv = vec![];
        if !self.edges.is_empty() {
            kv.push(("edges", Json::Arr(self.edges.iter().map(|e| e.to_json()).collect())));
        }
        if !self.points.is_empty() {
            kv.push(("points", Json::Arr(self.points.iter().map(|p| p.to_json()).collect())));
        }
        kv.extend(self.extra.iter().map(|(k, x)| (k.as_str(), x.clone())));
        kv
    }

    /// v3 (as spider-paint writes it): each material once, faces as index lists, the points rounded to about a millionth of
    /// the mesh's size, only the colours that are not their material's
    pub fn to_json_packed(&self, colors: &std::collections::HashMap<String, String>) -> Json {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in &self.positions {
            for &c in p {
                if c.is_finite() {
                    lo = lo.min(c);
                    hi = hi.max(c);
                }
            }
        }
        let extent = if (hi - lo).is_finite() && hi > lo { hi - lo } else { 1.0 };
        let d = (6.0 - extent.log10()).ceil().clamp(0.0, 9.0) as i32;
        let k = 10f64.powi(d);
        let round = |c: f64| {
            let r = (c * k).round() / k;
            if r == 0.0 { 0.0 } else { r }
        };
        let pos = Json::Arr(self.positions.iter().flat_map(|p| p.iter().map(|&c| Json::Num(round(c)))).collect());
        let mut mats: Vec<String> = vec![];
        let mut runs: Vec<(i64, usize)> = vec![];
        let mut fc: Vec<(String, Json)> = vec![];
        let mut fx: Vec<(String, Json)> = vec![];
        let mut faces = vec![];
        for (i, f) in self.faces.iter().enumerate() {
            let mi = match &f.mat {
                Some(m) => match mats.iter().position(|x| x == m) {
                    Some(p) => p as i64,
                    None => {
                        mats.push(m.clone());
                        (mats.len() - 1) as i64
                    }
                },
                None => -1,
            };
            match runs.last_mut() {
                Some((m, n)) if *m == mi => *n += 1,
                _ => runs.push((mi, 1)),
            }
            let own = f.mat.as_ref().and_then(|m| colors.get(m));
            match (&f.color, own) {
                (None, Some(_)) => fc.push((i.to_string(), Json::Null)),
                (Some(c), o) if Some(c) != o => fc.push((i.to_string(), Json::str_of(c))),
                _ => {}
            }
            if !f.extra.is_empty() {
                fx.push((i.to_string(), Json::Obj(f.extra.clone())));
            }
            faces.push(Json::Arr(f.v.iter().map(|&i| Json::Num(i as f64)).collect()));
        }
        let mut kv = vec![("pos", pos), ("faces", Json::Arr(faces))];
        if !mats.is_empty() {
            kv.push(("mats", Json::Arr(mats.iter().map(|m| Json::str_of(m)).collect())));
        }
        kv.push(("faceMats", Json::Arr(runs.iter().flat_map(|&(m, n)| [Json::Num(m as f64), Json::Num(n as f64)]).collect())));
        if !fc.is_empty() {
            kv.push(("faceColors", Json::Obj(fc)));
        }
        if !fx.is_empty() {
            kv.push(("faceExtra", Json::Obj(fx)));
        }
        kv.extend(self.rest_json());
        Json::obj_from(kv)
    }

    pub fn to_json(&self) -> Json {
        let positions = Json::Arr(self.positions.iter().map(|p| Json::nums(p)).collect());
        let faces = Json::Arr(
            self.faces
                .iter()
                .map(|f| {
                    let mut kv = vec![("v".to_string(), Json::Arr(f.v.iter().map(|&i| Json::Num(i as f64)).collect()))];
                    if let Some(m) = &f.mat {
                        kv.push(("mat".into(), Json::str_of(m)));
                    }
                    if let Some(c) = &f.color {
                        kv.push(("color".into(), Json::str_of(c)));
                    }
                    kv.extend(f.extra.iter().cloned());
                    Json::Obj(kv)
                })
                .collect(),
        );
        let mut kv = vec![("positions", positions), ("faces", faces)];
        kv.extend(self.rest_json());
        Json::obj_from(kv)
    }
}

/// Newell's normal of a polygon (unit; CCW seen from outside -> outward).
pub fn newell(pts: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    norm(n)
}

pub fn center_of(pts: &[V3]) -> V3 {
    let s = pts.iter().fold([0.0; 3], |a, p| add(a, *p));
    mul(s, 1.0 / pts.len().max(1) as f64)
}

/// A prototype placed (the engine's instantiate): unit mesh scaled per material slot, turned by `rot` [about x, about y], moved.
pub fn instantiate(proto: &Mesh, at: V3, scale: &Json, rot: Option<[f64; 2]>, mats: &Json, color: Option<&str>) -> Mesh {
    let mut slot: Vec<Option<&str>> = vec![None; proto.positions.len()];
    for f in &proto.faces {
        for &i in &f.v {
            if slot[i as usize].is_none() {
                slot[i as usize] = Some(f.mat.as_deref().unwrap_or(""));
            }
        }
    }
    let ends = proto.edges.iter().flat_map(|e| e.v.into_iter().chain(e.c.into_iter().flatten()).map(move |i| (i, &e.mat)));
    for (i, mat) in ends.chain(proto.points.iter().map(|p| (p.v, &p.mat))) {
        slot[i as usize].get_or_insert(mat.as_deref().unwrap_or(""));
    }
    let size = |s: &str| -> f64 {
        match scale {
            Json::Num(k) => *k,
            Json::Obj(_) => scale.get(s).num().or_else(|| scale.get("*").num()).unwrap_or(1.0),
            _ => 1.0,
        }
    };
    let positions = proto
        .positions
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let k = size(slot[i].unwrap_or(""));
            let (mut x, mut y, mut z) = (q[0] * k, q[1] * k, q[2] * k);
            if let Some([a, b]) = rot {
                let (sa, ca) = a.sin_cos();
                (y, z) = (y * ca - z * sa, y * sa + z * ca);
                let (sb, cb) = b.sin_cos();
                (x, z) = (x * cb + z * sb, -x * sb + z * cb);
            }
            [x + at[0], y + at[1], z + at[2]]
        })
        .collect();
    let mat = |m: &Option<String>| m.as_ref().map(|m| mats.get(m).str().map(String::from).unwrap_or_else(|| m.clone()));
    let tint = |c: &Option<String>| color.map(String::from).or_else(|| c.clone());
    let faces = proto.faces.iter().map(|f| Face { v: f.v.clone(), mat: mat(&f.mat), color: tint(&f.color), extra: vec![] }).collect();
    let edges = proto.edges.iter().map(|e| EdgeEl { mat: mat(&e.mat), color: tint(&e.color), ..e.clone() }).collect();
    let points = proto.points.iter().map(|p| PointEl { mat: mat(&p.mat), color: tint(&p.color), ..p.clone() }).collect();
    Mesh { positions, faces, edges, points, extra: vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cube_faces_point_out() {
        let m = Mesh::cube([2.0, 2.0, 2.0], [0.0; 3], "wood", "#8a5a36");
        for f in &m.faces {
            let pts = m.face_points(f);
            let n = newell(&pts);
            assert!(dot(n, center_of(&pts)) > 0.0);
        }
        let b = m.bounds();
        assert_eq!(b.foot(), [0.0, -1.0, 0.0]);
        let back = Mesh::from_json(&m.to_json()).unwrap();
        assert_eq!(back, m);
    }
    #[test]
    fn prism_any_winding() {
        let m = Mesh::prism(&[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], 0.0, 1.0, "wood", "#fff");
        let c = m.bounds().center;
        for f in &m.faces {
            let pts = m.face_points(f);
            assert!(dot(newell(&pts), sub(center_of(&pts), c)) > 0.0);
        }
    }
}
