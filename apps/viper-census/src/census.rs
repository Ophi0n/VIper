//! What one shader container holds beside its machine code, and the
//! tally over a corpus: whether the program's original DXIL bitcode is
//! there, whether PC could take it, and what the surviving parts say.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use larp_shader::{Container, FourCC, NativeProgram, ResourceType, native_programs};

use crate::console::{self, Bitcode, Program};
use crate::dxil::{self, Class, Facts};
use crate::module;
use crate::ops::{self, Op};
use crate::parts::{self, Element, Psv, RootSignature};

/// The triple of PC DXIL; the console's compiler writes its own.
pub const PC_TRIPLE: &str = "dxil-ms-dx";

/// What stands where the bitcode would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kept {
    Bitcode,
    Nobc,
    OtherStub,
    Absent,
}

const KEPT: [(Kept, &str); 4] = [
    (Kept::Bitcode, "bitcode"),
    (Kept::Nobc, "NOBC"),
    (Kept::OtherStub, "other stub"),
    (Kept::Absent, "absent"),
];

/// What a module's bitcode needs before PC takes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Analysis {
    pub triple: String,
    pub facts: Facts,
    /// The module has the type `half`.
    pub half: bool,
    pub instructions: u32,
    /// Calls per `dx.op` opcode.
    pub opcodes: BTreeMap<i64, u32>,
    /// Calls per function that is no `dx.op` (`xbox.*` and the like).
    pub foreign: BTreeMap<String, u32>,
    /// Why PC cannot take the module, each with its number of calls.
    pub blockers: BTreeMap<String, u32>,
    /// The mechanical rewrites that would make it PC DXIL.
    pub rewrites: BTreeSet<&'static str>,
}

/// Reads a module and holds it against PC DXIL.
pub fn analyse(bitcode: &[u8]) -> Result<Analysis, module::Error> {
    let m = module::parse(bitcode)?;
    let mut a = Analysis {
        triple: m.triple.clone(),
        facts: dxil::facts(&m),
        half: m.types.contains(&module::Type::Half),
        instructions: m.instructions,
        ..Analysis::default()
    };
    let minor = a.facts.version.map_or(0, |v| v.1);
    if a.triple != PC_TRIPLE {
        a.rewrites.insert("retarget-triple");
    }
    if m.named
        .iter()
        .any(|(name, _)| !name.starts_with("dx.") && !name.starts_with("llvm."))
    {
        a.rewrites.insert("strip-named-metadata");
    }
    for e in &a.facts.entries {
        if e.tags.iter().any(|tag| !dxil::ENTRY_TAGS.contains(tag)) {
            a.rewrites.insert("strip-entry-tags");
        }
        if e.flags & !dxil::SHADER_FLAGS != 0 {
            a.rewrites.insert("clear-shader-flags");
        }
    }
    let mut block = |what: String, calls: u32| *a.blockers.entry(what).or_default() += calls;
    for r in a
        .facts
        .resources
        .iter()
        .filter(|r| r.kind > dxil::RESOURCE_KINDS)
    {
        block(format!("resource kind {} is not a PC kind", r.kind), 0);
    }
    for (&(function, first), &calls) in &m.calls {
        let f = &m.functions[function as usize];
        if !f.declaration {
            continue;
        }
        let Some(class) = ops::class_of(&f.name) else {
            if !f.name.starts_with("llvm.lifetime.") {
                *a.foreign.entry(f.name.clone()).or_default() += calls;
                block(format!("calls @{}", f.name), calls);
            }
            continue;
        };
        if !ops::is_class(class) {
            block(format!("calls @{}, no PC operation class", f.name), calls);
        }
        let Some(opcode) = first else {
            block(
                format!("calls @{} with an opcode that is no constant", f.name),
                calls,
            );
            continue;
        };
        *a.opcodes.entry(opcode).or_default() += calls;
        match ops::lookup(opcode) {
            Op::Pc {
                name, class: pc, ..
            } if pc != class => {
                block(
                    format!(
                        "opcode {opcode} through @{} (on PC it is {name}, dx.op.{pc})",
                        f.name
                    ),
                    calls,
                );
            }
            Op::Pc { minor: since, .. } if since > minor => {
                a.rewrites.insert("raise-dxil-version");
            }
            Op::Pc { .. } => {}
            Op::Reserved | Op::Unknown => block(
                format!("opcode {opcode} through @{} is no PC opcode", f.name),
                calls,
            ),
        }
    }
    Ok(a)
}

/// Whether PC could take a program's original DXIL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The bitcode as it is, once out of the console's wrapping.
    AsIs,
    /// After these mechanical rewrites.
    Rewrite(BTreeSet<&'static str>),
    No(Vec<String>),
}

