// What a mesh's materials make of it, Spider Paint's src/thick.js in Rust. The mesh keeps its own thin shape (that is what Q
// edits and the file holds); shown, felt and measured is the shape made solid by its materials (lengths in metres):
//
//   a face whose material has thick > 0   a wall: inward in a closed mesh (the outer size stays), centred in an open one, with a
//                                         rim where it ends; exactly as thick as its material says, at the corners too
//   an edge with a material (mesh.edges)  alone: a cylinder of radius thick; joined to others: square beams, mitred at the joints
//   a point with a material               a sphere of radius thick
//   a face whose material is a frame      no face: its edges are square beams as thick as the wall
//   the material "∅" (NONE)               nothing: the face, edge or point is not there
//   organic (with blend 0…1)              its edges and points melt into one smooth body (a distance grid, surface nets)
//   curve                                 its faces are the cage of a smooth surface (spline.rs), then all of the above on that
//
// `solid` gives the mesh and, for each of its faces, where it came from: a face of the thin mesh (0…), nothing (-1), or an
// edge or a point (-2 - k: edges first, then points), so a click on a rod finds its edge.
use crate::math::*;
use crate::mesh::{newell, EdgeEl, Face, Mesh, PointEl};
use crate::scene::Material;
use std::collections::{HashMap, HashSet};

pub const NONE: &str = "∅";
pub type Pal<'a> = HashMap<&'a str, &'a Material>;
type Key = (u32, u32);
use crate::edit::line_key as key;

const AROUND: usize = 16; // a sphere's and a cylinder's sides
const UP: usize = 10; // a sphere's rows from pole to pole
/// The most grid cells along the longest side of an organic body.
const ORGANIC_CELLS: f64 = 80.0;

pub fn pal_of(palette: &[Material]) -> Pal<'_> {
    palette.iter().map(|m| (m.name.as_str(), m)).collect()
}

/// A mesh made solid.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub mesh: Mesh,
    pub src: Vec<i32>,
    /// what it was made from (the thin mesh and its materials)
    pub key: u64,
}

/// Is `yes` true of a face's material? (faces of one material follow each other: asked once a run)
pub fn any_run(m: &Mesh, yes: impl Fn(Option<&str>) -> bool) -> bool {
    let mut last: Option<Option<&str>> = None;
    m.faces.iter().any(|f| {
        let mat = f.mat.as_deref();
        if last == Some(mat) {
            return false;
        }
        last = Some(mat);
        yes(mat)
    })
}

fn get<'a>(pal: &Pal<'a>, mat: Option<&str>) -> Option<&'a Material> {
    mat.filter(|m| *m != NONE).and_then(|m| pal.get(m).copied())
}
fn thick_of(pal: &Pal, mat: Option<&str>) -> f64 {
    get(pal, mat).map(|m| m.thick).unwrap_or(0.0)
}
fn frame_of(pal: &Pal, mat: Option<&str>) -> bool {
    get(pal, mat).is_some_and(|m| m.frame && !m.organic && m.thick > 0.0)
}
fn organic_of(pal: &Pal, mat: Option<&str>) -> bool {
    get(pal, mat).is_some_and(|m| m.organic && m.thick > 0.0)
}

/// Does the mesh look different from its thin self?
pub fn needs(m: &Mesh, pal: &Pal) -> bool {
    !m.edges.is_empty() || !m.points.is_empty() || any_run(m, |mat| mat == Some(NONE) || get(pal, mat).is_some_and(|p| p.thick > 0.0 || p.curve > 0.0))
}

/// A length as written: "2cm", "0.5 m", "50000km", "3mm", "2" (metres) -> metres.
pub fn parse_length(t: &str) -> Option<f64> {
    let t = t.trim().to_lowercase().replace(',', ".");
    let (num, k) = [("mm", 1e-3), ("cm", 1e-2), ("dm", 1e-1), ("km", 1e3), ("m", 1.0)].iter().find_map(|(u, k)| t.strip_suffix(u).map(|n| (n.to_string(), *k))).unwrap_or((t.clone(), 1.0));
    let num = num.trim();
    if !num.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '+') {
        return None; // (no minus, no "inf")
    }
    num.parse::<f64>().ok().map(|v| v * k).filter(|v| v.is_finite() && *v >= 0.0)
}

/// Metres as they read best: 2 mm, 2 cm, 1.5 m, 50000 km.
pub fn length_text(m: f64) -> String {
    let f = |v: f64| {
        let d = (2 - v.abs().log10().floor() as i32).clamp(0, 6) as usize;
        let s = format!("{v:.d$}");
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    };
    match m {
        m if !(m > 0.0) => "0".into(),
        m if m < 0.01 => format!("{} mm", f(m * 1000.0)),
        m if m < 1.0 => format!("{} cm", f(m * 100.0)),
        m if m < 1000.0 => format!("{} m", f(m)),
        m => format!("{} km", f(m / 1000.0)),
    }
}
/// The panel's slider (0…1) for a thickness: logarithmic, 1 mm … 100 000 km (0: none).
pub fn thick_to_slider(t: f64) -> f64 {
    if t > 0.0 { ((t / 1e-3).ln() / 1e11f64.ln()).clamp(0.0005, 1.0) } else { 0.0 }
}
pub fn slider_to_thick(s: f64) -> f64 {
    if s <= 0.0 {
        return 0.0;
    }
    let t = 1e-3 * 1e11f64.powf(s.min(1.0));
    let k = 10f64.powi(1 - t.log10().floor() as i32); // (two digits)
    (t * k).round() / k
}

