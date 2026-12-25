// Procedural materials (3Draft's material.procedural): rust, marble, wood, granite, patina, worn, computed from the point in
// space (no UV, no texture), each with its seed, scale (the features' size in metres), amount, and for those that read the
// model's shape (rust, worn) the width of the band along its edges; cloud and foliage fill the volume with voxels instead.
// The window's shader (desk/shaders/scene.frag) and the software picture below draw the same pattern: the same integer hash.
// The noise and the baking are ports of the engine's (gl.js, edges.js, volume.js).
use crate::app::App;
use crate::json::{num, Json};
use crate::math::*;
use crate::mesh::Mesh;
use crate::render::{Camera, Image};
use crate::scene::{Material, Object};
use std::collections::HashMap;

pub const KINDS: [&str; 8] = ["rust", "marble", "wood", "granite", "patina", "worn", "cloud", "foliage"];
pub const CLOUD: u8 = 7;
pub const FOLIAGE: u8 = 8;
/// a cloud's or a crown's voxel is `scale` wide: above this it looks like nothing
const VOL_SCALE_MAX: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proc {
    /// 1 … 8, the place in KINDS + 1 (as in the shaders)
    pub kind: u8,
    pub seed: u32,
    pub scale: f64,
    pub amount: f64,
    pub edge: f64,
}

impl Proc {
    pub fn new(kind: &str) -> Option<Proc> {
        let k = KINDS.iter().position(|n| *n == kind)?;
        Some(Proc { kind: k as u8 + 1, seed: 1, scale: 0.25, amount: 0.5, edge: 0.05 })
    }
    pub fn name(&self) -> &'static str {
        KINDS[self.kind as usize - 1]
    }
    pub fn volume(&self) -> bool {
        self.kind >= CLOUD
    }
    pub fn edges(&self) -> bool {
        matches!(self.kind, 1 | 6)
    }
    pub fn text(&self) -> String {
        format!("{} seed {} scale {} amount {}{}", self.name(), self.seed, num(self.scale), num(self.amount), if self.edges() { format!(" edge {}", num(self.edge)) } else { String::new() })
    }
}

impl Material {
    pub fn proc(&self) -> Option<Proc> {
        let j = &self.extra.iter().find(|(k, _)| k == "procedural")?.1;
        let mut p = Proc::new(j.get("kind").str()?)?;
        let f = |k: &str| j.get(k).num().filter(|v| v.is_finite());
        if let Some(s) = f("seed") {
            p.seed = (s.round().abs() % 16777216.0) as u32;
        }
        if let Some(s) = f("scale") {
            p.scale = s.max(1e-4);
        }
        if let Some(a) = f("amount") {
            p.amount = a.clamp(0.0, 1.0);
        }
        if let Some(e) = f("edge").filter(|e| *e > 0.0) {
            p.edge = e.max(1e-6);
        }
        Some(p)
    }
    pub fn set_proc(&mut self, p: Option<Proc>) {
        self.extra.retain(|(k, _)| k != "procedural");
        let Some(mut p) = p else { return };
        if p.volume() {
            p.scale = p.scale.min(VOL_SCALE_MAX);
        }
        let mut kv = vec![("kind", Json::str_of(p.name())), ("seed", Json::Num(p.seed as f64)), ("scale", Json::Num(p.scale)), ("amount", Json::Num(p.amount))];
        if p.edges() {
            kv.push(("edge", Json::Num(p.edge)));
        }
        self.extra.push(("procedural".into(), Json::obj_from(kv)));
    }
}

// ---- the noise

