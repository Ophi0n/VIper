//! z3 as a subprocess, one SMT-LIB script per question, after `larp-shader/vir/smt.rs`
//! (which lives under the translator's tests and cannot be used from here): no crate, a
//! question is text, an answer `sat`, `unsat` or `unknown` with the values asked for.
//!
//! The solver is `LARP_SMT_SOLVER` (a path), else `z3` on the path or in the usual places;
//! `LARP_SMT_TIMEOUT_MS` is the default limit of a question (10 s here), `LARP_SMT_DUMP`
//! a folder that keeps every script.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Definitions every question may use: the zeros, a denormal as the zero of its sign
/// (`flush`), that only where `on` (`fl`), and a word read as a float (`f`).
const PRELUDE: &str = "\
(define-fun pz () Float32 (_ +zero 8 24))
(define-fun nz () Float32 (_ -zero 8 24))
(define-fun flush ((x Float32)) Float32 (ite (fp.isSubnormal x) (ite (fp.isNegative x) nz pz) x))
(define-fun fl ((on Bool) (x Float32)) Float32 (ite on (flush x) x))
(define-fun f ((x (_ BitVec 32))) Float32 ((_ to_fp 8 24) x))
(define-fun flushbits ((on Bool) (x (_ BitVec 32))) (_ BitVec 32) (ite (and on (fp.isSubnormal (f x))) (bvand x #x80000000) x))
";

#[derive(Clone, Debug)]
pub struct Query {
    logic: &'static str,
    lines: String,
    fresh: usize,
    asks: Vec<String>,
}

impl Default for Query {
    fn default() -> Self {
        Query {
            logic: "QF_BVFP",
            lines: PRELUDE.to_string(),
            fresh: 0,
            asks: Vec::new(),
        }
    }
}

impl Query {
    pub fn line(&mut self, text: &str) {
        self.lines.push_str(text);
        self.lines.push('\n');
    }

    pub fn declare(&mut self, name: &str, sort: &str) {
        self.line(&format!("(declare-const {name} {sort})"));
    }

    /// A new constant of `sort`, named after `stem`.
    pub fn fresh(&mut self, stem: &str, sort: &str) -> String {
        self.fresh += 1;
        let name = format!("{stem}!{}", self.fresh);
        self.declare(&name, sort);
        name
    }

    /// A new name for `term`, so that a term used twice is written once.
    pub fn bind(&mut self, stem: &str, sort: &str, term: &str) -> String {
        self.fresh += 1;
        let name = format!("{stem}!{}", self.fresh);
        self.line(&format!("(define-fun {name} () {sort} {term})"));
        name
    }

    pub fn assert(&mut self, term: &str) {
        self.line(&format!("(assert {term})"));
    }

    pub fn ask(&mut self, name: &str) {
        self.asks.push(name.to_string());
    }

    /// `self` with the float sums, differences and products to nearest even read as unknown
    /// functions: a claim proved so holds of the operations too; a counterexample proves
    /// nothing.
    pub fn uninterpreted(&self) -> Query {
        let mut lines = self.lines.clone();
        let mut declared = String::new();
        for op in ["add", "sub", "mul"] {
            lines = lines.replace(&format!("(fp.{op} RNE "), &format!("(uf.{op} "));
            declared += &format!("(declare-fun uf.{op} (Float32 Float32) Float32)\n");
        }
        Query {
            logic: "ALL",
            lines: format!("{declared}{lines}"),
            ..self.clone()
        }
    }

    pub fn text(&self) -> String {
        let mut s = format!(
            "(set-logic {})\n{}(check-sat)\n(get-info :reason-unknown)\n",
            self.logic, self.lines
        );
        if !self.asks.is_empty() {
            s += &format!("(get-value ({}))\n", self.asks.join(" "));
        }
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    /// A bit-vector: its bits and width.
    Bits(u64, u32),
}

impl Value {
    pub fn bits(self) -> u64 {
        match self {
            Value::Bool(b) => u64::from(b),
            Value::Bits(x, _) => x,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Sat(Vec<(String, Value)>),
    Unsat,
    Unknown(String),
}

#[derive(Debug, Clone)]
pub struct Solver {
    path: PathBuf,
    pub version: String,
    pub limit: Duration,
}

const PLACES: [&str; 3] = ["/opt/homebrew/bin/z3", "/usr/local/bin/z3", "/usr/bin/z3"];

static QUESTIONS: AtomicUsize = AtomicUsize::new(0);

impl Solver {
    /// The solver of this process, found once.
    pub fn find() -> Option<&'static Solver> {
        static FOUND: OnceLock<Option<Solver>> = OnceLock::new();
        FOUND.get_or_init(Self::search).as_ref()
    }

    fn search() -> Option<Solver> {
        let named = std::env::var_os("LARP_SMT_SOLVER").map(PathBuf::from);
        let on_path = std::env::var_os("PATH")
            .into_iter()
            .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .flat_map(|dir| [dir.join("z3"), dir.join("z3.exe")]);
        let candidates: Vec<PathBuf> = match named {
            Some(path) => vec![path],
            None => on_path.chain(PLACES.iter().map(PathBuf::from)).collect(),
        };
        let limit = std::env::var("LARP_SMT_TIMEOUT_MS")
            .ok()
            .and_then(|ms| ms.trim().parse().ok())
            .unwrap_or(10_000);
        candidates
            .into_iter()
            .filter(|p| p.is_file())
            .find_map(|path| {
                let out = Command::new(&path).arg("-version").output().ok()?;
                let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
                version.starts_with("Z3").then(|| Solver {
                    path,
                    version,
                    limit: Duration::from_millis(limit),
                })
            })
    }

    /// The same solver with another limit per question.
    pub fn limited(&self, limit: Duration) -> Solver {
        Solver {
            limit,
            ..self.clone()
        }
    }

    /// Asks `q`, and how long the solver took.
    pub fn check(&self, name: &str, q: &Query) -> (Answer, Duration) {
        let script = q.text();
        if let Some(dir) = std::env::var_os("LARP_SMT_DUMP") {
            let n = QUESTIONS.fetch_add(1, Ordering::Relaxed);
            let file: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .take(80)
                .collect();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                PathBuf::from(dir).join(format!("{n:05}-{file}.smt2")),
                &script,
            );
        }
        let start = Instant::now();
        let answer = self.run(&script).unwrap_or_else(Answer::Unknown);
        (answer, start.elapsed())
    }

    fn run(&self, script: &str) -> Result<Answer, String> {
        let mut child = Command::new(&self.path)
            .args(["-smt2", "-in", &format!("-t:{}", self.limit.as_millis())])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("z3 does not start: {e}"))?;
        let mut stdin = child.stdin.take().expect("a piped input");
        let mut stdout = child.stdout.take().expect("a piped output");
        let script = script.to_string();
        let writer = std::thread::spawn(move || stdin.write_all(script.as_bytes()));
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut out = String::new();
            let _ = stdout.read_to_string(&mut out);
            let _ = send.send(out);
        });
        let out = receive.recv_timeout(self.limit + Duration::from_secs(5));
        let _ = child.kill();
        let _ = child.wait();
        let _ = writer.join();
        parse(&out.map_err(|_| format!("no answer within {} ms", self.limit.as_millis() + 5000))?)
    }
}

/// The solver for a test, or `None` after saying the test is skipped (a failure with
/// `LARP_SMT_REQUIRED=1`, as in CI).
pub fn solver(test: &str) -> Option<&'static Solver> {
    if let Some(s) = Solver::find() {
        return Some(s);
    }
    let required = std::env::var("LARP_SMT_REQUIRED").is_ok_and(|v| v.trim() == "1");
    assert!(!required, "{test}: no z3 found and LARP_SMT_REQUIRED=1");
    let _ = writeln!(
        std::io::stderr(),
        "SKIPPED {test}: no z3 found (set LARP_SMT_SOLVER or install z3); nothing was proved"
    );
    None
}

