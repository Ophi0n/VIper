# La chaîne autolab : de la capture au verdict en jeu

Branche `viper/autolab-chain`, sur `viper/autolab` à `3284823`, le commit qui a fusionné les options par programme du jeu (`LARP_PROGRAM_OPTIONS`, branche `viper/autolab-program-options`). Sept commits de code :

| Commit | Contenu |
|---|---|
| `4c2953b` | `viper-capture` : paquets synthétiques qui portent un programme console |
| `3a497c1` | `viper-probe replay` : jumeau A/A, fichier de variantes, texte des réglages dans les enregistrements, changements lus par `Options::changed` |
| `4f3d122` | `viper-lab autolab variants`, `run` et `verify` |
| `5f3a7f9` | CI : `autolab run` de bout en bout sur WARP |
| `4424e0f` | `viper-probe replay` : les variantes sous `LARP_AMD_WIDEN=all` refusées sauf `--allow-widen-all` |
| `20660e1` | `viper-lab autolab` : `LARP_AMD_WIDEN=all` laissé de côté sauf demande |
| `0042c7c` | test : de bout en bout sur WARP, sur un programme console à trois variantes |

Le code est dans `apps/viper-lab/src/autolab.rs` et `apps/viper-lab/src/autolab/` (`variants.rs`, `run.rs`, `probe.rs`, `select.rs`, `page.rs`, `verify.rs`, `tests.rs`), dans `apps/viper-probe/src/replay.rs`, et dans `crates/viper-capture/src/synthetic.rs` et `verdict.rs`. La chaîne relie des outils déjà décrits : la capture et le rejeu de niveau A ([capture-niveau-a.md](capture-niveau-a.md)), l'espace exact de l'autoréglage ([autotuning.md](autotuning.md)), les options par programme ([options.md](options.md), « Options par programme dans le jeu ») et les comparaisons de `viper-record` ([resultats.md](resultats.md)).

Tout a été écrit et testé sur le Mac du développement. Rien n'a tourné sous Windows, sur WARP ni sur la RX 6700 XT. Ce document ne contient aucun temps mesuré ; ses seuls nombres observés sont des comptes de traductions sur des programmes synthétiques.

## À quoi sert la chaîne

Un programme de calcul chaud est capturé en jeu. La chaîne traduit son programme console sous chaque point exact de l'espace de l'autoréglage et garde une variante par DXIL distinct. Elle juge chaque variante bit à bit contre la capture, chronomètre les variantes justes contre la traduction capturée dans plusieurs processus, et retient la plus rapide si elle bat la base au-delà d'un seuil δ dans chacun. Elle écrit le gagnant dans le fichier que lit `LARP_PROGRAM_OPTIONS`. Elle prépare enfin une série A/B en jeu qui dit si le gain du rejeu se retrouve dans la partie.

**La règle.** Le gagnant n'est choisi que sur des temps mesurés sur la carte par le rejeu. Une taille de DXIL, un compte d'instructions ou une sortie de RGA peut figurer à côté ; aucun ne sert à choisir. `select.rs` ne lit que les verdicts du rejeu et les échantillons et compteurs des enregistrements `viper.run/1`. `dxil_bytes`, le seul compte statique que la chaîne écrit, est listé dans `variants.json` et rien ne le lit.

**La garde de `LARP_AMD_WIDEN=all`.** Cette valeur élargit chaque programme de calcul console wave64. Elle ne sert que hors ligne, sous RGA, jamais là où un pipeline est créé sur une carte : un shader élargi a fait planter le compilateur du pilote d'une RX 9070 XT ([13-flot-par-wave.md](../13-flot-par-wave.md)). Deux gardes la tiennent, toutes deux par `viper_capture::shader::widens_all`, qui rend vrai quand le réglage `LARP_AMD_WIDEN` des options, une fois lu, vaut `all` (écrit `all`, `on`, `1`, `true` ou `yes`). `autolab variants` laisse ces points de côté (section 2). `viper-probe replay` ne lance pas une variante dont les options élargissent tout programme : verdict `refused`, aucun pipeline créé, rien de chronométré, avec la raison « LARP_AMD_WIDEN=all widens every program: studied offline under RGA only, never made a pipeline of on a card (--allow-widen-all for a deliberate study) ». Cela vaut pour la base, quand les réglages capturés élargissent tout programme, et pour chaque variante `--translate` ou `--variants-file`. Un `--dxil` ne porte pas de réglages et n'est pas contrôlé. `--allow-widen-all`, d'`autolab variants`, d'`autolab run` ou de `viper-probe replay`, lève la garde, pour une étude délibérée seulement.

Un gain du rejeu reste une prédiction pour le jeu. Seul `autolab verify` le mesure en jeu.

