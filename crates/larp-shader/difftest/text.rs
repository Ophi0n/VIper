//! The programs of `gen.rs` as text, a statement a line, for the files of
//! `corpus/` ([`File`]):
//!
//! ```text
//! # what the file shows
//! seed 0x2a
//! passes default
//! verdict disagree: stores: thread 1 stores ...
//! wave 32
//! threads 2
//! constants 0 0 0 0
//! lane 0 0x7fc00000 0
//! lane 0 0 0
//! v_add_f32 v4, v1, 0x3f800000
//! if v_cmp_lt_f32 v1, v2 {
//!   s_add_u32 s16, s16, 1
//! } else {
//!   repeat 3 {
//!     while v8 & 3 {
//!       break v_cmp_eq_u32 v1, 0
//!     }
//!   }
//! }
//! mask v_cmp_gt_u32 v2, v3 {
//!   load v5, v2, 1
//! }
//! branch s_cmp_lt_u32 s16, 5 {
//!   reload v6
//! }
//! store v4, 3
//! ```
//!
//! `mask` is an `if` without the branches that skip a side no lane takes,
//! `flip` one as LLVM writes it (`gen.rs` `Shape`); `loop` is a `while`
//! that tests after its body, as LLVM writes it. `load`, `reload` and
//! `store` name a column of a buffer (`gen.rs` `Stmt`); a number is a
//! dword, in hex above 64.
//!
//! `constants` and one `lane` a thread (`v1 v2 v3`) give the one dispatch
//! the program is run on; without them it is run on the dispatches of its
//! seed. `seed` is the seed the campaign made the program from, where it
//! did; `passes` the `LARP_SHADER_OPT` the verdict is of.

use std::fmt::Write as _;

use super::r#gen::{Case, Input, Inst, Shape, Src, Stmt, entry};

/// The word a masked region begins with, by its shape.
const WORDS: [(&str, Shape); 4] = [("mask", Shape::Mask), ("if", Shape::If), ("flip", Shape::Flip), ("cmpx", Shape::Cmpx)];

/// A file of the corpus.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct File {
    /// The `#` lines at its head.
    pub notes: Vec<String>,
    /// The seed the campaign made the program from, where it did: the
    /// case's seed (0 without).
    pub seed: Option<u64>,
    /// None: every pass.
    pub passes: Option<u32>,
    pub verdict: String,
    pub case: Case,
}

fn src(s: Src) -> String {
    match s {
        Src::V(n) => format!("v{n}"),
        Src::S(n) => format!("s{n}"),
        Src::Imm(x) if x <= 64 => format!("{x}"),
        Src::Imm(x) => format!("{x:#010x}"),
    }
}

fn inst(i: &Inst) -> String {
    let dst = entry(i.op).and_then(|o| o.dst()).map(|file| format!("{}{}", if file == 'm' { 's' } else { file }, i.dst));
    let operands: Vec<String> = dst.into_iter().chain(i.src.iter().map(|&s| src(s))).collect();
    format!("{} {}", i.op, operands.join(", "))
}

fn list(out: &mut String, body: &[Stmt], indent: usize) {
    let pad = "  ".repeat(indent);
    for s in body {
        let _ = match s {
            Stmt::Op(i) => writeln!(out, "{pad}{}", inst(i)),
            Stmt::Load { dst, index, column } => writeln!(out, "{pad}load v{dst}, v{index}, {column}"),
            Stmt::Reload { dst } => writeln!(out, "{pad}reload v{dst}"),
            Stmt::Uniform { dst, column, index } => writeln!(out, "{pad}uniform s{dst}, {column}, {index}"),
            Stmt::Store { src: s, column } => writeln!(out, "{pad}store {}, {column}", src(*s)),
            Stmt::Break(cmp) => writeln!(out, "{pad}break {}", inst(cmp)),
            Stmt::If { cmp, shape, then, els } => {
                let word = WORDS.iter().find(|w| w.1 == *shape).expect("a word a shape").0;
                let _ = writeln!(out, "{pad}{word} {} {{", inst(cmp));
                list(out, then, indent + 1);
                if let Some(els) = els {
                    let _ = writeln!(out, "{pad}}} else {{");
                    list(out, els, indent + 1);
                }
                writeln!(out, "{pad}}}")
            }
            Stmt::Branch { cmp, then, els } => {
                let _ = writeln!(out, "{pad}branch {} {{", inst(cmp));
                list(out, then, indent + 1);
                if !els.is_empty() {
                    let _ = writeln!(out, "{pad}}} else {{");
                    list(out, els, indent + 1);
                }
                writeln!(out, "{pad}}}")
            }
            Stmt::Repeat { trips, body } => {
                let _ = writeln!(out, "{pad}repeat {trips} {{");
                list(out, body, indent + 1);
                writeln!(out, "{pad}}}")
            }
            Stmt::While { count, mask, last, body } => {
                let _ = writeln!(out, "{pad}{} v{count} & {mask} {{", if *last { "loop" } else { "while" });
                list(out, body, indent + 1);
                writeln!(out, "{pad}}}")
            }
        };
    }
}

