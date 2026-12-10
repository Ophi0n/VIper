//! Differential tests of the translator that need no GPU: synthetic console
//! compute programs ([`fixtures`]) are translated by the real translator,
//! and the module it makes is run by a reference interpreter (`dxil.rs`,
//! mounted as `bitcode::interp`) against the same buffers as the console
//! code itself, run by another ([`console`]).
//!
//! - [`translations_match_the_console`]: what the translated module stores
//!   is what the console code stores, bit for bit, thread by thread.
//! - [`passes_keep_every_result`]: the module as the lowering makes it and
//!   the module after each set of clean-up passes (`bitcode::opt`) store
//!   the same.
//! - `synthetic.rs`: the same of a module written by hand to hold what each
//!   pass looks for.
//! - [`a_loop_past_the_limit_is_cut`]: a difference that is known and meant.
//! - `gen.rs`, `fuzz.rs`, `reduce.rs`, `text.rs`, `corpus/`: the same of
//!   random programs, the least of each one that differs, and those kept
//!   (`README.md`).
//!
//! These files lie outside `src` and are mounted by `#[cfg(test)]` `mod`
//! lines, so neither they nor their mounts are part of the translator's
//! source digest (`build.rs`): the shader cache's key does not change.
//!
//! The translation is one form of a program (`emit_program`), for a host
//! that has not said what it is (no `set_host_*` call).
//!
//! # A fixture
//!
//! A fixture is the body of a console compute program of 64 threads
//! ([`Fixture`]). The code around it ([`program`]) gives every lane three
//! dwords of input in `v1`, `v2`, `v3` (from the input buffer, by the
//! lane's thread id) and stores `v8` to `v11` to the output buffer; `s0` to
//! `s3` hold root constants; `v4` to `v7` and the SGPRs from 16 are free.
//! The inputs are the pairs of [`SPECIAL`] values, then pseudo-random
//! dwords ([`worlds`]).
//!
//! To add one: write its body with [`asm::Asm`] in [`fixtures`]. Give the
//! console interpreter any instruction it does not know yet (`console.rs`,
//! `Wave::valu`), from AMD's ISA reference, and the DXIL interpreter any
//! `dx.op` the translation then calls (`dxil.rs`, `Run::call`): both panic
//! with the name of what they lack. A disagreement names the thread, its
//! inputs and both results; `LARP_DIFFTEST_DUMP=1` prints each translated
//! module. A disagreement that is the translator's stays as a test:
//! `#[ignore]` with the counterexample, not a narrower fixture.

mod asm;
mod console;
mod fuzz;
mod oracle;
mod r#gen;
mod partition;
mod pool;
mod properties;
mod reduce;
mod synthetic;
mod text;

use std::collections::HashMap;

