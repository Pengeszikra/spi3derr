// A small markdown reader with two outputs from the same blocks: the smallest HTML (the code blocks coloured by
// highlight.rs, with two-letter tags the stylesheet colours) and terminal lines (24-bit colours, wrapped to a width).
// Blocks: # headings (with ids), paragraphs, - / 1. lists (nested by indent), > quotes, | tables |, ``` fences, ---,
// images. Inline: `code`, **bold**, *italic* / _italic_, [links](…), ![images](…), \escapes. No raw HTML, no code runs.
//
// A port of spider-paint's src/md/markdown.js (tests/parity.mjs compares the two outputs on the same files).
use super::highlight::{highlight, PALETTE};
use std::collections::HashMap;

// ---- inline: segments
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seg {
    pub text: String,
    pub b: bool,
    pub i: bool,
    pub code: bool,
    pub href: Option<String>,
    pub img: Option<String>,
}

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}
fn cs(v: &[char]) -> String {
    v.iter().collect()
}
fn starts(s: &[char], i: usize, p: &str) -> bool {
    let mut k = i;
    for c in p.chars() {
        if s.get(k) != Some(&c) {
            return false;
        }
        k += 1;
    }
    true
}
fn index_of(s: &[char], p: &str, from: usize) -> Option<usize> {
    let n = p.chars().count();
    (from..=s.len().saturating_sub(n)).find(|&k| k + n <= s.len() && starts(s, k, p))
}
fn index_of_char(s: &[char], c: char, from: usize) -> Option<usize> {
    (from..s.len()).find(|&k| s[k] == c)
}

// [text](href "title") / ![alt](src "title") at k: (inner text, target, end)
fn link_at(s: &[char], k: usize, image: bool) -> Option<(String, String, usize)> {
    let mut i = k;
    if image {
        if s.get(i) != Some(&'!') {
            return None;
        }
        i += 1;
    }
    if s.get(i) != Some(&'[') {
        return None;
    }
    i += 1;
    let t0 = i;
    while i < s.len() && s[i] != ']' {
        if !image && s[i] == '\\' && i + 1 < s.len() {
            i += 1;
        }
        i += 1;
    }
    if s.get(i) != Some(&']') || s.get(i + 1) != Some(&'(') {
        return None;
    }
    let text = cs(&s[t0..i]);
    i += 2;
    let h0 = i;
    while i < s.len() && s[i] != ')' && !s[i].is_whitespace() {
        i += 1;
    }
    if i == h0 {
        return None;
    }
    let href = cs(&s[h0..i]);
    // (\s+"title")?
    let mut j = i;
    while j < s.len() && s[j].is_whitespace() {
        j += 1;
    }
    if j > i && s.get(j) == Some(&'"') {
        if let Some(q) = index_of_char(s, '"', j + 1) {
            if s.get(q + 1) == Some(&')') {
                return Some((text, href, q + 2));
            }
        }
    }
    if s.get(i) == Some(&')') {
        Some((text, href, i + 1))
    } else {
        None
    }
}

