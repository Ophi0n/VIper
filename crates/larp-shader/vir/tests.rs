//! The tests of `vir`. A difference between the table and anything it is held against is
//! a finding: it is listed here with what was seen and stays listed until a public source
//! or hardware settles it. No list below is shortened by weakening its check.

use std::collections::{BTreeSet, HashMap};

use crate::emit::bitcode::Module;
use crate::emit::bitcode::interp::Host;
use crate::emit::{scalar, sites};
use crate::ir::{self, Program, Reg};
use crate::native::RootType;
use crate::resource::{CODE, MEMORY, Site};

use super::check::{Given, Proof, infer, well_typed};
use super::effects::{Why, effects};
use super::enc::{self, EXEC, LIT, ONES, VCC, k, v};
use super::harness::{self, Built, FIXTURES, STRAIGHT, THREADS, World};
use super::interp::Wave;
use super::lower::{self, Backend, Joins, Node};
use super::spec::{Bin, Domain, Dst, Entry, Expr, Precondition, Region, Role, Status, Un, Write, bind};
use super::table::{self, entries};
use super::types::Class;
use super::{probes, rules};

/// Instances of an entry on the harness's registers, each with what it varies: sources
/// `v1` to `v3` (lane) or `s0`, `s1` (wave), a mask in `s20`, the result in `v8` or `s16`.
fn instances(e: &Entry) -> Vec<(&'static str, Vec<u32>)> {
    let n = e.roles.len();
    let w = |dst: u32, src: &[u32]| enc::words(e.name, dst, &src[..n.min(src.len())], 0x3FC0_0001);
    let lane_dst = e.writes.iter().any(|w| w.class == Class::Lane);
    let carry = e.writes.iter().any(|w| w.dst == Dst::Carry);
    match (e.domain, &e.roles[..]) {
        (Domain::Wave, [Role::Address, _]) => vec![("aligned", enc::smem(e.name, 16, 4, 8)), ("unaligned", enc::smem(e.name, 16, 4, 6))],
        (Domain::Wave, [Role::Descriptor, _]) => vec![("descriptor", enc::smem(e.name, 16, 12, 4))],
        (Domain::Wave, [Role::Mask]) => vec![("vcc", w(20, &[VCC])), ("a number", w(22, &[2]))],
        (Domain::Wave, _) => vec![("registers", w(16, &[0, 1])), ("literal", w(16, &[LIT, 1])), ("exec source", w(16, &[EXEC, 1])), ("exec destination", w(EXEC, &[0, 1]))],
        (Domain::Lane, [.., Role::Mask]) => vec![("vcc", w(8, &[v(1), v(2)])), ("mask in s20", enc::words(e.name, if carry { 8 | 22 << 8 } else { 8 }, &[v(1), v(2), 20], 0))],
        (Domain::Lane, _) => {
            let dst = if lane_dst { 8 } else { 16 };
            vec![
                ("registers", w(dst, &[v(1), v(2), v(3)])),
                ("scalar source", w(dst, &[1, v(2), v(3)])),
                ("exec source", w(dst, &[EXEC, v(2), v(3)])),
                ("literal", w(dst, &[LIT, v(2), v(3)])),
            ]
        }
    }
}

#[test]
fn the_table_names_decoder_opcodes_and_types() {
    let names: BTreeSet<&str> = entries().iter().map(|e| e.name).collect();
    assert_eq!(names.len(), entries().len(), "an opcode has two entries");
    let families = names.iter().filter(|n| !n.starts_with("v_cmp")).count();
    assert!(families >= 30, "{families} opcodes beside the compares");
    for e in entries() {
        assert!(enc::opcode(e.name).is_some(), "the decoder knows no {}", e.name);
        well_typed(e).unwrap_or_else(|why| panic!("{why}"));
        assert!(!e.cites.is_empty(), "{} cites nothing", e.name);
        for (_, words) in instances(e) {
            assert!(bind(&enc::decode(&words), false).is_ok_and(|b| b.entry.name == e.name), "{} does not bind its own instance", e.name);
        }
    }
    let count = |s: Status| entries().iter().filter(|e| e.status() == s).count();
    let differs: Vec<String> = entries().iter().filter(|e| !e.name.starts_with("v_cmp")).flat_map(|e| e.cites.iter().filter(|c| c.status == Status::Differs).map(move |c| format!("{}: {} ({}) says: {}", e.name, c.source, c.place, c.says))).collect();
    let (dissent, open) = (entries().iter().filter(|e| e.cites.iter().any(|c| c.status == Status::Differs)).count(), entries().iter().filter(|e| !e.open.is_empty()).count());
    println!("{} entries ({families} beside the compares): {} verified, {} consistent, {} unverified", entries().len(), count(Status::Verified), count(Status::Consistent), count(Status::Unverified) + count(Status::Differs));
    println!("{dissent} entries have a source that says otherwise (26 of them the v_cmpx family), {open} an open point");
    println!("sources that say otherwise ({}):\n  {}", differs.len(), differs.join("\n  "));
    // The entries no source read states the value of.
    let weak: Vec<&str> = entries().iter().filter(|e| e.status() < Status::Verified).map(|e| e.name).collect();
    let weak_more = [
        "v_perm_b32",
        "v_ffbh_u32",
        "v_ffbl_b32",
        "v_ffbh_i32",
        "v_xor3_b32",
        "v_med3_i32",
        "v_med3_u32",
        "v_min3_f32",
        "v_max3_f32",
        "v_rcp_f32",
        "v_cvt_flr_i32_f32",
        "v_cvt_rpi_i32_f32",
        "v_mad_legacy_f32",
        "v_fma_mix_f32",
        "s_bfe_i32",
        "s_ff1_i32_b32",
        "s_flbit_i32_b32",
        "s_flbit_i32",
    ];
    assert_eq!(weak, [&["s_buffer_load_dword", "v_mac_f32", "v_mac_legacy_f32"][..], &weak_more].concat());
}

