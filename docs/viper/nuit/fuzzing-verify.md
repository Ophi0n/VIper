# Le fuzzer différentiel nourri par VIper-Verify

Branche `viper/fuzz-verify`, partie de `viper/night` (`c59eab43`). Commits : `0d900f09` (console tirée de la table), `7f251ada` (correctif H1 de la table), `1df9c6fc` (générateur spec), `61fffacb` (propriétés pour le solveur), `674838de` (README), `7b528d97` (chargements scalaires de tampon), `372b3e80` (corpus), `470166c9` et `88cf9b08` (deux correctifs du juge), `e2766a4f` (liste des propriétés). Rien de `crates/larp-shader/src` n'a changé : le traducteur n'est pas touché et la clé du cache des shaders non plus. Tout le code est sous `difftest/` ; côté `vir/`, des modules rendus visibles au fuzzer, `interp.rs` (pas avec modificateurs), `spec.rs`, `smt_tv.rs` (correctif H1) et un test.

Suite de [../lab/fuzzing.md](../lab/fuzzing.md), [validation-traductions.md](validation-traductions.md) et [catalogue.md](catalogue.md).

## 0. En bref

- Une seconde console, tirée de la table `vir` (210 entrées) et non écrite à la main, exécute des programmes entiers. Sur 300 programmes du générateur complet (694 dispatches comparables), elle stocke exactement ce que stocke `console.rs`.
- Un quatrième générateur, `spec` (`LARP_FUZZ_GEN=spec`, graines à partir de `0x3_0000_0000`), tire ses instructions de la table, dans les encodages que la validation SMT éprouve, pondérées par le recensement du titre, avec les valeurs spéciales de chaque primitive et les entrées de chaque contre-exemple SMT gardé. Les générateurs classique, complet et essaim sont inchangés graine pour graine.
- Couverture à 20 000 programmes, passes par défaut : instructions de la table 152 → 199 (sur 210) ; formes validées que le traducteur prend, exercées dans un programme 236 → 427 (sur 432) ; formes d'instruction distinctes 1 629 → 3 978 ; décisions du traducteur 46 → 50. Les paires consécutives baissent : 22 223 → 14 101.
- Formes nouvelles : masques SGPR, retenues, régions ouvertes par `v_cmpx`, clamp et OMOD, moitiés de `v_fma_mix_f32`, conversions vers entier gardées, chargements scalaires de tampon.
- Campagnes : 20 000 programmes spec par réglage, 0 désaccord avec les options par défaut et sous `LARP_LEGACY_MUL_PROOFS=1`, `LARP_WAVE_FLOW=proven`, `LARP_FMA_FORM=fast|split` ; `fmad` ne change aucune traduction ; `LARP_FAST_LEGACY_MUL=guarded` ajoute 5 781 constats, inexact par conception.
- Aucun défaut du traducteur trouvé. Un défaut de la table corrigé (H1 : une constante en ligne lue comme demi-flottant), une question de spécification ouverte (H2), des artefacts du générateur et du juge corrigés, des libertés de l'hôte rendues reconnaissables.
- Dix propriétés envoyées au solveur, toutes décidées comme annoncé en release avec 120 s par question ; une onzième (H1 sur `v_fma_mix_f32`) prouvée sous le MODE du titre et non décidée dénormaux gardés.

## 1. Ce qui a changé

### 1.1 Une console tirée de la table (`difftest/oracle.rs`)

Chaque instruction ALU et chaque chargement scalaire est son entrée de `vir/table.rs`, évaluée par `vir/interp.rs`, modificateurs liés par `spec.rs` (`Modifiers::apply`). Rien de `console.rs` n'est utilisé. Restent au lanceur, comme dans `console.rs` : les branchements, les accès bruts aux tampons du banc, et les opérations de masque des régions que la table n'a pas (logique 64 bits, `s_or_saveexec`). Toute autre instruction absente de la table est une erreur qui la nomme. Les deux indicateurs de `console.rs` sont repris : un flottant qui lit ou produit un dénormal dans une lane d'EXEC, une première lane lue avec EXEC vide.

La table donne une réponse là où l'hôte est libre. `Freedoms` prend le choix de la traduction, une liberté à la fois, en réécrivant l'expression de l'entrée : produit fusionné arrondi deux fois (toujours pris, c'est le FMad que `dxil.rs` ne fusionne pas), négation écrite `-0 - x`, OMOD appliqué comme sous le MODE du titre, mise à l'échelle puis zéro rendu +0 (O1 ; règle de la traduction depuis `viper/verify-fixes`), `v_fract_f32` borné sous 1 (F3), minimum ou maximum de deux NaN rendant le premier calmé (N2), moitié haute d'une constante en ligne lue comme demi valant 0 (H2).

