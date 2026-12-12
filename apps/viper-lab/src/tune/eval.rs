//! A point evaluated for a program, by fidelity. L0: the translation in this process
//! under the point's options, a refusal or a panic recorded as infeasible. L1: the same
//! with the statistics of its DXIL (`emit::stats`, as `viper-lab translate` records
//! them). L2: the host ISA of each distinct DXIL through Radeon GPU Analyzer
//! (`rga.rs`), judged by the files RGA leaves. L3, the card's time in the game, is a
//! measurement request (`plan.rs`).

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use clap::ValueEnum;
use larp_shader::emit::{self, stats};
use viper_record::Status;

use crate::classify;
use crate::dump::Program;
use crate::json::Json;
use crate::report::waves_per_simd;
use crate::rga;
use crate::translate::Variant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, ValueEnum)]
pub enum Fidelity {
    /// The translation: refused or not, the DXIL's hash.
    L0,
    /// And the statistics of the DXIL.
    L1,
    /// And the host ISA of each distinct DXIL (RGA, Windows).
    L2,
    /// The card's time in the game (a plan for the owner's PC).
    L3,
}

impl Fidelity {
    pub fn name(self) -> &'static str {
        match self {
            Fidelity::L0 => "l0",
            Fidelity::L1 => "l1",
            Fidelity::L2 => "l2",
            Fidelity::L3 => "l3",
        }
    }

    pub fn parse(text: &str) -> Option<Fidelity> {
        [Fidelity::L0, Fidelity::L1, Fidelity::L2, Fidelity::L3]
            .into_iter()
            .find(|f| f.name() == text)
    }
}

/// What one evaluation gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub status: Status,
    pub reason: Option<String>,
    /// The BLAKE3 of the DXIL container, 32 hex digits.
    pub dxil: Option<String>,
    /// The BLAKE3 of the host listing as RGA wrote it (comments and addresses left
    /// out) and of its register counts.
    pub isa: Option<String>,
    /// The same of the mnemonics alone: listings apart by registers only share it.
    pub shape: Option<String>,
    pub counters: BTreeMap<String, f64>,
    pub seconds: f64,
}

impl Outcome {
    pub fn failed(status: Status, reason: String, seconds: f64) -> Outcome {
        Outcome {
            status,
            reason: Some(reason),
            dxil: None,
            isa: None,
            shape: None,
            counters: BTreeMap::new(),
            seconds,
        }
    }

    pub fn feasible(&self) -> bool {
        self.status == Status::Ok
    }

    /// What points alike at `fidelity` share: the DXIL's hash (the ISA's at L2), or
    /// the reason they failed.
    pub fn class(&self, fidelity: Fidelity) -> String {
        let made = match fidelity {
            Fidelity::L2 => &self.isa,
            _ => &self.dxil,
        };
        made.clone()
            .or_else(|| self.reason.clone())
            .unwrap_or_default()
    }

    pub fn counter(&self, name: &str) -> Option<f64> {
        self.counters.get(name).copied()
    }
}

pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Ok => "ok",
        Status::Failed => "failed",
        Status::Refused => "refused",
        Status::Skipped => "skipped",
        Status::Timeout => "timeout",
        Status::Invalidated => "invalidated",
    }
}

fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or(panic.downcast_ref::<&str>().copied())
        .unwrap_or("?")
        .to_owned()
}

pub fn hash32(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..32].to_owned()
}

