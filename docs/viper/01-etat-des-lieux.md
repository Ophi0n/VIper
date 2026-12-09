# 1. État des lieux : où part le temps sur une RX 6700 XT

Ce document reprend le premier audit de performance de VIper (base auditée : `main` à `6b5c936`, larp-amd 4.6.1), avec les chiffres corrigés depuis (voir [09-journal-des-pistes.md](09-journal-des-pistes.md), section « Corrections »).

**Rien de ce qui suit n'a été exécuté sur une carte AMD.** L'audit a été fait sur un Mac, sans Windows, sans carte AMD et sans fichiers du jeu. Chaque chiffre porte sa provenance :

- **mesuré par d'autres** : la mesure vient d'une issue, d'une pull request (PR) ou d'une discussion publique, avec la carte et la personne quand elles sont connues ; elle n'a pas été reproduite ici ;
- **estimé** : calcul fait ici à partir de mesures publiées ;
- **lecture du code** : déduit du code source, sans exécution.

Les numéros de ligne (`lower.rs:5332`, etc.) sont ceux de l'arbre audité (`6b5c936`) ; ils ont bougé depuis. Le nom de fonction cité à côté, quand il y en a un, est la référence stable.

## 1.1 Verdict

60 FPS natifs en monde ouvert ne sont pas atteignables sur cette carte par la seule optimisation de la couche, dans son état actuel. Les deux chaînes, carte graphique et processeur, dépassent chacune les 16,67 ms d'une image à 60 FPS :

| Chaîne | Coût par image | Provenance |
|---|---|---|
| File graphique du GPU, RX 6700 XT, ville, 7 500 à 9 000 draws | 29 à 35 ms | mesuré par d'autres, `LARP_CARD_TIMES`, PR larp-amd 832 et 911 (profil Series X) |
| Thread principal du titre, Ryzen 5700X | 2,5 à 3 µs par draw, soit 20 à 27 ms à 8 000–9 000 draws | mesuré par d'autres, PR larp-amd 248 |
| Meilleur résultat publié, toutes cartes | environ 45 FPS (RTX 5090) ; 49 à 59 FPS (Ryzen 9800X3D + RX 7900 XTX à 720p, GPU hors jeu) | mesuré par d'autres, discussion upstream 1377, PR upstream 2837 |

