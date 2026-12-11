//! [`super::Options`] and [`super::with_options`] against processes of the same environment and
//! host, on synthetic console compute programs ([`corpus`]) put through [`super::translate`]:
//!
//! - [`options_translate_as_a_process_of_their_environment`]: for each case ([`cases`]), a
//!   process started with the case's `LARP_*` variables and host translates the corpus without
//!   a scope and inside `with_options(&Options::from_env())` (the same bytes, or it fails);
//!   this process translates it inside a scope of `Options::from_vars` of the same variables
//!   and host. Both give the same bytes, program by program. Each case says whether it changes
//!   some program's bytes against its host's case without variables, so a switch the scope
//!   ignored would differ from the process that read it.
//! - [`a_b_a_on_one_thread`], [`threads_with_their_own_scopes`]: a thread's earlier scopes
//!   leave nothing behind, and threads in scopes of their own do not see each other's.
//! - [`every_switch_reaches_its_accessor`]: each switch, those no program here exercises
//!   (pixel, mesh and BVH programs, diagnostics builds) included, is what its accessor answers
//!   inside a scope.
//!
//! Mounted from outside `src`, like `difftest`, so the shader cache's key does not change
//! with it.

use std::collections::BTreeMap;

use super::{HostModel, Options, with_options};

const VCC: u32 = 106;
const EXEC: u32 = 126;
/// A VGPR as a source operand.
const V: u32 = 256;
const ONE: u32 = 242;
const MINUS_ONE: u32 = 193;
const S_ENDPGM: u32 = 0xBF81_0000;

const fn k(n: u32) -> u32 {
    128 + n
}
const fn sop1(op: u32, sdst: u32, src0: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | op << 8 | src0
}
const fn s_mov(sdst: u32, src0: u32) -> u32 {
    sop1(0x03, sdst, src0)
}
const fn sop2(op: u32, sdst: u32, src0: u32, src1: u32) -> u32 {
    0x8000_0000 | op << 23 | sdst << 16 | src1 << 8 | src0
}
const fn sopc(op: u32, src0: u32, src1: u32) -> u32 {
    0xBF00_0000 | op << 16 | src1 << 8 | src0
}
/// SOPP `op` with a branch over `words` words (back: negative).
const fn sopp(op: u32, words: i16) -> u32 {
    0xBF80_0000 | op << 16 | words as u16 as u32
}
const fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src0
}
const fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
    op << 25 | vdst << 17 | vsrc1 << 9 | src0
}
const fn vopc(op: u32, src0: u32, vsrc1: u32) -> u32 {
    0x7C00_0000 | op << 17 | vsrc1 << 9 | src0
}
const fn vop3(op: u32, vdst: u32, src0: u32, src1: u32) -> [u32; 2] {
    [0xD400_0000 | op << 16 | vdst, src1 << 9 | src0]
}
const fn vop3_3(op: u32, vdst: u32, src0: u32, src1: u32, src2: u32) -> [u32; 2] {
    [0xD400_0000 | op << 16 | vdst, src2 << 18 | src1 << 9 | src0]
}
/// SMEM `op s[sdata..], s[sbase..], offset` (bytes): 0 `s_load_dword`, 1 `x2`, 2 `x4`,
/// 8 `s_buffer_load_dword`.
const fn smem(op: u32, sdata: u32, sbase: u32, offset: u32) -> [u32; 2] {
    [0xF400_0000 | op << 18 | sdata << 6 | sbase >> 1, 125 << 25 | offset]
}

const S_ADD_U32: u32 = 0x00;
const S_BFM_B32: u32 = 0x24;
const S_AND_B32: u32 = 0x0E;
const S_MOV_B64: u32 = 0x04;
const S_BCNT1_I32_B64: u32 = 0x10;
const S_AND_SAVEEXEC_B64: u32 = 0x24;
const S_AND_SAVEEXEC_B32: u32 = 0x3C;
const S_CMP_EQ_U32: u32 = 0x06;
const S_BRANCH: u32 = 0x02;
const S_CBRANCH_SCC1: u32 = 0x05;
const S_CBRANCH_EXECZ: u32 = 0x08;
const V_MOV_B32: u32 = 0x01;
const V_READFIRSTLANE_B32: u32 = 0x02;
const V_CVT_F32_U32: u32 = 0x06;
const V_CVT_F16_F32: u32 = 0x0A;
const V_RCP_F32: u32 = 0x2A;
const V_CNDMASK_B32: u32 = 0x01;
const V_MUL_LEGACY_F32: u32 = 0x07;
const V_MIN_F32: u32 = 0x0F;
const V_MAX_F32: u32 = 0x10;
const V_MIN_U32: u32 = 0x13;
const V_LSHLREV_B32: u32 = 0x1A;
const V_AND_B32: u32 = 0x1B;
const V_OR_B32: u32 = 0x1C;
const V_ADD_NC_U32: u32 = 0x25;
const V_FMAC_F32: u32 = 0x2B;
const V_CVT_PKRTZ_F16_F32: u32 = 0x2F;
const V_CMP_GT_U32: u32 = 0xC4;
const V_MBCNT_LO_U32_B32: u32 = 0x365;
const V_MBCNT_HI_U32_B32: u32 = 0x366;
const V_CNDMASK_B32_E64: u32 = 0x101;
const V_MAD_U64_U32: u32 = 0x176;
const V_MUL_I32_I24: u32 = 0x09;
const V_MUL_U32_U24: u32 = 0x0B;
const V_MAD_U32_U24: u32 = 0x143;
const V_BFE_U32: u32 = 0x148;
const V_BFE_I32: u32 = 0x149;
const V_MED3_I32: u32 = 0x158;
const V_BFM_B32: u32 = 0x363;

