//! A small JSON value with a writer that gives the same text as Python `json.dumps`
//! (indent=1 or the default one-line form), and a small reader for cal.json.

use crate::util::py_repr;

/// A JSON value. Object keys keep their order.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

/// Quote a string like Python json (ensure_ascii).
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf).iter() {
                    out.push_str(&format!("\\u{:04x}", unit));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn newline(out: &mut String, level: usize) {
    out.push('\n');
    for _ in 0..level {
        out.push(' ');
    }
}

impl Json {
    /// Value of a key (the last one when a key repeats). None if not an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().rev().find(|kv| kv.0 == key).map(|kv| &kv.1),
            _ => None,
        }
    }

    fn scalar(&self) -> String {
        match self {
            Json::Null => "null".to_string(),
            Json::Bool(true) => "true".to_string(),
            Json::Bool(false) => "false".to_string(),
            Json::Int(i) => i.to_string(),
            Json::Float(f) => py_repr(*f),
            Json::Str(s) => quote(s),
            Json::Arr(_) | Json::Obj(_) => String::new(),
        }
    }

    fn write_pretty(&self, level: usize, out: &mut String) {
        match self {
            Json::Arr(items) if items.is_empty() => out.push_str("[]"),
            Json::Obj(items) if items.is_empty() => out.push_str("{}"),
            Json::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    newline(out, level + 1);
                    item.write_pretty(level + 1, out);
                }
                newline(out, level);
                out.push(']');
            }
            Json::Obj(items) => {
                out.push('{');
                for (i, (key, value)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    newline(out, level + 1);
                    out.push_str(&quote(key));
                    out.push_str(": ");
                    value.write_pretty(level + 1, out);
                }
                newline(out, level);
                out.push('}');
            }
            other => out.push_str(&other.scalar()),
        }
    }

    /// Text like Python `json.dumps(value, indent=1)`.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write_pretty(0, &mut out);
        out
    }

    /// Text like Python `json.dumps(value)`.
    pub fn compact(&self) -> String {
        match self {
            Json::Arr(items) => {
                let parts: Vec<String> = items.iter().map(|v| v.compact()).collect();
                format!("[{}]", parts.join(", "))
            }
            Json::Obj(items) => {
                let parts: Vec<String> = items.iter().map(|(k, v)| format!("{}: {}", quote(k), v.compact())).collect();
                format!("{{{}}}", parts.join(", "))
            }
            other => other.scalar(),
        }
    }

    /// The value as a float, like Python `float(value)`. None when that would fail.
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Json::Int(i) => Some(*i as f64),
            Json::Float(f) => Some(*f),
            Json::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Json::Str(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    }
}

/// Parse JSON text.
pub fn parse(text: &str) -> Result<Json, String> {
    let mut p = Parser { chars: text.chars().collect(), pos: 0 };
    p.skip_ws();
    let v = p.value()?;
    p.skip_ws();
    if p.pos != p.chars.len() {
        return Err(format!("extra data at character {}", p.pos));
    }
    Ok(v)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn fail(&self, what: &str) -> String {
        format!("{} at character {}", what, self.pos)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c == ' ' || c == '\t' || c == '\n' || c == '\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn word(&mut self, word: &str, v: Json) -> Result<Json, String> {
        for w in word.chars() {
            if self.peek() != Some(w) {
                return Err(self.fail("unexpected input"));
            }
            self.pos += 1;
        }
        Ok(v)
    }

    fn value(&mut self) -> Result<Json, String> {
        match self.peek() {
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('"') => Ok(Json::Str(self.string()?)),
            Some('t') => self.word("true", Json::Bool(true)),
            Some('f') => self.word("false", Json::Bool(false)),
            Some('n') => self.word("null", Json::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            _ => Err(self.fail("expected a value")),
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.pos += 1;
            return Ok(Json::Obj(items));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some('"') {
                return Err(self.fail("expected a key"));
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(':') {
                return Err(self.fail("expected ':'"));
            }
            self.pos += 1;
            self.skip_ws();
            let v = self.value()?;
            items.push((key, v));
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some('}') => {
                    self.pos += 1;
                    return Ok(Json::Obj(items));
                }
                _ => return Err(self.fail("expected ',' or '}'")),
            }
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.pos += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some(']') => {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(self.fail("expected ',' or ']'")),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let c = match self.peek() {
                Some(c) => c,
                None => return Err(self.fail("unterminated string")),
            };
            self.pos += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = match self.peek() {
                        Some(e) => e,
                        None => return Err(self.fail("unterminated string")),
                    };
                    self.pos += 1;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let mut code = 0u32;
                            for _ in 0..4 {
                                let d = match self.peek().and_then(|h| h.to_digit(16)) {
                                    Some(d) => d,
                                    None => return Err(self.fail("bad \\u escape")),
                                };
                                code = code * 16 + d;
                                self.pos += 1;
                            }
                            // Surrogate halves are not joined; they become U+FFFD.
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err(self.fail("bad escape")),
                    }
                }
                c => out.push(c),
            }
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == 'e' || c == 'E' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let is_float = text.contains('.') || text.contains('e') || text.contains('E');
        if !is_float {
            if let Ok(i) = text.parse::<i64>() {
                return Ok(Json::Int(i));
            }
        }
        match text.parse::<f64>() {
            Ok(f) => Ok(Json::Float(f)),
            Err(_) => Err(self.fail("bad number")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_matches_python_indent_1() {
        let v = Json::Obj(vec![
            ("files".to_string(), Json::Arr(vec![Json::Obj(vec![
                ("file".to_string(), Json::Str("a.wav".to_string())),
                ("events".to_string(), Json::Arr(vec![])),
                ("x".to_string(), Json::Float(1.0)),
                ("y".to_string(), Json::Null),
            ])])),
        ]);
        let want = "{\n \"files\": [\n  {\n   \"file\": \"a.wav\",\n   \"events\": [],\n   \"x\": 1.0,\n   \"y\": null\n  }\n ]\n}";
        assert_eq!(v.pretty(), want);
    }

    #[test]
    fn compact_and_quote() {
        let v = Json::Obj(vec![
            ("offset_samples".to_string(), Json::Float(2.0)),
            ("spacing_m".to_string(), Json::Float(0.15)),
            ("s".to_string(), Json::Str("a\"b\u{e9}".to_string())),
        ]);
        assert_eq!(v.compact(), "{\"offset_samples\": 2.0, \"spacing_m\": 0.15, \"s\": \"a\\\"b\\u00e9\"}");
    }

    #[test]
    fn parse_round_trip_and_errors() {
        let v = parse(" {\"a\": [1, 2.5, true, null, \"x\\n\"], \"b\": {}} ").unwrap();
        assert_eq!(v.get("a"), Some(&Json::Arr(vec![
            Json::Int(1), Json::Float(2.5), Json::Bool(true), Json::Null, Json::Str("x\n".to_string()),
        ])));
        assert_eq!(v.get("b"), Some(&Json::Obj(vec![])));
        assert!(parse("{\"a\": }").is_err());
        assert!(parse("").is_err());
        assert!(parse("[1, 2").is_err());
        assert_eq!(Json::Str(" 2.5 ".to_string()).as_float(), Some(2.5));
        assert_eq!(Json::Null.as_float(), None);
    }
}
