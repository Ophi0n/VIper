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
//! It reads too where the title's frame stands in the layer, which the same
//! run logs behind the card's times (`framewaits.rs`, `report`; the last
//! line of `cardzones.rs`, `report`): the title's calls by their time
//! inside the layer, the waits for a frame event that slept, the title's own
//! `Sleep` loops by call site, its draws and submissions by the millisecond
//! after its present, and how submissions stood sent and not begun. And the
//! lines `host.rs` logs every second of the copy queue, the submissions sent
//! ahead, the relay and the presents: info lines with `(LARP_CARD_TIMES)`
//! behind their subject in a build that has them so (larp-amd pull request
//! 832 and after), debug lines without it in a diagnostics build, read
//! alike. A build before that shows them only as a diagnostics build. From
//! those numbers it derives a critical path ([`critical`]): bounds, each with
//! its formula.
//!
//! NOT TESTED AGAINST A REAL `play.log`: the tests feed it lines written
//! after the format strings, and the synthetic samples of `scripts/bench`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::json::Json;

/// `host.rs`, the frame line of a report.
pub(crate) const FRAME: &str = "{} fps, {} ms/frame ({} ms preparing: copies {} ms {} MB; {} ms on the GPU; \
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
pub(crate) const BETWEEN: &str = "between lists";
const STAGES: [&str; 7] = [
    "vertex", "pixel", "compute", "mesh", "domain", "hull", "geometry",
];

/// The numbers of `text` where `pattern` has `{}`, the rest of the pattern
/// found in `text` as it is. A pattern that starts with `{}` starts at the
/// word before its first text.
pub(crate) fn scan(text: &str, pattern: &str) -> Option<Vec<f64>> {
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

    /// The most a kind of work it does not list took, in each of its two
    /// lists: the smallest it lists when the list is full (forty heaviest,
    /// thirty draws), none when it lists them all.
    fn floors(&self) -> [f64; 2] {
        let floor = |list: &[(&str, f64)], full: usize| {
            let least = list.iter().map(|e| e.1).fold(f64::INFINITY, f64::min);
            if list.len() >= full { least } else { 0.0 }
        };
        [floor(&self.heaviest, 40), floor(&self.draws, 30)]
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

/// What the lines beside the card's times are filed under ([`Samples::waits`]).
const CALLS: &str = "the title's calls, in the layer";
const EVENTS: &str = "frame events and fences";
const SLEEPS: &str = "the title's own Sleep calls, by call site";
const STOOD: &str = "submissions sent and not begun, by the waits ahead of them";
const COPY_QUEUE: &str = "the copy queue";
const AHEAD: &str = "submissions sent ahead";
const SETTLES: &str = "waiting for the card in settles, by what settled";
const RELAY: &str = "the relay";
const PRESENTS_AHEAD: &str = "presents sent ahead";
/// The order the page shows them in.
const SECTIONS: [&str; 9] = [
    CALLS,
    EVENTS,
    SLEEPS,
    STOOD,
    COPY_QUEUE,
    AHEAD,
    SETTLES,
    RELAY,
    PRESENTS_AHEAD,
];

/// `framewaits.rs`, `report`: the line of the calls, and its parts.
const IN_LAYER: &str = "the title's frame in the layer (LARP_CARD_TIMES), per frame over ";
const IN_LAYER_CALLS: &str = "(calls a frame, the longest in ms): ";
const IN_LAYER_SLEPT: &str = "; of the waits for a frame event {} a frame slept, {} ms;";
const IN_LAYER_FENCES: &str = "to the fence's value: ";
const CALL: &str = "{} ({}, {});";
const FENCE: &str = "{} a frame, {} ms on average, {} at most;";
/// `framewaits.rs`, `sleeps`.
const SLEEP_LINE: &str = "the title's own Sleep calls (LARP_CARD_TIMES), per frame over ";
const SLEEP_LIST: &str = "threads added up): ";
const SLEEP: &str = "{} calls, {} ms asleep, {} ms between the calls of a loop;";
/// `framewaits.rs`, `report`: the line of the frame by the millisecond.
const BY_MS: &str = "the title's frame by the millisecond after its present (LARP_CARD_TIMES)";
const BY_MS_DRAWS: &str = "draws and dispatches recorded: ";
const BY_MS_EXECUTES: &str = "; ExecuteCommandLists begun: ";
/// `cardzones.rs`, `report`: the last line, and the two halves of an entry
/// (an entry holds a `; ` of its own).
const STOOD_LINE: &str =
    "the time submissions stood sent and not begun (LARP_CARD_TIMES), per frame over ";
const STOOD_LIST: &str = "ahead of them: ";
const STOOD_ENTRY: &str =
    "{} ms in {} stretches, of them {} ms in {} before a submission sent under";
const STOOD_LEAD: &str = "{} were sent before that, by {} ms on average and {} at most;";

/// The lines `host.rs` logs every second: the subject, where its numbers are
/// filed, the line behind the subject and its colon, and the numbers' names.
const SECONDS: [(&str, &str, &str, &[&str]); 5] = [
    (
        "the copy queue per frame",
        COPY_QUEUE,
        "copies sent (MB) of the fed graphics heap {} ({}), of buffer objects {} ({}), of taken buffers {} ({}), \
         of pieces {} ({}); {} lists, {} fence signals; host submissions put behind it {}, of them {} it had not \
         reached;",
        &[
            "copies of the fed graphics heap a frame",
            "MB of the fed graphics heap a frame",
            "copies of buffer objects a frame",
            "MB of buffer objects a frame",
            "copies of taken buffers a frame",
            "MB of taken buffers a frame",
            "copies of pieces a frame",
            "MB of pieces a frame",
            "lists a frame",
            "fence signals a frame",
            "host submissions put behind it a frame",
            "of them, it had not reached",
        ],
    ),
    (
        "submissions sent ahead per frame",
        AHEAD,
        "{} in {} settles, {} ms waiting for the card in them; settled for: a synchronous submission or present \
         {}, a wait for a memory value {}, title memory changed under shader writes {}, title memory read {} (by a \
         buffer copy {}, a fill of upload memory {}, another copy {}), a step of ours {}, lists in the air {}, a \
         blocking fence wait {}; {} waits for memory values met by a flight's bottom-of-pipe write, {} fence signals \
         set behind flights;",
        &[
            "submissions a frame",
            "settles a frame",
            "ms a frame waiting for the card in settles",
            "settles for a synchronous submission or present",
            "settles for a wait for a memory value",
            "settles for title memory changed under shader writes",
            "settles for title memory read",
            "of them, by a buffer copy",
            "of them, by a fill of upload memory",
            "of them, by another copy",
            "settles for a step of ours",
            "settles for lists in the air",
            "settles for a blocking fence wait",
            "waits for memory values met by a bottom-of-pipe write",
            "fence signals set behind flights",
        ],
    ),
    (
        "of the waiting for the card in settles, per frame, by what settled",
        SETTLES,
        "a synchronous submission or present {} ms, a wait for a memory value {}, title memory changed under \
         shader writes {}, title memory read {}, a step of ours {}, lists in the air {}, a blocking fence wait {};",
        &[
            "ms for a synchronous submission or present",
            "ms for a wait for a memory value",
            "ms for title memory changed under shader writes",
            "ms for title memory read",
            "ms for a step of ours",
            "ms for lists in the air",
            "ms for a blocking fence wait",
        ],
    ),
    (
        "the relay per frame",
        RELAY,
        "{} flights landed in {} landings by the thread that copies back, beside the submitting thread; that \
         thread waited {} ms for the card with nothing to land and {} ms for fetches of card copies' pieces, and \
         was {} ms landing in all",
        &[
            "flights landed a frame",
            "landings a frame",
            "ms a frame waiting for the card with nothing to land",
            "ms a frame waiting for fetches of card copies' pieces",
            "ms a frame landing",
        ],
    ),
    (
        "presents sent ahead",
        PRESENTS_AHEAD,
        "{} since the last line; earlier presents the card had not finished at each: {} on average, {} at most; \
         the swap chain's Present call {} ms on average, {} ms the longest; from that call to the present's flight \
         landing {} ms on average, {} ms the longest ({} landed)",
        &[
            "presents since the last line",
            "earlier presents the card had not finished at each, on average",
            "earlier presents the card had not finished, at most",
            "the swap chain's Present call, ms on average",
            "the swap chain's Present call, ms the longest",
            "ms from that call to the present's flight landing, on average",
            "ms from that call to the present's flight landing, the longest",
            "presents landed",
        ],
    ),
];

/// What follows `subject` and its colon in a line of [`SECONDS`], with or
/// without `(LARP_CARD_TIMES)` behind the subject.
fn said<'a>(line: &'a str, subject: &str) -> Option<&'a str> {
    let rest = &line[line.find(subject)? + subject.len()..];
    rest.strip_prefix(" (LARP_CARD_TIMES)")
        .unwrap_or(rest)
        .strip_prefix(": ")
}

