//! The partition-invariance analysis (`src/emit/partition.rs`) against the console
//! interpreter: its rules on programs written here, and the metamorphic test of
//! `docs/viper/10-invariance-par-partition.md` on the generator's programs
//! ([`programs_proven_invariant_store_the_same_in_any_waves`]): a program is run with its
//! group cut into waves several ways, and one the analysis calls invariant must store the
//! same every way.

use std::collections::BTreeMap;

use super::super::partition::{self, Proof, Verdict};
use super::console::Console;
use super::fuzz::{caught, inputs, world};
use super::r#gen::{Case, Rng, SCRATCH, assemble, assemble_with, generate};
use super::reduce::reduce;
use super::text::{File, program as text};
use super::*;

const V_CMP_EQ_U32: u32 = 0xC2;
const V_CMP_LE_U32: u32 = 0xC3;
const V_FMAC_F32: u32 = 0x2B;
const S_ADD_U32: u32 = 0x00;
const S_CSELECT_B32: u32 = 0x0A;
const S_OR_B32: u32 = 0x10;
const S_CMP_LT_U32: u32 = 0x0A;
const S_CBRANCH_SCC1: u32 = 0x05;
const S_CBRANCH_VCCZ: u32 = 0x06;
const S_CBRANCH_EXECNZ: u32 = 0x09;

/// What the analysis proves of console `code`; none where it does not build.
fn proof_of(code: &[u8], wave64: bool, threads: u32) -> Option<Proof> {
    let native = native_of(code.to_vec(), wave64, threads);
    let p = ir::build(&native.code, native.wave64, native.vgprs).ok()?;
    let st = structure::structure(&p).ok()?;
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).ok()?;
    let io = io::raise(&p, &native).ok()?;
    let stw = partition::wave_form(&p, &st);
    Some(partition::prove(&native, &p, &st, stw.as_ref(), &io, &res))
}

/// Of a fixture's body ([`program`]): `v1` to `v3` are the lane's inputs, `v8` to `v11` are
/// stored at the end, `s0` to `s3` are root constants.
fn proof(body: fn(&mut Asm)) -> Proof {
    proof_of(&program(&Fixture { name: "", wave64: false, s0: None, body }), false, THREADS).expect("the fixture builds")
}

fn verdict(body: fn(&mut Asm)) -> (Verdict, &'static str) {
    let r = proof(body).report;
    (r.verdict, r.why)
}

const INVARIANT: (Verdict, &str) = (Verdict::Invariant, "");

/// Ends a chain of instructions where a body is one expression.
fn done(_: &mut Asm) {}

/// `v1 < v2` into EXEC, the old EXEC in `s20`, and a branch over the next `words` words
/// where no lane is left.
fn skip_unless_less(a: &mut Asm, words: i32) {
    a.vopc(V_CMP_LT_U32, v(1), 2).sop1(S_AND_SAVEEXEC_B32, 20, VCC).skip(S_CBRANCH_EXECZ, words);
}

#[test]
fn lane_arithmetic_on_inputs_and_root_constants_is_invariant() {
    let r = proof(|a| {
        a.vop2(V_ADD_NC_U32, 8, v(1), 2).sop2(S_ADD_U32, 16, 0, 1).vop2(V_ADD_NC_U32, 9, 16, 3);
    });
    assert_eq!((r.report.verdict, r.report.why, r.report.regions), (Verdict::Invariant, "", 0));
    assert!(r.report.draw > 0 && r.report.own > 0 && r.report.coll + r.report.unproven == 0, "{:?}", r.report);
}

/// Declassification 1: the branch over a region no lane is left for.
#[test]
fn a_region_skipped_when_no_lane_is_left_is_invariant_and_wide() {
    let r = proof(|a| {
        skip_unless_less(a, 2);
        a.sop2(S_ADD_U32, 16, 0, k(1)).vop2(V_ADD_NC_U32, 8, 16, 2);
        a.sop1(S_MOV_B32, EXEC, 20);
    });
    assert_eq!((r.report.verdict, r.report.regions, r.report.regions_wide, r.report.wave_scalars), (Verdict::Invariant, 1, 1, 0), "{:?} {:?}", r.report, r.narrow);
}

