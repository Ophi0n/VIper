//! The catalogue, `viper.isa/1`: a record for each instruction form of the RDNA 2
//! specification, what the specification says of it and what each layer of VIper does
//! with it, the confidence levels that hold with their evidence (never one number), and
//! the gaps, weighted by the title's use where a census is given.

use std::collections::{BTreeMap, HashMap, HashSet};

use larp_shader::gfx10::{Encoding, Instruction};
use serde::Serialize;
use serde_json::Value;

use super::decoder::{self, Decoded};
use super::forms::{Form, FormDef};
use super::probe::{self, Ir, ModifierProbe, Probe};
use super::sources::{self, CONSOLE, LOWER, Mention, PROBES, SMT_TESTS, TableEntry};
use super::spec::{OperandDef, Spec};
use super::tv::{self, Record as Tv};
use super::usage::Usage;

pub const SCHEMA: &str = "viper.isa/1";

/// The confidence levels, each held on its own with its evidence.
pub const LEVELS: [(&str, &str); 9] = [
    ("non_implemente", "non implémenté"),
    ("implemente_non_verifie", "implémenté non vérifié"),
    ("verifie_par_tests", "vérifié par tests"),
    (
        "verifie_par_reference_independante",
        "vérifié par une référence indépendante",
    ),
    ("prouve_dans_un_modele", "prouvé dans un modèle"),
    ("valide_materiel_hote", "validé sur le matériel hôte"),
    ("valide_console", "validé sur la console"),
    ("refute_par_contre_exemple", "réfuté par un contre-exemple"),
    (
        "indetermine",
        "comportement indéterminé ou insuffisamment documenté",
    ),
];

/// Refusals of the probe that come of its own program (a compute program with no image
/// descriptor, no interpolated attribute, its scalar loads stored as data, a mask built a
/// certain way, a jump to a register it sets), not of the form.
const PROBE_CONTEXT: [&str; 15] = [
    "a descriptor neither loaded nor built",
    "an interpolated attribute the stage data does not list",
    "a typed root view",
    "a lane mask holding lanes elsewhere read as data",
    "a carry-in from an untracked mask",
    "an LDS address",
    "a typed buffer load at an offset",
    "a typed buffer store of some channels or at an offset",
    "an image store to a mip level",
    "a descriptor read only as data",
    "a descriptor's address or format read as data",
    "a scalar memory read as data",
    "an indirect jump",
    "the first half of an interpolation",
    "an interpolation form",
];

const MODIFIERS: [&str; 37] = [
    "ABS",
    "NEG",
    "NEG_HI",
    "OMOD",
    "CLAMP",
    "OP_SEL",
    "OP_SEL_HI",
    "OP_SEL_HI_2",
    "DST_SEL",
    "DST_UNUSED",
    "SRC0_SEL",
    "SRC1_SEL",
    "SRC0_SEXT",
    "SRC1_SEXT",
    "SRC0_NEG",
    "SRC0_ABS",
    "SRC1_NEG",
    "SRC1_ABS",
    "DPP_CTRL",
    "ROW_MASK",
    "BANK_MASK",
    "BOUND_CTRL",
    "FI",
    "LANE_SEL_0",
    "GLC",
    "SLC",
    "DLC",
    "TFE",
    "LWE",
    "D16",
    "A16",
    "R128",
    "UNORM",
    "LDS",
    "OFFEN",
    "IDXEN",
    "GDS",
];

const TRANSCENDENTAL: [&str; 9] = [
    "v_rcp_",
    "v_rsq_",
    "v_sqrt_",
    "v_exp_",
    "v_log_",
    "v_sin_",
    "v_cos_",
    "v_rcp_iflag_",
    "v_ldexp_",
];

