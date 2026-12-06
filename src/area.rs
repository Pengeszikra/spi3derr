// /area: a piece of the real world as a model, without AI: the terrain, the roads and the buildings of an area, from open
// data, the same every time for the same area. 1 unit = 1 metre; X east, Y up, Z south (as the Pomáz–Csobánka map).
//
//   OpenStreetMap (Overpass API): the buildings (footprints; height, levels where mapped) and the roads (type, width)
//   Copernicus DEM GLO-30 (the cloud-optimised GeoTIFFs on AWS open data): the surface's height, ~30 m a pixel; only the tiles
//   of the GeoTIFF the area needs are fetched (HTTP ranges), smoothed a little (it is a surface model: trees and houses
//   are in it)
//   Nominatim: a place's name to its position (/area Pomáz)
//
// The downloads go through curl (as the model library), the rest is plain Rust: the TIFF, its DEFLATE tiles and floating
// point predictor, the projection, the terrain mesh, the roads draped on it, the buildings standing on it (ear-clipped
// roofs), cut into 500 m tiles so the renderer can leave out what is not in view.
use crate::json::{self, Json};
use crate::math::*;
use crate::mesh::{Face, Mesh};
use crate::scene::{Material, Object, Scene};

pub const TILE: f64 = 500.0;
const UA: &str = concat!("spi3derr/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Pengeszikra/spi3derr)");
const OVERPASS: [&str; 3] = ["https://overpass-api.de/api/interpreter", "https://overpass.kumi.systems/api/interpreter", "https://maps.mail.ru/osm/tools/overpass/api/interpreter"];
const DEM_BASE: &str = "https://copernicus-dem-30m.s3.amazonaws.com";
pub const MAX_SIDE: f64 = 8000.0;

/// What to fetch: a box in degrees (south, west, north, east), how to call it, and how fine (`res`, 1 … 6, 0: the default).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Req {
    pub s: f64,
    pub w: f64,
    pub n: f64,
    pub e: f64,
    pub label: String,
    pub res: u8,
}

/// The resolution levels (`res 1` … `res 6`): the terrain grid's step in metres and its most cells a side. The heights are
/// Copernicus' ~30 m: a finer grid than that adds no new hills, but follows the surface closer (bilinear between the
/// samples), drapes the roads closer to it and gives the edit tools more points. 2 is what /area gave before. The most cells a
/// side keep a big area within about 3 million triangles (a big area at a high level is then coarser than its step).
pub const RES: [(f64, usize); 6] = [(50.0, 160), (25.0, 320), (12.0, 640), (8.0, 800), (5.0, 1000), (3.0, 1200)];
pub const RES_DEFAULT: u8 = 2;

impl Req {
    /// The level in use (1 … 6).
    pub fn level(&self) -> u8 {
        if self.res == 0 { RES_DEFAULT } else { self.res.clamp(1, RES.len() as u8) }
    }
}

/// "res 3", "res=3", "res3" (also "detail"): the level, taken out of the words.
pub fn take_res(arg: &str) -> Result<(String, u8), String> {
    let words: Vec<&str> = arg.split_whitespace().collect();
    let mut out = vec![];
    let mut res = 0u8;
    let mut k = 0;
    while k < words.len() {
        let w = words[k].to_lowercase();
        let key = ["res", "detail"].iter().find(|p| w.starts_with(**p)).copied();
        if let Some(key) = key {
            let rest = w[key.len()..].trim_start_matches(['=', ':']);
            let v = if rest.is_empty() {
                k += 1;
                words.get(k).copied().unwrap_or("")
            } else {
                rest
            };
            let n: u8 = v.parse().map_err(|_| format!("/area: res 1 … {} (the higher, the finer; {RES_DEFAULT} is the default)", RES.len()))?;
            if n == 0 || n as usize > RES.len() {
                return Err(format!("/area: res 1 … {} (the higher, the finer; {RES_DEFAULT} is the default)", RES.len()));
            }
            res = n;
        } else {
            out.push(words[k]);
        }
        k += 1;
    }
    Ok((out.join(" "), res))
}

impl Req {
    pub fn centre(&self) -> (f64, f64) {
        ((self.s + self.n) / 2.0, (self.w + self.e) / 2.0)
    }
}

/// Metres a degree of latitude and of longitude at a latitude (WGS 84, the usual series).
pub fn metres_per_degree(lat: f64) -> (f64, f64) {
    let p = lat.to_radians();
    (111132.954 - 559.822 * (2.0 * p).cos() + 1.175 * (4.0 * p).cos(), 111412.84 * p.cos() - 93.5 * (3.0 * p).cos())
}

/// "3km", "800m", "1.5 km", "2" (km) → metres.
pub fn parse_size(t: &str) -> Option<f64> {
    let t = t.trim().to_lowercase();
    let (n, k) = if let Some(n) = t.strip_suffix("km") { (n, 1000.0) } else if let Some(n) = t.strip_suffix('m') { (n, 1.0) } else { (t.as_str(), 1000.0) };
    let v: f64 = n.trim().replace(',', ".").parse().ok()?;
    (v.is_finite() && v > 0.0).then_some(v * k)
}

/// The box `side` metres wide round a point.
pub fn around(lat: f64, lon: f64, side: f64, label: String) -> Req {
    let (ml, mo) = metres_per_degree(lat);
    let (dl, dn) = (side / 2.0 / ml, side / 2.0 / mo);
    Req { s: lat - dl, w: lon - dn, n: lat + dl, e: lon + dn, label, res: 0 }
}

/// /area's words: "47.6475 19.002 [3km]", "47.62 18.95 47.67 19.05" (south west north east), or "Pomáz [3km]".
/// A name needs Nominatim: `find` looks it up (centre, and its box when no size is given).
pub fn parse(arg: &str, find: &dyn Fn(&str) -> Result<(f64, f64, Option<[f64; 4]>), String>) -> Result<Req, String> {
    let (arg, res) = take_res(arg)?;
    parse_words(&arg, find).map(|r| Req { res, ..r })
}

