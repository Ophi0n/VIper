# Fuzzing différentiel du traducteur : mesures, couverture, essaim, métamorphique

Ce document rend compte du travail sur le banc différentiel (`crates/larp-shader/difftest/`) fait sur la branche `viper/autolab-fuzz` : un compte de campagne qui ne confond plus les catégories, la couverture, trois générateurs dont un en essaim, les produits fusionnés et les modificateurs de source, des tests métamorphiques exacts, et les campagnes de chaque réglage. Il complète [audit.md](audit.md) (section 4 et Q5) et [recherche-compilateurs.md](recherche-compilateurs.md) (sections 3, 7 et 8). Le fonctionnement détaillé est dans `crates/larp-shader/difftest/README.md`.

Rien de `src/` n'a changé : tout le code est sous `difftest/`, hors de l'empreinte des sources qui sert de clé au cache des shaders.

## 1. En bref

- Une campagne compte séparément les programmes générés, non comparés (par raison), comparés et en désaccord, en accord complet, en accord sous un choix de l'hôte seulement, en accord partiel (avec la part des mots stockés réellement comparés), et les exécutions exactes. Elle écrit un résumé JSON (`viper.fuzz/1`).
- La couverture est mesurée : instructions de la table générées et comparées, paires d'instructions consécutives, formes de programmes, décisions du traducteur lues sur le module émis (`bitcode/stats.rs`, sort des produits legacy, forme wave-wide, forme FMA).
- Trois générateurs : le classique (inchangé graine pour graine), le complet (avec `v_fma_f32`, `v_fmac_f32` et les modificateurs `neg`/`abs`), l'essaim (chaque caractéristique tirée à pile ou face par graine).
- Des tests métamorphiques exacts au bit près : six transformations, leurs préconditions, et la relation P/T(P) vérifiée sur la console et sur les traductions.
- Un constat nouveau, classé : le signe d'un NaN nié par un modificateur (le traducteur écrit `-x` comme `-0 - x`). Aucun désaccord restant sur 20 000 programmes par générateur et par réglage, hors `LARP_FAST_LEGACY_MUL=guarded`, inexact par conception.

## 2. Des mesures qui ne se confondent pas

### 2.1 Définitions

Un programme passe par trois étapes : la console l'exécute (sinon `invalid`, faute du générateur), le traducteur le traduit (sinon `refused`, ou une panique, ou un dépassement de 20 s), l'interprète DXIL exécute la traduction sur chaque dispatch et chaque taille de wave hôte retenue (une *exécution*). Le compte de `census.rs` range chaque programme dans une seule case :

| Case | Sens |
|---|---|
| non comparé : refusé | le traducteur ne prend pas le programme (`ShaderError::Unsupported`), par construction nommée |
| non comparé : non supporté | `dxil.rs` ne connaît pas une opération que la traduction appelle |
| non comparé : invalide | la console ne termine pas le programme |
| non comparé : panique, blocage | constat, mais rien n'a été comparé |
| comparé, en désaccord | des mots stockés diffèrent sans zone connue qui l'explique, ou une valeur libre de l'hôte atteint un stockage, ou le module ne s'exécute pas |
| en accord complet | chaque mot de chaque exécution est celui de la console, sans hypothèse sur l'hôte |
| en accord sous un choix de l'hôte | chaque mot est celui de la console si l'hôte garde les dénormaux et si son FMad arrondit deux fois ; le choix est nommé |
| en accord partiel | des mots diffèrent dans certaines exécutions, et une zone connue l'explique (première lane sur des waves qui ne sont pas celles de la console, scalaire de la wave, limite de boucle, signe d'un NaN nié) ; la part des mots stockés comparés et égaux est donnée |

« Aucun nouveau désaccord » n'est donc jamais lu comme « accord complet » : sur 20 000 programmes du générateur classique, 19 013 sont comparés, 0 en désaccord, mais 2 708 seulement (13,5 %) sont en accord complet ; 12 817 (64,1 %) le sont sous l'hypothèse « dénormaux gardés » et 3 488 (17,4 %) partiellement, avec 95,8 % de leurs mots stockés comparés et égaux. La somme accord complet plus accord sous choix (77,6 %) retrouve le « comparé sans réserve » de l'audit (77,5 %).

Un programme ne compte que dans une zone connue, la dernière rencontrée : un programme qui a à la fois une lecture de première lane et un NaN nié est rangé sous l'une ou l'autre selon l'ordre de ses exécutions. C'est pourquoi les colonnes d'une même campagne diffèrent d'un ensemble de passes à l'autre (3 299 contre 3 692 lectures de première lane, 1 061 contre 668 NaN niés) alors que leur somme est égale.

### 2.2 Par instruction

