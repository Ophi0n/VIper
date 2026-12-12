//! What VIper's test-only layers say of an opcode, read from their sources as this build
//! carries them: the lowering (`emit/lower.rs`), the console interpreter
//! (`difftest/console.rs`), the fuzzer's table (`difftest/gen.rs`), the typed IR's
//! semantics (`vir/table.rs`, with the sources each entry cites and what it leaves open),
//! the hardware probes designed (`vir/probes.rs`) and the SMT tests (`vir/smt_tests.rs`).
//! The current lowering and the VIper `55d3c3c` oracle sources are read as text:
//! a name written out, a family recognized by prefix or stem, or a template.

use serde::Serialize;

use super::forms::Form;

pub struct Source {
    pub path: &'static str,
    pub text: &'static str,
}

macro_rules! source {
    ($path:literal) => {
        Source {
            path: $path,
            text: include_str!(concat!("../../../../", $path)),
        }
    };
}

pub const LOWER: Source = source!("crates/larp-shader/src/emit/lower.rs");
pub const CONSOLE: Source = Source {
    path: "55d3c3c:crates/larp-shader/difftest/console.rs",
    text: include_str!("../../data/oracles/difftest/console.rs.txt"),
};
pub const FUZZER: Source = Source {
    path: "55d3c3c:crates/larp-shader/difftest/gen.rs",
    text: include_str!("../../data/oracles/difftest/gen.rs.txt"),
};
pub const TABLE: Source = Source {
    path: "55d3c3c:crates/larp-shader/vir/table.rs",
    text: include_str!("../../../../crates/viper-synth/tests/oracles/table.rs"),
};
pub const PROBES: Source = Source {
    path: "55d3c3c:crates/larp-shader/vir/probes.rs",
    text: include_str!("../../data/oracles/vir/probes.rs.txt"),
};
pub const SMT_TESTS: Source = Source {
    path: "55d3c3c:crates/larp-shader/vir/smt_tests.rs",
    text: include_str!("../../data/oracles/vir/smt_tests.rs.txt"),
};

/// Every source read, for the catalogue's account of what it was made from.
pub const ALL: [&Source; 6] = [&LOWER, &CONSOLE, &FUZZER, &TABLE, &PROBES, &SMT_TESTS];

#[derive(Debug, Clone, Serialize)]
pub struct Mention {
    /// `name`, `family`, `template`.
    pub basis: String,
    pub file: String,
    pub line: usize,
}

impl Source {
    pub fn line_of(&self, at: usize) -> usize {
        1 + self.text[..at].matches('\n').count()
    }

    /// Where `name` is written out as a string.
    pub fn named(&self, name: &str) -> Vec<usize> {
        let quoted = format!("\"{name}\"");
        self.text.match_indices(&quoted).map(|(at, _)| at).collect()
    }

    fn mention(&self, basis: &str, at: usize) -> Mention {
        Mention {
            basis: basis.to_owned(),
            file: self.path.to_owned(),
            line: self.line_of(at),
        }
    }

    /// The first place `name` is written out.
    pub fn name_mention(&self, name: &str) -> Option<Mention> {
        self.named(name).first().map(|&at| self.mention("name", at))
    }

    fn literal(&self, s: &str) -> bool {
        self.text.contains(&format!("\"{s}\""))
    }

    /// A prefix the code matches (`starts_with`, `strip_prefix`) that `name` begins with,
    /// the rest of the name one word on or made of strings the code matches; or the name
    /// but its last part, matched as a stem (`rsplit_once('_')`).
    pub fn family(&self, name: &str) -> Option<Mention> {
        for call in ["starts_with(\"", "strip_prefix(\""] {
            for (at, _) in self.text.match_indices(call) {
                let start = at + call.len();
                let Some(len) = self.text[start..].find('"') else {
                    continue;
                };
                let prefix = &self.text[start..start + len];
                let Some(rest) = name.strip_prefix(prefix).filter(|_| prefix.len() > 2) else {
                    continue;
                };
                let tokens_known = rest
                    .split('_')
                    .filter(|t| !t.is_empty())
                    .all(|t| self.literal(t));
                if rest.is_empty()
                    || !rest.starts_with('_') && !prefix.ends_with('_')
                    || tokens_known
                {
                    return Some(self.mention("family", at));
                }
            }
        }
        let stem = name.rsplit_once('_')?.0;
        let stems = self.text.contains("rsplit_once('_')");
        let at = self.named(stem).first().copied().filter(|_| stems)?;
        Some(self.mention("family", at))
    }

