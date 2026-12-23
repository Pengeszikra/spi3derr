// Text as a model, 3Draft's text.js in Rust: a minimalist, blocky, proportional stroke font on a 2 × 4 grid, every stroke a
// straight bar, mitred where two meet and cut level where a slanted one ends, so no corner pokes out of a letter. A letter is
// one closed solid, standing out of the face by the stroke's width (20 % of its height). Unknown signs are skipped, lower case
// is upper case. (N N and /text put it down: words.rs.)
use crate::math::*;
use crate::mesh::{Face, Mesh};
use std::collections::{HashMap, HashSet};

type P2 = [f64; 2];
const HALF: f64 = 0.5; // half a stroke
const EPS: f64 = 1e-9;
const CELL_H: f64 = 5.0; // the centre lines are 4 high, the stroke 1
const ADVANCE: f64 = 4.0; // a 3 wide letter + 1 gap (a wider or narrower one: as much more or less)
const SPACE: f64 = 3.0;

/// A letter's strokes: x 0…2 (or as `width` says), y 0…4, "x,y x,y|x,y…"; a stroke of one point is a dot.
fn strokes(c: char) -> &'static str {
    match c {
        'A' => "0,0 0,4 2,4 2,0|0,2 2,2",
        'B' | '8' => "0,0 0,4 2,4 2,0 0,0|0,2 2,2",
        'C' => "2,4 0,4 0,0 2,0",
        'D' => "0,0 0,4 1,4 2,3 2,1 1,0 0,0",
        'E' => "2,4 0,4 0,0 2,0|0,2 1.5,2",
        'F' => "2,4 0,4 0,0|0,2 1.5,2",
        'G' => "2,4 0,4 0,0 2,0 2,2 1,2",
        'H' => "0,0 0,4|2,0 2,4|0,2 2,2",
        'I' => "0,4 2,4|1,4 1,0|0,0 2,0",
        'J' => "2,4 2,0 0,0 0,1",
        'K' => "0,0 0,4|2,4 0,2 2,0",
        'L' => "0,4 0,0 2,0",
        'M' => "0,0 0,4 1.5,1.5 3,4 3,0",
        'N' => "0,0 0,4 2,0 2,4",
        'O' => "0,0 0,4 2,4 2,0 0,0",
        'P' => "0,0 0,4 2,4 2,2 0,2",
        'Q' => "0,0 0,4 2,4 2,0 0,0|1,0 1.7,-1.4",
        'R' => "0,0 0,4 2,4 2,2 0,2|1,2 2,0",
        'S' | '5' => "2,4 0,4 0,2 2,2 2,0 0,0",
        'T' => "0,4 2,4|1,4 1,0",
        'U' => "0,4 0,0 2,0 2,4",
        'V' => "0,4 1,0 2,4",
        'W' => "0,4 1,0 2,3 3,0 4,4",
        'X' => "0,4 2,0|0,0 2,4",
        'Y' => "0,4 1,2 2,4|1,2 1,0",
        'Z' => "0,4 2,4 0,0 2,0",
        '0' => "0,0 0,4 2,4 2,0 0,0|0,0 2,4",
        '1' => "0.25,3 1,4 1,0",
        '2' => "0,4 2,4 2,2 0,2 0,0 2,0",
        '3' => "0,4 2,4 2,0 0,0|0,2 2,2",
        '4' => "0,4 0,2 2,2|2,4 2,0",
        '6' => "2,4 0,4 0,0 2,0 2,2 0,2",
        '7' => "0,4 2,4 0,0",
        '9' => "2,2 0,2 0,4 2,4 2,0 0,0",
        '.' => "0,0",
        ',' => "0.7,0 0.3,-1",
        ':' => "0,0|0,2.5",
        '!' => "0,4 0,1.5|0,0",
        '?' => "0,4 2,4 2,2 1,2 1,1|1,0",
        '-' => "0,2 2,2",
        '_' => "0,0 2,0",
        '+' => "0,2 2,2|1,3 1,1",
        '/' => "0,0 2,4",
        '\'' => "0,4 0,3",
        _ => "",
    }
}
/// An accented letter: its base and the mark above it.
fn accent(c: char) -> Option<(char, &'static str)> {
    const ACUTE: &str = "0.7,5.4 1.3,6.4";
    const DOTS: &str = "0,5.6|2,5.6";
    const DOUBLE: &str = "0.12,5.4 0.32,6.4|1.68,5.4 1.88,6.4";
    Some(match c {
        'Á' => ('A', ACUTE),
        'É' => ('E', ACUTE),
        'Í' => ('I', ACUTE),
        'Ó' => ('O', ACUTE),
        'Ú' => ('U', ACUTE),
        'Ö' => ('O', DOTS),
        'Ü' => ('U', DOTS),
        'Ő' => ('O', DOUBLE),
        'Ű' => ('U', DOUBLE),
        _ => return None,
    })
}
fn width(c: char) -> f64 {
    match c {
        'M' => 3.0,
        'W' => 4.0,
        '1' | ',' => 1.0,
        '.' | ':' | '!' | '\'' => 0.0,
        _ => 2.0,
    }
}
fn lines_of(c: char) -> Vec<Vec<P2>> {
    let (base, mark) = accent(c).unwrap_or((c, ""));
    let parse = |s: &str| -> Vec<Vec<P2>> {
        s.split('|')
            .filter(|l| !l.is_empty())
            .map(|l| l.split(' ').filter_map(|p| p.split_once(',')).map(|(x, y)| [x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0)]).collect())
            .collect()
    };
    let mut v = parse(strokes(base));
    v.extend(parse(mark));
    v
}

