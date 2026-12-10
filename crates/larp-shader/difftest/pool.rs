//! The spec generator's pool (`gen.rs`, seeds from [`super::r#gen::SPEC`]):
//! the instructions of the vir table (`vir/table.rs`) in the encodings
//! `vir/smt_forms.rs` validates them in, those the shipped translator takes,
//! each weighted by the title's census and with the special values of its
//! primitives and the SMT counterexamples kept of it.
//!
//! A form is told by its key ([`key`]): the instruction, its encoding, the
//! kind of each operand (VGPR, SGPR, VCC, constant) and its modifiers. The
//! universe a campaign's coverage is counted against is the keys of the
//! validated forms the translator takes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use super::super::vir::spec::{Bin, Dst, Entry, Expr, Role, Tri, Un, is_float};
use super::super::vir::{enc, harness, smt_forms, table};
use super::fuzz::caught;
use super::r#gen::{Case, Form, Op, assemble, base, instructions, spec_op};
use crate::gfx10::{self, Encoding, Fields, Instruction, Operand};

/// A form of an instruction the spec generator draws: the table's entry as an
/// [`Op`] (VOP3 where `e64`), its weight and the dwords its sources lean to.
pub(super) struct Template {
    pub op: &'static Op,
    pub weight: u32,
    pub specials: Vec<u32>,
}

/// What a spec program is made of, by role.
pub(super) struct Pool {
    /// Lane instructions that write a VGPR: values, selects, carries.
    pub vector: Vec<Template>,
    /// Scalar instructions that write an SGPR.
    pub scalar: Vec<Template>,
    /// Compares to VCC (VOPC) or to an SGPR mask (VOP3).
    pub compares: Vec<Template>,
    /// Compares to EXEC.
    pub cmpx: Vec<Template>,
    /// Scalar compares (SCC).
    pub flags: Vec<Template>,
    /// Entries of the table the pool leaves out, and why.
    pub left_out: Vec<(&'static str, String)>,
    /// The keys of the validated forms the translator takes.
    pub universe: BTreeSet<String>,
}

/// Each template's weight before the census: every form is drawn, the
/// title's most used more often.
const BASE: u32 = 4;
/// Census instructions a unit of weight stands for.
const PER_WEIGHT: u64 = 20_000;

/// Left out, and why: the rest of the table is in the pool where the
/// translator takes it.
const LEFT_OUT: &[(&str, &str)] = &[
    ("v_div_fmas_f32", "reads VCC as the scale of a division (finding F4 open); not in the title"),
    ("v_readfirstlane_b32", "a statement of its own (`gen.rs`, first-lane reads)"),
    ("s_and_saveexec_b32", "the head of the masked regions"),
    ("s_and_saveexec_b64", "the head of the masked regions"),
    ("s_load_dword", "scalar loads of title memory: the harness has one page, the descriptor table"),
    ("s_load_dwordx2", "scalar loads of title memory: the harness has one page, the descriptor table"),
    ("s_load_dwordx4", "the start's descriptor loads"),
    ("s_load_dwordx8", "scalar loads of title memory: the harness has one page, the descriptor table"),
    ("s_buffer_load_dword", "a statement of its own (`gen.rs` `Stmt::Uniform`)"),
];

pub(super) fn pool() -> &'static Pool {
    static POOL: LazyLock<Pool> = LazyLock::new(build);
    &POOL
}