Test `the_two_consoles_store_the_same_of_generated_programs` : 300 programmes du générateur complet, 694 dispatches comparées, aucune différence. Dispatches que la table ne peut pas exécuter : `v_mad_f32` 341, `s_movk_i32` 38, `s_sext_i32_i16` 32, `s_addk_i32` 23, `s_lshl3_add_u32` 18, `s_lshl4_add_u32` 17, `s_mulk_i32` 15, `s_lshl1_add_u32` 14, `s_lshl2_add_u32` 8. Deux constats en sortent. La table n'a pas d'entrée pour les SOPK (`spec.rs` ne lie pas SOPK), `s_lshl1..4_add_u32` et `s_sext_i32_i16` ; aucune n'est ajoutée, faute de source lue cette nuit. Et les générateurs classique et complet produisent `v_mad_f32` (VOP3 0x141), un opcode GFX10.1 que RDNA 2 ne définit pas (catalogue, section 9.6).

### 1.2 Le générateur `spec` (`difftest/pool.rs`, `gen.rs`)

**Réserve.** 198 entrées de la table sur 210. Douze en restent dehors : `s_and_saveexec_b32` et `_b64` (tête des régions), `s_load_dword`, `_x2`, `_x8` (mémoire du titre : le banc n'en a qu'une page, la table des descripteurs), `s_load_dwordx4` (chargements de descripteurs du début), `s_buffer_load_dword` (instruction à part, 1.4), `v_readfirstlane_b32` (instruction à part), `v_div_fmas_f32` (F4 ouvert, absent du titre), et trois que le traducteur refuse : `v_mul_hi_u32_u24`, `v_mul_hi_i32_i24`, `s_absdiff_i32`.

**Formes.** Celles que `vir/smt_forms.rs` valide : VOP1, VOP2, VOP3, VOP3B, VOP3P, VOPC vers VCC, vers un masque SGPR ou vers EXEC, SOP1, SOP2, SOPC. Un gabarit par entrée et par encodage, naturel et VOP3 (`.e64`) pour un opcode VOP1, VOP2 ou VOPC. Au démarrage, chaque forme validée est traduite par le traducteur livré ; l'univers de couverture est l'ensemble des clés des formes qu'il prend, 432. Une clé dit l'instruction, l'encodage, la nature de chaque opérande (VGPR, SGPR, VCC, EXEC, constante) et les modificateurs.

**Poids.** 4 par gabarit, plus 1 par 20 000 instructions du recensement du titre (`docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json`, 37 lignes) pour le couple mnémonique et classe d'encodage. `v_mul_legacy_f32` VOP2 pèse ainsi plus de 100.

**Modificateurs.** Sur une forme VOP3 ou VOP3P qui les admet, selon les règles de `Modifiers::refused` : un genre à la fois le plus souvent (`neg`/`abs` 30 %, clamp 15 %, OMOD 20 %, mélanges 10 %), les moitiés et `op_sel` de `v_fma_mix_f32`, le masque de retenue d'une forme VOP3B (VCC, `s20` ou `s22`).

**Opérandes.** La distribution du générateur complet, puis la moitié des constantes et 12 % des registres remplacés par une valeur spéciale de l'instruction ; la deuxième source d'une forme VOP2 ou VOPC naturelle est un VGPR le plus souvent ; une fois sur six la forme des formes validées (un SGPR puis des VGPR) ; une seule constante littérale ; aucune en VOP3P. Deux masques SGPR (`s20`, `s22`, paires en wave64) sont posés au début par deux compares quand une instruction en lit un, et suivis comme VCC (`Alike`).

**Conversions vers entier.** `v_cvt_i32_f32`, `v_cvt_flr_i32_f32`, `v_cvt_rpi_i32_f32` et `v_cvt_u32_f32` portent leur garde (`.guard`) : `v_max_f32` puis `v_min_f32` dans la destination, vers [-2147483520, 2147483520] (négation comprise) ou [-0,5 ; 4294967040] sans négation pour `u32`. Hors plage, l'hôte choisit et `dxil.rs` ne donne rien.

**Noms.** Les marques s'ajoutent au nom : `.negN .absN .clamp .omodN .hiN .selN .sdstN .e64 .guard`. Le texte du corpus des autres générateurs ne change pas. Le test `the_generators_make_the_programs_they_made` fige l'empreinte des 600 premiers programmes classiques, complets et d'essaim, vérifiée identique sur le commit précédent. Un programme spec dépend du recensement et des fichiers de contre-exemples : les changer change le programme d'une graine.

