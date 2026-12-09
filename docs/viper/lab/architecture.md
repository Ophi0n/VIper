# Architecture du laboratoire

Décisions d'architecture de la phase « laboratoire autonome ». Elles s'appuient sur l'audit ([audit.md](audit.md)), les mesures du workflow ([mesures-workflow.md](mesures-workflow.md)) et les recherches ([recherche-mesure.md](recherche-mesure.md), [recherche-compilateurs.md](recherche-compilateurs.md), [recherche-autotuning.md](recherche-autotuning.md), [recherche-capture-rejeu.md](recherche-capture-rejeu.md), [recherche-gpu.md](recherche-gpu.md)).

## Principe

On étend les outils existants. Une seule nouvelle bibliothèque, `crates/viper-record`, porte ce que tous partagent : les formats d'enregistrement, les statistiques, les comparaisons, l'historique et les plans d'expérience. Tout ce qui décide (générer, planifier, comparer, classer) est portable et testé sur Mac. Tout ce qui exécute sur le matériel (D3D12, RGA, jeu) est un exécutoire Windows mince qui écrit les mêmes enregistrements.

| Rôle | Où | Portable |
|---|---|---|
| Formats, statistiques, plans, historique | `crates/viper-record` (nouveau) | oui |
| Orchestrateur, rapports, tableau de bord, autotuning | `apps/viper-lab` (sous-commandes `results`, `plan`, `tune`) | oui |
| Microbenchmarks CPU | `crates/*/benches/` (Criterion), Gungraun en CI Linux | oui sauf `larp-gpu` |
| Laboratoire GPU (exécutoire) | `apps/viper-probe` (sous-commande `experiment`) | générateurs oui, D3D12 non |
| Preuves SMT | `crates/larp-shader/vir/smt*` (tests), z3 externe | oui |
| Fuzzing | `crates/larp-shader/difftest/` | oui |
| Capture et rejeu | défini après la recherche capture/rejeu | format oui, capture non |

## Formats (schéma 1)

JSON, une ligne par enregistrement (JSON Lines), champ `schema` obligatoire. Un lecteur refuse un schéma inconnu au lieu de le deviner.

### Définition de benchmark — `viper.bench/1`

```json
{
  "schema": "viper.bench/1",
  "id": "cpu.shader.translate",
  "version": 1,
  "description": "Traduction complète d'un programme synthétique",
  "kind": "cpu | gpu | offline | game",
  "metric": { "name": "time_per_op", "unit": "ns", "better": "lower", "mode": "latency | throughput" },
  "ops_per_iteration": 1,
  "params": { "size": [64, 512, 4096], "threads": [1, 4, 8] },
  "protocol": { "warmup_s": 1.0, "processes": 5, "samples_per_process": 50, "order": "random" },
  "threshold_pct": 2.0,
  "floor": 0.5,
  "asm_hash": null
}
```

`version` change dès que la charge mesurée change ; deux versions ne sont jamais fusionnées. `floor` est un plancher de plausibilité : un résultat en dessous est marqué suspect. `threshold_pct` est le seuil pratique δ en dessous duquel une différence est déclarée équivalente.

### Résultat — `viper.run/1`

Un enregistrement par (instance de benchmark, variante, processus).

| Champ | Contenu |
|---|---|
| `run_id` | empreinte du contenu, sert à dédupliquer |
| `plan` | `{ id, seed, position }` si le résultat vient d'un plan |
| `bench` | `{ id, version, params }` |
| `variant` | `{ name, settings }` : stratégie de traduction, variables `LARP_*`, options |
| `provenance` | commit, arbre propre ou non, empreinte du binaire, outil et sa version, ligne de commande, début, durée |
| `host` | CPU, cœurs, mémoire, GPU, pilote, système et build |
| `toolchain` | rustc, dxc, RGA, amdxc quand ils servent |
| `conditions` | horloges, alimentation, cache chaud ou froid, pipelines en compilation, etc. |
| `status` | `ok`, `failed`, `refused`, `skipped`, `timeout`, `invalidated`, avec `reason` |
| `unit`, `samples` | mesures brutes individuelles |
| `counters` | compteurs déterministes ou matériels éventuels |
| `summary` | n, min, médiane, moyenne, MAD, IC 95 % de la médiane, autocorrélation de rang 1 |

L'empreinte d'environnement (`host`, `toolchain`, clés retenues de `conditions`) sépare les historiques : deux empreintes différentes ne sont jamais fusionnées dans une même série.

### Comparaison — `viper.comparison/1`

Référence et candidat (variante ou commit), rapport B/A avec IC 95 %, test employé et sa valeur p, effectifs, verdict `improved`, `regressed`, `equivalent` ou `inconclusive` jugé contre δ. Un verdict ne sort jamais d'une seule exécution.

## Statistiques retenues

Médiane et MAD par processus ; rapport B/A avec IC par bootstrap hiérarchique (processus puis échantillons) ; intervalle de Student sur les log-rapports appariés quand il y a moins de dix manches ; Wilcoxon signé exact pour les plans appariés, Mann-Whitney sinon ; estimateur de Hodges-Lehmann ; calibration A/A obligatoire avant qu'un benchmark serve à décider ; détection de ruptures sur l'historique par E-Divisive avec test de permutation. Générateur pseudo-aléatoire déterministe et graine enregistrée partout.

## Plans d'expérience

Un plan est une liste de tâches (instance, variante, répétition) dans un ordre tiré au hasard à l'intérieur de chaque manche, avec sa graine. L'exécution note chaque tâche terminée ; une campagne interrompue reprend en sautant les tâches faites. Les campagnes en jeu suivent le même modèle : au moins six manches appariées, ordre aléatoire dans la manche, la partie entière comme unité.

## Ce qui ne sert jamais de verdict

Les temps mesurés sur Mac ou sur WARP, les temps des runners GitHub partagés, et les métriques statiques (instructions DXIL, VGPR, divergence) : ils filtrent ou classent des candidats, ils ne prouvent pas un gain. Sur les runners partagés, seuls les compteurs déterministes (instructions sous Gungraun, statistiques de compilation) sont suivis.

## Statut de chaque outil

Chaque outil porte un statut explicite : implémenté ; testé sur Mac ; compilé pour Windows ; testé en CI Windows ou sur WARP ; en attente de validation sur la RX 6700 XT.
