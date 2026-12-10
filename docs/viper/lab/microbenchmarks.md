# Microbenchmarks CPU isolés

Le catalogue des microbenchmarks CPU du laboratoire : ce que chacun mesure, comment il est construit, ce qui prouve que le travail mesuré a bien lieu, ce qu'il a donné sur le Mac, et ce que Codex doit lancer sur le PC du propriétaire. Les choix de harnais viennent de [recherche-mesure.md](recherche-mesure.md) (Criterion 0.8 pour le temps, Gungraun pour les instructions en CI Linux), le format des définitions de [architecture.md](architecture.md) (`viper.bench/1`), le modèle des samplers de [mesures-workflow.md](mesures-workflow.md), section 10.

Les temps mesurés sur le Mac (Apple M3) servent à comprendre les algorithmes et à comparer des variantes entre elles ; ils ne prédisent rien du Ryzen 5 5600G et ne servent jamais de verdict.

## Où sont les bancs

| Crate | Fichiers | Construit sur | Commande |
|---|---|---|---|
| `larp-shader` | `benches/translator.rs`, `passes.rs`, `memory.rs`, `instructions.rs`, `catalogue.json` | tout système ; `instructions.rs` ne mesure que sous Linux | `cargo bench -p larp-shader --features lab` |
| `viper-bench` (nouveau) | `benches/sampler.rs`, `catalogue.json` ; `src/sampler.rs` (le modèle), `src/threads.rs` (chronométrage par thread) ; `tests/catalogue.rs` | tout système | `cargo bench -p viper-bench --features lab` |
| `larp-gpu` | `benches/descriptor.rs`, `benches/heappass.rs`, `catalogue.json` ; `src/descriptor/lab.rs`, `src/draw/lab.rs` | Windows seulement | `cargo bench -p larp-gpu --features lab` |

Chaque crate a une fonctionnalité Cargo `lab` qui apporte Criterion (et Gungraun pour `larp-shader`) comme dépendances optionnelles, et chaque banc la demande (`required-features`). Sans elle, `cargo test` et `cargo build` ne compilent ni Criterion ni Gungraun. Ce choix est mesuré : en dépendances de développement, ils ajoutaient 66 unités et 83 s de CPU à la compilation froide de `cargo test -p larp-shader` (111 unités au lieu de 31, `--timings`, charge 10 à 12), avec `serde_derive` (11,7 s), `serde_core`, `serde_json` et `criterion` sur le chemin critique du binaire de test. La boucle de développement du traducteur ([mesures-workflow.md](mesures-workflow.md), section 8) n'en paie plus rien. La contrepartie : `cargo bench --no-run` sans `--features lab` saute ces bancs sans le dire ; la vérification est `cargo bench -p larp-shader -p viper-bench --features larp-shader/lab,viper-bench/lab --no-run`.

### Le traducteur étape par étape : `emit::lab`

Un banc de `benches/` est une crate à part qui ne voit que l'interface publique de `larp-shader`. La traduction complète, le décodage (`gfx10::decode`), la forme SSA (`spill::build`) et la structuration (`structure::structure`) y sont publics ; l'analyse d'uniformité (`emit::scalar`, privé), le module DXIL (`emit::bitcode`, privé), ses passes et ses preuves ne le sont pas. Le module `crates/larp-shader/lab/mod.rs` les expose, monté dans `src/emit/mod.rs` à côté des montages de `difftest` et de `vir` :

```rust
#[cfg(all(feature = "lab", not(test)))]
#[path = "../../lab/mod.rs"]
pub mod lab;
```

Le montage est dans `emit` et non dans `lib.rs` : monté à la racine, `lab` ne verrait ni `emit::scalar` ni `emit::bitcode`, modules privés de `emit`, et il faudrait rendre publiques des parties du traducteur. Monté dans `emit`, il a la place de `difftest`. C'est le seul changement dans `src/` ; il entre dans l'empreinte des sources (`build.rs`, qui ne retire que les éléments `#[cfg(test)]`), donc la clé du cache de shaders change une fois, comme pour toute modification de `src/`. Le fichier `lab/mod.rs` et le générateur qu'il monte sont hors de `src/` : leurs modifications ne la changent pas. `not(test)` évite de compiler `lab` dans les tests unitaires, où `difftest` monte déjà le générateur.

`lab` monte le générateur des tests différentiels par `#[path]` (`difftest/gen.rs` et `difftest/asm.rs`, qui ne dépendent que de la bibliothèque standard), et redéclare les trois registres du harnais que `gen.rs` lit chez son parent (`OUT`, `IN`, `AT`, valeurs de `difftest/mod.rs`). Pour mesurer l'écriture du bitcode et les passes seules, il récupère le module DXIL fini comme `difftest/dxil.rs` le fait en test : un `Drop` de `Module` qui le garde pendant une traduction demandée (`lab::lowered`). Ce `Drop` n'existe que dans les builds `lab` ; hors capture, il coûte la lecture d'un `Cell` local au thread par module détruit.

### Les programmes synthétiques

Des programmes de calcul console de 64 threads, wave32, dispatchés comme ceux de `difftest` (constantes racine dans `s0` à `s3`, table des deux tampons dans `s4`), une forme et une taille chacun :