use super::bitcode::interp::{Host, capture};
use super::bitcode::{Module, opt};
use super::{HostShader, UserData};
use crate::native::{ComputeIo, HwStage, ModeBits, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::{io, ir, resource, structure};
use asm::*;

const THREADS: u32 = 64;
/// Input columns (`v1` to `v3`) and output columns (`v8` to `v11`), a dword
/// a thread each; the output buffer has one column more, for a fixture's
/// own stores.
const INPUTS: usize = 3;
const OUTPUTS: usize = 4;
/// SGPRs of the output and input buffers' descriptors.
const OUT: u32 = 8;
const IN: u32 = 12;
/// The VGPR of a lane's byte offset in a column.
const AT: u32 = 15;

/// The console's address of the descriptor table, and the host's places for
/// the same views: the table's list in `t252` and the heap slots it names.
const TABLE: u32 = 0x0010_0000;
const LIST_BYTE: u32 = 64;
const SLOTS: [u32; 2] = [5, 9];
/// The host's first heap slot of title memory's copies (`shader::USER_MEMORY_BASE`); copy 1
/// holds the page of [`TABLE`], the title memory the console has.
const MEMORY_BASE: u32 = 20;

struct Fixture {
    name: &'static str,
    wave64: bool,
    /// What `s0` holds, where the body reads it as a count (else a
    /// pseudo-random dword, as `s2` and `s3`).
    s0: Option<u32>,
    /// The console code between [`program`]'s loads and stores.
    body: fn(&mut Asm),
}

/// The fixture's whole console program.
fn program(f: &Fixture) -> Vec<u8> {
    let mut a = Asm::default();
    // (s5 holds the group id until here; the table's address is s[4:5])
    a.sop1(S_MOV_B32, 5, k(0));
    a.s_load_dwordx4(OUT, 4, 0).s_load_dwordx4(IN, 4, 32);
    a.vop2(V_LSHLREV_B32, AT, k(2), 0);
    for n in 0..INPUTS as u32 {
        a.load(1 + n, AT, IN, 4 * THREADS * n);
    }
    for n in 0..OUTPUTS as u32 {
        a.vop1(V_MOV_B32, 8 + n, k(0));
    }
    (f.body)(&mut a);
    for n in 0..OUTPUTS as u32 {
        a.store(8 + n, AT, OUT, 4 * THREADS * n);
    }
    a.finish()
}

/// The fixtures whose translation must store what the console stores.
fn fixtures() -> Vec<Fixture> {
    let fixture = |name, body| Fixture { name, wave64: false, s0: None, body };
    vec![
        // The legacy product's guard (`lower.rs` `legacy_mul`): of two registers, of a
        // constant, of a register by itself; and the plain product.
        fixture("legacy_mul", |a| {
            a.vop2(V_MUL_LEGACY_F32, 8, v(1), 2);
            a.vop2(V_MUL_LEGACY_F32, 9, TWO, 1);
            a.vop2(V_MUL_LEGACY_F32, 10, v(3), 3);
            a.vop2(V_MUL_F32, 11, v(1), 2);
        }),
        // Bit fields (`bfe`) at any offset, of any width (32 and more included: the
        // instruction takes five bits of each), unsigned and signed.
        fixture("bfe", |a| {
            a.vop3(V_BFE_U32, 8, v(1), v(2), v(3));
            a.vop3(V_BFE_I32, 9, v(1), v(2), v(3));
        }),
        // f32 to f16 on the bits (`f16_bits`) into the low half of a register whose high
        // half stays, f16 to f32, and there and back.
        fixture("f16", |a| {
            a.vop1(V_MOV_B32, 8, v(2));
            a.vop1(V_CVT_F16_F32, 8, v(1));
            a.vop1(V_CVT_F32_F16, 9, v(2));
            a.vop1(V_CVT_F16_F32, 10, v(3));
            a.vop1(V_CVT_F32_F16, 10, v(10));
        }),
        // Float and integer arithmetic, shifts by a register, conversions.
        fixture("alu", |a| {
            a.vop2(V_ADD_F32, 8, v(1), 2).vop2(V_MUL_F32, 8, v(8), 3).vop2(V_SUB_F32, 8, v(8), 1);
            a.vop2(V_XOR_B32, 9, v(1), 2).vop2(V_LSHRREV_B32, 9, v(3), 9);
            a.vop3(V_MUL_LO_U32, 4, v(1), v(2), 0).vop2(V_ADD_NC_U32, 9, v(4), 9);
            a.vop2(V_MAX_I32, 10, v(1), 2).vop2(V_MIN_U32, 4, v(1), 3).vop2(V_SUB_NC_U32, 10, v(10), 4);
            a.vop2(V_ASHRREV_I32, 10, v(2), 10).vop2(V_LSHLREV_B32, 4, v(3), 1).vop2(V_OR_B32, 10, v(4), 10);
            a.vop1(V_CVT_F32_I32, 11, v(1)).vop1(V_CVT_F32_U32, 4, v(2)).vop2(V_ADD_F32, 11, v(4), 11);
        }),
        // Guarded register writes: under a saved mask without a branch, a select
        // (`v_cndmask_b32`), and both sides of a branch each lane takes its own way.
        fixture("masks", |a| {
            a.vopc(V_CMP_LT_U32, v(1), 2).sop1(S_AND_SAVEEXEC_B32, 20, VCC);
            a.vop2(V_ADD_NC_U32, 8, v(1), 3).sop1(S_MOV_B32, EXEC, 20);
            a.vopc(V_CMP_NEQ_F32, v(1), 2).vop2(V_CNDMASK_B32, 9, v(1), 2);
            a.vopc(V_CMP_LT_F32, v(1), 2).sop1(S_AND_SAVEEXEC_B32, 20, VCC).branch(S_CBRANCH_EXECZ, "else");
            a.vop2(V_ADD_F32, 10, v(1), 2).vop1(V_MOV_B32, 11, k(1));
            a.label("else").sop2(S_ANDN2_B32, EXEC, 20, EXEC).branch(S_CBRANCH_EXECZ, "end");
            a.vop2(V_SUB_F32, 10, v(1), 2).vop2(V_AND_B32, 11, v(1), 3);
            a.label("end").sop1(S_MOV_B32, EXEC, 20);
        }),
        // A loop each lane leaves on its own count (0 to 15), far below the iteration
        // limit: the sum and the count.
        fixture("loop", |a| {
            a.vop2(V_AND_B32, 4, k(15), 2);
            counted_loop(a);
        }),
        // First-lane reads: of every lane, of the lanes under a mask (`v2 < s1`), and
        // that one used after the mask (lane 0's where the mask left no lane).
        fixture("first_lane", |a| {
            a.vop1(V_READFIRSTLANE_B32, 22, v(1)).vop2(V_ADD_NC_U32, 8, 22, 2);
            a.vopc(V_CMP_GT_U32, 1, 2).sop1(S_AND_SAVEEXEC_B32, 20, VCC);
            a.vop1(V_READFIRSTLANE_B32, 23, v(1)).vop2(V_XOR_B32, 9, 23, 2);
            a.sop1(S_MOV_B32, EXEC, 20).vop1(V_MOV_B32, 10, 23);
        }),
        Fixture {
            name: "first_lane_wave64",
            wave64: true,
            s0: None,
            body: |a| {
                a.vop1(V_READFIRSTLANE_B32, 22, v(1)).vop2(V_ADD_NC_U32, 8, 22, 2);
            },
        },
        // Raw buffer loads at any dword-aligned offset (the offset clamp, `shader.rs`
        // `Shader::op`): inside the buffer, past its end, past 2^31; and a store that is
        // dropped where its offset is past 2^31.
        fixture("offsets", |a| {
            a.vop2(V_AND_B32, 4, minus(4), 1).load(8, 4, IN, 0);
            a.vop2(V_AND_B32, 5, k(63), 4).load(9, 5, IN, 4 * THREADS);
            a.vop2(V_LSHRREV_B32, 6, k(31), 2).vop2(V_LSHLREV_B32, 6, k(31), 6).vop2(V_OR_B32, 6, v(AT), 6);
            a.store(3, 6, OUT, 4 * THREADS * OUTPUTS as u32);
        }),
        // A load of a place after a store to it reads what was stored.
        fixture("reload", |a| {
            a.store(2, AT, IN, 0).load(8, AT, IN, 0).vop2(V_ADD_NC_U32, 9, v(8), 1);
        }),
    ]
}

/// A loop of `v4` iterations a lane: `v8` sums `v1`, `v9` counts.
fn counted_loop(a: &mut Asm) {
    a.sop1(S_MOV_B32, 20, EXEC);
    a.label("head").vopc(V_CMP_GT_U32, v(4), 9).sop2(S_AND_B32, EXEC, EXEC, VCC).branch(S_CBRANCH_EXECZ, "done");
    a.vop2(V_ADD_NC_U32, 9, k(1), 9).vop2(V_ADD_NC_U32, 8, v(1), 8).branch(S_BRANCH, "head");
    a.label("done").sop1(S_MOV_B32, EXEC, 20);
}

/// The iterations of [`long_loop`], past a compute loop's limit, and the
/// iterations its translation runs.
const LONG: u32 = 5000;
const CUT: u32 = 4095;

/// A loop of `s0` iterations in every lane.
fn long_loop() -> Fixture {
    Fixture {
        name: "long_loop",
        wave64: false,
        s0: Some(LONG),
        body: |a| {
            a.vop1(V_MOV_B32, 4, 0);
            counted_loop(a);
        },
    }
}

/// A scalar load of title memory by address: `s0` is the address of dword 2 of the table's
/// first descriptor (the output buffer's size), read into `v8`. The address is a copy of a
/// root constant, proven uniform (`scalar.rs`), so with `LARP_SCALAR_MEMORY` its handle
/// has no non-uniform mark.
fn memory_load() -> Fixture {
    Fixture {
        name: "memory_load",
        wave64: false,
        s0: Some(TABLE + 8),
        body: |a| {
            a.sop1(S_MOV_B32, 16, 0).sop1(S_MOV_B32, 17, k(0));
            a.s_load_dword(18, 16, 0).vop1(V_MOV_B32, 8, 18);
        },
    }
}

/// Legacy products by what is certain of their factors, each fixture with how many of its
/// products `LARP_LEGACY_MUL_PROOFS` leaves without a zero test, with the test of one
/// factor where there were two, and as they were (`bitcode::proofs`). A count is an
/// integer made a float: zero or more, finite, never -0.
fn legacy_products() -> Vec<(Fixture, [u32; 3])> {
    let fixture = |name, body| Fixture { name, wave64: false, s0: None, body };
    vec![
        // Factors with their sign bit clear and finite: two counts; 2.0 and a count (one
        // compare before); a count plus 2.0, never zero, and a count; a product of counts
        // and a count.
        (
            fixture("legacy_of_counts", |a| {
                a.vop1(V_CVT_F32_U32, 4, v(1)).vop1(V_CVT_F32_U32, 5, v(2)).vop1(V_CVT_F32_UBYTE0, 6, v(3));
                a.vop2(V_MUL_LEGACY_F32, 8, v(4), 5);
                a.vop2(V_MUL_LEGACY_F32, 9, TWO, 6);
                a.vop2(V_ADD_F32, 7, TWO, 4).vop2(V_MUL_LEGACY_F32, 10, v(7), 5);
                a.vop2(V_MUL_F32, 7, v(4), 6).vop2(V_MUL_LEGACY_F32, 11, v(7), 6);
            }),
            [4, 0, 0],
        ),
        // A factor that is never zero leaves the other's test: the larger of 2.0 and a
        // load (which may be infinite) by a load, and by a count (0 x inf); -2.0 less a
        // count by a load, and by a count (-3 x 0 is -0).
        (
            fixture("legacy_by_what_is_never_zero", |a| {
                a.vop2(V_MAX_F32, 4, TWO, 1).vop1(V_CVT_F32_U32, 5, v(3)).vop2(V_SUB_F32, 6, MINUS_TWO, 5);
                a.vop2(V_MUL_LEGACY_F32, 8, v(4), 2);
                a.vop2(V_MUL_LEGACY_F32, 9, v(5), 4);
                a.vop2(V_MUL_LEGACY_F32, 10, v(6), 1);
                a.vop2(V_MUL_LEGACY_F32, 11, v(6), 5);
            }),
            [0, 4, 0],
        ),
        // Nothing to leave out: two loads; signed counts (-3 x 0 is -0); a count by a load
        // (0 x inf, 0 x -1); -2.0 by a count (one compare before and after); the smaller
        // of 2.0 and a load by a count.
        (
            fixture("legacy_of_unknown_factors", |a| {
                a.vop2(V_MUL_LEGACY_F32, 8, v(1), 2);
                a.vop1(V_CVT_F32_I32, 4, v(1)).vop1(V_CVT_F32_I32, 5, v(2)).vop2(V_MUL_LEGACY_F32, 9, v(4), 5);
                a.vop1(V_CVT_F32_U32, 6, v(3)).vop2(V_MUL_LEGACY_F32, 10, v(6), 2);
                a.vop2(V_MUL_LEGACY_F32, 11, MINUS_TWO, 6);
                a.vop2(V_MIN_F32, 7, TWO, 1).vop2(V_MUL_LEGACY_F32, 7, v(7), 6).vop2(V_ADD_F32, 11, v(7), 11);
            }),
            [0, 0, 5],
        ),
        // Behind a select of two counts and behind the join of a branch each lane takes
        // its own way (2.0 or a sum of counts), what is certain of both sides is certain;
        // of a sum that goes round a loop, nothing.
        (
            fixture("legacy_behind_joins", |a| {
                a.vop1(V_CVT_F32_U32, 4, v(1)).vop1(V_CVT_F32_U32, 5, v(2)).vop1(V_CVT_F32_U32, 6, v(3));
                a.vopc(V_CMP_LT_U32, v(1), 2).vop2(V_CNDMASK_B32, 7, v(4), 5);
                a.vop2(V_MUL_LEGACY_F32, 8, v(7), 6);
                a.vopc(V_CMP_LT_F32, v(1), 2).sop1(S_AND_SAVEEXEC_B32, 20, VCC).branch(S_CBRANCH_EXECZ, "else");
                a.vop1(V_MOV_B32, 7, TWO);
                a.label("else").sop2(S_ANDN2_B32, EXEC, 20, EXEC).branch(S_CBRANCH_EXECZ, "end");
                a.vop2(V_ADD_F32, 7, v(4), 5);
                a.label("end").sop1(S_MOV_B32, EXEC, 20);
                a.vop2(V_MUL_LEGACY_F32, 9, v(7), 6);
                a.vop2(V_AND_B32, 7, k(3), 2).sop1(S_MOV_B32, 20, EXEC);
                a.label("head").vopc(V_CMP_GT_U32, v(7), 11).sop2(S_AND_B32, EXEC, EXEC, VCC).branch(S_CBRANCH_EXECZ, "done");
                a.vop2(V_ADD_NC_U32, 11, k(1), 11).vop2(V_ADD_F32, 10, v(4), 10).branch(S_BRANCH, "head");
                a.label("done").sop1(S_MOV_B32, EXEC, 20);
                a.vop2(V_MUL_LEGACY_F32, 10, v(10), 6);
            }),
            [2, 0, 1],
        ),
    ]
}

/// The console's multiply-adds: fused (`v_fma_f32`, `v_fmac_f32`), a product then a sum
/// (`v_mad_f32`), and the legacy products with a sum. Translated only: the interpreters
/// do not run a fused product (the host may choose its result).
fn multiply_adds() -> Fixture {
    Fixture {
        name: "multiply_adds",
        wave64: false,
        s0: None,
        body: |a| {
            a.vop3(V_FMA_F32, 8, v(1), v(2), v(3));
            a.vop1(V_MOV_B32, 9, v(3)).vop2(V_FMAC_F32, 9, v(1), 2);
            a.vop3(V_MAD_F32, 10, v(1), v(2), v(3));
            a.vop3(V_MAD_LEGACY_F32, 11, v(1), v(2), v(3)).vop2(V_MAC_LEGACY_F32, 11, v(2), 3);
        },
    }
}

/// What one dispatch reads and writes.
#[derive(Clone, PartialEq)]
struct World {
    constants: [u32; 4],
    input: Vec<u8>,
    output: Vec<u8>,
}

fn native(f: &Fixture) -> NativeProgram {
    native_of(program(f), f.wave64, THREADS)
}

/// MODE's bits the harness's programs start with: the title's, or, for a gate of
/// the fuzzer (`LARP_FUZZ_MODE`), IEEE set (`ieee`), DX10_CLAMP clear
/// (`dx10-clear`), every denormal kept (`kept`, FLOAT_MODE 0xF0) or flushed
/// (`flushed`, 0x00).
fn fuzz_mode() -> ModeBits {
    static MODE: std::sync::OnceLock<ModeBits> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| mode_named(std::env::var("LARP_FUZZ_MODE").ok().as_deref()))
}

