use super::forms::translator_form;
use super::valu::{f16_bits, f16_value};
use super::*;
use crate::lab::isa::{Listing, Verdict, judge};
use crate::lab::json;

fn params(text: &str) -> Params {
    match json::parse(text).expect("parameters") {
        Json::Obj(fields) => fields,
        _ => panic!("an object"),
    }
}

fn made(name: &str, text: &str) -> Box<dyn Workload> {
    workload(name, &params(text)).unwrap_or_else(|why| panic!("{name} {text}: {why}"))
}

const ALL: [&str; 8] = [
    "empty", "valu", "codesize", "diverge", "forms", "pressure", "chase", "barrier",
];

/// Braces and parentheses balance, the bindings and an entry point are there: what can
/// be told of HLSL without a compiler.
fn well_formed(source: &str) {
    for (open, close) in [('{', '}'), ('(', ')'), ('[', ']')] {
        let depth = source.chars().try_fold(0i32, |d, c| {
            let d = d + i32::from(c == open) - i32::from(c == close);
            (d >= 0).then_some(d)
        });
        assert_eq!(depth, Some(0), "{open}{close} in\n{source}");
    }
    assert!(source.starts_with(BINDINGS), "{source}");
    assert!(
        source.contains("void main(") && source.contains("[numthreads("),
        "{source}"
    );
    assert!(source.contains("output.Store("), "{source}");
}

#[test]
fn every_workload_is_made_with_its_defaults_and_well_formed() {
    for name in ALL {
        let w = made(name, "{}");
        let kernel = w.kernel();
        well_formed(&kernel.source);
        assert_eq!(kernel.profile, "cs_6_6");
        assert!(kernel.group >= 1);
        let input = w.input();
        assert_eq!(&input[..3], &header()[..3], "{name}");
        let out = w.expected(&input, 2, 2);
        assert_eq!(out.len(), w.out_dwords(2), "{name}");
        assert!(!w.rules().is_empty(), "{name}");
    }
}

