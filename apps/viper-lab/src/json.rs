//! The lab's files: a JSON value written with sorted keys, so that the same
//! content is the same bytes, and read back.

use std::collections::BTreeMap;
use std::fmt::Write;

use anyhow::{Result, bail};

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    /// Written with three decimals.
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl From<u64> for Json {
    fn from(n: u64) -> Json {
        Json::Int(n as i64)
    }
}

impl From<u32> for Json {
    fn from(n: u32) -> Json {
        Json::Int(n.into())
    }
}

impl From<f64> for Json {
    fn from(n: f64) -> Json {
        Json::Num(n)
    }
}

impl From<&str> for Json {
    fn from(s: &str) -> Json {
        Json::Str(s.to_owned())
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(value: Option<T>) -> Json {
        value.map_or(Json::Null, Into::into)
    }
}

impl Json {
    pub fn obj<K: Into<String>>(fields: impl IntoIterator<Item = (K, Json)>) -> Json {
        Json::Obj(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    /// The field `key` of an object; `Null` for anything else.
    pub fn get(&self, key: &str) -> &Json {
        match self {
            Json::Obj(fields) => fields.get(key).unwrap_or(&Json::Null),
            _ => &Json::Null,
        }
    }

    /// The field at the end of `path`, its keys separated by `/`.
    pub fn at(&self, path: &str) -> &Json {
        path.split('/').fold(self, |value, key| value.get(key))
    }

    pub fn num(&self) -> Option<f64> {
        match *self {
            Json::Int(n) => Some(n as f64),
            Json::Num(n) => Some(n),
            _ => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        *self == Json::Null
    }

    /// The fields of an object, by key; none for anything else.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &Json)> {
        let fields = match self {
            Json::Obj(fields) => Some(fields),
            _ => None,
        };
        fields.into_iter().flatten().map(|(k, v)| (k.as_str(), v))
    }

    /// The text of the value: a container of containers over several lines,
    /// one of plain values on one.
    pub fn write(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out, 0);
        out.push('\n');
        out
    }

    fn nested(&self) -> bool {
        let container = |v: &Json| matches!(v, Json::Arr(_) | Json::Obj(_));
        match self {
            Json::Arr(items) => items.iter().any(container),
            Json::Obj(fields) => fields.values().any(container),
            _ => false,
        }
    }

    fn write_to(&self, out: &mut String, depth: usize) {
        let (open, close, len) = match self {
            Json::Null => return out.push_str("null"),
            Json::Bool(b) => return out.push_str(if *b { "true" } else { "false" }),
            Json::Int(n) => return write!(out, "{n}").unwrap(),
            Json::Num(n) => return write!(out, "{n:.3}").unwrap(),
            Json::Str(s) => return write_str(out, s),
            Json::Arr(items) => ('[', ']', items.len()),
            Json::Obj(fields) => ('{', '}', fields.len()),
        };
        let nested = self.nested();
        let gap = |out: &mut String, depth: usize| {
            if nested {
                out.push('\n');
                out.push_str(&" ".repeat(depth));
            }
        };
        out.push(open);
        let item = |out: &mut String, n: usize, key: Option<&str>, value: &Json| {
            gap(out, depth + 1);
            if let Some(key) = key {
                write_str(out, key);
                out.push_str(": ");
            }
            value.write_to(out, depth + 1);
            if n + 1 < len {
                out.push_str(if nested { "," } else { ", " });
            }
        };
        match self {
            Json::Arr(items) => items
                .iter()
                .enumerate()
                .for_each(|(n, v)| item(out, n, None, v)),
            Json::Obj(fields) => {
                fields
                    .iter()
                    .enumerate()
                    .for_each(|(n, (k, v))| item(out, n, Some(k), v));
            }
            _ => unreachable!(),
        }
        if len > 0 {
            gap(out, depth);
        }
        out.push(close);
    }

    pub fn parse(text: &str) -> Result<Json> {
        let mut reader = Reader {
            bytes: text.as_bytes(),
            at: 0,
        };
        let value = reader.value()?;
        reader.space();
        if reader.at != reader.bytes.len() {
            bail!("JSON: text after the value at byte {}", reader.at);
        }
        Ok(value)
    }
}

fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        self.space();
        let found = self.bytes.get(self.at) == Some(&byte);
        self.at += usize::from(found);
        found
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json> {
        if !self.bytes[self.at..].starts_with(word.as_bytes()) {
            bail!("JSON: unexpected text at byte {}", self.at);
        }
        self.at += word.len();
        Ok(value)
    }

