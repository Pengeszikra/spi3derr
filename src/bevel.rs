// Bevel (Ctrl+B in the edit mode): each selected line of a closed surface becomes a rounded (or, with one segment, flat)
// strip, like Blender's Ctrl+B. The port of Spider Paint's engine bevel.js, with its fixes for concave corners, flat lines
// and points where convex and concave lines meet. The line's two faces are cut back by `width` (measured across each
// face) and a strip of `segments` rows joins the cuts; where several bevelled lines meet, a patch fills the corner.
// Faces stay CCW from outside.
use crate::math::*;
use crate::mesh::{Face, Mesh};
use std::collections::{HashMap, HashSet};

pub struct Beveled {
    pub mesh: Mesh,
    /// the width used (it is limited so the cuts never cross)
    pub width: f64,
    /// how many lines were bevelled
    pub lines: usize,
}

fn newell(pts: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for k in 0..pts.len() {
        let a = pts[k];
        let b = pts[(k + 1) % pts.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// A ring that goes out along a path and comes back the same way (x y x) has a spike: the spike is cut off.
fn despike(ring: &[u32]) -> Vec<u32> {
    let mut r = ring.to_vec();
    let mut again = true;
    while again && r.len() > 2 {
        again = false;
        let n = r.len();
        for i in 0..n {
            if r[(i + n - 1) % n] == r[(i + 1) % n] {
                r.remove(i);
                let j = i % r.len();
                r.remove(j);
                again = true;
                break;
            }
        }
    }
    let n = r.len();
    (0..n).filter(|&i| r[i] != r[(i + 1) % n]).map(|i| r[i]).collect()
}

fn dedup_ring(v: &[u32]) -> Vec<u32> {
    let n = v.len();
    (0..n).filter(|&i| v[i] != v[(i + 1) % n]).map(|i| v[i]).collect()
}

fn style(f: &Face) -> Face {
    Face { v: vec![], mat: f.mat.clone(), color: f.color.clone(), extra: vec![] }
}

pub fn bevel(mesh: &Mesh, lines: &[(u32, u32)], width: f64, segments: usize) -> Result<Beveled, String> {
    if !(width > 0.0) {
        return Err("the bevel width must be positive".into());
    }
    if segments < 1 {
        return Err("the bevel needs 1 or more segments".into());
    }
    let p0 = &mesh.positions;
    let ff = &mesh.faces;
    let mut half: HashMap<(u32, u32), usize> = HashMap::new();
    for (fi, f) in ff.iter().enumerate() {
        for k in 0..f.v.len() {
            half.insert((f.v[k], f.v[(k + 1) % f.v.len()]), fi);
        }
    }
    let key = |a: u32, b: u32| if a < b { (a, b) } else { (b, a) };
    let mut beveled: Vec<(u32, u32)> = vec![];
    let mut bset: HashSet<(u32, u32)> = HashSet::new();
    for &(a, b) in lines {
        if half.contains_key(&(a, b)) && half.contains_key(&(b, a)) && bset.insert(key(a, b)) {
            beveled.push(key(a, b));
        }
    }
    if beveled.is_empty() {
        return Err("no line to bevel: a line needs a face on both sides".into());
    }
    let is_b = |a: u32, b: u32| bset.contains(&key(a, b));
    let mut verts: Vec<u32> = vec![];
    for &(a, b) in &beveled {
        for v in [a, b] {
            if !verts.contains(&v) {
                verts.push(v);
            }
        }
    }
    // the fan round each point: its neighbours ns (in order) and the faces fs between ns[i] and ns[i+1]
    struct Fan {
        ns: Vec<u32>,
        fs: Vec<usize>,
    }
    let closed_err = || "the bevel needs a closed surface round the ends of the lines".to_string();
    let mut fans: HashMap<u32, Fan> = HashMap::new();
    for &v in &verts {
        let mut into: Vec<(u32, usize, u32)> = vec![]; // (the point before v, the face, the point after v)
        for (fi, f) in ff.iter().enumerate() {
            if let Some(k) = f.v.iter().position(|&x| x == v) {
                let n = f.v.len();
                into.push((f.v[(k + n - 1) % n], fi, f.v[(k + 1) % n]));
            }
        }
        let first = into[0].0;
        let mut ns = vec![first];
        let mut fs = vec![];
        let mut n = first;
        for _ in 0..into.len() + 1 {
            let Some(c) = into.iter().find(|c| c.0 == n) else { return Err(closed_err()) };
            fs.push(c.1);
            n = c.2;
            if n == first {
                break;
            }
            ns.push(n);
        }
        if n != first || fs.len() != into.len() {
            return Err(closed_err());
        }
        fans.insert(v, Fan { ns, fs });
    }
    let face_normal = |fi: usize| norm(newell(&mesh.face_points(&ff[fi])));
    // the corner of every face at every bevelled point sits on the offset lines: P = v + w / sin * (b_i u_(i+1) + b_(i+1) u_i)
    struct Geo {
        u: Vec<V3>,
        sin: Vec<f64>,
        b: Vec<bool>,
    }
    let mut geo: HashMap<u32, Geo> = HashMap::new();
    let mut limit = f64::INFINITY;
    for &v in &verts {
        let fan = &fans[&v];
        let k = fan.ns.len();
        let u: Vec<V3> = fan.ns.iter().map(|&n| norm(sub(p0[n as usize], p0[v as usize]))).collect();
        let l: Vec<f64> = fan.ns.iter().map(|&n| len(sub(p0[n as usize], p0[v as usize]))).collect();
        let b: Vec<bool> = fan.ns.iter().map(|&n| is_b(v, n)).collect();
        // the sine of each face's corner angle, signed by the face's own normal: a reflex (concave) corner has a negative
        // one, so its corner point lands on the right side of the line, not mirrored out of the face
        let sin: Vec<f64> = (0..k)
            .map(|i| {
                let c = cross(u[(i + 1) % k], u[i]);
                let n = face_normal(fan.fs[i]);
                let s = len(c);
                if dot(c, n) < 0.0 { -s } else { s }
            })
            .collect();
        for i in 0..k {
            let j = (i + 1) % k;
            if !b[i] && !b[j] {
                continue;
            }
            if sin[i].abs() < 1e-3 {
                return Err("a line ends where a face goes straight on: bevel from another line".into());
            }
            if b[i] {
                limit = limit.min(0.45 * sin[i].abs() * l[j]);
            }
            if b[j] {
                limit = limit.min(0.45 * sin[i].abs() * l[i]);
            }
        }
        geo.insert(v, Geo { u, sin, b });
    }
    let w = width.min(limit);
    let scale_of = p0.iter().map(|p| len(*p)).fold(1e-9, f64::max);
    let mut pp: Vec<V3> = p0.clone();
    let mut reg: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let q = scale_of * 1e-9;
    let mut pt = |pp: &mut Vec<V3>, p: V3| -> u32 {
        let k = ((p[0] / q).round() as i64, (p[1] / q).round() as i64, (p[2] / q).round() as i64);
        if let Some(&i) = reg.get(&k) {
            return i;
        }
        pp.push(p);
        let i = (pp.len() - 1) as u32;
        reg.insert(k, i);
        i
    };
    let mut cc: HashMap<u32, Vec<u32>> = HashMap::new(); // cc[v][i]: the corner point of face i at v
    for &v in &verts {
        let g = &geo[&v];
        let k = fans[&v].ns.len();
        let cs = (0..k)
            .map(|i| {
                let j = (i + 1) % k;
                if !g.b[i] && !g.b[j] {
                    return v;
                }
                let bi = if g.b[i] { 1.0 } else { 0.0 };
                let bj = if g.b[j] { 1.0 } else { 0.0 };
                let off = mul(add(mul(g.u[j], bi), mul(g.u[i], bj)), w / g.sin[i]);
                pt(&mut pp, add(p0[v as usize], off))
            })
            .collect();
        cc.insert(v, cs);
    }
    // the profile of each line at each end: from the face holding the half-line v -> n to the other face
    let mut profile: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for &v in &verts {
        let fan = &fans[&v];
        let k = fan.ns.len();
        let cs = cc[&v].clone();
        for i in 0..k {
            if !is_b(v, fan.ns[i]) {
                continue;
            }
            let a = cs[(i + k - 1) % k];
            let b = cs[i];
            let mut chain = vec![a];
            for s in 1..segments {
                let t = s as f64 / segments as f64;
                let p = add(add(mul(pp[a as usize], (1.0 - t) * (1.0 - t)), mul(p0[v as usize], 2.0 * t * (1.0 - t))), mul(pp[b as usize], t * t));
                chain.push(pt(&mut pp, p));
            }
            chain.push(b);
            profile.insert((v, fan.ns[i]), chain);
        }
    }
    let mut out: Vec<Face> = vec![];
    let add_face = |out: &mut Vec<Face>, pp: &Vec<V3>, v: &[u32], want: V3, from: usize| {
        let ids = dedup_ring(v);
        let uniq: HashSet<u32> = ids.iter().copied().collect();
        if uniq.len() < 3 {
            return;
        }
        let n = newell(&ids.iter().map(|&i| pp[i as usize]).collect::<Vec<_>>());
        let mut f = style(&ff[from]);
        f.v = if dot(n, want) < 0.0 { ids.into_iter().rev().collect() } else { ids };
        out.push(f);
    };
    // the strips
    for &(a, b) in &beveled {
        let ca = &profile[&(a, b)]; // from the face holding a -> b
        let mut cb = profile[&(b, a)].clone(); // began at the face holding b -> a: turned round, it too begins there
        cb.reverse();
        let want = add(face_normal(half[&(a, b)]), face_normal(half[&(b, a)]));
        for s in 0..segments {
            add_face(&mut out, &pp, &[ca[s], ca[s + 1], cb[s + 1], cb[s]], want, half[&(a, b)]);
        }
    }
    // the corner patches, and the one face that takes a corner in (a point with a single untouched face is cut off)
    let mut replace: HashMap<(usize, u32), Vec<u32>> = HashMap::new();
    struct Patch {
        ring: Vec<u32>,
        from: usize,
        v: u32,
        want: V3,
    }
    let mut patches: Vec<Patch> = vec![];
    for &v in &verts {
        let fan = &fans[&v];
        let g = &geo[&v];
        let k = fan.ns.len();
        let cs = &cc[&v];
        let mut ring = vec![];
        for i in 0..k {
            ring.push(cs[i]);
            let j = (i + 1) % k;
            if g.b[j] {
                let pr = &profile[&(v, fan.ns[j])];
                ring.extend_from_slice(&pr[1..pr.len() - 1]);
            }
        }
        let lp = despike(&dedup_ring(&ring));
        let untouched: Vec<usize> = (0..k).filter(|&i| !g.b[i] && !g.b[(i + 1) % k]).collect();
        if untouched.len() == 1 {
            if let Some(at) = lp.iter().position(|&x| x == v) {
                let mut around: Vec<u32> = lp[at + 1..].iter().chain(lp[..at].iter()).copied().collect();
                around.reverse();
                replace.insert((fan.fs[untouched[0]], v), around);
                continue;
            }
        }
        if lp.iter().collect::<HashSet<_>>().len() < 3 {
            continue;
        }
        let want = fan.fs.iter().fold([0.0; 3], |t, &f| add(t, face_normal(f)));
        patches.push(Patch { ring: lp, from: fan.fs[0], v, want });
    }
    // the old faces, with their corners at bevelled points replaced
    let dist = |pp: &Vec<V3>, p: u32, v: u32| len(sub(pp[p as usize], p0[v as usize]));
    let mut faces: Vec<Face> = ff
        .iter()
        .enumerate()
        .map(|(fi, f)| {
            let mut list = vec![];
            for &x in &f.v {
                let Some(fan) = fans.get(&x) else {
                    list.push(x);
                    continue;
                };
                if let Some(t) = replace.get(&(fi, x)) {
                    list.extend_from_slice(t);
                    continue;
                }
                let k = fan.ns.len();
                let i = fan.fs.iter().position(|&g| g == fi).unwrap();
                let cs = &cc[&x];
                let g = &geo[&x];
                let mine = cs[i];
                let d = dist(&pp, mine, x);
                let before = cs[(i + k - 1) % k];
                let after = cs[(i + 1) % k];
                if !g.b[i] && before != mine && dist(&pp, before, x) > d + 1e-12 {
                    list.push(before);
                }
                list.push(mine);
                if !g.b[(i + 1) % k] && after != mine && dist(&pp, after, x) > d + 1e-12 {
                    list.push(after);
                }
            }
            let mut nf = f.clone();
            nf.v = dedup_ring(&list);
            nf
        })
        .collect();
    // the patches: each goes round the other way to the faces it borders (a shared line runs once each way); only when no
    // line tells, the average normal of the faces round the point decides
    let mut directed: HashSet<(u32, u32)> = HashSet::new();
    for f in faces.iter().chain(out.iter()) {
        for k in 0..f.v.len() {
            directed.insert((f.v[k], f.v[(k + 1) % f.v.len()]));
        }
    }
    let area_eps = 1e-9 * scale_of * scale_of;
    for pa in patches {
        let lp = &pa.ring;
        let n = lp.len();
        let mut vote = 0i64;
        for k in 0..n {
            let (a, b) = (lp[k], lp[(k + 1) % n]);
            if directed.contains(&(a, b)) {
                vote -= 1;
            }
            if directed.contains(&(b, a)) {
                vote += 1;
            }
        }
        let pts = |r: &[u32], pp: &Vec<V3>| r.iter().map(|&i| pp[i as usize]).collect::<Vec<_>>();
        let ccw: Vec<u32> = if vote < 0 || (vote == 0 && dot(newell(&pts(lp, &pp)), pa.want) < 0.0) { lp.iter().rev().copied().collect() } else { lp.clone() };
        let m = ccw.len();
        // a patch with no area (the bevelled line runs on where two faces lie flat): its points join the face across its
        // longest side instead
        if len(newell(&pts(&ccw, &pp))) < area_eps {
            let mut best = 0;
            let mut best_len = -1.0;
            for k in 0..m {
                let d = len(sub(pp[ccw[(k + 1) % m] as usize], pp[ccw[k] as usize]));
                if d > best_len {
                    best_len = d;
                    best = k;
                }
            }
            let a = ccw[best];
            let b2 = ccw[(best + 1) % m];
            let chain: Vec<u32> = (2..m).map(|k| ccw[(best + k) % m]).collect();
            let host = faces
                .iter_mut()
                .chain(out.iter_mut())
                .find(|f| (0..f.v.len()).any(|k| f.v[k] == b2 && f.v[(k + 1) % f.v.len()] == a));
            if let Some(host) = host {
                let k = host.v.iter().position(|&x| x == b2).unwrap();
                for (j, &c) in chain.iter().enumerate() {
                    host.v.insert(k + 1 + j, c);
                }
                for k in 0..m {
                    directed.insert((ccw[k], ccw[(k + 1) % m]));
                }
                continue;
            }
        }
        let nrm = norm(newell(&pts(&ccw, &pp)));
        let mut convex = true;
        for i in 0..m {
            let p = pp[ccw[i] as usize];
            let qq = pp[ccw[(i + 1) % m] as usize];
            let r = pp[ccw[(i + 2) % m] as usize];
            if dot(cross(sub(qq, p), sub(r, qq)), nrm) < -area_eps {
                convex = false;
            }
        }
        // a ring that does not lie in one plane is cut into triangles: picking needs flat faces
        let c0 = pp[ccw[0] as usize];
        if ccw.iter().any(|&i| dot(sub(pp[i as usize], c0), nrm).abs() > 1e-6 * scale_of) {
            convex = false;
        }
        let st = style(&ff[pa.from]);
        let tri = |v: Vec<u32>| Face { v, ..st.clone() };
        if convex {
            out.push(tri(ccw.clone()));
        } else if let Some(hub) = ccw.iter().position(|&x| x == pa.v) {
            // the point itself stays (an unbevelled line goes on from it): a fan from it
            for i in 1..m - 1 {
                let t = vec![ccw[hub], ccw[(hub + i) % m], ccw[(hub + i + 1) % m]];
                if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                    out.push(tri(t));
                }
            }
        } else {
            // a fan from a pole in the middle of the ring; with segments the pole is lifted toward the old corner so the
            // patch rounds like the profiles
            let mid = mul(ccw.iter().fold([0.0; 3], |t, &i| add(t, pp[i as usize])), 1.0 / m as f64);
            let lift = if segments > 1 { 0.3 } else { 0.0 };
            let hub = pt(&mut pp, add(mid, mul(sub(p0[pa.v as usize], mid), lift)));
            for i in 0..m {
                let t = vec![hub, ccw[i], ccw[(i + 1) % m]];
                if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                    out.push(tri(t));
                }
            }
        }
        for k in 0..m {
            directed.insert((ccw[k], ccw[(k + 1) % m]));
        }
    }
    // drop the points nothing uses any more
    faces.extend(out);
    let mut used = vec![false; pp.len()];
    for f in &faces {
        for &i in &f.v {
            used[i as usize] = true;
        }
    }
    let mut remap = vec![u32::MAX; pp.len()];
    let mut positions = vec![];
    for (i, p) in pp.iter().enumerate() {
        if used[i] {
            remap[i] = positions.len() as u32;
            positions.push(*p);
        }
    }
    for f in &mut faces {
        for i in &mut f.v {
            *i = remap[*i as usize];
        }
    }
    let mut out = Mesh { positions, faces, ..Default::default() };
    out.keep_elements(mesh, |i| remap.get(i as usize).copied());
    Ok(Beveled { mesh: out, width: w, lines: beveled.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(v: &[u32]) -> Face {
        Face { v: v.to_vec(), ..Default::default() }
    }
    fn cube() -> Mesh {
        let p = [[-1., -1., -1.], [1., -1., -1.], [1., 1., -1.], [-1., 1., -1.], [-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.]];
        let f = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
        Mesh { positions: p.to_vec(), faces: f.iter().map(|v| face(v)).collect(), ..Default::default() }
    }
    fn normal(m: &Mesh, f: &Face) -> V3 {
        norm(newell(&m.face_points(f)))
    }
    fn extrude_face(m: &Mesh, fi: usize, h: f64, s: f64) -> Mesh {
        let mut p = m.positions.clone();
        let mut faces: Vec<Face> = m.faces.iter().map(|f| face(&f.v)).collect();
        let f = faces[fi].clone();
        let n = normal(m, &f);
        let c = mul(f.v.iter().fold([0.0; 3], |t, &i| add(t, p[i as usize])), 1.0 / f.v.len() as f64);
        let top: Vec<u32> = f
            .v
            .iter()
            .map(|&i| {
                p.push(add(add(c, mul(sub(p[i as usize], c), s)), mul(n, h)));
                (p.len() - 1) as u32
            })
            .collect();
        let k = f.v.len();
        for j in 0..k {
            faces.push(face(&[f.v[j], f.v[(j + 1) % k], top[(j + 1) % k], top[j]]));
        }
        faces[fi] = face(&top);
        Mesh { positions: p, faces, ..Default::default() }
    }
    fn prism(poly: &[[f64; 2]]) -> Mesh {
        let n = poly.len();
        let mut p: Vec<V3> = poly.iter().map(|q| [q[0], 0.0, q[1]]).collect();
        p.extend(poly.iter().map(|q| [q[0], 1.0, q[1]]));
        let nn = n as u32;
        let mut f = vec![face(&(0..nn).map(|i| nn - 1 - i).collect::<Vec<_>>()), face(&(0..nn).map(|i| nn + i).collect::<Vec<_>>())];
        for i in 0..nn {
            f.push(face(&[i, (i + 1) % nn, nn + (i + 1) % nn, nn + i]));
        }
        Mesh { positions: p, faces: f, ..Default::default() }
    }
    /// closed (every line once each way), outside-out (positive volume), every face flat and with area
    fn check(m: &Mesh) -> Result<(), String> {
        let mut dir: HashMap<(u32, u32), usize> = HashMap::new();
        for f in &m.faces {
            for k in 0..f.v.len() {
                *dir.entry((f.v[k], f.v[(k + 1) % f.v.len()])).or_default() += 1;
            }
        }
        for (&(a, b), &c) in &dir {
            if c != 1 || dir.get(&(b, a)) != Some(&1) {
                return Err(format!("open at {a}-{b}"));
            }
        }
        let mut vol = 0.0;
        for f in &m.faces {
            let p = m.face_points(f);
            for i in 1..p.len() - 1 {
                vol += dot(p[0], cross(p[i], p[i + 1]));
            }
            let n = newell(&p);
            if len(n) < 1e-12 {
                return Err("degenerate face".into());
            }
            let nn = norm(n);
            if p.iter().any(|q| dot(sub(*q, p[0]), nn).abs() > 1e-6) {
                return Err("a face not planar".into());
            }
        }
        if vol <= 0.0 {
            return Err("inside out".into());
        }
        Ok(())
    }
    fn crossing_faces(m: &Mesh) -> usize {
        let mut t: Vec<([u32; 3], usize)> = vec![];
        for (fi, f) in m.faces.iter().enumerate() {
            for i in 1..f.v.len() - 1 {
                t.push(([f.v[0], f.v[i], f.v[i + 1]], fi));
            }
        }
        let p = &m.positions;
        let seg = |pa: V3, qa: V3, a: V3, b: V3, c: V3| -> bool {
            let n = cross(sub(b, a), sub(c, a));
            let e = 1e-9 * len(n);
            let (dp, dq) = (dot(sub(pa, a), n), dot(sub(qa, a), n));
            if (dp > e && dq > e) || (dp < -e && dq < -e) || (dp.abs() < e && dq.abs() < e) {
                return false;
            }
            let tt = dp / (dp - dq);
            if !(1e-7..=1.0 - 1e-7).contains(&tt) {
                return false;
            }
            let x = add(pa, mul(sub(qa, pa), tt));
            let ee = 1e-9 * dot(n, n);
            dot(cross(sub(b, a), sub(x, a)), n) > ee && dot(cross(sub(c, b), sub(x, b)), n) > ee && dot(cross(sub(a, c), sub(x, c)), n) > ee
        };
        let mut hits = 0;
        for i in 0..t.len() {
            for j in 0..t.len() {
                if t[i].1 == t[j].1 {
                    continue;
                }
                let (a, b) = (t[i].0, t[j].0);
                if a.iter().any(|x| b.contains(x)) {
                    continue;
                }
                for k in 0..3 {
                    if seg(p[a[k] as usize], p[a[(k + 1) % 3] as usize], p[b[0] as usize], p[b[1] as usize], p[b[2] as usize]) {
                        hits += 1;
                        break;
                    }
                }
            }
        }
        hits
    }

    #[test]
    fn a_cube_edge_rounds_and_stays_closed() {
        let r = bevel(&cube(), &[(1, 2)], 0.2, 3).unwrap();
        check(&r.mesh).unwrap();
        assert_eq!(r.lines, 1);
        assert_eq!(r.mesh.faces.len(), 6 + 3);
    }

    /// Spider Paint's tests/bevel.mjs: extruded, inset and sized shapes, concave lines, overhangs, flat lines and points
    /// where convex and concave lines meet; every single line, every sharp one, every point, three widths and segments.
    #[test]
    fn bevel_on_extruded_concave_and_sized_shapes() {
        let cases: Vec<(&str, Mesh)> = vec![
            ("L", prism(&[[0., 0.], [0., 2.], [1., 2.], [1., 1.], [2., 1.], [2., 0.]])),
            ("frustum", extrude_face(&cube(), 1, 1.0, 0.5)),
            ("boss", extrude_face(&extrude_face(&cube(), 1, 0.0, 0.5), 1, 0.8, 1.0)),
            ("pocket", extrude_face(&extrude_face(&cube(), 1, 0.0, 0.5), 1, -0.8, 1.0)),
            ("mushroom", extrude_face(&extrude_face(&cube(), 3, 0.5, 1.0), 3, 0.6, 1.6)),
            ("tower", extrude_face(&extrude_face(&extrude_face(&cube(), 1, 0.7, 0.6), 1, 0.5, 1.8), 3, 0.4, 0.5)),
        ];
        let (mut bad, mut runs) = (0, 0);
        let mut why_all = vec![];
        for (name, m) in &cases {
            let mut owner: Vec<((u32, u32), Vec<usize>)> = vec![];
            for (i, f) in m.faces.iter().enumerate() {
                for k in 0..f.v.len() {
                    let (a, b) = (f.v[k], f.v[(k + 1) % f.v.len()]);
                    let key = if a < b { (a, b) } else { (b, a) };
                    match owner.iter_mut().find(|o| o.0 == key) {
                        Some(o) => o.1.push(i),
                        None => owner.push((key, vec![i])),
                    }
                }
            }
            let all: Vec<(u32, u32)> = owner.iter().map(|o| o.0).collect();
            let sharp: Vec<(u32, u32)> = owner.iter().filter(|o| dot(normal(m, &m.faces[o.1[0]]), normal(m, &m.faces[o.1[1]])) < 0.999).map(|o| o.0).collect();
            let mut sets: Vec<(String, Vec<(u32, u32)>)> = vec![("sharp".into(), sharp.clone()), ("all".into(), all.clone())];
            for e in &all {
                sets.push((format!("line {e:?}"), vec![*e]));
            }
            for v in 0..m.positions.len() as u32 {
                let s: Vec<(u32, u32)> = sharp.iter().filter(|e| e.0 == v || e.1 == v).copied().collect();
                if s.len() > 1 {
                    sets.push((format!("point {v}"), s));
                }
            }
            for (sn, ls) in &sets {
                for (w, segs) in [(0.1, 1), (0.3, 1), (0.2, 4)] {
                    runs += 1;
                    let why = match bevel(m, ls, w, segs) {
                        Err(e) => Some(e),
                        Ok(r) => match check(&r.mesh) {
                            Err(e) => Some(e),
                            Ok(()) if sn == "sharp" || sn.starts_with("point") => {
                                let h = crossing_faces(&r.mesh);
                                (h > 0).then(|| format!("{h} crossing faces"))
                            }
                            Ok(()) => None,
                        },
                    };
                    if let Some(why) = why {
                        bad += 1;
                        why_all.push(format!("{name} {sn} w{w} s{segs}: {why}"));
                    }
                }
            }
        }
        assert!(bad == 0, "bevel: {bad}/{runs} failed:\n{}", why_all.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
    }
}
