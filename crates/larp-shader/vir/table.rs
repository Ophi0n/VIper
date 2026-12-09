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

use std::sync::OnceLock;

use super::spec::{Bin, Cite, Cond, Domain, Dst, Entry, Expr, Num, Region, Role, Status, Tri, Un, Write};
use super::types::Class;

pub const AMD: &str = "AMD, RDNA 2 Instruction Set Architecture reference guide (30 Nov 2020)";
pub const LLVM: &str = "LLVM AMDGPU backend (llvm-project main, llvm/lib/Target/AMDGPU)";
pub const ACO: &str = "Mesa ACO (mesa main, src/amd/compiler)";
pub const GEM5: &str = "gem5 Vega GPU model (stable 9d368896, src/arch/amdgpu/vega/insts)";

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
            .open("With MODE's IEEE bit a signalling NaN is quieted and returned instead (AMD, LLVM): the entry is the bit clear, and which the console sets is not public.")
    };
    let convert = |name, op, amd: &'static str, gem5: &'static str| {
        lane(name, 1, un(op, s(0))).mode().cites(&[cite(AMD, V, "section 12.9, VOP1", amd), cite(GEM5, C, "vop1.cc", gem5)])
    };
    let mut out = vec![
        lane("v_mov_b32", 1, s(0)).cites(&[cite(AMD, V, "section 12.9", "D = S0"), cite(GEM5, V, "vop1.cc, Inst_VOP1__V_MOV_B32", "a copy in the lanes of EXEC")]),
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
            ])
            .open("gem5's model does not implement the legacy rule: three sources against one, the entry follows the three. The sign of the zero is stated by LLVM only (+0)."),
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

/// Every entry.
pub fn entries() -> &'static [Entry] {
    static TABLE: OnceLock<Vec<Entry>> = OnceLock::new();
    TABLE.get_or_init(|| scalar().into_iter().chain(vector()).collect())
}

/// The entry of the opcode the decoder names `name`.
pub fn entry(name: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.name == name)
}
