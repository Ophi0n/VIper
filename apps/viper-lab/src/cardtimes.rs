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
//!
//! `viper-lab cardtimes` summarises whole logs: those lines and the two of
//! `larp-gpu` `host.rs` before them, every five seconds (`N fps, X
//! ms/frame ...` and `times between presents ...`), read as
//! `scripts/bench/Summarize-Bench.ps1` reads them. It writes numbers,
//! program hashes and the layer's names of its work, never a line of a log.
//!
//! NOT TESTED AGAINST A REAL `play.log`: the tests feed it lines written
//! after the format strings, and the synthetic samples of `scripts/bench`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::json::Json;

/// `host.rs`, the frame line of a report.
const FRAME: &str = "{} fps, {} ms/frame ({} ms preparing: copies {} ms {} MB; {} ms on the GPU; \
                     {} ms copying back {} MB), {} draws/frame";
/// `host.rs`, `intervals_line`.
const PRESENTS: &str = "times between presents over {} frames: shortest {} ms, median {}, \
                        95th percentile {}, 99th {}, longest {};";
/// `cardzones.rs`, `report`: the line up to its lists.
const CARD: &str = "the card's time by what ran (LARP_CARD_TIMES), per frame over {} frames: \
                    graphics queue {} ms in {} kinds, compute queue {} ms in {} kinds, {} marks \
                    not taken";
const HEAVIEST: &str =
    "the heaviest as ms a frame (stretches a frame, the longest stretch in ms): ";
const DRAWS: &str = "; the draws of all pipelines by their last stage's program";
const DRAWS_LIST: &str = " as ms a frame: ";
/// What the names of the time between a queue's lists start with.
const BETWEEN: &str = "between lists";
const STAGES: [&str; 7] = [
    "vertex", "pixel", "compute", "mesh", "domain", "hull", "geometry",
];

/// The numbers of `text` where `pattern` has `{}`, the rest of the pattern
/// found in `text` as it is. A pattern that starts with `{}` starts at the
/// word before its first text.
fn scan(text: &str, pattern: &str) -> Option<Vec<f64>> {
    let mut texts = pattern.split("{}");
    let first = texts.next()?;
    let mut at = text.find(first)? + first.len();
    let mut numbers = Vec::new();
    for next in texts {
        let end = at + text[at..].find(next)?;
        numbers.push(text[at..end].rsplit(' ').next()?.parse().ok()?);
        at = end + next.len();
    }
    Some(numbers)
}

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

/// The one program a kind of work is: a compute pipeline's dispatches, or
/// the last stage of pipelines' draws. Not a pipeline's draws (they are in
/// the other list), nor the time between lists, whatever work it came after.
fn program_of(name: &str) -> Option<String> {
    if name.starts_with("draws") || name.starts_with(BETWEEN) {
        return None;
    }
    let [program] = <[String; 1]>::try_from(programs(name)).ok()?;
    Some(program)
}

/// One `LARP_CARD_TIMES` line: the frames it is over, the two queues' sums
/// and its two lists, each entry a name and its milliseconds a frame.
struct CardLine<'a> {
    frames: f64,
    graphics_ms: f64,
    compute_ms: f64,
    heaviest: Vec<(&'a str, f64)>,
    draws: Vec<(&'a str, f64)>,
}

/// An entry of the draws: `NAME MS`.
fn entry(entry: &str) -> Option<(&str, f64)> {
    let (name, ms) = entry.trim().rsplit_once(' ')?;
    Some((name, ms.parse().ok()?))
}

/// An entry of the heaviest: `NAME MS (STRETCHES, LONGEST)`.
fn timed(timed: &str) -> Option<(&str, f64)> {
    entry(timed.rsplit_once(" (")?.0)
}

fn card_line(line: &str) -> Option<CardLine<'_>> {
    let numbers = scan(line, CARD)?;
    let (_, lists) = line.split_once(HEAVIEST)?;
    let (heaviest, draws) = lists.split_once(DRAWS).unwrap_or((lists, ""));
    let draws = draws.split_once(DRAWS_LIST).map_or("", |(_, list)| list);
    Some(CardLine {
        frames: numbers[0],
        graphics_ms: numbers[1],
        compute_ms: numbers[3],
        heaviest: heaviest.split("; ").filter_map(timed).collect(),
        draws: draws.split("; ").filter_map(entry).collect(),
    })
}

