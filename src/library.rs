// The shared model library, 3draft-models (https://github.com/Pengeszikra/3draft-models): its catalogue (index.json)
// and its .3draft files, fetched with the system's `curl` (no crates, so no TLS of our own) and kept in a cache folder,
// so what was seen once also opens offline.
//
//   SPI3DERR_LIBRARY=/path/to/3draft-models   a local checkout instead of the network (also what the tests use)
//   SPI3DERR_LIBRARY_CACHE=/path              the cache folder (default: $XDG_CACHE_HOME or ~/.cache, /spi3derr/3draft-models)
use crate::json::{self, Json};
use std::path::{Path, PathBuf};

pub const BASES: [&str; 2] = ["https://pengeszikra.github.io/3draft-models/", "https://raw.githubusercontent.com/Pengeszikra/3draft-models/main/"];

/// One entry of the scene list: a built-in model (`file` None) or a file of the library.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub value: String,
    pub label: String,
    /// scene, story, game, sky (as the catalogue says); "built-in" for the models inside the program
    pub kind: String,
    pub file: Option<String>,
    pub bytes: u64,
}

fn local() -> Option<PathBuf> {
    std::env::var("SPI3DERR_LIBRARY").ok().filter(|d| !d.is_empty()).map(PathBuf::from)
}

pub fn cache_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("SPI3DERR_LIBRARY_CACHE") {
        if !d.is_empty() {
            return Some(PathBuf::from(d));
        }
    }
    let base = std::env::var("XDG_CACHE_HOME").ok().filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| std::env::var("HOME").ok().filter(|h| !h.is_empty()).map(|h| Path::new(&h).join(".cache")))?;
    Some(base.join("spi3derr").join("3draft-models"))
}

/// A URL's text through `curl` (it follows redirects, fails on HTTP errors, gives up after 60 s; the bytes count into the progress).
fn fetch(url: &str) -> Result<String, String> {
    let (ok, out, err) = crate::progress::curl(&["-fsSL", "--max-time", "60", url]).map_err(|e| format!("curl is needed for the model library ({e})"))?;
    if !ok {
        return Err(format!("{url}: {err}"));
    }
    String::from_utf8(out).map_err(|e| format!("{url}: {e}"))
}

/// The first base that answers.
fn fetch_any(file: &str) -> Result<String, String> {
    let mut err = String::new();
    for b in BASES {
        match fetch(&format!("{b}{file}")) {
            Ok(t) => return Ok(t),
            Err(e) => err = e,
        }
    }
    Err(err)
}

/// Written to a temporary name and renamed: never half a file.
fn keep(file: &str, text: &str) {
    let Some(dir) = cache_dir() else { return };
    let p = dir.join(file);
    if let Some(parent) = p.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let tmp = p.with_extension("part");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

fn cached(file: &str) -> Option<String> {
    std::fs::read_to_string(cache_dir()?.join(file)).ok()
}

/// The entries of an index.json text (format "3draft-models").
pub fn parse_index(text: &str) -> Result<Vec<Entry>, String> {
    let j = json::parse(text).map_err(|e| format!("index.json: {e}"))?;
    let list: Vec<Entry> = j
        .get("scenes")
        .arr()
        .iter()
        .filter_map(|s: &Json| {
            let file = s.get("file").str()?.to_string();
            let value = s.get("value").str().map(String::from).unwrap_or_else(|| file.trim_end_matches(".3draft").to_string());
            Some(Entry { label: s.get("label").str().unwrap_or(&value).to_string(), value, kind: s.get("kind").str().unwrap_or("scene").to_string(), file: Some(file), bytes: s.get("bytes").f(0.0) as u64 })
        })
        .collect();
    if list.is_empty() {
        return Err("index.json: no scenes".into());
    }
    Ok(list)
}

/// The catalogue: the local checkout, else the network (and then it is kept), else the copy kept last time.
/// The second value says where it came from.
pub fn catalogue() -> Result<(Vec<Entry>, &'static str), String> {
    if let Some(d) = local() {
        let t = std::fs::read_to_string(d.join("index.json")).map_err(|e| format!("{}: {e}", d.display()))?;
        return Ok((parse_index(&t)?, "local"));
    }
    crate::progress::step("3draft-models: the catalogue");
    match fetch_any("index.json").and_then(|t| parse_index(&t).map(|l| (l, t))) {
        Ok((l, t)) => {
            keep("index.json", &t);
            Ok((l, "online"))
        }
        Err(e) => match cached("index.json").map(|t| parse_index(&t)) {
            Some(Ok(l)) => Ok((l, "offline: the copy kept last time")),
            _ => Err(format!("the model library is not reachable ({e})")),
        },
    }
}

/// A library file's text if it is here without the network: the local checkout, or the cache when its size is the catalogue's.
pub fn cached_text(e: &Entry) -> Option<String> {
    let file = e.file.as_deref()?;
    if file.contains("..") {
        return None;
    }
    if let Some(d) = local() {
        return std::fs::read_to_string(d.join(file)).ok();
    }
    cached(file).filter(|t| e.bytes == 0 || t.len() as u64 == e.bytes)
}

/// A library file's text: the local checkout, the cache (when its size is the catalogue's), else the network.
pub fn model_text(e: &Entry) -> Result<String, String> {
    let file = e.file.as_deref().ok_or("a built-in model")?;
    if file.contains("..") {
        return Err(format!("{file}: not a library path"));
    }
    if let Some(d) = local() {
        return std::fs::read_to_string(d.join(file)).map_err(|err| format!("{file}: {err}"));
    }
    if let Some(t) = cached(file) {
        if e.bytes == 0 || t.len() as u64 == e.bytes {
            return Ok(t);
        }
    }
    crate::progress::step(format!("3draft-models: {file}"));
    crate::progress::expect(e.bytes);
    match fetch_any(file) {
        Ok(t) => {
            keep(file, &t);
            Ok(t)
        }
        Err(err) => cached(file).ok_or(err),
    }
}

/// The best match for a typed name: exact value, then the start of a value, then a part of a value or a label.
pub fn find<'a>(list: &'a [Entry], q: &str) -> Option<&'a Entry> {
    let q = crate::app::fold(q.trim());
    let v = |e: &Entry| crate::app::fold(&e.value);
    list.iter()
        .find(|e| v(e) == q)
        .or_else(|| list.iter().find(|e| v(e).starts_with(&q)))
        .or_else(|| list.iter().find(|e| v(e).contains(&q) || crate::app::fold(&e.label).contains(&q)))
}

