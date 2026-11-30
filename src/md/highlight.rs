// Code-block colouring that does not give up when the languages nest: a ```html block whose <script> holds JavaScript whose
// /** jsDoc */ holds {TypeScript types} is coloured all the way down. Region by region: each language finds where its
// inner language starts and ends (a fence, </script>, the end of a comment, the matching brace) and hands that part on.
// The result is a flat list of (text, style) pairs; style "" is plain text. The same tokens become the smallest HTML
// (markdown::to_html) or terminal colours (markdown::to_ansi, the editor).
//
// A port of spider-paint's src/md/highlight.js: same tokens, same styles, same palette (tests/parity.mjs checks it).
//
// styles: rw reserved word · st string · nm number · cm comment · bk bracket · pn punctuation · op operator · ty type ·
// fn call · cl a Capitalized name (class, component) · tg tag · at attribute / property name · av attribute value ·
// jd jsDoc tag (@param) · jn jsDoc name · lt literal (true, null, this) · rx regular expression · es escape · vr variable
// and for markdown source (the editor): hd heading · lk link · ic inline code · mk marker (- > | ```) · bd bold · it italic

pub type Tok = (String, &'static str);

fn push(out: &mut Vec<Tok>, text: &str, style: &'static str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.1 == style {
            last.0.push_str(text);
            return;
        }
    }
    out.push((text.to_string(), style));
}

// ---- char helpers (indices are char indices, like the JavaScript string indices for this text)
type S = [char];
fn sl(s: &S, a: usize, b: usize) -> String {
    let b = b.min(s.len());
    if a >= b {
        return String::new();
    }
    s[a..b].iter().collect()
}
fn at(s: &S, i: usize) -> Option<char> {
    s.get(i).copied()
}
fn starts(s: &S, i: usize, p: &str) -> bool {
    let mut k = i;
    for c in p.chars() {
        if s.get(k) != Some(&c) {
            return false;
        }
        k += 1;
    }
    true
}
fn find(s: &S, from: usize, p: &str) -> Option<usize> {
    let first = p.chars().next()?;
    (from..s.len()).find(|&k| s[k] == first && starts(s, k, p))
}
fn find_ci(s: &S, from: usize, p: &str) -> Option<usize> {
    let p: Vec<char> = p.chars().collect();
    (from..s.len()).find(|&k| k + p.len() <= s.len() && (0..p.len()).all(|j| s[k + j].to_lowercase().eq(p[j].to_lowercase())))
}
fn ws(c: char) -> bool {
    c.is_whitespace()
}
fn run(s: &S, i: usize, f: impl Fn(char) -> bool) -> usize {
    let mut k = i;
    while k < s.len() && f(s[k]) {
        k += 1;
    }
    k
}
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn id_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$' || ('\u{c0}'..='\u{ffff}').contains(&c)
}
fn id_cont(c: char) -> bool {
    id_start(c) || c.is_ascii_digit()
}
fn ident(s: &S, i: usize) -> usize {
    if i < s.len() && id_start(s[i]) {
        run(s, i + 1, id_cont)
    } else {
        i
    }
}

