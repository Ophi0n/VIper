//! Replays of synthetic packages on the hardware adapter and WARP, those there are (a CI
//! runner has WARP alone): the proof of concept's program in its two forms against what
//! the console interpreter stores, HLSL variants that write otherwise or bind otherwise,
//! a table of buffer views, textures, an indirect dispatch, and a draw ([`draws`]); then,
//! on WARP, timed replays in smoke mode whose records are checked. One test, its parts in
//! turn: several GPU tests at once on WARP have hung `larp-shader`'s.

mod draws;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use viper_capture::synthetic::{self, Layout, Synthetic, Written};
use viper_capture::*;

use super::super::tests::{fixture_package, folder};
use super::super::{Variant, base};
use super::{Pass, Replayer, replay};
use crate::bench::{Bench, Shape};
use crate::cli::{self, Choice};
use crate::dxc::Dxc;
use crate::lab::record::{self, Status};
use crate::{fixtures, text};

fn say(text: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "viper-probe replay: {text}");
}

fn devices() -> Vec<(Bench, String)> {
    let mut found = Vec::new();
    for (label, choice) in [("hardware", Choice::Hardware), ("warp", Choice::Warp)] {
        match Bench::open(choice) {
            Ok(bench) => {
                let name = bench.adapter.name.clone();
                found.push((bench, name));
            }
            Err(why) => say(&format!("no {label} device ({why}); skipped")),
        }
    }
    found
}

fn compile(dxc: &Dxc, dir: &Path, name: &str, hlsl: &str) -> Vec<u8> {
    compile_as(dxc, dir, name, hlsl, "cs_6_6", &[])
}

/// `hlsl` compiled under `profile` with `args`, left in `dir` as `<name>.dxil`.
fn compile_as(
    dxc: &Dxc,
    dir: &Path,
    name: &str,
    hlsl: &str,
    profile: &str,
    args: &[&str],
) -> Vec<u8> {
    std::fs::create_dir_all(dir).expect("a folder");
    let source = dir.join(format!("{name}.hlsl"));
    std::fs::write(&source, hlsl).expect("the source");
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    dxc.compile_with(
        &source,
        "main",
        profile,
        &[],
        &args,
        &dir.join(format!("{name}.dxil")),
    )
    .unwrap_or_else(|why| panic!("{name}: {why}"))
}

fn variant(p: &Package, name: &str, dxil: Vec<u8>) -> Variant {
    Variant {
        name: name.to_owned(),
        refused: super::super::refusal(p, &dxil),
        dxil,
        settings_digest: None,
        settings: None,
        forbidden: None,
    }
}

fn verdict(bench: &mut Bench, adapter: &str, p: &Package, v: &Variant) -> Verdict {
    let replayer = Replayer::new(&bench.host, p).unwrap_or_else(|why| panic!("{adapter}: {why}"));
    let (r, ..) = replay(bench, &replayer, p, v);
    say(&format!("{adapter}: {}", super::super::line(&r)));
    r.verdict
}

const OTHER_WRITES: &str = "
cbuffer C : register(b0, space0) { uint4 k; }
ByteAddressBuffer input : register(t0, space1);
RWByteAddressBuffer output : register(u0, space1);
[numthreads(64, 1, 1)]
void main(uint i : SV_DispatchThreadID) { output.Store(i * 4, input.Load(i * 4) ^ 0x5a5a5a5a); }
";

const OTHER_BINDS: &str = "
RWByteAddressBuffer output : register(u3, space0);
[numthreads(64, 1, 1)]
void main(uint i : SV_DispatchThreadID) { output.Store(i * 4, i); }
";

const SUM: &str = "
cbuffer C : register(b0, space0) { uint n; uint3 unused; }
ByteAddressBuffer a : register(t0, space0);
ByteAddressBuffer b : register(t1, space0);
RWByteAddressBuffer o : register(u0, space0);
[numthreads(64, 1, 1)]
void main(uint i : SV_DispatchThreadID) { if (i < n) o.Store(i * 4, a.Load(i * 4) + b.Load(i * 4) * 3); }
";

