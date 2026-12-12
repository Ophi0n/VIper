//! The semantics of a representative subset of GFX10 opcodes, one [`Entry`] each, by the
//! decoder's own names (`gfx10/opcodes.rs`).
//!
//! This is data. Every tool of `vir` asks it and holds no opcode of its own.
//!
//! Provenance. Each entry cites what public sources say of the opcode, paraphrased: AMD's
//! RDNA 2 ISA reference guide ([`AMD`]), the LLVM AMDGPU backend ([`LLVM`]), Mesa's ACO
//! ([`ACO`]) and the gem5 GPU model ([`GEM5`]). The sources were read as text on
//! 2026-12-09 (places are theirs of that day); nothing of them is copied. A cite with
//! [`Status::Differs`] is a source that says otherwise: the entry's `open` says which side
//! the entry took and why. No entry was run on hardware (`vir/probes`).
//!
//! The entries of [`more`] were added for translation validation
//! (`docs/viper/nuit/validation-traductions.md`), from gem5 and LLVM read on 2026-12-10
//! ([`GEM5_NOW`]); none of them comes from the translator's code.

use std::sync::OnceLock;

use super::spec::{Bin, Cite, Cond, Domain, Dst, Entry, Expr, Num, Region, Role, Status, Tri, Un, Write};
use super::types::Class;

pub const AMD: &str = "AMD, RDNA 2 Instruction Set Architecture reference guide (30 Nov 2020)";
pub const LLVM: &str = "LLVM AMDGPU backend (llvm-project main, llvm/lib/Target/AMDGPU)";
pub const ACO: &str = "Mesa ACO (mesa main, src/amd/compiler)";
pub const GEM5: &str = "gem5 Vega GPU model (stable 9d368896, src/arch/amdgpu/vega/insts)";
pub const GEM5_NOW: &str = "gem5 Vega GPU model (branch stable as read on 2026-12-10, src/arch/amdgpu/vega/insts)";
/// Read for VIper by another work of the same night (`docs/viper/nuit/references-isa.md`,
/// branch `viper/night`); cited as that document reports them.
pub const XML: &str = "AMD machine-readable ISA, RDNA 2 XML (as docs/viper/nuit/references-isa.md, 1.2, reads it)";
pub const ROCJITSU: &str = "AMD rocjitsu, rj-arith (rocm-systems 097bd950, as docs/viper/nuit/references-isa.md, 1.3, reads it)";

type E = Box<Expr>;

fn s(k: usize) -> E {
    Box::new(Expr::Src(k))
}
fn imm(x: u32) -> E {
    Box::new(Expr::Imm(x))
}
fn old() -> E {
    Box::new(Expr::Old)
}
fn un(op: Un, a: E) -> E {
    Box::new(Expr::Un(op, a))
}
fn bin(op: Bin, a: E, b: E) -> E {
    Box::new(Expr::Bin(op, a, b))
}
fn tri(op: Tri, a: E, b: E, c: E) -> E {
    Box::new(Expr::Tri(op, a, b, c))
}
fn cmp(c: Cond, n: Num, a: E, b: E) -> E {
    Box::new(Expr::Cmp(c, n, a, b))
}
fn select(c: E, t: E, f: E) -> E {
    Box::new(Expr::Select(c, t, f))
}
fn bit(mask: E) -> E {
    Box::new(Expr::MaskBit(mask))
}
fn nonzero(r: E) -> E {
    cmp(Cond::Lg, Num::U32, r, imm(0))
}

fn cite(source: &'static str, status: Status, place: &'static str, says: &'static str) -> Cite {
    Cite { source, place, says, status }
}
use Status::{Consistent as C, Differs as D, Verified as V};

fn make(name: &'static str, domain: Domain, roles: Vec<Role>, writes: Vec<Write>) -> Entry {
    Entry { name, domain, roles, writes, mode: false, mask_dwords: None, cites: Vec::new(), open: "" }
}

impl Entry {
    fn mode(mut self) -> Self {
        self.mode = true;
        self
    }
    fn cites(mut self, cites: &[Cite]) -> Self {
        self.cites.extend_from_slice(cites);
        self
    }
    fn open(mut self, open: &'static str) -> Self {
        self.open = open;
        self
    }
}

/// A vector instruction of `n` value sources that writes a VGPR under EXEC.
fn lane(name: &'static str, n: usize, value: E) -> Entry {
    let write = Write { dst: Dst::Operand(0), class: Class::Lane, value: Expr::Masked(value) };
    make(name, Domain::Lane, vec![Role::Value; n], vec![write])
}

/// A scalar instruction of `n` value sources; `scc` is what it sets SCC to.
#[allow(clippy::boxed_local)]
fn wave(name: &'static str, n: usize, value: E, scc: Option<E>) -> Entry {
    let mut writes = vec![Write { dst: Dst::Operand(0), class: Class::Wave, value: *value }];
    writes.extend(scc.map(|v| Write { dst: Dst::Scc, class: Class::Flag, value: *v }));
    make(name, Domain::Wave, vec![Role::Value; n], writes)
}

/// A scalar instruction whose SCC says the result is not zero.
fn wave_nz(name: &'static str, value: E) -> Entry {
    wave(name, 2, value.clone(), Some(nonzero(value)))
}

const OPEN_NAN: &str = "The payload and sign of a NaN result, and MODE as the console sets it (rounding, denormals, IEEE), are not public.";

