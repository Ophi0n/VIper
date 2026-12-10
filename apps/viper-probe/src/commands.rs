//! The commands: files in, `gpu` runs, lines and files out. Every failure is a message
//! and a non-zero exit, never a panic.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use larp_shader::emit::host::Host;

use crate::cli::{self, Choice, Command};
use crate::dxc::Dxc;
use crate::gpu::{self, Dispatch, Pipeline};
use crate::layout::{self, Outcome, Variant};
use crate::semantic::{self, Probe, Ran, Row};
use crate::text::{self, Adapter, json, json_list, json_object};

pub fn run(command: Command) -> Result<(), crate::RunError> {
    let result = match command {
        Command::Adapters => {
            gpu::list().map(|lines| lines.iter().for_each(|line| println!("{line}")))
        }
        Command::Run(args) => run_probe(&args),
        Command::RunDxil(args) => run_dxil(&args),
        Command::WaveLayout(args) => wave_layout(&args),
        Command::Semantic(args) => run_semantic(&args),
        Command::CheckPackage { package } => return crate::check_package(&package),
        Command::Replay(args) => return crate::replay::run(&args),
        Command::Experiment(args) => crate::experiment::run(&args),
        Command::Experiments => {
            crate::lab::builtin::names()
                .iter()
                .for_each(|n| println!("{n}"));
            Ok(())
        }
    };
    result.map_err(Into::into)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// `path` with `suffix` after its whole name.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn open(choice: Choice) -> Result<(Host, Adapter), String> {
    let (host, adapter) = gpu::open(choice)?;
    println!("adapter: {}", adapter.line());
    Ok((host, adapter))
}

fn compiler() -> Result<Dxc, String> {
    let dxc = Dxc::find()?;
    println!("dxc: {} ({})", dxc.version, dxc.path.display());
    Ok(dxc)
}

fn run_probe(args: &cli::Run) -> Result<(), String> {
    let dxc = compiler()?;
    let (host, adapter) = open(args.adapter)?;
    let blob = match &args.out {
        Some(out) => beside(out, ".dxil"),
        None => std::env::temp_dir().join(format!("viper-probe-{}.dxil", std::process::id())),
    };
    let dxil = dxc.compile(
        &args.probe,
        &args.entry,
        &args.profile,
        &args.defines,
        &blob,
    )?;
    let pipeline = Pipeline::new(&host, &dxil, 0)?;
    let input = match &args.input {
        Some(path) => text::dwords(&text::decode(&read(path)?))
            .map_err(|e| format!("{}: {e}", path.display()))?,
        None => Vec::new(),
    };
    let stored = gpu::run(
        &host,
        &pipeline,
        &input,
        args.out_dwords,
        &[Dispatch {
            constants: args.constants,
            groups: args.groups,
        }],
    )?
    .remove(0);
    let rows = text::rows(&stored, args.row);
    let Some(out) = &args.out else {
        print!("{rows}");
        return Ok(());
    };
    let hex = |dwords: &[u32]| json_list(dwords.iter().map(|d| json(&format!("{d:08x}"))));
    let record = json_object(&[
        ("adapter", adapter.json()),
        ("dxc", json(&dxc.version)),
        ("probe", json(&args.probe.to_string_lossy())),
        ("profile", json(&args.profile)),
        ("entry", json(&args.entry)),
        (
            "defines",
            json_list(
                args.defines
                    .iter()
                    .map(|(name, value)| json(&format!("{name}={value}"))),
            ),
        ),
        ("groups", json_list(args.groups.map(|n| n.to_string()))),
        ("constants", hex(&args.constants)),
        ("rows", json_list(stored.chunks(args.row.max(1)).map(hex))),
    ]);
    write(out, rows)?;
    write(&beside(out, ".json"), record + "\n")?;
    write(&blob.with_extension("rootsig"), &pipeline.root_bytes)?;
    println!(
        "{} dwords written to {}; the compiled shader is {}",
        stored.len(),
        out.display(),
        blob.display()
    );
    Ok(())
}