Un « draw » est un appel de dessin soumis par le titre. Les ~30 FPS observés par le propriétaire ne sont pas le plafond du jeu : avec `frame_rate = 60`, les RX 6700 XT en profil Series S à 1080p restent à 26–36 FPS (mesuré par d'autres, issues 321, 369 et 214). Le plafond par défaut du titre est bien 30 ; la ligne `frame rate` de `logs\play.log` le confirme.

## 1.2 Pourquoi une RX 6700 XT fait à peine mieux qu'une Series S

Matériel (sources dans l'annexe [research-architectures.md](research-architectures.md), partie A) :

| | Xbox Series S | RX 6700 XT | Rapport carte/console |
|---|---|---|---|
| Architecture | RDNA 2 | RDNA 2 | — |
| Compute units (CU) | 20 à 1,565 GHz | 40 à 2,424 GHz (game), 2,581 GHz (boost) | — |
| Débit de calcul | — | — | ×3,10 (game) à ×3,30 (boost) |
| Bande passante mémoire | 224 Go/s (pool de 8 Go) | 384 Go/s | ×1,71 |

La console et la carte ont la même architecture. À travail égal, si la console consomme ses 33,3 ms (30 FPS), la carte devrait tenir entre **10,7 ms** (travail entièrement limité par le calcul) et **19,4 ms** (entièrement limité par la mémoire) ; c'est un calcul, détaillé dans [02-modele-de-performance.md](02-modele-de-performance.md). Elle en met 28 à 36. L'écart est le surcoût de la traduction et de la couche. Il se décompose en quatre postes.

### a. Le code traduit exécute 1,7 à 2,7 fois plus d'instructions que le code console

Mesuré par d'autres sur RDNA 2 avec le compilateur Windows d'AMD (Radeon GPU Analyzer, cible `gfx1030`, RX 6950 XT ; commentaire de BiggestLarper187 sur la PR upstream 1396), sur les 18 shaders de calcul les plus lourds d'une scène :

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

Pour les pixel shaders : ×1,73 en médiane (mesuré par d'autres avec RADV, le pilote Vulkan libre de Mesa, PR upstream 1396). Le calcul pèse 14,9 ms sur 26,3 ms de GPU dans la scène mesurée ; l'inflation pondérée vaut donc environ 0,57 × 2,7 + 0,43 × 1,73 ≈ **×2,3** (estimé à partir de ces deux mesures). Ce facteur est noté `k` dans la suite.

D'où viennent les instructions en trop (code : `crates/larp-shader/src/emit/lower.rs`) :

- **Produit « legacy »** (`v_mul_legacy_f32`, pour lequel 0 × x = 0 quel que soit x) : 1 instruction console, 5 sur l'hôte dans la forme d'origine (produit, deux comparaisons, « ou », sélection ; `legacy_mul`, ligne 5332). 9,5 % des instructions console de ces shaders sont des produits legacy ; environ 58 000 des comparaisons et sélections en trop en viennent. Les supprimer toutes (variante inexacte) donne −12,7 % d'instructions et environ −10 % de temps GPU sur ces shaders (mesuré par d'autres, PR upstream 1511). Le coût actuel par forme est détaillé dans [03-traducteur.md](03-traducteur.md), section 3.6.
- **Bornes et adresses autour des lectures** : chaque accès tampon reçoit un `min` sur son offset (`shader.rs:495`), chaque vue un chargement de décalage (`lower.rs:10025`), chaque descripteur un index relu dans une liste puis borné (`heap_slot`, `lower.rs:10221` ; `heap_handle`, `shader.rs:711`). La console, elle, lit un pointeur dans un registre scalaire.
- **Chargements scalaires devenus vectoriels** : la console charge constantes et descripteurs une fois par wave dans des registres scalaires ; les lectures de tables par `rawBufferLoad` deviennent des chargements par lane quand le compilateur AMD ne prouve pas l'uniformité (3 → 42 chargements vectoriels sur un pixel shader type, mesuré par d'autres, PR upstream 1396). Une *wave* est le groupe de 32 ou 64 threads qu'un SIMD exécute ensemble ; une *lane* est un de ces threads.
- **f16** : dans l'arbre audité, chaque conversion f32 → f16 coûtait environ 40 opérations entières (`f16_bits`, `lower.rs:5133`). Depuis l'intégration de la PR larp-amd 833 dans `dev`, c'est 22 ou 23 opérations, ou une seule quand la sonde de démarrage prouve la conversion native ([03-traducteur.md](03-traducteur.md), section 3.6).

### b. Sur quelques shaders, l'allocation de registres du compilateur AMD s'effondre

Mesuré par d'autres (RGA, RDNA 2) : le programme `39f0e9aeb156a61c` passe de 64 VGPR (registres vectoriels) sur console à 256/256 sur l'hôte, 104 SGPR (registres scalaires) sur 106, 2 784 octets de mémoire de débordement (« spill »), 25 352 `v_readfirstlane` contre 1 989. Le compilateur n'a plus de registres scalaires, gare les valeurs scalaires dans des registres vectoriels et les relit à chaque bloc. `6697dff15287e544` : 112 → 256 VGPR et 3,6 Kio de débordement par lane (PR larp-amd 911).

À 256 VGPR il ne reste que **2 waves de 64 lanes** (4 de 32) résidentes par SIMD, contre 8 (16 de 32) à 64 VGPR. Formule publiée par AMD et confirmée par LLVM et Mesa : W = min(16, ⌊R / VGPR⌋), avec R = 512 en wave64 et 1 024 en wave32. Le nombre de waves disponibles pour masquer la latence mémoire est divisé par quatre. (Une première version de l'audit disait « une seule wave » : c'était faux, voir le journal.)

### c. Deux shaders d'ombres concentrent le coût en profil Series S

Mesuré par d'autres sur RX 6650 XT, profil Series S, 1080p (issue larp-amd 717) : avec `directional_shadow_quality` à sa valeur par défaut, `7a071f906f98311b` passe de 1,6 à 20,7 ms et `39f0e9aeb156a61c` de 2,0 à 13,7 ms par image, soit environ 30 ms à eux deux. Le second est le shader du point b. **Non mesuré sur RX 6700 XT** : c'est la première chose à vérifier sur la machine du propriétaire ([07-protocole-de-mesure.md](07-protocole-de-mesure.md), étape 3).

### d. Le reste

- Passes GPU ajoutées par la couche : comparaison par hachage des plages écrites par les shaders (`host.rs:3321`), copies de « jumeaux » de profondeur (`host.rs:2764`).
- File graphique fragmentée : l'audit estimait 4 à 5 `ExecuteCommandLists` et 6 à 8 `Signal` par soumission ; l'étude du chemin CPU a révisé ce compte à 3 à 5 `ExecuteCommandLists` et 4 à 5 `Signal` (estimé, [05-chemin-cpu.md](05-chemin-cpu.md), section 5.4).
- VRAM : une carte de 12 Go se remplit en profil Series S (11,2 à 11,8 Go dédiés plus 1,4 à 1,8 Go partagés, mesuré par d'autres sur RX 6750 XT, issue 656).

### Coût incompressible contre surcoût de la couche (estimé)

| Poste | ms par image sur RX 6700 XT |
|---|---:|
| Travail GPU du moteur, s'il tournait en natif sur cette carte | 10,7 à 19,4 |
| Inflation du code traduit (×2,3), dans les passes limitées par le calcul | jusqu'à ~14 |
| Passes ajoutées, trous de file, pression VRAM | ~3 à 6 |
| **Total observé** (mesuré par d'autres) | **28 à 36** |

Loi d'Amdahl côté GPU : les optimisations exactes mesurées à ce jour retirent environ 1,3 ms (sortie de boucle, RX 6700 XT, PR larp-amd 911) plus 2,5 à 6 % sur les shaders de collecte (garde legacy à une comparaison, RDNA 2). Cumul plausible (estimé) : −2 à −4 ms, soit de 30 à 32–35 FPS quand la carte est le facteur limitant. Atteindre 16,67 ms exigerait de supprimer presque toute l'inflation, ce que personne n'a obtenu.

## 1.3 Goulots classés

| # | Goulot | Où | Coût | Preuve | Gain possible | Confiance | Risque |
|---|---|---|---|---|---|---|---|
| 1 | Deux shaders d'ombres directionnelles | programmes `7a071f906f98311b`, `39f0e9aeb156a61c` (traduits par `lower.rs`) | ~30 ms en qualité par défaut (RX 6650 XT) | mesuré par d'autres, issue 717 | très élevé via un remplacement HLSL (`shaders/replace/`), comme pour 89 autres programmes | moyenne : non mesuré sur 6700 XT | faible : un remplacement se désactive fichier par fichier |
| 2 | Effondrement des registres (256 VGPR, SGPR épuisés) | `lower.rs`, retour depuis l'intérieur des boucles à la limite d'itérations | 3,6 Kio de débordement par lane, 28 520 lectures de débordement | mesuré par d'autres, RGA | −1,3 ms mesuré sur RX 6700 XT (PR 911) | élevée | faible : 3 parties sans perte de périphérique |
| 3 | Gardes du produit legacy | `lower.rs:5332` (`legacy_mul`) | 9,5 % des instructions console, ×5 | mesuré par d'autres, RGA et en jeu | −2,5 à −6 % sur les shaders de collecte en exact, −10 % en inexact | élevée | faible en exact |
| 4 | Bornes, adresses et chargements vectoriels autour des lectures | `shader.rs:495`, `lower.rs:10025`, `10221` | ×1,73 d'instructions en pixel | mesuré par d'autres, RADV | −9 % d'instructions pixel (PR upstream 1396), FPS inchangés | moyenne | moyen : lectures en bord de vue |
| 5 | VRAM saturée sur 12 Go | `cardmem.rs:246`, `mips.rs:1708`, seuils à 10 Gio (`pager.rs:218`) | débordement en mémoire partagée | mesuré par d'autres, issue 656 | élevé en cas de débordement : essayer `LARP_KEPT_MIPS_MB=512` | moyenne | faible |
| 6 | Passe de comparaison sur la carte | `host.rs:3321`, `draw.rs:3352` (vue racine = tout le tampon) | jusqu'à 1 446 morceaux (89 Mo) rapatriés par image | commentaire du code | inconnu sans profil | faible | élevé : écritures manquées |
| 7 | File graphique fragmentée | `host.rs:7587` (`card_sent`), `9843` | un `Signal` de plus par envoi, 4 threads d'horloge | lecture du code | inconnu ; 9,8 ms « entre listes » mesurés par d'autres sur RTX 5070 | faible | faible |
| 8 | Verrous par draw | `draw.rs:4902`, `descriptor/host.rs:1740`, `descriptor.rs:1514` | 2 verrous dont 1 global, plus une copie de 136 octets par sampler, étage et draw | lecture du code et microbenchmark | de 22 ns sans contention à ~0,7 µs en contention, par interrogation (Mac ARM, indicatif) | moyenne | faible |
| 9 | Attente du titre sur une fence résolue côté CPU | `queue.rs:343` | carte inactive le temps du rapatriement | lecture du code | inconnu | faible | moyen |

Les goulots 7 et 8 ont depuis reçu un traitement côté CPU (`LARP_OPT_CARD_CLOCK`, `LARP_OPT_SAMPLER_STANDS`) : voir [05-chemin-cpu.md](05-chemin-cpu.md).

## 1.4 Remarque trouvée en passant

Dans l'arbre audité (`main` à `6b5c936`), `docs/environment-variables.md` décrivait `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES`, `LARP_GUARD_HOT`, `LARP_CVV` et `LARP_FREE_IDLE_TABLES`, qu'aucun code de `main` ne lisait. `LARP_LOOP_EXIT` et `LARP_JOIN_EDGES` sont lues depuis l'intégration de la PR larp-amd 911 dans `dev`. Les trois autres sont toujours décrites et toujours lues par aucun fichier `.rs` de `dev` (recherche textuelle refaite pour ce document) ; la question est laissée au propriétaire.
