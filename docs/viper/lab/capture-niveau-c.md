# Capture et rejeu de niveau C : preuve de concept

Ce document décrit la preuve de concept du niveau C de [recherche-capture-rejeu.md](recherche-capture-rejeu.md) : enregistrer les opérations que VIper reçoit du titre avant toute traduction, pour les rejouer sur plusieurs versions de VIper et mesurer la couche elle-même. Il couvre aussi la mesure à blanc que l'agent du propriétaire doit lancer, et le protocole du niveau B.

Branche `viper/autolab-capture-c`. Code : `crates/viper-trace` (portable), `crates/larp-gpu/src/tracecount.rs` et une ligne par point d'entrée (Windows), `scripts/capture/` (non testés).

**Règle des données.** Aucune capture, aucune page, aucun shader du titre ne quitte le PC du propriétaire ni n'entre dans le dépôt. La crate ne lit que des traces synthétiques. Le comptage à blanc ne journalise que des sommes. Les scripts du niveau B écrivent leurs captures hors de tout dépôt git et ne sortent que des empreintes de programmes et des nombres.

**Étiquettes**, comme dans les documents de recherche : **[code]** lu dans le dépôt ; **[D]** déduit ; **[NV]** non vérifié ; **[Mac]** mesuré sur le Mac, sur traces synthétiques. Les coûts sont en jours-agent et sont **toujours des estimations**.

## 1. Ce que contient la preuve de concept

| Partie | Où | Ce qu'elle fait |
|---|---|---|
| Modèle d'événements | `viper-trace/src/event.rs` | Ce que reçoit VIper, en un ordre global, avec thread et file |
| Format binaire | `format.rs` | Enregistrements préfixés par leur longueur, pages dédupliquées par contenu, lecteur strict |
| Dépendances | `deps.rs` | Ordre par thread, objets, mémoire (RAW, WAR, WAW par plage), fences, files ; horloges vectorielles |
| Validation | `validate.rs` | Durées de vie, listes, fences, attentes jamais signalées, écritures hors mémoire connue, courses |
| Découpage | `trim.rs` | Une fenêtre d'images et l'état dont elle part |
| Rejeu | `replay.rs` | Modes série, relais et parallèle |
| Couche factice | `mock.rs` | Applique les événements, vérifie chaque dépendance, laisse une empreinte par travail |
| Titre synthétique | `synth.rs`, `rng.rs` | Traces représentatives à partir d'une graine |
| Propriétés | `tests/properties.rs`, `tests/corruptions.rs` | 34 tests, 20 à 200 graines chacun |
| Comptage à blanc | `larp-gpu/src/tracecount.rs` | `LARP_TRACE_DRYRUN=1` ou `hash` : événements et octets par image |
| Marqueurs | `larp-gpu/src/host.rs`, `markers_on` | `LARP_MARKERS=1` : un marqueur nommant les programmes avant chaque draw et dispatch |
| Niveau B | `scripts/capture/` | PIX et RenderDoc, non testés |

La crate n'ajoute aucune dépendance : seulement `blake3`, déjà dans le projet. Pas de `proptest` : les propriétés tournent sur un générateur SplitMix64 maison, graine par graine. Pas de `zstd` : la compression attend la décision que permettra la mesure à blanc.

## 2. Le modèle d'événements

Un événement porte un numéro d'ordre global (`seq`, pris à un compteur commun à tous les threads), le thread qui a fait l'appel, et une opération. La file est un argument de l'opération quand elle en a une (`Execute`, `Signal`, `Wait`, `Present`).

