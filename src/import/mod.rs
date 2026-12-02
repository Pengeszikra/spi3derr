// /import: free 3D models from public, key-free libraries, model files by address, and Protein Data Bank molecules, as
// ordinary objects (the same as Spider Paint's /import, src/import/*.js, ported to Rust with nothing but the standard library).
//
//   omnimod (kenney, kaykit)   OmniMod 3D library: about 6000 low-poly Kenney + KayKit models, OBJ + MTL + PNG, CC0
//   3dassets                   3DAssets.dev REST API v1: CC0 GLB (Draco / meshopt ones left out)
//   grab3d                     Grab3D static JSON API v1: CC0 GLB, the light variant
//   polyhaven                  Poly Haven: CC0 glTF (only when asked: heavy, photo-scanned; JPEG textures come at base colour)
//   url                        an OBJ (+ MTL, textures beside it), glTF, GLB, STL or PLY file
//   pdb                        files.rcsb.org/download/<ID>.pdb
//
// Downloads go through the system's curl (as the model library), with a User-Agent, and are kept in a cache folder
// ($XDG_CACHE_HOME or ~/.cache, /spi3derr/assets; SPI3DERR_ASSETS_CACHE), so what was seen once opens offline.
// SPI3DERR_ASSETS_LOCAL=/dir serves the sources from a folder instead (the tests): <dir>/omnimod/… mirrors the OmniMod
// repository, <dir>/pdb/<ID>.pdb the Protein Data Bank, <dir>/grab3d/… and <dir>/3dassets/… the others' paths.
// Geometry only: polygons stay polygons, the parts become a group, materials keep colour, alpha, metal, roughness and glow;
// a textured face takes its texture's colour (PNG). Each object keeps where it came from: `asset` { source, id, name, url,
// license, author } in the scene file.
pub mod convert;
pub mod formats;
pub mod pdb;
pub mod png;

use crate::json::{self, Json};
use crate::mesh::Mesh;
use crate::scene::Material;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

pub const OMNIMOD_BASE: &str = "https://raw.githubusercontent.com/Mcamento8/omnimod-3d-library/main";
const GRAB3D: &str = "https://grab3d.com";
const ASSETS3D: &str = "https://3dassets.dev";
const RCSB: &str = "https://files.rcsb.org/download";

/// A search result.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub source: String,
    pub id: String,
    pub name: String,
    pub category: String,
    pub pack: String,
    /// None: not known (never shown as 0)
    pub tris: Option<u64>,
    pub license: String,
    pub author: String,
    pub bytes: Option<u64>,
    pub url: String,
    pub score: f64,
}

impl Hit {
    pub fn to_json(&self) -> Json {
        let mut kv = vec![("source", Json::str_of(&self.source)), ("id", Json::str_of(&self.id)), ("name", Json::str_of(&self.name)), ("category", Json::str_of(&self.category))];
        if !self.pack.is_empty() {
            kv.push(("pack", Json::str_of(&self.pack)));
        }
        kv.push(("tris", self.tris.map(|t| Json::Num(t as f64)).unwrap_or(Json::Null)));
        kv.push(("license", Json::str_of(&self.license)));
        if !self.author.is_empty() {
            kv.push(("author", Json::str_of(&self.author)));
        }
        kv.push(("bytes", self.bytes.map(|t| Json::Num(t as f64)).unwrap_or(Json::Null)));
        Json::obj_from(kv)
    }
}

/// What a search brought: the hits, and the sources that did not answer.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub errors: Vec<(String, String)>,
}

/// A loaded model: its parts (foot at the origin) and their materials, or a molecule's ready objects.
pub struct Loaded {
    pub name: String,
    pub palette: Vec<Material>,
    pub parts: Vec<(String, Mesh)>,
    pub stats: convert::Stats,
    /// where it came from (saved with every object as `asset`)
    pub asset: Json,
    pub notes: Vec<String>,
    /// a molecule: the objects as they are (atoms, bonds), and what to say
    pub molecule: Option<pdb::Molecule>,
}

/// The /import words: { query, --max n, --source s, a URL, pdb:XXXX }.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    pub query: String,
    pub max: Option<u64>,
    pub source: Option<String>,
    pub url: Option<String>,
    pub pdb: Option<String>,
}

pub fn parse_args(text: &str) -> Args {
    let mut a = Args::default();
    let toks: Vec<&str> = text.split_whitespace().collect();
    let mut words = vec![];
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        if (t == "--max" || t == "-m") && i + 1 < toks.len() {
            a.max = toks[i + 1].parse().ok();
            i += 1;
        } else if let Some(v) = t.strip_prefix("--max=") {
            a.max = v.parse().ok();
        } else if (t == "--source" || t == "-s") && i + 1 < toks.len() {
            a.source = Some(toks[i + 1].to_lowercase());
            i += 1;
        } else if let Some(v) = t.strip_prefix("--source=") {
            a.source = Some(v.to_lowercase());
        } else if t.starts_with("http://") || t.starts_with("https://") {
            a.url = Some(t.to_string());
        } else if t.len() == 8 && t[..4].eq_ignore_ascii_case("pdb:") && t[4..].chars().all(|c| c.is_ascii_alphanumeric()) {
            a.pdb = Some(t[4..].to_uppercase());
        } else {
            words.push(t);
        }
        i += 1;
    }
    a.query = words.join(" ");
    a
}

// ---------------------------------------------------------------- the network (curl, the cache, a local folder)

pub type Fetch = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

fn cache_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("SPI3DERR_ASSETS_CACHE") {
        if !d.is_empty() {
            return Some(PathBuf::from(d));
        }
    }
    crate::library::cache_dir().and_then(|d| d.parent().map(|p| p.join("assets")))
}

fn url_key(url: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    let tail: String = url.rsplit('/').next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_').take(40).collect();
    format!("{h:016x}-{tail}")
}

