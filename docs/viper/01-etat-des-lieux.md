# 1. État des lieux : où part le temps sur une RX 6700 XT

Ce document reprend le premier audit de performance de VIper (base auditée : `main` à `6b5c936`, larp-amd 4.6.1), avec les chiffres corrigés depuis (voir [09-journal-des-pistes.md](09-journal-des-pistes.md), section « Corrections »), puis les mesures de la première campagne sur la machine du propriétaire, qui remplacent les estimations là où elles existent.

**La première campagne de mesure a eu lieu.** Le 9 décembre 2026, sur la RX 6700 XT du propriétaire (Ryzen 5 5600G, 16 Go, pilote 32.0.21045.29003), avec le build `dev` à `bd18db8`. Ses fichiers sont sur la branche `viper/results/2026-12-09-rx6700xt`, dossier `results/`. Ses réserves, à garder à côté de chaque chiffre qui en vient : la session en jeu a tourné pendant que **26 576 à 36 557 pipelines restaient en file de compilation** (trois workers en arrière-plan, processeur à 6 cœurs) et avec `LARP_CARD_TIMES` et le panneau F9 actifs ; ce n'est **pas une référence** (`results/05-card-times.md`). Le build mesuré n'avait ni l'élargissement par défaut de `39f0e9aeb156a61c` sur AMD, ni le signal anticipé de la fence de copie, ni le tas alimenté en mémoire de carte, ni la correction des opérations demi-flottant natives : tous sont arrivés dans `dev` après `bd18db8`. La seconde campagne, à cache chaud, est préparée dans [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md).

Chaque chiffre porte sa provenance :

- **mesuré sur la carte du propriétaire** : première campagne, build `bd18db8`, avec ses réserves ;
- **mesuré par d'autres** : la mesure vient d'une issue, d'une pull request (PR) ou d'une discussion publique, avec la carte et la personne quand elles sont connues ; elle n'a pas été reproduite ici ;
- **estimé** : calcul fait ici à partir de mesures ;
- **lecture du code** : déduit du code source, sans exécution.

Les numéros de ligne (`lower.rs:5332`, etc.) sont ceux de l'arbre audité (`6b5c936`) ; ils ont bougé depuis. Le nom de fonction cité à côté, quand il y en a un, est la référence stable.

## 1.1 Verdict

60 FPS natifs en monde ouvert ne sont pas atteignables sur cette carte par la seule optimisation de la couche, dans son état actuel. La file graphique de la carte dépasse à elle seule les 16,67 ms d'une image à 60 FPS, et l'image mesurée en dépasse le double :