impl<'a> CardLine<'a> {
    /// The milliseconds a frame of each program (`<hash>.<stage>`).
    fn programs(&self) -> BTreeMap<String, f64> {
        let mut sums = BTreeMap::new();
        for (name, ms) in self.heaviest.iter().chain(&self.draws) {
            if let Some(program) = program_of(name) {
                *sums.entry(program).or_default() += ms;
            }
        }
        sums
    }

    /// The heaviest that are no program's: the layer's own work and the
    /// time between lists, without the draws of each pipeline.
    fn zones(&self) -> impl Iterator<Item = (&'a str, f64)> {
        let zone =
            |(name, _): &(&str, f64)| !name.starts_with("draws: ") && program_of(name).is_none();
        self.heaviest.iter().copied().filter(zone)
    }
}

/// The milliseconds a frame of each program (`<hash>.<stage>`) over every
/// such line of `log`: its time summed over the lines by their frames,
/// divided by the frames of all of them. A program a line does not list
/// (below its forty heaviest, or its thirty for draws) counts as none there.
pub fn parse(log: &str) -> BTreeMap<String, f64> {
    let mut sums: BTreeMap<String, f64> = BTreeMap::new();
    let mut all_frames = 0.0;
    for line in log.lines().filter_map(card_line) {
        all_frames += line.frames;
        for (program, ms) in line.programs() {
            *sums.entry(program).or_default() += ms * line.frames;
        }
    }
    sums.into_iter()
        .map(|(program, sum)| (program, sum / all_frames))
        .collect()
}

/// The numbers of a report, by `Summarize-Bench.ps1`'s names: six of the
/// frame line, four of the times between presents, the card's two queues.
const METRICS: [&str; 12] = [
    "fps",
    "ms/frame",
    "ms preparing",
    "copies ms",
    "copies MB",
    "draws/frame",
    "present median ms",
    "present p95 ms",
    "present p99 ms",
    "present longest ms",
    "card graphics queue ms",
    "card compute queue ms",
];

/// The reports of one log, or of several: a sample of each number for
/// every report kept that has it.
#[derive(Default)]
struct Samples {
    frame_lines: u64,
    kept: u64,
    /// By [`METRICS`]' names.
    metrics: BTreeMap<&'static str, Vec<f64>>,
    /// By `<hash>.<stage>`.
    programs: BTreeMap<String, Vec<f64>>,
    /// By the layer's name of the work ([`CardLine::zones`]).
    zones: BTreeMap<String, Vec<f64>>,
    /// Entries left out for their name ([`plain`]).
    withheld: u64,
}

/// Whether a name of work can be repeated: the layer's own are letters,
/// digits, spaces and these marks. Anything else (a path has `\`, `/` or
/// `.`) is not written.
fn plain(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || " :,'()+-[]".contains(c))
}

