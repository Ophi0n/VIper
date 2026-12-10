//! A second console for the differential tests, derived from the independent
//! specification: every ALU and scalar-memory instruction is its entry of
//! `vir/table.rs`, evaluated by `vir/interp.rs`, modifiers bound by
//! `vir/spec.rs` (`Modifiers::apply`); nothing of `console.rs` is used, so
//! the two consoles can be held against each other.
//!
//! What the table does not describe is the runner's own, as in `console.rs`:
//! the branches (SOPP), the raw buffer accesses of the harness, and the mask
//! operations of the generator's regions that have no entry (64-bit logic,
//! `s_or_saveexec`). Anything else is an error that names the instruction.
//!
//! The table gives one answer where the host is free; [`Freedoms`] takes the
//! translation's choice instead, one freedom at a time, so that a difference
//! is told from a finding by the freedom that explains it (`fuzz.rs`).

use std::cell::RefCell;
use std::collections::HashMap;

use super::super::vir::interp::Wave;
use super::super::vir::spec::{Bin, Bound, Cond, Expr, Num, Role, Tri, Un, bind_modified, is_float};
use super::console::BUFFER_SPACING;
use super::{TABLE, World, table};
use crate::gfx10::{self, Fields, Instruction, NULL, Operand};

const VCC: usize = 106;
const EXEC: usize = 126;
const BUDGET: usize = 1 << 24;

/// The host's choices where the table fixes the console's answer, each as the
/// translation takes it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Freedoms {
    /// A fused product rounded twice: DXIL's FMad, which `dxil.rs` does not fuse.
    pub unfused: bool,
    /// A negated source as `-0 - x` (`lower.rs` `fsrc`): a NaN keeps its sign.
    /// Not a move's (`v_mov_b32`, `v_cndmask_b32`), which the translation
    /// negates by its sign bit too (T5, `lower.rs` `moved_src`).
    pub subtracted: bool,
    /// The output modifier applied as under the title's MODE (f32 denormals
    /// flushed, IEEE clear), which the translation assumes (`lower.rs`
    /// `scaled`): the result scaled, then a zero made +0. The consoles keep
    /// denormals, where the guide (6.2.2), LLVM, ACO and the gfx1030 captures
    /// make OMOD do nothing (O1; register `omod`, `omod-zero`).
    pub omod: bool,
    /// `v_fract_f32` kept below 1 (finding F3; `lower.rs` `fract`).
    pub below_one: bool,
    /// The minimum or maximum of two NaNs a NaN quieted, the first (open
    /// finding N2: the table takes the second as it is, from the guide's
    /// pseudo-code; DXIL leaves a NaN's bits free).
    pub quiet: bool,
    /// The NaN of a fused product the product's, then the addend's, as
    /// `dxil.rs` gives it, by FMad or by the exact form's doubles (the table
    /// takes the first NaN source: the two differ where the product is
    /// invalid and the addend a NaN). DXIL leaves a NaN's bits free.
    pub product_nan: bool,
    /// The high half of an inline float constant read as a half is 0, as the
    /// translation reads it (open finding H2; `lower.rs` `f16_operand`).
    pub high_constants: bool,
    /// Not a freedom of the host but a reading of the console: the slots of
    /// `v_mac_legacy_f32` and `v_mad_legacy_f32` as GFX10.3's fused
    /// `v_fmac_legacy_f32` and `v_fma_legacy_f32` (`+0 + c` where a factor is
    /// a zero, else the product and sum rounded once), as
    /// `LARP_LEGACY_FMA=fused` translates them (finding T3/C4; `vir/smt_fp.rs`
    /// `fused_legacy`).
    pub legacy_fused: bool,
}

