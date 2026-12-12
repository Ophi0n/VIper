//! A solver for satisfiability questions in SMT-LIB 2: z3 run as a subprocess, one script
//! per question ([`Solver::check`]), with a time limit, and what an answer means for a
//! proof ([`Verdict`]).
//!
//! No crate: a question is text ([`Query`]), an answer is `sat`, `unsat` or `unknown` with
//! the values asked for, which the reader here parses. `easy-smt` would add a term arena
//! and an interactive session these questions do not need (each is small and free of
//! quantifiers), and a dependency to `Cargo.lock` under `--locked`.
//!
//! The solver is `LARP_SMT_SOLVER` (a path to z3), else `z3` on the path or in the usual
//! places. Without one, [`solver`] writes that the test is skipped to the process's own
//! error output (which the test harness does not capture) and the test returns;
//! `LARP_SMT_REQUIRED=1` makes it fail instead. `LARP_SMT_TIMEOUT_MS` is the limit of
//! one question (20 s), `LARP_SMT_DUMP=<dir>` keeps every script there to replay by hand.

use std::fmt::Write as _;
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
";

/// A question: declarations, definitions and assertions, then the terms whose values a
/// `sat` answer gives.
#[derive(Clone)]
pub struct Query {
    logic: &'static str,
    lines: String,
    fresh: usize,
    asks: Vec<String>,
}

impl Query {
    /// A question over bit-vectors and floats, with the prelude.
    pub fn new() -> Self {
        Query { logic: "QF_BVFP", lines: PRELUDE.to_string(), fresh: 0, asks: Vec::new() }
    }

    pub fn line(&mut self, text: &str) {
        self.lines.push_str(text);
        self.lines.push('\n');
    }

    pub fn declare(&mut self, name: &str, sort: &str) {
        self.line(&format!("(declare-const {name} {sort})"));
    }

    /// An unknown function `name` of `args` (sorts) to `sort`.
    pub fn declare_fun(&mut self, name: &str, args: &[&str], sort: &str) {
        self.logic = "ALL";
        self.line(&format!("(declare-fun {name} ({}) {sort})", args.join(" ")));
    }

    /// A new constant of `sort`, named after `stem`.
    pub fn fresh(&mut self, stem: &str, sort: &str) -> String {
        self.fresh += 1;
        let name = format!("{stem}!{}", self.fresh);
        self.declare(&name, sort);
        name
    }

    /// `name` for `term`, which a `sat` answer can give the value of.
    pub fn define(&mut self, name: &str, sort: &str, term: &str) -> String {
        self.line(&format!("(define-fun {name} () {sort} {term})"));
        name.to_string()
    }

    /// A new name for `term`, so that a term used twice is written once.
    pub fn bind(&mut self, stem: &str, sort: &str, term: &str) -> String {
        self.fresh += 1;
        let name = format!("{stem}!{}", self.fresh);
        self.define(&name, sort, term)
    }

    pub fn assert(&mut self, term: &str) {
        self.line(&format!("(assert {term})"));
    }

    /// `self` with the float operations `ops` (`add`, `sub`, `mul`, `fma`, `div`) to nearest even
    /// read as unknown functions of their floats: a claim proved so holds of every such
    /// function, the operations among them (it needs equal results only of equal operands,
    /// which spares the solver comparing two multipliers bit by bit); a counterexample
    /// proves nothing.
    pub fn uninterpreted(&self, ops: &[&str]) -> Query {
        let mut lines = self.lines.clone();
        let mut declared = String::new();
        for &op in ops {
            let args = if op == "fma" { 3 } else { 2 };
            lines = lines.replace(&format!("(fp.{op} RNE "), &format!("(uf.{op} "));
            let _ = writeln!(declared, "(declare-fun uf.{op} ({}) Float32)", vec!["Float32"; args].join(" "));
        }
        Query { logic: "ALL", lines: format!("{declared}{lines}"), ..self.clone() }
    }

    /// Asks for the value of `name` with a `sat` answer.
    pub fn ask(&mut self, name: &str) {
        self.asks.push(name.to_string());
    }

    /// The whole script.
    pub fn text(&self) -> String {
        let mut s = format!("(set-logic {})\n{}(check-sat)\n(get-info :reason-unknown)\n", self.logic, self.lines);
        if !self.asks.is_empty() {
            let _ = writeln!(s, "(get-value ({}))", self.asks.join(" "));
        }
        s
    }
}

/// A value a `sat` answer gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    /// A bit-vector: its bits and width.
    Bits(u64, u32),
    /// A `Float32`: its bits, `0x7FC0_0000` for the theory's one NaN.
    Float(u32),
}

