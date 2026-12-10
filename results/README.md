# VIper 18 — RX 6700 XT

Campagne du 10 décembre 2026 au commit `353754517d06642ffbb4cc85fecae83f9f8b9f8e`. Carte AMD Radeon RX 6700 XT, 12 243 Mio dédiés, pilote 32.0.21045.29003. GPU intégré non énuméré parmi les adaptateurs matériels actifs. Radeon Chill désactivé globalement, HAGS indéterminé, mode développeur désactivé. RGA 2.15 avec le compilateur `amdxc64.dll` 8.18.10.0500 du pilote actif. Le binaire release avec capture provient de la CI verte du commit épinglé. [Environnement et empreintes](00-environment.md) · [CI archived](https://github.com/Ophi0n/VIper/actions)

## Mesuré

| Étape | Résultat et références |
| --- | --- |
| 0 — Paquet | Copie du paquet chaud de la campagne 17, 107 871 fichiers avant remplacement des binaires. L’artefact release a servi aux mesures et a été restauré après la capture. [Environnement](00-environment.md) |
| 1 — Justesse | Sur RX 6700 XT et WARP, H1, FMA exacte selon les modèles admis, arrondis f16 et constantes inline 64 bits passent. `v_mad_u64_u32` échoue sur 124 des 324 cas de retenue `i64` indiqués sur le GPU AMD. Aucun écart signalé dans le test en `dwords` ou sur WARP. Sept tests de fences et de files passent. Le banc synthétique Criterion est documenté. [Tests et journaux](01-tests.md) |
| 2 — Recensement | 19 045 programmes, 37 775 622 instructions, zéro programme non décodé. Le catalogue pondéré compte 121 formes sans niveau de confiance. Les sites touchent 66 programmes chauds pour bfe, 4 pour bfm, 37 pour mad24, 12 pour med3 et 10 pour mul24. Le test legacy compte 5 140 009 produits et zéro programme avec facteur constant dénormalisé. [Instructions, niveaux, sites et MODE par étage](02-counts.md) · [Catalogue](02-catalogue/catalogue.md) |
| 3 — RGA | 102 programmes traduits par stratégie. La variante de référence reproduit 22 des DXIL du dump et en modifie 80, avec un modèle hôte dépourvu de l’étalonnage formel de la campagne 16. L’appel initial n’a produit aucun listage. La reprise avec 94 signatures explicites et SM6.6 a donné 80 listages par stratégie, avec 14 pixels refusés par RGA et 8 mesh hors de son backend. Chaque variante modifie une partie des ISA comparables. `synth-mad24` retire au total 1 442 VALU et 47 SALU sur les 22 shaders modifiés. `fma-exact` ajoute 644 567 VALU et du scratch sur quatre programmes. Les huit tableaux complets incluent les registres et la couverture. [Exécution initiale](03-rga.md) · [Reprise et comparaisons statiques](03-rga/report.md) |
| 4 — Chauffe | Interruption du premier lancement sous pression disque et mémoire, puis reprise sur les écritures conservées. Le menu s’est libéré sur la reprise après 484 133 ms et 95 239 pipelines traités. Trois relevés à zéro. [Chauffe et reprise](04-warmup.md) |
| 5 — Manifeste | 19 048 programmes en 440 s, 0 conservée, 0 modifiée, 27 559 entrées nouvelles, 8 entrées non traduites. Code de sortie 0. [Manifeste](05-manifest.md) |
| 6 — Contrôle | Attente de 357 655 ms, trois relevés à zéro. Le jeu a pris la clé par sortie sur 19 048 programmes, avec 20 000 lectures affichées, zéro défaut de cache et zéro divergence signalée. [Démarrage de contrôle](06-check.md) |
| 7 — Chemin critique | Six passes jouées sur trois manches. Une seule paire admise pour le comparatif à cache chaud. A-1 donne 23,7 FPS et 42,1 ms/image, B-1 donne 25,3 FPS et 39,6 ms/image. Rapport B/A de 0,9406 descriptif. Le joueur a signalé « Aucune différence visible » après A-1. [Validation et mesures](07-ab-card-times.md) · [Chemin critique et bornes](07-critical-path.md) |
| 8 — Capture | Dix cibles, cinq compute et cinq pixel, classées par coût sur l’ensemble des relevés admis. Le build release avec capture termine sa fenêtre de 180 s à 21,8 FPS et 45,9 ms/image dans les relevés CardTimes retenus. Aucun retrait du GPU, aucune compilation signalée dans la fenêtre. La capture compte les appels indirects. Elle ouvre zéro paquet et écrit zéro manifeste. [Cibles, coûts, refus et couverture](08-capture.md) · [Étapes de rejeu](08-autolab.md) |

### Chemin critique

| Quantité de la seule passe instrumentée admise | ms/image |
| --- | ---: |
| Image complète | 39,600 |
| File graphique occupée | 29,950 |
| File graphique inactive | 10,477 |
| Inactivité liée à une soumission encore à envoyer | 4,884 |
| Inactivité derrière une attente de la file de copie | 3,714 |
| Sommeil de cadence | 0,000 |
| Image du titre en attente de la carte, W | 0,211 |
| Seuil s | 1,188 |

Les médianes de séries différentes ne s’additionnent pas exactement. Le coût de l’instrumentation et sa borne D restent indéterminés avec une seule paire. R1 à R5 sont écartés sur les valeurs de B-1, et les mesures ne départagent pas R6 et R7. Les bornes par cause et les autres lignes figurent dans [le rapport du chemin critique](07-critical-path.md).

### Écarts et limites

- Des analyses statiques indépendantes ont commencé pendant la copie du paquet. Le premier lancement de chauffe a été arrêté lorsque C: et la réserve de mémoire virtuelle sont tombés sous 0,6 Gio. La reprise a gardé le cache écrit. Le temps de chauffe de reprise et celui du démarrage de contrôle décrivent des états de cache différents. [Chauffe](04-warmup.md) · [Contrôle](06-check.md)
- Le rapport RGA combiné de l’outil refuse plusieurs dossiers qui contiennent chacun un `dxil.json`. Le second essai reprend la procédure documentée de préparation des signatures de la campagne 16, avec un agrégat calculé sur les listages de chaque stratégie. RGA ne renseigne aucune largeur de vague utilisable dans ces résultats. [RGA](03-rga.md)
- Les passes B-2, B-3 et A-3 ont un relevé avec un pipeline en création dans leur fenêtre. Les manches 2 et 3 sont exclues. Un accident de conduite est signalé sur B-2, sans heure précise. La session a gardé les six passes prévues. Le filtre CardTimes officiel garde aussi des relevés hors des 180 s dès qu’ils atteignent 2 000 draws par image. Leur nombre est consigné. [Validité des passes](07-ab-card-times.md) · [Couverture de B-1](07-critical-path.md)
- Le bilan de capture compte 34 345 plans entrés. Cinq cibles rencontrent un refus de correspondance avec la copie hôte de la texture et une cible est refusée pour son accès mémoire par adresse ou son usage de structures. Quatre cibles pixel portent des temps non nuls dans CardTimes mais aucun appel attribué par le producteur de paquets. [Lecture des refus](08-capture.md)

### Étapes écartées ou reportées

| Étape | Raison |
| --- | --- |
| 8a | L’artefact release avec capture a été utilisé. |
| 8c et 8d | Aucun paquet rejouable. Aucune variante évaluée par Autolab ni par le rejeu de la forme legacy fusionnée. |
| 8e | Aucun gagnant à vérifier. |
| Extension de CardTimes, A/B de runtime et vérification longue | Reportés comme le prévoit le protocole. Cela inclut `heap-pass`, `tex-ahead`, `alias-share`, `fed-upload`, `LARP_LATE_MOST` et les A/B de shaders pixel refusés. |
| Capture complémentaire et adoption après changement de traduction | Reportées. Il manque la couverture du chemin de capture ou un build suivant à valider. |
| Boucle de recherche et campagnes de laboratoire restantes de la 16 | Reportées, hors des essais de la présente campagne. |

[Protocole, étapes 8 et 9 et travaux reportés](https://github.com/Ophi0n/VIper/blob/viper/night/docs/viper/18-campagne-nuit.md)

## Estimé

Aucun gain de variante n’a été estimé à partir du recensement ou de RGA. Les FPS des deux passes admises et de la capture décrivent ces séances, sans estimation du coût causal de l’instrumentation ou de la capture.
