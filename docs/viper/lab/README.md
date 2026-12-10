# Le laboratoire de VIper

Carte du laboratoire construit sur la branche `viper/autolab` (tête `d8f01c4` à la rédaction, 10 décembre 2026) : ce que fait chaque outil, sa commande, son statut, ce qui reste ouvert et l'ordre des travaux suivants. Les décisions d'architecture sont dans [architecture.md](architecture.md), l'état de départ dans [audit.md](audit.md). Chaque outil a son document ; celui-ci n'en reprend que l'essentiel et renvoie au détail.

**À lire avant tout chiffre.** Tout le laboratoire a été écrit et testé sur un Mac (Apple M3), sans Windows, sans carte AMD et sans fichiers du jeu. Aucun temps produit par le laboratoire n'est une mesure de la machine du propriétaire (RX 6700 XT, Ryzen 5 5600G) ; le seul chiffre du 5600G cité ici est l'ancien microbenchmark des samplers de la première campagne, relu plus bas. Les temps du Mac, de WARP et des runners de la CI servent à vérifier une mécanique ou à comparer des variantes entre elles sur la même machine ; ils ne prédisent rien du PC et ne servent jamais de verdict ([architecture.md](architecture.md), « Ce qui ne sert jamais de verdict »). Chaque nombre est marqué **mesuré** (avec la machine), **estimé** ou **hypothèse**. La première validation sur la carte est préparée dans [16-campagne-laboratoire.md](../16-campagne-laboratoire.md).

## Les documents

