# 12. L'IR typée : preuve de concept et constats

Ce document résume en français la preuve de concept de l'IR typée (branche `viper/vir`, intégrée à `dev` en `0fe51a6`) et donne le statut de chacun de ses constats. L'annexe technique détaillée, en anglais, est [vir-design.md](vir-design.md) ; elle fait foi pour les noms de fichiers, de fonctions et de tests.

**Statut.** Code de test seulement : `crates/larp-shader/vir/`, monté par une ligne `#[cfg(test)]` dans `src/emit/mod.rs`. L'empreinte des sources du traducteur (la clé du cache de shaders) ne change pas. Rien n'a tourné sur un GPU, à travers un compilateur de pilote ni à travers le validateur DXIL. Les sources publiques (guide ISA RDNA 2 d'AMD, backend AMDGPU de LLVM, ACO de Mesa, modèle GPU de gem5) ont été lues comme du texte le 2026-12-09 et sont paraphrasées.

Classes de preuve, comme ailleurs : **vérifié ici** (tests de ce dépôt, jamais sur carte), **source publique** (une source dit la valeur), **hypothèse**.

## 12.1 Pourquoi une IR typée

La revue adverse de l'analyse d'uniformité (`emit/scalar.rs`) a trouvé cinq règles non sûres ([03-traducteur.md](03-traducteur.md), 3.5). Trois avaient une seule cause : l'analyse décrivait une seconde fois la sémantique des instructions et s'écartait de l'abaissement (l'ancienne destination d'un accumulateur, un nombre utilisé comme masque de lanes, EXEC nommé comme donnée). Une règle était vraie par vacuité ; une autre supposait un fait mémoire qui dépend de l'hôte. Les cinq ont été corrigées dans `scalar.rs` ; l'IR typée cherche à rendre cette classe d'erreurs impossible à écrire :

1. une seule description de chaque instruction, dont tous les outils dérivent ;
2. les classes de valeurs sont des types, décidés par l'usage d'un opérande ;
3. les opérandes implicites (EXEC, VCC, SCC, ancienne destination) sont écrits ;
4. un fait mémoire porte une précondition hôte nommée ;
5. une preuve énumère ce qu'elle autorise ;
6. l'interpréteur de référence reste indépendant de la description, qui est confrontée aux sources publiques puis, plus tard, au matériel.

## 12.2 Ce qui existe

**Types** (`vir/types.rs`). Une valeur a une classe et une forme.

| Classe | Sens | Sur la console |
|---|---|---|
| `Draw` | un seul nombre pour toutes les invocations du draw ou du dispatch | aucun registre : prouvé |
| `Wave` | un nombre par wave console | dword de SGPR |
| `Lane` | un nombre par lane | dword de VGPR |
| `Mask` | un bit par lane | paire de SGPR, VCC, EXEC |
| `Flag` | un bit par wave | SCC |

`Draw` est la seule classe démontrable à partir du programme seul et indépendante de l'hôte. `Wave` est une notion console : elle n'a d'équivalent hôte que là où la wave hôte est la wave console. Les conversions sont des nœuds explicites (`Broadcast`, `FirstLane`, `AsMask`, `MaskWord`, `MaskBit`, `Any`, `Ballot`, `Both`), jamais implicites.

**La table** (`vir/spec.rs`, `vir/table.rs`). Une entrée par opcode, sous le nom du décodeur : rôle de chaque opérande, écritures dans l'ordre, lecture de MODE, provenance. **107 entrées** : 55 hors comparaisons, 52 comparaisons (`v_cmp` et `v_cmpx`). Provenance (vérifié ici, par lecture des sources) : **104 vérifiées** (une source publique donne la valeur et l'entrée dit la même chose), **2 cohérentes** (`s_buffer_load_dword`, `v_mac_f32`), **1 non vérifiée** (`v_mac_legacy_f32`). « Vérifiée » porte sur la valeur pour les entrées indiquées : la charge utile et le signe d'un NaN produit, et le registre MODE, restent ouverts pour toute entrée flottante.

**Outils dérivés.** Aucun ne contient d'opcode ; chacun parcourt les entrées.

