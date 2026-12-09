# 2. Modèle de performance : RX 6700 XT contre Xbox Series S

Statut : **modèle analytique**, confronté depuis à la première campagne de mesure sur la carte du propriétaire (section 2.10). Les constantes matérielles sont vérifiées dans des sources primaires citées dans l'annexe [research-architectures.md](research-architectures.md) (parties A et C). Les sections 2.1 à 2.9 sont celles d'avant la mesure : leurs temps observés (28 à 36 ms) et facteurs d'inflation sont **mesurés par d'autres** ([01-etat-des-lieux.md](01-etat-des-lieux.md)), tout le reste y est **calculé** ou **estimé**, et le dit. La section 2.10 dit, prédiction par prédiction, ce qui a tenu et ce qui n'a pas tenu.

## 2.1 Chemin critique d'une image

La couche fait se chevaucher CPU et GPU (les soumissions partent sans attendre la carte), donc :

    T_image = max(T_cpu, T_gpu) + T_couplage

- `T_cpu` : mise à jour du titre → enregistrement des listes de commandes → soumission. Mesuré par d'autres : pente de 2,5 à 3 µs par draw sur le thread principal (Ryzen 5700X, PR larp-amd 248), soit `T_cpu ≈ c0 + c_d · D` avec `c_d ≈ 2,5–3 µs` et D le nombre de draws. À D = 8 000 : 20 à 24 ms, plus `c0`.
- `T_gpu = Σ_i t_i + T_trous + T_passes_couche`, où `t_i` est le temps du programme i, `T_trous` le temps où la file graphique attend (autre file, copies, signaux) et `T_passes_couche` les passes que la console n'exécute pas.
- `T_couplage` : attentes forcées du CPU sur le GPU (lecture d'une plage qu'une soumission en vol écrit, fence du titre résolue après rapatriement). Nul dans le cas nominal d'après la lecture du code ; non mesuré.

60 FPS exige `T_cpu ≤ 16,67 ms` **et** `T_gpu ≤ 16,67 ms`. Aujourd'hui les deux sont au-dessus.

## 2.2 Hypothèses

Toutes les conclusions de ce document en dépendent.

