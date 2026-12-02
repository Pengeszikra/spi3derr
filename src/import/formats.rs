// Geometry-only readers for /import: OBJ + MTL, glTF / GLB, STL, PLY (the same as Spider Paint's src/import/formats.js).
// Every reader gives the same middle form, a `Model`: parts (an OBJ's o / g, a glTF's nodes) with their points and polygons,
// and the materials by name (colour, alpha, metal, roughness, glow, the texture's file). Y is up (STL and PLY, usually Z-up,
// are turned). Polygons stay polygons. Texture coordinates are kept only to read a face's colour from its texture
// (convert.rs). Remote files are untrusted: the readers stop at LIMITS and answer an error on anything malformed.
use crate::json::{self, Json};
use crate::math::V3;
use std::collections::HashMap;

pub const MAX_BYTES: usize = 24 * 1024 * 1024;
pub const MAX_VERTICES: usize = 250_000;
pub const MAX_FACES: usize = 250_000;
pub const MAX_PARTS: usize = 2000;

#[derive(Clone, Debug, Default)]
pub struct RawFace {
    pub v: Vec<u32>,
    pub mat: String,
    pub uv: Option<Vec<[f64; 2]>>,
    pub color: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Part {
    pub name: String,
    pub positions: Vec<V3>,
    pub faces: Vec<RawFace>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawMat {
    pub color: String,
    pub alpha: f64,
    pub metal: f64,
    pub rough: f64,
    pub emit: f64,
    /// the texture's file name (OBJ) or `#<image index>` (glTF)
    pub texture: Option<String>,
}

impl Default for RawMat {
    fn default() -> RawMat {
        RawMat { color: "#cccccc".into(), alpha: 1.0, metal: 0.0, rough: 0.8, emit: 0.0, texture: None }
    }
}

/// A glTF image: its bytes (embedded) or its address (beside the file).
#[derive(Clone, Debug)]
pub enum Img {
    Bytes(Vec<u8>),
    Uri(String),
    None,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub parts: Vec<Part>,
    /// in the order they came
    pub materials: Vec<(String, RawMat)>,
    /// OBJ: the material libraries it names
    pub libs: Vec<String>,
    /// glTF: the images
    pub images: Vec<Img>,
    /// glTF: v runs down
    pub flip_v: bool,
}

impl Model {
    pub fn material(&self, name: &str) -> Option<&RawMat> {
        self.materials.iter().find(|(n, _)| n == name).map(|(_, m)| m)
    }
}

fn too_many(n: usize, max: usize, what: &str) -> Result<(), String> {
    if n > max {
        Err(format!("too many {what} ({n}, the limit is {max})"))
    } else {
        Ok(())
    }
}

pub fn hex(r: f64, g: f64, b: f64) -> String {
    let c = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(r), c(g), c(b))
}

fn num(s: &str) -> f64 {
    s.parse::<f64>().ok().filter(|x| x.is_finite()).unwrap_or(0.0)
}

// ---------------------------------------------------------------- MTL

pub fn parse_mtl(text: &str) -> Vec<(String, RawMat)> {
    let mut out: Vec<(String, RawMat)> = vec![];
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split_whitespace();
        let key = it.next().unwrap_or("").to_ascii_lowercase();
        let rest: Vec<&str> = it.collect();
        if key == "newmtl" {
            out.push((rest.join(" "), RawMat::default()));
            continue;
        }
        let Some((_, m)) = out.last_mut() else { continue };
        let n: Vec<f64> = rest.iter().map(|x| num(x)).collect();
        let first = n.first().copied();
        match key.as_str() {
            "kd" if n.len() >= 3 => m.color = hex(n[0], n[1], n[2]),
            "d" => m.alpha = first.unwrap_or(1.0).clamp(0.0, 1.0),
            "tr" => m.alpha = (1.0 - first.unwrap_or(0.0)).clamp(0.0, 1.0),
            "ke" if n.len() >= 3 => {
                let e = n[0].max(n[1]).max(n[2]);
                m.emit = if e > 0.05 { (e.min(5.0) * 100.0).round() / 100.0 } else { 0.0 };
            }
            "pm" => m.metal = first.unwrap_or(0.0).clamp(0.0, 1.0),
            "pr" => m.rough = first.unwrap_or(0.8).clamp(0.0, 1.0),
            "ns" => m.rough = ((1.0 - (first.unwrap_or(0.0).max(0.0) / 1000.0).sqrt()).clamp(0.05, 1.0) * 100.0).round() / 100.0,
            "map_kd" => m.texture = rest.iter().rev().find(|x| !x.starts_with('-')).map(|s| s.to_string()),
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------- OBJ

/// OBJ text -> the model; `mtl`: the texts of the material libraries it names (already read).
pub fn parse_obj(text: &str, mtl: &[String]) -> Result<Model, String> {
    if text.len() > MAX_BYTES {
        return Err("the file is too big".into());
    }
    let mut v: Vec<V3> = vec![];
    let mut vt: Vec<[f64; 2]> = vec![];
    let mut parts: Vec<(Part, HashMap<usize, u32>)> = vec![];
    let mut cur: Option<usize> = None;
    let mut mat = String::from("default");
    let mut pending = String::from("model");
    let mut libs = vec![];
    let mut faces = 0usize;
    // a part by name (the same name again is the same part, as the exporters mean it)
    let start = |parts: &mut Vec<(Part, HashMap<usize, u32>)>, cur: &mut Option<usize>, name: &str| -> Result<(), String> {
        if let Some(i) = parts.iter().position(|(p, _)| p.name == name) {
            *cur = Some(i);
            return Ok(());
        }
        if let Some(i) = *cur {
            if parts[i].0.faces.is_empty() {
                parts[i].0.name = name.to_string();
                return Ok(());
            }
        }
        parts.push((Part { name: name.to_string(), ..Default::default() }, HashMap::new()));
        *cur = Some(parts.len() - 1);
        too_many(parts.len(), MAX_PARTS, "parts")
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, rest) = match line.find(char::is_whitespace) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        match key {
            "v" => {
                let n: Vec<f64> = rest.split_whitespace().map(num).collect();
                v.push([n.first().copied().unwrap_or(0.0), n.get(1).copied().unwrap_or(0.0), n.get(2).copied().unwrap_or(0.0)]);
                too_many(v.len(), MAX_VERTICES, "vertices")?;
            }
            "vt" => {
                let n: Vec<f64> = rest.split_whitespace().map(num).collect();
                vt.push([n.first().copied().unwrap_or(0.0), n.get(1).copied().unwrap_or(0.0)]);
            }
            "o" | "g" => {
                if !rest.is_empty() {
                    pending = rest.to_string();
                }
                let has = cur.map(|i| !parts[i].0.faces.is_empty()).unwrap_or(false);
                if key == "o" || cur.is_none() || has {
                    start(&mut parts, &mut cur, &pending.clone())?;
                } else if let Some(i) = cur {
                    parts[i].0.name = pending.clone();
                }
            }
            "usemtl" => mat = if rest.is_empty() { "default".into() } else { rest.to_string() },
            "mtllib" => libs.push(rest.to_string()),
            "f" => {
                if cur.is_none() {
                    start(&mut parts, &mut cur, &pending.clone())?;
                }
                let i0 = cur.unwrap();
                let (part, map) = &mut parts[i0];
                let mut ids = vec![];
                let mut uvs = vec![];
                let mut all_uv = true;
                for tok in rest.split_whitespace() {
                    let mut sp = tok.split('/');
                    let a: i64 = sp.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                    if a == 0 {
                        continue;
                    }
                    let i = if a < 0 { v.len() as i64 + a } else { a - 1 };
                    if i < 0 || i as usize >= v.len() {
                        return Err("a face points at a missing vertex".into());
                    }
                    let i = i as usize;
                    let local = *map.entry(i).or_insert_with(|| {
                        part.positions.push(v[i]);
                        (part.positions.len() - 1) as u32
                    });
                    ids.push(local);
                    match sp.next().and_then(|s| s.parse::<i64>().ok()).filter(|t| *t != 0) {
                        Some(t) => {
                            let t = if t < 0 { vt.len() as i64 + t } else { t - 1 };
                            match vt.get(t.max(0) as usize) {
                                Some(uv) if t >= 0 => uvs.push(*uv),
                                _ => all_uv = false,
                            }
                        }
                        None => all_uv = false,
                    }
                }
                if ids.len() < 3 {
                    continue;
                }
                faces += 1;
                too_many(faces, MAX_FACES, "faces")?;
                part.faces.push(RawFace { v: ids, mat: mat.clone(), uv: if all_uv { Some(uvs) } else { None }, color: None });
            }
            _ => {}
        }
    }
    let mut materials = vec![];
    for t in mtl {
        for (n, m) in parse_mtl(t) {
            materials.retain(|(k, _): &(String, RawMat)| k != &n);
            materials.push((n, m));
        }
    }
    Ok(Model { parts: parts.into_iter().map(|(p, _)| p).filter(|p| !p.faces.is_empty()).collect(), materials, libs, images: vec![], flip_v: false })
}

// ---------------------------------------------------------------- STL

fn z_up(p: V3) -> V3 {
    [p[0], p[2], 0.0 - p[1]]
}

struct Welder {
    map: HashMap<[i64; 3], u32>,
    positions: Vec<V3>,
}

impl Welder {
    fn id(&mut self, q: V3) -> Result<u32, String> {
        let key = [(q[0] * 1e5).round() as i64, (q[1] * 1e5).round() as i64, (q[2] * 1e5).round() as i64];
        if let Some(&i) = self.map.get(&key) {
            return Ok(i);
        }
        self.positions.push(q);
        too_many(self.positions.len(), MAX_VERTICES, "vertices")?;
        let i = (self.positions.len() - 1) as u32;
        self.map.insert(key, i);
        Ok(i)
    }
}

fn grey() -> Vec<(String, RawMat)> {
    vec![("default".into(), RawMat { color: "#c8c8c8".into(), ..Default::default() })]
}

/// STL, binary or ASCII; Z-up turned to Y-up.
pub fn parse_stl(b: &[u8]) -> Result<Model, String> {
    if b.len() > MAX_BYTES {
        return Err("the file is too big".into());
    }
    let mut w = Welder { map: HashMap::new(), positions: vec![] };
    let mut faces = vec![];
    let add = |tri: [V3; 3], w: &mut Welder, faces: &mut Vec<RawFace>| -> Result<(), String> {
        let ids = [w.id(z_up(tri[0]))?, w.id(z_up(tri[1]))?, w.id(z_up(tri[2]))?];
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            faces.push(RawFace { v: ids.to_vec(), mat: "default".into(), ..Default::default() });
            too_many(faces.len(), MAX_FACES, "faces")?;
        }
        Ok(())
    };
    let count = if b.len() >= 84 { u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize } else { 0 };
    if b.len() >= 84 && 84 + count * 50 == b.len() {
        too_many(count, MAX_FACES, "faces")?;
        let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f64;
        for t in 0..count {
            let o = 84 + t * 50 + 12;
            let q = |k: usize| [f(o + k * 12), f(o + k * 12 + 4), f(o + k * 12 + 8)];
            add([q(0), q(1), q(2)], &mut w, &mut faces)?;
        }
    } else {
        let txt = String::from_utf8_lossy(b);
        if !txt.trim_start().starts_with("solid") {
            return Err("not an STL file".into());
        }
        let mut tri: Vec<V3> = vec![];
        for line in txt.lines() {
            let t = line.trim();
            if let Some(r) = t.strip_prefix("vertex") {
                let n: Vec<f64> = r.split_whitespace().map(num).collect();
                tri.push([n.first().copied().unwrap_or(0.0), n.get(1).copied().unwrap_or(0.0), n.get(2).copied().unwrap_or(0.0)]);
                if tri.len() == 3 {
                    add([tri[0], tri[1], tri[2]], &mut w, &mut faces)?;
                    tri.clear();
                }
            }
        }
    }
    Ok(Model { parts: vec![Part { name: "model".into(), positions: w.positions, faces }], materials: grey(), ..Default::default() })
}

// ---------------------------------------------------------------- PLY

/// PLY: ASCII, binary little or big endian; vertex colours become face colours; Z-up turned to Y-up.
pub fn parse_ply(b: &[u8]) -> Result<Model, String> {
    if b.len() > MAX_BYTES {
        return Err("the file is too big".into());
    }
    let head_len = b.len().min(65536);
    let head: String = b[..head_len].iter().map(|&c| c as char).collect(); // (one character a byte)
    let Some(end) = head.find("end_header").filter(|_| head.starts_with("ply")) else { return Err("not a PLY file".into()) };
    let mut at = end + 10;
    if b.get(at) == Some(&13) {
        at += 1;
    }
    if b.get(at) == Some(&10) {
        at += 1;
    }
    struct Prop {
        list: Option<String>,
        ty: String,
        name: String,
    }
    struct El {
        name: String,
        count: usize,
        props: Vec<Prop>,
    }
    let mut format = "ascii".to_string();
    let mut els: Vec<El> = vec![];
    for l in head[..end].lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.first().copied() {
            Some("format") => format = w.get(1).unwrap_or(&"ascii").to_string(),
            Some("element") => els.push(El { name: w.get(1).unwrap_or(&"").to_string(), count: w.get(2).and_then(|n| n.parse().ok()).unwrap_or(0), props: vec![] }),
            Some("property") => {
                if let Some(e) = els.last_mut() {
                    if w.get(1) == Some(&"list") {
                        e.props.push(Prop { list: Some(w.get(2).unwrap_or(&"uchar").to_string()), ty: w.get(3).unwrap_or(&"int").to_string(), name: w.get(4).unwrap_or(&"").to_string() });
                    } else {
                        e.props.push(Prop { list: None, ty: w.get(1).unwrap_or(&"float").to_string(), name: w.get(2).unwrap_or(&"").to_string() });
                    }
                }
            }
            _ => {}
        }
    }
    let nv = els.iter().find(|e| e.name == "vertex").map(|e| e.count).ok_or("the PLY has no vertices")?;
    too_many(nv, MAX_VERTICES, "vertices")?;
    too_many(els.iter().find(|e| e.name == "face").map(|e| e.count).unwrap_or(0), MAX_FACES, "faces")?;
    let ascii = format == "ascii";
    let le = format == "binary_little_endian";
    let toks: Vec<f64> = if ascii { String::from_utf8_lossy(&b[at..]).split_whitespace().map(num).collect() } else { vec![] };
    let mut k = 0usize;
    let mut o = at;
    let mut read = |ty: &str| -> Result<f64, String> {
        if ascii {
            let x = toks.get(k).copied().ok_or("the PLY data is cut short")?;
            k += 1;
            return Ok(x);
        }
        let size = match ty {
            "char" | "int8" | "uchar" | "uint8" => 1,
            "short" | "int16" | "ushort" | "uint16" => 2,
            "int" | "int32" | "uint" | "uint32" | "float" | "float32" => 4,
            "double" | "float64" => 8,
            _ => return Err(format!("PLY type {ty} not supported")),
        };
        if o + size > b.len() {
            return Err("the PLY data is cut short".into());
        }
        let s = &b[o..o + size];
        let mut a = [0u8; 8];
        a[..size].copy_from_slice(s);
        if !le {
            a[..size].reverse();
        }
        o += size;
        Ok(match ty {
            "char" | "int8" => a[0] as i8 as f64,
            "uchar" | "uint8" => a[0] as f64,
            "short" | "int16" => i16::from_le_bytes([a[0], a[1]]) as f64,
            "ushort" | "uint16" => u16::from_le_bytes([a[0], a[1]]) as f64,
            "int" | "int32" => i32::from_le_bytes([a[0], a[1], a[2], a[3]]) as f64,
            "uint" | "uint32" => u32::from_le_bytes([a[0], a[1], a[2], a[3]]) as f64,
            "float" | "float32" => f32::from_le_bytes([a[0], a[1], a[2], a[3]]) as f64,
            _ => f64::from_le_bytes(a),
        })
    };
    let mut positions = vec![];
    let mut colors: Vec<[f64; 3]> = vec![];
    let mut faces = vec![];
    for el in &els {
        for _ in 0..el.count {
            let mut rec: HashMap<&str, f64> = HashMap::new();
            let mut list: Vec<i64> = vec![];
            for p in &el.props {
                if let Some(ct) = &p.list {
                    let c = read(ct)? as usize;
                    if c > 64 {
                        return Err("a PLY face with too many corners".into());
                    }
                    let mut l = vec![];
                    for _ in 0..c {
                        l.push(read(&p.ty)? as i64);
                    }
                    if p.name == "vertex_indices" || p.name == "vertex_index" {
                        list = l;
                    }
                } else {
                    let x = read(&p.ty)?;
                    rec.insert(p.name.as_str(), x);
                }
            }
            if el.name == "vertex" {
                let q = [*rec.get("x").unwrap_or(&0.0), *rec.get("y").unwrap_or(&0.0), *rec.get("z").unwrap_or(&0.0)];
                positions.push(z_up(q));
                if let (Some(r), Some(g), Some(bb)) = (rec.get("red"), rec.get("green"), rec.get("blue")) {
                    let f = |c: f64| if c > 1.0 { c / 255.0 } else { c };
                    colors.push([f(*r), f(*g), f(*bb)]);
                }
            } else if el.name == "face" {
                if list.len() < 3 || list.iter().any(|&i| i < 0 || i as usize >= nv) {
                    continue;
                }
                let v: Vec<u32> = list.iter().map(|&i| i as u32).collect();
                let color = (!colors.is_empty()).then(|| {
                    let avg = |c: usize| v.iter().map(|&i| colors.get(i as usize).map(|x| x[c]).unwrap_or(0.8)).sum::<f64>() / v.len() as f64;
                    hex(avg(0), avg(1), avg(2))
                });
                faces.push(RawFace { v, mat: "default".into(), uv: None, color });
            }
        }
    }
    Ok(Model { parts: vec![Part { name: "model".into(), positions, faces }], materials: grey(), ..Default::default() })
}

