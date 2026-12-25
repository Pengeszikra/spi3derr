// The help panel: the help/ markdown files (built into the program) drawn as text, as spider-paint's terminal help
// (bin/term-help.mjs): a row of the sections on top, the section under it, scrolled with the keys or the wheel.
//   ↑ ↓ (k j) a line · PgUp PgDn (Space) a page · Home End (g G) · ← → (Tab, Shift+Tab, h l) the sections ·
//   a click on a section's name · Esc, ?, q: back to the view
// `/md file` shows any markdown (or code) file in the same panel.
use crate::md;
use crate::term::{Cell, Grid, Key};

pub const FILES: &[(&str, &str)] = &[
    ("index.md", include_str!("../help/index.md")),
    ("flying.md", include_str!("../help/flying.md")),
    ("hud.md", include_str!("../help/hud.md")),
    ("demo.md", include_str!("../help/demo.md")),
    ("building.md", include_str!("../help/building.md")),
    ("rotate.md", include_str!("../help/rotate.md")),
    ("edit.md", include_str!("../help/edit.md")),
    ("store.md", include_str!("../help/store.md")),
    ("commands.md", include_str!("../help/commands.md")),
    ("mcp.md", include_str!("../help/mcp.md")),
    ("markdown.md", include_str!("../help/markdown.md")),
    // the content disclaimer: the crate's own files (the same text in every program of the family), /legal [en|hu]
    ("DISCLAIMER.md", include_str!("../DISCLAIMER.md")),
    ("DISCLAIMER.hu.md", include_str!("../DISCLAIMER.hu.md")),
];

pub fn read(file: &str) -> String {
    FILES.iter().find(|(f, _)| *f == file).map(|(_, t)| t.to_string()).unwrap_or_else(|| format!("# {file}\n\nThis section is not there."))
}

/// The sections index.md links to: `- [Title](file.md)`.
pub fn sections(index: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    for l in index.lines() {
        let l = l.trim_start();
        let Some(rest) = l.strip_prefix("- [") else { continue };
        let Some((title, tail)) = rest.split_once("](") else { continue };
        let Some((file, _)) = tail.split_once(')') else { continue };
        if file.ends_with(".md") && !file.contains('/') {
            out.push((file.to_string(), title.to_string()));
        }
    }
    out
}

fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'ő' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'ű' => 'u',
            c => c,
        })
        .collect()
}

pub struct Help {
    /// (file, title, text)
    pub sections: Vec<(String, String, String)>,
    pub at: usize,
    top: usize,
    width: usize,
    lines: Vec<String>,
    plain: Vec<String>,
    marks: std::collections::HashMap<String, usize>,
    tabs: Vec<(usize, usize, usize)>,
    pending: Option<String>,
}

pub enum Answer {
    Used,
    Close,
    Not,
}

