# L'autoréglage des commutateurs du traducteur

Branche `viper/autolab-tune`, sur `viper/autolab` où `viper-record` a été fusionnée. Le code est dans `apps/viper-lab/src/tune.rs` et `apps/viper-lab/src/tune/` ; la sous-commande `tune` est enregistrée dans `main.rs`. Elle cherche, programme par programme, les réglages des commutateurs du traducteur qui changent sa sortie, les évalue hors du jeu à trois niveaux de fidélité (L0 à L2) et prépare les comparaisons en jeu (L3), seules à décider. Elle suit les réponses de [recherche-autotuning.md](recherche-autotuning.md), traduit sous la valeur `Options` d'[options.md](options.md) et écrit aux formats de [resultats.md](resultats.md).

Tout a été écrit et testé sur le Mac du développement, avec six programmes synthétiques. Rien n'a tourné sous Windows, contre un vrai RGA, sur le dump du propriétaire ni dans le jeu. Les chiffres de ce document sont des comptes et des temps du Mac sur ces programmes ; aucun ne dit quoi que ce soit de la performance du traducteur sur de vrais shaders.

## Les commandes

```
viper-lab tune space [--inexact]
viper-lab tune run <dumps...> --out DIR [--fidelity l0|l1|l2] [--strategy exhaustive|random|bandit]
    [--full] [--inexact] [--max-evals N] [--max-seconds S] [--per-program N] [--seed N] [--jobs N]
    [--card-times LOG ...]
    [--rga EXE] [--asic gfx1031] [--amdxc DLL] [--rga-arg ARG ...] [--rootsigs DIR] [--rs-bin FILE]
    [--max-compiles N]
viper-lab tune report --out DIR [--inexact] [--card-times LOG] [--margin-pct 2] [--hold-out 5] [--top 50]
viper-lab tune plan --out DIR --card-times LOG [--comparisons 4] [--rounds 6] [--seconds 180] [--eta 3]
    [--margin-pct 2] [--explore 0.1] [--cv 0.05] [--floor-ms 0.005] [--prior-gain 0.02] [--dead-after 2]
    [--hold-out 5] [--seed 1] [--package C:\larp-dev]
viper-lab tune import --out DIR <magasins...> [--threshold-pct 3] [--seed 1]
viper-lab tune replay --out DIR [--inexact] [--fidelity l1|l2] [--budgets 2,4,8,16] [--seeds 20]
    [--strategies exhaustive,random,bandit] [--card-times LOG] [--hold-out 5] [--full]
```

Un nom en majuscules est à donner ; une valeur écrite est le défaut. Pour `tune run`, `--fidelity` vaut `l1`, `--strategy` `exhaustive`, `--seed` 1 et `--jobs` le nombre de cœurs logiques ; les options de `--rga` à `--max-compiles` ne servent qu'à L2.

| Commande | Ce qu'elle fait |
|---|---|
| `tune space` | affiche les commutateurs cherchés et leurs valeurs (les inexactes marquées), ceux gardés à leur défaut et pourquoi, les dépendances, le nombre de points et d'empreintes d'options distinctes |
| `tune run` | évalue les points et écrit `journal.jsonl`, `programs.json`, puis `tune.md` et `tune.json` |
| `tune report` | réécrit `tune.md` et `tune.json` depuis le journal |
| `tune plan` | écrit `plans/<id>.json` (`viper.plan/1`, jamais écrasé), `plan.json` et `plan.md` avec les lignes de commande de `Run-Bench.ps1` |
| `tune import` | ajoute les passes du jeu à `game.jsonl`, leurs comparaisons à `comparisons.jsonl` et les tâches faites à `plans/<id>.journal.jsonl` |
| `tune replay` | rejoue les stratégies sur le journal et écrit `replay.md` et `replay.json` |

`tune run` cherche les programmes du plus chaud au plus froid selon les journaux `--card-times`, chacun sur son propre thread.

L'espace et toutes les empreintes dépendent du modèle d'hôte que donne le shell (`LAB_HOST_*`, `LARP_HOST_MAX_WAVE`, `LARP_VIEW_*`) ; sans rien, c'est le modèle de la RX 6700 XT de `viper-lab translate`. Toutes les commandes `tune` sur un même dossier doivent tourner avec les mêmes. Les commutateurs `LARP_*` du shell ne sont jamais pris, comme dans `translate`.

## L'espace de recherche

`tune/space.rs` donne un rôle à chacun des vingt commutateurs de `larp_shader::SWITCHES`. Seuls les leviers sont cherchés ; les autres restent à leur défaut, `LARP_SHADER_OPT` à toutes ses passes.

| Rôle | Commutateurs |
|---|---|
| levier | les neuf du tableau suivant |
| contournement | `LARP_BVH_FENCES`, `LARP_DEFER_DISCARDS`, `LARP_HEAP_FIRST_LANE`, `LARP_HEAP_NONUNIFORM`, `LARP_NO_LIVE_QUADS`, `LARP_MESH_COUNTS`, `LARP_MESH_EDGE_FLAGS` |
| hôte | `LARP_NATIVE_HALF_OPS` |
| diagnostic | `LARP_SHADER_OPT`, `LARP_SHADER_LOOP_LIMIT`, `LARP_LOOP_REPORT` |