#[derive(Default)]
struct Out {
    positions: Vec<V3>,
    faces: Vec<Face>,
    src: Vec<i32>,
}
/// What a made piece looks like: its material, its colour, and what it came from.
#[derive(Clone)]
struct Skin {
    mat: Option<String>,
    color: Option<String>,
    src: i32,
}
impl Out {
    fn face(&mut self, v: Vec<u32>, s: &Skin) {
        self.faces.push(Face { v, mat: s.mat.clone(), color: s.color.clone(), extra: vec![] });
        self.src.push(s.src);
    }
}

fn sphere(c: V3, r: f64, s: &Skin, out: &mut Out) {
    let base = out.positions.len() as u32;
    let (n, up) = (AROUND as u32, UP as u32);
    out.positions.push([c[0], c[1] + r, c[2]]);
    for j in 1..UP {
        let (st, ct) = (std::f64::consts::PI * j as f64 / UP as f64).sin_cos();
        for i in 0..AROUND {
            let (sp, cp) = (std::f64::consts::TAU * i as f64 / AROUND as f64).sin_cos();
            out.positions.push([c[0] + r * st * cp, c[1] + r * ct, c[2] + r * st * sp]);
        }
    }
    out.positions.push([c[0], c[1] - r, c[2]]);
    let ring = |j: u32, i: u32| base + 1 + (j - 1) * n + i % n;
    let bottom = base + 1 + (up - 1) * n;
    for i in 0..n {
        out.face(vec![base, ring(1, i + 1), ring(1, i)], s);
        for j in 1..up - 1 {
            out.face(vec![ring(j, i), ring(j, i + 1), ring(j + 1, i + 1), ring(j + 1, i)], s);
        }
        out.face(vec![bottom, ring(up - 1, i), ring(up - 1, i + 1)], s);
    }
}

fn cylinder(a: V3, b: V3, r: f64, s: &Skin, out: &mut Out) {
    let axis = sub(b, a);
    if len(axis) < 1e-12 {
        return;
    }
    let d = norm(axis);
    let u = norm(cross(d, if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
    let w = cross(d, u);
    let base = out.positions.len() as u32;
    let n = AROUND as u32;
    for p in [a, b] {
        for i in 0..n {
            let (st, ct) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            out.positions.push(add(p, add(mul(u, r * ct), mul(w, r * st))));
        }
    }
    for i in 0..n {
        let j = (i + 1) % n;
        out.face(vec![base + i, base + n + i, base + n + j, base + j], s);
    }
    out.face((0..n).rev().map(|i| base + i).collect(), s);
    out.face((0..n).map(|i| base + n + i).collect(), s);
}

// ---- the beams of a frame

/// A rod as it leaves a joint: its direction away from it, half its width, its flat sides.
#[derive(Clone, Copy)]
struct Away {
    d: V3,
    h: f64,
    u: V3,
    w: V3,
}

fn beam_sides(d: V3, n: V3) -> (V3, V3) {
    let mut w = sub(n, mul(d, dot(n, d)));
    if len(w) < 1e-6 {
        w = cross(d, if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] });
    }
    let w = norm(w);
    (cross(w, d), w)
}

/// A square beam from a to b, h half its width: cut at each joined end by the plane halfway to every other rod there (a mitre)
/// and kept within their sides past the point, so nothing pokes out at a corner; a free end is flat. Its points come back.
#[allow(clippy::too_many_arguments)]
fn beam(a: V3, b: V3, h: f64, (u, w): (V3, V3), end_a: &[Away], end_b: &[Away], s: &Skin, out: &mut Out) -> Vec<V3> {
    if len(sub(b, a)) < 1e-12 {
        return vec![];
    }
    let d = norm(sub(b, a));
    let neg = |v: V3| mul(v, -1.0);
    let mut planes: Vec<(V3, f64)> = [u, w, neg(u), neg(w)].iter().map(|&n| (n, dot(n, a) + h)).collect();
    let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[p, q]| add(mul(u, p * h), mul(w, q * h)));
    for (v, dir, others) in [(a, d, end_a), (b, neg(d), end_b)] {
        if others.is_empty() {
            planes.push((neg(dir), -dot(dir, v)));
            continue;
        }
        // (a very sharp corner would make a long spike: no further than 4 half widths past the point)
        planes.push((neg(dir), -dot(dir, v) + 4.0 * h));
        for o in others {
            let m = sub(dir, o.d);
            if dot(dir, m) > 1e-6 {
                planes.push((neg(m), -dot(m, v)));
            }
            for q in [o.u, o.w, neg(o.u), neg(o.w)] {
                if dot(dir, q) < -1e-6 && corners.iter().all(|c| dot(*c, q) <= o.h * (1.0 + 1e-6)) {
                    planes.push((q, dot(q, v) + o.h));
                }
            }
        }
    }
    // (of planes facing the same way only the nearest counts)
    let mut few: Vec<(V3, f64)> = vec![];
    for (n, c) in planes {
        let l = len(n);
        if l < 1e-12 {
            continue;
        }
        let (n, c) = (mul(n, 1.0 / l), c / l);
        match few.iter_mut().find(|f| dot(f.0, n) > 1.0 - 1e-9) {
            Some(f) => f.1 = f.1.min(c),
            None => few.push((n, c)),
        }
    }
    convex_solid(&few, a, b, (u, w), h, s, out)
}