/// The program and its dispatch, without what a file says about them: what
/// a file's name is made of.
pub(super) fn program(case: &Case) -> String {
    let mut out = format!("wave {}\nthreads {}\n", if case.wave64 { 64 } else { 32 }, case.threads);
    if let Some(input) = &case.input {
        let dwords = |d: &[u32]| d.iter().map(|&x| src(Src::Imm(x))).collect::<Vec<_>>().join(" ");
        let _ = writeln!(out, "constants {}", dwords(&input.constants));
        for lane in &input.lanes {
            let _ = writeln!(out, "lane {}", dwords(lane));
        }
    }
    list(&mut out, &case.body, 0);
    out
}

impl File {
    pub(super) fn print(&self) -> String {
        let mut out: String = self.notes.iter().map(|n| format!("# {n}\n")).collect();
        let passes = self.passes.map_or("default".into(), |p| p.to_string());
        if let Some(seed) = self.seed {
            let _ = writeln!(out, "seed {seed:#x}");
        }
        let _ = write!(out, "passes {passes}\nverdict {}\n{}", self.verdict, program(&self.case));
        out
    }

    pub(super) fn parse(text: &str) -> Result<File, String> {
        let mut file = File { notes: Vec::new(), seed: None, passes: None, verdict: String::new(), case: Case { seed: 0, wave64: false, threads: 64, body: Vec::new(), input: None } };
        let (mut constants, mut lanes) = (None, Vec::new());
        let mut lines = text.lines().enumerate().peekable();
        while let Some(&(at, line)) = lines.peek() {
            let line = line.trim();
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            let fail = |what: &str| format!("line {}: {what}: {line}", at + 1);
            let dwords = |n: usize| {
                let d: Option<Vec<u32>> = rest.split_whitespace().map(number).collect();
                d.filter(|d| d.len() == n).ok_or_else(|| fail(&format!("{n} dwords")))
            };
            match word {
                "#" => file.notes.push(rest.into()),
                "" => {}
                "seed" => file.seed = Some(number64(rest).ok_or_else(|| fail("a seed"))?),
                "wave" => file.case.wave64 = rest == "64",
                "threads" => file.case.threads = number(rest).filter(|t| (1..=64).contains(t)).ok_or_else(|| fail("1 to 64 threads"))?,
                "passes" => file.passes = if rest == "default" { None } else { Some(number(rest).ok_or_else(|| fail("a set of passes"))?) },
                "verdict" => file.verdict = rest.into(),
                "constants" => constants = Some(dwords(4)?.try_into().expect("four")),
                "lane" => lanes.push(dwords(3)?.try_into().expect("three")),
                _ => break,
            }
            lines.next();
        }
        if constants.is_some() || !lanes.is_empty() {
            let constants = constants.ok_or("lanes without constants")?;
            if lanes.len() != file.case.threads as usize {
                return Err(format!("{} lanes for {} threads", lanes.len(), file.case.threads));
            }
            file.case.input = Some(Input { constants, lanes });
        }
        file.case.seed = file.seed.unwrap_or(0);
        file.case.body = block(&mut lines, false)?.0;
        if !super::r#gen::valid(&file.case.body) {
            return Err("not a program gen.rs takes (registers, depth, a break outside a while, or too long a run)".into());
        }
        Ok(file)
    }
}

