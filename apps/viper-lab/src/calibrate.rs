//! `viper-lab calibrate`: what the divergence model predicts of each
//! program against what the host compiler allocated, strategy by strategy.
//!
//! A strategy's folder holds `dxil.json` (`translate`: the values alive at
//! once the model puts in vector and in scalar registers, `max_live/vector`
//! and `max_live/scalar`) and `isa.json` (`backend rga`: the VGPRs and SGPRs
//! of the host listing's statistics). The two are joined by program.
//!
//! The arithmetic is tested on numbers worked by hand; the files it reads
//! have never held a real compiler's statistics.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::cardtimes::stats;
use crate::json::Json;
use crate::report::{self, cell};

// PROVISIONAL: the thresholds below were set before any calibration ran,
// with no compiler's output to set them by. Revise them with the first run.
/// Programs under which no verdict is given.
const MIN_PROGRAMS: usize = 10;
/// Spearman's rank correlation from which a prediction is "usable as an
/// ordering" of programs.
const ORDERING_RHO: f64 = 0.8;
/// Spearman's rank correlation under which it is "not predictive".
const NOT_PREDICTIVE_RHO: f64 = 0.5;

/// Over-predictions listed, and under-predictions.
const LISTED: usize = 10;

/// What is compared: a name, the model's field of a program of `dxil.json`,
/// the host's field of the same program of `isa.json`.
const COMPARED: [(&str, &str, &str); 2] = [
    ("vector", "max_live/vector", "vgprs"),
    ("scalar", "max_live/scalar", "sgprs"),
];

/// Pearson's correlation of the pairs; none where one side does not vary.
fn pearson(pairs: &[(f64, f64)]) -> Option<f64> {
    let n = pairs.len() as f64;
    let mean_x = pairs.iter().map(|p| p.0).sum::<f64>() / n;
    let mean_y = pairs.iter().map(|p| p.1).sum::<f64>() / n;
    let sum = |f: fn(f64, f64) -> f64| -> f64 {
        pairs.iter().map(|p| f(p.0 - mean_x, p.1 - mean_y)).sum()
    };
    let r = sum(|x, y| x * y) / (sum(|x, _| x * x) * sum(|_, y| y * y)).sqrt();
    r.is_finite().then_some(r)
}

/// The rank of each value from 1, equal values sharing the mean of theirs.
fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0.0; values.len()];
    let mut first = 0;
    for tied in order.chunk_by(|&a, &b| values[a] == values[b]) {
        let rank = first as f64 + (tied.len() + 1) as f64 / 2.0;
        tied.iter().for_each(|&n| ranks[n] = rank);
        first += tied.len();
    }
    ranks
}

/// Spearman's rank correlation: Pearson's of the ranks.
fn spearman(pairs: &[(f64, f64)]) -> Option<f64> {
    let (x, y): (Vec<f64>, Vec<f64>) = pairs.iter().copied().unzip();
    let ranked: Vec<(f64, f64)> = ranks(&x).into_iter().zip(ranks(&y)).collect();
    pearson(&ranked)
}

/// What `programs` pairs with rank correlation `rho` say of the model.
fn verdict(programs: usize, rho: Option<f64>) -> String {
    if programs < MIN_PROGRAMS {
        return format!("no verdict: {programs} programs, under {MIN_PROGRAMS}");
    }
    let Some(rho) = rho else {
        return "no verdict: one side is the same for every program".to_owned();
    };
    let word = match rho {
        _ if rho >= ORDERING_RHO => "usable as an ordering",
        _ if rho < NOT_PREDICTIVE_RHO => "not predictive",
        _ => "inconclusive",
    };
    format!(
        "{word}: Spearman {rho:.2} (usable as an ordering from {ORDERING_RHO}, not predictive under \
         {NOT_PREDICTIVE_RHO}; provisional thresholds)"
    )
}