#[test]
fn what_a_workload_does_not_take_is_refused() {
    for (name, text, why) in [
        (
            "valu",
            r#"{"opp": "fma"}"#,
            "`opp` is no parameter of `valu`",
        ),
        ("valu", r#"{"op": "div"}"#, "no operation"),
        ("valu", r#"{"op": "mul", "unroll": 3}"#, "unroll is even"),
        (
            "valu",
            r#"{"wave": 16}"#,
            "0 (the driver's choice), 32 or 64",
        ),
        ("valu", r#"{"group": 2048}"#, "from 1 to 1024"),
        ("valu", r#"{"chains": "8"}"#, "no whole number"),
        (
            "codesize",
            r#"{"n": 100, "chains": 8}"#,
            "multiple of chains",
        ),
        ("forms", r#"{"form": "guarded"}"#, "no form"),
        ("forms", r#"{"precise": 1}"#, "no boolean"),
        ("pressure", r#"{"body": "stream"}"#, "no body"),
        ("chase", r#"{"path": "lds"}"#, "no path"),
        ("chase", r#"{"stride": 6}"#, "multiple of 4"),
        ("barrier", r#"{"group": 96}"#, "power of two"),
        ("diverge", r#"{"pattern": "odd"}"#, "no pattern"),
        ("stream", "{}", "no workload"),
    ] {
        let result = workload(name, &params(text));
        assert!(
            result.as_ref().is_err_and(|e| e.contains(why)),
            "{name} {text}: {:?}",
            result.err()
        );
    }
    assert!(workload("valu", &params(r#"{"groups": 4, "iterations": 8, "mode": "isolated", "idle_ms": 0, "dispatch": true}"#)).is_ok());
}

#[test]
fn the_empty_kernel_stores_nothing_unless_its_sentinel_matches() {
    let w = made("empty", r#"{"group": 4}"#);
    assert_eq!(w.expected(&w.input(), 8, 2), vec![0; 8]);
    assert_eq!(w.expected(&w.input(), SENTINEL, 1), vec![0, 1, 2, 3]);
    assert_eq!(w.ops(), 0);
}

#[test]
fn the_throughput_kernel_has_its_chains_and_steps() {
    let w = made(
        "valu",
        r#"{"op": "fma", "chains": 4, "unroll": 2, "wave": 32, "group": 64}"#,
    );
    let source = w.kernel().source;
    assert!(source.contains("[WaveSize(32)]\n[numthreads(64, 1, 1)]"));
    assert_eq!(source.matches("= mad(x").count(), 8);
    assert!(source.contains("x3 = mad(x3, m, s3);"));
    assert!(source.contains("[loop] for (uint i = 0; i < iterations; i++)"));
    assert_eq!(w.ops(), 8);
    assert!(w.rules().contains(&Rule::in_loop(valu::MULTIPLY_ADDS, 8)));
    assert!(w.rules().contains(&Rule::stat("wave", Cmp::Eq, 32)));
}

/// x ← x·½ + s converges to 2s; halving then doubling gives the seed back; the integer
/// chain is a product and an exclusive or.
#[test]
fn the_cpu_references_follow_the_chains() {
    let input = seeded(23);
    let s = |i| f32::from_bits(seed(&input, i));
    let fma = made(
        "valu",
        r#"{"op": "fma", "chains": 1, "unroll": 1, "group": 1}"#,
    );
    let x = f32::from_bits(fma.expected(&input, 200, 1)[0]);
    assert!((x - 2.0 * s(0)).abs() < 1e-6, "{x}");
    let one = f32::from_bits(fma.expected(&input, 1, 1)[0]);
    assert_eq!(one, s(0) * 0.5 + s(0));
    let mul = made(
        "valu",
        r#"{"op": "mul", "chains": 2, "unroll": 4, "group": 1}"#,
    );
    assert_eq!(
        mul.expected(&input, 5, 1)[0],
        seed(&input, 0) ^ seed(&input, 1)
    );
    let add = made(
        "valu",
        r#"{"op": "add", "chains": 1, "unroll": 3, "group": 1}"#,
    );
    assert_eq!(
        f32::from_bits(add.expected(&input, 1, 1)[0]),
        s(0) + s(0) + s(0) + s(0)
    );
    let int = made(
        "valu",
        r#"{"op": "mul_u32", "chains": 1, "unroll": 1, "group": 2}"#,
    );
    let k = seed(&input, 1);
    assert_eq!(int.expected(&input, 1, 1)[1], k.wrapping_mul(ODD) ^ k);
    let rcp = made(
        "valu",
        r#"{"op": "rcp", "chains": 1, "unroll": 1, "group": 1}"#,
    );
    assert_eq!(
        f32::from_bits(rcp.expected(&input, 1, 1)[0]),
        1.0 / (2.0 * s(0))
    );
    assert_eq!(rcp.check(), Check::Relative(1e-4));
    let thread = |w: &dyn Workload, t: usize| w.expected(&input, 3, 2)[t];
    assert_ne!(thread(fma.as_ref(), 0), thread(fma.as_ref(), 1));
}

#[test]
fn halves_round_to_nearest_even() {
    assert_eq!(f16_bits(1.0), 0x3C00);
    assert_eq!(f16_bits(2.5), 0x4100);
    assert_eq!(f16_value(0x3C01), 1.0 + 1.0 / 1024.0);
    let tie_down = 1.0 + 1.0 / 2048.0;
    let tie_up = 1.0 + 3.0 / 2048.0;
    assert_eq!(f16_bits(tie_down), 0x3C00);
    assert_eq!(f16_bits(tie_up), 0x3C02);
    assert_eq!(f16_bits(-1.0), 0xBC00);
    let input = seeded(10);
    for i in 0..64 {
        let x = f32::from_bits(seed(&input, i));
        assert_eq!(f16_value(f16_bits(x)), x, "seed {i} is an exact half");
    }
    let half = made(
        "valu",
        r#"{"op": "fma16", "chains": 1, "unroll": 1, "group": 1}"#,
    );
    assert_eq!(half.kernel().args, ["-enable-16bit-types"]);
    let stored = half.expected(&input, 1, 1)[0];
    let lane = |j: u32| {
        let s = f32::from_bits(seed(&input, j));
        u32::from(f16_bits(s * 0.5 + s))
    };
    assert_eq!(stored, lane(0) | (lane(1) << 16));
}

#[test]
fn every_translator_form_gives_the_same_bits_and_names_its_switch() {
    let names = [
        "minabs",
        "or",
        "masked",
        "plain",
        "fast",
        "fmad",
        "mul-add-fast",
        "mul-add-split",
    ];
    let input = seeded(23);
    let reference = made(
        "valu",
        r#"{"op": "fma", "chains": 8, "unroll": 4, "group": 16}"#,
    )
    .expected(&input, 3, 2);
    for name in names {
        let w = made("forms", &format!(r#"{{"form": "{name}", "group": 16}}"#));
        assert_eq!(w.expected(&input, 3, 2), reference, "{name}");
        let source = w.kernel().source;
        well_formed(&source);
        let switch = translator_form(name).expect("a switch");
        assert!(source.contains(&switch), "{name}");
        assert!(switch.starts_with("LARP_"), "{name}");
        assert_eq!(w.settings()[0], ("translator", switch.clone()));
        assert_eq!(w.translation(), Some(name));
    }
    let minabs = made("forms", r#"{"form": "minabs"}"#).kernel().source;
    assert!(minabs.contains("precise float x0") && minabs.contains("min(abs(x0), abs(m)) == 0.0f"));
    let fast = made("forms", r#"{"form": "fast"}"#).kernel().source;
    assert!(!fast.contains("precise") && fast.contains("x0 = x0 * m + s0;"));
    let fmad = made("forms", r#"{"form": "fmad"}"#).kernel().source;
    assert!(fmad.contains("x0 = mad(x0, m, s0);"));
    let loose = made("forms", r#"{"form": "minabs", "precise": false}"#)
        .kernel()
        .source;
    assert!(!loose.contains("precise"));
}

#[test]
fn a_random_chain_is_one_cycle_through_every_element() {
    let w = made("chase", r#"{"footprint_kib": 4, "stride": 128}"#);
    let input = w.input();
    let elements = 4096 / 128;
    let mut seen = std::collections::HashSet::new();
    let mut at = 0u32;
    for _ in 0..elements {
        assert!(seen.insert(at), "{at} twice");
        assert_eq!(at % 32, 0);
        at = input[(HEADER + SEEDS + at) as usize];
    }
    assert_eq!(at, 0, "back at the start after every element");
    assert_eq!(
        w.expected(&input, 4, 1),
        vec![w.expected(&input, 0, 1)[0]; 1]
    );
    let one = made(
        "chase",
        r#"{"footprint_kib": 4, "stride": 128, "unroll": 1}"#,
    );
    assert_eq!(
        one.expected(&input, 1, 3),
        vec![input[(HEADER + SEEDS) as usize]; 3]
    );
    let sequential = made(
        "chase",
        r#"{"footprint_kib": 4, "stride": 64, "pattern": "sequential", "unroll": 1}"#,
    );
    let input = sequential.input();
    assert_eq!(sequential.expected(&input, 5, 1), vec![5 * 16]);
    assert_eq!(sequential.expected(&input, 64, 1), vec![0]);
    assert_ne!(w.input_key(), sequential.input_key());
}

#[test]
fn the_chase_takes_the_path_it_is_asked_for() {
    let vector = made("chase", r#"{"path": "vector", "unroll": 2}"#)
        .kernel()
        .source;
    assert!(vector.contains("WaveGetLaneIndex() & zero") && vector.contains("(idx | lane)"));
    assert!(vector.contains("[numthreads(1, 1, 1)]"));
    let scalar = made("chase", r#"{"path": "scalar", "unroll": 2}"#);
    assert!(scalar.kernel().source.contains("(idx | zero)"));
    assert!(
        scalar
            .rules()
            .contains(&Rule::in_loop(&["s_buffer_load_dword", "s_load_dword"], 2))
    );
}

#[test]
fn pressure_keeps_its_values_live_and_folds_them_into_the_output() {
    let w = made(
        "pressure",
        r#"{"live": 3, "chains": 1, "unroll": 1, "group": 2}"#,
    );
    let source = w.kernel().source;
    assert!(source.contains("v2 = v2 * 3u + state;") && source.contains("if (state == sentinel)"));
    let input = w.input();
    let t = 1u32;
    let v: Vec<u32> = (0..3)
        .map(|i| seed(&input, 3 + i).wrapping_mul(ODD).wrapping_add(t))
        .collect();
    let s = f32::from_bits(seed(&input, 1));
    let x = s * 0.5 + s;
    let state = t ^ x.to_bits();
    assert_eq!(
        w.expected(&input, 1, 1)[1],
        state ^ v[0] ^ v[1] ^ v[2] ^ x.to_bits()
    );
    let chase = made(
        "pressure",
        r#"{"live": 2, "body": "chase", "footprint_kib": 4, "unroll": 2}"#,
    );
    well_formed(&chase.kernel().source);
    assert!(chase.input_key().contains("chain"));
    assert_eq!(chase.input().len(), (HEADER + SEEDS) as usize + 4096 / 4);
    let spill = made("pressure", r#"{"live": 320, "spill": true}"#);
    assert!(
        spill
            .rules()
            .contains(&Rule::stat("scratch", Cmp::AtLeast, 1))
    );
}

#[test]
fn the_barrier_kernel_exchanges_between_waves() {
    let w = made("barrier", r#"{"group": 64}"#);
    let input = w.input();
    let once = w.expected(&input, 1, 1);
    for i in 0..64 {
        assert_eq!(
            once[i],
            seed(&input, i as u32).wrapping_mul(3) ^ seed(&input, ((i + 32) & 63) as u32)
        );
    }
    assert!(w.kernel().source.contains("groupshared uint lds[64];"));
}

#[test]
fn a_divergent_branch_takes_either_side_by_its_pattern() {
    let input = seeded(23);
    let uniform = made(
        "diverge",
        r#"{"pattern": "uniform", "chains": 1, "unroll": 1, "group": 4}"#,
    );
    let even = made(
        "diverge",
        r#"{"pattern": "even", "chains": 1, "unroll": 1, "group": 4}"#,
    );
    let (u, e) = (uniform.expected(&input, 1, 1), even.expected(&input, 1, 1));
    assert_eq!((u[0], u[2]), (e[0], e[2]));
    assert_ne!(u[1], e[1]);
    let s = f32::from_bits(seed(&input, 1));
    assert_eq!(e[1], (s * 0.5 - s).to_bits());
    assert_eq!((uniform.param(), even.param()), (0, 1));
    let source = even.kernel().source;
    assert!(source.contains("[branch] if (a)") && source.contains("mad(x0, m, -s0)"));
}

#[test]
fn a_comparison_names_the_first_dword_that_differs() {
    assert_eq!(Check::Exact.compare(&[1, 2, 3], &[1, 2, 3]), Ok(()));
    let why = Check::Exact
        .compare(&[1, 2, 3], &[1, 5, 6])
        .expect_err("differs");
    assert!(
        why.starts_with("dword 1:") && why.contains("2 of 3"),
        "{why}"
    );
    assert!(
        Check::Exact
            .compare(&[1, 2], &[1])
            .is_err_and(|w| w.contains("nothing"))
    );
    let close = Check::Relative(1e-4);
    assert_eq!(
        close.compare(&[1.0f32.to_bits()], &[1.00001f32.to_bits()]),
        Ok(())
    );
    assert!(
        close
            .compare(&[1.0f32.to_bits()], &[1.001f32.to_bits()])
            .is_err()
    );
}

/// The expectations of L2 hold for a listing of the kind its kernel should compile to,
/// and fail for one where the compiler folded the chains away.
#[test]
fn the_throughput_expectations_judge_a_listing() {
    let w = made("valu", r#"{"op": "fma", "chains": 2, "unroll": 2}"#);
    let mut good = Listing::parse(crate::lab::isa::fixtures::SHADER_MAIN);
    good.add_statistics(crate::lab::isa::fixtures::STATS);
    assert_eq!(judge(&good, &w.rules()), Verdict::Pass);
    let more = made("valu", r#"{"op": "fma", "chains": 4, "unroll": 2}"#);
    assert!(matches!(judge(&good, &more.rules()), Verdict::Fail(why) if why.contains("4 found")));
    let wave64 = made(
        "valu",
        r#"{"op": "fma", "chains": 2, "unroll": 2, "wave": 64}"#,
    );
    assert!(matches!(judge(&good, &wave64.rules()), Verdict::Fail(why) if why.contains("wave")));
}

#[test]
fn the_reference_kernel_is_a_throughput_kernel() {
    let w = workload("valu", &reference()).expect("the reference");
    assert_eq!(w.ops(), 64);
    assert_eq!(w.kernel().group, 256);
}
