//! The translator's stages one at a time, for the benches (`benches/`): console compute
//! programs of a chosen shape and size, and each stage of their translation alone.
//!
//! Mounted in `emit` under the `lab` feature and outside test builds, as `difftest` is
//! under `cfg(test)`: from there it reaches the private analyses. This file and the
//! generator it mounts (`difftest/gen.rs`, `difftest/asm.rs`) lie outside `src`, so the
//! translator's source digest does not see them; the mount line itself is part of it.

#[path = "../difftest/asm.rs"]
#[allow(dead_code)]
mod asm;
#[path = "../difftest/gen.rs"]
#[allow(dead_code, unused_imports)]
mod r#gen;

/// The spec generator's pool is the tests' own (`difftest/pool.rs`, built from the vir
/// table, which only test builds have): the benches draw the classic shapes, so it is empty.
#[allow(dead_code)]
mod pool {
    use super::r#gen::Op;

    pub(super) struct Template {
        pub op: &'static Op,
        pub weight: u32,
        pub specials: Vec<u32>,
    }

    pub(super) struct Pool {
        pub vector: Vec<Template>,
        pub scalar: Vec<Template>,
        pub compares: Vec<Template>,
        pub cmpx: Vec<Template>,
        pub flags: Vec<Template>,
    }

    static EMPTY: Pool = Pool { vector: Vec::new(), scalar: Vec::new(), compares: Vec::new(), cmpx: Vec::new(), flags: Vec::new() };

    pub(super) fn pool() -> &'static Pool {
        &EMPTY
    }

    pub(super) fn modifiers(_: &str) -> (bool, bool) {
        (false, false)
    }
}

use std::cell::{Cell, RefCell};

use asm::*;
use r#gen::{Case, Inst, Src, Stmt};

use super::bitcode::{Bin, Cast, Module, Term, V, opt, pred};
use super::{HostShader, scalar};
use crate::dxbc::Container;
use crate::io::Io;
use crate::ir::Program;
use crate::native::{ComputeIo, HwStage, ModeBits, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::resource::Resources;
use crate::structure::Structured;
use crate::{ShaderError, io, resource, structure};

/// The harness's registers, as `difftest/mod.rs` has them: the output and input buffers'
/// descriptors, and a lane's byte offset in a column.
const OUT: u32 = 8;
const IN: u32 = 12;
const AT: u32 = 15;
/// Bytes between two columns of a buffer, as `gen.rs` has them.
const COLUMN: u32 = 256;
/// The first VGPR the assembler of `gen.rs` leaves free.
const FREE_VGPR: u32 = 24;
/// The SGPR pair of the outermost saved EXEC, as `gen.rs` has it.
const SAVED: u32 = 40;

/// What a program is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Programs of the differential tests' generator, one after the other.
    Random,
    /// One long block of vector arithmetic.
    Straight,
    /// Masked regions inside one another, each skipped when no lane is left.
    Nested,
    /// Loops one after the other, counted for the wave and per lane.
    Loops,
    /// Values in that many VGPRs, all live at once.
    Registers,
}

impl Shape {
    pub const ALL: [Shape; 5] = [Shape::Random, Shape::Straight, Shape::Nested, Shape::Loops, Shape::Registers];

    pub fn name(self) -> &'static str {
        match self {
            Shape::Random => "random",
            Shape::Straight => "straight",
            Shape::Nested => "nested",
            Shape::Loops => "loops",
            Shape::Registers => "registers",
        }
    }

    /// The sizes the benches take: programs, instructions, depth, loops or VGPRs.
    pub fn sizes(self) -> [u32; 3] {
        match self {
            Shape::Random => [1, 8, 32],
            Shape::Straight => [64, 512, 4096],
            Shape::Nested => [4, 16, 30],
            Shape::Loops => [4, 32, 256],
            Shape::Registers => [32, 128, 224],
        }
    }
}

/// A console compute program of 64 threads, as the benches take it.
pub struct Sample {
    pub shape: Shape,
    pub size: u32,
    pub native: NativeProgram,
}