// ---------------------------------------------------------------- glTF / GLB

/// A GLB -> (its JSON, its binary chunk).
pub fn split_glb(b: &[u8]) -> Result<(Json, Vec<u8>), String> {
    let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    if b.len() < 20 || u(0) != 0x4654_6c67 {
        return Err("not a GLB file".into());
    }
    let (mut o, mut j, mut bin) = (12usize, None, vec![]);
    while o + 8 <= b.len() {
        let (len, ty) = (u(o), u(o + 4));
        let end = (o + 8 + len).min(b.len());
        let chunk = &b[o + 8..end];
        if ty == 0x4E4F_534A {
            j = Some(json::parse(&String::from_utf8_lossy(chunk))?);
        } else if ty == 0x004E_4942 {
            bin = chunk.to_vec();
        }
        o += 8 + len + (4 - len % 4) % 4;
    }
    Ok((j.ok_or("the GLB has no JSON chunk")?, bin))
}

fn base64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter_map(val) {
        acc = (acc << 6) | c as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// A data: URI's bytes.
pub fn data_uri(uri: &str) -> Option<Vec<u8>> {
    let rest = uri.strip_prefix("data:")?;
    let (head, body) = rest.split_once(',')?;
    Some(if head.ends_with(";base64") { base64(body) } else { body.as_bytes().to_vec() })
}

type M4 = [f64; 16];
fn m4_mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            for k in 0..4 {
                o[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
            }
        }
    }
    o
}
fn trs(n: &Json) -> M4 {
    let m = n.get("matrix").arr();
    if m.len() == 16 {
        let mut o = [0.0; 16];
        for (i, x) in m.iter().enumerate() {
            o[i] = x.f(0.0);
        }
        return o;
    }
    let g = |k: &str, i: usize, d: f64| n.get(k).at(i).num().unwrap_or(d);
    let (tx, ty, tz) = (g("translation", 0, 0.0), g("translation", 1, 0.0), g("translation", 2, 0.0));
    let (x, y, z, w) = (g("rotation", 0, 0.0), g("rotation", 1, 0.0), g("rotation", 2, 0.0), g("rotation", 3, 1.0));
    let (sx, sy, sz) = (g("scale", 0, 1.0), g("scale", 1, 1.0), g("scale", 2, 1.0));
    [
        (1.0 - 2.0 * (y * y + z * z)) * sx, 2.0 * (x * y + z * w) * sx, 2.0 * (x * z - y * w) * sx, 0.0,
        2.0 * (x * y - z * w) * sy, (1.0 - 2.0 * (x * x + z * z)) * sy, 2.0 * (y * z + x * w) * sy, 0.0,
        2.0 * (x * z + y * w) * sz, 2.0 * (y * z - x * w) * sz, (1.0 - 2.0 * (x * x + y * y)) * sz, 0.0,
        tx, ty, tz, 1.0,
    ]
}
fn apply(m: &M4, p: &[f64]) -> V3 {
    let (x, y, z) = (p[0], p[1], p[2]);
    [m[0] * x + m[4] * y + m[8] * z + m[12], m[1] * x + m[5] * y + m[9] * z + m[13], m[2] * x + m[6] * y + m[10] * z + m[14]]
}
fn det3(m: &M4) -> f64 {
    m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2])
}