Pour chaque instruction de la table (161 avec les produits fusionnés) : programmes qui la contiennent, occurrences, programmes comparés, programmes en accord complet. `v_fma_f32` et `v_fmac_f32` ne sont jamais dans un programme en accord complet : un produit fusionné n'est comparé que sous l'hypothèse d'un FMad non fusionné (section 5).

### 2.3 Le résumé JSON

Chaque campagne écrit `target/difftest/campaign-<générateur>-<première graine>-<graines>-<heure>.json` (ou `LARP_FUZZ_SUMMARY`) et en imprime le chemin. Champs : `schema` (`viper.fuzz/1`), `commit` (avec « (changed) » si l'arbre a des modifications), `generator`, `first_seed`, `seconds`, puis par ensemble de passes `name`, `settings` (les variables posées), `account` (`not_compared` par raison, `compared` avec les graines des désaccords, les accords par choix et par zone, les mots excusés, les exécutions ; `verdicts` ; `coverage` par instruction, paire, forme, décision et caractéristique d'essaim, avec les instructions jamais comparées) et `metamorphic` ; enfin `gate` (réglage, traductions changées, constats ajoutés) et `kept` (fichiers écrits dans le corpus).

## 3. Couverture

### 3.1 Ce qui est mesuré

- **Instructions** : de la table, générées, comparées, présentes dans un programme en accord complet.
- **Paires** : deux instructions consécutives d'une même liste (161 × 161 = 25 921 possibles) ; une région ou un accès mémoire coupe la paire.
- **Formes** (lues sur le programme) : chaque forme de région masquée (sans branchement, avec, à la manière de LLVM), autre côté, branchement uniforme, boucle uniforme, boucles quittées par lane testées avant ou après, `break`, chargements, relecture de la colonne scratch, wave64, groupe partiel, source niée, valeur absolue, et les quatre formes du produit legacy telles que `lower.rs` `legacy_mul` les distingue (facteur constant fini non nul : le raccourci à une comparaison ; deux constantes ; une source par elle-même ; deux facteurs inconnus).
- **Décisions du traducteur** (lues sur le module émis, sans rien changer à `src/`) : chaque `dx.op` appelé avec son opcode et chaque sorte d'instruction (`Module::stats`), branchements et lectures uniformes ou divergents selon le modèle de divergence, taille de wave exigée, opérations de wave, sort de chaque produit legacy (`Module::legacy_proofs` : prouvé sans test, une comparaison au lieu de deux, tests gardés, rendu simple par le mode `guarded`), produit fusionné resté FMad ou non (code mort, replié, ou écrit en produit puis somme), forme wave-wide différente de la forme par lane (`LARP_WAVE_FLOW`). Le raccourci du facteur constant n'a pas de compteur dans `src/` : il est compté sur le programme (forme « facteur constant fini non nul »), ce que `legacy_mul` décide de façon déterministe à partir de l'opérande immédiat.

### 3.2 Avant et après (20 000 programmes, toutes les passes)

| | classique (avant) | complet | essaim |
|---|---|---|---|
| instructions générées / comparées / en accord complet | 159 / 159 / 159 (sur 161) | 161 / 161 / 159 | 161 / 161 / 159 |
| paires générées / comparées | 22 295 / 22 008 | 22 223 / 21 887 | 22 870 / 22 654 |
| formes | 17 | 19 | 19 |
| décisions vues | 40 | 43 | 43 |
| programmes avec un `dx.op` FMad | 0 | 8 866 | 6 151 |
| programmes avec `FAbs` (`unary.f32#6`) | 3 549 | 7 221 | 4 701 |
| programmes avec une conversion f16 (`legacyF16ToF32`) | 929 | 778 | 1 487 |
| programmes avec un arrondi (`unary.f32#26` à `#29`) | 883 à 1 017 | 753 à 820 | 1 406 à 1 492 |

### 3.3 Ce que rien n'atteint

- **`LARP_SCALAR_MEMORY`** : aucun programme généré ne charge de la mémoire du titre par `s_load_dword` ; le réglage n'est exercé que par la fixture `memory_load` (`mod.rs`).
- **La passe `FIRST` (bit 32 de `LARP_SHADER_OPT`)** : 0 traduction changée sur 20 000. Elle ne concerne qu'une wave64 exécutée en deux waves hôtes de 32, que `dxil.rs` ne sait pas exécuter (pas de barrière de groupe).
- **Les sorts des produits legacy** et la forme wave-wide n'apparaissent qu'avec leur réglage (section 8).
- **`LARP_LEGACY_MUL_FORM`** (`or`, `minabs`, `masked`, `fast`) n'a pas de portail dans cette campagne ; `masked` et `fast` servent de défauts injectés en 4.3.