pub fn inline(src: &str) -> Vec<Seg> {
    let s = chars(src);
    let mut out: Vec<Seg> = Vec::new();
    let mut buf = String::new();
    let mut b = false;
    let mut it: Option<char> = None;
    let flush = |buf: &mut String, out: &mut Vec<Seg>, b: bool, it: Option<char>| {
        if !buf.is_empty() {
            out.push(Seg { text: std::mem::take(buf), b, i: it.is_some(), ..Default::default() });
        }
    };
    let mut k = 0;
    while k < s.len() {
        let c = s[k];
        if c == '\\' && s.get(k + 1).is_some_and(|n| "\\`*_[]()#+-.!|>~{}".contains(*n)) {
            buf.push(s[k + 1]);
            k += 2;
            continue;
        }
        if c == '`' {
            let mut t = k;
            while t < s.len() && s[t] == '`' {
                t += 1;
            }
            let ticks: String = "`".repeat(t - k);
            if let Some(end) = index_of(&s, &ticks, t) {
                if end > 0 {
                    flush(&mut buf, &mut out, b, it);
                    let mut text = cs(&s[t..end]);
                    if text.len() >= 2 && text.starts_with(' ') && text.ends_with(' ') && !text.contains('\n') {
                        text = text[1..text.len() - 1].to_string();
                    }
                    out.push(Seg { text, code: true, ..Default::default() });
                    k = end + (t - k);
                    continue;
                }
            }
        }
        if let Some((alt, img, end)) = link_at(&s, k, true) {
            flush(&mut buf, &mut out, b, it);
            out.push(Seg { text: alt, img: Some(img), ..Default::default() });
            k = end;
            continue;
        }
        if let Some((text, href, end)) = link_at(&s, k, false) {
            flush(&mut buf, &mut out, b, it);
            for mut x in inline(&text) {
                x.href = Some(href.clone());
                x.b = x.b || b;
                x.i = x.i || it.is_some();
                out.push(x);
            }
            k = end;
            continue;
        }
        if c == '<' && (starts(&s, k + 1, "http://") || starts(&s, k + 1, "https://")) {
            let mut e = k + 1;
            while e < s.len() && s[e] != '>' && !s[e].is_whitespace() {
                e += 1;
            }
            if s.get(e) == Some(&'>') {
                flush(&mut buf, &mut out, b, it);
                let u = cs(&s[k + 1..e]);
                out.push(Seg { text: u.clone(), href: Some(u), ..Default::default() });
                k = e + 1;
                continue;
            }
        }
        if starts(&s, k, "**") || starts(&s, k, "__") {
            let mark = cs(&s[k..k + 2]);
            if b || index_of(&s, &mark, k + 2).is_some_and(|e| e > k + 2) {
                flush(&mut buf, &mut out, b, it);
                b = !b;
                k += 2;
                continue;
            }
        }
        if (c == '*' || c == '_') && s.get(k + 1) != Some(&c) {
            let before = if k > 0 { s[k - 1] } else { ' ' };
            let after = s.get(k + 1).copied().unwrap_or(' ');
            let opening = it.is_none()
                && !after.is_whitespace()
                && (c == '*' || "([“\"'-".contains(before) || before.is_whitespace() || k == 0)
                && index_of_char(&s, c, k + 1).is_some_and(|e| e > k + 1);
            let closing = it == Some(c) && !before.is_whitespace() && (c == '*' || !(after.is_ascii_alphanumeric() || after == '_'));
            if opening || closing {
                flush(&mut buf, &mut out, b, it);
                it = if opening { Some(c) } else { None };
                k += 1;
                continue;
            }
        }
        buf.push(c);
        k += 1;
    }
    flush(&mut buf, &mut out, b, it);
    out
}