impl Freedoms {
    /// `e`, a write's value of `b`, as the host computes it under these choices.
    fn rewrite(self, b: &Bound, e: Expr) -> Expr {
        let boxed = |e: Expr| Box::new(e);
        let mut out = e;
        if self.unfused {
            out = out.map(&|e| match e {
                Expr::Tri(Tri::Fma, x, y, z) => Some(Expr::Bin(Bin::FAdd, boxed(Expr::Bin(Bin::FMul, x, y)), z)),
                _ => None,
            });
        }
        // (after the unfused products: the translation makes these exact whatever its FMad)
        if self.legacy_fused {
            out = out.map(&|e| match e {
                Expr::Bin(Bin::FAdd, p, c) => match *p {
                    Expr::Bin(Bin::LegacyMul, x, y) => {
                        let zero = |v: &Expr| boxed(Expr::Cmp(Cond::Eq, Num::F32, boxed(v.clone()), boxed(Expr::Imm(0))));
                        let either = Expr::Bin(Bin::Or, zero(&x), zero(&y));
                        Some(Expr::Select(boxed(either), boxed(Expr::Bin(Bin::FAdd, boxed(Expr::Imm(0)), c.clone())), boxed(Expr::Tri(Tri::Fma, x, y, c))))
                    }
                    _ => None,
                },
                _ => None,
            });
        }
        if self.product_nan {
            out = out.map(&|e| match e {
                Expr::Tri(Tri::Fma, x, y, z) => {
                    let fused = || boxed(Expr::Tri(Tri::Fma, x.clone(), y.clone(), z.clone()));
                    let nan = Expr::Cmp(Cond::U, Num::F32, fused(), fused());
                    Some(Expr::Select(boxed(nan), boxed(Expr::Bin(Bin::FAdd, boxed(Expr::Bin(Bin::FMul, x.clone(), y.clone())), z.clone())), fused()))
                }
                _ => None,
            });
        }
        if self.subtracted && !matches!(b.entry.name, "v_cndmask_b32" | "v_mov_b32") {
            out = out.map(&|e| match e {
                Expr::Bin(Bin::Xor, x, k) if *k == Expr::Imm(0x8000_0000) => Some(Expr::Bin(Bin::FSub, k, x)),
                _ => None,
            });
        }
        if self.omod {
            out = out.map(&|e| match e {
                Expr::Bin(Bin::Omod, x, k) => {
                    let scaled = || boxed(Expr::Bin(Bin::FMul, x.clone(), k.clone()));
                    let zero = Expr::Cmp(Cond::Eq, Num::F32, scaled(), boxed(Expr::Imm(0)));
                    Some(Expr::Select(boxed(zero), boxed(Expr::Imm(0)), scaled()))
                }
                _ => None,
            });
        }
        if self.quiet {
            out = out.map(&|e| match e {
                Expr::Bin(op @ (Bin::FMin | Bin::FMax), x, y) => {
                    let nan = |v: &Expr| boxed(Expr::Cmp(Cond::U, Num::F32, boxed(v.clone()), boxed(v.clone())));
                    let both = Expr::Bin(Bin::And, nan(&x), nan(&y));
                    Some(Expr::Select(boxed(both), boxed(Expr::Bin(Bin::FAdd, x.clone(), y.clone())), boxed(Expr::Bin(op, x, y))))
                }
                _ => None,
            });
        }
        if self.high_constants {
            let constant = |x: &Expr| matches!(x, Expr::Src(k) if matches!(b.src.get(*k), Some(Operand::Const(240..=248))));
            out = out.map(&|e| match e {
                Expr::Un(Un::Low, a) => match *a {
                    Expr::Bin(Bin::Shr, x, k) if *k == Expr::Imm(16) && constant(&x) => Some(Expr::Imm(0)),
                    _ => None,
                },
                _ => None,
            });
        }
        if self.below_one {
            out = out.map(&|e| match e {
                Expr::Un(Un::Fract, x) => {
                    let r = || boxed(Expr::Un(Un::Fract, x.clone()));
                    let over = Expr::Cmp(Cond::Ge, Num::F32, r(), boxed(Expr::Imm(0x3F80_0000)));
                    Some(Expr::Select(boxed(over), boxed(Expr::Imm(0x3F7F_FFFF)), r()))
                }
                _ => None,
            });
        }
        out
    }
}

/// What a run leaves: the buffers, whether a float operation read or made a
/// denormal in a lane of EXEC, whether a first-lane read met an empty EXEC.
pub(super) struct Ran {
    pub world: World,
    pub denormals: bool,
    pub no_first_lane: bool,
}

fn denormal(x: u32) -> bool {
    x & 0x7F80_0000 == 0 && x & 0x007F_FFFF != 0
}

