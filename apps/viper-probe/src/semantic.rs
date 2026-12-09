//! The semantic probe (`crates/larp-shader/vir/probes/semantic_probe.hlsl`): its
//! variants as the file itself lists them, the rows the table's dump gives
//! (`VIR_PROBES_DUMP`), and the comparison of what an adapter stored with what the table
//! says. Nothing here touches a GPU.

use std::collections::BTreeMap;

pub const SOURCE: &str = include_str!("../../../crates/larp-shader/vir/probes/semantic_probe.hlsl");

/// The threads of the probe's group: rows a group.
pub const GROUP: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    pub index: u32,
    /// The instruction the variant must compile to (the listing check, not made here).
    pub opcode: String,
    /// Its operands are the constant buffer's: one dispatch a row.
    pub uniform: bool,
    /// Which of a row's three dwords its code reads.
    pub reads: [bool; 3],
}

/// The variants, from the file's own lines: `#elif PROBE == n // opcode`, then the code.
pub fn probes() -> Vec<Probe> {
    let mut all: Vec<Probe> = Vec::new();
    for line in SOURCE.lines().map(str::trim) {
        let variant = line
            .strip_prefix("#if PROBE == ")
            .or_else(|| line.strip_prefix("#elif PROBE == "));
        if let Some((index, comment)) = variant.and_then(|rest| rest.split_once("//")) {
            let opcode = comment
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned();
            all.push(Probe {
                index: index.trim().parse().expect("a probe's number"),
                opcode,
                uniform: false,
                reads: [false; 3],
            });
            continue;
        }
        let Some(probe) = all.last_mut().filter(|_| !line.starts_with("//")) else {
            continue;
        };
        for token in line.split(|c: char| !c.is_alphanumeric() && c != '_') {
            let read = match token {
                "a" | "fa" | "ka" => 0,
                "b" | "fb" | "kb" => 1,
                "c" | "fc" | "kc" => 2,
                _ => continue,
            };
            probe.reads[read] = true;
            probe.uniform |= token.starts_with('k');
        }
    }
    all
}

/// One row of the table's dump: a variant, a thread's three dwords, what the table says
/// the variant stores for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub probe: u32,
    pub operands: [u32; 3],
    pub expected: u32,
}

/// What `VIR_PROBES_DUMP=1 cargo test -p larp-shader the_probes_cover_the_table -- --nocapture`
/// prints, among the test harness's own lines: `probe n a b c expected` rows, and an
/// `unreachable <entry> <why>` line for each table entry no variant reaches.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dump {
    pub rows: Vec<Row>,
    pub unreachable: Vec<(String, String)>,
}

pub fn dump(text: &str) -> Dump {
    let mut out = Dump::default();
    for line in text.lines() {
        // (the harness may put a test's name before the first line a test prints)
        if let Some(at) = line.find("unreachable ") {
            let (entry, why) = line[at + 12..]
                .split_once(' ')
                .unwrap_or((&line[at + 12..], ""));
            out.unreachable.push((entry.to_owned(), why.to_owned()));
        } else if let Some(at) = line.find("probe ") {
            let mut words = line[at + 6..].split_whitespace();
            let index = words.next().and_then(|w| w.parse().ok());
            let values: Vec<u32> = words.map_while(|w| crate::text::dword(w).ok()).collect();
            if let (Some(probe), [a, b, c, expected]) = (index, &values[..]) {
                out.rows.push(Row {
                    probe,
                    operands: [*a, *b, *c],
                    expected: *expected,
                });
            }
        }
    }
    out
}

/// The dwords of `t0` for `rows`, twelve bytes a thread, and the thread groups that run
/// them: whole groups, the last one filled with zero rows.
pub fn packed(rows: &[Row]) -> (Vec<u32>, u32) {
    let groups = rows.len().div_ceil(GROUP).max(1);
    let mut input: Vec<u32> = rows.iter().flat_map(|row| row.operands).collect();
    input.resize(3 * GROUP * groups, 0);
    (input, groups as u32)
}

fn is_nan(bits: u32) -> bool {
    bits & 0x7FFF_FFFF > 0x7F80_0000
}

/// Whether what `row` stores depends on how the host treats NaNs: a float operation
/// with a NaN among the operands it reads, or with a NaN as the table's answer.
pub fn nan_dependent(p: &Probe, row: &Row) -> bool {
    let op = p.opcode.as_str();
    let float_operands = op.contains("f32") && !op.starts_with("v_cvt_f32_");
    let float_result = op == "v_cvt_f32_f16"
        || (op.ends_with("_f32") && !op.starts_with("v_cmp") && !op.starts_with("v_cvt"));
    let read_nan = (0..3).any(|k| p.reads[k] && is_nan(row.operands[k]));
    float_operands && read_nan || float_result && is_nan(row.expected)
}

