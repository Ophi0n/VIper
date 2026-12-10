//! The differential tests of random programs (`gen.rs`): each is run by
//! the console interpreter and, translated by the real translator with the
//! passes this process runs, by the DXIL interpreter, on several
//! dispatches; what they store is compared dword by dword ([`judge`]).
//!
//! What becomes of a program ([`Outcome`]):
//!
//! - `agree`;
//! - `disagree`: a finding. The stores differ (apart, those behind a
//!   first-lane read of no lane, [`NO_FIRST_LANE`]); or the translation
//!   stores a value the host may choose, does not run, or the translator
//!   panicked or did not finish in [`BUDGET`];
//! - `known`: a difference the translator's documentation has, told from a
//!   finding as said at each of [`DENORMALS`], [`FIRST_LANE`],
//!   [`WAVE_SCALAR`] and [`LOOP_LIMIT`];
//! - `refused`: the translator does not take the program
//!   (`ShaderError::Unsupported`), by the construct it names;
//! - `unsupported`: the DXIL interpreter lacks an operation the translation
//!   calls, by its name: work for `dxil.rs`, not a finding.
//!
//! [`random_programs_match_the_console`] holds a fixed run of seeds to
//! this on every test run; [`campaign`] is the search, and the gate of a
//! new transformation; [`the_corpus_keeps_its_verdicts`] replays what was
//! kept (`README.md`).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::native::ModeBits;

use super::super::HostShader;
use super::super::bitcode::interp::ordered_zeros;
use super::super::bitcode::{Module, opt};
use super::oracle::{self, Freedoms};
use super::r#gen::{COLUMNS, Case, FEATURES, FULL, FUSED, Input, Rng, SGPRS, SPEC, SWARM, Stmt, VGPRS, alike, assemble, base, generate, has, hollow, reference, spec_only};
use super::reduce::{fewer_features, reduce};
use super::text::{File, program};
use super::{ALONE, PLAIN, SPECIAL, THREADS, World, alone, bytes, child, console_run, dword, host_run, host_run_in, native_of, translate_native, translate_plain};
use census::{Account, Json, Metamorphic, Record, Variant};

#[path = "census.rs"]
mod census;
#[path = "metamorphic.rs"]
mod metamorphic;

/// Agrees where the console keeps denormals, as both interpreters do; a
/// float operation of the console run read or made one, so a console whose
/// MODE flushes them stores something else. Told by the console
/// interpreter (`Console::denormals`).
const DENORMALS: &str = "float operations on denormals (kept here; a console that flushes them differs)";
/// `v_readfirstlane_b32` becomes `WaveReadLaneFirst` without a wave size
/// (`mod.rs` `a_first_lane_read_on_waves_that_are_not_the_consoles`). Told
/// where the program has such a read, the translation requires no wave
/// size, the stores agree on the console's waves and differ on others.
const FIRST_LANE: &str = "a first-lane read on host waves that are not the console's";
/// A branch the console takes for the wave is each lane's own in the
/// translation, and so is every scalar written under it (`structure.rs`;
/// `docs/viper/03-traducteur.md`, 3.2.1). Told where the
/// program reads such a scalar (`gen.rs` `alike` says it does) and the
/// translation stores what the console stores when each thread is a wave
/// of its own; with a first-lane read, which no thread alone has, the
/// second is not asked.
const WAVE_SCALAR: &str = "a scalar the wave writes under a branch each lane takes alone";
/// `mod.rs` `a_loop_past_the_limit_is_cut`. Told where the stores differ
/// and a loop lanes leave may run more rounds than the limit; the
/// generator makes none (a loop the wave counts in an SGPR up to a
/// constant has no limit).
const LOOP_LIMIT: &str = "a loop past the iteration limit";
const LIMIT: u32 = 4095;
/// A fused product (`v_fma_f32`, `v_fmac_f32`, `v_fma_mix_f32`) rounds once
/// on both consoles. Where the translation writes it as FMad
/// (`LARP_FMA_FORM=fmad`, the default), DXIL lets the host round twice, and
/// `dxil.rs` does: the console then rounds twice too (`gen.rs` `reference`,
/// `oracle.rs` `Freedoms::unfused`), a host choice the agreement is said to
/// hold under. Under the other forms it is held to the console's single
/// rounding: `exact` rounds once, `fast` and `split` twice, which is not
/// exact (`lower.rs` `FmaForm`).
const UNFUSED: &str = "fused products, compared as an FMad that rounds twice";
/// A source a modifier negates is `-0 - x` in the translation (`lower.rs`
/// `fsrc`, LLVM 3.7 has no `fneg`): the console flips the sign bit, of a NaN
/// too; `dxil.rs` subtracts, and gives the NaN as it is, quieted (IEEE 754
/// leaves the sign of a NaN result to the host; a driver that takes the
/// subtraction for a negation, as LLVM does, flips it). Told where the
/// program negates a source and the stores are those of the console running
/// `-x` as `-0 - x` (`gen.rs` `reference`).
const NEGATED_NAN: &str = "the sign of a NaN a modifier negates";
/// The output modifier (`mul:2`, `mul:4`, `div:2`) where the console keeps
/// output denormals: AMD's guide (6.2.2), ACO and LLVM make it do nothing
/// there, and the table follows them; the translation takes the title's MODE
/// (f32 output denormals flushed, IEEE clear) and scales, a zero made +0
/// (finding O1, `docs/viper/nuit/corrections-traducteur.md` section 4,
/// register `omod`). Told where the stores are those of the table's console
/// applying OMOD that way.
const OMOD: &str = "the output modifier where output denormals are kept (O1)";
/// `v_fract_f32` of a tiny negative: the ISA's text gives 1.0, the table
/// follows it, the translation keeps the result below 1 as LLVM does
/// (finding F3, probe P1). Told where the stores are those of the table's
/// console keeping it below 1.
const FRACT: &str = "v_fract_f32 kept below 1 (F3)";
/// `v_min_f32`, `v_max_f32` (and `v_min3_f32`, `v_max3_f32`, which chain
/// them) of two NaNs: the table gives the second as it is, from the guide's
/// pseudo-code; `console.rs`, `dxil.rs` and the translation the first,
/// quieted; rocjitsu's captures the first (open finding N2 of
/// `docs/viper/vir-design.md`). DXIL leaves the bits of a NaN result free.
/// Told, for the table's console, where the stores are those of the table
/// quieting the first.
const TWO_NANS: &str = "the minimum or maximum of two NaNs (N2)";
/// A fused product whose product is invalid (`0 × ∞`) and whose addend is
/// a NaN, compared rounded once (`LARP_FMA_FORM` other than `fmad`): the
/// table gives the addend's NaN, `dxil.rs` and `console.rs` the product's.
/// DXIL leaves the bits of a NaN result free; integer operations carry them
/// to the stores. Told, for the table's console, where the stores are
/// those of the table giving the product's.
const PRODUCT_NAN: &str = "the NaN of a fused product whose product is invalid (the host's)";
/// The bits of a NaN result, where every dword the stores differ in is a
/// NaN on both sides: DXIL leaves the sign and payload of a NaN, and whether
/// a signalling one is quieted, to the host (as `vir/smt_forms.rs` counts
/// such a counterexample as the host's freedom).
const NAN_BITS: &str = "the bits of a NaN result (sign, payload, quieting: the host's)";
/// The minimum or maximum of zeros of both signs, which DXIL leaves to the
/// host and `dxil.rs` makes undefined (`v_med3_f32` is FMin and FMax, as
/// `vir/smt_forms.rs` finds it). Told where the module runs with them
/// ordered as the console orders them (`dxil.rs` `ordered_zeros`).
const ZEROS: &str = "which zero FMin and FMax give (the host's)";
/// The host's choice the agreement holds under there.
const ORDERED: &str = "FMin/FMax zeros ordered as the console";
/// The high half of an inline float constant that `v_fma_mix_f32` reads as
/// a half (`op_sel`): the translation reads 0 there (`lower.rs`
/// `f16_operand`, after upstream PR #637), the table the f32's high half; no
/// AMD source read settles it (finding H2). Told where the stores are those
/// of the table's console reading 0.
const HIGH_CONSTANT: &str = "the high half of an inline constant read as a half (H2)";
/// More than one of the host's choices above in one program.
const SEVERAL: &str = "the host's choices of the known areas at once (O1, F3, N2, H2, the sign of a negated NaN, a fused product's NaN)";

/// The kind of a finding whose console run made a first-lane read with
/// EXEC empty: the console reads lane 0 of the wave, the translation the
/// first lane that runs the block, which is another where lane 0 has left
/// the loop or skipped the branch around the read. The translator refuses
/// a program that reads such a read outside its EXEC (`lower.rs`
/// `no_lane`), so none should be left. Kept apart from the other stores
/// that differ, which it would hide in every table.
const NO_FIRST_LANE: &str = "stores behind a first-lane read of no lane";

