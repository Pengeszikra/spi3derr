// Curved (subdivision) surfaces, Spider Paint's src/spline.js in Rust (its rules: docs/spline-surfaces.md there): the mesh is
// the low-poly cage of a smooth surface, worked out from it and never saved. Catmull-Clark of the faces whose material curves
// (`curve` 0…1, the strength; `curveRes`: about how many segments a cage edge), sharp lines (edges[].crease), the open border a
// curve of its own, flat neighbours held (no gap), and edges with control points (edges[].c) as cubic Béziers the surface goes
// through.
use crate::math::*;
use crate::mesh::{EdgeEl, Face, Mesh};
use crate::thick::Pal;
use std::collections::{HashMap, HashSet};

type Key = (u32, u32);
fn key(a: u32, b: u32) -> Key {
    crate::edit::line_key(a, b)
}

/// The most faces a curved object is made of (fewer steps if more), and while it is dragged.
pub const FACE_BUDGET: usize = 200_000;
pub const DRAG_BUDGET: usize = 1500;

/// Subdivision steps for a resolution (segments a cage edge): 2 -> 1, 4 -> 2, 8 -> 3, 16 -> 4, 32 and 64 -> 5.
pub fn levels_of(res: f64) -> usize {
    (res.log2().round() as i64).clamp(1, 5) as usize
}

fn curve_of(pal: &Pal, mat: Option<&str>) -> f64 {
    mat.and_then(|m| pal.get(m)).map(|m| m.curve).unwrap_or(0.0)
}

fn explicit(m: &Mesh, e: &EdgeEl) -> bool {
    e.v[0] != e.v[1] && e.c.is_some_and(|c| c.iter().chain(&e.v).all(|&i| (i as usize) < m.positions.len()))
}

/// Does the mesh have curved faces (a material with curve, or an edge with control points)?
pub fn has_spline(m: &Mesh, pal: &Pal) -> bool {
    if m.edges.iter().any(|e| explicit(m, e)) {
        return true;
    }
    if !pal.values().any(|p| p.curve > 0.0) {
        return false;
    }
    crate::thick::any_run(m, |mat| curve_of(pal, mat) > 0.0)
}

fn bez(p: &[V3; 4], t: f64) -> V3 {
    let s = 1.0 - t;
    let (a, b, c, d) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
    [0, 1, 2].map(|k| a * p[0][k] + b * p[1][k] + c * p[2][k] + d * p[3][k])
}

struct SFace {
    v: Vec<u32>,
    fi: usize,
    s: f64,
}
#[derive(Default)]
struct SEdge {
    f: Vec<usize>,
    flat: bool,
}
#[derive(Clone)]
struct Pin {
    c: [V3; 4],
    /// the parameters of the edge's two ends (its smaller index first)
    t: [f64; 2],
}

