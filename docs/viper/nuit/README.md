# La nuit du 10 décembre 2026 : rapport du matin

Nuit autonome « Verify, Synth, Autolab, Upstream », sur la branche d'intégration `viper/night`, ouverte depuis `viper/autolab` (`e9e62caf`). Les campagnes 16 et 17 restent épinglées sur `97ade3e` : rien de cette nuit n'est dans ce qu'elles mesurent. Le journal de travail est [ETAT.md](ETAT.md) ; ce document dit au réveil ce qui a été fait, ce qui en est établi et ce qui attend la carte. La campagne qui valide la nuit sur le PC est [../18-campagne-nuit.md](../18-campagne-nuit.md).

**Rien de la nuit n'a tourné sur la RX 6700 XT.** Tout a été écrit et testé sur le Mac, puis, pour ce qui a été poussé, en CI (GitHub Actions : Windows avec WARP, Linux avec z3, `llvm-mc` et rj-arith).

## Conventions

Chaque nombre porte sa provenance :

| Étiquette | Sens |
|---|---|
| [Mac] | mesuré ou compté sur le Mac de travail ; un temps y est indicatif (machine partagée, charge moyenne jusqu'à 128 pendant les preuves z3 parallèles) |
| [CI] | mesuré en CI ; les jambes GPU y tournent sur WARP, jamais sur une carte |
| [PC 9 déc.] | mesuré sur le PC du propriétaire par la campagne du 9 décembre (branche `viper/results/2026-12-09-rx6700xt`) |
| [tiers] | déclaré par une source tierce (auteur amont, rocjitsu), non revérifié |
| [est.] | estimé |
| [E] | coût statique estimé par `cost.rs` ; jamais une vitesse |
| [I] | inférence, non vérifiée |

« Prouvé » veut dire prouvé **dans le modèle** : la console est la table `vir` sous un MODE choisi, l'hôte un ensemble de libertés de D3D12 et de DXIL. Une preuve ne garantit rien de la carte ni de la console. Un coût statique ou un compte d'instructions n'est pas une accélération.

Statuts employés, dans l'ordre où un élément les atteint : **Conçu**, **Implémenté**, **Testé sur Mac**, **Vérifié mathématiquement** (dans le modèle), **Validé en CI**, **Testé sur WARP**, **En attente de validation matérielle**. Un élément en porte souvent plusieurs ; le dernier dit ce qui manque.

## 0. En bref

1. Trois recherches rendues : l'amont et ses voisins ([upstream.md](upstream.md)), les références indépendantes de l'ISA RDNA 2 ([references-isa.md](references-isa.md)), la synthèse et la superoptimisation ([recherche-synthese.md](recherche-synthese.md)).
2. VIper-Verify existe : un catalogue des 1 887 formes d'instruction de RDNA 2 tiré du XML d'AMD [Mac], une validation SMT de 476 formes de 204 opcodes [Mac], des oracles indépendants (vecteurs matériels de rocjitsu, `llvm-mc`, rj-arith), un registre de 15 désaccords.
3. Le constat principal : sur GFX10.3, VOP2 6, VOP3 0x106 et VOP3 0x140 sont les formes legacy **fusionnées** ; le décodeur de VIper les lit comme les formes GFX10.1 arrondies deux fois. Le titre emploie VOP3 0x140 22 823 fois [PC 9 déc.]. La lecture fusionnée est disponible derrière `LARP_LEGACY_FMA=fused`, pas choisie : la génération de la console n'est pas publique.
4. Corrections par défaut : F1 (produit legacy par une constante dénormale), T5 (modificateurs des déplacements), OMOD (règle du guide sous le MODE du titre), constantes flottantes en ligne des opérandes 64 bits, défauts du décodeur, garde des portées de l'abaissement, références de fence. Nouveautés derrière un commutateur éteint : FMA exacte, lecture fusionnée, règles synthétisées, arrondi f16 en une addition, retenue de `v_mad_u64_u32` sur les dwords, lane wave32, trois commutateurs du runtime.
5. VIper-Synth existe : moteur d'énumération ascendante et CEGIS, 72 problèmes, registre de 217 entrées [Mac]. Sept règles de cinq familles atteignent le traducteur derrière `LARP_SYNTH_RULES`, chacune prouvée sur le DXIL réellement émis (220 questions) [Mac]. Elles sont moins chères en coût statique [E], et rien n'est mesuré sur la carte.
6. Le cache de shaders a une clé corrigée (quatre défauts) et un manifeste par sortie : un changement du traducteur ne retraduit plus que les programmes dont la sortie change.
7. Fuzzing : aucun désaccord avec la console sur toutes les campagnes de la nuit (180 000 programmes pour le décodeur, huit portes acceptées de 20 000 programmes chacune) [Mac].
8. CI : verte sur `ccf57cd2`, `7d21c4a6` et `36038d5e` ; l'exécution archived sur `d355a0b4` (tête de `viper/night`) est **en cours**. Les oracles sont verts sur `99d40274` et `d355a0b4` [CI].
9. Ce qui attend le propriétaire : la campagne 18 (tests GPU sur la carte, RGA, manifeste, chemin critique, capture des programmes chauds et autolab, environ une heure de jeu ; les A/B du runtime sont reportées) ; la décision d'installer HIP pour les sondes d'ISA brute ; la lecture du bit IEEE et de DX10_CLAMP dans les RSRC1 du titre.

## 1. Recherche

| Document | Question | Conclusions | Statut |
|---|---|---|---|
| [upstream.md](upstream.md) | Que prendre de larp-amd, LarpCity, lisan-al-gaib, Darner, de la lignée VIctory ? | larp-amd n'a pas bougé depuis la base de `dev` (`6b5c936`). LarpCity : 837 commits depuis la base commune, dont 634 absents de VIper par identifiant de patch [Mac, `git cherry`]. 13 éléments « à intégrer maintenant », classés par pertinence, preuve, risque et coût (estimé) ; 21 « plus tard » ; 10 « jamais » avec leur raison. La portée de clé par fichier de LarpCity n'aurait évité aucune retraduction complète sur les 51 commits du traducteur de VIper [Mac, `git`] : la bonne voie est l'équivalence de sortie. La lignée VIctory est sous retrait DMCA (HTTP 451) [tiers] : idées seulement, jamais de code | Conçu (rapport et architecture de synchronisation `viper-lab upstream`, non écrite) |
| [references-isa.md](references-isa.md) | Quelles références vérifient les traductions sans dépendre du code hérité de LARP ? | Le XML MR-ISA d'AMD (MIT) est l'oracle de décodage officiel ; `llvm-mc` est un décodeur indépendant en CI Linux ; rocjitsu (MIT) donne des vecteurs matériels RX 6800 XT et RX 5700 XT et une arithmétique de référence (rj-arith). On compte les **racines** d'une affirmation, pas ses citations. Cinq hypothèses de VIper contredites par des captures déclarées : T3/C4, NaN par défaut `0xFFC00000`, sNaN conservé avec IEEE = 0, deux NaN de `v_min/max_f32` (src0), zéros de `v_med3` | Conçu ; les oracles qui en sortent sont Implémentés (sections 5 et 6) |
| [recherche-synthese.md](recherche-synthese.md) | Quel moteur pour trouver des formes d'émission exactes et moins chères ? | Énumération ascendante typée, ordonnée par coût, avec équivalence observationnelle sur des points qui grossissent par contre-exemples ; z3 seulement pour prouver ; division en cas d'EUSolver pour les gardes ; préconditions à la Hydra dans le vocabulaire de faits du traducteur ; règles générées en Rust et incluses par le traducteur. Échelle estimée : 10^6 à 10^7 termes par seconde et par cœur [est.]. Liste de ce qu'il ne faut pas construire (SyGuS général, MCMC, e-graph dans le traducteur, synthèse en ligne) | Conçu ; le moteur qui en sort est Implémenté (section 8) |

## 2. Décisions d'architecture

| Décision | Pourquoi | Où |
|---|---|---|
| z3 en sous-processus partout, aucun nouvel outil système, aucun second solveur | consigne de la nuit ; un seul solveur, donc chaque contre-exemple est rejoué dans deux interprètes ; un inconnu n'est jamais compté comme prouvé | [ETAT.md](ETAT.md), [synth.md](synth.md) §1.2 |
| `llvm-mc` et rj-arith seulement en CI Linux, dans un workflow à part (`oracles.yml`) qui échoue sur un constat | ne rien installer sur le Mac ; un oracle qui trouve doit se voir ; `ci.yml` reste le juge du code | [oracles.md](oracles.md) §3.3, §4 |
| Le catalogue part du XML d'AMD (MIT), commité en JSON compact (1,66 Mo), pas le XML de 11 Mo ; clé (génération, encodage, opcode) | licence réutilisable, la seule référence machine-lisible d'AMD ; le PDF interdit la duplication | [catalogue.md](catalogue.md) §2 |
| Niveaux de confiance jamais fondus en un pourcentage ; une réfutation l'emporte sur les preuves ; une variante (`settings`) tenue à part de la traduction par défaut | une preuve sous un commutateur ne prouve pas le défaut | [catalogue.md](catalogue.md) §5, [corrections-traducteur.md](corrections-traducteur.md) §5 |
| Registre des désaccords : une question n'est « tranchée » que par une capture gfx103x ; jamais de vote ; les hypothèses vivantes restent instanciées dans les preuves | les sources dérivent souvent d'une même racine AMD | [references-isa.md](references-isa.md) §2.3, §6.4 |
| Nouveau comportement derrière un commutateur éteint par défaut ; défaut changé seulement pour corriger un défaut prouvé (F1, T5, OMOD, 2.11, décodeur, fences) | la sortie par défaut reste octet pour octet, ce qui rend le manifeste de traduction rentable | sections 7 et 12 |
| T3/C4 non tranché : la lecture fusionnée est offerte (`LARP_LEGACY_FMA=fused`), le défaut reste GFX10.1 | aucune source ne dit la génération de la console ; une sonde sur gfx1031 ne dit rien de la console | [corrections-traducteur.md](corrections-traducteur.md) §2 |
| OMOD : règle du guide par défaut, IEEE pris clair | captures RX 6800 XT, guide, LLVM et ACO concordent ; IEEE n'est pas lu dans RSRC1 | [corrections-traducteur.md](corrections-traducteur.md) §4 |
| FMA exacte par f64 et arrondi à l'impair émulé (Boldo et Melquiond, 53 ≥ 24 + 2) plutôt qu'une émulation entière | DXIL n'a pas de fma f32 exacte ; 20 instructions DXIL par FMad [Mac] contre 50 à 80 pour une émulation entière [est.] | [corrections-traducteur.md](corrections-traducteur.md) §1 |
| Synthèse : crate à part (`crates/viper-synth`), recherche sans solveur sur des évaluateurs concrets, z3 pour vérifier ; registre `viper.rule/1` en ajout seul ; export engendré `emit/synth_rules.rs` inclus par le traducteur, donc dans la clé du cache ; seules les règles prouvées sans précondition passent | le traducteur n'établit aucun fait ; une règle révoquée est une ligne effacée de `selection.txt` | [synth.md](synth.md), [synth-integration.md](synth-integration.md) §2 |
| Le coût statique ne décide rien : RGA est un contrôle, le rejeu de l'autolab est le seul juge, l'A/B en jeu confirme | DXIL et ISA bougent parfois en sens inverse (mesuré sur la carte avant la nuit) | [synth-integration.md](synth-integration.md) §1 |
| Cache : clé par sortie nommée par un manifeste que l'outil `larp shader-manifest` écrit depuis le corpus du PC, au lieu des révisions montées à la main ou de la portée par fichier de LarpCity | même solidité que la clé par les sources (lecture vérifiée, vérification ponctuelle, marque de péremption), effet par programme sans historique | [cache.md](cache.md) |
| Amont : provenance en remorque, code de Darner réécrit, lignée VIctory en salle blanche ; rien de construit ni d'exécuté depuis un dépôt tiers | droit d'auteur et sécurité | [upstream.md](upstream.md) §4.1 |

## 3. Outils développés

| Outil | Rôle | Statut |
|---|---|---|
| `viper-lab verify import` et `verify catalog` (`viper.amdisa/1`, `viper.isa/1`) | catalogue des formes, confronté au décodeur, à l'IR, au traducteur, à `vir`, aux interprètes, au fuzzer, aux sondes conçues et aux verdicts SMT ; pondéré par l'usage et par le temps de carte | Implémenté ; Testé sur Mac ; Validé en CI ; En attente de validation matérielle (recensement complet et coût sur le PC) |
| `viper-lab console --opcodes` étendu (`sdwa`, `dpp16`, `dpp8`, `--per-program`) | recensement par forme et par programme | Implémenté ; Testé sur Mac (programme synthétique) ; Validé en CI ; En attente de validation matérielle (dump du titre) |
| Validation par forme `vir::smt_forms::every_form`, verdicts `viper.tv/1` dans [tv/verdicts.json](tv/verdicts.json) ; corpus de contre-exemples `difftest/corpus/tv/` (62 programmes) | chaque forme traduite, prouvée ou réfutée contre la table `vir` | Implémenté ; Testé sur Mac ; Vérifié mathématiquement ; Validé en CI (tests rapides) |
| Preuve par parties de la FMA exacte (`vir/smt_fma.rs`) ; `LARP_TV_THREADS` pour borner les solveurs | sections 1.3 de [corrections-traducteur.md](corrections-traducteur.md) | Implémenté ; Testé sur Mac ; Vérifié mathématiquement sauf TwoSum « près » ; Validé en CI : en cours (archived) |
| Oracles `vir/oracle/` : vecteurs rocjitsu contre trois lectures, juge du désassemblage LLVM, harnais rj-arith ; `scripts/oracles/`, `scripts/verify/fetch-amd-isa.sh` ; `.github/workflows/oracles.yml` | références indépendantes | Implémenté ; Testé sur Mac ; Validé en CI (Oracles verts sur `99d40274`, `d355a0b4`) |
| Registre [desaccords/](desaccords/) et son vérificateur `every_question_of_the_register_says_what_it_must` | 15 questions, `racines.toml` | Implémenté ; Testé sur Mac ; Validé en CI ; En attente de validation matérielle (chaque question ouverte) |
| `crates/viper-synth` et `viper-lab synth` (campagne, `export`, `applies`) | moteur, registre, export vers le traducteur, décompte des sites | Implémenté ; Testé sur Mac ; Vérifié mathématiquement (règles) ; Validé en CI (moteur, `36038d5e`) ; export et `applies` : en cours (archived) ; En attente de validation matérielle (`applies` sur le dump) |
| `larp.exe shader-manifest` | écrit le manifeste de traduction du dossier du cache | Implémenté ; Testé sur Mac (crate de brouillon, hors dépôt) ; Validé en CI (tests de `larp-gpu`) ; En attente de validation matérielle (jamais lancé) |
| `the_digests_of_the_seeds` | condensé du DXIL de chaque graine du fuzzer sur trois hôtes : l'identité octet pour octet d'un changement « sans effet par défaut » | Implémenté ; Testé sur Mac (test ignoré, lancé à la main) |
| Portes du fuzzer `LARP_FUZZ_GATE=<réglage>` | chaque commutateur passe 20 000 programmes ; refusé si rien n'est testé | Implémenté ; Testé sur Mac |
| Banc `cpu.heap_pass.watches` (`cargo bench -p larp-gpu --features lab --bench heappass`) et copie autonome `scripts/bench/heap_pass_met.rs` | recherche des emplacements de la passe du tas | Implémenté ; Testé sur Mac (copie autonome) ; En attente de validation matérielle (5600G) |
| Script de présence de l'audit (`presence.sh`, bloc-notes, non versionné) | part des lignes d'un commit amont retrouvées chez VIper | Implémenté, hors dépôt |
| `viper-lab research` ([boucle-recherche.md](boucle-recherche.md), journal `viper.research/1` dans [research/](research/)) | boucle de recherche autonome et déterministe : trouve le travail, le classe, lance les outils du labo dans un budget, garde ce qu'elle apprend, prépare le plan de Codex | Implémenté ; Testé sur Mac (première session réelle) |

## 4. Instructions et traductions vérifiées

**Le catalogue**, tel que commité dans [catalogue/catalogue.md](catalogue/catalogue.md) après les corrections du décodeur, avec le recensement partiel du 9 décembre (37 lignes, 70,89 % des 37 775 593 instructions statiques [PC 9 déc.]). Une forme compte sous chaque niveau qu'elle tient ; les colonnes ne s'additionnent pas. Comptes [Mac].

| Niveau | Formes | Instructions | Occurrences [PC 9 déc.] |
|---|---:|---:|---:|
| non implémenté | 506 | 403 | 0 |
| implémenté non vérifié | 979 | 535 | 5 650 079 |
| vérifié par tests | 207 | 157 | 14 543 900 |
| vérifié par une référence indépendante | 185 | 104 | 21 130 910 |
| prouvé dans un modèle | 26 | 26 | 10 557 440 |
| validé sur le matériel hôte | 0 | 0 | 0 |
| validé sur la console | 0 | 0 | 0 |
| réfuté par un contre-exemple | 2 | 1 | 0 |
| indéterminé ou insuffisamment documenté | 220 | 76 | 14 997 452 |

121 formes ne tiennent aucun niveau (surtout MIMG et tampons typés, hors de portée de la sonde de calcul). **Ce fichier est en retard** sur les verdicts : il a été engendré avant que le catalogue lise [tv/verdicts.json](tv/verdicts.json) (`cb7c57b3`). Lu avec les verdicts de la validation avant les corrections, le catalogue combinait 255 formes : 214 prouvées, 14 liberté de l'hôte, 27 réfutées ([validation-traductions.md](validation-traductions.md) §11) [Mac]. L'étape 2 de la campagne 18 le régénère avec le vrai recensement.

**La validation des traductions**, `verdicts.json` régénéré après les corrections (z3 5.5.0, 20 s par question) [Mac] :

| Instanciation | Prouvées | Liberté de l'hôte | Réfutées | Inconnues |
|---|---:|---:|---:|---:|
| dénormaux gardés (`kept`) | 357 | 53 | 53 | 1 |
| MODE du titre (`flushed`, FLOAT_MODE 0xC0) | 383 | 71 | 9 | 1 |
| pire des deux | 349 | 65 | 53 | 1 |

476 formes de 204 opcodes, plus 8 formes que le traducteur refuse par leur nom et 4 formes de variantes (`LARP_FMA_FORM=exact`, `LARP_LEGACY_FMA=fused`) prouvées par parties sous les deux MODE. Avant la nuit : 33 entrées traduites seules, 28 prouvées. La table `vir` passe de 107 à 210 entrées, chacune avec ses sources ; 93 primitives tenues contre l'interpréteur dérivé sur 57 120 tuples, toutes identiques [Mac]. Sous le MODE du titre, les 9 réfutations restantes sont 6 formes de `v_fract_f32` (F3), `v_div_fmas_f32` (F4, absent du titre) et la lecture GFX10.3 des deux opcodes legacy par la traduction par défaut (T3/C4). Statut : Vérifié mathématiquement (dans le modèle) ; Validé en CI pour les tests rapides ; le balayage complet est un test ignoré qu'on lance à la main.

**Le décodeur** : 1 881 formes sur 1 887 en accord avec le XML, contre 1 846 avant la nuit [Mac] ; 31 668 des 31 843 vecteurs des tests du désassembleur LLVM [Mac] ; `llvm-mc-18` vert en CI depuis `99d40274` [CI].

**Sur le matériel** : aucune forme n'est validée sur la carte hôte ni sur la console. Les vecteurs rocjitsu sont des captures d'autres cartes (gfx1030, gfx1010), pas du titre.

## 5. Références indépendantes désormais en service

| Référence | Licence | Racine | Usage | Où | Statut |
|---|---|---|---|---|---|
| XML MR-ISA RDNA 2 et RDNA 1 d'AMD | MIT | R1 documentation | catalogue, noms du décodeur (`rdna2_opcodes.tsv`), clé de génération | Mac, CI | Validé en CI |
| Tests du désassembleur LLVM (31 843 vecteurs GFX10) | Apache-2.0 avec exception | R2 compilateur | juge du décodeur, calibré | Mac (copie locale) | Testé sur Mac |
| `llvm-mc-18`, `-mcpu=gfx1030` (corpus de 3 196 encodages) | Apache-2.0 avec exception | R2 | contre-décodage | CI Linux | Validé en CI (vert depuis `99d40274`) |
| Vecteurs matériels rocjitsu : 326 (92 gfx1030, 234 gfx1010 ; 289 captures, 37 inférés) [tiers] | MIT | H-gfx1030, H-gfx1010 | trois lectures (interpréteur dérivé, interpréteur console, traduction exécutée) ; écarts épinglés à une cause du registre | Mac, CI | Validé en CI |
| rj-arith (rocjitsu), construit seul | MIT | R3 modèle | 39 072 cas contre l'interpréteur dérivé | CI Linux | Validé en CI |
| Mesa ACO et NIR, guide PDF RDNA 2, gem5 | MIT ; licence de référence ; BSD-3 | R4, R1 | citations des entrées de la table `vir` ; gem5 n'est pas un témoin de RDNA 2 | lecture | Conçu (sources citées) |
| Texte de DXIL.rst et des pages D3D11 (`ubfe`, `ibfe`, `bfi`) | documentation Microsoft | hôte | hypothèse H1 des règles de champs de bits, tenue par trois lectures du modèle | Mac | Testé sur Mac ; En attente de validation matérielle (sonde P-H1) |
| z3 (théorie FPA) | MIT | Z | preuves | Mac, CI | Validé en CI |
| Référence entière de lisan pour l'arrondi f16 | GPL | Z | balayage exhaustif des 2^32 entrées | Mac | Testé sur Mac |

## 6. Erreurs et contre-exemples trouvés

| Constat | Ce qui est faux | Contre-exemple ou mesure | Suite |
|---|---|---|---|
| T3/C4 | VOP2 6, VOP3 0x106, VOP3 0x140 lus en GFX10.1 (deux arrondis) ; GFX10.3 les fusionne (XML, PDF, LLVM, rocjitsu) | (-3,4e38, 2, 3,4e38) : fusionné -3,4e38, traduit -inf [Mac, z3] ; VOP3 0x140 : 22 823 instructions, 0,06 % [PC 9 déc.] | `LARP_LEGACY_FMA=fused`, défaut inchangé ; recensement des opcodes propres à RDNA 1 (campagne 18) |
| F1 | raccourci du produit legacy par une constante dénormale (entiers en ligne 1 à 64) | `v_mul_legacy_f32 v8, 1, v2`, v2 NaN, MODE du titre : console +0, hôte NaN [Mac, z3] | corrigé (`6fd286ef`), sous C2 |
| O1/O2 | OMOD toujours appliqué, -0 gardé : 46 formes réfutées | `v_add_f32 ... mul:2`, -0 + -0 sous le MODE du titre : console +0, hôte -0 [Mac, z3] | corrigé, règle du guide (`a23ba2ea`) |
| T5 | `abs`/`neg` de `v_cndmask_b32` et `v_mov_b32` VOP3 traduits en opérations flottantes | v1 = 0x007FFFFF : console 0x807FFFFF, hôte 0x80000000 [Mac, z3] | corrigé (`6e04bc50`) |
| L1 (connu) | FMad non fusionné sur la RX 6700 XT : `v_fma_f32`, `v_fmac_f32` (14,5 % du titre [PC 9 déc.]) exacts seulement par liberté de l'hôte | 0x007FFFFF × 0,5 + 0x007FFFFF : fusionné 0x00BFFFFE, non fusionné 0x00BFFFFF [Mac] | FMA exacte, opt-in |
| Piège de l'arrondi à l'impair | la recette « forcer le dernier bit à 1 si inexact » ([validation-traductions.md](validation-traductions.md) §7.1) est fausse quand l'erreur est de signe opposé | trouvé par z3 ; 1,5 × (1 + 2^-23) − P × 2^-60 arrondi faux par la double précision au plus proche (0x3fc00002 au lieu de 0x3fc00001) [Mac] | forme émise `bits(s) - [signe] | 1` |
| F3 `v_fract_f32` | texte de l'ISA contre LLVM et le traducteur | v1 = 0x80000001 : console 1,0, hôte 0x3F7FFFFF [Mac] | ouvert, sonde P1 (D3D12) |
| F4 `v_div_fmas_f32` | échelle 2^32 contre 2^±64 | absent du titre | ouvert, sonde P4 |
| DX10_CLAMP | la traduction suppose le bit posé ; clair, les 23 formes à `clamp` sont réfutées | captures `cvt1030-001`, `-003` [tiers] | ouvert : lire RSRC1 du titre |
| Décodeur | `ds_wrap_rtn_b32` (une donnée au lieu de deux), GWS lu dans DATA0, 31 opcodes sans nom | tests sur les mots de LLVM [Mac] | corrigés |
| Décodeur | `image_sample_*_g16` : dérivées 16 bits comptées une par dword (16 écarts `llvm-mc`) ; interpolation VOP3 depuis `attr63.w` lue comme un littéral | [CI] | tests connus, non corrigés (formes refusées par le traducteur) |
| Décodeur | formes SDWA à retenue : le XML et LLVM se contredisent sur 24 valeurs des bits 40 à 47 | [Mac] | contesté ; refus dans `emit/` à écrire si le titre les emploie |
| Générateur du corpus `llvm-mc` | 107 encodages impossibles | premier passage : 2 909 accords sur 3 212, 150 écarts non listés [CI] | corrigé, vert ensuite |
| Catalogue | après fusion, il lisait les verdicts dans le texte des tests et pouvait dire prouvée une forme réfutée | [Mac] | corrigé (`cb7c57b3`) |
| N3 | NaN d'une fma (`0 × ∞ + NaN`) : la table donne l'addende, les interpréteurs le NaN du produit | [Mac] | convention inscrite, aucune source ne tranche |
| Vecteurs rocjitsu | sur gfx1030, 32 des 37 vecteurs exécutables différaient avant la correction d'OMOD ; après : 16 sur 39 en accord (5 avec l'ancienne règle) | [Mac] ; captures [tiers] | causes au registre (`med3-zeros`, `dx10-clamp`, MODE hors du titre) |
| rj-arith | sNaN avec IEEE = 0, NaN par défaut, signe d'un NaN, priorité entre NaN (question nouvelle `nan-priorite`), deux NaN de `v_min/max_f32` ; `v_mac_legacy_f32` : 1 041 cas par valeur d'IEEE, mise à zéro DX9, et 6 à un ULP | 39 072 cas [CI] | au registre |
| Clé du cache | reprise wave32 hors clé ; fichiers de test dans la clé ; commutateurs non posés et version hachés ; dépendances hors clé | trois fichiers de test dans la clé, touchés par 13 commits depuis la base [Mac, `git`] ; un commutateur ajouté éteint changeait toutes les clés | corrigés |
| Runtime | attentes et signaux différés gardaient l'adresse d'une fence sans référence : use-after-free possible | sur l'ancien code, le `Release` du titre sur une fence attendue rend 0 (tests Windows) [CI] | corrigé, actif |
| Synthèse | toutes les gardes du produit legacy tombent dès qu'un test de zéro lit un dénormal autrement que le produit ; la garde à `fneg` n'est robuste que si le pilote ne replie pas `fneg` | [Mac, z3] | registre ; sondes S1 à S4 |

