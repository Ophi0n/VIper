# 14. Les attentes de la carte et la soumission anticipée

Second front de VIper : le temps que la carte passe à attendre le CPU, la file de copie et la file graphique. Ce document dit ce que chaque catégorie « between lists » mesure dans le code, ce qui a été porté de la PR larp-amd 832, l'outil d'attribution ajouté, puis une architecture de soumission anticipée en étapes mesurables et réversibles, dont **rien n'est implémenté** (14.6).

**Rien de ce qui est décrit ici n'a été exécuté.** Le travail a été fait sans Windows, sans carte et sans titre : `larp-gpu` est seulement vérifié par le compilateur (cible `x86_64-pc-windows-msvc`) et par la CI Windows sans carte, `viper-lab` est testé sur des lignes synthétiques écrites d'après les chaînes de format. Aucun gain n'est annoncé. Branche `viper/gpu-waits`, intégrée dans `dev` en `fae0f6b` ; le tas alimenté en mémoire de carte y est devenu opt-in ensuite (`1f079d6`, 14.4). Les `fichier:ligne` sont dans `crates/larp-gpu/src/`, à la pointe de `viper/gpu-waits` ; ils bougent, les noms de fonctions restent la référence stable. Les commandes de mesure sont dans [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md).

## 14.1 Les faits mesurés, et ce qu'ils ne sont pas

Mesuré sur la carte du propriétaire (RX 6700 XT 12 Go, Ryzen 5 5600G, profil Series S, 1080p, FSR Équilibré, plafond 60, build `bd18db8`, `LARP_CARD_TIMES=1`), médianes de 46 rapports (`viper/results/2026-12-09-rx6700xt`, `results/05-card-times.md`) :

| | ms par image |
|---|---:|
| image (`ms/frame`) | 45,55 |
| travail de la file graphique | 31,03 |
| `between lists` | 15,53 |
| dont `a submission not yet sent` | 9,02 |
| dont `a submission sent and not begun` | 4,98 |
| dont `…, behind a wait for the copy queue` | 4,39 |
| dont `…, no wait put on the queue` | 0,58 |
| dont `lists of one submission` | 1,45 |
| `a list the queue had and not begun, after layer: uploads into texture objects` (autre découpe des mêmes 4,98 + 1,45) | 2,92 |
| `the lists' read-backs of their timestamps` (dans les parties ci-dessus) | 0,41 |
| `ms preparing` | 4,80 |

Trois réserves, à garder à côté de chaque chiffre :