// ---- a letter's outline, in the plane: every stroke a convex polygon

/// The part of a convex polygon where n · p <= c.
fn clip(poly: &[P2], n: P2, c: f64) -> Vec<P2> {
    let mut out = vec![];
    for (i, p) in poly.iter().enumerate() {
        let q = poly[(i + 1) % poly.len()];
        let (sp, sq) = (n[0] * p[0] + n[1] * p[1] - c, n[0] * q[0] + n[1] * q[1] - c);
        if sp <= EPS {
            out.push(*p);
        }
        if (sp < -EPS && sq > EPS) || (sp > EPS && sq < -EPS) {
            let t = sp / (sp - sq);
            out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
        }
    }
    out
}
fn area(poly: &[P2]) -> f64 {
    (0..poly.len()).map(|i| (poly[i], poly[(i + 1) % poly.len()])).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0
}
fn dist(a: P2, b: P2) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}
fn same(a: P2, b: P2) -> bool {
    dist(a, b) < 1e-7
}
fn unit(a: P2, b: P2) -> P2 {
    let l = dist(a, b);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// A slanted stroke that ends free is cut level, half a stroke past its end; the level cut is wider than the stroke, so the
/// end moves in until it fits the letter's width.
fn fit_ends(line: &[P2], width: f64) -> Vec<P2> {
    let mut pts = line.to_vec();
    let last = pts.len() - 1;
    if same(pts[0], pts[last]) {
        return pts;
    }
    for _ in 0..200 {
        for (e, o) in [(0, 1), (last, last - 1)] {
            let [dx, dy] = unit(pts[o], pts[e]);
            if dx.abs() < EPS || dy.abs() < dx.abs() - EPS {
                continue;
            }
            let wide = HALF / dy.abs();
            let past = dx / dy.abs() * HALF;
            pts[e][0] = (width + HALF - wide - past).min((-HALF + wide - past).max(line[e][0]));
        }
    }
    pts
}

/// The strokes of a poly-line as convex polygons: mitred where two meet, no corner further out than half a stroke.
fn stroke_polys(line: &[P2], width: f64) -> Vec<Vec<P2>> {
    if line.len() == 1 {
        let [x, y] = line[0];
        return vec![vec![[x - HALF, y - HALF], [x + HALF, y - HALF], [x + HALF, y + HALF], [x - HALF, y + HALF]]];
    }
    let pts = fit_ends(line, width);
    let last = pts.len() - 1;
    let closed = same(pts[0], pts[last]);
    let mut out = vec![];
    for i in 0..last {
        let (a, b) = (pts[i], pts[i + 1]);
        let d = unit(a, b);
        let side = [-d[1] * HALF, d[0] * HALF];
        let at = |p: P2, along: f64, k: f64| [p[0] + d[0] * along + side[0] * k, p[1] + d[1] * along + side[1] * k];
        let mut poly = vec![at(a, -4.0, -1.0), at(b, 4.0, -1.0), at(b, 4.0, 1.0), at(a, -4.0, 1.0)];
        let before = if i > 0 { Some(pts[i - 1]) } else { closed.then(|| pts[last - 1]) };
        let after = if i + 1 < last { Some(pts[i + 2]) } else { closed.then(|| pts[1]) };
        for (v, dir, next) in [(a, d, before), (b, [-d[0], -d[1]], after)] {
            let slant = next.is_none() && dir[0].abs() > EPS && dir[1].abs() > EPS;
            let level = dir[1].abs() >= dir[0].abs() - EPS;
            if dir[0].abs() > EPS && !(slant && level) {
                let s = -dir[0].signum();
                poly = clip(&poly, [s, 0.0], s * v[0] + HALF);
            }
            if dir[1].abs() > EPS && !(slant && !level) {
                let s = -dir[1].signum();
                poly = clip(&poly, [0.0, s], s * v[1] + HALF);
            }
            if let Some(next) = next {
                // the mitre: this stroke's side of the line halfway between the two
                let o = unit(v, next);
                let m = [o[0] - dir[0], o[1] - dir[1]];
                poly = clip(&poly, m, m[0] * v[0] + m[1] * v[1]);
            }
        }
        out.push(poly);
    }
    out
}

/// Convex polygons that may overlap -> convex polygons that only touch, over the same area.
fn disjoint(polys: Vec<Vec<P2>>) -> Vec<Vec<P2>> {
    let mut done: Vec<Vec<P2>> = vec![];
    for p in polys {
        let mut rest = vec![p];
        for q in &done {
            let mut next = vec![];
            for r in rest {
                let mut inside = r.clone();
                let mut cut = vec![];
                for i in 0..q.len() {
                    if inside.len() <= 2 {
                        break;
                    }
                    let (a, b) = (q[i], q[(i + 1) % q.len()]);
                    let [ux, uy] = unit(a, b);
                    let n = [uy, -ux]; // outward: the polygons run counter-clockwise
                    let c = n[0] * a[0] + n[1] * a[1];
                    cut.push(clip(&inside, [-n[0], -n[1]], -c));
                    inside = clip(&inside, n, c);
                }
                if inside.len() < 3 || area(&inside) < 1e-8 {
                    next.push(r);
                } else {
                    next.extend(cut.into_iter().filter(|k| k.len() > 2 && area(k) > 1e-8));
                }
            }
            rest = next;
        }
        done.extend(rest);
    }
    done
}

/// Faces in one plane that share an edge become one, while the result stays convex.
fn merge_flat(p: &[V3], mut faces: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
    let normal = |f: &[u32]| crate::mesh::newell(&f.iter().map(|&i| p[i as usize]).collect::<Vec<_>>());
    let mut ns: Vec<V3> = faces.iter().map(|f| normal(f)).collect();
    let try_merge = |a: &[u32], b: &[u32], n: V3, nb: V3| -> Option<Vec<u32>> {
        if dot(n, nb) < 1.0 - 1e-9 {
            return None;
        }
        let (la, lb) = (a.len(), b.len());
        let find = |u: u32, w: u32| (0..lb).find(|&i| b[i] == w && b[(i + 1) % lb] == u);
        let shared: Vec<usize> = (0..la).filter(|&i| find(a[i], a[(i + 1) % la]).is_some()).collect();
        let start = *shared.last()?;
        // the shared edge u -> v of a (v -> u in b): a from v round to u, then b from u round to v
        let bi = find(a[start], a[(start + 1) % la])? + 1;
        let mut out: Vec<u32> = (0..la).map(|k| a[(start + 1 + k) % la]).collect();
        out.extend((1..lb - 1).map(|k| b[(bi + k) % lb]));
        // spikes: a point between two copies of the same neighbour
        while out.len() > 2 {
            let l = out.len();
            let Some(i) = (0..l).find(|&i| out[(i + l - 1) % l] == out[(i + 1) % l]) else { break };
            out.remove(i);
            let l = out.len();
            out.remove(i % l);
        }
        if out.len() + 2 * shared.len() != la + lb || out.iter().collect::<HashSet<_>>().len() != out.len() {
            return None;
        }
        let l = out.len();
        let convex = (0..l).all(|i| {
            let [p0, p1, p2] = [0, 1, 2].map(|k| p[out[(i + k) % l] as usize]);
            dot(cross(sub(p1, p0), sub(p2, p1)), n) >= -1e-9
        });
        convex.then_some(out)
    };
    'again: loop {
        for i in 0..faces.len() {
            for j in i + 1..faces.len() {
                if let Some(m) = try_merge(&faces[i], &faces[j], ns[i], ns[j]) {
                    faces[i] = m;
                    ns[i] = normal(&faces[i]);
                    faces.remove(j);
                    ns.remove(j);
                    continue 'again;
                }
            }
        }
        return faces;
    }
}

