# Preuves SMT du traducteur de shaders

Objectif O6 de l'[audit](audit.md), d'après la [recherche](recherche-compilateurs.md) (sections 4 à 6 et 10). Branche `viper/autolab-smt`, partie de `viper/autolab` à `40c99c8`. Les numéros de ligne `lower.rs:N`, `proofs.rs:N` et `bitcode.rs:N` sont ceux de ce commit.

Tout ce qui suit est prouvé ou réfuté **dans un modèle** : la sémantique de la console est celle de la table `vir` sous un MODE choisi, celle de l'hôte un ensemble de libertés tirées de D3D12 et de DXIL. Une preuve ne garantit rien du matériel. Ce qu'une preuve suppose est écrit à la section 2 ; ce que la carte doit trancher est à la section 12.

Le code vit hors de `src` (aucun effet sur la clé du cache de shaders) : `crates/larp-shader/vir/smt.rs` (solveur), `smt_expr.rs` (expressions de `vir`), `smt_fp.rs` (modèle flottant de l'hôte et formes écrites d'après `lower.rs`), `smt_tv.rs` (validation de traduction), `smt_uniform.rs` (uniformité), `smt_tests.rs` (tests), et `crates/larp-shader/difftest/dxil_smt.rs` (lecture symbolique d'un module DXIL, montée sous `dxil.rs`). Lignes d'enregistrement : `vir/mod.rs`, une ligne `mod` dans `difftest/dxil.rs`, et `vir/harness.rs` (l'hôte du banc exposé sans l'exécuter, et `alone`).

## 0. En bref

1. Les 22 règles de `vir/rules.rs` sont décidées sur toutes les entrées de 32 bits : 10 prouvées, 12 réfutées, aucune inconnue, aucune hors domaine ; chacune passe d'abord la question d'applicabilité de Crocus. Les verdicts sont ceux qu'attend `rules.rs` et ceux de l'énumération.
2. Le produit legacy : les gardes `minabs` (défaut) et `or` (RDNA 4) sont **prouvées** là où l'hôte traite les dénormaux comme le MODE de la console (gardés des deux côtés, ou vidés des deux côtés), et réfutées dès qu'un test de zéro peut lire un dénormal autrement que le produit. `masked`, `fast`, `LARP_FAST_LEGACY_MUL=1` et `=guarded` sont réfutées partout, comme documenté.
3. **Un défaut de VIper, sous une hypothèse** : le raccourci par constante (`lower.rs:5922-5941`) accepte une constante dénormale (`float_value` la dit finie et non nulle). Avec le MODE du titre (dénormaux f32 vidés) et un hôte qui vide, `v_mul_legacy_f32 v8, 1, v2` donne -0 pour `v2` négatif et NaN pour `v2` infini, là où la console donne +0, **si** la console teste le zéro après avoir vidé ses entrées (`rocjitsu`). Test de régression ignoré ; pas de correctif (section 6). **Corrigé depuis** (`6fd286ef`, branche `viper/verify-tv`) : le raccourci ne prend plus que les constantes normales ; voir [validation-traductions.md](../nuit/validation-traductions.md), section 6.
4. `LARP_LEGACY_MUL_PROOFS` (`proofs.rs`) est prouvé exact contre la console pour **tous** les faits que `Fact::new` peut produire, pas seulement ceux que le test énumère. Le cas du signe du zéro est correct : le code ne retire jamais le test d'un facteur parce que l'autre est fini et non nul. La réécriture n'est en revanche pas un raffinement de la garde `minabs` sur un hôte qui garde les dénormaux en entrée et les vide en sortie (section 5).
5. La **validation de traduction** lit le DXIL réellement émis (pas une formule recopiée) : la fixture `legacy_mul`, les produits avec preuves, les cinq formes nommées par l'environnement, les multiplications-additions et 33 entrées de la table traduites seules. 28 entrées sur 33 sont prouvées exactes, dénormaux gardés ; les 4 réfutées le sont par une liberté de l'hôte (FMad non fusionné, conversion hors plage), la dernière n'est pas traduite seule.
6. L'uniformité par auto-composition ne trouve aucune règle de `scalar.rs` fausse sur 11 fragments (215 valeurs décidées de la même façon) ; elle prouve une valeur de plus (`v1 - v1`).
7. Toutes les questions tiennent dans la seconde sauf rares exceptions ; les tests SMT par défaut prennent 26 s sur le Mac, dont 25 s pour l'uniformité.

## 1. L'interface au solveur

**Choix.** Un sous-processus z3 écrit à la main (`vir/smt.rs`, 500 lignes avec ses tests) plutôt que le crate `easy-smt` que recommande la recherche. Raisons : la CI compile avec `--locked` et d'autres agents modifient `Cargo.lock` en parallèle (Criterion), une dépendance de plus est un conflit de plus ; rien à télécharger ; les questions sont petites et sans quantificateur, écrites une fois par parcours d'arbre, donc ni l'arène de termes ni la session interactive d'`easy-smt` ne servent ; il ne faut lire que `sat`, `unsat`, `unknown` et une liste de valeurs (bit-vecteurs, booléens, flottants), ce que fait un lecteur d'expressions S de 80 lignes. Chaque question est un script SMT-LIB complet, rejouable tel quel.

**Verdicts** (`Verdict`) : `Proved` (dans le modèle), `Refuted(valeurs)` (contre-exemple concret, entrées et sorties), `Unknown(raison)` (délai, erreur, `unknown` du solveur : jamais un succès), `OutOfDomain(raison)` (la question sort de l'encodage, ou ses préconditions ne tiennent jamais : vrai par vacuité).

**Délais.** 20 s par question (`LARP_SMT_TIMEOUT_MS`), passés à z3 (`-t:`) ; le processus est tué 5 s après. Un test vérifie qu'une vraie propriété coûteuse (les facteurs d'un `fma` commutent) donne `Unknown("timeout")` sous une limite d'une milliseconde.

**Absence de z3.** `LARP_SMT_SOLVER` (chemin), sinon `z3` du `PATH`, sinon `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`. Sans solveur, chaque test écrit `SKIPPED <test>: no z3 found ...; nothing was proved` sur la sortie d'erreur du processus (non capturée par le banc de test, donc visible même quand le test passe) et rend la main ; avec `LARP_SMT_REQUIRED=1` il échoue. `LARP_SMT_DUMP=<dossier>` garde chaque script.

**Deux aides au solveur**, toutes deux sûres :

- *Recherche par paliers* : on cherche d'abord un contre-exemple parmi les 20 valeurs spéciales de `rules.rs` (zéros signés, dénormaux, plus grand fini, infinis, NaN avec charge utile) ; s'il n'y en a pas, la question entière. Sans cela, une réfutation triviale (`1.0 x -0`) a pris 16 s une fois et dépassé 20 s une autre : le solveur câble le multiplieur avant de trouver le cas évident.
- *Opérations inconnues* : on tente d'abord la preuve avec `fp.add`, `fp.mul` (et pour l'uniformité `fp.sub`, `fp.fma`) remplacés par des fonctions non interprétées. Une preuve ainsi obtenue vaut pour toute fonction, donc pour l'opération ; un contre-exemple ne vaut rien et l'on repose la question entière. C'est ce qui rend prouvables en 30 ms des comparaisons de deux multiplieurs (une garde suivie d'une somme) qui dépassaient 20 s.