/// The time a translation may take.
const BUDGET: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    Agree,
    Known(&'static str),
    /// A finding: its kind (`stores`, [`NO_FIRST_LANE`], `undefined`,
    /// `module`, `panic`, `hang`) and what was seen.
    Disagree(&'static str, String),
    Refused(String),
    Unsupported(String),
    /// The console interpreter does not run the program: the generator's fault.
    Invalid(String),
}
use Outcome::*;

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Agree => write!(f, "agree"),
            Known(area) => write!(f, "known: {area}"),
            Disagree(kind, seen) => write!(f, "disagree: {kind}: {seen}"),
            Refused(what) => write!(f, "refused: {what}"),
            Unsupported(what) => write!(f, "unsupported: {what}"),
            Invalid(why) => write!(f, "invalid: {why}"),
        }
    }
}

impl Outcome {
    fn class(&self) -> String {
        class_of(&self.to_string())
    }
}

/// The class of a verdict: what a reduction keeps, and what a file of the
/// corpus is held to. Of stores that differ, their kind; of another
/// finding, what was seen without its numbers and its dispatch; else the
/// whole verdict.
fn class_of(verdict: &str) -> String {
    if !verdict.starts_with("disagree") {
        return verdict.into();
    }
    if let Some((kind, _)) = verdict.split_once(": thread ") {
        return kind.into();
    }
    let seen = verdict.split(" (dispatch").next().unwrap_or(verdict);
    let mut class = String::new();
    for c in seen.chars() {
        match c.is_ascii_digit() {
            true if class.ends_with('N') => {}
            true => class.push('N'),
            false => class.push(c),
        }
    }
    class
}

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f`: a panic of it is its message, and prints nothing.
pub(super) fn caught<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.get() {
                default(info);
            }
        }));
    });
    let was = QUIET.replace(true);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    QUIET.set(was);
    r.map_err(|p| p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".into()))
}

/// The dispatches of the case: its own, else four of its seed: special
/// values in every column; special values with counts below 64 in `v3`
/// and root constants below 8; pseudo-random dwords; and those with `v2`
/// and `v3` below 64 and `s1` 0.
pub(super) fn inputs(case: &Case) -> Vec<Input> {
    if let Some(input) = &case.input {
        return vec![input.clone()];
    }
    let mut rng = Rng::new(case.seed ^ 0x5EED_5EED);
    let specials = if case.seed >> 32 == SPEC >> 32 { super::pool::leaning(case) } else { SPECIAL.to_vec() };
    (0..4)
        .map(|round| {
            let mut dword = |special: bool, small: bool| match (special, small) {
                (_, true) => rng.below(64),
                (true, _) => rng.pick(&specials),
                _ => rng.next() as u32,
            };
            let lanes = (0..case.threads).map(|_| [dword(round < 2, false), dword(round < 2, round == 3), dword(round < 2, round % 2 == 1)]).collect();
            let mut constants: [u32; 4] = std::array::from_fn(|_| dword(round == 0, false));
            match round {
                1 => constants = constants.map(|c| c & 7),
                3 => constants[1] = 0,
                _ => {}
            }
            Input { constants, lanes }
        })
        .collect()
}

pub(super) fn world(input: &Input) -> World {
    let n = THREADS as usize;
    let mut columns = vec![0; 3 * n];
    for (lane, dwords) in input.lanes.iter().enumerate() {
        for (column, &d) in dwords.iter().enumerate() {
            columns[column * n + lane] = d;
        }
    }
    World { constants: input.constants, input: bytes(&columns), output: bytes(&vec![0xDEAD_BEEF; COLUMNS * n]) }
}

fn statements(body: &[Stmt]) -> Vec<&Stmt> {
    body.iter()
        .flat_map(|s| {
            let inner: Vec<&[Stmt]> = match s {
                Stmt::If { then, els, .. } => vec![then, els.as_deref().unwrap_or(&[])],
                Stmt::Branch { then, els, .. } => vec![then, els],
                Stmt::Repeat { body, .. } | Stmt::While { body, .. } => vec![body],
                _ => Vec::new(),
            };
            std::iter::once(s).chain(inner.into_iter().flat_map(statements))
        })
        .collect()
}

/// The first dword `got` and `want` differ in.
fn difference(input: &Input, got: &World, want: &World, lanes: usize, round: usize) -> String {
    let n = THREADS as usize;
    let at = (0..COLUMNS * n).find(|&at| dword(&got.output, at) != dword(&want.output, at)).expect("the outputs differ");
    let (thread, column) = (at % n, (at / n) as u8);
    let place = match column {
        c if c < *VGPRS.end() => format!("v{}", c + 1),
        c if c < *VGPRS.end() + 4 => format!("s{}", c - VGPRS.end() + SGPRS.start()),
        _ => "the scratch column".into(),
    };
    let hex = |d: &[u32]| d.iter().map(|x| format!("{x:#x}")).collect::<Vec<_>>().join(" ");
    format!(
        "thread {thread} stores {:#010x} in {place}, the console {:#010x} (v1..v3 = {}, s0..s3 = {}; dispatch {round}, host waves of {lanes})",
        dword(&got.output, at),
        dword(&want.output, at),
        hex(&input.lanes[thread]),
        hex(&input.constants)
    )
}

/// What a comparison covered (`census.rs`): its runs (a dispatch on a host
/// wave size), those whose every dword was the console's, the dwords the
/// console stored, those that differed where a known area allows it, and
/// the host's choices the agreement holds under.
#[derive(Default)]
struct Tally {
    runs: usize,
    exact: usize,
    dwords: usize,
    excused: usize,
    choices: Vec<&'static str>,
}

/// What became of a program, its translation's text as a digest, what its
/// comparison covered, and what the translator did with it
/// (`census::decisions`).
struct Judged {
    outcome: Outcome,
    module: Option<u64>,
    tally: Tally,
    events: Vec<String>,
}

impl Judged {
    /// A program that was not run translated.
    fn of(outcome: Outcome) -> Judged {
        Judged { outcome, module: None, tally: Tally::default(), events: Vec::new() }
    }

    fn record(&self) -> Record {
        let t = &self.tally;
        Record {
            module: format!("{:016x}", self.module.unwrap_or(0)),
            verdict: self.outcome.to_string(),
            runs: t.runs,
            exact: t.exact,
            dwords: t.dwords,
            excused: t.excused,
            choices: t.choices.iter().map(|c| c.to_string()).collect(),
            events: self.events.clone(),
        }
    }
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3))
}

/// The output dwords of the group's threads the console run changed, and
/// those in which `got` differs from it.
fn dwords(got: &World, want: &World, threads: u32) -> (usize, usize) {
    let n = THREADS as usize;
    let at = (0..COLUMNS).flat_map(|c| (0..threads as usize).map(move |t| c * n + t));
    at.fold((0, 0), |(stored, differ), at| {
        let w = dword(&want.output, at);
        (stored + usize::from(w != 0xDEAD_BEEF), differ + usize::from(dword(&got.output, at) != w))
    })
}

/// Whether `body` has a fused product.
fn fused(body: &[Stmt]) -> bool {
    has(body, |o| o.class() == FUSED || matches!(base(o.name), "v_fma_mix_f32"))
}

/// Whether the case is held to the table's console ([`Console`]).
fn held_to_table(case: &Case) -> bool {
    case.seed >> 32 == SPEC >> 32 || spec_only(&case.body)
}

/// A case's console side: the console it is held to, the dispatches, and
/// what the console left of each, whether its floats met a denormal, and
/// whether a first-lane read met an empty EXEC.
struct Side {
    console: Console,
    inputs: Vec<Input>,
    worlds: Vec<World>,
    wants: Vec<(World, bool, bool)>,
}

/// The console a case is held to: `console.rs`, written by hand, running
/// the case's [`reference`]; or, for the spec generator's programs and any
/// program with what only it makes (`gen.rs` `spec_only`), the table's
/// (`oracle.rs`), running the case's own code.
struct Console {
    table: bool,
    wave64: bool,
    threads: u32,
    code: Vec<u8>,
    negated: Option<Vec<u8>>,
    /// The host's choices taken in every run ([`Console::base`]).
    base: Freedoms,
}

impl Console {
    fn of(case: &Case) -> Console {
        let (table, base) = (held_to_table(case), Console::base());
        let fused = !base.unfused;
        let code = if table { assemble(case) } else { reference(case, false, fused) };
        let negated = (!table && has(&case.body, |o| o.neg != 0)).then(|| reference(case, true, fused));
        Console { table, wave64: case.wave64, threads: case.threads, code, negated, base }
    }

    /// What every run takes of the translation's settings: a fused product
    /// rounded twice where the translation writes it as FMad (the host's
    /// choice, [`UNFUSED`]), the legacy multiply-adds fused where it reads
    /// them so (`LARP_LEGACY_FMA=fused`).
    fn base() -> Freedoms {
        let unfused = super::super::lower::fma_form() == super::super::lower::FmaForm::FMad;
        Freedoms { unfused, legacy_fused: super::super::lower::legacy_fma_fused(), ..Freedoms::default() }
    }

    /// What it stores of `world`, each thread a wave of its own where
    /// `alone`, the host's choices `host` taken where the table's.
    fn run(&self, world: &World, alone: bool, host: Freedoms) -> Result<(World, bool, bool), String> {
        if self.table {
            let ran = oracle::run(&self.code, self.wave64, self.threads, alone, world, Freedoms { unfused: self.base.unfused, legacy_fused: self.base.legacy_fused, ..host })?;
            return Ok((ran.world, ran.denormals, ran.no_first_lane));
        }
        let code = if host.subtracted { self.negated.as_ref().unwrap_or(&self.code) } else { &self.code };
        caught(|| console_run(code, self.wave64, self.threads, alone, world))
    }

    /// The known areas a difference may be of, the host's choice that makes
    /// it, by what the case has: a negated source, an output modifier,
    /// `v_fract_f32`; and all of them at once.
    fn freedoms(case: &Case) -> Vec<(&'static str, Freedoms)> {
        let mut out = Vec::new();
        let mut all = Freedoms::default();
        if has(&case.body, |o| o.neg != 0) {
            out.push((NEGATED_NAN, Freedoms { subtracted: true, ..Freedoms::default() }));
            all.subtracted = true;
        }
        if has(&case.body, |o| o.omod != 0) && super::super::lower::omod_applies(super::fuzz_mode(), ModeBits::F32_OUTPUT_DENORMALS) {
            out.push((OMOD, Freedoms { omod: true, ..Freedoms::default() }));
            all.omod = true;
        }
        if has(&case.body, |o| base(o.name) == "v_fract_f32") {
            out.push((FRACT, Freedoms { below_one: true, ..Freedoms::default() }));
            all.below_one = true;
        }
        if has(&case.body, |o| o.high != 0) {
            out.push((HIGH_CONSTANT, Freedoms { high_constants: true, ..Freedoms::default() }));
            all.high_constants = true;
        }
        if held_to_table(case) && has(&case.body, |o| matches!(base(o.name), "v_min_f32" | "v_max_f32" | "v_min3_f32" | "v_max3_f32")) {
            out.push((TWO_NANS, Freedoms { quiet: true, ..Freedoms::default() }));
            all.quiet = true;
        }
        if held_to_table(case) && fused(&case.body) && !Console::base().unfused {
            out.push((PRODUCT_NAN, Freedoms { product_nan: true, ..Freedoms::default() }));
            all.product_nan = true;
        }
        if out.len() > 1 {
            out.push((SEVERAL, all));
        }
        out
    }
}

/// The translation: the module, what the host must know of it, and the wave
/// size it requires.
type Translated = (Module, HostShader, Option<u32>);

/// Runs the case on the console's waves and, translated, on the host's:
/// what became of it. A translation that requires a wave size is run on
/// that; one without wave operations on waves of 1, 32 and 64 (no lane
/// can tell); another on the console's, and on the others for what is
/// known of first-lane reads. The console runs the case's [`reference`].
fn judge(case: &Case) -> Judged {
    let code = assemble(case);
    let console = Console::of(case);
    let inputs = inputs(case);
    let worlds: Vec<World> = inputs.iter().map(world).collect();
    let mut wants = Vec::new();
    for world in &worlds {
        match console.run(world, false, Freedoms::default()) {
            Ok(want) => wants.push(want),
            Err(why) => return Judged::of(Invalid(why)),
        }
    }
    let consoles_differ = console.table && !spec_only(&case.body) && {
        let hand = reference(case, false, !console.base.unfused);
        worlds.iter().zip(&wants).any(|(world, want)| caught(|| console_run(&hand, case.wave64, case.threads, false, world)).is_ok_and(|w| w.0.output != want.0.output))
    };
    let side = Side { console, inputs, worlds, wants };
    let native = native_of(code.clone(), case.wave64, case.threads);
    let (sent, made) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sent.send(caught(|| translate_native(&native)));
    });
    let t: Translated = match made.recv_timeout(BUDGET) {
        Ok(Ok(Ok(made))) => made,
        Ok(Ok(Err(crate::ShaderError::Unsupported { what, .. }))) => return Judged::of(Refused(what.into())),
        Ok(Ok(Err(other))) => return Judged::of(Refused(other.to_string())),
        Ok(Err(panic)) => return Judged::of(Disagree("panic", format!("the translator panicked: {panic}"))),
        Err(_) => return Judged::of(Disagree("hang", format!("the translator did not finish in {BUDGET:?}"))),
    };
    let fused = fused(&case.body);
    let unfused = fused && side.console.base.unfused;
    let mut tally = Tally { choices: if unfused { vec!["FMad unfused"] } else { Vec::new() }, ..Tally::default() };
    if has(&case.body, |o| base(o.name) == "v_rcp_f32") {
        tally.choices.push("division correctly rounded");
    }
    let mut events = census::decisions(&t.0, t.2, fused);
    if side.console.table {
        events.push("held to the table's console".into());
    }
    if consoles_differ {
        events.push("the two consoles differ".into());
    }
    let mut outcome = stores(case, &side, &t, &mut tally);
    if unfused && outcome == Agree {
        outcome = Known(UNFUSED);
    }
    if matches!(outcome, Agree | Known(_))
        && let Some((plain, plain_shader)) = flowed(&code, case, &t)
    {
        events.push("wave-wide form".into());
        outcome = widely(case, &side, &t, (&plain, &plain_shader)).unwrap_or(outcome);
    }
    Judged { outcome, module: Some(fnv(&t.0.text())), tally, events }
}

/// The translation's stores against the console's, on every dispatch and
/// every host wave size tried.
fn stores(case: &Case, side: &Side, (module, shader, required): &Translated, tally: &mut Tally) -> Outcome {
    // (each thread alone, as the console code is, and with each of the host's choices; `near`:
    // every dword theirs but the bits of NaN results, which are the host's too)
    let freedoms = Console::freedoms(case);
    let stores_as = |host: Freedoms, alone: bool, near: bool, world: &World, got: &World| {
        side.console.run(world, alone, host).is_ok_and(|(w, ..)| w == *got || near && nan_bits(got, &w))
    };
    let as_alone = |near: bool, world: &World, got: &World| std::iter::once(Freedoms::default()).chain(freedoms.iter().map(|f| f.1)).any(|host| stores_as(host, true, near, world, got));
    let chosen = |near: bool, world: &World, got: &World| freedoms.iter().find(|f| stores_as(f.1, false, near, world, got)).map(|f| f.0);
    let all = statements(&case.body);
    let first_lane = all.iter().any(|s| matches!(s, Stmt::Op(i) if i.op == "v_readfirstlane_b32"));
    let wave = !alike(&case.body);
    let long = all.iter().any(|s| matches!(s, Stmt::While { mask, .. } if *mask > LIMIT));
    // The host waves the stores must agree on, and those a first-lane read may differ on.
    let own = if case.wave64 { 64 } else { 32 };
    let sizes: Vec<(usize, bool)> = match required {
        Some(n) => vec![(*n as usize, true)],
        None if module.usage().wave_ops => [own, 1, 32, 64].into_iter().enumerate().filter(|&(k, n)| k == 0 || n != own).map(|(k, n)| (n, k == 0)).collect(),
        None => vec![(1, true), (32, true), (64, true)],
    };
    let mut known = None;
    for (round, (world, (want, denormals, no_first_lane))) in side.worlds.iter().zip(&side.wants).enumerate() {
        if *denormals {
            known = known.or(Some(DENORMALS));
            if !tally.choices.contains(&"denormals kept") {
                tally.choices.push("denormals kept");
            }
        }
        for &(lanes, must) in &sizes {
            let run = || caught(|| host_run(module, shader, world, lanes, case.threads));
            // (a value the host chooses: where it is which zero FMin and FMax give, the console's)
            let ordered = |why: &str| why.contains("undefined").then(|| caught(|| ordered_zeros(run)).ok().and_then(Result::ok)).flatten();
            let got = match run() {
                Ok(got) => got,
                Err(why) => match ordered(&why) {
                    Some(got) => {
                        known = known.or(Some(ZEROS));
                        if !tally.choices.contains(&ORDERED) {
                            tally.choices.push(ORDERED);
                        }
                        got
                    }
                    None => {
                        return match why.split_once(" is not supported") {
                            Some((what, _)) => Unsupported(what.into()),
                            None if why.contains("undefined") => Disagree("undefined", format!("{why} (dispatch {round}, host waves of {lanes})")),
                            None => Disagree("module", format!("{why} (dispatch {round}, host waves of {lanes})")),
                        };
                    }
                },
            };
            let (stored, differ) = dwords(&got, want, case.threads);
            tally.runs += 1;
            tally.dwords += stored;
            if got == *want {
                tally.exact += 1;
                continue;
            }
            // (on any host waves for a form with a wave-wide branch, `LARP_WAVE_FLOW`, which
            // is held to the per-lane form below)
            let scalars = (must || super::super::wave_flow()) && wave;
            let area = |near: bool| match () {
                _ if scalars && (first_lane || as_alone(near, world, &got)) => Some(WAVE_SCALAR),
                _ => chosen(near, world, &got),
            };
            known = Some(if !must && first_lane {
                FIRST_LANE
            } else if must && long {
                LOOP_LIMIT
            } else if let Some(area) = area(false) {
                area
            } else if nan_bits(&got, want) {
                NAN_BITS
            } else if let Some(area) = area(true) {
                area
            } else {
                let kind = if *no_first_lane { NO_FIRST_LANE } else { "stores" };
                // (a hint: the difference is of what the wave's lanes share)
                let hint = if as_alone(false, world, &got) { ", as each thread stores run alone" } else { "" };
                return Disagree(kind, format!("{}{hint}", difference(&side.inputs[round], &got, want, lanes, round)));
            });
            tally.excused += differ;
        }
    }
    known.map_or(Agree, Known)
}

/// Whether every dword `got` and `want` differ in is a NaN on both sides.
fn nan_bits(got: &World, want: &World) -> bool {
    let nan = |w: &World, at: usize| f32::from_bits(dword(&w.output, at)).is_nan();
    (0..got.output.len() / 4).filter(|&at| dword(&got.output, at) != dword(&want.output, at)).all(|at| nan(got, at) && nan(want, at))
}

/// `LARP_WAVE_FLOW`: the per-lane form of a translation that has a
/// wave-wide one.
fn flowed(code: &[u8], case: &Case, (module, ..): &Translated) -> Option<(Module, HostShader)> {
    if !super::super::wave_flow() {
        return None;
    }
    let Ok(Ok((plain, shader, None))) = caught(|| translate_plain(&native_of(code.to_vec(), case.wave64, case.threads))) else {
        return None;
    };
    (fnv(&plain.text()) != fnv(&module.text())).then_some((plain, shader))
}

/// The wave-wide form stores what the per-lane form stores, on host waves
/// of any size and with the threads at any place of the group: else the
/// finding.
fn widely(case: &Case, side: &Side, (module, shader, _): &Translated, (plain, plain_shader): (&Module, &HostShader)) -> Option<Outcome> {
    let mut rng = Rng::new(case.seed ^ 0x0D15_0DE5);
    let mut shuffled: Vec<u32> = (0..case.threads).collect();
    for at in (1..shuffled.len()).rev() {
        shuffled.swap(at, rng.below(at as u32 + 1) as usize);
    }
    for (round, world) in side.worlds.iter().enumerate() {
        for (lanes, order) in [1, 7, 16, 32, 64].into_iter().flat_map(|n| [(n, &[][..]), (n, &shuffled[..])]) {
            // (the zeros of FMin and FMax the console's in both, as `stores` takes them; a form that
            // runs where the other does not differs, two that do not run are not compared)
            let run = |m: &Module, s: &HostShader| caught(|| ordered_zeros(|| host_run_in(m, s, world, lanes, case.threads, order))).ok();
            let (wide, per_lane) = (run(module, shader), run(plain, plain_shader));
            if (wide.is_some() || per_lane.is_some()) && wide != per_lane {
                let places = if order.is_empty() { "" } else { ", threads shuffled" };
                return Some(Disagree("stores", format!("the wave-wide form stores otherwise than the per-lane form (dispatch {round}, host waves of {lanes}{places})")));
            }
        }
    }
    None
}

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("difftest/corpus")
}

/// The files of the corpus by name.
fn corpus() -> Vec<(String, File)> {
    let mut names: Vec<String> = std::fs::read_dir(corpus_dir()).expect("difftest/corpus").map(|e| e.expect("an entry").file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    let read = |name: String| {
        let text = std::fs::read_to_string(corpus_dir().join(&name)).expect("a file of the corpus");
        let file = File::parse(&text).unwrap_or_else(|e| panic!("corpus/{name}: {e}"));
        (name, file)
    };
    names.into_iter().filter(|n| n.ends_with(".txt")).map(read).collect()
}

/// The tests a reduction may make.
const TESTS: usize = 3000;

/// The least of `case` with `outcome`'s class, kept in the corpus under a
/// name made of its text; the name, and the statements before and after.
fn keep(case: &Case, outcome: &Outcome, origin: &str, seed: Option<u64>) -> Option<(String, usize, usize)> {
    let class = outcome.class();
    // Not by way of a failure of another kind that the case is free of: a scalar
    // of the wave read (`alike`), a branch over nothing (`hollow`).
    let (wave, over_nothing) = (!alike(&case.body), hollow(&case.body));
    let mut fails = |c: &Case| (wave || alike(&c.body)) && (over_nothing || !hollow(&c.body)) && judge(c).outcome.class() == class;
    // On the first of its dispatches that fails alone, where one does.
    let pinned = inputs(case).into_iter().map(|input| Case { input: Some(input), ..case.clone() }).find(|c| fails(c));
    let least = reduce(pinned.as_ref().unwrap_or(case), TESTS, &mut fails)?;
    let (before, after) = (statements(&case.body).len(), statements(&least.body).len());
    let passes = super::super::shader_opt();
    let file = File {
        notes: vec![format!("{origin}: {before} statements, {} threads. Reduced by reduce.rs to {after}.", case.threads)],
        seed,
        passes: (passes != opt::ALL).then_some(passes),
        verdict: judge(&least).outcome.to_string(),
        case: least,
    };
    let word = class.split(':').next().unwrap_or("kept");
    let name = format!("{word}-{:08x}.txt", fnv(&program(&file.case)) as u32);
    let path = corpus_dir().join(&name);
    if !path.exists() {
        std::fs::write(path, file.print()).expect("the corpus is written");
    }
    Some((name, before, after))
}

fn variable(name: &str) -> Option<u64> {
    let text = std::env::var(name).ok()?;
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// Seeds [`random_programs_match_the_console`] runs.
const SEEDS: u64 = 300;

/// Judges [`SEEDS`] seeds from `first`: every finding must be one the
/// corpus holds a counterexample of from the same seed (a file with the
/// seed whose verdict is `disagree`), and half the programs at least must
/// have been compared.
fn quick(first: u64) {
    let held: BTreeSet<u64> = corpus().iter().filter(|(_, f)| f.verdict.starts_with("disagree")).filter_map(|(_, f)| f.seed).collect();
    let mut compared = 0;
    let mut new = Vec::new();
    for seed in first..first + SEEDS {
        match judge(&generate(seed)).outcome {
            Agree | Known(_) => compared += 1,
            Refused(_) | Unsupported(_) => {}
            Disagree(..) if held.contains(&seed) => {}
            outcome => new.push(format!("seed {seed:#x}: {outcome}")),
        }
    }
    assert!(
        new.is_empty(),
        "{} findings the corpus does not hold (reduce and keep them: LARP_FUZZ_START=<seed> LARP_FUZZ_SEEDS=1, see difftest/README.md):\n{}",
        new.len(),
        new.join("\n")
    );
    assert!(compared >= SEEDS / 2, "only {compared} of {SEEDS} programs were compared");
}

/// What the translator makes of random programs stores what the console
/// stores, with the passes this process runs.
#[test]
fn random_programs_match_the_console() {
    quick(0);
}

/// The same of the modules as the lowering makes them.
#[test]
fn plain_random_programs_match_the_console() {
    if alone("emit::difftest::fuzz::plain_random_programs_match_the_console", PLAIN) {
        assert_eq!(super::super::shader_opt(), 0);
        quick(0);
    }
}

/// The same of the swarm's programs (`gen.rs` `Features`), which have fused
/// products and source modifiers.
#[test]
fn swarm_programs_match_the_console() {
    quick(SWARM);
}

/// The same of the spec generator's programs (`pool.rs`), held to the
/// table's console (`oracle.rs`).
#[test]
fn spec_programs_match_the_table() {
    quick(SPEC);
}

/// Every file of the corpus has the verdict it says, with the passes it
/// says: a file whose verdict is `disagree` fails here once the translator
/// is right, and is then to say `agree` (`README.md`).
#[test]
fn the_corpus_keeps_its_verdicts() {
    let files = corpus();
    let sets: BTreeSet<u32> = files.iter().map(|(_, f)| f.passes.unwrap_or(opt::ALL)).collect();
    for set in sets {
        if !alone("emit::difftest::fuzz::the_corpus_keeps_its_verdicts", &[("LARP_SHADER_OPT", &set.to_string())]) {
            continue;
        }
        // (the process started for one set: its own)
        let mine = super::super::shader_opt();
        let mut wrong = Vec::new();
        for (name, file) in files.iter().filter(|(_, f)| f.passes.unwrap_or(opt::ALL) == mine) {
            let now = judge(&file.case).outcome;
            if now.class() != class_of(&file.verdict) {
                wrong.push(format!("corpus/{name} says `{}` and is now `{now}`", file.verdict));
            }
        }
        assert!(wrong.is_empty(), "{}\n(a file that now agrees: the fault is mended, write `verdict agree`; difftest/README.md)", wrong.join("\n"));
        return;
    }
}

/// The corpus's files are written as [`File::print`] writes them.
#[test]
fn the_corpus_is_in_its_own_form() {
    for (name, file) in corpus() {
        let text = std::fs::read_to_string(corpus_dir().join(&name)).expect("a file of the corpus");
        assert_eq!(file.print(), text, "corpus/{name}");
    }
}

/// The generator `LARP_FUZZ_GEN` names (`classic`, `full` or `swarm`;
/// `full` by default, `gen.rs` `Features`) and the first of its seeds.
fn generator() -> (String, u64) {
    let name = std::env::var("LARP_FUZZ_GEN").unwrap_or("full".into());
    let first = match name.as_str() {
        "classic" => 0,
        "full" => FULL,
        "swarm" => SWARM,
        "spec" => SPEC,
        other => panic!("LARP_FUZZ_GEN is classic, full, swarm or spec, not {other}"),
    };
    (name, first)
}

/// The campaign's first seed: `LARP_FUZZ_START` among the generator's, or
/// as it is where it names its own (from 2^32).
fn first_seed() -> u64 {
    let start = variable("LARP_FUZZ_START").unwrap_or(0);
    if start >> 32 == 0 { start | generator().1 } else { start }
}

/// What the console stores of each of the case's dispatches.
fn consoles(case: &Case) -> Option<Vec<World>> {
    let code = reference(case, false, true);
    inputs(case).iter().map(|input| caught(|| console_run(&code, case.wave64, case.threads, false, &world(input)).0).ok()).collect()
}

fn translated(case: &Case) -> Option<Translated> {
    caught(|| translate_native(&native_of(assemble(case), case.wave64, case.threads))).ok()?.ok()
}

/// Whether the translations of P and T(P) store the same of each dispatch
/// on host waves of 1, 32 and 64 lanes (those both allow): `same`,
/// `differs`, or `not run` where one is not translated or does not run.
fn hosts(p: &Case, t: &Case) -> &'static str {
    let (Some(tp), Some(tt)) = (translated(p), translated(t)) else { return "not run" };
    let sizes: Vec<usize> = [1, 32, 64].into_iter().filter(|&n| [tp.2, tt.2].iter().all(|r| r.is_none_or(|r| r as usize == n))).collect();
    for input in inputs(p) {
        for &lanes in &sizes {
            let run = |(m, s, _): &Translated| caught(|| host_run(m, s, &world(&input), lanes, p.threads));
            match (run(&tp), run(&tt)) {
                (Ok(a), Ok(b)) if a == b => {}
                (Ok(_), Ok(_)) => return "differs",
                _ => return "not run",
            }
        }
    }
    if sizes.is_empty() { "not run" } else { "same" }
}

/// The variants of `case` `LARP_FUZZ_META` asks for, a line each
/// (`census::Variant`); a variant that disagrees where P does not is kept.
fn variants(case: &Case, judged: &Judged, reductions: &mut u64) {
    // (the transformations know the generator's own instructions: not the masks and carries of the spec's)
    if held_to_table(case) {
        return;
    }
    for n in 0..variable("LARP_FUZZ_META").unwrap_or(0) {
        let Some((t, kinds)) = metamorphic::variant(case, n) else { continue };
        let tj = judge(&t);
        let (p_class, t_class) = (judged.outcome.class(), tj.outcome.class());
        let both = Record::compared_verdict(&p_class) && Record::compared_verdict(&t_class);
        let v = Variant {
            seed: case.seed,
            n,
            kinds: kinds.iter().map(|k| k.to_string()).collect(),
            console: if consoles(case) == consoles(&t) { "same" } else { "differs" }.into(),
            host: if both { hosts(case, &t) } else { "not run" }.into(),
            p: p_class,
            t: t_class,
        };
        println!("{}", v.line());
        if !v.t.starts_with("disagree") || v.p.starts_with("disagree") || *reductions == 0 {
            continue;
        }
        *reductions -= 1;
        let origin = format!("Metamorphic variant {n} ({}) of seed {:#x}", kinds.join(", "), case.seed);
        if let Some((name, before, after)) = keep(&t, &tj.outcome, &origin, None) {
            println!("KEPT\t{:#x}\t{name}\t{before}\t{after}", case.seed);
        }
    }
}

/// A campaign's process for one set of passes: judges its seeds, a line
/// each (`census::Record`), and reduces and keeps the first findings.
fn worker() {
    let (start, seconds) = (first_seed(), variable("LARP_FUZZ_SECONDS"));
    let seeds = variable("LARP_FUZZ_SEEDS").unwrap_or(if seconds.is_some() { u64::MAX } else { 1000 });
    let mut reductions = variable("LARP_FUZZ_REDUCE").unwrap_or(16);
    let kept = std::env::var("LARP_FUZZ_KEEP").unwrap_or("disagree".into());
    let began = Instant::now();
    for seed in (start..start.saturating_add(seeds)).take_while(|_| seconds.is_none_or(|s| began.elapsed() < Duration::from_secs(s))) {
        let case = generate(seed);
        let judged = judge(&case);
        println!("{}", judged.record().line(seed));
        variants(&case, &judged, &mut reductions);
        if !judged.outcome.to_string().starts_with(&kept) || reductions == 0 {
            continue;
        }
        reductions -= 1;
        if let Some((name, before, after)) = keep(&case, &judged.outcome, "Found by the campaign", Some(seed)) {
            println!("KEPT\t{seed:#x}\t{name}\t{before}\t{after}");
        }
    }
}

/// One process's lines by seed.
type Lines = BTreeMap<u64, Record>;

/// The commit the campaign ran, and whether the tree had changes.
fn commit() -> String {
    let git = |args: &[&str]| {
        std::process::Command::new("git").args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let head = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    if dirty { format!("{head} (changed)") } else { head }
}

/// Where the campaign's JSON goes: `LARP_FUZZ_SUMMARY`, else `difftest/` in
/// the target directory.
fn summary_path(generator: &str, first: u64, seeds: usize) -> PathBuf {
    if let Ok(path) = std::env::var("LARP_FUZZ_SUMMARY") {
        return PathBuf::from(path);
    }
    let exe = std::env::current_exe().expect("the test binary");
    let target = exe.ancestors().nth(3).expect("the target directory").join("difftest");
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    target.join(format!("campaign-{generator}-{first:#x}-{seeds}-{when}.json"))
}

/// The search: `LARP_FUZZ_SEEDS` programs (1000) of the generator
/// `LARP_FUZZ_GEN` (`full`) from its seed `LARP_FUZZ_START` (0), or those
/// judged in `LARP_FUZZ_SECONDS`, by a process for each set of passes
/// (`LARP_FUZZ_PASSES`, a list such as `default,0,4`: by default every
/// pass, none, and each alone). The first `LARP_FUZZ_REDUCE` (16) findings
/// of each process are reduced and kept in `corpus/` (`LARP_FUZZ_KEEP`:
/// another verdict's first words than `disagree`). Prints the verdicts by
/// set of passes and the account of `census.rs`, and writes it as JSON
/// (`LARP_FUZZ_SUMMARY`, else in the target directory).
///
/// The gate of a transformation behind a switch: `LARP_FUZZ_GATE` is its
/// setting (`NAME=VALUE`, several with commas; `LARP_SHADER_OPT=<every
/// pass and the new one>` for a pass). The same seeds are judged with it
/// too, every pass on, and the test fails where a program disagrees with
/// the setting and not without it, or where no translation differs by it.
#[test]
#[ignore = "a campaign: LARP_FUZZ_SEEDS, LARP_FUZZ_START, LARP_FUZZ_SECONDS, LARP_FUZZ_GATE (difftest/README.md)"]
fn campaign() {
    const NAME: &str = "emit::difftest::fuzz::campaign";
    if std::env::var(ALONE).is_ok_and(|n| n == NAME) {
        return worker();
    }
    let all = opt::ALL.to_string();
    let passes = std::env::var("LARP_FUZZ_PASSES").unwrap_or("default,0,1,2,4,8,16,32,64".into());
    let mut sets: Vec<(String, Vec<(String, String)>)> =
        passes.split(',').map(|p| (p.to_string(), vec![("LARP_SHADER_OPT".into(), if p == "default" { all.clone() } else { p.into() })])).collect();
    let gate = std::env::var("LARP_FUZZ_GATE").ok();
    if let Some(gate) = &gate {
        // (every pass, unless the setting is of the passes itself: a new pass's bit)
        let settings = gate.split(',').map(|s| s.split_once('=').expect("LARP_FUZZ_GATE: NAME=VALUE"));
        let settings = [("LARP_SHADER_OPT".to_string(), all.clone())].into_iter().chain(settings.map(|(n, v)| (n.to_string(), v.to_string())));
        sets.push((gate.clone(), settings.collect()));
    }
    let began = Instant::now();
    let children: Vec<_> = sets
        .iter()
        .map(|(_, settings)| {
            let settings: Vec<(&str, &str)> = settings.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
            let child = child(NAME, &settings);
            std::thread::spawn(move || child.wait_with_output().expect("the test binary runs"))
        })
        .collect();
    let mut lines: Vec<Lines> = Vec::new();
    let mut metamorphic: Vec<Metamorphic> = Vec::new();
    let mut kept = BTreeSet::new();
    for ((set, _), child) in sets.iter().zip(children) {
        let out = child.join().expect("a process's output");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "the process of passes {set}:\n{}", String::from_utf8_lossy(&out.stderr));
        let fields = |l: &str| l.split('\t').map(str::to_string).collect::<Vec<_>>();
        lines.push(text.lines().filter_map(Record::parse).collect());
        let mut m = Metamorphic::default();
        text.lines().filter_map(Variant::parse).for_each(|v| m.add(&v));
        metamorphic.push(m);
        kept.extend(text.lines().filter(|l| l.starts_with("KEPT\t")).map(fields).map(|f| format!("corpus/{} (seed {}, {} statements to {})", f[2], f[1], f[3], f[4])));
    }
    let seconds = began.elapsed().as_secs_f64();
    let judged: usize = lines.iter().map(|l| l.len()).sum();
    let (name, first) = (generator().0, first_seed());
    println!("\n{judged} programs of the {name} generator from seed {first:#x} judged in {seconds:.1} s ({:.0} a second), {} sets of passes\n", judged as f64 / seconds, sets.len());
    let classes: BTreeSet<String> = lines.iter().flat_map(|l| l.values().map(|r| class_of(&r.verdict))).collect();
    let row = |name: &str, cells: Vec<String>| println!("{:>9}  {name}", cells.join(" "));
    let cells = |f: &dyn Fn(&Lines) -> usize| lines.iter().map(|l| format!("{:>7}", f(l))).collect::<Vec<_>>();
    row("passes (LARP_SHADER_OPT)", sets.iter().map(|(set, _)| format!("{:>7}", if set.len() > 7 { "gate" } else { set })).collect());
    row("programs", cells(&|l| l.len()));
    for class in &classes {
        row(class, cells(&|l| l.values().filter(|r| class_of(&r.verdict) == *class).count()));
    }
    // The translations a set of passes (or the gate's setting) changes.
    let differ = |a: &Lines, b: &Lines| a.iter().filter(|(seed, r)| b.get(seed).is_some_and(|o| o.module != r.module && r.module != "0000000000000000")).count();
    if let Some(plain) = sets.iter().position(|(set, _)| set == "0") {
        row("translations that differ from those without passes", cells(&|l| differ(l, &lines[plain])));
    }
    let seeds: BTreeSet<u64> = lines.iter().flat_map(|l| l.keys()).copied().collect();
    let made: BTreeMap<u64, census::Made> = seeds.into_iter().map(|seed| (seed, census::made(&generate(seed)))).collect();
    let accounts: Vec<Account> = lines
        .iter()
        .map(|l| {
            let mut a = Account::default();
            l.iter().for_each(|(seed, r)| a.add(*seed, r, &made[seed], &class_of(&r.verdict)));
            a
        })
        .collect();
    let names: Vec<String> = sets.iter().map(|(set, _)| set.clone()).collect();
    println!("\n{}", census::table(&names, &accounts));
    let found = |l: &Lines| l.iter().filter(|(_, r)| r.verdict.starts_with("disagree") || r.verdict.starts_with("invalid")).map(|(seed, _)| *seed).collect::<BTreeSet<u64>>();
    for ((set, _), l) in sets.iter().zip(&lines) {
        let seeds: Vec<String> = found(l).iter().take(24).map(|s| format!("{s:#x}")).collect();
        if !seeds.is_empty() {
            println!("findings with passes {set}: seeds {}", seeds.join(" "));
        }
    }
    for ((set, _), m) in sets.iter().zip(&metamorphic).filter(|(_, m)| m.all.variants > 0) {
        println!("\nmetamorphic variants with passes {set} (LARP_FUZZ_META), by transformation:\n{}", m.table());
        m.only_t.iter().take(24).for_each(|f| println!("only the variant disagrees: {f}"));
        m.refused_only_t.iter().take(8).for_each(|f| println!("only the variant is refused: {f}"));
        m.console_differs.iter().take(24).for_each(|f| println!("the console stores otherwise of the variant: {f}"));
        m.hosts_differ.iter().take(24).for_each(|f| println!("the translations store otherwise: {f}"));
    }
    kept.iter().for_each(|k| println!("kept: {k}"));
    let mut json = vec![
        ("schema", Json::str("viper.fuzz/1")),
        ("commit", Json::str(commit())),
        ("generator", Json::str(name.clone())),
        ("first_seed", Json::str(format!("{first:#x}"))),
        ("seconds", Json::Num(seconds)),
        (
            "sets",
            Json::List(
                sets.iter()
                    .zip(&accounts)
                    .zip(&metamorphic)
                    .map(|(((set, settings), a), m)| {
                        let settings = Json::Map(settings.iter().map(|(n, v)| (n.clone(), Json::str(v.clone()))).collect());
                        Json::map(vec![("name", Json::str(set.clone())), ("settings", settings), ("account", a.json()), ("metamorphic", m.json())])
                    })
                    .collect(),
            ),
        ),
        ("kept", Json::List(kept.iter().map(|k| Json::str(k.clone())).collect())),
    ];
    let gate = gate.map(|gate| {
        let (with, without) = (lines.last().expect("the gate's process"), &lines[sets.iter().position(|(set, _)| set == "default").expect("LARP_FUZZ_PASSES has default")]);
        let fired = differ(with, without);
        let new: Vec<u64> = found(with).difference(&found(without)).copied().collect();
        println!("\ngate {gate}: {} programs, {fired} translations differ by it, {} findings it adds", with.len(), new.len());
        json.push(("gate", Json::map(vec![("setting", Json::str(gate.clone())), ("translations_changed", Json::Int(fired as u64)), ("findings_added", Json::List(new.iter().map(|s| Json::str(format!("{s:#x}"))).collect()))])));
        (gate, fired, new, with.len())
    });
    let path = summary_path(&name, first, lines.first().map_or(0, |l| l.len()));
    std::fs::create_dir_all(path.parent().expect("a directory")).expect("the summary's directory");
    std::fs::write(&path, Json::map(json).text()).expect("the summary is written");
    println!("summary: {}", path.display());
    let Some((gate, fired, new, programs)) = gate else { return };
    assert!(new.is_empty(), "{gate} is rejected: seeds {new:?} disagree with it and not without it");
    assert!(fired > 0, "{gate} changed no translation of {programs} programs: nothing was tested");
}

