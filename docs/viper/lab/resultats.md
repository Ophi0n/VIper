# Résultats : formats, statistiques et historique

Ce document décrit `crates/viper-record` et la famille de sous-commandes `viper-lab results`, écrits sur la branche `viper/autolab-record`. Il suit les décisions de [architecture.md](architecture.md) et les méthodes de [recherche-mesure.md](recherche-mesure.md). Tout a été écrit et testé sur le Mac du développement : aucun chiffre de ce document n'est un temps mesuré sur la machine du propriétaire, et aucun temps du Mac n'y figure.

## Ce que fait chaque morceau

`viper-record` est une bibliothèque portable, sans dépendance Windows hors de la lecture de la mémoire installée. Elle porte les formats d'enregistrement, un magasin JSON Lines, la détection de l'hôte et l'empreinte d'environnement, les statistiques, les comparaisons, la détection de ruptures et les plans d'expérience. Ses dépendances : `serde` (avec `derive`) et `serde_json` (avec `float_roundtrip`, pour qu'un flottant relu soit le flottant écrit et que l'empreinte d'un enregistrement survive à un aller-retour), toutes deux ajoutées à `[workspace.dependencies]` ; `blake3`, `anyhow` et, sous Windows seulement, `windows-sys`, déjà présents dans l'espace de travail. Rien d'autre n'a été téléchargé.

`viper-lab results` est construit dessus :

| Commande | Rôle |
|---|---|
| `results import criterion <dossier>` | les `new/benchmark.json` et `new/sample.json` de Criterion en enregistrements `viper.run/1` |
| `results import bench <dossier>` | les dossiers de passe de `Run-Bench.ps1` (`run.json` et `play.log`) en enregistrements |
| `results import cardtimes <fichier>` | le `cardtimes.json` de `viper-lab cardtimes` en enregistrements, un par programme |
| `results compare <magasins> --reference A --candidate B [--by commit]` | comparaisons par instance de benchmark et par environnement, enregistrements `viper.comparison/1` et tableau |
| `results history <magasins>` | séries par instance, variante et empreinte, avec leurs ruptures |
| `results report <magasins> [--factors report.json]` | classement des composants les plus coûteux, en Markdown, JSON et CSV |
| `results dashboard <magasins> --out dashboard.html` | une page HTML autonome de courbes |
| `results plan <spec>`, `results plan status`, `results plan mark` | plans d'expérience et leur journal |

Un magasin est un fichier `.jsonl` ou un dossier qui en contient (lus récursivement). Toutes les commandes acceptent plusieurs magasins.

## Formats

Chaque ligne est un objet JSON dont le champ `schema` est lu en premier. Un schéma inconnu est refusé avec le numéro de ligne ; il n'est jamais deviné. À l'intérieur d'un schéma connu, un champ inconnu est ignoré, pour qu'un champ puisse s'ajouter sans changer de schéma (principe de Google Benchmark repris par la recherche, section 8.1). Une ligne illisible est signalée (`not read: fichier:ligne: raison`) et jamais abandonnée en silence.

**`viper.bench/1`** suit l'exemple de l'architecture champ pour champ : `id`, `version`, `description`, `kind` (`cpu`, `gpu`, `offline`, `game`), `metric` (`name`, `unit`, `better`, `mode` facultatif), `ops_per_iteration`, `params`, `protocol`, `threshold_pct` (δ, 2 par défaut), `floor`, `asm_hash`. Deux définitions d'un même `id@version` qui diffèrent sont signalées comme un problème : un benchmark modifié prend une nouvelle version.

**`viper.run/1`** contient les groupes de l'architecture : `run_id`, `plan`, `bench` (`id`, `version`, `params`), `variant` (`name`, `settings`), `provenance` (`commit`, `dirty`, `binary`, `tool`, `tool_version`, `command`, `started`, `duration_s`, `source`), `host`, `toolchain`, `conditions`, `status` et `reason`, `unit`, `samples`, `counters`, `summary` (`n`, `median`, `min`, `mean`, `mad`, `p5`, `p95`, `ci95_median`, `lag1`). `run_id` est formé des 16 premiers chiffres hexadécimaux du BLAKE3 de l'enregistrement sérialisé avec un `run_id` vide : réimporter le même fichier donne le même identifiant, et le magasin ne le compte qu'une fois.