fn scalar() -> Vec<Entry> {
    let add = || bin(Bin::Add, s(0), s(1));
    let overflow = cmp(Cond::Lt, Num::I32, bin(Bin::And, bin(Bin::Xor, s(0), add()), bin(Bin::Xor, s(1), add())), imm(0));
    let width = || bin(Bin::And, bin(Bin::Shr, s(1), imm(16)), imm(0x7F));
    let field = select(cmp(Cond::Ge, Num::U32, width(), imm(32)), bin(Bin::Shr, s(0), s(1)), tri(Tri::BfeU, s(0), s(1), width()));
    let scc_nz = |what: &'static str| cite(AMD, V, "section 12.2, SOP2", what);
    let shift = |name, op| {
        wave_nz(name, bin(op, s(0), s(1))).cites(&[
            scc_nz("shifts by S1[4:0]; SCC = result is not zero"),
            cite(GEM5, V, "sop2.cc, Inst_SOP2__S_LSHL_B32 and neighbours", "shift by the low five bits of source 1; SCC = result != 0"),
            cite(LLVM, C, "SOPInstructions.td, cshl_32/csrl_32/csra_32", "a 5-bit mask of the amount is redundant; Defs = [SCC]"),
        ])
    };
    let logic = |name, op, says| {
        wave_nz(name, bin(op, s(0), s(1))).cites(&[
            scc_nz(says),
            cite(GEM5, V, "sop2.cc, Inst_SOP2__S_AND_B32 and neighbours", "the bitwise result; SCC = result != 0"),
            cite(LLVM, C, "SOPInstructions.td", "matched from and/or/xor/and-not; Defs = [SCC]"),
        ])
    };
    let saveexec = |name, dwords| {
        let new = || Box::new(Expr::Both(s(0), Box::new(Expr::Exec)));
        let mut e = make(
            name,
            Domain::Wave,
            vec![Role::Mask],
            vec![
                Write { dst: Dst::Exec, class: Class::Mask, value: *new() },
                Write { dst: Dst::Operand(0), class: Class::Mask, value: Expr::Exec },
                Write { dst: Dst::Scc, class: Class::Flag, value: Expr::Any(new()) },
            ],
        );
        e.mask_dwords = Some(dwords);
        e.cites(&[
            cite(AMD, V, "section 12.4, SOP1", "D = EXEC; EXEC = S0 & EXEC; SCC = new EXEC is not zero"),
            cite(GEM5, V, "sop1.cc, Inst_SOP1__S_AND_SAVEEXEC_B64", "sdst = old EXEC; EXEC = src & old EXEC; SCC = new EXEC != 0"),
            cite(LLVM, C, "SOPInstructions.td", "Uses = [EXEC], Defs = [EXEC, SCC]; the b32 form is GFX10+"),
        ])
        .open("With EXEC as the destination the entry writes the saved mask last, as the hand-written interpreter does: no source says. The b32 form in a wave64 program: no source says what becomes of EXEC's high dword.")
    };
    let load = |name, dwords: u8| {
        let writes = (0..dwords).map(|k| Write { dst: Dst::Operand(k), class: Class::Wave, value: Expr::Load(Region::ByAddress, k) }).collect();
        make(name, Domain::Wave, vec![Role::Address, Role::Value], writes)
            .cites(&[
                cite(AMD, V, "sections 7.2.1 and 12.6", "ADDR = base + 21-bit signed offset + {SGPR | 0}; the two low bits are ignored"),
                cite(GEM5, V, "smem.cc, Inst_SMEM__S_LOAD_DWORD", "address = (base + offset) & ~3; one dword to SDATA"),
                cite(LLVM, C, "SMInstructions.td, smrd_load", "a plain load; GFX9+ has a 21-bit signed offset"),
            ])
            .open("A negative sum of offsets is undefined in AMD's guide.")
    };
    vec![
        wave("s_mov_b32", 1, s(0), None).cites(&[
            cite(AMD, V, "section 12.4", "D = S0; SCC unchanged"),
            cite(GEM5, V, "sop1.cc, Inst_SOP1__S_MOV_B32", "a copy; SCC untouched"),
        ]),
        wave("s_add_u32", 2, add(), Some(cmp(Cond::Lt, Num::U32, add(), s(0)))).cites(&[
            cite(AMD, V, "section 12.2", "SCC = unsigned carry out"),
            cite(GEM5, V, "sop2.cc, Inst_SOP2__S_ADD_U32", "wrapping add; SCC = 64-bit sum >= 2^32"),
            cite(ACO, C, "instruction selection of carries", "s_add_u32's SCC is used as the unsigned carry"),
        ]),
        wave("s_add_i32", 2, add(), Some(overflow)).cites(&[
            cite(AMD, V, "section 12.2", "SCC = signed overflow"),
            cite(GEM5, V, "sop2.cc, Inst_SOP2__S_ADD_I32", "SCC = operand signs equal and the result's differs"),
        ]),
        logic("s_and_b32", Bin::And, "D = S0 & S1; SCC = D is not zero"),
        logic("s_or_b32", Bin::Or, "D = S0 | S1; SCC = D is not zero"),
        logic("s_xor_b32", Bin::Xor, "D = S0 ^ S1; SCC = D is not zero"),
        logic("s_andn2_b32", Bin::AndNot, "D = S0 & ~S1; SCC = D is not zero"),
        shift("s_lshl_b32", Bin::Shl),
        shift("s_lshr_b32", Bin::Shr),
        shift("s_ashr_i32", Bin::Sar),
        wave("s_cselect_b32", 2, select(Box::new(Expr::Scc), s(0), s(1)), None).cites(&[
            cite(AMD, V, "section 12.2", "D = SCC ? S0 : S1; SCC not written"),
            cite(GEM5, V, "sop2.cc, Inst_SOP2__S_CSELECT_B32", "SCC ? s0 : s1"),
            cite(LLVM, V, "SOPInstructions.td, UniformSelect", "select SCC, src0, src1; Uses = [SCC]"),
        ]),
        wave("s_bfe_u32", 2, field.clone(), Some(nonzero(field)))
            .cites(&[
                cite(AMD, V, "section 12.2", "D = (S0 >> S1[4:0]) & ((1 << S1[22:16]) - 1); SCC = D is not zero"),
                cite(GEM5, V, "sop2.cc, Inst_SOP2__S_BFE_U32", "offset s1[4:0], width s1[22:16]; SCC = result != 0"),
                cite(ACO, V, "README-ISA.md", "the guides say s_bfe_* do not write SCC; they do"),
                cite(LLVM, D, "AMDGPUISelDAGToDAG.cpp, getBFE32 comment", "the offset is bits [5:0]"),
            ])
            .open("The entry takes five offset bits (AMD, gem5) against LLVM's comment of six. A width of 32 or more takes every bit left: AMD's formula read as arithmetic; gem5's C++ is undefined there."),
        saveexec("s_and_saveexec_b32", 1),
        saveexec("s_and_saveexec_b64", 2),
        load("s_load_dword", 1),
        load("s_load_dwordx2", 2),
        load("s_load_dwordx4", 4),
        load("s_load_dwordx8", 8),
        make(
            "s_buffer_load_dword",
            Domain::Wave,
            vec![Role::Descriptor, Role::Value],
            vec![Write { dst: Dst::Operand(0), class: Class::Wave, value: Expr::Load(Region::Buffer, 0) }],
        )
        .cites(&[
            cite(AMD, C, "sections 7.2.1 and 7.5", "base of 48 bits, stride, num_records from the descriptor; addr = (base + offset) & ~3; a dword out of range is not read"),
            cite(GEM5, D, "smem.cc, Inst_SMEM__S_BUFFER_LOAD_DWORD", "an offset past num_records is clamped to it and memory is read there"),
        ])
        .open("What an out-of-range read gives is not stated for scalar loads (zero is stated for vector buffer loads, section 8.1). The entry gives zero, as the translation does."),
    ]
}