const TEXELS: &str = "
Texture2D<uint> src : register(t0, space0);
RWTexture2D<uint> dst : register(u0, space0);
[numthreads(8, 8, 1)]
void main(uint2 p : SV_DispatchThreadID) { dst[p] = src.Load(int3(p, 0)) * 2 + src.Load(int3(p / 2, 1)); }
";

fn dwords(values: impl IntoIterator<Item = u32>) -> Vec<u8> {
    values.into_iter().flat_map(u32::to_le_bytes).collect()
}

/// Two inputs summed into an output through a table of raw views; `indirect`: dispatched
/// indirectly in the capture, its groups read from its record.
fn table_package(dxil: &[u8], indirect: bool) -> Package {
    let a: Vec<u32> = (0..256).map(|i| i * 7 + 1).collect();
    let b: Vec<u32> = (0..256).map(|i| i ^ 0xff).collect();
    let n = 200;
    let expected = (0..256).map(|i| {
        if i < n {
            a[i].wrapping_add(b[i].wrapping_mul(3))
        } else {
            0
        }
    });
    let dir = folder("table-replay");
    let s = Synthetic {
        program: "sum",
        dxil,
        layout: Layout::Table,
        constants: vec![n as u32, 0, 0, 0],
        inputs: vec![dwords(a.iter().copied()), dwords(b.iter().copied())],
        outputs: vec![Written {
            initial: vec![0; 1024],
            expected: dwords(expected),
        }],
        dispatch: [4, 1, 1],
    };
    synthetic::write_with(&dir, &s, |_, m| {
        if indirect {
            m.capture.insert("indirect".to_owned(), "true".to_owned());
        }
        Ok(())
    })
    .expect("written");
    Package::open(&dir).expect("read")
}

/// An 8x8 texture of two mips read, an 8x8 texture written, through a table.
fn texture_package(dxil: &[u8]) -> Package {
    const R32_UINT: u32 = 42;
    let mip0: Vec<u32> = (0..64).map(|i| i * 3 + 5).collect();
    let mip1: Vec<u32> = (0..16).map(|i| 1000 + i).collect();
    let expected = (0..64u32).map(|i| {
        let (x, y) = (i % 8, i / 8);
        mip0[i as usize] * 2 + mip1[(y / 2 * 4 + x / 2) as usize]
    });
    let dir = folder("texture-replay");
    let mut w = Writer::create(&dir).expect("a package");
    let sub = |w: &mut Writer, texels: &[u32], side: u32| Subresource {
        row_bytes: 4 * side,
        rows: side,
        slices: 1,
        blob: Some(w.blob(&dwords(texels.iter().copied())).expect("a blob")),
    };
    let input = Resource::Texture {
        dimension: TextureDimension::Two,
        format: R32_UINT,
        width: 8,
        height: 8,
        layers: 1,
        mips: 2,
        planes: 1,
        uav: false,
        subresources: vec![sub(&mut w, &mip0, 8), sub(&mut w, &mip1, 4)],
    };
    let output = Resource::Texture {
        dimension: TextureDimension::Two,
        format: R32_UINT,
        width: 8,
        height: 8,
        layers: 1,
        mips: 1,
        planes: 1,
        uav: true,
        subresources: vec![Subresource {
            row_bytes: 32,
            rows: 8,
            slices: 1,
            blob: None,
        }],
    };
    let range = |kind, offset| Range {
        kind,
        register: 0,
        space: 0,
        count: 1,
        offset,
        flags: 0,
    };
    let manifest = Manifest {
        schema: SCHEMA.to_owned(),
        program: Program {
            hash: "texels".to_owned(),
            stage: "compute".to_owned(),
        },
        translation: Translation {
            settings: BTreeMap::new(),
            settings_digest: String::new(),
            translator: "synthetic".to_owned(),
            diagnostics: false,
            interface: None,
            dxil: w.blob(dxil).expect("a blob"),
            console: None,
        },
        root: RootLayout {
            flags: 0,
            parameters: vec![Parameter::Table {
                ranges: vec![range(RangeKind::Srv, 0), range(RangeKind::Uav, 1)],
            }],
            static_samplers: Vec::new(),
            visibility: Vec::new(),
        },
        resources: vec![input, output],
        heap: ViewHeap {
            size: 2,
            views: vec![
                HeapView {
                    slot: 0,
                    view: View::SrvTexture {
                        resource: 0,
                        format: R32_UINT,
                        dimension: ViewDimension::Two,
                        mapping: 0,
                        mips: [0, 2],
                        slices: [0, 1],
                        plane: 0,
                        min_lod: 0.0,
                    },
                },
                HeapView {
                    slot: 1,
                    view: View::UavTexture {
                        resource: 1,
                        format: R32_UINT,
                        dimension: ViewDimension::Two,
                        mip: 0,
                        slices: [0, 1],
                        plane: 0,
                    },
                },
            ],
        },
        samplers: SamplerHeap {
            size: 0,
            samplers: Vec::new(),
        },
        arguments: vec![Argument::Table(0)],
        dispatch: Some([1, 1, 1]),
        draw: None,
        outputs: vec![Output {
            resource: 1,
            hash: output_hash([&dwords(expected)[..]]),
        }],
        capture: BTreeMap::new(),
    };
    w.finish(&manifest).expect("finished");
    Package::open(&dir).expect("read")
}