// ---- blocks
pub fn slug(text: &str) -> String {
    // drop <tags> and ` * _, keep letters, numbers, spaces and -
    let mut t = String::new();
    let mut in_tag = false;
    let s = chars(&text.to_lowercase());
    let mut k = 0;
    while k < s.len() {
        let c = s[k];
        if c == '<' && index_of_char(&s, '>', k + 1).is_some_and(|e| !s[k + 1..e].contains(&'<') && e > k + 1) {
            in_tag = true;
        }
        if in_tag {
            if c == '>' {
                in_tag = false;
            }
            k += 1;
            continue;
        }
        if c.is_alphanumeric() || c.is_whitespace() || c == '-' {
            t.push(c);
        }
        k += 1;
    }
    let out = t.split_whitespace().collect::<Vec<_>>().join("-");
    if out.is_empty() {
        "section".into()
    } else {
        out
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub text: String,
    pub children: Vec<Block>,
}

#[derive(Clone, Debug)]
pub enum Block {
    H { level: usize, text: String, id: String },
    P { text: String },
    Code { lang: String, text: String },
    List { ordered: bool, items: Vec<Item> },
    Quote { blocks: Vec<Block> },
    Table { head: Vec<String>, align: Vec<char>, rows: Vec<Vec<String>> },
    Hr,
}

fn lead(l: &str) -> usize {
    l.chars().take_while(|c| c.is_whitespace()).count()
}
fn cslice(l: &str, from: usize) -> String {
    l.chars().skip(from).collect()
}
// ^(\s*)([-*+]|\d+[.)])\s+(.*)$ -> (indent, ordered, text)
fn list_item(l: &str) -> Option<(usize, bool, String)> {
    let s = chars(l);
    let ind = lead(l);
    let mut k = ind;
    let ordered;
    if s.get(k).is_some_and(|c| "-*+".contains(*c)) {
        k += 1;
        ordered = false;
    } else {
        let d = k;
        while k < s.len() && s[k].is_ascii_digit() {
            k += 1;
        }
        if k == d || !s.get(k).is_some_and(|c| *c == '.' || *c == ')') {
            return None;
        }
        k += 1;
        ordered = true;
    }
    let w = k;
    while k < s.len() && s[k].is_whitespace() {
        k += 1;
    }
    if k == w {
        return None;
    }
    Some((ind, ordered, cs(&s[k..])))
}
// ^(\s*)(`{3,}|~{3,})\s*([^\s`]*)?.*$ -> (indent, char, count, lang)
fn fence_open(l: &str) -> Option<(usize, char, usize, String)> {
    let s = chars(l);
    let ind = lead(l);
    let c = *s.get(ind)?;
    if c != '`' && c != '~' {
        return None;
    }
    let mut k = ind;
    while k < s.len() && s[k] == c {
        k += 1;
    }
    let n = k - ind;
    if n < 3 {
        return None;
    }
    while k < s.len() && s[k].is_whitespace() {
        k += 1;
    }
    let l0 = k;
    while k < s.len() && !s[k].is_whitespace() && s[k] != '`' {
        k += 1;
    }
    Some((ind, c, n, cs(&s[l0..k])))
}
fn fence_close(l: &str, c: char, n: usize) -> bool {
    let t = l.trim();
    t.chars().count() >= n && t.chars().all(|x| x == c)
}
// ^(#{1,6})\s+(.*?)\s*#*\s*$
fn heading(l: &str) -> Option<(usize, String)> {
    let h = l.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&h) {
        return None;
    }
    let rest = cslice(l, h);
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim_end().to_string();
    Some((h, text))
}
// ^\s{0,3}([-*_])(\s*\1){2,}\s*$
fn is_hr(l: &str) -> bool {
    if lead(l) > 3 {
        return false;
    }
    let t: Vec<char> = l.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && "-*_".contains(t[0]) && t.iter().all(|c| *c == t[0])
}
fn is_quote(l: &str) -> bool {
    l.trim_start().starts_with('>')
}
fn is_table_row(l: &str) -> bool {
    let t = l.trim();
    t.chars().count() >= 2 && t.starts_with('|') && t.ends_with('|') && l.trim_start().starts_with('|')
}
fn is_table_delim(l: &str) -> bool {
    let mut t = l.trim();
    t = t.strip_prefix('|').unwrap_or(t);
    t = t.strip_suffix('|').unwrap_or(t);
    !t.trim().is_empty()
        && t.split('|').all(|c| {
            let c = c.trim();
            let c = c.strip_prefix(':').unwrap_or(c);
            let c = c.strip_suffix(':').unwrap_or(c);
            c.len() >= 2 && c.chars().all(|x| x == '-')
        })
}
fn cells(l: &str) -> Vec<String> {
    let t = l.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    let s = chars(t);
    let mut out = vec![];
    let mut cur = String::new();
    for k in 0..s.len() {
        if s[k] == '|' && !(k > 0 && s[k - 1] == '\\') {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(s[k]);
        }
    }
    out.push(cur);
    out.into_iter().map(|c| c.trim().replace("\\|", "|")).collect()
}
// a line that starts another block (ends a paragraph)
fn breaks_para(l: &str) -> bool {
    if l.trim().is_empty() {
        return true;
    }
    let h = l.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&h) && cslice(l, h).starts_with(char::is_whitespace) {
        return true;
    }
    let t = l.trim_start();
    is_quote(l) || t.starts_with("```") || t.starts_with("~~~") || list_item(l).is_some() || (t.starts_with('|') && l.trim_end().ends_with('|') && t.trim_end().chars().count() >= 2)
}

/// markdown -> blocks; ids: the heading ids so far (shared by a quote's blocks, made unique: title, title-1, …)
pub fn parse(md: &str) -> Vec<Block> {
    parse_ids(md, &mut HashMap::new())
}