/// One comparison over `rows`, each a program, what the model predicts and
/// what the host has: the correlations, the ratio predicted over host (over
/// the programs whose host count is not zero), the programs furthest over
/// and under by registers, and the verdict.
fn calibration(rows: &[(&str, f64, f64)]) -> Json {
    let pairs: Vec<(f64, f64)> = rows.iter().map(|r| (r.1, r.2)).collect();
    let ratios: Vec<f64> = pairs
        .iter()
        .filter(|p| p.1 > 0.0)
        .map(|p| p.0 / p.1)
        .collect();
    let ratio = (!ratios.is_empty()).then(|| stats(&ratios));
    let mut furthest: Vec<&(&str, f64, f64)> = rows.iter().collect();
    furthest.sort_by(|a, b| (b.1 - b.2).total_cmp(&(a.1 - a.2)).then(a.0.cmp(b.0)));
    let row = |r: &&(&str, f64, f64)| {
        Json::obj([
            ("program", Json::from(r.0)),
            ("predicted", Json::from(r.1 as u64)),
            ("host", Json::from(r.2 as u64)),
            ("difference", Json::Int((r.1 - r.2) as i64)),
        ])
    };
    let over = furthest.iter().filter(|r| r.1 > r.2).take(LISTED);
    let under = furthest.iter().rev().filter(|r| r.1 < r.2).take(LISTED);
    let rho = spearman(&pairs);
    Json::obj([
        ("programs", Json::from(rows.len() as u64)),
        ("pearson", Json::from(pearson(&pairs))),
        ("spearman", Json::from(rho)),
        ("ratio_median", Json::from(ratio.map(|r| r[0]))),
        ("ratio_mean", Json::from(ratio.map(|r| r[1]))),
        ("over", Json::Arr(over.map(row).collect())),
        ("under", Json::Arr(under.map(row).collect())),
        ("verdict", Json::Str(verdict(rows.len(), rho))),
    ])
}

/// A strategy's calibration from its `dxil.json` and the `isa.json` of its
/// host listings: each of [`COMPARED`] over the programs both files have
/// the number of.
fn strategy(dxil: &Json, isa: &Json) -> Json {
    let hosts = isa.get("programs");
    let mut fields = vec![
        (
            "uniform_readonly_loads",
            dxil.at("host/LAB_UNIFORM_READONLY_LOADS").clone(),
        ),
        ("compiler", isa.at("compiler/mode").clone()),
        (
            "translated",
            Json::from(dxil.get("programs").fields().count() as u64),
        ),
        ("host", Json::from(hosts.fields().count() as u64)),
    ];
    for (name, predicted, host) in COMPARED {
        let rows: Vec<(&str, f64, f64)> = dxil
            .get("programs")
            .fields()
            .filter_map(|(key, p)| {
                Some((key, p.at(predicted).num()?, hosts.get(key).get(host).num()?))
            })
            .collect();
        fields.push((name, calibration(&rows)));
    }
    Json::obj(fields)
}

/// The strategies' folders among `dirs`: one that holds a `dxil.json`, else
/// each folder in it that does.
fn folders(dirs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for dir in dirs {
        if dir.join("dxil.json").is_file() {
            found.push(dir.clone());
            continue;
        }
        let entries =
            std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
        let mut inside: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
        inside.retain(|p| p.join("dxil.json").is_file());
        inside.sort();
        found.extend(inside);
    }
    Ok(found)
}