#[test]
fn packed_light_uses_its_view_format_only_for_read_only_textures() {
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R9G9B9E5_SHAREDEXP, DXGI_FORMAT_R32_UINT};

    let mut m = texture_package(fixtures::WAVE_FAITHFUL).manifest;
    let original = m.heap.views[0].view.clone();
    let View::SrvTexture { format, .. } = &mut m.heap.views[0].view else {
        panic!("a texture SRV");
    };
    *format = DXGI_FORMAT_R9G9B9E5_SHAREDEXP.0 as u32;
    assert_eq!(super::replay_texture_desc(&m, 0).unwrap().Format, DXGI_FORMAT_R9G9B9E5_SHAREDEXP);
    assert_eq!(super::replay_texture_desc(&m, 1).unwrap().Format, DXGI_FORMAT_R32_UINT);

    m.heap.views.push(HeapView { slot: 2, view: original });
    assert!(super::replay_texture_desc(&m, 0).is_err());
}

#[test]
fn synthetic_packages_replay_to_their_verdicts() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let dxc = Dxc::find()
        .map_err(|why| say(&format!("{why}; the HLSL variants are skipped")))
        .ok();
    let dir: PathBuf = folder("hlsl");
    for (mut bench, adapter) in devices() {
        for (n, case) in cases.iter().take(3).enumerate() {
            let p = fixture_package(&format!("fixture-{n}"), case, fixtures::WAVE_FAITHFUL);
            assert_eq!(
                verdict(&mut bench, &adapter, &p, &base(&p, false).unwrap()),
                Verdict::Ok,
                "{adapter}, case {n}, wave-faithful"
            );
            let per_lane = variant(&p, "per-lane", fixtures::PER_LANE.to_vec());
            assert_eq!(
                verdict(&mut bench, &adapter, &p, &per_lane),
                Verdict::Ok,
                "{adapter}, case {n}, per-lane"
            );
        }
        let Some(dxc) = &dxc else { continue };
        let p = fixture_package("variants", &cases[0], fixtures::WAVE_FAITHFUL);
        let writes = variant(
            &p,
            "other-writes",
            compile(dxc, &dir, "other-writes", OTHER_WRITES),
        );
        assert_eq!(
            verdict(&mut bench, &adapter, &p, &writes),
            Verdict::OutputMismatch,
            "{adapter}"
        );
        let binds = variant(
            &p,
            "other-binds",
            compile(dxc, &dir, "other-binds", OTHER_BINDS),
        );
        assert_eq!(
            verdict(&mut bench, &adapter, &p, &binds),
            Verdict::IncompatibleBinding,
            "{adapter}"
        );
        let sum = compile(dxc, &dir, "sum", SUM);
        for indirect in [false, true] {
            let table = table_package(&sum, indirect);
            assert_eq!(
                verdict(&mut bench, &adapter, &table, &base(&table, false).unwrap()),
                Verdict::Ok,
                "{adapter}, table, indirect {indirect}"
            );
        }
        let textures = texture_package(&compile(dxc, &dir, "texels", TEXELS));
        assert_eq!(
            verdict(
                &mut bench,
                &adapter,
                &textures,
                &base(&textures, false).unwrap()
            ),
            Verdict::Ok,
            "{adapter}, textures"
        );
        draws::to_their_verdicts(&mut bench, &adapter, dxc, &dir);
    }
    let Some(dxc) = &dxc else { return };
    timed_smoke(dxc, &dir, &cases[0]);
    indirect_smoke(&table_package(&compile(dxc, &dir, "sum", SUM), true));
    draws::timed(dxc, &dir);
    restored_samples_reset_outputs(dxc, &dir);
}