| Forme | Tailles | Ce que c'est |
|---|---|---|
| `random` | 1, 8, 32 | les programmes du générateur des graines 0 et suivantes, mis bout à bout, en sautant ceux que le traducteur refuse (le générateur en fait exprès) et ceux qui feraient dépasser la limite d'exécution du générateur |
| `straight` | 64, 512, 4 096 | un seul bloc d'instructions vectorielles sur `v1` à `v8` (addition, produit, produit legacy, xor, entiers) |
| `nested` | 4, 16, 30 | régions masquées imbriquées (`s_and_saveexec`, saut `s_cbranch_execz` quand aucune ligne ne reste), chacune avec sa paire de SGPR à partir de `s40` (32 au plus avant VCC) |
| `loops` | 4, 32, 256 | boucles à la suite, comptées pour la wave (`s_cbranch_scc1`) ou par ligne, test avant ou après le corps |
| `registers` | 32, 128, 224 | autant de VGPR (de `v24` à `v247`), chacun fait du précédent, puis tous sommés : tous vivants à la fois |

Les formes pathologiques demandées (imbrication profonde, longues lignes droites, nombreuses boucles, beaucoup de registres) sont `nested`, `straight`, `loops` et `registers`. `random`, `straight` et `loops` passent par l'arbre d'instructions du générateur (`gen::valid` les accepte) ; `nested` et `registers` dépassent ce qu'il permet (profondeur 4, registres `v1` à `v8`) et sont assemblés directement, derrière le prologue du générateur.

## Catalogue