fn parse_words(arg: &str, find: &dyn Fn(&str) -> Result<(f64, f64, Option<[f64; 4]>), String>) -> Result<Req, String> {
    let words: Vec<&str> = arg.split_whitespace().collect();
    let nums: Vec<f64> = words.iter().map_while(|w| w.trim_end_matches(',').replace(',', ".").parse::<f64>().ok()).collect();
    let bad = |v: &[f64]| v.iter().any(|x| !x.is_finite());
    let check = |r: Req| -> Result<Req, String> {
        let (ml, mo) = metres_per_degree((r.s + r.n) / 2.0);
        let (h, w) = ((r.n - r.s) * ml, (r.e - r.w) * mo);
        if !(r.s < r.n && r.w < r.e && r.s >= -85.0 && r.n <= 85.0) {
            return Err("/area: south < north, west < east".into());
        }
        if h > MAX_SIDE * 1.01 || w > MAX_SIDE * 1.01 {
            return Err(format!("/area: at most {} km a side (this is {:.1} × {:.1} km)", MAX_SIDE / 1000.0, w / 1000.0, h / 1000.0));
        }
        Ok(r)
    };
    if nums.len() >= 4 && !bad(&nums[..4]) {
        let (s, w, n, e) = (nums[0], nums[1], nums[2], nums[3]);
        return check(Req { s, w, n, e, label: format!("{s:.4}, {w:.4} – {n:.4}, {e:.4}"), res: 0 });
    }
    if nums.len() >= 2 && !bad(&nums[..2]) {
        let side = words.get(2).and_then(|w| parse_size(w)).unwrap_or(2000.0);
        return check(around(nums[0], nums[1], side, format!("{:.4}, {:.4} ({})", nums[0], nums[1], side_text(side))));
    }
    if words.is_empty() {
        return Err("/area 47.6475 19.002 3km · /area Pomáz 2km res 4 · /area south west north east".into());
    }
    // a name, perhaps a size at the end
    let (name, side) = match words.last().and_then(|w| parse_size(w).filter(|_| w.chars().next().is_some_and(|c| c.is_ascii_digit()))) {
        Some(side) if words.len() > 1 => (words[..words.len() - 1].join(" "), Some(side)),
        _ => (words.join(" "), None),
    };
    let (lat, lon, bbox) = find(&name)?;
    match (side, bbox) {
        (Some(side), _) => check(around(lat, lon, side, format!("{name} ({})", side_text(side)))),
        (None, Some([s, n, w, e])) => {
            // the place's own box, but not bigger than the limit (then round its middle)
            let (ml, mo) = metres_per_degree(lat);
            if (n - s) * ml <= MAX_SIDE && (e - w) * mo <= MAX_SIDE && n > s && e > w {
                check(Req { s, w, n, e, label: name, res: 0 })
            } else {
                check(around(lat, lon, MAX_SIDE.min(4000.0), format!("{name} (4 km)")))
            }
        }
        (None, None) => check(around(lat, lon, 2000.0, format!("{name} (2 km)"))),
    }
}

fn side_text(m: f64) -> String {
    if m >= 1000.0 { format!("{} km", (m / 100.0).round() / 10.0) } else { format!("{m:.0} m") }
}

// ---- downloads (curl)

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let mut all = vec!["-fsSL", "--max-time", "120", "-A", UA];
    all.extend_from_slice(args);
    let (ok, out, err) = crate::progress::curl(&all).map_err(|e| format!("curl is needed for /area ({e})"))?;
    if !ok {
        return Err(err);
    }
    Ok(out)
}

/// Nominatim: a place → its middle and box [south, north, west, east].
pub fn nominatim(q: &str) -> Result<(f64, f64, Option<[f64; 4]>), String> {
    crate::progress::step(format!("Nominatim: where is {q}"));
    let url = format!("https://nominatim.openstreetmap.org/search?format=json&limit=1&q={}", urlencode(q));
    let t = curl(&[&url]).map_err(|e| format!("Nominatim: {e}"))?;
    let j = json::parse(&String::from_utf8_lossy(&t))?;
    let hit = j.arr().first().ok_or(format!("no place called {q:?}"))?;
    let num = |v: &Json| v.str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.num());
    let (lat, lon) = (num(hit.get("lat")).ok_or("Nominatim: no lat")?, num(hit.get("lon")).ok_or("Nominatim: no lon")?);
    let b: Vec<f64> = hit.get("boundingbox").arr().iter().filter_map(num).collect();
    Ok((lat, lon, (b.len() == 4).then(|| [b[0], b[1], b[2], b[3]])))
}

fn urlencode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The Overpass query: the buildings and the roads in the box, with their points (out geom).
pub fn overpass_query(r: &Req) -> String {
    let bb = format!("{:.6},{:.6},{:.6},{:.6}", r.s, r.w, r.n, r.e);
    format!("[out:json][timeout:120];(way[\"building\"]({bb});way[\"highway\"]({bb}););out geom;")
}

pub fn fetch_osm(r: &Req) -> Result<Json, String> {
    let q = format!("data={}", overpass_query(r));
    let mut err = String::new();
    for (i, u) in OVERPASS.iter().enumerate() {
        let host = u.split('/').nth(2).unwrap_or(u);
        crate::progress::step(format!("OpenStreetMap: the roads and the buildings ({host}{})", if i > 0 { ", once more" } else { "" }));
        match curl(&["--data-urlencode", &q.replacen("data=", "data=", 1), u]) {
            Ok(t) => {
                let j = json::parse(&String::from_utf8_lossy(&t)).map_err(|e| format!("Overpass: {e}"))?;
                if let Some(r) = j.get("remark").str().filter(|r| r.contains("error")) {
                    err = format!("Overpass ({u}): {r}");
                    continue;
                }
                return Ok(j);
            }
            Err(e) => err = format!("Overpass ({u}): {e}"),
        }
    }
    Err(err)
}

// ---- the elevation model

/// A height grid: rows from the north, columns from the west; lat/lon of the first pixel's centre and the steps (degrees).
#[derive(Clone, Debug)]
pub struct Dem {
    pub lat0: f64,
    pub lon0: f64,
    pub dlat: f64,
    pub dlon: f64,
    pub w: usize,
    pub h: usize,
    pub z: Vec<f32>,
}

impl Dem {
    /// The height at a point (bilinear between the pixel centres; outside: the nearest edge).
    pub fn at(&self, lat: f64, lon: f64) -> f64 {
        let fx = ((lon - self.lon0) / self.dlon).clamp(0.0, (self.w - 1) as f64);
        let fy = ((self.lat0 - lat) / self.dlat).clamp(0.0, (self.h - 1) as f64);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
        let g = |x: usize, y: usize| self.z[y * self.w + x] as f64;
        let a = g(x0, y0) * (1.0 - tx) + g(x1, y0) * tx;
        let b = g(x0, y1) * (1.0 - tx) + g(x1, y1) * tx;
        a * (1.0 - ty) + b * ty
    }
    /// Gaussian smoothing (sigma in pixels): the surface model's trees and roofs flattened a little.
    pub fn smooth(&mut self, sigma: f64) {
        let r = (sigma * 3.0).ceil() as i64;
        let k: Vec<f64> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp()).collect();
        let sum: f64 = k.iter().sum();
        let pass = |src: &[f32], w: usize, h: usize, horiz: bool| -> Vec<f32> {
            let mut out = vec![0f32; src.len()];
            for y in 0..h {
                for x in 0..w {
                    let mut acc = 0.0;
                    for (j, kv) in k.iter().enumerate() {
                        let o = j as i64 - r;
                        let (xx, yy) = if horiz { ((x as i64 + o).clamp(0, w as i64 - 1) as usize, y) } else { (x, (y as i64 + o).clamp(0, h as i64 - 1) as usize) };
                        acc += src[yy * w + xx] as f64 * kv;
                    }
                    out[y * w + x] = (acc / sum) as f32;
                }
            }
            out
        };
        let a = pass(&self.z, self.w, self.h, true);
        self.z = pass(&a, self.w, self.h, false);
    }
}

/// The parts of a tiled GeoTIFF that are read: size, tiles, compression, georeference.
#[derive(Debug)]
pub struct Tiff {
    pub w: usize,
    pub h: usize,
    pub tw: usize,
    pub th: usize,
    pub bits: u16,
    pub format: u16,
    pub compression: u16,
    pub predictor: u16,
    pub offsets: Vec<u64>,
    pub counts: Vec<u64>,
    /// the top left corner of the top left pixel (lon, lat), the pixel size (degrees)
    pub origin: (f64, f64),
    pub scale: (f64, f64),
}

