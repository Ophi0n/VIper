# Les améliorations du traducteur trouvées par l'audit de l'amont

Branche `viper/up-translator`, partie de `viper/autolab` (`e9e62caf`). Rédigé le 10 décembre 2026. Ce document reprend les fiches 2.3, 2.4, 2.6, 2.7, 2.10 et 2.11 de l'audit (`docs/viper/nuit/upstream.md`, branche `viper/night`) et dit, pour chacune, ce qui a été porté, comment c'est vérifié, ce qui attend la carte du propriétaire, et ce qui a été écarté.

Rien n'a été poussé. Les tests WARP sont écrits et passent la vérification de types Windows, mais ils n'ont tourné ni en CI ni sur une carte. Les sources amont ont été lues dans le dépôt local : `lisan`, `up-larpcity`, et un remote en lecture seule ajouté pour le miroir de Darner que l'audit nomme (`up-darner`, `https://github.com/tyr0nsur/Darner`, push neutralisé). Rien d'autre n'a été téléchargé. Le code de Darner a été réécrit, pas copié : l'audit rattache cette famille de forks à la lignée VIctory.

## Commits

| Commit | Objet |
|---|---|
| `0eb84bac` | outil `the_digests_of_the_seeds` : condensé du DXIL de chaque graine du fuzzer, sur trois hôtes |
| `0a5a535a` | 2.3 : arrondi vers f16 en une addition f32, derrière `LARP_HALF_ROUND=add` (lisan `af7fdf8c`) |
| `c5fffff2` | 2.4 : retenue de `v_mad_u64_u32` calculée sur les dwords, derrière `LARP_MAD64_CARRY=dwords` (Darner `fa0e0448`) |
| `595ba25a` | 2.6 : numéro de lane d'un pixel shader wave32 gardé sous 32, derrière `LARP_LANE32=1` (LarpCity `00779b82`) |
| `1828d82b` | 2.7 : les portées de l'abaissement remettent leur drapeau en place après une panique (LarpCity `214411c5`) |
| `2e42987b` | 2.11 : constantes flottantes en ligne lues comme des doubles dans les opérandes 64 bits (Darner `6c8ce401`) |

## L'outil commun : les condensés des graines

Chaque changement qui se dit sans effet par défaut a été contrôlé de la même façon. `cargo test -p larp-shader --release --lib the_digests_of_the_seeds -- --ignored --nocapture` traduit, par le chemin complet `emit` (reprises et formes comprises), les graines du fuzzer sous trois modèles d'hôte : un hôte neutre, un hôte AMD RDNA 2 à waves de 64, un hôte à waves de 32. Il écrit le BLAKE3 du DXIL de chaque traduction, ou son erreur. La référence a été prise sur `0eb84bac` : 20 000 graines pour chacun des générateurs `classic`, `full` et `swarm`, soit 180 000 traductions, dont 7 223 refus. Après chaque commit, commutateurs non posés, les 180 000 lignes sont identiques à la référence, octet pour octet. Le corpus ne couvre que des programmes de calcul, sans opération 64 bits : il ne voit ni les pixel shaders ni `v_mad_u64_u32`.

## 2.3 : f32 vers f16 au plus proche pair en une addition

**Porté.** `Lower::f16_bits_by_add` reprend le mécanisme de lisan. `E` est l'exposant de |f|, borné aux exposants des demi-flottants (−14 à 15). La somme f32 |f| + 2^(E+13), arrondie au plus proche pair par l'hôte, a pour ULP l'espacement des demi-flottants à `E`. Ses bits au-dessus de ceux de 2^(E+13) comptent les unités du demi-flottant. Le résultat est saturé à l'infini ; un NaN garde le haut de sa charge, rendu silencieux ; le signe est réinjecté. Le passage se fait derrière `LARP_HALF_ROUND=add`, la valeur par défaut `bits` gardant la forme actuelle. Les deux formes partagent leur début et leur fin (`f16_sign_and_magnitude`, `f16_signed`) ; ce partage ne change aucun octet de la forme par défaut.

**Le gain annoncé ne se transpose pas.** Les 37 % de DXIL en moins mesurés par lisan partaient d'une forme sur les bits d'environ 40 opérations. VIper a déjà, depuis TibixDev `0c1cc229`, une forme courte qui utilise elle aussi une addition f32 pour les dénormaux. Sur `v_cvt_f16_f32` seul, la forme `bits` fait 20 opérations et la forme `add` 19, plus une conversion de type sans coût. Le module entier compte 91 instructions dans les deux cas : 3 096 octets de DXIL contre 3 104. La forme `add` remplace trois comparaisons et trois `select` par trois min/max entiers et un seul `select`. Seul l'ISA de la carte dira si cela vaut une ou deux instructions. C'est pourquoi le commutateur est un levier exact de `viper-lab` : l'espace exact passe de 144 à 288 points, et l'autolab le mesurera programme par programme.