1. **Pas une référence.** 26 000 à 36 000 pipelines étaient en compilation sur trois workers pendant la mesure, sur un processeur à 6 cœurs. Le côté CPU était donc ralenti, et `a submission not yet sent` grossi d'autant.
2. **Le build mesuré n'a pas le signal anticipé de la fence de copie.** `8565e48` n'est pas un ancêtre de `bd18db8` (`git merge-base --is-ancestor 8565e48 bd18db8` répond non). Les 4,39 ms sont donc ceux d'avant ce changement, et d'avant le tas alimenté en mémoire de carte.
3. **`travail + between lists = image` est une identité, pas une preuve.** Les deux se mesurent sur l'horloge de la file : la somme des listes et des trous entre elles est le temps écoulé (ici 31,03 + 15,53 = 46,56 pour 45,55, l'écart venant de médianes prises séparément). Que la carte soit inactive un tiers de l'image ne dit pas que retirer cette inactivité raccourcit l'image : cela dépend de ce que le fil d'images du titre attend. C'est ce que la mesure suivante doit dire (14.3). Une première lecture de ces chiffres (« la carte attend un tiers de l'image ») allait plus loin que l'identité ; elle est consignée comme sur-interprétation dans [09-journal-des-pistes.md](09-journal-des-pistes.md), 9.5.

Mesuré par d'autres : PR larp-amd 832 sur RX 6700 XT, « attente de la file de copie » réduite des deux tiers et « preparing » d'un quart, FPS inchangés là où la carte limitait ; le fork `missionaryj/lisan-al-gaib` (« `lisan` » ci-dessous, commit `89c49bb91`), mesuré par son auteur sur RX 7700 XT, scène dense d'environ 8 000 draws : attente de la file de copie de 4,8 à 1,9 ms par image, FPS +0,3 à +1,4, plus aucune copie du tas alimenté sur la file de copie.

## 14.2 Ce que mesure chaque catégorie

### Comment le temps est découpé

Une liste hôte prend un horodatage de la carte à son début et à sa fermeture (`cardzones.rs:262`, `313`). À l'atterrissage, chaque liste donne un intervalle `[début, fin]` avec la façon dont elle a été envoyée (`Span`, `cardzones.rs:707` ; `landed_on`, `624`). `between` (`cardzones.rs:777`) trie les intervalles d'une file et, pour chaque trou entre la fin la plus avancée (`reach`) et le début de la liste suivante, le range ainsi (`786-804`) :

- même numéro de soumission que la liste précédente : `lists of one submission` ;
- sinon, avec `cut` = l'horloge de la file lue **sur le thread qui envoie, juste avant l'appel d'envoi** (`Sending::now`, `cardzones.rs:484`, appelé par `sending`, `503`, depuis `send_lists` et `send_groups`, `host.rs:9123-9176`), bornée au trou : `[reach, cut]` va à `a submission not yet sent`, `[cut, début]` à `a submission sent and not begun`, rangé par les attentes posées sur la file avant la soumission (`behind`, `cardzones.rs:453` ; les bits sont pris par le premier envoi qui suit, `489`) ;
- `a list the queue had and not begun, after X` est une **autre découpe** des mêmes temps (`inside` et `sent`), par le dernier genre de travail avant le trou (`805-810`) ; elle ne s'ajoute pas ;
- les relectures d'horodatages sont une estimation (une fermeture sur 8 mesurée, `cardzones.rs:350`), contenue dans les parties ci-dessus.

Les listes propres de la couche envoyées en avance ont leur propre envoi, daté à leur fermeture (`layer_close`, `cardzones.rs:420-436`). La file de copie ne prend aucun horodatage (`cardzones.rs:45-55`) : ce qu'elle coûte n'apparaît que comme attente de la file graphique.

### `a submission not yet sent` (9,02 ms)

Ce que c'est : la file graphique a fini tout ce qu'elle avait, et l'appel `ExecuteCommandLists` hôte de la soumission suivante n'a pas encore été fait. Deux familles de causes, que la ligne « the title's frame by the millisecond after its present » sépare.

**La cadence du titre.** Le titre enregistre ses listes puis les soumet ; tant qu'il n'a pas appelé `ExecuteCommandLists` (`queue.rs:685`), la carte n'a rien de cette image. L'histogramme (`framewaits.rs:96`, compté à chaque draw, `list.rs:2332`, et à chaque `ExecuteCommandLists`, `framewaits.rs:130`) dit à quelle milliseconde après le présent arrivent les draws et les soumissions. Un début d'image sans soumission pendant que les draws s'enregistrent est du temps que la couche ne peut rendre qu'en traduisant plus vite (étape 4) ; elle ne peut pas soumettre à la place du titre.

**Ce que la couche ajoute entre l'appel du titre et l'appel hôte.** Tout ce qui suit est compté comme « not yet sent », parce que l'horloge n'est lue qu'à l'envoi des listes :

- l'attente du verrou de soumission (`host.rs:9621`), qui sérialise tous les threads qui soumettent ;
- la préparation sous ce verrou, de `started` à `prepared` (`host.rs:9710-9995`) : `run_deferred` de chaque liste (`9841`, rafraîchissements, remplissages, copies depuis la mémoire du titre), préludes, copies retour, instantanés, envois de textures, `small_and_heap_send` (`9964`), `sparse::send` (`9983`), `card_before` (`9985`). C'est « ms preparing » (`SUBMISSION_US[0]`, `host.rs:10066`) : 4,80 ms par image, borne haute de ce que cette cause peut peser ;
- les attentes de vols à l'intérieur de la préparation (`relay_wait`, `host.rs:5941`) : mémoire du titre lue sous des écritures de shaders en vol (`WHY_READ`), mémoire changée (`WHY_STALE`), résultats de carte bas, et après l'envoi la limite des listes en l'air (`WHY_MOST`, `host.rs:9493`, `LARP_LATE_MOST`). Leur temps est retiré de « preparing » et compté dans « ms waiting for the card in settles » ;
- les parties qu'une file du titre retient derrière une attente de fence ou de valeur mémoire (`hold`, `Held::Run`, `queue.rs:313`) : elles ne partent qu'après l'atterrissage du vol qui écrit la valeur, donc au rythme du relais (`relay_worker`, `host.rs:5989`) ;
- pour une liste propre de la couche envoyée en avance, le temps jusqu'à sa fermeture.

### `a submission sent and not begun, behind a wait for the copy queue` (4,39 ms)

Ce que c'est : les listes sont sur la file graphique, qui a reçu avant elles un `Wait` sur la fence de la file de copie (`behind_copies`, `host.rs:7280-7300`), et ne les a pas commencées. La catégorie dit que la soumission était **derrière** une telle attente, pas que l'attente explique tout le trou : les listes sans horodatage, le pas de l'hôte d'une liste à l'autre et la relecture de la liste précédente y sont aussi.

Pourquoi la file graphique attend : la file de copie n'est ordonnée contre rien d'autre, et les listes lisent ce qu'elle écrit. La règle actuelle est conservatrice, « Behind every copy the copy queue was sent so far, whichever thread queued it: the lists may read what any of them copies » (`host.rs:10029-10032`). L'attente n'est posée que si la fence n'a pas déjà atteint la valeur (`7290`), et une fois par valeur et par file (`copy_waited`, `7283`).

Ce qui passe par la file de copie (`CopyClass`, la ligne « the copy queue per frame », `host.rs:556`) :

| Classe | Destination | Après ce portage |
|---|---|---|
| tas graphique alimenté | le tampon de carte du tas du titre | **plus rien** avec `LARP_FED_GPU_UPLOAD=1` là où le périphérique a des tas d'envoi GPU ; inchangé sinon, et par défaut |
| objets tampons | copies hôte des objets que le CPU écrit | inchangé |
| tampons pris | copies hôte de mémoire que le GPU possède | inchangé |
| morceaux (géométrie diffusée) | tampons réservés, mappés tuile par tuile | inchangé sur une carte de moins de 16 Go |

Pourquoi 4,39 ms pour 0,3 Mo par image : ce n'est pas le volume. Chaque soumission qui a envoyé des copies paie un aller-retour entre files par l'ordonnanceur de la carte (la file de copie s'exécute, signale, la file graphique est réveillée), et quand la carte a rattrapé le CPU ce trajet est du temps mort. S'y ajoute le couplage par les tuiles sur les cartes où la géométrie reste réservée : le mappage est une opération de la file graphique, suivie d'un signal d'une fence à elle (`geometry_tiles_sent`, `host.rs:9273`), que la file de copie attend (`copies_behind_tiles`, `9291`), pendant que la file graphique attend la file de copie avant tout mappage (`tiles_behind_copies`, `9264`, `sparse.rs`). C'est une lecture du code : le nombre de trous par image et leur durée moyenne (ligne « the time submissions stood sent and not begun », `cardzones.rs:930`) la confirmeront ou non.

De quoi une liste dépend réellement : de ce qu'elle lit dans les destinations des copies. La couche en connaît une partie, `Touch` (`host.rs:4470-4557`, `Touch::of` et `names`) : étapes de rafraîchissement, copies tenues (mémoire du GPU et objets tampons, « read or written: not told apart »), écritures déclarées. Elle ne connaît pas le reste, et le dit : « What shaders read through views they pick from a heap by a computed index is not in it » (`host.rs:4468`).

### Les autres

- `lists of one submission` (1,45 ms) : entre deux listes d'un même envoi. Y sont : les listes sans horodatage (liste de synchronisation, préludes), le pas de l'hôte entre deux listes, la relecture des horodatages de la liste précédente, et les groupes fermés par un signal (`send_groups`, `host.rs:9157`).
- `sent and not begun, no wait put on the queue` (0,58 ms) : le délai propre de l'hôte entre l'appel et le début (l'horloge est lue avant l'appel), les opérations de file sans horodatage (mappages de tuiles, rapatriement du relais), la relecture.
- `behind a wait for the other queue` et `for the relay's fetch` : attentes entre files graphique et calcul (`order`, `host.rs:9069`) ; absentes des quarante plus lourdes de cette mesure.

## 14.3 L'outil d'attribution

`viper-lab cardtimes` (`apps/viper-lab/src/cardtimes.rs`) lit maintenant, nombres seuls :

- les appels du titre par temps dans la couche (ms par image, appels par image, le plus long) et les attentes d'événement d'image qui ont dormi (`framewaits.rs`, `report`) ;
- du signal d'une fence par le titre à la valeur de la fence, par fence (rangées par nombre de signaux, l'adresse n'est pas écrite) ;
- les boucles `Sleep` du titre par site d'appel (`+0x…` dans son image et les millisecondes demandées) ;
- l'histogramme par milliseconde après le présent, avec la milliseconde de la première soumission, la part des draws enregistrés avant, les millisecondes où la moitié et 90 % sont atteints ;
- la ligne « the time submissions stood sent and not begun » (trous par image, part des soumissions envoyées moins d'une milliseconde avant la fin de la liste devant elles, avance moyenne des autres) ;
- les lignes de chaque seconde : file de copie, soumissions envoyées en avance, attentes par cause, relais, présents.

**Quel build.** Les lignes de `framewaits.rs` et de `cardzones.rs` sont au niveau info : un build release les montre. Les lignes de chaque seconde étaient au niveau debug (`host.rs`, `late_line`, `copy_line`, `presents_ahead_line`) : un build release d'avant cette branche ne les a pas, il faut alors le build de diagnostic (`cargo build --locked --profile diag -p larp --features diagnostics`). Sur cette branche (comme dans la PR 832 pour trois d'entre elles), `LARP_CARD_TIMES` les passe au niveau info avec `(LARP_CARD_TIMES)` derrière leur sujet (`report_line`, `host.rs:592`). L'outil lit les deux formes.

**Chemin critique** (section dérivée, formules écrites dans la sortie) : F l'image, B le travail de la file graphique, I le temps entre listes et ses parties I_c qui s'additionnent, C la somme des appels du titre dans la couche, E `ExecuteCommandLists`, P « preparing », le sommeil dans les attentes d'événement d'image, et **W = attente tournante du titre (sites `Sleep(0)`) + attentes de vols**, ce que le fil d'images a été mesuré à attendre la carte. Puis, pour chaque cause, deux bornes : `F − I_c` (toute cette inactivité sur le chemin critique, rien d'autre ne bouge) et `F − min(I_c, W)` (le gain plafonné par ce que l'image attendait réellement la carte ; W = 0 veut dire que l'inactivité de la carte est du mou et que le CPU ou la cadence limite).

Avec les seules médianes de 14.1 (W inconnu, les lignes n'ayant pas été résumées) :

| Cause retirée | I_c | F − I_c | FPS au plus |
|---|---:|---:|---:|
| `a submission not yet sent` | 9,02 | 36,53 | 27,4 |
| `behind a wait for the copy queue` | 4,39 | 41,16 | 24,3 |
| `lists of one submission` | 1,45 | 44,10 | 22,7 |
| `no wait put on the queue` | 0,58 | 44,97 | 22,2 |
| tout le temps entre listes | 15,53 | 30,02 | 33,3 |

Ce sont des bornes hautes de gain, pas des prédictions, et elles ne s'additionnent que si rien d'autre ne limite.

## 14.4 Ce qui a été porté de la PR 832

Son premier commit (signal anticipé) était déjà dans `dev` (`8565e48`). Le reste est un seul gros commit (`559892e`) et quatre correctifs ; il ne s'applique pas à `dev`, donc portage à la main, crédité.

| Porté | Commutateur, défaut | Remarque |
|---|---|---|
| Le tas alimenté en mémoire de carte (`heapfeed.rs`, `Feed::write_mapped` ; `shadow.rs`, `fed_copy` ; `host.rs:14538`) | `LARP_FED_GPU_UPLOAD` : actif dans la PR et au portage, **inactif par défaut depuis `1f079d6`** (`1` l'active), parce qu'il n'a jamais été exécuté | le correctif `ad866dd` (modèle de `LARP_HEAP_CHECK` tenu à jour) est intégré : le modèle prend les octets une fois, la carte les reçoit du modèle |
| Tampons de géométrie entiers (`sparse.rs`, `geometry_whole`) | `LARP_GEOMETRY_WHOLE`, actif, **seulement à partir de 16 Gio** | ne s'applique donc pas à la RX 6700 XT ; dit une fois avec la raison |
| Durée d'inactivité des morceaux réservés | `LARP_SPARSE_IDLE_MS`, **2000** | la PR la passait à 30 s sur toute carte et toute classe ; non lié aux deux fonctions, et 28 s de mémoire tenue en plus sur une carte de 12 Go pleine : l'ancienne valeur reste, 30000 est la valeur de la PR |
| Listes en l'air au plus | `LARP_LATE_MOST`, **256** | la PR met 512 ; l'ancienne valeur reste |
| Lignes de file de copie, de soumissions en avance, de relais, de présents au niveau info sous `LARP_CARD_TIMES` | aucun | niveau de journal seulement |
| Marque `layer: FSR upscaler` | aucun | n'agit que sous `LARP_CARD_TIMES` ou un profileur |

Les deux réserves du relecteur : (1) la durée d'inactivité, traitée ci-dessus ; (2) le repli silencieux sans Resizable BAR : `fed_buffer_in_gpu_upload_heap` dit une fois, au niveau info, ce qui est pris et pourquoi (« the fed graphics heap: the device has no GPU upload heaps …; its bytes are staged and copied up the copy queue »). Au démarrage, la ligne « host submission paths » donne `gpu_upload_heaps`, `fed_gpu_upload`, `geometry_whole`, `card_memory_mb`, `sparse_idle_ms`, `late_most` (`host.rs:2098-2110`), et la ligne « the title's graphics heap … » dit lequel des deux chemins tourne.

Argument d'exactitude du tas mappé, d'après le code : la couche n'ordonnait déjà pas les copies du tas contre les vols envoyés avant (la file de copie tourne quand elle veut) ; les octets arrivaient au plus tard avant les listes de la soumission suivante. Mappé, ils arrivent à l'annonce, donc plus tôt, ce qui est le comportement de la console, dont la carte lit la mémoire du titre elle-même. L'ordre des prises d'octets reste celui du verrou de l'alimentation. Ce qui n'est pas vérifié ici : le comportement du pilote AMD avec un tampon à accès non ordonné placé dans un tas d'envoi GPU (`dev` en faisait déjà, `card_mapped_buffer_as`), et le coût des écritures en mémoire combinée en écriture sous le verrou.

Laissé de côté, et pourquoi : la fusion des barrières et son correctif (`45569b1`) ; le compte par page de `descriptor/stage.rs` ; `reap_now` dans `retire_release` ; quatre tampons de chaîne d'échange avec XeFG ; les barrières globales de `rt.rs` ; les drapeaux `DENY_*` de la signature racine (**elle fait partie de la clé des blobs de pipeline : chaque pipeline serait refait une fois**, ce qui ruinerait le cache chaud de la campagne) ; `d30a14c`, qui annule un changement de `559892e` non porté ; le miroir `LARP_HEAP_COALESCE`, inactif par défaut dans la PR et que son auteur dit régressif. Aucun n'implémente les deux fonctions demandées, et plusieurs touchent à l'ordre ou aux états sans pouvoir être exécutés ici.

Comparaison avec `lisan` `89c49bb91` : copie quasi littérale de la PR, 30 s et repli silencieux compris. Rien à en reprendre que sa mesure (14.1).

## 14.5 Architecture de soumission anticipée

Cinq étapes indépendantes, chacune derrière un commutateur inactif par défaut, mesurable et réversible. « Borne » renvoie au tableau de 14.3 ; W plafonne toutes les bornes côté carte.

### Étape 1. Attentes de copie par dépendance

- **Idée.** Une soumission n'attend la file de copie que si ses listes lisent une destination d'une copie envoyée depuis la dernière attente de sa file. Sinon aucun `Wait` n'est posé et `copy_waited` n'avance pas : la soumission suivante qui en dépend attend toujours la valeur courante, donc tout l'arriéré.
- **Données.** Par envoi sur la file de copie, l'ensemble des copies hôte destinataires (leur pointeur, comme `Touch` les nomme) depuis la dernière attente de chaque file ; par soumission, `Touch::names` (`host.rs:4549`), calculé avant l'envoi (`host.rs:10000`).
- **Invariant.** Une liste ne s'exécute jamais avant que les octets qu'elle lit soient sur la carte : pour toute copie c envoyée avant la soumission s, si une liste de s peut lire la destination de c, la file de s a un `Wait` sur une valeur de la fence de copie signalée derrière c.
- **Ce qui manque pour le prouver.** Les lectures par vues prises dans un tas par un indice calculé ne sont pas dans `Touch`. Une destination ne peut être exclue que si l'on prouve qu'aucune vue de tas ne la montre, ou que ces lectures sont couvertes autrement (la passe « heap buffer views picked by index », `host.rs:13534`, tient déjà une liste de copies vues par le tas ; à lire avant de conclure). Sans cela l'étape n'est pas prouvable.
- **Étape 1.0, sans changement de comportement.** Compter, à chaque `behind_copies` de `submit`, les attentes où `Touch` ne nomme aucune destination : c'est la borne de l'étape avant de la construire.
- **Vérification.** `LARP_HEAP_CHECK=1` (build de diagnostic) compare, à la soumission de chaque liste, la mémoire du titre et ce qui est monté, sur les plages que ses liaisons lisent (`heapfeed.rs`, `Reads::check`) : il couvre le tas alimenté seulement. Pour les autres classes il faut un compteur de même nature (attente sautée dont une liaison de la soumission, vue de tas comprise, nommait une destination : attendu 0).
- **Effet, borne.** `behind a wait for the copy queue` : au plus 4,39 ms (41,16 ms, 24,3 FPS), et sans doute moins avec le tas mappé (`LARP_FED_GPU_UPLOAD=1` ; ordre de grandeur du reste : 1,9 ms sur la RX 7700 XT de `lisan`, mesuré par son auteur).
- **Risque.** Élevé : une lecture avant l'arrivée des octets est une image fausse ou une lecture de tuile non mappée.
- **Commutateur proposé.** `LARP_OPT_COPY_WAITS_PRECISE`.
- **À lire.** `cardtimes`, section « submissions sent and not begun » : `behind a wait for the copy queue: ms a frame` et `stretches a frame` ; section « the copy queue » : `host submissions put behind it a frame`, `of them, it had not reached`.

### Étape 2. La préparation hors de l'appel de soumission

- **Idée.** Séparer ce qui ne dépend que de la liste de ce qui dépend de l'ordre de soumission. Dépend de la liste seule, et se fait déjà en partie à `Close` : les remplissages de constantes depuis le pool transitoire (`fillclose.rs`, `HostList::close`, `host.rs:10610`). Dépend de l'ordre : le plan (`plan_card_order`, `host.rs:5159`), le test de blocage (`late_blocked`, `5613`), la demande de surveillance d'écriture, les instantanés, `card_before`, `Touch`, les envois.
- **Construction.** Un état « préparé » par liste, construit sur des workers dès que le titre ferme la liste : la lecture et la copie des octets des étapes dont la source ne peut plus changer. L'`ExecuteCommandLists` du titre se réduit à l'ordre, aux étapes dont la source dépend des vols, et aux appels hôte.
- **Invariant.** Chaque étape préparée d'avance lit des octets que rien n'écrit entre sa préparation et la soumission : ni le titre (à établir classe par classe ; la règle de `fillclose.rs` ne vaut que pour le pool transitoire), ni un vol (c'est le test de `late_blocked` : une étape dont la source recoupe `written` reste à la soumission).
- **Effet, borne.** La part de `a submission not yet sent` que la couche ajoute, et le fil de soumission du titre : au plus P = 4,80 ms (40,75 ms, 24,5 FPS).
- **Risque.** Élevé sur l'exactitude (octets périmés), moyen sur la cadence (rafale de workers contre les threads du titre).
- **Commutateur proposé.** `LARP_OPT_PREPARE_AT_CLOSE`.
- **À lire.** `ms preparing` ; `ExecuteCommandLists: ms a frame inside` ; Tracy `submit: steps (copies, refreshes, fills)`.

### Étape 3. Envoi anticipé des listes propres de la couche

Envoyer une liste fermée du titre avant qu'il la soumette n'est pas permis : il choisit l'ordre et peut ne jamais la soumettre. Les listes propres de la couche, elles, partent aujourd'hui dans `submit`, sous le verrou.

| Liste | Où | Indépendante de l'ordre des listes du titre ? |
|---|---|---|
| envois dans les objets texture (`object_send`, `host.rs:7643`, appelé en `9707`) | file graphique, déjà avant toute la préparation | oui pour les textures qu'aucune liste en vol n'utilise ; elle passe derrière les vols de calcul (`graphics_send`, `9214`) |
| textures des événements, mips (`texture_send` `7349`, `texture_drain` `7385`, `mips_send` `7491`) | file graphique | oui dans la même limite : une texture neuve ou un niveau qu'aucune vue ne montre encore ; non dès qu'une liste soumise la lit |
| copies de la file de copie | file de copie | les morceaux et le tas : oui (octets pris à la mise en file) ; les objets tampons : **non** (`object_written` prend les octets à la soumission, `host.rs:9949`) |
| mappages de tuiles (`sparse::send`) | file graphique | mappages : oui ; démappages : non (derrière les vols de calcul) |
| copies de carte mises à jour, comparaison (`card_before`, `7945`) | file graphique | non : elles dépendent des étapes des listes |

- **Effet, borne.** Le travail de ces listes commence plus tôt quand la carte est inactive : au plus leur propre durée, 0,42 ms (objets texture) + 0,24 ms (mips) par image dans la mesure, sur `a submission not yet sent`. Et l'attente de copie raccourcit si les copies partent avant la préparation.
- **Risque.** Moyen : la file de la carte reçoit des listes hors du verrou de soumission ; toutes les valeurs de fence se signalent aujourd'hui sous ce verrou (`host.rs:9998-9999`).
- **Commutateur proposé.** `LARP_OPT_SENDS_EARLY`.
- **À lire.** `between lists: a list the queue had and not begun, after layer: uploads into texture objects`, `…after layer: mip handles' copies`.

### Étape 4. Traduction différée sur des workers

Reprise de [05-chemin-cpu.md](05-chemin-cpu.md), 5.3.3 : capture sur le thread du titre, traduction par liste à `Close`, jointe avant que `submit` planifie. Les leçons des essais amont (PR larpcity/larp 2766, 2837, 3863 : +12 à 24 % là où le CPU limitait, cadence dégradée, plantage sur une machine) valent contraintes : aucune recherche de vue après la fin du `Live` de la liste ; un seul thread par liste hôte ; la jonction ne doit pas transformer un coût étalé en rafale.

- **Ce qui la justifierait.** W nul ou petit (la carte n'est pas attendue), `a submission not yet sent` grand, et l'histogramme montrant la première soumission tard dans l'image avec la plupart des draws enregistrés avant. Et le compteur de divergence de 5.3.3 à 0 sur une session.
- **Effet, borne.** `a submission not yet sent` et le fil d'enregistrement : au plus 9,02 ms (36,53 ms, 27,4 FPS).
- **Risque.** Élevé. **Commutateur.** `LARP_OPT_TRANSLATE_AT_CLOSE` (5.3.3).
- **À lire.** L'histogramme par milliseconde ; `frame - the title's calls inside the layer` ; Tracy `list: draw`.

### Étape 5. Cadence et visibilité des fences

Le fil de rendu du titre tourne (`Sleep(0)`) sur la mémoire de la fence de l'image d'avant. Cette valeur est posée par `fence::set` (`fence.rs:116-120`) à l'atterrissage du vol, sur le thread du relais (`relay_land`, `host.rs:8796`), après le travail d'atterrissage (remise de ce que les shaders ont écrit, rapatriements). Entre la fin du travail sur la carte et la valeur visible il y a donc : le réveil du relais sur la fence hôte (`host.rs:6046`), l'atterrissage des vols devant, et le sien. L'horloge d'images (`frame.rs:140-179`) fait dormir les attentes d'événement jusqu'au tic suivant.

- **Question.** Le fil de rendu est-il retenu par du travail d'atterrissage qu'on pourrait raccourcir (poser la valeur de la fence avant la copie retour quand aucune écriture observable ne la précède) ?
- **Invariant à tenir.** Ce que le titre apprend (valeurs de fence, écritures de fin de pipeline) lui est dit dans l'ordre, et jamais avant que la mémoire qu'il peut lire soit celle d'après le vol (les points où les vols sont posés, commentaire de `late`, `host.rs:4053`).
- **Effet, borne.** Sur W directement : au plus l'écart entre « from the title's signal of a fence to the fence's value » et le temps de carte du vol ; `ms a frame landing` du relais en est le plafond.
- **Risque.** Élevé (le titre lirait de la mémoire pas encore rendue). **Commutateur proposé.** `LARP_OPT_FENCE_AT_CARD`.
- **À lire.** Section « frame events and fences » : `fence 1 by its signals: ms from the title's signal to the value, on average` ; section « the relay » : `ms a frame landing`, `ms a frame waiting for the card with nothing to land` ; section Sleep : les sites `Sleep(0)` ; `ms a frame asleep in waits for a frame event`.

## 14.6 Ce qui a été implémenté des étapes : rien

Aucune étape ne passe la barre « argument complet d'après le code, sans exécuter le jeu ».

- Étape 1 : l'invariant ne se prouve pas tant que les lectures par vues de tas ne sont pas bornées. Sauter une attente sur la foi de `Touch` seul peut faire lire des octets pas encore montés.
- Étape 3, la part qui ressemble à un simple réordonnancement (envoyer les copies de la file de copie avant la préparation) n'en est pas un pour les objets tampons, dont les octets sont pris à la soumission ; et pour les morceaux elle déplace l'ordre avec les mappages de tuiles.
- Les étapes 2, 4 et 5 changent quels octets sont lus ou quand le titre voit une valeur.

Un changement non exécuté de l'ordre de soumission est la façon dont un périphérique est retiré. Le seul changement de comportement de cette branche est le portage de 14.4, mesuré par d'autres et réversible par ses commutateurs. Depuis `1f079d6`, sur une carte de moins de 16 Gio comme la RX 6700 XT, ce portage ne change rien par défaut : le tas mappé est opt-in, les tampons de géométrie entiers ne s'appliquent pas, `LARP_SPARSE_IDLE_MS` et `LARP_LATE_MOST` gardent les anciennes valeurs ; restent les lignes de journal sous `LARP_CARD_TIMES` et la marque du FSR.

## 14.7 La mesure à faire pour choisir

Le texte exécutable est dans [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md) (étapes 2 et 3) ; ce qui suit en est la lecture. Build release de la tête de `dev`, cache de pipelines chaud (la ligne d'image doit montrer `(0 being made)`), même trajet que la mesure du 9 décembre.

1. **Le chemin critique.** `viper-lab cardtimes` sur les exécutions avec `LARP_CARD_TIMES=1`, section « Critical path » : **W**. C'est la décision.
   - W proche de 0 : la carte n'est pas attendue, son inactivité est du mou. Les étapes 1, 3 et 5 ne rendront pas de FPS ; regarder l'histogramme (milliseconde de la première soumission, part des draws avant) et `frame - the title's calls inside the layer` : côté CPU, étapes 4 puis 2.
   - W de l'ordre de `behind a wait for the copy queue` ou plus : côté files, étape 1 (commencer par le compteur 1.0), puis 5.
   - `asleep in waits for a frame event` grand : la cadence (plafond, tic) limite, aucune étape ne s'applique.
2. **Le tas mappé, opt-in.** Lire d'abord dans `play.log` la ligne de démarrage `host submission paths` : `gpu_upload_heaps=true` est nécessaire, sinon le chemin mappé ne tourne pas et la ligne `the fed graphics heap: … staged` dit pourquoi. Puis l'A/B, défaut contre `LARP_FED_GPU_UPLOAD = 1`, avec `LARP_CARD_TIMES = 1` des deux côtés. Lire : `copies of the fed graphics heap a frame` (0 attendu du côté `1`) ; `behind a wait for the copy queue: ms a frame` et `stretches a frame` ; `ms preparing` ; et l'image (point de contrôle visuel). Une image fausse ou un scintillement : build de diagnostic, `LARP_HEAP_CHECK=1`, lignes `the fed graphics heap's check`.
3. `LARP_LATE_MOST` : seulement si `settles for lists in the air` n'est pas 0 : `LARP_LATE_MOST = 512` contre le défaut. Lire `ms for lists in the air`.
4. `LARP_SPARSE_IDLE_MS` : `30000` contre le défaut, en traversant la carte (diffusion de géométrie). Lire `behind a wait for the copy queue: ms a frame`, les plus longs trous (`present longest ms`), et la mémoire de carte (F9) : c'est elle que 30 s coûte.

`LARP_CARD_TIMES` coûte lui-même du temps d'image (`the lists' read-backs of their timestamps`) : les FPS de ces exécutions ne se comparent qu'entre elles.

## 14.8 Non vérifié

- Tout `larp-gpu` de cette branche : compilé pour Windows par vérification de types, puis par la CI Windows (builds et tests verts jusqu'à `1f079d6`) ; ni exécuté, ni testé sur une carte. La CI Windows ne l'exécute que sur l'adaptateur logiciel, qui n'a pas de tas d'envoi GPU : le chemin mappé n'y tourne pas.
- Que la RX 6700 XT du propriétaire annonce `GPUUploadHeapSupported` (Resizable BAR activé, pilote et système récents) : la ligne de démarrage le dira.
- L'outil `cardtimes` n'a jamais lu un vrai `play.log` avec ces lignes ; W suppose que tout site `Sleep(0)` est l'attente du fil de rendu à la fence, ce que `framewaits.rs` dit du titre et qu'aucune exécution n'a confirmé.
- L'explication des 4,39 ms par la latence entre files est une lecture du code et des ordres de grandeur, pas une mesure.
- Les bornes de 14.3 viennent d'une mesure prise pendant la compilation des pipelines et sans le signal anticipé.
