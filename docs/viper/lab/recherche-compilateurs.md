# Recherche : validation et test de compilateurs

Annexe de recherche du laboratoire de performance autonome de VIper, pour les objectifs **O6** (vérification SMT de réécritures locales) et **O7** (fuzzing, tests métamorphiques) de l'[audit](audit.md). Domaine couvert : la validation et le test de compilateurs, appliqués au traducteur code machine console (GFX10, RDNA 2) vers DXIL. La statistique des mesures de temps (LNT côté temps, Mann-Whitney, A/B en jeu) est traitée dans [recherche-mesure.md](recherche-mesure.md) ; Alive2, Souper et la découverte de règles dans [recherche-autotuning.md](recherche-autotuning.md). Ce document ne les répète que là où l'angle « compilateur » change la conclusion. **Rien de ce document n'est implémenté.**

Recherche du 9 décembre 2026. Rien n'a été compilé ni exécuté du projet ou des outils étudiés : ni solveur, ni générateur, ni git. Des pages, du code source et des articles ont été lus ; les PDF que l'outil de lecture web ne savait pas décoder ont été convertis en texte par l'outil `pdftotext` déjà installé sur le Mac, seul programme lancé en dehors des commandes de lecture de fichiers.

**Étiquettes.**

- **[V]** vérifié à la source citée, lue pour ce document ;
- **[V2]** vérifié seulement à une source secondaire (extrait de moteur de recherche, page de projet ou résumé citant la source) ;
- **[D]** déduit ou calculé par l'auteur à partir de sources vérifiées ou du code de VIper ;
- **[NV]** non vérifié : page inaccessible ou non lue (la raison est donnée).

