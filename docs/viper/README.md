# Documentation de VIper

VIper est un fork privé de recherche sur la performance et l'exactitude de [larp-amd](https://github.com/iceboerg00/larp-amd). Son ambition est d'en faire une référence technique : un traducteur de shaders rapide, fiable et documenté avec méthode, avec pour objectif à long terme 60 FPS natifs (sans génération d'images ni perte de qualité) sur une RX 6700 XT à 1080p.

**À lire avant tout chiffre.** Tout le travail d'ingénierie de VIper a été fait sur un Mac, sans Windows, sans carte AMD et sans fichiers du jeu. Presque chaque chiffre de performance de cette documentation est donc soit **mesuré par d'autres** (cité d'une issue ou d'une PR amont), soit **estimé**. Les seules choses vérifiées par ce projet lui-même sont : des vérifications de types, des tests unitaires, différentiels et de fuzzing sans GPU, et quatre passages verts de la CI GitHub Actions sous Windows (builds release et diagnostics, suite de tests complète, sans carte) sur `e01f4d3`, `18aa212`, `fd855bb` et `0fe51a6` ; celui de `53f9323` est en cours à la date de ce document. La première campagne de mesure sur la machine du propriétaire est préparée ([11-campagne-de-mesure.md](11-campagne-de-mesure.md)), pas encore faite.

## Ordre de lecture

| # | Document | Contenu |
|---|---|---|
| 1 | [01-etat-des-lieux.md](01-etat-des-lieux.md) | Où part le temps sur une RX 6700 XT, goulots classés |
| 2 | [02-modele-de-performance.md](02-modele-de-performance.md) | Roofline, occupation, Amdahl, chemin critique ; hypothèses H1 à H5 ; prédictions et réfutations |
| 3 | [03-traducteur.md](03-traducteur.md) | La chaîne de traduction, les pertes d'information, les causes classées, la préservation de la classe scalaire, ce qui est implémenté |
| 4 | [04-architectures-alternatives.md](04-architectures-alternatives.md) | Les autres architectures avec verdict, coût et expérience décisive ; le résultat négatif du DXIL d'origine ; le backend fidèle aux waves |
| 5 | [05-chemin-cpu.md](05-chemin-cpu.md) | Le chemin CPU : changements faits, étude de refonte, risques |
| 6 | [06-laboratoire.md](06-laboratoire.md) | Les outils : `viper-lab` et son modèle de divergence, `viper-census`, banc différentiel, fuzzer, corpus et portail, CI, scripts de banc |
| 7 | [07-protocole-de-mesure.md](07-protocole-de-mesure.md) | Le protocole de mesure reproductible sur le PC du propriétaire, et la lecture de chaque mesure |
| 8 | [08-feuille-de-route.md](08-feuille-de-route.md) | Expériences ordonnées, étapes d'ingénierie, classement des optimisations, inconnues |
| 9 | [09-journal-des-pistes.md](09-journal-des-pistes.md) | Pistes retenues, écartées, échouées ; constats et leur statut ; corrections des erreurs du projet |
| 10 | [10-invariance-par-partition.md](10-invariance-par-partition.md) | Note de conception : pour quels programmes le résultat ne dépend pas du regroupement des invocations en waves ; trois niveaux de spécialisation |
| 11 | [11-campagne-de-mesure.md](11-campagne-de-mesure.md) | La campagne de mesure : ce que fournit le propriétaire, le texte pour son agent (en anglais), les décisions qu'elle alimente, l'outillage manquant |
| 12 | [12-ir-typee.md](12-ir-typee.md) | L'IR typée (preuve de concept) : table d'instructions, outils dérivés, constats et leur statut, migration |
| 13 | [13-flot-par-wave.md](13-flot-par-wave.md) | Flot de contrôle par wave : l'élargissement existant (`widen`), l'analyse d'invariance par partition implémentée et ses preuves, `LARP_WAVE_FLOW=proven`, le cas W1 |
| A | [research-architectures.md](research-architectures.md) | Annexe sourcée : faits matériels vérifiés, compilateurs, architectures, DXIL d'origine, avec URL et étiquettes de vérification |
| B | [vir-design.md](vir-design.md) | Annexe technique en anglais de l'IR typée et du backend fidèle aux waves |

Pour mesurer : [11-campagne-de-mesure.md](11-campagne-de-mesure.md), puis [07-protocole-de-mesure.md](07-protocole-de-mesure.md) pour lire les résultats. Pour savoir quoi faire ensuite : [08-feuille-de-route.md](08-feuille-de-route.md).

## État des travaux

Classes de preuve : **mesuré par d'autres** (issue ou PR amont, non reproduit), **vérifié ici** (tests ou CI de ce projet, jamais sur carte), **estimé** (calcul à partir de mesures), **hypothèse**.

| Ligne de travail | État | Classe de preuve | Où |
|---|---|---|---|
| Audit de performance (où part le temps) | fait | mesuré par d'autres ; estimé pour la décomposition | [01](01-etat-des-lieux.md) |
| Modèle de performance | fait | estimé (constantes matérielles vérifiées dans des sources primaires) | [02](02-modele-de-performance.md) |
| Portage PR larp-amd 911 (sortie de boucle) | fait, dans `dev` | mesuré par d'autres ; vérifié ici par la CI | [03](03-traducteur.md), [09](09-journal-des-pistes.md) |
| Portage PR larp-amd 833 (série d'optimisations du traducteur) | fait, dans `dev` | mesuré par d'autres (RDNA 3/4 ; garde legacy seule sur RDNA 2) ; vérifié ici par la CI | [09](09-journal-des-pistes.md) |
| Chemin rapide des samplers | fait, dans `dev` | vérifié ici (CI, revue) ; microbenchmark Mac ; non mesuré en jeu | [05](05-chemin-cpu.md) |
| Six changements du chemin CPU | faits, dans `dev` | revue sans défaut ; CI verte depuis `18aa212` ; non mesurés | [05](05-chemin-cpu.md) |
| Étude de refonte du chemin CPU | faite, rien d'implémenté | lecture du code ; hypothèse pour les gains | [05](05-chemin-cpu.md) |
| Analyse d'uniformité | faite ; **cinq règles non sûres trouvées en revue, corrigées** | vérifié ici (tests ; CI verte sur `fd855bb`) | [03](03-traducteur.md) |
| `LARP_SCALAR_MEMORY` | inactif par défaut ; **pas exact en l'état de l'hôte** (répertoire de pages modifié pendant les listes) | lecture du code ; tests | [03](03-traducteur.md) |
| Commutateur d'idiome du produit legacy (`LARP_LEGACY_MUL_FORM`) | fait, dans `dev` | vérifié ici (formes exactes prouvées par test différentiel, par le portail du fuzzer et par le vérificateur de règles) ; effet sur le pilote Windows : hypothèse | [03](03-traducteur.md), [04](04-architectures-alternatives.md) |
| Raccourci du produit legacy par une constante | corrigé, dans `dev` | vérifié ici (test différentiel) | [09](09-journal-des-pistes.md) |
| Inexactitude de `v_readfirstlane_b32` | trouvée, **non corrigée** | vérifié ici (contre-exemple en test ignoré ; zone connue du fuzzer) | [03](03-traducteur.md) |
| Banc différentiel | fait, dans `dev` | vérifié ici | [06](06-laboratoire.md) |
| Fuzzer différentiel, réducteur, corpus, portail | fait, dans `dev` (`53f9323`) | vérifié ici : 540 000 programmes, trois constats F1 à F3 **ouverts** ; CI de `53f9323` en cours | [06](06-laboratoire.md), [09](09-journal-des-pistes.md) |
| IR typée (preuve de concept, tests seulement) | faite, dans `dev` (`0fe51a6`) ; migration à l'étape 0 | vérifié ici ; constats N1, N2, W1 et autres **ouverts** | [12](12-ir-typee.md), [vir-design](vir-design.md) |
| Backend fidèle aux waves | preuve de concept sur programmes synthétiques | vérifié ici par interprètes seulement ; gain : hypothèse | [04](04-architectures-alternatives.md) |
| Invariance par partition | analyse implémentée (`emit/partition.rs`, branche `viper/wave-flow`) ; émission par région derrière `LARP_WAVE_FLOW=proven`, désactivée par défaut | vérifié ici (test métamorphique, portail du fuzzer) ; jamais sur carte | [10](10-invariance-par-partition.md), [13](13-flot-par-wave.md) |
| Modèle de divergence dans `viper-lab` | fait, dans `dev` | vérifié ici sur programmes synthétiques ; **non calibré** | [06](06-laboratoire.md) |
| `viper-lab` | fait, dans `dev` | vérifié ici par tests ; jamais exécuté sur des données réelles ni avec RGA | [06](06-laboratoire.md) |
| `viper-census` | fait, dans `dev` | vérifié ici (29 tests, 381 conteneurs PC) ; jamais lu de conteneur console | [06](06-laboratoire.md) |
| Sondes matérielles (`wave_layout.hlsl`, `semantic_probe.hlsl`) et leur programme d'exécution `viper-probe` | faits, dans `dev` (`bd18db8`) ; **jamais exécutés sur une carte** ; contrôle des listings par RGA à la main | `viper-probe` : écrit sans Windows, première exécution en CI sur WARP (rien sur RDNA 2, MODE, NaN) | [06](06-laboratoire.md), [12](12-ir-typee.md), [11](11-campagne-de-mesure.md) |
| Nouveaux outils du laboratoire (`cardtimes`, `calibrate`, `console --opcodes`, `backend rga --amdxc`) ; conteneurs des deux formes de la preuve de concept (`VIR_EMIT_DUMP`) | faits, dans `dev` (`bd18db8`) | vérifiés ici par tests sur données synthétiques ; lecteurs jamais confrontés à une vraie sortie de RGA ni à un vrai `play.log` | [06](06-laboratoire.md), [11](11-campagne-de-mesure.md) |
| CI Windows et Linux | faite | vérifié ici (quatre passages verts ; `53f9323` en cours) | [06](06-laboratoire.md) |
| Scripts de banc PowerShell | écrits, **jamais exécutés** | — | [07](07-protocole-de-mesure.md) |
| DXIL d'origine | **résultat négatif** pour ce titre, à confirmer par le recensement | mesuré par d'autres (communauté) | [04](04-architectures-alternatives.md) |
| Architectures alternatives (Vulkan, RADV, CBV, passe-plat, super-optimisation) | évaluées, rien d'entrepris | estimé (coûts) ; hypothèse (gains) | [04](04-architectures-alternatives.md) |
| Mesures sur la machine du propriétaire | **campagne préparée, pas encore faite** | — | [11](11-campagne-de-mesure.md) |

## Conventions

- Langue : français ; identifiants de code, commutateurs et commandes en `code`, non traduits. Exceptions : l'annexe [vir-design.md](vir-design.md) et le texte pour l'agent de [11-campagne-de-mesure.md](11-campagne-de-mesure.md), en anglais.
- Chaque chiffre porte son unité et sa provenance (qui a mesuré, sur quoi) ou le mot « estimé » ou « hypothèse ». « Rapport d'ingénierie » désigne les comptes rendus des branches de travail, quand le chiffre n'est pas écrit dans un fichier du dépôt.
- Les références `fichier:ligne` sont celles de l'arbre indiqué en tête de chaque document ; le code a bougé depuis, les noms de fonctions sont la référence stable.
- Les branches nommées (`viper/…`) sont celles du dépôt de VIper ; `dev` contient tout ce qui est dit « fait ».