fn mode_named(name: Option<&str>) -> ModeBits {
    let title = ModeBits::TITLE;
    match name.map(str::trim) {
        None | Some("title") => title,
        Some("ieee") => ModeBits { ieee: Some(true), ..title },
        Some("dx10-clear") => ModeBits { dx10_clamp: Some(false), ..title },
        Some("kept") => ModeBits { float: 0xF0, ..title },
        Some("flushed") => ModeBits { float: 0x00, ..title },
        Some(other) => panic!("LARP_FUZZ_MODE={other}: title, ieee, dx10-clear, kept or flushed"),
    }
}

/// Console `code` as a compute program of `threads` threads, with the
/// harness's root constants and its two buffers, starting with
/// [`fuzz_mode`].
fn native_of(code: Vec<u8>, wave64: bool, threads: u32) -> NativeProgram {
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
        wave64,
        vgprs: 32,
        mode: fuzz_mode(),
        layout: vec![param(RootType::Constants, 4, 0, 0), param(RootType::Table, 1, 4, 1)],
        used: vec![view(0), view(8)],
        // 5 user SGPRs (s0..s4), the group id in s5
        io: StageIo::Cs(ComputeIo { rsrc2: 5 << 1 | 1 << 7, threads: [threads, 1, 1] }),
        code,
    }
}