/// Reads a TIFF's first IFD through `read(offset, len)` (a file, or HTTP ranges).
pub fn tiff_header(read: &mut dyn FnMut(u64, usize) -> Result<Vec<u8>, String>) -> Result<Tiff, String> {
    let head = read(0, 16)?;
    if head.len() < 8 {
        return Err("TIFF: too short".into());
    }
    let le = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Err("not a TIFF".into()),
    };
    let u16_ = |b: &[u8]| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let u32_ = |b: &[u8]| if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) };
    let u64_ = |b: &[u8]| if le { u64::from_le_bytes(b[..8].try_into().unwrap()) } else { u64::from_be_bytes(b[..8].try_into().unwrap()) };
    let big = u16_(&head[2..]) == 43;
    if !big && u16_(&head[2..]) != 42 {
        return Err("not a TIFF".into());
    }
    let ifd = if big { u64_(&head[8..]) } else { u32_(&head[4..]) as u64 };
    let n_size = if big { 8 } else { 2 };
    let nb = read(ifd, n_size)?;
    let n = if big { u64_(&nb) as usize } else { u16_(&nb) as usize };
    let esz = if big { 20 } else { 12 };
    let entries = read(ifd + n_size as u64, n * esz)?;
    let mut t = Tiff { w: 0, h: 0, tw: 0, th: 0, bits: 0, format: 1, compression: 1, predictor: 1, offsets: vec![], counts: vec![], origin: (0.0, 0.0), scale: (0.0, 0.0) };
    let mut tie = vec![];
    let mut sc = vec![];
    let mut strips = (vec![], vec![], 0usize);
    for k in 0..n {
        let e = &entries[k * esz..(k + 1) * esz];
        let (tag, typ) = (u16_(e), u16_(&e[2..]));
        let count = if big { u64_(&e[4..]) as usize } else { u32_(&e[4..]) as usize };
        let size = match typ {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 | 16 | 17 | 18 => 8,
            _ => continue,
        };
        let inline = if big { 8 } else { 4 };
        let raw = if size * count <= inline { e[if big { 12 } else { 8 }..][..size * count].to_vec() } else { read(if big { u64_(&e[12..]) } else { u32_(&e[8..]) as u64 }, size * count)? };
        let ints = |raw: &[u8]| -> Vec<u64> {
            (0..count)
                .map(|i| match typ {
                    3 | 8 => u16_(&raw[i * 2..]) as u64,
                    4 | 9 => u32_(&raw[i * 4..]) as u64,
                    16 | 17 | 18 => u64_(&raw[i * 8..]),
                    _ => raw[i] as u64,
                })
                .collect()
        };
        let dbl = |raw: &[u8]| -> Vec<f64> { (0..count).map(|i| f64::from_bits(u64_(&raw[i * 8..]))).collect() };
        match tag {
            256 => t.w = ints(&raw)[0] as usize,
            257 => t.h = ints(&raw)[0] as usize,
            258 => t.bits = ints(&raw)[0] as u16,
            259 => t.compression = ints(&raw)[0] as u16,
            317 => t.predictor = ints(&raw)[0] as u16,
            322 => t.tw = ints(&raw)[0] as usize,
            323 => t.th = ints(&raw)[0] as usize,
            324 => t.offsets = ints(&raw),
            325 => t.counts = ints(&raw),
            273 => strips.0 = ints(&raw),
            279 => strips.1 = ints(&raw),
            278 => strips.2 = ints(&raw)[0] as usize,
            339 => t.format = ints(&raw)[0] as u16,
            33550 if typ == 12 => sc = dbl(&raw),
            33922 if typ == 12 => tie = dbl(&raw),
            _ => {}
        }
    }
    if t.offsets.is_empty() {
        // strips: tiles as wide as the image
        t.offsets = strips.0;
        t.counts = strips.1;
        t.tw = t.w;
        t.th = if strips.2 > 0 { strips.2 } else { t.h };
    }
    if sc.len() < 2 || tie.len() < 6 {
        return Err("TIFF: no georeference (ModelPixelScale, ModelTiepoint)".into());
    }
    t.scale = (sc[0], sc[1]);
    t.origin = (tie[3] - tie[0] * sc[0], tie[4] + tie[1] * sc[1]);
    if t.w == 0 || t.h == 0 || t.tw == 0 || t.th == 0 || t.offsets.len() != t.counts.len() {
        return Err("TIFF: no tiles".into());
    }
    Ok(t)
}

/// One tile's heights (tw × th), decompressed and with the predictor undone.
pub fn tiff_tile(t: &Tiff, data: &[u8]) -> Result<Vec<f32>, String> {
    let raw = match t.compression {
        1 => data.to_vec(),
        8 | 32946 => crate::inflate::zlib(data)?,
        5 => lzw(data, t.tw * t.th * (t.bits as usize / 8))?,
        c => return Err(format!("TIFF: compression {c} is not read")),
    };
    let (w, h) = (t.tw, t.th);
    let bps = (t.bits / 8) as usize;
    if raw.len() < w * h * bps {
        return Err("TIFF: a tile is short".into());
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let row = &raw[y * w * bps..(y + 1) * w * bps];
        match (t.predictor, t.bits, t.format) {
            (3, 32, _) => {
                // floating point predictor: bytes differenced along the row, then split by significance (big end first)
                let mut b = row.to_vec();
                for i in 1..b.len() {
                    b[i] = b[i].wrapping_add(b[i - 1]);
                }
                for x in 0..w {
                    out[y * w + x] = f32::from_be_bytes([b[x], b[w + x], b[2 * w + x], b[3 * w + x]]);
                }
            }
            (p, 32, 3) => {
                for x in 0..w {
                    let c = &row[x * 4..x * 4 + 4];
                    out[y * w + x] = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                }
                if p == 2 {
                    return Err("TIFF: predictor 2 on floats".into());
                }
            }
            (p, 16, f) => {
                let mut prev = 0i32;
                for x in 0..w {
                    let v = i16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as i32;
                    let v = if p == 2 { (prev + v) as i16 as i32 } else { v };
                    prev = v;
                    out[y * w + x] = if f == 1 { v as u16 as f32 } else { v as f32 };
                }
            }
            (p, b, f) => return Err(format!("TIFF: {b}-bit samples (format {f}, predictor {p}) are not read")),
        }
    }
    Ok(out)
}

/// TIFF's LZW (codes most significant bit first, 9 to 12 bits, the code width growing one code early).
pub fn lzw(d: &[u8], want: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(want);
    let mut dict: Vec<Vec<u8>> = (0..256).map(|i| vec![i as u8]).collect();
    dict.push(vec![]);
    dict.push(vec![]); // 256 clear, 257 end
    let (mut pos, mut width) = (0usize, 9u32);
    let mut prev: Option<usize> = None;
    let code_at = |pos: usize, width: u32| -> Option<usize> {
        let mut v = 0usize;
        for k in 0..width as usize {
            let bit = pos + k;
            let byte = *d.get(bit / 8)?;
            v = (v << 1) | ((byte >> (7 - bit % 8)) & 1) as usize;
        }
        Some(v)
    };
    while let Some(code) = code_at(pos, width) {
        pos += width as usize;
        if code == 257 {
            break;
        }
        if code == 256 {
            dict.truncate(258);
            width = 9;
            prev = None;
            continue;
        }
        let entry = if code < dict.len() {
            dict[code].clone()
        } else if let Some(p) = prev {
            let mut e = dict[p].clone();
            e.push(dict[p][0]);
            e
        } else {
            return Err("LZW: a bad code".into());
        };
        out.extend_from_slice(&entry);
        if let Some(p) = prev {
            let mut n = dict[p].clone();
            n.push(entry[0]);
            dict.push(n);
        }
        prev = Some(code);
        width = match dict.len() + 1 {
            n if n >= 2048 => 12,
            n if n >= 1024 => 11,
            n if n >= 512 => 10,
            _ => 9,
        };
        if out.len() >= want {
            break;
        }
    }
    Ok(out)
}

