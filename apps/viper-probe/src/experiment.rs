//! `viper-probe experiment`: a design run on the measurement session. Every kernel is
//! compiled (and checked by RGA when given), every variant validated against its CPU
//! reference, warmed, then timed in interleaved rounds with the reference kernel until
//! its stopping rule says enough; the records go to `records.jsonl`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::bench::{Bench, Binding, Shape};
use crate::cli;
use crate::dxc::Dxc;
use crate::gpu::Pipeline;
use crate::lab::analysis::{self, Outcome};
use crate::lab::design::{self, Design, Planned, kernel_name};
use crate::lab::isa::{self, Listing, Verdict};
use crate::lab::json::Json;
use crate::lab::kernels::{self, Kernel, SENTINEL, Workload, ZERO};
use crate::lab::plan::{self, Item};
use crate::lab::record::{self, Fields, Run, Session, Status, num, text};
use crate::lab::rga::{Compiled, Rga};
use crate::lab::spec::{MAX_BLOCK_MS, Mode, Spec};
use crate::lab::stats::{self, Progress, Stopping};
use crate::lab::translator;
use crate::lab::{builtin, out_dir};

/// The reference kernel's groups and iterations: about 2 ms a dispatch on an RX 6700 XT
/// (2560 groups of 256 threads, 64 multiply-adds a thread an iteration).
pub(crate) const REFERENCE: (u32, u32) = (2560, 256);
pub(crate) const REFERENCE_SMOKE: (u32, u32) = (2, 4);

/// A kernel compiled, and its listing where RGA ran.
struct Built {
    pipeline: Pipeline,
    listing: Option<Listing>,
}

/// What a timed item needs on the GPU.
struct Ready {
    kernel: usize,
    input: ID3D12Resource,
    output: ID3D12Resource,
    constants: [u32; 4],
    groups: u32,
    shape: Shape,
    dispatches: u32,
    idle_ms: u32,
    block: u32,
}

/// How a variant is dispatched.
struct Dispatch {
    kernel: usize,
    groups: u32,
    iterations: u32,
    shape: Shape,
    idle_ms: u32,
}

struct Lab {
    bench: Bench,
    dxc: Dxc,
    rga: Option<Rga>,
    out: PathBuf,
    built: Vec<Result<Built, String>>,
    inputs: HashMap<String, (Vec<u32>, ID3D12Resource)>,
    /// By translator form: what its translated module holds, as counters and settings.
    translations: HashMap<String, (Vec<(String, f64)>, Fields)>,
}

