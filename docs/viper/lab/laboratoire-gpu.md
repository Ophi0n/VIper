# Laboratoire GPU

Le laboratoire GPU conçu dans [recherche-gpu.md](recherche-gpu.md) (sections 1 à 4, 9, 10.7 et 12) vit dans `apps/viper-probe`, sous la sous-commande `experiment`. Une expérience est un petit document JSON : une charge de travail synthétique, ses axes, son mode de chronométrage, son critère d'arrêt. L'outil compile chaque noyau avec dxc, le fait lire par RGA quand on le lui donne, vérifie son résultat contre une référence CPU, le chauffe, puis le chronomètre par horodatages D3D12 en rondes alternées avec un noyau étalon, jusqu'à ce que chaque variante remplisse son critère d'arrêt.

Une commande fait tout, sans intervention :

```powershell
viper-probe experiment <spec> --out <dossier>
```

Les résultats sont des enregistrements `viper.run/1` de `crates/viper-record` ([resultats.md](resultats.md)), le format fixé par [architecture.md](architecture.md). L'expérience L4 traduit aussi un programme console dans le processus, sous les options du traducteur décrites dans [options.md](options.md).

**Rien de ceci n'a tourné sur un GPU.** Le code a été écrit sur Mac. La partie portable y est testée (89 tests de `cargo test -p viper-probe`, tous réussis). La partie D3D12 est seulement contrôlée pour `x86_64-pc-windows-msvc`. Ses tests Windows tourneront d'abord dans GitHub Actions, sur WARP, puis l'agent Codex du propriétaire la lancera sur la RX 6700 XT (RDNA 2, gfx1031) de sa machine, dont le Ryzen 5 5600G a aussi un GPU intégré. Aucun chiffre de ce document n'est une mesure.

| Morceau | Fichiers (`apps/viper-probe/`) | Portable |
|---|---|---|
| Session de mesure D3D12 | `src/bench.rs` | non |
| Exécutoire d'une expérience | `src/experiment.rs` | non |
| Ligne de commande | `src/cli.rs` | oui |
| Format, plans, statistiques, analyse | `src/lab/spec.rs`, `plan.rs`, `stats.rs`, `analysis.rs`, `design.rs`, `builtin.rs` | oui |
| Enregistrements `viper.run/1` | `src/lab/record.rs` | oui |
| Charges de travail et références CPU | `src/lab/kernels/` | oui |
| Lecture de RGA et règles sur l'ISA | `src/lab/isa.rs`, `src/lab/rga.rs` | oui |
| Module du traducteur pour L4 | `src/lab/translator.rs` | oui |
| Expériences intégrées | `lab/*.json` (14) | oui |
| Tests sur WARP | `src/gpu_tests.rs`, ses deux derniers tests | non |

## La session de mesure

`bench.rs` ouvre un device sur l'adaptateur choisi (`--adapter hardware`, par défaut le premier adaptateur non logiciel dans l'ordre haute performance de DXGI ; `warp` ; ou un numéro de `viper-probe adapters`) et exige le modèle de shader 6.6. Il garde pour toute la session :

| Objet | Rôle |
|---|---|
| une file `DIRECT`, un allocateur, une liste | l'allocateur et la liste sont remis à zéro avant chaque liste ; c'est sûr parce que chaque soumission est attendue |
| une barrière (fence) et un événement | après `ExecuteCommandLists` et `Signal`, `SetEventOnCompletion` puis `WaitForSingleObject`, jamais d'attente active |
| un tas d'horodatages de 2 050 entrées | une paire par échantillon, des blocs de 1 024 échantillons au plus |
| une requête de statistiques de pipeline | `CSInvocations`, lu à la validation seulement |
| un tampon de relecture | les horodatages résolus au début, les statistiques après ; mappé pour chaque lecture avec la plage lue, démappé sans plage écrite |

L'attente a une patience de 30 s. Au-delà, ou si `GetDeviceRemovedReason` dit le device retiré après la liste, la session est marquée perdue. Une session perdue ne libère plus rien de ce que le GPU pourrait encore utiliser : file, liste, tas, tampons et pipelines sont oubliés volontairement plutôt que détruits.

Trois lectures d'horloge : `GetTimestampFrequency` (ticks par seconde de la file) et `QueryPerformanceFrequency` à l'ouverture ; `GetClockCalibration` (horodatage de la file et `QueryPerformanceCounter` lus ensemble) avant chaque bloc mesuré, et une fois pour les conditions de la session.

Les entrées sont téléversées une fois par clé d'entrée (`header`, `seeds23`, `seeds10`, `seeds23+chain:<octets>:<pas>:<ordre>`), d'un tampon de téléversement vers un tampon du tas par défaut. La copie CPU est gardée : c'est sur elle que les références CPU calculent. Chaque variante prête a son propre tampon de sortie, dans le tas par défaut.

Tous les noyaux du laboratoire ont la même signature racine (`gpu::Pipeline::new`, espace 0, sans drapeau) :

| Paramètre | Contenu |
|---|---|
| 0 | quatre constantes racine à `b0` : `iterations`, `zero` (0), `sentinel` (`0xFFFFFFFF`), `param` |
| 1 | vue racine SRV brute à `t0` : l'entrée |
| 2 | vue racine UAV brute à `u0` : la sortie |

## Modes de chronométrage et leurs biais

Un bloc est une liste de commandes : liaison, une barrière UAV globale, puis les échantillons, puis `ResolveQueryData` des 2 × n horodatages. La durée d'un échantillon est (TS1 − TS0) × 10⁹ / fréquence, en nanosecondes.

| Mode | Un échantillon dans la liste | Ce qu'il mesure |
|---|---|---|
| `isolated` | barrière UAV, horodatage, dispatch, horodatage | la latence d'un dispatch, coût fixe compris (lancement, montée, vidange) |
| `chained:N` | horodatage, N dispatchs, horodatage | le débit de N dispatchs enchaînés, recouvrement compris |
| `chained-barrier:N` | horodatage, N dispatchs séparés par une barrière UAV, horodatage | N dispatchs vidés l'un après l'autre |
| `dispatch: false` | barrière UAV, horodatage, horodatage | ce que coûte une paire d'horodatages |
| `shader-clock` | refusé | voir la section AGS |

En `chained` et `chained-barrier`, la seule barrière hors échantillon est celle du début du bloc : les échantillons se suivent sans barrière ni repos, l'horodatage de début de l'un suivant la fin de l'autre. N va de 1 à 4 096. Un échantillon est toujours rapporté par dispatch : sa durée divisée par N (1 hors `chained`).