/// What the types refuse, each with the conversion the message asks for.
#[test]
fn ill_typed_semantics_are_rejected() {
    let s = |k| Box::new(Expr::Src(k));
    let entry = |roles: Vec<Role>, value: Expr| Entry {
        name: "test",
        domain: Domain::Lane,
        roles,
        writes: vec![Write { dst: Dst::Operand(0), class: Class::Lane, value: Expr::Masked(Box::new(value)) }],
        mode: false,
        mask_dwords: None,
        cites: Vec::new(),
        open: "",
    };
    let values = vec![Role::Value; 3];
    let mask_last = vec![Role::Value, Role::Value, Role::Mask];
    let refused = |e: Entry, asks: &str| {
        let why = well_typed(&e).expect_err("ill-typed");
        assert!(why.contains(asks), "{why}");
    };
    // A mask as the condition of a select: its lane's bit is meant.
    refused(entry(mask_last.clone(), Expr::Select(s(2), s(1), s(0))), "MaskBit");
    // A number where a mask is required (the plain number `v_cndmask_b32` takes as one).
    refused(entry(values.clone(), Expr::Select(Box::new(Expr::MaskBit(s(2))), s(1), s(0))), "AsMask is missing");
    assert_eq!(well_typed(&entry(mask_last, Expr::Select(Box::new(Expr::MaskBit(s(2))), s(1), s(0)))), Ok(()));
    // A half written as a whole dword: the half that stays must be named.
    refused(entry(values.clone(), Expr::Un(Un::F32ToF16, s(0))), "Half");
    // A wave number met by a lane number.
    refused(entry(values.clone(), Expr::Bin(Bin::Add, s(0), Box::new(Expr::FirstLane(s(1))))), "Broadcast");
    // A vector write that is not under EXEC.
    let mut unmasked = entry(values, Expr::Src(0));
    unmasked.writes[0].value = Expr::Src(0);
    refused(unmasked, "written as Lane");
}

/// The table's read and write sets against the three the lowering uses, on decoded
/// instances of every entry at both wave sizes.
#[test]
fn the_table_reads_and_writes_what_the_lowering_does() {
    let mut findings = BTreeSet::new();
    for (e, wave64) in entries().iter().flat_map(|e| [(e, false), (e, true)]) {
        for (label, words) in instances(e) {
            let inst = enc::decode(&words);
            let b = bind(&inst, wave64).expect("its own instance");
            let fx = effects(&b);
            let lowered = ir::inst_of(inst, wave64, 16).expect("the IR takes it").expect("the IR keeps it");
            let p = Program { wave64, vgprs: 16, blocks: Vec::new(), inputs: Vec::new() };
            let set = |regs: Vec<Reg>| regs.into_iter().collect::<BTreeSet<Reg>>();
            let pairs = [
                ("reads (ir::Inst::reads)", set(fx.read(|_| true)), set(lowered.reads.iter().map(|r| r.0).collect())),
                ("reads as values (sites::reads_of)", set(fx.read(|w| w != Why::Kept)), set(sites::reads_of(&p, &lowered))),
                ("operand reads (ir::operand_reads)", set(fx.read(|w| !matches!(w, Why::Kept | Why::Old))), set(ir::operand_reads(&p, &lowered))),
                ("writes (ir::Inst::writes)", set(fx.writes.clone()), set(lowered.writes.iter().map(|w| w.0).collect())),
            ];
            for (what, table, lowering) in pairs {
                if table != lowering {
                    let only = |a: &BTreeSet<Reg>, b: &BTreeSet<Reg>| a.difference(b).copied().collect::<Vec<Reg>>();
                    let family = if e.name.starts_with("v_cmp") { "v_cmp*" } else { e.name };
                    let _ = label;
                    findings.insert(format!("{family} in a wave{} program: {what}: only the table {:?}, only the lowering {:?}", if wave64 { 64 } else { 32 }, only(&table, &lowering), only(&lowering, &table)));
                }
            }
        }
    }
    let mode = entries().iter().filter(|e| e.mode && !e.name.starts_with("v_cmp")).count();
    println!("{} differences in register sets:\n  {}", findings.len(), findings.iter().cloned().collect::<Vec<_>>().join("\n  "));
    println!("{mode} entries beside the float compares read MODE, which the IR has no register for");
    let expected: BTreeSet<String> = EFFECT_FINDINGS.iter().map(|s| s.to_string()).collect();
    assert_eq!(findings, expected);
}

/// Every difference [`the_table_reads_and_writes_what_the_lowering_does`] finds
/// (`docs/viper/vir-design.md`, finding E1): the IR sizes the EXEC a `saveexec` names by
/// the program's wave, the table by the opcode (`_b32`: one dword, `_b64`: two). No
/// compiler mixes them; which side is right for a mixed one is not public.
const EFFECT_FINDINGS: &[&str] = &[
    "s_and_saveexec_b32 in a wave64 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(127)]",
    "s_and_saveexec_b32 in a wave64 program: reads (ir::Inst::reads): only the table [], only the lowering [S(127)]",
    "s_and_saveexec_b32 in a wave64 program: reads as values (sites::reads_of): only the table [], only the lowering [S(127)]",
    "s_and_saveexec_b32 in a wave64 program: writes (ir::Inst::writes): only the table [], only the lowering [S(127)]",
    "s_and_saveexec_b64 in a wave32 program: operand reads (ir::operand_reads): only the table [S(127)], only the lowering []",
    "s_and_saveexec_b64 in a wave32 program: reads (ir::Inst::reads): only the table [S(127)], only the lowering []",
    "s_and_saveexec_b64 in a wave32 program: reads as values (sites::reads_of): only the table [S(127)], only the lowering []",
    "s_and_saveexec_b64 in a wave32 program: writes (ir::Inst::writes): only the table [S(127)], only the lowering []",
    // Finding E2: `s_bitset0_b32` and `s_bitset1_b32` read their destination; the IR
    // counts that read among the operands, the table as the old value (`Why::Old`).
    "s_bitset0_b32 in a wave32 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(126)]",
    "s_bitset0_b32 in a wave32 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(16)]",
    "s_bitset0_b32 in a wave64 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(126)]",
    "s_bitset0_b32 in a wave64 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(16)]",
    "s_bitset1_b32 in a wave32 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(126)]",
    "s_bitset1_b32 in a wave32 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(16)]",
    "s_bitset1_b32 in a wave64 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(126)]",
    "s_bitset1_b32 in a wave64 program: operand reads (ir::operand_reads): only the table [], only the lowering [S(16)]",
];