/// The numbers of a line of [`SECONDS`], each with where it is filed and its name.
fn second(line: &str) -> Option<Vec<(&'static str, &'static str, f64)>> {
    let (rest, section, pattern, names) =
        SECONDS
            .iter()
            .find_map(|&(subject, section, pattern, names)| {
                Some((said(line, subject)?, section, pattern, names))
            })?;
    let numbers = scan(&format!("{rest};"), pattern)?;
    let filed = |(name, n): (&&'static str, f64)| (section, *name, n);
    Some(names.iter().zip(numbers).map(filed).collect())
}

/// An entry `NAME` and then `pattern` (which starts with a number and ends
/// with `;`): the name and the numbers.
fn named<'a>(entry: &'a str, pattern: &str) -> Option<(&'a str, Vec<f64>)> {
    let entry = entry.trim();
    let numbers = scan(&format!("{entry};"), pattern)?;
    let behind_first = entry.find(pattern.split("{}").nth(1)?)?;
    let (name, _) = entry[..behind_first].rsplit_once(' ')?;
    Some((name, numbers))
}

/// The numbers a line of `framewaits.rs` or the last of `cardzones.rs` holds,
/// each with where it is filed and its name; of the line by the millisecond,
/// the two rows of counts instead.
enum Waits {
    Named(Vec<(&'static str, String, f64)>),
    ByMs([Vec<f64>; 2]),
}

fn waits(line: &str) -> Option<Waits> {
    let mut found = Vec::new();
    let mut file = |section, name: String, n: f64| found.push((section, name, n));
    if line.contains(BY_MS) {
        let (_, rows) = line.split_once(BY_MS_DRAWS)?;
        let (draws, executes) = rows.split_once(BY_MS_EXECUTES)?;
        let row = |row: &str| {
            row.split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect()
        };
        return Some(Waits::ByMs([row(draws), row(executes)]));
    }
    if line.contains(IN_LAYER) {
        let (_, rest) = line.split_once(IN_LAYER_CALLS)?;
        let calls = rest
            .split_once("; of the waits for a frame event")
            .map_or(rest, |(calls, _)| calls);
        for (name, n) in calls.split("; ").filter_map(|call| named(call, CALL)) {
            file(CALLS, format!("{name}: ms a frame inside"), n[0]);
            file(CALLS, format!("{name}: calls a frame"), n[1]);
            file(CALLS, format!("{name}: the longest, ms"), n[2]);
        }
        if let Some(slept) = scan(line, IN_LAYER_SLEPT) {
            let name = "waits for a frame event that slept, a frame";
            file(EVENTS, name.to_owned(), slept[0]);
            let name = "ms a frame asleep in waits for a frame event";
            file(EVENTS, name.to_owned(), slept[1]);
        }
        // By how often they are signalled, not by their address.
        let fences = line
            .split_once(IN_LAYER_FENCES)
            .map_or("", |(_, fences)| fences);
        let fences = fences.split("; ").filter_map(|fence| named(fence, FENCE));
        for (rank, (_, n)) in fences.enumerate() {
            let fence = format!("fence {} by its signals", rank + 1);
            file(
                EVENTS,
                format!("{fence}: signals a frame that reached their value"),
                n[0],
            );
            file(
                EVENTS,
                format!("{fence}: ms from the title's signal to the value, on average"),
                n[1],
            );
            file(
                EVENTS,
                format!("{fence}: ms from the title's signal to the value, at most"),
                n[2],
            );
        }
        return Some(Waits::Named(found));
    }
    if line.contains(SLEEP_LINE) {
        let (_, places) = line.split_once(SLEEP_LIST)?;
        for (place, n) in places.split("; ").filter_map(|place| named(place, SLEEP)) {
            file(SLEEPS, format!("{place}: calls a frame"), n[0]);
            file(SLEEPS, format!("{place}: ms a frame asleep"), n[1]);
            file(
                SLEEPS,
                format!("{place}: ms a frame between the calls of a loop"),
                n[2],
            );
        }
        return Some(Waits::Named(found));
    }
    if line.contains(STOOD_LINE) {
        let (_, entries) = line.split_once(STOOD_LIST)?;
        let halves: Vec<&str> = entries.split("; ").collect();
        for half in halves.chunks_exact(2) {
            let lead = scan(&format!("{};", half[1].trim()), STOOD_LEAD);
            let (Some((name, n)), Some(lead)) = (named(half[0], STOOD_ENTRY), lead) else {
                continue;
            };
            file(STOOD, format!("{name}: ms a frame"), n[0]);
            file(STOOD, format!("{name}: stretches a frame"), n[1]);
            file(
                STOOD,
                format!(
                    "{name}: of them, ms before a submission sent under 1 ms before the list ahead of it ended, or after"
                ),
                n[2],
            );
            file(
                STOOD,
                format!("{name}: of them, such stretches a frame"),
                n[3],
            );
            file(
                STOOD,
                format!("{name}: submissions a frame sent before that"),
                lead[0],
            );
            file(
                STOOD,
                format!("{name}: sent before it by, ms on average"),
                lead[1],
            );
            file(
                STOOD,
                format!("{name}: sent before it by, ms at most"),
                lead[2],
            );
        }
        return Some(Waits::Named(found));
    }
    None
}

/// The numbers of a report, by `Summarize-Bench.ps1`'s names: six of the
/// frame line, four of the times between presents, the card's two queues.
pub(crate) const METRICS: [&str; 12] = [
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
pub(crate) struct Samples {
    frame_lines: u64,
    pub(crate) kept: u64,
    /// By [`METRICS`]' names.
    pub(crate) metrics: BTreeMap<&'static str, Vec<f64>>,
    /// By `<hash>.<stage>`.
    pub(crate) programs: BTreeMap<String, Vec<f64>>,
    /// By the layer's name of the work ([`CardLine::zones`]).
    pub(crate) zones: BTreeMap<String, Vec<f64>>,
    /// Entries left out for their name ([`plain`]).
    withheld: u64,
    /// By where a number is filed ([`SECTIONS`]) and its name: the lines
    /// beside the card's times.
    waits: BTreeMap<&'static str, BTreeMap<String, Vec<f64>>>,
    /// Draws recorded and submissions begun a frame by the millisecond after
    /// the present, summed over `by_ms_reports` reports.
    by_ms: [Vec<f64>; 2],
    by_ms_reports: u64,
    /// Each card line kept: its frames and the floors of its two lists
    /// ([`CardLine::floors`]).
    card_lines: Vec<(f64, [f64; 2])>,
    /// By `<hash>.<stage>`: the card lines that list it, by their place in
    /// `card_lines`, and its milliseconds a frame there.
    listed: BTreeMap<String, Vec<(usize, f64)>>,
}

/// A program's cost over every card line, not only those that list it: its
/// milliseconds a frame summed by their frames over all the lines' frames, a
/// line that does not list it counting none (`lower`) or its list's floor
/// (`upper`, what it may have taken there at most).
struct Covered<'a> {
    program: &'a str,
    listed: usize,
    lower: f64,
    upper: f64,
}

/// `row` added to `sum`, place by place.
fn add_row(sum: &mut Vec<f64>, row: &[f64]) {
    sum.resize(sum.len().max(row.len()), 0.0);
    sum.iter_mut().zip(row).for_each(|(sum, n)| *sum += n);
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
    fn wait(&mut self, section: &'static str, name: &str, value: f64) {
        if !plain(name) {
            self.withheld += 1;
            return;
        }
        let rows = self.waits.entry(section).or_default();
        rows.entry(name.to_owned()).or_default().push(value);
    }

    pub(crate) fn read(log: &str, min_draws: f64) -> Samples {
        let mut samples = Samples::default();
        let mut presents = None;
        let mut kept = false;
        // The lines of every second since the last frame line: its report's.
        let mut seconds = Vec::new();
        for line in log.lines() {
            if let Some(numbers) = second(line) {
                seconds.extend(numbers);
                continue;
            }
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
                for (section, name, value) in seconds.drain(..).filter(|_| kept) {
                    samples.wait(section, name, value);
                }
                continue;
            }
            if !kept {
                continue;
            }
            match waits(line) {
                Some(Waits::Named(numbers)) => {
                    for (section, name, value) in numbers {
                        samples.wait(section, &name, value);
                    }
                    continue;
                }
                Some(Waits::ByMs(rows)) => {
                    samples.by_ms_reports += 1;
                    for (sum, row) in samples.by_ms.iter_mut().zip(&rows) {
                        add_row(sum, row);
                    }
                    continue;
                }
                None => {}
            }
            let Some(card) = card_line(line) else {
                continue;
            };
            samples.add(&METRICS[10..], &[card.graphics_ms, card.compute_ms]);
            let at = samples.card_lines.len();
            samples.card_lines.push((card.frames, card.floors()));
            for (program, ms) in card.programs() {
                samples
                    .listed
                    .entry(program.clone())
                    .or_default()
                    .push((at, ms));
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
        let at = self.card_lines.len();
        self.card_lines.extend(&other.card_lines);
        for (name, lines) in &other.listed {
            let mine = self.listed.entry(name.clone()).or_default();
            mine.extend(lines.iter().map(|&(n, ms)| (at + n, ms)));
        }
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
        for (section, rows) in &other.waits {
            let mine = self.waits.entry(section).or_default();
            for (name, values) in rows {
                mine.entry(name.clone()).or_default().extend(values);
            }
        }
        self.by_ms_reports += other.by_ms_reports;
        for (sum, row) in self.by_ms.iter_mut().zip(&other.by_ms) {
            add_row(sum, row);
        }
    }

    /// Every program's cost over all card lines ([`Covered`]), the
    /// heaviest by `lower` first: the ranking to choose captures by, which a
    /// median over the lines that list a program does not give (it favours a
    /// program listed rarely).
    fn coverage(&self) -> Vec<Covered<'_>> {
        let frames: f64 = self.card_lines.iter().map(|l| l.0).sum::<f64>().max(1.0);
        let mut all: Vec<Covered> = (self.listed.iter())
            .map(|(program, lines)| {
                let list = usize::from(!program.ends_with(".compute"));
                let listed: f64 = lines.iter().map(|&(n, ms)| ms * self.card_lines[n].0).sum();
                let unlisted: f64 = (self.card_lines.iter().enumerate())
                    .filter(|(n, _)| !lines.iter().any(|l| l.0 == *n))
                    .map(|(_, (f, floors))| floors[list] * f)
                    .sum();
                Covered {
                    program,
                    listed: lines.len(),
                    lower: listed / frames,
                    upper: (listed + unlisted) / frames,
                }
            })
            .collect();
        all.sort_by(|a, b| b.lower.total_cmp(&a.lower));
        all
    }

    /// The counts a frame by the millisecond after the present: draws
    /// recorded, submissions begun.
    fn by_ms(&self) -> [Vec<f64>; 2] {
        let reports = self.by_ms_reports.max(1) as f64;
        self.by_ms
            .each_ref()
            .map(|row| row.iter().map(|sum| sum / reports).collect())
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
            ("coverage", {
                let reports = self.card_lines.len() as u64;
                Json::obj(self.coverage().into_iter().map(|c| {
                    let row = Json::obj([
                        ("listed", Json::from(c.listed as u64)),
                        ("reports", Json::from(reports)),
                        ("ms_per_frame", Json::from(c.lower)),
                        ("ms_per_frame_at_most", Json::from(c.upper)),
                    ]);
                    (c.program.to_owned(), row)
                }))
            }),
            ("zones", rows(&self.zones)),
            ("names_withheld", Json::from(self.withheld)),
            (
                "waits",
                Json::obj(
                    self.waits
                        .iter()
                        .map(|(section, map)| (*section, rows(map))),
                ),
            ),
            ("by_ms_after_present", {
                let row = |row: Vec<f64>| Json::Arr(row.into_iter().map(Json::from).collect());
                let [draws, executes] = self.by_ms().map(row);
                Json::obj([("draws_recorded", draws), ("submissions_begun", executes)])
            }),
            ("critical_path", {
                let ms = |ms: Option<f64>| ms.map_or(Json::Null, Json::from);
                let path = Critical::of(self);
                Json::obj(
                    path.rows()
                        .into_iter()
                        .map(|(name, value, _)| (name, ms(value))),
                )
            }),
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

/// The median of samples, if there are any.
fn median(values: Option<&Vec<f64>>) -> Option<f64> {
    values.filter(|v| !v.is_empty()).map(|v| stats(v)[0])
}

/// The frame's critical path as the medians of a section's samples give it,
/// in ms a frame: `None` where the logs have no line for a quantity.
struct Critical {
    frame: Option<f64>,
    /// The graphics queue's lists, and the time between them.
    busy: Option<f64>,
    idle: Option<f64>,
    /// The parts of `idle` that add up to it, by why the queue ran no list.
    causes: Vec<(String, f64)>,
    /// Of `idle`, inside its parts: the lists' read-backs of their timestamps.
    read_backs: Option<f64>,
    /// The title's calls inside the layer, all of them and its submissions.
    calls: Option<f64>,
    execute: Option<f64>,
    preparing: Option<f64>,
    slept: Option<f64>,
    /// The title's `Sleep(0)` loops, and its loops that ask for more.
    spin: Option<f64>,
    pool: Option<f64>,
    settles: Option<f64>,
}

impl Critical {
    fn of(samples: &Samples) -> Critical {
        let metric = |name: &str| median(samples.metrics.get(name));
        let wait = |section: &str, name: &str| median(samples.waits.get(section)?.get(name));
        // A part of the graphics queue's time between lists that is no part of another.
        fn cause(name: &str) -> Option<&str> {
            let cause = name.strip_prefix("between lists: ")?;
            let whole = [
                "lists of one submission",
                "a submission not yet sent",
                "when a submission was sent not read",
            ];
            let behind = cause.starts_with("a submission sent and not begun, ")
                && !cause.ends_with("(compute queue)");
            (whole.contains(&cause) || behind).then_some(cause)
        }
        let causes = samples
            .zones
            .iter()
            .filter_map(|(name, values)| Some((cause(name)?.to_owned(), median(Some(values))?)));
        let read_backs = samples.zones.iter().find(|(name, _)| {
            name.starts_with("between lists: the lists' read-backs")
                && !name.ends_with("(compute queue)")
        });
        // The sum of the medians of the entries of `section` whose name `of` keeps.
        let sum = |section: &str, of: &dyn Fn(&str) -> bool| {
            let rows = samples.waits.get(section)?;
            Some(
                rows.iter()
                    .filter(|(name, _)| of(name))
                    .filter_map(|(_, values)| median(Some(values)))
                    .sum::<f64>(),
            )
        };
        let asleep = |name: &str| {
            name.ends_with(": ms a frame asleep")
                || name.ends_with(": ms a frame between the calls of a loop")
        };
        Critical {
            frame: metric("ms/frame"),
            busy: metric("card graphics queue ms"),
            idle: median(samples.zones.get(BETWEEN)),
            causes: causes.collect(),
            read_backs: read_backs.and_then(|(_, values)| median(Some(values))),
            calls: sum(CALLS, &|name| name.ends_with(": ms a frame inside")),
            execute: wait(CALLS, "ExecuteCommandLists: ms a frame inside"),
            preparing: metric("ms preparing"),
            slept: wait(EVENTS, "ms a frame asleep in waits for a frame event"),
            spin: sum(SLEEPS, &|name| asleep(name) && name.contains(" Sleep(0): ")),
            pool: sum(SLEEPS, &|name| {
                asleep(name) && !name.contains(" Sleep(0): ")
            }),
            settles: wait(AHEAD, "ms a frame waiting for the card in settles"),
        }
    }

    /// What the title's frame was measured waiting for the card: its spin
    /// and the settles, one taken as none where only the other was logged.
    fn waits_for_card(&self) -> Option<f64> {
        match (self.spin, self.settles) {
            (None, None) => None,
            (spin, settles) => Some(spin.unwrap_or(0.0) + settles.unwrap_or(0.0)),
        }
    }

    /// Each quantity: its name, its ms a frame, and how it is had.
    fn rows(&self) -> Vec<(String, Option<f64>, &'static str)> {
        let both = |a: Option<f64>, b: Option<f64>| Some((a?, b?));
        let mut rows = vec![
            (
                "frame".to_owned(),
                self.frame,
                "F: `ms/frame` of the frame line",
            ),
            (
                "card busy".to_owned(),
                self.busy,
                "B: `card graphics queue ms`, every stretch of the graphics queue's lists",
            ),
            (
                "card idle".to_owned(),
                self.idle,
                "I: `between lists`, the graphics queue's time that no list's timestamps cover",
            ),
            (
                "card busy + card idle - frame".to_owned(),
                both(both(self.busy, self.idle).map(|(b, i)| b + i), self.frame)
                    .map(|(card, f)| card - f),
                "B + I - F: 0 where every list of the queue landed with its timestamps (medians of separate samples do not add up exactly)",
            ),
        ];
        for (cause, ms) in &self.causes {
            rows.push((
                format!("card idle: {cause}"),
                Some(*ms),
                "I_c: that part of `between lists`; the parts add up to I",
            ));
        }
        rows.extend([
            ("card idle, inside its parts: the lists' read-backs of their timestamps".to_owned(), self.read_backs, "the measurement's own cost, by one list in 8 measured"),
            ("the title's calls inside the layer".to_owned(), self.calls, "C: the sum of the calls' ms inside, threads added up"),
            ("of them, ExecuteCommandLists".to_owned(), self.execute, "E"),
            ("of that, preparing under the submission lock".to_owned(), self.preparing, "P: `ms preparing` of the frame line; E - P is the wait for the lock, the settles and the hand-over to the relay"),
            (
                "frame - the title's calls inside the layer".to_owned(),
                both(self.frame, self.calls).map(|(f, c)| f - c),
                "F - C: the title's threads outside those calls, where they are one thread's: its own work and waits, and the recording of draws, which is the layer's too and is not timed",
            ),
            ("asleep in waits for a frame event".to_owned(), self.slept, "the flip event before a present, the frame's token: the pacing, not the card nor the CPU"),
            ("the title's spin, Sleep(0) loops".to_owned(), self.spin, "over the call sites that asked for 0 ms, ms asleep + ms between the calls of a loop: its render thread at the frame before's fence"),
            ("the title's other Sleep loops".to_owned(), self.pool, "the same over the call sites that asked for 1 ms or more: a pool of its own ran out"),
            ("the submitting threads waiting for the card in settles".to_owned(), self.settles, "of `submissions sent ahead per frame`"),
            ("the title's frame waiting for the card".to_owned(), self.waits_for_card(), "W = spin + settles"),
        ]);
        rows
    }
}

/// The page's critical path: the quantities with their formulas, then for
/// each cause of the card's idle time the bound on the frame without it.
fn critical(md: &mut String, path: &Critical) {
    let ms = |ms: Option<f64>| ms.map_or("-".to_owned(), |ms| format!("{ms:.3}"));
    writeln!(
        md,
        "### Critical path\n\nDerived from the medians above, in ms a frame; `-` where the logs have no line for it.\n\n\
         | quantity | ms a frame | how it is had |\n|---|---:|---|"
    )
    .unwrap();
    for (name, value, how) in path.rows() {
        writeln!(md, "| {name} | {} | {how} |", ms(value)).unwrap();
    }
    let Some(frame) = path.frame.filter(|_| !path.causes.is_empty()) else {
        writeln!(md).unwrap();
        return;
    };
    let wait = path.waits_for_card();
    writeln!(
        md,
        "\nThe frame without one cause of the card's idle time. BOUNDS, not predictions: each assumes that nothing else \
         moves. `F - I_c` assumes all of that idle time lies on the frame's critical path, so the frame cannot fall \
         below it by removing that cause alone. `F - min(I_c, W)` caps the gain at W, the time the title's frame was \
         measured waiting for the card: a frame that does not wait for the card does not shorten when the card idles \
         less (W = 0: the card's idle time is slack, the CPU side or the pacing is the limit).\n\n\
         | cause removed | I_c | F - I_c | fps at most | F - min(I_c, W) | fps at most |\n|---|---:|---:|---:|---:|---:|"
    )
    .unwrap();
    let fps = |frame: f64| {
        if frame > 0.0 {
            format!("{:.1}", 1e3 / frame)
        } else {
            "-".to_owned()
        }
    };
    for (cause, idle) in &path.causes {
        let capped = wait.map(|w| frame - idle.min(w));
        writeln!(
            md,
            "| {cause} | {idle:.3} | {:.3} | {} | {} | {} |",
            frame - idle,
            fps(frame - idle),
            ms(capped),
            capped.map_or("-".to_owned(), fps),
        )
        .unwrap();
    }
    writeln!(md).unwrap();
}

/// The first millisecond (from 1) by which `share` of a row's count has come.
fn reached(row: &[f64], share: f64) -> Option<usize> {
    let all: f64 = row.iter().sum();
    let mut sum = 0.0;
    row.iter()
        .position(|n| {
            sum += n;
            all > 0.0 && sum >= all * share
        })
        .map(|at| at + 1)
}

/// The page's rows of the frame by the millisecond after the present.
fn by_ms(md: &mut String, samples: &Samples) {
    if samples.by_ms_reports == 0 {
        return;
    }
    let [draws, executes] = samples.by_ms();
    let at = |at: Option<usize>| at.map_or("-".to_owned(), |at| at.to_string());
    let first = executes.iter().position(|&n| n > 0.0);
    let before: f64 = draws.iter().take(first.unwrap_or(0)).sum();
    let all: f64 = draws.iter().sum();
    writeln!(
        md,
        "### The title's frame by the millisecond after its present\n\nOver {} reports, a frame: {:.0} draws and \
         dispatches recorded, {:.1} ExecuteCommandLists begun. The first submission begins in millisecond {}; \
         {:.1}% of the draws are recorded before it. Half of the draws are recorded by millisecond {}, 90% by {}; \
         half of the submissions are begun by millisecond {}, 90% by {}. The last millisecond listed holds all that \
         came later (the layer counts 48).\n\n| millisecond | draws recorded | submissions begun |\n|---:|---:|---:|",
        samples.by_ms_reports,
        all,
        executes.iter().sum::<f64>(),
        at(first.map(|at| at + 1)),
        if all > 0.0 { 100.0 * before / all } else { 0.0 },
        at(reached(&draws, 0.5)),
        at(reached(&draws, 0.9)),
        at(reached(&executes, 0.5)),
        at(reached(&executes, 0.9)),
    )
    .unwrap();
    for at in 0..draws.len().max(executes.len()) {
        let of = |row: &[f64]| row.get(at).copied().unwrap_or(0.0);
        writeln!(
            md,
            "| {} | {:.1} | {:.2} |",
            at + 1,
            of(&draws),
            of(&executes)
        )
        .unwrap();
    }
    writeln!(md).unwrap();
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
    covered(md, samples, shown);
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
    for name in SECTIONS {
        let Some(rows) = samples.waits.get(name) else {
            continue;
        };
        writeln!(md, "Where the frame stands in the layer: {name}.\n").unwrap();
        let rows = rows
            .iter()
            .map(|(name, values)| (name.as_str(), values.as_slice()));
        table(md, name, rows);
    }
    by_ms(md, samples);
    critical(md, &Critical::of(samples));
}

/// The programs by their cost over every report ([`Samples::coverage`]), with
/// the reports that list them: the programs asked for, then the heaviest.
fn covered(md: &mut String, samples: &Samples, shown: &Shown) {
    let all = samples.coverage();
    let reports = samples.card_lines.len();
    let is_named = |c: &&Covered| {
        shown
            .named
            .iter()
            .any(|h| c.program.starts_with(h.as_str()))
    };
    let named = all.iter().filter(is_named);
    let others = all.iter().filter(|c| !is_named(c)).take(shown.top);
    writeln!(
        md,
        "The same programs by their cost over every report, the ranking to choose captures by: their \
         milliseconds a frame summed over all {reports} reports' frames, a report that does not list a program \
         counting none, and at most its list's least entry (a program below a full list's forty, or thirty for \
         draws, took less than that there).\n"
    )
    .unwrap();
    writeln!(
        md,
        "| program over all reports | listed in | ms a frame | at most |"
    )
    .unwrap();
    writeln!(md, "|---|---:|---:|---:|").unwrap();
    for c in named.chain(others) {
        writeln!(
            md,
            "| {} | {} of {reports} | {:.3} | {:.3} |",
            c.program, c.listed, c.lower, c.upper
        )
        .unwrap();
    }
    writeln!(md).unwrap();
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

    #[test]
    fn a_program_listed_rarely_ranks_by_its_cost_over_every_report() {
        let full: Vec<String> = (0..40)
            .map(|n| format!("layer: work {n} 0.100 (1.0, 0.100)"))
            .collect();
        let full = full.join("; ");
        let report =
            |heaviest: &str| format!("{}\n{}\n", frame(30.0, 8000, 40.0), line(150, heaviest, ""));
        let common = format!("compute bbbbbbbbbbbbbbbb 2.000 (1.0, 2.000); {full}");
        let rare = format!("compute aaaaaaaaaaaaaaaa 4.000 (1.0, 4.000); {common}");
        let log = [rare.as_str(), &common, &common, &common]
            .map(report)
            .concat();
        let samples = Samples::read(&log, 2000.0);
        assert_eq!(
            by_median(&samples.programs)[0].0,
            "aaaaaaaaaaaaaaaa.compute",
            "the median over the reports that list it favours the rare one"
        );
        let ranked = samples.coverage();
        let row = |c: &Covered| (c.program.to_owned(), c.listed, c.lower, c.upper);
        assert_eq!(
            row(&ranked[0]),
            ("bbbbbbbbbbbbbbbb.compute".into(), 4, 2.0, 2.0)
        );
        let rare = row(&ranked[1]);
        assert_eq!(
            (rare.0.as_str(), rare.1, rare.2),
            ("aaaaaaaaaaaaaaaa.compute", 1, 1.0)
        );
        assert!(
            (rare.3 - 1.075).abs() < 1e-9,
            "three reports at most 0.1 each: {}",
            rare.3
        );
        let (md, doc) = summary(&[log], &shown(&[])).unwrap();
        assert!(
            md.contains("| bbbbbbbbbbbbbbbb.compute | 4 of 4 | 2.000 | 2.000 |"),
            "{md}"
        );
        assert!(
            md.contains("| aaaaaaaaaaaaaaaa.compute | 1 of 4 | 1.000 | 1.075 |"),
            "{md}"
        );
        let covered = doc.at("all/coverage").get("aaaaaaaaaaaaaaaa.compute");
        assert_eq!(covered.get("listed").num(), Some(1.0));
        assert_eq!(covered.get("ms_per_frame").num(), Some(1.0));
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

    /// SYNTHETIC: the lines behind the card's times, written after the
    /// format strings of `framewaits.rs` (`sleeps`, `report`) and of the last
    /// line of `cardzones.rs` (`report`), in the order a report logs them.
    /// No number here was measured.
    const WAITS: &str = "\
INFO larp_gpu::framewaits: the title's own Sleep calls (LARP_CARD_TIMES), per frame over 150 frames, by the place in the title's image that called (the return address; the heaviest of 2 places, 7.25 ms in all of them, threads added up): +0x1a2b3c Sleep(0) 120.0 calls, 0.500 ms asleep, 5.500 ms between the calls of a loop; +0x4d5e6f Sleep(1) 1.0 calls, 1.250 ms asleep, 0.000 ms between the calls of a loop
INFO larp_gpu::framewaits: the title's frame by the millisecond after its present (LARP_CARD_TIMES), per frame over 150 frames, from the first millisecond on (the 48th has all that came later): draws and dispatches recorded: 0 100 300 400 200; ExecuteCommandLists begun: 0.0 0.0 1.0 0.0 3.0
INFO larp_gpu::framewaits: the title's frame in the layer (LARP_CARD_TIMES), per frame over 150 frames: its calls as ms inside (calls a frame, the longest in ms): ExecuteCommandLists 6.20 (14.0, 3.10); a queue's Signal 0.05 (2.0, 0.02); the present 0.40 (1.0, 0.90); blocking waits for a frame event 1.50 (1.0, 4.00); of the waits for a frame event 1.0 a frame slept, 1.50 ms; from the title's signal of a fence to the fence's value: 0x7ff6a0001000 1.0 a frame, 12.50 ms on average, 30.00 at most; 0x7ff6a0002000 0.5 a frame, 3.00 ms on average, 4.00 at most
INFO larp_gpu::cardzones: the time submissions stood sent and not begun (LARP_CARD_TIMES), per frame over 150 frames, by the waits put on their queue ahead of them: behind a wait for the copy queue 4.400 ms in 9.0 stretches, of them 1.100 ms in 2.0 before a submission sent under 1 ms before the list ahead of it ended or after; 7.0 were sent before that, by 2.50 ms on average and 6.00 at most; no wait put on the queue (compute queue) 0.100 ms in 1.0 stretches, of them 0.000 ms in 0.0 before a submission sent under 1 ms before the list ahead of it ended or after; 1.0 were sent before that, by 0.50 ms on average and 0.50 at most";

    /// SYNTHETIC: the lines of every second, after the format strings of
    /// `host.rs` (`copy_line`, `late_line`, `presents_ahead_line`), with
    /// `tag` behind their subjects.
    fn seconds(tag: &str, copies_behind: f64, settled_ms: f64) -> String {
        format!(
            "INFO larp_gpu::host: submissions sent ahead per frame{tag}: 14.0 in 0.5 settles, {settled_ms:.1} ms waiting for the \
             card in them; settled for: a synchronous submission or present 0.0, a wait for a memory value 0.1, title \
             memory changed under shader writes 0.0, title memory read 0.2 (by a buffer copy 0.1, a fill of upload \
             memory 0.1, another copy 0.0), a step of ours 0.0, lists in the air 0.2, a blocking fence wait 0.0; 1.0 \
             waits for memory values met by a flight's bottom-of-pipe write, 2.0 fence signals set behind flights\n\
             INFO larp_gpu::host: of the waiting for the card in settles, per frame, by what settled{tag}: a \
             synchronous submission or present 0.0 ms, a wait for a memory value 0.2, title memory changed under \
             shader writes 0.0, title memory read 0.3, a step of ours 0.0, lists in the air 0.5, a blocking fence \
             wait 0.0\n\
             INFO larp_gpu::host: the relay per frame{tag}: 14.0 flights landed in 9.0 landings by the thread that \
             copies back, beside the submitting thread; that thread waited 20.0 ms for the card with nothing to land \
             and 0.3 ms for fetches of card copies' pieces, and was 2.5 ms landing in all (the frame line's \"copying \
             back\" is its time; \"settles\" above are waits of other threads for it)\n\
             INFO larp_gpu::host: the copy queue per frame{tag}: copies sent (MB) of the fed graphics heap 0.0 (0.00), \
             of buffer objects 3.0 (0.10), of taken buffers 2.0 (0.05), of pieces 1.0 (0.15); 9.0 lists, 9.0 fence \
             signals; host submissions put behind it {copies_behind:.1}, of them 6.0 it had not reached\n\
             INFO larp_gpu::host: presents sent ahead{tag}: 25 since the last line; earlier presents the card had not \
             finished at each: 0.40 on average, 1 at most; the swap chain's Present call 0.30 ms on average, 0.9 ms \
             the longest; from that call to the present's flight landing 22.0 ms on average, 41.0 ms the longest (25 \
             landed)\n"
        )
    }

    /// SYNTHETIC: a report of 40 ms a frame whose card's times hold the
    /// time between lists by its parts (they add up to 14 ms).
    fn report_with_waits(tag: &str) -> String {
        let between = "between lists 14.000 (9.0, 0.300); \
            between lists: a submission not yet sent 8.000 (3.0, 1.000); \
            between lists: a submission sent and not begun 5.000 (9.0, 1.000); \
            between lists: a submission sent and not begun, behind a wait for the copy queue 4.000 (8.0, 1.000); \
            between lists: a submission sent and not begun, no wait put on the queue 1.000 (1.0, 1.000); \
            between lists: a submission sent and not begun, no wait put on the queue (compute queue) 0.200 (1.0, 0.200); \
            between lists: lists of one submission 1.000 (5.0, 0.300); \
            between lists: the lists' read-backs of their timestamps, by one in 8 measured 0.400 (8.0, 0.100); \
            between lists: a list the queue had and not begun, after layer: uploads into texture objects 2.900 (4.0, 1.000)";
        format!(
            "{}{}{}\n{}\n{WAITS}\n",
            seconds(tag, 9.0, 0.5),
            seconds(tag, 11.0, 1.5),
            frame(25.0, 8000, 40.0),
            line(150, between, DRAWS)
        )
    }

    fn waits_of<'a>(samples: &'a Samples, section: &str, name: &str) -> &'a [f64] {
        &samples.waits[section][name]
    }

    #[test]
    fn the_lines_beside_the_cards_times_are_read_by_their_format() {
        let samples = Samples::read(&report_with_waits(" (LARP_CARD_TIMES)"), 2000.0);
        assert_eq!(samples.kept, 1);
        let of = |section, name| waits_of(&samples, section, name);
        assert_eq!(of(CALLS, "ExecuteCommandLists: ms a frame inside"), [6.2]);
        assert_eq!(of(CALLS, "ExecuteCommandLists: calls a frame"), [14.0]);
        assert_eq!(of(CALLS, "a queue's Signal: the longest, ms"), [0.02]);
        assert_eq!(
            of(CALLS, "blocking waits for a frame event: ms a frame inside"),
            [1.5]
        );
        assert_eq!(
            of(EVENTS, "waits for a frame event that slept, a frame"),
            [1.0]
        );
        assert_eq!(
            of(EVENTS, "ms a frame asleep in waits for a frame event"),
            [1.5]
        );
        assert_eq!(
            of(
                EVENTS,
                "fence 1 by its signals: ms from the title's signal to the value, on average"
            ),
            [12.5]
        );
        assert_eq!(
            of(
                EVENTS,
                "fence 2 by its signals: signals a frame that reached their value"
            ),
            [0.5]
        );
        assert_eq!(of(SLEEPS, "+0x1a2b3c Sleep(0): calls a frame"), [120.0]);
        assert_eq!(
            of(
                SLEEPS,
                "+0x1a2b3c Sleep(0): ms a frame between the calls of a loop"
            ),
            [5.5]
        );
        assert_eq!(of(SLEEPS, "+0x4d5e6f Sleep(1): ms a frame asleep"), [1.25]);
        assert_eq!(
            of(STOOD, "behind a wait for the copy queue: ms a frame"),
            [4.4]
        );
        assert_eq!(
            of(STOOD, "behind a wait for the copy queue: stretches a frame"),
            [9.0]
        );
        assert_eq!(
            of(
                STOOD,
                "behind a wait for the copy queue: submissions a frame sent before that"
            ),
            [7.0]
        );
        assert_eq!(
            of(
                STOOD,
                "behind a wait for the copy queue: sent before it by, ms on average"
            ),
            [2.5]
        );
        assert_eq!(
            of(
                STOOD,
                "no wait put on the queue (compute queue): ms a frame"
            ),
            [0.1]
        );
        // The lines of every second before the frame line are its report's.
        assert_eq!(
            of(COPY_QUEUE, "host submissions put behind it a frame"),
            [9.0, 11.0]
        );
        assert_eq!(of(COPY_QUEUE, "MB of pieces a frame"), [0.15, 0.15]);
        assert_eq!(of(COPY_QUEUE, "of them, it had not reached"), [6.0, 6.0]);
        assert_eq!(
            of(AHEAD, "ms a frame waiting for the card in settles"),
            [0.5, 1.5]
        );
        assert_eq!(of(AHEAD, "settles for lists in the air"), [0.2, 0.2]);
        assert_eq!(of(AHEAD, "fence signals set behind flights"), [2.0, 2.0]);
        assert_eq!(of(SETTLES, "ms for lists in the air"), [0.5, 0.5]);
        assert_eq!(of(SETTLES, "ms for a blocking fence wait"), [0.0, 0.0]);
        assert_eq!(
            of(
                RELAY,
                "ms a frame waiting for the card with nothing to land"
            ),
            [20.0, 20.0]
        );
        assert_eq!(of(RELAY, "ms a frame landing"), [2.5, 2.5]);
        assert_eq!(
            of(
                PRESENTS_AHEAD,
                "ms from that call to the present's flight landing, on average"
            ),
            [22.0, 22.0]
        );
        assert_eq!(of(PRESENTS_AHEAD, "presents landed"), [25.0, 25.0]);
        assert_eq!(
            samples.by_ms(),
            [
                vec![0.0, 100.0, 300.0, 400.0, 200.0],
                vec![0.0, 0.0, 1.0, 0.0, 3.0]
            ]
        );
        assert_eq!(samples.withheld, 0);
    }

    #[test]
    fn the_lines_of_every_second_are_read_as_debug_lines_too_and_dropped_with_a_report_not_kept() {
        let tagged = Samples::read(&report_with_waits(" (LARP_CARD_TIMES)"), 2000.0);
        let plain = Samples::read(&report_with_waits(""), 2000.0);
        for section in [COPY_QUEUE, AHEAD, SETTLES, RELAY, PRESENTS_AHEAD] {
            assert_eq!(tagged.waits[section], plain.waits[section], "{section}");
        }
        let menu = Samples::read(&report_with_waits(""), 9000.0);
        assert!(menu.waits.is_empty() && menu.by_ms_reports == 0);
    }

    #[test]
    fn the_critical_path_is_derived_with_its_formulas() {
        let log = report_with_waits(" (LARP_CARD_TIMES)");
        let (md, doc) = summary(&[log], &shown(&[])).unwrap();
        // F 40, B 26.3, I 14: the parts 8 + 4 + 1 + 1, the compute queue's and the overlapping ones left out.
        assert!(
            md.contains("| frame | 40.000 | F: `ms/frame` of the frame line |"),
            "{md}"
        );
        assert!(md.contains("| card busy | 26.300 |"), "{md}");
        assert!(md.contains("| card idle | 14.000 |"), "{md}");
        assert!(
            md.contains("| card busy + card idle - frame | 0.300 |"),
            "{md}"
        );
        assert!(
            md.contains("| card idle: a submission not yet sent | 8.000 |"),
            "{md}"
        );
        assert!(
            !md.contains("| card idle: a submission sent and not begun |"),
            "{md}"
        );
        assert!(!md.contains("card idle: a submission sent and not begun, no wait put on the queue (compute queue)"), "{md}");
        assert!(!md.contains("card idle: a list the queue had"), "{md}");
        assert!(
            md.contains("the lists' read-backs of their timestamps | 0.400 |"),
            "{md}"
        );
        // C = 6.2 + 0.05 + 0.4 + 1.5; spin = 0.5 + 5.5; settles = median(0.5, 1.5); W = 7.
        assert!(
            md.contains("| the title's calls inside the layer | 8.150 |"),
            "{md}"
        );
        assert!(
            md.contains("| of them, ExecuteCommandLists | 6.200 |"),
            "{md}"
        );
        assert!(
            md.contains("| of that, preparing under the submission lock | 20.000 |"),
            "{md}"
        );
        assert!(
            md.contains("| frame - the title's calls inside the layer | 31.850 |"),
            "{md}"
        );
        assert!(
            md.contains("| the title's spin, Sleep(0) loops | 6.000 |"),
            "{md}"
        );
        assert!(
            md.contains("| the title's other Sleep loops | 1.250 |"),
            "{md}"
        );
        assert!(
            md.contains("| the title's frame waiting for the card | 7.000 | W = spin + settles |"),
            "{md}"
        );
        // F - I_c, and F - min(I_c, W).
        assert!(
            md.contains("| a submission not yet sent | 8.000 | 32.000 | 31.2 | 33.000 | 30.3 |"),
            "{md}"
        );
        assert!(md.contains("| a submission sent and not begun, behind a wait for the copy queue | 4.000 | 36.000 | 27.8 | 36.000 | 27.8 |"), "{md}");
        assert!(md.contains("BOUNDS, not predictions"), "{md}");
        // The frame by the millisecond: the first submission in the third, 100 of 1000 draws before it.
        assert!(md.contains("The first submission begins in millisecond 3; 10.0% of the draws are recorded before it."), "{md}");
        assert!(md.contains("Half of the draws are recorded by millisecond 4, 90% by 5; half of the submissions are begun by millisecond 5, 90% by 5."), "{md}");
        assert!(md.contains("| 4 | 400.0 | 0.00 |"), "{md}");
        assert!(
            md.contains("| +0x1a2b3c Sleep(0): calls a frame | 1 | 120.000 |"),
            "{md}"
        );
        assert!(!md.contains("0x7ff6a0001000"), "{md}");
        let path = doc.at("all/critical_path");
        assert_eq!(path.get("frame").num(), Some(40.0));
        assert_eq!(
            path.get("card idle: lists of one submission").num(),
            Some(1.0)
        );
        assert_eq!(
            path.get("the title's frame waiting for the card").num(),
            Some(7.0)
        );
        assert_eq!(
            doc.at("all/by_ms_after_present/draws_recorded"),
            &Json::Arr([0.0, 100.0, 300.0, 400.0, 200.0].map(Json::from).to_vec())
        );
        let stood = doc
            .at("all/waits")
            .get(STOOD)
            .get("behind a wait for the copy queue: ms a frame");
        assert_eq!(stood.get("median").num(), Some(4.4));
    }

    #[test]
    fn a_log_without_those_lines_has_no_bound() {
        let log = format!(
            "{}\n{}\n",
            frame(30.0, 8000, 40.0),
            line(150, HEAVIEST, DRAWS)
        );
        let (md, doc) = summary(&[log], &shown(&[])).unwrap();
        assert!(
            md.contains("| the title's frame waiting for the card | - |"),
            "{md}"
        );
        assert!(!md.contains("The title's frame by the millisecond"), "{md}");
        // (Its card line names the compute queue's time between lists only: no cause, no bound.)
        assert!(!md.contains("| cause removed |"), "{md}");
        assert_eq!(
            doc.at("all/critical_path")
                .get("the title's spin, Sleep(0) loops"),
            &Json::Null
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
