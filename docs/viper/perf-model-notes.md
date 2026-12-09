# Modèle de performance RX 6700 XT / Xbox Series S (notes techniques)

Statut : modèle analytique. Les constantes matérielles viennent de `research-architectures.md`, qui cite ses sources. Aucune mesure n'a été prise sur du matériel AMD pour ce document.

## 1. Chemin critique d'une image

La couche chevauche CPU et GPU (les soumissions partent sans attendre la carte), donc :

    T_image = max(T_cpu, T_gpu) + T_couplage

- `T_cpu` : mise à jour du titre → enregistrement des listes → soumission. Mesuré par d'autres : pente de 2,5–3 µs par draw sur le thread principal (Ryzen 5700X), soit `T_cpu ≈ c0 + c_d · D` avec `c_d ≈ 2,5–3 µs`. À D = 8 000 draws : 20–24 ms plus `c0`.
- `T_gpu = Σ_i t_i + T_trous + T_passes_couche`, où `t_i` est le temps du programme i, `T_trous` le temps où la file graphique attend (autre file, copies, signaux), `T_passes_couche` les passes que la console n'exécute pas.
- `T_couplage` : attentes forcées CPU→GPU (lecture d'une plage qu'un vol en cours écrit, fence du titre résolue après rapatriement). Nul dans le cas nominal d'après la lecture du code, non mesuré.

60 FPS exige `T_cpu ≤ 16,67 ms` ET `T_gpu ≤ 16,67 ms`. Aujourd'hui les deux sont au-dessus.

## 2. Roofline (chiffres vérifiés : `research-architectures.md`, partie C)

Pour un noyau qui exécute `N` instructions-lane et déplace `B` octets hors cache par image : `t ≥ max(k·N / P_alu, B / BW)`, avec `k` l'inflation due à la traduction.

| | lanes | f | P_alu (instr-lane/s) | BW | point de bascule (instr-lane/octet) |
|---|---:|---:|---:|---:|---:|
| Series S | 1 280 | 1,565 GHz | 2,00 × 10¹² | 224 Go/s | 8,9 |
| RX 6700 XT | 2 560 | 2,424 GHz | 6,21 × 10¹² | 384 Go/s | 16,2 |