fn vector() -> Vec<Entry> {
    let float2 = |name, op, place: &'static str, says: &'static str| lane(name, 2, bin(op, s(0), s(1))).mode().cites(&[cite(LLVM, C, "VOP2Instructions.td", place), cite(GEM5, V, "vop2.cc", says)]).open(OPEN_NAN);
    let int2 = |name, op, amd: &'static str| {
        lane(name, 2, bin(op, s(0), s(1))).cites(&[cite(AMD, V, "section 12.8, VOP2", amd), cite(GEM5, V, "vop2.cc / vop3.cc", "the same on typed lanes, lanes outside EXEC kept")])
    };
    let rev = |name, op| {
        lane(name, 2, bin(op, s(1), s(0))).cites(&[
            cite(AMD, V, "section 12.8", "D = S1 shifted by S0[4:0]"),
            cite(GEM5, V, "vop2.cc, Inst_VOP2__V_LSHLREV_B32 and neighbours", "s1 shifted by s0[4:0]"),
            cite(ACO, C, "instruction selection of shifts", "the rev forms take the amount as operand 0"),
        ])
    };
    let minmax = |name, op, says: &'static str| {
        lane(name, 2, bin(op, s(0), s(1)))
            .mode()
            .cites(&[
                cite(AMD, V, "section 12.8, V_MIN_F32 / V_MAX_F32", says),
                cite(GEM5, C, "vop2.cc, Inst_VOP2__V_MIN_F32 / V_MAX_F32", "the C library's fmin/fmax: a NaN gives the other operand; zeros left to the library"),
                cite(ACO, C, "aco_optimizer.cpp, create_med3_cb; opcode table", "number-returning (v_min_num_f32 from GFX12 on)"),
            ])
            .cites(&[cite(ROCJITSU, D, "tests/legacy_minmax_test.cpp; src/fp/minmax_impl.h", "declared of RDNA 1 to 3 hardware: of two NaNs, src0; with IEEE set a signalling NaN first, quieted")])
            .open("With MODE's IEEE bit a signalling NaN is quieted and returned instead (AMD, LLVM): the entry is the bit clear, and which the console sets is not public. Of two NaNs the entry gives src1 (AMD's pseudo-code, finding N2); rocjitsu declares src0 of RDNA 1 to 3 captures: `smt_expr::Nan::Captured` is that reading.")
    };
    let convert = |name, op, amd: &'static str, gem5: &'static str| {
        lane(name, 1, un(op, s(0))).mode().cites(&[cite(AMD, V, "section 12.9, VOP1", amd), cite(GEM5, C, "vop1.cc", gem5)])
    };
    let mut out = vec![
        lane("v_mov_b32", 1, s(0))
            .cites(&[
                cite(AMD, V, "section 12.9", "D = S0"),
                cite(GEM5, V, "vop1.cc, Inst_VOP1__V_MOV_B32", "a copy in the lanes of EXEC"),
                cite(ROCJITSU, D, "lib/arith/tests/fp/separately_rounded_mad_test.cpp; tests/dot/dot2_test.cpp", "NEG flips a source's sign bit before anything else, a NaN's included (RDNA 1 and RDNA 2 captures)"),
            ])
            .open("VOP3 `abs` and `neg` on a move: no source read says whether v_mov_b32 honours them. The entry takes them as on v_cndmask_b32 (whose `neg` LLVM folds from `fneg`, a sign-bit operation): the sign bit cleared, then flipped, nothing else read."),
        float2("v_add_f32", Bin::FAdd, "any_fadd, reads MODE", "host float addition per lane"),
        float2("v_sub_f32", Bin::FSub, "any_fsub, reads MODE", "host float subtraction per lane"),
        float2("v_mul_f32", Bin::FMul, "any_fmul, reads MODE", "a case table: with a zero or subnormal first factor the result is a signed zero (a denormal-flushing model)")
            .open("gem5 flushes a subnormal first factor; the entry keeps denormals (MODE decides on hardware). NaN payloads are not public."),
        lane("v_mul_legacy_f32", 2, bin(Bin::LegacyMul, s(0), s(1)))
            .mode()
            .cites(&[
                cite(LLVM, V, "AMDGPUInstCombineIntrinsic.cpp, amdgcn_fmul_legacy", "+0.0 when either operand is a zero of either sign, NaN and infinity included"),
                cite(AMD, V, "section 12.8", "DX9 rules: 0.0 times anything is 0.0"),
                cite(ACO, V, "README-ISA.md; aco_optimizer.cpp, label_instruction", "zero wins; x times a +0 constant folds to +0 unconditionally"),
                cite(GEM5, D, "vop2.cc, Inst_VOP2__V_MUL_LEGACY_F32", "a plain IEEE product: 0 times infinity is NaN"),
                cite(ROCJITSU, C, "src/fp/legacy_mul.cpp (a model for gfx1030, not calibrated)", "inputs flushed as MODE says, then +0 where a factor is a zero (C2: the test after the flush)"),
                cite(LLVM, C, "test/Transforms/InstCombine/AMDGPU/fmul_legacy.ll", "with denormals flushed a denormal is a logical zero to the legacy rule (C2)"),
            ])
            .open("gem5's model does not implement the legacy rule: the other sources agree, the entry follows them. +0 (C1): LLVM, NIR, rocjitsu, and a declared RDNA 1 capture of the neighbouring v_mad_legacy_f32. The zero test after the input flush (C2): LLVM, NIR, rocjitsu's model and that RDNA 1 capture; no RDNA 2 capture is public."),
        minmax("v_min_f32", Bin::FMin, "a NaN operand gives the other; of +0 and -0 the minimum is -0; else S0 < S1 ? S0 : S1"),
        minmax("v_max_f32", Bin::FMax, "a NaN operand gives the other; of +0 and -0 the maximum is +0"),
        lane("v_fma_f32", 3, tri(Tri::Fma, s(0), s(1), s(2)))
            .mode()
            .cites(&[
                cite(AMD, V, "section 12.11, VOP3", "fused multiply-add"),
                cite(LLVM, V, "VOP3Instructions.td", "any_fma"),
                cite(GEM5, V, "vop3.cc, Inst_VOP3__V_FMA_F32", "std::fma of the three sources"),
            ])
            .open(OPEN_NAN),
        lane("v_fmac_f32", 2, tri(Tri::Fma, s(0), s(1), old()))
            .mode()
            .cites(&[
                cite(AMD, V, "section 12.8", "D = S0 * S1 + D, fused"),
                cite(LLVM, V, "VOP2Instructions.td", "the destination is tied to the third operand; matched from fma"),
                cite(GEM5, V, "vop2.cc, Inst_VOP2__V_FMAC_F32", "reads vdst; std::fma(s0, s1, vdst)"),
            ])
            .open(OPEN_NAN),
        lane("v_mac_f32", 2, bin(Bin::FAdd, bin(Bin::FMul, s(0), s(1)), old()))
            .mode()
            .cites(&[
                cite(LLVM, C, "VOP2Instructions.td", "tied destination; any_fmad (not fused); only with HasMadMacF32Insts, which GFX10.3 lacks"),
                cite(GEM5, D, "vop2.cc, Inst_VOP2__V_MAC_F32", "std::fma(s0, s1, vdst): fused"),
                cite(ACO, D, "aco_ir.h", "v_mad_f32 and v_mac_f32 always flush denormals"),
            ])
            .open("AMD's guide lists it as removed from RDNA 2. Product and sum rounded apart (LLVM) against fused (gem5); denormals kept here against flushed (ACO)."),
        lane("v_mac_legacy_f32", 2, bin(Bin::FAdd, bin(Bin::LegacyMul, s(0), s(1)), old()))
            .mode()
            .cites(&[
                cite(LLVM, D, "VOP2Instructions.td, DecoderNamespace GFX10_B", "on GFX10.3 this opcode (VOP2 0x06) is v_fmac_legacy_f32, fused"),
                cite(ACO, D, "aco_opcodes.py; aco_ir.cpp", "0x06 is v_mac_legacy_f32 on GFX10 only, v_fmac_legacy_f32 from GFX10.3"),
                cite(XML, D, "amdgpu_isa_rdna2.xml", "VOP2 6 is V_FMAC_LEGACY_F32 on RDNA 2; V_MAC_LEGACY_F32 exists on RDNA 1 only"),
                cite(ROCJITSU, D, "codegen/execute/rj_arith_float.py (GFX10_LEGACY_FMA)", "gfx1030's V_FMAC_LEGACY_F32 is a fused multiply-add of +0 x 1 where a factor is zero, then + C"),
            ])
            .open("The decoder's name is GFX10.1's. If the console is GFX10.3 the opcode is the fused form, (a or b zero) ? +0 + D : fma(a, b, D): the entry and the lowering round the product first. Unverified either way."),
        int2("v_add_nc_u32", Bin::Add, "D = S0 + S1, no carry in or out"),
        int2("v_sub_nc_u32", Bin::Sub, "D = S0 - S1, no carry in or out"),
        int2("v_mul_lo_u32", Bin::Mul, "the low 32 bits of the product"),
        int2("v_and_b32", Bin::And, "D = S0 & S1"),
        int2("v_or_b32", Bin::Or, "D = S0 | S1"),
        int2("v_xor_b32", Bin::Xor, "D = S0 ^ S1"),
        int2("v_min_i32", Bin::MinI, "the signed minimum"),
        int2("v_max_i32", Bin::MaxI, "the signed maximum"),
        int2("v_min_u32", Bin::MinU, "the unsigned minimum"),
        int2("v_max_u32", Bin::MaxU, "the unsigned maximum"),
        rev("v_lshlrev_b32", Bin::Shl),
        rev("v_lshrrev_b32", Bin::Shr),
        rev("v_ashrrev_i32", Bin::Sar),
        lane("v_bfe_u32", 3, tri(Tri::BfeU, s(0), s(1), s(2))).cites(&[
            cite(AMD, V, "section 12.11", "D = (S0 >> S1[4:0]) & ((1 << S2[4:0]) - 1)"),
            cite(LLVM, V, "AMDGPUInstCombineIntrinsic.cpp, amdgcn_ubfe", "width & 31 == 0 gives 0; the hardware ignores the high bits of width and offset"),
            cite(GEM5, V, "vop3.cc, Inst_VOP3__V_BFE_U32", "five bits of each; width 0 gives 0"),
        ]),
        lane("v_bfe_i32", 3, tri(Tri::BfeI, s(0), s(1), s(2)))
            .cites(&[
                cite(LLVM, V, "AMDGPUInstCombineIntrinsic.cpp, amdgcn_sbfe", "offset + width < 32: shift left then arithmetic right; else an arithmetic shift by the offset"),
                cite(GEM5, C, "vop3.cc, Inst_VOP3__V_BFE_I32", "extends from the field's top bit; width 0 is undefined in its C++"),
                cite(AMD, D, "section 12.11", "the pseudo-code is the unsigned formula on signed operands: no sign extension shown"),
            ])
            .open("AMD's pseudo-code shows no sign extension; LLVM's folder and gem5 extend. The entry follows LLVM, as the lowering and the hand-written interpreter do."),
        make(
            "v_cndmask_b32",
            Domain::Lane,
            vec![Role::Value, Role::Value, Role::Mask],
            vec![Write { dst: Dst::Operand(0), class: Class::Lane, value: Expr::Masked(select(bit(s(2)), s(1), s(0))) }],
        )
        .cites(&[
            cite(AMD, V, "section 12.8", "D = VCC[lane] ? S1 : S0"),
            cite(LLVM, V, "SIInstructions.td, VOPSelectPat", "select c, t, f is V_CNDMASK(src0 = f, src1 = t, c)"),
            cite(ACO, V, "aco_select_nir_alu.cpp, emit_bcsel", "built as (else, then, condition)"),
            cite(GEM5, V, "vop2.cc, Inst_VOP2__V_CNDMASK_B32", "VCC[lane] ? s1 : s0; the VOP3 form takes the mask from source 2"),
        ]),
        {
            let sum = || bin(Bin::Add, s(0), s(1));
            let carry_in = || bit(s(2));
            let total = bin(Bin::Add, sum(), select(carry_in(), imm(1), imm(0)));
            let wraps = cmp(Cond::Lt, Num::U32, sum(), s(0));
            let carry = bin(Bin::Or, wraps, bin(Bin::And, carry_in(), cmp(Cond::Eq, Num::U32, sum(), imm(u32::MAX))));
            make(
                "v_add_co_ci_u32",
                Domain::Lane,
                vec![Role::Value, Role::Value, Role::Mask],
                vec![
                    Write { dst: Dst::Operand(0), class: Class::Lane, value: Expr::Masked(total) },
                    Write { dst: Dst::Carry, class: Class::Mask, value: Expr::Ballot(carry) },
                ],
            )
            .cites(&[
                cite(AMD, V, "sections 12.8 and 3.9", "D = S0 + S1 + VCC[lane]; VCC = carry out; VCC is fully written, there are no partial mask updates"),
                cite(LLVM, C, "VOP2Instructions.td, V_ADDC_U32", "Uses = [VCC, EXEC], Defs = [VCC]; the VOP3 form names both masks"),
                cite(GEM5, D, "vop2.cc, Inst_VOP2__V_ADDC_CO_U32", "the VOP2 form reads VCC first, so the bits of lanes outside EXEC are kept (its VOP3 form clears them)"),
            ])
            .open("The carry-out bits of lanes outside EXEC: cleared (AMD's general rule, gem5's VOP3 form) or kept (gem5's VOP2 form). The entry clears them.")
        },
        lane(
            "v_div_fmas_f32",
            3,
            select(bit(Box::new(Expr::Vcc)), bin(Bin::FMul, tri(Tri::Fma, s(0), s(1), s(2)), imm(0x4F80_0000)), tri(Tri::Fma, s(0), s(1), s(2))),
        )
        .mode()
        .cites(&[
            cite(AMD, V, "section 12.11", "fma(S0, S1, S2), times 2^32 where the lane's VCC bit is set; input denormals are not flushed"),
            cite(LLVM, V, "VOP3Instructions.td, comment at V_DIV_FMAS_F32", "src0 * src1 + src2, times 2^32 if vcc; Uses = [MODE, VCC, EXEC]"),
            cite(GEM5, D, "vop3.cc, Inst_VOP3__V_DIV_FMAS_F32", "computes the fma and writes nothing (the write is commented out)"),
        ])
        .open("The repo's lowering scales by 2^64 or 2^-64 by the exponent of source 2, not by 2^32: it differs from both sources that state the value. Hardware decides (vir/probes)."),
        make("v_readfirstlane_b32", Domain::Lane, vec![Role::Value], vec![Write { dst: Dst::Operand(0), class: Class::Wave, value: Expr::FirstLane(s(0)) }]).cites(&[
            cite(AMD, V, "section 12.9", "the lane of EXEC's lowest set bit, lane 0 when EXEC is zero; the read ignores EXEC"),
            cite(GEM5, V, "vop1.cc, Inst_VOP1__V_READFIRSTLANE_B32", "findLsbSet(EXEC), else lane 0; the result goes to an SGPR"),
            cite(ACO, C, "aco_ir.cpp, needs_exec_mask", "exec-dependent, unlike v_readlane"),
        ]),
        lane("v_cvt_f16_f32", 1, bin(Bin::WithLow, old(), un(Un::F32ToF16, s(0))))
            .mode()
            .cites(&[
                cite(ACO, V, "aco_ir.cpp, instr_is_16bit / get_subdword_definition_caps; aco_insert_fp_mode.cpp", "on GFX10+ the result keeps the upper 16 bits of the VGPR; rounding follows MODE's 16/64-bit field"),
                cite(LLVM, C, "AMDGPUISelDAGToDAG.cpp, fp16SrcZerosHighBits", "on gfx10 16-bit instructions preserve the high bits; fpround is never assumed to zero them there"),
                cite(GEM5, D, "vop1.cc, Inst_VOP1__V_CVT_F16_F32", "the VOP1 form writes a full dword with the upper half zero (a pre-GFX10 model); its VOP3 form keeps the other half"),
            ])
            .open("AMD's guide says nothing of the high half. The entry rounds to nearest even only; MODE's other rounding modes are refused, not modelled."),
        lane("v_cvt_f32_f16", 1, un(Un::F16ToF32, un(Un::Low, s(0)))).cites(&[
            cite(GEM5, V, "vop1.cc, Inst_VOP1__V_CVT_F32_F16", "the low 16 bits of the source lane, widened"),
            cite(ACO, C, "aco_insert_fp_mode.cpp", "ignores the rounding mode: exact"),
            cite(LLVM, C, "VOP1Instructions.td", "any_fpextend"),
        ]),
        convert("v_cvt_f32_i32", Un::FromI32, "signed integer to float", "a C cast, rounding as the host's mode"),
        convert("v_cvt_f32_u32", Un::FromU32, "unsigned integer to float", "a C cast, rounding as the host's mode"),
        convert("v_cvt_u32_f32", Un::ToU32, "out-of-range values and infinities saturate; NaN converts to 0", "NaN and -infinity give 0, +infinity the maximum; any exponent above 31 gives the maximum whatever the sign")
            .cites(&[cite(LLVM, C, "VOP1Instructions.td", "fp_to_uint; 'these i32 conversions naturally saturate'")])
            .open("gem5 saturates a large negative value to the maximum, not to 0: read as a flaw of the model (AMD and LLVM say saturation)."),
        convert("v_cvt_i32_f32", Un::ToI32, "out-of-range values and infinities saturate; NaN converts to 0", "NaN gives 0; an exponent above 30 saturates by sign; else truncation")
            .cites(&[cite(LLVM, C, "VOP1Instructions.td", "fp_to_sint; saturating selects it too")]),
    ];
    let float = [
        ("lt", Cond::Lt),
        ("eq", Cond::Eq),
        ("le", Cond::Le),
        ("gt", Cond::Gt),
        ("lg", Cond::Lg),
        ("ge", Cond::Ge),
        ("o", Cond::O),
        ("u", Cond::U),
        ("nge", Cond::Nge),
        ("nlg", Cond::Nlg),
        ("ngt", Cond::Ngt),
        ("nle", Cond::Nle),
        ("neq", Cond::Neq),
        ("nlt", Cond::Nlt),
    ];
    let int = [("lt", Cond::Lt), ("eq", Cond::Eq), ("le", Cond::Le), ("gt", Cond::Gt), ("ne", Cond::Lg), ("ge", Cond::Ge)];
    let kinds = [("f32", Num::F32, &float[..]), ("i32", Num::I32, &int[..]), ("u32", Num::U32, &int[..])];
    for (ty, num, conds) in kinds {
        for &(c, cond) in conds {
            for x in ["", "x"] {
                // (a table of this size is built once: the names live as long as the process)
                let name: &'static str = Box::leak(format!("v_cmp{x}_{c}_{ty}").into_boxed_str());
                let dst = if x.is_empty() { Dst::Operand(0) } else { Dst::Exec };
                let value = Expr::Ballot(cmp(cond, num, s(0), s(1)));
                let mut e = make(name, Domain::Lane, vec![Role::Value; 2], vec![Write { dst, class: Class::Mask, value }]);
                e.mode = num == Num::F32;
                out.push(e.cites(&compare_cites(x == "x")));
            }
        }
    }
    out
}