pub fn parse_ids(md: &str, ids: &mut HashMap<String, usize>) -> Vec<Block> {
    let md = md.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = md.split('\n').collect();
    let mut blocks = vec![];
    let unique = |s: String, ids: &mut HashMap<String, usize>| {
        let n = *ids.get(&s).unwrap_or(&0);
        ids.insert(s.clone(), n + 1);
        if n > 0 {
            format!("{s}-{n}")
        } else {
            s
        }
    };
    let get = |k: usize| lines.get(k).copied();
    let mut k = 0;
    while k < lines.len() {
        let line = lines[k];
        if line.trim().is_empty() {
            k += 1;
            continue;
        }
        if let Some((ind, c, n, lang)) = fence_open(line) {
            let mut body = vec![];
            let mut j = k + 1;
            while j < lines.len() && !fence_close(lines[j], c, n) {
                body.push(cslice(lines[j], ind.min(lead(lines[j]))));
                j += 1;
            }
            blocks.push(Block::Code { lang, text: body.join("\n") });
            k = j + 1;
            continue;
        }
        if let Some((level, text)) = heading(line) {
            let id = unique(slug(&text), ids);
            blocks.push(Block::H { level, text, id });
            k += 1;
            continue;
        }
        if is_hr(line) {
            blocks.push(Block::Hr);
            k += 1;
            continue;
        }
        if is_quote(line) {
            let mut inner = vec![];
            while k < lines.len() && is_quote(lines[k]) {
                let t = lines[k].trim_start();
                let t = &t[1..];
                inner.push(t.strip_prefix(|c: char| c.is_whitespace()).unwrap_or(t).to_string());
                k += 1;
            }
            blocks.push(Block::Quote { blocks: parse_ids(&inner.join("\n"), ids) });
            continue;
        }
        if is_table_row(line) && get(k + 1).is_some_and(is_table_delim) {
            let head = cells(line);
            let align = cells(lines[k + 1])
                .iter()
                .map(|c| {
                    let cc: Vec<char> = c.chars().collect();
                    if cc.len() >= 3 && cc[0] == ':' && cc[cc.len() - 1] == ':' && cc[1..cc.len() - 1].iter().all(|x| *x == '-') {
                        'c'
                    } else if c.ends_with("-:") {
                        'r'
                    } else {
                        ' '
                    }
                })
                .collect();
            let mut rows = vec![];
            k += 2;
            while k < lines.len() && lines[k].trim_start().starts_with('|') {
                rows.push(cells(lines[k]));
                k += 1;
            }
            blocks.push(Block::Table { head, align, rows });
            continue;
        }
        if let Some((base, ordered, _)) = list_item(line) {
            // a list: its items, the deeper lines belong to the item (a nested list)
            let mut items = vec![];
            while k < lines.len() {
                let Some((ind, _, first)) = list_item(lines[k]) else { break };
                if ind != base {
                    break;
                }
                let mut text = vec![first];
                let mut sub: Vec<String> = vec![];
                k += 1;
                while k < lines.len() {
                    let l = lines[k];
                    if l.trim().is_empty() {
                        if let Some(n) = get(k + 1) {
                            if lead(n) > 0 && !n.trim().is_empty() && lead(n) > base {
                                sub.push(String::new());
                                k += 1;
                                continue;
                            }
                        }
                        break;
                    }
                    let ind = lead(l);
                    let t = l.trim_start();
                    if ind > base && list_item(l).is_some() {
                        sub.push(cslice(l, base + 2));
                    } else if ind > base || (list_item(l).is_none() && sub.is_empty() && !(t.starts_with('#') || t.starts_with('>') || t.starts_with('|') || t.starts_with("```"))) {
                        if sub.is_empty() {
                            text.push(l.trim().to_string());
                        } else {
                            sub.push(cslice(l, base + 2));
                        }
                    } else {
                        break;
                    }
                    k += 1;
                }
                let children = if sub.is_empty() { vec![] } else { parse_ids(&sub.join("\n"), ids) };
                items.push(Item { text: text.join(" "), children });
            }
            blocks.push(Block::List { ordered, items });
            continue;
        }
        // a paragraph: up to a blank line or another block
        let mut para = vec![line.trim().to_string()];
        k += 1;
        while k < lines.len() && !breaks_para(lines[k]) {
            para.push(lines[k].trim().to_string());
            k += 1;
        }
        blocks.push(Block::P { text: para.join(" ") });
    }
    blocks
}

/// The headings as an outline: (level, text, id).
pub fn outline(blocks: &[Block]) -> Vec<(usize, String, String)> {
    blocks.iter().filter_map(|b| if let Block::H { level, text, id } = b { Some((*level, text.clone(), id.clone())) } else { None }).collect()
}

// ---- HTML: as small as it can be
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn inline_html(src: &str, link: &dyn Fn(&str) -> String) -> String {
    inline(src)
        .iter()
        .map(|s| {
            if let Some(img) = &s.img {
                return format!("<img src=\"{}\" alt=\"{}\">", esc(&link(img)), esc(&s.text));
            }
            let mut t = if s.code { format!("<code>{}</code>", esc(&s.text)) } else { esc(&s.text) };
            if s.i {
                t = format!("<i>{t}</i>");
            }
            if s.b {
                t = format!("<b>{t}</b>");
            }
            match &s.href {
                Some(h) => format!("<a href=\"{}\"{}>{t}</a>", esc(&link(h)), if h.starts_with("http:") || h.starts_with("https:") { " target=\"_blank\" rel=\"noopener\"" } else { "" }),
                None => t,
            }
        })
        .collect()
}

/// The tokens of a code block as HTML: <rw>const</rw> … (the tags are the styles; plain text stays bare).
pub fn code_html(text: &str, lang: &str) -> String {
    highlight(text, lang).iter().map(|(t, s)| if s.is_empty() { esc(t) } else { format!("<{s}>{}</{s}>", esc(t)) }).collect()
}