/// One letter in grid units: a closed solid, z 0…1.
fn glyph(lines: &[Vec<P2>], width: f64) -> (Vec<V3>, Vec<Vec<u32>>) {
    let mut p: Vec<P2> = vec![];
    let polys = disjoint(lines.iter().flat_map(|l| stroke_polys(l, width)).collect());
    let mut cells: Vec<Vec<u32>> = polys
        .iter()
        .map(|c| {
            let mut v: Vec<u32> = c
                .iter()
                .map(|q| p.iter().position(|x| same(*x, *q)).unwrap_or_else(|| { p.push(*q); p.len() - 1 }) as u32)
                .collect();
            v.dedup();
            if v.len() > 1 && v.first() == v.last() {
                v.pop();
            }
            v
        })
        .collect();
    // a neighbour's point that lies on an edge becomes a corner of it: the solid is closed edge to edge
    for c in &mut cells {
        *c = (0..c.len())
            .flat_map(|i| {
                let (a, b) = (p[c[i] as usize], p[c[(i + 1) % c.len()] as usize]);
                let l = dist(a, b);
                let [ux, uy] = unit(a, b);
                let mut on: Vec<(f64, u32)> = p
                    .iter()
                    .enumerate()
                    .map(|(k, q)| ((q[0] - a[0]) * ux + (q[1] - a[1]) * uy, ((q[0] - a[0]) * uy - (q[1] - a[1]) * ux).abs(), k as u32))
                    .filter(|(t, off, _)| *off < 1e-7 && *t > 1e-7 && *t < l - 1e-7)
                    .map(|(t, _, k)| (t, k))
                    .collect();
                on.sort_by(|x, y| x.0.total_cmp(&y.0));
                std::iter::once(c[i]).chain(on.into_iter().map(|x| x.1)).collect::<Vec<_>>()
            })
            .collect();
    }
    let flat: Vec<V3> = p.iter().map(|q| [q[0], q[1], 0.0]).collect();
    let mut cells = merge_flat(&flat, cells);
    // a point that is no corner anywhere goes
    let mut used: Vec<u32> = vec![];
    for c in &cells {
        let l = c.len();
        for i in 0..l {
            let [z, v, w] = [c[(i + l - 1) % l], c[i], c[(i + 1) % l]].map(|k| p[k as usize]);
            let (a, b) = (unit(z, v), unit(v, w));
            if (a[0] * b[1] - a[1] * b[0]).abs() > 1e-7 && !used.contains(&c[i]) {
                used.push(c[i]);
            }
        }
    }
    let at: HashMap<u32, u32> = used.iter().enumerate().map(|(i, &v)| (v, i as u32)).collect();
    for c in &mut cells {
        *c = c.iter().filter_map(|v| at.get(v).copied()).collect();
    }
    let n = used.len() as u32;
    let positions: Vec<V3> = [0.0, 1.0].iter().flat_map(|&z| used.iter().map(move |&v| (v, z))).map(|(v, z)| [p[v as usize][0], p[v as usize][1], z]).collect();
    let sides: HashSet<(u32, u32)> = cells.iter().flat_map(|c| (0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()])).collect::<Vec<_>>()).collect();
    let mut faces = vec![];
    for c in &cells {
        faces.push(c.iter().map(|k| k + n).collect());
        faces.push(c.iter().rev().copied().collect());
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if !sides.contains(&(b, a)) {
                faces.push(vec![a, b, b + n, a + n]);
            }
        }
    }
    let faces = merge_flat(&positions, faces);
    (positions, faces)
}