pub struct Report<'a> {
    pub parts: Vec<(FourCC, usize)>,
    pub program: Option<Program<'a>>,
    pub native: Result<Vec<NativeProgram>, String>,
    /// Of the `DXIL` part's bitcode, where it has one.
    pub analysis: Option<Result<Analysis, module::Error>>,
    pub psv: Option<Result<Psv, &'static str>>,
    /// `ISG1`, `OSG1`, `PSG1`, each if present.
    pub signatures: Vec<(FourCC, Result<Vec<Element>, &'static str>)>,
    pub root: Option<Result<RootSignature, &'static str>>,
    pub features: Option<u64>,
    /// `PRIV`, `HASH` and the like, as they are.
    pub opaque: Vec<(FourCC, &'a [u8])>,
}

const PRIV: FourCC = FourCC(*b"PRIV");

pub fn report<'a>(c: &Container<'a>) -> Report<'a> {
    let dxil = c.part(FourCC::DXIL).map(|p| p.data);
    let program = dxil.and_then(console::program);
    let analysis = match program.as_ref().map(|p| p.bitcode) {
        Some(Bitcode::Present(bitcode)) => Some(analyse(bitcode)),
        _ => None,
    };
    let signatures = [FourCC::ISG1, FourCC::OSG1, FourCC::PSG1];
    let opaque = [PRIV, FourCC::HASH, FourCC::ILDN];
    Report {
        parts: c.parts.iter().map(|p| (p.fourcc, p.data.len())).collect(),
        program,
        native: dxil.map_or(Ok(Vec::new()), |d| {
            native_programs(d).map_err(|e| e.to_string())
        }),
        analysis,
        psv: c.part(FourCC::PSV0).map(|p| parts::psv(p.data)),
        signatures: signatures
            .iter()
            .filter_map(|&f| Some((f, parts::signature(c.part(f)?.data))))
            .collect(),
        root: c.part(FourCC::RTS0).map(|p| parts::root_signature(p.data)),
        features: c
            .part(FourCC::SFI0)
            .and_then(|p| Some(u64::from_le_bytes(p.data.get(..8)?.try_into().ok()?))),
        opaque: opaque
            .iter()
            .filter_map(|&f| Some((f, c.part(f)?.data)))
            .collect(),
    }
}

fn stage_name(kind: u16) -> String {
    let names = [
        "pixel", "vertex", "geometry", "hull", "domain", "compute", "library",
    ];
    match (names.get(usize::from(kind)), kind) {
        (Some(name), _) => (*name).to_owned(),
        (None, 13) => "mesh".to_owned(),
        (None, 14) => "amplification".to_owned(),
        _ => format!("kind {kind}"),
    }
}