/// A URL served from SPI3DERR_ASSETS_LOCAL, when it is set (None: not one of its sources).
fn local(url: &str) -> Option<Result<Vec<u8>, String>> {
    let dir = std::env::var("SPI3DERR_ASSETS_LOCAL").ok().filter(|d| !d.is_empty())?;
    let rel = if let Some(r) = url.strip_prefix(OMNIMOD_BASE) {
        format!("omnimod{r}")
    } else if let Some(r) = url.strip_prefix(RCSB) {
        format!("pdb{r}")
    } else if let Some(r) = url.strip_prefix(GRAB3D) {
        format!("grab3d{}", r.split('?').next().unwrap_or(""))
    } else if let Some(r) = url.strip_prefix(ASSETS3D) {
        format!("3dassets{}", r.split('?').next().unwrap_or(""))
    } else {
        return Some(Err(format!("{url}: offline (SPI3DERR_ASSETS_LOCAL)")));
    };
    let path = PathBuf::from(dir).join(percent_decode(&rel));
    Some(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display())))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into()
}

/// The default fetch: the local folder (tests), the cache, else curl (and kept). Search pages (a ? in the address) are not
/// kept, catalogues and model files are.
pub fn curl_fetch() -> Fetch {
    Arc::new(|url: &str| {
        if let Some(r) = local(url) {
            return r;
        }
        let keep = !url.contains('?');
        let file = cache_dir().map(|d| d.join(url_key(url)));
        if keep {
            if let Some(Ok(b)) = file.as_ref().map(std::fs::read) {
                return Ok(b);
            }
        }
        let ua = format!("spi3derr/{} (+https://github.com/Pengeszikra/spi3derr)", env!("CARGO_PKG_VERSION"));
        let max = formats::MAX_BYTES.to_string();
        let (ok, out, err) = crate::progress::curl(&["-fsSL", "--max-time", "90", "--max-filesize", &max, "-A", &ua, url]).map_err(|e| format!("curl is needed for /import ({e})"))?;
        if !ok {
            return Err(format!("{url}: {}", if err.is_empty() { "not reachable" } else { &err }));
        }
        if keep {
            if let Some(f) = file {
                if let Some(d) = f.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let tmp = f.with_extension("part");
                if std::fs::write(&tmp, &out).is_ok() {
                    let _ = std::fs::rename(&tmp, &f);
                }
            }
        }
        Ok(out)
    })
}

// ---------------------------------------------------------------- search

fn words(t: &str) -> Vec<String> {
    let mut s = String::new();
    let mut prev_lower = false;
    for c in t.chars() {
        if c.is_uppercase() && prev_lower {
            s.push(' ');
        }
        prev_lower = c.is_lowercase();
        s.push(c);
    }
    crate::app::fold(&s).split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn singular(w: &str) -> String {
    if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") {
        w[..w.len() - 1].to_string()
    } else {
        w.to_string()
    }
}

/// Everyday words the libraries name differently (a weaker hit than the word itself).
fn also(w: &str) -> &'static [&'static str] {
    match w {
        "spaceship" => &["spacecraft", "craft", "starship", "shuttle", "ship", "rocket"],
        "ship" => &["boat", "craft", "vessel"],
        "car" => &["sedan", "taxi", "police", "van", "suv", "race", "hatchback", "vehicle"],
        "house" => &["building", "home", "cottage", "hut", "cabin"],
        "tree" => &["pine", "oak", "palm", "birch", "fir"],
        "chair" => &["stool", "seat", "armchair"],
        "church" => &["chapel", "temple", "cathedral"],
        "well" => &["fountain"],
        "market" => &["stall", "stand", "marketplace"],
        "rock" => &["stone", "boulder"],
        _ => &[],
    }
}

/// How well a model matches the query words (0: not at all): a whole word in the name counts most, then a tag, the category
/// or pack. One word must hit the name or a tag, the last word (the thing itself) must be found, most of the query too.
pub fn score(q: &[String], name: &str, tags: &[String], category: &str) -> f64 {
    if q.is_empty() {
        return 1.0;
    }
    let nw: Vec<String> = words(name).iter().map(|w| singular(w)).collect();
    let tw: Vec<String> = tags.iter().flat_map(|t| words(t)).map(|w| singular(&w)).collect();
    let cw: Vec<String> = words(category).iter().map(|w| singular(w)).collect();
    let (mut s, mut strong, mut found, mut last) = (0.0, false, 0usize, 0.0);
    for w0 in q {
        let w = singular(w0);
        let mut best: f64 = 0.0;
        let alts: Vec<(String, f64)> = std::iter::once((w.clone(), 1.0)).chain(also(&w).iter().enumerate().map(|(i, a)| (a.to_string(), (0.8 - i as f64 * 0.05).max(0.5)))).collect();
        for (alt, k) in alts {
            let hit = if nw.contains(&alt) {
                4.0
            } else if alt.len() >= 4 && nw.iter().any(|x| x.starts_with(&alt)) {
                2.5
            } else if tw.contains(&alt) {
                2.0
            } else if cw.contains(&alt) || (alt.len() >= 4 && cw.iter().any(|x| x.starts_with(&alt))) {
                1.0
            } else {
                0.0
            };
            if hit >= 2.0 {
                strong = true;
            }
            best = best.max(hit * k);
        }
        if best > 0.0 {
            found += 1;
        }
        s += best;
        last = best;
    }
    if strong && last >= 2.0 && found >= q.len().div_ceil(2) {
        s + found as f64
    } else {
        0.0
    }
}

/// a catalogue read once (OmniMod's 3 MB index, Grab3D's), shared by the threads
type Slot = OnceLock<Mutex<Option<Arc<Vec<Json>>>>>;
static OMNIMOD: Slot = OnceLock::new();
static GRAB: Slot = OnceLock::new();

fn catalogue(slot: &'static Slot, fetch: &Fetch, url: &str, key: &str) -> Result<Arc<Vec<Json>>, String> {
    let m = slot.get_or_init(|| Mutex::new(None));
    if let Some(c) = m.lock().map_err(|_| "busy")?.clone() {
        return Ok(c);
    }
    let b = fetch(url)?;
    let j = json::parse(&String::from_utf8_lossy(&b)).map_err(|e| format!("{url}: {e}"))?;
    let list = Arc::new(j.get(key).arr().to_vec());
    *m.lock().map_err(|_| "busy")? = Some(list.clone());
    Ok(list)
}

