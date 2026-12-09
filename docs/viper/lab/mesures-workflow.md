# Mesures du cycle de développement et réexamen du microbenchmark des samplers

Mesuré le 9 décembre 2026 entre 22 h 29 et 22 h 56 sur le Mac de développement (Apple M3, 4 cœurs performance et 4 cœurs efficacité, 8 Go, macOS Darwin 25.6.0), rustc et cargo 1.98.1, dans le worktree d'agent `agent-ae9864b49532d0454`, branche `viper/autolab-measure` partie de `viper/autolab` (`c54db0d`). Les temps du M3 ne disent rien du Ryzen 5 5600G du propriétaire : ils servent à comparer des variantes et à juger des méthodes.

**Convention.** Un nombre est *mesuré* quand la commande qui le produit est donnée dans le tableau ou la phrase ; *estimé* est écrit en toutes lettres sinon. Chaque temps est un temps mural pris trois fois au moins par un petit chronomètre (`time.monotonic()` autour de la commande, préparation comme `touch` hors chronomètre) ; on donne le minimum et la médiane. La charge est la moyenne de charge à 1 minute d'`uptime` au départ de la mesure ; elle compte nos propres compilations (jusqu'à 8) et d'autres processus (Spotlight `mds` vers 30 %, `BackgroundShortcutRunner` 62 %, `siriactionsd` 31 % relevés par `ps` à 22 h 41, autres sessions Claude). Elle était de 2,2 avant la première mesure et a varié de 2,2 à 20.

## 1. Build froid

Worktree au `target/` vide, puis `rm -rf target` avant chacune des deux répétitions suivantes. Les trois commandes se suivent dans le même `target/`, comme demandé : la deuxième et la troisième profitent de ce que la première a déjà compilé.

| Commande (mesuré) | Essais (s) | Min | Médiane | Charge |
|---|---|---:|---:|---|
| `cargo test -p larp-shader --no-run --timings` | 19,66 ; 18,33 ; 18,81 | 18,33 | 18,81 | 2,2 à 6,2 |
| `cargo test -p viper-lab --no-run --timings` | 18,11 ; 20,63 ; 19,52 | 18,11 | 19,52 | 3,8 à 6,4 |
| `cargo build --release -p larp-shader` | 10,70 ; 10,75 ; 11,04 | 10,70 | 10,75 | 4,3 à 6,6 |

Les dix unités les plus lentes et le chemin critique viennent du rapport `--timings` du premier essai ; les deux autres essais donnent les mêmes unités en tête, à environ 1 s près.

**Tests de larp-shader** : 31 unités, 19,57 s de mur pour 50,9 s de CPU cumulé.

| Unité | Durée (s) | Détail |
|---|---:|---|
| larp-shader, bibliothèque en mode test | 9,52 | |
| larp-shader, bibliothèque normale (pour `tests/gfx10_decode.rs` et les doctests) | 7,21 | front 3,5 ; codegen 3,7 |
| syn, fonction `full` | 7,20 | front 1,8 ; codegen 5,4 (opt-level 2) |
| zlib-rs | 4,49 | |
| thiserror-impl | 3,98 | |
| syn, sans `full` | 3,64 | |
| cc | 3,00 | |
| proc-macro2 | 1,30 | |
| blake3, exécution du script de build | 0,86 | |
| blake3 | 0,76 | |

Chemin critique : script de build de proc-macro2 (0,68) puis son exécution (0,58), proc-macro2 (1,30), quote (0,51), syn `full` (7,20), compilation du script de build de larp-shader (0,38), son exécution (0,58), bibliothèque de test de larp-shader (9,52). La moitié du temps froid est donc syn, compilé à `opt-level = 2` par `[profile.dev.package."*"]`.

**Tests de viper-lab**, juste après : 29 unités, 18,05 s de mur, 37,0 s de CPU.

| Unité | Durée (s) |
|---|---:|
| syn (`full`) | 7,18 |
| larp-shader, bibliothèque, seconde variante | 5,72 |
| syn (`full`), seconde variante | 5,61 |
| clap_builder | 4,21 |
| clap_derive | 3,20 |
| thiserror-impl | 2,26 |
| viper-lab, binaire de test | 1,87 |
| larp-shader, compilation du script de build | 0,78 |
| proc-macro2 | 0,77 |
| larp-shader, exécution du script de build | 0,60 |

Chemin critique : exécution du script de proc-macro2 (0,28), proc-macro2 (0,77), quote (0,33), syn (7,18), thiserror-impl (2,26), thiserror (0,31), larp-shader (5,72), binaire de test de viper-lab (1,87).

Ce build recompile syn deux fois, thiserror-impl, thiserror, le script de build de larp-shader et larp-shader lui-même, qui venaient d'être compilés. La résolution des fonctions diffère selon le paquet choisi : les dépendances de développement de larp-shader (syn, quote, proc-macro2) ne sont actives que quand ses tests sont demandés, et toutes les unités qui en dépendent changent d'empreinte. Les deux variantes cohabitent ensuite dans `target/`, mais chaque modification de larp-shader se paie deux fois si l'on lance les deux suites (voir 2).

## 2. Build incrémental

État de départ : les trois builds ci-dessus faits. Chaque essai fait la modification (hors chronomètre) puis la commande. Les unités recompilées viennent des rapports `--timings` et de `CARGO_LOG=cargo::core::compiler::fingerprint=info`.

| Modification, puis commande (mesuré) | Essais (s) | Min | Médiane | Recompilé |
|---|---|---:|---:|---|
| `touch crates/larp-shader/src/emit/lower.rs`, `cargo test -p larp-shader --no-run` | 2,37 ; 2,41 ; 2,15 | 2,15 | 2,37 | exécution du script de build (0,48 s, en série), bibliothèque normale (1,5 à 2,3 s) et bibliothèque de test (1,8 à 2,5 s) en parallèle, édition de liens de `gfx10_decode` (0,2 à 0,3 s) |
| ligne vide ajoutée puis retirée en tête de `lower.rs` (vraie modification, décale les positions), même commande | 5,13 ; 3,89 ; 3,44 | 3,44 | 3,89 | mêmes unités, plus de requêtes invalidées |
| `touch apps/viper-lab/src/main.rs`, `cargo test -p viper-lab --no-run` | 3,73 ; 0,51 ; 0,52 | 0,51 | 0,52 | binaire de test de viper-lab (0,51 s) ; le premier essai a aussi refait la variante viper-lab de larp-shader (2,66 s) et son script de build (0,49 s), périmés par les `touch` de `lower.rs` |
| `touch crates/larp-shader/difftest/gen.rs`, `cargo test -p larp-shader --no-run` | 2,99 ; 2,05 ; 1,99 | 1,99 | 2,05 | comme pour `lower.rs`, bibliothèque normale comprise, bien que `gen.rs` ne soit monté que sous `#[cfg(test)]` |
| rien, `cargo test -p larp-shader --no-run` | 0,060 ; 0,057 ; 0,056 | 0,056 | 0,057 | rien |

