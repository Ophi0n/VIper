# Audit de l'outillage existant, avant le laboratoire autonome

Audit en lecture seule, fait le 9 décembre 2026 sur `viper/autolab` (identique à `dev` en `c54db0d`) et sur la branche de résultats `viper/results/2026-12-09-rx6700xt` (base `bd18db8`). Rien n'a été compilé ni exécuté : les comptes de tests viennent du code (`#[test]`) et du journal du passage de CI `archived` (tête de `dev`). Les chemins sont relatifs à la racine du dépôt ; `G/` abrège `crates/larp-gpu/src/`, `emit/` abrège `crates/larp-shader/src/emit/`, `vir/` et `difftest/` sont sous `crates/larp-shader/`. Dans la section d'un outil, un nom de fichier nu est relatif au `src/` de cet outil (pour `difftest`, au dossier `difftest/`).

Objectifs de la nouvelle phase, référencés plus bas : **O1** catalogue de microbenchmarks CPU isolés ; **O2** laboratoire GPU dans `viper-probe` (timestamps, charges synthétiques, répétitions, chauffe, comparaison de variantes, lecture du code machine par RGA) ; **O3** formats de résultats, orchestrateur portable, historique, détection de régressions ; **O4** capture et rejeu (A : un shader et ses entrées ; B : le flux D3D12 après traduction ; C : les opérations du titre avant traduction, rejouées sur plusieurs versions) ; **O5** autoréglage des stratégies de traduction ; **O6** vérification SMT de réécritures locales ; **O7** fuzzing (couverture, tests métamorphiques).

## 1. `viper-lab` (`apps/viper-lab`)

**Rôle.** Statistiques statiques, hors jeu, des programmes console, de leur DXIL sous des stratégies nommées, et du code machine hôte via RGA. Dépend de `larp-shader`, `anyhow`, `blake3`, `clap` seulement (`apps/viper-lab/Cargo.toml:10-14`).

**Entrées.** Un dump `LARP_SHADER_SAVE` (`<hash>.<étage>.cdxil` et `.dxil` à côté ; lecture : `apps/viper-lab/src/dump.rs:61-81`, clé = 16 premiers chiffres hexadécimaux du BLAKE3 du conteneur + étage), des listings texte (`larp shader-info --disasm` ou fichiers de RGA), des `play.log`.

**Sous-commandes** (`apps/viper-lab/src/main.rs:38-169`) :

| Commande | Code | Écrit |
|---|---|---|
| `console <chemins> [--out]` | `console.rs` | `console.json` |
| `console <chemins> --opcodes [--mnemonics a,b]` | `console.rs:203-245` | `opcodes.json` |
| `translate <dump> --out <d> --strategy N… [--strategies-file] [--emit] [--jobs]` | `translate.rs:268-311` | `<d>/<stratégie>/dxil.json`, et les `.dxil` avec `--emit` |
| `worker` (caché) | `translate.rs:213-238` | une stratégie, dans l'environnement du processus |
| `isa <fichiers> [--out]` | `isa.rs` | `isa.json` |
| `backend rga <dossier> [--rga] [--asic gfx1031] [--amdxc] [--rga-arg]… [--rs-bin] [--out] [--jobs]` | `rga.rs:181-227` | `isa.json` et `isa/<hash>.<étage>/` (fichiers de RGA, `rga.log`) |
| `report <dossiers> [--out] [--baseline] [--card-times] [--top] [--max-*]` | `report.rs:732-808` | `report.json`, `report.md` ; code 1 si régression |
| `cardtimes <play.log>… [--programs] [--min-draws] [--top] [--out]` | `cardtimes.rs:1090-1135` | `cardtimes.md`, `cardtimes.json` |
| `calibrate <dossiers> [--isa-from] [--out]` | `calibrate.rs:246-285` | `calibration.md`, `calibration.json` |

**Formats.** JSON écrit par un module maison à clés triées, nombres flottants à trois décimales, même contenu = mêmes octets (`json.rs:1-19`). Chaque fichier porte un champ `kind` ; aucun ne porte de version de schéma.

| Fichier | Champs |
|---|---|
| `console.json` | `kind: console`, `programs{clé: listing \| {error}}` ; un listing : `instructions`, `classes{18 classes de classify.rs : scalar, vector, compare, select, min_max, unsigned_min, lane_read, scalar_load, buffer_load, image, lds, scratch, store, branch, waitcnt, legacy, f16, atomic}`, `vgprs`, `sgprs`, `wave`, `code_bytes` (`isa.rs:170-190`, `console.rs:15-35`) |
| `opcodes.json` | `kind: opcodes`, `programs`, `not_decoded`, `instructions`, `opcodes[{mnemonic, class, opcode, count, share_pct}]` (`console.rs:229-245`) |
| `dxil.json` | `kind: dxil`, `strategy` (`LAB_STRATEGY`), `translator` (`larp_shader::SOURCES`), `host{les 10 variables du modèle d'hôte}`, `switches{les variables de larp_shader::SWITCHES présentes}`, `programs{clé: {dxil_bytes, matches_dump, scalar_escapes, blocks, instructions, kinds{}, calls{}, max_live{total, int, float, bool, other, scalar, vector}, divergence{uniform{int, float, bool, other}, divergent{…}, branches{uniform, divergent}, phis{uniform, data, temporal, sync}, loads{uniform, divergent}}, partition{verdict, why, draw, own, own_mask, cons, coll, unproven, regions, regions_wide, wave_scalars, effects}} \| {error}}` (`translate.rs:65-238`) |
| `isa.json` | `kind: isa`, `programs{clé: listing \| {error}}`, `compiler{mode: rga-default \| amdxc, rga_args[], amdxc_bytes, amdxc_blake3 (16 hex)}` (`rga.rs:48-63`, `isa.rs:255-269`) |
| `report.json` | `kind: report`, `strategy`, `translator`, `host`, `switches`, `compiler` (recopiés), `totals{programs, console, translated, not_translated, host, console_and_host, partition[{verdict, why, programs, gpu_ms, regions, regions_wide, wave_scalars}], rows{nom: {console, host, factor}}, dxil{console_instructions, instructions, bytes, per_console, calls, divergence, scalar_escapes}}`, `ranking[clé]`, `programs{clé: {console, dxil, host, factors{instructions, vector, scalar, compare, select, loads, lane_read, vgprs, sgprs}, dxil_per_console, waves_per_simd{console, host}, gpu_ms, potential{value, weight, unit, factor, basis}}}` (`report.rs:99-318`) |
| `report.md` | sections Totals, Partition invariance, Ranking by optimisation potential, Not translated, Against the baseline (`report.rs:468-714`) |
| `cardtimes.json` | `kind: cardtimes`, `min_draws`, `logs[]`, `all` ; chacun : `frame_lines`, `kept`, `metrics{nom: {samples, median, mean, p5, p95}}`, `names_withheld`, `programs{}`, `zones{}`, `by_ms_after_present`, `draws_recorded`, `submissions_begun`, `critical_path` (`cardtimes.rs`, `Samples::json`) |
| `calibration.json` | `kind: calibration`, `strategies{nom: corrélations, ratios, verdict}` (`calibrate.rs:275`) |

**Tests.** 61 `#[test]` : `cardtimes.rs` 12, `report.rs` 10, `tests.rs` 8 (chaîne complète sur programmes synthétiques, dont `the_synthetic_programs_as_a_dump`, ignoré), `isa.rs` 7, `classify.rs` 5, `calibrate.rs` 5, `json.rs` 4, `rga.rs` 4, `main.rs` 3, `strategy.rs` 3. Les tests de `rga.rs` remplacent RGA par un script shell et sont `#[cfg(all(test, unix))]` (`rga.rs:229`) : ils tournent sur Linux et le Mac, jamais sous Windows. CI : 60 réussis et 1 ignoré dans le job `portable`, 56 et 1 dans le job `windows`.

**Portable ou non.** Tout est portable ; seul `backend rga` exige RGA, donc Windows en pratique.

**Défauts relevés.**