/// Where a line of words lies: the lower left corner of its first letter, its directions and the letters' height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub right: V3,
    pub up: V3,
    pub normal: V3,
    pub height: f64,
}

fn one_line(text: &str, f: &Frame, mat: &str, color: &str, built: &mut HashMap<char, (Vec<V3>, Vec<Vec<u32>>)>) -> Mesh {
    let s = f.height / CELL_H;
    let mut m = Mesh::default();
    let mut x = 0.0;
    for ch in text.chars().flat_map(|c| c.to_uppercase()) {
        if ch == ' ' {
            x += SPACE;
            continue;
        }
        let lines = lines_of(ch);
        if !lines.is_empty() {
            let (pos, faces) = built.entry(ch).or_insert_with(|| glyph(&lines, width(ch)));
            let off = m.positions.len() as u32;
            m.positions.extend(pos.iter().map(|p| add(add(add(f.origin, mul(f.right, (x + HALF + p[0]) * s)), mul(f.up, (HALF + p[1]) * s)), mul(f.normal, p[2] * s))));
            m.faces.extend(faces.iter().map(|v| Face { v: v.iter().map(|i| i + off).collect(), mat: Some(mat.into()), color: Some(color.into()), extra: vec![] }));
        }
        x += ADVANCE + width(ch) - 2.0;
    }
    m
}

