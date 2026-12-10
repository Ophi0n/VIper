# Recherche : un moteur de synthèse et de super-optimisation pour VIper

Annexe de recherche du laboratoire de VIper. Question : quel moteur construire pour trouver, à partir de la sémantique déclarative de `vir`, des formes d'émission DXIL **exactes** et moins chères que celles du traducteur, pour les idiomes qui pèsent (produit legacy, 13,5 % des instructions console ; `fma`/`fmac`, 14,5 %), et comment ranger, charger, choisir et mesurer les règles qu'il produit. Elle prolonge `docs/viper/lab/recherche-autotuning.md` (sections 3, 4 et 6, question 6), qui présente déjà Massalin, Denali, STOKE, Souper, Minotaur, Hydra, Alive2, Ruler et Enumo, Herbie, Diospyros et Isaria, egg, egglog et le mid-end de Cranelift, et qui conclut à une expérience bornée (E1) avant tout système général. Ces présentations ne sont pas répétées : ce document descend dans les algorithmes, les chiffres et le code, ajoute ce qui manquait (Bansal et Aiken, Brahma, Optgen, Selgen, LENS, EUSolver, cvc4sy, Probe, Hydride, MISAAL, le système de réécriture de Halide, Unison, LPO, les travaux GPU) et en tire une conception. **Rien de ce document n'est implémenté.**

Recherche du 2026-12-10 sur le Mac de travail. Les articles en PDF ont été lus en texte, extrait par `pdftotext` (outil déjà installé) ; aucun solveur, aucun binaire du projet, aucune commande `cargo` n'a été lancé ; aucune mesure n'est nouvelle. Étiquettes, celles de l'annexe d'autoréglage :

- **[V]** vérifié cette session dans une source primaire (article, code source) ;
- **[S]** source secondaire seulement (résumé de moteur de recherche, page de conférence, référence citée par un autre article) ;
- **[M]** de mémoire, non vérifié cette session ;
- **[NV]** non trouvé ;
- **[I]** inférence de l'auteur de ce document ;
- **[D]** fait du dépôt VIper lu ici (code ou document), avec la classe de preuve qu'il porte dans sa source (« vérifié ici », « mesuré sur la carte du propriétaire »).

Les coûts sont en agents-jours et toujours estimés. Les débits et les tailles de recherche annoncés pour VIper sont des estimations [I] tant que l'expérience X1 (section 4) ne les a pas relevés.

## 0. En bref

