# 6. Le laboratoire : outils de mesure et de vérification

VIper a été développé sans Windows, sans carte AMD et sans fichiers du jeu. Les outils décrits ici existent pour deux raisons : vérifier l'exactitude du traducteur sans GPU, et préparer des mesures que le propriétaire pourra faire sur sa machine en une commande. Pour chaque outil : ce qu'il fait, les commandes exactes, ce qu'il peut dire et ce qu'il ne peut pas dire, et ce qui a été vérifié de l'outil lui-même.

| Outil | Où | Tourne sur | A déjà servi sur des données réelles ? |
|---|---|---|---|
| `viper-lab` | `apps/viper-lab` | Windows, Linux, macOS (`backend rga` : Windows et RGA) | non : jamais lu de dump réel ni de sortie RGA réelle |
| `viper-census` | `apps/viper-census` | partout | non : jamais lu de conteneur console |
| Banc différentiel | `crates/larp-shader/difftest/` | partout, sans GPU | oui, sur programmes synthétiques : il a trouvé deux problèmes réels |
| Fuzzer différentiel, réducteur, corpus, portail | `crates/larp-shader/difftest/` (`gen.rs`, `fuzz.rs`, `reduce.rs`, `corpus/`) | partout, sans GPU | oui, sur programmes aléatoires : 540 000 programmes, trois constats (6.4) |
| IR typée et ses outils dérivés | `crates/larp-shader/vir/` | partout, sans GPU (tests) | oui, sur la table et les fixtures : constats N1, N2, W1 et autres ([12-ir-typee.md](12-ir-typee.md)) |
| Sondes matérielles et leur programme d'exécution `viper-probe` | `crates/larp-shader/vir/probes/*.hlsl`, `apps/viper-probe` | Windows, un adaptateur D3D12 de modèle de shader 6.6 (la carte, ou WARP) | **jamais exécutées sur une carte** ; `viper-probe` : sa première exécution est la CI, sur WARP (6.4 bis) |
| CI | `.github/workflows/ci.yml` | GitHub Actions, `windows-latest` et `ubuntu-latest` | quatre passages verts (6.5) |
| Scripts de banc | `scripts/bench/*.ps1` | Windows PowerShell 5.1 | **jamais exécutés** |

## 6.1 `viper-lab` : statistiques des shaders hors du jeu

Statistiques des shaders console et de leurs traductions, sans faire tourner le jeu : le code machine de la console, le DXIL que le traducteur écrit sous des *stratégies* nommées (ensembles de commutateurs), et le code machine de l'hôte quand Radeon GPU Analyzer (RGA) est installé. Il lit les dumps de shaders du propriétaire et écrit où on lui dit ; garder les deux hors du dépôt.

```
cargo build --release -p viper-lab
```

Sous-commandes (le déroulé complet sous Windows est dans `apps/viper-lab/README.md` et dans [07-protocole-de-mesure.md](07-protocole-de-mesure.md), étape 5) :

