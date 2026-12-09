# Recherche : autotuning et découverte automatique d'optimisations

Annexe de recherche de la [documentation de VIper](../README.md) pour la phase « boucle d'autotuning » du laboratoire : générer des variantes de traduction, vérifier préconditions et sémantique (fuzzing différentiel, interprètes, SMT), produire le DXIL, relever les statistiques du compilateur du pilote, mesurer sur la carte quand c'est possible, classer, stocker, proposer de nouvelles hypothèses. Domaine couvert : l'autotuning et la découverte automatique d'optimisations (combinaisons de commutateurs, mais aussi nouvelles transformations locales, ordonnancements et formes d'émission). **Rien de ce document n'est implémenté.**

Recherche du 2026-12-09, sur le Mac de travail : lecture d'articles, de documentation et de code publics ; aucun binaire téléchargé ni exécuté ; ni Windows, ni carte AMD, ni fichiers du jeu. Étiquettes, reprises de l'[annexe sourcée](../research-architectures.md) :

- **[V]** vérifié cette session dans une source primaire (article, documentation officielle, code source) ;
- **[S]** source secondaire seulement (résumé de moteur de recherche, page de conférence, cours, notice bibliographique) ;
- **[M]** de mémoire, non vérifié cette session ;
- **[NV]** non trouvé, ou page illisible ;
- **[I]** inférence de l'auteur de ce document à partir de faits étiquetés ;
- les coûts sont en agents-jours et sont **toujours estimés**.

Les faits sur VIper viennent des documents numérotés et du code de `dev` lu ici ; ils gardent la classe de preuve qu'ils ont dans leur document (« mesuré sur la carte du propriétaire », « vérifié ici », etc.). Les chiffres de cadrage donnés pour cette phase (inflation ×2,2 des instructions sur l'ISA finale, ×4,0 en vectoriel, ×1,0 en scalaire ; programmes chauds à 154–256 VGPR) sont repris tels quels.

**Licences.** VIper est GPL-3.0-or-later. Du code Apache-2.0 peut entrer dans un projet GPLv3, pas l'inverse ; la FSF ne tient pas Apache-2.0 pour compatible avec la GPLv2 [V, page de compatibilité de l'Apache Software Foundation]. Apache-2.0 avec l'exception LLVM suit la même règle [M]. MIT et BSD sont compatibles avec la GPL [M]. Un outil lancé comme processus séparé (Python, R, RGA) n'est pas combiné au code de VIper [M] : il ne pose pas de question de licence, mais une question de dépendance sur la machine du propriétaire.

## 0. En bref

| Question | Réponse courte (détail en section 6) |
|---|---|
| (1) Espace de recherche | Trois étages : commutateurs globaux (existants), affectation par programme (à brancher sur le mécanisme par hash existant), trace de décisions par site (à créer). Domaines exacts par construction, inexacts dans une étude à part ; dépendances déclarées ; commutateurs inertes détectés par hash du DXIL ; contraintes cachées (refus, échec du validateur ou de RGA, perte du périphérique) stockées comme infaisables. |
| (2) Stratégie | Exhaustif sur l'espace exact réduit par programme (au plus quelques dizaines de points) ; aléatoire comme référence dès que l'espace dépasse le budget ; TPE ou recuit seulement quand les traces par site existent, à juger contre l'aléatoire à budget égal ; jamais de recherche au niveau de la carte : des courses entre 2 à 5 finalistes. |
| (3) Mesures GPU | L'unité de budget est la passe de jeu, qui mesure tous les programmes à la fois. Priorité par programme ≈ temps en jeu × gain prédit × détectabilité, inspirée de l'ordonnanceur d'Ansor ; plan croisé (deux groupes de programmes) pour séparer effets propres et interactions ; la longue traîne ne se décide que par politiques globales ou par groupes. |
| (4) Déduplication | Trois clés : traduction (programme, empreinte du traducteur, affectation effective, modèle d'hôte), DXIL (hash du bitcode), ISA (listing normalisé, avec empreinte du pilote). DXIL identique : pas de compilation ; ISA identique : pas de mesure. Journal en ajout seul, mode simulation. |
| (5) Multi-fidélité | Échelle F0 (traduction, DXIL) → F2 (RGA, compilateur du pilote) → F4 (temps par programme en jeu) → F5 (image). Les niveaux bas rejettent seulement sur critères durs, classent par front de Pareto avec marge, et sont recalibrés à chaque paire mesurée en F4. Aucun défaut ne se décide sous F4. |
| (6) Découverte de règles | Pas de système général maintenant, et pas d'e-graph dans le traducteur. Une expérience bornée d'abord : énumérer et prouver les formes DXIL exactes des deux idiomes les plus lourds (produit legacy, produit-somme), les compiler sous RGA, et récolter les gardes restantes des programmes chauds par producteur d'opérande. |
| (7) Validation | Partition déterministe par hash, stratifiée par étage et par poids, avec regroupement des quasi-doublons ; confirmation de chaque gagnant dans une campagne fraîche (biais du gagnant) ; seconde scène ; invalidation au changement de pilote ; portail de non-régression `report --baseline`. |

## 1. Le cadre : ce que VIper sait déjà faire, et ce qui coûte

### 1.1 Les variantes existantes

- Une **stratégie** est un ensemble de commutateurs `LARP_*` (`apps/viper-lab/src/strategy.rs`, 19 intégrées, fichier de stratégies personnelles par `--strategies-file`). `larp_shader::SWITCHES` (`crates/larp-shader/src/lib.rs`) liste les 19 commutateurs que la clé du cache de shaders prend en compte. [code lu]
- Les commutateurs sont lus **une fois par processus** (`OnceLock` dans `crates/larp-shader/src/emit/mod.rs`, par exemple `shader_opt()` et `wave_flow()`) : une variante vaut pour tout le processus, et `viper-lab translate` lance un processus par stratégie. [code lu]
- Le seul choix **par programme** est le tableau par hash de `crates/larp-shader/src/emit/by_hash.rs` : règles compilées dans le binaire (`include!`), clés BLAKE3 du conteneur ou de la partie `DXIL`, entrées dans un état par fil (`enter`, `current`) pour chaque forme essayée du programme. Le module note que le titre n'est jamais mis à jour : le code d'un programme ne change jamais. [code lu]
- `LARP_SHADER_OPT` est un masque de sept passes de nettoyage (bits 1 à 64), toutes exactes ; il sert à isoler une faute et à mesurer ce que vaut le nettoyage, pas à optimiser. [code lu]
- Exactitude de chaque valeur : tableau de [03-traducteur.md](../03-traducteur.md), 3.5. Exactes : `LARP_LEGACY_MUL_PROOFS=1`, `LARP_LEGACY_MUL_FORM=or|minabs`, `LARP_JOIN_EDGES`, `LARP_WAVE_FLOW=proven` (sous un théorème non démontré), l'élargissement par hash (sous son hypothèse). Inexactes : `LARP_LEGACY_MUL_FORM=masked|fast`, `LARP_FAST_LEGACY_MUL=1|guarded`, `LARP_FMA_FORM=fast|split` (le défaut `fmad` n'est exact que si le pilote fusionne, ce que le pilote du propriétaire n'a pas fait), `LARP_SCALAR_MEMORY`. `LARP_LOOP_EXIT` change le comportement d'une lane arrêtée par la limite d'itérations.

### 1.2 Les niveaux d'évaluation

| Niveau | Ce qu'il donne | Où | Coût | État |
|---|---|---|---|---|
| F0 traduction | succès ou refus, statistiques DXIL, octets | Mac, CI, machine du propriétaire | secondes par programme ; une passe du dump par stratégie (durée non relevée dans les documents) | fait (`viper-lab translate`) ; 19 040 programmes sur 19 045 reproduisent le DXIL capturé octet par octet (mesuré sur la carte du propriétaire) |
| F0' sémantique | portail du fuzzer, banc différentiel, vérificateur de règles `vir/rules.rs` | Mac, CI | minutes (540 000 programmes en 366 s, rapport d'ingénierie) | fait, programmes de calcul seulement ([06-laboratoire.md](../06-laboratoire.md), 6.3 et 6.4) |
| F1 modèle de divergence | valeurs vivantes prédites | partout | négligeable | Spearman 0,61 (0,75) contre les VGPR sur douze programmes : **pas une fonction objectif** (mesuré sur la carte du propriétaire) |
| F2 RGA avec le compilateur du pilote (`--amdxc`) | instructions ISA par classe, VGPR, SGPR, scratch | machine du propriétaire | secondes par programme (estimé) | fait sur douze programmes et des sondes |
| F3 micro-banc | `viper-probe`, calcul seulement, entrées synthétiques | carte | minutes | sondes seulement |
| F4 temps par programme en jeu | millisecondes par programme pour **tous** les programmes de la scène, `LARP_CARD_TIMES=1` | carte, A/B alternés (`Run-Bench.ps1` : 3 passes de 180 s par côté par défaut) | 20 à 30 minutes par comparaison (estimé) | une campagne, pendant la compilation de fond, instrumentée : pas une référence |
| F5 image | FPS, ms par image, sans instrumentation | carte | idem | bruit d'environ 3 FPS (mesuré par d'autres) |

### 1.3 Ce qui distingue le problème de VIper [I]

- **Le code produit est recompilé.** Le pilote réoptimise le DXIL : une métrique DXIL ne décrit pas le code exécuté. Mais le pilote ne replie aucun idiome du produit legacy et ne fusionne pas `FMad` (mesuré sur la carte du propriétaire, RGA et sondes) : certaines formes traversent le pilote telles quelles, d'autres sont normalisées. Sur les huit programmes prioritaires, `or` et `masked` réduisent le DXIL et **augmentent** l'ISA (mesuré, [03](../03-traducteur.md), 3.5) : la fidélité F0 peut être anti-corrélée à F2.
- **Une mesure en jeu mesure toute la scène.** L'unité de budget est la passe de jeu, pas l'essai d'un programme. Aucun des autotuneurs étudiés ne mesure ainsi : tous mesurent un noyau isolé.
- **L'exactitude se prouve par transformation, pas par variante.** Une variante n'est qu'une affectation de valeurs dont chacune a été prouvée ou réfutée une fois (portail du fuzzer, vérificateur de règles). Les tests par variante se réduisent aux contrôles structurels (traduction, validateur DXIL) et au différentiel là où l'interprète couvre le programme (calcul).
- **Les temps sont concentrés.** Trois programmes font environ 3,2 ms (`456f02b52910aabc` 1,55 ms, `39f0e9aeb156a61c` 1,03 ms, `915ed81ea580a276` 0,65 ms ; mesuré pendant la compilation de fond, instrumenté) sur 19 045.
- **L'entrée ne change jamais.** Le programme console est figé ; seuls le traducteur, le pilote et RGA dérivent. Un résultat stocké reste valable tant que ces trois empreintes ne changent pas.

## 2. Autotuneurs de programmes

### 2.1 AutoTVM