impl Sample {
    pub fn new(shape: Shape, size: u32) -> Sample {
        let code = match shape {
            Shape::Random => random(size),
            Shape::Straight => straight(size),
            Shape::Nested => nested(size),
            Shape::Loops => loops(size),
            Shape::Registers => registers(size),
        };
        Sample { shape, size, native: native(code) }
    }

    /// `shape/size`, the benches' parameter.
    pub fn id(&self) -> String {
        format!("{}/{}", self.shape.name(), self.size)
    }
}

/// Every shape at each of its sizes.
pub fn corpus() -> Vec<Sample> {
    Shape::ALL.iter().flat_map(|&shape| shape.sizes().map(|size| Sample::new(shape, size))).collect()
}

/// Console `code` as `difftest/mod.rs` dispatches a program: root constants in `s0` to
/// `s3`, the table of the two buffers' descriptors in `s4`, the group id in `s5`.
fn native(code: Vec<u8>) -> NativeProgram {
    let view = |table_offset_dwords| UsedResource {
        kind: ResourceType::Uav,
        root: RootType::Table,
        table_offset_dwords,
        lower_bound: 0,
        stride: 0,
        dwords: 4,
        user_data: 4,
        slot: 1,
    };
    let param = |root, sgprs, user_data, slot| RootParam { root, table_offset_dwords: 0, sgprs, base_register: 0, user_data, slot };
    NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 256,
        mode: ModeBits::TITLE,
        layout: vec![param(RootType::Constants, 4, 0, 0), param(RootType::Table, 1, 4, 1)],
        used: vec![view(0), view(8)],
        io: StageIo::Cs(ComputeIo { rsrc2: 5 << 1 | 1 << 7, threads: [64, 1, 1] }),
        code,
    }
}

fn case(body: Vec<Stmt>) -> Case {
    Case { seed: 0, wave64: false, threads: 64, body, input: None }
}

/// `v1` to `v8` to their output columns, as the generator ends a program.
fn stores() -> impl Iterator<Item = Stmt> {
    r#gen::VGPRS.map(|n| Stmt::Store { src: Src::V(n), column: n - 1 })
}

fn op(op: &'static str, dst: u8, src: &[u8]) -> Stmt {
    Stmt::Op(Inst { op, dst, src: src.iter().map(|&n| Src::V(n)).collect() })
}

/// The bodies of `programs` programs of the generator, one after the other: those of
/// seeds 0 up that keep the whole within what a program may run and translatable (the
/// generator makes some programs the translator refuses, on purpose).
fn random(programs: u32) -> Vec<u8> {
    let mut body = Vec::new();
    let mut taken = 0;
    for seed in 0..64 * u64::from(programs) {
        if taken == programs {
            break;
        }
        let longer: Vec<Stmt> = body.iter().chain(&r#gen::generate(seed).body).cloned().collect();
        if r#gen::valid(&longer) && translate(&native(r#gen::assemble(&case(longer.clone())))).is_ok() {
            body = longer;
            taken += 1;
        }
    }
    assert_eq!(taken, programs, "too few of the generator's programs translate");
    r#gen::assemble(&case(body))
}

/// `n` instructions on `v1` to `v8`, each reading two others.
fn straight(n: u32) -> Vec<u8> {
    const OPS: [&str; 6] = ["v_add_f32", "v_mul_f32", "v_xor_b32", "v_add_nc_u32", "v_max_u32", "v_mul_legacy_f32"];
    let reg = |k: u32| 1 + (k % 8) as u8;
    let body = (0..n).map(|k| op(OPS[k as usize % OPS.len()], reg(k), &[reg(3 * k + 1), reg(5 * k + 2)])).chain(stores()).collect();
    r#gen::assemble(&case(body))
}

/// Loops one after the other: by turns counted in an SGPR for the whole wave, and per
/// lane, tested before the body or after it.
fn loops(n: u32) -> Vec<u8> {
    let reg = |k: u32| 1 + (k % 8) as u8;
    let one = |k: u32| vec![op("v_add_f32", reg(k), &[reg(k + 1), reg(k)])];
    let body = (0..n)
        .map(|k| match k % 3 {
            0 => Stmt::Repeat { trips: 3, body: one(k) },
            last => Stmt::While { count: reg(k + 2), mask: 3, last: last == 1, body: one(k) },
        })
        .chain(stores())
        .collect();
    r#gen::assemble(&case(body))
}