| Question | Réponse courte |
|---|---|
| (1) Algorithme d'abord | **Énumération ascendante typée, ordonnée par coût, avec équivalence observationnelle sur un ensemble de points qui grossit par contre-exemples** (le CEGIS énumératif de Transit et d'esolver, les niveaux de coût de Probe), sur un alphabet d'opérations DXIL. La recherche tourne sur deux interprètes concrets (console, hôte) ; z3 ne sert qu'à vérifier et à rendre des contre-exemples, par des questions sans quantificateur. Entiers d'abord. Flottants : mêmes mécanismes, observation « flottant égal au NaN près, zéros signés distingués », profils d'hôte dans les points, et la **division en cas d'EUSolver** pour les solutions en `select` (toutes les gardes du produit legacy). Séquences : spécifications en tranches de DAG récoltées, à plusieurs racines. Préconditions : énumérées dans le vocabulaire de faits que le traducteur sait établir, filtrées par exemples, affaiblies sur le treillis (Hydra). |
| (2) Réduction | Équivalence observationnelle, puis typage, ordre de coût et division en cas, puis réservoir de constantes, canonicalisation et symétries, réutilisation ascendante, raffinement incrémental, cache, parallélisme ; a priori appris en dernier. Échelle estimée : 10^6 à 10^7 termes neufs par seconde et par cœur ; z3 de 10 à 500 ms par question (mesuré dans VIper) ; taille exhaustive 6 à 7 nœuds en minutes, 8 en heures ; 12 à 15 nœuds avec la division en cas. |
| (3) Préconditions | Quatre questions (satisfiable seule, témoin dans le code récolté, suffisante, la plus faible) ; verdicts prouvé, réfuté, inconnu, hors domaine ; « inconnu » stocké avec sa raison, jamais promu ; un fait n'est admis que si le traducteur sait l'établir et que son transfert est prouvé. |
| (4) Registre | Une entrée JSON par règle : source `vir`, cible DXIL, types, préconditions, hypothèses console et hôte, matrice de verdicts, contre-exemples classés, coûts par fidélité, provenance. Compilé en Rust (`include!`, comme `by_hash.rs`), entré dans l'empreinte des sources donc dans la clé du cache ; activé par famille et par programme par les options du laboratoire ; mesuré F0, F2, F4. |
| (5) Coûts | Vecteur (VALU, SALU, opérations lentes, temporaires vivants, profondeur, DXIL) plus une dimension de robustesse (libertés de l'hôte sous lesquelles la forme reste exacte) ; Pareto par classe observationnelle ; reclassement par RGA ; courses en jeu. Jamais de scalaire avant F2. |
| (6) Bancs | Brahma P1–P25, SyGuS « Hacker's Delight » (44 problèmes), complétude à la Optgen ; et deux bancs propres à VIper à solutions connues : redécouvrir les 22 règles de `rules.rs` et les gardes `or`/`minabs`, resynthétiser les abaissements des entrées de la table. |
| (7) Ne pas construire | Un solveur SyGuS général ; le CEGIS par composants sur de grandes bibliothèques ; la recherche MCMC ; un e-graph dans le traducteur ; la synthèse en ligne ; des questions ∃∀ en flottant ; un modèle appris avant les données ; de l'ordonnancement ou de l'allocation par contraintes. |

## 1. Le point de départ dans VIper

### 1.1 Ce qui existe [D]

- **Sémantique.** `vir/spec.rs` définit 75 primitives (8 unaires, 21 binaires dont `LegacyMul`, 3 ternaires dont `Fma` fusionnée, 14 conditions sur 3 types numériques, `Select`) ; `vir/table.rs` donne les entrées par opcode GFX10, avec citations. `vir/interp.rs` expose une fonction par famille de primitives (`un`, `bin`, `tri`, `holds`), donc évaluables point par point sur un vecteur, et `pure` pour un arbre.
- **Encodage SMT.** `smt_expr.rs` encode la console sous un `Mode` (dénormaux vidés en entrée et en sortie, ordre du test de zéro du produit legacy, arrondi) ; `smt_fp.rs` encode l'hôte DXIL sous un `Profile` (dénormaux gardés, vidés, uniformes, choisis par opération, ou `Tests` ; `Fusion` de `FMad` ; drapeaux rapides lus comme le poison d'Alive-FP ; `FMin`/`FMax` libres sur ±0 ; charge NaN libre).
- **Solveur.** z3 5.5.0 en sous-processus, un script SMT-LIB complet par question ; verdicts `Proved`, `Refuted(valeurs)`, `Unknown(raison)`, `OutOfDomain` ; délai de 20 s ; deux aides sûres : contre-exemple cherché d'abord parmi les 20 valeurs spéciales, puis preuve avec `fp.add` et `fp.mul` non interprétées. Temps typiques de 10 à 500 ms, 0,7 à 1 s pour les plus longues ; une question sur 252 en délai (vérifié ici, `preuves-smt.md` §13).
- **Règles.** `rules.rs` : `Rule { lhs, rhs, facts }`, `Fact` ∈ {`FiniteNonZero`, `NeverTiny`, `Clean`, `Finite`} ; 22 règles, 10 prouvées et 12 réfutées. Les faits à bornes de `proofs.rs` sont prouvés pour la réécriture, pas leurs transferts (`Fact::add`, `mul`, `max_min`).
- **Autour.** Validation de traduction du module émis (`difftest/dxil_smt.rs`), banc différentiel, fuzzer, laboratoire F0 à F5, options par programme (`LARP_PROGRAM_OPTIONS`, `program-options.txt` de l'autolab), tableau par hash compilé (`emit/by_hash.rs`).
- **Alphabet déjà émis.** `crates/larp-shader/src` nomme au moins `FMad`, `FMin`, `FMax`, `UMin`, `UMax`, `IMin`, `IMax`, `Saturate` et `FirstbitLo` parmi les `dx.op` (recherche textuelle ; l'émetteur les produit souvent par numéro, la liste n'est pas exhaustive).

### 1.2 Ce qui manque pour synthétiser [I]

1. Un **évaluateur concret de l'hôte** au niveau de l'opération DXIL, paramétré par un profil : aujourd'hui l'hôte n'existe que comme encodage SMT (`smt_fp.rs`) et comme interprète de modules entiers (`difftest/dxil.rs`).
2. Un énumérateur, une banque de termes, une boucle CEGIS.
3. Un corpus de spécifications récoltées sur le code réel.
4. Un registre de règles et un générateur de code.

### 1.3 Ce qui distingue le problème [I]

1. **Deux langages.** La spécification est console (`vir`, avec `LegacyMul` et `Fma` fusionnée) ; le candidat est DXIL (pas de produit legacy, `FMad` non fusionné par le pilote du propriétaire, `Fma` en double précision seulement [M]). Ce n'est pas la super-optimisation d'un langage dans lui-même (Souper, STOKE) mais une **synthèse de sélection d'instructions** (Selgen, Hydride).
2. **Une cible non déterministe.** Exact signifie : pour toute entrée et pour tout choix de l'hôte. Les libertés de l'hôte font partie de la spécification, pas du bruit.
3. **Un coût fixé en aval**, par un compilateur fermé, qui peut bouger en sens inverse du DXIL (mesuré sur la carte du propriétaire : `or` et `masked` réduisent le DXIL et augmentent l'ISA).
4. **Des cibles courtes et connues** : une à trois instructions console par idiome lourd.
5. **Un solveur unique et cher** : z3 en sous-processus, pas de SyGuS, pas de cvc5. Tout ce qui peut être décidé sans lui doit l'être.

## 2. Les méthodes, en profondeur

### 2.1 Souper : l'énumérateur et l'élagage

**Le spectre** [V, Mukherjee et al. 2020]. De gauche à droite : une seule question ∃∀ ; le CEGIS complet de Gulwani (constantes, connexions et instructions ensemble) ; l'énumération avec câblage des entrées par le solveur (jamais essayée) ; Souper (instructions énumérées, constantes symboliques, trous) ; les candidats entièrement concrets. Plus on va à droite, plus il y a de candidats et plus chacun est facile à vérifier.

**Pourquoi Souper a quitté le CEGIS complet** [V] : la requête croît quadratiquement avec le nombre de composants, d'où des délais en usage réel ; synthétiser plusieurs constantes en même temps que les instructions échoue sur des optimisations qu'on sait atteignables.

**L'énumérateur** [V, `lib/Infer/EnumerativeSynthesis.cpp`] :

- trous (`ReservedInst`) remplis récursivement ; constantes (`ReservedConst`) synthétisées par `ConstantSynthesis` en au plus 30 essais ;
- candidats triés par coût croissant (`stable_sort` sur `souper::cost`) et bornés par le coût du côté gauche, plus une marge (`souper-enumerative-synthesis-cost-fudge`, 0 par défaut) ;
- élagages syntaxiques : opérateurs commutatifs dans un seul ordre ; pas de `sub x, x` ; jamais deux constantes ; pas d'unaire sur une constante ; pas de `select` à condition constante ou à bras identiques ; `sub x, C` couvert par `add x, -C` ;
- valeurs du côté gauche et des conditions de chemin réutilisables comme entrées (`souper-max-lhs-cands`, 10) ;
- vérification par lots (`souper-enumerative-synthesis-max-verification-load`, 300) ; nombre d'instructions synthétisées borné par option (0 par défaut : énumération désactivée) ; élagage par flot de données derrière `souper-dataflow-pruning`.

Les auteurs trouvent de nouveaux élagages syntaxiques en passant Souper sur ses propres listes de candidats [V, article].

**L'élagage par flot de données** [V] prouve qu'aucune instanciation d'un candidat partiel ne peut raffiner la spécification, en trouvant un conflit entre faits abstraits :

- à la racine : bits connus, intervalles (domaine `ConstantRange` d'LLVM, qui n'est pas un treillis), et un domaine nouveau, les bits **bivalents** (prouvés capables de prendre les deux valeurs pour toute constante et tout remplissage des trous) ;
- aux feuilles : bits requis par la spécification mais indifférents au candidat ; bits forcés d'une constante symbolique.

L'analyse seule échoue souvent ; la **spécialisation sur une entrée concrète** est le cas courant. L'efficacité plafonne avant 10 entrées ; les valeurs choisies (0, 1, −1) font mieux que l'aléatoire ; retenu : 15 entrées mêlées. Une pré-analyse repère les candidats inélaguables (`H1 + H2`) et retire 30 % du temps d'élagage. Chaque fonction de transfert est testée exhaustivement à 4 bits (3^4 × 3^4 = 6 561 cas pour un opérateur binaire) ; la correction de l'élagage est testée en comparant deux passages, avec et sans.

**Chiffres** [V]. 269 113 spécifications de SPEC CPU 2017, au plus deux instructions nouvelles, 300 s et 4 Go par problème, z3 4.8.8 limité à 20 s par appel, deux EPYC 7502 : 33,76 h sans élagage, 14,54 h avec (×2,32) ; 65 % d'appels au solveur en moins ; 10 095 succès contre 10 892 (+8 %, des délais évités) ; 41 % de délais en moins ; environ 4 % des problèmes ont une solution moins chère ; l'élagage coûte moins de 3 % du temps. Souper ne traite pas les flottants [S, article LPO].

**Pour VIper** [I]. Deux leçons : le CEGIS complet ne passe pas à l'échelle, même chez Souper ; et le temps passe dans le solveur (65 % d'appels en moins valent ×2,3), ce qui est plus vrai encore avec un solveur en sous-processus. Les entrées de spécialisation choisies (zéros, uns, valeurs spéciales) sont exactement les 20 valeurs de `rules.rs`.

### 2.2 Bansal et Aiken : empreintes, canonicalisation, base indexée

[V, ASPLOS 2006]

- **Chaîne** : un récolteur extrait des séquences à entrée unique des binaires, avec les registres vivants en sortie (le contexte) ; un canonicaliseur ; un calcul d'empreinte ; un énumérateur ; une base d'optimisations indexée ; un optimiseur qui consulte la base. Le coût de recherche est payé une fois, hors ligne.
- **Canonicalisation** : registres et constantes renommés dans l'ordre d'apparition ; seules les formes canoniques sont stockées, ce qui réduit fortement le nombre de séquences uniques récoltées pour les petites longueurs.
- **Empreinte** : exécution native sur **deux** vecteurs de test pseudo-aléatoires fixes, mémoire bac à sable de 256 octets, hachage (xor et additions pondérées, asymétrique entre emplacements) des états finaux, registres morts exclus. La table contient aussi les renommages des cibles (au plus r!·c!, typiquement r ≤ 5 et c ≤ 2).
- **Débit** : environ 500 000 séquences énumérées et empreintées par seconde sur un processeur de 2006.
- **Équivalence** en deux temps : test d'exécution rapide, puis test booléen exact (SAT).
- Longueur 3 sur x86 ; l'élagage par sous-séquences non optimales n'est valide que pour un coût additif (la taille).

**Pour VIper** [I]. C'est l'architecture « recherche hors ligne, base indexée, consultation en ligne », et la canonicalisation est la première réduction du corpus récolté (section 3.1, séquences).

### 2.3 Brahma : CEGIS par composants

[V, PLDI 2011]

- Chaque composant est une relation entrée-sortie, utilisable une fois ; des variables de position encodent ordre et connexions ; la contrainte ∃∀ est quadratique en nombre de composants ; boucle CEGIS.
- 25 programmes de *Hacker's Delight* (P1 à P25, 2 à 16 lignes) : de 1,0 à 2 778,7 s, **2 à 14 itérations CEGIS** par problème (P1 : 3,2 s, 2 itérations ; P23 : 1 668 s ; P25 : 2 778,7 s, 11 itérations). Sketch : 9 délais sur 25 à 3 600 s ; AHA : 12.
- Choisir le multiensemble de composants est la seule étape humaine. Une bibliothèque standard de 12 composants suffit aux 17 premiers problèmes ; quand elle ne suffit pas, Brahma conclut à l'infaisabilité en moins de 100 s presque toujours.

**Pour VIper** [I]. Le nombre d'itérations (2 à 14) donne l'ordre de grandeur des questions au solveur par problème. Le CEGIS par composants exige les composants et rend une solution par appel : il ne sait pas énumérer un front de Pareto. Excellent banc (section 3.6), mauvais moteur.

### 2.4 Optgen et Selgen : toutes les règles jusqu'à un coût

- **Optgen** [V, CC 2015]. Engendre toutes les optimisations locales jusqu'à une borne de coût, chacune vérifiée par SMT : correct et complet par construction. Constantes et conditions sont cherchées parmi les expressions déjà énumérées, dans l'ordre des coûts. **Génération à 8 bits, extension à 32, vérification à 32** ; la complétude s'obtient en augmentant la largeur de génération jusqu'à ce que l'ensemble ne change plus. Plus de 50 optimisations à deux opérations absentes de GCC, ICC et LLVM.
- **Selgen** [V, CGO 2018]. Règles de sélection d'instructions x86 à partir de spécifications SMT de l'IR (libFirm) et de l'ISA. **CEGIS itératif** : énumère des multiensembles de composants de taille croissante et lance le CEGIS de Gulwani sur chacun ; produit **tous** les motifs minimaux en excluant ceux déjà trouvés. z3 ; largeur 32 seulement ; division exclue faute de performances du solveur ; d'une seconde à plusieurs heures par instruction ; une grande partie de la bibliothèque entière x86 en environ quatre jours sur un poste de travail, là où les techniques antérieures ne donnaient rien de substantiel en des semaines ; sélecteur prototype au niveau du sélecteur écrit à la main ; 63 012 cas de test tirés de la bibliothèque révèlent 29 498 règles absentes de Clang et de GCC selon le résumé, 31 612 selon l'introduction.

**Pour VIper** [I]. Selgen est le précédent le plus proche : une IR vers une autre, toutes les formes minimales, un sélecteur engendré. Il montre le coût du CEGIS pur (des jours) et pourquoi il faut *toutes* les solutions minimales : c'est le pilote, pas nous, qui dira laquelle est la meilleure. Optgen montre la génération à largeur réduite et la complétude par croissance de largeur.

### 2.5 Énumération ascendante et équivalence observationnelle

- **Principe** (Transit, PLDI 2013 [M] ; décrit par EUSolver [V]) : énumérer par taille croissante ; deux termes qui donnent les mêmes valeurs sur tous les points connus sont équivalents, seul le premier est gardé ; un terme juste sur tous les points va au vérificateur ; un contre-exemple devient un point ; on recommence. Le premier trouvé est le plus petit (théorème 1 d'EUSolver). Limite : temps exponentiel en taille.
- **Probe** [V, OOPSLA 2020]. Banque de programmes ; niveaux de taille, puis de coût ; coût d'une production = −log₂ p arrondi. Exemples de l'article : l'équivalence observationnelle ramène la banque de hauteur 1 de 80 à 15 programmes ; avec des niveaux de hauteur, la banque compte environ 30 millions de programmes à hauteur 3, alors que des niveaux de taille atteignent la solution de taille 10 après environ 2 048 programmes. Apprentissage « juste à temps » : les solutions partielles (justes sur une partie des exemples) relèvent la probabilité de leurs productions, puis la recherche repart. 140 problèmes en 10 minutes : Probe 91, ascendant simple 44, EuPhony 50, CVC4 107 ; vecteurs de bits : Probe 21 sur 27 (5 s en moyenne), CVC4 13.
- **LENS** [V, ASPLOS 2016]. (a) **Raffinement sélectif** : quand un point s'ajoute, on ne reconstruit pas toutes les classes ; le graphe du point suivant ne porte que sur les programmes qui passent les précédents. (b) **Recherche bidirectionnelle**, en avant depuis l'entrée et en arrière depuis la sortie. (c) **Largeur réduite à 4 bits** pendant la recherche, constantes projetées puis rétablies avant la vérification exacte. (d) Fenêtres avec contexte. (e) Coopération avec une recherche stochastique et une symbolique. Résultats : de 11 à 20 problèmes résolus sur 22, temps divisé par 11 en moyenne ; sans LENS l'énumératif ne dépassait pas 3 instructions ARM en une heure, avec LENS 5, et 16 avec les fenêtres en 10 minutes. Débits cités : STOKE environ 10^6 candidats par seconde en natif ; leur recherche stochastique sur émulateur environ 20 000.
- **cvc4sy** [V, CAV 2019]. Trois énumérations : « intelligente » (par contraintes, avec des clauses de symétrie tirées de la réécriture de théorie et généralisées structurellement), « rapide » (ascendante, dédoublonnage par forme réécrite), hybride (termes sans variables, puis concrétisés). Toutes reposent sur l'unicité des sous-termes à réécriture près.

**Pour VIper** [I]. C'est l'algorithme de base. La « réécriture de théorie » de cvc4sy est remplacée chez nous par l'observation sur des points, qui ne demande que les interprètes existants ; la largeur réduite a un analogue flottant (petits formats), à n'utiliser que comme filtre.

### 2.6 Diviser pour régner : EUSolver

[V, TACAS 2017]

- Énumère séparément des **termes**, chacun juste sur une partie des points, et des **prédicats** qui séparent ces parties ; un arbre de décision (ID3, gain d'information) les combine en expression conditionnelle ; vérification branche par branche ; une extension « à tout moment » continue pour trouver plus compact.
- SyGuS-Comp 2016 : premier en catégorie générale et en programmation par exemples (787 problèmes sur 852, aucun autre au-delà de 39), deuxième en arithmétique linéaire.

**Pour VIper** [I]. Toutes les gardes du produit legacy ont la forme `select(prédicat, +0, fmul(a, b))`. Comptée en nœuds sans partage, `minabs` (`select(fcmp oeq (fmin |a| |b|) 0, 0, fmul a b)`) en fait 12 : hors de portée d'une énumération exhaustive simple. Avec la division en cas, il suffit d'énumérer des termes de taille au plus 3 (`fmul(a, b)`, `+0`) et des prédicats de taille au plus 7 (`fcmp oeq (fmin |a| |b|) 0`, `or (fcmp oeq a 0) (fcmp oeq b 0)`). Même schéma pour les raccourcis sous faits, les minimums de zéros signés, les conversions saturées.

### 2.7 Les variantes de CEGIS

| Variante | Ce que fait le solveur | Source | Pour VIper [I] |
|---|---|---|---|
| CEGIS « complet » (Gulwani, Brahma) | synthèse de tout le programme sur les points, puis vérification | [V] Brahma, Souper | non : quadratique, une solution par appel |
| CEGIS énumératif avec OE (Transit, esolver) | vérification seulement ; la synthèse est l'énumération | [M] Transit ; [V] EUSolver | **oui**, base du moteur |
| CEGIS de constantes (Souper) | constantes symboliques d'un candidat concret, 30 essais | [V] code | oui, pour les masques entiers |
| ∃∀ direct (Minotaur) | une question quantifiée par candidat ; z3 4.12.4 ; 1 min par question, 5 min par coupe | [V] | bitvecteurs seulement ; jamais en flottant |
| CEGIS(T) | les constantes sont confiées à un solveur de théorie (élimination de Fourier-Motzkin, ou satisfiabilité du premier ordre) | [S] | inutile tant que les constantes sont des masques |
| CEGIS par voies (Hydride) | contraintes sur quelques voies d'un vecteur réduit, remise à l'échelle et nouvelle vérification | [V] | sans objet (VIper raisonne par lane) ; l'idée de réduire puis revérifier, oui |
| CEGIS itératif sur multiensembles (Selgen) | CEGIS par multiensemble de composants, de taille croissante, en excluant les solutions trouvées | [V] | non comme moteur ; référence de complétude |
| CEGIS de préconditions (Hydra) | un exemple positif et jusqu'à trois négatifs fournis par le solveur | [V] | **oui**, pour les faits (section 3.3) |
| Instanciation de quantificateurs dans le solveur (cvc4, « single invocation ») | toute la synthèse dans le solveur | [M] | indisponible (pas de cvc5) |

### 2.8 STOKE et la recherche stochastique, compléments

L'annexe d'autoréglage décrit STOKE (coût, MCMC, validation). Compléments :

- version flottante à précision réglable (PLDI 2014) [S] : l'erreur maximale y est *estimée* par recherche stochastique, faute de vérification formelle praticable ;
- correction conditionnelle (OOPSLA 2015) [S] : réécritures justes sous des préconditions sur les entrées, obtenues en combinant interprétation abstraite, procédures de décision et tests ;
- distribution de propositions apprise (Bunel et al., ICLR 2017) [S] : conditionnée par le programme d'entrée, meilleure que les mouvements uniformes de STOKE, y compris sur *Hacker's Delight*.

**Pour VIper** [I]. La force de STOKE (programmes longs, 10^6 évaluations natives par seconde) ne sert pas : nos cibles sont courtes et nos évaluations passent par un interprète. Elle reste la seule méthode pour l'*inexact* mesuré (modes `fast`, `guarded`), qui n'est pas l'objet de ce moteur.

### 2.9 Minotaur, compléments

[V, arXiv v3] Coupes sans boucle par recherche bornée en profondeur (B = 4), mémoire par MemorySSA, conditions de branchement extraites ; candidats partiellement symboliques (instructions concrètes, constantes symboliques), trous remplis récursivement, 165 intrinsèques SIMD x86 ; élagage par coût TTI et variantes commutatives seulement, **aucun test sur entrées concrètes** ; ordre par coût TTI croissant ; constantes par ∃∀ dans z3 4.12.4 (la substitution par Yices n'a pas fait mieux) ; vérification par Alive2, 1 min par question, 5 min par coupe ; coût final après abaissement en micro-opérations LLVM-MCA ; Redis ; flottants pris en charge (littéraux flottants synthétisés, cas des NaN et des zéros signés). Sur libYUV, 148 programmes ralentis, 72 inchangés, 2 312 accélérés sur Intel (188, 85, 2 259 sur AMD), ce que les auteurs attribuent à l'évaluation isolée des réécritures.

**Pour VIper** [I]. Sans filtre concret, tout candidat coûte une question au solveur : supportable avec Alive2 dans le processus, pas avec un sous-processus. Et la mise en garde sur l'évaluation isolée vaut double chez nous.

### 2.10 Hydra : préconditions et généralisation

[V, OOPSLA 2024]

- **Préconditions sur constantes symboliques** : énumération (constantes, opérateurs, sous-expressions du côté gauche), plus rapide que leur moteur inductif et qui trouve plus tôt les plus faibles ; filtre par un exemple positif (l'optimisation d'origine) et des négatifs (contre-exemples du solveur ; au-delà de trois, rendement décroissant) ; vérification par le solveur ; classement et disjonction des survivants.
- **Préconditions de flot de données** (bits connus, bits demandés, intervalles, puissance de deux, non nul, signe) : sous-expressions remplacées par des faits, puis **affaiblies** : bit à bit (au plus n appels au solveur pour une valeur de n bits ; le treillis garantit une plus faible unique), recherche dichotomique pour les intervalles (domaine d'LLVM non treillis : plus faible localement seulement).
- **Largeur** : généralisation à 4 bits, puis preuve d'indépendance de largeur.
- 75 % des optimisations non généralisées publiées par les développeurs d'LLVM sont généralisées ; toutes vérifiées ; traduites en C++ pour une passe LLVM.
- Alive-Infer (PLDI 2017) [S, cité par Hydra] : préconditions par données, la plus faible étant celle qui accepte le plus d'exemples positifs.

**Pour VIper** [I]. Le vocabulaire de faits de VIper (`Fact` de `rules.rs`, faits à bornes de `proofs.rs`) est un treillis du même genre : l'affaiblissement d'Hydra s'applique tel quel, avec peu d'appels au solveur.

### 2.11 Hydride et MISAAL : sémantique d'ISA et règles hors ligne

- **Hydride** [V, ASPLOS 2024]. Sémantique de x86, HVX et ARM tirée du pseudocode des constructeurs (analyseurs Python, sémantique en Rosette, éprouvée par fuzzing contre les builtins C ; pseudocodes corrigés à la main là où ils étaient ambigus). Classes de similarité (instructions égales à paramètres près, prouvé par SMT) : 136 classes pour 2 029 instructions x86, 177 pour 1 221 ARM, 115 pour 307 HVX, 397 pour les 3 557 réunies. Synthèse **en ligne** par CEGIS dans Rosette sur des fenêtres de profondeur bornée ; coût = somme des latences ; grammaire élaguée par expression (les 3 ou 4 meilleures opérations de chaque classe) ; contraintes sur une partie des voies, vecteurs réduits puis remis à l'échelle et revérifiés ; cache de mémoïsation (une table de hachage en Racket, dont les consultations coûtent jusqu'à 5,5 à 60 min sur les plus gros cas). Entiers seulement. Sans l'heuristique de score, la synthèse des produits scalaires dépasse le délai de 4 h ; MISAAL rapporte des compilations Hydride de plus de 5 h pour une application.
- **MISAAL** [V, PLDI 2025]. Déplace la synthèse **hors ligne**. Énumère sur les classes de Hydride (profondeur 2 sur x86 : 3·10^12 termes avec les instructions, 2,9·10^8 avec les classes ; profondeur 3 : plus de 10^32) ; élague par **ensembles de pertinence**, eux-mêmes obtenus par synthèse sur une seule voie (une instruction est pertinente pour une cible si un programme d'un petit DSL qui la contient réalise la cible) ; dérive les permutations nécessaires de la sémantique (11 fois moins de motifs de permutation) ; abstrait les règles concrètes en règles paramétrées et vérifiées (environ 2 200 règles, 19 fois moins). En ligne, egglog : opérations Halide au coût 10 000, AutoLLVM au coût 1, rafales de 5 itérations jusqu'à une extraction entièrement en AutoLLVM, puis une seconde saturation pour légaliser les permutations. Compilation divisée par 16 (x86), 9 (HVX), 10 (ARM) en moyenne géométrique contre Hydride, jusqu'à 224 ; jusqu'à 15 Go de mémoire sur certains noyaux.
- **Pitchfork** (Root et al., ASPLOS 2023) [S, cité par MISAAL] : règles synthétisées hors ligne avec Rake, appliquées à la compilation par un réécrivain léger ; compilations de quelques secondes ; partiellement intégré à Halide.

**Pour VIper** [I]. (a) Tirer la sémantique d'une table, c'est déjà ce que fait `vir/table.rs`. (b) La leçon commune de MISAAL et de Pitchfork : synthèse hors ligne, application en ligne légère. (c) Chez MISAAL, egglog en ligne n'optimise pas : il *abaisse*, avec des coûts artificiels. VIper a déjà son abaissement.

### 2.12 Le système de réécriture de Halide

[V, OOPSLA 2020] Règles à gardes (prédicats évalués à la compilation). Chaque règle vérifiée par z3 : 123 règles en délai ou inconnues, presque toutes à cause de la division et du modulo ; 141 règles prouvées à la main en Coq après échec de z3 ; 5 règles fausses et 8 qui pouvaient boucler. Un **ordre de réduction** garantit la terminaison. Nouvelles règles synthétisées à partir des expressions que le système ne savait pas prouver, souvent avec des gardes. Les auteurs gardent un réécrivain déterministe plutôt qu'appeler z3 à la compilation : déterminisme, temps prévisible.

**Pour VIper** [I]. Si des règles s'appliquent un jour en chaîne sur le DXIL (et non une fois à l'abaissement), chacune doit décroître un ordre déclaré, contrôlé à l'admission dans le registre.

### 2.13 Saturation d'égalités quand l'aval réoptimise

L'annexe d'autoréglage (§4) a établi le cas de Cranelift (extraction sans partage, 1,13 nœud par classe, la représentation à plusieurs valeurs ne pèse presque rien). Ajouts :

- MISAAL utilise egglog en ligne comme moteur d'**abaissement**, coût réglé par des poids artificiels ; la qualité vient des règles synthétisées hors ligne [V].
- DialEgg (CGO 2025) [S] : traduction MLIR ↔ egglog, saturation guidée par un coût ; aucun chiffre trouvé sur l'effet après LLVM [NV].

**Quand un e-graph aide un traducteur réoptimisé en aval** [I] : (1) hors ligne, pour inférer des règles (Ruler, Isaria, MISAAL) ; (2) hors ligne, pour fusionner des candidats que l'équivalence observationnelle ne sépare pas encore et éviter des questions au solveur ; (3) en ligne seulement si l'aval ne sait pas faire la réécriture **et** si un coût local prédit l'aval. Chez VIper la première moitié est vraie (le pilote ne replie pas nos gardes), la seconde fausse (le coût DXIL ne prédit pas l'ISA). Conclusion inchangée : pas d'e-graph dans le traducteur.

### 2.14 Programmation par contraintes : Unison

[S, arXiv 1804.02452] Allocation de registres et ordonnancement intégrés, en programmation par contraintes ; fonctions jusqu'à 1 000 instructions ; optimal jusqu'à 647 dans le temps imparti ; accélération estimée moyenne de 1 % à 9,3 % selon l'architecture (Hexagon, ARM, MIPS), utilisé dans l'industrie, intégré à LLVM.

**Pour VIper** [I]. Allocation et ordonnancement appartiennent au pilote : rien à construire. Les contraintes ne reviendraient que pour choisir des formes par site quand elles interagissent (étage S de l'autoréglage) ; une énumération suffit tant que les interactions sont rares.

### 2.15 Guidage appris

- Probe (2.5) apprend pendant la recherche ; EuPhony (PLDI 2018) apprend une grammaire probabiliste sur des solutions passées [M] ; Bunel et al. (2.8) apprennent les propositions de STOKE [S].
- **LPO** [S, arXiv 2508.16125] : un LLM propose une forme moins chère, un vérificateur la juge et renvoie l'échec comme indication ; 22 des 25 optimisations manquées déjà signalées, contre 15 pour Souper et 3 pour Minotaur ; 62 nouvelles en onze mois, 28 confirmées, 13 corrigées dans LLVM.

**Pour VIper** [I]. Un a priori appris suppose un corpus de solutions : seule la forme de Probe (apprise en cours de recherche) a un sens tôt. Un LLM est un *générateur* de plus devant le même vérificateur ; il ne remplace ni l'énumération, qui donne toutes les formes minimales, ni la preuve.

### 2.16 GPU

- Aucun travail publié de super-optimisation ou de synthèse de peepholes pour une ISA de shaders (AMDGPU, RDNA, DXIL, SPIR-V) n'a été trouvé [NV] ; aucun résultat de Souper sur AMDGPU [NV].
- Proches : **Mirage** (OSDI 2025) [S], super-optimiseur de programmes tensoriels sur trois niveaux de la hiérarchie GPU, vérification **probabiliste** par tests sur des corps finis, valable pour un fragment restreint, jusqu'à 3,3× ; **Swizzle Inventor** (ASPLOS 2019) [S], synthèse des mouvements de données entre threads à partir d'esquisses, 1,5 à 3,2× sur des convolutions 2D ; **SIP** et **CuAsmRL** [S], ordonnancement de SASS par recherche stochastique ou apprentissage par renforcement ; **GEVO** [S], évolution de code GPU. Hydride et MISAAL visent des ISA SIMD de CPU et de DSP.
- Mesa `nir_opt_algebraic` [S ; détail dans `recherche-compilateurs.md` §2.1] : règles écrites à la main pour une IR de shaders, `~` marquant une opération inexacte, conditions par variable. Le format le plus proche du nôtre, et un réservoir de règles à faire redécouvrir.

**Pour VIper** [I]. Terrain vierge ; toutes les idées viennent des CPU et des DSP.

### 2.17 Les flottants dans la synthèse

Rappels ailleurs : Alive-FP et Alive2 (`recherche-compilateurs.md` §4), encodage du produit legacy et de `fma` (§10), modèle de l'hôte (`preuves-smt.md` §2). Ce que la synthèse ajoute [I sauf mention] :

1. **Égalité d'observation typée.** Sortie entière : les bits. Sortie flottante : l'égalité flottante (tous les NaN égaux, +0 ≠ −0), comme en `preuves-smt.md` §2.3 ; l'empreinte d'un terme flottant canonicalise ses NaN avant hachage.
2. **Profils d'hôte dans les observations.** Un point est un couple (entrée, profil). Profils concrets : dénormaux gardés ; vidés ; deux profils « adverses » (comparaisons, minimums et maximums qui vident tandis que l'arithmétique garde, et l'inverse, comme `Tests`) ; `FMad` non fusionné. Le mode `any`, libre par opération, n'est pas énumérable : il reste au solveur. Deux termes égaux sur tous les couples sont fusionnés.
3. **Points.** Les 20 valeurs spéciales de `rules.rs` donnent 400 paires et 8 000 triplets : trop pour une empreinte ; on fixe une sélection de 32 à 64 points (les paires qui séparent le plus, à choisir sur le banc), plus des tirages et les contre-exemples. Les préconditions filtrent les points, comme Souper filtre par ses conditions de chemin [V].
4. **Vérification étagée**, déjà là : valeurs spéciales, puis opérations non interprétées, puis question entière. Sans étages, une réfutation triviale (1,0 × −0) a pris 16 s [D].
5. **Petits formats.** La théorie FPA accepte des formats quelconques : énumérer et tester exhaustivement sur un flottant de 8 bits (65 536 paires) comme filtre, puis prouver en binary32, à la manière d'Optgen (8 → 32 bits) et de LENS (4 bits). Les seuils d'arrondi, de dépassement et de dénormal ne se transposent pas toujours : jamais une preuve.
6. **Pas de question ∃∀ en flottant.** Constantes flottantes prises dans un réservoir (±0, ±1, ±2, 0,5, plus grand fini, plus petit normal, infinis, NaN silencieux, constantes de la spécification) ; masques entiers synthétisables par CEGIS en bitvecteurs.
7. **Les libertés comme quantificateur universel de la cible.** Un candidat est juste s'il l'est pour *tout* choix de l'hôte ; nié, cela donne une question sans quantificateur où les choix sont des variables libres (`recherche-compilateurs.md` §4). Une forme juste sous plus de libertés est plus robuste : c'est une dimension de classement (3.5).

## 3. Réponses pour VIper

### 3.1 (1) L'algorithme à construire en premier

**Choix.** Une énumération ascendante, typée, ordonnée par coût, avec équivalence observationnelle sur un ensemble de points qui grossit par contre-exemples, sur un alphabet d'opérations DXIL ; vérification et contre-exemples par z3. Puis, pour les flottants, la division en cas d'EUSolver.

| Option | Pour | Contre | Verdict [I] |
|---|---|---|---|
| Ascendante typée + OE + CEGIS (Transit, esolver, Probe) | réutilise `interp` et les encodages SMT ; solveur rare ; **toutes** les formes minimales ; simple à tester | exponentielle en taille | **à construire d'abord** |
| + division en cas (EUSolver) | atteint les gardes en `select` de 12 nœuds et plus | arbre de décision à écrire | **avec les flottants** |
| Descendante, trous et constantes symboliques, élagage par flot (Souper) | constantes de 32 bits, réutilisation du côté gauche | domaines abstraits flottants à écrire ; plus de questions au solveur | plus tard, pour les masques si le réservoir ne suffit pas |
| CEGIS par composants (Brahma, Selgen) | le solveur fait la recherche | quadratique, une solution par appel, des jours | banc seulement |
| MCMC (STOKE) | programmes longs | cibles courtes, pas d'évaluation native, aucune complétude | non |
| Inférence de règles par e-graph (Ruler, Enumo) | ensembles compacts | cherche des égalités générales, pas des formes que le pilote compile mieux | après X2, si un terrain apparaît |
| SyGuS par le solveur | — | z3 n'a pas de SyGuS ; ∃∀ | non |
| LLM générateur | formes inattendues | non exhaustif, dépendance externe | générateur optionnel, plus tard |

**Pourquoi.** (a) La sémantique déclarative fournit gratuitement les deux choses dont l'algorithme a besoin : évaluer (`interp::un`, `bin`, `tri`, `holds`) et encoder (`smt_expr`, `smt_fp`). (b) Avec un solveur à 10–500 ms la question, la recherche doit être presque sans solveur ; l'OE la rend telle. (c) Les cibles sont courtes. (d) Il faut toutes les formes minimales, puisque seul le pilote les départage ; une énumération par coût les donne dans l'ordre, un CEGIS par composants une à une. (e) Souper a déjà fait le chemin inverse : du CEGIS complet vers l'énumération.

**Entiers d'abord.** La théorie des bitvecteurs est rapide dans z3, l'égalité est exacte, et des bancs à solutions connues existent (3.6). Le moteur se valide là avant de payer le prix des flottants.

**Architecture** [I] :

1. **Spécification** : un `Expr` de `vir` (console), ses opérandes typés (f32, i32, u32, booléen ; étendue `Lane`, `Wave` ou `Draw`), ses faits, une instanciation (`Mode` console, `Profile` hôte).
2. **Grammaire cible** : un `enum` des opérations que l'émetteur sait produire : LLVM 3.7 (`add`, `sub`, `mul`, `and`, `or`, `xor`, `shl`, `lshr`, `ashr`, `icmp`, `select`, `zext`, `sext`, `trunc`, `bitcast`, `fadd`, `fsub`, `fmul`, `fcmp`) et `dx.op` (`FAbs`, `FMin`, `FMax`, `UMin`, `UMax`, `IMin`, `IMax`, `FMad`, `Saturate`, et les opérations de bits ; liste exacte [M] à relever dans l'émetteur). Chaque opération porte un type, un coût local, une sémantique concrète (le nouvel évaluateur d'hôte) et son encodage SMT (`smt_fp::Host`), les deux recoupés comme le sont déjà les 75 primitives.
3. **Points** : sélection fixe de valeurs spéciales, tirages, contre-exemples, chacun sous les profils de 2.17.
4. **Banque** par niveaux de coût entiers : un terme = (opération, enfants, vecteur de sorties, empreinte de 128 bits, vecteur de coût). Un terme neuf = une opération appliquée élément par élément aux vecteurs de ses enfants : pas de parcours d'arbre. Dédoublonné par empreinte, en gardant jusqu'à K représentants par classe s'ils sont non dominés en coût (Pareto par classe, 3.5). Le dernier niveau n'est pas stocké, seulement comparé à la cible.
5. **Test** : un terme dont le vecteur égale celui de la spécification est candidat ; vérification étagée ; `Refuted` → nouveau point, raffinement sélectif (LENS) ou redémarrage si la banque est petite ; `Unknown` → candidat gardé avec sa raison ; `Proved` → solution. On continue jusqu'à la borne de coût.
6. **Division en cas** : si aucun terme sous la borne ne couvre tous les points, couvertures partielles + prédicats booléens énumérés + arbre de décision → `select`, vérifié en entier.
7. **Sortie** : des entrées de registre (3.4), solutions, contre-exemples et inconnus compris.

```text
synth(spec, grammar, bound):
  pts := special_points ∪ random_points ; target := console(spec, pts × profiles)
  loop
    for cost in 1..=bound:
      for t in new_terms(bank, cost):          # typés, canoniques, constantes du réservoir
        v := host(t, pts × profiles)
        if v == target: candidates.push(t)
        elif cost < bound and not bank.seen(fingerprint(v)): bank.add(t, v)
    for t in candidates by cost:
      match z3.verify_staged(spec, t, instantiation):
        Refuted(x) => pts.add(x); refine(bank, x); continue loop
        Proved     => solutions.add(t)
        Unknown(r) => unknowns.add(t, r)
    if solutions.empty() and spec is select-shaped: divide_and_conquer(...)
    return (solutions, unknowns, refutations)
```

**Extension aux flottants** [I] :

- mêmes mécanismes, observations de 2.17 ;
- vérification sous **chaque** instanciation utile (console gardée ou vidée, test de zéro avant ou après ; hôte gardé, vidé, uniforme, par opération, `Tests`) : la matrice de `preuves-smt.md` §4, produite pour chaque solution, devient le champ « verdicts » de la règle ;
- **produit legacy** : division en cas sur la spécification `LegacyMul(a, b)` ; la redécouverte de `or` et de `minabs` est le premier critère d'acceptation. Exemple d'hypothèse que le moteur doit trancher, **non prouvée ici** : sous le MODE du titre (dénormaux vidés, C3) et le test de zéro après la mise à zéro (C2), un test entier sur le champ d'exposant (`(bits(a) & 0x7F800000) == 0`, de même pour `b`) traite un dénormal comme un zéro, comme la console, **quel que soit** le traitement des dénormaux par les comparaisons de l'hôte ; il échapperait alors aux contre-exemples de la colonne `Tests` qui réfutent `minabs` et `or` (`preuves-smt.md` §4, sonde S1), au prix d'opérations entières de plus, et serait faux sous le MODE de `spec.rs` (dénormaux gardés). C'est exactement le genre de compromis coût contre robustesse que le registre doit porter ;
- **`fma`/`fmac`** : la forme par défaut `fmad` est inexacte sur la carte du propriétaire (non fusionnée, mesuré) ; une forme exacte sans `fma` simple précision en DXIL est chère. Le moteur doit chercher (a) les **préconditions** sous lesquelles produit puis somme est exact, et (b) la forme exacte la moins chère ailleurs. Hypothèses à soumettre, **non prouvées ici** : `fma(a, b, −0) = fmul(a, b)` sans précondition (au NaN près) ; `fma(2^k, x, c) = fadd(fmul(2^k, x), c)` pour k ≥ 0 si |x| ≤ MAX·2^−k (le produit est exact) ; pour k < 0, seulement si x est normal et le produit ne passe pas sous le plus petit normal ; `fma(a, b, c)` par la double précision (`fptrunc` d'un `Fma` en double), où la double rondeur est la question, et le débit du f64 sur RDNA 2 le coût [M]. La forme `v_fma_f32 v, x, 2.0, -1.0` (décodage d'une normale) fait de la deuxième une candidate sérieuse, à compter dans le dump.

**Séquences de plusieurs instructions** [I] :

- une spécification est une **tranche de DAG** récoltée : racines = valeurs vivantes en sortie (une ou plusieurs), feuilles = opérandes externes, faits aux feuilles, profondeur 2 à 4 ; plusieurs racines : observation = concaténation des sorties ;
- le candidat peut réutiliser les valeurs internes que le programme garde de toute façon (comme Souper), mais leur durée de vie entre dans le coût (temporaires vivants) ;
- exemple : plusieurs produits legacy d'un même facteur `a`. La garde `or` teste chaque facteur séparément, ses tests sont partageables (le pilote les factorise probablement, RGA le dira) ; `minabs` mêle les deux facteurs et ne partage rien. Le meilleur choix dépend du voisinage : un argument pour synthétiser sur des tranches et non sur des instructions isolées ;
- récolte : tranches canonicalisées (opérandes renommés dans l'ordre d'apparition, commutatifs ordonnés, constantes abstraites en classes : spéciales, puissances de deux, autres), hachées, comptées et pondérées par T_i quand il est connu (Bansal et Aiken, Souper) ;
- taille : 6 à 8 opérations DXIL par sortie au plus.

**Règles à préconditions** [I], à la manière d'Hydra :

1. un candidat réfuté par la seule partie des points qui viole un fait candidat devient « candidat sous condition » ;
2. préconditions énumérées **dans le vocabulaire de faits que le traducteur sait établir** (les `Fact` de `rules.rs`, les faits à bornes de `proofs.rs`, et ce qu'on y ajoutera : constante puissance de deux, constante normale, borne d'exposant, classe d'uniformité) ; jamais un prédicat arbitraire ;
3. filtre : un exemple positif au moins (un site récolté où le fait tient), des négatifs (les contre-exemples, trois suffisent selon Hydra) ;
4. vérification de P ⇒ (spec = candidat) sous chaque instanciation ;
5. affaiblissement sur le treillis (bornes élargies par dichotomie, faits retirés un à un) ;
6. décompte des sites du dump où la précondition est établie : une règle sans site ne vaut rien.

### 3.2 (2) Réduire l'espace : classement, effet attendu, échelle

Classement par effet attendu sur notre problème [I, appuyé sur les sources citées] :

| # | Technique | Mécanisme | Effet attendu | Coût de mise en œuvre |
|---|---|---|---|---|
| 1 | Équivalence observationnelle sur points croissants | une classe par vecteur de sorties ; contre-exemples → points | ordres de grandeur ; c'est ce qui rend l'énumération praticable (Probe : banque de hauteur 1 de 80 à 15 ; Bansal-Aiken : empreinte sur 2 vecteurs suffit à indexer) | faible : interprètes existants |
| 2 | Typage | grammaire typée (f32, i32, booléen), `bitcast` explicite | facteur constant élevé à chaque niveau ; supprime les termes mal formés (Selgen exclut les connexions mal typées) | faible |
| 3 | Ordre de coût | niveaux de coût entiers ; borne = coût de la forme actuelle | la première solution est la moins chère ; tout ce qui coûte plus que l'existant est coupé (Souper) | faible |
| 4 | Division en cas | termes et prédicats séparés, arbre de décision | rend atteignables les gardes de 12 à 15 nœuds en n'énumérant que jusqu'à 3 et 7 | moyen |
| 5 | Constantes | réservoir typé ; CEGIS de constantes pour les masques entiers | évite 2^32 par constante ; décisif en flottant, où l'∃∀ est exclu | faible (réservoir), moyen (CEGIS) |
| 6 | Canonicalisation, symétries | commutatifs ordonnés, pas d'opération sur constantes seules, pas de `x - x`, pas de `select` à bras égaux, idempotences | 2 à 10× par niveau, avant toute évaluation ; ce qui reste est rattrapé par l'OE | faible ; règles trouvées en passant le moteur sur ses propres candidats (Souper) |
| 7 | Réutilisation | banque ascendante : chaque sous-terme évalué une fois | inhérente à l'ascendant ; pour les séquences, valeurs du côté gauche gratuites | nulle |
| 8 | Raffinement incrémental | n'invalider que les classes touchées par un nouveau point | ÷11 en moyenne chez LENS (avec la recherche bidirectionnelle) | moyen |
| 9 | Cache | spécifications canoniques → résultats, échecs compris (Souper) ; registre | décisif sur les passages répétés : Minotaur, SPEC à froid 2 337 min, à chaud 3 min | faible |
| 10 | Parallélisme | une spécification par cœur ; à l'intérieur, partage par opération racine | linéaire jusqu'au nombre de cœurs | faible |
| 11 | Format réduit | énumérer et filtrer à 8 bits, prouver à 32 | gros gain de filtrage (Optgen, LENS, Hydra) ; risque de fausses fusions | moyen |
| 12 | Élagage par flot de données | faits abstraits sur candidats à trous | ×2,32 chez Souper, mais pour un énumérateur descendant à trous ; moindre en ascendant | élevé (domaines flottants à écrire) |
| 13 | A priori appris | coûts de productions appris (Probe) | modeste ; utile quand le corpus de solutions existe | moyen |

Échelle estimée [I sauf mention ; à relever par X1] :

| Grandeur | Valeur | Base |
|---|---|---|
| Coût d'un terme neuf | une primitive sur N points × P profils (N = 32 à 64, P = 2 à 4), soit 64 à 256 primitives : 0,1 à 1 µs | primitives d'`interp` en Rust |
| Débit d'énumération | 10^6 à 10^7 termes neufs par seconde et par cœur | repères : Bansal-Aiken 5·10^5/s en natif (2006) [V] ; STOKE environ 10^6/s en natif [V, cité par LENS] ; LENS sur émulateur 2·10^4/s [V] |
| Mémoire | 256 o à 1 Kio par terme gardé ; 10^7 termes = 3 à 10 Go | — |
| Taille exhaustive (2 opérandes, environ 25 opérations, 12 constantes) | décompte grossier des niveaux : environ 10^3 termes à 3 nœuds, 10^6 à 5, 10^7 à 6, 2·10^8 à 7, quelques 10^9 à 8 ; donc 6 à 7 nœuds en secondes à minutes, 8 en heures sur quelques cœurs | — |
| Avec division en cas | termes jusqu'à 3 à 5 nœuds, prédicats jusqu'à 7 à 9 : solutions de 12 à 15 nœuds | — |
| Question z3 | 10 à 500 ms typiques ; jusqu'au délai de 20 s pour des produits flottants sans aides | [D] mesuré sur le Mac |
| Lancement d'un processus z3 | non mesuré (aucun binaire lancé) ; estimé 5 à 30 ms | — |
| Questions par spécification | 2 à 14 itérations CEGIS [V, Brahma] ; plus une par solution gardée et par instanciation (4 à 6) | — |
| Débit de vérification | 2 à 50 questions par seconde et par cœur | — |
| Spécifications par jour, 8 cœurs | entières 10^3 à 10^4 ; flottantes 10^2 à 10^3 | — |
| Profondeur atteinte dans la littérature | Souper : 2 instructions nouvelles en pratique [V] ; Bansal-Aiken : 3 [V] ; LENS : 5 instructions ARM, 16 avec fenêtres [V] ; Brahma : 16 lignes avec composants donnés, 46 min [V] ; Selgen : motifs de plusieurs opérations en jours [V] | — |

Deux leviers sur le solveur, tous deux déjà amorcés dans VIper : le filtre par valeurs spéciales et l'abstraction par fonctions non interprétées (`preuves-smt.md` §1). Un troisième est à essayer : un processus z3 **persistant** par fil, nourri par l'entrée standard (`-in` existe [V, page de manuel] ; `push`/`pop` aussi [V, guide de z3] ; leur usage combiné dans une boucle CEGIS est à éprouver [I]), avec `(reset)` entre spécifications pour ne pas propager d'état.

### 3.3 (3) Préconditions satisfiables et résultats « inconnus »

Quatre questions pour toute règle à préconditions [I, d'après Alive2, Hydra et la pratique de `preuves-smt.md` §3] :

1. **Satisfiable seule.** P a-t-il un modèle ? Sinon la règle est vraie par vacuité : `OutOfDomain`. C'est la question d'applicabilité déjà posée pour les 22 règles.
2. **Témoin réel.** P tient-il sur au moins un site récolté, d'après les faits que le traducteur y établit ? Sinon la règle n'est jamais appliquée : on la garde, marquée « sans site ».
3. **Suffisante.** P ⇒ (spec = candidat) sous chaque instanciation : la matrice des verdicts.
4. **La plus faible** dans le vocabulaire : affaiblissement par treillis (2.10) ; on stocke la plus faible trouvée et le nombre d'appels qu'elle a coûté.

Et deux conditions d'admission :

- **le fait doit être établissable** par le traducteur : il appartient au vocabulaire des faits, et un producteur de faits existe pour lui ;
- **le transfert qui le produit doit être prouvé** : aujourd'hui `Fact::add`, `mul` et `max_min` ne le sont pas (`preuves-smt.md` §15). Une règle qui dépend d'un transfert non prouvé est au mieux « testée », jamais « prouvée ».

**« Inconnu »** :

- quatre verdicts, comme aujourd'hui : prouvé, réfuté (avec contre-exemple rejoué dans les deux interprètes), inconnu (raison : délai, `unknown`, erreur), hors domaine ;
- un inconnu est **stocké**, jamais promu, jamais traité comme un succès ; il garde le script SMT (empreinte) pour être rejoué ;
- échelle de relance : délai plus long ; étages (valeurs spéciales, fonctions non interprétées) ; scission par cas (signe, classe de l'opérande) ; format réduit pour chercher un contre-exemple ; en dernier, une preuve écrite à la main, comme les 141 règles de Halide en Coq ;
- une règle inconnue peut vivre dans une étude opt-in marquée « testée, non prouvée », exactement comme les modes inexacts ; jamais en défaut ;
- avec un seul solveur, pas de vote : chaque contre-exemple est rejoué dans les interprètes, et une preuve n'engage que le modèle (`preuves-smt.md` le dit déjà ; Alive2 a trouvé six bogues dans z3 et Souper un faux résultat venu de z3, `recherche-autotuning.md` §5).

### 3.4 (4) Le registre de règles

**Une entrée par règle** [I] :

| Champ | Contenu |
|---|---|
| `id` | empreinte BLAKE3 de la forme canonique (source, cible, préconditions, version de la sémantique) |
| `name`, `family` | nom lisible ; famille (`legacy-mul`, `fma`, `int-bits`...) pour l'activation et la mesure par groupes |
| `source` | motif `vir` (langage versionné), opérandes nommés, types (f32, i32, u32, booléen ; étendue) |
| `target` | motif DXIL (opérations de la grammaire), drapeaux d'émission (`precise`, rapides), constantes |
| `pre` | conjonction de faits du vocabulaire, par opérande ; vide si aucune |
| `assume` | hypothèses console (C1 à C4), MODE, profil d'hôte, et hypothèses non sémantiques utilisées pour le coût (« le pilote ne fusionne pas `FMad` », mesuré) |
| `verdicts` | matrice (MODE × profil) → prouvé, réfuté, inconnu, hors domaine ; version de z3, empreinte du script, durée |
| `cex` | contre-exemples par instanciation, rejoués dans `interp` et l'évaluateur d'hôte, avec leur classe (`preuves-smt.md` §11 : liberté de l'hôte, hypothèse console, défaut, inexact par conception) |
| `cost` | vecteurs par fidélité : local (estimé), F2 (RGA : VALU, SALU, VGPR, SGPR, par programme), F4 (temps par programme, campagne) ; empreinte du pilote et de RGA |
| `sites` | nombre de sites du dump où source et préconditions sont reconnues, poids Σ T_i |
| `provenance` | générateur (version, grammaire, graine), spécification récoltée (hash du programme, offset console), commit, date ; ou « écrite à la main » |
| `status` | `candidate` → `proved` → `measured-F2` → `opt-in` → `default` ; ou `refuted`, `unknown`, `retired` (avec raison) |
| `order` | pour une règle appliquée en chaîne : la mesure qu'elle décroît (2.12) |

Exemple (abrégé, valeurs illustratives tirées de `preuves-smt.md` §4) :

```json
{"id":"b3:9f2c…","name":"legacy-mul/minabs","family":"legacy-mul",
 "source":{"lang":"vir-1","expr":"(LegacyMul $a $b)","types":{"a":"f32/lane","b":"f32/lane"}},
 "target":{"lang":"dxil-1","expr":"(select (fcmp oeq (FMin (FAbs $a) (FAbs $b)) 0.0) 0.0 (fmul $a $b))"},
 "pre":[],
 "assume":{"console":["C1","C2"],"mode":"TITLE"},
 "verdicts":[{"mode":"TITLE","host":"flush","v":"proved","z3":"5.5.0","script":"b3:…","ms":140},
             {"mode":"TITLE","host":"tests-arith-flush","v":"refuted"}],
 "cex":[{"mode":"TITLE","host":"tests-arith-flush","a":"0x00000020","b":"0xBF800000",
         "console":"0x00000000","host":"0x80000000","class":"host-freedom:S1"}],
 "cost":{"local":{"valu":4,"salu":0,"slow":0,"live":1,"depth":3,"dxil":6}},
 "provenance":{"by":"hand: lower.rs legacy_mul"},"status":"default"}
```

**Stockage** [I] : un fichier JSON par ligne dans le dépôt (`rules/registry.jsonl`), en ajout seul comme le journal du laboratoire ; une entrée réécrite n'est jamais modifiée sur place : une nouvelle ligne la remplace, l'ancienne reste lisible.

**Chargement par le traducteur** [I] :

1. **Compilé, par défaut.** Une commande du laboratoire (`viper-lab rules emit`) engendre un fichier Rust (`emit/rules_generated.rs`) avec un filtre par famille et par statut : seules les règles prouvées sous les hypothèses de l'hôte actif. Le traducteur l'inclut par `include!`, comme `by_hash.rs` ; le fichier entre dans l'empreinte des sources (`src_hash.rs`), donc dans la clé du cache de shaders. Le code engendré est un `match` sur le motif console et un test des faits, appliqué **une fois, à l'abaissement** (c'est un choix de forme, pas une réécriture en chaîne : pas de question de terminaison).
2. **Chargé, pour le laboratoire seulement.** Une variable (`LARP_RULES_FILE`) lit un registre à l'exécution pour essayer des candidats sans recompiler ; refus de toute entrée non prouvée sous l'hôte actif ; l'empreinte du fichier entre dans la clé du cache.
3. **Priorité.** Plusieurs règles pour un même motif : la plus spécifique d'abord (préconditions les plus fortes), puis l'ordre déclaré, à la manière de `nir_opt_algebraic` ; un conflit non ordonné est refusé à la génération.

**Choix par programme** [I] : une famille de règles est une option du mécanisme par programme existant (`LARP_PROGRAM_OPTIONS`, `program-options.txt`) ; plus tard, la trace par site de l'autoréglage (étage S) choisit règle par règle. Le défaut d'une famille ne change qu'après une course F4 gagnée et confirmée (`recherche-autotuning.md` §6).

**Mesure** [I] :

- F0 : la règle change-t-elle le DXIL ? Sinon elle est inerte sur ce programme ;
- F2 : RGA sur les DXIL uniques des programmes chauds ; front de Pareto ; déduplication par ISA (une règle à l'ISA de la base est sans effet sur ce pilote : on l'enregistre comme telle) ;
- F4 : courses par **famille** et par groupe de programmes (l'effet d'une règle isolée est sous le bruit), plan croisé de l'annexe d'autoréglage ; résultats reversés dans `cost` ;
- invalidation : changement de pilote ou de RGA → coûts F2 et F4 marqués périmés, verdicts conservés ; changement de sémantique (`vir`, `smt_fp`) → verdicts à refaire.

### 3.5 (5) Coûts multi-métriques et ensembles de Pareto

**Le vecteur de coût local** [I] :

| Dimension | Estimation locale | Pourquoi |
|---|---|---|
| VALU | ISA prédite par opération DXIL, table calibrée une fois par RGA sur un harnais (modificateurs `abs`/`neg` gratuits ou non, `select` sur comparaison en `v_cndmask`, etc.) | le DXIL ne prédit pas l'ISA (mesuré) |
| SALU | idem | les opérations uniformes sont presque gratuites |
| Opérations lentes | f64, transcendantes, divisions | quelques-unes dominent tout le reste |
| Temporaires vivants | valeurs nouvelles qui doivent survivre jusqu'à leur dernier usage | les programmes chauds sont à 154–256 VGPR : un registre de plus peut faire perdre une wave |
| Profondeur | chemin critique en opérations | latence quand les waves manquent |
| DXIL | nombre d'opérations | départage seulement |
| Robustesse | libertés de l'hôte sous lesquelles la forme reste exacte | une forme exacte sous moins d'hypothèses vaut mieux à coût égal, et réduit ce que les sondes S1 à S4 doivent trancher |
| Applicabilité | sites où les préconditions sont établies, Σ T_i | une règle plus faible s'applique plus souvent |

**Le parcours** [I] :

1. **Dans l'énumérateur** : jusqu'à K représentants par classe observationnelle s'ils sont mutuellement non dominés (K = 4 suffit sans doute) ; sinon l'OE jetterait une forme équivalente mais moins chère pour le pilote.
2. **Par spécification** : toutes les solutions prouvées jusqu'à la borne, réduites au front de Pareto à ε près sur le vecteur local.
3. **F2** : RGA sur le harnais et sur les programmes chauds où la règle s'applique ; nouveau front sur le vecteur ISA (VALU, SALU, VGPR, waves, scratch) ; un critère dur rejette (scratch qui apparaît, waves perdues).
4. **F4** : courses entre deux à cinq finalistes par famille.

**Règles.** Pas de somme pondérée avant F2, dont les poids seraient arbitraires ; le reclassement de STOKE (reclasser au coût réel les candidats proches du meilleur) est le modèle. Un gain local n'est pas un gain de programme (Minotaur, libYUV : 148 programmes ralentis par des réécritures jugées isolément) : chaque décision par défaut se juge sur le programme entier, en F2 puis en F4.

### 3.6 (6) Bancs de validation

| Banc | Contenu | Solutions connues | Ce qu'il teste | Source |
|---|---|---|---|---|
| Brahma P1–P25 | 25 fonctions de *Hacker's Delight*, 2 à 16 lignes | oui, dans l'article (figure 4) | énumération entière, CEGIS, profondeur ; P1–P17 avec une bibliothèque de 12 composants | [V] |
| SyGuS-Comp « Hacker's Delight » | 44 problèmes tirés de 20 fonctions, grammaires d0 (opérations nécessaires seulement), d1, d5 (grammaire complète) | les fonctions du livre | effet de la taille de la grammaire ; comparaison aux solveurs de la compétition | [V, rapport 2015] ; dépôt `SyGuS-Org/benchmarks` [V] |
| SyGuS « ICFP » | 50 problèmes de 2013, spécifiés par exemples sur 64 bits | 1 seul résolu en 2015 | limite : à ne pas viser | [V] |
| Complétude à la Optgen | toutes les règles à 2 opérations jusqu'à un coût, à 8 puis 32 bits | l'ensemble complet par construction | le moteur n'en manque aucune | [V] méthode |
| VIper : redécouverte | les 22 règles de `rules.rs` (10 prouvées, 12 réfutées) ; `or` et `minabs` à partir de `LegacyMul` ; le raccourci par constante et ses faits ; les tests de `proofs.rs` comme préconditions les plus faibles | oui, verdicts dans `preuves-smt.md` §3–5 | flottants, division en cas, préconditions, matrice des instanciations | [D] |
| VIper : resynthèse des abaissements | les 33 entrées de la table traduites seules ; 28 prouvées, 4 réfutées par une liberté de l'hôte | les formes de `lower.rs` | sélection d'instructions complète, coût contre l'existant | [D] `preuves-smt.md` §8 |
| `nir_opt_algebraic` (Mesa) | règles de shaders écrites à la main, exactes ou marquées `~` | oui | règles d'une IR de shaders, exactitude | [S] |
| Alive-FP | 104 optimisations flottantes d'LLVM, 7 fausses | oui | le vérificateur flottant | [V via `recherche-compilateurs.md` §4] |

Les deux bancs propres à VIper sont les critères d'acceptation : un moteur qui ne retrouve pas `minabs` et `or`, ou qui ne reproduit pas les 12 réfutations, n'est pas fiable.

### 3.7 (7) Ce qu'il ne faut pas construire

| Ne pas construire | Raison |
|---|---|
| Un solveur SyGuS général | aucun besoin au-delà d'une grammaire fixe ; cvc4sy et EUSolver sont des années de travail |
| Le CEGIS par composants comme moteur | quadratique, une solution par appel ; Souper l'a abandonné ; Selgen y met des jours |
| La recherche MCMC (STOKE) | cibles courtes ; pas d'évaluation native ; aucune complétude |
| Un e-graph dans le traducteur | Cranelift, MISAAL et le coût aval (2.13) |
| De la synthèse à la traduction | coût imprévisible ; z3 absent des machines de jeu ; tout est hors ligne (MISAAL, Pitchfork) |
| Des questions ∃∀ en flottant | lentes ou inconnues ; réservoir de constantes à la place |
| Un modèle appris (guidage, coût) avant un corpus | aucune donnée ; Probe suffit s'il en faut un |
| De l'allocation ou de l'ordonnancement par contraintes (Unison) | le pilote décide |
| La généralisation en largeur d'Hydra | presque tout est en 32 bits ; seuls les cas 16 bits la justifieraient |
| La synthèse d'accès mémoire | Hydride, MISAAL et Selgen la limitent ou l'excluent ; nos gains sont arithmétiques |
| Un second solveur | interdit d'installer ; rejouer les contre-exemples dans deux interprètes en tient lieu |
| Un générateur LLM intégré | possible plus tard comme source de candidats ; pas avant que le vérificateur et le registre existent |

## 4. Premières expériences

| # | Expérience | Coût (estimé) | Validation | Critère de sortie |
|---|---|---|---|---|
| X0 | Évaluateur concret de l'hôte au niveau de l'opération DXIL, paramétré par profil | 1 à 2 j | Mac et CI : égal à `smt_fp` (questions d'égalité) et à `difftest/dxil.rs` sur les paires de valeurs spéciales et des tirages | zéro écart, comme les 49 460 tuples des primitives console |
| X1 | Énumérateur ascendant entier (banque, OE, coûts, typage, réservoir, CEGIS avec z3) | 3 à 4 j | Mac : Brahma P1–P25 réécrits en `Expr`, SyGuS « Hacker's Delight » | P1–P17 résolus avec la bibliothèque standard ; débit, tailles de banque, questions et temps de z3 par problème **mesurés** (remplacent les estimations de 3.2) |
| X2 | Flottants et division en cas ; redécouverte du produit legacy | 2 à 3 j | Mac : banc de redécouverte | `or` et `minabs` retrouvés ; 22 verdicts de `rules.rs` reproduits ; liste de toutes les formes exactes jusqu'au coût k sous chaque instanciation ; les formes nouvelles passent à l'étape RGA de E1 (`recherche-autotuning.md` §6) |
| X3 | `fma` sous faits : préconditions de 3.1 et forme exacte la moins chère | 2 j | Mac : preuves ; machine du propriétaire : décompte des sites | verdicts sur les hypothèses de 3.1 ; nombre de sites `fma` du dump couverts par une précondition établie |
| X4 | Récolte : tranches de profondeur 2 à 4, canonicalisées, pondérées | 3 j | Mac : fixtures et programmes synthétiques ; machine du propriétaire : le dump | nombre de spécifications uniques, courbe de couverture (combien de spécifications pour 50 %, 90 % du poids) |
| X5 | Registre, génération Rust, une famille derrière un commutateur et une option par programme | 3 à 5 j | Mac et CI : registre vide = DXIL de la base octet par octet ; machine du propriétaire : F0 puis F2 | une famille mesurée en F2 sur les programmes chauds |

Ordre : X0 et X1 d'abord (ils fixent l'échelle réelle) ; X2 réalise la partie « énumérer et prouver » de E1 ; X3 et X4 en parallèle ; X5 seulement si X2 ou X3 trouvent une forme qui bat l'existant en F2, ou des préconditions qui couvrent une part notable des sites.

## 5. Risques principaux

1. **Rien à gagner sur la forme.** Si aucune forme exacte ne bat `minabs` en ISA, le gain est dans les faits (préconditions), donc dans les analyses du traducteur, pas dans la synthèse. X2 le dira vite ; le moteur reste alors utile comme vérificateur et générateur de préconditions.
2. **Coût local trompeur.** DXIL et ISA peuvent bouger en sens inverse ; RGA est sur la machine du propriétaire et chaque session est rare. Garde-fou : ne rien décider sous F2.
3. **Modèle sémantique faux.** Une règle prouvée sous C1 à C4 est fausse sur la carte si une hypothèse l'est ; les sondes S1 à S4 ne sont pas faites. Chaque règle porte ses hypothèses ; le fuzzer différentiel et la validation de traduction la recoupent.
4. **Solveur.** Un seul solveur, en sous-processus ; délais en flottant ; inconnus qui s'accumulent. Garde-fou : étages, réservoir, statut « inconnu » jamais promu, contre-exemples rejoués.
5. **Explosion.** Au-delà de 7 à 8 nœuds sans division en cas, l'énumération ne suit plus ; certaines formes utiles peuvent être hors de portée.
6. **Interactions.** Une règle localement meilleure peut ralentir un programme (VGPR, ordonnancement du pilote) ; d'où la mesure par programme et par famille.
7. **Sur-adaptation.** Règles taillées pour un pilote et une carte ; une mise à jour du pilote périme les coûts.
8. **Trou de recherche.** La synthèse attire ; sans critères d'arrêt (ceux de X1 à X5, et ceux d'E1), elle consomme le budget de leviers plus sûrs (options par programme, preuves de faits).

## 6. Ce qui n'a pas pu être vérifié

- **Non lu en source primaire** : Transit et EuPhony [M] ; CEGIS(T), la version flottante et la correction conditionnelle de STOKE, Bunel et al., Pitchfork, Alive-Infer, DialEgg, Unison, LPO, Mirage, Swizzle Inventor, SIP, CuAsmRL, GEVO [S] ; la liste exacte des `dx.op` utiles et l'absence de `Fma` simple précision en DXIL [M] ; le débit du f64 sur RDNA 2 [M].
- **Non trouvé** : un travail de synthèse ou de super-optimisation pour une ISA de shaders ; des résultats de Souper sur AMDGPU ; des chiffres de DialEgg après LLVM.
- **Lu à travers un outil** : les options de `EnumerativeSynthesis.cpp` (Souper), les détails de Minotaur et les chiffres de Probe ont été lus par l'outil de lecture web, qui résume ; les PDF de Brahma, Bansal-Aiken, Optgen, Selgen, LENS, EUSolver, cvc4sy, Hydra, Hydride, MISAAL, du système de Halide et de l'élagage de Souper ont été lus en texte intégral.
- **Non mesuré** : le lancement d'un processus z3 ; tous les débits et tailles de 3.2 pour VIper ; la vérité des hypothèses flottantes de 3.1 (test d'exposant, `fma` sous faits), qui sont des questions à poser au moteur, pas des résultats.

## Sources

Super-optimisation et synthèse de peepholes

- Sasnauskas et al., *Souper: A Synthesizing Superoptimizer* : https://arxiv.org/abs/1711.04422 ; code : https://github.com/google/souper ; énumérateur : https://raw.githubusercontent.com/google/souper/main/lib/Infer/EnumerativeSynthesis.cpp
- Mukherjee, Kant, Liu, Regehr, *Dataflow-based Pruning for Speeding up Superoptimization*, OOPSLA 2020, doi:10.1145/3428245 : https://users.cs.utah.edu/~regehr/dataflow-pruning.pdf
- Bansal, Aiken, *Automatic Generation of Peephole Superoptimizers*, ASPLOS 2006, doi:10.1145/1168857.1168906 : https://www.cse.iitm.ac.in/~krishna/courses/2021/odd-cs6013/BansalAikenASPLOS06.pdf
- Gulwani, Jha, Tiwari, Venkatesan, *Synthesis of Loop-free Programs* (Brahma), PLDI 2011, doi:10.1145/1993498.1993506 : https://www.csl.sri.com/~tiwari/papers/pldi2011-bitvector.pdf
- Buchwald, *Optgen: A Generator for Local Optimizations*, CC 2015, doi:10.1007/978-3-662-46663-6_9 : https://i44vm2.informatik.kit.edu/uploads/publikationen/buchwald15cc.pdf
- Buchwald, Fried, Hack, *Synthesizing an Instruction Selection Rule Library from Semantic Specifications*, CGO 2018, doi:10.1145/3168821 : https://i44vm2.informatik.kit.edu/uploads/publikationen/buchwald18cgo.pdf ; https://pp.ipd.kit.edu/firm/selgen
- Phothilimthana, Thakur, Bodík, Dhurjati, *Scaling up Superoptimization* (LENS), ASPLOS 2016 : https://thakur.cs.ucdavis.edu/assets/pubs/mangpo_thakur_ASPLOS16.pdf
- Schkufza, Sharma, Aiken, *Stochastic Superoptimization* : https://arxiv.org/abs/1211.0557 ; *Stochastic Optimization of Floating-Point Programs with Tunable Precision*, PLDI 2014 : https://www.microsoft.com/en-us/research/?p=347774 ; Sharma et al., *Conditionally Correct Superoptimization*, OOPSLA 2015 : https://www.microsoft.com/en-us/research/?p=347792
- Bunel et al., *Learning to Superoptimize Programs*, ICLR 2017 : https://arxiv.org/abs/1611.01787
- Liu, Mada, Regehr, *Minotaur: A SIMD-Oriented Synthesizing Superoptimizer*, OOPSLA 2024 : https://arxiv.org/html/2306.00229v3
- Mukherjee, Regehr, *Hydra: Generalizing Peephole Optimizations with Program Synthesis*, OOPSLA 2024, doi:10.1145/3649837 : https://users.cs.utah.edu/~regehr/generalization-oopsla24.pdf
- Xu et al., *LPO* (version 1 : *Leveraging Large Language Models to Detect Missed Peephole Optimizations*) : https://arxiv.org/abs/2508.16125

Synthèse guidée par la syntaxe

- Alur, Radhakrishna, Udupa, *Scaling Enumerative Program Synthesis via Divide and Conquer* (EUSolver), TACAS 2017 : https://www.cis.upenn.edu/~alur/Tacas17.pdf
- Reynolds et al., *cvc4sy: Smart and Fast Term Enumeration for Syntax-Guided Synthesis*, CAV 2019 : https://homepage.divms.uiowa.edu/~ajreynol/cav19b.pdf
- Barke, Peleg, Polikarpova, *Just-in-Time Learning for Bottom-Up Enumerative Synthesis* (Probe), OOPSLA 2020 : https://arxiv.org/abs/2010.08663 (lu : https://ar5iv.labs.arxiv.org/html/2010.08663)
- Abate et al., *Counterexample Guided Inductive Synthesis Modulo Theories*, CAV 2018 : https://www.cs.ox.ac.uk/people/Alessandro.Abate/publications/bcADKKP18.pdf ; version longue : https://link.springer.com/10.1007/s10817-023-09664-4
- Alur et al., *Results and Analysis of SyGuS-Comp'15* : https://arxiv.org/abs/1602.01170 ; bancs : https://github.com/SyGuS-Org/benchmarks ; compétition 2019 : https://sygus-org.github.io/comp/2019

Sélection d'instructions synthétisée, réécriture

- Kothari et al., *Hydride: A Retargetable and Extensible Synthesis-based Compiler for Modern Hardware Architectures*, ASPLOS 2024 : https://par.nsf.gov/servlets/purl/10525936 ; https://hydride.cs.illinois.edu
- Noor et al., *MISAAL: Synthesis-Based Automatic Generation of Efficient and Retargetable Semantics-Driven Optimizations*, PLDI 2025, doi:10.1145/3729301 : https://par.nsf.gov/servlets/purl/10635508
- Root et al., *Fast Instruction Selection for Fast Digital Signal Processing* (Pitchfork), ASPLOS 2023 (référence citée par MISAAL)
- Newcomb et al., *Verifying and Improving Halide's Term Rewriting System with Program Synthesis*, OOPSLA 2020, doi:10.1145/3428234 : https://inst.eecs.berkeley.edu/~cs294-260/sp24/papers/verifying-halide-trs.pdf
- Zayed, Dubach, *DialEgg*, CGO 2025 : https://2025.cgo.org/details/cgo-2025-papers/44/DialEgg-Dialect-Agnostic-MLIR-Optimizer-using-Equality-Saturation-with-Egglog
- Pal et al., *Equality Saturation Theory Exploration à la Carte* (Enumo), OOPSLA 2023 : https://ajpal.github.io/assets/files/enumo-paper.pdf
- Castañeda Lozano et al., *Combinatorial Register Allocation and Instruction Scheduling* (Unison) : https://arxiv.org/abs/1804.02452

GPU

- Wu et al., *Mirage: A Multi-Level Superoptimizer for Tensor Programs* : https://arxiv.org/abs/2405.05751
- Phothilimthana et al., *Swizzle Inventor: Data Movement Synthesis for GPU Kernels*, ASPLOS 2019 : https://par.nsf.gov/biblio/10113353
- SIP : https://arxiv.org/abs/2403.16863 ; CuAsmRL : https://arxiv.org/abs/2501.08071 ; GEVO : https://arxiv.org/abs/2004.08140
- Mesa `nir_opt_algebraic.py` : https://fuchsia.googlesource.com/third_party/mesa/+/main/src/compiler/nir/nir_opt_algebraic.py

Outils

- Page de manuel de z3 (option `-in`) : https://manpages.ubuntu.com/manpages/noble/man1/z3.1.html ; commandes `push`/`pop` : https://microsoft.github.io/z3guide/docs/logic/basiccommands

Documents et code de VIper cités (branche `viper/autolab`) : `docs/viper/lab/recherche-autotuning.md`, `docs/viper/lab/recherche-compilateurs.md` (§2.1, §4, §10), `docs/viper/lab/preuves-smt.md`, `docs/viper/lab/autolab.md` ; `crates/larp-shader/vir/spec.rs`, `table.rs`, `interp.rs`, `rules.rs`, `smt.rs`, `smt_expr.rs`, `smt_fp.rs` ; `crates/larp-shader/difftest/dxil.rs`, `dxil_smt.rs` ; `crates/larp-shader/src/emit/by_hash.rs` ; `crates/larp-shader/src_hash.rs`.
