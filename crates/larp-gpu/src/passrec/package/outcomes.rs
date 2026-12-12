//! What became of each program watched for packages, so that a campaign tells a program
//! that never ran from one that ran and was missed. Each call of a watched program is
//! counted by frame (`crate::queue::presented` at its record) and kind, with its outcome:
//! a package started, refused and why, or none wanted any more. On the writer thread, the
//! outcome of each frame is said once per watched program whenever it differs from the
//! frame before's ([`report`]), and the totals every half minute.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::super::lock;

/// How a watched program was called.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Dispatch,
    Indirect,
    Draw,
}

const KINDS: [&str; 3] = ["dispatched directly", "dispatched indirectly", "drawn"];

/// A watched program's calls in a frame, and what became of them.
#[derive(Default)]
struct Frame {
    frame: u64,
    calls: [u32; 3],
    started: u32,
    /// Its packages were all taken already.
    enough: bool,
    refused: Option<String>,
}

impl Frame {
    fn text(&self) -> String {
        let kinds: Vec<&str> = (KINDS.iter().zip(self.calls))
            .filter(|(_, n)| *n > 0)
            .map(|(k, _)| *k)
            .collect();
        let outcome = match (&self.refused, self.started, self.enough) {
            (_, 1.., _) => "a package started".to_owned(),
            (Some(why), ..) => format!("not packaged, {why}"),
            (None, 0, true) => "its packages taken already".to_owned(),
            (None, 0, false) => "not packaged".to_owned(),
        };
        format!("{}, {outcome}", kinds.join(" and "))
    }
}

/// A watched program's since the start: frames called in, calls by kind, those dropped
/// before the hook (their bind refused), plans entered, packages started (copies recorded),
/// written and lost after their start, and every reason a package was not made.
#[derive(Default)]
struct Totals {
    frames: u32,
    calls: [u32; 3],
    dropped: u32,
    planned: u32,
    started: u32,
    written: u32,
    lost: u32,
    refused: BTreeMap<String, u32>,
}

#[derive(Default)]
struct Programs {
    /// The last few frames of each program, for the reports and the calibration.
    frames: HashMap<String, Vec<Frame>>,
    totals: HashMap<String, Totals>,
    /// Packages taken and refusals said.
    taken: HashMap<String, (u32, u32)>,
}

static PROGRAMS: Mutex<Option<Programs>> = Mutex::new(None);
const FRAMES_KEPT: usize = 8;

fn with<R>(f: impl FnOnce(&mut Programs) -> R) -> R {
    f(lock(&PROGRAMS).get_or_insert_with(Programs::default))
}

/// The frame of `program`'s call being recorded now.
fn this_frame<'a>(p: &'a mut Programs, program: &str) -> &'a mut Frame {
    let frame = crate::queue::presented();
    let frames = p.frames.entry(program.to_owned()).or_default();
    if frames.last().is_none_or(|f| f.frame != frame) {
        frames.push(Frame {
            frame,
            ..Frame::default()
        });
        p.totals.entry(program.to_owned()).or_default().frames += 1;
        if frames.len() > FRAMES_KEPT {
            frames.remove(0);
        }
    }
    let last = frames.len() - 1;
    &mut frames[last]
}

/// A call of watched `program`.
pub(crate) fn called(program: &str, kind: Kind) {
    with(|p| {
        this_frame(p, program).calls[kind as usize] += 1;
        p.totals.entry(program.to_owned()).or_default().calls[kind as usize] += 1;
    });
}

/// The dispatches of `program` in `frame`, direct and indirect, or its draws.
pub(crate) fn calls_in(program: &str, frame: u64, draws: bool) -> Option<u32> {
    with(|p| {
        let f = p.frames.get(program)?.iter().find(|f| f.frame == frame)?;
        Some(if draws { f.calls[2] } else { f.calls[0] + f.calls[1] })
    })
}

/// A call of watched `program` that did not reach the hook, and why.
pub(crate) fn dropped(program: &str, kind: Kind, why: &str) {
    with(|p| {
        let frame = this_frame(p, program);
        frame.calls[kind as usize] += 1;
        frame.refused = Some(format!("dropped, {why}"));
        let totals = p.totals.entry(program.to_owned()).or_default();
        totals.calls[kind as usize] += 1;
        totals.dropped += 1;
        *totals.refused.entry(format!("dropped, {why}")).or_default() += 1;
    });
}