- `dxil.json` n'enregistre dans `switches` que les variables de `larp_shader::SWITCHES` (`translate.rs:218-229`). `LARP_AMD_WIDEN` n'y est pas (`crates/larp-shader/src/lib.rs:57-77`) : un `dxil.json` des stratégies `amd-widen-off`, `amd-widen-all` et `wave-flow-proven-no-widen` ne dit son réglage que par le nom de la stratégie. Le test `the_built_in_strategies_read` ne vérifie l'appartenance à `SWITCHES` que pour cinq stratégies (`strategy.rs:111-120`).
- Un worker hérite de tout l'environnement du shell (`translate.rs:291-294`) : un `LARP_*` oublié contamine silencieusement chaque stratégie. L'outil de manifeste de `larp-gpu` efface, lui, tous les `LARP_*` avant de traduire (`G/shader_manifest.rs:247-257`).
- `report --baseline` compare deux rapports sans vérifier qu'ils ont le même modèle d'hôte, la même stratégie, le même compilateur ni le même `asic` (`report.rs:352-435`, `774-777`).
- `isa.json` n'enregistre ni la version de RGA ni l'`--asic` (`rga.rs:48-63`).
- Le README est en retard sur le code et sur la première campagne : section « What is not verified » (`apps/viper-lab/README.md:257-281`) contredite par les résultats, liste de stratégies incomplète (signalé en 06, 6.1), `series-x.cmd` à l'étape 1 là où le protocole emploie `series-s.cmd`.
- `cardtimes` lit le `play.log` en recopiant les chaînes de format de `larp-gpu` (`cardtimes.rs:47-58`) : un changement de ligne dans `G/host.rs` casse la lecture sans qu'aucun test ne le voie (les tests lisent des lignes écrites d'après ces mêmes constantes).
- Les vagues par SIMD reposent sur trois constantes non confirmées (`report.rs:23-27`).
- `backend rga` lance RGA sans délai maximal (`rga.rs:121-123`) et sans filtre de programmes (15.4, point 3).

**Manques au regard des objectifs.** O3 : pas de version de schéma, pas de métadonnées d'exécution (commit du binaire, date, machine, environnement complet), une stratégie par rapport et une comparaison à la fois. O5 : une stratégie = un processus (Q1). O2 : rien de dynamique, ce sont des comptes statiques.

## 2. `viper-probe` (`apps/viper-probe`)

**Rôle.** Petits shaders de calcul sur un adaptateur D3D12 (carte ou WARP), sortie relue et jugée. Commandes (`src/commands.rs:17-27`, `src/cli.rs`) : `adapters`, `run <probe.hlsl>`, `run-dxil <conteneur> --cases`, `wave-layout --out`, `semantic --rows --out` ; chacune prend `--adapter hardware|warp|<n>`.

**Entrées.** HLSL compilé par `dxc` (`src/dxc.rs`), conteneurs DXIL de la preuve de concept, fichiers de cas (`case`, `constants`, entrées, sorties attendues ; `text.rs`), lignes de `VIR_PROBES_DUMP` (UTF-16 accepté).

**Sorties.** `run` : `<out>` (sortie `u0` en hexadécimal, `--row` mots par ligne), `<out>.json` `{adapter, dxc, probe, profile, entry, defines, groups, constants, rows}`, `.dxil`, `.rootsig` (`commands.rs:93-113`). `run-dxil` : lignes, `<out>.json` `{adapter, container, cases[null | raison]}`, `.rootsig` (`commands.rs:149-162`). `wave-layout` : `<variante>.rows.txt`, `wave-layout.json` `{adapter, dxc, verdict, why, variants[{variant, build, outcome}]}` (`commands.rs:363-377`). `semantic` : `semantic-results.txt` (`probe n a b c expected got`), `semantic.json` `{adapter, dxc, probes[], report}` (`commands.rs:440-450`). `adapter` : `{name, vendor, device, driver, dedicated_bytes, software, shader_model, …}` (`text.rs:194-212`). Le JSON est construit par concaténation de chaînes (`text.rs:127-155`), un second écrivain JSON distinct de celui de `viper-lab`.

**Tests.** 32 `#[test]` : 26 portables (`cli.rs` 4, `dxc.rs` 4 dont un `#[cfg(unix)]`, `layout.rs` 5, `text.rs` 5, `semantic.rs` 7, `fixtures.rs` 1) et 6 sur GPU, `#[cfg(all(test, windows))]` (`src/main.rs:18-19`, `src/gpu_tests.rs`) : liste des adaptateurs, liaisons, sonde de disposition des waves, lignes sémantiques, conteneurs de la preuve de concept, refus de `dxc`. Ils tournent sur la carte et sur WARP, l'un après l'autre (`gpu_tests.rs:32-37`).

**Portable ou non.** `gpu`, `commands`, `gpu_tests` sont `cfg(windows)` ; ailleurs `main` répond « it needs Windows » (`src/main.rs:31-34`). Dépendances `windows` limitées à la cible Windows (`Cargo.toml:15-24`).

**CI.** Job `windows` seulement (31 tests). Le job `portable` ne lance pas `viper-probe` alors que 26 de ses tests sont portables (`.github/workflows/ci.yml:159-163`).

**Défauts et limites.** Détaillés en Q3 : objets D3D12 refaits à chaque `run`, attente par sondage de la fence toutes les millisecondes, pas de timestamp, une seule exécution, trois liaisons fixes, objets volontairement fuités après un délai dépassé (`src/gpu.rs:461-474`). « Sous charge » n'est pas mesuré comme tel (README, Limitations).