fn decode_all(words: &[u32]) -> Vec<crate::gfx10::Instruction> {
    let mut all = words.to_vec();
    all.push(enc::sopp("s_endpgm", 0));
    let mut insts = crate::gfx10::decode(&enc::bytes(&all)).expect("console code");
    insts.pop();
    insts
}

/// What the derived interpreter leaves after `code` for each thread of `world`: the
/// result (`v8`, or `s16` where `sgpr`), VCC, EXEC and SCC.
fn derived(code: &[u32], sgpr: bool, world: &World) -> Result<Vec<[u32; 4]>, &'static str> {
    let table = harness::table(world);
    let memory = |address: u64| table.get((address.wrapping_sub(harness::TABLE.into()) / 4) as usize).copied().unwrap_or(0);
    let [setup, _, clears] = harness::prologue();
    let mut out = Vec::new();
    for first in (0..THREADS).step_by(32) {
        let mut w = Wave::new(false, 32, &memory);
        w.s[..4].copy_from_slice(&world.constants);
        w.s[4] = harness::TABLE;
        for l in 0..32 {
            w.v[0][l] = first + l as u32;
            for column in 0..harness::INPUTS {
                w.v[1 + column][l] = harness::dword(&world.input, column * THREADS as usize + first as usize + l);
            }
        }
        for inst in decode_all(&[setup.clone(), clears.clone(), code.to_vec()].concat()) {
            w.step(&inst)?;
        }
        out.extend((0..32).map(|l| [if sgpr { w.s[16] } else { w.v[8][l] }, w.s[106], w.s[126], u32::from(w.scc)]));
    }
    Ok(out)
}

/// Console code that puts the same four things in `v8` to `v11`, with every lane back in
/// EXEC for the stores.
fn observe(sgpr: bool) -> Vec<u32> {
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0);
    let mut code = [w("s_mov_b32", 21, &[EXEC]), w("s_mov_b32", EXEC, &[ONES]), vec![enc::sopp("s_cbranch_scc0", 1)], w("v_mov_b32", 11, &[k(1)]), w("v_mov_b32", 9, &[VCC]), w("v_mov_b32", 10, &[21])].concat();
    if sgpr {
        code.extend(w("v_mov_b32", 8, &[16]));
    }
    code
}

/// N-version: the interpreter derived from the table and `difftest/console.rs`, written by
/// hand from AMD's reference, on the same states. They must leave the same result, VCC,
/// EXEC and SCC in every thread, for every instance of every opcode both know, with all
/// lanes in EXEC and under a mask, on the special values and on random ones.
#[test]
fn the_derived_interpreter_and_the_hand_written_one_agree() {
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0);
    // An old destination, a VCC, a number that will be read as a mask; then, masked: EXEC cut down.
    let full = [w("v_mov_b32", 8, &[v(3)]), w("s_mov_b32", 20, &[2]), w("v_cmp_gt_u32", 0, &[v(2), v(3)])].concat();
    let masked = [full.clone(), w("s_and_saveexec_b32", 22, &[VCC]), w("v_cmp_le_u32", 0, &[v(1), v(3)])].concat();
    let worlds = harness::worlds(3);
    // For scalar instructions: pairs of special values in `s0` and `s1` (every fifth pair).
    let pairs: Vec<World> = (harness::SPECIAL.iter())
        .flat_map(|&a| harness::SPECIAL.iter().map(move |&b| [a, b, a ^ b, 0x5555_5555]))
        .step_by(5)
        .map(|constants| World { constants, ..worlds[0].clone() })
        .collect();
    let (mut both, mut only_derived, mut disagreements) = (BTreeSet::new(), BTreeSet::new(), Vec::new());
    for e in entries() {
        // (of the hundred compares, two instances each)
        for (label, inst) in instances(e).into_iter().take(if e.name.starts_with("v_cmp") { 2 } else { 4 }) {
            let sgpr = bind(&enc::decode(&inst), false).is_ok_and(|b| matches!(b.dst, Some(crate::gfx10::Operand::Scalar { code: 16, .. })));
            for (state, prefix) in [("all lanes", &full), ("under a mask", &masked)] {
                let code = [prefix.clone(), inst.clone()].concat();
                let body = [code.clone(), observe(sgpr)].concat();
                let console = |world: &World| std::panic::catch_unwind(|| harness::run_console(&body, false, world)).map_err(|_| ());
                if console(&worlds[0]).is_err() {
                    only_derived.insert(e.name);
                    continue;
                }
                both.insert(e.name);
                let scalar = e.domain == Domain::Wave && e.roles.iter().all(|r| *r == Role::Value);
                let swept = scalar && label == "registers" && state == "all lanes";
                let found = worlds.iter().chain(pairs.iter().filter(|_| swept)).find_map(|world| {
                    let want = console(world).expect("supported");
                    let got = derived(&code, sgpr, world).expect("a table instruction");
                    (0..THREADS as usize).flat_map(|t| (0..4).map(move |c| (t, c))).find(|&(t, c)| got[t][c] != harness::dword(&want.output, c * THREADS as usize + t)).map(|(t, c)| {
                        let what = ["the result", "VCC", "EXEC", "SCC"][c];
                        let inputs: Vec<String> = (0..3).map(|i| format!("{:#010x}", harness::dword(&world.input, i * THREADS as usize + t))).collect();
                        format!("{} ({label}): {what}, {state}: derived {:#010x}, hand-written {:#010x} (thread {t}, v1..v3 = {}, s0..s3 = {:08x?})", e.name, got[t][c], harness::dword(&want.output, c * THREADS as usize + t), inputs.join(" "), world.constants)
                    })
                });
                disagreements.extend(found);
            }
        }
    }
    let list = |s: &BTreeSet<&str>| s.iter().filter(|n| !n.starts_with("v_cmp") || n.ends_with("lt_f32")).copied().collect::<Vec<_>>().join(" ");
    println!("both interpreters ({} entries, compares shown by one): {}", both.len(), list(&both));
    println!("only the derived one ({}): {}", only_derived.len(), list(&only_derived));
    println!("{} disagreements:\n  {}", disagreements.len(), disagreements.join("\n  "));
    let kinds: BTreeSet<String> = disagreements.iter().map(|d| d.split(',').next().expect("a kind").to_string()).collect();
    let expected: BTreeSet<String> = INTERPRETER_FINDINGS.iter().map(|s| s.to_string()).collect();
    assert_eq!(kinds, expected);
}