Un `touch` ne change pas le contenu : la compilation incrémentale de rustc retrouve presque tout. La ligne « vraie modification » est plus proche d'une édition réelle.

Pourquoi le script de build tourne à chaque fois : `crates/larp-shader/build.rs` n'écrit aucune ligne `rerun-if-changed` ; cargo le relance alors dès qu'un fichier du paquet change (journal : `PrecalculatedComponentsChanged ... (difftest/gen.rs)`). Il analyse avec syn les quelque 65 000 lignes de `src/` pour calculer l'empreinte des sources (0,48 s), et la bibliothèque normale, qui dépend de son exécution, est recompilée même quand seul un fichier de test a changé.

## 3. Durée des tests

Binaires déjà compilés ; 158 tests réussis, 5 ignorés sur le Mac.

| Commande (mesuré) | Essais (s) | Min | Médiane | Charge |
|---|---|---:|---:|---|
| `cargo test -p larp-shader --lib` (debug) | 26,60 ; 26,23 ; 26,37 | 26,23 | 26,37 | 4,1 à 5,2 |
| `cargo test -p larp-shader --lib --release` | 3,79 ; 3,35 ; 3,17 ; 3,41 ; 3,22 | 3,17 | 3,35 | 6,8 à 20 |
| `cargo test -p larp-shader --lib --release --no-run` après `touch lower.rs` | 21,15 ; 21,57 ; 23,24 | 21,15 | 21,57 | 7,9 à 10 |

Le profil release ne compile pas en incrémental : chaque modification recompile tout larp-shader optimisé. Un cycle « modifier, compiler, tester » coûte donc 2,2 à 3,9 + 26,4 ≈ 29 à 30 s en debug contre 21,6 + 3,4 ≈ 25 s en release (calculé à partir des médianes mesurées) : le release ne paie que si l'on relance les tests plusieurs fois par modification.

**Tests les plus lents.** Chaque test lancé seul (`<binaire> --exact <nom> --test-threads 1`, un essai par test, 163 tests, 73,5 s en tout, mesuré) :

| Test (debug) | Durée seul (s) |
|---|---:|
| `emit::difftest::partition::programs_proven_invariant_store_the_same_in_any_waves` | 20,39 |
| `emit::difftest::fuzz::plain_random_programs_match_the_console` | 9,03 |
| `emit::difftest::fuzz::random_programs_match_the_console` | 7,05 |
| `emit::bitcode::proofs::tests::the_rules_of_sums_and_products_are_sound` | 6,68 |
| `emit::difftest::passes_keep_every_result` | 5,37 |
| `emit::difftest::fuzz::tests::verdicts_are_told_apart` | 5,16 |
| `emit::bitcode::proofs::tests::the_rules_of_the_maximum_and_the_minimum_are_sound` | 4,74 |
| `emit::vir::tests::the_derived_interpreter_and_the_hand_written_one_agree` | 2,80 |
| `emit::bitcode::proofs::tests::the_rules_of_joins_and_of_the_operations_on_one_float_are_sound` | 2,50 |
| les 154 autres | moins de 1 s chacun |

Ces groupes chronométrés avec un filtre de nom (binaire lancé directement, 8 threads de test, trois essais, mesuré) :

| Filtre | Debug min / médiane (s) | Release min / médiane (s) |
|---|---:|---:|
| `difftest::partition` | 20,37 / 20,44 | 2,36 / 2,37 |
| `difftest::fuzz` | 9,01 / 9,39 | 0,96 / 0,96 |
| `bitcode::proofs` | 7,35 / 7,40 | 2,16 / 2,92 |
| `difftest::passes_keep_every_result` | 5,55 / 5,57 | 0,52 / 0,52 |
| `vir::tests` | 3,01 / 3,05 | 0,35 / 0,37 |
| tout le reste (`--skip` des cinq) | 1,55 / 1,62 | 0,38 / 0,45 |
| tout | 25,86 / 26,99 | 3,04 / 3,05 |

Lecture : en debug, le mur de 26 s est fixé par un seul test séquentiel, la boucle sur 500 graines de `programs_proven_invariant_store_the_same_in_any_waves` (`LARP_PARTITION_SEEDS`, 500 par défaut), pendant que les 7 autres cœurs n'ont plus rien à faire (73,5 s de travail pour 26 s de mur). Sans les cinq groupes, la suite prend 1,6 s. Sur le runner Windows de la CI, la même suite a pris 11,1 s à 14 h 35 (116 tests), 63,2 s à 16 h 23 (134), 72,3 s à 19 h 59 (153) et 137,0 s à `1c02f5a` (177 tests, exécution archived) : elle grandit avec le fuzz et les preuves.

## 4. Vérification de types Windows

Commande : `cargo check -p larp -p viper-lab -p viper-probe -p viper-census --tests --target x86_64-pc-windows-msvc`, avec les compilateurs factices et `--timings`, dans un `CARGO_TARGET_DIR` propre sous `$TMPDIR` vidé avant chaque essai froid (ce qu'un nouveau worktree d'agent paie).

| Situation (mesuré) | Essais (s) | Min | Médiane | Charge |
|---|---|---:|---:|---|
| froid | 40,51 ; 41,77 ; 39,07 | 39,07 | 40,51 | 11 à 14 |
| rien changé | 2,22 ; 2,33 ; 2,24 | 2,21 | 2,24 | 10 |
| `touch crates/larp-gpu/src/draw.rs` | 2,01 ; 1,95 ; 2,01 | 1,95 | 2,01 | 8,8 à 9,3 |
| `touch crates/larp-shader/src/emit/lower.rs` | 2,78 ; 2,91 ; 3,09 | 2,78 | 2,91 | 8,3 à 8,8 |

Froid : 106 unités, 40,4 s de mur, 121,8 s de CPU ; 639 Mo de `target/` (mesuré, `du -sk`). Les dix plus lentes : syn 12,52 s, syn 9,71, larp-gpu 9,05, clap_derive 7,47, cc 7,35, tracing-attributes 6,59, thiserror-impl 4,56, windows-interface 4,37, windows-sys 4,32, windows-implement 3,96. Chemin critique : proc-macro2, quote, syn (12,5), windows-interface (4,4), windows-core, windows-future, windows (3,0), larp-shader (2,6), larp-gpu (9,1), larp-hle (2,7), binaire de larp (1,1).

**La vérification « sans changement » n'est pas vide.** Dans un worktree, `.git` est un fichier, pas un dossier. Les scripts de build de larp-gpu (`crates/larp-gpu/build.rs:34`) et de larp (`apps/larp/build.rs:40`) écrivent `cargo:rerun-if-changed=../../.git/HEAD`, fichier qui n'existe pas ; cargo les tient pour périmés à chaque appel (journal : `stale: missing ".../.git/HEAD"`), les relance (`git describe`) et revérifie larp-gpu (1,1 s), larp-hle (0,3 s) et larp. Toute vérification dans un worktree d'agent coûte donc au moins 2,2 s, et tout build de larp-gpu dans un worktree (sous Windows aussi) recompile larp-gpu, larp-hle et larp même sans changement. Le dépôt principal, où `.git` est un dossier, n'est pas touché, ni la CI.

