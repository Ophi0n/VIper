# Références de vérité indépendantes pour l'ISA RDNA 2

Recherche pour VIper, nuit du 9 au 10 décembre 2026. Objet : trouver, lire et évaluer les références qui permettent de vérifier les traductions de VIper sans dépendre du code hérité de LARP (table `vir` nommée d'après la colonne GFX10 de Mesa 22.3, `difftest/console.rs`). Aucun binaire n'a été téléchargé ni exécuté ; seuls des sources et des fichiers de données ont été récupérés dans `/private/tmp/claude-501/s/555001718838/scratchpad/night/refs/`, et deux scripts Python jetables (dans `/private/tmp/claude-501/s/555001718838/scratchpad/night/scripts/`) ont été lancés sur ces données.

## Conventions

- **[V]** vérifié : lu dans le code ou les données à la révision indiquée, ou mesuré par un script cette nuit.
- **[D]** déclaré : une source affirme une capture matérielle ou un fait qu'on ne peut pas revérifier ici (données de capture non publiées).
- **[I]** inféré : raisonnement, connaissance générale, ou source secondaire non relue en entier.

Révisions lues :

| Dépôt | Révision | Date |
|---|---|---|
| ROCm/rocm-systems (rocjitsu, XML MR-ISA) | `097bd950cf42` | 2026-12-09 |
| llvm/llvm-project | `5c0da789e4cb` | 2026-12-09 |
| mesa/mesa | `e9509d32726` | 2026-12-10 |
| GPUOpen-Tools/isa_spec_manager | `7207365` | 2026-11-20 |
| gem5/gem5 | branche `stable` | 2026-12-10 |
| tinygrad/tinygrad | branche `master` | 2026-12-10 |

## 0. Résumé

1. La seule référence machine-lisible publiée par AMD pour RDNA 2 est le **XML MR-ISA** (licence MIT inscrite dans le fichier). Il décrit encodages, champs, opcodes, opérandes, formats de données, constantes en ligne et une description en prose. Il ne contient **aucune sémantique exécutable** ni règle de MODE. C'est un oracle de décodage, pas d'arithmétique. [V]
2. **rocjitsu** (AMD, MIT) est l'oracle arithmétique le plus riche : sa bibliothèque `rj-arith` implémente chaque instruction avec un niveau de qualification explicite. Pour RDNA 2, la plupart des modèles sont « hérités » (non calibrés), mais plusieurs familles sont calibrées sur une RX 6800 XT (gfx1030) et une RX 5700 XT (gfx1010). Ses tests contiennent des vecteurs matériels réutilisables. [V]
3. Le **produit legacy** : toutes les sources qui s'expriment donnent +0 pour 0 fois n'importe quoi, et toutes celles qui se prononcent sur l'ordre placent le test du zéro **après** la mise à zéro des dénormaux en entrée (rocjitsu, LLVM, NIR, plus une capture RDNA 1 sur l'opcode voisin `v_mad_legacy_f32`). Aucune capture RDNA 2 de `v_mul_legacy_f32` n'est publique. [V]/[D]
4. Le XML confirme, avec LLVM, le guide PDF et rocjitsu, que sur GFX10.3 les créneaux VOP2 6, VOP3 0x106 et VOP3 0x140 sont `V_FMAC_LEGACY_F32` / `V_FMA_LEGACY_F32` (**fusionnés**), et non les formes MAC/MAD séparément arrondies de GFX10.1 que la table de VIper décode. [V]
5. Plusieurs hypothèses actuelles de VIper sont contredites par des captures matérielles déclarées par rocjitsu : le NaN produit par défaut est `0xFFC00000` (négatif) et non `0x7FC00000` ; avec IEEE=0 un sNaN traverse sans être rendu silencieux ; deux NaN dans `v_min/v_max_f32` donnent src0 sur RDNA 1 à 3, contre src1 selon le pseudo-code du guide. [D]
6. La RX 6700 XT via D3D12 ne peut trancher que ce que le compilateur du pilote veut bien émettre. Les intrinsèques AGS élargissent un peu (med3/min3/max3, conversions f32 vers f16 avec arrondi). Les questions clés (ordre du test du zéro, OMOD et dénormaux, arrondi de `v_fma_legacy_f32`) exigent de l'ISA brut, donc HIP (runtime gfx1031 listé par AMD sous Windows) ou un Linux avec ROCm. [I]

## 1. Fiches par référence

### 1.1 Guide ISA RDNA 2 (PDF AMD)

| Champ | Contenu |
|---|---|
| Emplacement | `https://www.amd.com/system/files/TechDocs/rdna2-shader-instruction-set-architecture.pdf`, daté du 30 novembre 2020 ; copie sur docs.amd.com. Conversion Markdown non officielle : `kuhar/amdgpu-isa-manuals`, `rdna2/README.md` (996 Ko), utilisée ici pour la recherche plein texte. [V] |
| Couverture | RDNA 2 seulement (un PDF par génération). Prose, tableaux d'opcodes, pseudo-code en ligne dans les cellules (min/max, med3, permlane), exemples fonctionnels pour les transcendants. [V] |
| Construction | Document AMD issu de sa base interne. [I] |
| Licence | « Specification Agreement » : usage de référence seulement, interdiction de dupliquer toute partie. On peut le citer et le paraphraser (ce que fait déjà `vir/table.rs`), pas l'embarquer. La conversion de kuhar n'a pas de licence et rappelle que les droits restent à AMD. [V] |
| Exécution | Aucune (texte). |
| Valeur | Élevée pour les règles générales : section 6.2.2 (OMOD ignoré si les dénormaux de sortie sont permis ou si IEEE=1, -0 rendu +0), 6.4 (champ FP_DENORM), 12.7 (VOP2 : `V_FMAC_LEGACY_F32` = 6, `V_MUL_LEGACY_F32` = 7, pseudo-code de `V_MIN_F32`/`V_MAX_F32`), 12.12 (VOP3 320 = `V_FMA_LEGACY_F32`, `V_MED3_F32`), 12.8 (valeurs NaN des transcendants, toutes `0xffc00000`). Muet sur l'ordre test du zéro / mise à zéro des dénormaux. [V] |

Le guide RDNA 3 (même dépôt de conversion) écrit le produit DX9 en pseudo-code : test `64'F(S0.f) == 0.0`, résultat `0.0F`, et pour la forme FMA `D0.f = S2.f`. Ce pseudo-code ne modélise pas MODE ; il ne tranche donc pas l'ordre du test. La forme « rendre S2 » diffère d'une addition `+0 + S2` quand S2 vaut -0 : LLVM la rejette explicitement pour cette raison, et une capture RDNA 1 de l'opcode voisin `v_mad_legacy_f32` donne +0 (section 3). [V]/[D]

### 1.2 XML MR-ISA d'AMD et `isa_spec_manager`

