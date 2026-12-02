// Protein Data Bank (PDB format) -> spi3derr objects: the real atom coordinates as spheres (CPK colours, sizes from the
// element; one object an element, as spi3derr keeps no instances), and the bonds as thin prisms in two objects: the ones the
// file states (CONECT) and the ones worked out from covalent radii, each with its own material. 1 unit = 1 nm by default
// (0.1 a Å); the molecule's foot is at the origin. The same reading as Spider Paint's src/import/pdb.js.
use crate::math::V3;
use crate::mesh::{Face, Mesh};
use crate::scene::{Material, Object};
use std::collections::{HashMap, HashSet};

const MAX_ATOMS: usize = 60_000;

fn el(e: &str) -> (&'static str, f64, f64) {
    match e {
        "H" => ("#f0f0f0", 0.31, 1.2),
        "C" => ("#909090", 0.76, 1.7),
        "N" => ("#3050f8", 0.71, 1.55),
        "O" => ("#ff0d0d", 0.66, 1.52),
        "P" => ("#ff8000", 1.07, 1.8),
        "S" => ("#ffff30", 1.05, 1.8),
        "FE" => ("#e06633", 1.32, 2.0),
        "MG" => ("#8aff00", 1.41, 1.73),
        "ZN" => ("#7d80b0", 1.22, 1.39),
        "CA" => ("#3dff00", 1.76, 2.31),
        "NA" => ("#ab5cf2", 1.66, 2.27),
        "K" => ("#8f40d4", 2.03, 2.75),
        "CL" => ("#1ff01f", 1.02, 1.75),
        "CU" => ("#c88033", 1.32, 1.4),
        "MN" => ("#9c7ac7", 1.39, 2.0),
        "SE" => ("#ffa100", 1.2, 1.9),
        "F" => ("#90e050", 0.57, 1.47),
        "BR" => ("#a62929", 1.2, 1.85),
        "I" => ("#940094", 1.39, 1.98),
        "CO" => ("#f090a0", 1.26, 2.0),
        "NI" => ("#50d050", 1.24, 1.63),
        _ => ("#ff1493", 1.2, 1.8),
    }
}

#[derive(Clone, Debug)]
pub struct Atom {
    pub serial: i64,
    pub name: String,
    pub res: String,
    pub chain: String,
    pub het: bool,
    pub el: String,
    pub at: V3,
}

pub struct Pdb {
    pub atoms: Vec<Atom>,
    /// the CONECT bonds, by atom index
    pub bonds: Vec<(usize, usize)>,
    pub title: String,
}

fn field(l: &str, a: usize, b: usize) -> &str {
    l.get(a..b.min(l.len())).unwrap_or("").trim()
}