/// A lane-mask skip of `region`: lanes whose thread id is 8 or more leave it out (`exec`
/// saved in `s[save..]`, 64-bit operations for a wave of 64).
fn skip(wave64: bool, save: u32, region: &[u32]) -> Vec<u32> {
    let (and_saveexec, restore) = match wave64 {
        true => (S_AND_SAVEEXEC_B64, sop1(S_MOV_B64, EXEC, save)),
        false => (S_AND_SAVEEXEC_B32, s_mov(EXEC, save)),
    };
    let head = [vopc(V_CMP_GT_U32, k(8), 0), sop1(and_saveexec, save, VCC), sopp(S_CBRANCH_EXECZ, region.len() as i16)];
    [&head[..], region, &[restore]].concat()
}

/// The synthetic programs: compute programs of 64 threads a group. User SGPRs: `s0..s3`
/// root constants, `s4` the table (two raw views and a constant view), `s5` the group id.
/// Each stores `v4` at its thread's index through the table's first view; each body is
/// there for some switches or host fields ([`cases`] names them).
fn corpus() -> Vec<(&'static str, bool, Vec<u32>)> {
    let legacy = vec![
        vop2(V_AND_B32, 2, k(3), V),
        vop2(V_OR_B32, 2, 21, V + 2),
        vop2(V_MIN_U32, 3, k(8), V + 2),
        vop2(V_MUL_LEGACY_F32, 6, V + 2, 3),
        vopc(V_CMP_GT_U32, k(2), 2),
        vop2(V_CNDMASK_B32, 4, V + 6, 3),
    ];
    let counts = vec![
        vop1(V_CVT_F32_U32, 2, V),
        vop2(V_AND_B32, 3, k(3), V),
        vop1(V_CVT_F32_U32, 3, V + 3),
        vop2(V_MUL_LEGACY_F32, 4, V + 2, 3),
    ];
    let fma = vec![vop1(V_CVT_F32_U32, 2, V), vop1(V_MOV_B32, 4, ONE), vop2(V_FMAC_F32, 4, V + 2, 2)];
    let rcp = vec![
        vop1(V_CVT_F32_U32, 2, V),
        vop1(V_RCP_F32, 3, V + 2),
        vop2(V_MAX_F32, 4, V + 3, 2),
        vop2(V_MIN_F32, 4, ONE, 4),
    ];
    let half = vec![
        vop1(V_CVT_F32_U32, 2, V),
        vop1(V_CVT_F16_F32, 3, V + 2),
        vop2(V_CVT_PKRTZ_F16_F32, 4, V + 2, 2),
        vop2(V_OR_B32, 4, V + 3, 4),
    ];
    let scalar_skip = |wave64: bool, save: u32| {
        [vec![s_mov(22, k(3))], skip(wave64, save, &[s_mov(22, k(7))]), vec![vop1(V_MOV_B32, 4, 22)]].concat()
    };
    let vector = [vec![vop1(V_MOV_B32, 4, k(3))], skip(false, 20, &[vop1(V_MOV_B32, 4, k(7))])].concat();
    let uniform = vec![
        s_mov(22, k(3)),
        sopc(S_CMP_EQ_U32, 0, k(0)),
        sopp(S_CBRANCH_SCC1, 1),
        s_mov(22, k(7)),
        vop1(V_MOV_B32, 4, 22),
    ];
    let lane_loop = vec![
        vop2(V_AND_B32, 2, k(15), V),
        vop1(V_MOV_B32, 3, k(0)),
        s_mov(22, k(0)),
        s_mov(20, EXEC),
        vopc(V_CMP_GT_U32, V + 2, 3),
        sop2(S_AND_B32, EXEC, EXEC, VCC),
        sopp(S_CBRANCH_EXECZ, 3),
        vop2(V_ADD_NC_U32, 3, k(1), 3),
        sop2(S_ADD_U32, 22, 22, k(1)),
        sopp(S_BRANCH, -6),
        s_mov(EXEC, 20),
        vop2(V_ADD_NC_U32, 4, 22, 3),
    ];
    let first_lane = vec![vop2(V_AND_B32, 2, k(3), V), vop1(V_READFIRSTLANE_B32, 22, V + 2), vop2(V_ADD_NC_U32, 4, 22, 0)];
    let lanes64 = [vop3(V_MBCNT_LO_U32_B32, 2, MINUS_ONE, k(0)), vop3(V_MBCNT_HI_U32_B32, 4, MINUS_ONE, V + 2)].concat();
    let count64 = vec![sop1(S_BCNT1_I32_B64, 22, EXEC), vop1(V_MOV_B32, 4, 22)];
    let mad64 = vec![
        vop1(V_MOV_B32, 1, k(0)),
        0xD400_0000 | V_MAD_U64_U32 << 16 | 20 << 8 | 2,
        V | V << 9 | V << 18,
        0xD400_0000 | V_CNDMASK_B32_E64 << 16 | 4,
        k(0) | k(1) << 9 | 20 << 18,
    ];
    let memory = [&smem(1, 12, 0, 16)[..], &smem(0, 14, 12, 0), &[vop1(V_MOV_B32, 4, 14)]].concat();
    let joined = [skip(false, 20, &smem(2, 8, 4, 32)), vec![vop1(V_MOV_B32, 4, V)]].concat();
    let constants = [&smem(2, 12, 4, 64)[..], &smem(8, 22, 12, 0), &[vop1(V_MOV_B32, 4, 22)]].concat();
    let integer = [
        &[vop2(V_MUL_U32_U24, 2, V, 0), vop2(V_MUL_I32_I24, 3, 21, 2)][..],
        &vop3_3(V_MAD_U32_U24, 2, V + 2, V + 3, V),
        &vop3_3(V_BFE_U32, 3, V + 2, V, k(5)),
        &vop3_3(V_BFE_I32, 2, V + 3, k(3), V),
        &vop3_3(V_MED3_I32, 3, V + 2, V + 3, V),
        &vop3(V_BFM_B32, 2, V, k(4)),
        &[sop2(S_BFM_B32, 22, 21, k(3)), vop2(V_ADD_NC_U32, 4, 22, 2), vop2(V_ADD_NC_U32, 4, V + 3, 4)],
    ]
    .concat();
    vec![
        ("legacy", false, legacy),
        ("counts", false, counts),
        ("fma", false, fma),
        ("rcp", false, rcp),
        ("half", false, half),
        ("masked", false, scalar_skip(false, 20)),
        ("masked64", true, scalar_skip(true, 24)),
        ("vector", false, vector),
        ("uniform", false, uniform),
        ("lane_loop", false, lane_loop),
        ("first_lane", false, first_lane.clone()),
        ("first_lane64", true, first_lane),
        ("lanes64", true, lanes64),
        ("count64", true, count64),
        ("mad64", false, mad64),
        ("memory", false, memory),
        ("joined", false, joined),
        ("constants", false, constants),
        ("integer", false, integer),
    ]
}

