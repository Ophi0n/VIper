# Oracles indépendants pour VIper-Verify

Nuit du 9 au 10 décembre 2026, branche `viper/verify-oracles` (depuis `viper/autolab`). Ce document dit ce que chaque oracle branché cette nuit vérifie, où il tourne, ce qu'il a trouvé, et ce qu'il reste à faire. Il prolonge `references-isa.md` (branche `viper/night`), qui a choisi les références ; ici on les fait tourner contre VIper. Tout le code est hors de `crates/larp-shader/src` (règle du cache de shaders) : `crates/larp-shader/vir/oracle/` (tests et données, montés comme le reste de `vir`), `scripts/oracles/`, `.github/workflows/oracles.yml`, `docs/viper/nuit/desaccords/`.

Aucun binaire n'a été téléchargé ni exécuté sur le Mac. Les sources et données lues viennent de `ROCm/rocm-systems@097bd950` (XML MR-ISA et rocjitsu, MIT) et de `llvm-project@5c0da789` (tests du désassembleur, Apache-2.0 avec exception LLVM), copiés dans le bloc-notes de la nuit. `llvm-mc` et la construction de rj-arith ne tournent qu'en CI Linux.

## 1. Résumé

1. **Vecteurs matériels rocjitsu.** 326 vecteurs déclarés capturés sur RX 6800 XT (gfx1030, 92) et RX 5700 XT (gfx1010, 234), pour les opcodes que VIper traduit, sont dans `vir/oracle/rocjitsu.toml` avec leur source, leur MODE et leurs modificateurs. Sur les vecteurs que la traduction sait exécuter, elle s'accorde 99 fois et diffère 148 fois (état de `viper/night` après la fusion, 2.6). Sur gfx1030, **32 des 37 vecteurs exécutables diffèrent** : OMOD (porte et ordre), signe des zéros dans `v_med3`, clamp d'un NaN avec DX10_CLAMP clair, deux réglages de MODE hors modèle ; les 5 accords sont des clamps avec DX10_CLAMP posé et un FRACT dont OMOD s'applique. Chaque écart a une cause au registre ; celui d'OMOD sous le MODE du titre est gardé comme test connu.
2. **Contre-décodage.** Le décodeur et le XML d'AMD ne se contredisent sur un nom qu'aux trois créneaux T3/C4 (VOP2 6, VOP3 0x106, 0x140). Sur les 31 843 vecteurs des tests du désassembleur LLVM pour GFX10, le décodeur s'accorde 31 637 fois après normalisation ; les 206 écarts restants sont expliqués et listés. Le premier passage de `llvm-mc-18` en CI (run archived) a donné 2 909 accords sur 3 212 encodages et 150 écarts non listés, triés en 3.4 : 107 viennent du générateur du corpus (corrigé), 23 de limites de LLVM 18, 2 d'écritures différentes, 2 d'un champ fantôme sans effet, et 16 d'un vrai défaut du décodeur (`image_sample_*_g16`), plus un second défaut qu'ils ont fait voir (attribut `attr63.w` pris pour un littéral) ; les deux sont gardés comme tests connus.
3. **rj-arith.** Construit seul et exécuté en CI au premier essai (run archived). Contre l'interpréteur dérivé, sur 39 072 cas : les conversions entières s'accordent toutes, l'arithmétique s'accorde hors NaN, et les écarts tombent tous dans des questions du registre (4.3), dont une nouvelle, `nan-priorite`.
4. **Registre.** Quinze questions ouvertes, un fichier TOML chacune sous `docs/viper/nuit/desaccords/`, plus `racines.toml`. Un test vérifie qu'elles se lisent et disent tout ce qu'elles doivent.

## 2. Vecteurs matériels de rocjitsu

### 2.1 Ce qui a été porté

Un relevé exhaustif des tests de rocjitsu a cherché chaque vecteur que la source déclare capturé sur gfx1030 ou gfx1010 (810 au total, dont DOT2 et `ds_cmpst`, que VIper ne traduit pas). Les 326 qui portent sur un opcode traduit par VIper sont dans `rocjitsu.toml`, chacun avec : identifiant, appareil, fichier et ligne, nature de la preuve (`capture` : 289 ; `inferred` : 37, quand seul le nom du test ou un commentaire voisin parle de matériel), citation, opcode, forme (VOP3, VOP2, SDWA, DPP16, VINTRP), MODE (arrondi, dénormaux f32 et f16, IEEE, DX10_CLAMP, FP16_OVFL, valeur brute de MODE quand elle est connue), modificateurs, opérandes dans l'ordre de l'instruction, résultat attendu. Une liste de valeurs de MODE signifie que le test affirme le même résultat pour chacune. L'en-tête du fichier porte la licence MIT de rocjitsu.