/// Reduces `LARP_FUZZ_SEEDS` (8) programs of the generator `LARP_FUZZ_GEN`
/// from `LARP_FUZZ_START` whose verdict begins with `LARP_FUZZ_KEEP` (the
/// sign of a negated NaN), by the tree alone, then by the features first
/// (`reduce.rs` `fewer_features`): the statements left and the tests taken.
#[test]
#[ignore = "a measure: LARP_FUZZ_GEN, LARP_FUZZ_START, LARP_FUZZ_SEEDS, LARP_FUZZ_KEEP (difftest/README.md)"]
fn reductions_with_and_without_features() {
    let want = std::env::var("LARP_FUZZ_KEEP").unwrap_or(format!("known: {NEGATED_NAN}"));
    let count = variable("LARP_FUZZ_SEEDS").unwrap_or(8) as usize;
    let mut sums = [0; 5];
    for seed in (first_seed()..).filter(|&s| judge(&generate(s)).outcome.to_string().starts_with(&want)).take(count) {
        let case = generate(seed);
        let class = judge(&case).outcome.class();
        let tests = Cell::new(0);
        let mut fails = |c: &Case| {
            tests.set(tests.get() + 1);
            judge(c).outcome.class() == class
        };
        let tree = statements(&reduce(&case, TESTS, &mut fails).expect("it fails").body).len();
        let tree_tests = tests.replace(0);
        let (kept, made) = fewer_features(seed, FEATURES.len(), &mut fails);
        let both = statements(&reduce(&made, TESTS, &mut fails).expect("it fails").body).len();
        let row = [statements(&case.body).len(), tree, tree_tests, both, tests.get()];
        println!("seed {seed:#x}: {} statements; the tree alone leaves {tree} in {tree_tests} tests; {} features of {} then the tree leave {both} in {} tests", row[0], kept.names().len(), super::r#gen::features(seed).names().len(), row[4]);
        sums.iter_mut().zip(row).for_each(|(s, r)| *s += r);
    }
    println!("in all: {} statements; the tree alone {} in {} tests; the features then the tree {} in {} tests", sums[0], sums[1], sums[2], sums[3], sums[4]);
}

/// Prints the program of seed `LARP_FUZZ_START` (or of the file
/// `LARP_FUZZ_FILE` names; or its metamorphic variant `LARP_FUZZ_VARIANT`):
/// its text, its console code, its translation and its verdict.
#[test]
#[ignore = "a tool: LARP_FUZZ_START=<seed> or LARP_FUZZ_FILE=<a program as text>, LARP_FUZZ_VARIANT=<n> (difftest/README.md)"]
fn the_program_of_a_seed() {
    let case = match std::env::var("LARP_FUZZ_FILE") {
        Ok(path) => File::parse(&std::fs::read_to_string(path).expect("the file")).expect("a program").case,
        Err(_) => generate(variable("LARP_FUZZ_START").unwrap_or(0)),
    };
    let case = match variable("LARP_FUZZ_VARIANT") {
        Some(n) => {
            let (t, kinds) = metamorphic::variant(&case, n).expect("a variant");
            println!("variant {n}: {}", kinds.join(", "));
            t
        }
        None => case,
    };
    println!("{}", program(&case));
    let code = assemble(&case);
    for i in crate::gfx10::decode(&code).expect("console code") {
        println!("{:#06x}  {:<24} {:08x?}", i.offset, i.name().unwrap_or("?"), i.words);
    }
    if let Ok(Ok((module, _, wave))) = caught(|| translate_native(&native_of(code, case.wave64, case.threads))) {
        println!("wave size {wave:?}\n{}", module.text());
    }
    println!("{}", judge(&case).outcome);
}

/// Reduces the program of the file `LARP_FUZZ_FILE` names to the least
/// with its verdict's class, and keeps it in the corpus.
#[test]
#[ignore = "a tool: LARP_FUZZ_FILE=<a program as text> (difftest/README.md)"]
fn the_least_of_a_file() {
    let path = std::env::var("LARP_FUZZ_FILE").expect("LARP_FUZZ_FILE");
    let file = File::parse(&std::fs::read_to_string(&path).expect("the file")).expect("a program");
    let outcome = judge(&file.case).outcome;
    println!("{path}: {outcome}");
    let origin = format!("From {}", file.notes.first().map_or("a program written by hand", |n| n.as_str()));
    let (name, before, after) = keep(&file.case, &outcome, &origin, file.seed).expect("it has its verdict");
    println!("corpus/{name}: {before} statements to {after}");
}

/// The BLAKE3 of the DXIL `emit` makes of `native`, every retry and form included, or its
/// error.
fn emitted_digest(native: &crate::native::NativeProgram) -> String {
    let made = caught(|| {
        let p = crate::ir::build(&native.code, native.wave64, native.vgprs)?;
        let st = crate::structure::structure(&p)?;
        let res = crate::resource::track(&p, &native.layout, native.stage, Some(&st))?;
        let io = crate::io::raise(&p, native)?;
        let c = crate::dxbc::Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };
        super::super::emit(&c, native, &p, &st, &io, &res)
    });
    match made {
        Ok(Ok(shader)) => blake3::hash(&shader.dxil).to_hex().to_string(),
        Ok(Err(e)) => format!("error: {e}"),
        Err(why) => format!("panic: {why}"),
    }
}