    /// A `format!` template `name` fills, each hole with a string the code holds.
    pub fn template(&self, name: &str) -> Option<Mention> {
        for (at, _) in self.text.match_indices("format!(\"") {
            let start = at + "format!(\"".len();
            let Some(len) = self.text[start..].find('"') else {
                continue;
            };
            if fills(&self.text[start..start + len], name, &|hole| {
                hole.is_empty() || self.literal(hole)
            }) {
                return Some(self.mention("template", at));
            }
        }
        None
    }
}

/// Whether `name` is `template` with its `{holes}` filled by strings `known` accepts.
fn fills(template: &str, name: &str, known: &dyn Fn(&str) -> bool) -> bool {
    let Some(open) = template.find('{') else {
        return template == name;
    };
    let (head, rest) = template.split_at(open);
    let Some(close) = rest.find('}') else {
        return false;
    };
    let tail = &rest[close + 1..];
    let Some(after) = name.strip_prefix(head) else {
        return false;
    };
    (0..=after.len())
        .filter(|&k| after.is_char_boundary(k))
        .any(|k| known(&after[..k]) && fills(tail, &after[k..], known))
}

/// The forms the fuzzer's table generates `name` in (`gen.rs`, `fn inst`): a VOP2 or VOPC
/// operation also as VOP3, when its second source is no VGPR or it takes modifiers.
pub fn fuzzed(name: &str) -> Option<(usize, Vec<Form>)> {
    let call = format!("op(\"{name}\", ");
    let at = FUZZER.text.find(&call)?;
    let rest = &FUZZER.text[at + call.len()..];
    let form = rest.split(',').next()?.trim();
    let forms = match form {
        "Vop2" => vec![Form::Vop2, Form::Vop3],
        "Vopc" => vec![Form::Vopc, Form::Vop3],
        "Vop1" => vec![Form::Vop1],
        "Vop3" => vec![Form::Vop3],
        "Sop2" => vec![Form::Sop2],
        "Sop1" => vec![Form::Sop1],
        "Sopc" => vec![Form::Sopc],
        "Sopk" => vec![Form::Sopk],
        _ => return None,
    };
    Some((FUZZER.line_of(at), forms))
}