/// The heights of a box from one GeoTIFF (only the tiles it touches are read), as a Dem.
pub fn dem_from_tiff(read: &mut dyn FnMut(u64, usize) -> Result<Vec<u8>, String>, r: &Req) -> Result<Dem, String> {
    let t = tiff_header(read)?;
    let (ox, oy) = t.origin;
    let (sx, sy) = t.scale;
    let pad = 3.0; // pixels around for the smoothing
    let c0 = (((r.w - ox) / sx).floor() - pad).max(0.0) as usize;
    let c1 = ((((r.e - ox) / sx).ceil() + pad) as usize).min(t.w);
    let r0 = (((oy - r.n) / sy).floor() - pad).max(0.0) as usize;
    let r1 = ((((oy - r.s) / sy).ceil() + pad) as usize).min(t.h);
    if c0 >= c1 || r0 >= r1 {
        return Err("the area is outside the elevation tile".into());
    }
    let (w, h) = (c1 - c0, r1 - r0);
    let mut z = vec![0f32; w * h];
    let across = t.w.div_ceil(t.tw);
    for ty in r0 / t.th..=(r1 - 1) / t.th {
        for tx in c0 / t.tw..=(c1 - 1) / t.tw {
            let k = ty * across + tx;
            let (off, len) = (*t.offsets.get(k).ok_or("TIFF: a tile is missing")?, *t.counts.get(k).ok_or("TIFF: a tile is missing")? as usize);
            let data = read(off, len)?;
            let tile = tiff_tile(&t, &data)?;
            for yy in 0..t.th {
                let row = ty * t.th + yy;
                if row < r0 || row >= r1 {
                    continue;
                }
                for xx in 0..t.tw {
                    let col = tx * t.tw + xx;
                    if col < c0 || col >= c1 {
                        continue;
                    }
                    let v = tile[yy * t.tw + xx];
                    z[(row - r0) * w + (col - c0)] = if v.is_finite() && v > -1000.0 { v } else { 0.0 };
                }
            }
        }
    }
    Ok(Dem { lat0: oy - (r0 as f64 + 0.5) * sy, lon0: ox + (c0 as f64 + 0.5) * sx, dlat: sy, dlon: sx, w, h, z })
}

/// The Copernicus GLO-30 tile names of a box (1° tiles named by their south west corner).
pub fn dem_tiles(r: &Req) -> Vec<String> {
    let mut v = vec![];
    for lat in r.s.floor() as i64..=r.n.floor() as i64 {
        for lon in r.w.floor() as i64..=r.e.floor() as i64 {
            let ns = if lat < 0 { format!("S{:02}", -lat) } else { format!("N{lat:02}") };
            let ew = if lon < 0 { format!("W{:03}", -lon) } else { format!("E{lon:03}") };
            v.push(format!("Copernicus_DSM_COG_10_{ns}_00_{ew}_00_DEM"));
        }
    }
    v
}

/// The heights of the box from Copernicus GLO-30 on AWS (HTTP ranges: a few hundred kilobytes, not the whole tiles). A box over
/// several tiles: their grids pasted into one (same pixel size within a band of latitude).
pub fn fetch_dem(r: &Req) -> Result<Dem, String> {
    let mut parts = vec![];
    let tiles = dem_tiles(r);
    for (i, name) in tiles.iter().enumerate() {
        crate::progress::step(if tiles.len() > 1 { format!("Copernicus DEM: the heights, tile {}/{}", i + 1, tiles.len()) } else { "Copernicus DEM: the heights".to_string() });
        let url = format!("{DEM_BASE}/{name}/{name}.tif");
        // the header and the tile tables come in the first 64 kB: fetched once, the small reads served from it
        let mut head: Option<Vec<u8>> = None;
        let mut read = |off: u64, len: usize| -> Result<Vec<u8>, String> {
            let get = |a: u64, b: u64| curl(&["-r", &format!("{a}-{b}"), &url]).map_err(|e| format!("Copernicus DEM: {e}"));
            if off + len as u64 <= 65536 {
                if head.is_none() {
                    head = Some(get(0, 65535)?);
                }
                let h = head.as_ref().unwrap();
                if (off as usize + len) <= h.len() {
                    return Ok(h[off as usize..off as usize + len].to_vec());
                }
            }
            get(off, off + len as u64 - 1)
        };
        match dem_from_tiff(&mut read, r) {
            Ok(d) => parts.push(d),
            Err(e) if e.contains("404") || e.contains("403") => {} // (sea: no tile)
            Err(e) => return Err(e),
        }
    }
    let first = parts.first().ok_or("Copernicus DEM: no tile for this area (sea?)")?;
    if parts.len() == 1 {
        return Ok(parts.remove(0));
    }
    // paste: a grid spanning them all at the first's pixel size, each point from the part that has it
    let (dlat, dlon) = (first.dlat, first.dlon);
    let lat0 = parts.iter().map(|p| p.lat0).fold(f64::NEG_INFINITY, f64::max);
    let lon0 = parts.iter().map(|p| p.lon0).fold(f64::INFINITY, f64::min);
    let lat1 = parts.iter().map(|p| p.lat0 - (p.h - 1) as f64 * p.dlat).fold(f64::INFINITY, f64::min);
    let lon1 = parts.iter().map(|p| p.lon0 + (p.w - 1) as f64 * p.dlon).fold(f64::NEG_INFINITY, f64::max);
    let (w, h) = (((lon1 - lon0) / dlon).round() as usize + 1, ((lat0 - lat1) / dlat).round() as usize + 1);
    let mut z = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (lat, lon) = (lat0 - y as f64 * dlat, lon0 + x as f64 * dlon);
            if let Some(p) = parts.iter().find(|p| lat <= p.lat0 + p.dlat / 2.0 && lat >= p.lat0 - (p.h as f64 - 0.5) * p.dlat && lon >= p.lon0 - p.dlon / 2.0 && lon <= p.lon0 + (p.w as f64 - 0.5) * p.dlon) {
                z[y * w + x] = p.at(lat, lon) as f32;
            }
        }
    }
    Ok(Dem { lat0, lon0, dlat, dlon, w, h, z })
}

// ---- the model

struct Proj {
    lat0: f64,
    lon0: f64,
    ml: f64,
    mo: f64,
}

impl Proj {
    fn xz(&self, lat: f64, lon: f64) -> (f64, f64) {
        ((lon - self.lon0) * self.mo, -(lat - self.lat0) * self.ml)
    }
    fn latlon(&self, x: f64, z: f64) -> (f64, f64) {
        (self.lat0 - z / self.ml, self.lon0 + x / self.mo)
    }
}