## 2. Le modèle et ses hypothèses

### 2.1 Console

La sémantique console est l'entrée de la table `vir` (`spec.rs`, `table.rs`) dans une lane, `Masked(e)` lu `e` et `Old` l'ancienne destination, encodée par parcours d'arbre (`smt_expr.rs`). Un mot est un `(_ BitVec 32)` ; une opération flottante lit des `Float32` et rend les bits de son résultat avec la règle NaN de `spec.rs` (premier NaN opérande rendu silencieux, sinon `0x7FC00000`). Les 75 primitives (8 unaires, 21 binaires, 3 ternaires, 14 conditions sur 3 types, `Select`) donnent, sur 49 460 tuples (toutes les paires de valeurs spéciales et des tirages), exactement les mots d'`interp.rs`.

Le MODE est un paramètre (`smt_expr::Mode`) :

- **dénormaux f32** vidés au zéro de leur signe en entrée (`daz`) et en sortie (`ftz`) de l'arithmétique, des minimum et maximum et des comparaisons. `Mode::SPEC` les garde (c'est le modèle de `spec.rs`, de `console.rs` et de `dxil.rs`). `Mode::TITLE` les vide en entrée et en sortie.
- **arrondi** : au plus proche pair dans toutes les instanciations ; le paramètre accepte un mode symbolique.
- **ordre du test de zéro** du produit legacy : après (`ZeroTest::AfterFlush`) ou avant (`BeforeFlush`) la mise à zéro des entrées.

Hypothèses de la console, chacune nommée là où elle sert :

| | Hypothèse | Source |
|---|---|---|
| C1 | `v_mul_legacy_f32` rend **+0** quand un facteur est zéro, quel que soit l'autre (infini et NaN compris) | trois sources secondaires concordantes (tests d'InstCombine de LLVM, `fmulz` de NIR, `rocjitsu` d'AMD) ; le guide ISA RDNA 2 n'a pas été lu |
| C2 | le test de zéro se fait **après** la mise à zéro des entrées dénormales | `rocjitsu` seul ; l'autre ordre est instancié aussi |
| C3 | le MODE f32 du titre vide les dénormaux en entrée et en sortie | chaque enregistrement de programme du titre porte `0xC0` comme FLOAT_MODE (`lower.rs:636-637`) ; lu ici selon la disposition GCN/RDNA du registre MODE (`FP_DENORM` f32 = 0) ; non vérifié sur la console |
| C4 | `v_mac_legacy_f32` (VOP2 0x06) et `v_mad_legacy_f32` (VOP3 0x140) arrondissent le produit avant la somme | lecture GFX10 de Mesa (`table.rs`) ; LLVM et ACO les décodent fusionnés sur GFX10.3 : instancié aussi |