| Grandeur | Valeur | Provenance |
|---|---|---|
| Image, médiane de 46 rapports (profil Series S, 1080p, FSR Équilibré, plafond 60, génération d'images coupée) | 45,55 ms, soit 21,95 FPS | mesuré sur la carte du propriétaire (`results/05-card-times.md`), pendant la compilation des pipelines |
| Travail de la file graphique par image | 31,03 ms | mesuré sur la carte du propriétaire |
| Temps entre les listes de la file graphique | 15,53 ms | mesuré sur la carte du propriétaire ; ce qu'il signifie : 1.2 d |
| File graphique du GPU, RX 6700 XT, ville, 7 500 à 9 000 draws | 29 à 35 ms | mesuré par d'autres, `LARP_CARD_TIMES`, PR larp-amd 832 et 911 (profil Series X) |
| Thread principal du titre, Ryzen 5700X | 2,5 à 3 µs par draw, soit 20 à 27 ms à 8 000–9 000 draws | mesuré par d'autres, PR larp-amd 248 ; non mesuré sur le Ryzen 5 5600G |
| Meilleur résultat publié, toutes cartes | environ 45 FPS (RTX 5090) ; 49 à 59 FPS (Ryzen 9800X3D + RX 7900 XTX à 720p, GPU hors jeu) | mesuré par d'autres, discussion upstream 1377, PR upstream 2837 |

Un « draw » est un appel de dessin soumis par le titre ; la session mesurée en comptait 7 791 par image en médiane. Les ~30 FPS observés par le propriétaire avant VIper ne sont pas le plafond du jeu : avec `frame_rate = 60`, les RX 6700 XT en profil Series S à 1080p restent à 26–36 FPS (mesuré par d'autres, issues 321, 369 et 214). Les 21,95 FPS de la campagne sont plus bas, ce qu'expliquent au moins en partie la compilation en arrière-plan et l'instrumentation ; la référence à cache chaud reste à prendre ([15](15-campagne-cache-chaud.md), étape 1).

## 1.2 Pourquoi une RX 6700 XT fait à peine mieux qu'une Series S

Matériel (sources dans l'annexe [research-architectures.md](research-architectures.md), partie A) :

| | Xbox Series S | RX 6700 XT | Rapport carte/console |
|---|---|---|---|
| Architecture | RDNA 2 | RDNA 2 (Navi 22, `gfx1031`) | — |
| Compute units (CU) | 20 à 1,565 GHz | 40 à 2,424 GHz (game), 2,581 GHz (boost) | — |
| Débit de calcul | — | — | ×3,10 (game) à ×3,30 (boost) |
| Bande passante mémoire | 224 Go/s (pool de 8 Go) | 384 Go/s | ×1,71 |

La console et la carte ont la même architecture. À travail égal, si la console consomme ses 33,3 ms (30 FPS), la carte devrait tenir entre **10,7 ms** (travail entièrement limité par le calcul) et **19,4 ms** (entièrement limité par la mémoire) ; c'est un calcul, détaillé dans [02-modele-de-performance.md](02-modele-de-performance.md). Sa file graphique travaille 31,03 ms par image (mesuré sur la carte du propriétaire). L'écart est le surcoût de la traduction et de la couche. Il se décompose en quatre postes.

### a. Le code traduit exécute environ deux fois plus d'instructions que le code console

**Mesuré sur la carte du propriétaire** (`results/06-offline.md`), deux grandeurs :

- Sur tout le dump de la session (19 045 programmes, dont 19 040 traduits et identiques à l'octet près au DXIL capturé) : **2,41 instructions DXIL par instruction console** (90 776 526 pour 37 725 617). Le DXIL n'est pas du code machine : c'est un indicateur.
- Sur douze programmes choisis (sept de calcul, cinq pixel), compilés pour `gfx1031` par Radeon GPU Analyzer 2.15 :

| Total sur douze programmes | console | hôte | facteur |
|---|---:|---:|---:|
| instructions | 127 619 | 276 961 | 2,17 |
| vectorielles | 48 122 | 192 031 | 3,99 |
| scalaires | 76 318 | 73 603 | 0,96 |
| lectures de lane | 2 352 | 9 727 | 4,14 |
| instructions de scratch | 0 | 9 049 | — |
| VGPR alloués | 1 002 | 1 774 | 1,77 |
| SGPR alloués | 1 098 | 1 076 | 0,98 |

Ces douze programmes sont un échantillon choisi, pas pondéré par le temps de la carte ; le facteur ne se transpose pas tel quel à la scène.

Mesuré par d'autres sur RDNA 2 avec le compilateur Windows d'AMD (Radeon GPU Analyzer, cible `gfx1030`, RX 6950 XT ; commentaire de BiggestLarper187 sur la PR upstream 1396), sur les 18 shaders de calcul les plus lourds d'une scène, à un état plus ancien du traducteur :

| | console | hôte | facteur |
|---|---:|---:|---:|
| instructions | 199 063 | 536 833 | 2,7 |
| scalaires `s_` | 96 879 | 175 036 | 1,8 |
| vectorielles `v_` | 97 293 | 350 238 | 3,6 |
| comparaisons | 14 124 | 69 261 | 4,9 |
| sélections | 6 475 | 63 509 | 9,8 |
| `min` non signés (bornes) | 22 | 19 360 | — |
| lectures de lane | 2 839 | 44 298 | 15,6 |
| chargements | 16 162 | 31 747 | 2,0 |

Les deux mesures s'accordent sur l'inflation vectorielle (×3,6 et ×3,99) et divergent sur les scalaires (×1,8 contre ×0,96) et les lectures de lane (×15,6 contre ×4,14) : échantillons et états du traducteur différents (le second inclut les PR larp-amd 833 et 911), sans que cette mesure permette de dire lequel des deux pèse. Pour les pixel shaders : ×1,73 en médiane (mesuré par d'autres avec RADV, le pilote Vulkan libre de Mesa, PR upstream 1396). L'audit en tirait un facteur pondéré `k ≈ 2,3` (estimé) ; la mesure du propriétaire donne ×2,17 sur son échantillon, du même ordre.

D'où viennent les instructions en trop (code : `crates/larp-shader/src/emit/lower.rs`) :

- **Produit « legacy »** (`v_mul_legacy_f32`, pour lequel 0 × x = 0 quel que soit x) : 1 instruction console, 3 à 6 opérations sur l'hôte selon la forme ([03-traducteur.md](03-traducteur.md), 3.2.6). **13,55 % des instructions console du dump** (5 117 182 sur 37 775 593, compte statique : chaque programme une fois, quel que soit son usage ; mesuré sur la carte du propriétaire, `results/06-opcodes.md`) ; mesuré par d'autres : 9,5 % des 18 shaders ci-dessus, environ 58 000 comparaisons et sélections en trop, et −12,7 % d'instructions, environ −10 % de temps GPU en supprimant toutes les gardes (variante inexacte, PR upstream 1511). **Le compilateur AMD ne replie aucun idiome** en `v_mul_legacy_f32` : aucun listing des huit programmes prioritaires, ni des sondes 50 à 52, ni des programmes synthétiques n'en contient (mesuré sur la carte du propriétaire, mode par défaut de RGA et compilateur `amdxc64.dll` installé). Les leviers restants sont dans le traducteur : preuves (`LARP_LEGACY_MUL_PROOFS`, exact) et mode gardé (`LARP_FAST_LEGACY_MUL=guarded`, inexact), [03-traducteur.md](03-traducteur.md), 3.5.
- **Produit-somme fusionné** (`v_fma_f32`, `v_fmac_f32`) : 14,5 % des instructions console du dump (même mesure). Le traducteur l'émet en `FMad`, que le DXIL ne garantit pas fusionné ; le pilote du propriétaire **ne l'a pas fusionné** dans les sondes 3 et 34 (le listing montre `v_mul_f32` et `v_add_f32`) : une instruction console en devient deux, et le dernier bit peut différer de la console. `LARP_FMA_FORM` existe pour chercher une forme que le pilote fusionne.
- **Bornes et adresses autour des lectures** : chaque accès tampon reçoit un `min` sur son offset (`shader.rs:495`), chaque vue un chargement de décalage (`lower.rs:10025`), chaque descripteur un index relu dans une liste puis borné (`heap_slot`, `lower.rs:10221` ; `heap_handle`, `shader.rs:711`). La console, elle, lit un pointeur dans un registre scalaire.
- **Chargements scalaires devenus vectoriels** : la console charge constantes et descripteurs une fois par wave dans des registres scalaires ; les lectures de tables par `rawBufferLoad` deviennent des chargements par lane quand le compilateur AMD ne prouve pas l'uniformité (3 → 42 chargements vectoriels sur un pixel shader type, mesuré par d'autres, PR upstream 1396). Une *wave* est le groupe de 32 ou 64 threads qu'un SIMD exécute ensemble ; une *lane* est un de ces threads. La calibration du modèle de divergence sur la carte du propriétaire suggère que le compilateur AMD ne garde pas scalaires les lectures uniformes de vues en lecture seule (le modèle suit mieux les VGPR quand il les suppose divergentes : 6.1 de [06-laboratoire.md](06-laboratoire.md)) ; c'est un indice, pas une mesure.
- **f16** : dans l'arbre audité, chaque conversion f32 → f16 coûtait environ 40 opérations entières (`f16_bits`, `lower.rs:5133`). Depuis l'intégration de la PR larp-amd 833 dans `dev`, c'est 22 ou 23 opérations, ou une seule quand la sonde de démarrage prouve la conversion native. Sur la carte et le pilote du propriétaire, **la sonde de conversion native échoue** (`native_half=false`, test `native_half_rounds_intermediate_results_on_rdna2` en échec), alors que le build mesuré activait quand même les opérations demi-flottant natives (`native_half_ops=true`) : corrigé depuis (`a847872`), elles exigent maintenant la sonde.

### b. Sur quelques shaders, l'allocation de registres du compilateur AMD s'effondre

Mesuré sur la carte du propriétaire (RGA, `gfx1031`, build `bd18db8`) : `39f0e9aeb156a61c` passe de 49 VGPR (registres vectoriels) sur console à 256 sur l'hôte, alloue 4 304 octets de scratch et fait 5 992 lectures de lane contre 1 997 ; `7a071f906f98311b` et `6697dff15287e544` passent de 112 à 256 VGPR. Mesuré par d'autres (RGA, RDNA 2, avant la PR 911) sur le même `39f0e9aeb156a61c` : 64 VGPR console, 104 SGPR sur 106, 2 784 octets de débordement, 25 352 `v_readfirstlane` contre 1 989 ; `6697dff15287e544` : 3,6 Kio de débordement par lane (PR larp-amd 911). L'écart 49 contre 64 VGPR console n'est pas expliqué (hypothèse : registres utilisés contre registres alloués par granule). Le compilateur n'a plus de registres scalaires, gare les valeurs scalaires dans des registres vectoriels et les relit à chaque bloc.

À 256 VGPR il ne reste que **2 waves de 64 lanes** (4 de 32) résidentes par SIMD, contre 8 (16 de 32) à 64 VGPR. Formule publiée par AMD et confirmée par LLVM et Mesa : W = min(16, ⌊R / VGPR⌋), avec R = 512 en wave64 et 1 024 en wave32. Le nombre de waves disponibles pour masquer la latence mémoire est divisé par quatre. (Une première version de l'audit disait « une seule wave » : c'était faux, voir le journal.)

Un levier existe depuis : `LARP_AMD_WIDEN` prend les branchements autour du descripteur joint de `39f0e9aeb156a61c` pour toute la wave au lieu d'un handle non uniforme. Mesuré par l'auteur du fork `missionaryj/lisan-al-gaib` sur RX 7700 XT : 1,20 → 0,74 ms par image, sauts par lane 6 281 → 28, lectures et écritures de scratch 8 882 → 4 272. Porté dans `dev` (`4c382d4`), actif par défaut ; **le build mesuré ne l'avait pas**.

### c. Les deux shaders d'ombres ne dominent pas sur cette carte

Mesuré par d'autres sur RX 6650 XT, profil Series S, 1080p (issue larp-amd 717) : avec `directional_shadow_quality` à sa valeur par défaut, `7a071f906f98311b` passe de 1,6 à 20,7 ms et `39f0e9aeb156a61c` de 2,0 à 13,7 ms par image, soit environ 30 ms à eux deux. C'était le goulot classé premier par l'audit.

**Mesuré sur la carte du propriétaire, même profil, même valeur de `directional_shadow_quality` : réfuté pour cette configuration.** `39f0e9aeb156a61c` prend 1,03 ms par image (présent dans les 46 rapports) ; `7a071f906f98311b` et `6697dff15287e544` n'apparaissent dans aucune liste des programmes les plus lourds (un rapport liste ses quarante genres de travail les plus lourds et les trente programmes de draws les plus lourds). Les programmes les plus lourds de la session :

| Programme | ms par image (médiane) |
|---|---:|
| `456f02b52910aabc` (pixel) | 1,55 |
| `39f0e9aeb156a61c` (calcul) | 1,03 |
| `915ed81ea580a276` (calcul) | 0,65 |
| `6d7fe7745ab9c6d8` (calcul) | 0,55 |
| `43e24028d4a1faef` (pixel) | 0,42 |

Les 71 programmes qui apparaissent dans les listes font, en somme de leurs médianes, environ 14,3 ms par image : 5,0 ms pour 19 programmes de calcul, 8,3 ms pour 46 pixel, 1,0 ms pour 6 mesh (calculé sur `results/05-cardtimes.json` ; une somme de médianes n'est pas la médiane d'une somme, c'est un ordre de grandeur). Le reste de la file vient de programmes absents des listes et du travail propre de la couche (d).

### d. Le reste : travail propre de la couche et attentes de la carte

Travail propre de la couche sur la file graphique, mesuré sur la carte du propriétaire (médianes, ms par image) : construction des structures de lancer de rayons 0,94 ; textures de profondeur et leurs jumeaux 0,61 ; début de liste avant un draw ou un dispatch 0,54 ; copie de présentation 0,43 ; envois dans les objets texture 0,42 ; copies retour derrière les listes 0,20. Soit environ 3,1 ms (somme de médianes).

**Temps entre les listes : 15,53 ms par image** (mesuré sur la carte du propriétaire), dont 9,02 ms où la soumission suivante n'était pas encore envoyée, 4,98 ms où elle était envoyée et pas commencée (dont 4,39 ms derrière une attente de la file de copie) et 1,45 ms entre les listes d'une même soumission. Ce que chaque catégorie mesure dans le code : [14-soumission-anticipee.md](14-soumission-anticipee.md), 14.2. **Ce que ce chiffre ne dit pas** : « travail + temps entre listes = image » est une identité sur l'horloge de la file ; que la carte soit inactive un tiers de l'image ne montre pas qu'elle est sur le chemin critique. La grandeur qui décide est le temps que le titre passe à attendre la carte (W), que `viper-lab cardtimes` calcule depuis `dev` et qui **n'a pas encore été mesuré** ([15](15-campagne-cache-chaud.md), étape 2).

Autres postes, inchangés depuis l'audit :

- Passes GPU ajoutées par la couche : comparaison par hachage des plages écrites par les shaders (`host.rs:3321`), copies de « jumeaux » de profondeur (`host.rs:2764`).
- File graphique fragmentée : l'audit estimait 4 à 5 `ExecuteCommandLists` et 6 à 8 `Signal` par soumission ; l'étude du chemin CPU a révisé ce compte à 3 à 5 `ExecuteCommandLists` et 4 à 5 `Signal` (estimé, [05-chemin-cpu.md](05-chemin-cpu.md), section 5.4).
- VRAM : une carte de 12 Go se remplit en profil Series S (11,2 à 11,8 Go dédiés plus 1,4 à 1,8 Go partagés, mesuré par d'autres sur RX 6750 XT, issue 656). Non mesuré sur la carte du propriétaire.

### Décomposition d'une image sur la RX 6700 XT

| Poste | ms par image | Provenance |
|---|---:|---|
| Image | 45,55 | mesuré sur la carte du propriétaire (pendant la compilation, instrumentée) |
| Travail de la file graphique | 31,03 | idem |
| dont programmes listés (somme des médianes de 71 programmes) | ~14,3 | calculé sur la mesure |
| dont travail propre de la couche listé | ~3,1 | calculé sur la mesure |
| Temps entre les listes | 15,53 | mesuré ; sa part sur le chemin critique : inconnue (W) |
| Préparation des soumissions sous le verrou (`ms preparing`) | 4,80 | mesuré ; temps CPU, dans « not yet sent » |
| Travail GPU du moteur, s'il tournait en natif sur cette carte | 10,7 à 19,4 | estimé (modèle, [02](02-modele-de-performance.md)) |

Loi d'Amdahl côté GPU : les optimisations exactes mesurées par d'autres retirent environ 1,3 ms (sortie de boucle, RX 6700 XT, PR larp-amd 911, déjà dans le build mesuré) plus 2,5 à 6 % sur les shaders de collecte (garde legacy à une comparaison, RDNA 2). Le remplacement des deux shaders d'ombres, que l'audit chiffrait à une vingtaine de millisecondes, vaut au plus 1,03 ms sur cette carte. Les gains restants sont répartis : par opération (produit legacy, produit-somme) sur tous les programmes, et dans les attentes de la carte si W montre qu'elles sont sur le chemin critique.

## 1.3 Goulots classés

Classés par poids mesuré sur la carte du propriétaire quand il existe. Une opération présente dans 13,55 % des instructions console de tous les programmes passe avant un programme qui vaut 1 ms ; mais ces parts sont statiques (chaque programme compté une fois) et leur poids en temps reste à mesurer.

| # | Goulot | Où | Coût | Preuve | Gain possible | Confiance | Risque |
|---|---|---|---|---|---|---|---|
| 1 | Gardes du produit legacy | `lower.rs` (`legacy_mul`) | 13,55 % des instructions console, 3 à 6 opérations pour 1 ; aucun idiome replié par le pilote | mesuré sur la carte du propriétaire (opcodes, listings) | exact : `LARP_LEGACY_MUL_PROOFS` ; inexact : `LARP_FAST_LEGACY_MUL=guarded` (−11,7 % de temps GPU sur les programmes mesurés, RX 7700 XT, mesuré par l'auteur de `lisan-al-gaib`) ; sur cette carte : inconnu | élevée sur la part, inconnue sur le gain | nul en exact ; taches possibles en gardé |
| 2 | Produit-somme fusionné compilé non fusionné | `lower.rs` (`FMad`) | 14,5 % des instructions console ; deux instructions hôte pour une, dernier bit différent | mesuré sur la carte du propriétaire (opcodes ; sondes 3 et 34) | inconnu : `LARP_FMA_FORM` cherche une forme fusionnée | moyenne | inexact dans toutes les formes sauf si le pilote fusionne |
| 3 | Attentes de la carte entre les listes | `host.rs` (soumission), file de copie | 15,53 ms par image, dont 9,02 non envoyées et 4,39 derrière la file de copie | mesuré sur la carte du propriétaire, pendant la compilation ; W non mesuré | borné par W ; `LARP_FED_GPU_UPLOAD` (4,8 → 1,9 ms d'attente de copie sur RX 7700 XT, mesuré par l'auteur de `lisan-al-gaib`) | faible tant que W n'est pas mesuré | moyen à élevé ([14](14-soumission-anticipee.md)) |
| 4 | Inflation vectorielle générale | `lower.rs`, `structure.rs` | ×3,99 d'instructions vectorielles, ×4,14 de lectures de lane (12 programmes) | mesuré sur la carte du propriétaire (RGA) | formes G, D, I, `LARP_WAVE_FLOW` ([03](03-traducteur.md)) ; gain inconnu | moyenne | moyen |
| 5 | Programmes lourds | `456f02b52910aabc` (1,55 ms), `39f0e9aeb156a61c` (1,03 ms, 256 VGPR, 4 304 octets de scratch), `915ed81ea580a276` (0,65 ms) | ~3,2 ms à eux trois | mesuré sur la carte du propriétaire | `LARP_AMD_WIDEN` sur `39f0e9aeb156a61c` (−0,46 ms sur RX 7700 XT, mesuré par l'auteur de `lisan-al-gaib`) ; remplacement HLSL par programme | élevée sur le coût | faible (un remplacement se désactive fichier par fichier) |
| 6 | Travail propre de la couche | structures de lancer de rayons, jumeaux de profondeur, copies | ~3,1 ms listés | mesuré sur la carte du propriétaire | inconnu sans profil | moyenne | moyen |
| 7 | VRAM saturée sur 12 Go | `cardmem.rs:246`, `mips.rs:1708`, seuils à 10 Gio (`pager.rs:218`) | débordement en mémoire partagée | mesuré par d'autres, issue 656 | élevé en cas de débordement : essayer `LARP_KEPT_MIPS_MB=512` | moyenne | faible |
| 8 | Passe de comparaison sur la carte | `host.rs:3321`, `draw.rs:3352` (vue racine = tout le tampon) | jusqu'à 1 446 morceaux (89 Mo) rapatriés par image | commentaire du code | inconnu sans profil | faible | élevé : écritures manquées |
| 9 | Verrous par draw | `draw.rs:4902`, `descriptor/host.rs:1740`, `descriptor.rs:1514` | environ 974 ns par regard de sampler et par thread quand huit threads ne font que prendre le verrou global (estimé) ; le chiffre publié d'abord, 121,7 ns, était un temps mural divisé par threads × appels, mal lu ([09](09-journal-des-pistes.md), 9.5) | microbenchmark sur le CPU du propriétaire, dispositif sans les coûts réels (pas de lecture de l'enregistrement, 16 emplacements en L1, jamais écrits) | environ 3,2 ns par regard et par thread avec le chemin rapide (`LARP_OPT_SAMPLER_STANDS`) dans le même dispositif (estimé ; publié d'abord comme 0,4 ns) ; sans contention, environ 12 ns gagnés par regard (mesuré sur le Mac, non représentatif) ; en jeu : non mesuré, l'A/B en jeu tranche ([16](16-campagne-laboratoire.md)) | faible sur le gain | faible |
| 10 | Deux shaders d'ombres directionnelles | `7a071f906f98311b`, `39f0e9aeb156a61c` | ~30 ms sur RX 6650 XT (mesuré par d'autres, issue 717) ; **1,03 ms et absent des listes sur la RX 6700 XT** | mesuré sur la carte du propriétaire | au plus 1,03 ms ici | élevée : piste réfutée pour cette configuration | — |

Les goulots CPU de l'audit (file fragmentée, verrous par draw) ont reçu un traitement (`LARP_OPT_CARD_CLOCK`, `LARP_OPT_SAMPLER_STANDS`) : voir [05-chemin-cpu.md](05-chemin-cpu.md). L'ordre des travaux qui en découle est dans [08-feuille-de-route.md](08-feuille-de-route.md).

## 1.4 Remarque trouvée en passant

Dans l'arbre audité (`main` à `6b5c936`), `docs/environment-variables.md` décrivait `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES`, `LARP_GUARD_HOT`, `LARP_CVV` et `LARP_FREE_IDLE_TABLES`, qu'aucun code de `main` ne lisait. `LARP_LOOP_EXIT` et `LARP_JOIN_EDGES` sont lues depuis l'intégration de la PR larp-amd 911 dans `dev`. Les trois autres sont toujours décrites et toujours lues par aucun fichier `.rs` de `dev` (recherche textuelle refaite à `523465e`) ; la question est laissée au propriétaire.