Les coûts sont des **estimations** en jours-agent (un agent de code sur le dépôt, sans l'attente des campagnes sur le PC du propriétaire). Lieux de validation : **Mac** (développement, sans GPU AMD), **CI Linux** et **CI Windows** (GitHub Actions ; WARP sous Windows), **carte** (RX 6700 XT du propriétaire, via son agent Codex).

**Sources restées inaccessibles.** amd.com n'a pas répondu (quatre essais, guides ISA RDNA 2 et RDNA 3) et la copie de techpowerup a répondu 403 : **le texte du guide ISA RDNA 2 sur `V_MUL_LEGACY_F32` n'a pas été lu** (section 10.1 pour ce qui le remplace). gitlab.freedesktop.org (Mesa, shader-db) refuse les lecteurs automatiques (Anubis) et lists.freedesktop.org a répondu 403 : Mesa a été lu dans le miroir Fuchsia de `main`, dont la date de synchronisation est inconnue ; `report.py` de shader-db par son correctif publié sur une archive de liste ; `report-fossil.py` pas du tout.

---

## 0. En bref

1. **Le meilleur analogue de VIper est la vérification des règles ISLE de Cranelift** (Crocus, puis VeriISLE et Arrival) : specs par terme, instanciation sur les types, **requête d'applicabilité** avant la requête d'équivalence, contre-exemples réimprimés dans la syntaxe des règles, cache de requêtes en CI. La requête d'applicabilité attrape exactement la « règle vraie par vacuité » de la revue adverse de l'uniformité. Arrival montre aussi qu'une règle vérifiée seule peut être fausse dans une chaîne (section 6).
2. **SMT-LIB FloatingPoint ne modélise ni la mise à zéro des dénormaux, ni la charge utile des NaN (un seul NaN par sorte), ni la règle DX9** ; `fp.to_ubv` est non spécifié hors plage. Tout cela s'encode en quelques `define-fun` (section 10). Le produit legacy, les quatre formes de garde, le mode dénormal `any` de DXIL et la question « fma ou mul puis add » tiennent chacun en une requête sans quantificateur.
3. **Le signe du zéro du produit legacy** : le guide ISA RDNA 2 n'a pas pu être lu. Trois sources secondaires indépendantes disent **+0** : les tests d'InstCombine de LLVM (« Legacy returns +0 »), la définition de `fmulz` dans NIR (+0 exigé sous `SIGNED_ZERO_PRESERVE`) et l'émulateur `rocjitsu` d'AMD. C'est le choix actuel de VIper.
4. **Les compilateurs amont se trompent sur cette classe de règle** : une version antérieure d'InstCombine repliait `fmul.legacy(x, C fini non nul)` en `fmul`, faux pour x = −0 ; `main` ne le fait plus sans `nsz` [V] ; le miroir de Mesa contient `fmulz(a(is_finite), b(is_finite)) → fmul` sans `nsz`, qui paraît faux sous `SIGNED_ZERO_PRESERVE` [D, à confirmer sur `main`]. Mesa ne vérifie pas mécaniquement `nir_opt_algebraic` ; ses tests de règles sont entiers seulement.
5. **Pour Rust** : `easy-smt` (sous-processus, solveur interchangeable, fichiers de rejeu) plutôt que le crate `z3` (liaison C++, compilation de Z3 ou téléchargement d'un binaire à la construction). Sur QF_FP, Bitwuzla (255) et cvc5 (230) résolvent nettement plus que Z3-Owl, variante de Z3 (173), à SMT-COMP 2025 : garder un second solveur.
6. **Le métamorphique à la spirv-fuzz** sert VIper là où il n'a pas d'oracle : les programmes réels du dump et la carte. Ses « valeurs opaques » sont aussi le bon moyen d'attaquer les analyses (preuves du produit legacy, uniformité). Une transformation doit être exacte bit à bit : `e + 0.0` n'est pas une identité (−0).
7. **Côté corpus**, VIper pondère déjà par le temps de carte, ce que shader-db et fossil-db ne font pas, mais ne résume pas la population des programmes touchés (helped/hurt, intervalle de confiance) ; LNT apporte le saut par hachage : un DXIL inchangé n'a pas à être recompilé ni remesuré.

---

## 1. LLVM LNT et llvm-test-suite

**Problème résolu.** Suivre dans le temps les performances (temps de compilation, d'exécution, taille de code) produites par un compilateur qui change à chaque commit, sur plusieurs machines, et signaler les changements qui dépassent le bruit.

**Fonctionnement.**

- **Modèle de données** [V, concepts] : *Machine* = le seau logique où les résultats sont rangés (une machine physique, ou toute configuration suivie : matériel, architecture, niveau d'optimisation, branche) ; *Order* = ce qui varie sur l'axe des abscisses (révision, version, date, traitement), toute valeur que le tri de Python sait ordonner ; *Test* = un benchmark ; *Sample* = un point de mesure d'une métrique pour un test ; *Run* = l'unité soumise : une Machine, un Order, des Tests avec un ou plusieurs Samples. Une *test suite* définit les métriques stockées.
- **Format de soumission** [V, importing_data] : JSON `"format_version": "2"`, `machine` (`name` obligatoire, champs libres), `run` (`start_time`, `end_time` en ISO 8601, et au moins un champ d'ordre, `llvm_project_revision` pour les suites `nts` et `Compile`), `tests` : objets `name` plus métriques, chacune un nombre, une chaîne ou une liste de nombres (plusieurs échantillons, par exemple `"execution_time": [0.1056, 0.1055]`). Schéma YAML d'une suite : `metrics` (nom, `type` parmi `Real`, `Hash`, `Status`, et `bigger_is_better`), `run_fields` dont au moins un `order: true`, `machine_fields`.
- **Décision** [V, `lnt/server/reporting/analysis.py`] : `RunInfo` agrège les échantillons par le minimum (`safe_min`, remplacé par le maximum si `bigger_is_better`) ; la référence est l'échantillon précédent le plus proche de la valeur courante (`absmin_diff`). `get_value_status` répond dans cet ordre, la première condition l'emporte :
  1. donnée manquante : pas de statut ;
  2. échec courant : `UNCHANGED_FAIL` ; échec précédent seulement : `UNCHANGED_PASS` ;
  3. même hachage de binaire (option `ignore_same_hash`) : inchangé ;
  4. avec `ignore_small` : variation relative sous 1 % (`MIN_PERCENTAGE_CHANGE = .01`), ou absolue sous 0,01 : inchangé ;
  5. |delta| ≤ 2 × 0,0001 × 2,576 : inchangé (précision de mesure) ;
  6. au moins 4 échantillons de chaque côté : test U de Mann-Whitney au niveau 0,05, « mêmes » : inchangé ;
  7. avec un écart-type : significatif si |delta| > écart-type × 2,576 ;
  8. sans écart-type (un seul échantillon) : signalé dès 0,2 %.
  Le sens (`REGRESSED` ou `IMPROVED`) suit le signe et `bigger_is_better`. La MAD est calculée mais jamais utilisée.
- **llvm-test-suite** [V, TestSuiteGuide] : `llvm-lit -v -j 1 -o results.json .` ; métriques par test `compile_time`, `exec_time`, `size`, `hash` (statistiques LLVM avec `TEST_SUITE_COLLECT_STATS`) ; `utils/compare.py a.json b.json` (colonnes base, expérience, différence), `-m <métrique>`, `--filter-short`, et `base0.json base1.json vs exp0.json exp1.json` qui fusionne en gardant le minimum par test.

**Pertinence pour VIper.** VIper a deux familles de métriques : statiques et déterministes (opérations DXIL, instructions et VGPR des listings RGA, par programme et par stratégie) et bruitées (`cardtimes`, images de `play.log`). Le modèle LNT s'applique tel quel [D] : Machine = (carte, empreinte d'`amdxc64.dll`, Windows) ou « RGA 2.15 hors ligne, gfx1031 » ; Order = commit du traducteur ; Test = programme (clé de 16 chiffres hexadécimaux de `viper-lab`) ou scène ; métriques = celles de `dxil.json`, `isa.json`, `cardtimes.json`. L'idée la plus rentable est **`ignore_same_hash`** [D] : un programme dont le DXIL émis a le même hachage entre deux commits n'a besoin ni d'une nouvelle compilation RGA ni d'une nouvelle mesure sur la carte. Sur une modification locale du traducteur, la plupart des 19 045 programmes ne changent pas (le portail du fuzzer compte déjà les « translations that differ »).

**Réutilisable directement.** Le format JSON v2 et le schéma des métriques (description publique) ; la procédure de décision, à réimplémenter (une centaine de lignes de Rust). Le code est en Python ; GitHub ne reconnaît pas sa licence (`NOASSERTION`), très probablement Apache-2.0 avec exception LLVM [NV] : réimplémenter d'après la description, ne pas copier.

**À adapter.** Les seuils (1 %, 0,2 %) sont calibrés pour des benchmarks CPU ; ceux du GPU viennent d'une campagne A/A sur la carte ([recherche-mesure.md](recherche-mesure.md), section 5). Le minimum suppose un bruit additif positif : raisonnable pour un temps de compilation, discutable pour un temps de carte par programme. Pour les métriques statiques, aucun test statistique n'a de sens programme par programme (la valeur est exacte) : la statistique utile porte sur la population des programmes touchés (section 2.3). LNT ne corrige pas les comparaisons multiples : 19 045 tests au seuil 0,05 sur du bruit pur donneraient environ 950 faux signaux [D] ; ne tester que les programmes dont le hachage a changé et contrôler le taux de fausses découvertes.

**Coût (estimation).** 0,5 j pour écrire les résultats de `viper-lab` au format v2 ; 0,5 j pour le saut par hachage. La décision sur temps bruités relève de [recherche-mesure.md](recherche-mesure.md).

**Limites techniques.** Le serveur LNT (Python, base de données, interface web) est sans intérêt pour un projet à un seul utilisateur ; Mann-Whitney exige au moins 4 échantillons par côté ; aucune pondération des tests par leur poids réel.

**Conditions de validation.** Mac et CI Linux : tests unitaires de la décision sur des échantillons synthétiques couvrant chaque étape ; carte : campagne A/A pour fixer les seuils de temps.

---

## 2. Mesa : NIR, ACO, shader-db et fossil-db

### 2.1 `nir_opt_algebraic` et `nir_search`

**Problème résolu.** Écrire des centaines de simplifications algébriques comme des données (motif, remplacement, condition), les compiler en un automate de recherche et les partager entre tous les pilotes.

**Fonctionnement** [V, miroir Fuchsia : `nir_opt_algebraic.py`, `nir_opcodes.py`, `nir_search_helpers.h`] :

- une règle est un tuple `(recherche, remplacement[, condition])` ; une expression est `([~]op, src0, src1, …)` ; `~` marque un motif inexact, appliqué seulement aux valeurs SSA sans le bit `exact` ; `!` devant l'opcode du remplacement marque le résultat exact ;
- une variable s'écrit `[#]nom[@type][(cond)][.swizzle]` : `#` n'accepte que des constantes, `@32` ou `@uint32` fixe taille et type, `(cond)` appelle une fonction de `nir_search_helpers.h` (plusieurs, séparées par des virgules) ; un opcode porte aussi une taille, `op@32` ;
- la condition spéciale `nsz` sur un opcode fait sauter la règle si l'instruction porte `signed_zero_preserve` ;
- la chaîne finale est une expression C sur les options du pilote (`'options->lower_ffma32'`) ;
- les conditions de valeur viennent d'une analyse : `is_finite` et `is_finite_not_zero` lisent `nir_analyze_range` (drapeau `is_finite`, intervalle `lt_zero`, `gt_zero` ou `ne_zero`) ; `is_used_once` lit la liste des usages ;
- un générateur Python (gabarits Mako) produit l'automate C [V2, notes NIR de Faith Ekstrand].

**`fmulz` et `ffmaz`** [V, `nir_opcodes.py`] : `fmulz` : « anything (even infinity or NaN) multiplied by zero is always zero » ; ±0 exigé même sans `INF_PRESERVE`/`NAN_PRESERVE` ; **+0 exigé sous `SIGNED_ZERO_PRESERVE`** ; pliage constant `if (src0 == 0.0 || src1 == 0.0) dst = 0.0;`, donc +0, et produit arrondi vers zéro si le mode d'exécution l'exige. `ffmaz` : même règle, résultat `+0 + src2`. L'émission de ces opcodes est gardée par `options->has_fmulz || (options->has_fmulz_no_denorms && !nir_is_denorm_preserve(...))` [V] : il existe du matériel dont le produit DX9 ne préserve pas les dénormaux. Lequel, la MR Mesa 26569 le dirait (« we can't do fmulz with denorms preserved », [V2]) mais elle n'a pas pu être lue [NV].

**Règles relevées** [V, miroir] :

```
(('fmulz', a, 0.0), 0.0),
(('fmulz(nsz)', a, 'b(is_finite_not_zero)'), ('fmul', a, b)),
(('fmulz', 'a(is_finite)', 'b(is_finite)'), ('fmul', a, b)),
(('ffmaz(nsz)', a, 'b(is_finite_not_zero)', c), ('ffma', a, b, c)),
(('ffmaz', 'a(is_finite)', 'b(is_finite)', c), ('ffma', a, b, c)),
```

La troisième et la cinquième n'exigent pas `nsz`. Or `is_finite` n'exclut pas zéro, et sous `SIGNED_ZERO_PRESERVE`, `fmulz(-0, 1)` doit valoir +0 quand `fmul(-0, 1)` vaut −0. Lue comme écrite, la règle est inexacte sous ce mode [D] ; à confirmer sur la vraie branche `main` (le miroir peut dater) avant de le signaler. C'est le contre-exemple que le vérificateur de VIper donne au « raccourci par constante sans sa condition » ([12-ir-typee.md](../12-ir-typee.md)), et LLVM a corrigé la même faute (section 10.1).

**Vérification mécanique des règles NIR : aucune trouvée** [V2 ; deux recherches, « nir_opt_algebraic » avec SMT, Z3, Alive, Alive2, alive-tv]. Le test de règles trouvé est `src/compiler/nir/tests/algebraic_tests.cpp` [V] : opérations entières (`umod`, `imod`, `irem`, `msad`, `mqsad`), valeurs choisies à la main, comparaison des résultats pliés avant et après la passe ; rien sur les flottants, NaN, −0 ou dénormaux. Sur ce point, `vir/rules.rs` (valeurs spéciales flottantes) va déjà plus loin que Mesa.

**Pertinence pour VIper.** Les réécritures de VIper ont la forme des règles de Mesa : produit legacy sous faits, constante finie non nulle, `x * x`, formes de garde. Trois leçons [D] : (1) une condition est un prédicat nommé adossé à une analyse (`nir_analyze_range`) ; l'analyse fait partie de la base de confiance et ses fonctions de transfert se vérifient comme les règles (chez VIper : le domaine de `emit/bitcode/proofs.rs`) ; (2) le mode flottant de l'instruction (signe du zéro, dénormaux) est un paramètre de la règle ; (3) une règle écrite comme donnée se traduit mécaniquement en requête SMT, ce que Mesa ne fait pas.

**Réutilisable directement.** Rien en code (Python et C, MIT). La syntaxe peut inspirer celle des règles de `vir`.

**À adapter, coût.** Sans objet isolément ; intégré à la recommandation 1.

**Limites techniques.** L'ordre d'application est celui de l'automate ; la composition des règles n'est vérifiée par rien.

**Conditions de validation.** Sans objet.

### 2.2 Les tests unitaires d'ACO

**Problème résolu.** Tester un backend au niveau du code machine émis, pour plusieurs générations de GPU, sans GPU.

**Fonctionnement** [V, `src/amd/compiler/tests/README.md` et `test_optimizer.cpp`, miroir] : un test C++ entre `BEGIN_TEST` et `END_TEST` construit un programme ACO (`setup_cs("v1 v1", GFX9)`, puis un `Builder`), lance une passe et écrit l'IR ou le désassemblage dans `output`. Des commentaires de contrôle jugent la sortie :

- `//!` : la ligne courante doit correspondre ; `//>>` : sauter jusqu'à la première ligne qui correspond, échec s'il n'y en a pas ; `//;` : du Python qui étend la syntaxe ;
- `~<regex>` devant le préfixe restreint la ligne à certaines variantes (`~gfx(9|10)!`) ;
- motifs : `#nom` capture un entier, `$nom` un mot, `%nom` un temporaire ACO, `@fonction(args)` appelle une fonction (`s64`, `v2`… vérifient taille et alignement d'un opérande ; `search_re`) ; une suite d'espaces accepte espaces et tabulations ;
- variantes : boucle sur les générations (`for (unsigned i = GFX9; i <= GFX10; i++)`, `continue` si `setup_cs` échoue) ou nom de sous-variante passé à `setup_cs` ; les tests fixent le mode flottant (`program->blocks[0].fp_mode.denorm16_64 = fp_denorm_flush;`, avec le commentaire « omod has no effect if denormals are enabled but clamp is fine »). Exemple : `optimizer.trans_no_omod` attend `v_mul_legacy_f32 %tmp0, 0.5` sur GFX12.

**Pertinence pour VIper.** Le traducteur a des propriétés de performance que rien ne garde : « produit legacy par une constante : une comparaison » (désactivé sans bruit jusqu'à `c64c644`), nombre d'opérations par forme de garde, absence d'un idiome replié dans le listing du pilote. Des tests à motifs sur le texte DXIL et sur les listings RGA en feraient des tests de régression [D].

**Réutilisable directement.** La syntaxe (`!`, `>>`, variables, variantes). Le code (`check_output.py`, Python, MIT) n'est pas nécessaire.

**À adapter.** Un vérificateur de motifs en Rust (environ 200 lignes) ; variantes = profils d'hôte (RDNA 2, RDNA 4, WARP) et stratégies ; entrées = désassemblage du DXIL émis et fichiers `--isa` de RGA.

**Coût (estimation).** 1 à 2 j.

**Limites techniques.** Un motif fige une forme, pas une performance : chaque test doit citer le chiffre RGA qui justifie la forme.

**Conditions de validation.** Mac et CI Linux pour le DXIL ; machine Windows du propriétaire pour les listings RGA (RGA en CI Windows : [NV]).

### 2.3 shader-db et fossil-db

**Problème résolu.** Mesurer, avant fusion, l'effet d'une modification du compilateur sur un corpus de shaders réels, par les statistiques du compilateur (instructions, registres, débordements) plutôt que par des temps.

**Fonctionnement.**

- **shader-db** : corpus de shaders d'applications compilés par le pilote, statistiques par shader, `report.py` qui compare deux passages. Statistiques ajoutées en 2018 [V, correctif sur l'archive de mesa-dev] : sur les seuls shaders dont la valeur change, pour les « helped » et les « HURT », minimum, maximum, moyenne et médiane de la variation absolue et relative ; intervalle de confiance à 95 % de la moyenne de la variation signée (loi de Student, `stats.sem` et `stats.t.ppf`, n − 1 degrés de liberté), seulement si helped + hurt > 3 et jamais pour les débordements ; verdict « inconclusive » si l'intervalle de la valeur ou celui du pourcentage contient zéro, ou s'ils sont de signes opposés, sinon « helped » ou « HURT ». Exemple de sortie : `95% mean confidence interval for cycles value: -18.27 -8.11`, `Cycles are helped.` Le choix des seuls shaders touchés est voulu : sur tout le corpus, l'intervalle contiendrait presque toujours zéro [V2]. Une MR ultérieure corrige un sens inversé pour les threads [V2].
- **fossil-db** : Fossilize sérialise les objets Vulkan persistants (samplers immuables, layouts, render passes, modules SPIR-V, pipelines) dans une archive `.foz` robuste aux écritures interrompues ; `fossilize-replay` les rejoue sur n'importe quel appareil [V, README de Fossilize]. Les statistiques par pipeline sortent du pilote en CSV et `report-fossil.py` (shader-db) compare deux CSV [V2, extrait du commit qui a fusionné les scripts par pilote]. Les options de statistiques de `fossilize-replay` ne figurent pas dans le README lu [NV].

**Comparaison avec le corpus de VIper.**

| | shader-db | fossil-db | VIper (`viper-lab`) |
|---|---|---|---|
| Corpus | shaders d'applications, en partie publics | pipelines Vulkan capturés en jeu, privés pour la plupart | 19 045 programmes console d'un titre, privés (dump `LARP_SHADER_SAVE`) |
| Chaîne | compilateur du pilote Mesa | `fossilize-replay` sur le pilote | traducteur sous N stratégies, puis RGA (défaut ou `amdxc64.dll` installé) |
| Métriques | instructions, cycles estimés, registres, débordements | statistiques des exécutables du pipeline | opérations DXIL, instructions et VGPR de l'hôte, modèle de divergence |
| Pondération | aucune (chaque shader pèse 1) | aucune | millisecondes de carte par programme (`--card-times`) |
| Décision | helped/hurt, intervalle à 95 % sur les touchés | idem | seuils par programme (`--max-instructions-pct`, `--max-vgprs`, `--max-dxil-pct`) |

**Pertinence pour VIper** [D]. VIper est en avance sur un point (pondération par le temps réel) et en retard sur un autre : il ne résume pas la population des programmes touchés. Il manque à `report --baseline` les comptes helped/hurt, les statistiques de variation et un intervalle sur les seuls programmes traduits des deux côtés dont la valeur change (« shared programs »), par métrique, pondéré et non pondéré. Comme pour fossil-db, le corpus réel reste sur la machine du propriétaire ; la CI ne porte qu'un corpus synthétique ou public.

**Réutilisable directement.** La définition des statistiques. Pas de code (Python ; licence de shader-db non lue, dépôt inaccessible).

**À adapter.** Un intervalle de Student sur une distribution très asymétrique de variations est fragile (le correctif le note : l'intervalle peut sortir de [min, max]) : ajouter un intervalle par bootstrap [D].

**Coût (estimation).** 1 j.

**Limites techniques.** Les statistiques du compilateur ne sont pas des temps ; la pondération par `cardtimes` corrige en partie.

**Conditions de validation.** Mac et CI sur programmes synthétiques ; machine du propriétaire sur le dump.

---

## 3. GraphicsFuzz, spirv-fuzz et Amber

**Problème résolu.** Tester un compilateur de shaders sans oracle : la sortie (une image) est sous-spécifiée et il n'existe pas de sémantique de référence exécutable.

**Fonctionnement.**

- **GLFuzz, devenu GraphicsFuzz** (OOPSLA 2017) [V, article] : test métamorphique. On part de shaders réels, on produit des variantes censées équivalentes ; un rendu différent signale un bogue.
  - *Valeurs opaques* : un uniforme `injSwitch` (vec2) vaut (0.0, 1.0) à l'exécution, ce que le compilateur ignore ; on en tire des expressions toujours vraies (T), toujours fausses (F), égales à 1 ou à 0 (`injSwitch.x > injSwitch.y` est faux).
  - *Six transformations* : **dead** (code donné par un autre shader, sous `if(F)`, ses variables libres déclarées ou remplacées par des variables en portée, pour simuler un flot de données) ; **dead-jmp** (`if(F) { break; }`, `continue`, `return` ou `discard`) ; **live** (code donné et exécuté, sur des données renommées disjointes, sans ses sauts) ; **mutate** (identités `(T ? e : d)`, `(F ? d : e)`, `(e + 0)`, `(0 + e)`, `(e * 1)`, `(1 * e)`, `(e && T)`, `(e || F)`…) ; **vec** (variables empaquetées dans un vecteur) ; **wrap** (`if(T) { C }`, `if(F) {} else { C }`, boucle d'une itération, `do { C } while(F)`). Elles se composent.
  - *Détection* : distance d'histogrammes d'images, seuil 100. *Réduction* : annuler au hasard des sous-ensembles de transformations tant que l'écart persiste (minimum local, proche du delta debugging).
  - Plus de 60 bogues distincts sur 17 configurations de 7 concepteurs de GPU, dont une fuite d'information WebGL entre onglets.
- **spirv-fuzz** (PLDI 2021) [V, article] :
  - une transformation est (Type, Pré, Effet) sur un contexte (programme P, entrée I, faits F) ; si la précondition tient, l'effet préserve la sémantique de (P, I) et peut ajouter des faits (« le bloc b est mort ») que d'autres préconditions exploitent ;
  - le fuzzeur applique des *passes* qui balaient le module (85 types de transformations à l'écriture) ; une stratégie de *recommandations* enchaîne les passes qui se nourrissent l'une l'autre ;
  - **le réducteur rejoue des sous-séquences de transformations depuis le programme d'origine**, saute celles dont la précondition échoue, et s'arrête sur une séquence 1-minimale (delta debugging) : la réduction est gratuite et produit toujours un programme valide ;
  - **déduplication** : parmi les cas réduits, recommander ceux dont les ensembles de *types* de transformations sont disjoints ; sur 1 467 cas réduits connus pour 78 plantages distincts, 49 rapports recommandés couvrent 41 bogues, avec 8 doublons ;
  - médiane de l'écart de taille après réduction : 8 instructions contre 29 pour glsl-fuzz ; 74 problèmes signalés (14 mauvaises compilations, 49 plantages…) dans spirv-opt, SwiftShader, Mesa, LLPC d'AMD et des téléphones Android.
- **État** [V] : le dépôt `google/graphicsfuzz` est **archivé** (dernier push le 2024-10-03) ; spirv-fuzz vit toujours dans `SPIRV-Tools/source/fuzz`.
- **Amber** [V, `amber_script.md`, README] : format de test exécutable. `SHADER` (GLSL, HLSL via dxc, SPIRV-ASM, SPIRV-HEX, SPIRV-BIN, OPENCL-C), `BUFFER` (`DATA_TYPE`, `DATA`, `FILL`, `SERIES_FROM`), `PIPELINE compute`, `BIND BUFFER … AS storage DESCRIPTOR_SET 0 BINDING 3`, `RUN <pipeline> x y z`, `EXPECT <buffer> IDX 0 EQ …` avec `TOLERANCE`, `RMSE_BUFFER`, `EQ_HISTOGRAM_EMD_BUFFER`. Moteurs : Vulkan, Dawn (en cours) ; **pas de D3D12**. Apache-2.0.
- **Reconditionnement** (PLDI 2023, GLSLsmith et WGSLsmith) [V, article] : sortir du générateur ce qui évite les comportements indéfinis (enveloppes `SAFE_DIV`, indices `SAFE_ABS(e) % N`) en une transformation appliquée après la génération **et après chaque étape de réduction**. Sans elle, beaucoup de faux bogues qui ne sont que des comportements indéfinis. Pour l'arrondi flottant : restreindre valeurs et littéraux à un ensemble S d'entiers exactement représentables, zéro exclu, et ramener chaque résultat de `+ - *` dans S (`MAKE_IN_RANGE`). 24 bogues GLSL, 33 WGSL.

**Pertinence pour VIper.** VIper a un oracle (l'interprète console indépendant) : le différentiel reste la méthode principale, et le métamorphique existe déjà pour la partition (`partition.rs`, huit découpages du groupe). Le métamorphique apporte trois choses que le différentiel n'a pas [D] :

1. **Les programmes réels du dump.** Le générateur ne produit pas les opcodes dominants du titre (l'audit, Q5 : `v_fma_f32`/`v_fmac_f32`, 14,5 % du code, exclus). Transformer un programme réel P en T(P), traduire les deux, les exécuter sur la même entrée (interprète DXIL, WARP, carte) et comparer exerce le traducteur sur le code du titre sans oracle console ; sur la carte, cela trouve aussi les mauvaises compilations du pilote sur nos idiomes.
2. **Les valeurs opaques comme attaque des analyses.** Une valeur lue dans un tampon que le traducteur ne voit pas (constante racine, `s_load_dword`) joue le rôle d'`injSwitch`. On rend opaques les faits qu'exploitent les analyses : un facteur prouvé fini et non nul par `LARP_LEGACY_MUL_PROOFS` devient `k * un_opaque` ; une valeur uniforme devient la lecture par lane d'un tableau dont toutes les cases sont égales ; un masque EXEC connu devient un masque chargé. Le programme transformé doit donner les mêmes octets ; une analyse qui « prouve » encore le fait sur la forme opaque se trompe. C'est le test métamorphique de la classe des cinq règles d'uniformité fausses.
3. **Une transformation est une règle de réécriture**, et chez VIper elle doit être exacte bit à bit, pas à une tolérance d'image près. `e + 0.0` n'est pas une identité : −0 + +0 = +0 en arrondi au plus près ; `e + (−0.0)` l'est ; `e * 1.0` l'est à ceci près qu'un NaN signalant devient silencieux [D, IEEE 754]. Chaque transformation passe d'abord par le vérificateur de règles, et par SMT quand il existera.

**Réutilisable directement.** Les concepts. Rien en code : GraphicsFuzz (Java et Python) est archivé, spirv-fuzz (C++) est propre à SPIR-V, Apache-2.0 tous deux ; Amber n'a pas de moteur D3D12 (l'équivalent D3D12 est le format de tests de DXC, section 9).

**À adapter.** Des transformations au niveau du code console (format texte du banc, `difftest/text.rs`), avec des préconditions de vivacité propres à GCN et RDNA : un bloc mort inséré ne doit écrire ni SCC, ni VCC, ni EXEC vivants ; un saut opaque doit préserver EXEC. Candidates : bloc mort sous un `s_cbranch_scc1` opaque ; boucle d'une itération à compteur opaque ; identités exactes sur la VALU ; un scalaire recopié en vecteur et l'inverse ; une région dupliquée sous deux masques complémentaires ; renommage de registres ; permutation d'instructions indépendantes. Réduction par rejeu des sous-séquences et déduplication par types, comme spirv-fuzz.

**Coût (estimation).** 5 à 8 j pour 6 à 8 transformations, le rejeu, la réduction et la déduplication ; 1 j de plus pour exécuter les paires P et T(P) avec `viper-probe run-dxil`.

**Limites techniques.** On ne trouve que les bogues qu'une transformation atteint. Un écart sur la carte peut venir du pilote ou du traducteur : trianguler par l'interprète DXIL et WARP d'abord. Sur un programme réel, les entrées doivent être valides (adresses, descripteurs) : commencer par les programmes de calcul que le banc sait nourrir.

**Conditions de validation.** Mac et CI Linux (interprète console et interprète DXIL sur P et T(P)) ; CI Windows (WARP) ; carte (agent Codex) pour les écarts propres au pilote.

---

## 4. Alive2 et Alive-FP

**Problème résolu.** Prouver automatiquement, sans fausse alarme, qu'une transformation de l'IR LLVM (ou une passe sur un cas donné) raffine la sémantique de la source, comportements indéfinis compris.

**Fonctionnement.**

- **Alive2** (PLDI 2021) [V, article] :
  - chaque registre est une paire (valeur, est-poison) ; `undef` devient une variable fraîche à chaque lecture ; un argument est soit entièrement `undef`, soit poison, soit défini (sous-approximation délibérée) ;
  - **raffinement** : ∀ I_src, I_tgt, O_tgt . valid(I_src, I_tgt) ∧ (∃ N_src, N_tgt . pre_src ∧ pre_tgt ∧ ⟦f_tgt⟧(I_tgt, N_tgt) = O_tgt) ⇒ (∃ N_src . pre_src ∧ ⟦f_src⟧(I_src, N_src) ⊒ O_tgt) : toute sortie possible de la cible doit être une sortie possible (raffinée) de la source ; la cible peut retirer du non-déterminisme, pas en ajouter ;
  - la vérification est découpée en sept requêtes (préconditions satisfiables, UB, domaine de retour, poison, undef, égalité des valeurs, mémoire), pour des messages précis ;
  - flottants : théorie FPA de SMT-LIB ; `frem` et les formats non IEEE (x87 80 bits) non pris en charge ; un `bitcast` de NaN vers un entier rend un motif non déterministe ;
  - boucles : déroulées d'un facteur donné (au moins 2 ; jusqu'à 64 pour la vectorisation), les sorties au-delà vont vers un bloc puits exclu par précondition : tout défaut au-delà de la borne est manqué ;
  - ≈ 23 000 lignes de C++, Z3 ; 47 bogues signalés (28 corrigés) ; la suite de tests de LLVM en ≈ 2,5 h sur 8 cœurs ; au-delà d'une minute de délai par requête, le nombre de verdicts plafonne ; 54 intrinsèques sur 258 prises en charge ; six bogues de correction trouvés dans Z3. Manqués sur 36 bogues connus : 7, dont une boucle infinie, un déroulage de 2^16 itérations, et cinq appels qui modifiaient des variables locales échappées.
- **Code actuel** [V, `ir/attrs.h`, `ir/instr.cpp`] :
  - mode dénormal par fonction, `FPDenormalAttrs` avec `IEEE`, `PositiveZero`, `PreserveSign`, `Dynamic`, séparément pour les entrées et les sorties, et pour f32 ;
  - `handle_subnormal` vide les **entrées obligatoirement** et les **sorties au choix du solveur** (variable non déterministe fraîche « subnormal ») ; `PreserveSign` donne le zéro du signe, `PositiveZero` +0 ;
  - `nnan`, `ninf` : conditions de non-poison sur les opérandes et le résultat ; `nsz` : `any_fp_zero`, signe d'un zéro non déterministe ; `arcp`, `contract`, `reassoc`, `afn` : fonctions non interprétées (approximations enregistrées) ;
  - `minnum`/`maxnum` : −0 < +0 sauf sous `nsz` (signe non déterministe), le non-NaN l'emporte, un NaN signalant donne au choix NaN ou l'autre opérande ;
  - arrondis RNE, RNA, RTP, RTN, RTZ, `Dynamic`, `Default`. Licence MIT.
- **Alive-FP** (SAS 2016) [V, article] : extension du DSL Alive, théorie FPA, Z3 ; les 104 optimisations flottantes de LLVM de cette classe traduites, 7 fausses. Deux lectures de `nnan`/`ninf` : *undef* (valeur fraîche si un opérande ou le résultat est NaN) ou *poison* (contrainte ρ_z = ¬(isNaN(x) ∨ isNaN(y) ∨ isNaN(x ⊕ y)) ∧ ρ_x ∧ ρ_y, sans quantificateur, la plus permissive) ; `nsz` : un résultat nul reçoit un bit de signe indéfini.
- **arm-tv** (OOPSLA 2025) [V2] : relève le code AArch64 émis par LLVM en IR Alive2, avec une sémantique tirée de la spécification lisible par machine d'ARM, et vérifie le raffinement contre l'IR d'origine ; 45 mauvaises compilations inconnues signalées.

**Pertinence pour VIper.** Les définitions, pas l'outil [D].

- Le raffinement se simplifie chez VIper : la source (programme console sous un MODE fixé) est déterministe, la cible (DXIL puis pilote) ne l'est pas : dénormaux `any`, `FMad` fusionné ou non, drapeaux rapides, charge utile des NaN. La condition devient « pour tout choix de la cible, le résultat égale celui de la console », un ∀ sur les choix de la cible qui, une fois nié, devient une requête sans quantificateur (les choix sont des variables libres).
- Les encodages d'Alive2 se transposent un pour un. DXIL marque `fast` les opérations non `precise` [V, DXIL.rst] : une telle opération se lit avec la sémantique poison d'Alive-FP. `fp32-denorm-mode = any` se lit comme `handle_subnormal` **non obligatoire, par opération, aux entrées comme aux sorties** (D3D ne promet pas que comparaison et produit traitent un dénormal de la même façon ; le wiki de DXC dit que `-denorm` touche l'addition, la soustraction, la multiplication et la division [V2]). `FMad` est un choix libre entre fusionné et non fusionné.
- Alive2 directement sur le DXIL : non. Le DXIL est du bitcode LLVM 3.7 dont les opérations utiles sont des appels `dx.op.*`, qu'Alive2 traiterait comme des appels inconnus sur-approximés [D, d'après la section 3.8 de l'article]. Alive2 sur un équivalent écrit à la main en IR LLVM moderne (`fmul`, `fcmp`, `select`, `llvm.minnum`) d'une forme de garde : possible pour un contrôle croisé ponctuel sur alive2.llvm.org, sans intégration.

**Réutilisable directement.** Les choix sémantiques et les encodages. Le code (MIT, C++ lié à LLVM, construction lourde) : non.

**À adapter.** Sans objet : ces encodages entrent dans le vérificateur de la recommandation 1.

**Coût (estimation).** 0 pour les idées ; 0,5 j pour un contrôle croisé des gardes `or` et `minabs` dans alive-tv.

**Limites techniques.** Vérification bornée (boucles) ; intrinsèques non modélisées ; délais ; confiance dans Z3.

**Conditions de validation.** Sans objet.

---

## 5. Z3, SMT-LIB et les solveurs utilisables depuis Rust

**Problème résolu.** Décider la satisfiabilité de formules sur bit-vecteurs et flottants IEEE et fournir un modèle, qui est un contre-exemple quand on a nié la propriété.

**Fonctionnement : la théorie FloatingPoint** [V, smt-lib.org] :

- sortes `(_ FloatingPoint eb sb)` (sb compte le bit caché ; `Float32` = `(_ FloatingPoint 8 24)`), `RoundingMode` (RNE, RNA, RTP, RTN, RTZ), `(_ BitVec m)` ;
- **un seul NaN par sorte** : ni charge utile, ni NaN signalant ;
- `fp.eq` est l'égalité IEEE (−0 = +0 ; fausse dès qu'un argument est NaN, comme toutes les comparaisons) ; `=` est l'égalité des valeurs de la théorie, qui distingue +0 de −0 et identifie le NaN à lui-même [D : conséquence de l'ensemble des valeurs ; la page ne l'écrit pas en toutes lettres] ;
- prédicats `fp.isNormal`, `fp.isSubnormal`, `fp.isZero`, `fp.isInfinite`, `fp.isNaN`, `fp.isNegative`, `fp.isPositive` ; les sous-normaux font partie du modèle, **aucune mise à zéro n'est prévue** ;
- pas de conversion vers le format binaire IEEE (le NaN n'aurait pas d'image unique) ; méthode recommandée : déclarer `b` de sorte `(_ BitVec 32)` et poser `(= ((_ to_fp 8 24) b) f)` ;
- `fp.to_ubv`, `fp.to_sbv` et `fp.to_real` sont **non spécifiés** pour NaN, infinis et valeurs hors plage (tous les négatifs pour `fp.to_ubv`) : le solveur choisit librement ;
- `fp.min`/`fp.max` : la page renvoie à l'article de référence, non lu ; leur résultat sur (−0, +0) n'est pas vérifié ici [NV]. Ne pas s'en servir pour `FMin`/`FMax` de D3D ni pour `v_min_f32` : écrire la sélection explicite (section 10.2).

**Ce qu'il faut encoder soi-même** [D] : la mise à zéro des dénormaux (entrées et sorties, signe conservé sous D3D), la charge utile des NaN, la règle DX9, la saturation des conversions (`v_cvt_u32_f32` : D3D sature, `fp.to_ubv` ne dit rien hors plage ; c'est le point L3 de [vir-design.md](../vir-design.md)), la fusion ou non de `FMad`. Logiques : `QF_FP`, `QF_BVFP` dès qu'on lit des bits, `QF_UFBV` pour l'uniformité (section 6.2).

**Délais et `unknown`.** Les flottants sont résolus par « bit-blasting » ; multiplication, division, fma et popcnt sont les cas durs. Crocus : 10 règles (multiplication, division, reste, popcnt) expirent à 6 h, mais une faute injectée donne un contre-exemple en moins de 10 s [V] ; Arrival : 27 expansions sur 10 834 au-delà de 4 h [V]. Trouver est facile, prouver est cher. Règles [D] : un délai ou `unknown` est un verdict à part, « non prouvé », jamais un succès ; noter le temps de chaque requête ; mettre en cache les verdicts par hachage du texte SMT (VeriISLE publie un tel cache depuis sa CI [V]).

**Solveurs.**

| Solveur | Flottants | Licence | Installation (rien n'est supposé installé) |
|---|---|---|---|
| Z3 | oui | MIT [V] | `brew install z3` [V, README de VeriISLE] ; roue PyPI `z3-solver` 5.5.0.0 [V] (présence d'un exécutable `z3` dans la roue : [NV]) ; binaires des versions GitHub [V, utilisés par `gh-release` de `z3-sys`] ; paquet Debian/Ubuntu `z3` [NV, version non lue] |
| cvc5 | oui | BSD-3-Clause [V] | binaires Linux, macOS et Windows sur la page des versions GitHub [V] ; `brew install cvc5/homebrew-cvc5/cvc5` [V, README de VeriISLE] ; `pip install cvc5` [NV] |
| Bitwuzla | oui : bit-vecteurs, flottants, tableaux, fonctions non interprétées [V] | MIT [V] | `pip install bitwuzla` (liaisons Python) [V] ; depuis les sources : `./configure.py` puis `ninja` (Meson), Linux et macOS ; Windows par Mingw-w64 ou MSYS2 [V] ; la page d'installation ne mentionne ni Homebrew ni binaires |

SMT-COMP 2025, logique QF_FP, piste « single query » (275 problèmes, 1 200 s) [V] : Bitwuzla 255 résolus, COLIBRI 232, cvc5 230, Z3-Owl (variante de Z3) 173 ; la participation de Z3 lui-même n'a pas été vérifiée [NV]. Arrival utilise cvc5 par défaut et Z3 pour quelques termes flottants et binaires [V].

**Depuis Rust** [V, crates.io et README] :

| Crate | Version | Mode | Licence | Coût |
|---|---|---|---|---|
| `z3` (prove-rs/z3.rs) | 0.25.0, 2026-11-23 | liaison à la bibliothèque C++ | MIT | par défaut, le Z3 du système (Homebrew, apt) ; `vendored` compile Z3 depuis les sources avec cmake (crate `z3-src`, sans réseau) : une compilation C++ complète à chaque CI froide [D, durée non mesurée] ; `bundled` est un alias déprécié ; `vcpkg` ; `gh-release` télécharge un Z3 précompilé de GitHub pendant la construction (`Z3_SYS_Z3_VERSION`, jeton recommandé contre des 403 aléatoires) |
| `easy-smt` | 0.3.2, 2025-07-24 | sous-processus, SMT-LIB 2 en texte, tout solveur doté d'un mode interactif | MIT OR Apache-2.0 | aucune compilation C++ ; `ContextBuilder::new().with_z3_defaults()`, `.replay_file(Some(File::create("replay.smt2")?))` enregistre toute la session ; journal au niveau TRACE |
| `rsmt2` | 0.16.2, 2022-09-12 | sous-processus | MIT/Apache-2.0 | plus publié depuis 2022 |

**Pertinence et choix pour VIper** [D]. `easy-smt` plus un exécutable externe : pas de C++ à compiler, solveur interchangeable (Z3 ; cvc5 ou Bitwuzla en second avis, d'autant qu'Alive2 a trouvé six bogues de correction dans Z3), et chaque requête est un fichier SMT-LIB que l'on rejoue ailleurs, archive dans le corpus et joint à un rapport. Le prix est une dépendance d'exécution : les tests détectent l'absence du solveur et se replient alors sur l'énumération actuelle, avec un avertissement. MIT, BSD-3 et Apache-2.0 sont compatibles avec GPL-3.0-or-later dans ce sens.

**Réutilisable directement.** `easy-smt` (dépendance) ; les exécutables des solveurs (outils externes, non liés).

**À adapter.** L'encodage de `vir` et des opérations DXIL (sections 6 et 10).

**Coût (estimation).** 0,5 j d'intégration, compris dans la recommandation 1.

**Limites techniques.** Ni NaN multiples ni exceptions IEEE (sans importance ici) ; temps imprévisible sur fma et division.

**Conditions de validation.** Mac (Homebrew) et CI Linux (un job qui installe le solveur et garde le cache de requêtes). Aucun GPU.

---

## 6. Cranelift : Crocus, VeriISLE et Arrival

### 6.1 La méthode

**Problème résolu.** Vérifier automatiquement, règle par règle, les règles d'abaissement d'un sélecteur d'instructions écrit dans un DSL (ISLE) contre des spécifications de l'IR et de l'ISA.

**Fonctionnement.**

- **Crocus** (ASPLOS 2024) [V, prépublication] :
  - *Annotations* : chaque terme ISLE reçoit une `spec` en S-expressions, avec `provide` (effet) et `require` (précondition) ; types : entiers, booléens, bit-vecteurs polymorphes en largeur :
    ```
    (spec (put_in_reg arg)
      (provide (= result (convto 64 arg))))
    ```
  - *Instanciation de types* : chaque règle reçoit un ensemble d'instanciations de son terme racine (`{(t, t) → t | t ∈ {i8, i16, i32, i64}}` pour `iadd` ; plusieurs largeurs de sortie pour les extensions). Inférence en deux passes : unification classique, puis inférence par solveur des largeurs restantes, avec recherche itérative de modèles distincts (interdire le modèle trouvé, redemander).
  - *Deux requêtes.* **Applicabilité** : ∃ entrées . P_LHS ∧ R_LHS ∧ P_RHS. Elle attrape une annotation trop restrictive : un `provide` vacuement faux rendrait l'équivalence vraie par vacuité. **Équivalence** : ∀ entrées . (P_LHS ∧ R_LHS ∧ P_RHS) ⇒ (result_LHS = result_RHS) ∧ R_RHS, niée et envoyée au solveur. Option **distinctness** : exiger plusieurs entrées distinctes qui rendent la règle applicable ; elle a trouvé une règle qui ne s'appliquait jamais.
  - Largeurs étroites : l'IR a 8 à 64 bits, les registres 64 ; on ne compare que les bits bas (`convto` sur `output_reg`), selon l'invariant de Cranelift (bits hauts non spécifiés).
  - Conditions de vérification personnalisées, hypothèses supplémentaires (priorités des règles), contre-exemples réimprimés en syntaxe ISLE, et mode interprète sur entrées concrètes pour tester les annotations elles-mêmes.
  - Bilan : 15 825 lignes de Rust (fourche de Wasmtime) ; 98 règles et 377 instanciations (AArch64, entiers de Wasm 1.0), 349 en moins de 5 min sur un portable ; 136 annotations (≈ 1 000 lignes) ; la CVE x86-64 de 2023 (9,9/10, mode d'adressage) reproduite en moins d'une seconde, une CVE de division AArch64, un bogue de `cls` ; deux nouveaux bogues, une sémantique imprécise, la cause d'un bogue du mid-end. Hors champ : i128, flottants, SIMD, effets de bord et flot de contrôle. Artefact MIT, Z3.
- **VeriISLE dans Wasmtime aujourd'hui** [V, README de `cranelift/isle/veri`, `codegen/src/spec/opt.isle`] : vérifie des *chaînes* de règles (expansions) contre des specs écrites à la main et des specs dérivées de la sémantique ASL d'ARM ; cvc5 par défaut, Z3 pour les expansions marquées `solver_z3` (flottants) ; filtres par règle et par racine ; instanciations comptées dans le rapport ; cache de requêtes publié par la CI ; le mid-end aussi (`--name opt --only-root simplify` : 5 134 instanciations applicables sur 5 134 vérifiées). Le contrat des simplifications est l'égalité exacte des bits, relâchée pour les NaN sous l'état `relax_nan` :
  ```
  (spec (simplify arg)
      (provide
          (if relax_nan
              (all_lanes ((result result) (arg arg)) (fp_equiv! result arg))
              (= result arg))))
  ```
  Une spec flottante porte son domaine : `(spec (f32_add x y) (match (and (not (fp.isNaN x)) (not (fp.isNaN y)) (not (and (fp.isInfinite x) (fp.isInfinite y) (fp_opposite_sign! x y))))) (provide (= result (fold_fadd! x y))))`. Limite déclarée : la relaxation n'est saine que si la valeur réécrite est flottante.
- **Arrival** (OOPSLA 2025) [V, article] : *rule chaining* (composer automatiquement les règles d'une chaîne, d'où 2,6 fois moins de specs intermédiaires à écrire), modèle d'état léger (mémoire, drapeaux, pièges), specs machine dérivées à 93 % de l'ASL d'ARM, flottants par 15 primitives transcrites ligne à ligne du manuel et la théorie FP de SMT-LIB ; 10 807 chemins vérifiés, 27 délais à 4 h, ≈ 10 min sur un poste à 24 fils. Il a trouvé une mauvaise compilation de `sdiv` **que Crocus avait déclarée vérifiée** : le défaut vivait dans une règle auxiliaire d'une chaîne de 12.

**Pertinence pour VIper.** C'est l'analogue le plus proche : un traducteur à règles en Rust, une table déclarative d'opcodes (`vir`), un vérificateur de règles par énumération. Correspondances [D] :

| Crocus / Arrival | VIper |
|---|---|
| spec d'un terme IR | entrée de la table `vir` de l'opcode console |
| spec d'une instruction ISA | sémantique de chaque opération DXIL émise (`fmul`, `fcmp`, `select`, `dx.op` FAbs, FMin, FMad…) |
| instanciation sur i8…i64 | instanciation sur ce qui change la sémantique : wave32/wave64, MODE (dénormaux f32 lus et écrits, arrondi), profil d'hôte (RDNA 2, RDNA 4, WARP), commutateurs de stratégie ; un verdict par instanciation |
| requête d'applicabilité | le défaut « règle vraie par vacuité » de la revue adverse ; à exiger de toute règle et de tout fait |
| `relax_nan` | politique NaN par règle : la charge utile compte-t-elle (sortie relue comme bits) ? |
| hypothèses supplémentaires nommées | le fait mémoire propre à l'hôte de la cinquième règle fausse devient une hypothèse explicite, instanciée par hôte |
| chaînage (Arrival) | les assistants composés de `lower.rs` (garde, faits de `proofs.rs`, passes `bitcode::opt`) : vérifier les atomes ne suffit pas |

**Réutilisable directement.** Le protocole (deux requêtes, modèles distincts, instanciations, cache, contre-exemples réimprimés) et la forme des specs. Le code de Wasmtime est sous Apache-2.0 avec exception LLVM [NV : SPDX non lu ; le `Cargo.toml` de `cranelift-isle-veri` lu ne déclare pas de licence], compatible avec GPL-3.0 dans ce sens, mais le moteur est lié à ISLE : reprendre l'idée, pas le code.

**À adapter.** Les règles de VIper vivent dans le Rust de `lower.rs` et dans les passes DXIL ; seules celles exprimées dans `vir` (`Rule { lhs, rhs, facts }`) sont vérifiables. Il faut : (a) une traduction de `spec::Expr` vers SMT-LIB (l'audit, Q5, la juge mécanique pour l'essentiel) ; (b) la sémantique SMT du sous-ensemble DXIL des gardes ; (c) les faits (`FiniteNonZero`, `NeverTiny`, `Clean`, `Finite`) en préconditions ; (d) le protocole à deux requêtes ; (e) le contre-exemple rendu en bits `u32`, ajouté aux valeurs du banc.

**Coût (estimation).** 3 à 4 j pour (a) à (e) sur les règles actuelles ; 1 j de plus pour les instanciations MODE × hôte × arrondi ; uniformité : section 6.2.

**Limites techniques.** On vérifie un modèle, pas `lower.rs`, tant que l'abaissement livré n'est pas dérivé de la table (A10 de [vir-design.md](../vir-design.md) : les séquences dérivées diffèrent encore) ; garder le test différentiel entre les deux. Le solveur ne dit rien de la performance.

**Conditions de validation.** Mac et CI Linux. La carte seulement pour trancher les hypothèses d'hôte que les contre-exemples font apparaître (section 10.3).

### 6.2 Application : l'uniformité et l'invariance par partition

Une analyse d'uniformité affirme : si les opérandes d'une instruction ont la même valeur dans toutes les lanes actives, son résultat aussi. Pour une opération pure, c'est de la congruence : il suffit de la modéliser par une **fonction non interprétée de tout ce qu'elle lit**, et la logique `QF_UFBV` résout cela très vite [D]. Exemple, la règle fausse « sources uniformes ⇒ résultat uniforme » pour un accumulateur qui lit son ancienne destination :

```smt2
(set-logic QF_UFBV)
; deux lanes actives i et j ; v_mac_f32 lit src0, src1 et l'ancienne destination
(declare-fun mac ((_ BitVec 32) (_ BitVec 32) (_ BitVec 32)) (_ BitVec 32))
(declare-const a_i (_ BitVec 32)) (declare-const a_j (_ BitVec 32))
(declare-const b_i (_ BitVec 32)) (declare-const b_j (_ BitVec 32))
(declare-const d_i (_ BitVec 32)) (declare-const d_j (_ BitVec 32))
(assert (= a_i a_j))                 ; src0 uniforme
(assert (= b_i b_j))                 ; src1 uniforme
(assert (not (= (mac a_i b_i d_i) (mac a_j b_j d_j))))
(check-sat)                          ; sat : d_i ≠ d_j est le contre-exemple
```

Le point qui compte : **la liste des arguments vient de `vir/effects.rs`** (ensembles lus calculés depuis la table, égaux à ceux de l'abaissement), pas d'une seconde description. Les cinq règles fausses se répartissent ainsi [D] : les trois qui redécrivaient la sémantique (ancienne destination d'un accumulateur, nombre lu comme masque, EXEC lu comme donnée) tombent dès que les arguments viennent de la table ; la règle vraie par vacuité tombe à la requête d'applicabilité ; le fait mémoire propre à l'hôte devient une hypothèse nommée. Les opérations qui dépendent de la lane (`v_mbcnt`, index de lane, `v_readlane` à index divergent, EXEC lu comme donnée) reçoivent une sémantique explicite : index de lane en bit-vecteur, EXEC en `(_ BitVec 32)` ou `(_ BitVec 64)`. L'invariance par partition s'instancie comme les types de Crocus : chaque découpage d'un petit groupe (les dix partitions du banc) est une instanciation.

**Coût (estimation).** 4 à 6 j, après que l'analyse d'uniformité lit la table ([10-invariance-par-partition.md](../10-invariance-par-partition.md), point 4). **Validation** : Mac et CI Linux.

---

## 7. Générateurs : Csmith, YARPGen, swarm testing

**Problème résolu.** Produire automatiquement des programmes valides, sans comportement indéfini, qui déclenchent les optimisations, pour un test différentiel entre compilateurs ou niveaux d'optimisation.

**Fonctionnement.**

- **Csmith** (PLDI 2011) [V2] : plus de 325 bogues dans les compilateurs C courants ; programmes sans comportement indéfini ni non spécifié, résultat = somme de contrôle des globales. Selon YARPGen [V] : Csmith insère des vérifications dynamiques (enveloppes arithmétiques sûres, émises à la génération d'après l'article du reconditionnement [V]) et des analyses statiques pour les pointeurs ; YARPGen lui reproche de cacher les motifs optimisables derrière ces vérifications.
- **YARPGen v1** (OOPSLA 2020) [V, article] :
  - comportements indéfinis évités par une analyse entrelacée à la génération : valeurs suivies concrètement (le code est sans boucle), et toute opération qui déclencherait un comportement indéfini est réécrite localement en une opération sûre voisine (`-x` sur `LONG_MIN` devient `+x`). Les réécritures sont vérifiées exhaustivement sur 4 bits et, pour une partie, **par Z3 à pleine largeur** ;
  - *politiques de génération* : contextes arithmétique, logique, bit à bit, multiplicatif, décalages (des sous-arbres restreints à des familles d'opérateurs, pour déclencher les simplifications qui exigent des grappes d'opérateurs) ; constantes (sous-arbres à feuilles toutes constantes ou à moitié, petites magnitudes et voisines de `INT_MAX`, blocs contigus de 1 et de 0, réutilisation d'un tampon de constantes avec négations et compléments) ; tampon de sous-expressions communes ; *parameter shuffling* : les distributions elles-mêmes sont tirées au hasard au début de chaque test (« la même idée que swarm testing, mais plus fine ») ;
  - sortie : hachage des globales, qui doit être identique entre compilateurs et niveaux.
- **YARPGen v2** (PLDI 2023) [V, article] : boucles ; 122 bogues (66 GCC, 28 LLVM, 16 DPC++, 12 ISPC, 2 SDE, 2 Alive2). Évitement statique des comportements indéfinis dans les boucles par suivi concret de valeurs, entre autres en assurant que **toutes les itérations voient les mêmes valeurs** ; entrées et sorties séparées ; opacité obtenue par compilation séparée ; pour ISPC et SYCL, choix aléatoire entre boucles ordinaires et boucles parallèles. Pas de flottants (« YARPGen does not attempt to look for bugs in floating point optimizations »). Apache-2.0 [V, README].
- **Swarm testing** (ISSTA 2012) [V, article] : au lieu d'une configuration unique qui active toutes les fonctionnalités, chaque configuration omet chaque fonctionnalité à pile ou face. Raisons : certaines fonctionnalités suppriment activement des comportements (un `pop` empêche une pile de déborder), et les fonctionnalités se disputent la place dans un test. Sur une semaine, 42 % de façons distinctes de faire planter un ensemble de compilateurs C en plus que la configuration par défaut, très ajustée, de Csmith. Probabilité qu'un ensemble de k fonctionnalités n'apparaisse ensemble dans aucune des n configurations : (1 − 0,5^k)^n ; 100 configurations couvrent à 95 % tout ensemble de 5 fonctionnalités, 1 000 tout ensemble de 8.

**Pertinence pour VIper** [D]. Pour `difftest/gen.rs` :

- **swarm** : à chaque graine, tirer à pile ou face les familles d'opcodes, les formes de flot de contrôle, la densité de valeurs spéciales, la taille de wave, les motifs d'EXEC ; c'est le levier le moins cher ;
- **politiques ciblées sur les points chauds du traducteur** : contexte « produit legacy » dont les facteurs viennent du domaine de `proofs.rs` (constantes finies non nulles, entiers convertis, valeurs absolues, saturations), pour exercer `LARP_LEGACY_MUL_PROOFS` dans les deux sens ; contexte « valeurs spéciales » (opérandes tirés des 24 valeurs du banc et des bornes des dénormaux) ; contexte « uniformité » (chaînes SALU, `v_readfirstlane`, sauvegarde et restauration d'EXEC) ; contexte « partition » (opérations entre lanes) ; et l'entrée de `v_fma_f32`/`v_fmac_f32` dans le générateur (14,5 % du titre, exclus aujourd'hui) ;
- **la méthode d'évitement de YARPGen v2** (suivi concret de valeurs, toutes les itérations voient les mêmes valeurs) pour des accès mémoire en bornes et des boucles finies, sans que le traducteur puisse le voir ;
- **réécritures d'évitement vérifiées comme des règles** (exhaustivement en petite largeur, puis SMT), comme YARPGen.

**Réutilisable directement.** Rien en code : Csmith (C++, licence maison, `NOASSERTION` pour GitHub [V]) et YARPGen (C++, Apache-2.0) visent C et C++.

**À adapter.** Les politiques ci-dessus dans `gen.rs`. Pour juger leur effet, il faut une mesure de couverture du traducteur par le fuzzer (absente, audit Q5) : `cargo llvm-cov` sur une campagne fixe [D].

**Coût (estimation).** Swarm : 0,5 à 1 j ; trois ou quatre politiques : 2 à 3 j ; mesure de couverture : 0,5 j.

**Limites techniques.** Une politique encode une connaissance du traducteur : elle se périme quand le traducteur change ; seul le compte des constats et de la couverture par campagne dit si elle sert.

**Conditions de validation.** Mac et CI Linux : comparer, à budget égal (par exemple 20 000 graines), constats et couverture avec et sans swarm et politiques.

---

## 8. Réduction de cas de test

**Problème résolu.** Réduire un programme qui fait échouer un test à un plus petit qui échoue de la même façon, sans le rendre invalide.

**Fonctionnement.**

- **Delta debugging** (Zeller et Hildebrandt, TSE 2002) [V2] : `ddmin` découpe l'entrée en parties de plus en plus fines et retire celles dont l'absence garde l'échec ; résultat 1-minimal (retirer un seul élément restant fait disparaître l'échec) ; pire cas O(n²) tests.
- **C-Reduce** (PLDI 2012) [V2] : transformations propres au C branchées dans une boucle de réduction ; pose le *problème de validité* : un réducteur peut introduire un comportement indéfini qui fait « échouer » le test pour une autre raison.
- **Perses** (ICSE 2018) [V2] : réduction guidée par la grammaire (seuls des candidats syntaxiquement valides) ; environ 23 % du temps de DD, 47 % de celui de DD hiérarchique, 38 à 60 % de celui de C-Reduce sur C.
- **Hypothesis**, « internal reduction » (ECOOP 2020) [V2] : réduire la **séquence des choix aléatoires** du générateur plutôt que le programme ; tout cas réduit est un cas que le générateur aurait pu produire, donc valide. **GReduce** (arXiv 2024) [V] : même idée sur la trace d'exécution du générateur ; meilleur que Perses, T-PDD et Hypothesis sur cinq bancs selon ses auteurs.
- **spirv-fuzz** (section 3) : delta debugging sur la séquence de transformations rejouée depuis l'original, validité gratuite. **Reconditionnement** (section 3) : réappliquer l'évitement des comportements indéfinis après chaque étape de réduction.

**Le réducteur de VIper** [V, `difftest/reduce.rs`] : delta debugging sur l'arbre de `gen.rs`, par tours de quatre étapes dans un ordre fixe (dispatch, listes d'instructions par moitiés jusqu'à l'unité, régions simplifiées, sources à 0 puis 1), validité par `valid`, minimum local, 3 000 essais au plus. C'est déjà un réducteur guidé par la structure, à la Perses.

**Pertinence pour VIper** [D]. (1) Si le métamorphique arrive (section 3), réduire les séquences de transformations : gratuit. (2) Réduire les choix du générateur (Hypothesis, GReduce) donnerait des entrées de corpus sous forme de graine plus choix, toujours valides ; utile seulement si le réducteur arborescent bute sur des « refused » ou des « invalid ». (3) Reconditionnement : si un pas de réduction crée un programme `known` (dénormaux, lecture de première lane, boucle hors limite) qui masque le défaut d'origine, le pas doit être refusé ; vérifier que le prédicat d'échec compare la **sorte** du désaccord, pas seulement sa présence.

**Réutilisable directement.** Rien en code.

**Coût (estimation).** Réduction par séquences : comprise dans la section 3. Réduction sur les choix : 3 à 5 j.

**Limites techniques.** Tout réducteur donne un minimum local ; la qualité dépend de la granularité des étapes.

**Conditions de validation.** Mac et CI Linux : rejouer le corpus (`the_corpus_keeps_its_verdicts`) et comparer la taille des réductions.

---

## 9. Autres travaux pertinents

- **Validation de traduction.** Pnueli, Siegel et Singerman (TACAS 1998) [V2] : valider chaque traduction produite plutôt que le traducteur. Necula (PLDI 2000) [V2] : infrastructure de validation de traduction pour GCC ; le détail de sa méthode (évaluation symbolique, relation de simulation) n'a pas été lu [NV]. Alive2 en est la forme bornée moderne, arm-tv la forme « relever le code machine puis vérifier » (section 4). **Pour VIper** [D] : valider chaque programme du dump plutôt que chaque règle, en relevant le DXIL émis dans `vir` et en prouvant par SMT l'équivalence avec le programme console sur les régions sans boucle. Couvre toutes les entrées des vrais programmes du titre, mais exige un relèveur DXIL et la sémantique de tout ce que `lower.rs` émet. Coût 15 à 30 j (estimation) ; plus tard.
- **Synthèses.** Chen et al., « A Survey of Compiler Testing », ACM Computing Surveys 53(1), 2020 [V2] ; « A Survey of Modern Compiler Fuzzing », arXiv 2306.06884 [V2].
- **Fuzzing guidé par la couverture.** GrayC (ISSTA 2023) [V2] : mutations de programmes C guidées par la couverture (libFuzzer), transformées pour donner une sortie comparable entre compilateurs ; 30 bogues confirmés. **Pour VIper** [D] : la couverture sert d'abord de **mesure** (section 7) ; le guidage par couverture convient à la robustesse du décodeur (paniques) plus qu'à la sémantique, que le générateur structuré couvre mieux.
- **Compilateurs GPU.** CLsmith (PLDI 2015) [V2] : générateur OpenCL plus test EMI (code mort par construction injecté) ; plus de 50 bogues sur 21 configurations. GraphicsFuzz et spirv-fuzz (section 3) ; GLSLsmith et WGSLsmith (reconditionnement) ; DarthShader (CCS 2024) [V2] : fuzzing des traducteurs WebGPU (naga, tint), qui ont émis du SPIR-V incorrect. Aucun travail publié de test différentiel ou de validation de traduction visant DXIL vers les compilateurs AMD n'a été trouvé [V2, une recherche].
- **Conformité.** La CTS Vulkan calcule pour chaque fonction intégrée l'**intervalle** des résultats admis (`tcu::Interval`, `glsBuiltinPrecisionTests.cpp`), à partir des bornes en ULP de chaque opération [V2]. DXC a des tests d'exécution D3D12 pilotés par tables [V, répertoire `tools/clang/unittests/HLSLExec`] : `ShaderOpArith.xml`, `ShaderOpArithTable.xml`, avec par ligne `Validation.Type` (`Epsilon`, `ulp`, `Relative`), `Validation.Tolerance`, `Validation.Input1..3`, `Validation.Expected1..2` (valeurs spéciales comprises, par exemple `-denorm`), `ShaderOp.Text`, `ShaderOp.Target` (`cs_6_0`…`cs_6_9`), `ShaderOp.Arguments`, parfois `Warp.Version`. Licence NCSA (GPL-compatible). **Pour VIper** [D] : (1) le format de tables de DXC est le bon modèle pour les sondes de `viper-probe` (une ligne = une opération, des entrées, un mode de validation), avec un mode `exact` en bits ; (2) l'intervalle de la CTS se transpose en **oracle ensembliste** : là où D3D laisse une liberté (`FMad` fusionné ou non, dénormaux `any`), l'interprète DXIL rend l'ensemble des résultats admis, et le traducteur est juste si le résultat console vaut **chacun** d'eux (section 10.2).

---

## 10. Le produit legacy, les dénormaux et `fma` en SMT-LIB

### 10.1 Ce que disent les sources

**Le guide ISA RDNA 2 n'a pas pu être lu** (amd.com sans réponse, copie de techpowerup refusée) : le signe du zéro de `V_MUL_LEGACY_F32` n'est pas vérifié à la source primaire. Sources secondaires :

| Source | Ce qu'elle dit | Étiquette |
|---|---|---|
| LLVM `main`, `test/Transforms/InstCombine/AMDGPU/fmul_legacy.ll` | `fmul.legacy(x, 0.0)` et `fmul.legacy(-0.0, y)` se simplifient en **+0.0** ; `test_const` : « Do NOT combine […] Legacy returns +0; IEEE fmul returns -0. Sign-of-zero mismatch. » ; repli en `fmul` seulement avec `nsz` (`test_const_nsz`, `test_finite_assumed_nsz`) | [V] |
| Le même fichier à un commit antérieur (`e2dfba68`) | `test_const` : « Combine to fmul because the constant is finite and non-zero » et `test_finite_assumed` repliait aussi : **LLVM a eu la faute du signe du zéro**, corrigée depuis (date du correctif non lue) | [V] |
| NIR, `fmulz`/`ffmaz` | ±0 sans `SIGNED_ZERO_PRESERVE`, **+0** avec ; pliage constant à `0.0` ; `ffmaz` = `+0 + src2` | [V] |
| ROCm `rocm-systems` PR 15588 (`rocjitsu`) | « a zero source gives +0 », même avec Inf ou NaN de l'autre côté ; un dénormal compte comme zéro **seulement quand l'entrée est vidée** | [V, la PR ne cite pas le guide ISA] |
| PR d'émulateurs et de traducteurs tiers (AnyPS5, VIctory, Leonida) | affirmations contradictoires sur les dénormaux (lus comme zéros ou non) et, pour une, un −0 observé sur un pilote Radeon par un autre chemin ; une PR introuvable (404) | [NV] |

Conclusion [D] : **+0**, cohérent dans trois sources indépendantes et avec le choix actuel de VIper (`vir/rules.rs`, `lower.rs` : `select(z, +0, a*b)`). L'interaction avec les dénormaux reste ouverte : le test de zéro se fait-il avant ou après la mise à zéro des entrées ? `rocjitsu` dit après ; il faut le guide AMD.

**Peut-on le mesurer sur la carte ?** [D] Pas par D3D12 : aucune des formes que VIper sait émettre n'est repliée en `v_mul_legacy_f32` par le pilote Windows (mesure de VIper, [03-traducteur.md](../03-traducteur.md)), on ne sait donc pas faire exécuter cette instruction à la RX 6700 XT par ce chemin. Restent le guide AMD (à relire quand amd.com répond), un démarrage Linux où un compilateur ouvert émet l'instruction pour `fmulz` (non vérifié ici que RADV le fasse sur GFX10.3 [NV]), ou la console.

### 10.2 Encodage

Conventions : `Float32` = `(_ FloatingPoint 8 24)` ; dénormaux vidés vers le **zéro du même signe**, règle de D3D (« Denorms MUST be flushed to sign-preserved zero on input and output of any floating point mathematical operation », spécification fonctionnelle D3D11.3, 3.1.3 [V]) et de `PreserveSign` dans Alive2 ; MODE de la console en paramètres. Sorties comparées avec `=` (structurel), jamais avec `fp.eq` : avec `fp.eq`, NaN ≠ NaN donne un faux contre-exemple, et −0 = +0 masque exactement l'erreur que l'on cherche.

```smt2
(set-logic QF_FP)
(define-fun pz () Float32 (_ +zero 8 24))
(define-fun nz () Float32 (_ -zero 8 24))

; un dénormal devient le zéro de son signe
(define-fun flush ((x Float32)) Float32
  (ite (fp.isSubnormal x) (ite (fp.isNegative x) nz pz) x))
(define-fun flush_if ((on Bool) (x Float32)) Float32 (ite on (flush x) x))

; console : v_mul_legacy_f32 sous MODE (daz : entrées vidées, ftz : sortie vidée)
; ordre « vidage puis test de zéro » : celui de rocjitsu, non vérifié au guide AMD
(define-fun mul_legacy ((daz Bool) (ftz Bool) (a Float32) (b Float32)) Float32
  (let ((a1 (flush_if daz a)) (b1 (flush_if daz b)))
    (flush_if ftz (ite (or (fp.isZero a1) (fp.isZero b1)) pz (fp.mul RNE a1 b1)))))

; hôte DXIL : chaque opération a ses propres choix (fp32-denorm-mode = any)
(define-fun h_mul ((d Bool) (o Bool) (x Float32) (y Float32)) Float32
  (flush_if o (fp.mul RNE (flush_if d x) (flush_if d y))))
(define-fun h_is0 ((d Bool) (x Float32)) Bool (fp.eq (flush_if d x) pz))
; FMin de D3D : le non-NaN l'emporte ; sélection explicite, pas fp.min
(define-fun h_min ((x Float32) (y Float32)) Float32
  (ite (fp.isNaN x) y (ite (fp.isNaN y) x (ite (fp.lt x y) x y))))

; les gardes que lower.rs sait émettre (legacy_mul)
(define-fun g_minabs ((d1 Bool) (d2 Bool) (o2 Bool) (a Float32) (b Float32)) Float32
  (ite (h_is0 d1 (h_min (fp.abs a) (fp.abs b))) pz (h_mul d2 o2 a b)))
(define-fun g_or ((d1 Bool) (d3 Bool) (d2 Bool) (o2 Bool) (a Float32) (b Float32)) Float32
  (ite (or (h_is0 d1 a) (h_is0 d3 b)) pz (h_mul d2 o2 a b)))
(define-fun g_masked ((d1 Bool) (d3 Bool) (d2 Bool) (o2 Bool) (a Float32) (b Float32)) Float32
  (h_mul d2 o2 (ite (h_is0 d3 b) pz a) (ite (h_is0 d1 a) pz b)))
```

La requête pour une forme et une instanciation :

```smt2
(declare-const a Float32) (declare-const b Float32)
(declare-const daz Bool) (declare-const ftz Bool)   ; MODE console
(declare-const d1 Bool) (declare-const d2 Bool) (declare-const o2 Bool) (declare-const d3 Bool)
; instanciation « hôte preserve, console garde les dénormaux » :
(assert (and (not daz) (not ftz) (not d1) (not d2) (not o2) (not d3)))
(assert (not (= (mul_legacy daz ftz a b) (g_masked d1 d3 d2 o2 a b))))
(check-sat)
(get-value (a b))
```

Attendu [D, non exécuté] : `sat` pour `masked` avec un modèle du type a = 1,0, b = −0 (le contre-exemple déjà trouvé par `vir/rules.rs`), `unsat` pour `minabs` et `or` dans cette instanciation. Les autres instanciations : hôte `ftz` avec console `daz` ; puis **hôte libre opération par opération** (aucune contrainte sur d1, d2, o2, d3). Dans cette dernière, `minabs` doit être `sat` avec a dénormal et b normal quand la comparaison vide le dénormal et pas la console : la console rend un petit produit, l'hôte +0 [D]. C'est le cas que `proofs.rs` déclare non couvert (« What the compare of a zero test and the product read differently of one denormal is not covered »). Le modèle rendu devient une sonde de `viper-probe` : sur la RX 6700 XT, dans le mode dénormal par défaut du DXIL émis, la comparaison et le produit traitent-ils un dénormal de la même façon ?

Le reste de ce que `lower.rs` émet s'encode de la même manière :

- **forme `fast`** (`fmul` avec les cinq drapeaux) : sémantique poison d'Alive-FP, ρ = ¬(isNaN(a) ∨ isNaN(b) ∨ isNaN(a·b) ∨ isInf(…)) et signe du zéro libre (`nsz`) ; la requête est `sat` dès les premières valeurs : jamais exacte, comme documenté ;
- **constante finie non nulle K** : `(ite (h_is0 d b) pz (h_mul d2 o2 K b))`, avec `(assert (and (fp.isNormal K) …))` ou la valeur de K ;
- **même source** `x * x` : `(h_mul d2 o2 a a)` contre `(mul_legacy daz ftz a a)` ;
- **faits de `proofs.rs`** en préconditions : `Clean(a)` = `(or (fp.isNaN a) (not (fp.isNegative a)))`, `Finite(a)` = `(not (or (fp.isNaN a) (fp.isInfinite a)))`, `NeverTiny(a)` = `(or (fp.isNaN a) (fp.isInfinite a) (fp.isNormal a))`, `FiniteNonZero(a)` ; avec la requête d'applicabilité de Crocus avant chaque requête d'équivalence ;
- **charge utile des NaN** quand une sortie est relue comme bits : déclarer les entrées en bits (`(declare-const ab (_ BitVec 32))`, `a` = `((_ to_fp 8 24) ab)`) et la sortie aussi (`(declare-const rb (_ BitVec 32))`, `(assert (= ((_ to_fp 8 24) rb) r))`) : pour un r non NaN, `rb` est unique ; pour un NaN, `rb` est n'importe quel motif NaN, c'est-à-dire « charge utile libre », la lecture la plus prudente quand D3D ne garantit rien ;
- **arrondi** : un `(declare-const rm RoundingMode)` à la place de `RNE` prouve la règle pour les cinq modes, ou on fixe celui du MODE console ; avec RTN, +0 + −0 = −0, ce qui change `ffmaz` (`+0 + src2`) quand src2 = −0.

### 10.3 « `fma` et `mul` puis `add` diffèrent »

```smt2
(set-logic QF_FP)
(declare-const a Float32) (declare-const b Float32) (declare-const c Float32)
(assert (not (= (fp.fma RNE a b c)
                (fp.add RNE (fp.mul RNE a b) c))))
(check-sat)                 ; sat
(get-value (a b c))
```

`=` exclut le faux contre-exemple « un NaN », et distingue +0 et −0. Un témoin calculé à la main [D, non issu d'un solveur] : a = 1 + 2^−13 (`0x3F800400`), b = 1 − 2^−13 (`0x3F7FF800`), c = −1 (`0xBF800000`). Le produit exact vaut 1 − 2^−26 ; arrondi au plus proche en f32 (pas de 2^−24 sous 1), il vaut 1,0, et `mul` puis `add` donne +0 ; `fma` donne exactement −2^−26 (`0xB2800000`). Pour la question réelle de VIper (`v_fma_f32` console, fusionné, traduit en `dx.op` `FMad` que le pilote du propriétaire a compilé en `v_mul_f32` + `v_add_f32`, sondes 3 et 34) :

```smt2
(declare-const fused Bool)  ; liberté de l'hôte : FMad fusionné ou non
(define-fun h_fmad ((f Bool) (a Float32) (b Float32) (c Float32)) Float32
  (ite f (fp.fma RNE a b c) (fp.add RNE (fp.mul RNE a b) c)))
; console, variante legacy (ffmaz de NIR, v_fma_legacy_f32 de GFX10.3 si c'est bien elle)
(define-fun fma_legacy ((a Float32) (b Float32) (c Float32)) Float32
  (ite (or (fp.isZero a) (fp.isZero b)) (fp.add RNE pz c) (fp.fma RNE a b c)))
(assert (not (= (fp.fma RNE a b c) (h_fmad fused a b c))))
```

Pour obtenir des contre-exemples lisibles plutôt que des NaN ou des débordements, ajouter des contraintes de classe (`fp.isNormal` sur les trois) ou interroger par paliers avec `check-sat-assuming` (d'abord des valeurs normales d'exposant proche, puis on élargit) [D]. Pour mesurer à quel point c'est fréquent, le solveur n'aide pas : c'est une question de distribution des entrées, que le banc ou la carte tranchent. Une requête `fma` est parmi les plus coûteuses (multiplieur 24 × 24 et alignement à trois opérandes) : délai explicite et verdict `unknown` traité à part.

---

## 11. Recommandations pour VIper

Classées par rapport valeur sur coût. Coûts : estimations en jours-agent.

**Adopter maintenant**

| Rang | Action | Coût | Où valider | Raison |
|---|---|---|---|---|
| 1 | **Vérificateur SMT des règles de `vir`** : `spec::Expr` et le sous-ensemble DXIL des gardes vers SMT-LIB, faits en préconditions, **requête d'applicabilité puis d'équivalence** (Crocus), instanciations MODE × hôte × arrondi, contre-exemples en bits versés dans les valeurs du banc, fichiers de rejeu, cache par hachage ; `easy-smt` + `z3`, cvc5 ou Bitwuzla en second avis ; `unknown` et délai = « non prouvé » | 3 à 5 j | Mac, CI Linux | `vir/rules.rs` se déclare test et pas preuve ; le produit legacy pèse 13,55 % du titre ; la requête d'applicabilité ferme la classe « vraie par vacuité » ; tout est QF et petit |
| 2 | **Modéliser les libertés de l'hôte** (dénormaux par opération, `FMad` fusionné ou non, `fast` comme poison, NaN libre) et **transformer chaque contre-exemple qui en dépend en sonde** `viper-probe` | 1 à 2 j, puis une campagne | Mac, CI ; carte | Seul moyen de savoir quelles hypothèses d'hôte portent l'exactitude des gardes et des preuves ; couvre le cas « comparaison et produit lisent différemment un dénormal » que `proofs.rs` laisse ouvert |
| 3 | **Swarm et politiques dans `gen.rs`**, avec `v_fma_f32`/`v_fmac_f32` et une mesure de couverture | 3 à 4,5 j | Mac, CI | 42 % de constats en plus dans l'étude d'origine ; ouvre au fuzzer 14,5 % du titre aujourd'hui exclus |
| 4 | **Statistiques à la shader-db et saut par hachage à la LNT** dans `viper-lab report --baseline` | 1 à 2 j | Mac, CI ; machine du propriétaire | Résume l'effet sur la population touchée ; un DXIL inchangé n'est ni recompilé ni remesuré |
| 5 | **Tests à motifs à la ACO** sur le DXIL émis et sur les listings RGA | 1 à 2 j | Mac, CI ; Windows du propriétaire | Rend régressives les propriétés de performance (le raccourci par constante est resté éteint sans que rien le signale) |

**Plus tard**

| Rang | Action | Coût | Condition | Raison |
|---|---|---|---|---|
| 6 | Uniformité et partition en SMT (`QF_UFBV`), arguments tirés de `vir/effects.rs`, instanciations wave32/wave64 et partitions | 4 à 6 j | l'analyse d'uniformité lit la table | Fait de la revue adverse un contrôle mécanique |
| 7 | Métamorphique à la spirv-fuzz sur les programmes réels : valeurs opaques, préconditions et faits, rejeu, réduction et déduplication par types | 6 à 9 j | recommandation 1 faite (chaque transformation est vérifiée comme règle) | Teste le code du titre et le pilote sans oracle console ; attaque les analyses par l'opacité |
| 8 | Sémantique SMT du sous-ensemble LLVM 3.7 et `dx.op` touché par `bitcode::opt`, pour vérifier ces passes comme des règles | 3 à 5 j | après 1 | Les réécritures réelles vivent là, hors de `vir` (audit, Q5) |
| 9 | Chaînage à la Arrival des assistants de `lower.rs` | à chiffrer | abaissement dérivé de `vir` | Une règle juste seule peut être fausse composée (`sdiv`) |
| 10 | Statistiques de temps à la LNT pour `cardtimes` (Mann-Whitney ou bootstrap, seuils issus d'un A/A) | 2 à 3 j | mesures répétées par l'agent Codex | Voir [recherche-mesure.md](recherche-mesure.md) |
| 11 | Validation de traduction par programme : relever le DXIL émis dans `vir`, prouver les régions sans boucle | 15 à 30 j | 1, 8 et un relèveur DXIL | Couvre toutes les entrées des vrais programmes, pas seulement les règles |
| 12 | Réduction sur les choix du générateur (Hypothesis, GReduce) | 3 à 5 j | le réducteur arborescent bute sur des refus | Validité par construction |

**Jamais**

- **Déployer un serveur LNT** : lourd (Python, base, interface) pour un seul utilisateur ; son format et sa décision suffisent.
- **Alive2 sur le DXIL** : bitcode LLVM 3.7, opérations en appels `dx.op.*` sur-approximés, construction C++ liée à LLVM ; un contrôle croisé ponctuel sur une forme réécrite à la main reste possible.
- **Un oracle à tolérance** (histogrammes d'images de GraphicsFuzz, `TOLERANCE` d'Amber) pour juger le traducteur : l'oracle de VIper est bit à bit ; les libertés de l'hôte se modélisent comme des ensembles admis, pas comme des tolérances.
- **Reprendre le code** de GraphicsFuzz (archivé), spirv-fuzz, Csmith ou YARPGen : autres langages, autres IR.
- **Compter un `unknown` ou un délai comme une preuve**, ou modéliser D3D et AMD avec `fp.min`, `fp.max`, `fp.to_ubv` de SMT-LIB.
- **Le crate `z3` en `vendored` ou `gh-release` dans la CI par défaut** : compilation C++ de Z3 à chaque CI froide, ou téléchargement d'un binaire pendant `cargo build` ; le sous-processus suffit.

---

## 12. Ce qui n'a pas pu être vérifié

- **Le guide ISA RDNA 2** (et RDNA 3) : amd.com sans réponse à quatre essais, techpowerup 403. Le signe du zéro, l'ordre entre mise à zéro des entrées et test de zéro, et la sémantique de VOP3 `0x140` (fusionnée ou non) restent à lire à la source.
- **Mesa** : lu par le miroir Fuchsia de `main` (date inconnue) ; la règle `fmulz(a(is_finite), b(is_finite)) → fmul` est à confirmer sur la branche réelle ; la MR 26569 (`has_fmulz_no_denorms`, matériel concerné) et `report-fossil.py` n'ont pas été lus (Anubis) ; `report.py` seulement par son correctif de 2018.
- **Licences** : LNT et Csmith (`NOASSERTION` pour GitHub), Wasmtime (SPDX non lu), shader-db (dépôt inaccessible).
- **Installation des solveurs** : contenu des roues `z3-solver` et `bitwuzla` (exécutable ou liaisons seulement), existence et version des paquets apt `z3` et `cvc5`, roue `cvc5` ; durée d'une compilation `vendored` de Z3.
- **`fp.min`/`fp.max` sur (−0, +0)** dans la théorie : renvoyés à l'article de référence, non lu.
- **Articles lus par des sources secondaires seulement** : Csmith, C-Reduce, Perses, Hypothesis, delta debugging, Pnueli et al., Necula, les synthèses, GrayC, CLsmith, DarthShader, arm-tv, la CTS Vulkan.
- **Que RGA tourne en CI Windows** sans pilote AMD installé ; **que RADV émette `v_mul_legacy_f32` pour `fmulz` sur GFX10.3**.
- **Aucune requête SMT de ce document n'a été exécutée** : les verdicts « attendus » de la section 10 sont des déductions, le témoin `fma` un calcul à la main.

---

## Sources

LNT et llvm-test-suite :
- LNT, concepts : https://llvm.org/docs/lnt/concepts.html
- LNT, format des données : https://llvm.org/docs/lnt/importing_data.html
- LNT, décision : https://github.com/llvm/llvm-lnt/blob/main/lnt/server/reporting/analysis.py
- Dépôt LNT : https://github.com/llvm/llvm-lnt
- Guide de la llvm-test-suite : https://llvm.org/docs/TestSuiteGuide.html

Mesa :
- `nir_opt_algebraic.py` (miroir) : https://fuchsia.googlesource.com/third_party/mesa/+/main/src/compiler/nir/nir_opt_algebraic.py
- `nir_opcodes.py` (miroir) : https://fuchsia.googlesource.com/third_party/mesa/+/main/src/compiler/nir/nir_opcodes.py
- `nir_search_helpers.h` (miroir) : https://fuchsia.googlesource.com/third_party/mesa/+/main/src/compiler/nir/nir_search_helpers.h
- `algebraic_tests.cpp` (miroir) : https://fuchsia.googlesource.com/third_party/mesa/+/main/src/compiler/nir/tests/algebraic_tests.cpp
- Tests ACO, README (miroir) : https://fuchsia.googlesource.com/third_party/mesa/+/main/src/amd/compiler/tests/README.md
- Tests ACO, `test_optimizer.cpp` (miroir) : https://fuchsia.googlesource.com/third_party/mesa/+/main/src/amd/compiler/tests/test_optimizer.cpp
- MR 26569 (non lue) : https://gitlab.freedesktop.org/mesa/mesa/-/merge_requests/26569
- Notes NIR : https://www.gfxstrand.net/faith/projects/mesa/nir-notes/
- shader-db (non lu) : https://gitlab.freedesktop.org/mesa/shader-db
- Statistiques de `report.py` (correctif de 2018) : https://go.mail-archive.com/mesa-dev@lists.freedesktop.org/msg202174.html
- Fossilize : https://github.com/ValveSoftware/Fossilize

GraphicsFuzz, spirv-fuzz, Amber, reconditionnement :
- Donaldson et al., OOPSLA 2017 : https://www.doc.ic.ac.uk/~afd/papers/2017/OOPSLA.pdf
- Donaldson et al., PLDI 2021 : https://www.doc.ic.ac.uk/~afd/homepages/papers/pdfs/2021/PLDI.pdf
- Dépôt GraphicsFuzz (archivé) : https://github.com/google/graphicsfuzz
- SPIRV-Tools, `source/` : https://github.com/KhronosGroup/SPIRV-Tools/tree/main/source
- Amber : https://github.com/google/amber ; https://github.com/google/amber/blob/main/docs/amber_script.md
- Lecoeur, Mohsin, Donaldson, PLDI 2023 : https://www.doc.ic.ac.uk/~afd/papers/2023/PLDI.pdf
- WGSLsmith : https://github.com/wgslsmith/wgslsmith

Alive2, Alive-FP, arm-tv :
- Lopes et al., PLDI 2021 : https://users.cs.utah.edu/~regehr/alive2-pldi21.pdf
- Alive2 : https://github.com/AliveToolkit/alive2 (`README.md`, `LICENSE`, `ir/attrs.h`, `ir/instr.cpp`)
- Menendez, Nagarakatte, Gupta, SAS 2016 : https://people.cs.rutgers.edu/~sn349/papers/alive-fp-sas16.pdf
- arm-tv, OOPSLA 2025 : https://www-old.cs.utah.edu/~regehr/papers/arm-tv.pdf
- RFC LLVM sur `denormal-fp-math` : https://discourse.llvm.org/t/rfc-stronger-guarantees-for-denormal-fp-math/79792

SMT-LIB, solveurs, crates :
- Théorie FloatingPoint : https://smt-lib.org/theories-FloatingPoint.shtml
- Guide Z3, flottants : https://microsoft.github.io/z3guide/docs/theories/IEEE%20Floats/
- Crate `z3` : https://crates.io/crates/z3 ; README de `z3-sys` : https://github.com/prove-rs/z3.rs/blob/master/z3-sys/README.md
- `easy-smt` : https://crates.io/crates/easy-smt ; https://github.com/elliottt/easy-smt
- `rsmt2` : https://crates.io/crates/rsmt2
- Bitwuzla : https://bitwuzla.github.io/ ; https://bitwuzla.github.io/docs/install.html
- cvc5 : https://cvc5.github.io/downloads.html
- `z3-solver` : https://pypi.org/project/z3-solver/
- SMT-COMP 2025, QF_FP : https://smt-comp.github.io/2025/results/qf_fp-single-query

Cranelift :
- VanHattum et al., ASPLOS 2024 (prépublication) : https://cs.wellesley.edu/~avh/veri-isle-preprint.pdf ; artefact : https://doi.org/10.5281/zenodo.10433722
- VeriISLE : https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/isle/veri/README.md
- Contrat des simplifications : https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/codegen/src/spec/opt.isle
- `Cargo.toml` du vérificateur : https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/isle/veri/veri/Cargo.toml
- PR Wasmtime 9178 (archive Zulip) : https://bytecodealliance.github.io/zulip-archive/stream/225357-git-wasmtime/topic/wasmtime.20.2F.20PR.20.239178.20ISLE.3A.20upstream.20prototype.20ISLE.20verifie.2E.2E.2E.html
- McLoughlin et al., OOPSLA 2025 (Arrival) : https://www.contrib.andrew.cmu.edu/~bparno/papers/arrival.pdf

Générateurs et réduction :
- Csmith, PLDI 2011 : https://www-old.cs.utah.edu/~regehr/papers/pldi11-preprint.pdf ; dépôt : https://github.com/csmith-project/csmith
- YARPGen : https://github.com/intel/yarpgen ; OOPSLA 2020 : https://users.cs.utah.edu/~regehr/yarpgen-oopsla20.pdf ; PLDI 2023 : https://www-old.cs.utah.edu/~regehr/pldi23.pdf
- Swarm testing, ISSTA 2012 : https://users.cs.utah.edu/~regehr/papers/swarm12.pdf
- Zeller et Hildebrandt, TSE 2002 : https://www.st.cs.uni-saarland.de/papers/tse2002/
- C-Reduce, PLDI 2012 : https://www-old.cs.utah.edu/~regehr/papers/pldi12-preprint.pdf
- Perses, ICSE 2018 : https://web.cs.ucdavis.edu/~su/publications/perses.pdf
- MacIver et Donaldson, ECOOP 2020 : https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.ECOOP.2020.13
- GReduce : https://arxiv.org/abs/2402.04623

Autres :
- Pnueli, Siegel, Singerman, TACAS 1998 : https://doi.org/10.1007/BFb0054170
- Chen et al., ACM CSUR 2020 : https://tjusail.github.io/people/chenjunjie/files/CSUR20.pdf
- « A Survey of Modern Compiler Fuzzing » : https://arxiv.org/abs/2306.06884
- GrayC : https://srg.doc.ic.ac.uk/projects/grayc/
- CLsmith, PLDI 2015 : https://multicore.doc.ic.ac.uk/publications/clsmith-pldi-15.html
- DarthShader : https://arxiv.org/abs/2409.01824
- CTS Vulkan, précision : https://fuchsia.googlesource.com/third_party/vulkan-cts/+/refs/heads/main/modules/glshared/glsBuiltinPrecisionTests.cpp
- DXC, tests d'exécution : https://github.com/microsoft/DirectXShaderCompiler/tree/main/tools/clang/unittests/HLSLExec ; licence : https://github.com/microsoft/DirectXShaderCompiler/blob/main/LICENSE.TXT
- DXIL : https://github.com/microsoft/DirectXShaderCompiler/blob/main/docs/DXIL.rst
- Spécification fonctionnelle D3D11.3 : https://microsoft.github.io/DirectX-Specs/d3d/archive/D3D11_3_FunctionalSpec.htm

Produit legacy :
- LLVM, `fmul_legacy.ll` (`main`) : https://github.com/llvm/llvm-project/blob/main/llvm/test/Transforms/InstCombine/AMDGPU/fmul_legacy.ll
- Le même à `e2dfba68` : https://llvm.googlesource.com/llvm-project/+/e2dfba68a0c3e1bf2edfef4eab32fbeb46d36cf1/llvm/test/Transforms/InstCombine/AMDGPU/fmul_legacy.ll
- ROCm `rocm-systems` PR 15588 : https://github.com/ROCm/rocm-systems/pull/15588
- Guide ISA RDNA 2 (non lu) : https://www.amd.com/content/dam/amd/en/documents/radeon-tech-docs/instruction-set-architectures/rdna2-shader-instruction-set-architecture.pdf