Familles : MAD/MAC legacy et non legacy et MADAK de RDNA 1 (136), interpolation (116), OMOD sur `v_mul_f16`/`v_add_f16` (22), conversions avec clamp ou OMOD (15), LDEXP/FRACT f16 en SDWA (9), `v_med3_f32`/`f16` et zéros signés (20), comparaisons DPP16 (8).

Les captures brutes ne sont pas publiées : ce sont les valeurs que les tests de rocjitsu affirment. Plusieurs corpus annoncés n'ont que quelques lignes publiées (listés au rapport du relevé et en 2.5).

### 2.2 Comment c'est vérifié

`vir/oracle/hardware.rs` construit pour chaque vecteur le code console sur les registres du harnais de `vir` (sources dans `v1` à `v3`, ancien contenu de la destination écrit dans `v8`, résultat dans `v8`, masque d'une comparaison relu lane par lane), puis le fait lire par trois lectures indépendantes :

- l'interpréteur dérivé de la table (`vir/interp.rs`) ;
- l'interpréteur console écrit à la main (`difftest/console.rs`) ;
- la traduction, exécutée par l'interpréteur DXIL sous le modèle d'hôte de l'appareil capturé (AMD RDNA 2 pour gfx1030, AMD sans RDNA 2 pour gfx1010).

Chaque vecteur MAD sans modificateur est aussi rejoué sous sa forme MAC (`v_mac_f32`, `v_mac_legacy_f32`) : rocjitsu calibre MAC et MAD de gfx1010 comme une seule fonction, et la table de `vir` ne décrit que les formes MAC. 377 exécutions au total.

Le test épingle les écarts : `rocjitsu_findings.toml` liste chaque (vecteur, lecture) qui diffère avec sa cause, une question du registre ou un réglage `mode-` que le titre n'utilise pas. Un écart nouveau fait échouer le test, un écart qui disparaît aussi, jusqu'à ce que le fichier dise pourquoi. Aucune spécification n'a été modifiée pour s'accorder à un vecteur. Tourne sur le Mac et dans le job Linux de `ci.yml` (`cargo test -p larp-shader`).

### 2.3 Résultats

| Lecture | Accord | Écart | Non exécuté |
|---|---:|---:|---:|
| Interpréteur dérivé | 54 | 34 | 289 |
| Interpréteur console | 24 | 24 | 329 |
| Traduction (interpréteur DXIL) | 99 | 148 | 130 |

L'interpréteur dérivé couvre les formes MAC et, depuis la table étendue, `v_mad_legacy_f32` sans modificateur ; il refuse tout modificateur. La console couvre `v_mad_f32` et `v_mac_f32` sans modificateur. La traduction n'exécute pas l'interpolation (116 : elle devient l'interpolation d'attributs de l'hôte, `io.rs`) et refuse `v_ldexp_f16` (6) et les comparaisons DPP (8).

Écarts par cause (vecteur et lecture comptés une fois par vecteur) :

| Cause | gfx1030 | gfx1010 | Lecture |
|---|---:|---:|---|
| `omod` : OMOD appliqué alors que le matériel l'ignore (IEEE = 1 ou dénormaux de sortie gardés) | 13 | 23 | traduction |
| `dx10-clamp` : clamp rend 0 pour un NaN, le matériel le garde avec DX10_CLAMP clair | 2 | 4 | traduction |
| `omod-ordre` : OMOD appliqué avant l'arrondi au format du résultat | 5 | 2 | traduction |
| `med3-zeros` : minimum de zéros de signes opposés laissé à l'hôte | 10 | 10 | traduction (`host`) |
| `snan-ieee0` : sNaN rendu silencieux avec IEEE = 0 | | 19 | les trois |
| `denormaux-f32` : dénormaux gardés, vidés sur le matériel | | 18 | les trois |
| `nan-defaut` : 0x7FC00000 au lieu de 0xFFC00000 | | 4 | les trois |
| `omod-zero` : -0 gardé sous OMOD | | 4 | traduction |
| `neg-nan` : NEG ne retourne pas le signe d'un NaN | | 4 | traduction |
| `C2` : dénormal × sNaN, produit legacy | | 2 | dérivé, traduction |
| `mode-arrondi`, `mode-fp16-ovfl`, `mode-denormaux-f16` : MODE hors modèle | 4 | 24 | |

Lecture. Sur RDNA 2, presque tout ce que la traduction sait exécuter diffère, et la cause dominante est OMOD : la traduction l'applique toujours, avant l'arrondi au format du résultat, et garde -0 ; les captures gfx1030 montrent qu'il est ignoré dès que IEEE = 1 ou que les dénormaux de sortie du type sont gardés, et qu'il suit l'arrondi. Sous le MODE du titre (FLOAT_MODE 0xC0 : f32 vidés, f16 et f64 gardés), RDNA 2 ignorerait donc OMOD sur tout résultat f16 ou f64. Les vecteurs RDNA 1 confirment les écarts NaN déjà relevés par `references-isa.md` (NaN par défaut négatif, sNaN conservé avec IEEE = 0, signe d'un NaN sous NEG) et donnent un témoin du test du zéro après mise à zéro (`mad1010-017`), sur l'opcode voisin et avec une mise à zéro inconditionnelle. Les vecteurs `mad1010-001` et `-002` (produit arrondi puis somme) s'accordent avec la traduction de `v_mad_legacy_f32` : VIper suit bien la lecture GFX10.1 de ce créneau, celle que T3/C4 met en cause pour GFX10.3.