fn pcg(v: u32) -> u32 {
    let s = v.wrapping_mul(747796405).wrapping_add(2891336453);
    let w = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(277803737);
    (w >> 22) ^ w
}
fn hash3(x: i32, y: i32, z: i32, seed: u32) -> f64 {
    pcg(x as u32 ^ pcg(y as u32 ^ pcg(z as u32 ^ pcg(seed)))) as f64 / 4294967295.0
}
fn vnoise(p: V3, seed: u32) -> f64 {
    let i = p.map(|v| v.floor());
    let u: V3 = std::array::from_fn(|k| {
        let f = p[k] - i[k];
        f * f * (3.0 - 2.0 * f)
    });
    let [x, y, z] = i.map(|v| v as i32);
    // (the inner hashes are shared by the cells beside each other)
    let hz = [pcg(z as u32 ^ pcg(seed)), pcg(z.wrapping_add(1) as u32 ^ pcg(seed))];
    let h = |dx: i32, dy: i32, dz: usize| pcg(x.wrapping_add(dx) as u32 ^ pcg(y.wrapping_add(dy) as u32 ^ hz[dz])) as f64 / 4294967295.0;
    let m = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let row = |dy: i32, dz: usize| m(h(0, dy, dz), h(1, dy, dz), u[0]);
    m(m(row(0, 0), row(1, 0), u[1]), m(row(0, 1), row(1, 1), u[1]), u[2])
}
fn fbm(p: V3, seed: u32) -> f64 {
    let (mut s, mut a, mut q) = (0.0, 0.5, p);
    for k in 0..5 {
        s += a * vnoise(q, seed.wrapping_add(k * 101));
        q = mul(q, 2.03);
        a *= 0.5;
    }
    s / 0.96875
}
fn cells(p: V3, seed: u32) -> f64 {
    let i = p.map(|v| v.floor() as i32);
    let mut best = 9.0f64;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let c = [i[0].wrapping_add(x), i[1].wrapping_add(y), i[2].wrapping_add(z)];
                let o = [hash3(c[0], c[1], c[2], seed), hash3(c[0], c[1], c[2], seed + 7), hash3(c[0], c[1], c[2], seed + 13)];
                best = best.min(len(sub(add(c.map(|v| v as f64), o), p)));
            }
        }
    }
    best
}
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The surface at the point `w` with the normal `n`: its colour (0..1), metal and rough. `e`: how near a convex and a concave
/// edge it is (0..1).
pub fn surface(pr: &Proc, w: V3, n: V3, e: [f64; 2], bc: V3, bm: f64, br: f64) -> (V3, f64, f64) {
    let seed = pr.seed.wrapping_mul(1013).wrapping_add(17);
    let q = mul(w, 1.0 / pr.scale.max(1e-4));
    let am = pr.amount;
    let hex = |r: f64, g: f64, b: f64| [r / 255.0, g / 255.0, b / 255.0];
    match pr.kind {
        1 => {
            let streak = fbm([q[0] * 3.0, q[1] * 0.35, q[2] * 3.0], seed + 5);
            let r = fbm(q, seed) * 0.7 + fbm(mul(q, 4.0), seed + 1) * 0.3 + n[1].max(0.0) * 0.12 + (streak - 0.5) * 0.35 + e[0] * 0.35 + e[1] * 0.45;
            let spots = 1.0 - smooth(0.08, 0.32, cells(mul(q, 2.5), seed + 2));
            let m = (smooth(1.0 - am - 0.1, 1.0 - am + 0.1, r) + spots * am * 0.8).clamp(0.0, 1.0);
            let t = fbm(mul(q, 2.0), seed + 3);
            let rc = lerp(hex(61.0, 36.0, 22.0), hex(139.0, 58.0, 26.0), smooth(0.3, 0.6, t));
            let rc = lerp(rc, hex(181.0, 86.0, 42.0), smooth(0.55, 0.8, t) * 0.8);
            (lerp(bc, rc, m), bm * (1.0 - m), mix(br, 0.92, m))
        }
        2 => {
            let t = q[0] * 0.8 + q[1] * 0.45 + q[2] * 0.3 + fbm(mul(q, 0.9), seed) * (2.0 + 6.0 * am);
            let pi = 3.14159;
            let v = (1.0 - (t * pi).sin().abs()).powi(4) * 0.75;
            let fine = (1.0 - ((t * 2.7 + fbm(mul(q, 3.0), seed + 1) * 3.0) * pi).sin().abs()).powi(40) * 0.25;
            let cloud = fbm(mul(q, 1.7), seed + 2);
            let dark = add(mul(bc, 0.28), hex(18.0, 20.0, 24.0));
            (lerp(mul(bc, 0.92 + 0.12 * cloud), dark, (v + fine).clamp(0.0, 1.0)), 0.0, br.min(0.22))
        }
        3 => {
            let r = (q[0] * q[0] + q[2] * q[2]).sqrt() + fbm([q[0], q[1] * 0.15, q[2]], seed) * (0.6 + 1.4 * am);
            let ring = (r * 2.2).rem_euclid(1.0);
            let late = smooth(0.55, 0.95, ring) * (1.0 - smooth(0.95, 1.0, ring));
            let grain = fbm([q[0] * 14.0, q[1] * 0.7, q[2] * 14.0], seed + 1);
            (mul(bc, (1.0 - 0.42 * late) * (0.88 + 0.22 * grain)), 0.0, br.max(0.6))
        }
        4 => {
            let g = fbm(mul(q, 0.8), seed);
            let dark = smooth(0.74 - am * 0.16, 0.8 - am * 0.16, vnoise(mul(q, 24.0), seed + 1));
            let light = smooth(0.78, 0.84, vnoise(add(mul(q, 19.0), [17.0; 3]), seed + 2));
            let c = lerp(mul(bc, 0.85 + 0.3 * g), hex(34.0, 32.0, 34.0), dark * 0.9);
            (lerp(c, hex(236.0, 228.0, 222.0), light * 0.8), 0.0, mix(br, 0.45, 0.5))
        }
        5 => {
            let r = fbm(q, seed) * 0.75 + fbm(mul(q, 5.0), seed + 1) * 0.25 + n[1].max(0.0) * 0.18;
            let m = smooth(1.0 - am - 0.12, 1.0 - am + 0.12, r);
            let pc = lerp(hex(63.0, 140.0, 118.0), hex(140.0, 205.0, 180.0), fbm(mul(q, 3.0), seed + 2));
            (lerp(bc, pc, m), bm * (1.0 - m), mix(br, 0.85, m))
        }
        6 => {
            let nz = fbm(mul(q, 3.0), seed);
            let chip = e[0] * (0.2 + 1.6 * nz) + (vnoise(mul(q, 12.0), seed + 1) - 0.5) * 0.35;
            let wear = smooth(0.62 - am * 0.4, 0.7 - am * 0.4, chip);
            let grime = smooth(0.2, 0.9, e[1] * (0.6 + 0.8 * fbm(mul(q, 2.0), seed + 2))) * (0.5 + 0.5 * am);
            let paint = mul(bc, 0.9 + 0.15 * fbm(mul(q, 1.5), seed + 3));
            (mul(lerp(paint, hex(184.0, 181.0, 173.0), wear), 1.0 - 0.55 * grime), mix(bm, 1.0, wear), mix(mix(br, 0.3, wear), 0.95, grime * 0.7))
        }
        // (the terminal's stand-in for the voxels: the mass's own surface in leaf blocks; the window walks the volume)
        FOLIAGE => {
            let c = sub(q, mul(n, 0.5)).map(|v| v.floor() as i32);
            let tint = hash3(c[0], c[1], c[2], seed + 29);
            let g = c.map(|v| v as f64 * 0.35);
            let v = vnoise(g, seed) * 0.65 + hash3(c[0], c[1], c[2], seed + 1) * 0.35;
            let warm: V3 = std::array::from_fn(|k| bc[k] * mix(1.0, [1.35, 1.2, 0.55][k], tint * 0.45));
            (mul(warm, (0.8 + 0.4 * (tint * 7.31).fract()) * (0.45 + 0.75 * v)), bm, br)
        }
        _ => (bc, bm, br),
    }
}

