# Synthèse de formes d'émission : le moteur `viper-synth` et sa première campagne

Branche `viper/synth`, partie de `viper/autolab` à `97ade3e3`. Crate `crates/viper-synth`, commande `viper-lab synth`. Ce document rend compte du moteur construit d'après la [recherche sur la synthèse](recherche-synthese.md) (sections 3 et 4 ; le fichier est sur la branche `viper/night`, pas encore sur celle-ci), qui réalise la partie « énumérer et prouver » de l'expérience E1 de l'[annexe d'autoréglage](../lab/recherche-autotuning.md) (question 6), et de ce que sa première campagne a trouvé. Rapport brut de la campagne : [synth/report.md](synth/report.md) ; registre des règles : [synth/rules.jsonl](synth/rules.jsonl). Le cadre de preuve, les hypothèses C1 à C4, les sondes S1 à S7 et le constat F1 sont ceux de [preuves-smt.md](../lab/preuves-smt.md).

Tout ce qui est dit prouvé l'est **dans le modèle** : la console est la sémantique de `vir` sous un MODE (dénormaux f32 gardés comme `vir/spec.rs`, ou vidés comme le titre sous C3), l'hôte un ensemble de libertés de D3D12 et de DXIL, celles de `vir/smt_fp.rs` (`preuves-smt.md` §2). Une preuve ne garantit rien du matériel. Un coût est une estimation statique (`cost.rs`), jamais une vitesse : une forme moins chère sur le papier n'est qu'une candidate, à classer par RGA (F2) puis par les courses du laboratoire (F4). Tous les temps sont ceux du moteur lui-même (énumération et z3), mesurés sur le Mac de travail pendant qu'il servait à d'autres travaux ; aucun n'est le temps d'un shader.

Étiquettes :

- **[P]** prouvé dans le modèle par z3 ; **[R]** réfuté, contre-exemple à l'appui ; **[U]** inconnu (délai de z3), jamais compté comme un succès ;
- **[Mac]** compté ou chronométré par le moteur sur le Mac (z3 5.5.0) ; les comptes sont exacts et reproductibles, les temps ne le sont pas ;
- **[E]** estimation statique de `cost.rs`, qui repose sur des hypothèses sur le pilote (section 2.5) ;
- **[H]** hypothèse non vérifiée : C1 à C4, H1 (section 2.4) ;
- **[D]** fait de la branche : code et tests ;
- **[I]** inférence de l'auteur ;
- **[NF]** non fait.

## 0. En bref

- **Construit** [D] : une crate portable à part, sans rien changer à `crates/larp-shader` : un langage d'opérations DXIL et console, un évaluateur concret sous environnements d'hôte, un encodage SMT, une vérification étagée par z3 en sous-processus, une énumération ascendante avec équivalence observationnelle et cinq élagages, une division en cas à un et deux niveaux, une boucle CEGIS, des préconditions à la Hydra, un registre JSONL avec cache, et la commande `viper-lab synth`.
- **Bancs** [P][Mac] : Brahma P1–P18 et P21 trouvés à la taille connue ou en dessous, P22–P25 manqués ; les 22 règles de `vir` reproduites (10 prouvées, 12 réfutées) ; évaluateur et encodage identiques à `vir/interp.rs`, `smt_expr.rs` et `smt_fp.rs` sur tous les points comparés.
- **Produit legacy** [P][E] : `minabs` et `or` retrouvés par la recherche, avec trois formes nouvelles (la jumelle de De Morgan de `or`, deux gardes imbriquées) ; aucune forme d'ISA estimée plus basse que `minabs` jusqu'à 5 opérations (recherche complète), dans les deux MODE.
- **Robustesse** [P][R] : toutes ces gardes tombent dès qu'un test de zéro peut lire un dénormal autrement que le produit ; deux tests entiers du zéro écrits à la main et une garde à `fneg` trouvée par la recherche résistent à l'hôte adverse et aux comparaisons libres (9 modèles sur 15), pas aux dénormaux lus d'une seule façon ou par opération, et coûtent 7 à 8 opérations DXIL.
- **Raccourci par constante** [R][P] : le constat F1 est reproduit ; l'inférence de préconditions trouve `(fadd (fmul k b) 0.0:f32)` exacte pour une constante normale de valeur absolue au moins 1, dans les deux MODE (2 opérations au lieu de 3 [E]).
- **fma** [P][U][R] : z3 ne décide pas en 10 s les identités de `fma` à addende libre ; `(fmad x 2.0:f32 -1.0:f32)` (décodage d'une normale) est exacte quel que soit le choix de fusion du pilote ; `(fmul a b)` remplace `fma(a, b, -0)` sous le MODE du titre.
- **Idiomes entiers** [P][E] : des formes plus courtes en DXIL pour `v_mul_u32_u24`, `v_mad_u32_u24`, `v_bfe`, `v_bfi_b32`, `v_bfm_b32`, `v_mbcnt`, `v_med3_i32`, `v_min3_u32` ; plusieurs reposent sur H1, et seul RGA dira si le pilote ne replie pas déjà les formes de `lower.rs`.
- **Négatifs** [Mac] : rien de mieux pour `v_mul_hi_u32` (jusqu'à 5 opérations) ni pour `v_lshl_add_u32` à décalage variable (jusqu'à 3) ; le produit-somme legacy n'est exploré qu'à la taille 2 dans son budget.
- **Pas fait** [NF] : aucune règle n'atteint le traducteur ; ni RGA, ni carte, ni WARP, ni passage de CI ; récolte sur données synthétiques seulement ; pas de recoupement avec `difftest/dxil.rs`.

## 1. Conception et justification

### 1.1 L'algorithme

Le moteur suit le choix de la recherche (§3.1) : énumération ascendante typée, avec équivalence observationnelle (OE) sur un ensemble de points qui grossit par contre-exemples ; z3 n'intervient que sur les candidats finaux (vérification, contre-exemple), sur le témoin d'une précondition et sur l'inférence de préconditions. Les raisons sont celles de la recherche : (a) la sémantique déclarative donne à la fois l'évaluation et l'encodage ; (b) avec un solveur à 10–500 ms la question, la recherche doit être presque sans solveur, et l'OE la rend telle ; (c) les cibles sont courtes ; (d) il faut toutes les formes minimales, puisque seul le pilote les départage ; (e) Souper a déjà fait le chemin du CEGIS complet vers l'énumération. Pour les gardes en `select` du produit legacy, la division en cas d'EUSolver (§2.6) remplace l'énumération exhaustive au-delà de la taille complète.

Ce que la campagne en montre [Mac] : z3 domine le temps des problèmes flottants. Sur `legacy-mul/kept`, 9 044 919 candidats sont énumérés en 18,4 s (somme des niveaux) et 53 questions à z3 prennent 32,5 s. Les dix problèmes `legacy-mul` posent 621 des 1 002 questions de la campagne. Et le vérificateur voit peu de candidats faux : 18 contre-exemples en tout sur les 72 problèmes, aucun sur les dix problèmes `legacy-mul` : les points de départ y écartent les formes fausses avant z3 [I].

### 1.2 Une crate à part, z3 en sous-processus, aucun outil nouveau

- **Portable** [D]. `crates/viper-synth` n'a aucune dépendance Windows ; ses dépendances (`anyhow`, `blake3`, `serde`, `serde_json`) sont déjà dans l'espace de travail ; `larp-shader` n'y est qu'une dépendance de développement, pour le test de recoupement avec `vir`.
- **Rien dans le traducteur** [D]. Aucun fichier de `crates/larp-shader` n'est modifié (ni `src`, ni `vir`) : le DXIL émis, la clé du cache de shaders et les preuves existantes sont inchangés.
- **z3 en sous-processus** [D]. `vir/smt.rs` n'est utilisable que depuis les tests de `larp-shader` ; `smt.rs` refait la même interface : un script SMT-LIB complet par question, rejouable, les mêmes variables `LARP_SMT_SOLVER`, `LARP_SMT_TIMEOUT_MS` (10 s par défaut ici, 20 s dans `vir`), `LARP_SMT_DUMP`, `LARP_SMT_REQUIRED`.
- **`vir` monté tel quel** [D]. `tests/vir.rs` monte `crates/larp-shader/vir/{spec,table,types,interp,smt,smt_expr,smt_fp,rules}.rs` sans les modifier, par `#[path]` (gfx10 et ir pris de `larp_shader`, un `harness` réduit qui ne donne à `rules.rs` que son pas de xorshift).
- **Aucun outil nouveau** [D]. z3 5.5.0 était déjà sur le Mac (`/opt/homebrew/bin/z3`) ; pas de second solveur, pas de dépendance nouvelle ; la CI installe z3 par `apt` comme pour les preuves existantes.

### 1.3 Ce qui vient de la recherche

| Recommandation (`recherche-synthese.md`) | Réalisation [D] |
|---|---|
| évaluateurs concrets seuls pendant la recherche, z3 pour vérifier (§3.1) | `eval.rs` calcule chaque terme sur tous les points ; z3 ne voit que les formes réalisées, les bases, le témoin et l'inférence |
| OE flottante : NaN égaux, +0 ≠ −0 (§2.17, 1) | clé de classe = valeurs, tous les NaN confondus, plus les bits de poison ; vérification en égalité flottante |
| points = entrées × profils d'hôte (§2.17, 2) | un point = une entrée × un environnement cible |
| vérification étagée (§2.17, 4) | trois étages : opérations non interprétées, valeurs spéciales, question entière |
| division en cas pour les gardes en `select` (§2.6) | `select(p, t, e)` et `select(p, t, select(q, u, e))` |
| préconditions à la Hydra dans un vocabulaire de faits (§3.1, §3.3) | `precond.rs` : faits par opérande, filtre par points, preuve, affaiblissement par dichotomie |
| satisfiabilité seule d'abord, vacuité refusée (§3.3) | témoin z3 avant toute recherche ; précondition vide ou indécise : pas de règle |
| inconnu stocké, jamais promu (§3.3) | statut `unknown`, raison gardée |
| registre JSONL en ajout seul, apte à nourrir un générateur (§3.4) | `rules.jsonl`, schéma `viper.rule/1` |
| vecteurs de Pareto, jamais un scalaire (§3.5) | vecteur de coût, ensembles de Pareto, verdict statique contre la base |
| jusqu'à K représentants par classe, K = 4 (§3.5) | jusqu'à 4 productions par classe |
| bancs Brahma et redécouverte (§3.6), expériences X0 à X4 (§4) | sections 6 et 9 |

### 1.4 Ce qui diffère

- **Taille, pas coût** [D]. L'énumération procède par taille (nombre d'opérations) et par type, pas par niveaux de coût ; le coût n'intervient qu'ensuite, pour choisir les alternatives d'une classe et réduire les formes à leur front de Pareto.
- **Alternatives** [D]. Les productions gardées dans une classe sont choisies par un coût grossier (comptes vectoriel, scalaire, DXIL), pas par le vecteur entier.
- **Division en cas bornée** [D]. Un ou deux niveaux de `select` sur des listes bornées (64 termes, 32 moitiés), pas d'arbre de décision ID3.
- **Redémarrage** [D]. Un contre-exemple relance l'énumération (64 fois au plus) ; pas de raffinement sélectif à la LENS [NF].
- **Un processus z3 par question** [D] ; pas de processus persistant [NF].
- **96 entrées** de départ au lieu des 32 à 64 points proposés.
- **Constantes** prises dans une liste par problème (la grammaire) ; pas de CEGIS de constantes pour les masques entiers [NF] ; pas de filtre sur petits formats flottants [NF].
- **Spécification dans le langage du moteur** [D], avec des opérations console (`legacy_mul`, `console.fmin`...) recoupées avec `vir` (section 6.4), et non lue d'un `Expr` de `vir`.
- **Vocabulaire de faits propre au moteur** [D] (fini, non nul, normal, puissance de deux, bornes...), restreint aux opérandes que le traducteur connaît exactement (`fact_vars`) ; ni les `Fact` de `rules.rs` ni les bornes de `proofs.rs`, et aucun transfert de fait prouvé [NF].
- **X0 contre `smt_fp.rs` seulement** : le recoupement avec `difftest/dxil.rs` n'est pas fait (fonctions privées) [NF].
- **X4 synthétique** : récolte sur un fichier synthétique, pas sur le dump [NF].
- **Registre réduit** [D] : ni `sites`, ni coûts F2/F4, ni `order`, ni l'échelle de statuts `measured-F2` → `opt-in` → `default` ; pas de génération Rust (X5) [NF].