/// A line per seed of `LARP_FUZZ_GEN` (`LARP_FUZZ_START`, `LARP_FUZZ_SEEDS`) and host (a plain
/// one, an RDNA 2 one of 64-lane waves, one of 32-lane waves): the digest of its translation
/// under the switches of this process's environment ([`emitted_digest`]). Two builds that print
/// the same lines translate these programs alike, byte for byte.
#[test]
#[ignore = "a tool: LARP_FUZZ_GEN, LARP_FUZZ_START, LARP_FUZZ_SEEDS (difftest/README.md)"]
fn the_digests_of_the_seeds() {
    use super::super::{HostModel, Options, with_options};
    let rdna2 = HostModel { amd: true, rdna2: true, max_wave: 64, ..HostModel::default() };
    let wave32 = HostModel { max_wave: 32, ..HostModel::default() };
    let hosts = [("plain", HostModel::default()), ("rdna2", rdna2), ("wave32", wave32)];
    let first = first_seed();
    for seed in first..first + variable("LARP_FUZZ_SEEDS").unwrap_or(1000) {
        let case = generate(seed);
        let native = native_of(assemble(&case), case.wave64, case.threads);
        for (name, host) in &hosts {
            let options = Options::from_vars(|v| std::env::var(v).ok(), host.clone());
            println!("{seed:#x} {name} {}", with_options(&options, || emitted_digest(&native)));
        }
    }
}