- **Problème résolu.** Choisir, pour un opérateur tensoriel, une configuration dans un espace écrit à la main sous forme de gabarit, avec peu de mesures sur le matériel.
- **Fonctionnement** [V, article NeurIPS 2018]. Le gabarit expose tuilage multi-niveaux, ordre des boucles, cache en mémoire partagée, déroulage, vectorisation : des milliards de points par opérateur. Un modèle de coût statistique (arbres boostés XGBoost sur des traits de l'AST bas niveau, ou TreeGRU) est entraîné sur les mesures ; une perte de rang par paires fait aussi bien ou un peu mieux qu'une régression. L'exploration fait du recuit simulé en chaînes de Markov parallèles sur le modèle, choisit le lot à mesurer par un objectif sous-modulaire qui récompense la diversité des composantes, et ajoute ε·b candidats au hasard (ε = 0,05). L'incertitude par bootstrap (EI, UCB) n'a pas aidé dans leurs essais. Transfert : f̂ = f̂_global + f̂_local, le global entraîné sur d'autres opérateurs à travers une représentation invariante (traits de contexte des boucles). Les deux modèles trouvent des opérateurs 2× plus rapides que la recherche aléatoire (convolutions de ResNet-18, TITAN X, 800 essais).
- **Pertinence pour VIper** [I]. Moyenne. Le gabarit fixé à la main, c'est nos commutateurs. Ce qui sert : la perte de rang (on veut ordonner les variantes d'un programme, pas prédire des millisecondes), et la diversité du lot pour remplir une passe de jeu avec des variantes de programmes différents.
- **Réutilisable directement.** Rien : le code est lié à l'IR de TVM (Apache-2.0, [V] en-tête des sources). Un modèle de rang par arbres boostés peut tourner comme outil séparé (XGBoost, LightGBM) [M].
- **À adapter.** Les traits (mélange d'instructions DXIL et ISA, VGPR, waves par SIMD, classes de la console, étage) et la cible (écart de temps par programme mesuré en F4).
- **Coût** (estimé). 3 à 5 agents-jours pour un modèle de rang hors ligne ; inutile avant quelques dizaines de paires mesurées.
- **Limites.** AutoTVM mesure des centaines d'essais par opérateur ; une campagne de VIper en donne quelques dizaines en tout. Pas de représentation invariante entre programmes de structure différente.
- **Validation.** Mac : entraînement et validation croisée par programme sur des données enregistrées ; carte : précision de rang sur une campagne non vue.

### 2.2 Ansor (auto-scheduler de TVM)

- **Problème résolu.** Engendrer des programmes tensoriels sans gabarit écrit à la main, et répartir un budget de mesure entre les sous-graphes d'un réseau selon leur effet sur la latence de bout en bout.
- **Fonctionnement** [V, article OSDI 2020].
  - *Espace hiérarchique.* Des esquisses (structures de haut niveau) sont dérivées par règles appliquées en ordre topologique, chacune avec sa condition : ignorer un nœud non inlinable, inliner un nœud élémentaire, tuilage multi-niveaux s'il y a réutilisation de données, tuilage avec fusion du consommateur, ajout d'un étage de cache, factorisation de réduction, règles de l'utilisateur ; deux règles de plus sur GPU. Moins de dix esquisses par sous-graphe typiquement. Les annotations (tailles de tuiles, parallélisation, déroulage, vectorisation, emplacement de calcul) sont tirées uniformément parmi les valeurs valides.
  - *Recherche évolutionnaire.* Mutations de taille de tuile, de parallélisation, de pragma, d'emplacement de calcul ; croisement par nœud du DAG sur l'historique des réécritures de chaque programme, avec vérification des dépendances. La sélection est proportionnelle à l'aptitude prédite.
  - *Modèle de coût.* Arbres boostés ; une prédiction par instruction la plus interne, sommée ; perte carrée pondérée par le débit (les bons programmes comptent plus) ; débits normalisés par DAG dans [0, 1] ; modèle réentraîné à chaque fois (moins de 30 000 programmes mesurés par réseau). Sur 25 000 programmes de ResNet-50 sur CPU, découpage aléatoire 20 000 / 5 000 : R² 0,958, précision par paires 0,851, recall@30 0,624.
  - *Ordonnanceur de tâches.* Objectif f(g_1(t), …, g_n(t)) où g_i est la meilleure latence de la tâche i après t_i unités de temps ; pour un réseau, f = Σ w_i g_i (w_i = nombre d'apparitions) ; variantes : somme sur plusieurs réseaux, max avec exigence de latence, moyenne géométrique des accélérations, arrêt précoce par tâche. Gradient approché : ∂f/∂t_i ≈ ∂f/∂g_i · (α (g_i(t_i) − g_i(t_i − Δt)) / Δt + (1 − α) min(−g_i(t_i)/t_i, β C_i / max_{k∈N(i)} V_k − g_i(t_i))), avec N(i) les tâches semblables, C_i les opérations flottantes de i et V_k le débit atteint par k ; on choisit argmax_i |∂f/∂t_i| après un tour de rôle d'échauffement, avec ε-glouton.
  - *Résultats.* Pour égaler AutoTVM sur CPU Intel : ResNet-50 21 220 mesures contre 6 403 (3,3×), MobileNet-V2 31 272 contre 1 892 (16,5×), BERT 6 220 contre 496 (12,5×). Jusqu'à 1 000 essais par cas de test.
  - *Limites déclarées.* Formes statiques, opérateurs denses ; Ansor optimise à haut niveau et laisse LLVM ou NVCC faire l'optimisation propre à la plateforme.
- **Le code** [V, TVM v0.14, `python/tvm/auto_scheduler/task_scheduler.py`]. Stratégie `gradient` par défaut ; α = 0,2, β = 2, fenêtre arrière de 3 ; objectif somme pondérée si `task_weights` est donné ; groupes de similarité par étiquette d'opérateur et logarithme (base 1,618) du nombre d'opérations ; tâches mortes (espace épuisé, ou pas d'amélioration depuis un nombre d'essais, désactivé par défaut) mises à gradient nul. **Le code ne contient pas l'ε-glouton** de l'article : seul un tirage au hasard départage les égalités. AutoTVM et l'auto-scheduler sont en retrait au profit de MetaSchedule [S].
- **Pertinence pour VIper** [I]. Haute pour l'allocation des mesures (question 3) : f = Σ T_i est notre objectif (temps de travail de la carte), et la limite déclarée (optimiser haut niveau, laisser l'optimisation fine à un compilateur en aval) est exactement la nôtre. Moyenne pour la structure esquisse/annotation (question 1). Faible pour l'évolutionnaire et le modèle, faute de volume de mesures.
- **Réutilisable directement.** La formule et la gestion des tâches mortes ; pas le code (Python et C++ liés à TVM).
- **À adapter.** g_i devient le temps par programme mesuré en F4, w_i = 1 puisque T_i est déjà en millisecondes ; le terme C_i/V_k (opérations flottantes) n'a pas d'équivalent : le remplacer par le gain prédit en F2 ; une « unité de temps » devient une place dans une passe de jeu.
- **Coût** (estimé). 2 à 4 agents-jours pour l'ordonnanceur dans `viper-lab`.
- **Limites.** Suppose des tâches mesurées isolément et indépendantes ; en jeu, les programmes partagent caches et file, et la passe les mesure ensemble.
- **Validation.** Mac : simulation sur des temps enregistrés ou synthétiques ; carte : une campagne.

### 2.3 MetaSchedule

- **Problème résolu.** Unifier les gabarits d'AutoTVM et les règles d'Ansor en transformations composables et stochastiques, pour agrandir l'espace sans réécrire l'outil.
- **Fonctionnement** [V, article NeurIPS 2022, version HTML d'arXiv]. Des primitives d'échantillonnage (`sample-perfect-tile`, `sample-categorical`, `sample-compute-location`) rendent les transformations stochastiques ; des modules (tuilage multi-niveaux, cœurs tensoriels) se composent ; l'exécution enregistre une **trace** linéaire des tirages et transformations, rejouable ; une mutation modifie les variables aléatoires de la trace ; la recherche est évolutionnaire, guidée par un modèle à arbres boostés mis à jour par les mesures ; un validateur rejette les traces invalides plutôt que de restreindre les propositions. Parité avec TVM sur trois réseaux, 48 % sur BERT-large avec le module de cœurs tensoriels contre AutoTVM. Dans TVM courant : `tvm.s_tir.meta_schedule` [S].
- **Pertinence pour VIper** [I]. Haute pour la représentation (question 1) : la trace de décisions est la bonne forme pour les choix par site du traducteur.
- **Réutilisable directement.** Le concept.
- **À adapter.** Un point de décision dans l'abaissement (forme de la garde d'un produit legacy donné, application d'une preuve, forme d'un produit-somme, région prise par la wave ou par lane, sortie de boucle) demande sa valeur à une politique ; la politique par défaut est le comportement actuel ; une variante est une liste de dérogations `(site, valeur)` ; l'identifiant de site est l'offset de l'instruction console et le type de décision, pas l'ordre d'émission.
- **Coût** (estimé). 5 à 8 agents-jours dans `larp-shader` (abaissement, état par programme, clé du cache).
- **Limites.** Les décisions interagissent (une région élargie change les sites suivants) : certaines dérogations deviennent sans objet ; il faut les détecter et les signaler, pas les ignorer en silence.
- **Validation.** Mac et CI : une trace vide redonne le DXIL de `base` octet par octet sur les fixtures et les programmes du fuzzer ; machine du propriétaire : idem sur les 19 040 programmes du dump.

### 2.4 OpenTuner

- **Problème résolu.** Chercher dans des espaces hétérogènes sans savoir d'avance quelle technique convient.
- **Fonctionnement** [V, article PACT 2014 et code]. Un manipulateur de configuration déclare des paramètres primitifs (`Integer`, `Float`, `LogInteger`, `LogFloat`, `PowerOfTwo`) ou complexes (`Boolean`, `Switch`, `Enum`, `Permutation`, `Schedule`, `Selector`) munis d'opérateurs de manipulation. Plusieurs techniques tournent ensemble sous un méta-technique *bandit AUC* : on choisit argmax_t (AUC_t + C √(2 lg|H| / H_t)) sur une fenêtre glissante H, le crédit n'allant qu'aux essais qui donnent un nouveau meilleur global ; dans le code, C = 0,05 et une fenêtre de 500. L'ensemble par défaut de l'article combine mutation gloutonne, évolution différentielle et deux grimpeurs. Recherche et mesure ne communiquent que par une base de résultats (SQLAlchemy, SQLite par défaut). Sept projets, seize bancs, jusqu'à 2,8× ; espaces de plus de 10^3600 points. Reprise d'une session interrompue : [NV]. MIT [V]. Aucune version publiée ; activité non datée sur la page [V].
- **Pertinence pour VIper** [I]. Moyenne. La séparation recherche/mesure par une base est le bon découpage quand la mesure est faite ailleurs (l'agent du propriétaire, sur une autre machine). Le bandit sert quand plusieurs générateurs de variantes coexistent (énumération, mutation de trace, synthèse).
- **Réutilisable directement.** Python, MIT, comme outil séparé ; mais l'apport est l'architecture.
- **À adapter.** Le crédit « nouveau meilleur global » n'a pas de sens sur 19 000 programmes : crédit par programme, pondéré par T_i.
- **Coût** (estimé). 1 à 2 agents-jours pour le bandit en Rust.
- **Limites.** Le crédit binaire ignore l'ampleur du gain ; la fenêtre suppose des centaines d'évaluations : applicable en F0 et F2, pas en F4.
- **Validation.** Mac, en mode simulation (2.6).

### 2.5 Optuna

- **Problème résolu.** Optimisation d'hyperparamètres avec espaces construits à l'exécution, élagage d'essais, stockage et reprise.
- **Fonctionnement** [V, documentation et article KDD 2019]. *Define-by-run* : l'espace est défini par le code de l'objectif, donc conditionnel par nature. Échantillonneurs et budgets recommandés par la documentation : aléatoire et QMC sans limite, TPE 100 à 1 000 essais, processus gaussien jusqu'à 500, CMA-ES 1 000 à 10 000, NSGA-II/III 100 à 10 000 (multi-objectif), BoTorch 10 à 100, grille et force brute au nombre de combinaisons. `n_startup_trials` = 10 tirages au hasard avant TPE ; l'option `group` (expérimentale) décompose les espaces conditionnels. Contraintes : une valeur ≤ 0 est faisable ; `constraints_func` est déprécié depuis la v5.0.0 au profit de `set_constraint()`. Élagueurs (mono-objectif seulement) : médiane, percentile, successive halving, Hyperband, seuil, patient, Wilcoxon. `WilcoxonPruner` fait un test de rang signé apparié entre l'essai courant et le meilleur, sur des instances (plis, jeux de questions) ; `p_threshold` 0,1, `n_startup_steps` 2 ; la documentation demande de mélanger l'ordre des instances à chaque essai et de garder le même identifiant d'instance d'un essai à l'autre. Stockage RDB (SQLite, PostgreSQL, MySQL), reprise par `load_if_exists=True` ; l'état de l'échantillonneur n'est pas sauvegardé (le sérialiser pour reproduire) ; `JournalStorage` écrit chaque opération et reconstruit l'état en rejouant le journal. Avec `n_jobs` ≠ 1, les générateurs sont réensemencés et les résultats difficiles à reproduire. MIT.
- **Pertinence pour VIper** [I]. Moyenne à haute comme référence de conception (espace conditionnel, contraintes, journal, Wilcoxon apparié par instances) ; comme outil, seulement pour les espaces par site en F2.
- **Réutilisable directement.** Optuna (Python, MIT) en processus séparé ; la crate Rust `tpe` 0.3.1 (MIT, interface `ask`/`tell`, plages numériques et catégorielles) [V, docs.rs et crates.io].
- **À adapter.** Une évaluation est un couple (programme, affectation) ; les instances sont les programmes pour une politique globale, les passes de jeu pour une décision par programme.
- **Coût** (estimé). 1 agent-jour avec la crate `tpe` ; 2 avec Optuna par un pont JSON.
- **Limites.** Python sur la machine du propriétaire ; les budgets recommandés (≥ 100 essais) dépassent ce que F4 permet.
- **Validation.** Mac sur des résultats F2 enregistrés ; machine du propriétaire pour RGA.

### 2.6 Kernel Tuner

- **Problème résolu.** Autotuning de noyaux GPU (CUDA, OpenCL, HIP) avec vérification des sorties.
- **Fonctionnement** [V, documentation et dépôt]. Stratégies : force brute (défaut), échantillon aléatoire, recuit simulé, double recuit, algorithme génétique, évolution différentielle, essaims, luciole, basin hopping, recherches locales gloutonnes itérées ou multi-départs, optimisation bayésienne. Contraintes entre paramètres (`restrictions`) par une fonction ou une liste de chaînes ; option `constraint_aware`. Vérification par `answer`/`verify` (`numpy.allclose` par défaut). Le fichier de cache reçoit chaque configuration mesurée, permet de reprendre une session, et le **mode simulation** rejoue une stratégie contre un cache complet sans lancer de noyau. `iterations` répète chaque mesure ; des observateurs mesurent puissance et énergie ; arrêt par `max_fevals` ou `time_limit`. Une valeur servie par le cache compte comme évaluation la première fois dans une exécution. Apache-2.0.
- **Pertinence pour VIper** [I]. Haute pour le stockage : cache en ajout seul, reprise, et surtout simulation, qui permet de comparer des stratégies de recherche sur des résultats déjà payés.
- **Réutilisable directement.** Les concepts ; l'outil vise des noyaux isolés, pas nos programmes.
- **À adapter.** Notre « noyau » est une traduction suivie d'une compilation RGA ; la simulation rejoue une stratégie contre les résultats F0 et F2 stockés.
- **Coût** (estimé). 2 agents-jours (cache et simulation dans `viper-lab`).
- **Limites.** Un pixel shader ne se mesure pas isolément sans scène.
- **Validation.** Mac.

### 2.7 CLTune et ATF (pyATF)

- **Problème résolu.** Paramètres interdépendants : beaucoup de combinaisons du produit cartésien sont invalides.
- **Fonctionnement.** CLTune [V, dépôt] : recherche complète, aléatoire, recuit, essaims ; contraintes définies par l'utilisateur ; vérification optionnelle contre un noyau de référence ; Apache-2.0 (SURFsara, 2014) ; état de maintenance [NV] ; MCSoC 2015. ATF [V, README de pyATF ; S pour l'algorithme interne] : chaque paramètre porte une contrainte (une lambda) sur les paramètres déjà déclarés ; l'espace valide est **engendré** à partir des contraintes, par une chaîne d'arbres sur chaque groupe de paramètres interdépendants [S], au lieu de filtrer le produit ; techniques : exhaustive, aléatoire, recuit, évolution différentielle, pattern search, Torczon, et les méta-techniques tour de rôle et bandit AUC (recommandé par défaut) ; conditions d'arrêt combinables (durée, nombre d'évaluations, fraction de l'espace, coût atteint, accélération) ; une `CostFunctionError` marque la configuration invalide. MIT. ACM TACO 2021, CC 2025.
- **Pertinence pour VIper** [I]. Haute pour la question 1 : engendrer par programme les seules affectations exactes et effectives, au lieu d'énumérer puis jeter.
- **Réutilisable directement.** Le principe.
- **À adapter.** Un énumérateur Rust par programme : domaines exacts, dépendances déclarées, commutateurs inertes retirés.
- **Coût** (estimé). 1 à 2 agents-jours.
- **Limites.** Ne couvre que les contraintes connues d'avance.
- **Validation.** Mac : chaque affectation engendrée est valide, et leur nombre égale celui du produit filtré.

### 2.8 BaCO

- **Problème résolu.** Optimisation bayésienne de compilateurs avec très peu d'évaluations coûteuses.
- **Fonctionnement.** Paramètres de permutation, ordonnés et continus ; contraintes connues et inconnues ; meilleur code de 1,36× à 1,56× en moyenne avec un budget minuscule, niveau expert atteint 2,9× à 3,9× plus vite [V, résumé arXiv]. Faisabilité inconnue apprise par une forêt aléatoire, contraintes connues gérées par une chaîne d'arbres pendant l'optimisation de l'acquisition [S]. Présenté à ASPLOS ; l'en-tête du PDF indique 2023, la notice ACM 2024 [S]. MIT ; le successeur maintenu est Hypermapper [V, dépôt].
- **Pertinence pour VIper** [I]. Faible pour l'instant. Le régime visé (dizaines d'évaluations sur un programme) ressemble à F4, mais en F4 nos choix par programme se réduisent à 2 à 5 finalistes : une course suffit. L'idée à garder est l'apprentissage de la faisabilité (quelles affectations font refuser la traduction ou planter le pilote).
- **Réutilisable directement.** Python, MIT, comme outil séparé.
- **À adapter.** Tout le branchement.
- **Coût** (estimé). 3 à 5 agents-jours ; non recommandé maintenant.
- **Limites.** Suppose une fonction objectif mesurable par configuration isolée.
- **Validation.** Simulation sur F2.