/// The same for a loop the wave leaves when no lane is left, as LLVM writes it.
#[test]
fn a_wave_loop_is_invariant_and_wide() {
    let r = proof(|a| {
        a.vop2(V_AND_B32, 4, k(3), 1).vop1(V_MOV_B32, 5, k(0)).sop1(S_MOV_B32, 20, k(0)).label("head");
        a.vop2(V_ADD_NC_U32, 8, v(2), 8);
        a.vop2(V_ADD_NC_U32, 5, k(1), 5).vopc(V_CMP_LE_U32, v(4), 5);
        a.sop2(S_OR_B32, 20, VCC, 20).sop2(S_ANDN2_B32, EXEC, EXEC, 20).branch(S_CBRANCH_EXECNZ, "head");
        a.sop2(S_OR_B32, EXEC, EXEC, 20);
    });
    assert_eq!((r.report.verdict, r.report.regions, r.report.regions_wide), (Verdict::Invariant, 1, 1), "{:?} {:?}", r.report, r.narrow);
}

/// W1: the wave's scalar, written where some lanes run, read where the others run too.
#[test]
fn a_scalar_written_under_a_mask_and_read_outside_it_needs_the_consoles_waves() {
    let r = proof(|a| {
        a.sop1(S_MOV_B32, 16, 1);
        skip_unless_less(a, 1);
        a.sop2(S_ADD_U32, 16, 0, k(1));
        a.sop1(S_MOV_B32, EXEC, 20).vop1(V_MOV_B32, 8, 16);
    });
    assert_eq!((r.report.verdict, r.report.why), (Verdict::ConsoleWaves, partition::ESCAPE));
    assert!(r.report.wave_scalars >= 1 && r.narrow == [partition::ESCAPE], "{:?} {:?}", r.report, r.narrow);
}

#[test]
fn a_scalar_a_wave_loop_leaves_needs_the_consoles_waves() {
    let found = verdict(|a| {
        a.vop2(V_AND_B32, 4, k(3), 1).vop1(V_MOV_B32, 5, k(0)).sop1(S_MOV_B32, 20, k(0)).sop1(S_MOV_B32, 16, k(0)).label("head");
        a.sop2(S_ADD_U32, 16, 16, k(1));
        a.vop2(V_ADD_NC_U32, 5, k(1), 5).vopc(V_CMP_LE_U32, v(4), 5);
        a.sop2(S_OR_B32, 20, VCC, 20).sop2(S_ANDN2_B32, EXEC, EXEC, 20).branch(S_CBRANCH_EXECNZ, "head");
        a.sop2(S_OR_B32, EXEC, EXEC, 20).vop1(V_MOV_B32, 8, 16);
    });
    assert_eq!(found, (Verdict::ConsoleWaves, partition::ESCAPE));
}

#[test]
fn a_plain_number_as_a_mask_needs_the_consoles_waves() {
    let found = verdict(|a| {
        a.sop1(S_MOV_B32, 20, EXEC).sop1(S_MOV_B32, EXEC, LIT).literal(0x5555_5555);
        a.vop2(V_ADD_NC_U32, 8, v(1), 2).sop1(S_MOV_B32, EXEC, 20);
    });
    assert_eq!(found, (Verdict::ConsoleWaves, partition::NUMBER_MASK));
}

#[test]
fn exec_and_a_ballot_read_as_numbers_need_the_consoles_waves() {
    assert_eq!(verdict(|a| done(a.vop1(V_MOV_B32, 8, EXEC))), (Verdict::ConsoleWaves, partition::EXEC_DATA));
    assert_eq!(verdict(|a| done(a.vopc(V_CMP_LT_U32, v(1), 2).vop1(V_MOV_B32, 8, VCC))), (Verdict::ConsoleWaves, partition::MASK_NUMBER));
    assert_eq!(verdict(|a| done(a.vopc(V_CMP_LT_U32, v(1), 2).sop2(S_ADD_U32, 16, VCC, k(1)).vop1(V_MOV_B32, 8, 16))), (Verdict::ConsoleWaves, partition::MASK_NUMBER));
}