/// Whether a package of `program` is still wanted (`most` a program); taken, and its plan
/// counted, if so.
pub(crate) fn wanted(program: &str, most: u32) -> bool {
    with(|p| {
        let n = p.taken.entry(program.to_owned()).or_default();
        if n.0 >= most {
            this_frame(p, program).enough = true;
            return false;
        }
        n.0 += 1;
        p.totals.entry(program.to_owned()).or_default().planned += 1;
        true
    })
}

pub(crate) fn started(program: &str) {
    with(|p| {
        this_frame(p, program).started += 1;
        p.totals.entry(program.to_owned()).or_default().started += 1;
    });
}

/// A package of `program` not made: given back, said the first four times.
pub(crate) fn refused(program: &str, why: &str) {
    with(|p| {
        let n = p.taken.entry(program.to_owned()).or_default();
        n.0 = n.0.saturating_sub(1);
        n.1 += 1;
        if n.1 <= 4 {
            tracing::warn!(program, "dispatch package: not written, {why}");
        }
        this_frame(p, program).refused = Some(why.to_owned());
        let totals = p.totals.entry(program.to_owned()).or_default();
        *totals.refused.entry(why.to_owned()).or_default() += 1;
    });
}

/// A started package was discarded intentionally and releases its place in the quota.
pub(crate) fn retry(program: &str, why: &str) {
    with(|p| {
        let n = p.taken.entry(program.to_owned()).or_default();
        n.0 = n.0.saturating_sub(1);
        let totals = p.totals.entry(program.to_owned()).or_default();
        totals.lost += 1;
        let seen = totals.refused.entry(format!("lost: {why}")).or_default();
        *seen += 1;
        if *seen <= 4 {
            tracing::warn!(program, "dispatch package: not written, {why} (eligible to retry)");
        }
    });
}

/// A package of `program` started and then written, or lost (its list never ran, its
/// outputs not copied, its writing failed).
pub(crate) fn written(program: &str, done: Result<(), &str>) {
    with(|p| {
        let totals = p.totals.entry(program.to_owned()).or_default();
        match done {
            Ok(()) => totals.written += 1,
            Err(why) => {
                totals.lost += 1;
                *totals.refused.entry(format!("lost: {why}")).or_default() += 1;
            }
        }
    });
}

/// What the writer has said.
struct Said {
    /// The frames before it are said.
    frame: u64,
    /// The outcome said last, by watched prefix.
    last: HashMap<String, String>,
    summary: Option<Instant>,
}

static SAID: Mutex<Option<Said>> = Mutex::new(None);
const SUMMARY_EVERY: Duration = Duration::from_secs(30);

fn matching<'a, T>(map: &'a HashMap<String, T>, prefix: &'a str) -> impl Iterator<Item = (&'a String, &'a T)> {
    let exact = prefix.len() == 16;
    exact.then(|| map.get_key_value(prefix)).flatten().into_iter().chain(
        (!exact).then(|| map.iter().filter(move |(program, _)| program.starts_with(prefix))).into_iter().flatten(),
    )
}

/// The outcome of `frame` for the programs whose hash begins with `prefix`.
fn outcome(p: &Programs, prefix: &str, frame: u64) -> String {
    let mut found: Vec<String> = matching(&p.frames, prefix)
        .filter_map(|(program, frames)| {
            let f = frames.iter().find(|f| f.frame == frame)?;
            Some(format!("{program} {}", f.text()))
        })
        .collect();
    if found.is_empty() {
        return "neither dispatched nor drawn".to_owned();
    }
    found.sort();
    found.join("; ")
}