/// A road's width (metres): its `width`, else by its kind; None: left out (private driveways, areas, proposals).
fn road_width(t: &Json) -> Option<(f64, &'static str)> {
    let hw = t.get("highway").str()?;
    if t.get("area").str() == Some("yes") || matches!(t.get("service").str(), Some("driveway" | "parking_aisle" | "drive-through")) || matches!(t.get("access").str(), Some("private" | "no")) {
        return None;
    }
    let (w, class) = match hw {
        "motorway" | "trunk" => (11.0, "main"),
        "motorway_link" | "trunk_link" => (6.0, "main"),
        "primary" | "primary_link" => (8.0, "main"),
        "secondary" | "secondary_link" => (7.0, "main"),
        "tertiary" | "tertiary_link" => (6.5, "street"),
        "residential" | "unclassified" => (5.5, "street"),
        "living_street" | "pedestrian" => (4.5, "plaza"),
        "service" => (3.5, "street"),
        "track" => (3.0, "track"),
        "footway" | "path" | "cycleway" | "bridleway" | "steps" => (1.8, "path"),
        "proposed" | "construction" | "platform" | "corridor" | "elevator" | "bus_stop" | "raceway" => return None,
        _ => (4.0, "street"),
    };
    let tagged = t.get("width").str().and_then(|s| s.trim_end_matches('m').trim().replace(',', ".").parse::<f64>().ok()).filter(|w| *w > 0.5 && *w < 60.0);
    Some((tagged.unwrap_or(w), class))
}

/// A building's height (metres): `height`, else levels × 3 (+ a roof), else by its kind.
fn building_height(t: &Json) -> f64 {
    let num = |k: &str| t.get(k).str().and_then(|s| s.split_whitespace().next().map(|x| x.trim_end_matches('m').replace(',', ".")).and_then(|x| x.parse::<f64>().ok()));
    if let Some(h) = num("height").filter(|h| *h > 1.0 && *h < 900.0) {
        return h;
    }
    if let Some(l) = num("building:levels").filter(|l| *l >= 1.0 && *l < 200.0) {
        return l * 3.0 + if num("roof:levels").unwrap_or(0.0) > 0.0 { 2.5 } else { 1.0 };
    }
    match t.get("building").str().unwrap_or("yes") {
        "garage" | "garages" | "shed" | "carport" | "hut" | "kiosk" | "roof" => 3.0,
        "house" | "detached" | "semidetached_house" | "bungalow" | "farm_auxiliary" | "barn" | "cabin" => 5.5,
        "apartments" | "residential" | "dormitory" | "hotel" => 12.0,
        "church" | "cathedral" | "chapel" => 14.0,
        "industrial" | "warehouse" | "retail" | "commercial" | "supermarket" => 8.0,
        "school" | "office" | "public" | "civic" | "hospital" | "university" => 10.0,
        _ => 6.0,
    }
}

/// Ear clipping: a simple polygon (x, z, counter-clockwise seen from above, i.e. from +y) into triangles.
pub fn ear_clip(p: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n < 3 {
        return vec![];
    }
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = vec![];
    // seen from +y with x east and z south, counter-clockwise has a negative x-z area (z points the other way)
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let inside = |q: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)| cross(a, b, q) <= 0.0 && cross(b, c, q) <= 0.0 && cross(c, a, q) <= 0.0;
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (p[ia], p[ib], p[ic]);
            if cross(a, b, c) >= 0.0 {
                continue; // not convex here
            }
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && inside(p[j], a, b, c)) {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(i);
            cut = true;
            break;
        }
        if !cut {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    } else if idx.len() > 3 {
        for k in 1..idx.len() - 1 {
            out.push([idx[0], idx[k], idx[k + 1]]); // (a degenerate rest: a fan)
        }
    }
    out
}

struct Part {
    m: Mesh,
    at: std::collections::HashMap<(u64, u64, u64), u32>,
}

impl Part {
    fn new() -> Part {
        Part { m: Mesh { positions: vec![], faces: vec![] }, at: Default::default() }
    }
    fn pt(&mut self, p: V3) -> u32 {
        let k = ((p[0] * 1000.0).round().to_bits(), (p[1] * 1000.0).round().to_bits(), (p[2] * 1000.0).round().to_bits());
        if let Some(&i) = self.at.get(&k) {
            return i;
        }
        let i = self.m.positions.len() as u32;
        self.m.positions.push([(p[0] * 1000.0).round() / 1000.0, (p[1] * 1000.0).round() / 1000.0, (p[2] * 1000.0).round() / 1000.0]);
        self.at.insert(k, i);
        i
    }
    fn face(&mut self, pts: &[V3], mat: &str) {
        let v: Vec<u32> = pts.iter().map(|p| self.pt(*p)).collect();
        self.m.faces.push(Face { v, mat: Some(mat.to_string()), color: None, extra: vec![] });
    }
}

