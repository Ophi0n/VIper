# Documentation de VIper

*VIper — Less overhead. More power.*

VIper est un fork privé de recherche sur la performance et l'exactitude de [larp-amd](https://github.com/iceboerg00/larp-amd). Son ambition est d'en faire une référence technique : un traducteur de shaders rapide, fiable et documenté avec méthode, avec pour objectif à long terme 60 FPS natifs (sans génération d'images ni perte de qualité) sur une RX 6700 XT à 1080p.

**À lire avant tout chiffre.** Le travail d'ingénierie de VIper a été fait sur un Mac, sans Windows, sans carte AMD et sans fichiers du jeu. Les chiffres de cette documentation sont donc de cinq sortes, toujours distinguées : **mesuré sur la carte du propriétaire** (la première campagne de mesure, le 9 décembre 2026 : RX 6700 XT, Ryzen 5 5600G, 16 Go, build `bd18db8`, branche `viper/results/2026-12-09-rx6700xt` ; la session en jeu a tourné pendant que 26 576 à 36 557 pipelines restaient en compilation et avec l'instrumentation active, ce n'est pas une référence) ; **mesuré par d'autres** (issue ou PR amont, fork voisin, non reproduit) ; **vérifié ici** (types, tests unitaires, différentiels et de fuzzing sans GPU, et la CI GitHub Actions sous Windows, sans carte : chaque état intégré dans `dev` jusqu'à `1f079d6` a construit et passé ses tests ; le passage de la tête actuelle, `1c02f5a`, est en cours) ; **estimé** ; **hypothèse**. Aucun changement de VIper postérieur à `bd18db8` n'a encore été mesuré en jeu ; la seconde campagne, à cache chaud, est préparée ([15-campagne-cache-chaud.md](15-campagne-cache-chaud.md)).

## Ordre de lecture

| # | Document | Contenu |
|---|---|---|
| 1 | [01-etat-des-lieux.md](01-etat-des-lieux.md) | Où part le temps sur une RX 6700 XT, mesuré sur la carte du propriétaire là où c'est possible ; goulots classés par poids mesuré |
| 2 | [02-modele-de-performance.md](02-modele-de-performance.md) | Roofline, occupation, Amdahl, chemin critique ; hypothèses H1 à H5 ; prédictions, et leur confrontation à la mesure |
| 3 | [03-traducteur.md](03-traducteur.md) | La chaîne de traduction, les pertes d'information, les causes classées, la classe scalaire, le produit legacy (preuves, mode gardé), le produit-somme fusionné, les constats du fuzzer corrigés |
| 4 | [04-architectures-alternatives.md](04-architectures-alternatives.md) | Les autres architectures avec verdict, coût et expérience décisive ; le résultat négatif du DXIL d'origine ; le backend fidèle aux waves |
| 5 | [05-chemin-cpu.md](05-chemin-cpu.md) | Le chemin CPU : changements faits, étude de refonte, risques |
| 6 | [06-laboratoire.md](06-laboratoire.md) | Les outils : `viper-lab` et son modèle de divergence, `viper-census`, `viper-probe`, banc différentiel, fuzzer, corpus et portail, CI, scripts de banc ; ce que leur première exécution réelle a montré |
| 7 | [07-protocole-de-mesure.md](07-protocole-de-mesure.md) | Le protocole de mesure reproductible sur le PC du propriétaire, et la lecture de chaque mesure |
| 8 | [08-feuille-de-route.md](08-feuille-de-route.md) | Les deux fronts (code traduit, attentes de la carte) et la mesure qui décide entre eux ; inconnues, expériences, étapes, classement par poids mesuré |
| 9 | [09-journal-des-pistes.md](09-journal-des-pistes.md) | Pistes retenues, écartées, réfutées, confirmées ; constats et leur statut ; corrections des erreurs et des lectures du projet |
| 10 | [10-invariance-par-partition.md](10-invariance-par-partition.md) | Note de conception : pour quels programmes le résultat ne dépend pas du regroupement en waves ; ce qui en est implémenté et ce qui reste conjecture |
| 11 | [11-campagne-de-mesure.md](11-campagne-de-mesure.md) | La première campagne de mesure (archive) : le texte donné à l'agent du propriétaire, les décisions qu'elle alimentait |
| 12 | [12-ir-typee.md](12-ir-typee.md) | L'IR typée (preuve de concept) : table d'instructions, outils dérivés, constats, migration |
| 13 | [13-flot-par-wave.md](13-flot-par-wave.md) | Flot de contrôle par wave : l'élargissement existant (`widen`, `LARP_AMD_WIDEN`), l'analyse d'invariance implémentée et ses preuves, `LARP_WAVE_FLOW=proven`, le cas W1 |
| 14 | [14-soumission-anticipee.md](14-soumission-anticipee.md) | Les attentes de la carte : ce que mesure chaque catégorie « between lists », le portage de la PR larp-amd 832, le chemin critique de `cardtimes`, la soumission anticipée en cinq étapes (rien d'implémenté) |
| 15 | [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md) | Seconde campagne à cache chaud, jamais lancée : retirée, ses mesures essentielles (chemin critique CPU/GPU, attente du titre sur la carte, coût de l'instrumentation) sont intégrées à la [18](18-campagne-nuit.md) |
| 16 | [16-campagne-laboratoire.md](16-campagne-laboratoire.md) | La première validation matérielle du laboratoire : ce qu'elle valide, ce que le propriétaire prépare, texte pour l'agent (en anglais), décisions |
| 17 | [17-campagne-autolab.md](17-campagne-autolab.md) | Campagne courte et prioritaire : la chaîne autolab de la capture au verdict en jeu, et une première optimisation trouvée par l'expérience ; à lancer avant la 16, au même commit |
| 18 | [18-campagne-nuit.md](18-campagne-nuit.md) | Validation sur la RX 6700 XT des travaux de la nuit (Verify, Synth, corrections du traducteur, cache, runtime), épinglée sur `51ad095` de `viper/night` ; après la 17 |
| nuit | [nuit/README.md](nuit/README.md) | Bilan de la nuit autonome : recherches, catalogue des instructions, validation des traductions, oracles, synthèse, apports amont, état de la CI, limites |
| L | [lab/README.md](lab/README.md) | Le laboratoire autonome : la boucle, chaque outil et sa commande, statut, limitations, feuille de route, synthèse des recherches |
| A | [research-architectures.md](research-architectures.md) | Annexe sourcée : faits matériels vérifiés, compilateurs, architectures, DXIL d'origine, avec URL et étiquettes de vérification |
| B | [vir-design.md](vir-design.md) | Annexe technique en anglais de l'IR typée et du backend fidèle aux waves |

Pour mesurer : [17-campagne-autolab.md](17-campagne-autolab.md) puis [18-campagne-nuit.md](18-campagne-nuit.md), puis [07-protocole-de-mesure.md](07-protocole-de-mesure.md) pour lire les résultats. Pour savoir quoi faire ensuite : [08-feuille-de-route.md](08-feuille-de-route.md).

## Le laboratoire

La phase `viper/autolab` a construit un laboratoire autour de la boucle observer, hypothèse, variantes, vérification, compilation, mesure, sélection, apprentissage. Sa carte, le statut de chaque outil, ses limitations et sa feuille de route sont dans [lab/README.md](lab/README.md) ; sa première validation sur la carte du propriétaire dans [16-campagne-laboratoire.md](16-campagne-laboratoire.md). Les documents par outil :

- résultats, statistiques et plans : [lab/resultats.md](lab/resultats.md) ; architecture : [lab/architecture.md](lab/architecture.md) ; état de départ : [lab/audit.md](lab/audit.md) ;
- options du traducteur comme valeur : [lab/options.md](lab/options.md) ;
- microbenchmarks CPU : [lab/microbenchmarks.md](lab/microbenchmarks.md) ; cycle de développement et réexamen des samplers : [lab/mesures-workflow.md](lab/mesures-workflow.md) ;
- laboratoire GPU : [lab/laboratoire-gpu.md](lab/laboratoire-gpu.md) ;
- preuves SMT : [lab/preuves-smt.md](lab/preuves-smt.md) ; fuzzing : [lab/fuzzing.md](lab/fuzzing.md) ;
- capture et rejeu : [lab/capture-niveau-a.md](lab/capture-niveau-a.md), [lab/capture-niveau-c.md](lab/capture-niveau-c.md) ;
- autoréglage : [lab/autotuning.md](lab/autotuning.md) ;
- recherches : [lab/recherche-mesure.md](lab/recherche-mesure.md), [lab/recherche-gpu.md](lab/recherche-gpu.md), [lab/recherche-compilateurs.md](lab/recherche-compilateurs.md), [lab/recherche-autotuning.md](lab/recherche-autotuning.md), [lab/recherche-capture-rejeu.md](lab/recherche-capture-rejeu.md).

Rien du laboratoire n'a encore tourné sur la carte : ses temps viennent du Mac ou de WARP et ne servent jamais de verdict.

## État des travaux

Classes de preuve : **mesuré sur la carte du propriétaire** (première campagne, sous ses réserves), **mesuré par d'autres** (issue, PR amont ou fork voisin, non reproduit), **vérifié ici** (tests ou CI de ce projet, sans carte), **estimé** (calcul à partir de mesures), **hypothèse**.

| Ligne de travail | État | Classe de preuve | Où |
|---|---|---|---|
| Où part le temps sur la RX 6700 XT | fait ; image 45,55 ms, travail de la carte 31,03 ms, 15,53 ms entre les listes | mesuré sur la carte du propriétaire (pendant la compilation, instrumenté) | [01](01-etat-des-lieux.md) |
| Modèle de performance | fait ; confronté à la mesure : fourchette tenue, piste des ombres réfutée, chemin critique (W) non mesuré | estimé ; mesuré pour la confrontation | [02](02-modele-de-performance.md) |
| Portage PR larp-amd 911 (sortie de boucle) | fait, dans `dev` | mesuré par d'autres ; vérifié ici par la CI | [03](03-traducteur.md), [09](09-journal-des-pistes.md) |
| Portage PR larp-amd 833 (série d'optimisations du traducteur) | fait, dans `dev` ; opérations demi-flottant natives corrigées (sous sonde, `a847872`) | mesuré par d'autres (RDNA 3/4) ; sonde en échec mesurée sur la carte du propriétaire | [03](03-traducteur.md), [09](09-journal-des-pistes.md) |
| Portage PR larp-amd 832 (attentes de la carte) | fait, dans `dev` ; tas mappé **opt-in** (`LARP_FED_GPU_UPLOAD`), tampons entiers à partir de 16 Gio seulement | mesuré par d'autres ; vérifié ici par la CI ; jamais exécuté sur une carte | [14](14-soumission-anticipee.md) |
| Élargissement de `39f0e9aeb156a61c` sur AMD (`LARP_AMD_WIDEN`), porté de `missionaryj/lisan-al-gaib` | fait, actif par défaut | mesuré par l'auteur de ce fork (RX 7700 XT : 1,20 → 0,74 ms) ; non mesuré ici | [13](13-flot-par-wave.md) |
| Produit legacy : preuves (`LARP_LEGACY_MUL_PROOFS`) | fait, inactif par défaut | vérifié ici (règles, portail : 3 001 traductions changées, 0 constat) ; effet inconnu | [03](03-traducteur.md) |
| Produit legacy : mode gardé (`LARP_FAST_LEGACY_MUL=guarded`), porté de `missionaryj/lisan-al-gaib` | fait, opt-in, **inexact** | mesuré par l'auteur de ce fork (−11,7 % de temps GPU sur ses programmes) ; non mesuré ici | [03](03-traducteur.md) |
| Produit-somme fusionné (`LARP_FMA_FORM`) | commutateur d'expérience ; `FMad` mesuré non fusionné par le pilote | mesuré sur la carte du propriétaire (sondes) ; formes : non mesurées | [03](03-traducteur.md) |
| Commutateur d'idiome du produit legacy (`LARP_LEGACY_MUL_FORM`) | fait ; **aucun idiome replié par le pilote** | mesuré sur la carte du propriétaire (RGA) | [03](03-traducteur.md), [09](09-journal-des-pistes.md) |
| Chemin rapide des samplers | fait, dans `dev` | microbenchmark sur le CPU du propriétaire publié comme « 121,7 → 0,4 ns », **mal lu** (temps mural divisé par threads × appels, dispositif sans les coûts réels) : environ 974 → 3,2 ns par thread et par appel (estimé) ; modèle sain depuis (`viper-bench`) ; **non mesuré en jeu** | [05](05-chemin-cpu.md), [09](09-journal-des-pistes.md) 9.5 |
| Six changements du chemin CPU | faits, dans `dev` | revue sans défaut ; CI ; non mesurés | [05](05-chemin-cpu.md) |
| Étude de refonte du chemin CPU ; soumission anticipée en cinq étapes | faites, **rien d'implémenté** | lecture du code ; hypothèse pour les gains | [05](05-chemin-cpu.md), [14](14-soumission-anticipee.md) |
| Analyse d'uniformité | faite ; cinq règles non sûres trouvées en revue, corrigées | vérifié ici | [03](03-traducteur.md) |
| `LARP_SCALAR_MEMORY` | inactif ; **pas exact en l'état de l'hôte** | lecture du code ; tests | [03](03-traducteur.md) |
| Inexactitude de `v_readfirstlane_b32` sur des waves qui ne sont pas celles de la console | trouvée, non corrigée | vérifié ici | [03](03-traducteur.md) |
| Constats du fuzzer F1, F2, F3 | **corrigés** (F2 : refus des programmes mal traduits) ; effet des refus sur le titre non mesuré | vérifié ici (60 000 graines : désaccords 9 → 0) | [03](03-traducteur.md), [09](09-journal-des-pistes.md) |
| Constat W1 | ouvert ; confirmé sur matériel ; compté (`scalar_escapes`) | mesuré sur la carte du propriétaire (preuve de concept) | [13](13-flot-par-wave.md), [09](09-journal-des-pistes.md) |
| Banc différentiel, fuzzer, corpus, portail | faits, dans `dev` | vérifié ici | [06](06-laboratoire.md) |
| IR typée (preuve de concept, tests seulement) | faite ; migration à l'étape 0 | vérifié ici ; émissions mesurées sur la carte du propriétaire | [12](12-ir-typee.md), [vir-design](vir-design.md) |
| Invariance par partition et `LARP_WAVE_FLOW=proven` | analyse implémentée ; émission par région en opt-in | vérifié ici (test métamorphique : 5 870 prouvés invariants, 0 variant ; portail) ; jamais sur carte ; théorème non démontré | [10](10-invariance-par-partition.md), [13](13-flot-par-wave.md) |
| Backend fidèle aux waves (preuve de concept) | exact sur la carte pour trois programmes synthétiques ; aucun gain de registres sur eux | mesuré sur la carte du propriétaire | [04](04-architectures-alternatives.md), [13](13-flot-par-wave.md) |
| Sondes matérielles et `viper-probe` | exécutées sur la carte : waves 1-D = console, 2-D en blocs 2x2 ; N2 non tranché | mesuré sur la carte du propriétaire | [06](06-laboratoire.md) |
| Modèle de divergence | calibré : Spearman 0,61 (0,75) sur douze programmes ; **pas utilisable** comme fonction objectif | mesuré sur la carte du propriétaire | [06](06-laboratoire.md) |
| `viper-lab` (dont `cardtimes` et son chemin critique) | fait ; a lu de vraies données (une erreur de lecture corrigée) ; chemin critique jamais lu sur un vrai journal | vérifié ici ; première exécution réelle | [06](06-laboratoire.md) |
| `viper-census` | fait ; a lu les fichiers du jeu, pas les archives empaquetées ni le dump | vérifié ici | [06](06-laboratoire.md) |
| CI Windows et Linux | faite | vérifié ici (verte jusqu'à `1f079d6` ; `1c02f5a` en cours) | [06](06-laboratoire.md) |
| Scripts de banc PowerShell | écrits ; **non exécutés** à notre connaissance | — | [07](07-protocole-de-mesure.md) |
| DXIL d'origine | **résultat négatif** pour ce titre ; le recensement des fichiers du jeu ne l'a ni confirmé ni infirmé | mesuré par d'autres (communauté) | [04](04-architectures-alternatives.md), [09](09-journal-des-pistes.md) |
| Architectures alternatives (Vulkan, RADV, CBV, passe-plat, super-optimisation) | évaluées, rien d'entrepris | estimé (coûts) ; hypothèse (gains) | [04](04-architectures-alternatives.md) |
| Première campagne de mesure | **faite** (étapes 0 à 6) | mesuré sur la carte du propriétaire | [11](11-campagne-de-mesure.md) |
| Seconde campagne, cache chaud | retirée, intégrée à la campagne 18 | — | [15](15-campagne-cache-chaud.md), [18](18-campagne-nuit.md) |
| Laboratoire autonome (`viper/autolab`) : résultats et statistiques, options en valeur, microbenchmarks, laboratoire GPU, preuves SMT, fuzzing, capture A et C, autoréglage | écrit ; testé sur le Mac ; premier passage de CI vert (exécution archived, `a1be5eb`), second passage sur la branche entièrement fusionnée en cours ; rien sur la carte | vérifié ici | [lab/README.md](lab/README.md) |
| Lecture déchirée d'un enregistrement de descripteur (`read_words`) | **corrigée** (`9f7cd57`) ; jamais exécutée sous Windows | vérifié ici (assembleur release Windows) | [09](09-journal-des-pistes.md) 9.4 |
| Première validation matérielle du laboratoire | préparée, pas encore faite | — | [16](16-campagne-laboratoire.md) |

## Conventions

- Langue : français ; identifiants de code, commutateurs et commandes en `code`, non traduits. Exceptions : l'annexe [vir-design.md](vir-design.md) et les textes pour l'agent de [11-campagne-de-mesure.md](11-campagne-de-mesure.md), [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md) et [16-campagne-laboratoire.md](16-campagne-laboratoire.md), en anglais.
- Chaque chiffre porte son unité et sa provenance (qui a mesuré, sur quoi) ou le mot « estimé » ou « hypothèse ». « Rapport d'ingénierie » désigne les comptes rendus des branches de travail, quand le chiffre n'est pas écrit dans un fichier du dépôt.
- Les références `fichier:ligne` sont celles de l'arbre indiqué en tête de chaque document ; le code a bougé depuis, les noms de fonctions sont la référence stable.
- Les branches nommées (`viper/…`) sont celles du dépôt de VIper ; `dev` contient tout ce qui est dit « fait ».
