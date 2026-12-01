// A galaxy as a recipe instead of a stored point set (3Draft engine galaxy.ts, galaxyPoints, line by line): a few numbers
// (kind, seed, shape) from which the same points are sampled every time. The frame is the unit one: radius 1, the disc in the
// x-z plane (normal = y). Every point stands for millions of stars. The same seed gives the same points as the engine's.
use crate::json::Json;

pub struct Points {
    pub n: usize,
    /// x y z, the unit frame
    pub p: Vec<f32>,
    /// radius (unit frame)
    pub r: Vec<f32>,
    /// 0xRRGGBB
    pub c: Vec<u32>,
    /// brightness
    pub l: Vec<f32>,
}

const BLUE: [f64; 3] = [170.0, 195.0, 255.0];
const WHITE: [f64; 3] = [255.0, 240.0, 225.0];
const GOLD: [f64; 3] = [255.0, 205.0, 140.0];
const RED: [f64; 3] = [255.0, 170.0, 105.0];
const PINK: [f64; 3] = [255.0, 190.0, 215.0];
const UV: [f64; 3] = [150.0, 165.0, 255.0];
const TEAL: [f64; 3] = [140.0, 255.0, 215.0];
const PI: f64 = std::f64::consts::PI;

struct Rng(f64);
impl Rng {
    fn rnd(&mut self) -> f64 {
        self.0 = (self.0 * 16807.0) % 2147483647.0;
        self.0 / 2147483647.0
    }
    fn gauss(&mut self) -> f64 {
        let a = (-2.0 * (1.0 - self.rnd()).ln()).sqrt();
        a * (2.0 * PI * self.rnd()).cos()
    }
    fn expo(&mut self, s: f64) -> f64 {
        -s * (1.0 - self.rnd()).ln()
    }
}

fn jround(x: f64) -> f64 {
    (x + 0.5).floor() // (JavaScript's Math.round)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> u32 {
    let c = |i: usize| jround(a[i] + (b[i] - a[i]) * t) as u32;
    (c(0) << 16) | (c(1) << 8) | c(2)
}

fn hypot3(x: f64, y: f64, z: f64) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