/// Runs console `code` for `threads` threads on the console's waves (each
/// thread a wave of its own where `alone`), the table's entries taken with
/// the host's choices `host`.
pub(super) fn run(code: &[u8], wave64: bool, threads: u32, alone: bool, world: &World, host: Freedoms) -> Result<Ran, String> {
    let insts = gfx10::decode(code).map_err(|e| format!("console code: {e:?}"))?;
    let at: HashMap<usize, usize> = insts.iter().enumerate().map(|(n, i)| (i.offset, n)).collect();
    let descriptors = table(world);
    let buffers = RefCell::new(vec![world.output.clone(), world.input.clone()]);
    let memory = |address: u64| -> u32 {
        let from_table = address.wrapping_sub(TABLE.into()) / 4;
        if let Some(&d) = descriptors.get(from_table as usize) {
            return d;
        }
        let (k, offset) = ((address / BUFFER_SPACING) as usize, (address % BUFFER_SPACING) as usize);
        let buffers = buffers.borrow();
        k.checked_sub(1).and_then(|k| buffers.get(k)).and_then(|b| b.get(offset..offset + 4)).map_or(0, |d| u32::from_le_bytes(d.try_into().expect("a dword")))
    };
    let mut ran = Ran { world: world.clone(), denormals: false, no_first_lane: false };
    let size = if alone { 1 } else if wave64 { 64 } else { 32 };
    for first in (0..threads).step_by(size) {
        let lanes = size.min((threads - first) as usize);
        let mut w = Wave::new(wave64, lanes, &memory);
        w.s[..4].copy_from_slice(&world.constants);
        (w.s[4], w.s[5]) = (TABLE, 0);
        for l in 0..lanes {
            w.v[0][l] = first + l as u32;
        }
        let mut pc = 0;
        for step in 0.. {
            if step >= BUDGET {
                return Err(format!("the console code does not end within {BUDGET} instructions"));
            }
            let inst = &insts[*at.get(&pc).ok_or_else(|| format!("no instruction at {pc:#x}"))?];
            match one(&mut w, inst, &buffers, host, &mut ran)? {
                Flow::Next => pc += 4 * inst.words.len(),
                Flow::Jump(to) => pc = to,
                Flow::End => break,
            }
        }
    }
    let mut buffers = buffers.into_inner();
    ran.world.input = buffers.pop().expect("the input");
    ran.world.output = buffers.pop().expect("the output");
    Ok(ran)
}

enum Flow {
    Next,
    Jump(usize),
    End,
}

fn wide(w: &Wave, code: usize, dwords: usize) -> u64 {
    (0..dwords).fold(0, |x, k| x | u64::from(w.s[code + k]) << (32 * k))
}

fn set_wide(w: &mut Wave, code: usize, dwords: usize, x: u64) {
    if code == usize::from(NULL) {
        return;
    }
    for k in 0..dwords {
        w.s[code + k] = (x >> (32 * k)) as u32;
    }
}

fn exec(w: &Wave) -> u64 {
    wide(w, EXEC, 1 + usize::from(w.wave64))
}

fn one(w: &mut Wave, inst: &Instruction, buffers: &RefCell<Vec<Vec<u8>>>, host: Freedoms, ran: &mut Ran) -> Result<Flow, String> {
    let name = inst.name().ok_or_else(|| format!("an instruction without a name at {:#x}", inst.offset))?;
    match inst.fields(w.wave64) {
        Fields::Sopp { imm } => return sopp(w, inst, name, imm),
        Fields::Buffer { data: Some(Operand::Vector { reg, .. }), addr, rsrc: Operand::Scalar { code, .. }, soffset, offset, offen, idxen: false, format: None, lds: false, .. }
            if matches!(name, "buffer_load_dword" | "buffer_store_dword") =>
        {
            let d: [u32; 4] = std::array::from_fn(|k| w.s[usize::from(code) + k]);
            let (base, records) = (u64::from(d[0]) | u64::from(d[1] & 0xFFFF) << 32, u64::from(d[2]));
            let buffer = (base / BUFFER_SPACING) as usize - 1;
            let (soffset, exec) = (scalar(w, soffset), exec(w));
            for l in (0..w.lanes).filter(|l| exec >> l & 1 != 0) {
                let at = u64::from(offset) + soffset + if offen { u64::from(vector(w, addr, l)) } else { 0 };
                let inside = at + 4 <= records;
                let mut buffers = buffers.borrow_mut();
                let dword = inside.then(|| &mut buffers[buffer][at as usize..at as usize + 4]);
                match (name, dword) {
                    ("buffer_load_dword", Some(d)) => w.v[usize::from(reg)][l] = u32::from_le_bytes((&*d).try_into().expect("a dword")),
                    ("buffer_load_dword", None) => w.v[usize::from(reg)][l] = 0,
                    (_, Some(d)) => d.copy_from_slice(&w.v[usize::from(reg)][l].to_le_bytes()),
                    (_, None) => {}
                }
            }
            return Ok(Flow::Next);
        }
        Fields::Sop { dst: Some(Operand::Scalar { code, dwords }), src, imm: None } if mask_op(w, name, code.into(), dwords.into(), &src) => return Ok(Flow::Next),
        _ => {}
    }
    if name == "v_readfirstlane_b32" {
        ran.no_first_lane |= exec(w) == 0;
    }
    let before = floats_read(w, inst);
    let b = w.step_modified(inst, &|b, e| host.rewrite(b, under_mode(e))).map_err(|why| format!("{name} is not supported by the table: {why}"))?;
    ran.denormals |= before || floats_made(w, &b);
    Ok(Flow::Next)
}