## 4. Trois générateurs et l'essaim

### 4.1 La graine nomme le générateur

Les bits 32 et plus d'une graine choisissent les caractéristiques (`gen.rs` `Features`, 31 bits) : sous `0x1_0000_0000` le générateur classique (tout sauf produits fusionnés et modificateurs), de `0x1_0000_0000` toutes les caractéristiques, de `0x2_0000_0000` l'essaim. Une caractéristique éteinte ne consomme aucun tirage : les programmes classiques sont ceux d'avant, graine pour graine (empreinte des 20 000 premiers programmes identique avant et après, `1b6bee42398d66f9`), et les lignes `seed` du corpus restent vraies. Une graine écrite dans le corpus désigne donc sans ambiguïté son programme. La campagne prend `LARP_FUZZ_GEN=classic|full|swarm` (`full` par défaut).

Les caractéristiques : quinze classes d'instructions (flottant, produit legacy, produit fusionné, min/max flottants, arrondis, conversions, demi-précision, entier, bits, sélection, première lane, comparaisons flottantes et entières, scalaire, comparaison scalaire), les trois formes de région masquée et l'autre côté, le branchement uniforme, la boucle uniforme, les deux boucles par lane et `break`, les chargements, la colonne scratch, la répétition d'une instruction déjà faite, les modificateurs, wave64, les groupes partiels, le prologue de produits legacy de facteurs connus. L'essaim tire chacune à pile ou face, avec au moins une classe vectorielle. Une comparaison nécessaire à une région est prise parmi toutes si sa classe est éteinte.

### 4.2 Essaim contre générateur d'avant, à budget égal

20 000 programmes chacun, toutes les passes, même binaire, 67 s chacun :

| | classique | complet | essaim |
|---|---|---|---|
| refusés | 987 | 993 | 500 |
| comparés | 19 013 | 19 007 | 19 500 |
| en désaccord | 0 | 0 | 0 |
| accord complet | 2 708 | 1 701 | 2 078 |
| accord sous choix de l'hôte | 12 817 | 12 612 | 14 333 |
| accord partiel | 3 488 | 4 694 | 3 089 |
| dont signe d'un NaN nié | sans objet | 1 061 | 793 |
| exécutions / exactes | 228 156 / 203 977 | 228 084 / 196 043 | 234 000 / 212 109 |
| paires générées | 22 295 | 22 223 | 22 870 |
| instruction la plus rare (programmes) | 542 | 534 | 390 |
| programmes avec une région masquée à deux côtés | 10 570 | 10 627 | 4 769 |
| programmes avec `break` | 924 | 957 | 324 |

L'essaim fait 2,9 % de paires de plus que le générateur complet, deux fois moins de refus (moins de lectures de masque comme donnée), et davantage de programmes courts et denses en instructions rares (arrondis, demi-précision : presque deux fois plus) ; il fait en revanche deux fois moins de programmes à flot de contrôle riche, chaque forme n'étant présente qu'une graine sur deux. Les décisions du traducteur observées sont les mêmes (43). Aucun des trois ne trouve de désaccord ; le complet et l'essaim trouvent tous deux la classe « signe d'un NaN nié » dès les premières graines (`0x1_0000_0005`, `0x2_0000_001a`).

### 4.3 Désaccords trouvés : des défauts injectés

Sans désaccord réel restant, « désaccords trouvés à budget égal » ne départage rien. Les modes inexacts du traducteur servent donc de défauts injectés : chacun est lancé comme portail (`LARP_FUZZ_GATE`), 20 000 programmes par générateur, et l'on compte les programmes qui le révèlent (constats ajoutés) et l'indice de la première graine qui le révèle.

