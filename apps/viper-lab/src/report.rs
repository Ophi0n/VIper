//! `viper-lab report`: the console, DXIL and host statistics of each
//! program as one JSON file and one Markdown page, the programs ranked by
//! what optimising their translation could give, and a comparison with an
//! earlier report.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::cardtimes;
use crate::classify::CLASSES;
use crate::json::Json;

// How many waves a SIMD of an RDNA 2 card keeps resident, by the VGPRs
// their program is allocated. The three values are those of LLVM's AMDGPU
// backend for GFX10.3 (its VGPR total, allocation granule and wave limit per
// execution unit) and MUST BE CONFIRMED AGAINST AMD DOCUMENTATION: the audit
// in docs/viper reads 256 VGPRs as one wave a SIMD, this gives two.
/// The VGPRs of one SIMD, in registers of 32 lanes (a wave of 64 takes two
/// for each of its own).
const SIMD_VGPRS_WAVE32: u64 = 1024;
/// A wave of 32 lanes is allocated VGPRs in blocks of this many.
const VGPR_GRANULE_WAVE32: u64 = 16;
/// The waves one SIMD holds however few registers they take.
const MAX_WAVES_PER_SIMD: u64 = 16;

/// The waves of `wave` lanes (32 or 64) a SIMD holds when each is allocated
/// `vgprs` registers: the theoretical occupancy.
pub fn waves_per_simd(vgprs: u64, wave: u64) -> u64 {
    let width = if wave == 64 { 2 } else { 1 };
    let granule = VGPR_GRANULE_WAVE32 / width;
    let allocated = vgprs.max(1).next_multiple_of(granule);
    (SIMD_VGPRS_WAVE32 / width / allocated).clamp(1, MAX_WAVES_PER_SIMD)
}

/// What a program's console and host listings are compared by: a name and
/// the fields of a listing it sums.
const COMPARED: [(&str, &[&str]); 9] = [
    ("instructions", &["instructions"]),
    ("vector", &["classes/vector"]),
    ("scalar", &["classes/scalar"]),
    ("compare", &["classes/compare"]),
    ("select", &["classes/select"]),
    (
        "loads",
        &[
            "classes/scalar_load",
            "classes/buffer_load",
            "classes/image",
        ],
    ),
    ("lane_read", &["classes/lane_read"]),
    ("vgprs", &["vgprs"]),
    ("sgprs", &["sgprs"]),
];

/// The sum of the fields `paths` of `entry`; `None` where the first is not there.
fn sum(entry: &Json, paths: &[&str]) -> Option<f64> {
    entry.at(paths[0]).num()?;
    Some(paths.iter().filter_map(|p| entry.at(p).num()).sum())
}

fn ratio(host: Option<f64>, console: Option<f64>) -> Option<f64> {
    let (host, console) = (host?, console?);
    (console > 0.0).then(|| host / console)
}

/// The programs of one of the lab's files, those with an error left out.
fn programs(doc: &Json) -> BTreeMap<&str, &Json> {
    doc.get("programs").fields().collect()
}

fn measured<'a>(entry: Option<&&'a Json>) -> Option<&'a Json> {
    entry.copied().filter(|e| e.get("error").is_null())
}

/// Adds `entry` to `total`, number by number through its objects.
fn add(total: &mut Json, entry: &Json) {
    let Json::Obj(fields) = entry else {
        if let Some(n) = entry.num() {
            *total = Json::from(total.num().unwrap_or(0.0) as u64 + n as u64);
        }
        return;
    };
    if total.is_null() {
        *total = Json::Obj(BTreeMap::new());
    }
    let Json::Obj(sums) = total else { return };
    for (name, value) in fields {
        add(sums.entry(name.clone()).or_insert(Json::Null), value);
    }
}