/// The generator's start, then `tail`, then `v1` to `v8` stored.
fn around(tail: impl FnOnce(&mut Asm)) -> Vec<u8> {
    r#gen::assemble_with(&case(Vec::new()), |a| {
        tail(a);
        for n in 1..=8 {
            a.store(n, AT, OUT, COLUMN * (n - 1));
        }
    })
}

/// `depth` masked regions, one inside the other: each narrows EXEC to the lanes past its
/// depth, saves the mask before in its own SGPR pair and is skipped where no lane is left.
fn nested(depth: u32) -> Vec<u8> {
    fn level(a: &mut Asm, d: u32, depth: u32) {
        if d == depth {
            return;
        }
        let reg = 1 + d % 8;
        let mut inner = Asm::default();
        inner.vop2(V_ADD_F32, reg, v(1 + (d + 1) % 8), reg);
        level(&mut inner, d + 1, depth);
        inner.vop2(V_MUL_F32, reg, v(1 + (d + 2) % 8), reg);
        a.vopc(V_CMP_GT_U32, k(d.min(64)), 0);
        a.sop1(S_AND_SAVEEXEC_B32, SAVED + 2 * d, VCC);
        a.skip(S_CBRANCH_EXECZ, inner.len() as i32);
        a.append(inner);
        a.sop1(S_MOV_B32, EXEC, SAVED + 2 * d);
    }
    assert!(SAVED + 2 * depth < VCC, "{depth} regions take more SGPR pairs than there are");
    around(|a| level(a, 0, depth))
}

/// `n` values in VGPRs from [`FREE_VGPR`] up, each made of the one before and an input,
/// then summed into `v8`: all of them are live at once.
fn registers(n: u32) -> Vec<u8> {
    assert!(FREE_VGPR + n <= 256, "{n} VGPRs past v255");
    around(|a| {
        a.vop2(V_ADD_F32, FREE_VGPR, v(1), 2);
        for r in 1..n {
            a.vop2(V_MUL_F32, FREE_VGPR + r, v(1 + r % 3), FREE_VGPR + r - 1);
        }
        for r in 0..n {
            a.vop2(V_ADD_F32, 8, v(FREE_VGPR + r), 8);
        }
    })
}

/// The stages before emission, as [`super::partition`] runs them for a compute program.
pub struct Stages {
    pub p: Program,
    pub st: Structured,
    pub res: Resources,
    pub io: Io,
}

/// The program's SSA form: decoding, blocks and values ([`crate::spill::build`]).
pub fn build(native: &NativeProgram) -> Result<Program, ShaderError> {
    crate::spill::build(native)
}

/// The structurisation of a compute program ([`structure::structure`]).
pub fn structure(p: &Program) -> Result<Structured, ShaderError> {
    structure::without_live_quads(|| structure::structure(p))
}

pub fn stages(native: &NativeProgram) -> Result<Stages, ShaderError> {
    let p = build(native)?;
    let st = structure(&p)?;
    let res = resource::track(&p, &native.layout, native.stage, Some(&st))?;
    let io = io::raise(&p, native)?;
    Ok(Stages { p, st, res, io })
}

/// The values the uniformity analysis proves one number for every invocation
/// (`scalar.rs`).
pub fn uniformity(native: &NativeProgram, s: &Stages) -> usize {
    scalar::classes(&s.p, &s.st, &s.res, &native.layout).uniform.len()
}

/// The partition-invariance verdict of the program, its wave-wide form made first
/// (`partition.rs`).
pub fn partition(native: &NativeProgram, s: &Stages) -> super::partition::Partition {
    let stw = structure::without_live_quads(|| super::partition::wave_form(&s.p, &s.st));
    super::partition::prove(native, &s.p, &s.st, stw.as_ref(), &s.io, &s.res).report
}

/// The whole translation of the program from its code, as [`super::translate`] makes it
/// from a container's.
pub fn translate(native: &NativeProgram) -> Result<HostShader, ShaderError> {
    let c = Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };
    let p = crate::spill::build(native)?;
    super::translate_built(&c, native, &p)
}

/// A DXIL module as the translation finished it, or one written here.
pub struct Lowered(Module);