/// The fixture translated with the passes this process runs
/// (`LARP_SHADER_OPT`): the module, what the host must know of it, and the
/// wave size it requires.
fn translate(f: &Fixture) -> (Module, HostShader, Option<u32>) {
    let (module, shader, wave) = translate_native(&native(f)).unwrap_or_else(|e| panic!("{}: {e}", f.name));
    if std::env::var_os("LARP_DIFFTEST_DUMP").is_some() {
        eprintln!("{} (wave size {wave:?}):\n{}", f.name, module.text());
    }
    (module, shader, wave)
}

fn bytes(dwords: &[u32]) -> Vec<u8> {
    dwords.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn dword(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[4 * at..4 * at + 4].try_into().expect("a dword"))
}

/// The program translated as [`translate`] translates a fixture (with `LARP_WAVE_FLOW`,
/// as that makes it: `emit_flowed`), or why the translator refuses it.
fn translate_native(native: &NativeProgram) -> Result<(Module, HostShader, Option<u32>), crate::ShaderError> {
    translate_as(native, super::emit_flowed)
}

/// The program in its per-lane form, whatever `LARP_WAVE_FLOW` says.
fn translate_plain(native: &NativeProgram) -> Result<(Module, HostShader, Option<u32>), crate::ShaderError> {
    translate_as(native, super::emit_program)
}

type Emit = fn(&crate::dxbc::Container, &NativeProgram, &ir::Program, &structure::Structured, &io::Io, &resource::Resources) -> Result<(HostShader, Option<u32>), crate::ShaderError>;

fn translate_as(native: &NativeProgram, emit: Emit) -> Result<(Module, HostShader, Option<u32>), crate::ShaderError> {
    let p = ir::build(&native.code, native.wave64, native.vgprs)?;
    let st = structure::structure(&p)?;
    let res = resource::track(&p, &native.layout, native.stage, Some(&st))?;
    let io = io::raise(&p, native)?;
    let c = crate::dxbc::Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };
    let (made, module) = capture(|| emit(&c, native, &p, &st, &io, &res));
    let (shader, wave) = made?;
    Ok((module.expect("a module was finished"), shader, wave))
}

fn run_host(module: &Module, shader: &HostShader, world: &World, wave: usize) -> World {
    host_run(module, shader, world, wave, THREADS)
}

/// Runs the translated `module` for `threads` threads on a host of
/// `wave`-lane waves, set up as `larp-gpu` sets a dispatch up: the user data
/// in `b0`, the table's list of heap slots in `t252`, no shift for them in
/// `t253`, the views in the heap.
fn host_run(module: &Module, shader: &HostShader, world: &World, wave: usize, threads: u32) -> World {
    host_run_in(module, shader, world, wave, threads, &[])
}

/// [`host_run`] with the threads at the places `order` gives them (`Host::order`).
fn host_run_in(module: &Module, shader: &HostShader, world: &World, wave: usize, threads: u32, order: &[u32]) -> World {
    let mut user = vec![0; shader.user_data_dwords() as usize];
    for &UserData { index, root, dword, .. } in &shader.user_data {
        user[index as usize] = match root {
            RootType::Constants => world.constants[dword as usize],
            RootType::Table => 8 * LIST_BYTE,
            RootType::Other(super::shader::USER_GROUP_BASE) => 0,
            RootType::Other(super::shader::USER_MEMORY_BASE) => MEMORY_BASE,
            // The address in the descriptor at `dword` of the table, as the console's
            // table has it (`console_run`): its low dword, then its high one.
            RootType::Other(super::shader::USER_VIEW_ADDRESS) => ((u64::from(dword) / 8 + 1) * console::BUFFER_SPACING) as u32,
            RootType::Other(high) if high == super::shader::USER_VIEW_ADDRESS + 1 => 0,
            other => panic!("user data of kind {other:?} is not supported"),
        };
    }
    let mut list = vec![0; LIST_BYTE as usize / 4];
    list.extend(SLOTS);
    let shifts = vec![0; SLOTS[1] as usize + 1];
    // The page directory: the page of the table is copy 1, from its first byte.
    let mut directory = vec![0; 2 * (TABLE as usize >> 16)];
    directory.extend([1, 0]);
    let space = u64::from(super::shader::ROOT_CBV_SPACE);
    let mut host = Host {
        wave,
        threads,
        order: order.to_vec(),
        group: 0,
        bound: HashMap::from([
            ((2, u64::from(super::shader::USER_DATA_SPACE), 0), 0),
            ((0, space, u64::from(super::shader::SLOT_TABLES)), 1),
            ((0, space, u64::from(super::shader::SLOT_SHIFTS)), 2),
            ((0, space, u64::from(super::shader::SLOT_MEMORY)), 3),
            ((1, space, u64::from(super::shader::SLOT_FAULTS)), 4),
        ]),
        heap: HashMap::from([(u64::from(MEMORY_BASE + 1), 5), (u64::from(SLOTS[0]), 6), (u64::from(SLOTS[1]), 7)]),
        buffers: vec![
            bytes(&user),
            bytes(&list),
            bytes(&shifts),
            bytes(&directory),
            vec![0; 4 * super::shader::MEMORY_FAULTS as usize],
            bytes(&table(world)),
            world.output.clone(),
            world.input.clone(),
        ],
    };
    module.run(&mut host);
    let input = host.buffers.pop().expect("the input");
    let output = host.buffers.pop().expect("the output");
    World { input, output, ..world.clone() }
}

/// The console's descriptor table at [`TABLE`]: the output buffer's descriptor, then the
/// input's.
fn table(world: &World) -> Vec<u32> {
    let descriptor = |k: u64, bytes: usize| [(k * console::BUFFER_SPACING) as u32, 0, bytes as u32, 0, 0, 0, 0, 0];
    [descriptor(1, world.output.len()), descriptor(2, world.input.len())].concat()
}

/// Runs the fixture's console code on the console's waves.
fn run_console(f: &Fixture, world: &World) -> World {
    console_run(&program(f), f.wave64, THREADS, false, world).0
}

/// Runs console `code` for `threads` threads on the console's waves (or
/// each thread `alone`, `console::Console::alone`): what it leaves, whether
/// its floats met a denormal, and whether a first-lane read met an empty
/// EXEC.
fn console_run(code: &[u8], wave64: bool, threads: u32, alone: bool, world: &World) -> (World, bool, bool) {
    let table = table(world);
    let mut sgprs = world.constants.to_vec();
    sgprs.extend([TABLE, 0]);
    let mut c = console::Console {
        wave64,
        threads,
        sgprs,
        memory: (TABLE.into(), bytes(&table)),
        buffers: vec![world.output.clone(), world.input.clone()],
        alone,
        width: 0,
        order: Vec::new(),
        denormals: false,
        no_first_lane: false,
    };
    c.run(code);
    let input = c.buffers.pop().expect("the input");
    let output = c.buffers.pop().expect("the output");
    (World { input, output, ..world.clone() }, c.denormals, c.no_first_lane)
}

