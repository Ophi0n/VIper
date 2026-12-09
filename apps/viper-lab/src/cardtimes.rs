//! The card's time by program, from the lines a run with
//! `LARP_CARD_TIMES=1` logs (`larp-gpu` `cardzones.rs`, `report`):
//!
//! ```text
//! the card's time by what ran (LARP_CARD_TIMES), per frame over N frames: graphics queue
//! X ms in K kinds, ...; the heaviest as ms a frame (stretches a frame, the longest stretch
//! in ms): NAME MS (STRETCHES, LONGEST); ...; the draws of all pipelines by their last
//! stage's program (the pixel program where there is one), the heaviest thirty of K as ms
//! a frame: NAME MS; ...
//! ```
//!
//! A program's name is `<stage> <hash>`, or `<name> [<stage> <hash>]` with
//! `LARP_SHADER_NAMES`. A compute pipeline is listed among the heaviest
//! under its one program (with ` (compute queue)` on that queue); the draws
//! of a graphics pipeline go to its last stage's program, in the second list.

use std::collections::BTreeMap;

const LINE: &str = "the card's time by what ran (LARP_CARD_TIMES), per frame over ";
const HEAVIEST: &str =
    "the heaviest as ms a frame (stretches a frame, the longest stretch in ms): ";
const DRAWS: &str = "; the draws of all pipelines by their last stage's program";
const DRAWS_LIST: &str = " as ms a frame: ";
/// What the names of the time between a queue's lists start with.
const BETWEEN: &str = "between lists";
const STAGES: [&str; 7] = [
    "vertex", "pixel", "compute", "mesh", "domain", "hull", "geometry",
];

/// The programs a name holds, each as `<hash>.<stage>`.
fn programs(name: &str) -> Vec<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    let program = |pair: &[&str]| {
        let stage = pair[0].trim_start_matches('[');
        let hash = pair[1].trim_end_matches(']');
        let hex = hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (hex && STAGES.contains(&stage)).then(|| format!("{hash}.{stage}"))
    };
    words.windows(2).filter_map(program).collect()
}

/// The milliseconds a frame of each program (`<hash>.<stage>`) over every
/// such line of `log`: its time summed over the lines by their frames,
/// divided by the frames of all of them. A program a line does not list
/// (below its forty heaviest, or its thirty for draws) counts as none there.
pub fn parse(log: &str) -> BTreeMap<String, f64> {
    let mut sums: BTreeMap<String, f64> = BTreeMap::new();
    let mut all_frames = 0.0;
    for line in log.lines() {
        let Some((_, rest)) = line.split_once(LINE) else {
            continue;
        };
        let Some(frames) = rest.split(' ').next().and_then(|n| n.parse::<f64>().ok()) else {
            continue;
        };
        let Some((_, lists)) = rest.split_once(HEAVIEST) else {
            continue;
        };
        let (heaviest, draws) = lists.split_once(DRAWS).unwrap_or((lists, ""));
        let draws = draws.split_once(DRAWS_LIST).map_or("", |(_, list)| list);
        all_frames += frames;
        let entries = heaviest
            .split("; ")
            // (`NAME MS (STRETCHES, LONGEST)`; a pipeline's draws are in the other list,
            // and the time between lists is no program's, whatever work it came after)
            .filter(|entry| !entry.starts_with("draws") && !entry.starts_with(BETWEEN))
            .filter_map(|entry| entry.rsplit_once(" ("))
            .map(|(entry, _)| entry)
            .chain(draws.split("; "));
        for entry in entries {
            let Some((name, ms)) = entry.trim().rsplit_once(' ') else {
                continue;
            };
            let (Ok(ms), Ok([program])) =
                (ms.parse::<f64>(), <[String; 1]>::try_from(programs(name)))
            else {
                continue;
            };
            *sums.entry(program).or_default() += ms * frames;
        }
    }
    sums.into_iter()
        .map(|(program, sum)| (program, sum / all_frames))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line as `cardzones::report` formats it: the heaviest as
    /// `{name}{tag} {ms:.3} ({n:.1}, {longest:.3})`, the draws as `{name} {ms:.3}`.
    fn line(frames: u32, heaviest: &str, draws: &str) -> String {
        format!(
            "2026-01-01T00:00:00.000000Z  INFO larp_gpu::cardzones: the card's time by what ran (LARP_CARD_TIMES), \
             per frame over {frames} frames: graphics queue 26.30 ms in 412 kinds, compute queue 1.20 ms in 3 kinds, \
             0.0 marks not taken (list full); the heaviest as ms a frame (stretches a frame, the longest stretch in \
             ms): {heaviest}; the draws of all pipelines by their last stage's program (the pixel program where \
             there is one), the heaviest thirty of 380 as ms a frame: {draws}"
        )
    }

    const HEAVIEST: &str = "compute 39f0e9aeb156a61c 13.700 (1.0, 14.100); \
        draws: vertex 1111111111111111 + pixel 2222222222222222 2.500 (310.0, 0.400); \
        between lists 1.250 (9.0, 0.300); \
        between lists: a submission sent and not begun, no wait put on the queue (compute queue) 0.100 (1.0, 0.100); \
        between lists: a list the queue had and not begun, after compute 39f0e9aeb156a61c 0.700 (2.0, 0.500); \
        Gather [compute 7a071f906f98311b] (compute queue) 1.600 (2.0, 0.900); \
        compute 7a071f906f98311b 0.400 (1.0, 0.400); \
        dispatches 0.010 (1.0, 0.010)";
    const DRAWS: &str = "pixel 2222222222222222 4.125; Sky [pixel 3333333333333333] 0.500; mesh 4444444444444444 0.250";

    #[test]
    fn a_line_gives_each_program_its_time() {
        let times = parse(&line(300, HEAVIEST, DRAWS));
        let expected = [
            ("2222222222222222.pixel", 4.125),
            ("3333333333333333.pixel", 0.5),
            ("39f0e9aeb156a61c.compute", 13.7),
            ("4444444444444444.mesh", 0.25),
            ("7a071f906f98311b.compute", 2.0),
        ];
        assert_eq!(times.len(), expected.len());
        for (program, ms) in expected {
            assert!(
                (times[program] - ms).abs() < 1e-9,
                "{program}: {}",
                times[program]
            );
        }
    }

    #[test]
    fn lines_weigh_by_their_frames() {
        let log = format!(
            "other line\n{}\n{}\n",
            line(
                100,
                "compute 39f0e9aeb156a61c 10.000 (1.0, 10.000)",
                "pixel 2222222222222222 3.000"
            ),
            line(
                300,
                "compute 39f0e9aeb156a61c 2.000 (1.0, 2.000)",
                "pixel 3333333333333333 1.000"
            ),
        );
        let times = parse(&log);
        assert!((times["39f0e9aeb156a61c.compute"] - 4.0).abs() < 1e-9);
        assert!((times["2222222222222222.pixel"] - 0.75).abs() < 1e-9);
        assert!((times["3333333333333333.pixel"] - 0.75).abs() < 1e-9);
    }

    #[test]
    fn a_log_without_the_line_gives_nothing() {
        assert!(parse("31.0 fps, 32.1 ms/frame\n").is_empty());
        assert!(parse("").is_empty());
    }
}