/// Every disagreement of the two interpreters, by instance and what differs
/// (`docs/viper/vir-design.md`, finding N1). Settled by public sources for the table:
/// AMD's guide (sections 7.2.1 and 12.6) and gem5 (`smem.cc`) both drop the two low bits of
/// a scalar load's address; `difftest/console.rs` reads the bytes at the address as given.
/// No fixture loads from an unaligned address.
///
/// And finding N2, open: `v_min_f32` and `v_max_f32` of two NaNs (and `v_min3_f32`,
/// `v_max3_f32`, which chain them). The table gives the
/// second operand's bits where the first is a NaN (a quiet and a signalling NaN give
/// 0x7f800001), `difftest/console.rs` gives a quiet NaN of its own (0x7fc00000, and
/// 0xffffffff where EXEC is the source). Which the console gives depends on the IEEE bit
/// of MODE, which neither interpreter models: a probe on the card settles it.
///
/// And N3, a convention: the NaN of a fused product whose product is invalid (`0 × inf`) and
/// whose addend is a NaN. The table gives the first NaN operand, the addend, quieted;
/// `difftest/console.rs` the NaN the product then the sum give (0x7fc00000), as the host's
/// FMad and its exact form do. No source fixes a NaN's payload.
const INTERPRETER_FINDINGS: &[&str] = &[
    "s_load_dword (unaligned): the result",
    "s_load_dwordx2 (unaligned): the result",
    "s_load_dwordx4 (unaligned): the result",
    "s_load_dwordx8 (unaligned): the result",
    "v_fma_f32 (registers): the result",
    "v_fma_f32 (scalar source): the result",
    "v_fmac_f32 (registers): the result",
    "v_fmac_f32 (scalar source): the result",
    "v_max3_f32 (exec source): the result",
    "v_max3_f32 (registers): the result",
    "v_max_f32 (exec source): the result",
    "v_max_f32 (registers): the result",
    "v_min3_f32 (exec source): the result",
    "v_min3_f32 (registers): the result",
    "v_min_f32 (exec source): the result",
    "v_min_f32 (registers): the result",
];

/// Finding H1 (`docs/viper/nuit/fuzzing-verify.md`): an inline float constant a source
/// reads as a half is the half of its value, in the derived interpreter as in the
/// hand-written one: `v_cvt_f32_f16` of each of 0.5, -0.5, 1, -1, 2, -2, 4 and -4 gives
/// it back, where the constant's f32 bits would give +0 or -0.
#[test]
fn an_inline_constant_read_as_a_half_is_the_half_of_its_value() {
    let world = &harness::worlds(0)[0];
    for code in 240..=247 {
        let body = enc::words("v_cvt_f32_f16", 8, &[code], 0);
        let want = super::interp::inline(code as u8);
        let got = derived(&body, false, world).expect("a table instruction");
        let hand = harness::run_console(&[body.clone(), observe(false)].concat(), false, world);
        assert_eq!((got[0][0], harness::dword(&hand.output, 0)), (want, want), "code {code}");
    }
}

/// What a proof of `b` may rest on: the root parameters as inputs, the regions resource
/// tracking names, the structurisation's proof that a site writes every lane that arrives.
fn prove(b: &Built, holds: &[Precondition]) -> Proof {
    let root = |param: usize| matches!(b.native.layout.get(param).map(|r| r.root), Some(RootType::Constants | RootType::Descriptor | RootType::Table | RootType::ResourceHeap | RootType::SamplerHeap));
    let scalar: HashMap<Site, usize> = b.res.scalar.iter().map(|(site, a)| (*site, a.param)).collect();
    let region = |site: Site| match scalar.get(&site) {
        Some(&CODE) => Region::Code,
        Some(&MEMORY) => Region::TitleMemory,
        Some(&param) => match b.native.layout.get(param).map(|r| r.root) {
            Some(RootType::Table | RootType::ResourceHeap | RootType::SamplerHeap) => Region::Table,
            Some(_) => Region::Buffer,
            None => Region::ByAddress,
        },
        None => Region::ByAddress,
    };
    let full = |site: Site| b.st.guards[site.0][site.1].is_none();
    infer(&b.p, &Given { draw: b.res.params.iter().filter(|x| root(x.1)).map(|x| x.0).collect(), region: &region, holds, full: &full })
}

/// The host's tables stand still; its page directory is not said to.
const HOST: &[Precondition] = &[Precondition::TablesStandStill];

/// Where the derived proof and `scalar.rs` differ on `b`: on what an entry describes
/// (a disagreement), and on what none does or on a join (a gap of this proof of concept).
fn against_scalar(b: &Built, holds: &[Precondition]) -> (Vec<String>, Vec<String>) {
    let (draw, uniform) = (prove(b, holds).draw(), scalar::classes(&b.p, &b.st, &b.res, &b.native.layout).uniform);
    let (mut disagreements, mut gaps) = (Vec::new(), Vec::new());
    for block in &b.p.blocks {
        gaps.extend(block.phis.iter().filter(|phi| draw.contains(&phi.value) != uniform.contains(&phi.value)).map(|phi| format!("a join of {:?}", phi.reg)));
        for inst in &block.insts {
            for &(reg, value) in inst.writes.iter().filter(|w| draw.contains(&w.1) != uniform.contains(&w.1)) {
                let line = format!("{} writes {reg:?}: derived {}, scalar.rs {}", inst.name(), draw.contains(&value), uniform.contains(&value));
                if bind(&inst.machine, b.p.wave64).is_ok() { disagreements.push(line) } else { gaps.push(line) }
            }
        }
    }
    (disagreements, gaps)
}

/// What the `nth` instruction named `name` writes to `reg` is proven `Draw`.
fn draw(b: &Built, proof: &Proof, name: &str, nth: usize, reg: Reg) -> bool {
    let mut all = b.p.blocks.iter().flat_map(|blk| &blk.insts).filter(|i| i.name() == name);
    let value = all.nth(nth).and_then(|i| i.write(reg)).unwrap_or_else(|| panic!("no {name} #{nth} writing {reg:?}"));
    proof.facts[&value].class() == Class::Draw
}

