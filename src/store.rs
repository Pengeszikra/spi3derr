// The store: a library of models that outlives the program (spider-paint's store was a second scene in the page and
// lost what was not saved; here it is a folder of files, one model a file).
//
//   <store dir>/index.json      the entries: id, name, tags, faces, size, when added, how often used
//   <store dir>/<id>.3draft     the model: a 3Draft scene file (one or more objects, its foot at the origin)
//
// The dir: $SPI3DERR_STORE, else $XDG_DATA_HOME/spi3derr/store, else ~/.local/share/spi3derr/store.
// - An id is the hash of the model's content, so the same model is kept once (adding it again only says where it is);
//   a new model under a name in use gets "name 2".
// - Files are written whole to a temporary name, then renamed: a crash leaves the old file, never half of one.
// - index.json is a cache: a model file it does not list is taken back in, an entry whose file is gone is dropped.
// - The model library (3draft-models, library.rs) shows here too, as `lib:<name>` entries: built in like the stock,
//   fetched when chosen, then kept in the library's cache.
// - Built in: the timber stock of spider-paint's store (lath, board, plank, beam, plywood) and a few solids; they are
//   not files and cannot be removed.
use crate::json::{self, Json};
use crate::math::*;
use crate::mesh::Mesh;
use crate::scene::{Material, Object, Scene};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
    pub faces: usize,
    pub size: V3,
    /// seconds since 1970
    pub added: u64,
    pub used: u64,
    /// built in (not a file)
    pub stock: bool,
}

pub struct Store {
    pub dir: Option<PathBuf>,
    pub items: Vec<Item>,
    /// the model library's scenes behind the `lib:` items
    pub library: Vec<crate::library::Entry>,
    /// the last error writing the store (shown once)
    pub warn: Option<String>,
}

pub fn default_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("SPI3DERR_STORE") {
        if !d.is_empty() {
            return Some(PathBuf::from(d));
        }
    }
    if let Ok(d) = std::env::var("XDG_DATA_HOME") {
        if !d.is_empty() {
            return Some(Path::new(&d).join("spi3derr/store"));
        }
    }
    std::env::var("HOME").ok().filter(|h| !h.is_empty()).map(|h| Path::new(&h).join(".local/share/spi3derr/store"))
}

