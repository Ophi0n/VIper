//! Translation validation of straight-line console code, one thread: the module the
//! shipped translator makes of a body (`harness::Built::translate`), read symbolically by
//! `difftest/dxil_smt.rs` on the host model of [`super::smt_fp`], against the table's
//! entries of the body's instructions in one lane under a MODE ([`console`]), for every
//! value of the thread's inputs (`v1` to `v3`) and of the root constants (`s0` to `s3`).
//! No formula is copied from `lower.rs`: the host side is the emitted DXIL itself.
//!
//! The console side ([`Lane`]) is lane 0 of a wave32 compute dispatch whose every lane
//! runs, the lane of thread 0: its VGPRs, SGPRs and SCC are terms; of a mask (VCC, EXEC,
//! an SGPR a compare writes) it knows its own bit only, the others being other threads'.
//! What needs another lane (a mask read as a number, whether a mask holds any lane, a
//! first-lane read under an EXEC it does not fix) is out of the domain where it is read.
//!
//! Both sides are also run on numbers and held against the interpreters of the tests
//! ([`against_the_interpreters`]): the reading of the module against `difftest/dxil.rs`,
//! the console side against `difftest/console.rs`.

use std::collections::HashMap;
use std::time::Duration;

use crate::emit::bitcode::Module;
use crate::emit::bitcode::interp::smt::stores;
use crate::emit::{HostShader, UserData};
use crate::gfx10::Operand;
use crate::ir::Reg;
use crate::native::{ModeBits, RootType};

use super::harness::{self, Built, INPUT, OUTPUT, THREADS, World};
use super::interp::inline;
use super::smt::{Answer, Query, Solver, Verdict, hex};
use super::smt_expr::{Mode, Words};
use super::smt_fp::{Host, Profile};
use super::spec::{Bound, EXEC, Expr, Role, VCC, Write, bind_modified, constant_halves};
use super::types::Class;

/// The input dword of `column` (`v1` to `v3`) of thread `lane`.
fn input(lane: u32, column: usize) -> usize {
    column * THREADS as usize + lane as usize
}

/// The names of the thread's input dwords and of the root constants in a question.
pub const INPUTS: [&str; 3] = ["v1", "v2", "v3"];
pub const CONSTANTS: [&str; 4] = ["s0", "s1", "s2", "s3"];

fn decode(body: &[u32]) -> Vec<crate::gfx10::Instruction> {
    let mut all = body.to_vec();
    all.push(super::enc::sopp("s_endpgm", 0));
    let mut insts = crate::gfx10::decode(&super::enc::bytes(&all)).expect("console code");
    insts.pop();
    insts
}

/// The instructions of `body`, as the disassembler writes them.
pub fn disassembly(body: &[u32]) -> Vec<String> {
    decode(body).iter().map(|i| i.text(false)).collect()
}

/// What a console register holds in lane 0, as a question sees it.
#[derive(Debug, Clone)]
enum Held {
    /// A word, and its float where an operation made it one.
    Word(String, Option<String>),
    /// Lane 0's bit of a mask: the other lanes' bits are other threads'.
    Bit(String),
    /// What this lane cannot know, and why.
    Opaque(String),
}

fn bool_word(b: &str) -> String {
    format!("(ite {b} #x00000001 #x00000000)")
}

/// `word` named once in `q`, but a literal, which stays one (EXEC's bit is read from it).
fn named(q: &mut Query, stem: &str, word: &str) -> String {
    if literal_bit(word).is_some() { word.to_string() } else { q.bind(stem, "(_ BitVec 32)", word) }
}

/// Lane 0's bit of a word that is a literal, if it is one.
fn literal_bit(w: &str) -> Option<bool> {
    w.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).map(|x| x & 1 == 1)
}

/// The console's registers in lane 0, every instruction its table entry under `mode`.
struct Lane<'q> {
    q: &'q mut Query,
    mode: Mode,
    regs: HashMap<Reg, Held>,
    /// Another reading of an opcode than its entry: the value of its first write.
    reading: Option<&'q Reading>,
}