fn build() -> Pool {
    let (universe, refused) = accepted();
    let census = census();
    let examples = counterexamples();
    let mut pool = Pool { vector: Vec::new(), scalar: Vec::new(), compares: Vec::new(), cmpx: Vec::new(), flags: Vec::new(), left_out: Vec::new(), universe };
    for e in table::entries() {
        if let Some((_, why)) = LEFT_OUT.iter().find(|(name, _)| *name == e.name) {
            pool.left_out.push((e.name, why.to_string()));
            continue;
        }
        if let Some(why) = refused.get(e.name) {
            pool.left_out.push((e.name, format!("the translator refuses it: {why}")));
            continue;
        }
        let Some((encoding, code)) = enc::opcode(e.name) else {
            pool.left_out.push((e.name, "the decoder has no opcode of that name".into()));
            continue;
        };
        let Some(form) = form_of(encoding) else {
            pool.left_out.push((e.name, format!("an encoding the generator does not write ({encoding:?})")));
            continue;
        };
        let sources = e.roles.iter().filter(|r| **r == Role::Value).count();
        let mut specials = specials(e);
        specials.extend(examples.get(e.name).into_iter().flatten());
        specials.sort_unstable();
        specials.dedup();
        let wide = matches!(form, Form::Vop1 | Form::Vop2 | Form::Vopc) && !e.name.starts_with("v_cmpx");
        for e64 in [false, true].into_iter().filter(|&e64| !e64 || wide) {
            let class = if e64 || form == Form::Vop3 { "VOP3" } else { class_name(form) };
            let used = census.get(&(e.name, class)).copied().unwrap_or(0);
            let template = Template { op: spec_op(e.name, form, code.into(), sources, e64), weight: BASE + (used / PER_WEIGHT) as u32, specials: specials.clone() };
            let list = match () {
                _ if e.name.starts_with("v_cmpx") => &mut pool.cmpx,
                _ if e.name.starts_with("v_cmp") => &mut pool.compares,
                _ if form == Form::Sopc => &mut pool.flags,
                _ if matches!(form, Form::Sop1 | Form::Sop2) => &mut pool.scalar,
                _ => &mut pool.vector,
            };
            list.push(template);
        }
    }
    pool
}

fn form_of(encoding: Encoding) -> Option<Form> {
    Some(match encoding {
        Encoding::Vop1 => Form::Vop1,
        Encoding::Vop2 => Form::Vop2,
        Encoding::Vop3 => Form::Vop3,
        Encoding::Vop3p => Form::Vop3p,
        Encoding::Vopc => Form::Vopc,
        Encoding::Sop1 => Form::Sop1,
        Encoding::Sop2 => Form::Sop2,
        Encoding::Sopc => Form::Sopc,
        _ => return None,
    })
}

fn class_name(form: Form) -> &'static str {
    match form {
        Form::Vop1 => "VOP1",
        Form::Vop2 => "VOP2",
        Form::Vopc => "VOPC",
        Form::Vop3p => "VOP3P",
        Form::Sop1 => "SOP1",
        Form::Sop2 => "SOP2",
        Form::Sopc => "SOPC",
        _ => "VOP3",
    }
}

/// The dwords the dispatches of a spec program lean to: the harness's
/// special values and those of its instructions (their primitives' edges and
/// the counterexamples kept of them).
pub(super) fn leaning(case: &Case) -> Vec<u32> {
    let p = pool();
    let all = [&p.vector, &p.scalar, &p.compares, &p.cmpx, &p.flags];
    let mut out: Vec<u32> = super::SPECIAL.to_vec();
    for i in instructions(&case.body) {
        let name = base(i.op);
        out.extend(all.iter().flat_map(|l| l.iter()).find(|t| base(t.op.name) == name).into_iter().flat_map(|t| t.specials.iter().copied()));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The title's static instruction counts by (instruction, encoding class):
/// the census of `docs/viper/nuit/catalogue.md`, section 8 (its 37 most used
/// lines).
fn census() -> BTreeMap<(&'static str, &'static str), u64> {
    const USAGE: &str = include_str!("../../../docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json");
    let field = |record: &'static str, name: &str| record.split(&format!("\"{name}\": ")).nth(1).map(|rest| rest.split([',', '\n', '}']).next().unwrap_or("").trim().trim_matches('"'));
    USAGE
        .split('{')
        .filter_map(|record| {
            let (class, count, mnemonic) = (field(record, "class")?, field(record, "count")?, field(record, "mnemonic")?);
            Some(((mnemonic, class), count.parse().ok()?))
        })
        .collect()
}

/// The inputs of every SMT counterexample kept, by opcode: the programs of
/// `difftest/corpus/tv/` and the counterexamples of
/// `docs/viper/nuit/tv/verdicts.json`.
pub(super) fn counterexamples() -> BTreeMap<String, Vec<u32>> {
    let mut out: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_matches('"').trim_start_matches("0x"), 16).ok();
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("difftest/corpus/tv");
    for file in std::fs::read_dir(corpus).into_iter().flatten().flatten() {
        let text = std::fs::read_to_string(file.path()).unwrap_or_default();
        let Some(opcode) = text.lines().find_map(|l| l.strip_prefix("opcode ")) else { continue };
        let values = text.lines().filter_map(|l| l.split_once(' ')).filter(|(k, _)| matches!(*k, "v1" | "v2" | "v3" | "s0" | "s1" | "s2" | "s3")).filter_map(|(_, x)| hex(x));
        out.entry(opcode.to_string()).or_default().extend(values);
    }
    let verdicts = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/viper/nuit/tv/verdicts.json")).unwrap_or_default();
    for record in verdicts.split("\"schema\": \"viper.tv/1\"").skip(1) {
        let Some(opcode) = record.split("\"opcode\": \"").nth(1).and_then(|r| r.split('"').next()) else { continue };
        for inputs in record.split("\"inputs\": {").skip(1) {
            let block = inputs.split('}').next().unwrap_or("");
            let values = block.split(',').filter_map(|pair| pair.split_once(':')).filter_map(|(_, x)| hex(x));
            out.entry(opcode.to_string()).or_default().extend(values);
        }
    }
    for values in out.values_mut() {
        values.sort_unstable();
        values.dedup();
    }
    out
}

