# 9. Journal des pistes

Chaque piste essayée ou évaluée, qu'elle ait été retenue, écartée ou qu'elle ait échoué. Entrées factuelles, sans date. Pour chacune : ce qui a été essayé ou évalué, par qui quand cela vient de l'amont, la preuve et sa classe, le résultat. Classes de preuve : **mesuré par d'autres**, **vérifié ici** (tests, CI), **estimé**, **hypothèse**, **lecture du code**.

Les échecs et les erreurs de ce projet sont consignés avec le même soin que les réussites : une piste fermée pour une bonne raison épargne la refaire, et une erreur corrigée dit quelles conclusions ont dû changer.

## 9.1 Retenues (dans `dev`)

| Piste | Origine | Preuve | Résultat |
|---|---|---|---|
| Sortie de boucle par la sortie propre de la boucle, suppression des arêtes vides (`LARP_LOOP_EXIT`, `LARP_JOIN_EDGES`) | PR larp-amd 911 de mahhnameisjeff (port de larpcity/larp 247 et 844) | mesuré par d'autres : −1,3 ms par image sur RX 6700 XT ; 256 → 144 VGPR ; avec `LARP_JOIN_EDGES` 144 → 72 et 96 → 45 VGPR sur deux programmes, sur RX 7900 XT | retenue, active par défaut sous Windows ; coût d'essai : 39 minutes de recompilation au premier lancement (mesuré par d'autres) |
| Tables de branchement, chargements bruts vectorisés ×2/×4/×8/×16, chargements normalisés sans division, conversions demi-flottant natives validées par sonde, garde legacy à une comparaison, `fast_legacy_mul` en option | PR larp-amd 833 d'oopsmishap (17 commits) | mesuré par d'autres : +17 à +27 % sur RDNA 3/4 ; sur RDNA 2 seule la garde l'a été (−2,5 à −6 % sur les shaders de collecte) | retenue. Deux conflits résolus à la main (`shader_cache.rs` : les deux clés gardées ; `bitcode.rs` : les deux tests gardés). Les 2 949 lignes n'ont pas été relues une à une par ce projet |
| `larp translate` émet exactement le code d'une partie (`LARP_VIEW_HEAP_LIMIT`, `LARP_VIEW_TITLE_LIMIT`, `LARP_ROOT_DUMP`) | VIper, d'après un correctif publié par BiggestLarper187 | lecture du code | retenue ; sert à la comparaison ISA hors ligne |
| Chemin rapide des samplers (`LARP_OPT_SAMPLER_STANDS`) | VIper | microbenchmark sur Mac ARM : 22 ns → 2 ns (1 thread), 672 ns → 1,7 ns (8 threads en contention) ; revue adverse : aucun défaut ; dans le passage vert de la CI | retenue ; non mesurée en jeu |
| Six commits du chemin CPU (`LARP_OPT_INPUT_SAME`, `LARP_OPT_DRAW_TALLY`, `LARP_OPT_PIPELINE_KEEP`, `LARP_OPT_CARD_CLOCK`, lecture avant échange du pipeline, `Memo::find` sans clone) | VIper | revue adverse : aucun défaut ; lecture du code | retenus ; non mesurés en jeu ; pas encore passés par la CI Windows |
| Analyse d'uniformité (`emit/scalar.rs`) et `LARP_SCALAR_MEMORY` (inactif par défaut) | VIper | vérifié ici : 14 tests, empreintes inchangées commutateur inactif ; **revue adverse : cinq règles non sûres**, corrigées (`524e278` à `23c8e96`, CI verte sur `fd855bb`) | analyse retenue ; `LARP_SCALAR_MEMORY` reste inactif et **n'est pas exact en l'état de l'hôte** (répertoire de pages modifié pendant les listes, 9.5) : expérience de lecture du code du pilote seulement |
| Commutateur d'idiome du produit legacy (`LARP_LEGACY_MUL_FORM`) | VIper, motivé par l'observation du DXIL d'origine (9.3) | vérifié ici : les formes `or` et `minabs` sont prouvées exactes par test différentiel | retenu comme commutateur d'expérience ; l'effet sous le pilote Windows reste à mesurer (protocole, étape 6) |
| Banc différentiel sans GPU | VIper | vérifié ici : 13 mutations sur 14 détectées (la manquée est un mutant équivalent) ; deux problèmes réels trouvés (9.4) | retenu ; ne change pas la clé du cache |
| Fuzzer différentiel, réducteur, corpus, portail des transformations | VIper (`viper/fuzz`, `53f9323`) | vérifié ici : 540 000 programmes, verdicts identiques dans les 9 ensembles de passes, trois constats réduits automatiquement (9.4) ; une mutation de la retenue de `s_add_u32` attrapée par 7 programmes sur 20 000 seulement | retenu ; CI Windows de `53f9323` en cours ; ne change pas la clé du cache |
| IR typée, preuve de concept (`vir/`) | VIper (`viper/vir`, `0fe51a6`) | vérifié ici : 107 entrées, ensembles lus et écrits égaux à ceux de l'abaissement, cinq contre-exemples de la revue tranchés sans règle par opcode ; constats N1, N2, W1 et autres (9.4) | retenue comme tests ; étape 1 de la migration à venir ([12](12-ir-typee.md)) |
| Modèle de divergence dans `viper-lab` | VIper (`viper/divergence`, `75693c1`) | vérifié ici sur six programmes synthétiques ; **non calibré** contre un compilateur | retenu ; ses colonnes ne comparent que des stratégies entre elles jusqu'à la calibration |
| `viper-lab`, `viper-census`, scripts de banc, CI | VIper | CI : quatre passages verts (`e01f4d3`, `18aa212`, `fd855bb`, `0fe51a6`), `53f9323` en cours ; les autres outils n'ont jamais tourné sur des données réelles | retenus ; à valider à leur première exécution ([11](11-campagne-de-mesure.md)) |

## 9.2 En cours ou ouvertes

| Piste | Où | État |
|---|---|---|
| Backend fidèle aux waves | preuve de concept dans `vir/` ; [04](04-architectures-alternatives.md), 4.9 | exact sur trois programmes synthétiques, par les interprètes ; gain : hypothèse ; aucune forme écrite en conteneur pour RGA |
| Invariance par partition | [10](10-invariance-par-partition.md) | conception ; analyse non implémentée |
| Campagne de mesure sur la machine du propriétaire | [11](11-campagne-de-mesure.md) | préparée, pas encore exécutée |

## 9.3 Écartées ou résultats négatifs

| Piste | Origine | Preuve | Pourquoi écartée |
|---|---|---|---|
| **Recibler le DXIL d'origine** au lieu de traduire le code machine | VIper | mesuré par d'autres (communauté, Leonida) : les 26 503 conteneurs du titre portent le talon `NOBC`, seuls 52 conteneurs de `XboxBvhBuilder.dll` gardent du bitcode ; non reproduit ici | **no-go pour les shaders propres du titre**, à confirmer par `cargo run --release -p viper-census -- <dossier>`. A quand même produit l'outil de recensement, l'indice sur le produit legacy, et la réponse « les métadonnées survivantes n'aident pas la génération de code ». Détail : [04](04-architectures-alternatives.md), 4.8 |
| Lectures uniformes forcées (`LARP_UNIFORM_LOADS`) | PR upstream 1001 | mesuré par d'autres : plus lent sur RX 6950 XT avec le pilote Windows (533 k → 588 k) | à éviter |
| Suppression de toutes les gardes du produit legacy comme défaut | PR upstream 1511 | mesuré par d'autres : −12,7 % d'instructions, ~−10 % de temps | inexact pour `0 × ∞` et `0 × NaN` ; défendable programme par programme seulement, pas comme défaut global |
| Donner du code machine au pilote Windows (blobs `CachedPSO` forgés) | VIper, étude | sources Microsoft et Vulkan [V] ; CLUF AMD [S] | pas d'interface publique ; format fermé qui change à chaque pilote ; hors contrat de l'API |
| Passe-plat RDNA 2 sous Linux (fork de Mesa) | VIper, étude | estimé : 25 à 50 ps | non entrepris : très cher, exige d'abord un backend Vulkan |
| Backend Vulkan sous Windows | VIper, étude | estimé : 16 à 30 ps ; compilateur du pilote Vulkan fermé inconnu | non entrepris tant que l'expérience `rga -s vulkan` contre `rga -s dx12` n'a pas été faite |
| Remontée spéculative des handles de descripteur et chargements de tampons de constantes hors des blocs conditionnels de boucle | amont (corrigé dans la série de la PR larp-amd 833) | fautes « OOB heap/descriptor » consignées dans le code (`opt.rs:1065-1075`) | interdite : ne remonter que depuis l'en-tête de boucle |
| Branchement de la console gardé comme branchement de wave (forme élargie) | amont | lecture du code : sur AMD, la forme élargie de `c1eee35dbc50a9ef` a fait planter le compilateur (`lower.rs:9531-9536`) | non appliquée en général ; reste une piste (forme G) limitée aux cas où une wave hôte est une wave console |
| Marque non uniforme posée sur tous les index de tas | amont | lecture du code : plantage du compilateur AMD (même commentaire) | non appliquée en général ; reste une piste par preuve (forme H) |
| Bundles D3D12, `ID3D12GraphicsCommandList8/9/10` | VIper, étude | lecture du code et de l'API | non applicables ou sans effet sur le coût par draw |
| Fusion de la liste de comparaison, des groupes de fin de pipeline ou de la file de copie (M3) | VIper, étude | raisons énoncées dans le code (dont la perte de périphérique RDNA 2, id 538 de la couche de débogage) | non proposée |
| Enregistrement différé | amont (larpcity/larp 2766, 2837, 3863) | non lu ici ; résumé : gains là où le CPU limite, cadence dégradée, plantages | non repris tel quel ; une version par étapes est étudiée ([05](05-chemin-cpu.md), 5.3.3) |

## 9.4 Problèmes trouvés dans le traducteur

| Problème | Trouvé par | Preuve | État |
|---|---|---|---|
| Le raccourci « produit legacy par un facteur constant » (une comparaison au lieu de cinq) ne se déclenchait jamais : la constante arrivait enveloppée dans un `bitcast` | banc différentiel | vérifié ici | corrigé (`c64c644`), prouvé exact par test différentiel ; gain non mesuré |
| `v_readfirstlane_b32` devient `WaveReadLaneFirst` sans exigence de taille de wave ; exact seulement si la valeur est la même dans toutes les lanes. Contre-exemple : sur des waves hôte de 64 lanes, le thread 32 écrit `0x007fffff`, la console `0x807fffff` | banc différentiel | vérifié ici | **non corrigé** ; conservé comme test ignoré |
| Cinq règles non sûres dans l'analyse d'uniformité | revue adverse indépendante | revue du code | **corrigé** (`524e278`, `dce546c`, `f969ff4`, `659d2aa`, `23c8e96`) ; test différentiel ajouté (`8abf21b`) |
| F1 : un branchement conditionnel vers l'instruction suivante laisse dans le module émis un phi sans valeur venant d'un prédécesseur (aucun compilateur n'émet cette forme) | fuzzer | vérifié ici (`corpus/disagree-36ed292e.txt`) | **ouvert** |
| F2 : une lecture de première lane avec EXEC vide, là où la lane 0 n'est pas dans le bloc, rend la valeur d'une autre lane que la console ; 8 programmes sur 60 000 | fuzzer | vérifié ici (`corpus/disagree-00ee8b69.txt`, `disagree-2caf3c3f.txt`) | **ouvert** |
| F3 : une valeur non traduisible devient silencieusement 0 là où une écriture partielle garde l'autre moitié du registre ; devrait être un refus | fuzzer | vérifié ici (`corpus/disagree-37723839.txt`, `disagree-bc7430a9.txt`) | **ouvert** |
| W1 : un scalaire écrit dans une région masquée ou une boucle de wave, lu ensuite par des lanes hors du masque, est mal traduit par la traduction par lane (sans exigence de taille de wave) | IR typée | vérifié ici (test du backend fidèle aux waves) | **ouvert** ; zone `known` du fuzzer ; présence dans le titre inconnue |
| N1 : l'interpréteur console écrit à la main ne retire pas les deux bits bas d'une adresse `s_load_dword*` non alignée (le guide d'AMD et gem5 les retirent) | IR typée (interpréteur dérivé) | vérifié ici contre sources publiques | **ouvert** (l'interpréteur de référence a tort ; aucune fixture ne le fait) |
| N2 : `v_min_f32` / `v_max_f32` de deux NaN diffèrent entre les deux interpréteurs et dépendent du bit IEEE de MODE, qu'aucun ne modélise | IR typée, à la fusion avec le fuzzer | vérifié ici | **ouvert** ; sondes sémantiques 4 et 5 |
| `v_div_fmas_f32` : l'abaissement livré met à l'échelle par 2^±64, le guide d'AMD et LLVM disent 2^32 | IR typée (lecture des sources) | sources publiques | **ouvert** ; sonde 36 |
| VOP2 `0x06` / VOP3 `0x140` : probablement les formes legacy fusionnées sur GFX10.3 (LLVM, ACO), nommées non fusionnées par le décodeur et abaissées avec arrondi intermédiaire | IR typée (lecture des sources) | sources publiques ; hypothèse pour le titre | **ouvert** ; compter ces opcodes dans le code du titre |
| `v_fma_f32` / `v_fmac_f32` émis en `FMad`, que le DXIL ne garantit pas fusionné | IR typée | lecture du code et des sources | **ouvert** ; sondes 3 et 34 |
| Le drapeau de débordement de `s_add_i32` n'est pas traduit | IR typée | lecture du code | **documenté** : refus, pas de valeur fausse |
| `s_and_saveexec_b32` en wave64 et `_b64` en wave32 : l'IR dimensionne EXEC implicite et la destination différemment (E1) | IR typée | vérifié ici | **ouvert** ; aucun compilateur n'émet ces formes |

## 9.5 Corrections des erreurs de ce projet

| Erreur | Où elle était | Correction | Conséquence |
|---|---|---|---|
| Bande passante de la Series S prise à 56 Go/s | première version des notes de modèle | **224 Go/s** (pool de 8 Go) ; 56 Go/s est le pool lent de 2 Go [V, xbox.com] | rapport mémoire carte/console ×1,71 et non ×6,9 ; point de bascule de la console ≈ 8,9 instructions-lane par octet et non ≈ 36 ; fourchette « natif idéal » 10,7 à 19,4 ms et non 4,8 à 10,8 ms. La conclusion « 60 FPS en régime mémoire hors d'atteinte par la seule DRAM » vient de cette correction |
| « 256 VGPR = une seule wave par SIMD » | première version de l'audit | **2 waves wave64** (4 wave32) par SIMD [V, AMD, LLVM, Mesa] | la conclusion qualitative (occupation divisée par 4 de 64 à 256 VGPR) reste vraie |
| « 6 à 8 `Signal` et 4 à 5 `ExecuteCommandLists` par soumission » | audit initial | 4 à 5 `Signal` (horloge arrêtée) et 3 à 5 `ExecuteCommandLists`, estimés depuis le code ; l'écart venait d'un `Signal` par site d'envoi ajouté par l'horloge de carte | les `Signal` de l'horloge ont depuis été supprimés quand rien ne la lit (`LARP_OPT_CARD_CLOCK`) |
| « Environ 40 opérations par conversion f16 » | audit initial | vrai sur `main` ; 22 ou 23 sur `dev` depuis la PR 833, 1 avec conversion native | pas une erreur de mesure, une évolution du code ; signalée pour éviter de citer l'ancien chiffre |
| Croire actif le raccourci du produit legacy par une constante | code amont et notes | il ne se déclenchait jamais (9.4) | corrigé |
| Supposer qu'une seule forme de garde legacy convient à tous les compilateurs | notes initiales | chaque forme que le traducteur sait émettre est le motif d'un compilateur ouvert différent, aucune n'est reconnue par les trois [V] | a conduit à `LARP_LEGACY_MUL_FORM` et à l'expérience RGA |
| « `LARP_SCALAR_MEMORY` est exact » | commentaire de `emit/mod.rs`, `docs/environment-variables.md`, [03](03-traducteur.md) 3.5 (première version) | l'index du handle dépend d'une entrée du répertoire de pages que l'hôte modifie pendant que des listes la lisent ; deux lanes d'une wave peuvent lire deux index (`e4822ee`, `fd855bb`) | le commutateur est « expérimental » et reste inactif ; la règle 4 de l'analyse ne prouve plus jamais uniforme ce que lit la mémoire du titre |
| Constantes flottantes en ligne de `v_cvt_f32_f16` mal lues par l'interpréteur console de référence ; deux erreurs du modèle du générateur du fuzzer (dont VCC derrière une boucle quittée par `break`) | interpréteur `difftest/console.rs`, `gen.rs` | trouvées par le fuzzer, corrigées avant l'intégration | une référence peut avoir tort : les désaccords sont lus des deux côtés avant d'accuser le traducteur |
| Le lecteur `LARP_CARD_TIMES` de `viper-lab` attribuait le temps entre les listes au programme qui le précédait | `apps/viper-lab/src/cardtimes.rs` | corrigé (`85fcbbf`) avant toute lecture d'un vrai `play.log` | aucune mesure n'en dépendait encore |
| Lire « `minabs` rejeté par le portail » comme un défaut de `minabs` | lecture possible du résultat du portail | `minabs` est déjà la forme par défaut de l'hôte du banc, donc le réglage ne change aucune traduction et le portail refuse ce qu'il n'a pas pu tester ([06](06-laboratoire.md), 6.4) | `minabs` reste exact (test différentiel, vérificateur de règles) |

## 9.6 Écarts entre sources, laissés ouverts

- **Carte de la mesure de `LARP_LOOP_EXIT`.** L'audit attribue −1,3 ms sur RX 6700 XT à la PR 911 ; `docs/environment-variables.md` et le commentaire de `emit/mod.rs` disent la variable « measured on an RX 7900 XT ». Les deux sont probablement vrais (temps d'image sur 6700 XT, nombres de VGPR sur 7900 XT), mais aucune source lue ne le dit explicitement. Les deux versions sont gardées, chacune avec sa source.
- **`docs/environment-variables.md`** décrit `LARP_GUARD_HOT`, `LARP_CVV` et `LARP_FREE_IDLE_TABLES`, qu'aucun fichier `.rs` de `dev` ne lit. Il ne décrit pas `LARP_FAST_LEGACY_MUL` ni `LARP_NATIVE_HALF_OPS`, que le code lit. Non modifié : question laissée au propriétaire.
- **Références à des notes supprimées** (réglé). `crates/larp-shader/difftest/README.md`, un commentaire de `difftest/fuzz.rs` et l'en-tête de `scripts/bench/Run-Bench.ps1` renvoyaient à des notes supprimées ; ils pointent depuis `11f72ce` vers les documents qui en tiennent le contenu. Les mêmes références dans [vir-design.md](vir-design.md) avaient été redirigées vers [03](03-traducteur.md).
- **Nom du test des sondes.** `semantic_probe.hlsl` indique `cargo test -p larp-shader vir::tests::the_probes` ; le test s'appelle `the_probes_cover_the_table`. Le filtre de `cargo test` étant une sous-chaîne, la commande le trouve quand même.
- **Interpréteur dérivé : 87 ou 99 entrées.** [vir-design.md](vir-design.md), section 6, donne 87 entrées communes aux deux interpréteurs ; le rapport d'ingénierie en donne 99 après la fusion avec le fuzzer. Les deux sont vrais à deux dates ; [12](12-ir-typee.md) donne les deux.