/// The report: every program of `console`, `dxil` and `isa` (the lab's
/// files, `Null` for one that is not there) with its factors, and the
/// ranking. `times` are the card's milliseconds a frame by program.
pub fn build(
    console: &Json,
    dxil: &Json,
    isa: &Json,
    times: Option<&BTreeMap<String, f64>>,
) -> Json {
    let (consoles, dxils, hosts) = (programs(console), programs(dxil), programs(isa));
    let keys: BTreeSet<&str> = consoles
        .keys()
        .chain(dxils.keys())
        .chain(hosts.keys())
        .copied()
        .collect();
    let mut out = BTreeMap::new();
    let mut ranking: Vec<(bool, f64, &str)> = Vec::new();
    let mut totals: BTreeMap<String, [f64; 2]> = BTreeMap::new();
    let mut dxil_totals = [0.0; 3];
    let mut divergence = Json::Null;
    let mut escaping = 0u64;
    let mut calls: BTreeMap<&str, u64> = BTreeMap::new();
    let mut counted = [0u64; 5];
    // By partition verdict and first reason: programs, the card's milliseconds, regions,
    // those a wave may take, scalars read outside their mask.
    let mut partition: BTreeMap<(&str, &str), [f64; 5]> = BTreeMap::new();
    for &key in &keys {
        let found = dxils.get(key).map_or(&Json::Null, |d| d.get("partition"));
        if let Some(verdict) = found.get("verdict").str() {
            let row = partition.entry((verdict, found.get("why").str().unwrap_or(""))).or_default();
            let n = |name: &str| found.get(name).num().unwrap_or(0.0);
            let ms = times.and_then(|t| t.get(key)).copied().unwrap_or(0.0);
            let more = [1.0, ms, n("regions"), n("regions_wide"), n("wave_scalars")];
            row.iter_mut().zip(more).for_each(|(sum, x)| *sum += x);
        }
        let mut program = BTreeMap::new();
        for (name, entry) in [
            ("console", consoles.get(key)),
            ("dxil", dxils.get(key)),
            ("host", hosts.get(key)),
        ] {
            if let Some(entry) = entry {
                program.insert(name.to_owned(), (*entry).clone());
            }
        }
        let (c, d, h) = (
            measured(consoles.get(key)),
            measured(dxils.get(key)),
            measured(hosts.get(key)),
        );
        counted[0] += u64::from(c.is_some());
        counted[1] += u64::from(d.is_some());
        counted[2] += u64::from(dxils.contains_key(key) && d.is_none());
        counted[3] += u64::from(h.is_some());
        let console_instructions = c.and_then(|c| c.get("instructions").num());
        if let (Some(c), Some(h)) = (c, h) {
            counted[4] += 1;
            let factor = |paths: &[&str]| Json::from(ratio(sum(h, paths), sum(c, paths)));
            program.insert(
                "factors".to_owned(),
                Json::obj(COMPARED.map(|(name, paths)| (name, factor(paths)))),
            );
            let classes = CLASSES
                .iter()
                .map(|class| (*class, format!("classes/{class}")));
            let rows = [
                ("instructions", "instructions".to_owned()),
                ("vgprs", "vgprs".to_owned()),
                ("sgprs", "sgprs".to_owned()),
            ];
            for (name, path) in rows.into_iter().chain(classes) {
                let total = totals.entry(name.to_owned()).or_default();
                total[0] += c.at(&path).num().unwrap_or(0.0);
                total[1] += h.at(&path).num().unwrap_or(0.0);
            }
        }
        for (callee, n) in d.iter().flat_map(|d| d.get("calls").fields()) {
            *calls.entry(callee).or_default() += n.num().unwrap_or(0.0) as u64;
        }
        if let Some(d) = d {
            add(&mut divergence, d.get("divergence"));
            escaping += u64::from(d.get("scalar_escapes").num() > Some(0.0));
        }
        if let (Some(d), Some(n)) = (d, console_instructions) {
            dxil_totals[0] += n;
            dxil_totals[1] += d.get("instructions").num().unwrap_or(0.0);
            dxil_totals[2] += d.get("dxil_bytes").num().unwrap_or(0.0);
            program.insert(
                "dxil_per_console".to_owned(),
                Json::from(ratio(d.get("instructions").num(), Some(n))),
            );
        }
        let waves = |entry: Option<&Json>, wave: Option<f64>| {
            let vgprs = entry?.get("vgprs").num()?;
            Some(waves_per_simd(vgprs as u64, wave? as u64))
        };
        let console_wave = c.and_then(|c| c.get("wave").num());
        let host_wave = h.and_then(|h| h.get("wave").num());
        let occupancy = [
            ("console", waves(c, console_wave)),
            ("host", waves(h, host_wave)),
        ];
        program.insert(
            "waves_per_simd".to_owned(),
            Json::obj(occupancy.map(|(k, n)| (k, Json::from(n)))),
        );
        let ms = times.and_then(|t| t.get(key)).copied();
        if let Some(ms) = ms {
            program.insert("gpu_ms".to_owned(), Json::from(ms));
        }
        // By the host's listing where there is one, else by the DXIL's
        // instructions, which are no machine instructions: a stand-in.
        let basis = [("isa", h), ("dxil", d)]
            .into_iter()
            .find_map(|(basis, entry)| {
                let instructions = entry?.get("instructions").num()?;
                Some((
                    basis,
                    instructions,
                    ratio(Some(instructions), console_instructions)?,
                ))
            });
        if let Some((basis, instructions, factor)) = basis {
            let value = ms.unwrap_or(instructions) * (factor - 1.0);
            ranking.push((ms.is_some(), value, key));
            let potential = Json::obj([
                ("value", Json::from(value)),
                ("weight", Json::from(ms.unwrap_or(instructions))),
                (
                    "unit",
                    Json::from(if ms.is_some() { "ms" } else { "instructions" }),
                ),
                ("factor", Json::from(factor)),
                ("basis", Json::from(basis)),
            ]);
            program.insert("potential".to_owned(), potential);
        }
        out.insert(key.to_owned(), Json::Obj(program));
    }
    ranking.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(b.2)));
    let row = |[console, host]: [f64; 2]| {
        let factor = Json::from(ratio(Some(host), Some(console)));
        Json::obj([
            ("console", Json::from(console as u64)),
            ("host", Json::from(host as u64)),
            ("factor", factor),
        ])
    };
    let [console_instructions, dxil_instructions, dxil_bytes] = dxil_totals;
    let totals = Json::obj([
        ("programs", Json::from(keys.len() as u64)),
        ("console", Json::from(counted[0])),
        ("translated", Json::from(counted[1])),
        ("not_translated", Json::from(counted[2])),
        ("host", Json::from(counted[3])),
        ("console_and_host", Json::from(counted[4])),
        (
            "partition",
            Json::Arr(
                partition
                    .into_iter()
                    .map(|((verdict, why), [programs, ms, regions, wide, scalars])| {
                        Json::obj([
                            ("verdict", Json::from(verdict)),
                            ("why", Json::from(why)),
                            ("programs", Json::from(programs as u64)),
                            ("gpu_ms", Json::from(ms)),
                            ("regions", Json::from(regions as u64)),
                            ("regions_wide", Json::from(wide as u64)),
                            ("wave_scalars", Json::from(scalars as u64)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "rows",
            Json::obj(totals.into_iter().map(|(name, sums)| (name, row(sums)))),
        ),
        (
            "dxil",
            Json::obj([
                (
                    "console_instructions",
                    Json::from(console_instructions as u64),
                ),
                ("instructions", Json::from(dxil_instructions as u64)),
                ("bytes", Json::from(dxil_bytes as u64)),
                (
                    "per_console",
                    Json::from(ratio(Some(dxil_instructions), Some(console_instructions))),
                ),
                (
                    "calls",
                    Json::obj(calls.into_iter().map(|(callee, n)| (callee, Json::from(n)))),
                ),
                ("divergence", divergence),
                // (programs with a scalar read outside the lanes that wrote it: finding W1)
                ("scalar_escapes", Json::from(escaping)),
            ]),
        ),
    ]);
    Json::obj([
        ("kind", Json::from("report")),
        ("strategy", dxil.get("strategy").clone()),
        ("translator", dxil.get("translator").clone()),
        ("host", dxil.get("host").clone()),
        ("switches", dxil.get("switches").clone()),
        ("compiler", isa.get("compiler").clone()),
        ("totals", totals),
        (
            "ranking",
            Json::Arr(
                ranking
                    .into_iter()
                    .map(|(_, _, key)| Json::from(key))
                    .collect(),
            ),
        ),
        ("programs", Json::Obj(out)),
    ])
}

/// How much worse a program may get before it is a regression (and how
/// much better before it is an improvement).
#[derive(Debug, Clone, Copy)]
pub struct Thresholds {
    /// Instructions, in percent.
    pub instructions_pct: f64,
    /// VGPRs, in registers; also the DXIL's values alive at once, and
    /// those of them the divergence model predicts in vector registers.
    pub vgprs: f64,
    /// The DXIL container's bytes, in percent.
    pub dxil_pct: f64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Comparison {
    pub regressions: Vec<String>,
    pub improvements: Vec<String>,
    pub unchanged: usize,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

fn translated(program: &Json) -> Option<bool> {
    let dxil = program.get("dxil");
    (!dxil.is_null()).then(|| dxil.get("error").is_null())
}

/// `current` against `baseline`, two reports. Instructions and VGPRs are
/// the host's where both reports have a host listing of the program, else
/// the DXIL's instructions and its estimate of values alive at once. The
/// values alive that the divergence model predicts in vector registers are
/// compared besides, where both reports have them.
pub fn compare(baseline: &Json, current: &Json, limits: &Thresholds) -> Comparison {
    let (before, after) = (programs(baseline), programs(current));
    let removed = before
        .keys()
        .filter(|k| !after.contains_key(*k))
        .map(|k| (*k).to_owned())
        .collect();
    let mut out = Comparison {
        removed,
        ..Comparison::default()
    };
    for (key, now) in &after {
        let Some(was) = before.get(key) else {
            out.added.push((*key).to_owned());
            continue;
        };
        let (mut worse, mut better) = (Vec::new(), Vec::new());
        match (translated(was), translated(now)) {
            (Some(true), Some(false)) => {
                worse.push(format!(
                    "{key}: no longer translates ({})",
                    now.at("dxil/error").str().unwrap_or("?")
                ));
            }
            (Some(false), Some(true)) => better.push(format!("{key}: now translates")),
            _ => {}
        }
        // Each by the first of its fields both reports have.
        let metrics: [(&[(&str, &str)], f64, bool); 4] = [
            (
                &[
                    ("host/instructions", "host instructions"),
                    ("dxil/instructions", "DXIL instructions"),
                ],
                limits.instructions_pct,
                true,
            ),
            (
                &[
                    ("host/vgprs", "host VGPRs"),
                    ("dxil/max_live/total", "DXIL values alive"),
                ],
                limits.vgprs,
                false,
            ),
            (
                &[(
                    "dxil/max_live/vector",
                    "DXIL values alive in vector registers (predicted)",
                )],
                limits.vgprs,
                false,
            ),
            (&[("dxil/dxil_bytes", "DXIL bytes")], limits.dxil_pct, true),
        ];
        for (fields, limit, percent) in metrics {
            let both = fields
                .iter()
                .find_map(|(p, name)| Some((*name, was.at(p).num()?, now.at(p).num()?)));
            let Some((name, a, b)) = both else { continue };
            let change = if percent && a > 0.0 {
                (b - a) / a * 100.0
            } else {
                b - a
            };
            if change.abs() <= limit {
                continue;
            }
            let unit = if percent { "%" } else { "" };
            let line = format!("{key}: {name} {a} -> {b} ({change:+.1}{unit})");
            if change > 0.0 {
                worse.push(line)
            } else {
                better.push(line)
            }
        }
        if worse.is_empty() && better.is_empty() {
            out.unchanged += 1;
        }
        out.regressions.extend(worse);
        out.improvements.extend(better);
    }
    out
}

pub fn cell(value: &Json) -> String {
    match value {
        Json::Null => "-".to_owned(),
        Json::Int(n) => n.to_string(),
        Json::Num(n) if n.fract() == 0.0 && n.abs() >= 1000.0 => format!("{n:.0}"),
        Json::Num(n) => format!("{n:.2}"),
        Json::Str(s) => s.clone(),
        other => other.write().trim().to_owned(),
    }
}

/// How many of the DXIL's callees the page lists.
const CALLS_LISTED: usize = 20;

/// The DXIL opcodes of `dx.op.binary` (the clamps the translator puts
/// around accesses are `UMin`), as a callee ends with them.
const BINARY_OPCODES: [(&str, &str); 6] = [
    ("#35", "FMax"),
    ("#36", "FMin"),
    ("#37", "IMax"),
    ("#38", "IMin"),
    ("#39", "UMax"),
    ("#40", "UMin"),
];

/// The report as a page: the totals, the `top` first programs of the
/// ranking, the programs that do not translate, and the comparison.
pub fn markdown(report: &Json, top: usize, comparison: Option<&Comparison>) -> String {
    let mut md = String::new();
    let totals = report.get("totals");
    let total = |name: &str| cell(totals.get(name));
    writeln!(md, "# viper-lab report\n").unwrap();
    writeln!(
        md,
        "Strategy `{}`. {} programs: {} with console statistics, {} translated, {} not translated, {} with a host \
         listing.\n",
        cell(report.get("strategy")),
        total("programs"),
        total("console"),
        total("translated"),
        total("not_translated"),
        total("host"),
    )
    .unwrap();
    writeln!(
        md,
        "Host model: `{}`. Switches set: `{}`.\n",
        cell(report.get("host")),
        cell(report.get("switches"))
    )
    .unwrap();
    let compiler = report.get("compiler");
    if let Json::Arr(more) = compiler.get("rga_args") {
        writeln!(
            md,
            "Host compiler (`backend rga`): mode `{}`, amdxc64.dll BLAKE3 `{}`, {} more RGA arguments.\n",
            cell(compiler.get("mode")),
            cell(compiler.get("amdxc_blake3")),
            more.len(),
        )
        .unwrap();
    }
    writeln!(md, "## Totals\n").unwrap();
    let rows = totals.get("rows");
    if rows.fields().next().is_none() {
        writeln!(
            md,
            "No program has both console statistics and a host listing (`viper-lab backend rga`)."
        )
        .unwrap();
    } else {
        writeln!(
            md,
            "Console against host machine code, over the {} programs with both.\n",
            total("console_and_host")
        )
        .unwrap();
        writeln!(md, "| | console | host | factor |\n|---|---:|---:|---:|").unwrap();
    }
    for name in ["instructions", "vgprs", "sgprs"].iter().chain(&CLASSES) {
        let row = rows.get(name);
        if !row.is_null() {
            writeln!(
                md,
                "| {name} | {} | {} | {} |",
                cell(row.get("console")),
                cell(row.get("host")),
                cell(row.get("factor"))
            )
            .unwrap();
        }
    }
    let dxil = totals.get("dxil");
    writeln!(
        md,
        "\nDXIL of the translated programs: {} instructions for {} console instructions ({} each), {} bytes.\n",
        cell(dxil.get("instructions")),
        cell(dxil.get("console_instructions")),
        cell(dxil.get("per_console")),
        cell(dxil.get("bytes")),
    )
    .unwrap();
    let mut calls: Vec<(&str, f64)> = dxil
        .get("calls")
        .fields()
        .filter_map(|(c, n)| Some((c, n.num()?)))
        .collect();
    calls.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    if !calls.is_empty() {
        writeln!(
            md,
            "Its calls, the {CALLS_LISTED} most made (callee and DXIL opcode):\n"
        )
        .unwrap();
        writeln!(md, "| call | count |\n|---|---:|").unwrap();
    }
    for (callee, n) in calls.into_iter().take(CALLS_LISTED) {
        let known = BINARY_OPCODES
            .iter()
            .find(|(opcode, _)| callee.ends_with(opcode));
        let name = known.map_or(String::new(), |(_, name)| format!(" ({name})"));
        writeln!(md, "| `{callee}`{name} | {n} |").unwrap();
    }
    writeln!(md).unwrap();
    let found = dxil.get("divergence");
    if !found.is_null() {
        let n = |path: &str| found.at(path).num().unwrap_or(0.0);
        let of =
            |kind: &str| ["int", "float", "bool", "other"].map(|ty| n(&format!("{kind}/{ty}")));
        let (uniform, divergent) = (of("uniform"), of("divergent"));
        writeln!(
            md,
            "Divergence model of the DXIL (predicted, not measured: `README.md`): {} values uniform, {} divergent ({} \
             integers, {} floats, {} lane conditions, {} others). Conditional branches: {} uniform, {} divergent. \
             Phis: {} uniform, {} divergent by data, {} by sync dependence, {} by temporal divergence. `dx.op` \
             loads: {} at a uniform address, {} at a divergent one.\n",
            uniform.iter().sum::<f64>(),
            divergent.iter().sum::<f64>(),
            divergent[0],
            divergent[1],
            divergent[2],
            divergent[3],
            n("branches/uniform"),
            n("branches/divergent"),
            n("phis/uniform"),
            n("phis/data"),
            n("phis/sync"),
            n("phis/temporal"),
            n("loads/uniform"),
            n("loads/divergent"),
        )
        .unwrap();
    }
    if let Json::Arr(rows) = totals.get("partition")
        && !rows.is_empty()
    {
        writeln!(
            md,
            "## Partition invariance\n\nWhether what a program stores depends on how its invocations are grouped \
             into waves (`docs/viper/13-flot-par-wave.md`): proven invariant, a dependence on the wave's lanes \
             reaches a store (needs console waves), or not proven, each by its first reason. Regions are those of \
             branches on a lane mask; wide, those the whole wave may take (`LARP_WAVE_FLOW=proven`); wave scalars, \
             the scalars written under a lane mask and read outside it. GPU ms are the card's where a `play.log` \
             gave them.\n\n| verdict | first reason | programs | GPU ms | regions | wide | wave scalars |\n\
             |---|---|---:|---:|---:|---:|---:|"
        )
        .unwrap();
        for row in rows {
            let of = |name: &str| cell(row.get(name));
            writeln!(
                md,
                "| {} | {} | {} | {} | {} | {} | {} |",
                of("verdict"),
                of("why"),
                of("programs"),
                of("gpu_ms"),
                of("regions"),
                of("regions_wide"),
                of("wave_scalars")
            )
            .unwrap();
        }
        writeln!(md).unwrap();
    }
    writeln!(md, "## Ranking by optimisation potential\n").unwrap();
    writeln!(
        md,
        "Potential = weight x (factor - 1). The weight is the card's milliseconds a frame where a `play.log` gave \
         them (unit ms), else the instruction count. The factor is host over console instructions (basis isa), or \
         DXIL over console instructions where there is no host listing (basis dxil: a stand-in, DXIL instructions \
         are not machine instructions). Waves a SIMD are theoretical, from constants to confirm (`report.rs`). \
         The last three columns are the divergence model's: the DXIL values alive at once it predicts in scalar and \
         in vector registers, and the phis of uniform values it finds divergent (by sync dependence or temporal \
         divergence).\n"
    )
    .unwrap();
    writeln!(
        md,
        "| # | program | potential | unit | basis | factor | console instr | host instr | DXIL instr | VGPR | SGPR | \
         waves/SIMD | lane reads | max live | live scalar | live vector | parked joins \
         |\n|---:|---|---:|---|---|---:|---:|---:|---:|---|---|---|---|---:|---:|---:|---:|"
    )
    .unwrap();
    let pair = |p: &Json, path: &str| {
        format!(
            "{} -> {}",
            cell(p.at(&format!("console/{path}"))),
            cell(p.at(&format!("host/{path}")))
        )
    };
    let Json::Arr(ranking) = report.get("ranking") else {
        return md;
    };
    for (n, key) in ranking.iter().take(top).enumerate() {
        let key = key.str().unwrap_or_default();
        let p = report.get("programs").get(key);
        writeln!(
            md,
            "| {} | `{key}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} -> {} | {} | {} | {} | {} | {} |",
            n + 1,
            cell(p.at("potential/value")),
            cell(p.at("potential/unit")),
            cell(p.at("potential/basis")),
            cell(p.at("potential/factor")),
            cell(p.at("console/instructions")),
            cell(p.at("host/instructions")),
            cell(p.at("dxil/instructions")),
            pair(p, "vgprs"),
            pair(p, "sgprs"),
            cell(p.at("waves_per_simd/console")),
            cell(p.at("waves_per_simd/host")),
            pair(p, "classes/lane_read"),
            cell(p.at("dxil/max_live/total")),
            cell(p.at("dxil/max_live/scalar")),
            cell(p.at("dxil/max_live/vector")),
            cell(&Json::from(
                sum(p, &["dxil/divergence/phis/sync", "dxil/divergence/phis/temporal"])
                    .map(|n| n as u64)
            )),
        )
        .unwrap();
    }
    if ranking.len() > top {
        writeln!(md, "\n{} more in `report.json`.", ranking.len() - top).unwrap();
    }
    let failed: Vec<_> = report
        .get("programs")
        .fields()
        .filter(|(_, p)| translated(p) == Some(false))
        .collect();
    if !failed.is_empty() {
        writeln!(md, "\n## Not translated\n").unwrap();
        for (key, p) in failed {
            writeln!(md, "- `{key}`: {}", cell(p.at("dxil/error"))).unwrap();
        }
    }
    let Some(c) = comparison else { return md };
    writeln!(md, "\n## Against the baseline\n").unwrap();
    writeln!(
        md,
        "{} regressions, {} improvements, {} programs unchanged, {} new, {} gone.",
        c.regressions.len(),
        c.improvements.len(),
        c.unchanged,
        c.added.len(),
        c.removed.len()
    )
    .unwrap();
    for (title, lines) in [
        ("Regressions", &c.regressions),
        ("Improvements", &c.improvements),
        ("New", &c.added),
        ("Gone", &c.removed),
    ] {
        if lines.is_empty() {
            continue;
        }
        writeln!(md, "\n### {title}\n").unwrap();
        for line in lines {
            writeln!(md, "- {line}").unwrap();
        }
    }
    md
}

pub fn read(path: &Path) -> Result<Json> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Json::parse(&text).with_context(|| format!("in {}", path.display()))
}

/// `viper-lab report`: reads `console.json`, `dxil.json` and `isa.json`
/// from the folders `dirs` (each at most once), writes `report.json` and
/// `report.md` in `out` (the first folder unless given). Whether the
/// comparison with `baseline` found a regression.
pub fn run(
    dirs: &[PathBuf],
    out: Option<&Path>,
    baseline: Option<&Path>,
    card_times: Option<&Path>,
    top: usize,
    limits: &Thresholds,
) -> Result<bool> {
    let mut docs = [Json::Null, Json::Null, Json::Null];
    for dir in dirs {
        for (doc, name) in docs
            .iter_mut()
            .zip(["console.json", "dxil.json", "isa.json"])
        {
            let path = dir.join(name);
            if !path.is_file() {
                continue;
            }
            if !doc.is_null() {
                bail!("{name} is in two of the folders given: a report is of one run");
            }
            *doc = read(&path)?;
        }
    }
    if docs.iter().all(Json::is_null) {
        bail!("no console.json, dxil.json or isa.json in the folders given");
    }
    let times = match card_times {
        Some(log) => {
            let text = std::fs::read(log).with_context(|| format!("reading {}", log.display()))?;
            let times = cardtimes::parse(&String::from_utf8_lossy(&text));
            anyhow::ensure!(
                !times.is_empty(),
                "{}: no LARP_CARD_TIMES line names a program",
                log.display()
            );
            Some(times)
        }
        None => None,
    };
    let [console, dxil, isa] = &docs;
    let report = build(console, dxil, isa, times.as_ref());
    let comparison = match baseline {
        Some(path) => Some(compare(&read(path)?, &report, limits)),
        None => None,
    };
    let out = out.unwrap_or(&dirs[0]);
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("report.json"), report.write())?;
    std::fs::write(
        out.join("report.md"),
        markdown(&report, top, comparison.as_ref()),
    )?;
    println!(
        "wrote {} and {}",
        out.join("report.json").display(),
        out.join("report.md").display()
    );
    let Some(c) = comparison else {
        return Ok(false);
    };
    println!(
        "against the baseline: {} regressions, {} improvements, {} unchanged, {} new, {} gone",
        c.regressions.len(),
        c.improvements.len(),
        c.unchanged,
        c.added.len(),
        c.removed.len()
    );
    for line in &c.regressions {
        println!("regression   {line}");
    }
    for line in &c.improvements {
        println!("improvement  {line}");
    }
    Ok(!c.regressions.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(instructions: u64, vector: u64, lane_reads: u64, vgprs: u64, sgprs: u64) -> Json {
        let classes = CLASSES.iter().map(|&c| {
            let n = match c {
                "vector" => vector,
                "scalar" => instructions - vector,
                "lane_read" => lane_reads,
                _ => 0,
            };
            (c, Json::from(n))
        });
        Json::obj([
            ("instructions", Json::from(instructions)),
            ("classes", Json::obj(classes)),
            ("vgprs", Json::from(vgprs)),
            ("sgprs", Json::from(sgprs)),
            ("wave", Json::from(64u64)),
        ])
    }

    fn dxil(instructions: u64, bytes: u64, live: u64) -> Json {
        Json::obj([
            ("instructions", Json::from(instructions)),
            ("dxil_bytes", Json::from(bytes)),
            ("max_live", Json::obj([("total", Json::from(live))])),
        ])
    }

    fn file(kind: &str, programs: Vec<(&str, Json)>) -> Json {
        Json::obj([
            ("kind", Json::from(kind)),
            ("strategy", Json::from("base")),
            ("programs", Json::obj(programs)),
        ])
    }

    const A: &str = "aaaaaaaaaaaaaaaa.compute";
    const B: &str = "bbbbbbbbbbbbbbbb.pixel";
    const C: &str = "cccccccccccccccc.compute";

    fn inputs() -> [Json; 3] {
        let failed = Json::obj([("error", Json::from("emit: something is not supported"))]);
        [
            file(
                "console",
                vec![
                    (A, listing(1000, 500, 10, 64, 40)),
                    (B, listing(200, 150, 0, 20, 16)),
                    (C, listing(50, 10, 0, 8, 8)),
                ],
            ),
            file(
                "dxil",
                vec![
                    (A, dxil(5000, 40_000, 300)),
                    (B, dxil(400, 6000, 40)),
                    (C, failed),
                ],
            ),
            file("isa", vec![(A, listing(2700, 1800, 156, 256, 104))]),
        ]
    }

    #[test]
    fn occupancy_follows_the_registers() {
        assert_eq!(waves_per_simd(64, 64), 8);
        assert_eq!(waves_per_simd(65, 64), 7);
        assert_eq!(waves_per_simd(256, 64), 2);
        assert_eq!(waves_per_simd(8, 64), 16);
        assert_eq!(waves_per_simd(0, 32), 16);
        assert_eq!(waves_per_simd(64, 32), 16);
        assert_eq!(waves_per_simd(256, 32), 4);
    }

    #[test]
    fn programs_are_merged_with_their_factors() {
        let [console, dxil, isa] = inputs();
        let report = build(&console, &dxil, &isa, None);
        let a = report.get("programs").get(A);
        assert_eq!(a.at("factors/instructions").num(), Some(2.7));
        assert_eq!(a.at("factors/vector").num(), Some(3.6));
        assert_eq!(a.at("factors/lane_read").num(), Some(15.6));
        assert_eq!(a.at("factors/vgprs").num(), Some(4.0));
        assert!(a.at("factors/loads").is_null());
        assert_eq!(a.at("waves_per_simd/console").num(), Some(8.0));
        assert_eq!(a.at("waves_per_simd/host").num(), Some(2.0));
        assert_eq!(a.at("potential/basis").str(), Some("isa"));
        assert_eq!(a.at("potential/value").num(), Some(2700.0 * (2.7 - 1.0)));
        let b = report.get("programs").get(B);
        assert!(b.get("factors").is_null());
        assert_eq!(b.at("potential/basis").str(), Some("dxil"));
        assert_eq!(b.at("potential/value").num(), Some(400.0));
        assert!(report.get("programs").get(C).get("potential").is_null());
        let totals = report.get("totals");
        assert_eq!(totals.get("programs").num(), Some(3.0));
        assert_eq!(totals.get("not_translated").num(), Some(1.0));
        assert_eq!(totals.at("rows/instructions/factor").num(), Some(2.7));
        assert_eq!(totals.at("dxil/console_instructions").num(), Some(1200.0));
        let ranking: Vec<_> = match report.get("ranking") {
            Json::Arr(keys) => keys.iter().filter_map(Json::str).collect(),
            _ => panic!("no ranking"),
        };
        assert_eq!(ranking, [A, B]);
    }

    #[test]
    fn the_cards_time_weighs_the_ranking_where_it_is_known() {
        let [console, dxil, isa] = inputs();
        let times = BTreeMap::from([(B.to_owned(), 4.0)]);
        let report = build(&console, &dxil, &isa, Some(&times));
        let b = report.get("programs").get(B);
        assert_eq!(b.get("gpu_ms").num(), Some(4.0));
        assert_eq!(b.at("potential/unit").str(), Some("ms"));
        assert_eq!(b.at("potential/value").num(), Some(4.0));
        assert_eq!(
            report.get("ranking"),
            &Json::Arr(vec![Json::from(B), Json::from(A)])
        );
    }

    #[test]
    fn the_same_input_gives_the_same_bytes() {
        let [console, dxil, isa] = inputs();
        let times = BTreeMap::from([(A.to_owned(), 13.7)]);
        let first = build(&console, &dxil, &isa, Some(&times));
        // Read back from text and built again, as from the files of a second run.
        let again = |doc: &Json| Json::parse(&doc.write()).unwrap();
        let second = build(&again(&console), &again(&dxil), &again(&isa), Some(&times));
        assert_eq!(first.write(), second.write());
        assert_eq!(markdown(&first, 50, None), markdown(&second, 50, None));
        assert_eq!(Json::parse(&first.write()).unwrap().write(), first.write());
        assert!(markdown(&first, 50, None).contains("| 1 | `aaaaaaaaaaaaaaaa.compute` |"));
    }

    #[test]
    fn the_host_listings_compiler_is_carried_over() {
        let [console, dxil, mut isa] = inputs();
        let plain = build(&console, &dxil, &isa, None);
        assert!(plain.get("compiler").is_null());
        assert!(!markdown(&plain, 50, None).contains("Host compiler"));
        let compiler = Json::obj([
            ("mode", Json::from("amdxc")),
            ("amdxc_blake3", Json::from("0123456789abcdef")),
            ("rga_args", Json::Arr(vec![Json::from("--debug-layer")])),
        ]);
        if let Json::Obj(fields) = &mut isa {
            fields.insert("compiler".to_owned(), compiler.clone());
        }
        let report = build(&console, &dxil, &isa, None);
        assert_eq!(report.get("compiler"), &compiler);
        assert!(markdown(&report, 50, None).contains(
            "mode `amdxc`, amdxc64.dll BLAKE3 `0123456789abcdef`, 1 more RGA arguments."
        ));
    }

    const LIMITS: Thresholds = Thresholds {
        instructions_pct: 1.0,
        vgprs: 8.0,
        dxil_pct: 2.0,
    };

    fn report_with(a_host: Json, b_dxil: Json, c_dxil: Json) -> Json {
        let [console, _, _] = inputs();
        let dxil = file(
            "dxil",
            vec![(A, dxil(5000, 40_000, 300)), (B, b_dxil), (C, c_dxil)],
        );
        build(&console, &dxil, &file("isa", vec![(A, a_host)]), None)
    }

    fn base() -> Json {
        report_with(
            listing(2700, 1800, 156, 256, 104),
            dxil(400, 6000, 40),
            dxil(90, 2000, 12),
        )
    }

    #[test]
    fn a_report_against_itself_is_unchanged() {
        let c = compare(&base(), &base(), &LIMITS);
        assert_eq!(
            c,
            Comparison {
                unchanged: 3,
                ..Comparison::default()
            }
        );
    }

    #[test]
    fn changes_within_the_limits_are_unchanged() {
        let now = report_with(
            listing(2720, 1800, 156, 248, 104),
            dxil(404, 6100, 44),
            dxil(90, 2000, 12),
        );
        assert_eq!(compare(&base(), &now, &LIMITS).unchanged, 3);
    }

    #[test]
    fn regressions_and_improvements_are_told_apart() {
        let failed = Json::obj([("error", Json::from("emit: a thing is not supported"))]);
        let now = report_with(
            listing(2400, 1500, 156, 144, 104),
            dxil(440, 6000, 60),
            failed,
        );
        let c = compare(&base(), &now, &LIMITS);
        assert_eq!(
            c.improvements,
            [
                "aaaaaaaaaaaaaaaa.compute: host instructions 2700 -> 2400 (-11.1%)",
                "aaaaaaaaaaaaaaaa.compute: host VGPRs 256 -> 144 (-112.0)",
            ]
        );
        assert_eq!(
            c.regressions,
            [
                "bbbbbbbbbbbbbbbb.pixel: DXIL instructions 400 -> 440 (+10.0%)",
                "bbbbbbbbbbbbbbbb.pixel: DXIL values alive 40 -> 60 (+20.0)",
                "cccccccccccccccc.compute: no longer translates (emit: a thing is not supported)",
            ]
        );
        assert_eq!(c.unchanged, 0);
        let back = compare(&now, &base(), &LIMITS);
        assert_eq!(back.regressions.len(), 2);
        assert!(
            back.improvements
                .contains(&"cccccccccccccccc.compute: now translates".to_owned())
        );
    }

    #[test]
    fn values_predicted_vector_are_compared_besides() {
        let with = |vector: u64| {
            let live = Json::obj([("total", Json::from(40u64)), ("vector", Json::from(vector))]);
            let mut b = dxil(400, 6000, 40);
            if let Json::Obj(fields) = &mut b {
                fields.insert("max_live".to_owned(), live);
            }
            report_with(listing(2700, 1800, 156, 256, 104), b, dxil(90, 2000, 12))
        };
        assert_eq!(compare(&with(10), &with(18), &LIMITS).unchanged, 3);
        assert_eq!(
            compare(&with(10), &with(19), &LIMITS).regressions,
            [
                "bbbbbbbbbbbbbbbb.pixel: DXIL values alive in vector registers (predicted) 10 -> 19 (+9.0)"
            ]
        );
        // A baseline made before the model had the column: not compared.
        assert_eq!(compare(&base(), &with(19), &LIMITS).unchanged, 3);
    }

    #[test]
    fn programs_that_come_and_go_are_listed() {
        let [console, dxil, isa] = inputs();
        let all = build(&console, &dxil, &isa, None);
        let fewer = build(
            &file("console", vec![(A, listing(1000, 500, 10, 64, 40))]),
            &Json::Null,
            &isa,
            None,
        );
        let c = compare(&all, &fewer, &LIMITS);
        assert_eq!(c.removed, [B, C]);
        assert_eq!(compare(&fewer, &all, &LIMITS).added, [B, C]);
        let page = markdown(&fewer, 50, Some(&c));
        assert!(page.contains("### Gone\n\n- bbbbbbbbbbbbbbbb.pixel"));
    }
}