/// `e` as the console runs it under the MODE the harness's programs start with
/// (`fuzz_mode`): with DX10_CLAMP clear, the output clamp passes a NaN.
fn under_mode(e: Expr) -> Expr {
    if super::fuzz_mode().dx10_clamp != Some(false) {
        return e;
    }
    e.map(&|e| match e {
        Expr::Un(Un::Clamp, x) => {
            let nan = Expr::Cmp(Cond::U, Num::F32, x.clone(), x.clone());
            Some(Expr::Select(Box::new(nan), x.clone(), Box::new(Expr::Un(Un::Clamp, x))))
        }
        _ => None,
    })
}

fn sopp(w: &Wave, inst: &Instruction, name: &str, imm: u16) -> Result<Flow, String> {
    let target = (inst.offset as i64 + 4 + 4 * i64::from(imm as i16)) as usize;
    let mask = if w.wave64 { !0 } else { 0xFFFF_FFFF };
    let (vcc, exec) = (wide(w, VCC, 2) & mask, exec(w));
    let taken = match name {
        "s_endpgm" => return Ok(Flow::End),
        "s_nop" => false,
        "s_branch" => true,
        "s_cbranch_scc0" => !w.scc,
        "s_cbranch_scc1" => w.scc,
        "s_cbranch_vccz" => vcc == 0,
        "s_cbranch_vccnz" => vcc != 0,
        "s_cbranch_execz" => exec == 0,
        "s_cbranch_execnz" => exec != 0,
        _ => return Err(format!("{name} is not supported by the runner")),
    };
    Ok(if taken { Flow::Jump(target) } else { Flow::Next })
}

fn inline(code: u8) -> u64 {
    super::super::vir::interp::inline(code) as i32 as i64 as u64
}

fn scalar(w: &Wave, op: Operand) -> u64 {
    match op {
        Operand::Scalar { code: NULL, .. } => 0,
        Operand::Scalar { code, dwords } => wide(w, code.into(), dwords.into()),
        Operand::Const(c) => inline(c),
        Operand::Literal(x) => x.into(),
        _ => 0,
    }
}

fn vector(w: &Wave, op: Operand, lane: usize) -> u32 {
    match op {
        Operand::Vector { reg, .. } => w.v[usize::from(reg)][lane],
        op => scalar(w, op) as u32,
    }
}

/// The mask operations of the generator's regions that the table has no entry
/// for: AMD's guide, section 12.4 (SOP1) and 12.2 (SOP2), as `console.rs`
/// runs them. Whether `name` was one.
fn mask_op(w: &mut Wave, name: &str, code: usize, dwords: usize, src: &[Operand]) -> bool {
    let operand = |w: &Wave, k: usize| src.get(k).map_or(0, |&op| scalar(w, op));
    let all = if dwords == 2 { !0 } else { 0xFFFF_FFFF };
    let logic = |w: &mut Wave, r: u64| {
        w.scc = r & all != 0;
        set_wide(w, code, dwords, r & all);
    };
    let (a, b) = (operand(w, 0), operand(w, 1));
    match name {
        "s_mov_b64" => set_wide(w, code, dwords, a),
        "s_and_b64" => logic(w, a & b),
        "s_or_b64" => logic(w, a | b),
        "s_xor_b64" => logic(w, a ^ b),
        "s_andn2_b64" => logic(w, a & !b),
        "s_or_saveexec_b32" | "s_or_saveexec_b64" => {
            let old = wide(w, EXEC, dwords) & all;
            let new = (a | old) & all;
            set_wide(w, EXEC, dwords, new);
            w.scc = new != 0;
            set_wide(w, code, dwords, old);
        }
        _ => return false,
    }
    true
}