/// The five counterexamples of the review of `scalar.rs`, each decided by the table and
/// the types with no rule for any opcode, and each as `scalar.rs` now decides it.
#[test]
fn the_five_counterexamples_are_decided_by_the_types() {
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0x5555_5555);
    let agree = |b: &Built| assert_eq!(against_scalar(b, HOST).0, Vec::<String>::new());
    // Two uniform lane values to operate on.
    let uniform = [w("v_mov_b32", 4, &[0]), w("v_mov_b32", 5, &[1])].concat();

    // (i) An instruction of the translator's own: no entry, so nothing is proven of what
    // it writes, nor of what reads that.
    let body = [w("v_readfirstlane_b32", 16, &[v(5)]), w("v_mov_b32", 6, &[16])].concat();
    let flag = sites::Synthetic { kind: sites::Kind::Proceed, site: 0, spare: 5, fields: 0 };
    let plain = Built::new(&body, false);
    let p = ir::rebuilt(&plain.p, |blocks| {
        blocks[0].insts.insert(0, sites::synthetic_inst(flag, false));
        Ok(())
    });
    let b = Built::of(plain.native, p.expect("ir::rebuilt"));
    let proof = prove(&b, HOST);
    assert_eq!(proof.undescribed.first(), Some(&((0, 0), "no table entry")));
    assert!(!draw(&b, &proof, "v_readfirstlane_b32", 0, Reg::S(16)));
    agree(&b);

    // (ii) An accumulator reads its old destination: per lane here, uniform there.
    let body = [uniform.clone(), w("v_cvt_f32_u32", 6, &[v(0)]), w("v_fmac_f32", 6, &[v(4), v(5)]), w("v_mov_b32", 7, &[2]), w("v_fmac_f32", 7, &[v(4), v(5)])].concat();
    let b = Built::new(&body, false);
    let proof = prove(&b, HOST);
    assert!(!draw(&b, &proof, "v_fmac_f32", 0, Reg::V(6)));
    assert!(draw(&b, &proof, "v_fmac_f32", 1, Reg::V(7)));
    agree(&b);

    // (iii) A plain number taken as a lane mask: `AsMask` is made a node, and a lane's bit
    // of any mask is the lane's.
    let body = [uniform.clone(), w("s_mov_b32", 16, &[LIT]), w("v_cndmask_b32", 6, &[v(4), v(5), 16])].concat();
    let b = Built::new(&body, false);
    let proof = prove(&b, HOST);
    assert!(draw(&b, &proof, "s_mov_b32", 1, Reg::S(16)));
    assert!(!draw(&b, &proof, "v_cndmask_b32", 0, Reg::V(6)));
    assert_eq!(proof.as_mask.len(), 1);
    agree(&b);

    // (iv) EXEC named as a source is a mask read as a number: `MaskWord`, never `Draw`.
    let b = Built::new(&w("v_mov_b32", 6, &[EXEC]), false);
    let proof = prove(&b, HOST);
    assert!(!draw(&b, &proof, "v_mov_b32", 4, Reg::V(6)));
    assert_eq!(proof.mask_word.len(), 1);
    agree(&b);

    // (v) Title memory at a uniform address: proven only where the host's directory is
    // declared to stand still, which the host does not give today.
    let b = Built::new(&harness::fixture("memory_load"), false);
    let (without, with) = (prove(&b, HOST), prove(&b, &[Precondition::TablesStandStill, Precondition::DirectoryStandsStill]));
    assert!(draw(&b, &without, "s_mov_b32", 1, Reg::S(16)));
    // (the program stores to a buffer, but not to title memory: the precondition named is the directory's)
    assert!(!draw(&b, &without, "s_load_dword", 0, Reg::S(18)));
    assert!(draw(&b, &with, "s_load_dword", 0, Reg::S(18)));
    agree(&b);
}

/// The derived proof and `scalar.rs` on the harness's fixtures: the same values proven,
/// but where no entry describes the instruction.
#[test]
fn the_derived_classes_agree_with_scalar_rs_on_the_fixtures() {
    for name in FIXTURES {
        let b = Built::new(&harness::fixture(name), false);
        let (disagreements, gaps) = against_scalar(&b, HOST);
        let proof = prove(&b, HOST);
        let proven = proof.facts.values().filter(|f| f.uniform).count();
        println!("{name}: {} values, {proven} proven Draw, {} numbers read as masks, {} masks read as numbers, {} instructions without an entry; gaps: {gaps:?}", proof.facts.len(), proof.as_mask.len(), proof.mask_word.len(), proof.undescribed.len());
        assert_eq!(disagreements, Vec::<String>::new(), "{name}");
        assert_eq!(gaps, Vec::<String>::new(), "{name}");
    }
}

/// What a module made by `lower::module` stores for `world` on host waves of `wave` lanes,
/// thread `t` running the invocation `order[t]`.
fn run_derived(module: &Module, world: &World, wave: usize, order: &[usize]) -> Vec<u8> {
    let n = THREADS as usize;
    let rows = |bytes: &[u8], columns: usize| -> Vec<u32> { (0..columns).flat_map(|c| order.iter().map(move |&t| harness::dword(bytes, c * n + t))).collect() };
    // (the same buffers where `lower::module` looks for them, in the view heap, and where
    // `lower::container` does: `u0` and `t0` of the root views' space, and `b0`)
    let views = u64::from(crate::emit::ROOT_CBV_SPACE);
    let mut host = Host {
        wave,
        threads: THREADS,
        order: Vec::new(),
        group: 0,
        bound: HashMap::from([((1, views, 0), 0), ((0, views, 0), 1), ((2, u64::from(crate::emit::USER_DATA_SPACE), 0), 2)]),
        heap: HashMap::from([(0, 0), (1, 1), (2, 2)]),
        buffers: vec![enc::bytes(&vec![0xDEAD_BEEF; harness::OUTPUTS * n]), enc::bytes(&rows(&world.input, harness::INPUTS)), enc::bytes(&world.constants)],
    };
    module.run(&mut host);
    // Back to the invocations' own order.
    let mut out = vec![0; harness::OUTPUTS * n];
    for c in 0..harness::OUTPUTS {
        for (t, &invocation) in order.iter().enumerate() {
            out[c * n + invocation] = harness::dword(&host.buffers[0], c * n + t);
        }
    }
    enc::bytes(&out)
}

fn stored(world: &World) -> &[u8] {
    &world.output[..4 * harness::OUTPUTS * THREADS as usize]
}

