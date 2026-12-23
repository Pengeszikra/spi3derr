// VV – vector sketch and surface fill: Spider Paint's src/vv/vv.mjs in Rust (the same algorithms, the same tolerances).
//
// Loose strokes (3D points on a carrier: a plane, a sphere – a globe or the virtual drawing sphere –, or any mesh) are taken
// into a 2D chart of the carrier, made splines (Ramer–Douglas–Peucker + centripetal Catmull-Rom: the density they were drawn
// with does not matter), and joined as Rustroke joins them: crossings split first (the lines as drawn), then a loose end is
// closed onto a line near it or to another loose end within the gap (never across a line; an overshoot reaches for nothing),
// overshoots and dangling chains are pruned (Tarjan's bridges), the
// faces are traced by the angle of the edges at each node. The region round the fill point (with its holes) is filled with
// quads only: the loops resampled (corners kept), a triangular lattice inside, Bowyer–Watson Delaunay with the contour kept by
// midpoint refinement, triangles paired into good quads, one subdivision (a quad → 4, a triangle → 3: every face a quad), a
// relaxation that never folds a face. The patch goes back onto the carrier (lifted a little), every fill is checked
// (quads only, no degenerate or doubled face, one orientation, facing out), and may be extruded into a closed solid.
use crate::math::{add, cross, dot, len, mul, sub, V3};
use crate::mesh::{Face, Mesh};
use std::collections::{HashMap, HashSet};

pub type P2 = [f64; 2];

