//! The differential harness's console programs, worlds and hosts, restated for `vir`'s
//! tests: `difftest/mod.rs` keeps its own private, and `vir` may not edit it. Same shapes:
//! a compute program of 64 threads whose prologue gives every lane three input dwords in
//! `v1` to `v3` and whose epilogue stores `v8` to `v11`; `s0` to `s3` are root constants,
//! `s4` the descriptor table.
//!
//! The console side is `difftest/console.rs` itself, mounted a second time
//! ([`super::console`]): the hand-written oracle, untouched.

use std::collections::HashMap;

use crate::emit::bitcode::Module;
use crate::emit::bitcode::interp::{Host, capture};
use crate::emit::{HostShader, UserData, shader};
use crate::ir::Program;
use crate::native::{ComputeIo, HwStage, ModeBits, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::resource::Resources;
use crate::structure::Structured;
use crate::{io, ir, resource, structure};

use super::console;
use super::enc::{self, EXEC, VCC, k, v};

pub const THREADS: u32 = 64;
pub const INPUTS: usize = 3;
pub const OUTPUTS: usize = 4;
const OUT: u32 = 8;
const IN: u32 = 12;
const AT: u32 = 15;
pub const TABLE: u32 = 0x0010_0000;
const LIST_BYTE: u32 = 64;
const SLOTS: [u32; 2] = [5, 9];
const MEMORY_BASE: u32 = 20;

/// The table-described instructions before the input loads, the input loads, and the
/// instructions that clear the outputs.
pub fn prologue() -> [Vec<u32>; 3] {
    let setup = [enc::words("s_mov_b32", 5, &[k(0)], 0), enc::smem("s_load_dwordx4", OUT, 4, 0), enc::smem("s_load_dwordx4", IN, 4, 32), enc::words("v_lshlrev_b32", AT, &[k(2), v(0)], 0)];
    let loads = (0..INPUTS as u32).map(|n| enc::mubuf("buffer_load_dword", 1 + n, AT, IN, 4 * THREADS * n));
    let clears = (0..OUTPUTS as u32).map(|n| enc::words("v_mov_b32", 8 + n, &[k(0)], 0));
    [setup.concat(), loads.flatten().collect(), clears.flatten().collect()]
}

/// The whole console program around `body`.
pub fn program(body: &[u32]) -> Vec<u8> {
    let mut words = prologue().concat();
    words.extend_from_slice(body);
    for n in 0..OUTPUTS as u32 {
        words.extend(enc::mubuf("buffer_store_dword", 8 + n, AT, OUT, 4 * THREADS * n));
    }
    words.push(enc::sopp("s_endpgm", 0));
    enc::bytes(&words)
}

/// The harness's fixture bodies by name (`difftest/mod.rs` `fixtures`, `memory_load`).
pub fn fixture(name: &str) -> Vec<u32> {
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0);
    let saveexec = || w("s_and_saveexec_b32", 20, &[VCC]);
    let restore = || w("s_mov_b32", EXEC, &[20]);
    let parts: Vec<Vec<u32>> = match name {
        "legacy_mul" => vec![
            w("v_mul_legacy_f32", 8, &[v(1), v(2)]),
            w("v_mul_legacy_f32", 9, &[244, v(1)]),
            w("v_mul_legacy_f32", 10, &[v(3), v(3)]),
            w("v_mul_f32", 11, &[v(1), v(2)]),
        ],
        "bfe" => vec![w("v_bfe_u32", 8, &[v(1), v(2), v(3)]), w("v_bfe_i32", 9, &[v(1), v(2), v(3)])],
        "f16" => vec![
            w("v_mov_b32", 8, &[v(2)]),
            w("v_cvt_f16_f32", 8, &[v(1)]),
            w("v_cvt_f32_f16", 9, &[v(2)]),
            w("v_cvt_f16_f32", 10, &[v(3)]),
            w("v_cvt_f32_f16", 10, &[v(10)]),
        ],
        "alu" => vec![
            w("v_add_f32", 8, &[v(1), v(2)]),
            w("v_mul_f32", 8, &[v(8), v(3)]),
            w("v_sub_f32", 8, &[v(8), v(1)]),
            w("v_xor_b32", 9, &[v(1), v(2)]),
            w("v_lshrrev_b32", 9, &[v(3), v(9)]),
            w("v_mul_lo_u32", 4, &[v(1), v(2)]),
            w("v_add_nc_u32", 9, &[v(4), v(9)]),
            w("v_max_i32", 10, &[v(1), v(2)]),
            w("v_min_u32", 4, &[v(1), v(3)]),
            w("v_sub_nc_u32", 10, &[v(10), v(4)]),
            w("v_ashrrev_i32", 10, &[v(2), v(10)]),
            w("v_lshlrev_b32", 4, &[v(3), v(1)]),
            w("v_or_b32", 10, &[v(4), v(10)]),
            w("v_cvt_f32_i32", 11, &[v(1)]),
            w("v_cvt_f32_u32", 4, &[v(2)]),
            w("v_add_f32", 11, &[v(4), v(11)]),
        ],
        "masks" => vec![
            w("v_cmp_lt_u32", 0, &[v(1), v(2)]),
            saveexec(),
            w("v_add_nc_u32", 8, &[v(1), v(3)]),
            restore(),
            w("v_cmp_neq_f32", 0, &[v(1), v(2)]),
            w("v_cndmask_b32", 9, &[v(1), v(2)]),
            w("v_cmp_lt_f32", 0, &[v(1), v(2)]),
            saveexec(),
            vec![enc::sopp("s_cbranch_execz", 2)],
            w("v_add_f32", 10, &[v(1), v(2)]),
            w("v_mov_b32", 11, &[k(1)]),
            w("s_andn2_b32", EXEC, &[20, EXEC]),
            vec![enc::sopp("s_cbranch_execz", 2)],
            w("v_sub_f32", 10, &[v(1), v(2)]),
            w("v_and_b32", 11, &[v(1), v(3)]),
            restore(),
        ],
        "loop" => vec![
            w("v_and_b32", 4, &[k(15), v(2)]),
            w("s_mov_b32", 20, &[EXEC]),
            w("v_cmp_gt_u32", 0, &[v(4), v(9)]),
            w("s_and_b32", EXEC, &[EXEC, VCC]),
            vec![enc::sopp("s_cbranch_execz", 3)],
            w("v_add_nc_u32", 9, &[k(1), v(9)]),
            w("v_add_nc_u32", 8, &[v(1), v(8)]),
            vec![enc::sopp("s_branch", -6)],
            restore(),
        ],
        "first_lane" => vec![
            w("v_readfirstlane_b32", 22, &[v(1)]),
            w("v_add_nc_u32", 8, &[22, v(2)]),
            w("v_cmp_gt_u32", 0, &[1, v(2)]),
            saveexec(),
            w("v_readfirstlane_b32", 23, &[v(1)]),
            w("v_xor_b32", 9, &[23, v(2)]),
            restore(),
            w("v_mov_b32", 10, &[23]),
        ],
        "memory_load" => vec![w("s_mov_b32", 16, &[0]), w("s_mov_b32", 17, &[k(0)]), enc::smem("s_load_dword", 18, 16, 0), w("v_mov_b32", 8, &[18])],
        _ => panic!("no fixture {name}"),
    };
    parts.concat()
}