## 5. Dépendances et profils

| Ensemble (mesuré) | Paquets | Commande |
|---|---:|---|
| tests de larp-shader | 19, dont 2 du workspace | `cargo tree -p larp-shader -e normal,build,dev` ; 31 unités de build au `--timings` |
| workspace, cible Mac | 77 | `cargo tree --workspace -e normal,build,dev` |
| workspace, cible Windows | 81 (14 du workspace, 67 externes) | même commande avec `--target x86_64-pc-windows-msvc` ; 106 unités au `cargo check` |

Dépendances lourdes (temps des rapports `--timings` ci-dessus, mesuré) : syn en deux variantes (7 à 12,5 s chacune, toujours sur le chemin critique), zlib-rs 4,5 s, thiserror-impl 2,3 à 4,6 s, cc 3 à 7,4 s, clap_builder 4,2 s, clap_derive 3,2 à 7,5 s ; côté Windows tracing-attributes 6,6 s, windows-interface et windows-implement 4 s, windows-sys 4,3 s et windows 3 s en vérification seule.

Profils du `Cargo.toml` racine : `[profile.dev.package."*"] opt-level = 2` (dépendances optimisées en debug) ; `[profile.release] debug = "line-tables-only"`, `lto = "thin"` ; `diag` et `tracy` héritent de `release` dans leurs propres dossiers, donc chaque profil recompile toutes les dépendances. Aucun réglage de `[profile.dev]` ni de `[profile.test]` : debuginfo complète, incrémental actif. L'`opt-level = 2` des dépendances coûte 5 à 10 s de codegen de syn à froid, mais il garde à 0,48 s l'analyse syn que le script de build de larp-shader refait à chaque modification ; à garder (estimé : en `opt-level = 0`, ce script serait plusieurs fois plus lent à chaque build incrémental).

**Seule variante essayée** : `CARGO_PROFILE_DEV_DEBUG=line-tables-only`, sans toucher aux fichiers, dans deux dossiers `CARGO_TARGET_DIR` sous `$TMPDIR`, essais froids alternés (défaut, variante, défaut, variante...).

| `cargo test -p larp-shader --no-run` (mesuré) | Défaut min / médiane | `line-tables-only` min / médiane | Charge |
|---|---:|---:|---|
| froid (dossier vidé avant chaque essai) | 19,52 / 19,64 s | 17,31 / 17,80 s | 3,2 à 9,0 |
| vraie modification de `lower.rs` | 3,44 / 3,89 s | 3,24 / 3,35 s | 7,8 à 10,8 |
| `touch lower.rs` | 2,09 / 2,51 s | 1,86 / 1,92 s | 7,5 à 8,5 |
| taille du dossier après le froid (`du -sk`) | 676 Mo | 531 Mo | |

Gain à froid d'environ 2 s (−9 à −11 %) et −21 % de disque ; en incrémental, l'écart (0,2 à 0,5 s) est de l'ordre du bruit sous cette charge. Utile mais modeste.

## 6. Disque

Rien n'a été supprimé dans le dépôt principal ni dans ses worktrees.

| Dossier (mesuré, `du -sk`) | Taille |
|---|---:|
| `target/` du dépôt principal | 7,3 Go (debug 5,2 ; x86_64-pc-windows-msvc 1,9 ; release 0,16) |
| 19 dossiers sous `.claude/worktrees/`, en tout | 38,9 Go |

| Worktree | Total (Go) | dont `target/` (Go) | Dernière écriture de `target/` |
|---|---:|---:|---|
| agent-ab8c24f32447e8dc5 | 4,08 | 4,03 | 9 déc. 20 h 30 |
| agent-af516053332512881 | 3,94 | 3,89 | 9 déc. 21 h 32 |
| agent-a018ed0918704bbaf | 3,52 | 3,46 | 9 déc. 16 h 45 |
| agent-ac68445d375241951 | 3,40 | 3,34 | 9 déc. 21 h 03 |
| agent-ad3c15d0c640c4921 | 2,86 | 2,81 | 9 déc. 15 h 08 |
| agent-a7de5990bd77d3fcf | 2,73 | 2,67 | 9 déc. 16 h 34 |
| agent-a6cbd985a79c09c0a | 2,52 | 2,47 | 9 déc. 13 h 41 |
| agent-abc20df3a5950c185 | 2,32 | 2,27 | 9 déc. 13 h 37 |
| agent-a50471dc4c853e765 | 2,16 | 2,11 | 9 déc. 13 h 58 |
| agent-aca5d34da060f6ddf | 2,15 | 2,09 | 9 déc. 15 h 12 |
| agent-acee6ae0f075e99a0 | 2,03 | 1,98 | 9 déc. 14 h 05 |
| agent-ae8fc6549ab1df51b | 1,78 | 1,72 | 9 déc. 20 h 22 |
| agent-ae9864b49532d0454 (celui de cette mesure) | 1,75 | 1,70 | 9 déc. 22 h 41 |
| agent-af654e561eb8b5f58 | 1,75 | 1,70 | 9 déc. 15 h 15 |
| agent-a6e2e0f6483dc0c17 | 1,74 | 1,68 | 9 déc. 13 h 08 |
| agent-adefeb26b16851416, agent-adf2b57b14cbf21c0 | 0,06 chacun | aucun | |
| agent-a8cddaa64f35089ec, agent-ac8603a976b426650 | 0,05 chacun | aucun | |

Les `target/` des worktrees font à eux seuls environ 38 Go ; le disque avait 107 Go libres au début.

## 7. CI

Source : `gh run list -R Ophi0n/VIper --limit 15 --json ...` et `gh run view <id> --json jobs` (13 exécutions détaillées), journaux de cinq jobs Windows par `gh run view --job <id> --log`. Toutes les exécutions sont des `push` sur `dev`.

| Exécution | Commit | Résultat | Durée totale (min) |
|---|---|---|---:|
| archived | 1c02f5ad | succès | 24,6 |
| 48399336603 | 523465e2 | annulée | 12,5 |
| 48395647434 | c5b8feec | annulée | 19,1 |
| archived | 1f079d6d | succès | 19,9 |
| 48388429715 | 0e56f511 | annulée | 1,1 |
| archived | 26415870 | succès | 23,5 |
| archived | 04f6f6ca | succès | 17,2 |
| archived | a8478728 | succès | 22,3 |
| archived | bd18db88 | succès | 22,6 |
| archived | 0d64f7c0 | succès | 18,1 |
| archived | 87273bd5 | succès | 14,2 |
| 48327938327 | 53f93235 | échec (tests) | 21,8 |
| archived | 0fe51a63 | succès | 14,0 |
| 48321471264 | 75693c1c | annulée | 7,2 |
| archived | fd855bb9 | succès | 13,1 |

Quatre exécutions sur quinze ont été annulées par la suivante (`cancel-in-progress`) : chaque nouveau push pendant une exécution remet l'horloge à zéro.

Durées des étapes, onze jobs réussis avec cache restauré (mesuré) :

