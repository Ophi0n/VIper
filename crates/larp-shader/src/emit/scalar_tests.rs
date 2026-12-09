//! The rules of [`super::scalar`], each on a synthetic console compute program.
//!
//! The programs (wave32, 64 threads): `s0..s3` root constants, `s4` the table of a raw
//! buffer view whose descriptor is loaded into `s[8:11]`; `v0` is the thread's id. Unless
//! told otherwise a program ends by storing `v0` to the buffer.

use super::scalar::{Classes, ScalarClass, classes, counts};
use crate::ir::{Program, Reg, Value};
use crate::native::{ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::resource::Resources;
use crate::structure::Structured;
use crate::{ir, resource, structure};

const S_ENDPGM: u32 = 0xBF81_0000;
const VCC_LO: u32 = 106;
const EXEC_LO: u32 = 126;
const V: u32 = 256;

/// An inline constant 0..=64 as a source.
const fn k(n: u32) -> u32 {
    128 + n
}
/// SOP1 `s_mov_b32 s<sdst>, src0`.
const fn s_mov(sdst: u32, src0: u32) -> u32 {
    0xBE80_0300 | sdst << 16 | src0
}
/// SOP2 `s_add_u32 s<sdst>, src0, src1`.
const fn s_add(sdst: u32, src0: u32, src1: u32) -> u32 {
    0x8000_0000 | sdst << 16 | src1 << 8 | src0
}
/// SOP2 `s_or_b32 exec_lo, exec_lo, s<s>`.
const fn s_or_exec(s: u32) -> u32 {
    0x8000_0000 | 0x10 << 23 | EXEC_LO << 16 | s << 8 | EXEC_LO
}
/// SOP1 `s_and_saveexec_b32 s<sdst>, vcc_lo`.
const fn s_and_saveexec_vcc(sdst: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | 0x3C << 8 | VCC_LO
}
/// SOPC `s_cmp_eq_u32 src0, src1` (`op` 6) or `s_cmp_lt_u32` (`op` 10).
const fn s_cmp(op: u32, src0: u32, src1: u32) -> u32 {
    0xBF00_0000 | op << 16 | src1 << 8 | src0
}
/// SOPP with a branch offset in dwords from the next instruction: 2 `s_branch`, 4
/// `s_cbranch_scc0`, 5 `s_cbranch_scc1`, 8 `s_cbranch_execz`.
const fn sopp(op: u32, offset: i16) -> u32 {
    0xBF80_0000 | op << 16 | offset as u16 as u32
}
/// VOP1 `v_mov_b32 v<vdst>, src0`.
const fn v_mov(vdst: u32, src0: u32) -> u32 {
    0x7E00_0200 | vdst << 17 | src0
}
/// VOP1 `v_readfirstlane_b32 s<sdst>, v<v>`.
const fn v_readfirstlane(sdst: u32, v: u32) -> u32 {
    0x7E00_0400 | sdst << 17 | (V + v)
}
/// VOPC `v_cmp_eq_u32 vcc_lo, k, v0`.
const fn v_cmp_eq_v0(n: u32) -> u32 {
    0x7C00_0000 | 0xC2 << 17 | k(n)
}
/// SMEM `op s[dst..], s[base:base+1], offset`: 0 `s_load_dword`, 1 `x2`, 2 `x4`.
const fn smem(op: u32, dst: u32, base: u32, offset: u32) -> [u32; 2] {
    [0x3D << 26 | op << 18 | dst << 6 | base >> 1, 125 << 25 | offset]
}
/// MUBUF `buffer_store_dword v<vdata>, off, s[srsrc:srsrc+3], 0`.
const fn buffer_store_dword(vdata: u32, srsrc: u32) -> [u32; 2] {
    [0x38 << 26 | 0x1C << 18, 0x80 << 24 | (srsrc >> 2 & 0x1F) << 16 | vdata << 8]
}

/// A per-lane skip around `region` (`s_and_saveexec` of a compare of the thread's id,
/// `s_cbranch_execz`, the region, EXEC restored).
fn skip(region: &[u32]) -> Vec<u32> {
    let mut body = vec![v_cmp_eq_v0(0), s_and_saveexec_vcc(20), sopp(8, region.len() as i16)];
    body.extend_from_slice(region);
    body.push(s_or_exec(20));
    body
}

fn native(body: &[u32], store: bool) -> NativeProgram {
    let mut words = vec![s_mov(5, k(0))];
    words.extend(smem(2, 8, 4, 0));
    words.extend_from_slice(body);
    if store {
        words.extend(buffer_store_dword(0, 8));
    }
    words.push(S_ENDPGM);
    let param = |root, sgprs, user_data, slot| RootParam { root, table_offset_dwords: 0, sgprs, base_register: 0, user_data, slot };
    NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 8,
        layout: vec![param(RootType::Constants, 4, 0, 0), param(RootType::Table, 1, 4, 1)],
        used: vec![UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: 0,
            lower_bound: 0,
            stride: 0,
            dwords: 4,
            user_data: 4,
            slot: 1,
        }],
        io: StageIo::Cs(ComputeIo { rsrc2: 5 << 1, threads: [64, 1, 1] }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    }
}