impl Value {
    /// The low 32 bits of a bit-vector or float, 0 or 1 of a boolean.
    pub fn word(self) -> u32 {
        match self {
            Value::Bool(b) => u32::from(b),
            Value::Bits(x, _) => x as u32,
            Value::Float(x) => x,
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Bits(x, 1) => write!(f, "{x}"),
            Value::Bits(x, w) => write!(f, "{x:#0width$x}", width = 2 + w.div_ceil(4) as usize),
            Value::Float(x) => write!(f, "{x:#010x} ({:e})", f32::from_bits(x)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Satisfiable, with the values asked for.
    Sat(Vec<(String, Value)>),
    Unsat,
    /// The solver did not decide, and why (its own reason, a time limit, an error).
    Unknown(String),
}

/// What a question about a claim decided, in the model the question states (never of the
/// hardware itself).
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// The claim holds for every input the question allows.
    Proved,
    /// It fails for these values.
    Refuted(Vec<(String, Value)>),
    /// The solver did not decide: never a pass.
    Unknown(String),
    /// The question is outside what the encoding states (and why): no verdict.
    OutOfDomain(String),
}

impl Verdict {
    pub fn value(&self, name: &str) -> Option<Value> {
        let Verdict::Refuted(values) = self else { return None };
        values.iter().find(|(n, _)| n == name).map(|&(_, v)| v)
    }

    /// The first value whose name starts with `prefix`.
    pub fn value_of(&self, prefix: &str) -> Option<Value> {
        let Verdict::Refuted(values) = self else { return None };
        values.iter().find(|(n, _)| n.starts_with(prefix)).map(|&(_, v)| v)
    }
}

impl std::fmt::Display for Verdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Verdict::Refuted(values) => {
                let shown: Vec<String> = values.iter().map(|(n, v)| format!("{n} = {v}")).collect();
                write!(f, "refuted: {}", shown.join(", "))
            }
            Verdict::Unknown(why) => write!(f, "unknown: {why}"),
            Verdict::OutOfDomain(why) => write!(f, "out of domain: {why}"),
            Verdict::Proved => write!(f, "proved"),
        }
    }
}

pub struct Solver {
    path: PathBuf,
    pub version: String,
    pub limit: Duration,
}

/// Where z3 is looked for after `LARP_SMT_SOLVER` and the path.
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
        let on_path = std::env::var_os("PATH").into_iter().flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).flat_map(|dir| [dir.join("z3"), dir.join("z3.exe")]);
        let candidates: Vec<PathBuf> = match named {
            Some(path) => vec![path],
            None => on_path.chain(PLACES.iter().map(PathBuf::from)).collect(),
        };
        let limit = std::env::var("LARP_SMT_TIMEOUT_MS").ok().and_then(|ms| ms.trim().parse().ok()).unwrap_or(20_000);
        candidates.into_iter().filter(|p| p.is_file()).find_map(|path| {
            let out = Command::new(&path).arg("-version").output().ok()?;
            let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
            version.starts_with("Z3").then(|| Solver { path, version, limit: Duration::from_millis(limit) })
        })
    }

    /// This solver with another limit for one question.
    pub fn with_limit(&self, limit: Duration) -> Solver {
        Solver { path: self.path.clone(), version: self.version.clone(), limit }
    }

    /// Asks `q` under the name `name` (the file name with `LARP_SMT_DUMP`), and how long
    /// the solver took.
    pub fn check(&self, name: &str, q: &Query) -> (Answer, Duration) {
        let script = q.text();
        if let Some(dir) = std::env::var_os("LARP_SMT_DUMP") {
            let n = QUESTIONS.fetch_add(1, Ordering::Relaxed);
            let file: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(PathBuf::from(dir).join(format!("{n:04}-{file}.smt2")), &script);
        }
        let start = Instant::now();
        let answer = self.run(&script).unwrap_or_else(Answer::Unknown);
        (answer, start.elapsed())
    }

    /// Whether `claim` holds wherever `q`'s assertions do: `unsat` of its negation.
    pub fn prove(&self, name: &str, mut q: Query, claim: &str) -> (Verdict, Duration) {
        q.assert(&format!("(not {claim})"));
        let (answer, took) = self.check(name, &q);
        (verdict(answer), took)
    }

    /// [`Self::prove`], after looking for a counterexample among `values` of the
    /// `operands` first: a bit-blasted product can keep the solver from an easy one (a
    /// zero of the other sign) for longer than the limit.
    pub fn prove_staged(&self, name: &str, q: Query, claim: &str, operands: &[&str], values: &[u32]) -> (Verdict, Duration) {
        let mut first = q.clone();
        for x in operands {
            first.assert(&format!("(or {})", values.iter().map(|&v| format!("(= {x} {})", hex(v))).collect::<Vec<_>>().join(" ")));
        }
        let (found, took) = self.prove(&format!("{name} (special values)"), first, claim);
        if let Verdict::Refuted(_) = found {
            return (found, took);
        }
        let (verdict, rest) = self.prove(name, q, claim);
        (verdict, took + rest)
    }

    /// [`Self::prove_staged`], after proofs with operations read as unknown functions
    /// ([`Query::uninterpreted`]), which hold of the operations if they hold: first every
    /// arithmetic operation, given a tenth of the limit (it settles negations and
    /// multiply-adds, and can take long where it does not), then sums and products alone.
    pub fn prove_abstracted(&self, name: &str, q: Query, claim: &str, operands: &[&str], values: &[u32]) -> (Verdict, Duration) {
        let quick = Solver { path: self.path.clone(), version: self.version.clone(), limit: self.limit / 10 };
        let (proved, mut took) = quick.prove(&format!("{name} (arithmetic unknown)"), q.uninterpreted(&["add", "sub", "mul", "fma", "div"]), claim);
        if proved == Verdict::Proved {
            return (proved, took);
        }
        let (proved, more) = self.prove(&format!("{name} (sums and products unknown)"), q.uninterpreted(&["add", "mul"]), claim);
        took += more;
        if proved == Verdict::Proved {
            return (proved, took);
        }
        let (verdict, rest) = self.prove_staged(name, q, claim, operands, values);
        (verdict, took + rest)
    }

    fn run(&self, script: &str) -> Result<Answer, String> {
        let soft = self.limit.as_millis();
        let mut child = Command::new(&self.path)
            .args(["-smt2", "-in", &format!("-t:{soft}")])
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
        let out = out.map_err(|_| format!("no answer within {} ms", self.limit.as_millis() + 5000))?;
        parse(&out)
    }
}