// ---- the shape (edges.js)

fn point_key(p: V3) -> [i64; 3] {
    p.map(|v| (v * 1e5).round() as i64)
}

/// Every face's edges (corner k to k + 1): how sharply the next face turns there, -1..1 (+ convex: 1 at a right angle and
/// more; - a crease; an open edge counts as convex).
pub fn sharpness(m: &Mesh) -> Vec<Vec<f64>> {
    let normals: Vec<V3> = m.faces.iter().map(|f| crate::mesh::newell(&m.face_points(f))).collect();
    let centers: Vec<V3> = m.faces.iter().map(|f| crate::mesh::center_of(&m.face_points(f))).collect();
    let key = |a: u32, b: u32| {
        let (x, y) = (point_key(m.positions[a as usize]), point_key(m.positions[b as usize]));
        if x < y { (x, y) } else { (y, x) }
    };
    type EdgeKey = ([i64; 3], [i64; 3]);
    let mut by: HashMap<EdgeKey, Vec<usize>> = HashMap::new();
    for (fi, f) in m.faces.iter().enumerate() {
        for k in 0..f.v.len() {
            by.entry(key(f.v[k], f.v[(k + 1) % f.v.len()])).or_default().push(fi);
        }
    }
    m.faces
        .iter()
        .enumerate()
        .map(|(fi, f)| {
            (0..f.v.len())
                .map(|k| {
                    let (ia, ib) = (f.v[k], f.v[(k + 1) % f.v.len()]);
                    let others: Vec<usize> = by[&key(ia, ib)].iter().copied().filter(|g| *g != fi).collect();
                    if others.is_empty() {
                        return 1.0;
                    }
                    let mid = mul(add(m.positions[ia as usize], m.positions[ib as usize]), 0.5);
                    let mut s = 0.0f64;
                    for g in others {
                        let turn = dot(normals[fi], normals[g]).clamp(-1.0, 1.0).acos();
                        let convex = dot(sub(centers[g], mid), normals[fi]) <= 0.0;
                        let v = (turn / std::f64::consts::FRAC_PI_2).min(1.0) * if convex { 1.0 } else { -1.0 };
                        if v.abs() > s.abs() {
                            s = v;
                        }
                    }
                    s
                })
                .collect()
        })
        .collect()
}

/// The edge attributes of a fan triangle (0, k, k + 1) of a face: per corner its distance to the edge opposite it over the
/// radius, and the three edges' sharpness (a diagonal: 0).
pub fn triangle_edges(pts: &[V3], tri: [usize; 3], sharp: &[f64], radius: f64) -> [[f32; 6]; 3] {
    let n = pts.len();
    let [a, b, c] = tri;
    let of = |i: usize, j: usize| if (i + 1) % n == j { sharp[i] } else if (j + 1) % n == i { sharp[j] } else { 0.0 };
    let s = [of(b, c) as f32, of(c, a) as f32, of(a, b) as f32];
    let area2 = len(cross(sub(pts[b], pts[a]), sub(pts[c], pts[a])));
    let h = |i: usize, j: usize| (area2 / len(sub(pts[j], pts[i])).max(1e-12) / radius.max(1e-9)) as f32;
    [[h(b, c), 0.0, 0.0, s[0], s[1], s[2]], [0.0, h(c, a), 0.0, s[0], s[1], s[2]], [0.0, 0.0, h(a, b), s[0], s[1], s[2]]]
}