Le coût fixe se retire par l'ajustement sur l'axe de travail (`stats::fit`). Pour chaque série (les variantes qui ne diffèrent que par la valeur de travail), on ajuste par moindres carrés t = ordonnée + pente × travail sur la médiane de chaque point, et on enregistre la pente (coût d'une unité de travail), l'ordonnée (coût fixe d'un dispatch), r² et l'écart relatif le plus grand d'un point à la droite. Seuls comptent les points de statut `ok` ou `timeout` ; il en faut deux.

Biais de [recherche-gpu.md](recherche-gpu.md), 12.4, et ce que le code fait vraiment :

| Biais | Ce qui est implémenté |
|---|---|
| Bas de pipeline : TS0 marque la fin du travail précédent | `isolated` met une barrière UAV avant TS0 ; la pente sur l'axe de travail ne dépend pas de ce point |
| Recouvrement entre dispatchs | `isolated` pour un dispatch seul, `chained` pour un débit assumé, `chained-barrier` pour la même suite vidée |
| Coût fixe (lancement, montée, vidange, barrière) | ajustement par série : `fit.slope` et `fit.intercept` |
| Variation d'horloge | rondes mélangées, noyau étalon dans chaque ronde et criblage par lui, `--clock dev-stable`, mode stable du panneau posé à la main ; pas de conversion en cycles, la fréquence n'étant pas relevée |
| Compteur d'horodatage arrêté au repos | un bloc par liste, pas de repos dans un bloc (sauf `idle_ms`, voulu pour L0), calibration avant chaque bloc et dérive enregistrée (`calibration.drift_ppm`) ; aucune durée ne passe par la calibration |
| Comparaison entre listes | chaque échantillon est une différence de deux horodatages d'une même liste ; les séries se résument par médianes |
| Quantification du tick | non traitée : rien n'impose 100 µs par échantillon (L0 en mesure de plus courts, exprès) ; la fréquence est enregistrée (`timestamp_hz`) |
| Premier passage | chauffe de session par l'étalon, puis `warmup.runs` dispatchs jetés par variante |
| Données et puissance | graines aléatoires dans [1, 2), ni nulles ni dénormales, les mêmes pour toutes les variantes d'une clé d'entrée ; pas d'option `-denorm` explicite |
| Travail concurrent sur la carte | criblage par l'étalon ; fermer les autres applications et relever Chill restent à l'opérateur (`--condition chill=...`) |
| Compilateur qui supprime ou replie | règles RGA avant chronométrage, validation contre la référence CPU, `CSInvocations` ; pas de `CSVALUInsts` (GPUPerfAPI non implémenté) |
| Profileur actif | l'outil n'ouvre ni compteur ni capture ; l'opérateur ne doit pas lancer RGP ou le panneau en capture pendant une passe |
| TDR (2 s) | bloc planifié sous `block_ms`, plafonné à 200 ms ; variante refusée si un échantillon seul dépasse 200 ms ; patience de 30 s, puis session perdue |
| HAGS | non relevé par l'outil ; à donner par `--condition hags=...` |
| Cache froid | **non implémenté** : aucune passe de purge ; toutes les mesures sont à cache chaud et portent `cache=warm` |

`shader-clock` est lu par le format (`Mode::ShaderClock`) puis refusé à la préparation de chaque variante qui le demande, avec la raison « shader-clock needs AMD GPU Services' clock intrinsics, which this tool does not load ». Aucune expérience intégrée ne s'en sert.

## Blocs, chauffe, rondes, arrêt

Le déroulé d'une session, dans l'ordre du code (`experiment.rs`) :

1. `plan.json` et le HLSL des noyaux sont écrits ;
2. dxc est trouvé, le device ouvert, `--clock dev-stable` appliqué s'il est demandé ;
3. chaque noyau distinct est compilé, son pipeline créé, sa signature racine écrite, puis lu par RGA si `--rga` est donné ;
4. le noyau étalon est préparé et validé ; un échec ici arrête la session ;
5. chaque variante est préparée : verdict de l'ISA, entrée téléversée, validation ;
6. chauffe de session ;
7. pour chaque variante prête : taille de son bloc, puis sa chauffe ;
8. taille du bloc de l'étalon, conditions de la session relevées ;
9. pour chaque répétition, les rondes jusqu'à l'arrêt, puis les enregistrements ;
10. `records.jsonl`, `summary.txt` et `rounds.txt`, écrits à la fin seulement.

Une erreur D3D12 pendant un téléversement, la chauffe ou les rondes arrête la session (une erreur pendant la validation ou la taille d'un bloc ne fait que refuser la variante) : il ne reste alors que `plan.json`, `kernels/` et `verify/`, sans aucun enregistrement.

**Taille d'un bloc.** Un échantillon est mesuré seul, dans sa propre liste, après la validation et avant la chauffe de la variante. Le bloc prend autant d'échantillons que `block_ms` en contient à cette durée, au moins 1 et au plus `max_block` (lui-même borné à 1 024). `block_ms` est plafonné à 200 ms (`MAX_BLOCK_MS`), le dixième du délai de TDR de Windows. Une variante dont l'échantillon seul dépasse 200 ms est refusée.

**Chauffe.** La session passe d'abord `warmup.ms` millisecondes sur le noyau étalon, un dispatch par liste. Chaque variante reçoit ensuite `warmup.runs` dispatchs jetés, un par liste (au moins un). Les variantes `dispatch: false` ne sont pas chauffées.

**Validation, avant tout chronométrage.** Un dispatch réduit, `validate.iterations` itérations (2 par défaut) sur `validate.groups` groupes (2 par défaut, jamais plus que les groupes de la variante), écrit dans un tampon de sortie neuf, sous la requête de statistiques de pipeline. Sa sortie est comparée à la référence CPU : exactement, ou à 10⁻⁴ près en relatif pour `rcp` et `sqrt`. `CSInvocations` doit valoir le nombre de threads ; 0 est toléré comme « non rapporté ». Une différence donne le statut `failed`, avec le premier dword qui diffère et leur nombre ; la variante n'est pas chronométrée.

**Rondes.** L'ordre d'une ronde contient les variantes encore en cours et le noyau étalon, mélangés par le SplitMix64 de `viper-record` semé avec `seed ^ (répétition << 32) ^ ronde`. Chaque élément de la ronde est un bloc, donc une liste. L'étalon passe dans chaque ronde. `rounds.txt` garde l'ordre de chaque ronde, les variantes y étant désignées par leur `index` dans `plan.json`. La règle d'arrêt est examinée après chaque ronde ; les rondes s'arrêtent quand plus aucune variante ne tourne ou à `max_rounds`.

**Règle d'arrêt** (`stdrel` de NVBench, `stats.rs`). Le bruit est l'écart type relatif des échantillons de la variante, calculé à partir de 5 échantillons, après chacun. Une variante s'arrête quand elle a au moins `min_samples` échantillons, au moins `min_time_s` de temps GPU mesuré (la somme de ses échantillons, donc de temps par dispatch) et que le dernier bruit est sous `noise`. Repli pour les noyaux bruités : au-delà de 64 valeurs de bruit, tous les 16 échantillons, l'arrêt est accordé si l'écart type des 64 derniers bruits est sous 5 % de leur moyenne. `timeout_s` compte le temps mural des blocs de la variante elle-même. Une variante arrêtée par `timeout_s` ou encore en cours à `max_rounds` prend le statut `timeout`, ses échantillons gardés, avec son dernier bruit dans la raison.

**Criblage par le noyau étalon** (`analysis.rs`). Pour chaque ronde, la médiane des échantillons de l'étalon est rapportée à la médiane de ces médianes sur la répétition, moins un. Au-delà de 10 %, les échantillons de cette ronde sont retirés de tous les enregistrements et comptés dans `reference.discarded` ; au-delà de 3 %, ils sont gardés et comptés dans `reference.flagged`. Une ronde sans échantillon d'étalon garde les siens. Une variante dont tous les échantillons sont retirés devient `invalidated` ; une variante `ok` ou `timeout` sans aucun échantillon devient `skipped` (« nothing was timed »). Les échantillons retirés d'une variante ne sont écrits nulle part : seul leur nombre reste. L'enregistrement `reference` n'est pas criblé : il garde tous les échantillons de l'étalon, rondes écartées comprises, et c'est lui qui montre la variation de l'horloge.

Le noyau étalon est celui de L1 : `valu`, `fma`, 8 chaînes, déroulage 8, groupes de 256 threads, 64 multiplications-additions par thread et par itération, mode `chained:1`. Il tourne sur 2 560 groupes et 256 itérations, dimensionné dans le code pour environ 2 ms par dispatch sur la carte (une estimation, pas une mesure) ; en `--smoke`, sur 2 groupes et 4 itérations. Il n'est pas passé à RGA, mais son HLSL est exactement celui de la variante de L1, qui l'est.

## Horloges

`--clock normal`, le défaut, ne règle rien : il écrit `clocks=normal` dans les conditions. C'est le mode que recommande la recherche (12.5) : on mesure ce que le jeu verra, et les comparaisons sont protégées par les rondes alternées.

`--clock dev-stable` appelle `SetStablePowerState(true)` sur le device de la session, seulement si Windows est en mode développeur : l'outil lit `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock\AllowDevelopmentWithoutDevLicense`, et refuse de continuer si la valeur n'est pas 1, puisque l'appel hors de ce mode retire le device. Le code ne rappelle jamais `SetStablePowerState(false)`. Son effet sur une Radeon n'est documenté nulle part (recherche, 2.1) : c'est la question H1c de L1.

Le mode stable du Radeon Developer Panel se pose hors de l'outil, par l'opérateur :

```powershell
RadeonDeveloperPanelCLI -m clocks --clock-mode stable
# ... la passe ...
RadeonDeveloperPanelCLI -m clocks --clock-mode normal
```

Il s'enregistre par `--condition clocks=rdp-stable`, qui remplace la valeur que `--clock` a mise. Les conditions `clocks` et `cache` entrent dans l'empreinte d'environnement de `viper-record` (avec `power`, `pipelines` et `settings`) : deux passes faites dans des modes d'horloge différents ne se retrouvent jamais dans une même série. La condition `cache=warm` est posée par l'outil sur chaque variante préparée et l'emporte sur une `--condition cache=...` de la ligne de commande.

La dérive entre l'horloge de la file et `QueryPerformanceCounter` est enregistrée par variante : `calibration.drift_ppm` est la médiane, sur les paires de calibrations successives prises avant ses blocs, de (Δ GPU / fréquence GPU) / (Δ CPU / fréquence CPU) − 1, en millionièmes.

ADLX n'est pas implémenté : ni fréquence du cœur, ni température, ni puissance ne sont relevées. Le noyau étalon, dans chaque ronde, tient lieu d'horloge relative : il dit quelles rondes s'écartent, pas à quelle fréquence la carte tournait.

Le 5600G a un GPU intégré. Les notes de version du panneau 3.5.1 signalent, sur une machine qui combine un APU AMD et une carte AMD, une erreur au passage en horloge « peak », et AMD conseille de désactiver le GPU de l'APU dans le BIOS (recherche, 2.2). Le panneau prend aussi `--gpu-index N`. Désactiver le GPU intégré est une décision du propriétaire ; l'outil n'en dépend pas.

## AGS : les horloges dans le shader

**Non implémenté.** Le mode `shader-clock` est lu et refusé, avec sa raison.

Pourquoi. Côté hôte, il faut l'en-tête C `amd_ags.h` pour disposer `AGSConfiguration`, `AGSGPUInfo`, `AGSDX12DeviceCreationParams`, `AGSDX12ExtensionParams` et `AGSDX12ReturnedParams` en mémoire. Il n'est pas disponible hors ligne ici, et des structures écrites de mémoire pourraient faire planter le processus du propriétaire au premier appel. De plus, `amd_ags_x64.dll` ne fait pas partie du pilote : les applications la livrent. Le propriétaire devrait la fournir, puisque rien ne peut être téléchargé.

Le côté shader est connu (en-tête `ags_shader_intrinsics_dx12.hlsl`, MIT, et recherche, section 3). Chaque intrinsèque est un `InterlockedCompareExchange` sur un `RWByteAddressBuffer` réservé à `register(u0, space2147420894)`, que le pilote reconnaît. L'instruction vaut `(0x5 << 28) | (phase << 24) | (données << 8) | opcode`. `ShaderClock` a l'opcode `0x1f`, `ShaderRealtimeClock` `0x20`, chacun en deux phases (moitié basse, moitié haute du compteur de 64 bits).

Conception retenue :

1. `LoadLibrary("amd_ags_x64.dll")` et `GetProcAddress`, sans dépendance de construction ;
2. `agsInitialize`, puis `agsDriverExtensionsDX12_CreateDevice` à la place de `D3D12CreateDevice` (aujourd'hui dans `larp_shader::emit::host`, que `gpu::open` appelle) ;
3. le bit `shaderClock` de `extensionsSupported` vérifié (pilote 23.1.1 ou plus d'après la recherche) ;
4. une signature racine qui déclare l'UAV réservée en plus des trois paramètres ;
5. des noyaux qui lisent les deux horloges avant et après la chaîne et les écrivent dans la sortie ;
6. des unités étalonnées contre les horodatages de la file, puisque AGS ne les définit pas ;
7. repli sur `isolated` quand la DLL ou le bit manque, comme sur WARP.

RGA compile hors ligne, sans device AGS : l'instruction réellement émise pour ces intrinsèques ne se vérifie probablement que dans RGP (recherche, 3). Coût estimé par la recherche : 2 jours-agent, plus une session sur la carte.

## Le format des expériences

Un objet JSON (`lab/spec.rs`). Une clé inconnue au premier niveau est refusée avec la liste des clés admises ; à l'intérieur des sous-objets, seules les clés connues sont lues.

| Clé | Défaut | Sens |
|---|---|---|
| `id` | `gpu.lab.<name>` | l'identifiant de benchmark des enregistrements |
| `version` | 1 | sa version ; elle change dès que la charge mesurée change |
| `name` | le nom de la charge | nom de l'expérience, du dossier de sortie et du plan |
| `hypothesis` | vide | texte recopié dans `plan.json` |
| `workload` | obligatoire | `empty`, `valu`, `codesize`, `diverge`, `forms`, `pressure`, `chase`, `barrier` |
| `mode` | `isolated` | `isolated`, `chained:N`, `chained-barrier:N`, `shader-clock` |
| `fixed` | `{}` | paramètres communs à toutes les variantes |
| `variants` | aucune | `[{ "name": ..., "params": {...} }]` ; un nom absent devient `v<n>` ; sans variante, une variante anonyme |
| `axes` | `{}` | `{ clé: [valeurs] }` : produit cartésien, clés dans l'ordre alphabétique, la dernière variant le plus vite, croisé avec chaque variante explicite |
| `work` | aucun | `{ "axis": ..., "values": [...] }` : des nombres seulement ; l'axe ajusté, qui entre aussi dans le produit |
| `skip` | `[]` | des paramètres partiels ; une variante dont les paramètres contiennent tous ceux d'une entrée est retirée |
| `repetitions` | 1 | répétitions de toutes les rondes, au moins 1 |
| `warmup` | `{ "runs": 3, "ms": 200 }` | dispatchs jetés par variante ; durée de la chauffe de session |
| `stop` | `{ "noise": 0.005, "min_samples": 10, "min_time_s": 0.5, "timeout_s": 15 }` | la règle d'arrêt |
| `rounds` | `{ "seed": 1, "block_ms": 50, "max_block": 64, "max_rounds": 1000 }` | `block_ms` ramené entre 0,1 et 200 ; `max_block` entre 1 et 1 024 |
| `validate` | `{ "iterations": 2, "groups": 2 }` | le dispatch réduit de la validation |
| `smoke` | aucun | `{ "fixed": {...}, "axes": {...}, "work": [...] }` pour `--smoke` |

Les paramètres d'une variante s'empilent dans cet ordre, le dernier l'emportant : `fixed`, ceux de la variante explicite, la combinaison des axes, `smoke.fixed` en mode `--smoke`, la valeur de travail. Son nom est `<variante>/<clé=valeur,...>/<axe de travail=valeur>`, sa série le même sans la dernière partie. Un axe nommé deux fois (dans `axes` et `work`) est refusé.

Cinq paramètres sont lus par l'exécutoire, pas par la charge : `groups` (1 par défaut, au plus 65 535), `iterations` (1 par défaut, la première constante de `b0`), `mode` (remplace le mode de la spec pour la variante), `idle_ms` (0 par défaut, au plus 10 000 : une pause avant chaque bloc) et `dispatch` (`true` par défaut ; `false` donne les horodatages seuls). Une valeur fausse de l'un d'eux refuse toute l'expérience. Un paramètre que la charge ne connaît pas refuse la variante, avec la liste de ceux qu'elle connaît :

| Charge | Paramètres (défaut) |
|---|---|
| `empty` | `group` (64) |
| `valu` | `op` (`fma` ; aussi `add`, `mul`, `rcp`, `sqrt`, `mul_u32`, `fma16`), `chains` (8, de 1 à 64), `unroll` (8, pair pour `mul`), `wave` (0, 32 ou 64), `group` (256) |
| `codesize` | `n` (2 048, multiple de `chains`), `chains` (8), `wave`, `group` (64) |
| `diverge` | `pattern` (`even` ; aussi `uniform`, `half16`, `half32`, `one-in-64`), `chains` (4), `unroll` (8), `wave`, `group` (64) |
| `forms` | `form` (`minabs`), `precise` (selon la forme), `chains` (8), `unroll` (4), `wave`, `group` (256) |
| `pressure` | `live` (32, de 1 à 512), `body` (`alu` ou `chase`), `footprint_kib` (64), `stride` (128), `chains` (8, de 1 à 32), `unroll` (4), `spill` (`false`), `wave`, `group` (256) |
| `chase` | `footprint_kib` (64), `stride` (128, multiple de 4), `pattern` (`random` ou `sequential`), `path` (`vector` ou `scalar`), `unroll` (8) |
| `barrier` | `group` (256, puissance de deux à partir de 64), `wave` |

`wave` 0 laisse la taille de wave au pilote ; 32 ou 64 écrit `[WaveSize(n)]`. `group` va de 1 à 1 024 threads.

Une spec réelle, `lab/L2-valu-throughput.json` :

```json
{
  "id": "gpu.lab.L2",
  "name": "L2-valu-throughput",
  "version": 1,
  "hypothesis": "H2a: simple FP32 runs at one instruction a cycle a SIMD once chains x waves per SIMD >= 5. H2b: transcendentals (v_rcp_f32, v_sqrt_f32) at a quarter. H2c: the 32-bit integer multiply at a quarter. H2d: wave64 and wave32 have the same throughput a lane.",
  "workload": "valu",
  "fixed": {"unroll": 8, "group": 256, "groups": 2560},
  "axes": {
    "op": ["fma", "add", "mul", "rcp", "sqrt", "mul_u32"],
    "chains": [1, 2, 4, 5, 8, 16],
    "wave": [32, 64]
  },
  "work": {"axis": "iterations", "values": [32, 64, 128]},
  "mode": "chained:4",
  "warmup": {"runs": 3, "ms": 1000},
  "stop": {"noise": 0.005, "min_samples": 10, "min_time_s": 0.05, "timeout_s": 10},
  "rounds": {"seed": 2, "block_ms": 50, "max_block": 32},
  "smoke": {"fixed": {"groups": 2}, "axes": {"wave": [0]}, "work": [2, 4]}
}
```

Elle donne 6 × 6 × 2 × 3 = 216 variantes. Les variantes qui ne diffèrent que par `iterations` ou `groups` partagent un noyau : 72 noyaux ici.

**Le mode `--smoke`** rend une spec assez petite pour WARP. Il ne garde que la plomberie : rien de ce qu'il mesure ne signifie quoi que ce soit. Chaque axe garde ses deux premières valeurs, sauf ceux que `smoke.axes` donne ; l'axe de travail prend `smoke.work`, sinon ses deux premières valeurs ; `smoke.fixed` s'applique par-dessus les paramètres de chaque variante. La règle d'arrêt devient `noise` 1,0, 4 échantillons, aucun temps minimal, 20 s de `timeout_s` ; la chauffe, une passe et 0 ms ; les blocs, 20 ms et 2 échantillons au plus ; 4 rondes au plus ; une répétition ; `validate.groups` au plus 2 ; l'étalon, 2 groupes de 4 itérations. Les tests de `builtin.rs` vérifient pour chacune des 14 expériences en mode `--smoke` : au plus 2²³ opérations-threads en tout (threads × itérations × opérations, sommé sur les variantes), au plus 16 variantes, au plus 64 Kio de chaîne, et aucune `wave` imposée (`[WaveSize]` absent : un adaptateur logiciel a ses propres waves).

`viper-probe experiments` liste les expériences intégrées. L'argument `<spec>` est un fichier, sinon le nom d'une expérience intégrée, sinon un préfixe qui n'en désigne qu'une et s'arrête à un tiret : `L2` donne `L2-valu-throughput`, `L1` donne `L1-clock`, mais `L4` et `L10` en désignent deux et sont refusés. `--plan-only` écrit `plan.json` et le HLSL des noyaux, sans rien exécuter ; il marche sur tout système, `--smoke` compris. `--seed` remplace la graine des rondes de la spec.

## Ce que la session écrit

Le dossier de sortie est `--out`, sinon `viper-lab-out/<expérience>` sous le dossier courant :

```text
<dossier>/
  plan.json                         l'expérience, sa graine, chaque variante (index, nom, paramètres, groupes, itérations, mode, noyau ou raison du refus)
  kernels/kNNN.hlsl                 le source de chaque noyau distinct
  kernels/kNNN.dxil                 le conteneur compilé, celui que la session chronomètre et que RGA lit
  kernels/kNNN.rootsig              la signature racine sérialisée, donnée à RGA par --rs-bin
  kernels/reference.hlsl|.dxil|.rootsig
  kernels/translator-<forme>.dxil   L4 : le module du traducteur
  kernels/translator-<forme>.rootsig
  kernels/translator-<forme>.settings.txt   le texte canonique des options de la traduction
  verify/kNNN/                      les fichiers que RGA a écrits, et rga.log (ce qu'il a dit)
  verify/translator-<forme>/
  records.jsonl                     les enregistrements viper.run/1
  summary.txt                       une ligne par enregistrement, aussi affichée
  rounds.txt                        l'ordre de chaque ronde
```

Une ligne de `summary.txt` donne la variante, son statut, puis sa médiane, son bruit et son nombre d'échantillons, ou pour un ajustement sa pente, son ordonnée et r², et la raison s'il y en a une.

**Les enregistrements.** Par répétition : un `viper.run/1` par variante (refusées et échouées comprises, sans échantillons), un par série ajustée, nommé `<série>/fit`, et un pour le noyau étalon, nommé `reference`. `record.rs` est le seul module qui touche `viper-record` ; le reste du laboratoire parle son propre JSON (`lab::json`).

| Champ | Ce qui y est écrit |
|---|---|
| `run_id` | l'empreinte du contenu, calculée par `viper-record` |
| `plan` | `id` (le nom de l'expérience), `seed`, `position` (l'index de la variante ; l'étalon après la dernière ; 0 pour un ajustement) |
| `bench` | `id`, `version`, `params` de la variante ; pour un ajustement, sans l'axe de travail et avec `fit_axis` ; pour l'étalon, ses paramètres, `groups` et `iterations` |
| `variant` | `name` ; `settings` : `kernel` (`kNNN`), et pour L4 `translator` (le commutateur), `precise`, `translator.settings_digest` ou `translator.refused` |
| `provenance` | `commit` et `dirty` demandés à `git` dans le dossier courant (sans `git`, pas de commit et `dirty` faux), `binary` (FNV-1a 64 bits de l'exécutable), `tool`, `tool_version`, `command`, `started` (UTC), `duration_s` de toute la session |
| `host` | la détection de `viper-record`, plus `gpu` (nom de l'adaptateur) et `driver` (version du pilote utilisateur que donne DXGI) |
| `toolchain` | `dxc` (sa ligne de version), `viper-probe` ; avec `--rga`, `rga` (sa ligne de version), `rga_asic`, et avec `--amdxc` l'empreinte FNV-1a de la DLL (`amdxc`), pas le BLAKE3 de `viper-lab backend rga` |
| `conditions` | de la session : `clocks`, `timestamp_hz`, `qpc_hz`, `calibration` (paire GPU, CPU), `software_adapter`, `smoke`, `adapter` (la ligne de l'adaptateur), et chaque `--condition` ; de l'enregistrement : `cache`, `mode`, `dispatches_per_sample`, `repetition` |
| `status`, `reason` | `ok`, `failed`, `refused`, `skipped`, `timeout`, `invalidated` |
| `unit`, `samples` | `ns` ; un échantillon par dispatch, ceux qui restent après le criblage |
| `counters` | voir ci-dessous |
| `summary` | `Summary::of` de `viper-record` sur les échantillons gardés : n, médiane, minimum, moyenne, MAD, p5, p95, IC 95 % de la médiane, autocorrélation de rang 1 |

Familles de compteurs :

| Compteurs | Origine |
|---|---|
| `cs_invocations` | statistiques de pipeline de la validation |
| `threads`, `ops_per_iteration` | threads d'un dispatch ; opérations mesurées d'un thread par itération |
| `noise` | bruit des échantillons gardés (deux au moins) |
| `rounds`, `block` | rondes de la répétition ; échantillons par bloc |
| `reference.flagged`, `reference.discarded` | échantillons marqués et retirés par le criblage |
| `calibration.drift_ppm` | dérive entre les calibrations successives de la variante |
| `isa.*` et `isa.pass` | lecture de RGA (section suivante) |
| `translator.*` | L4 : le module du traducteur |
| `fit.slope`, `fit.intercept`, `fit.r2`, `fit.worst`, `fit.at.<travail>` | enregistrements `<série>/fit` ; sur l'axe `iterations`, aussi `fit.ns_per_op` (pente / `ops_per_iteration`) et `fit.ops_per_ns` (threads × opérations / pente) |

## Vérification du code machine (RGA)

Avec `--rga <rga.exe>`, chaque noyau distinct passe par RGA avant d'être chronométré, sur le blob même que la session chronomètre. La ligne de commande que `rga.rs` construit :

```text
rga -s dx12 -c gfx1031 --cs-blob kernels\kNNN.dxil --rs-bin kernels\kNNN.rootsig --isa verify\kNNN\isa.txt -a verify\kNNN\stats.csv [--offline --amdxc <amdxc64.dll>]
```

`-c` prend `--asic` (`gfx1031` par défaut) ; `--offline --amdxc` est ajouté quand `--amdxc` est donné, pour compiler avec le compilateur du pilote installé plutôt qu'avec celui que RGA livre. Le dossier `verify/kNNN/` est vidé d'abord. RGA nomme lui-même ses fichiers : la liste d'instructions est la réunion des fichiers dont le nom contient `isa` (hors `livereg` et `rga.log`), les statistiques celle des `.csv`. Ce que RGA a dit est gardé dans `rga.log`.

RGA rend 0 quoi qu'il arrive : le verdict n'utilise jamais le code de sortie. Il vaut `refused` si une ligne de ce que RGA a dit contient `Error:`, commence par `Failed` ou contient ` failed to ` ; `no output` s'il n'y a pas de liste, si elle ne contient pas `s_endpgm`, ou s'il n'y a pas d'en-tête CSV avec `USED_VGPRs`. Dans les deux cas, le noyau n'est pas construit et ses variantes sont refusées avec ces mots.

**L'analyseur** (`isa.rs`) lit les deux formes de liste : `shader main` (RGA jusqu'à 2.14) et `llvm-objdump` (à partir de 2.15). Une ligne d'instruction est un mnémonique de famille connue (`s_`, `v_`, `buffer_`, `tbuffer_`, `global_`, `scratch_`, `flat_`, `ds_`, `image_`, `exp`, `smem_`), précédé ou non de décalages et de mots hexadécimaux, son adresse prise devant ou dans le commentaire. Le mnémonique est mis en minuscules et perd ses suffixes d'encodage (`_e32`, `_e64`, `_sdwa`, `_dpp`). Les étiquettes sont des mots seuls suivis de deux-points ; une branche vise une étiquette ou un décalage numérique (16 bits signés, cible = adresse + 4 + 4 × décalage). Les quantités énoncées (`vgpr_count(12)`, `NumVgprs = 8`, `.vgpr_count: 8`, colonnes du CSV lues par leur nom, `N/A` passé) prennent les noms du laboratoire : `vgprs`, `sgprs`, `wave`, `scratch`, `vgpr_spills`, `sgpr_spills`, `lds`, `isa_bytes`.

Une boucle est l'intervalle entre une branche (`s_branch`, `s_cbranch_*`) et une cible placée avant elle. La boucle chaude est celle qui contient le plus d'instructions `v_`, la plus courte en cas d'égalité.

**Les règles.** Un compte d'opcodes (des alternatives, ou un préfixe terminé par `*`) dans la boucle chaude ou dans toute la liste, égal à une valeur ou au moins égal ; ou une quantité énoncée, comparée de même. Chaque règle donne `pass`, `fail` ou `unknown` (pas de boucle trouvée, quantité non énoncée). Le verdict d'une variante est le premier `fail`, sinon le premier `unknown`, sinon `pass`. Un `fail` refuse la variante, qui n'est pas chronométrée ; un `unknown` la laisse chronométrer avec `isa.pass = 0` ; un `pass` donne `isa.pass = 1`. Toutes les charges, sauf les variantes `spill` de `pressure`, ont les règles communes `scratch == 0`, aucune instruction `scratch_*`, et `wave == W` quand `[WaveSize(W)]` est demandé.

Compteurs enregistrés : `isa.<quantité>` pour chaque quantité énoncée ; `isa.waves_per_simd`, l'occupation que les VGPR permettent, min(16, ⌊1 024 / ⌈V⌉₁₆⌋) en wave32 et min(16, ⌊512 / ⌈V⌉₈⌋) en wave64, la wave énoncée ou 32 ; `isa.instructions` ; dans la boucle chaude, `isa.loop.instructions`, `isa.loop.valu` (instructions `v_`) et `isa.loop.<opcode>` pour chaque opcode observé de la charge. Pour les modules du traducteur, qui n'ont pas de boucle, les comptes de toute la liste s'ajoutent : `translator.isa.all.<opcode>`.

**Rien de ceci n'a lu une vraie sortie de RGA.** L'analyseur est testé sur trois fixtures écrites à la main pour RDNA 2 (une liste `shader main` à étiquettes, une liste `llvm-objdump` à branches numériques, un CSV de statistiques dans l'ordre des colonnes de `kc_utils.cpp`), et l'exécution de RGA sur un substitut en shell qui écrit ces fixtures ou se plaint, et rend 0 dans les deux cas.

## Les charges de travail synthétiques

### Contre le repliement

Les règles de [recherche-gpu.md](recherche-gpu.md), 10.7, telles que les générateurs les appliquent :

- **Rien de littéral à propager.** Le nombre de tours (`iterations`) est une constante racine et la boucle est marquée `[loop]` ; le déroulage est écrit en toutes lettres par le générateur. Les multiplicateurs viennent de l'en-tête de l'entrée : `m` = 0,5 (dword 0), `w` = 2,0 (dword 1), `k` = `0x9E3779B1` (dword 2, impair). Les graines viennent de l'entrée : 4 096 valeurs après un en-tête de 16 dwords, des flottants de [1, 2) à 23 bits de mantisse aléatoires (10 pour `fma16`, donc des demi-flottants exacts), tirées par SplitMix64, indexées par `(t × chains + c) & 4095`.
- **`zero` et `sentinel`.** `zero` vaut 0 et masque les adresses (`idx | zero`, `WaveGetLaneIndex() & zero`) ; `sentinel` vaut `0xFFFFFFFF` et garde des conditions jamais vraies (`iterations == sentinel` dans le noyau vide, `state == sentinel` dans `pressure`).
- **m = 0,5.** Le produit par 0,5 est exact : une multiplication-addition fusionnée ou non donne les mêmes bits, et la référence CPU x ← x × ½ + s vaut pour toutes les formes de L4. La chaîne tend vers 2s sans déborder.
- **Tout atteint la sortie.** Chaque thread écrit toujours le OU exclusif des bits de ses accumulateurs ; `rcp` et `sqrt` écrivent la somme flottante de leurs chaînes, comparée à 10⁻⁴ près ; `pressure` y replie toutes ses valeurs vivantes et son état ; `chase` écrit l'index d'arrivée.
- **`precise` là où une réassociation replierait la chaîne** : `add` (x + s répété deviendrait x + k·s), `mul` (×0,5 puis ×2 se compenseraient), et les formes de L4 dont le DXIL du traducteur n'a pas de drapeau `fast`. Pour L4, c'est un axe (`precise`), pas une protection.
- **`[branch]`** sur la branche de L9 et sur la branche jamais prise de `pressure`.
- Non appliqués : aucune option `-denorm` explicite ; dxc compile avec ses défauts, `-T cs_6_6 -E main`, plus `-enable-16bit-types` pour `fma16`. Jamais `-Od`.

Chaque référence CPU refait le calcul du noyau pas à pas, thread par thread, sur la copie CPU de l'entrée : les tests de `kernels/tests.rs` la recoupent sur des cas calculés à la main (convergence vers 2s, aller-retour de `mul`, somme de `add`, produit et OU exclusif de `mul_u32`, arrondi au pair des demi-flottants, cycle unique des chaînes).

### Les quatorze expériences

| Expérience | Charge | Mode | Axe de travail | Variantes | Noyaux |
|---|---|---|---|---|---|
| `L0-timer` | `empty` | `isolated` (par variante) | `groups` 1, 64, 1 024, 4 096 | 14 | 1 |
| `L1-clock` | `valu` | `chained:4` | `iterations` 128, 256, 512 | 3 | 1 |
| `L2-valu-throughput` | `valu` | `chained:4` | `iterations` 32, 64, 128 | 216 | 72 |
| `L3-valu-latency` | `valu` | `isolated` | `iterations` 256 à 2 048 | 48 | 12 |
| `L4-forms-throughput` | `forms` | `chained:4` | `iterations` 32, 64, 128 | 24 | 8 |
| `L4-forms-latency` | `forms` | `isolated` | `iterations` 256, 512, 1 024 | 24 | 8 |
| `L5-occupancy` | `pressure` | `isolated` | `iterations` 8, 16, 32 | 96 | 32 |
| `L6-spill` | `pressure` | `isolated` | `iterations` 8, 16, 32 | 12 | 4 |
| `L7-codesize` | `codesize` | `chained:2` | `iterations` 2, 4, 8 | 21 | 7 |
| `L8-memory` | `chase` | `isolated` | `iterations` 128, 256, 512 | 216 | 2 |
| `L9-divergence` | `diverge` | `chained:4` | `iterations` 32, 64, 128 | 30 | 2 |
| `L10-group-barriers` | `barrier` | `chained:4` | `iterations` 64, 128, 256 | 9 | 3 |
| `L10-dispatch-barriers` | `empty` | `chained:16` (par variante) | `groups` 1, 16, 64, 256 | 8 | 1 |
| `L11-fp16` | `valu` | `chained:4` | `iterations` 32, 64, 128 | 24 | 8 |

Comptes donnés par `--plan-only` sur le Mac. Les hypothèses sont celles des specs, traduites.

### L0-timer

*H0a : la fréquence d'horodatage est constante et lisible. H0b : une paire d'horodatages seule coûte moins d'1 µs ; un dispatch vide isolé, quelques µs. H0c : la calibration CPU-GPU dérive quand le GPU est au repos, pas en charge.*

Noyau vide de 64 threads, qui n'écrit que si `iterations == sentinel`. Cinq variantes : `stamps` (`dispatch: false`), `isolated`, `chained` (`chained:16`), `chained-barrier` (`chained-barrier:16`), `idle` (`isolated` avec 100 ms de pause avant chaque bloc). L'axe de travail est `groups` ; `stamps` et `idle` ne tournent qu'à 1 groupe. Arrêt : bruit sous 1 %, 64 échantillons au moins, 20 s de `timeout_s` ; blocs de 5 ms.

À lire : `timestamp_hz` dans les conditions, d'une passe à l'autre (H0a) ; la médiane de `stamps/groups=1` (une paire) et `fit.intercept` des séries `isolated`, `chained` et `chained-barrier` (coût fixe par dispatch), avec leur `fit.slope` en ns par groupe (H0b) ; `calibration.drift_ppm` de `idle/groups=1` contre celui des autres variantes (H0c). ISA : les règles communes seulement ; pas de boucle, donc pas de `isa.loop.*`.

### L1-clock

*H1a : en mode d'horloge normal, le noyau étalon varie de plus de 3 % au cours de sa passe ; en mode stable, de moins de 0,5 %. H1b : son débit vaut la fréquence du cœur × 2 560 lanes × 2 FLOP à 2 % près, il peut donc tenir lieu d'horloge. H1c : `SetStablePowerState` fixe l'horloge sur cette carte. Une passe par mode d'horloge, nommé par `--clock` ou `--condition`.*

Le noyau de l'étalon (`fma`, 8 chaînes, déroulage 8, 256 threads, 2 560 groupes) sur 128, 256 et 512 itérations, en `chained:4`. La spec est longue exprès : 3 s de chauffe de session et 20 dispatchs jetés par variante ; `noise` à 1,0, donc le bruit n'arrête rien ; 200 échantillons et 20 s de temps mesuré au moins ; 90 s de `timeout_s` ; 100 000 rondes au plus. Le temps mesuré étant compté par dispatch, 20 s demandent environ 80 s de carte par variante en `chained:4` : une variante qui n'y arrive pas dans ses 90 s de blocs finit `timeout`, ses échantillons gardés.

À lire, à comparer d'un mode d'horloge à l'autre : `noise` de l'enregistrement `reference` et des variantes, `reference.flagged` et `reference.discarded` (les rondes à plus de 3 % et de 10 %), `calibration.drift_ppm` (H1a, H1c). L'enregistrement `reference` garde tous ses échantillons, dans l'ordre de leurs rondes : sa dispersion et son `lag1` montrent la variation et la dérive ; pour les variantes, les rondes à plus de 10 % ne restent qu'en nombre. H1b demande la fréquence du cœur, que l'outil ne relève pas : `fit.ops_per_ns` donne le débit, la fréquence doit venir d'ailleurs. ISA : au moins 64 multiplications-additions dans la boucle (`chains × unroll`, toute forme de `v_fma_f32`, `v_fmac_f32`, `v_fmaak_f32`, `v_fmamk_f32`, `v_mac_f32`, `v_mad_f32`, `v_madak_f32`, `v_madmk_f32`) ; observés : ces formes, `v_add_f32`, `v_mul_f32` et les formes 16 bits. La recherche attend `v_fmac_f32` seul : `isa.loop.valu` contre `isa.loop.v_fmac_f32` le dit.

### L2-valu-throughput

*H2a : le FP32 simple tourne à une instruction par cycle et par SIMD dès que chaînes × waves par SIMD ≥ 5. H2b : les transcendantes (`v_rcp_f32`, `v_sqrt_f32`) au quart. H2c : la multiplication entière 32 bits au quart. H2d : wave64 et wave32 ont le même débit par lane.*

Chaînes indépendantes par thread, 2 560 groupes de 256 threads, déroulage 8, sur `op` × `chains` (1 à 16) × `wave` (32, 64). Un pas vaut `mad(x, m, s)` pour `fma`, `x + s` pour `add`, `x × m` puis `x × w` en alternance pour `mul`, `rcp(x + s)`, `sqrt(x + s)`, `(x × k) ^ s` pour `mul_u32`. Les pas de `rcp` et `sqrt` contiennent donc une addition de plus, et ceux de `mul_u32` un OU exclusif de plus, des opérations à plein débit ; `ops_per_iteration` compte un pas pour une opération.

À lire : `fit.ops_per_ns` par série, en fonction de `chains` (H2a), de `op` (H2b, H2c), de `wave` (H2d) ; `fit.ns_per_op`. Le passage en instructions par cycle et par SIMD demande la fréquence, que l'outil ne relève pas. ISA : au moins `chains × unroll` instructions de l'opcode de l'opération dans la boucle (`v_add_f32`, `v_mul_f32`, `v_rcp_f32`, `v_sqrt_f32`, `v_mul_lo_u32`, ou une multiplication-addition) et la wave demandée ; `isa.loop.valu` montre ce qui s'y ajoute.

### L3-valu-latency

*H3a : environ 5 cycles par opération FP32 dépendante. H3b : les transcendantes, davantage. H3c : en wave64, la latence par instruction est plus longue qu'en wave32 (deux passes). Une chaîne dépendante par thread, un groupe : la pente sur les itérations, divisée par le déroulage, est la latence d'un pas.*

Même noyau qu'en L2 avec une chaîne, déroulage 16, un groupe de 64 threads (une wave64 ou deux wave32), `isolated`, sur `op` × `wave`. À lire : `fit.ns_per_op`, la pente divisée par 16, en ns par pas, coût fixe retiré. Pour `rcp`, `sqrt` et `mul_u32`, un pas est une paire d'opérations dépendantes. ISA : au moins 16 instructions de l'opcode dans la boucle, la wave demandée.

### L4-forms-throughput et L4-forms-latency

*Débit — H4a : le pilote fusionne en `v_fmac_f32` un `fmul` + `fadd` qui portent le drapeau `fast`, pas sans lui ni sous `precise`. H4b : la garde legacy (`min(|a|,|b|) == 0 ? 0 : a*b`) coûte au moins 3 instructions VALU, n'est pas repliée en `v_mul_legacy_f32`, et son débit est sous le tiers de celui d'un produit simple. Chaque forme est celle du traducteur (son commutateur est nommé dans le noyau), écrite en HLSL qui compile vers les mêmes opérations DXIL ; le module du traducteur pour la forme est enregistré à côté.*

*Latence — H4a et H4b sur une chaîne dépendante : les cycles qu'un pas de chaque forme du traducteur ajoute à une chaîne de produits dépendants.*

Débit : 8 chaînes, déroulage 4, 2 560 groupes de 256 threads, `chained:4`. Latence : une chaîne, déroulage 16, un groupe de 64 threads, `isolated`. Chaque pas calcule x × m + s sous la forme du traducteur :

| Forme | Un pas en HLSL | Commutateur du traducteur | `precise` |
|---|---|---|---|
| `minabs` | `x = (min(abs(x), abs(m)) == 0.0f ? 0.0f : x * m) + s;` | `LARP_LEGACY_MUL_FORM=minabs` (défaut sur RDNA 2) | oui |
| `or` | `x = ((x == 0.0f \|\| m == 0.0f) ? 0.0f : x * m) + s;` | `LARP_LEGACY_MUL_FORM=or` (défaut sur RDNA 4) | oui |
| `masked` | `x = ((m == 0.0f ? 0.0f : x) * (x == 0.0f ? 0.0f : m)) + s;` | `LARP_LEGACY_MUL_FORM=masked` | oui |
| `plain` | `x = x * m + s;` | `LARP_FAST_LEGACY_MUL=1` | oui |
| `fast` | `x = x * m + s;` | `LARP_LEGACY_MUL_FORM=fast` | non |
| `fmad` | `x = mad(x, m, s);` | `LARP_FMA_FORM=fmad` (le défaut) | non |
| `mul-add-fast` | `x = x * m + s;` | `LARP_FMA_FORM=fast` | non |
| `mul-add-split` | `x = x * m + s;` | `LARP_FMA_FORM=split` | oui |

`precise` porte sur la déclaration des accumulateurs ; il suit l'absence de drapeau `fast` dans le DXIL du traducteur et peut être forcé par le paramètre `precise`. `plain` et `mul-add-split` ont le même HLSL, de même que `fast` et `mul-add-fast` : seule la ligne de commentaire qui nomme le commutateur diffère, ce qui en fait des noyaux distincts. Ils devraient compiler vers le même code et donner les mêmes temps ; c'est un contrôle à faire dans `verify/`, pas un fait établi. Toutes les formes ont la même référence CPU, x × ½ + s, puisque le produit par 0,5 est exact.

À lire : `fit.ops_per_ns` (débit) et `fit.ns_per_op` (latence) par forme ; `isa.loop.valu` divisé par `chains × unroll`, le nombre d'instructions VALU d'un pas ; `isa.loop.v_fmac_f32`, `isa.loop.v_mul_legacy_f32`, `isa.loop.v_cndmask_b32`, `isa.loop.v_min_f32`, `isa.loop.v_cmp_*`. H4a se lit sur `mul-add-fast` contre `mul-add-split`, H4b sur `minabs` contre `plain`. ISA : les règles communes seulement, aucun compte imposé ; observés : les multiplications-additions, `v_mul_f32`, `v_add_f32`, les cinq formes `*_legacy_f32`, `v_cndmask_b32`, `v_min_f32`, `v_cmp_*` et `v_*`.

**Le module du traducteur.** À côté de chaque forme, `translator.rs` construit un petit programme de calcul console : x est l'indice du thread converti en flottant, m et s les deux premières constantes racine converties, puis 8 pas de `v_mul_legacy_f32` + `v_add_f32` pour les formes legacy ou de `v_fmac_f32` pour les formes de multiplication-addition, puis x écrit au dword du thread. Le programme est emballé comme le compilateur de la console l'emballe (conteneur `DXBC`, partie `XDAT`, `XBCH`, `FSSM`, flux zlib en blocs stockés), d'après le cadre `corpus` de `crates/larp-shader/options_tests.rs`. Il est traduit dans le processus par `emit::stats::translate`, dans `with_options` d'une valeur `Options::from_vars` qui ne pose que le commutateur de la forme, pour le modèle d'hôte que `viper-lab` prend pour une RX 6700 XT (AMD, RDNA 2, vague maximale 64, limites de tas 999 999 et 606 782).

Ce module donne, une fois par forme : `translator.steps` (8) ; les statistiques du module par genre d'instruction et par appelé, sous `translator.<genre>` (par exemple `translator.select`, `translator.binary`, `translator.tertiary.f32#46` pour `dx.op` FMad, `translator.binary.f32#36` pour FMin) ; `translator.pipeline`, 1 si le pipeline a été créé sur l'adaptateur par `Pipeline::translated` avec la signature racine que la couche lui ferait (données utilisateur en constantes racine à `b0`, vues racine ensuite, tas indexés directement) ; avec `--rga`, `translator.isa.*` et `translator.isa.all.<opcode>`, lus sur `verify/translator-<forme>/`. Les réglages reçoivent `translator.settings_digest` (l'empreinte `Options::digest()`), ou `translator.refused` et sa raison : un échec du module n'empêche pas la forme HLSL d'être chronométrée. Le module n'est pas chronométré : son vrai chemin lit sa vue de sortie dans une table de descripteurs, et il faudrait le tas de descripteurs et les tables de la couche pour le lancer. Les comptes par opcode du module et ceux d'un pas de la forme HLSL devraient se recouper, à 8 pas et aux instructions d'entrée et de sortie près ; un écart dirait que le HLSL ne reproduit pas la forme du traducteur.

Les tests du Mac vérifient que les huit formes donnent huit modules distincts, que le texte de leurs options contient leur commutateur, que `fmad` contient au moins 8 FMad et `mul-add-split` aucun mais au moins 16 opérations binaires, et que `minabs` a au moins 8 sélections de plus que `plain` et au moins 8 FMin, là où `plain` n'en a aucun.

### L5-occupancy

*H5a : un noyau de lectures dépendantes (latence mémoire) prend un temps proportionnel à 1/waves jusqu'à saturation de la bande passante. H5b : un noyau ALU d'ILP ≥ 5 est insensible de 32 à 256 VGPR. Les VGPR sont ceux de RGA, jamais ceux du HLSL ; l'occupation enregistrée est celle qu'ils permettent.*

`live` valeurs entières (16 à 240 par pas de 32), calculées des graines, restent vivantes à travers la boucle parce qu'une branche jamais prise (`state == sentinel`) les modifie toutes ; elles sont repliées dans la sortie. Le corps est `alu` (8 chaînes de multiplications-additions) ou `chase` : chaque thread suit une chaîne aléatoire de 1 Mio (`chase-l2`), 64 Mio (`chase-ic`) ou 512 Mio (`chase-vram`), à partir d'un élément propre au thread. Wave32 imposée, 2 560 groupes de 256 threads, déroulage 4, `isolated`. La chaîne de 512 Mio existe en copie CPU, en tampon de téléversement pendant la copie et en tampon du tas par défaut ; les entrées restent en mémoire toute la session.

À lire : `isa.vgprs` et `isa.waves_per_simd` contre `fit.slope` (ou `fit.ns_per_op`), par corps. ISA : règles communes (aucun scratch : une variante qui déborderait est refusée), wave32, et dans la boucle au moins `unroll` lectures (`buffer_load_dword` ou `global_load_dword`) pour `chase`, au moins `chains × unroll` multiplications-additions pour `alu` ; observés : `buffer_load_dword`, `global_load_dword`, `scratch_*`, `buffer_store_dword`, `s_waitcnt`.

### L6-spill

*H6 : le scratch coûte en proportion de ses octets, près d'accès réussis en L0/L1 ; un noyau qui déborde coûte plus que l'occupation qu'il perdrait à ne pas déborder. Les variantes qui débordent doivent montrer `SCRATCH_MEM` > 0 dans RGA, l'autre 0.*

La charge `pressure` à corps `alu`, wave32 : `fits-240` (240 valeurs vivantes) contre `spills-320`, `spills-400`, `spills-480` (`spill: true`). À lire : `isa.scratch`, `isa.vgprs`, `isa.vgpr_spills` et `fit.slope` de chaque variante contre `fits-240`. ISA : `scratch == 0` pour `fits-240` (avec les règles communes), `scratch >= 1` et wave32 pour les autres, et les multiplications-additions dans la boucle. Le débordement par tableau à indice dynamique n'est pas fait.

### L7-codesize

*H7 : le débit chute quand le corps de boucle dépasse le cache d'instructions (32 Kio par WGP sur RDNA 1 ; non publié pour RDNA 2). `ISA_SIZE` dans RGA dit où le corps le franchit.*

Un corps droit de `n` multiplications-additions (1 024 à 65 536) sur 8 chaînes, dans la boucle ; 2 560 groupes de 64 threads ; `chained:2`. À lire : `fit.ops_per_ns` contre `isa.isa_bytes`. ISA : au moins `n` multiplications-additions dans la boucle.

### L8-memory

*H8a : paliers près de 16 Kio (L0), 128 Kio (L1), 3 Mio (L2) et 96 Mio (Infinity Cache). H8b : latences proches de celles de Navi 21 (L2 environ 66 ns, Infinity Cache environ 156 ns, mémoire vidéo environ 226 ns ; scalaire 17,4 ns). H8c : un parcours séquentiel surestime les succès au-delà d'une capacité, d'où le cycle aléatoire. Une lane suit la chaîne ; la pente sur les itérations, divisée par le déroulage, est la latence d'un accès.*

Un thread, un groupe, une chaîne de pointeurs : chaque élément, tous les 128 octets, contient l'index du suivant, en un seul cycle par tous les éléments, dans un ordre aléatoire (`random`) ou d'adresse (`sequential`). Empreintes de 4 Kio à 128 Mio (la recherche allait jusqu'à 1 Gio). `path: vector` fait dépendre l'index de `WaveGetLaneIndex() & zero`, pour une lecture vectorielle ; `path: scalar` part de `param`, uniforme, pour une lecture scalaire. Déroulage 8, `isolated`. Le HLSL ne dépend que du chemin : deux noyaux pour 216 variantes, les empreintes et les ordres ne changeant que l'entrée.

À lire : `fit.ns_per_op` (ns par accès) contre `footprint_kib`, par chemin et par ordre. ISA : dans la boucle, au moins 8 lectures (`buffer_load_dword` ou `global_load_dword` en vectoriel, `s_buffer_load_dword` ou `s_load_dword` en scalaire) et au moins 8 `s_waitcnt` ; observés : ces cinq opcodes.

### L9-divergence

*H9a : une wave64 dont la moitié des lanes est inactive coûte autant qu'une wave32. H9b : un if/else divergent coûte la somme des deux chemins. La branche doit rester une branche : `s_cbranch_execz` dans RGA.*

Prédicat opaque `((SV_GroupIndex ^ (param >> 16)) & (param & 0xffff)) == 0`, le motif passé dans `param` : `uniform` (tous prennent le `if`), `even` (indices pairs), `half16` et `half32` (blocs alternés de 16 ou de 32), `one-in-64` (un indice sur 64). Les deux côtés font les mêmes chaînes, `mad(x, m, s)` ou `mad(x, m, -s)`. 4 chaînes, déroulage 8, 2 560 groupes de 64 threads, `chained:4`, en wave32 et wave64. `ops_per_iteration` compte un seul côté.

À lire : `fit.ops_per_ns` par motif et par wave. ISA : au moins un `s_cbranch_execz` dans la liste, au moins `2 × chains × unroll` multiplications-additions dans la boucle (les deux côtés), la wave demandée ; observés : `s_cbranch_execz`, `s_cbranch_execnz`, `v_cndmask_b32`, `s_and_saveexec_b32`, `s_and_saveexec_b64`. La lecture uniforme scalaire contre vectorielle (H9c de la recherche) n'est pas faite.

### L10-group-barriers

*H10 dans le groupe : une barrière de groupe autour d'un échange en LDS entre waves coûte en proportion des waves qu'elle attend.*

Chaque itération écrit en LDS, `GroupMemoryBarrierWithGroupSync`, lit la valeur d'un thread situé 32 plus loin, de nouveau la barrière. Groupes de 64, 256 et 1 024 threads, 2 560 groupes, `chained:4`. À lire : `fit.slope` (ns par itération, deux barrières) par taille de groupe. ISA : dans la boucle, au moins un `s_barrier` et au moins une écriture LDS (`ds_write_b32`, `ds_write2_b32` ou `ds_store_b32`) ; observés : `s_barrier`, `ds_write_b32`, `ds_read_b32`, `s_waitcnt`. Si le pilote choisit la wave64, le groupe de 64 tient dans une wave et sa barrière pourrait disparaître : la règle sur `s_barrier` refuserait alors la variante (hypothèse, non vérifiée).

### L10-dispatch-barriers

*H10 entre dispatchs : une barrière UAV entre petits dispatchs coûte une vidange et une montée (quelques µs) ; sans elle, le pilote les recouvre.*

Le noyau vide de L0, en `chained:16` contre `chained-barrier:16` (l'axe `mode`), sur 1 à 256 groupes. À lire : `fit.intercept` et `fit.slope` par mode, par dispatch ; leur différence est le coût d'une barrière. ISA : les règles communes.

### L11-fp16

*H11 : le pilote accepte `-enable-16bit-types` (`Native16BitShaderOpsSupported`) et émet `v_pk_fma_f16`, deux FMA par instruction : deux fois le débit FP32. La sonde FP16 a déjà échoué sur ce pilote.*

`valu` en `fma` contre `fma16` (accumulateurs `float16_t2`, graines à 10 bits de mantisse), 4 et 8 chaînes, wave32 et wave64, `chained:4`. Pour `fma16`, une opération comptée est une instruction empaquetée, donc deux FMA : `fit.ops_per_ns` se double avant de le comparer au FP32. ISA : au moins `chains × unroll` `v_pk_fma_f16` dans la boucle ; observés aussi `v_fma_f16`, `v_fmac_f16`. Un refus de dxc ou de la création du pipeline donne `refused` avec ses mots.

## Validation sur le PC du propriétaire (commandes pour Codex)

Ordre de la première validation : L0, L1, L2, L3, les deux L4, L5, L8, le jeu minimal de la recherche (13.5). Tout se lance dans PowerShell à la racine du dépôt. Rien d'autre ne doit utiliser la carte pendant une passe : ni jeu, ni RGP, ni capture du panneau, ni GPUPerfAPI.

**Préalables.** Un Windows SDK avec `dxc.exe` et `dxil.dll`, comme pour le reste de `viper-probe` ([README](../../../apps/viper-probe/README.md)) : le compilateur est celui que `DXC` nomme, sinon le plus récent des Windows Kits, sinon `dxc` du chemin. RGA, installé par le propriétaire. Le `amdxc64.dll` du pilote installé, à trouver dans le magasin de pilotes. Les autres applications fermées, l'état de Radeon Chill relevé dans Adrenalin et celui de HAGS relevé.

```powershell
$W = 'C:\viper-lab'                                   # dossier de travail de la campagne
New-Item -ItemType Directory -Force $W | Out-Null
$RGA = 'C:\chemin\vers\rga.exe'                       # l'installation du propriétaire
$RDP = 'C:\chemin\vers\RadeonDeveloperPanelCLI.exe'   # pour le mode stable de L1

# amdxc64.dll du pilote installé. S'il y en a plusieurs (pilotes précédents gardés par
# Windows), prendre le plus récent et le dire dans le compte rendu.
Get-ChildItem C:\Windows\System32\DriverStore\FileRepository -Recurse -Filter amdxc64.dll -ErrorAction SilentlyContinue |
  Sort-Object LastWriteTime | Select-Object FullName, LastWriteTime
$AMDXC = '<le chemin retenu>'

# HAGS : HwSchMode vaut 2 activé, 1 désactivé.
$hs = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -ErrorAction SilentlyContinue).HwSchMode
$Hags = switch ($hs) { 2 { 'on' } 1 { 'off' } default { 'unknown' } }
$Chill = 'off'                                        # l'état lu dans Adrenalin : on ou off

# Le mode développeur, lu comme l'outil le lit. Ne pas l'activer : c'est au propriétaire.
$dev = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense -eq 1
```

**Construction, adaptateurs, tests.**

```powershell
cargo build --locked --release -p viper-probe
$P = "target\release\viper-probe.exe"

# La RX 6700 XT en premier, modèle de shader 6.6 ou plus, waves de 32 à 64 lanes.
# Le GPU intégré du 5600G, s'il est actif, figure aussi dans la liste.
& $P adapters | Tee-Object "$W\adapters.txt"

# Les tests de l'outil, dont les deux tests du laboratoire sur WARP, qui disent ce qu'ils trouvent.
cargo test --locked -p viper-probe -- --nocapture 2>&1 | Tee-Object "$W\tests.log"

# Une passe --smoke sur la carte : la plomberie, aucun temps à lire.
& $P experiment L0 --smoke --out "$W\smoke" 2>&1 | Tee-Object "$W\smoke.log"
```

La ligne `adapter:` que chaque passe affiche doit nommer la RX 6700 XT. Sinon, ajouter `--adapter <n>` avec son numéro dans `adapters`.

**Les expériences, en horloge normale.**

```powershell
$tools = @('--rga', $RGA, '--amdxc', $AMDXC, '--condition', "chill=$Chill", '--condition', "hags=$Hags")
foreach ($e in 'L0-timer', 'L1-clock', 'L2-valu-throughput', 'L3-valu-latency',
               'L4-forms-throughput', 'L4-forms-latency', 'L5-occupancy', 'L8-memory') {
  & $P experiment $e @tools --condition clocks=normal --out "$W\$e" 2>&1 | Tee-Object "$W\$e.log"
}
```

**L1 sous d'autres horloges.** Le mode stable du panneau, puis retour au mode normal ; `--gpu-index N` si le panneau voit aussi le GPU intégré. Que le mode tienne après la fin de la commande n'est pas documenté (recherche, 2.2) : le bruit de l'étalon dans cette passe le montrera.

```powershell
& $RDP -m clocks --clock-mode stable
& $P experiment L1-clock @tools --condition clocks=rdp-stable --out "$W\L1-clock-rdp-stable" 2>&1 | Tee-Object "$W\L1-clock-rdp-stable.log"
& $RDP -m clocks --clock-mode normal

# SetStablePowerState, seulement si le mode développeur est déjà actif.
if ($dev) {
  & $P experiment L1-clock @tools --clock dev-stable --out "$W\L1-clock-dev-stable" 2>&1 | Tee-Object "$W\L1-clock-dev-stable.log"
}
```

**À rapporter.** Chaque dossier de sortie entier (`records.jsonl`, `summary.txt`, `rounds.txt`, `plan.json`, `verify/`, `kernels/`), les journaux `*.log`, `adapters.txt` et `tests.log`, le chemin d'`amdxc64.dll` retenu, l'état de Chill et de HAGS, et si le GPU intégré était actif. Une passe qui s'arrête sur une erreur n'a pas de `records.jsonl` : son journal et ses dossiers `kernels/` et `verify/` sont alors le résultat. Les durées des passes ne sont pas connues : aucune n'a été mesurée, et elles dépendent du nombre de variantes, de leurs `timeout_s` et du temps que dxc et RGA prennent par noyau. Le journal les donne (`provenance.duration_s` aussi).

**À regarder d'abord.** Dans tous les dossiers : aucun statut `failed` ; les raisons des `refused` (règles d'ISA, refus de RGA, échantillon de plus de 200 ms) ; les variantes à `isa.pass = 0`. Puis :

| Expérience | Premiers compteurs |
|---|---|
| L0 | `fit.intercept` et `fit.slope` des séries `isolated`, `chained`, `chained-barrier` ; médiane de `stamps/groups=1` ; `timestamp_hz` ; `calibration.drift_ppm` de `idle` |
| L1 | `noise` de `reference` et des variantes, `reference.flagged`, `reference.discarded`, `calibration.drift_ppm`, d'un mode d'horloge à l'autre |
| L2, L3 | `fit.ns_per_op`, `fit.ops_per_ns`, `isa.loop.valu` et `isa.loop.<opcode>` |
| L4 | `isa.loop.valu` divisé par `chains × unroll` pour chaque forme ; `translator.isa.*` et `translator.pipeline` ; `fit.ops_per_ns` et `fit.ns_per_op` |
| L5 | `isa.vgprs`, `isa.waves_per_simd` contre `fit.slope` |
| L8 | `fit.ns_per_op` contre `footprint_kib`, par chemin et par ordre |

Chaque `records.jsonl` est déjà un magasin `viper.run/1` : d'après [resultats.md](resultats.md), `viper-lab results history`, `report`, `dashboard` et `compare` prennent un fichier `.jsonl` ou un dossier, sans importation. Cela n'a pas été essayé sur des enregistrements du laboratoire.

## Ce que la CI doit faire

Le job `windows` lance déjà `cargo test --locked --workspace --no-fail-fast` (avec quelques groupes de `larp-shader` passés), sous une limite de 30 minutes pour l'étape. Il compile `gpu_tests.rs`, donc les deux nouveaux tests :

- `the_measurement_session_times_and_counts_on_warp` ouvre une session sur WARP, affiche la fréquence d'horodatage et celle du compteur, compile le noyau étalon, le valide sur 2 groupes de 2 itérations contre sa référence CPU, affiche les `CSInvocations` comptées, mesure 4 échantillons dans chacun des modes (horodatages seuls, `isolated`, `chained`, `chained-barrier`), chauffe, et vérifie que la calibration avance ;
- `every_experiment_runs_in_smoke_mode_on_warp` lance les 14 expériences en `--smoke` sur WARP, sans RGA, avec `--condition ci=warp-smoke`, et exige que chaque ligne de `records.jsonl` soit un `viper.run/1` bien formé et scellé, qu'aucune variante ne soit `failed` et que chaque expérience ait mesuré quelque chose. Un `refused` est toléré.

Ils ont besoin de dxc, que l'étape « Locate dxc.exe » nomme dans `DXC`, et d'un device WARP au modèle de shader 6.6 ; sans l'un ou l'autre, ils disent « skipped » et passent. Ce qu'ils trouvent va sur la sortie d'erreur en lignes `viper-probe: ...`, lisibles dans le journal sans `--nocapture`. Leur durée sur un runner n'est pas connue. Deux inconnues de WARP les concernent : `[WaveSize]` (les specs `--smoke` l'évitent) et les types 16 bits de L11 (un refus donne `refused`, accepté ; un résultat faux donnerait `failed` et ferait échouer le test).

Le job `portable` teste `viper-probe` : sa boucle ajoute `viper-lab`, `viper-probe` et `viper-census` quand leur `Cargo.toml` existe, soit les 89 tests portables de la crate ; sa liste contient aussi `viper-record`, `viper-trace`, `viper-bench` et `viper-capture`, et il installe z3 avec `LARP_SMT_REQUIRED=1`. Le premier passage de la branche du laboratoire (exécution archived, commit `a1be5eb`) a été vert en entier, mais il précédait la fusion du laboratoire GPU : `viper-probe experiment` et ses deux tests WARP y tournent pour la première fois au second passage, sur la branche entièrement fusionnée, en cours à la rédaction. Aucun job n'a RGA.

## Ce qui n'est pas fait ou pas vérifié

Pas fait :

- AGS et le mode `shader-clock` (conception ci-dessus) ;
- la télémétrie ADLX : ni fréquence, ni température, ni puissance ;
- les compteurs GPUPerfAPI (`CSVALUInsts`, caches), et les captures RGP ;
- la passe de purge pour le cache froid ;
- le corps de bande passante (`stream`) de L5, donc H5c ; la lecture uniforme scalaire contre vectorielle de L9 (H9c) ;
- le débordement de L6 par tableau à indice dynamique ;
- le chronométrage des modules du traducteur, qui demande le tas de descripteurs et les tables de la couche ;
- les comparaisons A/B entre variantes ou entre passes : elles reviennent à `viper-record` et à `viper-lab results` ;
- la conversion en cycles, faute de fréquence.

Pas vérifié :

- rien n'a tourné, ni sur WARP ni sur la carte : la session, les modes, la validation, la chauffe, les rondes et les enregistrements écrits par une vraie session ne sont connus que par le code et le contrôle de types ;
- l'analyseur de RGA n'a lu que des fixtures écrites à la main, l'exécution de RGA qu'un substitut en shell ;
- `[WaveSize]` et les types 16 bits sur WARP ;
- que l'ISA de RGA hors ligne soit celle qu'exécute la carte (recherche, 4) ;
- que `plain` et `mul-add-split`, `fast` et `mul-add-fast` compilent vers le même code ;
- que les enregistrements du laboratoire se lisent par `viper-lab results`.

Écarts avec la conception de [recherche-gpu.md](recherche-gpu.md), section 12 : la commande est `viper-probe experiment`, pas `lab run` ; le format est un JSON lu par `lab::json`, pas le texte `.lab` ; la taille d'un bloc se règle en temps (`block_ms`), pas en nombre d'échantillons ; RGA est appelé directement, pas par `viper-lab backend rga`, et ses verdicts ne sont pas mis en cache ; les sorties sont les enregistrements `viper.run/1` de l'architecture, pas `samples.jsonl` et `summary.json` ; une variante qui n'atteint pas son bruit prend le statut `timeout`, pas `noisy` ; le module du traducteur de L4 est traduit dans le processus, pas lu dans `viper-lab translate --emit`.

## Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | En attente de validation sur la RX 6700 XT |
|---|---|---|---|---|---|
| Session de mesure (`bench.rs`) | oui | non (D3D12) | oui | en cours (second passage de la CI) | oui |
| Modes `isolated`, `chained`, `chained-barrier`, horodatages seuls | oui | non (D3D12) | oui | en cours (second passage de la CI) | oui (L0, L10) |
| Ajustement (pente, ordonnée) | oui | oui | oui | en cours (second passage de la CI) | oui |
| Blocs, chauffe, rondes, arrêt `stdrel` | oui | en partie : taille des blocs, ordre des rondes, règle d'arrêt ; la chauffe et l'enchaînement sont en D3D12 | oui | en cours (second passage de la CI) | oui |
| Criblage par le noyau étalon, dérive de calibration | oui | oui (séries synthétiques) | oui | en cours (second passage de la CI) | oui (L1) |
| Format de spec et plans (`--plan-only`) | oui | oui (14 specs, `--plan-only` exécuté) | oui | en cours (second passage de la CI) | sans objet |
| Enregistrements `viper.run/1` | oui | oui (forme, scellement, relecture) | oui | en cours (second passage de la CI) | oui |
| Générateurs L0 à L11 et références CPU | oui | oui (HLSL bien formé, références ; les tests ne compilent pas le HLSL) | oui | en cours (second passage de la CI) | oui |
| L4 par le traducteur : traduction | oui | oui (8 modules distincts, comptes) | oui | en cours (second passage de la CI) | sans objet |
| L4 par le traducteur : pipeline et RGA | oui | non | oui | en cours (second passage de la CI) | oui |
| Analyseur et règles ISA | oui | oui (fixtures écrites à la main) | oui | en cours (second passage de la CI) | oui (première vraie sortie de RGA) |
| Exécution de RGA | oui | oui (substitut en shell) | oui | non (pas de RGA en CI) | oui |
| Horloge `dev-stable` | oui | non | oui | non (pas de mode développeur en CI) | oui, si le mode développeur est actif |
| Passe de cache froid | non | non | non | non | — |
| AGS | non | non | non | non | — |
| ADLX, GPUPerfAPI | non | non | non | non | — |
| Tests WARP (`gpu_tests.rs`) | oui | non (Windows) | oui | en cours (second passage de la CI) | ils tournent aussi par `cargo test` sur la machine du propriétaire |

« Compilé pour Windows » veut dire contrôlé par `cargo check` pour `x86_64-pc-windows-msvc`, avec des compilateurs C factices pour les dépendances qui en demandent : aucun exécutable Windows n'a été produit ni lancé.