| | Hypothèse | Nature | Effet si elle est fausse |
|---|---|---|---|
| H1 | Débit de calcul crête = lanes × fréquence, une instruction vectorielle par cycle et par SIMD32 (AMD : « Each SIMD32 issues 1 instruction every cycle »). | borne haute : suppose des waves pleines, assez de waves par SIMD, aucun blocage | les temps « limité par le calcul » sont sous-estimés |
| H2 | Bande passante = débit nominal de la DRAM. | borne haute ; ignore les caches (96 Mo d'Infinity Cache sur la carte, aucun connu sur la console) et la part prise par le CPU sur la console | les temps « limité par la mémoire » sont faux dans un sens ou dans l'autre |
| H3 | La console utilise tout son GPU pendant 33,3 ms (plafond de 30 FPS du titre). | non mesuré | si la console a de la marge, tous les temps ci-dessous baissent d'autant |
| H4 | Même travail graphique des deux côtés (résolution et réglages du profil Series S). | non vérifié | comparaison faussée |
| H5 | La traduction multiplie les instructions par k = 2,3 sans changer le trafic mémoire hors cache. | estimé à partir de deux mesures ([01](01-etat-des-lieux.md), 1.2a) | le débordement de registres (spill) ajoute justement du trafic : H5 est optimiste pour les programmes qui débordent |

## 2.3 Roofline avec les chiffres vérifiés

Le modèle Roofline borne le temps d'un noyau par le plus lent de ses deux besoins : calculer et déplacer des octets. Pour un travail qui exécute `N` instructions-lane et déplace `B` octets hors cache par image :

    t ≥ max(k · N / P_alu, B / BW)

avec `k` l'inflation due à la traduction, `P_alu` le débit de calcul et `BW` la bande passante. Le *point de bascule* `P_alu / BW` est l'intensité (instructions-lane par octet) au-dessus de laquelle un travail est limité par le calcul.

| | lanes | fréquence | P_alu (instr-lane/s) | BW | point de bascule (instr-lane/octet) |
|---|---:|---:|---:|---:|---:|
| Series S | 1 280 | 1,565 GHz | 2,00 × 10¹² | 224 Go/s | 8,9 |
| RX 6700 XT, game | 2 560 | 2,424 GHz | 6,21 × 10¹² | 384 Go/s | 16,2 |
| RX 6700 XT, boost | 2 560 | 2,581 GHz | 6,61 × 10¹² | 384 Go/s | 17,2 |
| Series X (référence) | 3 328 | 1,825 GHz | 6,07 × 10¹² | 560 Go/s | 10,8 |

Recoupement avec les chiffres officiels : TFLOPS = lanes × 2 × fréquence, soit 4,01 (S), 12,15 (X), 13,2 (6700 XT boost). Le décompte en lanes est donc le bon.

Rapports carte/console : calcul ×3,10 (game) à ×3,30 (boost) ; mémoire ×1,71. (Une première version de ces notes prenait 56 Go/s pour la console, qui est en fait son pool lent de 2 Go, et concluait à ×6,9 en mémoire : c'était faux. Voir le journal.)

Limite physique à travail équivalent, sous H3 : **10,7 ms** (tout limité par le calcul) à **19,4 ms** (tout limité par la mémoire). L'Infinity Cache de 96 Mo, que la console n'a pas, peut rapprocher la carte de la borne basse ; ce n'est pas mesuré. Le « ~10 ms en natif » de l'audit initial est l'extrémité optimiste de cette fourchette.

## 2.4 Ce que l'inflation fait à ce modèle

Soit `I = N / B` l'intensité du travail console.

| Intensité console I | Régime console | Régime carte avec k = 2,3 | Accélération carte/console | Image si console = 33,3 ms |
|---|---|---|---:|---:|
| I > 8,9 | calcul | calcul | 3,10 / 2,3 = 1,35 | 24,7 ms |
| 7,0 < I < 8,9 | mémoire | calcul | 12,0 / I, entre 1,35 et 1,71 | 19,4 à 24,7 ms |
| I < 7,0 | mémoire | mémoire | 1,71 | 19,4 ms |

Sans inflation (k = 1) : 10,7 ms si tout est limité par le calcul, 19,4 ms si tout est limité par la mémoire.

Conséquences :

1. **L'inflation ne coûte que dans le régime de calcul.** Un passage limité par la mémoire absorbe gratuitement jusqu'à 16,2 / I fois plus d'instructions. Avec k = 2,3, tout travail console d'intensité supérieure à 7,0 devient limité par le calcul sur la carte : la traduction pousse la carte du mauvais côté du toit.
2. **Borne basse du modèle avec k = 2,3 : 19,4 à 24,7 ms.** L'observé est 28 à 36 ms (mesuré par d'autres). Les 4 à 16 ms d'écart ne sont pas de l'inflation d'instructions : passes ajoutées, trous de file, pression VRAM, occupation perdue (section 2.5), écarts à H3 et H4.
3. **Budget pour 60 FPS** (16,67 ms, soit une accélération ×2 requise sous H3) :
   - régime de calcul : surcoût total `k ≤ 1,55`, tout compris, contre environ 2,3 aujourd'hui ;
   - régime mémoire : ×1,71 < ×2, donc **hors d'atteinte par la DRAM seule, quel que soit k**. Il faut que l'Infinity Cache absorbe une part du trafic, ou que la console ait de la marge sous 33,3 ms.
4. 60 FPS n'est donc physiquement possible que si une part suffisante du travail est limitée par le calcul sur la console, ou tient en cache sur la carte. Classer les programmes lourds par régime est une mesure prioritaire : pour chacun, instructions-lane exécutées (nombre d'instructions × lanes actives) contre octets lus ; à défaut, le « instruction timing » de Radeon GPU Profiler (RGP) montre si la latence se concentre sur les `s_waitcnt` (mémoire) ou se répartit (calcul).

## 2.5 Occupation et masquage de latence

Chaque SIMD garde plusieurs waves résidentes ; quand l'une attend la mémoire, une autre s'exécute. L'*occupation* est le nombre de waves résidentes par SIMD. Elle dépend du nombre de VGPR du shader. Formule publiée, trois sources concordantes (AMD, LLVM `getNumWavesPerEUWithNumVGPRs`, Mesa `radv_get_max_waves`) :

    W = min(16, ⌊R / arrondi(VGPR)⌋)      RDNA 2 : R = 1 024 en wave32, 512 en wave64

L'arrondi est la granularité d'allocation (sur GFX10.3, 16 en wave32 et 8 en wave64 selon Mesa). Les SGPR ne limitent pas l'occupation à partir de GFX10 (LLVM : « From GFX10 on the SGPR file is large enough that SGPRs never limit occupancy »). Une limite liée à la mémoire partagée (LDS) s'ajoute.