| Id | Ce qu'il mesure | Axes | Métrique | Où | Statut |
|---|---|---|---|---|---|
| `cpu.shader.decode` | `gfx10::decode` du code | programme (15) | ns par programme, latence | Mac, PC | testé sur Mac |
| `cpu.shader.ir` | forme SSA (`spill::build` : décodage, blocs, valeurs) | programme | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.structure` | structuration et analyses du graphe (`structure::structure`) | programme | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.uniformity` | `scalar::classes` (`emit/scalar.rs`), étapes précédentes hors mesure | programme | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.partition` | `partition::wave_form` puis `partition::prove` (`emit/partition.rs`, classes d'uniformité comprises) | programme | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.proofs` | `prove_legacy_products` sur un module DXIL synthétique de n produits legacy | produits : 64, 512, 4 096 | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.bitcode` | `Module::write` du module fini | programme | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.translate` | traduction complète depuis le code (`translate_built`) | programme | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.passes` | `Module::optimise` seul sur le module fini sans passes (`LARP_SHADER_OPT=0`, posé par le banc) | passe (6 et toutes), programme | ns, latence | Mac, PC | testé sur Mac |
| `cpu.shader.translate_memory` | blocs alloués, octets alloués, pic d'octets vivants d'une traduction (allocateur global compteur) | programme | octets, compte | Mac, PC, CI Ubuntu | testé sur Mac |
| `cpu.shader.translate.instructions` | instructions d'une traduction sous Callgrind | forme (taille du milieu) | `Ir`, compte | CI Ubuntu | compilé sur Mac, jamais exécuté |
| `cpu.shader.uniformity.instructions` | idem, analyse d'uniformité | forme | `Ir`, compte | CI Ubuntu | compilé sur Mac, jamais exécuté |
| `cpu.shader.partition.instructions` | idem, analyse de partition | forme | `Ir`, compte | CI Ubuntu | compilé sur Mac, jamais exécuté |
| `cpu.descriptor.sampler_lookup.model` | modèle portable du regard d'un draw sur un emplacement de sampler : rien, verrous (`make_from`), `sampler_stands` | chemin, threads 1/2/4/8, distribution (même, 16, uniforme), échecs 0/2/10 %, travail 0/300/3 000, écrivain | ns par appel et par thread, débit | Mac, PC | testé sur Mac |
| `cpu.descriptor.sampler_lookup` | le même regard sur un vrai `HostHeap` de samplers, sur le périphérique hôte | chemin, threads, distribution, travail, écrivain | ns par appel et par thread, débit | PC | compilé pour Windows |
| `cpu.descriptor.read_record` | `read_record::<3>` et `staged_record` (verrou de séquence de la bande), chaque lecture désignant la suivante | mots (trois, entier), écrivain | ns, latence | PC, CI Windows | compilé pour Windows |
| `cpu.descriptor.views` | `view_at` sous le verrou global de la table des vues | threads 1/2/4/8 | ns par appel et par thread, débit | PC, CI Windows | compilé pour Windows |
| `cpu.heap_pass.watches` | recherche, par la passe du tas, des emplacements qu'un changement de l'image touche : chaque plage testée (`scanned`) contre recherche par début de plage (`met`, `LARP_OPT_HEAP_PASS=1`) ; [../nuit/upstream-runtime.md](../nuit/upstream-runtime.md), section 2 | plages et changements (`w90000/c1`, `c8`, `c64`, `w20000/c8`) | ns, latence | PC, CI Windows | compilé pour Windows ; copie autonome `scripts/bench/heap_pass_met.rs` exécutée sur le Mac |

Les programmes de l'axe « programme » sont les 15 couples forme/taille du tableau précédent, nommés `forme/taille`. Une passe seule ne tourne qu'à la taille du milieu de chaque forme ; toutes les passes ensemble, à chaque taille.

### Identifiants Criterion et importation

`viper-lab results import criterion` ([resultats.md](resultats.md)) nomme une passe `cpu.` suivi du groupe Criterion, avec la fonction et la valeur du benchmark comme paramètres `function` et `value`. Chaque banc crée donc son groupe par `viper_bench::group(c, "cpu.shader.translate")`, qui retire `cpu.` (groupe `shader.translate`, dossier `target/criterion/shader.translate/straight_512/new/`, où `benchmark.json` garde `value_str` à `straight/512`) : l'import retrouve l'identifiant du catalogue. Les axes d'un banc Criterion sont, dans sa définition, ceux que l'import donne aux passes : `value` (le programme, `straight/512` ; le nombre de produits, `512` ; le cas des samplers, `t4/uniform/miss2/work0/writer0`) et `function` (la passe, le chemin `nothing`/`locks`/`stands`, `three`/`whole`). Pour les samplers, le champ `axes` décompose la valeur en threads, distribution, échecs, travail et écrivain. La mémoire et les instructions ne passent pas par Criterion et gardent leurs propres axes (`program`).

Le modèle des samplers ne croise pas tous ses axes (648 cas) : il croise threads et distribution sans rien d'autre, puis fait varier un axe à la fois autour de ce plan (échecs 2 et 10 % à 4 threads ; écrivain à 1, 4 et 8 threads ; travail 300 et 3 000 avec 2 % d'échecs et l'écrivain, à 1 et 8 threads), soit 21 cas de trois chemins. Le vrai regard (`larp-gpu`) suit le même plan sans l'axe des échecs : tous ses emplacements tiennent (le banc le vérifie avant de mesurer).

### Mesures multithreads

`viper_bench::threads::per_thread`, appelé dans `iter_custom` de Criterion : les threads de mesure partent ensemble derrière une barrière et chacun chronomètre ses propres appels, donc leur création n'est pas dans la mesure. La durée rendue est la moyenne de celles des threads ; Criterion la divise par son nombre d'itérations, ce qui donne des nanosecondes **par appel et par thread**. Le débit agrégé de n threads est n fois l'inverse ; la formule d'origine (mur / (threads × appels)) n'est plus calculée. L'écrivain, quand il y en a un, tourne sur un thread de plus jusqu'à la fin des mesures. Le chemin `nothing` mesure la boucle, le choix de l'index et le travail intercalé : c'est le terme à retrancher.

### Définitions `viper.bench/1`

Un fichier `benches/catalogue.json` par crate, tableau JSON d'une définition par banc. Aux champs d'[architecture.md](architecture.md) (`schema`, `id`, `version`, `description`, `kind`, `metric` avec `mode`, `ops_per_iteration`, `params`, `protocol`, `threshold_pct`, `floor`, `asm_hash`) s'ajoutent, que les lecteurs ignorent : `bench` (la cible qui le mesure), `harness` (`criterion`, `gungraun`, `count`), `deterministic`, `platforms` (`mac-indicative`, `owner-pc`, `ci-ubuntu`, `ci-windows-smoke`), et selon le cas `plan`, `axes`, `env`, `secondary`, `requires`, `metric.per`, `protocol.measurement_s`. Les comptes (octets, instructions) n'ont pas de `mode` : ils ne sont ni une latence ni un débit, et le lecteur strict de `viper-record` n'accepte que ces deux valeurs. Leur `protocol` dit le nombre de processus et de mesures par processus (`warmup_s` 0, ordre fixe). Aucun banc n'est marqué déterministe : les tables de hachage du traducteur sont semées au hasard, et les comptes d'allocations le montrent (section des observations).

Le plancher (`floor`) est un ordre de grandeur sous lequel un résultat est suspect, pris très en dessous des valeurs du Mac (au moins vingt fois) ; pour les regards de samplers, 0,2 ns par appel, moins d'un cycle à 5 GHz. `asm_hash` reste nul : l'empreinte de l'assembleur est à prendre sur la cible du PC (section suivante).

`crates/viper-bench/tests/catalogue.rs` vérifie chaque catalogue de `crates/*/benches/` : définition bien formée (avec les champs qu'exige le lecteur strict de `viper-record` : `kind`, `metric`, `mode` absent ou `latency`/`throughput`, `protocol` complet), identifiant unique, axes d'un banc Criterion limités à `function` et `value` et donnés en chaînes, banc existant qui nomme l'identifiant, et réciproquement chaque fichier de banc a au moins une définition et ne nomme aucun identifiant que son catalogue ignore. Un identifiant est « nommé » quand il apparaît entre guillemets (l'argument de `viper_bench::group`) ou entre accents graves (la documentation d'une fonction Gungraun). Il vit dans une crate portable pour vérifier aussi le catalogue de `larp-gpu`, dont les bancs ne compilent que sous Windows. Le test vérifie ces règles lui-même ; maintenant que `viper-record` est fusionné, il pourrait lire chaque définition par `viper_record::schema::Record::parse` en plus, ce qui n'est pas encore fait.

## Vérifications anti-élimination

Inspection de l'assembleur des boucles chronométrées, sur deux cibles : `aarch64-apple-darwin` par `objdump -d` des binaires de bancs construits par `cargo bench` (code final, LTO mince comprise), et `x86_64-pc-windows-msvc` par `cargo rustc --profile bench --target x86_64-pc-windows-msvc -- --emit asm` (assembleur après LTO de chaque module ; les compilateurs C factices, et pour la bibliothèque C d'`alloca` qu'utilise Criterion un `ar` factice qui écrit une archive vide valide). Ce qui a été vérifié :

| Banc | Cible | Constat |
|---|---|---|
| `cpu.descriptor.sampler_lookup.model` | aarch64 | boucle du thread après `Barrier::wait` et `Timespec::now` : index `(n + 977 t) & 0xfff` avec test de bornes, index passé par la pile (`black_box`), octet du chemin relu, puis `bl Heap::sampler_stands` et, s'il échoue, `bl Heap::make_from` ; chemin `nothing` : `cmn w22, #1` ; travail intercalé : boucle `madd` dont le résultat passe par la pile ; compte des trouvés accumulé et écrit en pile à la fin ; `Timespec::now` après la boucle |
| idem | aarch64 | `sampler_stands` : `ldapr` du mot de bande, `tst #0xffff`, `isb` dans l'attente, `ldp` de 16 octets de l'enregistrement, `dmb ishld`, second chargement de la bande, comparaison de l'étiquette, `ldapr` du mot `stands`, `cset eq` ; `make_from` : deux appels `pthread_mutex_lock` (bande et table des vues), chargements `ldapr`, copie de la vue par `ldr q0` |
| idem | x86-64 | même boucle (`andl $4095`, `callq sampler_stands`, puis `callq make_from`, `addq` du compte) ; `sampler_stands` : `pause`, `testw` du mot de bande, l'enregistrement en deux chargements de 8 octets (`movq (%r9)`, `movq 8(%r9)`), second chargement de la bande, `cmpl $1162434166` (l'étiquette `vVIE`), chargement de `stands`, `sete` |
| `cpu.shader.decode` | aarch64 | `Bencher::iter` : un `bl larp_shader::gfx10::decode` par itération, puis la libération du vecteur rendu ; rien n'est sorti de la boucle |
| `cpu.shader.ir`, `structure`, `uniformity`, `partition`, `bitcode` | aarch64 | un appel par itération à `spill::build`, `structure::without_live_quads`, `emit::scalar::classes`, `emit::lab::partition`, `Module::write` respectivement, suivi de la destruction du résultat |
| `cpu.shader.proofs`, `cpu.shader.passes` | aarch64 | dans `iter_batched`, la préparation (`lab::legacy_products`, `lab::lowered`) hors des appels à `Timespec::now`, la routine `Module::prove_legacy_products` ou `Module::optimise` entre eux |
| `cpu.descriptor.read_record` | x86-64 | `Records::read` : `pause`, `testw` du mot de bande, chargement de l'enregistrement, relecture de la bande ; l'écrivain : `lock incq` puis `lock addq $65535` sur la bande (`writing`) |
| `cpu.descriptor.sampler_lookup` | x86-64 | `HostHeap::sampler_stands` présent et appelé par `Samplers::look` |

Ce qu'il en ressort : le compilateur n'a ni supprimé, ni hissé, ni replié le travail mesuré, sur l'une ou l'autre cible. Les `black_box` des entrées passent par la pile, ce qui ajoute un aller-retour mémoire par itération, compté dans le chemin `nothing`.

**Une observation qui sortait du sujet : un défaut réel, corrigé.** Dans le code x86-64 de `larp-gpu`, le chemin aligné de `read_record::<3>` lisait l'enregistrement en **deux** chargements de 8 octets (`movq (%rsi), %rcx` puis `movq 8(%rsi), %rax`), alors que `read_words` (`descriptor.rs`) est écrit pour une seule lecture de 16 octets et que le commentaire de `Stripe` en tire la garantie de ne jamais lire un mélange de deux écritures du titre. Vu à trois endroits : `HostHeap::sampler_stands` et `Records::read` dans le banc (profil `bench`, LTO mince), et le chemin rapide inliné dans `sampler_tables` de la bibliothèque seule en `release` sans LTO (`cargo rustc -p larp-gpu --lib --profile release --target x86_64-pc-windows-msvc -- --emit asm -C codegen-units=1`). Cause : rustc abaissait la lecture volatile d'un `__m128i` en `load volatile i128`, que x86-64 exécute en deux chargements de 8 octets ; une écriture de 32 octets du titre pouvait tomber entre les deux (enregistrement déchiré). Le même code isolé dans un fichier donnait un seul `movaps` sur une lecture `load volatile <2 x i64>`, d'où la confusion initiale. **Corrigé** par `9f7cd57` : la lecture est un `movdqa` en assembleur en ligne ; l'assembleur release Windows x86-64 de `larp-gpu` le montre à ses 13 sites inlinés. Jamais exécuté sous Windows ; l'étape 3 de la section suivante le relit dans le build de banc. Pour un regard de sampler, un mélange ne faisait au pire que comparer une clé qui ne correspond pas (chemin lent) ou celle d'avant l'écriture ; pour `staged_record` (huit mots, lus en morceaux), ce n'est pas établi.

## Observations sur le Mac

**Observations du Mac seulement : rien ici ne prédit le 5600G ni ne sert de verdict.** Un passage, le 10 décembre 2026 de 00 h 03 à 00 h 17, sur le Mac de développement (Apple M3, 4 cœurs performance et 4 efficacité, 8 Go, macOS Darwin 25.6.0), rustc 1.98.1, profil `bench` (release, LTO mince), branche `viper/autolab-bench` à `9a5872c`. Temps de Criterion raccourcis (`--warm-up-time 1 --measurement-time 2 --sample-size 30`), un seul processus par banc, donc aucun intervalle entre processus. Charge moyenne à 1 minute de 20 au départ, puis 10 à 12 : d'autres agents compilaient et testaient en même temps, et les intervalles de confiance des plus petits bancs (le décodage surtout) sont larges. Chaque case est la médiane du temps par itération de Criterion (`estimates.json`) ; la mémoire est le plus petit et le plus grand compte de cinq traductions. Commande : `/private/tmp/claude-501/s/555001718838/scratchpad/mac-run/run.sh` (les trois bancs Criterion portables, puis `memory`).

### Traducteur, étape par étape

| Programme | decode | ir | structure | uniformity | partition | bitcode | translate | passes (toutes) | octets alloués | pic |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `random/1` | 8,55 µs | 252 µs | 15,8 µs | 80,5 µs | 238 µs | 18,3 µs | 435 µs | 199 µs | 0,64 Mo | 0,247 Mo |
| `random/8` | 84,2 µs | 1,92 ms | 131 µs | 248 µs | 1,81 ms | 36,1 µs | 2,41 ms | 733 µs | 2,59 à 2,69 Mo | 0,765 à 0,81 Mo |
| `random/32` | 286 µs | 5,29 ms | 1,65 ms | 2,49 ms | 11,1 ms | 132 µs | 12,2 ms | 3,23 ms | 14,8 à 14,9 Mo | 3,92 Mo |
| `straight/64` | 8,67 µs | 106 µs | 5,36 µs | 72,8 µs | 165 µs | 16,6 µs | 318 µs | 118 µs | 0,566 Mo | 0,229 Mo |
| `straight/512` | 78,5 µs | 536 µs | 26 µs | 696 µs | 917 µs | 38,7 µs | 1,42 ms | 1,25 ms | 2,25 Mo | 0,774 Mo |
| `straight/4096` | 1,35 ms | 5,4 ms | 192 µs | 5,43 ms | 7,28 ms | 225 µs | 10,5 ms | 9,01 ms | 16,8 Mo | 5,48 Mo |
| `nested/4` | 11,4 µs | 92,6 µs | 8,88 µs | 58,9 µs | 189 µs | 14,1 µs | 303 µs | 84,2 µs | 0,392 Mo | 0,165 Mo |
| `nested/16` | 31,1 µs | 220 µs | 36 µs | 75 µs | 2,57 ms | 19,6 µs | 773 µs | 192 µs | 0,884 à 0,909 Mo | 0,291 à 0,303 Mo |
| `nested/30` | 45,9 µs | 278 µs | 132 µs | 110 µs | 13,5 ms | 25,1 µs | 1,64 ms | 516 µs | 1,66 Mo | 0,534 Mo |
| `loops/4` | 8,55 µs | 70 µs | 16,5 µs | 31,4 µs | 160 µs | 15,3 µs | 598 µs | 116 µs | 0,47 Mo | 0,21 Mo |
| `loops/32` | 32,6 µs | 367 µs | 166 µs | 172 µs | 963 µs | 27,1 µs | 2,39 ms | 344 µs | 1,69 Mo | 0,556 Mo |
| `loops/256` | 377 µs | 2,07 ms | 10,2 ms | 2,8 ms | 17 ms | 109 µs | 44,4 ms | 2,6 ms | 25,3 Mo | 9,06 Mo |
| `registers/32` | 9,9 µs | 52,2 µs | 4,97 µs | 58,2 µs | 168 µs | 14,4 µs | 643 µs | 116 µs | 0,534 Mo | 0,233 Mo |
| `registers/128` | 30,7 µs | 144 µs | 12,5 µs | 158 µs | 446 µs | 19,9 µs | 1,37 ms | 283 µs | 1,21 Mo | 0,446 Mo |
| `registers/224` | 129 µs | 238 µs | 22,9 µs | 258 µs | 780 µs | 24,8 µs | 2,4 ms | 452 µs | 1,82 Mo | 0,679 Mo |

Passes seules, à la taille du milieu de chaque forme :

| Passe | `random/8` | `straight/512` | `nested/16` | `loops/32` | `registers/128` |
|---|---:|---:|---:|---:|---:|
| `dead` | 33,7 µs | 12,5 µs | 4,13 µs | 6,76 µs | 3,42 µs |
| `fold` | 126 µs | 44,1 µs | 15,9 µs | 30,9 µs | 24,4 µs |
| `reuse` | 1,09 ms | 540 µs | 145 µs | 200 µs | 208 µs |
| `facts` | 169 µs | 15,4 µs | 12 µs | 28,2 µs | 9,06 µs |
| `loads` | 141 µs | 17,9 µs | 7,96 µs | 30,4 µs | 7,94 µs |
| `fixed` | 140 µs | 21,9 µs | 11,4 µs | 82,2 µs | 11,5 µs |
| toutes | 733 µs | 1,25 ms | 192 µs | 344 µs | 283 µs |

Preuves de garde sur le module synthétique : 5,51 µs pour 64 produits, 43,2 µs pour 512, 297 µs pour 4 096.

Lecture, pour ce Mac et ces programmes :

- La traduction complète va de 0,3 ms (`nested/4`, `straight/64`) à 44 ms (`loops/256`). Sur une ligne droite, elle croît à peu près linéairement au-delà d'un socle d'environ 0,16 ms (0,32, 1,42 puis 10,5 ms pour 64, 512 et 4 096 instructions, soit environ 2,5 µs par instruction ajoutée).
- **Les boucles sont la forme la plus coûteuse.** De 32 à 256 boucles (×8), la traduction est multipliée par 18,6, la structuration par 61 (166 µs puis 10,2 ms), l'analyse d'uniformité par 16 et celle de partition par 18. La structuration se comporte comme une fonction quadratique du nombre de boucles.
- **L'analyse de partition est surlinéaire en profondeur d'imbrication** : 189 µs, 2,57 ms et 13,5 ms pour 4, 16 et 30 régions imbriquées, soit huit fois la traduction entière de `nested/30` (1,64 ms). Elle ne tourne pas dans la traduction par défaut (`LARP_WAVE_FLOW=proven` et `viper-lab` seulement) ; si elle y entrait, la profondeur serait son cas limite.
- Parmi les passes, `reuse` domine seule partout (540 µs sur 1,25 ms à `straight/512`). Sur `random/8`, elle coûte seule plus que toutes ensemble (1,09 ms contre 733 µs) : les autres passes réduisent d'abord le module. La part des passes dans la traduction ne se lit pas ici : sur le module fini sans elles (`LARP_SHADER_OPT=0`), toutes ensemble prennent 9,0 ms à `straight/4096` contre 10,5 ms pour la traduction entière avec elles ; les deux mesures ne portent pas sur le même module (ordre des étapes, option `FIRST` de la descente coupée). Pour la part réelle, comparer `cpu.shader.translate` dans deux processus, avec et sans `LARP_SHADER_OPT=0`.
- L'écriture du bitcode reste petite : 14 à 225 µs, de 0,25 % (`loops/256`) à 5 % (`nested/4`) de la traduction.
- Les preuves de garde sont linéaires, environ 73 ns par produit legacy.
- Le décodage seul paraît coûter plus par instruction sur les grands programmes (environ 80 ns à `straight/64`, 140 ns à `straight/512`, 330 ns à `straight/4096`), mais ses intervalles sont les plus larges du passage (997 µs à 1,75 ms pour `straight/4096`) : à revoir sur une machine calme avant d'y voir un défaut.
- Une traduction alloue de 0,39 Mo (`nested/4`) à 25 Mo (`loops/256`), avec un pic de 0,16 à 9 Mo vivants à la fois. Les comptes sont identiques d'une traduction à l'autre sauf pour `random/8`, `random/32` et `nested/16` (jusqu'à 4 % d'octets et 6 % de pic d'écart) : les tables de hachage semées au hasard changent l'ordre de travail. La même cause rendra les comptes d'instructions de Gungraun légèrement variables.

### Modèle des samplers (`cpu.descriptor.sampler_lookup.model`)

Nanosecondes par appel et par thread ; le débit agrégé de n threads est n fois l'inverse.

| Cas | nothing | locks | stands |
|---|---:|---:|---:|
| `t1/16/miss0/work0/writer0` | 0,886 | 11,9 | 2,14 |
| `t1/same/miss0/work0/writer0` | 0,925 | 12,8 | 2,36 |
| `t1/uniform/miss0/work0/writer0` | 0,864 | 14,1 | 2,22 |
| `t1/uniform/miss0/work0/writer1` | 1,22 | 18,2 | 2,8 |
| `t1/uniform/miss2/work300/writer1` | 520 | 520 | 508 |
| `t1/uniform/miss2/work3000/writer1` | 5 100 | 4 960 | 4 930 |
| `t2/16/miss0/work0/writer0` | 0,955 | 86,4 | 3,19 |
| `t2/same/miss0/work0/writer0` | 0,864 | 41,2 | 2,14 |
| `t2/uniform/miss0/work0/writer0` | 0,99 | 75,8 | 2,4 |
| `t4/16/miss0/work0/writer0` | 1,29 | 244 | 2,84 |
| `t4/same/miss0/work0/writer0` | 1,1 | 152 | 3,01 |
| `t4/uniform/miss0/work0/writer0` | 0,953 | 255 | 2,96 |
| `t4/uniform/miss0/work0/writer1` | 1,2 | 238 | 3,85 |
| `t4/uniform/miss2/work0/writer0` | 1 | 276 | 13,7 |
| `t4/uniform/miss10/work0/writer0` | 1,15 | 237 | 35,4 |
| `t8/16/miss0/work0/writer0` | 1,24 | 1 080 | 3,21 |
| `t8/same/miss0/work0/writer0` | 1,27 | 293 | 3,11 |
| `t8/uniform/miss0/work0/writer0` | 1,36 | 1 040 | 3,23 |
| `t8/uniform/miss0/work0/writer1` | 1,57 | 719 | 4,29 |
| `t8/uniform/miss2/work300/writer1` | 720 | 1 470 | 733 |
| `t8/uniform/miss2/work3000/writer1` | 7 570 | 8 200 | 7 140 |

Lecture :

- Les ordres de grandeur sont ceux du script ([mesures-workflow.md](mesures-workflow.md), 10.3) : le chemin rapide coûte 2,1 à 3,2 ns par appel et par thread sans écrivain (2,8 à 4,3 ns avec), à peu près indépendamment du nombre de threads et de la distribution ; la boucle seule en coûte 0,9 à 1,6 (dont un aller-retour en pile par itération pour le `black_box` de l'index).
- Les verrous coûtent 12 à 14 ns sans concurrence, puis 41 à 86 ns à 2 threads, 152 à 255 ns à 4 et 293 ns à 1,08 µs à 8. Avec un seul emplacement pour tous (`same`), 8 threads paient 3,5 fois moins qu'avec 16 emplacements ou une distribution uniforme : le comportement des `pthread_mutex` de macOS sous contention, qui ne se transpose pas au verrou de Windows.
- Quelques échecs suffisent à ramener le coût des verrous : à 4 threads, 2 % d'emplacements qui ne tiennent pas font passer le chemin rapide de 3,0 à 13,7 ns, 10 % à 35,4 ns.
- Avec du travail entre deux regards, l'écart dépend des threads : à 1 thread, aucun (le travail domine) ; à 8 threads et environ 450 ns de travail, les verrous ajoutent environ 750 ns par regard (1,47 µs contre 0,72), le chemin rapide rien de mesurable.

## Sur le PC du propriétaire (Codex)

Toutes les commandes depuis la racine du dépôt, build release, rien d'autre de lourd en marche, plan d'alimentation haute performance. Chaque commande écrit les échantillons bruts de Criterion sous `target/criterion/<groupe>/<fonction>/<valeur>/new/` (`sample.json`, `estimates.json`) ; ce sont eux qu'il faut rapporter, avec `git rev-parse HEAD`, la sortie de `rustc -Vv` et l'état de la machine.

1. Les bancs du traducteur, temps de Criterion par défaut (3 s de chauffe, 5 s de mesure, 100 échantillons), cinq processus par banc, dans un ordre tiré au hasard ([recherche-mesure.md](recherche-mesure.md), 8.4) :

   ```powershell
   cargo bench -p larp-shader --features lab --bench translator
   cargo bench -p larp-shader --features lab --bench passes
   cargo bench -p larp-shader --features lab --bench memory > memory.jsonl
   ```

2. Le modèle et les vrais regards, à comparer entre eux :

   ```powershell
   cargo bench -p viper-bench --features lab --bench sampler
   cargo bench -p larp-gpu --features lab --bench descriptor
   ```

   Le groupe `cpu.descriptor.sampler_lookup` demande le périphérique D3D12 (la carte) ; sans lui il est sauté avec un message. Pour un sous-ensemble, le filtre porte sur l'identifiant de Criterion, que `viper_bench::group` forme sans le préfixe `cpu.` : `<groupe>/<fonction>/<valeur>`, par exemple `descriptor.sampler_lookup/stands/t4/uniform/work0/writer0`. Ainsi `cargo bench -p larp-gpu --features lab --bench descriptor -- 'descriptor.sampler_lookup/stands'` ne mesure que le chemin rapide du vrai regard, et `cargo bench -p viper-bench --features lab --bench sampler -- 'descriptor.sampler_lookup.model/stands'` celui du modèle. Les fonctions sont `nothing`, `locks` et `stands` pour les regards, `three` et `whole` pour `descriptor.read_record`, et la valeur de `descriptor.views` est `t<threads>`.

3. Une seule fois, l'assembleur x86-64 des boucles, pour `asm_hash` et pour relire le correctif `9f7cd57` dans le build de banc (un seul `movdqa` attendu) :

   ```powershell
   cargo rustc -p larp-gpu --features lab --bench descriptor --profile bench -- --emit asm
   cargo rustc -p viper-bench --features lab --bench sampler --profile bench -- --emit asm
   ```

   puis chercher `sampler_stands` et `Records4read` dans `target\release\deps\descriptor-*.s` et noter si l'enregistrement y est lu en un chargement de 16 octets (`movdqa`, ce qu'impose `9f7cd57`) ou en deux de 8 (ce qui rouvrirait le défaut).

4. Les échantillons en enregistrements `viper.run/1` (`viper-record` est fusionné) : `viper-lab results import criterion target/criterion`. Aucune commande ne charge encore les définitions des catalogues (δ, sens, plancher) dans un magasin : sans elles, la comparaison prend δ = 2 % et « plus bas est mieux ».

5. Avant de se servir d'un banc pour décider : un étalonnage A/A (même binaire des deux côtés, plan complet) pour mesurer son taux de faux positifs et le plus petit écart détectable, à inscrire dans sa définition.

Ce qui reste interdit comme verdict : les temps de ce document, ceux de la CI, et toute comparaison à un seul processus par côté.

## Job CI à ajouter : instructions sous Gungraun

Le banc `instructions.rs` n'a jamais tourné : Valgrind ne fonctionne pas sous macOS sur Apple Silicon, et il n'est que compilé ici. Le job proposé, sur `ubuntu-latest`, en plus du job `portable` existant :

```yaml
  instructions:
    runs-on: ubuntu-latest
    timeout-minutes: 30
    env:
      GUNGRAUN_HOME: ${{ github.workspace }}/gungraun
    steps:
      - uses: actions/checkout@v6
        with:
          fetch-depth: 0
      - name: Install the toolchain of rust-toolchain.toml
        run: rustup toolchain install
      - uses: Swatinem/rust-cache@v2
        with:
          key: gungraun
      - name: Valgrind and the Gungraun runner (same version as the gungraun crate)
        run: |
          sudo apt-get update && sudo apt-get install -y valgrind
          cargo install gungraun-runner --version 0.20.1 --locked
      - name: Head, twice (the counts must agree)
        run: |
          cargo bench --locked -p larp-shader --features lab --bench instructions -- --save-baseline=head
          cargo bench --locked -p larp-shader --features lab --bench instructions -- --baseline=head --save-summary=json
      - name: Base against head
        if: github.event_name == 'pull_request'
        run: |
          git worktree add ../base "${{ github.event.pull_request.base.sha }}"
          if [ -f ../base/crates/larp-shader/benches/instructions.rs ]; then
            (cd ../base && cargo bench --locked -p larp-shader --features lab --bench instructions -- --save-baseline=base)
            cargo bench --locked -p larp-shader --features lab --bench instructions -- --baseline=base --callgrind-limits='ir=2%'
          fi
      - uses: actions/upload-artifact@v4
        with:
          name: gungraun
          path: gungraun
```

Points à régler à l'intégration :

- Le `gungraun-runner` installé doit être de la version exacte de la crate `gungraun` du `Cargo.lock` (0.20.1 aujourd'hui), sinon le banc refuse de tourner. Le mettre en cache (`~/.cargo/bin`) évite deux minutes de compilation par passage.
- Base et tête doivent écrire leurs résultats au même endroit pour que `--baseline=base` retrouve la référence, d'où `GUNGRAUN_HOME` pour tout le job (le runner le lit à la place de `target/gungraun`). Non essayé : à vérifier au premier passage.
- La double exécution de la tête dit si les comptes sont reproductibles. Ils ne le seront probablement pas à l'instruction près : les tables de hachage du traducteur sont semées au hasard, et les allocations de `random/8` et `nested/16` varient déjà d'une traduction à l'autre (observations). La limite dure de 2 % n'est à activer qu'après avoir vu l'écart de ces deux exécutions sur une vingtaine de passages ; en dessous, `--callgrind-limits` sert d'avertissement.
- Gungraun vide l'environnement des bancs : les commutateurs `LARP_*` y prennent leur valeur par défaut, sous Linux (hors Wine).
- Une PR qui modifie `difftest/gen.rs`, `difftest/asm.rs` ou `lab/mod.rs` change les programmes mesurés : la comparaison base/tête n'a alors pas de sens.
- Le job `portable` teste maintenant `viper-bench` (avec `viper-record`, `viper-trace` et `viper-capture`) : la vérification des catalogues tourne sous Linux et, par `--workspace`, sous Windows. Le job Gungraun, lui, n'est toujours pas dans la CI.

## Logique portable hors de `larp-gpu` ?

Non, pour aucun de ces bancs. Le chemin rapide des samplers tient en dix lignes (`sampler_stands`, `read_record`, `stands_key`) logées dans `HostHeap`, dont la construction demande le périphérique D3D12 ; les extraire dans une crate portable obligerait à éclater `HostHeap` et `descriptor.rs` (4 700 et 2 000 lignes) pour des bancs, et le modèle de `viper-bench` reproduit déjà ces lignes à l'identique, y compris le verrou de séquence et la disposition mémoire des enregistrements. Ce qui ne se transpose pas du Mac au PC n'est pas la logique mais l'environnement : le verrou de la bibliothèque standard (un `pthread_mutex` sous macOS, un verrou à `WaitOnAddress` sous Windows), la cohérence de cache du 5600G et le chargement de 16 octets ci-dessus. Les vrais regards se mesurent donc sous Windows, sur le vrai code, et le modèle sert à explorer les axes sur le Mac. L'extraction se justifierait si le modèle et le code divergeaient (ce que la comparaison des deux bancs sur le PC dira) ou si l'on voulait des comptes d'instructions déterministes de ces chemins en CI Linux.

## Ce qui n'est pas fait

- Les autres sites de verrou de [05-chemin-cpu.md](../05-chemin-cpu.md) (`list.state` par liste, `deferred` de `HostList::defer_refresh` et `bound_pipeline`, le verrou `kept` de `stage::take`, `made` par texture de `list::uses`, le verrou de soumission `Host::submitted`) n'ont pas de banc sur le vrai code : chacun demande une liste du titre vivante, une liste hôte avec ses copies de la mémoire du titre, ou une texture hôte, que seul un harnais de rejeu saurait monter. Pour eux, la mesure reste en jeu : zones Tracy et compteurs `drawstat` du build de diagnostic. Des « recherches de table » de vues, seule la lecture de l'enregistrement (`staged_record`) est mesurée ; `stage::take` demande une ressource hôte.
- Les preuves de garde sont mesurées sur un module DXIL synthétique, pas sur les modules du traducteur : elles consomment leur liste de produits dans `Shader::finish`, avant toute capture possible sans toucher à `src/`.
- Les passes sont mesurées sur le module fini sans elles, après `single_latches` et `skip_empty_edges` ; dans la traduction, elles tournent avant ces deux étapes.
- Pas d'axe des échecs dans le vrai regard des samplers, pas de relecture d'une séquence réelle d'emplacements, pas d'épinglage des threads.
- `asm_hash` est vide partout ; les bancs n'ont pas d'étalonnage A/A ; aucun n'a tourné sous Windows ni en CI (la CI ne lance que la vérification des catalogues).
- `viper/autolab-bench` est fusionné dans `viper/autolab` (`4b30826`). Restent deux suites de la fusion : le test des catalogues vérifie toujours les règles lui-même au lieu de lire chaque définition par le lecteur strict de `viper-record`, et le banc des passes pose toujours `LARP_SHADER_OPT=0` par la variable d'environnement au lieu de la portée d'options (`with_options`).

## Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | Validé sur la RX 6700 XT |
|---|---|---|---|---|---|
| Bancs Criterion du traducteur (`translator`, `passes`) | oui | oui, une exécution | oui | non (les bancs ne tournent pas en CI) | en attente |
| Mémoire d'une traduction (`memory`) | oui | oui | oui | non | en attente |
| Instructions sous Gungraun (`instructions`) | oui | compilé seulement | non construit (Linux) | non : job à ajouter | sans objet |
| Modèle des samplers (`viper-bench`, `sampler`) | oui | oui, une exécution | oui | non | en attente |
| Vrais regards de `larp-gpu` (`descriptor`) | oui | non (Windows) | oui | non | en attente |
| Catalogues et leur vérification | oui | oui | oui | oui : jobs `portable` et `windows`, passage archived (`a1be5eb`) vert ; second passage, branche entièrement fusionnée, en cours | sans objet |
| Vérification de l'assembleur | faite à la main | aarch64 | x86-64 par `--emit asm` ; le défaut des deux chargements de 8 octets corrigé par `9f7cd57` (`movdqa`, 13 sites dans l'assembleur release) | non | `asm_hash` et le `movdqa` à relire sur le PC |
