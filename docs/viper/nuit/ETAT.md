# État de la nuit du 10 décembre 2026

Journal de travail de la nuit « Verify, Synth, Autolab, Upstream ». Il sert à reprendre après une compression du contexte et à dire au réveil ce qui est fait, ce qui ne l'est pas, et où.

## Référence préservée

- Campagnes 16 et 17 épinglées sur `97ade3e` (`97ade3e34ceaa1294a37d8fc0db6dadff14381e9`), exécution de CI archived verte en entier, tag `lab-campaigns-16-17`, branche `viper/autolab` (documents au bout : `e9e62ca`). Plus rien ne touche cette branche cette nuit.
- Travail de nuit : branche d'intégration `viper/night`, issue de `viper/autolab` ; chaque chantier sur sa branche, fusionné dans `viper/night` après relecture et tests.

## Chantiers

| Chantier | Branche | Document | État |
|---|---|---|---|
| Recherche upstream (LARP-AMD, LarpCity, VIctory, Darner, lisan) | — | `nuit/upstream.md` | fait |
| Recherche : références indépendantes de l'ISA | — | `nuit/references-isa.md` | fait |
| Recherche : synthèse et superoptimisation | — | `nuit/recherche-synthese.md` | fait |
| Verify : oracles (llvm-mc en CI, vecteurs matériels de rocjitsu, rj-arith, registre des désaccords) | `viper/verify-oracles` | `nuit/oracles.md` | fusionné, différences triées (`viper/verify-oracles-2`, `-3`) |
| Verify : catalogue des instructions et couverture | `viper/verify-catalog` | `nuit/catalogue.md` | fusionné |
| Verify : corrections du décodeur | `viper/verify-decoder` | `nuit/catalogue.md` | fusionné |
| Verify : validation des traductions (SMT, DXIL émis) | `viper/verify-tv` | `nuit/validation-traductions.md` | fusionné |
| Verify : FMA exacte et corrections des modificateurs | `viper/verify-fixes` | `nuit/corrections-traducteur.md` | fusionné |
| Synth : moteur de synthèse | `viper/synth` | `nuit/synth.md` | fusionné |
| Upstream : clé du cache et manifeste de traduction | `viper/up-cache` | `nuit/cache.md` | fusionné |
| Upstream : correctifs du traducteur, vérifiés | `viper/up-translator` | `nuit/upstream-traducteur.md` | fusionné |
| Upstream : stabilité et chemins CPU | `viper/up-runtime` | `nuit/upstream-runtime.md` | fusionné ; CI archived en cours |
| Relier Synth, Verify et Autolab (règles exportées, appliquées, prouvées, mesurables) | `viper/synth-link` | `nuit/synth-integration.md` | fusionné |
| Rejeu chronométrant une variante non identique (coût de l'exactitude) | `viper/replay-cost` | `lab/autolab.md` | fusionné |
| Bilan du matin et campagne 18 | — | `nuit/README.md`, `18-campagne-nuit.md` | fait ; campagne 18 épinglée sur `35375451` |
| Fuzzer nourri par Verify | `viper/fuzz-verify`, `-2` | `nuit/fuzzing-verify.md` | fusionné |

## Décisions

- z3 en sous-processus partout ; aucun nouvel outil système installé cette nuit.
- Format des verdicts de validation : `viper.tv/1` (défini par le chantier catalogue, suivi par la validation).
- Registre des règles de synthèse : `viper.rule/1`.

## Journal

- Campagnes 16 et 17 épinglées, tag poussé, branche `viper/night` ouverte.
- Recherche sur la synthèse rendue : chercher sans solveur sur des évaluateurs concrets, z3 pour prouver ; diviser pour régner sur les gardes legacy ; règles générées en Rust incluses par le traducteur. Transmise au chantier Synth.
- Recherche sur les références rendue. Le XML d'AMD est sous MIT ; llvm-mc sert de décodeur indépendant en CI Linux ; rocjitsu (MIT) fournit des vecteurs matériels RX 6800 XT. Trois constats changent nos hypothèses : C2 (zéro testé après la mise à zéro des dénormaux) est soutenu par LLVM, NIR et une capture RDNA 1, d'où la correction `is_normal()` confiée au chantier de validation ; sur GFX10.3, VOP2 6 et VOP3 0x106/0x140 sont les formes legacy fusionnées (un seul arrondi), alors que VIper les nomme et peut-être les traite en deux temps, première traduction suspecte ; deux NaN dans `v_min/max_f32` donnent src0 d'après les captures, ce qui tranche N2. Chantier « oracles » lancé.
- Rapport upstream rendu. larp-amd n'a pas bougé depuis notre base ; LarpCity a 634 commits absents de VIper. Le mécanisme d'invalidation par portes de LarpCity est jugé fragile et sans gain sur notre historique ; ce qui marche pour nous est l'équivalence de sortie : correction de quatre défauts de la clé, puis activation du manifeste de traduction hérité. Trois chantiers d'intégration lancés : cache, traducteur, runtime.
- Runtime upstream fusionné : références de fence (correctif actif par défaut, quatre tests Windows), passe du tas, avance des textures, ordre des pipelines derrière interrupteurs.
- Catalogue fusionné : 1 887 formes de 1 153 instructions depuis le XML d'AMD (MIT). Le décodeur concorde sur 1 846 formes. Les deux plus gros constats sont VOP3 0x140, la forme legacy fusionnée sur RDNA 2, utilisée 22 823 fois par le titre et traduite en deux temps, et deux vrais bogues de décodage (SDWA de `v_*_co_ci_u32`, `ds_wrap_rtn_b32`). Chantier « décodeur » lancé.
- Validation des traductions fusionnée : de 33 à 471 formes (204 opcodes) ; 343 prouvées, 65 seulement par liberté de l'hôte, 54 réfutées, 1 inconnue, 8 non traduites. Bogue F1 corrigé (constante dénormale du raccourci legacy, preuve sous le MODE du titre). Restent : formes legacy fusionnées (T3/C4), OMOD (46 formes), modificateurs de `v_cndmask_b32` (T5). Chantiers « corrections » (FMA exacte par arrondi impair en f64, modificateurs) et « fuzzer nourri par Verify » lancés.
- Fusionnés : correctifs amont du traducteur (retenue de `v_mad_u64_u32`, lane wave32, constantes 64 bits, drapeaux robustes aux paniques ; identité à l'octet sur 180 000 traductions sans interrupteur), oracles (326 vecteurs matériels, contrôle du décodeur contre LLVM, registre de 13 désaccords ; OMOD ignoré sur RDNA 2 d'après les captures), décodeur (1 881/1 887), cache (clé corrigée, manifeste par sortie).
- Réparations de fusion : le catalogue lisait les verdicts dans le texte des tests SMT et pouvait déclarer prouvée une forme réfutée ; il lit désormais `nuit/tv/verdicts.json`. Les tests portés de l'amont suivent la nouvelle signature de la validation. Suite du traducteur : 221 tests passent hors le test des vecteurs matériels, dont les attentes épinglées sont en cours de tri. Vérification Windows : propre.
- CI principale verte sur `7d21c4a6` (exécution archived). Oracles en CI : rj-arith compile et tourne ; le contrôle du décodeur par llvm-mc a relevé 150 différences, triées (107 encodages impossibles du générateur corrigés, 27 limites ou écritures de LLVM 18, 16 vrai bogue `image_sample_*_g16`) ; second bogue : interpolation VOP3 depuis `attr63.w`.
- Synth fusionné : 1 à 2,5 M candidats/s en entiers, 0,2 à 0,8 M/s en flottants (Mac chargé) ; Brahma P1–P18 et P21 trouvés, P22–P25 manqués ; `or` et `minabs` redécouverts, rien de moins cher que `minabs` jusqu'à la taille 5 ; idiomes entiers nettement moins chers en coût statique (bfe, mad24, mul24, med3, bfm). Chantier d'intégration des règles lancé.
- Réparations de fusion : `viper-lab` (sous-commandes Verify et Synth), contre-vérification de Synth adaptée à la table vir élargie.
- Charge : le Mac a atteint une charge moyenne de 128 (preuves z3 parallèles d'une heure) ; consigne passée de limiter les processus z3.
- Matin : corrections du traducteur fusionnées (FMA exacte prouvée par morceaux, legacy fusionnée, OMOD selon les captures RDNA 2 par défaut, modificateurs en bit de signe) ; intégration Synth (7 règles derrière `LARP_SYNTH_RULES`, 220/220 preuves sur le DXIL émis, identité à l'octet interrupteur coupé) ; fuzzer nourri par Verify (427 des 432 formes validées exercées en programme). CI verte sur `d355a0b4` (exécution archived), tests WARP de la FMA exacte et des champs de bits compris.
- Catalogue régénéré avec les verdicts : 215 formes prouvées dans un modèle, 25 réfutées (2,95 M occurrences pondérées par l'usage du titre), 299 indéterminées.
- Limite trouvée : une variante plus exacte change la sortie par rapport à une capture faite avec l'ancienne traduction, donc le rejeu ne la chronomètre pas ; chantier « coût de l'exactitude » lancé.
- Fin : tous les chantiers fusionnés ; CI verte en entier sur `35375451` (exécution archived) ; campagne 18 épinglée sur ce commit, tag `night-campaign-18`.