/// A row an adapter answered otherwise than the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Differ {
    pub row: Row,
    pub got: u32,
    /// [`nan_dependent`].
    pub nan: bool,
}

/// What a variant showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ran {
    /// Held against the table: the rows, those that differ, and a remark.
    Compared {
        rows: usize,
        differ: Vec<Differ>,
        note: Option<String>,
    },
    /// Run, but the table has no single answer for it.
    Uncompared {
        rows: usize,
    },
    NotRun(String),
}

/// `got[i]` for `rows[i]`, held against the table.
pub fn compare(p: &Probe, rows: &[Row], got: &[u32], lanes: [u32; 2]) -> Ran {
    if p.opcode == "v_readfirstlane_b32" {
        return first_lane(p, rows, got, lanes);
    }
    let differ = rows
        .iter()
        .zip(got)
        .filter(|(row, got)| row.expected != **got)
        .map(|(row, &got)| Differ {
            row: *row,
            got,
            nan: nan_dependent(p, row),
        })
        .collect();
    Ran::Compared {
        rows: rows.len(),
        differ,
        note: None,
    }
}

/// The first-lane read: the table's row is a wave of one lane, a host's wave has several,
/// and its answer for a thread is the first operand of its wave's first thread. Held
/// against waves of consecutive threads of a group, of the first lane count of the
/// adapter's range that fits every row (its smallest where none does).
fn first_lane(p: &Probe, rows: &[Row], got: &[u32], lanes: [u32; 2]) -> Ran {
    let counts: Vec<usize> = (0..8)
        .map(|k| 1usize << k)
        .filter(|n| (lanes[0] as usize..=lanes[1] as usize).contains(n))
        .collect();
    let against = |n: usize| -> Vec<Differ> {
        let first = |i: usize| rows[i - i % GROUP.min(n)].operands[0];
        (0..rows.len().min(got.len()))
            .filter(|&i| got[i] != first(i))
            .map(|i| Differ {
                row: Row {
                    expected: first(i),
                    ..rows[i]
                },
                got: got[i],
                nan: nan_dependent(p, &rows[i]),
            })
            .collect()
    };
    let Some(&smallest) = counts.first() else {
        return Ran::NotRun(format!(
            "the adapter's waves of {} to {} lanes hold no power of two",
            lanes[0], lanes[1]
        ));
    };
    let n = counts
        .iter()
        .copied()
        .find(|&n| against(n).is_empty())
        .unwrap_or(smallest);
    Ran::Compared {
        rows: rows.len(),
        differ: against(n),
        note: Some(format!(
            "taking a wave as {n} consecutive threads of a group"
        )),
    }
}

impl Ran {
    /// For the result file: the outcome in a word, and its counts.
    pub fn json(&self, p: &Probe) -> String {
        use crate::text::{json, json_object};
        let (outcome, rows, differ, nan) = match self {
            Ran::Compared { rows, differ, .. } => (
                if differ.is_empty() {
                    "agree"
                } else {
                    "disagree"
                },
                *rows,
                differ.len(),
                differ.iter().filter(|d| d.nan).count(),
            ),
            Ran::Uncompared { rows } => ("not compared", *rows, 0, 0),
            Ran::NotRun(_) => ("not run", 0, 0, 0),
        };
        let why = if let Ran::NotRun(why) = self {
            json(why)
        } else {
            "null".to_owned()
        };
        json_object(&[
            ("probe", p.index.to_string()),
            ("opcode", json(&p.opcode)),
            ("outcome", json(outcome)),
            ("rows", rows.to_string()),
            ("differ", differ.to_string()),
            ("differ_on_nan", nan.to_string()),
            ("why", why),
        ])
    }
}

fn row_text(d: &Differ) -> String {
    let [a, b, c] = d.row.operands;
    format!(
        "a {a:#010x}, b {b:#010x}, c {c:#010x}: expected {:#010x}, got {:#010x}",
        d.row.expected, d.got
    )
}