impl Samples {
    fn add(&mut self, names: &[&'static str], values: &[f64]) {
        for (name, value) in names.iter().zip(values) {
            self.metrics.entry(name).or_default().push(*value);
        }
    }

    /// The reports of `log` whose frame line has `min_draws` draws a frame
    /// or more (menus and loading screens have fewer). A report is the
    /// times between presents, the frame line, then the card's times.
    fn read(log: &str, min_draws: f64) -> Samples {
        let mut samples = Samples::default();
        let mut presents = None;
        let mut kept = false;
        for line in log.lines() {
            if let Some(numbers) = scan(line, PRESENTS) {
                presents = Some(numbers);
                continue;
            }
            if let Some(frame) = scan(line, FRAME) {
                samples.frame_lines += 1;
                kept = frame[8] >= min_draws;
                if kept {
                    samples.kept += 1;
                    samples.add(&METRICS[..5], &frame[..5]);
                    samples.add(&METRICS[5..6], &frame[8..]);
                }
                if let (true, Some(presents)) = (kept, presents.take()) {
                    samples.add(&METRICS[6..10], &presents[2..]);
                }
                continue;
            }
            let Some(card) = card_line(line).filter(|_| kept) else {
                continue;
            };
            samples.add(&METRICS[10..], &[card.graphics_ms, card.compute_ms]);
            for (program, ms) in card.programs() {
                samples.programs.entry(program).or_default().push(ms);
            }
            for (name, ms) in card.zones() {
                if !plain(name) {
                    samples.withheld += 1;
                    continue;
                }
                samples.zones.entry(name.to_owned()).or_default().push(ms);
            }
        }
        samples
    }

    fn merge(&mut self, other: &Samples) {
        self.frame_lines += other.frame_lines;
        self.kept += other.kept;
        self.withheld += other.withheld;
        for (name, values) in &other.metrics {
            self.metrics.entry(name).or_default().extend(values);
        }
        for (name, values) in &other.programs {
            self.programs
                .entry(name.clone())
                .or_default()
                .extend(values);
        }
        for (name, values) in &other.zones {
            self.zones.entry(name.clone()).or_default().extend(values);
        }
    }

    fn json(&self) -> Json {
        let rows = |map: &BTreeMap<String, Vec<f64>>| {
            Json::obj(
                map.iter()
                    .map(|(name, values)| (name.clone(), stats_json(values))),
            )
        };
        let metrics = self
            .metrics
            .iter()
            .map(|(name, values)| (*name, stats_json(values)));
        Json::obj([
            ("frame_lines", Json::from(self.frame_lines)),
            ("kept", Json::from(self.kept)),
            ("metrics", Json::obj(metrics)),
            ("programs", rows(&self.programs)),
            ("zones", rows(&self.zones)),
            ("names_withheld", Json::from(self.withheld)),
        ])
    }
}

/// Of samples: their median, mean, 5th and 95th percentile, a percentile
/// between the two samples nearest to it as `Summarize-Bench.ps1` takes it.
pub fn stats(values: &[f64]) -> [f64; 4] {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let percentile = |share: f64| {
        let at = (sorted.len() - 1) as f64 * share;
        let (low, high) = (sorted[at.floor() as usize], sorted[at.ceil() as usize]);
        low + (high - low) * at.fract()
    };
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    [percentile(0.5), mean, percentile(0.05), percentile(0.95)]
}

fn stats_json(values: &[f64]) -> Json {
    let [median, mean, p5, p95] = stats(values);
    Json::obj([
        ("samples", Json::from(values.len() as u64)),
        ("median", Json::from(median)),
        ("mean", Json::from(mean)),
        ("p5", Json::from(p5)),
        ("p95", Json::from(p95)),
    ])
}

/// A table of the page: a row for each name and its samples.
fn table<'a>(md: &mut String, what: &str, rows: impl Iterator<Item = (&'a str, &'a [f64])>) {
    writeln!(md, "| {what} | samples | median | mean | p5 | p95 |").unwrap();
    writeln!(md, "|---|---:|---:|---:|---:|---:|").unwrap();
    for (name, values) in rows {
        if values.is_empty() {
            writeln!(md, "| {name} | 0 | - | - | - | - |").unwrap();
            continue;
        }
        let [median, mean, p5, p95] = stats(values);
        let n = values.len();
        writeln!(
            md,
            "| {name} | {n} | {median:.3} | {mean:.3} | {p5:.3} | {p95:.3} |"
        )
        .unwrap();
    }
    writeln!(md).unwrap();
}

/// The rows of `map` by their median, the largest first.
fn by_median(map: &BTreeMap<String, Vec<f64>>) -> Vec<(&str, &[f64])> {
    let mut rows: Vec<(&str, &[f64])> = map
        .iter()
        .map(|(name, values)| (name.as_str(), values.as_slice()))
        .collect();
    rows.sort_by(|a, b| stats(b.1)[0].total_cmp(&stats(a.1)[0]));
    rows
}

/// What `viper-lab cardtimes` shows of the programs: those of the hashes
/// `named` first, whether listed or not, then the `top` heaviest others.
pub struct Shown<'a> {
    pub named: &'a [String],
    pub top: usize,
    pub min_draws: u32,
}