const FLOATS: &[u32] = &[
    0, 0x8000_0000, 0x7F80_0000, 0xFF80_0000, 0x7FC0_0000, 0xFFC0_0000, 0x7F80_0001, 0xFF80_0001, 0x7FC1_2345, 0xFFC1_2345, 0x7FBF_FFFF, 1, 0x8000_0001, 0x007F_FFFF,
    0x807F_FFFF, 0x0080_0000, 0x8080_0000, 0x7F7F_FFFF, 0xFF7F_FFFF, 0x3F80_0000, 0xBF80_0000, 0x3F00_0000, 0xBF00_0000, 0x3F7F_FFFF, 0xBF7F_FFFF, 0x3FC0_0000,
    0xBFC0_0000, 0x4020_0000, 0x3EFF_FFFF, 0x4B00_0000, 0xCB00_0000, 0x4B00_0001, 0x3380_0000, 0x477F_E000, 0x477F_F000, 0x4780_0000, 0x4F00_0000, 0xCF00_0000,
    0x4F80_0000,
];
const SHIFTS: &[u32] = &[0, 1, 15, 16, 31, 32, 33, 63, 64, 0xFFFF_FFFF, 0xFFFF_FFE0, 0x8000_0000, 0x7FFF_FFFF];
const FIELDS: &[u32] = &[0, 1, 8, 24, 31, 32, 0x3F, 0x0010_0008, 0x0020_0000, 0x001F_0001, 0x0001_001F, 0x007F_0000, 0x0040_0000, 0x0008_0004, 0x0020_001F];
const INTS: &[u32] = &[0, 1, 2, 0xFFFF_FFFF, 0x8000_0000, 0x7FFF_FFFF, 0x8000_0001, 0xFFFF, 0x1_0000, 0x5555_5555];
const BITS24: &[u32] = &[0x7F_FFFF, 0x80_0000, 0xFF_FFFF, 0x100_0000, 0xFF80_0000, 0xFFFF_FFFF, 0xFF_FFFE];
const HALVES: &[u32] = &[0x7C00, 0xFC00, 0x7E00, 0xFE00, 0x7C01, 1, 0x8001, 0x3FF, 0x400, 0x3C00, 0x7BFF, 0x8000, 0x7C00_0000, 0x3C00_3C00, 0xFFFF_0000, 0x7E00_7C01];
const SELECTORS: &[u32] = &[0x0C0C_0C0C, 0x0D0D_0D0D, 0x0809_0A0B, 0x0706_0504, 0x0302_0100, 0x0E0F_0D0C, 0x8080_8080];
const CLASSES: &[u32] = &[0x3FF, 1, 2, 3, 0x204, 0x60, 0x90, 0x108, 0x21];

