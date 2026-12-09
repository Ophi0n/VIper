//! The lab over a synthetic console container: a compute program written
//! here instruction by instruction (the encodings of larp-shader's
//! `loop_exit_tests`), packed as the console's compiler packs one
//! (`larp_shader::native`). No title's data.

use std::path::{Path, PathBuf};

use larp_shader::gfx10;

use crate::json::Json;
use crate::{console, dump, report, translate};

const EXEC_LO: u32 = 126;
/// A VGPR as a source operand.
const V: u32 = 256;
const fn inline(n: u32) -> u32 {
    128 + n
}
const fn s_mov_b32(sdst: u32, src0: u32) -> u32 {
    0xBE80_0300 | sdst << 16 | src0
}
const fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src0
}
const fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
    op << 25 | vdst << 17 | (vsrc1 & 0xFF) << 9 | src0
}
const fn vopc(op: u32, src0: u32, vsrc1: u32) -> u32 {
    0x7C00_0000 | op << 17 | (vsrc1 & 0xFF) << 9 | src0
}
const V_MOV_B32: u32 = 0x01;
const V_CNDMASK_B32: u32 = 0x01;
const V_MUL_LEGACY_F32: u32 = 0x07;
const V_MIN_U32: u32 = 0x13;
const V_LSHLREV_B32: u32 = 0x1A;
const V_AND_B32: u32 = 0x1B;
const V_OR_B32: u32 = 0x1C;
const V_CMP_GT_U32: u32 = 0xC4;

/// What the program below decodes to.
const MNEMONICS: [&str; 14] = [
    "s_mov_b32",
    "s_mov_b32",
    "s_load_dwordx4",
    "v_mov_b32",
    "v_and_b32",
    "v_or_b32",
    "v_min_u32",
    "v_mul_legacy_f32",
    "v_cmp_gt_u32",
    "v_cndmask_b32",
    "v_lshlrev_b32",
    "s_mov_b32",
    "buffer_store_dword",
    "s_endpgm",
];

/// A wave32 compute program of 64 threads a group. User SGPRs: s0..s3 root
/// constants, s4 the table of the output buffer; s5 the group id. Each
/// thread stores a value made of its id and its group at its index.
/// `scale` is the constant of one instruction: programs that differ by it
/// are different containers.
fn words(scale: u32) -> Vec<u32> {
    let mut w = vec![s_mov_b32(21, 5), s_mov_b32(5, inline(0))];
    // s_load_dwordx4 s[8:11], s[4:5], 0
    w.extend([0x3D << 26 | 0x02 << 18 | 8 << 6 | 4 >> 1, 125 << 25]);
    w.extend([
        vop1(V_MOV_B32, 1, inline(0)),
        vop2(V_AND_B32, 2, inline(3), V),
        vop2(V_OR_B32, 2, 21, V + 2),
        vop2(V_MIN_U32, 3, inline(scale), V + 2),
        vop2(V_MUL_LEGACY_F32, 6, V + 2, V + 3),
        vopc(V_CMP_GT_U32, inline(2), V + 2),
        vop2(V_CNDMASK_B32, 4, V + 6, V + 3),
        vop2(V_LSHLREV_B32, 5, inline(2), V),
        s_mov_b32(20, EXEC_LO),
    ]);
    // buffer_store_dword v4, v5, s[8:11], 0 offen
    w.extend([
        0xE000_0000 | 0x1C << 18 | 1 << 12,
        0x80 << 24 | (8 >> 2) << 16 | 4 << 8 | 5,
    ]);
    w.push(0xBF81_0000); // s_endpgm
    w
}

/// A zlib stream of `data` in stored blocks.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut chunks = data.chunks(0xFFFF).peekable();
    while let Some(chunk) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        out.extend((chunk.len() as u16).to_le_bytes());
        out.extend((!(chunk.len() as u16)).to_le_bytes());
        out.extend(chunk);
    }
    let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % 65521;
        (a, (b + a) % 65521)
    });
    out.extend((b << 16 | a).to_be_bytes());
    out
}

