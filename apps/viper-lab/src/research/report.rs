//! The session's report, `report.json` and `report.md` (in French, as the lab's pages are):
//! what ran and what it found, what was reused and what a change invalidated, what the
//! priors learned, the ranked next items, the plan for Codex, the work left to people, and
//! the default changes the evidence would support, never made.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use super::item::{Item, Kind, Runner};
use super::journal::{Budget, Invalidated};
use super::schedule::{self, Group, Learned};

#[derive(Debug, Clone, Serialize)]
pub struct RanRow {
    pub action: String,
    pub items: Vec<String>,
    pub status: String,
    pub seconds: f64,
    pub solver_calls: u64,
    pub paid: usize,
    pub found: Vec<String>,
    pub artefacts: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct KindRow {
    pub kind: String,
    pub what: String,
    pub tried: u64,
    pub paid: u64,
    pub p_before: f64,
    pub p_after: f64,
    pub seconds_per_unit: f64,
    pub calls_per_unit: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub item: String,
    pub kind: String,
    pub weight: f64,
    pub value: f64,
    pub seconds: f64,
    pub rate: f64,
    pub why: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub schema: String,
    pub session: String,
    pub commit: String,
    pub previous: Option<String>,
    pub budget: Option<Budget>,
    pub spent_seconds: f64,
    pub spent_solver_calls: u64,
    pub inputs: BTreeMap<String, String>,
    pub versions: BTreeMap<String, String>,
    pub changed_since_previous: Vec<String>,
    pub interrupted: Vec<String>,
    pub ran: Vec<RanRow>,
    pub reused: BTreeMap<String, usize>,
    pub invalidated: Vec<Invalidated>,
    pub learned: Vec<KindRow>,
    pub next: Vec<Row>,
    pub codex: Vec<Row>,
    pub plans: Vec<String>,
    pub human: BTreeMap<String, Vec<Row>>,
    pub human_counts: BTreeMap<String, usize>,
    pub proposals: Vec<String>,
    pub items: Vec<String>,
    pub new_items: Vec<String>,
}

pub fn learned(before: &Learned, after: &Learned) -> Vec<KindRow> {
    Kind::ALL
        .iter()
        .filter(|k| k.info().runner == Runner::Loop)
        .map(|&k| {
            let s = after.kinds.get(&k).copied().unwrap_or_default();
            KindRow {
                kind: k.name(),
                what: k.info().what.to_owned(),
                tried: s.tried,
                paid: s.paid,
                p_before: before.p_kind(k),
                p_after: after.p_kind(k),
                seconds_per_unit: after.seconds(k),
                calls_per_unit: after.calls(k),
            }
        })
        .collect()
}

/// The groups not run, best value per second first.
pub fn next(l: &Learned, groups: &[Group]) -> Vec<Row> {
    let mut rows: Vec<Row> = groups
        .iter()
        .map(|g| {
            let s = schedule::score(l, g);
            let first = &g.items[0];
            let item = match g.items.len() {
                1 => first.id.clone(),
                n => format!("{} (+{} items of the same action)", first.id, n - 1),
            };
            Row {
                item,
                kind: first.kind.name(),
                weight: g.items.iter().map(|i| i.weight).sum(),
                value: s.value,
                seconds: s.seconds,
                rate: s.rate,
                why: first.why.clone(),
            }
        })
        .collect();
    rows.sort_by(|a, b| b.rate.total_cmp(&a.rate).then(a.item.cmp(&b.item)));
    rows
}

/// Items left to others, most valuable first.
pub fn ranked(l: &Learned, items: &[&Item]) -> Vec<Row> {
    let mut rows: Vec<Row> = items
        .iter()
        .map(|i| Row {
            item: i.id.clone(),
            kind: i.kind.name(),
            weight: i.weight,
            value: l.value(i),
            seconds: 0.0,
            rate: 0.0,
            why: i.why.clone(),
        })
        .collect();
    rows.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.item.cmp(&b.item)));
    rows
}