impl Report<'_> {
    pub fn kept(&self) -> Kept {
        match self.program.as_ref().map(|p| p.bitcode) {
            Some(Bitcode::Present(_)) => Kept::Bitcode,
            Some(Bitcode::Nobc(_)) => Kept::Nobc,
            Some(Bitcode::Stub { .. }) => Kept::OtherStub,
            Some(Bitcode::Absent) | None => Kept::Absent,
        }
    }

    /// The stage the program header names, else the one `PSV0` names.
    pub fn stage(&self) -> String {
        let psv = self.psv.as_ref().and_then(|p| p.as_ref().ok()?.stage);
        match (&self.program, psv) {
            (Some(p), _) => stage_name(p.kind),
            (None, Some(stage)) => stage_name(stage.into()),
            _ => "unknown".to_owned(),
        }
    }

    /// Bytes of machine code, all programs of the container together.
    pub fn code_bytes(&self) -> usize {
        self.native.iter().flatten().map(|n| n.code.len()).sum()
    }

    pub fn verdict(&self) -> Verdict {
        let analysis = match (&self.analysis, self.kept()) {
            (Some(Ok(a)), _) => a,
            (Some(Err(e)), _) => return Verdict::No(vec![format!("bitcode not read: {e}")]),
            (None, kept) => {
                let name = KEPT
                    .iter()
                    .find(|k| k.0 == kept)
                    .expect("every case is named")
                    .1;
                return Verdict::No(vec![format!("no bitcode ({name})")]);
            }
        };
        if !analysis.blockers.is_empty() {
            return Verdict::No(analysis.blockers.keys().cloned().collect());
        }
        let mut rewrites = analysis.rewrites.clone();
        if !matches!(self.psv, Some(Ok(_))) {
            rewrites.insert("rebuild-psv0");
        }
        let shaped = |f| {
            self.signatures
                .iter()
                .any(|(fourcc, rows)| *fourcc == f && rows.is_ok())
        };
        if !shaped(FourCC::ISG1) || !shaped(FourCC::OSG1) {
            rewrites.insert("rebuild-signatures");
        }
        match rewrites.is_empty() {
            true => Verdict::AsIs,
            false => Verdict::Rewrite(rewrites),
        }
    }

    /// How many `PSV0` bindings the machine code's own table of used
    /// resources names too (same class, a register in the binding's
    /// range; that table has no register space), and how many it does not.
    pub fn bindings_named(&self) -> (usize, usize) {
        let (Some(Ok(psv)), Ok([_, ..])) = (&self.psv, self.native.as_deref()) else {
            return (0, 0);
        };
        let named = |b: &&parts::Binding| {
            let used = self.native.iter().flatten().flat_map(|n| &n.used);
            used.into_iter().any(|u| {
                let class = match u.kind {
                    ResourceType::Srv => Some(Class::Srv),
                    ResourceType::Uav => Some(Class::Uav),
                    ResourceType::Cbv => Some(Class::Cbuffer),
                    ResourceType::Sampler => Some(Class::Sampler),
                    ResourceType::Other(_) => None,
                };
                class == b.class() && (b.lower..=b.upper).contains(&u.lower_bound)
            })
        };
        let yes = psv.resources.iter().filter(named).count();
        (yes, psv.resources.len() - yes)
    }

    /// One line: stage, what is kept, sizes.
    pub fn line(&self) -> String {
        let kept = KEPT
            .iter()
            .find(|k| k.0 == self.kept())
            .expect("every case is named")
            .1;
        let mut line = format!(
            "{} {kept}, machine code {} B",
            self.stage(),
            self.code_bytes()
        );
        if let Some(Ok(psv)) = &self.psv {
            let _ = write!(line, ", PSV0 {} bindings", psv.resources.len());
            if let Some(entry) = psv.entry.as_deref().filter(|e| !e.is_empty()) {
                let _ = write!(line, ", entry {entry}");
            }
        }
        if let Some(Ok(a)) = &self.analysis {
            let _ = write!(line, ", triple {}", a.triple);
        }
        line
    }

    /// Everything the container says, a line each.
    pub fn detail(&self) -> Vec<String> {
        let mut out = Vec::new();
        let parts: Vec<_> = self
            .parts
            .iter()
            .map(|(f, size)| format!("{f} {size}"))
            .collect();
        out.push(format!("parts: {}", parts.join(", ")));
        if let Some(p) = &self.program {
            let bitcode = match p.bitcode {
                Bitcode::Present(b) => format!("bitcode {} B", b.len()),
                Bitcode::Nobc(at) => format!("NOBC at {at:#x} of the part"),
                Bitcode::Stub { size, head } => {
                    format!("a stub of {size} B beginning {}", hex(&head))
                }
                Bitcode::Absent => "no bitcode bytes".to_owned(),
            };
            let layout = if p.standard { "PC" } else { "console" };
            out.push(format!(
                "program: {} sm{}.{} dxil {:#x}, {bitcode}, {layout} layout",
                stage_name(p.kind),
                p.model.0,
                p.model.1,
                p.dxil_version
            ));
            for b in &p.xdat {
                let head = hex(&b.data[..b.data.len().min(8)]);
                out.push(format!(
                    "  XDAT kind {:#04x} at {:#x}, {} B: {head}",
                    b.kind,
                    b.offset,
                    b.data.len()
                ));
                if b.kind == console::KIND_OPTIONS {
                    out.push(format!("    options: {:?}", parts::strings(b.data)));
                }
            }
        }
        match &self.native {
            Ok(programs) => {
                for n in programs {
                    let wave = if n.wave64 { 64 } else { 32 };
                    out.push(format!(
                        "machine code: {:?} {} B, wave{wave}, {} VGPRs",
                        n.stage,
                        n.code.len(),
                        n.vgprs
                    ));
                    out.extend(n.layout.iter().map(|p| format!("  root {p:?}")));
                    out.extend(n.used.iter().map(|u| format!("  used {u:?}")));
                }
            }
            Err(e) => out.push(format!("machine code not read: {e}")),
        }
        if let Some(flags) = self.features {
            out.push(format!(
                "SFI0 {flags:#x}: {}",
                parts::features(flags).join(", ")
            ));
        }
        match &self.psv {
            Some(Ok(psv)) => out.extend(self.psv_lines(psv)),
            Some(Err(e)) => out.push(format!("PSV0 not PC-shaped: {e}")),
            None => {}
        }
        for (fourcc, rows) in &self.signatures {
            match rows {
                Ok(rows) => {
                    out.push(format!("{fourcc}: {} rows", rows.len()));
                    out.extend(rows.iter().map(|e| {
                        format!(
                            "  {}{} register {} mask {:#x} system value {} component {} minimum precision {}",
                            e.name, e.index, e.register, e.mask, e.system_value, e.component, e.min_precision
                        )
                    }));
                }
                Err(e) => out.push(format!("{fourcc} not PC-shaped: {e}")),
            }
        }
        match &self.root {
            Some(Ok(root)) => out.push(format!(
                "RTS0: version {}, flags {:#x}, {} parameters, {} static samplers",
                root.version,
                root.flags,
                root.parameters.len(),
                root.static_samplers.len()
            )),
            Some(Err(e)) => out.push(format!("RTS0 not PC-shaped: {e}")),
            None => {}
        }
        for (fourcc, data) in &self.opaque {
            let head = hex(&data[..data.len().min(24)]);
            out.push(format!("{fourcc}: {} B: {head}", data.len()));
            if *fourcc != FourCC::HASH {
                out.push(format!("  strings: {:?}", parts::strings(data)));
            }
        }
        match &self.analysis {
            Some(Ok(a)) => out.extend(self.analysis_lines(a)),
            Some(Err(e)) => out.push(format!("bitcode not read: {e}")),
            None => {}
        }
        out.push(match self.verdict() {
            Verdict::AsIs => "original DXIL: PC could take it as it is".to_owned(),
            Verdict::Rewrite(r) => format!(
                "original DXIL: after {}",
                r.into_iter().collect::<Vec<_>>().join(", ")
            ),
            Verdict::No(why) => format!("original DXIL: no: {}", why.join("; ")),
        });
        out
    }

    fn psv_lines(&self, psv: &Psv) -> Vec<String> {
        let kind = self
            .program
            .as_ref()
            .map_or(u16::from(psv.stage.unwrap_or(u8::MAX)), |p| p.kind);
        let mut out = vec![format!(
            "PSV0: info {} B, wave lanes {}..{}, {}",
            psv.info_size,
            psv.wave.0,
            psv.wave.1,
            psv.stage_facts(kind)
        )];
        if let Some(entry) = &psv.entry {
            out.push(format!(
                "  entry {entry:?}, thread group {:?}",
                psv.threads.unwrap_or_default()
            ));
        }
        for b in &psv.resources {
            let letter = b.class().map_or('?', Class::letter);
            let kind = b.kind.map_or(String::new(), |(kind, flags)| {
                format!(", kind {kind}, flags {flags:#x}")
            });
            out.push(format!(
                "  {letter}{}..{} space {} type {}{kind}",
                b.lower, b.upper, b.space, b.ty
            ));
        }
        let (named, not) = self.bindings_named();
        if named + not > 0 {
            out.push(format!(
                "  bindings the machine code's used-resource table names too: {named}, not: {not}"
            ));
        }
        out.extend(psv.elements.iter().map(|e| {
            format!(
                "  element {} rows {} from {}, columns {} from {}, semantic {}, component {}, interpolation {}",
                e.name, e.rows, e.start_row, e.columns, e.start_column, e.semantic, e.component, e.interpolation
            )
        }));
        out
    }

    fn analysis_lines(&self, a: &Analysis) -> Vec<String> {
        let f = &a.facts;
        let pair = |v: Option<(u32, u32)>| v.map_or("?".to_owned(), |(a, b)| format!("{a}.{b}"));
        let model = f
            .model
            .as_ref()
            .map_or("?".to_owned(), |(stage, a, b)| format!("{stage}_{a}_{b}"));
        let mut out = vec![format!(
            "module: triple {}, {model}, dxil {}, validator {}, {} instructions, half {}",
            a.triple,
            pair(f.version),
            pair(f.validator),
            a.instructions,
            a.half
        )];
        for e in &f.entries {
            out.push(format!(
                "  entry {}: flags {:#x} (early depth-stencil {}, native 16-bit {}), threads {:?}, wave {:?}",
                e.name,
                e.flags,
                e.flags & dxil::FLAG_EARLY_DEPTH_STENCIL != 0,
                e.flags & dxil::FLAG_NATIVE_LOW_PRECISION != 0,
                e.threads,
                e.wave
            ));
        }
        for r in &f.resources {
            let covered = match &self.root {
                Some(Ok(root)) if !root.covers(r) => ", not in RTS0",
                _ => "",
            };
            out.push(format!(
                "  {}{} space {} range {} kind {} {:?} {} bytes {:?} element {:?} stride {:?}{covered}",
                r.class.letter(),
                r.lower,
                r.space,
                r.range as i32,
                r.kind,
                r.name,
                r.ty,
                r.cbuffer_bytes,
                r.element,
                r.stride
            ));
        }
        let name = |opcode: i64| match ops::lookup(opcode) {
            Op::Pc { name, .. } => name,
            Op::Reserved => "reserved",
            Op::Unknown => "unknown",
        };
        let opcodes: Vec<_> = a
            .opcodes
            .iter()
            .map(|(&o, n)| format!("{o} {} x{n}", name(o)))
            .collect();
        out.push(format!("  dx.op: {}", opcodes.join(", ")));
        out.extend(
            a.foreign
                .iter()
                .map(|(name, n)| format!("  foreign function @{name} x{n}")),
        );
        out
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Machine code size classes, by their upper bounds in bytes.
const SIZES: [(usize, &str); 4] = [
    (4 << 10, "under 4 KiB"),
    (16 << 10, "4 to 16 KiB"),
    (64 << 10, "16 to 64 KiB"),
    (usize::MAX, "64 KiB and up"),
];

/// Programs and their machine code bytes, by what is kept.
#[derive(Default, Clone, Copy)]
struct Tally {
    programs: [usize; 4],
    bytes: [usize; 4],
}

impl Tally {
    fn add(&mut self, kept: Kept, bytes: usize) {
        self.programs[kept as usize] += 1;
        self.bytes[kept as usize] += bytes;
    }

    fn line(&self) -> String {
        let total: usize = self.bytes.iter().sum();
        let share = if total == 0 {
            0.0
        } else {
            100.0 * self.bytes[0] as f64 / total as f64
        };
        let counts: Vec<_> = KEPT
            .iter()
            .map(|(k, name)| format!("{name} {}", self.programs[*k as usize]))
            .collect();
        format!(
            "{} ({share:.1}% of {} KiB of machine code with bitcode)",
            counts.join(" / "),
            total >> 10
        )
    }
}

/// The tally over every container given to [`Corpus::add`].
#[derive(Default)]
pub struct Corpus {
    all: Tally,
    by_stage: BTreeMap<String, Tally>,
    by_size: [Tally; 4],
    /// Containers per list of parts, and per list of `XDAT` kinds.
    part_sets: BTreeMap<String, usize>,
    xdat_sets: BTreeMap<String, usize>,
    stubs: BTreeMap<String, usize>,
    options: BTreeMap<String, usize>,
    features: BTreeMap<String, usize>,
    psv_shapes: BTreeMap<String, usize>,
    /// `PSV0` bindings: named by the machine code's table too, not named.
    bindings: (usize, usize),
    entries: usize,
    /// Signature rows, and those of 16 bits or with a minimum precision.
    rows: (usize, usize),
    opaque: BTreeMap<String, usize>,
    triples: BTreeMap<String, usize>,
    validators: BTreeMap<String, usize>,
    verdicts: [usize; 3],
    rewrites: BTreeMap<&'static str, usize>,
    /// Programs and calls per reason.
    blockers: BTreeMap<String, (usize, u32)>,
}

fn count(map: &mut BTreeMap<String, usize>, key: String) {
    *map.entry(key).or_default() += 1;
}

impl Corpus {
    pub fn add(&mut self, r: &Report) {
        let (kept, bytes) = (r.kept(), r.code_bytes());
        self.all.add(kept, bytes);
        self.by_stage.entry(r.stage()).or_default().add(kept, bytes);
        let size = SIZES
            .iter()
            .position(|&(below, _)| bytes < below)
            .unwrap_or(3);
        self.by_size[size].add(kept, bytes);
        count(
            &mut self.part_sets,
            r.parts
                .iter()
                .map(|(f, _)| f.to_string())
                .collect::<Vec<_>>()
                .join(";"),
        );
        if let Some(p) = &r.program {
            count(
                &mut self.xdat_sets,
                p.xdat
                    .iter()
                    .map(|b| format!("{:#04x}", b.kind))
                    .collect::<Vec<_>>()
                    .join(";"),
            );
            if let Bitcode::Stub { size, head } = p.bitcode {
                count(
                    &mut self.stubs,
                    format!("{size} B beginning {}", hex(&head)),
                );
            }
            let options = p.xdat.iter().filter(|b| b.kind == console::KIND_OPTIONS);
            for option in options.flat_map(|b| parts::strings(b.data)) {
                count(&mut self.options, option);
            }
        }
        for name in r.features.map(parts::features).unwrap_or_default() {
            count(&mut self.features, name);
        }
        match &r.psv {
            Some(Ok(psv)) => {
                count(
                    &mut self.psv_shapes,
                    format!(
                        "info {} B, resource records {} B",
                        psv.info_size, psv.record_size
                    ),
                );
                self.entries += usize::from(psv.entry.as_ref().is_some_and(|e| !e.is_empty()));
                let (named, not) = r.bindings_named();
                self.bindings = (self.bindings.0 + named, self.bindings.1 + not);
            }
            Some(Err(e)) => count(&mut self.psv_shapes, format!("not PC-shaped: {e}")),
            None => count(&mut self.psv_shapes, "absent".to_owned()),
        }
        for e in r
            .signatures
            .iter()
            .filter_map(|(_, rows)| rows.as_ref().ok())
            .flatten()
        {
            self.rows.0 += 1;
            self.rows.1 += usize::from(e.min_precision != 0 || (4..=6).contains(&e.component));
        }
        for (fourcc, data) in &r.opaque {
            let head = hex(&data[..data.len().min(4)]);
            count(&mut self.opaque, format!("{fourcc} beginning {head}"));
        }
        if let Some(Ok(a)) = &r.analysis {
            count(&mut self.triples, a.triple.clone());
            count(
                &mut self.validators,
                a.facts
                    .validator
                    .map_or("none".to_owned(), |(a, b)| format!("{a}.{b}")),
            );
            for (what, &calls) in &a.blockers {
                let e = self.blockers.entry(what.clone()).or_default();
                *e = (e.0 + 1, e.1 + calls);
            }
        }
        if kept != Kept::Bitcode {
            return;
        }
        match r.verdict() {
            Verdict::AsIs => self.verdicts[0] += 1,
            Verdict::Rewrite(rewrites) => {
                self.verdicts[1] += 1;
                for rewrite in rewrites {
                    *self.rewrites.entry(rewrite).or_default() += 1;
                }
            }
            Verdict::No(_) => self.verdicts[2] += 1,
        }
    }

    /// The summary, a line each; the first is the answer.
    pub fn summary(&self) -> Vec<String> {
        let mut out = vec![format!("original DXIL: {}", self.all.line())];
        out.extend(
            self.by_stage
                .iter()
                .map(|(stage, t)| format!("  {stage:<14}{}", t.line())),
        );
        out.push("by machine code size:".to_owned());
        out.extend(
            SIZES
                .iter()
                .zip(&self.by_size)
                .map(|((_, name), t)| format!("  {name:<14}{}", t.line())),
        );
        let mut list = |title: &str, map: &BTreeMap<String, usize>| {
            if map.is_empty() {
                return;
            }
            out.push(title.to_owned());
            let mut rows: Vec<_> = map.iter().collect();
            rows.sort_by_key(|&(_, n)| std::cmp::Reverse(*n));
            out.extend(
                rows.iter()
                    .take(24)
                    .map(|(key, n)| format!("  {n:>7}  {key}")),
            );
            if rows.len() > 24 {
                out.push(format!("  ... and {} more", rows.len() - 24));
            }
        };
        list("parts, in container order:", &self.part_sets);
        list("XDAT kinds:", &self.xdat_sets);
        list("stubs that are not NOBC:", &self.stubs);
        list("SFI0 feature flags:", &self.features);
        list("PSV0:", &self.psv_shapes);
        list("PRIV, HASH and ILDN, by their first bytes:", &self.opaque);
        list(
            "compiler options (strings of XDAT kind 0x0a):",
            &self.options,
        );
        list("triples of the bitcode:", &self.triples);
        list("validator versions of the bitcode:", &self.validators);
        out.push(format!(
            "PSV0 bindings the machine code's used-resource table names too: {}, not: {}; programs with an entry name: {}",
            self.bindings.0, self.bindings.1, self.entries
        ));
        out.push(format!(
            "signature rows: {}, of 16 bits or with a minimum precision: {}",
            self.rows.0, self.rows.1
        ));
        if self.all.programs[0] == 0 {
            return out;
        }
        out.push(format!(
            "of the programs with bitcode, PC could take: {} as they are, {} after a rewrite, {} not",
            self.verdicts[0], self.verdicts[1], self.verdicts[2]
        ));
        out.extend(
            self.rewrites
                .iter()
                .map(|(rewrite, n)| format!("  {n:>7}  rewrite {rewrite}")),
        );
        out.extend(
            self.blockers
                .iter()
                .map(|(why, (programs, calls))| format!("  {programs:>7}  {why} ({calls} calls)")),
        );
        out
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use larp_shader::emit::container_digest;

    /// A container of `parts`, hashed as D3D12 expects.
    pub(crate) fn container(parts: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut out = b"DXBC".to_vec();
        out.extend([0; 16]);
        let header = 32 + 4 * parts.len();
        let total: usize = header + parts.iter().map(|(_, data)| 8 + data.len()).sum::<usize>();
        out.extend(
            [1u32, total as u32, parts.len() as u32]
                .iter()
                .flat_map(|w| w.to_le_bytes()),
        );
        let mut at = header;
        for (_, data) in parts {
            out.extend((at as u32).to_le_bytes());
            at += 8 + data.len();
        }
        for (fourcc, data) in parts {
            out.extend(*fourcc);
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(*data);
        }
        let digest = container_digest(&out);
        out[4..20].copy_from_slice(&digest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::container;
    use super::*;
    use crate::console::testing::{console, native_blob, pc, program_blob};
    use crate::module::testing::{Md, Shader};
    use crate::parts::testing as part;

    fn pc_shader() -> Shader {
        let mut s = Shader::new();
        s.call("dx.op.loadInput.f32", true, 4);
        s.call("dx.op.storeOutput.f32", false, 5);
        s.dx(
            "ps",
            (6, 6),
            Md::Null,
            &[Md::Int(0), Md::Int(dxil::FLAG_EARLY_DEPTH_STENCIL as i64)],
        );
        s
    }

    fn verdict_of(s: &Shader) -> Verdict {
        let (sig, psv) = (
            part::signature(&[]),
            part::psv(0, [0; 16], "main", &[], &[]),
        );
        let dxil = pc(0, &s.write());
        let bytes = container(&[
            (b"ISG1", &sig),
            (b"OSG1", &sig),
            (b"PSV0", &psv),
            (b"DXIL", &dxil),
        ]);
        report(&Container::parse(&bytes).unwrap()).verdict()
    }

    fn no(why: &str) -> Verdict {
        Verdict::No(vec![why.to_owned()])
    }

    #[test]
    fn pc_dxil_passes_as_it_is() {
        assert_eq!(verdict_of(&pc_shader()), Verdict::AsIs);
        let mut abbreviated = pc_shader();
        abbreviated.abbreviated = true;
        assert_eq!(verdict_of(&abbreviated), Verdict::AsIs);
    }

    /// The translator's own containers (its bitcode writer, its `PSV0` and
    /// signatures) read back as the PC DXIL they are.
    #[test]
    fn the_translators_containers_read_back() {
        let position = part::signature(&[("SV_Position", 1, 3, 0, 0xF, 0)]);
        let first = container(&[(b"OSG1", &position)]);

        let ps = larp_shader::emit::quad_mask_ps(&first).unwrap().dxil;
        let c = Container::parse(&ps).unwrap();
        let r = report(&c);
        assert!(r.program.as_ref().unwrap().standard);
        assert_eq!(
            (r.kept(), r.stage(), r.verdict()),
            (Kept::Bitcode, "pixel".into(), Verdict::AsIs)
        );
        let Some(Ok(a)) = &r.analysis else { panic!() };
        assert_eq!(a.facts.model, Some(("ps".into(), 6, 6)));
        assert_eq!(
            (a.facts.version, a.facts.validator),
            (Some((1, 6)), Some((1, 6)))
        );
        let [cbuffer] = &a.facts.resources[..] else {
            panic!()
        };
        assert_eq!(
            (cbuffer.class, cbuffer.space, cbuffer.lower, cbuffer.range),
            (Class::Cbuffer, 0, 0, 1)
        );
        assert_eq!(a.opcodes.get(&59), Some(&1));
        assert_eq!(a.opcodes.get(&82), Some(&1));
        let Some(Ok(psv)) = &r.psv else { panic!() };
        let [binding] = &psv.resources[..] else {
            panic!()
        };
        assert_eq!(
            (binding.class(), binding.space, binding.lower),
            (Some(Class::Cbuffer), 0, 0)
        );
        // a system value: `PSV0` names it by its kind (3, the position)
        assert_eq!((psv.elements[0].semantic, psv.elements[0].columns), (3, 4));

        let gs = larp_shader::emit::rect_list_gs(&first, None).unwrap();
        let c = Container::parse(&gs).unwrap();
        let r = report(&c);
        assert_eq!((r.stage(), r.verdict()), ("geometry".into(), Verdict::AsIs));
        let Some(Ok(a)) = &r.analysis else { panic!() };
        // three vertices of four columns in, six out, one cut
        assert_eq!(a.opcodes, [(4, 12), (5, 24), (97, 6), (98, 1)].into());
    }

    #[test]
    fn console_triple_metadata_and_flags_are_rewrites() {
        let mut s = pc_shader();
        s.triple = "dxil-ms-xb2";
        let options = s.node(&[Md::Str("__XBOX_STRIP_DXIL=1")]);
        s.name("xbox.compiler.options", &[options]);
        assert_eq!(
            verdict_of(&s),
            Verdict::Rewrite(["retarget-triple", "strip-named-metadata"].into())
        );

        let mut s = Shader::new();
        s.dx(
            "cs",
            (6, 0),
            Md::Null,
            &[Md::Int(0), Md::Int(1 << 50), Md::Int(40), Md::Null],
        );
        s.call("dx.op.rawBufferLoad.f32", true, 139);
        let wanted = [
            "clear-shader-flags",
            "raise-dxil-version",
            "strip-entry-tags",
        ];
        assert_eq!(verdict_of(&s), Verdict::Rewrite(wanted.into()));
    }

    #[test]
    fn console_functions_and_opcodes_block() {
        let mut s = pc_shader();
        s.call("xbox.MemTime", true, 140);
        s.call("xbox.MemTime", true, 140);
        assert_eq!(verdict_of(&s), no("calls @xbox.MemTime"));
        let a = analyse(&s.write()).unwrap();
        assert_eq!(a.foreign, [("xbox.MemTime".to_owned(), 2)].into());
        assert_eq!(a.opcodes, [(4, 1), (5, 1)].into());

        let mut s = pc_shader();
        s.call("dx.op.unary.f32", true, 400);
        assert_eq!(
            verdict_of(&s),
            no("opcode 400 through @dx.op.unary.f32 is no PC opcode")
        );
        let mut s = pc_shader();
        s.call("dx.op.unary.f32", true, 230);
        assert_eq!(
            verdict_of(&s),
            no("opcode 230 through @dx.op.unary.f32 is no PC opcode")
        );
        let mut s = pc_shader();
        s.call("dx.op.binary.f32", true, 13);
        assert_eq!(
            verdict_of(&s),
            no("opcode 13 through @dx.op.binary.f32 (on PC it is Sin, dx.op.unary)")
        );
        let mut s = pc_shader();
        s.call("dx.op.xbGlobalLoad.i32", true, 12);
        assert!(matches!(verdict_of(&s), Verdict::No(why) if why.len() == 2));
        let mut s = pc_shader();
        s.call("dx.op.loadInput.f32", true, 4);
        s.call_computed("dx.op.storeOutput.f32");
        assert_eq!(
            verdict_of(&s),
            no("calls @dx.op.storeOutput.f32 with an opcode that is no constant")
        );
    }

    #[test]
    fn what_is_kept_and_missing_parts() {
        let bitcode = pc_shader().write();
        let report_of = |parts: &[(&[u8; 4], &[u8])]| {
            let bytes = container(parts);
            let c = Container::parse(&bytes).unwrap();
            let r = report(&c);
            (r.kept(), r.stage(), r.verdict())
        };
        let kept = console(
            0,
            &[
                program_blob(0, &bitcode),
                (console::KIND_OPTIONS, b"xbop -O3".to_vec()),
            ],
        );
        let wanted = Verdict::Rewrite(["rebuild-psv0", "rebuild-signatures"].into());
        assert_eq!(
            report_of(&[(b"DXIL", &kept)]),
            (Kept::Bitcode, "pixel".into(), wanted)
        );
        let nobc = console(5, &[program_blob(5, b"NOBC")]);
        assert_eq!(
            report_of(&[(b"DXIL", &nobc)]),
            (Kept::Nobc, "compute".into(), no("no bitcode (NOBC)"))
        );
        let stub = console(13, &[program_blob(13, &[9; 12])]);
        assert_eq!(
            report_of(&[(b"DXIL", &stub)]),
            (
                Kept::OtherStub,
                "mesh".into(),
                no("no bitcode (other stub)")
            )
        );
        let psv = part::psv(1, [0; 16], "VS_Main", &[], &[]);
        assert_eq!(
            report_of(&[(b"PSV0", &psv)]),
            (Kept::Absent, "vertex".into(), no("no bitcode (absent)"))
        );
        let broken = console(0, &[program_blob(0, &bitcode[..bitcode.len() - 4])]);
        assert!(
            matches!(report_of(&[(b"DXIL", &broken)]).2, Verdict::No(why) if why[0].starts_with("bitcode not read"))
        );
    }

    #[test]
    fn the_summary_counts_by_stage() {
        let bitcode = pc_shader().write();
        let bindings = [[2, 0, 0, 0, 13, 0], [3, 0, 5, 5, 2, 0]];
        let psv = part::psv(5, [0; 16], "CS_Main", &bindings, &[]);
        let sfi = (1u64 << 14).to_le_bytes();
        // 8 KiB of machine code that uses a constant buffer at b0
        let native = native_blob(&[(2, 0)], &[0; 8192]);
        let options = (console::KIND_OPTIONS, b"xbop\0-O3 -Zi\0".to_vec());
        let nobc = console(5, &[program_blob(5, b"NOBC"), native, options]);
        let stripped = container(&[
            (b"SFI0", &sfi),
            (b"PSV0", &psv),
            (b"DXIL", &nobc),
            (b"PRIV", &[1, 2, 3, 4]),
        ]);
        let kept = container(&[(b"DXIL", &console(0, &[program_blob(0, &bitcode)]))]);
        let mut corpus = Corpus::default();
        for bytes in [&stripped, &stripped, &kept] {
            corpus.add(&report(&Container::parse(bytes).unwrap()));
        }
        let summary = corpus.summary();
        assert_eq!(
            summary[0],
            "original DXIL: bitcode 1 / NOBC 2 / other stub 0 / absent 0 (0.0% of 16 KiB of machine code with bitcode)"
        );
        assert!(summary[4].starts_with("  under 4 KiB   bitcode 1 / NOBC 0 /"));
        assert!(summary[5].starts_with("  4 to 16 KiB   bitcode 0 / NOBC 2 /"));
        assert!(summary[1].starts_with("  compute       bitcode 0 / NOBC 2 /"));
        assert!(summary[2].starts_with("  pixel         bitcode 1 / NOBC 0 /"));
        let has = |line: &str| summary.iter().any(|l| l == line);
        assert!(has("        2  SFI0;PSV0;DXIL;PRIV"));
        assert!(has("        2  0x07;0x0d;0x0a"));
        assert!(has("        1  0x07"));
        assert!(has("        2  wave operations"));
        assert!(has("        2  info 52 B, resource records 24 B"));
        assert!(has("        2  PRIV beginning 01020304"));
        assert!(has("        2  -O3 -Zi"));
        assert!(has("        1  dxil-ms-dx"));
        assert!(has(
            "PSV0 bindings the machine code's used-resource table names too: 2, not: 2; programs with an entry name: 2"
        ));
        assert!(has(
            "of the programs with bitcode, PC could take: 0 as they are, 1 after a rewrite, 0 not"
        ));
        assert!(has("        1  rewrite rebuild-psv0"));
    }

    #[test]
    fn a_stripped_program_says_what_survives() {
        let psv = part::psv(0, [1; 16], "PS_Lit", &[[3, 0, 2, 2, 2, 0]], &["TEXCOORD"]);
        let isg = part::signature(&[("TEXCOORD", 0, 6, 0, 3, 1)]);
        let nobc = console(
            0,
            &[
                program_blob(0, b"NOBC"),
                (console::KIND_OPTIONS, b"\0\0-O3 -Zi\0".to_vec()),
            ],
        );
        let bytes = container(&[
            (b"SFI0", &[16, 0, 0, 0, 0, 0, 0, 0]),
            (b"ISG1", &isg),
            (b"PSV0", &psv),
            (b"DXIL", &nobc),
        ]);
        let c = Container::parse(&bytes).unwrap();
        let r = report(&c);
        assert_eq!(
            r.line(),
            "pixel NOBC, machine code 0 B, PSV0 1 bindings, entry PS_Lit"
        );
        let detail = r.detail();
        let has = |line: &str| {
            assert!(
                detail.iter().any(|l| l == line),
                "{line} not in {detail:#?}"
            )
        };
        has("    options: [\"-O3 -Zi\"]");
        has("SFI0 0x10: minimum precision");
        has("PSV0: info 52 B, wave lanes 0..4294967295, writes depth true, runs per sample true");
        has("  entry \"PS_Lit\", thread group [0, 0, 0]");
        has("  t2..2 space 0 type 3, kind 2, flags 0x0");
        has(
            "  element TEXCOORD rows 1 from 0, columns 4 from 0, semantic 0, component 3, interpolation 2",
        );
        has("  TEXCOORD0 register 0 mask 0x3 system value 0 component 6 minimum precision 1");
        has("original DXIL: no: no bitcode (NOBC)");
    }
}