| Sous-commande | Rôle | Écrit |
|---|---|---|
| `viper-lab console <dump> --out <dossier>` | statistiques des programmes console (`.cdxil`) | `console.json` |
| `viper-lab translate <dump> --out <dossier> --strategy <nom> [--strategy …] [--strategies-file <fichier>] [--emit] [--jobs N]` | traduit chaque programme sous chaque stratégie, un processus par stratégie | `<dossier>/<stratégie>/dxil.json`, et avec `--emit` les `.dxil` |
| `viper-lab isa <fichiers> --out <dossier>` | statistiques de listings texte (`larp shader-info --disasm`, ou fichiers `--isa` de RGA) | `isa.json` |
| `viper-lab console <chemins> --opcodes [--mnemonics a,b] [--out <dossier>]` | une ligne par opcode du code console : mnémonique du décodeur, classe d'encodage et numéro d'opcode, compte ; avec `--mnemonics`, chaque opcode de ces noms, zéro s'il est absent | `opcodes.json` |
| `viper-lab backend rga <dossier> [--rga <rga.exe>] [--asic gfx1031] [--amdxc <amdxc64.dll>] [--rga-arg <ARG>]… [--rs-bin <fichier>] [--out <dossier>] [--jobs N]` | compile chaque `<hash>.<étage>.dxil` avec RGA (expérimental) ; `--amdxc` passe à RGA `--offline --amdxc <DLL>` pour compiler avec le compilateur du pilote installé, et `isa.json` note le mode et une empreinte de la DLL, pas son chemin | `isa.json`, et les fichiers de RGA sous `isa\<hash>.<étage>\` |
| `viper-lab report <dossiers> [--out <dossier>] [--baseline <report.json>] [--card-times <play.log>] [--top N] [--max-instructions-pct 1] [--max-vgprs 8] [--max-dxil-pct 2]` | fusionne les statistiques ; avec `--baseline`, sort avec le code 1 si un programme a régressé au-delà des seuils | `report.json`, `report.md` |
| `viper-lab cardtimes <play.log>… [--programs h,h] [--min-draws 2000] [--top 10] [--out <dossier>]` | résume des `play.log` seuls, sans dump : lignes d'image (fps, ms/frame, ms preparing, copies, draws/frame, temps entre présentations) et, avec `LARP_CARD_TIMES=1`, le temps de la carte par programme, le travail propre de la couche et le temps entre les listes ; n'écrit que des nombres, des hachages et les noms de la couche | `cardtimes.md`, `cardtimes.json` |
| `viper-lab calibrate <dossiers>… [--isa-from <dossier>] [--out <dossier>]` | calibration du modèle de divergence : par stratégie, `max_live/vector` contre les VGPR de l'hôte et `max_live/scalar` contre ses SGPR, corrélations de Pearson et de Spearman, verdict (« usable as an ordering » dès un Spearman de 0,8, « not predictive » sous 0,5, « inconclusive » entre, aucun sous dix programmes ; seuils provisoires) | `calibration.md`, `calibration.json` |

**Stratégies intégrées** (`apps/viper-lab/src/strategy.rs`) :

| Nom | Commutateurs |
|---|---|
| `base` | aucun (le traducteur tel qu'il tourne) |
| `no-loop-exit` | `LARP_LOOP_EXIT=0 LARP_JOIN_EDGES=0` |
| `opt-0` | `LARP_SHADER_OPT=0` |
| `fast-legacy-mul` | `LARP_FAST_LEGACY_MUL=1` (inexact) |
| `legacy-or`, `legacy-minabs`, `legacy-masked`, `legacy-fast` | `LARP_LEGACY_MUL_FORM=or`, `minabs`, `masked`, `fast` |
| `scalar-memory` | `LARP_SCALAR_MEMORY=1` |
| `amd-widen-off`, `amd-widen-all` | `LARP_AMD_WIDEN=off`, `all` |
| `wave-flow-proven` | `LARP_WAVE_FLOW=proven` ([13-flot-par-wave.md](13-flot-par-wave.md)) |
| `wave-flow-proven-no-widen` | `LARP_WAVE_FLOW=proven LARP_AMD_WIDEN=off` |
| `wave32` | `LARP_HOST_MAX_WAVE=32` |

Le README de l'outil ne liste toujours pas les stratégies `legacy-*` et `scalar-memory` ; le code fait foi. `scalar-memory` active un commutateur qui n'est pas exact en l'état de l'hôte ([03-traducteur.md](03-traducteur.md), 3.5) : il ne sert qu'à lire le code du pilote. Stratégies personnelles : un fichier de lignes `nom: CLÉ=VALEUR CLÉ=VALEUR` passé par `--strategies-file`. Un worker hérite de l'environnement du shell et les variables de la stratégie s'y ajoutent : désactiver les commutateurs `LARP_*` du traducteur avant une exécution à comparer avec une autre.

**Le modèle d'hôte.** Un worker dit au traducteur pour quelle carte il traduit, comme la couche le fait au démarrage. Les valeurs par défaut représentent une RX 6700 XT ; `dxil.json` les enregistre. À confronter au `play.log` du propriétaire (`host device: wave lanes`, `host shader probes`, `host view heaps`) :

| Variable | Défaut |
|---|---|
| `LAB_HOST_AMD`, `LAB_HOST_RDNA2` | 1 |
| `LAB_HOST_RDNA4` | 0 |
| `LARP_HOST_MAX_WAVE` | 64 |
| `LARP_VIEW_HEAP_LIMIT`, `LARP_VIEW_TITLE_LIMIT` | 999999, 606782 |
| `LAB_NATIVE_HALF`, `LAB_NATIVE_HALF_OPS`, `LAB_NATIVE_MIN_MAX` | 0 |
| `LAB_UNIFORM_READONLY_LOADS` (hypothèse du modèle de divergence, pas un fait de la carte) | 1 |

La ligne de résumé de `translate` dit combien de traductions sont identiques à l'octet près au `.dxil` du dump : si `base` ne correspond pas, le modèle d'hôte n'est pas celui de la carte.

**Le modèle de divergence** (branche `viper/divergence`, intégrée en `75693c1`). Chaque entrée `dxil` de `dxil.json` porte ce qu'une analyse de divergence (d'uniformité) du DXIL prédit : quelles valeurs un compilateur peut prouver identiques dans toutes les lanes d'une wave, donc garder dans un registre scalaire. L'analyse est `crates/larp-shader/src/emit/bitcode/divergence.rs`, d'après les algorithmes publiés de LLVM et de Mesa ; elle lit le module sans le modifier. Champs : valeurs uniformes et divergentes par type, branchements conditionnels, phis (`uniform`, ou divergents par `data`, par `sync` — un scalaire console écrit dans une région que des lanes sautent, garé dans un registre vectoriel — ou par `temporal` — uniforme dans une boucle, lu après que les lanes en sont sorties à des itérations différentes), chargements `dx.op` selon l'uniformité du handle et de l'adresse, et `max_live/scalar`, `max_live/vector`. Le rapport les somme et son classement ajoute les colonnes `live scalar`, `live vector` et `parked joins` ; `report --baseline` compare aussi les valeurs vivantes prédites en registres vectoriels, contre `--max-vgprs`, et peut donc échouer sur elles.

Hypothèses du modèle, que le compilateur Windows d'AMD peut ne pas faire (liste complète dans `apps/viper-lab/README.md`) : une lecture d'une vue en lecture seule par un handle uniforme à une adresse uniforme est uniforme (`LAB_UNIFORM_READONLY_LOADS=0` la compte divergente) ; un handle marqué non uniforme est divergent ; les réductions de wave sont uniformes ; un `i1` divergent est un masque, tenu en registre scalaire ; un registre par valeur, sans ordonnancement, fusion ni débordement.

Sur les six programmes synthétiques du laboratoire (`scale_8`, `scale_9`, `masked`, `uniform`, `lane_loop`, `first_lane`), le modèle trouve, selon le rapport d'ingénierie, une jonction divergente par dépendance de synchronisation dans le programme à région masquée (aucune dans `uniform`, la même région sous un branchement de toute la wave) et deux valeurs à divergence temporelle dans la boucle quittée par lane ; les tests du laboratoire vérifient au moins une de chaque. **Non calibré** : il n'a rencontré la sortie d'aucun compilateur. Calibration prévue, avec `viper-lab calibrate` : comparer `max_live/vector` aux VGPR de RGA programme par programme, une fois pour chaque valeur de `LAB_UNIFORM_READONLY_LOADS` ([11-campagne-de-mesure.md](11-campagne-de-mesure.md), étapes 4c et 6). L'outil est de l'arithmétique vérifiée à la main sur des nombres inventés ; ses entrées n'ont jamais contenu les statistiques d'un vrai compilateur. Tant que ce n'est pas fait, ses colonnes comparent des stratégies entre elles, pas avec la carte, et ne peuvent pas servir de fonction objectif ([10-invariance-par-partition.md](10-invariance-par-partition.md), section 8).

Les programmes synthétiques en dump, pour essayer une chaîne complète sans le titre : `VIPER_LAB_DUMP=<dossier> cargo test -p viper-lab synthetic_programs_as_a_dump -- --ignored --nocapture` (le test s'appelle `the_synthetic_programs_as_a_dump` ; il écrit les `.cdxil` et imprime une ligne « clé nom » par programme). Seuls `scale_8` et `scale_9` contiennent un `v_mul_legacy_f32`.

**Ce qu'il peut dire.** Instructions, VGPR, SGPR, débordement, `v_readfirstlane` et autres classes d'instructions, par programme et par stratégie ; régressions contre une référence ; classement des programmes par temps GPU si on lui donne un `play.log` avec `LARP_CARD_TIMES` (le rapport exige au moins un `console.json`, `dxil.json` ou `isa.json` ; pour un `play.log` seul, `cardtimes`). Une erreur du lecteur des temps de carte a été corrigée : le temps entre les listes était attribué au programme qui le précédait (`85fcbbf`). **Ce qu'il ne peut pas dire.** Un temps d'exécution : ce sont des statistiques statiques. Sans RGA, le nombre de VGPR est une estimation des « valeurs vivantes à la fois » sur le DXIL, pas l'allocation du compilateur.

**Non vérifié** (aucun RGA, carte AMD ou fichier du jeu n'était disponible) : `backend rga` et la lecture des listings et statistiques de RGA suivent les sources publiques de RGA et des échantillons publiés par AMD, sans jamais avoir rencontré une vraie sortie RGA ; `--amdxc` n'a jamais été passé à un vrai RGA ; la lecture des listings `larp shader-info --disasm` suit le code qui les imprime ; `cardtimes` et le lecteur `LARP_CARD_TIMES` suivent les chaînes de format de `host.rs` et `cardzones.rs` sans avoir lu un vrai `play.log` ; `console --opcodes` n'a rencontré que les programmes synthétiques du laboratoire. **Tous ces lecteurs auront leur premier test au premier passage de la campagne** ; les waves par SIMD sont calculées à partir de trois constantes de `src/report.rs` à confirmer contre la documentation AMD.

## 6.2 `viper-census` : recensement des conteneurs

```
cargo run --release -p viper-census -- [--list] [--detail] <fichier ou dossier>...
```

Trouve chaque conteneur `DXBC` à n'importe quel offset de chaque fichier (dump `LARP_SHADER_SAVE`, exécutable, archive dépaquetée ; les fichiers de plus de 2 Gio sont sautés ; les enregistrements d'archive empaquetés ne sont pas vus). Première ligne : `N containers in M of K files` ; deuxième ligne : le décompte `original DXIL: bitcode / NOBC / other stub / absent`, puis le même par étage et par taille de code machine, les listes de parties et de sortes `XDAT`, et le verdict par programme sur le DXIL d'origine. `--list` imprime une ligne par conteneur, `--detail` tout ce que l'outil lit. Description complète : [04-architectures-alternatives.md](04-architectures-alternatives.md), section 4.8.6.

**Ce qu'il peut dire.** Si les conteneurs du titre portent du bitcode, et quelle part du code machine en a ; ce qui survit des métadonnées (`PSV0`, signatures, `PRIV`, options du compilateur). **Ce qu'il ne peut pas dire.** Si un programme avec bitcode, une fois reciblé, serait plus rapide : il faut alors l'expérience RGA de 4.8.8.

**Vérifié ici.** 29 tests unitaires (`cargo test -p viper-census`) ; lecture, à la main, de 381 conteneurs PC compilés par `dxc` sans erreur. **Jamais lu un conteneur console.** N'ajoute rien à `larp-shader`, donc ne change pas la clé du cache de shaders.

## 6.3 Le banc différentiel : exactitude sans GPU

`crates/larp-shader/difftest/` (monté par `#[cfg(test)]` depuis `emit/mod.rs` et `emit/bitcode.rs`).

