# 8. Feuille de route vers la performance native

Objectif à long terme fixé par le propriétaire : 60 FPS natifs sur RX 6700 XT à 1080p, sans génération d'images ni perte de qualité. Ce document dit ce qui sépare l'état actuel de cet objectif, dans quel ordre lever les inconnues, puis quelles étapes d'ingénierie suivre. État : tête de `dev` à `523465e`, après la première campagne de mesure.

**Ce que dit le modèle, honnêtement** ([02-modele-de-performance.md](02-modele-de-performance.md)) : 60 FPS demandent à la fois `T_gpu ≤ 16,67 ms` et `T_cpu ≤ 16,67 ms`. Côté GPU, il faut ramener le surcoût total `k` à 1,55 ou moins dans le régime de calcul (×2,17 mesuré sur douze programmes, environ 2,3 estimé sur la scène), et la partie limitée par la mémoire est hors d'atteinte par la seule bande passante (×1,71 < ×2), sauf aide de l'Infinity Cache ou marge de la console. Côté CPU, il faut `c_d ≤ ~1,8 µs` par draw à 8 000 draws, contre 2,5 à 3 µs mesurés par d'autres. Personne n'a publié 60 FPS natifs sur cette classe de carte. L'objectif n'est donc ni démontré atteignable ni démontré impossible.

Étiquettes : **mesuré sur la carte du propriétaire** (première campagne, build `bd18db8`, pendant la compilation des pipelines et instrumentée : pas une référence), **mesuré par d'autres** (source citée), **vérifié ici** (tests ou CI), **estimé** (calcul à partir de mesures), **hypothèse**.

## 8.1 Ce que la première mesure a changé

- **Le goulot classé premier n'en est pas un ici.** Les deux shaders d'ombres, ~30 ms sur RX 6650 XT d'après l'issue 717, font 1,03 ms (`39f0e9aeb156a61c`) et moins que les plus lourds listés (`7a071f906f98311b`) sur la RX 6700 XT du propriétaire. Leur remplacement HLSL (ancien S1) descend au rang des chantiers par programme.
- **Le temps de la carte est réparti.** Le programme le plus lourd (`456f02b52910aabc`, pixel) fait 1,55 ms sur 31,03 ms de travail de la file graphique ; les 71 programmes listés font environ 14,3 ms en somme de médianes. Un levier qui agit sur une opération présente dans tous les programmes pèse plus qu'un programme seul.
- **Deux opérations pèsent chacune plus de 13 % du code console** : `v_mul_legacy_f32` 13,55 %, les produits-sommes fusionnés 14,5 % (compte statique sur 19 045 programmes). Le pilote ne replie aucun idiome du produit legacy et ne fusionne pas le `FMad` émis.
- **La carte est inactive 15,53 ms par image entre ses listes**, mais on ne sait pas encore si ce temps est sur le chemin critique (W non mesuré).

## 8.2 Les deux fronts, et la décision que prend la prochaine mesure

**Front 1 : le code traduit** (le travail de la carte, 31,03 ms par image mesurés). Par ordre de poids mesuré :