mod tests {
    use super::*;

    /// A program of the spec generator (the first `LARP_FUZZ_SEEDS`, 300) translates
    /// otherwise under MODE bits other than the title's only where it has what reads them:
    /// an output modifier (IEEE set, FLOAT_MODE 0xF0 or 0x00) or a clamp (DX10_CLAMP clear).
    /// Each but `flushed` (no f16 result with an output modifier here) changes some program.
    #[test]
    fn only_the_output_modifiers_read_the_mode_bits() {
        use super::super::mode_named;
        use super::super::r#gen::Op;
        let variants: [(&str, fn(&Op) -> bool); 4] = [("ieee", |o| o.omod != 0), ("kept", |o| o.omod != 0), ("flushed", |o| o.omod != 0), ("dx10-clear", |o| o.clamp)];
        let cases: Vec<Case> = (SPEC..SPEC + variable("LARP_FUZZ_SEEDS").unwrap_or(300)).map(generate).collect();
        let title: Vec<String> = cases.iter().map(|c| emitted_digest(&native_of(assemble(c), c.wave64, c.threads))).collect();
        for (name, reads) in variants {
            let mode = mode_named(Some(name));
            let (mut changed, mut with) = (0, 0);
            for (case, before) in cases.iter().zip(&title) {
                let native = crate::native::NativeProgram { mode, ..native_of(assemble(case), case.wave64, case.threads) };
                let differs = emitted_digest(&native) != *before;
                let has_it = has(&case.body, reads);
                assert!(!differs || has_it, "{name}: seed {:#x} translates otherwise and has nothing that reads the bits", case.seed);
                (changed, with) = (changed + usize::from(differs), with + usize::from(has_it));
            }
            println!("{name}: {changed} of the {with} programs that have one translate otherwise");
            assert!(changed > 0 || name == "flushed", "{name} changed no translation");
        }
    }