## 2. Le langage et les coûts

### 2.1 Types et expressions [D]

Types `i1`, `i16`, `i32`, `i64`, `f32` ; un flottant est ses 32 bits, et toute valeur est un bit-vecteur côté SMT. Les expressions sont des S-expressions à constantes typées (`31:i32`, `0x00ffffff:i32`, `-0.0:f32`, `0x7fc00000:f32`) ; une conversion nomme son type (`zext:i32`) ; le texte imprimé est la forme normale. La **taille** d'une expression est le nombre d'opérations de son arbre ; la **taille DAG** compte les sous-arbres distincts.

### 2.2 Primitives [D]

| Famille | Opérations |
|---|---|
| LLVM 3.7 (DXIL), entiers | `add sub mul and or xor not shl lshr ashr`, `icmp.{eq,ne,ult,ule,ugt,uge,slt,sle,sgt,sge}`, `select`, `zext sext trunc` |
| `dx.op` | `umin umax smin smax`, `ubfe ibfe bfi`, `countbits firstbitlo firstbithi firstbitshi`, `umad`, `fabs fmin fmax fmad` |
| flottants | `fadd fsub fmul`, `fneg`, `fcmp.*` (14 prédicats), `bitcast` |
| spécification seulement | `fma` (f32 fusionnée) : le `Fma` de DXIL n'existe qu'en double précision ([M] dans la recherche) |
| console (`vir/spec.rs`) | `legacy_mul`, `console.fmin`, `console.fmax` (−0 sous +0), `console.shl`, `console.lshr`, `console.ashr` (décalage `& 31`), `console.bfe_u32`, `console.bfe_i32` (`BfeU`, `BfeI` de `vir`), `console.mul_u32_u24`, `console.mul_i32_i24` (ISA RDNA 2 ; sans entrée dans la table de `vir`, donc non recoupés) |

Opcodes `dx.op` : FAbs 6, Countbits 31, FirstbitLo 32, FirstbitHi 33, FirstbitSHi 34, FMax 35, FMin 36, IMax 37, IMin 38, UMax 39, UMin 40, FMad 46, UMad 49, Ibfe 51, Ubfe 52, Bfi 53.

Ordre des opérandes : le moteur écrit `ubfe`, `ibfe` et `bfi` (valeur, décalage, largeur[, base]) ; DXIL les prend dans l'ordre (largeur, décalage, valeur[, base]).

### 2.3 Sémantique [D]