fn compare_cites(x: bool) -> Vec<Cite> {
    let mut cites = vec![
        cite(AMD, V, "section 3.9; section 12.10, VOPC", "VCC[n] = EXEC[n] & test: lanes outside EXEC are written 0; the N.. conditions and U hold for unordered operands"),
        cite(LLVM, V, "VOPCInstructions.td", "lt/eq/le/gt/lg/ge are the ordered predicates, o and u SETO and SETUO, nge/nlg/ngt/nle/neq/nlt the unordered ult/ueq/ule/ugt/une/uge"),
        cite(GEM5, V, "vopc.cc", "the C comparison per active lane, then all 64 bits written: inactive lanes 0"),
    ];
    if x {
        cites.push(cite(LLVM, V, "VOPCInstructions.td, VOPCX_Real_gfx10; FeatureNoSdstCMPX", "on GFX10 v_cmpx writes EXEC only"));
        cites.push(cite(ACO, V, "aco_assembler.cpp, emit_vop3_instruction; aco_validate.cpp", "from GFX10 on v_cmpx writes only EXEC"));
        cites.push(cite(GEM5, D, "vopc.cc, Inst_VOPC__V_CMPX_LT_F32", "writes VCC and EXEC (the GCN3 behaviour)"));
    }
    cites
}