/// How near a point of a face is to its convex and its concave edges (the shader's edgeMask).
fn edge_mask(pts: &[V3], sharp: &[f64], p: V3, radius: f64) -> [f64; 2] {
    let mut e = [0.0f64; 2];
    for (k, &s) in sharp.iter().enumerate() {
        if s == 0.0 {
            continue;
        }
        let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
        let d = norm(sub(b, a));
        let v = sub(p, a);
        let near = 1.0 - smooth(0.0, 1.0, len(sub(v, mul(d, dot(v, d)))) / radius);
        e[0] = e[0].max(s.max(0.0) * near);
        e[1] = e[1].max((-s).max(0.0) * near);
    }
    e
}

// ---- the software picture

/// What a pixel's surface becomes once its colour is known: (the colour 0..1, the metal, the normal, the point) -> the pixel.
pub type Shade<'a> = dyn Fn(&Object, usize, [u8; 3], f64, V3) -> [u8; 3] + Sync + 'a;

/// The solid pixels whose material is procedural, coloured by the point they show (after the depth is known, so each once).
pub fn paint_pixels(img: &mut Image, cam: &Camera, objects: &[Object], pal: &HashMap<String, Material>, shade: &Shade) {
    let procs: HashMap<&str, (Proc, &Material)> = pal.iter().filter_map(|(k, m)| Some((k.as_str(), (m.proc()?, m)))).collect();
    if procs.is_empty() {
        return;
    }
    // (the shape is read once an object, and not for a mesh too big to look at it each frame)
    let sharp: Vec<Option<Vec<Vec<f64>>>> = objects
        .iter()
        .map(|o| {
            let m = o.shown();
            let reads = m.faces.len() <= 6000 && m.faces.iter().any(|f| f.mat.as_deref().and_then(|n| procs.get(n)).is_some_and(|p| p.0.edges()));
            reads.then(|| sharpness(m))
        })
        .collect();
    let (w, n) = (img.w, std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8));
    if w == 0 || img.h == 0 {
        return;
    }
    let rows = img.h.div_ceil(n);
    let (obj, face, depth) = (&img.obj, &img.face, &img.depth);
    std::thread::scope(|sc| {
        for (part, chunk) in img.rgb.chunks_mut(rows * w).enumerate() {
            let (procs, sharp) = (&procs, &sharp);
            sc.spawn(move || {
                for (i, out) in chunk.iter_mut().enumerate() {
                    let k = part * rows * w + i;
                    let (oi, fi) = (obj[k], face[k]);
                    if oi < 0 || fi < 0 {
                        continue;
                    }
                    let Some(o) = objects.get(oi as usize) else { continue };
                    let m = o.shown();
                    let Some(f) = m.faces.get(fi as usize) else { continue };
                    let Some((p, mat)) = f.mat.as_deref().and_then(|n| procs.get(n)) else { continue };
                    let z = depth[k] as f64;
                    let (nx, ny) = (((k % w) as f64 + 0.5 - cam.cx) / cam.k, -((k / w) as f64 + 0.5 - cam.cy) / cam.k);
                    let at = add(cam.eye, mul(add(cam.f, add(mul(cam.r, nx), mul(cam.u, ny))), z));
                    let pts = m.face_points(f);
                    let nn = crate::mesh::newell(&pts);
                    let nn = if dot(nn, sub(cam.eye, at)) < 0.0 { mul(nn, -1.0) } else { nn };
                    let e = sharp[oi as usize].as_ref().filter(|_| p.edges()).map(|s| edge_mask(&pts, &s[fi as usize], at, p.edge)).unwrap_or([0.0; 2]);
                    let (c, metal, _) = surface(p, at, nn, e, mat.rgb().map(|v| v as f64 / 255.0), mat.metal, mat.rough);
                    *out = shade(o, fi as usize, c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8), metal, nn);
                }
            });
        }
    });
}

// ---- the volume (volume.js)

const MAX_CELLS: i32 = 96;

/// A cloud's or a crown's voxels: the first cell, the size in cells, a texel (RGBA) each, x fastest. Foliage: r a leaf block,
/// g its light, b its tint; a cloud: r the density, g how high in it.
#[derive(Clone, Debug)]
pub struct Block {
    pub origin: [i32; 3],
    pub dims: [i32; 3],
    pub data: Vec<u8>,
}