/// glTF JSON + its buffers -> the model. `bin`: the GLB chunk; `external`: the bytes of buffers with an address (fetched by
/// the caller), by buffer index. Materials name their texture `#<image index>`; the images' bytes or addresses are in `images`.
pub fn parse_gltf(j: &Json, bin: &[u8], external: &HashMap<usize, Vec<u8>>) -> Result<Model, String> {
    if j.get("extensionsRequired").arr().iter().any(|e| e.str().map(|s| { let s = s.to_lowercase(); s.contains("draco") || s.contains("meshopt") || s.contains("quantiz") }).unwrap_or(false)) {
        return Err("compressed glTF (Draco / meshopt) is not supported: pick an uncompressed variant".into());
    }
    let bufs: Vec<Vec<u8>> = j.get("buffers").arr().iter().enumerate().map(|(i, b)| match (external.get(&i), b.get("uri").str()) {
        (Some(x), _) => x.clone(),
        (None, Some(u)) => data_uri(u).unwrap_or_default(),
        (None, None) if i == 0 => bin.to_vec(),
        _ => vec![],
    }).collect();
    let view = |i: usize| -> Result<(&[u8], usize), String> {
        let bv = j.get("bufferViews").at(i);
        let buf = bufs.get(bv.get("buffer").f(0.0) as usize).ok_or("a glTF buffer is missing")?;
        let off = bv.get("byteOffset").f(0.0) as usize;
        let len = bv.get("byteLength").f(0.0) as usize;
        if off + len > buf.len() || len == 0 {
            return Err("a glTF buffer is missing or too short".into());
        }
        Ok((&buf[off..off + len], bv.get("byteStride").f(0.0) as usize))
    };
    let accessor = |i: usize| -> Result<Vec<Vec<f64>>, String> {
        let a = j.get("accessors").at(i);
        let count = a.get("count").f(0.0) as usize;
        too_many(count, MAX_VERTICES, "vertices")?;
        let n = match a.get("type").str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            _ => return Err("a glTF accessor type is not supported".into()),
        };
        let ct = a.get("componentType").f(0.0) as u32;
        let (cs, norm) = match ct {
            5120 | 5121 => (1, if ct == 5120 { 127.0 } else { 255.0 }),
            5122 | 5123 => (2, if ct == 5122 { 32767.0 } else { 65535.0 }),
            5125 => (4, 0.0),
            5126 => (4, 0.0),
            _ => return Err("a glTF component type is not supported".into()),
        };
        let Some(bvi) = a.get("bufferView").num() else { return Ok(vec![vec![0.0; n]; count]) };
        let (bytes, stride) = view(bvi as usize)?;
        let st = if stride > 0 { stride } else { cs * n };
        let off = a.get("byteOffset").f(0.0) as usize;
        let normalized = a.get("normalized").bool().unwrap_or(false);
        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            let mut row = Vec::with_capacity(n);
            for c in 0..n {
                let o = off + k * st + c * cs;
                if o + cs > bytes.len() {
                    return Err("a glTF accessor runs past its buffer".into());
                }
                let s = &bytes[o..o + cs];
                let mut x = match ct {
                    5120 => s[0] as i8 as f64,
                    5121 => s[0] as f64,
                    5122 => i16::from_le_bytes([s[0], s[1]]) as f64,
                    5123 => u16::from_le_bytes([s[0], s[1]]) as f64,
                    5125 => u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64,
                    _ => f32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64,
                };
                if normalized && norm > 0.0 {
                    x = (x / norm).max(-1.0);
                }
                row.push(x);
            }
            out.push(row);
        }
        Ok(out)
    };
    let mut materials: Vec<(String, RawMat)> = vec![("default".into(), RawMat { color: "#c8c8c8".into(), ..Default::default() })];
    let mut mat_name = |mi: Option<usize>| -> String {
        let Some(mi) = mi else { return "default".into() };
        let g = j.get("materials").at(mi);
        let name = format!("{}#{mi}", g.get("name").str().filter(|s| !s.is_empty()).unwrap_or("material"));
        if !materials.iter().any(|(n, _)| n == &name) {
            let pbr = g.get("pbrMetallicRoughness");
            let bc = |i: usize| pbr.get("baseColorFactor").at(i).num().unwrap_or(1.0);
            let e = (0..3).map(|i| g.get("emissiveFactor").at(i).f(0.0)).fold(0.0, f64::max);
            let strength = g.get("extensions").get("KHR_materials_emissive_strength").get("emissiveStrength").num().unwrap_or(1.0);
            let tex = pbr.get("baseColorTexture").get("index").num().and_then(|t| j.get("textures").at(t as usize).get("source").num());
            materials.push((
                name.clone(),
                RawMat {
                    color: hex(bc(0), bc(1), bc(2)),
                    alpha: if g.get("alphaMode").str() == Some("BLEND") { (bc(3) * 1000.0).round() / 1000.0 } else { 1.0 },
                    metal: pbr.get("metallicFactor").num().unwrap_or(1.0),
                    rough: pbr.get("roughnessFactor").num().unwrap_or(1.0),
                    emit: if e > 0.05 { ((e * strength).min(5.0) * 100.0).round() / 100.0 } else { 0.0 },
                    texture: tex.map(|t| format!("#{}", t as usize)),
                },
            ));
        }
        name
    };
    let mut parts = vec![];
    let mut face_count = 0usize;
    let nodes = j.get("nodes").arr();
    let mut stack: Vec<(usize, M4, usize)> = vec![];
    let roots: Vec<usize> = match j.get("scenes").at(j.get("scene").f(0.0) as usize).get("nodes").arr() {
        r if !r.is_empty() => r.iter().map(|x| x.f(0.0) as usize).collect(),
        _ => (0..nodes.len()).filter(|i| !nodes.iter().any(|n| n.get("children").arr().iter().any(|c| c.f(-1.0) as usize == *i))).collect(),
    };
    let ident: M4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    for r in roots.into_iter().rev() {
        stack.push((r, ident, 0));
    }
    while let Some((ni, parent, depth)) = stack.pop() {
        if depth > 64 {
            return Err("the glTF node tree is too deep".into());
        }
        let Some(node) = nodes.get(ni) else { continue };
        let m = m4_mul(&parent, &trs(node));
        if let Some(mi) = node.get("mesh").num() {
            let mesh = j.get("meshes").at(mi as usize);
            let flip = det3(&m) < 0.0;
            let mut part = Part { name: node.get("name").str().or(mesh.get("name").str()).map(String::from).unwrap_or(format!("mesh-{}", mi as usize)), ..Default::default() };
            for prim in mesh.get("primitives").arr() {
                let mode = prim.get("mode").f(4.0) as u32;
                let Some(pa) = prim.get("attributes").get("POSITION").num() else { continue };
                if ![4, 5, 6].contains(&mode) {
                    continue;
                }
                let pos = accessor(pa as usize)?;
                let uv = match prim.get("attributes").get("TEXCOORD_0").num() {
                    Some(t) => Some(accessor(t as usize)?),
                    None => None,
                };
                let idx: Vec<usize> = match prim.get("indices").num() {
                    Some(ii) => accessor(ii as usize)?.iter().map(|r| r[0] as usize).collect(),
                    None => (0..pos.len()).collect(),
                };
                let base = part.positions.len() as u32;
                for q in &pos {
                    part.positions.push(apply(&m, q));
                }
                too_many(part.positions.len(), MAX_VERTICES, "vertices")?;
                let mat = mat_name(prim.get("material").num().map(|x| x as usize));
                let mut tris: Vec<[usize; 3]> = vec![];
                match mode {
                    4 => idx.chunks_exact(3).for_each(|t| tris.push([t[0], t[1], t[2]])),
                    5 => (0..idx.len().saturating_sub(2)).for_each(|i| tris.push(if i % 2 == 1 { [idx[i + 1], idx[i], idx[i + 2]] } else { [idx[i], idx[i + 1], idx[i + 2]] })),
                    _ => (1..idx.len().saturating_sub(1)).for_each(|i| tris.push([idx[0], idx[i], idx[i + 1]])),
                }
                for t in tris {
                    if t.iter().any(|&i| i >= pos.len()) || t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
                        continue;
                    }
                    let ids = if flip { [t[0], t[2], t[1]] } else { t };
                    part.faces.push(RawFace {
                        v: ids.iter().map(|&i| base + i as u32).collect(),
                        mat: mat.clone(),
                        uv: uv.as_ref().map(|u| ids.iter().map(|&i| [u[i][0], u[i].get(1).copied().unwrap_or(0.0)]).collect()),
                        color: None,
                    });
                    face_count += 1;
                    too_many(face_count, MAX_FACES, "faces")?;
                }
            }
            if !part.faces.is_empty() {
                parts.push(part);
                too_many(parts.len(), MAX_PARTS, "parts")?;
            }
        }
        for c in node.get("children").arr().iter().rev() {
            stack.push((c.f(0.0) as usize, m, depth + 1));
        }
    }
    let images = j.get("images").arr().iter().map(|img| {
        if let Some(bv) = img.get("bufferView").num() {
            return view(bv as usize).map(|(b, _)| Img::Bytes(b.to_vec())).unwrap_or(Img::None);
        }
        match img.get("uri").str() {
            Some(u) => match data_uri(u) {
                Some(b) => Img::Bytes(b),
                None => Img::Uri(u.to_string()),
            },
            None => Img::None,
        }
    }).collect();
    Ok(Model { parts, materials, libs: vec![], images, flip_v: true })
}

/// The format by the file name (or the first bytes).
pub fn format_of(name: &str, bytes: &[u8]) -> Option<&'static str> {
    let path = name.split(['?', '#']).next().unwrap_or("");
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    for f in ["obj", "gltf", "glb", "stl", "ply"] {
        if ext == f {
            return Some(f);
        }
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(64)]).to_string();
    if head.starts_with("glTF") {
        Some("glb")
    } else if head.starts_with("ply") {
        Some("ply")
    } else if head.trim_start().starts_with('{') {
        Some("gltf")
    } else if head.trim_start().starts_with("solid") {
        Some("stl")
    } else if head.lines().any(|l| l.starts_with("v ") || l.starts_with("o ") || l.starts_with("g ") || l.starts_with("mtllib") || l.starts_with('#')) {
        Some("obj")
    } else {
        None
    }
}