## 7. Corrections faites

| Correction | Commit | Commutateur | Défaut | Preuve et tests | Statut |
|---|---|---|---|---|---|
| F1 : raccourci par constante limité aux constantes normales | `6fd286ef` | aucun | actif | z3 sous C2 et le MODE du titre ; corpus | Vérifié mathématiquement ; Validé en CI ; En attente de validation matérielle (sonde P5, C2) |
| T5 : modificateurs des déplacements en bits | `6e04bc50` | aucun | actif | z3 bit pour bit, NaN compris, deux MODE | Vérifié mathématiquement ; Validé en CI : en cours (archived) ; En attente de validation matérielle (sonde P3) |
| OMOD selon le guide sous le MODE du titre | `a23ba2ea` | `LARP_OMOD=always` rend l'ancienne règle | `guide` | 38 des 46 formes OMOD prouvées sous le MODE du titre [Mac] ; vecteurs rocjitsu | Vérifié mathématiquement ; Validé en CI : en cours ; En attente de validation matérielle (sonde P2, bit IEEE) |
| FMA exacte (f64, TwoSum, arrondi à l'impair) | `0e2904f4` | `LARP_FMA_FORM=exact` | `fmad` | preuve par parties sauf TwoSum « près » ; 96 544 valeurs dures et 2^26 triplets aléatoires égaux à `f32::mul_add` [Mac] ; porte du fuzzer | Vérifié mathématiquement en partie ; Validé en CI et Testé sur WARP : en cours (archived) ; En attente de validation matérielle (IEEE du pilote sur f64, coût) |
| Lecture GFX10.3 fusionnée | `0e2904f4` | `LARP_LEGACY_FMA=fused` | `unfused` (GFX10.1), octet pour octet | garde prouvée (partie 5), fma comme ci-dessus | Vérifié mathématiquement en partie ; Validé en CI : en cours ; En attente de validation matérielle (coût) |
| Constantes flottantes en ligne des opérandes 64 bits (Darner `6c8ce401`) | `2e42987b` | aucun | actif | z3 sur neuf codes | Vérifié mathématiquement ; Validé en CI ; Testé sur WARP |
| Garde des portées de l'abaissement (`with_flag`, LarpCity `214411c5`) | `1828d82b` | aucun | actif, sans changement de sortie | test de mutation ; 180 000 condensés identiques [Mac] | Testé sur Mac ; Validé en CI |
| f32 vers f16 en une addition (lisan `af7fdf8c`) | `0a5a535a` | `LARP_HALF_ROUND=add` | `bits` | z3 sous trois modèles de dénormaux ; 2^32 entrées [Mac] | Vérifié mathématiquement ; Validé en CI ; Testé sur WARP ; En attente de validation matérielle |
| Retenue de `v_mad_u64_u32` sur les dwords (Darner `fa0e0448`) | `c5fffff2` | `LARP_MAD64_CARRY=dwords` | `i64` | z3 sur 2^96 entrées, deux formes | Vérifié mathématiquement ; Validé en CI ; Testé sur WARP ; En attente de validation matérielle (le défaut d'amdxc64 est mesuré sur RDNA 3 [tiers]) |
| Lane wave32 des pixels sur des waves hôte de 64 (LarpCity `00779b82`) | `595ba25a` | `LARP_LANE32=1` | éteint | interpréteur DXIL sur waves de 64 et 32 | Testé sur Mac ; Validé en CI ; En attente de validation matérielle (taille de wave des pixels sur gfx1031, RGA) |
| Décodeur : `ds_wrap_rtn_b32`, GWS, 31 noms | branche `viper/verify-decoder` | aucun | actif | mots de LLVM et du XML | Testé sur Mac ; Validé en CI |
| Clé du cache, défauts (a) à (d) | `d089713b`, `856d9d64`, `97028c22`, `fd046da2` | aucun | actif | tests de clé | Testé sur Mac ; Validé en CI ; En attente de validation matérielle |
| Clé par sortie et manifeste | `7d45b99d`, `b7e00bea`, `b33410a7`, `0c943542` | effectif seulement quand l'outil a écrit un manifeste | actif | tests `larp-gpu` en CI ; bout en bout dans un crate de brouillon [Mac] | Validé en CI ; En attente de validation matérielle |
| Références de fence (LarpCity `6e1c82a2`) | `7c13edf` | aucun | actif | quatre tests Windows | Validé en CI ; En attente de validation matérielle (session longue) |
| Passe du tas (lisan `455698a9`) | `9d5e17b` | `LARP_OPT_HEAP_PASS=1` | éteint | recherche par plage égale au balayage sur 20 000 tirages [Mac] | Vérifié mathématiquement (bornes de la recherche) ; Validé en CI ; En attente de validation matérielle |
| Textures de mip faites d'avance (lisan `18138c9b`) | `a8e0d5f` | `LARP_TEX_AHEAD=1` | éteint | compile | Validé en CI ; En attente de validation matérielle |
| Ordre des workers de pipelines (LarpCity `1243a7b0`) | `15e3ee6` | `LARP_PIPELINE_SPREAD=1` | éteint | deux tests | Validé en CI ; En attente de validation matérielle (protocole à froid) |
| Règles synthétisées | `a2ee993a` | `LARP_SYNTH_RULES=all` ou familles jointes par `+` | éteint, octet pour octet | 220 questions sur le DXIL émis [Mac] | Vérifié mathématiquement ; Validé en CI : en cours ; En attente de validation matérielle |

Toute correction par défaut et tout fichier source nouveau du traducteur change la clé du cache une fois : le premier démarrage du build de la nuit retraduit tout.

## 8. Synthèse : résultats et transformations découvertes

Détail : [synth.md](synth.md) §6 et §7, rapport brut [synth/report.md](synth/report.md), registre [synth/rules.jsonl](synth/rules.jsonl).

- **Registre** [Mac] : 217 entrées, dont 124 règles prouvées, 50 résultats négatifs, 43 bases (22 prouvées, 19 réfutées, 2 inconnues). 72 problèmes posés.
- **Bancs** [Mac] : Brahma P1 à P18 et P21 trouvés à la taille connue ou en dessous (P13 en 3 opérations au lieu de 4, P18 en 3 comme DAG au lieu de 5) ; P22 à P25 manqués, comme attendu d'une énumération simple. Les 22 règles de `vir` reproduites, 10 prouvées et 12 réfutées.
- **Produit legacy** [Mac][E] : `minabs` et `or` redécouverts, plus trois formes nouvelles (la jumelle de De Morgan de `or`, deux gardes imbriquées). Rien d'estimé plus bas que `minabs` jusqu'à 5 opérations, recherche complète, dans les deux MODE. Le gain n'est pas dans la forme.
- **Règle |k| ≥ 1** [Mac, z3][E] : `(fadd (fmul k b) 0.0)` est exacte pour une constante normale de valeur absolue au moins 1, dans les deux MODE ; 2 opérations au lieu de 3. |k| ≥ 0,5 est réfuté. Non portée : le traducteur devrait tester la constante.
- **fma** [Mac, z3] : `(fmad x 2.0 -1.0)`, le décodage d'une normale, est exacte quel que soit le choix de fusion du pilote ; `fma(a, b, -0) = fmul(a, b)` sous le MODE du titre. z3 ne décide pas en 10 s les identités à addende libre.
- **Idiomes entiers** [Mac, z3][E] : formes plus courtes en DXIL pour `v_bfe_u32` (1 contre 9), `v_bfe_i32` (1 contre 16), `v_bfm_b32` (1 contre 5), `v_mad_u32_u24` (3 contre 6), `v_med3_i32` (4 contre 8), `v_mul_u32_u24` (3 contre 5), `v_bfi_b32`, `v_min3_u32`, `v_mbcnt` ; résultats négatifs pour `v_mul_hi_u32` (jusqu'à 5 opérations) et `v_lshl_add_u32` à décalage variable (jusqu'à 3). Seul RGA dira si le pilote ne replie pas déjà les formes de `lower.rs`.
- **Dans le traducteur** : 7 règles, 5 familles (`bfe`, `bfm`, `mad24`, `med3`, `mul24`), derrière `LARP_SYNTH_RULES`. Six moins chères, une égale, en coût statique [E]. Quatre reposent sur H1 (`Ubfe`, `Ibfe`, `Bfi` de DXIL tels que D3D11 les définit). Sur le corpus synthétique du laboratoire, `all` fait passer 401 instructions DXIL à 379 [Mac] ; c'est un compte statique, pas un coût.

Statut : Implémenté ; Testé sur Mac ; Vérifié mathématiquement ; Validé en CI pour le moteur (`36038d5e`), en cours pour l'export (archived) ; En attente de validation matérielle (sonde P-H1, RGA, rejeu).

## 9. Mesures des moteurs

Toutes [Mac], sur une machine chargée : bornes basses, non reproductibles en temps.

| Moteur | Grandeur | Valeur |
|---|---|---|
| Synthèse, énumération entière | candidats par seconde | 1,16 à 2,35 millions (Hacker's Delight au-delà d'un million de candidats) ; 0,78 à 1,22 million (idiomes entiers) |
| Synthèse, énumération flottante | candidats par seconde | 0,48 à 0,79 million (produit legacy, taille 5, 96 entrées sous deux environnements) |
| Synthèse, z3 | ms par question | 10 à 345 (Hacker's Delight), 67 à 796 (produit legacy), 1 224 à 7 871 (fma), 9 308 (produit-somme legacy) |
| Synthèse, ablation sur P1 à P17 | facteur sur les candidats sans l'élagage | équivalence observationnelle 2,42 ; direction par les types 1,52 ; commutativité 1,25 ; opérations sur constantes 1,07 |
| Synthèse, plafond | ce qui arrête la profondeur | la banque (2 millions de classes), pas le temps |
| Validation par forme | balayage de 476 formes | 1 392 questions ; 383 à 554 s de solveur cumulé ; environ 100 à 117 s de temps réel |
| Preuves de la FMA exacte | par partie | de 12 ms (garde) à 1 017 s (TwoSum « loin » avec bornes) ; TwoSum « près » `unknown` à 30 min |
| Preuves du DXIL des règles | 220 questions | 21 à 212 ms chacune ; le module entier en environ 17 s, z3 limité à quatre processus |
| Fuzzer | jugements par seconde | environ 721 (portes de la synthèse) |
| Catalogue | build release | 1,5 s |
| Passe du tas, copie autonome | balayage de 90 000 plages | 0,24 à 0,45 ms, indicatif |
| Suite `larp-shader` | `cargo test -p larp-shader` | 44 s avant la validation, 51 à 60 s après |

## 10. Fuzzing

| Campagne | Programmes | Traductions changées | Désaccords | Résultat [Mac] |
|---|---:|---:|---:|---|
| Décodeur, avant et après ses corrections, neuf jeux de passes | 9 × 20 000 | sans objet | 0 | par jeu : 19 007 comparés, 1 701 en accord complet, 12 612 sous un choix de l'hôte, 4 694 en partie, 993 refusés ; 96,1 % des dwords stockés égaux ; 161 instructions sur 161 |
| Porte `LARP_FMA_FORM=exact` | 20 000 | 10 737 | 0 | acceptée ; accord complet de 1 701 à 2 080 |
| Porte `LARP_HALF_ROUND=add` | 20 000 | 760 | 0 | acceptée |
| Portes `LARP_SYNTH_RULES` (`bfe`, `bfm`, `mad24`, `med3`, `mul24`, `all`) | 6 × 20 000 | 519 à 5 742 | 0 | acceptées ; lignes de verdict identiques avec et sans |
| Portes `LARP_LEGACY_FMA=fused`, `LARP_OMOD=always` | 2 × 20 000 | 0 | 0 | rejetées : rien testé (le générateur ne fait ni ces opcodes ni OMOD) |
| Condensés des graines, commutateurs non posés | 180 000 traductions | 0 | | identiques à la référence après chaque commit amont du traducteur |
| Condensés, `LARP_SYNTH_RULES` non posé contre la base | 45 000 traductions | 0 | | identiques |

Le chantier « fuzzer nourri par Verify » (`viper/fuzz-verify`) est **en cours** : sa branche a des commits (une seconde console qui exécute les entrées de la table `vir`, un générateur tiré de la table, les constats du fuzzer posés au solveur, des programmes de corpus) mais n'est ni fusionnée ni documentée (`fuzzing-verify.md` n'existe pas). Aucun de ses résultats n'est rapporté ici. Statut : Implémenté en partie.

Effet de bord relevé par les portes de la synthèse : 1 à 5 programmes sur 20 000 perdent une borne ou une constante que la forme de base donnait aux analyses du traducteur (`u32_upper_bound` ne connaît pas les `dx.op` des règles) [Mac]. Les programmes restent d'accord avec la console.

## 11. Intégration Verify, Synth, Autolab

| Maillon | Ce qui existe | Statut |
|---|---|---|
| Synth → registre | `viper.rule/1`, ajout seul, cache par MODE | Testé sur Mac ; Validé en CI |
| Registre → traducteur | `selection.txt`, `viper-lab synth export`, `emit/synth_rules.rs` ; test de fraîcheur et de révocation | Testé sur Mac ; Validé en CI : en cours |
| Traducteur → Verify | `smt_tv` sur le DXIL émis de chaque règle ; verdicts de variantes (`settings`) tenus à part dans le catalogue | Vérifié mathématiquement ; Validé en CI : en cours |
| Verify → matériel | test `vir::synth_rules::gpu` (7 488 dispatches par backend), test de la FMA exacte | Testé sur WARP : en cours ; En attente de validation matérielle |
| Verify → fuzzer | portes `LARP_FUZZ_GATE` ; `viper/fuzz-verify` en cours | Testé sur Mac |
| → Autolab | `LARP_SYNTH_RULES` (7 valeurs), `LARP_FMA_FORM=exact` et `LARP_HALF_ROUND=add` sont des leviers exacts de `tune` et d'`autolab variants` ; stratégies `fma-exact` et `legacy-fma-fused` de `viper-lab translate` | Implémenté ; Testé sur Mac ; En attente de validation matérielle |
| Taille de l'espace exact sur hôte AMD | 4 032 points, dont 1 344 laissés de côté par la garde de `LARP_AMD_WIDEN=all` : 2 688 traductions par paquet capturé (tests de `tune` et d'`autolab` sur `viper/night`) ; 144 avant la nuit | compté [Mac] ; temps de traduction non mesuré |
| Sites | `viper-lab synth applies` | Testé sur Mac (9 programmes synthétiques) ; En attente de validation matérielle (dump) |

Deux limites de la boucle, à lire avant la campagne 18. `LARP_LEGACY_FMA` n'est pas un levier de l'espace (rôle `Workaround` dans `tune/space.rs`) : l'autolab ne le fait jamais varier, seul `viper-lab translate --strategy legacy-fma-fused` ou un rejeu `--translate` le fait. Le rejeu juge chaque variante bit pour bit contre la sortie capturée, qui vient d'un build où FMad n'est pas fusionné : `LARP_FMA_FORM=exact` y sera `output-mismatch` partout où l'arrondi unique change un bit. Ce n'est pas un défaut de la forme exacte, et son coût se mesure quand même : `viper-lab autolab run --cost-of LARP_FMA_FORM=exact --cost-of LARP_LEGACY_FMA=fused` fait chronométrer ces variantes par `viper-probe replay --time-differing`, marque leurs enregistrements `output=differs` (avec le nombre de mots qui diffèrent), les tient hors des séries exactes et ne les élit jamais ; le rapport les range dans une section « The cost of exactness » (branche `viper/replay-cost`, testé sur Mac, pas encore sur WARP ni sur la carte).

## 12. L'amont : ce qui a été intégré ou préparé

Rapport : [upstream.md](upstream.md). Intégrations : [cache.md](cache.md), [upstream-traducteur.md](upstream-traducteur.md), [upstream-runtime.md](upstream-runtime.md).

| Rang | Élément | Source | Ce qui a été fait | Statut |
|---|---|---|---|---|
| 1 | Hygiène de la clé du cache | LarpCity `90cbf681`, `4a6c3766` ; Darner | porté et réécrit, quatre défauts corrigés | Validé en CI ; En attente de validation matérielle |
| 2 | Manifeste de traduction | larp-amd `3682a945` | remplacé par une clé par sortie et l'outil `larp shader-manifest` ; époque et révisions retirées | Validé en CI ; En attente de validation matérielle |
| 3 | f16 en une addition | lisan `af7fdf8c` | porté derrière `LARP_HALF_ROUND=add` ; le gain annoncé de 37 % de DXIL ne se transpose pas (VIper avait déjà une forme courte : 20 opérations contre 19) [Mac] | Testé sur WARP ; En attente de validation matérielle |
| 4 | Retenue de `v_mad_u64_u32` | Darner `fa0e0448` | porté derrière `LARP_MAD64_CARRY=dwords` | Testé sur WARP ; En attente de validation matérielle |
| 5 | Références de fence | LarpCity `6e1c82a2` | porté, actif | Validé en CI |
| 6 | Lane wave32 des pixels | LarpCity `00779b82` | porté derrière `LARP_LANE32=1` | Validé en CI ; En attente de validation matérielle |
| 7 | Élargissement limité aux groupes d'une wave ; garde `Drop` | LarpCity `214411c5` | garde portée à onze portées ; restriction écartée (sa prémisse ne vaut pas chez VIper, et elle retirerait l'élargissement de `39f0e9aeb156a61c`) | Validé en CI |
| 8 | Passe des vues de buffers du tas | lisan `455698a9` | porté derrière `LARP_OPT_HEAP_PASS=1` ; partie `heapfeed` non portée | Validé en CI ; En attente de validation matérielle |
| 9 | `LARP_TEX_AHEAD` | lisan `18138c9b` | porté, éteint par défaut (actif chez lisan) | Validé en CI ; En attente de validation matérielle |
| 10 | Création de pipelines ; vitesse du traducteur | LarpCity `1243a7b0`, `dc8fb7bd` | ordre des workers porté (`LARP_PIPELINE_SPREAD=1`) ; vitesse : l'essentiel existait déjà, le reste vaut environ 2 % sur le corpus synthétique [Mac], reporté | Validé en CI (ordre) ; Conçu (vitesse) |
| 11 | Constantes en ligne des opérandes 64 bits | Darner `6c8ce401` | porté, actif | Testé sur WARP |
| 12 | Pool de render targets partagé sur 12 Go | lisan `536492a6` | aucun code : `LARP_ALIAS_SHARE=1` existe ; A/B préparée | En attente de validation matérielle |
| 13 | Stores `global_*` clôturés à `s_barrier` | LarpCity PR #2182 | non fait (P0, changement du traducteur) | Conçu |