fn verdict(answer: Answer) -> Verdict {
    match answer {
        Answer::Unsat => Verdict::Proved,
        Answer::Sat(values) => Verdict::Refuted(values),
        Answer::Unknown(why) => Verdict::Unknown(why),
    }
}

/// The solver for a test named `test`, or `None` after saying on the process's error
/// output that the test is skipped (a failure with `LARP_SMT_REQUIRED=1`).
pub fn solver(test: &str) -> Option<&'static Solver> {
    if let Some(s) = Solver::find() {
        return Some(s);
    }
    let required = std::env::var("LARP_SMT_REQUIRED").is_ok_and(|v| v.trim() == "1");
    assert!(!required, "{test}: no z3 found and LARP_SMT_REQUIRED=1 (set LARP_SMT_SOLVER or install z3)");
    let _ = writeln!(std::io::stderr(), "SKIPPED {test}: no z3 found (set LARP_SMT_SOLVER or install z3); nothing was proved");
    None
}

/// An S-expression of an answer.
#[derive(Debug, Clone, PartialEq)]
enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' | ')' => out.push(c.to_string()),
            '"' => {
                let mut s = String::from('"');
                for d in chars.by_ref() {
                    s.push(d);
                    if d == '"' {
                        break;
                    }
                }
                out.push(s);
            }
            c if c.is_whitespace() => {}
            c => {
                let mut s = String::from(c);
                while let Some(&d) = chars.peek().filter(|d| !d.is_whitespace() && **d != '(' && **d != ')') {
                    s.push(d);
                    chars.next();
                }
                out.push(s);
            }
        }
    }
    out
}

