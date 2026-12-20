// --pack: a 3Draft scene file (v1 / v2) rewritten in the compact form (version 3, spider-paint's src/scene-pack.js), as JSON,
// so nothing the program itself does not know is lost (prototypes stay prototypes, other materials' keys, a mesh's edges and
// points, everything): only the meshes change.
//
//   spi3derr --pack FILE.3draft | DIR … [--to DIR]
//
// A file is rewritten where it is (a folder: every .3draft and .scene.json in it); --to DIR writes the packed files there
// instead. A file that is not a 3Draft scene, or is v3 already, is left alone. Each line of the report: before -> after.
use crate::json::{self, Json};
use std::path::{Path, PathBuf};

// about a millionth of the mesh's extent (at least whole units)
fn decimals(pos: &[[f64; 3]]) -> i32 {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in pos {
        for &c in p {
            if c.is_finite() {
                lo = lo.min(c);
                hi = hi.max(c);
            }
        }
    }
    let extent = if (hi - lo).is_finite() && hi > lo { hi - lo } else { 1.0 };
    (6.0 - extent.log10()).ceil().clamp(0.0, 9.0) as i32
}

/// one mesh (as JSON) -> v3; `colors`: each material's colour in the file's palette. A mesh that is not v1-shaped stays as it is.
pub fn pack_mesh(m: &Json, colors: &[(String, String)]) -> Json {
    let (Json::Arr(positions), Json::Arr(faces)) = (m.get("positions"), m.get("faces")) else { return m.clone() };
    if !m.get("pos").is_null() {
        return m.clone();
    }
    let pts: Vec<[f64; 3]> = positions.iter().map(|p| [p.at(0).f(0.0), p.at(1).f(0.0), p.at(2).f(0.0)]).collect();
    let k = 10f64.powi(decimals(&pts));
    let round = |c: f64| {
        let r = (c * k).round() / k;
        if r == 0.0 { 0.0 } else { r }
    };
    let pos = Json::Arr(pts.iter().flat_map(|p| p.iter().map(|&c| Json::Num(round(c)))).collect());
    let mut mats: Vec<String> = vec![];
    let mut runs: Vec<(i64, usize)> = vec![];
    let (mut fc, mut fx, mut out) = (vec![], vec![], vec![]);
    for (i, f) in faces.iter().enumerate() {
        let mat = f.get("mat").str().map(String::from);
        let mi = match &mat {
            Some(name) => match mats.iter().position(|x| x == name) {
                Some(p) => p as i64,
                None => {
                    mats.push(name.clone());
                    (mats.len() - 1) as i64
                }
            },
            None => -1,
        };
        match runs.last_mut() {
            Some((r, n)) if *r == mi => *n += 1,
            _ => runs.push((mi, 1)),
        }
        let own = mat.as_ref().and_then(|name| colors.iter().find(|(n, _)| n == name).map(|(_, c)| c.as_str()));
        match (f.get("color"), own) {
            (Json::Null, Some(_)) => fc.push((i.to_string(), Json::Null)), // (no colour on the face: none comes back)
            (Json::Null, None) => {}
            (c, o) if c.str() != o => fc.push((i.to_string(), c.clone())),
            _ => {}
        }
        let extra: Vec<(String, Json)> = f.obj().iter().filter(|(k, _)| k != "v" && k != "mat" && k != "color").cloned().collect();
        if !extra.is_empty() {
            fx.push((i.to_string(), Json::Obj(extra)));
        }
        out.push(f.get("v").clone());
    }
    let mut kv: Vec<(String, Json)> = vec![("pos".into(), pos), ("faces".into(), Json::Arr(out))];
    if !mats.is_empty() {
        kv.push(("mats".into(), Json::Arr(mats.iter().map(|m| Json::str_of(m)).collect())));
    }
    kv.push(("faceMats".into(), Json::Arr(runs.iter().flat_map(|&(m, n)| [Json::Num(m as f64), Json::Num(n as f64)]).collect())));
    if !fc.is_empty() {
        kv.push(("faceColors".into(), Json::Obj(fc)));
    }
    if !fx.is_empty() {
        kv.push(("faceExtra".into(), Json::Obj(fx)));
    }
    // the mesh's other keys (edges, points, …) as they were
    kv.extend(m.obj().iter().filter(|(k, _)| k != "positions" && k != "faces").cloned());
    Json::Obj(kv)
}