#[derive(Debug, Clone, PartialEq)]
enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

fn sexps(text: &str) -> Vec<Sexp> {
    let spaced = text.replace('(', " ( ").replace(')', " ) ");
    let mut stack: Vec<Vec<Sexp>> = vec![Vec::new()];
    let mut quoted: Option<String> = None;
    for t in spaced.split_whitespace() {
        if let Some(q) = quoted.as_mut() {
            q.push(' ');
            q.push_str(t);
            if t.ends_with('"') {
                let atom = quoted.take().expect("a quoted atom");
                stack.last_mut().expect("a list").push(Sexp::Atom(atom));
            }
            continue;
        }
        match t {
            "(" => stack.push(Vec::new()),
            ")" if stack.len() > 1 => {
                let list = stack.pop().expect("an open list");
                stack.last_mut().expect("a parent").push(Sexp::List(list));
            }
            ")" => {}
            _ if t.starts_with('"') && (t.len() == 1 || !t.ends_with('"')) => {
                quoted = Some(t.to_string())
            }
            _ => stack
                .last_mut()
                .expect("a list")
                .push(Sexp::Atom(t.to_string())),
        }
    }
    stack.swap_remove(0)
}

fn bits(atom: &str) -> Option<(u64, u32)> {
    if let Some(hex) = atom.strip_prefix("#x") {
        return Some((u64::from_str_radix(hex, 16).ok()?, 4 * hex.len() as u32));
    }
    let bin = atom.strip_prefix("#b")?;
    Some((u64::from_str_radix(bin, 2).ok()?, bin.len() as u32))
}