/// The convex solid inside the planes (n · x <= c): a long box round the beam clipped by each plane in turn.
fn convex_solid(planes: &[(V3, f64)], from: V3, to: V3, (u, w): (V3, V3), h: f64, s: &Skin, out: &mut Out) -> Vec<V3> {
    let d = norm(sub(to, from));
    let (a, b) = (sub(from, mul(d, 6.0 * h)), add(to, mul(d, 6.0 * h)));
    let sq = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[p, q]| add(mul(u, p * h * 1.01), mul(w, q * h * 1.01)));
    let (pa, pb) = (sq.map(|c| add(a, c)), sq.map(|c| add(b, c)));
    let mut faces: Vec<Vec<V3>> = vec![pa.iter().rev().copied().collect(), pb.to_vec()];
    faces.extend((0..4).map(|i| vec![pa[i], pa[(i + 1) % 4], pb[(i + 1) % 4], pb[i]]));
    let eps = 1e-9 * h.max(1.0);
    for &(n, c) in planes {
        let mut cap: Vec<V3> = vec![];
        let mut next = vec![];
        for f in &faces {
            let mut o = vec![];
            for i in 0..f.len() {
                let (p, q) = (f[i], f[(i + 1) % f.len()]);
                let (sp, sq) = (dot(n, p) - c, dot(n, q) - c);
                if sp <= eps {
                    o.push(p);
                }
                if sp.abs() <= eps {
                    cap.push(p);
                }
                if (sp < -eps && sq > eps) || (sp > eps && sq < -eps) {
                    let x = add(p, mul(sub(q, p), sp / (sp - sq)));
                    o.push(x);
                    cap.push(x);
                }
            }
            if o.len() >= 3 {
                next.push(o);
            }
        }
        faces = next;
        // the cut: the points on the plane, round their middle (counter-clockwise seen along n, its outside)
        let mut pts: Vec<V3> = vec![];
        for p in cap {
            if !pts.iter().any(|q| len(sub(*q, p)) < eps * 10.0) {
                pts.push(p);
            }
        }
        if pts.len() >= 3 {
            let m = crate::mesh::center_of(&pts);
            let e1 = norm(sub(pts[0], m));
            let ang = |p: &V3| dot(cross(e1, sub(*p, m)), n).atan2(dot(e1, sub(*p, m)));
            pts.sort_by(|x, y| ang(x).total_cmp(&ang(y)));
            // (a cut along a side that is there already is no new face)
            if !faces.iter().any(|f| f.len() == pts.len() && (dot(newell(f), n) - 1.0).abs() < 1e-9) {
                faces.push(pts);
            }
        }
    }
    let mut at: HashMap<[i64; 3], u32> = HashMap::new();
    let mut pts = vec![];
    for f in &faces {
        let mut v: Vec<u32> = vec![];
        for p in f {
            let i = *at.entry(p.map(|x| (x / (eps * 100.0)).round() as i64)).or_insert_with(|| {
                out.positions.push(*p);
                pts.push(*p);
                out.positions.len() as u32 - 1
            });
            if v.last() != Some(&i) && v.first() != Some(&i) {
                v.push(i);
            }
        }
        if v.len() >= 3 {
            out.face(v, s);
        }
    }
    pts
}

/// The convex hull of a few points as triangles (each point beyond the hull replaces the faces it sees).
fn hull(pts: &[V3], s: &Skin, out: &mut Out) {
    if pts.len() < 4 {
        return;
    }
    let size = pts.iter().map(|p| len(sub(*p, pts[0]))).fold(0.0, f64::max);
    let eps = 1e-7 * size.max(1e-9);
    let Some(i1) = (1..pts.len()).find(|&i| len(sub(pts[i], pts[0])) > eps) else { return };
    let Some(i2) = (1..pts.len()).find(|&i| len(cross(sub(pts[i1], pts[0]), sub(pts[i], pts[0]))) > eps * size) else { return };
    let n0 = norm(cross(sub(pts[i1], pts[0]), sub(pts[i2], pts[0])));
    let Some(i3) = (1..pts.len()).find(|&i| dot(n0, sub(pts[i], pts[0])).abs() > eps) else { return };
    let inside = mul(add(add(pts[0], pts[i1]), add(pts[i2], pts[i3])), 0.25);
    let make = |a: usize, b: usize, c: usize| {
        let n = norm(cross(sub(pts[b], pts[a]), sub(pts[c], pts[a])));
        if dot(n, sub(inside, pts[a])) > 0.0 { ([a, c, b], mul(n, -1.0), -dot(n, pts[a])) } else { ([a, b, c], n, dot(n, pts[a])) }
    };
    let mut fs = vec![make(0, i1, i2), make(0, i1, i3), make(0, i2, i3), make(i1, i2, i3)];
    for p in 0..pts.len() {
        if [0, i1, i2, i3].contains(&p) {
            continue;
        }
        let (seen, rest): (Vec<_>, Vec<_>) = fs.into_iter().partition(|f| dot(f.1, pts[p]) - f.2 > eps);
        fs = rest;
        let edges: Vec<(usize, usize)> = seen.iter().flat_map(|f| (0..3).map(|k| (f.0[k], f.0[(k + 1) % 3]))).collect();
        for &(a, b) in &edges {
            if !edges.contains(&(b, a)) {
                fs.push(make(a, b, p));
            }
        }
    }
    let base = out.positions.len() as u32;
    out.positions.extend_from_slice(pts);
    for f in fs {
        out.face(f.0.iter().map(|&i| base + i as u32).collect(), s);
    }
}