/// The mesh with its curved faces made smooth, and the cage face each of its faces came from. The cage's own points keep their
/// indices (so its edges and points still mean the same). `budget`: about the most faces (few while something is dragged).
pub fn spline_mesh(m: &Mesh, pal: &Pal, budget: usize) -> (Mesh, Vec<i32>) {
    let mut pinned: HashMap<Key, Pin> = HashMap::new();
    for e in m.edges.iter().filter(|e| explicit(m, e)) {
        let p = |i: u32| m.positions[i as usize];
        let c = e.c.unwrap();
        let q = [p(e.v[0]), p(c[0]), p(c[1]), p(e.v[1])];
        let q = if e.v[0] < e.v[1] { q } else { [q[3], q[2], q[1], q[0]] };
        pinned.insert(key(e.v[0], e.v[1]), Pin { c: q, t: [0.0, 1.0] });
    }
    let sides = |v: &[u32]| -> Vec<Key> { (0..v.len()).map(|k| key(v[k], v[(k + 1) % v.len()])).collect() };
    let (mut levels, mut work) = (1, 0usize);
    let mut faces: Vec<SFace> = m
        .faces
        .iter()
        .enumerate()
        .map(|(fi, f)| {
            let mut s = if f.v.len() < 3 { 0.0 } else { curve_of(pal, f.mat.as_deref()) };
            if s == 0.0 && f.v.len() >= 3 && !pinned.is_empty() && sides(&f.v).iter().any(|k| pinned.contains_key(k)) {
                s = 1.0; // (beside an edge with control points: fully)
            }
            if s > 0.0 {
                let res = f.mat.as_deref().and_then(|n| pal.get(n)).map(|p| p.curve_res).unwrap_or(8.0);
                levels = levels.max(levels_of(res));
                work += f.v.len();
            }
            SFace { v: f.v.clone(), fi, s }
        })
        .collect();
    while levels > 1 && work * 4usize.pow(levels as u32 - 1) > budget {
        levels -= 1;
    }
    let mut pos = m.positions.clone();
    let mut crease: HashSet<Key> = m.edges.iter().filter(|e| e.crease).map(|e| key(e.v[0], e.v[1])).collect();
    for _ in 0..levels {
        // the edges of the curved faces (in the order they come), the faces beside them, the points flat faces hold
        let mut order: Vec<Key> = vec![];
        let mut edges: HashMap<Key, SEdge> = HashMap::new();
        let mut held: HashSet<u32> = HashSet::new();
        for (fi, f) in faces.iter().enumerate() {
            if f.s <= 0.0 {
                held.extend(&f.v);
                continue;
            }
            for k in sides(&f.v) {
                if k.0 != k.1 {
                    edges.entry(k).or_insert_with(|| { order.push(k); SEdge::default() }).f.push(fi);
                }
            }
        }
        for f in faces.iter().filter(|f| f.s <= 0.0) {
            for k in sides(&f.v) {
                if let Some(e) = edges.get_mut(&k) {
                    e.flat = true;
                }
            }
        }
        let mut next = pos.clone();
        // face points: the middle of each curved face
        let mut fp = vec![u32::MAX; faces.len()];
        for (fi, f) in faces.iter().enumerate().filter(|(_, f)| f.s > 0.0) {
            let c = f.v.iter().fold([0.0; 3], |t, &v| add(t, pos[v as usize]));
            fp[fi] = next.len() as u32;
            next.push(mul(c, 1.0 / f.v.len() as f64));
        }
        // edge points
        let mut ep: HashMap<Key, u32> = HashMap::with_capacity(order.len());
        let mut next_pinned: HashMap<Key, Pin> = HashMap::new();
        for k in &order {
            let e = &edges[k];
            let (a, b) = (pos[k.0 as usize], pos[k.1 as usize]);
            let mid = mul(add(a, b), 0.5);
            let at = next.len() as u32;
            let p = if let Some(pin) = pinned.get(k) {
                let t = (pin.t[0] + pin.t[1]) / 2.0;
                // (the new point's index is the larger of each pair)
                next_pinned.insert(key(k.0, at), Pin { c: pin.c, t: [pin.t[0], t] });
                next_pinned.insert(key(k.1, at), Pin { c: pin.c, t: [pin.t[1], t] });
                bez(&pin.c, t)
            } else if e.flat || crease.contains(k) || e.f.len() != 2 {
                mid
            } else {
                let smooth = mul(add(add(a, b), add(next[fp[e.f[0]] as usize], next[fp[e.f[1]] as usize])), 0.25);
                lerp(mid, smooth, (faces[e.f[0]].s + faces[e.f[1]].s) / 2.0)
            };
            next.push(p);
            ep.insert(*k, at);
        }
        // the cage's points move to their smooth place, or along a crease; or stay (a corner, held by a flat face or a curve)
        let mut around: HashMap<u32, (Vec<usize>, Vec<Key>)> = HashMap::new();
        for k in &order {
            for v in [k.0, k.1] {
                around.entry(v).or_default().1.push(*k);
            }
        }
        for (fi, f) in faces.iter().enumerate().filter(|(_, f)| f.s > 0.0) {
            for v in &f.v {
                if let Some(r) = around.get_mut(v) {
                    if r.0.last() != Some(&fi) {
                        r.0.push(fi);
                    }
                }
            }
        }
        let pinned_at: HashSet<u32> = pinned.keys().flat_map(|k| [k.0, k.1]).collect();
        for (&v, (fs, es)) in &around {
            if held.contains(&v) || pinned_at.contains(&v) || fs.is_empty() {
                continue;
            }
            let here = pos[v as usize];
            let other = |k: &Key| pos[if k.0 == v { k.1 } else { k.0 } as usize];
            let w = fs.iter().map(|&fi| faces[fi].s).sum::<f64>() / fs.len() as f64;
            let sharp: Vec<&Key> = es.iter().filter(|k| crease.contains(k) || edges[k].f.len() != 2).collect();
            if sharp.len() > 2 || (sharp.len() == 2 && fs.len() == 1) {
                continue; // a corner
            }
            if sharp.len() == 2 {
                let c = mul(add(add(mul(here, 6.0), other(sharp[0])), other(sharp[1])), 1.0 / 8.0);
                next[v as usize] = lerp(here, c, w);
                continue;
            }
            let n = es.len() as f64;
            let f = mul(fs.iter().fold([0.0; 3], |t, &fi| add(t, next[fp[fi] as usize])), 1.0 / fs.len() as f64);
            let r = mul(es.iter().fold([0.0; 3], |t, k| add(t, mul(add(here, other(k)), 0.5))), 1.0 / n);
            next[v as usize] = lerp(here, mul(add(add(f, mul(r, 2.0)), mul(here, n - 3.0)), 1.0 / n), w);
        }
        // the new faces: a curved one of n corners -> n quads; a flat one takes the new points on its split sides
        crease = crease
            .into_iter()
            .flat_map(|k| match ep.get(&k) {
                Some(&at) => vec![key(k.0, at), key(k.1, at)],
                None => vec![k],
            })
            .collect();
        let mut out = Vec::with_capacity(faces.len() * 4);
        for (fi, f) in faces.into_iter().enumerate() {
            let n = f.v.len();
            if f.s <= 0.0 {
                let mut v = Vec::with_capacity(n);
                for k in 0..n {
                    v.push(f.v[k]);
                    v.extend(ep.get(&key(f.v[k], f.v[(k + 1) % n])));
                }
                out.push(SFace { v, ..f });
                continue;
            }
            for k in 0..n {
                let (a, b, z) = (f.v[k], f.v[(k + 1) % n], f.v[(k + n - 1) % n]);
                if let (Some(&ab), Some(&za)) = (ep.get(&key(a, b)), ep.get(&key(z, a))) {
                    out.push(SFace { v: vec![a, ab, fp[fi], za], fi: f.fi, s: f.s });
                }
            }
        }
        for (k, pin) in pinned {
            if !ep.contains_key(&k) {
                next_pinned.insert(k, pin);
            }
        }
        faces = out;
        pos = next;
        pinned = next_pinned;
    }
    let src = faces.iter().map(|f| f.fi as i32).collect();
    let faces = faces.into_iter().map(|f| Face { v: f.v, ..m.faces[f.fi].clone() }).collect();
    (Mesh { positions: pos, faces, edges: m.edges.clone(), points: m.points.clone(), extra: vec![] }, src)
}

/// These lines made sharp (on) or smooth again; an entry that then says nothing goes.
pub fn set_crease(m: &mut Mesh, lines: &[Key], on: bool) {
    for &(a, b) in lines {
        match m.edges.iter_mut().find(|e| key(e.v[0], e.v[1]) == key(a, b)) {
            Some(e) => e.crease = on,
            None if on => m.edges.push(EdgeEl { v: [a, b], crease: true, ..Default::default() }),
            None => {}
        }
    }
    m.edges.retain(|e| e.says_something());
}