1. Le produit legacy (13,55 % des instructions console) : `LARP_LEGACY_MUL_PROOFS` (exact), `LARP_FAST_LEGACY_MUL=guarded` (inexact, −11,7 % de temps GPU sur les programmes mesurés par l'auteur de `lisan-al-gaib` sur RX 7700 XT).
2. Le produit-somme fusionné (14,5 %) : une forme que le pilote fusionne, si `LARP_FMA_FORM` en trouve une sous RGA. Placé après le produit legacy parce qu'aucun levier n'est prêt : il reste à savoir si une forme fusionne.
3. L'inflation vectorielle générale (×3,99 sur douze programmes) : formes G, D, I et `LARP_WAVE_FLOW` ([03](03-traducteur.md), 3.4 ; [13](13-flot-par-wave.md)).
4. Les programmes lourds : `456f02b52910aabc` (1,55 ms), `39f0e9aeb156a61c` (1,03 ms ; `LARP_AMD_WIDEN` actif par défaut depuis le build mesuré, 1,20 → 0,74 ms sur RX 7700 XT selon l'auteur de `lisan-al-gaib`), `915ed81ea580a276` (0,65 ms).

Une opération présente dans 13,55 % des instructions de tous les programmes passe avant un programme qui vaut 1 ms ; c'est un classement par part statique, et le poids réel en temps de chaque levier ne se lit qu'en jeu.

**Front 2 : les attentes de la carte** (15,53 ms par image entre les listes, mesurés) : côté CPU, 9,02 ms où la soumission suivante n'était pas envoyée (dont au plus 4,80 ms de préparation sous le verrou) ; côté files, 4,39 ms derrière une attente de la file de copie. Leviers : [14-soumission-anticipee.md](14-soumission-anticipee.md) (tas mappé `LARP_FED_GPU_UPLOAD`, opt-in ; cinq étapes conçues, rien d'implémenté).

**La décision que prend la prochaine mesure : W**, le temps que le fil d'images du titre passe à attendre la carte (attente tournante et attentes de vols), que la section « Critical path » de `viper-lab cardtimes` calcule ([15-campagne-cache-chaud.md](15-campagne-cache-chaud.md), étape 2). Règle écrite d'avance dans [14-soumission-anticipee.md](14-soumission-anticipee.md), 14.7 :

- **W proche de 0** : la carte n'est pas attendue ; son inactivité est du mou. Le côté CPU du front 2 décide (traduction différée, préparation hors de l'appel : étapes 4 puis 2 de [14](14-soumission-anticipee.md)). Lecture qui en découle, non mesurée : tant que W est nul, réduire le travail de la carte (front 1) ne raccourcit pas l'image non plus, puisque l'image n'attend pas la carte.
- **W de l'ordre de l'attente de la file de copie ou plus** : le côté files du front 2 (tas mappé, puis étape 1 de [14](14-soumission-anticipee.md) en commençant par son compteur) ; et le front 1 rend du temps d'image dans la limite de W.
- **Le sommeil dans les attentes d'événement d'image grand** : la cadence limite ; aucun des deux fronts ne s'applique avant elle.

Les A/B en jeu de la campagne ([15](15-campagne-cache-chaud.md), étape 3) mesurent de toute façon l'effet direct de chaque levier sur les FPS ; W dit pourquoi un levier qui allège la carte ne bouge pas l'image, si c'est le cas.

## 8.3 Les inconnues

| # | Inconnue | État | Ce qui la lève |
|---|---|---|---|
| U1 | Qui limite, carte ou CPU | **ouverte**, reformulée : W | [15](15-campagne-cache-chaud.md), étape 2 |
| U2 | Poids des deux shaders d'ombres sur la 6700 XT | **levée** : 1,03 ms et absent des listes | — |
| U3 | Régime (calcul ou mémoire) de chaque programme lourd | ouverte | RGP (X8) |
| U4 | Occupation réelle et son effet sur le temps (`39f0e9aeb156a61c`, 256 VGPR, 4 304 octets de scratch) | ouverte ; l'A/B `LARP_AMD_WIDEN` en donne un point | [15](15-campagne-cache-chaud.md), étape 3 ; RGP |
| U5 | Marge de la Series S sous 33,3 ms (H3) | ouverte | aucune expérience directe connue |
| U6 | Ce que replie le compilateur du pilote Windows | **levée en partie** : aucun idiome du produit legacy, `FMad` non fusionné | formes du produit-somme sous RGA ([15](15-campagne-cache-chaud.md), étape 4) |
| U7 | Présence de bitcode dans les programmes du titre | ouverte : le recensement n'a lu que les conteneurs libres | `viper-census` sur le dump ([15](15-campagne-cache-chaud.md), étape 4) |
| U8 | Part du moteur dans le coût CPU par draw | ouverte | Tracy (X9) |
| U9 | Si la résolution des descripteurs peut être différée | ouverte | X10 |
| U10 | Justesse de l'analyse d'uniformité | cinq règles corrigées ; reste la précondition hôte de `LARP_SCALAR_MEMORY` | — |
| U11 | Si les outils non exécutés fonctionnent | **levée en partie** : laboratoire, recenseur et sondes ont tourné (une erreur de lecture corrigée) ; les scripts de banc et les sections ajoutées depuis restent à exécuter | [15](15-campagne-cache-chaud.md) |
| U12 | Si une wave hôte de calcul est exactement une wave console | **levée pour les groupes 1-D** sur cette carte ; groupes 2-D : l'hôte range par blocs 2x2, la console est inconnue | — |
| U13 | Si le modèle de divergence prédit les VGPR | **levée, négativement** à ce stade (Spearman 0,61 et 0,75 sur douze programmes) | recalibration sur au moins cinquante programmes ([15](15-campagne-cache-chaud.md), étape 4) |
| U14 | Si le titre contient les constructions des constats F2, F3, W1, T3 | T3 : `0x140` seulement (22 823) ; F2/F3 : programmes refusés à compter ; W1 : à compter | [15](15-campagne-cache-chaud.md), étape 4 |
| U15 | Le poids en temps des leviers par opération (preuves, mode gardé, produit-somme) | ouverte | [15](15-campagne-cache-chaud.md), étapes 3 et 4 |

