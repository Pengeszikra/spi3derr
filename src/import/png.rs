// A small PNG reader for /import: enough to read a texture's colour at a point, so a textured model (Kenney's colormap,
// KayKit's atlas) keeps its colours as plain face colours. Inflate is crate::inflate. 8-bit grey, grey + alpha, RGB, RGBA and
// palette (also 1, 2, 4 bits) images, not interlaced.

pub struct Png {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

const MAX_PIXELS: usize = 4096 * 4096;

pub fn decode(b: &[u8]) -> Result<Png, String> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if b.len() < 33 || b[..8] != SIG {
        return Err("not a PNG".into());
    }
    let u32be = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let (mut p, mut w, mut h, mut depth, mut ty, mut interlace) = (8usize, 0usize, 0usize, 0u8, 0u8, 0u8);
    let (mut palette, mut trns, mut idat): (Vec<u8>, Vec<u8>, Vec<u8>) = (vec![], vec![], vec![]);
    while p + 8 <= b.len() {
        let len = u32be(p);
        let kind = &b[p + 4..p + 8];
        let end = (p + 8 + len).min(b.len());
        let data = &b[p + 8..end];
        match kind {
            b"IHDR" if data.len() >= 13 => {
                w = u32be(p + 8);
                h = u32be(p + 12);
                depth = data[8];
                ty = data[9];
                interlace = data[12];
            }
            b"PLTE" => palette = data.to_vec(),
            b"tRNS" => trns = data.to_vec(),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        p += 12 + len;
    }
    if w == 0 || h == 0 || w * h > MAX_PIXELS {
        return Err("PNG size not supported".into());
    }
    if interlace != 0 {
        return Err("interlaced PNG not supported".into());
    }
    let ch = match ty {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(format!("PNG colour type {ty} not supported")),
    };
    if (ty != 3 && depth != 8) || (ty == 3 && ![1, 2, 4, 8].contains(&depth)) {
        return Err(format!("PNG colour type {ty}/{depth} not supported"));
    }
    let raw = crate::inflate::zlib(&idat)?;
    let bpp = ((ch * depth as usize) / 8).max(1);
    let stride = (w * ch * depth as usize).div_ceil(8);
    if raw.len() < (stride + 1) * h {
        return Err("PNG data too short".into());
    }
    let mut cur = vec![0u8; stride];
    let mut prev = vec![0u8; stride];
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        let f = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for i in 0..stride {
            let a = if i >= bpp { cur[i - bpp] as i32 } else { 0 };
            let up = prev[i] as i32;
            let c = if i >= bpp { prev[i - bpp] as i32 } else { 0 };
            let x = line[i] as i32;
            let v = match f {
                1 => x + a,
                2 => x + up,
                3 => x + ((a + up) >> 1),
                4 => {
                    let (pa, pb, pc) = ((up - c).abs(), (a - c).abs(), (a + up - 2 * c).abs());
                    x + if pa <= pb && pa <= pc { a } else if pb <= pc { up } else { c }
                }
                _ => x,
            };
            cur[i] = (v & 255) as u8;
        }
        for x in 0..w {
            let q = (y * w + x) * 4;
            if ty == 3 {
                let per = 8 / depth as usize;
                let byte = cur[x / per];
                let idx = if depth == 8 { byte as usize } else { ((byte >> ((per - 1 - x % per) * depth as usize)) & ((1u8 << depth) - 1)) as usize };
                rgba[q] = *palette.get(idx * 3).unwrap_or(&0);
                rgba[q + 1] = *palette.get(idx * 3 + 1).unwrap_or(&0);
                rgba[q + 2] = *palette.get(idx * 3 + 2).unwrap_or(&0);
                rgba[q + 3] = *trns.get(idx).unwrap_or(&255);
            } else {
                let s = x * ch;
                if ch <= 2 {
                    rgba[q] = cur[s];
                    rgba[q + 1] = cur[s];
                    rgba[q + 2] = cur[s];
                    rgba[q + 3] = if ch == 2 { cur[s + 1] } else { 255 };
                } else {
                    rgba[q] = cur[s];
                    rgba[q + 1] = cur[s + 1];
                    rgba[q + 2] = cur[s + 2];
                    rgba[q + 3] = if ch == 4 { cur[s + 3] } else { 255 };
                }
            }
        }
        std::mem::swap(&mut cur, &mut prev);
    }
    Ok(Png { width: w, height: h, rgba })
}

/// The colour at texture coordinates (u, v), wrapped; OBJ's v runs up, glTF's down (flip_v).
pub fn sample(img: &Png, u: f64, v: f64, flip_v: bool) -> [u8; 4] {
    let wrap = |t: f64| if (0.0..=1.0).contains(&t) { t } else { t - t.floor() };
    let x = ((wrap(u) * img.width as f64).floor() as usize).min(img.width - 1);
    let yy = if flip_v { wrap(v) } else { 1.0 - wrap(v) };
    let y = ((yy * img.height as f64).floor() as usize).min(img.height - 1);
    let q = (y * img.width + x) * 4;
    [img.rgba[q], img.rgba[q + 1], img.rgba[q + 2], img.rgba[q + 3]]
}