/// The model: the terrain (heights from `dem`, flat without), the roads, the buildings, in 500 m tiles.
pub fn make(r: &Req, osm: &Json, dem: Option<&Dem>, retrieved: &str) -> Scene {
    let (clat, clon) = r.centre();
    let (ml, mo) = metres_per_degree(clat);
    let pj = Proj { lat0: clat, lon0: clon, ml, mo };
    let (x0, z1) = pj.xz(r.s, r.w);
    let (x1, z0) = pj.xz(r.n, r.e);
    let base = dem.map(|d| d.at(clat, clon)).unwrap_or(0.0);
    let ground = |x: f64, z: f64| -> f64 {
        match dem {
            Some(d) => {
                let (lat, lon) = pj.latlon(x, z);
                d.at(lat, lon) - base
            }
            None => 0.0,
        }
    };
    // the terrain grid: by the level (res 2: ~25 m, at most 320 cells a side)
    let (fine, most) = RES[r.level() as usize - 1];
    let step = ((x1 - x0).max(z1 - z0) / most as f64).max(fine);
    let (nx, nz) = (((x1 - x0) / step).ceil() as usize, ((z1 - z0) / step).ceil() as usize);
    let gx = |i: usize| (x0 + i as f64 * step).min(x1);
    let gz = |j: usize| (z0 + j as f64 * step).min(z1);
    let hs: Vec<f64> = (0..=nz).flat_map(|j| (0..=nx).map(move |i| (i, j))).map(|(i, j)| ground(gx(i), gz(j))).collect();
    let h_at = |i: usize, j: usize| hs[j * (nx + 1) + i];
    let (hmin, hmax) = hs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, h| (a.0.min(*h), a.1.max(*h)));
    // the terrain's colours by height: 12 bands from meadow green to dry earth (Pomáz's map's ramp)
    let bands = 12usize;
    let band = |h: f64| if hmax - hmin < 1.0 { 0 } else { (((h - hmin) / (hmax - hmin)) * bands as f64).floor().clamp(0.0, (bands - 1) as f64) as usize };
    let ramp = |t: f64| -> [f64; 3] {
        let stops = [(0.0, [0x84, 0xa0, 0x76]), (0.35, [0xc4, 0xbf, 0x8a]), (0.7, [0xbd, 0xa4, 0x74]), (1.0, [0xa4, 0x84, 0x66])];
        let k = stops.iter().position(|s| s.0 >= t).unwrap_or(3).max(1);
        let (a, b) = (stops[k - 1], stops[k]);
        let u = ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
        [0, 1, 2].map(|i| a.1[i] as f64 + (b.1[i] as f64 - a.1[i] as f64) * u)
    };
    let hex = |c: [f64; 3]| format!("#{:02x}{:02x}{:02x}", c[0].round() as u8, c[1].round() as u8, c[2].round() as u8);
    let mut palette: Vec<Material> = (0..bands).map(|b| Material::new(&format!("area-terrain-{b}"), &hex(ramp((b as f64 + 0.5) / bands as f64)), 0.0, 1.0, 1.0, 0.0)).collect();
    for (n, c) in [("area-main", "#787858"), ("area-street", "#8a8962"), ("area-plaza", "#888f69"), ("area-track", "#9b976d"), ("area-path", "#aba678"), ("area-cream", "#ded0b4"), ("area-ochre", "#d4b184"), ("area-sand", "#e5d7c0"), ("area-rose", "#c69581"), ("area-roof", "#985e52"), ("area-flat", "#a17b69")] {
        palette.push(Material::new(n, c, 0.0, 1.0, 1.0, 0.0));
    }
    let tiles_x = ((x1 - x0) / TILE).ceil().max(1.0) as usize;
    let tiles_z = ((z1 - z0) / TILE).ceil().max(1.0) as usize;
    let tile_of = |x: f64, z: f64| (((x - x0) / TILE).floor().clamp(0.0, (tiles_x - 1) as f64) as usize, ((z - z0) / TILE).floor().clamp(0.0, (tiles_z - 1) as f64) as usize);
    let mut terrain: Vec<Part> = (0..tiles_x * tiles_z).map(|_| Part::new()).collect();
    let mut roads: Vec<Part> = (0..tiles_x * tiles_z).map(|_| Part::new()).collect();
    let mut houses: Vec<Part> = (0..tiles_x * tiles_z).map(|_| Part::new()).collect();
    for j in 0..nz {
        for i in 0..nx {
            let (xa, xb, za, zb) = (gx(i), gx(i + 1), gz(j), gz(j + 1));
            if xb - xa < 1e-6 || zb - za < 1e-6 {
                continue;
            }
            let (t, u) = tile_of((xa + xb) / 2.0, (za + zb) / 2.0);
            let p = [[xa, h_at(i, j), za], [xa, h_at(i, j + 1), zb], [xb, h_at(i + 1, j + 1), zb], [xb, h_at(i + 1, j), za]];
            let mat = format!("area-terrain-{}", band((p[0][1] + p[1][1] + p[2][1] + p[3][1]) / 4.0));
            // two triangles (a quad on a slope is not flat), counter-clockwise from above
            let part = &mut terrain[u * tiles_x + t];
            part.face(&[p[0], p[1], p[2]], &mat);
            part.face(&[p[0], p[2], p[3]], &mat);
        }
    }
    let (mut n_roads, mut n_houses, mut road_m) = (0usize, 0usize, 0.0f64);
    let inside = |x: f64, z: f64| x >= x0 && x <= x1 && z >= z0 && z <= z1;
    for el in osm.get("elements").arr() {
        let tags = el.get("tags");
        let pts: Vec<(f64, f64)> = el.get("geometry").arr().iter().filter_map(|g| Some(pj.xz(g.get("lat").num()?, g.get("lon").num()?))).collect();
        if pts.len() < 2 {
            continue;
        }
        if !tags.get("building").is_null() && tags.get("building").str() != Some("no") {
            // a building: the closed footprint, walls up to its height, a flat roof (ear-clipped)
            let mut ring: Vec<(f64, f64)> = pts.clone();
            if ring.first() == ring.last() {
                ring.pop();
            }
            ring.dedup();
            if ring.len() < 3 || !ring.iter().any(|p| inside(p.0, p.1)) {
                continue;
            }
            let area: f64 = (0..ring.len()).map(|k| { let (a, b) = (ring[k], ring[(k + 1) % ring.len()]); a.0 * b.1 - b.0 * a.1 }).sum::<f64>() / 2.0;
            if area.abs() < 4.0 {
                continue;
            }
            if area > 0.0 {
                ring.reverse(); // counter-clockwise seen from above (a negative x-z area)
            }
            let ht = building_height(tags);
            let y0 = ring.iter().map(|p| ground(p.0, p.1)).fold(f64::INFINITY, f64::min) - 0.3;
            let y1 = ring.iter().map(|p| ground(p.0, p.1)).fold(f64::NEG_INFINITY, f64::max) + ht;
            let id = el.get("id").f(0.0) as u64;
            let wall = ["area-cream", "area-ochre", "area-sand", "area-rose"][(id % 4) as usize];
            let roof = if ht >= 10.0 || area.abs() > 600.0 { "area-flat" } else { "area-roof" };
            let cx = ring.iter().map(|p| p.0).sum::<f64>() / ring.len() as f64;
            let cz = ring.iter().map(|p| p.1).sum::<f64>() / ring.len() as f64;
            let (t, u) = tile_of(cx, cz);
            let part = &mut houses[u * tiles_x + t];
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                part.face(&[[a.0, y0, a.1], [b.0, y0, b.1], [b.0, y1, b.1], [a.0, y1, a.1]], wall);
            }
            for tri in ear_clip(&ring) {
                let q = tri.map(|k| [ring[k].0, y1, ring[k].1]);
                part.face(&q, roof);
            }
            n_houses += 1;
        } else if let Some((w, class)) = road_width(tags) {
            // a road: a ribbon draped on the terrain (cut into pieces no longer than the grid step), a little above it
            let mat = format!("area-{class}");
            let lift = if class == "main" { 0.25 } else { 0.2 };
            let mut line: Vec<(f64, f64)> = vec![pts[0]];
            for k in 1..pts.len() {
                let (a, b) = (pts[k - 1], pts[k]);
                let d = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
                road_m += d;
                let parts = (d / (step / 2.0)).ceil().max(1.0) as usize;
                for s in 1..=parts {
                    let t = s as f64 / parts as f64;
                    line.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
                }
            }
            let side = |k: usize| {
                let (a, b) = (line[k.saturating_sub(1)], line[(k + 1).min(line.len() - 1)]);
                let (dx, dz) = (b.0 - a.0, b.1 - a.1);
                let l = (dx * dx + dz * dz).sqrt().max(1e-9);
                (-dz / l * w / 2.0, dx / l * w / 2.0)
            };
            let mut any = false;
            for k in 1..line.len() {
                let (a, b) = (line[k - 1], line[k]);
                if !inside(a.0, a.1) && !inside(b.0, b.1) {
                    continue;
                }
                let (sa, sb) = (side(k - 1), side(k));
                let pa = |s: f64, p: (f64, f64), o: (f64, f64)| { let (x, z) = (p.0 + o.0 * s, p.1 + o.1 * s); [x, ground(x, z) + lift, z] };
                let (t, u) = tile_of((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                // the two edges (±side), counter-clockwise seen from above
                roads[u * tiles_x + t].face(&[pa(1.0, a, sa), pa(1.0, b, sb), pa(-1.0, b, sb), pa(-1.0, a, sa)], &mat);
                any = true;
            }
            n_roads += any as usize;
        }
    }
    let mut objects = vec![];
    for (kind, parts) in [("Terrain", terrain), ("Roads", roads), ("Buildings", houses)] {
        for (k, p) in parts.into_iter().enumerate() {
            if !p.m.faces.is_empty() {
                objects.push(Object::new(&format!("{kind} {},{}", k % tiles_x + 1, k / tiles_x + 1), p.m));
            }
        }
    }
    let mut s = Scene::empty(&r.label);
    s.palette = palette;
    s.objects = objects;
    let terrain = match dem {
        Some(_) => format!("Copernicus WorldDEM-30 (GLO-30) DSM, ~30 m, Gaussian smoothing sigma 0.65 pixels, sampled bilinearly on a {step:.1} m grid (res {}); heights relative to {base:.1} m at the centre; roads draped onto it, building bases at their lowest corner", r.level()),
        None => "Flat (no elevation data).".into(),
    };
    let f = |v: f64| Json::Num((v * 1e6).round() / 1e6);
    let mut meta = vec![
        ("source", Json::str_of("© OpenStreetMap contributors")),
        ("license", Json::str_of("ODbL 1.0")),
        ("sourceUrl", Json::str_of("https://www.openstreetmap.org/copyright")),
        ("retrieved", Json::str_of(retrieved)),
        ("originWgs84", Json::Arr(vec![f(clat), f(clon)])),
        ("bboxWgs84", Json::Arr(vec![f(r.w), f(r.s), f(r.e), f(r.n)])),
        ("units", Json::str_of("metres")),
        ("axes", Json::str_of("X east, Y up, Z south")),
        ("terrain", Json::str_of(&terrain)),
        ("buildings", Json::Num(n_houses as f64)),
        ("roads", Json::Num(n_roads as f64)),
        ("roadCentrelineMetres", Json::Num(road_m.round())),
        ("resolution", Json::Num(r.level() as f64)),
        ("terrainGridMetres", Json::Num((step * 10.0).round() / 10.0)),
        ("made", Json::str_of(concat!("spi3derr /area ", env!("CARGO_PKG_VERSION")))),
    ];
    if dem.is_some() {
        meta.push(("terrainNotice", Json::str_of("Produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all rights reserved. The organisations in charge of the Copernicus programme by law or by delegation do not incur any liability for any use of the Copernicus WorldDEM-30.")));
        meta.push(("terrainSource", Json::str_of("https://registry.opendata.aws/copernicus-dem/")));
    }
    s.metadata = Some(Json::obj_from(meta));
    s.unit = Some("m".into()); // (a map scene: speeds in km/h, distances in m / km)
    s
}