impl Help {
    pub fn new() -> Help {
        let index = read("index.md");
        let mut sections = vec![("index.md".to_string(), "Help".to_string(), index.clone())];
        for (f, t) in self::sections(&index) {
            let text = read(&f);
            sections.push((f, t, text));
        }
        Help { sections, at: 0, top: 0, width: 0, lines: vec![], plain: vec![], marks: Default::default(), tabs: vec![], pending: None }
    }
    /// A file of the help, at the first line holding `place` (words) or a heading id.
    pub fn open(&mut self, file: &str, place: Option<&str>) {
        let place = place.filter(|p| !p.is_empty());
        let k = self.sections.iter().position(|s| s.0 == file).unwrap_or(0);
        if k != self.at || self.lines.is_empty() {
            self.at = k;
            self.width = 0;
            self.top = 0;
        }
        self.pending = place.map(String::from);
    }
    /// Any text as one more section (the `/md` command): it replaces the last one opened that way.
    pub fn show(&mut self, file: &str, text: &str) {
        let title = file.rsplit('/').next().unwrap_or(file).to_string();
        let text = crate::mdprint::as_markdown(text, file);
        if let Some(k) = self.sections.iter().position(|s| s.0.starts_with("md:")) {
            self.sections.remove(k);
        }
        self.sections.push((format!("md:{file}"), title, text));
        self.at = self.sections.len() - 1;
        self.width = 0;
        self.top = 0;
    }
    /// Where a word is first said in the help: (file, the text from it). A section whose title or file name holds
    /// the word opens at its top; then the sections' text; the index last (its links name every file).
    pub fn find(&self, word: &str) -> Option<(String, String)> {
        let q = fold(word.trim());
        if q.is_empty() {
            return None;
        }
        if let Some(s) = self.sections.iter().skip(1).find(|s| fold(&s.1).contains(&q) || fold(&s.0).contains(&q)) {
            return Some((s.0.clone(), String::new()));
        }
        let order = (1..self.sections.len()).chain(std::iter::once(0));
        for k in order {
            let (f, _, text) = &self.sections[k];
            for l in text.lines() {
                let fl = fold(l);
                if let Some(at) = fl.find(&q) {
                    let from = fl[..at].chars().count().saturating_sub(4);
                    return Some((f.clone(), l.chars().skip(from).collect()));
                }
            }
        }
        None
    }
    fn layout(&mut self, cols: usize) {
        if cols == self.width && !self.lines.is_empty() {
            return;
        }
        self.width = cols;
        let (file, _, text) = &self.sections[self.at];
        let (lines, marks) = md::lines(text, file.trim_start_matches("md:"), cols.max(20), true, 14);
        self.plain = lines.iter().map(|l| fold(&crate::mdprint::strip(l))).collect();
        self.lines = lines;
        self.marks = marks;
        if let Some(p) = self.pending.take() {
            self.go(&p);
        }
    }
    fn go(&mut self, place: &str) {
        if let Some(&k) = self.marks.get(place.trim_start_matches('#')) {
            self.top = k.saturating_sub(1);
            return;
        }
        let key: String = fold(&place.split_whitespace().collect::<Vec<_>>().join(" ")).chars().take(24).collect();
        let key = crate::mdprint::strip(&key).replace(['*', '`', '|'], "");
        let key = key.trim();
        if key.is_empty() {
            return;
        }
        if let Some(k) = self.plain.iter().position(|l| l.replace(['*', '`', '|'], "").contains(key)) {
            self.top = k.saturating_sub(2);
        }
    }
    pub fn section(&mut self, step: i64) {
        let n = self.sections.len() as i64;
        self.at = ((self.at as i64 + step).rem_euclid(n)) as usize;
        self.width = 0;
        self.top = 0;
    }
    pub fn scroll(&mut self, n: i64, rows: usize) {
        let max = self.lines.len().saturating_sub(rows.saturating_sub(2)) as i64;
        self.top = (self.top as i64 + n).clamp(0, max.max(0)) as usize;
    }
    /// Draw into the grid's rows y0..y0+rows (the section row first).
    pub fn draw(&mut self, g: &mut Grid, y0: usize, rows: usize) {
        let cols = g.w;
        self.layout(cols);
        let bar = [11, 11, 10];
        g.fill(0, y0, cols, rows, bar);
        // the section row: the names, the current one lit; scrolled so the current one shows
        let names: Vec<String> = self.sections.iter().map(|s| format!(" {} ", s.1.split(" (").next().unwrap_or(&s.1))).collect();
        let mut first = 0;
        while first < self.at && names[first..=self.at].iter().map(|n| n.chars().count() + 1).sum::<usize>() > cols {
            first += 1;
        }
        self.tabs.clear();
        let mut x = 0;
        for (k, n) in names.iter().enumerate().skip(first) {
            let w = n.chars().count();
            if x + w > cols {
                break;
            }
            let (fg, bg, bold) = if k == self.at { ([4, 24, 26], [47, 191, 201], true) } else { ([150, 154, 146], [26, 28, 24], false) };
            for (i, ch) in n.chars().enumerate() {
                g.set(x + i, y0, Cell { fg, bg, ch, bold });
            }
            self.tabs.push((x, x + w, k));
            x += w + 1;
        }
        let max = self.lines.len().saturating_sub(rows.saturating_sub(2));
        self.top = self.top.min(max);
        for i in 0..rows.saturating_sub(1) {
            if let Some(l) = self.lines.get(self.top + i) {
                g.ansi(0, y0 + 1 + i, l, bar, cols);
            }
        }
    }
    pub fn click(&mut self, x: usize) {
        if let Some(&(_, _, k)) = self.tabs.iter().find(|(a, b, _)| x >= *a && x < *b) {
            self.at = k;
            self.width = 0;
            self.top = 0;
        }
    }
    pub fn key(&mut self, k: Key, rows: usize) -> Answer {
        let page = rows.saturating_sub(3).max(1) as i64;
        match k {
            Key::Esc | Key::Char('q') | Key::Char('?') => return Answer::Close,
            Key::Up | Key::Char('k') => self.scroll(-1, rows),
            Key::Down | Key::Char('j') => self.scroll(1, rows),
            Key::PageUp | Key::Char('b') => self.scroll(-page, rows),
            Key::PageDown | Key::Char(' ') => self.scroll(page, rows),
            Key::Home | Key::Char('g') => self.top = 0,
            Key::End | Key::Char('G') => self.scroll(i64::MAX / 4, rows),
            Key::Left | Key::BackTab | Key::Char('h') => self.section(-1),
            Key::Right | Key::Tab | Key::Char('l') => self.section(1),
            _ => return Answer::Not,
        }
        Answer::Used
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_section_is_there() {
        let h = Help::new();
        assert!(h.sections.len() >= 7, "{}", h.sections.len());
        for (f, _, t) in &h.sections {
            assert!(!t.contains("This section is not there"), "{f}");
        }
        assert_eq!(h.find("store").unwrap().0, "store.md");
        assert_eq!(h.find("rotate").unwrap().0, "rotate.md");
        assert_eq!(h.find("Rodrigues").unwrap().0, "rotate.md");
        assert!(h.find("no such word anywhere").is_none());
    }
    #[test]
    fn draws_and_scrolls() {
        let mut h = Help::new();
        let mut g = Grid::new(60, 20, [0, 0, 0]);
        h.open("rotate.md", None);
        h.draw(&mut g, 0, 20);
        let row: String = (0..60).map(|x| g.get(x, 0).ch).collect();
        assert!(row.contains("Turning things"), "{row}"); // (the row is scrolled to the section that is open)
        h.scroll(5, 20);
        h.draw(&mut g, 0, 20);
        assert!(matches!(h.key(Key::Esc, 20), Answer::Close));
    }
}
