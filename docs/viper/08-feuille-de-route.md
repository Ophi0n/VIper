# 8. Feuille de route vers la performance native

Objectif à long terme fixé par le propriétaire : 60 FPS natifs sur RX 6700 XT à 1080p, sans génération d'images ni perte de qualité. Ce document dit ce qui sépare l'état actuel de cet objectif, dans quel ordre lever les inconnues, puis quelles étapes d'ingénierie suivre.

**Ce que dit le modèle, honnêtement** ([02-modele-de-performance.md](02-modele-de-performance.md)) : 60 FPS demandent à la fois `T_gpu ≤ 16,67 ms` et `T_cpu ≤ 16,67 ms`. Côté GPU, il faut ramener le surcoût total `k` à 1,55 ou moins dans le régime de calcul (environ 2,3 aujourd'hui, estimé), et la partie limitée par la mémoire est hors d'atteinte par la seule bande passante (×1,71 < ×2), sauf aide de l'Infinity Cache ou marge de la console. Côté CPU, il faut `c_d ≤ ~1,8 µs` par draw à 8 000 draws, contre 2,5 à 3 µs mesurés par d'autres. Personne n'a publié 60 FPS natifs sur cette classe de carte. L'objectif n'est donc ni démontré atteignable ni démontré impossible : il dépend d'inconnues que les expériences ci-dessous lèvent.

Étiquettes : **mesuré** (par d'autres, source citée), **vérifié ici** (tests ou CI), **estimé** (calcul à partir de mesures), **hypothèse**.

## 8.1 Les inconnues qui bornent aujourd'hui toute estimation

| # | Inconnue | Ce qu'elle bloque | Expérience qui la lève |
|---|---|---|---|
| U1 | Qui limite sur la machine du propriétaire, carte ou CPU | tout l'ordre des travaux | X1 |
| U2 | Poids des deux shaders d'ombres sur la 6700 XT (p) | le plus gros gain potentiel connu | X2 |
| U3 | Régime (calcul ou mémoire) de chaque programme lourd | l'effet de toute réduction d'instructions | X8 |
| U4 | Occupation réelle et son effet sur le temps (`39f0e9aeb156a61c`) | l'intérêt des travaux sur la pression de registres | X5, X8 |
| U5 | Marge de la Series S sous 33,3 ms (H3) | le budget `k` total | aucune expérience directe connue ; indirectement, la somme mesurée des programmes (X2) |
| U6 | Quel compilateur a le pilote D3D12 Windows d'AMD, et ce qu'il replie (produit legacy, CBV contre SRV brute) | le choix des formes émises | X4, X6 |
| U7 | Présence de bitcode dans les conteneurs du titre | la piste du DXIL d'origine | X3 |
| U8 | Part du moteur dans le coût CPU par draw | l'intérêt des travaux CPU | X9 |
| U9 | Si la résolution des descripteurs peut être différée | l'enregistrement différé | X10 |
| U10 | Justesse de l'analyse d'uniformité | les formes D, H, I | cinq règles corrigées ; reste la précondition hôte de `LARP_SCALAR_MEMORY` (répertoire de pages stable pendant une liste), non garantie |
| U11 | Si les outils non exécutés fonctionnent (scripts de banc, `backend rga`, recensement sur fichiers console) | toutes les mesures automatisées | première exécution, campagne [11](11-campagne-de-mesure.md) |
| U12 | Si une wave hôte de calcul `[WaveSize(64)]` est exactement une wave console sur RDNA 2 | le niveau matériel du backend fidèle aux waves | `viper-probe wave-layout` (campagne, étape 3b) |
| U13 | Si le modèle de divergence prédit les VGPR du compilateur Windows | son usage comme fonction objectif | calibration contre RGA, campagne étapes 4c et 6 |
| U14 | Si le titre contient les constructions des constats F1 à F3, W1 et T3 | la priorité de leurs corrections | comptes d'opcodes de la campagne (T3) ; l'analyse d'invariance sur le dump (W1) |

## 8.2 Expériences ordonnées

Chacune est bon marché, lève une inconnue, et a une règle de décision écrite d'avance. Les commandes sont dans [11-campagne-de-mesure.md](11-campagne-de-mesure.md) (texte pour l'agent du propriétaire) et [07-protocole-de-mesure.md](07-protocole-de-mesure.md) (lecture).

| # | Expérience | Protocole | Coût | Règle de décision |
|---|---|---|---|---|
| X0 | Self-test des scripts de banc, premier lancement de chaque paquet | étape 0 | une soirée | échec : corriger les scripts avant toute mesure automatisée |
| X1 | Référence et facteur limitant | étapes 1, 2 | 30 min | carte occupée en permanence : priorité aux travaux GPU ; sinon, CPU d'abord (X9) |
| X2 | Temps GPU par programme (`LARP_CARD_TIMES`) | étape 3 | 30 min | si les deux shaders d'ombres font une part comparable à la 6650 XT (~30 ms sur 41) : remplacement HLSL en premier (S1) ; sinon, viser l'inflation générale |
| X3 | Recensement des conteneurs | étape 7 | minutes | bitcode < 10 % du code machine, ou absent des trois programmes lourds : piste close ; sinon, expérience RGA de [04](04-architectures-alternatives.md) 4.8.8 |
| X4 | Idiome du produit legacy sous RGA | étape 6 | une heure | forme exacte repliée : candidate au défaut RDNA 2, à confirmer en jeu (S2) ; aucune : garder `minabs`, abandonner |
| X5 | `LARP_SHADER_OPT=0x3b` / `0x3f` et `scalar_class` contre VGPR, sous RGA | étape 5 | quelques heures | VGPR/SGPR en baisse sans `REUSE`/`FIXED` : la fusion des handles cause de la pression ; `scalar_joins_split` qui suit les VGPR : cause de pression 1 confirmée, forme G ou E à étudier |
| X6 | `cbufferLoadLegacy` contre `rawBufferLoad` sous RGA, un pixel shader | annexe B4 | une heure (estimé) | chargements scalaires seulement avec la CBV : forme A pour le cas `At` ; sinon, abandonner la forme A |
| X7 | `rga -s vulkan` contre `rga -s dx12`, 5 shaders lourds via `dxil-spirv` | annexe B1 | une journée (estimé) | Vulkan pas nettement meilleur : abandonner le backend Vulkan |
| X8 | RGP : occupation, facteur limitant, timing d'instruction sur les programmes lourds | — (Radeon Developer Panel) | quelques heures | classe chaque programme lourd en calcul/mémoire et dit si l'occupation limite ; non vérifié que RGP s'attache à `larp.exe` sans modification |
| X9 | Capture Tracy du thread `title: records lists` | [05](05-chemin-cpu.md) | une heure | part de la couche dans les 2,5–3 µs par draw : si elle domine, S7 ; sinon, les travaux CPU de la couche ont peu d'effet |
| X10 | Compteur de divergence au `Close` (build de diagnostic) | [05](05-chemin-cpu.md) 5.3.3 | demande du code (petit) | 0 sur une session : la résolution peut être différée, enregistrement différé viable ; sinon, le gain se réduit à l'émission des appels hôte |
| X11 | Tests GPU ignorés et suite complète sur la carte | campagne, étape 1 | une heure (estimé) | un échec sur RDNA 2 réel passe avant toute mesure de performance |
| X12 | Sondes sur la carte (`viper-probe wave-layout`, `semantic`) et listings RGA de leurs blobs ; les deux formes de la preuve de concept sur la carte (`run-dxil`) et sous RGA | campagne, étapes 3 et 4b | quelques heures (estimé) | N2, T6, T7, L1 tranchés ; `wave_layout.hlsl` : niveau 3 disponible ou non (U12) |
| X13 | Calibration du modèle de divergence (`viper-lab calibrate`) | campagne, étapes 4c et 6 | inclus dans X4 et X5 | `live vector` suit les VGPR de RGA : fonction objectif utilisable ; sinon, comparaisons entre stratégies seulement (U13) |

## 8.3 Étapes d'ingénierie

Dans l'ordre ; chaque étape suppose les expériences indiquées faites.

**Prochaines étapes, dans l'ordre** (état au commit `53f9323`) :

1. **La campagne de mesure** de [11-campagne-de-mesure.md](11-campagne-de-mesure.md) sur la machine du propriétaire (X0 à X5, X11 à X13). Rien ne se décide sur la performance avant elle.
2. **L'analyse d'invariance par partition**, construite sur la table de l'IR typée et le générateur du fuzzer ([10-invariance-par-partition.md](10-invariance-par-partition.md)) : classes de la section 3, test métamorphique de la section 7 sur les programmes du générateur, puis comptage sur le dump du propriétaire de la part des programmes qui passent (question ouverte 2).
3. **Étape 1 de la migration de l'IR typée** : miroir vérifié de la table sur tous les opcodes que `lower.rs` abaisse, fuzzer tirant ses instructions de la table, les deux interpréteurs confrontés sur chaque programme, E1 réglé. Sans effet sur les traductions ([12-ir-typee.md](12-ir-typee.md), 12.5).
4. **Corriger ou refuser F1, F2, F3 et W1** ([09-journal-des-pistes.md](09-journal-des-pistes.md), 9.4) : F3 doit devenir un refus ; F1 et F2 sont des fautes de l'abaissement ; W1 demande soit une exigence de taille de wave, soit un refus, soit le backend fidèle aux waves.

Étapes d'ingénierie, suite :

- **S0. Assainir la base vérifiée.** Fait : corrections de l'analyse d'uniformité et fuzzer intégrés, quatre passages verts de la CI (le cinquième, `53f9323`, en cours). Reste : corriger ou encadrer la lecture de première lane inexacte (`v_readfirstlane_b32`) et les constats ci-dessus ; mettre le README de `viper-lab` à jour (stratégies `legacy-*`, `scalar-memory`). L'outillage de la campagne est écrit (`viper-probe`, `VIR_EMIT_DUMP`, `cardtimes`, `calibrate`, `console --opcodes`, `backend rga --amdxc` ; intégré en `bd18db8`) ; ce qui reste est listé dans [11-campagne-de-mesure.md](11-campagne-de-mesure.md), 11.4.
- **S1. Remplacements HLSL des shaders d'ombres** (si X2 le justifie). Mécanisme existant (`shaders/replace/`, où 89 autres programmes ont déjà un remplacement d'après l'audit), désactivable fichier par fichier.
- **S2. Idiome du produit legacy par hôte** (si X4 trouve une forme exacte repliée). Changer le défaut RDNA 2 ; sonde ou table par famille de GPU (B7).
- **S3. Forme I** (pixel shaders : lecture de première lane d'une valeur prouvée uniforme), derrière un commutateur, après S0.
- **S4. Forme H (moitié « posée »), puis forme D** pour les emplacements de table fixes, en mesurant les VGPR à chaque fois (X5).
- **S5. Garde-fou statique en CI** : chaîne RADV hors ligne (B2), puis éventuellement `rga --offline` sur runner Windows, avec `viper-lab report --baseline` pour refuser les régressions.
- **S6. Portages amont mesurés ailleurs** : PR upstream 1396 (bornes et chargements groupés) et 3656 (FP16 natif) ; les deux demandent une carte pour valider.
- **S7. Chemin CPU** (si X9 le justifie) : résidu de `bind` (5.3.4), puis comparaisons d'état et M1 (5.5, 5.4), puis, si X10 le permet, enregistrement différé par étapes (5.3.3).
- **S8. Sélection de variantes par programme** (B6), une fois qu'il existe plusieurs variantes qui gagnent sur certains programmes.

## 8.4 Classement des optimisations futures

Impact, coût et risque sont ceux des documents sources ; « — » signifie qu'aucune source ne donne de chiffre.

| Optimisation | Impact potentiel | Étiquette de l'impact | Coût | Risque |
|---|---|---|---|---|
| Remplacement HLSL des deux shaders d'ombres | ~30 ms par image sur RX 6650 XT en qualité par défaut ; modèle d'Amdahl : image GPU de 41 à ~17 ms si ramenés au coût console | mesuré (6650 XT) ; estimé (Amdahl) ; inconnu sur 6700 XT | — (écriture HLSL par programme) | faible |
| Idiome legacy replié par le pilote | jusqu'à −12,7 % d'instructions et ~−10 % de temps sur les shaders de calcul concernés, en exact | mesuré pour la suppression inexacte ; hypothèse pour le repli sous Windows | 0,5 ps (estimé) | faible |
| Garde legacy à une comparaison (déjà dans `dev`) | −2,5 à −6 % sur les shaders de collecte | mesuré (RDNA 2) | fait | faible |
| Sortie de boucle propre (déjà dans `dev`) | −1,3 ms sur RX 6700 XT | mesuré | fait | faible |
| VRAM : `LARP_KEPT_MIPS_MB=512` | élevé si la VRAM déborde | mesuré (débordement, issue 656) ; gain non mesuré | réglage | faible |
| FP16 natif (PR upstream 3656) | −1,6 ms sur RX 6800 XT | mesuré | portage | — |
| Bornes et chargements groupés (PR upstream 1396) | −9 % d'instructions pixel, FPS inchangés | mesuré | portage | moyen (lectures en bord de vue) |
| Classe scalaire : formes G, D, E (jonctions, chaînes de descripteurs) | vise la cause principale de la pression de registres (256 VGPR, 25 352 `v_readfirstlane`) | hypothèse (le lien est (c) dans [03](03-traducteur.md)) | — | moyen à élevé (forme G : plantage du compilateur AMD consigné) |
| Backend fidèle aux waves (forme G généralisée, [04](04-architectures-alternatives.md) 4.9) | jonctions scalaires uniformes par construction (2 sur 2 contre 0 sur 2 sur le programme synthétique), au prix de sélections (60 instructions contre 52) | vérifié ici par interprètes pour l'exactitude ; hypothèse pour le gain | non estimé | moyen à élevé (même plantage consigné ; lanes auxiliaires ; dépendance au regroupement) |
| Classe scalaire : formes I, H | vise les 3 → 42 chargements vectoriels des pixel shaders | hypothèse | — | faible (exact) |
| `LARP_SCALAR_MEMORY` | vise les boucles par lane des accès à la mémoire du titre | hypothèse | — | **pas exact en l'état de l'hôte** ; demande d'abord un répertoire de pages stable pendant une liste |
| Vraies CBV pour les constantes de table (forme A) | inconnu sous Windows ; nul sur RADV | hypothèse | 1 à 2 ps (estimé) | moyen |
| Résidu par draw de `bind` (CPU) | — | hypothèse | — | moyen |
| Enregistrement différé (CPU) | gains là où le CPU limite, d'après le résumé des PR amont (non lues) | hypothèse | — | élevé (vues terminées, cadence) |
| Comparaisons d'état, casts, M1 (CPU) | — | hypothèse | petit | faible à moyen-faible |
| Sélection de variantes par programme (B6) | borné par la qualité des variantes ; 4 à 45 % dans la littérature, sur d'autres charges | hypothèse | 3 à 6 ps (estimé) | faible |
| Backend Vulkan (B1) | inconnu | hypothèse | 16 à 30 ps (estimé) | élevé |
| Passe-plat RDNA 2 sous Linux (B5) | inflation 1,0 par construction | hypothèse | 25 à 50 ps (estimé) | élevé, fork de Mesa à maintenir |

À éviter : `LARP_UNIFORM_LOADS` (PR upstream 1001), mesuré plus lent sur RX 6950 XT avec le pilote Windows.

## 8.5 Ce qui ferait changer cette feuille de route

- X1 montre que le CPU limite déjà : S7 passe avant S2 à S6.
- X2 montre que les shaders d'ombres pèsent peu sur la 6700 XT : S1 disparaît, l'inflation générale devient la cible.
- X3 trouve du bitcode : la piste du DXIL d'origine revient avant S3 et S4.
- X8 montre que les programmes lourds sont limités par la mémoire : les travaux sur le nombre d'instructions perdent leur intérêt pour eux, et 60 FPS dépend de l'Infinity Cache et de la marge de la console, que la couche ne contrôle pas.
- X12 montre qu'une wave hôte de calcul est une wave console : le backend fidèle aux waves peut viser tout programme de calcul sans attendre l'analyse d'invariance (niveau 3 de [10](10-invariance-par-partition.md)).
- X13 montre que le modèle de divergence ne prédit pas le compilateur Windows : le choix du niveau par région ([10](10-invariance-par-partition.md), section 8) doit se faire sur les compteurs de RGA, pas sur le modèle.