| Étape | Min (s) | Médiane (s) | Max (s) |
|---|---:|---:|---:|
| job Windows entier | 779 | 1 083 | 1 462 |
| checkout | 7 | 9 | 13 |
| installation de la chaîne d'outils | 10 | 13 | 15 |
| restauration du cache Swatinem/rust-cache | 10 | 14 | 22 |
| `cargo build --release -p larp` | 214 | 301 | 427 |
| `cargo build --profile diag -p larp --features diagnostics` | 309 | 443 | 591 |
| `cargo test --workspace` (compilation et exécution) | 143 | 237 | 370 |
| Clippy | 21 | 32 | 39 |
| job portable (Ubuntu, en parallèle) | 61 | 92 | 176 |

Où passe le temps, dans l'exécution la plus récente (archived, 24,4 min) : build release 6 min 45 (28 %), build diag 9 min 40 (40 %), compilation des tests 3 min 43 (15 %), exécution des tests 2 min 20 (10 %) dont 137 s pour les seuls tests unitaires de larp-shader, Clippy 38 s. Dans chaque build, seules les crates du workspace se compilent (11 à 15 lignes `Compiling`) ; larp-hle ne démarre qu'1 min 47 après le début du build release, et les cinq minutes qui suivent vont à larp-hle, à la fin de la génération de code de larp-gpu et à la LTO mince du binaire (lecture des horodatages du journal ; la répartition entre les trois n'est pas mesurée). Le profil diag recompile tout le workspace une seconde fois.

**Le cache Swatinem/rust-cache aide.** Il restaure 297 Mo en 10 à 22 s, correspondance complète sur 12 des 13 exécutions détaillées, et aucune dépendance n'est recompilée ensuite. La seule exécution sans cache (archived, la première de la journée, « No cache found ») a pris 30,4 min (release 533 s, diag 543 s, tests 491 s, Clippy 181 s, 252 lignes `Compiling`) ; la suivante (archived, cache partiel) 13,4 min (214, 309, 180 et 21 s, 39 lignes `Compiling`). L'écart d'environ 17 min est mesuré mais mêle l'effet du cache et celui des changements de code entre les deux commits. Sauvegarder un nouveau cache coûte 23 à 49 s en fin de job, seulement quand la clé change.

## 8. Ce qui fait attendre entre une hypothèse et son verdict

1. **La CI Windows**, 13 à 24 min par push (médiane 18 min, mesuré), seul endroit où le code Windows est compilé pour de vrai et testé. Pour toute hypothèse sur larp-gpu, larp-hle ou larp, c'est l'attente dominante, 25 à 50 fois le cycle local d'environ 30 s. Un push pendant une exécution l'annule et repart de zéro.
2. **La suite de tests de larp-shader en debug**, 26 s (mesuré), dont 20 s pour un seul test séquentiel. C'est l'essentiel du cycle local du traducteur : la compilation après une modification ne coûte que 2 à 4 s.
3. **Le démarrage d'un worktree neuf** : 18,8 + 19,5 + 40,5 ≈ 79 s de compilations froides (somme des médianes mesurées) avant le premier verdict local, à payer par chaque agent.
4. **Le surcoût fixe des vérifications Windows dans un worktree**, au moins 2,2 s par appel (mesuré), à cause de `.git/HEAD`.
5. **Le test en release** coûte 21,6 s de compilation par modification (mesuré), faute d'incrémental.

## 9. Changements qui valent la peine

| Changement | Gain | Nature |
|---|---|---|
| Pendant l'itération sur le traducteur, lancer `cargo test -p larp-shader --lib -- --skip difftest::partition --skip difftest::fuzz --skip bitcode::proofs --skip difftest::passes_keep_every_result --skip vir::tests` et laisser ces cinq groupes à la CI | 26,4 s → 1,6 s par exécution | mesuré (filtres de la section 3) |
| Répartir les 500 graines de `programs_proven_invariant_store_the_same_in_any_waves` sur les cœurs (`std::thread::scope`), ou moins de graines par défaut en debug | suite debug 26 s → environ 10 s (le pôle suivant est le fuzz, 9,4 s) | estimé |
| Scripts de build de larp-gpu et larp : chercher `HEAD` par `git rev-parse --git-path HEAD`, ou ne rien surveiller s'il manque | vérification Windows sans changement 2,2 s → environ 0,1 s dans un worktree ; plus de reconstruction forcée de larp-gpu, larp-hle et larp | estimé (le cas sans script, larp-shader, prend 0,06 s mesuré) |
| Script de build de larp-shader : `rerun-if-changed=src` et `rerun-if-changed=translation-manifest.txt` | environ −0,5 s par modification hors de `src/` (difftest, vir, tests), et plus de recompilation de la bibliothèque normale pour un fichier de test | estimé (0,48 s mesuré pour le script) |
| Compiler les deux suites ensemble, `cargo test -p larp-shader -p viper-lab --no-run`, pour n'avoir qu'une variante de larp-shader | environ −2,7 s par modification de larp-shader quand les deux suites servent ; à froid, la seconde variante de syn, thiserror et larp-shader disparaît | estimé (2,66 s mesuré pour la variante) |
| CI : build diag dans un job parallèle, et sur Windows `--skip` des groupes lents et purement CPU de larp-shader, que le job portable lance déjà | job Windows de 18 min (médiane) à environ 9 à 10 min de mur | estimé à partir des étapes mesurées (diag 443 s, tests de larp-shader 137 s) |
| Ne pas pousser sur `dev` pendant une exécution | évite de perdre jusqu'à 19 min (4 annulations sur 15) | mesuré (durées des exécutions annulées) |
| `debug = "line-tables-only"` pour le profil dev | −2 s à froid (−11 %), −21 % de disque, incrémental dans le bruit | mesuré (section 5) |
| Supprimer les `target/` des worktrees finis | jusqu'à environ 38 Go | mesuré (tailles) ; non fait, décision du propriétaire |

## 10. Le microbenchmark du chemin rapide des samplers

### 10.1 D'où viennent les chiffres

- **Le code mesuré sur le 5600G** est `benchmark_sampler_stands_vs_mirror_locks` (`crates/larp-gpu/src/descriptor/host.rs:4646`), ajouté par `ac97d97` (« perf(draw): ask whether a sampler slot stands without the views lock »). La fonction est identique, octet pour octet, à `ac97d97`, à `bd18db8` (le commit mesuré, `results/00-environment.md`) et à la pointe `c54db0d` (diff des trois extraits : vide). Le résultat est dans `results/01-tests.md` de `viper/results/2026-12-09-rx6700xt` (commit `3939dea`) : « Lecture d'un emplacement sampler, 121,7 ns, 0,4 ns », « mesurées à huit threads ».
- **Les chiffres du Mac** (22 → 2 ns sur 1 thread, 672 → 1,7 ns sur 8) n'ont aucun code versionné. Ils viennent d'un programme jetable resté dans le scratchpad de la session, `/private/tmp/claude-501/s/555001718838/scratchpad/bench/stands.rs`, daté de 12 h 16, la minute du commit `ac97d97`. Il divise le temps mural par `LOOKS` : c'est un temps **par thread et par appel**. Le benchmark versionné divise par `THREADS × LOOKS` : c'est un débit **cumulé sur 8 threads**.

Recompilé et relancé trois fois (`rustc -O stands.rs`, mesuré) :

| Threads | Verrous (ns par thread et appel) | Sans verrou |
|---:|---|---|
| 1 | 22,6 ; 8,7 ; 8,8 | 2,16 ; 1,08 ; 1,08 |
| 4 | 146,4 ; 136,3 ; 135,0 | 1,14 ; 1,14 ; 1,16 |
| 8 | 644,2 ; 637,7 ; 640,8 | 1,65 ; 1,65 ; 1,88 |

Les 22 ns d'origine sont un premier essai à froid ; le régime établi est de 8,8 ns. Surtout, le journal (`09-journal-des-pistes.md`) et l'état des lieux (`01-etat-des-lieux.md`) mettent côte à côte deux unités différentes : 672 ns par thread et par appel sur le Mac, 121,7 ns de débit cumulé divisé par 8 sur le 5600G. Ramené à la même unité, le 5600G donne environ 974 ns → 3,2 ns par thread et par appel (estimé : ×8, en supposant les 8 threads actifs pendant toute la mesure, ce que ses 12 threads matériels permettent). La reproduction de la méthode versionnée sur le M3 (10.3) donne d'ailleurs 103 à 132 ns et 0,2 à 0,3 ns, les mêmes ordres que le 5600G : l'écart Mac contre 5600G du journal est un écart d'unité, pas de matériel.

### 10.2 Ce que mesure le benchmark versionné

- **Chemin rapide** : `records[slot]` (un `Vec` de 16 entrées), `stands[slot].load(Acquire)`, comparaison avec `stands_key`. Les 16 emplacements tournent (`(n + t) % 16`), chaque appel passe par un `&dyn Fn` (appel indirect), la boucle est un `filter().count()`, et la zone chronométrée contient la création et l'attente des 8 threads.
- Il **n'appelle pas** `HostHeap::sampler_stands` : il omet le test de bornes de `self.stands.get`, `read_record::<3>(handle)` (lecture à verrou de séquence : chargement Acquire d'un mot de `STRIPE`, chargement de 16 octets de l'enregistrement dans la mémoire du titre, barrière, second chargement), la comparaison de l'étiquette et le `OnceLock` de `opt_sampler_stands()`.
- **Chemin lent** : verrou de bande, verrou global `VIEWS`, copie de la vue (environ 140 octets). Ce sont les premières lignes de `make_from` ; il omet `read_record`, la lecture de `made` et l'appel à `readable()` que `table_entry` fait ensuite.
- **Assembleur.** La reproduction fidèle de la méthode (fonction `original()` du nouveau benchmark, recopie du test) a été compilée par `rustc -O --emit asm` pour `aarch64-apple-darwin` et pour `x86_64-pc-windows-msvc`, la cible du 5600G. Le compilateur n'a rien retiré ni sorti de la boucle. En x86-64, la boucle chronométrée fait `call rdi` (appel indirect) à chaque tour ; la fermeture rapide fait deux tests de bornes, charge l'enregistrement, charge le mot `stands` (`mov rax, [rcx+8*rdx]` : un chargement Acquire est un `mov` ordinaire en x86), puis `cmov`, `cmp`, `sete`. En ARM, `blr x22` à chaque tour et `ldapr` pour le chargement. Le `black_box` ne porte que sur le compte final, ce qui ne gêne pas ici : l'appel indirect empêche toute spécialisation.
- **Ce que le dispositif retire** n'est donc pas du code mais du coût : tout tient en L1, les branches suivent un cycle de 16 parfaitement prévisible, et les mots `stands` ne sont jamais écrits, donc partagés dans tous les caches sans aucun trafic de cohérence. Les « 8 threads en contention » du chemin rapide ne se disputent rien. À l'inverse, le chemin lent mesure 8 threads qui ne font que prendre le même verrou global, à 100 % du temps : une file d'attente sur un verrou, que le jeu n'a pas forcément.

### 10.3 Reproduction portable et mesure par appel

Nouveau benchmark : `scripts/bench/sampler_stands.rs` (commit `9f140bc` sur `viper/autolab-measure`), std seule, sans Windows. Commande :

```
rustc -O --edition 2024 --out-dir target scripts/bench/sampler_stands.rs && target/sampler_stands
target/sampler_stands <threads> <same|16|uniform> <% d'échecs> <travail> <écrivain 0|1>
```

Il reproduit le vrai chemin rapide (`sampler_stands` avec `read_record`, verrou de séquence et enregistrement dans une mémoire alignée comme celle du titre) et les premières lignes du vrai chemin lent (`make_from` : verrou de bande, lecture de `made`, `read_record`, `view_at` sous le verrou global avec copie de la vue), chacun dans une fonction `#[inline(never)]` appelée directement. Il chronomètre chaque thread après une barrière (création des threads hors mesure), jette un tour de chauffe, garde 5 tours, et donne pour chaque chemin le minimum et la médiane du temps par thread et par appel, puis la formule d'origine (mur / (threads × appels)) pour comparaison. Le chemin « nothing » ne fait que la boucle, le choix de l'index et le travail intercalé. Paramètres : nombre de threads ; distribution des index (toujours 0, cycle de 16, uniforme sur 2 048 emplacements) ; pourcentage d'emplacements qui ne tiennent pas (le chemin rapide échoue et le lent suit) ; travail intercalé entre deux regards (itérations d'une multiplication dépendante, environ 1,5 ns chacune sur le M3) ; un thread écrivain qui imite les écritures d'enregistrements du titre (incréments de `STRIPE`, réécriture des mots `stands`). Écart connu : en x86-64 la reproduction lit l'enregistrement en quatre chargements de 32 bits au lieu d'un chargement de 16 octets, sur la même ligne de cache.

