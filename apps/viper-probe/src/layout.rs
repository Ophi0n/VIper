//! The wave-layout probe (`crates/larp-shader/vir/probes/wave_layout.hlsl`): its
//! variants, the predicate its header states, and the verdict. Nothing here touches a
//! GPU: a read-back is a slice of dwords.

pub const SOURCE: &str = include_str!("../../../crates/larp-shader/vir/probes/wave_layout.hlsl");

/// A second pipeline that keeps the device busy while a variant runs "under load": each
/// thread of a large dispatch goes `rounds` times round a loop.
pub const LOAD: &str = "\
RWByteAddressBuffer results : register(u0);
cbuffer Load : register(b0) { uint rounds; };

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint x = id.x;
    for (uint i = 0; i < rounds; i++)
        x = x * 1664525u + 1013904223u;
    results.Store(4 * (id.x & 1023), x);
}
";

/// The dwords a thread stores.
pub const RECORD: usize = 12;
/// The thread groups of one dispatch, in x and y.
pub const GROUPS: [u32; 2] = [5, 3];
/// The dispatches of one variant.
pub const REPEATS: usize = 8;
/// The wave sizes of the console.
pub const WAVES: [u32; 2] = [32, 64];

/// Thread-group shapes: one row of a wave or two, the squares console programs use, a
/// group narrower than a wave, and a group that ends in a short wave.
const SHAPES: [[u32; 2]; 5] = [[64, 1], [8, 8], [16, 16], [8, 4], [96, 1]];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    pub wave: u32,
    pub threads: [u32; 2],
    /// Asked again inside a branch only odd threads take, and after it.
    pub diverge: bool,
    /// Run while another pipeline keeps the device busy.
    pub load: bool,
}

/// Every variant the header describes, for `waves`.
pub fn variants(waves: &[u32]) -> Vec<Variant> {
    let mut all = Vec::new();
    for &wave in waves {
        for threads in SHAPES {
            for (diverge, load) in [(false, false), (false, true), (true, false), (true, true)] {
                all.push(Variant {
                    wave,
                    threads,
                    diverge,
                    load,
                });
            }
        }
    }
    all
}

impl Variant {
    /// The threads of a group.
    pub fn group(&self) -> u32 {
        self.threads[0] * self.threads[1]
    }

    /// The definitions of its build, as the header names them.
    pub fn defines(&self) -> Vec<(String, String)> {
        let mut all = vec![
            ("WAVE", self.wave),
            ("THREADS_X", self.threads[0]),
            ("THREADS_Y", self.threads[1]),
        ];
        if self.diverge {
            all.push(("DIVERGE", 1));
        }
        all.into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_string()))
            .collect()
    }

    /// The name of its build's files.
    pub fn build(&self) -> String {
        format!(
            "wave_layout-w{}-{}x{}{}",
            self.wave,
            self.threads[0],
            self.threads[1],
            if self.diverge { "-diverge" } else { "" }
        )
    }

    pub fn label(&self) -> String {
        format!(
            "waves of {}, groups of {}x{} threads{}, {}",
            self.wave,
            self.threads[0],
            self.threads[1],
            if self.diverge {
                ", with the branch"
            } else {
                ""
            },
            if self.load { "under load" } else { "idle" },
        )
    }

    /// The dwords one dispatch stores.
    pub fn dwords(&self) -> usize {
        RECORD * (self.group() * GROUPS[0] * GROUPS[1]) as usize
    }

    /// Where the record at `flat` of a read-back comes from, and its thread's index in
    /// its group.
    fn place(&self, flat: usize) -> (String, u32) {
        let (group, index) = (flat as u32 / self.group(), flat as u32 % self.group());
        (
            format!(
                "group ({}, {}), thread {index}",
                group % GROUPS[0],
                group / GROUPS[0]
            ),
            index,
        )
    }
}