### 2.2 Hôte

`smt_fp::Host` donne la sémantique des opérations DXIL que le traducteur émet, avec les libertés que D3D12 et DXIL laissent, chacune une variable libre que le contre-exemple montre :

- **dénormaux f32** (`Denormals`) : gardés ; vidés au zéro de leur signe (D3D11.3, 3.1.3) ; lus d'une seule façon par toutes les opérations (deux choix, entrées et sorties : l'hôte que suppose `proofs.rs`) ; choisis par chaque opération pour ses entrées et pour sa sortie (le mode `any`, celui d'un module qui n'en déclare pas, comme ceux du traducteur) ; ou arithmétique fixée (gardée ou vidée) et chaque comparaison, minimum et maximum libre (`Tests`), pour isoler ce qu'un test de zéro peut lire autrement que le produit ;
- **arrondi** au plus proche pair (addition, multiplication) ; conversions entier vers flottant au plus proche pair ;
- **`dx.op` FMad** fusionné ou non (`Fusion`) ;
- **drapeaux rapides** lus comme le poison d'Alive-FP (`FastMath::Poison`) : un opérande ou un résultat NaN (`nnan`) ou infini (`ninf`) rend le résultat quelconque, `nsz` donne au zéro un signe libre, `fast` permet de fusionner un produit et une somme ;
- **FMin, FMax** : le nombre l'emporte sur un NaN ; de deux zéros de signes contraires, l'un ou l'autre ;
- **charge utile d'un NaN** produit : quelconque ;
- **conversion flottant vers entier** hors plage ou d'un NaN : quelconque (sémantique de `fptoui` en LLVM ; D3D sature, voir F7) ; **décalage** d'au moins la largeur : quelconque.

`Profile::INTERPRETER` fixe tout comme `dxil.rs` le fait (dénormaux gardés, FMad non fusionné, drapeaux sans effet) ; il ne sert qu'aux contrôles croisés.

### 2.3 Comparaison

Une sortie flottante se compare comme flottant (`=` de la théorie : tous les NaN égaux, +0 différent de -0) ; une sortie entière bit pour bit. La charge utile d'un NaN n'est donc jamais exigée : ni la console (charge non publiée) ni D3D ne la fixent.

## 3. Les règles de `vir`

Pour chaque règle : une question d'applicabilité (ses faits sont-ils satisfiables ?), puis l'équivalence `lhs = rhs` bit pour bit sous les faits, dans le modèle de `spec.rs`. Un contre-exemple est rejoué dans `interp.rs`, qui doit donner les deux mêmes mots.

| | Nombre | Règles |
|---|---|---|
| Prouvées | 10 | formes `or` et `minabs` ; par une constante finie non nulle (un seul test) ; un registre par lui-même ; les cinq règles de `proofs.rs` qui doivent tenir ; `guarded` sur des facteurs finis au signe du zéro près |
| Réfutées | 12 | `masked` et `fast` ; le raccourci sans son fait ; minimum par comparaison et sélection ; les cinq règles fausses de `proofs.rs` ; `guarded` sans fait ; `fma` contre produit puis somme, avec et sans le fait « fini » |
| Inconnues | 0 | |
| Hors domaine | 0 | (un test vérifie qu'une règle sur `Masked` et une règle aux faits contradictoires sortent hors domaine) |

Toutes les règles s'appliquent (aucune n'est vraie par vacuité). L'audit comptait 21 règles ; la branche en porte 22. Exemples de contre-exemples : `masked` avec a = -0, b = 1,0 (console +0, forme -0) ; « un facteur jamais nul suffit » avec a = 0,5, b = -0 (+0 contre -0) ; `fma` de finis contre produit puis somme avec a = 0x00402634, b = 0xC18003A4, c = 0x002DF8B6 (dernier bit). Temps : de 10 ms à 0,7 s par règle, 1,5 à 3,6 s pour les 22.

## 4. Le produit legacy : chaque forme de garde