### 2.4 Ce que l'oracle ne peut pas dire

Les vecteurs sont ceux que rocjitsu affirme, pas les captures ; 37 n'ont qu'une preuve inférée. Les vecteurs gfx1010 ne valent que pour RDNA 1 et ne tranchent rien pour RDNA 2. L'interpréteur DXIL n'est pas la carte hôte : la traduction y garde les dénormaux et laisse à l'hôte ce que DXIL ne fixe pas. Aucun vecteur RDNA 2 ne porte sur `v_mul_legacy_f32`, `v_fma_legacy_f32` ni `v_min/max_f32`.

### 2.5 Captures déclarées sans données

Relevées par l'extraction, inutilisables faute de valeurs : la règle « RDNA1-3 prend src0 quand les deux sources sont NaN » (`tests/legacy_minmax_test.cpp:681`, construite depuis la règle) ; les sondes qui n'ont enregistré que le statut (`rj_arith_bridge_test.cpp:22720-22782`) ; le témoin ABS de l'ADD DPP sur RX 6800 XT (`COVERAGE.md:265`) ; les corpus d'interpolation (2 621 440 mots par GPU), DOT2 (84 MODE), MAD SDWA et conversions (2 048 lanes par MODE), dont quelques lignes seulement sont publiées ; NEG_B sur gfx1030 annoncé sans ligne (`interp_gfx10_test.cpp:560`).

### 2.6 Après la fusion dans `viper/night`

La fusion avec la validation de traduction étendue (table `vir` de 107 à 210 entrées), les corrections du décodeur et les portages du traducteur a rendu exécutables des lectures qui ne l'étaient pas. Le test épinglé a montré 19 écarts nouveaux, aucun ne disparaissant. Tous sont expliqués et inscrits dans `rocjitsu_findings.toml` (branche `viper/verify-oracles-2`) :

- `mad1010-004`, `-006`, `-030`, `-032` (`denormaux-f32`), `-017` (`C2`), `-020`, `-025` (`snan-ieee0`), `-045`, `-046`, `-053`, `-054` (`mode-arrondi`), lecture dérivée : la table décrit maintenant `v_mad_legacy_f32` (produit arrondi puis somme, la lecture GFX10.1, que ces captures RDNA 1 confirment) ; l'interpréteur dérivé lit donc la forme VOP3 et donne exactement ce qu'il donnait déjà pour la forme MAC, épinglée avec la même cause. Rien de propre à RDNA 1 contre RDNA 2 ici : les écarts tiennent au MODE que l'interpréteur ne modélise pas (mise à zéro inconditionnelle du MAD de gfx1010, arrondis dirigés, sNaN).
- `mad1010-123`, `-124`, `-128`, `-129` et `cvt1030-001`, `-003` (`dx10-clamp`), traduction : l'interpréteur DXIL exécute maintenant Saturate. Avec DX10_CLAMP clair, le matériel laisse passer le NaN par clamp ; la traduction (Saturate) le rend 0. Les vecteurs qui posent DX10_CLAMP s'accordent (`mad1010-120`, `-125`, `cvt1030-002`, `-004`). Nouvelle question au registre : le titre pose-t-il ce bit (RSRC1, que VIper ne lit pas) ?
- `sdwa1030-005` (IEEE = 1) et `sdwa1030-006` (dénormaux f16 de sortie gardés) (`omod`), traduction : l'interpréteur DXIL exécute maintenant Frc ; la traduction applique OMOD que le matériel ignore. `sdwa1030-004`, où OMOD s'applique, s'accorde.

Défaut du traducteur confirmé : sous le FLOAT_MODE 0xC0 du titre, RDNA 2 ignore OMOD sur un résultat f16 quel que soit IEEE, et la traduction l'applique (avant l'arrondi). Gardé comme test connu, `#[ignore]` avec le contre-exemple selon la règle de `difftest/mod.rs` : `vir::oracle::hardware::omod_on_an_f16_result_under_the_titles_float_mode` (`f16omod-015`, `-017`, `-019`, `-021`, `sdwa1030-006`), qui échouait alors.

### 2.7 Après la correction d'OMOD (`viper/night`, 5c4e73ec)