Un test vérifie que la table nomme exactement `larp_shader::SWITCHES`, dans l'ordre, et que chaque valeur non par défaut, posée seule par `Options::from_vars`, change `Options::digest` : l'analyseur du traducteur la lit vraiment.

| Levier | Valeurs, défaut en premier | Exactitude |
|---|---|---|
| `LARP_AMD_WIDEN` | `default`, `off`, `all` | exact sous l'hypothèse de l'élargissement ; n'agit que sur un hôte AMD, sinon gardé au défaut |
| `LARP_JOIN_EDGES` | `1`, `0` | exact |
| `LARP_LEGACY_MUL_FORM` | `default`, `or`, `minabs`, `masked`, `fast` | `or` et `minabs` exacts, `masked` et `fast` inexacts |
| `LARP_LEGACY_MUL_PROOFS` | `0`, `1` | exact |
| `LARP_LOOP_EXIT` | `1`, `0` | `0` diffère pour une lane arrêtée par la limite d'itérations ; compté dans l'étude exacte, comme la recherche l'a compté |
| `LARP_WAVE_FLOW` | `off`, `proven` | exact sous un théorème pas encore démontré |
| `LARP_FAST_LEGACY_MUL` | `0`, `1`, `guarded` | `1` et `guarded` inexacts |
| `LARP_FMA_FORM` | `fmad`, `fast`, `split` | `fast` et `split` inexacts ; le défaut `fmad` n'est noté exact que là où le pilote fusionne, ce que celui du propriétaire n'a pas fait |
| `LARP_SCALAR_MEMORY` | `0`, `1` | `1` inexact |

La valeur par défaut s'écrit en laissant la variable non posée. Les valeurs inexactes n'entrent qu'avec `--inexact`, dans une étude à part, et chaque candidat inexact porte la raison « inexact: a study only, never a default ».

Les dépendances sont déclarées comme données (`NEEDS`), et un point qui en viole une n'est pas engendré. Une `LARP_LEGACY_MUL_FORM` autre que `default` demande `LARP_FAST_LEGACY_MUL` dans {`0`, `guarded`} ; `LARP_LEGACY_MUL_PROOFS=1` demande `LARP_FAST_LEGACY_MUL` dans {`0`, `guarded`} et `LARP_LEGACY_MUL_FORM` dans {`default`, `or`, `minabs`} ; `LARP_FAST_LEGACY_MUL=guarded` demande `LARP_LEGACY_MUL_FORM` dans {`default`, `or`, `minabs`}. Elles viennent du code de `legacy_mul` dans `lower.rs` : avec `LARP_FAST_LEGACY_MUL=1`, la fonction rend son résultat avant de lire la forme, et les formes `masked` et `fast` le rendent avant les preuves.

L'étude exacte cherche 6 commutateurs et compte 144 points ; avec `--inexact`, 9 commutateurs et 2 160 points (15 combinaisons des commutateurs du produit legacy × 144) ; sur un hôte qui n'est pas AMD, 48 points. Chaque point a sa propre empreinte `Options::digest` (144 empreintes distinctes pour 144 points, vérifié par un test). Cette empreinte est la clé canonique du point ; les traductions sont rangées sous ses 16 premiers chiffres hexadécimaux.

Un point s'applique à tous les programmes (variante globale) ; par programme, chaque programme garde son meilleur point. Le jeu ne peut prendre un point pour un seul programme que si chaque commutateur qu'il déplace accepte une liste de hachages de programmes, ce qui n'est vrai aujourd'hui que de `LARP_AMD_WIDEN`. Tout autre point est global dans le jeu, et le rapport le dit pour chaque candidat.

## Les fidélités

`tune/eval.rs`.

**L0** traduit dans le processus par `emit::translate`, sous `emit::with_options(&options)` et dans un `catch_unwind`. Un refus (`ShaderError`) est enregistré `refused` avec son texte, une panique `failed` avec « panic: ... » : le point est infaisable, il n'est jamais abandonné en silence. Sortie : le BLAKE3 du conteneur DXIL (32 chiffres hexadécimaux) et sa taille.

**L1** fait la même chose par `emit::stats::translate`, et garde les statistiques que `viper-lab translate` enregistre : instructions DXIL, blocs, valeurs vivantes au plus (total, vectorielles et scalaires selon le modèle de divergence), branches divergentes, octets du DXIL.