/// a scene file (v1 / v2) -> v3; None: not a 3Draft scene, or v3 already
pub fn pack_scene(s: &Json) -> Option<Json> {
    if s.get("format").str() != Some("3draft-scene") || s.get("version").num() == Some(3.0) {
        return None;
    }
    let colors: Vec<(String, String)> = s.get("palette").arr().iter().filter_map(|m| Some((m.get("name").str()?.to_string(), m.get("color").str()?.to_string()))).collect();
    let mut out = vec![];
    for (k, v) in s.obj() {
        let nv = match k.as_str() {
            "version" => Json::Num(3.0),
            "objects" => Json::Arr(v.arr().iter().map(|o| match o {
                Json::Obj(kv) => Json::Obj(kv.iter().map(|(k, x)| (k.clone(), if k == "mesh" { pack_mesh(x, &colors) } else { x.clone() })).collect()),
                x => x.clone(),
            }).collect()),
            "prototypes" => Json::Obj(v.obj().iter().map(|(name, p)| {
                let p2 = match p {
                    Json::Obj(kv) => Json::Obj(kv.iter().map(|(k, x)| (k.clone(), if k == "lods" { Json::Arr(x.arr().iter().map(|l| pack_mesh(l, &colors)).collect()) } else { x.clone() })).collect()),
                    x => x.clone(),
                };
                (name.clone(), p2)
            }).collect()),
            _ => v.clone(),
        };
        out.push((k.clone(), nv));
    }
    if !out.iter().any(|(k, _)| k == "version") {
        out.insert(1.min(out.len()), ("version".into(), Json::Num(3.0)));
    }
    Some(Json::Obj(out))
}

fn files_of(p: &Path) -> Vec<PathBuf> {
    if p.is_dir() {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
        v.retain(|f| f.is_file() && f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".3draft") || n.ends_with(".scene.json")));
        v.sort();
        v
    } else {
        vec![p.to_path_buf()]
    }
}