/// An opcode read otherwise than by its entry (`smt_fp::fused_legacy`: GFX10.3's reading
/// of the slots the decoder names after GFX10.1), and the value of its first write.
pub type Reading = (&'static str, Expr);

impl<'q> Lane<'q> {
    /// After the harness's prologue: `v1` to `v3` the inputs, `v8` to `v11` cleared, the
    /// root constants in `s0` to `s3`, the table's address in `s4`, every lane in EXEC.
    fn new(q: &'q mut Query, mode: Mode, inputs: &[String; 3], reading: Option<&'q Reading>) -> Self {
        let word = |t: String| Held::Word(t, None);
        let mut regs = HashMap::from([(Reg::V(0), word(hex(0))), (Reg::V(15), word(hex(0))), (Reg::S(4), word(hex(harness::TABLE))), (Reg::S(5), word(hex(0))), (Reg::S(EXEC), word(hex(u32::MAX)))]);
        regs.extend(inputs.iter().enumerate().map(|(k, x)| (Reg::V(1 + k as u8), word(x.clone()))));
        regs.extend((8..12).map(|r| (Reg::V(r), word(hex(0)))));
        regs.extend(CONSTANTS.iter().enumerate().map(|(k, c)| (Reg::S(k as u8), word(c.to_string()))));
        regs.insert(Reg::S(VCC), Held::Opaque("VCC before it is written".into()));
        regs.insert(Reg::Scc, Held::Opaque("SCC before it is written".into()));
        Lane { q, mode, regs, reading }
    }

    fn held(&self, r: Reg) -> Held {
        self.regs.get(&r).cloned().unwrap_or_else(|| Held::Opaque(format!("{r:?} before it is written")))
    }

    fn word(&self, r: Reg) -> Result<(String, String), String> {
        match self.held(r) {
            Held::Word(w, f) => Ok((w.clone(), f.unwrap_or_else(|| format!("(f {w})")))),
            Held::Bit(_) => Err(format!("{r:?}, a mask, read as a number: the other lanes' bits")),
            Held::Opaque(why) => Err(why),
        }
    }

    /// Lane 0's bit of a mask: `true` or `false` where it is a literal's.
    fn bit(m: &Held) -> Result<String, String> {
        match m {
            Held::Word(w, _) => Ok(literal_bit(w).map_or_else(|| format!("(= ((_ extract 0 0) {w}) #b1)"), |b| b.to_string())),
            Held::Bit(b) => Ok(b.clone()),
            Held::Opaque(why) => Err(why.clone()),
        }
    }

    fn exec(&self) -> Result<String, String> {
        Self::bit(&self.held(Reg::S(EXEC)))
    }

    fn operand(&self, op: &Operand) -> Result<String, String> {
        match *op {
            Operand::Vector { reg, .. } => self.word(Reg::V(reg)).map(|w| w.0),
            Operand::Scalar { code, .. } => self.word(Reg::S(code)).map(|w| w.0),
            Operand::Const(c) => Ok(hex(inline(c))),
            Operand::Literal(x) => Ok(hex(x)),
            ref other => Err(format!("{other:?} is no value")),
        }
    }

    fn mask_operand(&self, op: &Operand) -> Held {
        match *op {
            Operand::Scalar { code, .. } => self.held(Reg::S(code)),
            Operand::Const(c) => Held::Word(hex(inline(c)), None),
            Operand::Literal(x) => Held::Word(hex(x), None),
            ref other => Held::Opaque(format!("{other:?} as a mask")),
        }
    }

    /// The register `b`'s destination is, whose old value `Old` reads.
    fn old(b: &Bound) -> Result<Reg, String> {
        match b.dst {
            Some(Operand::Vector { reg, .. }) => Ok(Reg::V(reg)),
            Some(Operand::Scalar { code, .. }) => Ok(Reg::S(code)),
            _ => Err(format!("{} reads a destination it has not", b.entry.name)),
        }
    }

    /// The value of a mask expression of `b`.
    fn mask(&mut self, b: &Bound, e: &Expr) -> Result<Held, String> {
        Ok(match e {
            Expr::Src(k) => self.mask_operand(&b.src[*k]),
            Expr::Exec => self.held(Reg::S(EXEC)),
            Expr::Vcc => self.held(Reg::S(VCC)),
            Expr::Ballot(c) => {
                let (c, _) = self.pure(b, c)?;
                Held::Bit(format!("(and {} (distinct {c} #x00000000))", self.exec()?))
            }
            Expr::AsMask(x) => Held::Word(self.pure(b, x)?.0, None),
            Expr::Both(m, n) => match (self.mask(b, m)?, self.mask(b, n)?) {
                (Held::Word(x, _), Held::Word(y, _)) => Held::Word(format!("(bvand {x} {y})"), None),
                (x, y) => Held::Bit(format!("(and {} {})", Self::bit(&x)?, Self::bit(&y)?)),
            },
            other => return Err(format!("{other:?} as a mask")),
        })
    }

    /// `e` with every leaf that is no constant made an operand of a pure expression, its
    /// word pushed on `terms`.
    fn leaves(&mut self, b: &Bound, e: &Expr, terms: &mut Vec<String>) -> Result<Expr, String> {
        let g = |me: &mut Self, x: &Expr, terms: &mut Vec<String>| me.leaves(b, x, terms).map(Box::new);
        let term = match e {
            Expr::Src(k) if b.entry.roles[*k] == Role::Value => self.operand(&b.src[*k])?,
            Expr::Old => self.word(Self::old(b)?)?.0,
            Expr::Scc => bool_word(&Self::bit(&self.held(Reg::Scc))?),
            Expr::MaskBit(m) => {
                let m = self.mask(b, m)?;
                bool_word(&Self::bit(&m)?)
            }
            Expr::Any(m) => match self.mask(b, m)? {
                Held::Word(w, _) => bool_word(&format!("(distinct {w} #x00000000)")),
                _ => return Err("whether a mask holds any lane: the other lanes' bits".into()),
            },
            Expr::MaskWord(m) => match self.mask(b, m)? {
                Held::Word(w, _) => w,
                _ => return Err("a mask read as a number: the other lanes' bits".into()),
            },
            Expr::FirstLane(x) => match self.held(Reg::S(EXEC)) {
                Held::Word(w, _) if literal_bit(&w) == Some(true) => return self.leaves(b, x, terms),
                _ => return Err("a first-lane read under an EXEC this lane does not fix".into()),
            },
            Expr::Broadcast(x) => return self.leaves(b, x, terms),
            Expr::Imm(_) => return Ok(e.clone()),
            Expr::Un(op, a) => return Ok(Expr::Un(*op, g(self, a, terms)?)),
            Expr::Bin(op, x, y) => return Ok(Expr::Bin(*op, g(self, x, terms)?, g(self, y, terms)?)),
            Expr::Tri(op, x, y, z) => return Ok(Expr::Tri(*op, g(self, x, terms)?, g(self, y, terms)?, g(self, z, terms)?)),
            Expr::Cmp(c, n, x, y) => return Ok(Expr::Cmp(*c, *n, g(self, x, terms)?, g(self, y, terms)?)),
            Expr::Select(c, x, y) => return Ok(Expr::Select(g(self, c, terms)?, g(self, x, terms)?, g(self, y, terms)?)),
            other => return Err(format!("{other:?} read as a number")),
        };
        terms.push(term);
        Ok(Expr::Src(terms.len() - 1))
    }

    /// The word and the float of a pure expression of `b` in lane 0.
    fn pure(&mut self, b: &Bound, e: &Expr) -> Result<(String, String), String> {
        let mut terms = Vec::new();
        let e = self.leaves(b, e, &mut terms)?;
        let mut words = Words::new(self.q, self.mode, terms);
        Ok((words.word(&e)?, words.float(&e)?))
    }

    /// What write `w` of `b`, its value `value`, leaves in lane 0.
    fn write(&mut self, b: &Bound, w: &Write, value: &Expr) -> Result<Held, String> {
        match (w.class, value) {
            (Class::Lane, Expr::Masked(x)) => {
                let exec = self.exec()?;
                if exec == "false" {
                    return Ok(self.held(Self::old(b)?));
                }
                let (word, float) = self.pure(b, x)?;
                let word = named(self.q, "v", &word);
                if exec == "true" {
                    return Ok(Held::Word(word, Some(float)));
                }
                let (old, old_float) = self.word(Self::old(b)?)?;
                Ok(Held::Word(format!("(ite {exec} {word} {old})"), Some(format!("(ite {exec} {float} {old_float})"))))
            }
            (Class::Lane, _) => Err(format!("{}: a lane write not under EXEC", b.entry.name)),
            (Class::Mask, _) => self.mask(b, value),
            (Class::Flag, _) => Ok(Held::Bit(format!("(distinct {} #x00000000)", self.pure(b, value)?.0))),
            _ => {
                let (word, float) = self.pure(b, value)?;
                Ok(Held::Word(named(self.q, "s", &word), Some(float)))
            }
        }
    }

    /// Runs `inst`: every value is computed before any is written; a value this lane
    /// cannot know is kept as such, out of the domain only where it is read.
    fn step(&mut self, inst: &crate::gfx10::Instruction) -> Result<(), String> {
        let name = inst.name().unwrap_or("?");
        let (b, m) = bind_modified(inst, false).map_err(|why| format!("{name}: {why}"))?;
        let mut done = Vec::new();
        for (k, w) in b.entry.writes.iter().enumerate() {
            let value = match self.reading {
                Some((of, e)) if *of == name && k == 0 => e,
                _ => &w.value,
            };
            let held = self.write(&b, w, &constant_halves(&b, m.apply(value))).unwrap_or_else(|why| Held::Opaque(format!("{name}: {why}")));
            done.push((b.target(w), held));
        }
        for (targets, held) in done {
            for r in targets {
                self.regs.insert(r, held.clone());
            }
        }
        Ok(())
    }
}

/// What the console's straight-line `body` leaves in `v8` to `v11` of lane 0 whose `v1`
/// to `v3` are `inputs`, each as a word and as a float: every instruction is its table
/// entry in that lane, under `mode`. EXEC must hold the lane again at the end, where the
/// harness stores.
pub fn console(q: &mut Query, mode: Mode, body: &[u32], inputs: &[String; 3]) -> Result<[(String, String); 4], String> {
    read_as(q, mode, body, inputs, None)
}

/// [`console`], `reading` replacing an opcode's entry.
pub fn read_as(q: &mut Query, mode: Mode, body: &[u32], inputs: &[String; 3], reading: Option<&Reading>) -> Result<[(String, String); 4], String> {
    let mut lane = Lane::new(q, mode, inputs, reading);
    for inst in decode(body) {
        lane.step(&inst)?;
    }
    if lane.exec()? != "true" {
        return Err("the stores run under an EXEC that may not hold the lane".into());
    }
    let out: Vec<(String, String)> = (8..12).map(|r| lane.word(Reg::V(r))).collect::<Result<_, _>>()?;
    Ok(out.try_into().expect("four columns"))
}

/// Of the root constants `shader` reads from its user data, the dword of the user-data
/// buffer each is at and the constant it is (`s0` to `s3`).
pub fn constants(shader: &HostShader) -> HashMap<usize, usize> {
    shader.user_data.iter().filter(|u| u.root == RootType::Constants).map(|&UserData { index, dword, .. }| (index as usize, dword as usize)).collect()
}

/// What thread `lane` of `module` stores as `v8` to `v11`, and what the reading assumed
/// beyond the host model: run `against` the host of the harness but for the thread's
/// input dwords, `inputs`, and the root constants, `constants` (by user-data dword).
pub fn host(module: &Module, against: &crate::emit::bitcode::interp::Host, h: &mut Host, lane: u32, inputs: &[String; 3], constants: &HashMap<usize, String>) -> Result<([String; 4], Vec<String>), String> {
    let word = |buffer: usize, k: usize| match buffer {
        INPUT => (0..3).find(|&c| input(lane, c) == k).map(|c| inputs[c].clone()),
        0 => constants.get(&k).cloned(),
        _ => None,
    };
    let read = stores(module, against, lane, INPUT, &word, h)?;
    let column = |c: usize| read.stored.iter().rev().find(|(b, k, _)| *b == OUTPUT && *k == input(lane, c)).map(|(_, _, t)| t.clone());
    let out: Vec<String> = (0..4).map(column).collect::<Option<_>>().ok_or("a column is not stored")?;
    Ok((out.try_into().expect("four columns"), read.assumed))
}

/// A body and its translation.
pub struct Program {
    pub name: String,
    pub body: Vec<u32>,
    pub module: Module,
    pub shader: HostShader,
    /// Which of `v8` to `v11` are floats, compared as floats (a NaN for a NaN, its payload
    /// the host's); the others are words, compared bit for bit.
    pub floats: [bool; 4],
    /// The console read otherwise than by the table, for one opcode.
    pub reading: Option<Reading>,
}

impl Program {
    /// `body` translated as this thread's settings have it, its results floats.
    pub fn new(name: &str, body: Vec<u32>) -> Program {
        Self::under(name, body, ModeBits::TITLE)
    }

    /// The same, as a program starting with MODE's bits `mode`.
    pub fn under(name: &str, body: Vec<u32>, mode: ModeBits) -> Program {
        let (module, shader, _) = Built::under(&body, false, mode).translate();
        Program { name: name.to_string(), body, module, shader, floats: [true; 4], reading: None }
    }

    /// `body` translated with the switches `settings` (`NAME`, `VALUE`), the others unset.
    pub fn translated(name: &str, body: Vec<u32>, settings: &[(&str, &str)]) -> Program {
        let vars = |n: &str| settings.iter().find(|s| s.0 == n).map(|s| s.1.to_string());
        let options = crate::emit::Options::from_vars(vars, crate::emit::HostModel::current());
        let (module, shader, _) = crate::emit::with_options(&options, || Built::new(&body, false).translate());
        Program { name: name.to_string(), body, module, shader, floats: [true; 4], reading: None }
    }

    /// The claim that the console's `(word, float)` is the host's `bits`, and the sort
    /// and terms of both sides.
    fn same(&self, column: usize, console: &(String, String), bits: &str) -> (&'static str, String, String) {
        match self.floats[column] {
            true => ("Float32", console.1.clone(), format!("(f {bits})")),
            false => ("(_ BitVec 32)", console.0.clone(), bits.to_string()),
        }
    }

    /// The root constants of the question, by user-data dword.
    fn free_constants(&self) -> HashMap<usize, String> {
        constants(&self.shader).into_iter().map(|(at, k)| (at, CONSTANTS[k].to_string())).collect()
    }
}

/// What a validation found: the verdict, the time, the column it is of (where one was not
/// proved) and what the reading of the module assumed beyond the host model.
#[derive(Debug, Clone)]
pub struct Checked {
    pub verdict: Verdict,
    pub took: Duration,
    pub column: Option<usize>,
    pub assumed: Vec<String>,
}

/// Whether thread 0 of `p`'s translation stores what the console leaves, for every
/// input, under the console's `mode` and the host's `profile`: one question a column,
/// the first that is not proved giving the verdict.
pub fn validate(z3: &Solver, p: &Program, mode: Mode, profile: Profile) -> (Verdict, Duration) {
    let c = check(z3, p, mode, profile);
    (c.verdict, c.took)
}

/// [`validate`], after asking whether the question's assumptions hold of any input at
/// all (else every claim would hold by vacuity), with what the reading assumed.
pub fn check(z3: &Solver, p: &Program, mode: Mode, profile: Profile) -> Checked {
    let mut took = Duration::ZERO;
    let mut assumed = Vec::new();
    for column in 0..4 {
        let (q, claim, name, read) = match question(p, mode, profile, column) {
            Ok(q) => q,
            Err(why) => return Checked { verdict: Verdict::OutOfDomain(why), took, column: Some(column), assumed },
        };
        for a in read {
            if !assumed.contains(&a) {
                assumed.push(a);
            }
        }
        if column == 0 {
            // (with every input 1.0 the solver computes rather than searches: a model there
            // is a model of the assumptions)
            let mut q = q.clone();
            for x in INPUTS.iter().chain(&CONSTANTS) {
                q.assert(&format!("(= {x} #x3f800000)"));
            }
            let (answer, t) = z3.check(&format!("{name} (assumptions)"), &q);
            took += t;
            let vacuous = match answer {
                Answer::Sat(_) => None,
                Answer::Unsat => Some(Verdict::OutOfDomain("the question's assumptions never hold: true by vacuity".into())),
                Answer::Unknown(why) => Some(Verdict::Unknown(format!("whether the question's assumptions hold: {why}"))),
            };
            if let Some(verdict) = vacuous {
                return Checked { verdict, took, column: Some(column), assumed };
            }
        }
        let Some(claim) = claim else { continue };
        let (verdict, t) = z3.prove_abstracted(&name, q, &claim, &[INPUTS.as_slice(), CONSTANTS.as_slice()].concat(), &super::rules::VALUES);
        took += t;
        if verdict != Verdict::Proved {
            return Checked { verdict, took, column: Some(column), assumed };
        }
    }
    Checked { verdict: Verdict::Proved, took, column: None, assumed }
}

/// The claim of column `column` of `p` where the inputs are `fixed` (names of [`INPUTS`]
/// and [`CONSTANTS`] with their words): a counterexample kept in the corpus is one still.
pub fn at_inputs(z3: &Solver, p: &Program, mode: Mode, profile: Profile, column: usize, fixed: &[(String, u32)]) -> Verdict {
    let (mut q, claim, name, _) = match question(p, mode, profile, column) {
        Ok(q) => q,
        Err(why) => return Verdict::OutOfDomain(why),
    };
    for (n, x) in fixed {
        q.assert(&format!("(= {n} {})", hex(*x)));
    }
    claim.map_or(Verdict::Proved, |c| z3.prove(&format!("{name} at its counterexample"), q, &c).0)
}

/// The question of column `column`: the query, the claim (`None` where both sides are the
/// same term), its name, and what the reading assumed.
fn question(p: &Program, mode: Mode, profile: Profile, column: usize) -> Result<(Query, Option<String>, String, Vec<String>), String> {
    let mut q = Query::new();
    for x in INPUTS.iter().chain(&CONSTANTS) {
        q.declare(x, "(_ BitVec 32)");
        q.ask(x);
    }
    let inputs = INPUTS.map(String::from);
    let console = read_as(&mut q, mode, &p.body, &inputs, p.reading.as_ref()).map_err(|why| format!("the console side: {why}"))?;
    let against = harness::host(&p.shader, &harness::worlds(0).swap_remove(0), 1);
    let (host, assumed) = host(&p.module, &against, &mut Host::new(&mut q, profile), 0, &inputs, &p.free_constants()).map_err(|why| format!("the module: {why}"))?;
    let r = 8 + column;
    let (sort, c, h) = p.same(column, &console[column], &host[column]);
    let name = format!("{} v{r} ({}, {})", p.name, mode.name(), profile.name());
    if c == h {
        return Ok((q, None, name, assumed));
    }
    let (c, h) = (q.define(&format!("console{r}"), sort, &c), q.define(&format!("host{r}"), sort, &h));
    q.ask(&c);
    q.ask(&h);
    Ok((q, Some(format!("(= {c} {h})")), name, assumed))
}

/// Whether column `column` of `p`'s module, read, is for every input what `written` (a
/// form of `smt_fp`, written from `lower.rs`) makes of the inputs `v1` to `v3` as floats,
/// on a host whose choices are all fixed (`profile`): the written forms are the emitted
/// ones.
pub fn as_written(z3: &Solver, p: &Program, column: usize, profile: Profile, written: &dyn Fn(&mut Host, &[String]) -> String) -> (Verdict, Duration) {
    let mut q = Query::new();
    let inputs = INPUTS.map(String::from);
    for x in &inputs {
        q.declare(x, "(_ BitVec 32)");
        q.ask(x);
    }
    let world = harness::worlds(0).swap_remove(0);
    let against = harness::host(&p.shader, &world, 1);
    let fixed: HashMap<usize, String> = constants(&p.shader).into_iter().map(|(at, k)| (at, hex(world.constants[k]))).collect();
    let read = match host(&p.module, &against, &mut Host::new(&mut q, profile), 0, &inputs, &fixed) {
        Ok((h, _)) => h,
        Err(why) => return (Verdict::OutOfDomain(format!("the module: {why}")), Duration::ZERO),
    };
    let floats = inputs.map(|x| format!("(f {x})"));
    let written = written(&mut Host::new(&mut q, profile), &floats);
    let (r, w) = (q.define("read", "Float32", &format!("(f {})", read[column])), q.define("written", "Float32", &written));
    q.ask(&r);
    q.ask(&w);
    z3.prove_abstracted(&format!("{} v{} as written ({})", p.name, 8 + column, profile.name()), q, "(= read written)", &INPUTS, &super::rules::VALUES)
}

/// The words `terms` are, by the solver, in order.
fn values(z3: &Solver, name: &str, mut q: Query, terms: &[String]) -> Result<Vec<u32>, String> {
    for (i, t) in terms.iter().enumerate() {
        let r = q.define(&format!("r{i}"), "(_ BitVec 32)", t);
        q.ask(&r);
    }
    let Answer::Sat(values) = z3.check(name, &q).0 else { return Err(format!("{name}: no values")) };
    let of: HashMap<String, u32> = values.into_iter().map(|(n, v)| (n, v.word())).collect();
    Ok((0..terms.len()).map(|i| of[&format!("r{i}")]).collect())
}

/// Of each of `worlds`, what every thread stores by `difftest/dxil.rs` and by the reading
/// of the module on numbers (host profile [`Profile::INTERPRETER`]), and what the
/// console leaves by `difftest/console.rs` (where `console` holds) and by the table's
/// entries: the same words (of floats, a NaN for a NaN where a host's NaN is read), or
/// the first thread and column that differ. Gives the number of values held against each
/// other. Thread 0's lane alone is the console side's: the other threads are run as the
/// first lane of a wave of their own, which holds for code that reads no other lane.
pub fn against_the_interpreters(z3: &Solver, p: &Program, worlds: &[World], with_console: bool) -> Result<usize, String> {
    let mut compared = 0;
    for (round, world) in worlds.iter().enumerate() {
        let run = harness::run_host(&p.module, &p.shader, world, 64);
        let mut q = Query::new();
        let mut read = Vec::new();
        let mut derived = Vec::new();
        let against = harness::host(&p.shader, world, 1);
        let fixed: HashMap<usize, String> = constants(&p.shader).into_iter().map(|(at, k)| (at, hex(world.constants[k]))).collect();
        for (k, c) in CONSTANTS.iter().enumerate() {
            q.define(c, "(_ BitVec 32)", &hex(world.constants[k]));
        }
        for lane in 0..THREADS {
            let inputs = [0, 1, 2].map(|c| hex(harness::dword(&world.input, input(lane, c))));
            read.extend(host(&p.module, &against, &mut Host::new(&mut q, Profile::INTERPRETER), lane, &inputs, &fixed)?.0);
            if with_console {
                derived.extend(console(&mut q, Mode::SPEC, &p.body, &inputs)?.map(|(word, _)| word));
            }
        }
        let both = values(z3, &format!("{} dispatch {round}", p.name), q, &[read, derived].concat())?;
        let (read, derived) = both.split_at(4 * THREADS as usize);
        let console = with_console.then(|| harness::run_console(&p.body, false, world));
        for lane in 0..THREADS {
            for c in 0..4 {
                let at = (4 * lane) as usize + c;
                let want = harness::dword(&run.output, input(lane, c));
                same(want, read[at], p.floats[c]).map_err(|_| format!("{} dispatch {round} thread {lane} v{}: dxil.rs {want:#010x}, the reading {:#010x}", p.name, 8 + c, read[at]))?;
                compared += 1;
                let Some(console) = &console else { continue };
                let want = harness::dword(&console.output, input(lane, c));
                same(want, derived[at], false).map_err(|_| format!("{} dispatch {round} thread {lane} v{}: console.rs {want:#010x}, the table {:#010x}", p.name, 8 + c, derived[at]))?;
                compared += 1;
            }
        }
    }
    Ok(compared)
}

fn same(want: u32, got: u32, floats: bool) -> Result<(), ()> {
    let nan = |x: u32| f32::from_bits(x).is_nan();
    if want == got || floats && nan(want) && nan(got) { Ok(()) } else { Err(()) }
}