/// Which cells lie wholly inside the closed triangle soup (rays along x, the crossings counted).
fn solid_cells(tris: &[[V3; 3]], origin: [i32; 3], dims: [i32; 3], scale: f64) -> Vec<bool> {
    let [nx, ny, nz] = dims.map(|d| d as usize);
    let mut out = vec![false; nx * ny * nz];
    let mut bins: Vec<Vec<usize>> = vec![vec![]; nz];
    for (t, tr) in tris.iter().enumerate() {
        let z = |f: fn(f64, f64) -> f64| f(f(tr[0][2], tr[1][2]), tr[2][2]) / scale - origin[2] as f64;
        let (a, b) = (z(f64::min).floor().max(0.0) as usize, z(f64::max).floor().min(nz as f64 - 1.0));
        if b >= 0.0 {
            for bin in bins.iter_mut().take(b as usize + 1).skip(a) {
                bin.push(t);
            }
        }
    }
    let crossings = |y: f64, z: f64, list: &[usize]| {
        let mut xs: Vec<f64> = list
            .iter()
            .filter_map(|&t| {
                let [a, b, c] = tris[t];
                let d = (b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]);
                if d.abs() < 1e-14 {
                    return None;
                }
                let u = ((y - a[1]) * (c[2] - a[2]) - (z - a[2]) * (c[1] - a[1])) / d;
                let v = ((b[1] - a[1]) * (z - a[2]) - (b[2] - a[2]) * (y - a[1])) / d;
                (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| a[0] + u * (b[0] - a[0]) + v * (c[0] - a[0]))
            })
            .collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    let inside = |xs: &[f64], x: f64| xs.iter().take_while(|v| **v < x).count() % 2 == 1;
    let pull = 0.0101;
    for k in 0..nz {
        for j in 0..ny {
            let mut rays = vec![];
            for fz in [0.0137, 0.9871] {
                for fy in [0.0113, 0.9893] {
                    rays.push(crossings((origin[1] as f64 + j as f64 + fy) * scale, (origin[2] as f64 + k as f64 + fz) * scale, &bins[k]));
                }
            }
            for i in 0..nx {
                let x0 = (origin[0] as f64 + i as f64 + pull) * scale;
                let x1 = (origin[0] as f64 + i as f64 + 1.0 - pull) * scale;
                out[(k * ny + j) * nx + i] = rays.iter().all(|xs| inside(xs, x0) && inside(xs, x1));
            }
        }
    }
    out
}

/// How deep each solid cell lies: 1 on the rim towards 0 in the middle; -1 empty.
fn depth_of(solid: &[bool], dims: [i32; 3]) -> Vec<f64> {
    let [nx, ny, nz] = dims;
    let near = |c: usize| {
        let c = c as i32;
        let (i, j, k) = (c % nx, c / nx % ny, c / (nx * ny));
        [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].map(|(a, b, e)| {
            let (x, y, z) = (i + a, j + b, k + e);
            (x >= 0 && y >= 0 && z >= 0 && x < nx && y < ny && z < nz).then(|| ((z * ny + y) * nx + x) as usize).filter(|&q| solid[q])
        })
    };
    let mut d = vec![0i32; solid.len()];
    let mut queue: Vec<usize> = (0..solid.len()).filter(|&c| solid[c] && near(c).iter().any(|q| q.is_none())).collect();
    for &c in &queue {
        d[c] = 1;
    }
    let mut deepest = 1;
    while !queue.is_empty() {
        let mut next = vec![];
        for c in queue {
            for q in near(c).into_iter().flatten() {
                if d[q] == 0 {
                    d[q] = d[c] + 1;
                    deepest = deepest.max(d[q]);
                    next.push(q);
                }
            }
        }
        queue = next;
    }
    d.iter().map(|&v| if v == 0 { -1.0 } else if deepest > 1 { 1.0 - (v - 1) as f64 / (deepest - 1) as f64 } else { 1.0 }).collect()
}

/// One part made of a cloud or of leaves, baked from its triangles.
pub fn bake(p: &Proc, tris: &[[V3; 3]]) -> Block {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in tris.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    let r: V3 = std::array::from_fn(|k| ((hi[k] - lo[k]) / 2.0).max(1e-4));
    let c = mul(add(lo, hi), 0.5);
    let mut origin: [i32; 3] = std::array::from_fn(|a| ((c[a] - r[a]) / p.scale).floor() as i32 - 1);
    let end: [i32; 3] = std::array::from_fn(|a| ((c[a] + r[a]) / p.scale).floor() as i32 + 2);
    let dims: [i32; 3] = std::array::from_fn(|a| (end[a] - origin[a]).clamp(1, MAX_CELLS));
    for a in 0..3 {
        origin[a] += ((end[a] - origin[a] - dims[a]) / 2).max(0); // (too big: its middle)
    }
    let s = p.seed.wrapping_mul(1013).wrapping_add(17);
    let depth = depth_of(&solid_cells(tris, origin, dims, p.scale), dims);
    let mut data = vec![0u8; depth.len() * 4];
    let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    for (o, &rr) in depth.iter().enumerate() {
        if rr < 0.0 {
            continue;
        }
        let i = o as i32;
        let g = [origin[0] + i % dims[0], origin[1] + i / dims[0] % dims[1], origin[2] + i / (dims[0] * dims[1])];
        let gf = g.map(|v| v as f64);
        let t = &mut data[o * 4..o * 4 + 4];
        if p.kind == FOLIAGE {
            let v = vnoise(mul(gf, 0.35), s) * 0.65 + hash3(g[0], g[1], g[2], s + 1) * 0.35;
            if v <= 0.2 + 0.5 * smooth(0.55, 1.0, rr) - (p.amount - 0.5) * 0.3 {
                continue;
            }
            t[0] = 255;
            t[1] = byte(0.35 + 0.65 * smooth(0.35, 0.95, rr));
            t[2] = byte(hash3(g[0], g[1], g[2], s + 29));
        } else {
            let up = ((((gf[1] + 0.5) * p.scale - c[1]) / r[1]) * 0.5 + 0.5).clamp(0.0, 1.0);
            let lump = vnoise(mul(gf, 0.22), s + 11);
            let shape = 1.0 - rr * (0.75 + lump * 0.9);
            let den = ((shape * 1.6 + (hash3(g[0], g[1], g[2], s + 2) - 0.5) * 0.3 + (p.amount - 0.5) * 0.4 - 0.05) * 3.0).clamp(0.0, 1.0);
            if den > 0.0 {
                t[0] = byte(den).max(1);
                t[1] = byte(up);
            }
        }
    }
    Block { origin, dims, data }
}