struct Built {
    native: NativeProgram,
    p: Program,
    st: Structured,
    res: Resources,
}

impl Built {
    fn of(native: NativeProgram, p: Program) -> Self {
        let st = structure::structure(&p).expect("structure");
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
        Built { native, p, st, res }
    }

    fn new(body: &[u32], store: bool) -> Self {
        let native = native(body, store);
        let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
        Self::of(native, p)
    }

    fn classes(&self) -> Classes {
        classes(&self.p, &self.st, &self.res, &self.native.layout)
    }

    fn counts(&self) -> ScalarClass {
        counts(&self.p, &self.st, &self.res, &self.classes())
    }

    /// What the `nth` instruction named `name` writes to `reg`.
    fn written(&self, name: &str, nth: usize, reg: Reg) -> Value {
        let mut all = self.p.blocks.iter().flat_map(|b| &b.insts).filter(|i| i.name() == name);
        all.nth(nth).and_then(|i| i.write(reg)).unwrap_or_else(|| panic!("no {name} #{nth} writing {reg:?}"))
    }

    /// Whether what the `nth` instruction named `name` writes to `reg` is proven uniform.
    fn uniform(&self, name: &str, nth: usize, reg: Reg) -> bool {
        self.classes().uniform.contains(&self.written(name, nth, reg))
    }

    /// The joins of `reg`, and whether each is proven uniform.
    fn joins(&self, reg: Reg) -> Vec<bool> {
        let c = self.classes();
        let phis = self.p.blocks.iter().flat_map(|b| &b.phis).filter(|phi| phi.reg == reg);
        phis.map(|phi| c.uniform.contains(&phi.value)).collect()
    }
}

// ---- the rules ----

/// Rules 1 and 2: root parameters, constants, and scalar arithmetic on them.
#[test]
fn scalars_made_of_root_parameters_and_constants_are_uniform() {
    let b = Built::new(&[s_add(12, 0, 1), s_mov(13, k(7)), s_add(14, 12, 13)], true);
    assert!(b.uniform("s_add_u32", 0, Reg::S(12)));
    assert!(b.uniform("s_add_u32", 0, Reg::Scc));
    assert!(b.uniform("s_mov_b32", 1, Reg::S(13)));
    assert!(b.uniform("s_add_u32", 1, Reg::S(14)));
}

/// Rule 1: an input that is no root parameter (the thread's id) is not uniform, nor is what
/// reads it; rule 5: an unguarded vector instruction on uniform operands is, and so is a
/// first-lane read of what it wrote.
#[test]
fn first_lane_reads_follow_what_they_read() {
    let b = Built::new(&[v_mov(5, 0), v_readfirstlane(12, 5), v_readfirstlane(13, 0), s_add(14, 13, 0)], true);
    assert!(b.uniform("v_mov_b32", 0, Reg::V(5)));
    assert!(b.uniform("v_readfirstlane_b32", 0, Reg::S(12)));
    assert!(!b.uniform("v_readfirstlane_b32", 1, Reg::S(13)));
    assert!(!b.uniform("s_add_u32", 0, Reg::S(14)));
}

/// Rule 3: a lane mask read as a number is not uniform.
#[test]
fn lane_masks_are_not_uniform() {
    let b = Built::new(&[v_cmp_eq_v0(0), s_mov(12, VCC_LO), s_add(13, 12, 0)], true);
    assert!(!b.uniform("s_mov_b32", 1, Reg::S(12)));
    assert!(!b.uniform("s_add_u32", 0, Reg::S(13)));
}

/// Rule 4: a descriptor load from a table is uniform whatever the program stores; a load
/// of title memory at a uniform address is uniform only in a program that stores to no
/// buffer.
#[test]
fn scalar_loads_are_uniform_where_their_bytes_cannot_change() {
    let body: Vec<u32> = smem(1, 12, 0, 16).into_iter().chain(smem(0, 14, 12, 0)).collect();
    for store in [false, true] {
        let b = Built::new(&body, store);
        assert!(b.uniform("s_load_dwordx4", 0, Reg::S(8)), "store {store}");
        assert_eq!(b.uniform("s_load_dwordx2", 0, Reg::S(12)), !store);
        assert_eq!(b.uniform("s_load_dword", 0, Reg::S(14)), !store);
        let c = b.counts();
        assert_eq!((c.scalar_loads, c.memory_loads), (3, 2));
        assert_eq!((c.scalar_loads_uniform, c.memory_loads_uniform), if store { (1, 0) } else { (3, 2) });
    }
}