pub const FIXTURES: [&str; 8] = ["legacy_mul", "bfe", "f16", "alu", "masks", "loop", "first_lane", "memory_load"];
/// The fixtures without control flow, masks or memory.
pub const STRAIGHT: [&str; 4] = ["legacy_mul", "bfe", "f16", "alu"];

/// What one dispatch reads and writes.
#[derive(Clone, PartialEq)]
pub struct World {
    pub constants: [u32; 4],
    pub input: Vec<u8>,
    pub output: Vec<u8>,
}

pub fn dword(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[4 * at..4 * at + 4].try_into().expect("a dword"))
}

/// Dwords every operation is tried on (`difftest/mod.rs` `SPECIAL`).
pub const SPECIAL: [u32; 24] = [
    0, 0x8000_0000, 0x7F80_0000, 0xFF80_0000, 0x7FC0_0000, 0x7F80_0001, 0xFFC1_2345, 1, 0x007F_FFFF, 0x8000_0001, 0x0080_0000, 0x3F80_0000,
    0xBF80_0000, 0x3F00_0000, 0x7F7F_FFFF, 0x7FFF_FFFF, 0xFFFF_FFFF, 0x477F_F000, 0x3300_0000, 5, 16, 31, 32, 33,
];

/// A xorshift32 step.
pub fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