/// Dwords every operation is tried on: zeros, infinities, NaNs (quiet,
/// signalling, with a payload), denormals, the least normal, ones, a half,
/// the largest float, the integers' extremes, floats at the edges of f16,
/// and counts around a dword's width.
const SPECIAL: [u32; 24] = [
    0,
    0x8000_0000,
    0x7F80_0000,
    0xFF80_0000,
    0x7FC0_0000,
    0x7F80_0001,
    0xFFC1_2345,
    1,
    0x007F_FFFF,
    0x8000_0001,
    0x0080_0000,
    0x3F80_0000,
    0xBF80_0000,
    0x3F00_0000,
    0x7F7F_FFFF,
    0x7FFF_FFFF,
    0xFFFF_FFFF,
    0x477F_F000,
    0x3300_0000,
    5,
    16,
    31,
    32,
    33,
];
/// Dispatches of pseudo-random inputs after those of the special values.
const RANDOM: usize = 16;

/// A xorshift32 step.
fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

/// The dispatches a fixture is run on: every pair of [`SPECIAL`] values in
/// `v1` and `v2` (with the special values in turn in `v3`), then [`RANDOM`]
/// dispatches of pseudo-random dwords from a fixed seed, every other one
/// with `v2` and `v3` below 64. `s1` is 0 in every fourth dispatch. A
/// fixture with a count in `s0` (a long loop) is run on the first alone.
fn worlds(f: &Fixture) -> Vec<World> {
    let mut seed = 0x9E37_79B9;
    let n = THREADS as usize;
    let pairs = SPECIAL.len() * SPECIAL.len();
    (0..if f.s0.is_some() { 1 } else { pairs / n + RANDOM })
        .map(|round| {
            let mut columns = vec![0; INPUTS * n];
            for lane in 0..n {
                let pair = round * n + lane;
                let small = if round % 2 == 1 { 63 } else { !0 };
                let random = [next(&mut seed), next(&mut seed) & small, next(&mut seed) & small];
                let special = [pair / SPECIAL.len(), pair, pair / 5].map(|at| SPECIAL[at % SPECIAL.len()]);
                for (column, value) in (if pair < pairs { special } else { random }).into_iter().enumerate() {
                    columns[column * n + lane] = value;
                }
            }
            let mut constants = std::array::from_fn(|_| next(&mut seed));
            constants[0] = f.s0.unwrap_or(constants[0]);
            if round % 4 == 3 {
                constants[1] = 0;
            }
            World { constants, input: bytes(&columns), output: bytes(&vec![0xDEAD_BEEF; (OUTPUTS + 1) * n]) }
        })
        .collect()
}

/// Panics with the first dword `got` and `want` differ in.
fn same(what: &str, world: &World, got: &World, want: &World) {
    if got == want {
        return;
    }
    let n = THREADS as usize;
    let (buffer, got, want) = if got.output == want.output { ("input", &got.input, &want.input) } else { ("output", &got.output, &want.output) };
    let at = (0..got.len() / 4).find(|&at| dword(got, at) != dword(want, at)).expect("the buffers differ");
    let inputs: Vec<String> = (0..INPUTS).map(|c| format!("v{} = {:#010x}", c + 1, dword(&world.input, c * n + at % n))).collect();
    panic!(
        "{what}: thread {} leaves {:#010x} in column {} of the {buffer} buffer, not {:#010x} (v8 to v11 are output columns 0 to 3); {}; s0..s3 = {:08x?}",
        at % n,
        dword(got, at),
        at / n,
        dword(want, at),
        inputs.join(", "),
        world.constants
    );
}

/// The host wave sizes a translation is run with: the one it requires;
/// else every one where it has no wave operation (no lane can tell), and
/// the console's own where it has.
fn waves(f: &Fixture, module: &Module, required: Option<u32>) -> Vec<usize> {
    match required {
        Some(n) => vec![n as usize],
        None if module.usage().wave_ops => vec![if f.wave64 { 64 } else { 32 }],
        // (a long loop: one size, or it takes most of the tests' time)
        None if f.s0.is_some() => vec![64],
        None => vec![1, 32, 64],
    }
}

/// Asserts that the fixture's translation, with the passes this process
/// runs, stores what its console code stores.
fn matches_console(f: &Fixture) {
    let (module, shader, wave) = translate(f);
    for (round, world) in worlds(f).iter().enumerate() {
        let want = run_console(f, world);
        for lanes in waves(f, &module, wave) {
            let got = run_host(&module, &shader, world, lanes);
            same(&format!("{} (dispatch {round}, host waves of {lanes})", f.name), world, &got, &want);
        }
    }
}

/// `LARP_SCALAR_MEMORY`: a scalar load of title memory at an address proven uniform stores
/// what the console stores with its handle marked non-uniform and without the mark, and
/// the unmarked index is one value for every wave (`dxil.rs` asserts that of every
/// unmarked handle). The directory stands still here: what the switch needs of the host.
#[test]
fn a_scalar_load_of_title_memory_matches_with_and_without_the_mark() {
    for on in [false, true] {
        let was = super::TEST_SCALAR_MEMORY.replace(Some(on));
        super::shader::HEAP_HANDLES.take();
        matches_console(&memory_load());
        let marked = super::shader::HEAP_HANDLES.take().iter().filter(|h| h.1).count();
        super::TEST_SCALAR_MEMORY.set(was);
        assert_eq!(marked, usize::from(!on));
    }
}

/// The variable that names the test a process was started for ([`alone`]).
const ALONE: &str = "LARP_DIFFTEST_ALONE";

/// Whether this process was started for the test `name` alone. Where it was
/// not, starts one with `settings` in its environment, in which the test
/// must pass: for what a process fixes once for every translation it makes
/// (`LARP_SHADER_OPT`, the host's kind).
fn alone(name: &str, settings: &[(&str, &str)]) -> bool {
    if std::env::var(ALONE).is_ok_and(|n| n == name) {
        return true;
    }
    let out = child(name, settings).wait_with_output().expect("the test binary runs");
    let text = [out.stdout, out.stderr].map(|o| String::from_utf8_lossy(&o).into_owned()).concat();
    assert!(out.status.success() && text.contains("1 passed"), "{name} with {settings:?}:\n{text}");
    false
}

/// A process started for the test `name` alone ([`alone`]), with `settings`
/// in its environment.
fn child(name: &str, settings: &[(&str, &str)]) -> std::process::Child {
    let exe = std::env::current_exe().expect("the test binary");
    std::process::Command::new(exe)
        .args([name, "--exact", "--nocapture", "--include-ignored"])
        .env(ALONE, name)
        .envs(settings.iter().copied())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the test binary runs")
}