/// SCC of a mask operation is "some lane of the wave has the bit".
#[test]
fn a_wave_wide_test_read_as_data_needs_the_consoles_waves() {
    let found = verdict(|a| {
        a.vopc(V_CMP_LT_U32, v(1), 2).sop1(S_AND_SAVEEXEC_B32, 20, VCC).sop2(S_CSELECT_B32, 16, 0, 1);
        a.sop1(S_MOV_B32, EXEC, 20).vop1(V_MOV_B32, 8, 16);
    });
    assert_eq!(found, (Verdict::ConsoleWaves, partition::WAVE_TEST));
}

#[test]
fn a_first_lane_read_is_the_waves_unless_every_lane_holds_the_number() {
    let first = |a: &mut Asm| done(a.vop1(V_READFIRSTLANE_B32, 16, v(1)).vop1(V_MOV_B32, 8, 16));
    assert_eq!(verdict(first), (Verdict::ConsoleWaves, partition::FIRST_LANE));
    assert_eq!(verdict(|a| done(a.vop1(V_MOV_B32, 4, 0).vop1(V_READFIRSTLANE_B32, 16, v(4)).vop1(V_MOV_B32, 8, 16))), INVARIANT);
}

/// An accumulator reads its destination: what it held stays in what it writes.
#[test]
fn an_accumulator_keeps_what_its_destination_held() {
    let kept = |a: &mut Asm| done(a.vop1(V_READFIRSTLANE_B32, 16, v(1)).vop1(V_MOV_B32, 8, 16).vop2(V_FMAC_F32, 8, v(2), 3));
    assert_eq!(verdict(kept), (Verdict::ConsoleWaves, partition::FIRST_LANE));
    assert_eq!(verdict(|a| done(a.vop1(V_READFIRSTLANE_B32, 16, v(1)).vop1(V_MOV_B32, 8, 16).vop2(V_MUL_F32, 8, v(2), 3))), INVARIANT);
}

/// A waterfall loop over `v<key> & 3` (held in `v23`, which the generator's programs have
/// written in every lane): the lanes of the first lane's value add it to `v<work>`.
fn waterfall(a: &mut Asm, key: u32, work: u32, before: fn(&mut Asm)) {
    a.vop2(V_AND_B32, 23, k(3), key).sop1(S_MOV_B32, 30, EXEC).label("pass");
    a.vop1(V_READFIRSTLANE_B32, 31, v(23));
    before(a);
    a.vopc(V_CMP_EQ_U32, 31, 23).sop1(S_AND_SAVEEXEC_B32, 32, VCC);
    a.vop2(V_ADD_NC_U32, work, 31, work);
    a.sop2(S_ANDN2_B32, EXEC, 32, EXEC).branch(S_CBRANCH_EXECNZ, "pass").sop1(S_MOV_B32, EXEC, 30);
}

/// Declassification 2: the waterfall loop, and the same without its compare, with work the
/// waiting lanes do too, and with its scalar read behind the loop.
#[test]
fn a_waterfall_loop_is_invariant_only_in_its_own_shape() {
    assert_eq!(verdict(|a| waterfall(a, 1, 8, |_| {})), INVARIANT);
    let unguarded = |a: &mut Asm| done(a.vop1(V_READFIRSTLANE_B32, 31, v(1)).vop2(V_ADD_NC_U32, 8, 31, 8));
    assert_eq!(verdict(unguarded), (Verdict::ConsoleWaves, partition::FIRST_LANE));
    let counted = |a: &mut Asm| waterfall(a, 1, 8, |a| done(a.vop2(V_ADD_NC_U32, 9, k(1), 9)));
    assert_eq!(verdict(counted), (Verdict::ConsoleWaves, partition::FIRST_LANE));
    let left = |a: &mut Asm| {
        waterfall(a, 1, 8, |_| {});
        a.vop1(V_MOV_B32, 9, 31);
    };
    assert_eq!(verdict(left), (Verdict::ConsoleWaves, partition::ESCAPE));
}

#[test]
fn a_load_from_a_view_the_program_writes_is_not_proven() {
    assert_eq!(verdict(|a| done(a.load(8, AT, OUT, 0))), (Verdict::Unknown, partition::MEMORY));
    assert_eq!(verdict(|a| done(a.load(8, AT, IN, 0))), INVARIANT);
}