Gains annoncés par l'amont, tous [tiers] et rarement mesurés de façon reproductible : 3 à 6 ms contre 1,25 ms par image pour la passe du tas (P2) ; images de plus de 40 ms de 97 à 4 pour `LARP_TEX_AHEAD` (une conduite, P2) ; −14 % de CPU de création de pipelines sur NVIDIA (P3). Rien n'est mesuré sur la carte du propriétaire.

Préparé, non écrit : la synchronisation `viper-lab upstream` (`fetch`, `triage`, `conflicts`, `translate-diff`, `invalidate`, `tests`, `report`), l'étape 2 du manifeste (un manifeste par signature, préchauffage par l'outil) et les éléments « plus tard » d'[upstream.md](upstream.md) §1.2.

## 13. Tests et CI

État relevé par `gh run list` le 10 décembre au matin [CI] :

| Exécution | Workflow | Commit | Contenu | Résultat |
|---|---|---|---|---|
| archived | CI | `97ade3e` (`viper/autolab`) | build des campagnes 16 et 17 | succès |
| archived | CI | `ccf57cd2` | après le runtime amont | succès |
| archived | CI | `7d21c4a6` | après catalogue, validation, traducteur amont, oracles, décodeur, cache | succès (windows, portable, diag) |
| archived | CI | `36038d5e` | plus la synthèse et le tri des oracles | succès |
| **archived** | CI | `d355a0b4` (tête de `viper/night`) | plus les corrections du traducteur (FMA exacte, OMOD, T5) et l'intégration de la synthèse | **en cours** |
| archived, 48471386950 | Oracles | `217f4431`, `7d21c4a6` | premier passage de `llvm-mc` : 150 écarts non listés | échec voulu (un constat fait échouer le job), écarts triés |
| archived, archived | Oracles | `99d40274`, `d355a0b4` | `llvm-mc` et rj-arith | succès |