/// The page of one log's reports, or of several logs'.
fn section(md: &mut String, title: &str, samples: &Samples, shown: &Shown) {
    let card = samples.metrics.get(METRICS[10]).map_or(0, Vec::len);
    writeln!(
        md,
        "## {title}\n\n{} reports kept of {} frame lines, {card} of them with the card's times.\n",
        samples.kept, samples.frame_lines
    )
    .unwrap();
    let metrics = METRICS
        .iter()
        .filter_map(|name| Some((*name, samples.metrics.get(name)?.as_slice())));
    table(md, "of a report", metrics);
    if card == 0 {
        return;
    }
    let ranked = by_median(&samples.programs);
    let is_named = |key: &str| {
        shown
            .named
            .iter()
            .any(|hash| key.starts_with(hash.as_str()))
    };
    let named = shown.named.iter().map(|hash| {
        let found = ranked
            .iter()
            .find(|(key, _)| key.starts_with(hash.as_str()));
        found.copied().unwrap_or((hash.as_str(), &[][..]))
    });
    let others = ranked
        .iter()
        .copied()
        .filter(|(key, _)| !is_named(key))
        .take(shown.top);
    writeln!(
        md,
        "The card's milliseconds a frame by program, over the reports that list it (a report lists its forty \
         heaviest kinds of work and the thirty heaviest programs of draws): the programs asked for, then the {} \
         heaviest of the {} others by median.\n",
        shown.top,
        ranked.iter().filter(|(key, _)| !is_named(key)).count(),
    )
    .unwrap();
    table(md, "program", named.chain(others));
    let zones = by_median(&samples.zones);
    let (between, own): (Vec<_>, Vec<_>) = zones
        .into_iter()
        .partition(|(name, _)| name.starts_with(BETWEEN));
    writeln!(md, "Work that is no program's, in the queues' sums: the layer's own lists and the lists' starts.\n")
        .unwrap();
    table(md, "work", own.into_iter());
    writeln!(
        md,
        "Time between a queue's lists, not in the queues' sums, as a whole and by its parts.\n"
    )
    .unwrap();
    table(md, "between lists", between.into_iter());
    if samples.withheld > 0 {
        writeln!(
            md,
            "{} entries left out: their names hold more than the layer's own do.\n",
            samples.withheld
        )
        .unwrap();
    }
}

/// The summary of the logs' text: the page and the JSON. Each log is a
/// section (`log 1`, ...), and several are summed up in one more.
fn summary(logs: &[String], shown: &Shown) -> Result<(String, Json)> {
    let each: Vec<Samples> = logs
        .iter()
        .map(|log| Samples::read(log, shown.min_draws.into()))
        .collect();
    let mut all = Samples::default();
    each.iter().for_each(|samples| all.merge(samples));
    anyhow::ensure!(
        all.frame_lines > 0,
        "no frame line (`N fps, X ms/frame (...), D draws/frame`) in the logs given"
    );
    let mut md = format!(
        "# Card times\n\nLogs: {}. A report is the lines the layer logs every five seconds; kept are those whose \
         frame line has {} draws a frame or more.\n\n",
        logs.len(),
        shown.min_draws
    );
    for (n, samples) in each.iter().enumerate() {
        section(&mut md, &format!("log {}", n + 1), samples, shown);
    }
    if each.len() > 1 {
        section(&mut md, "all logs", &all, shown);
    }
    let doc = Json::obj([
        ("kind", Json::from("cardtimes")),
        ("min_draws", Json::from(shown.min_draws)),
        ("logs", Json::Arr(each.iter().map(Samples::json).collect())),
        ("all", all.json()),
    ]);
    Ok((md, doc))
}