fn author_of(src: &str) -> String {
    match src {
        "kenney" => "Kenney (kenney.nl)".into(),
        "kaykit" => "Kay Lousberg (kaylousberg.com)".into(),
        s => s.into(),
    }
}

fn omnimod_search(fetch: &Fetch, q: &[String], max: Option<u64>, only: Option<&str>) -> Result<Vec<Hit>, String> {
    let list = catalogue(&OMNIMOD, fetch, &format!("{OMNIMOD_BASE}/catalog/index.min.json"), "models")?;
    Ok(list
        .iter()
        .filter(|m| only.map(|o| m.get("source").str() == Some(o)).unwrap_or(true))
        .filter(|m| max.map(|x| m.get("tri").num().map(|t| t <= x as f64).unwrap_or(false)).unwrap_or(true))
        .filter_map(|m| {
            let tags: Vec<String> = m.get("tags").arr().iter().filter_map(|t| t.str().map(String::from)).collect();
            let name = m.get("name").str().unwrap_or("");
            let cat = format!("{} {}", m.get("category").str().unwrap_or(""), m.get("pack").str().unwrap_or(""));
            let s = score(q, name, &tags, &cat);
            (s > 0.0).then(|| Hit {
                source: "omnimod".into(),
                id: m.get("id").str().unwrap_or("").into(),
                name: name.into(),
                category: m.get("category").str().unwrap_or("").into(),
                pack: format!("{}/{}", m.get("source").str().unwrap_or(""), m.get("pack").str().unwrap_or("")),
                tris: m.get("tri").num().map(|t| t as u64),
                license: "CC0-1.0".into(),
                author: author_of(m.get("source").str().unwrap_or("")),
                bytes: m.get("bytes").num().map(|t| t as u64),
                url: format!("{OMNIMOD_BASE}/models/{}", m.get("file").str().unwrap_or("")),
                score: s,
            })
        })
        .collect())
}

fn grab_name(n: &Json) -> String {
    n.str().map(String::from).or_else(|| n.get("en").str().map(String::from)).or_else(|| n.obj().first().and_then(|(_, v)| v.str().map(String::from))).unwrap_or_default()
}

fn grab_file(m: &Json) -> Option<&Json> {
    let glbs: Vec<&Json> = m.get("files").arr().iter().filter(|f| f.get("format").str() == Some("glb") && f.get("url").str().is_some()).collect();
    glbs.iter().find(|f| f.get("variant").str() == Some("light")).or(glbs.first()).copied()
}

fn grab3d_search(fetch: &Fetch, q: &[String], max: Option<u64>) -> Result<Vec<Hit>, String> {
    let list = catalogue(&GRAB, fetch, &format!("{GRAB3D}/api/v1/models.json"), "models")?;
    Ok(list
        .iter()
        .filter_map(|m| {
            let f = grab_file(m)?;
            let light = f.get("variant").str() == Some("light");
            let tris = if light { m.get("specs").get("trianglesLight").num().or(m.get("specs").get("triangles").num()) } else { m.get("specs").get("triangles").num() }.map(|t| t as u64);
            if let (Some(x), Some(t)) = (max, tris) {
                if t > x {
                    return None;
                }
            }
            let tags: Vec<String> = m.get("tags").arr().iter().filter_map(|t| t.str().map(String::from)).collect();
            let name = grab_name(m.get("name"));
            let cat = m.get("categoryName").str().or(m.get("category").str()).unwrap_or("").to_string();
            let s = score(q, &name, &tags, &format!("{cat} {}", m.get("kit").str().unwrap_or("")));
            (s > 0.0).then(|| Hit { source: "grab3d".into(), id: m.get("slug").str().unwrap_or("").into(), name, category: cat, pack: m.get("kit").str().unwrap_or("").into(), tris, license: m.get("license").str().unwrap_or("CC0-1.0").into(), author: "Grab3D".into(), bytes: f.get("bytes").num().map(|b| b as u64), url: f.get("url").str().unwrap_or("").into(), score: s })
        })
        .collect())
}

fn query_escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

fn assets3d_search(fetch: &Fetch, q: &str, max: Option<u64>) -> Result<Vec<Hit>, String> {
    assets3d_list(fetch, &format!("{ASSETS3D}/api/v1/assets?q={}&limit=40", query_escape(q)), max)
}

fn assets3d_list(fetch: &Fetch, url: &str, max: Option<u64>) -> Result<Vec<Hit>, String> {
    let b = fetch(url)?;
    let j = json::parse(&String::from_utf8_lossy(&b))?;
    Ok(j.get("data")
        .arr()
        .iter()
        .filter(|a| a.get("cdnUrl").str().is_some() && a.get("status").str().map(|s| s == "published").unwrap_or(true))
        .filter(|a| !a.get("stats").get("extensionsUsed").arr().iter().any(|e| e.str().map(|s| s.to_lowercase().contains("draco") || s.to_lowercase().contains("meshopt")).unwrap_or(false)))
        .filter_map(|a| {
            let tris = a.get("stats").get("triangles").num().map(|t| t as u64);
            if let (Some(x), Some(t)) = (max, tris) {
                if t > x {
                    return None;
                }
            }
            Some(Hit {
                source: "3dassets".into(),
                id: a.get("slug").str().unwrap_or("").into(),
                name: a.get("title").str().or(a.get("slug").str()).unwrap_or("").into(),
                category: a.get("category").get("title").str().unwrap_or("").into(),
                pack: String::new(),
                tris,
                license: a.get("license").get("slug").str().map(|s| s.to_uppercase()).unwrap_or("CC0-1.0".into()),
                author: a.get("contributor").get("name").str().or(a.get("contributor").get("username").str()).unwrap_or("").into(),
                bytes: a.get("stats").get("fileSize").num().map(|t| t as u64),
                url: a.get("cdnUrl").str().unwrap_or("").into(),
                score: 1.0,
            })
        })
        .collect())
}