**L2** écrit chaque DXIL distinct sous `<dxil16>.<stage>.dxil` dans `<out>/l2/`, avec à côté le `<program>.rootsig` copié de `--rootsigs`, et le passe au backend RGA de `viper-lab` (`rga::run`, la même ligne de commande que `backend rga`). La réussite se juge aux fichiers que RGA laisse, jamais à son code de sortie, qui vaut 0 même en cas d'échec : sans listage, la compilation est `failed`. L'empreinte d'ISA est le BLAKE3 des lignes d'instructions du listage (commentaires, adresses, étiquettes et en-têtes retirés, espaces réduits à un, registres gardés), plus les comptes de VGPR, de SGPR et d'octets de scratch ; une seconde empreinte, la « forme », ne prend que les mnémoniques. Comptes gardés : `instructions`, `vector`, `scalar`, `vgprs`, `sgprs`, `scratch_bytes`, `wave` (64 si RGA n'en dit rien), `waves_per_simd` (par `report::waves_per_simd` de `viper-lab`), `code_bytes`. Le DXIL est retraduit depuis le point le plus simple qui l'a donné ; si les octets ne redonnent pas l'empreinte enregistrée, la compilation est `failed` avec « not deterministic ». La chaîne d'outils est enregistrée : l'ASIC, le BLAKE3 de l'exécutable de RGA (16 chiffres), celui d'`amdxc64.dll` ou « rga-default », les arguments en plus.

**L3** n'est pas lancé par l'autoréglage : il produit un plan de mesure et importe ses passes (voir plus bas).

La déduplication tient à deux règles. Une même empreinte de DXIL ne se compile qu'une fois, entre programmes et d'un lancement à l'autre : la clé de compilation est l'empreinte du DXIL plus la chaîne d'outils du compilateur. Une même empreinte d'ISA ne se mesure pas : un candidat dont l'ISA égale celle de base est « same ISA as base: nothing to measure », et de plusieurs candidats d'un programme qui partagent une ISA, seul le premier va au jeu.

## Les stratégies

`tune/search.rs`. Une stratégie travaille par programme, à une fidélité. Toutes commencent par base. Une découverte est un point faisable dont la sortie (le DXIL, l'ISA à L2) n'a pas encore été vue. Les fidélités basses ne classent jamais.

L'**exhaustive** évalue base, puis chaque commutateur déplacé seul (la passe de sensibilité : 8 déplacements seuls dans l'étude exacte), puis le reste. Par défaut elle élague : un commutateur dont aucun déplacement seul n'a changé la sortie reste à son défaut. `--full` garde tout, puisqu'un commutateur inerte seul peut agir en combinaison.

L'**aléatoire** évalue base, puis tire les points uniformément sans remise, avec une graine. C'est la référence de toute autre méthode.

Le **bandit** reprend le bandit AUC d'OpenTuner (C = 0,05, fenêtre de 500) sur trois techniques : un point au hasard pas encore essayé, un commutateur de la dernière découverte déplacé, le prochain déplacement seul pas encore essayé. Une technique est créditée quand elle fait une découverte.

### L'échelle de promotion

La réduction successive entre fidélités prend la forme d'une échelle de promotion. L0 et L1 ne rejettent que sur des critères durs (refusé, échoué) et dédupliquent ; chaque DXIL distinct faisable monte à L2, programmes chauds d'abord, jusqu'à `--max-compiles`. L2 rejette sur des critères durs (RGA sans listage, plus d'octets de scratch que base, moins de vagues par SIMD que base), puis classe par front de Pareto sur (vectorielles, scalaires, VGPR, scratch). Il garde le front et les candidats dans la marge δ (`--margin-pct`, 2 %) : un candidat dominé, par base ou par un membre du front, et de plus de δ sur au moins un compte est écarté ; dominé de δ ou moins sur chaque compte, il reste. `tune plan` garde ensuite, par programme, un candidat sur η (`--eta`, 3), pris en tête de l'ordre : le front d'abord, puis la marge.

À un seul niveau, la réduction successive se ramènerait à l'aléatoire plus la déduplication que toutes les stratégies ont déjà ; le rejeu ne la liste donc pas. Ses promotions ne se jugeront qu'avec des résultats L3.

### Le rejeu