**`viper.comparison/1`** : `comparison_id` (même principe), `bench`, `fingerprint`, `unit`, `better`, `by` (`variant` ou `commit`), `reference` et `candidate` (`label`, `runs`, `median`), `design` (`paired` ou `unpaired`), `ratio` (`estimate`, `low`, `high`, `level`, `method`), `test` (`name`, `statistic`, `p_value`, `exact`), `shift` (Hodges-Lehmann, dans l'unité), `threshold_pct`, `verdict`, `reason`, `seed`.

**`viper.plan/1`** et **`viper.task/1`** sont deux schémas de plus, pour les plans et leur journal (voir plus bas).

Écarts par rapport à l'architecture, tous des ajouts :

- `plan` porte aussi `round` : c'est par la manche que deux passes s'apparient ;
- `host` distingue `cores` (cœurs physiques) et `threads` (processeurs logiques accessibles au processus), et ajoute `os_build`, `arch` et `memory_bytes` ;
- `samples` peut être vide quand le fichier importé ne garde qu'un résumé (`cardtimes.json`) ; le résumé tient alors lieu d'échantillons et ses champs inconnus restent absents ;
- `summary` ajoute `p5` et `p95` ;
- la sous-commande `plan` est rangée sous `results` (l'architecture la place à côté) : une seule entrée dans `main.rs`, pour ne pas se heurter aux agents qui travaillent en parallèle sur ce fichier. La déplacer est une affaire de quelques lignes.

### Empreinte d'environnement

L'empreinte est le BLAKE3 de `host`, `toolchain` et des clés `cache`, `pipelines`, `power`, `clocks`, `settings` et `output` de `conditions`. `output` vaut `differs` dans l'enregistrement d'un rejeu chronométré dont la sortie diffère de la capture (`viper-probe replay --time-differing`, [autolab.md](autolab.md)) : il n'entre jamais dans une série ni une comparaison avec les passes qui la gardent. Les autres conditions (notes, température, nombre de pipelines en file) sont gardées mais ne séparent pas. Deux passes d'empreintes différentes ne sont jamais dans une même série ni dans une même comparaison ; deux versions d'un benchmark non plus, puisque l'instance (`id@version` et paramètres) fait partie de la clé.

La détection de l'hôte ne demande aucune dépendance nouvelle : système et architecture partout ; sous macOS, `sysctl` (`machdep.cpu.brand_string`, `hw.physicalcpu`, `hw.memsize`) et `sw_vers` ; sous Linux, `/proc/cpuinfo`, `/proc/meminfo` et `/proc/sys/kernel/osrelease` ; sous Windows, l'instruction CPUID pour le nom du processeur, `GlobalMemoryStatusEx` pour la mémoire et `cmd /c ver` pour le build. Le nombre de cœurs physiques n'est pas lu sous Windows ni sous Linux, et la carte graphique et son pilote ne sont lus nulle part : l'appelant les donne par `--host gpu=...`, `--host driver=...`, `--host cores=6`. Chaque champ se remplace de la même façon, et `--no-host-detect` part d'un hôte vide pour des résultats faits sur une autre machine.

## Importations

**Criterion.** Chaque dossier `new/` qui contient `benchmark.json` et `sample.json` donne une passe `cpu.<group_id>`, avec les paramètres `function` et `value` quand Criterion les donne. Les échantillons sont `times[i] / iters[i]` en nanosecondes ; `counters` garde le total des itérations et le débit déclaré. Les dossiers `base/` et `change/` ne sont pas lus. Aucune définition de benchmark n'est écrite : elle revient à l'auteur du benchmark (forme, plancher, δ). Sans définition, la comparaison suppose « plus bas est mieux » et δ = 2 %.

**Scripts de banc.** Chaque dossier qui contient `run.json` est une passe. `play.log` est lu par le même code que `viper-lab cardtimes` (rapports de cinq secondes gardés à partir de `--min-draws`, 2 000 par défaut). Une passe donne un enregistrement par grandeur du rapport (`game.fps`, `game.frame_ms`, `game.preparing_ms`, `game.copies_ms`, `game.copies_mb`, `game.draws`, `game.present_median_ms`, `game.present_p95_ms`, `game.present_p99_ms`, `game.present_longest_ms`, `game.card.graphics_ms`, `game.card.compute_ms`), un par programme (`game.card.program`, paramètre `program`), un par travail propre de la couche (`game.card.zone`, paramètre `zone`) et un par intervalle entre listes (`game.card.between_lists`). Les intervalles entre listes sont séparés parce qu'ils ne sont pas du travail : ils sont hors des sommes des files et leurs sous-parties sont imbriquées dans le tout. Le côté (`A`, `B`) devient la variante, avec `env` et `package` dans ses réglages ; le libellé devient l'identifiant du plan et le numéro de passe sa manche, ce qui apparie A-n et B-n ; la graine (`seed`) et la place dans la manche (`position`) que `Run-Bench.ps1` écrit dans `run.json` deviennent `plan.seed` et `plan.position` (`b9928c9`). `larpSha256` va dans `provenance.binary`, `started` dans `provenance.started`. Le nombre de pipelines en cours de création est lu sur chaque ligne d'image gardée (`(N being made)`) : au-delà de `--max-being-made` (0 par défaut), la passe est marquée `refused` avec `pipelines=backlog`, conformément à la règle 2 de la section 5.4 de la recherche. Une passe sans aucun rapport gardé donne un enregistrement `failed`. Les échantillons sont les valeurs des rapports de cinq secondes : ils sont autocorrélés, et `summary.lag1` le montre. `summary.csv` n'est pas importé, puisqu'il se déduit des passes.

**`cardtimes.json`.** Chaque entrée de `logs` est une passe ; l'entrée `all` est ignorée. Les grandeurs, programmes, travaux et intervalles prennent les mêmes identifiants que ci-dessus, avec le résumé du fichier (`samples`, `median`, `mean`, `p5`, `p95`) et sans échantillons. Une condition `pipelines=backlog` donnée à l'importation marque les passes `refused`, comme pour les scripts.

Les importations écrivent aussi les définitions `viper.bench/1` des identifiants `game.*` (δ = 3 %, la valeur par défaut de la section 8.5 de la recherche). Une réimportation n'ajoute rien de ce que le magasin contient déjà.

## Statistiques et hypothèses

L'unité expérimentale est la passe : un processus de benchmark ou un lancement du jeu. Sa médiane la représente dans les tests et dans l'historique. Les échantillons d'une passe ne servent qu'à la résumer et, dans le bootstrap hiérarchique, à faire varier ce résumé.

| Calcul | Méthode | Hypothèses et limites |
|---|---|---|
| Résumé d'une passe | médiane, MAD non normalisée (multiplier par 1,4826 pour un écart type de loi normale), quantiles de type 7 (celui de R et de `Summarize-Bench.ps1`) | aucune |
| IC de la médiane d'une passe | rangs de Le Boudec, ⌊(n − z√n)/2⌋ et ⌈1 + (n + z√n)/2⌉, au-delà de 5 échantillons | échantillons indépendants : faux pour des rapports successifs du jeu, d'où `lag1` |
| Autocorrélation | ρ₁ dans le résumé ; taille effective n / (1 + 2 Σ ρₖ), somme arrêtée au premier ρₖ non positif, dans la bibliothèque | série stationnaire |
| B/A, plan apparié de moins de 10 manches | exp de la moyenne des ln(Bᵢ/Aᵢ), intervalle de Student à n − 1 degrés de liberté | log-rapports indépendants d'une manche à l'autre et à peu près normaux |
| B/A, plan apparié de 10 manches ou plus | bootstrap percentile de la moyenne des log-rapports | manches échangeables |
| B/A, plan non apparié | rapport des moyennes des médianes de passe ; bootstrap hiérarchique (passes tirées avec remise, puis échantillons dans chaque passe), percentile, 10 000 tirages par défaut | passes échangeables ; avec trois passes ou moins, l'intervalle est grossier et trop étroit |
| Test apparié | Wilcoxon signé exact jusqu'à 50 différences non nulles, loi normale avec correction des ex aequo et de continuité au-delà ; différences nulles retirées | différences symétriques sous l'hypothèse nulle |
| Test non apparié | Mann-Whitney exact jusqu'à 40 valeurs en tout, loi normale avec correction des ex aequo et de continuité au-delà | sous l'hypothèse nulle, les deux côtés ont la même loi |
| Décalage | Hodges-Lehmann, médiane des différences B − A | même forme des deux côtés |
| Verdict | règle de la section 8.6 de la recherche contre δ (définition du benchmark, sinon 2 %, ou `--threshold-pct`) | le verdict n'utilise que l'intervalle ; la valeur p est enregistrée pour information |
| Ruptures | E-Divisive means (Matteson et James, α = 1, deuxième borne fixée à la fin du segment), test de permutation dans chaque segment, p = (k + 1)/(R + 1) | points échangeables sous l'hypothèse nulle : une série autocorrélée donne plus de fausses ruptures |

Les tests exacts comptent la loi sur les rangs tels qu'ils sont, ex aequo compris (rangs moyens doublés pour rester entiers) : c'est la loi exacte conditionnelle aux ex aequo, là où R et SciPy passent à la loi normale. Sans ex aequo, les résultats sont ceux de R.

Un appariement se fait par (plan, manche) : chaque manche qui a une passe de chaque côté donne une paire ; les passes sans partenaire sont écartées et le champ `reason` le dit. Il faut deux paires au moins, sinon la comparaison est non appariée. Un verdict demande deux passes de chaque côté ; en dessous, il vaut `inconclusive` avec sa raison. `inconclusive` ne veut jamais dire « pas de différence ».

Tous les tirages aléatoires (bootstrap, permutations, ordre des plans) viennent de SplitMix64 avec une graine enregistrée dans le résultat : les mêmes magasins et la même graine donnent les mêmes octets.

### Valeurs de référence vérifiées par les tests

Les tests de `viper-record` comparent les fonctions à des valeurs publiées ou calculées à la main :

- loi normale et loi de Student : valeurs des tables (z₀,₉₇₅ = 1,959964 ; t₀,₉₇₅ à 1, 2, 5, 9 et 30 degrés de liberté ; t₀,₉₅ à 10) ;
- Wilcoxon signé : l'exemple de la documentation de R (Hollander et Wolfe, V = 40, p unilatéral 0,01953) ; la table pour 10 paires (W+ ≤ 8 : 25 cas sur 1 024) ; les plus petites valeurs p de 5, 6 et 8 manches (2/32, 2/64, 2/256) ; un cas de 55 différences avec ex aequo calculé à la main ;
- Mann-Whitney : l'exemple de R (W = 35, p unilatéral 0,1272), celui de SciPy (U = 17, p = 1/9), les plus petites valeurs p de 3, 4 et 5 passes par côté (2/20, 2/70, 2/252), un cas de 50 valeurs avec ex aequo calculé à la main, un cas exact avec ex aequo compté à la main ;
- Student sur log-rapports, MAD, quantiles, IC de la médiane, autocorrélation : calculs à la main ; la taille effective d'une série AR(1) de ρ = 0,9 à 25 % près de n(1 − ρ)/(1 + ρ) ;
- SplitMix64 : les cinq premières sorties de la graine 1 234 567 du programme de référence ;
- déterminisme : même graine, même intervalle, mêmes ruptures, même plan, même page.

### Taux de fausses ruptures mesuré

Mesuré sur le Mac par `cargo test -p viper-record -- --nocapture changepoint` (le résultat ne dépend que des graines, pas de la machine) :

- bruit stationnaire N(0, 1), 40 points, 300 séries, seuil 0,05, 199 permutations, au moins 3 points par segment : **19 séries sur 300 ont au moins une rupture, soit 6,3 %** (écart type binomial d'environ 1,4 point ; compatible avec les 5 % attendus d'un test de permutation) ;
- décalage injecté de 2 σ au milieu de 60 points, 100 séries : **96 séries sur 100** ont une rupture à 3 points ou moins de l'endroit injecté.

La recherche recommandait la variante de Hunter (test t, déterministe) ; la consigne de cette tâche demandait le test de permutation. Il est ici déterministe par sa graine enregistrée, ce qui règle le défaut qui avait fait choisir le test t à Hunter. Une rupture reste une hypothèse à confirmer par un A/B dédié.

## Rapport et tableau de bord

`results report` regroupe les passes par environnement et par variante (toutes sauf `failed` ; les passes `refused` sont montrées avec leur raison en tête du groupe, pour ne jamais être prises pour comparables). Le coût d'un composant est la médiane, sur les passes, de la médiane de chaque passe : c'est une mesure. La part de l'image divise ce temps de carte par le temps d'image médian du même groupe : les deux sont mesurés, le rapport est approximatif puisque la carte travaille sur plusieurs images à la fois. Avec `--factors report.json` (le rapport de `viper-lab report`), chaque programme reçoit une **estimation** d'économie : coût × (1 − 1/facteur), le facteur étant le rapport d'instructions hôte sur console (`basis isa`) ou, à défaut de listage hôte, le rapport DXIL sur console (`basis dxil`, un substitut, le DXIL n'étant pas du code machine). L'hypothèse — le temps suivrait le nombre d'instructions — est écrite dans le Markdown, le JSON (`estimates`) et le nom de la colonne `saving_estimate` du CSV ; l'estimation n'est jamais présentée comme une mesure.

`results dashboard` écrit une seule page HTML : style en ligne, courbes SVG en ligne, ni script ni ressource externe. Une section par environnement, un graphique par série : les points, la médiane de chaque segment entre ruptures en gris, les ruptures marquées avec leur variation, la valeur de chaque point au survol (élément `title` du SVG) et dans un tableau dépliable. Le thème sombre suit le réglage du système. Les mêmes magasins donnent la même page, octet pour octet.

## Plans d'expérience

Un plan se fait à partir d'une petite spécification JSON :

```json
{
  "id": "loop-exit-2026-12",
  "kind": "game",
  "rounds": 8,
  "instances": [{"id": "game.frame_ms", "version": 1, "params": {"scene": "ville"}}],
  "variants": [
    {"name": "A", "settings": {"package": "C:\\larp-dev"}},
    {"name": "B", "settings": {"package": "C:\\larp-dev", "env": {"LARP_LOOP_EXIT": "0"}}}
  ]
}
```

`viper-lab results plan spec.json --out plan.json` écrit le plan (`viper.plan/1`) : les tâches (instance × variante × manche) numérotées dans l'ordre d'exécution, chaque manche contenant chaque cellule une fois dans un ordre tiré au hasard, et la graine (celle de la spécification, sinon `--seed`, sinon l'horloge ; elle est enregistrée dans tous les cas). Un plan existant n'est jamais écrasé. Un plan `game` exige deux variantes et six manches au moins (avec cinq manches, le plus petit p d'un Wilcoxon signé exact est 0,0625) ; la passe entière est l'unité.

`results plan mark plan.json <position> [--status ok|failed|refused|skipped|timeout|invalidated] [--run-id] [--reason]` ajoute une ligne `viper.task/1` au journal `plan.journal.jsonl`, à côté du plan. `results plan status plan.json` donne les tâches faites, les tâches restantes et la suivante avec ses réglages. Une tâche `ok` ou `skipped` est terminée ; une tâche `failed`, `refused`, `timeout` ou `invalidated` reste à refaire. Une campagne interrompue reprend donc à la première tâche non terminée.

**`Run-Bench.ps1` tire lui-même l'ordre des manches** (`19b11be`) : dans chaque manche, A et B passent dans un ordre tiré d'une graine (`-Order random`, le défaut, `-Seed <entier>`), ou A puis B (`-Order fixed`) ; `-Sides A` ou `-Sides B` ne lance qu'un côté ; `-Runs` vaut 6 par défaut ; chaque `run.json` garde `run` (la manche), `position`, `order` et `seed`, que l'importation reporte (`b9928c9`). C'est le plan de la recherche (ordre tiré au hasard dans la manche, graine enregistrée), sans fichier `viper.plan/1` : le script ne lit pas les plans de `results plan` et ne marque pas leurs tâches. Pour qu'il les suive, il faudrait parcourir `tasks` (`ConvertFrom-Json` de PowerShell 5.1 lit le plan, `tasks` est déjà dans l'ordre, `variant` renvoie à `variants[].settings`), lancer pour chaque tâche le paquet et l'environnement de sa variante, écrire la passe dans `<variante>-<manche>` et appeler `results plan mark` à la fin de chaque passe. Les plans de `viper-lab tune plan` donnent donc des lignes `Run-Bench.ps1` à lancer telles quelles.

## Usage par Codex sous Windows

Dans PowerShell, à la racine du dépôt, après `cargo build --release -p viper-lab` :

```powershell
$lab = ".\target\release\viper-lab.exe"
$common = @('--commit', (git rev-parse HEAD), '--host', 'gpu=AMD Radeon RX 6700 XT',
            '--host', 'driver=32.0.21045.29003', '--host', 'cores=6',
            '--toolchain', 'rustc=1.98.1', '--toolchain', 'amdxc=8.18.10.0500')

# Microbenchmarks : un processus Criterion par passe, importé aussitôt (Criterion réécrit new/).
$crate = 'nom-de-la-crate'   # une crate qui a des benchmarks Criterion
foreach ($pass in 1..5) {
    cargo bench -p $crate
    & $lab results import criterion target\criterion --out lab\runs.jsonl --variant base @common
}

# Jeu : les dossiers de passe de Run-Bench.ps1, cache chaud déclaré.
& $lab results import bench bench\loop-exit --out lab\runs.jsonl --condition cache=warm @common

# Temps de carte d'une passe isolée.
& $lab results import cardtimes run\cardtimes.json --out lab\runs.jsonl --variant base --condition cache=warm @common

& $lab results compare lab --reference A --candidate B --out lab\comparisons.jsonl
& $lab results history lab --out lab\history
& $lab results report lab --factors run\report.json --out lab\report
& $lab results dashboard lab --out lab\dashboard.html
```

`--condition` doit dire ce que le script ne sait pas : `cache=warm` ou `cache=cold`, `power=...`, `clocks=...`, `settings=...`. Ces clés séparent les historiques. Une passe de Criterion n'est qu'un processus : pour qu'une comparaison ait un sens, il faut plusieurs processus par variante, de préférence dans l'ordre d'un plan ; Criterion écrase `new/` à chaque lancement, il faut donc importer après chaque processus. Le magasin `lab\` n'est pas du code : il reste sur la machine ou sur une branche de résultats, jamais dans le dépôt.

## La première campagne : ce qui est comparable

La branche `viper/results/2026-12-09-rx6700xt` a été lue (`git show`) sans être importée dans le dépôt. Son `05-cardtimes.json` s'importe : avec les champs d'hôte de `00-environment.md` donnés à la main (`--no-host-detect`) et `--condition cache=cold --condition pipelines=backlog`, l'importation donne 101 passes et 15 définitions, toutes les passes `refused` avec la raison « pipelines were being made during the measurement ». Le rapport en tire le classement attendu : `456f02b52910aabc.pixel` à 1,549 ms par image, `39f0e9aeb156a61c.compute` à 1,034 ms, puis les constructions de structures de lancer de rayons de la couche à 0,938 ms (valeurs du fichier, une seule passe).

| Résultat | Comparable à une campagne future ? | Pourquoi |
|---|---|---|
| Temps d'image, FPS, présentations, préparation (`05`) | non | cache vide au départ, 26 576 à 36 557 pipelines en file pendant les 46 rapports gardés, `LARP_CARD_TIMES` et F9 actifs, une seule passe, trajet non vérifié : aucune référence A/B possible ; empreinte `cache=cold, pipelines=backlog` distincte de toute campagne à cache chaud |
| Intervalles entre listes (`05`) | non | dépendent directement du travail du processeur, que la compilation des pipelines occupait |
| Temps de carte par programme (`05`) | pour orienter seulement | chronométrés par la carte et moins touchés que le temps d'image, mais une seule passe sans intervalle, sous compilation et sous instrumentation ; le classement sert à choisir quoi regarder, pas à mesurer un gain |
| Classement `06-ranking-base.csv` | non, c'est une estimation | score = temps de carte du rejeu ci-dessus × excès du rapport DXIL sur console |
| Comptes statiques ISA et DXIL (`04`, `06-offline`, `06-priority-table.csv`) | oui, s'ils sont refaits avec les mêmes entrées | mesures déterministes ; comparables à même commit du traducteur, même RGA (2.15.0.30), même `amdxc64.dll` (8.18.10.0500), même `--asic gfx1031` et même modèle d'hôte ; les JSON d'origine n'ont pas été gardés, seuls des CSV écrits par l'agent, que `results` n'importe pas |
| Microbenchmarks (`01`) | non | débit agrégé sur huit threads, un passage, sans répétition ni échauffement ni intervalle (recherche, section 0.1) ; pas d'échantillons bruts |
| Sondes, recensement, tests (`01` à `04`) | sans objet | résultats fonctionnels, pas des mesures de performance |

## Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | Validé sur la RX 6700 XT |
|---|---|---|---|---|---|
| Formats, lecteur strict, magasin JSON Lines | oui | oui | oui | oui (Linux et Windows, `a1be5eb`) | non |
| Détection de l'hôte | oui | oui (chemin macOS) | oui (chemin Windows jamais exécuté) | non | non |
| Empreinte d'environnement | oui | oui | oui | oui (Linux et Windows, `a1be5eb`) | non |
| Statistiques, tests de rang, rapports B/A, verdicts | oui | oui | oui | oui (Linux et Windows, `a1be5eb`) | non |
| E-Divisive avec permutations | oui | oui | oui | oui (Linux et Windows, `a1be5eb`) | non |
| Plans et journal | oui | oui | oui | oui (Linux et Windows, `a1be5eb`) | non |
| `results import criterion` | oui | oui (fixture synthétique) | oui | oui (Linux et Windows, `a1be5eb`) | non |
| `results import bench` | oui | oui (`scripts/bench/samples`, synthétique) | oui | oui (Linux et Windows, `a1be5eb`) | non |
| `results import cardtimes` | oui | oui (fixture synthétique ; vérifié à la main sur le JSON de la première campagne, non versionné) | oui | oui (Linux et Windows, `a1be5eb`) | non |
| `results compare`, `history`, `report`, `dashboard`, `plan` | oui | oui (données synthétiques ; page du tableau de bord regardée dans un navigateur) | oui | oui (Linux et Windows, `a1be5eb`) | non |
| `Run-Bench.ps1` : ordre tiré par graine dans la manche, un côté seul, `seed` et `position` dans `run.json` et dans les enregistrements | oui | non (pas de PowerShell sur le Mac) | sans objet | essai à blanc `-WhatIf` sur un faux paquet dans le job `windows` (`eee6c82`) : passage en cours | non |
| `Run-Bench.ps1` qui lit un fichier `viper.plan/1` | non | non | non | non | non |

Tests : 53 dans `viper-record`, 11 nouveaux dans `viper-lab` (71 réussis et 1 ignoré pour tout `viper-lab`), par `cargo test -p viper-record -p viper-lab` sur le Mac. Clippy ne signale rien dans ces deux crates. Le contrôle de types Windows (`cargo check -p viper-lab -p viper-record --tests --target x86_64-pc-windows-msvc`) passe sans avertissement. CI : le job `portable` teste `viper-record` et `viper-lab`, le job `windows` les lance par `cargo test --workspace` ; le premier passage de la branche du laboratoire (exécution archived, commit `a1be5eb`) a été vert en entier ; un second passage, sur la branche entièrement fusionnée, est en cours à la rédaction.