/// A process without clean-up passes.
const PLAIN: &[(&str, &str)] = &[("LARP_SHADER_OPT", "0")];

/// The translator's equivalence, with the passes this process runs (every
/// one unless `LARP_SHADER_OPT` says otherwise).
#[test]
fn translations_match_the_console() {
    fixtures().iter().for_each(matches_console);
}

/// The same of the module as the lowering makes it.
#[test]
fn plain_translations_match_the_console() {
    if alone("emit::difftest::plain_translations_match_the_console", PLAIN) {
        assert_eq!(super::shader_opt(), 0);
        fixtures().iter().for_each(matches_console);
    }
}

/// The legacy product's guard in both its forms: the minimum of the
/// factors' magnitudes compared with zero, and what an RDNA 4 host gets,
/// two compares (`lower.rs` `legacy_mul`). The host's kind is the
/// process's (`set_host_rdna4`).
#[test]
fn both_legacy_product_guards_match_the_console() {
    if !alone("emit::difftest::both_legacy_product_guards_match_the_console", &[]) {
        return;
    }
    let f = &fixtures()[0];
    let minimum = "dx.op.binary.f32(36";
    assert!(translate(f).0.text().contains(minimum));
    matches_console(f);
    super::set_host_rdna4(true);
    assert!(!translate(f).0.text().contains(minimum));
    matches_console(f);
}

/// A legacy product by a finite constant other than zero asks only whether
/// the other factor is zero: one compare of that factor, no minimum of
/// magnitudes (`lower.rs` `legacy_mul`; the constant reaches it as an
/// `i32` immediate's bits, `Module::float_value`).
#[test]
fn a_legacy_product_by_a_constant_takes_one_compare() {
    if !alone("emit::difftest::a_legacy_product_by_a_constant_takes_one_compare", &[]) {
        return;
    }
    let product = Fixture { name: "legacy_mul_constant", wave64: false, s0: None, body: |a| {
        a.vop2(V_MUL_LEGACY_F32, 8, TWO, 1);
    } };
    let two_registers = Fixture { name: "legacy_mul_registers", wave64: false, s0: None, body: |a| {
        a.vop2(V_MUL_LEGACY_F32, 8, v(1), 2);
    } };
    let minimum = "dx.op.binary.f32(36";
    assert!(!translate(&product).0.text().contains(minimum));
    assert!(translate(&two_registers).0.text().contains(minimum));
    matches_console(&product);
}

/// The two forms of the legacy product `LARP_LEGACY_MUL_FORM` calls exact
/// store what the console stores, for every pair of special values.
#[test]
fn the_exact_legacy_product_forms_match_the_console() {
    for (name, form) in [
        ("emit::difftest::the_exact_legacy_product_forms_match_the_console", "or"),
        ("emit::difftest::the_exact_legacy_product_forms_match_the_console", "minabs"),
    ] {
        if alone(name, &[("LARP_LEGACY_MUL_FORM", form)]) {
            matches_console(&fixtures()[0]);
            return;
        }
    }
}

/// The fixtures of [`bytes_are_as_before_without_the_new_switches`]: the legacy product
/// of loads, the legacy products by what is certain of their factors, the multiply-adds.
fn products() -> Vec<Fixture> {
    let legacy = legacy_products().into_iter().map(|(f, _)| f);
    fixtures().into_iter().take(1).chain(legacy).chain([multiply_adds()]).collect()
}

/// With `LARP_LEGACY_MUL_PROOFS` and `LARP_FMA_FORM` unset the translation is byte for
/// byte what it was before they existed: the digests (BLAKE3) of these fixtures'
/// containers were taken at 04f6f6c, the commit before. A change of the lowering that is
/// meant to change them takes them anew.
#[test]
fn bytes_are_as_before_without_the_new_switches() {
    const BEFORE: [&str; 6] = [
        "e8f3448103b7ef589ebcc818a9c58f49be133e728f8e822425c28774ffb4d8b1",
        "c698820a6f2b710258493269fd4ee986a0b1c9b547218857926b34fa816d95ac",
        "5a1b1ec8835383d87201dc8dbab7866bc0e463fb941ebf95392012b7fdc6a143",
        "1a4b882f78ac60a90680423aacbd37d6eff6bca114aa4b6a006e37f7a3d09f11",
        "5334a8f6e4ca71275e4ea00f2193f0e79fd5c51a2319e247254ee56727cdbf05",
        "880b62bcfb7fd98475dbd9e1caaa93db9aa2a5af47fb345d9453a7fdd082df98",
    ];
    let digests: Vec<String> = products().iter().map(|f| blake3::hash(&translate(f).1.dxil).to_hex().to_string()).collect();
    assert_eq!(digests, BEFORE);
}

/// A console pixel program (`wave64` or wave32) that stores its lane's number
/// (`v_mbcnt_lo_u32_b32 v0, -1, 0`) at four times it in the raw view of its table (`s4`) and
/// exports nothing (`exp null`), translated by `emit` under `vars` (on a plain host): its module and DXIL.
fn lane_number_pixel(wave64: bool, vars: &[(&str, &str)]) -> (Module, HostShader) {
    use super::{HostModel, Options, with_options};
    let code = bytes(&[
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0xD765_0000,
        193 | 128 << 9,
        0x1A << 25 | 1 << 17 | 256 << 9 | 130,
        0xE000_0000 | 0x1C << 18 | 1 << 12,
        0x80 << 24 | 2 << 16 | 1,
        0xF800_1890,
        0,
        0xBF81_0000,
    ]);
    let table = RootParam { root: RootType::Table, table_offset_dwords: 0, sgprs: 1, base_register: 0, user_data: 4, slot: 1 };
    let view = UsedResource { kind: ResourceType::Uav, root: RootType::Table, table_offset_dwords: 0, lower_bound: 0, stride: 0, dwords: 4, user_data: 4, slot: 1 };
    let native = NativeProgram {
        stage: HwStage::Ps,
        wave64,
        vgprs: 4,
        mode: ModeBits::TITLE,
        layout: vec![table],
        used: vec![view],
        io: StageIo::Ps { inputs: Vec::new(), input_addr: 0, db_shader_control: 0, patches: Vec::new() },
        code,
    };
    let options = Options::from_vars(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned()), HostModel::default());
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let io = io::raise(&p, &native).expect("io::raise");
    let c = crate::dxbc::Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };
    let (made, module) = with_options(&options, || capture(|| super::emit(&c, &native, &p, &st, &io, &res)));
    (module.expect("a module"), made.expect("emit"))
}