// ---- the organic body

struct Prim {
    a: V3,
    b: V3,
    r: f64,
    k: f64,
    skin: Skin,
}

fn organic_body(prims: &[Prim], cells: f64, out: &mut Out) {
    if prims.is_empty() {
        return;
    }
    let (mut lo, mut hi, mut rmin) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], f64::INFINITY);
    for q in prims {
        for i in 0..3 {
            lo[i] = lo[i].min(q.a[i].min(q.b[i]) - q.r - q.k);
            hi[i] = hi[i].max(q.a[i].max(q.b[i]) + q.r + q.k);
        }
        rmin = rmin.min(q.r);
    }
    let ext = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max);
    // the cell: a third of the thinnest piece, but no more than `cells` along the longest side
    let h = (rmin / 3.0).max(ext / cells);
    let n = [0, 1, 2].map(|i| {
        lo[i] -= 1.5 * h;
        hi[i] += 1.5 * h;
        (((hi[i] - lo[i]) / h).ceil() as usize + 1).max(2)
    });
    let [nx, ny, nz] = n;
    // the distance (joined by a smooth minimum), its reach so far, the nearest piece and how near
    let total = nx * ny * nz;
    let (mut fd, mut fk, mut fi, mut fr) = (vec![1e30f32; total], vec![0f32; total], vec![-1i32; total], vec![1e30f32; total]);
    for (id, q) in prims.iter().enumerate() {
        let reach = q.r + q.k;
        let cell = |x: f64, i: usize| ((x - lo[i]) / h).floor() as i64;
        let c0 = [0, 1, 2].map(|i| cell(q.a[i].min(q.b[i]) - reach, i).max(0) as usize);
        let c1 = [0, 1, 2].map(|i| (cell(q.a[i].max(q.b[i]) + reach, i) + 1).min(n[i] as i64 - 1) as usize);
        let ab = sub(q.b, q.a);
        let l = dot(ab, ab) + 1e-300;
        for i in c0[0]..=c1[0] {
            for j in c0[1]..=c1[1] {
                for k in c0[2]..=c1[2] {
                    let p = sub([lo[0] + i as f64 * h, lo[1] + j as f64 * h, lo[2] + k as f64 * h], q.a);
                    let t = (dot(p, ab) / l).clamp(0.0, 1.0);
                    let e = len(sub(p, mul(ab, t))) - q.r;
                    let x = (i * ny + j) * nz + k;
                    if (e as f32) < fr[x] {
                        fr[x] = e as f32;
                        fi[x] = id as i32;
                    }
                    let kc = (fk[x] as f64).max(q.k).max(1e-12);
                    let o = fd[x] as f64;
                    let s = (kc - (o - e).abs()).max(0.0) / kc;
                    fd[x] = (o.min(e) - s * s * kc / 4.0) as f32;
                    fk[x] = kc as f32;
                }
            }
        }
    }
    // surface nets: one point a cell the surface goes through (the mean of its edges' crossings)
    const C: [[usize; 3]; 8] = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
    const E: [[usize; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
    let vid = |i: usize, j: usize, k: usize| (i * ny + j) * nz + k;
    let mut made: HashMap<usize, u32> = HashMap::new();
    let mut point = |i: usize, j: usize, k: usize, out: &mut Out| -> u32 {
        *made.entry(vid(i, j, k)).or_insert_with(|| {
            let v = C.map(|[a, b, c]| fd[vid(i + a, j + b, k + c)] as f64);
            let (mut s, mut m) = ([0.0; 3], 0.0);
            for [a, b] in E {
                if (v[a] < 0.0) == (v[b] < 0.0) {
                    continue;
                }
                let t = v[a] / (v[a] - v[b]);
                for x in 0..3 {
                    s[x] += C[a][x] as f64 + t * (C[b][x] as f64 - C[a][x] as f64);
                }
                m += 1.0;
            }
            let g = [i as f64, j as f64, k as f64];
            out.positions.push([0, 1, 2].map(|x| lo[x] + (g[x] + s[x] / m) * h));
            out.positions.len() as u32 - 1
        })
    };
    for i in 0..nx - 1 {
        for j in 0..ny - 1 {
            for k in 0..nz - 1 {
                let x = vid(i, j, k);
                let a = fd[x] < 0.0;
                // the quad across each grid edge the surface cuts; its skin: the piece nearest the inside end
                let sides = [
                    (j > 0 && k > 0, vid(i + 1, j, k), [[0, 1, 1], [0, 0, 1], [0, 0, 0], [0, 1, 0]]),
                    (i > 0 && k > 0, vid(i, j + 1, k), [[1, 0, 1], [1, 0, 0], [0, 0, 0], [0, 0, 1]]),
                    (i > 0 && j > 0, vid(i, j, k + 1), [[1, 1, 0], [0, 1, 0], [0, 0, 0], [1, 0, 0]]),
                ];
                for (ok, y, c) in sides {
                    if !ok || a == (fd[y] < 0.0) {
                        continue;
                    }
                    let mut v: Vec<u32> = c.iter().map(|d| point(i - d[0], j - d[1], k - d[2], out)).collect();
                    if !a {
                        v.reverse();
                    }
                    let near = [fi[if a { x } else { y }], fi[if a { y } else { x }], 0].into_iter().find(|&p| p >= 0).unwrap_or(0);
                    out.face(v, &prims[near as usize].skin);
                }
            }
        }
    }
}

// ---- the whole

struct Rod {
    a: u32,
    b: u32,
    h: f64,
    skin: Skin,
    n: V3,
    cyl: bool,
}

/// The mesh made solid by its materials (None: nothing to make, the mesh is what is seen). `budget`: about the most faces of a smooth surface.
pub fn solid(m: &Mesh, pal: &Pal, budget: usize) -> Option<(Mesh, Vec<i32>)> {
    if !needs(m, pal) {
        return None;
    }
    let cells = if budget < crate::spline::FACE_BUDGET { ORGANIC_CELLS / 2.0 } else { ORGANIC_CELLS };
    if crate::spline::has_spline(m, pal) {
        let (sm, ssrc) = crate::spline::spline_mesh(m, pal, budget);
        let (mesh, src) = core(&sm, pal, cells);
        return Some((mesh, src.into_iter().map(|k| if k >= 0 { ssrc[k as usize] } else { k }).collect()));
    }
    Some(core(m, pal, cells))
}

fn core(m: &Mesh, pal: &Pal, cells: f64) -> (Mesh, Vec<i32>) {
    let p = &m.positions;
    let faces = &m.faces;
    let ok = |i: u32| (i as usize) < p.len();
    let mut out = Out { positions: p.clone(), ..Default::default() };
    let sides = |f: &Face| -> Vec<(u32, u32)> { (0..f.v.len()).map(|k| (f.v[k], f.v[(k + 1) % f.v.len()])).collect() };
    // every face counts here, the hidden ones too: an edge used twice everywhere: closed (the walls grow inward)
    let mut uses: HashMap<Key, Vec<usize>> = HashMap::new();
    for (fi, f) in faces.iter().enumerate() {
        for (a, b) in sides(f) {
            uses.entry(key(a, b)).or_default().push(fi);
        }
    }
    let closed = !faces.is_empty() && uses.values().all(|u| u.len() == 2);
    let frame: Vec<bool> = faces.iter().map(|f| frame_of(pal, f.mat.as_deref())).collect();
    let shown: Vec<bool> = faces.iter().zip(&frame).map(|(f, fr)| f.mat.as_deref() != Some(NONE) && !fr).collect();
    let t: Vec<f64> = faces.iter().zip(&shown).map(|(f, s)| if *s { thick_of(pal, f.mat.as_deref()) } else { 0.0 }).collect();
    let normals: Vec<V3> = faces.iter().map(|f| newell(&m.face_points(f))).collect();
    // each corner of a wall: moved so that every wall round it keeps its own thickness (the planes offset, least squares)
    let mut around: HashMap<u32, Vec<usize>> = HashMap::new();
    if t.iter().any(|t| *t > 0.0) {
        for (fi, f) in faces.iter().enumerate().filter(|(fi, _)| shown[*fi]) {
            for &v in &f.v {
                around.entry(v).or_default().push(fi);
            }
        }
    }
    let share = if closed { 1.0 } else { 0.5 };
    let offset = |v: u32, side: f64| -> V3 {
        let fs = around.get(&v).map(|x| x.as_slice()).unwrap_or(&[]);
        let mut a = [[1e-9, 0.0, 0.0], [0.0, 1e-9, 0.0], [0.0, 0.0, 1e-9]];
        let mut b = [0.0; 3];
        let mut tmax = 0.0f64;
        for &fi in fs {
            let n = normals[fi];
            tmax = tmax.max(t[fi] * share);
            for r in 0..3 {
                for c in 0..3 {
                    a[r][c] += n[r] * n[c];
                }
                b[r] += n[r] * t[fi] * share * side;
            }
        }
        let det = |m: &[[f64; 3]; 3]| dot(m[0], cross(m[1], m[2]));
        let dd = det(&a);
        let mut d = if dd.abs() > 1e-12 {
            [0, 1, 2].map(|k| {
                let mut c = a;
                for r in 0..3 {
                    c[r][k] = b[r];
                }
                det(&c) / dd
            })
        } else {
            mul(norm(fs.iter().fold([0.0; 3], |s, &fi| add(s, mul(normals[fi], t[fi])))), tmax * side)
        };
        // a sharp spike is cut back
        let l = len(d);
        if l > tmax * 4.0 && l > 0.0 {
            d = mul(d, tmax * 4.0 / l);
        }
        add(p[v as usize], d)
    };
    let (mut inner, mut outer): (HashMap<u32, u32>, HashMap<u32, u32>) = Default::default();
    let mut v_in = |v: u32, out: &mut Out| *inner.entry(v).or_insert_with(|| { out.positions.push(offset(v, -1.0)); out.positions.len() as u32 - 1 });
    let mut v_out = |v: u32, out: &mut Out| if closed { v } else { *outer.entry(v).or_insert_with(|| { out.positions.push(offset(v, 1.0)); out.positions.len() as u32 - 1 }) };
    // 1. the faces, the walls' outer sides
    for (fi, f) in faces.iter().enumerate().filter(|(fi, _)| shown[*fi]) {
        let v = if t[fi] > 0.0 { f.v.iter().map(|&v| v_out(v, &mut out)).collect() } else { f.v.clone() };
        out.faces.push(Face { v, ..f.clone() });
        out.src.push(fi as i32);
    }
    // 2. their inner sides, and a rim where a wall ends
    for (fi, f) in faces.iter().enumerate().filter(|(fi, _)| t[*fi] > 0.0) {
        let v = f.v.iter().rev().map(|&v| v_in(v, &mut out)).collect();
        out.faces.push(Face { v, ..f.clone() });
        out.src.push(fi as i32);
        for (a, b) in sides(f) {
            if uses[&key(a, b)].iter().any(|&g| g != fi && shown[g]) {
                continue;
            }
            let v = vec![v_out(b, &mut out), v_out(a, &mut out), v_in(a, &mut out), v_in(b, &mut out)];
            out.faces.push(Face { v, ..f.clone() });
            out.src.push(fi as i32);
        }
    }
    // 3. the rods: the thick edges, and the sides of the frame faces
    let mut rods: Vec<Rod> = vec![];
    let mut rod_at: HashMap<Key, usize> = HashMap::new();
    for (k, e) in m.edges.iter().enumerate() {
        let [a, b] = e.v;
        let mat = e.mat.as_deref();
        let r = if organic_of(pal, mat) { 0.0 } else { thick_of(pal, mat) };
        if r > 0.0 && ok(a) && ok(b) && a != b && !rod_at.contains_key(&key(a, b)) {
            rod_at.insert(key(a, b), rods.len());
            rods.push(Rod { a, b, h: r, skin: Skin { mat: e.mat.clone(), color: e.color.clone(), src: -2 - k as i32 }, n: [0.0; 3], cyl: true });
        }
    }
    for (fi, f) in faces.iter().enumerate().filter(|(fi, _)| frame[*fi]) {
        for (a, b) in sides(f).into_iter().filter(|(a, b)| a != b) {
            let i = *rod_at.entry(key(a, b)).or_insert_with(|| {
                rods.push(Rod { a, b, h: thick_of(pal, f.mat.as_deref()) / 2.0, skin: Skin { mat: f.mat.clone(), color: f.color.clone(), src: fi as i32 }, n: [0.0; 3], cyl: false });
                rods.len() - 1
            });
            if len(rods[i].n) < 1e-9 {
                rods[i].n = normals[fi]; // (the beam's flat side: its frame face's plane)
            }
        }
    }
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, r) in rods.iter().enumerate() {
        at.entry(r.a).or_default().push(i);
        at.entry(r.b).or_default().push(i);
    }
    let q = |i: u32| p[i as usize];
    let mut flat: Vec<Option<(V3, V3)>> = Vec::with_capacity(rods.len());
    for r in &rods {
        if r.cyl && at[&r.a].len() == 1 && at[&r.b].len() == 1 {
            cylinder(q(r.a), q(r.b), r.h, &r.skin, &mut out);
            flat.push(None);
            continue;
        }
        let d = norm(sub(q(r.b), q(r.a)));
        let mut n = r.n;
        if len(n) < 1e-9 {
            n = uses.get(&key(r.a, r.b)).map(|u| normals[u[0]]).unwrap_or(n);
        }
        // (no face: square to the world, a lying rod's flat side up, a standing one's to x)
        if len(n) < 1e-9 {
            n = if d[1].abs() < 0.7 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        }
        flat.push(Some(beam_sides(d, n)));
    }
    let away = |i: usize, v: u32| -> Vec<Away> {
        at[&v]
            .iter()
            .filter(|&&j| j != i)
            .filter_map(|&j| flat[j].map(|(u, w)| Away { d: norm(sub(q(if rods[j].a == v { rods[j].b } else { rods[j].a }), q(v))), h: rods[j].h, u, w }))
            .collect()
    };
    // a joint of three or more whose sides do not meet square: the hull of the beams' corners there closes the seams
    let mut joints: Vec<(u32, Vec<V3>, Skin)> = vec![];
    for (i, r) in rods.iter().enumerate() {
        let Some((u, w)) = flat[i] else { continue };
        let ends = [(r.a, away(i, r.a)), (r.b, away(i, r.b))];
        let pts = beam(q(r.a), q(r.b), r.h, (u, w), &ends[0].1, &ends[1].1, &r.skin, &mut out);
        for (v, e) in &ends {
            let d = norm(sub(q(if *v == r.a { r.b } else { r.a }), q(*v)));
            let along = |y: V3| [d, u, w].iter().any(|x| (dot(*x, y).abs() - 1.0).abs() < 1e-9);
            if e.len() < 2 || e.iter().all(|o| along(o.d) && along(o.u) && along(o.w)) {
                continue;
            }
            let k = joints.iter().position(|j| j.0 == *v).unwrap_or_else(|| {
                joints.push((*v, vec![], r.skin.clone()));
                joints.len() - 1
            });
            for c in pts.iter().filter(|c| len(sub(**c, q(*v))) <= 6.0 * r.h) {
                if !joints[k].1.iter().any(|x| len(sub(*x, *c)) < 1e-9) {
                    joints[k].1.push(*c);
                }
            }
        }
    }
    for (_, pts, skin) in &joints {
        hull(pts, skin, &mut out);
    }
    // 4. the points: balls; 5. the organic edges and points: one body
    let mut prims = vec![];
    let blend = |mat: Option<&str>, r: f64| get(pal, mat).map(|m| m.blend).unwrap_or(0.5) * 3.0 * r;
    for (k, e) in m.edges.iter().enumerate() {
        let [a, b] = e.v;
        let mat = e.mat.as_deref();
        if organic_of(pal, mat) && ok(a) && ok(b) && a != b {
            let r = thick_of(pal, mat);
            prims.push(Prim { a: q(a), b: q(b), r, k: blend(mat, r), skin: Skin { mat: e.mat.clone(), color: e.color.clone(), src: -2 - k as i32 } });
        }
    }
    for (k, d) in m.points.iter().enumerate() {
        let mat = d.mat.as_deref();
        let r = thick_of(pal, mat);
        if !(r > 0.0) || !ok(d.v) {
            continue;
        }
        let skin = Skin { mat: d.mat.clone(), color: d.color.clone(), src: -2 - (m.edges.len() + k) as i32 };
        if organic_of(pal, mat) {
            prims.push(Prim { a: q(d.v), b: q(d.v), r, k: blend(mat, r), skin });
        } else {
            sphere(q(d.v), r, &skin, &mut out);
        }
    }
    organic_body(&prims, cells, &mut out);
    (Mesh { positions: out.positions, faces: out.faces, ..Default::default() }, out.src)
}