#[derive(Debug, Clone, Serialize)]
pub struct Level {
    pub level: &'static str,
    pub label: &'static str,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OperandRecord {
    pub field: Option<String>,
    pub role: &'static str,
    pub kind: String,
    pub format: String,
    pub bits: u32,
    pub implicit: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Effects {
    pub reads: Vec<&'static str>,
    pub writes: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Lowered {
    /// `lowered` (the probe's translation accepted), `not_lowered` (refused by the
    /// opcode's name), `refused` (refused for another reason), `inconclusive` (refused
    /// for the probe's own program), `not_decoded`, `not_probed`.
    pub status: String,
    pub reason: Option<String>,
    /// A buffer access accepted without a VGPR offset: why it was refused with one.
    pub refused_with_offen: Option<String>,
    pub named_in_lowering: Option<Mention>,
    pub modifiers: Vec<ModifierProbe>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Layer {
    /// `named`, `family`, `generated`, `absent`, `refused` (with why).
    pub status: String,
    pub detail: Option<String>,
    pub mention: Option<Mention>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Smt {
    /// `proved`, `refuted`, `unknown`, `out_of_domain`, `host_freedom`, or none.
    pub verdict: Option<String>,
    /// `file` (viper.tv/1 given) or `derived` (from `vir/smt_tests.rs`).
    pub from: &'static str,
    pub records: Vec<Tv>,
    /// The verdict of each variant of the translation, by its settings.
    pub variants: BTreeMap<String, String>,
    /// Lines of `vir/smt_tests.rs` that name the decoder's opcode.
    pub mentions: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Layers {
    pub decoded: Decoded,
    pub ir: Ir,
    pub lowered: Lowered,
    pub vir_table: Option<TableEntry>,
    pub console_interpreter: Layer,
    pub fuzzer: Layer,
    pub hardware_probe: Option<Mention>,
    pub smt: Smt,
}

/// The names the generations give the opcode: RDNA 2's (the specification), RDNA 1's,
/// and larp-shader's decoder's (Mesa ACO's merged GFX10 column).
#[derive(Debug, Clone, Serialize)]
pub struct Generations {
    pub rdna2: String,
    pub rdna1: Option<String>,
    pub decoder: Option<String>,
    /// RDNA 1's description where its name is not RDNA 2's.
    pub rdna1_description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageOf {
    pub count: u64,
    pub share_pct: f64,
    pub cost_share_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EncodingRef {
    pub name: String,
    pub conditions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FormRecord {
    pub id: String,
    pub name: String,
    pub form: &'static str,
    pub opcode: u32,
    pub encodings: Vec<EncodingRef>,
    pub group: String,
    pub subgroups: Vec<String>,
    pub flags: Vec<String>,
    pub description: String,
    pub operands: Vec<OperandRecord>,
    pub modifiers: Vec<String>,
    pub effects: Effects,
    pub side_effects: Vec<String>,
    pub numeric: Vec<String>,
    pub references: Vec<String>,
    pub generations: Generations,
    pub layers: Layers,
    pub levels: Vec<Level>,
    pub assumptions: Vec<String>,
    pub counterexamples: Vec<Value>,
    pub usage: Option<UsageOf>,
}

impl FormRecord {
    pub fn holds(&self, level: &str) -> bool {
        self.levels.iter().any(|l| l.level == level)
    }

    pub fn weight(&self) -> u64 {
        self.usage.as_ref().map_or(0, |u| u.count)
    }
}

/// What the catalogue is made with.
pub struct Inputs<'a> {
    pub spec: &'a Spec,
    pub rdna1: &'a Spec,
    pub usage: Option<&'a Usage>,
    pub tv: Option<&'a [Tv]>,
    pub probe: bool,
    pub jobs: usize,
}

fn role(o: &OperandDef) -> &'static str {
    match (o.input, o.output) {
        (true, true) => "inout",
        (false, true) => "out",
        _ => "in",
    }
}

fn class_of(o: &OperandDef) -> Option<&'static str> {
    Some(match o.kind.as_str() {
        "OPR_VGPR" | "OPR_SRC_VGPR" | "OPR_VGPR_OR_LDS" => "VGPR",
        "OPR_SRC" | "OPR_SRC_NOLDS" | "OPR_SRC_SIMPLE" => "VGPR or SGPR",
        "OPR_VCC" => "VCC",
        "OPR_EXEC" | "OPR_SDST_EXEC" => "EXEC",
        "OPR_SSRC_SPECIAL_SCC" => "SCC",
        "OPR_SDST_M0" | "OPR_SREG_M0_INL" if o.implicit => "M0",
        "OPR_GPUMEM" => "memory",
        "OPR_DSMEM" => "LDS",
        "OPR_FLAT_SCRATCH" => "scratch base",
        "OPR_PC" => "PC",
        k if k.starts_with("OPR_S") => "SGPR",
        _ => return None,
    })
}

fn effects(f: &FormDef) -> Effects {
    let (mut reads, mut writes) = (Vec::new(), Vec::new());
    let vector = f.form.is_vector_alu()
        || matches!(
            f.form.encoding(),
            Encoding::Ds
                | Encoding::Mubuf
                | Encoding::Mtbuf
                | Encoding::Mimg
                | Encoding::Flat
                | Encoding::Global
                | Encoding::Scratch
                | Encoding::Exp
                | Encoding::Vintrp
        );
    if vector {
        reads.push("EXEC");
    }
    for o in &f.base.operands {
        let Some(class) = class_of(o) else { continue };
        for (holds, list) in [(o.input, &mut reads), (o.output, &mut writes)] {
            if holds && !list.contains(&class) {
                list.push(class);
            }
        }
    }
    Effects { reads, writes }
}

fn side_effects(f: &FormDef, e: &Effects) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |holds: bool, what: &str| {
        if holds {
            out.push(what.to_owned());
        }
    };
    add(e.writes.contains(&"memory"), "writes memory");
    add(e.writes.contains(&"LDS"), "writes the LDS");
    add(
        f.name().contains("_atomic") || f.inst.subgroups.iter().any(|s| s == "ATOMIC"),
        "atomic",
    );
    add(f.inst.flags.iter().any(|x| x == "branch"), "branches");
    add(
        f.inst.flags.iter().any(|x| x == "program_terminator"),
        "ends the program",
    );
    add(e.writes.contains(&"EXEC"), "changes the lanes that run");
    add(f.inst.group == "MESSAGE", "sends a message");
    add(f.inst.group == "EXPORT", "exports");
    add(f.inst.group == "TRAP", "traps");
    add(
        f.inst.group == "WAVE_CONTROL",
        "controls the wave (waits, priority, barriers)",
    );
    out
}

fn numeric(spec: &Spec, f: &FormDef) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    for o in f.base.operands.iter().filter(|o| !o.implicit) {
        let Some(d) = spec.format(&o.format) else {
            continue;
        };
        match (d.kind.as_str(), d.components) {
            ("float", 1) => add(format!(
                "float{}: MODE's rounding and denormal controls apply",
                d.bits
            )),
            ("float", n) => add(format!("packed: {n} floats of {} bits", d.bits / n)),
            (_, n) if n > 1 => add(format!("packed: {n} values of {} bits", d.bits / n)),
            _ if d.name.contains("24") => add("24-bit integer operands".to_owned()),
            _ => {}
        }
    }
    let name = f.name();
    if name.contains("legacy") {
        add("legacy (DX9) rule: zero times anything is zero".to_owned());
    }
    if TRANSCENDENTAL.iter().any(|t| name.starts_with(t)) {
        add("an approximation on the console; the host's precision is its own".to_owned());
    }
    if f.base_encoding.field("CLAMP").is_some() || f.base_encoding.field("OMOD").is_some() {
        add("output modifiers in the encoding: clamp, multiply by 2, 4 or 0.5".to_owned());
    }
    out
}

fn console_layer(f: &FormDef, decoded: &str) -> Layer {
    if f.form.extension().is_some() && CONSOLE.text.contains("sdwa.is_none()") {
        return Layer {
            status: "refused".into(),
            detail: Some("the interpreter asserts no SDWA and no DPP".into()),
            mention: None,
        };
    }
    match CONSOLE
        .name_mention(decoded)
        .or_else(|| CONSOLE.family(decoded))
    {
        Some(m) => Layer {
            status: m.basis.clone(),
            detail: None,
            mention: Some(m),
        },
        None => Layer {
            status: "absent".into(),
            detail: None,
            mention: None,
        },
    }
}

fn fuzzer_layer(f: &FormDef, decoded: &str) -> Layer {
    let mention = |line| Mention {
        basis: "name".into(),
        file: sources::FUZZER.path.into(),
        line,
    };
    match sources::fuzzed(decoded) {
        Some((line, forms)) if forms.contains(&f.form) => Layer {
            status: "generated".into(),
            detail: None,
            mention: Some(mention(line)),
        },
        Some((line, forms)) => Layer {
            status: "absent".into(),
            detail: Some(format!(
                "generated as {}",
                forms.iter().map(|f| f.id()).collect::<Vec<_>>().join(", ")
            )),
            mention: Some(mention(line)),
        },
        None => Layer {
            status: "absent".into(),
            detail: None,
            mention: None,
        },
    }
}

fn lowered(decoded: &Decoded, probe: Option<&Probe>, name: &str) -> Lowered {
    let named_in_lowering = LOWER.name_mention(name);
    let not = |status: &str, reason: Option<String>| Lowered {
        status: status.into(),
        reason,
        refused_with_offen: None,
        named_in_lowering: named_in_lowering.clone(),
        modifiers: Vec::new(),
    };
    if decoded.decoder_name.is_none() {
        return not("not_decoded", decoded.problems.first().cloned());
    }
    let Some(p) = probe else {
        return not("not_probed", None);
    };
    let status = match (p.outcome.as_str(), p.reason.as_deref()) {
        ("accepted", _) => "lowered",
        _ if p.refused_by_name => "not_lowered",
        (_, Some(r)) if PROBE_CONTEXT.contains(&r) || r.starts_with("panic") => "inconclusive",
        _ => "refused",
    };
    Lowered {
        status: status.into(),
        reason: p.reason.clone(),
        refused_with_offen: p.refused_with_offen.clone(),
        named_in_lowering,
        modifiers: p.modifiers.clone(),
    }
}

fn smt(f: &FormDef, decoded: Option<&str>, tv_file: Option<&[Tv]>) -> Smt {
    let mentions = decoded.map_or(Vec::new(), |d| {
        SMT_TESTS
            .named(d)
            .into_iter()
            .map(|at| SMT_TESTS.line_of(at))
            .collect()
    });
    let (from, records): (&'static str, Vec<Tv>) = match tv_file {
        Some(all) => (
            "file",
            all.iter()
                .filter(|r| r.of(f, decoded))
                .cloned()
                .chain(decoded.map_or(Vec::new(), |d| tv::derived(f, d)))
                .collect(),
        ),
        None => ("derived", decoded.map_or(Vec::new(), |d| tv::derived(f, d))),
    };
    let all: Vec<&Tv> = records.iter().collect();
    let (verdict, variants) = (tv::verdict(&all), tv::variants(&all));
    Smt {
        verdict,
        from,
        variants,
        records,
        mentions,
    }
}

#[derive(Default)]
struct Held(BTreeMap<&'static str, Vec<String>>);

impl Held {
    fn hold(&mut self, level: &'static str, why: String) {
        self.0.entry(level).or_default().push(why);
    }

    fn has(&self, level: &str) -> bool {
        self.0.contains_key(level)
    }
}

const VERIFIED: [&str; 3] = [
    "verifie_par_tests",
    "verifie_par_reference_independante",
    "prouve_dans_un_modele",
];

/// The levels that hold for a record, each with its evidence.
fn levels(r: &FormRecord) -> Vec<Level> {
    let l = &r.layers;
    let mut held = Held::default();
    let lowered = l.lowered.status == "lowered";
    let named = l.lowered.named_in_lowering.as_ref();
    let reason = l.lowered.reason.as_deref().unwrap_or("?");
    match l.lowered.status.as_str() {
        "not_decoded" => held.hold(
            "non_implemente",
            format!("the decoder: {}", l.decoded.status),
        ),
        "not_lowered" => held.hold(
            "non_implemente",
            "the translator refuses the opcode by name".into(),
        ),
        "refused" if named.is_none() => held.hold(
            "non_implemente",
            format!("the probe is refused ({reason}) and lower.rs never names the opcode"),
        ),
        _ => {}
    }
    let generated = l.fuzzer.status == "generated";
    let interpreted = matches!(l.console_interpreter.status.as_str(), "name" | "family");
    if lowered && generated && interpreted {
        let at = |m: &Option<Mention>| {
            m.as_ref()
                .map_or(String::new(), |m| format!("{}:{}", m.file, m.line))
        };
        let (fuzz, console) = (at(&l.fuzzer.mention), at(&l.console_interpreter.mention));
        held.hold("verifie_par_tests", format!("generated by the fuzzer ({fuzz}), run by the console interpreter ({console}), the translation held against it"));
    }
    let plain =
        l.decoded.decoder_name.is_some() && r.form.contains("SDWA") == r.form.contains("DPP");
    if let Some(e) = l
        .vir_table
        .as_ref()
        .filter(|e| plain && e.cites.iter().any(|c| c.status == "verified"))
    {
        let mut sources: Vec<&str> = e
            .cites
            .iter()
            .filter(|c| c.status == "verified")
            .map(|c| c.source.as_str())
            .collect();
        sources.sort_unstable();
        sources.dedup();
        held.hold(
            "verifie_par_reference_independante",
            format!(
                "vir/table.rs:{} written from public sources, verified by {}",
                e.line,
                sources.join(", ")
            ),
        );
    }
    let renamed = r.generations.decoder.as_ref().filter(|d| **d != r.name);
    match l.smt.verdict.as_deref() {
        Some("proved") if renamed.is_some() => held.hold(
            "prouve_dans_un_modele",
            format!(
                "{}, of the decoder's GFX10.1 reading, not of RDNA 2's",
                smt_evidence(&l.smt)
            ),
        ),
        Some("proved") => held.hold("prouve_dans_un_modele", smt_evidence(&l.smt)),
        Some("refuted") => held.hold("refute_par_contre_exemple", smt_evidence(&l.smt)),
        Some("host_freedom") => held.hold(
            "indetermine",
            format!(
                "refuted only through the host's freedom: {}",
                smt_evidence(&l.smt)
            ),
        ),
        _ => {}
    }
    let implemented = lowered
        || named.is_some() && !matches!(l.lowered.status.as_str(), "not_lowered" | "not_decoded");
    if implemented && !VERIFIED.iter().any(|k| held.has(k)) && !held.has("non_implemente") {
        let how = match (lowered, l.ir.status.as_str()) {
            (true, "dropped") => {
                "the probe's translation is accepted; the IR drops it (scheduling only)".to_owned()
            }
            (true, _) => "the probe's translation is accepted".to_owned(),
            (false, _) => format!(
                "lower.rs names it (line {}); the probe is refused: {reason}",
                named.map_or(0, |m| m.line)
            ),
        };
        held.hold("implemente_non_verifie", how);
    }
    if let Some(d) = renamed {
        let rdna1 = if r.generations.rdna1.as_ref() == Some(d) {
            "RDNA 1's (GFX10.1) name for the opcode"
        } else {
            "a name RDNA 1 does not give it either"
        };
        held.hold("indetermine", format!("the decoder reads {d}, {rdna1}, where RDNA 2 (GFX10.3) defines {}: name and semantics differ", r.name));
    }
    if let Some(e) = &l.vir_table {
        if let Some(open) = &e.open {
            held.hold("indetermine", format!("vir/table.rs leaves open: {open}"));
        }
        for c in e.cites.iter().filter(|c| c.status == "differs") {
            held.hold("indetermine", format!("{} differs: {}", c.source, c.says));
        }
    }
    LEVELS
        .iter()
        .filter_map(|(level, label)| {
            held.0.remove(level).map(|evidence| Level {
                level,
                label,
                evidence,
            })
        })
        .collect()
}

fn smt_evidence(s: &Smt) -> String {
    let sources: Vec<&str> = s.records.iter().map(|r| r.source.as_str()).collect();
    format!("{} ({})", sources.join(", "), s.from)
}

fn references(f: &FormDef, r: &Layers) -> Vec<String> {
    let mut out = vec![format!(
        "AMD RDNA 2 machine-readable ISA, amdgpu_isa_rdna2.xml: {} in {}",
        f.inst.name,
        f.encodings
            .iter()
            .map(|(e, _)| format!("{} opcode {}", e.encoding, e.opcode))
            .collect::<Vec<_>>()
            .join(", ")
    )];
    out.push("crates/larp-shader/src/gfx10/opcodes.rs, fields.rs: the decoder (names from Mesa ACO's GFX10 column)".into());
    let at = |m: &Mention| format!("{}:{}", m.file, m.line);
    out.extend(
        r.lowered
            .named_in_lowering
            .as_ref()
            .map(|m| format!("{} (lowering)", at(m))),
    );
    out.extend(r.vir_table.as_ref().map(|e| {
        format!(
            "crates/larp-shader/vir/table.rs:{} (semantics, {} cites)",
            e.line,
            e.cites.len()
        )
    }));
    out.extend(
        r.console_interpreter
            .mention
            .as_ref()
            .map(|m| format!("{} (console interpreter)", at(m))),
    );
    out.extend(
        r.fuzzer
            .mention
            .as_ref()
            .map(|m| format!("{} (fuzzer)", at(m))),
    );
    out.extend(
        r.hardware_probe
            .as_ref()
            .map(|m| format!("{} (hardware probe, designed, not run)", at(m))),
    );
    out.extend(
        r.smt
            .mentions
            .iter()
            .map(|l| format!("{}:{l} (SMT test)", SMT_TESTS.path)),
    );
    for c in r.vir_table.iter().flat_map(|e| &e.cites) {
        out.push(format!("{} ({}): {}", c.source, c.place, c.status));
    }
    out
}

/// The record of `f`, from its decoder check, probe and the sources.
fn record(
    inputs: &Inputs,
    f: &FormDef,
    decoded: Decoded,
    probe: Option<&Probe>,
    rdna1: &HashMap<(Encoding, u32, Form), (&str, &str)>,
) -> FormRecord {
    let name = f.name();
    let decoder_name = decoded.decoder_name.clone();
    let as_decoded = decoder_name.as_deref();
    let effects = effects(f);
    let r1 = rdna1.get(&(f.form.encoding(), f.opcode, f.form)).copied();
    let layers = Layers {
        ir: probe.map_or_else(
            || Ir {
                status: "not_probed".into(),
                ..Ir::default()
            },
            |p| p.ir.clone(),
        ),
        lowered: lowered(&decoded, probe, as_decoded.unwrap_or(&name)),
        vir_table: as_decoded.and_then(sources::table_entry),
        console_interpreter: as_decoded.map_or(
            Layer {
                status: "absent".into(),
                detail: None,
                mention: None,
            },
            |d| console_layer(f, d),
        ),
        fuzzer: as_decoded.map_or(
            Layer {
                status: "absent".into(),
                detail: None,
                mention: None,
            },
            |d| fuzzer_layer(f, d),
        ),
        hardware_probe: as_decoded.and_then(|d| PROBES.name_mention(d)),
        smt: smt(f, as_decoded, inputs.tv),
        decoded,
    };
    let mut assumptions = Vec::new();
    assumptions.extend(layers.vir_table.as_ref().and_then(|e| e.open.clone()));
    assumptions.extend(
        layers
            .smt
            .records
            .iter()
            .flat_map(|r| r.assumptions.clone()),
    );
    assumptions.dedup();
    let counterexamples = layers
        .smt
        .records
        .iter()
        .filter_map(|r| r.counterexample.clone())
        .collect();
    let usage = inputs.usage.map(|u| UsageOf {
        count: u.count(f),
        share_pct: u.share(f),
        cost_share_pct: u.cost_share(f),
    });
    let mut r = FormRecord {
        id: f.id(),
        form: f.form.id(),
        opcode: f.opcode,
        encodings: f
            .encodings
            .iter()
            .map(|(e, _)| EncodingRef {
                name: e.encoding.clone(),
                conditions: e.conditions.clone(),
            })
            .collect(),
        group: f.inst.group.clone(),
        subgroups: f.inst.subgroups.clone(),
        flags: f.inst.flags.clone(),
        description: f.inst.description.clone(),
        operands: f
            .base
            .operands
            .iter()
            .map(|o| OperandRecord {
                field: o.field.clone(),
                role: role(o),
                kind: o.kind.clone(),
                format: o.format.clone(),
                bits: o.bits,
                implicit: o.implicit,
            })
            .collect(),
        modifiers: f
            .base_encoding
            .fields
            .iter()
            .map(|x| x.name.clone())
            .filter(|x| MODIFIERS.contains(&x.as_str()) || x.starts_with("LANE_SEL_"))
            .collect(),
        side_effects: side_effects(f, &effects),
        effects,
        numeric: numeric(inputs.spec, f),
        references: references(f, &layers),
        generations: Generations {
            rdna2: name.clone(),
            rdna1: r1.map(|(n, _)| n.to_ascii_lowercase()),
            rdna1_description: r1
                .filter(|(n, _)| !n.eq_ignore_ascii_case(&name))
                .map(|(_, d)| d.to_owned()),
            decoder: decoder_name,
        },
        layers,
        levels: Vec::new(),
        assumptions,
        counterexamples,
        usage,
        name,
    };
    r.levels = levels(&r);
    r
}

#[derive(Debug, Clone, Serialize)]
pub struct Gap {
    pub id: String,
    pub count: u64,
    pub share_pct: f64,
    pub why: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DecoderOnly {
    pub class: String,
    pub opcode: u32,
    pub name: String,
    /// The name RDNA 1 gives the same opcode, if any.
    pub rdna1: Option<String>,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Catalogue {
    pub schema: &'static str,
    pub spec: Value,
    pub inputs: Value,
    pub levels: Vec<Value>,
    pub summary: Value,
    pub gaps: BTreeMap<&'static str, Vec<Gap>>,
    pub decoder_only: Vec<DecoderOnly>,
    pub forms: Vec<FormRecord>,
}

fn gap(r: &FormRecord, why: String) -> Gap {
    Gap {
        id: r.id.clone(),
        count: r.weight(),
        share_pct: r.usage.as_ref().map_or(0.0, |u| u.share_pct),
        why,
    }
}

fn gaps(records: &[FormRecord]) -> BTreeMap<&'static str, Vec<Gap>> {
    let mut g: BTreeMap<&'static str, Vec<Gap>> = BTreeMap::new();
    let lowered_names: HashSet<&str> = records
        .iter()
        .filter(|r| r.layers.lowered.status == "lowered")
        .map(|r| r.name.as_str())
        .collect();
    for r in records {
        let l = &r.layers;
        if r.holds("non_implemente") {
            let why = l
                .lowered
                .reason
                .clone()
                .unwrap_or_else(|| l.lowered.status.clone());
            g.entry("absent").or_default().push(gap(r, why));
        }
        let why = format!(
            "{}: {}",
            l.lowered.status,
            l.lowered.reason.as_deref().unwrap_or("-")
        );
        if l.lowered.status == "inconclusive" {
            g.entry("inconclusive").or_default().push(gap(r, why));
        } else if l.lowered.status != "lowered"
            && (!r.holds("non_implemente") || lowered_names.contains(r.name.as_str()))
        {
            g.entry("partial").or_default().push(gap(r, why));
        }
        if let Some(offen) = &l.lowered.refused_with_offen {
            g.entry("partial").or_default().push(gap(
                r,
                format!("accepted without OFFEN, refused with the offset in a VGPR: {offen}"),
            ));
        }
        for m in l
            .lowered
            .modifiers
            .iter()
            .filter(|m| m.applies && m.outcome == "refused")
        {
            g.entry("partial").or_default().push(gap(
                r,
                format!(
                    "modifier {} refused: {}",
                    m.field,
                    m.reason.as_deref().unwrap_or("-")
                ),
            ));
        }
        if !l.decoded.agrees() {
            let fields = l.decoded.fields_differ.iter().map(|d| {
                let decoder = d.decoder.map_or("none".to_owned(), |v| v.to_string());
                format!("{}: specification {}, decoder {decoder}", d.field, d.spec)
            });
            let why: Vec<String> = l
                .decoded
                .problems
                .iter()
                .filter(|p| *p != "fields_differ")
                .cloned()
                .chain(fields)
                .collect();
            g.entry("mis_decoded")
                .or_default()
                .push(gap(r, why.join("; ")));
        }
        for m in l
            .lowered
            .modifiers
            .iter()
            .filter(|m| m.applies && m.outcome == "ignored")
        {
            g.entry("ignored_modifiers").or_default().push(gap(
                r,
                format!(
                    "{}: the translation is the same bytes with it as without it",
                    m.field
                ),
            ));
        }
        for why in approximations(r) {
            g.entry("approximations").or_default().push(gap(r, why));
        }
        if r.holds("implemente_non_verifie") {
            g.entry("translated_unverified").or_default().push(gap(
                r,
                r.levels
                    .iter()
                    .find(|x| x.level == "implemente_non_verifie")
                    .map_or(String::new(), |x| x.evidence.join("; ")),
            ));
        }
        if r.holds("prouve_dans_un_modele") {
            g.entry("proven").or_default().push(gap(
                r,
                r.layers
                    .smt
                    .records
                    .iter()
                    .flat_map(|t| t.assumptions.clone())
                    .collect::<Vec<_>>()
                    .join("; "),
            ));
        }
        if r.holds("refute_par_contre_exemple") {
            g.entry("refuted")
                .or_default()
                .push(gap(r, smt_evidence(&r.layers.smt)));
        }
        if !l.ir.differences.is_empty() {
            g.entry("ir_effects_differ")
                .or_default()
                .push(gap(r, l.ir.differences.join("; ")));
        }
    }
    for list in g.values_mut() {
        list.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));
    }
    g
}

fn approximations(r: &FormRecord) -> Vec<String> {
    let mut out = Vec::new();
    if r.layers.smt.verdict.as_deref() == Some("host_freedom") {
        out.push(
            "the translation is right up to a choice the host is free to make (SMT)".to_owned(),
        );
    }
    if TRANSCENDENTAL.iter().any(|t| r.name.starts_with(t)) && r.layers.lowered.status == "lowered"
    {
        out.push("transcendental: the host's precision stands for the console's".to_owned());
    }
    out
}

const DECODER_ENCODINGS: [Encoding; 20] = [
    Encoding::Sop2,
    Encoding::Sopk,
    Encoding::Sop1,
    Encoding::Sopc,
    Encoding::Sopp,
    Encoding::Smem,
    Encoding::Vop2,
    Encoding::Vop1,
    Encoding::Vopc,
    Encoding::Vop3,
    Encoding::Vop3p,
    Encoding::Vintrp,
    Encoding::Ds,
    Encoding::Mubuf,
    Encoding::Mtbuf,
    Encoding::Mimg,
    Encoding::Exp,
    Encoding::Flat,
    Encoding::Global,
    Encoding::Scratch,
];

/// The opcodes the decoder names that RDNA 2 does not define.
fn decoder_only(
    spec_forms: &[FormDef],
    rdna1: &HashMap<(Encoding, u32, Form), (&str, &str)>,
    usage: Option<&Usage>,
) -> Vec<DecoderOnly> {
    let known: HashSet<(Encoding, u32)> = spec_forms
        .iter()
        .map(|f| (f.form.encoding(), f.opcode))
        .collect();
    let mut out = Vec::new();
    for encoding in DECODER_ENCODINGS {
        let top = if encoding == Encoding::Exp { 1 } else { 0x400 };
        for opcode in 0..top {
            let Some(name) = (Instruction {
                offset: 0,
                encoding,
                opcode,
                words: Vec::new(),
            })
            .name() else {
                continue;
            };
            if known.contains(&(encoding, opcode.into())) {
                continue;
            }
            let class = format!("{encoding:?}").to_uppercase();
            let r1 = rdna1
                .iter()
                .find(|((e, o, _), _)| *e == encoding && *o == u32::from(opcode))
                .map(|(_, (n, _))| n.to_ascii_lowercase());
            let count = usage.map_or(0, |u| {
                u.rows
                    .iter()
                    .filter(|r| r.class == class && r.opcode == u32::from(opcode))
                    .map(|r| r.count)
                    .sum()
            });
            out.push(DecoderOnly {
                class,
                opcode: opcode.into(),
                name: name.to_owned(),
                rdna1: r1,
                count,
            });
        }
    }
    out
}

fn summary(records: &[FormRecord], usage: Option<&Usage>, decoder_only: &[DecoderOnly]) -> Value {
    let total: u64 = records.iter().map(FormRecord::weight).sum();
    let by_level: serde_json::Map<String, Value> = LEVELS
        .iter()
        .map(|(level, label)| {
            let held: Vec<&FormRecord> = records.iter().filter(|r| r.holds(level)).collect();
            let weight: u64 = held.iter().map(|r| r.weight()).sum();
            let instructions: HashSet<&str> = held.iter().map(|r| r.name.as_str()).collect();
            let v = serde_json::json!({ "label": label, "forms": held.len(), "instructions": instructions.len(), "occurrences": weight });
            ((*level).to_owned(), v)
        })
        .collect();
    let count = |f: &dyn Fn(&FormRecord) -> String| {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for r in records {
            *m.entry(f(r)).or_default() += 1;
        }
        m
    };
    let instructions: HashSet<&str> = records.iter().map(|r| r.name.as_str()).collect();
    serde_json::json!({
        "forms": records.len(),
        "instructions": instructions.len(),
        "levels": by_level,
        "no_level": records.iter().filter(|r| r.levels.is_empty()).count(),
        "decoded": count(&|r| r.layers.decoded.status.clone()),
        "lowered": count(&|r| r.layers.lowered.status.clone()),
        "ir": count(&|r| r.layers.ir.status.clone()),
        "vir_table": records.iter().filter(|r| r.layers.vir_table.is_some()).count(),
        "console_interpreter": count(&|r| r.layers.console_interpreter.status.clone()),
        "fuzzer": records.iter().filter(|r| r.layers.fuzzer.status == "generated").count(),
        "smt": count(&|r| r.layers.smt.verdict.clone().unwrap_or_else(|| "none".into())),
        "hardware_probes_designed": records.iter().filter(|r| r.layers.hardware_probe.is_some()).count(),
        "decoder_only": decoder_only.len(),
        "usage": usage.map(|u| serde_json::json!({
            "file": u.file,
            "source": u.source,
            "instructions": u.instructions,
            "programs": u.programs,
            "matched": total,
            "matched_pct": 100.0 * total as f64 / u.instructions.max(1) as f64,
            "decoder_only_occurrences": decoder_only.iter().map(|d| d.count).sum::<u64>(),
            "extensions_counted": u.has_extensions(),
            "cost": u.cost.is_some(),
        })),
    })
}

/// The catalogue of `inputs`.
pub fn build(inputs: &Inputs) -> anyhow::Result<Catalogue> {
    let spec_forms = super::forms::forms(inputs.spec)?;
    let rdna1_forms = super::forms::forms(inputs.rdna1)?;
    let rdna1: HashMap<(Encoding, u32, Form), (&str, &str)> = rdna1_forms
        .iter()
        .map(|f| {
            (
                (f.form.encoding(), f.opcode, f.form),
                (f.inst.name.as_str(), f.inst.description.as_str()),
            )
        })
        .collect();
    let probes: Vec<Option<Probe>> = match inputs.probe {
        true => probe::all(inputs.spec, &spec_forms, inputs.jobs)
            .into_iter()
            .map(Some)
            .collect(),
        false => vec![None; spec_forms.len()],
    };
    let records: Vec<FormRecord> = spec_forms
        .iter()
        .zip(&probes)
        .map(|(f, p)| record(inputs, f, decoder::check(f), p.as_ref(), &rdna1))
        .collect();
    let only = decoder_only(&spec_forms, &rdna1, inputs.usage);
    let s = &inputs.spec.source;
    Ok(Catalogue {
        schema: SCHEMA,
        spec: serde_json::json!({
            "architecture": s.architecture, "file": s.file, "file_sha256": s.file_sha256, "release_date": s.release_date,
            "schema_version": s.schema_version, "license": s.license, "copyright": s.copyright, "url": s.url,
            "rdna1_file": inputs.rdna1.source.file,
        }),
        inputs: serde_json::json!({
            "sources": sources::ALL.iter().map(|x| serde_json::json!({"path": x.path, "blake3": blake3::hash(x.text.as_bytes()).to_hex().to_string()})).collect::<Vec<_>>(),
            "probe": inputs.probe,
            "tv": if inputs.tv.is_some() { "file" } else { "derived from vir/smt_tests.rs" },
            "usage": inputs.usage.map(|u| u.file.clone()),
        }),
        levels: LEVELS
            .iter()
            .map(|(id, label)| serde_json::json!({"id": id, "label": label}))
            .collect(),
        summary: summary(&records, inputs.usage, &only),
        gaps: gaps(&records),
        decoder_only: only,
        forms: records,
    })
}