Le job Windows de `ci.yml` lance `cargo test --workspace` : les tests GPU y tournent sur WARP (la jambe matérielle est sautée faute de carte) ; le job Linux lance les preuves avec `LARP_SMT_REQUIRED=1`. La FMA exacte, la sonde P-H1, T5, OMOD et l'export des règles n'ont encore vu aucune CI terminée.

Suites sur le Mac, au dernier relevé ([synth-integration.md](synth-integration.md), avant sa fusion) [Mac] : `cargo tfast` 153 réussis ; `LARP_SMT_REQUIRED=1 cargo test -p larp-shader` 230 réussis, 18 ignorés ; `viper-lab` 117 réussis, 4 ignorés ; `viper-synth` 38 et 8. Vérification de types Windows (`x86_64-pc-windows-msvc`, bouchons) propre sur `larp`, `viper-lab`, `viper-probe`, `larp-shader`.

Branches fusionnées dans `viper/night` : `viper/up-runtime`, `viper/verify-catalog`, `viper/verify-tv`, `viper/up-translator`, `viper/verify-oracles`, `viper/verify-decoder`, `viper/up-cache`, `viper/verify-oracles-2`, `viper/synth`, `viper/verify-oracles-3`, `viper/verify-fixes`, `viper/synth-link`. Non fusionnée : `viper/fuzz-verify`.

