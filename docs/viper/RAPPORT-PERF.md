# LARP-AMD sur RX 6700 XT : audit de performance

Base auditée : `main` à `6b5c936` (amd-4.6.1). Rien n'a été exécuté sur une carte AMD : cette machine est un Mac sans Windows ni fichiers du jeu. Chaque chiffre ci-dessous est marqué **mesuré** (par qui, où) ou **estimé**.

## 1. Verdict

60 FPS natifs en monde ouvert ne sont pas atteignables sur cette carte par l'optimisation de la couche seule. Les deux chaînes dépassent 16,67 ms :

| Chaîne | Coût par image | Source |
|---|---|---|
| File graphique GPU, RX 6700 XT, ville, 7 500–9 000 draws | 29–35 ms | mesuré, `LARP_CARD_TIMES`, PR larp-amd 832 et 911 (profil Series X) |
| Thread principal du titre, Ryzen 5700X | 2,5–3 µs par draw, soit 20–27 ms à 8 000–9 000 draws | mesuré, PR larp-amd 248 |
| Meilleur résultat publié, toutes cartes | ~45 FPS (RTX 5090), 49–59 FPS (9800X3D + 7900 XTX à 720p, GPU hors jeu) | mesuré, discussion upstream 1377, PR upstream 2837 |

Vos ~30 FPS ne sont donc pas le plafond du jeu : avec `frame_rate = 60`, les RX 6700 XT en Series S à 1080p restent à 26–36 FPS (mesuré, issues 321, 369, 214). Le plafond par défaut du titre est bien 30 ; vérifiez la ligne `frame rate` de `logs\play.log`.

## 2. Pourquoi une RX 6700 XT fait à peine mieux qu'une Series S

Matériel : Series S = 20 CU à 1,565 GHz, 224 Go/s de bande passante mémoire ; RX 6700 XT = 40 CU à 2,42–2,58 GHz, 384 Go/s, même architecture (RDNA 2). Le rapport est ×3,1 à ×3,3 en débit de calcul mais seulement ×1,71 en bande passante mémoire (sources dans `research-architectures.md`). À travail égal, si la console utilise ses 33,3 ms, la carte devrait tenir entre 10,7 ms (travail limité par le calcul) et 19,4 ms (limité par la mémoire) ; elle en met 28–36. L'écart est le surcoût de la traduction et de la couche, qui se décompose ainsi :

**a. Le code traduit exécute 1,7 à 2,7 fois plus d'instructions que le code console.**
Mesuré sur RDNA 2 avec le compilateur AMD Windows (Radeon GPU Analyzer, `gfx1030`, RX 6950 XT, commentaire de BiggestLarper187 sur la PR upstream 1396), sur les 18 shaders de calcul les plus lourds d'une scène :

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

Pour les pixel shaders : ×1,73 en médiane (mesuré avec RADV, PR upstream 1396). Le calcul pèse 14,9 ms sur 26,3 ms de GPU dans la scène mesurée, d'où une inflation pondérée d'environ 0,57 × 2,7 + 0,43 × 1,73 ≈ **×2,3** (estimé à partir de ces deux mesures).

D'où viennent les instructions en trop (code : `crates/larp-shader/src/emit/lower.rs`) :

- **Produit « legacy »** (`v_mul_legacy_f32`, 0 × x = 0) : 1 instruction console, 5 sur l'hôte (produit, deux comparaisons, ou, sélection ; `legacy_mul`, ligne 5332). 9,5 % des instructions console de ces shaders sont des produits legacy ; ~58 000 des comparaisons et sélections en trop viennent de là. Les supprimer toutes (inexact) donne −12,7 % d'instructions et ~−10 % de temps GPU sur ces shaders (mesuré, PR upstream 1511).
- **Bornes et adresses autour des lectures** : chaque accès tampon reçoit un `min` sur son offset (`shader.rs:495`), chaque vue un chargement de décalage (`lower.rs:10025`), chaque descripteur un index relu dans une liste puis borné (`heap_slot`, `lower.rs:10221` ; `heap_handle`, `shader.rs:711`). La console lit un pointeur dans un registre scalaire.
- **Chargements scalaires devenus vectoriels** : la console charge constantes et descripteurs une fois par wave dans des registres scalaires ; les lectures de tables par `rawBufferLoad` deviennent des chargements par lane quand le compilateur AMD ne prouve pas l'uniformité (3 → 42 chargements vectoriels sur un pixel shader type, PR upstream 1396).
- **f16** : chaque conversion f32 → f16 coûte ~40 opérations entières (`f16_bits`, `lower.rs:5133`).