/// Whether a float operation the table describes reads a denormal in a lane
/// of EXEC (an integer converted to a float reads none).
fn floats_read(w: &Wave, inst: &Instruction) -> bool {
    let Ok((b, _)) = bind_modified(inst, w.wave64) else { return false };
    let from_integer = b.entry.writes.iter().any(|x| matches!(&x.value, Expr::Masked(v) if matches!(**v, Expr::Un(Un::FromI32 | Un::FromU32, _))));
    if !b.entry.mode || from_integer {
        return false;
    }
    let values: Vec<usize> = (0..b.entry.roles.len()).filter(|&k| b.entry.roles[k] == Role::Value).collect();
    (0..w.lanes).filter(|l| exec(w) >> l & 1 != 0).any(|l| values.iter().any(|&k| denormal(w.operand(&b, k, l) as u32)))
}

/// Whether the float a lane write just made is a denormal in a lane of EXEC.
fn floats_made(w: &Wave, b: &Bound) -> bool {
    let Some(Operand::Vector { reg, .. }) = b.dst else { return false };
    if !b.entry.writes.iter().any(|x| is_float(&x.value)) {
        return false;
    }
    (0..w.lanes).filter(|l| exec(w) >> l & 1 != 0).any(|l| denormal(w.v[usize::from(reg)][l]))
}

mod tests {
    use std::collections::BTreeMap;

    use super::super::r#gen::{FULL, base, generate, has, reference};
    use super::super::text::File;
    use super::super::{console_run, fuzz};
    use super::*;

    /// The table's console and the hand-written one store the same of the
    /// full generator's programs (their fused products rounded once, as the
    /// console does, the NaN of an invalid product the product's, as
    /// `console.rs` gives it), but where the two read an instruction
    /// otherwise on purpose: N2, the bits of two NaNs `v_min_f32` and
    /// `v_max_f32` give.
    #[test]
    fn the_two_consoles_store_the_same_of_generated_programs() {
        let (mut compared, mut differ, mut undescribed) = (0, Vec::new(), BTreeMap::<String, usize>::new());
        for seed in FULL..FULL + 300 {
            let case = generate(seed);
            let code = reference(&case, false, true);
            for input in fuzz::inputs(&case) {
                let world = fuzz::world(&input);
                let Ok((want, ..)) = fuzz::caught(|| console_run(&code, case.wave64, case.threads, false, &world)) else { continue };
                match run(&code, case.wave64, case.threads, false, &world, Freedoms { product_nan: true, ..Freedoms::default() }) {
                    Ok(got) if got.world.output == want.output => compared += 1,
                    Ok(_) => {
                        compared += 1;
                        differ.push(seed);
                    }
                    Err(why) => *undescribed.entry(why.split(' ').next().unwrap_or("").to_string()).or_default() += 1,
                }
            }
        }
        differ.dedup();
        println!("{compared} dispatches compared; the table does not describe: {undescribed:?}; the consoles differ on {} seeds", differ.len());
        let n2 = |seed: u64| has(&generate(seed).body, |o| matches!(base(o.name), "v_min_f32" | "v_max_f32" | "v_min3_f32" | "v_max3_f32"));
        assert!(compared > 300, "{compared} dispatches compared");
        assert!(differ.iter().all(|&seed| n2(seed)), "the consoles differ on seeds {differ:#x?}");
    }

    /// `0 × ∞ + NaN` rounded once: the table gives the addend's NaN, and
    /// under `product_nan` the product's, as `console.rs` and `dxil.rs` do.
    #[test]
    fn a_fused_product_s_nan_is_the_product_s_where_the_host_chooses() {
        let text = "seed 0x300000000\nthreads 1\nconstants 0x7f800000 0 0 0\nlane 0x7f800001 0 0\nv_fma_f32 v4, 0, s0, v1\nstore v4, 3";
        let case = File::parse(text).expect("a program").case;
        let (code, world) = (reference(&case, false, true), fuzz::world(&fuzz::inputs(&case)[0]));
        let (hand, ..) = fuzz::caught(|| console_run(&code, false, 1, false, &world)).expect("console.rs runs it");
        let table = |host| run(&code, false, 1, false, &world, host).expect("the table runs it").world.output;
        assert_ne!(table(Freedoms::default()), hand.output);
        assert_eq!(table(Freedoms { product_nan: true, ..Freedoms::default() }), hand.output);
    }
}
