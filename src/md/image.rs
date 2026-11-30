// Pictures in the terminal: half blocks, two pixels a character cell, 24-bit colours. PNG (every colour type and depth,
// not interlaced) and GIF (the first frame) are read here, with no dependency: the PNG's deflate is unpacked below.
// A port of spider-paint's bin/term-image.mjs (which hands JPEG, SVG, WebP to a headless Chrome; here they keep their
// alt text).

pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

// ---- inflate (RFC 1951): stored, fixed and dynamic Huffman blocks
struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    bit: u32,
    cnt: u32,
}
impl<'a> Bits<'a> {
    fn need(&mut self, n: u32) -> Option<()> {
        while self.cnt < n {
            let b = *self.d.get(self.pos)? as u32;
            self.pos += 1;
            self.bit |= b << self.cnt;
            self.cnt += 8;
        }
        Some(())
    }
    fn get(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.cnt -= n;
        Some(v)
    }
}

struct Huff {
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Huff {
    fn new(lengths: &[u8]) -> Huff {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 {
            offs[i] = offs[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Huff { counts, symbols }
    }
    fn decode(&self, b: &mut Bits) -> Option<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= b.get(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Raw deflate -> bytes (None when broken).
pub fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut b = Bits { d: data, pos: 0, bit: 0, cnt: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = b.get(1)?;
        match b.get(2)? {
            0 => {
                b.bit = 0;
                b.cnt = 0;
                let len = u16::from_le_bytes([*data.get(b.pos)?, *data.get(b.pos + 1)?]) as usize;
                b.pos += 4;
                out.extend_from_slice(data.get(b.pos..b.pos + len)?);
                b.pos += len;
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 {
                    let mut l = [0u8; 288];
                    for (i, x) in l.iter_mut().enumerate() {
                        *x = if i < 144 { 8 } else if i < 256 { 9 } else if i < 280 { 7 } else { 8 };
                    }
                    (Huff::new(&l), Huff::new(&[5u8; 30]))
                } else {
                    let hlit = b.get(5)? as usize + 257;
                    let hdist = b.get(5)? as usize + 1;
                    let hclen = b.get(4)? as usize + 4;
                    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                    let mut cl = [0u8; 19];
                    for &o in ORDER.iter().take(hclen) {
                        cl[o] = b.get(3)? as u8;
                    }
                    let ch = Huff::new(&cl);
                    let mut lens = vec![0u8; hlit + hdist];
                    let mut i = 0;
                    while i < hlit + hdist {
                        let sym = ch.decode(&mut b)?;
                        let (val, rep) = match sym {
                            0..=15 => (sym as u8, 1),
                            16 => (*lens.get(i.checked_sub(1)?)?, 3 + b.get(2)? as usize),
                            17 => (0, 3 + b.get(3)? as usize),
                            _ => (0, 11 + b.get(7)? as usize),
                        };
                        for _ in 0..rep {
                            *lens.get_mut(i)? = val;
                            i += 1;
                        }
                    }
                    (Huff::new(&lens[..hlit]), Huff::new(&lens[hlit..]))
                };
                loop {
                    let sym = lit.decode(&mut b)? as usize;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let s = sym - 257;
                        let len = *LBASE.get(s)? as usize + b.get(*LEXT.get(s)? as u32)? as usize;
                        let ds = dist.decode(&mut b)? as usize;
                        let d = *DBASE.get(ds)? as usize + b.get(*DEXT.get(ds)? as u32)? as usize;
                        let start = out.len().checked_sub(d)?;
                        for k in 0..len {
                            let c = out[start + k];
                            out.push(c);
                        }
                    }
                }
            }
            _ => return None,
        }
        if last == 1 {
            return Some(out);
        }
    }
}

fn be32(d: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(p..p + 4)?.try_into().ok()?))
}
fn le16(d: &[u8], p: usize) -> Option<usize> {
    Some(u16::from_le_bytes([*d.get(p)?, *d.get(p + 1)?]) as usize)
}

// ---- PNG
fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

pub fn read_png(buf: &[u8]) -> Option<Image> {
    if be32(buf, 0)? != 0x8950_4e47 {
        return None;
    }
    let (mut p, mut w, mut h, mut depth, mut ty, mut interlace) = (8usize, 0usize, 0usize, 8u32, 0u8, 0u8);
    let (mut plte, mut trns): (&[u8], &[u8]) = (&[], &[]);
    let mut idat = vec![];
    while p + 8 <= buf.len() {
        let len = be32(buf, p)? as usize;
        let name = buf.get(p + 4..p + 8)?;
        let d = buf.get(p + 8..(p + 8 + len).min(buf.len()))?;
        match name {
            b"IHDR" => {
                w = be32(d, 0)? as usize;
                h = be32(d, 4)? as usize;
                depth = *d.get(8)? as u32;
                ty = *d.get(9)?;
                interlace = *d.get(12)?;
            }
            b"PLTE" => plte = d,
            b"tRNS" => trns = d,
            b"IDAT" => idat.extend_from_slice(d),
            b"IEND" => break,
            _ => {}
        }
        p += 12 + len;
    }
    if interlace != 0 || w == 0 || h == 0 || idat.len() < 2 {
        return None;
    }
    let channels = match ty {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return None,
    } as u32;
    let bpp = ((channels * depth) >> 3).max(1) as usize;
    let stride = ((w as u32 * channels * depth + 7) / 8) as usize;
    let raw = inflate(&idat[2..])?; // (zlib: a two-byte header, then deflate)
    let mut cur = vec![0u8; stride];
    let mut prev = vec![0u8; stride];
    let mut rgba = vec![0u8; w * h * 4];
    let sample = |row: &[u8], x: usize, c: u32| -> u8 {
        let i = x as u32 * channels + c;
        match depth {
            8 => row[i as usize],
            16 => row[i as usize * 2],
            _ => {
                let bit = i * depth;
                let v = (row[(bit >> 3) as usize] >> (8 - depth - (bit & 7))) & ((1 << depth) - 1) as u8;
                if ty == 3 {
                    v
                } else {
                    ((v as u32 * 255 + ((1 << depth) - 1) / 2) / ((1 << depth) - 1)) as u8
                }
            }
        }
    };
    for y in 0..h {
        let base = y * (stride + 1);
        let f = *raw.get(base)?;
        let row = raw.get(base + 1..base + 1 + stride)?;
        for i in 0..stride {
            let a = if i >= bpp { cur[i - bpp] as i32 } else { 0 };
            let b = prev[i] as i32;
            let c = if i >= bpp { prev[i - bpp] as i32 } else { 0 };
            let add = match f {
                1 => a,
                2 => b,
                3 => (a + b) >> 1,
                4 => paeth(a, b, c),
                _ => 0,
            };
            cur[i] = (row[i] as i32 + add) as u8;
        }
        for x in 0..w {
            let o = (y * w + x) * 4;
            let px: [u8; 4] = match ty {
                3 => {
                    let k = sample(&cur, x, 0) as usize;
                    [*plte.get(k * 3).unwrap_or(&0), *plte.get(k * 3 + 1).unwrap_or(&0), *plte.get(k * 3 + 2).unwrap_or(&0), *trns.get(k).unwrap_or(&255)]
                }
                0 | 4 => {
                    let g = sample(&cur, x, 0);
                    let a = if ty == 4 { sample(&cur, x, 1) } else if depth <= 8 && trns.len() >= 2 && g == trns[1] { 0 } else { 255 };
                    [g, g, g, a]
                }
                _ => [sample(&cur, x, 0), sample(&cur, x, 1), sample(&cur, x, 2), if ty == 6 { sample(&cur, x, 3) } else { 255 }],
            };
            rgba[o..o + 4].copy_from_slice(&px);
        }
        std::mem::swap(&mut cur, &mut prev);
    }
    Some(Image { width: w, height: h, rgba })
}

// ---- GIF (the first frame)
pub fn read_gif(buf: &[u8]) -> Option<Image> {
    if buf.get(0..3)? != b"GIF" {
        return None;
    }
    let (w, h, flags) = (le16(buf, 6)?, le16(buf, 8)?, *buf.get(10)?);
    let mut p = 13;
    let mut global: &[u8] = &[];
    if flags & 0x80 != 0 {
        let n = 3 * (2 << (flags & 7));
        global = buf.get(p..p + n)?;
        p += n;
    }
    let mut trans: i32 = -1;
    let mut rgba = vec![0u8; w * h * 4];
    while p < buf.len() {
        match buf[p] {
            0x21 => {
                if buf.get(p + 1) == Some(&0xf9) && buf.get(p + 3).is_some_and(|f| f & 1 == 1) {
                    trans = *buf.get(p + 6)? as i32;
                }
                p += 2;
                while *buf.get(p)? != 0 {
                    p += buf[p] as usize + 1;
                }
                p += 1;
            }
            0x2c => {
                let (x0, y0, fw, fh, lf) = (le16(buf, p + 1)?, le16(buf, p + 3)?, le16(buf, p + 5)?, le16(buf, p + 7)?, *buf.get(p + 9)?);
                p += 10;
                let mut pal = global;
                if lf & 0x80 != 0 {
                    let n = 3 * (2 << (lf & 7));
                    pal = buf.get(p..p + n)?;
                    p += n;
                }
                let min = *buf.get(p)? as u32;
                p += 1;
                let mut data = vec![];
                while *buf.get(p)? != 0 {
                    let n = buf[p] as usize;
                    data.extend_from_slice(buf.get(p + 1..p + 1 + n)?);
                    p += n + 1;
                }
                // LZW
                let clear = 1usize << min;
                let mut out: Vec<usize> = Vec::with_capacity(fw * fh);
                let mut dict: Vec<Vec<usize>> = vec![];
                let mut size = min + 1;
                let mut prev: Option<Vec<usize>> = None;
                let reset = |dict: &mut Vec<Vec<usize>>| {
                    *dict = (0..clear + 2).map(|i| vec![i]).collect();
                };
                reset(&mut dict);
                let mut bit = 0usize;
                while bit + size as usize <= data.len() * 8 && out.len() < fw * fh {
                    let mut c = 0usize;
                    for i in 0..size {
                        c |= (((data[bit >> 3] >> (bit & 7)) & 1) as usize) << i;
                        bit += 1;
                    }
                    if c == clear {
                        reset(&mut dict);
                        size = min + 1;
                        prev = None;
                        continue;
                    }
                    if c == clear + 1 {
                        break;
                    }
                    let e = if c < dict.len() {
                        dict[c].clone()
                    } else if let Some(pv) = &prev {
                        let mut v = pv.clone();
                        v.push(pv[0]);
                        v
                    } else {
                        vec![0]
                    };
                    out.extend_from_slice(&e);
                    if let Some(pv) = &prev {
                        if dict.len() < 4096 {
                            let mut v = pv.clone();
                            v.push(e[0]);
                            dict.push(v);
                        }
                    }
                    prev = Some(e);
                    if dict.len() == 1 << size && size < 12 {
                        size += 1;
                    }
                }
                let inter = lf & 0x40 != 0;
                let mut rows = vec![];
                if inter {
                    for (s, st) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
                        let mut y = s;
                        while y < fh {
                            rows.push(y);
                            y += st;
                        }
                    }
                }
                for k in 0..fh {
                    let y = if inter { rows[k] } else { k };
                    for x in 0..fw {
                        let i = *out.get(k * fw + x).unwrap_or(&0);
                        let (tx, ty) = (x0 + x, y0 + y);
                        if i as i32 != trans && !pal.is_empty() && tx < w && ty < h {
                            let o = (ty * w + tx) * 4;
                            rgba[o..o + 4].copy_from_slice(&[*pal.get(i * 3).unwrap_or(&0), *pal.get(i * 3 + 1).unwrap_or(&0), *pal.get(i * 3 + 2).unwrap_or(&0), 255]);
                        }
                    }
                }
                return Some(Image { width: w, height: h, rgba });
            }
            _ => break,
        }
    }
    None
}