/// The dwords that sit at the edges of an entry's primitives.
fn specials(e: &Entry) -> Vec<u32> {
    let mut out = Vec::new();
    let mut add = |values: &[u32]| out.extend_from_slice(values);
    for w in &e.writes {
        w.value.walk(&mut |x| match x {
            Expr::Bin(Bin::FAdd | Bin::FSub | Bin::FMul | Bin::LegacyMul | Bin::FMin | Bin::FMax | Bin::Omod, ..) | Expr::Tri(Tri::Fma | Tri::FMed3, ..) => add(FLOATS),
            Expr::Un(Un::Floor | Un::Ceil | Un::Trunc | Un::Rndne | Un::Fract | Un::Rcp | Un::Clamp | Un::ToI32 | Un::ToU32 | Un::F32ToF16 | Un::F32ToF16Rtz, _) => add(FLOATS),
            Expr::Cmp(_, super::super::vir::spec::Num::F32, ..) => add(FLOATS),
            Expr::Bin(Bin::Shl | Bin::Shr | Bin::Sar, ..) => add(SHIFTS),
            Expr::Tri(Tri::BfeU | Tri::BfeI, ..) => add(FIELDS),
            Expr::Tri(Tri::Perm, ..) => add(SELECTORS),
            Expr::Bin(Bin::And, _, k) if **k == Expr::Imm(0xFF_FFFF) => add(BITS24),
            Expr::Bin(Bin::Mul | Bin::MulHiU | Bin::MulHiI | Bin::Add | Bin::Sub | Bin::MinI | Bin::MaxI | Bin::MinU | Bin::MaxU, ..) => add(INTS),
            Expr::Cmp(..) => add(INTS),
            Expr::Un(Un::F16ToF32 | Un::Low, _) | Expr::Bin(Bin::WithLow, ..) => add(HALVES),
            Expr::Un(Un::Popcount | Un::BitRev | Un::Ffbh | Un::Ffbl | Un::FfbhI, _) => add(INTS),
            _ => {}
        });
    }
    if e.name.contains("_class_") {
        out.extend_from_slice(CLASSES);
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether source modifiers apply to the entry's value sources, and output
/// modifiers to its result: `vir/spec.rs` `Modifiers::refused`'s rules.
pub(super) fn modifiers(name: &str) -> (bool, bool) {
    let Some(e) = table::entry(name) else { return (false, false) };
    let value = match &e.writes[..] {
        [w] => match &w.value {
            Expr::Masked(v) => Some(v.as_ref()),
            _ => None,
        },
        _ => None,
    };
    let integer_source = value.is_some_and(|v| matches!(v, Expr::Un(Un::FromI32 | Un::FromU32, _)));
    let float = (e.mode && !integer_source) || e.name == "v_cndmask_b32";
    let carry = e.writes.iter().any(|w| w.dst == Dst::Carry);
    (float && !carry, value.is_some_and(is_float) && e.name != "v_cndmask_b32")
}

/// The key of a form: the instruction, its encoding (VOP3B where it writes
/// a carry), what each operand is and its modifiers.
pub(super) fn key(i: &Instruction, wave64: bool) -> Option<String> {
    let name = i.name()?;
    let kind = |op: &Operand| match op {
        Operand::Vector { .. } => "v",
        Operand::Scalar { code: 106, .. } => "vcc",
        Operand::Scalar { code: 126, .. } => "exec",
        Operand::Scalar { .. } => "s",
        Operand::Const(_) | Operand::Literal(_) => "k",
        _ => "?",
    };
    let mut encoding = format!("{:?}", i.encoding).to_uppercase();
    Some(match i.fields(wave64) {
        Fields::Valu(v) => {
            if i.encoding == Encoding::Vop3 && v.carry.is_some() {
                encoding.push('B');
            }
            let src: Vec<&str> = v.src.iter().map(kind).collect();
            let dst = v.dst.as_ref().map_or("-", kind);
            let carry = v.carry.as_ref().map_or(String::new(), |c| format!(" carry {}", kind(c)));
            let mut mods = Vec::new();
            if v.neg | v.abs | v.neg_hi != 0 {
                mods.push("neg/abs");
            }
            if v.clamp {
                mods.push("clamp");
            }
            mods.push(["", "mul:2", "mul:4", "div:2"][usize::from(v.omod & 3)]);
            if v.opsel_hi != 0 {
                mods.push("halves");
            }
            if v.opsel != 0 {
                mods.push("high");
            }
            let mods: Vec<&str> = mods.into_iter().filter(|m| !m.is_empty()).collect();
            format!("{name} {encoding} {} -> {dst}{carry} {}", src.join(","), mods.join(" ")).trim_end().to_string()
        }
        Fields::Sop { src, .. } => format!("{name} {encoding} {}", src.iter().map(kind).collect::<Vec<_>>().join(",")),
        _ => return None,
    })
}

/// The forms of every instruction of the case's console program, as the
/// translator reads it: its statements', and those of the start, the regions'
/// heads and the loops' counts the assembler writes around them.
pub(super) fn keys(case: &Case) -> BTreeSet<String> {
    gfx10::decode(&assemble(case)).map(|code| code.iter().filter_map(|i| key(i, case.wave64)).collect()).unwrap_or_default()
}

/// The keys of the forms `vir/smt_forms.rs` validates that the translator
/// takes, and the entries none of whose forms it takes, with its reason.
fn accepted() -> (BTreeSet<String>, BTreeMap<&'static str, String>) {
    let (mut keys, mut taken, mut refused) = (BTreeSet::new(), BTreeSet::new(), BTreeMap::new());
    for f in smt_forms::forms() {
        let code = gfx10::decode(&enc::bytes(&[f.body.clone(), vec![enc::sopp("s_endpgm", 0)]].concat())).expect("a form's words");
        let Some(inst) = code.iter().find(|i| i.name() == Some(f.opcode)) else { continue };
        match caught(|| harness::Built::new(&f.body, false).translate()) {
            Ok(_) => {
                taken.insert(f.opcode);
                keys.extend(key(inst, false));
            }
            Err(why) => {
                refused.insert(f.opcode, why.lines().next().unwrap_or("").to_string());
            }
        }
    }
    refused.retain(|name, _| !taken.contains(name));
    (keys, refused)
}

mod tests {
    use super::*;

    /// The pool holds every entry of the table it does not leave out by
    /// name or by the translator's refusal, and every validated form's key
    /// is one of its forms'.
    #[test]
    fn the_pool_is_the_tables() {
        let p = pool();
        let named: BTreeSet<&str> = [&p.vector, &p.scalar, &p.compares, &p.cmpx, &p.flags].into_iter().flatten().map(|t| super::super::r#gen::base(t.op.name)).collect();
        let out: BTreeSet<&str> = p.left_out.iter().map(|(n, _)| *n).collect();
        for e in table::entries() {
            assert!(named.contains(e.name) != out.contains(e.name), "{}: in the pool and left out, or neither", e.name);
        }
        println!("{} entries in the pool, {} left out: {:?}", named.len(), out.len(), p.left_out);
        println!("{} validated forms the translator takes", p.universe.len());
        assert!(named.len() > 180 && p.universe.len() > 300, "{} entries, {} forms", named.len(), p.universe.len());
        let census: u32 = p.vector.iter().filter(|t| t.op.name == "v_mul_legacy_f32").map(|t| t.weight).sum();
        assert!(census > 100, "v_mul_legacy_f32 weighs {census}");
        assert!(counterexamples().get("v_fract_f32").is_some_and(|v| v.contains(&0x8000_0001)));
    }

    /// The spec generator makes every instruction of the pool, and most of
    /// the validated forms, in programs: each a tree `gen.rs` takes, whose
    /// text gives it back, which the table's console runs to its end.
    #[test]
    fn the_spec_generator_makes_the_pool_in_programs() {
        use super::super::r#gen::{SPEC, generate, valid};
        use super::super::text::File;
        let p = pool();
        let (mut names, mut forms) = (BTreeSet::new(), BTreeSet::new());
        for seed in SPEC..SPEC + 1500 {
            let case = generate(seed);
            assert!(valid(&case.body), "seed {seed:#x}");
            let file = File { notes: Vec::new(), seed: Some(seed), passes: None, verdict: "agree".into(), case: case.clone() };
            assert_eq!(File::parse(&file.print()).map(|f| f.case), Ok(case.clone()), "seed {seed:#x}");
            names.extend(instructions(&case.body).iter().map(|i| base(i.op)));
            forms.extend(keys(&case));
        }
        let missing: Vec<&str> = [&p.vector, &p.scalar, &p.compares, &p.cmpx, &p.flags].into_iter().flatten().map(|t| base(t.op.name)).filter(|n| !names.contains(n)).collect();
        assert!(missing.is_empty(), "never made: {missing:?}");
        let validated = p.universe.iter().filter(|k| forms.contains(*k)).count();
        assert!(validated * 10 >= p.universe.len() * 8, "{validated} validated forms of {} in programs", p.universe.len());
        for seed in SPEC..SPEC + 40 {
            let case = generate(seed);
            for input in super::super::fuzz::inputs(&case) {
                let world = super::super::fuzz::world(&input);
                let ran = super::super::oracle::run(&assemble(&case), case.wave64, case.threads, false, &world, Default::default());
                assert!(ran.is_ok(), "seed {seed:#x}: {:?}", ran.err());
            }
        }
    }
}