/// A restored sample must run each dispatch on the original output bytes.
fn restored_samples_reset_outputs(dxc: &Dxc, dir: &Path) {
    let mut bench = match Bench::open(Choice::Warp) {
        Ok(bench) => bench,
        Err(why) => {
            say(&format!("no WARP device ({why}); restored samples skipped"));
            return;
        }
    };
    const INITIAL: u32 = 23;
    const STEP: u32 = 7;
    const DISPATCHES: u32 = 3;
    let bytes = |value| dwords([value, 11, 12, 13]);
    let dxil = compile(
        dxc,
        dir,
        "increment-output",
        "RWByteAddressBuffer output : register(u0);
         [numthreads(1,1,1)]
         void main() { output.Store(0, output.Load(0) + 7); }",
    );
    let path = folder("restored-output");
    synthetic::write(
        &path,
        &Synthetic {
            program: "increment-output",
            dxil: &dxil,
            layout: Layout::RootViews { space: 0 },
            constants: Vec::new(),
            inputs: Vec::new(),
            outputs: vec![Written {
                initial: bytes(INITIAL),
                expected: bytes(INITIAL + STEP),
            }],
            dispatch: [1, 1, 1],
        },
    )
    .expect("write the increment package");
    let package = Package::open(&path).expect("open the increment package");
    let mut replayer = Replayer::new(&bench.host, &package).expect("bind the increment package");
    let pipeline = replayer.pipeline(&dxil).expect("the increment pipeline");
    for staged in [false, true] {
        if staged {
            replayer
                .stage_restore_source(&mut bench)
                .expect("stage the original bytes");
        }
        let pass = Pass {
            replayer: &replayer,
            pso: &pipeline,
            read: true,
        };
        let restored = bench
            .measure(&pass, Shape::Restored { n: DISPATCHES }, 2)
            .expect("measure two restored samples");
        assert_eq!(restored.len(), 2);
        assert_eq!(
            replayer.written().expect("read the restored output"),
            vec![bytes(INITIAL + STEP)],
        );

        bench
            .measure(
                &pass,
                Shape::Chained {
                    n: DISPATCHES,
                    barrier: true,
                },
                2,
            )
            .expect("measure two accumulating samples");
        assert_eq!(
            replayer.written().expect("read the chained output"),
            vec![bytes(INITIAL + DISPATCHES * STEP)],
        );
    }
}

/// `viper-probe replay --time --smoke` on WARP of a package captured from an indirect
/// dispatch: the base and its twin timed through an indirect execution, marked so.
fn indirect_smoke(p: &Package) {
    if Bench::open(Choice::Warp).is_err() {
        return;
    }
    let runs = timed_records(p, &[], &[]);
    for name in ["base", "aa:base"] {
        let r = (runs.iter())
            .find(|r| r.variant.name == name)
            .unwrap_or_else(|| panic!("no record of {name}"));
        assert!(
            matches!(r.status, Status::Ok | Status::Timeout),
            "{name}: {:?} {:?}",
            r.status,
            r.reason
        );
        assert!(!r.samples.is_empty(), "{name}: no sample");
        assert_eq!(r.conditions.get("call"), Some(&"indirect".into()), "{name}");
    }
    say(&format!("indirect replay on WARP: {} records", runs.len()));
}

