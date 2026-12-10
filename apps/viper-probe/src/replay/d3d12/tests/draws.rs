//! A synthetic draw replayed: an HLSL vertex and pixel pair over an 8x8 quad into an
//! integer target written, a float target added to and a depth target tested and written,
//! the pixel stage reading a texture through a table and root constants at the register
//! the vertex stage's use too. Then the pixel stage's variants: compiled otherwise and
//! equal (`ok`), writing otherwise (`output-mismatch`), binding otherwise or taking other
//! inputs (`incompatible-binding`); and, on WARP, a timed smoke replay.

use std::path::Path;

use viper_capture::synthetic::draw::{self, D32_FLOAT, Plane, R32_FLOAT, R32_UINT, SyntheticDraw};
use viper_capture::{Package, Verdict};

use super::{compile_as, folder, say, timed_records, variant, verdict};
use crate::bench::Bench;
use crate::cli::Choice;
use crate::dxc::Dxc;
use crate::lab::record::Status;

const SIDE: u32 = 8;
const DEPTH: f32 = 0.25;
const K: u32 = 7;
const SCALE: u32 = 3;

const VERTEX: &str = "
cbuffer V : register(b0, space0) { float depth; }
float4 main(float4 p : POSITION) : SV_Position { return float4(p.xy, depth, 1); }
";

const PIXEL: &str = "
cbuffer P : register(b0, space0) { uint k; uint scale; }
Texture2D<uint> tex : register(t0, space0);
struct Out { uint a : SV_Target0; float b : SV_Target1; };
Out main(float4 pos : SV_Position) {
    uint2 p = uint2(pos.xy);
    Out o;
    o.a = tex.Load(int3(p, 0)) * scale + k;
    o.b = float(p.x + p.y);
    return o;
}
";

const OTHER_WRITES: &str = "
cbuffer P : register(b0, space0) { uint k; uint scale; }
Texture2D<uint> tex : register(t0, space0);
struct Out { uint a : SV_Target0; float b : SV_Target1; };
Out main(float4 pos : SV_Position) {
    uint2 p = uint2(pos.xy);
    Out o;
    o.a = tex.Load(int3(p, 0)) * scale + k + 1;
    o.b = float(p.x + p.y);
    return o;
}
";

const OTHER_BINDS: &str = "
Texture2D<uint> tex : register(t1, space0);
struct Out { uint a : SV_Target0; float b : SV_Target1; };
Out main(float4 pos : SV_Position) {
    Out o;
    o.a = tex.Load(int3(uint2(pos.xy), 0));
    o.b = 0;
    return o;
}
";

const OTHER_INPUTS: &str = "
struct Out { uint a : SV_Target0; float b : SV_Target1; };
Out main(float4 pos : SV_Position, float2 uv : TEXCOORD0) {
    Out o;
    o.a = uint(uv.x);
    o.b = pos.x;
    return o;
}
";

fn dwords(values: impl IntoIterator<Item = u32>) -> Vec<u8> {
    values.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    dwords(values.into_iter().map(f32::to_bits))
}

fn texels() -> impl Iterator<Item = (u32, u32)> {
    (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE))
}