fn nrm(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-300 { mul(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}
fn d2(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn lerp2(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
/// > 0: a b c turn left
fn cross2(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
/// signed: > 0 counter-clockwise
pub fn area2(poly: &[P2]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| poly[i][0] * poly[(i + 1) % n][1] - poly[(i + 1) % n][0] * poly[i][1]).sum::<f64>() / 2.0
}
pub fn in_poly(p: P2, poly: &[P2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}
/// the nearest point of segment a b to p: (t, q, d)
fn near_on_seg(p: P2, a: P2, b: P2) -> (f64, P2, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx * dx + dy * dy;
    let t = if l > 1e-300 { ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l } else { 0.0 }.clamp(0.0, 1.0);
    let q = [a[0] + dx * t, a[1] + dy * t];
    (t, q, d2(p, q))
}
fn seg_dist(p: P2, poly: &[P2]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| near_on_seg(p, poly[i], poly[(i + 1) % n]).2).fold(f64::INFINITY, f64::min)
}
/// two segments' crossing (or touch, the ends included): the params on each and the point
fn crossing(a: P2, b: P2, c: P2, d: P2) -> Option<(f64, f64, P2)> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    // parallel (by the angle, not by an absolute number: the next piece of a straight line is parallel up to rounding, and a
    // "crossing" worked out of that noise lies anywhere along it)
    if den.abs() <= 1e-9 * r[0].hypot(r[1]) * s[0].hypot(s[1]) {
        return None;
    }
    let qp = [c[0] - a[0], c[1] - a[1]];
    let t = (qp[0] * s[1] - qp[1] * s[0]) / den;
    let u = (qp[0] * r[1] - qp[1] * r[0]) / den;
    let e = 1e-9;
    if t < -e || t > 1.0 + e || u < -e || u > 1.0 + e {
        return None;
    }
    Some((t, u, [a[0] + r[0] * t, a[1] + r[1] * t]))
}
/// two unit vectors across the normal n (u × v = n)
fn frame_of(n: V3) -> (V3, V3, V3) {
    let n = nrm(n);
    let helper = if n[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = nrm(cross(helper, n));
    let v = cross(n, u);
    (u, v, n)
}

// ---------------------------------------------------------------- the carriers
/// A hit of a ray on a mesh.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f64,
    pub point: V3,
    pub normal: V3,
}

pub type Raycast = Box<dyn Fn(V3, V3) -> Option<Hit>>;

/// What the strokes lie on.
pub enum Surface {
    Plane { point: V3, normal: V3 },
    Sphere { center: V3, radius: f64 },
    /// any mesh: a raycaster on it and the side it is seen from
    Mesh { raycast: Raycast, toward: Option<V3> },
}

/// The chart: the carrier's 2D reference.
pub enum Chart {
    Plane { o: V3, u: V3, v: V3, n: V3 },
    /// azimuthal equidistant round n (distances from the touching point kept, the stretch across at most θ / sin θ)
    Sphere { c: V3, r: f64, u: V3, v: V3, n: V3, cos_reach: f64 },
    Mesh { o: V3, u: V3, v: V3, n: V3, raycast: Raycast, far: f64, misses: std::cell::Cell<usize> },
}

impl Chart {
    pub fn plane(point: V3, normal: V3) -> Chart {
        let (u, v, n) = frame_of(normal);
        Chart::Plane { o: point, u, v, n }
    }
    pub fn sphere(center: V3, radius: f64, dir: V3, reach_deg: f64) -> Chart {
        let (u, v, n) = frame_of(dir);
        Chart::Sphere { c: center, r: radius, u, v, n, cos_reach: (reach_deg.min(170.0).to_radians()).cos() }
    }
    /// the best-fit plane of the points, its normal turned towards `toward`; the 2D points go back along it by the raycaster
    pub fn mesh(points: &[V3], raycast: Raycast, toward: Option<V3>, span: f64) -> Chart {
        let k = points.len().max(1) as f64;
        let o = mul(points.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / k);
        let mut c = [[0.0f64; 3]; 3];
        for p in points {
            let d = sub(*p, o);
            for i in 0..3 {
                for j in 0..3 {
                    c[i][j] += d[i] * d[j];
                }
            }
        }
        let apply = |m: &[[f64; 3]; 3], x: V3| [dot(m[0], x), dot(m[1], x), dot(m[2], x)];
        let power = |m: &[[f64; 3]; 3], seed: V3| {
            let mut x = nrm(seed);
            for _ in 0..60 {
                x = nrm(apply(m, x));
            }
            x
        };
        let e1 = power(&c, [1.0, 0.31, 0.17]);
        let l1 = dot(e1, apply(&c, e1));
        let mut c2 = c;
        for i in 0..3 {
            for j in 0..3 {
                c2[i][j] -= l1 * e1[i] * e1[j];
            }
        }
        let e2 = power(&c2, cross(e1, [0.13, 1.0, 0.29]));
        let e2 = nrm(sub(e2, mul(e1, dot(e1, e2))));
        let mut n = nrm(cross(e1, e2));
        if !n[0].is_finite() || len(cross(e1, e2)) < 1e-9 {
            n = nrm(toward.unwrap_or([0.0, 1.0, 0.0]));
        }
        if let Some(t) = toward {
            if dot(n, t) < 0.0 {
                n = mul(n, -1.0);
            }
        }
        let (u, v, _) = frame_of(n);
        Chart::Mesh { o, u, v, n, raycast, far: span * 4.0, misses: std::cell::Cell::new(0) }
    }

    pub fn n(&self) -> V3 {
        match self {
            Chart::Plane { n, .. } | Chart::Sphere { n, .. } | Chart::Mesh { n, .. } => *n,
        }
    }
    pub fn center(&self) -> Option<V3> {
        match self {
            Chart::Sphere { c, .. } => Some(*c),
            _ => None,
        }
    }
    pub fn misses(&self) -> usize {
        match self {
            Chart::Mesh { misses, .. } => misses.get(),
            _ => 0,
        }
    }

    pub fn to2(&self, p: V3) -> Option<P2> {
        match self {
            Chart::Plane { o, u, v, .. } | Chart::Mesh { o, u, v, .. } => {
                let d = sub(p, *o);
                Some([dot(d, *u), dot(d, *v)])
            }
            Chart::Sphere { c, r, u, v, n, cos_reach } => {
                let d = nrm(sub(p, *c));
                let k = dot(d, *n);
                if k < *cos_reach {
                    return None;
                }
                let (a, b) = (dot(d, *u), dot(d, *v));
                let s = a.hypot(b);
                if s < 1e-12 {
                    return Some([0.0, 0.0]);
                }
                let t = s.atan2(k) * r;
                Some([a / s * t, b / s * t])
            }
        }
    }

    fn on_surface(&self, q3: V3) -> Option<Hit> {
        let Chart::Mesh { n, raycast, far, .. } = self else { return None };
        let a = raycast(add(q3, mul(*n, *far)), mul(*n, -1.0)); // from the outside, towards the surface
        let b = raycast(q3, *n);
        let off = |h: &Hit| dot(sub(h.point, q3), *n).abs();
        match (a, b) {
            (Some(a), Some(b)) => Some(if off(&a) <= off(&b) { a } else { b }),
            (a, b) => a.or(b),
        }
    }

    pub fn to3(&self, q: P2) -> V3 {
        match self {
            Chart::Plane { o, u, v, .. } => add(*o, add(mul(*u, q[0]), mul(*v, q[1]))),
            Chart::Sphere { c, r, u, v, n, .. } => {
                let l = q[0].hypot(q[1]);
                if l < 1e-12 {
                    return add(*c, mul(*n, *r));
                }
                let t = l / r;
                add(*c, mul(add(mul(*n, t.cos()), add(mul(*u, t.sin() * q[0] / l), mul(*v, t.sin() * q[1] / l))), *r))
            }
            Chart::Mesh { o, u, v, misses, .. } => {
                let q3 = add(*o, add(mul(*u, q[0]), mul(*v, q[1])));
                match self.on_surface(q3) {
                    Some(h) => h.point,
                    None => {
                        misses.set(misses.get() + 1);
                        q3
                    }
                }
            }
        }
    }

    pub fn normal(&self, p: V3) -> V3 {
        match self {
            Chart::Plane { n, .. } => *n,
            Chart::Sphere { c, .. } => nrm(sub(p, *c)),
            Chart::Mesh { n, .. } => {
                let m = self.on_surface(p).map(|h| nrm(h.normal)).unwrap_or(*n);
                if dot(m, *n) < 0.0 { mul(m, -1.0) } else { m }
            }
        }
    }
}

/// The sphere through the points (least squares): (center, radius, rms relative to the radius).
pub fn fit_sphere(points: &[V3]) -> Option<(V3, f64, f64)> {
    let mut m = [[0.0f64; 5]; 4];
    for p in points {
        let row = [2.0 * p[0], 2.0 * p[1], 2.0 * p[2], 1.0];
        let rhs = dot(*p, *p);
        for i in 0..4 {
            m[i][4] += row[i] * rhs;
            for j in 0..4 {
                m[i][j] += row[i] * row[j];
            }
        }
    }
    for c in 0..4 {
        let mut piv = c;
        for r in c + 1..4 {
            if m[r][c].abs() > m[piv][c].abs() {
                piv = r;
            }
        }
        if m[piv][c].abs() < 1e-14 {
            return None;
        }
        m.swap(c, piv);
        for r in 0..4 {
            if r == c {
                continue;
            }
            let f = m[r][c] / m[c][c];
            for k in c..5 {
                m[r][k] -= f * m[c][k];
            }
        }
    }
    let s: Vec<f64> = (0..4).map(|i| m[i][4] / m[i][i]).collect();
    let center = [s[0], s[1], s[2]];
    let radius = (s[3] + dot(center, center)).max(0.0).sqrt();
    let e: f64 = points.iter().map(|p| (len(sub(*p, center)) - radius).powi(2)).sum();
    Some((center, radius, if radius > 0.0 { (e / points.len() as f64).sqrt() / radius } else { f64::INFINITY }))
}

/// A raycaster over a mesh: (origin, dir) → the nearest hit (the faces as fans).
pub fn mesh_raycast(mesh: &Mesh) -> Raycast {
    let p = &mesh.positions;
    let mut tris: Vec<[V3; 3]> = vec![];
    for f in &mesh.faces {
        for k in 1..f.v.len().saturating_sub(1) {
            tris.push([p[f.v[0] as usize], p[f.v[k] as usize], p[f.v[k + 1] as usize]]);
        }
    }
    Box::new(move |origin: V3, dir: V3| {
        let d = nrm(dir);
        let mut best: Option<Hit> = None;
        for [a, b, c] in &tris {
            let (e1, e2) = (sub(*b, *a), sub(*c, *a));
            let pv = cross(d, e2);
            let det = dot(e1, pv);
            if det.abs() < 1e-14 {
                continue;
            }
            let t0 = sub(origin, *a);
            let u = dot(t0, pv) / det;
            if !(-1e-9..=1.0 + 1e-9).contains(&u) {
                continue;
            }
            let qv = cross(t0, e1);
            let v = dot(d, qv) / det;
            if v < -1e-9 || u + v > 1.0 + 1e-9 {
                continue;
            }
            let t = dot(e2, qv) / det;
            if t > 1e-9 && best.is_none_or(|b| t < b.t) {
                best = Some(Hit { t, point: add(origin, mul(d, t)), normal: nrm(cross(e1, e2)) });
            }
        }
        best
    })
}

// ---------------------------------------------------------------- the spline
/// Ramer–Douglas–Peucker: the points that keep the line within eps.
pub fn simplify(pts: &[P2], eps: f64) -> Vec<P2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (mut best, mut bi) = (-1.0, 0);
        for i in a + 1..b {
            let d = near_on_seg(pts[i], pts[a], pts[b]).2;
            if d > best {
                best = d;
                bi = i;
            }
        }
        if best > eps {
            keep[bi] = true;
            stack.push((a, bi));
            stack.push((bi, b));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Centripetal Catmull-Rom through the control points, sampled every `spacing`.
pub fn catmull_rom(ctrl: &[P2], spacing: f64) -> Vec<P2> {
    if ctrl.len() < 2 {
        return ctrl.to_vec();
    }
    let mut p = vec![ctrl[0]];
    p.extend_from_slice(ctrl);
    p.push(ctrl[ctrl.len() - 1]);
    let mut out = vec![ctrl[0]];
    let or1 = |x: f64| if x == 0.0 { 1.0 } else { x };
    for i in 1..p.len() - 2 {
        let (p0, p1, p2, p3) = (p[i - 1], p[i], p[i + 1], p[i + 2]);
        let kt = |a: P2, b: P2| d2(a, b).sqrt().max(1e-12);
        let t0 = 0.0;
        let t1 = t0 + kt(p0, p1);
        let t2 = t1 + kt(p1, p2);
        let t3 = t2 + kt(p2, p3);
        let n = ((d2(p1, p2) / spacing).ceil() as usize).max(1);
        for k in 1..=n {
            let t = t1 + (t2 - t1) * k as f64 / n as f64;
            let a1 = lerp2(p0, p1, (t - t0) / or1(t1 - t0));
            let a2 = lerp2(p1, p2, (t - t1) / or1(t2 - t1));
            let a3 = lerp2(p2, p3, (t - t2) / or1(t3 - t2));
            let b1 = lerp2(a1, a2, (t - t0) / or1(t2 - t0));
            let b2 = lerp2(a2, a3, (t - t1) / or1(t3 - t1));
            out.push(if k == n { p2 } else { lerp2(b1, b2, (t - t1) / or1(t2 - t1)) });
        }
    }
    out
}

/// A stroke (2D chart points, any density) → its spline as a polyline.
pub fn stroke_line(pts: &[P2], tol: f64) -> Vec<P2> {
    let clean: Vec<P2> = pts.iter().enumerate().filter(|(i, p)| *i == 0 || d2(**p, pts[i - 1]) > tol * 1e-3).map(|(_, p)| *p).collect();
    if clean.len() < 2 {
        return clean;
    }
    catmull_rom(&simplify(&clean, tol * 0.15), tol * 0.5)
}

// ---------------------------------------------------------------- Rustroke's graph
#[derive(Clone, Debug)]
pub struct TFace {
    pub cycle: Vec<usize>,
    pub poly: Vec<P2>,
    pub area: f64,
    pub comp: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Topology {
    pub nodes: Vec<P2>,
    pub edges: Vec<[usize; 2]>,
    pub faces: Vec<TFace>,
    pub comps: usize,
}

fn ekey(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

/// Lines (chart polylines) → the planar graph and its faces (see the top).
pub fn topology(lines: &[Vec<P2>], tol: f64, gap: f64) -> Topology {
    let l: Vec<Vec<P2>> = lines.iter().filter(|l| l.len() >= 2).cloned().collect();
    // 1. segments, crossings split (a grid keeps it near linear). The lines are taken as they were drawn: nothing is moved
    // before the crossings are known, so a line that crosses another keeps its crossing whatever the tolerance is.
    struct Seg {
        a: P2,
        b: P2,
        cuts: Vec<(f64, P2)>,
    }
    let mut segs: Vec<Seg> = vec![];
    for line in &l {
        for k in 0..line.len() - 1 {
            if d2(line[k], line[k + 1]) > 1e-12 {
                segs.push(Seg { a: line[k], b: line[k + 1], cuts: vec![] });
            }
        }
    }
    let cs = (tol * 4.0).max(1e-9);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut cells: Vec<(i64, i64)> = vec![]; // (the cells in the order they were first met: the same result every run)
    for (i, s) in segs.iter().enumerate() {
        let (x0, x1) = ((s.a[0].min(s.b[0]) / cs).floor() as i64, (s.a[0].max(s.b[0]) / cs).floor() as i64);
        let (y0, y1) = ((s.a[1].min(s.b[1]) / cs).floor() as i64, (s.a[1].max(s.b[1]) / cs).floor() as i64);
        for x in x0..=x1 {
            for y in y0..=y1 {
                let e = grid.entry((x, y)).or_insert_with(|| {
                    cells.push((x, y));
                    vec![]
                });
                e.push(i);
            }
        }
    }
    let mut tested: HashSet<(usize, usize)> = HashSet::new();
    let mut cuts: Vec<(usize, f64, P2)> = vec![];
    for c in &cells {
        let bucket = &grid[c];
        for i in 0..bucket.len() {
            for j in i + 1..bucket.len() {
                let (a, b) = (bucket[i], bucket[j]);
                if !tested.insert(ekey(a, b)) {
                    continue;
                }
                if let Some((t, u, p)) = crossing(segs[a].a, segs[a].b, segs[b].a, segs[b].b) {
                    cuts.push((a, t, p));
                    cuts.push((b, u, p));
                }
            }
        }
    }
    for (s, t, p) in cuts {
        segs[s].cuts.push((t, p));
    }
    // 2. nodes (points closer than a hair are one), edges (no doubles)
    let hair = tol * 1e-3;
    let mut nodes: Vec<P2> = vec![];
    let mut node_grid: HashMap<(i64, i64), usize> = HashMap::new();
    fn node_of(p: P2, hair: f64, nodes: &mut Vec<P2>, node_grid: &mut HashMap<(i64, i64), usize>) -> usize {
        let (gx, gy) = ((p[0] / hair).round() as i64, (p[1] / hair).round() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(&h) = node_grid.get(&(gx + dx, gy + dy)) {
                    if d2(nodes[h], p) <= hair {
                        return h;
                    }
                }
            }
        }
        nodes.push(p);
        node_grid.insert((gx, gy), nodes.len() - 1);
        nodes.len() - 1
    }
    let mut edge_set: HashSet<(usize, usize)> = HashSet::new();
    let mut edges: Vec<[usize; 2]> = vec![];
    fn add_edge(a: usize, b: usize, edges: &mut Vec<[usize; 2]>, edge_set: &mut HashSet<(usize, usize)>) {
        if a != b && edge_set.insert(ekey(a, b)) {
            edges.push([a, b]);
        }
    }
    for s in &mut segs {
        s.cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut pts = vec![s.a];
        pts.extend(s.cuts.iter().map(|c| c.1));
        pts.push(s.b);
        for k in 0..pts.len() - 1 {
            let a = node_of(pts[k], hair, &mut nodes, &mut node_grid);
            let b = node_of(pts[k + 1], hair, &mut nodes, &mut node_grid);
            add_edge(a, b, &mut edges, &mut edge_set);
        }
    }
    let degree = |nodes: &[P2], edges: &[[usize; 2]]| {
        let mut deg = vec![0usize; nodes.len()];
        for e in edges {
            deg[e[0]] += 1;
            deg[e[1]] += 1;
        }
        deg
    };
    // 3. closing the loose ends. An end is loose when it is the tip of a tail (a chain that ends free). A SHORT tail hanging
    // off a crossing (at most 1.5 tol) is an overshoot: it is left alone (the next step takes it away), it never reaches for
    // anything. Every other loose end may be closed, the nearest way first, each end once, and only by a line that crosses
    // nothing: onto a line near it (within tol; not its own last 3 tol): the line is split there; or to another loose end
    // (within gap; the two ends of one short line are not joined).
    {
        let mut adj: Vec<Vec<usize>> = vec![vec![]; nodes.len()];
        for e in &edges {
            adj[e[0]].push(e[1]);
            adj[e[1]].push(e[0]);
        }
        struct End {
            v: usize,
            own: HashMap<usize, f64>, // node -> how far along the tail from the tip
            length: f64,
            other: Option<usize>,
        }
        let mut ends: Vec<End> = vec![];
        for v in 0..nodes.len() {
            if adj[v].len() != 1 {
                continue;
            }
            let mut own = HashMap::new();
            own.insert(v, 0.0);
            let (mut prev, mut cur) = (v, adj[v][0]);
            let mut length = d2(nodes[v], nodes[cur]);
            while adj[cur].len() == 2 {
                own.insert(cur, length);
                let next = if adj[cur][0] == prev { adj[cur][1] } else { adj[cur][0] };
                length += d2(nodes[cur], nodes[next]);
                prev = cur;
                cur = next;
            }
            let junction = adj[cur].len() > 2;
            if junction && length <= tol * 1.5 {
                continue; // an overshoot
            }
            own.insert(cur, length);
            ends.push(End { v, own, length, other: if junction { None } else { Some(cur) } });
        }
        // (d, the end, the other end | the edge and the point on it)
        enum To {
            End(usize),
            Edge(usize, P2),
        }
        let mut cands: Vec<(f64, usize, To)> = vec![];
        for e in &ends {
            let p = nodes[e.v];
            for f in &ends {
                if f.v <= e.v {
                    continue;
                }
                if e.other == Some(f.v) && e.length <= tol * 3.0 {
                    continue; // (the two ends of one short line)
                }
                let d = d2(p, nodes[f.v]);
                if d <= gap {
                    cands.push((d, e.v, To::End(f.v)));
                }
            }
            for (ei, ed) in edges.iter().enumerate() {
                let (a, b) = (ed[0], ed[1]);
                if a == e.v || b == e.v {
                    continue;
                }
                // (its own line only farther than 3 tolerances along it: an end is near its own last steps)
                if let (Some(x), Some(y)) = (e.own.get(&a), e.own.get(&b)) {
                    if x.min(*y) < tol * 3.0 {
                        continue;
                    }
                }
                let (_, q, d) = near_on_seg(p, nodes[a], nodes[b]);
                if d <= tol {
                    cands.push((d, e.v, To::Edge(ei, q)));
                }
            }
        }
        cands.sort_by(|x, y| x.0.total_cmp(&y.0)); // (stable: equal distances keep their order)
        // does the segment p q cross an edge (a touch at its own ends does not count)?
        let crosses = |p: P2, q: P2, skip: &[usize], nodes: &[P2], edges: &[[usize; 2]]| {
            edges.iter().any(|e| {
                if skip.contains(&e[0]) || skip.contains(&e[1]) {
                    return false;
                }
                crossing(p, q, nodes[e[0]], nodes[e[1]]).is_some_and(|(t, _, _)| t > 1e-6 && t < 1.0 - 1e-6)
            })
        };
        let mut used: HashSet<usize> = HashSet::new();
        let mut pieces: HashMap<usize, Vec<usize>> = HashMap::new(); // an edge that was split: the pieces cut off it
        for (_, a_end, to) in cands {
            if used.contains(&a_end) {
                continue;
            }
            match to {
                To::End(b_end) => {
                    if used.contains(&b_end) || crosses(nodes[a_end], nodes[b_end], &[a_end, b_end], &nodes, &edges) {
                        continue;
                    }
                    used.insert(a_end);
                    used.insert(b_end);
                    add_edge(a_end, b_end, &mut edges, &mut edge_set);
                }
                To::Edge(edge, q) => {
                    // the piece of that edge the point is on now (the edge may have been split by an earlier closing)
                    let mut all = vec![edge];
                    let mut i = 0;
                    while i < all.len() {
                        if let Some(more) = pieces.get(&all[i]) {
                            all.extend(more.iter().copied());
                        }
                        i += 1;
                    }
                    let (mut ei, mut best) = (edge, f64::INFINITY);
                    for x in all {
                        let d = near_on_seg(q, nodes[edges[x][0]], nodes[edges[x][1]]).2;
                        if d < best {
                            best = d;
                            ei = x;
                        }
                    }
                    let (a, b) = (edges[ei][0], edges[ei][1]);
                    if crosses(nodes[a_end], q, &[a_end, a, b], &nodes, &edges) {
                        continue;
                    }
                    let n = node_of(q, hair, &mut nodes, &mut node_grid);
                    used.insert(a_end);
                    if n != a && n != b {
                        // the line is split at the point: a n and n b in the place of a b
                        edge_set.remove(&ekey(a, b));
                        edges[ei] = [a, n];
                        edge_set.insert(ekey(a, n));
                        let before = edges.len();
                        add_edge(n, b, &mut edges, &mut edge_set);
                        if edges.len() > before {
                            pieces.entry(ei).or_default().push(before);
                        }
                    }
                    add_edge(a_end, n, &mut edges, &mut edge_set);
                }
            }
        }
    }
    // 4. bridges and dangling chains go
    let prune = |edges: &mut Vec<[usize; 2]>| loop {
        let deg = degree(&nodes, edges);
        let keep: Vec<[usize; 2]> = edges.iter().copied().filter(|e| deg[e[0]] > 1 && deg[e[1]] > 1).collect();
        if keep.len() == edges.len() {
            break;
        }
        *edges = keep;
    };
    prune(&mut edges);
    {
        let mut adj: Vec<Vec<(usize, usize)>> = vec![vec![]; nodes.len()];
        for (i, e) in edges.iter().enumerate() {
            adj[e[0]].push((e[1], i));
            adj[e[1]].push((e[0], i));
        }
        let mut tin = vec![usize::MAX; nodes.len()];
        let mut low = vec![0usize; nodes.len()];
        let mut bridge = HashSet::new();
        let mut timer = 0;
        for s in 0..nodes.len() {
            if tin[s] != usize::MAX || adj[s].is_empty() {
                continue;
            }
            let mut stack: Vec<(usize, usize, usize)> = vec![(s, usize::MAX, 0)];
            tin[s] = timer;
            low[s] = timer;
            timer += 1;
            while let Some(&mut (v, pe, ref mut k)) = stack.last_mut() {
                if *k < adj[v].len() {
                    let (w, ei) = adj[v][*k];
                    *k += 1;
                    if ei == pe {
                        continue;
                    }
                    if tin[w] != usize::MAX {
                        low[v] = low[v].min(tin[w]);
                    } else {
                        tin[w] = timer;
                        low[w] = timer;
                        timer += 1;
                        stack.push((w, ei, 0));
                    }
                } else {
                    stack.pop();
                    if let Some(&(u, _, _)) = stack.last() {
                        low[u] = low[u].min(low[v]);
                        if low[v] > tin[u] {
                            bridge.insert(pe);
                        }
                    }
                }
            }
        }
        if !bridge.is_empty() {
            edges = edges.iter().enumerate().filter(|(i, _)| !bridge.contains(i)).map(|(_, e)| *e).collect();
            prune(&mut edges);
        }
    }
    // 7. faces: half-edges in angular order; a face goes on with the edge just clockwise of the way back
    let mut out: Vec<Vec<usize>> = vec![vec![]; nodes.len()];
    let mut he: Vec<(usize, usize)> = vec![];
    for e in &edges {
        he.push((e[0], e[1]));
        he.push((e[1], e[0]));
    }
    for (i, h) in he.iter().enumerate() {
        out[h.0].push(i);
    }
    let ang = |h: (usize, usize)| (nodes[h.1][1] - nodes[h.0][1]).atan2(nodes[h.1][0] - nodes[h.0][0]);
    for list in out.iter_mut() {
        list.sort_by(|x, y| ang(he[*x]).total_cmp(&ang(he[*y])));
    }
    let mut pos = vec![0usize; he.len()];
    for list in &out {
        for (k, h) in list.iter().enumerate() {
            pos[*h] = k;
        }
    }
    let mut comp = vec![usize::MAX; nodes.len()];
    let mut comps = 0;
    for s in 0..nodes.len() {
        if comp[s] != usize::MAX || out[s].is_empty() {
            continue;
        }
        let mut q = vec![s];
        comp[s] = comps;
        while let Some(v) = q.pop() {
            for h in &out[v] {
                let w = he[*h].1;
                if comp[w] == usize::MAX {
                    comp[w] = comps;
                    q.push(w);
                }
            }
        }
        comps += 1;
    }
    let mut seen = vec![false; he.len()];
    let mut faces = vec![];
    for i in 0..he.len() {
        if seen[i] {
            continue;
        }
        let mut cycle = vec![];
        let (mut h, mut guard) = (i, 0);
        while !seen[h] && guard < he.len() + 2 {
            guard += 1;
            seen[h] = true;
            cycle.push(he[h].0);
            let list = &out[he[h].1];
            let k = pos[h ^ 1];
            h = list[(k + list.len() - 1) % list.len()];
        }
        let poly: Vec<P2> = cycle.iter().map(|n| nodes[*n]).collect();
        let area = area2(&poly);
        faces.push(TFace { comp: comp[cycle[0]], cycle, poly, area });
    }
    Topology { nodes, edges, faces, comps }
}

/// The region round p: the smallest bounded face holding it, with the parts inside it as holes.
#[derive(Clone, Debug)]
pub struct Region {
    pub outer: Vec<P2>,
    pub holes: Vec<Vec<P2>>,
}

pub fn region_at(topo: &Topology, p: P2) -> Result<Region, String> {
    let mut holding: Vec<&TFace> = topo.faces.iter().filter(|f| f.area > 0.0 && in_poly(p, &f.poly)).collect();
    holding.sort_by(|a, b| a.area.total_cmp(&b.area));
    let face = *holding.first().ok_or("no closed contour round the fill point (a gap wider than the tolerance stays open)")?;
    let outsides: Vec<&TFace> = topo.faces.iter().filter(|f| f.area < 0.0 && f.comp != face.comp && in_poly(f.poly[0], &face.poly) && !in_poly(p, &f.poly)).collect();
    let holes = outsides
        .iter()
        .filter(|h| !outsides.iter().any(|o| !std::ptr::eq(*o, **h) && o.area.abs() > h.area.abs() && in_poly(h.poly[0], &o.poly)))
        .map(|h| h.poly.clone())
        .collect();
    Ok(Region { outer: face.poly.clone(), holes })
}

// ---------------------------------------------------------------- quads only
fn resample_loop(lp: &[P2], h: f64) -> Vec<P2> {
    let pts: Vec<P2> = lp.iter().enumerate().filter(|(i, q)| d2(**q, lp[(i + 1) % lp.len()]) > 1e-12).map(|(_, q)| *q).collect();
    let n = pts.len();
    if n < 3 {
        return pts;
    }
    let turn = |i: usize| {
        let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let den = u[0].hypot(u[1]) * v[0].hypot(v[1]);
        ((u[0] * v[0] + u[1] * v[1]) / if den == 0.0 { 1.0 } else { den }).clamp(-1.0, 1.0).acos()
    };
    let mut corners: Vec<usize> = (0..n).filter(|&i| turn(i) > 35f64.to_radians()).collect();
    if corners.is_empty() {
        corners = vec![0];
    }
    let mut out = vec![];
    for c in 0..corners.len() {
        let (from, to) = (corners[c], corners[(c + 1) % corners.len()]);
        let mut run = vec![pts[from]];
        let mut i = (from + 1) % n;
        loop {
            run.push(pts[i]);
            if i == to {
                break;
            }
            i = (i + 1) % n;
        }
        let total: f64 = (0..run.len() - 1).map(|i| d2(run[i], run[i + 1])).sum();
        let parts = ((total / h).round() as usize).max(1);
        out.push(run[0]);
        let (mut seg, mut seg_start) = (0usize, 0.0);
        for k in 1..parts {
            let target = total * k as f64 / parts as f64;
            while seg < run.len() - 1 && seg_start + d2(run[seg], run[seg + 1]) < target {
                seg_start += d2(run[seg], run[seg + 1]);
                seg += 1;
            }
            let seg = seg.min(run.len() - 2);
            let sl = d2(run[seg], run[seg + 1]);
            out.push(lerp2(run[seg], run[seg + 1], (target - seg_start) / if sl == 0.0 { 1.0 } else { sl }));
        }
    }
    out
}

/// Bowyer–Watson Delaunay: counter-clockwise triangles of the points.
fn delaunay(p: &[P2]) -> Vec<[usize; 3]> {
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for q in p {
        minx = minx.min(q[0]);
        miny = miny.min(q[1]);
        maxx = maxx.max(q[0]);
        maxy = maxy.max(q[1]);
    }
    let span = { let s = (maxx - minx).max(maxy - miny); if s == 0.0 { 1.0 } else { s } };
    let (mx, my) = ((minx + maxx) / 2.0, (miny + maxy) / 2.0);
    let mut pts = p.to_vec();
    pts.push([mx - 20.0 * span, my - 20.0 * span]);
    pts.push([mx + 20.0 * span, my - 20.0 * span]);
    pts.push([mx, my + 20.0 * span]);
    let n = p.len();
    struct T {
        v: [usize; 3],
        c: (f64, f64, f64),
    }
    let circ = |v: [usize; 3], pts: &[P2]| {
        let (a, b, c) = (pts[v[0]], pts[v[1]], pts[v[2]]);
        let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
        if d.abs() < 1e-300 {
            return (0.0, 0.0, f64::INFINITY);
        }
        let (a2, b2, c2) = (a[0] * a[0] + a[1] * a[1], b[0] * b[0] + b[1] * b[1], c[0] * c[0] + c[1] * c[1]);
        let x = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
        let y = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
        (x, y, (a[0] - x).powi(2) + (a[1] - y).powi(2))
    };
    let mk = |i: usize, j: usize, k: usize, pts: &[P2]| {
        let v = if cross2(pts[i], pts[j], pts[k]) > 0.0 { [i, j, k] } else { [i, k, j] };
        T { v, c: circ(v, pts) }
    };
    let mut tris = vec![mk(n, n + 1, n + 2, &pts)];
    for i in 0..n {
        let q = pts[i];
        let (bad, good): (Vec<T>, Vec<T>) = tris.into_iter().partition(|t| (q[0] - t.c.0).powi(2) + (q[1] - t.c.1).powi(2) < t.c.2 * (1.0 - 1e-12));
        let mut count: HashMap<(usize, usize), usize> = HashMap::new();
        for t in &bad {
            for k in 0..3 {
                *count.entry(ekey(t.v[k], t.v[(k + 1) % 3])).or_default() += 1;
            }
        }
        tris = good;
        for t in &bad {
            for k in 0..3 {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                if count[&ekey(a, b)] == 1 {
                    tris.push(mk(a, b, i, &pts));
                }
            }
        }
    }
    tris.into_iter().filter(|t| t.v.iter().all(|&i| i < n)).map(|t| t.v).collect()
}

/// The quad fill of a region: points, quads (ccw) and the contour's points.
#[derive(Clone, Debug)]
pub struct Fill {
    pub points: Vec<P2>,
    pub quads: Vec<[usize; 4]>,
    pub boundary: HashSet<usize>,
}

pub fn quad_fill(region: &Region, cell: f64) -> Result<Fill, String> {
    let h = cell * 2.0;
    let mut loops: Vec<Vec<P2>> = std::iter::once(&region.outer)
        .chain(region.holes.iter())
        .enumerate()
        .map(|(i, l)| {
            let mut r = resample_loop(l, h);
            if (i == 0) != (area2(&r) > 0.0) {
                r.reverse();
            }
            r
        })
        .collect();
    if loops[0].len() < 3 || area2(&loops[0]).abs() < 1e-12 {
        return Err("the region is too small for the cell size".into());
    }
    let inside = |p: P2, loops: &[Vec<P2>]| in_poly(p, &loops[0]) && !loops[1..].iter().any(|l| in_poly(p, l));
    let bound_dist = |p: P2, loops: &[Vec<P2>]| loops.iter().map(|l| seg_dist(p, l)).fold(f64::INFINITY, f64::min);
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for q in &loops[0] {
        minx = minx.min(q[0]);
        miny = miny.min(q[1]);
        maxx = maxx.max(q[0]);
        maxy = maxy.max(q[1]);
    }
    let mut inner: Vec<P2> = vec![];
    let dy = h * 3f64.sqrt() / 2.0;
    let mut row = 0;
    let mut y = miny + dy / 2.0;
    while y < maxy {
        let mut x = minx + if row % 2 == 1 { h / 2.0 } else { 0.0 };
        while x < maxx {
            let p = [x, y];
            if inside(p, &loops) && bound_dist(p, &loops) > h * 0.55 {
                inner.push(p);
            }
            x += h;
        }
        y += dy;
        row += 1;
        if inner.len() > 60000 {
            return Err("too many cells: raise the cell size".into());
        }
    }
    // the contour kept in the triangulation: a missing contour edge gets its middle point, again (refinement)
    let mut tris: Vec<[usize; 3]> = vec![];
    let mut pp: Vec<P2> = vec![];
    let mut loop_idx: Vec<Vec<usize>> = vec![];
    for round in 0..10 {
        pp = vec![];
        loop_idx = loops.iter().map(|l| l.iter().map(|q| { pp.push(*q); pp.len() - 1 }).collect()).collect();
        pp.extend_from_slice(&inner);
        tris = delaunay(&pp);
        let mut have: HashSet<(usize, usize)> = HashSet::new();
        for t in &tris {
            for k in 0..3 {
                have.insert(ekey(t[k], t[(k + 1) % 3]));
            }
        }
        let mut missing = 0;
        loops = loops
            .iter()
            .enumerate()
            .map(|(li, l)| {
                let ids = &loop_idx[li];
                let mut next = vec![];
                for (k, q) in l.iter().enumerate() {
                    next.push(*q);
                    if !have.contains(&ekey(ids[k], ids[(k + 1) % ids.len()])) {
                        missing += 1;
                        next.push(lerp2(*q, l[(k + 1) % l.len()], 0.5));
                    }
                }
                next
            })
            .collect();
        if missing == 0 {
            break;
        }
        inner.retain(|q| bound_dist(*q, &loops) >= h * 0.35);
        if round == 9 {
            return Err("the contour could not be kept in the triangulation (too thin a part for this cell size)".into());
        }
    }
    let boundary: HashSet<usize> = loop_idx.iter().flatten().copied().collect();
    let mut on_loop: HashSet<(usize, usize)> = HashSet::new();
    for ids in &loop_idx {
        for k in 0..ids.len() {
            on_loop.insert(ekey(ids[k], ids[(k + 1) % ids.len()]));
        }
    }
    let tris: Vec<[usize; 3]> = tris
        .into_iter()
        .filter(|t| {
            let c = [(pp[t[0]][0] + pp[t[1]][0] + pp[t[2]][0]) / 3.0, (pp[t[0]][1] + pp[t[1]][1] + pp[t[2]][1]) / 3.0];
            inside(c, &loops) && cross2(pp[t[0]], pp[t[1]], pp[t[2]]).abs() > 1e-14
        })
        .collect();
    if tris.is_empty() {
        return Err("nothing to fill".into());
    }
    // pair triangles into good convex quads (best first)
    let mut by_edge: HashMap<(usize, usize), Vec<(usize, usize)>> = HashMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for k in 0..3 {
            by_edge.entry(ekey(t[k], t[(k + 1) % 3])).or_default().push((ti, k));
        }
    }
    let quality = |q: [usize; 4]| {
        let mut worst: f64 = 0.0;
        for k in 0..4 {
            let (a, b, c) = (pp[q[(k + 3) % 4]], pp[q[k]], pp[q[(k + 1) % 4]]);
            if cross2(a, b, c) <= 0.0 {
                return f64::INFINITY;
            }
            let (u, v) = ([a[0] - b[0], a[1] - b[1]], [c[0] - b[0], c[1] - b[1]]);
            let den = u[0].hypot(u[1]) * v[0].hypot(v[1]);
            let ang = ((u[0] * v[0] + u[1] * v[1]) / if den == 0.0 { 1.0 } else { den }).clamp(-1.0, 1.0).acos();
            worst = worst.max((ang - std::f64::consts::FRAC_PI_2).abs());
        }
        worst
    };
    let mut cand = vec![];
    let mut keys: Vec<&(usize, usize)> = by_edge.keys().collect();
    keys.sort(); // (the same order every time)
    for key in keys {
        let list = &by_edge[key];
        if list.len() != 2 || on_loop.contains(key) {
            continue;
        }
        let ((t1, k1), (t2, k2)) = (list[0], list[1]);
        let (a, b, c) = (tris[t1][k1], tris[t1][(k1 + 1) % 3], tris[t1][(k1 + 2) % 3]);
        let d = tris[t2][(k2 + 2) % 3];
        let q = [a, d, b, c];
        let qq = quality(q);
        if qq < 60f64.to_radians() {
            cand.push((qq, t1, t2, q));
        }
    }
    cand.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut used = vec![false; tris.len()];
    let mut polys: Vec<Vec<usize>> = vec![];
    for (_, t1, t2, q) in cand {
        if used[t1] || used[t2] {
            continue;
        }
        used[t1] = true;
        used[t2] = true;
        polys.push(q.to_vec());
    }
    for (i, t) in tris.iter().enumerate() {
        if !used[i] {
            polys.push(t.to_vec());
        }
    }
    // one subdivision → quads only
    let mut pts = pp.clone();
    let mut fixed = boundary.clone();
    let mut mid: HashMap<(usize, usize), usize> = HashMap::new();
    let mut quads: Vec<[usize; 4]> = vec![];
    for f in &polys {
        let mut c = [0.0, 0.0];
        for &i in f {
            c[0] += pts[i][0] / f.len() as f64;
            c[1] += pts[i][1] / f.len() as f64;
        }
        pts.push(c);
        let ci = pts.len() - 1;
        let mut mid_of = |a: usize, b: usize, pts: &mut Vec<P2>| -> usize {
            let key = ekey(a, b);
            if let Some(&m) = mid.get(&key) {
                return m;
            }
            pts.push(lerp2(pts[a], pts[b], 0.5));
            let i = pts.len() - 1;
            mid.insert(key, i);
            if on_loop.contains(&key) {
                fixed.insert(i);
            }
            i
        };
        for k in 0..f.len() {
            let (prev, v, next) = (f[(k + f.len() - 1) % f.len()], f[k], f[(k + 1) % f.len()]);
            let m1 = mid_of(v, next, &mut pts);
            let m0 = mid_of(prev, v, &mut pts);
            quads.push([v, m1, ci, m0]);
        }
    }
    // relax the inside (a move that would fold a quad is not made)
    let mut nbr: Vec<Vec<usize>> = vec![vec![]; pts.len()];
    let mut face_of: Vec<Vec<usize>> = vec![vec![]; pts.len()];
    for (qi, q) in quads.iter().enumerate() {
        for k in 0..4 {
            for w in [q[(k + 1) % 4], q[(k + 3) % 4]] {
                if !nbr[q[k]].contains(&w) {
                    nbr[q[k]].push(w);
                }
            }
            face_of[q[k]].push(qi);
        }
    }
    let ok_face = |q: &[usize; 4], pts: &[P2]| (0..4).all(|k| cross2(pts[q[(k + 3) % 4]], pts[q[k]], pts[q[(k + 1) % 4]]) > 0.0);
    for _ in 0..6 {
        for v in 0..pts.len() {
            if fixed.contains(&v) || nbr[v].is_empty() {
                continue;
            }
            let was = pts[v];
            let mut s = [0.0, 0.0];
            for &w in &nbr[v] {
                s[0] += pts[w][0];
                s[1] += pts[w][1];
            }
            pts[v] = [s[0] / nbr[v].len() as f64, s[1] / nbr[v].len() as f64];
            if !face_of[v].iter().all(|&qi| ok_face(&quads[qi], &pts)) {
                pts[v] = was;
            }
        }
    }
    // compact
    let mut used_p: HashMap<usize, usize> = HashMap::new();
    let mut out_pts = vec![];
    let out_quads: Vec<[usize; 4]> = quads
        .iter()
        .map(|q| {
            q.map(|v| {
                *used_p.entry(v).or_insert_with(|| {
                    out_pts.push(pts[v]);
                    out_pts.len() - 1
                })
            })
        })
        .collect();
    let out_boundary = fixed.iter().filter_map(|v| used_p.get(v).copied()).collect();
    Ok(Fill { points: out_pts, quads: out_quads, boundary: out_boundary })
}

// ---------------------------------------------------------------- the check (Test K)
#[derive(Clone, Debug, Default)]
pub struct Check {
    pub ok: bool,
    pub faces: usize,
    pub problems: Vec<String>,
    pub loops: usize,
    pub open_edges: usize,
}

pub fn check_quads(mesh: &Mesh, normal_at: Option<&dyn Fn(V3) -> V3>) -> Check {
    let mut problems = vec![];
    let p = &mesh.positions;
    let mut seen_p: HashMap<[i64; 3], usize> = HashMap::new();
    for (i, q) in p.iter().enumerate() {
        let k = q.map(|x| (x * 1e9).round() as i64);
        if let Some(j) = seen_p.get(&k) {
            problems.push(format!("point {i} doubles point {j}"));
        } else {
            seen_p.insert(k, i);
        }
    }
    let mut edges: HashMap<(u32, u32), Vec<i8>> = HashMap::new();
    let mut face_keys: HashSet<Vec<u32>> = HashSet::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        let v = &f.v;
        if v.len() != 4 {
            problems.push(format!("face {fi} has {} corners", v.len()));
            continue;
        }
        let mut s = v.clone();
        s.sort();
        s.dedup();
        if s.len() != 4 {
            problems.push(format!("face {fi} repeats a corner"));
            continue;
        }
        if !face_keys.insert(s) {
            problems.push(format!("face {fi} doubles another"));
        }
        let [a, b, c, d] = [0, 1, 2, 3].map(|k| p[v[k] as usize]);
        let n = add(cross(sub(b, a), sub(c, a)), cross(sub(c, a), sub(d, a)));
        let area = len(n) / 2.0;
        if !(area > 0.0) {
            problems.push(format!("face {fi} is degenerate (area {area})"));
        }
        if let Some(na) = normal_at {
            if area > 0.0 && dot(n, na(mul(add(add(a, b), add(c, d)), 0.25))) <= 0.0 {
                problems.push(format!("face {fi} faces inwards"));
            }
        }
        for k in 0..4 {
            let (x, y) = (v[k], v[(k + 1) % 4]);
            edges.entry(if x < y { (x, y) } else { (y, x) }).or_default().push(if x < y { 1 } else { -1 });
        }
    }
    let mut open = 0;
    let mut next_of: HashMap<u32, u32> = HashMap::new();
    for (k, uses) in &edges {
        if uses.len() > 2 {
            problems.push(format!("edge {},{} has {} faces", k.0, k.1, uses.len()));
        } else if uses.len() == 2 && uses[0] == uses[1] {
            problems.push(format!("edge {},{}: faces turned against each other", k.0, k.1));
        } else if uses.len() == 1 {
            open += 1;
            let (a, b) = if uses[0] == 1 { (k.0, k.1) } else { (k.1, k.0) };
            next_of.insert(a, b);
        }
    }
    let mut loops = 0;
    let mut done = HashSet::new();
    let mut starts: Vec<u32> = next_of.keys().copied().collect();
    starts.sort();
    for s in starts {
        if done.contains(&s) {
            continue;
        }
        let mut v = s;
        let mut guard = 0;
        while !done.contains(&v) && guard < 10_000_000 {
            guard += 1;
            done.insert(v);
            match next_of.get(&v) {
                Some(n) => v = *n,
                None => break,
            }
        }
        loops += 1;
    }
    problems.truncate(20);
    Check { ok: problems.is_empty(), faces: mesh.faces.len(), problems, loops, open_edges: open }
}

// ---------------------------------------------------------------- extrusion
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExtrudeMode {
    Normal,
    Radial,
    Directional,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extrude {
    pub mode: ExtrudeMode,
    pub distance: f64,
    pub direction: Option<V3>,
    pub center: Option<V3>,
}

/// A quad patch made a closed solid: the top keeps the faces, the bottom has them turned, walls along the contour.
pub fn extrude_patch(mesh: &Mesh, mode: ExtrudeMode, distance: f64, direction: V3, center: V3) -> Mesh {
    let p = &mesh.positions;
    let mut vn = vec![[0.0; 3]; p.len()];
    for f in &mesh.faces {
        let [a, b, c, d] = [0, 1, 2, 3].map(|k| p[f.v[k] as usize]);
        let n = add(cross(sub(b, a), sub(c, a)), cross(sub(c, a), sub(d, a)));
        for &i in &f.v {
            vn[i as usize] = add(vn[i as usize], n);
        }
    }
    let off: Vec<V3> = p
        .iter()
        .enumerate()
        .map(|(i, q)| match mode {
            ExtrudeMode::Directional => mul(nrm(direction), distance),
            ExtrudeMode::Radial => mul(nrm(sub(*q, center)), distance),
            ExtrudeMode::Normal => mul(nrm(vn[i]), distance),
        })
        .collect();
    let n0 = p.len() as u32;
    let mut positions = p.clone();
    positions.extend(p.iter().zip(&off).map(|(q, o)| add(*q, *o)));
    let up = distance >= 0.0;
    let with = |f: &Face, v: Vec<u32>| Face { v, ..f.clone() };
    let mut faces = vec![];
    for f in &mesh.faces {
        let top: Vec<u32> = f.v.iter().map(|i| i + n0).collect();
        let mut rtop = top.clone();
        rtop.reverse();
        let mut rbot = f.v.clone();
        rbot.reverse();
        faces.push(with(f, if up { top } else { rtop }));
        faces.push(with(f, if up { rbot } else { f.v.clone() }));
    }
    let mut uses: HashMap<(u32, u32), Vec<(u32, u32, usize)>> = HashMap::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        for k in 0..4 {
            let (a, b) = (f.v[k], f.v[(k + 1) % 4]);
            uses.entry(if a < b { (a, b) } else { (b, a) }).or_default().push((a, b, fi));
        }
    }
    let mut keys: Vec<&(u32, u32)> = uses.keys().collect();
    keys.sort();
    for k in keys {
        let list = &uses[k];
        if list.len() != 1 {
            continue;
        }
        let (a, b, fi) = list[0];
        let mut wall = vec![a, b, b + n0, a + n0];
        if !up {
            wall.reverse();
        }
        faces.push(with(&mesh.faces[fi], wall));
    }
    Mesh { positions, faces, ..Default::default() }
}

// ---------------------------------------------------------------- the whole way
#[derive(Debug)]
pub struct Filled {
    pub mesh: Mesh,
    pub quads: usize,
    pub check: Check,
    pub holes: usize,
    pub misses: usize,
}

/// Fill the region round `at` bounded by the strokes (3D points on the carrier). `lift`: how far the patch floats over the
/// carrier (default cell / 50); `mat`: the faces' material.
#[allow(clippy::too_many_arguments)]
pub fn vv_fill(surface: Surface, strokes: &[Vec<V3>], at: V3, tolerance: f64, gap: Option<f64>, cell: f64, lift: Option<f64>, extrude: Option<Extrude>, mat: Option<String>) -> Result<Filled, String> {
    if strokes.is_empty() {
        return Err("no strokes".into());
    }
    if !(tolerance > 0.0) {
        return Err("tolerance must be > 0".into());
    }
    if !(cell > 0.0) {
        return Err("cell must be > 0".into());
    }
    let all3: Vec<V3> = strokes.iter().flatten().copied().collect();
    let chart = match surface {
        Surface::Plane { point, normal } => Chart::plane(point, normal),
        Surface::Sphere { center, radius } => Chart::sphere(center, radius, sub(at, center), 110.0),
        Surface::Mesh { raycast, toward } => {
            let span = all3.iter().map(|p| len(sub(*p, at))).fold(tolerance, f64::max);
            let mut pts = all3.clone();
            pts.push(at);
            Chart::mesh(&pts, raycast, toward, span)
        }
    };
    let mut lines: Vec<Vec<P2>> = vec![];
    for s in strokes {
        let mut run = vec![];
        for p in s {
            match chart.to2(*p) {
                Some(q) => run.push(q),
                None if !run.is_empty() => lines.push(std::mem::take(&mut run)),
                None => {}
            }
        }
        if run.len() > 1 {
            lines.push(run);
        }
    }
    let splines: Vec<Vec<P2>> = lines.iter().map(|l| stroke_line(l, tolerance)).filter(|l| l.len() > 1).collect();
    let topo = topology(&splines, tolerance, gap.unwrap_or(tolerance * 2.0));
    let p2 = chart.to2(at).ok_or("the fill point is off the carrier")?;
    let region = region_at(&topo, p2)?;
    let fill = quad_fill(&region, cell)?;
    let up = lift.unwrap_or(cell / 50.0);
    let positions: Vec<V3> = fill
        .points
        .iter()
        .map(|q| {
            let p = chart.to3(*q);
            if up != 0.0 { add(p, mul(chart.normal(p), up)) } else { p }
        })
        .collect();
    let mut mesh = Mesh { positions, faces: fill.quads.iter().map(|q| Face { v: q.map(|i| i as u32).to_vec(), mat: mat.clone(), ..Default::default() }).collect(), ..Default::default() };
    let normal_at = |p: V3| chart.normal(p);
    let mut check = check_quads(&mesh, Some(&normal_at));
    if let Some(e) = extrude.filter(|e| e.distance != 0.0) {
        let center = e.center.or(chart.center()).unwrap_or(at);
        let direction = e.direction.unwrap_or(chart.n());
        mesh = extrude_patch(&mesh, e.mode, e.distance, direction, center);
        let patch_ok = check.ok;
        check = check_quads(&mesh, None);
        check.ok &= patch_ok;
    }
    Ok(Filled { quads: mesh.faces.len(), check, holes: region.holes.len(), misses: chart.misses(), mesh })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: V3, b: V3, n: usize) -> Vec<V3> {
        (0..=n).map(|k| crate::math::lerp(a, b, k as f64 / n as f64)).collect()
    }
    fn plane() -> Surface {
        Surface::Plane { point: [0.0; 3], normal: [0.0, 1.0, 0.0] }
    }

    #[test]
    fn a_almost_a_square_fills_with_quads() {
        // four lines that do not quite meet (gaps below the tolerance)
        let s = vec![line([0.0, 0.0, 0.0], [0.98, 0.0, 0.0], 10), line([1.0, 0.0, 0.02], [1.0, 0.0, 0.99], 10), line([0.99, 0.0, 1.0], [0.01, 0.0, 1.0], 10), line([0.0, 0.0, 0.98], [0.0, 0.0, 0.03], 10)];
        let f = vv_fill(plane(), &s, [0.5, 0.0, 0.5], 0.05, None, 0.1, Some(0.0), None, None).unwrap();
        assert!(f.check.ok, "{:?}", f.check.problems);
        assert!(f.quads > 40 && f.mesh.faces.iter().all(|f| f.v.len() == 4));
        assert_eq!(f.check.loops, 1);
        // facing up (the plane's normal)
        let n = &f.mesh.faces[0];
        let p = |k: usize| f.mesh.positions[n.v[k] as usize];
        assert!(cross(sub(p(1), p(0)), sub(p(2), p(0)))[1] > 0.0);
    }

    #[test]
    fn b_overshoots_and_c_crossings_inside() {
        // a # : the middle square of four long lines crossing
        let s = vec![line([-0.5, 0.0, 0.0], [1.5, 0.0, 0.0], 20), line([-0.5, 0.0, 1.0], [1.5, 0.0, 1.0], 20), line([0.0, 0.0, -0.5], [0.0, 0.0, 1.5], 20), line([1.0, 0.0, -0.5], [1.0, 0.0, 1.5], 20)];
        let f = vv_fill(plane(), &s, [0.5, 0.0, 0.5], 0.05, None, 0.1, Some(0.0), None, None).unwrap();
        assert!(f.check.ok);
        let b = f.mesh.bounds();
        assert!((b.min[0] - 0.0).abs() < 0.03 && (b.max[0] - 1.0).abs() < 0.03, "{b:?}");
    }

    #[test]
    fn d_an_island_is_a_hole_and_l_an_open_contour_is_not_filled() {
        let sq = |a: f64, b: f64| vec![line([a, 0.0, a], [b, 0.0, a], 12), line([b, 0.0, a], [b, 0.0, b], 12), line([b, 0.0, b], [a, 0.0, b], 12), line([a, 0.0, b], [a, 0.0, a], 12)];
        let mut s = sq(0.0, 2.0);
        s.extend(sq(0.7, 1.3));
        let f = vv_fill(plane(), &s, [0.3, 0.0, 0.3], 0.05, None, 0.1, Some(0.0), None, None).unwrap();
        assert_eq!((f.holes, f.check.loops), (1, 2));
        let inner = vv_fill(plane(), &s, [1.0, 0.0, 1.0], 0.05, None, 0.1, Some(0.0), None, None).unwrap();
        assert_eq!(inner.holes, 0);
        // L: a gap of 0.3 with a tolerance of 0.05: no fill
        let open = vec![line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 10), line([1.0, 0.0, 0.0], [1.0, 0.0, 1.0], 10), line([1.0, 0.0, 1.0], [0.0, 0.0, 1.0], 10), line([0.0, 0.0, 1.0], [0.0, 0.0, 0.3], 10)];
        assert!(vv_fill(plane(), &open, [0.5, 0.0, 0.5], 0.05, None, 0.1, Some(0.0), None, None).unwrap_err().contains("no closed contour"));
    }

    #[test]
    fn e_g_on_a_sphere_round_the_pole_and_h_radially_extruded() {
        // a ring round the north pole of a unit sphere, in four strokes
        let ring = |a0: f64, a1: f64| -> Vec<V3> {
            (0..=20).map(|k| {
                let a: f64 = a0 + (a1 - a0) * k as f64 / 20.0;
                let t: f64 = 0.5;
                [t.sin() * a.cos(), t.cos(), t.sin() * a.sin()]
            }).collect()
        };
        let q = std::f64::consts::FRAC_PI_2;
        let s = vec![ring(0.0, q * 0.98), ring(q, 2.0 * q * 0.99), ring(2.0 * q, 3.0 * q), ring(3.0 * q * 1.003, 4.0 * q)];
        let f = vv_fill(Surface::Sphere { center: [0.0; 3], radius: 1.0 }, &s, [0.0, 1.0, 0.0], 0.04, None, 0.06, None, None, None).unwrap();
        assert!(f.check.ok, "{:?}", f.check.problems);
        for p in &f.mesh.positions {
            assert!((len(*p) - 1.0).abs() < 0.01, "on the sphere: {p:?}");
        }
        let e = Extrude { mode: ExtrudeMode::Radial, distance: 0.2, direction: None, center: None };
        let solid = vv_fill(Surface::Sphere { center: [0.0; 3], radius: 1.0 }, &s, [0.0, 1.0, 0.0], 0.04, None, 0.06, None, Some(e), None).unwrap();
        assert!(solid.check.ok && solid.check.open_edges == 0, "closed: {:?}", solid.check);
    }

    #[test]
    fn i_the_density_of_the_samples_does_not_matter() {
        let sq = |n: usize| vec![line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], n), line([1.0, 0.0, 0.0], [1.0, 0.0, 1.0], n), line([1.0, 0.0, 1.0], [0.0, 0.0, 1.0], n), line([0.0, 0.0, 1.0], [0.0, 0.0, 0.0], n)];
        let a = vv_fill(plane(), &sq(3), [0.5, 0.0, 0.5], 0.05, None, 0.1, Some(0.0), None, None).unwrap();
        let b = vv_fill(plane(), &sq(300), [0.5, 0.0, 0.5], 0.05, None, 0.1, Some(0.0), None, None).unwrap();
        assert_eq!(a.quads, b.quads);
    }

    #[test]
    fn a_mesh_carrier_and_a_fitted_sphere() {
        // a bumpy terrain as the carrier: the fill lies on it
        let n = 20;
        let mut m = Mesh::default();
        for j in 0..=n {
            for i in 0..=n {
                let (x, z) = (i as f64 / n as f64 * 2.0 - 1.0, j as f64 / n as f64 * 2.0 - 1.0);
                m.positions.push([x, 0.1 * (x * 3.0).sin() * (z * 2.0).cos(), z]);
            }
        }
        for j in 0..n {
            for i in 0..n {
                let a = (j * (n + 1) + i) as u32;
                m.faces.push(Face { v: vec![a, a + (n as u32) + 1, a + (n as u32) + 2, a + 1], ..Default::default() });
            }
        }
        let rc = mesh_raycast(&m);
        let h = |x: f64, z: f64| [x, rc([x, 5.0, z], [0.0, -1.0, 0.0]).unwrap().point[1], z];
        let s: Vec<Vec<V3>> = [((-0.5, -0.5), (0.5, -0.5)), ((0.5, -0.5), (0.5, 0.5)), ((0.5, 0.5), (-0.5, 0.5)), ((-0.5, 0.5), (-0.5, -0.5))]
            .iter()
            .map(|((x0, z0), (x1, z1))| (0..=10).map(|k| { let t = k as f64 / 10.0; h(x0 + (x1 - x0) * t, z0 + (z1 - z0) * t) }).collect())
            .collect();
        let f = vv_fill(Surface::Mesh { raycast: mesh_raycast(&m), toward: Some([0.0, 1.0, 0.0]) }, &s, h(0.0, 0.0), 0.04, None, 0.08, Some(0.0), None, None).unwrap();
        assert!(f.check.ok && f.misses == 0, "{:?}", f.check.problems);
        for p in &f.mesh.positions {
            let g = h(p[0], p[2])[1];
            assert!((p[1] - g).abs() < 1e-6, "on the terrain");
        }
        // a sphere's points fit it
        let pts: Vec<V3> = (0..50).map(|k| { let a = k as f64 * 0.7; let b = k as f64 * 0.31; [2.0 + 3.0 * a.cos() * b.sin(), -1.0 + 3.0 * a.sin() * b.sin(), 3.0 * b.cos()] }).collect();
        let (c, r, rms) = fit_sphere(&pts).unwrap();
        assert!(len(sub(c, [2.0, -1.0, 0.0])) < 1e-9 && (r - 3.0).abs() < 1e-9 && rms < 1e-9);
    }
}

