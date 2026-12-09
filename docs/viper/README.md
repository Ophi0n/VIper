# Documentation de VIper

VIper est un fork privé de recherche sur la performance et l'exactitude de [larp-amd](https://github.com/iceboerg00/larp-amd). Son ambition est d'en faire une référence technique : un traducteur de shaders rapide, fiable et documenté avec méthode, avec pour objectif à long terme 60 FPS natifs (sans génération d'images ni perte de qualité) sur une RX 6700 XT à 1080p.

**À lire avant tout chiffre.** Tout le travail d'ingénierie de VIper a été fait sur un Mac, sans Windows, sans carte AMD et sans fichiers du jeu. Presque chaque chiffre de performance de cette documentation est donc soit **mesuré par d'autres** (cité d'une issue ou d'une PR amont), soit **estimé**. Les seules choses vérifiées par ce projet lui-même sont : des vérifications de types, des tests unitaires et différentiels, et un passage vert de la CI GitHub Actions sous Windows (builds release et diagnostics, suite de tests complète) sur le commit `e01f4d3`.

## Ordre de lecture

| # | Document | Contenu |
|---|---|---|
| 1 | [01-etat-des-lieux.md](01-etat-des-lieux.md) | Où part le temps sur une RX 6700 XT, goulots classés |
| 2 | [02-modele-de-performance.md](02-modele-de-performance.md) | Roofline, occupation, Amdahl, chemin critique ; hypothèses H1 à H5 ; prédictions et réfutations |
| 3 | [03-traducteur.md](03-traducteur.md) | La chaîne de traduction, les pertes d'information, les causes classées, la préservation de la classe scalaire, ce qui est implémenté |
| 4 | [04-architectures-alternatives.md](04-architectures-alternatives.md) | Les autres architectures avec verdict, coût et expérience décisive ; le résultat négatif du DXIL d'origine |
| 5 | [05-chemin-cpu.md](05-chemin-cpu.md) | Le chemin CPU : changements faits, étude de refonte, risques |
| 6 | [06-laboratoire.md](06-laboratoire.md) | Les outils : `viper-lab`, `viper-census`, banc différentiel, fuzzer, CI, scripts de banc |
| 7 | [07-protocole-de-mesure.md](07-protocole-de-mesure.md) | Le protocole de mesure reproductible sur le PC du propriétaire |
| 8 | [08-feuille-de-route.md](08-feuille-de-route.md) | Expériences ordonnées, étapes d'ingénierie, classement des optimisations, inconnues |
| 9 | [09-journal-des-pistes.md](09-journal-des-pistes.md) | Pistes retenues, écartées, échouées ; corrections des erreurs du projet |
| A | [research-architectures.md](research-architectures.md) | Annexe sourcée : faits matériels vérifiés, compilateurs, architectures, DXIL d'origine, avec URL et étiquettes de vérification |

Pour mesurer tout de suite : [07-protocole-de-mesure.md](07-protocole-de-mesure.md). Pour savoir quoi faire ensuite : [08-feuille-de-route.md](08-feuille-de-route.md).

## État des travaux

Classes de preuve : **mesuré par d'autres** (issue ou PR amont, non reproduit), **vérifié ici** (tests ou CI de ce projet, jamais sur carte), **estimé** (calcul à partir de mesures), **hypothèse**.

| Ligne de travail | État | Classe de preuve | Où |
|---|---|---|---|
| Audit de performance (où part le temps) | fait | mesuré par d'autres ; estimé pour la décomposition | [01](01-etat-des-lieux.md) |
| Modèle de performance | fait | estimé (constantes matérielles vérifiées dans des sources primaires) | [02](02-modele-de-performance.md) |
| Portage PR larp-amd 911 (sortie de boucle) | fait, dans `dev` | mesuré par d'autres ; vérifié ici par la CI (`e01f4d3`) | [03](03-traducteur.md), [09](09-journal-des-pistes.md) |
| Portage PR larp-amd 833 (série d'optimisations du traducteur) | fait, dans `dev` | mesuré par d'autres (RDNA 3/4 ; garde legacy seule sur RDNA 2) ; vérifié ici par la CI | [09](09-journal-des-pistes.md) |
| Chemin rapide des samplers | fait, dans `dev` | vérifié ici (CI, revue) ; microbenchmark Mac ; non mesuré en jeu | [05](05-chemin-cpu.md) |
| Six changements du chemin CPU | faits, dans `dev` | revue sans défaut ; non passés par la CI ; non mesurés | [05](05-chemin-cpu.md) |
| Étude de refonte du chemin CPU | faite, rien d'implémenté | lecture du code ; hypothèse pour les gains | [05](05-chemin-cpu.md) |
| Analyse d'uniformité et `LARP_SCALAR_MEMORY` | faite, inactive par défaut ; **corrections en cours** (`viper/scalar-fixes`) | vérifié ici par tests ; cinq règles non sûres trouvées en revue | [03](03-traducteur.md) |
| Commutateur d'idiome du produit legacy (`LARP_LEGACY_MUL_FORM`) | fait, dans `dev` | vérifié ici (formes exactes prouvées par test différentiel) ; effet sur le pilote Windows : hypothèse | [03](03-traducteur.md), [04](04-architectures-alternatives.md) |
| Raccourci du produit legacy par une constante | corrigé, dans `dev` | vérifié ici (test différentiel) | [09](09-journal-des-pistes.md) |
| Inexactitude de `v_readfirstlane_b32` | trouvée, **non corrigée** | vérifié ici (contre-exemple en test ignoré) | [03](03-traducteur.md) |
| Banc différentiel | fait, dans `dev` | vérifié ici | [06](06-laboratoire.md) |
| Fuzzer différentiel | **en cours** (`viper/fuzz`) | — | [06](06-laboratoire.md) |
| `viper-lab` | fait, dans `dev` | vérifié ici par tests ; jamais exécuté sur des données réelles ni avec RGA | [06](06-laboratoire.md) |
| `viper-census` | fait, dans `dev` | vérifié ici (29 tests, 381 conteneurs PC) ; jamais lu de conteneur console | [06](06-laboratoire.md) |
| CI Windows et Linux | faite | vérifié ici (un passage vert) | [06](06-laboratoire.md) |
| Scripts de banc PowerShell | écrits, **jamais exécutés** | — | [07](07-protocole-de-mesure.md) |
| DXIL d'origine | **résultat négatif** pour ce titre, à confirmer par le recensement | mesuré par d'autres (communauté) | [04](04-architectures-alternatives.md) |
| Architectures alternatives (Vulkan, RADV, CBV, passe-plat, super-optimisation) | évaluées, rien d'entrepris | estimé (coûts) ; hypothèse (gains) | [04](04-architectures-alternatives.md) |
| Mesures sur la machine du propriétaire | **pas encore faites** | — | [07](07-protocole-de-mesure.md) |

## Conventions

- Langue : français ; identifiants de code, commutateurs et commandes en `code`, non traduits.
- Chaque chiffre porte son unité et sa provenance (qui a mesuré, sur quoi) ou le mot « estimé » ou « hypothèse ».
- Les références `fichier:ligne` sont celles de l'arbre indiqué en tête de chaque document ; le code a bougé depuis, les noms de fonctions sont la référence stable.
- Les branches nommées (`viper/…`) sont celles du dépôt de VIper ; `dev` contient tout ce qui est dit « fait ».