/// The entries a filter keeps: every word in the value, the label or the kind.
pub fn filter<'a>(list: &'a [Entry], q: &str) -> Vec<&'a Entry> {
    let words: Vec<String> = crate::app::fold(q).split_whitespace().map(String::from).collect();
    let mut hits: Vec<&Entry> = list
        .iter()
        .filter(|e| {
            let hay = crate::app::fold(&format!("{} {} {}", e.value, e.label, e.kind));
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect();
    // the names that start with the first word first, then the names that hold it, then the rest (the order kept within)
    if let Some(w) = words.first() {
        let rank = |e: &Entry| {
            let v = crate::app::fold(&e.value);
            if v.starts_with(w.as_str()) || v.split(['-', '/', ' ']).any(|p| p.starts_with(w.as_str())) {
                0
            } else if v.contains(w.as_str()) {
                1
            } else {
                2
            }
        };
        hits.sort_by_key(|e| rank(e));
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = r#"{"format":"3draft-models","version":1,"scenes":[
      {"value":"bridge","label":"Stone bridge","file":"bridge.3draft","kind":"scene","bytes":10},
      {"value":"lark-4","label":"LARK–4C — crew and cargo lander","file":"lark-4.3draft","kind":"scene","bytes":20},
      {"value":"lark-4-story","label":"Story: Last Light","file":"lark-4-story.3draft","kind":"story"},
      {"value":"dockhand","label":"Dockhand","file":"modular-characters/dockhand.3draft","kind":"scene"}]}"#;

    #[test]
    fn reads_the_catalogue() {
        let l = parse_index(INDEX).unwrap();
        assert_eq!(l.len(), 4);
        assert_eq!(l[1].label, "LARK–4C — crew and cargo lander");
        assert_eq!(l[2].kind, "story");
        assert_eq!(l[3].file.as_deref(), Some("modular-characters/dockhand.3draft"));
        assert!(parse_index(r#"{"scenes":[]}"#).is_err());
    }

    #[test]
    fn finds_and_filters() {
        let l = parse_index(INDEX).unwrap();
        assert_eq!(find(&l, "lark").unwrap().value, "lark-4");
        assert_eq!(find(&l, "Stone").unwrap().value, "bridge");
        assert_eq!(find(&l, "LARK-4").unwrap().value, "lark-4");
        assert_eq!(filter(&l, "lark story").len(), 1);
        assert_eq!(filter(&l, "").len(), 4);
        assert_eq!(filter(&l, "lander").len(), 1);
        assert_eq!(filter(&l, "dock")[0].value, "dockhand");
        assert_eq!(filter(&l, "story")[0].value, "lark-4-story"); // a word of the name before the kind
    }
}