/// The parts of a mesh (faces joined by a shared corner) among the faces `with` picks: each face's part.
pub fn parts(m: &Mesh, with: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut up: Vec<usize> = (0..m.faces.len()).collect();
    fn find(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut first: HashMap<[i64; 3], usize> = HashMap::new();
    for (fi, f) in m.faces.iter().enumerate().filter(|(i, _)| with(*i)) {
        for &k in &f.v {
            match first.get(&point_key(m.positions[k as usize])) {
                Some(&o) => {
                    let (a, b) = (find(&mut up, fi), find(&mut up, o));
                    up[a] = b;
                }
                None => {
                    first.insert(point_key(m.positions[k as usize]), fi);
                }
            }
        }
    }
    (0..m.faces.len()).map(|i| find(&mut up, i)).collect()
}

// ---- /proc

fn stair(at: V3, w: f64, n: usize) -> Mesh {
    let (h, d) = (0.4, 0.45);
    let mut side = vec![[0.0, 0.0]];
    for i in 0..n {
        side.push([i as f64 * d, (i + 1) as f64 * h]);
        side.push([(i + 1) as f64 * d, (i + 1) as f64 * h]);
    }
    side.push([n as f64 * d, 0.0]);
    let k = side.len() as u32;
    let row = |x: f64| side.iter().map(move |s| [at[0] + x, at[1] + s[1], at[2] + s[0] - n as f64 * d / 2.0]).collect::<Vec<V3>>();
    let mut faces: Vec<Vec<u32>> = (0..k).map(|i| vec![i, (i + 1) % k, k + (i + 1) % k, k + i]).collect();
    faces.push((0..k).rev().collect());
    faces.push((k..2 * k).collect());
    made([row(-w / 2.0), row(w / 2.0)].concat(), faces)
}
pub fn made(positions: Vec<V3>, faces: Vec<Vec<u32>>) -> Mesh {
    let mut m = Mesh::cube([1.0; 3], [0.0; 3], "", "#c8c8c8");
    let f = m.faces[0].clone();
    m.positions = positions;
    m.faces = faces.into_iter().map(|v| crate::mesh::Face { v, ..f.clone() }).collect();
    m
}
pub fn ball(c: V3, r: V3, n: usize) -> Mesh {
    let mut pts = vec![];
    for j in 0..=n {
        for i in 0..2 * n {
            let (t, a) = (std::f64::consts::PI * j as f64 / n as f64, std::f64::consts::PI * i as f64 / n as f64);
            pts.push([c[0] + r[0] * t.sin() * a.cos(), c[1] + r[1] * t.cos(), c[2] + r[2] * t.sin() * a.sin()]);
        }
    }
    let w = 2 * n as u32;
    let faces = (0..n as u32).flat_map(|j| (0..w).map(move |i| (j * w + i, j * w + (i + 1) % w))).map(|(a, b)| vec![a, b, b + w, a + w]).collect();
    made(pts, faces)
}
fn drum(c: V3, r: f64, h: f64, n: usize) -> Mesh {
    let pts = (0..n)
        .flat_map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [[c[0] + r * a.cos(), c[1], c[2] + r * a.sin()], [c[0] + r * a.cos(), c[1] + h, c[2] + r * a.sin()]]
        })
        .collect();
    let n = n as u32;
    let mut faces: Vec<Vec<u32>> = (0..n).map(|i| vec![2 * i, 2 * i + 1, 2 * ((i + 1) % n) + 1, 2 * ((i + 1) % n)]).collect();
    faces.push((0..n).rev().map(|i| 2 * i + 1).collect());
    faces.push((0..n).map(|i| 2 * i).collect());
    made(pts, faces)
}