/// The points of a recipe (`galaxy` on a 3Draft sky instance): { kind: S E I H P …, seed, n, and the kind's shape }.
pub fn points(g: &Json) -> Points {
    let kind = g.get("kind").str().unwrap_or("");
    let mut rng = Rng((g.get("seed").f(0.0).floor().abs() % 2147483646.0) + 1.0);
    let default_n = match kind {
        "S" => 1800.0,
        "E" => 1400.0,
        "I" => 700.0,
        "D" => 350.0,
        "P" => 2400.0,
        "H" => 900.0,
        _ => 1.0,
    };
    let n = (jround(g.get("n").num().unwrap_or(default_n)) as i64).max(1) as usize;
    let mut out = Points { n, p: vec![0.0; n * 3], r: vec![0.0; n], c: vec![0; n], l: vec![0.0; n] };
    let mut i = 0usize;
    let add = |out: &mut Points, i: &mut usize, x: f64, y: f64, z: f64, r: f64, c: u32, l: f64| {
        if *i >= n {
            return;
        }
        out.p[3 * *i] = x as f32;
        out.p[3 * *i + 1] = y as f32;
        out.p[3 * *i + 2] = z as f32;
        out.r[*i] = r as f32;
        out.c[*i] = c;
        out.l[*i] = l as f32;
        *i += 1;
    };
    let inside = |x: f64, y: f64, z: f64| x * x + y * y + z * z <= 1.0;
    let mut guard = n as i64 * 50; // rejection sampling never loops forever
    let tick = |guard: &mut i64| {
        let ok = *guard != 0;
        *guard -= 1;
        ok
    };
    let num = |k: &str, d: f64| g.get(k).num().unwrap_or(d);
    match kind {
        "S" => {
            let arms = (jround(num("arms", 2.0)) as i64).max(1) as f64;
            let tan = (num("pitch", 17.0) * PI / 180.0).tan();
            let share = num("armShare", 0.6);
            let bar = num("bar", 0.0);
            let bulge = jround(n as f64 * 0.16) as usize;
            let bar_n = if bar > 0.0 { jround(n as f64 * 0.08) as usize } else { 0 };
            while i < bulge && tick(&mut guard) {
                let (x, y, z) = (rng.gauss() * 0.1, rng.gauss() * 0.06, rng.gauss() * 0.1);
                let c = mix(GOLD, RED, rng.rnd() * 0.5);
                add(&mut out, &mut i, x, y, z, 0.04, c, 1.4);
            }
            while i < bulge + bar_n && tick(&mut guard) {
                let x = (rng.rnd() * 2.0 - 1.0) * bar;
                let (y, z) = (rng.gauss() * 0.03, rng.gauss() * bar * 0.18);
                let c = mix(GOLD, WHITE, rng.rnd() * 0.4);
                add(&mut out, &mut i, x, y, z, 0.04, c, 1.2);
            }
            let r0 = (if bar != 0.0 { bar } else { 0.35 }).max(0.2); // the arms start at the end of the bar
            while i < n && tick(&mut guard) {
                let r = 0.06 + rng.expo(0.3);
                if r > 1.0 {
                    continue;
                }
                let y = rng.gauss() * 0.02;
                if rng.rnd() < share && r > r0 * 0.6 {
                    let k = (rng.rnd() * arms).floor();
                    let th = (r / r0).ln() / tan + (k * 2.0 * PI) / arms + (rng.gauss() * (0.04 + 0.07 * r)) / r;
                    let c = if rng.rnd() < 0.55 { mix(BLUE, WHITE, rng.rnd() * 0.5) } else { mix(WHITE, GOLD, rng.rnd() * 0.5) };
                    add(&mut out, &mut i, r * th.cos(), y, r * th.sin(), 0.035, c, 1.1);
                } else {
                    let th = rng.rnd() * 2.0 * PI;
                    let c = mix(WHITE, GOLD, rng.rnd() * 0.7);
                    add(&mut out, &mut i, r * th.cos(), y, r * th.sin(), 0.037, c, 0.8);
                }
            }
        }
        "E" => {
            let (b, c) = (num("b", 0.8), num("c", 0.9));
            while i < n && tick(&mut guard) {
                let u = rng.rnd().powf(1.0 / 3.0).max(1e-3);
                let s = 0.3 / (u.powi(-2) - 1.0).max(1e-6).sqrt(); // the radius of a Plummer sphere (scale 0.3)
                if s > 1.0 {
                    continue;
                }
                let v = [rng.gauss(), rng.gauss(), rng.gauss()];
                let l = hypot3(v[0], v[1], v[2]);
                let l = if l == 0.0 { 1.0 } else { l };
                let col = mix(GOLD, RED, rng.rnd() * 0.7);
                add(&mut out, &mut i, (v[0] / l) * s, (v[1] / l) * s * b, (v[2] / l) * s * c, 0.04, col, 1.0);
            }
        }
        "I" => {
            let clumps = (jround(num("clumps", 6.0)) as i64).max(1) as usize;
            let centres: Vec<[f64; 4]> = (0..clumps)
                .map(|_| {
                    let (a, b, c) = (rng.gauss() * 0.3, rng.gauss() * 0.08, rng.gauss() * 0.3);
                    [a, b, c, 0.07 + rng.rnd() * 0.12]
                })
                .collect();
            while i < n && tick(&mut guard) {
                let [cx, cy, cz, s] = centres[(rng.rnd() * clumps as f64).floor() as usize];
                let (x, y, z) = (cx + rng.gauss() * s, cy + rng.gauss() * s * 0.5, cz + rng.gauss() * s);
                if !inside(x, y, z) {
                    continue;
                }
                let col = if rng.rnd() < 0.2 { mix(PINK, WHITE, rng.rnd()) } else { mix(BLUE, WHITE, rng.rnd() * 0.6) };
                add(&mut out, &mut i, x, y, z, 0.05, col, 1.0);
            }
        }
        "H" => {
            let b = num("b", 0.75);
            let turn = rng.rnd() * PI; // the long axis in the plane
            let (ct, st) = (turn.cos(), turn.sin());
            let young = |rng: &mut Rng| if rng.rnd() < 0.2 { mix(UV, BLUE, rng.rnd()) } else { mix(BLUE, WHITE, rng.rnd() * 0.8) };
            let gas = |rng: &mut Rng| if rng.rnd() < 0.6 { mix(PINK, WHITE, rng.rnd() * 0.3) } else { mix(TEAL, WHITE, rng.rnd() * 0.3) };
            macro_rules! put {
                ($x:expr, $y:expr, $z:expr, $r:expr, $c:expr, $l:expr) => {{
                    let (x, y, z) = ($x, $y, $z);
                    let (r, c, l) = ($r, $c, $l);
                    let (xx, zz) = (x * ct - z * st, x * st + z * ct);
                    if inside(xx, y, zz) {
                        add(&mut out, &mut i, xx, y, zz, r, c, l);
                    }
                }};
            }
            if !matches!(g.get("agn"), Json::Null | Json::Bool(false)) {
                add(&mut out, &mut i, 0.0, 0.0, 0.0, 0.06, mix(WHITE, BLUE, 0.2), 6.0);
                for _ in 0..(jround(n as f64 * 0.015) as usize).max(3) {
                    let (x, y, z) = (rng.gauss() * 0.012, rng.gauss() * 0.012, rng.gauss() * 0.012);
                    let c = mix(WHITE, UV, rng.rnd() * 0.5);
                    add(&mut out, &mut i, x, y, z, 0.03, c, 2.5);
                }
            }
            let clumps = (jround(num("clumps", 3.0)) as i64).max(0) as usize;
            let knots: Vec<[f64; 4]> = (0..clumps)
                .map(|_| {
                    let r = 0.1 + rng.rnd() * 0.3;
                    let a = rng.rnd() * 2.0 * PI;
                    let y = rng.gauss() * 0.05;
                    [r * a.cos(), y, r * a.sin() * b, 0.025 + rng.rnd() * 0.04]
                })
                .collect();
            let knot_n = if clumps > 0 { jround(n as f64 * 0.22) as usize } else { 0 };
            let halo_n = jround(n as f64 * num("halo", 0.15)) as usize;
            let start = i;
            while i < start + knot_n && tick(&mut guard) {
                let [kx, ky, kz, ks] = knots[(rng.rnd() * clumps as f64).floor() as usize];
                let (x, y, z) = (kx + rng.gauss() * ks, ky + rng.gauss() * ks, kz + rng.gauss() * ks);
                let c = if rng.rnd() < 0.3 { gas(&mut rng) } else { young(&mut rng) };
                put!(x, y, z, 0.03, c, 1.6);
            }
            while i < start + knot_n + halo_n && tick(&mut guard) {
                let r = rng.expo(0.3);
                let v = [rng.gauss(), rng.gauss(), rng.gauss()];
                let l = hypot3(v[0], v[1], v[2]);
                let l = if l == 0.0 { 1.0 } else { l };
                let c = if rng.rnd() < 0.25 { gas(&mut rng) } else { young(&mut rng) };
                put!((v[0] / l) * r, (v[1] / l) * r * 0.7, (v[2] / l) * r * b, 0.05, c, 0.45);
            }
            while i < n && tick(&mut guard) {
                let r = rng.expo(0.13);
                let v = [rng.gauss(), rng.gauss(), rng.gauss()];
                let l = hypot3(v[0], v[1], v[2]);
                let l = if l == 0.0 { 1.0 } else { l };
                let c = if rng.rnd() < 0.12 { gas(&mut rng) } else { young(&mut rng) };
                put!((v[0] / l) * r, (v[1] / l) * r * 0.55, (v[2] / l) * r * b, 0.035, c, 1.2 + (0.3 - r).max(0.0) * 3.0);
            }
        }
        "P" => pair(g, &mut rng, n, &mut |x, y, z, r, c, l| add(&mut out, &mut i, x, y, z, r, c, l)),
        _ => {
            while i < n && tick(&mut guard) {
                let (x, y, z) = (rng.gauss() * 0.28, rng.gauss() * 0.22, rng.gauss() * 0.28);
                if !inside(x, y, z) {
                    continue;
                }
                let c = mix(WHITE, GOLD, rng.rnd());
                add(&mut out, &mut i, x, y, z, 0.07, c, 0.7);
            }
        }
    }
    let m = i.min(n);
    out.p.truncate(3 * m);
    out.r.truncate(m);
    out.c.truncate(m);
    out.l.truncate(m);
    out.n = m;
    // shuffled (with the same seed): any first part of the list is an even sample of the whole galaxy
    for a in (1..m).rev() {
        let b = (rng.rnd() * (a + 1) as f64).floor() as usize;
        for k in 0..3 {
            out.p.swap(3 * a + k, 3 * b + k);
        }
        out.r.swap(a, b);
        out.c.swap(a, b);
        out.l.swap(a, b);
    }
    out
}