/// Dispatches of every pair of [`SPECIAL`] values in `v1` and `v2`, then `random`
/// pseudo-random ones, every other one with `v2` and `v3` below 64.
pub fn worlds(random: usize) -> Vec<World> {
    let mut seed = 0x9E37_79B9;
    let n = THREADS as usize;
    let pairs = SPECIAL.len() * SPECIAL.len();
    (0..pairs / n + random)
        .map(|round| {
            let mut columns = vec![0; INPUTS * n];
            for lane in 0..n {
                let pair = round * n + lane;
                let small = if round % 2 == 1 { 63 } else { !0 };
                let random = [next(&mut seed), next(&mut seed) & small, next(&mut seed) & small];
                let special = [pair / SPECIAL.len(), pair, pair / 5].map(|at| SPECIAL[at % SPECIAL.len()]);
                for (column, value) in (if pair < pairs { special } else { random }).into_iter().enumerate() {
                    columns[column * n + lane] = value;
                }
            }
            let mut constants = std::array::from_fn(|_| next(&mut seed));
            if round % 4 == 3 {
                constants[1] = 0;
            }
            World { constants, input: enc::bytes(&columns), output: enc::bytes(&vec![0xDEAD_BEEF; (OUTPUTS + 1) * n]) }
        })
        .collect()
}

/// The console's descriptor table at [`TABLE`]: the output buffer's, then the input's.
pub fn table(world: &World) -> Vec<u32> {
    let descriptor = |k: u64, bytes: usize| [(k * console::BUFFER_SPACING) as u32, 0, bytes as u32, 0, 0, 0, 0, 0];
    [descriptor(1, world.output.len()), descriptor(2, world.input.len())].concat()
}

/// What the hand-written console interpreter stores for `body`.
pub fn run_console(body: &[u32], wave64: bool, world: &World) -> World {
    let mut sgprs = world.constants.to_vec();
    sgprs.extend([TABLE, 0]);
    let mut c = console::Console {
        wave64,
        threads: THREADS,
        sgprs,
        memory: (TABLE.into(), enc::bytes(&table(world))),
        buffers: vec![world.output.clone(), world.input.clone()],
        alone: false,
        width: 0,
        order: Vec::new(),
        denormals: false,
        no_first_lane: false,
    };
    c.run(&program(body));
    let input = c.buffers.pop().expect("the input");
    let output = c.buffers.pop().expect("the output");
    World { input, output, ..world.clone() }
}

/// The variable that names the test a process was started for ([`alone`]).
const ALONE: &str = "LARP_VIR_ALONE";

/// Whether this process was started for the test `name` alone. Where it was not, runs it
/// in a process with `settings` in its environment, where it must pass: for what a
/// process reads once for every translation (`difftest/mod.rs` `alone`).
pub fn alone(name: &str, settings: &[(&str, &str)]) -> bool {
    if std::env::var(ALONE).is_ok_and(|n| n == name) {
        return true;
    }
    let exe = std::env::current_exe().expect("the test binary");
    let out = std::process::Command::new(exe)
        .args([name, "--exact", "--nocapture", "--include-ignored"])
        .env(ALONE, name)
        .envs(settings.iter().copied())
        .output()
        .expect("the test binary runs");
    let text = [out.stdout, out.stderr].map(|o| String::from_utf8_lossy(&o).into_owned()).concat();
    assert!(out.status.success() && text.contains("1 passed"), "{name} with {settings:?}:\n{text}");
    print!("{text}");
    false
}

/// A console program as the translator sees it.
pub struct Built {
    pub native: NativeProgram,
    pub p: Program,
    pub st: Structured,
    pub res: Resources,
}

impl Built {
    pub fn new(body: &[u32], wave64: bool) -> Self {
        Self::under(body, wave64, ModeBits::TITLE)
    }