pub fn decode(buf: &[u8]) -> Option<Image> {
    read_png(buf).or_else(|| read_gif(buf))
}

/// A picture as terminal lines: at most `cols` cells wide and `rows` cells high (aspect kept, two pixels a cell),
/// averaged down; see-through pixels let the terminal's background show.
pub fn image_lines(img: &Image, cols: usize, rows: usize) -> Vec<String> {
    let (sw, sh) = (img.width as f64, img.height as f64);
    let s = 1f64.min(cols as f64 / sw).min((rows * 2) as f64 / sh);
    let w = ((sw * s).round() as usize).max(1);
    let h = ((sh * s).round() as usize).max(2);
    let mut px = vec![0f32; w * h * 4];
    // box filter: every target pixel is the mean of the source pixels it covers (colour weighted by alpha)
    for y in 0..h {
        for x in 0..w {
            let sx0 = x * img.width / w;
            let sx1 = ((x + 1) * img.width / w).max(sx0 + 1);
            let sy0 = y * img.height / h;
            let sy1 = ((y + 1) * img.height / h).max(sy0 + 1);
            let (mut r, mut g, mut b, mut a, mut n) = (0f32, 0f32, 0f32, 0f32, 0f32);
            for yy in sy0..sy1.min(img.height) {
                for xx in sx0..sx1.min(img.width) {
                    let o = (yy * img.width + xx) * 4;
                    let al = img.rgba[o + 3] as f32 / 255.0;
                    r += img.rgba[o] as f32 * al;
                    g += img.rgba[o + 1] as f32 * al;
                    b += img.rgba[o + 2] as f32 * al;
                    a += al;
                    n += 1.0;
                }
            }
            let o = (y * w + x) * 4;
            if a > 0.0 {
                px[o..o + 4].copy_from_slice(&[r / a, g / a, b / a, a / n]);
            }
        }
    }
    let c = |k: usize| format!("{};{};{}", px[k * 4].round() as u8, px[k * 4 + 1].round() as u8, px[k * 4 + 2].round() as u8);
    let mut lines = vec![];
    let mut y = 0;
    while y < h {
        let mut line = String::new();
        let mut last = String::new();
        for x in 0..w {
            let t = y * w + x;
            let bt = (y + 1) * w + x;
            let top = px[t * 4 + 3] >= 0.5;
            let bot = y + 1 < h && px[bt * 4 + 3] >= 0.5;
            let (code, ch) = if top && bot {
                (format!("0;38;2;{};48;2;{}", c(t), c(bt)), '▀')
            } else if top {
                (format!("0;38;2;{}", c(t)), '▀')
            } else if bot {
                (format!("0;38;2;{}", c(bt)), '▄')
            } else {
                ("0".to_string(), ' ')
            };
            if code != last {
                line += &format!("\x1b[{code}m");
                last = code;
            }
            line.push(ch);
        }
        line += "\x1b[0m";
        lines.push(line);
        y += 2;
    }
    lines
}