/// `spi3derr --pack FILE | DIR … [--to DIR]` -> the exit code (1: something could not be read or written)
pub fn run(args: &[String]) -> i32 {
    let to = args.iter().position(|a| a == "--to").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let skip = args.iter().position(|a| a == "--to").map(|i| i + 1);
    let inputs: Vec<&String> = args.iter().enumerate().filter(|(i, a)| !a.starts_with("--") && Some(*i) != skip).map(|(_, a)| a).collect();
    if inputs.is_empty() {
        eprintln!("spi3derr --pack FILE.3draft | DIR … [--to DIR]   (v1 / v2 scene files rewritten in the compact v3 form)");
        return 2;
    }
    if let Some(d) = &to {
        if let Err(e) = std::fs::create_dir_all(d) {
            eprintln!("--to {}: {e}", d.display());
            return 1;
        }
    }
    let (mut bad, mut before, mut after) = (0, 0usize, 0usize);
    for f in inputs.iter().flat_map(|a| files_of(Path::new(a))) {
        let text = match std::fs::read_to_string(&f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{}: {e}", f.display());
                bad += 1;
                continue;
            }
        };
        let Ok(j) = json::parse(&text) else {
            eprintln!("{}: not JSON, left alone", f.display());
            continue;
        };
        let Some(p) = pack_scene(&j) else {
            println!("{}: {} (left alone)", f.display(), if j.get("version").num() == Some(3.0) { "v3 already" } else { "not a 3Draft scene" });
            continue;
        };
        let out = json::stringify(&p, false);
        let dest = match &to {
            Some(d) => d.join(f.file_name().unwrap_or_default()),
            None => f.clone(),
        };
        // (written beside it first, then moved over it: a failed write never leaves half a file)
        let tmp = dest.with_extension("pack-tmp");
        if let Err(e) = std::fs::write(&tmp, &out).and_then(|_| std::fs::rename(&tmp, &dest)) {
            eprintln!("{}: {e}", dest.display());
            let _ = std::fs::remove_file(&tmp);
            bad += 1;
            continue;
        }
        before += text.len();
        after += out.len();
        println!("{}: {} kB -> {} kB ({}%)", dest.display(), text.len() / 1024, out.len() / 1024, out.len() * 100 / text.len().max(1));
    }
    if before > 0 {
        println!("all: {} kB -> {} kB ({}%)", before / 1024, after / 1024, after * 100 / before);
    }
    i32::from(bad > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_like_spider_paint_and_keeps_what_it_does_not_know() {
        let v1 = json::parse(r##"{"format":"3draft-scene","version":2,"name":"t","palette":[{"name":"snow","color":"#f4f6f8","thick":0.05},{"name":"rock","color":"#6b6f76"}],
          "prototypes":{"stone":{"halo":false,"lods":[{"positions":[[0,0,0],[1,0,0],[0,1,0]],"faces":[{"v":[0,1,2],"mat":"rock","color":"#6b6f76"}]}]}},
          "objects":[{"name":"a","mesh":{"positions":[[0,0,0],[1.0000000000000002,0,0],[1,1,0.30000000000000004],[0,1,0]],
            "faces":[{"v":[0,1,2],"mat":"snow","color":"#f4f6f8"},{"v":[0,2,3],"mat":"snow","color":"#f4f6f8"},{"v":[3,2,0],"mat":"rock","color":"#ff0000"},{"v":[1,3,2],"mat":"rock"},{"v":[0,3,1],"color":"#00ff00","smooth":true}],
            "edges":[{"v":[0,1],"mat":"rock"}]}},{"name":"s","proto":"stone","at":[2,0,0],"scale":1}],"view":{"studio":true}}"##).unwrap();
        let p = pack_scene(&v1).unwrap();
        assert_eq!(p.get("version").num(), Some(3.0));
        let m = p.get("objects").at(0).get("mesh");
        assert_eq!(json::stringify(m.get("mats"), false), r#"["snow","rock"]"#);
        assert_eq!(json::stringify(m.get("faceMats"), false), "[0,2,1,2,-1,1]");
        assert_eq!(json::stringify(m.get("faceColors"), false), r##"{"2":"#ff0000","3":null,"4":"#00ff00"}"##);
        assert_eq!(json::stringify(m.get("faceExtra"), false), r#"{"4":{"smooth":true}}"#);
        assert_eq!(json::stringify(m.get("pos"), false), "[0,0,0,1,0,0,1,1,0.3,0,1,0]");
        assert_eq!(json::stringify(m.get("edges"), false), r#"[{"v":[0,1],"mat":"rock"}]"#, "the mesh's other keys stay");
        assert!(!p.get("prototypes").get("stone").get("lods").at(0).get("pos").is_null(), "prototypes packed, kept as prototypes");
        assert_eq!(p.get("objects").at(1).get("proto").str(), Some("stone"));
        assert_eq!(p.get("palette").at(0).get("thick").num(), Some(0.05), "material keys it does not know stay");
        assert_eq!(p.get("view").get("studio").bool(), Some(true));
        assert!(pack_scene(&p).is_none(), "v3 already: left alone");
        // and the program reads it back as it was
        let sc = crate::scene::Scene::from_json(&p, "t").unwrap();
        let f = &sc.objects[0].mesh.faces;
        assert_eq!(f[0].color.as_deref(), Some("#f4f6f8"));
        assert_eq!(f[2].color.as_deref(), Some("#ff0000"));
        assert_eq!(f[3].color, None);
        assert_eq!(f[4].mat, None);
    }
}
