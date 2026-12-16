//! The little JSON and base64 Hawk needs, without extra dependencies.

pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// a number as JSON: finite, with at most `decimals` decimals and no trailing zeros
pub fn number(v: f64, decimals: i32) -> String {
    if !v.is_finite() { return "0".into(); }
    let f = 10f64.powi(decimals);
    let r = (v * f).round() / f;
    let s = format!("{:.*}", decimals as usize, r);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// builds `{"a":1,"b":"x"}` from (key, raw JSON value) pairs, in order
pub struct Obj(Vec<(String, String)>);
impl Obj {
    pub fn new() -> Self { Obj(Vec::new()) }
    pub fn raw(&mut self, k: &str, v: String) -> &mut Self { self.0.push((k.into(), v)); self }
    pub fn str(&mut self, k: &str, v: &str) -> &mut Self { self.raw(k, string(v)) }
    pub fn bool(&mut self, k: &str, v: bool) -> &mut Self { self.raw(k, v.to_string()) }
    pub fn num(&mut self, k: &str, v: f64, d: i32) -> &mut Self { self.raw(k, number(v, d)) }
    pub fn int(&mut self, k: &str, v: i64) -> &mut Self { self.raw(k, v.to_string()) }
    pub fn build(&self) -> String {
        let body: Vec<String> = self.0.iter().map(|(k, v)| format!("{}:{}", string(k), v)).collect();
        format!("{{{}}}", body.join(","))
    }
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// the reverse (a data URL's part after "base64,"); None = not base64
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => return None } as u32)
    };
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() == 1 { return None; }
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() { n |= val(*c)? << (18 - 6 * i); }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 { out.push((n >> 8) as u8); }
        if chunk.len() > 3 { out.push(n as u8); }
    }
    Some(out)
}

/// Windows FILETIME-style ticks (100 ns since 1601) -> Unix milliseconds
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn ticks_to_unix_ms(ticks: i64) -> i64 { (ticks - 116_444_736_000_000_000) / 10_000 }