/// The statistics of a module that L1 keeps.
fn dxil_counters(s: &stats::Stats) -> [(&'static str, f64); 6] {
    [
        ("instructions", f64::from(s.kinds.values().sum::<u32>())),
        ("blocks", f64::from(s.blocks)),
        ("max_live", f64::from(s.max_live.total)),
        ("max_live_vector", f64::from(s.max_live.vector)),
        ("max_live_scalar", f64::from(s.max_live.scalar)),
        (
            "divergent_branches",
            f64::from(s.divergence.branches.divergent),
        ),
    ]
}

/// `p` translated under `v` at `fidelity` (L0 or L1), and the DXIL made.
pub fn translate(p: &Program, v: &Variant, fidelity: Fidelity) -> (Outcome, Vec<u8>) {
    let start = Instant::now();
    let made = emit::with_options(&v.options, || {
        catch_unwind(AssertUnwindSafe(|| match fidelity {
            Fidelity::L0 => emit::translate(&p.container).map(|shader| (shader, None)),
            _ => stats::translate(&p.container, v.assumed),
        }))
    });
    let seconds = start.elapsed().as_secs_f64();
    let (shader, stats) = match made {
        Err(panic) => {
            let reason = format!("panic: {}", panic_text(panic.as_ref()));
            return (Outcome::failed(Status::Failed, reason, seconds), Vec::new());
        }
        Ok(Err(e)) => {
            return (
                Outcome::failed(Status::Refused, e.to_string(), seconds),
                Vec::new(),
            );
        }
        Ok(Ok(made)) => made,
    };
    let mut counters = BTreeMap::from([("dxil_bytes".to_owned(), shader.dxil.len() as f64)]);
    let found = stats.as_ref().map(dxil_counters).into_iter().flatten();
    counters.extend(found.map(|(k, n)| (k.to_owned(), n)));
    let outcome = Outcome {
        status: Status::Ok,
        reason: None,
        dxil: Some(hash32(&shader.dxil)),
        isa: None,
        shape: None,
        counters,
        seconds,
    };
    (outcome, shader.dxil)
}

/// A distinct DXIL to compile: its hash, its program's stage and key, its bytes.
pub struct Blob {
    pub dxil: String,
    pub stage: String,
    pub program: String,
    pub bytes: Vec<u8>,
}

impl Blob {
    /// `<first 16 digits of its hash>.<stage>`: the name RGA's results go by.
    fn key(&self) -> String {
        format!("{}.{}", &self.dxil[..16], self.stage)
    }
}

/// How the L2 compiler runs: RGA as `backend rga` runs it, and where each program's
/// root signature is.
pub struct Compiler<'a> {
    pub tool: rga::Tool<'a>,
    /// A folder of `<program>.rootsig` (`larp translate` with `LARP_ROOT_DUMP`).
    pub rootsigs: Option<&'a Path>,
    /// The root signature of a program without its own.
    pub rs_bin: Option<&'a Path>,
    pub jobs: usize,
}

fn file_hash(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(blake3::hash(&bytes).to_hex()[..16].to_owned())
}

impl Compiler<'_> {
    /// What an ISA depends on besides its DXIL, as `toolchain` entries: the target,
    /// RGA's executable and the driver's compiler by their hashes, and the arguments.
    pub fn toolchain(&self) -> Result<BTreeMap<String, String>> {
        let rga = self
            .tool
            .rga
            .map(Path::to_owned)
            .or_else(|| std::env::var_os("RGA").map(PathBuf::from))
            .context("L2 needs RGA's executable: --rga <rga.exe> or RGA")?;
        let amdxc = match self.tool.amdxc {
            Some(dll) => file_hash(dll)?,
            None => "rga-default".to_owned(),
        };
        Ok(BTreeMap::from([
            ("asic".to_owned(), self.tool.asic.to_owned()),
            ("rga".to_owned(), file_hash(&rga)?),
            ("amdxc".to_owned(), amdxc),
            ("rga_args".to_owned(), self.tool.extra.join(" ")),
        ]))
    }

    /// Each blob through RGA in `dir` (emptied first): its outcome, in their order.
    pub fn compile(&self, dir: &Path, blobs: &[Blob]) -> Result<Vec<Outcome>> {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir)?;
        for blob in blobs {
            std::fs::write(dir.join(format!("{}.dxil", blob.key())), &blob.bytes)?;
            let own = self
                .rootsigs
                .map(|d| d.join(format!("{}.rootsig", blob.program)));
            if let Some(own) = own.filter(|p| p.is_file()) {
                std::fs::copy(own, dir.join(format!("{}.rootsig", blob.key())))?;
            }
        }
        let start = Instant::now();
        rga::run(dir, &self.tool, self.rs_bin, None, self.jobs)?;
        let seconds = start.elapsed().as_secs_f64() / blobs.len().max(1) as f64;
        let doc = Json::parse(&std::fs::read_to_string(dir.join("isa.json"))?)?;
        let made = blobs.iter().map(|blob| {
            let entry = doc.get("programs").get(&blob.key());
            listing(entry, &dir.join("isa").join(blob.key()), seconds)
        });
        Ok(made.collect())
    }
}