/// EXEC given back inside the region: the wave runs the lanes that skipped it.
#[test]
fn lanes_brought_back_inside_a_skipped_region_are_not_proven() {
    let found = verdict(|a| {
        skip_unless_less(a, 2);
        a.sop1(S_MOV_B32, EXEC, 20).vop2(V_ADD_NC_U32, 8, v(1), 2);
        a.sop1(S_MOV_B32, EXEC, 20);
    });
    assert_eq!(found, (Verdict::Unknown, partition::REVIVED));
    // A branch on a compare that does not narrow EXEC: if some lane holds, every lane runs.
    let any = |a: &mut Asm| done(a.vopc(V_CMP_LT_U32, v(1), 2).skip(S_CBRANCH_VCCZ, 1).vop2(V_ADD_NC_U32, 8, v(1), 2));
    assert_eq!(verdict(any), (Verdict::Unknown, partition::REVIVED));
}

/// A mask the region writes, which the lanes that skipped hold otherwise.
#[test]
fn a_mask_written_in_a_skipped_region_and_read_behind_it_is_not_proven() {
    let found = verdict(|a| {
        a.sop1(S_MOV_B32, 22, EXEC);
        skip_unless_less(a, 2);
        a.vopc(V_CMP_GT_U32, v(1), 3).sop1(S_MOV_B32, 22, VCC);
        a.sop1(S_MOV_B32, EXEC, 20).sop2(S_AND_B32, EXEC, EXEC, 22);
        a.vop2(V_ADD_NC_U32, 8, v(1), 2).sop1(S_MOV_B32, EXEC, 20);
    });
    assert_eq!(found, (Verdict::Unknown, partition::CROSSING));
}

/// Invariant, but not the wave's to take alone: its lanes may hold different counts.
#[test]
fn a_region_that_reads_a_scalar_not_proven_one_number_stays_per_lane() {
    let r = proof(|a| {
        a.sop1(S_MOV_B32, 16, k(0)).label("again");
        skip_unless_less(a, 1);
        a.vop2(V_ADD_NC_U32, 8, 16, 8);
        a.sop1(S_MOV_B32, EXEC, 20).sop2(S_ADD_U32, 16, 16, k(1)).sopc(S_CMP_LT_U32, 16, k(3)).branch(S_CBRANCH_SCC1, "again");
    });
    assert_eq!((r.report.verdict, r.report.regions_wide, &r.narrow[..]), (Verdict::Invariant, 0, &[partition::OUTER][..]), "{:?}", r.report);
}

/// The ways a group is cut into waves: lanes of a wave (0: the console's) and whether the
/// threads take their places shuffled.
const PARTITIONS: [(usize, bool); 8] = [(0, false), (32, false), (16, false), (7, false), (1, false), (0, true), (16, true), (7, true)];

/// What console `code` leaves in the output buffer with the group cut into waves of
/// `width` lanes, the threads in `order`.
fn stores(code: &[u8], case: &Case, world: &World, width: usize, order: &[u32]) -> Result<Vec<u8>, String> {
    caught(|| {
        let mut sgprs = world.constants.to_vec();
        sgprs.extend([TABLE, 0]);
        let mut c = Console {
            wave64: case.wave64,
            threads: case.threads,
            sgprs,
            memory: (TABLE.into(), bytes(&table(world))),
            buffers: vec![world.output.clone(), world.input.clone()],
            alone: false,
            width,
            order: order.to_vec(),
            denormals: false,
            no_first_lane: false,
        };
        c.run(code);
        c.buffers.swap_remove(0)
    })
}

/// Whether the case's code stores the same however its group is cut ([`PARTITIONS`]), on
/// each of its dispatches; none where the console does not run it.
fn invariant(code: &[u8], case: &Case) -> Option<bool> {
    let mut rng = Rng::new(case.seed ^ 0x9A27_1710);
    let mut shuffled: Vec<u32> = (0..case.threads).collect();
    for at in (1..shuffled.len()).rev() {
        shuffled.swap(at, rng.below(at as u32 + 1) as usize);
    }
    let mut same = true;
    for input in inputs(case) {
        let world = world(&input);
        let run = |&(width, mixed): &(usize, bool)| stores(code, case, &world, width, if mixed { &shuffled } else { &[] });
        let first = run(&PARTITIONS[0]).ok()?;
        same &= PARTITIONS[1..].iter().all(|p| run(p).as_ref() == Ok(&first));
    }
    Some(same)
}

