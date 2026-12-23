// The middle form (formats.rs) -> spi3derr objects: one object a part, its foot (the middle of its bottom) at the origin, Y up,
// proportions kept. A textured face gets the texture's colour where it points (a plain face colour, the texture is not kept);
// an untextured face keeps its material as a palette entry named `<model>.<material>`, so two models' "wood" stay apart.
use super::formats::{hex, Model};
use super::png::{sample, Png};
use crate::math::V3;
use crate::mesh::{Face, Mesh};
use crate::scene::Material;
use std::collections::HashMap;

pub fn slug(s: &str) -> String {
    let s = s.to_lowercase();
    let s = match s.rfind('#') {
        Some(i) if s[i + 1..].chars().all(|c| c.is_ascii_digit()) && i + 1 < s.len() => s[..i].to_string(),
        _ => s,
    };
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let t = out.trim_matches('-').to_string();
    if t.is_empty() {
        "mat".into()
    } else {
        t
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub parts: usize,
    pub faces: usize,
    pub triangles: usize,
    pub vertices: usize,
    pub size: V3,
    pub textured: usize,
}

pub struct Native {
    pub palette: Vec<Material>,
    pub parts: Vec<(String, Mesh)>,
    pub stats: Stats,
}

fn r5(x: f64) -> f64 {
    (x * 1e5).round() / 1e5
}

fn mul_hex(h: &str, rgb: [u8; 4]) -> String {
    let c = crate::scene::hex_rgb(h);
    hex(c[0] as f64 / 255.0 * rgb[0] as f64 / 255.0, c[1] as f64 / 255.0 * rgb[1] as f64 / 255.0, c[2] as f64 / 255.0 * rgb[2] as f64 / 255.0)
}

/// `scale`: a factor; `height`: the wanted height instead.
pub fn to_native(model: &Model, prefix: &str, textures: &HashMap<String, Png>, scale: f64, height: Option<f64>) -> Result<Native, String> {
    let pre = slug(prefix);
    let mut used: Vec<(String, Material)> = vec![];
    let mut sampled: HashMap<String, String> = HashMap::new();
    let (mut tris, mut textured) = (0usize, 0usize);
    let mut parts: Vec<(String, Vec<V3>, Vec<Face>)> = vec![];
    for p in &model.parts {
        let mut faces = vec![];
        for f in &p.faces {
            let n = f.v.len();
            let v: Vec<u32> = (0..n).filter(|&i| f.v[i] != f.v[(i + n - 1) % n]).map(|i| f.v[i]).collect();
            let mut uniq = v.clone();
            uniq.sort();
            uniq.dedup();
            if uniq.len() < 3 {
                continue;
            }
            let m = model.material(&f.mat);
            let img = m.and_then(|m| m.texture.as_ref()).and_then(|t| textures.get(t));
            let face = match (img, &f.uv) {
                (Some(img), Some(uv)) if !uv.is_empty() => {
                    let u = uv.iter().map(|t| t[0]).sum::<f64>() / uv.len() as f64;
                    let w = uv.iter().map(|t| t[1]).sum::<f64>() / uv.len() as f64;
                    let key = format!("{}|{u:.4}|{w:.4}", f.mat);
                    let c = sampled.entry(key).or_insert_with(|| mul_hex(m.map(|m| m.color.as_str()).unwrap_or("#ffffff"), sample(img, u, w, model.flip_v))).clone();
                    textured += 1;
                    Face { v, mat: None, color: Some(c), extra: vec![] }
                }
                _ => match &f.color {
                    Some(c) => Face { v, mat: None, color: Some(c.clone()), extra: vec![] },
                    None => {
                        let name = format!("{pre}.{}", slug(&f.mat));
                        if !used.iter().any(|(k, _)| k == &f.mat) {
                            let d = super::formats::RawMat { color: "#c8c8c8".into(), ..Default::default() };
                            let m = m.unwrap_or(&d);
                            let mut mm = Material::new(&name, &m.color, m.metal, m.rough, m.alpha, m.emit);
                            mm.soft = 0.0;
                            used.push((f.mat.clone(), mm));
                        }
                        let color = used.iter().find(|(k, _)| k == &f.mat).map(|(_, m)| m.color.clone());
                        Face { v, mat: Some(name), color, extra: vec![] }
                    }
                },
            };
            tris += face.v.len() - 2;
            faces.push(face);
        }
        if !faces.is_empty() {
            parts.push((p.name.clone(), p.positions.clone(), faces));
        }
    }
    if parts.is_empty() {
        return Err("the model has no faces".into());
    }
    // only the points the faces use, part by part
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut compact = vec![];
    for (name, pos, faces) in parts {
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut positions: Vec<V3> = vec![];
        let mut out = vec![];
        for mut f in faces {
            let mut v = vec![];
            for i in f.v {
                let j = match map.get(&i) {
                    Some(&j) => j,
                    None => {
                        let q = *pos.get(i as usize).ok_or("a face points at a missing point")?;
                        if q.iter().any(|c| !c.is_finite()) {
                            return Err("a point is not a number".into());
                        }
                        for k in 0..3 {
                            lo[k] = lo[k].min(q[k]);
                            hi[k] = hi[k].max(q[k]);
                        }
                        positions.push(q);
                        let j = (positions.len() - 1) as u32;
                        map.insert(i, j);
                        j
                    }
                };
                v.push(j);
            }
            f.v = v;
            out.push(f);
        }
        compact.push((name, positions, out));
    }
    let size0 = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let s = match height {
        Some(h) if h > 0.0 && size0[1] > 0.0 => h / size0[1],
        _ if scale > 0.0 => scale,
        _ => 1.0,
    };
    let foot = [(lo[0] + hi[0]) / 2.0, lo[1], (lo[2] + hi[2]) / 2.0];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out = vec![];
    let (mut faces_n, mut verts_n) = (0, 0);
    for (name, positions, faces) in compact {
        let base = slug(&name);
        let n = seen.entry(base.clone()).or_insert(0);
        *n += 1;
        let name = if *n > 1 { format!("{base}-{n}") } else { base };
        faces_n += faces.len();
        verts_n += positions.len();
        let positions = positions.iter().map(|q| [r5((q[0] - foot[0]) * s), r5((q[1] - foot[1]) * s), r5((q[2] - foot[2]) * s)]).collect();
        out.push((name, Mesh { positions, faces, ..Default::default() }));
    }
    Ok(Native {
        palette: used.into_iter().map(|(_, m)| m).collect(),
        stats: Stats { parts: out.len(), faces: faces_n, triangles: tris, vertices: verts_n, size: [r5(size0[0] * s), r5(size0[1] * s), r5(size0[2] * s)], textured },
        parts: out,
    })
}