pub fn to_html(blocks: &[Block], link: &dyn Fn(&str) -> String) -> String {
    let il = |t: &str| inline_html(t, link);
    blocks
        .iter()
        .map(|b| match b {
            Block::H { level, text, id } => format!("<h{level} id=\"{id}\">{}</h{level}>", il(text)),
            Block::P { text } => format!("<p>{}</p>", il(text)),
            Block::Hr => "<hr>".into(),
            Block::Code { lang, text } => format!("<pre{}><code>{}</code></pre>", if lang.is_empty() { String::new() } else { format!(" data-lang=\"{}\"", esc(lang)) }, code_html(text, lang)),
            Block::Quote { blocks } => format!("<blockquote>{}</blockquote>", to_html(blocks, link)),
            Block::List { ordered, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                format!("<{tag}>{}</{tag}>", items.iter().map(|it| format!("<li>{}{}</li>", il(&it.text), to_html(&it.children, link))).collect::<String>())
            }
            Block::Table { head, align, rows } => {
                let al = |k: usize| match align.get(k) {
                    Some('c') => " align=\"center\"",
                    Some('r') => " align=\"right\"",
                    _ => "",
                };
                format!(
                    "<table><tr>{}</tr>{}</table>",
                    head.iter().enumerate().map(|(k, c)| format!("<th{}>{}</th>", al(k), il(c))).collect::<String>(),
                    rows.iter().map(|r| format!("<tr>{}</tr>", r.iter().enumerate().map(|(k, c)| format!("<td{}>{}</td>", al(k), il(c))).collect::<String>())).collect::<String>()
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The stylesheet for the code colours (scope: a selector the rendered markdown sits in).
pub fn code_css(scope: &str) -> String {
    PALETTE.iter().map(|(k, c)| format!("{scope} {k} {{ color: {c}; }}")).collect::<Vec<_>>().join("\n")
}

// ---- terminal lines: 24-bit colours, wrapped to `width`
fn rgb(hex: &str) -> String {
    let h = hex.trim_start_matches('#');
    (0..3).map(|k| u8::from_str_radix(&h[k * 2..k * 2 + 2], 16).unwrap_or(0).to_string()).collect::<Vec<_>>().join(";")
}
pub fn fg(hex: &str) -> String {
    format!("\x1b[38;2;{}m", rgb(hex))
}
fn bgc(hex: &str) -> String {
    format!("\x1b[48;2;{}m", rgb(hex))
}
const RESET: &str = "\x1b[0m";
const TEXT: &str = "#c9cdc2";
const DIM: &str = "#8a8e86";
const HEAD: [&str; 6] = ["#f0c27a", "#e8a55a", "#d9b98a", "#c9b48f", "#c9b48f", "#c9b48f"];
const CODE_BG: &str = "#181a1c";
const LINK: &str = "#7fb7ff";
const INLINE_CODE: &str = "#9fd4ff";

/// The visible width of a terminal line (escape codes do not count).
pub fn visible(s: &str) -> usize {
    let mut n = 0;
    let mut esc = false;
    let mut csi = false;
    for c in s.chars() {
        if esc {
            if csi {
                if c.is_ascii_digit() || c == ';' {
                    continue;
                }
                esc = false;
                csi = false;
                if c == 'm' {
                    continue;
                }
                n += 1; // (not an SGR code: the JavaScript regex does not drop it either)
                continue;
            }
            if c == '[' {
                csi = true;
                continue;
            }
            esc = false;
            n += 2;
            continue;
        }
        if c == '\x1b' {
            esc = true;
            continue;
        }
        n += c.len_utf16();
    }
    n
}

// widths count UTF-16 units, as the JavaScript original does (an emoji is two: about as wide as it shows)
fn u16len(v: &[char]) -> usize {
    v.iter().map(|c| c.len_utf16()).sum()
}
// how many characters fit in `units` (never half a character; at least one, so a line always moves on)
fn fit(v: &[char], units: usize) -> usize {
    let mut n = 0;
    let mut u = 0;
    while n < v.len() && u + v[n].len_utf16() <= units {
        u += v[n].len_utf16();
        n += 1;
    }
    n.max(1).min(v.len())
}

fn trim_spaces(s: &str) -> String {
    s.trim_end_matches(' ').to_string()
}

#[derive(Clone)]
struct Word {
    space: bool,
    text: String,
    style: String,
}

// words with their look -> lines no wider than width (a word longer than the width is cut)
fn wrap_words(words: &[Word], width: usize, first: &str, next: &str) -> Vec<String> {
    let mut lines = vec![];
    let mut line = first.to_string();
    let mut len = visible(first);
    let mut empty = true;
    for w in words {
        if w.space {
            if !empty {
                line.push(' ');
                len += 1;
            }
            continue;
        }
        let mut text: Vec<char> = w.text.chars().collect();
        while !text.is_empty() {
            let room = width as isize - len as isize;
            if u16len(&text) as isize <= room {
                line += &w.style;
                line += &cs(&text);
                line += RESET;
                len += u16len(&text);
                empty = false;
                text.clear();
            } else if !empty && u16len(&text) as isize <= width as isize - visible(next) as isize {
                lines.push(trim_spaces(&line));
                line = next.to_string();
                len = visible(next);
                empty = true;
            } else {
                let cut = fit(&text, room.max(1) as usize);
                line += &w.style;
                line += &cs(&text[..cut]);
                line += RESET;
                lines.push(line);
                line = next.to_string();
                len = visible(next);
                empty = true;
                text.drain(..cut);
            }
        }
    }
    if !empty || lines.is_empty() {
        lines.push(trim_spaces(&line));
    }
    lines
}

fn style_of(s: &Seg, base: &str) -> String {
    let mut st = if s.code {
        fg(INLINE_CODE)
    } else if s.href.is_some() {
        format!("{}\x1b[4m", fg(LINK))
    } else {
        fg(base)
    };
    if s.b {
        st += "\x1b[1m";
    }
    if s.i {
        st += "\x1b[3m";
    }
    st
}

fn seg_words(segs: &[Seg], base: &str) -> Vec<Word> {
    let mut out = vec![];
    for s in segs {
        if let Some(img) = &s.img {
            out.push(Word { space: false, text: format!("[image: {}]", if s.text.is_empty() { img } else { &s.text }), style: fg(DIM) });
            continue;
        }
        let st = style_of(s, base);
        // split on runs of spaces, keeping them
        let mut cur = String::new();
        let mut cur_space = false;
        for c in s.text.chars() {
            let sp = c == ' ';
            if !cur.is_empty() && sp != cur_space {
                out.push(Word { space: cur_space, text: std::mem::take(&mut cur), style: st.clone() });
            }
            cur_space = sp;
            cur.push(c);
        }
        if !cur.is_empty() {
            out.push(Word { space: cur_space, text: cur, style: st.clone() });
        }
    }
    out
}

fn words_of(src: &str, base: &str) -> Vec<Word> {
    seg_words(&inline(src), base)
}

/// image(src, alt, cols): a picture's own lines (None: its alt text stays), for the caller that has read the pictures.
pub type ImageFn<'a> = &'a dyn Fn(&str, &str, usize) -> Option<Vec<String>>;

/// markdown -> terminal lines (each at most `width` visible characters) and the line of each heading id.
pub fn to_ansi(blocks: &[Block], width: usize, image: Option<ImageFn>) -> (Vec<String>, HashMap<String, usize>) {
    let mut out: Vec<String> = vec![];
    let mut marks = HashMap::new();
    walk(blocks, "", width, image, &mut out, &mut marks);
    (out, marks)
}

fn para(out: &mut Vec<String>, text: &str, first: &str, next: &str, base: &str, width: usize, image: Option<ImageFn>) {
    let segs = inline(text);
    let Some(image) = image.filter(|_| segs.iter().any(|x| x.img.is_some())) else {
        out.extend(wrap_words(&seg_words(&segs, base), width, first, next));
        return;
    };
    // a paragraph with pictures: the text around them wrapped, each picture on lines of its own
    let mut run: Vec<Seg> = vec![];
    for x in segs {
        let Some(src) = x.img.clone().filter(|s| !s.trim().is_empty()) else {
            run.push(x);
            continue;
        };
        let Some(lines) = image(&src, &x.text, width.saturating_sub(visible(next))) else {
            run.push(x);
            continue;
        };
        if !run.is_empty() {
            out.extend(wrap_words(&seg_words(&run, base), width, first, next));
            run.clear();
        }
        out.extend(lines.iter().map(|l| format!("{next}{l}")));
        if !x.text.is_empty() {
            out.push(format!("{next}{}{}{RESET}", fg(DIM), x.text)); // (its alt text as the caption)
        }
    }
    if !run.is_empty() {
        out.extend(wrap_words(&seg_words(&run, base), width, first, next));
    }
}

fn walk(bs: &[Block], indent: &str, width: usize, image: Option<ImageFn>, out: &mut Vec<String>, marks: &mut HashMap<String, usize>) {
    let blank = indent.trim_end().to_string();
    for b in bs {
        if !out.is_empty() && *out.last().unwrap() != blank && !matches!(b, Block::List { .. }) {
            out.push(blank.clone());
        }
        match b {
            Block::H { level, text, id } => {
                marks.insert(id.clone(), out.len());
                let color = HEAD[level - 1];
                let st = format!("{}\x1b[1m", fg(color));
                let ws: Vec<Word> = words_of(text, color).into_iter().map(|w| if w.space { w } else { Word { style: format!("{st}{}", w.style), ..w } }).collect();
                out.extend(wrap_words(&ws, width, indent, indent));
                if *level <= 2 {
                    let n = (visible(out.last().unwrap()) as isize - visible(indent) as isize).max(8) as usize;
                    let n = n.min(width.saturating_sub(visible(indent)));
                    out.push(format!("{indent}{}{}{RESET}", fg(color), if *level == 1 { "━" } else { "─" }.repeat(n)));
                }
            }
            Block::P { text } => para(out, text, indent, indent, TEXT, width, image),
            Block::Hr => out.push(format!("{indent}{}{}{RESET}", fg(DIM), "─".repeat(width.saturating_sub(visible(indent))))),
            Block::Quote { blocks } => {
                let bar = format!("{indent}{}│{RESET} ", fg("#5a6a5a"));
                walk(blocks, &bar, width, image, out, marks);
            }
            Block::List { ordered, items } => {
                for (k, it) in items.iter().enumerate() {
                    let mark = if *ordered { format!("{}.", k + 1) } else { "•".into() };
                    let pad = format!("{indent}{}", " ".repeat(mark.chars().count() + 1));
                    para(out, &it.text, &format!("{indent}{}{mark}{RESET} ", fg(DIM)), &pad, TEXT, width, image);
                    if !it.children.is_empty() {
                        walk(&it.children, &pad, width, image, out, marks);
                    }
                }
            }
            Block::Code { lang, text } => {
                let inner = width as isize - visible(indent) as isize - 2;
                // tokens -> lines, cut at the width (code is not word-wrapped: a long line goes on, marked ↪)
                let mut lines: Vec<(Vec<(String, &str)>, isize)> = vec![];
                let mut line: Vec<(String, &str)> = vec![];
                let mut len = 0isize;
                for (t, s) in highlight(text, lang) {
                    let parts: Vec<&str> = t.split('\n').collect();
                    for (pi, part) in parts.iter().enumerate() {
                        if pi > 0 {
                            lines.push((std::mem::take(&mut line), len));
                            len = 0;
                        }
                        let mut rest: Vec<char> = part.chars().collect();
                        while !rest.is_empty() {
                            let room = inner - len;
                            if u16len(&rest) as isize <= room {
                                line.push((cs(&rest), s));
                                len += u16len(&rest) as isize;
                                rest.clear();
                            } else {
                                // (no room left: an empty piece, the rest goes on the next line; a block narrower than
                                // the ↪ mark takes a character a line, so it always moves on)
                                let cut = if room <= 0 { if inner <= 2 { 1 } else { 0 } } else { fit(&rest, room as usize) };
                                line.push((cs(&rest[..cut]), s));
                                len += u16len(&rest[..cut]) as isize;
                                lines.push((std::mem::take(&mut line), len));
                                line.push(("↪ ".into(), "cm"));
                                len = 2;
                                rest.drain(..cut);
                            }
                        }
                    }
                }
                lines.push((line, len));
                if !lang.is_empty() {
                    out.push(format!("{indent}{}{lang}{RESET}", fg(DIM)));
                }
                for (parts, l) in lines {
                    let body: String = parts.iter().map(|(t, s)| format!("{}{t}", fg(if s.is_empty() { TEXT } else { super::highlight::color_of(s).unwrap_or(TEXT) }))).collect();
                    out.push(format!("{indent}{} {body}{} {RESET}", bgc(CODE_BG), " ".repeat((inner - l).max(0) as usize)));
                }
            }
            Block::Table { head, rows, .. } => {
                let cols = head.len();
                let plain = |c: &str| inline(c).iter().map(|s| s.text.clone()).collect::<String>();
                let cell_of = |r: &Vec<String>, k: usize| r.get(k).cloned().unwrap_or_default();
                let widths: Vec<usize> = (0..cols).map(|k| rows.iter().map(|r| plain(&cell_of(r, k)).encode_utf16().count()).fold(plain(&cell_of(head, k)).encode_utf16().count(), usize::max)).collect();
                let room = width.saturating_sub(visible(indent));
                let total = widths.iter().fold(1, |a, w| a + w + 3);
                if total <= room {
                    // a grid
                    let cell = |c: &str, k: usize, base: &str, bold: bool| {
                        let text: String = words_of(c, base).iter().map(|w| if w.space { " ".into() } else { format!("{}{}{}{RESET}", w.style, if bold { "\x1b[1m" } else { "" }, w.text) }).collect();
                        let pad = widths[k].saturating_sub(visible(&text));
                        format!("{text}{}", " ".repeat(pad))
                    };
                    let sep = format!("{} │ {RESET}", fg(DIM));
                    out.push(format!("{indent} {}", head.iter().enumerate().map(|(k, c)| cell(c, k, HEAD[2], true)).collect::<Vec<_>>().join(&sep)));
                    out.push(format!("{indent}{}{}{RESET}", fg(DIM), "─".repeat(room.min(total))));
                    for r in rows {
                        out.push(format!("{indent} {}", (0..cols).map(|k| cell(&cell_of(r, k), k, TEXT, false)).collect::<Vec<_>>().join(&sep)));
                    }
                } else {
                    // too wide: each row as its first cell, then "head: cell" lines under it
                    for r in rows {
                        para(out, &cell_of(r, 0), indent, indent, HEAD[2], width, image);
                        for k in 1..cols {
                            let c = cell_of(r, k);
                            if !c.trim().is_empty() {
                                let h = &head[k];
                                let t = if plain(h).is_empty() { c } else { format!("{h}: {c}") };
                                para(out, &t, &format!("{indent}  "), &format!("{indent}    "), TEXT, width, image);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_segments() {
        let s = inline("a **b** `c` [d](e)");
        let v: Vec<(String, bool, bool, String)> = s.iter().map(|x| (x.text.clone(), x.b, x.code, x.href.clone().unwrap_or_default())).collect();
        assert_eq!(v, vec![("a ".into(), false, false, "".into()), ("b".into(), true, false, "".into()), (" ".into(), false, false, "".into()), ("c".into(), false, true, "".into()), (" ".into(), false, false, "".into()), ("d".into(), false, false, "e".into())]);
        assert_eq!(inline("snake_case_word").len(), 1, "underscores inside a word are not italic");
    }

    const MD: &str = "# Title\n\nSome *text* here\nand more.\n\n- one\n- two\n  - deeper\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n\n```js\nconst x = 1;\n```\n\n> quoted\n\n## Title";

    #[test]
    fn blocks_and_html() {
        let blocks = parse(MD);
        let kinds: Vec<&str> = blocks.iter().map(|b| match b { Block::H { .. } => "h", Block::P { .. } => "p", Block::List { .. } => "list", Block::Table { .. } => "table", Block::Code { .. } => "code", Block::Quote { .. } => "quote", Block::Hr => "hr" }).collect();
        assert_eq!(kinds, ["h", "p", "list", "table", "code", "quote", "h"]);
        if let Block::P { text } = &blocks[1] {
            assert_eq!(text, "Some *text* here and more.");
        }
        if let Block::List { items, .. } = &blocks[2] {
            assert!(matches!(items[1].children[0], Block::List { .. }), "a nested list");
        }
        assert_eq!(outline(&blocks).iter().map(|h| h.2.as_str()).collect::<Vec<_>>(), ["title", "title-1"]);
        let html = to_html(&blocks, &|h| h.to_string());
        assert!(html.contains("<h1 id=\"title\">Title</h1>"));
        assert!(html.contains("<pre data-lang=\"js\"><code><rw>const</rw> x <op>=</op> <nm>1</nm><pn>;</pn></code></pre>"), "the smallest code HTML");
        assert!(html.contains("<td align=\"right\">2</td>"));
        assert!(!to_html(&parse("<script>alert(1)</script>"), &|h| h.to_string()).contains("<script"), "raw HTML is text");
    }

    #[test]
    fn terminal_lines() {
        let (lines, marks) = to_ansi(&parse(MD), 30, None);
        assert!(lines.iter().all(|l| visible(l) <= 30), "no line is wider than the width");
        assert!(lines.iter().any(|l| l.contains("\x1b[38;2;")), "24-bit colours");
        assert_eq!(marks["title"], 0);
        let wide = format!("| a | b |\n|---|---|\n| {} | y |", "x".repeat(60));
        assert!(to_ansi(&parse(&wide), 30, None).0.iter().all(|l| visible(l) <= 30), "a wide table folds");
        let pic = |src: &str, _: &str, _: usize| if src == "a.png" { Some(vec!["[PIC]".to_string()]) } else { None };
        let (l, _) = to_ansi(&parse("Look: ![pic](a.png) there"), 40, Some(&pic));
        let plain: Vec<String> = l.iter().map(|x| strip(x)).collect();
        assert_eq!(plain, ["Look:", "[PIC]", "pic", "there"], "the picture on its own lines, its alt as the caption");
    }

    pub fn strip(s: &str) -> String {
        let mut o = String::new();
        let mut esc = false;
        for c in s.chars() {
            if esc {
                if c.is_ascii_alphabetic() {
                    esc = false;
                }
                continue;
            }
            if c == '\x1b' {
                esc = true;
                continue;
            }
            o.push(c);
        }
        o
    }
}