fn not(x: E) -> E {
    bin(Bin::Xor, x, imm(u32::MAX))
}
fn u24(x: E) -> E {
    bin(Bin::And, x, imm(0xFF_FFFF))
}
fn i24(x: E) -> E {
    bin(Bin::Sar, bin(Bin::Shl, x, imm(8)), imm(8))
}
fn both(a: E, b: E) -> E {
    bin(Bin::And, a, b)
}
fn either(a: E, b: E) -> E {
    bin(Bin::Or, a, b)
}
fn ucmp(c: Cond, a: E, b: E) -> E {
    cmp(c, Num::U32, a, b)
}
fn one_if(b: E) -> E {
    select(b, imm(1), imm(0))
}
fn now(place: &'static str, says: &'static str) -> Cite {
    cite(GEM5_NOW, V, place, says)
}
fn now_c(place: &'static str, says: &'static str) -> Cite {
    cite(GEM5_NOW, C, place, says)
}

/// A scalar instruction that writes SCC alone.
fn flag(name: &'static str, value: Expr) -> Entry {
    make(name, Domain::Wave, vec![Role::Value; 2], vec![Write { dst: Dst::Scc, class: Class::Flag, value }])
}

/// A vector instruction that writes a VGPR under EXEC and a carry out (VOP3B).
fn carried(name: &'static str, roles: Vec<Role>, value: E, carry: E) -> Entry {
    let writes = vec![
        Write { dst: Dst::Operand(0), class: Class::Lane, value: Expr::Masked(value) },
        Write { dst: Dst::Carry, class: Class::Mask, value: Expr::Ballot(carry) },
    ];
    make(name, Domain::Lane, roles, writes)
}

/// Whether float `x` is of a class mask `m` names: bit 0 a signalling NaN, 1 a quiet
/// one, then -inf, -normal, -denormal, -0, +0, +denormal, +normal, +inf.
fn class(x: fn() -> E, m: fn() -> E) -> E {
    let a = || bin(Bin::And, x(), imm(0x7FFF_FFFF));
    let neg = || cmp(Cond::Lt, Num::I32, x(), imm(0));
    let pos = || cmp(Cond::Ge, Num::I32, x(), imm(0));
    let inf = || ucmp(Cond::Eq, a(), imm(0x7F80_0000));
    let normal = || both(ucmp(Cond::Ge, a(), imm(0x0080_0000)), ucmp(Cond::Lt, a(), imm(0x7F80_0000)));
    let denormal = || both(ucmp(Cond::Gt, a(), imm(0)), ucmp(Cond::Lt, a(), imm(0x0080_0000)));
    let zero = || ucmp(Cond::Eq, a(), imm(0));
    let classes = [
        both(ucmp(Cond::Gt, a(), imm(0x7F80_0000)), ucmp(Cond::Lt, a(), imm(0x7FC0_0000))),
        ucmp(Cond::Ge, a(), imm(0x7FC0_0000)),
        both(neg(), inf()),
        both(neg(), normal()),
        both(neg(), denormal()),
        both(neg(), zero()),
        both(pos(), zero()),
        both(pos(), denormal()),
        both(pos(), normal()),
        both(pos(), inf()),
    ];
    let named = |k: usize| ucmp(Cond::Lg, bin(Bin::And, m(), imm(1 << k)), imm(0));
    classes.into_iter().enumerate().map(|(k, c)| both(named(k), c)).reduce(either).expect("ten classes")
}