La traduction suit maintenant la porte du guide sous le MODE du titre (FLOAT_MODE 0xC0, IEEE pris clair) : résultat f32 mis à l'échelle après son arrondi, un zéro rendu +0 ; résultat f16 laissé tel quel (`LARP_OMOD=always` rend l'ancienne règle). Traduction : 118 accords, 129 écarts, 130 non exécutés. Le test `omod_on_an_f16_result_under_the_titles_float_mode` passe et n'est plus ignoré. 23 écarts sont résolus (`f16omod-001` à `-004` et `-013` à `-022`, `cvt1030-009`, `-013`, `cvtu16-001`, `mad1010-058`, `-069`, `-080`, `-135`, `sdwa1030-005`, `-006`). Quatre écarts nouveaux, aucun défaut :

- `mad1010-064`, `-075`, `-085` (gfx1010, IEEE = 1, `(-0) × 1 + (-0)` avec OMOD) : le matériel ignore OMOD et garde -0 ; la traduction, qui prend IEEE clair, rend +0. Auparavant le -0 conservé par l'ancienne règle s'accordait par hasard. Cause `omod` (hypothèse IEEE clair).
- `sdwa1030-004` (gfx1030, `v_fract_f16` SDWA `mul:2`, MODE 0 : f16 vidés, IEEE clair) : le matériel applique OMOD, puisque les dénormaux f16 de sortie sont vidés ; la traduction suit le MODE du titre, qui les garde, et ne l'applique pas. Ni la règle, ni SDWA (`sdwa1030-005`, `-006` s'accordent), ni le bit IEEE (clair des deux côtés) ne sont en cause : c'est un MODE que le titre n'utilise pas (`mode-denormaux-f16`).

Trois causes ont été reprises : `cvt1030-007` et `-011` (f16 vidés) passent de `omod-ordre`/`omod` à `mode-denormaux-f16`, `cvt1030-008` à `denormaux-f32` (le matériel vide avant l'arrondi un résultat f32 trop petit, puis le met à l'échelle ; la traduction l'arrondit au plus petit normal).

## 3. Contre-décodage

### 3.1 Le décodeur contre le XML d'AMD (Mac et CI)

`scripts/oracles/mrisa_opcodes.py` lit `amdgpu_isa_rdna2.xml` et écrit `vir/oracle/rdna2_opcodes.tsv` (1 465 lignes : encodage, opcode, nom, formes littéral, SDWA, DPP8, DPP16, VOP3B, NSA, et opérandes de la forme de base ; notice MIT en tête). Le test `the_decoder_names_what_the_xml_names_but_the_known_differences` compare les noms du décodeur à ceux du XML pour chaque (encodage, opcode) de l'un ou de l'autre, formes VOP3 des opcodes VOP1, VOP2 et VOPC comprises :

- **3 noms différents**, exactement VOP2 6, VOP3 0x106 et VOP3 0x140 (T3/C4) ;
- **120 opcodes du décodeur absents du XML** : GFX10.1 seulement (`v_mac_f32`, `v_mad_f32`, `v_madmk/madak_f32`, `s_wait_idle`, `s_atc_probe`, chargements scratch SMEM), stores et atomiques SMEM, `ds_*_src2`, `v_mul_lo_i32`, `s_mov_fed_b32` (trous connus du XML), et formes VOP3 d'opcodes qui n'existent qu'en VOP2 ou VOP1 (le décodeur mappe toute la plage sans vérifier) ;
- **31 opcodes du XML que le décodeur ne nomme pas** : images `*_by2/_by4/_pck2/_pck4`, `image_gather4h(_pck)`, `image_gather8h_pck`, les `image_sample_*cd*_g16` de GFX10.3, les formes VOP3 de `v_interp_p1/p2/mov_f32`, et `v_dot8_i32_i4`.

Chaque écart est expliqué dans `vir/oracle/llvm_known.toml` ; le test échoue sur tout écart non listé.

### 3.2 Le décodeur contre les tests du désassembleur LLVM (Mac)

Le juge (`canonical`, `judge`) met le texte du décodeur et celui de LLVM dans une seule écriture : suffixes `_e32/_e64/_sdwa/_dpp` retirés, nombres en décimal, `abs(x)` en `|x|`, `lit(x)` en `x`, registres matériels et messages par leur numéro, modificateurs par défaut retirés, modificateurs comparés comme un ensemble, `op_sel` et modificateurs empaquetés reconstruits depuis les champs du décodeur, cible de branchement non comparée, littéral 16 bits comparé sur ses 16 bits. Il a été calibré sur les tests de `llvm/test/MC/Disassembler/AMDGPU/gfx10*.txt` (test ignoré `llvm_tests_agree_with_the_decoder`, `LLVM_DISASM_TESTS` pointant vers une copie) :

| Verdict | Vecteurs |
|---|---:|
| accord | 31 637 |
| opérandes différents | 190 |
| nom différent | 6 (T3/C4, `gfx1030_new.txt`) |
| le décodeur ne sait pas | 10 |

Les écarts d'opérandes réels : le décodeur lit la valeur GWS de `ds_gws_init/sema_br/barrier` dans DATA0 alors que le XML (champ ADDR) et LLVM la lisent dans ADDR ; il donne une adresse VGPR à `global_load/store_dword_addtid` et une destination aux chargements globaux avec `lds` ; il dimensionne la donnée de `image_atomic_cmpswap` par le seul `dmask` (LLVM : source et valeur comparée) ; il compte un VGPR de plus pour `lwe` seul (LLVM ne le compte qu'avec `tfe` : à vérifier dans le guide) ; il ne nomme pas la cible d'export 16 (`pos4`) ; `s_atc_probe` (GFX10.1) lit une sonde comme un SGPR. Le reste tient aux immédiats invalides de `s_sendmsg`, que LLVM imprime bruts. Ceux que le corpus de 3.3 peut rencontrer sont dans `llvm_known.toml`. Aucun de ces écarts ne touche une instruction arithmétique.