fn run_dxil(args: &cli::RunDxil) -> Result<(), String> {
    let container = read(&args.container)?;
    let cases = text::cases(&text::decode(&read(&args.cases)?))
        .map_err(|e| format!("{}: {e}", args.cases.display()))?;
    let (host, adapter) = open(args.adapter)?;
    let pipeline = Pipeline::new(&host, &container, larp_shader::emit::ROOT_CBV_SPACE)?;
    let (mut rows, mut verdicts) = (String::new(), Vec::new());
    for (n, case) in cases.iter().enumerate() {
        let stored = run_case(&host, &pipeline, case)?;
        let verdict = case.stored(&stored);
        println!(
            "case {n}: {}",
            verdict.as_ref().map_or_else(
                |why| format!("DIFFERS: {why}"),
                |()| "stores what the console stores".to_owned()
            )
        );
        rows += &text::rows(&stored, 64);
        verdicts.push(verdict);
    }
    let same = verdicts.iter().filter(|v| v.is_ok()).count();
    println!(
        "{same} of {} cases store what the console interpreter stores",
        cases.len()
    );
    let Some(out) = &args.out else { return Ok(()) };
    let record = json_object(&[
        ("adapter", adapter.json()),
        ("container", json(&args.container.to_string_lossy())),
        (
            "cases",
            json_list(verdicts.iter().map(|v| {
                v.as_ref()
                    .map_or_else(|why| json(why), |()| "null".to_owned())
            })),
        ),
    ]);
    write(out, rows)?;
    write(&beside(out, ".json"), record + "\n")?;
    write(&beside(out, ".rootsig"), &pipeline.root_bytes)
}

/// What a container of the proof of concept stores for `case`: one group of 64 threads.
pub fn run_case(host: &Host, pipeline: &Pipeline, case: &text::Case) -> Result<Vec<u32>, String> {
    Ok(gpu::run(
        host,
        pipeline,
        &case.input,
        case.expect.len(),
        &[Dispatch {
            constants: case.constants,
            groups: [1, 1, 1],
        }],
    )?
    .remove(0))
}

/// What the load's thread dispatches, again and again: four times 262,144 threads of
/// 4,096 rounds each.
const BURDEN: Dispatch = Dispatch {
    constants: [4096, 0, 0, 0],
    groups: [4096, 1, 1],
};

/// `work`, while another thread keeps the device busy with `load` (`layout::LOAD`) on a
/// queue of its own. Whether the two met on the card is not measured.
pub fn under_load<T>(
    host: &Host,
    load: &Pipeline,
    burden: Dispatch,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let busy = scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                gpu::run(host, load, &[], 1024, &[burden; 4])?;
            }
            Ok::<(), String>(())
        });
        // (the load's first list is on its queue before the work's)
        std::thread::sleep(Duration::from_millis(20));
        let done = work();
        stop.store(true, Ordering::Relaxed);
        busy.join()
            .map_err(|_| "the load's thread panicked".to_owned())?
            .map_err(|why| format!("the load: {why}"))?;
        done
    })
}

/// A device, the compiler and the folder a probe's files go to.
pub struct Session {
    pub host: Host,
    pub adapter: Adapter,
    pub dxc: Dxc,
    pub dir: PathBuf,
}