/// The names of `const NAME: [&str; N] = [...]` in `source`.
pub fn const_names(source: &Source, name: &str) -> Vec<String> {
    let head = format!("const {name}: [&str; ");
    let Some(at) = source.text.find(&head) else {
        return Vec::new();
    };
    let Some(open) = source.text[at..].find("= [").map(|k| at + k + 3) else {
        return Vec::new();
    };
    let Some(close) = source.text[open..].find(']').map(|k| open + k) else {
        return Vec::new();
    };
    source.text[open..close]
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// A cite of a `vir/table.rs` entry: who says what, and whether it agrees.
#[derive(Debug, Clone, Serialize)]
pub struct Cite {
    pub source: String,
    /// `verified`, `consistent`, `differs`.
    pub status: String,
    pub place: String,
    pub says: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableEntry {
    pub line: usize,
    /// `name` (written out) or `template` (a name a `format!` makes).
    pub basis: String,
    /// Built by `lane` (directly or through a closure): one VGPR written from values,
    /// which `vir/smt_tests.rs` `every_lane_entry_is_validated` validates.
    pub lane: bool,
    pub cites: Vec<Cite>,
    pub open: Option<String>,
}

/// The entry of `vir/table.rs` for `name`, if any.
pub fn table_entry(name: &str) -> Option<TableEntry> {
    let t = TABLE.text;
    for at in TABLE.named(name) {
        let Some(ctor) = constructor(t, at) else {
            continue;
        };
        let span = ctor..call_end(t, ctor);
        let (lane, mut cites, open) = resolve(t, &t[span.clone()], 0);
        cites.extend(cites_in(t, &t[span.clone()], &[]));
        let open = open_in(t, &t[span]).or(open);
        return Some(TableEntry {
            line: TABLE.line_of(at),
            basis: "name".into(),
            lane,
            cites,
            open,
        });
    }
    let m = TABLE.template(name)?;
    let at = t
        .match_indices("format!(\"")
        .map(|(at, _)| at)
        .find(|&at| TABLE.line_of(at) == m.line)?;
    let block = enclosing_block(t, at);
    let cites = called_fns(t, &t[block])
        .iter()
        .flat_map(|body| cites_in(t, body, &[]))
        .collect();
    Some(TableEntry {
        line: m.line,
        basis: "template".into(),
        lane: false,
        cites,
        open: None,
    })
}

fn ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The start of the identifier called with the string at `at` as its first argument.
fn constructor(t: &str, at: usize) -> Option<usize> {
    let before = t[..at].trim_end();
    let before = before.strip_suffix('(')?;
    let end = before.len();
    let start = before
        .bytes()
        .rposition(|c| !ident_char(c))
        .map_or(0, |k| k + 1);
    (start < end).then_some(start)
}

/// The closing quote of the string opening at `k`.
fn skip_string(b: &[u8], k: usize) -> usize {
    let mut j = k + 1;
    while j < b.len() && b[j] != b'"' {
        j += if b[j] == b'\\' { 2 } else { 1 };
    }
    j
}

/// The end of the matching close bracket of the open bracket at `open`, strings skipped.
fn matching(t: &str, open: usize) -> usize {
    let b = t.as_bytes();
    let (mut depth, mut k) = (0i32, open);
    while k < b.len() {
        match b[k] {
            b'"' => k = skip_string(b, k),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return k + 1;
                }
            }
            _ => {}
        }
        k += 1;
    }
    b.len()
}

/// The end of the call at `at` and of the method calls chained to it.
fn call_end(t: &str, at: usize) -> usize {
    let b = t.as_bytes();
    let mut k = at;
    loop {
        while k < b.len() && ident_char(b[k]) {
            k += 1;
        }
        if b.get(k) != Some(&b'(') {
            return k;
        }
        k = matching(t, k);
        let next = k + t[k..].len() - t[k..].trim_start().len();
        if b.get(next) != Some(&b'.') {
            return k;
        }
        k = next + 1;
    }
}

/// The arguments of the call whose parenthesis opens at `open`, split at the top level.
fn arguments(t: &str, open: usize) -> Vec<&str> {
    let end = matching(t, open) - 1;
    let b = t.as_bytes();
    let (mut out, mut depth, mut start, mut k) = (Vec::new(), 0, open + 1, open + 1);
    while k < end {
        match b[k] {
            b'"' => k = skip_string(b, k),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(t[start..k].trim());
                start = k + 1;
            }
            _ => {}
        }
        k += 1;
    }
    out.push(t[start..end].trim());
    out.retain(|a| !a.is_empty());
    out
}

/// What a constructor called in `call` amounts to: built by `lane`, the cites and open
/// note of the closure it is (its parameters bound to the call's arguments).
fn resolve(t: &str, call: &str, depth: usize) -> (bool, Vec<Cite>, Option<String>) {
    let name_end = call
        .bytes()
        .position(|c| !ident_char(c))
        .unwrap_or(call.len());
    let ctor = &call[..name_end];
    if ctor == "lane" {
        return (true, Vec::new(), None);
    }
    let def = format!("let {ctor} = |");
    let Some(at) = t.find(&def).filter(|_| depth < 3) else {
        return (false, Vec::new(), None);
    };
    let params_start = at + def.len();
    let Some(params_len) = t[params_start..].find('|') else {
        return (false, Vec::new(), None);
    };
    let params: Vec<&str> = t[params_start..params_start + params_len]
        .split(',')
        .map(|p| p.split(':').next().unwrap_or("").trim())
        .collect();
    let args = call
        .find('(')
        .map(|k| arguments(call, k))
        .unwrap_or_default();
    let bound: Vec<(&str, &str)> = params.iter().copied().zip(args.iter().copied()).collect();
    let body_start = params_start + params_len + 1;
    let body = &t[body_start..statement_end(t, body_start)];
    let first = first_call(body);
    let (lane, ..) = first.map_or((false, Vec::new(), None), |c| {
        resolve(t, &body[c..], depth + 1)
    });
    (lane, cites_in(t, body, &bound), open_in(t, body))
}