/// The page of the strategies' calibrations, by name.
fn markdown(strategies: &Json) -> String {
    let mut md = format!(
        "# Calibration of the divergence model\n\nPredicted: the DXIL values alive at once the model puts in \
         vector registers, and in scalar ones. Host: the VGPRs, and the SGPRs, of the host listing's statistics. \
         Ratio: predicted over host. A verdict needs {MIN_PROGRAMS} programs; its thresholds are provisional.\n"
    );
    for (name, s) in strategies.fields() {
        writeln!(
            md,
            "\n## {name}\n\n`LAB_UNIFORM_READONLY_LOADS={}`, host compiler mode `{}`. {} programs in `dxil.json`, {} \
             in `isa.json`.",
            cell(s.get("uniform_readonly_loads")),
            cell(s.get("compiler")),
            cell(s.get("translated")),
            cell(s.get("host")),
        )
        .unwrap();
        for (compared, _, host) in COMPARED {
            let c = s.get(compared);
            writeln!(
                md,
                "\n### {compared} against {host}\n\nPrograms with both: {}. Pearson {}, Spearman {}. Ratio: mean {}, \
                 median {}.\n\nVerdict: {}",
                cell(c.get("programs")),
                cell(c.get("pearson")),
                cell(c.get("spearman")),
                cell(c.get("ratio_mean")),
                cell(c.get("ratio_median")),
                cell(c.get("verdict")),
            )
            .unwrap();
            for list in ["over", "under"] {
                let Json::Arr(rows) = c.get(list) else {
                    continue;
                };
                if rows.is_empty() {
                    continue;
                }
                writeln!(md, "\nLargest {list}-predictions:\n").unwrap();
                writeln!(
                    md,
                    "| program | predicted | host | difference |\n|---|---:|---:|---:|"
                )
                .unwrap();
                for r in rows {
                    writeln!(
                        md,
                        "| {} | {} | {} | {} |",
                        cell(r.get("program")),
                        cell(r.get("predicted")),
                        cell(r.get("host")),
                        cell(r.get("difference")),
                    )
                    .unwrap();
                }
            }
        }
    }
    md
}