impl Session {
    fn open(choice: Choice, dir: &Path) -> Result<Session, String> {
        let dxc = compiler()?;
        let (host, adapter) = open(choice)?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Session {
            host,
            adapter,
            dxc,
            dir: dir.to_owned(),
        })
    }

    /// `source` built with `defines` as `<name>.dxil` in the folder, its root signature
    /// beside it (for RGA), and its pipeline.
    pub fn pipeline(
        &self,
        source: &Path,
        defines: &[(String, String)],
        name: &str,
    ) -> Result<Pipeline, String> {
        let blob = self.dir.join(format!("{name}.dxil"));
        let dxil = self.dxc.compile(source, "main", "cs_6_6", defines, &blob)?;
        let pipeline = Pipeline::new(&self.host, &dxil, 0)?;
        write(&blob.with_extension("rootsig"), &pipeline.root_bytes)?;
        Ok(pipeline)
    }

    /// The read-backs of variant `v` of the wave-layout probe at `source`, a dispatch
    /// after the other, each into a buffer of its own (a dispatch that stores nothing
    /// then shows); under `load` where the variant asks for it.
    pub fn layout_variant(
        &self,
        source: &Path,
        load: &Result<Pipeline, String>,
        burden: Dispatch,
        v: &Variant,
    ) -> Result<Vec<Vec<u32>>, String> {
        let [fewest, most] = self.adapter.wave_lanes;
        if !(fewest..=most).contains(&v.wave) {
            return Err(format!(
                "the adapter runs waves of {fewest} to {most} lanes"
            ));
        }
        // (two threads on one WARP device have hung `larp-shader`'s GPU tests, and a
        // software adapter's waves under load are nobody's question)
        if v.load && self.adapter.software {
            return Err("no load is put on a software adapter".to_owned());
        }
        let pipeline = self.pipeline(source, &v.defines(), &v.build())?;
        let dispatch = Dispatch {
            constants: [layout::GROUPS[0], 0, 0, 0],
            groups: [layout::GROUPS[0], layout::GROUPS[1], 1],
        };
        let once = || Ok(gpu::run(&self.host, &pipeline, &[], v.dwords(), &[dispatch])?.remove(0));
        let work = || (0..layout::REPEATS).map(|_| once()).collect();
        if !v.load {
            return work();
        }
        let load = load.as_ref().map_err(|why| format!("the load: {why}"))?;
        under_load(&self.host, load, burden, work)
    }

    /// What variant `p` of the semantic probe at `source` stores for each of `rows`: a
    /// thread a row, or for a uniform variant a dispatch a row (thread 0's result).
    pub fn semantic_variant(
        &self,
        source: &Path,
        p: &Probe,
        rows: &[Row],
    ) -> Result<Vec<u32>, String> {
        let pipeline = self.pipeline(
            source,
            &[("PROBE".to_owned(), p.index.to_string())],
            &format!("probe_{}", p.index),
        )?;
        if p.uniform {
            let dispatches: Vec<Dispatch> = rows
                .iter()
                .map(|row| Dispatch {
                    constants: [row.operands[0], row.operands[1], row.operands[2], 0],
                    groups: [1, 1, 1],
                })
                .collect();
            let stored = gpu::run(
                &self.host,
                &pipeline,
                &[0; 3 * semantic::GROUP],
                semantic::GROUP,
                &dispatches,
            )?;
            return Ok(stored.iter().map(|dispatch| dispatch[0]).collect());
        }
        let (input, groups) = semantic::packed(rows);
        let stored = gpu::run(
            &self.host,
            &pipeline,
            &input,
            semantic::GROUP * groups as usize,
            &[Dispatch {
                constants: [0; 4],
                groups: [groups, 1, 1],
            }],
        )?
        .remove(0);
        Ok(stored[..rows.len()].to_vec())
    }
}