Rapports carte/console : calcul ×3,10 ; mémoire ×1,71. Une première version de ces notes prenait 56 Go/s pour la console (c'est son pool lent de 2 Go) et concluait à ×6,9 en mémoire : c'était faux.

Limite physique à travail équivalent, si la console utilise ses 33,3 ms : **10,7 ms** (tout limité par le calcul) à **19,4 ms** (tout limité par la mémoire). L'Infinity Cache de 96 Mo, que la console n'a pas, peut rapprocher la carte de la borne basse ; ce n'est pas mesuré.

## 3. Ce que l'inflation fait à ce modèle

L'inflation ne coûte que dans le régime limité par le calcul : un passage limité par la mémoire absorbe jusqu'à 16,2 / I fois plus d'instructions (I = intensité du travail console, en instructions-lane par octet). Avec `k = 2,3` (estimé à partir de ×2,7 mesuré en calcul et ×1,73 en pixel), tout travail console d'intensité supérieure à 7,0 devient limité par le calcul sur la carte.

Borne basse du modèle avec `k = 2,3` : 19,4–24,7 ms. L'observé est 28–36 ms. Les 4–16 ms restants ne sont pas de l'inflation d'instructions : passes ajoutées, trous de file, pression VRAM, occupation perdue (section 4).

Budget pour 60 FPS (accélération ×2 requise si la console utilise ses 33,3 ms) :
- régime calcul : surcoût total `k ≤ 1,55`, contre environ 2,3 aujourd'hui ;
- régime mémoire : ×1,71 < ×2, donc hors d'atteinte par la bande passante seule, quel que soit `k`. Il faut que l'Infinity Cache absorbe une part du trafic ou que la console ait de la marge sous 33,3 ms.

Conséquence : 60 FPS n'est physiquement possible que si une part suffisante du travail est limitée par le calcul sur la console, ou tient en cache sur la carte. Classer les programmes lourds par régime (instructions-lane exécutées contre octets lus, ou « instruction timing » de Radeon GPU Profiler) est donc une mesure prioritaire.

## 4. Occupation et masquage de latence

Chaque SIMD garde plusieurs waves résidentes ; quand l'une attend la mémoire, une autre s'exécute. Le nombre de waves résidentes dépend du nombre de VGPR du shader :

    W = min(16, ⌊R / VGPR⌋)      R = 1024 en wave32, 512 en wave64 sur RDNA 2 (AMD, LLVM et Mesa concordent)

Utilisation d'un SIMD pour un shader qui alterne `a` cycles de calcul et `m` cycles d'attente mémoire :

    U ≈ min(1, W · a / (a + m))

Exemple (a = 10, m = 100, valeurs illustratives) : W = 8 donne U ≈ 0,73 ; W = 2 donne U ≈ 0,18. Passer de 64 à 256 VGPR divise W par 4 et peut donc diviser le débit par 2 à 4 sur un shader riche en lectures, indépendamment du nombre d'instructions. C'est cohérent avec `39f0e9aeb156a61c` (64 → 256 VGPR, 2,0 → 13,7 ms quand la qualité d'ombres monte), sans que ce lien soit démontré : il faut le temps par programme et l'occupation mesurés (Radeon GPU Profiler).

Le débordement en mémoire (« scratch ») ajoute des lectures et écritures par lane à chaque usage d'une valeur débordée : il augmente `m` et `N` à la fois.

## 5. Amdahl

    accélération = 1 / ((1 − p) + p / s)

- Côté GPU, par programme : si deux shaders d'ombres font p = 30/41 du temps (mesuré sur RX 6650 XT, qualité par défaut) et qu'on les ramène à leur coût console équivalent (s ≈ 5, estimé), l'image GPU passe de 41 à ~17 ms. Sur RX 6700 XT, p est inconnu.
- Côté GPU, par classe d'instruction : supprimer toutes les gardes du produit legacy donne −12,7 % d'instructions et ~−10 % de temps sur les shaders concernés (mesuré) ; ramener `k` de 2,3 à 1,55 demande donc bien plus que les gardes : il faut traiter aussi les bornes, les lectures de lane et la classe scalaire perdue.
- Côté CPU : pour 16,67 ms à 8 000 draws il faut `c_d ≤ ~1,8 µs`, coût propre du moteur compris. La part du moteur dans les 2,5–3 µs est inconnue (capture Tracy nécessaire).

## 6. Ce qui est physique, ce qui est le moteur, ce qui est la couche

| Poste | Nature | Ordre de grandeur sur RX 6700 XT |
|---|---|---|
| Travail du moteur à débit natif | incompressible sans toucher au rendu | 10,7–19,4 ms (modèle, section 2) |
| Inflation d'instructions (k) | couche | jusqu'à +14 ms, seulement dans les passes limitées par le calcul |
| Perte d'occupation (VGPR, débordement) | couche + compilateur AMD | inconnue, concentrée sur quelques programmes |
| Passes ajoutées, trous de file | couche | 3–6 ms (estimé) |
| Coût CPU par draw du moteur | moteur | inconnu |
| Coût CPU par draw de la couche | couche | inconnu, le total fait 2,5–3 µs |

## 7. Inconnues qui décident de la suite

1. Temps par programme sur la RX 6700 XT en Series S (`LARP_CARD_TIMES=1`) : valeur de p pour les deux shaders d'ombres.
2. Occupation réelle des waves par programme (Radeon GPU Profiler).
3. Part du moteur dans le coût CPU par draw (Tracy).
4. Marge réelle de la Series S sous 33,3 ms (inconnue, fixe le budget `k_total`).
