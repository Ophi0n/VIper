# Recherche : capture et rejeu de charges réelles (niveaux A, B et C)

Document de recherche pour le laboratoire de VIper, objectif O4 de l'[audit](audit.md) : capturer une fois une charge de travail réelle sur le PC du propriétaire, puis la rejouer des centaines de fois sans jouer. Trois niveaux sont visés. **A** : un shader avec ses entrées, constantes, ressources et paramètres, rejoué sous plusieurs traductions pour comparer résultats et temps GPU. **B** : le flux D3D12 que VIper émet après traduction, rejoué sans le titre, si possible avec substitution de shaders ou de pipelines. **C** : les opérations que VIper reçoit avant traduction, rejouées sur plusieurs versions de VIper pour mesurer aussi la couche.

Pour écrire ce document, rien n'a été exécuté : ni binaire, ni git, ni outil de capture. Seules des pages, des sources et des articles ont été lus, le 9 décembre 2026, avec le code de VIper dans l'arbre de travail du même jour. **Rien de ce document n'est implémenté.**

**Règle des données.** Aucune capture, aucun shader, aucune ressource du titre ne quitte le PC du propriétaire ni n'entre dans le dépôt. Seuls des nombres agrégés et des empreintes peuvent en sortir. Toutes les recommandations ci-dessous respectent cette règle ; la section 5 dit comment.

**Étiquettes.** Ce sont celles de [recherche-mesure.md](recherche-mesure.md), plus une pour le code :

- **[V]** : vérifié à la source citée (documentation, code source ou article lus pour ce document).
- **[V2]** : vérifié seulement à une source secondaire (presse, extrait de moteur de recherche).
- **[code]** : lu dans ce dépôt. `G/` abrège `crates/larp-gpu/src/`, comme dans l'[audit](audit.md).
- **[D]** : déduit par l'auteur de sources vérifiées ou du code.
- **[NV]** : non vérifié (page illisible, non consultée, ou souvenir non recoupé).

**Méthode de lecture.** Les pages et fichiers ont été lus par un outil qui renvoie un résumé de la page. Les identifiants, options et noms de fonctions cités sont exacts. Une phrase citée peut différer légèrement de l'original.

Une partie des lectures a été faite par quatre agents de recherche de cette session. Les points structurants ont été relus directement :

- les pages D3D12 de RenderDoc ;
- `pixtool`, l'export C++ de PIX, Shader Explorer et la collecte de temps de PIX ;
- la spécification RecreateAtGpuva ;
- les options de rejeu D3D12 de GFXReconstruct (`dx_replay_options.h`) ;
- `d3d12-replayer` et la documentation de capture d'un dispatch de vkd3d-proton ;
- la page CI de Mesa ;
- `dxgitrace.py` d'apitrace ;
- le coureur de FifoCI.