/// The migration path "the lowering asks the table", on real instructions: for the
/// straight-line fixtures the module derived from the table stores what the shipped
/// translation stores, and what the console stores.
#[test]
fn the_derived_lowering_stores_what_the_translation_stores() {
    let identity: Vec<usize> = (0..THREADS as usize).collect();
    for name in STRAIGHT {
        let body = harness::fixture(name);
        let (shipped, shader, wave) = Built::new(&body, false).translate();
        let (derived, _) = lower::module(&[Node::Code(body.clone())], Backend::PerLane).unwrap_or_else(|why| panic!("{name}: {why}"));
        for (round, world) in harness::worlds(8).iter().enumerate() {
            let want = harness::run_host(&shipped, &shader, world, wave.map_or(32, |n| n as usize));
            let got = run_derived(&derived, world, 32, &identity);
            assert!(got == stored(&want), "{name}, dispatch {round}: the derived module and the translation store differently");
            assert!(got == stored(&harness::run_console(&body, false, world)), "{name}, dispatch {round}: the derived module and the console store differently");
        }
    }
    // What the slice refuses, by name, instead of emitting something close.
    let refused = |inst: Vec<u32>| lower::module(&[Node::Code(inst)], Backend::PerLane).err();
    assert!(refused(enc::words("v_fma_f32", 8, &[v(1), v(2), v(3)], 0)).is_some_and(|why| why.contains("fused")));
    assert!(refused(enc::words("v_min_f32", 8, &[v(1), v(2)], 0)).is_some_and(|why| why.contains("zeros")));
    assert!(refused(enc::words("v_cvt_u32_f32", 8, &[v(1)], 0)).is_some_and(|why| why.contains("out of range")));
    assert!(refused(enc::words("v_cndmask_b32", 8, &[v(1), v(2)], 0)).is_some());
}

/// Each rule gets the verdict it must: the exact forms of the legacy product pass, the
/// inexact ones are refuted with a printed counterexample.
#[test]
fn rewrite_rules_are_checked_before_use() {
    for (rule, holds) in rules::rules() {
        let verdict = rules::check(&rule, 20_000);
        println!("{}: {verdict:x?}", rule.name);
        assert_eq!(matches!(verdict, rules::Verdict::NoCounterexample(_)), holds, "{}", rule.name);
    }
}

/// The probes name table entries, the HLSL has a variant for each, and every entry is
/// probed or listed as out of HLSL's reach. `VIR_PROBES_DUMP=1` prints what the table
/// says each variant must store (`probe n a b c expected`), then the entries no variant
/// reaches (`unreachable entry why`): what `viper-probe semantic --rows` reads.
#[test]
fn the_probes_cover_the_table() {
    assert!(probes::SEMANTIC.contains("NOT YET RUN") && probes::WAVE_LAYOUT.contains("NOT YET RUN"));
    for p in probes::PROBES {
        assert!(table::entry(p.opcode).is_some(), "probe {} names no entry", p.index);
        assert!(probes::SEMANTIC.contains(&format!("PROBE == {} ", p.index)) && probes::SEMANTIC.contains(p.opcode), "probe {}", p.index);
    }
    for e in entries() {
        let probed = probes::PROBES.iter().any(|p| p.opcode == e.name);
        let listed = probes::UNREACHABLE.iter().any(|u| e.name.starts_with(u.0)) || probes::NOT_YET_PROBED.iter().any(|n| e.name.starts_with(n));
        assert!(probed || listed, "{} is neither probed nor listed", e.name);
    }
    let of = |opcode: &str, operands| probes::PROBES.iter().find(|p| p.opcode == opcode).and_then(|p| probes::expected(p, operands));
    assert_eq!(of("v_mul_legacy_f32", [0x8000_0000, 0x7F80_0000, 0]), Some(0));
    assert_eq!(of("v_min_f32", [0, 0x8000_0000, 0]), Some(0x8000_0000));
    assert_eq!(of("v_cvt_u32_f32", [0xBF80_0000, 0, 0]), Some(0));
    assert_eq!(of("s_bfe_u32", [0xFFFF_FFFF, 4, 8]), Some(0xFF));
    if std::env::var_os("VIR_PROBES_DUMP").is_none() {
        return;
    }
    for p in probes::PROBES {
        for (i, &a) in harness::SPECIAL.iter().enumerate() {
            for (j, &b) in harness::SPECIAL.iter().enumerate() {
                let c = harness::SPECIAL[(i + 5 * j) % harness::SPECIAL.len()];
                if let Some(x) = probes::expected(p, [a, b, c]) {
                    println!("probe {} {a:#010x} {b:#010x} {c:#010x} {x:#010x}", p.index);
                }
            }
        }
    }
    for e in entries().iter().filter(|e| probes::PROBES.iter().all(|p| p.opcode != e.name)) {
        let why = probes::UNREACHABLE.iter().find(|u| e.name.starts_with(u.0)).map_or("no variant yet", |u| u.1);
        println!("unreachable {} {why}", e.name);
    }
}

/// A program whose results do not depend on how invocations are grouped: a masked region
/// and a wave loop that each write a scalar register, read only inside by the lanes that
/// run there.
fn eligible() -> Vec<Node> {
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0);
    vec![
        Node::Code([w("s_mov_b32", 16, &[k(0)]), w("s_mov_b32", 17, &[k(0)]), w("v_and_b32", 4, &[k(7), v(2)])].concat()),
        Node::If { test: w("v_cmp_lt_u32", 0, &[v(1), v(3)]), body: [w("s_xor_b32", 16, &[0, 1]), w("v_add_nc_u32", 8, &[16, v(1)]), w("v_xor_b32", 9, &[v(2), v(8)])].concat() },
        Node::Loop {
            test: w("v_cmp_gt_u32", 0, &[v(4), v(10)]),
            body: [w("s_or_b32", 17, &[17, 1]), w("s_xor_b32", 17, &[17, 2]), w("v_add_nc_u32", 10, &[k(1), v(10)]), w("v_add_nc_u32", 11, &[17, v(11)])].concat(),
        },
    ]
}

/// The same with the scalar the region (`after_loop`: the loop) wrote read behind it by
/// every lane: what a lane outside the mask reads then depends on the other lanes of its
/// wave.
fn grouping_dependent(after_loop: bool) -> Vec<Node> {
    let mut nodes = eligible();
    nodes.push(Node::Code(enc::words("v_mov_b32", 9, &[if after_loop { 17 } else { 16 }], 0)));
    nodes
}