| Outil | Ce qu'il fait | Résultat (vérifié ici) |
|---|---|---|
| `effects.rs` | ensembles lus et écrits, avec la raison de chaque lecture | égaux à ceux de l'abaissement pour chaque instance des 107 entrées, en wave32 et wave64, à une exception documentée près (E1, 12.3) |
| `check.rs` | vérificateur de classes : type les entrées, élabore chaque instruction, prouve `Draw` par énumération | tranche les cinq contre-exemples de la revue adverse sans aucune règle propre à un opcode |
| `interp.rs` | interpréteur console dérivé de la table | d'abord 87 entrées connues des deux interpréteurs, en accord sauf N1 ; après la fusion avec le fuzzer, 99 entrées partagées (N2 trouvé à cette fusion) |
| `rules.rs` | vérificateur de règles de réécriture, par évaluation des deux côtés | voir le tableau ci-dessous ; c'est du test, pas une preuve |
| `lower.rs` | abaissement dérivé, pour la partie pure | les 21 opcodes des quatre fixtures en ligne droite (`legacy_mul`, `bfe`, `f16`, `alu`) stockent ce que stockent la traduction livrée et la console, sur 17 dispatchs chacune ; refuse `Fma`, les minimum et maximum flottants, les conversions flottant vers entier, les chargements et les masques lus comme données |

**Vérificateur de règles** (20 valeurs par opérande exhaustivement, puis 20 000 tuples aléatoires) :

| Règle | Verdict |
|---|---|
| produit legacy, forme `or` | aucun contre-exemple sur 20 400 cas |
| forme `minabs` | aucun contre-exemple sur 20 400 cas |
| forme `masked` | **réfutée** : `1.0 × -0` donne `-0`, le produit legacy `+0` |
| forme `fast` (lue comme le produit ordinaire) | **réfutée** : `-0 × +0` donne `-0`, pas `+0` |
| produit par une constante finie non nulle : une comparaison | aucun contre-exemple sur 17 917 cas |
| `x * x` comme produit ordinaire | aucun contre-exemple sur 20 020 cas |
| témoin faux : le raccourci par constante sans sa condition | réfuté (`-0 × 1.0` donne `-0`) |
| témoin faux : minimum par comparaison et sélection | réfuté (`min(-0, +0)` vaut `-0`, la sélection donne `+0`) |

Ces verdicts concordent avec ceux du test différentiel du traducteur et du portail du fuzzer ([06-laboratoire.md](06-laboratoire.md), 6.4) : `or` et `minabs` exacts, `masked` et `fast` non.

**Backend fidèle aux waves.** La même preuve de concept émet, pour une région masquée et une boucle de wave, une forme par lane et une forme fidèle aux waves, et les confronte à l'interpréteur console sous dix partitions. Résultats et limites : [04-architectures-alternatives.md](04-architectures-alternatives.md), 4.9 ; analyse de fond : [10-invariance-par-partition.md](10-invariance-par-partition.md).

**Sondes matérielles, exécutables, jamais exécutées sur une carte.** `crates/larp-shader/vir/probes/semantic_probe.hlsl` (48 variantes, une par opération de la table que le HLSL peut atteindre ; `vir/probes.rs` donne les réponses attendues de la table, et `VIR_PROBES_DUMP` liste aussi les entrées qu'aucune sonde n'atteint) et `crates/larp-shader/vir/probes/wave_layout.hlsl` (une wave hôte est-elle une wave console en calcul avec `[WaveSize(64)]` ?). Le programme d'exécution `apps/viper-probe` les lance (`wave-layout`, `semantic`) et lance aussi les deux formes de la preuve de concept, écrites en conteneurs par `VIR_EMIT_DUMP=<dossier> cargo test -p larp-shader vir::tests::dump_the_emissions -- --ignored` (`run-dxil`). Aucune partie de son code Direct3D n'avait été exécutée quand il a été écrit ; sa première exécution est la CI du dépôt sur l'adaptateur logiciel (WARP), qui ne dit rien des waves de RDNA 2, du registre MODE ni du comportement des NaN ([06-laboratoire.md](06-laboratoire.md), 6.4 bis). Le contrôle du listing reste à faire avec RGA. Mode opératoire : [11-campagne-de-mesure.md](11-campagne-de-mesure.md), étapes 3 et 4b.