/// The report, a line per variant in the order of the table's entries they probe, then
/// the entries nothing reaches.
pub fn report(ran: &[(Probe, Ran)], unreachable: &[(String, String)]) -> String {
    let mut out = String::new();
    for (p, ran) in ran {
        let what = match ran {
            Ran::Compared { rows, differ, note } => {
                let note = note.as_ref().map_or(String::new(), |n| format!(" ({n})"));
                match differ.first() {
                    None => format!("agree on {rows} rows{note}"),
                    Some(first) => format!(
                        "DISAGREE on {} of {rows} rows, {} of them depending on NaN behaviour{note}; the first: {}",
                        differ.len(),
                        differ.iter().filter(|d| d.nan).count(),
                        row_text(first)
                    ),
                }
            }
            Ran::Uncompared { rows } => format!(
                "not compared: the table has no single answer (the instruction sits in a sequence of the driver's own; {rows} results written)"
            ),
            Ran::NotRun(why) => format!("not run: {why}"),
        };
        out += &format!("{} (probe {}): {what}\n", p.opcode, p.index);
    }
    for (entry, why) in unreachable {
        out += &format!("{entry}: not reachable: {why}\n");
    }
    out
}

/// Finding N2: `v_min_f32` and `v_max_f32` of two NaNs. The table gives the second
/// operand's bits, `difftest/console.rs` a quiet NaN of its own (0x7fc00000); the rows
/// where these differ decide.
pub fn n2(ran: &[(Probe, Vec<Row>, Vec<u32>)]) -> String {
    const QUIET: u32 = 0x7FC0_0000;
    let mut out = String::new();
    let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
    for (p, rows, got) in ran
        .iter()
        .filter(|r| matches!(r.0.opcode.as_str(), "v_min_f32" | "v_max_f32"))
    {
        let decisive: Vec<(&Row, u32)> = rows
            .iter()
            .zip(got.iter().copied())
            .filter(|(row, _)| {
                is_nan(row.operands[0]) && is_nan(row.operands[1]) && row.expected != QUIET
            })
            .collect();
        let count = |answer: &dyn Fn(&Row) -> u32| {
            decisive
                .iter()
                .filter(|(row, got)| *got == answer(row))
                .count()
        };
        let (table, console) = (count(&|row| row.expected), count(&|_| QUIET));
        let neither: Vec<String> = decisive
            .iter()
            .filter(|(row, got)| *got != row.expected && *got != QUIET)
            .take(3)
            .map(|(row, got)| {
                format!(
                    "{:#010x}, {:#010x} gave {got:#010x}",
                    row.operands[0], row.operands[1]
                )
            })
            .collect();
        out += &format!(
            "N2, {} (probe {}): {} rows of two NaNs where the table and difftest/console.rs differ: the table's answer in {table}, console.rs's (0x7fc00000) in {console}, neither in {}",
            p.opcode,
            p.index,
            decisive.len(),
            decisive.len() - table - console
        );
        out += &if neither.is_empty() {
            "\n".to_owned()
        } else {
            format!(" ({})\n", neither.join("; "))
        };
        for (side, n) in [
            ("rows", decisive.len()),
            ("table", table),
            ("console", console),
        ] {
            *tally.entry(side).or_default() += n;
        }
    }
    let of = |side: &str| tally.get(side).copied().unwrap_or(0);
    let settled = match (of("rows"), of("table"), of("console")) {
        (0, ..) => "not settled: no such row was run".to_owned(),
        (rows, table, _) if table == rows => {
            "this adapter gives the table's answer (the second operand's bits) in every row"
                .to_owned()
        }
        (rows, _, console) if console == rows => {
            "this adapter gives difftest/console.rs's answer (0x7fc00000) in every row".to_owned()
        }
        _ => "not settled: this adapter's answers are not one side's in every row".to_owned(),
    };
    out + &format!(
        "N2: {settled}. It holds for the console only if the listing of probes 4 and 5 shows v_min_f32 and v_max_f32, and under the float mode this driver sets.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(index: u32) -> Probe {
        probes()
            .into_iter()
            .find(|p| p.index == index)
            .expect("a variant")
    }

    #[test]
    fn the_variants_are_the_files() {
        let all = probes();
        let indices: Vec<u32> = all.iter().map(|p| p.index).collect();
        let expected: Vec<u32> = (0..=36).chain(40..=47).chain(50..=52).collect();
        assert_eq!(indices, expected);
        assert!(
            all.iter()
                .all(|p| p.uniform == (40..=47).contains(&p.index)),
            "the uniform variants are 40 to 47"
        );
        assert!(
            all.iter()
                .all(|p| p.opcode.starts_with(if p.uniform { "s_" } else { "v_" }))
        );
        let of = |index: u32| probe(index);
        assert_eq!(
            (of(4).opcode.as_str(), of(4).reads),
            ("v_min_f32", [true, true, false])
        );
        assert_eq!(
            (of(3).opcode.as_str(), of(3).reads),
            ("v_fma_f32", [true; 3])
        );
        assert_eq!(
            (of(29).opcode.as_str(), of(29).reads),
            ("v_cvt_u32_f32", [true, false, false])
        );
        assert_eq!(
            (of(46).opcode.as_str(), of(46).reads),
            ("s_bfe_u32", [true; 3])
        );
        assert_eq!(of(52).opcode, "v_mul_legacy_f32");
    }

    #[test]
    fn the_dump_is_read_among_the_harness_lines() {
        let text = "running 1 test\ntest emit::vir::tests::the_probes_cover_the_table ... probe 0 0x00000000 0x80000000 0x7f800000 0x00000000\nprobe 47 0x00000001 0x00000002 0x00000003 0x00000003\nunreachable v_mac_f32 removed from RDNA 2\nprobe 4 0x1 0x2\ntest result: ok. 1 passed\n";
        let read = dump(text);
        assert_eq!(
            read.rows,
            [
                Row {
                    probe: 0,
                    operands: [0, 0x8000_0000, 0x7F80_0000],
                    expected: 0
                },
                Row {
                    probe: 47,
                    operands: [1, 2, 3],
                    expected: 3
                }
            ]
        );
        assert_eq!(
            read.unreachable,
            [("v_mac_f32".to_owned(), "removed from RDNA 2".to_owned())]
        );
    }

    #[test]
    fn rows_that_depend_on_nan_behaviour_are_told_apart() {
        let row = |operands, expected| Row {
            probe: 0,
            operands,
            expected,
        };
        let nan = 0x7FC0_0000;
        assert!(nan_dependent(&probe(0), &row([nan, 1, 0], nan)));
        // An operand the variant does not read, and an integer that looks like a NaN.
        assert!(!nan_dependent(&probe(0), &row([1, 2, nan], 3)));
        assert!(!nan_dependent(&probe(6), &row([nan, nan, 0], nan)));
        assert!(!nan_dependent(&probe(27), &row([nan, 0, 0], 0x4EFF_8000)));
        // A NaN made of numbers (infinity minus infinity), and one converted to an integer.
        assert!(nan_dependent(
            &probe(1),
            &row([0x7F80_0000, 0x7F80_0000, 0], 0xFFC0_0000)
        ));
        assert!(nan_dependent(&probe(29), &row([nan, 0, 0], 0)));
        assert!(!nan_dependent(
            &probe(30),
            &row([0x4F00_0000, 0, 0], 0x7FFF_FFFF)
        ));
    }

    #[test]
    fn results_are_held_against_the_table() {
        let p = probe(6);
        let rows = [
            Row {
                probe: 6,
                operands: [1, 2, 0],
                expected: 3,
            },
            Row {
                probe: 6,
                operands: [5, 5, 0],
                expected: 10,
            },
        ];
        assert_eq!(
            compare(&p, &rows, &[3, 10], [4, 4]),
            Ran::Compared {
                rows: 2,
                differ: Vec::new(),
                note: None
            }
        );
        let Ran::Compared { differ, .. } = compare(&p, &rows, &[3, 11], [4, 4]) else {
            panic!("compared")
        };
        assert_eq!(
            differ,
            [Differ {
                row: rows[1],
                got: 11,
                nan: false
            }]
        );
        let text = report(
            &[
                (p.clone(), compare(&p, &rows, &[3, 11], [4, 4])),
                (probe(35), Ran::Uncompared { rows: 2 }),
                (probe(3), Ran::NotRun("dxc: no".to_owned())),
            ],
            &[("v_mac_f32".to_owned(), "removed".to_owned())],
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "v_add_nc_u32 (probe 6): DISAGREE on 1 of 2 rows, 0 of them depending on NaN behaviour; the first: a 0x00000005, b 0x00000005, c 0x00000000: expected 0x0000000a, got 0x0000000b"
        );
        assert!(lines[1].starts_with("v_add_co_ci_u32 (probe 35): not compared"));
        assert_eq!(lines[2], "v_fma_f32 (probe 3): not run: dxc: no");
        assert_eq!(lines[3], "v_mac_f32: not reachable: removed");
        assert_eq!(
            compare(&p, &rows, &[3, 11], [4, 4]).json(&p),
            r#"{"probe": 6, "opcode": "v_add_nc_u32", "outcome": "disagree", "rows": 2, "differ": 1, "differ_on_nan": 0, "why": null}"#
        );
    }

    #[test]
    fn rows_fill_whole_groups() {
        let rows: Vec<Row> = (0..65)
            .map(|i| Row {
                probe: 0,
                operands: [i, i + 1, i + 2],
                expected: 0,
            })
            .collect();
        let (input, groups) = packed(&rows);
        assert_eq!((input.len(), groups), (3 * 128, 2));
        assert_eq!(
            (&input[..3], &input[3 * 64..3 * 65], &input[3 * 65..3 * 66]),
            (&[0, 1, 2][..], &[64, 65, 66][..], &[0, 0, 0][..])
        );
        assert_eq!(packed(&rows[..64]).1, 1);
    }

    #[test]
    fn a_first_lane_read_is_held_against_the_waves_that_fit() {
        let p = probe(33);
        let rows: Vec<Row> = (0..128)
            .map(|i| Row {
                probe: 33,
                operands: [100 + i, 0, 0],
                expected: 100 + i,
            })
            .collect();
        let waves_of = |n: u32| -> Vec<u32> { (0..128).map(|i| 100 + i - i % n).collect() };
        for n in [4, 32, 64] {
            assert_eq!(
                compare(&p, &rows, &waves_of(n), [4, 64]),
                Ran::Compared {
                    rows: 128,
                    differ: Vec::new(),
                    note: Some(format!(
                        "taking a wave as {n} consecutive threads of a group"
                    ))
                }
            );
        }
        // A wave is never wider than the group.
        assert!(
            matches!(compare(&p, &rows, &waves_of(64), [128, 128]), Ran::Compared { differ, .. } if differ.is_empty())
        );
        // No wave size fits: held against the smallest, with the wave's first thread as the expectation.
        let mut odd = waves_of(32);
        odd[40] = 7;
        let Ran::Compared { differ, .. } = compare(&p, &rows, &odd, [32, 64]) else {
            panic!("compared")
        };
        assert_eq!(
            differ,
            [Differ {
                row: Row {
                    probe: 33,
                    operands: [140, 0, 0],
                    expected: 132
                },
                got: 7,
                nan: false
            }]
        );
    }

    #[test]
    fn n2_is_settled_by_the_rows_where_the_sides_differ() {
        let (min, max) = (probe(4), probe(5));
        let (quiet, signalling, other) = (0x7FC0_0000, 0x7F80_0001, 0xFFC1_2345);
        // (the table: the second operand's bits)
        let rows = |probe| {
            vec![
                Row {
                    probe,
                    operands: [quiet, signalling, 0],
                    expected: signalling,
                },
                Row {
                    probe,
                    operands: [signalling, other, 0],
                    expected: other,
                },
                Row {
                    probe,
                    operands: [other, quiet, 0],
                    expected: quiet,
                },
                Row {
                    probe,
                    operands: [1, quiet, 0],
                    expected: 1,
                },
            ]
        };
        let table = |probe| (rows(probe), vec![signalling, other, quiet, 1]);
        let text = n2(&[
            (min.clone(), table(4).0, table(4).1),
            (max.clone(), table(5).0, table(5).1),
        ]);
        assert!(text.contains("N2, v_min_f32 (probe 4): 2 rows of two NaNs where the table and difftest/console.rs differ: the table's answer in 2, console.rs's (0x7fc00000) in 0, neither in 0\n"), "{text}");
        assert!(
            text.contains("N2: this adapter gives the table's answer"),
            "{text}"
        );
        let text = n2(&[
            (min.clone(), rows(4), vec![quiet, quiet, quiet, 1]),
            (max.clone(), rows(5), vec![quiet, quiet, quiet, 1]),
        ]);
        assert!(
            text.contains("N2: this adapter gives difftest/console.rs's answer"),
            "{text}"
        );
        let text = n2(&[
            (min.clone(), rows(4), vec![quiet, 0x7FC0_0001, quiet, 1]),
            (max, table(5).0, table(5).1),
        ]);
        assert!(text.contains("console.rs's (0x7fc00000) in 1, neither in 1 (0x7f800001, 0xffc12345 gave 0x7fc00001)"), "{text}");
        assert!(
            text.contains("N2: not settled: this adapter's answers are not one side's"),
            "{text}"
        );
        assert!(
            n2(&[(min, Vec::new(), Vec::new())]).contains("N2: not settled: no such row was run")
        );
    }
}