Les coûts sont en jours-agent (un agent de code travaillant sur le dépôt, sans l'attente des campagnes sur le PC). Ce sont **toujours des estimations**.

## 0. En bref

| Niveau | Voie recommandée | Ce qu'on réutilise | Ce qu'on construit | Coût estimé |
|---|---|---|---|---|
| A, calcul | Capture côté hôte d'un dispatch par programme choisi, rejeu dans `viper-probe` | Format et méthode de `d3d12-replayer` (MIT) ; `passrec`, `LARP_ROOT_DUMP`, `shader_replace`, timestamps de `cardzones` ; interprètes du banc différentiel | Extension de `passrec` en capture complète ; commande de rejeu chronométré avec empreintes de sortie | 5 à 9 jours-agent |
| A, sommets et pixels | Même chose, avec l'état graphique entier et les cibles initiales | idem | État d'assemblage, rastériseur, cibles, profondeur, mélange ; contrôle de déterminisme par capture | +6 à 10 |
| B | D'abord les outils existants sur une image : PIX (`LARP_PIX=1`, `pixtool`), RenderDoc (substitution de DXIL par script), puis GFXReconstruct pour plusieurs images | Les trois outils, sans fork | Marqueurs portant le hachage du programme ; scripts ; plus tard, substitution D3D12 dans un fork de GFXReconstruct ou variantes produites par le rejeu C | 2 à 4, puis 3 à 5 |
| C | Enregistreur propre aux points d'entrée de `larp-gpu`, `larp-hle` (xmem) et des détours ; mémoire du titre recréée aux mêmes adresses ; rejeu série puis parallèle | Motifs de Xenia, Dolphin, GFXReconstruct, apitrace, Fossilize ; suivi par write-watch existant | Format, enregistreur, rejoueur, modes déterministes de la couche, validation par empreintes d'images | 36 à 62, par étapes, après un comptage à blanc de 2 à 3 jours |

Le niveau C ne s'achète pas : aucun outil existant ne voit les appels D3D12.X que VIper reçoit [D]. Les niveaux A et B se construisent ou s'empruntent en jours. À terme, le niveau C devient la source des deux autres. Un rejeu C peut produire une capture A d'un programme, ou une capture B du flux hôte sous une stratégie donnée, sans relancer le jeu (section 4.4).

## 1. Point de départ dans VIper

### 1.1 Ce qui existe déjà et sert la capture

| Mécanisme | Où | Ce qu'il apporte |
|---|---|---|
| Les commandes du titre arrivent comme appels de méthodes, pas comme paquets : les limites d'écriture sont gardées à zéro | `G/lib.rs:3-7`, `G/list.rs:1-6` [code] | Une frontière d'entrée nette pour le niveau C. Les points d'entrée sont inventoriés dans l'[audit](audit.md), Q4 |
| Adresse GPU du titre = adresse CPU ; ressources et tas en mémoire de l'hôte | `G/lib.rs:7`, `G/resource.rs:1-5` [code] | Au niveau C, rejouer avec la mémoire du titre aux mêmes adresses dispense de toute traduction d'adresse [D] |
| Descripteurs de 32 octets (format RDNA 2) écrits dans la mémoire du titre ; poignées = adresses | `G/descriptor.rs:1-7` [code] | Les liaisons d'un shader se lisent dans la mémoire du titre |
| Mémoire du titre réservée avec `MEM_WRITE_WATCH` ; journal des pages écrites par 64 Kio ; vues de pages physiques gardées en lecture seule avec un gestionnaire vectoriel | `crates/larp-hle/src/modules/xmem.rs:137-255`, `G/watch.rs:1-17` [code] | Le suivi des écritures du titre existe : un enregistreur s'y abonne au lieu de le refaire |
| Copies hôte des tampons, rafraîchies à chaque soumission ; écritures des shaders recopiées vers la mémoire du titre | `G/shadow.rs:1-11` [code] | VIper sait déjà ce qu'une soumission lit. Cette connaissance dépend de sa version (section 4.3) |
| Événements des détours dans le code du titre (annonces d'écriture du tas, verrous du tas combiné en écriture, constructeur de structures de lancer de rayons) | `G/heapfeed.rs`, `G/wcheap.rs`, `G/bvh.rs`, `crates/larp-game/src/hooks.rs` [code] | Une partie du sens des écritures, par build exact du titre |
| Remplacement de shaders par hachage : `<hash>.<étage>.dxil`, liaisons contrôlées contre `PSV0` | `G/shader_replace.rs:1-25` [code] | Le mécanisme de substitution existe dans le chemin en jeu |
| Enregistreur de passes `LARP_RECORD` (builds `diagnostics`) : textures avant et après (sous-ressource 0, recadrée au-delà d'une taille), constantes des tables, place parmi les soumissions | `G/passrec.rs:1-25`, `:77-91` [code] | Le germe d'une capture A. Il manque les tampons, les autres sous-ressources, la signature racine et les paramètres racine |
| `LARP_PIX=1` : bibliothèques de capture de PIX chargées avant le périphérique | `G/pix.rs:1-11` [code] | Une capture B avec PIX est possible dès aujourd'hui |
| `LARP_CAPTURE` : images présentées en PNG | `G/capture.rs:1-7` [code] | Référence visuelle pour valider un rejeu |
| `LARP_CARD_TIMES=1` : temps de la carte par programme | `G/cardzones.rs` ([audit](audit.md), section 7) [code] | Point de comparaison du temps d'un rejeu A |
| `viper-probe` : périphérique D3D12, dispatch, relecture, WARP ou carte | `apps/viper-probe/src/gpu.rs` ([audit](audit.md), Q3) [code] | La base d'un rejoueur A |
| Interprètes de référence console et DXIL | `crates/larp-shader/difftest/` ([06](../06-laboratoire.md), 6.3) [code] | Une référence d'exactitude sans GPU pour les programmes de calcul de leur sous-ensemble |

### 1.2 Ce qui distingue VIper des cibles des outils existants

- **Deux flux, deux vocabulaires.** Ce que reçoit VIper (D3D12.X : adresses du titre, descripteurs RDNA 2, méthodes console) n'est pas ce qu'il émet (D3D12 PC). Les outils du marché ne voient que le second [D].
- **Plusieurs threads et plusieurs files.**
  - Côté titre : plusieurs threads d'enregistrement, un de soumission, un de présentation ([audit](audit.md), Q4).
  - Côté titre : une file graphique et quatre de calcul, ordonnées par ses fences. Côté hôte : deux files DIRECT et une file de copie (`G/queues.rs:1-20`) [code].
  - L'ordre entre threads doit donc être enregistré. Un FIFO d'émulateur n'a pas ce problème.
- **Mémoire sans liste de lectures.** Les shaders du titre lisent la mémoire par des descripteurs placés dans la mémoire, ou par des adresses brutes de 40 bits. VIper résout ces adresses par un répertoire de pages de 64 Kio, complété par des défauts relus une fois par image (`G/memory.rs:1-30`) [code]. On ne peut donc pas savoir d'avance tout ce qu'un dispatch lit. Dolphin, au contraire, le déduit des commandes (section 2.8).
- **Non-déterminisme propre à la couche** [code] :
  - pipelines hôte faits au premier draw ; un draw sans pipeline prêt est sauté (ligne `dropped per frame: … without a host pipeline (M being made)`, [audit](audit.md), section 7) ;
  - défauts de pages relus avec une image de retard (`G/memory.rs`) ;
  - soumissions envoyées en avance sur un thread (`G/host.rs:1-7`) ;
  - recopie des écritures GPU par un thread relais (`G/shadow.rs:15-35`) ;
  - upscalers et génération d'images (`G/dlssfg.rs`, `G/fsrfg.rs`).
  
  Un rejeu doit pouvoir les figer (section 4.3).
- **État par thread.** La couche garde des caches `thread_local!`, par exemple les signatures de commande (`G/draw.rs:6838-6847`) [code]. Un rejeu qui garde l'identité des threads reproduit mieux le comportement mesuré [D].
- **Rien de ce qui touche D3D12 ne compile sur le Mac** : `windows` et `windows-sys` sont des dépendances non conditionnelles de `larp-gpu` et `larp-hle` ([audit](audit.md), Q4). Tout ce qui doit tourner sur le Mac (format, ordonnancement, validation) doit vivre dans une crate portable.
- **Ce que le flux hôte contient d'adresses GPU** :
  - Les signatures de commande hôte n'ont qu'un argument (draw, dispatch, mesh ou rayons), sans argument racine (`G/draw.rs:6858-6876`) [code]. Les tampons d'arguments indirects ne portent donc pas d'adresses, sauf peut-être les enregistrements `DISPATCH_RAYS` (`G/passes.rs:307`) [code ; contenu non vérifié].
  - Le reste se trouve dans les vues racine, les vues de sommets et d'index, et les structures de lancer de rayons, que VIper construit sur l'hôte (`G/rt.rs:1-12`) [code].
  - Le répertoire des adresses brutes porte des numéros de copie et des offsets, pas des adresses GPU hôtes (`G/memory.rs:12-20`) [code].
- **Runtime Agility.** `larp.exe` exporte `D3D12SDKVersion = 620` et `D3D12SDKPath = ".\\D3D12\\"` (`apps/larp/src/agility.rs:20`, `:31`) [code]. Il faut donc s'assurer qu'un outil de capture B le supporte.

## 2. Outils et travaux étudiés

Chaque outil est décrit sous les mêmes rubriques, dans cet ordre : problème résolu, fonctionnement, pertinence pour VIper, réutilisable directement (avec la licence), à adapter, coût, limites, validation. Les familles (émulateurs, rejeu de processus, recherche) sont décrites ensemble.

### 2.1 RenderDoc

**Problème résolu.** Capturer une image (ou une région explicite) d'une application graphique, puis la rejouer hors de l'application pour l'inspecter, la déboguer et la chronométrer.

**Fonctionnement.**

- *Capture.* RenderDoc intercepte chaque point d'entrée de l'API [V]. Il a deux modes :
  - hors capture, il ne sérialise que les créations et destructions ;
  - en capture active, il sérialise chaque appel ainsi que le contenu initial des ressources référencées [V].
- *Adresses GPU.*
  - Une adresse dans un argument racine est enregistrée comme ressource et offset, puis recalée sur la ressource recréée au rejeu (`D3D12BufferLocation`, `d3d12_serialise.cpp`) [V].
  - Les arguments d'`ExecuteIndirect` sont recalés au rejeu sur la carte, par un shader de calcul (`RENDERDOC_ExecuteIndirectPatchCS`) qui travaille dans un anneau de 64 Mo. Le code l'annonce limité à 128 arguments d'adresse [V].
  - Les tables et instances de lancer de rayons sont recalées par une table ancienne vers nouvelle adresse [V].
  - Aucune autre adresse écrite dans un tampon n'est recalée [D, d'après les chemins de code lus].
- *Mémoire mappée.* À chaque `ExecuteCommandLists`, RenderDoc compare chaque allocation mappée à une copie d'ombre (`FindDiffRange`) [V]. La documentation conseille d'éviter les maps persistants et les allocations d'environ 1 Go et plus, car « l'allocation entière est comparée à chaque soumission » [V].
- *Ressources et barrières.* Ressources placées et réservées, mappage de tuiles et barrières améliorées sont capturés [V].
- *Files multiples.* Elles sont capturées, mais leur rejeu est sérialisé : un changement de file force une attente d'inactivité, et `Wait` est remplacé par une attente d'inactivité (`d3d12_command_queue_wrap.cpp`) [V].
- *Fonctions non prises en charge.* Les graphes de travail ne sont pas pris en charge [V]. Le lancer de rayons est rejoué mais opaque, ni inspectable ni débogable [V].
- *API Python (`ReplayController`)* [V] :
  - navigation : `SetFrameEvent` ;
  - lecture : `GetTextureData`, `GetBufferData`, `SaveTexture` ;
  - remplacement : `BuildTargetShader`, `ReplaceResource`, `RemoveReplacement` ;
  - compteurs : `EnumerateCounters`, `FetchCounters` ;
  - état : `GetPipelineState`, `GetD3D12PipelineState` ;
  - débogage : `DebugPixel`, `DebugThread` ;
  - profil AMD : `CreateRGPProfile`.

  Pour l'automatiser :
  - Exécution sans interface : `qrenderdoc --py` [V].
  - Module `renderdoc` hors interface : il est à construire pour une version exacte de Python [V].
- *Remplacement de shader sur D3D12.* Les encodages cibles sont DXBC, DXIL et HLSL. Hors HLSL, les octets fournis sont pris tels quels : **du DXIL brut est accepté** (`d3d12_replay.cpp`) [V]. Le remplacement recrée tous les pipelines qui utilisent le shader [V].
- *Temps.*
  - Une paire de timestamps entoure chaque action, et le résultat est rendu comme `GPUCounter.EventGPUDuration` [V].
  - RenderDoc appelle `SetStablePowerState(TRUE)`, qui exige le mode développeur de Windows [V].
  - Les listes de copie ne sont pas chronométrées [V].
  - Il prend en charge la bibliothèque GPA d'AMD pour les compteurs matériels, et peut créer un profil RGP depuis un rejeu [V].
- *Ligne de commande et API dans l'application.*
  - `renderdoccmd replay --loops N` rejoue en boucle avec un `Sleep(40)` par tour et ne mesure rien [V].
  - L'API dans l'application (`renderdoc_app.h`) offre `StartFrameCapture`, `EndFrameCapture`, `TriggerMultiFrameCapture` (un fichier par image) et des options comme `RefAllResources` [V].

**Pertinence pour VIper.** Niveau B, sur une image ou une courte région :

- c'est le seul outil vérifié qui permette, par script, de substituer du DXIL brut à un shader de la capture puis d'en relever le temps par action [V/D] ;
- il convient aussi pour une capture A à la main : état du pipeline, tampons et textures d'une action, lus par l'API Python [D].

Il n'est d'aucun secours pour le niveau C.

**Réutilisable directement.**

- `renderdoc_app.h` et l'API Python. RenderDoc est sous licence MIT (« Copyright (c) 2015-2026 Baldur Karlsson », `LICENSE.md`) [V], compatible avec la GPL-3.0-or-later [D].
- Une commande `LARP_RENDERDOC=1` sur le modèle de `LARP_PIX=1`, qui encadre les images N à N+k par `StartFrameCapture`/`EndFrameCapture`, évite de viser à la touche [D].
- L'outil `gpu-trace-perf` (MIT) de la CI de Mesa rejoue déjà des captures RenderDoc par `renderdoccmd replay -l` et lit `EventGPUDuration` en Python [V]. C'est un modèle de script.

**À adapter.**

- Le flux de VIper fait tout ce que RenderDoc déconseille [D] :
  - des copies hôte persistantes et volumineuses de la mémoire du titre (`G/shadow.rs`) ;
  - plusieurs soumissions par image ;
  - deux files de rendu et une de copie.

  Le coût de capture et la fidélité des temps sont donc à mesurer avant tout usage.
- Il faut nommer les pipelines hôte, ou poser un marqueur, avec le hachage du programme. Sans cela, on ne sait pas quel shader remplacer [D].

**Coût (estimé).** 0,5 à 1 jour-agent pour la commande de capture et les marqueurs. 1 à 2 jours pour un script qui ouvre une capture, remplace un shader par chaque variante de `viper-lab translate --emit`, puis relève `EventGPUDuration` sur plusieurs passes.

**Limites techniques.**

- Support D3D12 « initial, avec des réserves » [V].
- Captures non portables entre machines différentes [V].
- Files sérialisées au rejeu [V] : le chevauchement graphique et calcul est perdu.
- Le temps par action est mesuré hors du contexte de l'image originale.
- Mode développeur exigé pour les compteurs [V].
- Le serveur de rejeu distant (`renderdoccmd remoteserver`) écoute sans authentification par défaut [V]. Il ne doit pas tourner (section 5).

**Validation.**

- Mac : rien (pas de D3D12).
- CI Windows : en principe sur WARP, après installation de RenderDoc sur le runner. C'est un téléchargement à décider par le propriétaire, et le support de WARP par RenderDoc n'a pas été vérifié [NV].
- RX 6700 XT : tout le reste.

### 2.2 GFXReconstruct

**Problème résolu.** Capturer l'intégralité ou une fenêtre d'une exécution Vulkan ou D3D12, puis la rejouer à l'identique, y compris pour des mesures de performance, sur une autre machine si les capacités le permettent.

**Fonctionnement.**

- *Installation de la capture.* On copie `d3d12.dll`, `dxgi.dll` et `d3d12_capture.dll` à côté de l'exécutable : ces DLL mandataires enregistrent chaque appel et le transmettent au runtime [V]. Pour le rejeu, `gfxrecon-replay` a besoin d'un dossier `D3D12\` du runtime Agility à côté de lui [V].
- *Format de fichier.* Des blocs préfixés par leur taille, chacun compressé à part (LZ4 par défaut, zlib, zstd) [V]. Chaque bloc d'appel porte `thread_id` et l'identifiant 64 bits de l'objet [V]. Des métacommandes couvrent ce qui n'est pas un appel : `kFillMemoryCommand`, `kInitSubresourceCommand`, `kCreateHeapAllocationCommand`, `kFillMemoryResourceValueCommand` et `kExecuteBlocksFromFile` (`format.h`) [V].
- *Mémoire mappée sur D3D12.*
  - Modes : `page_guard` (défaut) ou `unassisted`, que la documentation dit « très inefficace » [V].
  - Avec `GFXRECON_PAGE_GUARD_EXTERNAL_MEMORY` (vrai par défaut sur D3D12), les tas d'upload passent sous write-watch Windows, sans mémoire d'ombre [V].
  - Les pages sales sont écrites en `FillMemory` avant chaque `ExecuteCommandLists` [V].
- *Adresses GPU.*
  - Les adresses de la capture sont enregistrées telles quelles [V].
  - Au rejeu, `Dx12GpuVaMap` traduit une ancienne adresse en nouvelle par intervalles. Les alias des ressources placées sont tolérés [V].
  - Les adresses rangées dans la mémoire GPU sont localisées par la structure, pas par balayage. Les sources de cette localisation sont les signatures racine, les foulées de signatures de commande, les tables de shaders et les instances (`dx12_resource_value_mapper.cpp`) [V].
  - Ces adresses sont corrigées sur le CPU avant soumission, derrière une fence [V].
  - `gfxrecon-optimize --dxr` fait le travail une fois pour toutes : il repère quel bloc `FillMemory` a écrit chaque valeur, puis insère `kFillMemoryResourceValueCommand` [V].
- *Découpage.*
  - Par plages d'images (`GFXRECON_CAPTURE_FRAMES`), touche (`GFXRECON_CAPTURE_TRIGGER`), soumissions (`GFXRECON_CAPTURE_QUEUE_SUBMITS`) ou draws (`GFXRECON_CAPTURE_DRAW_CALLS`) [V].
  - Un instantané d'état est écrit au début de la fenêtre (`Dx12StateWriter`) [V]. Il attend que toutes les files soient inactives, recrée les objets dans l'ordre de dépendance, relit le contenu des ressources, rejoue les demandes d'adresse et reconstruit les structures d'accélération.
- *Threads.*
  - Capture : un verrou global partagé ou exclusif par appel, plus un compteur de blocs atomique [V].
  - Rejeu : « single-threaded » [V]. `Signal`/`Wait` entre files sont émulés par des événements en attente, et `GetCompletedValue` attend que la fence du rejeu atteigne la valeur capturée [V].
- *Options de `gfxrecon-replay` pour D3D12* [V] :
  - images : `--screenshots`, `--screenshot-all` ;
  - ressources : `--dump-resources <submit,command,draw>` (cibles, vues, tampons de sommets et d'index, arguments indirects et paramètres racine d'une action) ;
  - pipelines : `--use-cached-psos` ;
  - périphérique : `--gpu`, `--validate`, `--debug-device-lost` ;
  - marqueurs : `--dx12-ags-inject-markers` ;
  - mesure : `--measurement-frame-range`, `--quit-after-measurement-range` et `--flush-measurement-range`, avec un fichier JSON de mesures. Ce dernier point est vérifié dans le code de la fonctionnalité D3D12, pas dans sa documentation [V].
- *Ce qui manque sur D3D12.*
  - **Pas de remplacement de shaders** : `DxReplayOptions` n'a aucun champ de ce genre, et `replace_shader_dir` n'existe que dans `VulkanReplayOptions` [V].
  - La boucle d'image (`--loop-frame`) n'est pas branchée [V].
  - `gfxrecon-convert` (JSON) est « expérimental » pour D3D12 [V].

**Pertinence pour VIper.** Le meilleur candidat du niveau B sur plusieurs images [D], pour trois raisons :

- capture longue avec découpage et instantané ;
- mesure de débit en ligne de commande ;
- licence ouverte et file de rejeu réelle par file capturée [D].

Ses techniques sont aussi les plus proches de ce que demande le niveau C : mémoire par write-watch, valeurs d'adresse localisées par la structure, émulation des attentes entre files.

**Réutilisable directement.**

- L'outil entier, sans modification, pour des captures B : MIT (« Copyright (c) 2018-2020 LunarG, Inc. ») [V].
- Ses composants : LZ4 (BSD-2), zstd (BSD-3) et zlib [V].
- Attention : les binaires du runtime Agility restent sous la licence de Microsoft [V].

**À adapter.**

- Pour substituer des shaders en rejeu D3D12, il faut un fork : intercepter la création de pipeline dans le consommateur de rejeu D3D12 et remplacer le DXIL par fichier [D]. Pour lier un pipeline hôte au programme du titre, VIper doit nommer ses pipelines (`SetName` avec `<hash>.<étage>`), puisque GFXReconstruct enregistre les noms [D].
- Alternative sans fork : produire une capture par variante en faisant tourner la couche sous chaque stratégie [D]. C'est raisonnable seulement quand le niveau C fournit la charge (section 4.4).
- À vérifier : la capture d'une application qui charge le runtime Agility depuis `D3D12\` derrière des DLL mandataires. La documentation n'en dit rien [NV].

**Coût (estimé).**

- 0,5 à 1 jour pour la documentation de l'essai et du script de capture et de mesure (plus le temps du propriétaire).
- 3 à 5 jours pour le fork avec substitution D3D12 (C++), tests compris.

**Limites techniques.**

- Rejeu monothread [V] : le coût CPU du rejeu, avec ses corrections d'adresses, peut masquer le GPU sur une image de plus de 2 000 draws. Non mesuré [NV].
- `--dxr` doit tourner une fois, sur une machine capable de rejouer l'original [V].
- Les adresses que la carte calcule elle-même ne sont pas suivies [D].
- Tout ce qui n'est pas D3D12 standard échappe à l'outil : la sous-allocation par une bibliothèque, les upscalers, la génération d'images [D]. Il faut couper upscalers et génération d'images pendant la capture.

**Validation.**

- Mac : rien, sauf la lecture du JSON de mesures (testable sur fichiers synthétiques).
- CI Windows : sur WARP, une capture de `viper-probe` éprouverait la chaîne. C'est un téléchargement à décider par le propriétaire [NV].
- RX 6700 XT : capture de VIper et mesure.

### 2.3 PIX sur Windows, et « Shader Explorer »

**Problème résolu.** Outil de Microsoft pour les applications D3D12 :

- capture GPU : appels D3D12 d'une image, rejoués et chronométrés ;
- capture de temps : exécution réelle par ETW, sans rejeu ;
- analyse de shaders.

**Fonctionnement.**

- *Capture par programme.*
  - `PIXLoadLatestWinPixGpuCapturerLibrary()` est à appeler avant la création du périphérique [V].
  - Ensuite, `PIXBeginCapture(PIX_CAPTURE_GPU, …)` / `PIXEndCapture`, ou `PIXGpuCaptureNextFrames(fichier, n)` [V].
  - VIper charge déjà le capteur avec `LARP_PIX=1` (`G/pix.rs`) [code].
- *`pixtool.exe`* : les commandes s'enchaînent dans une même session [V].
  - `launch`, `attach`, `take-capture`, `programmatic-capture` : obtenir une capture.
  - `open-capture` avec `--enable-recreate-at-gpuva` et `--use-replay-time-executeindirect-buffers` : l'ouvrir.
  - `save-event-list <csv> --counters=*` : liste d'événements avec compteurs.
  - `save-high-frequency-counters`.
  - `save-resource`, `save-screenshot`.
  - `perform-single-playback --loop --loop-count=N` : rejeu en boucle ; `--time-cpu` mesure le temps d'enregistrement des listes sur le CPU.
  - `recapture-region --start= --end=`.
  - `export-to-cpp`, `take-new-timing-capture`.
  - **Aucune commande** ne substitue ou n'extrait un shader [V].
- *Temps d'une capture GPU.*
  - Par événement : « TOP to EOP » et « EOP to EOP », en nanosecondes [V].
  - Programmatiquement : `IPixGpuCaptureAnalysis::CollectTiming` [V].
  - Les files de calcul asynchrone sont « habituellement » rejouées l'une après l'autre : temps individuels plus courts, total plus long [V].
  - Compteurs AMD des RX 6000 via un greffon (PIX 2101.27) [V].
- *Export C++* (`pixtool open-capture … export-to-cpp <dossier>`) [V] :
  - il produit un projet CMake (`PixCapturePlayer`, `CreatePSOs.cpp`, `CommandLists*.cpp`) et `resources.bin` (contenu des ressources et bytecode, compressés) ;
  - le programme généré « rejoue la charge capturée en boucle », sans l'application ;
  - pas d'export multi-adaptateur.
- *Adresses.*
  - « Recreate-at-GPUVA » : recréer tas et tampons aux adresses de la capture (`ID3D12DeviceTools::SetNextAllocationAddress`), activé par défaut depuis 2610.28 [V].
  - La spécification le limite aux tas et aux tampons. Il faut le niveau `D3D12_RECREATE_AT_TIER_1`, lu dans `D3D12_OPTIONS20`, et un pilote qui renvoie une erreur plutôt qu'une faute s'il ne peut pas [V].
  - L'exemple de la spécification exige le mode développeur [V]. Le support du pilote de la RX 6700 XT n'est pas connu [NV].
- *Mémoire mappée.*
  - WRITE_WATCH, qui force les tas GPU_UPLOAD en mémoire système [V].
  - Alternative : suivi manuel par l'application (`D3D12_HEAP_FLAG_TOOLS_USE_MANUAL_WRITE_TRACKING`, `ID3D12ManualWriteTrackingResource::TrackWrite`) [V].
- *Ressources placées.* Modèle actif ou inactif : « PIX won't capture the contents of any 'inactive' texture » [V].
- *Portabilité.* Rejeu garanti seulement sur le même GPU et le même pilote [V]. Nouveau format de capture GPU depuis 2610.28 [V].
- *Édition de shaders.* En HLSL dans l'interface, sauvegardée dans la capture, temps recollectable ensuite. Pas d'API pour l'automatiser [V].
- *Dr. PIX.* Expériences « what-if » scriptables (`IPixGpuCaptureDrPix::RunExperiments`), sans substitution de shader ni de pipeline [V].

**Shader Explorer.** Le nom désigne une fonction de PIX, sortie dans les versions principales avec 2610.28 [V]. Elle fait de l'analyse statique et vivante de shaders, sur matériel AMD et Intel seulement [V]. Ce que dit la documentation :

- *Entrées.* Un projet HLSL : sources, cible, point d'entrée, options et état du pipeline. Il se crée depuis un modèle ou s'exporte d'une capture GPU, et l'export « requires the shader source and compilation PDBs » [V].
- *Compilation et sorties.* PIX compile avec DXCompiler puis le compilateur du fabricant, sans GPU ni capture. Il rend l'ISA, sa correspondance avec le HLSL, le flot de contrôle, les dépendances d'instructions, la pression et la durée de vie des registres, et des révisions comparables [V].
- *Profilage vivant.* Il rejoue un pipeline d'une capture et ajoute coûts d'instructions et attentes. Ces valeurs sont des échantillons relatifs, pas un temps écoulé [V, rapport d'agent ; page du profilage vivant non relue].
- *Automatisation.* `IPixFactory::OpenShaderProfilingDocument`, `IPixShaderProfilingDocument::CompilePipelineState`, `IPixShaderProfilingLive::ProfilePipeline` [V].
- *Non pris en charge.* Pipelines de lancer de rayons et objets d'état [V].

Shader Explorer **n'exécute pas** un shader seul avec des entrées données et ne mesure pas son temps [V]. Le DXIL de VIper n'a ni source HLSL ni PDB : l'analyse statique et l'export depuis une capture ne s'appliquent donc pas à ses shaders [D]. Pour l'ISA hôte sans source, VIper a déjà RGA (`viper-lab backend rga`, [06](../06-laboratoire.md), 6.1). Le profilage vivant d'un pipeline DXIL sans source n'a pas été vérifié [NV].

**Pertinence pour VIper.** Niveau B, immédiatement : `LARP_PIX=1` existe, et `pixtool` automatise capture, liste d'événements avec compteurs AMD, rejeu en boucle et export C++. L'export C++ donne un rejeu autonome qu'on peut modifier, donc un B « sans le titre ». Remplacer le DXIL dans `CreatePSOs.cpp` paraît possible, mais le bytecode vit dans `resources.bin`, dont le format n'est pas documenté [NV]. Aucun apport au niveau C.

**Réutilisable directement.**

- PIX lui-même, gratuit mais propriétaire. Le texte de sa licence n'a pas été trouvé ni lu [NV].
- `WinPixEventRuntime`, annoncé sous licence MIT depuis 2024 [V2] : le titre du billet a été vu, pas son texte.
- Un serveur MCP pour les captures de temps (`PixTimingCapturesMcp.exe`), annoncé avec 2610.28 [V]. Il pourrait servir à l'agent du propriétaire. Sa couverture des captures GPU n'est pas annoncée [V].

**À adapter.**

- Marqueurs PIX ou noms d'objets portant le hachage du programme dans les listes hôte : sinon, la liste d'événements ne dit pas quel programme a coûté [D].
- Option : appeler `TrackWrite` aux endroits où VIper écrit dans de la mémoire mappée (`G/heapfeed.rs` `Feed::write_mapped`, rafraîchissements de `G/shadow.rs`). Cela évite que WRITE_WATCH déplace les tas GPU_UPLOAD de `LARP_FED_GPU_UPLOAD` en mémoire système et fausse ce que l'on mesure [D].

**Coût (estimé).**

- 0,5 à 1 jour pour les marqueurs et une capture déclenchée à une image donnée (`PIXBeginCapture` derrière une variable d'environnement).
- 0,5 à 1 jour pour les scripts `pixtool`.
- 1 à 2 jours pour `TrackWrite`.
- 2 à 4 jours, à l'issue incertaine, pour une substitution dans l'export C++.

**Limites techniques.**

- Une image, ou quelques-unes [V].
- Files asynchrones sérialisées au chronométrage [V].
- Même GPU et même pilote [V].
- Pas de substitution automatisable [V].
- Le format de capture n'est pas documenté [V].

**Validation.**

- Mac : rien.
- CI : rien d'utile, puisque PIX demande une installation [D].
- RX 6700 XT : tout.

### 2.4 Fossilize (Valve)

**Problème résolu.** Sérialiser les objets Vulkan persistants (échantillonneurs, dispositions, modules de shaders, passes de rendu, pipelines graphiques, de calcul et de lancer de rayons) une fois, puis les rejouer hors de l'application. On recompile ainsi les caches de pipelines sur N machines sans lancer le jeu [V].

**Fonctionnement.**

- *Base `.foz`.* Une archive en flux, en ajout seulement [V] :
  - en-tête `"\x81FOSSILIZEDB"`, version 6 ;
  - entrées nommées par étiquette et hachage 64 bits, chacune avec taille, drapeau de compression (deflate) et CRC32 ;
  - une fin tronquée est acceptée (« Detected sliced file ») ;
  - un fichier `<base>.<index>.foz` par processus écrivain.
- *Hachage.* Du type FNV-1 sur les descriptions. Les objets indépendants se hachent seuls, les dépendants à travers les hachages de leurs dépendances, ce qui déduplique [V].
- *Outils* [V] :
  - `fossilize-replay` ;
  - `fossilize-merge-db` ;
  - `fossilize-convert-db` (forme lisible et retour) ;
  - `fossilize-prune` (filtres par hachage, par type, par date) ;
  - `fossilize-synth` (une base à partir de SPIR-V par étage).
- *Isolation des plantages de `fossilize-replay`* (Linux). Un maître lance `--num-threads` enfants et répartit les plages de pipelines [V].
  - Un enfant qui reçoit un signal écrit `CRASH`, les modules actifs et l'index fautif.
  - Le maître relance à l'index suivant et bannit le module fautif.
  - Un battement de cœur toutes les 500 ms alimente une garde de 10 s, et un `SIGKILL` part 3 s après `CRASH`.
  - Chaque faute imprime une ligne de reproduction : `--graphics-pipeline-range a b` [V].
- *Steam.* Depuis la bêta de mai 2020, Steam traite les shaders Vulkan en tâche de fond avec Fossilize [V2]. Les utilisateurs voient des processus `fossilize_replay` [V2].

**Pertinence pour VIper.** Indirecte mais réelle [D].

- *Le corpus de traduction.* Le corpus de 19 045 programmes et les pipelines que le titre crée (environ 60 000 dans les vingt premières secondes, `G/pipeline.rs:6-9` [code]) forment exactement le genre de base que Fossilize rejoue. Une base de descriptions de pipelines hôte (signature racine, DXIL par étage, état), dédupliquée par hachage, permettrait trois choses :
  - compiler tous les pipelines hôte avec le pilote réel, dans des processus isolés, en relevant le temps de compilation du pilote et ses plantages ;
  - chauffer le cache du pilote avant une campagne, ce qui est la précondition de la [campagne à cache chaud](../15-campagne-cache-chaud.md) ;
  - comparer deux versions du traducteur pipeline par pipeline.
- *Le format.* Ajout seul, CRC par entrée, fin tronquée tolérée, un fichier par processus. C'est le bon modèle pour un magasin de pages ou de shaders écrit pendant que le jeu peut planter (niveau C).

Fossilize ne capture aucune entrée de shader ni aucun flux de commandes : il ne sert ni A ni B tel quel. vkd3d-proton ne l'utilise pas pour D3D12 ; il garde son propre cache (`vkd3d-proton.cache`) [V].

**Réutilisable directement.** Le protocole d'isolation et le format, comme modèles. Le code est sous MIT (« Copyright (c) 2018 Hans-Kristian Arntzen ») [V]. C'est du C++ spécifique à Vulkan ; une réécriture en Rust du protocole dans `viper-lab` est plus simple qu'un emprunt [D].

**À adapter.**

- Le maître et les enfants sous Windows : pas de `fork`, des processus lancés avec un tube de progression [D].
- La description d'un pipeline hôte de VIper : il faut celle du traducteur. `pipelines\created-shaders.bin` en recense une partie (`G/shader_manifest.rs`, [audit](audit.md), section 7) [code].

**Coût (estimé).** 3 à 5 jours-agent pour une commande `viper-lab compile-pipelines`. Elle comprend l'isolation par processus, la reprise après l'index fautif, une ligne de reproduction et le temps de compilation par pipeline.

**Limites techniques.** On mesure la compilation, pas l'exécution. Le cache du pilote D3D12 est opaque : son effet sur la chauffe est à mesurer [D].

**Validation.**

- Mac : protocole et reprise, avec un enfant simulé qui plante.
- CI Windows : compilation sur WARP (on valide la mécanique, pas le pilote).
- RX 6700 XT : le pilote réel.

### 2.5 apitrace

**Problème résolu.** Tracer les appels OpenGL et Direct3D (8 à 11 documentés) d'une application, puis les rejouer, comparer des images, vider l'état et profiler [V].

**Fonctionnement.**

- *Génération du code.* Les API sont décrites en Python (`specs/*.py`, types `Handle`, `Blob`, `Array`, `Interface`/`Method`). On en génère les enveloppes de capture et les rejoueurs [V].
- *Format.* Des blocs Snappy (ou Brotli), des entiers en varint, un événement d'entrée et un de sortie par appel. Le numéro de thread est dans l'entrée, et les signatures ne sont écrites qu'une fois. Un pointeur est écrit comme adresse opaque, puis traduit au rejeu par régions (`retrace_swizzle.cpp`) [V].
- *Écriture concurrente.* Un verrou global est tenu pendant l'écriture des événements, l'appel réel restant hors du verrou [V].
- *Mémoire mappée.* Elle devient de faux `memcpy` [V] :
  - D3D10/11 : CRC32C par blocs de 512 octets, comparés à l'`Unmap` ;
  - GL persistant : ombre en lecture seule et faute par page.
- *D3D12.* Présent mais non documenté. `dxgitrace.py` importe `specs.d3d12` [V], et l'adressage est virtualisé à la capture : l'application reçoit de **fausses adresses GPU** (`m_FakeAddress`, plaques `d3d12slab`) [V].
  - Raytracing coupé : `CreateStateObject` rend `E_NOTIMPL` et le niveau de raytracing est annoncé à 0 [V].
  - Tas d'upload forcés en `D3D12_HEAP_FLAG_ALLOW_WRITE_WATCH`, drapeau caché à l'application, dépages vidées avant chaque `ExecuteCommandLists` [V].
  - Origine : travail de Joshua Ashton financé par Valve [V, billet de l'auteur].
- *Rejeu multithread.* `RelayRace` : un thread de rejeu par thread tracé, avec un témoin passé dans l'ordre global [V]. Cela garde l'identité des threads en sérialisant.
- *Options utiles* [V] :
  - `--benchmark`, `--pframe-times`, `--pgpu`, `--pcpu` ;
  - `--loop` (dernière image seulement, avec avertissement) ;
  - `--snapshot-format=MD5` (empreinte d'image) ;
  - `--dump-state` (JSON) ;
  - `--query-handling skip|run|check`.
- *Découpage.* `apitrace trim` n'a plus d'analyse de dépendances : seulement `--calls`, `--frames` et `--thread`, et `trim-auto` a été retiré en version 8 [V]. `gltrim` (GL seulement, Collabora 2021) suit les dépendances de façon volontairement légère, et doit être vérifié à l'œil [V].

**Pertinence pour VIper.** Faible comme outil : D3D12 sans raytracing, adresses virtualisées incompatibles avec un flux qui écrit des adresses dans ses tampons [D]. Forte comme catalogue de techniques pour le niveau C :

- relais à témoin pour un rejeu série qui garde les threads ;
- empreinte d'image MD5 ;
- traitement des requêtes au rejeu ;
- le contre-exemple des fausses adresses.

**Réutilisable directement.** Le code est sous MIT [V] ; aucune réutilisation de code n'est proposée [D].

**À adapter.** Rien.

**Coût.** 0 jour (lecture).

**Limites techniques.** Le README dit le projet « still being maintained », avec très peu de temps de son mainteneur [V]. D3D12 n'est pas documenté [V].

**Validation.** Sans objet.

### 2.6 DXVK et VKD3D-Proton

**Problème résolu.** Couches de traduction D3D9/10/11 → Vulkan (DXVK) et D3D12 → Vulkan (VKD3D-Proton). Ce sont les voisines les plus proches de VIper ; leurs outils de débogage sont faits pour le même genre de problème.

**Fonctionnement des outils.**

- *DXVK.*
  - Le cache d'état (`DXVK_STATE_CACHE`) a été retiré en 2.7 : il était « largely unused » depuis les bibliothèques de pipelines graphiques [V].
  - Depuis 3.0, la traduction passe par dxbc-spirv, avec un cache d'IR sur disque. Il faut `DXVK_SHADER_CACHE=0` pour ne pas charger de shaders périmés en modifiant le compilateur [V].
  - `DXVK_SHADER_DUMP_PATH` existe dans le code [V] ; `DXVK_SHADER_READ_PATH` n'a pas été trouvé dans la branche principale [V].
  - Environ 240 profils par application (`src/util/config/config.cpp`) contournent des comportements non définis des titres [V] :
    - lecture de tampons mappés en écriture seule ;
    - mémoire mappée non initialisée ;
    - barrières de mémoire partagée manquantes ;
    - « possible race condition? ».
- *VKD3D-Proton* [V] :
  - shaders : `VKD3D_SHADER_DUMP_PATH` (`$hash.dxil`…) et `VKD3D_SHADER_OVERRIDE` (remplacement par hachage) ;
  - cache : `VKD3D_SHADER_CACHE_PATH` ;
  - fil d'Ariane : `VKD3D_CONFIG=breadcrumbs`, des marqueurs en mémoire visible de l'hôte qui désignent, à la perte du périphérique, la liste et la plage suspectes ;
  - vérifications : `descriptor_qa_checks` ;
  - adresses : un arbre radix sans verrou pour les grandes allocations et un tableau trié pour les petites (`libs/vkd3d/va_map.c`).
- *Capture d'un seul dispatch* (`docs/single_dispatch_capture.md`, [V], relu) :
  1. Profiler les dispatchs par timestamps : `-Denable_profiling=true`, `VKD3D_TIMESTAMP_PROFILE=<csv>`, puis `vkd3d-timestamp-profile.py --first --second --threshold --count`.
  2. Vider le DXIL (`VKD3D_SHADER_DUMP_PATH`).
  3. Capturer avec RenderDoc.
  4. Exporter avec un greffon (« Export vkd3d-proton to D3D12 Replayer Capture »).
  5. Rejouer avec `d3d12-replayer`.
- *`d3d12-replayer`* (MIT, « Copyright (c) 2025 Hans-Kristian Arntzen for Valve Corporation », code relu) [V] :
  - options : `--json`, `--batch <dossier>`, `--iterations`, `--dispatches`, `--skip-uav-refresh`, `--output` (CSV `capture,time_per_dispatch_us,…`), `--d3d12`, `--vkd3d-proton`, `--validate` ;
  - format JSON : `CS`, `RootSignature`, `Resources` (descriptions, données en fichiers binaires par mip), `SRV`, `UAV`, `CBV`, `Sampler` (avec `HeapOffset`), `RootParameters` (`ResourceTable`, `SamplerTable`, `Constant`, `SRV`, `UAV`, `CBV`), `Dispatch` ;
  - mesure : une paire de timestamps par dispatch, une barrière UAV après chacun, et les UAV restaurés depuis une copie intacte avant chaque dispatch ;
  - **aucune sortie relue ni comparée** ;
  - calcul seulement ; MSAA refusé.
- *Suite de tests D3D12 de VKD3D-Proton* [V] :
  - fichiers `tests/d3d12_*.c` par domaine, réunis en un binaire `d3d12` ;
  - shaders précompilés en en-têtes, avec le HLSL à côté ;
  - relecture et comparaison en ULP (`compare_float`) ou par écart maximal ;
  - options `--warp` et `--adapter`, fonction `broken_on_warp()`, variable `VKD3D_TEST_PLATFORM` ;
  - un processus par test (`test-runner.sh`) ;
  - la CI publique construit les tests sans les exécuter.
- *dxil-spirv.* Références textuelles comparées par MD5 (`test_shaders.py`, `--update`) [V]. Une suite de reproductions de jeux réels reste privée : « These cannot be made public for obvious reasons », branchée par liens symboliques en développement [V].

**Pertinence pour VIper.**

- `d3d12-replayer` est **le précédent direct du niveau A en calcul** : JSON plus blobs binaires, restauration des UAV, itérations chronométrées, comparaison entre deux implémentations.
- La paire `VKD3D_SHADER_DUMP_PATH`/`VKD3D_SHADER_OVERRIDE` correspond à `LARP_SHADER_SAVE`/`LARP_SHADER_REPLACE`.
- La suite de tests montre comment tester sur WARP en CI avec des sorties attendues.
- Le corpus privé de dxil-spirv applique la même règle que VIper.
- Les profils de DXVK rappellent qu'une capture de titre contient des courses et des lectures de mémoire non initialisée. Un rejeu en hérite (section 4.3).

**Réutilisable directement.**

- Le schéma JSON de `d3d12-replayer`, comme base d'un format A ; MIT, compatible [D].
- L'idée du profil de dispatchs par CSV et de sa comparaison à seuil.
- Licences : vkd3d-proton est LGPL-2.1-or-later [V], que la FSF dit compatible avec la GPLv3 [V]. DXVK est sous licence zlib [V], dxil-spirv sous MIT [V].

**À adapter.**

- Lier `d3d12-replayer` (C++) n'apporte rien à un projet Rust qui a déjà `viper-probe` : porter le format et la méthode suffit [D].
- Il faut ajouter ce qu'il n'a pas :
  - relecture et empreintes des sorties ;
  - comparaison entre variantes ;
  - contrôle de compatibilité des liaisons ;
  - graphique.

**Coût (estimé).** Inclus dans le niveau A (section 4.1).

**Limites techniques.** Le profilage par timestamps de VKD3D-Proton ne couvre que le calcul [V]. Le rejeu d'un dispatch isolé ne reproduit ni les caches chauds ni la concurrence de l'image [D].

**Validation.** Le format se teste sur le Mac ; le rejeu sur CI WARP avec des captures synthétiques ; les temps sur la carte.

### 2.7 Rejeu de traces dans la CI de Mesa

**Problème résolu.** Détecter, à chaque fusion, les régressions de rendu et de performance des pilotes sur des captures de vrais jeux, dont certaines ne sont pas redistribuables.

**Fonctionnement.** Le piglit replayer a été lu dans les sources Debian de piglit, parce que gitlab.freedesktop.org refusait l'outil de lecture ; la CI de Mesa a été lue sur un miroir.

- *Commandes du replayer* [V] :
  - `compare trace|yaml` ;
  - `checksum` ;
  - `download` ;
  - `query`.

  Il prend en charge apitrace (`.trace`, `.trace-dxgi`), RenderDoc (`.rdc`) et GFXReconstruct (`.gfxr`). Seule la dernière image est produite.
- *Empreinte d'image.* MD5 des pixels décodés (`Image.open(…).tobytes()`), avec une valeur attendue **par appareil** dans le YAML des traces [V].
- *Étiquettes.* `skip`, `hang`, `crash`, `fail` et `unsupported` font sauter une trace [V].
- *Mise à jour.* Les nouvelles empreintes sont relues à la main sur une page de différences [V].
- *Traces restreintes.* Ce sont des traces données à Mesa « sans licence de redistribution » [V] :
  - fichier séparé (`restricted-traces-<pilote>.yml`) et seau MinIO à accès restreint ;
  - politique OPA, jeton de la tâche CI ;
  - tâche créée seulement pour les utilisateurs autorisés, et **autorisée à échouer** ;
  - seuls les mainteneurs de ces traces répondent de leur succès.
- *Traces de performance.* Sous-commande `profile`, `PIGLIT_REPLAY_LOOP_TIMES: 150`, une charge à la fois (`FDO_CI_CONCURRENT: 1`), fréquence maximale, tâche manuelle déclenchée après fusion et autorisée à échouer [V].
- *Instabilité.* Au plus un échec intempestif par ferme et par semaine ; fichiers `-flakes.txt` [V].
- *`gpu-trace-perf`* (anholt, MIT) : rejoue des traces sous un environnement de base et un ou plusieurs environnements d'essai, et rapporte la variation de FPS estimée [V].

**Pertinence pour VIper.** C'est le modèle de gouvernance des captures du propriétaire [D] :

- une tâche publique et bloquante sur des captures synthétiques ;
- une tâche privée, non bloquante, sur le PC, qui ne publie que des agrégats ;
- des empreintes attendues par appareil (WARP en CI, la RX 6700 XT sur le PC) ;
- un rejeu de performance une charge à la fois, en boucle, après fusion.

**Réutilisable directement.** Le cadre de rejeu est sous MIT [V], mais il est en Python et lié à GitLab. Seules la méthode et les formats (YAML des attentes, étiquettes) sont empruntés [D].

**À adapter.** Le stockage : pas de seau distant. Les captures restent sur le disque du PC ; seul le fichier d'attentes, qui ne contient que des empreintes, peut entrer dans le dépôt [D].

**Coût (estimé).** 1 à 2 jours pour un fichier d'attentes et une commande de comparaison dans `viper-lab`.

**Limites techniques.**

- Une seule image par trace (piglit).
- Une empreinte exacte casse au moindre changement de pilote ; d'où les attentes par appareil et la relecture humaine [V].

**Validation.** Mac (format), CI (synthétique), PC (réel).

### 2.8 Émulateurs : enregistrement et rejeu du flux GPU

**Problème résolu.** Reproduire le rendu d'un jeu sans le jeu ni l'émulation du CPU, pour les rapports de bogues, la non-régression par commit et la performance. C'est le plus proche analogue du niveau C : on enregistre à l'entrée du frontal GPU, avec la mémoire qu'il lit, et on réinjecte dans le même frontal.

| Émulateur | Ce qui est enregistré | Mémoire | Format | Rejeu et usage | Licence |
|---|---|---|---|---|---|
| Dolphin (FIFO) | Octets du FIFO par image ; registres BP, CP et XF, plus la TMEM au début | **À l'usage** : l'analyseur décode chaque commande et `UseMemory` compare à une ombre, n'écrivant que ce qui a changé. Textures, tampons de sommets jusqu'à l'index maximal, chargements XF. La mémoire produite par le GPU (copies EFB) est marquée « dynamique » et non enregistrée | `.dff` v6, non compressé, mises à jour mémoire triées par position dans le FIFO | Un cœur CPU de remplacement pousse le FIFO ; mises à jour appliquées à leur position ; boucle et plages d'images ou d'objets | GPL-2.0-or-later [V] |
| Dolphin (FifoCI) | — | — | — | `dolphin -p headless -e <dff>` par backend ; SHA-1 des pixels RGB de chaque image (jusqu'à 1 000) ; changement signalé quand la liste d'empreintes diffère de celle du parent ; images stockées par empreinte | BSD-2-Clause [V] |
| PCSX2 (GS dump) | État GS figé, avec la mémoire locale ; puis transferts GIF, VSync et lectures du FIFO | Instantané complet au début, puis flux | `.gs`, `.gs.xz`, `.gs.zst` | `pcsx2-gsrunner` (`-dumpdir`, `-loop`, `-perf`, `-noshadercache`) ; `test_check_dumps.py` compare base et essai par MD5 des PNG et par écarts de compteurs `@HWSTAT@`, rapport HTML, code de sortie 1 | GPL-3.0+ [V] |
| Xenia | Paquets, registres, `MemoryRead`/`MemoryWrite` (Snappy), instantané EDRAM | Au début, téléchargement de ce que le GPU a écrit ; puis **invalidation de toute la mémoire partagée** pour que chaque plage nécessaire soit rechargée et donc enregistrée. Lectures d'index enregistrées « irrespective of the cache lookup result » | `.xtr` ; en-tête avec SHA-1 du commit et identifiant du titre | `trace_dump` produit un PNG ; `gpu-trace-diff` compare par SHA-1 (Python 2.7, vieilli). Les `MemoryWrite` ne sont pas rejoués, on suppose que le GPU refera l'écriture | BSD-3-Clause [V] |
| RPCS3 (capture RSX) | Registres initiaux, puis commandes FIFO, chacune avec l'ensemble de blocs mémoire à appliquer avant elle | Blocs dédupliqués par contenu et par position | `RRC` v6 | Un thread hôte recrée un contexte RSX et pousse le FIFO avec des arrêts où la mémoire est recopiée | GPL-2.0-only [V], **incompatible avec la GPLv3** [D] |
| PPSSPP (GE dump) | État GE, CLUT ; par draw, sommets, index et niveaux de texture | Carte des pages sales avec ombre ; déduplication déterministe (« la même sortie quel que soit le nombre de threads ») | `.ppdmp`, zstd | `frametests.py` : mode sans tête, variantes par backend, comparaison par MSE (`maxMse` 0 = exact), plus de 1 000 dumps en 2 min avec `--jobs` | GPL-2.0-or-later [V] |
| DuckStation | VRAM sous forme de paquets d'envoi, puis GP0/GP1 et VSync | Instantané au début | `PSXGPUDUMPv1` (spécification ps1dev) | Lecteur sans CPU, en boucle | CC-BY-NC-ND-4.0 [V] : **code non réutilisable** |
| Citra / Azahar (CiTrace) | Registres, programmes de sommets, uniformes ; écritures de registres, chargements mémoire | Déduplication par CRC-32 | `CiTr` v1 | Rejoué par une application homebrew | GPLv2 ou ultérieure [V2] |
| yuzu, Ryujinx et dérivés | Aucun outil d'enregistrement du flux GPU trouvé ; yuzu avait retiré son débogueur Maxwell [V2] | — | — | — | — |

**Pertinence pour VIper.** Les motifs sont directement transposables au niveau C [D] :

- *Instantané initial puis flux ordonné*, avec la mémoire rattachée à une position du flux : `fifoPosition` chez Dolphin, arrêts chez RPCS3.
- *Mémoire à l'usage, comparée à une ombre ou à une empreinte*, et déduplication par contenu, de façon déterministe.
- *Mémoire produite par le GPU marquée dynamique* : elle n'est pas enregistrée, puisque le rejeu la recalcule.
- *Enregistrer à la frontière d'entrée, indépendamment des caches de la couche*, comme Xenia. C'est la condition pour qu'une capture se rejoue sur une autre version de VIper.
- *Tout invalider au début de la fenêtre*, comme Xenia, pour commencer une capture au milieu d'une partie.
- *Une CI de rejeu.* Une empreinte par image et par révision, comparée au parent (FifoCI). Une tolérance MSE par backend (PPSSPP). Des écarts de compteurs à côté des images (PCSX2).
- *Provenance dans l'en-tête* : commit et titre (Xenia).

**Ce qui ne se transpose pas.**

- Un émulateur reçoit un seul FIFO d'un seul thread. VIper reçoit des appels de plusieurs threads vers cinq files du titre [code]. Il faut donc un ordre global et une reconstruction des dépendances (section 4.3).
- Un émulateur sait ce qu'une commande lit, en décodant registres et commandes. Un shader du titre lit par descripteurs et par adresses calculées : seule une capture **par pages sales** donne un sur-ensemble indépendant de la version de VIper [D].

**Réutilisable directement.** Aucun code : C++ spécifique à chaque console [D]. Les scripts de comparaison (FifoCI, `test_check_dumps.py`, `frametests.py`) sont des modèles de quelques centaines de lignes, à réécrire en Rust dans `viper-lab` [D].

**Coût.** Inclus au niveau C.

**Limites techniques.**

- Lectures par le CPU de résultats du GPU : non reproduites [V, Dolphin].
- Écritures supposées refaites : non vérifiées [V, Xenia].
- Déduplication par adresse et longueur : elle manque les changements de contenu [V, Xenia].

**Validation.** Ce sont des méthodes ; leur validation est celle du niveau C.

### 2.9 Rejeu déterministe de programmes entiers

**Problème résolu.** Enregistrer l'exécution d'un processus, ses entrées non déterministes et l'ordre des accès partagés, pour la rejouer à l'identique, souvent pour le débogage.

| Système | Principe | Coût | Applicabilité à VIper |
|---|---|---|---|
| rr | Espace utilisateur, ptrace, un seul thread à la fois, compteur de branches conditionnelles retirées pour placer les événements asynchrones ; le GPU direct doit être désactivé, et « le plus gros problème est l'appel système ioctl » [V] | ralentissement typique inférieur à 2× [V] | Linux seulement [V] ; ne voit pas la mémoire de périphérique : **non applicable** [D] |
| Chronicle (O'Callahan, 2007) | Outil Valgrind qui enregistre « every memory and register write », plus index et requêtes ; dérivé d'Amber (2006) [V] | environ 300× pour Amber [V] | Débogage, Linux : non applicable [D] |
| Time Travel Debugging (Windows) | Enregistrement en mode utilisateur, rejeu des instructions dans un émulateur ; « dérailleurs » si des données manquent [V] | 10 à 20×, plusieurs Go en quelques minutes [V] | Rejoue le **même binaire** : impossible de changer de version de VIper, et le coût fausse le temps [D] |
| PinPlay | Effets des appels système et ordre des accès partagés (« pinballs ») [V] | environ 98× à l'enregistrement, 11× au rejeu (SPEC2006) [V] | Non applicable [D] |
| Undo LiveRecorder | Traduction binaire, journal des événements non déterministes, threads sérialisés « as if they were running on a uniprocessor » [V] | — | Non applicable [D] |

**Pertinence pour VIper.** Aucun de ces systèmes ne sert : ils rejouent un processus, alors que le niveau C veut rejouer une **interface**, devant une autre version du code [D]. Deux idées restent :

- l'ordre total des événements partagés, enregistré à l'entrée (pinball, compteur de rr) ;
- la sérialisation des threads comme mode de rejeu de référence.

**Réutilisable.** Rien. **Coût.** 0. **Validation.** Sans objet.

### 2.10 Travaux de recherche

- **GPUReplay** (Park et Lin, ASPLOS 2022). Il enregistre l'exécution GPU sous la pile du pilote et la rejoue « without divergence » avec un rejoueur d'environ 50 Ko [V, résumé arXiv]. L'idée : enregistrer au niveau le plus bas qui reste stable entre versions. Pour VIper, ce niveau est D3D12.X plus la mémoire unifiée [D].
- **GLTraceSim** (Sembrant, Carlson, Hagersten, Black-Schaffer, IISWC 2017 ; BSD-3). Des traces apitrace OpenGL sont rejouées par un rendu logiciel sous Pin, qui en tire des traces mémoire pour un modèle de cache et gem5 [V]. **ATTILA** (del Barrio et al., ISPASS 2006) était alimenté par des traces OpenGL de UT2004 et Doom 3 [V2]. Ce sont les précédents du rejeu de traces d'API pour l'étude d'architecture.
- **« 3D Workload Subsetting for GPU Architecture Pathfinding »** (V. M. George, Intel, IISWC 2015) [V, programme de la conférence]. Il regroupe les draws par caractéristiques indépendantes de la microarchitecture et détecte les phases. Il annonce 1,0 % d'erreur moyenne par image sur 717 images et 828 000 draws [V2]. Pour VIper, c'est la méthode pour choisir quels programmes et quels draws capturer au niveau A, plutôt que les 71 programmes listés un par un [D].
- **Accel-Sim** (ISCA 2020, traces SASS NVBit) [V2] et **CRISP** (IISWC 2024, pipeline graphique ajouté à Accel-Sim) [V] : simulation dirigée par traces.
- **Brevet NVIDIA US9477575B2** (2013). Un flux par thread d'application, un thread de rejeu par flux, et un arbitre qui rejoue toujours l'appel de plus petit numéro d'ordre [V]. C'est le rejeu série multithread qu'apitrace appelle `RelayRace`.
- **Variabilité.** Maricq et al., « Taming Performance Variability » (OSDI 2018) estiment le nombre de répétitions nécessaires [V2]. `SetStablePowerState` fixe des horloges plus basses, exige le mode développeur, et « affects the entire system » [V]. NVIDIA rappelle qu'il « does not lock the memory clock » [V]. Le Radeon Developer Panel a un mode d'horloge stable [V]. La méthode statistique est celle de [recherche-mesure.md](recherche-mesure.md), section 8.
- **Découpage par dépendances.** Les deux précédents sont ceux d'apitrace : son analyse de dépendances, retirée faute d'entretien [V2], et `gltrim` [V], dont les chaînes de dépendance sont « potentially unbounded » et qui exige une vérification visuelle.

Aucun article sur le rejeu de charges D3D12.X ou de consoles n'a été trouvé [V, recherche négative].

## 3. Synthèse

| Outil | A | B | C | Licence | Coût d'usage pour VIper (estimé) | Où se valide |
|---|---|---|---|---|---|---|
| RenderDoc | à la main, par l'API Python | une image, substitution de DXIL scriptable, temps par action | non | MIT | 1,5 à 3 j | PC |
| GFXReconstruct | `--dump-resources` d'une action | plusieurs images, mesure en ligne de commande ; substitution D3D12 absente | techniques | MIT | 0,5 à 1 j, plus 3 à 5 j pour un fork | PC ; CI possible |
| PIX | non | une image, compteurs AMD, export C++, `pixtool` | non | propriétaire, gratuit | 1 à 2 j, plus 1 à 4 j selon les options | PC |
| PIX Shader Explorer | non (HLSL et PDB requis) | non | non | propriétaire | — | — |
| Fossilize | non | non | format, isolation | MIT | 3 à 5 j (compilation isolée du corpus) | Mac, CI, PC |
| apitrace | non | non | techniques | MIT | 0 | — |
| `d3d12-replayer` (vkd3d-proton) | modèle direct en calcul | non | non | MIT | inclus dans A | Mac (format), CI WARP, PC |
| Tests VKD3D-Proton, dxil-spirv | méthode (WARP, ULP, corpus privé) | — | — | LGPL-2.1+, MIT | — | CI |
| CI de Mesa | — | modèle de perf et d'attentes | modèle de gouvernance | MIT | 1 à 2 j | Mac, PC |
| Émulateurs | — | — | modèles directs | divers | inclus dans C | — |

## 4. Recommandations par niveau

### 4.1 Niveau A : un shader et ses entrées

**Ce qu'on construit.** Deux pièces :

- une capture par programme dans la couche (diagnostics), extension de `passrec` ;
- une commande de rejeu chronométré dans `viper-probe`.

On ne réutilise aucun outil tiers : `d3d12-replayer` fournit le modèle, et RenderDoc reste l'outil d'inspection à la main [D].

**Deux formes de capture.**

1. **Côté hôte (A1, d'abord).** On enregistre ce que la couche lie pour un dispatch donné :
   - le DXIL traduit et la signature racine hôte (le code de `LARP_ROOT_DUMP` sait l'exporter, `crates/larp-shader/src/emit/host.rs:235` d'après l'[audit](audit.md), Q3) ;
   - les paramètres racine, avec constantes et données utilisateur ;
   - les plages de tas de descripteurs hôte utilisées, chaque vue avec sa ressource ;
   - le contenu des ressources lues et écrites : copies hôte des tampons, textures entières, toutes les sous-ressources vues, sans le recadrage de `passrec` ;
   - les dimensions du dispatch.

   Le rejeu peut alors comparer les traductions **qui gardent l'interface de liaison**. C'est la règle que `shader_replace` vérifie déjà contre `PSV0` [code]. Une variante incompatible reçoit un verdict explicite `incompatible-binding`, jamais un temps.
2. **Côté console (A3, plus tard).** On enregistre :
   - le programme console (`.cdxil`) et ses données utilisateur telles que le titre les a posées ;
   - les enregistrements de descripteurs de 32 octets lus dans la mémoire du titre ;
   - les pages de mémoire du titre qu'ils désignent ;
   - les textures hôte détuilées, puisque le détuilage est un chemin de la couche (`G/texevents.rs`).

   Le rejoueur reconstruit les liaisons pour n'importe quelle traduction, avec le code de conversion des descripteurs de `larp-gpu` extrait en bibliothèque. Pour les programmes de calcul du sous-ensemble des interprètes, l'interprète console du banc différentiel devient une **référence sur données réelles** [D]. C'est le premier test différentiel de VIper sur des entrées du titre. Il tourne sur le PC, et les données ne sortent pas.

**Format.** Un dossier par capture, hors du dépôt :

- `capture.json` reprend les clés de `d3d12-replayer` (`CS`, `RootSignature`, `Resources`, `SRV`, `UAV`, `CBV`, `Sampler`, `RootParameters`, `Dispatch`) et y ajoute :
  - `program` : hachage et étage ;
  - `strategy` et `translator_key` (la clé de cache, `G/shader_cache.rs`) ;
  - `frame` et `submission` ;
  - l'adaptateur et le pilote ;
  - `outputs` : empreinte BLAKE3 de chaque ressource écrite, après l'exécution originale.
- Un fichier binaire par sous-ressource, nommé par son empreinte : les captures successives d'un même programme dédupliquent les textures [D].

Le schéma est versionné. Le lecteur et l'écrivain vivent dans une crate portable (testable sur le Mac) [D].

**Rejeu et mesure.**

- *Préparation.* Session D3D12 persistante, avec les timestamps décrits par l'[audit](audit.md), Q3 (code de référence dans `G/cardzones.rs`).
- *Chronométrage.* K exécutions écartées, puis N mesurées. Chaque dispatch est entouré de deux timestamps et suivi d'une barrière UAV. Les UAV sont restaurés hors de la zone mesurée depuis une copie intacte, comme dans `d3d12-replayer` [V].
- *Ordre des variantes.* Les traductions de `viper-lab translate --emit` sont entrelacées A/B/A/B dans la même session. Statistiques et verdicts suivent [recherche-mesure.md](recherche-mesure.md), sections 8.3 et 8.4.
- *Deux régimes d'horloge* : avec `SetStablePowerState` (mode développeur ; moins de bruit, horloges abaissées) et sans (représentatif) [V/D]. On vérifie une fois que le classement des variantes est le même dans les deux.
- *Étalonnage contre le jeu.* Le temps du rejeu `base` d'un programme se compare à son temps `LARP_CARD_TIMES` en jeu. Un rapport très éloigné de 1 signale une capture non représentative : caches froids, autre taille de travail, concurrence absente [D].

**Validation des sorties.**

- *Stratégies exactes.* Empreinte identique bit à bit à celle de `base`. Le portail du fuzzer prouve l'exactitude sur programmes synthétiques ([06](../06-laboratoire.md), 6.4) ; le rejeu A la vérifie sur entrées réelles [D].
- *Stratégies inexactes.* Nombre de mots différents, écart maximal en ULP, classes concernées (NaN, dénormaux, zéros signés).
- *Contrôle A/A obligatoire par capture.* Deux rejeux de `base` doivent donner la même empreinte. Sinon, la capture est marquée non déterministe (atomiques, écritures concurrentes) et comparée seulement avec tolérance [D].

**Sommets et pixels (A2).** Ce qu'il faut capturer en plus, et pourquoi [D] :

- *Assemblage.*
  - Tampons d'index et de sommets (plages réellement lues), format d'index, topologie, nombres d'instances, sommet de base, disposition d'entrée du flux de pipeline.
  - Beaucoup de programmes console lisent leurs sommets par des chargements de tampon : la plage à capturer vient alors des descripteurs.
- *Rastérisation.* Remplissage, élimination, sens, biais de profondeur, échantillons MSAA, viewport, scissor, bornes de profondeur, masque de quad (`quad_mask`, méthode console, `G/list.rs:2093`) [code].
- *Sortie.*
  - Formats et **contenu initial** des cibles et de la profondeur et du stencil, juste avant le draw : un draw lit ce que les précédents ont écrit.
  - États de mélange, facteur de mélange, masques d'écriture, référence de stencil.
- *Dérivées par pixel.* Elles se calculent sur des quads 2×2 issus de la rastérisation. On rejoue donc le draw entier, jamais un sous-ensemble de pixels. Un scissor aligné sur des coordonnées paires préserve les quads si l'on veut réduire la zone.
- *Lanes auxiliaires et ordre des primitives.* Déterministes sur le même matériel. Les écritures UAV d'un pixel shader sans ROV et les atomiques ne le sont pas : contrôle A/A obligatoire.
- *Mesh.* Les mesh shaders du titre (`dispatch_mesh`) se capturent comme un dispatch, avec l'état de rastérisation.
- *Temps.* Celui d'un draw inclut sommets et rastérisation. On compare des variantes du pixel shader à vertex shader identique. Une variante qui change `discard` ou l'export de profondeur change aussi le test de profondeur précoce : à signaler.

**Pointeurs, mappings, threads, fences.**

- Une capture A ne contient aucun thread ni aucune fence : un dispatch, une liste, une file [D].
- Les adresses GPU hôte n'apparaissent que dans les vues racine : on les rejoue comme ressource et offset, à la manière de RenderDoc [V].
- Les programmes qui lisent la mémoire du titre par adresses brutes (marcheurs de structures de lancer de rayons, `G/memory.rs`) demandent le répertoire de pages et toutes les copies qu'il désigne. On les **exclut de A1** [D].

**Mac, CI, PC.**

| Où | Quoi |
|---|---|
| Mac | crate du format (écriture, lecture, schéma, déduplication) ; captures synthétiques produites à partir des programmes du banc (`the_synthetic_programs_as_a_dump`, [06](../06-laboratoire.md), 6.1) et rejouées par les interprètes ; statistique |
| CI Windows (WARP) | rejeu de captures synthétiques : empreintes de sortie égales à celles des interprètes ; deux rejeux identiques ; aucun temps |
| RX 6700 XT | captures réelles, temps, contrôle A/A, comparaison des stratégies |

**Coût (estimé).**

- A1 : 5 à 9 jours-agent : capture 2 à 4, rejoueur chronométré 3 à 5. L'audit estimait le rejeu d'un vrai programme à « plus de 1 000 lignes » (Q3).
- A2 : 6 à 10.
- A3 : 8 à 15. Le plus gros poste est l'extraction de la conversion des descripteurs hors de `larp-gpu`, crate Windows seulement et très couplée [code].

Une mesure préalable de 0,5 jour : émettre avec `LARP_ROOT_DUMP` la signature racine de chaque stratégie de `viper-lab` sur le corpus, et compter combien diffèrent de `base`. Ce compte dit quelle part des comparaisons A1 suffit à couvrir, avant d'engager A3 [D].

### 4.2 Niveau B : le flux D3D12 après traduction

**Ce qu'on réutilise.** Les outils existants, sans fork, dans cet ordre [D] :

1. **PIX**, parce que `LARP_PIX=1` existe :
   - capture déclenchée à une image donnée, par `PIXBeginCapture` derrière une variable d'environnement (à ajouter) ;
   - puis `pixtool open-capture X.wpix --enable-recreate-at-gpuva save-event-list ev.csv --counters=*` pour le temps et les compteurs par événement ;
   - `perform-single-playback --loop --loop-count=N` pour éprouver la stabilité du rejeu ;
   - `export-to-cpp` pour un rejeu autonome, sans le titre ni VIper.
2. **RenderDoc**, pour la substitution. Le script ouvre la capture et, pour chaque variante de chaque programme :
   - `BuildTargetShader` avec les octets DXIL de la variante ;
   - `ReplaceResource` ;
   - `FetchCounters([EventGPUDuration])` sur plusieurs passes ;
   - `RemoveReplacement`.

   Toutes ces étapes sont vérifiées dans l'API et le code [V].
3. **GFXReconstruct**, pour plusieurs images :
   - capture par `GFXRECON_CAPTURE_FRAMES` ou touche ;
   - `gfxrecon-optimize` (avec `--dxr`, puisque VIper construit des structures de lancer de rayons hôte) ;
   - `gfxrecon-replay --measurement-frame-range a-b --flush-measurement-range --quit-after-measurement-range`, sur plusieurs rejeux ;
   - `--screenshots` pour les empreintes.

**Ce qu'on construit.**

- Des marqueurs ou des noms d'objets portant `<hash>.<étage>` sur les pipelines et les draws hôte. Sans eux, aucun des trois outils ne relie un événement à un programme du titre [D].
- Ensuite, seulement si GFXReconstruct rejoue fidèlement le flux de VIper : un fork qui ajoute la substitution D3D12 par nom de pipeline (3 à 5 jours).

À terme, la substitution passe plutôt par le niveau C : une capture B par variante, produite par un rejeu C sous chaque stratégie (section 4.4).

**Pointeurs et adresses GPU.**

- Le flux hôte n'a d'adresses GPU que dans les vues racine, les vues de sommets et d'index et les structures de lancer de rayons. Les signatures de commande n'ont pas d'argument racine [code].
- Les trois outils traitent ces cas : ressource et offset (RenderDoc) ; carte d'intervalles et valeurs localisées par la structure (GFXReconstruct) ; recréation aux mêmes adresses si le pilote l'accepte (PIX) [V].
- Reste à vérifier :
  - le contenu des enregistrements `DISPATCH_RAYS` indirects (`G/passes.rs:307`) [NV] ;
  - le support de RecreateAt par le pilote de la RX 6700 XT [NV].

**Mappings persistants.** C'est le risque principal.

- VIper garde des copies hôte persistantes et volumineuses de la mémoire du titre (`G/shadow.rs`) et un tas fed en GPU_UPLOAD optionnel (`LARP_FED_GPU_UPLOAD`) [code].
- RenderDoc compare chaque allocation mappée entière à chaque soumission, et déconseille les allocations d'environ 1 Go [V].
- PIX et GFXReconstruct utilisent write-watch [V] ; PIX déplace alors les tas GPU_UPLOAD en mémoire système [V].
- À mesurer à la première capture : durée de capture, taille, temps d'image pendant la capture. Côté PIX, `TrackWrite` est le correctif si le déplacement fausse la mesure [D].

**Files, threads, fences.**

- RenderDoc et PIX sérialisent les files au rejeu [V]. Le temps de chaque événement est réaliste ; le total de l'image ne l'est pas.
- GFXReconstruct rejoue sur un seul thread CPU mais soumet aux vraies files : le chevauchement GPU est en partie préservé [D, à mesurer].
- Avant toute capture B : couper upscalers et génération d'images (bibliothèques de fabricants, files et chaînes d'échange propres), le HUD et les superpositions [D].

**Non-déterminisme.**

- Une capture B fige un état du flux. Les variations de VIper (draws sautés pendant la compilation des pipelines, défauts de pages en retard d'une image) sont capturées telles quelles [D].
- Il faut donc capturer à cache chaud, sans pipeline en cours de création, comme l'exige déjà la [campagne 15](../15-campagne-cache-chaud.md).

**Validation.**

- Empreinte de l'image finale (pixels RGB décodés, à la manière de FifoCI et de piglit) [V].
- Deux rejeux de la même capture doivent donner la même empreinte.
- Une substitution exacte doit laisser l'empreinte inchangée ; une substitution inexacte se résume par MSE ou PSNR et par le nombre de pixels différents [D].
- `--dump-resources` (GFXReconstruct) et `save-resource` (PIX) localisent le premier draw qui diverge [V].

**Mac, CI, PC.**

| Où | Quoi |
|---|---|
| Mac | lecteurs des sorties (CSV de `save-event-list`, JSON de mesures de GFXReconstruct, CSV de temps) testés sur fichiers synthétiques ; agrégation en enregistrements de résultats ([recherche-mesure.md](recherche-mesure.md), 8.2) |
| CI Windows | éventuellement, une capture GFXReconstruct de `viper-probe` sur WARP, pour la mécanique ; demande d'installer l'outil sur le runner, à décider par le propriétaire [NV] |
| RX 6700 XT | toutes les captures de VIper et toutes les mesures |

**Coût (estimé).**

- 2 à 4 jours : marqueurs et noms, capture déclenchée, scripts `pixtool` et RenderDoc, lecteurs des sorties.
- 3 à 5 jours de plus pour le fork GFXReconstruct, si l'essai le justifie.

### 4.3 Niveau C : les opérations reçues avant traduction

**Ce qu'on réutilise.** Aucun outil : des motifs.

- Mémoire suivie par write-watch, en s'appuyant sur `G/watch.rs` [code], comme GFXReconstruct et PIX [V].
- Instantané au début de la fenêtre et invalidation (Xenia).
- Mémoire produite par le GPU non enregistrée (Dolphin).
- Ordre global et relais à témoin (apitrace, brevet NVIDIA).
- Attente de fence au rejeu (GFXReconstruct, apitrace).
- Archive en ajout seul avec CRC et fin tronquée tolérée (Fossilize).
- Provenance dans l'en-tête (Xenia).

**La frontière enregistrée.** Le niveau C se rejoue sur une autre version de VIper seulement si l'on enregistre ce que **le titre** fournit, jamais ce que la couche en déduit (motif de Xenia) [D].

| Classe d'événement | Source | Contenu enregistré |
|---|---|---|
| Appel D3D12.X | points d'entrée `extern "system"` de `larp-gpu` : périphérique, files, fences, allocateurs, listes (66 fonctions dans `G/list.rs`), ressources, descripteurs, pipelines, requêtes ([audit](audit.md), Q4) [code] | numéro d'ordre global, thread, identifiant de l'objet, méthode, arguments copiés en profondeur selon un schéma par méthode ; valeur rendue quand le titre s'en sert |
| Mémoire | pages de 64 Kio écrites par le titre dans les réservations visibles du GPU (étiquettes de `G/regions.rs`), lues au journal de `G/watch.rs` à chaque point de consommation : soumission, annonce d'un détour | empreinte BLAKE3 de la page et contenu si l'empreinte est nouvelle (magasin dédupliqué) |
| Carte mémoire | `XMemVirtualAlloc` et libérations, pages physiques et vues (`crates/larp-hle/src/modules/xmem.rs`) [code] | base, taille, drapeaux, protections, vues |
| Détours | `heapfeed::written`, `wcheap`, `tablefill`, `texevents`, `bvh`, `streamed`, `pager`, `mips`, `bufobj` ([audit](audit.md), Q4) [code] | type et arguments, à leur place dans l'ordre global |
| Présentation et temps | `present`, `GetTimestampFrequency`, horloges | numéro d'image ; horodatage relatif par thread (pour le rejeu cadencé) |

**Pourquoi des pages sales et non les lectures de la couche.**

- `G/shadow.rs` sait ce qu'une soumission lit, mais à sa façon : fenêtres de 4 Mio, prises exactes des vues racine, répertoire et défauts. Cette façon change avec les versions [code].
- Un enregistreur qui ne garderait que ces lectures produirait une capture que la version suivante pourrait lire autrement, puis trouver incomplète [D].
- Les pages écrites par le titre, prises sur toutes les réservations visibles du GPU, forment un sur-ensemble indépendant de la version [D].
- Les pages que VIper écrit lui-même (recopie des écritures des shaders, `Shadow::gpu_writes`) sont produites par la carte. Elles sont marquées dynamiques et exclues, comme les copies EFB chez Dolphin [D]. Il faut alors que le journal de `watch.rs` distingue ces écritures de celles du titre [NV, API du journal non lue en détail].

**Instantané de début.**

- À l'ouverture de la fenêtre, on attend que toutes les files soient inactives, comme GFXReconstruct [V].
- On écrit ensuite toutes les pages engagées des réservations visibles du GPU, dédupliquées et compressées, plus l'état des objets vivants.
- L'état des objets vivants vient d'un **journal de création toujours actif** : créations et destructions, comme RenderDoc hors capture [V]. Ce journal est peu coûteux, puisque les shaders sont dédupliqués par hachage.
- L'état GPU qui n'existe que sur l'hôte (cibles de rendu, historiques temporels) se traite de deux façons [D] :
  - par défaut, il est **mis à zéro** au début du rejeu, puis un pré-roulement de K images précède la mesure ;
  - en option, il est relu et stocké sous forme canonique (texels linéaires par sous-ressource), puis restauré par une fonction de restauration de la couche.

  Le rejeu compare des versions entre elles, pas au jeu original : le pré-roulement suffit si deux rejeux de la même version restent identiques.

**Adresses et pointeurs.**

- Adresse GPU du titre = adresse CPU [code]. Le rejoueur réserve donc chaque plage de la carte mémoire **à la même base** (`VirtualAlloc2` avec base explicite, espaces réservés pour les vues), **avant** de créer le périphérique D3D12 [D].
- Ainsi, aucune adresse écrite par le titre dans sa mémoire n'a à être traduite. C'est l'avantage décisif sur GFXReconstruct et PIX, qui doivent recaler ou recréer [D].
- Les ressources que VIper alloue pour le titre portent aussi des adresses que le titre recopie dans ses descripteurs (`G/resource.rs`, `create_committed`, `create_placed`) [code]. Le rejeu doit donc pouvoir **imposer leur adresse**. C'est un point d'entrée à ajouter dans `resource.rs` [D].
- Une collision avec une DLL du rejoueur ou du pilote est détectée et signalée en clair ; on réserve le plus tôt possible [D, à vérifier sur le PC].
- Les arguments copiés en profondeur sont reconstruits dans une arène. Un pointeur vers la mémoire du titre garde sa valeur d'origine ; un pointeur vers des données propres à l'appel (tableaux sur la pile du titre) est relogé dans l'arène [D].
- Les valeurs rendues que le titre a utilisées, par exemple `gpu_address` (`G/resource.rs:3354`) ou les réponses de `check_feature_support`, sont comparées à l'enregistrement. Un écart est une divergence signalée [D].

**Threads et dépendances.** Chaque bloc porte un numéro d'ordre global (compteur atomique) et son thread, comme dans GFXReconstruct et apitrace [V]. Le rejoueur offre trois modes [D] :

1. **Série** : un thread, tous les blocs dans l'ordre global. C'est la référence de correction.
2. **Relais** : un thread de rejeu par thread enregistré, un témoin passé dans l'ordre global (apitrace `RelayRace` [V]). Encore série, mais l'identité des threads et les caches `thread_local!` de la couche sont préservés [code].
3. **Parallèle** : chaque thread rejoue ses blocs dans son ordre. Les contraintes entre threads sont reconstruites à partir des objets que chaque bloc touche (le `this` et les objets en argument) :
   - un appel sur un objet attend le précédent appel sur le même objet venu d'un autre thread (enregistrement d'une liste avant sa soumission, remise à zéro d'un allocateur après) ;
   - un delta mémoire est rattaché au point de consommation qui l'a pris ;
   - une création précède tout usage.

   C'est une analyse de dépendances au niveau des objets, plus simple que celle des appels d'apitrace et de gltrim [V]. Elle est conservatrice ; sa justesse se vérifie en comparant les sorties du mode parallèle à celles du mode série.

Cadence : **au plus vite**, pour le débit de la couche, ou **enregistrée**, pour reproduire les intervalles du titre par thread et étudier les attentes [D].

**Fences et attentes.**

- Une lecture de fence par le titre (`completed`) se rejoue comme « attendre que la fence du rejeu atteigne la valeur lue ». Les sondages qui n'ont rien appris sont fusionnés. C'est la règle de GFXReconstruct et d'apitrace [V].
- Les attentes du titre sur un événement (`set_event_on_completion`) se rejouent à leur position.
- Les attentes de valeur en mémoire (`wait_value`) et les écritures de fin de pipeline (`write`) sont des appels de liste : la couche les traite comme en jeu [code].

**Non-déterminisme, et un mode de rejeu déterministe de la couche.** Ce qui varie d'une exécution à l'autre à entrée égale [code] :

| Source | Remède en mode déterministe |
|---|---|
| Pipelines hôte faits au premier draw par un thread ; draws sautés pendant ce temps | attendre le pipeline au lieu de sauter le draw ; ou passe de chauffe, puis mesure au second rejeu |
| Défauts de pages du répertoire relus une image plus tard (`G/memory.rs`) | rejouer la liste des pages fautives enregistrée et les préparer d'avance |
| Soumissions anticipées (`late`), relais de recopie | laissés actifs pour mesurer ; coupés pour valider l'exactitude |
| Upscalers, génération d'images, superpositions | coupés |
| Courses du titre (mémoire écrite pendant que le GPU la lit) | inhérentes à la capture ; détectées par le contrôle A/A, signalées et non corrigées |

**Format.** Un dossier par capture, hors du dépôt [D] :

- `manifest.json` :
  - version de format ;
  - commit de VIper et clé du traducteur ;
  - empreinte de l'exécutable du titre : les détours sont par build ;
  - adaptateur, pilote, variables `LARP_*` actives ;
  - carte mémoire, fenêtre d'images.
- `stream.bin` : blocs préfixés par leur taille et leur type, compressés un par un avec zstd, numéro d'ordre et thread dans chaque bloc (modèle `format.h` de GFXReconstruct). Types de blocs :
  - appel ;
  - valeur rendue ;
  - delta mémoire (références au magasin) ;
  - carte mémoire ;
  - détour ;
  - présentation ;
  - début et fin d'instantané.
- `pages.store` : archive en ajout seul, entrées nommées par empreinte BLAKE3, CRC par entrée, fin tronquée tolérée (modèle Fossilize). Elle peut être partagée par plusieurs captures du même titre, comme `kExecuteBlocksFromFile` de GFXReconstruct [V].
- Crates `zstd` et `blake3` ; `blake3` est déjà une dépendance du projet ([audit](audit.md), section 1).

**Ce que mesure le rejeu C, et ses biais.**

- Ce qu'il mesure [D] :
  - le temps CPU de la couche par image (zones Tracy, lignes d'image) ;
  - le temps de la carte par programme (`LARP_CARD_TIMES`) ;
  - le temps d'image ;
  - l'attente entre les listes, mesurée à 15,53 ms par image en jeu (mesuré sur la carte du propriétaire, [README](../README.md)).
- Ses biais :
  - le titre ne tourne plus : moins de contention sur les six cœurs du 5600G, et la couche paraît plus rapide qu'en jeu ;
  - le cadencement « enregistré » et une charge CPU de remplacement, calibrée sur l'occupation mesurée en jeu, réduisent l'écart sans l'annuler [D].

**Validation.** Dans l'ordre [D] :

1. **Structure** : tous les blocs consommés, aucune méthode inconnue, valeurs rendues conformes.
2. **Déterminisme A/A** : deux rejeux de la même version, en mode déterministe, donnent la même empreinte d'image à chaque image. L'empreinte est un BLAKE3 des pixels RGB de l'image présentée, relue seulement dans ce mode, à la manière de FifoCI [V].
3. **Première divergence** : en mode diagnostics, les empreintes des sorties de chaque draw et dispatch d'un programme choisi (mécanique de `passrec`) désignent le premier draw qui diffère. Cela marche entre deux versions comme entre deux rejeux.
4. **Entre versions** : les changements exacts (chemin CPU, traductions exactes) doivent laisser toutes les empreintes inchangées. Les changements inexacts se résument par MSE ou PSNR par image, avec une tolérance par stratégie (modèle PPSSPP `maxMse` [V]).
5. **Contre le jeu** : comparaison en PSNR avec les PNG `LARP_CAPTURE` pris pendant l'enregistrement. C'est un garde-fou, pas une égalité.

**Mac, CI, PC.**

| Où | Quoi |
|---|---|
| Mac | crate portable du format : blocs, magasin, manifeste ; tests d'aller-retour sur flux aléatoires ; construction des dépendances et simulation de l'ordonnanceur (modes série, relais, parallèle, avec preuves d'équivalence sur flux synthétiques) ; générateur de captures synthétiques (« titre de synthèse » qui produit des blocs) |
| CI Windows (WARP) | bout en bout sans données du titre : un test Rust joue un titre de synthèse contre les points d'entrée de `larp-gpu` (périphérique, file, liste, tas de descripteurs avec enregistrements RDNA 2 écrits par le test, dispatch d'un programme synthétique du banc, présentation), l'enregistre, le rejoue, et exige des empreintes identiques entre direct et rejeu |
| RX 6700 XT | enregistrement en jeu, taille réelle, rejeux réels, mesures, contrôles A/A |

**Étapes et coûts (estimés).**

| Étape | Contenu | Jours-agent | Validation |
|---|---|---|---|
| C0 | Comptage à blanc, sans fichier : appels et octets d'arguments par image, pages sales visibles du GPU par image et par soumission, octets nouveaux après déduplication, événements des détours. Décide si le niveau C tient sur le disque et dans la mémoire du PC (16 Go) | 2 à 3 | PC |
| C1 | Crate portable : format, magasin, dépendances, ordonnanceur, titre de synthèse | 4 à 6 | Mac |
| C2 | Enregistreur : schémas d'arguments de la centaine de points d'entrée, abonnement au journal de `watch.rs`, vues gardées, détours, xmem, journal de création, instantané | 12 à 20 | CI, PC |
| C3 | Rejoueur série et relais : carte mémoire aux mêmes adresses, adresses imposées des ressources, objets, arguments, fences, mode déterministe | 10 à 18 | CI WARP, PC |
| C4 | Validation : empreintes d'images, première divergence, rapports agrégés | 3 à 5 | Mac, PC |
| C5 | Rejeu parallèle et cadencé, charge CPU de remplacement | 5 à 10 | PC |
| | **Total** | **36 à 62** | |

Ordre de grandeur pour C0, en supposant 2 000 draws par image ([06](../06-laboratoire.md), seuil `--min-draws`), une dizaine d'appels par draw et 50 octets par appel : environ 1 Mo d'appels par image avant compression [D, hypothèses]. Le volume de mémoire est inconnu ; c'est l'objet de C0.

### 4.4 Comment les niveaux s'alimentent

- **Avant C**, chaque capture A ou B demande de jouer jusqu'au point voulu, une fois par capture. C'est déjà beaucoup mieux qu'aujourd'hui, où chaque mesure demande le trajet [D].
- **Avec C**, le jeu n'est lancé qu'une fois par trajet. Ensuite [D] :
  - un rejeu C avec la capture A active (`passrec` étendu) produit les captures A de tous les programmes voulus ;
  - un rejeu C sous chaque stratégie, capturé par GFXReconstruct ou PIX, produit autant de captures B, sans fork de l'outil ;
  - un rejeu C sur deux commits de VIper mesure la couche elle-même.
- **Choix des captures A.** Les 71 programmes vus dans les listes ([01](../01-etat-des-lieux.md)) se capturent un par un. Au-delà, on sélectionne des représentants par regroupement des draws, comme le subsetting d'Intel, plutôt que de tout capturer [D].

## 5. Garder les données sur le PC

Ce qui suit applique la règle des données. La gouvernance s'inspire des traces restreintes de Mesa et de la suite privée de dxil-spirv [V].

- **Emplacement.** Les captures A, B et C, le magasin de pages et les images de comparaison vivent dans un dossier désigné par variable d'environnement (`LARP_TRACE_DIR`, par exemple). L'écrivain **refuse** d'écrire sous la racine du dépôt, ce qui se vérifie en remontant les dossiers jusqu'à `.git`. Les extensions des captures sont ajoutées à `.gitignore` [D].
- **Sorties.** Les rapports n'écrivent que des nombres, des empreintes (de programme, d'image, de sortie) et les noms de la couche, comme `viper-lab cardtimes` aujourd'hui ([06](../06-laboratoire.md), 6.1) [code]. Les images de différence et les rapports HTML restent locaux.
- **Attentes.** Le seul artefact d'une capture privée qui peut entrer dans le dépôt est un fichier d'attentes. Il contient un nom de capture choisi par le propriétaire, des empreintes et des tolérances, comme le YAML de piglit [V]. Il ne contient aucun contenu.
- **Tâches.**
  - En CI : publiques, bloquantes, sur captures synthétiques.
  - Sur le PC : privées, non bloquantes, lancées par l'agent du propriétaire ; elles ne publient que des agrégats.

  C'est la séparation de Mesa entre traces publiques et restreintes [V].
- **Réseau.** Aucun serveur de rejeu distant :
  - `renderdoccmd remoteserver` écoute sans authentification par défaut [V] ;
  - `--remote-listen` de GFXReconstruct ;
  - l'analyse distante de PIX.

  Les paquets optionnels de l'export C++ de PIX se téléchargent depuis NuGet à la configuration [V] : ce téléchargement ne transporte pas de données de capture [D], mais il se décide.
- **Télémétrie.** Le comportement de PIX en matière de télémétrie n'est pas documenté sur les pages lues [NV]. À vérifier avant d'ouvrir une capture du titre dans PIX.

## 6. Recommandations pour VIper (classées)

1. **Niveau A1 : capture côté hôte d'un dispatch et rejeu chronométré dans `viper-probe`.**
   - Il inclut le garde-fou d'emplacement de la section 5, des empreintes de sortie, le contrôle A/A, le verdict `incompatible-binding`, et l'étalonnage contre `LARP_CARD_TIMES`.
   - C'est le meilleur rapport valeur/coût. Il donne le temps GPU et l'exactitude des stratégies sur entrées réelles, programme par programme, ce que la boucle d'autotuning attend ([recherche-autotuning.md](recherche-autotuning.md)).
   - 5 à 9 jours-agent (estimé), plus 0,5 jour pour compter les signatures racine qui changent selon la stratégie.
2. **Marqueurs et noms portant le hachage du programme dans le flux hôte, puis essai des outils B existants sur une image** : PIX par `LARP_PIX=1` et `pixtool`, RenderDoc avec substitution de DXIL par script, GFXReconstruct sur plusieurs images.
   - Il décide si le niveau B s'emprunte. Il mesure aussi le coût des mappings persistants de VIper sous chaque outil.
   - 2 à 4 jours-agent (estimé), plus le temps du propriétaire.
3. **C0 : comptage à blanc du volume d'un enregistrement C.** Il décide de la faisabilité de tout le niveau C (disque, mémoire, coût d'enregistrement). 2 à 3 jours-agent (estimé).
4. **C1 : crate portable du format, de l'ordonnanceur et du titre de synthèse, avec le test de bout en bout sur WARP en CI.** C'est la partie du niveau C qui se fait entièrement sur le Mac. 4 à 6 jours-agent (estimé).
5. **C2 et C3 : enregistreur et rejoueur série ou relais sur une fenêtre courte, avec le mode déterministe de la couche.** C'est le cœur du niveau C ; il rend les niveaux A et B indépendants du jeu. 22 à 38 jours-agent (estimé).
6. **A2 : sommets, pixels et mesh.** État graphique complet, cibles initiales, contrôle A/A. 6 à 10 jours-agent (estimé).
7. **Compilation isolée du corpus de pipelines à la Fossilize** (`viper-lab compile-pipelines`). Elle donne le temps de compilation du pilote, ses plantages, et la chauffe du cache avant la campagne 15. 3 à 5 jours-agent (estimé).
8. **C4 et C5 : validation par images et rejeu parallèle ou cadencé**, pour mesurer la couche elle-même et son attente entre listes. 8 à 15 jours-agent (estimé).
9. **Substitution D3D12 dans un fork de GFXReconstruct**, seulement si la recommandation 2 montre qu'il rejoue fidèlement VIper et si le niveau C tarde. 3 à 5 jours-agent (estimé).
10. **A3 : capture côté console**, avec la conversion des descripteurs extraite en bibliothèque et l'interprète console comme référence sur données réelles. 8 à 15 jours-agent (estimé).

## 7. Ce qui n'a pas pu être vérifié

- **gitlab.freedesktop.org** a refusé l'outil de lecture (protection anti-robots) : README du replayer de piglit, traces-db, issues. Le code a été lu sur les sources Debian de piglit et un miroir de Mesa ; l'emplacement des tableaux de bord de performance n'est pas vérifié.
- **Licence de PIX** et son **comportement de télémétrie** : textes non trouvés. Licence MIT de `WinPixEventRuntime` : titre du billet seulement.
- **Profilage vivant de Shader Explorer** sur un pipeline DXIL sans source ni PDB : non vérifié. **RDNA 2** n'est pas nommé parmi les architectures de Shader Explorer.
- **RecreateAt** : support par le pilote de la RX 6700 XT et exigence exacte du mode développeur, non vérifiés.
- **GFXReconstruct** :
  - capture d'une application qui charge le runtime Agility (`D3D12SDKVersion` 620 dans `larp.exe`) derrière les DLL mandataires ;
  - rejeu sur WARP ;
  - coût CPU du rejeu monothread sur une image de plus de 2 000 draws.
- **RenderDoc** : support de WARP pour une validation en CI.
- **Format de `resources.bin`** de l'export C++ de PIX, donc la faisabilité d'une substitution dans l'export.
- **Code de VIper non lu en détail** :
  - l'API du journal de `G/watch.rs`, et sa capacité à distinguer les écritures de la couche de celles du titre ;
  - le contenu des enregistrements indirects `DISPATCH_RAYS` (`G/passes.rs:307`) ;
  - la possibilité d'imposer l'adresse d'une ressource dans `G/resource.rs` ;
  - les fonctions d'attente du titre sur les événements de `set_event_on_completion`.
- **Pages illisibles** :
  - le billet d'infrastructure de Dolphin et le wiki de PCSX2 (HTTP 403) ;
  - les miroirs de yuzu (451, certificat) ;
  - dblp et la page « about » de FifoCI (anti-robots) ;
  - quatre PDF rendus en binaire : rr, Amber, Nirvana (VEE 2006), GLTraceSim. La version HTML ar5iv de l'article de rr a été lue.
- **Chiffres de seconde main** : ceux de l'article de subsetting d'Intel (1,0 % d'erreur) et de GT-Pin ne sont vus qu'en extrait.
- **Fichiers sources lus en partie** : les gros fichiers de RenderDoc (`d3d12_device.cpp`, `d3d12_debug.cpp`, `d3d12_replay.cpp`, `d3d12_command_list_wrap.cpp`). L'absence d'autres recalages d'adresses y est déduite des chemins lus, pas prouvée.

## Sources

**VIper** (lus dans ce dépôt) :

- Code : `crates/larp-gpu/src/` (`lib.rs`, `list.rs`, `queue.rs`, `queues.rs`, `fence.rs`, `device.rs`, `descriptor.rs`, `resource.rs`, `watch.rs`, `shadow.rs`, `memory.rs`, `heapfeed.rs`, `wcheap.rs`, `regions.rs`, `rt.rs`, `bvh.rs`, `indirect.rs`, `draw.rs`, `passes.rs`, `pipeline.rs`, `shader_cache.rs`, `shader_replace.rs`, `passrec.rs`, `capture.rs`, `pix.rs`, `host.rs`, `vmcalls.rs`), `crates/larp-hle/src/modules/xmem.rs`, `crates/larp-game/src/hooks.rs`, `apps/larp/src/agility.rs`.
- Documentation : [audit.md](audit.md), [recherche-mesure.md](recherche-mesure.md), [recherche-autotuning.md](recherche-autotuning.md), [06-laboratoire.md](../06-laboratoire.md), [04-architectures-alternatives.md](../04-architectures-alternatives.md), [15-campagne-cache-chaud.md](../15-campagne-cache-chaud.md).

**RenderDoc**
- https://renderdoc.org/docs/behind_scenes/d3d12_support.html
- https://renderdoc.org/docs/behind_scenes/how_works.html
- https://renderdoc.org/docs/behind_scenes/raytracing.html
- https://renderdoc.org/docs/python_api/renderdoc/replay.html
- https://renderdoc.org/docs/python_api/python_module.html
- https://renderdoc.org/docs/python_api/faq.html
- https://renderdoc.org/docs/python_api/renderdoc/counters.html
- https://renderdoc.org/docs/in_application_api.html
- https://renderdoc.org/docs/window/performance_counter_viewer.html
- https://renderdoc.org/docs/how/how_rgp_profile.html
- https://renderdoc.org/docs/how/how_network_capture_replay.html
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_serialise.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_command_queue_wrap.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_command_list_wrap.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_command_list10_wrap.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_debug.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_device.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_replay.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/driver/d3d12/d3d12_counters.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoc/api/app/renderdoc_app.h
- https://github.com/baldurk/renderdoc/blob/v1.x/renderdoccmd/renderdoccmd.cpp
- https://github.com/baldurk/renderdoc/blob/v1.x/LICENSE.md
- https://github.com/baldurk/renderdoc/releases

**GFXReconstruct**
- https://github.com/LunarG/gfxreconstruct/blob/dev/USAGE_desktop_D3D12.md
- https://github.com/LunarG/gfxreconstruct/blob/dev/USAGE_desktop_Vulkan.md
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/format/format.h
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/decode/dx_replay_options.h
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/decode/vulkan_replay_options.h
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/decode/dx12_replay_consumer_base.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/decode/dx12_resource_value_mapper.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/decode/dx12_resource_value_tracker.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/decode/dx12_dump_resources.h
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/graphics/dx12_gpu_va_map.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/encode/d3d12_capture_manager.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/encode/dx12_state_writer.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/framework/encode/capture_manager.h
- https://github.com/LunarG/gfxreconstruct/blob/dev/tools/replay/replay_d3d12_feature.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/tools/optimize/dx12_file_optimizer.cpp
- https://github.com/LunarG/gfxreconstruct/blob/dev/docs/GFXReconstruct%20Architectural%20Principles.md
- https://github.com/LunarG/gfxreconstruct/blob/dev/LICENSES/LICENSE.txt
- https://github.com/LunarG/gfxreconstruct/blob/dev/LICENSES/LICENSE_ThirdParty.txt
- https://gpuopen.com/learn/amd-lunarg-gfxreconstruct-dx12-dxr/

**PIX et D3D12**
- https://learn.microsoft.com/en-us/windows/pix/get-started/programmatic-capture
- https://learn.microsoft.com/en-us/windows/pix/gpu-captures/pixtool
- https://learn.microsoft.com/en-us/windows/pix/gpu-captures/gpu-captures-overview
- https://learn.microsoft.com/en-us/windows/pix/gpu-captures/collect-timing-data
- https://learn.microsoft.com/en-us/windows/pix/gpu-captures/export-to-cpp
- https://learn.microsoft.com/en-us/windows/pix/gpu-captures/debug-shaders
- https://learn.microsoft.com/en-us/windows/pix/gpu-captures/analyze-with-dr-pix
- https://learn.microsoft.com/en-us/windows/pix/shader-explorer/overview
- https://learn.microsoft.com/en-us/windows/pix/shader-explorer/shader-profiling
- https://devblogs.microsoft.com/pix/pix-2610-28/
- https://devblogs.microsoft.com/pix/pix-2101-27/
- https://devblogs.microsoft.com/pix/pix-2501-30-preview/
- https://devblogs.microsoft.com/pix/pix-and-id3d12manualwritetrackingresource/
- https://devblogs.microsoft.com/pix/gpu-captures-how-we-support-placed-and-reserved-resources/
- https://devblogs.microsoft.com/pix/known-issues/
- https://devblogs.microsoft.com/pix/open-sourcing-the-winpixeventruntime-under-mit/ (titre vu en résultat de recherche, texte non lu)
- https://microsoft.github.io/DirectX-Specs/d3d/RecreateAtGpuva-public.html
- https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-setstablepowerstate
- https://developer.nvidia.com/blog/advanced-api-performance-setstablepowerstate
- https://devdrivertools.readthedocs.io/en/stable/

**Fossilize**
- https://github.com/ValveSoftware/Fossilize/blob/master/README.md
- https://github.com/ValveSoftware/Fossilize/blob/master/fossilize_db.cpp
- https://github.com/ValveSoftware/Fossilize/blob/master/fossilize_db.hpp
- https://github.com/ValveSoftware/Fossilize/blob/master/fossilize_types.hpp
- https://github.com/ValveSoftware/Fossilize/blob/master/fossilize_hasher.hpp
- https://github.com/ValveSoftware/Fossilize/blob/master/fossilize.hpp
- https://github.com/ValveSoftware/Fossilize/blob/master/cli/fossilize_replay.cpp
- https://github.com/ValveSoftware/Fossilize/blob/master/cli/fossilize_replay_linux.hpp
- https://github.com/ValveSoftware/Fossilize/blob/master/cli/fossilize_prune.cpp
- https://github.com/ValveSoftware/Fossilize/blob/master/cli/fossilize_synth.cpp
- https://github.com/ValveSoftware/Fossilize/blob/master/LICENSE
- https://www.gamingonlinux.com/2020/05/steam-beta-adds-vulkan-shader-processing/
- https://docs.vulkan.org/features/latest/features/proposals/VK_EXT_shader_module_identifier.html

**apitrace**
- https://github.com/apitrace/apitrace/blob/master/README.markdown
- https://github.com/apitrace/apitrace/blob/master/docs/FORMAT.markdown
- https://github.com/apitrace/apitrace/blob/master/docs/USAGE.markdown
- https://github.com/apitrace/apitrace/blob/master/docs/NEWS.markdown
- https://github.com/apitrace/apitrace/blob/master/specs/stdapi.py
- https://github.com/apitrace/apitrace/blob/master/wrappers/dxgitrace.py
- https://github.com/apitrace/apitrace/blob/master/wrappers/memtrace.cpp
- https://github.com/apitrace/apitrace/blob/master/helpers/d3d12pba.hpp
- https://github.com/apitrace/apitrace/blob/master/helpers/d3d12slab.hpp
- https://github.com/apitrace/apitrace/blob/master/lib/trace/trace_writer_local.cpp
- https://github.com/apitrace/apitrace/blob/master/retrace/retrace_main.cpp
- https://github.com/apitrace/apitrace/blob/master/retrace/retrace_swizzle.cpp
- https://github.com/apitrace/apitrace/blob/master/retrace/dxgiretrace.py
- https://github.com/apitrace/apitrace/blob/master/cli/cli_trim.cpp
- https://github.com/apitrace/apitrace/blob/master/LICENSE
- https://blog.froggi.es/d3d12-apitrace-capture-and-replay/
- https://www.collabora.com/news-and-blog/blog/2021/02/01/trimming-apitrace-workload-captures-for-better-mesa-testing/

**DXVK, VKD3D-Proton, dxil-spirv**
- https://github.com/doitsujin/dxvk/blob/master/README.md
- https://github.com/doitsujin/dxvk/blob/master/dxvk.conf
- https://github.com/doitsujin/dxvk/blob/master/src/util/config/config.cpp
- https://github.com/doitsujin/dxvk/blob/master/LICENSE
- https://github.com/doitsujin/dxvk/releases/tag/v2.7
- https://github.com/doitsujin/dxvk/releases/tag/v3.0
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/README.md
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/docs/single_dispatch_capture.md
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/libs/vkd3d/breadcrumbs.c
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/libs/vkd3d/va_map.c
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/libs/vkd3d/memory.c
- https://github.com/HansKristian-Work/vkd3d-proton/tree/master/tests
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/tests/d3d12_crosstest.h
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/tests/d3d12_test_utils.c
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/tests/test-runner.sh
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/CHANGELOG.md
- https://github.com/HansKristian-Work/vkd3d-proton/blob/master/COPYING
- https://github.com/HansKristian-Work/d3d12-replayer
- https://github.com/HansKristian-Work/d3d12-replayer/blob/master/d3d12_replayer.cpp
- https://github.com/HansKristian-Work/dxil-spirv/blob/master/README.md
- https://github.com/HansKristian-Work/dxil-spirv/blob/master/test_shaders.py
- https://www.gnu.org/licenses/license-list.html

**CI de Mesa et rejeu de traces**
- https://docs.mesa3d.org/ci/index.html
- https://docs.mesa3d.org/ci/local-traces.html
- https://sources.debian.org/data/main/p/piglit/0.0~git20261028.577cd305d-1/replayer/README.md
- https://sources.debian.org/src/piglit/ (`framework/replay/image_checksum.py`, `query_traces_yaml.py`, `download_utils.py`, `tests/replay.py`)
- https://fuchsia.googlesource.com/third_party/mesa/+/refs/heads/main/src/gallium/drivers/llvmpipe/ci/traces-llvmpipe.yml
- https://fuchsia.googlesource.com/third_party/mesa/+/refs/heads/main/src/freedreno/ci/restricted-traces-freedreno.yml
- https://fuchsia.googlesource.com/third_party/mesa/+/refs/tags/mesa-22.3.0-rc3/src/freedreno/ci/gitlab-ci.yml
- https://fuchsia.googlesource.com/third_party/mesa/+/refs/heads/main/.gitlab-ci/piglit/piglit-traces.sh
- https://android.googlesource.com/platform/external/mesa3d/+/1d75595da4a/.gitlab-ci/tracie/README.md
- https://docs.rs/crate/gpu-trace-perf/latest

**Émulateurs**
- https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/Core/FifoPlayer/FifoDataFile.h
- https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/Core/FifoPlayer/FifoDataFile.cpp
- https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/Core/FifoPlayer/FifoRecorder.h
- https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/Core/FifoPlayer/FifoRecorder.cpp
- https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/Core/FifoPlayer/FifoPlayer.cpp
- https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/VideoCommon/TextureCacheBase.cpp
- https://github.com/dolphin-emu/fifoci
- https://github.com/dolphin-emu/fifoci/blob/master/fifoci/runner/__main__.py
- https://github.com/dolphin-emu/fifoci/blob/master/fifoci/frontend/importer.py
- https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/GSDump.cpp
- https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GSDumpReplayer.cpp
- https://github.com/PCSX2/pcsx2/blob/master/pcsx2-gsrunner/Main.cpp
- https://github.com/PCSX2/pcsx2/blob/master/pcsx2-gsrunner/test_run_dumps.py
- https://github.com/PCSX2/pcsx2/blob/master/pcsx2-gsrunner/test_check_dumps.py
- https://github.com/xenia-project/xenia/blob/master/src/xenia/gpu/trace_protocol.h
- https://github.com/xenia-project/xenia/blob/master/src/xenia/gpu/trace_writer.cc
- https://github.com/xenia-project/xenia/blob/master/src/xenia/gpu/trace_player.cc
- https://github.com/xenia-project/xenia/blob/master/src/xenia/gpu/shared_memory.cc
- https://github.com/xenia-project/xenia/blob/master/src/xenia/gpu/primitive_processor.cc
- https://github.com/xenia-project/xenia/blob/master/src/xenia/gpu/trace_dump.cc
- https://github.com/xenia-project/xenia/blob/master/tools/gpu-trace-diff
- https://github.com/xenia-project/xenia/blob/master/LICENSE
- https://github.com/RPCS3/rpcs3/blob/master/rpcs3/Emu/RSX/Capture/rsx_capture.cpp
- https://github.com/RPCS3/rpcs3/blob/master/rpcs3/Emu/RSX/Capture/rsx_replay.h
- https://github.com/RPCS3/rpcs3/blob/master/rpcs3/Emu/RSX/Capture/rsx_replay.cpp
- https://github.com/hrydgard/ppsspp/blob/master/GPU/Debugger/Record.cpp
- https://github.com/hrydgard/ppsspp/blob/master/GPU/Debugger/Playback.cpp
- https://github.com/hrydgard/ppsspp/blob/master/docs/frametest.md
- https://github.com/stenzek/duckstation/blob/master/src/core/gpu_dump.h
- https://github.com/ps1dev/standards/blob/main/GPUDUMP.md
- https://github.com/azahar-emu/azahar/blob/master/src/core/tracer/citrace.h
- https://github.com/azahar-emu/azahar/blob/master/src/core/tracer/recorder.cpp

**Rejeu déterministe de programmes**
- https://ar5iv.labs.arxiv.org/html/1705.05937 (O'Callahan et al., « Engineering Record And Replay For Deployability », 2017)
- https://rr-project.org/
- https://lwn.net/Articles/231901/
- https://robert.ocallahan.org/2007/04/chronicle-released_23.html
- https://robert.ocallahan.org/2006/12/new-approach-to-debugging_27.html
- https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/time-travel-debugging-overview
- https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/time-travel-debugging-troubleshooting
- https://www.intel.com/content/www/us/en/developer/articles/troubleshooting/pinplay-faq.html
- https://docs.undo.io/TechnicalDetails.html

**Recherche**
- https://arxiv.org/abs/2105.05085 (Park et Lin, GPUReplay, ASPLOS 2022)
- https://github.com/uart/gltracesim (GLTraceSim, IISWC 2017)
- https://hgpu.org/?p=2152 (ATTILA, ISPASS 2006)
- https://iiswc.org/iiswc2015/program2015.html (George, « 3D Workload Subsetting for GPU Architecture Pathfinding » ; Kambadur et al., GT-Pin)
- https://engineering.purdue.edu/tgrogers/publication/khairy-isca-2020 (Accel-Sim)
- https://engineering.purdue.edu/tgrogers/publication/pan-iiswc-2024 (CRISP)
- https://patents.google.com/patent/US9477575B2
- https://www.usenix.org/conference/osdi18/presentation/maricq