/// A cone, a drum or what lies between: the radius below and on top.
pub fn cone(c: V3, r0: f64, r1: f64, h: f64, n: usize) -> Mesh {
    if r1 > 0.0 {
        return drum(c, r0, h, n);
    }
    let turn = std::f64::consts::PI / n as f64;
    let mut pts: Vec<V3> = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64 + turn;
            [c[0] + r0 * a.cos(), c[1], c[2] + r0 * a.sin()]
        })
        .collect();
    pts.push([c[0], c[1] + h, c[2]]);
    let n = n as u32;
    let mut faces: Vec<Vec<u32>> = (0..n).map(|i| vec![i, n, (i + 1) % n]).collect();
    faces.push((0..n).collect());
    made(pts, faces)
}

impl App {
    /// /proc: a procedural surface on the current material.
    pub(crate) fn proc_command(&mut self, arg: &str) {
        let w: Vec<&str> = arg.split_whitespace().collect();
        let usage = format!("/proc {} [seed n] [scale x] [amount 0..1] [edge width] · /proc off · /proc demo", KINDS.join(" | "));
        if w.first() == Some(&"demo") {
            return self.proc_demo();
        }
        let Some(m) = self.scene.palette.get(self.mat) else { return self.note("choose a material first (P, /mat name)") };
        let (name, now) = (m.name.clone(), m.proc());
        let Some(first) = w.first() else {
            return self.note(match now {
                Some(p) => format!("{name}: {}", p.text()),
                None => format!("{name}: no procedural ({usage})"),
            });
        };
        if matches!(*first, "off" | "none" | "--") {
            self.set_proc(None);
            return self.note(format!("{name}: no procedural"));
        }
        // (a new kind on a procedural material keeps its numbers)
        let known = Proc::new(first).map(|p| now.map(|o| Proc { kind: p.kind, ..o }).unwrap_or(p));
        let Some(mut p) = known.or(now) else { return self.note(usage) };
        let rest = if known.is_some() { &w[1..] } else { &w[..] };
        for kv in rest.chunks(2) {
            let v = kv.get(1).and_then(|v| v.replace(',', ".").parse::<f64>().ok()).filter(|v| v.is_finite());
            match (kv[0], v) {
                ("seed", Some(v)) => p.seed = (v.round().abs() % 16777216.0) as u32,
                ("scale", Some(v)) if v > 0.0 => p.scale = v,
                ("amount", Some(v)) => p.amount = v.clamp(0.0, 1.0),
                ("edge", Some(v)) if v > 0.0 => p.edge = v,
                _ => return self.note(usage),
            }
        }
        self.set_proc(Some(p));
        let p = self.scene.palette[self.mat].proc().unwrap_or(p);
        self.note(format!("{name}: {}", p.text()));
    }

    /// The current material's procedural (undoable).
    pub(crate) fn set_proc(&mut self, p: Option<Proc>) {
        if self.scene.palette.get(self.mat).is_none_or(|m| m.proc() == p) {
            return;
        }
        self.push_undo();
        self.scene.palette[self.mat].set_proc(p);
        self.dirty = true;
    }