fn span(m: &Mesh, f: &Frame) -> (f64, f64) {
    m.positions.iter().map(|p| dot(sub(*p, f.origin), f.right)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)))
}

/// The words as one mesh: line under line (1.6 letter heights), each centred under the widest.
pub fn text_mesh(text: &str, f: &Frame, mat: &str, color: &str) -> Mesh {
    let mut built = HashMap::new();
    let mut lines: Vec<Mesh> = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| one_line(l, &Frame { origin: sub(f.origin, mul(f.up, f.height * 1.6 * i as f64)), ..*f }, mat, color, &mut built))
        .filter(|m| !m.faces.is_empty())
        .collect();
    let spans: Vec<(f64, f64)> = lines.iter().map(|m| span(m, f)).collect();
    let widest = spans.iter().map(|(a, b)| b - a).fold(0.0, f64::max);
    let mut out = Mesh::default();
    for (m, (a, b)) in lines.iter_mut().zip(spans) {
        m.translate(mul(f.right, (widest - (b - a)) / 2.0));
        out.append(m);
    }
    out
}

/// The frame moved so that the middle of the words is where its origin was (the letters' own height: an accent does not push
/// the line down).
pub fn centred(text: &str, f: &Frame) -> Frame {
    let (a, b) = span(&text_mesh(text, f, "", ""), f);
    let x = if b > a { (a + b) / 2.0 } else { 0.0 };
    let y = f.height * (0.5 - 0.8 * text.matches('\n').count() as f64);
    Frame { origin: sub(f.origin, add(mul(f.right, x), mul(f.up, y))), ..*f }
}

#[cfg(test)]
mod tests {
    use super::*;
    const F: Frame = Frame { origin: [0.0; 3], right: [1.0, 0.0, 0.0], up: [0.0, 1.0, 0.0], normal: [0.0, 0.0, 1.0], height: 5.0 };

    #[test]
    fn every_letter_is_a_closed_solid_inside_its_own_box() {
        for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,:!?-_+/'ÁÉÍÓÖŐÚÜŰ".chars() {
            let m = text_mesh(&c.to_string(), &F, "wood", "#fff");
            assert!(!m.faces.is_empty(), "{c}");
            assert!(crate::blade::closed(&m), "{c}: closed");
            let b = m.bounds();
            assert!(b.min[0] > -1e-6 && b.max[0] < width(accent(c).map(|a| a.0).unwrap_or(c)) + 1.0 + 1e-6, "{c}: nothing pokes out sideways {:?} {:?}", b.min, b.max);
            assert!((b.max[2] - 1.0).abs() < 1e-9 && b.min[2].abs() < 1e-9, "{c}: a stroke deep");
            if c.is_ascii_uppercase() {
                assert!((b.max[1] - 5.0).abs() < 1e-6, "{c}: 5 high");
            }
        }
    }
    #[test]
    fn the_middle_of_the_words_is_at_the_point() {
        for t in ["szia", "MW", "egy\nkettő"] {
            let b = text_mesh(t, &centred(t, &F), "", "").bounds();
            assert!(b.center[0].abs() < 1e-9, "{t}: {:?}", b.center);
        }
        let b = text_mesh("HE", &centred("HE", &F), "", "").bounds();
        assert!(b.center[1].abs() < 1e-9);
        assert!(text_mesh("  \n", &F, "", "").faces.is_empty());
    }
}