/// What any run of the probe must leave, whatever the host's waves: every thread's
/// record where the shader puts it, a lane index below the lane count, between one and
/// that many lanes running together, a first lane that is a thread of the group.
pub fn well_formed(v: &Variant, dwords: &[u32]) -> Result<(), String> {
    if dwords.len() != v.dwords() {
        return Err(format!(
            "{} dwords were read back, the dispatch stores {}",
            dwords.len(),
            v.dwords()
        ));
    }
    for (flat, r) in dwords.chunks_exact(RECORD).enumerate() {
        let (at, index) = v.place(flat);
        let [stored, lane, lanes, first, count] = [r[0], r[1], r[2], r[3], r[4]];
        if lanes == 0 {
            return Err(format!("{at}: nothing was stored"));
        }
        if stored != index {
            return Err(format!("{at}: the record is thread {stored}'s"));
        }
        if lane >= lanes {
            return Err(format!("{at}: lane {lane} of a wave of {lanes}"));
        }
        if count == 0 || count > lanes {
            return Err(format!("{at}: {count} lanes run in a wave of {lanes}"));
        }
        if first >= v.group() {
            return Err(format!(
                "{at}: the wave's first lane is thread {first} of a group of {}",
                v.group()
            ));
        }
    }
    Ok(())
}

/// The header's predicate, "the host wave is the console wave", on a well-formed
/// read-back: `Err` is the first counterexample.
pub fn console_waves(v: &Variant, dwords: &[u32]) -> Result<(), String> {
    for (flat, r) in dwords.chunks_exact(RECORD).enumerate() {
        let (at, index) = v.place(flat);
        let lane = index % v.wave;
        let first = index - lane;
        let count = v.wave.min(v.group() - first);
        let mut checks = vec![
            ("the lane count", r[2], v.wave),
            ("the lane index", r[1], lane),
            ("the wave's first thread", r[3], first),
            ("the lanes running together", r[4], count),
            ("the spread of the wave's threads", r[5], count - 1),
        ];
        if v.diverge && index & 1 == 1 {
            // (inside the branch: the odd threads of the wave, the first of them its second thread)
            checks.extend([
                ("the lane index inside the branch", r[6], lane),
                ("the lanes running inside the branch", r[7], count / 2),
                ("the first thread inside the branch", r[8], first + 1),
            ]);
        }
        if v.diverge {
            checks.extend([
                ("the lane index after the branch", r[9], lane),
                ("the wave's first thread after the branch", r[10], first),
                ("the lanes running after the branch", r[11], count),
            ]);
        }
        if let Some((what, got, want)) = checks.into_iter().find(|c| c.1 != c.2) {
            return Err(format!("{at}: {what} is {got}, a console wave has {want}"));
        }
    }
    Ok(())
}

/// What a variant showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Every thread of every dispatch was where a console wave has it.
    Coincide,
    /// The first counterexample.
    Differs(String),
    /// A read-back no run of the probe leaves: the runner or the host is at fault.
    Malformed(String),
    NotRun(String),
}

pub fn outcome(v: &Variant, dispatches: &[Vec<u32>]) -> Outcome {
    for (n, dwords) in dispatches.iter().enumerate() {
        if let Err(why) = well_formed(v, dwords) {
            return Outcome::Malformed(format!("dispatch {n}, {why}"));
        }
        if let Err(why) = console_waves(v, dwords) {
            return Outcome::Differs(format!("dispatch {n}, {why}"));
        }
    }
    Outcome::Coincide
}