### 3.3 Le décodeur contre `llvm-mc-18` (CI Linux)

Le corpus (`corpus()`, 3 212 encodages) couvre chaque opcode du décodeur et du XML : forme simple avec des opérandes représentatifs choisis d'après les types d'opérandes du XML (VGPR, SGPR, `exec` des `v_cmpx`, attribut, paramètre), plus littéral, `neg` sur une source flottante, `clamp` et `mul:2`, SDWA (sélections non triviales), DPP16 (`quad_perm:[1,0,3,2]`) et DPP8 selon les formes que le XML déclare. Le test ignoré `llvm_mc_agrees_with_the_decoder` passe chaque encodage à `llvm-mc-18 -triple=amdgcn -mcpu=gfx1030 -disassemble -show-encoding` (un processus par encodage, en parallèle), classe chaque réponse (accord, nom, opérandes, le décodeur ne sait pas, LLVM ne sait pas, aucun des deux), écrit le rapport dans `VIPER_ORACLE_REPORT` et **échoue sur toute différence que `llvm_known.toml` n'explique pas**. Le job `llvm-decoder` de `.github/workflows/oracles.yml` (déclenché à la main et par un push sur `viper/night` ou `viper/verify-*`, indépendant de `ci.yml`) installe `llvm-18` sur `ubuntu-latest` (depuis apt.llvm.org si l'image ne l'a plus), écrit le corpus, lance la comparaison et dépose le dossier en artefact `llvm-mc-report`. Le fichier YAML est validé par `actionlint`.

### 3.4 Premier passage en CI (run archived, commit 217f4431)

3 212 encodages : 2 909 accords, 263 que LLVM refuse, 10 noms (T3/C4), 30 écarts d'opérandes ; 150 écarts absents de `llvm_known.toml`, triés ainsi (branche `viper/verify-oracles-3`) :

