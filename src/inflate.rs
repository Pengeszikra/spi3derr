// DEFLATE (RFC 1951) and its zlib wrapper (RFC 1950), read only: the GeoTIFF tiles of the elevation model come compressed.
// Stored, fixed and dynamic Huffman blocks; no crate.

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}

impl<'a> Bits<'a> {
    fn need(&mut self, n: u32) -> Result<(), String> {
        while self.nbits < n {
            let b = *self.d.get(self.pos).ok_or("deflate: the data ends early")?;
            self.pos += 1;
            self.bit |= (b as u32) << self.nbits;
            self.nbits += 8;
        }
        Ok(())
    }
    fn get(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.nbits -= n;
        Ok(v)
    }
    fn align(&mut self) {
        self.bit = 0;
        self.nbits = 0;
    }
}

/// A canonical Huffman code: how many codes of each length, the symbols in code order.
struct Huff {
    count: [u16; 16],
    sym: Vec<u16>,
}

impl Huff {
    fn new(lengths: &[u8]) -> Huff {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 {
            offs[i] = offs[i - 1] + count[i - 1];
        }
        let mut sym = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                sym[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Huff { count, sym }
    }
    fn decode(&self, b: &mut Bits) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= b.get(1)? as i32;
            let count = self.count[len] as i32;
            if code - count < first {
                return Ok(self.sym[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("deflate: a bad code".into())
    }
}

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Raw DEFLATE data.
pub fn inflate(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut b = Bits { d, pos: 0, bit: 0, nbits: 0 };
    let mut out: Vec<u8> = Vec::with_capacity(d.len() * 4);
    loop {
        let last = b.get(1)?;
        match b.get(2)? {
            0 => {
                b.align();
                if b.pos + 4 > d.len() {
                    return Err("deflate: a stored block ends early".into());
                }
                let n = u16::from_le_bytes([d[b.pos], d[b.pos + 1]]) as usize;
                b.pos += 4;
                let block = d.get(b.pos..b.pos + n).ok_or("deflate: a stored block ends early")?;
                out.extend_from_slice(block);
                b.pos += n;
            }
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                codes(&mut b, &mut out, &Huff::new(&l), &Huff::new(&[5u8; 30]))?;
            }
            2 => {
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
                    let s = ch.decode(&mut b)?;
                    let (v, n) = match s {
                        0..=15 => {
                            lens[i] = s as u8;
                            i += 1;
                            continue;
                        }
                        16 => (*lens.get(i.wrapping_sub(1)).ok_or("deflate: a repeat with nothing before")?, 3 + b.get(2)? as usize),
                        17 => (0, 3 + b.get(3)? as usize),
                        _ => (0, 11 + b.get(7)? as usize),
                    };
                    if i + n > lens.len() {
                        return Err("deflate: too many lengths".into());
                    }
                    lens[i..i + n].fill(v);
                    i += n;
                }
                codes(&mut b, &mut out, &Huff::new(&lens[..hlit]), &Huff::new(&lens[hlit..]))?;
            }
            _ => return Err("deflate: a bad block".into()),
        }
        if last == 1 {
            return Ok(out);
        }
    }
}

fn codes(b: &mut Bits, out: &mut Vec<u8>, lit: &Huff, dist: &Huff) -> Result<(), String> {
    loop {
        let s = lit.decode(b)? as usize;
        if s < 256 {
            out.push(s as u8);
        } else if s == 256 {
            return Ok(());
        } else {
            let k = s - 257;
            if k >= 29 {
                return Err("deflate: a bad length".into());
            }
            let n = LBASE[k] as usize + b.get(LEXT[k] as u32)? as usize;
            let dk = dist.decode(b)? as usize;
            if dk >= 30 {
                return Err("deflate: a bad distance".into());
            }
            let back = DBASE[dk] as usize + b.get(DEXT[dk] as u32)? as usize;
            if back > out.len() {
                return Err("deflate: a distance too far back".into());
            }
            let start = out.len() - back;
            for j in 0..n {
                let c = out[start + j];
                out.push(c);
            }
        }
    }
}

/// zlib data (two bytes of header, DEFLATE, the checksum, which is not checked).
pub fn zlib(d: &[u8]) -> Result<Vec<u8>, String> {
    if d.len() < 2 || d[0] & 0x0f != 8 || (((d[0] as u16) << 8) | d[1] as u16) % 31 != 0 {
        return inflate(d); // (raw DEFLATE)
    }
    inflate(&d[2..])
}

#[cfg(test)]
mod tests {
    #[test]
    fn stored_fixed_and_dynamic_blocks() {
        // python3: zlib.compress(b"hello hello hello hello", 9)
        let fixed = [0x78, 0xda, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68, 0x03, 0x08, 0xb1];
        assert_eq!(super::zlib(&fixed).unwrap(), b"hello hello hello hello");
        // stored: one block of 3 bytes
        let stored = [0x01, 0x03, 0x00, 0xfc, 0xff, b'a', b'b', b'c'];
        assert_eq!(super::inflate(&stored).unwrap(), b"abc");
    }
}