/// The bytes of a picture a markdown file shows: a path next to the file, a data: URI, or https://… (through curl).
pub fn load(src: &str, dir: &std::path::Path) -> Option<Vec<u8>> {
    if src.starts_with("http://") || src.starts_with("https://") {
        let out = std::process::Command::new("curl").args(["-sfL", "--max-time", "8", src]).output().ok()?;
        return out.status.success().then_some(out.stdout);
    }
    if let Some(rest) = src.strip_prefix("data:") {
        let (head, body) = rest.split_once(',')?;
        return if head.ends_with(";base64") { base64(body) } else { Some(body.as_bytes().to_vec()) };
    }
    let path = src.split(['?', '#']).next()?;
    std::fs::read(dir.join(percent_decode(path))).ok()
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
    String::from_utf8_lossy(&out).into_owned()
}

fn base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = vec![];
    let (mut acc, mut n) = (0u32, 0);
    for &c in s.as_bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | val(c)?;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_fixed_deflate() {
        // stored block: "hi"
        assert_eq!(inflate(&[0x01, 0x02, 0x00, 0xfd, 0xff, b'h', b'i']).unwrap(), b"hi");
        // fixed Huffman ("a" from zlib -1, raw): 4b 04 00
        assert_eq!(inflate(&[0x4b, 0x04, 0x00]).unwrap(), b"a");
    }

    #[test]
    fn half_blocks() {
        let img = Image { width: 2, height: 2, rgba: vec![255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0] };
        let l = image_lines(&img, 4, 2);
        assert_eq!(l.len(), 1);
        assert!(l[0].contains("38;2;255;0;0;48;2;0;0;255") && l[0].contains("▀"));
    }
}