| Classe | Écarts | Suite donnée |
|---|---:|---|
| Encodage impossible produit par le générateur | 107 | générateur corrigé : `saddr` à `off` pour FLAT (54), champ d'échantillonneur seulement pour les opcodes qui en ont un et champs fixes des rayons BVH (30), GDS pour GWS et `ds_ordered_count`, pas de décalage pour `ds_nop` (8), littéral seulement où le type d'opérande du XML l'admet, jamais sur un attribut (12), `buffer_gl0/gl1_inv` sans champ (2), pas d'OMOD sur `v_cvt_pk_u8_f32` (1) ; corpus ramené à 3 196 encodages |
| Limite de LLVM 18 pour gfx1030 | 23 | `llvm_known.toml` : images `*_by2/_by4/_pck2/_pck4`, `image_gather4h_pck`, `image_gather8h_pck` (18), `buffer_*_format_d16_hi_x` (2), `v_pk_fmac_f16` en DPP (2 ; le XML et les errata de Mesa disent qu'il existe), `v_readfirstlane_b32` en VOP3 (1) |
| Écriture différente du même champ | 2 | `llvm_known.toml` : motif de `ds_swizzle_b32`, compteurs de `s_waitcnt_depctr` |
| Champ fantôme sans effet | 2 | `llvm_known.toml` : `s_memtime`/`s_memrealtime` reçoivent une base et un décalage que l'IR ne lit pas |
| Défaut du décodeur | 16 | `image_sample_*d*_g16` et `*cd*_g16` : les dérivées 16 bits comptées une par dword au lieu de deux (2D : `v[8:13]` pour `v[8:11]`), donc deux ou trois VGPR d'adresse de trop ; test connu `llvm::image_sample_g16_derivatives_are_packed` |

Les 6 littéraux sur un attribut ont fait voir un second défaut du décodeur : dans une interpolation VOP3, le champ d'attribut 0xFF (`attr63.w`) est pris pour un littéral et le décodeur lit un troisième mot ; test connu `llvm::a_vop3_interpolation_from_attr63_w_has_no_literal`. Les deux tests sont `#[ignore]` avec le contre-exemple et échouent aujourd'hui ; le décodeur est hors de ce chantier. Les entrées de `llvm_known.toml` rendues caduques par les corrections du décodeur (noms ajoutés, GWS lu dans ADDR) sont retirées. Sur les tests de LLVM principal, le décodeur de `viper/night` s'accorde maintenant 31 668 fois sur 31 843. Le prochain passage dira si les corrections du générateur suffisent : les encodages corrigés n'ont pas pu être soumis à `llvm-mc` sur le Mac.

## 4. rj-arith

### 4.1 Faisabilité, d'après les sources

`lib/arith/CMakeLists.txt` et `lib/arith/src/CMakeLists.txt` ne dépendent que de `rj_cpu` (`lib/cpu`), de `cmake/rj_configure_target.cmake` (qui inclut `rj_add_test_path.cmake`), de `lib/arith/src/x86_64.cmake` et de libm ; aucun en-tête hors de `lib/arith` et `lib/cpu` n'est inclus (vérifié par recherche des `#include`). `rj_configure_target(... WARNINGS)` ajoute `-Wall -Wextra -Wpedantic -Werror` : un avertissement d'un GCC plus récent que celui d'AMD suffit à casser la construction, c'est le risque principal. Les dorsaux AVX2/AVX-512 exigent `-march=x86-64-v3/v4`, que GCC 11+ connaît. Le CMake de tête de rocjitsu, qu'on ne reprend pas (il exige les en-têtes runtime de ROCm), fixe C++20, PIC, `-fno-exceptions` et `-Wno-uninitialized` pour GCC 14+ : `scripts/oracles/rj_arith/CMakeLists.txt` recopie ces réglages.

### 4.2 Ce qui est écrit

- `scripts/oracles/rj_arith/build.sh <dossier> [<cas> <résultats>]` : extraction partielle de `ROCm/rocm-systems@097bd950` (`emulation/rocjitsu/{cmake,lib/cpu,lib/arith}` et la licence), configuration et construction de `rj_oracle`, puis exécution sur les cas. Vérifié par `bash -n` et `shellcheck`, exécuté en CI (4.3).
- `scripts/oracles/rj_arith/rj_oracle.cpp` : lit `<opcode> <ieee> <a> <b> <c> <viper>` et ajoute le résultat et le statut de rj-arith (Wave32, EXEC plein, arrondi au plus près, dénormaux gardés, sémantique `bit_exact_best_effort`). Les points d'entrée sont ceux qu'appelle l'exécuteur rdna2 généré de rocjitsu (`generated/rdna2/vop{1,2,3}_exec.cpp`) : `rj_arith_v_add/sub/mul/min/max_f32_w32`, `rj_arith_v_mul_legacy_f32_w32`, `rj_arith_v_fma_f32_w32`, `rj_arith_v_cvt_*_w32_gfx10`, et pour VOP2 6 (`v_mac_legacy_f32` chez VIper) `rj_arith_v_fma_dx9_zero_f32_w32`, comme rocjitsu route `V_FMAC_LEGACY_F32`.
- `vir/oracle/arith.rs` : `write_the_rj_arith_cases` écrit, pour 15 opcodes communs, les valeurs spéciales du harnais et 256 tirages, avec le résultat de l'interpréteur dérivé (39 072 lignes, IEEE 0 et 1) ; `rj_arith_against_the_derived_interpreter` relit la sortie du harnais, compte par opcode et par IEEE les accords et les écarts (NaN contre NaN, demi-mot haut, valeur) et échoue seulement s'il manque un opcode ou si rj-arith refuse un cas. Pas d'appel FFI depuis Rust.
- Job `rj-arith` de `oracles.yml`, qui enchaîne les trois et dépose `rj-arith-report`.

### 4.3 Premier passage en CI (run archived)

rj-arith s'est construit sans erreur avec le GCC d'`ubuntu-latest` et le job a réussi : aucun cas refusé. Sur les 39 072 cas (15 opcodes, IEEE 0 et 1), comparés à l'interpréteur dérivé :

- **Accord complet** : `v_cvt_f32_i32`, `v_cvt_f32_u32`, `v_cvt_i32_f32`, `v_cvt_u32_f32` (saturation et NaN compris), `v_cvt_f32_f16` avec IEEE = 0.
- **`v_cvt_f16_f32`** : le demi-mot bas s'accorde dans les 560 cas ; le demi-mot haut différait parce que le harnais appelait le point d'entrée sans le placement de l'exécuteur rdna2 de rocjitsu, qui n'écrit que les deux octets bas (`destination_bytes 0x3`). Harnais corrigé ; rocjitsu et VIper gardent tous deux la moitié haute.
- **sNaN avec IEEE = 0** (`snan-ieee0`) : rj-arith le rend tel quel, VIper silencieux (`v_add` 45, `v_sub` 45, `v_mul` 45, `v_fma`/`v_fmac` 656, `v_mac_legacy` 624). Avec IEEE = 1, `v_cvt_f32_f16` de rj-arith rend un sNaN f16 silencieux et celui de VIper non (6) : l'interpréteur dérivé lit IEEE = 0 pour cette conversion et IEEE = 1 pour son arithmétique.
- **NaN par défaut** (`nan-defaut`) : 0xFFC00000 chez rj-arith (`0 × inf`, `inf - inf` : 2 à 40 cas par opcode).
- **Signe d'un NaN** (`neg-nan`) : `v_sub_f32` de rj-arith calcule a + (-b) et retourne le signe d'un NaN en b (76 et 95 cas).
- **Priorité entre NaN** (nouvelle question `nan-priorite`) : `v_fma_f32(0, inf, sNaN)` rend le NaN par défaut chez rj-arith, comme la capture RX 6800 XT `interp1030-012`, le NaN de C chez VIper (8 cas) ; le produit legacy hérité rend le NaN de src1 (18 cas) ; `v_min/max_f32` rendent src0 de deux NaN (`minmax-deux-nan`, 10 à 14 cas).
- **`v_min/max_f32` avec IEEE = 1** : rj-arith rend un sNaN silencieux, VIper l'autre source (40 cas) ; attendu, la table décrit IEEE clair.
- **`v_mac_legacy_f32` (VOP2 6, routé en `V_FMAC_LEGACY_F32`)** : 1 041 cas par valeur d'IEEE diffèrent par la mise à zéro obligatoire des formes DX9, 6 entre valeurs normales d'un ULP (un arrondi contre deux) : T3/C4 et `denormaux-f32` en chiffres, modèle contre modèle.

Aucun écart ne tient à un défaut propre de l'interpréteur dérivé hors des questions déjà ouvertes, sinon l'incohérence IEEE entre sa conversion et son arithmétique, inscrite à `snan-ieee0`.

## 5. Registre des désaccords

`docs/viper/nuit/desaccords/` : un fichier par question, avec la question, les lectures en concurrence, chaque source (racine, nature de la preuve parmi document, généré du document, modèle de compilateur, émulateur, capture matérielle avec l'appareil, lieu exact, lecture soutenue), l'indépendance des sources entre elles, la sonde qui trancherait sur la RX 6700 XT (D3D12, D3D12 avec AGS, ou HIP seulement, avec la raison), le choix actuel de VIper, son lieu et son risque, et le cas échéant la correction proposée et les vecteurs qui la fondent. `racines.toml` décrit les racines (R1 documentation AMD, R2 LLVM, R3 rocjitsu hérité, R4 Mesa, H-gfx1010, H-gfx1030, H-gfx1031, Z, V) et ce dont chacune dérive.

| Question | État | Tranchée par |
|---|---|---|
| `C1` produit legacy, résultat +0 | convergente | HIP |
| `C2` test du zéro après mise à zéro | ouverte | HIP |
| `T3-C4` VOP2 6 / VOP3 0x106 / 0x140 fusionnés sur GFX10.3 | convergente (gfx103x) | HIP pour gfx103x ; la console reste inaccessible |
| `fma-legacy-forme` +0 + C ou C | convergente | HIP |
| `nan-defaut` 0xFFC00000 | ouverte | D3D12 |
| `snan-ieee0` sNaN conservé avec IEEE = 0 | ouverte | HIP |
| `minmax-deux-nan` src0 ou src1 | ouverte | D3D12 (avec la liste RGA) |
| `med3-zeros` -0 sous +0 | ouverte | D3D12 + AGS |
| `omod` porte IEEE et dénormaux de sortie | ouverte | HIP |
| `omod-ordre` OMOD après l'arrondi | ouverte | HIP |
| `omod-zero` -0 rendu +0 | convergente | HIP |
| `neg-nan` NEG retourne le signe d'un NaN | convergente | HIP |
| `denormaux-f32` mise à zéro f32 du titre | convergente | D3D12 |
| `dx10-clamp` clamp d'un NaN, bit DX10_CLAMP du titre | ouverte | D3D12 pour la carte ; recensement de RSRC1 pour le titre |
| `nan-priorite` quel NaN sort de plusieurs NaN ou d'un produit invalide | ouverte | HIP |

Le test `every_question_of_the_register_says_what_it_must` vérifie chaque fichier (champs requis, racines connues, nature dans la liste, appareil présent si et seulement si capture, lecture nommée ou « muet », sonde sur la RX 6700 XT, voie parmi les quatre, vecteurs présents dans `rocjitsu.toml`) ; `every_finding_has_a_cause_the_register_knows` relie chaque écart des vecteurs à une question.

## 6. Corrections de spécification proposées

Pour l'agent qui tient `vir/table.rs` et `spec.rs` (aucune n'a été faite ici). Chaque correction garde l'autre lecture en hypothèse nommée tant que la RX 6700 XT n'a pas tranché.

1. **OMOD dans la spécification** (`omod`, `omod-ordre`, `omod-zero`). Décrire OMOD dans `spec.rs` : appliqué seulement si IEEE = 0 et dénormaux de sortie du type du résultat vidés, après l'arrondi au format du résultat, -0 rendu +0, puis mise à zéro de sortie. Vecteurs gfx1030 : `cvt1030-007` à `-014`, `cvtu16-001`, `f16omod-001`, `-003`, `-013` à `-022` (impairs), `sdwa1030-001` à `-009` ; gfx1010 pour -0 : `mad1010-058`, `-069`, `-080`. Conséquence pour la traduction (hors chantier) : ne pas émettre OMOD sur un résultat f16 ou f64 sous FLOAT_MODE 0xC0.
2. **NaN par défaut** (`nan-defaut`) : 0xFFC0_0000 au lieu de 0x7FC0_0000 dans `spec.rs` et `interp.rs`. Vecteurs : `mad1010-007`, `-024` (gfx1010), `interp1030-007` (gfx1030, interpolation).
3. **sNaN avec IEEE = 0** (`snan-ieee0`) : hypothèse `SnanIeee0::{PassThrough, Quiet}`, PassThrough pour IEEE = 0. Vecteurs : `mad1010-009`, `-012`, `-015`, `-018`, `-020`, `-025`, `-059` (gfx1010), `interp1030-014` (gfx1030). Lire IEEE dans RSRC1 du titre avant d'en faire la politique.
4. **NEG et ABS sur le bit de signe** (`neg-nan`) : vecteurs `mad1010-116` à `-119` ; `dot2_test.cpp:402-405` pour gfx1030.
5. **Mode titre dans l'interpréteur** (`denormaux-f32`, `C2`) : un mode « entrées et sorties f32 vidées, f16/f64 gardés » à côté du mode IEEE, comme `smt_expr::Mode::TITLE`, et le test du zéro après mise à zéro sous ce mode. Vecteurs : `interp1030-004`/`-005` (gfx1030, mise à zéro selon MODE), `mad1010-017` (gfx1010, C2).
6. **T3/C4** : décrire VOP2 6, VOP3 0x106 et 0x140 comme produit legacy puis `Tri::Fma` derrière `LegacyFma::{Fused, SeparatelyRounded}` ; `mad1010-001`/`-002` prouvent seulement la lecture GFX10.1.
7. **`v_med3_f32`** (`med3-zeros`) : l'ajouter à la table avec l'ordre -0 < +0. Vecteurs : `med3-002`, `-006`, `-010`, `-014`, `-018` (gfx1030).

## 7. Tableau d'état

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Vecteurs rocjitsu contre les trois lectures | oui | oui | oui (377 exécutions sur `viper/night`, écarts épinglés, défaut OMOD en test connu) | non | non (job Linux de `ci.yml`, branche non poussée) | non (interpréteur DXIL, pas WARP) | oui : sondes RX 6700 XT du registre |
| Noms du décodeur contre le XML RDNA 2 | oui | oui | oui | sans objet | non (même job) | sans objet | non |
| Décodeur contre les tests LLVM (calibration du juge) | oui | oui | oui (31 637 / 31 843) | sans objet | non (demande une copie des tests) | sans objet | non |
| Décodeur contre `llvm-mc-18` | oui | oui | en partie (corpus et juge, pas `llvm-mc`) | sans objet | lancé une fois (run archived) : 150 écarts triés, corpus corrigé, nouveau passage à faire | sans objet | non |
| rj-arith contre l'interpréteur dérivé | oui | oui (script, harnais, échange) | en partie (fichiers d'échange seulement) | non | oui (run archived : construit, exécuté, écarts classés) | sans objet | non |
| Registre des désaccords et vérificateur | oui | oui (15 questions) | oui | sans objet | non (job Linux de `ci.yml`) | sans objet | oui, pour chaque question ouverte |

## 8. Ce qui n'est pas fait

- Le job `llvm-decoder` n'a pas retourné depuis la correction du générateur : les 107 encodages corrigés et les 23 limites de LLVM 18 inscrites restent à confirmer au prochain passage.
- Les deux défauts du décodeur (`_g16`, `attr63.w`) sont des tests connus, non corrigés (le décodeur est hors de ce chantier).
- Les vecteurs d'interpolation (116) ne sont exécutés par aucune lecture : il faudrait un harnais de pixel shader pour la traduction, et la table `vir` n'a pas l'interpolation.
- La règle OMOD de la traduction prend IEEE clair et le FLOAT_MODE du titre : IEEE n'est pas encore lu dans RSRC1 des enregistrements du titre (2.7).
- Les écarts du décodeur trouvés par LLVM (GWS, `addtid`, `lds`, `image_atomic_cmpswap`, `lwe`, formes VOP3 de l'interpolation, `v_dot8_i32_i4`, images `_g16`) sont rangés, pas corrigés (le décodeur est dans `src`, hors de ce chantier).
- Aucune sonde n'a tourné sur la RX 6700 XT.