### 2.9 CompilerGym et MLGO

- **Problème résolu.** Apprendre des politiques de compilation (ordre des passes, inlining, allocation de registres) par apprentissage par renforcement ou stratégies d'évolution.
- **Fonctionnement.** CompilerGym [V, dépôt] : environnements LLVM (ordre des passes, récompense en nombre d'instructions relatif à `-Oz`, observations Autophase), banc cBench ; MIT ; **archivé le 2026-05-27**. MLGO [V, article et documentation LLVM] : remplace l'heuristique d'inlining pour la taille (jusqu'à 7 % de taille en moins que `-Oz`) puis l'éviction de l'allocateur de registres ; gradient de politique et stratégies d'évolution ; en production le modèle est compilé à l'avance et embarqué, en développement un modèle TFLite est chargé ; journaux d'entraînement et extraction de corpus par `extract_ir.py`. Les auteurs revendiquent une généralisation d'un corpus à d'autres, et au même code des mois plus tard.
- **Pertinence pour VIper** [I]. Faible. L'apprentissage par renforcement demande des milliers d'épisodes à récompense bon marché ; notre récompense fiable (F4) est rare, et la récompense bon marché (F0) peut être anti-corrélée. MLGO a pu entraîner sur la taille parce que la taille était l'objectif.
- **Réutilisable directement.** Rien d'utile.
- **À adapter.** —
- **Coût** (estimé). Plus de 15 agents-jours ; non recommandé.
- **Limites.** Récompense rare et bruitée.
- **Validation.** —

### 2.10 irace et F-Race : les courses

- **Problème résolu.** Configurer un algorithme dont l'évaluation est bruitée et dépend de l'instance, en dépensant les évaluations sur les candidats encore plausibles.
- **Fonctionnement** [V, site et valeurs par défaut d'irace]. Courses itérées (généralisation d'Iterated F-Race) : tirer des configurations, les évaluer instance par instance, éliminer celles qu'un test statistique déclare inférieures. Par défaut : test de Friedman (`F-test`), test t si le plafonnement est actif ; premier test après 5 instances (`firstTest`), puis à chaque instance (`eachTest` = 1) ; confiance 0,95 ; mode élitiste (les meilleures configurations sont conservées d'une itération à l'autre et les nouvelles instances passent d'abord) ; mode déterministe (une évaluation par instance) ; instances de test séparées et nombre d'élites testées (`testNbElites`). R, GPL ≥ 2 ; enveloppes Python et Rust (`irace-rs`) mentionnées. López-Ibáñez et al., *Operations Research Perspectives*, 2016.
- **Pertinence pour VIper** [I]. Haute pour F4 : la course est l'outil adapté à quelques candidats, à des mesures chères et bruitées, et à plusieurs instances (passes, scènes, programmes). L'élitisme correspond à garder le défaut actuel comme élite tant qu'un candidat ne l'a pas battu.
- **Réutilisable directement.** irace en outil séparé, à condition d'installer R sur la machine du propriétaire.
- **À adapter.** Plus simple en Rust : tests appariés par programme sur les passes (Wilcoxon ou test du signe), Friedman sur les programmes pour une politique globale.
- **Coût** (estimé). 2 à 3 agents-jours.
- **Limites.** Suppose des instances échangeables ; nos passes successives sont corrélées (caches, température) : l'alternance A/B de `Run-Bench.ps1` est nécessaire.
- **Validation.** Mac : tests unitaires des statistiques sur un bruit synthétique ; carte : une campagne.

### 2.11 Multi-fidélité : Hyperband, BOHB, SMAC3, MF-GP-UCB

- **Problème résolu.** Utiliser des évaluations partielles ou approchées, bon marché, pour n'investir les évaluations chères que sur les candidats prometteurs.
- **Fonctionnement.** Hyperband [V, résumé JMLR 2018] : allocation adaptative d'une ressource et arrêt précoce pour accélérer la recherche aléatoire, plus d'un ordre de grandeur sur leurs comparaisons ; les tranches de successive halving qui arbitrent nombre de candidats et ressource par candidat [M]. BOHB [V, résumé ICML 2018] : combine optimisation bayésienne et Hyperband. SMAC3 [V, dépôt] : optimisation bayésienne à forêt aléatoire (par défaut depuis 2.4.0) avec un mécanisme de course agressif ; multi-objectif et multi-fidélité ; BSD-3 ; JMLR 2022. MF-GP-UCB [V, résumé NIPS 2016] : la cible et ses approximations sont tirées d'un même processus gaussien ; les approximations écartent les régions sans intérêt.
- **Pertinence pour VIper** [I]. Le principe oui, le formalisme non. Hyperband suppose une ressource de même nature (itérations, données) ; MF-GP-UCB, des approximations de la même fonction. Nos niveaux F0 et F2 ne sont pas des versions bruitées de F4 : ce sont d'autres grandeurs, parfois anti-corrélées (1.3).
- **Réutilisable directement.** SMAC3 en outil séparé ; inutile ici.
- **À adapter.** Une échelle de fidélités avec critères de rejet durs et marges (section 6, question 5).
- **Coût** (estimé). 1 à 2 agents-jours.
- **Limites.** Le biais d'un niveau bas n'est pas borné.
- **Validation.** Mac en simulation ; carte pour calibrer chaque niveau.

### 2.12 Études comparatives sur GPU

- **Problème résolu.** Quel algorithme de recherche choisir pour un budget donné.
- **Fonctionnement et résultats.** Schoonhoven, van Werkhoven et Batenburg, *IEEE TEVC* 2023 [S pour la revue ; V pour le résumé et la conclusion] : 16 optimiseurs, 26 espaces de noyaux, 9 GPU NVIDIA et AMD ; le double recuit est le meilleur quand peu d'évaluations sont permises, une recherche locale itérée à première amélioration quand on peut en faire plus ; ils préfèrent traiter l'autotuning GPU comme un problème déterministe plutôt que de traiter le temps comme une variable aléatoire ; une mesure de difficulté fondée sur la centralité PageRank des minima locaux suit la difficulté observée, qui varie d'un GPU à l'autre. Tørring et Elster 2022 [V, résumé] : noyaux de traitement d'images (ImageCL), 6 paramètres, plus de 2 millions de configurations ; l'optimisation bayésienne (processus gaussien, TPE) gagne entre 25 et 100 échantillons, l'algorithme génétique à partir de 200 ; les plus gros gains sur la recherche aléatoire sont aux petits budgets ; aucune méthode ne domine partout. Willemsen et al. 2021 [V, résumé] : optimisation bayésienne dans Kernel Tuner pour des espaces discrets, rugueux et contraints contenant des configurations invalides, meilleure que les autres stratégies de leurs essais. Willemsen et al., *FGCS* 2024 [S] : une méthodologie de comparaison en quatre points (dispositif, budget, stochasticité, mesure de la performance).
- **Pertinence pour VIper** [I]. Haute pour la question 2 : le choix dépend du budget, et il se vérifie sur nos propres espaces, en simulation, avant d'être adopté.
- **Réutilisable directement.** La méthodologie.
- **À adapter.** Rien.
- **Coût** (estimé). Nul en soi ; la simulation (2.6) le permet.
- **Limites.** Espaces de noyaux de calcul, petits et denses ; aucun ne porte sur des shaders graphiques traduits.
- **Validation.** Simulation sur nos espaces F2 enregistrés.

### 2.13 Modèles de coût appris