/// [`lane_number_pixel`] of a wave32 program on host waves of 64 lanes, run by `dxil.rs`: each
/// lane stores the host's lane held to 32 (every lane from 32 on stores 32 at dword 32), as
/// before `LARP_LANE32` existed (the digest taken with the lowering of c5fffff, the commit before), and with
/// `LARP_LANE32=1` the console's, below 32 (LarpCity 00779b82: lanes 32 to 63 are lanes 0 to
/// 31 of a second console wave). On host waves of 32 both store the same; a wave64 program is
/// translated alike either way.
#[test]
fn a_wave32_pixel_programs_lane_number_on_host_waves_of_64() {
    const BEFORE: &str = "7189fc415cd535566d35de470496c81257bb431e951c58ce922527e9393cfd81";
    let stored = |(module, shader): &(Module, HostShader), wave| {
        let world = World { constants: [0; 4], input: vec![0; 4 * THREADS as usize], output: bytes(&[0xDEAD_BEEF; THREADS as usize]) };
        let out = host_run(module, shader, &world, wave, THREADS).output;
        (0..THREADS as usize).map(|k| dword(&out, k)).collect::<Vec<u32>>()
    };
    let host = lane_number_pixel(false, &[]);
    let console = lane_number_pixel(false, &[("LARP_LANE32", "1")]);
    assert_eq!(blake3::hash(&host.1.dxil).to_hex().as_str(), BEFORE);
    let held = (0..THREADS).map(|l| if l <= 32 { l } else { 0xDEAD_BEEF }).collect::<Vec<_>>();
    let below = (0..THREADS).map(|l| if l < 32 { l } else { 0xDEAD_BEEF }).collect::<Vec<_>>();
    assert_eq!(stored(&host, 64), held);
    assert_eq!(stored(&console, 64), below);
    assert_eq!(stored(&host, 32), stored(&console, 32));
    let wide = |vars: &[(&str, &str)]| lane_number_pixel(true, vars).1.dxil;
    assert_eq!(wide(&[]), wide(&[("LARP_LANE32", "1")]));
}

/// The legacy products by what is certain of their factors store what the console
/// stores, for every pair of special values, as the translator writes them today.
#[test]
fn legacy_products_of_known_factors_match_the_console() {
    legacy_products().iter().for_each(|(f, _)| matches_console(f));
}

/// With `LARP_LEGACY_MUL_PROOFS`, each fixture's legacy products lose the zero tests
/// said of it, no other, and the translation stores what the console stores for every
/// pair of special values; without it no product is touched. The legacy product of
/// loads and by a constant ([`fixtures`]) keeps what it has.
fn proved_products_match_the_console() {
    let loads = (fixtures().swap_remove(0), [0, 0, 2]);
    for (f, [none, one, kept]) in legacy_products().into_iter().chain([loads]) {
        let plain = translate(&f).0;
        assert_eq!(plain.legacy_proofs, [0; 4], "{}", f.name);
        let was = super::lower::TEST_LEGACY_MUL_PROOFS.replace(Some(true));
        let proved = translate(&f).0;
        assert_eq!(proved.legacy_proofs, [none, one, kept, 0], "{}", f.name);
        assert_eq!(proved.size() < plain.size(), none + one > 0, "{}", f.name);
        matches_console(&f);
        super::lower::TEST_LEGACY_MUL_PROOFS.set(was);
    }
}

/// [`proved_products_match_the_console`] with every clean-up pass.
#[test]
fn proved_legacy_products_match_the_console() {
    proved_products_match_the_console();
}

/// The same of the module as the lowering makes it, in both forms of the zero test
/// (the host's kind is the process's, `set_host_rdna4`).
#[test]
fn plain_proved_legacy_products_match_the_console_in_both_forms() {
    if !alone("emit::difftest::plain_proved_legacy_products_match_the_console_in_both_forms", PLAIN) {
        return;
    }
    assert_eq!(super::shader_opt(), 0);
    proved_products_match_the_console();
    super::set_host_rdna4(true);
    proved_products_match_the_console();
}

/// Legacy products with a factor from an operation that makes infinities of finite
/// numbers: a reciprocal, and a square root behind a bitcast and a magnitude's sign.
/// Translated only (the interpreters run neither).
fn legacy_products_of_infinities() -> Fixture {
    Fixture {
        name: "legacy_of_infinities",
        wave64: false,
        s0: None,
        body: |a| {
            a.vop1(V_RCP_F32, 4, v(1)).vop2(V_MUL_LEGACY_F32, 8, v(4), 2);
            a.vop1(V_SQRT_F32, 5, v(2)).vop2(V_MUL_LEGACY_F32, 9, v(3), 5);
        },
    }
}

/// `LARP_FAST_LEGACY_MUL=guarded` is not exact, and differs from the console exactly
/// where it is said to: a zero factor by an infinity or a NaN gives NaN, and by a
/// number of the other sign -0, where the console has +0; every other pair of special
/// values stores the console's bits. A factor from a reciprocal or a root keeps its
/// test. With `LARP_LEGACY_MUL_PROOFS` too, the proofs come first: a product proved to
/// need no test is theirs, every other one the mode makes plain, and the products of
/// counts, all proved, still store what the console stores.
#[test]
fn the_guarded_legacy_product_differs_by_zeros_signs_and_zeros_by_infinities() {
    if !alone("emit::difftest::the_guarded_legacy_product_differs_by_zeros_signs_and_zeros_by_infinities", &[("LARP_FAST_LEGACY_MUL", "guarded")]) {
        return;
    }
    let loads = Fixture { name: "legacy_mul_registers", wave64: false, s0: None, body: |a| {
        a.vop2(V_MUL_LEGACY_F32, 8, v(1), 2);
    } };
    let (module, shader, _) = translate(&loads);
    assert_eq!(module.legacy_proofs, [0, 0, 0, 1]);
    let (n, mut signs, mut nans, mut same) = (THREADS as usize, 0, 0, 0);
    for world in worlds(&loads) {
        let (want, got) = (run_console(&loads, &world), run_host(&module, &shader, &world, 64));
        for lane in 0..n {
            let (a, b) = (f32::from_bits(dword(&world.input, lane)), f32::from_bits(dword(&world.input, n + lane)));
            let (want, got) = (dword(&want.output, lane), dword(&got.output, lane));
            let (zero, other) = if a == 0.0 { (a, b) } else { (b, a) };
            match got {
                _ if got == want => same += 1,
                0x8000_0000 if want == 0 && zero == 0.0 && other.is_finite() && zero.is_sign_negative() != other.is_sign_negative() => signs += 1,
                _ if want == 0 && zero == 0.0 && !other.is_finite() && f32::from_bits(got).is_nan() => nans += 1,
                _ => panic!("{a:e} x {b:e}: {got:#010x}, the console {want:#010x}"),
            }
        }
    }
    println!("guarded: {same} products as the console's, {signs} are -0 for +0, {nans} are NaN for +0");
    assert!(signs > 0 && nans > 0 && same > signs + nans);
    let with_proofs = |f: &Fixture| {
        let was = super::lower::TEST_LEGACY_MUL_PROOFS.replace(Some(true));
        let proofs = translate(f).0.legacy_proofs;
        super::lower::TEST_LEGACY_MUL_PROOFS.set(was);
        proofs
    };
    // (a product that keeps its test is counted only where the proofs look at it)
    let infinities = legacy_products_of_infinities();
    assert_eq!((translate(&infinities).0.legacy_proofs, with_proofs(&infinities)), ([0; 4], [0, 0, 2, 0]));
    for (f, [none, one, kept]) in legacy_products() {
        assert_eq!(translate(&f).0.legacy_proofs, [0, 0, 0, none + one + kept], "{}", f.name);
        assert_eq!(with_proofs(&f), [none, 0, 0, one + kept], "{}", f.name);
    }
    super::lower::TEST_LEGACY_MUL_PROOFS.set(Some(true));
    matches_console(&legacy_products().swap_remove(0).0);
}