impl Outcome {
    pub fn line(&self) -> String {
        match self {
            Outcome::Coincide => "host waves are console waves".to_owned(),
            Outcome::Differs(why) => format!("NOT console waves: {why}"),
            Outcome::Malformed(why) => format!("malformed read-back: {why}"),
            Outcome::NotRun(why) => format!("not run: {why}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Yes,
    No,
    Inconclusive,
}

/// The answer to "do host waves coincide with console waves", and why: yes only where
/// every variant ran on a hardware adapter and coincided, no on one counterexample.
pub fn verdict(software: bool, outcomes: &[(Variant, Outcome)]) -> (Verdict, String) {
    if software {
        return (
            Verdict::Inconclusive,
            "a software adapter's waves are not the card's".to_owned(),
        );
    }
    if let Some((v, Outcome::Differs(why))) =
        outcomes.iter().find(|o| matches!(o.1, Outcome::Differs(_)))
    {
        return (Verdict::No, format!("{}: {why}", v.label()));
    }
    let silent: Vec<&(Variant, Outcome)> = outcomes
        .iter()
        .filter(|o| o.1 != Outcome::Coincide)
        .collect();
    if let Some((v, outcome)) = silent.first() {
        return (
            Verdict::Inconclusive,
            format!(
                "no counterexample, but {} of {} variants gave no answer; the first: {}: {}",
                silent.len(),
                outcomes.len(),
                v.label(),
                outcome.line()
            ),
        );
    }
    if outcomes.is_empty() {
        return (Verdict::Inconclusive, "no variant ran".to_owned());
    }
    (
        Verdict::Yes,
        format!(
            "every thread of {REPEATS} dispatches of {} groups was where a console wave has it, in each of {} variants",
            GROUPS[0] * GROUPS[1],
            outcomes.len()
        ),
    )
}

impl Verdict {
    pub fn word(self) -> &'static str {
        match self {
            Verdict::Yes => "yes",
            Verdict::No => "no",
            Verdict::Inconclusive => "inconclusive",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a host whose waves are runs of `lanes` consecutive threads of a group leaves
    /// (`lanes` the size the variant requires: a console wave).
    fn read_back(v: &Variant, lanes: u32) -> Vec<u32> {
        let mut out = Vec::new();
        for _ in 0..GROUPS[0] * GROUPS[1] {
            for index in 0..v.group() {
                let lane = index % lanes;
                let first = index - lane;
                let count = lanes.min(v.group() - first);
                out.extend([index, lane, lanes, first, count, count - 1]);
                let odd = index & 1 == 1 && v.diverge;
                out.extend(if odd {
                    [lane, count / 2, first + 1]
                } else {
                    [0; 3]
                });
                out.extend(if v.diverge {
                    [lane, first, count]
                } else {
                    [0; 3]
                });
            }
        }
        out
    }

    #[test]
    fn the_variants_are_the_headers() {
        let all = variants(&WAVES);
        assert_eq!(all.len(), 40);
        let v = Variant {
            wave: 64,
            threads: [8, 8],
            diverge: true,
            load: true,
        };
        assert!(all.contains(&v));
        let defines: Vec<String> = v
            .defines()
            .iter()
            .map(|(n, x)| format!("{n}={x}"))
            .collect();
        assert_eq!(
            defines,
            ["WAVE=64", "THREADS_X=8", "THREADS_Y=8", "DIVERGE=1"]
        );
        for (name, _) in v.defines() {
            assert!(SOURCE.contains(&name), "the probe has no {name}");
        }
        assert_eq!(v.build(), "wave_layout-w64-8x8-diverge");
        assert_eq!(v.dwords(), 12 * 64 * 15);
        // The record the checks read is the one the shader stores.
        assert!(
            SOURCE.contains("48 * ((group.x + groups_x * group.y)")
                && SOURCE.contains("results.Store(at + 44, WaveActiveCountBits(true))")
        );
    }

    #[test]
    fn console_waves_are_recognised_in_every_variant() {
        for v in variants(&WAVES) {
            let dwords = read_back(&v, v.wave);
            assert_eq!(well_formed(&v, &dwords), Ok(()), "{}", v.label());
            assert_eq!(console_waves(&v, &dwords), Ok(()), "{}", v.label());
            assert_eq!(outcome(&v, &[dwords.clone(), dwords]), Outcome::Coincide);
        }
    }

    #[test]
    fn one_thread_elsewhere_is_a_counterexample() {
        let v = Variant {
            wave: 32,
            threads: [8, 8],
            diverge: true,
            load: false,
        };
        let good = read_back(&v, 32);
        // Two lanes of a wave swapped.
        let mut swapped = good.clone();
        (swapped[RECORD * 5 + 1], swapped[RECORD * 6 + 1]) = (6, 5);
        assert_eq!(
            console_waves(&v, &swapped),
            Err("group (0, 0), thread 5: the lane index is 6, a console wave has 5".to_owned())
        );
        // A wave that does not reconverge after the branch, in the last group.
        let mut split = good.clone();
        let flat = 64 * 14 + 33;
        split[RECORD * flat + 11] = 16;
        assert_eq!(console_waves(&v, &split), Err("group (4, 2), thread 33: the lanes running after the branch is 16, a console wave has 32".to_owned()));
        assert_eq!(well_formed(&v, &split), Ok(()));
        assert_eq!(outcome(&v, &[good.clone(), split]), Outcome::Differs("dispatch 1, group (4, 2), thread 33: the lanes running after the branch is 16, a console wave has 32".to_owned()));
        // A host of narrower waves than the shader requires.
        let narrow = read_back(&v, 16);
        assert!(
            console_waves(&v, &narrow)
                .is_err_and(|why| why.contains("the lane count is 16, a console wave has 32"))
        );
        // Waves of 64 where the console's are 32, and a short wave at a group's end.
        let v = Variant {
            wave: 64,
            threads: [96, 1],
            diverge: false,
            load: false,
        };
        assert_eq!(console_waves(&v, &read_back(&v, 64)), Ok(()));
        let mut short = read_back(&v, 64);
        short[RECORD * 70 + 4] = 16;
        assert!(console_waves(&v, &short).is_err_and(|why| {
            why.starts_with("group (0, 0), thread 70: the lanes running together is 16")
        }));
    }

    #[test]
    fn a_read_back_no_run_leaves_is_malformed() {
        let v = Variant {
            wave: 64,
            threads: [64, 1],
            diverge: false,
            load: false,
        };
        let good = read_back(&v, 64);
        assert!(
            well_formed(&v, &good[..good.len() - 4])
                .is_err_and(|why| why.contains("dwords were read back"))
        );
        let mut unwritten = good.clone();
        unwritten[RECORD * 70..RECORD * 71].fill(0);
        assert_eq!(
            well_formed(&v, &unwritten),
            Err("group (1, 0), thread 6: nothing was stored".to_owned())
        );
        let mut misplaced = good.clone();
        misplaced[RECORD * 3] = 4;
        assert_eq!(
            outcome(&v, &[misplaced]),
            Outcome::Malformed(
                "dispatch 0, group (0, 0), thread 3: the record is thread 4's".to_owned()
            )
        );
        let mut beyond = good;
        beyond[RECORD + 1] = 64;
        assert!(well_formed(&v, &beyond).is_err_and(|why| why.contains("lane 64 of a wave of 64")));
    }

    #[test]
    fn the_verdict_follows_the_outcomes() {
        let all = variants(&WAVES);
        let coincide: Vec<(Variant, Outcome)> =
            all.iter().map(|v| (*v, Outcome::Coincide)).collect();
        assert_eq!(verdict(false, &coincide).0, Verdict::Yes);
        assert_eq!(
            verdict(true, &coincide),
            (
                Verdict::Inconclusive,
                "a software adapter's waves are not the card's".to_owned()
            )
        );
        assert_eq!(verdict(false, &[]).0, Verdict::Inconclusive);
        let mut one_silent = coincide.clone();
        one_silent[3].1 = Outcome::NotRun("the adapter runs waves of 32 to 32 lanes".to_owned());
        let (word, why) = verdict(false, &one_silent);
        assert_eq!(word, Verdict::Inconclusive);
        assert!(
            why.contains("1 of 40 variants") && why.contains("32 to 32"),
            "{why}"
        );
        // One counterexample settles it, whatever else did not run.
        let mut one_differs = one_silent;
        one_differs[7].1 = Outcome::Differs(
            "dispatch 0, group (0, 0), thread 5: the lane index is 6, a console wave has 5"
                .to_owned(),
        );
        let (word, why) = verdict(false, &one_differs);
        assert_eq!(word, Verdict::No);
        assert!(
            why.starts_with(&all[7].label()) && why.contains("thread 5"),
            "{why}"
        );
        assert_eq!(verdict(true, &one_differs).0, Verdict::Inconclusive);
        assert_eq!(
            [
                Verdict::Yes.word(),
                Verdict::No.word(),
                Verdict::Inconclusive.word()
            ],
            ["yes", "no", "inconclusive"]
        );
    }
}