    fn value(&mut self) -> Result<Json> {
        self.space();
        match self.bytes.get(self.at) {
            Some(b'n') => self.word("null", Json::Null),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b'[') => {
                self.at += 1;
                let mut items = Vec::new();
                while !self.take(b']') {
                    if !items.is_empty() && !self.take(b',') {
                        bail!("JSON: expected a comma at byte {}", self.at);
                    }
                    items.push(self.value()?);
                }
                Ok(Json::Arr(items))
            }
            Some(b'{') => {
                self.at += 1;
                let mut fields = BTreeMap::new();
                while !self.take(b'}') {
                    if !fields.is_empty() && !self.take(b',') {
                        bail!("JSON: expected a comma at byte {}", self.at);
                    }
                    self.space();
                    let key = self.string()?;
                    if !self.take(b':') {
                        bail!("JSON: expected a colon at byte {}", self.at);
                    }
                    fields.insert(key, self.value()?);
                }
                Ok(Json::Obj(fields))
            }
            Some(_) => self.number(),
            None => bail!("JSON: the text ends inside a value"),
        }
    }

    fn number(&mut self) -> Result<Json> {
        let start = self.at;
        let part = |b: &u8| matches!(b, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E');
        while self.bytes.get(self.at).is_some_and(part) {
            self.at += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at])?;
        if let Ok(n) = text.parse() {
            return Ok(Json::Int(n));
        }
        match text.parse() {
            Ok(n) => Ok(Json::Num(n)),
            Err(_) => bail!("JSON: no value at byte {start}"),
        }
    }

    fn string(&mut self) -> Result<String> {
        if self.bytes.get(self.at) != Some(&b'"') {
            bail!("JSON: expected a string at byte {}", self.at);
        }
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let Some(&byte) = self.bytes.get(self.at) else {
                bail!("JSON: the text ends inside a string");
            };
            self.at += 1;
            match byte {
                b'"' => return Ok(String::from_utf8(out)?),
                b'\\' => {
                    let escape = self.bytes.get(self.at).copied().unwrap_or(0);
                    self.at += 1;
                    match escape {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let hex = self.bytes.get(self.at..self.at + 4).unwrap_or_default();
                            let code = u32::from_str_radix(std::str::from_utf8(hex)?, 16)?;
                            self.at += 4;
                            let c = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
                            out.extend(c.encode_utf8(&mut [0; 4]).bytes());
                        }
                        other => out.push(other),
                    }
                }
                byte => out.push(byte),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_reads_back_as_it_was_written() {
        let value = Json::obj([
            (
                "b",
                Json::Arr(vec![
                    Json::Int(-3),
                    Json::Num(1.5),
                    Json::Null,
                    Json::Bool(true),
                ]),
            ),
            (
                "a",
                Json::obj([
                    ("text", Json::from("tab\t \"quoted\" \\ é\n")),
                    ("n", Json::Int(7)),
                ]),
            ),
            ("empty", Json::obj::<String>([])),
        ]);
        let text = value.write();
        assert_eq!(Json::parse(&text).unwrap(), value);
        assert_eq!(Json::parse(&text).unwrap().write(), text);
    }

    #[test]
    fn keys_are_sorted_and_plain_containers_stay_on_one_line() {
        let inner = Json::obj([("b", Json::Int(1)), ("a", Json::Int(2))]);
        let value = Json::obj([("z", inner), ("y", Json::Num(0.25))]);
        assert_eq!(
            value.write(),
            "{\n \"y\": 0.250,\n \"z\": {\"a\": 2, \"b\": 1}\n}\n"
        );
    }

    #[test]
    fn a_path_leads_through_objects() {
        let value = Json::parse(r#"{"a": {"b": {"c": 4}}}"#).unwrap();
        assert_eq!(value.at("a/b/c").num(), Some(4.0));
        assert!(value.at("a/x/c").is_null());
    }

    #[test]
    fn broken_text_is_refused() {
        for text in ["", "{", "[1 2]", "{\"a\" 1}", "nul", "1 2", "\"open"] {
            assert!(Json::parse(text).is_err(), "{text:?}");
        }
    }
}