Formes encodées telles que `lower.rs` les émet (`smt_fp::legacy`) : `minabs` (`lower.rs:5921`, `5951-5957`), `or` (`5944-5950`), constante finie non nulle (`5922-5941`, `bitcode.rs:439-451`), `masked` (`5913-5920`), `fast` (`5910-5912`), produit simple de `LARP_FAST_LEGACY_MUL=1` (`5906-5908`) et de `=guarded` (`5958-5960`, `proofs.rs:295-299`), registre par lui-même (`5903-5905`). Chacune est en plus **prouvée égale au DXIL réellement émis** (section 8, « tel qu'écrit »).

Instanciations : MODE console gardé (`SPEC`), vidé (`TITLE`), vidé avec test de zéro avant la mise à zéro ; hôte gardé, vidé, uniforme, par opération, et les deux profils `Tests`. P prouvé, R réfuté, U inconnu (délai).

| Forme | Console gardée : hôte gardé / vidé / uniforme / par op. / tests libres (ar. gardée) / (ar. vidée) | Console vidée : idem | Console vidée, test avant : idem |
|---|---|---|---|
| `v_mul_f32` (référence) | P R R R P R | R P R R R P | R P R R R P |
| registre par lui-même | P R R R P R | R P R R R P | R P U R R P |
| `minabs` | P R R R R R | R P R R R R | R R R R R R |
| `or` | P R R R R R | R P R R R R | R R R R R R |
| constante finie non nulle (`lower.rs`) | P R R R R R | **R** R R R R R | R R R R R R |
| constante normale | P R R R R R | R P R R R R | R R R R R R |
| `masked`, `fast`, produit simple | R partout | R partout | R partout |

252 questions (avec les formes de multiplication-addition, section 7) : 21 prouvées, 230 réfutées, 1 inconnue (délai de 20 s), le reste sous 0,6 s chacune.

Lecture :

- **Exactes dans le modèle** : `minabs`, `or`, le registre par lui-même, la constante normale, dès que l'hôte traite les dénormaux comme le MODE de la console. Une colonne réfutée pour `v_mul_f32` aussi (MODE et hôte en désaccord) n'est pas imputable à la garde : c'est l'écart de MODE que toute opération flottante partage.
- **Propres à la garde** : les colonnes `Tests` réfutent `minabs` et `or` alors que `v_mul_f32` y est prouvé. Exemples : console gardée, a = +inf, b = 0x007FFFFF, la comparaison vide le dénormal et donne +0, la console +inf ; console vidée, a = 0x00000020, b = -1,0, la comparaison garde le dénormal, le produit le vide et donne -0, la console +0. C'est le cas que `proofs.rs:16-18` déclare non couvert ; il dépend du comportement de la carte (sonde S1).
- **Test de zéro avant la mise à zéro** (C2 inversée) : `minabs`, `or` et la constante sont toutes fausses avec un dénormal : a = 2,0, b = -1e-45 donne -0 sur la console (2 fois -0) et +0 sur l'hôte.
- `masked` : a = -0, b = 1,0 donne -0 au lieu de +0. `fast` : 1e-45 fois +inf donne n'importe quoi (poison) au lieu de +inf, et le signe d'un zéro est libre. Produit simple : -1 fois +0 donne -0 ; +inf fois -1e-45 (vidé) donne NaN au lieu de +0.

## 5. `LARP_LEGACY_MUL_PROOFS` (`proofs.rs`)

`tests` (`proofs.rs:173-176`) garde le test d'un facteur `x` s'il peut être nul ou dénormal, sauf si `x` et l'autre facteur ont le bit de signe clair et que l'autre est fini. La réécriture (`proofs.rs:278-312`) remplace le produit gardé par le produit seul quand aucun test ne reste, par une seule comparaison du facteur restant (`proofs.rs:305`) quand un seul reste.

L'encodage est symbolique **sur les faits eux-mêmes** : un fait est quatre constantes (bornes, NaN possible, valeur négative minuscule possible) contraintes comme `Fact::new` les produit (bornes ni NaN, ni -0, ni dénormales, ordonnées ; négatif minuscule seulement si la plage contient zéro). La question porte sur toute paire de faits et toute paire de valeurs qu'ils admettent.

| Question | `minabs` | `or` |
|---|---|---|
| contre la console gardée, hôte gardé | P | P |
| contre la console vidée, hôte vidé | P | P |
| contre la garde écrite, hôte gardé | P | P |
| contre la garde écrite, hôte vidé | P | P |
| contre la garde écrite, hôte uniforme (`proofs.rs`) | **R** | P |
| règle fausse « un facteur fini non nul suffit », console gardée | R : a = 1,0, b = -0, la forme donne -0, la console +0 | |

**Le cas du signe du zéro.** Le code fait ce qu'il faut : un facteur jamais nul perd **son** test, jamais celui de l'autre. Pour a = -2 (jamais nul, pas « propre ») et b dans une plage contenant zéro, le test de b reste, et `fmul(-2, +0) = -0` n'est jamais rendu. Retirer la garde entière parce qu'un facteur est fini et non nul est réfuté par le solveur avec exactement ce contre-exemple.

**Constat F2.** Sur un hôte qui garde les dénormaux en entrée et les vide en sortie, la garde `minabs` voit `min(|a|, |b|)` dénormal vidé à +0 et rend +0, tandis que la comparaison unique laissée par la réécriture lit le dénormal et rend le produit. Contre-exemple : a dans [-3,4e38 ; -131072], b = -1e-45 (fait de b : [-2,11 ; 3,61] avec négatifs minuscules) ; la garde donne +0, la réécriture 4,8e-7. Le commentaire « the same bits with fewer instructions » (`lower.rs:2290-2292`) est donc vrai pour la garde `or` et pour un hôte qui garde ou vide partout, pas pour `minabs` sur cet hôte mixte. Ce n'est pas une erreur contre la console : la réécriture y donne la valeur de la console aux dénormaux gardés. Le test énumératif de `proofs.rs` ne pouvait pas le voir : il modélise la garde comme `a == 0 || b == 0`, sans la sortie du minimum.

## 6. Le raccourci par constante (constat F1)

Corrigé depuis (`6fd286ef`) : C2 est désormais soutenue par LLVM, NIR, rocjitsu et une capture RDNA 1 ; le raccourci ne prend que les constantes normales, prouvé exact sous le MODE du titre ([validation-traductions.md](../nuit/validation-traductions.md), section 6). Ce qui suit décrit l'état d'avant.

`legacy_mul` ne teste que l'autre facteur quand l'un est une constante que `float_value` trouve « finie et non nulle » (`lower.rs:5922-5943`). Un dénormal l'est. Une constante dénormale arrive facilement : les constantes entières en ligne 1 à 64 sont, lues comme flottants, des dénormaux (`v_mul_legacy_f32 v8, 1, v2` multiplie par 2^-149).

- Console gardée, hôte gardé : prouvé.
- Console vidée (C3), hôte vidé, test après la mise à zéro (C2) : **réfuté**. La console voit la constante comme un zéro et rend +0 ; l'hôte rend `+0 x v2`, soit -0 pour v2 = -3,4e38 (contre-exemple de la validation du module émis) et NaN pour v2 infini.
- Avec la restriction aux constantes normales, la même instanciation est prouvée.

Le même couple de valeurs donne donc deux résultats différents selon que le facteur dénormal est une constante (raccourci) ou un registre (garde `minabs`) : l'un des deux chemins est faux sous un hôte qui vide, quel que soit l'ordre réel. Lequel dépend de C2. Si la console teste le zéro **avant** de vider, toutes les gardes sont fausses pour un opérande dénormal (section 4) et le raccourci, lui, devient juste pour une constante dénormale. Le correctif (`is_normal()` au lieu de `is_finite() && != 0.0`) n'est donc pas certain : **non appliqué**. Le test `a_legacy_product_by_a_denormal_constant_is_exact_with_the_titles_mode` est ignoré avec le contre-exemple ; `a_legacy_product_by_a_denormal_constant_differs_with_the_titles_mode` fixe le comportement actuel. Les deux interpréteurs du banc gardent les dénormaux et ne peuvent pas le voir.

## 7. Multiplications-additions

`v_fma_f32` de la console est fusionné, un arrondi. Formes de `LARP_FMA_FORM` (`lower.rs:5667-5675`) :

| Forme | Verdict | Contre-exemple | Classe |
|---|---|---|---|
| `fmad` (défaut), hôte qui fusionne | P (console gardée et vidée) | | |
| `fmad`, hôte libre | R, toujours avec `fused = false` | a = 2, b = 3,4e38, c = -3,4e38 : console 3,4e38, hôte +inf (dépassement du produit) ; ou dernier bit avec des dénormaux | liberté de DXIL (FMad n'est pas défini fusionné) ; la carte ne fusionne pas (sondes 3 et 34) : la traduction par défaut est inexacte sur la RX 6700 XT (constat L1 connu) |
| `split` | R | 3,4e38 x (-3,4e38) + inf : console +inf, hôte NaN | inexact par conception, opt-in |
| `fast` | R | inf x (-inf) + 0 : poison | inexact par conception, opt-in |

`v_mac_legacy_f32` traduit garde puis `fadd` (`lower.rs:11391-11395`, `v_mad_legacy_f32` de même `11399-11411`) : **prouvé** contre l'entrée de la table (lecture GFX10, C4) ; **réfuté** contre la lecture fusionnée de GFX10.3 : a = b = -3,4e38, c = -inf donne -inf fusionné et NaN traduit ; a = 1e-45, b = -1e-45, c = +0 donne -0 fusionné et +0 traduit. Confirme le point T3 de [vir-design.md](../vir-design.md) ; il ne pèse que si le titre contient ces opcodes (VOP3 0x140 : 0,06 % du code).

## 8. Validation de traduction : le DXIL émis

`difftest/dxil_smt.rs` lit le module que produit le traducteur réel pour un thread : tout ce qui ne dépend pas des entrées (handles, adresses, constantes) est calculé comme `dxil.rs` le calcule ; les trois mots d'entrée du thread sont des variables ; chaque opération flottante passe par le modèle d'hôte de la section 2.2 ; un `bitcast` d'une valeur chargée garde ses bits exacts, un résultat arithmétique ne les connaît qu'au NaN près. Opérations lues : arithmétique entière et flottante, `fcmp`/`icmp`, `select`, conversions, `extract`, et les `dx.op` FAbs, Round, IsSpecialFloat, FMin, FMax, UMin/UMax/IMin/IMax, FMad, LegacyF16ToF32, les accès aux tampons et les identifiants de thread. Un branchement sur une valeur libre est refusé (code en ligne droite seulement).

Côté console, chaque instruction du corps est son entrée de table dans une lane (`smt_tv::console`). La question porte sur chaque colonne stockée, pour toutes les entrées.

| Programme (traduit par le traducteur livré) | Console gardée, hôte gardé | Console vidée, hôte vidé | Hôte libre par opération |
|---|---|---|---|
| fixture `legacy_mul` (`minabs`, 2,0 x v1, v3 x v3, `v_mul_f32`) | P | P | R |
| produits avec `LARP_LEGACY_MUL_PROOFS` (`[0, 4, 0, 0]` : quatre gardes réduites à une comparaison) | P | P | R |
| `v_mul_legacy_f32 v8, 1, v2` | P | **R** (F1) | |
| `LARP_LEGACY_MUL_FORM=or` (processus à part) | P | P | |
| `masked`, `fast`, `LARP_FAST_LEGACY_MUL=1`, `=guarded` (processus à part) | R | R | |
| `v_fma_f32` et `v_fmac_f32`, `fmad` / `split` / `fast` | R / R / R | | |
| idem `fmad`, hôte qui fusionne | P | P | |
| `v_mac_legacy_f32` | P | P | |

**Balayage de la table** (remplacé depuis par la validation de 471 formes de `vir/smt_forms.rs`, [validation-traductions.md](../nuit/validation-traductions.md)). Chaque entrée qui écrit le VGPR d'une lane à partir de valeurs (33 entrées), traduite seule (`name v8, v1, v2, v3`), console et hôte gardant les dénormaux : 28 prouvées (`v_mov_b32`, addition, soustraction, produit, produit legacy, minimum et maximum flottants, `v_mac_f32`, `v_mac_legacy_f32`, les 10 opérations entières, les 3 décalages, les 2 `bfe`, les 4 conversions entre f16, f32 et entiers vers flottant) ; 4 réfutées : `v_fma_f32` et `v_fmac_f32` (FMad non fusionné), `v_cvt_u32_f32` et `v_cvt_i32_f32` (v1 = -1,0 : la console sature à 0, la conversion LLVM hors plage est celle de l'hôte ; F7) ; `v_div_fmas_f32` n'est pas traduite seule (elle lit VCC). `v_min_f32` et `v_max_f32` sont prouvées : le désaccord N2 de [vir-design.md](../vir-design.md) porte sur la charge utile des NaN, que la comparaison ne retient pas.

**Formes écrites contre DXIL émis.** Chaque forme de `smt_fp` (sections 4 et 7) est prouvée égale, pour toute entrée, à la colonne correspondante du module émis, sur un hôte qui garde et sur un hôte qui vide : les trois gardes de la fixture, le registre par lui-même, `v_mul_f32`, la constante dénormale, les quatre formes nommées par l'environnement, les trois formes de `fma` et `v_mac_legacy_f32`. Les formules recopiées de `lower.rs` ne sont donc pas une troisième sémantique non validée.

## 9. Contrôles croisés

| Encodage | Contre | Entrées | Résultat |
|---|---|---|---|
| 75 primitives de `spec.rs` | `interp.rs` | 49 460 tuples (paires de 20 valeurs spéciales, tirages) | identiques bit pour bit |
| lecture symbolique de chaque module (profil `INTERPRETER`) | `difftest/dxil.rs` | 13 dispatchs de 64 threads (paires de 24 valeurs spéciales, tirages) | identiques (au NaN près pour une sortie flottante) |
| côté console (entrées de la table, MODE de `spec.rs`) | `difftest/console.rs` | les mêmes | identiques bit pour bit |
| formes écrites de `smt_fp` | modules émis | toutes (preuve) | égales |

Par programme : 6 656 valeurs comparées (3 328 contre `dxil.rs`, 3 328 contre `console.rs`) ; 3 328 pour les programmes de `fma`, que `console.rs` n'exécute pas. Valeurs : ±0, ±inf, NaN silencieux, signalant et à charge utile, dénormaux des deux signes, plus petit normal, plus grand fini, bornes des entiers, bords de f16, comptes autour de 32.

## 10. Uniformité par auto-composition

`smt_uniform.rs` exécute un fragment en ligne droite dans plusieurs lanes à la fois, sur deux vagues : les paramètres racines sont les mêmes partout, les autres SGPR libres par vague, les VGPR et l'index de lane libres par lane ; les threads d'une vague occupent ses premières lanes (dispatch de calcul). Chaque `v_readfirstlane_b32` reçoit, par vague, une lane témoin placée à la première lane active de l'EXEC du moment ; un ballot est un masque libre de la vague qui porte le bit de chaque lane ; deux lanes de même index sont la même lane ; un chargement lit une fonction inconnue de son adresse, partagée là où la précondition de sa région est déclarée. Une valeur est uniforme si aucune entrée ne la rend différente entre deux lanes qui portent un thread.

Sur les six fixtures en ligne droite (dont celle du contre-exemple (v) de la revue de `scalar.rs`), trois autres contre-exemples en ligne droite de cette revue et deux fragments (`v1 - v1`, lectures de première lane sous masque), contre `scalar::classes` : **215 valeurs décidées de la même façon, aucune que `scalar.rs` prouve et que le solveur réfute, une que le solveur prouve en plus** (`v_sub_nc_u32 v6, v1, v1`). Deux faux contre-exemples des premières versions du modèle (une lecture de première lane libre par lane, puis des lanes témoins sans thread) ont été corrigés dans le modèle, pas dans `scalar.rs`. La règle « `v_readfirstlane_b32` d'une valeur uniforme est uniforme, gardée ou non » tient en calcul parce que la lane 0 porte toujours un thread ; elle n'a pas été vérifiée pour un étage pixel (lanes d'aide, EXEC initial non contigu).

Limites : ligne droite seulement (pas de jointure, règles 6 à 8 de `scalar.rs` hors champ), wave32, masques d'un mot.

## 11. Classement des contre-exemples

| Contre-exemple | Classe |
|---|---|
| gardes `minabs`, `or` et constante quand un test de zéro lit un dénormal autrement que le produit | liberté de D3D12/DXIL (`any`) : sonde S1 |
| gardes et produits quand le MODE de la console et le traitement des dénormaux par l'hôte diffèrent | liberté de D3D12 et MODE du titre (C3) : sondes S2 et S3 |
| gardes avec test de zéro avant la mise à zéro | hypothèse C2 inversée : sonde S4 |
| `masked`, `fast`, `LARP_FAST_LEGACY_MUL=1` et `=guarded` | inexact par conception, derrière un drapeau opt-in |
| raccourci par une constante dénormale, MODE du titre, hôte qui vide (F1) | **défaut de VIper** sous C2 et C3 |
| `minabs` contre la réécriture de `proofs.rs` sur un hôte mixte (F2) | liberté de DXIL ; promesse « mêmes bits » trop large, pas d'erreur contre la console |
| `fmad` non fusionné | liberté de DXIL, réalisée sur la RX 6700 XT (sondes 3 et 34) |
| `split`, `fast` de `LARP_FMA_FORM` | inexact par conception, opt-in |
| `v_mac_legacy_f32` contre la lecture fusionnée GFX10.3 | hypothèse C4 (T3) |
| `v_cvt_u32_f32`, `v_cvt_i32_f32` hors plage (F7) | liberté de LLVM ; D3D sature et le commentaire de `lower.rs` dit la saturation vérifiée sur la RX 6700 XT et WARP |

## 12. Sondes matérielles proposées (non implémentées)

À ajouter à `viper-probe`, chacune avec les valeurs du contre-exemple qui la motive. Aucune ne fait exécuter `v_mul_legacy_f32` : le pilote Windows ne l'émet pour aucune forme connue.

- **S1. Dénormal lu par un test de zéro contre un produit.** Programme DXIL sans mode dénormal déclaré, avec la garde `minabs` et la garde `or` telles qu'émises, sur (+inf, 0x007FFFFF), (0x00000020, -1,0), (0x00800000, 0x80000001) : la comparaison `oeq 0`, `FMin` et `fmul` traitent-ils un dénormal de la même façon ? Lire aussi le listing RGA (mode de dénormaux du programme compilé).
- **S2. Traitement des dénormaux f32 par défaut** dans le DXIL du traducteur : `fmul` de (0x00800000, 0,5) (résultat dénormal) et de (0x00000001, 2^100) (entrée dénormale), séparément pour l'entrée et la sortie.
- **S3. MODE f32 réel du titre** (C3) : vérifier sur la console ou dans le code du titre (`s_setreg` de `FP_DENORM`, `s_denorm_mode`) que les dénormaux f32 sont vidés ; à défaut, le relevé de FLOAT_MODE suffit si la disposition du registre est confirmée par le guide ISA.
- **S4. Ordre du test de zéro de `v_mul_legacy_f32`** (C2) : hors D3D12 (Linux et RADV si celui-ci émet l'instruction sur GFX10.3, ou la console), sur (2,0, -1e-45) et (1e-45, -1,0) avec dénormaux vidés : +0 ou -0 ?
- **S5. Contraction de `LARP_FMA_FORM=fast`** : le pilote fusionne-t-il `fmul fast` puis `fadd fast` ? Listing RGA, et valeurs (2, 3,4e38, -3,4e38), (0,5, 0x007FFFFF, 0x00000001).
- **S6. Drapeaux rapides sur le produit legacy** (`LARP_LEGACY_MUL_FORM=fast`) : ce que la carte rend pour 1e-45 x +inf, -1 x +0, NaN x 0.
- **S7. Conversions hors plage** (`fptoui`, `fptosi` de -1,0, 2^32, NaN) : déjà vérifiées selon `lower.rs` ; à garder comme sonde de non-régression.

## 13. Temps du solveur

z3 5.5.0 sur le Mac. Questions typiques : 10 à 500 ms ; les plus longues (preuves de modules avec contraintes de faits) 0,7 à 1 s. Une seule question de la matrice complète dépasse le délai (registre par lui-même, console vidée avec test avant, hôte uniforme : `Unknown`, affiché, non compté). Tests SMT par défaut : 26 s en parallèle sur le Mac, dont 25 s pour l'uniformité (216 questions de valeurs sur 11 fragments) ; sans elle, moins de 10 s. Matrice complète (test ignoré `every_form_in_every_instantiation`) : 252 questions en quelques minutes. Suite entière `cargo test -p larp-shader` sur le Mac : 173 tests réussis, 7 ignorés, 53 s.

## 14. CI

Le job `portable` (Ubuntu) installe z3 (`sudo apt-get install -y z3`) et pose `LARP_SMT_REQUIRED=1` : l'absence du solveur y fait échouer les tests au lieu de les sauter. Le premier passage de la branche du laboratoire (exécution archived, commit `a1be5eb`) a été vert en entier, preuves SMT comprises, avec le z3 du paquet Ubuntu, plus ancien que 5.5.0 : les scripts n'utilisent que SMT-LIB 2 standard et l'option `-t:` de z3. Un second passage, sur la branche entièrement fusionnée, est en cours à la rédaction. Sous Windows, sans z3, chaque test écrit sa ligne `SKIPPED` et passe ; installer z3 (archive des versions de z3) suffirait à les faire tourner. Le cache des verdicts par empreinte de script (VeriISLE) n'est pas fait : avec ces temps, il n'est pas utile.

## 15. Ce qui n'est pas fait

- Les passes `bitcode::opt` ne sont pas vérifiées comme règles (seuls des modules en ligne droite, passes comprises, sont validés de bout en bout).
- Pas de jointure ni de boucle dans la validation de traduction ni dans l'uniformité ; pas de wave64 ; pas d'étage pixel.
- Les transferts de faits de `proofs.rs` (`Fact::add`, `mul`, `max_min`...) ne sont pas prouvés symboliquement ; seuls `tests` et la réécriture le sont, pour tous les faits bien formés.
- Pas de second solveur (cvc5, Bitwuzla) ; z3 seul est cru.
- Les preuves ne tournent qu'en CI Linux : sous Windows, elles sont compilées par le job `windows` et sautées faute de z3.
- Aucune sonde implémentée.

## 16. Statut

| Outil | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | En attente de validation sur la RX 6700 XT |
|---|---|---|---|---|---|
| Interface au solveur (`vir/smt.rs`) | oui | oui (z3 5.5.0) | oui : job `windows`, tests sautés (`SKIPPED`, pas de z3) | oui : job `portable`, z3 exigé, passage archived (`a1be5eb`) vert | sans objet |
| Encodage des expressions de `vir`, règles à pleine largeur | oui | oui | oui : job `windows`, tests sautés (`SKIPPED`, pas de z3) | oui : job `portable`, z3 exigé, passage archived (`a1be5eb`) vert | sans objet |
| Modèle flottant de l'hôte, gardes, `proofs.rs`, `fma` | oui | oui | oui : job `windows`, tests sautés (`SKIPPED`, pas de z3) | oui : job `portable`, z3 exigé, passage archived (`a1be5eb`) vert | oui : hypothèses C1 à C4 et sondes S1 à S6 |
| Validation de traduction (`dxil_smt.rs`, `smt_tv.rs`) | oui | oui | oui : job `windows`, tests sautés (`SKIPPED`, pas de z3) | oui : job `portable`, z3 exigé, passage archived (`a1be5eb`) vert | oui : mêmes sondes |
| Uniformité par auto-composition | oui | oui | oui : job `windows`, tests sautés (`SKIPPED`, pas de z3) | oui : job `portable`, z3 exigé, passage archived (`a1be5eb`) vert | sans objet (calcul seulement) |
| Constat F1 (constante dénormale) | test de régression ignoré | oui | oui : job `windows`, tests sautés (`SKIPPED`, pas de z3) | test ignoré ; le test qui fixe le comportement actuel passe : job `portable`, `a1be5eb` | oui : S3 et S4 |