| Document | Contenu |
|---|---|
| [audit.md](audit.md) | L'outillage avant cette phase, ses défauts, les objectifs O1 à O7 |
| [architecture.md](architecture.md) | Principe, formats `viper.bench/1`, `viper.run/1`, `viper.comparison/1`, statistiques retenues, plans |
| [mesures-workflow.md](mesures-workflow.md) | Le cycle de développement mesuré sur le Mac, ses correctifs, le réexamen du microbenchmark des samplers |
| [resultats.md](resultats.md) | `crates/viper-record` et `viper-lab results` : formats, importations, statistiques, plans |
| [options.md](options.md) | Les options du traducteur comme valeur (`Options`, `with_options`) et la clé du cache |
| [microbenchmarks.md](microbenchmarks.md) | Le catalogue des microbenchmarks CPU, la vérification de l'assembleur, les commandes du PC |
| [laboratoire-gpu.md](laboratoire-gpu.md) | `viper-probe experiment` : session D3D12, modes, rondes, RGA, expériences L0 à L11 |
| [preuves-smt.md](preuves-smt.md) | Preuves SMT des règles, des gardes du produit legacy, validation de traduction, uniformité |
| [fuzzing.md](fuzzing.md) | Compte de campagne, couverture, générateurs (dont l'essaim), tests métamorphiques |
| [capture-niveau-a.md](capture-niveau-a.md) | Capture d'un dispatch en jeu et son rejeu sous d'autres traductions |
| [capture-niveau-c.md](capture-niveau-c.md) | Preuve de concept du niveau C, mesure à blanc, protocole du niveau B |
| [autotuning.md](autotuning.md) | `viper-lab tune` : espace, fidélités L0 à L3, stratégies, plan de mesure en jeu |
| [autolab.md](autolab.md) | `viper-lab autolab` : variantes exactes d'un dispatch capturé, rejeu chronométré avec jumeau A/A, gagnants choisis sur les seuls temps mesurés, `LARP_PROGRAM_OPTIONS`, vérification en jeu |
| [recherche-mesure.md](recherche-mesure.md), [recherche-gpu.md](recherche-gpu.md), [recherche-compilateurs.md](recherche-compilateurs.md), [recherche-autotuning.md](recherche-autotuning.md), [recherche-capture-rejeu.md](recherche-capture-rejeu.md) | Les cinq recherches sourcées (synthèse en fin de document) |

## La boucle

Le laboratoire sert une boucle unique. Chaque étape a ses outils ; une étape qui n'a pas d'outil se fait à la main et le tableau le dit.

| Étape | Question | Outils | Document |
|---|---|---|---|
| Observer | Où part le temps, et quel code tourne ? | `viper-lab cardtimes` (journal `LARP_CARD_TIMES`), `viper-lab console --opcodes` et `--legacy-constants`, `viper-census`, mesure à blanc `LARP_TRACE_DRYRUN`, `viper-lab results report` et `history` | [06](../06-laboratoire.md), [capture-niveau-c.md](capture-niveau-c.md), [resultats.md](resultats.md) |
| Hypothèse | Qu'est-ce qui pourrait gagner, et à quelle condition ? | les recherches, le [journal des pistes](../09-journal-des-pistes.md), les contre-exemples SMT, les constats du fuzzer | ce document, section « Synthèse des recherches » |
| Variantes | Quelles traductions ou quels réglages comparer ? | commutateurs du traducteur en valeur (`Options`), stratégies de `viper-lab translate`, `viper-lab tune space`, axes des expériences GPU, `viper-probe replay --translate` / `--dxil` | [options.md](options.md), [autotuning.md](autotuning.md) |
| Vérification | La variante calcule-t-elle la même chose ? | banc différentiel, fuzzer et tests métamorphiques, preuves SMT, validation contre la référence CPU de `viper-probe experiment`, verdicts bit à bit du rejeu de niveau A | [fuzzing.md](fuzzing.md), [preuves-smt.md](preuves-smt.md), [capture-niveau-a.md](capture-niveau-a.md) |
| Compilation | Que fait le pilote du DXIL ? | `viper-lab backend rga`, `viper-lab tune` à L2, `viper-probe experiment --rga` (règles sur l'ISA) | [laboratoire-gpu.md](laboratoire-gpu.md), [autotuning.md](autotuning.md) |
| Mesure | Combien cela coûte-t-il ? | `viper-probe experiment` (horodatages D3D12), Criterion et Gungraun, `Run-Bench.ps1` en jeu | [laboratoire-gpu.md](laboratoire-gpu.md), [microbenchmarks.md](microbenchmarks.md), [06](../06-laboratoire.md) |
| Sélection | La différence dépasse-t-elle le bruit et le seuil δ ? | `viper-lab results compare` (verdict à quatre états), `tune report` (front de Pareto et marge), `tune plan` | [resultats.md](resultats.md), [autotuning.md](autotuning.md) |
| Apprentissage | Qu'en retenir pour la suite ? | `results history` (ruptures par E-Divisive), `results dashboard`, `tune replay` (quelle stratégie de recherche garder), `tune import`, le journal des pistes | [resultats.md](resultats.md), [09](../09-journal-des-pistes.md) |

## Ce que la phase a établi

- **Le chiffre des samplers était mal lu.** Le « 121,7 → 0,4 ns » mesuré sur le 5600G à la première campagne divisait le temps mural par threads × appels, et son dispositif retirait les coûts réels : aucune lecture de l'enregistrement, 16 emplacements tenant en L1, jamais écrits, aucune contention sur le chemin rapide. Par thread et par appel, les mêmes données donnent environ 974 → 3,2 ns (**estimé**). Les chiffres du Mac (22 → 2 ns, 672 → 1,7 ns) venaient d'un programme non versionné qui divisait par les appels seulement. Un modèle sain, par appel et par thread, existe maintenant (`crates/viper-bench`, `scripts/bench/sampler_stands.rs`). **Le gain en jeu reste non mesuré** ; seule une A/B en jeu `LARP_OPT_SAMPLER_STANDS=0` contre `1` peut trancher ([mesures-workflow.md](mesures-workflow.md), section 10).
- **Un défaut réel, antérieur au laboratoire, a été trouvé et corrigé.** `read_words` (`crates/larp-gpu/src/descriptor.rs`) devait lire les 16 premiers octets d'un enregistrement de descripteur en un seul chargement ; rustc abaissait la lecture volatile d'un `__m128i` en `load volatile i128`, que x86-64 exécute en deux chargements de 8 octets, si bien qu'une écriture de 32 octets du titre pouvait tomber entre les deux (enregistrement déchiré). Correctif `9f7cd57` : un `movdqa` en assembleur en ligne, vérifié dans l'assembleur release Windows x86-64 de `larp-gpu` (13 sites inlinés). **Jamais exécuté sous Windows.**
- **Constat SMT laissé ouvert.** Le raccourci du produit legacy par une constante accepte une constante dénormale (les entiers en ligne 1 à 64 sont des flottants dénormaux). Sous le MODE du titre et sur un hôte qui vide les dénormaux, il donne −0 ou NaN là où la console donne +0, **seulement si** la console teste le zéro après avoir vidé ses entrées, ce que seul l'émulateur `rocjitsu` d'AMD affirme. Un test ignoré documente le cas ; pas de correctif tant que le comportement de la console n'est pas connu. `viper-lab console --legacy-constants` compte combien de programmes du titre sont concernés ([preuves-smt.md](preuves-smt.md), section 6).
- **Constat du fuzzer.** Le traducteur écrit −x sous la forme `-0 - x`, qui ne retourne pas le signe d'un NaN comme la console le fait. Classé liberté de l'hôte ; un correctif serait un `xor` entier dans `src/` ([fuzzing.md](fuzzing.md), section 9).
- **Puissance statistique.** Avec trois passes par côté, un test de rang exact ne peut jamais conclure (p minimal 0,10). Une A/B en jeu demande au moins six manches appariées (huit à dix recommandées), dans un ordre tiré au hasard dans chaque manche ; un effet de moins de 3 à 5 % n'est pas mesurable en jeu ([recherche-mesure.md](recherche-mesure.md), sections 0.2, 5.5 et 8.5).
- **Cycle de développement.** `cargo tfast` (environ 2 à 5 s sur le Mac, **mesuré**) saute les groupes lents ; `cargo test -p larp-shader` lance tout (190 tests réussis sur le Mac sur la branche fusionnée, **vérifié ici**) ; le job Windows de la CI est scindé, avec un job `diag` parallèle ([mesures-workflow.md](mesures-workflow.md), section 11).
- **Les options du traducteur sont une valeur** (`Options`, `with_options`). Les sources du traducteur ont changé : le prochain démarrage du jeu retraduit chaque shader une fois, avec le même DXIL attendu ([options.md](options.md), « Conséquences pour la clé du cache »).

## Les outils

### Résultats, statistiques et plans : `viper-record`, `viper-lab results`

Bibliothèque portable des formats (`viper.bench/1`, `viper.run/1`, `viper.comparison/1`, `viper.plan/1`, `viper.task/1`), d'un magasin JSON Lines, des statistiques (bootstrap hiérarchique, Wilcoxon et Mann-Whitney exacts, Hodges-Lehmann, E-Divisive) et des plans d'expérience. `viper-lab results` importe les sorties de Criterion, de `Run-Bench.ps1` et de `cardtimes`, compare deux variantes ou deux commits avec un verdict `improved`, `regressed`, `equivalent` ou `inconclusive` jugé contre δ, et écrit historiques, rapports et tableau de bord. Un plan `game` exige deux variantes et six manches.

```powershell
& $lab results import bench <dossier de passes> --out lab\runs.jsonl --condition cache=warm
& $lab results compare lab --reference A --candidate B --out lab\comparisons.jsonl
& $lab results plan spec.json --out plan.json
& $lab results plan status plan.json
```

Détail : [resultats.md](resultats.md). `Run-Bench.ps1` tire lui-même, d'une graine, l'ordre des côtés dans chaque manche (`-Order random -Seed <n>`, `-Runs 6` par défaut), lance un côté seul avec `-Sides A` ou `-Sides B`, et écrit `position`, `order` et `seed` dans `run.json`, que `results import bench` reporte ; il ne lit pas les fichiers `viper.plan/1`.

### Les options du traducteur comme valeur

`Options` regroupe chaque commutateur du traducteur et le modèle d'hôte ; `with_options(&options, || ...)` fait traduire sous ces options sur le thread courant, sans toucher à l'environnement. `viper-lab translate` traduit toutes ses stratégies dans un processus (`--isolate` garde un processus par stratégie) et écrit `settings` et `settings_digest` dans chaque `dxil.json`. Cinquante cas d'équivalence vérifient qu'une portée traduit comme un processus lancé avec le même environnement.

```powershell
& $lab translate <dump> --out <dossier> --strategy base --strategy legacy-proofs --emit
```

Détail : [options.md](options.md).

### Microbenchmarks CPU

Criterion 0.8 derrière la fonctionnalité `lab` de chaque crate : le traducteur étape par étape sur quinze programmes synthétiques, la mémoire d'une traduction, les instructions sous Gungraun (CI Linux), le modèle portable des regards de samplers (`viper-bench`) et les vrais regards de `larp-gpu` (Windows). Mesure par appel et par thread, création des threads hors mesure. `scripts/bench/sampler_stands.rs` reproduit hors Criterion les vrais chemins rapide et lent.

```powershell
cargo bench -p viper-bench --features lab --bench sampler
cargo bench -p larp-gpu --features lab --bench descriptor
cargo bench -p larp-shader --features lab --bench translator
& $lab results import criterion target\criterion --out lab\runs.jsonl --variant base
```

Détail et commandes du PC : [microbenchmarks.md](microbenchmarks.md) ; modèle des samplers : [mesures-workflow.md](mesures-workflow.md), 10.3.

### Le laboratoire GPU : `viper-probe experiment`

Une expérience est un JSON : une charge synthétique, ses axes, son mode de chronométrage (`isolated`, `chained:N`, `chained-barrier:N`), sa règle d'arrêt. L'outil compile chaque noyau avec dxc, le fait lire par RGA (règles sur la boucle chaude, sans scratch, taille de wave), le valide contre une référence CPU, le chauffe, puis le chronomètre par horodatages D3D12 en rondes mélangées avec un noyau étalon, qui crible les rondes où l'horloge s'écarte. Sorties : enregistrements `viper.run/1`. Quatorze expériences intégrées, L0 à L11 ; L4 traduit aussi un programme console sous chaque forme du traducteur.

```powershell
& $P experiments
& $P experiment L2 --rga $RGA --amdxc $AMDXC --condition clocks=normal --out $W\L2
& $P experiment L0 --smoke --out $W\smoke
```

Détail et commandes de la première validation : [laboratoire-gpu.md](laboratoire-gpu.md).

### Les preuves SMT

Un sous-processus z3 décide, sur toutes les entrées de 32 bits, les 22 règles de `vir` (10 prouvées, 12 réfutées, chacune passée d'abord par une question d'applicabilité), chaque forme de garde du produit legacy sous plusieurs MODE de console et libertés de l'hôte, `LARP_LEGACY_MUL_PROOFS` pour tous les faits possibles, et le DXIL réellement émis (validation de traduction en ligne droite). Les tests passent sans solveur en écrivant `SKIPPED` ; `LARP_SMT_REQUIRED=1` les rend obligatoires (job portable).

```sh
LARP_SMT_REQUIRED=1 cargo test -p larp-shader
```

Détail : [preuves-smt.md](preuves-smt.md).

### Le fuzzing

Un compte de campagne qui sépare refusés, comparés, accords complets, accords sous un choix de l'hôte et accords partiels (résumé `viper.fuzz/1`) ; la couverture par instruction, paire, forme et décision du traducteur ; trois générateurs (classique, complet avec `v_fma_f32`, `v_fmac_f32` et les modificateurs, essaim) ; six transformations métamorphiques exactes.

```sh
LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_META=1 LARP_FUZZ_GATE=LARP_WAVE_FLOW=proven \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

Détail : [fuzzing.md](fuzzing.md).

### Les constantes du produit legacy : `viper-lab console --legacy-constants`

Compte, sur les programmes console d'un dump, les produits legacy (`v_mul_legacy_f32`, `v_mac_legacy_f32`, `v_mad_legacy_f32`) et la sorte de leurs facteurs constants (entier en ligne 1 à 64, donc flottant dénormal ; dénormal littéral ; zéro en ligne ; flottant en ligne ; normal littéral ; entier en ligne −1 à −16 ; infini ou NaN littéral), et le nombre de programmes qui ont un facteur constant dénormal. Écrit `legacy_constants.json` : des comptes agrégés seulement, publiables. C'est la réponse hors ligne à la question « le constat SMT sur les constantes dénormales touche-t-il ce titre ? ».

```powershell
& $lab console <dossiers de dump> --legacy-constants --out <dossier>
```

Ajouté par `d8f01c4` ; aucun autre document ne le décrit encore (pas même `apps/viper-lab/README.md`).

### Capture et rejeu de niveau A

Un build `diagnostics` capture, pour les programmes nommés par `LARP_RECORD=<hash>:p`, leur premier dispatch avec tout ce qu'il lit (DXIL hôte, signature racine sérialisée, arguments racine, vues, samplers, plages de tampons, sous-ressources), en paquet `viper.dispatch/1` (manifeste JSON et blobs nommés par BLAKE3), hors de tout dépôt git. `viper-probe replay` le rejoue deux fois par variante et rend `ok`, `output-mismatch`, `incompatible-binding`, `nondeterministic` ou `failed`. Avec `--time`, les variantes `ok`, et elles seules, sont chronométrées sur la session de mesure du laboratoire GPU (restauration hors des horodatages, manches dans un ordre tiré d'une graine, règle d'arrêt de NVBench, enregistrements `viper.run/1`) ; `--card-times` compare le temps `base` au temps par dispatch du même programme en jeu (`898d5c3`, `0216191`).

```powershell
$env:LARP_RECORD = "<hash1>:p,<hash2>:p"
$env:LARP_RECORD_PACKAGES_DIR = "D:\viper-captures"
& $P replay D:\viper-captures\<hash>-<n> --adapter hardware --translate as-captured --out replay.jsonl
& $P replay D:\viper-captures\<hash>-<n> --adapter hardware --time --seed 7 --translate as-captured `
    --card-times D:\viper-captures\cardtimes\cardtimes.json --records D:\viper-captures\replay-<hash>
```

Détail : [capture-niveau-a.md](capture-niveau-a.md).

### Niveau C (preuve de concept), mesure à blanc, niveau B

`crates/viper-trace` porte un modèle des appels que VIper reçoit du titre, un format binaire strict à pages dédupliquées, un graphe de dépendances à horloges vectorielles (threads et files), une validation (courses comprises), le découpage d'une fenêtre d'images et trois modes de rejeu, tous éprouvés sur des traces synthétiques contre une couche factice. Dans le jeu, `LARP_TRACE_DRYRUN=1` (ou `hash`) compte par image les événements et les octets qu'un enregistreur réel écrirait ; `LARP_MARKERS=1` nomme les programmes avant chaque draw pour les outils du niveau B (scripts PIX et RenderDoc de `scripts/capture/`, non testés).

```powershell
$env:LARP_TRACE_DRYRUN = "1"     # puis relever les lignes « trace dry run (LARP_TRACE_DRYRUN) per frame »
```

Détail et protocole : [capture-niveau-c.md](capture-niveau-c.md), sections 10 et 11.

### L'autoréglage : `viper-lab tune`

Cherche, programme par programme, les réglages des neuf commutateurs leviers qui changent la sortie du traducteur (144 points dans l'étude exacte, 2 160 avec `--inexact`, étude à part qui ne produit jamais de défaut), les évalue à trois fidélités hors du jeu (L0 empreinte du DXIL, L1 statistiques, L2 ISA par RGA), classe par front de Pareto avec une marge δ, et prépare les comparaisons en jeu (L3) sous forme de plans `viper.plan/1` dont les passes se réimportent. Journal en ajout seul, reprise, invalidation par version du traducteur, ensemble réservé par empreinte.

```powershell
& $lab tune run $W\dump --out $W\tune --fidelity l1 --card-times $W\run\play.log
& $lab tune report --out $W\tune --card-times $W\run\play.log
& $lab tune plan --out $W\tune --card-times $W\run\play.log --package <paquet> --comparisons 4
```

Détail et commandes de Codex : [autotuning.md](autotuning.md).

### Le cycle de développement et la CI

`cargo tfast` lance les tests du traducteur sauf les groupes de plus d'une seconde (fuzz, preuves, partition, `passes_keep_every_result`, `vir::tests`, `vir::smt`) ; `cargo test -p larp-shader` lance tout, comme la CI. La CI a un job `windows` (build release, paquet `larp-release`, tests, Clippy), un job `diag` parallèle (paquet `larp-diag`) et un job `portable` sous Ubuntu qui installe z3 et teste toutes les crates portables, outils du laboratoire compris.

```sh
cargo tfast
cargo test -p larp-shader
```

Détail : [mesures-workflow.md](mesures-workflow.md), sections 8 à 11.

Les outils d'avant cette phase (`viper-lab translate`, `report`, `cardtimes`, `backend rga`, `calibrate`, `viper-census`, les sondes de `viper-probe`, `Run-Bench.ps1` et `Summarize-Bench.ps1`) sont décrits dans [06-laboratoire.md](../06-laboratoire.md).

## Statut consolidé

Repris du tableau de statut de chaque document. CI : le job `portable` (Ubuntu) teste aussi `viper-record`, `viper-trace`, `viper-bench` et `viper-capture` et installe z3 avec `LARP_SMT_REQUIRED=1` ; sous Windows, sans z3, les preuves SMT écrivent `SKIPPED` et passent. Le premier passage de la branche du laboratoire (exécution archived, commit `a1be5eb`) a été **vert en entier**, et sur WARP le test du rejeu de niveau A y a jugé `ok` ses deux variantes ; ce commit précédait la fusion du laboratoire GPU, du fuzzing, de l'autoréglage, de `--legacy-constants`, du rejeu chronométré et du nouveau `Run-Bench.ps1`, que le passage suivant a testés sur la branche entièrement fusionnée ; le commit épinglé pour la campagnes 16 et 17, `97ade3e`, est **vert en entier** (exécution archived), l'essai à blanc de `Run-Bench.ps1` compris, après correction d'un conflit de nom entre une variable et le paramètre `-Sides` que cet essai a trouvé. Gungraun n'est toujours pas dans la CI. « Compilé pour Windows » veut dire contrôlé par `cargo check` pour `x86_64-pc-windows-msvc` avec des compilateurs C factices, sauf mention contraire.

| Outil | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | En attente de validation sur la RX 6700 XT |
|---|---|---|---|---|---|
| `viper-record` (formats, statistiques, plans) | oui | oui (53 tests) | oui | oui : `a1be5eb`, vert (Linux et Windows) | oui : premières vraies passes |
| `viper-lab results` (import, compare, history, report, dashboard, plan) | oui | oui (données synthétiques) | oui | oui : `a1be5eb`, vert ; `seed` et `position` des passes : vert (`97ade3e`) | oui |
| `Run-Bench.ps1` : ordre tiré d'une graine dans la manche, un côté seul (`19b11be`) | oui | non (pas de PowerShell) | sans objet | essai `-WhatIf` sur un faux paquet : vert (`97ade3e`) | oui |
| `Run-Bench.ps1` qui lit un `viper.plan/1`, arrêt sur retrait du périphérique, troisième côté | non | non | non | non | — |
| Options du traducteur, `viper-lab translate` en processus | oui | oui (tests d'équivalence) | oui | oui : `a1be5eb`, vert (Linux et Windows) | oui : une partie qui retraduit une fois puis sert le cache |
| Clé du cache de shaders (fournisseur d'hôte, `LARP_AMD_WIDEN` par programme) | oui | non (`larp-gpu`) | oui | oui : `a1be5eb`, vert (tests sans carte du job `windows`) | oui |
| Bancs Criterion du traducteur (`translator`, `passes`, `memory`) | oui | oui, une exécution | oui | non (les bancs ne tournent pas en CI) | oui |
| Modèle des samplers (`viper-bench`) et `sampler_stands.rs` | oui | oui | oui | catalogues : oui : `a1be5eb`, vert ; bancs : non | oui |
| Vrais regards de `larp-gpu` (`descriptor`) | oui | non (Windows) | oui | non | oui |
| Instructions sous Gungraun | oui | compilé seulement | non construit (Linux) | non : job à ajouter | sans objet |
| Lecture d'un enregistrement en un `movdqa` (`9f7cd57`) | oui | sans objet (x86-64) | oui : assembleur release vérifié, 13 sites | oui : `a1be5eb`, vert (build et tests sans carte) | oui : jamais exécuté sous Windows |
| Laboratoire GPU : session, modes, rondes, arrêt, enregistrements | oui | partie portable (89 tests) | oui | vert (`97ade3e`), deux tests WARP compris | oui (L0 à L5, L8) |
| Laboratoire GPU : RGA et règles d'ISA | oui | fixtures écrites à la main, substitut de RGA | oui | non (pas de RGA en CI) | oui : première vraie sortie de RGA |
| AGS (`shader-clock`), ADLX, GPUPerfAPI, cache froid | non | non | non | non | — |
| Preuves SMT | oui | oui (z3 5.5.0) | oui : job `windows`, tests sautés (`SKIPPED`, pas de z3) | oui : `a1be5eb`, vert, z3 exigé | oui : hypothèses C1 à C4, sondes S1 à S7 non écrites |
| Fuzzing : compte, couverture, essaim, métamorphique | oui | oui (campagnes de 20 000 programmes) | non vérifié ici (`blake3` demande `ml64.exe`) ; job `windows` : vert (`97ade3e`) | tests rapides : vert (`97ade3e`) ; campagnes : non | sans objet, sauf fusion du FMad et signe d'un NaN nié par le pilote |
| `viper-lab console --legacy-constants` | oui (`d8f01c4`) | oui (un test) | non dit | vert (`97ade3e`) | oui : sur le dump du propriétaire |
| Capture A : format, écrivain, lecteur, verdicts (`viper-capture`) | oui | oui (14 tests) | oui | oui : `a1be5eb`, vert | sans objet |
| Capture A : `viper-probe replay`, verdicts | oui | partie portable (10 tests) | oui | oui : `a1be5eb`, vert : sur WARP, les deux variantes du test jugées `ok` | oui |
| Capture A : `LARP_RECORD=<hash>:p` dans `larp-gpu` | oui | non | oui | compilée par le job `diag` (`a1be5eb`, vert), aucun test | oui |
| Capture A : rejeu chronométré (`--time`), étalonnage contre `LARP_CARD_TIMES` | oui | plan, porte des verdicts, enregistrement, calcul de l'étalonnage (tests portables) | oui | essai `--time --smoke` sur WARP : vert (`97ade3e`) | oui |
| Capture A : sommets et pixels (A2) | non | non | non | non | — |
| Niveau C : `viper-trace` | oui | oui (34 tests) | oui | oui : `a1be5eb`, vert | sans objet |
| `LARP_TRACE_DRYRUN`, `LARP_MARKERS` | oui | non | oui (release et `diagnostics`) | compilé par les jobs `windows` et `diag` (`a1be5eb`, vert), jamais exécuté | oui : la mesure à blanc |
| Scripts du niveau B (PIX, RenderDoc) | écrits | non | sans objet | non | oui |
| Enregistreur et rejoueur réels du niveau C | non | non | non | non | — |
| Autoréglage (`viper-lab tune`) | oui | oui (13 tests, substitut de RGA, six programmes synthétiques) | oui | vert (`97ade3e`) | oui : L1 et L2 sur le dump, L3 en jeu |
| Autolab : `viper-probe replay --aa`, `--variants-file`, texte des réglages | oui | oui (tests portables) | oui | test WARP du rejeu chronométré étendu à `--aa`, pas encore lancé | oui |
| Autolab : `autolab variants` | oui | oui (programmes console synthétiques) | oui | tests de `viper-lab` des jobs `portable` et `windows`, pas encore lancés | oui : les paquets du propriétaire |
| Autolab : `autolab run` (orchestration, trait `Probe`) | oui | oui, avec une sonde substituée | oui | étape « Autolab on WARP » écrite, pas encore lancée | oui |
| Autolab : règle de sélection (`select.rs`) | oui | oui (enregistrements fabriqués) | oui | pas encore lancée | oui : le premier A/A réel |
| Autolab : `program-options.txt` pour `LARP_PROGRAM_OPTIONS` | oui | oui | oui | pas encore lancé | oui : une partie qui le lit |
| Autolab : `autolab verify` | oui | oui (dossiers de passes fabriqués) | oui | pas encore lancé | oui : une série `Run-Bench.ps1` |
| Autolab : garde de `LARP_AMD_WIDEN=all` (`autolab variants`, `autolab run`, `viper-probe replay`, verdict `refused`) | oui | oui (tests portables) | oui | pas encore lancée | oui : aucun rejeu ne doit créer ce pipeline |
| `cargo tfast`, job `diag` parallèle | oui | oui (mesuré sur le Mac) | sans objet | job `diag` : oui : `a1be5eb`, vert | sans objet |

## Limitations restantes

Ce qui suit est tiré des sections « non fait » et « non vérifié » de chaque document ; rien n'en a été levé par une exécution sur la carte.

**Générales**

- Aucun outil du laboratoire n'a tourné sur la RX 6700 XT ni sous Windows en dehors de la CI (sans carte, sur WARP). La première exécution de chaque outil sur la carte est un test de l'outil.
- `Run-Bench.ps1` tire maintenant l'ordre des côtés dans chaque manche et lance un côté seul, mais ne lit pas les fichiers `viper.plan/1` (les plans de `tune plan` se jouent par ses propres lignes de commande), n'a pas de troisième côté, ne s'arrête pas sur un retrait du périphérique et ne préchauffe rien ; il n'a, à notre connaissance, jamais été exécuté sur un jeu (la CI ne le lance qu'à blanc, `-WhatIf`).
- Puissance : trois passes par côté ne concluent jamais ; six manches sont le minimum. Avec un coefficient de variation d'environ 5 % en jeu, un seuil δ de 3 % demanderait de l'ordre de 22 manches appariées (**estimé** par la formule de [recherche-mesure.md](recherche-mesure.md), 5.5, avec une corrélation de 0,5 entre les deux passes d'une manche) : avec huit à dix manches, la plupart des A/B rendront `inconclusive`, ce qui veut dire « pas mesurable ici », jamais « pas de différence ».
- Les échantillons de cinq secondes d'une passe en jeu sont autocorrélés (`summary.lag1`) ; l'unité est la passe. La détection de ruptures (E-Divisive) ne sert qu'à partir d'une vingtaine de points par série.
- Les seuils δ par benchmark et les plus petits écarts détectables ne sont connus d'aucun banc : aucun étalonnage A/A n'a été fait.
- Aucune comparaison d'images : le contrôle visuel reste l'œil du propriétaire.

**Chemin CPU et microbenchmarks**

- Le gain du chemin rapide des samplers en jeu est inconnu ; l'ordre de grandeur de 0,1 à 0,75 ms de CPU par image est une **estimation** qui suppose un nombre de regards par draw inconnu.
- `asm_hash` est vide partout ; les bancs n'ont pas d'étalonnage A/A et n'ont jamais tourné sous Windows. Criterion ne compare qu'un processus par côté ; l'ordre aléatoire entre processus n'est pas automatisé.
- Les autres verrous par draw de [05](../05-chemin-cpu.md) n'ont pas de banc sur le vrai code ; le vrai regard des samplers n'a pas d'axe d'échecs ni de relecture d'une séquence réelle d'emplacements, et rien n'épingle les threads.
- Les comptes de Gungraun ne seront probablement pas déterministes à l'instruction près (tables de hachage semées au hasard) : la limite de 2 % ne s'active qu'après une vingtaine de passages.
- Le correctif de `read_words` n'est vérifié que dans l'assembleur ; les documents ne disent pas si `staged_record` (huit mots lus en morceaux) demande le même traitement.

**Laboratoire GPU**

- Ni AGS (horloges dans le shader), ni ADLX (fréquence, température, puissance), ni GPUPerfAPI (`CSVALUInsts`, caches), ni passe de cache froid. Sans fréquence relevée, aucune conversion en cycles ; H1b ne se vérifie pas.
- L'analyseur de RGA n'a lu que des fixtures écrites à la main ; que l'ISA de RGA hors ligne soit celle qu'exécute la carte est une hypothèse.
- `[WaveSize]` et les types 16 bits sur WARP, l'égalité de code entre `plain` et `mul-add-split`, la lecture des enregistrements du laboratoire par `viper-lab results` : non vérifiés.
- Non faits : le corps `stream` de L5 (H5c), la lecture uniforme scalaire contre vectorielle de L9 (H9c), le débordement de L6 par tableau indexé, le chronométrage des modules du traducteur de L4 (il faut le tas de descripteurs et les tables de la couche).
- Le 5600G a un GPU intégré ; les notes du panneau signalent une erreur du passage en horloge « peak » sur une machine APU plus carte AMD.

**Exactitude**

- Les preuves SMT valent dans un modèle. Les hypothèses C1 à C4 sur la console (signe du zéro du produit legacy, ordre entre mise à zéro et test de zéro, MODE du titre, arrondi de `v_mac_legacy_f32` et `v_mad_legacy_f32`) reposent sur des sources secondaires ; le guide ISA RDNA 2 n'a pas pu être lu. Aucune sonde S1 à S7 n'est écrite, et S4 ne peut pas se faire par D3D12 : le pilote Windows n'émet `v_mul_legacy_f32` pour aucune forme connue.
- Pas de jointure, de boucle, de wave64 ni d'étage pixel dans la validation de traduction et dans l'uniformité ; passes `bitcode::opt` non vérifiées comme règles ; transferts de faits de `proofs.rs` non prouvés ; un seul solveur (z3).
- Restent hors du générateur du fuzzer : `clamp`, `omod`, LDS, images et samplers, conversions flottant vers entier, `v_rcp_f32`, `v_sqrt_f32`, `v_exp`, `v_log`, 16 et 64 bits, SDWA, DPP, chargements scalaires de la mémoire du titre. Les produits fusionnés ne sont comparés que non fusionnés. La passe `FIRST` et `LARP_SCALAR_MEMORY` ne sont jamais exercées.
- Constats ouverts : constante dénormale du raccourci legacy (SMT), signe d'un NaN nié, neuf refus induits par des transformations exactes (perte de précision du traducteur), N2, W1, `v_readfirstlane_b32` hors des waves de la console ([09](../09-journal-des-pistes.md), 9.4).

**Capture, rejeu, autoréglage**

- Niveau A : aucun paquet n'a été capturé en jeu ; la part des programmes chauds refusés (lecture de la mémoire du titre par adresse, lancer de rayons, index de tas calculé, vue racine dans un tampon inconnu) est inconnue ; approximations connues (64 Kio pour une vue de constantes du tas du titre, vue racine jusqu'à la fin de son tampon, tampon du tas jusqu'à 2 Gio) ; `--translate` n'a jamais traduit un vrai programme console ; le rejeu chronométré et son étalonnage contre `LARP_CARD_TIMES` n'ont tourné nulle part (que les barrières après la restauration vident les copies avant le premier horodatage n'est pas vérifié sur la carte, et l'étalonnage ne compare qu'un ordre de grandeur) ; A2 (sommets, pixels, mesh) non implémenté.
- Niveau C : preuve de concept sur traces synthétiques ; ni enregistreur ni rejoueur contre la vraie couche ; la mesure à blanc n'a jamais tourné, et le journal write-watch n'en donne qu'une borne basse ; les lectures de fences en mémoire, le non-déterminisme de la couche, l'imposition d'adresses dans `G/resource.rs` restent à faire. Les scripts du niveau B n'ont jamais tourné ; la télémétrie et la licence de PIX ne sont pas vérifiées.
- Autoréglage : les étages par programme (P) et par site (S) n'existent pas, donc un gagnant par programme autre que `LARP_AMD_WIDEN` ne se prend que globalement ; le validateur DXIL n'est pas un critère dur ; les poids de l'a priori de gain (¼, ½) et le cv de 0,05 sont à recalibrer ; l'ensemble réservé synthétique compte deux programmes ; le comportement de L2 pour un programme sans signature racine n'est pas documenté.
- Les signatures racine sont faites une fois et réutilisées pour toutes les stratégies : qu'une stratégie ne change pas la signature racine d'un programme n'est pas vérifié.
- Restent ouverts les points de [15](../15-campagne-cache-chaud.md), 15.4, qu'aucun outil du laboratoire ne traite : totaux pondérés par le temps de la carte, compte des gardes retirées, filtre de programmes de `backend rga`, lecture outillée des lignes d'état de `play.log`, préchauffage, recensement des archives empaquetées, lien entre entrées d'une sonde et registres du listing.

**Options du traducteur**

- Aucun programme pixel, mesh ou BVH dans le corpus d'équivalence ; aucun test en build `diagnostics` ; aucune exécution sous Wine ; le jeu n'a pas tourné avec ce changement.

## Feuille de route

Classement par valeur expérimentale, coût, dépendances, faisabilité sur le Mac, réutilisation, réduction du travail manuel et risque. Les coûts sont en jours-agent et sont **estimés** par les documents cités ; « non chiffré » quand aucun ne le fait. La campagne [16](../16-campagne-laboratoire.md) précède tout : la plupart des lignes dépendent de ce qu'elle trouvera.

| Rang | Travail | Valeur | Coût | Dépend de | Sur le Mac | Pourquoi ce rang |
|---|---|---|---|---|---|---|
| 1 | Exposer depuis `larp-shader` la signature racine sérialisée et le constructeur de programmes console, pour `viper-probe` | sondes S1 à S7 sur le DXIL du traducteur, `--translate` éprouvé sur WARP en CI, modules L4 | non chiffré | rien | oui | lève « aucun conteneur console dans le dépôt » ; change `SOURCES`, donc une retraduction au prochain lancement |
| 2 | Sondes matérielles S1 à S7 ([preuves-smt.md](preuves-smt.md), 12), avec le pilote face à `fsub -0.0, x` et à `omod` | tranche le constat de la constante dénormale (avec le compte `--legacy-constants`), le signe d'un NaN nié, la promesse « mêmes bits » de `proofs.rs` | non chiffré | 1 ; une session sur la carte | génération oui, exécution non | décide trois constats ouverts |
| 3 | Job CI Gungraun ([microbenchmarks.md](microbenchmarks.md), YAML prêt) | régressions de coût du traducteur à chaque PR, sans bruit de runner | faible | déterminisme à établir sur une vingtaine de passages | Linux seulement | seule mesure fiable en CI ; risque : comptes non déterministes |
| 4 | `Run-Bench.ps1`, la suite : lire un `viper.plan/1` (les plans de `tune plan`), s'arrêter sur un retrait du périphérique, un troisième côté (plan A/B1/B2 de l'autoréglage) | moins de travail manuel pour les campagnes L3 de l'autoréglage ; l'ordre aléatoire et le côté seul existent déjà (`19b11be`) | non chiffré | rien | écrit oui, exécuté non (la CI ne le lance qu'à blanc) | les A/B en jeu sont déjà jouables dans un ordre tiré au hasard ; reste l'automatisation
| 5 | Mesure à blanc lue, puis enregistreur de niveau C (C1 reste, C2, C3) | rejeu de la couche entière sur plusieurs versions | 2 à 3, 12 à 20, 10 à 18 ([capture-niveau-c.md](capture-niveau-c.md), 12) | chiffres de la mesure à blanc | C1 oui | valeur la plus grande à terme, coût et risque les plus grands : décider sur les chiffres |
| 6 | Compteurs GPUPerfAPI | vérification dynamique (`CSVALUInsts` contre le compte statique) et diagnostic du régime | 3 ([recherche-gpu.md](recherche-gpu.md), 7) | DLL fournies par le propriétaire | non | GPA change l'horloge par défaut : sessions séparées |
| 7 | Horloges AGS dans le shader (`shader-clock`) | cycles à l'intérieur d'un noyau | 2 plus une session ([laboratoire-gpu.md](laboratoire-gpu.md), « AGS ») | `amd_ags_x64.dll` fournie par le propriétaire | non | risque de plantage si les structures sont fausses |
| 8 | Capture des sommets et pixels (A2) | le programme le plus lourd mesuré est un pixel shader (`456f02b52910aabc`) | 6 à 10 ([recherche-capture-rejeu.md](recherche-capture-rejeu.md), 6) | taux de `ok` du rejeu A à la campagne 16 | format oui | plan écrit ([capture-niveau-a.md](capture-niveau-a.md)) |
| 9 | Étage P de l'autoréglage (affectation par programme) | prendre un gagnant par programme | 3 à 5 ([recherche-autotuning.md](recherche-autotuning.md), 7) | résultats L2 et L3 | oui | sans lui, tout gagnant non-`LARP_AMD_WIDEN` est global |
| 10 | Référence fusionnée dans le fuzzer | comparer `v_fma_f32` et `v_fmac_f32` à un arrondi unique | non chiffré | rien | oui | 14,5 % du titre aujourd'hui comparés sous hypothèse |
| 11 | Règles d'uniformité pour les branchements (jointures, règles 6 à 8 de `scalar.rs`, en `QF_UFBV`) | étend la preuve d'uniformité au-delà de la ligne droite | 4 à 6 ([recherche-compilateurs.md](recherche-compilateurs.md), 11) | rien | oui | travail Mac pur |
| 12 | `clamp`, `omod`, LDS et images dans le générateur | couverture des opérations encore exclues | non chiffré ; demande d'étendre `dxil.rs` (Saturate, LDS, barrières, images) | `omod` : la réponse de la carte (2) | oui | coût élevé pour l'interprète DXIL |
| 13 | Correctif du signe d'un NaN nié (`xor` entier) | exactitude au bit sans hypothèse | faible | 2 | oui | change les octets de toutes les traductions concernées |

## Synthèse des recherches

### Mesure et benchmarking continu

[recherche-mesure.md](recherche-mesure.md). Le chiffre de 0,4 ns des samplers est un débit agrégé sur huit threads, à retirer jusqu'à remesure. En jeu, l'unité est le lancement ; il faut R manches appariées dans un ordre tiré au hasard à chaque manche (R ≥ 6, 8 à 10 recommandées), une analyse par log-rapport (Student sous dix manches, bootstrap au-delà, Wilcoxon signé exact en contrôle) et un verdict à quatre états contre un δ fixé d'avance (3 % en jeu, puis le plus petit écart détectable mesuré en A/A). Les effets sous 3 à 5 % se décident hors du jeu (temps de carte, statistiques hors ligne, microbenchmarks). Sur les runners partagés, seul le comptage d'instructions de Gungraun détecte une régression. Écartés : cargo-criterion, CodSpeed, Stabilizer, le serveur LNT, le minimum comme résumé. Sources : [Kalibera et Jones, ISMM 2013](https://kar.kent.ac.uk/33611/), [Laaber et al., EMSE 2019](https://research.chalmers.se/publication/511491/file/511491_Fulltext.pdf), [Gungraun](https://gungraun.github.io/gungraun/latest/html/index.html), [Hunter, ICPE 2023](https://arxiv.org/abs/2301.03034).

### Laboratoire GPU

[recherche-gpu.md](recherche-gpu.md). Le chronomètre est l'horodatage D3D12, en mode isolé (latence) ou enchaîné (débit), le coût fixe retiré par régression, chaque bloc sous 200 ms à cause du TDR. Horloge normale par défaut avec un noyau étalon dans chaque ronde ; le mode stable du panneau sert aux comparaisons fines et toute conclusion qui en sort se reconfirme en horloge normale ; `SetStablePowerState` exige le mode développeur. RGA vérifie le blob même qui est chronométré, jugé par ses fichiers puisque son code de sortie vaut toujours 0. Arrêt `stdrel` de NVBench, rondes mélangées par graine. GPUPerfAPI pour la vérification dynamique, en sessions séparées ; l'occupation réelle ne se lit que dans RGP. Pas de lecteur `.rgp`, pas de réglage manuel des fréquences, rien de ROCm. Sources : [Timing (Direct3D 12)](https://learn.microsoft.com/en-us/windows/win32/direct3d12/timing), [RDP CLI](https://gpuopen.com/manuals/rdp_manual/radeon_developer_panel_cli/), [`kc_main.cpp` de RGA](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/blob/master/source/radeon_gpu_analyzer_cli/kc_main.cpp), [compteurs GPA gfx103](https://github.com/GPUOpen-Tools/gpu_performance_api/blob/master/documentation/sphinx/source/graphics_counter_tables_gfx103.rst), [NVBench `stdrel`](https://github.com/NVIDIA/nvbench/blob/main/nvbench/detail/stdrel_criterion.cxx).

### Compilateurs, vérification, fuzzing

[recherche-compilateurs.md](recherche-compilateurs.md). Le meilleur analogue est la vérification des règles ISLE de Cranelift (Crocus, VeriISLE, Arrival) : une question d'applicabilité avant la question d'équivalence, des contre-exemples réimprimés, et la leçon d'Arrival qu'une règle vérifiée seule peut être fausse dans une chaîne. La théorie flottante de SMT-LIB ne modélise ni la mise à zéro des dénormaux, ni la charge utile des NaN : comparer par `=`, éviter `fp.min`, `fp.max`, `fp.to_ubv`, compter `unknown` comme « non prouvé ». Le signe +0 du produit legacy repose sur trois sources secondaires. Le swarm testing était classé comme levier le moins cher ; à 20 000 programmes il n'a rien trouvé de plus ici ([fuzzing.md](fuzzing.md), 4.3). Jamais : un oracle à tolérance, Alive2 sur le DXIL, reprendre le code de Csmith ou de GraphicsFuzz. Sources : [Crocus](https://cs.wellesley.edu/~avh/veri-isle-preprint.pdf), [VeriISLE](https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/isle/veri/README.md), [Arrival](https://www.contrib.andrew.cmu.edu/~bparno/papers/arrival.pdf), [théorie FloatingPoint de SMT-LIB](https://smt-lib.org/theories-FloatingPoint.shtml), [swarm testing, ISSTA 2012](https://users.cs.utah.edu/~regehr/papers/swarm12.pdf), [`fmul_legacy.ll` de LLVM](https://github.com/llvm/llvm-project/blob/main/llvm/test/Transforms/InstCombine/AMDGPU/fmul_legacy.ll).

### Autoréglage

[recherche-autotuning.md](recherche-autotuning.md). Trois étages : global (les commutateurs), par programme (prérequis), par site (plus tard). Les valeurs inexactes vivent dans une étude séparée qui ne donne jamais de défaut. Recherche exhaustive sur l'espace exact réduit, aléatoire comme référence obligatoire, jamais de recherche au niveau de la carte : des courses entre deux à cinq finalistes. L'unité de budget GPU est la passe de jeu ; priorité temps × gain prédit × détectabilité, à la manière de l'ordonnanceur d'Ansor, avec une part d'exploration. Classement par front de Pareto avec marge, aucun défaut décidé sous la mesure en jeu ; les métriques statiques peuvent être anti-corrélées à l'ISA. Pas d'e-graph dans le traducteur : Cranelift a dû restreindre le sien et n'en tire presque rien. Sources : [Ansor, OSDI 2020](https://www.usenix.org/system/files/osdi20-zheng.pdf), [MetaSchedule](https://arxiv.org/abs/2205.13603), [Kernel Tuner, cache et simulation](https://kerneltuner.github.io/kernel_tuner/stable/cache_files.html), [irace](https://mlopez-ibanez.github.io/irace/), [billet ægraph de Cranelift](https://www.cfallin.org/blog/2026/04/09/aegraph).

### Capture et rejeu

[recherche-capture-rejeu.md](recherche-capture-rejeu.md). Le niveau C ne s'achète pas : aucun outil ne voit les appels D3D12.X que VIper reçoit. Priorité au niveau A côté hôte (capture d'un dispatch, rejeu chronométré, format repris de `d3d12-replayer`, blobs par BLAKE3), validé bit à bit avec un contrôle A/A par capture. Le niveau B s'emprunte d'abord (PIX, RenderDoc, seul outil vérifié qui substitue du DXIL brut et chronomètre, GFXReconstruct sans remplacement de shaders en D3D12) ; son risque principal est la mémoire mappée persistante. Le niveau C enregistre ce que le titre fournit, jamais ce que la couche en déduit, et rejoue la mémoire du titre aux mêmes adresses ; 36 à 62 jours-agent (**estimé**). Les captures ne quittent jamais le PC. Sources : [d3d12-replayer](https://github.com/HansKristian-Work/d3d12-replayer), [capture d'un dispatch de vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton/blob/master/docs/single_dispatch_capture.md), [GFXReconstruct, D3D12](https://github.com/LunarG/gfxreconstruct/blob/dev/USAGE_desktop_D3D12.md), [API Python de rejeu de RenderDoc](https://renderdoc.org/docs/python_api/renderdoc/replay.html), [pixtool](https://learn.microsoft.com/en-us/windows/pix/gpu-captures/pixtool), [CI de Mesa](https://docs.mesa3d.org/ci/index.html).

### Décisions retenues face aux recherches

Les documents de recherche restent tels qu'ils ont été écrits, comme trace de ce qui a été lu et proposé ; ce paragraphe dit ce que le laboratoire a retenu là où ils divergent entre eux ou avec le code. **Solveur** : z3 en sous-processus, sans `easy-smt` ([recherche-compilateurs.md](recherche-compilateurs.md)) ni crate `z3` ([recherche-autotuning.md](recherche-autotuning.md)), parce que la CI construit avec `--locked` et que les questions sont de petits scripts SMT-LIB en texte ([preuves-smt.md](preuves-smt.md), 1). **Verdicts** : quatre états, `improved`, `regressed`, `equivalent` ou `inconclusive`, jugés contre un seuil δ ([recherche-mesure.md](recherche-mesure.md)), et non la règle `SAME` de NVBench ([recherche-gpu.md](recherche-gpu.md), 12.4) ; `viper-probe` n'écrit que des enregistrements, les comparaisons reviennent à `viper-lab results`. **Espace de l'autoréglage** : 20 commutateurs (`larp_shader::SWITCHES`), 144 points dans l'étude exacte, 2 160 avec les valeurs inexactes ([autotuning.md](autotuning.md)), là où la recherche comptait 19 commutateurs et 96 affectations, avec des fidélités L0 à L3 au lieu de F0 à F5. **A/B en jeu** : six manches appariées au minimum, huit à dix recommandées, dans un ordre tiré au hasard dans chaque manche ([recherche-mesure.md](recherche-mesure.md), 8.5, malgré les « 9 à 10 répétitions » de sa section 4.9).