**Principe.** Deux interprètes de référence comparent bit à bit ce que stockent des programmes de calcul synthétiques :

- un interprète de la console, sur un sous-ensemble de GFX10 (`console.rs`) ;
- un interprète du module DXIL émis par le vrai traducteur (`dxil.rs`), exécuté avec des waves de 1, 32 et 64 lanes.

Chaque *fixture* est le corps d'un programme de calcul console de 64 threads. Les entrées sont les **576 paires de valeurs spéciales** (24 valeurs × 24 : zéros signés, dénormaux, infinis, NaN, etc.), puis des entrées pseudo-aléatoires. **11 fixtures** couvrent : produit legacy, champs de bits, f16, ALU, masques, boucles, lectures de première lane, bornes d'offset, rechargements. Le banc vérifie aussi que chaque ensemble de passes de nettoyage (`bitcode::opt`) conserve tous les résultats, sur les modules traduits et sur un module écrit à la main pour contenir ce que chaque passe cherche (`synthetic.rs`).

```
cargo test -p larp-shader difftest
LARP_DIFFTEST_DUMP=1 cargo test -p larp-shader difftest -- --nocapture   # imprime chaque module traduit
cargo test -p larp-shader a_first_lane_read_on_waves_that_are_not_the_consoles -- --ignored   # le désaccord connu
```

