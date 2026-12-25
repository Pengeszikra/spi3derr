// The glyph atlas (src/desk/font.bin, made by tools/font.py from DejaVu Sans Mono): coverage per glyph, one cell each.
#[allow(dead_code)]
pub struct Font {
    pub cw: usize,
    pub ch: usize,
    pub baseline: usize,
    /// the atlas: `cols` glyphs a row
    pub cols: usize,
    pub rows: usize,
    pub pixels: Vec<u8>,
    index: std::collections::HashMap<char, usize>,
}

const DATA: &[u8] = include_bytes!("font.bin");
pub const COLS: usize = 64;

impl Font {
    pub fn load() -> Font {
        let u16_at = |o: usize| u16::from_le_bytes([DATA[o], DATA[o + 1]]) as usize;
        let u32_at = |o: usize| u32::from_le_bytes([DATA[o], DATA[o + 1], DATA[o + 2], DATA[o + 3]]);
        assert_eq!(&DATA[..4], b"SPF1");
        let (cw, ch, baseline) = (u16_at(4), u16_at(6), u16_at(8));
        let n = u32_at(10) as usize;
        let codes: Vec<u32> = (0..n).map(|i| u32_at(14 + 4 * i)).collect();
        let mut at = 14 + 4 * n;
        let rows = n.div_ceil(COLS) + 1;
        let (aw, ah) = (COLS * cw, rows * ch);
        let mut pixels = vec![0u8; aw * ah];
        let mut index = std::collections::HashMap::new();
        for (g, &c) in codes.iter().enumerate() {
            let mut px = Vec::with_capacity(cw * ch);
            while px.len() < cw * ch {
                if DATA[at] == 0 {
                    px.extend(std::iter::repeat_n(0u8, DATA[at + 1] as usize));
                    at += 2;
                } else {
                    px.push(DATA[at]);
                    at += 1;
                }
            }
            let (gx, gy) = ((g % COLS) * cw, (g / COLS) * ch);
            for y in 0..ch {
                pixels[(gy + y) * aw + gx..(gy + y) * aw + gx + cw].copy_from_slice(&px[y * cw..(y + 1) * cw]);
            }
            if let Some(c) = char::from_u32(c) {
                index.insert(c, g);
            }
        }
        // the last slot: a solid cell (backgrounds and the cursor)
        let solid = rows * COLS - 1;
        let (gx, gy) = ((solid % COLS) * cw, (solid / COLS) * ch);
        for y in 0..ch {
            pixels[(gy + y) * aw + gx..(gy + y) * aw + gx + cw].fill(255);
        }
        index.insert('\u{1}', solid);
        Font { cw, ch, baseline, cols: COLS, rows, pixels, index }
    }
    /// The atlas slot of a character (a missing one: '?').
    pub fn slot(&self, c: char) -> usize {
        self.index.get(&c).or_else(|| self.index.get(&'?')).copied().unwrap_or(0)
    }
    pub fn solid(&self) -> usize {
        self.index[&'\u{1}']
    }
    #[allow(dead_code)]
    pub fn has(&self, c: char) -> bool {
        self.index.contains_key(&c)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_atlas_reads_and_has_the_workshop_s_characters() {
        let f = super::Font::load();
        assert_eq!((f.cw, f.ch), (20, 40));
        for c in "Az ő ű → ↑ ◎ ▀ █ · — 🚗 🕷 🚀 ❚ ▶".chars().filter(|c| *c != ' ') {
            assert!(f.has(c), "{c}");
        }
        let g = f.slot('A');
        let (gx, gy) = ((g % f.cols) * f.cw, (g / f.cols) * f.ch);
        let ink: u32 = (0..f.ch).flat_map(|y| (0..f.cw).map(move |x| (x, y))).map(|(x, y)| f.pixels[(gy + y) * f.cols * f.cw + gx + x] as u32).sum();
        assert!(ink > 20000, "{ink}");
    }
}
