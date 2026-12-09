//! Translation validation of straight-line console code, one thread: the module the
//! shipped translator makes of a body (`harness::Built::translate`), read symbolically by
//! `difftest/dxil_smt.rs` on the host model of [`super::smt_fp`], against the table's
//! entries of the body's instructions in one lane under a MODE ([`console`]), for every
//! value of the thread's inputs. No formula is copied from `lower.rs`: the host side is
//! the emitted DXIL itself.
//!
//! Both sides are also run on numbers and held against the interpreters of the tests
//! ([`against_the_interpreters`]): the reading of the module against `difftest/dxil.rs`,
//! the console side against `difftest/console.rs`.

use std::collections::HashMap;
use std::time::Duration;

use crate::emit::HostShader;
use crate::emit::bitcode::Module;
use crate::emit::bitcode::interp::smt::stores;
use crate::gfx10::Operand;

use super::harness::{self, Built, INPUT, OUTPUT, THREADS, World};
use super::interp::inline;
use super::smt::{Answer, Query, Solver, Verdict, hex};
use super::smt_expr::{Mode, Words, in_lane};
use super::smt_fp::{Host, Profile};
use super::spec::{Dst, bind};

/// The input dword of `column` (`v1` to `v3`) of thread `lane`.
fn input(lane: u32, column: usize) -> usize {
    column * THREADS as usize + lane as usize
}

fn decode(body: &[u32]) -> Vec<crate::gfx10::Instruction> {
    let mut all = body.to_vec();
    all.push(super::enc::sopp("s_endpgm", 0));
    let mut insts = crate::gfx10::decode(&super::enc::bytes(&all)).expect("console code");
    insts.pop();
    insts
}

/// What the console's straight-line `body` leaves in `v8` to `v11` of a lane whose `v1`
/// to `v3` are `inputs`, each as a word and as a float: every instruction is its table
/// entry in one lane, under `mode`.
pub fn console(q: &mut Query, mode: Mode, body: &[u32], inputs: &[String; 3]) -> Result<[(String, String); 4], String> {
    let mut regs: HashMap<u8, (String, String)> = HashMap::new();
    for (k, x) in inputs.iter().enumerate() {
        regs.insert(1 + k as u8, (x.clone(), format!("(f {x})")));
    }
    for r in 8..12 {
        regs.insert(r, (hex(0), "(f #x00000000)".into()));
    }
    for inst in decode(body) {
        let b = bind(&inst, false).map_err(|why| format!("{}: {why}", inst.name().unwrap_or("?")))?;
        let word = |op: &Operand| match *op {
            Operand::Vector { reg, .. } => regs.get(&reg).map(|w| w.0.clone()).ok_or_else(|| format!("v{reg} is read before it is written")),
            Operand::Const(c) => Ok(hex(inline(c))),
            Operand::Literal(x) => Ok(hex(x)),
            other => Err(format!("{other:?} is no lane value")),
        };
        let mut src = b.src.iter().map(word).collect::<Result<Vec<_>, _>>()?;
        let Some(Operand::Vector { reg, .. }) = b.dst else { return Err(format!("{}: a destination that is no VGPR", b.entry.name)) };
        src.push(regs.get(&reg).map_or_else(|| hex(0), |w| w.0.clone()));
        let [write] = &b.entry.writes[..] else { return Err(format!("{} writes more than its VGPR", b.entry.name)) };
        if write.dst != Dst::Operand(0) {
            return Err(format!("{} writes beside its VGPR", b.entry.name));
        }
        let value = in_lane(&write.value, src.len() - 1);
        let mut words = Words::new(q, mode, src);
        let (w, x) = (words.word(&value)?, words.float(&value)?);
        let w = q.bind("v", "(_ BitVec 32)", &w);
        regs.insert(reg, (w, x));
    }
    Ok(std::array::from_fn(|k| regs[&(8 + k as u8)].clone()))
}

/// The four dwords thread `lane` of `module` stores as `v8` to `v11`, run
/// `against` the host of the harness but for the thread's input dwords, `inputs`.
pub fn host(module: &Module, against: &crate::emit::bitcode::interp::Host, h: &mut Host, lane: u32, inputs: &[String; 3]) -> Result<[String; 4], String> {
    let word = |k: usize| (0..3).find(|&c| input(lane, c) == k).map(|c| inputs[c].clone());
    let stored = stores(module, against, lane, INPUT, &word, h)?;
    let column = |c: usize| stored.iter().rev().find(|(b, k, _)| *b == OUTPUT && *k == input(lane, c)).map(|(_, _, t)| t.clone());
    let out: Vec<String> = (0..4).map(column).collect::<Option<_>>().ok_or("a column is not stored")?;
    Ok(out.try_into().expect("four columns"))
}

/// A body and its translation.
pub struct Program {
    pub name: String,
    pub body: Vec<u32>,
    pub module: Module,
    pub shader: HostShader,
    /// Its results are floats, compared as floats (a NaN for a NaN, its payload the
    /// host's); else words, compared bit for bit.
    pub floats: bool,
}