// the end of a bracket that opens at `at` (counts nesting, skips strings)
fn closing(s: &S, from: usize, open: char, close: char) -> usize {
    let mut depth = 0i32;
    let mut i = from;
    while i < s.len() {
        let c = s[i];
        if c == '"' || c == '\'' || c == '`' {
            i += 1;
            while i < s.len() && s[i] != c {
                if s[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
        i += 1;
    }
    s.len().saturating_sub(1)
}

// (?:0[xX][\da-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|(?:\d[\d_]*\.?[\d_]*|\.\d[\d_]*)(?:[eE][+-]?\d+)?)n?
fn number(s: &S, i: usize) -> usize {
    let c = at(s, i);
    let d = at(s, i + 1);
    let radix = |f: fn(char) -> bool| {
        let e = run(s, i + 2, move |c| f(c) || c == '_');
        if e > i + 2 {
            Some(e)
        } else {
            None
        }
    };
    if c == Some('0') {
        let r = match d {
            Some('x') | Some('X') => radix(|c| c.is_ascii_hexdigit()),
            Some('b') | Some('B') => radix(|c| c == '0' || c == '1'),
            Some('o') | Some('O') => radix(|c| ('0'..='7').contains(&c)),
            _ => None,
        };
        if let Some(e) = r {
            return if at(s, e) == Some('n') { e + 1 } else { e };
        }
    }
    let dig = |c: char| c.is_ascii_digit() || c == '_';
    let mut e;
    if c.is_some_and(|c| c.is_ascii_digit()) {
        e = run(s, i + 1, dig);
        if at(s, e) == Some('.') {
            e += 1;
        }
        e = run(s, e, dig);
    } else if c == Some('.') && d.is_some_and(|c| c.is_ascii_digit()) {
        e = run(s, i + 2, dig);
    } else {
        return i;
    }
    if matches!(at(s, e), Some('e') | Some('E')) {
        let mut k = e + 1;
        if matches!(at(s, k), Some('+') | Some('-')) {
            k += 1;
        }
        let k2 = run(s, k, |c| c.is_ascii_digit());
        if k2 > k {
            e = k2;
        }
    }
    if at(s, e) == Some('n') {
        e += 1;
    }
    e
}

// ---- JavaScript (and TypeScript's few extra words)
const JS_RW: &[&str] = &["await", "break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do", "else", "export", "extends", "finally", "for", "from", "function", "if", "import", "in", "instanceof", "let", "new", "of", "return", "static", "super", "switch", "throw", "try", "typeof", "var", "void", "while", "with", "yield", "async", "get", "set", "as", "satisfies", "interface", "type", "enum", "implements", "declare", "namespace", "keyof", "readonly", "abstract", "private", "protected", "public"];
const JS_LT: &[&str] = &["true", "false", "null", "undefined", "this", "NaN", "Infinity", "arguments", "globalThis"];
const JS_OPS: &[&str] = &["=>", "...", "??=", "??", "?.", "**=", "**", "&&=", "&&", "||=", "||", "===", "==", "!==", "!=", ">>>=", ">>>", "<<=", "<<", ">>=", ">>"];
const JS_AFTER_RW: &[&str] = &["return", "typeof", "case", "in", "of", "new", "delete", "void", "throw", "yield", "await", "else", "do"];

fn operator(s: &S, i: usize) -> usize {
    for op in JS_OPS {
        if starts(s, i, op) {
            return i + op.chars().count();
        }
    }
    match at(s, i) {
        Some(c) if "+-*/%&|^<>!=~?:".contains(c) => {
            if at(s, i + 1) == Some('=') {
                i + 2
            } else {
                i + 1
            }
        }
        _ => i,
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Prev {
    Start,
    Op,
    Rw,
    Value,
    Dot,
}

pub fn lex_js(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    let mut prev = Prev::Start; // what came last, to tell a / regex from a division
    while i < src.len() {
        let c = src[i];
        let d = at(src, i + 1);
        if ws(c) {
            let e = run(src, i, ws);
            push(out, &sl(src, i, e), "");
            i = e;
            continue;
        }
        if c == '/' && d == Some('/') {
            let e = find(src, i, "\n").unwrap_or(src.len());
            push(out, &sl(src, i, e), "cm");
            i = e;
            continue;
        }
        if c == '/' && d == Some('*') {
            let e = find(src, i + 2, "*/").map(|e| e + 2).unwrap_or(src.len());
            if at(src, i + 2) == Some('*') && at(src, i + 3) != Some('/') {
                lex_jsdoc(&src[i..e], out);
            } else {
                push(out, &sl(src, i, e), "cm");
            }
            i = e;
            continue;
        }
        if c == '"' || c == '\'' {
            let mut j = i + 1;
            while j < src.len() && src[j] != c && src[j] != '\n' {
                if src[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            push(out, &sl(src, i, j + 1), "st");
            i = j + 1;
            prev = Prev::Value;
            continue;
        }
        if c == '`' {
            i = lex_template(src, i, out);
            prev = Prev::Value;
            continue;
        }
        if c == '/' && matches!(prev, Prev::Start | Prev::Op | Prev::Rw) {
            // a regular expression literal
            let mut j = i + 1;
            let mut cls = false;
            while j < src.len() && src[j] != '\n' {
                if src[j] == '\\' {
                    j += 1;
                } else if src[j] == '[' {
                    cls = true;
                } else if src[j] == ']' {
                    cls = false;
                } else if src[j] == '/' && !cls {
                    break;
                }
                j += 1;
            }
            if at(src, j) == Some('/') {
                let k = run(src, j + 1, |c| c.is_ascii_lowercase());
                push(out, &sl(src, i, k), "rx");
                i = k;
                prev = Prev::Value;
                continue;
            }
        }
        if c.is_ascii_digit() || (c == '.' && d.is_some_and(|d| d.is_ascii_digit())) {
            let e = number(src, i);
            if e > i {
                push(out, &sl(src, i, e), "nm");
                i = e;
                prev = Prev::Value;
                continue;
            }
        }
        let we = ident(src, i);
        if we > i {
            let w = sl(src, i, we);
            let k = run(src, we, ws);
            let call = at(src, k) == Some('(');
            let dot = i >= 1 && src[i - 1] == '.' && !(i >= 2 && src[i - 2] == '.'); // (a property; ...spread is not)
            let key = {
                // word: (not ::) after { or , (looking back at most 40)
                at(src, k) == Some(':') && at(src, k + 1) != Some(':') && {
                    let from = i.saturating_sub(40);
                    let mut b = i;
                    while b > from && ws(src[b - 1]) {
                        b -= 1;
                    }
                    b > from && (src[b - 1] == '{' || src[b - 1] == ',')
                }
            };
            let rw = JS_RW.contains(&w.as_str());
            let style = if rw && !dot {
                "rw"
            } else if JS_LT.contains(&w.as_str()) && !dot {
                "lt"
            } else if call {
                "fn"
            } else if src[i].is_ascii_uppercase() {
                "cl"
            } else if dot || key {
                "at"
            } else {
                ""
            };
            push(out, &w, style);
            i = we;
            prev = if style == "rw" { if JS_AFTER_RW.contains(&w.as_str()) { Prev::Rw } else { Prev::Value } } else { Prev::Value };
            continue;
        }
        if "(){}[]".contains(c) {
            push(out, &c.to_string(), "bk");
            i += 1;
            prev = if ")]}".contains(c) { Prev::Value } else { Prev::Start };
            continue;
        }
        if c == '.' && d == Some('.') && at(src, i + 2) == Some('.') {
            push(out, "...", "op");
            i += 3;
            prev = Prev::Op;
            continue;
        }
        if c == ';' || c == ',' || c == '.' {
            push(out, &c.to_string(), "pn");
            i += 1;
            prev = if c == '.' { Prev::Dot } else { Prev::Start };
            continue;
        }
        let oe = operator(src, i);
        if oe > i {
            push(out, &sl(src, i, oe), "op");
            i = oe;
            prev = Prev::Op;
            continue;
        }
        push(out, &c.to_string(), "");
        i += 1;
    }
}

// `text ${expression} text`: the expressions are JavaScript again
fn lex_template(src: &S, start: usize, out: &mut Vec<Tok>) -> usize {
    let mut i = start + 1;
    let mut from = start;
    while i < src.len() {
        if src[i] == '\\' {
            i += 2;
            continue;
        }
        if src[i] == '`' {
            push(out, &sl(src, from, i + 1), "st");
            return i + 1;
        }
        if src[i] == '$' && at(src, i + 1) == Some('{') {
            push(out, &sl(src, from, i), "st");
            push(out, "${", "bk");
            let end = closing(src, i + 1, '{', '}');
            if i + 2 <= end {
                lex_js(&src[i + 2..end], out);
            }
            push(out, "}", "bk");
            i = end + 1;
            from = i;
            continue;
        }
        i += 1;
    }
    push(out, &sl(src, from, src.len()), "st");
    src.len()
}

// ---- jsDoc: /** … */ with @tags, {types} and the names they describe
const DOC_NAMED: &[&str] = &["param", "arg", "argument", "property", "prop", "typedef", "template", "callback", "name", "member", "var", "event", "function", "func", "method", "class", "constant", "const", "namespace", "module", "exports", "enum"];

pub fn lex_jsdoc(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    while i < src.len() {
        if src[i] == '@' && (i == 0 || ws(src[i - 1]) || src[i - 1] == '*' || src[i - 1] == '{') {
            let e = run(src, i + 1, |c| c.is_ascii_alphabetic());
            if e > i + 1 {
                let name = sl(src, i + 1, e);
                push(out, &sl(src, i, e), "jd");
                i = e;
                // its {type}
                let sp = run(src, i, |c| c == ' ' || c == '\t');
                if at(src, sp) == Some('{') {
                    push(out, &sl(src, i, sp), "cm");
                    i = sp;
                    let end = closing(src, i, '{', '}');
                    push(out, "{", "bk");
                    if i + 1 <= end {
                        lex_type(&src[i + 1..end], out);
                    }
                    push(out, "}", "bk");
                    i = end + 1;
                }
                // the name it names (param, typedef, template T, …): [name=default] too
                if DOC_NAMED.contains(&name.as_str()) {
                    let sp = run(src, i, |c| c == ' ' || c == '\t');
                    if sp > i {
                        let ne = if at(src, sp) == Some('[') {
                            let mut k = sp + 1;
                            while k < src.len() && src[k] != ']' && src[k] != '\n' {
                                k += 1;
                            }
                            if at(src, k) == Some(']') {
                                k + 1
                            } else {
                                run(src, sp, |c| word(c) || c == '$' || c == '.' || c == ',')
                            }
                        } else {
                            run(src, sp, |c| word(c) || c == '$' || c == '.' || c == ',')
                        };
                        if ne > sp {
                            push(out, &sl(src, i, sp), "cm");
                            push(out, &sl(src, sp, ne), "jn");
                            i = ne;
                        }
                    }
                }
                continue;
            }
        }
        if src[i] == '{' && at(src, i + 1) == Some('@') {
            // {@link Name}
            let end = closing(src, i, '{', '}');
            push(out, "{", "bk");
            let inner = &src[(i + 1).min(end)..end];
            match inner.iter().position(|&c| c == ' ') {
                None => push(out, &inner.iter().collect::<String>(), "jd"),
                Some(sp) => {
                    push(out, &sl(inner, 0, sp), "jd");
                    push(out, &sl(inner, sp, inner.len()), "jn");
                }
            }
            push(out, "}", "bk");
            i = end + 1;
            continue;
        }
        if src[i] == '`' {
            let e = find(src, i + 1, "`").map(|e| e + 1).unwrap_or(src.len());
            push(out, &sl(src, i, e), "st");
            i = e;
            continue;
        }
        push(out, &src[i].to_string(), "cm");
        i += 1;
    }
}

// ---- TypeScript types (inside a jsDoc {…}, or after : in TypeScript)
const TYPE_RW: &[&str] = &["extends", "infer", "keyof", "typeof", "in", "is", "readonly", "as", "asserts", "unique", "new", "import"];
const TYPE_PRIM: &[&str] = &["string", "number", "boolean", "object", "any", "unknown", "never", "void", "null", "undefined", "symbol", "bigint", "true", "false", "this", "function", "Function", "Object", "Array", "Promise", "Record", "Partial", "Required", "Readonly", "Pick", "Omit", "Exclude", "Extract", "ReturnType", "Parameters", "NonNullable", "InstanceType", "Awaited", "Map", "Set"];

pub fn lex_type(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        if ws(c) {
            let e = run(src, i, ws);
            push(out, &sl(src, i, e), "");
            i = e;
            continue;
        }
        if c == '"' || c == '\'' || c == '`' {
            let mut j = i + 1;
            while j < src.len() && src[j] != c {
                if src[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            push(out, &sl(src, i, j + 1), "st");
            i = j + 1;
            continue;
        }
        if c.is_ascii_digit() {
            let e = number(src, i);
            if e > i {
                push(out, &sl(src, i, e), "nm");
                i = e;
                continue;
            }
        }
        let we = ident(src, i);
        if we > i {
            let w = sl(src, i, we);
            let mut k = run(src, we, ws);
            if at(src, k) == Some('?') {
                k = run(src, k + 1, ws);
            }
            let rw = TYPE_RW.contains(&w.as_str());
            let key = at(src, k) == Some(':') && !rw; // a property or a parameter name
            let style = if rw {
                "rw"
            } else if key {
                "at"
            } else if TYPE_PRIM.contains(&w.as_str()) || c.is_ascii_uppercase() {
                "ty"
            } else {
                ""
            };
            push(out, &w, style);
            i = we;
            continue;
        }
        if "(){}[]<>".contains(c) {
            push(out, &c.to_string(), "bk");
            i += 1;
            continue;
        }
        let op = if starts(src, i, "=>") {
            2
        } else if starts(src, i, "...") {
            3
        } else if "|&?:=,;.".contains(c) {
            1
        } else {
            0
        };
        if op > 0 {
            push(out, &sl(src, i, i + op), if op == 1 && (c == ',' || c == ';' || c == '.') { "pn" } else { "op" });
            i += op;
            continue;
        }
        push(out, &c.to_string(), "");
        i += 1;
    }
}

// ---- HTML (its <script> is JavaScript, <style> CSS, on…="" attributes JavaScript)
pub fn lex_html(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    while i < src.len() {
        if starts(src, i, "<!--") {
            let e = find(src, i + 4, "-->").map(|e| e + 3).unwrap_or(src.len());
            push(out, &sl(src, i, e), "cm");
            i = e;
            continue;
        }
        if src[i] == '<' {
            let slash = at(src, i + 1) == Some('/');
            let ns = i + 1 + slash as usize;
            if at(src, ns).is_some_and(|c| c.is_ascii_alphabetic()) {
                let ne = run(src, ns + 1, |c| word(c) || c == ':' || c == '.' || c == '-');
                push(out, if slash { "</" } else { "<" }, "pn");
                let tag = sl(src, ns, ne);
                push(out, &tag, if src[ns].is_ascii_uppercase() { "cl" } else { "tg" });
                i = ne;
                let mut attrs = String::new();
                // attributes up to > (a quoted value may hold >)
                while i < src.len() && src[i] != '>' {
                    let e = run(src, i, ws);
                    if e > i {
                        push(out, &sl(src, i, e), "");
                        i = e;
                        continue;
                    }
                    if src[i] == '/' {
                        push(out, "/", "pn");
                        i += 1;
                        continue;
                    }
                    let e = run(src, i, |c| !ws(c) && !"=>/\"'".contains(c));
                    if e > i {
                        let name = sl(src, i, e);
                        push(out, &name, "at");
                        i = e;
                        attrs.push(' ');
                        attrs.push_str(&name.to_lowercase());
                        if at(src, i) == Some('=') {
                            push(out, "=", "op");
                            i += 1;
                            let q = at(src, i);
                            if q == Some('"') || q == Some('\'') {
                                let q = q.unwrap();
                                let e = find(src, i + 1, &q.to_string()).unwrap_or(src.len());
                                let value = &src[i + 1..e.max(i + 1)];
                                push(out, &q.to_string(), "av");
                                if name.len() >= 2 && name[..2].eq_ignore_ascii_case("on") {
                                    lex_js(value, out);
                                } else if name.eq_ignore_ascii_case("style") {
                                    lex_css_body(value, out);
                                } else {
                                    push(out, &value.iter().collect::<String>(), "av");
                                }
                                push(out, &at(src, e).map(|c| c.to_string()).unwrap_or_default(), "av");
                                i = e + 1;
                                attrs.push('=');
                                attrs.push_str(&value.iter().collect::<String>().to_lowercase());
                            } else {
                                let e = run(src, i, |c| !ws(c) && c != '>');
                                push(out, &sl(src, i, e), "av");
                                i = e;
                            }
                        }
                        continue;
                    }
                    push(out, &src[i].to_string(), "");
                    i += 1;
                }
                if at(src, i) == Some('>') {
                    push(out, ">", "pn");
                    i += 1;
                }
                // the inside of <script> / <style>
                let lower = tag.to_lowercase();
                if !slash && (lower == "script" || lower == "style") {
                    let e = find_ci(src, i, &format!("</{lower}")).unwrap_or(src.len());
                    let body = &src[i.min(e)..e];
                    if lower == "style" {
                        lex_css(body, out);
                    } else if attrs.contains("type=application/json") || attrs.contains("type=application/ld+json") || attrs.contains("type=importmap") {
                        lex_json(body, out);
                    } else if attrs.contains("type=text/html") || attrs.contains("type=text/template") || attrs.contains("type=text/x-template") {
                        lex_html(body, out);
                    } else {
                        lex_js(body, out);
                    }
                    i = e;
                }
                continue;
            }
        }
        if src[i] == '&' {
            let s0 = i + 1 + (at(src, i + 1) == Some('#')) as usize;
            let e = run(src, s0, word);
            if e > s0 && at(src, e) == Some(';') {
                push(out, &sl(src, i, e + 1), "es");
                i = e + 1;
                continue;
            }
        }
        push(out, &src[i].to_string(), "");
        i += 1;
    }
}

// ---- CSS
fn lex_css_body(src: &S, out: &mut Vec<Tok>) {
    // declarations: name: value;
    let mut i = 0;
    while i < src.len() {
        if starts(src, i, "/*") {
            let e = find(src, i + 2, "*/").map(|e| e + 2).unwrap_or(src.len());
            push(out, &sl(src, i, e), "cm");
            i = e;
            continue;
        }
        // ([\s]*)(--[\w-]+|-?[a-zA-Z][\w-]*)(\s*)(:)
        let a = run(src, i, ws);
        let name_end = if starts(src, a, "--") {
            let e = run(src, a + 2, |c| word(c) || c == '-');
            if e > a + 2 {
                Some(e)
            } else {
                None
            }
        } else {
            let b = if at(src, a) == Some('-') { a + 1 } else { a };
            if at(src, b).is_some_and(|c| c.is_ascii_alphabetic()) {
                Some(run(src, b + 1, |c| word(c) || c == '-'))
            } else {
                None
            }
        };
        if let Some(ne) = name_end {
            let c = run(src, ne, ws);
            if at(src, c) == Some(':') {
                push(out, &sl(src, i, a), "");
                push(out, &sl(src, a, ne), "at");
                push(out, &sl(src, ne, c), "");
                push(out, ":", "pn");
                i = c + 1;
                let e = (i..src.len()).find(|&k| src[k] == ';' || src[k] == '}').unwrap_or(src.len());
                lex_css_value(&src[i..e], out);
                i = e;
                continue;
            }
        }
        let c = src[i];
        push(out, &c.to_string(), if c == ';' { "pn" } else if c == '}' || c == '{' { "bk" } else { "" });
        i += 1;
    }
}

fn css_word_style(t: &str) -> &'static str {
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
        "av"
    } else {
        ""
    }
}

fn lex_css_value(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        // /* … */
        if starts(src, i, "/*") {
            if let Some(e) = find(src, i + 2, "*/") {
                push(out, &sl(src, i, e + 2), "cm");
                i = e + 2;
                continue;
            }
        }
        // "…" '…'
        if c == '"' || c == '\'' {
            if let Some(e) = find(src, i + 1, &c.to_string()) {
                push(out, &sl(src, i, e + 1), "st");
                i = e + 1;
                continue;
            }
        }
        // #fff
        if c == '#' {
            let e = run(src, i + 1, |c| c.is_ascii_hexdigit());
            let n = e - i - 1;
            if (3..=8).contains(&n) && !at(src, e).is_some_and(word) {
                push(out, &sl(src, i, e), "nm");
                i = e;
                continue;
            }
            // (\b: a longer hex run backs off to a boundary that holds)
            if n > 8 {
                let mut k = i + 9;
                while k > i + 3 && at(src, k).is_some_and(word) {
                    k -= 1;
                }
                if k > i + 3 {
                    push(out, &sl(src, i, k), "nm");
                    i = k;
                    continue;
                }
            }
        }
        // -?\d*\.?\d+(?:%|[a-z]+)?
        {
            let s0 = if c == '-' { i + 1 } else { i };
            let d0 = run(src, s0, |c| c.is_ascii_digit());
            let mut e = None;
            if at(src, d0) == Some('.') && at(src, d0 + 1).is_some_and(|c| c.is_ascii_digit()) {
                e = Some(run(src, d0 + 1, |c| c.is_ascii_digit()));
            } else if d0 > s0 {
                e = Some(d0);
            }
            if let Some(mut e) = e {
                if at(src, e) == Some('%') {
                    e += 1;
                } else {
                    e = run(src, e, |c| c.is_ascii_lowercase());
                }
                push(out, &sl(src, i, e), "nm");
                i = e;
                continue;
            }
        }
        if starts(src, i, "!important") {
            push(out, "!important", "rw");
            i += 10;
            continue;
        }
        // [a-zA-Z-]+(?=\()
        let e = run(src, i, |c| c.is_ascii_alphabetic() || c == '-');
        if e > i && at(src, e) == Some('(') {
            push(out, &sl(src, i, e), "fn");
            i = e;
            continue;
        }
        // (var|calc|min|max|clamp) without a ( after: a word
        if "(),".contains(c) {
            push(out, &c.to_string(), "bk");
            i += 1;
            continue;
        }
        if ws(c) {
            let e = run(src, i, ws);
            push(out, &sl(src, i, e), "");
            i = e;
            continue;
        }
        let e = run(src, i, |c| !ws(c) && !"(),\"'#!".contains(c) && !c.is_ascii_digit());
        if e > i {
            let t = sl(src, i, e);
            push(out, &t, css_word_style(&t));
            i = e;
            continue;
        }
        let t = c.to_string();
        push(out, &t, css_word_style(&t));
        i += 1;
    }
}

pub fn lex_css(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    while i < src.len() {
        if starts(src, i, "/*") {
            let e = find(src, i + 2, "*/").map(|e| e + 2).unwrap_or(src.len());
            push(out, &sl(src, i, e), "cm");
            i = e;
            continue;
        }
        if src[i] == '{' {
            let end = closing(src, i, '{', '}');
            push(out, "{", "bk");
            let body = &src[(i + 1).min(end)..end];
            if body.contains(&'{') {
                lex_css(body, out); // (@media: rules inside)
            } else {
                lex_css_body(body, out);
            }
            push(out, if at(src, end) == Some('}') { "}" } else { "" }, "bk");
            i = end + 1;
            continue;
        }
        // a selector or an @rule, up to {
        let e = find(src, i, "{").unwrap_or(src.len());
        let mut k = i;
        while k < e {
            let c = src[k];
            let wd = |c: char| word(c) || c == '-';
            let (end, style) = if c == '@' && k + 1 < e && wd(src[k + 1]) {
                (run(&src[..e], k + 1, wd), "rw")
            } else if (c == '.' || c == '#') && k + 1 < e && wd(src[k + 1]) {
                (run(&src[..e], k + 1, wd), "cl")
            } else if c == ':' && {
                let b = if at(src, k + 1) == Some(':') { k + 2 } else { k + 1 };
                b < e && wd(src[b])
            } {
                let b = if at(src, k + 1) == Some(':') { k + 2 } else { k + 1 };
                (run(&src[..e], b, wd), "fn")
            } else if c == '[' && (k + 1..e).any(|j| src[j] == ']') {
                ((k + 1..e).find(|&j| src[j] == ']').unwrap() + 1, "at")
            } else if c.is_ascii_alphabetic() {
                (run(&src[..e], k + 1, wd), "tg")
            } else if ws(c) {
                (run(&src[..e], k, ws), "")
            } else {
                (k + 1, if ">+~,*".contains(c) { "op" } else { "" })
            };
            push(out, &sl(src, k, end), style);
            k = end;
        }
        i = e;
    }
}

// ---- JSON
pub fn lex_json(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        if c == '"' {
            let mut j = i + 1;
            while j < src.len() && src[j] != '"' {
                if src[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            if j < src.len() {
                let k = run(src, j + 1, ws);
                if at(src, k) == Some(':') {
                    push(out, &sl(src, i, j + 1), "at");
                    push(out, &sl(src, j + 1, k + 1), "pn");
                    i = k + 1;
                } else {
                    push(out, &sl(src, i, j + 1), "st");
                    i = j + 1;
                }
                continue;
            }
        }
        // -?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?
        {
            let s0 = if c == '-' { i + 1 } else { i };
            let mut e = run(src, s0, |c| c.is_ascii_digit());
            if e > s0 {
                if at(src, e) == Some('.') {
                    let f = run(src, e + 1, |c| c.is_ascii_digit());
                    if f > e + 1 {
                        e = f;
                    }
                }
                if matches!(at(src, e), Some('e') | Some('E')) {
                    let mut k = e + 1;
                    if matches!(at(src, k), Some('+') | Some('-')) {
                        k += 1;
                    }
                    let f = run(src, k, |c| c.is_ascii_digit());
                    if f > k {
                        e = f;
                    }
                }
                push(out, &sl(src, i, e), "nm");
                i = e;
                continue;
            }
        }
        if let Some(w) = ["true", "false", "null"].iter().find(|w| starts(src, i, w)) {
            push(out, w, "lt");
            i += w.len();
            continue;
        }
        if "{}[]".contains(c) {
            push(out, &c.to_string(), "bk");
            i += 1;
            continue;
        }
        if c == ',' || c == ':' {
            push(out, &c.to_string(), "pn");
            i += 1;
            continue;
        }
        if starts(src, i, "//") {
            let e = find(src, i, "\n").unwrap_or(src.len());
            push(out, &sl(src, i, e), "cm");
            i = e;
            continue;
        }
        if starts(src, i, "/*") {
            if let Some(e) = find(src, i + 2, "*/") {
                push(out, &sl(src, i, e + 2), "cm");
                i = e + 2;
                continue;
            }
        }
        if ws(c) {
            let e = run(src, i, ws);
            push(out, &sl(src, i, e), "");
            i = e;
            continue;
        }
        push(out, &c.to_string(), "");
        i += 1;
    }
}

// ---- shell
const SH_RW: &[&str] = &["if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function", "return", "export", "local", "readonly", "declare", "unset", "source", "alias", "break", "continue", "select", "time"];

pub fn lex_shell(src: &S, out: &mut Vec<Tok>) {
    let mut start = 0;
    while start < src.len() {
        let end = find(src, start, "\n").map(|e| e + 1).unwrap_or(src.len());
        let line = &src[start..end];
        let mut first = true;
        let mut i = 0;
        while i < line.len() {
            let c = line[i];
            if c == '#' {
                let e = line.iter().position(|&c| c == '\n').unwrap_or(line.len());
                push(out, &sl(line, i, e), "cm");
                i = e;
                continue;
            }
            if c == '"' {
                let mut j = i + 1;
                while j < line.len() && line[j] != '"' {
                    if line[j] == '\\' {
                        j += 1;
                    }
                    j += 1;
                }
                if j < line.len() {
                    push(out, &sl(line, i, j + 1), "st");
                    i = j + 1;
                    continue;
                }
            }
            if c == '\'' {
                if let Some(j) = (i + 1..line.len()).find(|&j| line[j] == '\'') {
                    push(out, &sl(line, i, j + 1), "st");
                    i = j + 1;
                    continue;
                }
            }
            if c == '$' {
                let e = if at(line, i + 1) == Some('{') {
                    (i + 2..line.len()).find(|&j| line[j] == '}').map(|j| j + 1)
                } else {
                    let e = run(line, i + 1, word);
                    if e > i + 1 {
                        Some(e)
                    } else if at(line, i + 1).is_some_and(|c| "?#@*0123456789".contains(c)) {
                        Some(i + 2)
                    } else {
                        None
                    }
                };
                if let Some(e) = e {
                    push(out, &sl(line, i, e), "vr");
                    i = e;
                    continue;
                }
            }
            if ws(c) && at(line, i + 1) == Some('-') {
                // \s--?[\w-]+ (so " --" alone is a flag too)
                let e = run(line, i + 2, |c| word(c) || c == '-');
                if e > i + 2 {
                    push(out, &sl(line, i, e), "at");
                    i = e;
                    continue;
                }
            }
            if "|&;<>".contains(c) {
                let e = run(line, i, |c| "|&;<>".contains(c));
                first = true;
                push(out, &sl(line, i, e), "op");
                i = e;
                continue;
            }
            if c.is_ascii_digit() {
                let e = run(line, i, |c| c.is_ascii_digit());
                if !at(line, e).is_some_and(word) {
                    push(out, &sl(line, i, e), "nm");
                    i = e;
                    continue;
                }
            }
            let e = run(line, i, |c| word(c) || "./~@:+-".contains(c));
            if e > i {
                let w = sl(line, i, e);
                let rw = SH_RW.contains(&w.as_str());
                let style = if rw {
                    "rw"
                } else if first && !w.contains('=') {
                    "fn"
                } else if {
                    let k = run(line, i, |c| c.is_ascii_uppercase() || c == '_');
                    k > i && at(line, k) == Some('=')
                } {
                    "vr"
                } else {
                    ""
                };
                push(out, &w, style);
                first = rw && w != "in";
                i = e;
                continue;
            }
            if ws(c) {
                let e = run(line, i, ws);
                push(out, &sl(line, i, e), "");
                i = e;
                continue;
            }
            push(out, &c.to_string(), "");
            i += 1;
        }
        start = end;
    }
}

// ---- any C-like language (Rust, C, Go, WAT…): words, strings, numbers, comments
fn words(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "rust" => "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while macro_rules",
        "c" => "auto break case char const continue default do double else enum extern float for goto if inline int long register return short signed sizeof static struct switch typedef union unsigned void volatile while bool true false NULL include define",
        "go" => "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
        "python" => "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield",
        "wat" => "module func param result local global memory table export import type call call_indirect if then else end block loop br br_if br_table return drop select get set tee i32 i64 f32 f64 const load store",
        _ => return None,
    })
}

pub fn lex_generic(src: &S, lang: &str, out: &mut Vec<Tok>) {
    let rw: Vec<&str> = words(lang).unwrap_or("").split(' ').collect();
    let hash = lang == "python" || lang == "toml" || lang == "yaml";
    let mut i = 0;
    let str_end = |i: usize, q: char, single_char: bool| -> Option<usize> {
        let mut j = i + 1;
        let mut n = 0;
        while j < src.len() && src[j] != q && src[j] != '\n' {
            if src[j] == '\\' {
                j += 1;
            }
            j += 1;
            n += 1;
            if single_char && n > 1 {
                return None;
            }
        }
        if at(src, j) == Some(q) && (!single_char || n == 1) {
            Some(j + 1)
        } else {
            None
        }
    };
    while i < src.len() {
        let c = src[i];
        // comments
        let cm = if hash {
            if c == '#' {
                Some(find(src, i, "\n").unwrap_or(src.len()))
            } else {
                None
            }
        } else if starts(src, i, "//") || starts(src, i, ";;") {
            Some(find(src, i, "\n").unwrap_or(src.len()))
        } else if starts(src, i, "/*") {
            find(src, i + 2, "*/").map(|e| e + 2)
        } else {
            None
        };
        if let Some(e) = cm {
            push(out, &sl(src, i, e), "cm");
            i = e;
            continue;
        }
        // strings
        let st = if hash && starts(src, i, "\"\"\"") {
            find(src, i + 3, "\"\"\"").map(|e| e + 3)
        } else if c == '"' {
            str_end(i, '"', false)
        } else if c == '\'' {
            str_end(i, '\'', !hash)
        } else {
            None
        };
        if let Some(e) = st {
            push(out, &sl(src, i, e), "st");
            i = e;
            continue;
        }
        if c.is_ascii_digit() && !(i > 0 && word(src[i - 1])) {
            let e = run(src, i + 1, |c| c.is_ascii_digit() || c == '_' || c == '.');
            let e = run(src, e, word);
            push(out, &sl(src, i, e), "nm");
            i = e;
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' || (!hash && c == '$') {
            let mut e = run(src, i + 1, |c| word(c) || (!hash && c == '$'));
            if !hash && at(src, e) == Some('!') {
                e += 1;
            }
            let w = sl(src, i, e);
            let k = run(src, e, ws);
            let call = at(src, k) == Some('(');
            push(out, &w, if rw.contains(&w.as_str()) { "rw" } else if call { "fn" } else if c.is_ascii_uppercase() { "ty" } else { "" });
            if call {
                push(out, &sl(src, e, k + 1), "");
                i = k + 1;
            } else {
                i = e;
            }
            continue;
        }
        if "(){}[]".contains(c) {
            push(out, &c.to_string(), "bk");
            i += 1;
            continue;
        }
        if ws(c) {
            let e = run(src, i, ws);
            push(out, &sl(src, i, e), "");
            i = e;
            continue;
        }
        push(out, &c.to_string(), if word(c) { "" } else { "op" });
        i += 1;
    }
}

// ---- markdown source (for the editor and -p: the text as written, its code blocks in their own colours)
fn md_inline(src: &S, out: &mut Vec<Tok>) {
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        if c == '\\' && i + 1 < src.len() {
            push(out, &sl(src, i, i + 2), "es");
            i += 2;
            continue;
        }
        if c == '`' {
            let ticks = run(src, i, |c| c == '`') - i;
            let tick_str: String = "`".repeat(ticks);
            if let Some(e) = find(src, i + ticks, &tick_str) {
                push(out, &sl(src, i, e + ticks), "ic");
                i = e + ticks;
                continue;
            }
        }
        if c == '[' || (c == '!' && at(src, i + 1) == Some('[')) {
            let b = if c == '!' { i + 1 } else { i };
            if let Some(cb) = (b + 1..src.len()).find(|&k| src[k] == ']') {
                if at(src, cb + 1) == Some('(') {
                    if let Some(pe) = (cb + 2..src.len()).find(|&k| src[k] == ')') {
                        push(out, &sl(src, i, b + 1), "mk");
                        md_inline(&src[b + 1..cb], out);
                        push(out, "](", "mk");
                        push(out, &sl(src, cb + 2, pe), "cm");
                        push(out, ")", "mk");
                        i = pe + 1;
                        continue;
                    }
                }
            }
        }
        if (c == '*' || c == '_') && at(src, i + 1) == Some(c) {
            let m: String = [c, c].iter().collect();
            if let Some(e) = find(src, i + 2, &m) {
                if e > i + 2 {
                    push(out, &sl(src, i, e + 2), "bd");
                    i = e + 2;
                    continue;
                }
            }
        }
        if (c == '*' || (c == '_' && !(i > 0 && word(src[i - 1])))) && at(src, i + 1).is_some_and(|d| !ws(d) && d != c) {
            if let Some(e) = (i + 2..src.len()).find(|&k| src[k] == c && !ws(src[k - 1]) && (c == '*' || !at(src, k + 1).is_some_and(word))) {
                push(out, &sl(src, i, e + 1), "it");
                i = e + 1;
                continue;
            }
        }
        push(out, &c.to_string(), "");
        i += 1;
    }
}

pub fn lex_markdown(src: &S, out: &mut Vec<Tok>) {
    let mut start = 0;
    let mut fence: Option<(char, usize, String, usize)> = None; // (char, length, lang, body start)
    while start < src.len() {
        let nl = find(src, start, "\n");
        let end = nl.unwrap_or(src.len());
        let line = &src[start..end];
        let ind = run(line, 0, ws);
        let fc = at(line, ind).filter(|&c| c == '`' || c == '~');
        let flen = fc.map(|c| run(line, ind, |x| x == c) - ind).unwrap_or(0);
        if let Some((ch, len, lang, body)) = fence.clone() {
            if !(fc == Some(ch) && flen >= len && line[ind + flen..].iter().all(|&c| ws(c))) {
                start = end + 1; // (a line of the code: coloured with the rest of the block at its end)
                continue;
            }
            lex_block(&src[body.min(start)..start], &lang, out);
            push(out, &line.iter().collect::<String>(), "mk");
            fence = None;
        } else if flen >= 3 {
            let after = run(line, ind + flen, |c| c == ' ' || c == '\t');
            let le = run(line, after, |c| !ws(c) && c != '`');
            push(out, &sl(line, 0, ind + flen), "mk");
            push(out, &sl(line, ind + flen, le), "jd");
            push(out, &sl(line, le, line.len()), "mk");
            fence = Some((fc.unwrap(), flen, sl(line, after, le), (end + 1).min(src.len())));
        } else if at(line, 0) == Some('#') && {
            let h = run(line, 0, |c| c == '#');
            h <= 6 && (h == line.len() || ws(line[h]))
        } {
            push(out, &line.iter().collect::<String>(), "hd");
        } else if at(line, ind) == Some('>') {
            let q = run(line, ind, |c| c == '>' || c == ' ');
            push(out, &sl(line, 0, q), "mk");
            md_inline(&line[q..], out);
        } else if {
            let m = at(line, ind);
            (m.is_some_and(|c| "-*+".contains(c)) && at(line, ind + 1).is_some_and(ws)) || {
                let d = run(line, ind, |c| c.is_ascii_digit());
                d > ind && at(line, d).is_some_and(|c| c == '.' || c == ')') && at(line, d + 1).is_some_and(ws)
            }
        } {
            let m = run(line, ind, |c| !ws(c));
            push(out, &sl(line, 0, ind), "");
            push(out, &sl(line, ind, m), "mk");
            md_inline(&line[m..], out);
        } else if line.iter().filter(|&&c| !ws(c)).all(|&c| "-*_".contains(c)) && line.iter().filter(|&&c| !ws(c)).count() >= 3 {
            push(out, &line.iter().collect::<String>(), "mk");
        } else if at(line, ind) == Some('|') {
            let mut k = 0;
            while k < line.len() {
                let e = (k..line.len()).find(|&j| line[j] == '|' && !(j > 0 && line[j - 1] == '\\')).unwrap_or(line.len());
                let cell = &line[k..e];
                if cell.iter().all(|&c| ws(c) || c == '-' || c == ':') && !cell.is_empty() {
                    push(out, &cell.iter().collect::<String>(), "mk");
                } else {
                    md_inline(cell, out);
                }
                if e < line.len() {
                    push(out, "|", "mk");
                }
                k = e + 1;
            }
        } else {
            md_inline(line, out);
        }
        if nl.is_some() {
            push(out, "\n", "");
        }
        start = end + 1;
    }
    if let Some((_, _, lang, body)) = fence {
        if body < src.len() {
            lex_block(&src[body..], &lang, out);
        }
    }
}

fn lex_block(src: &S, lang: &str, out: &mut Vec<Tok>) {
    for t in highlight_chars(src, lang) {
        push(out, &t.0, t.1);
    }
}

fn alias(lang: &str) -> &'static str {
    let l = lang.to_lowercase();
    let l = l.split(|c: char| c.is_whitespace() || c == '{').next().unwrap_or("");
    match l {
        "js" | "javascript" | "mjs" | "cjs" | "jsx" | "ts" | "typescript" | "tsx" => "js",
        "jsdoc" => "jsdoc",
        "html" | "htm" | "xml" | "svg" | "vue" => "html",
        "css" => "css",
        "json" | "jsonc" | "3draft" => "json",
        "sh" | "bash" | "zsh" | "shell" | "console" => "shell",
        "rust" | "rs" => "rust",
        "c" | "cpp" | "h" => "c",
        "go" => "go",
        "py" | "python" => "python",
        "wat" | "wasm" | "hexaw" => "wat",
        "type" | "ts_type" => "type",
        "md" | "markdown" | "rush" => "markdown",
        _ => "",
    }
}

fn highlight_chars(src: &S, lang: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    match alias(lang) {
        "js" => lex_js(src, &mut out),
        "jsdoc" => lex_jsdoc(src, &mut out),
        "type" => lex_type(src, &mut out),
        "html" => lex_html(src, &mut out),
        "css" => lex_css(src, &mut out),
        "json" => lex_json(src, &mut out),
        "shell" => lex_shell(src, &mut out),
        "markdown" => lex_markdown(src, &mut out),
        l if words(l).is_some() => lex_generic(src, l, &mut out),
        _ => push(&mut out, &src.iter().collect::<String>(), ""),
    }
    out
}

/// Tokens of `src` in the language `lang` (a fence's word: js, html, css, json, sh, rust, md…; unknown: plain).
pub fn highlight(src: &str, lang: &str) -> Vec<Tok> {
    let chars: Vec<char> = src.chars().collect();
    highlight_chars(&chars, lang)
}

/// The language of a file by its extension (for the editor and -p); markdown when unknown.
pub fn lang_of_path(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" => "js",
        "html" | "htm" | "svg" | "xml" => "html",
        "css" => "css",
        "json" | "3draft" => "json",
        "sh" | "bash" | "zsh" => "sh",
        "rs" => "rust",
        "c" | "h" | "cpp" => "c",
        "go" => "go",
        "py" => "python",
        "wat" | "hexaw" => "wat",
        _ => "md",
    }
}

// ---- the colours (one palette for the page and the terminal; on a dark ground)
pub const PALETTE: &[(&str, &str)] = &[
    ("rw", "#acd641"), // reserved words
    ("st", "#2fd57f"), // strings
    ("nm", "#e8a55a"), // numbers
    ("cm", "#768d76"), // comments
    ("bk", "#fb8600"), // brackets
    ("pn", "#8f8f86"), // punctuation
    ("op", "#c98f7f"), // operators
    ("ty", "#b48ce8"), // types
    ("fn", "#e8d47f"), // calls
    ("cl", "#7fc7e8"), // Capitalized names
    ("tg", "#618be3"), // tags
    ("at", "#d9a7c7"), // attributes, properties
    ("av", "#2fd57f"), // attribute values
    ("jd", "#c58af0"), // jsDoc @tags
    ("jn", "#7fe0d0"), // jsDoc names
    ("lt", "#ff8f8f"), // literals
    ("rx", "#f0a0d0"), // regular expressions
    ("es", "#e8a55a"), // escapes, entities
    ("vr", "#7fc7e8"), // variables
];
// markdown source only (not in the HTML stylesheet: rendered markdown has real headings, links, code)
pub const MD_PALETTE: &[(&str, &str)] = &[
    ("hd", "#f0c27a"), // headings
    ("lk", "#7fb7ff"), // links
    ("ic", "#9fd4ff"), // inline code
    ("mk", "#8a8e86"), // markers: - > | ```
    ("bd", "#f0e6d2"), // **bold**
    ("it", "#d9cbb0"), // *italic*
];

pub fn color_of(style: &str) -> Option<&'static str> {
    PALETTE.iter().chain(MD_PALETTE.iter()).find(|(k, _)| *k == style).map(|(_, c)| *c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(t: &[Tok], text: &str, style: &str) -> bool {
        t.iter().any(|(x, s)| *s == style && x.contains(text))
    }

    #[test]
    fn nested_languages() {
        let hard = highlight("<div onclick=\"go(1)\"><script type=\"module\">\n/**\n * @template T - Payload Type\n * @param {Extract<AM, { type: T }>} action - the action\n * @typedef {{ [K in AM['type']]: K }} Keys\n * @return {[ST, Quack<AM>]}\n */\nconst reducer = (st, action) => ({ ...st, n: `x${st.n + 1}` });\n</script><style>.a { color: #fff; }</style></div>", "html");
        assert!(has(&hard, "div", "tg") && has(&hard, "onclick", "at"));
        assert!(has(&hard, "go", "fn"), "the on… attribute is JavaScript");
        assert!(has(&hard, "@template", "jd") && has(&hard, "@param", "jd"));
        assert!(has(&hard, "T", "jn") && has(&hard, "action", "jn") && has(&hard, "Keys", "jn"));
        assert!(has(&hard, "Extract", "ty") && has(&hard, "AM", "ty") && has(&hard, "in", "rw"));
        assert!(has(&hard, "'type'", "st"));
        assert!(has(&hard, "const", "rw") && has(&hard, "...", "op") && has(&hard, "${", "bk"));
        assert!(has(&hard, "color", "at") && has(&hard, "#fff", "nm"), "the <style> is CSS");
        assert!(!has(&hard, "<script", "cm"));
    }

    #[test]
    fn js_details() {
        let js = highlight("if (/^a+$/.test(x)) return a / b; // done\nconst o = { key: 1, f() {} };", "js");
        assert!(has(&js, "/^a+$/", "rx"));
        assert!(!has(&js, "/ b", "rx"), "a division is not a regex");
        assert!(has(&js, "// done", "cm") && has(&js, "key", "at"));
        assert!(has(&highlight("{\"a\": [1, true, null]}", "json"), "\"a\"", "at"));
        assert!(has(&highlight("npm run term -- globe # go", "sh"), "npm", "fn"));
        assert!(has(&highlight("fn main() { let x = 1; }", "rust"), "fn", "rw"));
        assert_eq!(highlight("plain", "nolang"), vec![("plain".to_string(), "")]);
    }

    #[test]
    fn markdown_source() {
        let t = highlight("# Title\n\nSome `code` and **bold**.\n\n```js\nconst x = 1;\n```\n- item [link](url)\n", "md");
        assert!(has(&t, "# Title", "hd") && has(&t, "`code`", "ic") && has(&t, "**bold**", "bd"));
        assert!(has(&t, "const", "rw") && has(&t, "js", "jd") && has(&t, "url", "cm"));
        let text: String = t.iter().map(|(x, _)| x.as_str()).collect();
        assert_eq!(text, "# Title\n\nSome `code` and **bold**.\n\n```js\nconst x = 1;\n```\n- item [link](url)\n", "the text stays the text");
    }
}
