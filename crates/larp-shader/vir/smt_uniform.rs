//! Uniformity of straight-line console code by self-composition: the program run by the
//! table's entries in several lanes at once, in two waves, with the same root parameters
//! and every other input free in each lane or wave. A value is one number for every
//! invocation of the dispatch where the solver finds no inputs that give two lanes of
//! invocations different ones ([`uniform`]). Questions of bit-vectors and unknown functions, no
//! quantifier.
//!
//! Each wave holds its threads in its first lanes (a compute dispatch), one lane of the
//! model among them at a free index, and one more lane for each first-lane read, at the first index its wave's EXEC then holds (lane 0 where it
//! holds none): the read is that lane's value. Two lanes of a wave at one index are one
//! lane (their free values agree). What no entry describes writes a free value; a lane's
//! bit of a mask is at its own index; a ballot is a free mask of its wave with each lane's
//! bit; a load reads one unknown function of its address in every lane where the region's
//! precondition is declared, one each else. Held against `scalar.rs` by
//! [`against_scalar`].

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::gfx10::Operand;
use crate::ir::{Inst, Reg, Value};
use crate::native::RootType;
use crate::resource::{CODE, MEMORY, Site};

use super::harness::Built;
use super::interp::inline;
use super::smt::{Answer, Query, Solver, Verdict, hex};
use super::smt_expr::{Mode, Words};
use super::spec::{Bound, Expr, Precondition, Region, Role, VCC, bind, regs};

const EXEC: Reg = Reg::S(126);
const WAVES: usize = 2;

struct Lane {
    wave: usize,
    index: String,
}

struct Run<'a> {
    b: &'a Built,
    holds: &'a [Precondition],
    q: Query,
    lanes: Vec<Lane>,
    /// Per lane: whether it holds an invocation (its wave's threads are its first lanes).
    invocation: Vec<String>,
    /// The lane of each (first-lane read's instruction, wave).
    witness: HashMap<(usize, usize), usize>,
    state: HashMap<Reg, Vec<String>>,
    /// Per value written by a described instruction: its term in each lane.
    values: Vec<(Value, String, Vec<String>)>,
    ballots: HashMap<(usize, usize), String>,
    functions: HashSet<String>,
}

fn first_lane_read(e: &Expr) -> bool {
    let mut found = false;
    e.walk(&mut |x| found |= matches!(x, Expr::FirstLane(_)));
    found
}

/// Each value the described instructions of `b` write, with its verdict: proved one
/// number for every invocation, or refuted with lanes that differ.
pub fn uniform(z3: &Solver, b: &Built, holds: &[Precondition]) -> Result<Vec<(Value, String, Verdict, Duration)>, String> {
    let [block] = &b.p.blocks[..] else { return Err(format!("{} blocks: straight-line code only", b.p.blocks.len())) };
    let mut run = Run { b, holds, q: Query::new(), lanes: Vec::new(), invocation: Vec::new(), witness: HashMap::new(), state: HashMap::new(), values: Vec::new(), ballots: HashMap::new(), functions: HashSet::new() };
    run.lanes(&block.insts);
    run.inputs();
    for (i, inst) in block.insts.iter().enumerate() {
        run.step(i, inst)?;
    }
    if !matches!(z3.check("the model's lanes (applicability)", &run.q).0, Answer::Sat(_)) {
        return Err("the model's constraints never hold: every claim would be true by vacuity".into());
    }
    let mut out = Vec::new();
    for (value, what, lanes) in &run.values {
        let mut q = run.q.clone();
        for (l, term) in lanes.iter().enumerate() {
            q.define(&format!("lane{l}"), "(_ BitVec 32)", term);
            q.ask(&format!("lane{l}"));
        }
        let same: Vec<String> = (1..lanes.len()).map(|l| format!("(=> {} (= lane0 lane{l}))", run.invocation[l])).collect();
        let claim = format!("(and {})", same.join(" "));
        let (abstracted, first) = z3.prove(&format!("{what} (operations unknown)"), q.uninterpreted(&["add", "sub", "mul", "fma"]), &claim);
        let (v, took) = if abstracted == Verdict::Proved { (abstracted, first) } else { z3.prove(what, q, &claim) };
        out.push((*value, what.clone(), v, took));
    }
    Ok(out)
}