impl Program {
    /// `body` translated as this thread's settings have it, its results floats.
    pub fn new(name: &str, body: Vec<u32>) -> Program {
        let (module, shader, _) = Built::new(&body, false).translate();
        Program { name: name.to_string(), body, module, shader, floats: true }
    }

    /// The claim that the console's `(word, float)` is the host's `bits`, and the sort
    /// and terms of both sides.
    fn same(&self, console: &(String, String), bits: &str) -> (&'static str, String, String) {
        match self.floats {
            true => ("Float32", console.1.clone(), format!("(f {bits})")),
            false => ("(_ BitVec 32)", console.0.clone(), bits.to_string()),
        }
    }
}

/// Whether thread 0 of `p`'s translation stores what the console leaves, for every
/// input, under the console's `mode` and the host's `profile`: one question a column,
/// the first that is not proved giving the verdict.
pub fn validate(z3: &Solver, p: &Program, mode: Mode, profile: Profile) -> (Verdict, Duration) {
    let mut took = Duration::ZERO;
    for column in 0..4 {
        let (v, t) = validate_column(z3, p, mode, profile, column);
        took += t;
        if v != Verdict::Proved {
            return (v, took);
        }
    }
    (Verdict::Proved, took)
}

fn validate_column(z3: &Solver, p: &Program, mode: Mode, profile: Profile, column: usize) -> (Verdict, Duration) {
    let mut q = Query::new();
    let inputs = ["v1", "v2", "v3"].map(String::from);
    for x in &inputs {
        q.declare(x, "(_ BitVec 32)");
        q.ask(x);
    }
    let console = match console(&mut q, mode, &p.body, &inputs) {
        Ok(c) => c,
        Err(why) => return (Verdict::OutOfDomain(format!("the console side: {why}")), Duration::ZERO),
    };
    let against = harness::host(&p.shader, &harness::worlds(0).swap_remove(0), 1);
    let host = match host(&p.module, &against, &mut Host::new(&mut q, profile), 0, &inputs) {
        Ok(h) => h,
        Err(why) => return (Verdict::OutOfDomain(format!("the module: {why}")), Duration::ZERO),
    };
    let r = 8 + column;
    let (sort, c, h) = p.same(&console[column], &host[column]);
    let (c, h) = (q.define(&format!("console{r}"), sort, &c), q.define(&format!("host{r}"), sort, &h));
    q.ask(&c);
    q.ask(&h);
    let claim = format!("(= {c} {h})");
    let name = format!("{} v{r} ({}, {})", p.name, mode.name(), profile.name());
    z3.prove_abstracted(&name, q, &claim, &["v1", "v2", "v3"], &super::rules::VALUES)
}

/// Whether column `column` of `p`'s module, read, is for every input what `written` (a
/// form of `smt_fp`, written from `lower.rs`) makes of the inputs `v1` to `v3` as floats,
/// on a host whose choices are all fixed (`profile`): the written forms are the emitted
/// ones.
pub fn as_written(z3: &Solver, p: &Program, column: usize, profile: Profile, written: &dyn Fn(&mut Host, &[String]) -> String) -> (Verdict, Duration) {
    let mut q = Query::new();
    let inputs = ["v1", "v2", "v3"].map(String::from);
    for x in &inputs {
        q.declare(x, "(_ BitVec 32)");
        q.ask(x);
    }
    let against = harness::host(&p.shader, &harness::worlds(0).swap_remove(0), 1);
    let read = match host(&p.module, &against, &mut Host::new(&mut q, profile), 0, &inputs) {
        Ok(h) => h,
        Err(why) => return (Verdict::OutOfDomain(format!("the module: {why}")), Duration::ZERO),
    };
    let floats = inputs.map(|x| format!("(f {x})"));
    let written = written(&mut Host::new(&mut q, profile), &floats);
    let (r, w) = (q.define("read", "Float32", &format!("(f {})", read[column])), q.define("written", "Float32", &written));
    q.ask(&r);
    q.ask(&w);
    z3.prove_abstracted(&format!("{} v{} as written ({})", p.name, 8 + column, profile.name()), q, "(= read written)", &["v1", "v2", "v3"], &super::rules::VALUES)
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
/// other.
pub fn against_the_interpreters(z3: &Solver, p: &Program, worlds: &[World], with_console: bool) -> Result<usize, String> {
    let mut compared = 0;
    for (round, world) in worlds.iter().enumerate() {
        let run = harness::run_host(&p.module, &p.shader, world, 64);
        let mut q = Query::new();
        let mut read = Vec::new();
        let mut derived = Vec::new();
        let against = harness::host(&p.shader, world, 1);
        for lane in 0..THREADS {
            let inputs = [0, 1, 2].map(|c| hex(harness::dword(&world.input, input(lane, c))));
            read.extend(host(&p.module, &against, &mut Host::new(&mut q, Profile::INTERPRETER), lane, &inputs)?);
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
                same(want, read[at], p.floats).map_err(|_| format!("{} dispatch {round} thread {lane} v{}: dxil.rs {want:#010x}, the reading {:#010x}", p.name, 8 + c, read[at]))?;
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