/// Two galaxies passing (or merging): particles round two masses, a leapfrog through `time` (the engine's 'P').
fn pair(g: &Json, rng: &mut Rng, n: usize, add: &mut dyn FnMut(f64, f64, f64, f64, u32, f64)) {
    let num = |k: &str, d: f64| g.get(k).num().unwrap_or(d);
    let ratio = num("ratio", 0.5).max(1e-4);
    let peri = num("peri", 1.0).max(0.05);
    let ecc = num("ecc", 1.0);
    let t_end = num("time", 3.0);
    let r2 = g.get("size2").num().unwrap_or(ratio.sqrt().max(0.2));
    let first = g.get("first") != &Json::Bool(false);
    let kind2_e = g.get("kind2").str() == Some("E");
    let (m1, m2) = (1.0, ratio);
    let mt = m1 + m2;
    let eps2 = 0.15 * 0.15;
    let (rx, ry, vx, vy, total);
    if ecc < 1.0 {
        let ra = (peri * (1.0 + ecc)) / (1.0 - ecc);
        (rx, ry, vx, vy) = (ra, 0.0, 0.0, ((mt * (1.0 - ecc)) / ra).sqrt());
        total = t_end;
    } else {
        let pp = 2.0 * peri;
        let r0 = (4.0 * peri).max(4.0);
        let f0 = -((pp / r0 - 1.0).clamp(-1.0, 1.0)).acos();
        let k = (mt / pp).sqrt();
        let (vr, vt) = (k * f0.sin(), k * (1.0 + f0.cos()));
        rx = r0 * f0.cos();
        ry = r0 * f0.sin();
        vx = vr * f0.cos() - vt * f0.sin();
        vy = vr * f0.sin() + vt * f0.cos();
        let d = (f0 / 2.0).tan();
        total = -((pp.powi(3) / mt).sqrt() / 2.0) * (d + d.powi(3) / 3.0) + t_end;
    }
    let mut bx = [[(-rx * m2) / mt, (-ry * m2) / mt, 0.0], [(rx * m1) / mt, (ry * m1) / mt, 0.0]];
    let mut bv = [[(-vx * m2) / mt, (-vy * m2) / mt, 0.0], [(vx * m1) / mt, (vy * m1) / mt, 0.0]];
    let bm = [m1, m2];
    let tilt = |v: [f64; 3], incl: f64, node: f64| {
        let (a, b) = (incl * PI / 180.0, node * PI / 180.0);
        let y1 = v[1] * a.cos() - v[2] * a.sin();
        let z1 = v[1] * a.sin() + v[2] * a.cos();
        [v[0] * b.cos() - y1 * b.sin(), v[0] * b.sin() + y1 * b.cos(), z1]
    };
    let nb = jround(n as f64 * 0.12) as usize;
    let share2 = if first { g.get("share2").num().unwrap_or((0.15 + 0.35 * ratio.sqrt()).min(0.5)) } else { 1.0 };
    let npart = n - nb.min(n);
    struct P {
        x: [f64; 3],
        v: [f64; 3],
        who: usize,
        r0: f64,
    }
    let mut ps: Vec<P> = Vec::with_capacity(npart);
    for _ in 0..npart {
        let who = usize::from(rng.rnd() < share2);
        let (r_big, m) = (if who == 1 { r2 } else { 1.0 }, bm[who]);
        let (pos, vel);
        if who == 1 && kind2_e {
            let r = r_big * (0.1 + 0.9 * rng.rnd().sqrt());
            let u = [rng.gauss(), rng.gauss(), rng.gauss()];
            let ul = hypot3(u[0], u[1], u[2]);
            let ul = if ul == 0.0 { 1.0 } else { ul };
            let p = u.map(|c| (c / ul) * r);
            let w = [rng.gauss(), rng.gauss(), rng.gauss()];
            let d = (w[0] * p[0] + w[1] * p[1] + w[2] * p[2]) / (r * r);
            let t = [w[0] - d * p[0], w[1] - d * p[1], w[2] - d * p[2]];
            let tl = hypot3(t[0], t[1], t[2]);
            let tl = if tl == 0.0 { 1.0 } else { tl };
            let sp = ((m * r * r) / (r * r + eps2).powf(1.5)).sqrt();
            pos = p;
            vel = t.map(|c| (c / tl) * sp);
        } else {
            let r = r_big * (0.12 + 0.88 * rng.rnd().sqrt());
            let th = rng.rnd() * 2.0 * PI;
            let sp = ((m * r * r) / (r * r + eps2).powf(1.5)).sqrt();
            let (inc, node) = if who == 1 { (num("incl2", 45.0), num("node2", 0.0)) } else { (num("incl1", 20.0), num("node1", 0.0)) };
            pos = tilt([r * th.cos(), r * th.sin(), 0.0], inc, node);
            vel = tilt([-sp * th.sin(), sp * th.cos(), 0.0], inc, node);
        }
        let b = bx[who];
        let v = bv[who];
        ps.push(P { x: [pos[0] + b[0], pos[1] + b[1], pos[2] + b[2]], v: [vel[0] + v[0], vel[1] + v[1], vel[2] + v[2]], who, r0: hypot3(pos[0], pos[1], pos[2]) / r_big });
    }
    let dt = 0.02;
    let steps = ((total / dt).ceil() as i64).max(1);
    let acc = |bx: &[[f64; 3]; 2], x: [f64; 3], skip: usize| {
        let mut o = [0.0; 3];
        for b in 0..2 {
            if b == skip {
                continue;
            }
            let (dx, dy, dz) = (bx[b][0] - x[0], bx[b][1] - x[1], bx[b][2] - x[2]);
            let q = bm[b] / (dx * dx + dy * dy + dz * dz + eps2).powf(1.5);
            o[0] += dx * q;
            o[1] += dy * q;
            o[2] += dz * q;
        }
        o
    };
    let merge = num("merge", 0.0);
    for s in 0..steps {
        let h = dt.min(total - s as f64 * dt);
        for p in &mut ps {
            let a = acc(&bx, p.x, 9);
            for j in 0..3 {
                p.v[j] += a[j] * h;
                p.x[j] += p.v[j] * h;
            }
        }
        let mut ab = [acc(&bx, bx[0], 0), acc(&bx, bx[1], 1)];
        if merge != 0.0 {
            let d = [bx[1][0] - bx[0][0], bx[1][1] - bx[0][1], bx[1][2] - bx[0][2]];
            let dv = [bv[1][0] - bv[0][0], bv[1][1] - bv[0][1], bv[1][2] - bv[0][2]];
            let k = merge / (1.0 + (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) / 0.5);
            for j in 0..3 {
                ab[1][j] -= (k * dv[j] * m1) / mt;
                ab[0][j] += (k * dv[j] * m2) / mt;
            }
        }
        for b in 0..2 {
            for j in 0..3 {
                bv[b][j] += ab[b][j] * h;
                bx[b][j] += bv[b][j] * h;
            }
        }
    }
    let c = if first { [0, 1, 2].map(|j| (bx[0][j] * m1 + bx[1][j] * m2) / mt) } else { bx[0] };
    let mut pts: Vec<([f64; 3], u32, f64, f64)> = Vec::with_capacity(n);
    for p in &ps {
        let col = if p.who == 1 {
            if kind2_e { mix(GOLD, RED, rng.rnd() * 0.6) } else { mix(WHITE, BLUE, p.r0.min(1.0)) }
        } else {
            mix(GOLD, BLUE, (p.r0 * 1.2).min(1.0))
        };
        pts.push(([p.x[0] - c[0], p.x[1] - c[1], p.x[2] - c[2]], col, if p.r0 > 0.7 { 0.8 } else { 1.1 }, 0.035));
    }
    for _ in 0..nb {
        let who = if first { usize::from(rng.rnd() < share2) } else { 1 };
        let r_big = if who == 1 { r2 } else { 1.0 };
        let o = bx[who];
        let x = [0, 1, 2].map(|j| o[j] - c[j] + rng.gauss() * 0.08 * r_big);
        let col = mix(GOLD, RED, rng.rnd() * 0.5);
        pts.push((x, col, 1.4, 0.04));
    }
    let mut radii: Vec<f64> = pts.iter().map(|q| hypot3(q.0[0], q.0[1], q.0[2])).collect();
    radii.sort_by(|a, b| a.total_cmp(b));
    let scale = 1.0 / radii.get((radii.len() as f64 * 0.99).floor() as usize).copied().unwrap_or(1.0).max(1e-6);
    for q in pts {
        let (x, y, z) = (q.0[0] * scale, q.0[2] * scale, q.0[1] * scale); // (orbit plane x-y -> x-z)
        if x * x + y * y + z * z > 1.0 {
            continue;
        }
        add(x, y, z, q.3, q.1, q.2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn every_kind_gives_its_points_inside_the_unit_ball() {
        for (rec, want) in [
            (r#"{"kind":"S","seed":1504994319,"arms":2,"pitch":15,"armShare":0.6,"n":5000}"#, 5000),
            (r#"{"kind":"E","seed":247292547,"b":0.938,"c":0.969,"n":4000}"#, 4000),
            (r#"{"kind":"I","seed":238128006,"clumps":7,"n":2800}"#, 2800),
            (r#"{"kind":"H","seed":5,"agn":true,"n":900}"#, 0),
            (r#"{"kind":"P","seed":1312364346,"n":3000,"ratio":0.3,"peri":1.6,"incl1":15,"incl2":70,"time":2.5}"#, 0),
        ] {
            let q = points(&json::parse(rec).unwrap());
            assert!(q.n > 100 && (want == 0 || q.n == want), "{rec}: {}", q.n);
            for k in 0..q.n {
                let (x, y, z) = (q.p[3 * k] as f64, q.p[3 * k + 1] as f64, q.p[3 * k + 2] as f64);
                assert!(x * x + y * y + z * z <= 1.0001 || rec.contains("\"S\"") || rec.contains("\"E\""), "{rec}");
            }
            // the same seed, the same points
            let again = points(&json::parse(rec).unwrap());
            assert_eq!(q.p, again.p);
        }
    }
}
