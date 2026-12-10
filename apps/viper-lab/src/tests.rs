//! The lab over a synthetic console container: a compute program written
//! here instruction by instruction (the encodings of larp-shader's
//! `loop_exit_tests`), packed as the console's compiler packs one
//! (`larp_shader::native`). No title's data.

use std::path::{Path, PathBuf};

use larp_shader::gfx10;

use crate::json::Json;
use crate::{console, dump, report, strategy, translate};

const VCC: u32 = 106;
const EXEC_LO: u32 = 126;
/// A VGPR as a source operand.
const V: u32 = 256;
const fn inline(n: u32) -> u32 {
    128 + n
}
const fn s_mov_b32(sdst: u32, src0: u32) -> u32 {
    0xBE80_0300 | sdst << 16 | src0
}
const fn sop1(op: u32, sdst: u32, src0: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | op << 8 | src0
}
const fn sop2(op: u32, sdst: u32, src0: u32, src1: u32) -> u32 {
    0x8000_0000 | op << 23 | sdst << 16 | src1 << 8 | src0
}
const fn sopc(op: u32, src0: u32, src1: u32) -> u32 {
    0xBF00_0000 | op << 16 | src1 << 8 | src0
}
/// A branch `op` over the next `words` words (back: negative).
const fn branch(op: u32, words: i16) -> u32 {
    0xBF80_0000 | op << 16 | words as u16 as u32
}
/// `vdst` of `v_readfirstlane_b32` is an SGPR.
const fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src0
}
const fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
    op << 25 | vdst << 17 | (vsrc1 & 0xFF) << 9 | src0
}
const fn vopc(op: u32, src0: u32, vsrc1: u32) -> u32 {
    0x7C00_0000 | op << 17 | (vsrc1 & 0xFF) << 9 | src0
}
const S_ADD_U32: u32 = 0x00;
const S_AND_B32: u32 = 0x0E;
const S_AND_SAVEEXEC_B32: u32 = 0x3C;
const S_CMP_EQ_U32: u32 = 0x06;
const S_BRANCH: u32 = 0x02;
const S_CBRANCH_SCC1: u32 = 0x05;
const S_CBRANCH_EXECZ: u32 = 0x08;
const V_MOV_B32: u32 = 0x01;
const V_READFIRSTLANE_B32: u32 = 0x02;
const V_CNDMASK_B32: u32 = 0x01;
const V_MUL_LEGACY_F32: u32 = 0x07;
const V_MIN_U32: u32 = 0x13;
const V_LSHLREV_B32: u32 = 0x1A;
const V_AND_B32: u32 = 0x1B;
const V_OR_B32: u32 = 0x1C;
const V_ADD_NC_U32: u32 = 0x25;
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
pub(crate) fn words(scale: u32) -> Vec<u32> {
    let mut w = prologue();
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
    w.extend(STORE);
    w
}

/// The group id to s21, the output buffer's descriptor to s[8:11].
fn prologue() -> Vec<u32> {
    // s_load_dwordx4 s[8:11], s[4:5], 0
    let load = [0x3D << 26 | 0x02 << 18 | 8 << 6 | 4 >> 1, 125 << 25];
    [s_mov_b32(21, 5), s_mov_b32(5, inline(0)), load[0], load[1]].into()
}

/// `buffer_store_dword v4, v5, s[8:11], 0 offen`, `s_endpgm`.
const STORE: [u32; 3] = [
    0xE000_0000 | 0x1C << 18 | 1 << 12,
    0x80 << 24 | (8 >> 2) << 16 | 4 << 8 | 5,
    0xBF81_0000,
];

