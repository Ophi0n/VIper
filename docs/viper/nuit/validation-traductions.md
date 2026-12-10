# Validation des traductions, forme par forme

Branche `viper/verify-tv`, partie de `viper/autolab` à `97ade3e`. Commits : `6fd286ef` (correctif F1 du traducteur), `cd11312a` (validation par forme), `e1b360c2` (format du catalogue), `16c6d4e9` (verdicts JSON). Suite de [preuves-smt.md](../lab/preuves-smt.md), dont elle reprend le solveur, le modèle d'hôte et la lecture symbolique du DXIL.

Tout ce qui suit est prouvé ou réfuté **dans un modèle** : la console est la table `vir` sous un MODE choisi, l'hôte un ensemble de libertés tirées de D3D12 et de DXIL. Une preuve ici ne garantit rien de la carte ni de la console ; elle dit que, si la console fait ce que la table dit et si l'hôte reste dans ses libertés, la traduction donne les mêmes bits. Les questions que seul le matériel tranche sont à la section 9.

## 0. En bref

1. **Couverture** : avant, 33 entrées de la table traduites seules (28 prouvées, 4 réfutées par une liberté de l'hôte, 1 non traduite). Maintenant **471 formes de 204 opcodes** (encodages VOP1, VOP2, VOP3, VOP3B, VOP3P, VOPC, SOP1, SOP2, SOPC ; registres, SGPR, constantes en ligne, masques VCC et SGPR, EXEC, SCC, modificateurs `neg`, `abs`, `clamp`, `omod`, demi-flottants de `v_fma_mix_f32`). La table passe de 107 à 210 entrées, chacune avec ses sources.
2. **Verdicts** (MODE gardé et MODE du titre, chacun sur l'hôte apparié) : **343 prouvées**, **65 liberté de l'hôte seulement**, **54 réfutées**, **1 inconnue**, **0 hors domaine**, **8 non traduites**. Sous le seul MODE du titre (dénormaux f32 vidés) : 347 prouvées, 50 réfutées.
3. **Un défaut du traducteur corrigé** (F1, `6fd286ef`) : le raccourci du produit legacy par une constante acceptait une constante dénormale (les entiers en ligne 1 à 64 lus comme flottants). Correctif prouvé sous le MODE du titre, test de régression, programme gardé au corpus. Il repose sur l'hypothèse C2, désormais soutenue par LLVM, NIR, rocjitsu et une capture RDNA 1.
4. **Réfutations restantes, toutes classées** : OMOD (46 formes, questions O1/O2 : le guide fait ignorer OMOD quand les dénormaux de sortie sont gardés et rend +0 pour -0, la traduction multiplie toujours) ; `v_fract_f32` (F3, le texte de l'ISA contre LLVM et le traducteur) ; `v_div_fmas_f32` (F4, échelle 2^32 contre 2^±64, absent du titre) ; modificateurs de `v_cndmask_b32` (T5) ; lecture GFX10.3 fusionnée des opcodes legacy (T3/C4, suspect principal, 22 823 instructions du titre).
5. **Libertés de l'hôte** (65 formes) : FMad fusionné ou non, zéros de FMin/FMax et de Saturate, conversions hors plage, division à 2,5 ULP, signe et charge d'un NaN. Chacune est prouvée exacte sur un hôte « strict » qui fait ces choix comme la console.
6. **Coût** : 1 392 questions, 450 à 550 s de solveur cumulé, 108 à 117 s de temps réel sur les 8 cœurs du Mac (test ignoré `every_form`). Les tests par défaut ajoutent quelques secondes : `cargo test -p larp-shader` passe de 44 s à 51-60 s.

## 1. Méthode

### 1.1 Une forme, un programme

Une forme est une instruction dans un encodage, avec ses opérandes et ses modificateurs. Elle est exécutée par le plus petit programme console qui la rend observable dans le banc de `vir/harness.rs` (64 threads, wave32, entrées `v1` à `v3` par thread, sorties `v8` à `v11`, constantes racines `s0` à `s3`) :

- ce qui pose ce qu'elle lit : VCC par `v_cmp_gt_u32 vcc, v3, v1` (le bit de la lane dépend des entrées), un masque SGPR par la forme VOP3 du même compare, SCC par `s_cmp_lt_u32 s2, s3`, l'ancienne destination par un `v_mov_b32` ;
- l'instruction ;
- ce qui copie dans `v8` à `v11` ce qu'elle écrit hors VGPR : le bit de lane d'un masque par `v_cndmask_b32 v9, 0, 1, mask`, SCC par `s_cselect_b32` puis `v_mov_b32`, un résultat scalaire par `v_mov_b32 v8, s16`, EXEC rétabli par `s_mov_b32 exec_lo, -1` après un `v_cmpx`.

Les formes viennent de la table elle-même (`smt_forms.rs` `forms`) : pour chaque entrée vectorielle, la forme naturelle, une forme à source scalaire, et pour une entrée flottante quatre formes VOP3 (`neg`/`abs`, `clamp`, `mul:2`, `div:2`) ; pour une entrée à masque, les formes VOP2 (VCC) et VOP3 (SGPR) ; pour une entrée scalaire, la forme SOP et, si elle écrit SCC, une forme résultat seul. S'y ajoutent les formes du titre (`title_forms`) : produit legacy par constantes et négation, `v_fmac_f32` et `v_fma_f32` VOP3 avec modificateurs, trois `v_fma_mix_f32` à demi-flottants, première lane, région masquée par `s_and_saveexec_b32`, `v_div_fmas_f32` après un compare, et la lecture GFX10.3 des deux opcodes legacy.

### 1.2 Le côté console : une lane

`smt_tv.rs` `Lane` exécute le programme dans la lane 0 (thread 0) : VGPR, SGPR et SCC sont des termes ; d'un masque (VCC, EXEC, SGPR écrit par un compare) la lane ne connaît que son propre bit, les autres appartiennent à d'autres threads. Ce qui exige une autre lane (un masque lu comme nombre, « un bit au moins » d'un masque, une lecture de première lane sous un EXEC que la lane ne fixe pas) est hors domaine là où c'est lu, et seulement là : le SCC de `s_and_saveexec_b32` est inconnu mais jamais lu dans la forme, qui reste prouvable. Chaque instruction est son entrée de table (`bind_modified` lie les modificateurs ; `Modifiers::apply` les ajoute à l'expression de l'entrée), jamais le code du traducteur.

### 1.3 Le côté hôte : le DXIL émis

Le module produit par le traducteur livré est lu symboliquement (`difftest/dxil_smt.rs`), avec désormais les constantes racines libres (lues par `cbufferLoadLegacy`) et les opérations ajoutées : `fdiv`, `fsub -0, x` (la négation de LLVM 3.7), `dx.op` Saturate, Frc, Bfrev, Countbits, FirstbitLo/Hi/SHi, Round_*, et WaveReadLaneFirst/WaveReadLaneAt du thread 0 (hypothèse inscrite : le thread 0 est la lane 0 de sa wave hôte et toute la wave est active).

### 1.4 Instanciations et hôte strict

| Instanciation | Console | Hôte | Rôle |
|---|---|---|---|
| `kept` | dénormaux f32 gardés (`Mode::SPEC`) | gardés, toutes les autres libertés libres | verdict |
| `flushed` | vidés en entrée et en sortie (`Mode::TITLE`, FLOAT_MODE 0xC0 du titre) | vidés, autres libertés libres | verdict ; « MODE du titre » |
| strict (pour chacune des deux) | idem | idem, mais FMad fusionné, drapeaux sans effet, conversion saturée, décalage masqué, zéros de FMin/FMax et de Saturate comme la console, division exacte, Frc laissé à 1 | lancé si la précédente est réfutée |
| `per operation` | gardés | chaque opération choisit ses dénormaux (`any`, les modules du traducteur n'en déclarent pas) | rapporté, hors verdict |
| `DX10_CLAMP clear` | gardés, DX10_CLAMP clair | gardés | rapporté pour les formes à `clamp` |

Verdict d'une forme : le pire de `kept` et `flushed`. Une réfutation que l'hôte strict prouve est une **liberté de l'hôte** ; une réfutation qui ne diffère que par les bits de deux NaN (signe, charge) l'est aussi, DXIL ne les fixant pas. Le reste est **réfuté**.

### 1.5 Garde-fous

- Un `unknown` du solveur n'est jamais compté comme prouvé (verdict `unknown`).
- Avant chaque question, ses hypothèses sont posées avec toutes les entrées à 1,0 et doivent être satisfiables (sinon hors domaine, « vrai par vacuité ») ; à entrées fixées le solveur calcule au lieu de chercher.
- Chaque nouvelle primitive est tenue contre l'interpréteur dérivé `interp.rs` sur 57 120 tuples (paires de valeurs spéciales : ±0, ±inf, NaN signalants et silencieux à charge, dénormaux des deux signes, plus petit normal, plus grand fini, bornes entières, puis tirages) : 93 primitives (18 nouvelles), toutes identiques (`the_encoding_of_each_primitive_is_the_interpreters`).
- Les 210 entrées sont tenues contre l'interpréteur écrit à la main `difftest/console.rs` (183 entrées que les deux connaissent) : les seuls désaccords sont N1 (adresse non alignée) et N2 (deux NaN), étendu à `v_min3_f32` et `v_max3_f32` qui enchaînent `v_min_f32`.
- Les rôles et écritures de chaque entrée sont tenus contre ceux de l'IR : une seule nouvelle différence, E2 (`s_bitset0/1_b32` : l'IR compte la lecture de la destination parmi les opérandes, la table comme ancienne valeur).

## 2. Priorités : l'usage du titre

Source : `results/06-opcodes.md` de `viper/results/2026-12-09-rx6700xt` (19 045 programmes, 37 775 593 instructions statiques ; seuls les 30 opcodes les plus fréquents et une liste suivie y sont publiés). État de chaque opcode fréquent :

| Opcode (encodage) | Part | Forme naturelle | Remarque |
|---|---:|---|---|
| `v_mul_legacy_f32` (VOP2) | 12,46 % | prouvée | par constantes, `neg`, `abs` : prouvées ; par 1 : prouvée depuis F1 |
| `v_fmac_f32` (VOP2) | 8,22 % | liberté (FMad) | inexact sur la RX 6700 XT, qui ne fusionne pas (L1 connu) |
| `v_fma_f32` (VOP3) | 5,43 % | liberté (FMad) | idem |
| `v_mov_b32`, `s_mov_b32` | 8,23 % | prouvées | |
| `v_sub_f32`, `v_add_f32`, `v_mul_f32` | 6,09 % | prouvées | `mul:2`/`div:2` réfutées (O1/O2) |
| `v_cndmask_b32` (VOP3, VOP2) | 3,38 % | prouvées (VCC et SGPR) | avec `neg`/`abs` : réfutée (T5) |
| `v_and_b32`, `s_and_b32`, `v_add_nc_u32`, `v_lshrrev_b32` | 4,21 % | prouvées | |
| `s_add_i32` | 1,18 % | résultat prouvé | son SCC (débordement signé) n'est pas traduit |
| `v_fma_mix_f32` (VOP3P) | 1,10 % | liberté (FMad) | sources demi-flottantes : liberté ou inconnue (une forme) |
| `v_mul_legacy_f32` (VOP3) | 1,08 % | prouvée avec `neg`/`abs` | `clamp` : liberté ; OMOD : O1/O2 |
| `v_rcp_f32` | 0,93 % | liberté (division à 2,5 ULP) | la table prend le quotient correctement arrondi |
| `v_fmac_f32` (VOP3) | 0,88 % | liberté (FMad, NaN) | |
| `v_cvt_f32_u32` | 0,69 % | prouvée | |
| `v_max_f32`, `v_min_f32` | 1,18 % | liberté (zéros) en MODE du titre, prouvées dénormaux gardés | |
| `v_mad_legacy_f32` (VOP3 0x140) | 0,06 % | prouvée sous la lecture GFX10.1 | réfutée sous la lecture GFX10.3 (T3/C4) |
| `s_mov_b64`, chargements, `s_waitcnt`, branchements | | hors champ | 64 bits, mémoire, flot de contrôle |

## 3. Ce qui a été ajouté à la table

103 entrées (`table.rs` `more`), sources lues le 2026-12-10 : gem5 (`vop1.cc`, `vop2.cc`, `vop3.cc`, `vop3p.cc`, `vopc.cc`, `sop1.cc`, `sop2.cc`, `sopc.cc`, branche `stable`), LLVM (`AMDGPUInstCombineIntrinsic.cpp`, `VOP2Instructions.td`, `VOP3Instructions.td`, `IntrinsicsAMDGPU.td`, `AMDGPUUsage`), et, pour T3/C4, C1, C2 et les NaN, le document `docs/viper/nuit/references-isa.md` de la branche `viper/night` (XML MR-ISA d'AMD, rocjitsu), cité comme il les rapporte. Aucune entrée ne vient du code du traducteur ; quand le traducteur dit autre chose, c'est un contre-exemple.

| Famille | Entrées | Sources |
|---|---|---|
| Entier et logique | `v_subrev_nc_u32`, `v_not_b32`, `v_xnor_b32`, `v_add3_u32`, `v_lshl_add_u32`, `v_add_lshl_u32`, `v_lshl_or_b32`, `v_and_or_b32`, `v_or3_b32`, `v_xor3_b32`, `v_xad_u32`, `v_min3/max3_i32/u32`, `v_med3_i32/u32` | gem5 ; LLVM (`smed3`, `umed3`) ; `v_xor3_b32` sans source lue |
| Multiplications | `v_mul_hi_u32/i32`, `v_mul_u32_u24`, `v_mul_i32_i24`, `v_mul_hi_u32_u24`, `v_mul_hi_i32_i24`, `v_mad_u32_u24`, `v_mad_i32_i24` | gem5, LLVM (`mulhu`, `mulhs`, `AMDGPUmul_u24`...) |
| Champs de bits | `v_bfi_b32`, `v_bfm_b32`, `v_alignbit_b32` (LLVM : `fshr`), `v_perm_b32`, `v_bcnt_u32_b32`, `v_bfrev_b32`, `v_ffbh_u32`, `v_ffbl_b32`, `v_ffbh_i32` | gem5 (aides de `v_perm` et `v_ffb*` non lues : « consistent ») |
| Flottant | `v_subrev_f32`, `v_min3/max3_f32`, `v_med3_f32`, `v_floor/ceil/trunc/rndne_f32`, `v_fract_f32`, `v_rcp_f32` | gem5, LLVM (`fmed3`, `fract`, `rcp`) |
| Conversions | `v_cvt_flr_i32_f32`, `v_cvt_rpi_i32_f32`, `v_cvt_f32_ubyte0..3`, `v_cvt_pkrtz_f16_f32` | gem5, LLVM (`cvt_pkrtz` : vers zéro) |
| Legacy, mixte | `v_mad_legacy_f32`, `v_fma_mix_f32` | gem5, LLVM, XML, rocjitsu |
| Retenues | `v_add_co_u32`, `v_sub_co_u32`, `v_subrev_co_u32`, `v_sub_co_ci_u32`, `v_subrev_co_ci_u32` | gem5 |
| Compares par classe | `v_cmp_class_f32`, `v_cmpx_class_f32` | gem5 (bits des classes), LLVM (`is.fpclass`) |
| Scalaires | `s_sub_u32/i32`, `s_addc_u32`, `s_subb_u32`, `s_mul_i32`, `s_mul_hi_u32/i32`, `s_min/max_i32/u32`, `s_orn2/nand/nor/xnor_b32`, `s_absdiff_i32`, `s_bfm_b32`, `s_bfe_i32`, `s_not_b32`, `s_abs_i32`, `s_brev_b32`, `s_bcnt0/1_i32_b32`, `s_ff1_i32_b32`, `s_flbit_i32(_b32)`, `s_sext_i32_i8`, `s_bitset0/1_b32`, `s_bitcmp0/1_b32`, `s_cmp_*_i32/u32` | gem5 |

Nouvelles primitives (`spec.rs`) : arrondis, `Fract`, `Rcp`, `Clamp`, `F32ToF16Rtz`, comptes et recherches de bits, `MulHiU/I`, `Omod`, `Perm`, `FMed3`. Les modificateurs ne sont pas des entrées : `Modifiers::apply` ajoute à l'expression d'une entrée la conversion des demi-flottants (`v_fma_mix_f32`), `abs` puis `neg` en bits, puis `omod`, puis `clamp`, et refuse ce qui n'a pas de sens (modificateur de source sur un opérande entier, modificateur de sortie sur un résultat qui n'est pas un f32).

Désaccords gardés explicites dans les entrées (`Status::Differs` et `open`) :

- `v_fract_f32` : le texte de l'ISA (cité par gem5) donne `S0 - floor(S0)` ; le code de gem5 garde le signe (`modf`) ; LLVM dit l'instruction SI/CI fautive (1,0 possible, infinis) et celle de VI propre à `fract` d'OpenCL, qui reste sous 1. L'entrée suit le texte de l'ISA.
- `v_med3_f32` : NaN selon LLVM avec IEEE clair ; zéros ordonnés comme `v_min_f32` ; rocjitsu déclare -0 sous +0 mesuré sur gfx1010/1030.
- `v_subb` et `s_subb_u32` : gem5 compare `S1 + borrow` sur 32 bits (S1 = 0xFFFFFFFF, borrow 1 : pas d'emprunt) ; l'entrée prend l'emprunt de la vraie différence.
- `v_cmp_class_f32` : gem5 ne distingue pas NaN signalant et silencieux.
- `v_mul_legacy_f32`, `v_mac_legacy_f32`, `v_mad_legacy_f32`, `v_min_f32`, `v_max_f32` : témoins ajoutés pour C1, C2, T3/C4 et N2 (section 8).

## 4. Résultats par famille

Colonnes : formes prouvées, liberté de l'hôte seulement, réfutées, inconnues, hors domaine, non traduites ; « titre » : prouvées sous le MODE du titre ; s : temps de solveur cumulé.

| Famille | Opcodes | Formes | Prouvées | Liberté | Réfutées | Inconnues | Hors dom. | Non trad. | Titre | s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Entier et logique (3 opérandes compris) | 30 | 60 | 60 | 0 | 0 | 0 | 0 | 0 | 60 | 3 |
| Champs et comptes de bits | 11 | 22 | 22 | 0 | 0 | 0 | 0 | 0 | 22 | 2 |
| Multiplications entières (lo, hi, 24 bits) | 9 | 18 | 14 | 0 | 0 | 0 | 0 | 4 | 14 | 1 |
| Retenues (VCC, SGPR) | 6 | 12 | 12 | 0 | 0 | 0 | 0 | 0 | 12 | 1 |
| Compares vers VCC et SGPR | 27 | 68 | 68 | 0 | 0 | 0 | 0 | 0 | 68 | 7 |
| Compares vers EXEC (`v_cmpx`) | 27 | 27 | 27 | 0 | 0 | 0 | 0 | 0 | 27 | 3 |
| `v_cndmask_b32` | 1 | 3 | 2 | 0 | 1 | 0 | 0 | 0 | 2 | 1 |
| Scalaires, ALU (SCC) | 41 | 69 | 65 | 0 | 0 | 0 | 0 | 4 | 65 | 5 |
| Scalaires, compares (SCC) | 14 | 14 | 14 | 0 | 0 | 0 | 0 | 0 | 14 | 1 |
| Lanes et EXEC (`v_readfirstlane_b32`, `s_and_saveexec_b32`) | 2 | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 2 | 0 |
| Flottant f32 (add, sub, mul, min, max, min3, max3, med3) | 9 | 54 | 12 | 24 | 18 | 0 | 0 | 0 | 12 | 48 |
| Conversions et arrondis | 18 | 67 | 30 | 19 | 18 | 0 | 0 | 0 | 34 | 47 |
| Réciproque | 1 | 6 | 0 | 4 | 2 | 0 | 0 | 0 | 0 | 48 |
| Multiplications-additions (`v_fma_mix_f32` compris) | 5 | 26 | 3 | 15 | 7 | 1 | 0 | 0 | 3 | 246 |
| Produit legacy et multiplications-additions legacy | 3 | 23 | 12 | 3 | 8 | 0 | 0 | 0 | 12 | 38 |
| **Total** | **204** | **471** | **343** | **65** | **54** | **1** | **0** | **8** | **347** | **450** |

Lecture par famille :

- **Entier, bits, retenues, compares, scalaires, lanes** : tout ce que le traducteur prend est prouvé, VCC, SGPR de masque, EXEC et SCC compris. Les 8 formes non traduites sont des refus nommés du traducteur : `v_mul_hi_u32_u24`, `v_mul_hi_i32_i24` (4 formes), `s_absdiff_i32` (2), et le SCC de `s_add_i32` et `s_sub_i32` (« the carry of a scalar operation », le résultat seul est prouvé).
- **Flottant** : les formes nues et avec `neg`/`abs` sont prouvées ; `clamp` est une liberté (signe du zéro de Saturate) ; `min`/`max`/`min3`/`max3`/`med3` sont des libertés sous le MODE du titre (zéros de FMin/FMax) ; toutes les formes `mul:2` et `div:2` sont réfutées (O1/O2).
- **Conversions et arrondis** : `v_cvt_u32_f32`, `v_cvt_i32_f32`, `v_cvt_flr_i32_f32`, `v_cvt_rpi_i32_f32` sont des libertés (hors plage ; prouvées sur l'hôte strict qui sature comme D3D) ; arrondis, `ubyte`, `pkrtz`, conversions vers f32 prouvés ; `v_fract_f32` réfuté (F3) ; OMOD réfuté (O1, et O2 sauf les conversions d'entiers, exactes sous le MODE du titre).
- **Réciproque** : la table prend le quotient correctement arrondi, l'hôte une division à deux flottants près : liberté. La vraie instruction est approchée à un ULP (AMD) : la table elle-même est inexacte ici, voir section 9 (P8).
- **Multiplications-additions** : `v_fma_f32`, `v_fmac_f32`, `v_fma_mix_f32` sont exactes seulement si FMad fusionne (liberté ; la RX 6700 XT ne fusionne pas, constat L1). Une forme reste inconnue : `v_fma_mix_f32` aux trois sources demi-flottantes basses (délai de 20 s, deux fois).
- **Legacy** : produit, `v_mac_legacy_f32` et `v_mad_legacy_f32` prouvés sous la lecture GFX10.1 de la table, réfutés sous la lecture GFX10.3 (T3/C4).

`per operation` (chaque opération de l'hôte choisit ses dénormaux) réfute 199 des 221 formes flottantes : c'est la liberté de DXIL `any`, que les modules du traducteur laissent ouverte (constat déjà fait dans `preuves-smt.md`, sonde S2). `DX10_CLAMP clear` réfute les 23 formes à `clamp` : la traduction suppose DX10_CLAMP posé (NaN rendu 0, comme Saturate) ; VIper ne lit pas ce bit dans les enregistrements de programme du titre (seulement FLOAT_MODE).

## 5. Contre-exemples et classement

Chaque contre-exemple est gardé au corpus, un par opcode et par classe : `crates/larp-shader/difftest/corpus/tv/` (62 fichiers : le programme console en mots et désassemblé, l'instanciation, les entrées, ce que la console donne). `the_counterexamples_are_kept` les rejoue : une réfutation doit le rester à ses entrées avec la même valeur console, une forme gardée comme prouvée (F1 corrigé) doit le rester. Chaque programme est déjà minimal : l'instruction sous test et la plus petite observation.

| Classe | Formes | Exemple (entrées, console, hôte) | Nature |
|---|---:|---|---|
| F1, produit legacy par une constante dénormale | 1 (corrigée) | `v_mul_legacy_f32 v8, 1, v2`, v2 = NaN, MODE du titre : console +0, hôte NaN | **défaut du traducteur, corrigé** (section 6) |
| O1/O2, OMOD | 46 | `v_add_f32 v8, v1, v2 mul:2` ; gardés : v1 = 0x007FFFFF, v2 = 1,0 : console 1,0 (OMOD ignoré), hôte 2,0 ; vidés : v1 = -0, v2 = 0x80000001 : console +0, hôte -0 | question de MODE et de spécification (section 8.3), hypothèse et sonde P2 |
| F3, `v_fract_f32` | 4 | v1 = 0x80000001 (ou -2^-30) : console 1,0, hôte 0x3F7FFFFF | question de spécification : l'entrée (texte de l'ISA) ou le traducteur (borne sous 1, comme LLVM) ; sonde P1 |
| F4, `v_div_fmas_f32` | 1 | v1 = 0x007FFFFF, v2 = 0x7F7FFFFF, v3 = -1,0, VCC posé : console fma × 2^32, hôte × 2^-64 | question de spécification ; absent du titre (0 occurrence) ; sonde P4 |
| T5, modificateurs de `v_cndmask_b32` | 1 | `v_cndmask_b32 v8, -v1, abs(v2), s20`, MODE du titre : v1 = 0x007FFFFF : console 0x807FFFFF (déplacement de bits), hôte 0x80000000 (`-0 - x` vide le dénormal) ; dénormaux gardés : v1 = 0x7FFFFFFF : signe du NaN | **inexactitude du traducteur** probable (section 7.2) |
| T3/C4, lecture GFX10.3 | 2 | `v_mad_legacy_f32`, v1 = -3,4e38, v2 = 2, v3 = 3,4e38 : fusionné -3,4e38, traduit -inf | suspect principal (section 7.1) |
| Liberté : FMad | 14 | v1 = 0x007FFFFF, v2 = 0,5, v3 = 0x007FFFFF : fusionné 0x00BFFFFE, non fusionné 0x00BFFFFF | liberté de DXIL, réalisée sur la carte (L1) |
| Liberté : zéros de FMin/FMax | 15 | `v_max_f32`, MODE du titre, v1 = 0x00000020 (vidé à +0), v2 = -0 : console +0, hôte -0 | liberté de DXIL |
| Liberté : Saturate | 19 | `v_add_f32 ... clamp`, -0 + -0 : console -0 (l'entrée garde le signe d'un zéro), hôte +0 | liberté de D3D ; le `clamp` de la console sur -0 n'est pas établi non plus |
| Liberté : conversions hors plage | 12 | `v_cvt_u32_f32`, -1,0 : console 0, hôte quelconque | liberté de LLVM (`fptoui`) ; D3D sature (F7, déjà vérifié sur la carte selon `lower.rs`) |
| Liberté : division | 4 | `v_rcp_f32`, résultat à deux flottants du quotient | liberté de D3D (2,5 ULP) |
| Liberté : NaN | 1 | `v_cvt_f16_f32 v8, -abs(v1)`, v1 NaN : console 0xFE00, hôte 0x7E00 | signe d'un NaN que `-0 - x` ne fixe pas |
| Inexact par conception (opt-in) | 0 nouvelle | `LARP_FMA_FORM=split/fast`, `LARP_LEGACY_MUL_FORM=masked/fast` | déjà dans `preuves-smt.md`, sections 4 et 7 |

Aucun contre-exemple ne relève d'un défaut de l'interpréteur ou de la spécification qui soit établi : F3 et F4 sont des désaccords de sources, tranchés par la carte seulement.

## 6. Défaut corrigé : F1

**Constat** (`preuves-smt.md`, section 6) : `legacy_mul` ne testait que l'autre facteur quand l'un était une constante « finie et non nulle » ; un dénormal l'est, et les entiers en ligne 1 à 64, lus comme flottants, sont des dénormaux. Sous le MODE du titre (dénormaux f32 vidés), si la console teste le zéro après avoir vidé ses entrées (C2), `v_mul_legacy_f32 v8, 1, v2` donne +0 sur la console et `+0 × v2` sur l'hôte : -0 pour v2 négatif, NaN pour v2 infini ou NaN.

**Pourquoi le corriger maintenant** : C2 ne repose plus sur rocjitsu seul. LLVM (`fmul_legacy.ll` : en mode preserve-sign, un dénormal est un « zéro logique »), le repli de constantes de NIR et une capture RDNA 1 de l'opcode voisin `v_mad_legacy_f32` (rocjitsu) vont dans le même sens ; aucune source ne soutient l'ordre inverse. Pas de capture RDNA 2.

**Correctif** (`6fd286ef`, `lower.rs` `legacy_mul`) : le raccourci ne prend que les constantes normales (`f32::is_normal`) ; une constante dénormale garde la garde générale `min(|a|, |b|) == 0`.

**Preuves et régressions** : `a_legacy_product_by_a_denormal_constant_is_exact_with_the_titles_mode` (autrefois ignoré, il échouait) prouve la traduction exacte dénormaux gardés et sous le MODE du titre, la réfute sous C2 inversée (console -0, hôte +0, v1 = 0x80000001), tient la lecture contre `dxil.rs` et `console.rs`, et prouve que la colonne émise est la garde `minabs` par la constante 2^-149 ; `a_denormal_constant_factor_keeps_its_guard` le vérifie sans solveur (un `FMin` pour 1 et pour 64, aucun pour 2,0) ; `corpus/tv/v_mul_legacy_f32-f1-fixed.txt` le garde prouvé. Coût : une comparaison et un minimum de plus pour un produit par 1 à 64. Le cache de shaders du propriétaire est invalidé une fois par ce commit.

**Hypothèse inscrite** : C2. Si la console testait le zéro avant de vider (aucune source), toutes les gardes seraient fausses pour un opérande dénormal (section 4 de `preuves-smt.md`), et le raccourci d'avant aurait été juste pour une constante dénormale. Sonde P5.

## 7. Traductions suspectes

### 7.1 T3/C4 : `v_mac_legacy_f32` et `v_mad_legacy_f32`, suspect principal

**Les deux lectures.** Le décodeur de VIper nomme VOP2 0x06 et VOP3 0x106 `v_mac_legacy_f32`, VOP3 0x140 `v_mad_legacy_f32`, d'après la colonne `gfx10` unique d'ACO, qui confond GFX10.1 et GFX10.3. Sur GFX10.3, le guide RDNA 2, le XML MR-ISA, LLVM et rocjitsu disent que ces créneaux sont `v_fmac_legacy_f32` et `v_fma_legacy_f32`, **fusionnés** : `(a ou b nul) ? +0 + c : fma(a, b, c)` (LLVM écrit `+0 + c` plutôt que `c` à cause de -0 ; une capture RDNA 1 de `v_mad_legacy_f32` donne +0 pour `(-0) × 1 + (-0)`). La table, l'interpréteur `console.rs` (qui n'a pas ces opcodes) et le traducteur (`lower.rs`, garde puis `fadd`) suivent tous la lecture GFX10.1, arrondie deux fois. Les deux lectures sont instanciées : la table est prouvée (lecture GFX10.1), la lecture fusionnée (`smt_fp::fused_legacy`) réfutée, avec v1 = -3,4e38, v2 = 2, v3 = 3,4e38 (fusionné -3,4e38, traduit -inf : le produit déborde) ou un dernier bit sur des dénormaux.

**Usage du titre** : 22 823 instructions statiques en VOP3 0x140 (0,060 %), aucune en VOP2 0x06 ni en VOP3 0x106. Les tables publiées ne donnent pas `v_mac_f32` (VOP2 0x1F) ni `v_mad_f32` (VOP3 0x141), qui n'existent que sur GFX10.1 : leur absence dans le code du titre serait un indice fort que la console est GFX10.3 pour ces créneaux (recensement à faire, comptes seulement).

**Ce qu'une traduction exacte demanderait.** DXIL n'a pas de fma f32 exacte : `dx.op` FMad peut fusionner ou non (la carte ne fusionne pas), `dx.op` Fma n'existe qu'en double.

| Option | Exactitude | Coût estimé |
|---|---|---|
| FMad (comme `v_fma_f32`) | exacte seulement si le pilote fusionne ; inexact sur la RX 6700 XT | 1 instruction + garde legacy |
| Double précision, somme puis `fptrunc` | double arrondi : faux dans de rares cas (somme f64 arrondie sur un milieu f32) | ~6 instructions dont 3 f64 (débit f64 au 1/16 sur RDNA 2) |
| Double précision avec arrondi impair émulé (TwoSum exact en f64, puis bit de poids faible forcé à 1 si inexact, puis `fptrunc` au plus proche) | exacte (53 ≥ 24 + 2), à vider soi-même en f32 pour le MODE du titre (entrées et sortie) | ~15 à 20 instructions dont ~8 f64 ; exige la capacité « double » du shader |
| Émulation entière de la fma | exacte | 50 à 80 instructions entières |
| Garder la lecture GFX10.1 (actuel) | exacte seulement si la console est GFX10.1 pour ces créneaux | 0 |

Rien n'est changé dans le traducteur : aucune forme à la fois exacte et bon marché n'est prouvée. Préalable à tout choix : le recensement ci-dessus, puis, si la console est GFX10.3, l'option « arrondi impair » derrière un interrupteur, prouvée par `smt_tv` contre `fused_legacy` avant d'être mesurée.

### 7.2 T5 : modificateurs de source de `v_cndmask_b32`

La console déplace des bits : `-x` et `|x|` y sont un retournement et un effacement du bit de signe, sans MODE (LLVM replie `select(c, fneg x, y)` sur ce modificateur, ce qui suppose cette lecture ; rocjitsu déclare que NEG retourne le signe d'un NaN). La traduction écrit `-x` comme `-0 - x`, une opération flottante : sur un hôte qui vide les dénormaux (le MODE du titre apparié), un dénormal devient -0, et sur un NaN le signe est libre. Contre-exemple au corpus (`v_cndmask_b32-t5-modifiers.txt`). Correctif possible et peu coûteux : lire les modificateurs de `v_cndmask_b32` en entiers (`xor`, `and` après `bitcast`). Non appliqué : l'impact sur le titre est faible (les valeurs qui arrivent à `v_cndmask_b32` sortent en général d'opérations déjà vidées) et la part des `v_cndmask_b32` VOP3 qui portent `neg`/`abs` n'est pas recensée. Sonde P3.

## 8. Règles NaN, OMOD, deux NaN (preuves de `references-isa.md`)

### 8.1 NaN produit et sNaN

`spec.rs` gardait la convention des trois interpréteurs : premier NaN opérande rendu silencieux, sinon 0x7FC00000. rocjitsu déclare des captures RDNA 1 et RDNA 2 où, MODE.IEEE clair, un NaN opérande passe tel quel (sNaN compris) et le NaN produit est 0xFFC00000 (aussi dans les exemples du guide). Les deux lectures sont maintenant un paramètre du MODE (`smt_expr::Nan::{Harness, Captured}`), testées sur des valeurs (`the_nan_rules_and_the_output_modifier`). Les interpréteurs gardent la convention commune, nécessaire à leurs comparaisons croisées. Effet sur les verdicts : aucun, une sortie flottante se compare comme flottant (tout NaN égale tout NaN) ; une sortie entière qui porterait des bits de NaN serait concernée.

### 8.2 Deux NaN dans `v_min_f32`, `v_max_f32` (N2)

La table suit le pseudo-code du guide (src1) ; rocjitsu déclare src0 sur RDNA 1 à 3. `Nan::Captured` instancie src0. Le désaccord N2 entre la table et `console.rs` s'étend à `v_min3_f32`, `v_max3_f32`.

### 8.3 OMOD (O1, O2)

Le guide (6.2.2, tel que `references-isa.md` le lit) : OMOD est ignoré si les dénormaux de sortie sont permis ou si IEEE vaut 1, et rend +0 pour -0 ; ACO et LLVM le disent aussi ; rocjitsu le confirme sur RDNA 2 pour f16, le contredit sur RDNA 1 (IEEE seul). La primitive `Omod` suit le guide. Le traducteur multiplie toujours et garde -0. Deux constats : **O1**, dénormaux gardés, OMOD devrait ne rien faire (sans effet sur le f32 du titre, dont les dénormaux sont vidés) ; **O2**, MODE du titre, `-0 × 2` devrait donner +0. O2 concerne le titre. Correctif possible : `r == 0 ? +0 : r × k` ; non appliqué, faute de capture f32 sur RDNA 2. Sonde P2. Part des instructions du titre portant OMOD : à recenser.

### 8.4 DX10_CLAMP

La traduction de `clamp` (Saturate) rend 0 pour un NaN, ce que fait la console si MODE.DX10_CLAMP est posé (défaut de LLVM pour GFX9 à 11). Ce bit est dans `SPI_SHADER_PGM_RSRC1`, que VIper ne lit pas ; avec lui clair, les 23 formes à `clamp` sont réfutées. Le signe du zéro de `clamp` (-0 gardé dans l'entrée, comme le repli de constantes de LLVM) n'est établi par aucune source.

## 9. Sondes proposées

Aucune n'est implémentée. D3D12 n'atteint une instruction que si le pilote l'émet (vérifier dans la liste RGA) ; les questions de MODE exigent de l'ISA brut (HIP, ou Linux avec ROCm), comme le note `references-isa.md`, section 5.

| Sonde | Question | Programme et entrées | Lecture des résultats |
|---|---|---|---|
| P1 | F3, `v_fract_f32` sous 1 ? | D3D12 : `frac(x)` en bits, x = -2^-30 (0xB0800000, normal), 0x80000001, ±inf, NaN ; vérifier que RGA montre `v_fract_f32` | 0x3F800000 : le texte de l'ISA tient, la borne du traducteur est inexacte ; 0x3F7FFFFF : l'entrée doit borner, le traducteur a raison. Infinis : NaN ou ±0 tranche l'autre point |
| P2 | O1/O2, OMOD | HIP : `v_add_f32_e64 v0, v1, v2 mul:2` sous MODE vidé puis gardé (`s_setreg`), IEEE 0 et 1 ; (1,0 + 0x007FFFFF) et (-0 + -0), aussi `div:2` | 2,0 en gardé : O1 faux (OMOD appliqué) ; +0 pour -0 en vidé : O2 confirmé, corriger le traducteur ; -0 : O2 faux |
| P3 | T5, modificateurs de `v_cndmask_b32` | HIP : `v_cndmask_b32_e64 v0, -v1, v2, s[0:1]`, v1 = 0x007FFFFF et 0x7FFFFFFF, MODE vidé ; et la traduction sur la carte par D3D12 | 0x807FFFFF / 0xFFFFFFFF : déplacement de bits confirmé, corriger le traducteur ; 0x80000000 : la console vide aussi |
| P4 | F4, échelle de `v_div_fmas_f32` | D3D12 : division `precise` dont RGA montre `v_div_scale`/`v_div_fmas`/`v_div_fixup` ; quotients aux exposants extrêmes ; sinon HIP direct, VCC posé, (0x007FFFFF, 0x7F7FFFFF, -1,0) | × 2^32 : la table ; × 2^±64 selon l'exposant de S2 : le traducteur ; sans effet sur le titre |
| P5 | C2, ordre test du zéro / mise à zéro | HIP : `v_mul_legacy_f32 v0, 0x00000001, -1.0` et `0x00000001 × +inf`, MODE f32 vidé | +0 et +0 : C2 (après) ; -0 et NaN : test avant, revenir sur F1 |
| P6 | T3/C4 sur la carte | HIP : VOP3 0x140, (-3,4e38, 2, 3,4e38) et (0x007FFFFF, 0x7F7FFFFF, 1,0) | -3,4e38 : fusionné sur gfx1031 (attendu) ; -inf : arrondi double. Ne dit rien de la console : le recensement de 7.1 reste nécessaire |
| P7 | libertés réalisées par la carte | D3D12 : `saturate(-0.0)`, `min(-0.0, 0.0)`, `max(0.0, -0.0)`, `asuint(-x)` d'un NaN | dit quelle liberté la RX 6700 XT prend ; ne tranche pas la console |
| P8 | précision de `v_rcp_f32` | D3D12 ou HIP : balayage des 2^32 entrées de `rcp` si RGA montre l'instruction seule | écart au quotient correctement arrondi : à mettre dans l'entrée (aujourd'hui exacte) |

## 10. Coûts

z3 5.5.0, délai 20 s par question (`LARP_SMT_TIMEOUT_MS`), Mac à 8 cœurs, compilation `--release`.

| Mesure | Valeur |
|---|---|
| Formes, instanciations | 471, 1 392 |
| Solveur cumulé, balayage complet | 450 à 554 s selon la charge de la machine |
| Temps réel du balayage (8 fils) | 108 à 117 s |
| Par forme | médiane 0,09 s, 90e centile 1,5 s, maximum 73 à 80 s (la forme inconnue) |
| Par instanciation | médiane 0,05 s |
| Familles les plus chères | multiplications-additions (246 s cumulées), flottant f32 (48 s), réciproque (48 s), conversions (47 s) |
| Tests par défaut ajoutés | `the_quick_forms_are_decided` (30 formes, 1 s), `the_counterexamples_are_kept` (62 programmes, 1 s), F1 (< 1 s), NaN et OMOD (< 1 s) |
| `cargo test -p larp-shader` (Mac, `LARP_SMT_REQUIRED=1`) | 44 s au commit F1, 51 à 60 s ensuite selon la charge (199 réussis, 9 ignorés) |

Deux aides au solveur ajoutées, toutes deux sûres : les opérations flottantes lues d'abord toutes comme fonctions inconnues (somme, différence, produit, fma, quotient) avec un dixième du délai, puis sommes et produits seuls, puis la recherche par paliers ; et, des deux côtés, la négation et la valeur absolue écrites comme `fp.neg` et `fp.abs` (la console les avait en bits, l'hôte en `-0 - x`). Entre le premier balayage et le dernier, avec ces aides et les autres corrections du modèle (refus des modificateurs sans objet, bits littéraux d'EXEC gardés littéraux), les inconnues sont passées de 11 à 1 et le temps cumulé de 1 340 s à 450 s.

## 11. Verdicts lisibles par machine

Fichier : `docs/viper/nuit/tv/verdicts.json`, au format que lit le catalogue (`viper-lab verify catalog --tv <fichier>`, `apps/viper-lab/src/verify/tv.rs` de `viper/night`) : un objet `{"schema": "viper.tv/1", "run": {...}, "not_translated": [...], "verdicts": [...]}`. Un enregistrement par forme et par MODE apparié (926 pour 463 formes traduites) ; les 8 formes que le traducteur refuse sont à part, dans `not_translated`, puisque le catalogue tire lui-même ce qui est traduit et refuse un verdict `not_translated`.

```json
{"schema": "viper.tv/1", "opcode": "v_add_f32", "encoding": "VOP3", "form": "VOP3", "instruction": "v_add_f32 v8, v1, v2 mul:2",
 "source": "crates/larp-shader/vir/smt_forms.rs::every_form", "spec": "vir/table.rs `v_add_f32`: ...", "spec_status": "verified",
 "assumptions": ["console: ...", "console MODE: ...", "host: ...", "..."], "program": ["v_add_f32 v8, v1, v2 mul:2"],
 "mode": "flushed", "profile": "host denormals flushed", "verdict": "refuted", "class": "MODE question O1/O2: ...",
 "counterexample": {"column": "v8", "inputs": {"v1": "0x80000000", "...": "..."}, "console": "0x00000000", "host": "0x80000000", "host_choices": {}},
 "runs": [{"name": "flushed", "console": "flushed", "host": "host denormals flushed", "verdict": "refuted", "seconds": 0.2}], "seconds": 0.4}
```

Champs du catalogue : `schema`, `opcode` (nom du décodeur), `encoding` (classe d'encodage du décodeur : VOP3 pour une forme promue), `form` (forme du catalogue : `VOP1`, `VOP2`, `VOP3`, `VOP3B`, `VOP3P`, `VOPC`, `SOP1`, `SOP2`, `SOPC`), `verdict` (`proved`, `refuted`, `unknown`, `out_of_domain`, `host_freedom`), `assumptions`, `counterexample` (absent d'une preuve), `source` (le test qui décide), `mode` (`kept` ou `flushed`, celui du titre), `profile`. Champs ajoutés : `instruction` (plusieurs instructions d'une même forme du catalogue : modificateurs, opérandes ; le catalogue les combine, réfuté l'emportant), `spec` et `spec_status` (l'entrée de la table et ses sources), `class` (raison d'un verdict qui n'est pas une preuve), `why` (raison d'un inconnu), `program`, `runs` (les questions de ce MODE, hôte strict compris ; celles rapportées hors verdict, `per operation` et `DX10_CLAMP clear`, vont avec `kept`), `seconds`. Combiné comme le catalogue le fait, par (opcode, forme) : 255 formes du catalogue, 214 prouvées, 14 liberté de l'hôte, 27 réfutées ; VOP2 0x06 et VOP3 0x140 sortent réfutées (OMOD et lecture GFX10.3), comme le catalogue les marque déjà.

Régénérer (environ 2 minutes ; écrit aussi le corpus, sauf `LARP_TV_CORPUS=none`) :

```sh
cargo test -p larp-shader --release --lib vir::smt_forms::every_form -- --ignored --nocapture
```

`LARP_TV_JSON=<fichier>` écrit ailleurs ; `LARP_TV_CORPUS=<dossier>` écrit les contre-exemples ailleurs.

## 12. Ce qui n'est pas fait

- 64 bits : `s_mov_b64` (1,28 % du titre), `s_and_b64`, `v_lshlrev_b64`, `v_mad_u64_u32` et le reste n'ont pas d'entrée (il faudrait un opérande de deux mots dans le langage de la table).
- `v_readlane_b32`, `v_writelane_b32` : pas d'entrée (lane choisie par un opérande) ; `v_readfirstlane_b32` seul, sous l'hypothèse de première lane.
- f16 hors `v_fma_mix_f32` et `v_cvt_*_f16` : pas d'entrée ; aucune forme VOP3P empaquetée (`v_pk_*`) ; pas d'`op_sel` VOP3.
- Transcendants (`v_sqrt`, `v_rsq`, `v_exp`, `v_log`, `v_sin`, `v_cos`) : non couverts ; `v_rcp_f32` est dans la table comme quotient exact.
- Les opcodes du titre hors des 30 publiés n'ont pas pu être classés par usage (comptes non publiés).
- Une forme inconnue (`v_fma_mix_f32` aux trois sources demi-flottantes) ; un délai de 60 s la déciderait peut-être, non essayé.
- Pas de flot de contrôle, de mémoire, de wave64, d'étage pixel ; une lane seulement (thread 0).
- Les réfutations O2 et T5 ne sont pas corrigées (pas de capture RDNA 2) ; F3, F4, T3/C4 restent ouvertes.
- Le registre de désaccords et les vecteurs rocjitsu sont le travail d'un autre agent (`vir/oracle/`).
- Rien n'a tourné en CI ni sur WARP : la branche n'est pas poussée.

## 13. Statut

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| 103 entrées de table et leurs sources | oui | oui | oui : `vir::tests`, contre `console.rs` sur 183 entrées | sans objet (spécification) | non (branche non poussée) | non | oui : P1, P2, P4, P8 et les points `open` |
| 18 primitives nouvelles, encodage SMT | oui | oui | oui : 57 120 tuples contre `interp.rs` | oui (encodage tenu contre l'interpréteur) | non | sans objet | non |
| Modificateurs `neg`, `abs`, `clamp`, `omod`, demi-flottants de `v_fma_mix_f32` | oui | oui | oui | oui, dans le modèle | non | non | oui : P2 (OMOD), DX10_CLAMP |
| Côté console à une lane (masques, EXEC, SCC, constantes) | oui | oui | oui : rejoué contre `console.rs` et `dxil.rs` sur les programmes de `smt_tests.rs` | sans objet | non | sans objet | non |
| Lecture du DXIL : nouvelles opérations, constantes libres, hôte strict | oui | oui | oui | sans objet | non | non | oui : P7 (libertés réalisées par la carte) |
| Validation de 471 formes | oui | oui | oui : 343 prouvées, 65 libertés, 54 réfutées, 1 inconnue, 8 non traduites | oui, dans le modèle | non | non | oui : sections 7 à 9 |
| Verdicts JSON `viper.tv/1` | oui | oui | oui : écrit au commit `e1b360c2`, relu selon les règles du lecteur du catalogue | sans objet | non | sans objet | non |
| Corpus `difftest/corpus/tv/` (62 programmes) | oui | oui | oui : rejoué par `the_counterexamples_are_kept` | oui (chaque réfutation l'est encore à ses entrées) | non | non | oui : P1 à P6 |
| Correctif F1 du traducteur | oui | oui (`6fd286ef`) | oui : suite complète, 197 tests | oui, sous C2, MODE du titre, hôte qui vide | non | non | oui : P5 (C2) |
| Lectures NaN (convention, captures) et deux NaN | oui | oui (paramètre du MODE) | oui : sur valeurs | sans objet | non | sans objet | oui : P7 et captures rocjitsu RDNA 2 à importer |
| Lecture GFX10.3 de T3/C4 | oui | oui (lecture instanciée) | oui : réfutée | oui, dans le modèle | non | non | oui : P6 et recensement |