impl Run<'_> {
    fn fresh(&mut self, stem: &str) -> String {
        self.q.fresh(stem, "(_ BitVec 32)")
    }

    fn bit(word: &str, index: &str) -> String {
        format!("((_ extract 0 0) (bvlshr {word} {index}))")
    }

    /// One lane a wave active at the start, and one a wave for each first-lane read.
    fn lanes(&mut self, insts: &[Inst]) {
        for wave in 0..WAVES {
            let index = self.fresh("index");
            self.lanes.push(Lane { wave, index });
        }
        for (i, inst) in insts.iter().enumerate() {
            let Ok(b) = bind(&inst.machine, self.b.p.wave64) else { continue };
            if !b.entry.writes.iter().any(|w| first_lane_read(&w.value)) {
                continue;
            }
            for wave in 0..WAVES {
                let index = self.fresh("index");
                self.witness.insert((i, wave), self.lanes.len());
                self.lanes.push(Lane { wave, index });
            }
        }
        for lane in &self.lanes {
            self.q.assert(&format!("(bvult {} #x00000020)", lane.index));
        }
    }

    /// A free value of each lane; two lanes of a wave at one index have one.
    fn lane_fresh(&mut self, stem: &str) -> Vec<String> {
        let terms: Vec<String> = self.lanes.iter().map(|_| self.q.fresh(stem, "(_ BitVec 32)")).collect();
        for i in 0..self.lanes.len() {
            for j in i + 1..self.lanes.len() {
                if self.lanes[i].wave == self.lanes[j].wave {
                    self.q.assert(&format!("(=> (= {} {}) (= {} {}))", self.lanes[i].index, self.lanes[j].index, terms[i], terms[j]));
                }
            }
        }
        terms
    }

    /// A free value of each wave.
    fn wave_fresh(&mut self, stem: &str) -> Vec<String> {
        let waves: Vec<String> = (0..WAVES).map(|_| self.fresh(stem)).collect();
        self.lanes.iter().map(|l| waves[l.wave].clone()).collect()
    }

    /// The program's inputs: root parameters the same in every lane, other SGPRs one per
    /// wave, VGPRs one per lane; each wave's EXEC holds its first lanes.
    fn inputs(&mut self) {
        let root = |param: usize| matches!(self.b.native.layout.get(param).map(|r| r.root), Some(RootType::Constants | RootType::Descriptor | RootType::Table | RootType::ResourceHeap | RootType::SamplerHeap));
        let params: HashSet<Value> = self.b.res.params.iter().filter(|x| root(x.1)).map(|x| x.0).collect();
        for &(reg, value) in &self.b.p.inputs {
            let terms = match reg {
                _ if params.contains(&value) => {
                    let r = self.fresh("root");
                    vec![r; self.lanes.len()]
                }
                Reg::V(_) => self.lane_fresh("lane"),
                _ => self.wave_fresh("wave"),
            };
            self.state.insert(reg, terms);
        }
        let threads = self.wave_fresh("threads");
        for (lane, n) in self.lanes.iter().zip(&threads) {
            self.q.assert(&format!("(and (bvuge {n} #x00000001) (bvule {n} #x00000020))"));
            self.invocation.push(format!("(bvult {} {n})", lane.index));
        }
        for wave in 0..WAVES {
            self.q.assert(&self.invocation[wave].clone());
        }
        let exec = threads.iter().map(|n| format!("(bvsub (bvshl #x00000001 {n}) #x00000001)")).collect();
        self.state.insert(EXEC, exec);
    }

    fn reg(&mut self, reg: Reg, lane: usize) -> String {
        if !self.state.contains_key(&reg) {
            let terms = if matches!(reg, Reg::V(_)) { self.lane_fresh("unset") } else { self.wave_fresh("unset") };
            self.state.insert(reg, terms);
        }
        self.state[&reg][lane].clone()
    }

    fn step(&mut self, i: usize, inst: &Inst) -> Result<(), String> {
        let Ok(b) = bind(&inst.machine, self.b.p.wave64) else {
            for &(reg, _) in &inst.writes {
                let terms = if matches!(reg, Reg::V(_)) { self.lane_fresh("undescribed") } else { self.wave_fresh("undescribed") };
                self.state.insert(reg, terms);
            }
            return Ok(());
        };
        self.ballots.clear();
        let mut written = Vec::new();
        for w in &b.entry.writes {
            let targets = b.target(w);
            let lanes: Vec<String> = (0..self.lanes.len()).map(|l| self.eval(&b, (0, i), &w.value, l, targets.first().copied())).collect::<Result<_, _>>()?;
            for (k, reg) in targets.into_iter().enumerate() {
                let terms: Vec<String> = lanes
                    .iter()
                    .map(|t| match reg {
                        Reg::Scc => format!("(ite (= {t} #x00000000) #x00000000 #x00000001)"),
                        _ if k == 0 => t.clone(),
                        _ => hex(0),
                    })
                    .map(|t| self.q.bind("u", "(_ BitVec 32)", &t))
                    .collect();
                written.push((reg, terms));
            }
        }
        for (reg, terms) in written {
            if let Some(&(_, value)) = inst.writes.iter().find(|(r, _)| *r == reg) {
                self.values.push((value, format!("{} writes {reg:?}", inst.name()), terms.clone()));
            }
            self.state.insert(reg, terms);
        }
        Ok(())
    }

    fn operand(&mut self, op: &Operand, role: Role, lane: usize) -> Result<String, String> {
        Ok(match *op {
            Operand::Const(c) => hex(inline(c)),
            Operand::Literal(x) => hex(x),
            Operand::Vector { reg, .. } => self.reg(Reg::V(reg), lane),
            Operand::Scalar { .. } if role == Role::Value || role == Role::Mask => match regs(op).first() {
                Some(&r) => self.reg(r, lane),
                None => hex(0),
            },
            _ => return Err(format!("{op:?} read as a {role:?}")),
        })
    }

    fn active(&mut self, lane: usize) -> String {
        let exec = self.reg(EXEC, lane);
        format!("(= {} #b1)", Self::bit(&exec, &self.lanes[lane].index))
    }

    /// The term of `e` in `lane`, `site` the instruction's, `dst` the register it writes.
    fn eval(&mut self, b: &Bound, site: Site, e: &Expr, lane: usize, dst: Option<Reg>) -> Result<String, String> {
        let sub = |r: &mut Self, x: &Expr| r.eval(b, site, x, lane, dst);
        let old = |r: &mut Self| dst.map_or_else(|| hex(0), |d| r.reg(d, lane));
        Ok(match e {
            Expr::Src(k) => self.operand(&b.src[*k], b.entry.roles[*k], lane)?,
            Expr::Old => old(self),
            Expr::Scc => self.reg(Reg::Scc, lane),
            Expr::Vcc => self.reg(Reg::S(VCC), lane),
            Expr::Exec => self.reg(EXEC, lane),
            Expr::Imm(x) => hex(*x),
            Expr::Masked(x) => {
                let (value, old, active) = (sub(self, x)?, old(self), self.active(lane));
                format!("(ite {active} {value} {old})")
            }
            Expr::Broadcast(x) | Expr::AsMask(x) | Expr::MaskWord(x) => sub(self, x)?,
            Expr::MaskBit(m) => format!("(bvand (bvlshr {} {}) #x00000001)", sub(self, m)?, self.lanes[lane].index),
            Expr::Any(m) => format!("(ite (= {} #x00000000) #x00000000 #x00000001)", sub(self, m)?),
            Expr::Both(m, n) => format!("(bvand {} {})", sub(self, m)?, sub(self, n)?),
            Expr::FirstLane(x) => {
                let reader = self.witness[&(site.1, self.lanes[lane].wave)];
                let (exec, i) = (self.reg(EXEC, reader), self.lanes[reader].index.clone());
                self.q.assert(&format!("(ite (= {exec} #x00000000) (= {i} #x00000000) (and (= {} #b1) (= (bvand {exec} (bvsub (bvshl #x00000001 {i}) #x00000001)) #x00000000)))", Self::bit(&exec, &i)));
                self.eval(b, site, x, reader, dst)?
            }
            Expr::Ballot(c) => {
                let wave = self.lanes[lane].wave;
                let key = (wave, c.as_ref() as *const Expr as usize);
                if let Some(mask) = self.ballots.get(&key) {
                    return Ok(mask.clone());
                }
                let mask = self.fresh("ballot");
                let lanes: Vec<usize> = (0..self.lanes.len()).filter(|&l| self.lanes[l].wave == wave).collect();
                for l in lanes {
                    let (holds, exec, active) = (self.eval(b, site, c, l, dst)?, self.reg(EXEC, l), self.active(l));
                    let bit = Self::bit(&mask, &self.lanes[l].index);
                    self.q.assert(&format!("(and (= (bvand {mask} (bvnot {exec})) #x00000000) (= {bit} (ite (and {active} (distinct {holds} #x00000000)) #b1 #b0)))"));
                }
                self.ballots.insert(key, mask.clone());
                mask
            }
            Expr::Load(region, k) => self.load(b, site, *region, *k, lane)?,
            Expr::Un(op, a) => {
                let a = sub(self, a)?;
                self.pure(&Expr::Un(*op, Box::new(Expr::Src(0))), vec![a])?
            }
            Expr::Bin(op, a, c) => {
                let (a, c) = (sub(self, a)?, sub(self, c)?);
                self.pure(&Expr::Bin(*op, Box::new(Expr::Src(0)), Box::new(Expr::Src(1))), vec![a, c])?
            }
            Expr::Tri(op, a, c, d) => {
                let (a, c, d) = (sub(self, a)?, sub(self, c)?, sub(self, d)?);
                self.pure(&Expr::Tri(*op, Box::new(Expr::Src(0)), Box::new(Expr::Src(1)), Box::new(Expr::Src(2))), vec![a, c, d])?
            }
            Expr::Cmp(cond, num, a, c) => {
                let (a, c) = (sub(self, a)?, sub(self, c)?);
                self.pure(&Expr::Cmp(*cond, *num, Box::new(Expr::Src(0)), Box::new(Expr::Src(1))), vec![a, c])?
            }
            Expr::Select(c, t, f) => format!("(ite (distinct {} #x00000000) {} {})", sub(self, c)?, sub(self, t)?, sub(self, f)?),
        })
    }

    fn pure(&mut self, e: &Expr, src: Vec<String>) -> Result<String, String> {
        Words::new(&mut self.q, Mode::SPEC, src).word(e)
    }

    /// A load: one unknown function of the address in every lane where the region's
    /// precondition holds (as resource tracking names the region, `tests.rs` `prove`).
    fn load(&mut self, b: &Bound, site: Site, region: Region, k: u8, lane: usize) -> Result<String, String> {
        let region = match region {
            Region::ByAddress => self.region(site),
            other => other,
        };
        let shared = region.precondition().is_none_or(|p| self.holds.contains(&p));
        let name = if shared { format!("load.{region:?}") } else { format!("load.{region:?}.{lane}") };
        let function = format!("|{name}.{k}.{}.{}|", site.0, site.1);
        if self.functions.insert(function.clone()) {
            self.q.declare_fun(&function, &["(_ BitVec 32)"; 5], "(_ BitVec 32)");
        }
        let base = regs(&b.src[0]);
        let mut args: Vec<String> = (0..4).map(|d| base.get(d).map_or_else(|| hex(0), |&r| self.reg(r, lane))).collect();
        args.push(self.operand(&b.src[1], Role::Value, lane)?);
        Ok(format!("({function} {})", args.join(" ")))
    }

    fn region(&self, site: Site) -> Region {
        let scalar: HashMap<Site, usize> = self.b.res.scalar.iter().map(|(s, a)| (*s, a.param)).collect();
        match scalar.get(&site) {
            Some(&CODE) => Region::Code,
            Some(&MEMORY) => Region::TitleMemory,
            Some(&param) => match self.b.native.layout.get(param).map(|r| r.root) {
                Some(RootType::Table | RootType::ResourceHeap | RootType::SamplerHeap) => Region::Table,
                Some(_) => Region::Buffer,
                None => Region::ByAddress,
            },
            None => Region::ByAddress,
        }
    }
}

/// Where the self-composition and `scalar.rs` differ on `b`: a value `scalar.rs` proves
/// that the solver refutes (an unsound rule), and one the solver proves that `scalar.rs`
/// does not (a rule that could prove more). Every value both decide alike is counted.
pub fn against_scalar(z3: &Solver, b: &Built, holds: &[Precondition]) -> Result<(usize, Vec<String>, Vec<String>), String> {
    let scalar = crate::emit::scalar::classes(&b.p, &b.st, &b.res, &b.native.layout).uniform;
    let (mut same, mut unsound, mut more) = (0, Vec::new(), Vec::new());
    for (value, what, verdict, _) in uniform(z3, b, holds)? {
        match (scalar.contains(&value), &verdict) {
            (true, Verdict::Proved) | (false, Verdict::Refuted(_)) => same += 1,
            (true, _) => unsound.push(format!("{what}: scalar.rs uniform, the solver {verdict}")),
            (false, Verdict::Proved) => more.push(format!("{what}: uniform, which scalar.rs does not prove")),
            (false, other) => return Err(format!("{what}: {other}")),
        }
    }
    Ok((same, unsound, more))
}