Tests connus ignorés, chacun avec son contre-exemple : `image_sample_g16_derivatives_are_packed`, `a_vop3_interpolation_from_attr63_w_has_no_literal`, `the_decoder_reads_the_sdst_of_the_sdwa_carry_forms` (contesté), `the_whole_question` et `two_sum_is_exact_near` (z3 ne décide pas).

## 14. Limites et blocages

**Ce qui demande le propriétaire.**

1. **HIP.** Les questions de MODE (C2, OMOD f32 avec dénormaux gardés, arrondi de `v_fma_legacy_f32`, sNaN avec IEEE = 0, deux NaN, priorité entre NaN, modificateurs de `v_cndmask_b32` lus par gfx1031) exigent de l'ISA brute : HIP sur Windows (gfx1031 listé au runtime, sans SDK officiel [tiers]) ou un Linux avec ROCm. Installer est sa décision ; rien n'est installé sans elle.
2. **Le bit IEEE et DX10_CLAMP du titre.** VIper ne lit que FLOAT_MODE dans `SPI_SHADER_PGM_RSRC1`. La règle d'OMOD suppose IEEE clair ; la traduction de `clamp` suppose DX10_CLAMP posé. Les lire demande une petite modification du recensement et le dump, qui est sur le PC.
3. **RGA et `amdxc64.dll`** sur le PC pour tout contrôle statique (campagne 16 ou 18) ; aucun téléchargement dans la 18.
4. **Son temps de jeu** : préchauffage du build de la nuit (retraduction complète), une partie de contrôle du manifeste, 16 passes par A/B.
5. **Le GPU intégré du 5600G.** Les tests GPU prennent l'adaptateur matériel par défaut du système (`D3D12CreateDevice` sans adaptateur) et ne l'impriment pas. GPU intégré actif, rien ne garantit que la jambe matérielle tourne sur la RX 6700 XT [I].