- **Poison.** Un décalage d'au moins la largeur est poison, et tout ce qui en est calculé, sauf le bras non pris d'un `select`. Ce qui est vérifié : `pre ∧ spec définie ⇒ cible définie ∧ cible = spec`.
- **Égalité.** Une sortie flottante se compare comme flottant (tous les NaN égaux, +0 ≠ −0), une sortie entière bit pour bit, comme `preuves-smt.md` §2.3.
- **`fneg`** est le `fsub -0.0, x` de LLVM 3.7 : une opération arithmétique, vidée comme l'arithmétique.
- **Charge des NaN.** L'évaluateur rend le premier NaN opérande rendu silencieux, sinon `0x7FC00000` (la règle de `vir`, un choix admissible de l'hôte) ; la vérification la laisse libre.
- **`Env`** (évaluateur) : `flush` (dénormaux de l'arithmétique, en entrée et en sortie), `test_flush` (comparaisons, minimum, maximum), `fused` (FMad), `zero_first` (`fmin`/`fmax` de +0 et −0), `zero_test_before_flush` (produit legacy de la console). Environnements nommés : `CONSOLE_KEPT` (`vir/spec.rs`), `CONSOLE_TITLE` (MODE du titre, C3), `HOST_KEPT`, `HOST_FLUSHED`.
- **`Model`** (encodage) : un `Env` dont les choix peuvent être libres. Dénormaux `Fixed{arith, tests}`, `Uniform` (une lecture pour toutes les opérations, deux choix), `Any` (par opération, le `any` de DXIL), `TestsFree{arith}` ; FMad fusionné oui, non ou libre ; zéros de `fmin`/`fmax` dans un ordre, l'autre ou libre ; charge des NaN par règle ou libre ; test de zéro avant la mise à zéro. Ce sont les libertés de `vir/smt_fp.rs`.

Chaque problème distingue ses **environnements cibles**, sous lesquels les points sont calculés et la vérification doit réussir, et des **modèles supplémentaires**, posés ensuite pour mesurer la robustesse. Les noms imprimés par le moteur :

| Nom imprimé | Hôte |
|---|---|
| `denormals kept`, `denormals flushed` | dénormaux gardés, ou vidés, par toutes les opérations |
| `denormals kept, tests flushed`, `denormals flushed, tests kept` | hôte adverse fixé : comparaisons, minimum et maximum d'un côté, arithmétique de l'autre |
| `denormals one way for all` | une seule lecture pour toutes les opérations, entrée et sortie libres (l'hôte que suppose `proofs.rs`) |
| `denormals per operation` | chaque opération choisit pour ses entrées et sa sortie (`any`) |
| `denormals kept, tests free` (ou `flushed`) | arithmétique fixée, chaque comparaison, minimum et maximum libre (`Tests`) |
| `min/max zeros second`, `min/max zeros free` | zéros signés de `fmin`/`fmax` dans l'autre ordre, ou libres |
| `fmad fused` | FMad fusionné (sinon non fusionné) |
| `NaN payload free` | charge utile d'un NaN produit libre (toujours posé) |

### 2.4 Hypothèse H1

`ubfe`, `ibfe` et `bfi` ont ici la sémantique de la spécification fonctionnelle de D3D11 : largeur et décalage sur 5 bits, une largeur nulle donne 0, un champ qui dépasse le bit 31 est un simple décalage. **H1** : les opérations DXIL `Ubfe`, `Ibfe` et `Bfi` et le pilote du propriétaire la suivent [H]. Rien n'est vérifié sur WARP ni sur la carte. En dépendent les formes trouvées pour `v_bfe_u32` et `v_bfe_i32` à opérandes variables, `v_bfe_u32 x, 8, 4`, `v_bfm_b32`, le masque de `v_mbcnt`, `v_mul_i32_i24` et la séquence `v_bfe_u32` + `v_lshlrev` + `v_add`.

### 2.5 Le vecteur de coût et ses règles d'estimation

Vecteur [D] : `dxil` (opérations DXIL), `valu`, `salu`, `slow` (instructions lentes), `depth` (chemin critique), `live` (temporaires vivants, nombre de Sethi-Ullman), `special` (opérations `dx.op`, imprimé `dx.op`), `fused` (instructions supposées repliées). Deux sous-arbres égaux comptent une fois : on suppose que le pilote les partage [H]. Axes du Pareto : `valu`, `salu`, `slow`, `depth`, `live`, `dxil`. La colonne « isa » du rapport vaut `valu + salu` (lu sur ses lignes : `or` a 4 VALU et 1 SALU, « isa 5 »).

Chaque règle d'estimation est une hypothèse sur le pilote [H], comptée dans `fused` quand elle replie une instruction :

| Règle | Ce qu'elle suppose |
|---|---|
| `fabs`, `fneg` sous une opération flottante | modificateurs de source, gratuits |
| `v_lshl_add_u32`, `v_add_lshl_u32`, `v_lshl_or_b32`, `v_and_or_b32`, `v_add3_u32`, `v_or3_b32`, `v_xor3_b32`, `v_xad_u32` | deux opérations DXIL deviennent une instruction à trois opérandes |
| `(x>>c)&mask` et `(x<<c1)>>c2` | un `v_bfe` |
| `b^((a^b)&m)` | un `v_bfi_b32` |
| produit de deux opérandes de 24 bits | un `v_mul_u32_u24` plein débit ; les masques et paires de décalages qui l'alimentent disparaissent |
| autre produit de 32 bits | `v_mul_lo_u32`, quart de débit (`slow`) |
| `umad` sur opérandes de 24 bits | `v_mad_u32_u24` ; sinon 2 instructions, dont une lente |
| `fmad` | 2 : le pilote du propriétaire ne fusionne pas `FMad` (mesuré dans des travaux antérieurs, `preuves-smt.md` §7) |
| logique sur `i1` | unité scalaire (`salu`) |
| `i64` | addition et logique 2, produit 4 et lent |

### 2.6 Le verdict statique

Chaque problème compare sa meilleure forme prouvée à la meilleure **base prouvée** (forme de `lower.rs`, section 7) : `cheaper`, `equal` ou `none` ; `found` quand aucune base n'est prouvée (bancs, tests entiers du zéro). Lu sur les verdicts du rapport [I] : `cheaper` quand l'ISA estimée est plus basse, ou égale avec un vecteur qui domine (`v_mul_u32_u24` : 1 VALU des deux côtés, 3 DXIL contre 5) ; `equal` quand l'ISA estimée est la même sans domination (`v_mul_i32_i24` : 3 DXIL contre 5, mais 3 temporaires vivants contre 2) ; `none` quand rien n'est meilleur. Aucun verdict n'est une accélération. `int/scale-add` montre pourquoi le compte DXIL ne classe pas : `(umad a 4:i32 c)` fait 1 opération DXIL contre 2, mais 2 VALU dont une lente contre 1 [E], verdict `none`.

## 3. L'algorithme

### 3.1 Points [D]

- Générateur SplitMix64, graine `0x5EED` ; 96 entrées par défaut.
- Graines : tous les tuples des premières valeurs spéciales, autant qu'il en tient dans la moitié du compte, puis des tuples tirés (un tiers de valeurs spéciales, un tiers de petits entiers, un tiers de bits quelconques).
- Valeurs spéciales flottantes : celles de `verify.rs` (les 20 `VALUES` de `vir`), dans l'ordre 0, −0, 1, −1, +inf, NaN, −inf, plus petit dénormal..., pour que la plus petite grille (6 × 6 = 36 paires pour deux opérandes sur 96 entrées) contienne un zéro face à un NaN. Avant ce choix, une fausse garde du genre `(fcmp.oeq (select (fcmp.oeq a 0) a b) 0)` restait confondue avec les bonnes sur les points : z3 la réfutait, mais elle avait pris la place de la classe. L'OE ne vaut que ce que valent ses points.
- Un point est une entrée sous un environnement cible. Sous une précondition, les graines sont filtrées par elle, complétées par 8 témoins de z3 au plus et par des tirages qui la vérifient.
- Un contre-exemple devient une entrée s'il est nouveau et vérifie la précondition.

### 3.2 Banque, classes, alternatives [D]

- La banque range des classes par (taille, type). Un terme est une opération sur des classes enfants ; ses valeurs se calculent à partir des valeurs stockées des enfants, sur tous les points, sans parcours d'arbre.
- Clé d'une classe : ses valeurs, tous les NaN confondus, plus ses bits de poison.
- Jusqu'à 4 productions par classe, choisies par le coût grossier (vectoriel, scalaire, DXIL), aux enfants plus anciens que la classe (pas de cycle). Avec un coût (ISA, DXIL) seulement, la garde `or` (deux comparaisons et un `or` scalaire) était jugée égale à `(fcmp.oeq (select (fcmp.oeq a 0) a b) 0)` (trois opérations vectorielles) et jetée ; avec le compte scalaire à part, les deux restent et `or` est retrouvée.
- La réalisation d'une racine développe les alternatives et garde l'ensemble de Pareto.
- Le dernier niveau de taille n'est pas stocké, seulement comparé à la cible ; les feuilles sont essayées comme racines de taille 0.
- Plafond de la banque : 2 000 000 classes.

### 3.3 Les cinq élagages [D]

| Commutateur | Ce qu'il retire |
|---|---|
| `equivalence` | l'OE : tout terme dont les valeurs sur tous les points sont celles d'une classe existante |
| `commutative` | l'un des deux ordres d'opérandes d'une opération commutative |
| `constant_ops` | toute opération sur des constantes seules |
| `canonical_preds` | l'un des deux prédicats de chaque paire échangée (`ugt` → `ult`...) |
| `type_direction` | tout terme dont le type ne peut plus atteindre celui du but dans les opérations restantes |

Chacun se coupe pour l'ablation ; un test vérifie que chacun, coupé seul, garde la réponse et qu'aucun n'énumère moins de candidats que tous ensemble. Leurs effets mesurés sont en section 5.

### 3.4 Division en cas [D]

À la manière d'EUSolver, tant que rien n'est prouvé à la taille courante : des termes du type du but (64 au plus, les plus petits d'abord, à couvertures distinctes) et des prédicats (toutes les classes `i1` stockées) forment `select(p, t, e)`, où `t` est juste là où `p` tient et `e` ailleurs ; puis, à partir des 32 plus petites moitiés `(p, t)`, `select(p, t, select(q, u, e))`. C'est ce qui atteint `minabs` (taille 6) quand la recherche n'est complète qu'à 5, le masque de `v_mbcnt` quand la banque est pleine, P21, et les gardes de 5 à 7 opérations des sections 7.3 et 7.4.

### 3.5 La boucle CEGIS et la vérification [D]

1. **Témoin.** z3 cherche une entrée qui satisfait la précondition. Vide (vacuité) ou indécise : aucune règle.
2. **Graines** (3.1).
3. **Par taille** : énumérer ; diviser en cas si rien n'est prouvé ; réaliser les racines ; garder l'ensemble de Pareto ; vérifier au plus 32 formes par taille (les dominées sont comptées, pas vérifiées). Avant vérification, une forme normale : constante après l'autre opérande d'une opération commutative, `-0.0` comparé comme `0.0`, et un `select` sur une comparaison niée (`une ueq uge ugt ule ult uno` ; `ne uge ugt sge sgt`) réécrit en `select` sur la comparaison positive, bras échangés.
4. **Vérification** sous chaque environnement cible, charge des NaN libre, en trois étages : opérations arithmétiques non interprétées (preuve seulement) ; variables parmi les valeurs spéciales (les 20 `VALUES` flottantes de `vir`, environ 23 bords entiers), pour un contre-exemple à bas prix ; question entière. 10 s par question.
5. **Réfuté** : le contre-exemple devient une entrée et l'énumération repart (64 fois au plus). **Inconnu** : noté avec sa raison, jamais un succès.
6. **Arrêt** : une preuve plus `slack` tailles (0 par défaut), le budget, ou le plafond de la banque.
7. **Ensuite** : chaque forme prouvée, hypothèses comprises, est vérifiée sous les modèles supplémentaires ; les bases sont repliées (`fold`, notre repliement des constantes, qui imite la passe 2 « constantes et identités » du traducteur sans être la sienne), coûtées et vérifiées de même ; les hypothèses et les quasi-solutions moins chères que la meilleure forme sont prouvées telles quelles ou passent à l'inférence de préconditions ; enfin le verdict (2.6).

### 3.6 Préconditions : inférence et affaiblissement [D]

- **Vocabulaire**, par opérande. Flottant : fini, non nul, jamais minuscule (normal, infini ou NaN), propre (signe clair ou NaN), normal, puissance de deux, |x| ≥ 2^k, |x| < 2^k, avec k sur une grille de 17 valeurs entre −126 et 127. Entier : non nul, x < 2^k.
- **Restriction** aux opérandes de `fact_vars` (par exemple la constante d'un produit legacy par une constante, seul opérande que le traducteur connaît exactement), moins les faits que la précondition du problème énonce déjà.
- **Candidates** : faits seuls et paires de faits, gardés s'ils tiennent sur au moins un point où la cible est juste et sur aucun point où elle est fausse ; essayés par nombre décroissant de points justes acceptés.
- **Preuve** : z3 prouve sous chaque environnement cible, ou rend un contre-exemple qui rejoint les points justes ou faux. 3 s par question ; abandon après 3 réponses inconnues.
- **Résultat** : jusqu'à trois préconditions prouvées, une par ensemble d'opérandes contraints ; chaque borne est ensuite affaiblie par dichotomie (prouvée implique monotone). Une règle conditionnelle est un enregistrement `rule`, statut `proved`, avec `pre` et `domain` ; un échec, un enregistrement `negative` (« fausse en général, aucune précondition du vocabulaire prouvée »).
- Dans le journal, une règle conditionnelle ne porte que ses verdicts sous les environnements cibles : sa robustesse aux libertés de l'hôte n'est pas posée [NF].

### 3.7 Hypothèses et quasi-solutions [D]

Un problème peut porter des **hypothèses** : des formes écrites à la main, vérifiées comme les formes trouvées, modèles supplémentaires compris. Les **quasi-solutions** sont les classes du type du but justes sur au moins les trois quarts des points. Les unes et les autres ne sont poursuivies que si elles sont moins chères que la meilleure forme prouvée. La section 7 dit pour chaque résultat s'il vient de la recherche, d'une hypothèse ou de l'inférence.

### 3.8 Pareto [D]

Les ensembles de Pareto gardent les formes de vecteurs égaux (seul le pilote les départage). Aucune somme pondérée n'est faite ; le verdict contre la base n'est qu'un classement statique (2.6).

## 4. Le registre et la commande

### 4.1 Le schéma `viper.rule/1` [D]

Un enregistrement JSON par ligne :

| Champ | Contenu |
|---|---|
| `schema` | `viper.rule/1` |
| `id` | identifiant (4.2) |
| `kind` | `rule`, `baseline` ou `negative` |
| `family`, `problem`, `name` | famille (`legacy-mul`, `fma`, `int`...), problème, nom lisible |
| `status` | `proved`, `refuted`, `unknown`, `vacuous` ou `negative` |
| `vars`, `result` | opérandes nommés et typés, type du résultat |
| `source`, `target` | spécification et forme, dans le texte normal du moteur (relisible) |
| `pre`, `domain` | précondition (ou rien) ; domaine en clair (« every input », ou les entrées où `pre` tient) |
| `assumptions` | hypothèses console (`console`, par exemple `["C1"]`), environnement de la spécification (`spec_env`), environnements cibles (`target_envs`) |
| `solver` | version de z3 |
| `verification` | liste `{model, verdict, ms, counterexample, reason}`, un élément par modèle |
| `counterexamples` | contre-exemples rencontrés pendant la recherche, `{candidate, values}` |
| `cost` | `{dxil, valu, salu, slow, depth, live, special, fused}` |
| `note` | explication en clair |
| `provenance` | `{engine, semantics, date, settings, grammar, max_size, complete_size, timed_out}` |

### 4.2 Identifiant, ajout seul, genres et statuts [D]

- `id` = `r-` suivi de 16 chiffres hexadécimaux de BLAKE3 sur (types, source normale, cible normale, précondition normale), variables renommées `v0`, `v1`... : deux règles qui ne diffèrent que par les noms ont le même identifiant (testé). Cette empreinte est ensuite reprise avec le MODE de la console et les environnements cibles du problème : la même paire source et cible sous le MODE gardé et sous celui du titre fait deux règles, puisque ce qu'elle affirme n'est pas le même (la première campagne a montré la collision avant la correction).
- **Ajout seul** : un enregistrement n'est ajouté que s'il est nouveau ou changé (genre, statut, verdicts, note, sémantique) ; la dernière ligne d'un identifiant l'emporte.
- **Registre de la campagne** [Mac], dernière ligne de chaque identifiant :

| Genre | Statut | Enregistrements |
|---|---|---|
| `baseline` | `proved` | 22 |
| `baseline` | `refuted` | 19 |
| `baseline` | `unknown` | 2 |
| `negative` | `negative` | 50 |
| `rule` | `proved` | 124 |

Un `negative` dit soit « rien d'une ISA estimée plus basse que la base », soit « telle forme est fausse en général et aucune précondition du vocabulaire n'est prouvée ».

### 4.3 Le cache [D]

`cache.json` : clé = identifiant de la règle, modèle de la console, modèle de l'hôte, version de la sémantique. La version de la sémantique est l'empreinte BLAKE3 de `op.rs`, `eval.rs`, `encode.rs`, `verify.rs` et `smt.rs` (`4a81ee049560` pour la campagne) : tout changement de ces fichiers invalide le cache.

**Un défaut du moteur, trouvé en relisant la première campagne.** La clé ne contenait pas le MODE de la console : deux problèmes de même spécification écrite et de MODE différent (le titre, et le titre avec le test de zéro avant la mise à zéro) partageaient leurs verdicts. Corrigé ; test de régression `a_verdict_is_not_reused_under_another_console_mode` (la garde `or` prouvée contre le MODE du titre et réfutée contre le même MODE avec le test avant) ; toutes les campagnes relancées dans un dossier neuf. Les chiffres de ce document viennent de cette seconde exécution.

### 4.4 La commande `viper-lab synth` [D]

- `run` : `--set` (ensemble de problèmes), `--problem` (répétable, restreint l'ensemble), `--out` (dossier), `--per-problem` (budget par problème, en secondes), `--budget` (budget de la campagne, en secondes), `--ablation`.
- `list`, `report --out <dossier>` (écrit `report.md` et `report.json`), `harvest <fichier> --depth <n>`.
- Réglages par défaut : 96 entrées, graine `0x5EED`, 10 s par question à z3 (3 s pendant l'inférence), plafond de 2 000 000 classes, 4 formes par classe, 32 formes vérifiées par taille au plus, 64 redémarrages au plus, `slack` 0.
- Ensembles : `bench` (Brahma P1–P18 et P21–P25 ; P19, à plusieurs sorties, et P20, une division, ne s'expriment pas), `bench-dxil` (P9, P13, P16, P18, P22, P23 avec `umin`, `umax`, `smin`, `smax`, `countbits`, `firstbit`), `viper` (produit legacy aux trois MODE, avec et sans tests entiers ; par une constante ; produit-somme legacy ; `fma` ; idiomes entiers ; séquences).
- **Reprise** : `journal.jsonl` porte une entrée par problème, avec son étiquette et une clé de réglages (BLAKE3 des réglages, de l'étiquette et de la sémantique) ; une exécution saute les entrées déjà journalisées ; un problème coupé par le budget de la campagne n'est pas journalisé et reste pour la suivante. `rules.jsonl` et `cache.json` sont réécrits après chaque problème.
- **Sorties** dans `--out` : `journal.jsonl`, `rules.jsonl`, `cache.json`, `report.md`, `report.json`.
- **Ablation** : les benchmarks de Brahma de taille connue au plus 4 sur un ou deux opérandes (17 problèmes), chaque commutateur coupé seul, 20 s par problème au plus. **Portée** : P13, P14 et `legacy-mul/kept` avec une borne de taille de 8.
- Tests : `cargo test -p viper-synth`, 32 tests unitaires et 7 dans `tests/vir.rs`, tous passent (environ 30 s en debug sur le Mac, z3 5.5.0) ; clippy sans avertissement sur `viper-synth` et le nouveau code de `viper-lab` ; `cargo check -p viper-lab -p viper-synth --tests --target x86_64-pc-windows-msvc` (avec les bouchons msvc) propre.

### 4.5 Reproduire la campagne

Construction en release, z3 5.5.0 (`/opt/homebrew/bin/z3` sur le Mac), `OUT` un dossier neuf :

```sh
cargo build --release -p viper-lab
viper-lab synth run --set viper --out OUT --per-problem 120 --budget 5400
viper-lab synth run --set legacy-mul-constant --problem legacy-mul/kept/constant-finite-nonzero \
    --problem legacy-mul/title/constant-finite-nonzero --out OUT --per-problem 120 --budget 600
viper-lab synth run --set bench --ablation --out OUT --per-problem 60 --budget 3000
viper-lab synth run --set bench-dxil --out OUT --per-problem 60 --budget 600
viper-lab synth report --out OUT
viper-lab synth harvest crates/viper-synth/data/synthetic.txt --depth 2
```

Le rapport et le registre de cette exécution sont copiés dans [synth/report.md](synth/report.md) et [synth/rules.jsonl](synth/rules.jsonl).

## 5. Mesures du moteur [Mac]

**Conditions.** Le Mac (8 cœurs) servait à d'autres travaux pendant toutes les mesures : charge de 12 à 14 pendant les essais ; pour l'exécution documentée, charges moyennes (1, 5, 15 min) de 9,61 / 17,23 / 16,66 au départ, 8,01 / 10,32 / 13,22 après l'ensemble `viper`, 6,77 / 7,95 / 10,97 à la fin. Les débits sont des bornes basses et les temps varient de plusieurs dizaines de pour cent d'une exécution à l'autre ; les comptes de candidats et de classes sont exacts et se reproduisent.

**Lire les colonnes.** Dans le rapport, candidats par seconde = candidats ÷ (temps total − temps de z3), de même pour les classes ; ms par appel = temps de z3 ÷ appels (vérifié sur les lignes du rapport). Le temps hors z3 comprend tout le reste du moteur (division en cas, réalisation, bases), pas seulement l'énumération : `legacy-mul/title` et `legacy-mul/title-test-before-flush` énumèrent les mêmes 9 599 245 candidats et 189 526 classes, avec des temps de niveau voisins (taille 5 : 11 161 ms et 11 603 ms), mais leur temps hors z3 est de 12,3 s contre 40,7 s ; l'écart n'est pas ventilé par le journal (non mesuré).

Extrait du tableau du rapport (les 72 problèmes y sont ; « redém. » vient du journal) :

| Problème | Candidats | Classes | Cand./s | Appels z3 | ms/appel | Contre-ex. | Redém. | Taille complète | Temps (ms) |
|---|---|---|---|---|---|---|---|---|---|
| `hd-p11` | 203 373 | 4 101 | 1 027 136 | 47 | 13 | 2 | 2 | 3 | 793 |
| `hd-p14` | 15 589 488 | 153 656 | 1 164 872 | 19 | 89 | 0 | 0 | 4 | 15 074 |
| `hd-p17` | 1 776 771 | 20 092 | 2 350 226 | 1 | 42 | 0 | 0 | 4 | 798 |
| `hd-p21` | 76 277 020 | 1 272 514 | 1 266 660 | 1 | 24 | 0 | 0 | 3 (budget) | 60 243 |
| `hd-p22` | 43 309 243 | 408 835 | 2 226 238 | 0 | – | 0 | 0 | 5 | 19 454 |
| `int/mul-u32-u24` | 1 193 850 | 6 332 | 780 804 | 2 | 24 | 0 | 0 | 3 | 1 576 |
| `int/lane-mask-below` | 30 285 821 | 2 000 006 | 1 039 321 | 5 | 29 | 0 | 0 | 2 (banque) | 29 286 |
| `legacy-mul/kept` | 9 044 919 | 182 058 | 487 019 | 53 | 614 | 0 | 0 | 5 | 51 088 |
| `legacy-mul/title` | 9 599 245 | 189 526 | 780 553 | 49 | 448 | 0 | 0 | 5 | 34 227 |
| `legacy-mul/title-test-before-flush` | 9 599 245 | 189 526 | 235 923 | 20 | 559 | 0 | 0 | 5 | 51 868 |
| `legacy-mul/kept/integer-tests` | 100 251 | 5 286 | 126 900 | 98 | 163 | 0 | 0 | 4 | 16 791 |
| `legacy-mac/kept` | 40 568 | 3 770 | 156 633 | 26 | 9 308 | 8 | 8 | 2 (budget) | 242 276 |
| `fma/kept/minus-zero` | 1 567 | 39 | 120 538 | 14 | 3 996 | 0 | 0 | 2 | 55 962 |
| `fma/kept/negate` | 793 | 30 | 132 167 | 5 | 7 871 | 0 | 0 | 2 | 39 362 |

Ce qu'on en lit :

- **Énumération entière** : 1,16 à 2,35 millions de candidats par seconde sur les problèmes de Hacker's Delight de plus d'un million de candidats ; 0,78 à 1,22 million sur les idiomes entiers du même ordre (`mul-u32-u24`, `mul-hi-u32`, `lane-mask-below`). La recherche estimait 10^6 à 10^7 termes neufs par seconde et par cœur (§3.2, [I]) : ces débits sont dans le bas de la fourchette, sur un Mac chargé, sans que le nombre de cœurs occupés par le moteur soit relevé.
- **Énumération flottante** : par niveau, `legacy-mul/kept` énumère 8 353 856 candidats de taille 5 en 17 389 ms (environ 0,48 million par seconde), `legacy-mul/title` 8 868 569 en 11 161 ms (environ 0,79 million) ; chaque terme y est calculé sur 96 entrées sous deux environnements cibles.
- **z3** : 10 à 345 ms par question en moyenne sur Hacker's Delight, 12 à 285 ms sur les idiomes entiers, 67 à 796 ms sur les problèmes `legacy-mul`, 1 224 à 7 871 ms sur `fma`, 9 308 ms sur `legacy-mac/kept` ; les moyennes flottantes sont tirées par les questions qui atteignent le délai de 10 s. La recherche comptait 10 à 500 ms typiques, jusqu'au délai pour des produits flottants : les entiers sont dans la fourchette, `fma` et le produit-somme sont dominés par les délais.
- **CEGIS** : 18 contre-exemples sur les 72 problèmes (6 sur `fma`, 4 sur Hacker's Delight, 8 sur `legacy-mac/kept`), autant de redémarrages ; aucun sur les idiomes entiers, les séquences, les bancs DXIL et les dix problèmes `legacy-mul`.
- **Plafond** : `int/lane-mask-below` remplit la banque (2 000 006 classes) au niveau 3 ; la recherche n'est complète qu'à la taille 2 et la forme vient de la division en cas.

**Portée** (borne de taille 8, 60 s) :

| Problème | Taille complète | Candidats | Classes | Temps (ms) | Arrêt |
|---|---|---|---|---|---|
| `hd-p13` | 4 | 5 946 101 | 2 003 433 | 4 619 | plafond de la banque |
| `hd-p14` | 3 | 4 503 702 | 2 000 946 | 10 012 | plafond de la banque |
| `legacy-mul/kept` | 4 | 7 789 431 | 2 000 033 | 16 505 | plafond de la banque |

Le plafond, pas le temps, arrête la recherche. Avec une borne de 8, la direction par les types ne retire plus rien et toutes les classes de taille 4 sont stockées ; avec la borne à la taille de la solution, les mêmes problèmes finissent la taille 4 (`hd-p14`) et 5 (`legacy-mul/kept`), parce que le dernier niveau n'est pas stocké. Une classe garde ses valeurs sur chaque point (96 entrées fois les environnements cibles) : c'est la mémoire de la banque qui borne la profondeur ici.

**Ablation** (Brahma P1–P17, taille connue au plus 4 sur un ou deux opérandes, 20 s par problème au plus) :

| Coupé | Problèmes | Trouvés | Candidats | Facteur | Temps (ms) | Taille complète moyenne |
|---|---|---|---|---|---|---|
| rien | 17 | 17 | 33 911 302 | 1 | 34 660 | 2,76 |
| `equivalence` | 17 | 17 | 82 195 508 | 2,42 | 62 841 | 2,65 |
| `commutative` | 17 | 17 | 42 381 247 | 1,25 | 29 667 | 2,76 |
| `constant_ops` | 17 | 17 | 36 222 289 | 1,07 | 37 532 | 2,71 |
| `canonical_preds` | 17 | 17 | 33 911 302 | 1,00 | 21 953 | 2,76 |
| `type_direction` | 17 | 17 | 51 411 149 | 1,52 | 34 561 | 2,76 |

Ce que chaque élagage achète (comptes du journal) :

- **OE** : le facteur 2,42 sur les candidats sous-estime l'effet, parce que les problèmes coupés s'arrêtent plus tôt. Les classes explosent : P1 passe de 1 039 à 6 305 classes, P9 et P13 de 20 092 à 499 713, P14 et P15 de 153 656 (taille 4 finie) à 1 806 393 sans finir la taille 4 ; P14 et P15 ne finissent plus la taille 4 en 20 s, d'où la taille complète moyenne de 2,65.
- **Direction par les types** : 1,52 fois plus de candidats, classes inchangées (153 656 pour P14) : elle n'épargne que du calcul.
- **Commutativité** : 1,25 fois plus de candidats, classes inchangées : l'OE fusionnerait les jumeaux, l'élagage évite de les calculer.
- **Opérations sur constantes** : 1,07 fois plus de candidats et des classes en plus (constantes calculées : P1 1 153 au lieu de 1 039, P14 161 866 au lieu de 153 656) ; P14 ne finit plus la taille 4 en 20 s.
- **Prédicats canoniques** : aucun effet ici, la grammaire de Brahma ne liste que des prédicats canoniques ; leur effet sur les grammaires flottantes (14 prédicats `fcmp`) n'est pas mesuré.
- Les 17 problèmes sont trouvés dans toutes les configurations.

La colonne des temps ne compare pas des choses égales : la ligne « rien » est l'exécution principale des mêmes 17 problèmes, et ses 34 660 ms comprennent 7 252 ms de z3 (184 questions), alors que les exécutions d'ablation ne posent que 0 à 99 questions, leurs verdicts venant du cache [I]. Hors z3, 27 408 ms contre 21 953 ms pour exactement les mêmes 33 911 302 candidats (prédicats canoniques coupés) : c'est le bruit du Mac partagé.

## 6. Bancs

### 6.1 Brahma P1–P25 (Hacker's Delight) [P][Mac]

Grammaire entière sans `dx.op` ; P19 et P20 ne s'expriment pas (section 4.4). Taille = opérations de l'arbre ; « connue » = taille donnée par Brahma.

| | Fonction | Connue | Trouvée (arbre / DAG) | Forme |
|---|---|---|---|---|
| P1 | éteindre le 1 le plus à droite | 2 | 2 / 2 | `(and x (add x 0xffffffff:i32))` |
| P2 | x est-il de la forme 2^n − 1 | 2 | 2 / 2 | `(and x (add x 1:i32))` |
| P3 | isoler le 1 le plus à droite | 2 | 2 / 2 | `(and x (sub 0:i32 x))` |
| P4 | masque du 1 le plus à droite et des 0 qui suivent | 2 | 2 / 2 | `(xor x (add x 0xffffffff:i32))` |
| P5 | propager à droite le 1 le plus à droite | 2 | 2 / 2 | `(or x (add x 0xffffffff:i32))` |
| P6 | allumer le 0 le plus à droite | 2 | 2 / 2 | `(or x (add x 1:i32))` |
| P7 | isoler le 0 le plus à droite | 3 | 3 / 3 | `(and (add x 1:i32) (sub 0xffffffff:i32 x))` |
| P8 | masque des 0 de queue | 3 | 3 / 3 | `(and (add x 0xffffffff:i32) (sub 0xffffffff:i32 x))` |
| P9 | valeur absolue | 3 | 3 / 3 | `(select (icmp.slt x 0:i32) (sub 0:i32 x) x)` |
| P10 | nlz(x) = nlz(y) | 3 | 3 / 3 | `(icmp.ule (xor x y) (and x y))` |
| P11 | nlz(x) < nlz(y) | 3 | 3 / 3 | `(icmp.ult y (sub x (and x y)))` |
| P12 | nlz(x) ≤ nlz(y) | 3 | 3 / 3 | `(icmp.ule y (or x (lshr y 1:i32)))` |
| P13 | signe | 4 | 3 / 3 | `(select (icmp.slt x 1:i32) (ashr x 31:i32) 1:i32)` |
| P14 | moyenne par défaut sans dépassement | 4 | 4 / 4 | `(add (and x y) (lshr (xor x y) 1:i32))` |
| P15 | moyenne par excès sans dépassement | 4 | 4 / 4 | `(sub (or x y) (lshr (xor x y) 1:i32))` |
| P16 | maximum non signé | 2 | 2 / 2 | `(select (icmp.ult x y) y x)` |
| P17 | éteindre la suite de 1 la plus à droite | 4 | 4 / 4 | `(and x (add x (xor x (add x 0xffffffff:i32))))` |
| P18 | x est-il une puissance de 2 | 5 | 4 / 3 | `(icmp.ult (add x 0xffffffff:i32) (xor x (add x 0xffffffff:i32)))` |
| P21 | cycle de trois valeurs | 4 | 4 / 4 | `(select (icmp.eq x a) b (select (icmp.eq x b) c a))` |
| P22 | parité | 8 | manqué, complet à 5 (19 454 ms) | – |
| P23 | nombre de bits à 1 | 16 | manqué, complet à 5 (18 640 ms) | – |
| P24 | puissance de 2 supérieure | 12 | manqué, complet à 5 (19 792 ms) | – |
| P25 | mot haut d'un produit 32 × 32 | 16 | manqué, complet à 4 (11 257 ms) | – |

- P13 tient en 3 opérations avec un `select`, que la bibliothèque de Brahma n'a pas (4). P18 tient en 3 opérations comme DAG (`x-1 <u x ^ (x-1)`) contre 5 chez Brahma.
- P10 à P12 diffèrent des formes du livre et sont prouvées ; d'autres formes de même taille sortent aussi, par exemple `(icmp.ult (or y (lshr x 1:i32)) x)` pour P11 et `(icmp.ule (sub y (and x y)) x)` pour P12.
- P21 vient de la division en cas : le budget de 60 s coupe la taille 4 de l'énumération.
- L'inférence de préconditions donne en passant des règles conditionnelles, par exemple `(lshr (add x y) 1:i32)` pour P14 si `x` et `y` sont sous 2^31, ou `(or (ashr x 31:i32) 1:i32)` pour P13 si `x` n'est pas nul [P].
- P22 à P25 (8 à 16 opérations) sont hors de portée d'une énumération simple, comme attendu.

### 6.2 Avec les opérations DXIL [P][Mac]

| | Fonction | Forme | Taille |
|---|---|---|---|
| P9 | valeur absolue | `(umin x (sub 0:i32 x))` (aussi `(smax x (sub 0:i32 x))`) | 2 |
| P13 | signe | `(smin (smax x 0xffffffff:i32) 1:i32)` | 2 |
| P16 | maximum non signé | `(umax x y)` | 1 |
| P18 | puissance de 2 | `(icmp.eq (countbits x) 1:i32)` | 2 |
| P22 | parité | `(and (countbits x) 1:i32)` | 2 |
| P23 | nombre de bits à 1 | `(countbits x)` | 1 |

### 6.3 Les règles de `vir` [P][R]

`tests/vir.rs` adapte les 22 règles de `vir/rules.rs` au langage du moteur et les fait décider par `verify.rs` : 10 prouvées, 12 réfutées, comme `vir` et `preuves-smt.md` §3. Le critère d'acceptation de la recherche (« reproduire les 12 réfutations ») est rempli.

### 6.4 Recoupements (X0) [D]

| Ce qui est comparé | Contre | Entrées | Résultat |
|---|---|---|---|
| chaque primitive, sur chaque type, sous 5 environnements pour les flottants : `eval.rs` | z3 sur `encode.rs` | tuples spéciaux et tirés, plus de 20 000 comparaisons | identiques |
| chaque primitive console (`FAbs`, `Low`, 20 opérations `Bin`, `Fma`, `BfeU`, `BfeI`, 14 conditions flottantes, 6 conditions entières × 2) | `vir/interp.rs` (`pure`) | jusqu'à 600 tuples chacune | bits identiques |
| les primitives console flottantes | `vir/smt_expr.rs` sous `Mode::TITLE` et `TITLE` avec test avant, par z3 | 150 tuples chacune | identiques |
| `fadd`, `fsub`, `fmul`, `fmad`, `fmin`, `fmax`, `fabs` et les 14 `fcmp` de l'hôte | `Host` de `vir/smt_fp.rs` sous profils fixés (gardé, vidé × FMad fusionné ou non), par z3 | plus de 8 000 valeurs | identiques (égalité flottante) |
| hôte du moteur | `difftest/dxil.rs` | – | **non fait** (fonctions privées) |

Les trois tests propres de `vir/smt.rs` tournent aussi dans ce binaire. Le profil `INTERPRETER` de `difftest/dxil.rs` est recoupé avec `smt_fp.rs` par `preuves-smt.md` §9 ; en déduire l'égalité avec l'évaluateur du moteur est une inférence [I], pas un recoupement. `console.mul_u32_u24` et `console.mul_i32_i24` n'ont pas d'entrée dans la table de `vir` et ne sont recoupés avec rien.

## 7. Découvertes et résultats négatifs sur les problèmes de VIper

Pour chaque problème : la spécification, la **base** (la forme de `lower.rs`, transcrite à la main dans le langage du moteur et repliée par `fold` ; aucune base n'est recoupée avec le DXIL réellement émis [NF], ce que `preuves-smt.md` §8 fait pour ses propres formes), la meilleure forme trouvée, le verdict statique, la robustesse et la borne exacte d'un résultat négatif. Origine de chaque forme : **recherche** (énumération ou division en cas), **hypothèse** (écrite à la main, décidée par le moteur), **inférée** (précondition).

### 7.1 Produit legacy, MODE gardé et MODE du titre

Spécification `(legacy_mul a b)`. Environnements cibles : l'hôte qui traite les dénormaux comme le MODE de la console (gardés, ou vidés), dans les deux ordres des zéros de `fmin`/`fmax`. Recherche complète jusqu'à la taille 5 dans les deux MODE [Mac] (9 044 919 et 9 599 245 candidats). Les cinq mêmes formes sortent sous les deux MODE :

| Forme | Origine | DXIL | VALU | SALU | Prof. | Vivants |
|---|---|---|---|---|---|---|
| `minabs` : `(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))` | recherche (division en cas, taille 6) ; base | 6 | 4 | 0 | 3 | 3 |
| `or` : `(select (or (fcmp.oeq a 0.0:f32) (fcmp.oeq b 0.0:f32)) 0.0:f32 (fmul a b))` | recherche (taille 5) ; base | 5 | 4 | 1 | 3 | 3 |
| `(select (and (fcmp.une a 0.0:f32) (fcmp.une b 0.0:f32)) (fmul a b) 0.0:f32)` | recherche, nouvelle | 5 | 4 | 1 | 3 | 3 |
| `(select (fcmp.oeq a 0.0:f32) 0.0:f32 (select (fcmp.oeq b 0.0:f32) 0.0:f32 (fmul a b)))` | recherche, nouvelle | 5 | 5 | 0 | 3 | 2 |
| la même, `b` testé d'abord | recherche, nouvelle | 5 | 5 | 0 | 3 | 2 |

**Verdict** [E] : `equal` dans les deux MODE. Aucune forme d'ISA estimée plus basse que `minabs` jusqu'à 5 opérations ; les gardes imbriquées échangent une VALU de plus contre un temporaire vivant de moins et aucune SALU : aucune ne domine, seul RGA les départagera.

**Robustesse** [P][R], identique pour les cinq formes, bases comprises, sous chaque MODE : prouvées sous les environnements cibles et avec les zéros de `fmin`/`fmax` libres (4 modèles sur 10) ; réfutées sous les dénormaux lus d'une seule façon, par opération, et avec les comparaisons libres (6 modèles). Premiers contre-exemples des bases, sous `denormals one way for all` :

| MODE | Forme | Entrées | Console | Garde |
|---|---|---|---|---|
| gardé | `minabs` | a = `0x7fffff` (plus grand dénormal), b = `0x7f800000` (+inf) ; entrées gardées, sortie vidée | +inf | +0 |
| gardé | `or` | a = `0x80000001`, b = `0x1` ; entrées vidées | −0 | +0 |
| titre | `minabs` | a = `0x7fffff`, b = `0xffffffff` (NaN) ; dénormaux gardés | +0 | NaN (`0x7fc00000`) |
| titre | `or` | a = `0x80000001`, b = `0x7fffff` ; dénormaux gardés | +0 | −0 |

C'est la situation de la sonde S1 (`preuves-smt.md` §4 et §11) : une garde n'est exacte dans le modèle que si l'hôte lit les dénormaux comme le MODE de la console.

**Inconnus** [U] : `(select (fcmp.oeq a 0.0:f32) 0.0:f32 (fmul b (select (fcmp.oeq b 0.0:f32) b a)))` et sa symétrique, délai de 10 s, dans les deux MODE. La quasi-solution `(fmul b (select (fcmp.oeq b 0.0:f32) b a))` est fausse en général, sans précondition du vocabulaire.

**Négatif** : aucune forme exacte d'ISA estimée plus basse que `minabs` parmi les formes d'au plus 5 opérations (complet) et parmi les divisions en cas à un et deux niveaux sur les classes stockées (taille 4 au plus). Le critère d'E1 se juge sur l'ISA de RGA, pas sur l'estimation : il n'est pas encore applicable [I].

### 7.2 Test de zéro avant la mise à zéro (C2 inversée)

`legacy-mul/title-test-before-flush` : recherche complète jusqu'à la taille 5, aucune forme flottante exacte, verdict `none` [Mac]. `minabs` et `or` sont réfutées sous tous les modèles posés (9), hôte vidé compris [R] : `minabs` avec a = `0xbf800000` (−1,0), b = `0x20` (dénormal), console −0, garde +0 ; `or` avec a = `0x7fffffff` (NaN), b = `0x20`, console NaN (`0x7fffffff`), garde +0. C'est le constat de `preuves-smt.md` §4. Négatif : aucune forme flottante d'au plus 5 opérations n'est exacte sous ce MODE.

### 7.3 Tests entiers du zéro

Problèmes `legacy-mul/{kept,title,title-test-before-flush}/integer-tests` : grammaire étendue aux opérations entières sur les bits des flottants ; les environnements cibles ajoutent un hôte adverse (MODE gardé : comparaisons vidées, arithmétique gardée, `denormals kept, tests flushed` ; MODE du titre et test avant : l'inverse, `denormals flushed, tests kept`). La recherche n'est complète que jusqu'à la taille 4 [Mac] (100 251 et 102 170 candidats) ; les formes de 7 et 8 opérations viennent de la division en cas ou d'une hypothèse.

| MODE | Forme | Origine | DXIL | VALU [E] | Modèles prouvés |
|---|---|---|---|---|---|
| gardé | `(select (icmp.eq (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0:i32) 0.0:f32 (fmul a b))` | hypothèse | 8 | 6 | 9 sur 15 |
| titre | `(select (icmp.ult (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0x01000000:i32) 0.0:f32 (fmul a b))` | hypothèse | 8 | 6 | 9 sur 15 |
| titre | `(select (fcmp.oeq (fneg a) 0.0:f32) 0.0:f32 (select (fcmp.oeq (fneg b) 0.0:f32) 0.0:f32 (fmul a b)))`, et `a`, `b` échangés | recherche (division en cas, taille 7) | 7 | 5 | 9 sur 15 |
| titre, test avant | le test `icmp.eq` de la première ligne | hypothèse | 8 | 6 | 9 sur 15 |

Les 9 modèles prouvés [P] : les trois environnements cibles (hôte du MODE dans les deux ordres des zéros, hôte adverse), les comparaisons libres, les zéros de `fmin`/`fmax` libres. Les 6 réfutés [R] : dénormaux lus d'une seule façon, ou par opération. Le décalage d'un bit à gauche retire le signe ; `== 0` reconnaît ±0, `<u 0x01000000` un champ d'exposant nul (zéro ou dénormal) [I].

- **MODE gardé.** Le test `icmp.eq` est exact sous l'hôte adverse, où `minabs` et `or` tombent [R] : `minabs` avec a = `0xffffffff` (NaN), b = `0x7fffff`, console NaN, garde +0 ; `or` avec a = `0x80000001`, b = `0xffffffff`, console NaN, garde +0. Le test d'exposant n'y est exact que sous précondition (a et b jamais minuscules) [P, inférée].
- **MODE du titre.** Le test d'exposant et la garde à `fneg` sont exacts sous l'hôte adverse, où `minabs` et `or` tombent [R] : `minabs` avec a = `0x7fffff`, b = `0x7fffffff` (NaN), console +0, garde NaN (`0x7f8402e8`) ; `or` avec a = `0x7fc00000` (NaN), b = `0x7fffff`, console +0, garde NaN. Le test `icmp.eq` n'y est exact que si a et b ne sont pas nuls (`fcmp.une`) [P, inférée]. C'est l'hypothèse de la recherche (§3.1) tranchée dans le modèle : le test d'exposant est exact sous le MODE du titre quoi que fassent les comparaisons de l'hôte, et faux sans précondition sous le MODE gardé.
- **Test avant la mise à zéro.** Le test `icmp.eq` est exact sous les trois environnements cibles. Le journal montre `minabs` et `or` réfutées partout sauf sous `denormals flushed, tests kept, min/max zeros free`, où elles sont prouvées : la comparaison y lit le dénormal comme la console avant sa mise à zéro [I].
- **Contradiction à noter.** La garde à `fneg` n'est robuste que parce que `fneg` est une opération arithmétique qui vide le dénormal (`fsub -0.0, x` de LLVM 3.7) ; son coût estimé suppose au contraire que le pilote replie `fneg` en modificateur de source de la comparaison (`fused` 2). Si le pilote le replie, rien ne garantit plus la mise à zéro. La forme est enregistrée avec ces deux hypothèses contradictoires.
- **Autre règle conditionnelle**, sous les trois MODE [P, inférée] : `(select (fcmp.one b 0.0:f32) (fmul a b) 0.0:f32)` si `(and (fcmp.une a 0.0:f32) (fcmp.oge (fabs b) 0x00800000:f32))`, un seul test quand a n'est pas nul et b est normal ou infini. Ces préconditions portent sur des registres : rien ne dit que le traducteur sache les établir [NF].

Coût [E] : 7 à 8 opérations DXIL et 5 à 6 VALU contre 6 et 4 pour `minabs`. La robustesse se paie ; le choix dépend de S1 (la carte lit-elle un dénormal autrement dans un test et dans un produit ?) et de RGA.

### 7.4 Raccourci par constante, F1 et la règle |k| ≥ 1

Spécification `(legacy_mul k b)`, `k` une constante : (a) finie et non nulle, testée sur ses bits comme le fait `lower.rs` (`float_value`) ; (b) normale. Base de `lower.rs` (`by-constant`) : `(select (fcmp.oeq b 0.0:f32) 0.0:f32 (fmul k b))`, 3 DXIL, 3 VALU [E].

| Problème | `by-constant` | `minabs` | Trouvée | Verdict |
|---|---|---|---|---|
| gardé, finie non nulle | [P] 4 sur 10 | [P] | `by-constant` (recherche, taille 3) | `equal` |
| titre, finie non nulle | **[R]** | [P] | deux gardes imbriquées qui testent aussi `k`, 5 DXIL, 5 VALU | `none` |
| gardé, normale | [P] | – | `by-constant` (recherche) | `equal` |
| titre, normale | [P] | – | `by-constant` (recherche) | `equal` |

**F1 reproduit** [R] : MODE du titre, hôte vidé, k = `0x80000001` (plus petit dénormal négatif), b = `0x40000000` (2,0) : la console vide `k`, voit un zéro et rend +0 ; le raccourci rend −0 (`preuves-smt.md` §6). Sous ce MODE, rien d'exact et moins cher que `minabs` jusqu'à 4 opérations (complet), ni parmi les divisions en cas ; les deux gardes imbriquées de 5 opérations sont exactes [P] mais plus chères [E].

**La règle |k| ≥ 1** [P, inférée] : `(fadd (fmul k b) 0.0:f32)` si `(and (and (fcmp.olt (fabs k) 0x7f800000:f32) (fcmp.uge (fabs k) 0x00800000:f32)) (fcmp.oge (fabs k) 0x3f800000:f32))`. Les deux premiers termes sont la précondition du problème (k fini, jamais minuscule) ; le fait inféré est |k| ≥ 1 (`0x3f800000`), prouvé sous les environnements cibles des deux MODE (8 et 10 candidates essayées). C'est la plus faible puissance de deux du vocabulaire : |k| ≥ 0,5 est réfuté (test unitaire, dénormaux gardés) par k = 0,5, b = −2^-149 : le produit −2^-150 s'arrondit à −0, −0 + +0 donne +0, la console −0. Coût [E] : 2 DXIL et 2 VALU contre 3 pour la garde ; `k` est une constante que le traducteur connaît exactement, la règle est donc candidate pour le raccourci par constante. Statique, non mesurée, robustesse aux libertés de l'hôte non posée.

**Quasi-solutions et inconnus** : `(fmul k b)` (k normale) et `(fmul k (fmin b (fabs b)))` (gardé, finie non nulle) sont fausses en général, sans précondition ; `(fmul b (select (fcmp.oeq b 0.0:f32) b k))` et `(fmul b (select (fcmp.one b 0.0:f32) k b))` [U] à 10 s.

### 7.5 Produit-somme legacy

`legacy-mac/kept` : produit legacy puis `fadd`, trois opérandes, MODE gardé. Base `minabs` puis `fadd`, `(fadd (select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b)) c)`, 7 DXIL, 5 VALU [E], prouvée sous les deux environnements cibles [P]. Recherche complète seulement jusqu'à la taille 2 ; le niveau 3 est coupé [Mac]. Le temps écoulé (242 276 ms, dont 242 017 ms pour 26 questions à z3) dépasse le budget par problème de 120 s : ce budget borne l'énumération et l'inférence de préconditions, pas la vérification des formes déjà énumérées ni celle des bases, qui vont à leur terme (au plus 10 s par question) [D]. 8 candidats réfutés pendant la recherche (8 redémarrages, 104 entrées à la fin) ; 5 candidats [U] à 10 s, dont `(select (or (fcmp.oeq a 0.0:f32) (fcmp.oeq b 0.0:f32)) (fadd c 0.0:f32) (fadd c (fmul a b)))`. Résultat négatif du budget, pas de l'espace.

### 7.6 `fma` sous faits (X3)

Bases : `fmad`, la forme par défaut de `LARP_FMA_FORM`, 1 DXIL et 2 VALU [E] ; `split` (`fmul` puis `fadd`) pour le cas général. Recherche complète jusqu'à la taille 2 partout, sauf `decode-normal` (taille 1 dans les deux MODE) et `minus-zero` sous le titre (taille 1). « 4 modèles » : dénormaux du MODE, FMad fusionné ou non, puis dénormaux par opération, FMad fusionné ou non.

| Spécification | MODE | Base `fmad` | Meilleure trouvée | Verdict |
|---|---|---|---|---|
| `fma(a, b, c)` | gardé | [R] a = `0x7fffff`, b = 0,5, c = `0x7fffff` : console `0xbffffe`, forme `0xbfffff` ; `split` [R] de même | rien | `none` |
| | titre | [R] a = `0x7f7fffff` (plus grand fini), b = `0xff7fffff`, c = +inf : console +inf, forme NaN | rien | `none` |
| `fma(a, b, -0)` | gardé | [P] fusionnée ou non ; [R] par opération | `(fadd (fmul a b) -0.0:f32)` et `(fsub (fmul a b) 0.0:f32)`, [P] fusionnée ou non, [R] par opération ; `(fmul a b)` [U] | `equal` (2 VALU contre 2) |
| | titre | de même | `(fmul a b)` [P] 2 sur 4, [R] par opération | `cheaper` (1 VALU contre 2) [E] |
| `fma(x, -1, c)` | gardé, titre | [U] (délai) ; [R] par opération | `(fsub c x)` et `(fadd c (fneg x))` [U] | `none` |
| `fma(x, 2, -1)` | gardé, titre | [P] sous les 4 modèles | la même, trouvée à la taille 1 | `equal`, 4 sur 4 |
| `fma(x, 2, c)` | gardé | [R] x = `0x7f7fffff`, c = −inf : 2x déborde en +inf, +inf + −inf = NaN, console −inf | rien | `none` |
| | titre | [R] x = `0x7f7fffff`, c = `0xff7fffff` : console `0x7f7fffff`, forme +inf | rien | `none` |
| `fma(x, 0.5, c)` | gardé | [R] x = c = `0x7fffff` : 0,5x perd un bit arrondi seul | rien | `none` |
| | titre | [R] x = c = `0x800000` : console `0xc00000`, forme `0x800000` | rien | `none` |
| `fma(x, 4, c)` | gardé, titre | [R] x = `0x7f7fffff`, c = −inf : console −inf, forme NaN | rien | `none` |

Les hypothèses de la recherche (§3.1), dans le modèle :

- `fma(a, b, −0) = fmul(a, b)` sans précondition : [P] sous le MODE du titre ; [U] à 10 s sous le MODE gardé. Le produit puis la somme d'un zéro (`fadd ... -0.0`, `fsub ... 0.0`) est prouvé sous le MODE gardé.
- `fma(2^k, x, c) = fadd(fmul(2^k, x), c)` sous bornes : sans précondition, réfutée pour k = 1, 2 et −1 (la forme `fmad`, qui est ce produit puis cette somme sur un hôte qui ne fusionne pas) ; l'inférence ne prouve aucune précondition, ses questions atteignent le délai de 3 s, d'où des enregistrements `negative`. Les bornes de la recherche (|x| ≤ MAX·2^−k ; x normal pour k < 0) ne sont pas posées telles quelles [NF].
- `fma` par la double précision : non posée, la grammaire n'a pas de f64 [NF].
- `fma(x, 2.0, -1.0)`, le décodage d'une normale : `(fmad x 2.0:f32 -1.0:f32)` est exacte quel que soit le choix de fusion et sous les dénormaux par opération [P] : la forme par défaut du traducteur est exacte pour ce motif, sans rien supposer du pilote. Le décompte des sites du dump n'est pas fait [NF].
- Limite du solveur : `(fsub c x)` contre `fma(x, -1, c)` reste inconnu à 10 s et à 120 s (essai de jauge) [U].

### 7.7 Idiomes entiers

Tous [P] sous l'unique modèle entier ; coûts [E]. Réserve commune : le pilote replie peut-être déjà les formes de `lower.rs` (les produits de `(x<<8)>>8` en `v_mul_u32_u24`, le `bfe` de 9 opérations en `v_bfe_u32`) ; à ISA égale, une règle ne vaut rien sur ce pilote (le filtre « ce que LLVM fait déjà » de Souper). RGA tranche.

| Instruction console | Base `lower.rs` | DXIL / VALU | Trouvée | DXIL / VALU | Verdict | Repose sur |
|---|---|---|---|---|---|---|
| `v_mul_u32_u24` | `(mul (lshr (shl a 8:i32) 8:i32) (lshr (shl b 8:i32) 8:i32))` | 5 / 1 | `(mul (and a 0x00ffffff:i32) (and b 0x00ffffff:i32))` | 3 / 1 | `cheaper` | règle des 24 bits |
| `v_mul_u32_u24` par 12 | `(mul (lshr (shl a 8:i32) 8:i32) 12:i32)` | 3 / 1 | `(mul (and a 0x00ffffff:i32) 12:i32)` | 2 / 1 | `cheaper` | règle des 24 bits |
| `v_mul_i32_i24` | `(mul (ashr (shl a 8:i32) 8:i32) (ashr (shl b 8:i32) 8:i32))` | 5 / 1 | `(mul (ibfe a 0:i32 24:i32) (ibfe b 0:i32 24:i32))` | 3 / 1 | `equal` | H1 |
| `v_mad_u32_u24` | `(add (mul (lshr (shl a 8:i32) 8:i32) (lshr (shl b 8:i32) 8:i32)) c)` | 6 / 2 | `(umad (and a 0x00ffffff:i32) (and b 0x00ffffff:i32) c)` | 3 / 1 | `cheaper` | règle `umad` |
| `v_bfe_u32` (variables) | forme générique de 9 opérations | 9 / 9 | `(ubfe x o w)` | 1 / 1 | `cheaper` | H1 |
| `v_bfe_i32` (variables) | forme générique de 16 opérations | 16 / 15 + 1 SALU | `(ibfe x o w)` | 1 / 1 | `cheaper` | H1 |
| `v_bfe_u32 x, 8, 4` | `(and (lshr x 8:i32) 15:i32)` | 2 / 1 | `(ubfe x 8:i32 4:i32)` | 1 / 1 | `equal` | H1 |
| `v_bfi_b32` | `(or (and m a) (and (xor m 0xffffffff:i32) b))` | 4 / 3 | `(xor b (and m (xor a b)))` | 3 / 1 | `cheaper` | règle `v_bfi_b32` |
| `v_bfm_b32` | `(shl (sub (shl 1:i32 (and a 31:i32)) 1:i32) (and b 31:i32))` | 5 / 5 | `(bfi 0xffffffff:i32 b a 0:i32)` | 1 / 2 | `cheaper` | H1 |
| `v_mbcnt`, moitié haute | `(select (icmp.ult l 32:i32) 0:i32 (sub l 32:i32))` | 3 / 3 | `(sub (umax l 32:i32) 32:i32)` | 2 / 2 | `cheaper` | – |
| `v_mbcnt`, masque des lanes inférieures (n ≤ 64) | `(select (icmp.uge n 32:i32) 0xffffffff:i32 (sub (shl 1:i32 (and n 31:i32)) 1:i32))` | 5 / 5 | `(select (icmp.ult n 32:i32) (ubfe 0xffffffff:i32 1:i32 n) 0xffffffff:i32)` | 3 / 3 | `cheaper` | H1 |
| `v_med3_i32` | chaîne de 8 `select` | 8 / 8 | `(smin (smax a b) (smax c (smin a b)))` (6 formes) | 4 / 4 | `cheaper` | – |
| `v_min3_u32` | `(select (icmp.ult (select (icmp.ult a b) a b) c) (select (icmp.ult a b) a b) c)` | 4 / 4 | `(umin a (umin b c))` (3 formes) | 2 / 2 | `cheaper` | – |
| `v_mul_hi_u32` | `(trunc:i32 (lshr (mul (zext:i64 a) (zext:i64 b)) 32:i64))` | 5 / 9 (1 lente) | la même | 5 / 9 | `equal` | – |
| `v_lshl_add_u32` (décalage variable) | `(add (shl a (and s 31:i32)) c)` | 3 / 2 | la même, opérandes échangés | 3 / 2 | `equal` | – |
| décalage de 2 puis addition | `(add (shl a 2:i32) c)` | 2 / 1 | `(umad a 4:i32 c)` | 1 / 2 (1 lente) | `none` | – |

- `v_mul_i32_i24` reste `equal` malgré 3 DXIL contre 5 : 3 temporaires vivants contre 2, aucun vecteur ne domine.
- La forme générique de `bfe` dans `lower.rs` sert aussi la largeur de 7 bits de `s_bfe` : son test « largeur ≥ 32 » est mort pour `v_bfe`.
- `v_med3_i32` : le pilote fait probablement un `v_med3_i32` de l'une comme de l'autre [I], non mesuré.
- Masque de `v_mbcnt` : la banque atteint son plafond au niveau 3 (recherche complète à 2) ; la forme vient de la division en cas, sous la précondition n ≤ 64, satisfiable.
- **Négatifs** [Mac] : `v_mul_hi_u32`, rien de moins cher jusqu'à 5 opérations (complet), la forme de `lower.rs` est retrouvée ; `v_lshl_add_u32` à décalage variable, rien de moins cher jusqu'à 3 opérations (complet), même constat ; le décalage puis addition, `umad` fait moins d'opérations DXIL mais plus d'ISA estimée (a n'est pas connu sur 24 bits).

### 7.8 Séquences

Deux spécifications de plusieurs instructions, écrites à la main (pas récoltées) [P][E] :

| Séquence console | Base `lower.rs` | DXIL / VALU | Trouvée | DXIL / VALU | Verdict |
|---|---|---|---|---|---|
| `v_mul_u32_u24` par 12 puis `v_add` | `(add (mul 12:i32 (lshr (shl a 8:i32) 8:i32)) c)` | 4 / 2 | `(umad (and a 0x00ffffff:i32) 12:i32 c)` | 2 / 1 | `cheaper` |
| `v_bfe_u32 x, 8, 8`, `v_lshlrev` de 2, `v_add` | `(add y (shl (and (lshr x 8:i32) 255:i32) 2:i32))` | 4 / 2 | `(umad (ubfe x 8:i32 8:i32) 4:i32 y)` | 2 / 2 | `cheaper` (H1) |

### 7.9 Ce que ces résultats indiquent [I]

Pour le produit legacy, la forme ne gagne rien sur l'estimation : le premier risque de la recherche (§5, « rien à gagner sur la forme ») est ce que montre l'énumération, et ce qui reste est dans les faits (la règle |k| ≥ 1, qui ne demande qu'une constante connue) et dans le choix entre coût et robustesse (tests entiers). Pour les idiomes entiers, les formes plus courtes existent ; leur valeur dépend de ce que le pilote replie déjà. Pour `fma`, la limite est le solveur, pas l'énumération.

## 8. Comment les règles atteindraient le traducteur et le laboratoire

Rien de ce qui suit n'est fait sur cette branche [NF] : aucun fichier de `crates/larp-shader` n'a changé, aucune règle n'est appliquée par le traducteur.

- **Ce que le registre porte déjà** [D] : la famille (pour activer ou couper une famille), le statut (seul `proved` sous le modèle d'hôte actif peut être engendré), la source et la cible dans le texte de `expr.rs` (relisible), la précondition dans le vocabulaire de faits, les modèles sous lesquels la règle est prouvée (`verification`), le vecteur de coût (statique, pour classer seulement).
- **Chemin proposé** (`recherche-synthese.md` §3.4) : une commande `viper-lab rules emit` engendre une table Rust (comme `emit/by_hash.rs`, incluse par `include!`), filtrée par famille et par statut, qui entre dans `src_hash` donc dans la clé du cache de shaders ; appliquée une fois, à l'abaissement, comme un choix de forme (pas de réécriture en chaîne, donc pas de question de terminaison) ; une famille devient une option du mécanisme par programme (`LARP_PROGRAM_OPTIONS`, `program-options.txt` écrit par l'autolab), donc mise en course programme par programme ; le défaut ne change qu'après une course F4 gagnée et confirmée.
- **Échelle de mesure** : F0 (le DXIL change-t-il ? sinon la règle est inerte), F2 (RGA avec le compilateur du pilote sur les programmes chauds : VALU, SALU, VGPR, scratch ; déduplication par ISA), F4 (courses de rejeu de l'autolab sur la carte, puis le jeu). Une estimation de `cost.rs` n'est jamais une accélération ; chaque repliement supposé est compté dans `fused`.
- **À vérifier hors du Mac avant tout usage** :
  - H1 : `Ubfe`, `Ibfe` et `Bfi` suivent D3D11 sur WARP et sur le pilote du propriétaire ; sonde proposée : exécuter `ubfe`, `ibfe` et `bfi` sur les opérandes spéciaux et comparer à `eval.rs`. Toutes les règles de champs de bits en dépendent.
  - C1 à C4 et les sondes S1 à S4 (`preuves-smt.md` §2.1 et §12) pour toute règle du produit legacy.
  - Les formes `fmad` prouvées « fusionnée ou non » ne supposent rien du pilote.
  - RGA : le pilote replie-t-il déjà les formes du traducteur (`(x<<8)>>8` dans un produit en `v_mul_u32_u24`, le `bfe` de 9 opérations en `v_bfe_u32`) ? À ISA égale, la règle ne vaut rien sur ce pilote.

## 9. Expériences X0 à X5

Critères de sortie de `recherche-synthese.md` §4.

| | Expérience | Critère de sortie | Résultat | État |
|---|---|---|---|---|
| X0 | évaluateur concret de l'hôte, paramétré par profil | zéro écart contre `smt_fp` et `difftest/dxil.rs`, comme les 49 460 tuples console | zéro écart contre `smt_fp.rs` (plus de 8 000 valeurs), `vir/interp.rs` (jusqu'à 600 tuples par primitive), `smt_expr.rs` (150 par primitive), et `eval.rs` contre `encode.rs` (plus de 20 000) ; `difftest/dxil.rs` non fait | partiel |
| X1 | énumérateur entier (banque, OE, coûts, typage, CEGIS) | P1–P17 résolus ; débit, banque, questions et temps de z3 par problème mesurés | P1–P18 et P21 trouvés, P22–P25 manqués ; mesures en section 5 et dans le rapport ; banc SyGuS « Hacker's Delight » non lancé | atteint, sauf SyGuS |
| X2 | flottants, division en cas, redécouverte du produit legacy | `or` et `minabs` retrouvés ; 22 verdicts reproduits ; liste des formes exactes jusqu'au coût k sous chaque instanciation ; formes nouvelles à l'étape RGA d'E1 | `or` et `minabs` retrouvés ; 10 et 12 reproduits ; formes exactes jusqu'à 5 opérations sous 10 modèles, mais l'ensemble de Pareto par taille (32 vérifiées au plus), pas toutes les formes ; trois formes nouvelles, aucune passée à RGA | partiel : RGA |
| X3 | `fma` sous faits | verdicts sur les hypothèses de §3.1 ; nombre de sites `fma` du dump couverts par une précondition établie | section 7.6 : une hypothèse prouvée sous un MODE et inconnue sous l'autre, une non décidée, une non posée ; décodage d'une normale exact ; décompte des sites non fait | partiel |
| X4 | récolte de tranches | nombre de spécifications uniques, courbe de couverture | données synthétiques seulement (`crates/viper-synth/data/synthetic.txt`, 23 valeurs, aucun code du titre) : profondeur 1, 10 tranches distinctes, 3 couvrent la moitié des occurrences, 8 les neuf dixièmes ; profondeur 2, 16, 5 et 14 ; profondeur 3, 16, 5 et 14 ; la plus fréquente à profondeur 2, `(legacy_mul (fma v0 2.0 -1.0) v1)`, 4 fois ; dump non fait | partiel : dump |
| X5 | registre, génération Rust, une famille derrière un commutateur | registre vide = DXIL de la base octet par octet ; une famille mesurée en F2 | registre fait ; génération, commutateur, F0 et F2 non faits | non fait |

## 10. Ce qui n'est pas fait

- Aucune règle n'atteint le traducteur : ni `viper-lab rules emit`, ni table engendrée, ni commutateur, ni option par programme (X5).
- Aucune mesure F0 sur de vrais programmes, aucune session RGA (F2), aucune course (F4) ; aucun verdict `cheaper` n'est confirmé hors de l'estimation.
- Rien n'a tourné sur WARP ni sur la carte ; ni la sonde de H1 ni les sondes S1 à S4 ne sont implémentées.
- Aucun passage de CI : rien n'est poussé ; le job `portable` (Ubuntu, z3 par `apt`, `LARP_SMT_REQUIRED=1`) liste désormais `-p viper-synth`.
- La récolte sur le dump (X4), donc aucun décompte de sites, aucun témoin de précondition sur un site récolté, aucune pondération par T_i.
- Le recoupement de l'évaluateur d'hôte avec `difftest/dxil.rs` ; le recoupement des bases avec le DXIL réellement émis.
- Le banc SyGuS « Hacker's Delight », la complétude à la Optgen, la resynthèse des 33 entrées de la table (banc de `recherche-synthese.md` §3.6) ; seuls les idiomes de la section 7.7 sont resynthétisés.
- Dans le moteur : CEGIS de constantes, filtre sur petits formats, raffinement sélectif, z3 persistant, arbre de décision au-delà de deux niveaux.
- Préconditions : l'établissement des faits par le traducteur et la preuve de leurs transferts ; la robustesse des règles conditionnelles aux libertés de l'hôte.
- `fma` : la voie par la double précision ; les bornes de la recherche pour `fma(2^k, x, c)` ; les questions inconnues à 10 s, sauf `(fsub c x)` reposée à 120 s.
- Le produit-somme legacy au-delà de la taille 2.

## 11. Statut

CI : rien n'est poussé ; le job `portable` liste `viper-synth`, aucun passage. WARP : rien n'a tourné. Tout ce qui repose sur C1 à C4, sur H1 ou sur les estimations de coût attend RGA et la carte.

| Composant | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Langage et évaluateur (`ty.rs`, `op.rs`, `expr.rs`, `eval.rs`) | oui | oui | oui : tests unitaires, plus de 20 000 comparaisons avec z3 | non : recoupé sur des points, pas prouvé | non (aucun passage) | non | oui : H1 ; libertés de l'hôte (S1, S2) |
| Encodage SMT et vérification (`encode.rs`, `verify.rs`, `smt.rs`) | oui | oui | oui (z3 5.5.0) | non : recoupé avec `smt_expr.rs` et `smt_fp.rs` sur des points | non (aucun passage) | non | oui : le modèle de l'hôte contre la carte (S1 à S4) |
| Recoupement avec `vir` (`tests/vir.rs`) | oui | oui | oui : 7 tests | 10 règles prouvées et 12 réfutées dans le modèle, comme `vir` | non (aucun passage) | non | sans objet |
| Énumérateur et élagages | oui | oui | oui : ablation sur 17 problèmes, portée | sans objet : les formes passent par z3 | non (aucun passage) | non | sans objet |
| Division en cas | oui | oui | oui : `minabs`, P21, masque de `v_mbcnt` | sans objet | non (aucun passage) | non | sans objet |
| CEGIS et préconditions (témoin, vacuité) | oui | oui | oui | sans objet | non (aucun passage) | non | sans objet |
| Inférence de préconditions | oui | oui | oui : règle \|k\| ≥ 1, test unitaire | chaque précondition retenue est prouvée dans le modèle | non (aucun passage) | non | sans objet ; l'établissement des faits par le traducteur n'est pas fait |
| Registre et cache | oui | oui | oui : identifiants, reprise, cache par MODE (test de régression) | sans objet | non (aucun passage) | non | sans objet |
| Campagne `viper-lab synth` | oui | oui | oui : 72 problèmes, ablation, portée | sans objet | non (aucun passage) | non | sans objet |
| Récolte (`harvest.rs`) | oui | oui | oui : données synthétiques | sans objet | non (aucun passage) | non | oui : récolte sur le dump (machine du propriétaire) |
| Produit legacy, gardes (`minabs`, `or`, trois formes nouvelles) | oui | non : aucune règle appliquée | oui | [P] sous l'hôte au MODE de la console ; [R] sous les libertés de dénormaux | non (aucun passage) | non | oui : C1 à C3, S1 à S3 ; RGA pour le coût |
| Tests entiers du zéro et garde à `fneg` | oui | non | oui | [P] sous 9 modèles sur 15 ; [R] sous les 6 autres | non (aucun passage) | non | oui : C1 à C4, S1 à S4 ; repli de `fneg` par le pilote ; RGA |
| Raccourci par constante, F1, règle \|k\| ≥ 1 | oui | non | oui | F1 [R] ; `by-constant` normale et \|k\| ≥ 1 [P] | non (aucun passage) | non | oui : C2 et C3 (S3, S4) ; RGA |
| Produit-somme legacy | oui | non | oui : complet à 2 seulement | base [P] ; 5 candidats [U] | non (aucun passage) | non | oui : C1, C4 |
| `fma` (X3) | oui | non | oui | décodage d'une normale [P] sous 4 modèles ; `fma(a, b, -0)` [P] sous le titre, [U] sous le MODE gardé ; le reste [R] ou [U] | non (aucun passage) | non | coût de `fmad` (non-fusion mesurée) ; RGA |
| Idiomes entiers | oui | non | oui | [P] (bit-vecteurs) | non (aucun passage) | non | oui : H1 sur WARP et la carte ; RGA (repli déjà fait par le pilote ?) |
| Séquences | oui | non | oui | [P] | non (aucun passage) | non | oui : H1 ; RGA |