**Manques.** O2 entier (temps, répétitions, chauffe, variantes) ; O4-A (liaisons d'un vrai programme du titre : tables de descripteurs, textures, samplers, signature racine du traducteur).

## 3. `viper-census` (`apps/viper-census`)

**Rôle.** Recense chaque conteneur `DXBC` à tout offset de fichiers ou dossiers, le DXIL d'origine (bitcode, talon `NOBC`, autre, absent), les parties et sortes `XDAT`, et sait réemballer un conteneur console en conteneur PC (`src/parts.rs`, `src/module.rs`). Entrée : `viper-census [--list] [--detail] <chemins>` (`src/main.rs:1-98`), fichiers de plus de 2 Gio sautés (`MAX_FILE`), archives empaquetées non lues.

**Sorties.** Texte seulement, sur la sortie standard ; aucun JSON ni CSV.

**Tests.** 29 `#[test]` (`census.rs` 7, `parts.rs` 6, `bitstream.rs` 5, `console.rs` 4, `module.rs` 3, `dxil.rs` 2, `ops.rs` 2), tous portables. CI : job `windows` seulement.

**Manques.** O3 (pas de sortie structurée). Utile à O4-A comme lecteur de conteneurs.

## 4. Banc différentiel, fuzzer, réducteur, corpus (`crates/larp-shader/difftest`)

**Rôle.** Deux interprètes de référence (console GFX10, `console.rs` ; DXIL émis, `dxil.rs`) comparent mot à mot ce que stockent des programmes de calcul : fixtures écrites à la main (`synthetic.rs`, `mod.rs`), programmes aléatoires (`gen.rs`), corpus (`corpus/`). Monté par `#[cfg(test)]` depuis `src/emit`, hors de l'empreinte des sources du traducteur.

**Points d'entrée.** Tests à chaque `cargo test -p larp-shader` : seeds 0 à 299 avec et sans passes (`fuzz.rs:394-435`), corpus (`fuzz.rs:440-468`), partition (500 seeds). Tests ignorés servant d'outils : `fuzz::campaign` (`fuzz.rs:509-577`), `the_program_of_a_seed`, `the_least_of_a_file` ; variables `LARP_FUZZ_SEEDS`, `_START`, `_SECONDS`, `_PASSES`, `_REDUCE`, `_KEEP`, `_GATE`, `_FILE`, `LARP_PARTITION_SEEDS`.

**Générateur** (`gen.rs`). 159 opcodes (`gen.rs:198-358`) : VOP2, VOP1, VOP3, VOPC (flottants et entiers), SOP2, SOP1, SOPC, SOPK, sur 8 VGPR et 4 SGPR de données. Contrôle : régions masquées sous trois formes (`Mask`, `If`, `Flip`, comme LLVM), branchements scalaires, boucles uniformes (`Repeat`), boucles par lane testées avant ou après (forme LLVM), `break` (`gen.rs:103-144`, `1097-1185`) ; profondeur 4 ; 4 à 31 instructions (`gen.rs:1193`) ; wave64 dans 35 % des seeds, 64 threads dans 75 % (sinon 1, 7, 33 ou 40). Mémoire : chargement d'un tampon d'entrée indexé (`v & 15`), stockage dans 13 colonnes de sortie, aller-retour par une colonne scratch ; constantes racine. Une seed sur 8 lit des scalaires de wave (zone connue W1), une sur 5 commence par des produits legacy de facteurs connus (`gen.rs:720-724`). Exclus par construction : `v_fma_f32` et les produits fusionnés, conversions flottant vers entier, réciproques, racines, `v_fract`, `v_med3_f32`, modificateurs d'opérandes, 16 et 64 bits, DPP/SDWA, LDS, images, samplers, chargements scalaires de mémoire du titre, étages autres que le calcul (README, « What is not covered »).

**Verdicts et comptes.** `agree`, `disagree: <sorte>`, `known: <zone>`, `refused: <construction>`, `unsupported: <opération>`, `invalid` (`fuzz.rs:76-129`). Chaque programme tourne sur 4 dispatchs (`fuzz.rs:156-178`) et sur 1 à 4 tailles de wave hôte (`fuzz.rs:270-276`). Le worker écrit une ligne TSV par seed `FUZZ\t<seed>\t<digest du module>\t<verdict>` et `KEPT\t…` pour chaque réduction (`fuzz.rs:482`, `488`) ; la campagne imprime un tableau verdict par ensemble de passes et la ligne « translations that differ » (`fuzz.rs:546-569`). Rien n'est écrit dans un fichier en dehors du corpus. Le test rapide n'exige que la moitié des programmes comparés (`fuzz.rs:418`).

**Comparés contre générés** (campagne rapportée en 06, 6.4, 60 000 seeds par ensemble de passes) : `agree` 8 720 (14,5 %) ; `known` 48 390 (80,7 %), dont dénormaux 37 777 (63 %, comparés exactement sous le choix « dénormaux gardés »), première lane hors waves console 9 679 (16,1 %, égalité exigée seulement sur la taille de wave console), scalaire de wave 934 (1,6 %, différence tolérée si elle égale l'exécution thread par thread) ; `refused` 2 881 (4,8 %, non comparés) ; `disagree` 9. Comparés sans réserve sur toutes les tailles : 46 497 (77,5 %).

**Couverture.** Aucune mesure : ni opcodes émis par campagne, ni chemins du traducteur atteints (aucune occurrence de compteur ou d'instrumentation dans `difftest/`). Le recensement du dump du titre (`results/06-opcodes.md`) montre que `v_fmac_f32` et `v_fma_f32` font 14,5 % des instructions statiques du titre ; le générateur n'en émet aucune.

**Réducteur** (`reduce.rs`). Delta debugging sur l'arbre : dispatch (un thread, moins de threads, waves de 32, constantes à 0), listes par moitiés, régions simplifiées, sources à 0 ou 1 ; 3 000 essais au plus (`fuzz.rs:354`) ; minimum local.

**Corpus.** 19 fichiers texte (`text.rs:1-25` pour la grammaire ; en-tête `seed`, `passes`, `verdict`) : 4 `agree`, 6 `disagree`, 6 `known`, 3 `refused` ; et `corpus/partition/` pour l'analyse de partition.

**Partition** (`partition.rs`). Règles sur programmes écrits à la main, test métamorphique (huit découpages du groupe, dont trois mélangés), forme élargie contre la console.

**Tests.** 64 `#[test]` dont 4 ignorés : `partition.rs` 19, `mod.rs` 15, `fuzz.rs` 13, `reduce.rs` 5, `gen.rs` 4, `dxil.rs` 4, `text.rs` 2, `console.rs` 1, `synthetic.rs` 1. Ils font partie du binaire de tests de `larp-shader` (177 réussis et 7 ignorés sous Windows en 137 s, 158 et 5 sous Linux en 107 s, profil de test non optimisé).

**Processus par réglage.** Le harnais relance le binaire de test pour chaque réglage lu une fois par processus (`difftest/mod.rs:649-677`, `alone` et `child`) ; la campagne lance un processus par ensemble de passes et un pour le portail (`fuzz.rs:516-535`).

**Manques.** O7 : pas de couverture, pas de guidage par la couverture, opcodes dominants du titre exclus, campagne jamais lancée en CI, résultats de campagne non archivés (les chiffres de 06 viennent de « rapports d'ingénierie »). Le métamorphique existe pour la partition seulement. O5 : le portail `LARP_FUZZ_GATE` est déjà le juge d'exactitude d'une stratégie, mais lancé à la main.

## 5. L'IR typée `vir` (`crates/larp-shader/vir`)

**Rôle.** Preuve de concept montée en test seulement (`vir/mod.rs:1-36`) : une table de sémantique par opcode et des outils qui en dérivent (effets, vérificateur de classes, interprète, abaissement DXIL partiel, règles de réécriture, sondes matérielles).

**Expression de la sémantique.** En données. `Entry` = rôles des opérandes, liste de `Write{dst, class, value: Expr}`, drapeau MODE, citations (`vir/spec.rs`). `Expr` est un arbre fermé : `Src`, `Old`, `Scc`, `Vcc`, `Exec`, `Imm`, `Un` (8 opérations), `Bin` (22), `Tri` (3), `Cmp` (14 conditions × 3 types), `Select`, `Masked`, `Broadcast`, `FirstLane`, `AsMask`, `MaskWord`, `MaskBit`, `Any`, `Ballot`, `Both`, `Load(Region, k)` (`vir/spec.rs:184-236`). La table est construite par des fonctions Rust qui assemblent ces arbres (`vir/table.rs:81-99`, `424-427`) ; ni macro ni fermeture dans les entrées. Le sens des primitives est du code Rust, une fois, dans `vir/interp.rs:63-164` (`un`, `bin`, `tri`, `holds`, `pure`). 107 entrées (55 hors comparaisons, 52 comparaisons ; `docs/viper/12-ir-typee.md:34`).

**Règles.** 21 règles (`vir/rules.rs:138-176`), 12 attendues justes et 9 « wrong » attendues réfutées, avec des faits (`Fact::FiniteNonZero`, `NeverTiny`, `Clean`, `Finite`, `vir/rules.rs:18-40`). Vérifiées par énumération des valeurs spéciales puis tirages aléatoires (`vir/rules.rs:88-108`) ; l'en-tête dit lui-même qu'un solveur SMT déciderait sur toutes les entrées (`vir/rules.rs:4-11`).

**Tests.** 12 `#[test]` dans `vir/tests.rs`, dont `dump_the_emissions` ignoré.

**Manques.** O6 : encodage SMT à écrire (Q5). La table décrit les opcodes console ; les passes de nettoyage du vrai traducteur (`src/emit/bitcode/opt`) opèrent sur le module DXIL, que `vir` ne décrit pas.

## 6. Scripts de banc (`scripts/bench`)

**Rôle.** Alternance A/B/A/B de lancements du jeu et résumé. `Run-Bench.ps1` (`-PackageA/-PackageB` ou `-Package`, `-EnvA/-EnvB`, `-Runs 3`, `-Seconds 180`, `-Label`, `-Launcher series-s.cmd`, `-MinDraws 2000`, `-OutDir bench`, `-WhatIf`) ; `Summarize-Bench.ps1` (`-Path`, `-MinDraws`, `-SelfTest`).

**Sorties.** Par passe `<OutDir>\<Label>\<A|B>-<n>\play.log` et `run.json` `{label, side, run, package, launcher, env, larpSha256, buildInfo, started, worldRunning, finished, seconds, minDraws, ended}` (`Run-Bench.ps1:152-166`). Résumé : `summary.csv` (lignes côté, passe ou `all`, métrique, échantillons, médiane, moyenne, p5, p95) et `summary.md` (`Summarize-Bench.ps1:125-182`, `262-264`).

**Défauts.** Jamais exécutés à notre connaissance (06, 6.6 ; 15, en tête). Règle de bruit : écart des médianes de côté contre le plus grand écart entre médianes de passes d'un côté (`Summarize-Bench.ps1:155-172`), sans test statistique ni intervalle. `summary.md` ne lit que `A-1\run.json` et `B-1\run.json` (`Summarize-Bench.ps1:193`). `run.json` n'a ni pilote, ni carte, ni réglages du jeu, ni commit hors `BUILD-INFO.txt`. Pas d'arrêt sur retrait du périphérique, pas de mode « référence seule », pas de préchauffage (15.4, points 6 et 7). Windows PowerShell 5.1 seulement. La CI ignore `scripts/**` (`ci.yml:7`, `10`) et ne lance pas le self-test ; un test de `viper-lab` relit les échantillons (`the_bench_scripts_samples_give_the_numbers_its_self_test_checks`).

**Manques.** O3 (orchestrateur portable, formats, historique) et O1 (rien pour les microbenchmarks).

## 7. Instrumentation de `larp-gpu`

**Commutateurs de performance** (`G/perf_flags.rs`). Treize fonctions, chacune un `OnceLock` lu une fois : actives par défaut et coupées par `0`/`off` (`env_bool`, `perf_flags.rs:8-15`) ou opt-in (`env_opt_in`, `:20-26`), chacune journalisée une fois comme `perf: <libellé> (<VAR>)` en `info`. Interrupteurs : `LARP_FAST_HEAP_TABLES`, `LARP_OPT_COPY_BATCH`, `_VIEW_MIRROR`, `_LIST_REUSE`, `_RELEASE_HELD`, `_SAMPLER_STANDS`, `_INPUT_SAME`, `_DRAW_TALLY`, `_PIPELINE_KEEP`, `_CARD_CLOCK`, `LARP_FED_GPU_UPLOAD` (opt-in), `LARP_GEOMETRY_WHOLE` ; nombres `LARP_SPARSE_IDLE_MS`, `LARP_LATE_MOST` (`perf_flags.rs:134-162`).

**Lignes de journal.** Toutes les 5 s (`G/host.rs:13451`) : ligne d'image `N fps, X ms/frame (Y ms preparing: copies … ms … MB; Z ms on the GPU; … ms copying back … MB), D draws/frame; dropped per frame: … without a host pipeline (M being made), … indirect executions` (`G/host.rs:13554-13559`), « times between presents » (`G/host.rs:13246`), puis `cardzones::report` et `shadow::memory_line` ; en build `diagnostics`, des lignes `debug` en plus (`G/host.rs:13565-13579`). Au démarrage : `host device: wave lanes`, `host device: shaders translated for waves of this many lanes` (`G/host.rs:2002`, `2012`) et les sondes de l'hôte.

**Temps de la carte** (`LARP_CARD_TIMES`, `G/cardzones.rs:107-110`). Timestamps par liste (4 095 marques avec le réglage, 255 pour Tracy seul, `:126-128`), tas de requêtes et résolution (`:245-342`), rapport par programme dans le journal. Coûte du temps d'image (07, étape 3). La soumission anticipée est active par défaut ; `LARP_GPU_TIMING` la coupe (`G/host.rs:4053-4056`).

**Tracy** (`crates/larp-tracy`). Feature `tracy` de `larp`, rien sans elle (`crates/larp-tracy/src/lib.rs:1-25`) ; 120 `zone!`, 60 `zone_fine!` (avec `LARP_TRACY_FINE=1`), 19 `plot!`, `frame_mark`, `CardRow` (zones au temps de la carte), dans 42 fichiers. Aucune construction de CI ne l'active ; aucun outil ne lit une capture `.tracy`.

**Captures de diagnostic.** `LARP_CAPTURE` (PNG des images présentées, `G/capture.rs:1-20`), `frame-<n>-ops.txt` (une ligne par draw, dispatch, copie, avec `diagnostics`, `G/capture.rs:105-113`), `LARP_RECORD=<hash>` (`G/passrec.rs:1-25` : textures avant et après, constantes, fichiers PRB1), `LARP_SHADER_SAVE` (`G/pipeline.rs:167`), corpus `pipelines\created-shaders.bin` du cache (lu par `G/shader_manifest.rs`). Aucun de ces fichiers ne se rejoue.

**Manques.** O3 : la seule sortie en jeu est du texte libre ; ni JSON, ni CSV, ni ETW. O4 : aucune capture rejouable.

## 8. Intégration continue

`.github/workflows/ci.yml`, détails en Q6. Deux jobs : `windows` (build release, build diag, paquet, artefacts, `cargo test --workspace`, Clippy non bloquant) et `portable` (tests de `larp-shader`, `larp-formats`, `larp-pipeline`, `larp-core`, `larp-pe`, `viper-lab`). Ne déclenche que sur `dev` ; ignore `**.md`, `docs/**`, `scripts/**`. Aucun test ignoré, aucune mesure, aucun artefact des outils du laboratoire.

## 9. La branche de résultats `viper/results/2026-12-09-rx6700xt`

Huit commits au-dessus de `bd18db8`, un par étape (`results: step 1` … `Report offline shader comparisons and prioritized ISA`), quinze fichiers sous `results/` :

| Fichier | Contenu | Écrit par |
|---|---|---|
| `00-environment.md` | date, carte, pilote 32.0.21045.29003, Adrenalin 26.11.2, `amdxc64.dll` 8.18.10.0500, CPU, mémoire, Windows 11 build 26200, Rust 1.98.1, DXC (SDK 10.0.26100.0), commit, passage de CI archived, RGA 2.15.0.30, réglages du jeu, Record & Stream | l'agent, à la main |
| `01-tests.md` | tests du workspace par binaire (544 réussis, 32 ignorés), tests ciblés sur la carte, quatre microbenchmarks | l'agent |
| `02-census.md` | sortie texte de `viper-census` | outil, recopiée |
| `03-probes.md`, `03-probes/listings.csv` | `wave-layout`, `semantic`, listings RGA des sondes (`Probe, Compiler, Expected, Present, Observed, InstructionsWithoutPadding, VectorOpcodes`) | sortie d'outil résumée ; CSV de l'agent |
| `04-synthetic.md`, `04-synthetic/isa.csv` | RGA sur les six programmes synthétiques (`Compiler, Strategy, Program, Key, ReportInstructions, InstructionsWithoutPadding, VGPRs, SGPRs, LegacyMultiplyCount`) | l'agent, depuis les CSV de RGA |
| `04-vir-emit.md` | `run-dxil` sur les douze conteneurs | l'agent |
| `05-card-times.md`, `05-cardtimes.json` | `viper-lab cardtimes` sur le `play.log` | outil (le JSON est le seul fichier produit tel quel par un outil du dépôt) |
| `06-calibration.md` | `viper-lab calibrate`, valeurs corrigées à la main | outil et agent |
| `06-offline.md`, `06-priority-table.csv`, `06-ranking-base.csv` | traduction du dump, RGA sur huit programmes prioritaires, classement | l'agent, schémas CSV propres (26 et 20 colonnes) |
| `06-opcodes.md` | `console --opcodes` résumé | l'agent |

**Métadonnées présentes.** Environnement global dans `00-environment.md` seulement : commit, numéro de passage de CI, pilote, version du compilateur du pilote, RGA, DXC, Rust, OS, CPU, mémoire, réglages du jeu.

**Ce qui manque pour comparer deux campagnes.** Aucun fichier ne dit quelle commande exacte l'a produit ni sous quel environnement `LARP_*`/`LAB_*` ; les JSON bruts du laboratoire (`console.json`, `dxil.json`, `isa.json`, `report.json`, `opcodes.json`, `calibration.json`) sont restés sur la machine, sauf `05-cardtimes.json` ; les CSV sont des schémas inventés par l'agent, différents d'un fichier à l'autre ; l'identité du dump (liste des hachages) et du `play.log` (empreinte) n'est pas gardée ; l'état du cache (froid, ici), l'horloge et l'état d'alimentation de la carte, la charge de fond, la température ne sont pas notés ; le trajet joué n'a pas été vérifié (`05-card-times.md`). Rien n'est lisible par un outil sans réécriture.

## 10. Documents 06, 07, 11, 15

`06-laboratoire.md` est la fiche des outils (à jour sur le code sauf les comptes de tests, relevés avant le fuzzer). `07-protocole-de-mesure.md` est le protocole manuel par étapes ; son avertissement initial (« Rien de ce protocole n'a encore été exécuté », ligne 5) est périmé depuis la première campagne. `11-campagne-de-mesure.md` et `15-campagne-cache-chaud.md` sont des textes de campagne pour l'agent du propriétaire, avec leurs règles de décision ; 11.4 et 15.4 listent l'outillage manquant. Les onze points de 15.4 recoupent cet audit : pas de total pondéré par le temps de carte (1), pas de compte de gardes retirées (2), pas de filtre de programmes pour RGA (3), signatures racine non vérifiées par stratégie (4), lignes d'état de `play.log` lues à la main (5), pas de préchauffage (6), `Run-Bench.ps1` sans référence seule ni arrêt sur retrait (7), pas de comparaison d'images (8), `viper-census` aveugle aux archives empaquetées (9), pas de lien entre entrées de sonde et registres du listing (10), pas de retraduction par un ancien traducteur (11). Le point 11 est exactement le rejeu sur plusieurs versions (O4-C) ; le point 5 est le format de sortie structuré (O3).

## Q1. Les options du traducteur

**Comment elles sont lues.** Par des fonctions libres de `larp-shader`, sans valeur passée au traducteur. Trois régimes coexistent :

| Régime | Variables | Où |
|---|---|---|
| `OnceLock` lu à la première traduction du processus | `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES` (défaut actif sous Windows, inactif sous Wine, `windows_switch`) | `crates/larp-shader/src/emit/mod.rs:221-227`, `242-245`, `255-258` |
| | `LARP_SCALAR_MEMORY`, `LARP_WAVE_FLOW`, `LARP_SHADER_OPT` | `emit/mod.rs:287-294`, `307-310`, `329-332` |
| | `LARP_SHADER_LOOP_LIMIT`, `LARP_LOOP_REPORT` (build `diagnostics`), `LARP_NO_LIVE_QUADS`, `LARP_MESH_EDGE_FLAGS` | `emit/mod.rs:168-177`, `191-196`, `711-712`, `1325-1326` |
| | `LARP_FAST_LEGACY_MUL=guarded`, `LARP_LEGACY_MUL_FORM`, `LARP_LEGACY_MUL_PROOFS`, `LARP_FMA_FORM`, `LARP_AMD_WIDEN`, `LARP_MESH_COUNTS` | `emit/lower.rs:2240-2243`, `2279-2282`, `2293-2300`, `2337-2344`, `2571-2578`, `172-177` |
| Relues à chaque appel (`std::env::var`, parfois avec allocation) | `LARP_FAST_LEGACY_MUL=1`, `LARP_BVH_FENCES`, `LARP_HEAP_FIRST_LANE`, `LARP_DEFER_DISCARDS`, `LARP_HEAP_NONUNIFORM`, `LARP_NATIVE_HALF_OPS` | `emit/lower.rs:2226-2231`, `2376-2382`, `2418-2427`, `2437-2439`, `2460-2473` ; `emit/half_convert.rs:28-34` |
| Atomiques globaux posés par l'appelant (modèle d'hôte) | `set_host_amd`, `set_host_rdna2`, `set_host_rdna4`, `set_host_max_wave`, `set_view_heap_limit`, `set_view_title_limit`, `half_convert::set_native`, `_ops`, `_min_max`, `set_learned_no_live_quads` (`OnceLock`, le premier appel tient) | `emit/lower.rs:2197-2220`, `2384-2404`, `2650-2652` ; `emit/shader.rs:271-290` ; `emit/half_convert.rs:8-43` ; `emit/mod.rs:611-617` |

Les variables de la troisième ligne sont donc modifiables en cours de processus et lues au milieu d'une traduction : un changement d'environnement pendant une traduction parallèle change le résultat. `crate::SWITCHES` (`src/lib.rs:57-77`) nomme `LARP_HOST_WAVE`, que rien ne lit, et omet `LARP_AMD_WIDEN` (clé par programme, voir plus bas) et `LARP_NO_LIVE_QUADS` (clé à part). Le jeu pose le modèle d'hôte à la création du périphérique (`G/host.rs:2013`, `2043`, `2070`, `2090-2093`, `G/descriptor.rs:23-24`), `larp translate` le lit dans `LARP_HOST_*` (`apps/larp/src/translate.rs:187-201`), `viper-lab` dans `LAB_HOST_*` (`apps/viper-lab/src/translate.rs:29-63`) : trois conventions pour la même chose.

Des surcharges existent, mais pour les tests : `TEST_SCALAR_MEMORY`, `TEST_LEGACY_MUL_PROOFS`, `TEST_FMA_FORM`, `TEST_HOST_AMD`, `TEST_HOST_WAVE32`, tous `#[cfg(test)] thread_local!` (`emit/mod.rs:260-264`, `emit/lower.rs:2208-2220`, `2284-2288`, `2330-2334`, `2640-2645`). Et le traducteur emploie déjà des portées par thread pour ses variantes internes : `with_quad_mask`, `with_forced_wave32`, `with_lane_pairs` et sept autres (`emit/lower.rs:2654-2667`, `2766-2801`, `2861-2888`), ainsi que `bitcode::stats::translate`, qui installe un état par thread autour de `emit::translate` (`emit/bitcode/stats.rs:89-126`).

**Comment `viper-lab` fait varier les stratégies.** Une stratégie est un nom et une liste `CLÉ=VALEUR` (`apps/viper-lab/src/strategy.rs:8-35`, fichier de l'utilisateur `:39-93`). `translate::run` relance son propre exécutable en sous-commande cachée `worker`, une fois par stratégie, avec l'environnement de la stratégie ajouté à celui du shell et `LAB_STRATEGY` (`translate.rs:276-303`). Le worker pose le modèle d'hôte (`translate.rs:52-63`) puis traduit sur `--jobs` threads (`translate.rs:213-217`). L'en-tête le dit : « The translator reads its switches once per process » (`translate.rs:4-6`). Le même contournement existe trois autres fois : `crates/larp-shader/difftest/mod.rs:649-677` (`alone`, `child`), `crates/larp-shader/difftest/fuzz.rs:516-535` (un processus par ensemble de passes et pour le portail), `G/shader_manifest.rs:240-262` (un processus par profil d'hôte, qui efface d'abord tous les `LARP_*`).

**Un processus peut-il traduire le même programme sous N stratégies aujourd'hui ?** Non pour toute stratégie qui touche un commutateur `OnceLock` (la plupart des stratégies intégrées : `no-loop-exit`, `opt-0`, `legacy-*`, `fma-*`, `scalar-memory`, `amd-widen-*`, `wave-flow-*`). Oui, mais de façon fragile, pour le modèle d'hôte (atomiques) et pour les six variables relues à chaque appel, en modifiant l'environnement entre deux traductions séquentielles (`std::env::set_var` est `unsafe` en édition 2024 et n'est pas sûr avec d'autres threads).

**Le plus petit changement.** Un type de valeur et une portée par thread, sur le modèle de `with_quad_mask` :

1. `emit/options.rs` : `pub struct Options` regroupant les réglages bruts (tri-états `Option<bool>` là où le défaut dépend de l'hôte : `LARP_HEAP_FIRST_LANE`, `LARP_BVH_FENCES`, `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES`, `LARP_NATIVE_HALF_OPS` ; énumérations existantes `LegacyMul`, `FmaForm`, `NoLiveQuads` ; listes `amd_widen`, `heap_nonuniform` ; `shader_opt`, `loop_limit`…) et un `HostModel` (amd, rdna2, rdna4, max_wave, limites du tas de vues, trois drapeaux demi-flottant). `Options::from_env()` réutilise les fonctions d'analyse déjà là (`parse_shader_opt`, `parse_legacy_mul_form`, `parse_fma_form`, `parse_amd_widen`, `parse_heap_nonuniform`, `parse_no_live_quads`, `windows_switch`) et se garde dans un `OnceLock` : les défauts actuels restent ceux de l'environnement.
2. `thread_local! { static SCOPED: RefCell<Option<Options>> }` et `pub fn translate_with(container, &Options)`, qui installe la portée, appelle `translate` et restaure (comme `stats::translate`).
3. Chaque accesseur (une trentaine de fonctions courtes : celles du tableau ci-dessus) lit `SCOPED`, sinon `from_env()`, sinon l'atomique d'hôte. Les sites d'appel ne changent pas : environ 80 lectures dans une douzaine de fichiers, concentrées dans `emit/lower.rs`, `emit/mod.rs`, `emit/shader.rs`. Les `TEST_*` disparaissent au profit de `translate_with`.

Effet : `viper-lab` traduit N stratégies dans un processus et sur plusieurs threads ; le fuzzer et le portail aussi ; le worker et `alone/child` deviennent inutiles. Coût estimé : 250 à 400 lignes, aucune modification de `lower` au-delà des accesseurs. Variante plus propre mais plus large : porter `&Options` dans `Lower`/`Shader` ; à garder pour plus tard.

**Interaction avec la clé du cache.** La clé est `build()` (`G/shader_cache.rs:207-260`), mise en `OnceLock` une fois par processus : BLAKE3 soit des sources (`larp_shader::SOURCES`, digest des `.rs` de `crates/larp-shader/src` sans commentaires ni tests, hors données des règles par hachage, `crates/larp-shader/build.rs`), soit de l'époque et des révisions vérifiées par l'outil de manifeste (`emit/key.rs:1-24`), plus `host_values` (`G/shader_cache.rs:79-135`) : version du paquet, limite de boucle, limites du tas de vues, onze booléens lus par les accesseurs (`:93-105`), `host_max_wave`, liste des programmes non uniformes, chaque nom de `SWITCHES` avec la valeur brute de l'environnement (`:117-124`), `LARP_NO_LIVE_QUADS` résolu, `shader_opt`. Par entrée s'ajoutent le mode wave32, le drapeau diagnostics, le digest des règles par hachage qui s'appliquent au programme et un octet par programme pour la liste apprise et `LARP_AMD_WIDEN` (`:454-471`).

Conséquences : (a) ajouter `options.rs` dans `src` change `SOURCES`, donc retraduit tout une fois chez chaque joueur et rend le manifeste caduc jusqu'à sa régénération (comme tout changement de code) ; (b) si le jeu continue d'utiliser `from_env()`, `host_values` peut rester octet pour octet identique et la clé ne bouge pas au-delà de (a) ; (c) dès qu'un processus traduit avec des `Options` autres que celles de l'environnement et passe par le cache (le laboratoire n'y passe pas : il appelle `stats::translate` directement), la clé doit être calculée à partir de la valeur `Options` résolue et entrer dans la partie par entrée (`cached`), pas dans `build()`. Le hachage des valeurs résolues serait aussi plus juste que celui des chaînes brutes (aujourd'hui `LARP_LOOP_EXIT=1` et non défini donnent deux clés pour la même traduction sous Windows, et `LARP_HOST_WAVE` entre dans la clé sans effet). Pour l'autoréglage (O5), un choix par programme a déjà un mécanisme : les règles par hachage (`emit/by_hash.rs:1-30`, `emit/by_hash/*.rs`), clés par programme via `rules_for` (`G/shader_cache.rs:410`) ; une table de stratégies par programme livrée là ne retraduit que les programmes qu'elle touche.

## Q2. Formats de sortie

Le détail par outil est en 1 à 6 ; récapitulatif :

| Producteur | Structuré | Texte |
|---|---|---|
| `viper-lab` | JSON maison à clés triées : `console.json`, `opcodes.json`, `dxil.json`, `isa.json`, `report.json`, `cardtimes.json`, `calibration.json` | `report.md`, `cardtimes.md`, `calibration.md` ; fichiers de RGA sous `isa/` |
| `viper-probe` | JSON par concaténation : `<out>.json`, `wave-layout.json`, `semantic.json` | lignes hexadécimales, `*.rows.txt`, `semantic-results.txt` ; `.dxil`, `.rootsig` |
| `viper-census` | aucun | sortie standard |
| fuzzer | aucun fichier ; TSV sur la sortie standard (`FUZZ`, `KEPT`) | tableau imprimé ; corpus en texte |
| scripts de banc | `run.json`, `summary.csv` | `summary.md` |
| `larp-gpu` | aucun | `play.log` (lignes de `tracing`), `frame-<n>-ops.txt`, PNG, PRB1 binaires |
| CI | artefacts `larp-release`, `larp-diag` avec `BUILD-INFO.txt` (commit, ref, branche, date, rustc, profil, dxc ; `ci.yml:84-104`) | journaux |

Métadonnées enregistrées par les outils : `dxil.json` porte le digest des sources du traducteur, le modèle d'hôte et une partie des commutateurs ; `isa.json` le mode de compilateur et l'empreinte de la DLL ; `viper-probe` l'adaptateur (nom, identifiants, pilote, mémoire, modèle de shader, lanes) et la version de `dxc` ; `run.json` le SHA-256 de `larp.exe` et `BUILD-INFO.txt`. Manquent partout : une version de schéma ; le commit et l'état propre ou non du binaire qui a produit le fichier (seul `LARP_VERSION`, `git describe`, est connu de `larp`, `apps/larp/build.rs:39-58`) ; la ligne de commande et l'environnement complet ; la machine (CPU, carte, pilote) dans les fichiers du laboratoire ; la version de RGA et l'`asic` ; l'état du cache de shaders ; un identifiant de corpus (dump) ; des répétitions et une dispersion pour tout ce qui est temps. La branche de résultats (section 9) ajoute ces informations une fois, à la main, en Markdown, et ne garde presque aucun fichier d'outil.

## Q3. La couche D3D12 de `viper-probe`

**Ce qui existe** (`apps/viper-probe/src/gpu.rs`). Fabrique DXGI 6, adaptateurs par préférence de performance (`:25-42`), WARP par `EnumWarpAdapter` (`:70`), adaptateur matériel = premier non logiciel (`:72-74`). Périphérique `D3D12CreateDevice` au niveau 12_0, couche de débogage avec `LARP_D3D12_DEBUG` (`:117-131`), modèle de shader interrogé de 6.9 vers le bas (`:79-99`), lanes par `OPTIONS1`, version du pilote par `CheckInterfaceSupport` (`:105-116`) ; 6.6 exigé (`:158-169`). Le périphérique est enveloppé dans `larp_shader::emit::host::Host` (`crates/larp-shader/src/emit/host.rs:15-17`, feature `host`), qui fournit aussi `compute_pipeline_with` (`:253`). Signature racine fixe : 4 constantes `b0`, SRV racine `t0`, UAV racine `u0`, espace 0 ou `ROOT_CBV_SPACE` pour un conteneur du traducteur (`gpu.rs:185-262`). Ressources : tampon d'upload pour l'entrée, tampon par défaut UAV pour la sortie, tampon de relecture d'une copie par dispatch (`:264-323`, `400-412`). `run` crée à chaque appel une file DIRECT, un allocateur, une liste, une fence (`:413-432`), enchaîne pour chaque dispatch constantes, `Dispatch`, transition vers COPY_SOURCE, `CopyBufferRegion`, transition retour (`:437-456`), exécute, attend la fence par sondage toutes les millisecondes avec contrôle du retrait (`:348-375`, 120 s au plus), relit (`:476-488`).

**Compilation HLSL** (`src/dxc.rs`). `dxc` désigné par `DXC`, sinon le plus récent des Windows Kits, sinon `dxc` du PATH (`:37-46`) ; version par `--version` (`:66-81`) ; `dxc -nologo -T <profil> -E <entrée> -D… <source> -Fo <sortie>` (`:85-117`) ; un conteneur laissé sans hachage reçoit celui du traducteur (`container_digest`, `:51-58`).

**WARP.** Les six tests GPU tournent sur la carte et sur WARP s'ils existent, l'un après l'autre (`gpu_tests.rs:32-52`) ; sur un runner hébergé, WARP seul. Pas de charge sur un adaptateur logiciel (README, Limitations). `larp-shader` choisit WARP pour ses propres tests GPU avec `LARP_WARP=1` (`crates/larp-shader/src/emit/host.rs:67`).

**À ajouter pour O2.**

- Une session persistante : file, allocateur, liste, fence et tampons créés une fois et réutilisés (`Reset` de l'allocateur et de la liste) ; attente par `SetEventOnCompletion` au lieu du sondage.
- Timestamps : tas `D3D12_QUERY_HEAP_TYPE_TIMESTAMP` de 2 × N entrées, `EndQuery` juste avant et juste après chaque `Dispatch`, barrière UAV entre dispatchs plutôt qu'une copie dans la zone mesurée, `ResolveQueryData` vers un tampon de relecture, `GetTimestampFrequency` de la file, éventuellement `GetClockCalibration`. Le code de référence existe déjà dans `G/cardzones.rs:245-342`.
- Répétitions et chauffe : K exécutions écartées, puis N mesurées, en lots dans une liste et sur plusieurs soumissions.
- Comparaison de variantes : plusieurs pipelines (variantes HLSL par `-D`, ou conteneurs DXIL du traducteur sous plusieurs stratégies) entrelacés A/B/A/B dans la même session ; médiane, MAD, intervalle par bootstrap ; verdict « indistinguable » quand les intervalles se recouvrent. La statistique est du code portable, testable sur le Mac.
- Un format de sortie versionné (adaptateur, pilote, `dxc`, variantes, réglages, échantillons bruts).
- Limites à documenter : horloges variables sur une carte grand public (`SetStablePowerState` exige le mode développeur de Windows), WARP n'a aucune valeur de temps.

Taille : de l'ordre de 500 à 700 lignes (150 à 250 dans `gpu.rs`, 150 pour une commande `time` dans `cli.rs` et `commands.rs`, 100 pour la statistique, 100 à 150 de tests dont un test WARP des timestamps en CI). Le rejeu de niveau A d'un vrai programme du titre est un chantier distinct et plus gros : tas de descripteurs, textures et samplers, signature racine propre au programme (aujourd'hui exportée seulement par `LARP_ROOT_DUMP`, `crates/larp-shader/src/emit/host.rs:235`), contenu des tampons capturé en jeu ; plus de 1 000 lignes.

## Q4. Où entrent les opérations D3D12.X (capture de niveau C)

Cette réponse s'appuie en partie sur une lecture déléguée de `larp-gpu` et `larp-hle` ; les points structurants ont été vérifiés (`G/lib.rs:1-7`, `G/host.rs:2016-2032`, `G/queues.rs:1-6`, `G/queue.rs:231`, `763`, `G/host.rs:6589`, `9058`, `9429`, `G/list.rs:894`, `902`, `crates/larp-gpu/Cargo.toml:14-31`).

**Pas de flux de paquets.** Le code inliné du titre écrit des paquets tant que le pointeur d'écriture est sous une limite ; la couche garde les limites à zéro, donc chaque commande arrive comme un appel de méthode (`G/lib.rs:3-7`, `G/list.rs:1-6`, `101-103`). Aucun analyseur PM4.

**`larp-hle` ne fait presque rien ici.** Les exports de `d3d12_xs.dll` (`crates/larp-hle/src/modules/d3d12x.rs:55-87`) : `D3D12ConfigureVirtualMemoryX` vers `device::configure_virtual_memory` (`G/device.rs:200`), `D3D12XboxCreateDevice` vers `device::create` (`G/device.rs:128`). Ensuite le titre appelle directement les vtables de `larp-gpu`.

**Points d'entrée** (fonctions `extern "system"` à pointeurs bruts dans la mémoire du titre) :

| Famille | Entrées |
|---|---|
| Périphérique | vtable `G/device.rs:366-420` : files, allocateurs et listes, pipelines, descripteurs, ressources, fences, requêtes, signatures racine, cadence d'image |
| Enregistrement | `METHODS`, `MORE_METHODS`, `NEWER_METHODS` (`G/list.rs:2670-2789`) ; état, draw, dispatch par `with_state` vers `crate::draw::State` (`G/list.rs:147`, `2051`) ; copies (`:1175-1823`, `copy_memory` différé `:1806`) ; barrières (`:1014`, `2549`) ; `execute_indirect` (`:2344`) ; écritures différées `write32/64` (`:2579-2635`) ; `wait_value` coupe la liste (`:2537`) ; `allocate_upload` (`:2022`) ; `close` (`:894`), `reset` (`:902`), `reset_x` (`:2010`). Chaque liste encode immédiatement dans une liste hôte créée avec elle (`G/list.rs:850`, `G/host.rs:6589`) : aucun flux intermédiaire. |
| Soumission | `execute` (`G/queue.rs:685`), `execute_x` (`:763`) vers `submit_cut` (`:231`), puis `Host::execute` (`G/host.rs:9058`) ou `Host::execute_late` (`:9429`) |
| Synchronisation | `signal` (`G/queue.rs:779`), `signal2_x` (`:768`), `wait` (`:805`), files en attente (`Held`, `:44`) ; fence dont la valeur vit à une adresse CPU (`G/fence.rs:142`), `set_event_on_completion` (`:82`) |
| Présentation | `present` (`G/queue.rs:973`) vers `host.present` (`G/host.rs:13627`) |
| Ressources | `create_heap` (`G/resource.rs:1028`), `create_committed` (`:2583`), `create_at_address` (`:2692`), `create_placed` (`:3201`), `map` (`:3268`), `gpu_address` (`:3354`) |
| Descripteurs | tas = mémoire du titre mise à zéro, poignées = adresses (`G/descriptor.rs:1-7`, `create_heap` `:1881`) ; les `create_*` écrivent un enregistrement de 32 octets (`write_words` `:1258`) reflété dans un tas hôte (`record` `:1235`, `mirror` `:185`) ; le titre copie aussi des emplacements lui-même (`G/tablefill.rs`, `copy_simple` `G/descriptor.rs:1784`) |
| Mémoire | `XMemVirtualAlloc` (`crates/larp-hle/src/modules/xmem.rs:137`, `MEM_WRITE_WATCH` `:194`), `XMemAlloc` (`:401`), `XMemAllocatePhysicalPages` (`:769`), `XMemMapPhysicalPages` (`:860`) et `…Scatter` (`:1028`) vers `larp_gpu::title_memory_view` et `title_memory_remapped` (`:1324-1328`) |
| Hors API | détours dans le code du titre, par tables par build (`crates/larp-game/src/hooks.rs:2023`, `apps/larp/src/hooks.rs`, `apps/larp/src/heap_events.rs:187-1477`) : `heapfeed::written`, `streamed::placed`, texevents, wcheap, tablefill, pager, mips, bufobj. Le contenu des textures n'arrive à l'hôte qu'à ces événements. |

**Adresses et mémoire unifiée.** Adresse GPU console = adresse CPU, sans table de pages (`G/lib.rs:7`, `G/device.rs:196-224`). Chaque tampon du titre a une copie hôte persistante (`G/shadow.rs:1-11`, `lookup` `:4456`), le reste est copié par fenêtres de 4 Mio (`:4749`) ; chaque soumission rafraîchit les pages écrites (`Shadow::refresh`, `:1835`) d'après `GetWriteWatch` (`G/watch.rs:277-386`) ou, pour les vues de pages physiques, des gardes en lecture seule et un gestionnaire vectoriel (`:1521-1582`) ; ce que les shaders écrivent est recopié (`gpu_writes`, `:2234`). Adresses brutes de 40 bits des shaders : répertoire par page de 64 Kio (`G/memory.rs`).

**Threads et files.** Côté titre : plusieurs threads d'enregistrement, un thread de soumission, un thread de présentation. Côté hôte : une file DIRECT graphique, une seconde file DIRECT servant de « calcul » (`COMPUTE_TYPE`), une file COPY (`G/host.rs:2016-2032`) ; la file graphique et les quatre files de calcul du titre vont sur les deux premières (`G/queues.rs:1-6`, `LARP_ONE_QUEUE=1` pour une seule). Threads de la couche : relay, land, late-wait, value-wait, reaper, horloge de carte, textures, pipelines, élargissement, emplacements libérés, fenêtre, cadence, capture, enregistreur de passes (`G/host.rs:5922-5931`, `1113-1120`, `6758-6762`, `G/texevents.rs:971`, `G/pipeline/make.rs:1678`, …).

**Compilation sur macOS.** Non vérifiée et vraisemblablement impossible au-delà de `cargo check` : `windows` et `windows-sys` sont des dépendances non conditionnelles (`crates/larp-gpu/Cargo.toml:20-31`, idem `crates/larp-hle/Cargo.toml`) ; `cfg(windows)` n'apparaît que dans trois fichiers (`G/antilag.rs`, `G/host.rs:1121`, `G/overlay/font.rs`) ; `build.rs` saute D3D12MA hors Windows (`crates/larp-gpu/build.rs:53`). 06, 6.8 confirme que ces crates ne sont vérifiées qu'avec `--target x86_64-pc-windows-msvc` et des compilateurs C factices ; aucun artefact `larp_gpu` n'existe dans `target/` du Mac.

**Logique séparable.** Sans appel Windows (d'après la lecture déléguée et un contrôle par recherche) : `regions`, `tablefill`, `tableslots`, `finals`, `wcheap`, `frame`, `framewaits`, `console`, `perf_flags`, `signature`, `submitzones`, `vmcalls`, `cardmem`, `bufobj`, `askwhy`, `constcheck`, `fsr`, `bvh`, `halves`, `made`, `nullviews`, `primitive`, `rootsize`, `shader_manifest`, `shader_replace`, `slotfree`, `texlevels`, `titleviews` ; plusieurs appellent toutefois `crate::host` (`cardmem` 7 fois, `bufobj` 4, `regions` 3). Logique avec quelques types D3D12 : `descriptor.rs` (format des enregistrements), `queue.rs`, `fence.rs`, `object.rs` (vtables), `pipeline.rs`, `memory.rs`, `shadow.rs`, `heapfeed`, `mips`, `texevents`. Mémoire Win32 sans D3D12 : `watch`, `pager`, `stall`, `safecopy`, `streamed`, `writers`. D3D12 direct : `host.rs` (15 274 lignes), `draw.rs`, `resource.rs`, `barriers`, `indirect`, `query`, `sparse`, tas et vues, pipelines hôte, upscalers et superpositions, `capture`, `passrec`, `copyback`.

**Ce qu'implique le niveau C.** Une capture rejouable doit intercepter les vtables de `larp-gpu` (pas `larp-hle`), copier en profondeur les structures pointées, enregistrer à chaque soumission les pages écrites par le titre (le suivi par write-watch existe déjà) et les événements des détours, et rejouer en réservant la mémoire du titre aux mêmes adresses (puisque adresse GPU = adresse CPU). Rien de cela n'existe : `capture.rs` et `passrec.rs` écrivent des journaux et des images, pas des appels.

## Q5. Fuzzer et `vir`

**Générateur.** 159 opcodes, quatre formes de contrôle (régions masquées à trois formes, branchement scalaire, boucle uniforme, boucle par lane à deux formes avec `break`), mémoire limitée à un tampon d'entrée indexé, des colonnes de sortie et une colonne scratch (section 4, `gen.rs:83-144`, `198-358`, `1097-1203`).

**Refus et rejets.** Classés par construction dans le verdict `refused: <what>` (`fuzz.rs:257-260`), comptés par la campagne dans son tableau (`fuzz.rs:549-556`) ; `unsupported` à part ; `invalid` (le console refuse le programme, faute du générateur). Le test rapide tolère les refus mais exige 50 % de programmes comparés (`fuzz.rs:400-419`). Le portail signale un réglage qui ne change aucune traduction (`fuzz.rs:570-576`) mais ne compte pas les refus propres au réglage, que le README demande de lire à la main.

**Comparés contre générés.** Sur 60 000 programmes par ensemble de passes : 46 497 comparés sans réserve (77,5 %), 10 613 comparés partiellement (17,7 %), 2 881 refusés (4,8 %), 9 désaccords (section 4). En CI, 300 seeds avec passes et 300 sans, 500 pour la partition.

**Couverture d'opcodes.** Non mesurée, ni par le fuzzer ni ailleurs. Le seul compte d'opcodes est celui du code du titre (`viper-lab console --opcodes`), jamais croisé avec ce que génère le fuzzer.

**Sémantique de `vir`.** Données : un arbre `Expr` fermé par entrée, construit par des fonctions Rust sans fermeture ni macro (`vir/spec.rs:184-236`, `vir/table.rs:81-99`) ; les primitives ont leur sens dans un seul fichier Rust (`vir/interp.rs:63-164`) ; les faits des règles sont des prédicats simples (`vir/rules.rs:18-40`).

**Un encodage SMT mécanique ?** Oui pour la plus grande part. Il suffit d'écrire une fois la traduction de chaque constructeur d'`Expr` et de chaque primitive en SMT-LIB (bit-vecteurs de 32 bits et théorie flottante `FP 8 24`), puis toute entrée et toute règle s'encodent par parcours d'arbre. Points à traiter à la main : les NaN (la théorie flottante n'a qu'un NaN ; la convention « premier NaN rendu silencieux » de `interp.rs` impose un encodage au niveau des bits), `FMin`/`FMax` (le signe des zéros et le choix entre NaN, non spécifiés par `fp.min`), `LegacyMul` (sélection sur `fp.isZero`), les conversions saturantes et `F32ToF16`, les dénormaux et MODE (entrées marquées `mode`, à exclure ou paramétrer), les masques et les lanes (`Exec`, `Ballot`, `FirstLane` : bit-vecteurs de 32 ou 64), `Load` (fonction non interprétée sous les préconditions de `Region::precondition`). Ce qui manque pour O6 côté traducteur réel : les réécritures du traducteur ne sont pas exprimées dans `vir` mais dans les passes sur le module DXIL (`src/emit/bitcode/opt`) et dans `lower.rs` ; un encodage des instructions LLVM 3.7 du module (et des drapeaux fast-math comme poison) serait à écrire, ou les règles à extraire en `Rule` de `vir`.

## Q6. Intégration continue

**Jobs.** `windows` (`windows-latest`, 90 min max) : chaîne de `rust-toolchain.toml`, localisation de `dxc.exe`, cache `Swatinem/rust-cache@v2` (dépendances seulement, sauvegardé hors pull request), cache `actions/cache@v5` de `target/shader-replace` par version du SDK et empreinte de `shaders/**` et `apps/larp/build.rs`, `cargo build --locked --release -p larp`, `cargo build --locked --profile diag -p larp --features diagnostics`, paquet avec `BUILD-INFO.txt`, artefacts `larp-release` et `larp-diag` (14 jours), `cargo test --locked --workspace --no-fail-fast` (30 min max), Clippy non bloquant (`ci.yml:23-142`). `portable` (`ubuntu-latest`, 30 min max) : `cargo test` de `larp-shader`, `larp-formats`, `larp-pipeline`, `larp-core`, `larp-pe`, `viper-lab` (`ci.yml:144-163`). Concurrence par ref avec annulation (`ci.yml:12-14`) : 3 des 10 derniers passages annulés.

**Durées** (passages réussis récents, `gh run view --json jobs`) :

| Passage | Total | `windows` | release | diag | tests | Clippy | `portable` | tests portables |
|---|---|---|---|---|---|---|---|---|
| archived (tête) | 24 min 37 s | 24 min 22 s | 6 min 46 s | 9 min 41 s | 6 min 10 s | 39 s | 2 min 56 s | 2 min 32 s |
| archived | 19 min 53 s | 19 min 28 s | 5 min 51 s | 7 min 23 s | 4 min 33 s | 34 s | 1 min 35 s | 1 min 17 s |
| archived | 23 min 30 s | 23 min 26 s | 6 min 48 s | 9 min 51 s | 5 min 3 s | 37 s | 1 min 17 s | 56 s |
| archived | 17 min 14 s | 17 min 11 s | 5 min 1 s | 7 min 0 s | 3 min 46 s | 29 s | 1 min 55 s | 1 min 34 s |
| archived | 22 min 16 s | 22 min 13 s | 7 min 7 s | 8 min 45 s | 4 min 48 s | 35 s | 1 min 16 s | 56 s |

Le reste du job `windows` (préparation, caches, paquet, artefacts) prend environ une minute. L'étape de tests compile une troisième fois le workspace (profil de test) ; le binaire de tests de `larp-shader` y dure 137 s à lui seul. À la tête : 592 tests réussis et 32 ignorés sous Windows.

**Ce que la CI ne fait pas.** Pas de déclenchement sur `main` ; aucun test ignoré (campagne du fuzzer, benchmarks, tests sur carte) ; aucun test en profil optimisé ; `viper-probe` et `viper-census` absents du job portable ; aucun artefact de `viper-lab` ni `viper-probe` ; pas de build `tracy` ; aucune mesure de temps hors durée des étapes ; aucun contrôle des scripts PowerShell ni des documents.

## Q7. Microbenchmarks

**Aucun harnais.** Pas de Criterion ni d'équivalent, aucun `[[bench]]`, aucun dossier `benches/`. Cinq tests `#[ignore]` chronométrés à la main avec `Instant` :

| Test | Lieu | Mesure |
|---|---|---|
| `benchmark_sampler_stands_vs_mirror_locks` | `G/descriptor/host.rs:4643-4685` | 8 threads × 1 000 000 lectures sur 16 emplacements : verrou de bande + verrou de la table des vues contre deux atomiques ; une ligne imprimée |
| `benchmark_shared_writes_of_a_draw` | `G/draw.rs:7478-7505` | 8 threads × 1 000 000 draws : trois comparaisons avant/après (copie de l'hôte, compte de draws, première liaison du pipeline) |
| `benchmark_range_set_vs_rwlock` | `G/regions.rs:1564` | ensemble d'intervalles contre `RwLock` |
| `bench_release_private_data_and_set_name` | `G/object.rs:519` | retrait des données privées |
| `benchmark_read_and_write_throughput` | `crates/larp-hle/src/modules/dstorage/store.rs:1081` | débit du stockage DirectStorage émulé |

Tous sont dans des crates qui ne tournent que sous Windows ; chacun fait une seule mesure, sans chauffe ni répétition ni dispersion, et imprime du texte.

**Les chiffres du chemin rapide des samplers.** La mesure sur le CPU du propriétaire (121,7 ns → 0,4 ns à huit threads, `results/01-tests.md` de la branche de résultats, avec les trois chiffres de `benchmark_shared_writes_of_a_draw`) vient de `benchmark_sampler_stands_vs_mirror_locks` (`G/descriptor/host.rs:4643-4685`), lancé par `cargo test -p larp-gpu --release benchmark_sampler_stands -- --ignored --nocapture`. Les chiffres du Mac (22 ns → 2 ns sur un thread, 672 ns → 1,7 ns sur huit) apparaissent dans la documentation au commit `c974ca8`, en même temps que le code (`ac97d97`). Ce test n'a jamais eu qu'une constante `THREADS = 8` (`G/descriptor/host.rs:4649`, identique dans `ac97d97`, aucune autre variante dans aucune branche), et `larp-gpu` ne s'exécute pas sur macOS : le code qui a produit les chiffres du Mac n'est pas dans le dépôt.

## Manques du laboratoire, par ordre d'importance

1. **Options du traducteur globales au processus** (Q1). Une stratégie = un processus, contournement dupliqué quatre fois, lectures d'environnement en pleine traduction pour six variables. Bloque O5 (évaluer N stratégies par programme), ralentit O7 (portail) et O3 (comparaisons dans un même run). Correctif : `Options` + portée par thread, 250 à 400 lignes, sans toucher les sites d'appel.
2. **Aucun format de résultat commun ni métadonnées de reproductibilité** (Q2, section 9). Pas de version de schéma, pas de commit ni d'environnement complet dans les fichiers, deux écrivains JSON, résultats de campagne réécrits à la main et JSON bruts non archivés. Bloque O3 (historique, régressions entre campagnes et entre versions).
3. **`viper-probe` ne mesure aucun temps** (Q3). Pas de timestamps, répétitions, chauffe ni comparaison de variantes ; trois liaisons fixes. Bloque O2 et le rejeu de niveau A. Le code de timestamps existe dans `G/cardzones.rs`.
4. **Aucune capture ni rejeu** (Q4). Les listes sont encodées immédiatement sur le thread du titre, la mémoire est unifiée et suivie par write-watch, les détours apportent une partie du sens, `larp-gpu` ne tourne pas sur le Mac. Niveau C : interception des vtables de `larp-gpu` + deltas de pages + événements des détours + réservation aux mêmes adresses ; niveau B : interception D3D12 (ou un outil existant de capture D3D12) ; niveau A : contenu des liaisons d'un programme, absent aujourd'hui.
5. **Pas de harnais de microbenchmarks** (Q7). Cinq tests ignorés sous Windows seulement, une mesure chacun, chiffres du Mac non reproductibles depuis le dépôt. Bloque O1.
6. **Le jeu ne sort que du texte libre** (section 7). `cardtimes` dépend des chaînes de format de `host.rs` ; aucune sortie structurée des lignes d'image, des sondes d'hôte, des commutateurs ni des temps de carte (15.4, point 5).
7. **Fuzzer sans couverture** (Q5). Aucune mesure d'opcodes ni de chemins ; `v_fma_f32`/`v_fmac_f32` (14,5 % du code du titre) et tout ce qui n'est pas calcul sur tampons bruts exclus ; campagnes manuelles, hors CI, non archivées ; métamorphique limité à la partition. Bloque O7.
8. **Pas de vérification formelle** (Q5). `vir` est encodable mécaniquement en SMT pour l'essentiel, mais ses règles sont testées par énumération et les réécritures réelles du traducteur vivent dans les passes DXIL, que `vir` ne décrit pas. Bloque O6.
9. **Orchestration A/B non éprouvée** (section 6). Scripts PowerShell jamais exécutés, règle de bruit sans statistique, pas de préchauffage, pas d'arrêt sur retrait du périphérique, Windows seulement. Bloque la partie « en jeu » d'O3.
10. **CI sans mesure ni outils du laboratoire** (Q6). Rien d'ignoré n'y tourne, pas de profil optimisé, `viper-probe` et `viper-census` absents du job portable, aucun artefact des outils, pas de `main`.
11. **Chaîne RGA incomplète** (section 1, 15.4). Ni version de RGA ni `asic` enregistrés, pas de filtre de programmes, pas de délai, signatures racine non vérifiées par stratégie, comparaison de rapports sans contrôle de compatibilité.