## 12.3 Constats et leur statut

Pour chacun : ce qui a été vu, quel côté est jugé faux, et le statut. « Ouvert » : rien n'est corrigé et la question n'est pas tranchée. Le détail et les références exactes sont dans [vir-design.md](vir-design.md), section 8.

| Id | Constat | Côté jugé faux | Statut |
|---|---|---|---|
| N1 | `s_load_dword*` à une adresse non alignée sur 4 octets : la table ignore les deux bits bas, l'interpréteur écrit à la main (`difftest/console.rs`) lit les octets tels qu'adressés | l'interpréteur écrit à la main : le guide d'AMD et gem5 ignorent les deux bits | **ouvert**, non corrigé (consigné dans `INTERPRETER_FINDINGS`) ; aucune fixture ne le fait |
| N2 | `v_min_f32` / `v_max_f32` de deux NaN : les deux interpréteurs donnent des résultats différents (par exemple `0x7f800001` contre `0x7fc00000`) ; la réponse de la console dépend du bit IEEE de MODE, qu'aucun des deux ne modélise | indéterminé | **ouvert** ; `viper-probe semantic` imprime une ligne N2 dédiée ; elle ne tranche pour la console que si les listings des sondes 4 et 5 montrent `v_min_f32` / `v_max_f32`, et seulement dans la mesure où le MODE du pilote PC est celui de la console |
| T7 | `v_div_fmas_f32` : l'abaissement livré met à l'échelle par 2^64 ou 2^-64 selon l'exposant de la source 2, là où le guide d'AMD et LLVM disent 2^32 | l'abaissement s'écarte des deux sources qui donnent la valeur ; ce que fait le matériel n'est pas consigné | **ouvert** ; sonde 36 |
| T3 | VOP2 `0x06` et VOP3 `0x140` : sur GFX10.3, LLVM et ACO les décodent comme les formes legacy **fusionnées** (`v_fmac_legacy_f32`, `v_fma_legacy_f32`) ; le décodeur les nomme `v_mac_legacy_f32` / `v_mad_legacy_f32` (colonne GFX10 de Mesa 22.3) et l'abaissement arrondit le produit avant l'addition | probablement le décodeur et l'abaissement (hypothèse) ; écart au dernier bit si le titre contient ces opcodes | **ouvert** ; à compter dans le code du titre, puis sonder |
| L1 | `v_fma_f32` et `v_fmac_f32` sont fusionnés sur la console (AMD, LLVM, gem5) ; l'abaissement livré émet `FMad`, que le DXIL ne garantit pas fusionné | l'abaissement livré | **ouvert** ; l'abaissement dérivé refuse cette primitive ; sondes 3 et 34 (si le pilote fusionne `mad`) |
| L2 | `s_add_i32` : le drapeau de débordement signé (SCC) n'est pas traduit (`Val::Missing`) | — : un programme qui le lit ne se traduit pas, aucune valeur fausse | **documenté** |
| W1 | La traduction par lane livrée traduit mal un scalaire écrit dans une région masquée ou une boucle de wave et lu ensuite par des lanes hors du masque : la console donne à chaque lane la valeur de sa wave, la traduction la sienne, sans exiger de taille de wave | la traduction livrée | **ouvert** ; présence dans le code du titre inconnue. Le prédicat d'éligibilité (P5) trouve ces programmes ; le fuzzer classe les cas qu'il engendre comme `known: a scalar the wave writes under a branch each lane takes alone` |
| E1 | `s_and_saveexec_b32` dans un programme wave64, `s_and_saveexec_b64` dans un programme wave32 : l'IR dimensionne EXEC implicite selon la wave et la destination explicite selon l'opcode | l'IR est au moins incohérente avec elle-même ; aucun compilateur ne mélange ces formes | **ouvert** |
| E2 | 16 entrées hors comparaisons flottantes lisent MODE ; l'IR n'a pas de registre pour lui | — | **documenté** |