/// The entries added for translation validation: integer and bit operations, carries,
/// rounding and conversions, the scalar unit's, and a compare by class.
fn more() -> Vec<Entry> {
    use Bin::*;
    let int = |name, n, value, place, says| lane(name, n, value).cites(&[now(place, says)]);
    let min_max3 = |name, op| int(name, 3, bin(op, bin(op, s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_MIN3_I32 and neighbours", "chained std::min / std::max of the three");
    let med3 = |name, lo, hi, node| {
        lane(name, 3, bin(hi, bin(lo, s(0), s(1)), bin(lo, bin(hi, s(0), s(1)), s(2))))
            .cites(&[now_c("vop3.cc, Inst_VOP3__V_MED3_I32 / _U32", "median() of the three (the helper was not read)"), cite(LLVM, C, "VOP3Instructions.td", node)])
    };
    let rounding = |name, op, says| lane(name, 1, un(op, s(0))).mode().cites(&[now("vop1.cc, Inst_VOP1__V_FLOOR_F32 and neighbours", says)]).open(OPEN_NAN);
    let ubyte = |name, n: u32| {
        lane(name, 1, un(Un::FromU32, bin(And, bin(Shr, s(0), imm(8 * n)), imm(0xFF)))).cites(&[now("vop1.cc, Inst_VOP1__V_CVT_F32_UBYTE0 to 3", "the float of byte n of the source")])
    };
    let f3 = |name, op, says| {
        lane(name, 3, bin(op, bin(op, s(0), s(1)), s(2)))
            .mode()
            .cites(&[now_c("vop3.cc, Inst_VOP3__V_MIN3_F32 / V_MAX3_F32", says)])
            .open("As v_min_f32 and v_max_f32: MODE's IEEE bit, which the console sets, is not public.")
    };
    let sub_ci = |name, a: fn() -> E, b: fn() -> E, says| {
        let cin = || bit(s(2));
        carried(name, vec![Role::Value, Role::Value, Role::Mask], bin(Sub, bin(Sub, a(), b()), one_if(cin())), either(ucmp(Cond::Lt, a(), b()), both(cin(), ucmp(Cond::Eq, a(), b()))))
            .cites(&[
                now("vop2.cc, Inst_VOP2__V_SUBB_CO_U32 / V_SUBBREV_CO_U32", says),
                cite(GEM5_NOW, D, "vop2.cc, the same", "reads VCC first, so the borrow bits of lanes outside EXEC are kept"),
            ])
            .open("As v_add_co_ci_u32: the borrow bits of lanes outside EXEC are cleared here (AMD's general rule as v_add_co_ci_u32 cites it), kept by gem5's VOP2 form.")
    };
    let mut out = vec![
        int("v_subrev_nc_u32", 2, bin(Sub, s(1), s(0)), "vop2.cc, Inst_VOP2__V_SUBREV_U32", "src1 - src0, no carry"),
        int("v_not_b32", 1, not(s(0)), "vop1.cc, Inst_VOP1__V_NOT_B32", "~src"),
        int("v_xnor_b32", 2, not(bin(Xor, s(0), s(1))), "vop2.cc, Inst_VOP2__V_XNOR_B32", "~(src0 ^ src1) in the code (its comment describes a subtraction)"),
        lane("v_mul_hi_u32", 2, bin(MulHiU, s(0), s(1))).cites(&[now("vop3.cc, Inst_VOP3__V_MUL_HI_U32", "the high word of the unsigned 64-bit product"), cite(LLVM, C, "VOP3Instructions.td", "selected from mulhu")]),
        lane("v_mul_hi_i32", 2, bin(MulHiI, s(0), s(1))).cites(&[now("vop3.cc, Inst_VOP3__V_MUL_HI_I32", "the high word of the signed 64-bit product"), cite(LLVM, C, "VOP3Instructions.td", "selected from mulhs")]),
        lane("v_mul_u32_u24", 2, bin(Mul, u24(s(0)), u24(s(1)))).cites(&[now("vop2.cc, Inst_VOP2__V_MUL_U32_U24", "the low 24 bits of each, unsigned; the low word of the product"), cite(LLVM, C, "VOP2Instructions.td", "selected from AMDGPUmul_u24")]),
        lane("v_mul_i32_i24", 2, bin(Mul, i24(s(0)), i24(s(1)))).cites(&[now("vop2.cc, Inst_VOP2__V_MUL_I32_I24", "the low 24 bits of each, sign-extended; the low word of the product"), cite(LLVM, C, "VOP2Instructions.td", "selected from AMDGPUmul_i24")]),
        lane("v_mul_hi_u32_u24", 2, bin(MulHiU, u24(s(0)), u24(s(1)))).cites(&[now("vop2.cc, Inst_VOP2__V_MUL_HI_U32_U24", "the 24-bit fields, unsigned; the high word of the 64-bit product"), cite(LLVM, C, "VOP2Instructions.td", "selected from AMDGPUmulhi_u24")]),
        lane("v_mul_hi_i32_i24", 2, bin(MulHiI, i24(s(0)), i24(s(1)))).cites(&[now("vop2.cc, Inst_VOP2__V_MUL_HI_I32_I24", "the 24-bit fields, signed; the high word of the 64-bit product"), cite(LLVM, C, "VOP2Instructions.td", "selected from AMDGPUmulhi_i24")]),
        int("v_mad_u32_u24", 3, bin(Add, bin(Mul, u24(s(0)), u24(s(1))), s(2)), "vop3.cc, Inst_VOP3__V_MAD_U32_U24", "the 24-bit fields multiplied, unsigned, plus S2, wrapping"),
        int("v_mad_i32_i24", 3, bin(Add, bin(Mul, i24(s(0)), i24(s(1))), s(2)), "vop3.cc, Inst_VOP3__V_MAD_I32_I24", "the 24-bit fields multiplied, signed, plus S2, wrapping"),
        int("v_bfi_b32", 3, either(both(s(0), s(1)), bin(AndNot, s(2), s(0))), "vop3.cc, Inst_VOP3__V_BFI_B32", "(S0 & S1) | (~S0 & S2)"),
        int("v_bfm_b32", 2, bin(Shl, bin(Sub, bin(Shl, imm(1), s(0)), imm(1)), s(1)), "vop3.cc, Inst_VOP3__V_BFM_B32", "((1 << S0[4:0]) - 1) << S1[4:0]"),
        lane("v_alignbit_b32", 3, either(bin(Shr, s(1), s(2)), bin(Shl, bin(Shl, s(0), imm(1)), bin(Xor, s(2), imm(31)))))
            .cites(&[now("vop3.cc, Inst_VOP3__V_ALIGNBIT_B32", "{S0, S1} shifted right by S2[4:0], the low word"), cite(LLVM, C, "VOP3Instructions.td", "selected from fshr")]),
        lane("v_perm_b32", 3, tri(Tri::Perm, s(0), s(1), s(2))).cites(&[now_c("vop3.cc, Inst_VOP3__V_PERM_B32, its comment (the ISA's pseudo-code; permute() not read)", "each byte by a selector byte of S2 over {S0, S1}, S1 low: 0-7 a byte, 8-11 the sign of byte 1, 3, 5 or 7, 12 zero, 13 and above 0xFF")]),
        int("v_bcnt_u32_b32", 2, bin(Add, un(Un::Popcount, s(0)), s(1)), "vop3.cc, Inst_VOP3__V_BCNT_U32_B32", "popcount(S0) + S1"),
        int("v_bfrev_b32", 1, un(Un::BitRev, s(0)), "vop1.cc, Inst_VOP1__V_BFREV_B32", "the bits reversed"),
        lane("v_ffbh_u32", 1, un(Un::Ffbh, s(0))).cites(&[now_c("vop1.cc, Inst_VOP1__V_FFBH_U32", "findFirstOneMsb(src); its comment gives all ones for 0 (the helper not read)")]),
        lane("v_ffbl_b32", 1, un(Un::Ffbl, s(0))).cites(&[now_c("vop1.cc, Inst_VOP1__V_FFBL_B32", "findFirstOne(src) from bit 0; its comment gives all ones for 0 (the helper not read)")]),
        lane("v_ffbh_i32", 1, un(Un::FfbhI, s(0))).cites(&[now_c("vop1.cc, Inst_VOP1__V_FFBH_I32", "firstOppositeSignBit(src); its comment gives all ones for 0 and -1 (the helper not read)")]),
        int("v_add3_u32", 3, bin(Add, bin(Add, s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_ADD3_U32", "S0 + S1 + S2, wrapping"),
        int("v_lshl_add_u32", 3, bin(Add, bin(Shl, s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_LSHL_ADD_U32", "(S0 << S1[4:0]) + S2"),
        int("v_add_lshl_u32", 3, bin(Shl, bin(Add, s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_ADD_LSHL_U32", "(S0 + S1) << S2[4:0]"),
        int("v_lshl_or_b32", 3, either(bin(Shl, s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_LSHL_OR_B32", "(S0 << S1[4:0]) | S2"),
        int("v_and_or_b32", 3, either(both(s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_AND_OR_B32", "(S0 & S1) | S2"),
        int("v_or3_b32", 3, either(either(s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_OR3_B32", "S0 | S1 | S2"),
        lane("v_xor3_b32", 3, bin(Xor, bin(Xor, s(0), s(1)), s(2)))
            .cites(&[cite(GEM5_NOW, Status::Unverified, "vop3.cc", "absent from the Vega model; LLVM's pattern line for it was not read")])
            .open("No source read states it: the entry is the name's reading, as v_or3_b32's."),
        int("v_xad_u32", 3, bin(Add, bin(Xor, s(0), s(1)), s(2)), "vop3.cc, Inst_VOP3__V_XAD_U32", "(S0 ^ S1) + S2"),
        min_max3("v_min3_i32", MinI),
        min_max3("v_max3_i32", MaxI),
        min_max3("v_min3_u32", MinU),
        min_max3("v_max3_u32", MaxU),
        med3("v_med3_i32", MinI, MaxI, "selected from AMDGPUsmed3"),
        med3("v_med3_u32", MinU, MaxU, "selected from AMDGPUumed3"),
        lane("v_subrev_f32", 2, bin(FSub, s(1), s(0))).mode().cites(&[now("vop2.cc, Inst_VOP2__V_SUBREV_F32", "src1 - src0, IEEE")]).open(OPEN_NAN),
        f3("v_min3_f32", FMin, "fmin(fmin(S0, S1), S2), the C library's: a NaN gives the other operand"),
        f3("v_max3_f32", FMax, "fmax(fmax(S0, S1), S2), the C library's: a NaN gives the other operand"),
        lane("v_med3_f32", 3, tri(Tri::FMed3, s(0), s(1), s(2)))
            .mode()
            .cites(&[
                cite(LLVM, V, "AMDGPUInstCombineIntrinsic.cpp, amdgcn_fmed3 and its comments", "with MODE's IEEE bit clear a NaN operand gives the minimum of the other two; else the median"),
                now_c("vop3.cc, Inst_VOP3__V_MED3_F32", "median() of the three after the modifiers (the helper not read)"),
            ])
            .open("With the IEEE bit set a signalling NaN in S0 or S1 gives S2 and one in S2 gives it quieted (LLVM): the entry is the bit clear, which the console's MODE does not say. Zeros of both signs are ordered as v_min_f32 and v_max_f32 order them: no source read says."),
        rounding("v_floor_f32", Un::Floor, "std::floor of the source"),
        rounding("v_ceil_f32", Un::Ceil, "std::ceil of the source"),
        rounding("v_trunc_f32", Un::Trunc, "std::trunc of the source"),
        rounding("v_rndne_f32", Un::Rndne, "roundNearestEven of the source"),
        lane("v_fract_f32", 1, un(Un::Fract, s(0)))
            .mode()
            .cites(&[
                now("vop1.cc, Inst_VOP1__V_FRACT_F32, its comment (the ISA's text)", "S0 - floor(S0)"),
                cite(GEM5_NOW, D, "vop1.cc, Inst_VOP1__V_FRACT_F32, its code", "std::modf: the fraction keeps the input's sign (-1.5 gives -0.5)"),
                cite(LLVM, D, "IntrinsicsAMDGPU.td, int_amdgcn_fract's comment", "on SI and CI the instruction mishandles infinities and may return 1.0; from VI it is fit for OpenCL's fract, which stays below 1"),
            ])
            .open("The entry is the ISA's text: S0 - floor(S0) rounded, 1.0 for a tiny negative input, a NaN for an infinity. LLVM implies the RDNA 2 instruction stays below 1 and treats infinities otherwise: not settled."),
        lane("v_rcp_f32", 1, un(Un::Rcp, s(0)))
            .mode()
            .cites(&[now_c("vop1.cc, Inst_VOP1__V_RCP_F32", "1.0 / src, a plain division"), cite(LLVM, C, "AMDGPUInstCombineIntrinsic.cpp, amdgcn_rcp", "a constant operand is folded to a value (evaluateRcp)")])
            .open("The hardware's reciprocal is an approximation (one ULP, as AMD documents it; the guide was not re-read for this entry): the entry is the correctly rounded quotient."),
        lane("v_cvt_flr_i32_f32", 1, un(Un::ToI32, un(Un::Floor, s(0))))
            .mode()
            .cites(&[now_c("vop1.cc, Inst_VOP1__V_CVT_FLR_I32_F32", "(int)floor(src), no guard")])
            .open("Out of range and NaN as v_cvt_i32_f32 (saturating, 0 for a NaN): no source read says it for this opcode."),
        lane("v_cvt_rpi_i32_f32", 1, un(Un::ToI32, un(Un::Floor, bin(FAdd, s(0), imm(0x3F00_0000)))))
            .mode()
            .cites(&[now_c("vop1.cc, Inst_VOP1__V_CVT_RPI_I32_F32", "(int)floor(src + 0.5), no guard")])
            .open("The sum is rounded as a float addition (gem5's); whether the hardware adds exactly is not stated. Out of range as v_cvt_i32_f32."),
        ubyte("v_cvt_f32_ubyte0", 0),
        ubyte("v_cvt_f32_ubyte1", 1),
        ubyte("v_cvt_f32_ubyte2", 2),
        ubyte("v_cvt_f32_ubyte3", 3),
        lane("v_cvt_pkrtz_f16_f32", 2, either(bin(Shl, un(Un::F32ToF16Rtz, s(1)), imm(16)), un(Un::F32ToF16Rtz, s(0))))
            .cites(&[
                cite(LLVM, V, "AMDGPUInstCombineIntrinsic.cpp, amdgcn_cvt_pkrtz", "each float to a half toward zero, the first operand in the low half"),
                cite(GEM5_NOW, Status::Unverified, "vop3.cc, Inst_VOP3__V_CVT_PKRTZ_F16_F32", "not implemented (panics); its comment names rounding toward zero"),
            ])
            .open("MODE's f16 denormal and FP16_OVFL bits: the entry keeps half denormals and gives the largest half past it, as rounding toward zero does."),
        lane("v_mad_legacy_f32", 3, bin(FAdd, bin(LegacyMul, s(0), s(1)), s(2)))
            .mode()
            .cites(&[
                cite(GEM5_NOW, D, "vop3.cc, Inst_VOP3__V_MAD_LEGACY_F32", "std::fma of the three: the zero rule its comment names is not implemented"),
                cite(LLVM, D, "VOP3Instructions.td, GFX10.3 opcode 0x140 (docs/viper/lab/preuves-smt.md, C4)", "on GFX10.3 the opcode is v_fma_legacy_f32, fused"),
                cite(XML, D, "amdgpu_isa_rdna2.xml", "VOP3 320 (0x140) is V_FMA_LEGACY_F32 on RDNA 2; V_MAD_LEGACY_F32 exists on RDNA 1 only"),
                cite(ROCJITSU, D, "tests/fp/separately_rounded_mad_test.cpp (declared RX 5700 XT capture)", "RDNA 1's V_MAD_LEGACY_F32 rounds twice, +0 for a zero factor, the test after the flush; the RDNA 2 slot is the fused form"),
            ])
            .open("The decoder's name is GFX10.1's, after ACO's one gfx10 column. AMD's guide and XML, LLVM and rocjitsu say GFX10.3's slot is the fused v_fma_legacy_f32: (a or b zero) ? +0 + c : fma(a, b, c), `smt_fp::fused_legacy`. The entry, the hand-written interpreter and the translation all round the product first: the top suspect translation (T3/C4), 22 823 static instructions of the title."),
        lane("v_fma_mix_f32", 3, tri(Tri::Fma, s(0), s(1), s(2)))
            .mode()
            .cites(&[now_c(
                "vop3p.cc, Inst_VOP3P__V_MAD_MIX_F32 (Vega's name of the opcode)",
                "the fused product and sum; op_sel_hi makes a source a half, op_sel its high half, neg_hi an absolute value",
            )])
            .open("A source's half and modifiers are bound by `spec::bind_modified`, not by the entry. gem5 does not apply NEG; the binding negates, as the field's name says."),
        carried("v_add_co_u32", vec![Role::Value; 2], bin(Add, s(0), s(1)), ucmp(Cond::Lt, bin(Add, s(0), s(1)), s(0)))
            .cites(&[now("vop2.cc, Inst_VOP2__V_ADD_CO_U32", "the wrapping sum; the carry bit is set where the 64-bit sum reaches 2^32")]),
        carried("v_sub_co_u32", vec![Role::Value; 2], bin(Sub, s(0), s(1)), ucmp(Cond::Gt, s(1), s(0))).cites(&[now("vop2.cc, Inst_VOP2__V_SUB_CO_U32", "src0 - src1; the borrow where src1 > src0")]),
        carried("v_subrev_co_u32", vec![Role::Value; 2], bin(Sub, s(1), s(0)), ucmp(Cond::Gt, s(0), s(1))).cites(&[now("vop2.cc, Inst_VOP2__V_SUBREV_CO_U32", "src1 - src0; the borrow where src0 > src1")]),
        sub_ci("v_sub_co_ci_u32", || s(0), || s(1), "src0 - src1 - VCC[lane]; the borrow where src1 + borrow in > src0"),
        sub_ci("v_subrev_co_ci_u32", || s(1), || s(0), "src1 - src0 - VCC[lane]; the borrow where src0 + borrow in > src1"),
    ];
    out.extend(scalar_more());
    for x in ["", "x"] {
        let name: &'static str = Box::leak(format!("v_cmp{x}_class_f32").into_boxed_str());
        let dst = if x.is_empty() { Dst::Operand(0) } else { Dst::Exec };
        let value = Expr::Ballot(class(|| s(0), || s(1)));
        let mut cites = vec![
            now("vopc.cc, Inst_VOPC__V_CMP_CLASS_F32", "bit 0 signalling NaN, 1 quiet NaN, 2 -inf, 3 -normal, 4 -denormal, 5 -0, 6 +0, 7 +denormal, 8 +normal, 9 +inf"),
            cite(GEM5_NOW, D, "vopc.cc, the same", "both NaN bits test isnan: signalling and quiet NaNs are not told apart"),
            cite(LLVM, C, "AMDGPUInstCombineIntrinsic.cpp, amdgcn_class", "a constant mask becomes is.fpclass of the mask's ten low bits, whose bits mean the same classes"),
        ];
        cites.extend(compare_cites(x == "x").into_iter().filter(|c| c.source != LLVM));
        out.push(make(name, Domain::Lane, vec![Role::Value; 2], vec![Write { dst, class: Class::Mask, value }]).cites(&cites).open("Whether MODE's denormal flush makes a denormal a zero for the class test: no source read says; the entry reads the bits as they are."));
    }
    out
}

fn scalar_more() -> Vec<Entry> {
    use Bin::*;
    let nz = |what: E| nonzero(what);
    let g = |name, value: fn() -> E, scc: bool, place, says| wave(name, 2, value(), scc.then(|| nz(value()))).cites(&[now(place, says)]);
    let g1 = |name, value: fn() -> E, scc: bool, place, says| wave(name, 1, value(), scc.then(|| nz(value()))).cites(&[now(place, says)]);
    let chosen = |name, op, c, num, place, says| wave(name, 2, bin(op, s(0), s(1)), Some(cmp(c, num, s(0), s(1)))).cites(&[now(place, says)]);
    let width = || bin(Bin::And, bin(Bin::Shr, s(1), imm(16)), imm(0x7F));
    let field = || select(cmp(Cond::Ge, Num::U32, width(), imm(32)), bin(Bin::Sar, s(0), s(1)), tri(Tri::BfeI, s(0), s(1), width()));
    let sum = || bin(Add, s(0), s(1));
    let mut out = vec![
        wave("s_sub_u32", 2, bin(Sub, s(0), s(1)), Some(ucmp(Cond::Gt, s(1), s(0)))).cites(&[now("sop2.cc, Inst_SOP2__S_SUB_U32", "S0 - S1; SCC = S1 > S0, a borrow")]),
        wave("s_sub_i32", 2, bin(Sub, s(0), s(1)), Some(cmp(Cond::Lt, Num::I32, both(bin(Xor, s(0), s(1)), bin(Xor, s(0), bin(Sub, s(0), s(1)))), imm(0))))
            .cites(&[now("sop2.cc, Inst_SOP2__S_SUB_I32", "S0 - S1; SCC = signed overflow: the operands' signs differ and the result's is not S0's")]),
        wave("s_addc_u32", 2, bin(Add, sum(), one_if(Box::new(Expr::Scc))), Some(either(ucmp(Cond::Lt, sum(), s(0)), both(Box::new(Expr::Scc), ucmp(Cond::Eq, sum(), imm(u32::MAX))))))
            .cites(&[now("sop2.cc, Inst_SOP2__S_ADDC_U32", "S0 + S1 + SCC; SCC = the carry out of the 64-bit sum")]),
        wave("s_subb_u32", 2, bin(Sub, bin(Sub, s(0), s(1)), one_if(Box::new(Expr::Scc))), Some(either(ucmp(Cond::Lt, s(0), s(1)), both(Box::new(Expr::Scc), ucmp(Cond::Eq, s(0), s(1))))))
            .cites(&[
                now("sop2.cc, Inst_SOP2__S_SUBB_U32", "S0 - S1 - SCC; SCC = (S1 + SCC) > S0"),
                cite(GEM5_NOW, D, "sop2.cc, the same", "the comparison is of 32-bit words: S1 = 0xFFFFFFFF with SCC set wraps to 0 and gives no borrow"),
            ])
            .open("The entry takes the borrow of the true difference (S1 + SCC as a 33-bit number), not gem5's wrapped sum."),
        g("s_mul_i32", || bin(Mul, s(0), s(1)), false, "sop2.cc, Inst_SOP2__S_MUL_I32", "the low word of the product; SCC not written"),
        g("s_mul_hi_u32", || bin(MulHiU, s(0), s(1)), false, "sop2.cc, Inst_SOP2__S_MUL_HI_U32", "the high word of the unsigned product; SCC not written"),
        g("s_mul_hi_i32", || bin(MulHiI, s(0), s(1)), false, "sop2.cc, Inst_SOP2__S_MUL_HI_I32", "the high word of the signed product; SCC not written"),
        chosen("s_min_i32", MinI, Cond::Lt, Num::I32, "sop2.cc, Inst_SOP2__S_MIN_I32", "the signed minimum; SCC = S0 < S1"),
        chosen("s_min_u32", MinU, Cond::Lt, Num::U32, "sop2.cc, Inst_SOP2__S_MIN_U32", "the unsigned minimum; SCC = S0 < S1"),
        chosen("s_max_i32", MaxI, Cond::Gt, Num::I32, "sop2.cc, Inst_SOP2__S_MAX_I32", "the signed maximum; SCC = S0 > S1"),
        chosen("s_max_u32", MaxU, Cond::Gt, Num::U32, "sop2.cc, Inst_SOP2__S_MAX_U32", "the unsigned maximum; SCC = S0 > S1"),
        g("s_orn2_b32", || either(s(0), not(s(1))), true, "sop2.cc, Inst_SOP2__S_ORN2_B32", "S0 | ~S1; SCC = result != 0"),
        g("s_nand_b32", || not(both(s(0), s(1))), true, "sop2.cc, Inst_SOP2__S_NAND_B32", "~(S0 & S1); SCC = result != 0"),
        g("s_nor_b32", || not(either(s(0), s(1))), true, "sop2.cc, Inst_SOP2__S_NOR_B32", "~(S0 | S1); SCC = result != 0"),
        g("s_xnor_b32", || not(bin(Xor, s(0), s(1))), true, "sop2.cc, Inst_SOP2__S_XNOR_B32", "~(S0 ^ S1); SCC = result != 0"),
        g("s_absdiff_i32", || {
            let d = || bin(Sub, s(0), s(1));
            select(cmp(Cond::Lt, Num::I32, d(), imm(0)), bin(Sub, imm(0), d()), d())
        }, true, "sop2.cc, Inst_SOP2__S_ABSDIFF_I32", "abs(S0 - S1); SCC = result != 0"),
        g("s_bfm_b32", || bin(Shl, bin(Sub, bin(Shl, imm(1), s(0)), imm(1)), s(1)), false, "sop2.cc, Inst_SOP2__S_BFM_B32", "((1 << S0[4:0]) - 1) << S1[4:0]; SCC not written"),
        wave("s_bfe_i32", 2, field(), Some(nz(field())))
            .cites(&[now_c("sop2.cc, Inst_SOP2__S_BFE_I32", "offset S1[4:0], width S1[22:16], the field sign-extended; SCC = result != 0; a width of 32 or more overflows its shift")])
            .open("As s_bfe_u32: a width of 32 or more takes every bit from the offset up (sign included)."),
        g1("s_not_b32", || not(s(0)), true, "sop1.cc, Inst_SOP1__S_NOT_B32", "~S0; SCC = result != 0"),
        g1("s_abs_i32", || select(cmp(Cond::Lt, Num::I32, s(0), imm(0)), bin(Sub, imm(0), s(0)), s(0)), true, "sop1.cc, Inst_SOP1__S_ABS_I32", "abs(S0); SCC = result != 0"),
        g1("s_brev_b32", || un(Un::BitRev, s(0)), false, "sop1.cc, Inst_SOP1__S_BREV_B32", "the bits reversed; SCC not written"),
        g1("s_bcnt1_i32_b32", || un(Un::Popcount, s(0)), true, "sop1.cc, Inst_SOP1__S_BCNT1_I32_B32", "the count of ones; SCC = result != 0"),
        g1("s_bcnt0_i32_b32", || un(Un::Popcount, not(s(0))), true, "sop1.cc, Inst_SOP1__S_BCNT0_I32_B32", "the count of zeros; SCC = result != 0"),
        wave("s_ff1_i32_b32", 1, un(Un::Ffbl, s(0)), None).cites(&[now_c("sop1.cc, Inst_SOP1__S_FF1_I32_B32", "findFirstOne(S0) from bit 0, -1 for none per its comment; SCC not written")]),
        wave("s_flbit_i32_b32", 1, un(Un::Ffbh, s(0)), None).cites(&[now_c("sop1.cc, Inst_SOP1__S_FLBIT_I32_B32", "countZeroBitsMsb(S0) (the helper not read); SCC not written")]),
        wave("s_flbit_i32", 1, un(Un::FfbhI, s(0)), None).cites(&[now_c("sop1.cc, Inst_SOP1__S_FLBIT_I32", "firstOppositeSignBit(S0), -1 for 0 and -1 per its comment; SCC not written")]),
        g1("s_sext_i32_i8", || bin(Sar, bin(Shl, s(0), imm(24)), imm(24)), false, "sop1.cc, Inst_SOP1__S_SEXT_I32_I8", "bits 7:0 sign-extended; SCC not written"),
        wave("s_bitset0_b32", 1, bin(AndNot, old(), bin(Shl, imm(1), s(0))), None).cites(&[now("sop1.cc, Inst_SOP1__S_BITSET0_B32", "D[S0[4:0]] = 0; SCC not written")]),
        wave("s_bitset1_b32", 1, either(old(), bin(Shl, imm(1), s(0))), None).cites(&[now("sop1.cc, Inst_SOP1__S_BITSET1_B32", "D[S0[4:0]] = 1; SCC not written")]),
        flag("s_bitcmp0_b32", *ucmp(Cond::Eq, both(bin(Shr, s(0), s(1)), imm(1)), imm(0))).cites(&[now("sopc.cc, Inst_SOPC__S_BITCMP0_B32", "SCC = bit S1[4:0] of S0 is 0")]),
        flag("s_bitcmp1_b32", *ucmp(Cond::Lg, both(bin(Shr, s(0), s(1)), imm(1)), imm(0))).cites(&[now("sopc.cc, Inst_SOPC__S_BITCMP1_B32", "SCC = bit S1[4:0] of S0 is 1")]),
    ];
    let conds = [("eq", Cond::Eq), ("lg", Cond::Lg), ("gt", Cond::Gt), ("ge", Cond::Ge), ("lt", Cond::Lt), ("le", Cond::Le)];
    for (ty, num) in [("i32", Num::I32), ("u32", Num::U32)] {
        for (c, cond) in conds {
            let name: &'static str = Box::leak(format!("s_cmp_{c}_{ty}").into_boxed_str());
            out.push(flag(name, *cmp(cond, num, s(0), s(1))).cites(&[now("sopc.cc, Inst_SOPC__S_CMP_EQ_I32 and neighbours", "SCC = the comparison, signed or unsigned; no destination")]));
        }
    }
    out
}

/// Every entry.
pub fn entries() -> &'static [Entry] {
    static TABLE: OnceLock<Vec<Entry>> = OnceLock::new();
    TABLE.get_or_init(|| scalar().into_iter().chain(vector()).chain(more()).collect())
}

/// The entry of the opcode the decoder names `name`.
pub fn entry(name: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.name == name)
}