| Champ | Contenu |
|---|---|
| Emplacement | Page `https://gpuopen.com/machine-readable-isa/`, archive `https://gpuopen.com/download/machine-readable-isa/latest/` (mise à jour d'août 2026 ; rocm-systems épingle `AMD_GPU_MR_ISA_XML_2026_08_06.zip`). Copie versionnée : `ROCm/rocm-systems`, `shared/machine-readable-isa/isa/`. [V] |
| Architectures | RDNA 1, 2, 3, 3.5, 4 ; CDNA 1 à 5. [V] |
| Fichiers RDNA | `amdgpu_isa_rdna1.xml` 11 119 231 octets, 1 149 instructions, SHA-256 `f6024860…e722` ; `amdgpu_isa_rdna2.xml` 11 230 558 octets, 1 153 instructions, SHA-256 `d671ecbc…f4f7` ; RDNA 3 12,1 Mo ; RDNA 4 12,5 Mo. En-tête : `ReleaseDate` 2026-02-20, schéma 1.1.1 (CDNA 5 seul en 1.2.0). [V] |
| Licence | `<License>MIT</License>` et `Copyright (c) 2026 Advanced Micro Devices` dans chaque fichier ; la page GPUOpen ne dit rien de plus. Compatible GPL-3.0-or-later : on peut vendre le fichier ou une table générée avec la notice. [V] |
| Contenu | 42 encodages RDNA 2 avec masque et identifiants binaires, disposition des champs (y compris champs en plusieurs morceaux, par exemple l'opcode MIMG en bits 24:18 plus bit 0), conditions d'encodage en arbre d'expressions (`op`, `id`, `lit` : littéral, SDWA, DPP8, DPP16) ; par instruction : nom, drapeaux (branchement, conditionnel, indirect, fin de programme, exécution immédiate), opcode par encodage, opérandes (champ, type `OPR_*`, format `FMT_NUM_F32` etc., taille, entrée/sortie, implicite, ordre) ; 62 formats de données ; 35 types d'opérandes avec valeurs prédéfinies (constantes en ligne avec leurs motifs binaires 16, 32 et 64 bits, par exemple 248 = 1/(2π) = `0x3e22f983`, registres spéciaux) ; groupes fonctionnels. [V] |
| Absent | Toute sémantique exécutable, MODE, NaN, dénormaux, modificateurs (l'outil d'AMD liste « Information about encoding modifiers is not provided »). Descriptions en prose : pour `V_MUL_LEGACY_F32`, le texte est celui du guide RDNA 3, pas du PDF RDNA 2 de 2020, ce qui indique une base interne réécrite depuis. [V] |
| Lacunes connues | RDNA 2 : pas de `S_ATC_PROBE`/`S_ATC_PROBE_BUFFER` (rocjitsu ajoute un fichier `amdgpu_isa_rdna2_atc_probe.xml` justifié par le tableau du PDF et les vecteurs LLVM), pas de stores ni d'atomiques SMEM, pas de `ds_*_src2`. [V] |
| Analyse | N'importe quel parseur XML. `isa_spec_manager` (MIT) fournit en C++ `IsaDecoder` (décode un mot ou un shader entier, binaire ou texte) et `explorer::Spec` ; schéma documenté dans `documentation/spec_documentation.md`. En Rust, `roxmltree` charge 11 Mo sans difficulté. [V] pour le C++, [I] pour Rust. |
| Exécution | Données pures : Mac et CI. |
| Valeur | Oracle de décodage AMD officiel, sous licence réutilisable, couvrant RDNA 1 et RDNA 2 séparément : exactement ce qu'il faut pour clé « génération, encodage, opcode » (point A9 de `vir-design.md`). Aucune valeur pour l'arithmétique. |

Différence RDNA 1 / RDNA 2 mesurée par `scripts/xml_diff.py` [V] :

| | RDNA 1 seul | RDNA 2 seul |
|---|---|---|
| Instructions | `V_MAC_F32`, `V_MADAK_F32`, `V_MADMK_F32`, `V_MAD_F32`, `V_MAC_LEGACY_F32`, `V_MAD_LEGACY_F32`, `S_ATC_PROBE(_BUFFER)`, `S_GET_WAVEID_IN_WORKGROUP`, `S_SCRATCH_LOAD_DWORD(X2,X4)`, `S_WAIT_IDLE` | `V_FMA_LEGACY_F32`, `V_FMAC_LEGACY_F32`, les `V_DOT*`, `IMAGE_BVH(64)_INTERSECT_RAY`, `BUFFER/GLOBAL_ATOMIC_CSUB`, `GLOBAL_LOAD/STORE_DWORD_ADDTID` |
| Même créneau, autre nom | VOP2 6 : `V_MAC_LEGACY_F32` devient `V_FMAC_LEGACY_F32` ; VOP3 262 (0x106) : idem ; VOP3 320 (0x140) : `V_MAD_LEGACY_F32` devient `V_FMA_LEGACY_F32` | |

Ce sont les seuls créneaux réinterprétés entre les deux générations.

### 1.3 rocjitsu et `rj-arith`

| Champ | Contenu |
|---|---|
| Emplacement | `ROCm/rocm-systems`, `emulation/rocjitsu/` (pas de dépôt séparé). Corpus de tests : `ROCm/rocjitsu-test-corpus` (MIT), sans résultats attendus pour RDNA 2. [V] |
| Licence | MIT, « Copyright (c) 2025-2026 Advanced Micro Devices ». Compatible GPL-3.0-or-later. [V] |
| ISA | CDNA 1 (gfx908) à CDNA 5 (gfx1250/1251), RDNA 1 (gfx1010), **RDNA 2 (gfx1030, statut « Beta »)**, RDNA 3 (gfx110x), 3.5 (gfx1151), RDNA 4 (gfx120x), RISC-V. [V] |
| Construction | Décodeurs, corps d'exécution et tables générés depuis le XML MR-ISA par `lib/python/amdisa` (`docs/codegen.md`) ; ajouts au XML justifiés par le PDF et des vecteurs LLVM ; arithmétique écrite à la main dans `lib/arith` ; sondes matérielles assemblées avec `llvm-mc`. Procédure d'audit écrite : guide PDF contre XML, puis rocjitsu contre guide (`docs/isa-gap-audit.md`). [V] |
| `rj-arith` | Environ 4 000 points d'entrée C (une instruction, une wave, synchrone, sans état), en-têtes C23/C++17, implémentation C++20, chemin scalaire portable et SIMD x86-64 v3/v4. Quatre niveaux : `LOOSE`, `BIT_EXACT_BEST_EFFORT`, `BIT_EXACT_STRICT`, `..._WITH_FP_STATUS`. Une entrée « strict » refuse au lieu d'approximer : le refus marque l'absence de qualification matérielle. Règle de test : « Agreement between two production backends alone cannot validate the GPU model » ; les tests exacts exigent des valeurs matérielles ou des références établies (`docs/arith-design.md`). [V] |
| Dépendances | `rj_arith` ne dépend que de `rj_cpu`, de `cmake/rj_configure_target.cmake` et de libm ; CMake 3.22, C++20. La condition CMake accepte AppleClang ; hors x86-64 seul le chemin scalaire est compilé. Un build isolé de ces trois répertoires paraît faisable, non essayé. [V] pour les dépendances, [I] pour la faisabilité. |
| Exécution | rocjitsu complet : Linux x86-64, FlatBuffers et autres dépendances, ROCm pour lancer des charges HIP. `rj-arith` seul : CI Linux (et en principe le Mac, interdit cette nuit). |

Ce que rocjitsu dit pour RDNA 2, avec son niveau de preuve :

| Sujet | Énoncé | Niveau |
|---|---|---|
| `V_MUL_LEGACY_F32` gfx1030 | Point d'entrée `rj_arith_v_mul_legacy_f32_w32/w64`, modèle « hérité » commun à gfx908/90a/1010/1030 : entrées mises à zéro selon MODE, **puis** +0 si un facteur est nul (même infini ou NaN), sinon produit arrondi au mode invité, mise à zéro de sortie après arrondi, NaN toujours rendu silencieux, OMOD seulement si sortie vidée et IEEE=0, puis clamp. Modes stricts refusés (`COVERAGE.md` l. 453-458, `src/fp/legacy_mul.cpp`, commentaire de `src/fp/binary.cpp` l. 74-76). | Modèle, non calibré [V] |
| `V_FMA_LEGACY_F32`, `V_FMAC_LEGACY_F32` gfx1030 | Routés vers l'entrée RDNA 3 `rj_arith_v_fma_dx9_zero_f32` (`GFX10_LEGACY_FMA`, `codegen/execute/rj_arith_float.py` l. 299 et 2726) : facteur nul remplacé par le produit +0 × 1, puis **addition** de C, fusionnée. | Modèle RDNA 3 réutilisé [V] |
| `V_MAD(_LEGACY)_F32`, `V_MAC(_LEGACY)_F32` gfx1010 | Calibrés sur RX 5700 XT (42 noyaux, MODE 0x00 à 0xff) : mise à zéro **inconditionnelle** des entrées, du produit et de la sortie, produit legacy +0, test du zéro après mise à zéro (« subnormal × sNaN + 0 → +0 »), `(-0) × 1 + (-0)` → +0, `0 × inf + sNaN` rend C (sNaN conservé si IEEE=0), OMOD actif dès que IEEE=0 même si MODE garde les dénormaux (`tests/fp/separately_rounded_mad_test.cpp` l. 176-221, `COVERAGE.md` l. 549-569). | Capture RDNA 1 [D] |
| `V_INTERP_P1/P2_F32` gfx1030 | FMA fusionnée respectant MODE.FP_DENORM (contrairement à gfx1010, non fusionné et toujours vidé) ; 16 vecteurs RX 6800 XT dans `tests/graphics/interp_gfx10_test.cpp` l. 522-565, dont `0x00000001 × +inf` : `+inf` dénormaux gardés, `0xffc00000` dénormaux vidés, et sNaN conservé avec IEEE=0. | Capture RDNA 2 [D] |
| OMOD gfx1030 | Sondes F16 `V_LDEXP_F16`/`V_FRACT_F16` (SDWA et VOP3) : OMOD appliqué seulement si IEEE=0 **et** dénormaux F16 de sortie vidés ; IEEE ou MODE 0x80 le désactivent (`tests/valu_fp_mode_test.cpp` l. 3951-3958). Conforme au guide, différent de RDNA 1. | Capture RDNA 2 [D] |
| NEG sur un NaN | RDNA 1 : NEG retourne le signe d'un sNaN avant passage (IEEE=0) ou mise en silence (IEEE=1), `0xffb983cb` donne `0x7fb983cb` ; RDNA 2 `V_DOT2_F32_F16` : NEG_LO retourne le signe du NaN avant élargissement (`dot2_test.cpp` l. 402-405). | Captures [D] |
| NaN produit | `0 × inf` donne `0xffc00000` sur RDNA 1 (MAD) et RDNA 2 (interp, DOT2). | Captures [D] |
| `V_MIN/MAX_F32` deux NaN | « RDNA1-3 hardware prefers src0 when both sources are NaN » ; CDNA 3/4 prennent src1 (`tests/legacy_minmax_test.cpp` l. 681, `src/fp/minmax_impl.h` l. 43-44). En IEEE=1 un sNaN a priorité et est rendu silencieux, src0 d'abord. | Déclaré matériel, captures non publiées [D] |
| `V_MED3_F32` | -0 ordonné sous +0, mesuré sur gfx1010/gfx1030/gfx1100 et MI350X, contrairement au `==` du pseudo-code ; avec trois NaN, RDNA rend src0 (`legacy_minmax_test.cpp` l. 338-397). | [D] |
| Min/max et dénormaux | Le test d'entrée applique la mise à zéro d'entrée et rend la valeur vidée ; pas de mise à zéro de sortie (`legacy_minmax_test.cpp` l. 248-282). Provenance non citée. | Modèle [V] |

Lecture : rocjitsu ne donne **pas** de capture RDNA 2 de `v_mul_legacy_f32`. Son ordre « après » est un modèle, appuyé par une capture RDNA 1 sur un chemin de données voisin où la mise à zéro est inconditionnelle.

### 1.4 LLVM AMDGPU

| Champ | Contenu |
|---|---|
| Emplacement | `llvm/lib/Target/AMDGPU/*.td` (TableGen), `llvm/lib/Analysis/ConstantFolding.cpp`, `AMDGPUInstCombineIntrinsic.cpp`, `SIFoldOperands.cpp`, tests `llvm/test/MC/AMDGPU/gfx10_*.s`, `llvm/test/MC/Disassembler/AMDGPU/gfx10_*.txt`, `gfx1030_new.s`, `gfx1030_unsupported.s`. [V] |
| Licence | Apache-2.0 WITH LLVM-exception ; compatible GPL-3.0. Utiliser `llvm-mc` comme outil n'engage rien. [V] |
| Encodages | `FeatureMadMacF32Insts` (v_mad/mac/madak/madmk f32) n'est que dans `FeatureISAVersion10_1_Common` (`GCNFeatures.td` l. 1283, 2279-2287) : absent de GFX10.3. `gfx1030_new.s` encode `v_fma_legacy_f32` en VOP3 0x140 et `v_fmac_legacy_f32_e32` en VOP2 6 ; `gfx1030_unsupported.s` refuse `v_fmac_legacy_f32_dpp/_sdwa` et `v_mul_lo_i32` (le XML n'a pas non plus ces encodages). Les cibles gfx1030 à gfx1036 partagent `gfx10-3-generic`. [V] |
| Vecteurs | Environ 32 000 lignes de désassemblage gfx10 (`gfx10_vop3.txt` seul : 6 482), surtout pour gfx1010 ; 87 lignes propres à gfx1030. [V] |
| Sémantique | Seulement là où le compilateur plie : `amdgcn_fmul_legacy` (+0 si `isZero`, sinon produit, sans MODE : `ConstantFolding.cpp` l. 3879-3884), cube*, fract, perm, fma_legacy ; réécriture du produit legacy en `fmul` seulement si les deux facteurs ne sont jamais des « zéros logiques » sous le mode de dénormaux de la fonction (`AMDGPUInstCombineIntrinsic.cpp` l. 447-469). Le test `InstCombine/AMDGPU/fmul_legacy.ll` (l. 111-146) le dit en clair : en mode preserve-sign un dénormal est un zéro logique, « the legacy zero clause could fire when subnormals are flushed to zero ». OMOD : « If output denormals are enabled, omod is ignored », « omod is ignored by hardware if IEEE bit is enabled » (`SIFoldOperands.cpp` l. 2602, 3280). [V] |
| Construction | Écrit surtout par AMD avec accès à sa documentation interne ; encodages validés indirectement par tout le code ROCm qui tourne sur du matériel. Les règles sémantiques sont des hypothèses prudentes de compilateur, pas des mesures. [I] |
| Exécution | `llvm-mc` en CI Linux : `sudo apt-get install -y llvm-18` puis `llvm-mc-18 -triple=amdgcn -mcpu=gfx1030 -disassemble -show-encoding` (syntaxe des tests de la branche 18.x [V]) ; LLVM principal écrit `-triple=amdgpu10.30`. Ne pas compter sur le Mac (pas de `llvm-mc` installé). |
| Valeur | Oracle de décodage indépendant du code de VIper (pas d'AMD-documentation : un autre artefact AMD), et témoin des hypothèses d'AMD sur le produit legacy et OMOD. |

### 1.5 Mesa : ACO et NIR

| Champ | Contenu |
|---|---|
| Emplacement | `src/amd/compiler/` (ACO), `src/amd/compiler/README-ISA.md`, `src/compiler/nir/nir_opcodes.py`, `nir_constant_expressions.py`. [V] |
| Licence | MIT (Valve et contributeurs). [V] |
| Table d'opcodes | `aco_opcodes.py` n'a **qu'une colonne `gfx10`** pour GFX10.1 et GFX10.3 et autorise explicitement les collisions `v_mac_legacy_f32`/`v_fmac_legacy_f32` (VOP2 6) et `v_mad_legacy_f32`/`v_fma_legacy_f32` (VOP3 0x140) (l. 941-943, 1303-1304, 1435, 2104-2108). Inverser cette table pour décoder, comme l'a fait LARP, choisit arbitrairement le nom GFX10.1 : c'est l'origine probable du point T3. [V] pour la table, [I] pour l'origine. |
| Sémantique | NIR `fmulz` : +0.0 si un facteur vaut 0.0, sinon produit ; `ffmaz` : `0.0 + src2` (l. 780-790, 1228-1241). Le repli de constantes NIR vide les entrées dénormales avant l'évaluation quand le mode d'exécution le demande (`get_float_source`, l. 95-102) : test du zéro après mise à zéro. ACO : un `v_mul_legacy_f32` par la constante exacte 0 devient la constante 0 ; OMOD seulement si les dénormaux sont vidés ; « omod turn -0.0 into +0.0 » (`aco_optimizer.cpp` l. 3010-3025, 3263-3270, 4008-4010). [V] |
| Errata matériels | `README-ISA.md` : `v_sad_u32` en distance non signée, `s_bfe_*` écrit SCC, `v_alignbyte_b32` n'utilise que 2 bits de S2, `v_cvt_pk_u8_f32` sature et suit le mode d'arrondi, VOP1 en VOP3 = +0x180, DPP appliqué à src1 pour les soustractions inverses et décalages entiers, `v_pk_fmac_f16_dpp` fonctionne sur RDNA 1/2. Établis par expérience sur le matériel. [V] pour le texte, [D] pour les faits. |
| Construction | Guide PDF, LLVM (l'impression d'assembleur d'ACO passe par le désassembleur LLVM), CTS Vulkan et jeux sur matériel. |
| Exécution | Lecture seule ; rien à lancer. |
| Valeur | Seule lignée hors AMD avec une expérience matérielle large ; ses errata sont des témoins indépendants. Sa table n'est pas un décodeur GFX10.3. |

### 1.6 gem5

| Champ | Contenu |
|---|---|
| Emplacement | `gem5/gem5`, `src/arch/amdgpu/vega/insts/` (le modèle GCN3 a disparu). Licence BSD-3-Clause. [V] |
| Couverture | Vega et CDNA, wave64. Rien de RDNA, rien de wave32. [V] |
| Construction | Descriptions marquées « description from .arch file » (fichier interne d'AMD), sémantique C++ écrite à la main pour un simulateur de performance. [V] |
| Fidélité | `V_MUL_LEGACY_F32` = produit hôte simple (règle du zéro absente) ; `V_MUL_F32` traite toujours les dénormaux comme des zéros sans lire MODE ; `V_MIN_F32` = `std::fmin` ; SDWA et DPP non implémentés (`vop2.cc`). [V] |
| Valeur | Faible pour les cas limites flottants. Utile au mieux pour des opérations entières. Sa citation actuelle dans `vir/table.rs` (35 « Differs », dont 26 `v_cmpx`) est un artefact de génération, pas un désaccord avec RDNA 2. |

### 1.7 Autres émulateurs et traducteurs

| Projet | Couverture | Licence | Construction | Valeur pour VIper |
|---|---|---|---|---|
| tinygrad (`test/mockgpu/amd/emu.py`, `pcode.py`, `tinygrad/runtime/autogen/amd/*/str_pcode.py`) | RDNA 3 bien, RDNA 4 et CDNA partiels, **pas de RDNA 2** | MIT | Pseudo-code extrait des PDF RDNA 3+ et du XML, comparé au matériel (`USE_HW=1`) | Exemple de méthode (pseudo-code vers IR) ; le PDF RDNA 2 n'a pas de blocs de pseudo-code exploitables. Embarquer le texte des PDF pose le problème de licence du 1.1. [V] |
| tinygrad/remu | RDNA 3, Rust, incomplet, inactif depuis 2024 | aucune licence déclarée | Tests tinygrad | Nulle. [V] |
| NaviSim (PACT 2022, DOI 10.1145/3559009.3569666 ; copie `allbilly/navisim`) | RDNA 1 (Go, `rdnaemu`) | aucune licence dans la copie | Docs, validation de temps | Nulle pour la sémantique fine. [V] pour le dépôt, [I] pour le reste |
| MGPUSim (`sarchlab/mgpusim`) | GCN3, CDNA 3 | MIT | Docs | Hors génération. [V] |
| MIAOW (`VerticalResearchGroup/miaow`) | RTL Southern Islands | BSD-3-Clause | Docs SI | Hors génération. [V] |
| Multi2Sim | Southern Islands, dernier commit 2019 | GPL-3.0 | Docs | Hors génération. [V] |
| shadPS4 (`tests/gcn/test_gcn_instructions.cpp`) | GCN (PS4), traducteur vers SPIR-V | GPL-2.0-or-later | Docs, quelques vecteurs « confirmed with neo » (PS4 Pro) | Même domaine que VIper, autre génération ; `0 × qNaN` legacy = 0. [V] |
| Recherche de Sail/ASL pour AMD | aucun résultat | | | Il n'existe pas de spécification exécutable publique pour une ISA de GPU AMD. [I] (recherche web négative) |

### 1.8 Oracles IEEE génériques

z3 (théorie FPA de SMT-LIB, déjà utilisé) est indépendant de toutes les lignées ci-dessus pour la partie conforme à IEEE 754 (arrondis, fusion, signes des zéros), mais ignore la mise à zéro et donne un seul NaN : VIper l'ajoute lui-même. Berkeley SoftFloat/TestFloat (BSD-3) serait un second avis indépendant. `rustc_apfloat` descend d'APFloat de LLVM : même lignée que le repli de constantes LLVM. Le processeur hôte sert d'oracle IEEE, avec une réserve : la détection de petitesse avec mise à zéro diffère entre x86 (après arrondi, comme RDNA 1 selon rocjitsu) et AArch64 sans FEAT_AFP (avant arrondi). Un interpréteur qui s'appuie sur le flottant de l'hôte peut donc diverger entre le Mac et la CI sur les frontières des dénormaux. [I]

### 1.9 Littérature utile (références connues, non relues cette nuit) [I]

- Validation de traduction : Pnueli, Siegel, Singerman, *Translation Validation*, TACAS 1998 ; Necula, *Translation Validation for an Optimizing Compiler*, PLDI 2000 ; Lopes et al., *Alive*, PLDI 2015 et *Alive2: Bounded Translation Validation for LLVM*, PLDI 2021 ; Menendez, Nagarakatte, Gupta, *Alive-FP*, SAS 2016 (le modèle de poison que `preuves-smt.md` reprend déjà).
- Traducteurs binaires : Dasgupta et al., *A Complete Formal Semantics of x86-64 User-Level ISA*, PLDI 2019, et *Scalable Validation of Binary Lifters*, PLDI 2020 (validation par instruction contre une sémantique formelle de référence, puis composition) ; Martignoni et al., *Testing CPU Emulators*, ISSTA 2009, et *Path-Exploration Lifting: Hi-Fi Tests for Lo-Fi Emulators*, ASPLOS 2012 (générer les cas de test depuis le modèle le plus fidèle, puis les exécuter sur le matériel : exactement la boucle z3 vers sonde proposée en 3.3).
- Spécifications exécutables : Armstrong et al., *ISA Semantics for ARMv8-A, RISC-V, and CHERI-MIPS* (Sail), POPL 2019 ; Reid, *Trustworthy Specifications of ARM v8-A and v8-M*, FMCAD 2016 (tester la spécification du fabricant contre le matériel et la corriger : le rôle du registre de la section 3.4).
- Compilateurs de shaders : Donaldson et al., *Automated Testing of Graphics Shader Compilers*, OOPSLA 2017 ; Lidbury et al., *Many-Core Compiler Fuzzing*, PLDI 2015.

## 2. Indépendance

### 2.1 Expérience faite : XML contre LLVM

`scripts/xml_vs_llvm.py` décode, avec les masques et champs du XML, chaque encodage attendu par les tests d'assembleur LLVM et compare le mnémonique. [V]

| Comparaison | Accord | Écart | Non décodé par le XML |
|---|---:|---:|---:|
| XML RDNA 1 contre `gfx10_asm_{vop1,vop2,vop3,vopc,vopcx,sop,ds,smem,mubuf,flat,mimg,exp,dpp8}.s` (gfx1010) | 25 864 | 0 | 443 |
| XML RDNA 2 contre `gfx1030_new.s` | 69 | 0 | 10 |
| XML RDNA 2 contre les mêmes tests gfx1010 | 25 613 | 109 | 585 |

Les 443 non décodés sont des instructions que LLVM connaît et que le XML RDNA 1 ignore (stores, atomiques et `s_dcache_discard` SMEM, `ds_*_src2`, `v_mul_lo_i32`). Les 10 de gfx1030 sont des `image_bvh*_intersect_ray` NSA de 20 octets que le script ne lit pas. Les 109 écarts RDNA 2 contre gfx1010 tombent exactement sur VOP3 320, VOP3 262 et VOP2 6 : le XML et LLVM découpent la frontière GFX10.1 / GFX10.3 au même endroit. Ce résultat montre la cohérence de deux artefacts AMD entre eux ; il ne prouve rien du matériel ni de la console.

### 2.2 Graphe

```
                       [AMD interne : base ISA, fichiers .arch]
                        |            |               |            \
                    PDF RDNA2     XML MR-ISA     gem5 (descr.)    LLVM AMDGPU
                    (2020)        (2026, MIT)     (BSD)           (TableGen, replis)
                        |   \         |                              |      \
            kuhar (md)  |    \        |                              |       \
                        |     +----> rocjitsu décodeur <---- vecteurs LLVM    \
                        |             |                                         \
                        |        rj-arith « hérité » <--- (lignée interne,       \
                        |             |                     source non dite)      \
                        |        rj-arith « calibré » <=== MATÉRIEL gfx1010,       \
                        |                                   gfx1030, gfx1100,       \
                        |                                   gfx1201, MI350X          \
                        v                                                             v
                   Mesa ACO/NIR  <------ désassembleur LLVM, PDF -------------------- +
                        ^
                        +=== MATÉRIEL (CTS, jeux) : README-ISA
                   VIper table vir <--- colonne gfx10 d'ACO (via LARP), citations PDF/LLVM/ACO/gem5
                   VIper sondes   <=== pilote DX12 AMD (compilateur propriétaire) <=== MATÉRIEL gfx1031
                   z3 FPA (IEEE, indépendant) ; spécifications Microsoft D3D/DXIL (côté hôte)
```

`--->` : dérivé de ; `===>` : mesure matérielle.

### 2.3 Racines indépendantes

Pour juger une affirmation, on compte les **racines**, pas les citations :

| Racine | Membres | Nature de la preuve |
|---|---|---|
| R1 documentation AMD | PDF RDNA 2, XML, descriptions gem5, conversion kuhar | Intention documentée |
| R2 compilateur AMD | LLVM (règles prudentes) | Croyance d'ingénieurs AMD, souvent conservatrice |
| R3 modèle rocjitsu hérité | entrées `rj-arith` non qualifiées | Modèle, probablement issu de R1 et R2 |
| R4 compilateur tiers | NIR, ACO (règles) | Croyance hors AMD, en partie issue de R1 et R2 |
| H-gfx1010, H-gfx1030, H-gfx1100… | captures rocjitsu, errata ACO, tinygrad | Matériel, interprété par un tiers |
| H-gfx1031 | sondes VIper par D3D12 | Matériel, filtré par le compilateur du pilote |
| H-console | aucune | Inaccessible |
| Z | z3, SoftFloat | Norme IEEE seule |

Conséquences : « LLVM et rocjitsu disent X » vaut deux racines faibles et liées (même entreprise). Une capture gfx1030 vaut plus que toutes les racines R1 à R4 réunies. Rien ne relie directement une source à la console : gfx1030 et gfx1031 sont la même ISA pour LLVM (`gfx10-3-generic`), mais l'équivalence arithmétique de la console avec une carte PC est une hypothèse, et une base tierce non officielle (TechPowerUp) étiquette la puce de la console « GFX10.2 (gfx1020) », génération qu'aucune source AMD ne décrit. [V] pour l'étiquette, [I] pour sa portée.

## 3. Les questions ouvertes, source par source

### 3.1 Tableau

| Question | R1 doc | R2 LLVM | R3 rocjitsu modèle | R4 NIR/ACO | Matériel | État |
|---|---|---|---|---|---|---|
| C1 : `v_mul_legacy_f32` donne +0 si un facteur est nul | oui (« 0.0 », RDNA 3 : `0.0F`) | oui (+0) | oui | oui (`fmulz` +0.0, ACO constante 0) | RDNA 1 `v_mad_legacy_f32` : `(-0)×1+(-0)` = +0, `0×sNaN+0` = +0 [D] | Établi, sauf capture RDNA 2 |
| C2 : test du zéro après la mise à zéro des entrées | muet (règle générale : les modes s'appliquent à toute opération) | après (zéro logique en preserve-sign) | après | après (repli NIR) | RDNA 1 MAD legacy : « subnormal × sNaN + 0 → +0 » sous mise à zéro inconditionnelle [D] | Convergent, aucune capture RDNA 2 |
| Forme FMA legacy : produit +0 **puis addition** de C, ou C rendu tel quel | RDNA 3 : `D0.f = S2.f` | addition `0.0 + C3`, « return C3 » écarté à cause de -0 (`ConstantFolding.cpp` l. 4353-4360) | addition | `0.0 + src2` | RDNA 1 `v_mad_legacy_f32` : addition (`-0` donne +0) [D] | Addition, sauf preuve RDNA 2 |
| T3/C4 : sens de VOP2 6, VOP3 0x106, VOP3 0x140 sur GFX10.3 | fusionné (PDF et XML) | fusionné | fusionné | une colonne pour les deux | aucune | Établi pour gfx103x ; inconnu pour la console |
| OMOD et dénormaux | ignoré si sortie dénormale permise ou IEEE=1 ; -0 devient +0 | idem | gfx1030 : idem ; gfx1010 : IEEE seul | ACO : idem ; -0 devient +0 | gfx1030 F16 : conforme au guide [D] ; gfx1010 MAD/interp : IEEE seul [D] | RDNA 2 conforme au guide pour F16 ; F32 non capturé |
| `v_min/max_f32`, deux NaN | src1 (pseudo-code) | sans avis | src0 sur RDNA 1-3 | sans avis | « RDNA1-3 hardware prefers src0 » [D] ; sonde N2 de VIper compatible avec IEEE=0 et sans mise en silence, ordre des registres inconnu | Contradiction R1 / matériel déclaré |
| NaN produit par défaut | `0xffc00000` dans les exemples (log, rsq, sqrt, sin) | sans avis | `0xffc00000` | sans avis | `0xffc00000` pour `0×inf` sur RDNA 1 et RDNA 2 [D] | Contredit `spec.rs` (`0x7FC00000`) |
| Signe d'un NaN sous NEG | sans avis | sans avis | NEG retourne le bit de signe avant tout | sans avis | RDNA 1 MAD, RDNA 2 DOT2 : signe retourné, propagé [D] | Établi (bit de signe) |
| sNaN avec IEEE=0 | « pass signaling NaN » (RDNA 3, champ IEEE) | sans avis | conservé (sauf produit legacy hérité : rendu silencieux) | sans avis | conservé sur RDNA 1 MAD et RDNA 2 interp [D] | Contredit la règle « premier NaN rendu silencieux » de `spec.rs` si la console tourne en IEEE=0 |
| `v_med3_f32` et zéros signés | `==` flottant dans le pseudo-code | repli fmed3 documenté | -0 sous +0 | sans avis | gfx1010/1030/1100 : -0 sous +0 [D] | Contredit le pseudo-code |

### 3.2 Lecture

- C1 et C2 ne reposent plus sur « rocjitsu seul » (`preuves-smt.md`, C2) : LLVM et NIR portent la même hypothèse, et une capture RDNA 1 la soutient sur l'opcode voisin. C'est encore insuffisant pour RDNA 2 : rocjitsu lui-même refuse les modes stricts pour ce `v_mul_legacy_f32`. Le correctif `is_normal()` du raccourci par constante (constat F1) devient néanmoins le choix le mieux étayé.
- Le produit legacy hérité de rocjitsu rend tout NaN silencieux, alors que les captures RDNA 1 et RDNA 2 d'autres opcodes conservent le sNaN avec IEEE=0, et que MI350X (calibré) le conserve aussi pour son produit legacy. Pour `v_mul_legacy_f32` sur RDNA 2 avec un opérande non nul et un sNaN, c'est donc ouvert.
- Pour OMOD, RDNA 1 et RDNA 2 diffèrent selon les captures de rocjitsu. Avec le MODE du titre (f32 vidé, f16/f64 gardés selon `FLOAT_MODE 0xC0`), OMOD s'applique aux résultats f32 dans les deux lectures ; il ne compte que pour les instructions f16/f64 avec OMOD, où RDNA 2 l'ignorerait (dénormaux gardés), sous réserve du bit IEEE.

## 4. Classement des comportements

| Classe | Comportements | Qui tranche |
|---|---|---|
| Communs à RDNA 2 (gfx1030 à 1036, et probablement la console) | Encodages, opcodes, champs, constantes en ligne, disposition de MODE, présence des opérations, règle DX9 du zéro, valeurs des transcendants données en exemple | XML, LLVM (`llvm-mc`), PDF |
| Propres à une génération | MAD/MAC séparés (10.1) contre FMA legacy (10.3) ; disparition de `v_mac_f32`, `v_mad_f32`, `v_madak/madmk_f32` en 10.3 ; mise à zéro inconditionnelle du MAD RDNA 1 ; interp non fusionné (10.1) contre fusionné (10.3) ; porte OMOD (IEEE seul sur RDNA 1, IEEE et sortie vidée sur RDNA 2) ; deux NaN (RDNA : src0, CDNA : src1) ; ordre des zéros de med3 (RDNA et CDNA 4 contre CDNA 1-3) ; DOT2 propre à gfx1030 | XML (présence), rocjitsu (captures par génération), recensement du titre |
| Matériel seul | Ordre test du zéro / mise à zéro (C2) sur RDNA 2 ; sNaN dans le produit legacy ; OMOD f32 avec dénormaux gardés ; deux NaN ; signe et charge des NaN par opération ; petitesse avant ou après arrondi ; bits exacts des transcendants ; bit IEEE réellement utilisé par les programmes graphiques | Sondes |
| Console seulement | Sens de VOP3 0x140 dans le code du titre ; équivalence arithmétique console / gfx1031 | Recensement du code du titre et raisonnement ; aucune sonde possible |

## 5. Ce que la RX 6700 XT peut trancher

Le pilote compile le DXIL : une sonde D3D12 n'atteint une instruction que si le compilateur l'émet, avec un placement d'opérandes et un MODE qu'on lit dans la liste RGA. Les intrinsèques AGS (MIT, `AGS_SDK/ags_lib/hlsl/ags_shader_intrinsics_dx12.hlsl`, déjà connus de `laboratoire-gpu.md`) exposent `Min3F`, `Med3F`, `Max3F`, `ConvertF32toF16{,Near,NegInf,PosInf}`, `IjBarycentricCoords`, `VertexParameter`, `Swizzle`, `ReadlaneAt`. HIP exécute de l'ISA brut (assembleur en ligne, `s_setreg`/`s_denorm_mode` pour MODE) ; AMD liste le support runtime de gfx1031 sous Windows, sans support SDK officiel. [V] pour la liste AGS ; [I] pour la liste AMD (lue à travers un résultat de recherche, version 7.1.1 du tableau) et pour la faisabilité.

| Question | D3D12 | D3D12 + AGS | HIP |
|---|---|---|---|
| C2 sur `v_mul_legacy_f32` | seulement si le pilote replie un idiome (vérifier dans RGA) | non | oui |
| Arrondi de `v_fma_legacy_f32` | non | non | oui |
| Sens de VOP3 0x140 sur la console | non | non | non (la carte est gfx10.3 par définition) |
| OMOD et dénormaux | non (OMOD au choix du compilateur) | non | oui |
| `v_min/max_f32` deux NaN, sNaN avec IEEE=0 | partiel (FMin/FMax ; registres et IEEE à lire dans RGA) | non | oui |
| `v_med3/min3/max3_f32` NaN et zéros | partiel (idiome de clamp) | oui | oui |
| NaN produit et signe sous NEG | partiel (le compilateur peut plier ou canoniser) | non | oui |
| `v_interp_p1/p2_f32` | oui (attributs de pixel shader) | oui | oui (rocjitsu l'a fait) |
| Conversions f32 vers f16 et arrondi | oui | oui (quatre arrondis) | oui |
| `v_rcp/rsq/sqrt/exp/log_f32` bit exact, balayage exhaustif des 2^32 entrées | oui si RGA montre l'instruction seule | non | oui |
| `v_sin/cos_f32` | non (le pilote préfixe la réduction ×1/2π) | non | oui |

## 6. Plan pour VIper

### 6.1 À adopter maintenant (Mac, sans nouvel outil système)

1. **Importeur XML MR-ISA en Rust.** Un générateur (test ignoré ou binaire d'outillage, `roxmltree`) lit `amdgpu_isa_rdna1.xml` et `amdgpu_isa_rdna2.xml` et écrit une table Rust compacte versionnée : par génération, encodage et opcode, le nom, les opérandes (champ, type, format, taille, sens, implicite), la disposition des champs (y compris en plusieurs morceaux) et les constantes en ligne ; en-tête avec date de publication, SHA-256 des fichiers et notice MIT. Les XML eux-mêmes restent hors du dépôt (11 Mo chacun) ou dans un répertoire de données à part ; une variable d'environnement permet de régénérer et de comparer. Vérifie : que chaque nom du décodeur de VIper correspond au XML RDNA 2 pour son (encodage, opcode) ; que les rôles et largeurs des entrées `vir` correspondent aux formats XML (`FMT_NUM_F32` contre `FMT_NUM_B32` sépare les opérations flottantes des opérations sur bits) ; que les constantes en ligne décodées ont les bits du XML. Signale nommément les trois créneaux réinterprétés. Corrige A9 : la clé de la table devient (génération, encodage, opcode).
2. **Recensement du titre contre le XML.** Sur les 19 045 programmes, compter les créneaux propres à RDNA 1 (VOP2 0x1F `v_mac_f32`, 0x20/0x21 `v_madmk/madak_f32`, VOP3 0x141 `v_mad_f32`, SMEM 38/39) et propres à RDNA 2 (`V_DOT*`, BVH, CSUB, ADDTID), à côté des 22 823 VOP3 0x140 déjà comptés. Un titre compilé avec des dénormaux f32 vidés qui n'émet jamais `v_mac_f32` ni `v_mad_f32` mais beaucoup de `v_fmac_f32` est un indice fort d'une ISA sans MAD/MAC, donc d'un 0x140 fusionné. [I] Résultat à écrire sans aucun octet du jeu.
3. **Vecteurs matériels tiers comme fixtures.** Reprendre (MIT, avec la notice) les vecteurs RX 6800 XT d'interp et de DOT2, les règles min/max/med3, et les vecteurs RX 5700 XT du MAD legacy comme référence RDNA 1. Chaque fixture porte : dépôt, révision `097bd950`, fichier et ligne, appareil, MODE, niveau [D]. Une fixture qui contredit la table s'inscrit au registre (6.4) ; elle ne force pas la table.
4. **Hypothèses instanciables.** Comme `ZeroTest::{AfterFlush, BeforeFlush}`, ajouter `DefaultNan::{Pos7FC00000, NegFFC00000}`, `SnanIeee0::{Quiet, PassThrough}`, `TwoNan::{Src0, Src1}`, `Med3Zero::{SignedOrder, FloatEq}`, `LegacyFmaZero::{AddC, PassC}`, `OmodGate::{IeeeAndFlushedOutput, IeeeOnly}`, et lire le bit IEEE et DX10_CLAMP dans `SPI_SHADER_PGM_RSRC1` des enregistrements de programme du titre (on ne lit aujourd'hui que FLOAT_MODE). Les preuves z3 tournent sous chaque hypothèse vivante.
5. **`Cite` enrichi.** Ajouter la nature de la preuve (documentation, croyance de compilateur, modèle, capture matérielle, sonde VIper), l'appareil ou la génération, et la racine (section 2.3) ; calculer le soutien d'une hypothèse en racines distinctes. Ajouter les sources XML MR-ISA, rocjitsu, NIR et `README-ISA` d'ACO.

### 6.2 En CI Linux

6. **Contre-décodage `llvm-mc`.** Job `ubuntu-latest` : `sudo apt-get install -y llvm-18` ; un test Rust génère depuis la table XML des mots pour chaque (encodage, opcode) avec des motifs d'opérandes, modificateurs (neg, abs, omod, clamp, op_sel), SDWA, DPP8/DPP16, littéraux ; `llvm-mc-18 -triple=amdgcn -mcpu=gfx1030 -disassemble -show-encoding` les décode ; le désassembleur de VIper aussi ; on compare après normalisation. Un second passage en `-mcpu=gfx1010` met en évidence les créneaux dépendant de la génération. Vérifie les champs et opérandes, pas seulement les noms. Les mots du titre ne vont jamais en CI.
7. **Oracle `rj-arith`.** Job qui récupère `rocm-systems` à une révision épinglée en extraction partielle (`emulation/rocjitsu/{cmake,lib/cpu,lib/arith}`), construit `rj_arith` avec un petit `CMakeLists.txt` d'emballage (tests désactivés), et un harnais C `rj_oracle` qui lit des vecteurs JSONL (entrée, MODE, modificateurs, opérandes) et écrit les bits. Le choix du point d'entrée par opcode reprend la table de rocjitsu pour `rdna2` (`lib/python/amdisa/codegen/execute/rj_arith_float.py`), pas une correspondance devinée. Les vecteurs viennent de VIper (valeurs spéciales, tirages, contre-exemples z3). Chaque résultat porte la qualification de l'entrée (hérité, calibré, d'après `COVERAGE.md`). Faisabilité du build isolé à confirmer.

### 6.3 Sur la carte (avec l'accord explicite du propriétaire)

8. **D3D12** : le banc `vir/probes/semantic_probe.hlsl` tel que prévu, plus des variantes AGS pour med3/min3/max3 et les conversions f16, et des balayages exhaustifs des unaires que RGA montre seuls. Chaque résultat garde l'appareil `gfx1031` et la liste RGA.
9. **HIP** (installation du runtime ou du SDK sur le PC Windows : décision du propriétaire) : un kit de sondes en assembleur en ligne, une par question de la section 5, MODE fixé par `s_setreg`. Les entrées sont les contre-exemples que z3 trouve entre deux hypothèses (méthode de Martignoni et al.) : chaque exécution tranche une paire d'hypothèses avec le minimum de cas. Questions dans l'ordre : C2 (`0x00000001 × +inf`, `0x00000001 × -1.0` sous f32 vidé), sNaN dans le produit legacy, `v_fma_legacy_f32` (arrondi et `0 × x + (-0)`), deux NaN dans `v_min/max_f32` en IEEE=0 et 1, OMOD f32 et f16 avec dénormaux gardés, NaN produit par opération.

### 6.4 Registre des désaccords

Un fichier par question (TOML, sous `crates/larp-shader/vir/evidence/` ou `docs/viper/lab/`), lu par les tests :

```toml
[question]
id = "C2"
sujet = "v_mul_legacy_f32 : test du zéro avant ou après la mise à zéro des entrées"
hypotheses = ["AfterFlush", "BeforeFlush"]
choix_vir = "AfterFlush"          # politique documentée, les deux restent prouvées
etat = "ouverte"                  # ouverte | tranchee-gfx1031 | tranchee-gfx1030 | inaccessible

[[temoin]]
source = "rocjitsu rj-arith"
revision = "rocm-systems@097bd950cf42"
lieu = "emulation/rocjitsu/lib/arith/src/fp/binary.cpp:74"
nature = "modele"                 # documentation | compilateur | modele | capture | sonde-viper
appareil = "gfx1030"
racine = "R3"
dit = "AfterFlush"
qualification = "hérité, modes stricts refusés"
```

Règles : une question n'est « tranchée » que par une capture sur gfx103x (sonde VIper ou tierce), avec l'appareil inscrit ; tant qu'elle ne l'est pas, toutes les hypothèses vivantes restent instanciées dans les preuves et le choix de VIper est une politique nommée, derrière un interrupteur ; un nouveau témoin s'ajoute, il ne remplace rien ; un désaccord entre sources s'écrit avec les deux avis et la racine de chacun, jamais résolu par vote ; une capture sur une autre génération (gfx1010, gfx1100) est inscrite comme telle et ne tranche pas RDNA 2.

## 7. Ce qui contredit les hypothèses actuelles

1. **T3/C4** : la table décode VOP2 6 et VOP3 0x140 comme `v_mac_legacy_f32` / `v_mad_legacy_f32` arrondis deux fois. Sur GFX10.3 ce sont des opérations fusionnées selon le PDF, le XML, LLVM et rocjitsu. La lecture de la table vient de la colonne `gfx10` unique d'ACO, qui confond 10.1 et 10.3. Pour la console, seul le recensement peut éclairer. [V]
2. **C2** n'est plus « rocjitsu seul » : LLVM (test `fmul_legacy.ll`), NIR (repli de constantes) et une capture RDNA 1 penchent pour « après ». Toujours aucune capture RDNA 2. [V]/[D]
3. **NaN produit** : `spec.rs` prend `0x7FC00000` ; les captures RDNA 1 et RDNA 2 de `0 × inf` et les exemples du PDF donnent `0xFFC00000`. [D]
4. **sNaN** : la règle « premier NaN opérande rendu silencieux » est fausse avec IEEE=0 selon les captures RDNA 1 et RDNA 2 ; or les programmes graphiques tournent probablement en IEEE=0, à vérifier dans RSRC1. [D]/[I]
5. **N2, deux NaN** : la table suit le pseudo-code (src1) ; rocjitsu déclare src0 sur RDNA 1 à 3. La réponse `0x7f800001` observée par VIper exclut IEEE=1 et toute mise en silence ; elle s'accorde avec src0 si `0x7f800001` était en src0, avec src1 sinon. [D]/[I]
6. **OMOD** : le guide est confirmé sur RDNA 2 pour F16 (captures rocjitsu), contredit sur RDNA 1. Pour le titre, l'enjeu se limite aux instructions f16/f64 avec OMOD. [D]
7. **gem5** n'est pas un témoin de RDNA 2 : ses 35 « Differs » comptent une autre génération et un modèle de performance. [V]
8. **Licence** : le PDF AMD interdit la duplication ; seuls le XML (MIT), rocjitsu (MIT), ACO/NIR (MIT), AGS (MIT), LLVM (Apache-2.0 avec exception) et gem5 (BSD-3) peuvent être repris, avec leur notice. [V]

## 8. Sources

- AMD, *RDNA 2 Instruction Set Architecture Reference Guide*, 30 novembre 2020 : https://www.amd.com/system/files/TechDocs/rdna2-shader-instruction-set-architecture.pdf
- Conversion Markdown non officielle : https://github.com/kuhar/amdgpu-isa-manuals (`rdna2/README.md`, `rdna3/README.md`)
- GPUOpen, Machine-Readable ISA : https://gpuopen.com/machine-readable-isa/ ; archive : https://gpuopen.com/download/machine-readable-isa/latest/
- `isa_spec_manager` : https://github.com/GPUOpen-Tools/isa_spec_manager (MIT, `documentation/spec_documentation.md`)
- XML versionnés : https://github.com/ROCm/rocm-systems/tree/097bd950cf42bda05ab0b10711c150a1839e9f09/shared/machine-readable-isa/isa
- rocjitsu : https://github.com/ROCm/rocm-systems/tree/097bd950cf42bda05ab0b10711c150a1839e9f09/emulation/rocjitsu ; fichiers cités : `lib/arith/COVERAGE.md`, `lib/arith/src/fp/legacy_mul.cpp`, `lib/arith/src/fp/binary.cpp`, `lib/arith/src/fp/fma_scalar.h`, `lib/arith/src/fp/minmax_impl.h`, `lib/arith/tests/fp/separately_rounded_mad_test.cpp`, `lib/arith/tests/graphics/interp_gfx10_test.cpp`, `lib/arith/tests/dot/dot2_test.cpp`, `tests/legacy_minmax_test.cpp`, `tests/valu_fp_mode_test.cpp`, `tests/numeric_encoding_regression_test.cpp`, `lib/python/amdisa/codegen/execute/rj_arith_float.py`, `docs/arith-design.md`, `docs/codegen.md`, `docs/isa-gap-audit.md`
- Corpus rocjitsu : https://github.com/ROCm/rocjitsu-test-corpus
- LLVM : https://github.com/llvm/llvm-project/tree/5c0da789e4cb04d78badffa230ea667936b342c4/llvm ; `lib/Target/AMDGPU/GCNFeatures.td`, `lib/Target/AMDGPU/AMDGPUInstCombineIntrinsic.cpp`, `lib/Target/AMDGPU/SIFoldOperands.cpp`, `lib/Analysis/ConstantFolding.cpp`, `test/Transforms/InstCombine/AMDGPU/fmul_legacy.ll`, `test/MC/AMDGPU/gfx1030_new.s`, `test/MC/AMDGPU/gfx1030_unsupported.s`, `test/MC/Disassembler/AMDGPU/`, `docs/AMDGPUUsage.md` ; syntaxe LLVM 18 : https://github.com/llvm/llvm-project/blob/release/18.x/llvm/test/MC/Disassembler/AMDGPU/gfx1030_new.txt
- Mesa : https://gitlab.freedesktop.org/mesa/mesa (`src/amd/compiler/README-ISA.md`, `aco_opcodes.py`, `aco_optimizer.cpp`, `src/compiler/nir/nir_opcodes.py`, `nir_constant_expressions.py`)
- gem5 : https://github.com/gem5/gem5/tree/stable/src/arch/amdgpu/vega/insts
- tinygrad : https://github.com/tinygrad/tinygrad (`test/mockgpu/amd/`, `tinygrad/runtime/autogen/amd/`) ; remu : https://github.com/tinygrad/remu
- NaviSim : DOI 10.1145/3559009.3569666 ; copie du code : https://github.com/allbilly/navisim
- MGPUSim : https://github.com/sarchlab/mgpusim ; MIAOW : https://github.com/VerticalResearchGroup/miaow ; Multi2Sim : https://github.com/Multi2Sim/multi2sim
- shadPS4 : https://github.com/shadps4-emu/shadPS4 (`tests/gcn/test_gcn_instructions.cpp`)
- AGS SDK : https://github.com/GPUOpen-LibrariesAndSDKs/AGS_SDK (`ags_lib/hlsl/ags_shader_intrinsics_dx12.hlsl`)
- HIP sous Windows, configurations prises en charge : https://rocm.docs.amd.com/projects/install-on-windows/en/latest/reference/system-requirements.html
- Étiquette non officielle de la puce Xbox Series X : https://www.techpowerup.com/gpu-specs/xbox-series-x-gpu.c3482 ; Microsoft, RDNA 2 complet : https://news.xbox.com/en-us/?p=145021

Scripts de cette nuit : `/private/tmp/claude-501/s/555001718838/scratchpad/night/scripts/xml_diff.py` (différence RDNA 1 / RDNA 2) et `/private/tmp/claude-501/s/555001718838/scratchpad/night/scripts/xml_vs_llvm.py` (XML contre vecteurs LLVM).