Écarts entre sources publiques, sans effet connu sur la traduction (détail en [vir-design.md](vir-design.md), T1 à T14) : gem5 calcule `v_mul_legacy_f32` comme un produit IEEE ordinaire (jugé faux) ; `v_mac_f32` est lu différemment par LLVM, gem5 et ACO, et listé comme retiré de RDNA 2 par AMD ; signe de `v_bfe_i32` (guide d'AMD jugé faux) ; nombre de bits d'offset de `s_bfe_u32` ; bits de retenue des lanes inactives de `v_add_co_ci_u32` (ouvert, sonde 35) ; moitié haute de `v_cvt_f16_f32` ; `s_buffer_load_dword` hors bornes (la table donne zéro, non vérifié) ; écritures de `v_cmpx_*` selon la génération ; saturation de `v_cvt_u32_f32` (gem5 jugé faux) ; contradiction interne du guide d'AMD sur la condition `U` ; `s_bfe_*` écrit SCC malgré les guides (selon ACO).

## 12.4 Ce que les types rendent inexprimable, et ce qu'ils laissent passer

Rejetés ou rendus visibles par l'élaboration : un nombre utilisé comme masque sans `AsMask`, un masque utilisé comme nombre sans `MaskWord`, un nombre de wave combiné à un nombre de lane sans `Broadcast`, une demi-valeur écrite comme un dword entier, une écriture vectorielle hors EXEC, une lecture non nommée de l'ancienne destination, une preuve sur une instruction sans entrée, un fait mémoire sans précondition.

Toujours exprimables : une sémantique fausse mais bien typée (seuls les oracles la voient), les charges NaN et MODE, les faits de flot de contrôle (jonctions, blocs divisés), la dépendance au regroupement (P5 est un prédicat séparé, pas un type), les préconditions déclarées mais non vérifiées contre l'hôte, un opcode dont le sens dépend de la génération matérielle (T3), et tout ce que le pilote fait du DXIL.

## 12.5 Migration

Chaque étape apporte quelque chose et garde les octets émis identiques tant qu'elle ne vise pas à les changer ([vir-design.md](vir-design.md), section 5).

| Étape | Contenu | Effet sur les traductions |
|---|---|---|
| 0 | table et outils dérivés comme tests | aucun (fait) |
| 1 | miroir vérifié : étendre la table à chaque opcode que `lower.rs` abaisse ; tests d'égalité des ensembles lus et écrits ; le fuzzer tire ses instructions de la table et confronte l'interpréteur dérivé à `console.rs` sur chaque programme ; régler E1 | aucun (tests seulement) ; **prochaine étape** ([08-feuille-de-route.md](08-feuille-de-route.md)) |
| 2 | `scalar.rs` interroge la table (déplacée dans `src`) | un changement délibéré de la clé de cache ; compteurs `ScalarClass` identiques sur tout le corpus |
| 3 | `lower.rs` interroge la table, une famille à la fois | identité à l'octet des conteneurs émis sur les fixtures et le corpus |
| 4 | émission dirigée par les classes derrière des commutateurs (formes H et I, puis backend fidèle aux waves) | portail du fuzzer, tests de partition, RGA ; les deux formes de la preuve de concept s'écrivent déjà en conteneurs pour RGA et la carte |
| 5 | profil de capacités issu de sondes au démarrage | — |

## 12.6 Ce qui a été vérifié, et ce qui ne l'a pas été

Vérifié ici, sur macOS, à l'intégration de `viper/vir` : `cargo test -p larp-shader` passait avec 83 tests réussis, 1 ignoré et 2 tests d'intégration (avant : 72, 1, 2) ; l'empreinte des sources est la même avec et sans la ligne de montage. La CI Windows a passé au vert sur `0fe51a6`, le commit d'intégration ([06-laboratoire.md](06-laboratoire.md), 6.5).

Non couvert : tout GPU ou pilote (les conteneurs de la preuve de concept, écrits depuis `bd18db8`, n'ont été vus par un validateur ou un pilote que dans le passage de CI, sur WARP) ; la wave64 dans la comparaison des deux interpréteurs ; les jonctions et boucles dans la preuve de classe ; les pixel shaders ; SDWA, DPP et modificateurs d'opérandes ; la centaine d'opcodes que `lower.rs` abaisse au-delà de la table ; le guide GCN3 d'AMD.