/// The outcome of one program's entry of `isa.json` and of the files RGA left in
/// `dir`: RGA ends with 0 when it fails, so a program without a listing is a failure.
fn listing(entry: &Json, dir: &Path, seconds: f64) -> Outcome {
    if let Some(error) = entry.get("error").str() {
        return Outcome::failed(Status::Failed, format!("RGA: {error}"), seconds);
    }
    if entry.is_null() {
        return Outcome::failed(Status::Failed, "RGA: not in isa.json".to_owned(), seconds);
    }
    let text = listing_text(dir);
    let (lines, mnemonics) = normalized(&text);
    if lines.is_empty() {
        return Outcome::failed(Status::Failed, "RGA: no listing file".to_owned(), seconds);
    }
    let number = |path: &str| entry.at(path).num();
    let vgprs = number("vgprs").unwrap_or(0.0);
    let wave = number("wave").unwrap_or(64.0);
    let counters = [
        ("instructions", number("instructions")),
        ("vector", number("classes/vector")),
        ("scalar", number("classes/scalar")),
        ("vgprs", Some(vgprs)),
        ("sgprs", number("sgprs")),
        (
            "scratch_bytes",
            Some(number("scratch_bytes").unwrap_or(0.0)),
        ),
        ("wave", Some(wave)),
        (
            "waves_per_simd",
            Some(waves_per_simd(vgprs as u64, wave as u64) as f64),
        ),
        ("code_bytes", number("code_bytes")),
    ];
    let counters: BTreeMap<String, f64> = counters
        .into_iter()
        .filter_map(|(k, n)| Some((k.to_owned(), n?)))
        .collect();
    let registers = format!(
        "vgprs={vgprs} sgprs={} scratch={}",
        counters.get("sgprs").copied().unwrap_or(0.0),
        counters["scratch_bytes"]
    );
    Outcome {
        status: Status::Ok,
        reason: None,
        dxil: None,
        isa: Some(hash32(format!("{lines}{registers}").as_bytes())),
        shape: Some(hash32(mnemonics.as_bytes())),
        counters,
        seconds,
    }
}

/// Every file RGA left in `dir` but its log, in name order.
fn listing_text(dir: &Path) -> String {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.file_name().is_some_and(|n| n != "rga.log"))
        .collect();
    files.sort();
    files
        .iter()
        .map(|f| std::fs::read_to_string(f).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The instruction lines of a listing, comments and addresses left out and spaces
/// made single, and their mnemonics alone.
pub fn normalized(text: &str) -> (String, String) {
    let (mut lines, mut mnemonics) = (String::new(), String::new());
    for line in text.lines() {
        let code = line.split("//").next().unwrap_or("").trim();
        let mut words = code.split_whitespace();
        let Some(first) = words.next() else { continue };
        if code.starts_with(';') || !classify::is_mnemonic(first) {
            continue;
        }
        let operands: Vec<&str> = words.collect();
        lines += &format!("{first} {}\n", operands.join(" "));
        mnemonics += &format!("{first}\n");
    }
    (lines, mnemonics)
}