    /// A program the translation must store the console's stores of, on
    /// each of the seed's dispatches.
    fn outcome(text: &str) -> Outcome {
        judge(&File::parse(text).expect("a program").case).outcome
    }

    #[test]
    fn verdicts_are_told_apart() {
        assert_eq!(outcome("v_add_nc_u32 v4, v1, v2\nstore v4, 3"), Agree);
        assert_eq!(outcome("v_add_f32 v4, v1, v2\nstore v4, 3"), Known(DENORMALS));
        assert_eq!(outcome("repeat 5000 {\n  v_add_nc_u32 v4, v4, 1\n}\nstore v4, 3"), Agree);
        assert_eq!(outcome("while v1 & 8191 {\n  v_add_nc_u32 v4, v4, 1\n}\nstore v4, 3"), Known(LOOP_LIMIT));
        assert_eq!(outcome("v_readfirstlane_b32 s16, v1\nstore s16, 8"), Known(FIRST_LANE));
        assert_eq!(outcome("v_fma_f32 v4, 0x40000000, 0x40800000, 0x3f800000\nstore v4, 3"), Known(UNFUSED));
        assert_eq!(outcome("v_mul_f32.neg1 v4, v1, 0x3f800000\nstore v4, 3"), Known(NEGATED_NAN));
        assert_eq!(outcome("v_mul_f32.abs1 v4, v1, 0x3f800000\nv_and_b32 v4, 0x7fbfffff, v4\nstore v4, 3"), Known(DENORMALS));
        let one = |lane: &str, body: &str| outcome(&format!("seed 0x300000000\nthreads 1\nconstants 0 0 0 0\nlane {lane}\n{body}\nstore v4, 3"));
        assert_eq!(one("0x3f800000 0 0", "v_add_f32.omod1.e64 v4, v1, v1"), Known(OMOD));
        assert_eq!(one("0x80000000 0 0", "v_add_f32.omod1.e64 v4, v1, v1"), Known(OMOD));
        assert_eq!(one("0x80000001 0 0", "v_fract_f32 v4, v1"), Known(FRACT));
        assert_eq!(one("0 0 0", "v_fma_mix_f32.hi4.sel4 v4, 0, 0, 0x40000000"), Known(HIGH_CONSTANT));
        assert_eq!(one("0x7f800001 0 0", "v_min_f32 v4, v1, v1"), Known(TWO_NANS));
        assert_eq!(one("0x80000000 0 0", "v_med3_f32 v4, v1, 0, 0"), Known(ZEROS));
        assert_eq!(one("0x7fc00001 0x7fc00002 0x7fc00003", "v_med3_f32 v4, v1, v2, v3"), Known(NAN_BITS));
        assert_eq!(one("0 0x3c00 0", "v_fma_mix_f32.hi2 v4, 1, v2, 0"), Known(DENORMALS));
        assert_eq!(one("0 0 0", "v_cvt_f32_f16.e64 v4, 0x3f000000"), Agree);
        assert_eq!(class_of("disagree: stores: thread 1: a, b"), "disagree: stores");
        assert_eq!(class_of("known: a: b"), "known: a: b");
        assert_eq!(class_of(&Disagree(NO_FIRST_LANE, "thread 3 stores 0x1 in v1".into()).to_string()), format!("disagree: {NO_FIRST_LANE}"));
        assert_eq!(class_of("disagree: module: %127 in b4 has no value from b3 (dispatch 0, host waves of 1)"), "disagree: module: %N in bN has no value from bN");
    }