thread_local! {
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
    static CAPTURED: RefCell<Option<Module>> = const { RefCell::new(None) };
}

/// While [`lowered`] runs, a module that is dropped is kept instead (`difftest/dxil.rs`
/// does the same in test builds): `Shader::finish` returns bytes only.
impl Drop for Module {
    fn drop(&mut self) {
        if !CAPTURING.replace(false) {
            return;
        }
        let earlier = CAPTURED.replace(Some(std::mem::take(self)));
        drop(earlier);
        CAPTURING.set(true);
    }
}

/// The last module the translation of the program finished, the clean-up passes of this
/// process (`LARP_SHADER_OPT`) done.
pub fn lowered(native: &NativeProgram) -> Lowered {
    CAPTURED.take();
    CAPTURING.set(true);
    let made = translate(native);
    CAPTURING.set(false);
    let module = CAPTURED.take();
    made.unwrap_or_else(|e| panic!("not translated: {e}"));
    Lowered(module.expect("a module was finished"))
}

/// [`lowered`] without the clean-up passes: for a process whose `LARP_SHADER_OPT` is 0.
pub fn unoptimised(native: &NativeProgram) -> Lowered {
    assert_eq!(super::shader_opt(), 0, "LARP_SHADER_OPT=0 must be set before the first translation");
    lowered(native)
}

/// The module's clean-up passes, by the names of `LARP_SHADER_OPT`'s bits.
pub const PASSES: [(&str, u32); 7] = [
    ("dead", opt::DEAD),
    ("fold", opt::FOLD),
    ("reuse", opt::REUSE),
    ("facts", opt::FACTS),
    ("loads", opt::LOADS),
    ("fixed", opt::FIXED),
    ("all", opt::MODULE),
];

impl Lowered {
    /// The module's bitcode.
    pub fn write(&self) -> Vec<u8> {
        self.0.write()
    }

    /// `passes` (bits of [`PASSES`]) over the module.
    pub fn optimise(&mut self, passes: u32) {
        self.0.optimise(passes);
    }

    /// The guard proofs over the module's legacy products (`LARP_LEGACY_MUL_PROOFS`):
    /// those proved to need no test, those left one compare, those as they were, those
    /// made plain.
    pub fn prove(&mut self) -> [u32; 4] {
        self.0.prove_legacy_products(true);
        self.0.legacy_proofs
    }
}

/// A module of `n` legacy products as the lowering writes them (`lower.rs`
/// `legacy_mul`: the product, a zero test of both factors, a select), in blocks of 64.
/// Their factors are a count (0 to 255), an unknown load, or a product before plus the
/// count: some products are proved to need no test and some are not.
pub fn legacy_products(n: u32) -> Lowered {
    let mut m = Module::default();
    let (f32t, i32t) = (m.float(), m.int(32));
    let ty = m.func_ty(i32t, vec![]);
    let word = m.function("word", ty, None, false);
    let ty = m.func_ty(f32t, vec![]);
    let load = m.function("load", ty, None, false);
    let mut b = m.new_block();
    let w = m.call(b, word, vec![]);
    let byte = m.i32(0xFF);
    let low = m.bin(b, Bin::And, w, byte);
    let count = m.cast(b, Cast::UiToFp, low, f32t);
    let x = m.call(b, load, vec![]);
    let zero = m.f32(0);
    let mut factors: Vec<V> = vec![count, x];
    for k in 0..n as usize {
        if k > 0 && k % 64 == 0 {
            let next = m.new_block();
            m.terminate(b, Term::Br(next));
            b = next;
        }
        let (fa, fb) = (factors[k % factors.len()], factors[(7 * k + 1) % factors.len()]);
        let product = m.bin(b, Bin::Mul, fa, fb);
        let za = m.cmp(b, pred::OEQ, fa, zero);
        let zb = m.cmp(b, pred::OEQ, fb, zero);
        let test = m.bin(b, Bin::Or, za, zb);
        let result = m.select(b, test, zero, product);
        m.legacy_product(fa, fb, product, result, (true, true), false);
        let sum = m.bin(b, Bin::Add, result, count);
        factors.push(sum);
    }
    m.terminate(b, Term::Ret);
    Lowered(m)
}