fn pct(x: f64) -> String {
    format!("{:.3}", 100.0 * x)
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn rows_table(md: &mut String, rows: &[Row], top: usize, timed: bool) {
    if rows.is_empty() {
        md.push_str("Aucun.\n\n");
        return;
    }
    md.push_str(if timed {
        "| Élément | Poids (%) | Valeur | Secondes attendues | Valeur par seconde | Pourquoi |\n|---|---:|---:|---:|---:|---|\n"
    } else {
        "| Élément | Poids (%) | Valeur | Pourquoi |\n|---|---:|---:|---|\n"
    });
    for r in rows.iter().take(top) {
        let why = cell(&r.why.join(" ; "));
        if timed {
            let _ = writeln!(
                md,
                "| `{}` | {} | {:.5} | {:.0} | {:.2e} | {why} |",
                cell(&r.item),
                pct(r.weight),
                r.value,
                r.seconds,
                r.rate
            );
        } else {
            let _ = writeln!(
                md,
                "| `{}` | {} | {:.5} | {why} |",
                cell(&r.item),
                pct(r.weight),
                r.value
            );
        }
    }
    if rows.len() > top {
        let _ = writeln!(md, "\n… et {} autres (`report.json`).", rows.len() - top);
    }
    md.push('\n');
}

pub fn markdown(r: &Report) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# Boucle de recherche : session {}\n", r.session);
    let _ = writeln!(
        md,
        "Engendré par `viper-lab research run` (`viper.research/1`), commit `{}`. Rien ici n'a tourné sur la carte ; un coût statique ou un compte n'est pas une vitesse. Journal : `journal.jsonl`.\n",
        r.commit
    );
    if let Some(b) = &r.budget {
        let _ = writeln!(
            md,
            "Budget : {:.0} s de temps réel, {} appels au solveur. Dépensé : {:.0} s, {} appels.\n",
            b.seconds, b.solver_calls, r.spent_seconds, r.spent_solver_calls
        );
    }
    md.push_str("## Entrées\n\n| Groupe | Empreinte |\n|---|---|\n");
    for (g, d) in &r.inputs {
        let _ = writeln!(md, "| {g} | `{d}` |");
    }
    let versions: Vec<String> = r
        .versions
        .iter()
        .map(|(k, v)| format!("{k} : {v}"))
        .collect();
    let _ = writeln!(md, "\nOutils : {}.\n", versions.join(" ; "));
    md.push_str("## Nouveau depuis la session précédente\n\n");
    match &r.previous {
        None => md.push_str("Première session : tout est nouveau.\n\n"),
        Some(p) => {
            let changed = if r.changed_since_previous.is_empty() {
                "aucune entrée n'a changé".to_owned()
            } else {
                format!("entrées changées : {}", r.changed_since_previous.join(", "))
            };
            let _ = writeln!(
                md,
                "Session précédente `{p}` ; {changed} ; {} éléments nouveaux.\n",
                r.new_items.len()
            );
            for id in r.new_items.iter().take(20) {
                let _ = writeln!(md, "- `{id}`");
            }
            md.push('\n');
        }
    }
    if !r.interrupted.is_empty() {
        let _ = writeln!(
            md,
            "Repris après interruption : {}.\n",
            r.interrupted.join(", ")
        );
    }
    md.push_str("## Ce qui a tourné\n\n");
    if r.ran.is_empty() {
        md.push_str("Rien.\n\n");
    } else {
        md.push_str("| Action | Éléments | Statut | Secondes | Appels z3 | Payés | Note |\n|---|---|---|---:|---:|---:|---|\n");
        for x in &r.ran {
            let items = match x.items.len() {
                1 => format!("`{}`", x.items[0]),
                n => format!("`{}` et {} autres", x.items[0], n - 1),
            };
            let _ = writeln!(
                md,
                "| {} | {items} | {} | {:.0} | {} | {} | {} |",
                x.action,
                x.status,
                x.seconds,
                x.solver_calls,
                x.paid,
                cell(&x.note)
            );
        }
        md.push('\n');
    }
    md.push_str("## Trouvé, prouvé, réfuté\n\n");
    let found: Vec<&String> = r.ran.iter().flat_map(|x| &x.found).collect();
    if found.is_empty() {
        md.push_str("Aucun fait nouveau.\n\n");
    }
    for f in &found {
        let _ = writeln!(md, "- {}", cell(f));
    }
    let artefacts: Vec<&String> = r
        .ran
        .iter()
        .flat_map(|x| &x.artefacts)
        .filter(|a| !a.ends_with(".log"))
        .collect();
    if !artefacts.is_empty() {
        md.push_str("\nArtefacts écrits :\n\n");
        for a in artefacts {
            let _ = writeln!(md, "- `{a}`");
        }
    }
    md.push('\n');
    md.push_str("## Réutilisé et invalidé\n\n");
    let reused: Vec<String> = r.reused.iter().map(|(k, n)| format!("{k} {n}")).collect();
    let _ = writeln!(
        md,
        "Résultats repris du journal, entrées inchangées : {}.\n",
        if reused.is_empty() {
            "aucun".to_owned()
        } else {
            reused.join(", ")
        }
    );
    if r.invalidated.is_empty() {
        md.push_str("Aucun résultat invalidé.\n\n");
    } else {
        let _ = writeln!(
            md,
            "{} résultats invalidés par un changement d'entrée :\n",
            r.invalidated.len()
        );
        for i in r.invalidated.iter().take(30) {
            let _ = writeln!(md, "- `{}` : {}", i.item, i.changed.join(", "));
        }
        md.push('\n');
    }
    md.push_str("## Ce que la boucle a appris\n\nProbabilité qu'un élément du genre paie : moyenne de la loi bêta du genre avant et après la session (a priori de force 2) ; coût appris par unité (problème, millier de graines, ou exécution).\n\n| Genre | Ce qu'il fait | Essais | Payés | p avant | p après | s par unité | appels par unité |\n|---|---|---:|---:|---:|---:|---:|---:|\n");
    for k in &r.learned {
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} | {:.3} | {:.3} | {:.0} | {:.0} |",
            k.kind,
            k.what,
            k.tried,
            k.paid,
            k.p_before,
            k.p_after,
            k.seconds_per_unit,
            k.calls_per_unit
        );
    }
    md.push_str("\n## Prochains éléments de la boucle\n\n");
    rows_table(&mut md, &r.next, 25, true);
    md.push_str("## Plan pour Codex\n\n");
    for p in &r.plans {
        let _ = writeln!(md, "- `{p}`");
    }
    if !r.plans.is_empty() {
        md.push_str("- `codex/codex.md` : les commandes\n\n");
    }
    rows_table(&mut md, &r.codex, 25, false);
    md.push_str("## Pour les personnes\n\n");
    for (kind, rows) in &r.human {
        let _ = writeln!(
            md,
            "### {kind} ({})\n",
            r.human_counts.get(kind).copied().unwrap_or(0)
        );
        rows_table(&mut md, rows, 15, false);
    }
    md.push_str("## Changements de défaut\n\nLa boucle ne change aucun défaut du traducteur. Elle propose un changement quand trois preuves sont réunies sous les entrées actuelles : la preuve sur le DXIL émis, la porte du fuzzer acceptée, et un gain mesuré par l'autolab.\n\n");
    for p in &r.proposals {
        let _ = writeln!(md, "- {p}");
    }
    md
}