/// The program around `body`: the group id to `s21`, the table's first view to `s[8:11]`,
/// then `body`, then the store of `v4` at the thread's index
/// (`buffer_store_dword v4, v5, s[8:11], 0 offen`).
fn program(body: &[u32]) -> Vec<u32> {
    let head = [s_mov(21, 5), s_mov(5, k(0)), smem(2, 8, 4, 0)[0], smem(2, 8, 4, 0)[1]];
    let store = [vop2(V_LSHLREV_B32, 5, k(2), 0), 0xE000_0000 | 0x1C << 18 | 1 << 12, 0x80 << 24 | 2 << 16 | 4 << 8 | 5];
    [&head[..], body, &store, &[S_ENDPGM]].concat()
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

/// A console container holding the compute program `code` of [`corpus`]'s frame, by the
/// layout `crate::native` documents.
pub(super) fn container(code: &[u32], wave64: bool) -> Vec<u8> {
    const ABSENT: u64 = 0xDEAD_BEEF_DEAD_BEEF;
    const RECORD: usize = 0x68;
    const STAGE_DATA: usize = RECORD + 0x54;
    const LAYOUT: usize = STAGE_DATA + 0x34;
    const USED: usize = LAYOUT + 2 * 20;
    const VIEWS: [(u8, u32); 3] = [(3, 0), (3, 8), (2, 16)];
    const CODE: usize = USED + VIEWS.len() * 20;
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut payload = vec![0u8; CODE];
    let put32 = |p: &mut [u8], at: usize, v: u32| p[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put64 = |p: &mut [u8], at: usize, v: u64| p[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put64(&mut payload, 0, 6);
    for slot in (0x08..RECORD).step_by(8) {
        put64(&mut payload, slot, if slot == 0x60 { RECORD as u64 } else { ABSENT });
    }
    put64(&mut payload, RECORD, CODE as u64);
    put64(&mut payload, RECORD + 0x08, code.len() as u64);
    put32(&mut payload, RECORD + 0x14, if wave64 { 0 } else { 1 << 5 });
    put64(&mut payload, RECORD + 0x28, LAYOUT as u64);
    put64(&mut payload, RECORD + 0x30, USED as u64);
    put32(&mut payload, RECORD + 0x38, 2);
    put32(&mut payload, RECORD + 0x3c, VIEWS.len() as u32);
    put32(&mut payload, RECORD + 0x50, 8);
    put32(&mut payload, STAGE_DATA + 0x24, 5 << 1 | 1 << 7);
    put32(&mut payload, STAGE_DATA + 0x28, 64);
    put32(&mut payload, STAGE_DATA + 0x2c, 1);
    put32(&mut payload, STAGE_DATA + 0x30, 1);
    put32(&mut payload, LAYOUT + 8, 4);
    put32(&mut payload, LAYOUT + 20, 3);
    put32(&mut payload, LAYOUT + 20 + 8, 1);
    payload[LAYOUT + 20 + 16] = 4;
    payload[LAYOUT + 20 + 17] = 1;
    for (n, (kind, offset)) in VIEWS.into_iter().enumerate() {
        let at = USED + 20 * n;
        payload[at..at + 2].copy_from_slice(&[kind, 3]);
        put32(&mut payload, at + 4, offset);
        payload[at + 16..at + 19].copy_from_slice(&[4, 4, 1]);
    }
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

/// The corpus as containers, by name.
fn containers() -> Vec<(&'static str, Vec<u8>)> {
    corpus().into_iter().map(|(name, wave64, body)| (name, container(&program(&body), wave64))).collect()
}

/// The hash the translator knows the program `name` by, as `LARP_*` lists name it.
fn hash_of(name: &str) -> String {
    let (_, bytes) = containers().into_iter().find(|(n, _)| *n == name).expect("a program of the corpus");
    let c = crate::dxbc::Container::parse(&bytes).expect("a container");
    format!("{:016x}", super::by_hash::hash(&c))
}

/// Each program's translation: the BLAKE3 of its DXIL, or its error.
fn translations(programs: &[(&'static str, Vec<u8>)]) -> Vec<String> {
    let made = |bytes: &[u8]| match super::translate(bytes) {
        Ok(shader) => blake3::hash(&shader.dxil).to_hex().to_string(),
        Err(e) => format!("error: {e}"),
    };
    programs.iter().map(|(_, bytes)| made(bytes)).collect()
}

/// The names of the programs whose translations differ.
fn differing(a: &[String], b: &[String]) -> Vec<&'static str> {
    let names = corpus().into_iter().map(|(name, _, _)| name);
    names.zip(a.iter().zip(b)).filter(|(_, (a, b))| a != b).map(|(name, _)| name).collect()
}

/// The options a process with the variables `vars` and the host `host` translates under.
fn options(vars: &[(&str, &str)], host: HostModel) -> Options {
    Options::from_vars(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned()), host)
}

/// No host told (as the tests of this crate translate).
fn plain() -> HostModel {
    HostModel::default()
}

/// What `viper-lab` takes an RX 6700 XT for.
fn rdna2() -> HostModel {
    HostModel { amd: true, rdna2: true, max_wave: 64, view_heap_limit: 999_999, view_title_limit: 606_782, ..plain() }
}

/// A host and `LARP_*` variables, and whether they change some program's translation
/// against `base`, the case of the same host without variables (or for a host field, of the
/// host without it).
struct Case {
    name: String,
    base: &'static str,
    host: HostModel,
    vars: Vec<(&'static str, String)>,
    changes: bool,
}

impl Case {
    fn options(&self) -> Options {
        let vars: Vec<(&str, &str)> = self.vars.iter().map(|(name, value)| (*name, value.as_str())).collect();
        options(&vars, self.host.clone())
    }
}

fn cases() -> Vec<Case> {
    let base = |name: &'static str, host| Case { name: name.into(), base: name, host, vars: Vec::new(), changes: false };
    let set = |base: &'static str, host: fn() -> HostModel, name: &'static str, value: &str, changes| Case {
        name: format!("{base} {name}={value}"),
        base,
        host: host(),
        vars: vec![(name, value.to_owned())],
        changes,
    };
    let field = |name: &str, set: fn(&mut HostModel), changes| {
        let mut host = plain();
        set(&mut host);
        Case { name: format!("plain host.{name}"), base: "plain", host, vars: Vec::new(), changes }
    };
    let (legacy, joined) = (hash_of("legacy"), hash_of("joined"));
    vec![
        base("plain", plain()),
        base("rdna2", rdna2()),
        set("plain", plain, "LARP_SHADER_OPT", "0", true),
        set("plain", plain, "LARP_SHADER_OPT", "1", true),
        set("plain", plain, "LARP_SHADER_OPT", "0x7f", false),
        set("plain", plain, "LARP_LOOP_EXIT", "0", true),
        set("plain", plain, "LARP_LOOP_EXIT", "1", false),
        set("plain", plain, "LARP_JOIN_EDGES", "0", true),
        set("plain", plain, "LARP_SCALAR_MEMORY", "1", true),
        set("plain", plain, "LARP_WAVE_FLOW", "proven", true),
        set("plain", plain, "LARP_FAST_LEGACY_MUL", "1", true),
        set("plain", plain, "LARP_FAST_LEGACY_MUL", "guarded", true),
        set("plain", plain, "LARP_LEGACY_MUL_FORM", "or", true),
        set("plain", plain, "LARP_LEGACY_MUL_FORM", "minabs", false),
        set("plain", plain, "LARP_LEGACY_MUL_FORM", "masked", true),
        set("plain", plain, "LARP_LEGACY_MUL_FORM", "fast", true),
        set("plain", plain, "LARP_LEGACY_MUL_PROOFS", "1", true),
        set("plain", plain, "LARP_FMA_FORM", "fast", true),
        set("plain", plain, "LARP_FMA_FORM", "split", true),
        set("plain", plain, "LARP_NATIVE_HALF_OPS", "1", true),
        set("plain", plain, "LARP_HALF_ROUND", "add", true),
        set("plain", plain, "LARP_MAD64_CARRY", "dwords", true),
        set("plain", plain, "LARP_LANE32", "1", false),
        set("plain", plain, "LARP_HEAP_NONUNIFORM", &legacy, true),
        set("plain", plain, "LARP_BVH_FENCES", "1", false),
        set("plain", plain, "LARP_HEAP_FIRST_LANE", "1", false),
        set("plain", plain, "LARP_DEFER_DISCARDS", "1", false),
        set("plain", plain, "LARP_MESH_COUNTS", "exact", false),
        set("plain", plain, "LARP_MESH_EDGE_FLAGS", "1", false),
        set("plain", plain, "LARP_NO_LIVE_QUADS", "all", false),
        set("plain", plain, "LARP_LOOP_REPORT", "1", false),
        set("plain", plain, "LARP_SHADER_LOOP_LIMIT", "16", cfg!(feature = "diagnostics")),
        set("plain", plain, "LARP_SYNTH_RULES", "all", true),
        set("plain", plain, "LARP_SYNTH_RULES", "med3", true),
        set("plain", plain, "LARP_SYNTH_RULES", "off", false),
        set("rdna2", rdna2, "LARP_SYNTH_RULES", "all", true),
        set("rdna2", rdna2, "LARP_AMD_WIDEN", "all", true),
        set("rdna2", rdna2, "LARP_AMD_WIDEN", &joined, true),
        set("rdna2", rdna2, "LARP_AMD_WIDEN", "off", false),
        set("rdna2", rdna2, "LARP_HEAP_NONUNIFORM", "off", false),
        set("rdna2", rdna2, "LARP_HEAP_NONUNIFORM", &legacy, true),
        set("rdna2", rdna2, "LARP_BVH_FENCES", "0", false),
        set("rdna2", rdna2, "LARP_HEAP_FIRST_LANE", "0", false),
        set("rdna2", rdna2, "LARP_NO_LIVE_QUADS", "none", false),
        set("rdna2", rdna2, "LARP_SHADER_OPT", "0", true),
        set("rdna2", rdna2, "LARP_FMA_FORM", "split", true),
        field("amd", |h| h.amd = true, true),
        field("rdna2", |h| h.rdna2 = true, false),
        field("rdna4", |h| h.rdna4 = true, true),
        field("max_wave=32", |h| h.max_wave = 32, true),
        field("max_wave=64", |h| h.max_wave = 64, false),
        field("view_heap_limit", |h| h.view_heap_limit = 4096, true),
        field("view_title_limit", |h| h.view_title_limit = 4000, true),
        field("native_half", |h| h.native_half = true, true),
        field("native_half_ops", |h| h.native_half_ops = true, true),
        field("native_min_max", |h| h.native_min_max = true, true),
        field("learned_no_live_quads", |h| h.learned_no_live_quads = vec![1, 2], false),
    ]
}

/// The variable that names the case a process was started for.
const CASE: &str = "LARP_OPTIONS_CASE";
/// What starts the lines it writes its translations on.
const REPORT: &str = "options-case:";

/// Tells this process's translator the host `host`, as the layer does at start-up.
fn set_host(host: &HostModel) {
    super::set_host_amd(host.amd);
    super::set_host_rdna2(host.rdna2);
    super::set_host_rdna4(host.rdna4);
    super::set_host_max_wave(host.max_wave);
    super::set_view_heap_limit(host.view_heap_limit);
    super::set_view_title_limit(host.view_title_limit);
    super::half_convert::set_native(host.native_half);
    super::half_convert::set_native_ops(host.native_half_ops);
    super::half_convert::set_native_min_max(host.native_min_max);
    super::set_learned_no_live_quads(host.learned_no_live_quads.clone());
}

/// The process of one case, started by [`options_translate_as_a_process_of_their_environment`]
/// with the case's variables and [`CASE`]: it tells its translator the case's host, translates
/// the corpus outside any scope and inside one of its own environment, and writes each
/// translation on a line of its own.
#[test]
#[ignore = "the process of one case of options_translate_as_a_process_of_their_environment"]
fn one_case_in_its_own_process() {
    let Some(n) = std::env::var(CASE).ok().and_then(|n| n.parse::<usize>().ok()) else { return };
    let case = &cases()[n];
    set_host(&case.host);
    let programs = containers();
    let plain = translations(&programs);
    let from_env = Options::from_env();
    assert_eq!(from_env, case.options(), "{}: the environment reads otherwise than its variables", case.name);
    let scoped = with_options(&from_env, || translations(&programs));
    assert_eq!(scoped, plain, "{}: Options::from_env() translates otherwise", case.name);
    for made in plain {
        println!("{REPORT}{made}");
    }
}

/// [`one_case_in_its_own_process`] of each case, a process each, several at once: their
/// translations. The processes get none of this one's `LARP_*` variables.
fn processes(cases: &[Case]) -> Vec<Vec<String>> {
    let exe = std::env::current_exe().expect("the test binary");
    let start = |n: usize| {
        let mut command = std::process::Command::new(&exe);
        command.args(["emit::options_tests::one_case_in_its_own_process", "--exact", "--ignored", "--nocapture"]);
        for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("LARP_")) {
            command.env_remove(name);
        }
        command.envs(cases[n].vars.iter().map(|(name, value)| (*name, value.as_str()))).env(CASE, n.to_string());
        command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        command.spawn().expect("the test binary runs")
    };
    let at_once = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut made = Vec::new();
    for batch in (0..cases.len()).collect::<Vec<_>>().chunks(at_once) {
        let children: Vec<_> = batch.iter().map(|&n| (n, start(n))).collect();
        for (n, child) in children {
            let out = child.wait_with_output().expect("the case's process");
            let text = String::from_utf8_lossy(&out.stdout);
            let lines: Vec<String> = text.lines().filter_map(|l| Some(l.split_once(REPORT)?.1.to_owned())).collect();
            let errors = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success() && !lines.is_empty(), "{}:\n{text}\n{errors}", cases[n].name);
            made.push(lines);
        }
    }
    made
}

/// (a), (c) of the module's notes.
#[test]
fn options_translate_as_a_process_of_their_environment() {
    let cases = cases();
    let programs = containers();
    let processes = processes(&cases);
    let scoped: Vec<Vec<String>> = cases.iter().map(|case| with_options(&case.options(), || translations(&programs))).collect();
    for ((case, process), scoped) in cases.iter().zip(&processes).zip(&scoped) {
        assert_eq!(scoped, process, "{}: the scope translates otherwise than a process of its environment", case.name);
    }
    let base = |name: &str| cases.iter().position(|c| c.name == name).expect("a base case");
    let mut wrong = Vec::new();
    for (case, made) in cases.iter().zip(&scoped) {
        let changed = differing(made, &scoped[base(case.base)]);
        println!("{:<48} {}", case.name, changed.join(" "));
        if changed.is_empty() == case.changes && case.name != case.base {
            wrong.push(case.name.as_str());
        }
    }
    assert!(wrong.is_empty(), "cases that change something other than they say: {wrong:?}");
    assert!(scoped.iter().flatten().all(|made| !made.starts_with("error")));
}

/// (b): translations under A, then B, then A again on one thread give A's bytes both times,
/// and B's are those of a fresh thread under B.
#[test]
fn a_b_a_on_one_thread() {
    let programs = containers();
    let a = options(&[], rdna2());
    let b_vars = [("LARP_SHADER_OPT", "0"), ("LARP_FMA_FORM", "split"), ("LARP_LEGACY_MUL_FORM", "masked")];
    let b = options(&b_vars, HostModel { max_wave: 32, ..plain() });
    let first = with_options(&a, || translations(&programs));
    let between = with_options(&b, || translations(&programs));
    let again = with_options(&a, || translations(&programs));
    let fresh = std::thread::scope(|s| s.spawn(|| with_options(&b, || translations(&programs))).join().expect("a thread"));
    assert_eq!(first, again);
    assert_eq!(between, fresh);
    assert!(!differing(&first, &between).is_empty());
}

/// (d): threads each in a scope of its own, several rounds at once, translate as one scope
/// after the other on this thread.
#[test]
fn threads_with_their_own_scopes() {
    let programs = containers();
    let options: Vec<Options> = cases().iter().filter(|c| c.changes || c.name == c.base).map(Case::options).collect();
    let alone: Vec<Vec<String>> = options.iter().map(|o| with_options(o, || translations(&programs))).collect();
    let rounds = |o| (0..3).map(|_| with_options(o, || translations(&programs))).collect::<Vec<_>>();
    let together: Vec<Vec<Vec<String>>> = std::thread::scope(|s| {
        let threads: Vec<_> = options.iter().map(|o| s.spawn(move || rounds(o))).collect();
        threads.into_iter().map(|t| t.join().expect("a thread")).collect()
    });
    for (alone, rounds) in alone.iter().zip(&together) {
        assert!(rounds.iter().all(|round| round == alone));
    }
    assert!(alone.windows(2).any(|w| w[0] != w[1]));
}

/// A scope ends with its closure, a panic's unwinding included, and scopes nest.
#[test]
fn a_scope_ends_with_its_closure() {
    let passes = |value| options(&[("LARP_SHADER_OPT", value)], plain());
    let outside = super::shader_opt();
    with_options(&passes("1"), || {
        assert_eq!(super::shader_opt(), 1);
        with_options(&passes("2"), || assert_eq!(super::shader_opt(), 2));
        assert_eq!(super::shader_opt(), 1);
        let unwound = std::panic::catch_unwind(|| with_options(&passes("4"), || panic!("a panic inside a scope")));
        assert!(unwound.is_err());
        assert_eq!(super::shader_opt(), 1);
    });
    assert_eq!(super::shader_opt(), outside);
}

/// Each switch with a value other than its default, and each host field, is what its
/// accessor answers inside a scope: those the corpus has no program for included.
#[test]
fn every_switch_reaches_its_accessor() {
    use super::{half_convert as half, lower};
    let amd: fn(&mut HostModel) = |h| (h.amd, h.rdna2) = (true, true);
    let under = |name: &str, value: &str, set: fn(&mut HostModel)| {
        let mut host = plain();
        set(&mut host);
        options(&[(name, value)], host)
    };
    let switches: [(&str, &str, fn(&mut HostModel), fn() -> bool, bool); 29] = [
        ("LARP_LOOP_EXIT", "0", amd, super::loop_exit, false),
        ("LARP_JOIN_EDGES", "0", amd, super::join_edges, false),
        ("LARP_SCALAR_MEMORY", "1", amd, super::scalar_memory, true),
        ("LARP_WAVE_FLOW", "proven", amd, super::wave_flow, true),
        ("LARP_MESH_EDGE_FLAGS", "1", amd, super::mesh_edge_flags, true),
        ("LARP_MESH_COUNTS", "exact", amd, lower::mesh_counts_exact, true),
        ("LARP_FAST_LEGACY_MUL", "1", amd, lower::fast_legacy_mul, true),
        ("LARP_FAST_LEGACY_MUL", "guarded", amd, lower::guarded_legacy_mul, true),
        ("LARP_LEGACY_MUL_PROOFS", "1", amd, lower::legacy_mul_proofs, true),
        ("LARP_BVH_FENCES", "0", amd, lower::bvh_fences_enabled, false),
        ("", "", amd, lower::bvh_fences_enabled, true),
        ("LARP_HEAP_FIRST_LANE", "0", amd, lower::heap_first_lane, false),
        ("", "", amd, lower::heap_first_lane, true),
        ("LARP_DEFER_DISCARDS", "1", amd, lower::defer_pixel_discards, true),
        ("LARP_NATIVE_HALF_OPS", "1", amd, half::native_ops, true),
        ("LARP_HALF_ROUND", "add", amd, half::round_by_add, true),
        ("LARP_MAD64_CARRY", "dwords", amd, lower::mad64_carry_on_dwords, true),
        ("LARP_LANE32", "1", amd, lower::console_lane32, true),
        ("LARP_LOOP_REPORT", "1", amd, super::loop_report, cfg!(feature = "diagnostics")),
        ("", "", amd, super::host_is_amd_now, true),
        ("", "", |h| h.rdna4 = true, super::host_is_rdna4, true),
        ("", "", |h| h.max_wave = 32, super::host_uses_wave32, true),
        ("", "", |h| h.max_wave = 64, lower::host_runs_wave64, true),
        ("", "", |h| h.native_half = true, half::native, true),
        ("", "", |h| h.native_half_ops = true, half::native_ops, true),
        ("", "", |h| h.native_min_max = true, half::native_min_max, true),
        ("LARP_AMD_WIDEN", "0123456789abcdef", amd, || lower::amd_widens(0x0123_4567_89ab_cdef), true),
        ("LARP_AMD_WIDEN", "off", amd, || lower::amd_widens(0x39f0_e9ae_b156_a61c), false),
        ("", "", |h| h.learned_no_live_quads = vec![7], || super::learned(7), true),
    ];
    for (name, value, host, read, want) in switches {
        assert_eq!(with_options(&under(name, value, host), read), want, "{name}={value}");
    }
    let read = |name, value, host, f: fn() -> String| with_options(&under(name, value, host), f);
    let limit = if cfg!(feature = "diagnostics") { "16" } else { "1048576" };
    assert_eq!(read("LARP_SHADER_LOOP_LIMIT", "16", amd, || super::loop_limit().to_string()), limit);
    assert_eq!(read("LARP_SHADER_OPT", "5", amd, || super::shader_opt().to_string()), "5");
    assert_eq!(read("LARP_LEGACY_MUL_FORM", "minabs", amd, || format!("{:?}", lower::legacy_mul_form())), "Some(MinAbs)");
    assert_eq!(read("LARP_FMA_FORM", "split", amd, || format!("{:?}", lower::fma_form())), "Split");
    let synth = || lower::synth::show(lower::synth::families());
    assert_eq!(read("LARP_SYNTH_RULES", "all", amd, synth), super::SYNTH_FAMILIES.join("+"));
    assert_eq!(read("LARP_SYNTH_RULES", "med3", amd, synth), "med3");
    assert_eq!(read("", "", amd, || format!("{:x?}", lower::heap_nonuniform_programs())), "[3e28ebd6128bd351]");
    let nonuniform = || format!("{:x?}", lower::heap_nonuniform_programs());
    assert_eq!(read("LARP_HEAP_NONUNIFORM", "0123456789abcdef", amd, nonuniform), "[123456789abcdef]");
    assert_eq!(read("LARP_NO_LIVE_QUADS", "all", amd, || format!("{:?}", super::no_live_quads())), "All");
    assert_eq!(read("", "", |h| h.view_heap_limit = 7, || super::view_heap_limit().to_string()), "7");
    assert_eq!(read("", "", |h| h.view_title_limit = 9, || super::heap_view_slot().to_string()), "10");
}

/// The options read every name of [`crate::SWITCHES`] and no other, and every `LARP_*` name the
/// translator's sources hold is one of them (but those of the host tests' device, the
/// validator's library and the digests the build writes).
#[test]
fn options_read_every_switch_and_no_other() {
    let asked = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let read = |name: &str| {
        asked.borrow_mut().insert(name.to_owned());
        None
    };
    Options::from_vars(read, plain());
    let switches: std::collections::BTreeSet<String> = crate::SWITCHES.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(asked.into_inner(), switches);

    let mut named = std::collections::BTreeSet::new();
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let other = ["/lib.rs", "/emit/host.rs", "/emit/validator.rs", "_tests.rs"];
    while let Some(dir) = dirs.pop() {
        for path in std::fs::read_dir(&dir).expect("the sources").map(|e| e.expect("a source").path()) {
            let name = path.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if !name.ends_with(".rs") || other.iter().any(|o| name.ends_with(o)) {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source");
            for piece in text.split("\"LARP_").skip(1) {
                let end = piece.find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'));
                let end = end.unwrap_or(piece.len());
                if piece[end..].starts_with('"') {
                    named.insert(format!("LARP_{}", &piece[..end]));
                }
            }
        }
    }
    assert_eq!(named, switches);
}

/// The settings as text, unchanged since they were first written: a record's or a cache's
/// key keeps its meaning. A change of format is a change of this text, on purpose.
#[test]
fn the_settings_of_no_switch_and_no_host_read_as_they_did() {
    let none = options(&[], plain());
    let edges = if super::on_wine() { "0" } else { "1" };
    let want = format!(
        "LARP_AMD_WIDEN=39f0e9aeb156a61c\nLARP_BVH_FENCES=0\nLARP_DEFER_DISCARDS=0\nLARP_FAST_LEGACY_MUL=0\n\
         LARP_FMA_FORM=fmad\nLARP_HALF_ROUND=bits\nLARP_HEAP_FIRST_LANE=0\nLARP_HEAP_NONUNIFORM=none\nLARP_JOIN_EDGES={edges}\nLARP_LANE32=0\nLARP_LEGACY_FMA=unfused\n\
         LARP_LEGACY_MUL_FORM=default\nLARP_LEGACY_MUL_PROOFS=0\nLARP_LOOP_EXIT={edges}\nLARP_LOOP_REPORT=0\n\
         LARP_MAD64_CARRY=i64\nLARP_MESH_COUNTS=default\nLARP_MESH_EDGE_FLAGS=0\nLARP_NATIVE_HALF_OPS=0\nLARP_NO_LIVE_QUADS=none\nLARP_OMOD=guide\n\
         LARP_SCALAR_MEMORY=0\nLARP_SHADER_LOOP_LIMIT=1048576\nLARP_SHADER_OPT=127\nLARP_SYNTH_RULES=off\nLARP_WAVE_FLOW=off\n\
         host.amd=0\nhost.max_wave=0\nhost.native_half=0\nhost.native_min_max=0\nhost.rdna4=0\n\
         host.view_heap_limit=0\nhost.view_title_limit=0\n"
    );
    assert_eq!(none.canonical(), want);
    assert_eq!(none.digest(), blake3::hash(want.as_bytes()).to_hex().to_string());
}

/// Spellings of one setting, and defaults the host decides set by hand, name the options
/// alike; each case's settings, given back as variables, are the same settings.
#[test]
fn settings_name_what_is_translated() {
    let of = |vars: &[(&str, &str)], host| options(vars, host).canonical();
    let edges = if super::on_wine() { "0" } else { "1" };
    assert_eq!(of(&[("LARP_SHADER_OPT", "0x7f")], plain()), of(&[], plain()));
    assert_eq!(of(&[("LARP_LOOP_EXIT", edges)], plain()), of(&[], plain()));
    assert_eq!(of(&[("LARP_BVH_FENCES", " 1 ")], rdna2()), of(&[], rdna2()));
    assert_eq!(of(&[("LARP_MAD64_CARRY", "dwords")], rdna2()), of(&[], rdna2()));
    assert_ne!(of(&[("LARP_MAD64_CARRY", "i64")], rdna2()), of(&[], rdna2()));
    assert_eq!(of(&[("LARP_NO_LIVE_QUADS", "nonsense")], rdna2()), of(&[], rdna2()));
    assert_eq!(of(&[], HostModel { rdna2: true, ..plain() }), of(&[], plain()));
    assert_ne!(of(&[("LARP_SHADER_OPT", "0")], plain()), of(&[], plain()));
    assert_ne!(of(&[], rdna2()), of(&[], plain()));
    for case in cases() {
        let options = case.options();
        let settings: BTreeMap<&str, String> = options.settings().into_iter().collect();
        let again = Options::from_vars(|name| settings.get(name).cloned(), case.host.clone());
        assert_eq!(again.canonical(), options.canonical(), "{}", case.name);
    }
}

/// A package's settings, as `viper_capture::shader::settings` keeps them.
fn kept(options: &Options) -> BTreeMap<String, String> {
    options.settings().into_iter().map(|(name, value)| (name.to_owned(), value)).collect()
}

/// The options `text` gives a package with `settings`, as `viper-probe replay --translate`
/// makes them today (`replay::changes`, `settings_with`, `viper_capture::shader::options`).
fn replayed(settings: &BTreeMap<String, String>, text: &str) -> Options {
    let mut settings = settings.clone();
    if text.trim() != "as-captured" {
        for pair in text.split(',') {
            let (name, value) = pair.trim().split_once('=').expect("NAME=VALUE");
            if value.is_empty() {
                settings.remove(name);
            } else {
                settings.insert(name.to_owned(), value.to_owned());
            }
        }
    }
    let flag = |name: &str| settings.get(name).is_some_and(|v| v == "1");
    let number = |name: &str| settings.get(name).and_then(|v| v.parse().ok()).unwrap_or(0);
    let host = HostModel {
        amd: flag("host.amd"),
        rdna4: flag("host.rdna4"),
        max_wave: number("host.max_wave"),
        view_heap_limit: number("host.view_heap_limit"),
        view_title_limit: number("host.view_title_limit"),
        native_half: flag("host.native_half"),
        native_min_max: flag("host.native_min_max"),
        ..plain()
    };
    Options::from_vars(|name| settings.get(name).cloned(), host)
}

/// The translation of a package `viper-probe`'s tests make, as its settings name it.
fn package() -> (Options, Options) {
    let host = HostModel {
        amd: true,
        rdna2: true,
        max_wave: 64,
        view_heap_limit: 1 << 20,
        view_title_limit: 900_000,
        native_half: true,
        ..plain()
    };
    let captured = options(&[("LARP_FMA_FORM", "fast")], host);
    let package = replayed(&kept(&captured), "as-captured");
    (captured, package)
}

/// `Options::changed` reads the text as `viper-probe replay --translate` does, on the examples
/// of its tests, and refuses a name that is no setting.
#[test]
fn changes_are_read_as_the_replay_reads_them() {
    let base = options(&[], rdna2());
    let canonical = |text| base.changed(text).map(|o| o.canonical());
    assert_eq!(canonical("as-captured"), Ok(base.canonical()));
    assert_eq!(canonical(" as-captured "), Ok(base.canonical()));
    let both = options(&[("LARP_SHADER_OPT", "0"), ("LARP_FMA_FORM", "fast")], rdna2());
    assert_eq!(canonical("LARP_SHADER_OPT=0, LARP_FMA_FORM=fast"), Ok(both.canonical()));
    assert!(canonical("LARP_SHADER_OPT").is_err_and(|e| e.contains("NAME=VALUE")));
    assert!(canonical("=1").is_err_and(|e| e.contains("names no setting")));
    assert!(canonical("").is_err_and(|e| e.contains("NAME=VALUE")));
    assert!(canonical("LARP_SHADER_OPT=0, LARP_HOST_WAVE=32").is_err_and(|e| e.contains("`LARP_HOST_WAVE` is no setting")));
    assert!(canonical("host.rdna2=1").is_err_and(|e| e.contains("no setting")));
    assert!(canonical("LARP_SHADER_OPT =0").is_err_and(|e| e.contains("no setting")));
}

/// On a package's settings, `Options::changed` gives what the replay translates under today,
/// switch and host field alike, set and unset.
#[test]
fn changes_apply_to_a_packages_settings_as_the_replay_applies_them() {
    let (captured, package) = package();
    assert_eq!(package.digest(), captured.digest());
    for text in [
        "as-captured",
        "LARP_SHADER_OPT=0",
        "LARP_FMA_FORM=",
        "LARP_SHADER_OPT=0, LARP_FMA_FORM=split",
        "LARP_HEAP_NONUNIFORM=",
        "LARP_NO_LIVE_QUADS=all",
        "LARP_AMD_WIDEN=off",
        "host.max_wave=32",
        "host.amd=, LARP_BVH_FENCES=",
        "LARP_SHADER_OPT=1,LARP_SHADER_OPT=",
    ] {
        let changed = package.changed(text).expect("known settings");
        assert_eq!(changed.canonical(), replayed(&kept(&captured), text).canonical(), "{text}");
    }
    let changed = |text| package.changed(text).expect("known settings");
    assert_eq!(kept(&changed("LARP_SHADER_OPT=0"))["LARP_SHADER_OPT"], "0");
    assert_ne!(changed("LARP_SHADER_OPT=0").digest(), captured.digest());
    assert_eq!(kept(&changed("LARP_FMA_FORM="))["LARP_FMA_FORM"], "fmad");
    assert_eq!(kept(&changed("host.max_wave=32"))["host.max_wave"], "32");
}

/// The host fields the settings do not name stay the options' own: unset, a switch the host
/// decides takes this host's default.
#[test]
fn changes_keep_the_host_the_settings_do_not_name() {
    let game = options(&[("LARP_HEAP_NONUNIFORM", "off")], rdna2());
    let unset = game.changed("LARP_HEAP_NONUNIFORM=").expect("a setting");
    assert_eq!(kept(&unset)["LARP_HEAP_NONUNIFORM"], "3e28ebd6128bd351");
    assert_eq!(unset.canonical(), options(&[], rdna2()).canonical());
    let learned = options(&[], HostModel { learned_no_live_quads: vec![7], ..rdna2() });
    let changed = learned.changed("LARP_SHADER_OPT=0").expect("a setting");
    assert!(with_options(&changed, || super::learned(7)));
}

/// `Options::changes_from` names the settings that differ, as the canonical text writes them;
/// nothing for another spelling of the same settings.
#[test]
fn changes_from_names_the_settings_that_differ() {
    let base = options(&[], rdna2());
    let changed = |text| base.changed(text).expect("known settings");
    assert_eq!(changed("LARP_SHADER_OPT=0, LARP_FMA_FORM=fast").changes_from(&base), "LARP_FMA_FORM=fast LARP_SHADER_OPT=0");
    assert_eq!(changed("as-captured").changes_from(&base), "");
    assert_eq!(changed("LARP_SHADER_OPT=0x7f").changes_from(&base), "");
    assert_eq!(changed("LARP_AMD_WIDEN=all").changes_from(&base), "LARP_AMD_WIDEN=all");
}

/// Changed options translate the corpus as a process with the switch set does.
#[test]
fn changed_options_translate_as_their_switches() {
    let programs = containers();
    let base = options(&[], rdna2());
    let changed = base.changed("LARP_SHADER_OPT=0").expect("a setting");
    let set = options(&[("LARP_SHADER_OPT", "0")], rdna2());
    let under = |o: &Options| with_options(o, || translations(&programs));
    assert_eq!(under(&changed), under(&set));
    assert!(!differing(&under(&changed), &under(&base)).is_empty());
}

/// `program_hash` is the hash the lists of programs and the logs name a program by (the first
/// 16 hex digits of its container's BLAKE3); nothing for bytes that are no container.
#[test]
fn a_program_is_known_by_its_hash() {
    for (name, bytes) in containers() {
        let hash = super::program_hash(&bytes).map(|h| format!("{h:016x}"));
        assert_eq!(hash.as_deref(), Some(hash_of(name).as_str()));
        assert_eq!(hash.as_deref(), Some(&blake3::hash(&bytes).to_hex()[..16]));
    }
    assert_eq!(super::program_hash(b"no container"), None);
}