/// FNV-1a, 64 bits, as 16 hex digits.
pub fn hash(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

fn fold(s: &str) -> String {
    s.to_lowercase()
}

/// The built-in stock: (name, tags, size [x, y, z] in metres, material).
const STOCK: &[(&str, &str, [f64; 3], &str)] = &[
    ("lath", "timber", [0.04, 0.025, 2.4], "wood"),
    ("board", "timber", [0.2, 0.025, 2.4], "wood"),
    ("plank", "timber", [0.3, 0.05, 3.0], "wood"),
    ("beam", "timber", [0.15, 0.15, 3.0], "dark-wood"),
    ("plywood", "timber sheet", [1.22, 0.018, 2.44], "sand"),
    ("cube", "solid", [1.0, 1.0, 1.0], "plaster"),
    ("brick", "solid", [0.25, 0.065, 0.12], "brick"),
    ("slab", "solid", [2.0, 0.2, 2.0], "concrete"),
];

fn stock_mesh(size: V3, mat: &str) -> Mesh {
    let color = crate::scene::builtin_materials().iter().find(|m| m.name == mat).map(|m| m.color.clone()).unwrap_or_else(|| "#c8c8c8".into());
    Mesh::cube(size, [0.0, size[1] / 2.0, 0.0], mat, &color)
}

impl Store {
    /// The store in `dir` (None: only the stock, nothing kept).
    pub fn open(dir: Option<PathBuf>) -> Store {
        let mut items: Vec<Item> = STOCK
            .iter()
            .map(|(n, t, s, m)| {
                let mesh = stock_mesh(*s, m);
                Item { id: format!("stock:{n}"), name: n.to_string(), tags: t.split(' ').map(String::from).collect(), faces: mesh.faces.len(), size: *s, added: 0, used: 0, stock: true }
            })
            .collect();
        let mut s = Store { dir, items: vec![], library: vec![], warn: None };
        let mut kept = s.read_index();
        // files the index does not know (an older index, a copied file): taken in
        if let Some(d) = &s.dir {
            if let Ok(rd) = std::fs::read_dir(d) {
                let mut extra: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "3draft")).collect();
                extra.sort();
                for p in extra {
                    let id = p.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_string();
                    if kept.iter().any(|i| i.id == id) {
                        continue;
                    }
                    if let Ok(sc) = Scene::load(p.to_str().unwrap_or("")) {
                        let b = sc.bounds();
                        let modified = p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                        kept.push(Item { id, name: sc.name.clone(), tags: vec![], faces: sc.face_count(), size: b.size(), added: modified, used: 0, stock: false });
                    }
                }
            }
            kept.retain(|i| d.join(format!("{}.3draft", i.id)).exists());
        }
        items.extend(kept);
        s.items = items;
        s
    }

    fn read_index(&self) -> Vec<Item> {
        let Some(d) = &self.dir else { return vec![] };
        let Ok(text) = std::fs::read_to_string(d.join("index.json")) else { return vec![] };
        let Ok(j) = json::parse(&text) else { return vec![] };
        j.get("items")
            .arr()
            .iter()
            .filter_map(|e| {
                Some(Item {
                    id: e.get("id").str()?.to_string(),
                    name: e.get("name").str().unwrap_or("model").to_string(),
                    tags: e.get("tags").arr().iter().filter_map(|t| t.str().map(String::from)).collect(),
                    faces: e.get("faces").f(0.0) as usize,
                    size: e.get("size").vec3().unwrap_or([0.0; 3]),
                    added: e.get("added").f(0.0) as u64,
                    used: e.get("used").f(0.0) as u64,
                    stock: false,
                })
            })
            .filter(|i| !i.id.contains('/') && !i.id.contains(".."))
            .collect()
    }

    fn write_index(&mut self) {
        let Some(d) = self.dir.clone() else { return };
        let items = Json::Arr(
            self.items
                .iter()
                .filter(|i| !i.stock)
                .map(|i| {
                    Json::obj_from(vec![
                        ("id", Json::str_of(&i.id)),
                        ("name", Json::str_of(&i.name)),
                        ("tags", Json::Arr(i.tags.iter().map(|t| Json::str_of(t)).collect())),
                        ("faces", Json::Num(i.faces as f64)),
                        ("size", Json::nums(&i.size)),
                        ("added", Json::Num(i.added as f64)),
                        ("used", Json::Num(i.used as f64)),
                    ])
                })
                .collect(),
        );
        let j = Json::obj_from(vec![("format", Json::str_of("spi3derr-store")), ("version", Json::Num(1.0)), ("items", items)]);
        if let Err(e) = write_atomic(&d.join("index.json"), &json::stringify(&j, true)) {
            self.warn = Some(e);
        }
    }

    pub fn get(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Keep these objects (their materials from `palette`) as one model under `name`. Ok((id, true)) when it is new,
    /// Ok((id, false)) when the same model was already there.
    pub fn add(&mut self, objects: &[Object], palette: &[Material], name: &str, tags: &[String]) -> Result<(String, bool), String> {
        if objects.is_empty() {
            return Err("nothing to keep".into());
        }
        let mut meshes: Vec<Mesh> = objects.iter().map(|o| o.mesh.clone()).collect();
        crate::edit::to_origin(&mut meshes);
        // rounded to a tenth of a millimetre: the same model moved and brought back hashes the same
        for m in &mut meshes {
            for p in &mut m.positions {
                for c in p.iter_mut() {
                    *c = (*c * 1e4).round() / 1e4 + 0.0;
                }
            }
        }
        let mut sc = Scene::empty(name);
        sc.palette = palette.to_vec();
        sc.objects = objects.iter().zip(meshes).map(|(o, m)| Object { name: o.name.clone(), mesh: m, extra: o.extra.clone(), ghost: false, emit_k: 1.0 }).collect();
        let body = json::stringify(&Json::Arr(sc.objects.iter().map(|o| o.mesh.to_json()).collect()), false);
        let id = hash(&body);
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.used += 1;
            let _ = i;
            self.write_index();
            return Ok((id, false));
        }
        let mut nm = name.trim().to_string();
        if nm.is_empty() {
            nm = "model".into();
        }
        if self.items.iter().any(|i| i.name == nm) {
            nm = (2..).map(|k| format!("{nm} {k}")).find(|n| !self.items.iter().any(|i| &i.name == n)).unwrap();
        }
        sc.name = nm.clone();
        let b = sc.bounds();
        let item = Item { id: id.clone(), name: nm, tags: tags.to_vec(), faces: sc.face_count(), size: b.size(), added: now(), used: 0, stock: false };
        if let Some(d) = &self.dir {
            write_atomic(&d.join(format!("{id}.3draft")), &json::stringify(&sc.to_json(), true))?;
        }
        self.items.push(item);
        self.write_index();
        Ok((id, true))
    }

    /// The model's objects (its foot at the origin) and the materials it brings.
    pub fn load(&mut self, id: &str) -> Result<(Vec<Object>, Vec<Material>), String> {
        let out = self.peek(id)?;
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.used += 1;
        }
        if !id.starts_with("stock:") && !id.starts_with("lib:") {
            self.write_index();
        }
        Ok(out)
    }

    /// The model library's scenes (those with objects) as `lib:` items, after the stock and the kept models.
    pub fn set_library(&mut self, entries: &[crate::library::Entry]) {
        self.items.retain(|i| !i.id.starts_with("lib:"));
        self.library = entries.iter().filter(|e| e.kind == "scene" && e.file.is_some()).cloned().collect();
        for e in &self.library {
            self.items.push(Item { id: format!("lib:{}", e.value), name: e.value.clone(), tags: vec!["library".into()], faces: 0, size: [0.0; 3], added: 0, used: 0, stock: true });
        }
    }

    /// The library scene behind a `lib:` id.
    pub fn library_entry(&self, id: &str) -> Option<&crate::library::Entry> {
        let v = id.strip_prefix("lib:")?;
        self.library.iter().find(|e| e.value == v)
    }

    /// As load, but not counted as a use (the preview).
    pub fn peek(&self, id: &str) -> Result<(Vec<Object>, Vec<Material>), String> {
        let item = self.get(id).cloned().ok_or_else(|| format!("no model {id} in the store"))?;
        let out = if let Some(n) = id.strip_prefix("stock:") {
            let (_, _, s, m) = STOCK.iter().find(|x| x.0 == n).ok_or("no such stock")?;
            (vec![Object::new(n, stock_mesh(*s, m))], vec![])
        } else if id.starts_with("lib:") {
            // only what is here already (the preview asks every frame): the network is the caller's job (library::model_text)
            let e = self.library_entry(id).ok_or("not in the library")?;
            let text = crate::library::cached_text(e).ok_or_else(|| format!("{} is not fetched yet", e.value))?;
            let j = json::parse(&text).map_err(|err| format!("{}: {err}", e.value))?;
            let sc = Scene::from_json(&j, e.file.as_deref().unwrap_or(&e.value))?;
            let mut meshes: Vec<Mesh> = sc.objects.iter().map(|o| o.mesh.clone()).collect();
            crate::edit::to_origin(&mut meshes);
            let objs = sc.objects.into_iter().zip(meshes).map(|(o, m)| Object { mesh: m, ..o }).collect();
            (objs, sc.palette)
        } else {
            let d = self.dir.as_ref().ok_or("the store has no folder")?;
            let sc = Scene::load(d.join(format!("{id}.3draft")).to_str().unwrap_or(""))?;
            (sc.objects, sc.palette)
        };
        let _ = item;
        Ok(out)
    }

    pub fn remove(&mut self, id: &str) -> Result<String, String> {
        let k = self.items.iter().position(|i| i.id == id).ok_or("not in the store")?;
        if self.items[k].stock {
            return Err(format!("{} is built in", self.items[k].name));
        }
        let it = self.items.remove(k);
        if let Some(d) = &self.dir {
            let _ = std::fs::remove_file(d.join(format!("{id}.3draft")));
        }
        self.write_index();
        Ok(it.name)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a name, please".into());
        }
        if self.items.iter().any(|i| i.name == name && i.id != id) {
            return Err(format!("{name} is taken"));
        }
        let it = self.items.iter_mut().find(|i| i.id == id).ok_or("not in the store")?;
        if it.stock {
            return Err(format!("{} is built in", it.name));
        }
        it.name = name.to_string();
        // the file's own name too, so a copied file comes back named so
        if let Some(d) = self.dir.clone() {
            let p = d.join(format!("{id}.3draft"));
            if let Ok(mut sc) = Scene::load(p.to_str().unwrap_or("")) {
                sc.name = name.to_string();
                let _ = write_atomic(&p, &json::stringify(&sc.to_json(), true));
            }
        }
        self.write_index();
        Ok(())
    }

    /// Tags: `+tag` adds, `-tag` takes off.
    pub fn tag(&mut self, id: &str, words: &[String]) -> Result<Vec<String>, String> {
        let it = self.items.iter_mut().find(|i| i.id == id).ok_or("not in the store")?;
        if it.stock {
            return Err(format!("{} is built in", it.name));
        }
        for w in words {
            let (off, t) = match w.strip_prefix('-') {
                Some(t) => (true, t),
                None => (false, w.trim_start_matches('+').trim_start_matches('#')),
            };
            if t.is_empty() {
                continue;
            }
            it.tags.retain(|x| x != t);
            if !off {
                it.tags.push(t.to_string());
            }
        }
        let tags = it.tags.clone();
        self.write_index();
        Ok(tags)
    }

    /// The entries whose name or tags hold every word of `query` (empty: all); stock first, then the most used,
    /// then the newest.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(fold).collect();
        let mut out: Vec<usize> = (0..self.items.len())
            .filter(|&k| {
                let i = &self.items[k];
                let hay = fold(&format!("{} {}", i.name, i.tags.join(" ")));
                words.iter().all(|w| hay.contains(w.trim_start_matches('#')))
            })
            .collect();
        // the stock, the kept models, then the library (in its own order)
        let rank = |i: &Item| if i.id.starts_with("lib:") { 2 } else if i.stock { 0 } else { 1 };
        out.sort_by(|&a, &b| {
            let (x, y) = (&self.items[a], &self.items[b]);
            rank(x).cmp(&rank(y)).then(if rank(x) == 2 { std::cmp::Ordering::Equal } else { y.used.cmp(&x.used).then(y.added.cmp(&x.added)) })
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("spi3derr-store-{}-{}", std::process::id(), hash(&format!("{:?}", std::thread::current().id()))));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    #[test]
    fn keeps_once_survives_restarts_and_recovers() {
        let d = tmp();
        let mut s = Store::open(Some(d.clone()));
        let stock = s.items.len();
        let cube = Object::new("box", Mesh::cube([1.0; 3], [5.0, 7.0, 1.0], "brick", "#b5473a"));
        let (id, new) = s.add(std::slice::from_ref(&cube), &crate::scene::builtin_materials(), "box", &["red".into()]).unwrap();
        assert!(new);
        // the same model somewhere else: the same entry
        let mut moved = cube.clone();
        moved.mesh.translate([-3.0, 2.0, 9.0]);
        let (id2, new2) = s.add(&[moved], &[], "other name", &[]).unwrap();
        assert_eq!((id2.as_str(), new2), (id.as_str(), false));
        // a different model under the same name: "box 2"
        let other = Object::new("box", Mesh::cube([2.0; 3], [0.0; 3], "brick", "#b5473a"));
        let (id3, _) = s.add(&[other], &[], "box", &[]).unwrap();
        assert_eq!(s.get(&id3).unwrap().name, "box 2");
        // the foot is at the origin
        let (objs, _) = s.load(&id).unwrap();
        assert_eq!(objs[0].mesh.bounds().foot(), [0.0; 3]);
        // after a restart: the same entries; with the index gone, the files bring them back
        let again = Store::open(Some(d.clone()));
        assert_eq!(again.items.len(), stock + 2);
        assert_eq!(again.get(&id).unwrap().tags, vec!["red".to_string()]);
        std::fs::remove_file(d.join("index.json")).unwrap();
        let rebuilt = Store::open(Some(d.clone()));
        assert_eq!(rebuilt.items.len(), stock + 2);
        assert!(rebuilt.items.iter().any(|i| i.name == "box 2"));
        // search, rename, tag, remove
        let mut s = rebuilt;
        s.rename(&id3, "crate").unwrap();
        s.tag(&id3, &["+wood".into(), "big".into()]).unwrap();
        let hits = s.search("crate big");
        assert_eq!(hits.len(), 1);
        assert_eq!(s.items[hits[0]].id, id3);
        assert!(s.search("timber").len() >= 5);
        assert!(s.remove("stock:lath").is_err());
        s.remove(&id3).unwrap();
        assert!(!d.join(format!("{id3}.3draft")).exists());
        assert_eq!(Store::open(Some(d.clone())).items.len(), stock + 1);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn stock_without_a_folder() {
        let mut s = Store::open(None);
        let (o, _) = s.load("stock:plank").unwrap();
        let b = o[0].mesh.bounds();
        assert!((b.size()[2] - 3.0).abs() < 1e-9 && b.min[1].abs() < 1e-12);
    }
}