/// The edges and points with a material and no thickness: lines and dots for the view (world points, their colour).
pub fn marks(m: &Mesh, pal: &Pal) -> (Vec<(V3, V3, [u8; 3])>, Vec<(V3, [u8; 3])>) {
    let at = |i: u32| m.positions.get(i as usize).copied();
    let rgb = |mat: &Option<String>, color: &Option<String>| get(pal, mat.as_deref()).map(|m| m.rgb()).unwrap_or_else(|| crate::scene::hex_rgb(color.as_deref().unwrap_or("#c8c8c8")));
    let thin = |mat: &Option<String>| mat.as_deref().is_some_and(|m| m != NONE) && thick_of(pal, mat.as_deref()) <= 0.0;
    let lines = m.edges.iter().filter(|e| thin(&e.mat)).filter_map(|e| Some((at(e.v[0])?, at(e.v[1])?, rgb(&e.mat, &e.color)))).collect();
    let dots = m.points.iter().filter(|d| thin(&d.mat)).filter_map(|d| Some((at(d.v)?, rgb(&d.mat, &d.color)))).collect();
    (lines, dots)
}

/// These points given a material (None: they are not there any more).
pub fn set_points(m: &mut Mesh, items: &[u32], mat: Option<&str>) {
    m.points.retain(|p| !items.contains(&p.v));
    if let Some(mat) = mat {
        m.points.extend(items.iter().map(|&v| PointEl { v, mat: Some(mat.into()), ..Default::default() }));
    }
}
/// These lines given a material (None: not there any more; a crease or control points stay).
pub fn set_edges(m: &mut Mesh, items: &[Key], mat: Option<&str>) {
    for &(a, b) in items {
        match m.edges.iter_mut().find(|e| key(e.v[0], e.v[1]) == key(a, b)) {
            Some(e) => {
                e.mat = mat.map(String::from);
                e.color = None;
            }
            None if mat.is_some() => m.edges.push(EdgeEl { v: [a, b], mat: mat.map(String::from), ..Default::default() }),
            None => {}
        }
    }
    m.edges.retain(|e| e.says_something());
}