/// `viper-lab cardtimes`: prints the page, and with `out` writes it there
/// as `cardtimes.md` beside `cardtimes.json`.
pub fn run(logs: &[PathBuf], shown: &Shown, out: Option<&Path>) -> Result<()> {
    let read = |log: &PathBuf| {
        let bytes = std::fs::read(log).with_context(|| format!("reading {}", log.display()))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    let logs = logs.iter().map(read).collect::<Result<Vec<_>>>()?;
    let (md, doc) = summary(&logs, shown)?;
    print!("{md}");
    let Some(out) = out else { return Ok(()) };
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("cardtimes.md"), md)?;
    std::fs::write(out.join("cardtimes.json"), doc.write())?;
    println!("wrote cardtimes.md and cardtimes.json in {}", out.display());
    Ok(())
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

    /// The two lines before it, as `host.rs` formats them (`Meter::intervals_line`, `Meter::frame`).
    fn frame(fps: f64, draws: u32, present_p95: f64) -> String {
        format!(
            "2026-01-01T00:00:00.000000Z  INFO larp_gpu::host: times between presents over 150 frames: shortest \
             {:.1} ms, median {:.1}, 95th percentile {present_p95:.1}, 99th {:.1}, longest {:.1}; change from one \
             to the next: median {:.1} ms, 95th percentile {:.1}, largest {:.1}\n\
             2026-01-01T00:00:00.000000Z  INFO larp_gpu::host: {fps:.1} fps, {:.1} ms/frame ({:.1} ms preparing: \
             copies {:.1} ms {:.1} MB; {:.1} ms on the GPU; {:.1} ms copying back {:.1} MB), {draws:.0} \
             draws/frame; dropped per frame: {:.0} without a host pipeline ({} being made), {:.0} indirect executions",
            28.0,
            33.0,
            50.0,
            70.0,
            1.2,
            9.8,
            35.1,
            1e3 / fps,
            20.0,
            3.0,
            12.0,
            9.5,
            0.8,
            1.5,
            0.0,
            0,
            0.0
        )
    }

    const HEAVIEST: &str = "compute 39f0e9aeb156a61c 13.700 (1.0, 14.100); \
        draws: vertex 1111111111111111 + pixel 2222222222222222 2.500 (310.0, 0.400); \
        between lists 1.250 (9.0, 0.300); \
        between lists: a submission sent and not begun, no wait put on the queue (compute queue) 0.100 (1.0, 0.100); \
        between lists: a list the queue had and not begun, after compute 39f0e9aeb156a61c 0.700 (2.0, 0.500); \
        Gather [compute 7a071f906f98311b] (compute queue) 1.600 (2.0, 0.900); \
        compute 7a071f906f98311b 0.400 (1.0, 0.400); \
        layer: the present's copy 0.300 (1.0, 0.300); \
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

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// `Summarize-Bench.ps1 -SelfTest` checks these numbers of the same
    /// synthetic logs: the two read a log alike.
    #[test]
    fn the_bench_scripts_samples_give_the_numbers_its_self_test_checks() {
        let a1 = Samples::read(
            include_str!("../../../scripts/bench/samples/A-1/play.log"),
            2000.0,
        );
        // A menu report of 150 draws/frame (dropped), then fps 30, 32, 34.
        assert_eq!((a1.frame_lines, a1.kept), (4, 3));
        let of = |samples: &Samples, name: &str| stats(&samples.metrics[name]);
        let [median, mean, p5, p95] = of(&a1, "fps");
        assert!(close(median, 32.0) && close(mean, 32.0) && close(p5, 30.2) && close(p95, 33.8));
        assert!(close(of(&a1, "ms/frame")[0], 31.3));
        assert!(close(of(&a1, "ms preparing")[0], 21.0));
        assert!(close(of(&a1, "copies MB")[0], 12.4));
        assert!(close(of(&a1, "present p95 ms")[0], 42.0));
        assert!(close(of(&a1, "card graphics queue ms")[0], 28.0));
        assert!(close(
            stats(&a1.programs["39f0e9aeb156a61c.compute"])[0],
            4.2
        ));
        assert_eq!(a1.programs["6697dff15287e544.compute"].len(), 1);
        assert!(close(
            stats(&a1.programs["3333333333333333.pixel"])[0],
            1.05
        ));
        let stood =
            "between lists: a submission sent and not begun, behind a wait for the copy queue";
        assert!(close(stats(&a1.zones[stood])[0], 1.1));

        let a2 = Samples::read(
            include_str!("../../../scripts/bench/samples/A-2/play.log"),
            2000.0,
        );
        assert!(!a2.metrics.contains_key("card graphics queue ms") && a2.programs.is_empty());
        let mut all = Samples::default();
        all.merge(&a1);
        all.merge(&a2);
        assert!(close(of(&all, "fps")[0], 32.5));
        assert!(close(of(&all, "draws/frame")[0], 8025.0));
    }

    #[test]
    fn a_report_is_kept_by_its_draws_with_what_follows_it() {
        let report = |fps: f64, draws: u32, ms: f64| {
            let heaviest = format!("compute 39f0e9aeb156a61c {ms:.3} (1.0, 9.000)");
            format!(
                "{}\n{}\n",
                frame(fps, draws, 40.0),
                line(150, &heaviest, DRAWS)
            )
        };
        let log = format!(
            "{}{}{}",
            report(60.0, 150, 0.1),
            report(30.0, 2000, 4.0),
            report(31.0, 1999, 9.0)
        );
        let kept = Samples::read(&log, 2000.0);
        assert_eq!((kept.frame_lines, kept.kept), (3, 1));
        assert_eq!(kept.metrics["fps"], [30.0]);
        assert_eq!(kept.metrics["present p95 ms"], [40.0]);
        assert_eq!(kept.metrics["present longest ms"], [70.0]);
        assert_eq!(kept.metrics["card compute queue ms"], [1.2]);
        assert_eq!(kept.programs["39f0e9aeb156a61c.compute"], [4.0]);
        assert_eq!(
            Samples::read(&log, 100.0).programs["39f0e9aeb156a61c.compute"],
            [0.1, 4.0, 9.0]
        );
    }

    fn shown(named: &[String]) -> Shown<'_> {
        Shown {
            named,
            top: 2,
            min_draws: 2000,
        }
    }

    #[test]
    fn the_page_names_the_programs_asked_for_first_and_repeats_no_line() {
        let named = ["7a071f906f98311b".to_owned(), "6697dff15287e544".to_owned()];
        let heaviest = format!("{HEAVIEST}; C:\\Users\\someone\\larp\\thing 0.200 (1.0, 0.200)");
        let log = format!(
            "INFO larp: log at C:\\Users\\someone\\larp\\logs\\play.log\n{}\n{}\n",
            frame(30.0, 8000, 40.0),
            line(150, &heaviest, DRAWS)
        );
        let (md, doc) = summary(&[log.clone(), log], &shown(&named)).unwrap();
        assert!(
            !md.contains("someone") && !doc.write().contains("someone"),
            "{md}"
        );
        assert!(md.contains("1 entries left out"), "{md}");
        assert_eq!(doc.at("all/names_withheld").num(), Some(2.0));
        // The two asked for (one not listed), then the two heaviest of the four others.
        let rows: Vec<&str> = md.split("## all logs").nth(1).unwrap().lines().collect();
        let first = rows
            .iter()
            .position(|row| row.starts_with("| program |"))
            .unwrap();
        assert_eq!(
            rows[first + 2..first + 7],
            [
                "| 7a071f906f98311b.compute | 2 | 2.000 | 2.000 | 2.000 | 2.000 |",
                "| 6697dff15287e544 | 0 | - | - | - | - |",
                "| 39f0e9aeb156a61c.compute | 2 | 13.700 | 13.700 | 13.700 | 13.700 |",
                "| 2222222222222222.pixel | 2 | 4.125 | 4.125 | 4.125 | 4.125 |",
                "",
            ]
        );
        assert!(
            md.contains("| layer: the present's copy | 2 | 0.300 |"),
            "{md}"
        );
        assert!(md.contains("| dispatches | 2 | 0.010 |"), "{md}");
        assert!(md.contains("| between lists | 2 | 1.250 |"), "{md}");
        assert!(
            md.contains("not begun, after compute 39f0e9aeb156a61c | 2 | 0.700 |"),
            "{md}"
        );
        assert!(!md.contains("draws: vertex"), "{md}");
        let Json::Arr(logs) = doc.get("logs") else {
            panic!("no logs in {doc:?}");
        };
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].at("metrics/fps/samples").num(), Some(1.0));
        assert_eq!(doc.at("all/kept").num(), Some(2.0));
        assert_eq!(doc.at("all/metrics/fps/median").num(), Some(30.0));
        let program = doc.at("all/programs").get("7a071f906f98311b.compute");
        assert_eq!(program.get("median").num(), Some(2.0));
        assert_eq!(
            doc.at("all/zones").get("dispatches").get("samples").num(),
            Some(2.0)
        );
    }

    #[test]
    fn logs_without_a_frame_line_are_refused() {
        assert!(summary(&["nothing of the layer's".to_owned()], &shown(&[])).is_err());
    }

    #[test]
    fn the_summary_is_written_where_asked() {
        let dir = std::env::temp_dir().join(format!("viper-lab-cardtimes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("play.log");
        std::fs::write(
            &log,
            format!(
                "{}\n{}\n",
                frame(30.0, 8000, 40.0),
                line(150, HEAVIEST, DRAWS)
            ),
        )
        .unwrap();
        run(&[log], &shown(&[]), Some(&dir.join("out"))).unwrap();
        let doc =
            Json::parse(&std::fs::read_to_string(dir.join("out/cardtimes.json")).unwrap()).unwrap();
        assert_eq!(doc.get("kind").str(), Some("cardtimes"));
        assert_eq!(doc.get("min_draws").num(), Some(2000.0));
        let page = std::fs::read_to_string(dir.join("out/cardtimes.md")).unwrap();
        assert!(
            page.contains("## log 1") && !page.contains("## all logs"),
            "{page}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