/// Programs of the same frame as [`words`], each storing `v4` at its
/// thread's index, by what their code does to the scalar s22 it reads at
/// the end:
/// - `masked`: written in a region only the lanes of a mask run (a
///   compare of the thread's id, `s_and_saveexec_b32`, `s_cbranch_execz`);
/// - `uniform`: written in a region the whole wave runs or skips (a
///   compare of a root constant, `s_cbranch_scc1`);
/// - `lane_loop`: counted up in a loop each lane leaves on its own count;
/// - `first_lane`: the first lane's value of a VGPR.
pub(crate) fn programs() -> Vec<(&'static str, Vec<u32>)> {
    let masked = [
        s_mov_b32(22, inline(3)),
        vopc(V_CMP_GT_U32, inline(8), V),
        sop1(S_AND_SAVEEXEC_B32, 20, VCC),
        branch(S_CBRANCH_EXECZ, 1),
        s_mov_b32(22, inline(7)),
        s_mov_b32(EXEC_LO, 20),
        vop1(V_MOV_B32, 4, 22),
    ];
    let uniform = [
        s_mov_b32(22, inline(3)),
        sopc(S_CMP_EQ_U32, 0, inline(0)),
        branch(S_CBRANCH_SCC1, 1),
        s_mov_b32(22, inline(7)),
        vop1(V_MOV_B32, 4, 22),
    ];
    let lane_loop = [
        vop2(V_AND_B32, 2, inline(15), V),
        vop1(V_MOV_B32, 3, inline(0)),
        s_mov_b32(22, inline(0)),
        s_mov_b32(20, EXEC_LO),
        vopc(V_CMP_GT_U32, V + 2, V + 3),
        sop2(S_AND_B32, EXEC_LO, EXEC_LO, VCC),
        branch(S_CBRANCH_EXECZ, 3),
        vop2(V_ADD_NC_U32, 3, inline(1), V + 3),
        sop2(S_ADD_U32, 22, 22, inline(1)),
        branch(S_BRANCH, -6),
        s_mov_b32(EXEC_LO, 20),
        vop2(V_ADD_NC_U32, 4, 22, V + 3),
    ];
    let first_lane = [
        vop2(V_AND_B32, 2, inline(3), V),
        vop1(V_READFIRSTLANE_B32, 22, V + 2),
        vop2(V_ADD_NC_U32, 4, 22, V),
    ];
    let program = |body: &[u32]| {
        let mut w = prologue();
        w.extend(body);
        w.push(vop2(V_LSHLREV_B32, 5, inline(2), V));
        w.extend(STORE);
        w
    };
    vec![
        ("masked", program(&masked)),
        ("uniform", program(&uniform)),
        ("lane_loop", program(&lane_loop)),
        ("first_lane", program(&first_lane)),
    ]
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
pub(crate) fn container(code: &[u32]) -> Vec<u8> {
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

/// Writes the program `code` in `dir` as a dump has it; its key.
fn dump_program(dir: &Path, code: &[u32]) -> String {
    let bytes = container(code);
    let key = dump::program(Path::new("x"), &bytes).unwrap().key;
    std::fs::write(dir.join(format!("{key}.cdxil")), bytes).unwrap();
    key
}

/// A folder of this test's own, holding `programs` as a dump has them, and
/// their keys.
fn dump_dir(test: &str, programs: &[Vec<u32>]) -> (PathBuf, Vec<String>) {
    let dir = std::env::temp_dir().join(format!("viper-lab-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("dump")).unwrap();
    let keys = programs
        .iter()
        .map(|code| dump_program(&dir.join("dump"), code))
        .collect();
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

/// The two words of a VOP3 instruction.
const fn vop3(op: u32, vdst: u32, src0: u32, src1: u32, src2: u32) -> [u32; 2] {
    [0xD400_0000 | op << 16 | vdst, src2 << 18 | src1 << 9 | src0]
}

/// The question of `docs/viper/vir-design.md`, T3: how often VOP2 `0x06`
/// and VOP3 `0x140` occur, by their numbers, beside the decoder's names.
#[test]
fn opcodes_are_counted_by_class_and_number() {
    const V_MAC_LEGACY_F32: u32 = 0x06;
    const V_MAD_LEGACY_F32: u32 = 0x140;
    let mut legacy = prologue();
    legacy.push(vop2(V_MAC_LEGACY_F32, 6, V + 2, V + 3));
    legacy.extend(vop3(V_MAD_LEGACY_F32, 6, V + 1, V + 2, V + 3));
    // A VOP2 opcode in its VOP3 form.
    legacy.extend(vop3(0x100 + V_MUL_LEGACY_F32, 6, V + 1, V + 2, inline(0)));
    legacy.extend(STORE);
    let (dir, _) = dump_dir("opcodes", &[words(8), words(9), legacy]);
    let dump = [dir.join("dump")];
    let rows = |only: &[&str]| {
        let only: Vec<String> = only.iter().map(|m| (*m).to_owned()).collect();
        console::opcodes(&dump, &only, Some(&dir)).unwrap();
        let doc = read(&dir.join("opcodes.json"));
        assert_eq!(doc.get("programs").num(), Some(3.0));
        assert_eq!(doc.get("not_decoded").num(), Some(0.0));
        // Fourteen instructions in each of the two, eight in the third.
        assert_eq!(doc.get("instructions").num(), Some(36.0));
        let Json::Arr(rows) = doc.get("opcodes") else {
            panic!("no rows in {doc:?}");
        };
        let field = |row: &Json, name: &str| row.get(name).num().unwrap() as u32;
        let row = |row: &Json| {
            let text = |name: &str| row.get(name).str().unwrap().to_owned();
            let share = row.get("share_pct").num().unwrap();
            assert!((share - 100.0 * f64::from(field(row, "count")) / 36.0).abs() < 1e-3);
            (
                text("mnemonic"),
                text("class"),
                field(row, "opcode"),
                field(row, "count"),
            )
        };
        rows.iter().map(row).collect::<Vec<_>>()
    };
    let row = |mnemonic: &str, class: &str, opcode: u32, count: u32| {
        (mnemonic.to_owned(), class.to_owned(), opcode, count)
    };

    let all = rows(&[]);
    assert_eq!(all.iter().map(|r| r.3).sum::<u32>(), 36);
    // Three in each of the two, the prologue's two in the third.
    assert_eq!(all[0], row("s_mov_b32", "SOP1", 0x03, 8));
    assert!(all.windows(2).all(|w| w[0].3 >= w[1].3));
    assert!(all.contains(&row("v_mac_legacy_f32", "VOP2", 0x06, 1)));
    assert!(all.contains(&row("buffer_store_dword", "MUBUF", 0x1C, 3)));

    let asked = rows(&[
        "v_mac_legacy_f32",
        "v_mad_legacy_f32",
        "v_mul_legacy_f32",
        "v_fma_f32",
    ]);
    assert_eq!(
        asked,
        [
            row("v_mul_legacy_f32", "VOP2", 0x07, 2),
            row("v_mac_legacy_f32", "VOP2", 0x06, 1),
            row("v_mad_legacy_f32", "VOP3", 0x140, 1),
            row("v_mul_legacy_f32", "VOP3", 0x107, 1),
            row("v_mac_legacy_f32", "VOP3", 0x106, 0),
            row("v_fma_f32", "VOP3", 0x14B, 0),
        ]
    );
    let unknown = ["v_no_such_thing".to_owned()];
    assert!(console::opcodes(&dump, &unknown, None).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The whole of a run but the outside compiler: console statistics, a
/// translation in this process as a worker makes it, the report, and the
/// report again.
#[test]
fn a_dump_goes_through_to_the_same_report_twice() {
    let (dir, keys) = dump_dir("run", &[words(8), words(9)]);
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
        assert_eq!(dxil.get("scalar_escapes").num(), Some(0.0));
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

/// The divergence model over modules the real translator made. A scalar
/// written where only the lanes of a mask run is a join the model finds
/// divergent with nothing divergent coming in, and a value more in a vector
/// register than the same code behind a branch of the whole wave; a scalar
/// counted in a loop lanes leave apart is each lane's own after it.
#[test]
fn a_scalar_joined_behind_a_lane_branch_is_reported() {
    let programs = programs();
    let code: Vec<_> = programs.iter().map(|p| p.1.clone()).collect();
    let (dir, keys) = dump_dir("divergence", &code);
    let dump = [dir.join("dump")];
    console::run(&dump, Some(&dir)).unwrap();
    translate::worker(&dump, &dir.join("base"), false, 2).unwrap();
    let limits = report::Thresholds {
        instructions_pct: 1.0,
        vgprs: 8.0,
        dxil_pct: 2.0,
    };
    let dirs = [dir.clone(), dir.join("base")];
    report::run(&dirs, None, None, None, 50, &limits).unwrap();
    let report = read(&dir.join("report.json"));
    let of = |name: &str, path: &str| {
        let n = programs.iter().position(|p| p.0 == name).unwrap();
        let dxil = report.get("programs").get(&keys[n]).get("dxil");
        dxil.at(path)
            .num()
            .unwrap_or_else(|| panic!("{name}: no {path} in {dxil:?}"))
    };
    assert!(of("masked", "divergence/branches/divergent") >= 1.0);
    assert!(of("masked", "divergence/phis/sync") >= 1.0);
    assert_eq!(of("uniform", "divergence/branches/divergent"), 0.0);
    assert_eq!(of("uniform", "divergence/phis/sync"), 0.0);
    assert!(of("uniform", "divergence/phis/uniform") >= 1.0);
    assert!(of("masked", "max_live/vector") > of("uniform", "max_live/vector"));
    assert!(of("lane_loop", "divergence/branches/divergent") >= 1.0);
    assert!(of("lane_loop", "divergence/phis/temporal") >= 1.0);
    assert_eq!(of("first_lane", "divergence/branches/divergent"), 0.0);
    let mut joins = 0.0;
    for (name, _) in &programs {
        // Each thread stores at its own index: a vector at least.
        assert!(of(name, "max_live/vector") >= 1.0, "{name}");
        let apart = of(name, "max_live/scalar") + of(name, "max_live/vector");
        assert!(apart >= of(name, "max_live/total"), "{name}");
        assert_eq!(of(name, "divergence/loads/divergent"), 0.0, "{name}");
        joins += of(name, "divergence/phis/sync");
    }
    assert_eq!(
        report.at("totals/dxil/divergence/phis/sync").num(),
        Some(joins)
    );
    assert_eq!(
        report.at("host/LAB_UNIFORM_READONLY_LOADS").num(),
        Some(1.0)
    );
    let page = std::fs::read_to_string(dir.join("report.md")).unwrap();
    assert!(page.contains("Divergence model of the DXIL"), "{page}");
    assert!(
        page.contains("| live scalar | live vector | parked joins |"),
        "{page}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The partition verdict of each program and their summary, weighted by the card's
/// milliseconds: a scalar read outside the mask it was written under (in a skipped region,
/// in a loop lanes leave apart) and a first-lane read need the console's waves; a scalar
/// joined behind a branch of the whole wave does not.
#[test]
fn the_partition_verdicts_are_reported_by_gpu_time() {
    let programs = programs();
    let code: Vec<_> = programs.iter().map(|p| p.1.clone()).collect();
    let (dir, keys) = dump_dir("partition", &code);
    translate::worker(&[dir.join("dump")], &dir.join("base"), false, 2).unwrap();
    let dxil = read(&dir.join("base/dxil.json"));
    let times: std::collections::BTreeMap<String, f64> =
        keys.iter().enumerate().map(|(n, key)| (key.clone(), (n + 1) as f64)).collect();
    let report = report::build(&Json::Null, &dxil, &Json::Null, Some(&times));
    let of = |name: &str| {
        let n = programs.iter().position(|p| p.0 == name).unwrap();
        let found = report.get("programs").get(&keys[n]).at("dxil/partition");
        (found.get("verdict").str().unwrap().to_owned(), found.get("why").str().unwrap().to_owned(), times[&keys[n]])
    };
    let escape = larp_shader::emit::partition::ESCAPE;
    assert_eq!(of("uniform").0, "invariant");
    assert_eq!((of("masked").0.as_str(), of("masked").1.as_str()), ("needs console waves", escape));
    assert_eq!((of("lane_loop").0.as_str(), of("lane_loop").1.as_str()), ("needs console waves", escape));
    assert_eq!(of("first_lane").0, "needs console waves");
    let Json::Arr(rows) = report.at("totals/partition") else { panic!("no summary") };
    let row = |verdict: &str, why: &str| rows.iter().find(|r| r.get("verdict").str() == Some(verdict) && r.get("why").str() == Some(why)).unwrap();
    assert_eq!(row("needs console waves", escape).get("programs").num(), Some(2.0));
    assert_eq!(row("needs console waves", escape).get("gpu_ms").num(), Some(of("masked").2 + of("lane_loop").2));
    assert_eq!(row("invariant", "").get("gpu_ms").num(), Some(of("uniform").2));
    let page = report::markdown(&report, 10, None);
    assert!(page.contains("## Partition invariance") && page.contains(&format!("| needs console waves | {escape} | 2 |")), "{page}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A strategy's switches are its own: one the shell sets is not taken, and the
/// strategy's comes first. The host model comes from the strategy, else the
/// shell; the settings recorded are those the translator takes.
#[test]
fn a_strategy_takes_its_switches_from_itself_alone() {
    let s = strategy::Strategy {
        name: "mine".into(),
        env: vec![
            ("LARP_FMA_FORM".into(), "split".into()),
            ("LAB_HOST_AMD".into(), "0".into()),
        ],
    };
    let shell = |key: &str| {
        let set = [
            ("LARP_SHADER_OPT", "0"),
            ("LARP_FMA_FORM", "fast"),
            ("LARP_HOST_MAX_WAVE", "32"),
            ("LAB_HOST_AMD", "1"),
        ];
        set.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned())
    };
    let vars = translate::strategy_vars(&s, shell);
    assert_eq!(vars("LARP_FMA_FORM").as_deref(), Some("split"));
    assert_eq!(vars("LARP_SHADER_OPT"), None);
    assert_eq!(vars("LARP_HOST_MAX_WAVE").as_deref(), Some("32"));
    assert_eq!(vars("LAB_HOST_AMD").as_deref(), Some("0"));
    let v = translate::variant(Some("mine"), &vars);
    let settings: std::collections::BTreeMap<_, _> = v.options.settings().into_iter().collect();
    assert_eq!(settings["LARP_FMA_FORM"], "split");
    assert_eq!(settings["LARP_SHADER_OPT"], "127");
    assert_eq!(settings["host.max_wave"], "32");
    assert_eq!(settings["host.amd"], "0");
    assert_eq!(v.switches, Json::obj([("LARP_FMA_FORM", Json::from("split"))]));
}

/// Where the worker of [`strategies_in_this_process_write_what_their_own_processes_write`]
/// reads its dump and writes its `dxil.json`.
const WORKER_DUMP: &str = "VIPER_LAB_TEST_DUMP";
const WORKER_OUT: &str = "VIPER_LAB_TEST_OUT";

/// One strategy's own process, as `translate --isolate` starts `worker`.
#[test]
#[ignore = "the worker process of strategies_in_this_process_write_what_their_own_processes_write"]
fn a_strategy_in_its_own_process() {
    let (Some(dump), Some(out)) = (std::env::var_os(WORKER_DUMP), std::env::var_os(WORKER_OUT)) else {
        return;
    };
    translate::worker(&[PathBuf::from(dump)], Path::new(&out), false, 2).unwrap();
}

/// The strategies translated in this process, each in a scope of its options, write
/// the very `dxil.json` each one's own process writes with the environment
/// `--isolate` gives it.
#[test]
fn strategies_in_this_process_write_what_their_own_processes_write() {
    let mut code: Vec<_> = programs().into_iter().map(|(_, code)| code).collect();
    code.push(words(8));
    let (dir, _) = dump_dir("isolate", &code);
    let dump = dir.join("dump");
    let names = ["base", "opt-0", "legacy-or", "fma-split", "amd-widen-all", "wave-flow-proven", "wave32"];
    let names = names.map(String::from);
    translate::run(std::slice::from_ref(&dump), &names, None, &dir.join("here"), false, 2, false).unwrap();
    let exe = std::env::current_exe().unwrap();
    for s in strategy::resolve(&names, None).unwrap() {
        let mut worker = std::process::Command::new(&exe);
        worker.args(["tests::a_strategy_in_its_own_process", "--exact", "--ignored", "--test-threads=1"]);
        translate::worker_env(&mut worker, &s);
        worker.env(WORKER_DUMP, &dump).env(WORKER_OUT, dir.join("own").join(&s.name));
        let out = worker.output().unwrap();
        assert!(out.status.success(), "{}: {}", s.name, String::from_utf8_lossy(&out.stdout));
        let here = std::fs::read(dir.join("here").join(&s.name).join("dxil.json")).unwrap();
        let own = std::fs::read(dir.join("own").join(&s.name).join("dxil.json")).unwrap();
        assert!(here == own, "{}: this process and its own write otherwise", s.name);
    }
    let settings = |name: &str| read(&dir.join("here").join(name).join("dxil.json"));
    assert_eq!(settings("opt-0").at("settings/LARP_SHADER_OPT").str(), Some("0"));
    assert_eq!(settings("wave32").at("settings/host.max_wave").str(), Some("32"));
    assert_eq!(settings("base").at("settings/host.max_wave").str(), Some("64"));
    assert_ne!(settings("base").get("settings_digest"), settings("opt-0").get("settings_digest"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every synthetic program as a dump in the folder `VIPER_LAB_DUMP` names,
/// with a line of key and name each: for a run of the lab over them.
#[test]
#[ignore = "writes a dump: set VIPER_LAB_DUMP to a folder"]
fn the_synthetic_programs_as_a_dump() {
    let dir = PathBuf::from(std::env::var_os("VIPER_LAB_DUMP").expect("VIPER_LAB_DUMP"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut all = vec![("scale_8", words(8)), ("scale_9", words(9))];
    all.extend(programs());
    for (name, code) in all {
        println!("{} {name}", dump_program(&dir, &code));
    }
}

/// The constant factors of the legacy products, by kind: an inline integer
/// 1-64 is a denormal float (docs/viper/lab/preuves-smt.md).
#[test]
fn legacy_constant_factors_are_counted_by_kind() {
    const V_MAD_LEGACY_F32: u32 = 0x140;
    const INLINE_ONE_F32: u32 = 242;
    let mut legacy = prologue();
    legacy.push(vop2(V_MUL_LEGACY_F32, 6, inline(1), V + 3));
    legacy.extend(vop3(V_MAD_LEGACY_F32, 6, V + 1, inline(0), INLINE_ONE_F32));
    legacy.extend(STORE);
    let (dir, _) = dump_dir("legacy-constants", &[legacy]);
    console::legacy_constants(&[dir.join("dump")], Some(&dir)).unwrap();
    let doc = read(&dir.join("legacy_constants.json"));
    assert_eq!(doc.get("legacy_products").num(), Some(2.0));
    assert_eq!(doc.get("programs_with_denormal_constants").num(), Some(1.0));
    let factors = doc.get("constant_factors");
    for (kind, n) in [("inline integer 1 to 64", 1.0), ("inline zero", 1.0), ("inline float", 1.0)] {
        assert_eq!(factors.get(kind).num(), Some(n), "{kind}");
    }
}