**Ce que le Mac ne peut pas faire.** Aucune exécution sur la carte ni sous Windows hors CI ; le dump du titre (19 045 programmes [PC 9 déc.]) n'y est pas : pas de sites des règles, pas de récolte de tranches, pas de décompte des sites `fma`, pas de recensement complet. Les temps du Mac sont bruités (charge jusqu'à 128).

**Limites du travail.**

- La preuve de la FMA exacte a un trou : le TwoSum des cas « près » (écart d'exposants au plus 60) n'est pas décidé par z3 ; il repose sur le théorème de Knuth et sur 2^26 triplets aléatoires plus 96 544 valeurs dures [Mac]. Un second solveur est exclu par la consigne.
- La FMA exacte coûte 20 instructions DXIL dont 8 opérations f64 par FMad ; `v_fma_f32` et `v_fmac_f32` font 14,5 % des instructions du titre [PC 9 déc.]. Le coût réel n'est pas connu.
- Les captures de la campagne 17 viennent de `97ade3e`. Pour un programme que les corrections par défaut de la nuit changent, la garde d'`autolab variants` refusera le paquet : il faudra capturer de nouveau avec ce build. Un gagnant de la campagne 17 ne se vérifie pas non plus en jeu avec ce build : l'empreinte des `Options` change avec les nouveaux commutateurs, et `autolab verify` refuse une passe B au mauvais `digest` [I, d'après [synth-integration.md](synth-integration.md) §3].
- Aucune règle sous précondition ne passe : le traducteur n'établit aucun fait.
- Les tests GPU comparent à `f32::mul_add` ou à la table `vir` : ils disent ce que fait la carte hôte, jamais la console.

## 15. Prochaines occasions, classées

| Rang | Occasion | Pourquoi | Coût (est.) | Dépend de |
|---|---|---|---|---|
| 1 | Campagne 18 | elle dit si H1, la FMA exacte et la retenue de `v_mad_u64_u32` tiennent sur gfx1031, si le manifeste marche, et ce que valent trois leviers du runtime | temps du propriétaire | CI verte au commit épinglé |
| 2 | `LARP_MAD64_CARRY=dwords` par défaut sur AMD | si le test matériel trouve des erreurs `i64` sur gfx1031 et aucune `dwords` | S | campagne 18, étape 1 |
| 3 | Lire IEEE et DX10_CLAMP dans les RSRC1 du titre | ferme deux hypothèses dont dépendent OMOD et 23 formes à `clamp` | S à M | le dump (PC) |
| 4 | Recensement des opcodes propres à RDNA 1 | absents, avec beaucoup de `v_fmac_f32`, ils indiquent une console GFX10.3 pour ces créneaux [I] : la lecture fusionnée deviendrait candidate au défaut | S (une commande) | campagne 18, étape 2 |
| 5 | RGA des familles synthétisées et des formes exactes sur l'ensemble chaud | une famille à ISA égale est inerte sur ce pilote ; sinon elle mérite un rejeu ; le coût statique de `fma-exact` dit si la forme est viable | M | RGA, campagne 18, étape 3 |
| 6 | Nouvelle capture au commit de la nuit, puis autolab avec les leviers nouveaux et vérification en jeu | seul juge d'une famille ; l'arrondi f16 en une addition et `fma-exact` y entrent | temps du propriétaire | 4, 5 |
| 7 | Formes exactes de la fma sous faits | `fmad x 2.0 -1.0` est déjà exacte ; `fma(a, b, -0) = fmul` sous le MODE du titre ; d'autres faits éviteraient le coût de la forme f64 sur une partie des 14,5 % | M à L | établir des faits dans le traducteur |
| 8 | Règle \|k\| ≥ 1 du produit legacy par une constante | 2 opérations au lieu de 3 [E] | S | RGA ; C2, C3 |
| 9 | Sondes HIP (P2, P3, P5, P6, sNaN, deux NaN) | trancheraient sur gfx1031 la moitié du registre | M | décision du propriétaire |
| 10 | Apprendre les `dx.op` des règles à `u32_upper_bound` et au replieur | supprime l'effet de bord des portes | S | — |
| 11 | Étape 2 du manifeste (un manifeste par signature, préchauffage par l'outil) | A/B qui partagent un dossier de cache ; démarrage sans traduction même après un changement de sortie | M | campagne 18, étapes 5 et 6 |
| 12 | Finir et fusionner le fuzzer nourri par Verify ; générer les opcodes legacy et OMOD pour que leurs portes testent quelque chose | les portes `fused` et `always` ne testent rien aujourd'hui | M | — |
| 13 | Éléments « plus tard » de l'amont (accès à cheval sur une page, stores `global_*` à `s_barrier`, synchronisation `viper-lab upstream`) | corrections réelles mais non mesurées ; compter d'abord les programmes touchés | M chacun | dump |

## 16. Documents de la nuit

[ETAT.md](ETAT.md) (journal) · [upstream.md](upstream.md) · [references-isa.md](references-isa.md) · [recherche-synthese.md](recherche-synthese.md) · [catalogue.md](catalogue.md) et [catalogue/](catalogue/) · [validation-traductions.md](validation-traductions.md) et [tv/verdicts.json](tv/verdicts.json) · [oracles.md](oracles.md) et [desaccords/](desaccords/) · [corrections-traducteur.md](corrections-traducteur.md) · [upstream-traducteur.md](upstream-traducteur.md) · [upstream-runtime.md](upstream-runtime.md) · [cache.md](cache.md) · [synth.md](synth.md) et [synth/](synth/) · [synth-integration.md](synth-integration.md) · campagne de validation : [../18-campagne-nuit.md](../18-campagne-nuit.md).