/// Today as YYYY-MM-DD (UTC), for the metadata.
pub fn today() -> String {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86400).unwrap_or(0) as i64;
    // days since 1970-01-01 to a civil date (H. Hinnant's algorithm)
    let z = d + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// All of it: OSM and the heights fetched, the model made. A failed elevation download gives a flat model (said in the
/// metadata and in the answer), a failed OSM download fails.
pub fn build(r: &Req) -> Result<(Scene, String), String> {
    // the two sources on their own: the terrain comes also where nothing is mapped or OpenStreetMap does not answer
    let (osm, osm_note) = match fetch_osm(r) {
        Ok(j) if j.get("elements").arr().is_empty() => (j, " (no roads or buildings mapped here: the terrain only)".to_string()),
        Ok(j) => (j, String::new()),
        Err(e) => (Json::obj_from(vec![("elements", Json::Arr(vec![]))]), format!(" (no OpenStreetMap: {e}; the terrain only)")),
    };
    let (dem, note) = match fetch_dem(r) {
        Ok(mut d) => {
            d.smooth(0.65);
            (Some(d), String::new())
        }
        Err(e) if !osm_note.is_empty() => return Err(format!("neither roads and buildings nor heights here{osm_note}; {e}")),
        Err(e) => (None, format!(" (flat: {e})")),
    };
    crate::progress::step(format!("the model: terrain (res {}), roads, buildings", r.level()));
    let s = make(r, &osm, dem.as_ref(), &today());
    Ok((s, format!("{osm_note}{note}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_reader(path: &str) -> impl FnMut(u64, usize) -> Result<Vec<u8>, String> {
        let data = std::fs::read(path).unwrap();
        move |off, len| Ok(data[(off as usize).min(data.len())..(off as usize + len).min(data.len())].to_vec())
    }

    #[test]
    fn the_test_geotiff_reads_back_its_heights() {
        let mut read = file_reader("testdata/area/dem.tif");
        let t = tiff_header(&mut read).unwrap();
        assert_eq!((t.w, t.h, t.tw, t.th, t.compression, t.predictor, t.bits), (120, 120, 64, 64, 8, 3, 32));
        assert!((t.origin.0 - 19.0).abs() < 1e-12 && (t.origin.1 - 48.0).abs() < 1e-12);
        // a box inside it: pixel (col, row) = 100 + 0.5 col + 0.25 row + the hill
        let px = 1.0 / 3600.0;
        let r = Req { s: 48.0 - 90.0 * px, w: 19.0 + 10.0 * px, n: 48.0 - 30.0 * px, e: 19.0 + 100.0 * px, label: "t".into(), res: 0 };
        let d = dem_from_tiff(&mut read, &r).unwrap();
        let want = |c: f64, rr: f64| 100.0 + 0.5 * c + 0.25 * rr + 20.0 * (-((c - 60.0).powi(2) + (rr - 60.0).powi(2)) / 400.0).exp();
        for (c, rr) in [(10.0, 30.0), (70.0, 64.0), (99.0, 89.0), (63.0, 63.0), (64.0, 64.0)] {
            let lat = 48.0 - (rr + 0.5) * px;
            let lon = 19.0 + (c + 0.5) * px;
            let h = d.at(lat, lon);
            assert!((h - want(c, rr)).abs() < 1e-3, "{c},{rr}: {h} vs {}", want(c, rr));
        }
    }

    #[test]
    fn res_is_taken_out_of_the_words() {
        let none = |_: &str| -> Result<(f64, f64, Option<[f64; 4]>), String> { Err("offline".into()) };
        assert_eq!(parse("47.6475 19.002 3km res 4", &none).unwrap().res, 4);
        assert_eq!(parse("res=5 47.6475 19.002", &none).unwrap().level(), 5);
        assert_eq!(parse("47.6475 19.002 detail3", &none).unwrap().level(), 3);
        assert_eq!(parse("47.6475 19.002", &none).unwrap().level(), RES_DEFAULT);
        assert!(parse("47.6475 19.002 res 9", &none).unwrap_err().contains("res 1"));
        let pomaz = |_: &str| -> Result<(f64, f64, Option<[f64; 4]>), String> { Ok((47.6475, 19.002, None)) };
        let r = parse("Pomáz 2km res 3", &pomaz).unwrap();
        assert_eq!((r.level(), r.label.as_str()), (3, "Pomáz (2 km)"));
    }

    #[test]
    fn no_roads_or_buildings_still_give_the_terrain_and_a_higher_res_a_finer_one() {
        let mut read = file_reader("testdata/area/dem.tif");
        let px = 1.0 / 3600.0;
        let mut d = dem_from_tiff(&mut read, &Req { s: 48.0 - 119.0 * px, w: 19.0, n: 48.0, e: 19.0 + 119.0 * px, ..Default::default() }).unwrap();
        d.smooth(0.65);
        let empty = Json::obj_from(vec![("elements", Json::Arr(vec![]))]);
        let faces = |res: u8| {
            let r = Req { res, ..around(47.99, 19.01, 600.0, "t".into()) };
            let s = make(&r, &empty, Some(&d), "2026-12-06");
            assert!(s.objects.iter().all(|o| o.name.starts_with("Terrain")), "only terrain");
            (s.objects.iter().map(|o| o.mesh.faces.len()).sum::<usize>(), s.metadata.unwrap().get("terrainGridMetres").f(0.0))
        };
        let (f2, g2) = faces(0);
        let (f4, g4) = faces(4);
        assert!(f2 > 0 && f4 > f2 * 4, "{f2} {f4}");
        assert!(g4 < g2, "{g2} {g4}");
    }

    #[test]
    fn words_become_boxes() {
        let none = |_: &str| -> Result<(f64, f64, Option<[f64; 4]>), String> { Err("offline".into()) };
        let r = parse("47.6475 19.002 3km", &none).unwrap();
        let (ml, mo) = metres_per_degree(47.6475);
        assert!(((r.n - r.s) * ml - 3000.0).abs() < 1.0 && ((r.e - r.w) * mo - 3000.0).abs() < 1.0);
        let r = parse("47.628 18.951 47.673 19.049", &none).unwrap();
        assert_eq!((r.s, r.w, r.n, r.e), (47.628, 18.951, 47.673, 19.049));
        assert!(parse("47 19 20km", &none).unwrap_err().contains("at most"));
        let pomaz = |q: &str| -> Result<(f64, f64, Option<[f64; 4]>), String> {
            assert_eq!(q, "Pomáz");
            Ok((47.6476, 19.0258, Some([47.63, 47.67, 18.99, 19.05])))
        };
        let r = parse("Pomáz 2km", &pomaz).unwrap();
        assert!(r.label.starts_with("Pomáz") && (r.centre().0 - 47.6476).abs() < 1e-9);
        let r = parse("Pomáz", &pomaz).unwrap();
        assert_eq!((r.s, r.n, r.w, r.e), (47.63, 47.67, 18.99, 19.05));
        // a place bigger than the limit: 4 km round its middle
        let big = |_: &str| -> Result<(f64, f64, Option<[f64; 4]>), String> { Ok((47.65, 19.0, Some([47.5, 47.8, 18.8, 19.2]))) };
        assert!(parse("Pest", &big).unwrap().label.contains("4 km"));
        // LZW: "TOBEORNOT" as TIFF writes it (9-bit codes, clear first)
        let mut bits = String::new();
        for c in [256usize, 84, 79, 66, 69, 79, 82, 78, 79, 84, 257] {
            bits += &format!("{c:09b}");
        }
        while bits.len() % 8 != 0 {
            bits.push('0');
        }
        let bytes: Vec<u8> = (0..bits.len() / 8).map(|i| u8::from_str_radix(&bits[i * 8..i * 8 + 8], 2).unwrap()).collect();
        assert_eq!(lzw(&bytes, 100).unwrap(), b"TOBEORNOT");
        assert_eq!(dem_tiles(&Req { s: 47.6, w: 18.95, n: 47.7, e: 19.06, label: String::new(), res: 0 }), vec!["Copernicus_DSM_COG_10_N47_00_E018_00_DEM", "Copernicus_DSM_COG_10_N47_00_E019_00_DEM"]);
        assert!(overpass_query(&r).contains("way[\"building\"]") && overpass_query(&r).ends_with("out geom;"));
    }

    #[test]
    fn the_model_has_terrain_roads_and_buildings_standing_on_it() {
        let osm = json::parse(&std::fs::read_to_string("testdata/area/osm.json").unwrap()).unwrap();
        let px = 1.0 / 3600.0;
        let r = around(47.99, 19.01, 600.0, "test".into());
        let mut read = file_reader("testdata/area/dem.tif");
        let full = Req { s: 48.0 - 119.0 * px, w: 19.0, n: 48.0, e: 19.0 + 119.0 * px, label: String::new(), res: 0 };
        let mut d = dem_from_tiff(&mut read, &full).unwrap();
        d.smooth(0.65);
        let s = make(&r, &osm, Some(&d), "2026-12-02");
        let names: Vec<&str> = s.objects.iter().map(|o| o.name.as_str()).collect();
        assert!(names.iter().any(|n| n.starts_with("Terrain")) && names.iter().any(|n| n.starts_with("Roads")) && names.iter().any(|n| n.starts_with("Buildings")), "{names:?}");
        let m = s.metadata.as_ref().unwrap();
        assert_eq!(m.get("buildings").num(), Some(2.0));
        assert_eq!(m.get("roads").num(), Some(1.0)); // (the driveway is left out)
        assert!(m.get("terrainNotice").str().unwrap().contains("Copernicus"));
        // the church is 24 m tall above its lowest corner; the L-shaped house's roof is ear-clipped into triangles
        let b: Vec<&Object> = s.objects.iter().filter(|o| o.name.starts_with("Buildings")).collect();
        let all: Vec<V3> = b.iter().flat_map(|o| o.mesh.positions.iter().copied()).collect();
        let tall = all.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) - all.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        assert!(tall > 24.0 && tall < 40.0, "{tall}");
        assert!(b.iter().flat_map(|o| o.mesh.faces.iter()).all(|f| f.v.len() == 3 || f.v.len() == 4));
        // the terrain, the roads and the roofs look up, the walls out
        for o in &s.objects {
            for f in &o.mesh.faces {
                let n = crate::mesh::newell(&o.mesh.face_points(f));
                let m = f.mat.as_deref().unwrap_or("");
                if m.starts_with("area-terrain") || m == "area-roof" || m == "area-flat" || o.name.starts_with("Roads") {
                    assert!(n[1] > 0.5, "{} {m} {n:?}", o.name);
                }
            }
        }
        for o in s.objects.iter().filter(|o| o.name.starts_with("Buildings")) {
            // each building's walls: outward from its footprint's middle (the church and the house are apart)
            for f in o.mesh.faces.iter().filter(|f| f.v.len() == 4) {
                let pts = o.mesh.face_points(f);
                let n = crate::mesh::newell(&pts);
                let mid = pts.iter().fold([0.0; 3], |a, p| add(a, mul(*p, 0.25)));
                // (out: a step along the normal leaves the footprint; inside it a step against it)
                let roofs: Vec<Vec<V3>> = o.mesh.faces.iter().filter(|f| f.v.len() == 3).map(|f| o.mesh.face_points(f)).collect();
                let in_foot = |p: V3| roofs.iter().any(|t| {
                    let s = |a: V3, b: V3| (b[0] - a[0]) * (p[2] - a[2]) - (b[2] - a[2]) * (p[0] - a[0]);
                    let (d1, d2, d3) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
                    (d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0) || (d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0)
                });
                assert!(!in_foot(add(mid, mul(n, 0.2))) && in_foot(sub(mid, mul(n, 0.2))), "a wall looks in: {n:?}");
            }
        }
        // the roads lie on the terrain (a little above it)
        let car = crate::car::Ground::of(&s);
        assert!(car.height(0.0, 1000.0, 0.0).is_some());
        // saved and read again: the same, with the metadata
        let back = Scene::from_json(&json::parse(&json::stringify(&s.to_json(), false)).unwrap(), "x").unwrap();
        assert_eq!(back.objects.len(), s.objects.len());
        assert!(back.metadata.unwrap().get("source").str().unwrap().contains("OpenStreetMap"));
    }

    #[test]
    fn ear_clipping_an_l_shape() {
        // counter-clockwise seen from above: x east, z south
        let l = [(0.0, 0.0), (2.0, 0.0), (2.0, -1.0), (1.0, -1.0), (1.0, -2.0), (0.0, -2.0)];
        let t = ear_clip(&l);
        assert_eq!(t.len(), 4);
        let area: f64 = t.iter().map(|[a, b, c]| { let (a, b, c) = (l[*a], l[*b], l[*c]); ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs() / 2.0 }).sum();
        assert!((area - 3.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod fetch_test {
    /// The whole /area path with a stand-in curl: PATH=testdata/area/fake-curl:$PATH cargo test area_with -- --ignored
    #[test]
    #[ignore]
    fn area_with_a_stand_in_curl() {
        let r = super::around(47.99, 19.01, 600.0, "fake".into());
        let (s, said) = super::build(&r).unwrap();
        println!("{} objects, said {said:?}, {}", s.objects.len(), crate::json::stringify(s.metadata.as_ref().unwrap(), false));
        assert!(said.is_empty());
    }
}