fn write(path: &Path, text: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn shape(mode: Mode, dispatch: bool) -> Result<Shape, String> {
    match (mode, dispatch) {
        (_, false) => Ok(Shape::Stamps),
        (Mode::Isolated, true) => Ok(Shape::Isolated),
        (Mode::Chained { n, barrier }, true) => Ok(Shape::Chained { n, barrier }),
        (Mode::Restored { .. }, true) => Err("restored:N requires a replay package".to_owned()),
        (Mode::ShaderClock, true) => Err(
            "shader-clock needs AMD GPU Services' clock intrinsics, which this tool does not load (docs/viper/lab/laboratoire-gpu.md)"
                .to_owned(),
        ),
    }
}

fn binding<'a>(built: &'a [Result<Built, String>], r: &'a Ready) -> Result<Binding<'a>, String> {
    let Ok(kernel) = &built[r.kernel] else {
        return Err("the kernel was not built".to_owned());
    };
    Ok(Binding {
        pipeline: &kernel.pipeline,
        input: &r.input,
        output: &r.output,
        constants: r.constants,
        groups: [r.groups, 1, 1],
    })
}

pub fn run(args: &cli::Experiment) -> Result<(), String> {
    let mut spec = builtin::load(&args.spec, args.smoke)?;
    if let Some(seed) = args.seed {
        spec.rounds.seed = seed;
    }
    let out = args.out.clone().unwrap_or_else(|| out_dir(&spec.name));
    let design = design::design(spec)?;
    design.write(&out)?;
    let started = (now_unix(), Instant::now());
    let dxc = Dxc::find()?;
    println!("dxc: {} ({})", dxc.version, dxc.path.display());
    let bench = Bench::open(args.adapter)?;
    println!("adapter: {}", bench.adapter.line());
    if args.clock == "dev-stable" {
        bench.stable_power()?;
    }
    let rga = (args.rga.clone()).map(|exe| Rga::new(exe, &args.asic, args.amdxc.clone()));
    let mut lab = Lab {
        bench,
        dxc,
        rga,
        out,
        built: Vec::new(),
        inputs: HashMap::new(),
        translations: HashMap::new(),
    };
    let result = lab.experiment(&design, args, started);
    if lab.bench.lost {
        // (what the GPU may still be using is never released)
        std::mem::forget(std::mem::take(&mut lab.built));
        std::mem::forget(std::mem::take(&mut lab.inputs));
    }
    result
}

impl Lab {
    fn experiment(
        &mut self,
        design: &Design,
        args: &cli::Experiment,
        started: (u64, Instant),
    ) -> Result<(), String> {
        let spec = &design.spec;
        self.built = (design.kernels.iter().enumerate())
            .map(|(n, k)| self.build(k, &kernel_name(n), true))
            .collect();
        let (reference, reference_ready) = self.reference(spec, args.smoke)?;
        let mut outcomes = Vec::new();
        let mut readies = Vec::new();
        for p in &design.planned {
            let (outcome, ready) = self.prepare(spec, p)?;
            println!("{}", prepared_line(&outcome));
            outcomes.push(outcome);
            readies.push(ready);
        }
        self.warm_session(&reference_ready, spec.warmup.ms)?;
        let mut items: Vec<(Ready, usize)> = Vec::new();
        for (n, ready) in readies.into_iter().enumerate() {
            let Some(mut ready) = ready else { continue };
            if let Err(why) = self.size(&mut ready, spec) {
                outcomes[n].refuse(Status::Refused, why);
                continue;
            }
            self.warm(&ready, spec.warmup.runs)?;
            items.push((ready, n));
        }
        let mut reference_ready = reference_ready;
        self.size(&mut reference_ready, spec)?;
        let conditions = self.conditions(args);
        let clock = (self.bench.frequency, self.bench.qpc_frequency);
        let (mut runs, mut log) = (Vec::new(), String::new());
        for repetition in 0..spec.repetitions {
            let mut taken = outcomes.clone();
            let mut taken_reference = reference.clone();
            let ends = self.rounds(
                spec,
                repetition,
                (&items, &reference_ready),
                (&mut taken, &mut taken_reference),
                &mut log,
            )?;
            let deviations = analysis::deviations(&taken_reference);
            let record = |(n, o): (usize, &Outcome)| {
                analysis::record(spec, o, &deviations, repetition, n, clock)
            };
            let made: Vec<Run> = taken.iter().enumerate().map(record).collect();
            runs.extend(analysis::fits(spec, &made, &taken, repetition));
            runs.extend(made);
            taken_reference.counter("rounds", f64::from(ends));
            let unscreened = BTreeMap::new();
            let n = taken.len();
            runs.push(analysis::record(
                spec,
                &taken_reference,
                &unscreened,
                repetition,
                n,
                clock,
            ));
        }
        let session = Session {
            provenance: record::provenance(started.0, started.1.elapsed().as_secs_f64()),
            host: record::host(
                &self.bench.adapter.name,
                self.bench.adapter.driver.as_deref(),
            ),
            toolchain: self.toolchain(),
            conditions,
        };
        self.finish(&runs, &session, &log)
    }

    /// The kernel's HLSL compiled as `kernels/<name>.dxil` with its root signature beside
    /// it, its pipeline, and its listing where RGA is given and `checked`.
    fn build(&self, kernel: &Kernel, name: &str, checked: bool) -> Result<Built, String> {
        let dir = self.out.join("kernels");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let source = dir.join(format!("{name}.hlsl"));
        write(&source, &kernel.source)?;
        let blob = dir.join(format!("{name}.dxil"));
        let dxil =
            (self.dxc).compile_with(&source, "main", &kernel.profile, &[], &kernel.args, &blob)?;
        let pipeline = Pipeline::new(&self.bench.host, &dxil, 0)?;
        let rootsig = blob.with_extension("rootsig");
        write(&rootsig, &pipeline.root_bytes)?;
        let Some(rga) = self.rga.as_ref().filter(|_| checked) else {
            return Ok(Built {
                pipeline,
                listing: None,
            });
        };
        let outcome = rga.compile(&blob, &rootsig, &self.out.join("verify").join(name))?;
        match outcome.compiled {
            Compiled::Yes => Ok(Built {
                pipeline,
                listing: Some(outcome.listing),
            }),
            Compiled::Refused(said) => Err(format!("RGA refused it: {said}")),
            Compiled::NoOutput(what) => Err(format!("RGA left {what}")),
        }
    }

    /// The reference kernel of every round (L1), ready.
    fn reference(&mut self, spec: &Spec, smoke: bool) -> Result<(Outcome, Ready), String> {
        let params = kernels::reference();
        let w = kernels::workload("valu", &params)?;
        let built = self.build(&w.kernel(), "reference", false)?;
        self.built.push(Ok(built));
        let (groups, iterations) = if smoke { REFERENCE_SMOKE } else { REFERENCE };
        let mut o = Outcome::new("reference", "reference", &params, None);
        o.params.insert("groups".to_owned(), num(groups));
        o.params.insert("iterations".to_owned(), num(iterations));
        let d = Dispatch {
            kernel: self.built.len() - 1,
            groups,
            iterations,
            shape: Shape::Chained {
                n: 1,
                barrier: false,
            },
            idle_ms: 0,
        };
        match self.ready(spec, w.as_ref(), &d, &mut o)? {
            Some(ready) => Ok((o, ready)),
            None => Err(format!(
                "the reference kernel: {}",
                o.reason.unwrap_or_default()
            )),
        }
    }

    /// The variant made ready to time, or its outcome says why not.
    fn prepare(&mut self, spec: &Spec, p: &Planned) -> Result<(Outcome, Option<Ready>), String> {
        let v = &p.variant;
        let mut o = Outcome::new(&v.name, &v.series, &v.params, v.work);
        let w = match &p.workload {
            Ok(w) => w.as_ref(),
            Err(why) => {
                o.refuse(Status::Refused, why.clone());
                return Ok((o, None));
            }
        };
        let shape = match p.mode.clone().and_then(|m| shape(m, p.dispatch)) {
            Ok(shape) => shape,
            Err(why) => {
                o.refuse(Status::Refused, why);
                return Ok((o, None));
            }
        };
        let kernel = p.kernel.unwrap_or_default();
        o.settings = (w.settings().into_iter())
            .map(|(k, v)| (k.to_owned(), text(&v)))
            .chain([("kernel".to_owned(), text(&kernel_name(kernel)))])
            .collect();
        let mode = p.mode.as_ref().map_or(String::new(), |m| m.name());
        o.conditions.insert("mode".to_owned(), text(&mode));
        if let Some(form) = w.translation() {
            let (counters, settings) = self.translation(form);
            o.counters.extend(counters);
            o.settings.extend(settings);
        }
        let d = Dispatch {
            kernel,
            groups: p.groups,
            iterations: p.iterations,
            shape,
            idle_ms: p.idle_ms,
        };
        let ready = self.ready(spec, w, &d, &mut o)?;
        Ok((o, ready))
    }

    /// The translator's own module for `form` (`lab::translator`), once a form: written as
    /// `kernels/translator-<form>.dxil` with its root signature, made a pipeline on the
    /// adapter, and read by RGA where it is given. What fails is said, not fatal: the
    /// HLSL form is timed either way.
    fn translation(&mut self, form: &str) -> (Vec<(String, f64)>, Fields) {
        if let Some(known) = self.translations.get(form) {
            return known.clone();
        }
        let mut counters = Vec::new();
        let mut settings = Fields::new();
        match self.translate(form, &mut counters) {
            Ok(digest) => settings.insert("translator.settings_digest".to_owned(), text(&digest)),
            Err(why) => settings.insert("translator.refused".to_owned(), text(&why)),
        };
        self.translations
            .insert(form.to_owned(), (counters.clone(), settings.clone()));
        (counters, settings)
    }

    fn translate(&self, form: &str, counters: &mut Vec<(String, f64)>) -> Result<String, String> {
        let t = translator::translate(form)?;
        counters.extend(t.counts.iter().cloned());
        let name = format!("translator-{form}");
        let dir = self.out.join("kernels");
        let blob = dir.join(format!("{name}.dxil"));
        write(&blob, &t.shader.dxil)?;
        write(&dir.join(format!("{name}.settings.txt")), &t.settings)?;
        let pipeline = Pipeline::translated(&self.bench.host, &t.shader);
        counters.push((
            "translator.pipeline".to_owned(),
            f64::from(u8::from(pipeline.is_ok())),
        ));
        let pipeline = pipeline?;
        let rootsig = blob.with_extension("rootsig");
        write(&rootsig, &pipeline.root_bytes)?;
        let Some(rga) = &self.rga else {
            return Ok(t.digest);
        };
        let outcome = rga.compile(&blob, &rootsig, &self.out.join("verify").join(&name))?;
        if outcome.compiled != Compiled::Yes {
            return Err(format!(
                "RGA on the translator's module: {:?}",
                outcome.compiled
            ));
        }
        let observe = kernels::workload("forms", &Default::default())?.observe();
        let found = isa::counters(&outcome.listing, &observe)
            .into_iter()
            .chain(isa::totals(&outcome.listing, &observe));
        counters.extend(found.map(|(k, v)| (format!("translator.{k}"), v)));
        Ok(t.digest)
    }

    fn input(&mut self, w: &dyn Workload) -> Result<(), String> {
        let key = w.input_key();
        if self.inputs.contains_key(&key) {
            return Ok(());
        }
        let data = w.input();
        let buffer = self.bench.upload(&data)?;
        self.inputs.insert(key, (data, buffer));
        Ok(())
    }

    /// Its machine code checked, its input and output made, one reduced dispatch held
    /// against the CPU reference: the item ready to time, or `None` and why in `o`.
    fn ready(
        &mut self,
        spec: &Spec,
        w: &dyn Workload,
        d: &Dispatch,
        o: &mut Outcome,
    ) -> Result<Option<Ready>, String> {
        o.conditions.insert("cache".to_owned(), text("warm"));
        let listing = match &self.built[d.kernel] {
            Ok(built) => built.listing.as_ref(),
            Err(why) => {
                o.refuse(Status::Refused, why.clone());
                return Ok(None);
            }
        };
        if let Some(listing) = listing {
            for (key, value) in isa::counters(listing, &w.observe()) {
                o.counter(&key, value);
            }
            let verdict = isa::judge(listing, &w.rules());
            o.counter("isa.pass", f64::from(u8::from(verdict == Verdict::Pass)));
            if let Verdict::Fail(why) = verdict {
                o.refuse(Status::Refused, format!("its machine code: {why}"));
                return Ok(None);
            }
        }
        self.input(w)?;
        let dispatches = match d.shape {
            Shape::Chained { n, .. } => n,
            _ => 1,
        };
        o.threads = u64::from(d.groups * w.kernel().group);
        o.ops = w.ops();
        o.conditions
            .insert("dispatches_per_sample".to_owned(), num(dispatches));
        let ready = Ready {
            kernel: d.kernel,
            input: self.inputs[&w.input_key()].1.clone(),
            output: self.bench.output(w.out_dwords(d.groups))?,
            constants: [d.iterations, ZERO, SENTINEL, w.param()],
            groups: d.groups,
            shape: d.shape,
            dispatches,
            idle_ms: d.idle_ms,
            block: 1,
        };
        if d.shape == Shape::Stamps {
            return Ok(Some(ready));
        }
        if let Err(why) = self.check(spec, w, &ready, o) {
            o.refuse(Status::Failed, why);
            return Ok(None);
        }
        Ok(Some(ready))
    }

    /// One reduced dispatch of `r`'s pipeline held against the CPU reference, its
    /// compute invocations counted.
    fn check(
        &mut self,
        spec: &Spec,
        w: &dyn Workload,
        r: &Ready,
        o: &mut Outcome,
    ) -> Result<(), String> {
        let groups = spec.validate.groups.min(r.groups);
        let iterations = spec.validate.iterations;
        let mut b = binding(&self.built, r)?;
        b.constants[0] = iterations;
        b.groups = [groups, 1, 1];
        let (got, invocations) = self.bench.validate(&b, w.out_dwords(groups))?;
        o.counter("cs_invocations", invocations as f64);
        let threads = u64::from(groups * w.kernel().group);
        if invocations != 0 && invocations != threads {
            return Err(format!(
                "{invocations} compute invocations for {threads} threads"
            ));
        }
        let (data, _) = &self.inputs[&w.input_key()];
        w.check()
            .compare(&w.expected(data, iterations, groups), &got)
    }

    /// The samples a list holds: as many as fit in the spec's budget at the time of one
    /// sample alone; an error where one sample passes what a list may take.
    fn size(&mut self, r: &mut Ready, spec: &Spec) -> Result<(), String> {
        let b = binding(&self.built, r)?;
        let ns = self.bench.measure(&b, r.shape, 1)?[0];
        if ns > MAX_BLOCK_MS * 1e6 {
            return Err(format!(
                "a sample takes {:.0} ms, past the {MAX_BLOCK_MS} ms a command list may take",
                ns / 1e6
            ));
        }
        r.block = plan::block(ns, spec.rounds.block_ms, spec.rounds.max_block);
        Ok(())
    }

    /// Dispatches thrown away, one list each.
    fn warm(&mut self, r: &Ready, runs: u32) -> Result<(), String> {
        if r.shape == Shape::Stamps {
            return Ok(());
        }
        let b = binding(&self.built, r)?;
        for _ in 0..runs.max(1) {
            self.bench.warm(&b, 1)?;
        }
        Ok(())
    }

    /// The reference kernel for `ms` milliseconds: the clocks settle before anything is
    /// timed.
    fn warm_session(&mut self, r: &Ready, ms: f64) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs_f64(ms / 1e3);
        loop {
            self.warm(r, 1)?;
            if Instant::now() >= until {
                return Ok(());
            }
        }
    }

    /// One block of `r`'s samples into `o`, in nanoseconds a dispatch; its wall time.
    fn block(&mut self, r: &Ready, o: &mut Outcome, round: u32) -> Result<f64, String> {
        if r.idle_ms > 0 {
            std::thread::sleep(Duration::from_millis(u64::from(r.idle_ms)));
        }
        if let Ok(pair) = self.bench.calibration() {
            o.calibrations.push(pair);
        }
        let b = binding(&self.built, r)?;
        let begun = Instant::now();
        let samples = self.bench.measure(&b, r.shape, r.block)?;
        for ns in samples {
            o.samples.push(ns / f64::from(r.dispatches));
            o.rounds.push(round);
        }
        Ok(begun.elapsed().as_secs_f64())
    }

    /// The rounds of one repetition, until every variant's rule stops it or the rounds
    /// run out: how many rounds there were.
    fn rounds(
        &mut self,
        spec: &Spec,
        repetition: u32,
        (items, reference): (&[(Ready, usize)], &Ready),
        (outcomes, reference_outcome): (&mut [Outcome], &mut Outcome),
        log: &mut String,
    ) -> Result<u32, String> {
        let mut stopping: Vec<Stopping> = items.iter().map(|_| Stopping::new(spec.stop)).collect();
        let mut active: Vec<usize> = (0..items.len()).collect();
        let mut round = 0;
        while !active.is_empty() && round < spec.rounds.max_rounds {
            let order = plan::round(spec.rounds.seed, repetition, round, &active);
            let names: Vec<String> = (order.iter())
                .map(|item| match item {
                    Item::Reference => "reference".to_owned(),
                    Item::Variant(i) => items[*i].1.to_string(),
                })
                .collect();
            *log += &format!(
                "repetition {repetition} round {round}: {}\n",
                names.join(" ")
            );
            for item in order {
                let Item::Variant(i) = item else {
                    self.block(reference, reference_outcome, round)?;
                    continue;
                };
                let (ready, n) = &items[i];
                let before = outcomes[*n].samples.len();
                let wall = self.block(ready, &mut outcomes[*n], round)?;
                for &ns in &outcomes[*n].samples[before..] {
                    stopping[i].push(ns);
                }
                stopping[i].elapse(wall);
            }
            active.retain(|&i| stopping[i].progress() == Progress::Running);
            round += 1;
        }
        for (i, (ready, n)) in items.iter().enumerate() {
            let o = &mut outcomes[*n];
            o.counter("rounds", f64::from(round));
            o.counter("block", f64::from(ready.block));
            if stopping[i].progress() == Progress::Converged {
                continue;
            }
            let noise = stats::noise(&stopping[i].samples);
            o.refuse(
                Status::Timeout,
                format!(
                    "noise {:.2} % still over {:.2} % when it stopped; samples kept",
                    100.0 * noise,
                    100.0 * spec.stop.noise
                ),
            );
        }
        Ok(round)
    }

    fn conditions(&self, args: &cli::Experiment) -> Fields {
        let (gpu, cpu) = self.bench.calibration().unwrap_or_default();
        let mut c = Fields::from([
            ("clocks".to_owned(), text(&args.clock)),
            ("timestamp_hz".to_owned(), num(self.bench.frequency as f64)),
            ("qpc_hz".to_owned(), num(self.bench.qpc_frequency as f64)),
            (
                "calibration".to_owned(),
                Json::List(vec![num(gpu as f64), num(cpu as f64)]),
            ),
            (
                "software_adapter".to_owned(),
                Json::Bool(self.bench.adapter.software),
            ),
            ("smoke".to_owned(), Json::Bool(args.smoke)),
            ("adapter".to_owned(), text(&self.bench.adapter.line())),
        ]);
        c.extend(args.conditions.iter().map(|(k, v)| (k.clone(), text(v))));
        c
    }

    fn toolchain(&self) -> BTreeMap<String, String> {
        let mut t = BTreeMap::from([
            ("dxc".to_owned(), self.dxc.version.clone()),
            (
                "viper-probe".to_owned(),
                env!("CARGO_PKG_VERSION").to_owned(),
            ),
        ]);
        let Some(rga) = &self.rga else { return t };
        t.insert("rga".to_owned(), rga.version.clone());
        t.insert("rga_asic".to_owned(), rga.asic.clone());
        if let Some(dll) = rga.amdxc.as_ref().and_then(|p| std::fs::read(p).ok()) {
            t.insert("amdxc".to_owned(), record::fingerprint(&dll));
        }
        t
    }

    /// `records.jsonl`, `summary.txt` and `rounds.txt` in the output folder.
    fn finish(&self, runs: &[Run], session: &Session, rounds: &str) -> Result<(), String> {
        let lines: String = runs.iter().map(|r| r.line(session) + "\n").collect();
        write(&self.out.join("records.jsonl"), lines)?;
        let summary: String = runs.iter().map(|r| analysis::line(r) + "\n").collect();
        write(&self.out.join("summary.txt"), &summary)?;
        write(&self.out.join("rounds.txt"), rounds)?;
        print!("{summary}");
        let path = self.out.join("records.jsonl");
        println!("{} records written to {}", runs.len(), path.display());
        Ok(())
    }
}

fn prepared_line(o: &Outcome) -> String {
    match &o.reason {
        Some(why) => format!("{}: {}: {why}", o.name, record::word(o.status)),
        None => format!("{}: ready", o.name),
    }
}
