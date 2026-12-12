//! The JSON the laboratory reads: experiment specs. The workspace has no serde; the
//! writing side stays with `text::json`.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(fields) => fields.get(key),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        let n = self.as_f64()?;
        (n >= 0.0 && n.fract() == 0.0 && n < 2f64.powi(53)).then_some(n as u64)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Json]> {
        match self {
            Json::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Json::Obj(fields) => Some(fields),
            _ => None,
        }
    }

    /// The value as JSON text, keys sorted.
    pub fn write(&self) -> String {
        match self {
            Json::Null => "null".to_owned(),
            Json::Bool(b) => b.to_string(),
            Json::Num(n) => number(*n),
            Json::Str(s) => crate::text::json(s),
            Json::List(items) => crate::text::json_list(items.iter().map(Json::write)),
            Json::Obj(fields) => {
                let pairs: Vec<(&str, String)> = fields
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.write()))
                    .collect();
                crate::text::json_object(&pairs)
            }
        }
    }

    /// The value as a short label: a string as it is, anything else as JSON.
    pub fn label(&self) -> String {
        self.as_str().map_or_else(|| self.write(), str::to_owned)
    }
}

/// A JSON number: an integer without a fraction, `null` where it is no finite number.
pub fn number(n: f64) -> String {
    if !n.is_finite() {
        return "null".to_owned();
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    format!("{n}")
}

pub fn parse(text: &str) -> Result<Json, String> {
    let mut reader = Reader {
        bytes: text.as_bytes(),
        at: 0,
    };
    let value = reader.value()?;
    reader.blank();
    if reader.at != reader.bytes.len() {
        return Err(reader.error("text after the value"));
    }
    Ok(value)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn error(&self, what: &str) -> String {
        let line = 1 + self.bytes[..self.at.min(self.bytes.len())]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        format!("line {line}: {what}")
    }

    fn blank(&mut self) {
        while self.at < self.bytes.len() && self.bytes[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.blank();
        self.bytes.get(self.at).copied()
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        if self.peek() != Some(byte) {
            return Err(self.error(&format!("`{}` expected", byte as char)));
        }
        self.at += 1;
        Ok(())
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json, String> {
        if !self.bytes[self.at..].starts_with(word.as_bytes()) {
            return Err(self.error("no JSON value"));
        }
        self.at += word.len();
        Ok(value)
    }

    fn value(&mut self) -> Result<Json, String> {
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.list(),
            Some(b'"') => self.string().map(Json::Str),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(self.error("no JSON value")),
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.expect(b'{')?;
        let mut fields = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Obj(fields));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(self.error("a key expected"));
            }
            let key = self.string()?;
            self.expect(b':')?;
            let value = self.value()?;
            if fields.insert(key.clone(), value).is_some() {
                return Err(self.error(&format!("`{key}` given twice")));
            }
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Obj(fields));
                }
                _ => return Err(self.error("`,` or `}` expected")),
            }
        }
    }

    fn list(&mut self) -> Result<Json, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::List(items));
        }
        loop {
            items.push(self.value()?);
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::List(items));
                }
                _ => return Err(self.error("`,` or `]` expected")),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let Some(&byte) = self.bytes.get(self.at) else {
                return Err(self.error("an unterminated string"));
            };
            self.at += 1;
            match byte {
                b'"' => return Ok(out),
                b'\\' => out.push(self.escape()?),
                _ => {
                    let start = self.at - 1;
                    let len = utf8_len(byte);
                    let end = (start + len).min(self.bytes.len());
                    out.push_str(&String::from_utf8_lossy(&self.bytes[start..end]));
                    self.at = end;
                }
            }
        }
    }

    fn escape(&mut self) -> Result<char, String> {
        let Some(&byte) = self.bytes.get(self.at) else {
            return Err(self.error("an unterminated escape"));
        };
        self.at += 1;
        Ok(match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'n' => '\n',
            b't' => '\t',
            b'r' => '\r',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'u' => {
                let hex = self
                    .bytes
                    .get(self.at..self.at + 4)
                    .and_then(|h| std::str::from_utf8(h).ok())
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .ok_or_else(|| self.error("a bad \\u escape"))?;
                self.at += 4;
                char::from_u32(hex).unwrap_or('\u{fffd}')
            }
            _ => return Err(self.error("an unknown escape")),
        })
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        while self.at < self.bytes.len()
            && matches!(
                self.bytes[self.at],
                b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
            )
        {
            self.at += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or_default();
        text.parse()
            .map(Json::Num)
            .map_err(|_| self.error(&format!("`{text}` is no number")))
    }
}

fn utf8_len(first: u8) -> usize {
    match first {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spec_like_document_is_read() {
        let text = r#" { "name": "L2", "axes": {"op": ["fma", "add"], "chains": [1, 8]},
            "stop": {"noise": 0.005, "timeout_s": 15}, "smoke": null, "on": true,
            "note": "a \"quoted\" word été and été" } "#;
        let doc = parse(text).expect("a document");
        assert_eq!(doc.get("name").and_then(Json::as_str), Some("L2"));
        let chains = doc
            .get("axes")
            .and_then(|a| a.get("chains"))
            .and_then(Json::as_list);
        assert_eq!(chains.map(|c| c.len()), Some(2));
        assert_eq!(
            doc.get("stop")
                .and_then(|s| s.get("noise"))
                .and_then(Json::as_f64),
            Some(0.005)
        );
        assert_eq!(doc.get("smoke"), Some(&Json::Null));
        assert_eq!(doc.get("on").and_then(Json::as_bool), Some(true));
        assert_eq!(
            doc.get("note").and_then(Json::as_str),
            Some("a \"quoted\" word été and été")
        );
    }

    #[test]
    fn what_is_no_json_is_refused_with_its_line() {
        for (text, why) in [
            ("{\"a\": 1,}", "a key expected"),
            ("{\"a\": 1} 2", "text after"),
            ("[1, 2", "`,` or `]`"),
            ("{\"a\": 1, \"a\": 2}", "given twice"),
            ("\n\n{\"a\": tru}", "line 3"),
            ("\"open", "unterminated"),
            ("{\"a\": 1.2.3}", "is no number"),
        ] {
            assert!(parse(text).is_err_and(|e| e.contains(why)), "{text}");
        }
    }

    #[test]
    fn values_go_out_as_they_came_in() {
        let doc = parse(r#"{"b": [1, 2.5, -3], "a": "x", "c": {"d": null, "e": false}}"#)
            .expect("a document");
        assert_eq!(
            doc.write(),
            r#"{"a": "x", "b": [1, 2.5, -3], "c": {"d": null, "e": false}}"#
        );
        assert_eq!(parse(&doc.write()), Ok(doc));
        assert_eq!(number(f64::NAN), "null");
        assert_eq!(Json::Num(1024.0).as_u64(), Some(1024));
        assert_eq!(Json::Num(-1.0).as_u64(), None);
        assert_eq!(Json::Num(1.5).as_u64(), None);
        assert_eq!(Json::Str("fma".into()).label(), "fma");
        assert_eq!(Json::Num(8.0).label(), "8");
    }
}