    /// The program of `body` starting with MODE's bits `mode`.
    pub fn under(body: &[u32], wave64: bool, mode: ModeBits) -> Self {
        let view = |table_offset_dwords| UsedResource { kind: ResourceType::Uav, root: RootType::Table, table_offset_dwords, lower_bound: 0, stride: 0, dwords: 4, user_data: 4, slot: 1 };
        let param = |root, sgprs, user_data, slot| RootParam { root, table_offset_dwords: 0, sgprs, base_register: 0, user_data, slot };
        let native = NativeProgram {
            stage: HwStage::Cs,
            wave64,
            vgprs: 16,
            mode,
            layout: vec![param(RootType::Constants, 4, 0, 0), param(RootType::Table, 1, 4, 1)],
            used: vec![view(0), view(8)],
            io: StageIo::Cs(ComputeIo { rsrc2: 5 << 1 | 1 << 7, threads: [THREADS, 1, 1] }),
            code: program(body),
        };
        let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
        Self::of(native, p)
    }

    pub fn of(native: NativeProgram, p: Program) -> Self {
        let st = structure::structure(&p).expect("structure");
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
        Built { native, p, st, res }
    }

    /// The translation the shipped lowering makes, and the wave size it requires.
    pub fn translate(&self) -> (Module, HostShader, Option<u32>) {
        let io = io::raise(&self.p, &self.native).expect("io::raise");
        let c = crate::dxbc::Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };
        let (made, module) = capture(|| crate::emit::emit_program(&c, &self.native, &self.p, &self.st, &io, &self.res));
        let (shader, wave) = made.expect("emit_program");
        (module.expect("a module was captured"), shader, wave)
    }
}

/// Runs a translated module as `larp-gpu` sets a dispatch up (`difftest/mod.rs` `run_host`).
pub fn run_host(module: &Module, shader: &HostShader, world: &World, wave: usize) -> World {
    let mut host = host(shader, world, wave);
    module.run(&mut host);
    let input = host.buffers.pop().expect("the input");
    let output = host.buffers.pop().expect("the output");
    World { input, output, ..world.clone() }
}

/// The buffers of [`run_host`]: the output is [`OUTPUT`], the input [`INPUT`].
pub const OUTPUT: usize = 6;
pub const INPUT: usize = 7;

/// What [`run_host`] runs a module against.
pub fn host(shader: &HostShader, world: &World, wave: usize) -> Host {
    let mut user = vec![0; shader.user_data_dwords() as usize];
    for &UserData { index, root, dword, .. } in &shader.user_data {
        user[index as usize] = match root {
            RootType::Constants => world.constants[dword as usize],
            RootType::Table => 8 * LIST_BYTE,
            RootType::Other(shader::USER_GROUP_BASE) => 0,
            RootType::Other(shader::USER_MEMORY_BASE) => MEMORY_BASE,
            other => panic!("the harness has no user data of kind {other:?}"),
        };
    }
    let mut list = vec![0; LIST_BYTE as usize / 4];
    list.extend(SLOTS);
    let shifts = vec![0; SLOTS[1] as usize + 1];
    let mut directory = vec![0; 2 * (TABLE as usize >> 16)];
    directory.extend([1, 0]);
    let space = u64::from(shader::ROOT_CBV_SPACE);
    Host {
        wave,
        threads: THREADS,
        order: Vec::new(),
        group: 0,
        bound: HashMap::from([
            ((2, u64::from(shader::USER_DATA_SPACE), 0), 0),
            ((0, space, u64::from(shader::SLOT_TABLES)), 1),
            ((0, space, u64::from(shader::SLOT_SHIFTS)), 2),
            ((0, space, u64::from(shader::SLOT_MEMORY)), 3),
            ((1, space, u64::from(shader::SLOT_FAULTS)), 4),
        ]),
        heap: HashMap::from([(u64::from(MEMORY_BASE + 1), 5), (u64::from(SLOTS[0]), 6), (u64::from(SLOTS[1]), 7)]),
        buffers: vec![
            enc::bytes(&user),
            enc::bytes(&list),
            enc::bytes(&shifts),
            enc::bytes(&directory),
            vec![0; 4 * shader::MEMORY_FAULTS as usize],
            enc::bytes(&table(world)),
            world.output.clone(),
            world.input.clone(),
        ],
    }
}