/// The package of the pair, what Rust says it draws as the expectation.
fn package(dir: &Path, vertex: &[u8], pixel: &[u8]) -> Package {
    let texture: Vec<u32> = (0..SIDE * SIDE).map(|i| i * 5 + 1).collect();
    let added: Vec<f32> = texels().map(|(x, y)| (x * 2 + y) as f32).collect();
    let s = SyntheticDraw {
        program: "synthetic-pixel",
        vertex,
        pixel,
        side: SIDE,
        positions: vec![
            [-1.0, -1.0, 0.0, 1.0],
            [-1.0, 1.0, 0.0, 1.0],
            [1.0, 1.0, 0.0, 1.0],
            [1.0, -1.0, 0.0, 1.0],
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        vertex_constants: vec![DEPTH.to_bits()],
        pixel_constants: vec![K, SCALE],
        texture: texture.clone(),
        targets: vec![
            Plane {
                format: R32_UINT,
                add: false,
                initial: dwords((0..SIDE * SIDE).map(|_| 0xdead)),
                expected: dwords(texture.iter().map(|t| t * SCALE + K)),
            },
            Plane {
                format: R32_FLOAT,
                add: true,
                initial: floats(added.iter().copied()),
                expected: floats(texels().zip(&added).map(|((x, y), a)| a + (x + y) as f32)),
            },
        ],
        depth: Some(Plane {
            format: D32_FLOAT,
            add: false,
            initial: floats((0..SIDE * SIDE).map(|_| 1.0)),
            expected: floats((0..SIDE * SIDE).map(|_| DEPTH)),
        }),
    };
    draw::write(dir, &s).expect("written");
    Package::open(dir).expect("read")
}

fn pair(dxc: &Dxc, dir: &Path) -> Package {
    let vertex = compile_as(dxc, dir, "draw-vertex", VERTEX, "vs_6_0", &[]);
    let pixel = compile_as(dxc, dir, "draw-pixel", PIXEL, "ps_6_0", &[]);
    package(&folder("draw"), &vertex, &pixel)
}

/// The pixel stage's variants on `bench`, each judged.
pub fn to_their_verdicts(bench: &mut Bench, adapter: &str, dxc: &Dxc, dir: &Path) {
    let p = pair(dxc, dir);
    let pixel = |name: &str, hlsl: &str, args: &[&str]| {
        variant(&p, name, compile_as(dxc, dir, name, hlsl, "ps_6_0", args))
    };
    let cases = [
        (super::super::super::base(&p, false).unwrap(), Verdict::Ok),
        (pixel("draw-unoptimised", PIXEL, &["-Od"]), Verdict::Ok),
        (
            pixel("draw-other-writes", OTHER_WRITES, &[]),
            Verdict::OutputMismatch,
        ),
        (
            pixel("draw-other-binds", OTHER_BINDS, &[]),
            Verdict::IncompatibleBinding,
        ),
        (
            pixel("draw-other-inputs", OTHER_INPUTS, &[]),
            Verdict::IncompatibleBinding,
        ),
    ];
    for (v, expected) in cases {
        assert_eq!(
            verdict(bench, adapter, &p, &v),
            expected,
            "{adapter}, draw, {}",
            v.name
        );
    }
}

/// `viper-probe replay --time --smoke` of the draw on WARP: the base, its twin and an equal
/// variant timed, the one that writes otherwise refused untimed; draws in the records.
pub fn timed(dxc: &Dxc, dir: &Path) {
    if Bench::open(Choice::Warp).is_err() {
        return;
    }
    let p = pair(dxc, dir);
    let unoptimised = dir.join("draw-unoptimised.dxil");
    compile_as(dxc, dir, "draw-unoptimised", PIXEL, "ps_6_0", &["-Od"]);
    let writes = dir.join("draw-other-writes.dxil");
    compile_as(dxc, dir, "draw-other-writes", OTHER_WRITES, "ps_6_0", &[]);
    let runs = timed_records(&p, &[&unoptimised, &writes], &[]);
    let named = |name: &str| {
        (runs.iter())
            .find(|r| r.variant.name.ends_with(name))
            .unwrap_or_else(|| panic!("no record of {name}"))
    };
    for name in ["base", "aa:base", "draw-unoptimised.dxil"] {
        let r = named(name);
        assert!(
            matches!(r.status, Status::Ok | Status::Timeout),
            "{name}: {:?} {:?}",
            r.status,
            r.reason
        );
        assert!(!r.samples.is_empty(), "{name}: no sample");
        assert!(r.conditions.contains_key("draws_per_sample"), "{name}");
        assert_eq!(r.bench.params.get("stage"), Some(&"pixel".into()), "{name}");
    }
    let refused = named("draw-other-writes.dxil");
    assert_eq!(refused.status, Status::Refused);
    assert!(refused.samples.is_empty());
    say(&format!(
        "timed draw replay on WARP: {} records",
        runs.len()
    ));
}