Résultats sur le M3, trois exécutions du programme à 22 h 53–55 (charge 2,6 à 10,7, mesuré). Nanosecondes par thread et par appel : minimum des minimums, puis médiane des trois médianes.

| Threads | Index | Échecs | Travail intercalé | nothing | verrous | stands | formule d'origine, verrous / stands |
|---:|---|---:|---|---:|---:|---:|---|
| 1 | cycle de 16 | 0 % | aucun | 0,4 / 0,4 | 13,5 / 13,9 | 1,7 / 1,8 | 13,9 / 1,8 |
| 1 | uniforme 2 048 | 0 % | aucun | 0,4 / 0,4 | 15,0 / 15,7 | 1,7 / 1,8 | 15,8 / 1,8 |
| 4 | cycle de 16 | 0 % | aucun | 0,4 / 0,4 | 234 / 239 | 1,8 / 1,8 | 60 / 0,46 |
| 4 | uniforme 2 048 | 0 % | aucun | 0,4 / 0,4 | 258 / 269 | 1,8 / 1,8 | 67 / 0,44 |
| 8 | cycle de 16 | 0 % | aucun | 0,4 / 0,5 | 891 / 990 | 1,8 / 2,6 | 124 / 0,23 |
| 8 | uniforme 2 048 | 0 % | aucun | 0,4 / 0,5 | 849 / 918 | 2,7 / 2,7 | 115 / 0,35 |
| 1 | uniforme 2 048 | 2 % | environ 450 ns, écrivain | 428 / 454 | 448 / 470 | 433 / 448 | |
| 4 | uniforme 2 048 | 2 % | environ 450 ns, écrivain | 500 / 524 | 643 / 680 | 506 / 532 | |
| 8 | uniforme 2 048 | 2 % | environ 450 ns, écrivain | 651 / 696 | 1 394 / 1 582 | 666 / 709 | |
| 8 | uniforme 2 048 | 2 % | environ 7 µs, écrivain | 7 128 / 7 203 | 7 598 / 7 666 | 7 119 / 7 375 | |