**b. Sur quelques shaders, l'allocation de registres du compilateur AMD s'effondre.**
Mesuré (RGA, RDNA 2) : `39f0e9aeb156a61c` passe de 64 VGPR sur console à 256/256 sur l'hôte, 104 SGPR sur 106, 2 784 octets de mémoire de débordement, 25 352 `v_readfirstlane` contre 1 989. Le compilateur n'a plus de registres scalaires, gare les valeurs scalaires dans des registres vectoriels et les relit à chaque bloc. `6697dff15287e544` : 112 → 256 VGPR et 3,6 Ko de débordement par lane (PR larp-amd 911). À 256 VGPR il ne reste que 2 waves de 64 lanes résidentes par SIMD, contre 8 à 64 VGPR (formule publiée par AMD : W = min(16, ⌊R / VGPR⌋), R = 512 en wave64) : le masquage de la latence mémoire est divisé par quatre.

**c. Deux shaders d'ombres concentrent le coût en profil Series S.**
Mesuré sur RX 6650 XT, Series S, 1080p (issue larp-amd 717) : avec `directional_shadow_quality` à sa valeur par défaut, `7a071f906f98311b` passe de 1,6 à 20,7 ms et `39f0e9aeb156a61c` de 2,0 à 13,7 ms par image, soit ~30 ms à eux deux. Le second est le shader du point b. Non mesuré sur 6700 XT ; c'est la première chose à vérifier chez vous.

**d. Le reste** : passes GPU ajoutées par la couche (comparaison par hachage des plages écrites par les shaders, `host.rs:3321` ; copies de jumeaux de profondeur, `host.rs:2764`), file graphique fragmentée (4–5 `ExecuteCommandLists` et 6–8 `Signal` par soumission), et VRAM : une carte 12 Go se remplit en Series S (11,2–11,8 Go dédiés + 1,4–1,8 Go partagés, mesuré sur RX 6750 XT, issue 656).

### Coût incompressible contre surcoût LARP (estimé)

| Poste | ms par image sur RX 6700 XT |
|---|---:|
| Travail GPU du moteur, s'il tournait en natif sur cette carte | 10,7–19,4 |
| Inflation du code traduit (×2,3), dans les passes limitées par le calcul | jusqu'à ~14 |
| Passes ajoutées, trous de file, pression VRAM | ~3–6 |
| **Total observé** | **28–36** |

Loi d'Amdahl côté GPU : les optimisations exactes mesurées à ce jour retirent ~1,3 ms (sortie de boucle, RX 6700 XT) plus 2,5–6 % sur les shaders de collecte (garde legacy à une comparaison, RDNA 2). Cumul plausible : −2 à −4 ms, soit 30 → 32–35 FPS quand la carte est le facteur limitant. Atteindre 16,67 ms exigerait de supprimer presque toute l'inflation, ce que personne n'a obtenu.

## 3. Goulots classés