/// The end of the statement from `at`: a `;` or the close of the block it is in.
fn statement_end(t: &str, at: usize) -> usize {
    let b = t.as_bytes();
    let mut k = at;
    while k < b.len() {
        match b[k] {
            b'"' => k = skip_string(b, k),
            b'(' | b'[' | b'{' => k = matching(t, k) - 1,
            b';' | b')' | b']' | b'}' => return k,
            _ => {}
        }
        k += 1;
    }
    b.len()
}

/// The first identifier in `body` that is called.
fn first_call(body: &str) -> Option<usize> {
    let b = body.as_bytes();
    (0..b.len()).find(|&k| {
        ident_char(b[k]) && (k == 0 || !ident_char(b[k - 1])) && {
            let end = (k..b.len()).find(|&e| !ident_char(b[e])).unwrap_or(b.len());
            b.get(end) == Some(&b'(') && !body[k..end].chars().all(|c| c.is_ascii_digit())
        }
    })
}

fn unquote(arg: &str, bound: &[(&str, &str)], t: &str) -> String {
    let value = bound
        .iter()
        .find(|(p, _)| *p == arg)
        .map_or(arg, |(_, a)| *a);
    if let Some(s) = value.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return s.replace("\\\"", "\"");
    }
    let def = format!("const {value}: &str = \"");
    t.find(&def)
        .and_then(|at| t[at + def.len()..].split('"').next())
        .map_or(value.to_owned(), str::to_owned)
}

fn cites_in(t: &str, text: &str, bound: &[(&str, &str)]) -> Vec<Cite> {
    let status = |s: &str| match s {
        "V" => "verified",
        "C" => "consistent",
        "D" => "differs",
        _ => "?",
    };
    text.match_indices("cite(")
        .filter(|(at, _)| *at == 0 || !ident_char(text.as_bytes()[at - 1]))
        .filter_map(|(at, _)| {
            let args = arguments(text, at + 4);
            let [source, st, place, says] = args[..] else {
                return None;
            };
            Some(Cite {
                source: source.to_owned(),
                status: status(st).to_owned(),
                place: unquote(place, bound, t),
                says: unquote(says, bound, t),
            })
        })
        .collect()
}

fn open_in(t: &str, text: &str) -> Option<String> {
    let at = text.find(".open(")?;
    let args = arguments(text, at + 5);
    args.first().map(|a| unquote(a, &[], t))
}

/// The block (between braces) `at` is in.
fn enclosing_block(t: &str, at: usize) -> std::ops::Range<usize> {
    let b = t.as_bytes();
    let mut depth = 0;
    for k in (0..at).rev() {
        match b[k] {
            b'}' => depth += 1,
            b'{' if depth == 0 => return k..matching(t, k),
            b'{' => depth -= 1,
            _ => {}
        }
    }
    0..t.len()
}

/// The bodies of the functions of `t` that `text` calls.
fn called_fns<'t>(t: &'t str, text: &str) -> Vec<&'t str> {
    let mut bodies = Vec::new();
    for (at, _) in text.match_indices('(') {
        let start = text[..at]
            .bytes()
            .rposition(|c| !ident_char(c))
            .map_or(0, |k| k + 1);
        let name = &text[start..at];
        let def = format!("fn {name}(");
        if name.is_empty() {
            continue;
        }
        let Some(d) = t.find(&def) else { continue };
        let Some(open) = t[d..].find('{').map(|k| d + k) else {
            continue;
        };
        bodies.push(&t[open..matching(t, open)]);
    }
    bodies
}