Méthode d'origine reproduite (`original()`, six exécutions, mesuré) : verrous 131,5 ; 118,0 ; 129,3 ; 112,6 ; 118,1 ; 103,1 ns (min 103,1, médiane 118,1), sans verrou 0,2 à 0,3 ns, soit 825 à 1 052 ns et 1,8 à 2,2 ns par thread et par appel.

Lecture :

- Le vrai chemin rapide coûte 1,7 à 2,8 ns par appel sur le M3, `read_record` compris, et ne dépend ni du nombre de threads ni de la distribution des index tant que les lignes sont chaudes : il ne prend rien en exclusivité.
- Le chemin lent coûte 14 à 16 ns sans concurrence. Sa dégradation vient tout entière de la concurrence : environ 240 à 270 ns à 4 threads et 850 à 990 ns à 8 quand les threads ne font que cela ; encore +150 à +190 ns à 4 threads et environ +900 ns à 8 avec environ 450 ns de travail entre deux regards ; à environ 7 µs, les verrous ajoutent toujours 425 à 520 ns par appel dans les trois exécutions (9 threads pour 8 cœurs avec l'écrivain : un détenteur du verrou peut être préempté), alors que l'écart des stands, de 30 à 450 ns selon l'exécution, n'est que du bruit.
- Sur macOS, `std::sync::Mutex` est un `pthread_mutex` (appel à `std::sys::pal::unix::sync::mutex::Mutex::lock` dans l'assembleur) qui s'endort vite dans le noyau ; sous Windows, la bibliothèque standard utilise un verrou à `WaitOnAddress`. Les valeurs du chemin lent sous concurrence ne se transposent donc pas au 5600G ; les constats de méthode, si.

### 10.4 Verdict

- **0,4 ns** est le temps mural total divisé par 8 threads × 1 000 000 d'appels : le débit de 8 threads en parallèle sur 16 emplacements en lecture seule, tout en L1. Par thread et par appel, c'est environ 3,2 ns (estimé, ×8), appel indirect du harnais compris. Le compilateur n'a rien supprimé ; c'est le dispositif qui retire tout ce qui pourrait coûter : pas de `read_record`, aucune écriture, aucun défaut de cache, des branches parfaitement prévisibles.
- **Ce n'est pas le coût par appel du vrai chemin.** Celui-ci ajoute `read_record` et le test du commutateur ; la reproduction fidèle mesure 1,7 à 2,8 ns par appel sur le M3, lignes chaudes. Quand le titre vient d'écrire l'enregistrement ou sa bande `STRIPE` depuis un autre cœur, chaque regard paie en plus un transfert de ligne de cache, de l'ordre de quelques dizaines de ns (estimé).
- **121,7 ns** est lui aussi divisé par 8 : environ 974 ns par appel et par thread (estimé), soit 8 threads qui ne font que prendre le verrou global `VIEWS`. C'est un plafond, pas le jeu. Le rapport de 300 est un rapport sous contention maximale ; sans contention, il est d'environ 8 (13,9 → 1,8 ns sur le M3, mesuré), soit environ 12 ns gagnés par regard.
- **Ordre de grandeur en jeu** (estimé) : 7 792 draws par image (médiane mesurée par le propriétaire, `results/05-card-times.md`). Si chaque draw faisait k regards de sampler par ses tables (k inconnu ; de 1 à 8 supposé) sans concurrence, le gain serait de 12 ns × 7 800 × k ≈ 0,1 à 0,75 ms de CPU par image, réparti sur les threads d'enregistrement, et davantage s'il y a concurrence. À comparer aux 2,5 à 3 µs par draw mesurés par d'autres (20 à 23 ms par image) : quelques pour cent au plus. La piste reste justifiée (le chemin est correct et ne coûte presque rien : environ 2 ns par regard sur le M3, mesuré), mais seul l'A/B en jeu (`LARP_OPT_SAMPLER_STANDS=0`, « ms preparing ») tranche.

### 10.5 À quoi ressemblerait un benchmark sain

- Une mesure **par thread et par appel**, départ sur barrière, création des threads hors mesure, tour de chauffe, minimum et médiane sur plusieurs tours ; la formule d'origine seulement pour faire le lien avec les anciens chiffres.
- Les **vrais chemins** : `sampler_stands` avec `read_record` et le commutateur, et pour le chemin lent tout `make_from` puis `readable()`, idéalement par un point d'accès de test dans larp-gpu lancé sous Windows.
- Des **distributions d'index** : cycle de 16 (meilleur cas), uniforme sur les 2 048 emplacements de samplers du tas, et surtout la relecture d'une séquence réelle d'emplacements et de handles enregistrée dans un build de diagnostic.
- Un **mélange de réussites et d'échecs** : 0 %, 2 %, 10 % d'emplacements qui ne tiennent pas.
- Des **niveaux de contention** : 1, 2, 4, 6, 8 et 12 threads sur le 5600G, croisés avec un travail intercalé tiré du coût réel d'un draw (0, 0,5 et 5 µs), plus un thread écrivain au rythme réel des écritures de descripteurs du titre.
- Un **calibrage par le jeu** : les compteurs de diagnostic `drawstat::LOOKED`, `LOCK_WAITS` et `LOCK_T` (déjà dans `make_from` sous `diagnostics` ; ils comptent les attentes du verrou de bande, pas celles de `VIEWS`, qu'il faudrait ajouter) et les zones Tracy donnent les regards par image, le nombre de threads et la part des attentes ; ce sont eux qui fixent les paramètres.

`scripts/bench/sampler_stands.rs` fait les points 1, 3 (sans relecture), 4 et 5 ; il ne fait ni la fin de `make_from` (`freed_held`, `readable()`), ni la relecture d'une séquence réelle, ni l'épinglage des threads sur les cœurs.

## 11. Changements appliqués

Branche `viper/autolab-workflow` (partie de `viper/autolab`), mesuré le 9 décembre 2026 sur le même Mac (Apple M3, 8 cœurs), dans le worktree d'agent `agent-ac7cd2cbc6f269ad8`. Même chronomètre et même convention que plus haut : minimum et médiane de 3 à 5 essais, `touch` hors chronomètre. La charge (moyenne à 1 minute) était élevée parce que d'autres agents compilaient en même temps : de 3 à 12 pendant les mesures des tableaux, jusqu'à 24 pendant des essais de contrôle.

Les « avant » sont mesurés sur le code de `viper/autolab`, dans le même `target/`, juste avant chaque changement.

### Script de build de larp-shader (`109146a`)

`build.rs` écrit maintenant `rerun-if-changed` pour `build.rs`, `src_hash.rs`, `src` (dossier, parcouru récursivement par cargo) et `translation-manifest.txt`. Les fichiers de test `difftest/` et `vir/`, hors de `src/`, ne le relancent plus ni ne forcent la recompilation de la bibliothèque normale.

| Commande après `touch` (mesuré) | Avant : essais (s) | Min / méd. | Après : essais (s) | Min / méd. |
|---|---|---:|---|---:|
| `cargo build -p larp-shader`, `touch vir/tests.rs` | 1,68 ; 1,50 ; 1,54 ; 1,55 | 1,50 / 1,55 | 0,06 ; 0,05 ; 0,05 ; 0,05 | 0,05 / 0,05 |
| `cargo build -p larp-shader`, `touch difftest/gen.rs` | 12,33 (froid) ; 1,75 ; 1,55 | 1,55 / 1,75 | 0,06 ; 0,05 ; 0,05 ; 0,05 | 0,05 / 0,05 |
| `cargo test -p larp-shader --no-run`, `touch vir/tests.rs` | 2,74 ; 2,17 ; 2,13 ; 2,57 | 2,13 / 2,57 | 3,06 (froid) ; 1,39 ; 1,11 ; 1,16 | 1,11 / 1,39 |
| `cargo test -p larp-shader --no-run`, `touch difftest/gen.rs` | 2,76 ; 2,51 ; 2,11 | 2,11 / 2,51 | 1,35 ; 1,27 ; 1,30 ; 1,18 | 1,18 / 1,30 |
| `cargo test -p larp-shader --no-run`, `touch src/emit/lower.rs` (contrôle : inchangé attendu) | 2,15 ; 2,00 ; 2,03 | 2,00 / 2,03 | 2,78 ; 2,92 ; 2,30 | 2,30 / 2,78 |

La dernière ligne est un contrôle : le script tourne encore pour un fichier de `src/`, et l'écart est du bruit de charge, non un effet du changement.

**Preuve que le condensé change toujours.** Script de contrôle (hors dépôt, `python3 digest_check.py <worktree>`) : il lit `LARP_SHADER_SOURCES` dans le fichier `output` du script de build après chaque `cargo build -p larp-shader`, ajoute un item (`const DIGEST_PROBE: () = ();`) à la fin de chacun des 46 fichiers que `build.rs` condense (`src/**/*.rs` sauf `emit/by_hash/` et `emit/sites/table.rs`), reconstruit, compare, puis restaure le fichier. Résultat mesuré : le condensé a changé pour les 46 fichiers (« digest unchanged after a change to: none »), puis est revenu à sa valeur de départ. Le même script ajoute l'item à `difftest/gen.rs` et à `vir/tests.rs` et compte les lignes `Running ... build-script-build` de `cargo build -v` : 0 pour les deux. Le test existant `the_key_is_the_digest_of_the_sources_as_they_are` garde le lien entre `build.rs` et `SOURCES`. `cargo test -p larp-shader` : 158 réussis, 5 ignorés.

### Scripts de build de larp-gpu et larp (`fc5dfaf`)

Le fichier surveillé est `git rev-parse --git-path HEAD`, joint au dossier du script : `.git/HEAD` dans un checkout normal (vérifié dans un dépôt de contrôle : `../.git/HEAD` depuis un sous-dossier), `<dépôt>/.git/worktrees/<nom>/HEAD` dans un worktree (vérifié ici). Sans git, rien n'est surveillé. Ce que les scripts incorporent (`LARP_VERSION`, issu de `git describe`) ne change pas. La référence vers laquelle HEAD pointe n'est pas surveillée, comme avant : un nouveau commit sur la même branche ne relance pas le script.

Commande : `cargo check -p larp -p viper-lab -p viper-probe -p viper-census --tests --target x86_64-pc-windows-msvc` avec les compilateurs factices, `CARGO_TARGET_DIR` à part, dans le worktree.

| Situation (mesuré) | Avant : essais (s) | Min / méd. | Après : essais (s) | Min / méd. |
|---|---|---:|---|---:|
| rien changé | 1,80 ; 1,79 ; 1,77 ; 1,79 ; 1,79 | 1,77 / 1,79 | 2,96 (recompile avec le nouveau script) ; 0,16 ; 0,07 ; 0,07 ; 0,07 | 0,07 / 0,07 |
| `touch crates/larp-gpu/src/draw.rs` | 1,90 ; 1,80 ; 1,79 ; 1,94 | 1,79 / 1,90 | 1,52 ; 1,50 ; 1,52 ; 1,51 | 1,50 / 1,52 |
| `touch crates/larp-shader/src/emit/lower.rs` | 2,44 ; 2,35 ; 2,36 ; 2,46 | 2,35 / 2,44 | 2,53 ; 2,47 ; 2,44 ; 2,50 | 2,44 / 2,50 |

Une vérification sans changement dans un worktree passe de 1,79 s à 0,07 s ; larp-gpu, larp-hle et larp ne se recompilent plus sans raison. La modification de `lower.rs` n'est pas touchée, comme prévu.

### Graines du test de partition (`6a27856`)

Les 500 graines de `programs_proven_invariant_store_the_same_in_any_waves` sont réparties par `std::thread::scope` sur `available_parallelism()` fils (graine `k` au fil `(k − début) mod fils`). Chaque graine est jugée par une fonction à part, les résultats sont triés par graine puis agrégés par la boucle d'origine : le tableau imprimé est identique d'un lancement à l'autre (diff de deux sorties `--nocapture`, mesuré), et en cas d'échec le message reste `seeds [...]` croissant, la plus petite d'abord, avec sa réduction (vérifié en inversant temporairement la condition d'échec, puis rétabli).

| Commande (mesuré) | Avant : essais (s) | Min / méd. | Après : essais (s) | Min / méd. |
|---|---|---:|---|---:|
| `cargo test -p larp-shader --lib -- emit::difftest::partition::programs_proven_invariant_store_the_same_in_any_waves --exact` | 23,37 ; 20,48 ; 20,58 | 20,48 / 20,58 | 5,80 ; 5,43 ; 5,22 ; 5,29 | 5,22 / 5,43 |
| `cargo test -p larp-shader --lib` (charge 7 avant, 11 après) | 32,61 ; 33,34 ; 27,32 | 27,32 / 32,61 | 16,46 ; 15,95 ; 16,64 | 15,95 / 16,46 |

La section 3 mesurait 26,2 s à 26,4 s pour la suite complète avant le changement (charge plus basse) ; le test seul est à 5,4 s, et c'est maintenant le fuzz (9 s) qui fixe le mur. Contrôle sous forte charge (23 à 24) : 29,7 ; 32,0 ; 40,8 ; 18,4 s pour la suite complète, ce qui montre que ces chiffres dépendent de la charge ; le minimum de 15,95 s est le chiffre à retenir.

### Chemin rapide (`b0ba87e`)

Alias de `.cargo/config.toml` :

- `cargo tfast` : `cargo test -p larp-shader --lib -- --skip difftest::partition --skip difftest::fuzz --skip bitcode::proofs --skip difftest::passes_keep_every_result --skip vir::tests`.
- Commande complète, inchangée : `cargo test -p larp-shader` (et `cargo test --workspace` pour tout). Aucun test n'est caché de ces commandes ; un argument ajouté à l'alias (`cargo tfast lower`) est un filtre de nom de plus.

`cargo tfast` lance 107 tests (1 ignoré) sur les 158 (5 ignorés) de la bibliothèque : 51 sont laissés, dont les cinq groupes de plus d'une seconde de la section 3. Mesuré : 1,91 ; 1,83 ; 2,76 ; 3,95 s (min 1,83, médiane 2,76, charge 8), contre 1,55 s à 1,62 s avec le binaire lancé directement dans la section 3 ; l'écart vient de la charge et de l'appel de cargo. Un cycle « modifier, compiler, tester » coûte donc environ 5 s (compilation de 2 à 4 s plus ces 2 à 3 s) au lieu d'environ 30 s (estimé à partir de ces mesures).

### CI (`5e47d0a`)

Changements : le build diag est un job `diag` en parallèle, avec ses propres étapes (chaîne d'outils, recherche de dxc, caches, mise à jour des dates, paquet, `larp-diag`) ; le job `windows` garde le build release, le paquet `larp-release`, les tests et Clippy. Les artefacts, leurs noms, leur contenu (`BUILD-INFO.txt` identique, ligne `profile:` incluse) et leur durée de rétention sont ceux d'avant. Le job `windows` lance `cargo test --workspace --no-fail-fast -- --skip difftest::partition --skip difftest::fuzz --skip bitcode::proofs --skip difftest::passes_keep_every_result` : une seule invocation, donc les mêmes fonctionnalités de larp-shader qu'avant ; seul larp-shader contient ces noms (vérifié par `--list` sur les crates qui se compilent sur Mac et par recherche dans les sources des autres). `vir::tests` reste sur Windows : l'un de ses tests lance aussi le validateur DXIL (`#[cfg(windows)]`, `vir/tests.rs`), ce que Linux ne fait pas. Le job `portable` ajoute `viper-probe` et `viper-census` (même garde « le dossier existe » que viper-lab) : ils se compilent et leurs tests passent sur le Mac, de même configuration que Linux (26 et 29 tests réussis, mesuré).

**Le job portable lance bien les groupes retirés de Windows.** Aucun de ces groupes n'a de `cfg(windows)` (recherche dans `difftest/`, `vir/` et `src/emit/bitcode/`), et le journal de l'exécution archived (`gh run view -R Ophi0n/VIper --job archived --log`) montre `emit::bitcode::proofs::...`, `emit::difftest::fuzz::random_programs_match_the_console`, `emit::difftest::passes_keep_every_result` et `emit::difftest::partition::programs_proven_invariant_store_the_same_in_any_waves` réussis sur Ubuntu, avec `158 passed; 0 failed; 5 ignored` en 106,8 s pour la bibliothèque (177 réussis et 7 ignorés sur Windows, pour la même exécution : les 19 réussis et 2 ignorés de plus sont les tests de Windows seulement).

| Tests (nombre lancé, branche actuelle) | Windows avant | Windows après | Ubuntu avant | Ubuntu après |
|---|---|---|---|---|
| larp-shader, `difftest::partition` (19) | oui | non | oui | oui |
| larp-shader, `difftest::fuzz` (10 ; 3 ignorés partout) | oui | non | oui | oui |
| larp-shader, `bitcode::proofs` (10) | oui | non | oui | oui |
| larp-shader, `difftest::passes_keep_every_result` (1) | oui | non | oui | oui |
| larp-shader, `vir::tests` (11 ; 1 ignoré) | oui, avec le validateur DXIL | oui, avec le validateur | oui, sans validateur | oui, sans validateur |
| larp-shader, autres tests de la bibliothèque (107 ; 1 ignoré) | oui | oui | oui | oui |
| larp-shader, tests de la bibliothèque propres à Windows (19 ; 2 ignorés : hôte D3D12, WARP, sortie de boucle) | oui | oui | non | non |
| larp-shader, `tests/gfx10_decode.rs` (2) | oui | oui | oui | oui |
| larp-core, larp-formats, larp-pipeline, larp-pe | oui | oui | oui | oui |
| viper-lab (61 ; 1 ignoré) | oui | oui | oui | oui |
| viper-probe (26) | oui | oui | non | **oui** |
| viper-census (29) | oui | oui | non | **oui** |
| larp-gpu, larp-hle, larp-loader, larp-game, larp-tracy, larp (Windows seulement) | oui | oui | non | non |

Les nombres de la bibliothèque de larp-shader (sauf les 19 et 2 de Windows, pris du journal) sont ceux d'un `--list` local de 163 tests dont 5 ignorés ; 19 + 10 + 10 + 1 + 11 + 107 = 158 tests lancés. Sur la bibliothèque : Windows 177 réussis et 7 ignorés avant, 137 et 7 après (40 de moins) ; Ubuntu 158 et 5 avant et après. Sur toute la CI, aucun test lancé au moins une fois ne disparaît ; 55 tests s'ajoutent (viper-probe et viper-census sur Ubuntu) ; seul le doublon Windows des quatre groupes est retiré.

Temps attendus, **estimés** (rien n'est mesuré tant que la CI n'a pas tourné) : le job `windows` perd le build diag (443 s en médiane, section 7) et environ 125 s des 137 s de tests de larp-shader, soit environ 500 s de médiane au lieu de 1 083 s ; le job `diag` dure à peu près 443 s plus l'installation et les caches (environ 60 s) ; le mur de la CI devient celui du plus long des trois (diag ou windows, environ 9 à 10 min). Le job portable grandit un peu de la compilation de viper-probe et de viper-census, et son test de partition passe à environ le quart du temps sur un runner à 4 cœurs, moins sur 2 cœurs.

### Non fait ou non vérifié

La CI n'a pas tourné (on ne pousse pas). La syntaxe YAML est lue par Ruby (`ruby -ryaml`, PyYAML absent) : les trois jobs et leurs étapes y sont lus comme prévu. Le cache `shader-replace` a la même clé dans `windows` et `diag` : au premier passage sans cache, les deux jobs compilent les shaders et un seul enregistre le cache (l'autre signale un enregistrement impossible, non bloquant). Le comportement sur Windows des groupes retirés (réglages de traduction propres à Windows, `on_wine`) n'est plus couvert : ils tournent sur Linux seulement. `cargo test --workspace` n'a pas été lancé sur Mac (les crates Windows ne s'y compilent pas) ; la vérification de types Windows de la commande standard réussit.