| VGPR du shader | waves/SIMD wave32 | waves/SIMD wave64 | threads par lane |
|---:|---:|---:|---:|
| ≤ 64 | 16 | 8 | 16 |
| 96 | 10 | 5 | 10 |
| 112 | 9 | 4 | 8–9 |
| 128 | 8 | 4 | 8 |
| 256 | 4 | 2 | 4 |

Donc `39f0e9aeb156a61c` (64 → 256 VGPR) passe de 16 à 4 threads par lane, `6697dff15287e544` (112 → 256) de 8–9 à 4. Le bit wave32 et le nombre de VGPR console sont dans l'enregistrement FSSM que `crates/larp-shader/src/native.rs` lit déjà : l'occupation console se calcule exactement, programme par programme.

Modèle simplifié (pas une formule AMD) de l'utilisation d'un SIMD pour un shader qui alterne `a` cycles de calcul et `m` cycles d'attente mémoire :

    U ≈ min(1, W · a / (a + m))

Exemple, valeurs illustratives a = 10 et m = 100 : W = 8 donne U ≈ 0,73 ; W = 2 donne U ≈ 0,18. Passer de 64 à 256 VGPR divise W par 4 et peut donc diviser le débit par 2 à 4 sur un shader riche en lectures, indépendamment du nombre d'instructions. C'est cohérent avec `39f0e9aeb156a61c` (64 → 256 VGPR, 2,0 → 13,7 ms quand la qualité des ombres monte), **sans que ce lien soit démontré** : il faut le temps par programme et l'occupation mesurés (RGP).

Deux effets aggravants : le débordement en mémoire (« scratch ») ajoute des lectures et écritures par lane à chaque usage d'une valeur débordée, il augmente `m` et `N` à la fois ; et moins de waves résidentes signifie aussi moins de candidates pour remplir les 5 cycles de latence de dépendance qu'AMD documente. Réserve d'AMD : « Does better occupancy mean better performance? No, it will only improve performance if the GPU can use the occupancy to hide latency », et en régime limité par la mémoire plus d'occupation peut dégrader les caches. L'occupation ne se convertit pas mécaniquement en temps.

Hypothèse à tester, non démontrée : la taille du code. Le cache d'instructions fait 32 Kio par WGP (chiffre publié pour RDNA 1 ; non publié pour RDNA 2). Les 18 shaders de calcul de l'audit font en moyenne environ 11 000 instructions côté console et 30 000 côté hôte ; à 4 à 8 octets l'instruction, le code hôte dépasse 100 Kio par shader. AMD met en garde : « Code bloat (mind the I$ size!) ».

## 2.6 Amdahl

    accélération = 1 / ((1 − p) + p / s)

où `p` est la part du temps touchée par une optimisation et `s` l'accélération de cette part.