| Défaut injecté | Classique | Complet | Essaim | Première graine (classique / complet / essaim) |
|---|---|---|---|---|
| `LARP_FAST_LEGACY_MUL=guarded` (produit simple sauf facteur venu d'une division, racine...) | 1 400 | 1 369 | 1 154 | 0 / 0 / 29 |
| `LARP_FAST_LEGACY_MUL=1` (produit simple partout) | 1 400 | 1 369 | 1 154 | 0 / 0 / 29 |
| `LARP_LEGACY_MUL_FORM=fast` (produit avec drapeaux fast-math) | 1 400 | 1 369 | 1 154 | 0 / 0 / 29 |
| `LARP_LEGACY_MUL_FORM=masked` (facteurs masqués : −0 au lieu de +0) | 636 | 609 | 632 | 6 / 13 / 116 |

Les trois premiers donnent les mêmes nombres : sans réciproque ni racine dans les programmes, `guarded` rend tous les produits simples, et les interprètes ignorent les drapeaux fast-math. Les quatre défauts sont révélés par les trois générateurs dès les 120 premières graines ; l'essaim en révèle moins de programmes pour les défauts qui ne dépendent que d'une caractéristique qu'il éteint une graine sur deux (les produits legacy), et autant pour `masked`, qui demande en plus un zéro de signe opposé.

Conclusion mesurée : à 20 000 programmes, l'essaim n'a pas trouvé plus de désaccords que le générateur d'avant ni que le complet ; il couvre plus de paires, refuse deux fois moins de programmes et rend les instructions rares plus fréquentes, au prix de deux fois moins de programmes à flot de contrôle riche. Le générateur complet reste celui des campagnes par défaut et des portails (chaque programme y porte toutes les caractéristiques, dont les produits fusionnés et le prologue de produits legacy que les portails visent) ; l'essaim est le complément des campagnes de recherche longues, où son avantage décrit par l'étude d'origine (des caractéristiques qui en masquent d'autres) peut jouer.

## 5. Produits fusionnés et modificateurs

### 5.1 Méthode : un programme de référence

L'interprète console ne connaît ni `v_fma_f32`/`v_fmac_f32` ni les modificateurs (il s'arrête sur eux), et `console.rs` n'est pas à modifier dans ce travail. La console exécute donc `gen.rs` `reference` : le même programme écrit avec ce qu'elle connaît, la traduction recevant le programme d'origine.

- `v_fma_f32 d, a, b, c` devient `v_mad_f32 d, a, b, c` et `v_fmac_f32 d, a, b` devient `v_mac_f32 d, a, b` : le produit arrondi puis la somme. C'est ce que donne un FMad hôte qui ne fusionne pas, et ce que donne `dxil.rs`. L'accord est donc conditionnel : `known: fused products, compared as an FMad that rounds twice`, compté « sous choix de l'hôte ». Ce qui est vérifié : tout ce qui entoure le produit (lecture de l'accumulateur de `v_fmac_f32`, encodages VOP2 et VOP3, littéraux, régions masquées, passes de nettoyage). Ce qui ne l'est pas : l'arrondi unique de la console ; ni l'interprète console ni `dxil.rs` ne fusionnent, et `vir/rules.rs` garde le contre-exemple.
- Une source modifiée est copiée dans `v9`, `v10` ou `v11` (registres libres de l'assembleur), son bit de signe effacé (`v_and_b32` avec `0x7fffffff`) puis inversé (`v_xor_b32` avec `0x80000000`), dans l'ordre de l'ISA (`|x|` puis `-x`). Ces opérations entières ne lisent pas de flottant : le drapeau dénormal de la console n'est pas touché.

Les produits fusionnés sont tirés une instruction vectorielle sur huit quand leur classe est allumée (le titre en a 14,5 %) ; un modificateur sur 30 % des opérations flottantes à deux ou trois sources (`v_add`, `v_sub`, `v_subrev`, `v_mul`, `v_mul_legacy`, `v_min`, `v_max`, `v_mac`, `v_fmac`, `v_mad`, `v_fma`, `v_min3`, `v_max3` en f32). Une instruction modifiée porte ses modificateurs dans son nom (`v_fma_f32.neg1.abs4`, un bit par source) : le format texte du corpus reste le même (seul un test de `text.rs` change d'exemple : il prenait `v_fma_f32` pour une instruction hors de la table, il prend `v_rcp_f32`).

### 5.2 Ce qui reste hors du générateur, et pourquoi

| Élément | Raison |
|---|---|
| `clamp` | `dxil.rs` n'exécute pas `Saturate` (`dx.op` 7) ; et le clamp d'un NaN dépend du bit `DX10_CLAMP` de MODE, non modélisé |
| modificateur de sortie (`omod`) | d'après `SIFoldOperands` de LLVM, le matériel ignore `omod` quand MODE garde les dénormaux de sortie, ce que modélisent les deux interprètes ; le traducteur le traduit toujours par une multiplication (`lower.rs` `write_f`). Question à trancher sur la carte avant de le générer |
| LDS (`ds_*`) | `dxil.rs` n'a ni mémoire partagée de groupe ni barrière ; la console n'a pas d'instruction `ds_*` |
| images, samplers (`image_*`, `buffer_load_format`) | ni l'interprète console ni `dxil.rs` n'ont de descripteur d'image ni de filtrage |
| flottant vers entier, `v_rcp_f32`, `v_sqrt_f32`, `v_exp`, `v_log` | résultat au choix de l'hôte hors domaine ; `dxil.rs` le rend indéfini |
| 16 et 64 bits, SDWA, DPP, échanges de lanes | non connus de l'interprète console |
| chargement scalaire de mémoire du titre | le harnais n'en donne qu'une page ; `LARP_SCALAR_MEMORY` reste couvert par la seule fixture |

## 6. Tests métamorphiques

### 6.1 Transformations et argument d'exactitude

Une transformation T change l'arbre d'un programme P sans changer, au bit près, ce que chaque thread stocke sur chaque dispatch (`metamorphic.rs`). Elle n'est appliquée que là où sa précondition tient ; T(P) doit en outre être un arbre que `gen.rs` accepte (`valid`), lire les scalaires de wave exactement comme P (`alike`) et ne pas créer de branchement vide (`hollow`), pour que le juge classe P et T(P) de la même façon.

| Transformation | Ce qu'elle fait | Pourquoi c'est exact |
|---|---|---|
| `rename` | échange partout `v1`/`v4`, `v2`/`v5`, `v3`/`v6` (sous-ensemble tiré), sources des stockages comprises | le début du programme donne à chaque paire le même mot (`v4..v6` sont des copies de `v1..v3`) ; un renommage cohérent d'un état initial identique donne les mêmes valeurs ; la colonne de chaque stockage est inchangée |
| `reorder` | réordonne au hasard une suite d'instructions sans région, selon un ordre topologique de leurs dépendances | deux instructions commutent si aucune n'écrit ce que l'autre lit ou écrit, en comptant registres, VCC, SCC, colonnes de sortie et colonne scratch, et les lectures implicites (accumulateur de `v_mac`/`v_fmac`, moitié haute gardée par `v_cvt_f16_f32`, destination lue de `s_bitset`/`s_addk`/`s_mulk`) ; EXEC est le même pour toutes |
| `dead` | insère des instructions prises dans P sous un branchement uniforme qui ne tient jamais : `s_bitcmp1_b32 0, s<k>` (un bit de 0), `s_cmp_lt_u32 s<k>, 0`, `s_cmp_gt_u32 s<k>, 0xffffffff`, sur une constante racine | la condition est fausse pour toute valeur, que le traducteur ne connaît pas ; seul SCC est écrit, et seulement là où P le réécrit avant de le lire |
| `dead-loop` | insère des instructions de P dans une boucle par lane de `v & 0` tours | aucun tour pour aucune lane : EXEC restauré, seuls VCC, SCC et les registres propres de l'assembleur écrits, là où P réécrit VCC et SCC avant de les lire |
| `split` | met une instruction vectorielle des deux côtés d'une région masquée (comparaison quelconque, forme tirée) | elle ne lit ni drapeau ni autre lane (ni `v_cndmask`, ni `v_readfirstlane`) : chaque lane active l'exécute une fois ; une région vide est sautée sans effet ; VCC et SCC morts à cet endroit |
| `wrap` | enveloppe une suite d'instructions dans un branchement uniforme toujours vrai (`s_bitcmp0_b32 0, s<k>`...), une boucle uniforme d'un tour, ou une région masquée de toutes les lanes sans branchement (`v_cmp_le_u32 0, v`) | le corps s'exécute une fois, sous le même EXEC ; SCC (et VCC pour la région) morts au début ; pas de forme avec saut sur EXEC vide, qui sauterait aussi les instructions scalaires d'une wave sans lane |

« Mort » se décide sur la liste (`dead`) : le drapeau est écrit avant d'être lu en suivant la liste ; une région qui peut sauter ses listes et y touche le drapeau compte comme une lecture ; la fin d'une liste qui n'est pas celle du programme aussi.

Écartées parce qu'elles ne sont pas exactes : `x + 0` (−0 + +0 donne +0), échanger les opérandes d'une opération flottante (le NaN qui sort est le premier ; pour `v_min_f32`/`v_max_f32` de deux NaN, c'est le constat N2), `x * 1` (un NaN signalant sort calme).

Les tests lancés à chaque `cargo test` vérifient l'exactitude sur la console (160 programmes × 6 variantes : la console stocke la même chose de T(P) que de P), les préconditions sur des programmes écrits à la main, et l'accord des variantes de 60 programmes avec la console et avec la traduction de P.

### 6.2 La campagne

`LARP_FUZZ_META=<n>` juge n variantes de chaque programme (une à trois transformations chacune) : verdict de T(P), même chose stockée par la console pour P et T(P), même chose stockée par les deux traductions sur des waves hôtes de 1, 32 et 64 lanes.

| Campagne | Variantes | Comparées | Désaccords | Seulement T(P) en désaccord | Seulement T(P) refusée | Console différente | Traductions différentes |
|---|---|---|---|---|---|---|---|
| complet, 2 000 programmes × 3 | 5 672 | 5 383 | 0 | 0 | non compté | 0 | 0 |
| essaim, 2 000 programmes × 3 | 5 815 | 5 676 | 0 | 0 | 1 | 0 | 0 |
| complet, 20 000 × 1, sous chacun des six portails et sans | 18 937 | 18 000 | 0 (1 302 sous `guarded`, tous déjà dans P) | 0 | 8 | 0 | 0 |

Par transformation, sur les 18 937 variantes : `rename` 6 778, `dead` 6 436, `reorder` 6 134, `dead-loop` 6 018, `wrap` 5 346, `split` 3 446 (une variante en porte une à trois). Aucune variante n'a fait stocker autre chose à la console que son programme : les six transformations sont exactes sur plus de 30 000 variantes. Les neuf refus induits viennent de `dead-loop` (« a lane mask read as data », sept fois), de `wrap` (« a first-lane read of no lane where lane 0 may be elsewhere ») et de `wrap` puis `dead` (« the carry of a scalar operation ») : le traducteur refuse un programme sémantiquement identique à un programme qu'il traduit, parce que du code mort (ou une région de plus) change ce que ses analyses statiques voient.

### 6.3 Ce que le métamorphique voit et que le différentiel ne voit pas

Le différentiel compare une traduction à la console ; là où une zone connue excuse des mots (première lane sur des waves qui ne sont pas celles de la console, scalaire de wave, NaN), il ne dit plus rien. La relation entre les traductions de P et de T(P) reste exigible dans ces zones : c'est la colonne « traductions différentes », nulle partout. Il apporte aussi des programmes que le générateur ne fait pas : du code mort que le traducteur doit structurer sans savoir qu'il est mort, des régions d'un seul côté, des boucles de zéro tour. Ce qu'il a trouvé et que le différentiel ne pouvait pas voir : neuf refus induits (par exemple `wrap` puis `dead`, graine `0x2_0000_00b5`, variante 0, refusée pour « the carry of a scalar operation » alors que son programme est traduit). Ce sont des pertes de précision du traducteur, pas des erreurs de traduction : un refus est prudent, et le différentiel les compte parmi les refus sans savoir qu'un programme équivalent passe. Aucune erreur de traduction n'a été trouvée par le métamorphique.

## 7. Réduire les décisions du générateur

`reduce.rs` `fewer_features` éteint une à une les caractéristiques d'un programme d'essaim et garde chaque extinction qui laisse l'échec : on réduit les choix du générateur, comme Hypothesis, par les plus grossiers ; chaque programme obtenu est un programme que le générateur fait. Mesure (`reductions_with_and_without_features`) sur les 12 premiers programmes d'essaim de la seule classe disponible (signe d'un NaN nié) :

| | instructions | tests |
|---|---|---|
| au départ | 377 | |
| arbre seul (`reduce.rs`) | 26 | 421 |
| caractéristiques puis arbre | 25 | 597 |

L'arbre atteint déjà deux instructions sur une défaillance locale ; les caractéristiques coûtent 42 % de tests en plus pour une instruction de moins. La campagne réduit donc par l'arbre seul ; l'outil reste pour une défaillance qui demanderait du contexte (une interaction de régions, par exemple), où la réduction de l'arbre bute.

## 8. Campagnes par réglage

Toutes sur le Mac, générateur complet, graines `0x1_0000_0000` à `0x1_0000_4e1f` (20 000 programmes), binaire de la branche (commits `2b2c447` à `999627e`, identiques pour le banc à l'étiquette d'une décision près). Un portail lance deux processus, toutes les passes sans et avec le réglage, et une variante métamorphique par programme (`LARP_FUZZ_META=1`) dans chacun.

| Réglage | Refusés | Comparés | Désaccords | Accord complet | Sous choix de l'hôte | Partiel (part comparée) | Traductions changées | Constats ajoutés | Chemin ouvert, en programmes | Variantes : désaccords / refus induits |
|---|---|---|---|---|---|---|---|---|---|---|
| options par défaut, toutes les passes (processus témoin de chaque portail) | 993 | 19 007 | 0 | 1 701 | 12 612 | 4 694 (96,1 %) | | | | 18 937 : 0 / 8 |
| `LARP_LEGACY_MUL_PROOFS=1` | 993 | 19 007 | 0 | 1 701 | 12 612 | 4 694 (96,1 %) | 3 063 | 0 | produits prouvés sans test : 3 140 ; une comparaison au lieu de deux : 1 577 ; tests gardés : 3 202 | 18 937 : 0 / 8 |
| `LARP_WAVE_FLOW=proven` | 993 | 19 007 | 0 | 1 701 | 12 612 | 4 694 (96,1 %) | 13 022 | 0 | forme wave-wide : 13 022 (`WaveAllTrue` 11 733, `WaveAnyTrue` 3 779), tenue à la forme par lane sur des waves de 1, 7, 16, 32 et 64 lanes, threads en ordre et mélangés | 18 937 : 0 / 8 |
| `LARP_FMA_FORM=fmad` | 993 | 19 007 | 0 | 1 701 | 12 612 | 4 694 (96,1 %) | 0 | 0 | aucun : c'est la forme par défaut ; le portail est rejeté pour « rien testé » | 18 937 : 0 / 8 |
| `LARP_FMA_FORM=fast` | 993 | 19 007 | 0 | 1 701 | 12 612 | 4 694 (96,1 %) | 10 737 | 0 | produit puis somme avec drapeaux : 10 737 | 18 937 : 0 / 8 |
| `LARP_FMA_FORM=split` | 993 | 19 007 | 0 | 1 701 | 12 612 | 4 694 (96,1 %) | 10 737 | 0 | produit puis somme sans drapeau : 10 737 | 18 937 : 0 / 8 |
| `LARP_FAST_LEGACY_MUL=guarded` | 993 | 19 007 | 1 369 | 1 640 | 11 647 | 4 351 (96,1 %) | 4 103 | 1 369 | produits rendus simples : 4 515 | 18 937 : 1 302 / 8 (aucun que P n'ait pas) |

Pour les options par défaut, la campagne aux neuf ensembles de passes (`default,0,1,2,4,8,16,32,64`) donne 0 désaccord dans chacun ; traductions changées par rapport à aucune passe : `DEAD`, `FOLD`, `REUSE` 19 007 chacune, `FACTS` 7 806, `LOADS` 5 847, `FIRST` 0, `FIXED` 14 139, toutes ensemble 19 007 (180 000 programmes en 153 s).

Lecture honnête : pour `LARP_LEGACY_MUL_PROOFS`, `LARP_WAVE_FLOW` et `LARP_FMA_FORM=fast|split`, « 0 constat ajouté » vaut sur les programmes où le chemin s'ouvre (nombres ci-dessus), pas sur 20 000. Pour `LARP_FMA_FORM`, ni l'interprète console ni `dxil.rs` ne fusionnent ni ne donnent leur sens aux drapeaux fast-math : `fast` et `split` sont tenus à la console avec le produit arrondi, ce qui vérifie la structure de la traduction (accumulateur, régions, passes), pas la précision que la carte en tirera. `guarded` est inexact par conception (documenté dans `lower.rs` et dans `mod.rs` `the_guarded_legacy_product_differs_by_zeros_signs_and_zeros_by_infinities`) : ses 1 369 programmes se réduisent aux deux cas annoncés, `v_mul_legacy_f32 v7, 0, v2` avec `v2 = +inf` (NaN au lieu de +0) et `v_mul_legacy_f32.neg1.abs1 v4, 0, 0` (−0 au lieu de +0) ; ces deux fichiers ne restent pas dans le corpus, qui rejoue sans le réglage.

## 9. Constats et classification

| Constat | Où le voir | Classe | Suite |
|---|---|---|---|
| Signe d'un NaN nié par un modificateur : la console inverse le bit de signe d'une source niée, NaN compris ; la traduction écrit `-x` comme `fsub -0.0, x` (LLVM 3.7 n'a pas `fneg`), que `dxil.rs` exécute comme une soustraction qui rend le NaN tel quel, calmé | `corpus/known-negated-nan.txt` : `v_fma_f32.neg3.abs5 v8, 0, v1, 0` avec `v1 = 0x7fc00000` stocke `0x7fc00000`, la console `0xffc00000` ; 144 programmes sur 2 000 du générateur complet avant classement (tous réduits à cette cause : `v_fma`, `v_fmac`, `v_mad`, `v_mac`, et une fois à travers `v_max_i32`), puis 1 061 sur 20 000 en zone connue | liberté de l'hôte (IEEE 754 ne fixe pas le signe d'un NaN rendu par une soustraction) et choix de modèle de l'interprète DXIL ; pas une erreur de traduction pour un pilote qui lit `fsub -0.0, x` comme une négation, ce que fait LLVM | zone connue `the sign of a NaN a modifier negates`, reconnue par une seconde référence (`reference(case, true)`, la négation écrite `v_sub_f32 -0, x`). Un `xor` entier du bit de signe rendrait la traduction exacte au bit sans hypothèse ; non fait (changement de `src/` et des octets de toutes les traductions concernées). Sur la carte : vérifier que le pilote fait de `fsub -0.0, x` un modificateur `neg` |
| `LARP_FAST_LEGACY_MUL=guarded` : 1 369 programmes sur 20 000 en désaccord | section 8 ; réduits à `v_mul_legacy_f32 v7, 0, v2` (`v2 = +inf` : NaN au lieu de +0) et `v_mul_legacy_f32.neg1.abs1 v4, 0, 0` (−0 au lieu de +0) | drapeau inexact par conception, documenté | rien à corriger ; le portail le rejette, comme il doit |
| Refus induits par une transformation exacte (9 variantes sur plus de 30 000) | section 6.2 ; `LARP_FUZZ_START=0x2000000b5 LARP_FUZZ_VARIANT=0` | précision du traducteur (refus prudent), pas une erreur | à regarder si ces refus coûtent des programmes du titre : les analyses de masque lu comme donnée et de retenue scalaire ne distinguent pas un chemin mort |
| Réglage `LARP_FMA_FORM=fmad` | section 8 | sans objet : c'est la forme par défaut, le portail ne change aucune traduction et le test le rejette pour « rien testé » | attendu |
| Raccourci du facteur constant, sorts des produits legacy | couverture | couverts : facteur constant fini non nul dans 2 325 programmes sur 20 000, sorts vus sous `LARP_LEGACY_MUL_PROOFS` et `guarded` | rien |
| Passe `FIRST` jamais exercée, `LARP_SCALAR_MEMORY` jamais exercé | section 3.3 | trous de couverture du harnais, pas du générateur seul | un hôte en waves de 32 pour une wave64 (barrière dans `dxil.rs`) ; des chargements scalaires de mémoire du titre dans `gen.rs` |
| `omod` traduit par une multiplication quel que soit MODE | lecture de `lower.rs` `write_f` et de LLVM `SIFoldOperands` | question ouverte, pas un constat mesuré | trancher sur la carte avant de générer `omod` |
| N2 (`v_min_f32`/`v_max_f32` de deux NaN) | notes de `vir` | ouvert, non touché | les transformations métamorphiques n'échangent pas d'opérandes flottants pour cette raison |

## 10. Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | En attente de validation sur la RX 6700 XT |
|---|---|---|---|---|---|
| Compte de campagne et résumé JSON (`census.rs`) | oui | oui (campagnes de la section 8) | non vérifié ici : `cargo check --target x86_64-pc-windows-msvc` s'arrête sur `blake3`, qui demande `ml64.exe` ; le code ajouté est du Rust portable sans `cfg`, compilé par le job `windows` du second passage | tests rapides : en cours : le premier passage de la CI du laboratoire (`a1be5eb`) précédait la fusion de ce travail, le second, sur la branche entièrement fusionnée, le lance ; les campagnes, ignorées, non | sans objet (interprètes seulement) |
| Couverture (instructions, paires, formes, décisions) | oui | oui | comme ci-dessus | non | sans objet |
| Générateurs classique, complet, essaim | oui | oui | comme ci-dessus | `swarm_programs_match_the_console` à chaque `cargo test` : en cours : le premier passage de la CI du laboratoire (`a1be5eb`) précédait la fusion de ce travail, le second, sur la branche entièrement fusionnée, le lance | sans objet |
| `v_fma_f32`, `v_fmac_f32` comparés non fusionnés | oui | oui | comme ci-dessus | non | oui : fusion ou non du FMad par le pilote (sondes 3 et 34) |
| Modificateurs `neg`, `abs` | oui | oui | comme ci-dessus | non | oui : signe d'un NaN après `fsub -0.0, x` sur le pilote |
| `clamp`, `omod` | non | non | non | non | `omod` sous MODE dénormaux gardés à trancher d'abord |
| Tests métamorphiques | oui | oui | comme ci-dessus | tests rapides : en cours : le premier passage de la CI du laboratoire (`a1be5eb`) précédait la fusion de ce travail, le second, sur la branche entièrement fusionnée, le lance | sans objet |
| Réduction par caractéristiques | oui (outil) | oui (mesure de la section 7) | comme ci-dessus | non | sans objet |

## 11. Reproduire

```sh
# générateurs à budget égal
LARP_FUZZ_GEN=classic LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
LARP_FUZZ_GEN=swarm LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
# options par défaut (neuf ensembles de passes), générateur complet
LARP_FUZZ_SEEDS=20000 cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
# un portail, avec une variante métamorphique par programme
LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_META=1 LARP_FUZZ_GATE=LARP_WAVE_FLOW=proven \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
# un programme, une variante
LARP_FUZZ_START=0x2000000b5 LARP_FUZZ_VARIANT=0 cargo test -p larp-shader --lib the_program_of_a_seed -- --ignored --nocapture
# la réduction par caractéristiques
LARP_FUZZ_GEN=swarm LARP_FUZZ_SEEDS=12 cargo test -p larp-shader --release --lib reductions_with_and_without_features -- --ignored --nocapture
```