    /// A conditional branch to the next instruction (finding F1) is no branch: what a join
    /// behind it holds comes over one edge, not two.
    #[test]
    fn a_branch_to_the_next_instruction_is_no_branch() {
        for text in [
            "if v_cmp_nlt_f32 0, v1 {\n  v_add_nc_u32 v6, 0, 0\n  branch s_cmp_le_i32 0, s1 {\n  }\n}\nstore v6, 5",
            "branch s_cmp_eq_u32 s0, 0 {\n  v_add_nc_u32 v4, v1, 1\n  branch s_cmp_le_i32 0, s1 {\n  }\n}\nstore v4, 3",
            "while v1 & 3 {\n  v_add_nc_u32 v4, v4, v2\n  if v_cmp_lt_u32 v2, v3 {\n    v_add_nc_u32 v4, v4, 1\n    branch s_cmp_eq_u32 s0, s1 {\n    }\n  }\n}\nstore v4, 3",
        ] {
            assert!(matches!(outcome(text), Agree | Known(DENORMALS)), "{text}\n{}", outcome(text));
        }
    }

    /// A value without a translation that a partial write keeps a part of (finding F3) is
    /// not zero: the program is refused where that part is stored, and translated where
    /// nothing reads it.
    #[test]
    fn what_a_partial_write_keeps_is_not_zero() {
        const LOST: &str = "s_sub_i32 s18, 0, 0\ns_addc_u32 s17, 1, 0\n";
        for read in [
            "v_mov_b32 v1, s17\nmask v_cmp_ne_u32 v2, 0 {\n  v_mov_b32 v1, 5\n}\nstore v1, 0",
            "v_mov_b32 v1, s17\nv_cvt_f16_f32 v1, v2\nstore v1, 0",
            "v_mov_b32 v1, s17\nmask v_cmp_ne_u32 v2, 0 {\n  v_mov_b32 v1, 5\n}\nmask v_cmp_ne_u32 v3, 0 {\n  v_add_nc_u32 v4, v1, 1\n  store v4, 0\n}",
            "branch s_cmp_eq_u32 s0, 0 {\n  v_mov_b32 v1, s17\n} else {\n  v_mov_b32 v1, 5\n}\nmask v_cmp_ne_u32 v2, 0 {\n  v_mov_b32 v1, 0\n}\nstore v1, 0",
        ] {
            assert_eq!(outcome(&format!("{LOST}{read}")), Refused("the carry of a scalar operation".into()), "{read}");
        }
        for unread in [
            "v_mov_b32 v1, s17\nmask v_cmp_ne_u32 v2, 0 {\n  v_mov_b32 v1, 5\n  store v1, 0\n}",
            "v_mov_b32 v1, s17\nmask v_cmp_ne_u32 v2, 0 {\n  v_mov_b32 v1, 5\n  if v_cmp_ne_u32 v3, 0 {\n    v_add_nc_u32 v4, v1, 1\n    store v4, 0\n  }\n}",
            "v_mov_b32 v1, s17\nv_cvt_f16_f32 v1, v2\nv_cvt_f32_f16 v4, v1\nstore v4, 0",
            "v_mov_b32 v1, s17\nv_cvt_f16_f32 v1, v2\nv_and_b32 v4, 65535, v1\nstore v4, 0",
            "v_mov_b32 v1, s17\nmask v_cmp_ne_u32 v2, 0 {\n  v_mov_b32 v1, 5\n}\nv_mov_b32 v1, v3\nstore v1, 0",
        ] {
            let now = outcome(&format!("{LOST}{unread}"));
            assert!(matches!(now, Agree | Known(DENORMALS)), "{unread}\n{now}");
        }
    }