**Vérification.**
- Preuve z3 (`vir::smt_tests::both_forms_of_the_rounding_to_a_half_are_validated`), sur le module traduit lui-même. Pour toutes les entrées f32, les deux formes donnent le demi-flottant de la table : la conversion IEEE au plus proche pair de SMT-LIB, avec les règles de VIper pour les NaN. C'est prouvé sur un hôte D3D12 qui garde les dénormaux, sur un hôte qui les vide, et sur un hôte qui décide à chaque opération (le mode `any` de DXIL). Chaque preuve prend de 0,2 à 0,3 s.
- Balayage exhaustif des 2^32 entrées sur le CPU du Mac (programme de travail, non versionné) : des transcriptions des deux formes, et de la forme `add` avec l'addende vidé s'il est dénormal, ont été comparées à la référence entière de lisan. Résultat : 0 différence sur 4 294 967 296 entrées.
- Interpréteurs : pour chaque forme, 6 656 valeurs stockées sont identiques à celles de `difftest/dxil.rs` et de `difftest/console.rs`.
- Fuzzer, porte `LARP_FUZZ_GATE=LARP_HALF_ROUND=add`, 20 000 programmes du générateur `full` : 760 traductions changent, 0 désaccord, 0 constat ajouté. Les deux colonnes du tableau de verdicts sont identiques.
- Condensés : sortie par défaut identique sur les 180 000 traductions. Avec `add`, 19 834 traductions changent, dont 6 610 sur l'hôte neutre.
- Test WARP `halves_round_to_nearest_even_on_the_host_in_both_forms` (dans `emit/buffer_tests.rs`). Il porte 60 306 conversions par forme (milieux, ±1 ULP, dénormaux, bord de débordement, NaN, les deux signes) et 6 000 additions `v_add_f16`, contre la référence entière de lisan. Il compile pour Windows ; il n'a pas tourné.

**En attente de la carte.** La forme `add` suppose que l'addition f32 reste une addition arrondie au plus proche pair après le compilateur d'AMD. Rien dans le DXIL ne l'autorise à faire autrement, mais seul le test GPU, lancé sur la RX 6700 XT, le constate. Deux sondes sont proposées :
- `cargo test -p larp-shader --lib halves_round_to_nearest_even_on_the_host_in_both_forms -- --nocapture` sur le PC du propriétaire : la branche « hardware » passe sur le pilote réel ;
- RGA `gfx1031` sur les trois pixel shaders les plus coûteux qui convertissent en f16, traduits avec `LARP_HALF_ROUND=bits` puis `add` : comparer le nombre d'instructions VALU de l'ISA.

## 2.4 : retenue de `v_mad_u64_u32` sur les dwords

**Porté, derrière `LARP_MAD64_CARRY=dwords`** (par défaut `i64`). Avec ce réglage, la retenue `r < c` est calculée sur les dwords, poids fort d'abord (`Lower::below_on_dwords`), et non par un seul `icmp ult` sur i64. Sans lui, le code émis est celui d'avant, à l'octet près, y compris l'ordre d'émission de la comparaison.

**Vérification.**
- Preuve z3 (`vir::smt_tests::both_forms_of_the_mad64_carry_are_validated`) sur le module traduit de `v_mad_u64_u32 v[8:9], s20, v1, v2, v[2:3]`, la forme où l'addende partage le registre du second facteur et que le compilateur d'AMD rate sur RDNA 3. Pour les 2^96 entrées, les deux dwords et la retenue stockés valent ceux de `v1 * v2 + (v3:v2)` sur 65 bits, dans les deux formes. Durées : 0,9 s et 4 s.
- `dxil.rs` : 3 328 valeurs stockées identiques à la lecture symbolique, pour chaque forme.
- Options : un programme `mad64` ajouté au corpus de `options_tests.rs` change avec le commutateur, et un processus lancé avec la variable donne les mêmes octets que la portée.
- Condensés : sortie par défaut identique sur les 180 000 traductions.
- Pas de porte du fuzzer : le générateur ne produit aucune opération 64 bits (`difftest/README.md`, « What is not covered »), et la porte échouerait faute de traduction changée.
- Test WARP `v_mad_u64_u32_matches_its_definition_in_both_forms` : 324 cas, deux placements de l'addende, trois sorties, deux formes. Il compile pour Windows ; il n'a pas tourné. WARP donnait juste dans les deux formes chez Darner.

