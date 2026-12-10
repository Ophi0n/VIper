//! The catalogue written out: `catalogue.json` (one form a line, so that two runs compare
//! line by line), `gaps.json` (the same without the forms: what a run is read for) and
//! `catalogue.md`, the summary and the gaps for people, in French as the lab's documents
//! are.

use std::fmt::Write;

use anyhow::Result;

use super::catalog::{Catalogue, Gap, LEVELS};
use super::spec::{lines, object};

/// The catalogue as JSON; without its forms when `forms` is false.
pub fn json(c: &Catalogue, forms: bool) -> Result<String> {
    let pretty = serde_json::to_string_pretty::<serde_json::Value>;
    let mut fields = vec![
        ("schema", serde_json::to_string(c.schema)?),
        ("spec", pretty(&c.spec)?),
        ("inputs", pretty(&c.inputs)?),
        ("levels", lines(&c.levels)?),
        ("summary", pretty(&c.summary)?),
        ("gaps", pretty(&serde_json::to_value(&c.gaps)?)?),
        ("decoder_only", lines(&c.decoder_only)?),
    ];
    if forms {
        fields.push(("forms", lines(&c.forms)?));
    }
    Ok(object(&fields))
}

const GAPS: [(&str, &str); 10] = [
    ("absent", "Absentes (non implémentées)"),
    (
        "partial",
        "Partielles (une forme ou un modificateur refusé)",
    ),
    (
        "inconclusive",
        "Sonde sans conclusion (refusée pour son propre programme)",
    ),
    ("mis_decoded", "Peut-être mal décodées"),
    ("ignored_modifiers", "Modificateurs ignorés"),
    ("approximations", "Approximations"),
    ("translated_unverified", "Traduites, jamais vérifiées"),
    ("refuted", "Réfutées"),
    ("proven", "Prouvées"),
    (
        "ir_effects_differ",
        "Effets implicites : l'IR et la spécification diffèrent",
    ),
];

fn gap_table(out: &mut String, gaps: &[Gap], top: usize, weighted: bool) {
    if gaps.is_empty() {
        out.push_str("Aucune.\n\n");
        return;
    }
    out.push_str(if weighted {
        "| Forme | Occurrences | Part (%) | Pourquoi |\n| --- | ---: | ---: | --- |\n"
    } else {
        "| Forme | Pourquoi |\n| --- | --- |\n"
    });
    for g in gaps.iter().take(top) {
        let why = g.why.replace('|', "\\|");
        if weighted {
            let _ = writeln!(
                out,
                "| `{}` | {} | {:.3} | {why} |",
                g.id, g.count, g.share_pct
            );
        } else {
            let _ = writeln!(out, "| `{}` | {why} |", g.id);
        }
    }
    if gaps.len() > top {
        let _ = writeln!(
            out,
            "\n… et {} autres (`catalogue.json`, `gaps`).",
            gaps.len() - top
        );
    }
    out.push('\n');
}

pub fn markdown(c: &Catalogue, top: usize) -> String {
    let s = &c.summary;
    let weighted = !s["usage"].is_null();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# Catalogue des instructions RDNA 2 et couverture de VIper\n"
    );
    let _ = writeln!(
        out,
        "Engendré par `viper-lab verify catalog` ({}). Spécification : {} ({}, publiée le {}, schéma {}), {} ; {}.\n",
        c.schema,
        c.spec["architecture"].as_str().unwrap_or(""),
        c.spec["file"].as_str().unwrap_or(""),
        c.spec["release_date"].as_str().unwrap_or(""),
        c.spec["schema_version"].as_str().unwrap_or(""),
        c.spec["copyright"].as_str().unwrap_or(""),
        c.spec["license"].as_str().unwrap_or("")
    );
    let _ = writeln!(
        out,
        "{} formes de {} instructions.",
        s["forms"], s["instructions"]
    );
    if weighted {
        let u = &s["usage"];
        let _ = writeln!(
            out,
            " Pondération : `{}`, {} instructions statiques, dont {} ({:.2} %) rapportées à une forme de la spécification.",
            u["file"].as_str().unwrap_or(""),
            u["instructions"],
            u["matched"],
            u["matched_pct"].as_f64().unwrap_or(0.0)
        );
        if let Some(source) = u["source"].as_str() {
            let _ = writeln!(out, " Source du recensement : {source}.");
        }
        if !u["extensions_counted"].as_bool().unwrap_or(false) {
            out.push_str(" Le recensement ne sépare pas SDWA et DPP : leurs occurrences sont comptées à la forme simple.\n");
        }
    }
    out.push_str("\n## Niveaux de confiance\n\nUne forme peut tenir plusieurs niveaux ; aucun n'est fondu dans un pourcentage.\n\n");
    out.push_str(
        "| Niveau | Formes | Instructions | Occurrences |\n| --- | ---: | ---: | ---: |\n",
    );
    for (id, label) in LEVELS {
        let l = &s["levels"][id];
        let _ = writeln!(
            out,
            "| {label} | {} | {} | {} |",
            l["forms"], l["instructions"], l["occurrences"]
        );
    }
    let _ = writeln!(out, "\nFormes sans aucun niveau : {}.\n", s["no_level"]);
    out.push_str("## Couches\n\n| Couche | Résultat |\n| --- | --- |\n");
    for (layer, key) in [
        ("Décodeur (contre la spécification)", "decoded"),
        ("Traducteur (sonde)", "lowered"),
        ("IR (effets)", "ir"),
        ("Interpréteur console", "console_interpreter"),
        ("SMT", "smt"),
    ] {
        let _ = writeln!(out, "| {layer} | {} |", compact(&s[key]));
    }
    let _ = writeln!(out, "| Table `vir` | {} formes |", s["vir_table"]);
    let _ = writeln!(out, "| Fuzzer | {} formes engendrées |", s["fuzzer"]);
    let _ = writeln!(
        out,
        "| Sondes matérielles conçues | {} formes |\n",
        s["hardware_probes_designed"]
    );
    for (key, title) in GAPS {
        let _ = writeln!(out, "## {title}\n");
        gap_table(
            &mut out,
            c.gaps.get(key).map_or(&[][..], Vec::as_slice),
            top,
            weighted,
        );
    }
    out.push_str("## Opcodes que le décodeur nomme et que RDNA 2 ne définit pas\n\n");
    out.push_str("| Classe | Opcode | Nom du décodeur | Nom RDNA 1 | Occurrences |\n| --- | ---: | --- | --- | ---: |\n");
    let mut only = c.decoder_only.clone();
    only.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| (&a.class, a.opcode).cmp(&(&b.class, b.opcode)))
    });
    for d in &only {
        let _ = writeln!(
            out,
            "| {} | {:#x} | `{}` | {} | {} |",
            d.class,
            d.opcode,
            d.name,
            d.rdna1
                .as_deref()
                .map_or("-".to_owned(), |n| format!("`{n}`")),
            d.count
        );
    }
    out
}

fn compact(v: &serde_json::Value) -> String {
    match v.as_object() {
        Some(m) => m
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect::<Vec<_>>()
            .join(", "),
        None => v.to_string(),
    }
}