fn polyhaven_search(fetch: &Fetch, q: &[String], max: Option<u64>) -> Result<Vec<Hit>, String> {
    let b = fetch("https://api.polyhaven.com/assets?t=models")?;
    let j = json::parse(&String::from_utf8_lossy(&b))?;
    Ok(j.obj()
        .iter()
        .filter_map(|(id, a)| {
            let tris = a.get("polycount").num().map(|t| t as u64);
            if let (Some(x), Some(t)) = (max, tris) {
                if t > x {
                    return None;
                }
            }
            let tags: Vec<String> = a.get("tags").arr().iter().filter_map(|t| t.str().map(String::from)).collect();
            let cats: Vec<String> = a.get("categories").arr().iter().filter_map(|t| t.str().map(String::from)).collect();
            let name = a.get("name").str().unwrap_or(id).to_string();
            let s = score(q, &name, &tags, &cats.join(" "));
            (s > 0.0).then(|| Hit { source: "polyhaven".into(), id: id.clone(), name, category: cats.first().cloned().unwrap_or_default(), pack: String::new(), tris, license: "CC0-1.0".into(), author: a.get("authors").obj().iter().map(|(k, _)| k.clone()).collect::<Vec<_>>().join(", "), bytes: None, url: format!("https://polyhaven.com/a/{id}"), score: s })
        })
        .collect())
}

pub const SOURCES: [&str; 4] = ["omnimod", "3dassets", "grab3d", "polyhaven"];
/// searched without --source (Poly Haven only when asked)
const DEFAULT: [&str; 3] = ["omnimod", "3dassets", "grab3d"];

/// Search the sources (`source`: one of SOURCES, kenney or kaykit). The best matches first, the lighter model first among
/// equally good ones; an unknown triangle count sorts after the known ones.
pub fn search(fetch: &Fetch, query: &str, max: Option<u64>, source: Option<&str>, limit: usize) -> Found {
    let q = words(query);
    let list: Vec<(&str, Option<&str>)> = match source {
        Some("kenney") => vec![("omnimod", Some("kenney"))],
        Some("kaykit") => vec![("omnimod", Some("kaykit"))],
        Some(s) if SOURCES.contains(&s) => vec![(SOURCES.iter().find(|x| **x == s).copied().unwrap_or("omnimod"), None)],
        Some(s) => return Found { hits: vec![], errors: vec![(s.to_string(), format!("unknown source (one of {}, kenney, kaykit)", SOURCES.join(", ")))] },
        None => DEFAULT.iter().map(|s| (*s, None)).collect(),
    };
    // (the sources side by side: one slow source does not hold up the others)
    let handles: Vec<_> = list
        .into_iter()
        .map(|(src, only)| {
            let (f, q, query) = (fetch.clone(), q.clone(), query.to_string());
            let only = only.map(String::from);
            let progress = crate::progress::current();
            std::thread::spawn(move || {
                if let Some(p) = progress {
                    crate::progress::attach(p);
                }
                let r = match src {
                    "omnimod" => omnimod_search(&f, &q, max, only.as_deref()),
                    "3dassets" => assets3d_search(&f, &query, max),
                    "grab3d" => grab3d_search(&f, &q, max),
                    _ => polyhaven_search(&f, &q, max),
                };
                (src.to_string(), r)
            })
        })
        .collect();
    let mut found = Found::default();
    for h in handles {
        match h.join() {
            Ok((_, Ok(v))) => found.hits.extend(v),
            Ok((s, Err(e))) => found.errors.push((s, e)),
            Err(_) => found.errors.push(("search".into(), "a source failed".into())),
        }
    }
    let best = found.hits.iter().map(|h| h.score).fold(1.0, f64::max);
    let step = |h: &Hit| ((h.score / best) * 6.0).round() as i64;
    found.hits.sort_by(|a, b| step(b).cmp(&step(a)).then(a.tris.unwrap_or(u64::MAX).cmp(&b.tris.unwrap_or(u64::MAX))).then(a.name.cmp(&b.name)));
    found.hits.truncate(limit.clamp(1, 200));
    found
}

// ---------------------------------------------------------------- browsing: the sources, their categories, a category's models

/// A source to browse: its name in /import --source, a title, a line about it.
pub const BROWSE: [(&str, &str, &str); 6] = [
    ("omnimod", "OmniMod", "Kenney + KayKit: about 6000 low-poly models, OBJ, CC0"),
    ("kenney", "Kenney", "the Kenney kits of OmniMod: low-poly, CC0"),
    ("kaykit", "KayKit", "the KayKit packs of OmniMod: low-poly, one texture atlas, CC0"),
    ("3dassets", "3DAssets.dev", "GLB models, CC0"),
    ("grab3d", "Grab3D", "about 2500 GLB models (the light variant), CC0"),
    ("polyhaven", "Poly Haven", "photo-scanned glTF models, heavy, CC0"),
];

/// A category of a source: its key (for the source), its name, how many models it holds (when known).
#[derive(Clone, Debug, PartialEq)]
pub struct Cat {
    pub id: String,
    pub name: String,
    pub count: Option<usize>,
}

fn count_by(keys: impl Iterator<Item = (String, String)>) -> Vec<Cat> {
    let mut v: Vec<Cat> = vec![];
    for (id, name) in keys {
        if id.is_empty() {
            continue;
        }
        match v.iter_mut().find(|c| c.id == id) {
            Some(c) => c.count = Some(c.count.unwrap_or(0) + 1),
            None => v.push(Cat { id, name, count: Some(1) }),
        }
    }
    v.sort_by_key(|c| c.name.to_lowercase());
    v
}