    /// A first-lane read with no lane in EXEC reads lane 0 (finding F2). Where every lane
    /// runs the block the translation reads it too; where lane 0 may have gone another way
    /// the read is good for the lanes of EXEC alone, and a program that reads it elsewhere
    /// is refused.
    #[test]
    fn a_first_lane_read_of_no_lane_is_of_lane_0() {
        const ELSEWHERE: &str = "a first-lane read of no lane where lane 0 may be elsewhere";
        let here = "mask v_cmp_ne_u32 v1, v1 {\n  v_readfirstlane_b32 s16, v2\n}\nv_mov_b32 v4, s16\nstore v4, 3";
        assert_eq!(outcome(here), Known(FIRST_LANE));
        for read in [
            "if v_cmp_ne_u32 v1, 0 {\n  mask v_cmp_ne_u32 v2, v2 {\n    v_readfirstlane_b32 s16, v3\n  }\n  v_mov_b32 v4, s16\n}\nstore v4, 3",
            "while v1 & 1 {\n  mask v_cmp_ne_u32 v2, 0 {\n    v_readfirstlane_b32 s16, v3\n    s_add_u32 s17, s16, 1\n  }\n  v_mov_b32 v4, s17\n}\nstore v4, 3",
            "loop v1 & 3 {\n  mask v_cmp_gt_u32 s16, v2 {\n    v_readfirstlane_b32 s16, v3\n    v_max_i32 v5, 0, 1\n  }\n}\nstore v5, 4",
        ] {
            assert_eq!(outcome(read), Refused(ELSEWHERE.into()), "{read}");
        }
        for unread in [
            "if v_cmp_ne_u32 v1, 0 {\n  mask v_cmp_ne_u32 v2, 0 {\n    v_readfirstlane_b32 s16, v3\n    v_mov_b32 v4, s16\n  }\n}\nstore v4, 3",
            "if v_cmp_ne_u32 v1, 0 {\n  mask v_cmp_ne_u32 v2, 0 {\n    v_readfirstlane_b32 s16, v3\n    s_add_u32 s17, s16, 1\n    v_mov_b32 v4, s17\n  }\n}\nstore v4, 3",
            "if v_cmp_ne_u32 v1, 0 {\n  v_readfirstlane_b32 s16, v3\n  v_mov_b32 v4, s16\n}\nstore v4, 3",
        ] {
            let now = outcome(unread);
            assert!(matches!(now, Agree | Known(FIRST_LANE | DENORMALS)), "{unread}\n{now}");
        }
    }

    /// The static count of finding W1 (`scalar.rs` `escapes`) on the corpus: one scalar in
    /// each program that stores a scalar the wave wrote where only some lanes ran, none in
    /// any other. VCC behind a loop lanes leave (`known-a3883824.txt`) is a lane mask, which
    /// the count leaves out.
    #[test]
    fn the_scalars_read_outside_their_lanes_are_counted() {
        for (name, file) in corpus() {
            let case = &file.case;
            let native = native_of(assemble(case), case.wave64, case.threads);
            let p = crate::ir::build(&native.code, native.wave64, native.vgprs).expect("a program");
            let st = crate::structure::structure(&p).expect("its structure");
            let res = crate::resource::track(&p, &native.layout, native.stage, Some(&st)).expect("its resources");
            let classes = super::super::super::scalar::classes(&p, &st, &res, &native.layout);
            let counted = super::super::super::scalar::counts(&p, &st, &res, &classes).scalar_escapes;
            let wave = ["known-6ea0914c.txt", "known-dd3d91df.txt"].contains(&name.as_str());
            assert_eq!(counted, u32::from(wave), "corpus/{name}");
        }
    }

    /// The comparison does see a difference: of a console run on other
    /// constants than the translation's.
    #[test]
    fn a_difference_is_seen() {
        let case = File::parse("v_add_nc_u32 v4, s0, v2\nstore v4, 3").expect("a program").case;
        let input = &inputs(&case)[2];
        let (mut got, want) = (world(input), world(input));
        got.output[4 * (3 * THREADS as usize + 5)] ^= 1;
        let text = difference(input, &got, &want, 32, 2);
        assert!(text.starts_with("thread 5 stores 0xdeadbeee in v4, the console 0xdeadbeef (v1..v3 = 0x"), "{text}");
    }
}