**En attente de la carte.** Le défaut du compilateur n'est mesuré que sur une RX 7900 XT : 124 erreurs sur 324 dans la forme partagée. La sonde proposée est le test GPU ci-dessus, lancé sur la RX 6700 XT avec `--nocapture`. Il compte les erreurs par forme, appareil, addende et sortie avant d'échouer. S'il trouve des erreurs `i64` sur gfx1031 et aucune `dwords`, le réglage `dwords` doit devenir le défaut sur AMD. Comme complément, RGA `gfx1031` sur les deux DXIL montre la comparaison 64 bits émise par le pilote.

## 2.6 : numéro de lane d'un pixel shader wave32 sur une wave hôte de 64

**Porté, derrière `LARP_LANE32=1`.** Pour `v_mbcnt_lo/hi_u32_b32 v, -1, x` dans un programme wave32 dont les lanes sont celles de l'hôte (pixel, vertex), le numéro de lane est pris modulo 32 (`counts_a_wave32_lane`). Sur des waves hôte de 32, rien ne change ; les programmes wave64 et les comptes d'un masque ne sont pas touchés. L'audit demandait de rester en option tant que la taille de wave des pixel shaders sur gfx1031 n'est pas connue. Le correctif est pourtant neutre sur des waves de 32 : si RGA montre des waves de 64, il pourra passer par défaut.

**Vérification.**
- Test `difftest::a_wave32_pixel_programs_lane_number_on_host_waves_of_64`. Un pixel shader wave32 synthétique écrit son numéro de lane dans un tampon, et `dxil.rs` l'exécute.
  - Sur des waves hôte de 64, la forme par défaut reproduit le défaut : les lanes 32 à 63 écrivent toutes 32.
  - Avec `LARP_LANE32=1`, ce sont les lanes console, de 0 à 31.
  - Sur des waves de 32, les deux formes stockent la même chose.
  - Un programme wave64 se traduit à l'identique avec ou sans le commutateur.
  - Le DXIL par défaut a le condensé pris avec l'abaissement de `c5fffff2`, le commit précédent (`7189fc41…`).
- Condensés : sortie identique sur les 180 000 traductions de calcul, que le changement ne peut pas toucher.
- Pas de preuve SMT : la question porte sur la taille de wave de l'hôte, que le modèle SMT ne représente pas. Pas de test WARP non plus : `buffer_tests` ne sait pas dessiner, et la taille de wave des pixel shaders de WARP ne dit rien de celle d'AMD.