/// The first model only, the first alternate location, water left out unless asked.
pub fn parse(text: &str, water: bool) -> Result<Pdb, String> {
    if text.len() > super::formats::MAX_BYTES {
        return Err("the file is too big".into());
    }
    let (mut atoms, mut by_serial, mut conect) = (vec![], HashMap::new(), vec![]);
    let (mut title, mut models) = (String::new(), 0);
    for line in text.lines() {
        let rec = field(line, 0, 6);
        match rec {
            "TITLE" => {
                title.push(' ');
                title.push_str(field(line, 10, 80));
            }
            "MODEL" => {
                models += 1;
                if models > 1 {
                    break;
                }
            }
            "ENDMDL" => break,
            "ATOM" | "HETATM" => {
                let alt = line.as_bytes().get(16).copied().unwrap_or(b' ');
                if alt != b' ' && alt != b'A' {
                    continue;
                }
                let res = field(line, 17, 20).to_string();
                if !water && (res == "HOH" || res == "WAT") {
                    continue;
                }
                let (x, y, z) = (field(line, 30, 38).parse::<f64>(), field(line, 38, 46).parse::<f64>(), field(line, 46, 54).parse::<f64>());
                let (Ok(x), Ok(y), Ok(z)) = (x, y, z) else { continue };
                let name = field(line, 12, 16).to_string();
                let mut e = field(line, 76, 78).to_uppercase();
                if e.is_empty() {
                    let letters: String = name.chars().filter(|c| c.is_ascii_alphabetic()).collect();
                    let two = rec == "HETATM" && ["FE", "MG", "ZN", "CA", "NA", "CL", "CU", "MN", "SE", "BR"].iter().any(|p| letters.to_uppercase().starts_with(p));
                    e = letters.chars().take(if two { 2 } else { 1 }).collect::<String>().to_uppercase();
                }
                let serial = field(line, 6, 11).parse::<i64>().unwrap_or(-1);
                by_serial.insert(serial, atoms.len());
                atoms.push(Atom { serial, name, res, chain: { let c = field(line, 21, 22); if c.is_empty() { "_".into() } else { c.to_string() } }, het: rec == "HETATM", el: e, at: [x, y, z] });
                if atoms.len() > MAX_ATOMS {
                    return Err("too many atoms".into());
                }
            }
            "CONECT" => {
                let a = field(line, 6, 11).parse::<i64>().unwrap_or(0);
                for k in [11, 16, 21, 26] {
                    if let Ok(b) = field(line, k, k + 5).parse::<i64>() {
                        if b != 0 && a != b {
                            conect.push((a.min(b), a.max(b)));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if atoms.is_empty() {
        return Err("no atoms in the file".into());
    }
    let mut seen = HashSet::new();
    let mut bonds = vec![];
    for (a, b) in conect {
        if let (Some(&i), Some(&j)) = (by_serial.get(&a), by_serial.get(&b)) {
            if seen.insert((i, j)) {
                bonds.push((i, j));
            }
        }
    }
    Ok(Pdb { atoms, bonds, title: title.split_whitespace().collect::<Vec<_>>().join(" ") })
}

/// Bonds from distance (covalent radii + 0.45 Å), not the stated ones; a grid keeps it fast.
pub fn infer_bonds(atoms: &[Atom], stated: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let have: HashSet<(usize, usize)> = stated.iter().map(|&(i, j)| (i.min(j), i.max(j))).collect();
    let cell = 2.4;
    let key = |p: V3| [(p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64, (p[2] / cell).floor() as i64];
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, a) in atoms.iter().enumerate() {
        grid.entry(key(a.at)).or_default().push(i);
    }
    let mut out = vec![];
    for (i, a) in atoms.iter().enumerate() {
        let c = key(a.at);
        let ra = el(&a.el).1;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &j in grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]).map(|v| v.as_slice()).unwrap_or(&[]) {
                        if j <= i {
                            continue;
                        }
                        let b = &atoms[j];
                        if (a.el == "H" && b.el == "H") || (a.chain != b.chain && !a.het && !b.het) {
                            continue;
                        }
                        let d = ((a.at[0] - b.at[0]).powi(2) + (a.at[1] - b.at[1]).powi(2) + (a.at[2] - b.at[2]).powi(2)).sqrt();
                        if d > 0.4 && d < ra + el(&b.el).1 + 0.45 && !have.contains(&(i, j)) {
                            out.push((i, j));
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out
}

/// An icosahedron (20 faces), once subdivided (80) when `fine`; a unit sphere.
fn sphere(fine: bool) -> (Vec<V3>, Vec<[u32; 3]>) {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let mut pos: Vec<V3> = vec![[-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t], [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0]];
    let mut faces: Vec<[u32; 3]> = vec![[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
    if fine {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut half = |a: u32, b: u32, pos: &mut Vec<V3>| -> u32 {
            *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                let (p, q) = (pos[a as usize], pos[b as usize]);
                pos.push([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, (p[2] + q[2]) / 2.0]);
                (pos.len() - 1) as u32
            })
        };
        let mut next = vec![];
        for [a, b, c] in faces {
            let (ab, bc, ca) = (half(a, b, &mut pos), half(b, c, &mut pos), half(c, a, &mut pos));
            next.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        faces = next;
    }
    let pos = pos.iter().map(|q| { let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt(); [q[0] / l, q[1] / l, q[2] / l] }).collect();
    (pos, faces)
}

fn r5(x: f64) -> f64 {
    (x * 1e5).round() / 1e5
}

/// A six-sided prism from a to b (no caps: the atoms hide its ends), added to `m`.
fn stick(m: &mut Mesh, a: V3, b: V3, r: f64, mat: &str, color: &str) {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if l < 1e-9 {
        return;
    }
    let u = [d[0] / l, d[1] / l, d[2] / l];
    let p = if u[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let s = crate::math::norm(crate::math::cross(u, p));
    let t = crate::math::cross(u, s);
    let base = m.positions.len() as u32;
    for k in 0..6 {
        let ang = k as f64 / 6.0 * std::f64::consts::TAU;
        let (c, sn) = (ang.cos() * r, ang.sin() * r);
        let off = [s[0] * c + t[0] * sn, s[1] * c + t[1] * sn, s[2] * c + t[2] * sn];
        m.positions.push([r5(a[0] + off[0]), r5(a[1] + off[1]), r5(a[2] + off[2])]);
        m.positions.push([r5(b[0] + off[0]), r5(b[1] + off[1]), r5(b[2] + off[2])]);
    }
    for k in 0..6u32 {
        let k2 = (k + 1) % 6;
        m.faces.push(Face { v: vec![base + k * 2, base + k2 * 2, base + k2 * 2 + 1, base + k * 2 + 1], mat: Some(mat.into()), color: Some(color.into()), extra: vec![] });
    }
}

pub struct Molecule {
    pub objects: Vec<Object>,
    pub palette: Vec<Material>,
    pub title: String,
    pub atoms: usize,
    pub stated: usize,
    pub inferred: usize,
}

/// The objects of an entry: `<id>.<element>` (its atoms), `<id>.bonds-stated`, `<id>.bonds-inferred`; all in the group
/// `pdb-<id>`; `scale`: scene units a Å (0.1: 1 unit = 1 nm).
pub fn molecule(text: &str, id: &str, scale: f64, water: bool, asset: &crate::json::Json) -> Result<Molecule, String> {
    let p = parse(text, water)?;
    let inferred = infer_bonds(&p.atoms, &p.bonds);
    let ball = |e: &str| el(e).2 * 0.25;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for a in &p.atoms {
        for k in 0..3 {
            lo[k] = lo[k].min(a.at[k]);
            hi[k] = hi[k].max(a.at[k]);
        }
    }
    let min_r = p.atoms.iter().map(|a| ball(&a.el)).fold(f64::INFINITY, f64::min);
    let centre = [(lo[0] + hi[0]) / 2.0, lo[1] - min_r, (lo[2] + hi[2]) / 2.0];
    let place = |q: V3| [r5((q[0] - centre[0]) * scale), r5((q[1] - centre[1]) * scale), r5((q[2] - centre[2]) * scale)];
    let (spos, sfaces) = sphere(p.atoms.len() <= 1500);
    let group = crate::json::Json::str_of(&format!("pdb-{id}"));
    let extra = |o: &mut Object| {
        o.extra.push(("group".into(), group.clone()));
        o.extra.push(("asset".into(), asset.clone()));
    };
    let mut palette = vec![];
    let mut objects = vec![];
    let mut els: Vec<String> = vec![];
    for a in &p.atoms {
        if !els.contains(&a.el) {
            els.push(a.el.clone());
        }
    }
    for e in &els {
        let (color, _, _) = el(e);
        let mat = format!("pdb.{}", e.to_lowercase());
        palette.push(Material::new(&mat, color, 0.0, 0.45, 1.0, 0.0));
        let r = ball(e) * scale;
        let mut m = Mesh::default();
        for a in p.atoms.iter().filter(|a| &a.el == e) {
            let c = place(a.at);
            let base = m.positions.len() as u32;
            m.positions.extend(spos.iter().map(|q| [r5(c[0] + q[0] * r), r5(c[1] + q[1] * r), r5(c[2] + q[2] * r)]));
            m.faces.extend(sfaces.iter().map(|f| Face { v: f.iter().map(|i| base + i).collect(), mat: Some(mat.clone()), color: Some(color.into()), extra: vec![] }));
        }
        let mut o = Object::new(&format!("{id}.{e}"), m);
        extra(&mut o);
        objects.push(o);
    }
    palette.push(Material::new("pdb.bond", "#d8d0c0", 0.0, 0.6, 1.0, 0.0));
    palette.push(Material::new("pdb.bond-inferred", "#7a8a96", 0.0, 0.7, 1.0, 0.0));
    for (list, mat, color, name) in [(&p.bonds, "pdb.bond", "#d8d0c0", "bonds-stated"), (&inferred, "pdb.bond-inferred", "#7a8a96", "bonds-inferred")] {
        if list.is_empty() {
            continue;
        }
        let mut m = Mesh::default();
        for &(i, j) in list.iter() {
            stick(&mut m, place(p.atoms[i].at), place(p.atoms[j].at), 0.12 * scale, mat, color);
        }
        let mut o = Object::new(&format!("{id}.{name}"), m);
        extra(&mut o);
        objects.push(o);
    }
    Ok(Molecule { objects, palette, title: p.title, atoms: p.atoms.len(), stated: p.bonds.len(), inferred: inferred.len() })
}