| # | Goulot | Où | Coût | Preuve | Gain possible | Confiance | Risque |
|---|---|---|---|---|---|---|---|
| 1 | Deux shaders d'ombres directionnelles | programmes `7a071f906f98311b`, `39f0e9aeb156a61c` (traduits par `lower.rs`) | ~30 ms en qualité par défaut (RX 6650 XT) | mesuré, issue 717 | très élevé via un remplacement HLSL (`shaders/replace/`), comme pour 89 autres programmes | moyenne : non mesuré sur 6700 XT | faible, un remplacement se désactive par fichier |
| 2 | Effondrement des registres (256 VGPR, SGPR épuisés) | `lower.rs`, retour dans les boucles à la limite d'itérations | 3,6 Ko de débordement par lane, 28 520 lectures de débordement | mesuré, RGA | −1,3 ms mesuré sur RX 6700 XT (PR 911) | élevée | faible : 3 parties sans perte de périphérique |
| 3 | Gardes du produit legacy | `lower.rs:5332` | 9,5 % des instructions console ×5 | mesuré, RGA + jeu | −2,5 à −6 % sur les shaders de collecte en exact, −10 % en inexact | élevée | faible en exact |
| 4 | Bornes, adresses et chargements vectoriels autour des lectures | `shader.rs:495`, `lower.rs:10025`, `10221` | ×1,73 d'instructions en pixel | mesuré, RADV | −9 % d'instructions pixel (PR upstream 1396), FPS inchangé | moyenne | moyen : lectures en bord de vue |
| 5 | VRAM saturée sur 12 Go | `cardmem.rs:246`, `mips.rs:1708`, seuils à 10 Gio (`pager.rs:218`) | débordement en mémoire partagée | mesuré, issue 656 | élevé si vous débordez : essayer `LARP_KEPT_MIPS_MB=512` | moyenne | faible |
| 6 | Passe de comparaison sur la carte | `host.rs:3321`, `draw.rs:3352` (vue racine = tout le tampon) | jusqu'à 1 446 morceaux (89 Mo) rapatriés par image | commentaire du code | inconnu sans profil | faible | élevé : écritures manquées |
| 7 | File graphique fragmentée | `host.rs:7587` (`card_sent`), `9843` | un `Signal` de plus par envoi, 4 threads d'horloge | lecture du code | inconnu ; 9,8 ms « entre listes » mesurés sur RTX 5070 | faible | faible |
| 8 | Verrous par draw | `draw.rs:4902`, `descriptor/host.rs:1740`, `descriptor.rs:1514` | 2 verrous dont 1 global + copie de 136 octets par sampler, étage et draw | lecture du code + microbenchmark | 22 ns sans contention à ~0,7 µs en contention par regard (Mac, indicatif) | moyenne | faible |
| 9 | Attente du titre sur une fence résolue côté CPU | `queue.rs:343` | carte inactive le temps du rapatriement | lecture du code | inconnu | faible | moyen |

## 4. Ce qui a été fait

Deux branches locales, rien n'est poussé.

**`perf/draw-path-contention`** (1 commit, de moi)
- `perf(draw): ask whether a sampler slot stands without the views lock`. Un draw demandait pour chaque sampler de ses tables si l'emplacement hôte était à jour, en prenant un verrou par bande puis le verrou global de la table des vues, avec copie de la vue, pour ne rien faire. Il lit maintenant deux mots atomiques (`HostHeap::sampler_stands`). Exactitude : une entrée de sampler n'a pas de ressource et n'est jamais libérée ; le mot n'est publié qu'après l'écriture du descripteur hôte et remis à zéro avant toute refabrication, toujours sous le verrou d'origine. Désactivable : `LARP_OPT_SAMPLER_STANDS=0`.
- Gain : non mesuré en jeu. Microbenchmark des primitives sur ce Mac (ARM, pas Windows) : 22 ns → 2 ns sur 1 thread, 672 ns → 1,7 ns sur 8 threads en contention maximale. C'est du temps CPU d'enregistrement ; aucun FPS à en attendre tant que la carte limite.