/// Rule 5: a vector write under a guard is not uniform (the other lanes keep another value).
#[test]
fn guarded_vector_writes_are_not_uniform() {
    let b = Built::new(&[v_cmp_eq_v0(0), s_and_saveexec_vcc(20), v_mov(5, 0), s_or_exec(20), v_mov(6, 1)], true);
    assert!(!b.uniform("v_mov_b32", 0, Reg::V(5)));
    assert!(b.uniform("v_mov_b32", 1, Reg::V(6)));
}

/// Rules 6 and 7: a join after a branch on a uniform scalar test is uniform.
#[test]
fn a_join_after_a_uniform_branch_is_uniform() {
    let b = Built::new(&[s_mov(12, k(1)), s_cmp(6, 0, k(0)), sopp(4, 1), s_mov(12, k(5)), v_mov(0, 12)], true);
    assert_eq!(b.joins(Reg::S(12)), [true]);
    let c = b.counts();
    assert_eq!((c.scalar_branches, c.scalar_branches_uniform, c.lane_branches), (1, 1, 0));
    assert_eq!((c.scalar_joins, c.scalar_joins_split), (1, 0));
}

/// Rule 7: a branch on a scalar test of a value that is not uniform (the first lane's
/// thread id) is the console's wave's, yet not proven uniform: the join behind it is split.
#[test]
fn a_join_after_a_scalar_branch_on_a_lane_value_is_split() {
    let body = [v_readfirstlane(13, 0), s_mov(12, k(1)), s_cmp(6, 13, k(0)), sopp(4, 1), s_mov(12, k(5)), v_mov(0, 12)];
    let b = Built::new(&body, true);
    assert_eq!(b.joins(Reg::S(12)), [false]);
    let c = b.counts();
    assert_eq!((c.scalar_branches, c.scalar_branches_uniform), (1, 0));
    assert_eq!((c.scalar_joins, c.scalar_joins_split), (1, 1));
}

/// Rule 7: a scalar written in a region lanes skip on their own and joined behind it is
/// each lane's own in the translation; what the region makes of uniform values alone is
/// still uniform.
#[test]
fn a_join_after_a_per_lane_skip_is_split() {
    let mut body = vec![s_mov(12, k(1))];
    body.extend(skip(&[s_mov(12, k(5)), s_add(13, 0, 1)]));
    body.push(v_mov(0, 12));
    let b = Built::new(&body, true);
    assert_eq!(b.joins(Reg::S(12)), [false]);
    assert!(b.uniform("s_add_u32", 0, Reg::S(13)));
    let c = b.counts();
    assert_eq!((c.lane_branches, c.scalar_joins, c.scalar_joins_split), (1, 1, 1));
}

/// Rule 6: a loop-carried scalar is not uniform, nor the test made of it; what the loop
/// makes of uniform values alone is.
#[test]
fn loop_carried_values_are_not_uniform() {
    let body = [s_mov(12, k(0)), s_add(12, 12, k(1)), s_add(13, 0, 1), s_cmp(10, 12, 0), sopp(5, -4), v_mov(0, 12)];
    let b = Built::new(&body, true);
    assert_eq!(b.joins(Reg::S(12)), [false]);
    assert!(!b.uniform("s_add_u32", 0, Reg::S(12)));
    assert!(b.uniform("s_add_u32", 1, Reg::S(13)));
    let c = b.counts();
    assert_eq!((c.scalar_branches, c.scalar_branches_uniform), (1, 0));
}

/// Rule 7: without a way to an end from some block, nothing is said of where lanes meet.
#[test]
fn a_block_that_reaches_no_end_splits_every_block() {
    let b = Built::new(&[sopp(2, -1)], true);
    assert!(b.classes().split.iter().all(|&s| s));
}

/// Rule 8: behind a branch a stripped form left out, with the wave asked whether a lane is
/// left (`ir::with_gone`), nothing the region writes is uniform.
#[test]
fn nothing_is_uniform_behind_a_branch_left_out() {
    // an early-out: lanes whose id is not 0 leave before the store
    let body = [v_cmp_eq_v0(0), s_and_saveexec_vcc(20), sopp(8, 4), s_add(12, 0, 1), v_mov(0, 12)];
    let whole = Built::new(&body, true);
    assert!(whole.uniform("s_add_u32", 0, Reg::S(12)));
    let stripped = ir::with_gone(true, || {
        let p = ir::without_early_outs(&whole.p).expect("an early-out");
        assert_eq!(ir::left(&p).len(), 1);
        Built::of(native(&body, true), p)
    });
    assert!(!stripped.uniform("s_add_u32", 0, Reg::S(12)));
    // (the prologue's load lies before the branch)
    assert!(stripped.uniform("s_load_dwordx4", 0, Reg::S(8)));
}