    /// /proc demo: samples of every kind next to the scene.
    fn proc_demo(&mut self) {
        self.push_undo();
        let mats: [(&str, &str, f64, f64, f64, &str, u32, f64, f64); 8] = [
            ("rusty-iron", "#5a5d60", 0.85, 0.35, 0.0, "rust", 7, 0.35, 0.5),
            ("marble", "#e9e6df", 0.0, 0.3, 0.0, "marble", 3, 0.6, 0.5),
            ("oak", "#b07a45", 0.0, 0.7, 0.0, "wood", 2, 0.12, 0.5),
            ("granite", "#a89a92", 0.0, 0.5, 0.0, "granite", 5, 0.25, 0.5),
            ("old-copper", "#b8733d", 0.9, 0.3, 0.0, "patina", 9, 0.3, 0.55),
            ("worn-paint", "#2f6b8f", 0.2, 0.55, 0.0, "worn", 4, 0.3, 0.5),
            ("cloud", "#f6f6f8", 0.0, 1.0, 0.0, "cloud", 3, 0.16, 0.5),
            ("leaves", "#4c7a32", 0.0, 0.75, 0.3, "foliage", 6, 0.1, 0.5),
        ];
        for (name, color, metal, rough, soft, kind, seed, scale, amount) in mats {
            let mut m = Material::new(name, color, metal, rough, 1.0, 0.0);
            m.soft = soft;
            m.set_proc(Proc::new(kind).map(|p| Proc { seed, scale, amount, edge: if kind == "worn" { 0.08 } else { p.edge }, ..p }));
            match self.scene.palette.iter_mut().find(|p| p.name == name) {
                Some(p) => *p = m,
                None => self.scene.palette.push(m),
            }
        }
        let cube = |c: V3, s: f64| Mesh::cube([s; 3], c, "", "#c8c8c8");
        let pine = made(vec![[23.0, 0.8, -1.0], [25.0, 0.8, -1.0], [25.0, 0.8, 1.0], [23.0, 0.8, 1.0], [24.0, 4.2, 0.0]], vec![vec![0, 1, 2, 3], vec![0, 4, 1], vec![1, 4, 2], vec![2, 4, 3], vec![3, 4, 0]]);
        let things = [
            ("rusty barrel", drum([0.0; 3], 0.7, 2.2, 36), "rusty-iron"),
            ("marble ball", ball([2.2, 1.0, 0.0], [1.0; 3], 24), "marble"),
            ("oak log", drum([4.4, 0.0, 0.0], 0.8, 2.1, 36), "oak"),
            ("granite block", cube([6.6, 0.9, 0.0], 1.8), "granite"),
            ("copper dome", ball([8.8, 1.0, 0.0], [1.0; 3], 24), "old-copper"),
            ("worn stair", stair([11.0, 0.0, 0.0], 1.6, 3), "worn-paint"),
            ("worn crate", cube([13.4, 0.8, 0.0], 1.6), "worn-paint"),
            ("cloud", ball([17.0, 3.2, 0.0], [1.7, 0.8, 1.1], 16), "cloud"),
            ("tree trunk", drum([21.0, 0.0, 0.0], 0.18, 1.6, 12), "oak"),
            ("tree crown", ball([21.0, 2.4, 0.0], [1.2, 1.1, 1.2], 16), "leaves"),
            ("pine trunk", drum([24.0, 0.0, 0.0], 0.15, 1.0, 12), "oak"),
            ("pine crown", pine, "leaves"),
        ];
        // to the right of what is there
        let b = self.scene.bounds();
        let empty = self.scene.objects.is_empty() || !b.radius.is_finite();
        let shift = if empty { 0.0 } else { b.max[0] + 1.5 };
        for (name, mut mesh, mat) in things {
            let color = self.scene.material(mat).map(|m| m.color.clone());
            for f in &mut mesh.faces {
                f.mat = Some(mat.to_string());
                f.color = color.clone();
            }
            mesh.translate([shift, 0.0, 0.0]);
            self.scene.objects.push(Object::new(name, mesh));
        }
        if empty {
            self.fit();
        }
        self.dirty = true;
        self.note("procedural samples: rust, marble, wood, granite, patina, worn paint on a stair and a crate, a cloud, a tree crown and a pine");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_the_engines() {
        // (volume.js: hash3(1, 2, 3, 4) and hash3(-1, 0, 5, 30))
        assert!((hash3(1, 2, 3, 4) - 0.9912028482628993).abs() < 1e-12, "{}", hash3(1, 2, 3, 4));
        assert!((hash3(-1, 0, 5, 30) - 0.636830043894432).abs() < 1e-12, "{}", hash3(-1, 0, 5, 30));
        assert!((vnoise([1.3, -2.4, 0.7], 9) - 0.5026555303758197).abs() < 1e-12, "{}", vnoise([1.3, -2.4, 0.7], 9));
    }

    #[test]
    fn the_shape_is_read_from_the_edges() {
        let s = sharpness(&Mesh::cube([1.0; 3], [0.0; 3], "", "#fff"));
        assert!(s.iter().flatten().all(|v| (v - 1.0).abs() < 1e-9), "a cube is all convex");
        assert!(sharpness(&stair([0.0; 3], 1.0, 2)).iter().flatten().any(|v| *v < -0.9), "a stair has creases");
    }

    #[test]
    fn a_crown_is_baked_inside_its_mesh() {
        let m = ball([0.0; 3], [1.0; 3], 12);
        let tris: Vec<[V3; 3]> = m.faces.iter().map(|f| m.face_points(f)).flat_map(|p| [[p[0], p[1], p[2]], [p[0], p[2], p[3]]]).collect();
        let mut p = Proc::new("foliage").unwrap();
        p.scale = 0.1;
        let b = bake(&p, &tris);
        let full = b.data.chunks(4).filter(|t| t[0] > 0).count();
        assert!(full > 800 && full < 4200, "{full} of {:?}", b.dims);
        assert_eq!(b.data[0], 0, "the corner is empty");
    }

    #[test]
    fn proc_sets_the_material_and_the_file_keeps_it() {
        let mut a = App::new(crate::app::load_scene("globe").unwrap(), crate::store::Store::open(None));
        a.command("/mat steel");
        a.command("/proc rust seed 7 scale 0.3 amount 0.6");
        let p = a.scene.material("steel").unwrap().proc().unwrap();
        assert_eq!((p.name(), p.seed, p.scale, p.amount), ("rust", 7, 0.3, 0.6));
        let back = Material::from_json(&a.scene.material("steel").unwrap().to_json()).unwrap();
        assert_eq!(back.proc(), Some(p));
        a.command("/proc cloud scale 3");
        assert_eq!(a.scene.material("steel").unwrap().proc().unwrap().scale, 0.4);
        a.command("/proc off");
        assert_eq!(a.scene.material("steel").unwrap().proc(), None);
        a.undo();
        assert!(a.scene.material("steel").unwrap().proc().is_some());
        a.command("/new");
        a.command("/proc demo");
        assert_eq!(a.scene.objects.len(), 12);
    }
}