#[cfg(test)]
mod same_as_spider_paint {
    use super::*;
    #[test]
    fn the_counts_of_the_js() {
        let line = |a: V3, b: V3, n: usize| -> Vec<V3> { (0..=n).map(|k| crate::math::lerp(a, b, k as f64 / n as f64)).collect() };
        let p = || Surface::Plane { point: [0.0; 3], normal: [0.0, 1.0, 0.0] };
        let sq = vec![line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 3), line([1.0, 0.0, 0.0], [1.0, 0.0, 1.0], 3), line([1.0, 0.0, 1.0], [0.0, 0.0, 1.0], 3), line([0.0, 0.0, 1.0], [0.0, 0.0, 0.0], 3)];
        let a = vec![line([0.0, 0.0, 0.0], [0.98, 0.0, 0.0], 10), line([1.0, 0.0, 0.02], [1.0, 0.0, 0.99], 10), line([0.99, 0.0, 1.0], [0.01, 0.0, 1.0], 10), line([0.0, 0.0, 0.98], [0.0, 0.0, 0.03], 10)];
        let q = |s: &[Vec<V3>]| vv_fill(p(), s, [0.5, 0.0, 0.5], 0.05, None, 0.1, Some(0.0), None, None).unwrap().quads;
        assert_eq!((q(&sq), q(&a)), (98, 104)); // (tests/vv.mjs in Spider Paint gives the same)
    }
    /// tests/vv.mjs, Test M: what is closed to the eye fills at every size, with straight lines too (768 cells there and here)
    #[test]
    fn m_what_is_closed_to_the_eye_fills_at_every_size() {
        const TOL: f64 = 14.0;
        let pi = std::f64::consts::PI;
        let seg = |a: P2, b: P2| -> Vec<P2> {
            let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 8.0).round().max(1.0) as usize;
            (0..=n).map(|k| [a[0] + (b[0] - a[0]) * k as f64 / n as f64, a[1] + (b[1] - a[1]) * k as f64 / n as f64]).collect()
        };
        let ring = |s: f64, n: usize, sweep: f64| -> Vec<P2> { (0..n).map(|k| [s / 2.0 + s / 2.0 * (k as f64 / (n - 1) as f64 * sweep).cos(), s / 2.0 + s / 2.0 * (k as f64 / (n - 1) as f64 * sweep).sin()]).collect() };
        let disc = |s: f64| pi * (s / 2.0) * (s / 2.0);
        type Shape = (Vec<Vec<P2>>, Vec<(P2, Option<f64>)>);
        let shape = |name: &str, s: f64| -> Shape {
            match name {
                "hash" => {
                    let o = s * 0.4;
                    (vec![seg([-o, 0.0], [s + o, 0.0]), seg([-o, s], [s + o, s]), seg([0.0, -o], [0.0, s + o]), seg([s, -o], [s, s + o])], vec![([s / 2.0, s / 2.0], Some(s * s))])
                }
                "gapSquare" => {
                    let g = 6.0;
                    (vec![seg([g, 0.0], [s - g, 0.0]), seg([s, g], [s, s - g]), seg([s - g, s], [g, s]), seg([0.0, s - g], [0.0, g])], vec![([s / 2.0, s / 2.0], Some(s * s))])
                }
                "grid" => {
                    let o = s * 0.3;
                    let (mut st, mut cells) = (vec![], vec![]);
                    for k in 0..4 {
                        let k = k as f64;
                        st.push(seg([-o, k * s], [3.0 * s + o, k * s]));
                        st.push(seg([k * s, -o], [k * s, 3.0 * s + o]));
                    }
                    for i in 0..3 {
                        for j in 0..3 {
                            cells.push(([(i as f64 + 0.5) * s, (j as f64 + 0.5) * s], Some(s * s)));
                        }
                    }
                    (st, cells)
                }
                "quad" => (vec![seg([-0.2 * s, 0.05 * s], [1.1 * s, -0.1 * s]), seg([s, -0.3 * s], [0.9 * s, s]), seg([0.9 * s + 5.0, s + 3.0], [0.02 * s, 0.9 * s]), seg([0.0, s * 1.15], [0.05 * s, -0.1 * s])], vec![([0.5 * s, 0.45 * s], None)]),
                "circle" => (vec![ring(s, (s.round() as usize).max(70), pi * 2.15)], vec![([s / 2.0, s / 2.0], Some(disc(s)))]),
                "openCircle" => (vec![ring(s, (s.round() as usize).max(64), pi * 2.0 - 16.0 / s)], vec![([s / 2.0, s / 2.0], Some(disc(s)))]),
                _ => (vec![ring(s, (s.round() as usize).max(70), pi * 2.15), seg([-s * 0.2, s / 2.0], [s * 1.2, s / 2.0])], vec![([s / 2.0, s * 0.25], Some(disc(s) / 2.0)), ([s / 2.0, s * 0.75], Some(disc(s) / 2.0))]),
            }
        };
        let mut seed: u32 = 7;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f64 / 4294967296.0
        };
        let mut done = 0;
        let mut tap_all = |name: &str, s: f64, turn: f64, shift: P2, shake: f64, rnd: &mut dyn FnMut() -> f64| {
            let (c, si) = (turn.cos(), turn.sin());
            let t = |q: P2| [shift[0] + q[0] * c - q[1] * si, shift[1] + q[0] * si + q[1] * c];
            let (strokes, cells) = shape(name, s);
            let lines: Vec<Vec<P2>> = strokes
                .iter()
                .map(|l| {
                    (0..l.len())
                        .map(|i| {
                            let q = l[i];
                            if i == 0 || i == l.len() - 1 {
                                t(q)
                            } else {
                                let dx = (rnd() - 0.5) * shake;
                                let dy = (rnd() - 0.5) * shake;
                                t([q[0] + dx, q[1] + dy])
                            }
                        })
                        .collect()
                })
                .collect();
            let splines: Vec<Vec<P2>> = lines.iter().map(|l| stroke_line(l, TOL)).filter(|l| l.len() > 1).collect();
            let topo = topology(&splines, TOL, TOL * 2.0);
            for (at, want) in cells {
                let r = region_at(&topo, t(at)).unwrap_or_else(|e| panic!("M {name} at {s:.0} px: the cell is not found ({e})"));
                let a = area2(&r.outer).abs() - r.holes.iter().map(|h| area2(h).abs()).sum::<f64>();
                let ok = match want {
                    None => a > 0.5 * s * s && a < 1.3 * s * s,
                    Some(w) => (a - w).abs() / w < 0.3,
                };
                assert!(ok, "M {name} at {s:.0} px: the fill is {:.0} % of the cell", a / want.unwrap_or(s * s) * 100.0);
                done += 1;
            }
        };
        for name in ["hash", "gapSquare", "grid", "quad", "circle", "openCircle", "cutCircle"] {
            for s in [20.0, 30.0, 45.0, 70.0, 110.0, 180.0, 300.0, 600.0] {
                tap_all(name, s, 0.0, [0.0, 0.0], 0.0, &mut rnd);
            }
            for _ in 0..40 {
                let s = 18.0 + rnd() * rnd() * 500.0;
                let turn = rnd() * pi * 2.0;
                let sx = rnd() * 900.0 - 450.0;
                let sy = rnd() * 900.0 - 450.0;
                tap_all(name, s, turn, [sx, sy], 1.2, &mut rnd);
            }
        }
        assert_eq!(done, 768);
        // the next piece of a straight line is parallel to it up to rounding: that is no crossing
        let one = topology(&[stroke_line(&seg([0.0, 51.75], [2.25, -4.5]), TOL)], TOL, TOL * 2.0);
        assert_eq!(one.faces.iter().filter(|f| f.area > 0.0).count(), 0, "one straight line bounds nothing");
        // and what is open stays open: a gap wider than the bridge (2 tolerances), a U
        let open = |strokes: &[Vec<P2>], at: P2| region_at(&topology(&strokes.iter().map(|l| stroke_line(l, TOL)).collect::<Vec<_>>(), TOL, TOL * 2.0), at).is_err();
        assert!(open(&[seg([0.0, 0.0], [200.0, 0.0]), seg([200.0, 0.0], [200.0, 200.0]), seg([200.0, 200.0], [0.0, 200.0]), seg([0.0, 200.0], [0.0, 40.0])], [100.0, 100.0]), "a 40 px gap stays open");
        assert!(open(&[seg([0.0, 0.0], [0.0, 200.0]), seg([0.0, 200.0], [200.0, 200.0]), seg([200.0, 200.0], [200.0, 0.0])], [100.0, 100.0]), "a U stays open");
    }
}