/// The case's code; for one seed in four of a wave32 case, with a waterfall loop behind its
/// body (the generator makes none), and for one in eight with a first-lane read alone.
fn code(case: &Case) -> Vec<u8> {
    let (key, work) = (1 + (case.seed >> 3) as u32 % 8, 1 + (case.seed >> 6) as u32 % 8);
    let stored = |a: &mut Asm| done(a.store(work, AT, OUT, 256 * u32::from(SCRATCH)));
    match case.seed % 8 {
        3 | 7 if !case.wave64 => assemble_with(case, |a| {
            waterfall(a, key, work, |_| {});
            stored(a);
        }),
        5 if !case.wave64 => assemble_with(case, |a| {
            a.vop1(V_READFIRSTLANE_B32, 31, v(key)).vop2(V_ADD_NC_U32, work, 31, work);
            stored(a);
        }),
        _ => assemble(case),
    }
}

type Judged = Option<(Case, Proof, bool)>;

fn judge(seed: u64) -> Judged {
    let case = generate(seed);
    let code = code(&case);
    let (proof, same) = (proof_of(&code, case.wave64, case.threads)?, invariant(&code, &case)?);
    Some((case, proof, same))
}

/// The seeds judged on every core, in the order of the seeds.
fn judge_all(seeds: std::ops::Range<u64>) -> Vec<(u64, Judged)> {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    let mut judged: Vec<(u64, Judged)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|worker| {
                let mine = seeds.clone().skip(worker as usize).step_by(workers as usize);
                scope.spawn(move || mine.map(|seed| (seed, judge(seed))).collect::<Vec<_>>())
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("a seed panicked")).collect()
    });
    judged.sort_by_key(|(seed, _)| *seed);
    judged
}

/// The metamorphic test: `LARP_PARTITION_SEEDS` programs (500) from seed
/// `LARP_PARTITION_START` (0), spread over the cores. A program proven invariant that stores
/// otherwise in some partition is a fault of the analysis: the least such program is
/// printed. The table (`--nocapture`) counts the programs by verdict and by what the runs
/// showed.
#[test]
fn programs_proven_invariant_store_the_same_in_any_waves() {
    let variable = |name: &str, default: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    let (start, seeds) = (variable("LARP_PARTITION_START", 0), variable("LARP_PARTITION_SEEDS", 500));
    // By verdict and reason: programs that stored the same in every partition, and not.
    let mut table: BTreeMap<(String, &str), [u32; 2]> = BTreeMap::new();
    let (mut unsound, mut skipped, mut regions, mut escaping, mut cascades) = (Vec::new(), 0, [0u32; 2], [0u32; 2], [0u32; 2]);
    for (seed, judged) in judge_all(start..start + seeds) {
        let Some((case, proof, same)) = judged else {
            skipped += 1;
            continue;
        };
        let r = proof.report;
        table.entry((format!("{:?}", r.verdict), r.why)).or_default()[usize::from(!same)] += 1;
        regions[0] += r.regions;
        regions[1] += r.regions_wide;
        if r.wave_scalars > 0 {
            escaping[usize::from(!same)] += 1;
        }
        if matches!(seed % 8, 3 | 7) && !case.wave64 {
            cascades[0] += 1;
            cascades[1] += u32::from(r.verdict == Verdict::Invariant);
        }
        if r.verdict == Verdict::Invariant && !same {
            unsound.push(seed);
        }
    }
    println!("\n{seeds} programs from seed {start}, {skipped} not built or not run; {} regions, {} the wave may take alone\n", regions[0], regions[1]);
    println!("{:>9} {:>8}  verdict, first reason", "invariant", "variant");
    for ((verdict, why), [same, differ]) in &table {
        println!("{same:>9} {differ:>8}  {verdict} {why}");
    }
    println!("\n{} programs hold a scalar written under a lane mask and read outside it; {} of them stored the same in every partition", escaping[0] + escaping[1], escaping[0]);
    println!("{} programs end in a waterfall loop; {} of them are proven invariant", cascades[0], cascades[1]);
    let Some(&seed) = unsound.first() else { return };
    let case = generate(seed);
    let mut fails = |c: &Case| {
        let code = assemble(c);
        proof_of(&code, c.wave64, c.threads).is_some_and(|p| p.report.verdict == Verdict::Invariant) && invariant(&code, c) == Some(false)
    };
    let least = reduce(&case, 2000, &mut fails).map_or("(with its tail only)".into(), |c| text(&c));
    panic!("proven invariant, and the stores differ by partition: seeds {unsound:?}; the least of seed {seed}:\n{least}");
}