Ces fichiers sont hors de `src` : ils ne font pas partie de l'empreinte des sources du traducteur (`build.rs`), donc **la clé du cache de shaders ne change pas**.

**Ce qu'il a trouvé.**

1. **Une optimisation qui ne se déclenchait jamais** : le raccourci « produit legacy par un facteur constant » (une comparaison au lieu de cinq), parce que la constante arrivait enveloppée dans un `bitcast`. Corrigé (`c64c644`) et prouvé exact par un test différentiel (`a_legacy_product_by_a_constant_takes_one_compare`).
2. **Une inexactitude réelle du traducteur** : `v_readfirstlane_b32` devient `WaveReadLaneFirst` sans exigence de taille de wave ; c'est exact seulement si la valeur est la même dans toutes les lanes. Contre-exemple : sur des waves hôte de 64 lanes, le thread 32 écrit `0x007fffff` là où la console écrit `0x807fffff`. Conservé comme test ignoré, non corrigé.

Depuis, le banc exécute n'importe quel code console (plus seulement les fixtures) et davantage d'instructions (`e6682f2`), et un chargement de mémoire du titre y vérifie par wave les index de tas non marqués (`8abf21b`). Il est le socle du fuzzer (6.4) et de la preuve de concept de l'IR typée, qui monte une seconde fois `console.rs`.