fn wave_layout(args: &cli::WaveLayout) -> Result<(), String> {
    let session = Session::open(args.adapter, &args.out)?;
    let (source, load_source) = (
        args.out.join("wave_layout.hlsl"),
        args.out.join("load.hlsl"),
    );
    write(&source, layout::SOURCE)?;
    write(&load_source, layout::LOAD)?;
    let load = session.pipeline(&load_source, &[], "load");
    let mut outcomes = Vec::new();
    for v in layout::variants(&layout::WAVES) {
        let outcome = match session.layout_variant(&source, &load, BURDEN, &v) {
            Ok(dispatches) => {
                let name = format!(
                    "{}-{}.rows.txt",
                    v.build(),
                    if v.load { "load" } else { "idle" }
                );
                write(
                    &args.out.join(name),
                    text::rows(&dispatches[0], layout::RECORD),
                )?;
                layout::outcome(&v, &dispatches)
            }
            Err(why) => Outcome::NotRun(why),
        };
        println!("{}: {}", v.label(), outcome.line());
        outcomes.push((v, outcome));
    }
    let (verdict, why) = layout::verdict(session.adapter.software, &outcomes);
    println!("host waves coincide with console waves: {}", verdict.word());
    println!("why: {why}");
    let variants = outcomes.iter().map(|(v, outcome)| {
        json_object(&[
            ("variant", json(&v.label())),
            ("build", json(&v.build())),
            ("outcome", json(&outcome.line())),
        ])
    });
    let record = json_object(&[
        ("adapter", session.adapter.json()),
        ("dxc", json(&session.dxc.version)),
        ("verdict", json(verdict.word())),
        ("why", json(&why)),
        ("variants", json_list(variants)),
    ]);
    write(&args.out.join("wave-layout.json"), record + "\n")
}

fn run_semantic(args: &cli::Semantic) -> Result<(), String> {
    let dump = semantic::dump(&text::decode(&read(&args.rows)?));
    let Some(first) = dump.rows.first() else {
        return Err(format!(
            "{}: no `probe n a b c expected` row; it is what `VIR_PROBES_DUMP=1 cargo test -p larp-shader the_probes_cover_the_table -- --nocapture` prints",
            args.rows.display()
        ));
    };
    // (a variant the table has no answer for runs on the first variant's operands)
    let borrowed: Vec<Row> = dump
        .rows
        .iter()
        .filter(|row| row.probe == first.probe)
        .copied()
        .collect();
    let session = Session::open(args.adapter, &args.out)?;
    let source = args.out.join("semantic_probe.hlsl");
    write(&source, semantic::SOURCE)?;
    let (mut ran, mut compared, mut results) = (Vec::new(), Vec::new(), String::new());
    for p in semantic::probes() {
        let own: Vec<Row> = dump
            .rows
            .iter()
            .filter(|row| row.probe == p.index)
            .copied()
            .collect();
        let rows = if own.is_empty() { &borrowed } else { &own };
        let outcome = match session.semantic_variant(&source, &p, rows) {
            Err(why) => Ran::NotRun(why),
            Ok(got) => {
                for (row, got) in rows.iter().zip(&got) {
                    let [a, b, c] = row.operands;
                    let expected = if own.is_empty() {
                        "-".to_owned()
                    } else {
                        format!("{:#010x}", row.expected)
                    };
                    results += &format!(
                        "probe {} {a:#010x} {b:#010x} {c:#010x} {expected} {got:#010x}\n",
                        p.index
                    );
                }
                if own.is_empty() {
                    Ran::Uncompared { rows: got.len() }
                } else {
                    let outcome = semantic::compare(&p, &own, &got, session.adapter.wave_lanes);
                    compared.push((p.clone(), own, got));
                    outcome
                }
            }
        };
        ran.push((p, outcome));
    }
    let report = semantic::report(&ran, &dump.unreachable) + &semantic::n2(&compared);
    print!("{report}");
    if dump.unreachable.is_empty() {
        println!(
            "(the rows file lists no `unreachable` entry: the table's entries no variant reaches are not shown)"
        );
    }
    let record = json_object(&[
        ("adapter", session.adapter.json()),
        ("dxc", json(&session.dxc.version)),
        (
            "probes",
            json_list(ran.iter().map(|(p, outcome)| outcome.json(p))),
        ),
        ("report", json(&report)),
    ]);
    write(&args.out.join("semantic-results.txt"), results)?;
    write(&args.out.join("semantic.json"), record + "\n")
}