/// The categories of a source (OmniMod's six, Grab3D's, 3DAssets.dev's, Poly Haven's), with their sizes.
pub fn categories(fetch: &Fetch, source: &str) -> Result<Vec<Cat>, String> {
    let nice = |s: &str| s.replace(['-', '_'], " ");
    match source {
        "omnimod" | "kenney" | "kaykit" => {
            let list = catalogue(&OMNIMOD, fetch, &format!("{OMNIMOD_BASE}/catalog/index.min.json"), "models")?;
            let only = (source != "omnimod").then_some(source);
            Ok(count_by(list.iter().filter(|m| only.map(|o| m.get("source").str() == Some(o)).unwrap_or(true)).map(|m| {
                let c = m.get("category").str().unwrap_or("").to_string();
                (c.clone(), nice(&c))
            })))
        }
        "grab3d" => {
            let list = catalogue(&GRAB, fetch, &format!("{GRAB3D}/api/v1/models.json"), "models")?;
            Ok(count_by(list.iter().filter(|m| grab_file(m).is_some()).map(|m| {
                let id = m.get("category").str().unwrap_or("").to_string();
                let name = m.get("categoryName").str().map(String::from).unwrap_or_else(|| nice(&id));
                (id, name)
            })))
        }
        "3dassets" => {
            let b = fetch(&format!("{ASSETS3D}/api/v1/categories"))?;
            let j = json::parse(&String::from_utf8_lossy(&b))?;
            let items = if j.get("data").arr().is_empty() { j.arr().to_vec() } else { j.get("data").arr().to_vec() };
            let mut v: Vec<Cat> = items
                .iter()
                .filter_map(|c| {
                    let id = c.get("slug").str().or(c.get("id").str())?.to_string();
                    let name = c.get("title").str().or(c.get("name").str()).map(String::from).unwrap_or_else(|| nice(&id));
                    let count = c.get("count").num().or(c.get("assetCount").num()).or(c.get("assets").num()).map(|n| n as usize);
                    Some(Cat { id, name, count })
                })
                .collect();
            v.sort_by_key(|c| c.name.to_lowercase());
            Ok(v)
        }
        "polyhaven" => {
            let b = fetch("https://api.polyhaven.com/assets?t=models")?;
            let j = json::parse(&String::from_utf8_lossy(&b))?;
            Ok(count_by(j.obj().iter().flat_map(|(_, a)| a.get("categories").arr().iter().filter_map(|c| c.str().map(|s| (s.to_string(), nice(s)))).collect::<Vec<_>>())))
        }
        s => Err(format!("unknown source \"{s}\"")),
    }
}

/// The models of one category, the lightest first (an unknown triangle count last).
pub fn in_category(fetch: &Fetch, source: &str, cat: &str) -> Found {
    let r = match source {
        "omnimod" | "kenney" | "kaykit" => omnimod_search(fetch, &[], None, (source != "omnimod").then_some(source)).map(|v| v.into_iter().filter(|h| h.category == cat).collect()),
        "grab3d" => catalogue(&GRAB, fetch, &format!("{GRAB3D}/api/v1/models.json"), "models").and_then(|list| {
            let slugs: Vec<String> = list.iter().filter(|m| m.get("category").str() == Some(cat)).filter_map(|m| m.get("slug").str().map(String::from)).collect();
            grab3d_search(fetch, &[], None).map(|v| v.into_iter().filter(|h| slugs.contains(&h.id)).collect())
        }),
        "3dassets" => assets3d_list(fetch, &format!("{ASSETS3D}/api/v1/assets?category={}&limit=100", query_escape(cat)), None),
        "polyhaven" => {
            let b = fetch("https://api.polyhaven.com/assets?t=models");
            b.and_then(|b| json::parse(&String::from_utf8_lossy(&b))).and_then(|j| {
                let ids: Vec<String> = j.obj().iter().filter(|(_, a)| a.get("categories").arr().iter().any(|c| c.str() == Some(cat))).map(|(k, _)| k.clone()).collect();
                polyhaven_search(fetch, &[], None).map(|v| v.into_iter().filter(|h| ids.contains(&h.id)).collect())
            })
        }
        s => Err(format!("unknown source \"{s}\"")),
    };
    match r {
        Ok(mut hits) => {
            hits.sort_by(|a, b| a.tris.unwrap_or(u64::MAX).cmp(&b.tris.unwrap_or(u64::MAX)).then(a.name.cmp(&b.name)));
            Found { hits, errors: vec![] }
        }
        Err(e) => Found { hits: vec![], errors: vec![(source.to_string(), e)] },
    }
}

// ---------------------------------------------------------------- loading