/// `LARP_FMA_FORM`: `fmad` is the translation without the switch; `split` and `fast`
/// write a product and a sum in the place of the FMad of [`multiply_adds`] (one after
/// the clean-up: its two are one value), `fast` with its flags, so that the clean-up
/// does not take its product for `v_mad_f32`'s. `split` stores what this interpreter's
/// FMad stores, which is not fused either: the form is what a driver that does not
/// fuse makes of `fmad`. None is checked against the console, whose fused result no
/// interpreter here has (`vir/rules.rs` has the counterexample).
#[test]
fn a_multiply_add_takes_the_form_that_is_named() {
    use super::lower::{FmaForm, TEST_FMA_FORM};
    let f = multiply_adds();
    let translated = |form: Option<FmaForm>| {
        let was = TEST_FMA_FORM.replace(form);
        let made = translate(&f);
        TEST_FMA_FORM.set(was);
        made
    };
    let fused = |module: &Module| module.text().matches("dx.op.tertiary.f32(46").count();
    let (unset, shader, _) = translated(None);
    let (fmad, split, fast) = (translated(Some(FmaForm::FMad)), translated(Some(FmaForm::Split)), translated(Some(FmaForm::Fast)));
    assert_eq!((fused(&unset), fused(&fmad.0), fused(&split.0), fused(&fast.0)), (1, 1, 0, 0));
    assert_eq!(fmad.1.dxil, shader.dxil);
    assert!(split.0.size() < fast.0.size() && split.1.dxil != fast.1.dxil && split.1.dxil != shader.dxil);
    for world in worlds(&f) {
        assert!(run_host(&split.0, &split.1, &world, 64) == run_host(&unset, &shader, &world, 64));
    }
}

/// The sets of passes tried: each alone, constants with dead code, and all.
const PASS_SETS: [u32; 8] = [opt::DEAD, opt::FOLD, opt::REUSE, opt::FACTS, opt::LOADS, opt::FIXED, opt::FOLD | opt::DEAD, opt::MODULE];

/// Every set of clean-up passes ([`PASS_SETS`]) leaves what a module
/// stores as it was, on every dispatch: the passes are
/// run over the module `Shader::finish` wrote without them (so after its
/// last steps, the loops' latches made one, not before them as a
/// translation with `LARP_SHADER_OPT` runs them; the translation with
/// every pass in its own place is [`translations_match_the_console`]'s).
/// The fixtures the console differs on are held to this too.
#[test]
fn passes_keep_every_result() {
    if !alone("emit::difftest::passes_keep_every_result", PLAIN) {
        return;
    }
    assert_eq!(super::shader_opt(), 0);
    for f in fixtures().into_iter().chain([long_loop()]) {
        let (plain, shader, wave) = translate(&f);
        let worlds = worlds(&f);
        // (the widest of the wave sizes: without wave operations no lane can tell)
        let lanes = waves(&f, &plain, wave).pop().expect("a wave size");
        let run = |module: &Module| -> Vec<World> { worlds.iter().map(|world| run_host(module, &shader, world, lanes)).collect() };
        let want = run(&plain);
        for passes in PASS_SETS {
            let (mut module, ..) = translate(&f);
            module.optimise(passes);
            assert!(passes != opt::MODULE || module.size() < plain.size(), "{}: the passes left the module as it was", f.name);
            for (round, (got, want)) in run(&module).iter().zip(&want).enumerate() {
                same(&format!("{} after passes {passes:#x} (dispatch {round}, host waves of {lanes})", f.name), &worlds[round], got, want);
            }
        }
    }
}

/// A known difference, kept as one: the console runs a loop for as long as
/// its code says; the translation leaves a compute loop at the back edge
/// that would start its 4,096th iteration (`lower.rs` `LOOP_LIMIT`, a
/// guard against loops that do not end on the host) through the loop's own
/// exit (`LARP_LOOP_EXIT`), and stores what the lane had by then. A
/// title's loop that runs longer is cut.
#[test]
fn a_loop_past_the_limit_is_cut() {
    // (with `LARP_LOOP_EXIT=0` such a lane returns from the program and stores nothing)
    if !super::loop_exit() {
        return;
    }
    let f = long_loop();
    let world = worlds(&f).swap_remove(0);
    let console = run_console(&f, &world);
    let (module, shader, wave) = translate(&f);
    let host = run_host(&module, &shader, &world, waves(&f, &module, wave)[0]);
    let n = THREADS as usize;
    for lane in 0..n {
        let v1 = dword(&world.input, lane);
        assert_eq!([dword(&console.output, lane), dword(&console.output, n + lane)], [v1.wrapping_mul(LONG), LONG], "console, thread {lane}");
        assert_eq!([dword(&host.output, lane), dword(&host.output, n + lane)], [v1.wrapping_mul(CUT), CUT], "host, thread {lane}");
    }
}


/// A disagreement found by these tests, kept as found. The console reads
/// the first lane of its own wave of 32; the translation of `first_lane`
/// calls `WaveReadLaneFirst` and requires no wave size, so it reads the
/// first lane of whatever wave the host runs (`lower.rs` `first_lane`:
/// "the first lane of this host wave"; `v_readfirstlane_b32` is not among
/// the instructions that make `Lower::new` require the console's waves).
/// Exact where the value read is the same in every lane.
#[test]
#[ignore = "known: v_readfirstlane_b32 becomes WaveReadLaneFirst with no WaveSize; on host waves of 64, thread 32 stores 0x007fffff in v8, the console 0x807fffff (v1 is 0x80000000 there and 0 in thread 0, v2 is 0x007fffff)"]
fn a_first_lane_read_on_waves_that_are_not_the_consoles() {
    let f = fixtures().into_iter().find(|f| f.name == "first_lane").expect("the fixture");
    let (module, shader, wave) = translate(&f);
    assert_eq!(wave, None, "the translation now requires a wave size: this test can go");
    for (round, world) in worlds(&f).iter().enumerate() {
        let want = run_console(&f, world);
        for lanes in [64, 1] {
            let got = run_host(&module, &shader, world, lanes);
            same(&format!("{} (dispatch {round}, host waves of {lanes})", f.name), world, &got, &want);
        }
    }
}