/// `viper-lab calibrate`: prints the page, and with `out` writes it there
/// as `calibration.md` beside `calibration.json`. A strategy without an
/// `isa.json` of its own is joined with that of `isa_from`, which is right
/// where the two translations are the same (a strategy that changes the
/// model only, as `LAB_UNIFORM_READONLY_LOADS=0`), and left out without it.
pub fn run(dirs: &[PathBuf], isa_from: Option<&Path>, out: Option<&Path>) -> Result<()> {
    let mut strategies = Vec::new();
    for dir in folders(dirs)? {
        let dxil = report::read(&dir.join("dxil.json"))?;
        let own = dir.join("isa.json");
        let isa = match (own.is_file(), isa_from) {
            (true, _) => own,
            (false, Some(other)) => other.join("isa.json"),
            (false, None) => {
                eprintln!(
                    "{}: no isa.json (`backend rga`, or --isa-from): left out",
                    dir.display()
                );
                continue;
            }
        };
        let folder = dir.file_name().unwrap_or_default().to_string_lossy();
        let name = dxil.get("strategy").str().unwrap_or(&folder).to_owned();
        strategies.push((name, strategy(&dxil, &report::read(&isa)?)));
    }
    anyhow::ensure!(
        !strategies.is_empty(),
        "no folder with a dxil.json and an isa.json among those given"
    );
    let strategies = Json::obj(strategies);
    let md = markdown(&strategies);
    print!("{md}");
    let Some(out) = out else { return Ok(()) };
    let doc = Json::obj([
        ("kind", Json::from("calibration")),
        ("strategies", strategies),
    ]);
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("calibration.md"), md)?;
    std::fs::write(out.join("calibration.json"), doc.write())?;
    println!(
        "wrote calibration.md and calibration.json in {}",
        out.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(found: Option<f64>, expected: f64) -> bool {
        found.is_some_and(|n| (n - expected).abs() < 1e-9)
    }

    #[test]
    fn correlations_are_those_worked_by_hand() {
        // Deviations (-2,-1,0,1,2) and (-1,-2,1,0,2): 8 / sqrt(10 * 10).
        let pairs = [(1.0, 2.0), (2.0, 1.0), (3.0, 4.0), (4.0, 3.0), (5.0, 5.0)];
        assert!(close(pearson(&pairs), 0.8));
        assert!(close(spearman(&pairs), 0.8));
        // The same order on a curve: the ranks agree, the values do not.
        let curve = [(1.0, 1.0), (2.0, 4.0), (3.0, 9.0), (4.0, 100.0)];
        assert!(close(spearman(&curve), 1.0));
        assert!(pearson(&curve).is_some_and(|r| r < 0.9));
        let against: Vec<(f64, f64)> = curve.iter().map(|p| (p.0, -p.1)).collect();
        assert!(close(spearman(&against), -1.0));
        assert_eq!(pearson(&[(1.0, 7.0), (2.0, 7.0), (3.0, 7.0)]), None);
        assert_eq!(spearman(&[]), None);
    }

    #[test]
    fn equal_values_share_a_rank() {
        assert_eq!(
            ranks(&[30.0, 10.0, 30.0, 20.0, 30.0]),
            [4.0, 1.0, 4.0, 2.0, 4.0]
        );
        assert_eq!(ranks(&[5.0, 5.0]), [1.5, 1.5]);
        // Ranks (1.5, 1.5, 3) against (1, 2, 3): 1.5 / sqrt(1.5 * 2).
        let tied = [(1.0, 1.0), (1.0, 2.0), (2.0, 3.0)];
        assert!(close(spearman(&tied), 1.5 / 3f64.sqrt()));
    }

    #[test]
    fn the_verdict_follows_the_stated_thresholds() {
        assert!(verdict(10, Some(0.8)).starts_with("usable as an ordering: Spearman 0.80 "));
        assert!(verdict(10, Some(0.79)).starts_with("inconclusive: "));
        assert!(verdict(10, Some(0.5)).starts_with("inconclusive: "));
        assert!(verdict(10, Some(0.49)).starts_with("not predictive: "));
        assert!(verdict(500, Some(-0.9)).starts_with("not predictive: "));
        assert_eq!(verdict(9, Some(1.0)), "no verdict: 9 programs, under 10");
        assert!(verdict(10, None).starts_with("no verdict: one side"));
        assert!(verdict(10, Some(0.9)).contains("from 0.8, not predictive under 0.5; provisional"));
    }

    fn key(n: u64) -> String {
        format!("{n:016x}.compute")
    }

    /// A `dxil.json` of twelve programs: the model predicts `vector(n)` and
    /// `scalar(n)` of program `n`.
    fn dxil(name: &str, loads: u64, vector: fn(u64) -> u64, scalar: fn(u64) -> u64) -> Json {
        let program = |n: u64| {
            let live = [
                ("vector", Json::from(vector(n))),
                ("scalar", Json::from(scalar(n))),
            ];
            (key(n), Json::obj([("max_live", Json::obj(live))]))
        };
        let failed = Json::obj([("error", Json::from("emit: not supported"))]);
        Json::obj([
            ("kind", Json::from("dxil")),
            ("strategy", Json::from(name)),
            (
                "host",
                Json::obj([("LAB_UNIFORM_READONLY_LOADS", Json::from(loads))]),
            ),
            (
                "programs",
                Json::obj((1..=12).map(program).chain([(key(99), failed)])),
            ),
        ])
    }

    /// An `isa.json`: program `n` has `8 * n` VGPRs and `100 - n` SGPRs, the
    /// twelfth was refused, and one more has no translation.
    fn isa() -> Json {
        let program = |n: u64| {
            let counts = [("vgprs", Json::from(8 * n)), ("sgprs", Json::from(100 - n))];
            (key(n), Json::obj(counts))
        };
        let refused = Json::obj([("error", Json::from("no listing"))]);
        let programs = (1..=11)
            .map(program)
            .chain([(key(12), refused), program(50)]);
        Json::obj([
            ("kind", Json::from("isa")),
            ("compiler", Json::obj([("mode", Json::from("amdxc"))])),
            ("programs", Json::obj(programs)),
        ])
    }

    #[test]
    fn predictions_are_joined_with_the_hosts_registers() {
        // Vector: 3 n + 1 against 8 n. Scalar: n against 100 - n, but 100 for the first program.
        let s = strategy(
            &dxil("base", 1, |n| 3 * n + 1, |n| if n == 1 { 100 } else { n }),
            &isa(),
        );
        assert_eq!(s.get("uniform_readonly_loads").num(), Some(1.0));
        assert_eq!(s.get("compiler").str(), Some("amdxc"));
        assert_eq!(
            (s.get("translated").num(), s.get("host").num()),
            (Some(13.0), Some(13.0))
        );
        let vector = s.get("vector");
        assert_eq!(vector.get("programs").num(), Some(11.0));
        assert!(close(vector.get("pearson").num(), 1.0));
        assert!(close(vector.get("spearman").num(), 1.0));
        // (3 n + 1) / 8 n of n = 6, the middle of eleven.
        assert!(close(vector.get("ratio_median").num(), 19.0 / 48.0));
        assert!(
            vector
                .get("verdict")
                .str()
                .unwrap()
                .starts_with("usable as an ordering")
        );
        assert_eq!(vector.get("over"), &Json::Arr(vec![]));
        let Json::Arr(under) = vector.get("under") else {
            panic!("no list")
        };
        assert_eq!(under.len(), LISTED);
        // 8 n - (3 n + 1) is largest for the eleventh.
        assert_eq!(under[0].get("program").str(), Some(key(11).as_str()));
        assert_eq!(under[0].get("difference").num(), Some(-54.0));
        assert_eq!(under[9].get("program").str(), Some(key(2).as_str()));

        let scalar = s.get("scalar");
        assert!(close(scalar.get("spearman").num(), -0.5));
        assert!(
            scalar
                .get("verdict")
                .str()
                .unwrap()
                .starts_with("not predictive")
        );
        let Json::Arr(over) = scalar.get("over") else {
            panic!("no list")
        };
        assert_eq!(over.len(), 1);
        assert_eq!(over[0].get("program").str(), Some(key(1).as_str()));
        assert_eq!(
            (
                over[0].get("predicted").num(),
                over[0].get("host").num(),
                over[0].get("difference").num()
            ),
            (Some(100.0), Some(99.0), Some(1.0))
        );
    }

    #[test]
    fn a_runs_folders_are_calibrated_each_and_one_borrows_its_listings() {
        let dir = std::env::temp_dir().join(format!("viper-lab-calibrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |folder: &str, file: &str, doc: &Json| {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join(file), doc.write()).unwrap();
        };
        write("base", "dxil.json", &dxil("base", 1, |n| 3 * n, |n| n));
        write("base", "isa.json", &isa());
        write(
            "ro-divergent",
            "dxil.json",
            &dxil("ro-divergent", 0, |n| 100 - n, |n| n),
        );
        write("report-base", "report.json", &Json::Null);
        let out = dir.join("out");

        run(std::slice::from_ref(&dir), None, Some(&out)).unwrap();
        let doc = report::read(&out.join("calibration.json")).unwrap();
        let names: Vec<&str> = doc
            .get("strategies")
            .fields()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["base"]);

        run(
            std::slice::from_ref(&dir),
            Some(&dir.join("base")),
            Some(&out),
        )
        .unwrap();
        let doc = report::read(&out.join("calibration.json")).unwrap();
        let of = |path: &str| doc.get("strategies").at(path).clone();
        assert_eq!(of("base/vector/programs").num(), Some(11.0));
        assert_eq!(of("ro-divergent/uniform_readonly_loads").num(), Some(0.0));
        assert!(
            of("ro-divergent/vector/verdict")
                .str()
                .unwrap()
                .starts_with("not predictive")
        );
        let page = std::fs::read_to_string(out.join("calibration.md")).unwrap();
        assert!(
            page.contains("## base\n\n`LAB_UNIFORM_READONLY_LOADS=1`, host compiler mode `amdxc`."),
            "{page}"
        );
        assert!(page.contains(
            "### vector against vgprs\n\nPrograms with both: 11. Pearson 1.00, Spearman 1.00."
        ));
        assert!(page.contains("Largest under-predictions:"), "{page}");
        assert!(
            page.contains(&format!("| {} | 33 | 88 | -55 |", key(11))),
            "{page}"
        );

        assert!(run(&[dir.join("report-base")], None, None).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