- **Problème résolu.** Remplacer une partie des mesures par une prédiction.
- **Fonctionnement et résultats.** TenSet [S] : environ 52 millions de mesures sur 6 plates-formes, modèle préentraîné accélérant la recherche jusqu'à 10× ; code Apache-2.0, données CC BY 4.0. Kaufman et al., MLSys 2021 [V, résumé] : un modèle appris sur des graphes de calcul TPU bat un modèle analytique très travaillé pour le choix des tuiles et la fusion, et aide un autotuneur quand l'accès au matériel est rare. Le modèle d'Ansor (2.2). Chez VIper, le modèle de divergence analytique atteint un Spearman de 0,61 (0,75) sur douze programmes (mesuré sur la carte du propriétaire). Aucun modèle appris pour des shaders graphiques n'a été trouvé [NV].
- **Pertinence pour VIper** [I]. Moyenne, plus tard. Le volume nécessaire (dizaines de milliers de mesures) n'existera pas en F4. En F2 il existera, mais RGA est assez bon marché pour ne pas avoir besoin d'être prédit.
- **Réutilisable directement.** Rien de spécifique.
- **À adapter.** Un modèle de rang (2.1) de F0+F2 vers l'écart F4.
- **Coût** (estimé). 3 à 5 agents-jours, après au moins 50 à 100 paires mesurées.
- **Limites.** Programmes peu nombreux et hétérogènes ; risque de sur-apprentissage (section 5).
- **Validation.** Laisser-un-programme-dehors sur les données de la carte.

## 3. Super-optimisation et découverte de règles

### 3.1 Massalin (1987) et Denali (2002)

- **Problème résolu.** Trouver la séquence d'instructions la plus courte (Massalin) ou la plus rapide (Denali) qui calcule une fonction.
- **Fonctionnement.** Massalin [V, article ASPLOS 1987, copie scannée] : énumération par longueur croissante sur un sous-ensemble du jeu d'instructions du 68020 ; un test probabiliste exécute chaque candidat sur quelques vecteurs choisis à la main (environ 50 000 programmes par seconde) et seuls les survivants passent un vérificateur booléen (environ 40 programmes par seconde, limité à 3 instructions) ; des tables de bits élaguent les séquences connues pour être non optimales ; praticable jusqu'à environ 13 instructions, 12 instructions en plusieurs heures sur un 68020 à 16 MHz. L'auteur indique faire tourner l'outil sans le vérificateur booléen et ne pas avoir trouvé de programme faux : une affirmation, pas une garantie. Denali [S] : recherche dirigée par le but ; un e-graph de termes équivalents est construit par des axiomes algébriques et architecturaux, puis « aucun programme en K cycles » est encodé en SAT ; 31 instructions en environ 4 heures ; correct par construction modulo des axiomes écrits à la main, donc faillibles.
- **Pertinence pour VIper** [I]. Le schéma de Massalin (filtre par tests rapides, puis preuve) est déjà celui de VIper : 576 paires de valeurs spéciales du banc, vérificateur de règles `vir/rules.rs` (20 valeurs par opérande exhaustivement, puis 20 000 tuples : un test, pas une preuve), et il manque l'étape de preuve (SMT). Denali suppose un modèle de cycles de la machine : nous ne contrôlons pas l'ISA finale.
- **Réutilisable directement.** Aucun code.
- **À adapter.** Énumérer de courtes séquences DXIL pour un idiome console, les filtrer sur les valeurs spéciales, les prouver.
- **Coût** (estimé). 3 à 5 agents-jours pour un énumérateur borné (partie de l'expérience E1, section 6).
- **Limites.** Exponentiel en longueur ; le coût DXIL n'est pas le coût ISA.
- **Validation.** Mac (énumération, tests, preuve) ; machine du propriétaire (coût RGA).

### 3.2 STOKE

- **Problème résolu.** Super-optimisation de séquences x86-64 sans contrainte de longueur, par recherche stochastique.
- **Fonctionnement** [V, article ASPLOS 2013, version ar5iv ; dépôt]. Coût = exactitude + performance. L'exactitude est approchée sur des cas de test par la distance de Hamming des sorties vivantes (registres, mémoire), avec pénalités pour fautes et lectures indéfinies et un terme qui récompense une bonne valeur dans le mauvais registre ; la performance est une somme statique de latences. Échantillonnage MCMC (Metropolis-Hastings, β = 0,1) sur des programmes de longueur fixe 50 avec un jeton « inutilisé » ; mouvements : opcode, opérande (probabilité 0,5), échange, instruction. Deux phases : synthèse (exactitude seule, depuis un programme aléatoire) puis optimisation (depuis un programme correct). Les cas de test sont évalués à environ 500 000 par seconde, la validation (SMT, STP) à moins de 100 par seconde : chaque contre-exemple du validateur devient un cas de test. Les réécritures à moins de 20 % du meilleur coût sont reclassées au temps réellement mesuré. Limites déclarées : fragments sans boucle ; modèle de performance statique imparfait (les écarts viennent du parallélisme d'instructions) ; échecs de synthèse quand la bonne sortie ne diffère d'une fonction triviale que d'un bit. Apache-2.0 ; plus développé [V, README].
- **Pertinence pour VIper** [I]. Deux idées directement utiles : contre-exemples du prouveur versés dans les cas de test (le corpus du fuzzer fait déjà cela pour les constats) ; et **reclassement au coût réel des meilleurs candidats d'un coût approché**, transposable en « classer par coût DXIL local, reclasser par RGA ». La recherche MCMC elle-même est peu utile : nos idiomes sont courts, l'énumération bornée suffit.
- **Réutilisable directement.** Rien (x86-64).
- **À adapter.** La boucle tests rapides → preuve → contre-exemples, et le reclassement.
- **Coût** (estimé). Inclus dans E1.
- **Limites.** Sans preuve, pas de garantie ; la preuve flottante est plus chère que l'entière.
- **Validation.** Mac, puis RGA.

### 3.3 Souper

