# 5. Le chemin CPU : enregistrement et soumission

Ce document décrit ce qui a été changé sur le chemin CPU (de l'appel de dessin du titre à la soumission au pilote), la structure de coût actuelle telle qu'elle se lit dans le code, et l'étude de refonte (enregistrement différé, regroupement des soumissions, dédoublonnage d'état), avec ses risques.

**Rien ici n'a été exécuté** : la machine de travail n'a ni Windows, ni carte, ni titre. Chaque chiffre de coût est soit cité d'un commentaire du code, soit mesuré par d'autres ([01-etat-des-lieux.md](01-etat-des-lieux.md)), et le dit. « Non lu » signifie que l'affirmation n'a pas été vérifiée dans le code. Tous les `fichier:ligne` sont dans `crates/larp-gpu/src/`, à la pointe de la branche `viper/cpu-path` (sur `dev` à `c974ca8`), revérifiés par recherche textuelle après le dernier commit de cette branche ; ils ont pu bouger depuis.

Chiffres de référence (mesurés par d'autres) : 2,5 à 3 µs par draw sur le thread principal du titre, 20 à 27 ms à 8 000–9 000 draws. Ligne d'image du journal : `N fps, X ms/frame (Y ms preparing: copies ...; Z ms on the GPU; ...), D draws/frame` (`host.rs:13490`).

## 5.1 Ce qui a été changé

Tous ces changements sont dans `dev`, chacun derrière un commutateur quand il en a un (défaut : actif ; `0` ou `off` le coupe au prochain démarrage). Une **revue adverse indépendante** de chaque changement non exécutable sur le Mac n'a trouvé **aucun défaut** dans ces changements de `larp-gpu` (le chemin rapide des samplers et les six commits ci-dessous). Le premier passage vert de la CI Windows ([06-laboratoire.md](06-laboratoire.md), 6.5), sur `e01f4d3`, contenait le chemin rapide des samplers (`ac97d97`) mais pas les six commits a à f ; ceux-ci ont passé la CI Windows depuis (passage vert de `18aa212`, qui les contient), ce qui dit qu'ils compilent avec le vrai MSVC et que la suite de tests sans carte passe, rien de plus. **Aucun n'a été mesuré en jeu**.

| | Commit | Commutateur | Ce qui a changé | Comment le mesurer sous Windows |
|---|---|---|---|---|
| s | `ac97d97` | `LARP_OPT_SAMPLER_STANDS` | un draw demandait, pour chaque sampler de ses tables, si l'emplacement hôte était à jour en prenant un verrou par bande puis le verrou global de la table des vues, avec copie de la vue, pour ne rien faire ; il lit maintenant deux mots atomiques (`HostHeap::sampler_stands`) | « ms preparing » et FPS dans une scène où la carte est sous 90 % ; microbenchmark ci-dessous |
| a | `b3d133c` | `LARP_OPT_INPUT_SAME` | `set_vertex_buffers`/`clear_vertex_buffers`/`set_index_buffer` gardent `input_vertex`/`input_index` quand `store_views` ne signale aucun changement (`draw.rs:62`, `2557-2579`) | build de diagnostic, ligne de débogage `vertex and index buffers per frame: draws that recorded them ... draws that found them as recorded` (`draw.rs:1706`), commutateur actif contre `=0` |
| b | `f8faeb2` | aucun | `pipeline::bound` lit avant d'échanger (`pipeline.rs:561-575`) | zone Tracy `list: set pipeline` (`list.rs:1971` ; zones fines, `LARP_TRACY_FINE=1`) |
| c | `1dc2cde` | `LARP_OPT_DRAW_TALLY` | `DRAWN` et `CONSTANTS_IN_PLACE` comptés par liste (`Tally`, `draw.rs:1639`), ajoutés au total tous les 256 draws, au `Close` du titre (`list.rs:899`) et à la remise à zéro | `draws/frame` de la ligne d'image doit être égal actif contre `=0` ; temps de la zone Tracy `list: draw` |
| d | `bff8556` | `LARP_OPT_PIPELINE_KEEP` | un seul verrou `deferred` par changement de pipeline (`HostList::bound_pipeline`, `host.rs:11153`), le nom recherché seulement à la première liaison du pipeline dans la liste | Tracy `draw: bind (pipeline, roots, tables)` (`draw.rs:3114`) |
| e | `59660b6` | `LARP_OPT_CARD_CLOCK` | `card_sent` et `order` reviennent tôt sauf si `CARD_CLOCK_RUNS` (`host.rs:1410`, `7655`, `9026`) ; décidé à la ligne d'image (`card_clock_read`, `host.rs:7681`) | zones Tracy `host call` dans `submit: execute and signal` ; threads `larp-card-clock-*` absents d'un build release avec F9 caché |
| f | `3440447` | aucun | `Memo::find` renvoie `Option<&Arc<Shadow>>` (`draw.rs:626`) ; clones restants à `input_copies` (réenregistrement seulement), la fermeture du biais de vue (`draw.rs:3261`) et les arguments indirects (`draw.rs:6587`, `6592`) | `cargo test -p larp-gpu --release benchmark_shared_writes -- --ignored --nocapture` (primitives seulement), puis « ms preparing » et FPS dans une scène limitée par le CPU |

**Sampler (s), détail de l'exactitude.** Une entrée de sampler n'a pas de ressource et n'est jamais libérée ; le mot atomique n'est publié qu'après l'écriture du descripteur hôte et remis à zéro avant toute refabrication, toujours sous le verrou d'origine. Gain : non mesuré en jeu. Les chiffres donnés d'abord ici (« 22 ns → 2 ns sur 1 thread, 672 ns → 1,7 ns sur 8 threads » sur le Mac) venaient d'un programme jetable non versionné qui divisait par les appels seulement, et ne se comparaient pas au « 121,7 → 0,4 ns » mesuré ensuite sur le 5600G, qui divisait le temps mural par threads × appels : ce dernier a été mal lu ; par thread et par appel il vaut environ 974 → 3,2 ns (estimé), dans un dispositif qui retirait les coûts réels ([09-journal-des-pistes.md](09-journal-des-pistes.md), 9.5 ; [lab/mesures-workflow.md](lab/mesures-workflow.md), section 10). Le modèle par appel et par thread est maintenant `crates/viper-bench` (`cargo bench -p viper-bench --features lab --bench sampler`) et `scripts/bench/sampler_stands.rs` ; sur le Mac, le vrai chemin rapide coûte 1,7 à 2,8 ns par regard, le chemin lent 14 à 16 ns sans concurrence (mesuré sur le M3, non représentatif du 5600G). C'est du temps CPU d'enregistrement ; aucun FPS à en attendre tant que la carte limite, et seule une A/B en jeu `LARP_OPT_SAMPLER_STANDS=0` contre `1` dit le gain ([16-campagne-laboratoire.md](16-campagne-laboratoire.md), étape 6). L'ancien test, `cargo test -p larp-gpu --release benchmark_sampler_stands -- --ignored --nocapture`, rend toujours un débit cumulé sur huit threads.

Les builds release journalisent au niveau `info` au plus (`crates/larp-core/src/logging.rs:49-53`) ; par défaut, le seul lecteur de l'horloge de carte est donc le panneau F9.

## 5.2 Structure de coût actuelle

### 5.2.1 Un draw, rien n'a changé depuis le précédent

Chaîne : `list.rs:2259` `draw` / `2312` `draw_indexed` → `count_draw` (`list.rs:2328`) → `with_state` (`list.rs:147`, verrouille `list.state`) → `State::draw` (`draw.rs:6277`) / `draw_indexed` (`6457`) → `masked_out` (`2432`) → `hudless::wanted` (`6290`, `6477`) → `prepare_for` (`2928`) → `host_pipeline` (`pipeline.rs:585`) → `quad_pipeline` (`draw.rs:2454`) → `bind` (`3113`) → `input_buffers` (`2968`) → `targets_used` (`3048`) → draw hôte (`6323` / `6497`) → `drew` (`2302`) → `queried` (`6345`).

Appels D3D12 hôte sur la liste hôte :

| Appel | Quand | Test |
|---|---|---|
| `DrawInstanced` / `DrawIndexedInstanced` | chaque draw | aucun |
| `SetDescriptorHeaps` | tas changés | `host_heaps != heaps` (`draw.rs:3131`, appel `3146`) |
| `Set{Graphics,Compute}RootSignature` | racine changée | `host_roots[compute] != root` (`3151`) |
| `SetPipelineState` | PSO hôte changé | `host_pipeline != p.pso` (`3165`, appel `3167`) |
| constantes racine, CBV/SRV/UAV racine, tables racine | valeur changée | `Sent` (`draw.rs:2057`) : `Sent::set` (`2089`) compare `(kind, value)`, `Sent::constants` (`2122`) compare les mots |
| `IASetVertexBuffers` / `IASetIndexBuffer` | clé déplacée | `InputKey` = (clé de rafraîchissement, `stage::seq()`, image, emplacements) (`draw.rs:527`, `2971-2976` ; appels `3016`, `3037`) |

Un draw répété envoie donc un seul appel hôte. Ce qu'il fait encore sur le CPU :

- Verrouille `list.state` (par liste, sans contention ; le thread de soumission le prend aussi : `list.rs:169`).
- Exécute toute la boucle d'étages de `bind` (`draw.rs:3178` et suivantes) : reconstruit les mots de données utilisateur de l'étage dans `scratch.values` (`3253-3279`) avant que `Sent::constants` les trouve égaux ; pour chaque vue racine appelle `root_view` (`1929`) → `Memo::find` → `Shadow::refresh` (`shadow.rs:1829`) → `HostList::defer_refresh` (`host.rs:11351`), qui prend le mutex `deferred` par liste (`host.rs:11172`) et hache dans `refreshed`. Un verrou `deferred` par CBV/SRV/UAV racine par draw. Une copie dont le tampon de carte est celui de la couche passe par `hold_copy` (`host.rs:11814`), sans verrou tant que le mot `held_lately` correspond.
- `stage_lists` (`draw.rs:5099`) par étage qui lit ses tables via des listes : `live.begin()` (`5123`), `seen.begin`, lectures de `stage::moved()` et des trois comptes « emptied », puis `stand` (`5386`) par table, qui revient sans verrou quand la liste construite tient et ne doit rien (`5403-5408`, `5601`).
- Une CBV racine dont l'adresse hôte n'est pas sur 256 octets et n'est pas celle de la couche prend de la mémoire de travail et un `defer_fill` à chaque draw (`draw.rs:1954-1956`, `host.rs:11322`).

Écritures partagées restantes par draw dans un build release : aucune dans la répétition pure. `Shadow::used_again` écrit au plus tous les dixièmes de seconde (`shadow.rs:1789`, `host.rs:635-640`). `root_uav` clone encore un `Arc<Shadow>` sur son succès de cache (`draw.rs:3471`), et le dword de biais de vue aussi (`3261`).

Variables locales au thread lues par liaison : `STORES` (`draw.rs:80`), `CAST_USE` vidée à chaque liaison (`3126`), `tablefill::NOTE` à `set_table` (`tablefill.rs:61`).

Coûts que le code énonce lui-même : l'allocation sur le tas faisait 6 % des échantillons des threads d'enregistrement avant `Scratch` (`draw.rs:778`) ; `Instant::now` en faisait 4 % (`host.rs:600`).

### 5.2.2 Un draw après un changement

- Pipeline : `SetPipelineState`, puis `bound_pipeline` (un verrou `deferred` ; la première liaison de ce pipeline dans la liste prend aussi `pipelines` et copie le nom, `host.rs:11153-11169`). Une nouvelle signature racine appelle `Sent::begin` (`draw.rs:2064`) : chaque argument racine est renvoyé.
- Table liée à nouveau (`set_table`, `draw.rs:2521`) : `stand` reconstruit les mots de la liste. Par entrée `list_entry` (`5848`) → `staged_record` (`descriptor.rs:1588`) → `stage::take` (`descriptor/stage.rs:1358`). Chemin rapide : lectures atomiques. Chemin lent : le mutex `kept` de l'entrée ou un mutex de fragment (`stage.rs:1482`, `1555`, `1666`), et la variable locale au thread `MINE` pour les vues placées (`stage.rs:1922`). `readable` (`draw.rs:7032`) interroge le rafraîchissement (le verrou `deferred`) et, pour les textures, `HostList::uses` (`host.rs:10695` : `deferred`, puis `named`). Les enregistrements de 32 octets de la table sont lus dans la mémoire du titre à ce moment-là, au draw, pas à l'appel de liaison (`draw.rs:5468`).
- Tables de samplers : `sampler_tables` (`draw.rs:5029`) ; sans verrou quand `sampler_stands` (`descriptor/host.rs:1710`), sinon un mutex `made_locks` à bandes partagé par tous les threads (`descriptor/host.rs:1782`).
- Cibles renotées quand les usages de la liste ont bougé : par cible `crate::list::uses` → mutex `made` par texture et un clone d'`Arc` (`resource.rs:1537`, `1609`).

### 5.2.3 Appels du titre qui ne sont pas des draws

Tous passent par `with_state` (un verrou `list.state` chacun), sauf la barrière.

| Appel du titre | Appel hôte à l'appel | Notes |
|---|---|---|
| table racine (`list.rs:2103`) | aucun | lit la variable locale au thread `tablefill::NOTE` |
| constantes racine, vues racine | aucun | `set_constants` copie les mots (`draw.rs:2542`) |
| tampons de sommets / d'index (`list.rs:2198`) | aucun | `store_views` |
| pipeline (`list.rs:1970`) | aucun | |
| cibles de rendu (`list.rs:2215`) | `OMSetRenderTargets` (`draw.rs:2653`) plus un `CreateRenderTargetView` par cible (`host.rs:10434`) et un `CreateDepthStencilView` (`host.rs:10451`), à chaque appel | par cible, `host_resource` prend le mutex de la texture |
| topologie (`list.rs:2066`) | `IASetPrimitiveTopology` à chaque appel (`draw.rs:2364`) | aucune comparaison |
| viewports, scissors, facteur de mélange, référence de stencil, bornes de profondeur | appel hôte à chaque appel (`draw.rs:7375`, `7380`, `7385`, `7392`, `7404`) | les bornes de profondeur font aussi un cast vers `ID3D12GraphicsCommandList1` à chaque appel (`draw.rs:7401`) |
| barrière (`list.rs:1014`) | `ResourceBarrier` immédiat (`list.rs:1048`) | collecte dans un `Vec` par appel |

### 5.2.4 Une soumission du titre

Le régime établi est le mode tardif : `late()` est vrai sauf si `LARP_GPU_TIMING` est défini (`host.rs:4015`). `ExecuteCommandLists` du titre (`queue.rs:685`) → `submit_cut` (`queue.rs:231`) → `execute_late` (`host.rs:9370`) → `Host::submit` (`host.rs:9538`), sur le thread appelant du titre, sous le verrou de soumission `Host::submitted` (`host.rs:9561`), qui sérialise tous les threads qui soumettent. Le titre n'attend pas la carte ; l'atterrissage se fait sur le thread `larp-relay` (`relay_worker`, `host.rs:5947`).

Ordre dans `submit` : plan (`plan_card_order`, `5117`) → test de blocage (`late_blocked`, `5571`) → balayage → attentes de file pour l'ordre du titre (`order`, `9010`) → une requête de surveillance d'écriture → par liste : `run_deferred` (`11917`, les rafraîchissements, remplissages et copies depuis la mémoire du titre), `sync_list` (`6752`), prélude → liste de copie retour → envois anticipés → `sends_signal` (`9175`) → attentes inter-files → `behind_copies` (`7213`) → `send_groups` (`9098`) → `card_sent` (`7654`).

Appels de file hôte qu'une soumission peut émettre :

| Site | File | Quand | Suivi de |
|---|---|---|---|
| `copy_send_refs` `host.rs:7155` (une liste, regroupement actif) ou `7186` (une par passe) | copie | il y a des copies (morceaux, tampons pris, objets tampons, tas fourni) | pas de signal ; `COPIES_UNSIGNALLED` |
| `behind_copies` `7217` | copie | des copies ont été envoyées | `Signal` sur la fence de copie, puis `Wait` sur la file cible (`7236`) |
| `object_send` `7632` | graphique | envois vers des objets texture du titre | aucun |
| `mips_send` `7539`, `texture_drain` `7392` | graphique | envois de mips ou de textures en attente | aucun |
| petit envoi `6909` / `6987` | graphique | envois possédés de classe rapatriement | aucun |
| `card_before` `8077`, `8115` | graphique | copies de carte sales ; copies entre copies de carte prévues | aucun |
| `sends_signal` `9175` → `signal` `9055` | graphique | mode tardif et un envoi ci-dessus est allé en graphique | (c'est un `Signal`) |
| `send_groups` `9110` | propre | une fois par groupe fermé par une écriture en fin de pipeline, une fois de plus pour la liste de comparaison | `Signal` `9111` |
| `send_lists` `9075` | propre | toujours (le dernier groupe) | `Signal` `9087` |
| `card_sent` `7665` | chacune | seulement tant que l'horloge de carte tourne | (c'est un `Signal`) |

Compte, **estimé** à partir du tableau (aucun compte mesuré n'existe dans le code) : 3 à 5 `ExecuteCommandLists` (file de copie 1, envois anticipés 0 à 3, listes 1 à 2 plus une par groupe de fin de pipeline) et 4 à 5 `Signal` avec l'horloge arrêtée. L'horloge ajoutait un `Signal` par site d'envoi (`card_sent` est appelé en `6918`, `6996`, `7405`, `7562`, `7642`, `8086`, `8124`, `9971`) : c'est de là que venaient les « 6 à 8 `Signal` » de l'audit initial. Avec le changement e, ils disparaissent dans un build release avec le panneau caché.

Compteurs existants : ligne de débogage `the copy queue per frame: ... lists, ... fence signals` (`host.rs:567`) ; ligne de diagnostic `groups the submissions were sent in beyond one each (an ExecuteCommandLists and a fence signal each)` (`queues.rs:355`) ; ligne `LARP_CARD_TIMES` `the time submissions stood sent and not begun` (`cardzones.rs:930`) et l'étiquette `between lists` (`cardzones.rs:703`). Tracy : `submit: steps (copies, refreshes, fills)`, `submit: execute and signal`, `wait: the submission lock`, `host call` (`submitzones.rs:98-123`, `178-191`).

« ms preparing » de la ligne d'image est `SUBMISSION_US[0]` (`host.rs:1352`) : du verrou pris aux listes envoyées. Ce temps est passé sous le verrou de soumission.

## 5.3 Enregistrement différé

### 5.3.1 Ce que l'amont a essayé

Non lu ici : les PR larpcity/larp 2766, 2837 et 3863 ne sont pas dans ce dépôt (aucune mention de 2766 ni de 3863 ; 2837 seulement comme chiffre dans l'audit, 49 à 59 FPS sur 9800X3D + 7900 XTX à 720p). Ce qu'on en sait vient du résumé de la consigne : des gains là où le CPU limite, une cadence d'images moins régulière, des plantages. Les contraintes ci-dessous viennent de ce code et sont des candidates pour les plantages, pas un diagnostic.

La conception actuelle est énoncée comme « decision 0007 » : « Each list records onto a host command list as its methods are called » (`list.rs:9`, aussi `116`, `2049`, `queue.rs:683`). Aucun document de décision n'existe dans le dépôt.

### 5.3.2 Ce que la traduction lit à l'appel du titre

Déjà lu à la soumission, donc insensible à une traduction plus tardive : octets des tampons (`defer_refresh` `host.rs:11351`, `defer_fill` `11322`, `defer_copy` `11183` ; l'énumération `Step` `3670`), octets de sommets et d'index, arguments indirects, sommets de l'expansion des rectangles (`draw.rs:6368` et suivantes), blocs d'envoi.

Lu à l'appel, et ce qu'un lecteur plus tardif trouverait à la place :

| Fait | Où il est lu | Plus tard c'est |
|---|---|---|
| Le dernier remplissage de table du thread | `tablefill::NOTE`, local au thread (`tablefill.rs:61`), pris par `noted` à `set_table` (`draw.rs:2528`) | perdu : autre thread, ou écrasé par le remplissage suivant. Une table sans description fait abandonner le draw |
| La taille de la vue racine donnée par le setter du moteur | `rootsize::SET`, local au thread (`rootsize.rs:85`), lu à la liaison (`rootsize.rs:180`) | perdu |
| Les enregistrements de table (32 octets par entrée) | bruts depuis la mémoire du titre au draw (`draw.rs:5468`) | ce que le titre a écrit depuis. Tables transitoires : « Nothing writes the table after the fill » (`tablefill.rs:8`), mais quand le titre réutilise la page n'est pas dit pour les pages de descripteurs (la règle énoncée, `fillclose.rs:12`, concerne le pool transitoire de mémoire) |
| La vue qu'un enregistrement nomme | `stage::take` (`stage.rs:1358`) sous le `Live` de la liste | peut ne plus répondre : un emplacement libéré « reads as no view from then » (`slotfree.rs:35`), une ressource relâchée déplace la génération |
| Quelle copie hôte répond à une adresse | `shadow::find` via `Memo` (`draw.rs:626`), estampillé `stage::seq()` et image | une autre copie après tout changement ; `shadow.gpu(address)` est figé dans la liste hôte |
| Constantes racine, viewports, scissors, vues de sommets | copiés à l'appel (`draw.rs:2542`, `2683`, `2557`) | correct si l'enregistreur les copie, ce qu'il doit faire |
| Si le pipeline hôte est fait | `host_pipeline` (`pipeline.rs:585`) au draw ; absent, le draw est abandonné (`DROPPED`, `draw.rs:1904`) | fait plus tard : moins d'abandons, mais quels draws sont abandonnés dépend alors du minutage |
| Où une liste est coupée | `write_value` consulte l'ensemble global `WAITED` à l'appel (`list.rs:488`, `529`) | une autre coupe |
| Un verrou d'écriture ouvert sur un objet tampon | `owned_use` teste `lock_open()` « maintenant » (`shadow.rs:1870`) | une autre réponse |

Ce que garantit `Live` (`stage.rs:40-58`) : « what a live list found stands until it ends ». Il protège ce qui a été trouvé, pas ce qui sera recherché : une fois une vue retirée, son entrée ne répond plus, et une liste rendue vivante plus tard le voit à son premier regard. Une relecture qui résout après l'appel du titre peut donc trouver `Gone` là où la traduction immédiate trouvait la vue.

Les vues placées sont par thread et par image : un enregistrement sans emplacement porté « is made by the thread that binds it, in its set, and found again by that thread in that frame only » (`stage.rs:104-110`). Un worker les refait dans son propre ensemble : correct, plus de fabrications.

Ordre avec le thread de soumission : `Host::submit` lit les étapes différées de chaque liste pendant la planification (`plan_card_order`, `late_blocked`) avant tout envoi. Chaque liste hôte de la soumission doit être entièrement traduite et fermée avant que `submit` commence. Les remplissages de constantes de table depuis le pool transitoire sont faits à `HostList::close` sur le thread d'enregistrement (`host.rs:10546`, `fillclose.rs:1-16`), en supposant que le titre a fini d'écrire avant `Close`.

Allocateurs : un ensemble par thread et par image, `TAKEN` local au thread (`allocators.rs:148`), `open_with` indexé sur l'image présentée (`154`). `HostList::open_side` ouvre sur le thread appelant (`host.rs:10619`). Les vues de cible hôte sont un tas par thread valide « until it is recorded or this thread makes another view at that slot » (`host.rs:10401`) : la vue doit être faite et enregistrée par le même thread.

Le travail de la couche dans une liste du titre (`with_recording`, `list.rs:216` ; `after_foreign`, `draw.rs:2739`) est enregistré dans l'ordre avec les appels du titre et devrait devenir des entrées du même tampon de commandes.

### 5.3.3 Une version qui peut être correcte

Deux couches, séparées là où le tableau ci-dessus l'indique :

1. **Capture**, sur le thread du titre, à chaque appel. Copie ce qui périt : les arguments de l'appel, les notes locales au thread (`NOTE`, `SET`, déjà prises à la liaison aujourd'hui), les constantes racine, et pour chaque table liée à un draw soit ses enregistrements (32 octets par entrée), soit les emplacements préparés résolus. La liste devient `Live` à sa première table capturée, pour que ce que la capture résout tienne (`Live::begin` prend `ORDER` une fois par liste, `stage.rs:540`).
2. **Traduction**, par liste, lancée quand le titre appelle `Close` (`list.rs:894`) : tout `bind`, `input_buffers`, appels hôte et étapes différées. Jointe avant que `submit` planifie : `submit_cut` attend, ou exécute sur place, la traduction de chaque liste qu'on lui a donnée.

Traduire par liste à `Close` plutôt que par appel garde sans changement la règle d'écrivain unique de la liste hôte et les règles par thread des allocateurs et des vues de cible : un worker ouvre, enregistre et ferme une liste hôte.

**La décision dont dépend la conception** : la résolution des descripteurs peut-elle passer à la traduction ? La console lit la mémoire des descripteurs quand la carte exécute le draw, donc un titre doit garder vivants une table liée et ce qu'elle nomme jusque-là, et une traduction qui tourne avant la soumission lit les mêmes enregistrements. Mais la couche termine les vues plus tôt que la mémoire de la console (`slotfree`, déplacements de génération). **C'est vérifiable avant de rien construire** : dans un build de diagnostic, au `Close` du titre, résoudre à nouveau chaque entrée de table que les draws de la liste ont construite et comparer avec les mots construits au draw (le motif de `resolved_check`, `draw.rs:711`, et `repeat_checked`). Un compte qui reste à 0 sur une session signifie que la résolution peut être différée et que la capture reste de quelques écritures par appel ; un compte non nul nomme les enregistrements qui exigent une résolution à la capture, et alors l'essentiel de `stand` reste sur le thread du titre et le gain se réduit à l'émission des appels hôte et à la comptabilité des étapes.

Invariants à préserver : (i) chaque liste hôte fermée et ses étapes complètes avant `plan_card_order` ; (ii) la traduction d'une liste voit les appels du titre dans l'ordre, passes de la couche et coupes comprises ; (iii) aucune recherche de vue après la fin du `Live` de sa liste ; (iv) un seul thread par liste hôte entre ouverture et fermeture ; (v) les draws abandonnés faute de pipeline sont quand même signalés aux requêtes d'occlusion (`queried`, `draw.rs:6345`).

**Risques**, jugés élevés : usage de vues terminées (perte de périphérique ou image fausse) ; cadence, parce que la jonction à la soumission transforme un coût d'enregistrement étalé en une rafale sur des workers qui concurrencent les threads d'enregistrement du titre (les commentaires parlent de 8) ; compilations de pipelines lancées plus tard ; coupes déplacées.

Chemin par étapes, chacune avec un commutateur A/B : (0) le compteur de divergence ci-dessus ; (1) capture plus traduction à `Close` sur le même thread, sans concurrence, ce qui isole l'équivalence capture/relecture ; (2) le pool de workers.

Mesure : « ms/frame » et « ms preparing » de la ligne d'image ; temps Tracy par thread de `list: draw` et `draw: bind (pipeline, roots, tables)` sur le thread nommé `title: records lists` (`list.rs:906`), contre les nouveaux workers ; graphe de temps d'image du panneau F9 pour la cadence (1 % et 0,1 % les plus lents).

### 5.3.4 Sans changer le moment de la traduction

Le résidu par draw de 5.2.1 peut être réduit sur place :

- **Demandes de rafraîchissement des vues racine.** Le `Memo` d'une liste connaît déjà la copie ; un petit ensemble par état de (copie, adresse, longueur) demandé sous le `refresh_key` courant (`host.rs:11794`) éviterait le verrou `deferred` sur une répétition, comme `Seen` le fait pour les entrées de table. Invariant : l'ensemble est vidé quand `refresh_key` bouge (une copie du titre vide `refreshed`, `host.rs:11183-11190`) et à `tables_done`. Risque : un rafraîchissement manqué montre des constantes périmées ; faible si la clé est exactement celle d'`InputKey`.
- **Saut de la boucle d'étages.** Si aucun argument racine de l'étage n'a été posé depuis la dernière liaison (un bit sale levé par `set_table`, `set_view`, `set_constants`, `set_heaps`, `set_pipeline`) et que les comptes que `stand` teste n'ont pas bougé, le travail de l'étage est une répétition par construction. On ne sait pas combien de fois un titre dessine deux fois sans changement racine : le compter d'abord (diagnostic : draws dont `bind` n'a envoyé aucun appel hôte).
- **CBV racine mal alignée** : un remplissage de travail par (adresse, longueur) et clé de rafraîchissement au lieu d'un par draw. Invariant : les remplissages tournent à la soumission dans l'ordre des étapes, donc deux remplissages de la même plage sans copie du titre entre eux lisent les mêmes octets.

Risque moyen, pas de changement d'ordre. Mesure : Tracy `draw: bind (pipeline, roots, tables)`.

## 5.4 Regrouper les soumissions hôte

Pourquoi chaque séparation existe, d'après les commentaires aux sites :

| Séparation | Raison | Nécessaire |
|---|---|---|
| file de copie contre listes | une autre file ; ordonnées par `Signal` puis `Wait` (`host.rs:7204-7240`) | oui |
| liste de comparaison dans un appel à elle | « Promoted to COPY_DEST by an earlier list of the same call, a buffer it reads as a root SRV is in an invalid state (debug layer id 538), which removes the device on RDNA 2 » (`host.rs:9922-9925`) | oui |
| groupes aux écritures de fin de pipeline | « the fence is signalled behind it, and the write counts from there, not from the end of the flight » (`host.rs:9813-9815`, `9090-9097`) | oui, pour les attentes de valeur du titre |
| `sends_signal` | « the value is what every compute queue submission from here on goes behind » (`host.rs:9170-9174`) | oui tant que des soumissions de calcul existent |
| `card_before` : liste de synchronisation, puis copies de carte | les copies comptent sur des tampons qui commencent à l'état commun dans une liste à eux ; les deux sous `QUEUE_ORDER` (`host.rs:4035`) | en partie |
| `object_send`, `mips_send`, `texture_drain`, envoi de rapatriement : un appel chacun | seul « ahead of the lists » est énoncé | non |
| `Signal` de l'horloge de carte | diagnostic | non ; coupé par défaut depuis le changement e |

Propositions :

- **M1. Les envois anticipés en un seul appel.** Collecter les listes de `object_send`, `mips_send`, `texture_drain` et du petit envoi et émettre un seul `ExecuteCommandLists` avant `sends_signal`, au lieu de quatre au plus. Invariant : même file, même ordre relatif, toujours avant les listes du titre et toujours fermé par le signal unique que le calcul attend. Risque : dans un même appel, une liste ultérieure voit ce que les listes précédentes ont promu (le danger 538) ; l'envoi de rapatriement copie dans ses tampons sans transition enregistrée (`host.rs:6977-6983`), donc il s'appuie sur la promotion depuis l'état commun et devrait rester seul sauf à recevoir des barrières explicites. Risque moyen-faible. Mesure : la ligne de diagnostic `host queues per frame` (`queues.rs:396`) et le temps `between lists` avec `LARP_CARD_TIMES` (`cardzones.rs:703`).
- **M2. Sauter `sends_signal` quand la file de calcul n'a rien à ordonner derrière.** Non établi : exige une lecture de `compute_lists` (`host.rs:9302`) pour dire quand la valeur est inutilisée. Ouvert.
- **M3. Non proposé** : fusionner la liste de comparaison, les groupes de fin de pipeline ou la file de copie. Chacun a une raison énoncée.

Effet attendu : sur la file de la carte (moins de frontières), pas sur « ms preparing », dominé par les étapes avant les envois (non mesuré ici ; Tracy `submit: steps (copies, refreshes, fills)` contre `submit: execute and signal` le tranche).

Non étudié : exécuter en parallèle le `run_deferred` de plusieurs listes sous le verrou de soumission. C'est probablement l'essentiel de « ms preparing », et cette étude n'en a que le nom de zone.

## 5.5 Dédoublonnage d'état encore manquant

| État | Aujourd'hui | Proposition | Invariant |
|---|---|---|---|
| Topologie | `IASetPrimitiveTopology` à chaque appel (`draw.rs:2350-2365`) | sauter quand la valeur hôte égale la dernière envoyée | `set_again` (`draw.rs:2745`) la renvoie chaque fois que la liste hôte a perdu son état |
| Viewports, scissors, facteur de mélange, référence de stencil, bornes de profondeur | envoyés à chaque appel | comparer avec la valeur stockée | idem |
| Cibles de rendu | `set_targets` (`draw.rs:2582`) exécute toujours `targets_viewed` (`2609`) : un `CreateRenderTargetView` par cible, un `CreateDepthStencilView`, `OMSetRenderTargets`, et `targets_noted = None`, ce qui fait renoter chaque cible au draw suivant | sauter quand l'instantané enregistre (`target_views`, `depth_view`) et que la texture hôte de chaque cible sont ceux posés en dernier sur cette liste hôte | on compare les enregistrements, pas les handles : le titre peut réécrire un descripteur au même handle (`draw.rs:410-415`). `set_again` et une nouvelle liste hôte les reposent |
| Cast des bornes de profondeur | `cast::<ID3D12GraphicsCommandList1>()` à chaque appel (`draw.rs:7401`) | garder l'interface sur `HostList`, comme `list7` (`host.rs:2264`) | même objet |
| Cast du dispatch mesh | `cast::<ID3D12GraphicsCommandList6>()` à chaque draw mesh (`draw.rs:4932`) | idem | même objet |

Les chemins qui quittent la liste hôte sans l'état du titre finissent tous dans `set_again` : `replay` après une coupe (`draw.rs:2726`), `after_foreign` (`2739`), et `bind` quand `pass_state_left()` (`3117-3119`). Une comparaison à « dernier envoyé » est correcte exactement tant que cela reste vrai ; une passe de la couche qui changerait l'état fixe d'une liste du titre sans lever le drapeau de passe la casserait. Risque faible pour la topologie et les deux casts, faible à moyen pour les cibles (la texture hôte d'une texture du titre peut être refaite). Mesure : compter les appels d'abord (zone fine Tracy `list: targets`, `list.rs:2222` ; les setters sans zone demandent un compteur ; `TARGETS_NOTED` / `TARGETS_SKIPPED` existent en diagnostic, `draw.rs:3056`), puis les zones Tracy `list:` par image.

Déjà dédoublonnés : tas, signature racine, pipeline, arguments racine (`Sent`), tampons de sommets et d'index.

## 5.6 D3D12 moderne non utilisé, ou en partie

- **Tas d'envoi GPU** (GPU upload heaps). Utilisés là où `GPUUploadHeapSupported` (`host.rs:14344`) : morceaux de travail des listes (`host.rs:3100`), fenêtres sur la mémoire libre du titre (`shadow.rs:403`), tables de pas des descripteurs (`descriptor/host.rs:522`), répertoire de pages de la mémoire du titre (`memory.rs:241`). Non utilisés : tampons du titre en miroir, qui sont des tampons partagés lisibles par le CPU (`shadow.rs:4638`), et les arènes d'envoi (`staging.rs:191`, tas d'envoi plus une copie sur la file de copie) qui alimentent le tas fourni et les objets tampons. Passer les écritures du tas fourni dans un tampon d'envoi GPU supprimerait une liste, un signal et une attente sur la file de copie par soumission, mais la file de copie est aussi ce qui ordonne ces octets par rapport aux soumissions en vol (`host.rs:6776-6778`) ; que des écritures directes gardent cet ordre n'a pas été établi. Ouvert, risque élevé. Mesure : ligne de débogage `the copy queue per frame` (`host.rs:567`).
- **Barrières améliorées** : exigées au démarrage (`host.rs:2230-2250`), utilisées pour les textures (`barriers.rs:1054`). Le `ResourceBarrier` classique reste pour les barrières non texture du titre (`list.rs:1048`) et les textures propres de la couche. Rien à gagner côté CPU.
- **`ID3D12GraphicsCommandList8/9/10`** : non utilisés. 8 ajoute les références de stencil avant/arrière, 9 le biais de profondeur dynamique et la valeur de coupure de bande, 10 les work graphs (`SetProgram`, `DispatchGraph`). Aucun ne retire de travail à un draw. Le biais de profondeur dynamique pourrait fusionner des pipelines hôte qui ne diffèrent que par le biais : c'est un nombre de pipelines, pas un coût de soumission. Non proposé.
- **Indexation directe des tas** : chaque signature racine hôte pose déjà `CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED` et `SAMPLER_HEAP_DIRECTLY_INDEXED` (`pipeline/host.rs:1270-1271`).
- **`CreateCommandList1`** est utilisé (`allocators.rs:246`) ; les allocateurs sont par thread et par image, remis à zéro au plus une fois par image.
- **Bundles** : non applicables. Un bundle ne peut changer ni cibles de rendu, ni viewports, ni scissors, ni tas de descripteurs, ne peut contenir ni barrières, ni copies, ni effacements, et hérite des tas de l'appelant. Le titre réenregistre chaque liste à chaque image, donc il n'y a rien d'enregistré une fois à rejouer ; le coût de chaque draw ici est de résoudre ce qu'il lit (tables, copies hôte, demandes de rafraîchissement liées au `deferred` de la liste qui s'exécute), ce qu'un bundle ne saute pas. Le seul coût qu'un bundle épargne est celui d'enregistrement du pilote hôte, et un `Draw*` par draw répété est déjà le plancher.
- **`ExecuteIndirect` avec compte** est utilisé pour les exécutions indirectes propres du titre (`draw.rs:6720`). Regrouper des draws séparés du titre en multi-draw exigerait qu'ils partagent pipeline et arguments racine ; ce n'est pas le cas d'après 5.2.1.

## 5.7 Classement

1. **Section 5.3.4** (couper ce que `bind` répète à chaque draw). Même ordre, un commutateur par morceau, risque moyen. Plus grosse économie par draw qui ne déplace pas de travail entre threads.
2. **Section 5.3.3** (traduction à `Close` sur des workers), après que le compteur de divergence a dit si la résolution peut être déplacée. La seule proposition qui retire du coût aux threads du titre ; risque élevé (vues terminées, cadence).
3. **Section 5.5 plus M1** (comparaisons d'état, casts mis en cache, un appel pour les envois anticipés). Petit, indépendant, risque faible à moyen-faible.

Aucune de ces propositions n'est implémentée. Leur intérêt dépend d'une condition non vérifiée : que le CPU limite l'image une fois la carte allégée ([02-modele-de-performance.md](02-modele-de-performance.md), section 2.1).