**Le coût de l'exactitude.** Une correction qui rend la traduction plus exacte change la sortie par rapport à une capture faite avec l'ancienne traduction : le rejeu la juge `output-mismatch`. `autolab run --cost-of` la chronomètre quand même, à part, et ne la choisit jamais (section « Le coût de l'exactitude »).

## La chaîne pas à pas

### 1. La capture

C'est celle de [capture-niveau-a.md](capture-niveau-a.md) : un build `diagnostics`, `LARP_RECORD=<hash>:p`, un paquet `viper.dispatch/1` par programme. Le paquet porte le DXIL dispatché, le programme console (`translation.console`) et les réglages sous lesquels il a été traduit (`translation.settings`). Depuis `3284823`, ce sont les options propres du programme quand `LARP_PROGRAM_OPTIONS` le liste. La même partie, avec `LARP_CARD_TIMES=1`, donne le `cardtimes.json` de l'étalonnage.

La capture, `viper-probe`, `viper-lab` et le paquet release de la vérification viennent du même commit. Sinon la garde d'`autolab variants` refuse le paquet.

### 2. Les variantes : `viper-lab autolab variants`

```
viper-lab autolab variants <dossier du paquet> --out DIR [--allow-widen-all]
```

La commande lit le programme console du paquet, ses réglages capturés et son DXIL.

**La garde.** Les réglages capturés, traduits par ce build, doivent redonner le DXIL du paquet (même BLAKE3). Sinon la base ne serait pas ce que ce build fait tourner en jeu, et aucune comparaison avec elle ne prédirait rien. L'erreur dit « this build translates the captured settings into another DXIL than the package's: capture with this build, or build the lab at the capture's commit ». Un paquet sans programme console donne « the package holds no console program to translate ».

**L'espace.** C'est exactement celui de `tune` (`Space::new(false, amd)`), `amd` lu dans le réglage capturé `host.amd` : sur un hôte AMD, 6 commutateurs cherchés et 144 points, l'étude exacte d'[autotuning.md](autotuning.md). Les valeurs inexactes n'entrent jamais. Par défaut, les points dont les options élargissent tout programme (`LARP_AMD_WIDEN=all`) sont laissés de côté, puisque la règle interdit d'en créer un pipeline sur une carte (« La garde de `LARP_AMD_WIDEN=all` », plus haut) : sur un hôte AMD, 48 des 144 points. Les autres valeurs de `LARP_AMD_WIDEN` que l'espace permet, `default` et `off`, restent. `--allow-widen-all` garde ces 48 points, pour une étude délibérée seulement.

**Le texte d'un point.** Chaque point devient un texte de changements à partir des réglages capturés. Un levier à son défaut est retiré (`NOM=`), tout autre posé à sa valeur. Une paire n'est écrite que si le traducteur la lit autrement que la capture : `Options::changed` de cette paire seule doit rendre un `Options::changes_from(capturé)` non vide. Un texte vide s'écrit `as-captured`. Les trois réglages que le jeu garde pour tout le processus et refuse par programme (`host.view_heap_limit`, `host.view_title_limit`, `LARP_LOOP_REPORT`) ne sont jamais changés.

**Traduction et déduplication.** Les options d'un point sont `capturé.changed(texte)`. Elles sont traduites dans le processus par `tune::eval::translate` au niveau L0 ; un refus ou une panique est noté infaisable, avec sa raison. Une même empreinte d'options n'est traduite qu'une fois. Les points sont ensuite regroupés par empreinte de DXIL, le BLAKE3 que calcule le rejeu. Les points qui redonnent le DXIL de la base sont écartés. Chaque autre DXIL distinct garde un représentant : le point qui change le moins de commutateurs, le premier dans l'ordre de l'espace en cas d'égalité.

**Le nom du programme.** C'est `larp_shader::emit::program_hash` du conteneur console, 16 chiffres hexadécimaux : le hachage que `LARP_PROGRAM_OPTIONS` reconnaît en jeu. `autolab run` le note quand il diffère du `program.hash` du manifeste, et écrit celui du jeu.

La commande écrit `variants.txt` et `variants.json` (section « Formats »).

**Observé sur le Mac**, sur les programmes console synthétiques du laboratoire (`apps/viper-lab/src/tests.rs`). Ces comptes ne disent rien des vrais shaders. La table a été relevée avant la garde de `LARP_AMD_WIDEN=all`, ce que donne aujourd'hui `--allow-widen-all` : pour chaque programme, les 144 points ont été traduits, soit 144 options distinctes. Par défaut, 48 points sont laissés de côté et 96 traduits ; `words(8)`, `masked`, `uniform` et `lane_loop` gardent la même variante.

| Programme | Variantes | Détail |
|---|---|---|
| `words(8)` (`scale_8` d'[autotuning.md](autotuning.md)) | 1 : `LARP_LEGACY_MUL_FORM=or` | 48 points donnent la variante, 96 le DXIL de la base |
| `masked`, `uniform` | 1 : `LARP_JOIN_EDGES=0` | 72 points donnent la variante |
| `lane_loop` | 1 : `LARP_LOOP_EXIT=0` | |
| `first_lane` | aucune | |

Capturé avec `LARP_JOIN_EDGES=0`, `masked` donne la variante `LARP_JOIN_EDGES=` : le commutateur est retiré, donc ramené à son défaut.

### 3. Le rejeu : `viper-lab autolab run`

```
viper-lab autolab run <captures> --probe <viper-probe.exe> --out DIR
    [--card-times cardtimes.json] [--processes 2] [--seed 1] [--threshold-pct 2]
    [--adapter hardware] [--smoke] [--allow-widen-all] [--package C:\larp-dev]
    [--cost-of <CHANGEMENTS>]...
```

Une valeur écrite est le défaut. `--processes` vaut au moins 2 ; le processus k, compté à partir de 1, prend la graine `--seed + k − 1`. `--smoke` ne sert qu'à éprouver la plomberie, sur WARP : aucun temps n'y veut rien dire. `--allow-widen-all` passe à `autolab variants` et à chaque appel de la sonde (`viper-probe replay ... --allow-widen-all`), pour une étude délibérée seulement ; sans lui, la sonde ne reçoit jamais ce drapeau. `--package` est le paquet release que les commandes de vérification lancent.

**Les paquets.** Le dossier `<captures>` lui-même s'il contient `manifest.json`, sinon chaque dossier en dessous qui en contient un, récursivement, dans l'ordre des chemins.

**Pour chaque paquet**, dans `<out>\packages\<dossier du paquet>\` :

1. Les variantes, comme `autolab variants` : `variants.txt` et `variants.json`. Si elles échouent (garde, pas de programme console), `variants.txt` ne contient que la ligne `# no variants: <raison>` et le rapport le note. La base et son jumeau sont tout de même chronométrés : le plancher de bruit A/A est mesuré quand même.
2. La passe de verdicts, non chronométrée : `viper-probe replay <paquet> --adapter A --variants-file variants.txt --out verdicts.jsonl`, sa sortie dans `verdicts.log`. Chaque texte de `--cost-of` que `variants.txt` ne liste pas s'y ajoute en `--translate <texte>` ; sans variantes, aucun.
3. La porte de la base. Si `base` n'est pas `ok`, le paquet est « not judged » (« the capture is not faithful for this program ») et rien n'est chronométré. Une base `refused`, parce que les réglages capturés élargissent tout programme, donne à la place « the base is refused: <raison> ».
4. `timed.txt` : les textes de changements que la passe de verdicts a jugés `ok`, puis ceux de `--cost-of` jugés `output-mismatch` dont les mots différents ont été comptés.
5. Les processus chronométrés, l'un après l'autre : `viper-probe replay <paquet> --adapter A --variants-file timed.txt --out p<k>/verdicts.jsonl --aa --time --seed <s> --records p<k> [--smoke] [--card-times F]`. Sortie dans `p<k>.log`, enregistrements dans `p<k>/records.jsonl` et `p<k>/rounds.txt`. Chaque processus juge de nouveau ses variantes, puis chronomètre les `ok` avec la base, son jumeau `aa:base` et le noyau de référence, en manches mélangées par sa graine. Quand `timed.txt` porte une variante de `--cost-of` à la sortie différente, la commande prend aussi `--time-differing`.
6. Les enregistrements de chaque processus vont à la fin de `<out>\runs.jsonl`, un magasin `viper-record` sans doublon de `run_id`.

**L'étalonnage.** `--card-times` n'est transmis à la sonde que si le `cardtimes.json` nomme le programme (une clé de `all.programs` qui commence par son hachage) et si le paquet compte ses dispatches dans l'image (`capture.dispatches_in_frame`). Sinon le rapport porte une note « no calibration: ... » : la sonde s'arrête sur un étalonnage qu'elle ne peut pas faire.

**Les échecs.** Une sonde qui échoue rend le paquet « not judged », avec la raison. La commande passe au paquet suivant.

**La sonde.** `viper-probe` est appelé à travers le trait `Probe` (`apps/viper-lab/src/autolab/probe.rs`) : le vrai exécutable dans son propre processus, ou un substitut dans les tests.

La commande choisit ensuite les gagnants (section « La règle de sélection ») et écrit `program-options.txt`, `autolab.md`, `autolab.json` et `runs.jsonl`.

### 4. `program-options.txt`

C'est le fichier que lit `LARP_PROGRAM_OPTIONS`. Une ligne par programme gagnant : son hachage, le texte de changements de la variante, et en commentaire l'empreinte de ses options. Aucune ligne sans gagnant. Détail dans « Formats ».

### 5. La vérification en jeu

La dernière section d'`autolab.md` donne trois commandes PowerShell, à lancer depuis la racine du dépôt :

```powershell
$lab = ".\target\release\viper-lab.exe"
$options = "<out>\program-options.txt"
# Side B once, discarded: the listed programs translate again under their options
# and build their pipelines.
.\scripts\bench\Run-Bench.ps1 -Package "<pkg>" -EnvB @{ LARP_CARD_TIMES = 1; LARP_PROGRAM_OPTIONS = $options } -Sides B -Runs 1 -Label <label>-warmup -OutDir "<out>\verify\warmup"
# Eight rounds, A and B in an order drawn from the seed in each.
.\scripts\bench\Run-Bench.ps1 -Package "<pkg>" -EnvA @{ LARP_CARD_TIMES = 1 } -EnvB @{ LARP_CARD_TIMES = 1; LARP_PROGRAM_OPTIONS = $options } -Order random -Seed <seed> -Runs 8 -Label <label> -OutDir "<out>\verify\bench"
& $lab autolab verify "<out>\verify\bench\<label>" --program-options $options --out "<out>\verify"
```

`<out>` est le `--out` d'`autolab run` en chemin absolu, `<pkg>` son `--package`, `<seed>` son `--seed` modulo 2^31 − 1. `<label>` vaut `autolab-` suivi des 8 premiers chiffres hexadécimaux du BLAKE3 de `program-options.txt` : la série est nommée par les options qu'elle vérifie. La passe de chauffe retraduit les programmes listés sous leurs options et construit leurs pipelines. Elle est écrite hors du dossier de la série, si bien que `verify` ne la lit jamais.

### 6. Le verdict en jeu : `viper-lab autolab verify`

```
viper-lab autolab verify <série> --program-options FICHIER --out DIR
    [--threshold-pct 3] [--min-draws 2000] [--seed 1]
```

`<série>` est le `<OutDir>\<Label>` de `Run-Bench.ps1`, avec ses dossiers `A-<n>` et `B-<n>` (`run.json` et `play.log`). Chaque passe est lue par le même code que `viper-lab results import bench` : les temps de carte par programme (`game.card.program`, tirés des lignes `LARP_CARD_TIMES` par l'analyseur de `cardtimes`), les mesures du jeu comme `game.frame_ms`, et seulement les rapports d'au moins `--min-draws` draws par image.

**Passes refusées.**

- Des pipelines en cours de création pendant les rapports retenus (`(N being made)` > 0, soit `pipelines=backlog`), ou aucun rapport.
- Une passe B dont le `play.log` ne montre pas, pour chaque programme listé, la ligne que `larp-gpu` écrit une fois par programme listé : `LARP_PROGRAM_OPTIONS: this program is translated under options of its own`, avec les champs `program=<hash> changes=... digest=<Options::digest>` ([options.md](options.md), « Le journal »). La ligne doit porter le hachage et, quand le fichier donne `# digest`, un champ `digest=` égal. Un autre digest veut dire que les réglages du jeu ne sont pas ceux de la capture.
- Une passe A dont le journal montre cette ligne : `LARP_PROGRAM_OPTIONS` était posée du côté A.

**Appariement et verdict.** Les passes sont appariées par manche par `viper_record::compare` : l'identifiant de plan est le libellé de `Run-Bench.ps1`, la manche le numéro de la passe. B/A par log-rapports, intervalle de Student sous 10 paires, bootstrap à partir de 10, test de Wilcoxon signé enregistré. Le verdict vaut `improved`, `regressed`, `equivalent` ou `inconclusive` contre δ, 3 % par défaut, le δ du jeu au laboratoire. Moins de deux passes d'un côté donnent `inconclusive`. Une manche dont la passe partenaire a été refusée est laissée de côté.

**Ce qui est comparé.** Pour chaque programme listé, ses millisecondes de carte par image : les enregistrements `game.card.program` dont le programme est `<hash>.<étage>`. Puis le temps d'image, `game.frame_ms`. La commande écrit `verify.md` et `verify.json`.

Le contrôle du digest repose sur une propriété d'[options.md](options.md) : le digest que le jeu écrit égale celui du laboratoire tant que le texte ne retire pas un commutateur dont le défaut vient de l'hôte. Les textes d'autolab ne retirent que des leviers, dont les défauts dépendent au plus de Wine.

## La règle de sélection

`apps/viper-lab/src/autolab/select.rs`. La statistique ne lit ni taille de DXIL, ni compte d'instructions, ni sortie de RGA.

**Blocs appariés par manche.** Dans chaque processus chronométré, les échantillons de chaque enregistrement sont découpés en blocs de la taille qu'ont prise ses manches (le compteur `block`). Chaque bloc donne une médiane. Les n-ièmes blocs de deux enregistrements ont été chronométrés dans la même manche : chaque variante chronométrée entre à la première manche et prend un bloc par manche jusqu'à ce que sa règle d'arrêt l'arrête, et une manche que le noyau de référence écarte (plus de 10 % d'écart) est retirée de tous les enregistrements à la fois (`apps/viper-probe/src/replay/timed.rs` et `lab/analysis.rs`). Les paires sont les manches que deux enregistrements ont en commun.

**B/A.** Dans un processus, le rapport d'une variante B à la base A est l'exponentielle de la moyenne des ln(B_i / A_i) sur les manches appariées. Son intervalle à 95 % est celui de Student sous 10 paires. À partir de 10, c'est un bootstrap par percentiles de la moyenne des log-rapports, 10 000 tirages, avec la graine du processus. Sous 2 paires, il n'y a pas d'intervalle. Ce sont les fonctions de `viper-record` pour les manches appariées du jeu (`student_log_ratio`, `bootstrap_log_ratio`).

**Le jumeau A/A.** `aa:base` est mis face à la base par la même méthode. Le programme n'est jugé que si, dans chaque processus, le jumeau est équivalent à δ près : l'intervalle entier dans [1 − δ, 1 + δ], soit le verdict `equivalent` de `viper_record::ratio::verdict`. Sinon aucune variante du programme ne peut gagner (« the A/A twin is not equivalent within δ in every process »).

**Le gagnant.** Une variante gagne si et seulement si :

- son verdict dans la passe non chronométrée est `ok` ;
- l'A/A tient ;
- dans chaque processus, son enregistrement est `ok` ou `timeout` (la règle d'arrêt a atteint sa limite de temps, les échantillons sont gardés) et son intervalle de B/A est tout entier sous 1 − δ : borne haute < 1 − δ ;
- dans aucun processus son enregistrement n'est marqué `output=differs` ;
- `--cost-of` ne la nomme pas.

Chaque perdant reçoit sa raison : son verdict, pas d'enregistrement, « its output differs from the capture's », pas d'intervalle, ou « B/A x [l, h] does not lie below 1 - δ » dans le processus k. Une variante de `--cost-of` n'est jamais candidate : elle va au coût de l'exactitude (section suivante).

**Plusieurs gagnants.** Entre les gagnants d'un programme, et d'un paquet à l'autre d'un même programme, la chaîne garde celui dont la plus haute borne haute sur les processus est la plus basse : le gain le plus sûr.

**Le seuil δ = 2 %** (`--threshold-pct`). Ce choix tient à quatre raisons :

- la règle d'arrêt du rejeu (`stdrel` de NVBench) arrête une variante dès que son bruit relatif passe sous 0,5 % ; les manches dont le noyau de référence s'écarte de plus de 3 % sont signalées, de plus de 10 % écartées ;
- 2 % est déjà le seuil par défaut du laboratoire (`threshold_pct` de `viper.bench/1`, `tune --margin-pct 2`) ;
- c'est quatre fois la cible de bruit : un A/A sain devrait tomber bien à l'intérieur ;
- un gain de moins de 2 % sur un dispatch vaut peu, quand le jeu ne mesure pas les effets de moins de 3 à 5 % ([README.md](README.md), « Puissance statistique »).

Ce choix est une **hypothèse** tant que des rejeux A/A sur la carte n'ont pas donné le vrai plancher de bruit.

## Le coût de l'exactitude

Branche `viper/replay-cost`, sur `viper/night` à `ca53272b`. Commits : `081c6a19` (la condition `output` entre dans l'empreinte), `96117a57` (le rejeu compte les mots qui diffèrent), `235b40a2` (`viper-probe replay --time-differing`), `bc82fc85` (mise en forme du test WARP), `60713fae` (`autolab run --cost-of`).

**Le problème.** Les corrections du traducteur qui rendent la traduction plus exacte, `LARP_FMA_FORM=exact` et `LARP_LEGACY_FMA=fused` ([corrections-traducteur.md](../nuit/corrections-traducteur.md)), changent la sortie par rapport à une capture faite avec l'ancienne traduction, inexacte. Le rejeu les juge `output-mismatch` et, jusqu'ici, ne les chronométrait jamais : leur coût ne se mesurait pas. `LARP_FMA_FORM=exact` est un point de l'espace exact, donc `variants.txt` peut le lister, mais il y finit `output-mismatch` dès que l'arrondi unique change un bit ; `LARP_LEGACY_FMA=fused` n'est pas dans l'espace (rôle `Workaround`).

**Le rejeu : `viper-probe replay --time --time-differing`.** Le drapeau, qui demande `--time`, chronomètre aussi les variantes jugées `output-mismatch`, et elles seules : jamais `incompatible-binding`, `nondeterministic`, `failed` ou `refused`. Il faut encore que la base soit `ok`. Le rejeu garde alors ce que la base a écrit, qui est la sortie capturée à l'empreinte près, et compte pour chaque `output-mismatch` les mots de 32 bits qui en diffèrent, sortie par sortie (un mot présent d'un seul côté compte). Le compte va dans l'enregistrement `viper.replay/1` (`differing_dwords`), avec ou sans le drapeau. Sans base `ok`, il n'y a pas de compte et rien de différent n'est chronométré.

**Le marquage.** L'enregistrement `viper.run/1` d'une variante chronométrée ainsi porte deux conditions : `output` = `differs` et `differing_dwords` = le compte. Son statut reste `ok` ou `timeout`, ses échantillons sont ceux d'une variante ordinaire. `output` entre dans l'empreinte d'environnement de `viper-record` (`FINGERPRINTED`) : un tel enregistrement n'est jamais dans une série, un historique ou une comparaison de `viper-lab results` avec ceux d'une sortie exacte. Les enregistrements des variantes exactes ne portent pas `output`, leur empreinte est inchangée.

**Autolab : `autolab run --cost-of <CHANGEMENTS>`.** Le drapeau se répète, un texte de changements à chaque fois, lu comme `--translate` ; un nom qui n'est pas un réglage du traducteur est refusé avant tout rejeu. Pour chaque paquet dont les variantes ont été trouvées :

1. un texte que `variants.txt` ne liste pas passe à la passe de verdicts en `--translate` ;
2. jugé `ok`, ou `output-mismatch` avec son compte, il entre dans `timed.txt` ; les processus chronométrés reçoivent `--time-differing` quand l'un d'eux diffère ;
3. `select.rs` met chacun face à la base comme une variante ordinaire, par manches appariées, B/A et intervalle à 95 % dans chaque processus, mais à part (`Program::costs`) : il n'est jamais gagnant, quel que soit son verdict, et n'entre jamais dans `program-options.txt`. Sa raison : « its output differs from the capture's by N dwords: its cost, never a winner », « asked for its cost: never a winner » s'il est `ok`, ou son verdict s'il n'a pas été chronométré.

Un texte de `--cost-of` que `variants.txt` liste déjà quitte les candidats pour le coût de l'exactitude. Sans `--cost-of`, rien ne change : une variante `output-mismatch` est « verdict output-mismatch: never timed ».

**Le rapport.** `autolab.md` prend une section « The cost of exactness », avant les options de programme : par paquet et par texte, le verdict, les mots qui diffèrent, B/A [95 %] et nanosecondes par dispatch de chaque processus, l'état de l'A/A et la raison. `autolab.json` donne `cost_of` (les textes demandés) et, par paquet jugé, `replay.cost_of_exactness`, aux champs d'une variante (`differing_dwords` compris). Le B/A d'un coût est mesuré sur la carte comme celui d'un candidat ; son `estimated_gain_ms_per_frame`, négatif quand B/A dépasse 1, reste une estimation.

```powershell
& $lab autolab run $W\captures --probe $P --out $W\autolab --seed 7 `
    --cost-of LARP_FMA_FORM=exact --cost-of LARP_LEGACY_FMA=fused
```

**Tests**, sur le Mac :

- `viper-record` : `the_fingerprint_follows_host_toolchain_and_kept_conditions_only` vérifie aussi que `output=differs` change l'empreinte ;
- `viper-capture` : `differing_dwords` s'écrit et se relit, absent d'un enregistrement sans compte ;
- `viper-probe`, deux nouveaux : `a_mismatch_counts_the_dwords_it_differs_by_from_an_ok_base` (les octets d'une sortie donnent l'empreinte capturée, deux mots changés comptés 2, rien sans base `ok` ni pour un autre verdict) ; `a_differing_output_is_timed_when_asked_for_and_marked` (`--time-differing` demande `--time` ; une `output-mismatch` comptée passe la porte avec les deux conditions, pas sans le drapeau ni sans compte ; `incompatible-binding`, `nondeterministic`, `refused` et `failed` jamais) ;
- `viper-lab`, deux nouveaux : `the_cost_of_exactness_is_timed_apart_and_never_wins` (deux paquets et la sonde substituée : `--cost-of` validé, `--translate` seulement pour un texte que `variants.txt` ne liste pas, `--time-differing` aux seuls processus chronométrés, les deux corrections à la sortie différente chronométrées à 0,8 de la base, plus rapides que le gagnant à 0,9, et jamais gagnantes ; `program-options.txt`, `autolab.json`, la section de `autolab.md`, et `runs.jsonl` où seuls leurs enregistrements portent `output=differs`) ; `a_record_marked_differs_never_wins` (un gagnant dont l'enregistrement d'un processus est marqué perd au profit du suivant ; une variante `ok` nommée par `--cost-of` va aux coûts).

`cargo test -p viper-probe -p viper-lab -p viper-capture -p viper-record` : 103, 120 (et 4 ignorés), 16 et 53 réussis. Clippy ne signale rien hors de `larp-shader` ; le contrôle de types Windows (`cargo check -p viper-probe -p viper-lab --tests --target x86_64-pc-windows-msvc`, compilateurs factices) passe sans avertissement.

**WARP.** Le test du rejeu chronométré (`replay::d3d12::tests`, Windows) refait une passe `--time --smoke --time-differing` avec la variante HLSL qui écrit autrement : chronométrée, marquée `output=differs`, un compte positif, une autre empreinte que la base. Pas encore lancé : rien n'a été poussé.

## Mesuré et estimé

| Grandeur | Statut | Où |
|---|---|---|
| Verdicts du rejeu | **mesuré** sur la carte, par le rejeu | `verdicts.jsonl`, `p<k>/verdicts.jsonl` |
| Nanosecondes par dispatch | **mesuré** sur la carte : médiane de l'enregistrement de chaque processus | `ns_per_dispatch`, `base_ns_per_dispatch` |
| B/A et son intervalle, par processus | **mesuré** sur la carte | `ratio` de chaque variante |
| A/A, par processus | **mesuré** sur la carte | `aa`, `aa_equivalent` |
| Gain en jeu, en millisecondes de carte par image | **estimé** | `estimated_gain_ms_per_frame` |
| Temps de carte du programme et temps d'image, A contre B | **mesuré** en jeu, par `autolab verify` | `verify.json` |
| B/A d'une variante de `--cost-of`, par processus | **mesuré** sur la carte, jamais pour choisir | `cost_of_exactness` |
| Mots qui diffèrent de la capture | **mesuré** par le rejeu, contre la sortie de la base | `differing_dwords` |
| `dxil_bytes` | compte statique, listé, jamais utilisé pour choisir | `variants.json` |

**L'estimation.** Gain = `calibration.card_ms_per_frame` × (1 − la plus haute estimation de B/A sur les processus). `calibration.card_ms_per_frame` est le temps du programme en jeu, tiré de `LARP_CARD_TIMES` : il entre dans les compteurs de l'enregistrement `base` quand `--card-times` a été donné. `autolab.md` marque ce gain **Estimated** ; `autolab.json` le nomme `estimated_gain_ms_per_frame` et le décrit dans sa phrase `estimates`. Il reste une estimation tant qu'`autolab verify` ne l'a pas mesuré. Les compteurs d'étalonnage (`calibration.card_ms_per_frame`, `calibration.dispatches_in_frame`, `calibration.game_ns_per_dispatch`, `calibration.ratio`) sont montrés à côté. Le temps en jeu est une moyenne par dispatch qui inclut le recouvrement avec le reste de l'image ([capture-niveau-a.md](capture-niveau-a.md), « Étalonnage ») : rien ne garantit qu'un rapport mesuré sur un dispatch isolé s'y applique tel quel.

Aujourd'hui aucune de ces grandeurs n'a été mesurée : la chaîne n'a tourné que sur le Mac, avec un substitut de la sonde.

## Ce que Codex lance sur le PC du propriétaire

Dans PowerShell, depuis la racine du dépôt. `$W` est un dossier de campagne hors du dépôt ; `D:\viper-captures` est un exemple.

1. Construire le build de diagnostic, `viper-probe` et `viper-lab`, au même commit que le paquet release de la vérification :
   ```powershell
   cargo build --profile diag -p larp --features diagnostics
   cargo build --release -p viper-probe -p viper-lab
   $P = ".\target\release\viper-probe.exe"
   $lab = ".\target\release\viper-lab.exe"
   $W = "D:\viper-captures"
   ```
2. Choisir les programmes de calcul chauds dans le `play.log` d'une partie à cache chaud faite avec `LARP_CARD_TIMES=1` :
   ```powershell
   & $lab cardtimes <play.log> --out $W\cardtimes
   ```
   Retenir les hachages des programmes de calcul en tête.
3. Capturer avec le build de diagnostic, en jouant jusqu'à la scène voulue. La même partie, avec `LARP_CARD_TIMES=1`, donne le `cardtimes.json` de la capture, qui remplace celui de l'étape 2 :
   ```powershell
   $env:LARP_RECORD = "<hash1>:p,<hash2>:p"
   $env:LARP_RECORD_PACKAGES_DIR = "$W\captures"
   $env:LARP_CARD_TIMES = "1"
   # jouer jusqu'à la scène ; le journal dit « dispatch package: written » ou « not written, <raison> »
   & $lab cardtimes <play.log de cette partie> --out $W\cardtimes
   Remove-Item Env:LARP_RECORD, Env:LARP_RECORD_PACKAGES_DIR, Env:LARP_CARD_TIMES
   ```
   Le retrait des variables évite que les passes suivantes en héritent.
4. Lancer la chaîne. La première ligne est facultative : elle montre les variantes d'un seul paquet.
   ```powershell
   & $lab autolab variants $W\captures\<hash>-<n> --out $W\variants\<hash>-<n>
   & $lab autolab run $W\captures --probe $P --out $W\autolab --card-times $W\cardtimes\cardtimes.json --seed 7
   ```
   Le paquet release est pris à `C:\larp-dev` ; s'il est ailleurs, ajouter `--package <dossier>`.
5. Lire `$W\autolab\autolab.md`. Si `program-options.txt` liste des programmes, lancer les trois commandes de sa dernière section, copiées telles quelles : le libellé dépend du contenu du fichier. Le propriétaire joue pendant les passes. Avec les valeurs ci-dessus, elles ont cette forme :
   ```powershell
   $lab = ".\target\release\viper-lab.exe"
   $options = "D:\viper-captures\autolab\program-options.txt"
   .\scripts\bench\Run-Bench.ps1 -Package "C:\larp-dev" -EnvB @{ LARP_CARD_TIMES = 1; LARP_PROGRAM_OPTIONS = $options } -Sides B -Runs 1 -Label autolab-<8 chiffres>-warmup -OutDir "D:\viper-captures\autolab\verify\warmup"
   .\scripts\bench\Run-Bench.ps1 -Package "C:\larp-dev" -EnvA @{ LARP_CARD_TIMES = 1 } -EnvB @{ LARP_CARD_TIMES = 1; LARP_PROGRAM_OPTIONS = $options } -Order random -Seed 7 -Runs 8 -Label autolab-<8 chiffres> -OutDir "D:\viper-captures\autolab\verify\bench"
   & $lab autolab verify "D:\viper-captures\autolab\verify\bench\autolab-<8 chiffres>" --program-options $options --out "D:\viper-captures\autolab\verify"
   ```
   Si `program-options.txt` ne liste aucun programme, il n'y a rien à vérifier en jeu : `autolab.md` dit pourquoi pour chaque variante.
6. Rapporter `autolab.md`, `autolab.json`, `program-options.txt`, `runs.jsonl`, `verify.md` et `verify.json`. Jamais un paquet, un blob ou un DXIL. Un paquet « not judged » parce que sa base n'est pas `ok`, ou un A/A qui n'est pas équivalent, est à rapporter d'abord.

## Formats

### Les dossiers de sortie

```
<out>\
  program-options.txt
  autolab.md, autolab.json
  runs.jsonl                                 viper.run/1 de tous les processus
  packages\<dossier du paquet>\
    variants.txt, variants.json
    verdicts.jsonl, verdicts.log             passe de verdicts, non chronométrée
    timed.txt                                les textes jugés ok
    p1.log, p1\verdicts.jsonl, p1\records.jsonl, p1\rounds.txt
    p2.log, p2\...
  verify\                                    après la vérification en jeu
    warmup\<label>-warmup\B-1\
    bench\<label>\A-<n>\, B-<n>\
    verify.md, verify.json
```

### `variants.txt`

Des lignes de commentaire (`#`) : le programme, le paquet, les sources du traducteur, le nombre de points, de traductions et de DXIL autres que celui de la base, le nombre de points laissés de côté pour `LARP_AMD_WIDEN=all` (0 avec `--allow-widen-all`). Puis un texte de changements par ligne, celui que lit `viper-probe replay --variants-file`. Pour `masked` des tests, par défaut :

```text
# viper-lab autolab variants of program <hash> (<dossier du paquet>)
# translator <SOURCES>; 144 points of the exact space, 96 translations, 1 DXIL besides the base's
# 48 points left out: LARP_AMD_WIDEN=all is never made a pipeline of on a card
# each line: the smallest change from the captured settings that gives one DXIL
LARP_JOIN_EDGES=0
```

### `variants.json`

| Champ | Contenu |
|---|---|
| `kind` | `autolab.variants` |
| `package` | le dossier du paquet |
| `program` | `program_hash` du conteneur console, 16 chiffres hexadécimaux |
| `package_program` | le `program.hash` du manifeste |
| `translator`, `captured_translator` | `larp_shader::SOURCES` de ce build, et celui de la capture |
| `base` | `dxil` (BLAKE3 du DXIL du paquet), `settings_digest` (celle du manifeste) |
| `points` | points de l'espace |
| `translations` | options distinctes traduites |
| `same_as_base` | points qui redonnent le DXIL de la base |
| `withheld_widen_all` | points laissés de côté parce que leurs options élargissent tout programme (`LARP_AMD_WIDEN=all`) ; 0 avec `--allow-widen-all` |
| `variants` | un par DXIL distinct : `settings` (le texte), `changed` (commutateurs changés), `dxil`, `dxil_bytes`, `settings_digest` (`Options::digest`), `points` (points qui le donnent) |
| `infeasible` | un par point infaisable : `settings`, `reason` |

`dxil_bytes` est un compte statique : listé, jamais utilisé pour choisir.

### `program-options.txt`

Des lignes d'en-tête en commentaire disent d'où vient le fichier : le dossier des captures, le nombre de processus et leurs graines, δ, l'adaptateur, et que le gain est celui d'un rejeu, à vérifier en jeu. Puis une ligne par programme gagnant :

```text
<hachage de 16 chiffres hexadécimaux> <CHANGEMENTS>  # digest <Options::digest des options de la variante>
```

Le jeu ignore tout ce qui suit `#` ([options.md](options.md), « Le fichier ») ; `autolab verify` lit le digest dans ce commentaire. Sans gagnant, aucune ligne. Un programme qui n'est pas nommé par 16 chiffres hexadécimaux n'est jamais écrit.

### `autolab.json`

| Champ | Contenu |
|---|---|
| `kind` | `autolab` |
| `captures`, `adapter`, `smoke`, `processes`, `seeds`, `threshold_pct`, `cost_of` | les arguments du lancement, les graines de chaque processus |
| `rule` | la règle de sélection en une phrase |
| `estimates` | comment le gain en jeu est estimé, et qu'il reste une estimation jusqu'à `autolab verify` |
| `packages` | par paquet : `package`, `program`, `variants` (leur nombre), `status` (`judged` ou `not judged`), `notes`, `replay` |
| `replay` d'un paquet jugé | `base_ns_per_dispatch` (par processus), `aa`, `aa_equivalent`, `delta`, `calibration`, `variants`, `cost_of_exactness` (les variantes de `--cost-of`, aux mêmes champs, jamais gagnantes) |
| `replay` d'un paquet non jugé | `reason` |
| `aa`, et `processes` d'une variante | par processus : `seed`, `status`, `ns_per_dispatch`, `ratio` (`estimate`, `low`, `high`, `method`), `rounds_paired` ; `null` pour une variante sans enregistrement |
| `replay.variants` | `name`, `settings`, `settings_digest`, `dxil`, `verdict`, `differing_dwords`, `processes`, `winner`, `why`, `estimated_gain_ms_per_frame` |
| `winners` | `program`, `settings`, `settings_digest`, `worst_high` (la plus haute borne haute de B/A sur les processus), `estimated_gain_ms_per_frame`, `package` |
| `verification` | les commandes de vérification |

### `autolab.md`

La règle et la nature de chaque nombre (mesuré, **Estimated**), puis par paquet : ses notes, les compteurs d'étalonnage, une table de l'A/A par processus (graine, nanosecondes de la base par dispatch, B/A [95 %], manches appariées) et une table des variantes (B/A [95 %] et nanosecondes par processus, gain estimé, gagnant, raison). Avec `--cost-of`, la section « The cost of exactness » suit les paquets. Viennent ensuite les gagnants et les commandes de vérification. En mode `--smoke`, l'en-tête dit qu'aucun temps ne veut rien dire.

### `verify.json` et `verify.md`

| Champ | Contenu |
|---|---|
| `kind` | `autolab.verify` |
| `bench`, `program_options`, `threshold_pct` | les arguments |
| `runs` | chaque passe : `folder`, `side`, `round`, `counted`, `refused` (la raison) |
| `frame_ms` | la comparaison du temps d'image : `verdict`, `ratio`, `design`, `runs_a_side`, `a_median`, `b_median`, `reason` ; sans comparaison possible, `verdict` `inconclusive` et `reason` |
| `programs` | par programme listé : `program`, `settings`, `settings_digest`, `card_ms_per_frame` (même forme que `frame_ms`) |

`verify.md` donne une table, le temps d'image puis chaque programme (verdict, B/A [95 %], médianes A et B, plan d'appariement, raison), puis les passes refusées et leurs raisons.

### Les nouveaux champs du rejeu

| Format | Champ | Contenu |
|---|---|---|
| `viper.replay/1` | `settings`, facultatif | le texte de changements de la variante : `as-captured` pour `base` et `aa:base`, absent pour un `--dxil`. Un enregistrement plus ancien, sans ce champ, se lit toujours |
| `viper.run/1` | `variant.settings` | `dxil` (empreinte), `settings_digest`, et maintenant `settings`, le même texte |
| `viper.replay/1` | `verdict` | une nouvelle valeur, `refused`, après `ok`, `output-mismatch`, `incompatible-binding`, `nondeterministic` et `failed` : une règle interdit de créer son pipeline sur une carte (`LARP_AMD_WIDEN=all`), la variante n'est pas lancée. Son enregistrement `viper.run/1` a le statut `refused` et la raison « refused: ... » |

| `viper.replay/1` | `differing_dwords`, facultatif | pour une `output-mismatch` rejouée à côté d'une base `ok` : les mots de 32 bits qui diffèrent de la sortie de la base, donc de la capture. Absent sinon |
| `viper.run/1` | `conditions.output`, `conditions.differing_dwords` | `differs` et le compte, pour une variante chronométrée par `--time-differing`. `output` entre dans l'empreinte |

Les variantes du rejeu se nomment `base`, `aa:base`, `dxil:<fichier>` et `translate:<texte>`. Les lignes de `--variants-file` sont des variantes `translate:`.

## Tests

`cargo test -p viper-lab -p viper-probe -p viper-capture`, sur le Mac : `viper-capture` 16 réussis, `viper-probe` 101 réussis, `viper-lab` 100 réussis et 2 ignorés (tous deux antérieurs à cette branche).

- `viper-capture`, deux nouveaux : un paquet synthétique qui porte un programme console et ses réglages ; un enregistrement de rejeu garde ses réglages, et un enregistrement sans eux se lit toujours. Étendu : le verdict `refused` s'écrit et se relit.
- `viper-probe`, deux nouveaux : un fichier de variantes donne un changement par ligne ; `a_translation_that_widens_every_program_is_refused_unless_asked_for` : `LARP_AMD_WIDEN=all` et `LARP_AMD_WIDEN=1` refusés, `LARP_AMD_WIDEN=off`, `LARP_AMD_WIDEN=` et `as-captured` non ; permis avec le drapeau ; une base dont les réglages disent `all` refusée, son enregistrement et son issue chronométrée `refused`. Étendus : la ligne de commande (`--aa`, `--variants-file`), les variantes avec le jumeau et depuis un fichier, le texte des réglages dans les enregistrements et les issues, les changements lus par `Options::changed`, un nom inconnu refusé.
- `viper-lab`, treize nouveaux dans `autolab/tests.rs` :
  - `a_winner_beats_the_base_in_every_process_beyond_delta` : enregistrements fabriqués, deux processus ; un gagnant net à 0,90, une variante bruitée autour de 0,95, une variante améliorée dans le processus 1 seulement, une variante qui n'est pas `ok` et n'est jamais chronométrée ;
  - `an_aa_twin_outside_delta_judges_nothing` : le jumeau à 1,08 dans le processus 2 ;
  - `blocks_pair_by_round` ;
  - `a_variant_is_the_smallest_change_for_each_distinct_dxil` : 48 points laissés de côté, aucun texte de variante avec `LARP_AMD_WIDEN=all`, les 144 comptés avec le drapeau ;
  - `widening_every_program_is_asked_for_by_name_alone` : `--allow-widen-all` n'arrive dans les arguments de la sonde que s'il est demandé ; les lignes de commande ;
  - `changes_are_written_from_the_captured_settings` ;
  - `a_package_the_lab_cannot_translate_alike_gives_no_variants` ;
  - `a_run_times_the_ok_variants_in_two_processes_and_writes_the_winners` : quatre paquets synthétiques (une variante gagnante, une variante à la sortie fausse, une base infidèle, une variante aussi rapide que la base) et une sonde substituée ; il vérifie les arguments de la sonde, dont aucun ne porte `--allow-widen-all`, `timed.txt`, `program-options.txt`, `autolab.json`, `autolab.md`, `runs.jsonl` et le gain estimé, 2 ms × (1 − 0,9) ;
  - `program_options_are_read_back_as_they_are_written` ;
  - `a_verification_pairs_rounds_and_refuses_what_it_cannot_trust` : 16 dossiers de passes fabriqués ; A-5 avec des pipelines en cours de création, B-3 sans la ligne du programme, B-7 avec un autre digest, tous trois refusés ; le programme `improved`, sur 5 paires ;
  - `a_program_options_line_is_found_by_its_hash_and_digest` ;
  - `a_console_package_binds_as_the_layer_does_under_each_variant` : le paquet du test WARP s'ouvre, le DXIL de la base et la retraduction de chaque variante passent le contrôle des liaisons contre sa signature racine et gardent l'interface hôte capturée ;
  - `a_run_on_warp_with_the_real_probe` : sauté sur le Mac (`VIPER_PROBE` non posée).

Les enregistrements et les dossiers de passes fabriqués ne sont pas des mesures.

Clippy ne signale rien dans les trois crates ; ses avertissements restants sont dans `larp-shader`, que cette branche ne touche pas. Le contrôle de types Windows (`cargo check -p viper-lab -p viper-probe -p viper-capture --tests --target x86_64-pc-windows-msvc`, avec les compilateurs factices) passe sans avertissement.

**CI.** Une nouvelle étape « Autolab on WARP » du job `windows` construit `viper-probe` (debug) et lance `a_run_on_warp_with_the_real_probe` avec `VIPER_PROBE` posée : `autolab run` avec le vrai `viper-probe`, sur WARP en mode `--smoke`, en deux processus de graines 7 et 8. Depuis `0042c7c`, l'étape est inchangée mais le test passe par le chemin des variantes.

Son paquet porte un programme console, `two_levers()` (`apps/viper-lab/src/autolab/tests.rs`) : les programmes synthétiques `masked` puis `lane_loop` du laboratoire en un seul, le scalaire du premier gardé dans s23 et ajouté au résultat du second. `autolab variants` en tire trois DXIL distincts en plus de celui de la base : `LARP_JOIN_EDGES=0`, `LARP_LOOP_EXIT=0` et les deux ensemble (observé sur le Mac).

Le paquet est lié comme la couche lie un programme traduit (`root_signature_for` de `larp_shader::emit::host` ; les `buffer_tests` de `larp-shader` font tourner ainsi des programmes console traduits sur WARP) : les données utilisateur en constantes racine (registre 0, `USER_DATA_SPACE`), toutes nulles (la liste de la table à l'octet 0 de `t252`, donc son descripteur est la vue de l'emplacement 0 du tas ; le premier groupe 0) ; les vues racine (`t252`, `t253` dans `ROOT_CBV_SPACE`) sur un tampon de zéros ; la sortie, une vue brute de 64 mots à chacun des seize emplacements du tas ; les drapeaux de signature racine `ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT | CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED`.

Sa sortie attendue est ce que la traduction de base écrit sur WARP, apprise par un premier rejeu du même paquet qui attend la sortie intacte : aucun interprète console n'existe hors des tests de `larp-shader`. Le paquet est donc fidèle à sa propre traduction par construction. Le test suit les variantes à travers la vraie sonde ; il ne vérifie pas la justesse du traducteur.

Le test vérifie que chaque variante de `variants.txt` reçoit un verdict (la base, puis un enregistrement `translate:` par variante) ; que la base est `ok` ; qu'au moins une variante est `ok`, puisque ce sont des changements exacts ; que, dans les deux processus, les enregistrements sont `base`, `aa:base`, chaque variante `ok` puis `reference`, scellés, `ok` ou `timeout` avec des échantillons, celui de chaque variante avec son texte de réglages, l'empreinte de son DXIL et celle de ses réglages ; que `runs.jsonl` les contient tous ; qu'`autolab.json` juge le paquet avec un verdict et une raison par variante ; qu'`autolab.md` a la section du paquet ; que `program-options.txt` se relit (un gagnant ou aucun : les temps de WARP ne veulent rien dire). Puis `autolab verify` accepte huit manches de dossiers de passes A/B fabriqués pour le programme de `program-options.txt` (sans gagnant, pour la première variante avec son digest) : aucune passe refusée, le programme fabriqué `improved`. Il ne lit jamais un temps.

Le test WARP existant du rejeu chronométré passe maintenant `--aa` et vérifie que le jumeau est chronométré et porte le même DXIL et le même texte de réglages. Aucun des deux tests WARP n'a encore tourné : rien de cette passe n'a été poussé.

## Ce qui n'est pas vérifié

- Rien de ceci n'a tourné sous Windows, sur WARP ni sur la RX 6700 XT. Les deux tests WARP n'ont pas encore tourné en CI.
- Aucun vrai paquet n'est passé par la chaîne. Le test de bout en bout de la CI fait maintenant passer un paquet à programme console, ses variantes et leur retraduction par la vraie sonde, mais il n'a pas encore tourné. Son paquet attend la sortie de sa propre base, faute d'interprète console : il vérifie la chaîne, pas le traducteur. Le test de `autolab run` sur le Mac emploie un substitut.
- L'appariement des blocs par manche repose sur la façon dont `timed.rs` construit ses manches : un bloc par manche dès la première, des manches écartées pour tous les enregistrements à la fois. Un changement de ce côté le casserait sans bruit.
- δ = 2 % est une hypothèse tant que des rejeux A/A sur la carte n'ont pas montré le plancher de bruit. Que le gain du rejeu se retrouve en jeu est une hypothèse, celle que teste `autolab verify`.
- Le contrôle du digest suppose que les options du jeu égalent les réglages capturés changés par le texte ([options.md](options.md)). Un défaut qui dépend de l'hôte, retiré par un texte, les ferait différer ; autolab n'en retire jamais.
- La ligne du journal est cherchée comme du texte. Un journal écrit avec des codes de couleur cacherait le champ `digest=` ; `play.log` est supposé en texte brut.
- La capture écrit dans le paquet les options propres du programme quand il est listé (`3284823`). `verify` suppose que le côté A tourne sans `LARP_PROGRAM_OPTIONS`.
- Les mots qui diffèrent sont comptés contre la sortie de la base, égale à la capture par son empreinte BLAKE3 seulement. Ils sont comptés par mots de 32 bits des octets relus : une texture à texels de 16 bits compte deux texels par mot. Le compte dit combien de mots changent, pas de combien.
- Le B/A d'une correction mesure un dispatch isolé sur des entrées capturées sous l'ancienne traduction. Une sortie qui diffère peut changer le travail des dispatches suivants en jeu ; le rejeu ne le voit pas.

## Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | En attente de validation sur la RX 6700 XT |
|---|---|---|---|---|---|
| `viper-probe replay --aa`, `--variants-file`, texte des réglages dans les enregistrements | oui | oui (tests portables) | oui | test WARP du rejeu chronométré étendu à `--aa`, pas encore lancé | oui : un rejeu avec jumeau sur la carte |
| `autolab variants` | oui | oui (programmes console synthétiques) | oui | dans les tests de `viper-lab` des jobs `portable` et `windows`, pas encore lancés | oui : les paquets du propriétaire |
| `autolab run` (orchestration, trait `Probe`) | oui | oui, avec une sonde substituée | oui | étape « Autolab on WARP » : un programme console à trois variantes par la vraie sonde, pas encore lancée | oui : une première chaîne sur des paquets réels |
| Garde de `LARP_AMD_WIDEN=all` (`autolab variants`, `autolab run`, `viper-probe replay`, verdict `refused`) | oui | oui (tests portables) | oui | pas encore lancée | oui : aucun rejeu ne doit créer ce pipeline |
| Règle de sélection (`select.rs`) | oui | oui (enregistrements fabriqués) | oui | pas encore lancée | oui : le premier A/A réel |
| `program-options.txt` écrit pour `LARP_PROGRAM_OPTIONS` | oui | oui | oui | pas encore lancé | oui : une partie qui le lit |
| `autolab verify` | oui | oui (dossiers de passes fabriqués) | oui | pas encore lancé | oui : une série `Run-Bench.ps1` |
| `viper-probe replay --time-differing`, `differing_dwords`, `output=differs` dans l'empreinte | oui | oui (tests portables) | oui | test WARP du rejeu chronométré étendu, pas encore lancé | oui : le coût de `fma-exact` sur la carte |
| `autolab run --cost-of`, section « The cost of exactness » | oui | oui, avec une sonde substituée | oui | pas encore lancé | oui : `--cost-of LARP_FMA_FORM=exact` sur les paquets du propriétaire |