fn resolve(rel: &str, base: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    let dir = &base[..base.rfind('/').map(|i| i + 1).unwrap_or(base.len())];
    let mut parts: Vec<&str> = dir.trim_end_matches('/').split('/').collect();
    for p in rel.split(['/', '\\']) {
        match p {
            "." | "" => {}
            ".." => {
                if parts.len() > 3 {
                    parts.pop();
                }
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// A model file -> its middle form, the decoded textures and notes.
fn read_model(fetch: &Fetch, url: &str, format: Option<&str>) -> Result<(formats::Model, HashMap<String, png::Png>, Vec<String>, String), String> {
    let bytes = fetch(url)?;
    let kind = format.or_else(|| formats::format_of(url, &bytes)).ok_or("unknown model format (OBJ, glTF, GLB, STL or PLY)")?;
    let mut notes = vec![];
    let mut tex = HashMap::new();
    let model = match kind {
        "obj" => {
            let text = String::from_utf8_lossy(&bytes).to_string();
            let head = formats::parse_obj(&text, &[])?;
            let mut mtl = vec![];
            for lib in &head.libs {
                match fetch(&resolve(lib, url)) {
                    Ok(b) => mtl.push(String::from_utf8_lossy(&b).to_string()),
                    Err(e) => notes.push(format!("material library {lib}: {e}")),
                }
            }
            let model = formats::parse_obj(&text, &mtl)?;
            for (_, m) in &model.materials {
                let Some(t) = &m.texture else { continue };
                if tex.contains_key(t) {
                    continue;
                }
                let file = t.rsplit(['/', '\\']).next().unwrap_or(t);
                let tries = [resolve(t, url), resolve(&format!("Textures/{file}"), url)];
                let mut last = String::new();
                for u in tries.iter() {
                    match fetch(u).and_then(|b| png::decode(&b)) {
                        Ok(img) => {
                            tex.insert(t.clone(), img);
                            last.clear();
                            break;
                        }
                        Err(e) => last = e,
                    }
                }
                if !last.is_empty() {
                    notes.push(format!("texture {t}: {last} (its faces keep the base colour)"));
                }
            }
            model
        }
        "glb" | "gltf" => {
            let (j, bin) = if kind == "glb" { formats::split_glb(&bytes)? } else { (json::parse(&String::from_utf8_lossy(&bytes))?, vec![]) };
            let mut ext = HashMap::new();
            for (i, b) in j.get("buffers").arr().iter().enumerate() {
                if let Some(u) = b.get("uri").str().filter(|u| !u.starts_with("data:")) {
                    ext.insert(i, fetch(&resolve(u, url))?);
                }
            }
            let model = formats::parse_gltf(&j, &bin, &ext)?;
            for (i, img) in model.images.iter().enumerate() {
                let key = format!("#{i}");
                if !model.materials.iter().any(|(_, m)| m.texture.as_deref() == Some(&key)) {
                    continue;
                }
                let raw = match img {
                    formats::Img::Bytes(b) => Ok(b.clone()),
                    formats::Img::Uri(u) => fetch(&resolve(u, url)),
                    formats::Img::None => continue,
                };
                match raw.and_then(|b| png::decode(&b)) {
                    Ok(p) => {
                        tex.insert(key, p);
                    }
                    Err(e) => notes.push(format!("texture {i}: {e} (its faces keep the base colour)")),
                }
            }
            model
        }
        "stl" => formats::parse_stl(&bytes)?,
        "ply" => formats::parse_ply(&bytes)?,
        _ => return Err("unknown model format".into()),
    };
    Ok((model, tex, notes, kind.to_string()))
}

fn asset_json(source: &str, id: &str, name: &str, url: &str, license: &str, author: &str) -> Json {
    let mut kv = vec![("source", Json::str_of(source)), ("id", Json::str_of(id)), ("name", Json::str_of(name)), ("url", Json::str_of(url)), ("license", Json::str_of(license))];
    if !author.is_empty() {
        kv.push(("author", Json::str_of(author)));
    }
    Json::obj_from(kv)
}

fn mesh_of(fetch: &Fetch, url: &str, name: &str, format: Option<&str>, asset: Json, scale: f64, height: Option<f64>) -> Result<Loaded, String> {
    let (model, tex, notes, _) = read_model(fetch, url, format)?;
    let n = convert::to_native(&model, name, &tex, scale, height)?;
    Ok(Loaded { name: name.to_string(), palette: n.palette, parts: n.parts, stats: n.stats, asset, notes, molecule: None })
}

/// What to load: a search result, or (source, id), a URL, a PDB id.
#[derive(Clone, Debug)]
pub enum Ref {
    Hit(Hit),
    Id { source: String, id: String },
    Url(String),
    Pdb(String),
}

/// Load a model (or a molecule). `scale` / `height`: its size (default the model's own units).
pub fn load(fetch: &Fetch, r: &Ref, scale: f64, height: Option<f64>) -> Result<Loaded, String> {
    match r {
        Ref::Pdb(id) => {
            let id = id.to_uppercase();
            if id.len() != 4 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err("a PDB id is four characters, e.g. 1BNA".into());
            }
            let url = format!("{RCSB}/{id}.pdb");
            let text = String::from_utf8_lossy(&fetch(&url)?).to_string();
            let asset = asset_json("pdb", &id, &id, &url, "PDB data: CC0 1.0 (wwPDB)", "");
            let m = pdb::molecule(&text, &id, if scale > 0.0 && scale != 1.0 { scale } else { 0.1 }, false, &asset)?;
            let stats = convert::Stats { parts: m.objects.len(), faces: m.objects.iter().map(|o| o.mesh.faces.len()).sum(), ..Default::default() };
            Ok(Loaded { name: id, palette: vec![], parts: vec![], stats, asset, notes: vec![], molecule: Some(m) })
        }
        Ref::Url(u) => {
            if !(u.starts_with("http://") || u.starts_with("https://")) {
                return Err("only http(s) model addresses".into());
            }
            let file = u.split(['?', '#']).next().unwrap_or(u).rsplit('/').next().unwrap_or("model");
            let name = percent_decode(file.rsplit_once('.').map(|(a, _)| a).unwrap_or(file));
            let asset = asset_json("url", u, &name, u, "unknown (check the source)", "");
            mesh_of(fetch, u, &name, None, asset, scale, height)
        }
        Ref::Hit(h) => load(fetch, &Ref::Id { source: h.source.clone(), id: h.id.clone() }, scale, height),
        Ref::Id { source, id } => match source.as_str() {
            "omnimod" | "kenney" | "kaykit" => {
                let list = catalogue(&OMNIMOD, fetch, &format!("{OMNIMOD_BASE}/catalog/index.min.json"), "models")?;
                let m = list.iter().find(|m| m.get("id").str() == Some(id)).ok_or(format!("omnimod has no \"{id}\""))?;
                let url = format!("{OMNIMOD_BASE}/models/{}", m.get("file").str().unwrap_or(""));
                let name = m.get("name").str().unwrap_or(id).to_string();
                let asset = asset_json("omnimod", id, &name, &url, "CC0-1.0", &author_of(m.get("source").str().unwrap_or("")));
                mesh_of(fetch, &url, &name, Some("obj"), asset, scale, height)
            }
            "grab3d" => {
                let list = catalogue(&GRAB, fetch, &format!("{GRAB3D}/api/v1/models.json"), "models")?;
                let m = list.iter().find(|m| m.get("slug").str() == Some(id)).ok_or(format!("grab3d has no \"{id}\""))?;
                let f = grab_file(m).ok_or(format!("grab3d has no GLB for \"{id}\""))?;
                let url = f.get("url").str().unwrap_or("").to_string();
                let name = grab_name(m.get("name"));
                let asset = asset_json("grab3d", id, &name, &url, m.get("license").str().unwrap_or("CC0-1.0"), "Grab3D");
                mesh_of(fetch, &url, &name, Some("glb"), asset, scale, height)
            }
            "3dassets" => {
                let b = fetch(&format!("{ASSETS3D}/api/v1/assets/{id}"))?;
                let a = json::parse(&String::from_utf8_lossy(&b))?;
                let a = a.get("data");
                let url = a.get("cdnUrl").str().ok_or(format!("3dassets has no \"{id}\""))?.to_string();
                let name = a.get("title").str().unwrap_or(id).to_string();
                let asset = asset_json("3dassets", id, &name, &url, a.get("license").get("slug").str().unwrap_or("cc0-1.0"), a.get("contributor").get("name").str().unwrap_or(""));
                mesh_of(fetch, &url, &name, Some("glb"), asset, scale, height)
            }
            "polyhaven" => {
                let b = fetch(&format!("https://api.polyhaven.com/files/{id}"))?;
                let f = json::parse(&String::from_utf8_lossy(&b))?;
                let g = f.get("gltf");
                let pick = [g.get("1k"), g.get("2k")].into_iter().find(|x| !x.is_null()).or(g.obj().first().map(|(_, v)| v)).ok_or(format!("Poly Haven has no glTF for \"{id}\""))?;
                let url = pick.get("gltf").get("url").str().ok_or(format!("Poly Haven has no glTF for \"{id}\""))?.to_string();
                let asset = asset_json("polyhaven", id, id, &url, "CC0-1.0", "Poly Haven (Powered by Poly Haven)");
                mesh_of(fetch, &url, id, Some("gltf"), asset, scale, height)
            }
            "url" => load(fetch, &Ref::Url(id.clone()), scale, height),
            "pdb" => load(fetch, &Ref::Pdb(id.clone()), scale, height),
            s => Err(format!("unknown source \"{s}\" ({}, url, pdb)", SOURCES.join(", "))),
        },
    }
}

/// A loaded model as objects, its foot at `at`, turned `yaw` degrees (counter-clockwise seen from above), in the group
/// `group` when it has several parts; every object carries `asset`.
pub fn objects(l: &Loaded, base: &str, at: crate::math::V3, yaw: f64) -> Vec<crate::scene::Object> {
    if let Some(m) = &l.molecule {
        return m.objects.iter().cloned().map(|mut o| {
            for p in &mut o.mesh.positions {
                *p = [p[0] + at[0], p[1] + at[1], p[2] + at[2]];
            }
            o
        }).collect();
    }
    let (sn, cs) = (yaw.to_radians().sin(), yaw.to_radians().cos());
    let many = l.parts.len() > 1;
    l.parts
        .iter()
        .map(|(pn, mesh)| {
            let mut m = mesh.clone();
            for p in &mut m.positions {
                let (x, z) = (p[0] * cs + p[2] * sn, -p[0] * sn + p[2] * cs);
                *p = [x + at[0], p[1] + at[1], z + at[2]];
            }
            let mut o = crate::scene::Object::new(&if many { format!("{base}.{pn}") } else { base.to_string() }, m);
            if many {
                o.extra.push(("group".into(), Json::str_of(base)));
            }
            o.extra.push(("asset".into(), l.asset.clone()));
            o
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the sources served from testdata/import (a slice of OmniMod, a molecule, Grab3D's catalogue); the rest is offline
    pub fn fixtures() -> Fetch {
        std::env::set_var("SPI3DERR_ASSETS_LOCAL", concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/import"));
        curl_fetch()
    }

    #[test]
    fn the_words_of_import() {
        assert_eq!(parse_args("chair --max 500 --source omnimod"), Args { query: "chair".into(), max: Some(500), source: Some("omnimod".into()), url: None, pdb: None });
        assert_eq!(parse_args("https://x.y/a/model.obj").url.as_deref(), Some("https://x.y/a/model.obj"));
        assert_eq!(parse_args("pdb:1bna").pdb.as_deref(), Some("1BNA"));
    }

    #[test]
    fn obj_and_mtl_keep_parts_polygons_and_materials() {
        let obj = "mtllib a.mtl\no box\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nvt 0.1 0.1\nusemtl red\nf 1/1 2/1 3/1 4/1\ng lid\nusemtl glass\nf -5 -4 -1\n";
        let m = formats::parse_obj(obj, &["newmtl red\nKd 1 0 0\nnewmtl glass\nKd 0.5 0.8 1\nd 0.3\n".into()]).unwrap();
        assert_eq!(m.libs, vec!["a.mtl"]);
        assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["box", "lid"]);
        assert_eq!(m.parts[0].faces[0].v.len(), 4, "a quad stays a quad");
        assert_eq!(m.parts[1].positions.len(), 3);
        let n = convert::to_native(&m, "Test Box", &HashMap::new(), 1.0, None).unwrap();
        assert_eq!(n.palette.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["test-box.red", "test-box.glass"]);
        assert_eq!(n.palette[1].alpha, 0.3);
        assert_eq!(n.stats.triangles, 3);
        let ys: Vec<f64> = n.parts.iter().flat_map(|(_, m)| m.positions.iter().map(|p| p[1])).collect();
        assert_eq!(ys.iter().cloned().fold(f64::INFINITY, f64::min), 0.0, "the foot on y = 0");
        assert!(formats::parse_obj("v 0 0 0\nf 1 2 3\n", &[]).is_err());
    }

    #[test]
    fn stl_ply_gltf_and_png() {
        let s = formats::parse_stl(b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nfacet normal 0 0 1\nouter loop\nvertex 1 0 0\nvertex 1 1 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n").unwrap();
        assert_eq!(s.parts[0].positions.len(), 4, "corners welded");
        assert_eq!(s.parts[0].positions[2], [0.0, 0.0, -1.0], "Z-up turned to Y-up");
        let mut bin = vec![0u8; 84 + 50];
        bin[80] = 1;
        for (k, q) in [[0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 3.0]].iter().enumerate() {
            for (i, c) in q.iter().enumerate() {
                bin[84 + 12 + k * 12 + i * 4..84 + 16 + k * 12 + i * 4].copy_from_slice(&c.to_le_bytes());
            }
        }
        assert_eq!(formats::parse_stl(&bin).unwrap().parts[0].positions[2], [0.0, 3.0, 0.0]);
        let ply = b"ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0 255 0 0\n1 0 0 255 0 0\n1 1 0 255 0 0\n0 1 0 255 0 0\n4 0 1 2 3\n";
        let p = formats::parse_ply(ply).unwrap();
        assert_eq!(p.parts[0].faces[0].v.len(), 4);
        assert_eq!(p.parts[0].faces[0].color.as_deref(), Some("#ff0000"));
        // the Grab3D fixture: a GLB with a node tree and an embedded PNG texture
        let glb = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/import/grab3d/dl/sign-panel/light.glb")).unwrap();
        assert_eq!(formats::format_of("", &glb), Some("glb"));
        let (j, b) = formats::split_glb(&glb).unwrap();
        let m = formats::parse_gltf(&j, &b, &HashMap::new()).unwrap();
        assert_eq!(m.parts[0].name, "panel");
        assert_eq!(m.parts[0].positions[2], [2.0, 4.0, 0.0], "the node transforms (scale, then the parent's move)");
        let formats::Img::Bytes(pngb) = &m.images[0] else { panic!("the embedded image") };
        let img = png::decode(pngb).unwrap();
        let mut tex = HashMap::new();
        tex.insert("#0".to_string(), img);
        let n = convert::to_native(&m, "panel", &tex, 1.0, None).unwrap();
        assert!(n.parts[0].1.faces.iter().all(|f| f.color.as_deref() == Some("#0000ff") && f.mat.is_none()), "the texture's colour where the face points (glTF v down)");
        let k = png::decode(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/import/omnimod/models/kenney/food-kit/Textures/colormap.png")).unwrap()).unwrap();
        assert_eq!(k.rgba.len(), k.width * k.height * 4, "a real texture (Kenney's colormap)");
        assert!(png::decode(b"nope").is_err());
    }

    #[test]
    fn a_molecule_from_the_protein_data_bank() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/import/pdb/ETOH.pdb")).unwrap();
        let p = pdb::parse(&text, false).unwrap();
        assert_eq!(p.atoms.len(), 4, "water left out");
        assert_eq!(p.title, "ETHANOL");
        assert_eq!(p.bonds, vec![(2, 3)], "the stated bond (CONECT)");
        assert_eq!(pdb::infer_bonds(&p.atoms, &p.bonds), vec![(0, 1), (1, 2)], "C-C and C-O from distance");
        let l = load(&fixtures(), &Ref::Pdb("etoh".into()), 1.0, None).unwrap();
        let m = l.molecule.unwrap();
        assert_eq!((m.atoms, m.stated, m.inferred), (4, 1, 2));
        let names: Vec<&str> = m.objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, vec!["ETOH.C", "ETOH.O", "ETOH.FE", "ETOH.bonds-stated", "ETOH.bonds-inferred"]);
        assert!(m.objects[4].mesh.faces.iter().all(|f| f.mat.as_deref() == Some("pdb.bond-inferred")));
        // 1.52 Å between the carbons: 0.152 units (1 unit = 1 nm)
        let c = &m.objects[0].mesh;
        let per = c.positions.len() / 2; // (two carbons, the same sphere each)
        let centre = |k: usize| { let ps = &c.positions[k * per..(k + 1) * per]; let n = ps.len() as f64; [ps.iter().map(|p| p[0]).sum::<f64>() / n, ps.iter().map(|p| p[1]).sum::<f64>() / n, ps.iter().map(|p| p[2]).sum::<f64>() / n] };
        let (a, b) = (centre(0), centre(1));
        assert!((((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() - 0.152).abs() < 1e-4);
    }

    #[test]
    fn the_libraries_search_and_load() {
        let f = fixtures();
        let chairs = search(&f, "chair", None, None, 20);
        let mut ids: Vec<&str> = chairs.hits.iter().map(|h| h.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, vec!["kaykit/furniture-bits-1.0/chair_A", "kenney/furniture-kit/chair"]);
        assert!(chairs.hits[0].tris <= chairs.hits[1].tris, "equally good: the lighter first");
        assert!(chairs.errors.iter().any(|(s, _)| s == "3dassets"), "an unreachable source is reported, the others answer");
        assert_eq!(search(&f, "chair", None, Some("kaykit"), 20).hits.len(), 1);
        let ships = search(&f, "spaceship", Some(500), Some("omnimod"), 20);
        assert_eq!(ships.hits.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), vec!["craft_speederA"]);
        assert!(search(&f, "spaceship", Some(100), Some("omnimod"), 20).hits.is_empty(), "--max");
        assert_eq!(search(&f, "chair", None, Some("nope"), 20).errors.len(), 1);
        let chair = load(&f, &Ref::Id { source: "omnimod".into(), id: "kenney/furniture-kit/chair".into() }, 1.0, None).unwrap();
        assert_eq!(chair.palette[0].name, "chair.wood");
        assert_eq!(chair.asset.get("license").str(), Some("CC0-1.0"));
        assert_eq!(chair.asset.get("author").str(), Some("Kenney (kenney.nl)"));
        let kay = load(&f, &Ref::Id { source: "omnimod".into(), id: "kaykit/furniture-bits-1.0/chair_A".into() }, 1.0, None).unwrap();
        assert_eq!(kay.stats.textured, kay.stats.faces, "KayKit: every face coloured from its atlas (found under Textures/)");
        assert!(kay.notes.is_empty());
        let url = load(&f, &Ref::Url(format!("{OMNIMOD_BASE}/models/kenney/food-kit/radish.obj")), 1.0, None).unwrap();
        assert_eq!(url.asset.get("source").str(), Some("url"));
        assert_eq!(url.stats.textured, url.stats.faces, "the MTL and its texture found beside the OBJ");
        assert_eq!(url.parts.len(), 1, "the same group name twice is one part");
        let g = search(&f, "sign", None, Some("grab3d"), 5);
        assert_eq!(g.hits.iter().map(|h| (h.name.as_str(), h.tris)).collect::<Vec<_>>(), vec![("Sign panel", Some(2))]);
        assert_eq!(load(&f, &Ref::Hit(g.hits[0].clone()), 1.0, None).unwrap().stats.triangles, 2, "the light GLB");
        let objs = objects(&kay, "Seat", [1.0, 0.0, 2.0], 90.0);
        assert!(objs.iter().all(|o| o.extra.iter().any(|(k, v)| k == "asset" && v.get("source").str() == Some("omnimod"))));
        let foot = crate::mesh::Bounds::of_points(objs.iter().flat_map(|o| o.mesh.positions.iter()).collect::<Vec<_>>().into_iter()).foot();
        assert!((foot[0] - 1.0).abs() < 1e-6 && foot[1].abs() < 1e-9 && (foot[2] - 2.0).abs() < 1e-6, "its foot where it was put: {foot:?}");
    }
}