## 8.4 Expériences ordonnées

Les commandes sont dans [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md) (texte pour l'agent du propriétaire) ; le protocole de lecture reste [07-protocole-de-mesure.md](07-protocole-de-mesure.md). Les expériences X1 à X13 de la première version sont faites ou reprises ci-dessous ; celles qui restent hors campagne gardent leur numéro.

| # | Expérience | Où | Règle de décision |
|---|---|---|---|
| Y0 | Référence à cache chaud : trois exécutions sans instrumentation | [15](15-campagne-cache-chaud.md), étape 1 | la référence de toutes les A/B ; un écart à la première campagne dit ce que coûtaient la compilation et l'instrumentation |
| Y1 | Chemin critique : W, inactivité par cause, programmes, temps entre listes | étape 2 | règle de 8.2 |
| Y2 | `LARP_AMD_WIDEN=off` contre défaut | étape 3 | gain hors bruit : l'élargissement reste par défaut et la liste par hash peut s'étendre sous RGA ; sinon, il reste pour l'exactitude du descripteur joint |
| Y3 | `LARP_FED_GPU_UPLOAD=1` contre défaut, si `gpu_upload_heaps=true` | étape 3 | attente de copie en baisse et image juste : candidat au défaut ; image fausse ou périphérique retiré : reste opt-in, consigné |
| Y4 | `LARP_LEGACY_MUL_PROOFS=1` contre défaut | étapes 3 et 4 | gain hors bruit et image identique : candidat au défaut (exact) ; sinon, utile seulement combiné |
| Y5 | `LARP_FAST_LEGACY_MUL=guarded` contre défaut | étapes 3 et 4 | gain hors bruit **et** point de contrôle visuel propre : reste opt-in documenté ; taches ou blocs de NaN : consigné, jamais en défaut |
| Y6 | Formes du produit-somme sous RGA | étape 4 | une forme donne `v_fma_f32`/`v_fmac_f32` : A/B en jeu dans une campagne suivante ; aucune : question close pour ce pilote |
| Y7 | `LARP_WAVE_FLOW=proven` : RGA d'abord, puis en jeu | étapes 4 puis 3 | un échec de RGA sur un programme chaud bloque l'essai en jeu |
| Y8 | Recensement du dump, programmes refusés, verdicts de partition, calibration élargie | étape 4 | bitcode dans les programmes lourds : la piste du DXIL d'origine se rouvre ; programmes refusés avec un temps de carte : à traiter avant tout gain |
| Y9 | Ordre des opérandes de `v_min_f32` / `v_max_f32` dans les listings des sondes 4 et 5 | étape 5 | tranche N2 pour ce pilote |
| X8 | RGP : occupation, facteur limitant, timing d'instruction sur les programmes lourds | — (Radeon Developer Panel) | classe chaque programme lourd en calcul/mémoire ; non vérifié que RGP s'attache à `larp.exe` sans modification |
| X9 | Capture Tracy du thread `title: records lists` | [05](05-chemin-cpu.md) | part de la couche dans les 2,5–3 µs par draw |
| X10 | Compteur de divergence au `Close` (build de diagnostic) | [05](05-chemin-cpu.md) 5.3.3 | 0 sur une session : enregistrement différé viable |
| X6 | `cbufferLoadLegacy` contre `rawBufferLoad` sous RGA, un pixel shader | annexe B4 | chargements scalaires seulement avec la CBV : forme A pour le cas `At` |
| X7 | `rga -s vulkan` contre `rga -s dx12` via `dxil-spirv` | annexe B1 | Vulkan pas nettement meilleur : abandonner le backend Vulkan |

## 8.5 Étapes d'ingénierie

**Prochaines étapes, dans l'ordre :**

1. **La seconde campagne** ([15-campagne-cache-chaud.md](15-campagne-cache-chaud.md)). Rien ne se décide sur la performance avant elle, et surtout pas entre les deux fronts.
2. **Selon W** (8.2) : côté CPU, une étape de [14](14-soumission-anticipee.md) qui passe la barre « argument complet d'après le code » (la traduction différée, [05](05-chemin-cpu.md) 5.3.3, en premier si l'histogramme le justifie) ; côté files, le compteur de l'étape 1.0 de [14](14-soumission-anticipee.md), sans changement de comportement, avant toute attente sautée.
3. **Produit legacy** : si `LARP_LEGACY_MUL_PROOFS` gagne hors bruit, le proposer en défaut ; élargir les faits prouvés là où la campagne montre des gardes restantes sur les programmes chauds (les lectures ne prouvent rien aujourd'hui).
4. **Produit-somme** : selon Y6.
5. **Programmes refusés par les corrections F2/F3** qui ont un temps de carte : les traduire exactement ou les remplacer, avant tout gain de performance.
6. **Étape 1 de la migration de l'IR typée** ([12-ir-typee.md](12-ir-typee.md), 12.5), sans effet sur les traductions.

Étapes d'ingénierie, suite :

- **S0. Assainir la base vérifiée.** Fait : corrections de l'analyse d'uniformité, F1 à F3, opérations demi-flottant natives sous sonde ; CI verte jusqu'à `1f079d6`. Reste : la lecture de première lane sur des waves qui ne sont pas celles de la console, W1 ([13](13-flot-par-wave.md), 13.5), le README de `viper-lab` (stratégies `legacy-or` à `legacy-fast`, `scalar-memory`, `amd-widen-*`, `wave-flow-*`).
- **S1. Remplacements HLSL par programme**, rétrogradé : par temps mesuré (`456f02b52910aabc`, `39f0e9aeb156a61c`, `915ed81ea580a276`), plus pour les ombres en tant que telles. Mécanisme existant (`shaders/replace/`), désactivable fichier par fichier.
- **S2. Idiome du produit legacy par hôte** : **abandonné** pour ce pilote (aucun idiome replié). Remplacé par les preuves et le mode gardé.
- **S3. Forme I** (pixel shaders : lecture de première lane d'une valeur prouvée uniforme), derrière un commutateur.
- **S4. Forme H (moitié « posée »), puis forme D** pour les emplacements de table fixes, en mesurant les VGPR à chaque fois.
- **S5. Garde-fou statique en CI** : chaîne RADV hors ligne (B2), puis éventuellement `rga --offline` sur runner Windows, avec `viper-lab report --baseline` pour refuser les régressions.
- **S6. Portages amont mesurés ailleurs** : PR upstream 1396 (bornes et chargements groupés) et 3656 (FP16 natif ; à relire, la sonde de conversion échouant sur cette carte).
- **S7. Chemin CPU** (si W et X9 le justifient) : résidu de `bind` (5.3.4), comparaisons d'état et M1 (5.5, 5.4), enregistrement différé par étapes (5.3.3).
- **S8. Sélection de variantes par programme** (B6), une fois qu'il existe plusieurs variantes qui gagnent sur certains programmes (`LARP_AMD_WIDEN` par hash en est une première forme).

## 8.6 Classement des optimisations

Reclassé par poids mesuré sur la carte du propriétaire là où il existe. « — » signifie qu'aucune source ne donne de chiffre.

| Optimisation | Poids mesuré de ce qu'elle vise | Impact potentiel | Étiquette de l'impact | Coût | Risque |
|---|---|---|---|---|---|
| Garde du produit legacy : preuves (`LARP_LEGACY_MUL_PROOFS`) | 13,55 % des instructions console (statique) | inconnu ; hypothèse : 3 à 10 % des produits | hypothèse | fait | nul (exact) |
| Garde du produit legacy : mode gardé (`LARP_FAST_LEGACY_MUL=guarded`) | idem | −11,7 % de temps GPU sur les programmes mesurés, FPS dans le bruit (RX 7700 XT) | mesuré par l'auteur de `lisan-al-gaib` | fait (porté) | taches possibles : inexact |
| Forme du produit-somme fusionné (`LARP_FMA_FORM`) | 14,5 % des instructions console, compilées en deux instructions | inconnu : dépend d'une forme qui fusionne | hypothèse | fait (commutateur) | inexact sauf fusion |
| Attentes de la carte : tas mappé, puis étapes de [14](14-soumission-anticipee.md) | 15,53 ms d'inactivité par image, dont 4,39 derrière la file de copie | borné par W ; attente de copie 4,8 → 1,9 ms sur RX 7700 XT | mesuré par l'auteur de `lisan-al-gaib` ; W non mesuré | tas mappé fait ; étapes : non estimé | moyen à élevé (ordre de soumission) |
| Élargissement de `39f0e9aeb156a61c` (`LARP_AMD_WIDEN`) | 1,03 ms par image | −0,46 ms sur RX 7700 XT | mesuré par l'auteur de `lisan-al-gaib` | fait (porté, par défaut) | plantage du compilateur consigné pour un autre programme |
| Classe scalaire : `LARP_WAVE_FLOW`, formes G, D, E | inflation vectorielle ×3,99 (12 programmes) | inconnu ; plus d'instructions DXIL sur les programmes synthétiques | hypothèse | `LARP_WAVE_FLOW` fait | moyen à élevé |
| Remplacement HLSL par programme | 1,55 ms (`456f02b52910aabc`), 1,03, 0,65 | au plus le temps du programme | mesuré (poids) ; gain : hypothèse | — (écriture HLSL par programme) | faible |
| Sortie de boucle propre (déjà dans `dev`) | — | −1,3 ms sur RX 6700 XT | mesuré par d'autres | fait | faible |
| Garde legacy à une comparaison (déjà dans `dev`) | — | −2,5 à −6 % sur les shaders de collecte | mesuré par d'autres (RDNA 2) | fait | faible |
| VRAM : `LARP_KEPT_MIPS_MB=512` | non mesuré sur cette carte | élevé si la VRAM déborde | mesuré par d'autres (débordement, issue 656) ; gain non mesuré | réglage | faible |
| Bornes et chargements groupés (PR upstream 1396) | — | −9 % d'instructions pixel, FPS inchangés | mesuré par d'autres | portage | moyen |
| Classe scalaire : formes I, H | — | vise les 3 → 42 chargements vectoriels des pixel shaders | hypothèse | — | faible (exact) |
| `LARP_SCALAR_MEMORY` | — | vise les boucles par lane des accès à la mémoire du titre | hypothèse | — | **pas exact en l'état de l'hôte** |
| Vraies CBV pour les constantes de table (forme A) | — | inconnu sous Windows ; nul sur RADV | hypothèse | 1 à 2 ps (estimé) | moyen |
| Chemin CPU : résidu de `bind`, enregistrement différé, comparaisons d'état | 4,80 ms de préparation, 9,02 ms de soumission non envoyée (poids réel selon W) | gains là où le CPU limite, d'après le résumé des PR amont | hypothèse | — | moyen à élevé |
| Sélection de variantes par programme (B6) | — | borné par la qualité des variantes | hypothèse | 3 à 6 ps (estimé) | faible |
| Backend Vulkan (B1) | — | inconnu | hypothèse | 16 à 30 ps (estimé) | élevé |
| Passe-plat RDNA 2 sous Linux (B5) | — | inflation 1,0 par construction | hypothèse | 25 à 50 ps (estimé) | élevé, fork de Mesa à maintenir |
| Remplacement HLSL des deux shaders d'ombres en tant que tels | 1,03 ms et un absent des listes | au plus 1,03 ms ici (~30 ms sur RX 6650 XT, issue 717) | mesuré | — | faible |
| Idiome legacy replié par le pilote | — | aucun : le pilote n'en replie aucun | mesuré sur la carte du propriétaire | — | — |

À éviter : `LARP_UNIFORM_LOADS` (PR upstream 1001), mesuré plus lent sur RX 6950 XT avec le pilote Windows.

## 8.7 Ce qui ferait changer cette feuille de route

- W proche de 0 : le front 2 côté CPU passe devant tout le front 1 ; les leviers du traducteur se jugent alors sur le temps de la carte par programme, pas sur les FPS.
- W grand et `LARP_FED_GPU_UPLOAD=1` juste et plus rapide : le côté files du front 2 avance, et l'étape 1 de [14](14-soumission-anticipee.md) devient la suite.
- Une A/B du produit legacy hors bruit : il devient le premier chantier du traducteur ; dans le bruit avec W grand, l'hypothèse « la part statique fait le poids » est fausse pour ce titre.
- Le recensement du dump trouve du bitcode dans les programmes lourds : la piste du DXIL d'origine revient avant S3 et S4.
- RGP montre que les programmes lourds sont limités par la mémoire : les travaux sur le nombre d'instructions perdent leur intérêt pour eux, et 60 FPS dépend de l'Infinity Cache et de la marge de la console, que la couche ne contrôle pas.
- La calibration sur cinquante programmes passe 0,8 : le modèle de divergence peut choisir le niveau par région ([10](10-invariance-par-partition.md), section 8) ; sinon, RGA seul.