`tune/replay.rs` reprend le mode simulation de Kernel Tuner. Chaque stratégie est relancée sur les programmes dont le journal tient tous les points (à L2, aussi l'ISA de chaque point faisable) ; la table répond à la place du traducteur. Le score à un budget est la part des sorties distinctes du programme trouvées (à L2, aussi la part de son front de Pareto trouvée), en moyenne sur les graines et les programmes, les programmes réservés comptés à part. Le verdict par budget : le bandit « beats random » seulement s'il trouve plus que l'aléatoire, de plus de 0,02 des sorties, à la fois sur les programmes non réservés et sur les réservés ; sinon « keep random ». Le rejeu à L1 demande un lancement `--full`, celui à L2 l'ISA de chaque point.

## Budgets et allocation des mesures GPU

`tune/budget.rs` et `tune/plan.rs`.

Un lancement s'arrête à `--max-evals` (évaluations nouvelles ; ce que le journal contient déjà est gratuit), à `--max-seconds` ou à `--per-program`. Un lancement arrêté dit quelle limite l'a arrêté et reprend à l'appel suivant.

La détectabilité d'un gain est d = Φ(ĝ / (s·√(2/n)) − z₀,₉₇₅), avec s = max(cv, floor_ms / T) et n le nombre de manches. Le cv d'un programme vient des passes du côté de référence dans `game.jsonl` quand il y en a deux ou plus, sinon de `--cv` (0,05) ; le plancher est de 0,005 ms, le journal donnant trois décimales. Les tests vérifient que d croît avec le gain et les manches, décroît avec la dispersion, et vaut 0,5 quand ĝ / (s·√(2/n)) atteint z₀,₉₇₅.

Le gain prédit ĝ se tire des ISA : max(part des instructions vectorielles économisées, ¼ × part des scalaires économisées, ½ × (1 − vagues de base / vagues du candidat)). C'est un a priori, à recalibrer contre les paires mesurées en jeu. Sans aucune ISA, ĝ vaut `--prior-gain` (0,02) et la cible est marquée exploratoire.

La priorité d'un candidat d'un programme est T × ĝ × d, où T est le temps par image du programme en millisecondes, lu dans les journaux `LARP_CARD_TIMES` par `cardtimes::parse`, moyenne sur les journaux donnés. Un côté de comparaison est un environnement pour tout le jeu : les commutateurs du point, et `LARP_CARD_TIMES=1` des deux côtés. Sa valeur est la somme des priorités des programmes qu'il vise et qui ne sont pas réservés, les programmes légers comptés par groupes.

La longue traîne se compte par groupes. Une cible de d < 0,5 dont l'ISA n'est pire que celle de base sur aucun compte rejoint, sur ce côté, le groupe de son étage ; un groupe de deux programmes ou plus vaut T_G × ĝ_G × d_G sur la somme de leurs temps (ĝ_G pondéré par le temps, dispersion de la somme tirée de dispersions supposées indépendantes). Un programme sans temps dans les journaux n'est pas une cible ; le plan les compte (« they take what a global side decides »).

Les candidats par programme que le jeu prend par liste (seulement `LARP_AMD_WIDEN`) font une comparaison croisée : les programmes sont distribués entre A et B dans l'ordre de priorité, chaque côté pose la liste par défaut plus le choix propre de ses programmes, et chaque moitié sert de témoin à l'autre.

Le choix des comparaisons prend les côtés par valeur, sauf une part `--explore` (0,1) des `--comparisons`, tirée au hasard (avec la graine) parmi les autres côtés qui valent quelque chose : l'ε-glouton d'Ansor. La règle de l'abandon écarte, avec sa raison, le candidat d'un programme mesuré `--dead-after` fois (2) sans verdict amélioré ou dégradé.

## Journal, cache et reprise

`tune/journal.rs` et `tune/record.rs`. `journal.jsonl` reçoit une ligne `viper.run/1` (le `Run` de `viper-record`, `run_id` scellé) par évaluation, ajoutée à la fin de l'évaluation, jamais réécrite.

| Champ | Contenu |
|---|---|
| `bench` | `offline.shader.translate` (L0), `offline.shader.dxil` (L1), `offline.shader.isa` (L2) ; paramètre `program`, ou `dxil` à L2 |
| `variant` | nom = libellé du point ; `settings` = les commutateurs posés et les 16 premiers chiffres de l'empreinte d'options |
| `provenance` | outil « viper-lab tune », version, durée |
| `host` | l'hôte détecté |
| `toolchain` | traducteur = `larp_shader::SOURCES`, `translator_diagnostics`, `rules` (16 chiffres de `emit::rules_for(container)`), et à L2 l'identité de RGA |
| `conditions` | à L1, les hypothèses du modèle de divergence ; à L2, le programme |
| `status`, `reason`, `counters` | l'issue et les comptes de la fidélité |

Les clés propres à l'autoréglage voyagent dans un champ de premier niveau de plus, `tune` (clé, fidélité, sujet, empreinte d'options, DXIL, ISA, forme). Les lecteurs de `viper-record` l'ignorent par leur règle : un champ inconnu d'un schéma connu est ignoré. Toute la sérialisation des enregistrements est dans `record.rs`.