- **Problème résolu.** Découvrir automatiquement des optimisations manquées par le *middle-end* de LLVM, à partir du code réel.
- **Fonctionnement** [V, article arXiv 2018]. IR propre, fonctionnelle, sans flot de contrôle, proche du sous-ensemble entier de LLVM. Un extracteur prend chaque instruction à résultat entier comme racine d'un côté gauche (LHS), remonte le flot de données et ajoute les **conditions de chemin** et les `blockpc` (faits issus des branches et des jonctions) ; il s'arrête aux appels, chargements et opérations non modélisées ; canonicalise ; ignore les LHS de plus de 1 Kio. Synthèse : CEGIS de type Gulwani étendue, d'abord un côté droit (RHS) de coût nul (constante ou entrée), puis de coût un, etc. ; vérification par Z3 sur des bitvecteurs quantifiés. Cache des LHS vers RHS (y compris les échecs) en RAM puis dans Redis. Pour présenter des résultats utiles aux développeurs : comptes de profil statiques et dynamiques, complexité du LHS, bénéfice ; et **suppression de ce que LLVM sait déjà faire**, en retraduisant chaque LHS en IR LLVM et en regardant si l'optimiseur le simplifie. Les auteurs notent qu'un modèle de coût au niveau de l'IR LLVM est difficile parce que l'IR délègue beaucoup aux backends. Résultats : environ 7 900 optimisations distinctes en compilant LLVM ; Clang 4,4 % plus petit mais environ 2 % plus lent ; sur le noyau Windows avec MSVC, 15 846 LHS uniques, un RHS moins cher pour 935 en une minute, 40 implémentés à la main après vérification avec Alive. Apache-2.0 ; **archivé le 2025-10-30** [V, dépôt].
- **Pertinence pour VIper** [I]. Haute comme modèle de méthode, pas comme outil. Trois idées transposables : récolter sur le code réel en pondérant par le poids (chez nous T_i, le temps en jeu, plutôt qu'un compte de profil) ; supprimer ce que l'aval normalise déjà (chez nous : une forme dont l'ISA est identique à celle de `base` ne vaut rien sur ce pilote) ; et les conditions de chemin, qui sont exactement ce qui retire des gardes du produit legacy.
- **Réutilisable directement.** Rien : IR LLVM moderne, entier seulement, projet archivé.
- **À adapter.** L'extraction sur l'IR de VIper (table d'instructions de `vir`), une IR flottante exacte, un vérificateur à valeurs flottantes.
- **Coût** (estimé). 10 à 20 agents-jours pour une chaîne récolte → synthèse → preuve → coût RGA → cache ; à n'entreprendre qu'après E1.
- **Limites.** La synthèse peine au-delà de quelques instructions ; la vérification flottante (théorie FPA de Z3) est plus lente que celle des bitvecteurs [M].
- **Validation.** Mac (récolte sur fixtures, preuves), machine du propriétaire (récolte sur le dump, coût RGA).

### 3.4 Minotaur et Hydra

- **Problème résolu.** Minotaur : super-optimiser l'IR LLVM, y compris SIMD, avec un coût mesuré **après** l'abaissement. Hydra : généraliser des optimisations trouvées sur des constantes concrètes.
- **Fonctionnement.** Minotaur [V, arXiv v3 ; S pour la publication OOPSLA 2024] : extrait pour chaque instruction une « coupe » sans boucle par une recherche bornée sur les dépendances de données, de contrôle et de mémoire ; énumère des candidats à constantes symboliques, ordonnés par le coût de TargetTransformInfo ; vérifie chaque candidat par raffinement avec Alive2 et trouve les constantes par une requête exists-forall dans Z3 ; **coût final : abaissement en x86-64 puis LLVM-MCA en micro-opérations**, que les auteurs préfèrent aux cycles comme prédicteur ; les réécritures sont mises en cache dans Redis. Les auteurs reconnaissent que des optimisations jugées isolément peuvent ralentir le code. Accélérations moyennes : GMP 7,3 % (Intel) et 6,5 % (AMD), libYUV 2,2 % et 2,9 %, SPEC CPU 2017 1,5 % et 1,2 % ; construction à froid de SPEC d'environ 2 337 minutes, à chaud environ 3 % plus lente que Clang. Hydra [S, OOPSLA 2024] : par synthèse, transforme les constantes concrètes en constantes symboliques, infère des préconditions, rend l'optimisation indépendante de la largeur ; généralise 75 % des optimisations manquées non généralisées publiées par les développeurs LLVM ; résultats vérifiés et traduits en C++ pour une passe LLVM.
- **Pertinence pour VIper** [I]. Haute pour la question 6. Minotaur est le précédent le plus proche de notre situation : coût réel fixé par un compilateur en aval, jugé après abaissement, avec un modèle imparfait. Notre équivalent du LLVM-MCA est RGA avec le compilateur du pilote, plus juste (c'est le vrai compilateur) mais plus lent. Hydra montre que l'**inférence de préconditions** est souvent la partie utile, ce qui correspond chez nous aux faits qui retirent les gardes du produit legacy.
- **Réutilisable directement.** Le code de Minotaur (dépôt minotaur-toolkit [S]) cible l'IR LLVM moderne ; licence [NV].
- **À adapter.** Le coût par RGA ; la granularité (programme entier ou harnais).
- **Coût** (estimé). Inclus dans la chaîne de 3.3.
- **Limites.** Optimisations jugées isolément ; temps de construction à froid très élevé.
- **Validation.** Mac, puis RGA.

### 3.5 Alive2

- **Problème résolu.** Vérifier qu'une transformation d'IR LLVM est un raffinement correct (validation de traduction).
- **Fonctionnement** [V, dépôt]. Bibliothèques et outils (`alive-tv`) de vérification par raffinement et d'exécution symbolique ; Z3 requis ; ne gère pas les transformations interprocédurales ; suit la branche principale de LLVM, testé quotidiennement contre elle. Couverture flottante non décrite sur la page [NV]. MIT.
- **Pertinence pour VIper** [I]. Moyenne. Le DXIL est du bitcode LLVM 3.7 ([03](../03-traducteur.md), 3.5 (E)), qu'Alive2 ne lit pas directement ; et nos règles portent sur la sémantique de la console, que seuls nos interprètes modélisent. Alive2 servirait à vérifier les passes de nettoyage DXIL (`bitcode::opt`) une fois le module remonté en IR moderne, pas les règles console → DXIL.
- **Réutilisable directement.** Outil séparé, MIT.
- **À adapter.** Conversion du DXIL en IR LLVM moderne.
- **Coût** (estimé). 5 à 10 agents-jours ; non prioritaire, le banc différentiel couvre déjà les passes.
- **Limites.** Pas la sémantique de la console.
- **Validation.** Mac.

### 3.6 Ruler et Enumo

- **Problème résolu.** Inférer automatiquement un petit ensemble de règles de réécriture correctes et générales pour un domaine donné par sa grammaire et son interprète.
- **Fonctionnement.** Ruler [V, OOPSLA 2021] : les termes énumérés sont rangés dans un e-graph, chacun étiqueté par un **vecteur caractéristique** (son évaluation sur un échantillon d'affectations) ; la saturation d'égalités avec les règles déjà trouvées fusionne les termes qu'elles prouvent équivalents ; les paires de classes de même vecteur deviennent candidates ; un choix minimal de candidats valides (SMT, model checking ou fuzzing) rejoint l'ensemble de règles ; on recommence. Contre un synthétiseur bâti sur CVC4 : ensembles 5,8× plus petits, trouvés 25× plus vite, sans perte de pouvoir de preuve ; les règles rationnelles d'Herbie remplacées, un bogue connu d'Herbie corrigé. Enumo [S, OOPSLA 2023] : langage pour piloter l'exploration de théorie et construire les ensembles par étapes ; une stratégie d'« avance rapide » qui n'exige pas d'interprète. Les deux vivent dans `uwplse/ruler`, Rust, MIT ; un domaine s'ajoute en implémentant le trait `SynthLanguage`, avec un validateur et un interprète (ou des règles de relèvement) [V, dépôt].
- **Pertinence pour VIper** [I]. Moyenne, conditionnelle. Nous avons l'interprète (console et DXIL) et le validateur (règles par évaluation, SMT à ajouter) : un domaine « idiomes flottants de la console » (produit legacy, min/max à zéro signé, sélections, valeur absolue) serait un domaine Ruler naturel. Mais Ruler cherche des égalités générales, pas des formes que le pilote compile mieux : il faut lui adjoindre le coût RGA, ce qu'il n'a pas.
- **Réutilisable directement.** La crate (MIT) comme outil hors ligne.
- **À adapter.** Le domaine (sémantique flottante exacte de la console, dénormaux, zéros signés, NaN) et un coût en aval.
- **Coût** (estimé). 8 à 15 agents-jours.
- **Limites.** L'énumération croît vite ; l'égalité doit être exacte au bit près, ce qui raréfie les règles flottantes.
- **Validation.** Mac.

### 3.7 Herbie

- **Problème résolu.** Réécrire une expression flottante pour réduire son erreur d'arrondi.
- **Fonctionnement** [V partiel, documentation et dépôt]. Échantillonne des entrées au hasard et calcule leur sortie exacte ; boucle d'engendrement et d'élagage qui garde un ensemble d'expressions précises ; l'inférence de régimes combine plusieurs candidats par des conditions ; s'appuie sur egg et Rival ; version 2.3 ; Racket et Rust. Les étapes internes (localisation de l'erreur, développements en série) ne sont pas décrites sur les pages lues [NV]. Licence [NV].
- **Pertinence pour VIper** [I]. Faible pour l'exactitude (VIper vise le bit près, pas la précision) ; utile comme méthode de **mesure de l'inexactitude** des modes inexacts (`guarded`, `fast`) : échantillonner, comparer à la référence, rapporter une erreur en bits par programme plutôt qu'un verdict binaire.
- **Réutilisable directement.** Rien.
- **À adapter.** La mesure d'erreur dans le banc différentiel.
- **Coût** (estimé). 1 à 2 agents-jours pour un rapport d'erreur des modes inexacts.
- **Limites.** Ne dit rien de l'effet visuel.
- **Validation.** Mac.

### 3.8 Diospyros et Isaria

- **Problème résolu.** Vectoriser des noyaux pour des DSP par saturation d'égalités (Diospyros), puis engendrer automatiquement ces vectoriseurs à partir de la spécification du jeu d'instructions (Isaria).
- **Fonctionnement** [S]. Diospyros (ASPLOS 2021) : évaluation symbolique puis saturation d'égalités sur des règles écrites à la main, certaines règles (commutativité, élément neutre de l'addition) restreintes pour éviter l'explosion ; cible Tensilica Fusion G3. Isaria (ASPLOS 2024) : règles candidates synthétisées par une extension de Ruler, regroupées en **phases** beaucoup plus grossières que celles d'un compilateur classique, élagage qui sacrifie la complétude pour garder l'e-graph petit ; modèle de coût abstrait tiré de la spécification ; jusqu'à 6,9× sur des bibliothèques DSP. Le PDF d'Isaria redirigeait vers un domaine douteux et n'a pas été suivi ; le modèle de coût de Diospyros [NV].
- **Pertinence pour VIper** [I]. Faible directement. La leçon : même avec des règles synthétisées, il a fallu phaser et élaguer pour que la saturation tienne ; et un modèle de coût abstrait suffit quand on contrôle la cible, ce qui n'est pas notre cas.
- **Réutilisable directement.** Rien.
- **À adapter.** —
- **Coût** (estimé). —
- **Limites.** —
- **Validation.** —

## 4. Saturation d'égalités

### 4.1 Tate, Stepp, Tatlock et Lerner (POPL 2009)

- **Problème résolu.** L'ordre des passes : chaque optimisation détruit l'état que les autres auraient pu exploiter.
- **Fonctionnement** [S]. Le programme devient un graphe d'expressions (PEG) ; les optimisations ajoutent des égalités à une représentation partagée (E-PEG) au lieu de réécrire ; une heuristique globale de rentabilité choisit à la fin. L'ordre ne compte plus, et la représentation se prête à la validation de traduction. Version longue dans *Logical Methods in Computer Science* (2011).
- **Pertinence pour VIper** [I]. Conceptuelle ; voir 4.4 pour ce que la production en a gardé.
- **Réutilisable directement.** Rien.
- **À adapter.** —
- **Coût** (estimé). —
- **Limites.** Explosion de l'e-graph ; extraction coûteuse.
- **Validation.** —

### 4.2 egg

- **Problème résolu.** Une bibliothèque d'e-graphs rapide et extensible.
- **Fonctionnement** [V, article POPL 2021 et docs.rs]. Le *rebuilding* rétablit les invariants par lots, d'où des accélérations asymptotiques en pratique ; les analyses de classe attachent des données de domaine aux classes. Types : `EGraph`, `Runner` (limites d'itérations, de nœuds, de temps), `Rewrite`, `Pattern`, `Analysis`, `Extractor` (recherche gloutonne du représentant le moins cher de chaque classe), `LpExtractor` (programmation linéaire en nombres entiers, fonctionnalité `lp`), `BackoffScheduler` (retrait exponentiel des règles), explications d'équivalence. Version 0.11.0, MIT, édition 2024.
- **Pertinence pour VIper** [I]. Outil possible pour un prototype hors ligne de découverte de règles (3.6), pas pour le traducteur.
- **Réutilisable directement.** La crate (MIT).
- **À adapter.** Le langage (idiomes console et DXIL) et la fonction de coût.
- **Coût** (estimé). 3 à 5 agents-jours pour un prototype.
- **Limites.** L'extraction gloutonne compte deux fois les sous-termes partagés [I] ; l'extraction exacte est NP-difficile (4.4).
- **Validation.** Mac.

### 4.3 egglog

- **Problème résolu.** Unifier Datalog et saturation d'égalités.
- **Fonctionnement** [V, résumé PLDI 2023 et dépôt]. Exécution incrémentale, analyses coopérantes et raisonnement sur treillis venus de Datalog ; réécriture, fermeture de congruence et extraction venues de la saturation. Les deux réimplémentations de l'article (une analyse de pointeurs, un réécrivain flottant) sont plus rapides et plus simples, et corrigent des bogues des originaux. Crate 3.0.0, MIT.
- **Pertinence pour VIper** [I]. Les analyses de VIper (uniformité, invariance par partition, preuves du produit legacy) sont des points fixes de type Datalog ; egglog pourrait les exprimer, mais elles existent et sont testées. Pas d'usage à court terme.
- **Réutilisable directement.** La crate.
- **À adapter.** Tout.
- **Coût** (estimé). —
- **Limites.** —
- **Validation.** —

### 4.4 Le mid-end à e-graph acyclique de Cranelift

- **Problème résolu.** L'ordre des passes dans un compilateur de production en Rust, sous contrainte forte de temps de compilation.
- **Fonctionnement** [V, billet de Chris Fallin du 2026-04-09]. Les instructions à effet de bord restent dans un squelette de CFG ; les opérateurs purs flottent dans une « mer de nœuds » dédupliquée, canonicalisée en préordre du dominateur ; l'élaboration remet les nœuds dans le CFG et donne au passage GVN, élimination de code mort, LICM et rematérialisation. Les règles (écrites en ISLE) s'appliquent **immédiatement**, à la création d'un nœud ; des nœuds d'union joignent les alternatives ; le graphe reste acyclique, sans pointeurs parents ni reconstruction, et une seule passe suffit au lieu d'un point fixe ; profondeur de récursion et nombre d'invocations bornés. Un premier essai à la manière d'egg coûtait 23 % de temps de compilation sans aucune règle. L'extraction avec sous-structures partagées est NP-difficile (réduction depuis la couverture d'ensemble pondérée) : Cranelift l'approche par programmation dynamique ascendante, le nœud le moins cher par classe, **sans compter le partage** ; d'autres extractions essayées n'ont pas amélioré le compromis. Bilan : meilleur code que la chaîne classique (environ 2 % de vitesse, que répéter la chaîne classique ne donnait pas), temps de compilation +7 à 8 % ; une classe compte en moyenne 1,13 nœud après réécriture ; couper les nœuds d'union change le temps d'exécution d'environ 0,1 %, dans le bruit. Conclusion de l'auteur : la représentation à plusieurs valeurs elle-même ne semble pas compter pour cette charge (entrées Wasm déjà optimisées, pas de règles d'associativité ni de commutativité) ; la structure mer-de-nœuds-avec-CFG, elle, fonctionne très bien. Licence de `cranelift-codegen` : Apache-2.0 avec l'exception LLVM [V, crates.io].
- **Pertinence pour VIper** [I]. Haute comme **contre-indication**. Le seul usage en production en Rust a dû restreindre la saturation (règles immédiates, graphe acyclique, extraction sans partage) et constate que ce qui reste de l'e-graph ne pèse presque rien. Notre aval réoptimise de plus le résultat : une extraction locale ne connaît pas le coût réel.
- **Réutilisable directement.** Rien de pertinent.
- **À adapter.** —
- **Coût** (estimé). Un mid-end de ce type dans le traducteur : 20 à 40 agents-jours ; non recommandé.
- **Limites.** —
- **Validation.** —

### 4.5 Extraire quand le coût réel est fixé par un compilateur en aval

Ce que disent les sources :

- L'extraction exacte avec partage est NP-difficile ; Cranelift ignore le partage [V, 4.4] ; egg extrait gloutonnement ou par programmation linéaire [V, 4.2].
- Souper juge l'IR LLVM trop haut niveau pour un modèle de coût fiable, puisqu'elle délègue aux backends, et se contente de comptes d'instructions pondérés [V, 3.3].
- Minotaur abaisse puis mesure avec LLVM-MCA, et reconnaît que des réécritures jugées isolément peuvent ralentir [V, 3.4].
- STOKE classe avec une table de latences statique puis reclasse au temps mesuré les candidats à moins de 20 % du meilleur [V, 3.2].
- TENSAT (saturation sur des graphes de tenseurs) annonce jusqu'à 16 % d'accélération et 48× moins de temps d'optimisation que l'état de l'art [V, résumé] ; sa fonction de coût et son extraction par programmation linéaire avec contraintes de cycles [M].

Ce que cela donne pour VIper [I] : le coût d'un terme DXIL est l'ISA du programme entier après le pilote, ni local ni additif. Trois options, par ordre de coût : (a) une table de coût local calibrée par RGA sur un harnais (à la STOKE ou à la Souper), bon marché et parfois fausse ; (b) extraire les k meilleurs sous coût local, compiler chaque variante du **programme entier** avec RGA, garder la meilleure (le reclassement de STOKE), faisable sur les programmes chauds puisque RGA prend quelques secondes (estimé) ; (c) un modèle appris sur les résultats RGA. L'option (b) est la seule qui respecte la règle « les métriques statiques filtrent, ne jugent pas » sans modèle à entraîner.

## 5. Sur-apprentissage, validation et reproductibilité : ce que disent les sources

- **Instances d'entraînement et de test séparées.** irace prévoit des instances de test distinctes et teste les élites dessus ; il mélange les instances d'entraînement par défaut [V, 2.10].
- **Ordre et identité des instances.** Optuna demande, pour le test de Wilcoxon, de mélanger l'ordre des instances à chaque essai pour ne pas sur-apprendre les premières, et de garder des identifiants stables [V, 2.5].
- **Découpage aléatoire optimiste.** La précision du modèle d'Ansor est mesurée sur un découpage aléatoire de programmes issus du même réseau [V] : des programmes voisins se retrouvent des deux côtés, ce qui flatte le modèle [I].
- **Généralisation revendiquée.** MLGO revendique la généralisation entre corpus et dans le temps [V, résumé] ; TenSet, le transfert par préentraînement [S]. Les deux reposent sur de très grands volumes.
- **Dépendance au matériel.** La difficulté d'un même noyau change d'un GPU à l'autre [V, Schoonhoven 2023] ; les effets d'optimisations hors ligne de shaders varient fortement selon le GPU (Crawford et O'Boyle, cité dans [04](../04-architectures-alternatives.md), 4.7 [S]).
- **Comparer des méthodes.** Une méthodologie commune (dispositif, budget, stochasticité, mesure) est nécessaire pour comparer des algorithmes d'autotuning [S, Willemsen et al. 2024] ; le meilleur algorithme dépend de la taille d'échantillon [V, Tørring et Elster].
- **Reproductibilité.** Optuna ne stocke pas l'état de l'échantillonneur ; le parallélisme réensemence les générateurs [V].
- **Vérification.** Massalin a fini par se passer de son vérificateur [V] ; STOKE garde un validateur et verse ses contre-exemples dans les tests [V] ; Souper a trouvé un résultat faux venu d'une erreur de Z3 [V].
- **Biais du gagnant.** Choisir le meilleur de plusieurs mesures bruitées surestime son gain (« optimizer's curse », Smith et Winkler, *Management Science*, 2006) [M].

## 6. Réponses pour VIper

### (1) Représentation de l'espace de recherche et contraintes

**Trois étages** [I] :

| Étage | Contenu | Existe ? | Granularité de mesure |
|---|---|---|---|
| G, global | une valeur par commutateur pour tout le processus | oui (`LARP_*`, stratégies de `viper-lab`) | F0 à F5 |
| P, par programme | une affectation de commutateurs par hash de programme | partiellement : `by_hash.rs` (règles compilées) | F0 à F4 |
| S, par site | une trace de décisions : `(offset console, type de décision) → valeur`, défaut = comportement actuel | non | F0 à F2, rarement F4 |

**Représentation.** Une affectation est une table triée `commutateur → valeur`, restreinte aux commutateurs **effectifs** pour le programme (voir plus bas), sérialisée en texte canonique (`CLÉ=VALEUR` triés, valeurs par défaut omises) et hachée. Une variante de l'étage P est un fichier `hash du programme → affectation` lu par le traducteur ; l'entrée d'un programme doit entrer dans **sa** clé de cache, comme les commutateurs globaux y entrent aujourd'hui. Le point de branchement naturel est l'état par fil que `by_hash.rs` installe déjà pour chaque forme essayée d'un programme (`enter`, `current`) : les accesseurs `shader_opt()`, `wave_flow()` et leurs voisins consulteraient d'abord l'affectation du programme courant, puis la valeur globale. C'est le prérequis de tout le reste, puisqu'aujourd'hui un commutateur vaut pour tout le processus (1.1). L'étage S reprend la trace de MetaSchedule (2.3) ; choix candidats : forme de garde et application d'une preuve par site de produit legacy, prise d'une région par la wave ou par lane, sortie de boucle par boucle.

**Contraintes, en quatre sortes** [I] :

1. **Exactitude, connue d'avance.** Chaque valeur porte sa classe (tableau de [03](../03-traducteur.md), 3.5). L'étude par défaut ne contient que des valeurs exactes, par construction de domaine (à la manière d'ATF, 2.7), pas par filtre. Les valeurs inexactes (`masked`, `fast`, `guarded`, `FMA_FORM=fast|split`, `SCALAR_MEMORY`) vivent dans une étude séparée qui exige le contrôle visuel de [15](../15-campagne-cache-chaud.md), étape 3, et ne produit jamais de défaut.
2. **Dépendances déclarées.** Paramètres conditionnels (à la manière d'Optuna ou d'irace) : `LARP_LEGACY_MUL_FORM` est sans objet sous `LARP_FAST_LEGACY_MUL=1` ; `LARP_WAVE_FLOW=proven` ne touche que les programmes dont la traduction par lane ne déclare pas de taille de wave, et seulement là où la forme par wave se traduit [code lu, `emit/mod.rs`]. `LARP_LOOP_EXIT` et `LARP_JOIN_EDGES` sont indépendants l'un de l'autre, mais leur défaut dépend de l'hôte (actifs sous Windows, inactifs sous Wine, `windows_switch` dans `emit/mod.rs`) : le défaut de l'étude doit être celui de la carte du propriétaire, pas celui du Mac. [code lu]
3. **Inertie, constatée.** Une passe de sensibilité traduit chaque programme sous `base` et sous chaque écart d'un seul commutateur ; un commutateur dont l'écart redonne le même DXIL est **inerte** pour ce programme et sort de son espace. C'est exact pour le programme considéré, mais un commutateur inerte seul peut devenir actif en combinaison : vérifier les paires sur un échantillon.
4. **Contraintes cachées, apprises.** Refus du traducteur (`ShaderError::Unsupported`), échec du validateur DXIL, échec de RGA, perte du périphérique en jeu : chaque échec est stocké comme infaisable avec sa raison ; un échec systématique d'une valeur la retire globalement. Un modèle de faisabilité (BaCO, 2.8) n'est utile que si ces échecs deviennent nombreux.

**Admission d'une nouvelle transformation.** Avant de devenir une valeur d'un domaine : portail du fuzzer (`LARP_FUZZ_GATE`), banc différentiel, vérificateur de règles, et preuve SMT quand on l'aura. Une variante hérite de l'exactitude de ses valeurs ; ses propres contrôles sont structurels (traduction réussie, validateur) et différentiels là où l'interprète couvre le programme.

**Taille** [I]. Valeurs exactes à l'étage G, nettoyage complet fixé (`LARP_SHADER_OPT` n'est pas un levier de performance) : preuves 2 × forme legacy exacte 2 × `LOOP_EXIT` 2 × `JOIN_EDGES` 2 × `AMD_WIDEN` 3 × `WAVE_FLOW` 2 = **96** affectations au plus par programme, avant retrait des inertes (`LOOP_EXIT` y figure avec sa réserve : il change le sort d'une lane arrêtée par la limite d'itérations ; l'élargissement, sous son hypothèse). Une passe de sensibilité ne coûte que huit stratégies (`base` et sept écarts). L'exhaustif par programme sur l'espace réduit est donc à portée en F0.

### (2) Stratégie de recherche

**Ordre recommandé** [I, appuyé sur 2.12] :

1. **Exhaustif sur petit espace.** Passe de sensibilité (8 stratégies) sur tout le dump, puis produit des seuls commutateurs effectifs, programme par programme, en F0. Puis F2 (RGA) exhaustif sur les DXIL **uniques** des programmes chauds (pondérés par T_i). Rien ne justifie une recherche adaptative tant que l'espace effectif d'un programme tient en quelques dizaines de points.
2. **Aléatoire.** Dès qu'un espace dépasse le budget du niveau considéré (étage S, ou étage P avec de nouveaux commutateurs) : échantillonnage aléatoire, uniforme sur les affectations valides. C'est aussi la référence obligatoire de toute méthode adaptative.
3. **Adaptatif.** Seulement à l'étage S, en F2, sur les programmes chauds, quand une trace compte des dizaines de sites. Candidats : TPE (crate `tpe`), double recuit, recherche locale itérée à première amélioration sur la trace (un mouvement = basculer une décision). Les études GPU donnent l'avantage à l'optimisation bayésienne entre 25 et 100 évaluations et à l'évolutionnaire au-delà de 200 (Tørring et Elster), au double recuit à faible budget et à la recherche locale itérée à budget plus large (Schoonhoven) : le choix se fait **en simulation** sur nos propres espaces F2 enregistrés (2.6), contre l'aléatoire à budget égal.
4. **Synthèse.** Pour les formes d'émission nouvelles (question 6) : énumération bornée et preuve, pas de recherche stochastique tant que les idiomes visés tiennent en quelques instructions.

**Quand l'optimisation bayésienne ou l'évolutionnaire rapportent** [I]. Il faut à la fois un espace trop grand pour l'exhaustif au niveau de fidélité où l'on décide, un budget d'au moins quelques dizaines d'évaluations à ce niveau, et un paysage où le voisinage a un sens (basculer une décision change peu le coût). Ces trois conditions ne se réunissent qu'à l'étage S en F2. En F4, jamais : le budget se compte en passes de jeu, et une décision par programme oppose 2 à 5 finalistes, ce qui relève de la course (2.10), pas de la recherche.

### (3) Allouer les mesures GPU entre ~19 000 programmes

**L'unité de budget** [I]. Une comparaison en jeu (A/B alternés, 3 passes par côté, environ 20 à 30 minutes, estimé) donne le temps par programme de **tous** les programmes de la scène. Une fois l'étage P en place, le côté B peut porter des variantes pour K programmes à la fois : la passe de jeu se partage, ce que ni AutoTVM ni Ansor ne font (ils mesurent des noyaux isolés). La rareté est le nombre de comparaisons par campagne, et le nombre de programmes dont le temps dépasse le bruit.

**Priorité d'un programme**, adaptée de l'ordonnanceur d'Ansor (2.2) :

priorité_i = T_i × ĝ_i × d_i

- T_i : temps en jeu du programme (ms par image), mesuré à cache chaud ([15](../15-campagne-cache-chaud.md)) ; avec w_i = 1, la dérivée de f = Σ T_i par rapport au temps de i vaut 1.
- ĝ_i : gain relatif attendu, d'abord le terme optimiste d'Ansor remplacé par la meilleure prédiction F2 (écart d'ISA vectorielle, VGPR qui franchissent un seuil de waves : W = min(16, ⌊512 / VGPR⌋) en wave64, [01](../01-etat-des-lieux.md)) ; puis, après mesure, le terme arrière (gain constaté récemment), mélangés par un α comme chez Ansor.
- d_i : probabilité que le gain soit détectable en n passes, d'après la dispersion du temps de i entre passes de même côté ; cette dispersion n'est **pas connue** aujourd'hui et la première campagne doit la relever pour chaque programme du haut du classement.
- Une part fixe (par exemple un dixième des places, estimé) va à l'exploration au hasard parmi les programmes au-dessus du seuil de détectabilité : c'est l'ε-glouton de l'article d'Ansor, absent de son code.
- Un programme dont k mesures n'ont rien montré devient « mort » (règle d'Ansor), jusqu'à ce qu'un nouveau candidat F2 le ranime.

**Plan d'une comparaison** [I]. Les K programmes choisis sont répartis en deux groupes G1 et G2. Côtés : A (aucune variante), B1 (variantes de G1), B2 (variantes de G2), alternés. L'effet propre d'un programme de G1 se lit entre B1 et (A, B2) ; un programme de G1 dont le temps bouge en B2 révèle une interaction (cache, recouvrement), qu'on ne verrait pas avec un seul côté B. Lecture par tests appariés par passe, à la manière d'une course (2.10) ; le défaut reste l'élite. Un gagnant ne devient entrée de tableau qu'après une **confirmation** dans une campagne suivante (question 7).

**La longue traîne** [I]. Sous le seuil de détectabilité, un programme ne se mesure pas seul. Trois voies : (a) politique globale mesurée en agrégat (somme des temps de la carte, ou temps de travail de la carte) ; (b) politique par **groupe** de programmes semblables (étage, mélange d'instructions, classe de VGPR, présence de produits legacy), mesurée sur la somme des temps du groupe, à la manière des groupes de similarité d'Ansor ; (c) décisions F2 seules, réservées aux cas de dominance stricte (moins ou autant d'instructions vectorielles, de VGPR et de scratch, aucun critère pire), dans un tableau opt-in marqué « non mesuré », audité en glissant chaque campagne quelques programmes tirés au hasard de ce tableau.

**Garde-fou.** Le temps d'image ne suit la somme des temps par programme que si la carte est sur le chemin critique ; [14](../14-soumission-anticipee.md) et [08](../08-feuille-de-route.md) disent que ce n'est pas acquis (W). Les décisions du traducteur se jugent donc sur le temps de travail de la carte par programme, pas sur les FPS.

### (4) Déduplication et cache

**Clés** [I] :

| Niveau | Clé | Conséquence |
|---|---|---|
| Traduction | (hash du programme console, empreinte des sources du traducteur `src_hash`, affectation canonique effective, modèle d'hôte) | une traduction n'est jamais refaite |
| DXIL | hash du bitcode, hors parties du conteneur qui ne changent pas le code (empreinte, noms de débogage) | deux affectations au même DXIL ne sont compilées qu'une fois |
| ISA | hash du listing RGA normalisé (adresses, commentaires et étiquettes retirés, registres gardés), avec version de RGA, empreinte de la DLL du pilote (déjà notée dans `isa.json`), cible `gfx1031` et signature racine | deux DXIL à la même ISA ne sont **jamais** mesurés l'un contre l'autre |
| Mesure | (ISA, build, pilote, scène, réglages de la passe) | une mesure n'est réutilisée que dans le même contexte |

La déduplication par ISA est la plus forte : elle réduit l'espace aux classes d'équivalence **du pilote**. Une variante à l'ISA de `base` est sans effet sur ce pilote ; l'enregistrer comme telle est l'équivalent de la suppression, par Souper, de ce que LLVM sait déjà faire (3.3). Un second hash « de forme » (opcodes seuls, sans registres) sépare ce qui ne diffère que par l'allocation.

**Hypothèse à vérifier.** L'ISA que RGA produit hors ligne est celle que le pilote produit en jeu (choix de taille de wave des pixel shaders, état du pipeline, options de compilation) [NV]. À contrôler sur quelques programmes par une capture RGP avant de fonder une décision sur l'égalité d'ISA.

**Stockage.** Un journal en ajout seul (JSON par ligne) d'enregistrements typés : traduction, ISA, mesure (échantillons bruts par passe, pas seulement des médianes), échec (raison) ; un index reconstruit en relisant le journal, comme le `JournalStorage` d'Optuna (2.5) ; le contexte complet dans chaque enregistrement (graine, commit, empreintes, table d'affectation hachée). Invalidation : tout enregistrement dont une empreinte de la clé a changé est ignoré, jamais réécrit. Un **mode simulation** rejoue une stratégie de recherche contre le journal (2.6), pour régler la recherche sans nouvelle mesure. Le programme console ne changeant jamais (1.1), seules les empreintes du traducteur, du pilote et de RGA invalident.

### (5) Multi-fidélité sans prendre les métriques statiques pour de la performance

**Échelle** : F0 traduction et DXIL → F0' sémantique → F2 RGA avec le compilateur du pilote → F4 temps par programme en jeu → F5 image (tableau de 1.2 ; F1, le modèle de divergence, n'est qu'un indice : Spearman 0,61 et 0,75 sur douze programmes, mesuré).

**Règles** [I] :

1. **Un niveau bas ne rejette que sur un critère dur** : refus de traduction, échec du validateur ou de RGA, écart sémantique ; et, en F2, augmentation du scratch ou passage sous un seuil de waves (W qui baisse), qui sont des dégradations physiques et pas des proxys. Tout le reste passe ou se classe.
2. **Classer par front de Pareto, pas par score pondéré.** Coordonnées F2 : instructions vectorielles, instructions scalaires, VGPR (ou W), scratch. Pas de somme pondérée, dont les poids seraient arbitraires.
3. **Marge.** Passent au niveau suivant le front, plus tout candidat à moins de δ du front ; δ s'élargit quand la calibration se dégrade.
4. **Calibration continue.** Chaque paire mesurée en F4 enregistre ses écarts F2 ; on suit, par étage de shader, le Spearman et la précision par paires (la métrique d'Ansor, 0,851 sur leurs données) entre écart F2 et écart F4. Tant que ce suivi n'existe pas, F2 ne fait que filtrer.
5. **Aucun défaut ne se décide sous F4**, et aucun défaut sous F5 quand l'effet attendu dépasse le bruit d'image. Les entrées de tableau décidées en F2 seul restent opt-in et marquées « non mesuré » (question 3, voie c).
6. **Les niveaux bas peuvent être anti-corrélés.** `or` et `masked` réduisent le DXIL et augmentent l'ISA (mesuré) : F0 ne doit jamais classer entre variantes, seulement dédupliquer et rejeter sur critères durs.

### (6) La découverte de règles vaut-elle d'être construite ?

**Réponse** [I] : pas un système général maintenant ; une expérience bornée d'abord, et pas d'e-graph dans le traducteur.

Raisons :

- **L'aval réoptimise.** Souper juge déjà l'IR LLVM trop haut niveau pour y fixer un coût ; Minotaur doit abaisser puis mesurer, et admet des ralentissements (3.3, 3.4). Pour VIper, l'aval est un compilateur fermé dont seul RGA donne le résultat.
- **Mais le pilote ne normalise pas tout.** Il ne replie aucun idiome du produit legacy et ne fusionne pas `FMad` ; les formes `or`, `minabs`, `masked`, `fast` donnent des ISA différentes (mesuré). Il existe donc des formes que le pilote ne réécrit pas : le terrain d'une recherche de formes n'est pas vide.
- **Le gain le plus probable n'est pas une forme mais un fait.** Ce que le pilote ne peut pas faire, c'est savoir qu'un opérande est fini ou non nul : le DXIL n'a pas de produit legacy, et la sémantique est perdue avant lui. Les preuves (`LARP_LEGACY_MUL_PROOFS`) sont de cette nature ; Hydra (3.4) et les conditions de chemin de Souper (3.3) montrent que l'inférence de préconditions est souvent la partie utile.
- **Les e-graphs en production se sont restreints.** Cranelift a dû appliquer les règles immédiatement, rester acyclique et extraire sans compter le partage, et constate que la représentation à plusieurs valeurs ne pèse presque rien (4.4). Chez VIper, l'extraction ne connaîtrait même pas le coût réel (4.5). Un e-graph n'a de place que dans un outil hors ligne d'inférence de règles (Ruler, 3.6), après qu'E1 a montré un terrain.

**Première expérience, E1 : formes exactes et coût du pilote pour les deux idiomes les plus lourds** [I].

1. **Énumérer.** Pour le produit legacy (13,55 % des instructions console du dump, mesuré) : toutes les séquences DXIL d'au plus k opérations (k = 4 à 6) sur un alphabet borné (comparaisons ordonnées et non ordonnées, sélections, `FMin`, `FMax`, `FAbs`, `fmul`, conversions de bits et opérations entières sur le motif binaire), en entrée deux flottants. Pour le produit-somme (14,5 %) : chercher seulement une forme que le pilote **fusionne**, puisque aucune forme non fusionnée n'est exacte ([03](../03-traducteur.md), 3.5 (E)) ; le DXIL n'a d'opération fusionnée garantie qu'en double précision (`Fma`) [M].
2. **Filtrer puis prouver.** D'abord les 576 paires de valeurs spéciales du banc et le vérificateur `vir/rules.rs` ; ensuite une preuve SMT en arithmétique flottante (Z3, crate `z3`, MIT) des survivants, avec la sémantique de référence de l'interprète console (dénormaux gardés, zéros signés, NaN). Les contre-exemples deviennent des cas de test (STOKE).
3. **Coûter.** Chaque forme prouvée est émise par un crochet du traducteur (comme `LARP_LEGACY_MUL_FORM`) et compilée avec RGA et le compilateur du pilote sur les huit programmes prioritaires et un harnais synthétique ; on relève instructions vectorielles et VGPR, et l'on déduplique par ISA.
4. **En parallèle, récolter.** Sur les cinquante programmes les plus chers en jeu, sous `LARP_LEGACY_MUL_PROOFS=1` : chaque garde restante, avec le motif qui produit chacun de ses opérandes (profondeur 1 à 2), pondéré par T_i. C'est la récolte de Souper sur notre IR, et elle dimensionne la voie des faits.

**Critères de décision.**

- Une forme exacte fait moins d'ISA que `minabs` sur les programmes prioritaires : elle devient une valeur du domaine (et candidate au défaut après F4) ; la recherche de formes continue sur d'autres idiomes, avec un outil de type Ruler + coût RGA.
- Aucune forme exacte ne bat `minabs` parmi toutes celles énumérées : la recherche de formes s'arrête pour cet idiome ; il ne reste que les faits.
- Les dix motifs de producteurs les plus lourds couvrent une part importante du coût des gardes restantes et admettent des faits prouvés : ces faits deviennent des règles de preuve, écrites à la main, sans synthèse générale.
- Ni l'un ni l'autre : pas de découverte de règles ; le budget va à la sélection par programme (étage P).

**Coût** (estimé) : 4 à 6 agents-jours sur le Mac, plus une session RGA de quelques heures sur la machine du propriétaire, scriptée pour l'agent.

### (7) Ensembles de validation contre le sur-apprentissage de quelques shaders

[I, appuyé sur la section 5] :

1. **Partition déterministe par hash.** Par exemple, les programmes dont le hash vaut 0 modulo 5 forment l'ensemble réservé ; ils ne servent ni à concevoir une règle, ni à choisir une politique, ni à entraîner un modèle. Stratification par étage (pixel, calcul, sommets, mesh), par décile de T_i et par classe de VGPR, pour que l'ensemble réservé contienne aussi des programmes chauds.
2. **Regrouper les quasi-doublons avant de partitionner.** Des programmes au code console identique ou presque (même famille, variantes de matériau) doivent tomber du même côté ; sinon la validation mesure la mémoire, pas la généralisation (le défaut du découpage aléatoire d'Ansor, section 5). Clé de groupe : hash du code console normalisé, puis groupes de similarité.
3. **Pour une politique globale** (un défaut) : juger sur toute la population pondérée (Σ T_i × écart), plus le **nombre** de programmes qui régressent au-delà des seuils de `viper-lab report --baseline` ; le défaut actuel reste l'élite jusqu'à ce qu'un candidat le batte sur l'ensemble réservé.
4. **Pour une entrée de tableau par programme** : elle est taillée pour ce programme, ce pilote et cette carte, c'est son but. Sa validation est la **confirmation** : la remesurer dans une campagne suivante, avec de nouvelles passes alternées, avant adoption, pour corriger le biais du gagnant.
5. **Seconde scène.** Le coût d'un shader dépend du contenu affiché : régler sur une scène, confirmer sur une autre.
6. **Validation croisée des modèles** : laisser-un-programme-dehors, ou laisser-un-groupe-dehors, sur les paires mesurées ; jamais un découpage aléatoire de paires.
7. **Pilote.** Chaque décision porte l'empreinte du pilote ; une mise à jour invalide les décisions F2 et met les décisions F4 en confirmation ([04](../04-architectures-alternatives.md), 4.7, B7).
8. **Régler le régleur sur d'autres données.** Choisir l'algorithme de recherche en simulation sur un ensemble de programmes, l'évaluer sur un autre.
9. **Reproductibilité.** Graines, état des générateurs, commit, empreintes, table d'affectation hachée et échantillons bruts dans le journal.

## 7. Recommandations pour VIper, classées

| # | Action | Coût (estimé) | Validation | Critère de sortie |
|---|---|---|---|---|
| 1 | **Affectation par programme** : les accesseurs de commutateurs consultent d'abord une affectation du programme courant (état par fil de `by_hash.rs`), lue d'un fichier ; l'entrée du programme entre dans sa clé de cache ; sérialisation canonique | 3 à 5 j | Mac et CI : une affectation vide redonne le DXIL de `base` octet par octet ; une affectation égale à une stratégie redonne le DXIL de cette stratégie | les deux égalités sur les fixtures, puis sur le dump du propriétaire |
| 2 | **Journal et déduplication** dans `viper-lab` (traduction, DXIL, ISA, mesure, échec), mode simulation | 3 à 4 j | Mac : tests sur un dump synthétique (`synthetic_programs_as_a_dump`) | un second passage ne traduit ni ne compile rien |
| 3 | **Passe de sensibilité et exhaustif F0** sur l'espace exact (96 points au plus par programme) | 1 à 2 j, plus l'exécution | Mac (synthétique), machine du propriétaire (dump) | taille de l'espace effectif et nombre de DXIL uniques par programme |
| 4 | **Exhaustif F2** sur les DXIL uniques des programmes chauds, fronts de Pareto par programme ; premier cas d'usage : `base` contre `wave-flow-proven` et `amd-widen` par programme de calcul, ce que [13](../13-flot-par-wave.md) prévoyait déjà | 2 à 3 j de scripts | machine du propriétaire (RGA, `--amdxc`) | une liste de programmes où une variante exacte domine `base` |
| 5 | **Expérience E1** (question 6) | 4 à 6 j + une session RGA | Mac (énumération, preuves), machine du propriétaire (RGA) | les quatre critères de la question 6 |
| 6 | **Ordonnanceur et courses F4** : priorité T_i × ĝ_i × d_i, plan croisé G1/G2, tests appariés, confirmation | 4 à 6 j | Mac : simulation sur temps synthétiques et sur la première campagne ; carte : une campagne | gains confirmés hors bruit sur au moins un programme, et dispersion par programme relevée |
| 7 | **Ensembles de validation** (partition par hash, groupes de quasi-doublons) et portail de non-régression | 1 à 2 j | Mac | partition stable d'un commit à l'autre |
| 8 | **Trace de décisions par site** (étage S), seulement si 4 ou 5 montrent que des décisions locales comptent | 5 à 8 j | Mac et CI : trace vide = `base` octet par octet | — |
| 9 | **Recherche adaptative** à l'étage S (TPE par la crate `tpe`, recuit, recherche locale), choisie en simulation contre l'aléatoire | 2 à 4 j | Mac (simulation), machine du propriétaire (RGA) | bat l'aléatoire à budget égal sur l'ensemble réservé |
| 10 | **Modèle de rang** F0+F2 → écart F4 | 3 à 5 j | Mac, laisser-un-programme-dehors | après 50 à 100 paires mesurées seulement |
| 11 | **Chaîne de synthèse** à la Souper/Minotaur ou domaine Ruler avec coût RGA | 10 à 20 j | Mac, machine du propriétaire | seulement si E1 trouve une forme exacte gagnante |

**Non recommandé** : un mid-end à e-graph dans le traducteur (4.4) ; l'optimisation bayésienne sur les temps en jeu (2.8, question 2) ; l'apprentissage par renforcement à la CompilerGym ou MLGO (2.9) ; l'importation d'un autotuneur complet (TVM, OpenTuner, Kernel Tuner) : leurs idées servent, leur code mesure des noyaux isolés.

## 8. Ce qui n'a pas pu être vérifié

- **Pages illisibles ou refusées.** Plusieurs PDF n'étaient pas lisibles par l'outil de lecture web ; ceux d'AutoTVM, d'Ansor, de Souper, de Ruler, d'OpenTuner, de Massalin et de Schoonhoven ont été lus en images, page par page. La page ACM de Ruler a répondu 403 (lu dans une copie hébergée à Cambridge) ; `gitlab.freedesktop.org` (shader-db de Mesa) a refusé l'accès par protection anti-robot ; gnu.org a répondu 429 (compatibilité MIT et BSD restée [M]) ; le PDF d'Isaria redirigeait vers un domaine douteux, non suivi ; la copie de Massalin à l'université de Washington demandait une connexion (lue ailleurs).
- **Non vérifié en source primaire.** Mécanismes internes de Hyperband et de BOHB [M] ; détails de BaCO (forêt de faisabilité, chaîne d'arbres) et sa date de conférence [S] ; Denali, Diospyros, Isaria, Enumo, Hydra, TenSet [S] ; extraction de TENSAT [M] ; date du retrait d'AutoTVM et de l'auto-scheduler dans TVM [S] ; reprise de session d'OpenTuner [NV] ; licences d'Herbie et de Minotaur [NV] ; couverture flottante d'Alive2 [NV] ; « optimizer's curse » [M] ; opération fusionnée du DXIL limitée à la double précision [M].
- **Non trouvé.** Aucun modèle de coût appris pour des shaders graphiques, aucun précédent de couche de traduction qui choisit ses variantes au temps GPU mesuré ([04](../04-architectures-alternatives.md), 4.7, déjà [NV]).
- **Inconnues propres à VIper**, qui conditionnent les questions 3 et 4 : la dispersion du temps par programme entre passes (`LARP_CARD_TIMES`) ; la durée d'une passe de `translate` sur le dump et d'une compilation RGA par programme ; l'égalité entre l'ISA hors ligne de RGA et celle du pilote en jeu.

## Sources

Autotuneurs

- Chen et al., *Learning to Optimize Tensor Programs* (AutoTVM), NeurIPS 2018 : https://arxiv.org/abs/1805.08166 (PDF lu : https://arxiv.org/pdf/1805.08166)
- Zheng et al., *Ansor: Generating High-Performance Tensor Programs for Deep Learning*, OSDI 2020 : https://www.usenix.org/system/files/osdi20-zheng.pdf
- Code de l'ordonnanceur de tâches, TVM v0.14 : https://github.com/apache/tvm/blob/v0.14.0/python/tvm/auto_scheduler/task_scheduler.py
- Shao et al., *Tensor Program Optimization with Probabilistic Programs* (MetaSchedule), NeurIPS 2022 : https://arxiv.org/abs/2205.13603 et https://arxiv.org/html/2205.13603v2
- Retrait des composants hérités de TVM : https://discuss.tvm.apache.org/t/phasing-out-legacy-components/17703 ; https://tvm.apache.org/docs/reference/api/python/meta_schedule.html
- Ansel et al., *OpenTuner: An Extensible Framework for Program Autotuning*, PACT 2014 : https://commit.csail.mit.edu/papers/2014/ansel-pact14-opentuner.pdf ; dépôt et bandit AUC : https://github.com/jansel/opentuner, https://github.com/jansel/opentuner/blob/master/opentuner/search/bandittechniques.py
- Akiba et al., *Optuna: A Next-generation Hyperparameter Optimization Framework*, KDD 2019 : https://arxiv.org/abs/1907.10902
- Documentation d'Optuna : https://optuna.readthedocs.io/en/stable/reference/samplers/index.html, https://optuna.readthedocs.io/en/stable/reference/samplers/generated/optuna.samplers.TPESampler.html, https://optuna.readthedocs.io/en/stable/reference/pruners.html, https://optuna.readthedocs.io/en/stable/reference/generated/optuna.pruners.WilcoxonPruner.html, https://optuna.readthedocs.io/en/stable/reference/generated/optuna.storages.JournalStorage.html, https://optuna.readthedocs.io/en/stable/tutorial/20_recipes/001_rdb.html
- Crate `tpe` : https://docs.rs/tpe/latest/tpe/, https://crates.io/crates/tpe
- Kernel Tuner : https://github.com/KernelTuner/kernel_tuner, https://kerneltuner.github.io/kernel_tuner/stable/optimization.html, https://kerneltuner.github.io/kernel_tuner/stable/cache_files.html, https://kerneltuner.github.io/kernel_tuner/stable/user-api.html
- CLTune : https://github.com/CNugteren/CLTune
- pyATF et ATF (Rasch et al., ACM TACO 2021 ; Schulze et al., CC 2025) : https://github.com/atf-tuner/pyATF
- Hellsten et al., *BaCO: A Fast and Portable Bayesian Compiler Optimization Framework* : https://arxiv.org/abs/2212.11142 ; dépôt : https://github.com/baco-authors/baco ; notice : https://weiya711.github.io/pub_md/asplos2024.html
- CompilerGym : https://github.com/facebookresearch/CompilerGym
- Trofin et al., *MLGO* : https://arxiv.org/abs/2101.04808 ; documentation LLVM : https://llvm.org/docs/MLGO.html
- irace : https://mlopez-ibanez.github.io/irace/, https://mlopez-ibanez.github.io/irace/reference/defaultScenario.html ; López-Ibáñez et al., *Operations Research Perspectives* 3 (2016), doi:10.1016/j.orp.2016.09.002
- Li et al., *Hyperband*, JMLR 2018 : https://arxiv.org/abs/1603.06560
- Falkner et al., *BOHB*, ICML 2018 : https://arxiv.org/abs/1807.01774
- SMAC3 : https://github.com/automl/SMAC3
- Kandasamy et al., *Multi-fidelity Gaussian Process Bandit Optimisation*, NIPS 2016 : https://arxiv.org/abs/1603.06288
- Schoonhoven et al., *Benchmarking optimization algorithms for auto-tuning GPU kernels*, IEEE TEVC 2023 : https://arxiv.org/abs/2210.01465 (PDF : https://arxiv.org/pdf/2210.01465)
- Tørring et Elster, *Analyzing Search Techniques for Autotuning Image-based GPU Kernels: The Impact of Sample Sizes* : https://arxiv.org/abs/2203.13577
- Willemsen et al., *Bayesian Optimization for auto-tuning GPU kernels*, PMBS 2021 : https://arxiv.org/abs/2111.14991
- Willemsen et al., *A methodology for comparing optimization algorithms for auto-tuning*, FGCS 159 (2024), doi:10.1016/j.future.2024.05.021 : https://www.dare.uva.nl/id/51a2b051-efa3-4b74-9692-acae486affcb
- Zheng et al., *TenSet*, NeurIPS 2021 Datasets and Benchmarks : https://datasets-benchmarks-proceedings.neurips.cc/paper/2021/hash/a684eceee76fc522773286a895bc8436-Abstract-round1.html ; https://github.com/tlc-pack/tenset
- Kaufman et al., *A Learned Performance Model for Tensor Processing Units*, MLSys 2021 : https://arxiv.org/abs/2008.01040

Super-optimisation et règles

- Massalin, *Superoptimizer: A Look at the Smallest Program*, ASPLOS 1987 : https://www.cse.iitm.ac.in/~krishna/courses/2022/odd-cs6013/MassalinCANews87.pdf
- Joshi, Nelson, Randall, *Denali: A Goal-directed Superoptimizer*, PLDI 2002 : https://people.csail.mit.edu/randall/papers/abstracts/denali.html
- Schkufza, Sharma, Aiken, *Stochastic Superoptimization*, ASPLOS 2013 : https://arxiv.org/abs/1211.0557 (https://ar5iv.arxiv.org/html/1211.0557) ; dépôt : https://github.com/StanfordPL/stoke
- Sasnauskas et al., *Souper: A Synthesizing Superoptimizer* : https://arxiv.org/abs/1711.04422 ; dépôt : https://github.com/google/souper
- Liu, Mada, Regehr, *Minotaur: A SIMD-Oriented Synthesizing Superoptimizer*, OOPSLA 2024 : https://arxiv.org/html/2306.00229v3
- Mukherjee, Regehr, *Hydra: Generalizing Peephole Optimizations with Program Synthesis*, OOPSLA 2024 : https://users.cs.utah.edu/~regehr/generalization-oopsla24.pdf
- Alive2 : https://github.com/AliveToolkit/alive2
- Nandi et al., *Rewrite Rule Inference Using Equality Saturation* (Ruler), OOPSLA 2021, doi:10.1145/3485496 (copie lue : https://www.cl.cam.ac.uk/~ey204/teaching/ACS/R244_2022_2023/papers/NANDI_OOPSLA_2021.pdf) ; dépôt Ruler et Enumo : https://github.com/uwplse/ruler
- Pal et al., *Equality Saturation Theory Exploration à la Carte* (Enumo), OOPSLA 2023 : https://2023.splashcon.org/details/splash-2023-oopsla/68/Equality-Saturation-Theory-Exploration-la-Carte
- Herbie : https://herbie.uwplse.org/, https://herbie.uwplse.org/doc/latest/diagrams.html, https://github.com/herbie-fp/herbie
- VanHattum et al., *Vectorization for Digital Signal Processors via Equality Saturation* (Diospyros), ASPLOS 2021 : https://par.nsf.gov/servlets/purl/10232895
- Thomas, Bornholt, Isaria, ASPLOS 2024 : https://cs.utexas.edu/~sgt/papers/isaria-slides.pdf (non suivi : redirection)

Saturation d'égalités

- Tate et al., *Equality Saturation: A New Approach to Optimization*, POPL 2009 : https://cseweb.ucsd.edu/~lerner/papers/popl09.html ; version LMCS : https://lmcs.episciences.org/1016
- Willsey et al., *egg: Fast and Extensible Equality Saturation*, POPL 2021 : https://arxiv.org/abs/2004.03082 ; https://docs.rs/egg/latest/egg/ ; https://github.com/egraphs-good/egg
- Zhang et al., *Better Together: Unifying Datalog and Equality Saturation* (egglog), PLDI 2023 : https://arxiv.org/abs/2304.04332 ; https://github.com/egraphs-good/egglog
- Fallin, billet sur le mid-end ægraph de Cranelift (2026-04-09) : https://www.cfallin.org/blog/2026/04/09/aegraph ; exposé EGRAPHS 2023 : https://pldi23.sigplan.org/details/egraphs-2023-papers/2/-graphs-Acyclic-E-graphs-for-Efficient-Optimization-in-a-Production-Compiler ; RFC : https://github.com/bytecodealliance/rfcs/pull/27 ; licence : https://crates.io/crates/cranelift-codegen
- Yang et al., *Equality Saturation for Tensor Graph Superoptimization* (TENSAT) : https://arxiv.org/abs/2101.01332

Licences et outils

- Compatibilité Apache-2.0 et GPL : https://www.apache.org/licenses/GPL-compatibility.html
- Crate `z3` : https://crates.io/crates/z3

Documents de VIper cités : [01-etat-des-lieux.md](../01-etat-des-lieux.md), [03-traducteur.md](../03-traducteur.md), [04-architectures-alternatives.md](../04-architectures-alternatives.md), [06-laboratoire.md](../06-laboratoire.md), [08-feuille-de-route.md](../08-feuille-de-route.md), [13-flot-par-wave.md](../13-flot-par-wave.md), [14-soumission-anticipee.md](../14-soumission-anticipee.md), [15-campagne-cache-chaud.md](../15-campagne-cache-chaud.md), [research-architectures.md](../research-architectures.md) ; code : `apps/viper-lab/src/strategy.rs`, `crates/larp-shader/src/lib.rs`, `crates/larp-shader/src/emit/mod.rs`, `crates/larp-shader/src/emit/by_hash.rs`, `crates/larp-shader/vir/rules.rs`.