fn value(s: &Sexp) -> Option<Value> {
    match s {
        Sexp::Atom(a) if a == "true" || a == "false" => Some(Value::Bool(a == "true")),
        Sexp::Atom(a) => bits(a).map(|(x, w)| Value::Bits(x, w)),
        Sexp::List(items) => match &items[..] {
            [Sexp::Atom(u), Sexp::Atom(bv), Sexp::Atom(w)] if u == "_" => Some(Value::Bits(
                bv.strip_prefix("bv")?.parse().ok()?,
                w.parse().ok()?,
            )),
            _ => None,
        },
    }
}

fn show(s: &Sexp) -> String {
    match s {
        Sexp::Atom(a) => a.clone(),
        Sexp::List(items) => format!("({})", items.iter().map(show).collect::<Vec<_>>().join(" ")),
    }
}

fn parse(out: &str) -> Result<Answer, String> {
    let all = sexps(out);
    let first = |s: &Sexp, head: &str| matches!(s, Sexp::List(items) if items.first() == Some(&Sexp::Atom(head.into())));
    let error = all.iter().find(|s| first(s, "error")).map(show);
    let reason = all
        .iter()
        .find(|s| first(s, ":reason-unknown"))
        .and_then(|s| match s {
            Sexp::List(items) => items.get(1).map(show),
            Sexp::Atom(_) => None,
        });
    match all.first() {
        Some(Sexp::Atom(a)) if a == "unsat" => Ok(Answer::Unsat),
        Some(Sexp::Atom(a)) if a == "sat" => {
            let pairs = match all.get(2) {
                None => return Ok(Answer::Sat(Vec::new())),
                Some(Sexp::List(pairs)) if error.is_none() => pairs,
                _ => return Err(error.unwrap_or_else(|| format!("no values in {out:?}"))),
            };
            let values = pairs.iter().map(|pair| match pair {
                Sexp::List(kv) if kv.len() == 2 => value(&kv[1])
                    .map(|v| (show(&kv[0]), v))
                    .ok_or_else(|| format!("a value not read: {}", show(pair))),
                _ => Err(format!("not a pair: {}", show(pair))),
            });
            values.collect::<Result<_, _>>().map(Answer::Sat)
        }
        Some(Sexp::Atom(a)) if a == "unknown" || a == "timeout" => {
            Ok(Answer::Unknown(reason.unwrap_or_else(|| a.clone())))
        }
        _ => Err(error.unwrap_or_else(|| format!("no verdict in {out:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_with_their_values() {
        let out =
            "sat\n(:reason-unknown \"\")\n((a #x8bdf7825)\n (c true)\n (w (_ bv5 32))\n (b #b1))\n";
        let want = [
            ("a", Value::Bits(0x8BDF_7825, 32)),
            ("c", Value::Bool(true)),
            ("w", Value::Bits(5, 32)),
            ("b", Value::Bits(1, 1)),
        ];
        assert_eq!(
            parse(out),
            Ok(Answer::Sat(
                want.iter().map(|&(n, v)| (n.to_string(), v)).collect()
            ))
        );
        assert_eq!(
            parse("unsat\n(:reason-unknown \"\")\n(error \"line 5: model is not available\")\n"),
            Ok(Answer::Unsat)
        );
        assert_eq!(
            parse("unknown\n(:reason-unknown \"timeout\")\n"),
            Ok(Answer::Unknown("\"timeout\"".into()))
        );
        assert!(
            parse("(error \"line 1: unknown constant x\")\n")
                .is_err_and(|e| e.contains("unknown constant"))
        );
    }

    #[test]
    fn the_solver_answers_with_values() {
        let Some(z3) = solver("smt::tests::the_solver_answers_with_values") else {
            return;
        };
        let mut q = Query::default();
        q.declare("a", "(_ BitVec 32)");
        q.assert("(= (bvadd a #x00000001) #x00000000)");
        q.ask("a");
        assert_eq!(
            z3.check("wrap", &q).0,
            Answer::Sat(vec![("a".into(), Value::Bits(0xFFFF_FFFF, 32))])
        );
        q.assert("(= a #x00000000)");
        assert_eq!(z3.check("none", &q).0, Answer::Unsat);
    }
}
