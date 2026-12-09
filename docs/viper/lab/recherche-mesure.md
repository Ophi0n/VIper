# Recherche : méthodologie de mesure et benchmarking continu

Document de recherche pour le laboratoire de performance autonome de VIper (catalogue de microbenchmarks CPU isolés, orchestrateur portable, enregistrements de résultats normalisés, historique, détection de régression, bisection). Domaine couvert : la méthode de mesure et le benchmarking continu. Rien n'a été exécuté pour l'écrire : ni binaire, ni benchmark, ni git ; seules des pages, des sources et des articles ont été lus, le 9 décembre 2026.

**Étiquettes.** Chaque affirmation factuelle porte une étiquette :

- **[V]** vérifié à la source citée (documentation, code source ou article lus pour ce document) ; **[V2]** vérifié seulement à une source secondaire (billet, résumé, moteur de recherche citant la source) ;
- **[D]** déduit ou calculé par l'auteur à partir de sources vérifiées ou du code de VIper ;
- **[NV]** non vérifié : page illisible ou non consultée, ou souvenir non recoupé.

Les coûts sont des **estimations** en jours-agent (un agent de code travaillant sur le dépôt, sans compter l'attente des campagnes sur le PC du propriétaire).

---

## 0. Point de départ : ce que mesurent aujourd'hui les outils de VIper

### 0.1 Le microbenchmark des samplers

Le chiffre suspect (0,4 ns par lecture d'emplacement de sampler, [09-journal-des-pistes.md](../09-journal-des-pistes.md)) vient du test ignoré `benchmark_sampler_stands_vs_mirror_locks` (`crates/larp-gpu/src/descriptor/host.rs`, ligne 4646). Lecture du code [D] :

- le temps mesuré est `begun.elapsed() / (THREADS × LOOKS)`, avec huit threads lancés dans un `thread::scope` à l'intérieur de la zone chronométrée. Le chiffre est donc un **débit agrégé** de huit threads, pas une latence : 0,4 ns agrégé vaut 0,4 × 8 = 3,2 ns par opération et par thread, soit une quinzaine de cycles à 4,4 GHz (fréquence maximale annoncée du 5600G, [NV]). Ce n'est pas impossible pour un `load(Acquire)` sur x86, une comparaison, un modulo et un appel par `&dyn Fn` ; le chiffre n'est pas nécessairement celui d'une boucle hissée, mais il ne mesure pas ce que son libellé dit ;
- symétriquement, 121,7 ns agrégé vaut environ 974 ns par prise de verrou et par thread : c'est un coût en contention, pas un coût unitaire ;
- le lancement et la jonction des threads sont dans la zone chronométrée ; les deux variantes passent dans un ordre fixe (verrous puis lecture libre), une seule fois, sans échauffement, sans répétition, sans intervalle de confiance ;
- `black_box` n'est appliqué qu'au compte final (`black_box(found)`), pas aux entrées ; les emplacements et `stands_key(i, generation)` sont des valeurs que le compilateur voit. Un chargement atomique `Acquire` n'est en pratique pas hissé hors d'une boucle par LLVM, mais rien dans le test ne le prouve : seule une inspection de l'assembleur, ou un comptage d'instructions par itération, le dirait.

Conclusion pour la suite : un microbenchmark de VIper doit déclarer s'il mesure une latence ou un débit, par thread ou agrégé, et prouver que l'opération mesurée est exécutée (section 3).

### 0.2 Les scripts de banc en jeu

`scripts/bench/Run-Bench.ps1` alterne A-1, B-1, A-2, B-2… avec trois passes par côté ; `Summarize-Bench.ps1` compare la différence des médianes des deux côtés (calculées sur **tous** les relevés de 5 secondes de toutes les passes d'un côté) à l'écart maximal entre médianes de passes d'un même côté, et conclut « not distinguishable from noise » si la différence est dans cet écart [D, lecture du script]. Trois défauts de méthode, au regard de la littérature de la section 4 :

- l'alternance fixe est le schéma « multiple interleaved trials » qu'Abedi et Brecht montrent vulnérable aux variations périodiques de l'environnement ; il faut tirer l'ordre au hasard dans chaque tour [V, section 4.7] ;
- regrouper les relevés de 5 secondes de plusieurs passes traite des mesures autocorrélées d'un même lancement comme des réplicats indépendants ; l'unité expérimentale est le lancement (Kalibera et Jones, section 4.1) [D] ;
- avec trois passes par côté, aucun test de rang ne peut conclure : la plus petite valeur p bilatérale atteignable par un test de Mann-Whitney exact à 3 contre 3 est 2/C(6,3) = 2/20 = 0,10 [D, calcul]. La règle de l'écart n'a pas de taux d'erreur connu.

### 0.3 Ce qui est déjà juste

`viper-lab report --baseline` compare des statistiques déterministes (instructions ISA, VGPR, taille DXIL) avec des seuils fixes (+1 % d'instructions, +8 VGPR, +2 % de DXIL). Pour des mesures déterministes, c'est la bonne méthode : Hoefler et Belli demandent de dire qu'une mesure est déterministe et de ne réserver les intervalles de confiance qu'aux mesures non déterministes (règle 5) [V]. Cette partie du laboratoire n'a pas besoin de statistiques, seulement d'une preuve de déterminisme (deux passes identiques au bit près).

---

## 1. Harnais de microbenchmarks Rust

### 1.1 Criterion.rs (et cargo-criterion)

**Problème résolu.** Mesurer une fonction Rust en temps réel avec une estimation robuste, des intervalles de confiance et une comparaison à une référence enregistrée, sans que l'utilisateur écrive la boucle de mesure.

**Fonctionnement** [V, livre et code source].

- Échauffement : la routine tourne 1, 2, 4… fois en doublant jusqu'à dépasser `warm_up_time` ; le temps par itération obtenu dimensionne la mesure.
- Échantillonnage : `sample_size` échantillons ; en mode linéaire, l'échantillon i compte i × d itérations (d, 2d, …, Nd), d étant choisi pour remplir `measurement_time` et au moins 1 (la mesure peut donc durer plus longtemps que prévu). `SamplingMode::Auto` passe en mode plat (même nombre d'itérations par échantillon) quand le temps attendu dépasse deux fois la cible ; le mode plat empêche le calcul de la pente.
- Estimation : chaque échantillon est chronométré en bloc. La pente de la régression linéaire (itérations, temps total) donne le temps par itération ; l'ordonnée à l'origine absorbe le surcoût constant de chaque échantillon. La pente et ses bornes viennent d'un bootstrap qui rééchantillonne les couples (itérations, temps). Moyenne, médiane, écart type et MAD sont bootstrappés séparément sur les temps par itération.
- Valeurs aberrantes : classées par les clôtures de Tukey (1,5 et 3 IQR), signalées, **jamais retirées**.
- Comparaison à une référence : test t à deux échantillons sur les temps par itération ; la distribution nulle du t est obtenue en mélangeant les deux échantillons puis en rééchantillonnant (`mixed::bootstrap`), et la valeur p est bilatérale. Si p ≥ `significance_level`, verdict « No change ». Sinon, l'intervalle de confiance du **changement relatif de la moyenne** est comparé à ± `noise_threshold` : entièrement au-dessus, « Regressed » ; entièrement en dessous, « Improved » ; sinon « Change within noise threshold » (`report.rs`, `compare_to_threshold`).
- Valeurs par défaut (`impl Default for Criterion`) : 100 échantillons, 3 s d'échauffement, 5 s de mesure, 100 000 rééchantillonnages, niveau de confiance 0,95, seuil de signification 0,05, seuil de bruit 0,01.
- Boucles : `iter` exécute `black_box(routine())` dans la boucle chronométrée (la sortie est donc toujours passée à `black_box`, et son `Drop` est chronométré) ; `iter_batched` sépare la préparation ; `iter_custom` laisse l'utilisateur chronométrer lui-même (cas des benchmarks multithreads). La documentation déconseille de boucler soi-même autour d'une fonction courte : la régression s'en charge.
- Sorties : `sample.json` (itérations et temps bruts de chaque échantillon), `estimates.json`, `tukey.json`, `benchmark.json` sous `target/criterion/<id>/new/` ; `raw.csv` avec la fonction `csv_output`. cargo-criterion ajoute `--message-format=json`, une ligne JSON par benchmark (`iteration_count`, `measured_values`, `typical`, `mean`, `median`, `median_abs_dev`, `slope` avec bornes, `change` avec verdict).
- Depuis 0.8.0 : décalage de pile par `alloca` (fonction `alloca`) pour réduire l'effet de placement mémoire ; le décalage vaut `i % page_size` octets pour l'échantillon i, il est déterministe, pas aléatoire.

**État de maintenance** [V]. Le développement a quitté `bheisler/criterion.rs` pour l'organisation `criterion-rs` (le README de l'ancien dépôt l'annonce, faute de disponibilité du mainteneur). Versions : 0.5.1 (mai 2023), 0.6.0 (mai 2025), 0.7.0 (juillet 2025), 0.8.0 (novembre 2025), 0.8.2 (4 février 2026), dernière publiée. MSRV 1.86 depuis 0.8.0 (VIper : chaîne 1.98.1, `rust-version` 1.88, compatible [D]). `criterion::black_box` est déprécié au profit de `std::hint::black_box` depuis 0.6.0. **cargo-criterion** : dernière version 1.1.0 du 28 juillet 2021, toujours sous `bheisler` ; à considérer comme dormant [D].

**Pertinence pour VIper.** Bonne pour les microbenchmarks en temps sur le PC du propriétaire : statistiques sérieuses, échantillons bruts sur disque, comparaison à une référence, maintenance reprise. Le modèle de comparaison a deux faiblesses pour nos besoins [D] : il compare des échantillons d'**un seul processus** par côté (aucun niveau « exécution » au sens de Kalibera, donc l'effet de placement ou d'état de la machine entre deux lancements n'entre pas dans l'intervalle), et la référence est le dernier passage enregistré, pas un passage entrelacé.

**Réutilisable directement.** La crate (Apache-2.0 OU MIT, compatibles avec une utilisation par un projet GPL-3.0-or-later, [NV] pour la vérification FSF du jour, page inaccessible) ; le format `sample.json` comme source d'échantillons bruts ; `iter_custom` pour les benchmarks multithreads.

**À adapter.** L'orchestrateur doit lancer chaque benchmark dans plusieurs processus, dans un ordre tiré au hasard, et faire l'analyse entre exécutions lui-même (section 8). Limite connue [V, livre] : un benchmark placé dans `benches/` est une crate séparée et n'accède qu'aux éléments `pub` d'une crate qui fournit une `rlib` ; les primitives privées de `larp-gpu` (comme `stands_key`) devront être exposées derrière une fonction `bench` (module `#[doc(hidden)] pub`) ou mesurées depuis du code de la crate [D].

**Coût (estimation).** 0,5 jour-agent pour la mise en place (dépendance, profil `bench`, premier benchmark) ; 0,25 à 0,5 par benchmark porté depuis un test `#[ignore]` ; 1 jour pour le lecteur `sample.json`/`estimates.json` vers les enregistrements du laboratoire.

**Limites.** La FAQ déconseille Criterion dans une CI en nuage : « Virtualization introduces a great deal of noise » [V]. Le seuil de bruit à 1 % porte sur la moyenne, sensible aux queues. Les opérations de l'ordre de la nanoseconde restent mesurables grâce à la pente, à condition que l'opération soit réellement exécutée (section 3). `larp-gpu` dépend de `windows-sys` sans condition (`crates/larp-gpu/Cargo.toml`) : ses benchmarks ne compilent que sous Windows [D].

**Validation.** Mac : compilation et exécution des benchmarks des crates portables (chiffres indicatifs seulement). CI : exécution en mode test sous `windows-latest` et `ubuntu-latest` pour prouver qu'ils tournent (le mode `cargo test --benches` de Criterion exécute chaque benchmark une fois, [NV]). PC du propriétaire : seule machine dont les temps décident.

### 1.2 divan

**Problème résolu.** Microbenchmarks à l'attribut (`#[divan::bench]`), paramétrés par arguments, types ou constantes, avec mesure de contention et comptage d'allocations.

**Fonctionnement** [V, docs.rs et dépôt]. Option `threads` : le benchmark tourne sur plusieurs threads, « This enables you to measure contention on atomics and locks », avec une liste de nombres de threads possible. `sample_count`, `sample_size`, `min_time`, `max_time`, `skip_ext_time` réglables par attribut, variable d'environnement ou option. Une valeur renvoyée par le benchmark passe par `black_box` et son `Drop` est différé après la boucle de l'échantillon. `AllocProfiler` enveloppe l'allocateur global et compte appels et octets par thread (stockage local au thread ; les threads non lancés par divan ne sont pas comptés ; le comptage a lieu pendant la mesure et la perturbe). Deux minuteries : celle du système par défaut, ou le compteur d'horodatage du CPU (TSC) ; le surcoût de la boucle est mesuré et soustrait de chaque échantillon, avec saturation à zéro [V, source 0.1.x]. Le rapport donne le plus rapide, le plus lent, la médiane et la moyenne. `--test` exécute chaque benchmark une fois.

**État** [V]. 0.1.21 du 10 avril 2025, dernière version ; MIT OU Apache-2.0. Pas de sortie JSON (issue #10 ouverte depuis octobre 2023), pas de comparaison à une référence (issue #71), pas de bootstrap (issue #96, septembre 2026), un rapport de résultats bimodaux (#77).

**Pertinence pour VIper.** L'option `threads` et `AllocProfiler` répondent exactement à des questions du chemin CPU (contention sur les verrous de descripteurs, allocations par draw). Mais sans sortie lisible par machine ni comparaison, divan ne peut pas être le producteur des enregistrements du laboratoire [D].

**Réutilisable directement.** La crate pour des mesures exploratoires ; l'idée de `AllocProfiler` (envelopper `GlobalAlloc`, compteurs locaux au thread) pour un compteur d'allocations propre au laboratoire.

**À adapter.** Il faudrait analyser la sortie texte ou écrire un rapporteur : fragile tant que l'issue #10 n'est pas résolue.

**Coût (estimation).** 0,5 jour-agent pour un usage exploratoire ; un compteur d'allocations maison à la manière d'`AllocProfiler`, intégré aux enregistrements : 1 jour.

**Limites.** La soustraction du surcoût de boucle, à saturation à zéro, rend fragile la mesure d'opérations de l'ordre du surcoût lui-même [D]. La statistique mise en avant (le plus rapide) est biaisée vers le bas [D].

**Validation.** Mac pour l'exploration ; le comptage d'allocations d'un code monothread est déterministe et peut être vérifié en CI [D].

### 1.3 tango-bench

**Problème résolu.** Détecter de petites différences entre deux versions d'un code malgré le bruit de la machine, par mesure **appariée** : la référence et le candidat sont exécutés en alternance, et c'est la différence par paire qui est analysée.

**Fonctionnement.** Principe exposé par l'auteur [V, billet « Paired benchmarking »] : les deux fonctions subissent les mêmes conditions au même moment, le biais commun s'annule dans la différence ; dans son expérience, une comparaison non appariée donnait un sens opposé selon l'ordre de passage (« the function being run last tends to have an advantage »). Code [V, `lib.rs`] : différences candidat moins référence par paire, normalisées par le nombre d'itérations, filtrage IQR optionnel (clôture 1,5 IQR) ; changement déclaré significatif si `|z| ≥ 2,6` (commentaire : 99 %) **et** si le pourcentage dépasse `--noise-threshold` (0,5 % par défaut). Depuis 0.8.0, les benchmarks tournent dans des processus isolés (« Commpage: Process-Isolated Benchmarking via Shared Memory ») et Windows n'exige plus `-Zexport-executable-symbols` [V, notes de version] ; la documentation de l'API décrit un mode « worker » enfant qui reçoit ses commandes en JSON-RPC et écrit ses échantillons dans une page partagée de synchronisation en lock-step [V, docs.rs] ; le détail de l'appariement entre les deux processus n'a pas été lu dans le code [NV]. Option `-p` : exécution sur deux threads en parallèle au lieu d'un entrelacement. `-d` vide les échantillons bruts en CSV. Annonce : détecter un changement de 1 % en 1 seconde « in at least 9 out of 10 test runs » [V, README, non reproduit].

**État** [V]. 0.9.0 du 16 octobre 2026 ; licence MIT ; macOS, Linux et Windows annoncés.

**Pertinence pour VIper.** C'est le seul harnais Rust qui implémente le plan apparié que la littérature recommande (sections 4.7, 4.8). Pour une comparaison de deux variantes d'une même primitive (verrou contre chargement atomique), ou de deux commits exportés, il donne la meilleure sensibilité par seconde de mesure [D].

**Réutilisable directement.** La crate (MIT) pour les comparaisons A/B de primitives ; le schéma statistique (z sur différences appariées et seuil de pertinence) comme référence pour l'orchestrateur.

**À adapter.** Un z avec seuil fixe suppose des différences indépendantes ; c'est raisonnable pour des paires de quelques microsecondes, moins pour des processus entiers. Le format de sortie texte et CSV doit être converti vers nos enregistrements.

**Coût (estimation).** 1 jour-agent pour un premier couple de benchmarks appariés et la conversion CSV.

**Limites.** Évaluation publiée par l'auteur seulement (une tâche, son portable) [V]. L'API a changé d'architecture en 0.8.0 ; il faut s'attendre à des ruptures [D].

**Validation.** PC du propriétaire (A/A d'abord : deux fois la même fonction, le taux de faux positifs doit rester sous 1 % au seuil 2,6). Mac : tests de fonctionnement.

### 1.4 Gungraun (anciennement iai-callgrind)

**Problème résolu.** Mesurer sans bruit : exécuter le benchmark une fois sous Valgrind (Callgrind, Cachegrind, DHAT) ou sous `perf` Linux et compter les instructions et les accès simulés, au lieu de chronométrer.

**Fonctionnement** [V, guide et dépôt]. Bibliothèque et harnais `cargo bench` ; benchmarks de bibliothèque et de binaire. Métriques : instructions (`Ir`), cycles estimés, et autres événements des outils ; Valgrind ≥ 3.20 (Cachegrind ≥ 3.22), `perf` ≥ 5.9 pour la mesure de régions ; symboles de débogage requis dans le profil `bench`. Détection de régression optionnelle : limites « douces » en pourcentage par rapport au passage précédent, limites « dures » en valeur absolue, par benchmark ou en ligne de commande (`--callgrind-limits`, variables `GUNGRAUN_*`) ; une régression fait échouer le benchmark avec le code de sortie 3. Les limites douces sur les métriques `perf` ne sont signalées que si le changement est statistiquement significatif (paramètre `alpha`) ; pas pour les outils Valgrind, déterministes. `--tool-runner` permet d'exécuter Valgrind ou `perf` dans un conteneur (Docker, Podman).

**État** [V]. La crate `gungraun` (0.20.1 du 28 novembre 2026, Apache-2.0 OU MIT) succède à `iai-callgrind` (dernière 0.16.2 du 4 décembre 2026, qui pointe déjà vers le dépôt `gungraun/gungraun`). La date et le motif du changement de nom ne sont pas documentés dans les pages lues [NV]. `rust-lang/compiler-builtins` a migré ses scripts de benchmark vers `gungraun` [V2]. Plateformes : ne tourne pas sous Windows [V] ; Valgrind n'a pas de prise en charge officielle de macOS sur Apple Silicon (la liste de valgrind.org s'arrête à x86 et AMD64 Darwin ; un fork communautaire donne l'arm64 comme expérimental) [V2].

**Pertinence pour VIper.** C'est la seule mesure de temps de calcul CPU exploitable sur les runners partagés de GitHub (section 7). Elle convient aux crates portables (`larp-shader`, `larp-formats`, `larp-pipeline`, `larp-core`, `larp-pe`, `viper-lab`), donc au traducteur, pas à `larp-gpu` (Windows seulement) [D].

**Réutilisable directement.** La crate (Apache-2.0 OU MIT) ; son mécanisme de limites douces et dures et son code de sortie pour faire échouer une PR.

**À adapter.** Pour `larp-gpu`, extraire la logique pure (calcul de clés, tables) dans des modules sans dépendance Windows, ou se contenter du temps sur le PC [D]. Sur le Mac : exécuter dans un conteneur Linux arm64 via `--tool-runner` (non essayé, [D]) ; les comptes arm64 ne sont pas comparables aux comptes x86-64 de la CI.

**Coût (estimation).** 1 à 2 jours-agent : job CI Ubuntu (installation de Valgrind, profil `bench` avec symboles), cinq à dix benchmarks du traducteur, comparaison base/tête dans le même job.

**Limites.** Un compte d'instructions n'est pas un temps : il ignore les attentes mémoire réelles, la contention et la fréquence ; les cycles estimés de Callgrind sont une métrique relative [V]. Le code instrumenté tourne bien plus lentement (Callgrind 5 à 20 fois selon rustc-perf, [V]). Les comptes varient avec la version du compilateur, de Valgrind et de la libc, et avec tout aléa du programme (par exemple les graines aléatoires de `HashMap` par défaut) [D].

**Validation.** CI Ubuntu : deux passages du même commit doivent donner des `Ir` identiques ou à quelques instructions près ; sinon, chercher la source d'aléa avant d'activer une limite.

### 1.5 CodSpeed

**Problème résolu.** Service hébergé de benchmarking continu en CI, avec des mesures indépendantes du runner.

**Fonctionnement** [V, documentation]. Instrument « CPU simulation » : le benchmark tourne une fois sous un fork de Valgrind propre à CodSpeed ; le temps est estimé par cycles ≈ cycles d'instructions + défauts L1 × coût L2/L3 + défauts de dernier niveau × coût mémoire, divisé par une fréquence constante ; les instructions sont pondérées par des coûts mesurés sur de vrais CPU ; **les appels système sont exclus**. Instrument « walltime » : temps réel, avec un avertissement explicite que son usage sur les runners hébergés standard donne des données incohérentes ; d'où des « macro runners » nus, réservés aux organisations. Intégrations Rust : `codspeed-criterion-compat`, `codspeed-divan-compat`.

**Pertinence pour VIper.** La méthode (comptage plus modèle de cache simple) est pertinente ; le service l'est moins : dépôt privé, données envoyées à un tiers, conditions tarifaires pour un dépôt privé non vérifiées [NV], et aucun matériel AMD de la famille Zen 3 [D].

**Réutilisable directement.** Rien de nécessaire : Gungraun couvre la même mesure sans service. Les couches de compatibilité sont sous licence libre [NV pour la licence exacte].

**À adapter.** Si le propriétaire voulait un tableau de bord hébergé, il faudrait accepter l'envoi des résultats et le fork de Valgrind.

**Coût (estimation).** 0,5 jour-agent pour un essai ; non recommandé.

**Limites.** Pas de mesure des appels système ni du multithread réel ; la précision annoncée n'est pas chiffrée dans la page [V].

**Validation.** Sans objet tant que non retenu.

### 1.6 Synthèse des harnais Rust

| Harnais | Version, date | Licence | Mesure | Sortie machine | Comparaison | Plateformes utiles à VIper |
|---|---|---|---|---|---|---|
| Criterion.rs | 0.8.2, 02/2026 | Apache-2.0/MIT | temps, pente, bootstrap | `sample.json`, `estimates.json` | référence enregistrée, t bootstrappé + seuil 1 % | Mac (indicatif), PC (décisif), CI (mode test) |
| cargo-criterion | 1.1.0, 07/2021 | Apache-2.0/MIT | idem | JSON ligne à ligne | idem | dormant, à éviter |
| divan | 0.1.21, 04/2025 | MIT/Apache-2.0 | temps, threads, allocations | non (issue #10) | non | exploration |
| tango-bench | 0.9.0, 10/2026 | MIT | différences appariées | CSV des échantillons | z ≥ 2,6 et > 0,5 % | PC (A/B fin), Mac |
| Gungraun | 0.20.1, 11/2026 | Apache-2.0/MIT | instructions, cache simulé, `perf` | oui (sorties d'outils) | limites douces et dures, code 3 | CI Ubuntu, conteneur Linux sur Mac |
| CodSpeed | service | service propriétaire | instructions + modèle de cache | service | service | non retenu |

Toutes les dates et licences de ce tableau sont [V] (crates.io et dépôts).

---

## 2. Google Benchmark (C++) : ce qu'il enseigne

**Problème résolu.** Bibliothèque C++ de microbenchmarks la plus répandue ; ses choix servent de référence à d'autres harnais.

**Fonctionnement** [V, guide utilisateur, `tools.md`, `reducing_variance.md`, issue #1051].

- `DoNotOptimize(expr)` force le **résultat** à être placé en mémoire ou en registre ; il « does not prevent optimizations on `<expr>` in any way ». `ClobberMemory()` est une barrière mémoire pour le compilateur qui force les écritures en attente vers la mémoire globale (GNU et MSVC seulement).
- `--benchmark_repetitions=N` : N répétitions, agrégats moyenne, médiane, écart type et coefficient de variation ; `--benchmark_report_aggregates_only` et `--benchmark_display_aggregates_only`.
- `--benchmark_enable_random_interleaving` : découpe chaque benchmark en morceaux exécutés en ordre aléatoire entre benchmarks. Mesures de la proposition (issue #1051) : sur un benchmark, écart type relatif entre passes de 1,37 % à 1,01 % et MAD relatif de 1,25 % à 0,67 % ; sur environ 800 microbenchmarks, variance entre passes réduite d'environ 50 % en moyenne ; 12 répétitions retenues après essai de 10, 12 et 20.
- `->Threads(n)`, `->ThreadRange(min, max)`, `->DenseThreadRange` ; temps CPU par défaut, `UseRealTime()` pour le temps réel.
- Avertissement « CPU scaling is enabled » quand la fréquence varie ; le document de réduction de variance recommande le gouverneur `performance`, la coupure du turbo, l'affinité (`taskset`), la priorité, la coupure du SMT et de l'ASLR (`MaybeReenterWithoutASLR`), et note que la plupart des réglages sont propres à Linux.
- `--benchmark_format=json`, `--benchmark_out` ; deux clés `context` et `benchmarks` ; le rapporteur CSV est déprécié.
- `compare.py` : différences `(new − old) / |old|` ; test U de Mann-Whitney avec l'avertissement qu'il faut un « LARGE (no less than 9) number of repetitions » ; affichage de la valeur p et des nombres de répétitions (« U Test, Repetitions: 27 vs 27 »).

**Pertinence pour VIper.** Pas de code C++ à mesurer, mais quatre règles transposables [D] : le contexte de la machine est enregistré avec chaque résultat ; l'entrelacement aléatoire réduit la variance entre passes ; un test de rang exige au moins une dizaine de répétitions ; la version JSON tolère les champs inconnus (« consumers should ignore unknown fields »), principe à reprendre pour nos enregistrements.

**Réutilisable directement.** Les idées ; le format JSON comme modèle. Licence Apache-2.0 [NV, non relue aujourd'hui].

**À adapter.** Les réglages de réduction de variance sont pour Linux ; leurs équivalents Windows (plan d'alimentation, affinité par `start /affinity`, désactivation du boost dans le BIOS) ne sont documentés ni là ni dans ce document [NV].

**Coût.** Nul en code ; les règles entrent dans l'orchestrateur (section 8).

**Limites.** `DoNotOptimize` ne protège que le résultat ; les mêmes pièges que `black_box` (section 3).

**Validation.** Sans objet.

---

## 3. `std::hint::black_box` et la mesure de la nanoseconde

**Problème résolu.** Empêcher l'optimiseur de supprimer, de replier ou de hisser le travail mesuré.

**Garanties exactes** [V, documentation de la bibliothèque standard]. `black_box` est l'identité, avec une indication au compilateur d'être pessimiste. Elle n'est fournie « on a "best-effort" basis » ; son effet dépend de la plateforme et du générateur de code ; un programme ne peut pas s'appuyer dessus pour sa correction ; aucune garantie pour la cryptographie. Pour le benchmarking, en revanche, elle « can generally be relied upon ». Deux rôles : empêcher les optimisations fondées sur la valeur qu'elle renvoie, et forcer le calcul de la valeur qu'elle reçoit. Elle n'agit que sur ce qu'elle enveloppe : `black_box(5 * 10)` peut être replié en 50, `black_box(5) * black_box(10)` ne le peut pas. Stable depuis Rust 1.66.0 ; utilisable en contexte `const` depuis 1.86.0, où elle n'a aucun effet. L'exemple de la documentation enveloppe les entrées **et** le résultat de l'appel, dans la boucle.

**Motifs pratiques** [D, à partir de la documentation et des harnais].

1. Entrées opaques à chaque itération : `black_box(f(black_box(&input)))` **dans** la boucle. Une entrée enveloppée hors de la boucle redevient une constante pour l'optimiseur à l'intérieur, et le calcul peut être hissé.
2. Résultat consommé : passer la sortie à `black_box` (Criterion le fait dans `iter`, divan aussi pour la valeur renvoyée) ou l'accumuler dans une variable elle-même passée à `black_box` à la fin.
3. Latence ou débit, explicitement. Latence : chaîne de dépendances, la sortie d'une itération est l'entrée de la suivante (`x = f(black_box(x))`), le temps par itération est la latence de l'opération. Débit : itérations indépendantes, le CPU les recouvre ; le temps par itération est l'inverse du débit. Les deux chiffres peuvent différer d'un facteur dix pour une opération de quelques cycles. Le microbenchmark des samplers mesure un débit (section 0.1).
4. Multithread : rapporter séparément le temps par opération **et par thread** et le débit agrégé ; balayer les nombres de threads (1, 2, 4, 6, 12 sur un 5600G à 6 cœurs et 12 threads) ; sortir le lancement des threads de la zone chronométrée (barrière de départ, `iter_custom`).
5. Surcoût de boucle : avec la pente de Criterion, le surcoût par échantillon tombe dans l'ordonnée à l'origine, mais le surcoût **par itération** (incrément, comparaison, chargement de l'entrée opaque) reste dans la pente. Pour une opération d'un ou deux cycles, mesurer aussi une boucle vide de même forme et ne publier la soustraction qu'avec ses deux termes. Divan soustrait un surcoût mesuré, avec saturation à zéro [V].
6. Groupement : pour une opération de l'ordre du cycle, dérouler k copies indépendantes (ou k maillons de chaîne) dans le corps de boucle, et diviser par k ; c'est ce que nanobench appelle `batch()` [V, référence nanobench] et ce que Hoefler et Belli décrivent comme mesurer k exécutions puis diviser, au prix de la perte des statistiques individuelles [V].
7. Plancher de plausibilité : un temps par opération dépendante inférieur à un cycle (environ 0,23 ns à 4,4 GHz) est un signal d'alarme, pas un résultat ; l'enregistrement doit le refuser (statut « refused », section 8.2).

**Vérification par l'assembleur** [D]. `cargo-show-asm` (`cargo asm`, 0.2.65 du 11 novembre 2026, MIT OU Apache-2.0 [V]) affiche l'assembleur d'une fonction donnée. Rendre la fonction mesurée `#[inline(never)]`, l'afficher, vérifier que la boucle existe, que l'instruction caractéristique (ici le chargement atomique et la comparaison) est **dans** la boucle, et que le nombre d'itérations n'a pas été replié. Garder une empreinte (hachage) de cet assembleur dans l'enregistrement de la définition : si elle change, la mesure n'est plus comparable à l'historique sans nouvelle vérification. Le comptage d'instructions par itération sous Gungraun est la preuve automatisable (instructions par itération dans une fourchette attendue), mais seulement pour les crates portables.

**Pertinence pour VIper.** Directe : c'est la cause probable de l'incident et le contrôle qui manquait.

**Réutilisable directement.** `std::hint::black_box` ; `cargo-show-asm` (outil de développement, pas une dépendance du code livré).

**À adapter.** Une liste de contrôle par benchmark (entrées, sortie, latence ou débit, threads, assembleur vérifié) dans la définition.

**Coût (estimation).** Réécriture du benchmark des samplers en latence et débit, par thread et agrégé, avec vérification de l'assembleur : 0,5 à 1 jour-agent.

**Limites.** `black_box` reste « best effort » ; une vérification d'assembleur vaut pour une chaîne de compilation et une cible données (`x86_64-pc-windows-msvc` en CI et sur le PC, `aarch64-apple-darwin` sur le Mac : deux assembleurs différents).

**Validation.** Mac : la méthode (sur aarch64) ; CI Windows : l'assembleur x86-64 de la cible réelle peut être produit et archivé ; PC : la mesure.

---

## 4. Littérature : mesurer avec rigueur

### 4.1 Kalibera et Jones, « Rigorous Benchmarking in Reasonable Time » (ISMM 2013) et le rapport technique sur les intervalles d'effet

**Problème résolu.** Combien de répétitions faire, à quels niveaux, et comment résumer une accélération avec son incertitude, sans y passer des jours.

**Fonctionnement** [V, article et rapport].

- Constat : sur 122 articles de PLDI, ASPLOS, ISMM, TOPLAS et TACO (2011), 90 évaluent un temps d'exécution et 71 de ces 90 ne donnent aucune mesure de variation.
- Une expérience est une hiérarchie de **niveaux** de répétition : compilation (construction du binaire), exécution (lancement du processus ou de la VM), itération. Il faut répéter **au moins au plus haut niveau qui porte de l'aléa**, sinon le résultat est biaisé ; répéter plus bas est seulement moins cher.
- État indépendant : un benchmark n'est mesurable par itérations que si ses itérations deviennent indépendantes et identiquement distribuées. Le contrôle proposé est manuel, une fois par benchmark et plateforme : graphique de la série, graphique de retard (lag plot, retards 1 à 4) et fonction d'autocorrélation, comparés à la même série mélangée. Plus de la moitié des benchmarks DaCapo atteignent cet état ; les heuristiques automatiques (harnais DaCapo, critère de Georges et al.) se trompent souvent, trop tôt ou trop tard. Si l'état indépendant n'est pas atteint en un temps raisonnable : prendre **la même itération** dans chaque exécution.
- Dimensionnement : une expérience initiale (20, si possible 30 répétitions au plus haut niveau) donne des estimateurs non biaisés de la variance de chaque niveau, T²ᵢ, et le coût cᵢ d'une répétition à ce niveau. Le nombre optimal de répétitions au niveau i est rᵢ = ⌈√(cᵢ₊₁ T²ᵢ / (cᵢ T²ᵢ₊₁))⌉ (équation 3). L'intervalle porte sur les moyennes du plus haut niveau, avec la loi de Student à rₙ − 1 degrés de liberté.
- Intervalle du **rapport** de deux systèmes par le théorème de Fieller (équation 5) ; demi-largeur relative approchée e ≈ (Ȳ′/Ȳ) √(e² + e′²) : si chaque système est connu à ε près, le rapport l'est à environ ε√2.
- Le rapport technique ajoute un modèle à effets aléatoires sur un nombre quelconque de niveaux et une méthode non paramétrique : **bootstrap hiérarchique** (rééchantillonnage à chaque niveau).
- Recommandations encadrées : analyser avec rigueur et quantifier toute variation ; donner un intervalle de confiance de l'effet (« A est plus rapide que B de 5,5 % ± 2,5 % à 95 % ») plutôt qu'un test de signification ; dimensionner une fois par benchmark, VM et plateforme.

**Pertinence pour VIper.** C'est le cadre exact de nos deux campagnes. En jeu, les niveaux sont : build (binaire et cache de pipelines), lancement du jeu, intervalle de mesure (relevé de 5 s ou image). En microbenchmark : build, processus, échantillon Criterion [D]. Les scripts actuels répètent au niveau du lancement (bien) mais calculent la médiane sur les relevés de tous les lancements (mal) [D].

**Réutilisable directement.** Les formules (aucun code, pas de licence en jeu).

**À adapter.** Implémenter le calcul des variances par niveau et de rᵢ dans l'orchestrateur ; le bootstrap hiérarchique dans le module statistique.

**Coût (estimation).** 1 jour-agent (estimateurs de variance par niveau, rᵢ, Fieller, bootstrap hiérarchique, tests sur données synthétiques).

**Limites.** Le modèle suppose des variances stables entre l'expérience initiale et l'expérience réelle ; un changement de pilote ou de Windows exige un redimensionnement [V, l'article le dit].

**Validation.** Mac : tests unitaires sur données simulées à variances connues. PC : une expérience de dimensionnement par scène de jeu et par microbenchmark.

### 4.2 Mytkowicz, Diwan, Hauswirth et Sweeney, « Producing Wrong Data Without Doing Anything Obviously Wrong! » (ASPLOS 2009)

**Problème résolu.** Mettre en évidence le **biais de mesure** : un détail anodin de l'installation expérimentale change la conclusion.

**Fonctionnement** [V, résumé et introduction]. Deux facteurs étudiés : la taille de l'environnement UNIX (qui décale l'alignement de la pile) et l'ordre d'édition des liens (qui déplace code et données) ; sur Pentium 4, Core 2 et un simulateur, avec gcc et le compilateur d'Intel, et la plupart des programmes C de SPEC CPU2006, l'accélération de `-O3` sur `-O2` change de conclusion selon ces facteurs. Sur 133 articles récents (ASPLOS, PACT, PLDI, CGO), aucun ne traite correctement ce biais. Deux remèdes : la **randomisation de l'installation** (mesurer sur de nombreuses installations tirées au hasard) et l'**analyse causale** (pour détecter un biais). Ordres de grandeur rapportés ailleurs [V2] : un ordre de liaison favorable fait paraître `-O3` environ 8 % plus rapide, un défavorable environ 7 % plus lent (billet du cours CS6120 de Cornell) ; jusqu'à 300 % d'écart par la taille de l'environnement, cité par l'article Stabilizer.

**Pertinence pour VIper.** Un build A et un build B diffèrent par plus que le changement étudié : disposition du code, alignement des boucles chaudes, chemin du paquet et variables d'environnement (`LARP_*` justement). Un gain ou une perte de quelques pour cent sur un microbenchmark peut venir de là [D].

**Réutilisable directement.** La méthode : randomiser ce qui n'est pas étudié (ordre, taille de l'environnement, emplacement du paquet).

**À adapter.** Pour les comparaisons de commits en microbenchmark, ajouter au plan une variable de nuisance tirée au hasard par exécution (par exemple une variable d'environnement de longueur aléatoire), enregistrée dans le résultat [D].

**Coût (estimation).** 0,25 jour-agent dans l'orchestrateur.

**Limites.** Ne randomise pas la disposition interne du binaire ; seule la reconstruction avec un ordre de liaison différent le ferait, ce qui coûte un build par variante [D].

**Validation.** PC : une expérience A/A où seule la taille de l'environnement varie dit si ce biais existe sur cette machine pour nos benchmarks.

### 4.3 Curtsinger et Berger, « Stabilizer » (ASPLOS 2013)

**Problème résolu.** Contrôler l'effet de la disposition mémoire au lieu de le subir.

**Fonctionnement** [V, article]. Compilateur et environnement d'exécution qui re-randomisent périodiquement, pendant l'exécution, la position des fonctions, des cadres de pile et des objets du tas ; par le théorème central limite, le temps d'exécution devient approximativement normal, ce qui permet des tests paramétriques (t, ANOVA). Surcoût médian inférieur à 7 %. Résultat : sur SPEC CPU2006, `-O2` a un effet significatif par rapport à `-O1`, mais l'effet de `-O3` sur `-O2` est indiscernable du bruit. L'article rapporte aussi que changer l'ordre des fichiers objet peut dégrader la performance jusqu'à 57 %. Le dépôt indique qu'il n'est plus maintenu et exige LLVM 3.1 (licence Apache-2.0) [V].

**Pertinence pour VIper.** L'outil est inutilisable (LLVM 3.1) ; l'idée reste : une petite différence entre deux builds n'est un résultat que si elle survit à une variation de la disposition. Criterion 0.8 en reprend une forme faible (décalage de pile déterministe par échantillon) [V].

**Réutilisable directement.** Rien en code.

**À adapter.** Faute d'outil, traiter le build comme un niveau de répétition (Kalibera) pour les décisions fines : deux builds de chaque côté, avec un ordre de liaison ou une graine de disposition différente, quand l'effet cherché est inférieur à 2 à 3 % [D]. La faisabilité d'une graine de disposition avec la chaîne Rust et le lieur MSVC n'est pas vérifiée [NV].

**Coût (estimation).** 1 jour-agent pour automatiser des builds multiples par variante (hors temps de build).

**Limites.** Coût de build (le build release de VIper prend des minutes en CI, [D] d'après les durées de CI citées dans [06-laboratoire.md](../06-laboratoire.md)).

**Validation.** PC : comparer la dispersion entre builds identiques mais reconstruits et la dispersion entre exécutions d'un même build.

### 4.4 Georges, Buytaert et Eeckhout, « Statistically Rigorous Java Performance Evaluation » (OOPSLA 2007)

**Problème résolu.** Remplacer les résumés courants (meilleur, pire, moyenne d'une passe) par des intervalles de confiance.

**Fonctionnement** [V2, résumé d'A. Colyer]. Démarrage : plusieurs invocations de la VM, une itération chacune, la première écartée ; intervalle avec z au-delà de 30 mesures, Student sinon. État stable : p invocations, chacune jusqu'à q itérations ; l'état stable est atteint quand le coefficient de variation des k dernières itérations passe sous un seuil (« say 0.01 or 0.02 ») ; moyenne par invocation, puis intervalle sur les p moyennes. Deux systèmes : intervalle de la différence des moyennes ; plusieurs : ANOVA puis Tukey HSD. Les méthodes courantes induisent en erreur jusqu'à 16 % des comparaisons et donnent une conclusion fausse jusqu'à 3 % des cas.

**Pertinence pour VIper.** Le schéma « intervalle sur les moyennes par lancement » est exactement ce qu'il faut pour la campagne en jeu. Le critère de coefficient de variation pour l'état stable est, selon Kalibera et Jones, peu fiable [V, section 4.1] : à utiliser comme avertissement, pas comme règle [D].

**Réutilisable directement.** La structure de l'analyse.

**À adapter.** Remplacer la moyenne par lancement par un résumé adapté au temps d'image (section 5) ; remplacer la règle d'état stable par une coupure fixe dimensionnée une fois.

**Coût.** Inclus dans le module statistique.

**Limites.** Article lu en résumé secondaire seulement ; les détails de la section 6 (ventilation par méthode) n'ont pas été lus [NV].

**Validation.** Sans objet propre.

### 4.5 Hoefler et Belli, « Scientific Benchmarking of Parallel Computing Systems » (SC15)

**Problème résolu.** Donner des règles minimales pour des résultats interprétables.

**Fonctionnement** [V, article]. Douze règles ; celles qui comptent ici :

- règle 1 : une accélération s'accompagne de la performance absolue de la base ; plus généralement, ne jamais donner un rapport sans les valeurs absolues ;
- règle 3 : moyenne arithmétique pour des coûts (temps), harmonique pour des taux (images par seconde) ; règle 4 : ne pas moyenner des rapports, sinon moyenne géométrique faute de mieux ;
- règle 5 : dire si la mesure est déterministe ; sinon donner des intervalles de confiance ;
- règle 6 : ne pas supposer la normalité sans contrôle (Shapiro-Wilk, diagramme Q-Q) ; 30 à 40 échantillons ne suffisent pas toujours ;
- intervalles **non paramétriques de la médiane** par les rangs (Le Boudec) : de la mesure de rang ⌊(n − z√n)/2⌋ à celle de rang ⌈1 + (n + z√n)/2⌉, z = 1,96 à 95 % ; au moins 5 mesures (« n > 5 ») pour un tel intervalle ;
- valeurs aberrantes : ne pas les retirer, préférer des mesures robustes ; si on les retire, Tukey, et dire combien ;
- règle 7 : comparer avec rigueur (intervalles disjoints, ANOVA, Kruskal-Wallis pour les médianes) ; l'article donne aussi un effet standardisé ;
- règle 8 : se demander si la moyenne ou la médiane sont les bonnes mesures ; certains problèmes exigent des percentiles (régression quantile) ;
- règle 9 : documenter tous les facteurs et leurs niveaux, et l'installation complète ;
- mesure : le surcoût de la minuterie doit rester sous 5 % de l'intervalle mesuré, sa résolution dix fois plus fine ; la première itération (chauffe) est exclue ;
- nombre de mesures, cas normal : n = (s t(n−1, α/2) / (e x̄))² ; cas inconnu : recalculer l'intervalle tous les k échantillons jusqu'à la précision voulue.

**Pertinence pour VIper.** Les FPS sont un taux : la moyenne correcte d'un passage est l'inverse de la moyenne des temps d'image (soit images / durée), pas la moyenne des FPS instantanés [D, règle 3]. La règle 5 justifie le traitement à part des statistiques ISA et DXIL (section 0.3). La règle 8 justifie de suivre p95 et p99 du temps d'image en plus de la moyenne.

**Réutilisable directement.** Les règles et les formules (intervalle de la médiane par les rangs en particulier).

**À adapter.** Les formules de nombre de mesures supposent des mesures indépendantes : à appliquer aux résumés par lancement, pas aux images [D].

**Coût.** Inclus dans le module statistique.

**Limites.** Contexte HPC ; les règles 11 et 12 (bornes supérieures, graphiques) sont secondaires ici.

**Validation.** Sans objet propre.

### 4.6 Laaber, Scheuner et Leitner, « Software Microbenchmarking in the Cloud. How Bad is it Really? » (EMSE 2019), et travaux voisins

**Problème résolu.** Savoir si des microbenchmarks peuvent tourner sur des machines virtuelles partagées, et quelle régression on peut y détecter.

**Fonctionnement** [V, article]. Plus de 4,5 millions de points, benchmarks Java et Go, AWS, GCE, Azure (trois types d'instance chacun) et une offre nue d'IBM. Coefficient de variation de 0,03 % à plus de 100 % selon le benchmark et l'instance. Tests A/A puis ralentissements simulés (0,1 % à 1000 %), test de Wilcoxon (somme des rangs, avec effet au moins moyen et correction de Bonferroni) contre intervalles de confiance bootstrappés disjoints ; plus petit ralentissement détectable (MDS) : détecté dans 95 % des cas avec au plus 5 % de faux positifs. Résultats : en plaçant test et contrôle sur **des instances différentes**, même 20 instances ne détectent un ralentissement dans la plupart des cas que s'il atteint 5 à 10 % ; en les exécutant **sur les mêmes instances, en ordre aléatoire** (essais entrelacés), 5 instances suffisent pour trouver des ralentissements comparables ; un petit nombre de benchmarks détecte moins de 5 %. Wilcoxon détecte de plus petits ralentissements que les intervalles bootstrappés, mais donne plus de faux positifs en A/A.

Travaux voisins : Laaber et al. (ESEC/FSE 2020) arrêtent un benchmark dès que ses résultats sont stables (critères à fenêtre glissante : coefficient de variation, largeur relative de l'intervalle de confiance, divergence de Kullback-Leibler), avec 48,4 à 86,0 % de temps économisé sur des suites JMH [V2] ; Traini et al. (EMSE 2023) montrent qu'une part considérable des microbenchmarks Java n'atteint jamais d'état stable et que les développeurs estiment mal la fin de l'échauffement, même la reconfiguration dynamique restant sous-optimale [V, résumé].

**Pertinence pour VIper.** Pour la CI : le temps mesuré sur runner partagé ne détectera que des écarts grossiers, et seulement si base et tête tournent dans le même job, entrelacées [D]. Pour le PC : la règle « même machine, ordre aléatoire » s'applique telle quelle. Le test A/A comme étalonnage du taux de faux positifs est à reprendre partout [D].

**Réutilisable directement.** La méthode A/A et la notion de MDS ; le résultat « Wilcoxon plus sensible, plus de faux positifs ».

**À adapter.** Étalonner le MDS de chaque benchmark sur le PC du propriétaire et l'inscrire dans sa définition.

**Coût (estimation).** 0,5 jour-agent pour l'outil d'A/A et de MDS par injection de ralentissement simulé (réutilise le module statistique).

**Limites.** Benchmarks Java et Go, nuages de 2017-2018 [V].

**Validation.** PC : campagne A/A de chaque benchmark avant tout usage pour décider.

### 4.7 Abedi et Brecht, « Conducting Repeatable Experiments in Highly Variable Cloud Computing Environments » (ICPE 2017)

**Problème résolu.** Comparer des alternatives quand l'environnement change dans le temps.

**Fonctionnement** [V, article]. Quatre plans : essai unique ; essais consécutifs (AAA BBB CCC) ; essais entrelacés (ABC ABC ABC) ; **essais entrelacés randomisés (RMIT)**, où l'ordre est retiré au hasard à chaque tour (plan en blocs randomisés, un bloc par tour). Sur des traces EC2 d'un mois, les essais consécutifs déclarent une différence statistiquement significative à 95 % entre **deux systèmes identiques** jusqu'à 37,8 % d'écart, avec au moins 4 % de comparaisons fautives sauf pour deux traces disque. Les essais entrelacés éliminent l'essentiel du problème mais échouent quand une variation périodique de l'environnement coïncide avec la durée d'un essai (un essai sur deux défavorisé) ; la randomisation de l'ordre règle ce cas. Il est impossible de savoir, avant ou après, si l'environnement a eu un effet périodique : « it is critical that randomized multiple interleaved trials be used ».

**Pertinence pour VIper.** `Run-Bench.ps1` fait des essais entrelacés non randomisés (A puis B à chaque tour). Une tâche planifiée de Windows, un cycle thermique ou un processus d'arrière-plan périodique de la durée d'une passe suffit à biaiser toujours le même côté [D].

**Réutilisable directement.** Le plan RMIT, sans code.

**À adapter.** Tirer l'ordre de chaque tour avec une graine enregistrée ; garder l'appariement par tour pour l'analyse (section 5.5).

**Coût (estimation).** 0,25 jour-agent dans `Run-Bench.ps1` ou l'orchestrateur.

**Limites.** Article court (6 pages), traces de 2010 ; le plan ne réduit pas la variance, il évite le biais [V].

**Validation.** Mac : test du générateur de plans (équilibre, reproductibilité par graine) ; PC : aucune différence en A/A.

### 4.8 Autres méthodes utiles

- **Duet benchmarking** (Bulej, Horký, Tůma, Farquet, Prokopec, ICPE 2020) [V, résumé arXiv] : exécuter les deux versions **en parallèle** sur la même machine partagée et évaluer leur performance relative ensemble ; précision améliorée de 2,3 à 12,5 fois (5,03 en moyenne) sur ScalaBench et DaCapo, de 23,8 à 82,4 fois (37,4) sur SPEC CPU 2017. Pertinent pour la CI en temps réel [D] ; sur le PC, la contention mutuelle fausse les benchmarks multithreads [D].
- **Échauffement des VM** (Barrett, Bolz-Tereick, Killick, Mount, Tratt, OOPSLA 2017) [V, résumé] : détection automatique de l'état stable par analyse de points de rupture ; même de petits benchmarks déterministes n'atteignent souvent pas d'état stable ; au plus 43,5 % des couples (VM, benchmark) atteignent régulièrement un état stable de performance maximale. Leçon pour VIper : ne pas présumer qu'une scène de jeu « se stabilise » ; le vérifier par lancement (section 5.4).
- **Entrelacement aléatoire de Google Benchmark** (section 2) et **mesure appariée de tango** (section 1.3) : même idée que RMIT à l'échelle de la milliseconde.
- **Troncature d'échauffement MSER-5** (littérature de simulation) : choisir le point de troncature qui minimise la demi-largeur de l'intervalle des moyennes de lots de 5 ; donné comme le plus robuste de cinq heuristiques dans une comparaison [V2, résumé de recherche ; articles non lus]. Utile comme contrôle automatique, avec la réserve de Kalibera et Jones sur les heuristiques [D].
- **Moyennes par lots et taille d'échantillon effective** pour des séries autocorrélées (section 5.3) : méthode standard de l'analyse de sortie de simulation [D, pas de source lue pour ce document].
- Non lus pour ce document : les estimateurs de perfolizer et BenchmarkDotNet (A. Akinshin), qui traitent la multimodalité et les quantiles [NV].

### 4.9 Règles concrètes extraites

| Règle | Source | Application VIper |
|---|---|---|
| Répéter au plus haut niveau qui porte de l'aléa ; résumer à ce niveau | Kalibera-Jones [V] | lancement du jeu, processus du benchmark |
| Dimensionner les répétitions par niveau une fois (rᵢ) | Kalibera-Jones [V] | expérience initiale par scène et par benchmark |
| Vérifier l'indépendance (série, retard, ACF) avant de traiter des itérations comme réplicats | Kalibera-Jones [V] | images et relevés de 5 s : autocorrélés, donc niveau bas |
| Pas d'état stable : prendre la même itération dans chaque exécution | Kalibera-Jones [V] | fenêtre de temps fixe après le même repère du trajet |
| Ordre aléatoire dans chaque tour, même machine | Abedi-Brecht, Laaber [V] | RMIT dans `Run-Bench.ps1` et l'orchestrateur |
| Apparier quand c'est possible | tango, Duet, Laaber [V] | analyse par tour (différence ou rapport par tour) |
| Donner un intervalle de l'effet (rapport) plutôt qu'une valeur p | Kalibera-Jones, Hoefler-Belli [V] | rapport B/A avec IC à 95 % |
| Tests non paramétriques ; au moins 9 à 10 répétitions pour un test de rang | Hoefler-Belli, Google Benchmark [V] | Wilcoxon signé ou Mann-Whitney exacts |
| Ne pas retirer les aberrants, les compter | Criterion, Hoefler-Belli [V] | champ `outliers` dans le résultat |
| Moyenne arithmétique des temps, harmonique des taux | Hoefler-Belli [V] | FPS moyen = images / durée |
| Étalonner par A/A (faux positifs, MDS) | Laaber [V] | obligatoire avant d'utiliser un benchmark pour décider |
| Randomiser les facteurs de nuisance (environnement, disposition) | Mytkowicz, Stabilizer [V] | taille d'environnement aléatoire ; builds multiples pour les effets < 2-3 % |
| Mesure déterministe : pas de statistiques, une preuve de déterminisme | Hoefler-Belli [V] | ISA, DXIL, instructions comptées |

---

## 5. A/B en jeu : temps d'image sur le PC

### 5.1 Ce qu'on peut mesurer

- **PresentMon** (Intel, licence MIT [V]) : capture ETW des présentations d'images. Colonnes par image [V, README de l'application console] : `MsBetweenPresents`, `MsBetweenDisplayChange`, `MsCPUBusy`, `MsCPUWait`, `MsGPULatency`, `MsGPUBusy`, `MsGPUWait`, `DisplayedTime`, `MsUntilDisplayed`, `DisplayLatency`. Options pour un script : `--process_name`, `--output_file`, `--delay`, `--timed`, `--terminate_after_timed`, `--no_track_gpu`, `--exclude_dropped`. Droits : l'utilisateur doit appartenir au groupe « Performance Log Users » ou être administrateur [V, dépôt].
- **`play.log` de VIper** : une ligne toutes les 5 secondes (FPS, ms par image, ms de préparation, draws) et une ligne de temps entre présentations (médiane, p95, p99) ; `LARP_CARD_TIMES=1` pour le temps GPU par programme, qui coûte lui-même du temps d'image ([07-protocole-de-mesure.md](../07-protocole-de-mesure.md)).

Le temps d'image par image (PresentMon) donne la distribution complète ; les relevés de 5 s n'en donnent qu'un résumé [D]. `MsGPUBusy` par image dit si la carte limite, plus finement que F9 [D].

### 5.2 Distributions, percentiles et « 1 % low »

[V, blog de CapFrameX] Les FPS se déduisent des temps d'image (FPS = 1000 / temps en ms). Le 1er percentile des FPS correspond au 99e percentile des temps d'image. Il n'existe pas de définition unique du « 1 % low » : moyenne des 1 % d'images les plus lentes (« x% low average », toujours sous le 1er percentile), ou méthode intégrale par le temps (MSI Afterburner, CapFrameX depuis 1.5.3 : cumuler les temps d'image du plus long au plus court jusqu'à 1 % de la durée totale). Deux outils peuvent différer de 0,5 FPS sur la même métrique ; un 0,1 % low calculé sur deux ou trois images change à chaque passe ; il faut plus de 1000 images pour un P0,2 ou un P0,1.

Choix pour VIper [D] : métrique principale = **temps d'image moyen** (durée / nombre d'images, soit l'inverse du FPS moyen correctement pondéré) ; métriques secondaires = médiane, p95 et p99 du temps d'image (percentiles, définition sans ambiguïté), et « 1 % low » publié seulement sous la forme 1000 / p99 avec cette définition écrite. Pas de 0,1 % low sur une passe de 3 minutes à 30-60 FPS (5 400 à 10 800 images : 5 à 11 images au-delà du p99,9).

### 5.3 Autocorrélation et taille d'échantillon effective

[D, statistique standard, pas de source spécifique au jeu trouvée] Les temps d'image successifs sont corrélés (même scène, même charge, compilations et chargements en rafales). Pour une série stationnaire de n valeurs d'autocorrélations ρₖ, la variance de la moyenne vaut celle de n′ valeurs indépendantes avec n′ = n / (1 + 2 Σₖ ρₖ). Pour une corrélation de type AR(1) de coefficient ρ, n′ ≈ n (1 − ρ) / (1 + ρ) : avec ρ = 0,9, 10 800 images valent environ 570 observations indépendantes. Deux conséquences :

- un intervalle calculé sur les images comme si elles étaient indépendantes est beaucoup trop étroit ; la méthode des moyennes par lots (lots assez longs pour que leurs moyennes soient peu corrélées) ou un bootstrap par blocs corrige cela à l'intérieur d'un lancement ;
- surtout, la variabilité qui compte pour comparer A et B est celle **entre lancements** (état du cache, placement mémoire, horloges, trajet suivi à la main), que les images d'un seul lancement ignorent. L'unité expérimentale est le lancement ; les images servent à calculer le résumé du lancement (section 4.1).

L'enregistrement de chaque lancement garde l'ACF aux retards 1 à 10 et n′ estimé (troncature de la somme au premier ρₖ négatif, à défaut d'un estimateur plus fin), pour repérer une série anormale [D].

### 5.4 Transitoires : compilation de shaders, chargement, état stable

La première campagne a mesuré pendant que des dizaines de milliers de pipelines restaient en compilation ([README](../README.md)) [V, documentation de VIper]. Les transitoires connus [D] : retraduction et recompilation au premier lancement d'une nouvelle clé de cache, compilations de pipelines à la volée, chargement de la sauvegarde et streaming du monde, montée en température et en fréquence de la carte. Règles proposées [D] :

1. un lancement de chauffe par variante et par jeu de variables avant la campagne (déjà dans [07-protocole-de-mesure.md](../07-protocole-de-mesure.md)) ;
2. une **précondition mesurée** : nombre de pipelines créés pendant la fenêtre de mesure ; s'il n'est pas nul (ou sous un seuil déclaré), le lancement est marqué « refused » et refait ;
3. une fenêtre de mesure fixe, définie par un repère du trajet (et non par le seul temps écoulé depuis le lancement), la même dans chaque lancement (règle « même itération » de Kalibera et Jones) ;
4. une fois par scène, l'expérience initiale de Kalibera et Jones : série, retard et ACF des relevés de 1 s sur quelques lancements longs, pour fixer la coupure d'échauffement ;
5. un contrôle automatique par lancement : point de troncature MSER-5 ou point de rupture (E-Divisive, section 6.8) sur les moyennes par seconde ; s'il tombe après la coupure fixée, avertissement dans l'enregistrement.

### 5.5 Comparer deux réglages équitablement avec peu de passes

Plan proposé [D, à partir des sections 4.1, 4.6, 4.7] : R tours ; dans chaque tour, une passe A et une passe B dans un ordre tiré au hasard (graine enregistrée) ; même sauvegarde, même trajet, même fenêtre. Analyse par tour : dᵢ = ln(temps moyen Bᵢ / temps moyen Aᵢ). L'appariement par tour retire la dérive lente (température, mises à jour en arrière-plan) que RMIT seul ne retire pas, il l'empêche seulement de biaiser un côté.

Ce que permettent peu de tours [D, calculs exacts] :

| Plan | Plus petite valeur p bilatérale atteignable |
|---|---|
| Mann-Whitney exact, 3 contre 3 (plan actuel) | 2/20 = 0,100 |
| Mann-Whitney exact, 4 contre 4 | 2/70 ≈ 0,029 |
| Mann-Whitney exact, 5 contre 5 | 2/252 ≈ 0,0079 |
| Wilcoxon signé ou test du signe, 5 tours appariés | 2/32 ≈ 0,063 |
| Wilcoxon signé ou test du signe, 6 tours appariés | 2/64 ≈ 0,031 |
| Wilcoxon signé ou test du signe, 8 tours appariés | 2/256 ≈ 0,0078 |

Taille nécessaire pour détecter un effet relatif δ avec un coefficient de variation entre lancements CV (approximation normale, α = 0,05 bilatéral, puissance 0,8) [D] : n par côté ≈ 2 (1,96 + 0,84)² (CV/δ)² ≈ 15,7 (CV/δ)² ; en plan apparié avec une corrélation ρ entre les deux passes d'un tour, n tours ≈ 15,7 (1 − ρ) (CV/δ)².

| CV/δ | n par côté (non apparié) | n tours (apparié, ρ = 0,5) |
|---|---|---|
| 0,5 | 4 | 2 (en pratique au moins 6, voir le tableau précédent) |
| 1 | 16 | 8 |
| 2 | 63 | 32 |
| 3 | 141 | 71 |
| 5 | 392 | 196 |

Lecture : avec un bruit de 3 FPS autour de 60 FPS (CV de l'ordre de 5 %, chiffre « mesuré par d'autres » cité dans [07-protocole-de-mesure.md](../07-protocole-de-mesure.md), non mesuré ici), un effet de 1 % sur le FPS moyen demande des centaines de passes : il n'est **pas mesurable en jeu**. Un effet de 5 % l'est en 8 à 16 tours. Les petits effets se mesurent sur des grandeurs moins bruitées : temps GPU par programme (`LARP_CARD_TIMES`), « ms preparing », statistiques hors ligne (ISA, RGA), microbenchmarks [D].

Résumé et décision [D] : estimer le rapport exp(moyenne des dᵢ) avec un intervalle de Student sur les dᵢ (R < 10) ou un bootstrap BCa sur les tours (R ≥ 10) ; test de Wilcoxon signé exact comme contrôle ; verdict à quatre états par rapport à une marge pratique δ fixée d'avance (section 8.6). Pas de verdict « pas de différence » sur un intervalle qui contient à la fois 1 et 1 ± δ : c'est « non concluant ».

---

## 6. Systèmes de benchmarking continu

### 6.1 LLVM LNT

**Problème résolu.** Serveur d'historique des performances de LLVM (suites de test, temps de compilation et d'exécution).

**Fonctionnement** [V, documentation et `analysis.py`]. Modèle : **Machine** (le « seau logique » des résultats, physique ou configuration), **Order** (l'axe des abscisses : révision, version), **Run** (une soumission : une machine, un ordre, des tests), **Test**, **Sample** (valeur d'une métrique), **schéma de suite** qui fixe les métriques. Format de soumission JSON `format_version` 2 : `machine` (nom obligatoire, champs libres), `run` (`start_time`, `end_time`, au moins un champ d'ordre, par exemple `llvm_project_revision`), `tests` (nom et métriques, une métrique pouvant être une liste d'échantillons). Décision de changement (`get_value_status`) : ignorer moins de 1 % de variation relative et les petites variations absolues ; ignorer une différence inférieure à 2 × précision × 2,576 ; test U de Mann-Whitney si chaque côté a au moins 4 échantillons (α 0,05) ; sinon écart type (|Δ| > 2,576 σ) ; résumé par défaut d'un run = **minimum** des échantillons.

**Pertinence pour VIper.** Le modèle machine/ordre/run/test/sample est le bon squelette ; le minimum comme résumé est une mauvaise habitude pour des distributions à queue (il ignore la moitié de l'information) [D].

**Réutilisable directement.** Le modèle de données et le format JSON comme inspiration. Licence du dépôt non vérifiée (page sans le texte) [NV].

**À adapter.** Ajouter le niveau « exécution » et les conditions de mesure, absents du format.

**Coût.** Inclus dans le schéma (section 8).

**Limites.** Serveur Python à héberger ; aucun intérêt à le déployer pour un seul PC [D].

**Validation.** Sans objet.

### 6.2 asv (airspeed velocity)

**Problème résolu.** Historique de benchmarks Python par commit, publié en site statique.

**Fonctionnement** [V, documentation]. Résultats JSON par machine et par commit (`results/<machine>/`), fiche machine (`machine`, `os`, `arch`, `cpu`, `ram`), « designed from the ground up to handle missing data ». `asv run` accepte des plages de commits git (`--steps` pour en échantillonner), chaque benchmark tourne dans son propre processus. `asv compare` : rapport entre deux révisions, seuil `--factor` 1,1 par défaut, marque `~` pour un rapport non significatif. `asv find` : recherche dichotomique du commit qui porte la plus forte régression d'un benchmark sur une plage ; suppose des temps « more-or-less monotonic », sinon trouve un maximum local, d'où le conseil de réduire la plage. `asv publish` : site HTML statique avec un onglet « Regressions ». Détection de marches : modèle constant par morceaux plus bruit, coût L1 pondéré par l'inverse de l'intervalle de chaque point, pénalité γ par marche choisie par un critère de type Schwarz avec un facteur β réglé empiriquement, plancher de bruit, terme AR(1) ; l'auteur reconnaît que la dérivation est heuristique. Licence BSD-3-Clause.

**Pertinence pour VIper.** Trois idées directement utiles [D] : un fichier de résultats par machine et par commit, tolérant aux trous ; un site statique sans serveur (convient à un dépôt privé : le rapport est un artefact) ; la dichotomie `asv find` et sa limite (hypothèse de monotonie).

**Réutilisable directement.** Les idées ; le code est en Python, lié à l'écosystème Python (environnements virtuels) ; BSD-3-Clause, compatible si on en reprenait une partie [D].

**À adapter.** Remplacer la recherche « plus forte régression » par une bisection à comparaisons à trois états (section 6.6).

**Coût (estimation).** Rapport HTML statique minimal (une page par métrique, série temporelle, marques de rupture) : 1 à 2 jours-agent.

**Limites.** La détection de marches n'utilise que les résumés (moyenne et intervalle par point), pas les échantillons [V].

**Validation.** Mac : génération du rapport sur un historique synthétique.

### 6.3 rustc-perf

**Problème résolu.** Suivi de la performance du compilateur Rust à chaque fusion, avec tri hebdomadaire.

**Fonctionnement** [V, dépôt et documentation]. Collecteur exécuté pour chaque commit de bors sur une machine dédiée ; métriques : instructions par défaut, « because it has the least variation », cycles, temps réel, mémoire maximale ; `perf` Linux exige `perf_event_paranoid` à −1 en local. Profileurs : Cachegrind (3 à 10 fois plus lent, résultats « almost deterministic », simulation de cache et de branches coupée), Callgrind, DHAT, self-profile. Significativité : un changement relatif est significatif s'il est aberrant par rapport à l'historique des changements relatifs de ce test, clôture supérieure Q3 + k × IQR (la documentation écrit 1,5 dans le texte et 3 dans la formule ; la taille de l'historique n'est pas donnée) ; puis une **magnitude** (dépassement du seuil et pourcentage, par paliers) et une **pertinence** d'ensemble ; étiquettes amélioration, régression, mixte. Licence MIT (benchmarks sous leurs propres licences).

**Pertinence pour VIper.** Modèle à suivre pour la CI : une métrique de calcul peu bruitée (instructions) comme signal principal, un seuil de signification **appris sur l'historique du test lui-même** (le bruit varie par test), et un niveau de pertinence pour ne pas noyer le lecteur [D].

**Réutilisable directement.** La règle de clôture IQR sur les changements relatifs historiques (MIT).

**À adapter.** Il faut une machine dédiée pour le temps ; VIper n'a que le PC du propriétaire, utilisé par campagnes et non à chaque commit [D].

**Coût (estimation).** Seuil IQR appris par test : 0,5 jour-agent.

**Limites.** Incohérence de la documentation sur le facteur (1,5 ou 3) [V] ; à lire dans le code avant de reprendre la règle [NV].

**Validation.** CI : l'historique des comptes d'instructions de Gungraun suffit à calculer les seuils après une vingtaine de commits.

### 6.4 Bencher

**Problème résolu.** Service (et serveur auto-hébergeable) de suivi de benchmarks en CI, multi-harnais.

**Fonctionnement** [V, documentation]. Seuils par test : statique, pourcentage de la moyenne historique, z-score, test t (intervalle de prédiction), log-normal, IQR, delta IQR ; fenêtre, taille minimale et maximale d'historique ; limite basse et haute selon le sens d'une régression ; alerte quand une nouvelle métrique sort des limites ; `--error-on-alert` fait échouer le job ; suffixe `_bencher_ignore` pour exclure un benchmark. Licence Apache-2.0 ou MIT au choix, sauf les répertoires et fonctions « plus » sous licence Bencher Plus.

**Pertinence pour VIper.** Catalogue utile des règles de seuil sur historique ; l'outil lui-même suppose un serveur [D].

**Réutilisable directement.** Les définitions de seuils (Apache-2.0/MIT hors « plus »).

**À adapter.** Pour un dépôt privé, auto-héberger ou s'en passer.

**Coût.** Non retenu comme dépendance.

**Limites.** Une nouvelle métrique est comparée à l'historique point par point, sans niveau « exécution » ni appariement [D].

**Validation.** Sans objet.

### 6.5 Mozilla Perfherder

**Problème résolu.** Détection automatique de régressions dans les tests de performance de Firefox, suivie d'un tri humain (« sheriffing »).

**Fonctionnement** [V, code de Treeherder]. `detect_changes` : pour chaque point, fenêtre arrière (de 12 à 24 points, adaptative) et fenêtre avant (12 points) ; statistique t de Welch pondérée entre les moyennes des deux fenêtres ; point retenu si t > 7 et si c'est un maximum local parmi ses voisins ; puis seuil de changement relatif (`alert_threshold`, par défaut 2 % selon un wiki de Mozilla [V2]). Une variante récente fait voter cinq méthodes (Student, Welch, Mann-Whitney, Kolmogorov-Smirnov, Cramér-von Mises) sur les mêmes fenêtres, avec accord minimal de trois méthodes.

**Pertinence pour VIper.** Le principe « fenêtre arrière / fenêtre avant et confirmation par les points suivants » ne s'applique qu'avec un point par commit et beaucoup de commits mesurés ; VIper mesure par campagnes [D]. Le vote de plusieurs tests est intéressant pour réduire les faux positifs [D].

**Réutilisable directement.** L'algorithme (licence de Treeherder non vérifiée, [NV]).

**À adapter.** Fenêtres plus courtes, faute de volume.

**Coût.** Non retenu en premier ; 1 jour-agent si l'historique le justifie un jour.

**Limites.** Il faut 12 points après le changement pour le confirmer [V].

**Validation.** Sans objet.

### 6.6 Chromium Pinpoint

**Problème résolu.** Bisection de régressions de performance quand chaque mesure coûte cher et est bruitée.

**Fonctionnement** [V, code Go de Pinpoint dans le dépôt Skia ; V2 pour la documentation générée]. Comparaison de deux échantillons : valeur p = min(p de Kolmogorov-Smirnov, p de Mann-Whitney) (« MWU is bad at detecting changes in variance, and K-S is bad with discrete distributions. So use both. ») ; verdict **Different** si p ≤ seuil bas (0,01 selon la doc du paquet), **Same** si p > seuil haut, **Unknown** entre les deux ; le seuil haut est lu dans des tables selon la taille d'échantillon et la magnitude normalisée (magnitude attendue / IQR). Un écart inférieur à 10 % de la magnitude attendue est déclaré **Same** d'emblée (« developers are usually not interested in fixing small regressions »). Bisection : au moins 10 exécutions par commit ; sur Unknown, ajout d'exécutions aux deux bouts selon la suite 10, 20, 40, 80, 160 ; à 160, les échantillons sont réputés semblables ; sur Different, passage au commit médian ; quand le milieu est un bout, ce commit est le coupable ; avant de bisecter, une comparaison des deux bouts confirme la régression ; après, le coupable est vérifié contre son parent.

**Pertinence pour VIper.** C'est le schéma à reprendre pour toute bisection sur une mesure bruitée : comparaison à trois états, augmentation adaptative des échantillons, confirmation aux deux bouts et vérification du coupable [D].

**Réutilisable directement.** L'algorithme et les règles. Code Go du dépôt Skia (licence BSD du projet Chromium/Skia, [NV] pour le fichier) ; les tables de seuils hauts ne sont pas visibles dans les pages lues [NV].

**À adapter.** Remplacer les tables par un seuil haut fixe (par exemple 0,5) ou par une règle sur l'intervalle de l'effet (section 8.7) ; plafonner bas (10, 20, 40) sur le PC.

**Coût (estimation).** 2 à 3 jours-agent pour une bisection générique (build par commit, plan RMIT, comparaison à trois états, journal).

**Limites.** Suppose une seule marche dans la plage (comme `asv find`) [D]. Le coût d'une passe en jeu (minutes) rend 10 exécutions par commit déjà cher [D].

**Validation.** Mac : simulation sur des séries synthétiques à marche connue ; PC : une bisection réelle sur une régression volontaire.

### 6.7 conbench

**Problème résolu.** Suivi de benchmarks multi-langages (Apache Arrow) avec score de déviation par rapport à l'historique.

**Fonctionnement** [V, documentation]. « Lookback z-score » : résultats comparables (même dépôt, matériel, permutation de cas, contexte), historique pris dans l'ascendance git du commit de référence, au plus 100 commits par défaut ; les répétitions d'un résultat sont réduites à une « meilleure » valeur (minimum pour des secondes) ; z = écart entre la moyenne de la distribution et la meilleure valeur du candidat, divisé par l'écart type des résidus à une moyenne glissante ; un curateur peut marquer un changement de distribution pour ne pas mélanger l'avant et l'après. Licence MIT ; le dépôt reste actif.

**Pertinence pour VIper.** Deux idées [D] : historique pris **dans l'ascendance git** (pas par date) ; annotation humaine d'un changement de distribution attendu (nouveau pilote, nouveau Windows) qui remet l'historique à zéro.

**Réutilisable directement.** Les idées.

**À adapter.** Ne pas réduire les répétitions au minimum (section 6.1).

**Coût.** Inclus dans la détection de régression.

**Limites.** Seuil de z non documenté dans la page [V].

**Validation.** Sans objet.

### 6.8 E-Divisive (MongoDB) et Hunter, devenu Apache Otava

**Problème résolu.** Trouver automatiquement les points de rupture d'une série de résultats bruités, sans seuil manuel par test.

**Fonctionnement** [V]. Daly, Brown, Ingo, O'Leary et Bradford (ICPE 2020) : système de MongoDB fondé sur E-Divisive means (Matteson et James) ; liste de points de rupture revue par une personne puis triée ; forte baisse des faux positifs par rapport aux seuils et à l'inspection manuelle. Bibliothèque `signal-processing-algorithms` (Apache-2.0) : partition récursive au maximum d'une statistique d'énergie, arrêt par **test de permutation** (`pvalue`, `permutations`, exemple 0,01 et 100). Hunter (Fleming et al., ICPE 2023) : remplace le test de permutation par un **test t de Student** (résultats déterministes ; la version par permutation variait d'une exécution à l'autre), fenêtres fixes chevauchantes, points « faibles » à seuil large puis fusion au seuil strict, filtre des changements de moins de 5 % ; passer de 14 à environ 30 points d'historique a réduit les faux positifs ; une équipe a vu environ 10 % d'oscillation de la latence médiane sur un laboratoire privé instable, que l'algorithme ne pouvait pas compenser. Hunter est devenu **Apache Otava** (incubateur de l'ASF, nom changé le 12 février 2025).

**Pertinence pour VIper.** C'est l'outil adapté à un historique de campagnes irrégulières : il ne suppose ni un point par commit ni une fenêtre avant fixe [D]. La leçon de Hunter vaut aussi : un environnement instable ne se corrige pas par la statistique.

**Réutilisable directement.** L'algorithme (Apache-2.0 : réutilisable dans un projet GPL-3.0-or-later selon la position connue de la FSF sur la compatibilité Apache-2.0/GPLv3, [NV] aujourd'hui, page inaccessible).

**À adapter.** Réimplémenter en Rust dans `viper-lab` la variante de Hunter (t de Student, déterministe) plutôt que d'ajouter une dépendance Python [D].

**Coût (estimation).** 1,5 à 2,5 jours-agent (E-Divisive avec t, points faibles, tests sur séries synthétiques).

**Limites.** Besoin d'une vingtaine à une trentaine de points par métrique avant d'être utile [V2/D d'après Hunter] ; un point de rupture n'est qu'une hypothèse à confirmer par un A/B dédié [V, MongoDB les fait trier par une personne].

**Validation.** Mac : séries synthétiques avec ruptures injectées (taux de détection, faux positifs) ; PC : historique réel après quelques mois.

### 6.9 Synthèse : modèles de données, détection, bisection

| Système | Unité stockée | Détection | Bisection | Leçon pour VIper |
|---|---|---|---|---|
| LNT | run (machine, ordre) avec échantillons par test | seuils + Mann-Whitney (≥ 4 échantillons), résumé minimum | non | squelette machine/ordre/run/test/échantillon |
| asv | JSON par machine et commit | marches L1 pénalisées | `asv find` dichotomique, monotonie supposée | site statique, tolérance aux trous |
| rustc-perf | résultat par commit (instructions d'abord) | clôture IQR sur l'historique des changements relatifs du test | manuelle | métrique peu bruitée + seuil appris par test |
| Bencher | métrique par branche, banc, mesure | seuils (z, t, IQR, %) sur historique | non | catalogue de seuils |
| Perfherder | série par signature | t pondéré, fenêtres 12-24/12, t > 7, ≥ 2 % ; vote de 5 tests | via Pinpoint/manuel | confirmation par points suivants |
| Pinpoint | échantillons par commit | min(KS, MWU), trois états | médiane, échantillons 10→160, coupable vérifié | protocole de bisection bruitée |
| conbench | résultat avec contexte et machine | z sur résidus, 100 commits d'ascendance | non | historique par ascendance git, remise à zéro annotée |
| E-Divisive / Hunter / Otava | série temporelle | points de rupture, permutation ou t | non | détection sans seuil manuel |

Toutes les cellules sont [V] sauf la colonne « Leçon » [D].

---

## 7. Ce qui est mesurable sur les runners partagés de GitHub

Faits [V] : les runners hébergés standard sont des machines virtuelles ; pour un **dépôt privé**, `ubuntu-latest` et `windows-latest` ont 2 vCPU et 8 Go (4 vCPU et 16 Go pour un dépôt public) ; la documentation ne dit rien de la constance des performances. `perf_event_open` échoue (EPERM) sur les runners hébergés, même privilégié et avec `perf_event_paranoid` abaissé ; l'issue a été close sans correctif (les images reposent sur des images Azure). Pas de GPU, seulement WARP ([06-laboratoire.md](../06-laboratoire.md)).

| Mesure | Stable sur runner partagé ? | Justification |
|---|---|---|
| Instructions comptées sous Valgrind (Gungraun, Cachegrind) | oui, à chaîne de compilation, Valgrind et image fixées | rustc-perf : « almost deterministic » [V] ; Gungraun l'annonce pour la CI virtualisée [V] ; aléas du programme à éliminer [D] |
| Accès cache simulés, cycles estimés | déterministes mais modèle simplifié | Callgrind : métrique relative [V] |
| Statistiques de compilation : taille et instructions DXIL, statistiques de traduction de `viper-lab` | oui si la traduction est déterministe | [D] ; à prouver par double passage |
| Statistiques ISA hôtes (RGA) | déterministes ; possibles en principe sur `windows-latest` puisque RGA embarque son propre `amdxc64.dll` ([07-protocole-de-mesure.md](../07-protocole-de-mesure.md)), mais jamais essayé sur un runner sans carte AMD | [NV] |
| Allocations comptées (code monothread) | oui | [D] |
| Temps réel et temps CPU | non pour décider ; au mieux des écarts grossiers, base et tête dans le même job, entrelacées | Criterion FAQ, CodSpeed, Laaber [V] ; seuil de 10 % [D] |
| Compteurs matériels (`perf stat`) | indisponibles | issue runner-images #4974 [V] |
| Multithread et contention | non représentatifs (2 vCPU en dépôt privé) | [V] pour les vCPU, [D] pour la conséquence |
| Tout ce qui touche au GPU | non | [V] |

Pour les benchmarks de `larp-gpu` (Windows seulement) : sur `windows-latest`, exécution en mode test seulement (ils tournent, rien n'est mesuré). Un comptage d'instructions sous Windows serait possible en principe avec l'exemple `inscount` de DynamoRIO (licence BSD) ou avec Intel SDE (licence Intel, essai sur processeur AMD non documenté par Intel) ; aucun des deux n'a été essayé ni vérifié sur un runner [NV].

---

## 8. Proposition pour VIper

### 8.1 Définition d'un benchmark (champs minimaux)

Un fichier de définitions versionné dans le dépôt (TOML ou JSON). Les noms de champs sont ceux du code ; les lecteurs ignorent les champs inconnus (principe de Google Benchmark).

| Champ | Contenu | Obligatoire |
|---|---|---|
| `id` | identifiant stable (`cpu.descriptor.sampler_stands.latency`) | oui |
| `version` | entier, incrémenté à chaque changement de ce qui est mesuré ; l'historique ne compare que des versions égales | oui |
| `kind` | `cpu-time`, `cpu-instructions`, `alloc-count`, `compile-stat`, `isa-stat`, `gpu-program-time`, `frame-time` | oui |
| `deterministic` | vrai pour les comptes et statistiques ; décide entre comparaison exacte et statistique | oui |
| `target` | crate, binaire ou scène ; pour le jeu : sauvegarde, trajet, repère de début et de fin de fenêtre | oui |
| `harness` | `criterion`, `tango`, `gungraun`, `viper-lab`, `presentmon`, `play-log` | oui |
| `metric`, `unit`, `better` | nom de la métrique, unité, sens (`lower` ou `higher`) | oui |
| `shape` | `latency`, `throughput-per-thread`, `throughput-aggregate`, `run-mean`, avec `threads` | oui pour `cpu-time` |
| `ops_per_iteration` | nombre d'opérations par itération (groupement) | oui pour `cpu-time` |
| `plausible_min` | plancher sous lequel un résultat est refusé (par exemple un cycle par opération dépendante) | oui pour `cpu-time` |
| `expected_instructions` | fourchette d'instructions par itération (preuve que le travail a lieu) | si mesurable |
| `asm_hash` | empreinte de l'assembleur vérifié de la fonction mesurée, avec cible et chaîne | oui pour `cpu-time` |
| `levels` | niveaux de répétition et leur nombre : `builds`, `executions`, `samples` (issus du dimensionnement) | oui pour les non déterministes |
| `warmup` | règle d'échauffement : durée, repère, ou nombre d'échantillons écartés | oui pour les non déterministes |
| `practical_threshold` | marge δ en dessous de laquelle un écart n'intéresse pas | oui |
| `calibration` | référence de l'expérience A/A : taux de faux positifs mesuré, MDS, date, machine | oui avant tout usage décisionnel |
| `platforms` | où le benchmark a un sens (`mac-indicative`, `ci-ubuntu`, `ci-windows-smoke`, `owner-pc`) | oui |
| `owner_note` | une phrase : ce que le benchmark doit dire, et ce qu'il ne dit pas | oui |

### 8.2 Enregistrement d'un résultat (champs minimaux)

Un objet JSON par résultat, en JSON Lines, avec `schema_version`. Un résultat = un benchmark, une variante, une exécution (processus ou lancement du jeu). Les échantillons bruts sont dedans (ou dans un fichier voisin désigné par son hachage s'ils sont volumineux, comme un CSV de PresentMon).

| Groupe | Champs |
|---|---|
| Identité | `schema_version`, `record_id` (UUID), `campaign_id`, `benchmark_id`, `benchmark_version`, `variant` (`A`, `B`, nom de stratégie), `round`, `position_in_round`, `plan_seed` |
| Statut | `status` : `ok`, `failed` (plantage, panique, code de sortie), `refused` (précondition non remplie : plancher de plausibilité franchi, compilation pendant la fenêtre, build différent de celui demandé, avertissement de fréquence), `skipped` (non applicable sur cet hôte : Gungraun sous Windows), `timeout`, `invalidated` (invalidé après coup, avec auteur) ; `reason` (texte court), `detail` |
| Sujet | `commit` (SHA complet), `dirty` (arbre modifié), `branch`, `build_profile`, `rustc` (version complète), `target_triple`, `features`, `rustflags`, `binary_sha256`, `strategy` (stratégie de traduction `viper-lab`), `env` (toutes les variables `LARP_*` effectivement définies) |
| Hôte | `host_id` (nom stable, sans nom de personne), `host_kind` (`owner-pc`, `mac`, `gh-ubuntu`, `gh-windows`), `virtualized`, `cpu_model`, `cores`, `threads`, `ram_gb`, `gpu_model`, `gpu_driver` (version Adrenalin), `os` et `os_build`, `power_plan`, `tool_versions` (Valgrind, PresentMon, RGA, Criterion, Gungraun) |
| Conditions | `started_at`, `ended_at` (UTC), `timer`, `affinity`, `nuisance` (taille d'environnement tirée, etc.), `background_load` (charge CPU mesurée avant et pendant, si disponible), `cache_state` (`warm` ou `cold`, avec la clé de cache), `game_settings` (résolution, plafond d'images, génération d'images, `directional_shadow_quality`), `pipelines_created_in_window`, `warmup_cut` (appliqué), `warmup_check` (point MSER-5 ou rupture, et avertissement) |
| Mesure | `unit`, `samples` (valeurs brutes), `iterations` (par échantillon, pour la pente), `ops_per_iteration`, `discarded` (nombre d'échantillons d'échauffement écartés) |
| Résumé | `n`, `mean`, `median`, `min`, `max`, `p5`, `p95`, `p99`, `mad`, `iqr`, `cv`, `slope` et bornes (Criterion), `ci` (`method`, `level`, `low`, `high`), `rciw` (largeur relative de l'intervalle), `outliers` (comptes Tukey 1,5 et 3 IQR, non retirés), `acf` (retards 1 à 10) et `ess` pour les séries |
| Provenance | `command`, `harness_version`, `orchestrator_version`, `raw_files` (chemins relatifs et SHA-256), `operator` (agent ou personne, rôle seulement) |

Un **enregistrement de comparaison** séparé référence les `record_id` des deux côtés : `comparison_id`, `design` (`paired-rounds`, `unpaired`, `deterministic`), `statistic` (`ratio_of_means`, `ratio_of_medians`, `exact_diff`), `estimate`, `ci` (méthode, niveau, bornes), `test` (nom, valeur p, exact ou approché), `effect_size` (A12 de Vargha-Delaney), `practical_threshold` et `alpha` utilisés, `n_rounds` ou `n_per_side`, `verdict` (`regressed`, `improved`, `equivalent`, `inconclusive`, `invalid`), `calibration_ref`.

Un **enregistrement de campagne** décrit le plan avant exécution : liste ordonnée des passes avec la graine, hôte attendu, définitions et versions. Une passe prévue et non faite reste visible (statut `skipped` ou `failed`) : un résultat manquant n'est jamais silencieux.

### 8.3 Statistiques à calculer

Toutes en Rust dans `viper-lab` (une centaine à quelques centaines de lignes par méthode, sans dépendance lourde ; `statrs`, MIT, 0.19.1 [V], seulement si l'on veut les fonctions de répartition de Student et de la loi normale toutes faites) [D].

| Besoin | Méthode | Référence |
|---|---|---|
| Résumé d'une exécution non déterministe | médiane (robuste), moyenne (temps d'image moyen pour le jeu), percentiles, MAD, IQR | Hoefler-Belli [V] |
| Temps par itération d'un microbenchmark | pente de Criterion (lue dans `estimates.json`) | Criterion [V] |
| IC d'une médiane par exécution | intervalle par les rangs (Le Boudec) | Hoefler-Belli [V] |
| IC du rapport B/A, plusieurs exécutions | bootstrap hiérarchique (exécutions puis échantillons), 10 000 rééchantillonnages, percentile ou BCa ; Fieller en contrôle paramétrique | Kalibera-Jones [V] |
| IC du rapport, tours appariés, R < 10 | Student sur les log-rapports par tour | [D] |
| Test, tours appariés | Wilcoxon signé exact (test du signe en secours) | [D] ; valeurs minimales section 5.5 |
| Test, non apparié | Mann-Whitney exact pour n ≤ 20 par côté, approximation normale au-delà ; estimateur de Hodges-Lehmann du décalage | Google Benchmark, LNT, Laaber [V] |
| Taille d'effet | rapport avec IC (principal) ; A12 de Vargha-Delaney (secondaire) | Kalibera-Jones [V] ; A12 [D] |
| Autocorrélation | ACF retards 1-10, n′ = n / (1 + 2 Σ ρₖ) tronquée | [D] |
| Échauffement | coupure fixe dimensionnée ; contrôle MSER-5 ou rupture | Kalibera-Jones [V], MSER-5 [V2] |
| Dimensionnement | variances par niveau, rᵢ = ⌈√(cᵢ₊₁T²ᵢ / (cᵢT²ᵢ₊₁))⌉ | Kalibera-Jones [V] |
| Étalonnage | A/A : taux de faux positifs ; MDS par ralentissement injecté | Laaber [V] |
| Ruptures dans l'historique | E-Divisive avec t de Student (variante Hunter), points faibles, filtre de pertinence | Hunter [V] |
| Seuil appris par test (déterministe ou peu bruité) | clôture Q3 + 3 IQR sur les changements relatifs historiques | rustc-perf [V] |

### 8.4 Protocole A/B des microbenchmarks (PC du propriétaire)

1. **Validité avant mesure.** Assembleur vérifié et empreinte enregistrée ; pour une crate portable, instructions par itération dans la fourchette (Gungraun en CI) ; forme déclarée (latence ou débit, par thread ou agrégé).
2. **Étalonnage.** A/A une fois par benchmark et par hôte : même binaire des deux côtés, plan complet ; le taux de faux positifs observé doit rester sous α ; MDS mesuré par ralentissement injecté ; inscrits dans `calibration`.
3. **Plan.** Variantes d'options : un seul binaire, variable d'environnement par variante. Commits : deux binaires construits avec la même chaîne et les mêmes options, hachés. R tours (par défaut 10 ; ajusté par le dimensionnement), un processus par variante et par tour, ordre tiré au hasard dans chaque tour ; une variable de nuisance tirée au hasard par processus (taille de l'environnement). Dans chaque processus, Criterion avec ses défauts (3 s d'échauffement, 100 échantillons, 5 s) ou tango pour une comparaison de deux fonctions du même binaire.
4. **Analyse.** Résumé par processus (pente) ; rapport B/A par tour ; IC et test (section 8.3) ; verdict par rapport à δ, fixé par défaut à max(2 %, MDS de l'étalonnage) [D].
5. **Refus.** Plancher de plausibilité franchi, binaire différent de celui annoncé, avertissement de fréquence ou charge d'arrière-plan au-dessus d'un seuil : la passe est `refused` et refaite ; trois refus de suite arrêtent la campagne.

Pour la contention : balayer `threads` (1, 2, 4, 6, 12) et publier les deux formes (par thread, agrégé).

### 8.5 Protocole A/B en jeu

1. **Préconditions.** Un lancement de chauffe par variante ; mêmes réglages (plafond d'images, génération d'images coupée, qualité des ombres), « Record & Stream » coupé ([07-protocole-de-mesure.md](../07-protocole-de-mesure.md)) ; capture PresentMon par image en plus de `play.log`.
2. **Plan.** R tours appariés, ordre A/B tiré au hasard dans chaque tour, graine enregistrée. R = 6 au minimum pour qu'un test exact puisse conclure à 5 % ; R = 8 à 10 recommandé ; plus selon le tableau de la section 5.5 et l'effet visé.
3. **Fenêtre.** Repère de début et de fin dans le trajet ; coupure d'échauffement fixée par l'expérience initiale de la scène ; `pipelines_created_in_window` doit être nul, sinon `refused`.
4. **Résumé par lancement.** Temps d'image moyen (métrique principale), médiane, p95, p99, part du temps GPU occupé (`MsGPUBusy`), « ms preparing » ; ACF et n′ pour contrôle.
5. **Comparaison.** Log-rapport du temps d'image moyen par tour ; IC de Student (R < 10) ou BCa (R ≥ 10) ; Wilcoxon signé exact ; verdict à quatre états avec δ fixé d'avance (par défaut 3 % pour le temps d'image moyen, à remplacer par le MDS mesuré en A/A).
6. **Les petits effets** (moins de 3 à 5 %) ne se décident pas en jeu : ils se décident sur les temps GPU par programme (campagne séparée, `LARP_CARD_TIMES=1` des deux côtés), les statistiques hors ligne ou les microbenchmarks ; le jeu sert à vérifier qu'il n'y a pas de régression grossière et que l'effet n'est pas de signe opposé.

### 8.6 Politique de détection de régression

Règle de verdict commune à toute comparaison statistique [D] : avec l'IC à 95 % du rapport B/A (métrique où plus bas est mieux) et la marge δ,

- `regressed` si la borne basse de l'IC dépasse 1 et l'estimation dépasse 1 + δ ;
- `improved` si la borne haute est sous 1 et l'estimation sous 1 − δ ;
- `equivalent` si l'IC entier est dans [1 − δ, 1 + δ] ;
- `inconclusive` sinon (ce n'est jamais « pas de différence »).

Niveaux :

| Niveau | Où, quand | Métriques | Règle |
|---|---|---|---|
| 0 | CI, chaque PR vers `dev` | instructions Gungraun des crates portables ; statistiques de traduction et DXIL de `viper-lab` sur un corpus fixe ; allocations comptées | base et tête construites et mesurées **dans le même job** ; preuve de déterminisme (double passage) avant d'activer la limite ; limite douce `Ir` de +2 % qui fait échouer, avertissement à +0,5 % [D] ; puis seuil appris par test (rustc-perf) quand l'historique a une vingtaine de points |
| 1 | PC, campagnes planifiées | temps des microbenchmarks ; statistiques RGA ; temps GPU par programme | A/B contre la dernière référence acceptée, protocole 8.4 ; historique par ascendance git ; E-Divisive avec t (variante Hunter) sur chaque métrique quand elle a au moins 20 points ; remise à zéro annotée lors d'un changement de pilote ou de Windows (conbench) |
| 2 | PC, avant de changer un défaut | temps d'image en jeu | protocole 8.5 ; jamais utilisé pour détecter des régressions commit par commit |

Une alerte (rupture, seuil dépassé) est une **hypothèse** : elle déclenche un A/B de confirmation avec de nouvelles exécutions entre le dernier point sain et le premier point suspect, comme Pinpoint confirme une plage avant de bisecter [D].

### 8.7 Politique de bisection

- **Métrique déterministe** (instructions, statistiques de traduction, ISA) : dichotomie simple sur les commits (`git bisect run` lancé par l'orchestrateur), comparaison exacte ou à seuil fixe ; log₂(N) builds.
- **Métrique bruitée** : schéma Pinpoint. Confirmer d'abord que les deux bouts diffèrent (verdict `regressed`) ; à chaque commit médian, comparaison à trois états avec escalade des exécutions (10, 20, 40 sur le PC, plafond 40) ; `inconclusive` au plafond traité comme « semblable » et noté ; quand le milieu est un bout, vérifier le coupable contre son parent par un A/B complet. Hypothèse d'une seule marche dans la plage, à vérifier par la cohérence des comparaisons intermédiaires (comme le note `asv find`).
- **Économie.** Bisecter sur la métrique la plus sensible qui montre la régression : instructions, puis temps de microbenchmark, puis temps GPU par programme, et le temps d'image seulement si rien d'autre ne la voit et si l'effet dépasse 5 % [D]. Pour une régression liée à une option de traduction, bisecter sur les stratégies (`viper-lab translate --strategy`) avant les commits : c'est hors ligne et déterministe.

### 8.8 Harnais retenus

| Lieu | Harnais | Usage | Pourquoi |
|---|---|---|---|
| Mac M3 | Criterion 0.8.x | développement des benchmarks des crates portables ; chiffres indicatifs, jamais décisifs | maintenu, statistiques complètes, échantillons bruts |
| Mac M3 | `cargo-show-asm` | vérification de l'assembleur (aarch64 ici, x86-64 à archiver depuis la CI Windows) | preuve que le travail est mesuré |
| Mac M3 | Gungraun dans un conteneur Linux arm64 (`--tool-runner`) | optionnel, comptes d'instructions locaux | Valgrind n'a pas de prise en charge officielle de macOS arm64 [V2] ; non essayé [D] |
| CI `ubuntu-latest` | Gungraun (Callgrind, `Ir`) | niveau 0 de la détection | seule mesure de calcul stable sur runner partagé [V/D] |
| CI `windows-latest` | Criterion en mode test | les benchmarks de `larp-gpu` compilent et tournent ; aucune mesure | pas de mesure fiable en VM ; pas de Valgrind sous Windows |
| PC du propriétaire | Criterion (processus multiples, plan RMIT par l'orchestrateur) | mesures de temps décisives | statistiques et sorties ; le niveau « exécution » est ajouté par l'orchestrateur |
| PC du propriétaire | tango-bench | A/B fin de deux variantes d'une primitive | plan apparié intégré, sensibilité annoncée de 1 % |
| PC du propriétaire | divan | exploration de la contention et des allocations, hors enregistrements | `threads`, `AllocProfiler` ; pas de sortie machine |

Non retenus : cargo-criterion (dormant depuis 2021), CodSpeed (service tiers pour un dépôt privé), Stabilizer (LLVM 3.1).

### 8.9 Coûts estimés

| Élément | Jours-agent (estimation) | Validation |
|---|---|---|
| Schéma des définitions, résultats, comparaisons, campagnes ; écriture JSONL ; validation de schéma | 1 à 1,5 | Mac (tests) |
| Module statistique (bootstrap hiérarchique, Student sur log-rapports, Wilcoxon et Mann-Whitney exacts, Hodges-Lehmann, A12, rangs pour la médiane, ACF et n′, MSER-5, rᵢ) | 2 à 3 | Mac : données synthétiques à propriétés connues |
| Lecture des sorties Criterion et tango vers les enregistrements | 1 | Mac |
| Réécriture du benchmark des samplers (latence et débit, par thread et agrégé, assembleur) et port de deux ou trois autres tests `#[ignore]` vers Criterion | 1 à 2 | CI Windows (mode test), PC (mesure) |
| Job CI Gungraun, base et tête dans le même job, double passage, limites | 1 à 2 | CI Ubuntu |
| Orchestrateur : plan RMIT avec graine, tours appariés, refus et reprise, collecte | 2 à 3 | Mac (plans), PC (exécution) |
| `Run-Bench.ps1` : ordre aléatoire par tour, R paramétrable, capture PresentMon, enregistrements | 1 à 2 | PC |
| Détection de ruptures (E-Divisive avec t) et seuil IQR appris | 2 à 3 | Mac (synthétique), CI et PC (historique) |
| Bisection (déterministe et bruitée) | 2 à 3 | Mac (simulation), PC |
| Rapport HTML statique | 1 à 2 | Mac |
| **Total** | **14 à 22** | |

---

## 9. Recommandations pour VIper (classées)

1. **Retirer le chiffre de 0,4 ns des conclusions** jusqu'à remesure : le requalifier en débit agrégé sur huit threads (environ 3,2 ns par opération et par thread, section 0.1), puis réécrire le benchmark en latence et en débit, par thread et agrégé, avec vérification de l'assembleur. Coût : 0,5 à 1 jour-agent. C'est la correction la moins chère et la plus urgente.
2. **Corriger le plan des campagnes en jeu** : ordre tiré au hasard dans chaque tour, au moins 6 tours appariés (8 à 10 recommandés), analyse par tour (log-rapport, IC, Wilcoxon signé exact) au lieu de la règle de l'écart et de la médiane des relevés regroupés. Avec 3 passes par côté, aucun test exact ne peut conclure (p minimal 0,10).
3. **Adopter les enregistrements de la section 8.2** avant d'écrire l'orchestrateur : statut explicite (`refused`, `skipped`, `failed`), échantillons bruts, conditions et contexte complet ; le reste du laboratoire en dépend.
4. **Mettre le niveau 0 en CI avec Gungraun** sur les crates portables (traducteur d'abord) : c'est la seule détection automatique fiable sur runner partagé ; prouver le déterminisme avant d'activer une limite.
5. **Étalonner chaque benchmark par A/A sur le PC** avant de s'en servir pour décider ; inscrire le taux de faux positifs et le MDS dans sa définition.
6. **Écrire le module statistique dans `viper-lab`** (section 8.3) avec des tests sur données synthétiques ; ne pas dépendre de Python sur le PC.
7. **Ne pas chercher en jeu des effets de moins de 3 à 5 %** : les décider sur les temps GPU par programme, les statistiques hors ligne et les microbenchmarks ; le jeu confirme l'absence de régression grossière.
8. **Détecter les ruptures dans l'historique** par E-Divisive avec t (variante Hunter) une fois qu'une métrique a une vingtaine de points ; toute alerte déclenche un A/B de confirmation.
9. **Bisection à la Pinpoint** pour les métriques bruitées, dichotomie simple pour les déterministes ; bisecter sur la métrique la plus sensible.
10. **Traiter le build comme niveau de répétition** (deux builds par variante) seulement pour les décisions qui portent sur moins de 2 à 3 % en microbenchmark, après avoir mesuré sur le PC que la dispersion entre builds dépasse celle entre exécutions.

---

## 10. Ce qui n'a pas pu être vérifié

- Les pages de licences de la FSF (compatibilité Apache-2.0, MIT, BSD et MPL-2.0 avec la GPLv3) ont répondu HTTP 429 ; la compatibilité indiquée repose sur la position connue de la FSF, non relue aujourd'hui.
- Les licences de LNT, de Treeherder (Perfherder), de Google Benchmark et des couches de compatibilité de CodSpeed n'ont pas été lues.
- Le comportement de `cargo test --benches` avec Criterion (exécution unique par benchmark) n'a pas été vérifié dans la source.
- La date et le motif du renommage d'iai-callgrind en Gungraun ; l'exécution de Gungraun dans un conteneur sur le Mac.
- Les tables de seuils hauts de Pinpoint et sa valeur exacte de seuil bas (la doc du paquet dit 0,01, un commentaire parle de 0,05).
- Le facteur exact de la clôture IQR de rustc-perf (1,5 ou 3) et la taille de son historique.
- La valeur par défaut actuelle du seuil d'alerte de Perfherder (2 % selon un wiki ancien).
- L'article de Georges et al. n'a été lu qu'en résumé secondaire ; celui de Mytkowicz et al. seulement dans son résumé et son introduction ; les articles sur MSER-5 n'ont pas été lus.
- Le billet de Quansight sur la mesure dans GitHub Actions (HTTP 429).
- Aucune source rigoureuse spécifique aux temps d'image de jeu (autocorrélation, nombre de passes) n'a été trouvée ; la section 5.3 applique des méthodes générales.
- DynamoRIO et Intel SDE comme compteurs d'instructions sous Windows : ni essayés ni vérifiés sur un runner.
- La fréquence maximale du Ryzen 5 5600G (4,4 GHz) utilisée pour convertir en cycles.
- Les tarifs de CodSpeed pour un dépôt privé.

---

## Sources

Consultées le 9 décembre 2026.

**Criterion.rs et cargo-criterion**
- https://github.com/criterion-rs/criterion.rs
- https://github.com/bheisler/criterion.rs
- https://crates.io/crates/criterion (API : https://crates.io/api/v1/crates/criterion)
- https://github.com/criterion-rs/criterion.rs/blob/master/CHANGELOG.md
- https://bheisler.github.io/criterion.rs/book/analysis.html
- https://bheisler.github.io/criterion.rs/book/faq.html
- https://bheisler.github.io/criterion.rs/book/user_guide/timing_loops.html
- https://bheisler.github.io/criterion.rs/book/user_guide/known_limitations.html
- https://bheisler.github.io/criterion.rs/book/cargo_criterion/external_tools.html
- Code : https://github.com/criterion-rs/criterion.rs/blob/master/src/lib.rs, `src/analysis/mod.rs`, `src/analysis/compare.rs`, `src/stats/univariate/mixed.rs`, `src/routine.rs`, `src/bencher.rs`, `src/report.rs`
- https://github.com/bheisler/cargo-criterion ; https://crates.io/api/v1/crates/cargo-criterion

**divan**
- https://github.com/nvzqz/divan ; https://github.com/nvzqz/divan/issues
- https://docs.rs/divan/latest/divan/attr.bench.html
- https://docs.rs/divan/latest/divan/struct.AllocProfiler.html
- https://docs.rs/crate/divan/0.1.19/source/src/time/timer.rs
- https://crates.io/api/v1/crates/divan

**tango-bench**
- https://github.com/bazhenov/tango ; https://github.com/bazhenov/tango/releases
- https://github.com/bazhenov/tango/blob/master/tango-bench/src/lib.rs
- https://www.bazhenov.me/posts/paired-benchmarking/
- https://crates.io/api/v1/crates/tango-bench

**Gungraun (ex-iai-callgrind) et Valgrind**
- https://github.com/gungraun/gungraun
- https://gungraun.github.io/gungraun/latest/html/index.html
- https://gungraun.github.io/gungraun/latest/html/installation/prerequisites.html
- https://gungraun.github.io/gungraun/latest/html/regressions.html
- https://crates.io/api/v1/crates/gungraun ; https://crates.io/api/v1/crates/iai-callgrind
- https://github.com/rust-lang/compiler-builtins/pull/1033
- https://valgrind.org/ ; https://github.com/LouisBrunner/valgrind-macos ; https://bugs.kde.org/show_bug.cgi?id=513533

**CodSpeed**
- https://codspeed.io/docs/instruments/cpu
- https://codspeed.io/docs/instruments/walltime
- https://codspeed.io/docs/features/macro-runners
- https://codspeed.io/docs/cli

**Google Benchmark, nanobench**
- https://github.com/google/benchmark/blob/main/docs/user_guide.md
- https://github.com/google/benchmark/blob/main/docs/tools.md
- https://github.com/google/benchmark/blob/main/docs/reducing_variance.md
- https://github.com/google/benchmark/issues/1051
- https://nanobench.ankerl.com/reference.html

**black_box et assembleur**
- https://doc.rust-lang.org/std/hint/fn.black_box.html
- https://github.com/pacak/cargo-show-asm ; https://crates.io/api/v1/crates/cargo-show-asm

**Littérature**
- Kalibera et Jones, Rigorous Benchmarking in Reasonable Time, ISMM 2013 : https://kar.kent.ac.uk/33611/ (DOI 10.1145/2464157.2464160)
- Kalibera et Jones, Quantifying Performance Changes with Effect Size Confidence Intervals, rapport technique Kent 4-12 : https://arxiv.org/abs/2007.10899
- Mytkowicz, Diwan, Hauswirth, Sweeney, ASPLOS 2009 : https://users.cs.northwestern.edu/~robby/courses/322-2013-spring/mytkowicz-wrong-data.pdf (DOI 10.1145/1508244.1508275) ; billet : https://cs.cornell.edu/courses/cs6120/2019fa/blog/measurement
- Curtsinger et Berger, Stabilizer, ASPLOS 2013 : https://people.cs.umass.edu/~emery/pubs/stabilizer-asplos13.pdf ; https://github.com/ccurtsinger/stabilizer
- Georges, Buytaert, Eeckhout, OOPSLA 2007 : https://dri.es/files/oopsla07-georges.pdf ; résumé : https://blog.acolyer.org/2017/11/06/statistically-rigorous-java-performance-evaluation/
- Hoefler et Belli, SC15 : https://htor.inf.ethz.ch/publications/img/hoefler-scientific-benchmarking.pdf
- Laaber, Scheuner, Leitner, EMSE 2019 : https://research.chalmers.se/publication/511491/file/511491_Fulltext.pdf (DOI 10.1007/s10664-019-09681-1)
- Laaber, Würsten, Gall, Leitner, ESEC/FSE 2020 : https://2020.esec-fse.org/details/fse-2020-papers/17/Dynamically-Reconfiguring-Software-Microbenchmarks-Reducing-Execution-Time-without-S (DOI 10.1145/3368089.3409683)
- Traini et al., EMSE 2023 : https://arxiv.org/abs/2209.15369
- Abedi et Brecht, ICPE 2017 : https://research.spec.org/icpe_proceedings/2017/proceedings/p287.pdf
- Bulej et al., Duet Benchmarking, ICPE 2020 : https://arxiv.org/abs/2001.05811
- Barrett et al., Virtual Machine Warmup Blows Hot and Cold, OOPSLA 2017 : https://arxiv.org/abs/1602.00602
- MSER-5 (résultats de recherche, articles non lus) : https://www.informs-sim.org/wsc04papers/084.pdf ; https://typeset.io/pdf/a-comparison-of-five-steady-state-truncation-heuristics-for-3tr0r3ux33.pdf

**Temps d'image**
- https://github.com/GameTechDev/PresentMon
- https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md
- https://github.com/GameTechDev/PresentMon/blob/main/README-CaptureApplication.md
- https://www.capframex.com/blog/post/Explanation%20of%20different%20performance%20metrics

**Benchmarking continu**
- LNT : https://llvm.org/docs/lnt/concepts.html ; https://llvm.org/docs/lnt/importing_data.html ; https://github.com/llvm/llvm-lnt/blob/main/lnt/server/reporting/analysis.py
- asv : https://asv.readthedocs.io/en/stable/using.html ; https://asv.readthedocs.io/en/stable/step_detection.html ; https://github.com/airspeed-velocity/asv
- rustc-perf : https://github.com/rust-lang/rustc-perf ; https://github.com/rust-lang/rustc-perf/blob/master/docs/comparison-analysis.md ; https://github.com/rust-lang/rustc-perf/blob/master/collector/README.md
- Bencher : https://bencher.dev/docs/explanation/thresholds/ ; https://bencher.dev/legal/license/
- Perfherder : https://github.com/mozilla/treeherder/blob/master/treeherder/perfalert/perfalert/__init__.py ; https://github.com/mozilla/treeherder/blob/master/treeherder/perf/alerts.py ; seuil de 2 % (résultats de recherche, pages non relues) : https://wiki.mozilla.org/TestEngineering/Performance/Sheriffing/Alerts, https://wiki.mozilla.org/Performance_sheriffing/Alert_FAQ
- Pinpoint : https://skia.googlesource.com/buildbot/+/main/pinpoint/go/compare/compare.go ; https://skia.googlesource.com/buildbot/+/main/pinpoint/go/workflows/internal/bisect.go ; https://skia.googlesource.com/buildbot/+show/main/pinpoint/docs/ai_generated_documentation.md ; https://chromium.googlesource.com/chromium/src/+/da170c2267b2201954efe1c8fa5d2d89ab09f7bf/docs/speed/bisects.md
- conbench : https://conbench.github.io/conbench/pages/lookback_zscore.html ; https://github.com/conbench/conbench
- MongoDB : https://github.com/mongodb/signal-processing-algorithms ; Daly et al., ICPE 2020 : https://arxiv.org/abs/2003.00584
- Hunter et Otava : https://arxiv.org/abs/2301.03034 ; https://incubator.apache.org/clutch/otava.html

**Runners GitHub**
- https://docs.github.com/en/actions/reference/runners/github-hosted-runners
- https://github.com/actions/runner-images/issues/4974

**Autres**
- statrs : https://crates.io/api/v1/crates/statrs
- DynamoRIO (non vérifié pour Windows CI) : https://dynamorio.org/API_samples.html
- Intel SDE (non vérifié) : https://intel.com/content/www/us/en/develop/articles/intel-software-development-emulator.html

**Code de VIper lu pour ce document**
- `crates/larp-gpu/src/descriptor/host.rs` (test `benchmark_sampler_stands_vs_mirror_locks`)
- `crates/larp-gpu/Cargo.toml`
- `scripts/bench/Run-Bench.ps1`, `scripts/bench/Summarize-Bench.ps1`
- `.github/workflows/ci.yml`
- [06-laboratoire.md](../06-laboratoire.md), [07-protocole-de-mesure.md](../07-protocole-de-mesure.md), [09-journal-des-pistes.md](../09-journal-des-pistes.md)
