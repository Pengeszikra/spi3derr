// A small JSON reader and writer (no dependencies): the 3Draft scene files, the store's entries, the settings.
use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    /// keys in the order they came (a scene file reads the same after a round trip)
    Obj(Vec<(String, Json)>),
}

pub static NULL: Json = Json::Null;

impl Json {
    pub fn get(&self, key: &str) -> &Json {
        match self {
            Json::Obj(kv) => kv.iter().find(|(k, _)| k == key).map(|(_, v)| v).unwrap_or(&NULL),
            _ => &NULL,
        }
    }
    pub fn at(&self, i: usize) -> &Json {
        match self {
            Json::Arr(a) => a.get(i).unwrap_or(&NULL),
            _ => &NULL,
        }
    }
    pub fn arr(&self) -> &[Json] {
        match self {
            Json::Arr(a) => a,
            _ => &[],
        }
    }
    pub fn obj(&self) -> &[(String, Json)] {
        match self {
            Json::Obj(kv) => kv,
            _ => &[],
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }
    pub fn f(&self, d: f64) -> f64 {
        self.num().unwrap_or(d)
    }
    /// [x, y, z] (missing numbers: 0)
    pub fn vec3(&self) -> Option<[f64; 3]> {
        let a = self.arr();
        if a.len() < 3 {
            return None;
        }
        Some([a[0].f(0.0), a[1].f(0.0), a[2].f(0.0)])
    }
    pub fn set(&mut self, key: &str, value: Json) {
        if let Json::Obj(kv) = self {
            if let Some(e) = kv.iter_mut().find(|(k, _)| k == key) {
                e.1 = value;
            } else {
                kv.push((key.to_string(), value));
            }
        }
    }
    pub fn obj_from(pairs: Vec<(&str, Json)>) -> Json {
        Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    pub fn str_of(s: &str) -> Json {
        Json::Str(s.to_string())
    }
    pub fn nums(v: &[f64]) -> Json {
        Json::Arr(v.iter().map(|&n| Json::Num(n)).collect())
    }
}

// ---- reading
pub fn parse(src: &str) -> Result<Json, String> {
    let mut p = Parser { s: src.as_bytes(), i: 0 };
    p.ws();
    let v = p.value(0)?;
    p.ws();
    if p.i < p.s.len() {
        return Err(p.err("text after the value"));
    }
    Ok(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn err(&self, what: &str) -> String {
        let line = self.s[..self.i.min(self.s.len())].iter().filter(|&&c| c == b'\n').count() + 1;
        format!("JSON: {what} (line {line})")
    }
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 512 {
            return Err(self.err("nested too deep"));
        }
        match self.s.get(self.i) {
            None => Err(self.err("unexpected end")),
            Some(b'{') => {
                self.i += 1;
                let mut kv = vec![];
                self.ws();
                if self.eat(b'}') {
                    return Ok(Json::Obj(kv));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return Err(self.err("a key was expected"));
                    }
                    let k = self.string()?;
                    self.ws();
                    if !self.eat(b':') {
                        return Err(self.err("':' was expected"));
                    }
                    self.ws();
                    let v = self.value(depth + 1)?;
                    kv.push((k, v));
                    self.ws();
                    if self.eat(b',') {
                        continue;
                    }
                    if self.eat(b'}') {
                        return Ok(Json::Obj(kv));
                    }
                    return Err(self.err("',' or '}' was expected"));
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut a = vec![];
                self.ws();
                if self.eat(b']') {
                    return Ok(Json::Arr(a));
                }
                loop {
                    self.ws();
                    a.push(self.value(depth + 1)?);
                    self.ws();
                    if self.eat(b',') {
                        continue;
                    }
                    if self.eat(b']') {
                        return Ok(Json::Arr(a));
                    }
                    return Err(self.err("',' or ']' was expected"));
                }
            }
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') if self.s[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(Json::Bool(true))
            }
            Some(b'f') if self.s[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(Json::Bool(false))
            }
            Some(b'n') if self.s[self.i..].starts_with(b"null") => {
                self.i += 4;
                Ok(Json::Null)
            }
            Some(c) if *c == b'-' || c.is_ascii_digit() => {
                let st = self.i;
                self.i += 1;
                while self.i < self.s.len() && matches!(self.s[self.i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-') {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.s[st..self.i]).unwrap_or("");
                t.parse::<f64>().map(Json::Num).map_err(|_| self.err("a bad number"))
            }
            _ => Err(self.err("unexpected character")),
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // "
        let mut out: Vec<u8> = vec![];
        loop {
            let Some(&c) = self.s.get(self.i) else { return Err(self.err("unterminated string")) };
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let Some(&e) = self.s.get(self.i) else { return Err(self.err("unterminated string")) };
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let mut code = self.hex4()?;
                            if (0xd800..0xdc00).contains(&code) && self.s.get(self.i) == Some(&b'\\') && self.s.get(self.i + 1) == Some(&b'u') {
                                self.i += 2;
                                let lo = self.hex4()?;
                                code = 0x10000 + ((code - 0xd800) << 10) + (lo.wrapping_sub(0xdc00) & 0x3ff);
                            }
                            let ch = char::from_u32(code).unwrap_or('\u{fffd}');
                            let mut b = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let h = self.s.get(self.i..self.i + 4).ok_or_else(|| self.err("a bad \\u escape"))?;
        self.i += 4;
        u32::from_str_radix(std::str::from_utf8(h).unwrap_or("x"), 16).map_err(|_| self.err("a bad \\u escape"))
    }
}

// ---- writing
pub fn num(n: f64) -> String {
    if !n.is_finite() {
        return "null".into();
    }
    if n == n.trunc() && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    // the shortest text that reads back to the same number (Rust's Display already is), trimmed of noise below 1e-9
    let r = (n * 1e9).round() / 1e9;
    let v = if r != 0.0 && (r - n).abs() < 1e-12 * n.abs().max(1.0) { r } else { n };
    format!("{v}")
}

pub fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Compact JSON; `pretty`: one line per object key at the top two levels (a scene file stays diffable but small).
pub fn stringify(v: &Json, pretty: bool) -> String {
    let mut out = String::new();
    write_value(v, &mut out, if pretty { 0 } else { usize::MAX }, 0);
    out
}

fn write_value(v: &Json, out: &mut String, indent: usize, depth: usize) {
    let nl = |out: &mut String, d: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(d));
    };
    let open = indent != usize::MAX && depth < 2;
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Num(n) => out.push_str(&num(*n)),
        Json::Str(s) => quote(s, out),
        Json::Arr(a) => {
            out.push('[');
            for (k, x) in a.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                if open && matches!(x, Json::Obj(_)) {
                    nl(out, depth + 1);
                }
                write_value(x, out, indent, depth + 1);
            }
            if open && a.iter().any(|x| matches!(x, Json::Obj(_))) {
                nl(out, depth);
            }
            out.push(']');
        }
        Json::Obj(kv) => {
            out.push('{');
            for (k, (key, x)) in kv.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                if open {
                    nl(out, depth + 1);
                }
                quote(key, out);
                out.push(':');
                write_value(x, out, indent, depth + 1);
            }
            if open && !kv.is_empty() {
                nl(out, depth);
            }
            out.push('}');
        }
    }
}

/// A flat string map (the settings file): { "key": "value" }.
pub fn string_map(v: &Json) -> BTreeMap<String, String> {
    v.obj().iter().filter_map(|(k, x)| x.str().map(|s| (k.clone(), s.to_string()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let src = r#"{"a":[1,2.5,-3e2,true,false,null],"b":{"c":"x\"y\\né"},"d":[]}"#;
        let v = parse(src).unwrap();
        assert_eq!(v.get("a").at(1).num(), Some(2.5));
        assert_eq!(v.get("a").at(2).num(), Some(-300.0));
        assert_eq!(v.get("b").get("c").str(), Some("x\"y\\né"));
        let again = parse(&stringify(&v, true)).unwrap();
        assert_eq!(v, again);
        assert!(parse("{\"a\":}").is_err());
        assert!(parse("[1,2] x").is_err());
    }
    #[test]
    fn numbers() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(-1.9000000000000001), "-1.9");
        assert_eq!(num(0.125), "0.125");
        assert_eq!(num(1e-7), "0.0000001");
    }
}