/// The solid as plain geometry: a material that made something becomes its plain copy (`plain` names it).
pub fn bake(m: &Mesh, pal: &Pal, mut plain: impl FnMut(&str) -> String) -> Mesh {
    let Some((mut b, _)) = solid(m, pal, crate::spline::FACE_BUDGET) else { return m.clone() };
    let mut names: HashMap<String, String> = HashMap::new();
    for f in &mut b.faces {
        let Some(n) = f.mat.clone() else { continue };
        if get(pal, Some(&n)).is_some_and(|p| p.derives()) {
            f.mat = Some(names.entry(n.clone()).or_insert_with(|| plain(&n)).clone());
        }
    }
    b.extra = m.extra.clone();
    crate::edit::compact(&mut b);
    b
}

/// What the solid depends on.
pub fn key_of(m: &Mesh, pal: &Pal, budget: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut mats: HashSet<&str> = HashSet::new();
    let mut last: Option<&Option<String>> = None;
    budget.hash(&mut h);
    for p in &m.positions {
        p.map(f64::to_bits).hash(&mut h);
    }
    for f in &m.faces {
        (&f.v, &f.color).hash(&mut h);
        if last != Some(&f.mat) {
            f.mat.hash(&mut h);
            mats.extend(f.mat.as_deref());
            last = Some(&f.mat);
        } else {
            0u8.hash(&mut h);
        }
    }
    for e in &m.edges {
        (e.v, &e.mat, &e.color, e.crease, e.c).hash(&mut h);
        mats.extend(e.mat.as_deref());
    }
    for d in &m.points {
        (d.v, &d.mat, &d.color).hash(&mut h);
        mats.extend(d.mat.as_deref());
    }
    let mut mats: Vec<&str> = mats.into_iter().collect();
    mats.sort_unstable();
    for n in mats {
        if let Some(p) = pal.get(n) {
            (n, p.thick.to_bits(), p.frame, p.organic, p.blend.to_bits(), p.curve.to_bits(), p.curve_res.to_bits()).hash(&mut h);
        }
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{self, Json};
    use crate::spline::FACE_BUDGET;

    /// The same numbers whatever the order of the faces: how many, the volume, the area, the sums of the corners.
    fn check(name: &str, m: &Mesh, want: &Json) {
        let (mut vol, mut area, mut mo) = (0.0, 0.0, [0.0; 6]);
        for f in &m.faces {
            let p = m.face_points(f);
            for q in &p {
                for k in 0..3 {
                    mo[k] += q[k];
                    mo[k + 3] += q[k] * q[k];
                }
            }
            for k in 1..p.len() - 1 {
                let n = cross(sub(p[k], p[0]), sub(p[k + 1], p[0]));
                area += len(n) / 2.0;
                vol += dot(p[0], n) / 6.0;
            }
        }
        let near = |a: f64, b: f64| (a - b).abs() < 1e-5 * (1.0 + b.abs());
        assert_eq!(m.faces.len() as f64, want.get("faces").f(0.0), "{name}: faces");
        assert!(near(vol, want.get("vol").f(0.0)), "{name}: volume {vol} {:?}", want.get("vol"));
        assert!(near(area, want.get("area").f(0.0)), "{name}: area {area} {:?}", want.get("area"));
        for (a, b) in mo.iter().zip(want.get("moments").arr()) {
            assert!(near(*a, b.f(0.0)), "{name}: corners {a} {b:?}");
        }
    }

    #[test]
    fn as_spider_paint_makes_it() {
        // (testdata/derive/spider-paint.json: what Spider Paint's thickMesh and textMesh give for the same meshes)
        let j = json::parse(&std::fs::read_to_string("testdata/derive/spider-paint.json").unwrap()).unwrap();
        let palette: Vec<Material> = j.get("palette").arr().iter().filter_map(Material::from_json).collect();
        let pal = pal_of(&palette);
        for c in j.get("cases").arr() {
            let name = c.get("name").str().unwrap();
            let m = Mesh::from_json(c.get("mesh")).unwrap();
            let (s, src) = solid(&m, &pal, FACE_BUDGET).unwrap();
            assert_eq!(s.faces.len(), src.len(), "{name}");
            check(name, &s, c.get("want"));
        }
        let f = crate::text::Frame { origin: [1.0, 2.0, 3.0], right: [1.0, 0.0, 0.0], up: [0.0, 1.0, 0.0], normal: [0.0, 0.0, 1.0], height: 2.0 };
        for t in j.get("texts").arr() {
            let words = t.get("text").str().unwrap();
            check(words, &crate::text::text_mesh(words, &f, "plain", "#fff"), t.get("want"));
        }
    }

    #[test]
    fn lengths_read_and_write() {
        for (t, m) in [("2cm", 0.02), ("0,5 m", 0.5), ("50000km", 5e7), ("3 mm", 0.003), ("2", 2.0)] {
            assert!((parse_length(t).unwrap() - m).abs() < 1e-9 * (1.0 + m), "{t}");
        }
        assert!(parse_length("wide").is_none() && parse_length("-2cm").is_none() && parse_length("inf").is_none() && parse_length("").is_none());
        for (m, t) in [(0.002, "2 mm"), (0.02, "2 cm"), (1.5, "1.5 m"), (5e7, "50000 km"), (0.0, "0")] {
            assert_eq!(length_text(m), t);
        }
        for t in [0.001, 0.02, 1.5, 300.0] {
            assert!((slider_to_thick(thick_to_slider(t)) - t).abs() < 0.03 * t, "{t}");
        }
    }

    #[test]
    fn a_click_on_a_rod_finds_its_edge_and_the_solid_is_kept_until_something_changes() {
        let mut sc = crate::scene::Scene::empty("t");
        sc.palette.iter_mut().find(|m| m.name == "steel").unwrap().thick = 0.05;
        let mut m = Mesh::cube([1.0; 3], [0.0; 3], "wood", "#fff");
        set_edges(&mut m, &[(0, 1)], Some("steel"));
        set_points(&mut m, &[6], Some("steel"));
        sc.objects.push(crate::scene::Object::new("o", m));
        sc.derive(&[]);
        let o = &sc.objects[0];
        let last = o.shown().faces.len() as i32 - 1;
        assert_eq!((o.cage_face(0), o.cage_face(6), o.cage_face(last)), (0, -2, -3));
        assert!((o.shown().bounds().max[1] - 0.55).abs() < 1e-9, "the ball stands out");
        let was = o.solid.clone().unwrap();
        sc.derive(&[]);
        assert!(std::sync::Arc::ptr_eq(&was, sc.objects[0].solid.as_ref().unwrap()));
        sc.palette.iter_mut().find(|m| m.name == "steel").unwrap().thick = 0.1;
        sc.derive(&[]);
        assert!((sc.objects[0].shown().bounds().max[1] - 0.6).abs() < 1e-9);
        set_edges(&mut sc.objects[0].mesh, &[(0, 1)], None);
        set_points(&mut sc.objects[0].mesh, &[6], None);
        sc.derive(&[]);
        assert!(sc.objects[0].solid.is_none());
    }

    #[test]
    fn baked_it_is_plain_geometry_of_the_same_size() {
        let mut sc = crate::scene::Scene::empty("t");
        sc.palette.iter_mut().find(|m| m.name == "wood").unwrap().thick = 0.1;
        let pal = pal_of(&sc.palette);
        let b = bake(&Mesh::cube([1.0; 3], [0.0; 3], "wood", "#fff"), &pal, |n| format!("{n} solid"));
        assert!((crate::blade::measure(&b) - 0.488).abs() < 1e-9);
        assert!(b.faces.iter().all(|f| f.mat.as_deref() == Some("wood solid")));
        assert!(!needs(&b, &pal));
    }
}