**Ce que vaut le banc.** Sur 14 mutations faites à la main dans les passes de nettoyage, 13 ont été détectées ; la seule manquée est un mutant équivalent (qui ne change aucun résultat).

**Ce qu'il ne couvre pas.** Programmes de calcul seulement : ni pixel, ni sommets, ni mesh, ni textures, ni LDS, ni atomiques. Il prouve l'égalité de résultats sur les entrées essayées, pas la vitesse, et pas ce que fait le compilateur du pilote.

## 6.4 Le fuzzer différentiel, le réducteur, le corpus et le portail

Branche `viper/fuzz`, intégrée à `dev` en `53f9323`. Mode d'emploi complet : `crates/larp-shader/difftest/README.md`. Mêmes interprètes que le banc (6.3) ; les fichiers restent hors de `src`, la clé du cache de shaders ne change pas.

**Principe.** `gen.rs` tire d'une graine un programme console de calcul aléatoire (un arbre d'instructions : régions masquées, branchements, boucles, lectures de première lane), `text.rs` l'écrit en texte une instruction par ligne. Le programme est exécuté par l'interpréteur console et, traduit par le vrai traducteur, par l'interpréteur DXIL, sur plusieurs dispatchs et plusieurs tailles de wave hôte. Verdicts :

| Verdict | Sens |
|---|---|
| `agree` | mêmes écritures sur chaque dispatch et chaque taille de wave essayée |
| `disagree: <sorte>` | un constat : écritures différentes (à part, celles derrière une lecture de première lane d'aucune lane), valeur que l'hôte peut choisir atteignant une écriture (`undefined`), module qui ne s'exécute pas (`module`), panique ou blocage du traducteur |
| `known: <zone>` | une différence déjà documentée : dénormaux (les deux interprètes les gardent ; une console qui les vide différerait), lecture de première lane sur des waves hôte qui ne sont pas celles de la console, scalaire écrit par la wave sous un branchement que chaque lane prend seule (le cas W1), boucle au-delà de la limite d'itérations |
| `refused: <construction>` | le traducteur refuse le programme (`ShaderError::Unsupported`) : pas un échec |
| `unsupported: <opération>` | l'interpréteur DXIL ne connaît pas une opération que la traduction appelle : du travail pour l'interpréteur, pas un constat |

**La campagne** (`fuzz::campaign`, test ignoré ; variables `LARP_FUZZ_SEEDS`, `LARP_FUZZ_START`, `LARP_FUZZ_SECONDS`, `LARP_FUZZ_PASSES`, `LARP_FUZZ_REDUCE`, `LARP_FUZZ_KEEP`, `LARP_FUZZ_GATE`) lance un processus par ensemble de passes de nettoyage (`LARP_SHADER_OPT` : par défaut, toutes, aucune, et chacune seule, soit 9 ensembles) :

```sh
LARP_FUZZ_SEEDS=20000 cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

**Résultat** (rapport d'ingénierie ; machine partagée) : **540 000 programmes** (60 000 graines × 9 ensembles de passes) en **366 s**. Verdicts **identiques dans chaque ensemble de passes**, par ensemble de 60 000 :

| Verdict | Programmes |
|---|---|
| `agree` | 8 720 |
| `known` : dénormaux | 37 777 |
| `known` : lecture de première lane sur des waves qui ne sont pas celles de la console | 9 679 |
| `known` : scalaire écrit par la wave | 934 |
| `refused` : masque de lanes lu comme donnée | 2 619 |
| `refused` : retenue d'une opération scalaire | 262 |
| `unsupported` | 0 |
| `disagree` | 9 |

Les programmes de verdict `known` : dénormaux sont comparés exactement quand même (sous le choix « dénormaux gardés »). La plupart des programmes avec de l'arithmétique flottante tombent dans cette zone.

**Trois constats**, réduits automatiquement par `reduce.rs` (de 22 à 43 instructions vers 4 à 7, et de 64 threads vers 1 ou 2) et gardés dans `corpus/` :

| Id | Constat | Corpus | Statut |
|---|---|---|---|
| F1 | un branchement conditionnel vers l'instruction suivante laisse, dans le module émis, un phi sans valeur venant d'un prédécesseur (aucun compilateur n'émet cette forme) | `disagree-36ed292e.txt` | ouvert |
| F2 | une lecture de première lane faite avec EXEC vide, là où la lane 0 n'est pas dans le bloc, rend la valeur d'une autre lane que la console (8 programmes sur 60 000) | `disagree-00ee8b69.txt`, `disagree-2caf3c3f.txt` | ouvert |
| F3 | une valeur non traduisible devient silencieusement 0 là où une écriture partielle garde l'autre moitié du registre ; ce devrait être un refus | `disagree-37723839.txt`, `disagree-bc7430a9.txt` (écrit à la main d'après le même défaut) | ouvert |

**Erreurs de référence trouvées en chemin, et corrigées** : l'interpréteur console écrit à la main lisait mal les constantes flottantes en ligne de `v_cvt_f32_f16` ; deux erreurs du modèle du générateur (dont VCC derrière une boucle quittée par `break`, qui est celui de la wave et non celui de chaque lane, `49493e9`).

**Le corpus** (`corpus/`, 17 fichiers) : chaque fichier est un programme en texte sous un en-tête (`seed`, `passes`, `verdict`). 4 `agree`, 5 `disagree` (F1 à F3), 6 `known`, 2 `refused`. Le test `the_corpus_keeps_its_verdicts` exige que chaque fichier garde son verdict ; un constat corrigé fait échouer le test, et son fichier devient alors un test de régression (`verdict agree`). `random_programs_match_the_console` et `plain_random_programs_match_the_console` jugent à chaque `cargo test` les graines 0 à 299, avec et sans passes.

**Le portail d'une nouvelle transformation.** Avec `LARP_FUZZ_GATE=<commutateur>=<valeur>`, la campagne juge les mêmes graines avec le commutateur et échoue si un programme est en désaccord avec lui et pas sans lui, ou si le commutateur n'a changé aucune traduction (rien n'aurait été testé). Résultats sur 10 000 graines (rapport d'ingénierie) :

| Réglage | Constats ajoutés | Verdict du portail |
|---|---|---|
| `LARP_JOIN_EDGES=0` | 0 | passe |
| `LARP_LOOP_EXIT=0` | 0 | passe |
| `LARP_LEGACY_MUL_FORM=or` | 0 | passe |
| `LARP_LEGACY_MUL_FORM=masked` | 139 | rejeté, comme documenté (inexact) |
| `LARP_LEGACY_MUL_FORM=fast` | 193 | rejeté, comme documenté (inexact) |
| `LARP_LEGACY_MUL_FORM=minabs` | aucune traduction changée | rejeté comme non testé par ce générateur |

Lecture de la dernière ligne : `minabs` est déjà la forme par défaut de l'hôte non RDNA 4 du banc (`both_legacy_product_guards_match_the_console`) ; le réglage ne change donc rien, et le portail le refuse à juste titre comme non testé. Cela ne dit rien contre son exactitude, montrée par ailleurs (test différentiel du traducteur, vérificateur de règles de l'IR typée).

**Limites de couverture.** Programmes de calcul seulement, tampons bruts et constantes racine ; ni pixel, ni sommets, ni mesh ; ni images, samplers ni LDS ; pas de chargement scalaire de mémoire du titre ; pas d'arithmétique 16 ou 64 bits ni de modificateur d'opérande ; aucun déplacement entre lanes sauf `v_readfirstlane_b32` ; pas d'instructions dont l'hôte peut choisir le résultat (`v_fma_f32`, flottant vers entier, réciproques, racines). Les drapeaux scalaires sont peu échantillonnés : une référence mutée sans la retenue de `s_add_u32` n'a été attrapée que par 7 programmes sur 20 000. L'hôte est un interpréteur : le compilateur du pilote n'est pas dans la boucle.

## 6.4 bis Les sondes matérielles et `viper-probe`

`apps/viper-probe` (intégré à `dev` en `bd18db8`) lance de petits shaders de calcul sur un adaptateur D3D12 et relit leur sortie. Mode d'emploi, ordre des commandes et sens de chaque verdict : `apps/viper-probe/README.md`.

| Commande | Rôle |
|---|---|
| `viper-probe adapters` | les adaptateurs : nom, pilote, mémoire, modèle de shader, nombres de lanes par wave |
| `viper-probe wave-layout --out <dossier>` | `wave_layout.hlsl` en 40 variantes (waves de 32 et 64, cinq formes de groupe, avec et sans branchement, au repos et sous charge) ; verdict `yes`, `no` ou `inconclusive` : les waves hôte coïncident-elles avec les waves console ? |
| `viper-probe semantic --rows <fichier> --out <dossier>` | les 48 variantes de `semantic_probe.hlsl` sur les lignes de `VIR_PROBES_DUMP=1 … the_probes_cover_the_table` ; une ligne par entrée de la table (`agree`, `DISAGREE`, `not compared`, `not run`, `not reachable`) et des lignes propres au constat N2 |
| `viper-probe run-dxil <conteneur> --cases <fichier>` | un conteneur de la preuve de concept (`VIR_EMIT_DUMP`) sur ses cas, contre les écritures de l'interpréteur console |
| `viper-probe run <probe.hlsl> …` | la forme générale : compile avec `dxc`, une liaison de constantes `b0`, un tampon `t0`, un tampon inscriptible `u0`, un dispatch |

Chaque commande prend `--adapter hardware` (défaut), `warp` ou un numéro. À côté de chaque blob compilé, l'outil écrit un `.rootsig` pour Radeon GPU Analyzer : **le contrôle du listing** (le pilote a-t-il émis l'instruction nommée par la variante ?) **reste une étape séparée, faite avec RGA**, sans laquelle un verdict sémantique ne dit rien de la table.

La preuve de concept s'écrit maintenant en conteneurs : `VIR_EMIT_DUMP=<dossier> cargo test -p larp-shader vir::tests::dump_the_emissions -- --ignored` écrit 12 conteneurs DXIL (3 programmes, formes par lane et fidèle aux waves, sans taille de wave exigée et avec `WaveSize` 32), avec leurs écritures attendues et leurs statistiques. Ils passent le test de partition dans l'interpréteur ; aucun validateur DXIL ni pilote ne les a vus en dehors du passage de CI.

**Statut.** `viper-probe` a été écrit sans Windows : aucune partie de son code Direct3D n'avait été exécutée quand il a été écrit ; sa première exécution est la CI du dépôt sur l'adaptateur logiciel (WARP), qui ne dit rien des waves de RDNA 2, du registre MODE ni du comportement des NaN. Ses tests (`cargo test -p viper-probe`) tournent partout pour la ligne de commande, les formats et les verdicts sur des relectures synthétiques, et sous Windows sur l'adaptateur matériel et WARP s'ils existent. Limites listées dans son README : l'instruction émise n'est jamais vue ; MODE, charges NaN et dénormaux sont ceux du pilote PC, pas de la console ; « sous charge » n'est pas mesuré comme tel et n'est jamais appliqué à un adaptateur logiciel.

## 6.5 Intégration continue

`.github/workflows/ci.yml`. Déclenchée sur `push` et `pull_request` vers `dev` (sauf si seuls `**.md`, `docs/**` ou `scripts/**` changent) et à la main.

- **Job `windows`** (`windows-latest`) : installe la chaîne Rust de `rust-toolchain.toml`, localise le `dxc.exe` du Windows SDK (les shaders de remplacement en ont besoin), construit `cargo build --locked --release -p larp` et `cargo build --locked --profile diag -p larp --features diagnostics` avec le vrai MSVC, empaquette les deux comme le dossier `bin\` d'un paquet (avec `BUILD-INFO.txt`), publie les artefacts **`larp-release`** et **`larp-diag`** (rétention 14 jours), puis lance `cargo test --locked --workspace --no-fail-fast` et Clippy (non bloquant).
- **Job `portable`** (`ubuntu-latest`) : tests des crates sans Windows (`larp-shader`, `larp-formats`, `larp-pipeline`, `larp-core`, `larp-pe`, et `viper-lab`).
- Un runner hébergé n'a pas de GPU, seulement WARP (l'adaptateur logiciel). Tout test qui demande une vraie carte, la couche de débogage, une manette ou des fichiers privés est `#[ignore]` et ne tourne pas (liste dans le fichier).

**Résultats vérifiés.** Quatre passages verts sous Windows, chacun avec builds release et diag (vrai MSVC et `dxc`) et suite de tests complète de l'espace de travail :

| Commit | Ce qu'il ajoute à ce qui avait passé |
|---|---|
| `e01f4d3` | portage des PR larp-amd 833 et 911, chemin rapide des samplers, scripts de banc ; 30 minutes à froid ; artefacts `larp-release` (25 Mio) et `larp-diag` (33 Mio) |
| `18aa212` | six commits du chemin CPU, analyse d'uniformité avant corrections, `LARP_SCALAR_MEMORY`, `LARP_LEGACY_MUL_FORM`, `viper-lab`, `viper-census`, banc différentiel, raccourci du produit legacy par une constante |
| `fd855bb` | les cinq corrections de l'analyse d'uniformité |
| `0fe51a6` | modèle de divergence, IR typée |

Le passage de `53f9323` (fuzzer, corpus) est **en cours** à la date de ce document. Ce sont les seules vérifications sous Windows de ce projet ; aucune n'a touché une carte.

**Ce qu'elle peut dire.** Que le code compile sous Windows avec le vrai compilateur C++ et que les tests sans carte passent. **Ce qu'elle ne peut pas dire.** Rien sur la performance ni sur le rendu ; rien sur les tests ignorés.

## 6.6 Scripts de banc

`scripts/bench/Run-Bench.ps1` (alternance A/B/A/B de lancements du jeu) et `scripts/bench/Summarize-Bench.ps1` (médianes, dispersion entre passes, verdict « not distinguishable from noise »). Windows PowerShell 5.1, sans module ni réseau. **Écrits sur un Mac, jamais exécutés** (pas de PowerShell sur la machine de travail) ; les journaux de `scripts\bench\samples\` sont des nombres inventés au format réel, rien de mesuré. Commencer par `.\Summarize-Bench.ps1 -SelfTest`. Mode d'emploi : [07-protocole-de-mesure.md](07-protocole-de-mesure.md), étape 4, et `scripts/bench/README.md`.

## 6.7 Outils existants de la couche, utilisés par le protocole

Ils n'ont pas été écrits par VIper, à l'exception des trois variables de `larp translate` :

- `LARP_SHADER_SAVE=<dossier>` : écrit chaque programme tel que fourni (`.cdxil`) et traduit (`.dxil`).
- `LARP_CARD_TIMES=1` : millisecondes par programme dans le journal (coûte lui-même du temps d'image).
- `larp shader-info [--disasm] <fichiers>` : décrit les conteneurs, désassemble le code console.
- `larp translate [--validate] [--pipelines] <fichiers>` : traduit hors du jeu ; avec `LARP_VIEW_HEAP_LIMIT`, `LARP_VIEW_TITLE_LIMIT` et `LARP_ROOT_DUMP` (ajoutés par VIper d'après un correctif publié par BiggestLarper187), il émet exactement le code d'une partie et exporte la signature racine hôte pour RGA.
- Tracy (zones nommées dans [05-chemin-cpu.md](05-chemin-cpu.md)) et le panneau F9.

## 6.8 Vérifications faites sur le Mac

- Au moment de l'audit initial : `cargo check --target x86_64-pc-windows-msvc` sur `larp`, `larp-gpu`, `larp-hle` et `larp-shader`, tests inclus, avec des compilateurs C factices (le Rust est vérifié, le C++ de D3D12MA ne l'est pas) : aucun nouvel avertissement. `cargo test -p larp-shader` : 37 tests passent sur macOS. Les tests de `larp-gpu` ne tournent que sous Windows.
- Pour l'analyse d'uniformité : `cargo check -p larp --tests --target x86_64-pc-windows-msvc` (compilateurs C factices) sans avertissement dans les fichiers touchés ; `cargo test -p larp-shader` passe de 37 à 51 tests ([03-traducteur.md](03-traducteur.md), 3.5).
- Pour l'IR typée, à son intégration : `cargo test -p larp-shader` passe avec 83 tests réussis, 1 ignoré et 2 tests d'intégration ([12-ir-typee.md](12-ir-typee.md), 12.6). Les comptes après l'intégration du fuzzer n'ont pas été relevés dans ce document.
- Une vérification de types n'exécute rien : elle dit que le code compile, pas qu'il est correct.