| Classe | Opérations | Correspondance dans VIper [code] |
|---|---|---|
| Carte mémoire | `Map`, `Unmap` | `XMemVirtualAlloc`, `XMemMapPhysicalPages` (`larp-hle`, `xmem.rs`) |
| Mémoire écrite par le titre | `MemoryWrite { address, pages }` : pages entières, nommées dans le magasin | journal write-watch (`G/watch.rs`) |
| Descripteurs | `DescriptorWrite { address, record }` : les 32 octets écrits | `create_*` de `G/descriptor.rs`, qui écrivent un enregistrement RDNA 2 dans la mémoire du titre |
| Objets | `CreateQueue`, `CreateFence`, `CreateList`, `CreateResource`, `CreatePipeline`, `Destroy` | vtable du périphérique, `release` |
| Enregistrement | `Reset`, `Record { list, command }`, `Close` | méthodes de liste (`G/list.rs:2670-2789`) |
| Soumission | `Execute { queue, lists }` | `execute`, `execute_x` (`G/queue.rs`) |
| Synchronisation | `Signal`, `Wait` (d'une file), `CpuSignal`, `CpuWait` | `signal`, `wait` ; `completed`, `set_event_on_completion` (`G/fence.rs`) |
| Présentation | `Present` | `present` (`G/queue.rs`) |
| Détours | `Hook { kind, address, len, args }` | `apps/larp/src/heap_events.rs` et les autres tables de détours |

`CpuWait { fence, value }` dit que le titre a appris que la fence avait atteint `value` : lecture de sa valeur, ou attente d'un événement posé à sa complétion. Le rejeu l'interprète comme « attendre que la fence atteigne la valeur lue ».

Les commandes enregistrées forment un vocabulaire réduit, choisi pour couvrir les cas de dépendance :

| Commande | Ce qu'elle lit ou écrit, et quand |
|---|---|
| `SetPipeline` | nomme un objet |
| `SetTable { address, len }` | lit les descripteurs **à l'enregistrement**, comme VIper qui résout les tables quand il enregistre le draw |
| `SetConstants` | rien en mémoire |
| `SetView { address, len }` | lu par le GPU **à l'exécution** |
| `Draw`, `Dispatch` | travail GPU, lit l'état lié |
| `CopyMemory { dst, src, len }` | lit `src`, écrit `dst`, à l'exécution |
| `Barrier { resources }` | nomme des objets |
| `WriteValue { address }` | écrit 8 octets à l'exécution (écriture de fin de pipeline) |

Un enregistreur réel aura un schéma par méthode, pour la soixantaine de méthodes de liste et la centaine de points d'entrée. Le modèle de la preuve de concept en garde la structure : objet visé, objets nommés, plages lues ou écrites, et le moment où elles le sont.

## 3. Le format

Un fichier commence par `VPTRACE\0`, une version (u16) et la taille de page (u32, puissance de deux). Viennent ensuite des enregistrements : une longueur (u32), puis un corps qui commence par un octet d'étiquette. Les entiers du corps sont en LEB128.

- **Événement.** L'écart au prochain numéro attendu, puis le thread, puis les champs de l'opération. L'écart est positif ou nul : l'ordre est strictement croissant par construction.
- **Page.** L'empreinte BLAKE3 puis les octets. Une page n'est écrite qu'une fois, avant le premier événement qui la nomme ; les événements la nomment par son rang. C'est le magasin dédupliqué par contenu de la recherche, ici dans le même fichier.
- **Fin.** Le nombre d'événements et de pages.

Le lecteur refuse :

- un en-tête, une version ou une taille de page inconnus ;
- une étiquette inconnue, un genre de file inconnu ;
- un entier LEB128 trop long ou non canonique ;
- un enregistrement tronqué ou suivi d'octets non lus ;
- un compte plus grand que les octets restants ;
- une page dont l'empreinte est fausse ou déjà vue ;
- une page nommée avant d'être stockée ;
- une fin absente, ou des octets après elle, ou des comptes faux.

Deux propriétés le vérifient. Tout fichier coupé avant sa fin est refusé. Un fichier altéré au hasard (1 à 3 bits) est soit refusé, soit relu en une trace qui se réécrit à l'identique : le lecteur n'accepte que des formes canoniques.

Ordres de grandeur sur une trace synthétique de 8 images, 4 threads d'enregistrement et 20 draws par liste [Mac] :

| Mesure | Valeur |
|---|---|
| Événements | 1 671, dont 1 364 appels d'enregistrement |
| Taille moyenne d'un appel d'enregistrement | 15,6 octets |
| Taille moyenne d'une écriture de descripteur | 44 octets |
| Pages écrites puis stockées | 49 écrites, 31 stockées après déduplication |

Ces tailles sous-estiment celles du jeu : les identifiants et adresses synthétiques sont petits, alors que les pointeurs réels prennent 6 octets en LEB128 [D].

## 4. Les dépendances

`Deps::build` rend, pour chaque événement, la liste des événements antérieurs qu'il doit attendre, et une horloge vectorielle. Toutes les arêtes vont d'un événement antérieur vers un postérieur dans l'ordre global : le mode série les respecte toujours.

**Règles.**

1. **Ordre de programme** : l'événement précédent du même thread.
2. **Objets** : un appel qui change un objet l'écrit, un appel qui le nomme le lit. Changent un objet : enregistrer dans une liste, la remettre à zéro, la fermer, soumettre sur une file, signaler une fence, créer, détruire. Lecture après écriture, écriture après lecture et écriture après écriture donnent les arêtes. Ainsi, enregistrer une liste précède sa soumission, et la remise à zéro attend la soumission.
3. **Mémoire** : les mêmes règles par plage d'adresses. Une carte de segments découpe l'espace au fil des accès ; chaque segment garde son dernier écrivain et le dernier lecteur de chaque thread. Une soumission porte les accès GPU des commandes de ses listes : vues lues, sources et destinations des copies, écritures de valeur.
4. **Fences et files.** Le constructeur exécute les files dans l'ordre global comme VIper : ce qui suit l'attente d'une valeur non atteinte reste retenu. Chaque travail exécuté reçoit une horloge sur les threads **et sur les files**. Côté threads, le dernier événement sans lequel il ne pouvait pas s'exécuter ; côté files, le dernier travail exécuté avant lui sur chaque file. Une attente du titre sur le CPU attend l'horloge du signal qui a atteint sa valeur, thread par thread. Une attente de file dont la valeur était déjà atteinte à l'appel attend la même chose, ce qui garde au rejeu les files retenues de l'enregistrement.

La composante par file s'est révélée nécessaire en construisant la preuve. Deux soumissions sur deux files ne s'ordonnent pas par leurs appels. Dans le titre synthétique, la file directe attend la file de copie, et la soumission de copie est appelée après la soumission directe qui la lit ; c'est pourtant la copie qui s'exécute d'abord. Seule une horloge qui compte les files le voit.

**Ce que vérifient les tests.**

- Un oracle naïf compare tous les couples d'événements aux accès en conflit : chacun est ordonné par les horloges. 30 graines.
- Aucune arête ne remonte le temps.
- Aucune attente ne reste insatisfaite dans les traces générées.

## 5. La validation

`validate` rend la liste des problèmes, chacun rattaché à son événement :

| Problème | Ce qu'il dit |
|---|---|
| `SeqNotIncreasing` | ordre global non strictement croissant |
| `MissingPage`, `Misaligned` | page absente du magasin, écriture de pages non alignée |
| `CreatedTwice`, `Unknown`, `UsedAfterDestroy`, `WrongKind` | durées de vie et genres des objets ; un identifiant peut resservir après destruction, comme une adresse |
| `ListNotRecording`, `ListNotClosed`, `ListKindMismatch` | une liste enregistrée fermée, soumise ouverte, ou soumise à une file d'un autre genre |
| `FenceNotMonotonic` | une fence signalée à une valeur qui ne dépasse pas la précédente |
| `WaitedAhead` | le titre a lu une valeur qu'aucun signal antérieur n'avait atteinte : enregistrement incohérent (voir 9.4) |
| `WaitNeverSignalled` | une file attend une valeur que rien n'atteint dans la trace |
| `WriteOutsideMemory`, `MapOverlap`, `UnmapUnknown` | écriture (CPU ou GPU) hors d'une plage projetée, projection en double, retrait inconnu |
| `Race` | un accès en conflit avec le travail d'une soumission, sans que rien ne les ordonne dans tous les rejeux |

Une course se juge par les horloges. Un accès du CPU qui touche ce qu'une soumission antérieure lit ou écrit doit voir, dans son horloge, la composante de la file de cette soumission au moins à son rang. Deux soumissions de files différentes en conflit doivent être ordonnées dans un sens ou dans l'autre. Les courses sont des courses du titre : le rejeu les tranche autrement que le jeu. Elles sont signalées, pas corrigées.

Seize corruptions injectées dans 40 traces valides sont toutes nommées par le problème attendu. Trois petites traces écrites à la main isolent la détection des courses : une écriture sous une soumission retenue, la même après une attente du CPU, deux files avec et sans fence entre elles. Enfin, la validation a été éprouvée sur 200 traces dont on a retiré toutes les attentes du titre sur le CPU. Une partie est refusée pour course ; toutes celles qu'elle accepte rejouent à l'identique dans tous les modes. Sur ce que la couche factice peut montrer, la validation ne laisse donc passer aucune course réelle.

## 6. Le découpage d'une fenêtre d'images

`trim(trace, a..=b)` garde les images `a` à `b`. Une image se termine par sa présentation. L'état de départ est celui de la couche factice après les événements antérieurs, ce qu'un enregistreur lirait à l'ouverture de sa fenêtre. Un prologue sur un thread réservé (0) le recrée :

- les plages projetées ;
- toutes les pages non nulles, celles que le GPU a écrites comprises, une écriture par suite de pages contiguës ;
- les objets vivants, tels qu'ils ont été créés, chaque fence à la valeur atteinte ;
- le contenu des listes que la fenêtre utilise avant de les remettre à zéro.

Les files doivent être inactives à l'ouverture, comme le fait GFXReconstruct (`TrimError::Busy` sinon).

Propriétés vérifiées sur 200 fenêtres tirées au hasard :

- la trace découpée est valide ;
- elle se rejoue sans violation dans les trois modes ;
- chaque travail de la fenêtre laisse **la même empreinte** que dans le rejeu complet ;
- découper toutes les images rend la trace d'origine.

Limites :

- une liste enregistrée avant la fenêtre est réenregistrée après l'instantané de la mémoire ; ses tables lisent donc les descripteurs du moment de l'ouverture, pas ceux de l'enregistrement d'origine ;
- l'état que VIper tire des détours (textures annoncées, tas alimentés) n'est pas reconstruit ;
- les cibles de rendu et historiques qui n'existent que sur l'hôte ne sont pas modélisés : la recherche prévoit une remise à zéro et un pré-roulement.

## 7. Le rejeu : trois modes

| Mode | Fonctionnement | Ce qu'il garde |
|---|---|---|
| Série | un thread, l'ordre global | la référence |
| Relais | un thread par thread enregistré, un témoin passé dans l'ordre global | l'identité des threads (caches `thread_local!` de la couche), toujours un événement à la fois |
| Parallèle | chaque thread rejoue ses événements dans son ordre et n'attend que ses arêtes | le parallélisme de l'enregistrement |

Le rejeu appelle un `Backend`. La couche factice (`mock.rs`) en est un :

- Elle garde la mémoire du titre par pages, les objets vivants, les listes, les fences et les files. Une file retient ce qui suit une attente non atteinte, comme VIper.
- Elle exécute les listes d'une soumission quand la file y arrive.
- Chaque draw, dispatch, copie, écriture de valeur et détour laisse une **empreinte** BLAKE3 de ce qu'il lit : programme, tables lues à l'enregistrement, constantes, contenu des vues lu à l'exécution.
- À chaque événement, elle vérifie que toutes ses dépendances sont déjà appliquées.
- Elle vérifie aussi, indépendamment du graphe, qu'aucun événement n'arrive dans un état impossible : liste enregistrée une fois fermée, objet nommé après sa destruction, fence attendue au-delà de sa valeur, file bloquée à la fin.

Une empreinte par image se déduit des empreintes de ses travaux, comme la validation par empreinte d'image de la recherche. `first_divergence` désigne le premier travail dont l'empreinte diffère : le premier draw qui diverge.

Propriétés vérifiées sur 200 graines :

- aucun mode ne viole une dépendance ni un état ;
- les trois modes donnent les mêmes empreintes de travaux et d'images ;
- le mode parallèle change effectivement l'ordre d'application (plus d'un quart des graines ; la couche factice cède parfois son thread pour varier les entrelacements) ;
- une page changée dans la trace fait diverger un travail qui la lit, après l'écriture et jamais avant.

Sur la trace synthétique de la section 3, le chemin critique du graphe compte 417 événements sur 1 671 [Mac]. C'est une borne du gain du mode parallèle sur ce titre synthétique, rien de plus.

## 8. Ce que la preuve établit, et ce qu'elle n'établit pas

**Établi, sur traces synthétiques :**

- un modèle et un format suffisent à décrire plusieurs threads d'enregistrement, deux files directes et une de copie, des fences attendues avant d'être signalées, le renouvellement des ressources, la mémoire projetée et retirée, les descripteurs comme mémoire et les détours ;
- le format se relit à l'identique, et le lecteur strict refuse ce qu'il n'a pas écrit ;
- les règles de dépendance ordonnent tout couple en conflit, et le mode parallèle qu'elles permettent donne les mêmes résultats que le mode série ;
- la validation détecte les seize corruptions visées et les courses que la couche factice peut révéler ;
- le découpage garde une fenêtre valide et fidèle.

**Non établi :**

- rien n'a touché le flux réel de VIper : ni enregistreur, ni rejoueur contre la vraie couche, ni schéma d'arguments par méthode ;
- la couche factice n'est pas VIper : pas de traduction, GPU instantané, aucun des non-déterminismes de la section 9.5 ;
- la faisabilité en taille : c'est l'objet de la mesure à blanc (section 10) ;
- le comptage à blanc n'a jamais tourné : il est seulement compilé pour Windows ;
- les scripts du niveau B n'ont jamais tourné.

## 9. Les difficultés

### 9.1 Pointeurs

- Les arguments pointés (tableaux de barrières, vues, rectangles, descriptions) se copient en profondeur selon un schéma par méthode. Un pointeur vers la mémoire du titre garde sa valeur ; un pointeur vers des données propres à l'appel se reloge dans une arène au rejeu [D].
- `allocate_upload` (`G/list.rs`) rend au titre un bloc **du tas de VIper**, que le titre remplit et que le GPU lit par des vues racine [code]. Ce bloc n'est pas de la mémoire du titre : le journal write-watch ne le voit pas. L'enregistreur doit en copier le contenu à la fermeture ou à la soumission de la liste, et le rejoueur le recréer à la même place relative. Le comptage à blanc compte ces octets avec la liste.
- Les valeurs rendues que le titre réutilise (`gpu_address`, le pointeur d'`allocate_upload`, `check_feature_support`) se comparent à l'enregistrement. Un pointeur rendu au titre ne peut pas différer au rejeu sans traduction : il faut imposer les mêmes adresses [D].

### 9.2 Adresses GPU

L'adresse GPU du titre est son adresse CPU [code]. Le rejoueur réserve donc chaque plage de la carte mémoire à la même base avant de créer le périphérique : `VirtualAlloc2` avec espaces réservés [D]. Les ressources que VIper crée pour le titre (`create_committed`) portent des adresses que le titre recopie dans ses descripteurs ; il faut un point d'entrée qui impose une adresse [D, à écrire dans `G/resource.rs`]. Une collision avec une DLL du rejoueur ou du pilote doit être détectée et signalée [NV].

### 9.3 Mappings persistants et mémoire

- Le journal de `G/watch.rs` ne connaît que les plages que VIper interroge pour ses copies hôte, c'est-à-dire ce que la version courante lit [code]. Un enregistreur indépendant de la version doit interroger toutes les réservations visibles du GPU. Le comptage à blanc, lui, lit le journal tel qu'il est : c'est une **borne basse** de la mémoire à enregistrer.
- Les vues de pages physiques ne sont pas surveillées par write-watch mais gardées en lecture seule ; le journal les rapporte par blocs de 64 Kio [code].
- VIper écrit lui-même dans la mémoire du titre ce que les shaders y ont écrit (`our_write`). Le journal peut le rapporter comme écrit [NV] ; une trace n'en a pas besoin. Le comptage à blanc donne ces octets à part, pour borner l'erreur.
- **Les fences se lisent en mémoire.** Le titre lit la valeur d'une fence directement à son adresse GPU, et attend la fin d'une image en tournant sur `Sleep(0)` [code : `G/fence.rs`, `G/framewaits.rs`]. Aucun appel ne le dit à la couche. Pour ces lectures, `CpuWait` n'a pas d'événement source. Deux voies [D] : relever la valeur de chaque fence à chaque appel d'un thread (coûteux), ou détourner les boucles d'attente du titre, dont `framewaits::title_sleep` voit déjà les appels à `Sleep`.
- Les écritures du système dans la mémoire du titre (lectures de fichiers, DirectStorage) passent par `kernel_write_begins` et `kernel_wrote` [code]. Que write-watch les rapporte n'est pas vérifié [NV] ; sinon, il faut les enregistrer comme écritures à ces deux points.

### 9.4 Concurrence

- **Où prendre le numéro d'ordre.** Un appel qui produit un effet (signal) prend son numéro avant de l'effectuer. Un appel qui l'observe (lecture de fence) prend le sien après avoir observé. Sinon, une lecture peut précéder dans l'ordre global le signal qu'elle a vu ; la validation le signale par `WaitedAhead` [D].
- Le compteur global et l'écriture des blocs se contendent entre threads. Il faut des tampons par thread, fusionnés par numéro [D].
- Les caches par thread de la couche (`thread_local!`, `G/draw.rs:6838-6847`) justifient le mode relais [code].

### 9.5 Non-déterminisme de VIper

Sources [code] :

- pipelines hôte faits au premier draw, et draws sautés pendant ce temps ;
- défauts de pages relus une image plus tard (`G/memory.rs`) ;
- soumissions anticipées, relais de recopie ;
- upscalers et génération d'images.

Le rejeu réel aura besoin d'un mode déterministe de la couche : attendre les pipelines, rejouer la liste des pages fautives, couper l'anticipation pour valider. La couche factice est déterministe par construction ; elle ne prouve rien sur ce point. La validation entre versions doit commencer par un contrôle A/A : deux rejeux de la même version donnent les mêmes empreintes d'image.

## 10. La mesure à blanc que l'agent du propriétaire doit lancer

**Ce qui est compté.** `LARP_TRACE_DRYRUN=1` fait compter à chaque point d'entrée un événement et les octets de son enregistrement : un en-tête de 8 octets, l'objet visé, puis les arguments à leur taille brute et ce qu'ils désignent. C'est une borne haute : le format en LEB128 est plus court, à peu près de moitié sur la trace synthétique [Mac, D]. Points d'entrée comptés :

- les méthodes de liste ;
- les soumissions, signaux et attentes des files, la présentation ;
- `completed`, avec les sondages qui n'ont rien appris fusionnés comme le ferait la trace, et `set_event_on_completion` ;
- les créations et libérations de files, listes, allocateurs, ressources, tas, tas de descripteurs, pipelines, signatures, requêtes ;
- `map`, `unmap` et `gpu_address` des ressources ;
- les écritures et copies de descripteurs ;
- `XMemVirtualAlloc`, `XMemAllocatePhysicalPages`, `XMemFreePhysicalPages`, `XMemMapPhysicalPages` ;
- les détours de `heap_events.rs`.

La mémoire vient du journal write-watch : pages de 64 Kio et morceaux de 4 Kio trouvés écrits, à chaque interrogation. `LARP_TRACE_DRYRUN=hash` lit en plus chaque morceau trouvé (par le noyau) et compte les octets nouveaux pour un magasin dédupliqué par contenu ; ce mode ralentit l'image. Éteint, chaque point d'entrée coûte une lecture atomique relâchée.

**Non compté :**

- les signaux de fence par le CPU : la fonction sert aussi en interne ;
- le contenu des pipelines : les shaders sont dédupliqués par empreinte, et créés surtout au chargement ;
- les détours hors de `heap_events.rs` ;
- l'instantané d'ouverture de fenêtre.

Les projections dispersées comptent par suites de pages.

**Protocole.**

1. Construire la branche en release (`cargo build --release -p larp`) et empaqueter comme d'habitude.
2. Cache de shaders chaud, et les réglages mêmes de la référence de la campagne 15, FSR compris tel qu'il y est réglé (génération d'images coupée) : le volume de la trace dépend du rendu, il se mesure donc dans les conditions de la référence.
3. Trois manches avec `LARP_TRACE_DRYRUN=1` sur le trajet habituel, 3 minutes dans le monde chacune.
4. Une manche avec `LARP_TRACE_DRYRUN=hash`.
5. Une manche sans la variable, pour vérifier que le temps d'image ne bouge pas quand le compteur est éteint (A/A contre la branche de base).
6. Relever dans `logs\play.log` les lignes `trace dry run (LARP_TRACE_DRYRUN) per frame over N frames: …`, toutes les 5 secondes. Chacune donne, par image, le nombre et les kilo-octets de chaque genre d'événement ; les pages de 64 Kio et morceaux de 4 Kio trouvés écrits, avec leurs mégaoctets ; en mode `hash`, les octets nouveaux après déduplication ; les octets écrits par la couche elle-même ; les sondages fusionnés ; le total moyen et la plus grande image ; le cumul depuis le départ.
7. Ne rapporter que ces nombres, et l'empreinte du commit et du paquet.

**Lecture du résultat (estimations).** Le débit disque d'un enregistrement vaut les mégaoctets par image fois les images par seconde. Ordres de grandeur :

- au-dessous de 2 Mo par image d'événements et de 20 Mo par image de mémoire après déduplication, une fenêtre de 10 à 30 secondes tient sur un NVMe et dans les 16 Go de la machine : l'enregistreur complet est praticable ;
- au-dessus de 100 Mo par image, il faut d'abord réduire la mémoire : n'enregistrer que les plages consommées, compresser, ou raccourcir la fenêtre à quelques images.

La recherche estimait environ 1 Mo d'appels par image avant compression ; la mémoire était l'inconnue.

## 11. Niveau B : protocole

Le niveau B emprunte des outils existants pour une image traduite, sans le titre.

**Le hachage du programme dans le flux hôte.**

- Les pipelines hôte s'appellent déjà par leurs programmes : `[vertex <hash>, pixel <hash>]`, les 16 chiffres hexadécimaux qu'utilise `shaders/replace` [code : `G/pipeline.rs`, `G/pipeline/host.rs`].
- `LARP_NAME_OBJECTS=1` donne déjà ce nom aux objets hôte [code].
- Il manquait un marqueur par draw hors du mode DRED. `LARP_MARKERS=1` (ajouté ici, builds sans `diagnostics`) pose avant chaque draw et dispatch du titre un `SetMarker` de texte `<genre> [<étage> <hash>, …]`. Le genre vaut `draw`, `indexed`, `dispatch`, `mesh` ou `indirect`. C'est le chemin de `note_program`, qui ne servait qu'avec `LARP_D3D12_DRED`.
- Le build `diagnostics` n'émet ses notes qu'avec DRED ; laissé tel quel.

**Capture déclenchée par programme.** Ce n'est pas fait. Il faudrait obtenir `PIXBeginCapture` et `PIXEndCapture` dans `WinPixGpuCapturer.dll` (`GetProcAddress`), derrière une variable du genre `LARP_PIX_FRAME=<n>` lue dans `G/pix.rs`, et les appeler autour de la présentation numéro `n`. Environ 0,5 jour-agent (estimé).

**PIX** (`scripts/capture/Capture-PixFrame.ps1`, non testé) :

1. Lancer le paquet release avec `LARP_PIX=1` et `LARP_MARKERS=1`, cache chaud, génération d'images, upscalers et superpositions coupés.
2. Au point du trajet, attacher PIX à `larp.exe` (GPU Capture), prendre une image et l'enregistrer comme `frame.wpix` dans un dossier hors dépôt ; le script attend ce fichier.
3. `pixtool open-capture frame.wpix --enable-recreate-at-gpuva save-event-list events-N.csv --counters=*`, N fois.
4. `pix_events.py` impute à chaque programme le temps du premier événement chronométré après son marqueur et prend la médiane sur les rejeux. Il écrit `programs.csv` : programmes, nombre d'événements, médiane, minimum et maximum en microsecondes.
5. Contrôles :
   - deux rejeux doivent donner des temps voisins ;
   - le classement doit ressembler à celui de `LARP_CARD_TIMES=1` en jeu ;
   - l'export `export-to-cpp` reste possible pour un rejeu sans VIper.

**RenderDoc** (`scripts/capture/renderdoc_programs.py`, non testé) :

1. Lancer `bin\larp.exe` depuis qrenderdoc (Launch Application) ou `renderdoccmd capture`, avec les mêmes variables sauf `LARP_PIX`, et capturer une image.
2. Lancer le script dans le Python de RenderDoc. Il ouvre la capture et rattache chaque draw au marqueur qui le précède. Il lit `EventGPUDuration` sur plusieurs rejeux et somme par programme.
3. Pour chaque fichier `<hash>.<étage>.dxil` donné, le script remplace le shader du programme : `BuildTargetShader` en DXIL, `ReplaceResource`, nouvelle mesure, `RemoveReplacement`. Il écrit une ligne par variante.

**Non vérifié [NV]** :

- les noms de colonnes des CSV de `pixtool` : le script cherche `Name` et une colonne contenant « duration » ; seul `pix_events.py` a tourné, une fois, sur un CSV inventé ;
- la prise en charge du runtime Agility de `larp.exe` par PIX et RenderDoc ;
- RecreateAtGpuva sur le pilote de la RX 6700 XT ;
- la commande d'attache de `pixtool` ;
- le comportement de télémétrie de PIX, à vérifier avant d'ouvrir une capture du titre (section 5 de la recherche).

## 12. De la preuve de concept à l'enregistreur complet

Les étapes reprennent celles de la recherche (section 4.3), corrigées de ce que la preuve a déjà fait. Toutes les durées sont des **estimations**.

| Étape | Contenu | Jours-agent (estimé) | Validation |
|---|---|---|---|
| C0 | Mesure à blanc : code fait ici ; reste la campagne sur le PC et sa lecture | 0,5 | PC |
| C1, reste | Manifeste (`manifest.json` : commit, clé du traducteur, empreinte de l'exécutable, adaptateur, variables `LARP_*`, carte mémoire, fenêtre) ; compression par bloc si la mesure l'exige (`zstd`, nouvelle dépendance à décider) ; magasin de pages séparé, en ajout seul, tolérant une fin tronquée, partagé entre captures ; `viper-trace` est déjà dans le job portable de la CI | 2 à 3 | Mac, CI |
| C2 | Enregistreur : schéma d'arguments de chaque point d'entrée, tampons par thread, numéro pris du bon côté (9.4), abonnement au journal étendu à toutes les réservations visibles du GPU, blocs d'`allocate_upload`, lectures de fences en mémoire (9.3), détours, carte mémoire, journal de création toujours actif, instantané à l'ouverture | 12 à 20 | CI, PC |
| C3 | Rejoueur série et relais contre `larp-gpu` : réservation aux mêmes adresses, adresses imposées des ressources, arène des arguments, fences, mode déterministe de la couche, test de bout en bout sur WARP en CI avec un titre de synthèse | 10 à 18 | CI WARP, PC |
| C4 | Validation : empreintes d'images présentées, premier draw qui diverge (mécanique de `passrec`), rapports agrégés | 3 à 5 | Mac, PC |
| C5 | Rejeu parallèle contre la vraie couche (le graphe de `deps.rs` sert tel quel), rejeu cadencé, charge CPU de remplacement | 4 à 8 | PC |
| | **Total restant** | **31 à 54** | |

La recherche estimait le niveau C entier à 36 à 62 jours-agent. La preuve en retire surtout le risque de C1 : format, dépendances, ordonnanceur et titre synthétique existent et sont testés.

## 13. Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | En attente de validation sur la RX 6700 XT |
|---|---|---|---|---|---|
| `viper-trace` : modèle, format, lecteur strict | oui | oui (34 tests, 20 à 200 graines) | oui (`cargo check` sur la cible Windows) | oui : job `portable`, passage archived (`a1be5eb`) vert | sans objet |
| `viper-trace` : dépendances, validation, découpage | oui | oui | oui | oui : job `portable`, passage archived (`a1be5eb`) vert | sans objet |
| `viper-trace` : rejeu série, relais, parallèle, couche factice | oui | oui | oui | oui : job `portable`, passage archived (`a1be5eb`) vert | sans objet |
| Titre synthétique | oui | oui | oui | oui : job `portable`, passage archived (`a1be5eb`) vert | sans objet |
| `LARP_TRACE_DRYRUN` (`tracecount.rs`, points d'entrée) | oui | non (`larp-gpu` ne tourne pas sur Mac) | oui (vérification de types, release et `diagnostics`, compilateurs C factices) | compilé par les jobs `windows` et `diag` (`a1be5eb`, vert) ; aucun test ne l'exécute | oui : la mesure de la section 10 |
| `LARP_MARKERS` | oui | non | oui | compilé par les jobs `windows` et `diag` (`a1be5eb`, vert) ; aucun test ne l'exécute | oui |
| Scripts du niveau B | écrits | non (`pix_events.py` sur un CSV inventé seulement) | sans objet | non | oui |
| Enregistreur et rejoueur réels | non | non | non | non | non |

Vérifications faites pour ce document :

- `cargo test -p viper-trace` : 34 tests, environ 4 secondes ;
- `cargo clippy -p viper-trace --tests` : sans avertissement ;
- `cargo check -p larp -p viper-trace --tests --target x86_64-pc-windows-msvc`, et `-p larp --features diagnostics`, avec les compilateurs C factices ;
- `clippy` sur la cible Windows : aucun nouvel avertissement dans les lignes ajoutées.