**En attente de la carte.** Sonde RGA : traduire un pixel shader du dump qui utilise `v_mbcnt` (par exemple le verre `b37565055f2f7d3b`, s'il est dans le dump du titre), puis le compiler avec `rga -s dx12 -c gfx1031 --ps <ps.dxil> --rs-bin <rootsig> --isa <ps.isa>`. L'ISA tranche : un pixel shader wave64 manipule `exec` et `vcc` en 64 bits (`s_and_saveexec_b64`, `s_mov_b64 exec`), un wave32 utilise `exec_lo` et `vcc_lo`. Si c'est wave64, le défaut visuel est réel sur la carte : on mesure `LARP_LANE32=1` sur une scène vitrée, puis on le passe par défaut.

## 2.7 : élargissement d'une jointure de descripteur et garde de portée

**Porté : la garde `Drop`.** LarpCity fait restaurer à `with_split_joins` son réglage par une garde, pour qu'une panique rattrapée ne laisse pas le thread sur le repli. Dans VIper, le même défaut touche onze portées de `lower.rs` : `with_split_joins`, `with_forced_wave32`, `with_made`, `with_local_waves`, etc. Toutes passent maintenant par une seule fonction, `with_flag`, qui restaure le drapeau au retour comme au déroulement. Ce n'est pas théorique chez VIper : `viper-lab` (`tune::eval`, `translate`) et le fuzzer (`caught`) rattrapent les paniques du traducteur et continuent de traduire sur le même thread. Sans la garde, une panique sous `with_forced_wave32` aurait fait traduire tous les programmes suivants de ce thread en formes de 32 lanes.

**Vérification.**
- Test `a_panic_inside_a_scope_leaves_the_setting_it_found`, contrôlé par mutation : il échoue quand la garde est remplacée par l'ancien motif.
- Condensés : sortie identique sur les 180 000 traductions.

**Écarté : n'élargir que dans un groupe d'une seule wave console.** La prémisse ne vaut pas dans VIper.
- `widen_after` établit déjà qu'un programme dont les waves sont celles de l'hôte ne rencontre aucune autre wave. La branche élargie est prise par une wave hôte exactement quand la wave console y entre (`s_cbranch_execz`). Un `s_barrier` du programme dans la région est donc atteint par les mêmes waves que sur la console.
- Le repli (branche par lane et `NonUniformResourceIndex`) émet ce `s_barrier` au même endroit (`lower.rs`, abaissement de `s_barrier`). Il ne retire donc pas le risque qu'il est censé retirer.
- Les tests de LarpCity ne montrent qu'un changement de forme, pas un défaut corrigé à l'exécution (preuve P0).
- Appliquer la restriction retirerait l'élargissement de `39f0e9aeb156a61c` si son groupe compte plusieurs waves console. Or c'est le seul programme de la liste par défaut, mesuré de 1,20 à 0,74 ms sur RX 7700 XT par l'auteur de lisan.

Une vérification reste à faire, sans urgence : lire la taille de groupe de `39f0e9aeb156a61c` dans le dump (`viper-lab console`), pour savoir si la question se pose seulement pour la liste par défaut.

## 2.10 : vitesse du traducteur

**Non porté. L'essentiel est déjà dans VIper sous une autre forme.** Des cinq coupes de LarpCity `dc8fb7bd` et de ses tables de BDD :
- l'élagage de `live_edges` par inclusion de conditions (`Walked`) existe : la table `seen` de `live_edges` saute une marche dont les conditions connues contiennent celles d'une marche déjà faite ;
- l'index des descripteurs par chargement (`loaded_uses`) existe : c'est `descriptor_uses`, construit une fois par `OnceCell` ;
- les tables des BDD (adressage ouvert avec étiquettes de hachage, cache `ite` qui grandit) viennent de TibixDev ;
- la réutilisation de la structure appelante au premier tour de `widen` existe sur le chemin `LANE_MASK` (`widen_after`, paramètre `first`).

Restent `Fixed` (les tables que `Lower::new` refait à chaque tentative), la forme sans sauts calculée une seule fois dans `emit_forms`, et la réutilisation par `widen` pour les règles par hachage.

**Mesure du gain possible de `Fixed`**, par instrumentation temporaire, retirée avant les commits, sur les condensés de 20 000 graines et trois hôtes :
- générateur `full` : 65 177 abaissements font 77 151 tentatives (1,18 par abaissement) ; `Lower::new` prend 6,9 s sur 52,9 s d'abaissement. Les tentatives répétées en coûtent environ 1,1 s, soit environ 2 % ;
- générateur `swarm` : 62 311 abaissements, 65 968 tentatives, 1,7 s de `Lower::new` sur 15,6 s, soit moins de 1 % pour les répétitions.

Le gain restant tient donc en quelques pour cent sur le corpus synthétique. Le refactoring touche `Lower::new` alors qu'un autre agent travaille dans `lower.rs`. Il est reporté jusqu'à ce que le dump du titre permette de mesurer : c'est sur ces programmes lourds, aux nombreuses reprises, que LarpCity a mesuré ses −27 à −34 %. Validation prévue : l'outil des condensés, plus `viper-lab translate` sur le dump avec des condensés DXIL identiques, et le banc `cargo bench -p larp-shader --features lab --bench translator`.

## 2.11 : constantes flottantes en ligne dans les opérandes 64 bits

**Porté, sans commutateur, car c'est une correction.** Les codes 240 à 248 (0,5, −0,5, 1, −1, 2, −2, 4, −4, 1/(2π)) sont lus comme des doubles dans un opérande 64 bits, entier ou flottant, comme le fait le backend AMDGPU de LLVM. La table `inline_f64` sert au lecteur vectoriel `src64`, au lecteur scalaire `half` (`s_mov_b64`, `s_cselect_b64`) et à `f64_pair`. Avant, le premier étendait les bits du flottant 32 bits par des zéros, le second par leur signe.

Pour 1/(2π), la table prend la valeur de LLVM, `0x3fc45f306dc9c882`. Calculée avec π à 80 chiffres, elle est inférieure d'un ULP au double le plus proche (`…c883`, erreur 9,8·10^−18 contre 1,8·10^−17). C'est la valeur que LLVM encode pour le matériel. `f64_pair` utilisait `…c883` ; son seul lecteur, `v_cvt_f32_f64`, donne le même f32 (`0x3e22f983`) pour les deux.

**Vérification.**
- Preuve z3 (`vir::smt_tests::float_inline_constants_in_64_bit_operands_are_doubles`) sur les modules traduits. Pour chacun des neuf codes, les deux dwords lus par `v_lshrrev_b64 v[8:9], 0, c` et par `s_mov_b64 s[20:21], c` forment le binaire64 que SMT-LIB donne du réel (`(_ to_fp 11 53) RNE`), et la constante de LLVM pour 1/(2π). `v_cmp_eq_u64 vcc, 1.0, v[1:2]` vaut vrai exactement quand `v[1:2]` est le double 1,0, pour toute entrée. Sur l'ancien code, z3 réfute dès le premier code.
- `dxil.rs` : 3 328 valeurs stockées identiques à la lecture symbolique.
- Condensés : identiques sur les 180 000 traductions, puisque le générateur ne fait pas d'opération 64 bits.
- Test WARP `float_inline_constants_read_as_doubles_in_64_bit_operands` : 36 cas. Il compile pour Windows ; il n'a pas tourné.

**Non changé.** L'oracle `difftest/console.rs` étend encore par le signe une constante flottante dans une source scalaire 64 bits. Aucun programme généré n'y passe, et cet interpréteur, écrit à la main, est monté tel quel par `vir` comme oracle indépendant. `resource.rs` laisse inconnue la valeur d'un `s_mov_b64` de constante flottante, ce qui est prudent. Les valeurs attendues viennent de LLVM, pas de la console : seule une console tranche.

## Vérifications d'ensemble

Sur `2e42987b` :
- `LARP_SMT_REQUIRED=1 cargo test -p larp-shader` : 201 tests passés, 0 échec, 10 ignorés, avec z3 (`/opt/homebrew/bin/z3`) ;
- `cargo tfast` : 127 passés ;
- `cargo test -p viper-lab` : 100 passés ;
- clippy sur `larp-shader` et `viper-lab` : aucun avertissement sur les lignes touchées ;
- vérification de types Windows (`cargo check -p larp -p viper-lab -p viper-probe -p larp-shader --tests --target x86_64-pc-windows-msvc`, avec les souches MSVC) : propre, à part les avertissements déjà connus de `larp-gpu`, `larp-hle` et `larp`.

## Ce qui n'a pas été fait

- Rien n'a été lancé en CI ni sur une carte, puisque rien n'a été poussé. Les cinq tests GPU ajoutés ou étendus passent `cargo check --target x86_64-pc-windows-msvc`. CI, WARP et RX 6700 XT restent à faire.
- La porte du fuzzer ne s'applique qu'à `LARP_HALF_ROUND` : le générateur ne fait ni pixel shader ni opération 64 bits.
- Les nouveaux commutateurs entrent dans `larp_shader::SWITCHES`, donc dans la signature d'hôte du cache. Comme l'audit le note en 2.1 c, un commutateur non posé y est haché quand même : ce commit change toutes les clés du cache de traduction, comme tout commit qui touche `larp-shader/src`.

## Tableau d'état

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Outil des condensés des graines | oui | oui | oui (180 000 traductions) | sans objet | non (pas poussé) | sans objet | non |
| 2.3 f16 en une addition (`LARP_HALF_ROUND=add`) | oui | oui | oui (interpréteurs, porte du fuzzer, condensés, balayage 2^32) | oui (z3, toutes les entrées, trois modèles de dénormaux) | non (pas poussé) | écrit, non lancé | oui : test GPU sur la RX 6700 XT, RGA du gain |
| 2.4 retenue de `v_mad_u64_u32` (`LARP_MAD64_CARRY=dwords`) | oui | oui | oui (interpréteur, options, condensés) | oui (z3, 2^96 entrées, deux formes) | non (pas poussé) | écrit, non lancé | oui : test GPU sur la RX 6700 XT |
| 2.6 lane wave32 des pixels (`LARP_LANE32=1`) | oui | oui | oui (`dxil.rs` sur des waves de 64 et de 32) | non (hors du modèle) | non (pas poussé) | sans objet | oui : RGA, taille de wave des pixel shaders sur gfx1031 |
| 2.7 garde des portées de l'abaissement | oui | oui | oui (test, mutation, condensés) | sans objet | non (pas poussé) | sans objet | non |
| 2.7 élargissement limité aux groupes d'une wave | oui | écarté | sans objet | sans objet | sans objet | sans objet | taille de groupe de `39f0e9aeb156a61c` dans le dump |
| 2.10 vitesse du traducteur | oui | non (déjà présent en partie, reste reporté) | mesure du gain restant : environ 2 % | sans objet | sans objet | sans objet | mesure sur le dump du titre |
| 2.11 constantes 64 bits | oui | oui | oui (interpréteur, condensés, mutation) | oui (z3, neuf codes, comparaison avec 1,0) | non (pas poussé) | écrit, non lancé | non (valeurs de LLVM, pas de la console) |