/// A console container holding the compute program `code`, by the layout
/// `larp_shader::native` documents.
fn container(code: &[u32]) -> Vec<u8> {
    const ABSENT: u64 = 0xDEAD_BEEF_DEAD_BEEF;
    const RECORD: usize = 0x68;
    const STAGE_DATA: usize = RECORD + 0x54;
    const LAYOUT: usize = STAGE_DATA + 0x34;
    const USED: usize = LAYOUT + 2 * 20;
    const CODE: usize = USED + 20;
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut payload = vec![0u8; CODE];
    let put32 = |p: &mut [u8], at: usize, v: u32| p[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put64 = |p: &mut [u8], at: usize, v: u64| p[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put64(&mut payload, 0, 6);
    for slot in (0x08..RECORD).step_by(8) {
        put64(
            &mut payload,
            slot,
            if slot == 0x60 { RECORD as u64 } else { ABSENT },
        );
    }
    put64(&mut payload, RECORD, CODE as u64);
    put64(&mut payload, RECORD + 0x08, code.len() as u64);
    put32(&mut payload, RECORD + 0x14, 1 << 5); // wave32
    put64(&mut payload, RECORD + 0x28, LAYOUT as u64);
    put64(&mut payload, RECORD + 0x30, USED as u64);
    put32(&mut payload, RECORD + 0x38, 2);
    put32(&mut payload, RECORD + 0x3c, 1);
    put32(&mut payload, RECORD + 0x50, 8); // VGPRs
    put32(&mut payload, STAGE_DATA + 0x24, 5 << 1 | 1 << 7); // 5 user SGPRs, the group id in s5
    put32(&mut payload, STAGE_DATA + 0x28, 64);
    put32(&mut payload, STAGE_DATA + 0x2c, 1);
    put32(&mut payload, STAGE_DATA + 0x30, 1);
    // Root constants in s0..s3 (slot 0), a table in s4 (slot 1).
    put32(&mut payload, LAYOUT + 8, 4);
    put32(&mut payload, LAYOUT + 20, 3);
    put32(&mut payload, LAYOUT + 20 + 8, 1);
    payload[LAYOUT + 20 + 16] = 4;
    payload[LAYOUT + 20 + 17] = 1;
    // The table's first descriptor: a UAV of four dwords.
    payload[USED..USED + 2].copy_from_slice(&[3, 3]);
    payload[USED + 16..USED + 19].copy_from_slice(&[4, 4, 1]);
    payload.extend(&code);

    let mut fssm = b"FSSM".to_vec();
    fssm.extend(0x101u32.to_le_bytes());
    fssm.extend((payload.len() as u64).to_le_bytes());
    fssm.extend(&payload);
    let packed = stored(&fssm);
    let mut blob = b"XBCH".to_vec();
    blob.extend(3u32.to_le_bytes());
    blob.extend((packed.len() as u64).to_le_bytes());
    blob.extend((fssm.len() as u64).to_le_bytes());
    blob.extend(&packed);

    let mut part = vec![0u8; 0x18];
    part.extend(b"XDAT");
    for word in [1, 0x24, 0x0d, 0x30, blob.len() as u32] {
        part.extend(word.to_le_bytes());
    }
    part.extend(&blob);
    let mut dxbc = b"DXBC".to_vec();
    dxbc.extend([0; 16]);
    dxbc.extend([1, 0, 0, 0]);
    for word in [0x24 + 8 + part.len() as u32, 1, 0x24] {
        dxbc.extend(word.to_le_bytes());
    }
    dxbc.extend(b"DXIL");
    dxbc.extend((part.len() as u32).to_le_bytes());
    dxbc.extend(&part);
    dxbc
}

/// A folder of this test's own, holding the two programs as a dump has them.
fn dump_dir(test: &str) -> (PathBuf, Vec<String>) {
    let dir = std::env::temp_dir().join(format!("viper-lab-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("dump")).unwrap();
    let mut keys = Vec::new();
    for scale in [8, 9] {
        let bytes = container(&words(scale));
        let key = dump::program(Path::new("x"), &bytes).unwrap().key;
        std::fs::write(dir.join("dump").join(format!("{key}.cdxil")), bytes).unwrap();
        keys.push(key);
    }
    keys.sort();
    (dir, keys)
}

fn read(path: &Path) -> Json {
    Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_program_decodes_back_to_what_was_encoded() {
    let code: Vec<u8> = words(8).iter().flat_map(|w| w.to_le_bytes()).collect();
    let names: Vec<_> = gfx10::decode(&code)
        .unwrap()
        .iter()
        .map(|i| i.name().unwrap())
        .collect();
    assert_eq!(names, MNEMONICS);
}

#[test]
fn a_container_is_found_by_its_hash_and_stage() {
    let bytes = container(&words(8));
    let mut file = bytes.clone();
    file.extend(b"what follows a container is not part of it");
    let p = dump::program(Path::new("x.cdxil"), &file).unwrap();
    assert_eq!(
        p.key,
        format!("{}.compute", &blake3::hash(&bytes).to_hex()[..16])
    );
    assert_eq!(p.container, bytes);
    assert!(!p.native.wave64);
    assert_eq!(p.native.code.len(), 4 * words(8).len());
    assert!(dump::program(Path::new("x"), b"DXBC and nothing more").is_none());
}

#[test]
fn console_statistics_are_those_of_the_code() {
    let p = dump::program(Path::new("x"), &container(&words(8))).unwrap();
    let l = console::listing(&p.native).unwrap();
    assert_eq!(l.counts.instructions, MNEMONICS.len() as u64);
    assert_eq!(l.code_bytes, 4 * 16);
    // v0..v6 and s0..s21 are named; the header says 8 VGPRs.
    assert_eq!((l.vgprs_seen, l.sgprs_seen), (7, 22));
    assert_eq!((l.vgprs(), l.sgprs()), (8, 22));
    assert_eq!(l.stated["wave"], 32);
    let classes = l.counts.classes_json();
    for (class, n) in [
        ("scalar", 5.0),
        ("vector", 8.0),
        ("compare", 1.0),
        ("select", 1.0),
        ("min_max", 1.0),
        ("unsigned_min", 1.0),
        ("scalar_load", 1.0),
        ("store", 1.0),
        ("legacy", 1.0),
        ("lane_read", 0.0),
        ("branch", 0.0),
    ] {
        assert_eq!(classes.get(class).num(), Some(n), "{class}");
    }
}

/// The whole of a run but the outside compiler: console statistics, a
/// translation in this process as a worker makes it, the report, and the
/// report again.
#[test]
fn a_dump_goes_through_to_the_same_report_twice() {
    let (dir, keys) = dump_dir("run");
    let dump = [dir.join("dump")];
    let report_of = |run: &Path| {
        console::run(&dump, Some(run)).unwrap();
        translate::worker(&dump, &run.join("base"), true, 2).unwrap();
        let dirs = [run.to_owned(), run.join("base")];
        let limits = report::Thresholds {
            instructions_pct: 1.0,
            vgprs: 8.0,
            dxil_pct: 2.0,
        };
        let regressed = report::run(&dirs, None, None, None, 50, &limits).unwrap();
        assert!(!regressed);
        (
            std::fs::read(run.join("report.json")).unwrap(),
            std::fs::read(run.join("report.md")).unwrap(),
        )
    };
    let first = report_of(&dir.join("one"));
    assert_eq!(first, report_of(&dir.join("two")));

    let report = read(&dir.join("one/report.json"));
    assert_eq!(report.at("totals/programs").num(), Some(2.0));
    assert_eq!(report.at("totals/translated").num(), Some(2.0));
    assert_eq!(report.at("host/LAB_HOST_RDNA2").num(), Some(1.0));
    for key in &keys {
        let p = report.get("programs").get(key);
        assert_eq!(p.at("console/instructions").num(), Some(14.0), "{key}");
        let dxil = p.get("dxil");
        assert!(dxil.get("error").is_null(), "{key}: {dxil:?}");
        let emitted = std::fs::read(dir.join("one/base").join(format!("{key}.dxil"))).unwrap();
        assert_eq!(dxil.get("dxil_bytes").num(), Some(emitted.len() as f64));
        let kinds = dxil.get("kinds");
        let all: f64 = kinds.fields().filter_map(|(_, n)| n.num()).sum();
        assert_eq!(dxil.get("instructions").num(), Some(all));
        assert!(kinds.get("call").num() >= Some(1.0), "{kinds:?}");
        assert!(
            dxil.get("calls")
                .fields()
                .any(|(name, _)| name.starts_with("rawBufferStore.")),
            "{dxil:?}"
        );
        assert!(dxil.get("blocks").num() >= Some(1.0));
        assert!(dxil.at("max_live/total").num() >= Some(1.0));
        assert_eq!(p.at("potential/basis").str(), Some("dxil"));
        assert_eq!(p.at("waves_per_simd/console").num(), Some(16.0));
    }

    // The run's own report as its baseline: nothing changed.
    let baseline = dir.join("one/report.json");
    let limits = report::Thresholds {
        instructions_pct: 1.0,
        vgprs: 8.0,
        dxil_pct: 2.0,
    };
    let dirs = [dir.join("two"), dir.join("two/base")];
    assert!(!report::run(&dirs, None, Some(&baseline), None, 50, &limits).unwrap());
    assert!(
        std::fs::read_to_string(dir.join("two/report.md"))
            .unwrap()
            .contains("0 regressions, 0 improvements, 2 programs unchanged")
    );

    // A translation as the dump's own `.dxil` beside the container is told.
    let dumped = dir.join("dump").join(format!("{}.dxil", keys[0]));
    std::fs::copy(
        dir.join("one/base").join(format!("{}.dxil", keys[0])),
        &dumped,
    )
    .unwrap();
    std::fs::write(
        dir.join("dump").join(format!("{}.dxil", keys[1])),
        b"DXBC other",
    )
    .unwrap();
    translate::worker(&dump, &dir.join("three"), false, 1).unwrap();
    let programs = read(&dir.join("three/dxil.json"));
    assert_eq!(
        programs.at("programs").get(&keys[0]).get("matches_dump"),
        &Json::Bool(true)
    );
    assert_eq!(
        programs.at("programs").get(&keys[1]).get("matches_dump"),
        &Json::Bool(false)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