### 1.3 Valeurs spéciales et contre-exemples

Chaque primitive d'une entrée apporte ses bords. Flottants : ±0, ±inf, NaN calmes et signalants des deux signes avec charge, dénormaux, plus petit normal, plus grand fini, ±1, ±0,5, juste sous ±1, 1,5, 2,5, 2^23 et voisins, 2^-24, 65504, 65520, 65536, ±2^31, 2^32. Décalages : 0, 1, 15, 16, 31, 32, 33, 63, 64, -1. Champs de bits aux bornes (largeurs 32 et 64 de `s_bfe`), 24 bits, bornes entières, demi-flottants dans les deux moitiés, sélecteurs de `v_perm_b32`, masques de `v_cmp_class_f32`. S'y ajoutent les entrées de chaque fichier de `difftest/corpus/tv/` et de chaque contre-exemple de `docs/viper/nuit/tv/verdicts.json`, par opcode. Ces valeurs nourrissent les constantes de l'instruction et, pour les programmes spec, deux dispatches sur quatre (v1 à v3, s0 à s3).

### 1.4 Formes de programmes

Ajouté : compares vers masques SGPR lus par `v_cndmask_b32` VOP3, par les retenues et par les régions ; retenues en entrée et en sortie par VCC ou par un masque ; régions ouvertes par `v_cmpx` (forme `cmpx`, avec ou sans autre côté) ; clamp et OMOD ; moitiés de `v_fma_mix_f32` ; conversions gardées ; chargement scalaire `uniform sN, colonne, index` (`s_buffer_load_dword` du tampon d'entrée par son descripteur, une valeur pour toute la vague, 30 % des chargements spec). Le titre emploie `s_buffer_load_dword` 525 239 fois (1,39 %) ; seule la forme dword est générée.

| Hors du générateur | Raison |
|---|---|
| `v_readlane_b32`, `v_writelane_b32` | pas d'entrée de table |
| LDS (`ds_*`) | ni `dxil.rs` ni `console.rs` ; pas de barrière dans `dxil.rs` |
| images, samplers | aucun interprète n'a de descripteur d'image |
| `s_load_dword*` de mémoire du titre | le banc n'en a qu'une page ; `LARP_SCALAR_MEMORY` reste couvert par la seule fixture |
| 64 bits (`s_mov_b64`...) | pas d'entrée de table |
| SDWA, DPP | refusés par la table et par `console.rs` |
| `v_div_fmas_f32` | F4 ouvert, absent du titre |
| conversion vers entier depuis un SGPR | la garde est vectorielle |
| `s_buffer_load_dwordx4` et plus | non fait |
| vague 64 exécutée en deux vagues hôtes de 32 | `dxil.rs` sans barrière |
| variantes métamorphiques des programmes spec | les transformations ne connaissent ni masques ni retenues |

### 1.5 Le juge

Un programme est tenu à la console de la table si sa graine est spec ou s'il contient ce que seul le générateur spec fait (`spec_only`) ; sinon à `console.rs` comme avant, et les verdicts des autres générateurs restent ceux d'avant (la campagne du générateur complet redonne les chiffres de fuzzing.md à l'unité). Là où `console.rs` exécute aussi un programme tenu à la table, les deux consoles sont comparées ; une différence est la décision `the two consoles differ`, pas un verdict du traducteur.

Zones connues nouvelles :

| Zone | Comment elle est reconnue |
|---|---|
| quel zéro FMin et FMax donnent | `dxil.rs` rend la valeur indéfinie ; le module est relancé avec ces zéros ordonnés comme la console (`ordered_zeros`), un choix de l'hôte nommé |
| bits d'un NaN | chaque mot qui diffère est un NaN des deux côtés |
| O1, F3, N2, H2 | la console de la table, relancée avec le choix de la traduction, stocke ce que stocke la traduction |
| plusieurs à la fois | toutes ces libertés ensemble |

Choix d'hôte nouveau : « division correctly rounded » pour `v_rcp_f32`. Depuis `88cf9b08`, une zone connue vaut aussi à des bits de NaN près, après les attributions exactes.

### 1.6 Le compte

`census.rs` compte en plus les instructions de la table (sur 210), les formes validées présentes dans un programme (sur 432), et toutes les formes d'instruction, lues sur le programme console décodé entier (début, têtes de régions et compteurs compris). Le JSON gagne `instruction_forms` et `validated_forms_never_compared`.

## 2. Couverture avant et après

20 000 programmes chacun, passes par défaut, commit `88cf9b08`.

| | complet (avant) | spec (après) |
|---|---|---|
| instructions de la table : générées / comparées / en accord complet | 152 / 152 / 150 (sur 210) | 199 / 199 / 196 |
| formes validées que le traducteur prend : générées / comparées / en accord complet | 236 / 236 / 218 (sur 432) | 427 / 427 / 294 |
| formes d'instruction distinctes | 1 629 | 3 978 |
| formes comparées avec modificateurs | `neg`/`abs` 186 | `neg`/`abs` 917, clamp 474, `mul:2` 302, `mul:4` 288, `div:2` 283, moitiés 178, `op_sel` 93 |
| paires consécutives générées / comparées | 22 223 / 21 887 | 14 101 / 13 652 |
| formes de programmes | 19 | 21 (région `cmpx`, chargement scalaire) |
| décisions du traducteur | 46 | 50 (Frc `unary.f32#22`, Saturate `unary.f32#7`, et deux décisions de compte) |

Les cinq formes validées jamais comparées : les quatre conversions vers entier depuis un SGPR et `v_div_fmas_f32`. La baisse des paires est réelle : la pondération par le recensement concentre les tirages sur les instructions du titre, et chaque programme porte des gardes et des têtes de région. Le générateur complet reste le meilleur pour les paires ; le spec pour les instructions et les formes.

Les chiffres du générateur complet sont ceux de la section 4.2 de fuzzing.md (993 refusés, 19 007 comparés, 1 701 en accord complet, 12 612 sous choix de l'hôte, 4 694 partiels à 96,1 %).

## 3. Campagnes par réglage

Générateur spec, graines `0x3_0000_0000` à `0x3_0000_4e1f`, passes par défaut et le réglage, commit `88cf9b08`, sur le Mac (110 à 350 s par campagne). La colonne par défaut est identique dans chaque campagne.

| Réglage | Générés | Refusés | Comparés | Désaccords | Accord complet | Sous choix de l'hôte | Partiel (part comparée) | Traductions changées | Constats ajoutés | Chemin ouvert, en programmes |
|---|---|---|---|---|---|---|---|---|---|---|
| options par défaut | 20 000 | 1 222 | 18 778 | 0 | 908 | 11 550 | 6 320 (94,6 %) | | | |
| `LARP_LEGACY_MUL_PROOFS=1` | 20 000 | 1 222 | 18 778 | 0 | 908 | 11 550 | 6 320 (94,6 %) | 3 738 | 0 | prouvés sans test 3 565, une comparaison 2 105, tests gardés 12 250 |
| `LARP_WAVE_FLOW=proven` | 20 000 | 1 222 | 18 778 | 0 | 908 | 11 550 | 6 320 (94,6 %) | 13 121 | 0 | forme wave-wide 13 121 |
| `LARP_FMA_FORM=fmad` | 20 000 | 1 222 | 18 778 | 0 | 908 | 11 550 | 6 320 (94,6 %) | 0 | 0 | aucun : forme par défaut, portail rejeté pour « rien testé » |
| `LARP_FMA_FORM=fast` | 20 000 | 1 222 | 18 778 | 0 | 908 | 11 550 | 6 320 (94,6 %) | 13 102 | 0 | produit puis somme : 13 103 programmes |
| `LARP_FMA_FORM=split` | 20 000 | 1 222 | 18 778 | 0 | 908 | 11 550 | 6 320 (94,6 %) | 13 102 | 0 | produit puis somme : 13 103 programmes |
| `LARP_FAST_LEGACY_MUL=guarded` | 20 000 | 1 222 | 18 778 | 5 781 | 863 | 8 002 | 4 132 (94,6 %) | 11 712 | 5 781 | produits rendus simples 13 081 |

Refus, identiques dans chaque colonne : « a lane mask read as data » 752 (surtout les graines qui lisent les scalaires de la vague), « the carry of a scalar operation » 244, « a carry-in from an untracked mask » 175, « a lane mask from a carry » 27, « a first-lane read of no lane where lane 0 may be elsewhere » 23, « copies that do not settle » 1. Aucune opération inconnue de `dxil.rs`, aucun programme invalide, aucune panique ni blocage. Exécutions : 225 336, dont 175 176 exactes.

Accords partiels de la colonne par défaut, par zone : première lane sur des vagues qui ne sont pas celles de la console 3 201, OMOD (O1) 1 449, signe d'un NaN nié 828, scalaire de la vague (W1) 562, deux NaN (N2) 117, `v_fract_f32` (F3) 76, plusieurs à la fois 74, H2 9, bits d'un NaN 2 (W1 et O1 comptent chacun un programme où la zone vaut à des bits de NaN près). Les deux consoles diffèrent sur 7 programmes, tous N2.

Les neuf ensembles de passes (5 000 programmes chacun) : 0 désaccord dans chacun, 308 refusés, 4 692 comparés. Traductions changées par rapport à aucune passe : toutes ensemble, `DEAD`, `FOLD` et `REUSE` 4 692 chacune, `FACTS` 1 503, `LOADS` 1 471, `FIXED` 3 462, `FIRST` 0.

Lecture honnête. « 0 constat ajouté » vaut sur les programmes où le chemin s'ouvre, comptés dans la dernière colonne, pas sur 20 000. Ni la console de la table ni `dxil.rs` ne fusionnent ni ne donnent leur sens aux drapeaux fast-math : `fast` et `split` sont tenus au produit arrondi deux fois, ce qui vérifie la structure, pas la précision sur la carte. Les désaccords de `guarded` se réduisent aux cas documentés (section 4). L'accord complet sans hypothèse reste minoritaire : 908 programmes sur 18 778 comparés.

## 4. Constats et classement

| Constat | Où le voir | Classe | Suite |
|---|---|---|---|
| H1 : une constante flottante en ligne lue comme demi (`v_cvt_f32_f16` VOP3, sources demi de `v_fma_mix_f32`) était lue comme la moitié basse de ses bits f32 (0 pour 0,5, 1, 2, 4) ; `console.rs`, le traducteur (`lower.rs` `f16_operand`) et LLVM (`isInlinableLiteral16`) la lisent comme le demi de sa valeur. 7 désaccords réduits, par exemple `v_cvt_f32_f16.e64 v3, 0x3f000000` puis un produit : traduction 0,25, table 0 | `corpus/agree-inline-half.txt` | défaut de la table (et du modèle SMT, qui lit les constantes de la même façon) | corrigé (`spec::constant_halves`, appliqué par `interp.rs` et `smt_tv.rs`), test `an_inline_constant_read_as_a_half_is_the_half_of_its_value` ; aucun verdict de la validation ne change (aucune de ses formes n'a de constante dans une source demi) |
| H2 : moitié haute (`op_sel`) d'une constante en ligne lue comme demi par `v_fma_mix_f32` : la table prend la moitié haute des bits f32 (2,0 donne 2,0), la traduction 0 (`lower.rs` `f16_operand`, d'après la PR amont #637). 5 désaccords réduits | `corpus/known-b43d2bfe.txt` | question de spécification ouverte | zone connue ; sonde matérielle à concevoir (`v_fma_mix_f32` avec `op_sel` sur 2,0 en ligne) |
| N2 : minimum ou maximum de deux NaN : la table rend le second tel quel, la traduction et `console.rs` le premier calmé (`v_min_f32 v5, v1, v1` avec un NaN signalant : traduction 0x7fc00001, table 0x7f800001) | `corpus/known-e5f6683e.txt` | ouvert (vir-design.md) ; bits d'un NaN laissés à l'hôte par DXIL | zone connue |
| zéros de FMin et FMax : `v_med3_f32` de zéros de signes opposés rend une valeur indéfinie dans `dxil.rs` (le traducteur l'écrit en FMin et FMax hors hôte AMD) | `corpus/known-38dc1193.txt` | liberté de l'hôte (la validation classe déjà `v_med3_f32` ainsi) | zone connue par `ordered_zeros` |
| bits d'un NaN : `v_med3_f32` de trois NaN | campagnes | liberté de l'hôte | zone connue |
| O1 (OMOD) et F3 (`v_fract_f32`) | 1 449 et 76 programmes | réfutations déjà classées par la validation | zones connues ; sondes P1 et P2 |
| retenues VOP3B écrites avec le champ SDST à 0, c'est-à-dire dans `s0` : lu ensuite sous un flot divergent, `s0` tombe dans la zone W1 sans que le suivi le sache. 3 désaccords réduits. Sonde : le traducteur honore une écriture de `s0` en code droit | campagne exploratoire | artefact du générateur | corrigé avant les campagnes comptées (SDST = VCC, `s20` ou `s22`) |
| conversions vers entier réémises sans garde, ou garde retirée par la réduction : 7 désaccords `undefined` | campagne exploratoire | artefact du générateur | corrigé : la garde fait partie de l'instruction |
| portail `LARP_WAVE_FLOW=proven` rejeté au premier passage (2 programmes, `v_med3_f32` de zéros dans une région `cmpx`) : la comparaison des deux formes comparait deux exécutions qui échouaient toutes deux sur la même valeur indéfinie | campagne de 4 000 programmes | artefact du juge | corrigé (`470166c9`) : 0 constat ajouté sur 20 000 |
| une zone connue et des bits de NaN dans le même programme (W1 et NaN ; O1 sur une lane et NaN sur l'autre) : 2 désaccords sur 20 000 | premier passage à 20 000 | artefact du juge | corrigé (`88cf9b08`) : reclassés W1 et O1 |
| `LARP_FAST_LEGACY_MUL=guarded` : 5 781 constats ajoutés, réduits à `v_mul_legacy_f32 v5, 0, v4` avec un NaN (NaN au lieu de +0), `v_mul_legacy_f32.neg1.abs2.e64 v1, 0, 0` (-0 au lieu de +0), un -0 lu en bits par `v_xor_b32`, un -0 qui change le test d'une région `cmpx` | campagne | inexact par conception (documenté) | fichiers non gardés : le corpus rejoue sans le réglage |
| refus « a carry-in from an untracked mask » (175) et « a lane mask from a carry » (27) | campagnes | précision du traducteur (refus prudent) | à regarder si le titre écrit ces formes ; la validation prouve chaque retenue seule |

Aucun défaut du traducteur n'a été trouvé : aucun test en échec n'est écrit pour lui. Les 34 fichiers `disagree-*` écrits par les campagnes exploratoires ont tous été retirés une fois leur cause classée.

## 5. Propriétés envoyées au solveur

`difftest/properties.rs` écrit chaque classe comme le programme à une lane de `vir/smt_forms.rs` et le fait décider par `smt_forms::decide` : console lue par la table, traduction livrée lue symboliquement, MODE dénormaux gardés et MODE du titre, hôte strict là où un hôte libre réfute. z3 5.5.0, release, 120 s par question.

| Propriété | Verdict (gardés / titre) | Contre-exemple ou durée |
|---|---|---|
| H1 : `v_cvt_f32_f16` de 0,5 en ligne vaut 0,5 | prouvée / prouvée | 50 ms |
| H1 : même programme, lu comme la moitié basse des bits f32 (la table avant correctif) | réfutée / réfutée | console +0, hôte 0x3f000000 |
| H2 : `v_fma_mix_f32` avec `op_sel` sur 2,0 en ligne, lecture de la table | réfutée / réfutée | v2 = 0x007fffff : console 2,0, hôte 0 |
| H2 : même programme, moitié haute lue 0 | liberté / liberté (FMad fusionné ou non) | la traduction est exactement cette lecture, au FMad près |
| garde : `v_cvt_i32_f32` derrière sa garde | prouvée / prouvée | 0,4 s |
| garde : `v_cvt_rpi_i32_f32` derrière sa garde | prouvée / prouvée | 5,9 s |
| garde : `v_cvt_u32_f32` derrière sa garde | prouvée / prouvée | 0,2 s |
| sans garde : `v_cvt_i32_f32` | liberté / liberté | v1 = +inf : console 0x7fffffff, hôte au choix |
| N2 : `v_min_f32` comparé comme mot | liberté / liberté (signe et charge d'un NaN) | v1 = 0x7f800001, v2 = 0x7fffffff |
| zéros : `v_med3_f32` | liberté / liberté (quel zéro FMin et FMax donnent) | 1,3 s |
| H1 : `v_fma_mix_f32` de 1,0 en ligne comme demi bas | inconnue / prouvée | délai de 120 s dépassé dénormaux gardés ; hors de la liste testée |

Conclusions. Le correctif H1 est prouvé, et la réfutation de l'ancienne lecture montre que la table avait tort là où la traduction avait raison. Pour H2, la traduction implémente exactement « moitié haute = 0 » : la question est celle du matériel, pas du traducteur. Les gardes du générateur suppriment la liberté de l'hôte qu'elles visent. Les cinq propriétés rapides tournent à chaque `cargo test` avec z3 (`the_quick_findings_are_decided`) ; toutes, avec `every_finding_is_decided` (ignoré).

## 6. Ce qui n'est pas fait

- Pas d'entrée de table pour les SOPK, `s_lshl1..4_add_u32`, `s_sext_i32_i16`, ni pour les opérations 64 bits et les échanges de lanes : la console de la table ne peut pas exécuter les programmes classiques qui en ont.
- H2 et la lecture d'une constante en ligne dans une source demi (H1, en plus de LLVM) ne sont pas confirmées sur la carte ; aucune sonde n'est écrite.
- Les variantes métamorphiques ne s'appliquent pas aux programmes spec.
- Les paires consécutives du générateur spec sont moins nombreuses que celles du générateur complet ; aucune pondération intermédiaire n'a été essayée.
- `s_buffer_load_dwordx4` et les chargements de mémoire du titre ne sont pas générés ; `LARP_SCALAR_MEMORY` reste couvert par la seule fixture.
- Les campagnes ont 20 000 programmes par réglage (5 000 par ensemble de passes) ; pas de campagne longue.
- Rien n'a tourné en CI ni sur WARP : la branche n'est pas poussée.

## 7. Statut

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Console tirée de la table (`oracle.rs`) | oui | oui | oui : 694 dispatches contre `console.rs`, campagnes | sans objet | non | non | non |
| Générateur spec et sa réserve (`pool.rs`) | oui | oui | oui : 20 000 programmes par réglage, empreinte des autres générateurs | sans objet | non | non | non |
| Valeurs spéciales et contre-exemples | oui | oui | oui | sans objet | non | non | non |
| Formes nouvelles (masques, retenues, `cmpx`, clamp, OMOD, moitiés, gardes, chargement scalaire) | oui | oui | oui | gardes prouvées | non | non | oui : OMOD (P2), moitiés de constantes (H2) |
| Correctif H1 de la table | oui | oui | oui : test vir, corpus | oui (prouvé ; ancienne lecture réfutée) | non | non | oui : lecture des constantes en demi sur la carte |
| Zones connues nouvelles (zéros, bits de NaN, O1, F3, N2, H2) | oui | oui | oui : exemples dans `verdicts_are_told_apart`, corpus | en partie : N2, zéros, H2 décidés | non | non | oui : P1, P2, H2 |
| Juge : comparaison wave-wide et zones à des bits de NaN près | oui | oui | oui : portail rejoué, 0 constat | sans objet | non | non | non |
| Propriétés pour le solveur | oui | oui | oui : 10 décidées comme annoncé, 1 inconnue | oui, dans le modèle | non | non | non |
| Campagnes par réglage | oui | oui | oui : section 3 | sans objet | non | non | non |

## 8. Reproduire

```sh
# avant et après, 20 000 programmes, passes par défaut
LARP_FUZZ_GEN=full LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
LARP_FUZZ_GEN=spec LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
# un portail
LARP_FUZZ_GEN=spec LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_GATE=LARP_WAVE_FLOW=proven \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
# les neuf ensembles de passes
LARP_FUZZ_GEN=spec LARP_FUZZ_SEEDS=5000 cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
# les propriétés
LARP_SMT_REQUIRED=1 LARP_SMT_TIMEOUT_MS=120000 \
  cargo test -p larp-shader --release --lib every_finding_is_decided -- --ignored --nocapture
```

## 9. Après la fusion des correctifs du traducteur (`viper/fuzz-verify-2`)

Sur `viper/night`, avec la nouvelle règle d'OMOD de la traduction (résultat f32 mis à l'échelle puis un zéro rendu +0, résultat f16 non mis à l'échelle, sous le MODE du titre ; [corrections-traducteur.md](corrections-traducteur.md), section 4 ; registre `omod` et `omod-zero`), `spec_programs_match_the_table` trouvait 5 désaccords (graines `0x30000008e`, `0x30000011a`, `0x30000011e`, `0x300000124`, `0x300000126`). Tous viennent d'OMOD : la liberté `omod` de la console de la table multipliait sans rendre +0 un zéro, l'ancienne règle. Les consoles gardent les dénormaux, MODE où le guide (6.2.2), LLVM, ACO et les captures gfx1030 rendent OMOD sans effet : elles ne sont pas fausses pour leur MODE, et la traduction suit celui du titre. Rien n'est changé dans les interprètes ; la liberté `omod` suit désormais la règle de la traduction, et les cinq programmes sont rangés en zone connue : trois sous O1, deux sous « première lane », la zone rencontrée en dernier. Aucun défaut du traducteur. Exemple ajouté à `verdicts_are_told_apart` : -0 + -0 `mul:2`, console -0, traduction +0.

## 10. Les produits fusionnés tenus à l'arrondi unique de la console (`viper/fuzz-verify-3`)

La boucle de recherche rejetait `LARP_FMA_FORM=exact` : 697 programmes spec sur 4 000 ([boucle-recherche.md](boucle-recherche.md), 6.2). Cause confirmée : la console de la table prenait toujours la liberté « produit fusionné arrondi deux fois » (`fuzz.rs` `Console::run`), quel que soit le réglage. Sous `exact` la traduction arrondit une fois, comme la console ; la référence s'écartait. Correctif, dans `difftest/` seulement : la liberté suit la forme écrite par la traduction (`Console::base`). `v_fma_f32`, `v_fmac_f32` et `v_fma_mix_f32` ne sont arrondis deux fois que sous `fmad`, la forme par défaut, seul cas où DXIL laisse l'hôte arrondir deux fois. Sous les autres formes, les deux consoles arrondissent une fois (`f32::mul_add`). Sous `LARP_LEGACY_FMA=fused`, la console de la table lit `v_mac_legacy_f32` et `v_mad_legacy_f32` comme les formes fusionnées de GFX10.3 (`Freedoms::legacy_fused`) ; sans cette lecture, 36 programmes sur 4 000 rejettent ce réglage.

Restaient alors 16 programmes sur 20 000 sous `exact`, tous de la même cause. Arrondi une fois, `0 × ∞ + NaN` donne le NaN de l'addende dans la table, celui du produit (le NaN par défaut) dans `dxil.rs`, par les doubles de la forme exacte, et dans `console.rs`. Des opérations entières lisent ensuite ces bits (`while v6 & 1`) et changent le flot. DXIL laisse les bits d'un NaN à l'hôte : c'est une zone connue, propre à la console de la table, « the NaN of a fused product whose product is invalid » (`Freedoms::product_nan` ; test `a_fused_product_s_nan_is_the_product_s_where_the_host_chooses`). Les 16 programmes y sont rangés. Aucun défaut du traducteur.

Générateur spec, graines `0x3_0000_0000` à `0x3_0000_4e1f`, passes par défaut et le réglage, sur le Mac (230 à 290 s par campagne, cinq à la fois).

| Réglage | Générés | Refusés | Comparés | Désaccords | Accord complet | Sous choix de l'hôte | Partiel (part comparée) | Traductions changées | Constats ajoutés |
|---|---|---|---|---|---|---|---|---|---|
| options par défaut | 20 000 | 1 223 | 18 777 | 0 | 909 | 11 708 | 6 160 (94,5 %) | | |
| `LARP_FMA_FORM=exact` | 20 000 | 1 223 | 18 777 | 0 | 1 318 | 11 218 | 6 241 (94,6 %) | 13 100 | 0 : accepté |
| `LARP_FMA_FORM=fmad` | 20 000 | 1 223 | 18 777 | 0 | 909 | 11 708 | 6 160 (94,5 %) | 0 | 0 : rejeté, rien testé |
| `LARP_FMA_FORM=fast` | 20 000 | 1 223 | 18 777 | 3 404 | 1 311 | 9 400 | 4 662 (94,7 %) | 13 100 | 3 404 : rejeté |
| `LARP_FMA_FORM=split` | 20 000 | 1 223 | 18 777 | 3 404 | 1 311 | 9 400 | 4 662 (94,7 %) | 13 100 | 3 404 : rejeté |
| `LARP_LEGACY_FMA=fused` | 20 000 | 1 223 | 18 777 | 0 | 909 | 11 707 | 6 161 (94,5 %) | 1 016 | 0 : accepté |

Sous `exact`, 410 programmes ne sont plus « known: fused products » et 71 finissent sur la zone du NaN d'un produit invalide (la zone rencontrée en dernier). `fast` et `split` arrondissent deux fois dans `dxil.rs` ; ils sont désormais tenus à l'arrondi unique et le perdent dans 17 % des programmes, comme `exact` sous l'ancienne référence (`lower.rs` `FmaForm` les dit non exacts). Leurs graines comprennent `0x30000000a` et `0x300000004`, vérifiées à la main par la boucle. Les 0 de la section 3 les tenaient au produit arrondi deux fois.

Graine `0x300006c83` (« thread 0 stores 0xffc00000 in v2, the console 0x7fc00000 ») : lacune du juge, pas du traducteur. Depuis T5 (`lower.rs` `moved_src`), la traduction nie la source d'un déplacement (`v_mov_b32`, `v_cndmask_b32`) par son bit de signe, celle des autres instructions par `-0 - x`. La liberté `subtracted` prenait `-0 - x` pour toutes, si bien qu'aucune lecture n'expliquait un programme qui nie les deux sortes. Elle exclut désormais les déplacements. La graine est rangée en zone connue (O1, la zone rencontrée en dernier). `corpus/known-negated-nan-move.txt`, écrit à la main d'après elle, nie les deux sortes et passe chacune par une moitié : désaccord sous l'ancien juge, zone connue depuis.

```sh
LARP_FUZZ_GEN=spec LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_REDUCE=0 LARP_FUZZ_GATE=LARP_FMA_FORM=exact \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
LARP_FUZZ_GEN=spec LARP_FUZZ_START=0x300006c83 cargo test -p larp-shader --release --lib the_program_of_a_seed -- --ignored --nocapture
```