/// A fixed shuffle of the invocations.
fn shuffled() -> Vec<usize> {
    let mut order: Vec<usize> = (0..THREADS as usize).collect();
    let mut seed = 0x1234_5678;
    for i in (1..order.len()).rev() {
        order.swap(i, harness::next(&mut seed) as usize % (i + 1));
    }
    order
}

/// The dispatches the two forms are run on: special and random values, and one where few
/// lanes are active (threads 0 to 7 take the region, thread 3 alone goes round the loop),
/// so that a console wave with no active lane exists.
fn grouped_worlds() -> Vec<World> {
    let mut worlds = harness::worlds(4);
    let n = THREADS as usize;
    let column = |f: &dyn Fn(usize) -> u32| (0..n).map(f).collect::<Vec<u32>>();
    let sparse = [column(&|t| t as u32), column(&|t| if t == 3 { 5 } else { 0 }), column(&|t| if t < 8 { 100 } else { 0 })].concat();
    worlds.push(World { input: enc::bytes(&sparse), ..worlds[0].clone() });
    worlds
}

/// Whether `module` stores what the console stores for `nodes`, on host waves of `wave`
/// lanes with the invocations in `order`, in every dispatch.
fn matches_console(nodes: &[Node], module: &Module, wave: usize, order: &[usize]) -> bool {
    let code = lower::console_words(nodes);
    grouped_worlds().iter().all(|world| run_derived(module, world, wave, order) == stored(&harness::run_console(&code, false, world)))
}

/// The wave-faithful emission against the per-lane one, on one masked region and one wave
/// loop, each checked against the hand-written console interpreter under several ways of
/// grouping invocations into host waves.
#[test]
fn a_wave_faithful_emission_is_exact_where_grouping_does_not_matter() {
    let identity: Vec<usize> = (0..THREADS as usize).collect();
    let partitions: Vec<(usize, Vec<usize>)> = [64, 32, 16, 7, 1].into_iter().flat_map(|wave| [(wave, identity.clone()), (wave, shuffled())]).collect();
    let build = |nodes: &[Node], backend| lower::module(nodes, backend).unwrap_or_else(|why| panic!("{why}"));

    // An eligible program: both forms store what the console stores however the host groups.
    let nodes = eligible();
    assert_eq!(lower::grouping_free(&nodes), Ok(()));
    let ((per_lane, lane_joins), (faithful, wave_joins)) = (build(&nodes, Backend::PerLane), build(&nodes, Backend::Wave));
    for (wave, order) in &partitions {
        assert!(matches_console(&nodes, &per_lane, *wave, order), "per lane, waves of {wave}");
        assert!(matches_console(&nodes, &faithful, *wave, order), "wave-faithful, waves of {wave}");
    }
    // The joins of scalar registers: behind lane-varying branches in one, uniform in the other.
    assert_eq!(lane_joins, Joins { scalar: 2, scalar_uniform: 0, lane: 4 });
    assert_eq!(wave_joins, Joins { scalar: 2, scalar_uniform: 2, lane: 4 });
    println!("eligible program: per lane {lane_joins:?} in {} instructions; wave-faithful {wave_joins:?} in {}", per_lane.size(), faithful.size());

    // A program that reads a region's scalar behind it: the console's answer depends on its
    // own waves (32 consecutive threads here). The wave-faithful form gives it where the
    // host wave is the console's and nowhere else; the per-lane form nowhere.
    for after_loop in [false, true] {
        let nodes = grouping_dependent(after_loop);
        // The predicate refuses it, by the read that makes it depend on the grouping.
        let why = lower::grouping_free(&nodes).expect_err("grouping-dependent");
        assert!(why.starts_with("v_mov_b32 reads S(") && why.ends_with("which a wave wrote under a mask"), "{why}");
        let ((per_lane, _), (faithful, _)) = (build(&nodes, Backend::PerLane), build(&nodes, Backend::Wave));
        let results = |module: &Module| partitions.iter().map(|(wave, order)| matches_console(&nodes, module, *wave, order)).collect::<Vec<bool>>();
        let exact: Vec<(usize, bool)> = partitions.iter().zip(results(&faithful)).filter(|(_, ok)| *ok).map(|((wave, order), _)| (*wave, *order == identity)).collect();
        assert_eq!(exact, [(32, true)], "after the {}", if after_loop { "loop" } else { "region" });
        assert!(results(&per_lane).iter().all(|ok| !ok));
        // The shipped translation of the same console code is a per-lane form too.
        let code = lower::console_words(&nodes);
        let (shipped, shader, required) = Built::new(&code, false).translate();
        let shipped_exact = grouped_worlds().iter().all(|world| stored(&harness::run_host(&shipped, &shader, world, required.map_or(32, |n| n as usize))) == stored(&harness::run_console(&code, false, world)));
        // A finding kept as found: it requires no wave size and does not store what the
        // console stores (`structure.rs` takes each lane to decide alone).
        assert_eq!((required, shipped_exact), (None, false), "the shipped translation of a scalar read after the {}", if after_loop { "loop" } else { "region" });
    }
}