/// Programs the analysis got wrong once, kept as text (`partition/*.txt`, a corpus file's
/// form): none is proven invariant while its stores differ by partition, and each has the
/// verdict its file says.
#[test]
fn the_programs_kept_have_their_verdicts() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("difftest/partition");
    let Ok(files) = std::fs::read_dir(&dir) else { return };
    for path in files.map(|e| e.expect("an entry").path()) {
        let file = File::parse(&std::fs::read_to_string(&path).expect("a file")).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let code = assemble(&file.case);
        let r = proof_of(&code, file.case.wave64, file.case.threads).expect("it builds").report;
        assert_eq!(format!("{:?} {}", r.verdict, r.why).trim(), file.verdict, "{}", path.display());
        assert!(r.verdict != Verdict::Invariant || invariant(&code, &file.case) == Some(true), "{}", path.display());
    }
}

/// Programs for `LARP_WAVE_FLOW`, each with whether a region of it is the wave's to take:
/// a skipped region with a scalar of its own; two regions, one inside the other, around a
/// counted loop; a wave loop with a region in it; a region of many lane writes (each a
/// select once the wave takes it); and the W1 shape, which stays per lane.
fn flows() -> Vec<(Fixture, bool)> {
    let fixture = |name, body| Fixture { name, wave64: false, s0: None, body };
    vec![
        (
            fixture("region", |a| {
                skip_unless_less(a, 2);
                a.sop2(S_ADD_U32, 16, 0, k(1)).vop2(V_ADD_NC_U32, 8, 16, 2);
                a.sop1(S_MOV_B32, EXEC, 20);
            }),
            true,
        ),
        (
            fixture("nested", |a| {
                skip_unless_less(a, 11);
                a.sop2(S_ADD_U32, 16, 0, 1).vop2(V_ADD_NC_U32, 8, 16, 2);
                a.vopc(V_CMP_GT_U32, v(3), 2).sop1(S_AND_SAVEEXEC_B32, 22, VCC).skip(S_CBRANCH_EXECZ, 5);
                a.sop1(S_MOV_B32, 17, k(0));
                a.vop2(V_ADD_NC_U32, 9, 17, 9).sop2(S_ADD_U32, 17, 17, k(1)).sopc(S_CMP_LT_U32, 17, k(3)).skip(S_CBRANCH_SCC1, -4);
                a.sop1(S_MOV_B32, EXEC, 22).vop2(V_XOR_B32, 10, v(8), 9);
                a.sop1(S_MOV_B32, EXEC, 20);
            }),
            true,
        ),
        (
            fixture("loop", |a| {
                a.vop2(V_AND_B32, 4, k(3), 1).vop1(V_MOV_B32, 5, k(0)).sop1(S_MOV_B32, 20, k(0)).label("head");
                a.sop2(S_ADD_U32, 16, 0, k(7)).vop2(V_ADD_NC_U32, 8, 16, 8);
                a.vopc(V_CMP_LT_U32, v(8), 2).sop1(S_AND_SAVEEXEC_B32, 22, VCC).skip(S_CBRANCH_EXECZ, 1);
                a.vop2(V_ADD_NC_U32, 9, v(3), 9);
                a.sop1(S_MOV_B32, EXEC, 22);
                a.vop2(V_ADD_NC_U32, 5, k(1), 5).vopc(V_CMP_LE_U32, v(4), 5);
                a.sop2(S_OR_B32, 20, VCC, 20).sop2(S_ANDN2_B32, EXEC, EXEC, 20).branch(S_CBRANCH_EXECNZ, "head");
                a.sop2(S_OR_B32, EXEC, EXEC, 20);
            }),
            true,
        ),
        (
            fixture("lane_writes", |a| {
                skip_unless_less(a, 8);
                for n in 0..4 {
                    a.vop2(V_ADD_NC_U32, 8 + n, v(1 + n % 3), 8 + n).vop2(V_XOR_B32, 4 + n, v(8 + n), 2);
                }
                a.sop1(S_MOV_B32, EXEC, 20);
            }),
            true,
        ),
        (
            fixture("escape", |a| {
                a.sop1(S_MOV_B32, 16, 1);
                skip_unless_less(a, 1);
                a.sop2(S_ADD_U32, 16, 0, k(1));
                a.sop1(S_MOV_B32, EXEC, 20).vop1(V_MOV_B32, 8, 16);
            }),
            false,
        ),
    ]
}