- **GPU, par programme** : si les deux shaders d'ombres font p = 30/41 du temps (mesuré par d'autres sur RX 6650 XT, qualité par défaut) et qu'on les ramène à leur coût console équivalent (s ≈ 5, estimé), l'image GPU passe de 41 à environ 17 ms (calculé). Sur RX 6700 XT, p a été mesuré depuis : 1,03 / 31,03 ≈ 0,033 pour `39f0e9aeb156a61c`, et `7a071f906f98311b` est absent des listes ; le même calcul donne au plus 0,8 ms de gain (section 2.10).
- **GPU, par classe d'instruction** : supprimer toutes les gardes du produit legacy donne −12,7 % d'instructions et environ −10 % de temps sur les shaders concernés (mesuré par d'autres). Ramener `k` de 2,3 à 1,55 demande donc bien plus que les gardes : il faut traiter aussi les bornes, les lectures de lane et la classe scalaire perdue ([03-traducteur.md](03-traducteur.md)).
- **CPU** : pour 16,67 ms à 8 000 draws il faut `c_d ≤ ~1,8 µs` (calculé), coût propre du moteur compris. La part du moteur dans les 2,5 à 3 µs est inconnue (une capture Tracy est nécessaire).

## 2.7 Ce qui est physique, ce qui est le moteur, ce qui est la couche

| Poste | Nature | Ordre de grandeur sur RX 6700 XT |
|---|---|---|
| Travail du moteur à débit natif | incompressible sans toucher au rendu | 10,7 à 19,4 ms (calculé, section 2.3) |
| Inflation d'instructions (k) | couche | jusqu'à +14 ms (estimé), seulement dans les passes limitées par le calcul |
| Perte d'occupation (VGPR, débordement) | couche et compilateur AMD | inconnue, concentrée sur quelques programmes |
| Passes ajoutées, trous de file | couche | 3 à 6 ms (estimé) |
| Coût CPU par draw du moteur | moteur | inconnu |
| Coût CPU par draw de la couche | couche | inconnu ; le total fait 2,5 à 3 µs (mesuré par d'autres) |

## 2.8 Ce que le modèle prédit, et ce qui le réfuterait

Prédictions (toutes conditionnées par H1 à H5) :

- P1. Réduire le nombre d'instructions n'accélère que les programmes limités par le calcul sur la carte ; un programme limité par la mémoire ne bouge pas.
- P2. Sur un programme dont le nombre de VGPR a explosé (`39f0e9aeb156a61c`, `6697dff15287e544`), regagner de l'occupation fait gagner du temps même à nombre d'instructions constant.
- P3. Aucune combinaison d'optimisations du traducteur ne fait passer `T_gpu` sous 19,4 ms à travail égal si la majorité du temps est limitée par la mémoire, sauf effet de l'Infinity Cache ou marge de la console.
- P4. Côté CPU, 60 FPS à 8 000 draws demande `c_d ≤ ~1,8 µs`.

Observations qui réfuteraient le modèle ou une hypothèse :

- Un programme classé « limité par la mémoire » (intensité console sous 7,0) dont le temps baisse nettement quand ses instructions baissent : P1 est fausse pour lui, ou son classement l'est, ou c'est un effet d'occupation (à départager par RGP).
- Une baisse nette de VGPR sur `39f0e9aeb156a61c` sans gain de temps : le lien occupation → temps de 2.5 ne tient pas pour ce programme.
- Une somme des temps par programme (`LARP_CARD_TIMES`) sur la 6700 XT nettement sous la borne basse de 19,4 ms avec `k` inchangé : H2 (caches ignorés) ou H3 (console sans marge) est fausse.
- Un écart observé/modèle qui ne se retrouve pas dans les passes ajoutées, les trous de file et la VRAM : il manque un poste au modèle.

## 2.9 Inconnues qui décident de la suite

1. Temps par programme sur la RX 6700 XT en profil Series S (`LARP_CARD_TIMES=1`) : la valeur de p pour les deux shaders d'ombres. **Levée** par la première campagne (2.10), sous ses réserves.
2. Occupation réelle des waves par programme (RGP). Ouverte.
3. Part du moteur dans le coût CPU par draw (Tracy). Ouverte.
4. Marge réelle de la Series S sous 33,3 ms (inconnue ; elle fixe le budget `k` total). Ouverte.
5. Régime (calcul ou mémoire) de chaque programme lourd. Ouverte.
6. Ajoutée par la mesure : le temps que le fil d'images du titre passe à attendre la carte (W), qui dit si la carte est sur le chemin critique (2.10, P5).

Ces inconnues sont reprises, avec l'expérience qui lève chacune, dans [08-feuille-de-route.md](08-feuille-de-route.md).

## 2.10 Confrontation avec la première mesure

Mesure sur la carte du propriétaire, build `bd18db8`, profil Series S, 1080p, FSR Équilibré, plafond 60, `directional_shadow_quality` par défaut (`viper/results/2026-12-09-rx6700xt`, `results/05-card-times.md` et `results/06-offline.md`). **Réserves** : la session a tourné pendant que 26 576 à 36 557 pipelines restaient en compilation, avec l'instrumentation de `LARP_CARD_TIMES` et le panneau F9 ; le côté CPU en est ralenti d'une quantité inconnue ; ce n'est pas une référence. Les comparaisons ci-dessous valent sous ces réserves.

| Prédiction ou hypothèse | Ce que dit la mesure | Verdict |
|---|---|---|
| Temps GPU observé de 28 à 36 ms (mesuré par d'autres) | travail de la file graphique 31,03 ms par image (médiane de 46 rapports ; 5e et 95e centiles 29,43 et 32,33) | **tenu** : dans la fourchette |
| Borne basse du modèle avec k = 2,3 : 19,4 à 24,7 ms (2.4) ; l'écart à l'observé n'est pas de l'inflation | 31,03 ms, soit 6 à 12 ms au-dessus de la borne ; le travail propre de la couche listé fait environ 3,1 ms | **cohérent**, non démontré : la mesure ne découpe pas le reste entre occupation, programmes non listés et écarts à H3/H4 |
| H5 : k ≈ 2,3 | ×2,17 d'instructions machine sur douze programmes compilés par RGA (non pondéré par le temps) ; 2,41 instructions DXIL par instruction console sur 19 040 programmes | **même ordre de grandeur** ; la répartition diffère : vectorielles ×3,99, scalaires ×0,96 (×1,8 mesuré par d'autres) |
| H5 est optimiste pour les programmes qui débordent | `39f0e9aeb156a61c` : 0 instruction de scratch sur console, 4 304 octets de scratch alloués sur l'hôte ; 9 049 instructions de scratch sur les douze programmes | **tenu** qualitativement : le scratch existe ; son coût en trafic n'est pas mesuré |
| 2.6 : les deux shaders d'ombres font p ≈ 30/41 et leur remplacement ramènerait l'image GPU vers 17 ms | `39f0e9aeb156a61c` 1,03 ms par image (p ≈ 0,033 du travail de la file) ; `7a071f906f98311b` absent des listes des programmes les plus lourds | **réfuté pour cette configuration** : le gain est d'au plus 1,03 ms ; la mesure de la RX 6650 XT (issue 717) ne se transpose pas |
| 2.6 : par classe d'instruction, les gardes du produit legacy pèsent | `v_mul_legacy_f32` : 13,55 % des instructions console du dump (statique), contre 9,5 % sur 18 shaders mesurés par d'autres ; aucun idiome replié par le pilote | **renforcé** sur la part ; le poids en temps reste à mesurer |
| 2.1 : `T_image = max(T_cpu, T_gpu) + T_couplage`, `T_couplage` nul dans le cas nominal (lecture du code) | image 45,55 ms pour 31,03 ms de travail de la carte et 4,80 ms de préparation mesurée ; 15,53 ms entre les listes | **non vérifié** : l'image dépasse nettement le travail de la carte ; ni `T_cpu` complet ni le couplage ne sont mesurés. « travail + temps entre listes = image » est une identité sur l'horloge de la file, pas une décomposition du chemin critique |
| P2 : regagner de l'occupation sur `39f0e9aeb156a61c` fait gagner du temps à nombre d'instructions constant | 256 VGPR sur l'hôte, 1,03 ms ; aucune variante n'en baisse les VGPR (les 256 persistent dans toutes les stratégies essayées) | **non testé** sur cette carte. Mesuré par l'auteur de `lisan-al-gaib` sur RX 7700 XT : l'élargissement ramène ce programme de 1,20 à 0,74 ms, scratch 8 882 → 4 272 ; compatible avec P2, mais VGPR non publiés |
| Somme des temps par programme sous 19,4 ms : H2 ou H3 fausse | les 71 programmes listés font environ 14,3 ms en somme de médianes ; les listes ne contiennent que les plus lourds | **non concluant** : les listes sont tronquées |

**Ce que le modèle n'avait pas.** L'inactivité de la carte entre ses listes (15,53 ms par image dans cette session, dont 9,02 ms où la soumission suivante n'était pas envoyée et 4,39 ms derrière une attente de la file de copie) entre dans `T_trous` de 2.1, que le modèle estimait à quelques millisecondes avec les passes ajoutées (2.7). Mais ce temps ne s'ajoute à l'image que si le titre attend la carte pendant qu'elle est inactive. D'où une cinquième prédiction, et la grandeur qui la tranche :

- **P5.** Réduire le travail de la carte ou son inactivité ne raccourcit l'image que de ce que le fil d'images du titre attendait la carte. `viper-lab cardtimes` calcule depuis `dev` cette attente, **W** = attente tournante du titre (sites `Sleep(0)`) + attentes de vols, et pour chaque cause d'inactivité I_c les bornes `F − I_c` et `F − min(I_c, W)` ([14-soumission-anticipee.md](14-soumission-anticipee.md), 14.3). La section qui le calcule est arrivée après la mesure (`88c221a`), et les lignes des attentes de vols n'étaient qu'au niveau debug dans un build release d'avant `viper/gpu-waits` ; W **n'a pas été mesuré**.

Une lecture de l'architecte, consignée comme sur-interprétation au journal ([09](09-journal-des-pistes.md), 9.5) : « la carte attend un tiers de l'image » tirait de l'identité ci-dessus une conclusion sur le chemin critique qu'elle ne porte pas.

**Le calibrage du modèle de divergence** (utilisé en 2.5 et 2.8 comme indicateur de pression de registres) : Spearman 0,61 contre les VGPR réels sur douze programmes, 0,75 en supposant divergentes les lectures uniformes de vues en lecture seule ; sous le seuil provisoire de 0,8 ([06-laboratoire.md](06-laboratoire.md), 6.1). Il ne sert pas encore d'indicateur.