/// `viper-probe replay --time --smoke` on WARP over `p` and `variants`, plus `extra`: the
/// records, each checked a well-formed `viper.run/1`.
fn timed_records(p: &Package, variants: &[&Path], extra: &[&str]) -> Vec<viper_record::Run> {
    let records = folder("timed-records");
    let mut words: Vec<String> = ["viper-probe", "replay", &p.dir.display().to_string()]
        .map(str::to_owned)
        .to_vec();
    words.extend(["--adapter", "warp", "--aa", "--time", "--smoke"].map(str::to_owned));
    for v in variants {
        words.extend(["--dxil".to_owned(), v.display().to_string()]);
    }
    words.extend(["--records".to_owned(), records.display().to_string()]);
    words.extend(extra.iter().map(|w| (*w).to_owned()));
    let Ok(cli::Command::Replay(args)) =
        <cli::Cli as clap::Parser>::try_parse_from(&words).map(|c| c.command)
    else {
        panic!("{words:?}")
    };
    crate::replay::run(&args).unwrap_or_else(|why| panic!("the timed replay: {why}"));
    let text = std::fs::read_to_string(records.join("records.jsonl")).expect("the records");
    text.lines()
        .map(|line| record::check(line).unwrap_or_else(|why| panic!("{why}: {line}")))
        .collect()
}

/// `viper-probe replay --time --smoke` on WARP: a base and a variant that keep the
/// package's outputs are timed, one that writes otherwise is refused untimed, the
/// reference kernel is timed too, and every record is a well-formed `viper.run/1`. Then
/// with `--time-differing`: the one that writes otherwise timed too, marked.
fn timed_smoke(dxc: &Dxc, dir: &std::path::Path, case: &text::Case) {
    if let Err(why) = Bench::open(Choice::Warp) {
        say(&format!(
            "no WARP device ({why}); the timed replay is skipped"
        ));
        return;
    }
    let p = fixture_package("timed", case, fixtures::WAVE_FAITHFUL);
    let per_lane = dir.join("per-lane.dxil");
    std::fs::write(&per_lane, fixtures::PER_LANE).expect("the per-lane form");
    let writes = dir.join("other-writes.dxil");
    std::fs::write(&writes, compile(dxc, dir, "other-writes", OTHER_WRITES)).expect("a variant");
    let runs = timed_records(&p, &[&per_lane, &writes], &[]);
    let named = |name: &str| {
        runs.iter()
            .find(|r| r.variant.name.ends_with(name))
            .unwrap_or_else(|| panic!("no record of {name}"))
    };
    for timed in ["base", "aa:base", "per-lane.dxil", "reference"] {
        let r = named(timed);
        assert!(
            matches!(r.status, Status::Ok | Status::Timeout),
            "{timed}: {:?} {:?}",
            r.status,
            r.reason
        );
        assert!(!r.samples.is_empty(), "{timed}: no sample");
    }
    let setting = |name: &str, key: &str| named(name).variant.settings.get(key).cloned();
    for twin in ["base", "aa:base"] {
        assert_eq!(setting(twin, "settings"), Some("as-captured".into()));
        assert_eq!(setting(twin, "dxil"), setting("base", "dxil"));
    }
    assert!(setting("per-lane.dxil", "dxil").is_some());
    let refused = named("other-writes.dxil");
    assert_eq!(refused.status, Status::Refused);
    assert!(refused.samples.is_empty());
    assert!(
        refused
            .reason
            .as_deref()
            .is_some_and(|r| r.starts_with("output-mismatch"))
    );
    assert_eq!(runs[0].plan.as_ref().and_then(|p| p.seed), Some(1));
    say(&format!("timed replay on WARP: {} records", runs.len()));

    let runs = timed_records(&p, &[&writes], &["--time-differing"]);
    let differs = (runs.iter())
        .find(|r| r.variant.name.ends_with("other-writes.dxil"))
        .expect("a record of the variant that writes otherwise");
    assert!(
        matches!(differs.status, Status::Ok | Status::Timeout),
        "{:?} {:?}",
        differs.status,
        differs.reason
    );
    assert!(!differs.samples.is_empty());
    assert_eq!(differs.conditions.get("output"), Some(&"differs".into()));
    let dwords = differs.conditions.get("differing_dwords");
    assert!(
        dwords.and_then(|d| d.as_f64()).is_some_and(|d| d > 0.0),
        "{dwords:?}"
    );
    assert_ne!(differs.fingerprint(), runs[0].fingerprint());
    assert!(
        !runs[0].conditions.contains_key("output"),
        "the base keeps it"
    );
}