**`perf/translator-rdna2`** (la branche ci-dessus + 19 commits)
- PR larp-amd 911 de mahhnameisjeff (1 commit) : sortie de boucle par la sortie propre de la boucle, `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES`. Mesurée sur RX 6700 XT : −1,3 ms par image.
- PR larp-amd 833 d'oopsmishap (17 commits) : tables de branchement, chargements bruts vectorisés ×2/×4/×8/×16, chargements normalisés sans division, conversions demi-flottant natives validées par une sonde au démarrage, garde legacy à une comparaison. Mesurée +17 à +27 % sur RDNA 3/4 ; sur RDNA 2 seule la garde l'a été. Deux conflits résolus à la main (`shader_cache.rs` : les deux clés gardées ; `bitcode.rs` : les deux tests gardés). **Je n'ai pas relu ces 2 949 lignes une à une.**
- `tools(translate): …` (de moi, d'après un correctif publié par BiggestLarper187) : `LARP_VIEW_HEAP_LIMIT`, `LARP_VIEW_TITLE_LIMIT` et `LARP_ROOT_DUMP`, pour que `larp translate` émette exactement le code d'une partie et qu'on puisse le compiler hors du jeu avec RGA.

Vérifications faites ici : `cargo check --target x86_64-pc-windows-msvc` sur `larp`, `larp-gpu`, `larp-hle`, `larp-shader`, tests inclus, avec des compilateurs C factices (le Rust est vérifié, le C++ de D3D12MA ne l'est pas) : aucun nouvel avertissement. `cargo test -p larp-shader` : 37 tests passent sur macOS. Les tests de `larp-gpu` ne peuvent tourner que sous Windows.

Coût d'essai de la branche traducteur : la clé du cache de shaders change, donc tout est retraduit et les pipelines modifiés recompilés au premier lancement (39 minutes mesurées sur RX 6700 XT pour la PR 911 seule).

Trouvé en passant : `docs/environment-variables.md` décrit `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES`, `LARP_GUARD_HOT`, `LARP_CVV` et `LARP_FREE_IDLE_TABLES`, qu'aucun code de `main` ne lit.

## 5. Protocole de mesure sur votre PC

Construire : `cargo build --release -p larp`, puis copier `target\release\larp.exe` dans `bin\` d'un paquet complet. Une copie du paquet par branche.

**Étape 0, configuration (5 minutes, avant tout le reste).** Dans `logs\play.log` :
- la ligne `frame rate` : le plafond effectif (30 par défaut du titre) ;
- la génération d'images réellement coupée (XeSS FG 2x est activée par défaut depuis 4.6) ;
- `directional_shadow_quality` : notez sa valeur ;
- dans Adrenalin, coupez « Record & Stream » (1,5–1,7 Go de VRAM mesurés).

**Étape 1, qui limite ?** Même trajet en ville, à chaud, 3 minutes. Relevez dans `play.log` la ligne émise toutes les 5 s : `N fps, X ms/frame (Y ms preparing …), D draws/frame`. Attention : son champ « ms on the GPU » est le temps d'attente du thread de soumission, pas l'occupation de la carte. F9 affiche l'occupation réelle.

**Étape 2, où part le temps GPU.** Relancez avec `LARP_CARD_TIMES=1` (ce réglage coûte lui-même du temps d'image : ne comparez pas ses FPS à ceux de l'étape 1). Le journal liste alors les millisecondes par programme. Cherchez `39f0e9aeb156a61c`, `7a071f906f98311b`, `6697dff15287e544`, et le total « graphics queue ».

**Étape 3, A/B des branches.** Alternance A B A B, 3 passes chacune, même trajet, comparez les médianes ; le bruit mesuré sur une machine comparable est de ~3 FPS, donc lisez les temps par programme plutôt que les FPS.
- sortie de boucle : `LARP_LOOP_EXIT=0` et `LARP_JOIN_EDGES=0` contre les valeurs par défaut ;
- samplers : `LARP_OPT_SAMPLER_STANDS=0` contre défaut, en regardant « ms preparing » et les FPS dans une scène où la carte est sous 90 %.

**Étape 4, comparaison ISA console contre hôte.**
1. Une partie avec `LARP_SHADER_SAVE=<dossier>` écrit chaque programme tel que fourni (`.cdxil`) et traduit (`.dxil`).
2. Console : `larp shader-info --disasm <hash>.compute.cdxil`.
3. Hôte : `larp translate` avec `LARP_VIEW_HEAP_LIMIT=999999` et `LARP_VIEW_TITLE_LIMIT=606782` (valeurs à confirmer sur la ligne `host view heaps` de votre journal), `LARP_ROOT_DUMP=<fichier>`, puis `rga -s dx12 -c gfx1031 --cs-blob <hash>.compute.dxil --rs-bin <fichier> --isa <sortie>`.
4. Comparez VGPR, SGPR, octets de débordement, `v_readfirstlane`, nombre d'instructions.

**Microbenchmark** : `cargo test -p larp-gpu --release benchmark_sampler_stands -- --ignored --nocapture`.

## 6. Suite recommandée, par ordre de gain attendu

1. Mesurer l'étape 2 sur votre carte. Si les deux shaders d'ombres pèsent ce qu'ils pèsent sur la 6650 XT, leur écrire un remplacement HLSL est le plus gros gain disponible, sans toucher à la qualité.
2. Essayer `perf/translator-rdna2` et lire les temps par programme.
3. Si F9 montre la VRAM pleine : `LARP_KEPT_MIPS_MB=512`.
4. Porter les PR upstream 1396 (bornes et chargements groupés) et 3656 (FP16 natif, −1,6 ms mesuré sur RX 6800 XT) ; les deux demandent une carte pour valider.
5. Côté CPU, quand la carte ne limite plus : ne pas réenvoyer les tampons de sommets identiques (`draw.rs:2478`), ne plus cloner l'`Arc` du tas alimenté par draw (`draw.rs:629`), couper l'horloge de carte quand personne ne la lit (`host.rs:7587`).

À éviter : `LARP_UNIFORM_LOADS` (PR upstream 1001), mesuré plus lent sur RX 6950 XT avec le pilote Windows.