/// The proof of concept's programs, by the name their dumped files carry.
fn programs() -> [(&'static str, Vec<Node>); 3] {
    [("eligible", eligible()), ("read_after_region", grouping_dependent(false)), ("read_after_loop", grouping_dependent(true))]
}

const FORMS: [(&str, Backend); 2] = [("per_lane", Backend::PerLane), ("wave", Backend::Wave)];

/// The wave sizes a container of the proof of concept is written with: none required, and
/// the console's own (these programs are wave32 console code: the wave-faithful form of a
/// grouping-dependent one is the console's computation only on waves of 32).
const WAVES: [Option<u32>; 2] = [None, Some(32)];

/// Both forms as finished containers (`lower::container`: the translator's own `Shader`
/// gives `main`, the metadata, the parts and the hash). Each has the parts and the hash
/// D3D12 checks and passes the validator where `dxil.dll` is, and the module it holds, as
/// written after the clean-up passes, stores what the console stores exactly where the
/// proof of concept's own modules do.
#[test]
fn the_containers_hold_what_the_proof_of_concept_runs() {
    use crate::dxbc::{Container, FourCC};
    let identity: Vec<usize> = (0..THREADS as usize).collect();
    let partitions: Vec<(usize, Vec<usize>)> = [64, 32, 16, 7, 1].into_iter().flat_map(|wave| [(wave, identity.clone()), (wave, shuffled())]).collect();
    for (name, nodes) in programs() {
        let free = lower::grouping_free(&nodes).is_ok();
        for (form, backend) in FORMS {
            for wave in WAVES {
                let (bytes, written, _) = lower::container(&nodes, backend, wave).unwrap_or_else(|why| panic!("{name}, {form}: {why}"));
                let c = Container::parse(&bytes).unwrap_or_else(|e| panic!("{name}, {form}: {e}"));
                assert!([FourCC::SFI0, FourCC::PSV0, FourCC::HASH, FourCC::DXIL].into_iter().all(|part| c.part(part).is_some()), "{name}, {form}: a part is missing");
                assert_eq!(bytes[4..20], crate::emit::container_digest(&bytes), "{name}, {form}: the hash");
                // (the wave-operations feature bit, declared exactly where the module has one)
                let features = u64::from_le_bytes(c.part(FourCC::SFI0).expect("SFI0").data.try_into().expect("eight bytes"));
                assert_eq!(features & 0x4000 != 0, backend == Backend::Wave, "{name}, {form}: the wave-operations feature");
                // (a compute program of shader model 6.6, and the wave size it requires: the
                // fewest and the most lanes in `PSV0`'s runtime info)
                let program = crate::dxil::DxilProgram::parse(c.part(FourCC::DXIL).expect("DXIL").data).unwrap_or_else(|e| panic!("{name}, {form}: {e}"));
                assert_eq!((program.kind, program.shader_model), (crate::dxil::ShaderKind::Compute, (6, 6)), "{name}, {form}");
                let lanes = |at: usize| u32::from_le_bytes(c.part(FourCC::PSV0).expect("PSV0").data[at..at + 4].try_into().expect("a dword"));
                assert_eq!((lanes(20), lanes(24)), wave.map_or((0, u32::MAX), |n| (n, n)), "{name}, {form}: the wave size");
                #[cfg(windows)]
                match crate::emit::validator::Validator::load(crate::emit::validator::Validator::default_path().as_deref()) {
                    Ok(mut v) => v.validate(&mut bytes.clone()).unwrap_or_else(|e| panic!("{name}, {form}, wave size {wave:?}: the validator refuses the container: {e}")),
                    Err(e) => println!("{name}, {form}: not validated ({e})"),
                }
                if wave.is_some() {
                    continue;
                }
                let exact: Vec<(usize, bool)> = partitions.iter().filter(|(lanes, order)| matches_console(&nodes, &written, *lanes, order)).map(|(lanes, order)| (*lanes, *order == identity)).collect();
                let expected: Vec<(usize, bool)> = match (free, backend) {
                    (true, _) => partitions.iter().map(|(lanes, order)| (*lanes, *order == identity)).collect(),
                    (false, Backend::Wave) => vec![(32, true)],
                    (false, Backend::PerLane) => Vec::new(),
                };
                assert_eq!(exact, expected, "{name}, {form}: the partitions under which the written module stores what the console stores");
            }
        }
    }
}

fn hex(dwords: impl Iterator<Item = u32>) -> String {
    dwords.map(|d| format!("{d:08x}")).collect::<Vec<_>>().join(" ")
}

/// `VIR_EMIT_DUMP=<folder> cargo test -p larp-shader vir::tests::dump_the_emissions -- --ignored`
/// writes the proof of concept for the card (nothing here ran on one), per program `<p>`
/// of [`programs`]:
///
/// - `vir-<p>-<form>-<any|wave32>.compute.dxil`: the per-lane and the wave-faithful form
///   as containers (`lower::container` has their bindings), with no wave size required
///   and with the console's (`WaveSize` 32); named as `viper-lab backend rga` reads a
///   folder, and run by `viper-probe run-dxil`;
/// - `vir-<p>.cases.txt`: the dispatches to run them on (`case`, `constants`: the four
///   dwords of `b0`, `input`: the dwords of `t0`, `expect`: the dwords of `u0` as the
///   hand-written console interpreter stores them), in hexadecimal;
/// - `vir-<p>.stats.txt`: the joins and the module statistics of both forms.
#[test]
#[ignore = "writes files: name a folder in VIR_EMIT_DUMP"]
fn dump_the_emissions() {
    let Some(dir) = std::env::var_os("VIR_EMIT_DUMP").map(std::path::PathBuf::from) else {
        println!("VIR_EMIT_DUMP names no folder: nothing written");
        return;
    };
    let write = |name: String, bytes: &[u8]| std::fs::write(dir.join(&name), bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for (name, nodes) in programs() {
        let verdict = lower::grouping_free(&nodes).map_or_else(|why| format!("refused: {why}"), |()| "eligible".to_owned());
        let mut stats = format!("{name}: the eligibility predicate says: {verdict}\n");
        for (form, backend) in FORMS {
            for wave in WAVES {
                let (bytes, written, joins) = lower::container(&nodes, backend, wave).unwrap_or_else(|why| panic!("{name}, {form}: {why}"));
                write(format!("vir-{name}-{form}-{}.compute.dxil", wave.map_or("any".to_owned(), |n| format!("wave{n}"))), &bytes);
                if wave.is_none() {
                    stats += &format!("\n{form}: {joins:?}; {} instructions\n{:#?}\n", written.size(), written.stats(crate::emit::stats::Assumptions::default()));
                }
            }
        }
        write(format!("vir-{name}.stats.txt"), stats.as_bytes());
        let code = lower::console_words(&nodes);
        let dwords = |bytes: &[u8]| hex(bytes.chunks_exact(4).map(|d| u32::from_le_bytes(d.try_into().expect("a dword"))));
        let cases: String = (grouped_worlds().iter().enumerate())
            .map(|(n, world)| format!("case {n}\nconstants {}\ninput {}\nexpect {}\n", hex(world.constants.into_iter()), dwords(&world.input), dwords(stored(&harness::run_console(&code, false, world)))))
            .collect();
        write(format!("vir-{name}.cases.txt"), cases.as_bytes());
    }
    println!("written to {}", dir.display());
}