fn sexps(text: &str) -> Vec<Sexp> {
    let mut stack: Vec<Vec<Sexp>> = vec![Vec::new()];
    for t in tokens(text) {
        match t.as_str() {
            "(" => stack.push(Vec::new()),
            ")" if stack.len() > 1 => {
                let list = stack.pop().expect("an open list");
                stack.last_mut().expect("a parent").push(Sexp::List(list));
            }
            ")" => {}
            _ => stack.last_mut().expect("a list").push(Sexp::Atom(t)),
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
    let atom = |s: &Sexp| match s {
        Sexp::Atom(a) => Some(a.clone()),
        Sexp::List(_) => None,
    };
    match s {
        Sexp::Atom(a) if a == "true" || a == "false" => Some(Value::Bool(a == "true")),
        Sexp::Atom(a) => bits(a).map(|(x, w)| Value::Bits(x, w)),
        Sexp::List(items) => {
            let words: Vec<String> = items.iter().filter_map(atom).collect();
            match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                ["fp", sign, exp, frac] => {
                    let ((s, _), (e, _), (m, _)) = (bits(sign)?, bits(exp)?, bits(frac)?);
                    Some(Value::Float((s << 31 | e << 23 | m) as u32))
                }
                ["_", "+zero", ..] => Some(Value::Float(0)),
                ["_", "-zero", ..] => Some(Value::Float(0x8000_0000)),
                ["_", "+oo", ..] => Some(Value::Float(0x7F80_0000)),
                ["_", "-oo", ..] => Some(Value::Float(0xFF80_0000)),
                ["_", "NaN", ..] => Some(Value::Float(0x7FC0_0000)),
                ["_", bv, width] => Some(Value::Bits(bv.strip_prefix("bv")?.parse().ok()?, width.parse().ok()?)),
                _ => None,
            }
        }
    }
}

fn show(s: &Sexp) -> String {
    match s {
        Sexp::Atom(a) => a.clone(),
        Sexp::List(items) => format!("({})", items.iter().map(show).collect::<Vec<_>>().join(" ")),
    }
}

/// An answer from the solver's output: the verdict, its reason, the values.
fn parse(out: &str) -> Result<Answer, String> {
    let all = sexps(out);
    let error = all.iter().find_map(|s| match s {
        Sexp::List(items) if items.first() == Some(&Sexp::Atom("error".into())) => Some(show(s)),
        _ => None,
    });
    let reason = all.iter().find_map(|s| match s {
        Sexp::List(items) if items.first() == Some(&Sexp::Atom(":reason-unknown".into())) => items.get(1).map(show),
        _ => None,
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
                Sexp::List(kv) if kv.len() == 2 => value(&kv[1]).map(|v| (show(&kv[0]), v)).ok_or_else(|| format!("a value z3 gives that is not read: {}", show(pair))),
                _ => Err(format!("not a pair: {}", show(pair))),
            });
            values.collect::<Result<_, _>>().map(Answer::Sat)
        }
        Some(Sexp::Atom(a)) if a == "unknown" || a == "timeout" => Ok(Answer::Unknown(reason.unwrap_or_else(|| a.clone()))),
        _ => Err(error.unwrap_or_else(|| format!("no verdict in {out:?}"))),
    }
}

/// A word as an SMT-LIB literal.
pub fn hex(x: u32) -> String {
    format!("#x{x:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_with_their_values() {
        let out = "sat\n(:reason-unknown \"\")\n((a #x8bdf7825)\n (y (_ -zero 8 24))\n (z (fp #b0 #x7f #b00000000000000000000001))\n (b true)\n (n (_ NaN 8 24))\n (w (_ bv5 32)))\n";
        let want = [
            ("a", Value::Bits(0x8BDF_7825, 32)),
            ("y", Value::Float(0x8000_0000)),
            ("z", Value::Float(0x3F80_0001)),
            ("b", Value::Bool(true)),
            ("n", Value::Float(0x7FC0_0000)),
            ("w", Value::Bits(5, 32)),
        ];
        assert_eq!(parse(out), Ok(Answer::Sat(want.iter().map(|&(n, v)| (n.to_string(), v)).collect())));
        assert_eq!(parse("unsat\n(:reason-unknown \"\")\n(error \"line 5 column 14: model is not available\")\n"), Ok(Answer::Unsat));
        assert_eq!(parse("unknown\n(:reason-unknown \"timeout\")\n"), Ok(Answer::Unknown("\"timeout\"".into())));
        assert!(parse("(error \"line 1: unknown constant x\")\n").is_err_and(|e| e.contains("unknown constant")));
    }

    #[test]
    fn the_solver_decides_and_gives_a_counterexample() {
        let Some(z3) = solver("vir::smt::tests::the_solver_decides_and_gives_a_counterexample") else { return };
        let mut q = Query::new();
        q.declare("a", "(_ BitVec 32)");
        q.ask("a");
        // x + 0 is x but for -0, whose sum with +0 is +0.
        let (v, _) = z3.prove("plus zero", q, "(= (fp.add RNE (f a) pz) (f a))");
        assert_eq!(v.value("a"), Some(Value::Bits(0x8000_0000, 32)), "{v}");
        let mut q = Query::new();
        q.declare("a", "(_ BitVec 32)");
        let (v, _) = z3.prove("minus zero", q, "(= (fp.add RNE (f a) nz) (f a))");
        assert_eq!(v, Verdict::Proved);
    }

    /// A true claim the solver needs seconds for (a fused multiply-add's factors commute)
    /// is no pass under a limit of one millisecond.
    #[test]
    fn an_answer_past_the_limit_is_unknown() {
        let Some(z3) = solver("vir::smt::tests::an_answer_past_the_limit_is_unknown") else { return };
        let quick = Solver { path: z3.path.clone(), version: z3.version.clone(), limit: Duration::from_millis(1) };
        let mut q = Query::new();
        for x in ["a", "b", "c"] {
            q.declare(x, "(_ BitVec 32)");
        }
        let (v, _) = quick.prove("fma commutes", q, "(= (fp.fma RNE (f a) (f b) (f c)) (fp.fma RNE (f b) (f a) (f c)))");
        assert!(matches!(&v, Verdict::Unknown(why) if why.contains("timeout")), "{v}");
    }
}