fn totals(p: &Programs, prefix: &str) -> String {
    let mut found: Vec<String> = matching(&p.totals, prefix)
        .map(|(program, t)| {
            let refused: Vec<String> = t.refused.iter().map(|(why, n)| format!("{n} x {why}")).collect();
            format!(
                "{program} in {} frames, {} dispatched directly, {} indirectly, {} drawn, {} of them dropped before the hook; \
                 {} plans entered, {} packages started, {} written, {} lost, {} pending; not made: {}",
                t.frames,
                t.calls[0],
                t.calls[1],
                t.calls[2],
                t.dropped,
                t.planned,
                t.started,
                t.written,
                t.lost,
                t.started.saturating_sub(t.written + t.lost),
                if refused.is_empty() { "never".to_owned() } else { refused.join(", ") }
            )
        })
        .collect();
    if found.is_empty() {
        return format!("{prefix} never dispatched nor drawn");
    }
    found.sort();
    found.join("; ")
}

/// On the writer thread: each frame recorded since the last report and still kept, said
/// for each watched `prefixes` where its outcome differs from the frame before's; the
/// totals every half minute.
pub(crate) fn report(prefixes: &[&str]) {
    let now = crate::queue::presented();
    let mut said = lock(&SAID);
    let said = said.get_or_insert_with(|| Said {
        frame: 0,
        last: HashMap::new(),
        summary: None,
    });
    let first = said.frame.max(now.saturating_sub(FRAMES_KEPT as u64 - 1));
    let programs = lock(&PROGRAMS);
    let empty = Programs::default();
    let p = programs.as_ref().unwrap_or(&empty);
    for frame in first..now {
        for &prefix in prefixes {
            let text = outcome(p, prefix, frame);
            if said.last.get(prefix) != Some(&text) {
                tracing::info!(program = prefix, frame, "dispatch package: from this frame, {text}");
                said.last.insert(prefix.to_owned(), text);
            }
        }
    }
    said.frame = said.frame.max(now);
    if said.summary.is_some_and(|at| at.elapsed() < SUMMARY_EVERY) {
        return;
    }
    said.summary = Some(Instant::now());
    let all: Vec<String> = prefixes.iter().map(|prefix| totals(p, prefix)).collect();
    tracing::info!("dispatch packages over {now} frames presented: {}", all.join(" | "));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_and_the_totals_say_every_call_and_outcome() {
        let program = "c0ffee00c0ffee00";
        called(program, Kind::Dispatch);
        assert!(wanted(program, 1));
        refused(program, "a slot made by a path not noted");
        called(program, Kind::Indirect);
        assert!(wanted(program, 1));
        started(program);
        written(program, Ok(()));
        called(program, Kind::Dispatch);
        assert!(!wanted(program, 1));
        dropped(program, Kind::Dispatch, "its bind failed");

        let frame = crate::queue::presented();
        assert_eq!(calls_in(program, frame, false), Some(4));
        assert_eq!(calls_in(program, frame, true), Some(0));
        let (seen, all) = with(|p| (outcome(p, "c0ffee00", frame), totals(p, "c0ffee00")));
        assert_eq!(seen, format!("{program} dispatched directly and dispatched indirectly, a package started"));
        assert_eq!(
            all,
            format!(
                "{program} in 1 frames, 3 dispatched directly, 1 indirectly, 0 drawn, 1 of them dropped before the hook; \
                 2 plans entered, 1 packages started, 1 written, 0 lost, 0 pending; not made: \
                 1 x a slot made by a path not noted, 1 x dropped, its bind failed"
            )
        );
    }

    #[test]
    fn a_started_empty_record_releases_the_quota_for_a_later_dispatch() {
        let program = "c0ffee01c0ffee01";
        called(program, Kind::Indirect);
        assert!(wanted(program, 1));
        started(program);
        assert!(!wanted(program, 1));

        retry(program, "an indirect record with zero groups");

        called(program, Kind::Indirect);
        assert!(wanted(program, 1));
        started(program);
        written(program, Ok(()));
        assert!(!wanted(program, 1));

        let all = with(|p| totals(p, program));
        assert!(
            all.contains("2 plans entered, 2 packages started, 1 written, 1 lost, 0 pending; not made: 1 x lost: an indirect record with zero groups"),
            "{all}"
        );
    }

    #[test]
    fn a_program_never_called_is_said_so() {
        let (seen, all) = with(|p| (outcome(p, "0badf00d", 0), totals(p, "0badf00d")));
        assert_eq!(seen, "neither dispatched nor drawn");
        assert_eq!(all, "0badf00d never dispatched nor drawn");
    }
}