La clé de traduction est (fidélité, programme, empreinte d'options sur 16 chiffres, empreinte de `rules_for`, hypothèses). La clé de compilation est l'empreinte du DXIL plus la chaîne d'outils du compilateur.

À l'ouverture, chaque ligne est relue. Une évaluation faite par un autre traducteur (empreinte `SOURCES` ou drapeau `diagnostics` différents de ceux de ce build) est comptée par traducteur et jamais reprise ; le lancement affiche « N translations of another translator not reused ». Les lignes illisibles, celles d'une écriture interrompue, sont comptées. Un saut de ligne final manquant est ajouté avant d'écrire. Le build `diagnostics` se détecte ainsi : `Options::from_vars` avec `LARP_SHADER_LOOP_LIMIT=256` ne relit 256 que dans ce build.

Un lancement interrompu reprend : la même stratégie, la même graine et les réponses du journal redonnent la même recherche. Testé : un lancement coupé à 10 évaluations puis repris écrit exactement les évaluations d'un lancement d'une traite, chaque clé une fois, et un troisième lancement n'ajoute rien.

## Validation

`tune/holdout.rs`, le rapport et le rejeu.

Les quasi-doublons forment un groupe : le BLAKE3 des mnémoniques console du programme dans l'ordre (décodeur gfx10, registres et constantes ignorés). Les deux programmes synthétiques qui ne diffèrent que d'une constante partagent un groupe.

Un groupe est réservé si son empreinte sur 64 bits est un multiple de `--hold-out` (5). Ensuite, dans chaque strate qui a deux groupes ou plus et aucun réservé, le groupe de plus petite empreinte l'est aussi. La strate est l'étage plus le décile de temps parmi les programmes chronométrés, sinon l'étage plus la puissance de deux du nombre d'instructions console. L'appartenance ne dépend que de l'empreinte du groupe : un test ajoute des programmes et vérifie qu'aucun programme déjà là ne change de côté. `programs.json` garde l'étage, le groupe et le nombre d'instructions de chaque programme.

La table globale classe sur les programmes non réservés et montre les réservés dans leurs propres colonnes ; le rejeu rend les deux ensembles ; les programmes réservés ne comptent jamais dans la valeur d'un côté.

La sortie applique une règle de formulation : chaque compte statique porte « static, not a verdict » ou « not a ranking », chaque résultat L3 porte « confirm in a new campaign », et l'en-tête du rapport dit que seul un résultat L3 confirmé décide.

## Le rapport

`tune/page.rs` écrit `tune.md` et `tune.json`. L'en-tête donne le traducteur, la fidélité atteinte et le compilateur. Suivent la table des strates réservées, puis la table globale : les points qui donnent à chaque programme la même sortie forment une ligne, nommée par le plus simple ; ses colonnes comptent les programmes dont le DXIL change, ceux qui deviennent infaisables, ceux dont les deux ISA sont connues, puis donnent la variation des instructions vectorielles pondérée par le temps en jeu et le nombre de programmes meilleurs et pires, pour les programmes non réservés et pour les réservés. Puis, par programme (les `--top` plus lourds, sinon les premiers par clé), une table état / point / points semblables / ISA (vectorielles, scalaires, VGPR, scratch) / comparaison en jeu / raisons. Enfin un résumé des raisons d'infaisabilité. Les états possibles : base, front, dans la marge, en attente de L2, dominé, rejeté, même ISA que base, même DXIL que base, infaisable.

## Le plan de mesure et son retour (L3)

`tune plan` écrit un plan `viper.plan/1` par comparaison, fait par `Spec::plan` de `viper-record` : genre `game`, au moins six manches (exigé par `viper-record`), variantes A et B dont les réglages portent le point, le paquet et l'environnement, une instance `game.card.program`. L'identifiant est « tune- » suivi de 12 chiffres hexadécimaux du BLAKE3 des sources du traducteur, des environnements et de la raison : la même comparaison reçoit le même identifiant, et un fichier de plan n'est jamais écrasé.

`plan.md` donne une ligne par comparaison :

```powershell
.\scripts\bench\Run-Bench.ps1 -Package $pkg -EnvA @{...} -EnvB @{...} -Runs <rounds> -Seconds <s> -Label <id> -OutDir $tune\bench
```

puis les commandes d'importation. `Run-Bench.ps1` ne lit pas le fichier de plan : il tire lui-même, de sa graine, l'ordre de A et B dans chaque manche (`-Order random`, son défaut), et en garde la graine et la place dans `run.json` puis dans les enregistrements importés ; l'ordre qu'il joue n'est donc pas celui que `Spec::plan` a tiré. Le libellé, égal à l'identifiant du plan, est ce qui apparie les passes à l'importation.

`tune import` lit les magasins écrits par `viper-lab results import bench` et garde les passes `game.card.program` dont l'identifiant de plan est celui d'un plan de l'autoréglage. Il les ajoute à `<out>/game.jsonl` (sans doublon, par `run_id`), calcule par programme une `viper.comparison/1` par `viper_record::compare` et l'ajoute à `<out>/comparisons.jsonl` (sans doublon, par `comparison_id` : une réimportation n'ajoute rien). L'appariement se fait par manche quand les deux côtés ont les manches du plan ; en dessous de 10 paires, l'intervalle est celui de Student sur les log-rapports, et le test celui de Wilcoxon signé. Le seuil δ est `--threshold-pct` (3 %). Pour chaque tâche faite, une ligne `viper.task/1` va dans `plans/<id>.journal.jsonl`, pour que `viper-lab results plan status` fonctionne. Le rapport montre ensuite les comparaisons dans la colonne « comparaison en jeu ».

## Tests

Treize tests de l'autoréglage, dans `apps/viper-lab/src/tune/tests.rs`, tous sur le Mac : la table de l'espace contre `SWITCHES` et les analyseurs ; les tailles de l'espace et ses dépendances ; les stratégies commencent à base, trouvent ce qui agit, suivent la graine, s'arrêtent quand on le leur dit ; le front, la marge, les rejets durs et la promotion η ; la partition réservée et sa stabilité ; la détectabilité ; un refus enregistré infaisable ; la reprise, le refus de reprendre les enregistrements d'un autre traducteur, et la lecture des enregistrements par `viper_record::store` ; la normalisation des ISA ; un substitut de RGA en script shell, jugé par ses fichiers (unix seulement) ; chaque DXIL distinct passé une fois par le substitut et jamais plus (unix seulement) ; le plan, des passes de jeu fabriquées importées en comparaisons et montrées dans le rapport ; le rejeu sur une table complète.

Le substitut de RGA est un script shell : aucune ISA de ces tests ne vient de RGA. Les passes de jeu du test d'importation sont fabriquées (B plus rapide de 10 %) et ne sont pas des mesures. Les programmes synthétiques sont les six programmes de calcul de `crate::tests` (`scale_8`, `scale_9`, `masked`, `uniform`, `lane_loop`, `first_lane`), écrits en dump par le test ignoré `tests::the_synthetic_programs_as_a_dump` avec `VIPER_LAB_DUMP=<dossier>`. Aucune donnée du jeu n'y entre, et les programmes de test de `larp-shader` ne sont pas accessibles hors de ses tests.

`cargo test -p viper-lab` : 86 réussis, 2 ignorés (tous deux antérieurs à cette branche). Clippy ne signale rien dans `viper-lab`. Le contrôle de types Windows (`cargo check -p viper-lab --tests --target x86_64-pc-windows-msvc`, avec les bouchons MSVC) passe sans avertissement. Les tests de `viper-lab` tournent dans les jobs `portable` (Linux) et `windows` ; le premier passage de la branche du laboratoire (exécution archived, commit `a1be5eb`, vert en entier) précédait la fusion de l'autoréglage, et le second, sur la branche entièrement fusionnée, est en cours à la rédaction : aucun passage n'a encore lancé ces tests.

## Observé sur le Mac, programmes synthétiques

Apple M3, 8 cœurs, macOS, build release, 8 threads, les six programmes de calcul synthétiques ci-dessus, de 9 à 18 instructions console. Tout ce qui suit est observé sur le Mac, programmes synthétiques : ni un temps ni un compte de ce paragraphe ne vaut pour le traducteur sur de vrais shaders.

**Étude exacte, exhaustive `--full` à L1.** 864 évaluations, 0 refusée, 0 échouée ; 11 DXIL distincts en tout, et par programme 1, 2 et 2 (minimum, médiane, maximum) ; 78,5 points par DXIL distinct. Sur les six programmes, les 144 points font 8 classes : 24 points donnent à chaque programme la sortie de base, les 120 autres font 7 lignes de la table globale. L'exhaustive élaguée (le défaut) fait 54 évaluations, 9 par programme : base et les 8 déplacements seuls, sans aucune combinaison, puisque aucun de ces programmes n'a deux commutateurs qui agissent. Elle trouve les mêmes 11 DXIL : l'élagage n'a rien perdu ici.

**Étude inexacte.** `--full` : 12 960 évaluations, 0 refusée ; 21 DXIL distincts, par programme 1, 2 et 7 ; 617 points par DXIL ; en global, 2 016 points en 27 lignes, plus 144 points qui donnent la sortie de base. Élaguée : 100 évaluations, les mêmes 21 DXIL.

**Ce qui agit.** Changent le DXIL d'au moins un de ces programmes : `LARP_JOIN_EDGES=0`, `LARP_LOOP_EXIT=0`, `LARP_LEGACY_MUL_FORM=or`, et dans l'étude inexacte `LARP_LEGACY_MUL_FORM` `masked` et `fast`, `LARP_FAST_LEGACY_MUL` `1` et `guarded`. Inertes sur les six : `LARP_LEGACY_MUL_PROOFS`, `LARP_WAVE_FLOW`, `LARP_AMD_WIDEN`, `LARP_FMA_FORM`, `LARP_SCALAR_MEMORY`. `LARP_LEGACY_MUL_FORM=minabs` donne le DXIL du défaut, le modèle d'hôte étant RDNA 2, dont la forme par défaut est `minabs`. Ces programmes n'ont ni multiplication-addition fusionnée, ni lecture de la mémoire du titre, ni saut sur un masque de lanes dont la région soit prouvée invariante, ni programme de la liste d'élargissement, ce qui explique une partie de l'inertie ; cela ne dit rien des vrais shaders.

**Temps par traduction**, mesuré dans le lancement pendant que 8 threads traduisent, trois lancements chacun (l'intervalle donne le plus petit et le plus grand des trois) :

| Fidélité | Minimum | Médiane | Maximum |
|---|---|---|---|
| L1 | 0,096 à 0,126 ms | 0,201 à 0,219 ms | 1,35 à 2,64 ms |
| L0 | 0,104 à 0,115 ms | 0,289 à 0,294 ms | 0,63 à 1,10 ms |

Sur des programmes aussi petits, les statistiques de L1 ne coûtent rien de visible et L0 n'est pas moins cher. En build debug, la médiane est de 1,2 à 1,6 ms. Durée de la recherche : 0,07 à 0,11 s pour 864 évaluations ; 1,17 s pour 12 960 (1,39 s pour la commande entière, rapport compris). Reprendre le journal complet de 12 960 enregistrements (relu, rien évalué, rapport écrit) : 0,35 s. Le journal pèse environ 1,4 Ko par évaluation : 1 197 577 octets pour 864, 18 931 989 pour 12 960.

**Rejeu à L1, 50 graines.** Part des DXIL distincts d'un programme trouvée ; dans chaque case, programmes non réservés / réservés.

| Étude | Budget | Exhaustive | Aléatoire | Bandit |
|---|---|---|---|---|
| exacte | 2 | 0,625 / 0,500 | 0,805 / 0,670 | 0,793 / 0,740 |
| exacte | 4 | 0,750 / 0,500 | 0,925 / 0,890 | 0,823 / 0,750 |
| exacte | 8 | 1,000 / 1,000 | 0,985 / 0,990 | 0,980 / 0,930 |
| exacte | 16 | 1,000 / 1,000 | 1,000 / 1,000 | 1,000 / 1,000 |
| inexacte | 4 | 0,750 / 0,143 | 0,978 / 0,420 | 0,805 / 0,289 |
| inexacte | 16 | 1,000 / 0,857 | 1,000 / 0,820 | 1,000 / 0,740 |
| inexacte | 32 | 1,000 / 1,000 | 1,000 / 0,949 | 1,000 / 0,914 |

Par la règle, le bandit ne bat jamais l'aléatoire : « keep random ». L'ensemble réservé compte ici 2 programmes sur 6, les deux programmes `scale` quasi doublons, un seul groupe : beaucoup trop peu pour conclure quoi que ce soit. Le tableau montre le mécanisme et rien de plus.

**L2 avec le substitut en script shell.** Les 11 DXIL distincts sont compilés une fois ; un second lancement ne compile rien. Ces ISA sont celles du substitut : il n'existe aucune observation d'ISA.

## Ce que Codex lance sur la machine du propriétaire

Dans PowerShell, depuis le dépôt, au commit du paquet mesuré. `$W` est le dossier de campagne de [15-campagne-cache-chaud.md](../15-campagne-cache-chaud.md), `$RGA` l'exécutable de RGA, `$AMDXC` l'`amdxc64.dll` du pilote installé, et `$W\run\play.log` les journaux `LARP_CARD_TIMES` d'une passe à cache chaud. Ce sont des exemples : chacun met ses propres chemins.

```powershell
cargo build --release -p viper-lab
$lab = ".\target\release\viper-lab.exe"

& $lab tune run $W\dump2 --out $W\tune --fidelity l1 --card-times $W\run\play.log

& $lab tune run $W\dump2 --out $W\tune --fidelity l2 --card-times $W\run\play.log `
    --rga $RGA --amdxc $AMDXC --rootsigs $W\hot\rootsig `
    --rga-arg=--all-model --rga-arg=6_6 --max-compiles 500 --jobs 4

& $lab tune report --out $W\tune --card-times $W\run\play.log

New-Item -ItemType Directory -Force $W\tune-full\dump | Out-Null
foreach ($k in $set) { Copy-Item "$W\dump2\$k.cdxil" $W\tune-full\dump\ }
& $lab tune run $W\tune-full\dump --out $W\tune-full --full --fidelity l2 --card-times $W\run\play.log `
    --rga $RGA --amdxc $AMDXC --rootsigs $W\hot\rootsig --rga-arg=--all-model --rga-arg=6_6 --jobs 4
& $lab tune replay --out $W\tune-full --fidelity l2 --card-times $W\run\play.log

& $lab tune plan --out $W\tune --card-times $W\run\play.log --package <paquet de la version> --comparisons 4

& $lab results import bench $W\tune\bench --out $W\tune\game.jsonl --condition cache=warm
& $lab tune import --out $W\tune $W\tune\game.jsonl
& $lab tune report --out $W\tune --card-times $W\run\play.log
```

Le premier `tune run` passe tout le dump à L1, en exhaustive élaguée ; il se reprend, et `--max-seconds` permet de l'arrêter pour le relancer plus tard. Avant L2, il faut les signatures racines des programmes à compiler, faites comme à l'étape 4d de 15-campagne-cache-chaud.md (`LARP_ROOT_DUMP` avec `larp.exe translate --pipelines`, `LARP_VIEW_HEAP_LIMIT=999999`, `LARP_VIEW_TITLE_LIMIT=606782`), dans `$W\hot\rootsig\<hash>.<stage>.rootsig`. Le second `tune run` compile les DXIL distincts, programmes chauds d'abord. La paire `--all-model 6_6` est celle dont la première campagne a eu besoin pour l'étage de sommets auxiliaire des programmes pixel ; 500 est une suggestion pour dimensionner la première session. Le rejeu demande une table complète : chaque point de chaque programme (`--full`) et, à `l2`, l'ISA de chacun ; l'exhaustive élaguée du dossier principal n'en donne pas. Il tourne donc dans un dossier à part, sur l'ensemble chaud `$set` de l'étape 4d (les programmes chronométrés et vingt légers) : 144 points par programme.

Après `tune plan`, Codex lance les lignes `Run-Bench.ps1` de `$W\tune\plan.md`, jeu à cache chaud, puis importe. Un gagnant n'est confirmé que par une seconde campagne : `tune plan` relancé, que la règle de l'abandon et les comparaisons de `comparisons.jsonl` orientent.

À rapporter : `tune.md`, `tune.json`, `replay.md`, `plan.md`, `plan.json`, `comparisons.jsonl` et les lignes de résumé des lancements. Aucun listage, aucun DXIL, rien du titre.

## Ce qui n'est pas fait ou pas vérifié

Rien n'a tourné sous Windows, contre un vrai RGA, sur le dump du propriétaire ni dans le jeu. Les tests de `viper-lab` tournent dans les jobs `portable` (Linux) et `windows` ; le premier passage de la branche du laboratoire (exécution archived, commit `a1be5eb`, vert en entier) précédait la fusion de l'autoréglage, et le second, sur la branche entièrement fusionnée, est en cours à la rédaction : aucun passage n'a encore lancé ces tests.

L'empreinte d'ISA et le traitement des étages reposent sur les fichiers que RGA laisse. La disposition réelle de ces fichiers sous l'autoréglage n'a jamais été vue ; le backend RGA du laboratoire lui-même est marqué non testé contre un vrai RGA. Que l'ISA de RGA hors ligne égale celle que le pilote produit en jeu est une hypothèse non vérifiée ; la recherche demande de la contrôler avec RGP sur quelques programmes.

Le validateur DXIL (`dxil.dll`) n'est pas encore un critère dur : il n'existe que sous Windows (`emit::validator`).

Les décisions par site (l'étage S de la recherche) et un mécanisme d'affectation par programme dans le traducteur (l'étage P) n'existent pas. Un gagnant par programme autre que `LARP_AMD_WIDEN` ne peut être pris par le jeu que globalement.

Les poids de l'a priori de gain (¼ pour les scalaires, ½ pour les vagues) et la dispersion par défaut de 0,05 sont des hypothèses à recalibrer sur les premières paires mesurées ; la dispersion d'une passe à l'autre des temps par programme n'est pas connue aujourd'hui.

`Run-Bench.ps1` ne lit pas les plans et tire son propre ordre des côtés dans la manche. Les interactions entre programmes d'un même côté ne sont pas séparées : il n'y a pas de plan à trois côtés A/B1/B2, `Run-Bench.ps1` n'en a que deux. Un verdict apparié demande les 6 manches du plan ; moins de passes donnent `inconclusive` (règle de `viper-record`).

L'ensemble réservé des programmes synthétiques compte 2 programmes : aucune affirmation de généralisation n'en sort. Les temps de traduction ci-dessus sont ceux de programmes de 9 à 18 instructions et ne s'extrapolent pas au dump.

## Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | Validé sur la RX 6700 XT |
|---|---|---|---|---|---|
| Espace de recherche, domaines, dépendances, empreintes | oui | oui | oui | en cours (second passage de la CI) | sans objet |
| L0 et L1 dans le processus | oui | oui (programmes synthétiques) | oui | en cours (second passage de la CI) | en attente (dump du propriétaire) |
| L2 par RGA, jugé par les fichiers, empreinte d'ISA | oui | oui avec un substitut de RGA, pas RGA | oui | en cours (second passage de la CI) | en attente |
| Journal, reprise, invalidation par traducteur | oui | oui | oui | en cours (second passage de la CI) | en attente |
| Stratégies exhaustive, aléatoire, bandit | oui | oui | oui | en cours (second passage de la CI) | sans objet |
| Rejeu | oui | oui (L1) | oui | en cours (second passage de la CI) | en attente (rejeu L2 sur les ISA du propriétaire) |
| Promotion entre fidélités (halving, front et marge, η) | oui | oui (tables fabriquées) | oui | en cours (second passage de la CI) | en attente |
| Allocation des mesures GPU, groupes, plan viper.plan/1 | oui | oui (temps fabriqués) | oui | en cours (second passage de la CI) | en attente |
| Import des passes, comparaisons viper.comparison/1, journal viper.task/1 | oui | oui (passes fabriquées) | oui | en cours (second passage de la CI) | en attente |
| Réservés par hash, quasi-doublons, strates | oui | oui | oui | en cours (second passage de la CI) | sans objet |
| Rapport tune.md et tune.json | oui | oui | oui | en cours (second passage de la CI) | en attente |