/// Without `LARP_WAVE_FLOW` a translation is the per-lane one, to the instruction.
#[test]
fn without_the_switch_the_translation_is_the_per_lane_one() {
    assert!(!super::super::wave_flow());
    for f in flows().iter().map(|f| &f.0).chain(&fixtures()) {
        assert_eq!(translate_native(&native(f)).unwrap().0.text(), translate_plain(&native(f)).unwrap().0.text(), "{}", f.name);
    }
}

/// `LARP_WAVE_FLOW=proven`: the regions proven are taken by the whole host wave, with no
/// wave size declared, and the translation stores what the console stores on host waves of
/// 1 to 64 lanes, the threads in order and not; a program with none proven is translated as
/// before. Prints what the form changes in the module and in the divergence model.
#[test]
fn the_wave_wide_form_stores_what_the_console_stores() {
    if !alone("emit::difftest::partition::the_wave_wide_form_stores_what_the_console_stores", &[("LARP_WAVE_FLOW", "proven")]) {
        return;
    }
    let mixed: Vec<u32> = (0..THREADS).map(|n| n * 37 % THREADS).collect();
    println!("{:<12} {:>12} {:>9} {:>9} {:>9} {:>9} {:>9}", "", "instructions", "branches", "phis", "", "max live", "");
    println!("{:<12} {:>12} {:>9} {:>9} {:>9} {:>9} {:>9}", "program", "", "divergent", "uniform", "sync", "scalar", "vector");
    for (f, wide) in flows() {
        let (plain, ..) = translate_plain(&native(&f)).unwrap();
        let (module, shader, wave) = translate_native(&native(&f)).unwrap();
        assert_eq!((wave, module.text().contains("dx.op.waveA")), (None, wide), "{}", f.name);
        assert_eq!(module.text() != plain.text(), wide, "{}", f.name);
        if std::env::var_os("LARP_DIFFTEST_DUMP").is_some() {
            eprintln!("{} per lane:\n{}{} wave-wide:\n{}", f.name, plain.text(), f.name, module.text());
        }
        for m in [&plain, &module] {
            let s = m.stats(Default::default());
            let (d, live) = (s.divergence, s.max_live);
            let form = if std::ptr::eq(m, &plain) { "per lane" } else { "wave-wide" };
            println!("{:<12} {:>12} {:>9} {:>9} {:>9} {:>9} {:>9}  {form}", f.name, s.kinds.values().sum::<u32>(), d.branches.divergent, d.phis.uniform, d.phis.sync, live.scalar, live.vector);
        }
        if !wide {
            continue;
        }
        for (round, world) in worlds(&f).iter().enumerate() {
            let want = run_console(&f, world);
            for (lanes, order) in [1, 7, 16, 32, 64].into_iter().flat_map(|n| [(n, &[][..]), (n, &mixed[..])]) {
                let got = host_run_in(&module, &shader, world, lanes, THREADS, order);
                same(&format!("{} (dispatch {round}, host waves of {lanes}, {} threads mixed)", f.name, order.len()), world, &got, &want);
            }
        }
    }
}