fn number64(text: &str) -> Option<u64> {
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn number(text: &str) -> Option<u32> {
    number64(text).and_then(|x| u32::try_from(x).ok())
}

fn register(text: &str, file: char) -> Option<u8> {
    text.strip_prefix(file)?.parse().ok()
}

fn source(text: &str) -> Option<Src> {
    register(text, 'v').map(Src::V).or_else(|| register(text, 's').map(Src::S)).or_else(|| number(text).map(Src::Imm))
}

fn instruction(text: &str) -> Option<Inst> {
    let (name, rest) = text.split_once(' ')?;
    let o = entry(name)?;
    let mut operands = rest.split(',').map(str::trim);
    let dst = match o.dst() {
        Some(file) => register(operands.next()?, if file == 'm' { 's' } else { file })?,
        None => 0,
    };
    Some(Inst { op: o.name, dst, src: operands.map(source).collect::<Option<_>>()? })
}

type Lines<'a> = std::iter::Peekable<std::iter::Enumerate<std::str::Lines<'a>>>;

/// The statements up to the `}` that ends their list (the end of the text
/// where not `inner`), and whether that line opens an `else`.
fn block(lines: &mut Lines, inner: bool) -> Result<(Vec<Stmt>, bool), String> {
    let mut out = Vec::new();
    while let Some((at, line)) = lines.next() {
        let line = line.split('#').next().unwrap_or("").trim();
        let fail = || format!("line {}: not a statement: {line}", at + 1);
        if line.is_empty() {
            continue;
        }
        if inner && (line == "}" || line == "} else {") {
            return Ok((out, line != "}"));
        }
        let Some(head) = line.strip_suffix(" {") else {
            let (word, rest) = line.split_once(' ').ok_or_else(fail)?;
            let operands: Vec<&str> = rest.split(',').map(str::trim).collect();
            out.push(match (word, &operands[..]) {
                ("load", [dst, index, column]) => {
                    let (dst, index, column) = (register(dst, 'v'), register(index, 'v'), column.parse().ok());
                    Stmt::Load { dst: dst.ok_or_else(fail)?, index: index.ok_or_else(fail)?, column: column.ok_or_else(fail)? }
                }
                ("reload", [dst]) => Stmt::Reload { dst: register(dst, 'v').ok_or_else(fail)? },
                ("uniform", [dst, column, index]) => {
                    let (dst, column, index) = (register(dst, 's'), column.parse().ok(), index.parse().ok());
                    Stmt::Uniform { dst: dst.ok_or_else(fail)?, column: column.ok_or_else(fail)?, index: index.ok_or_else(fail)? }
                }
                ("store", [src, column]) => Stmt::Store { src: source(src).ok_or_else(fail)?, column: column.parse().map_err(|_| fail())? },
                ("break", _) => Stmt::Break(instruction(rest).ok_or_else(fail)?),
                _ => Stmt::Op(instruction(line).ok_or_else(fail)?),
            });
            continue;
        };
        let (word, rest) = head.split_once(' ').ok_or_else(fail)?;
        let (then, more) = block(lines, true)?;
        let els = if more { Some(block(lines, true)?.0) } else { None };
        let shape = WORDS.iter().find(|w| w.0 == word).map(|w| w.1);
        if els.is_some() && shape.is_none() && word != "branch" {
            return Err(fail());
        }
        out.push(match word {
            _ if shape.is_some() => Stmt::If { cmp: instruction(rest).ok_or_else(fail)?, shape: shape.expect("checked"), then, els },
            "branch" => Stmt::Branch { cmp: instruction(rest).ok_or_else(fail)?, then, els: els.unwrap_or_default() },
            "repeat" => Stmt::Repeat { trips: number(rest).ok_or_else(fail)?, body: then },
            "while" | "loop" => {
                let (count, mask) = rest.split_once(" & ").ok_or_else(fail)?;
                Stmt::While { count: register(count, 'v').ok_or_else(fail)?, mask: number(mask).ok_or_else(fail)?, last: word == "loop", body: then }
            }
            _ => return Err(fail()),
        });
    }
    if inner {
        return Err("a list that is not closed".into());
    }
    Ok((out, false))
}

mod tests {
    use super::*;
    use crate::emit::difftest::r#gen::generate;

    #[test]
    fn a_program_comes_back_from_its_text() {
        for seed in 0..300 {
            let mut case = generate(seed);
            if seed % 3 == 0 {
                case.threads = 2;
                case.input = Some(Input { constants: [1, 0x7FC0_0000, 3, 0xFFFF_FFFF], lanes: vec![[0, 65, 0x8000_0000], [7, 8, 9]] });
            }
            let file = File { notes: vec!["a note".into()], seed: Some(seed), passes: (seed % 2 == 0).then_some(4), verdict: "disagree: v4, as found".into(), case };
            let text = file.print();
            assert_eq!(File::parse(&text).as_ref(), Ok(&file), "{text}");
        }
    }

    #[test]
    fn what_is_no_program_is_refused() {
        let refused = |body: &str| File::parse(body).unwrap_err();
        assert!(refused("v_add_f32 v9, v1, v2").contains("gen.rs"));
        assert!(refused("s_add_u32 s16, v1, 1").contains("gen.rs"));
        assert!(refused("break v_cmp_eq_u32 v1, v2").contains("gen.rs"));
        assert!(refused("repeat 70000 {\nreload v1\n}").contains("gen.rs"));
        assert!(refused("v_sqrt_f32 v1, v2").contains("line 1"));
        assert!(refused("repeat 2 {\nreload v1").contains("not closed"));
        assert!(refused("threads 2\nconstants 0 0 0 0\nlane 0 0 0\nreload v1").contains("1 lanes"));
    }
}
