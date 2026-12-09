# Laboratoire GPU : chronométrage, horloges, compteurs, vérification, microbenchmarks

Recherche du 2026-12-09 pour la phase qui fait de `viper-probe` un laboratoire d'expériences GPU sur la RX 6700 XT du propriétaire (RDNA 2, gfx1031, 40 CU, 12 Go ; CPU Ryzen 5 5600G). Rien n'a été exécuté, compilé ni téléchargé en binaire. Le travail a consisté à lire de la documentation, des articles et du code source public depuis un Mac. Des fichiers source texte de dépôts publics ont été copiés dans le répertoire temporaire de la session pour y faire des recherches.

**Étiquettes.** Mêmes conventions que [l'annexe de recherche](../research-architectures.md), plus une :

- **[V]** vérifié pendant cette session dans une source primaire : documentation de l'éditeur, code source, article. Le lien figure dans la section Sources.
- **[S]** source secondaire seulement : presse, extrait de moteur de recherche.
- **[M]** de mémoire, non vérifié pendant cette session.
- **[NV]** non trouvé ou illisible.
- **[D]** déduction de l'auteur à partir de faits [V]. C'est un raisonnement, pas une mesure.

**Lecture déléguée.** Les sections 8 (PresentMon), 9 (NVBench), 2.3 (ADLX) et 10 (littérature, ISA RDNA 2) reposent pour partie sur deux passes de lecture déléguées. Ces passes ont lu les sources primaires listées en fin de document et en ont rendu compte avec les mêmes étiquettes, qui sont reprises ici telles quelles.

**Citations.** Les sources sont paraphrasées. Les identifiants (fonctions, options, compteurs, champs) sont recopiés tels quels. Les coûts sont donnés en jours-agent et sont des **estimations**.

**Validation.** Chaque fiche dit où se vérifie ce qu'elle propose :

- **Mac** : `cargo test` sans GPU.
- **CI/WARP** : GitHub Actions `windows-latest`, adaptateur logiciel.
- **Carte** : la RX 6700 XT, mesurée par l'agent du propriétaire.

## 0. Synthèse

**Le chronomètre de base est l'horodatage D3D12.**

- C'est une opération de bas de pipeline [V] : la valeur est prise quand tout le travail précédent est terminé. Une paire autour d'un dispatch mesure donc l'intervalle entre la fin du travail qui le précède et la fin du dispatch.
- AMD recouvre les dispatchs successifs quand rien ne l'en empêche [V]. Une barrière d'écriture vers lecture vide le pipeline [V].
- Le laboratoire a donc besoin de deux modes. Le mode **isolé** (barrière, puis horodatage, dispatch, horodatage) mesure une latence de dispatch, coût fixe compris. Le mode **enchaîné** (N dispatchs, une paire autour) mesure un débit.
- Le coût fixe se retire par régression du temps sur la quantité de travail : on rapporte la pente et l'ordonnée à l'origine.

**Trois découvertes pratiques.**

1. Le binaire `rga` rend toujours le code de sortie 0 ([V] `kc_main.cpp`). C'est ce que VIper avait observé quand la signature racine échoue. La réussite se juge sur les fichiers produits et sur la sortie standard.
2. Le Radeon Developer Panel est open source (MIT) [V]. Il fournit une ligne de commande sans interface :
   - capture RGP par dispatch, ce qui convient à `viper-probe`, qui ne présente pas d'image ;
   - modes d'horloge `normal` et `stable` ;
   - « Driver Experiments » ;
   - dans la branche `master`, une API C de capture pilotable depuis Rust [V].
3. GPUPerfAPI (MIT) donne sur RDNA 2 en D3D12 :
   - les instructions VALU, SALU, VMEM et LDS exécutées par work-item ;
   - le taux d'activité des lanes ;
   - les taux de succès des caches L0, L1, L2, scalaire et d'instructions ;
   - les octets lus et écrits en mémoire vidéo.

   Sa limite : seuls les compteurs « discrets » sont pris en charge. Les compteurs de limitation d'occupation n'existent qu'en mode « streaming » [V].

**Horloges dans la cellule.** AGS 6.2+ (MIT) fournit `AmdExtD3DShaderIntrinsics_ShaderClock` et `ShaderRealtimeClock`, deux compteurs 64 bits lisibles dans un shader, avec un pilote 23.1.1 ou plus récent [V]. Leur compatibilité DXC/SM 6.x n'est écrite nulle part. Elle se déduit [D] de ce qu'AGS expose aussi des intrinsèques DXR, qui exigent DXC.

**Pièges propres à cette machine.**

- Le 5600G est un APU. Les outils AMD signalent une erreur de passage en horloge « peak » sur les machines APU + carte AMD, et conseillent de désactiver le GPU intégré dans le BIOS [V].
- RGP n'est pris en charge que sous Windows 11 [V].
- La documentation des Driver Experiments présente la fusion MUL + ADD en FMA comme une optimisation habituelle du compilateur du pilote [V]. VIper a observé l'inverse sur ses sondes, où `v_fmac_f32` est absent ([06](../06-laboratoire.md), 6.4 bis). Un premier écart est donc à trancher : la fusion dépend-elle des drapeaux `fast` du DXIL ?

**Premières expériences.** Chronomètre et horloge, débit et latence VALU, formes émises par le traducteur (garde du produit legacy, fusion mad/fma), occupation par pression de registres, hiérarchie mémoire. Viennent ensuite le débordement, la taille de code (cache d'instructions), la divergence et les barrières. Les détails sont en 12.10.

## 1. Chronométrer en D3D12

### 1.1 Requêtes d'horodatage

**Problème.** Obtenir le temps d'exécution GPU d'un dispatch ou d'une suite de dispatchs, sans outil externe, sur la carte comme sur WARP.

**Fonctionnement** [V, documentation Microsoft « Timing », « Queries », `ResolveQueryData`].

- **Types de tas.** Les files directe et de calcul utilisent `D3D12_QUERY_HEAP_TYPE_TIMESTAMP`. La file de copie utilise `D3D12_QUERY_HEAP_TYPE_COPY_QUEUE_TIMESTAMP`, seulement si `D3D12_FEATURE_DATA_D3D12_OPTIONS3::CopyQueueTimestampQueriesSupported` le permet.
- **Pas de début.** Un horodatage n'a pas de `BeginQuery` : le runtime le refuse. Seul `EndQuery` s'applique.
- **Résolution.** `ResolveQueryData` écrit un `UINT64` de ticks par requête dans un tampon en état `D3D12_RESOURCE_STATE_COPY_DEST`, à un décalage multiple de 8 octets.
- **Requête non terminée.** La résoudre est un comportement indéfini : blocage ou retrait du device possible. La couche de débogage le signale.
- **Conversion.** Le tick se convertit avec `ID3D12CommandQueue::GetTimestampFrequency` (Hz, par file). Microsoft demande le calcul en virgule flottante.
- **Comparabilité.** Deux horodatages d'une même liste de commandes sont toujours comparables. Deux horodatages de listes différentes ne le sont qu'en état d'alimentation stable. Une comparaison n'a pas de sens si le GPU a été au repos entre les deux : c'est l'ancienne requête « disjointe » de D3D11, supprimée en D3D12.

**Pertinence pour VIper.** C'est le chronomètre commun à la carte et à WARP, sans dépendance nouvelle. La couche s'en sert déjà en jeu sous `LARP_CARD_TIMES`, dont la relecture coûte du temps d'image ([14](../14-soumission-anticipee.md)).

**Réutilisable tel quel.** L'API Windows, par le crate `windows` déjà présent dans l'espace de travail.

**À adapter.** Dans `viper-probe` :

- un tas de 2 × (échantillons par liste) requêtes ;
- une résolution unique en fin de liste vers un tampon de relecture ;
- la conversion en nanosecondes.

**Coût (estimation).** 1 jour-agent avec les deux modes de 1.2.

**Limites.**

- Sémantique de bas de pipeline (1.2).
- Rien n'est documenté sur l'interaction avec les barrières [V, MJP].
- La fréquence de tick d'AMD n'a pas été trouvée. 100 MHz est un souvenir [M] ; il faut la lire à l'exécution.

**Validation.**

- **Mac** : conversion ticks → ns et statistiques sur des ticks synthétiques.
- **CI/WARP** : le chemin complet. Les files directe et de calcul prennent toujours en charge les horodatages [V], WARP compris [D]. Les durées mesurées sur WARP ne disent rien de la carte.
- **Carte** : fréquence, coût d'une paire vide, comparaison des modes isolé et enchaîné (expérience L0).

### 1.2 Ce que mesure une paire d'horodatages

**Problème.** Savoir ce qu'on mesure vraiment : un dispatch seul, un recouvrement, une vidange de pipeline ?

**Fonctionnement.**

- **Bas de pipeline.** [V Microsoft] Un horodatage est pris au moment où le GPU a fini tout le travail précédent : c'est une opération « bottom of pipe ».
- **Définitions de GPUPerfAPI** [V, table gfx103] :
  - `GPUTime` va du bas de pipeline de la commande précédente au bas de pipeline de celle-ci ;
  - `ExecutionDuration` va du haut de pipeline (entrée de la commande) à son bas de pipeline ;
  - aucune des deux ne compte le temps passé en parallèle avec d'autres commandes.
- **PIX** [V] affiche par défaut des intervalles EOP→EOP (fin à fin). Il ne montre les intervalles TOP→EOP qu'en dépliant les recouvrements.
- **Observations de M. Pettineo** (série « Breaking Down Barriers », partie 6) [V] :
  - l'API ne dit rien du comportement des horodatages vis-à-vis des barrières, et selon le constructeur un horodatage synchronise ou non ;
  - sans barrière, AMD recouvre complètement les soumissions successives ;
  - une barrière d'écriture vers lecture se traduit par une vidange complète du pipeline chez les trois constructeurs ;
  - son propre chronométrage passait par des écritures du shader en mémoire visible du CPU. Il le jugeait cohérent avec les horodatages et avec PIX, sans garantie.

**Modèle de travail** [D]. Soit P le travail soumis avant TS0 et D le dispatch mesuré.

- **Sans barrière.** D peut commencer avant que P ait fini. TS0 est écrit à la fin de P et TS1 à la fin de D. TS1 − TS0 = fin(D) − fin(P), ce qui sous-estime la durée de D s'il y a recouvrement.
- **Avec barrière UAV globale avant TS0.** P est vidé avant le lancement de D. TS1 − TS0 ≈ lancement + montée en charge + exécution + vidange de D. C'est une latence de dispatch, coût fixe compris.
- **N dispatchs identiques sans barrière entre eux.** (TS1 − TS0) / N tend vers le débit stationnaire, recouvrement compris.
- **Retrait du coût fixe.** On fait varier la quantité de travail (nombre de groupes, ou tours de boucle dans le shader), on ajuste t(N) = a + b·N, et on rapporte a (coût fixe) et b (coût par unité). C'est la manière robuste de séparer « latence » et « débit » au niveau du dispatch.

**Pertinence.** Sans ce modèle, un A/B entre deux variantes de shader peut mesurer leur recouvrement avec le voisin plutôt que leur coût. Les petits dispatchs, où le coût fixe domine, sont les plus exposés.

**Réutilisable.** Rien de plus que l'API.

**À adapter.**

- Les deux modes ;
- la barrière UAV globale (`D3D12_RESOURCE_BARRIER_TYPE_UAV` sans ressource) ;
- le balayage de N et la régression.

**Coût (estimation).** Inclus en 1.1, plus 0,5 jour pour la régression.

**Limites.**

- La vidange par barrière est elle-même un coût, compté dans a.
- Le comportement exact du pilote AMD pour un horodatage sans barrière n'est pas documenté [NV]. Il se mesure (L0).

**Validation.** **Carte** seulement : comparer isolé, enchaîné et pente sur un même noyau. La pente doit être la même dans les trois cas si le modèle est juste.

### 1.3 Fréquence, calibration CPU-GPU, file de copie

**Problème.**

- Convertir les ticks en temps.
- Relier les instants GPU aux instants CPU, par exemple pour la latence entre `ExecuteCommandLists` et le début d'exécution.
- Chronométrer les copies.

**Fonctionnement** [V Microsoft].

- `ID3D12CommandQueue::GetClockCalibration` lit presque simultanément le compteur d'horodatage GPU de la file et `QueryPerformanceCounter`.
- Microsoft avertit que sur certains matériels le compteur d'horodatage GPU s'arrête quand le GPU est au repos, ce qui fait dériver la corrélation. Il recommande `SetStablePowerState` en développement.
- Les compteurs ne sont pas directement liés à la fréquence des processeurs. Ce sont des ticks d'horodatage.
- La file de copie a son propre type de tas et sa propre fréquence, et sa prise en charge est optionnelle.

**Pertinence.**

- La latence de soumission intéresse la soumission anticipée ([14](../14-soumission-anticipee.md)).
- Les copies intéressent le chemin des téléversements.
- Pour les microbenchmarks de shaders, seule la fréquence compte.

**Réutilisable.** API Windows.

**À adapter.** Recalibrer juste avant chaque bloc mesuré. Ne jamais interpoler sur un repos du GPU.

**Coût (estimation).** 0,5 jour-agent.

**Limites.**

- Dérive au repos [V].
- La prise en charge des horodatages sur la file de copie d'AMD n'a pas été trouvée [NV] ; il faut l'interroger à l'exécution.

**Validation.**

- **CI/WARP** : plomberie.
- **Carte** : dérive au repos contre dérive en charge sur 60 s (L0).

### 1.4 Statistiques de pipeline

**Problème.** Compter ce qui a réellement été lancé.

**Fonctionnement** [V].

- `D3D12_QUERY_TYPE_PIPELINE_STATISTICS` exige `BeginQuery` et `EndQuery` dans la même liste.
- Ces requêtes ne sont disponibles que sur les listes directes.
- La structure renvoyée contient `CSInvocations`.

**Pertinence.** C'est un contrôle de cohérence bon marché : le nombre de threads exécutés est-il celui qu'on croit ? Il ne dit rien des instructions : un shader vidé par le compilateur garde ses invocations.

**Réutilisable.** API.

**À adapter.** Une requête autour d'un échantillon de validation, hors des échantillons chronométrés.

**Coût (estimation).** 0,25 jour-agent.

**Limites.**

- File directe seulement.
- Le coût de la requête sur la mesure n'est pas connu [NV] ; c'est pourquoi elle reste hors du chronométrage.

**Validation.** **CI/WARP** et **Carte** : `CSInvocations` = groupes × threads par groupe.

## 2. Horloges : stabiliser et enregistrer

Le temps d'un noyau limité par le calcul est proportionnel à la fréquence du cœur. Sur RDNA 2 celle-ci varie avec la charge, la puissance et la température. Un A/B n'a de sens que si l'horloge est constante pendant l'A/B, ou si elle est mesurée et que les résultats sont ramenés en cycles.

### 2.1 `ID3D12Device::SetStablePowerState`

**Problème.** Supprimer la variation de fréquence pendant le profilage.

**Fonctionnement** [V Microsoft].

- C'est une aide de développement qui ne fonctionne qu'en mode développeur de Windows. Hors de ce mode, l'appel provoque le **retrait du device**.
- L'état stable fixe en général les horloges à une valeur nettement inférieure à celle d'un usage normal, et cela pour tout le système.
- Microsoft demande de recouper en conditions réelles toute conclusion tirée dans cet état.
- [S, NVIDIA via moteur de recherche] Chez NVIDIA, l'appel verrouille le cœur à sa fréquence de base, pas la mémoire.
- [S, blog M. Ropert 2026] L'outil `SetStablePowerState.exe` garde l'état tant qu'il tourne.
- L'effet sur une Radeon n'est documenté nulle part [NV].

**Pertinence.** Moyenne. C'est le seul levier natif de D3D12, mais son effet sur la RX 6700 XT est inconnu.

**Réutilisable.** API.

**À adapter.**

- Un drapeau `--clock dev-stable` désactivé par défaut, comme Microsoft le demande.
- Vérifier le mode développeur avant l'appel, pour éviter le retrait du device.

**Coût (estimation).** 0,25 jour-agent.

**Limites.**

- Fréquence imposée inconnue.
- La mémoire est peut-être non verrouillée [NV pour AMD].
- Modifie l'état du système entier.

**Validation.** **Carte** : fréquence relevée par ADLX (2.3) et débit de l'étalon (12.5) avec et sans l'appel (expérience L1).

### 2.2 Modes d'horloge du pilote AMD : Radeon Developer Panel et GPUPerfAPI

**Problème.** Fixer l'horloge par un moyen qu'AMD documente.

**Fonctionnement.**

- **Radeon Developer Panel 3.5.1 (MIT)** [V] :
  - Le mode « Normal » laisse le pilote ajuster la fréquence ; AMD précise que deux profils d'une même application peuvent alors différer fortement.
  - Le mode « Stable » fait tourner le GPU à une fréquence fixe plus basse.
  - Pendant une capture RGP, le mode passe en « peak ».
  - En ligne de commande : `RadeonDeveloperPanelCLI -m clocks --clock-mode normal|stable [--gpu-index N]`.
  - Dans la branche `master`, l'API C `RdpCaptureApi.h` expose `get_gpu_clock_modes`, `query_gpu_current_clock_mode` et `set_gpu_current_clock_mode` [V].
- **GPUPerfAPI** [V `gpa_opencontext.rst`] :
  - Par défaut, `GpaOpenContext` passe en « Profiling Clocks » : des fréquences stables, tenables en puissance et en température, avec le rapport cœur/mémoire conservé autant que possible.
  - Les bits `kGpaOpenContextClockModeNoneBit` (ne rien changer), `...PeakBit` (crête, qui peut encore baisser sous contrainte), `...MinMemoryBit` et `...MinEngineBit` choisissent un autre mode.
  - Problème connu : après de nombreuses sessions ou une sortie anormale, le mode ne pouvait plus être réglé. Un correctif dans le pilote noyau est attendu à partir d'Adrenalin 26.7.1 [V].
  - Sous Linux, l'équivalent est `power_dpm_force_performance_level` [V].

**Pertinence.** Forte. Ce sont les seuls modes fixes documentés par AMD pour cette carte.

Deux conséquences [D] :

- Une session GPA modifie l'horloge par défaut. Les passes de compteurs et les passes chronométrées ne sont comparables que dans le même mode. Il faut ouvrir GPA avec `ClockModeNone` et fixer le mode soi-même, ou ne comparer que des passes de même nature.
- Le mode ne revient pas forcément à la normale après un plantage (problème connu de GPA). Le laboratoire doit relever le mode au début de chaque session et le rétablir à la fin.

**Point machine** [V, notes de version RDP 3.5.1]. Sur une machine qui combine un APU AMD et une carte AMD, une erreur de passage en horloge « peak » peut apparaître. AMD recommande de désactiver le GPU de l'APU dans le BIOS. Le Ryzen 5 5600G a un GPU intégré [M] : la machine du propriétaire est dans ce cas, sauf si le GPU intégré est déjà désactivé. Le panneau ne capture qu'un GPU AMD à la fois [V].

**Réutilisable.**

- La ligne de commande, appelée depuis un script PowerShell de campagne.
- L'API C (MIT), par FFI. Le guide indique qu'un seul symbole est exporté (`RdpCaptureGetFnTable`) et que tout passe par une table de fonctions. Le chargement se fait par `LoadLibrary`/`GetProcAddress`, déjà accessibles par le crate `windows` [D].

**À adapter.**

- Relevé et rétablissement systématiques du mode.
- Un seul contexte de capture peut exister par système. L'initialisation échoue si le panneau ou le service tourne déjà [V].

**Coût (estimation).**

- 0,5 jour-agent par la ligne de commande.
- 2 jours-agent par l'API C.

**Limites.**

- Les fréquences du mode « Stable » ne sont pas publiées [NV].
- On ne sait pas si le mode tient après la fermeture de la ligne de commande [NV].
- L'API C est absente des notes de version 3.5.1 : elle n'est peut-être pas encore livrée [V absence].

**Validation.** **Carte** : ADLX et l'étalon dans chaque mode (L1).

### 2.3 ADLX, et ADL avant elle

**Problème.** Enregistrer, pendant une mesure, la fréquence du cœur et de la mémoire, la température, la puissance et l'utilisation.

**Fonctionnement** [V, lecture déléguée des en-têtes et du manuel].

- **Distribution.** SDK MIT. L'API est écrite en C++, avec un miroir C en tables virtuelles. Le runtime `amdadlx64.dll` est livré avec le pilote et exporte `ADLXInitialize`, `ADLXQueryFullVersion` et `ADLXTerminate`.
- **Métriques.** `IADLXGPUMetrics` fournit : horodatage (ms), utilisation (%), `GPUClockSpeed` et `GPUVRAMClockSpeed` (MHz), températures (bord, point chaud, admission), puissance GPU et carte, ventilateur, VRAM et tension. Chaque métrique a son `IsSupported*`.
- **Lecture ponctuelle.** `GetCurrentGPUMetrics` est lent et convient à une lecture isolée.
- **Relevé continu.** Il passe par `StartPerformanceMetricsTracking` et `GetGPUMetricsHistory(début, fin)`. L'historique couvre 50 à 100 s. L'intervalle d'échantillonnage se règle, mais ses bornes ne se lisent qu'à l'exécution [NV pour les valeurs].
- **Réglage manuel.** `IADLXManualGraphicsTuning2` fixe une fréquence minimale et maximale. Rien n'est documenté sur la persistance ni sur les privilèges requis.
- **Rust.** Le crate `adlx` (Traverse Research) est en alpha 0.0.0-alpha.1, sous MIT d'après son badge. Sa branche principale enveloppe les métriques et l'historique, pas le réglage [V].
- **ADL, le prédécesseur.** En-têtes MIT. L'exemple OD8 règle `OD8_GFXCLK_FMIN`/`FMAX` [V].
- **PresentMon** lit la télémétrie AMD par ADL/PMLog, sans ADLX. Ses sources sont `PMLOG_CLK_GFXCLK`, `PMLOG_CLK_MEMCLK`, `PMLOG_ASIC_POWER`, `PMLOG_TEMPERATURE_EDGE`, `PMLOG_INFO_ACTIVITY_GFX` et `PMLOG_THROTTLER_STATUS` [V].

**Pertinence.** Forte pour **enregistrer**. Pour **régler**, le réglage manuel modifie un paramètre persistant de la carte. C'est un changement de configuration système qui revient au propriétaire, pas au laboratoire.

**Réutilisable.**

- Les en-têtes C (MIT), avec leur avis de licence.
- Le crate `adlx`, à vendre ou à suivre. Il est en alpha et sa construction docs.rs n'est pas garantie.

**À adapter.**

- FFI minimale : initialisation, services de mesure, historique.
- Repli silencieux si la DLL est absente : WARP, CI.

**Coût (estimation).** 1,5 jour-agent.

**Limites.**

- La période minimale est inconnue [NV].
- La fréquence relevée est échantillonnée, pas par dispatch.
- On ne sait pas si `GPUClockSpeed` est la fréquence effective ou la consigne [NV].

**Validation.**

- **Mac** : compilation sous `cfg(windows)` seulement.
- **CI/WARP** : chemin de repli.
- **Carte** : recouper ADLX, l'étalon et l'incrustation Adrenalin (L1).

### 2.4 Autres moyens : PIX, Chill, compteurs Windows, GPUView, TDR

- **PIX** [V, lecture déléguée]. Depuis la version 2208.10, PIX propose des états d'alimentation GPU pour ses captures. AMD et Intel y définissent leurs propres états, et PIX signale quand un état demandé n'a pas pu être tenu. Cela vaut pour les captures rejouées dans PIX, pas pour `viper-probe`.
- **Radeon Chill.** Il réduit la fréquence d'image quand l'écran bouge peu [S]. ADLX permet de lire et de couper `IADLX3DChill` [V]. Le laboratoire doit relever son état dans les métadonnées.
- **Compteurs Windows « GPU Engine ».** Ils viennent de VidSch et VidMm [V]. Grossiers, de l'ordre de la seconde [M] : utiles comme contrôle de cohérence seulement.
- **GPUView / WPT** [V]. Il montre les tampons DMA et les trous de file, en analyse manuelle. Il sert pour un trou inexpliqué, pas pour l'automatisation.
- **TDR** [V Microsoft]. Par défaut, le GPU a 2 s (`TdrDelay`) pour honorer une préemption. Au-delà, Windows réinitialise le pilote. Ces clés de registre sont réservées au développement de pilotes. Le laboratoire doit garder chaque liste de commandes bien en dessous : moins de 200 ms par liste [D].

## 3. AMD GPU Services (AGS) : intrinsèques et horloges dans le shader

**Problème.** Mesurer dans le shader, en cycles, ce qu'un horodatage de file ne peut pas isoler : latence d'une chaîne dépendante, latence par accès d'une chasse de pointeurs, durée par wave. Accéder aux intrinsèques AMD.

**Fonctionnement** [V `amd_ags.h` et `ags_shader_intrinsics_dx12.hlsl` 6.3.1, doc AGS].

- **Licence.** MIT, version 6.3.1.
- **Création du device.** Il se crée par `agsDriverExtensionsDX12_CreateDevice`, après `agsInitialize`. AGS déclare cet appel obligatoire pour accéder aux extensions DX12.
- **Bits pris en charge.** `AGSDX12ReturnedParams::extensionsSupported` dit ce que le pilote accepte. Les bits `intrinsics16`, `intrinsics17` et `intrinsics19` couvrent ReadFirstLane, ballot, réductions de wave, etc. Le bit `getWaveSize` est disponible à partir de 20.5.1, le bit `shaderClock` à partir de 23.1.1.
- **Informations sur la carte.** `AGSDeviceInfo` donne `coreClock` et `memoryClock` (MHz « à 100 % de puissance »), `numCUs` et `asicFamily` (`AGSAsicFamily_RDNA2`).
- **Liaison C.** Les fonctions sont déclarées en `extern "C"` avec `AMD_AGS_API`, sans convention d'appel particulière sur les fonctions exportées.
- **Côté shader.** L'en-tête HLSL code chaque intrinsèque comme un `InterlockedCompareExchange` sur un `RWByteAddressBuffer` réservé (`register(u0, space2147420894)`, surchargeable par `AMD_EXT_SHADER_INTRINSIC_UAV_OVERRIDE`). Le pilote reconnaît ce motif.
- **Horloges.**
  - `AmdExtD3DShaderIntrinsics_ShaderClock()` (opcode `0x1f`) rend un `uint2` en deux phases : le 64 bits d'un compteur monotone qui revient à zéro. Ses unités ne sont pas définies et peuvent varier. Sa valeur n'est pas forcément uniforme dans un dispatch.
  - `AmdExtD3DShaderIntrinsics_ShaderRealtimeClock()` (opcode `0x20`) rend une horloge temps réel cohérente sur tout le GPU, d'unités non définies.
  - Les deux sont des barrières au déplacement de code.
- **Exigences documentées.** Modèle de shader 5.1. Interdiction de compiler sans optimisation (`/Od`). Strictness (`/Ges`) pour FXC.
- **DXC.** Rien n'est dit sur DXC ni sur SM 6.x [NV]. Une compatibilité se déduit [D] : AGS 6.0 a ajouté un « hit token » de ray tracing DXR pour RDNA 2, et DXR ne se compile qu'avec DXC.

**Ce que ces horloges sont probablement sur RDNA 2** [D, à vérifier].

- **`ShaderClock` correspond à `s_memtime` ou à `s_getreg_b32 SHADER_CYCLES`.**
  - Le guide ISA RDNA 2 dit en préface que `S_MEMTIME` est remplacé par `s_getreg_b32 … SHADER_CYCLES`. Sa table d'opcodes liste pourtant encore `S_MEMTIME` (64 bits) [V délégué].
  - `SHADER_CYCLES` est un compteur de 20 bits, valable pour des écarts au sein d'une wave seulement [V délégué]. Il revient à zéro au bout d'environ 0,4 ms à 2,5 GHz [D].
  - LLVM a rétabli `s_memtime` pour gfx1030 et préfère depuis 2024 `s_memtime` pour `readcyclecounter` sur GFX10 [V délégué, PR 80211].
- **`ShaderRealtimeClock` correspond à `s_memrealtime`.** C'est un compteur 64 bits indépendant de la fréquence du cœur. Sa fréquence vaut 100 MHz selon la documentation Rust de `core::arch::amdgpu`, mais 27 MHz selon libgomp (GCC) : elle est donc à étalonner [V délégué].
- **Attente des lectures.** Ces lectures passent par la mémoire scalaire. Un `s_waitcnt lgkmcnt(0)` doit séparer la lecture de son usage [V délégué].

**Pertinence pour VIper.** Forte pour les expériences de latence (L3, L8) : elle supprime le coût fixe du dispatch au lieu de l'estimer par régression. Elle sert aussi d'horloge indépendante pour l'étalon (12.5) : le rapport des écarts `ShaderClock` / `ShaderRealtimeClock` donne la fréquence du cœur pendant la mesure, si `ShaderClock` compte des cycles du cœur [D].

**Réutilisable tel quel.**

- `amd_ags.h` et `ags_shader_intrinsics_dx12.hlsl` (MIT) : à vendre avec leur avis de licence. Le MIT est compatible avec la GPL-3.0-or-later [M].
- La DLL AGS : la manière de l'obtenir sans télécharger de binaire en CI reste à décider [NV : présence des sources de la DLL dans le dépôt non vérifiée].
- Le crate `amd-ext-d3d` (MIT) enveloppe l'interface de marqueurs RGP du pilote (`IAmdExtD3DDevice1`). Il sert à nommer les expériences dans une capture RGP. Sa construction docs.rs 0.4.1 a échoué [V].

**À adapter.**

- FFI Rust sur `amd_ags_x64.dll`, chargée dynamiquement.
- Création du device par AGS quand l'option est demandée, sinon chemin actuel.
- Pour chaque noyau, une variante HLSL sans AGS (macro). Sur WARP, ou si le bit `shaderClock` est absent, l'intrinsèque serait un vrai atomique sur une UAV non liée [D].
- La signature racine des variantes AGS déclare l'UAV réservée.

**Coût (estimation).** 2 jours-agent, plus une session sur la carte.

**Limites.**

- Unités non définies : il faut étalonner contre les horodatages D3D12 et ADLX.
- Le compteur de cycles est peut-être de 20 bits seulement.
- Ces horloges ne sont comparables qu'au sein d'une wave [V délégué pour SHADER_CYCLES].
- RGA compile hors ligne, sans device AGS. On ne peut donc probablement pas vérifier par RGA l'instruction émise pour l'intrinsèque [D]. Seule la vue ISA de RGP, sur une capture, la montre (section 5).

**Validation.**

- **Mac** : rien au-delà de la compilation.
- **CI/WARP** : repli sans AGS.
- **Carte** :
  - le bit `shaderClock` ;
  - le code machine réel dans RGP ;
  - la largeur effective : si la moitié haute reste à zéro et que la moitié basse dépasse 2^20, ce n'est pas `SHADER_CYCLES` [D] ;
  - le rapport des deux horloges dans deux modes d'horloge (L0, L1).

## 4. Radeon GPU Analyzer (RGA) en ligne de commande, mode DX12

**Problème.**

- Voir le code machine que le compilateur du pilote produit pour un DXIL donné, sans exécuter.
- Compter VGPR, SGPR, scratch et LDS.
- Vérifier que l'opération mesurée est bien présente.

**Fonctionnement** [V, sources RGA 2.15 du 2026-10-06 : `kc_parse_cmd_line.cpp`, `kc_cli_commander_dx12.cpp`, `kc_utils.cpp`, `kc_main.cpp`, `rg_dx12_backend.cpp` ; articles GPUOpen]. Licence MIT.

- **Mode `-s dx12`.** Il suit le chemin de compilation d'une vraie application D3D12. Il passe par l'extension privée `IAmdExtD3DShaderAnalyzer` du pilote, chargée par `AmdExtD3DCreateInterface`.
- **Hors ligne.** `--offline` suppose qu'aucune carte AMD n'est présente. `--amdxc <amdxc64.dll>`, utilisable seulement avec `--offline`, remplace le compilateur livré avec RGA par la DLL donnée, par exemple celle du pilote installé. `viper-lab backend rga --amdxc` le fait déjà et enregistre l'empreinte BLAKE3 de la DLL ([06](../06-laboratoire.md), 6.1).
- **Entrées de calcul.**
  - `--cs` (HLSL), `--cs-entry`, `--cs-model`, ou `--cs-blob` (DXIL ou DXBC compilé) ;
  - signature racine par `--rs-bin`, `--rs-hlsl` ou `--rs-macro` (`rootsig_1_1` par défaut) ;
  - `--dxc <dossier>` et `--dxc-opt`/`--dxc-opt-file` pour la compilation frontale.
- **Sorties.**
  - `--isa` (désassemblage) ;
  - `-a/--analysis` (statistiques CSV) ;
  - `--livereg` et `--livereg-sgpr` (registres vivants), qui exigent `--isa` ;
  - `--cfg` et `--cfg-i` (graphe de flot par bloc ou par instruction) ;
  - `-b` (binaire) et `--elf-dis` (désassemblage du binaire ELF de pipeline) ;
  - `--line-numbers` ;
  - `--session-summary` : un fichier XML qui regroupe ISA, statistiques, registres vivants et CFG de toute la session (nouveau en 2.15).
- **Options cachées.** `--parse-isa` écrit un CSV qui découpe chaque instruction en opcode et opérandes. `--csv-separator` change le séparateur.
- **Colonnes du CSV de statistiques, dans l'ordre :**
  1. `DEVICE`
  2. `SCRATCH_MEM`
  3. `THREADS_PER_WORKGROUP`
  4. `WAVEFRONT_SIZE`
  5. `AVAILABLE_LDS_BYTES`
  6. `USED_LDS_BYTES`
  7. `AVAILABLE_SGPRs`
  8. `USED_SGPRs`
  9. `SGPR_SPILLS`
  10. `AVAILABLE_VGPRs`
  11. `USED_VGPRs`
  12. `VGPR_SPILLS`
  13. dimensions de groupe X, Y, Z
  14. `ISA_SIZE`

  Une valeur inconnue s'écrit « N/A » (`na_or`). `viper-lab` lit déjà cette table (`isa.rs`, test `statistics_as_a_table_are_read`).
- **Analyse des registres vivants** [V, article GPUOpen]. Une ligne par instruction donne le numéro, le nombre de VGPR vivants, puis un symbole par registre : `:` vivant non utilisé, `^` écrit, `v` lu, `x` lu et écrit. Le résumé final a la forme `Maximum # VGPR used N, # VGPR allocated: M`. L'analyse suppose que chaque branche peut être prise et ne couvre que les VGPR.

**Modes d'échec** [V, sources].

- **Code de sortie inutilisable.** `main` se termine par `return 0` quelle que soit l'issue. C'est l'explication du comportement observé par VIper (« 0 sans listing quand la signature racine échoue »).
- **Erreurs sur la sortie standard.** Les messages `Error: failed to generate ISA disassembly for`, `Error: failed to generate resource usage statistics for`, `Error: no supported target device provided` et `Failed` y sont écrits.
- **Signature racine obligatoire.** Un pipeline de calcul exige une signature racine valide [V article DX12].
- **Fichiers nommés par RGA.** RGA nomme lui-même ses fichiers (`<asic>_<nom>_<étage>.<ext>`). `viper-lab` donne donc un dossier par programme.
- **Deux compilateurs.** Le compilateur livré avec RGA et celui du pilote installé diffèrent. VIper a déjà vu des couvertures différentes entre les deux modes ([06](../06-laboratoire.md), 6.4 bis).

**Ce qui se vérifie automatiquement** [D, à partir des sorties ci-dessus].

- Présence et nombre d'opcodes donnés, dans la boucle chaude. La boucle se repère par les étiquettes et les `s_cbranch_*` arrière, ou par le CFG.
- Absence de scratch : `SCRATCH_MEM` = 0, `VGPR_SPILLS` = 0, pas d'instruction `scratch_*` ni de `buffer_*` sur la ressource de scratch.
- `USED_VGPRs`, d'où l'occupation théorique : W = min(16, ⌊1024/⌈V⌉₁₆⌋) en wave32 et ⌊512/⌈V⌉₈⌋ en wave64 ([annexe](../research-architectures.md), A3).
- `WAVEFRONT_SIZE` égal à celui demandé par `[WaveSize]`.
- `s_waitcnt` présent entre une lecture et son usage dans une chasse de pointeurs.
- `s_cbranch_execz` présent plutôt qu'un `v_cndmask` dans une expérience de divergence.
- Chargements scalaires (`s_load_*`, `s_buffer_load_*`) contre chargements vectoriels (`buffer_load_*`, `global_load_*`).

**Pertinence.** Indispensable. C'est la seule preuve hors exécution que le compilateur n'a pas supprimé ou replié le travail mesuré.

**Réutilisable tel quel.**

- `viper-lab backend rga` (invocation, empreinte de la DLL, lecture de l'ISA et des statistiques).
- Le fichier `.rootsig` que `viper-probe` écrit déjà à côté de chaque blob ([11](../11-campagne-de-mesure.md)).

**À adapter.**

- Les règles « attendu » par expérience.
- La recherche de la boucle chaude.
- Un verdict qui ignore le code de sortie : succès seulement si l'ISA existe, n'est pas vide et contient `s_endpgm`, si le CSV porte les en-têtes attendus, et si la sortie standard ne contient ni `Error:` ni `Failed`.
- Lecture du CSV par nom de colonne, pas par position.
- Éventuellement, lecture du XML de session pour se passer de l'analyse du texte.

**Coût (estimation).** 1,5 jour-agent.

**Limites.**

- Les colonnes du CSV de `--parse-isa` n'ont pas été trouvées [NV].
- RGA compile avec une signature racine et des états qui peuvent différer de l'exécution réelle. L'ISA d'exécution peut donc différer de celle de RGA (registres utilisateur, heuristique de taille de wave) [D].
- Les intrinsèques AGS ne se vérifient probablement pas hors ligne (section 3).

**Validation.**

- **Mac** : analyseurs sur des sorties RGA d'exemple, en fixtures.
- **CI** : RGA avec son compilateur livré, s'il est installé sur le runner. Cela demande une décision du propriétaire, car c'est un binaire à obtenir.
- **Carte** : compilateur installé, et comparaison avec l'ISA de RGP pour une variante par famille de noyaux.

## 5. Radeon GPU Profiler (RGP) et Radeon Developer Panel (RDP)

**Problème.**

- Voir ce que la carte a fait pendant un dispatch : durée réelle, occupation des waves, latence par instruction, compteurs de cache.
- Voir l'ISA effectivement exécutée.

**Fonctionnement** [V, manuel RGP 2.7.1, dépôts RGP et RDP, notes de version RDP 3.5.1].

**Prise en charge.**

- **Matériel et systèmes.** RGP prend en charge D3D12 et Vulkan sur RX 5000 à 9000, sous **Windows 11** (et Ubuntu 24.04 pour Vulkan).
- **Profils de calcul pur.** Les applications D3D12 de calcul pur donnent des profils « non fondés sur l'image ». Certaines vues de vue d'ensemble leur manquent.

**Capture par le panneau.**

- Modes `Frame`, `Draw` ou `Dispatch` (N dispatchs consécutifs).
- Capture automatique par plage de dispatchs ou par minuterie.
- Option `Enable instruction tracing`.
- Option `Collect counters` : compteurs de cache, et de ray tracing sur RX 6000+.
- Taille du tampon SQTT.
- Option `Enable shader instrumentation`.

**Ligne de commande `RadeonDeveloperPanelCLI`.**

- `-m profiling|raytracing|memory|crash|clocks`, `-p <nom de processus>`, `-o <fichier>`.
- `-a/--rgp-auto-capture frame[:N]|dispatch[:début[:nombre]]` et `--rgp-auto-capture-delay`.
- `--rgp-capture-mode default|frame|draw|dispatch` et `--rgp-render-op-count`.
- `--rgp-instruction-tracing`, `--rgp-counter-collection`, `--rgp-shader-instrumentation` et `--rgp-sqtt-buffer-size`.
- `--driver-experiment`, `--list-experiments` et `--system-info` (système d'exploitation, pilote, CPU, GPU).
- Le service a aussi une version sans interface, `RadeonDeveloperServiceCLI`.

**Données d'un événement.**

- La « Duration » va du début du premier shader à la fin du dernier, trous compris. Le « Work duration » ne compte le recouvrement qu'une fois.
- Pour chaque étage : VGPR et SGPR (utilisés, et alloués entre parenthèses), LDS, occupation théorique.
- L'ISA, et la source HLSL si les informations de débogage sont chargées.

**Instruction timing.**

- Pour chaque instruction d'un shader : latence moyenne d'émission (jusqu'à l'émission suivante), nombre d'exécutions et coût relatif.
- Les barres sont colorées selon ce qui a caché l'attente (VALU, SALU/SMEM) ou non.
- Données matérielles, sans recompilation ni instrumentation.
- **Une seule shader engine contribue.** Un événement de peu de waves peut n'avoir aucune donnée.

**Compteurs dans RGP.**

- Les compteurs de cache demandent RDNA 1+, les compteurs de ray tracing RDNA 2+.
- Les conflits de banc LDS et les compteurs mémoire demandent **RDNA 3+**. Ils ne sont donc pas disponibles dans RGP sur la RX 6700 XT, mais GPUPerfAPI les a (section 7).
- Problème connu sur RDNA 2 : dans de rares cas, toutes les données de compteurs manquent ; le panneau propose alors de recapturer.

**Horloge.** Elle passe en « peak » pendant la capture (2.2).

**Format et code source.**

- **Code fermé.** Le dépôt `radeon_gpu_profiler` ne contient que la documentation et les notes de version [V]. Il n'y a ni commande d'export des données temporelles en CSV, ni format `.rgp` publié [V : absent de la documentation].
- **Rédacteur de Mesa.** Mesa écrit des fichiers `.rgp` (`ac_rgp.c`/`ac_rgp.h`, MIT). On y lit la structure par enregistrements :
  - événements de file (horodatages CPU et GPU par soumission) ;
  - calibration d'horloge ;
  - base des objets de code (registres, scratch, LDS, taille de wave par shader) ;
  - corrélation des PSO et données SQTT.
- **Décodeur SQTT.** Décoder les traces de threads SQTT est la partie difficile. Le décodeur d'AMD `rocprof-trace-decoder` est publié sous MIT dans `ROCm/rocm-systems` ; l'ancien dépôt, déprécié, était un binaire sous CLUF. Il annonce les Radeon 6000 [V]. Qu'il lise les blocs SQTT d'un fichier RGP n'a pas été vérifié [NV].
- **API C de capture du RDP** (branche `master`, MIT) [V] :
  - activer la fonctionnalité de profilage ;
  - choisir l'application par filtre ;
  - `profiling.begin_trace()` ;
  - recevoir les octets du `.rgp` par rappel.

  Un outil maison peut donc déclencher une capture autour d'une expérience précise.

**Pertinence pour VIper.**

- C'est l'outil qui répond aux questions ouvertes U3 et U4 du [08](../08-feuille-de-route.md) : régime et occupation réelle.
- Dans le laboratoire, il sert au diagnostic : où la latence se concentre (`s_waitcnt` ou VALU), quelle ISA a vraiment tourné, comment l'occupation évolue dans le temps.
- Pas à l'automatisation : pas de lecteur ouvert des durées.
- La capture par dispatch sans interface lève la réserve du [08](../08-feuille-de-route.md) (X8) pour `viper-probe`. Qu'elle s'attache à `larp.exe` reste à voir.

**Réutilisable tel quel.**

- La ligne de commande, en script.
- Le crate `amd-ext-d3d` (MIT), pour des marqueurs nommés.
- La structure du rédacteur Mesa, comme documentation.

**À adapter.**

- Un script de capture par expérience (`-p viper-probe --rgp-capture-mode dispatch -a dispatch:<début>:<n> --rgp-instruction-tracing`).
- Un indice de dispatch stable : `viper-probe` doit pouvoir rejouer une variante seule.
- La comparaison manuelle de l'ISA RGP avec l'ISA RGA.

**Coût (estimation).**

- 0,5 jour-agent pour la ligne de commande et le mode rejouable.
- 2 jours-agent pour l'API C (optionnel).
- L'analyse SQTT automatique (lecteur `.rgp` et décodeur) dépasse 10 jours-agent avec une issue incertaine [D]. Elle n'est pas recommandée.

**Limites.**

- Windows 11 exigé : la version de Windows du propriétaire est à confirmer.
- Horloge « peak » pendant la capture : on ne compare que des rapports.
- Une seule shader engine pour le timing par instruction.
- On ne sait pas si la ligne de commande exige que le service tourne [NV].
- Erreur d'horloge « peak » possible avec l'APU (2.2).

**Validation.** **Carte** seulement :

- une capture d'un dispatch de `viper-probe` ;
- l'ISA comparée à RGA ;
- la latence `s_waitcnt` d'une chasse de pointeurs comparée à L8.

## 6. Radeon Memory Visualizer (RMV)

**Problème.** Voir où vivent les allocations (mémoire vidéo ou système, tas, résidence) et leurs évolutions.

**Fonctionnement** [V dépôt]. La trace est capturée par le panneau (mode `memory`, instantanés). RMV prend en charge D3D12 et Vulkan, RX 5000 à 9000, sous Windows 11. Le dépôt est sous MIT et contient l'interface et aussi un **analyseur et un backend open source** (`source/parser`, `source/backend`). La prise en charge de SAM (Smart Access Memory) est mentionnée pour RX 6000 et plus.

**Pertinence.** Faible pour les microbenchmarks. Elle sert une fois pour confirmer que les tampons de test sont en mémoire vidéo, que le tampon de relecture est en mémoire système, et qu'aucune éviction n'a lieu pendant une campagne. Pour le jeu, elle pourrait servir aux questions de mémoire, hors de cette phase.

**Réutilisable.** L'outil, et l'analyseur MIT s'il fallait un jour un relevé automatique.

**À adapter.** Rien pour l'instant.

**Coût (estimation).** 0,25 jour-agent d'usage manuel.

**Limites.** Windows 11. Trace manuelle.

**Validation.** **Carte**.

## 7. GPUPerfAPI (GPA)

**Problème.** Lire les compteurs matériels d'AMD autour d'un dispatch, depuis l'application.

**Fonctionnement** [V, README, `graphics_counter_tables_gfx103.rst`, `gpa_opencontext.rst`, `gpa_begincommandlist.rst`, `counters.rst` ; licence MIT d'après l'API GitHub].

**Couverture.**

- Vulkan, D3D12, D3D11 et OpenGL ; Windows et Linux.
- GPU de Graphics IP 10 et plus, donc RDNA 2.
- Pilote Windows 20.11.2 ou plus récent.
- Le dossier `source/third_party/AmdDxExt` montre que la voie D3D12 passe par une extension du pilote AMD. Elle est donc absente sous WARP [D].

**API C.**

- `GpaInitialize`, puis `GpaOpenContext` (avec les bits d'horloge de 2.2, et `kGpaOpenContextEnableHardwareCountersBit` pour les compteurs bruts).
- `GpaCreateSession(kGpaSessionSampleTypeDiscreteCounter)`.
- `GpaEnableCounter` ou `...ByName`, puis `GpaGetPassCount`.
- Pour chaque passe : `GpaBeginCommandList(session, passe, ID3D12GraphicsCommandList*, kGpaCommandListPrimary, …)`, `GpaBeginSample`, le travail, `GpaEndSample`, `GpaEndCommandList`.
- Puis `GpaIsSessionComplete` et `GpaGetSampleResult`.
- `GpaGetFuncTable` existe pour un chargement dynamique.

**Passes multiples.** Un ensemble de compteurs peut exiger plusieurs passes. Il faut alors rejouer le même travail à chaque passe.

**Types d'échantillons.** AMD ne prend en charge que les compteurs « discrets ». Les autres types existent sans support.

**Compteurs gfx103 utiles au laboratoire** (tous « Discrete », sauf mention) :

| Groupe | Compteurs |
|---|---|
| Temps | `GPUTime` (BOP→BOP), `ExecutionDuration` (TOP→BOP), `ExecutionStart`, `ExecutionEnd`, `GPUBusy`, `CSBusy`, `CSTime` |
| Calcul | `CSThreadGroupsLaunched`, `CSWavefrontsLaunched`, `CSThreadsLaunched`, `CSVALUInsts`, `CSSALUInsts`, `CSVFetchInsts`, `CSSFetchInsts`, `CSVWriteInsts`, `CSLDSInsts` (moyennes par work-item, dépendantes du flot de contrôle), `CSVALUUtilization` (part des lanes actives), `CSALUStalledByLDS`, `CSLDSBankConflict` et `...Cycles` |
| Caches | `L0CacheHit`, `L1CacheHit` et `L2CacheHit` avec les comptes de requêtes, de succès et d'échecs ; `ScalarCacheHit` ; `InstCacheHit` et `InstCacheMissCount` ; conflits d'étiquette L0 |
| Mémoire | `FetchSize`, `WriteSize`, `MemUnitBusy`, `MemUnitStalled`, `WriteUnitStalled`, `LocalVidMemBytes` (Infinity Cache ou mémoire vidéo), `PcieBytes` |
| Occupation | `WaveOccupancyPct` et `CSLimitedByVgpr`, `...Lds`, `...Scratch`, `...Barriers`, `...ThreadGroupLimit` : **Streaming seulement**, donc hors du type pris en charge |

**Problèmes connus.**

- Les compteurs sont une ressource globale. Sous Windows, un mutex nommé sérialise les processus.
- `CSLDSBankConflict` peut sortir jusqu'à 30 fois trop haut sur RX 6700M en D3D11.
- Problème de mode d'horloge (2.2).
- Les bundles D3D12 ne fonctionnent pas.

**Pertinence pour VIper.** Forte, pour deux raisons.

1. **Vérification dynamique.** `CSVALUInsts` × threads se compare au nombre statique d'instructions VALU de la boucle (RGA) multiplié par les tours de boucle. Cela attrape un repli que RGA n'aurait pas montré, par exemple une boucle dont le compte de tours devient constant [D].
2. **Régime.** Taux de succès des caches, `FetchSize`, `MemUnitStalled` et `CSVALUUtilization` disent si un noyau est limité par la mémoire, par le calcul ou par la divergence. C'est U3 du [08](../08-feuille-de-route.md), pour les noyaux synthétiques d'abord.

**Réutilisable tel quel.** L'API C (MIT) et les tables de compteurs. Les formules des compteurs dérivés sont dans `source/auto_generated/public_counter_compiler_input_files`.

**À adapter.**

- FFI Rust par chargement dynamique de la DLL D3D12 de GPA. Le nom `GPUPerfAPIDX12-x64.dll` est de mémoire [M].
- La boucle de passes, qui rejoue la liste de commandes. `viper-probe` est déterministe, ce qui la rend facile [D].
- Ouvrir le contexte avec le bit d'horloge choisi par la session.
- Repli propre hors carte AMD.

**Coût (estimation).** 3 jours-agent.

**Limites.**

- Pas de compteurs d'occupation en mode discret.
- Compteurs moyennés par work-item.
- Multi-passes.
- Modifie l'horloge par défaut.
- AMD seulement.
- La compatibilité avec un device créé par AGS n'est pas documentée [NV].

**Validation.**

- **Mac** : compilation.
- **CI/WARP** : `GpaOpenContext` doit échouer proprement.
- **Carte** : sur un noyau à N `v_fmac_f32` connus, `CSVALUInsts` doit valoir N × tours + prologue.

## 8. PresentMon

**Problème.** Mesurer les temps d'image d'une application qui présente : intervalle entre présents, temps GPU actif, latence d'affichage.

**Fonctionnement** [V, lecture déléguée, v2.6.1 du 2026-12-04, MIT (Intel)].

- **Source des données.** PresentMon suit des fournisseurs ETW : DxgKrnl, DXGI, D3D9, Win32k, DWM, et Direct3D12 pour les compilations de PSO seulement.
- **Droits.** Il faut appartenir au groupe « Performance Log Users » ou être administrateur.
- **Colonnes CSV 2.x.**
  - `MsBetweenPresents`, `MsBetweenDisplayChange`, `MsUntilDisplayed` ;
  - `MsGPUBusy` (au moins un moteur exécute du travail du processus) et `MsGPUWait` ;
  - `MsCPUBusy`, `MsCPUWait`, `MsInPresentAPI` ;
  - `MsGPULatency`, `MsGPUTime`, `MsAnimationError`, `DisplayLatency`, `PresentMode`, etc.
- **Une ligne par image présentée.** Une application qui ne présente jamais ne produit aucune ligne [D].
- **HAGS.** Avec l'ordonnancement GPU accéléré par le matériel, les métriques d'exécution GPU sont moins précises.
- **Service et API.** Un service et une API C (`PresentMonAPI2`, `pmOpenSession`, `pmPollDynamicQuery`, etc.) existent. Leur télémétrie se règle entre 50 et 5 000 ms. Côté AMD, elle passe par ADL/PMLog : fréquence du cœur, puissance, températures, indicateurs de limitation.

**Pertinence.**

- **Nulle pour `viper-probe`**, qui ne présente pas.
- **Réelle pour le jeu.** Elle donne un contrôle indépendant de `play.log`, et `MsGPUBusy` recoupe les temps de carte de `LARP_CARD_TIMES` ([07](../07-protocole-de-mesure.md), [14](../14-soumission-anticipee.md)).

**Réutilisable.**

- La console, telle quelle.
- La logique de `PresentData` (MIT), si un jour il fallait lire DxgKrnl soi-même [D].

**À adapter.** Un script de campagne pour le jeu, hors de cette phase.

**Coût (estimation).**

- 0,5 jour-agent pour le jeu.
- 0 pour le laboratoire.

**Limites.**

- Une ligne par présent.
- Moins précis sous HAGS.
- Télémétrie à 50 ms au mieux.

**Validation.**

- **Mac** : lecture de CSV d'exemple.
- **Carte** : une session de jeu comparée à `play.log`.

## 9. NVIDIA NVBench : méthode

**Problème.** Mesurer des noyaux CUDA proprement :

- balayage de paramètres ;
- arrêt quand le bruit est assez bas ;
- cache froid ou chaud ;
- détection du bridage d'horloge ;
- sorties comparables entre versions.

**Fonctionnement** [V, lecture déléguée du README, de la documentation et des sources ; dernier commit 2026-12-04 ; licence Apache-2.0 avec exceptions LLVM].

**Axes.**

- Types : int64, int64 en puissances de deux, float64, chaîne et type.
- Le produit cartésien complet est mesuré. Aucun axe « zippé » sur la branche principale.
- Surcharge en ligne de commande : `-a Nom=v`, `=[a,b]`, `=[début:fin:pas]`, `Nom[pow2]=…`.
- `state.skip("raison")` pour exclure une configuration.

**Mesures.**

- **« Cold ».** Le L2 est vidé avant chaque échantillon en écrivant (`cudaMemsetAsync`) un tampon de la taille du L2.
- **« Batch ».** Lancements enchaînés, temps total.

**Ordre d'un échantillon froid.**

1. Vidage du L2, puis synchronisation.
2. Le chrono CPU démarre.
3. Un noyau bloquant retient le flux.
4. Sonde de fréquence de début, puis événement CUDA de début.
5. Lancement du noyau mesuré.
6. Événement CUDA de fin, puis sonde de fréquence de fin.
7. Le flux est débloqué, puis synchronisé.
8. Le chrono CPU s'arrête.

**Critère d'arrêt `stdrel`, par défaut.**

- Le bruit est l'écart-type relatif, calculé à partir de 5 échantillons.
- L'arrêt n'est possible qu'après au moins `min-samples` (10) échantillons et `min-time` (0,5 s) de temps mesuré cumulé.
- On arrête quand le dernier bruit passe sous `max-noise` (0,5 %).
- Repli pour noyaux bruités : au-delà de 64 valeurs de bruit, on vérifie tous les 16 échantillons si l'écart-type de l'historique du bruit est sous 5 % de sa moyenne.
- `timeout` à 15 s.
- Un critère `entropy` (pente de l'entropie des échantillons) et un critère par nombre d'échantillons existent aussi.

**Bridage.**

- Un petit noyau lit le temps global et `clock64` avant et après chaque échantillon, d'où la fréquence effective.
- Un échantillon sous 75 % de la fréquence par défaut est rejeté, puis le programme attend 0,05 s, et davantage si les rejets se répètent.
- `--lgc` verrouille les horloges (fréquence de base conseillée).

**Sorties.**

- Markdown, CSV et JSON (schéma 1.0.0 : `meta`, `devices`, `benchmarks[].states[].summaries[]` avec des étiquettes comme `nv/cold/time/gpu/mean`, `.../median`, `.../stdev/relative`, `nv/cold/sm_clock_rate/mean`).
- « jsonbin » : échantillons bruts.

**Comparaison.**

- `nvbench_compare.py` déclare SAME si l'écart est inférieur au plus petit des deux bruits.
- `nvbench_compare_robust` s'appuie sur la médiane et l'intervalle min–q3.

**Pertinence et transposition** [D sauf mention].

| Élément NVBench | Équivalent D3D12/RDNA 2 |
|---|---|
| Événements CUDA | horodatages de 1.1, mode isolé ou enchaîné |
| Noyau bloquant | inutile : enregistrer toute la liste avant `ExecuteCommandLists`, ou faire attendre la file sur une barrière (`ID3D12CommandQueue::Wait`) que le CPU signale après soumission |
| Vidage du L2 | passe d'écriture puis de lecture sur un tampon plusieurs fois plus grand que L2 + Infinity Cache (3 Mo + 96 Mo, [annexe](../research-architectures.md) A2), par exemple 512 Mio. La politique d'allocation de l'Infinity Cache en écriture n'est pas connue [M], d'où la lecture. La taille se valide par la courbe de latence de L8 |
| Sonde `clock64`/temps global | `ShaderClock`/`ShaderRealtimeClock` d'AGS (section 3), sinon noyau étalon (12.5) |
| Seuil de bridage à 75 % de la fréquence par défaut | trop lâche pour des écarts de quelques pour cent ; signaler au-delà de 3 % d'écart à la médiane de session, rejeter au-delà de 10 % (12.5) |
| `stdrel` et ses défauts | transposables tels quels (statistiques pures) |
| JSON à étiquettes | même forme, étiquettes `viper/...`. Les scripts de comparaison de NVBench restent des outils séparés, sans mélange de licences |

**Réutilisable.**

- La méthode et les défauts numériques.
- Le schéma JSON comme modèle.
- Le code lui-même n'est pas nécessaire. Apache-2.0 est compatible avec la GPL-3.0 [M] si on en copiait.

**Coût (estimation).** Inclus dans le format et l'exécuteur (12.2, 12.3).

**Limites.** NVBench ne mélange pas les variantes en rondes alternées. La dérive lente de l'horloge biaise donc un A/B mesuré A puis B [D]. Le laboratoire alterne (12.3).

**Validation.** **Mac** : critères d'arrêt et comparaison sur des séries synthétiques (bruit gaussien, dérive, bimodalité).

## 10. Littérature et pratique des microbenchmarks GPU

Chaque fiche est courte, faute de code à reprendre. Les règles qui en sortent sont rassemblées en 10.7.

### 10.1 Wong et al., « Demystifying GPU Microarchitecture through Microbenchmarking » (ISPASS 2010, GT200)

**Problème.** Mesurer la microarchitecture cachée d'un GPU : pipelines, divergence, barrières, caches, TLB.

**Fonctionnement** [V délégué, pages 1 à 8 lues].

- **Chronométrage.** Lecture du registre d'horloge dans le noyau. Les valeurs restent en registres jusqu'à la fin. Une lecture coûte 28 cycles. Le compteur avance à la moitié de la fréquence des shaders et est propre à chaque TPC, donc non comparable entre TPC.
- **Premier tour écarté.** Il est jeté pour éviter les échecs du cache d'instructions.
- **Latence et débit.** Latence mesurée avec un seul thread sur une chaîne d'opérations dépendantes. Débit mesuré avec des blocs de 512 threads. Le pipeline n'est saturé qu'à partir de 8 warps.
- **Chasse de pointeurs.** Motif calculé sur l'hôte. Tailles de cache, lignes et associativité déduites des marches de la courbe latence/empreinte, en supposant LRU sans préchargement.
- **Code machine vérifié.** Les auteurs l'ont vérifié avec decuda, PTX étant jugé non représentatif.
- **Divergence.** Chaîne de `if` sur `tid == c[k]`, avec `c` lu en mémoire.
- **Barrière.** C'est une instruction ; elle synchronise des warps, pas des threads.

**Pertinence.** La méthode de base. Elle transpose directement : latence = une wave, une chaîne ; débit = beaucoup de waves, flux indépendants ; vérification au niveau du code machine (RGA au lieu de decuda).

**Réutilisable.** La méthode. Le code n'a pas été trouvé [NV].

**Coût.** 0.

**Limites.** Ancienne architecture NVIDIA : aucun chiffre ne transpose.

**Validation.** Sans objet.

### 10.2 Mei et Chu, « Dissecting GPU Memory Hierarchy through Microbenchmarking » (TPDS 2017, arXiv 1509.02308)

**Problème.** La chasse de pointeurs classique suppose des ensembles égaux, un adressage régulier et LRU. Ces hypothèses tiennent rarement sur GPU, et la latence moyenne seule ne suffit pas.

**Fonctionnement** [V délégué, pages 1 à 6].

- **Chasse « fine ».** Un thread enregistre la latence **de chaque accès** et l'indice visité en mémoire partagée, qui ne perturbe pas le cache de données.
- **Préchauffage.** Un premier tour charge les données.
- **Placement du chrono.** Le second chrono ne doit pas pouvoir partir avant la fin de la lecture : l'écriture de l'indice dépend de la lecture et précède le second chrono.
- **Coût du chrono.** Mesuré à part et soustrait.
- **Inférence en quatre étapes.**
  1. Capacité.
  2. Taille de ligne.
  3. Nombre d'ensembles.
  4. Politique de remplacement : périodique pour LRU, apériodique sinon.

**Pertinence.** La forme exacte de L8 avec horloge AGS : latence par accès en LDS, puis histogramme. Elle distingue des politiques non LRU, qui sont probables sur RDNA : Chips and Cheese a dû passer à un motif aléatoire à cause de la politique de remplacement d'AMD (10.5).

**Réutilisable.** La méthode. Le code est publié par les auteurs, licence non trouvée [NV].

**Coût.** Compris dans L8.

**Limites.** Il faut une horloge dans le shader : AGS, à valider.

**Validation.** **Carte**.

### 10.3 Jia et al., Volta (arXiv 1804.06826) et Turing T4 (arXiv 1903.07486)

**Problème.** Mesurer les latences d'instructions que le compilateur cache.

**Fonctionnement** [V délégué, pages choisies].

- **Réécriture binaire.** Les auteurs ont rétro-conçu l'encodage SASS et réécrit les binaires.
- **Latence fixe.** On réduit le compteur d'attente d'une instruction jusqu'au résultat faux ; la dernière valeur correcte est la latence.
- **Latence variable.** Encadrement par des lectures d'horloge, moins la latence connue du consommateur.
- **Chiffres Volta.** 4 cycles pour la plupart des opérations entières et FP32, 28 cycles pour un succès L1, environ 193 pour un succès L2.
- **T4.** Le rapport traite de l'effet du bridage sous limite de puissance.

**Pertinence.** Faible. On ne peut pas réécrire l'ISA AMD que le pilote produit. L'équivalent est « HLSL ou DXIL → ISA du pilote → inspection → itération ».

**Réutilisable.** Rien.

**Coût.** 0.

**Limites.** NVIDIA.

**Validation.** Sans objet.

### 10.4 Ampere (arXiv 2208.11174) et Hopper (arXiv 2402.13499, 2501.12084)

**Problème.** Mêmes questions sur des architectures récentes, avec quelques apports de méthode.

**Fonctionnement** [V délégué].

- **Ampere.**
  - Une lecture d'horloge 32 bits a inséré une barrière de dépendance d'environ 33 cycles ; il faut lire l'horloge en 64 bits. Deux lectures d'horloge consécutives coûtent 2 cycles.
  - La première instruction mesurée est anormalement lente ; on en met au moins trois.
  - Une lecture doit avoir un consommateur dépendant avant le chrono de fin.
- **Hopper.**
  - Latences moyennées sur plus d'un million d'accès, et classement par k-moyennes pour séparer les populations (L2 proche ou lointain).
  - Débit calculé sur la durée et non en cycles, la fréquence étant **surveillée** plutôt que verrouillée.
  - Puissance mesurée en régime établi.
  - Des opérandes nuls ou aléatoires changent la puissance et la fréquence.
  - Calculs ajoutés après les lectures pour que le compilateur ne les supprime pas.
  - Code sous GPL-3.0 (`HPMLL/NVIDIA-Hopper-Benchmark`).

**Pertinence.** Apports transposables :

- horloge 64 bits (`uint2` d'AGS) ;
- plusieurs instructions par mesure ;
- consommateur dépendant ;
- regroupement des latences multimodales (L2 / Infinity Cache / mémoire vidéo) ;
- données aléatoires non dénormales ;
- régime thermique établi avant les mesures de débit.

**Réutilisable.** La méthode. Le code Hopper est sous GPL-3.0, compatible, mais écrit en CUDA : rien à reprendre.

**Coût.** 0.

**Limites.** NVIDIA.

**Validation.** Sans objet.

### 10.5 Mesures publiques d'AMD RDNA

**Problème.** Avoir des valeurs de référence RDNA 2 et des noyaux éprouvés.

**Fonctionnement** [V délégué sauf mention].

**`clamchowder/Microbenchmarks`** (code de Chips and Cheese, Apache-2.0).

- Les tests GPU (`GpuMemLatency/`) sont en **OpenCL** : latence globale, scalaire, constante, LDS et texture ; bande passante ; atomiques ; débit d'instructions FP32, FP16 et FP64.
- Chronométrage à l'horloge murale de l'hôte (milliseconde). Le nombre d'itérations s'adapte jusqu'à un temps cible, et la latence retenue est le minimum de 5 répétitions.
- **Noyau de débit.** Huit accumulateurs `float4` indépendants, opérande initial lu en mémoire locale (opaque), somme finale écrite.
- **Noyau de latence.** Une chaîne dépendante `v0 = v7 + acc * v0` de 32 opérations par tour.
- **Chasse vectorielle ou scalaire.** L'indice de départ dépend de la lane pour forcer le chemin vectoriel ; il est uniforme par groupe pour obtenir des chargements scalaires.
- **Mise à jour du test de latence.** Passage à un cycle aléatoire construit par l'algorithme de Sattolo, la politique de remplacement d'AMD gardant de bons taux de succès sous un pas fixe. Boucle déroulée par 10.
- **Piège signalé.** Si le compilateur voit qu'une valeur lue est uniforme dans la wave, il passe par le chemin scalaire.

**Chiffres RDNA 2** (6800 XT / 6900 XT, pas de 6700 XT trouvée) :

| Mesure | Valeur | Source |
|---|---|---|
| Cache scalaire | 17,4 ns | [V] |
| L2 depuis L0 | ≈ 66 ns | [V paraphrasé] |
| Infinity Cache | ≈ 156 ns | [V] |
| Mémoire vidéo (6900 XT) | ≈ 226 ns | [V paraphrasé] |
| LDS | ≈ 19,5 ns, identique en mode CU et WGP | [V] |
| Waves par SIMD | jusqu'à 16 | [V] |
| Réciproque | quart de débit | [V] |
| Multiplication entière 32 bits | environ un quart du débit FP32 | [V] |
| FP64 | 8 opérations par cycle par WGP, soit 1/16 du FP32 | [V], ratio [D] |
| FP32 dépendant (RDNA 3) | latence de 5 cycles | [V] |

- Les courbes elles-mêmes, publiées en images, n'ont pas pu être lues [NV].
- Pour leurs analyses par cycle, les auteurs ont verrouillé les horloges à 1 GHz.

**`sebbbi/perftest`** (D3D11, HLSL, MIT).

- L'adresse est combinée à un masque lu dans un cbuffer et toujours nul à l'exécution.
- Le résultat n'est écrit que derrière une condition jamais vraie (`writeIndex != 0xffffffff`).
- Sur GCN, une adresse uniforme devient un chargement scalaire. La section Navi est vide.

**Thèse UC Riverside « The MALL is Open »** (déc. 2025, MI300/MI250X, contrôle sur RX 7900 XT).

- Chasse en un seul thread, condition uniforme qui route vers le pipeline scalaire.
- Chaque accès est encadré par `s_memtime`, avec `s_waitcnt lgkmcnt(0)` explicite, et le placement est vérifié dans l'assembleur.
- Les lectures vectorielles exigent de l'assembleur en ligne.
- Empreinte de 2 Kio à 8 Gio ; médiane par point.

**Article académique sur la latence d'instructions RDNA 2 grand public :** aucun trouvé [NV].

**Pertinence.** Forte.

- Les chiffres de Navi 21 sont la prédiction de L8 : mêmes blocs, bus plus étroit sur Navi 22.
- Les noyaux OpenCL sont la meilleure référence de forme pour les noyaux HLSL.
- Les deux pièges (passage scalaire, politique non LRU) sont à vérifier.

**Réutilisable.**

- La structure des noyaux (Apache-2.0 et MIT, compatibles avec la GPL-3.0 [M]), à réécrire en HLSL plutôt qu'à copier.
- Les valeurs, comme prédictions.

**À adapter.** OpenCL → HLSL/DXC. Chronométrage hôte → horodatages D3D12, plus AGS.

**Coût.** Compris dans L2, L3 et L8.

**Limites.** Pas de 6700 XT. Courbes illisibles. Mesures par chronométrage hôte.

**Validation.** **Carte** (L8).

### 10.6 RDNA 2 : guide ISA et architecture

**Problème.** Connaître les règles d'émission pour prédire ce qu'un noyau doit atteindre et vérifier les mesures.

**Fonctionnement** [V délégué : guide ISA RDNA 2 de novembre 2020, copie docs.amd.com, environ 30 pages sur 291 ; présentation GPUOpen « RDNA Architecture » ; pages GPUOpen « Occupancy explained » et « RDNA performance guide ». Le livre blanc RDNA 2019 et les pages amd.com étaient illisibles].

**Émission.**

- Un SIMD32 émet une instruction par cycle.
- 5 cycles de latence sont exposés, avec vérification de dépendance matérielle, et d'autres waves peuvent les combler.
- Une instruction wave64 s'exécute en deux passes wave32. Une moitié dont l'EXEC est nul est sautée, sauf pour les opérations VALU qui écrivent un SGPR ou VCC.
- Un WGP n'atteint 100 % d'ALU qu'avec au moins 128 threads et beaucoup de parallélisme d'instructions.

**Transcendantes.** Quart de débit, comme sur GCN. Les instructions non transcendantes peuvent s'exécuter en parallèle.

**Aléas et attentes.**

- `S_NOP` n'est pas nécessaire à la correction, mais le compilateur insère des parades à des aléas documentés par Mesa.
- Compteurs : `vmcnt` (lectures et atomiques avec retour), `vscnt` (écritures, décrémenté quand la donnée atteint le L2), `lgkmcnt` (LDS, mémoire scalaire, messages).
- Les lectures scalaires reviennent dans le désordre : seul `lgkmcnt(0)` est sûr.

**Horloges.** Voir la section 3 : `S_MEMTIME`, `SHADER_CYCLES` (20 bits, au sein d'une wave), `S_MEMREALTIME` (64 bits, indépendante des modes d'alimentation).

**Registres et occupation.**

- 1 024 VGPR physiques par SIMD32, au plus 256 par wave ; une wave64 compte double.
- Allocation par blocs de 16 VGPR en wave32 et de 8 en wave64.
- 16 emplacements de wave par SIMD sur RDNA 2.
- Tableau d'occupation dans l'[annexe](../research-architectures.md) A3.
- AMD prévient qu'une occupation plus élevée peut aussi dégrader les performances (caches).

**LDS.**

- 128 Kio par WGP, au plus 64 Kio par groupe, allocation par blocs.
- Bancs : le guide ISA en compte 64, le guide de performance 32, probablement 32 par moitié de WGP [D].

**Caches** (chiffres RDNA 1, RX 5700 XT) : L0 2 × 16 Kio par WGP (ligne 128 o), L1 128 Kio par shader array, cache scalaire 16 Kio par WGP, **cache d'instructions 32 Kio par WGP**. Navi 22 : L2 3 Mo, Infinity Cache 96 Mo ([annexe](../research-architectures.md) A2).

**Taille de wave.** Le pilote choisit en général wave32 pour le calcul et wave64 pour les pixels. `[WaveSize(N)]` (SM 6.6) impose la taille.

**Flot de contrôle.** Il passe par l'ALU scalaire ; les lanes inactives traitent l'instruction comme un NOP. Le compilateur retire les barrières inutiles.

**Pertinence.** Ce sont les prédictions des premières expériences (12.10).

**Réutilisable.** Les faits.

**Coût.** 0.

**Limites.**

- Lecture partielle du guide.
- Chiffres de cache RDNA 1 non republiés pour RDNA 2.
- Livre blanc illisible.

**Validation.** **Carte** (L2, L3, L5, L7, L8).

### 10.7 Règles pour les shaders synthétiques

Ces règles sont tirées de 10.1 à 10.6 [D, sauf mention]. Chaque règle est vérifiée par RGA (section 4) et, sur la carte, par `CSVALUInsts` (section 7).

**Latence (chaîne dépendante).**

- Une seule wave (un groupe de 32 ou 64 threads, une seule lane utile).
- Chaque résultat alimente le suivant ; corps déroulé (au moins ×10, [V] clamchowder) pour amortir la boucle scalaire.
- Au moins trois instructions par mesure ([V] Ampere).
- Mesure par horloge AGS au sein de la wave, sinon par pente sur le nombre de tours.
- Statistique : **minimum** ou médiane basse ([V] clamchowder).

**Débit (flux indépendants).**

- K accumulateurs indépendants par lane (8 × `float4` chez clamchowder [V]).
- Waves en nombre : au moins 40 CU × 2 SIMD × 16 waves au total, dispatch de 64 groupes ou plus par CU.
- Sur RDNA 2, une wave seule n'émet à chaque cycle que si K ≥ 5 ; sinon il faut plusieurs waves par SIMD, avec la condition K × waves/SIMD ≥ 5 [D de 10.6].
- Compter les FLOP sur l'ISA, pas sur le HLSL.

**Balayage d'occupation.**

- Garder vivantes, à travers la boucle, N valeurs opaques consommées à la sortie.
- Lire `USED_VGPRs` dans RGA et en déduire les waves par SIMD par la formule.
- Ne jamais déduire les VGPR du HLSL.

**Débordement.**

- Au-delà de 256 valeurs vivantes par lane, ou par un tableau local à indice dynamique.
- Le second cas peut aussi devenir de l'indexation de VGPR [M]. Seuls `SCRATCH_MEM` et `VGPR_SPILLS` tranchent.

**Divergence.**

- Prédicat opaque : `((WaveGetLaneIndex() ^ cb.sel) & cb.masque) == 0`.
- Motifs : lane paire/impaire, moitié basse, moitié de wave64, wave entière inactive, chaîne à k branches façon Wong.
- Exiger `s_cbranch_execz` dans l'ISA, sinon le compilateur a converti la branche en sélection (`v_cndmask`).

**Mémoire.**

- **Latence.** Chasse de pointeurs à une lane, cycle de Sattolo, indices de 4 octets. Empreinte de 4 Kio à 1 Gio en puissances de deux, plus des pas fins autour de 16 Kio, 128 Kio, 3 Mo et 96 Mo.
- **Chemin vectoriel ou scalaire.** Départ lu dans un tampon par lane pour le vectoriel ; constante du cbuffer pour le scalaire. Vérifier `buffer_load`/`global_load` contre `s_buffer_load`/`s_load`.
- **Bande passante.** Beaucoup de waves, `float4`, blocs contigus ; puis pas croissants et accès dispersés.
- **Cache froid.** Passe de purge (12.3).

**Anti-élimination** (sources : [V] sebbbi, Hopper, documentation HLSL/DXIL ; [D] pour l'assemblage) :

1. Toutes les entrées viennent d'un cbuffer ou d'un tampon : graines, nombre de tours, masques. Rien de littéral que le compilateur puisse propager.
2. Le nombre de tours de boucle est lu à l'exécution (`[loop]`). Le déroulage interne est explicite (`[unroll(U)]`).
3. Tous les accumulateurs sont réduits en une valeur, écrite :
   - soit toujours (`out[tid]`), pour les noyaux de calcul où l'écriture est négligeable ;
   - soit derrière une condition jamais vraie lue dans le cbuffer (`if (acc == cb.sentinelle)`), pour les noyaux mémoire.
4. Un masque d'adresse toujours nul lu dans le cbuffer (`idx | cb.zero`) empêche le calcul d'adresse d'être replié.
5. `volatile` est ignoré par DXC ([V] doc HLSL) : ne pas compter dessus.
6. `precise` :
   - conserve des opérations séparées et ordonnées et respecte NaN et infinis ([V] doc HLSL) ;
   - ne se propage qu'en arrière vers ce qui contribue à la valeur marquée ;
   - en DXIL, retire les drapeaux `fast` ; `FMad` n'est pas fusionné pour une opération précise ([V] DXIL.rst).

   Il **change ce qu'on mesure** (pas de fusion) : c'est un axe d'expérience, pas une protection. `-Gis` (IEEE strict) revient à tout marquer précis.
7. Ne pas compiler avec `-Od` : seul un drapeau DXIL change, et AGS l'interdit ([V]).
8. Données aléatoires non nulles et non dénormales, avec `-denorm` explicite : la puissance, donc la fréquence, dépend des données ([V] Hopper).
9. Vérifier par RGA, puis par `CSVALUInsts`, puis par une somme de contrôle des sorties comparée à une référence CPU.

## 11. Autres outils et méthodes

- **ROCm.**
  - Le SDK HIP pour Windows n'apporte qu'un sous-ensemble de ROCm. Pour le profilage, AMD indique ROCProfiler sous Linux et **Radeon GPU Profiler sous Windows** [V].
  - `rocprofv3`, son thread trace et rocprof-compute visent HIP et OpenCL sous Linux. Rien de ROCm ne profile une application D3D12 sous Windows [D].
  - La seule pièce réutilisable en théorie est le décodeur SQTT (MIT, section 5), à condition qu'il accepte les traces RGP [NV].
- **Driver Experiments** (panneau, `--driver-experiment`, `--list-experiments`, pilote Adrenalin 24.9.1 ou plus pour RX 5000 à 7000) [V]. Ils comprennent :
  - désactiver les optimisations du compilateur ;
  - désactiver les optimisations flottantes, ce qui empêche notamment la fusion MUL + ADD en FMA ;
  - désactiver les optimisations de barrières ;
  - forcer la taille de wave par étage ;
  - désactiver le cache de shaders.

  Pour le laboratoire, ce sont des **axes** possibles : une variante « sans optimisation flottante du pilote » montre ce que la fusion apporte. Pour VIper, la documentation contredit l'absence de fusion observée (section 0). AMD prévient que forcer la taille de wave est parfois sans effet. On ne sait pas si l'expérience reste appliquée sans le panneau [NV].
- **PIX et RenderDoc.** Ils intègrent GPUPerfAPI [V]. RenderDoc n'expose pas les compteurs en pourcentage [V]. Ils servent de vérification croisée manuelle, pas plus.
- **RADV/ACO sous Linux.** Les traces RGP passent par `MESA_VK_TRACE` [V, README RGP]. C'est hors sujet sur la machine du propriétaire, mais l'[annexe](../research-architectures.md) B2 décrit l'usage de RADV/ACO comme compilateur de référence hors ligne.
- **ETW et GPUView.** Section 2.4.

## 12. Conception du laboratoire GPU de VIper

### 12.1 Principes

1. **Une commande, des fichiers.** `viper-probe lab run <expériences> --out <dossier>` exécute tout sans intervention. Le dossier contient de quoi juger le résultat sans la machine : métadonnées, échantillons, verdicts de vérification. C'est la condition pour que l'agent du propriétaire le lance et que l'ingénierie le lise sur Mac.
2. **Le même blob partout.** Le DXIL chronométré est exactement celui que RGA vérifie : même fichier, même `.rootsig`. Jamais une recompilation séparée du HLSL.
3. **Pas de dépendance nouvelle obligatoire.**
   - Horodatages, statistiques et formats sont en Rust pur, avec le JSON écrit à la main comme dans `viper-lab` (`json.rs`).
   - ADLX, AGS, GPA et RDP sont chargés dynamiquement par `LoadLibrary`/`GetProcAddress` (crate `windows`). Chacun est optionnel, avec un repli propre.
4. **Réutiliser `viper-lab`.** La vérification appelle `viper-lab backend rga` en sous-processus sur le dossier des blobs et lit son `isa.json`. Aucune refonte n'est nécessaire. Un crate commun ne se justifierait que si cet appel devenait gênant.
5. **Le laboratoire accepte aussi du DXIL produit par le traducteur.** Les expériences sur les formes émises (L4) prennent les conteneurs de `viper-lab translate --emit` ou de `VIR_EMIT_DUMP` plutôt que du HLSL.

### 12.2 Format de description d'une expérience

L'espace de travail n'a ni `serde` ni `toml`. Deux choix sont possibles :

- un format ligne à ligne `clé = valeur` analysé à la main (~150 lignes, dans l'esprit des `.cases.txt` de `viper-probe`) ;
- ajouter `toml` + `serde` (MIT/Apache-2.0, compatibles).

La première option est la plus simple et suffit [D]. Exemple :

```text
# lab/experiments/valu-throughput.lab
name        = valu-throughput
hypothesis  = un SIMD32 emet un v_fmac_f32 par cycle des que chaines x waves/SIMD >= 5
shader      = lab/shaders/valu.hlsl          # ou : dxil = <dossier de conteneurs>
entry       = main
model       = cs_6_6
dxc         = -O3 -denorm ftz
axis OP     = fmac add mul rcp mul_lo_u32     # -D OP=<valeur>
axis CHAINS = 1 2 4 5 8 16                     # -D CHAINS=<valeur>
axis WAVE   = 32 64                            # -D WAVE=<valeur> -> [WaveSize(WAVE)]
axis GROUPS = pow2 6..13                       # groupes par dispatch
group_size  = 256
work        = loop 1024 2048 4096 8192         # tours de boucle : balayage pour la pente
timing      = isolated                         # isolated | chained:N | shader-clock
cache       = warm                             # warm | cold (passe de purge avant chaque echantillon)
warmup      = 3 runs, 200 ms
stop        = noise 0.5%, samples 10, time 0.5 s, timeout 15 s
rounds      = interleaved, block 8, seed 1
clock       = record                           # record | stable | dev-stable (+ relevé dans tous les cas)
counters    = CSVALUInsts CSVALUUtilization    # optionnel, GPA, passes separees
expect      = loop v_fmac_f32 >= 64*CHAINS/4 when OP=fmac
expect      = scratch == 0 ; vgpr_spills == 0 ; wave == WAVE
check       = cpu-reference                    # somme de controle comparee a une reference CPU
```

**Règles de la grammaire.**

- Les axes forment le produit cartésien, comme dans NVBench.
- `skip` exclut des combinaisons : `skip = OP=rcp CHAINS=16`.
- `pow2 a..b` donne 2^a à 2^b.
- `expect` porte sur la sortie de RGA. Il accepte `loop <opcode> <op> <n>`, `count <opcode> ...`, `absent <motif>`, `vgprs <op> <n>`, `wave == <n>` et `scratch == 0`.
- Les noms d'axes sont substitués dans les expressions.

### 12.3 Déroulé d'une session

1. **Métadonnées**, avant toute mesure :
   - commit, version de `viper-probe`, version de DXC ;
   - adaptateur et version du pilote (DXGI) ;
   - `--system-info` du panneau s'il est disponible ;
   - `AGSDeviceInfo` (fréquences nominales, CU) ;
   - empreinte BLAKE3 d'`amdxc64.dll` ;
   - version de RGA ;
   - fréquence d'horodatage de chaque file ;
   - mode d'horloge relevé et état de Chill ;
   - mode développeur, état de HAGS, version de Windows.
2. **Compilation et vérification.** Toutes les variantes sont compilées avec DXC. Chaque blob est vérifié par RGA (12.7). Une variante qui échoue à `expect` n'est **pas** chronométrée ; elle est rapportée comme telle. Cette étape seule s'exécute sans GPU : `viper-probe lab verify`.
3. **Validation fonctionnelle.** Chaque variante est exécutée une fois, avec `CSInvocations` (1.4) et une somme de contrôle comparée à la référence CPU. Une variante fausse n'est pas chronométrée.
4. **Chauffe.**
   - Pour la session : 2 à 5 s du noyau étalon (12.5), jusqu'à un régime établi. On attend une pente de température ADLX inférieure à 0,5 °C par 10 s [D], ou une durée fixe si ADLX est absent.
   - Pour chaque variante : PSO créé, puis au moins 3 dispatchs jetés : cache d'instructions, TLB, téléversement du shader ([V] Wong, Mei-Chu, Ampere).
5. **Rondes alternées.**
   - Chaque ronde exécute un bloc de S échantillons (8 par défaut) de chaque variante, dans un ordre mélangé par une graine fixe, avec un échantillon de l'étalon.
   - Un bloc tient dans **une** liste de commandes, ce qui rend ses horodatages comparables entre eux [V] et évite les repos du GPU entre échantillons. La liste dure moins de 200 ms (TDR, 2.4).
   - Les rondes se répètent jusqu'à ce que **chaque** variante remplisse le critère d'arrêt.
6. **Critère d'arrêt** (stdrel de NVBench) :
   - bruit = écart-type relatif des échantillons de la variante, à partir de 5 ;
   - arrêt quand bruit < `noise`, échantillons ≥ `samples` et temps cumulé ≥ `time` ;
   - repli « bruit du bruit » au-delà de 64 valeurs ;
   - au `timeout`, la variante est marquée `noisy` et non jetée.
7. **Cache froid** (`cache = cold`). Avant chaque échantillon : passe d'écriture puis de lecture sur un tampon de 512 Mio, barrière UAV, puis l'horodatage de début. La taille se confirme par L8.
8. **Échantillons écartés.** Un échantillon dont l'étalon voisin s'écarte de plus de 10 % de la médiane de session est écarté. Entre 3 et 10 %, il est marqué [D]. Le nombre d'écartés est rapporté.
9. **Passes de compteurs** (si `counters`) : sessions GPA **séparées** des passes chronométrées, dans le même mode d'horloge (2.2).

### 12.4 Chronométrage et ses biais

**Trois méthodes.**

| Méthode | Mesure | Usage |
|---|---|---|
| `isolated` : barrière UAV, TS, dispatch, TS | latence de dispatch, coût fixe compris | petits dispatchs, coût réel d'un dispatch seul ; avec balayage de `work`, la pente donne le coût par unité et l'ordonnée le coût fixe |
| `chained:N` : TS, N dispatchs, TS | débit stationnaire, recouvrement compris | débit de noyaux identiques enchaînés, comme en jeu |
| `shader-clock` : AGS dans la wave | cycles d'une section de code, par wave | latences d'instruction et d'accès (L3, L8) |

**Biais connus et parades.**

| Biais | Origine | Effet | Parade |
|---|---|---|---|
| Bas de pipeline | [V] Microsoft | TS0 marque la fin du travail précédent, pas le début du dispatch | barrière avant TS0 (`isolated`), ou pente |
| Recouvrement entre dispatchs | [V] MJP (AMD recouvre tout sans barrière) | sous-estime un dispatch dans une suite | `isolated` pour un dispatch ; `chained` assumé pour un débit |
| Coût fixe : lancement, montée, vidange, barrière | [V] MJP (vidange), [D] | surestime le coût par unité des petits dispatchs | régression t = a + b·N, rapporter a et b |
| Variation d'horloge | [V] Microsoft, RDP, NVBench | dérive, distributions bimodales | rondes alternées, étalon, mode stable, résultats en cycles quand la fréquence est connue |
| Compteur d'horodatage arrêté au repos | [V] Microsoft | dérive de la corrélation CPU-GPU, intervalles faux à travers un repos | un bloc par liste, pas de repos entre échantillons, recalibration avant usage CPU-GPU |
| Comparaison entre listes | [V] Microsoft | non fiable hors état stable | comparer des échantillons d'une même liste ; agréger par médianes, pas par différences entre listes |
| Quantification du tick | fréquence non trouvée [NV] | erreur d'un tick (10 ns si 100 MHz [M]) | échantillons d'au moins 100 µs |
| Premier passage | [V] Wong, Mei-Chu, Ampere | premier échantillon lent | chauffe par variante, échantillons jetés |
| Données et puissance | [V] Hopper | zéros contre aléatoires changent puissance et fréquence | opérandes aléatoires non dénormaux, identiques entre variantes |
| Travail concurrent sur la carte | [D] : la RX 6700 XT pilote aussi le bureau | bruit, pics | applications fermées, Chill relevé, médiane et IQR ; écarts signalés par l'étalon |
| Compilateur qui supprime ou replie | [V] sebbbi, Hopper, clamchowder | on mesure du vide | RGA + `CSVALUInsts` + somme de contrôle |
| Profileur actif | [V] GPA (horloge), RGP (« peak ») | change l'horloge | jamais de compteurs ni de capture pendant une passe chronométrée |
| TDR | [V] Microsoft (2 s) | perte du device | listes de moins de 200 ms |
| HAGS | [V] PresentMon | métriques ETW moins précises | relevé dans les métadonnées (sans effet connu sur les horodatages D3D12 [NV]) |

**Ce qu'on rapporte.** Par variante :

- médiane, IQR, minimum, maximum, bruit, nombre d'échantillons et d'écartés ;
- pente et ordonnée quand `work` est balayé, avec leur résidu ;
- en cycles quand la fréquence de l'étalon ou d'AGS est disponible, en ns toujours.

**Comparaison A/B.**

- Rapport des médianes.
- Intervalle de confiance par bootstrap sur les rondes [D].
- Verdict `SAME` si l'écart est inférieur au plus grand des deux bruits, comme NVBench mais plus prudent, sinon `FASTER` ou `SLOWER`.

### 12.5 Horloge

**Toujours relever.**

1. Historique ADLX pendant toute la session, à l'intervalle le plus court accepté : fréquence du cœur et de la mémoire, température, puissance, utilisation.
2. Le **noyau étalon**, un échantillon par ronde : flux indépendants de `v_fmac_f32` à occupation maximale, nombre d'opérations connu et vérifié par RGA. Sa fréquence effective vaut f = opérations / (temps × 2 560 lanes × 1 opération par lane et par cycle). Cette formule suppose le débit de crête d'une instruction par cycle et par SIMD, que L2 valide une fois contre ADLX. Une fois validé, l'étalon est l'horloge du laboratoire, ronde par ronde, et indique les rondes à écarter.
3. Si AGS est là : rapport `ShaderClock` / `ShaderRealtimeClock` dans l'étalon, comme troisième source.

**Contrôler, par ordre de préférence.**

1. `normal` + relevé, par défaut. On mesure ce que le jeu verra, et les A/B sont protégés par les rondes alternées.
2. `stable`, par la ligne de commande du panneau ou par l'API C. Le mode est documenté par AMD et temporaire. Il est relevé au début et rétabli à la fin. Il sert aux comparaisons fines de quelques pour cent.
3. `dev-stable` (`SetStablePowerState`) seulement si le mode développeur est actif, sinon le device est retiré. Son effet sur la carte est mesuré une fois (L1).
4. **Pas** de réglage manuel ADLX des fréquences min/max : c'est une modification persistante de la configuration, qui reste la décision du propriétaire.

Comme Microsoft le demande, une conclusion obtenue en `stable` se confirme en `normal` avant de devenir une décision.

### 12.6 Compteurs

| Niveau | Source | Contenu | Quand |
|---|---|---|---|
| 0 | D3D12 | horodatages, `CSInvocations` | toujours, CI comprise |
| 0 | ADLX | fréquences, température, puissance | toujours sur la carte |
| 1 | GPUPerfAPI, sessions séparées | `GPUTime`, `ExecutionDuration`, `CSBusy`, `CSVALUInsts`, `CSSALUInsts`, `CSVFetchInsts`, `CSVWriteInsts`, `CSLDSInsts`, `CSVALUUtilization`, `CSLDSBankConflict`, `L0CacheHit`, `L1CacheHit`, `L2CacheHit` avec leurs comptes, `ScalarCacheHit`, `InstCacheHit`/`InstCacheMissCount`, `FetchSize`, `WriteSize`, `MemUnitBusy`, `MemUnitStalled`, `WriteUnitStalled`, `LocalVidMemBytes` | expériences qui le demandent (`counters =`) |
| 2 | RGP, par la ligne de commande du panneau, capture par dispatch | timing par instruction, occupation dans le temps, ISA réelle | diagnostic manuel, une variante à la fois |

L'occupation réelle n'est disponible ni en compteur discret GPA ni ailleurs en automatique. On la lit dans RGP. Le laboratoire calcule seulement l'occupation théorique à partir des VGPR de RGA.

### 12.7 Vérification par RGA

Pour chaque variante :

1. `viper-probe` écrit `<variante>.compute.dxil` et `<variante>.rootsig`.
2. `viper-lab backend rga <dossier> --amdxc <amdxc64.dll installé> --rga-arg --livereg ...` produit l'ISA, les statistiques et les registres vivants. Plus tard, `--session-summary` (2.15) remplacera l'analyse du texte. La ligne de RGA équivalente est :

   ```text
   rga -s dx12 --offline --amdxc <amdxc64.dll> -c gfx1031 --cs-blob <v>.compute.dxil --rs-bin <v>.rootsig ^
       --isa <d>\isa.txt -a <d>\stats.csv --livereg <d>\livereg.txt
   ```

3. **Verdict de RGA**, sans tenir compte du code de sortie (section 4) : `compiled`, `refused` (message d'erreur) ou `no-output`.
4. **Règles `expect`.** Opcodes dans la boucle chaude, scratch, VGPR, taille de wave, attentes, branches. Elles donnent `pass`, `fail <règle>` ou `unknown` (boucle introuvable).
5. **Occupation théorique** déduite de `USED_VGPRs` et `WAVEFRONT_SIZE`, rapportée avec la mesure.
6. **Empreintes.** Le verdict est mis en cache par (empreinte du blob, empreinte d'`amdxc64.dll`, version de RGA) et invalidé quand l'une change.
7. **Contre-vérifications sur la carte.** `CSVALUInsts` (GPA) contre le compte statique × tours. Pour une variante par famille, ISA de RGP contre ISA de RGA.

### 12.8 Générateurs de shaders synthétiques

Des modèles HLSL paramétrés par macros (`-D`), un fichier par famille. Le moteur d'axes de 12.2 suffit : aucun générateur de code Rust n'est nécessaire au départ [D]. Familles :

| Famille | Paramètres | Ce qu'elle contient |
|---|---|---|
| `valu` | OP, CHAINS, UNROLL, WAVE | K chaînes indépendantes ou une chaîne dépendante (CHAINS=1, une wave) de l'opération ; graines et tours lus dans le cbuffer |
| `legacy` | FORM | produit simple, garde min-abs, garde double comparaison, `mad`, `a*b+c`, `precise`. Variante DXIL : conteneurs du traducteur (`LARP_LEGACY_MUL_FORM`, `LARP_FMA_FORM`) |
| `pressure` | LIVE, BODY | LIVE valeurs opaques vivantes à travers la boucle ; corps ALU, lecture dépendante ou flux |
| `spill` | LIVE > 256, INDEXING | débordement par valeurs vivantes ou par tableau à indice dynamique |
| `codesize` | N (2 Ki à 64 Ki instructions) | corps droit de N instructions VALU indépendantes, boucle externe |
| `chase` | FOOTPRINT, STRIDE/RANDOM, PATH (vector/scalar), CLOCK | chasse de pointeurs à une lane sur un cycle préparé par le CPU ; latences par accès en LDS si AGS |
| `stream` | PATTERN (contigu, pas, dispersé), WIDTH (1/4), FOOTPRINT | lectures massives réduites puis écrites sous sentinelle |
| `diverge` | PATTERN, WAVE | branches à prédicat opaque, corps de coût connu |
| `barrier` | WAVES_PER_GROUP, LDS | barrière rendue nécessaire par un échange LDS entre waves |
| `dispatch` | GROUPS, BARRIER, N | dispatchs vides ou minuscules, avec ou sans barrière UAV entre eux |
| `etalon` | — | noyau de 12.5 |

### 12.9 Sorties

```text
<out>/
  meta.json               session : 12.3, point 1
  plan.txt                variantes, ordre des rondes, graine
  verify/<variante>/      fichiers RGA + verdict.json
  samples.jsonl           une ligne par echantillon : experience, axes, ronde, ticks, ns, file, etalon voisin, drapeaux
  clocks.csv              historique ADLX
  counters.jsonl          resultats GPA par variante et passe (si demandes)
  summary.json            par variante : etiquettes viper/time/gpu/{median,iqr,min,noise}, slope, intercept, cycles, verdicts
  summary.md, summary.csv lecture humaine
```

La comparaison entre deux dossiers (`viper-lab labreport <a> <b>`) applique la règle de 12.4. Elle sort avec un code non nul si une régression dépasse un seuil, comme `viper-lab report --baseline`.

### 12.10 Premières expériences sur la RX 6700 XT

Priorité 1 : le jeu minimal, dans cet ordre. Priorité 2 : la campagne suivante.

| Id | Prio | Question et hypothèse | Noyau et axes | Mesures | Contrôle RGA | Ce que le résultat décide |
|---|---|---|---|---|---|---|
| L0 | 1 | **Chronomètre.** H0a : la fréquence d'horodatage est constante et lisible. H0b : une paire d'horodatages vide coûte moins d'1 µs ; un dispatch vide isolé coûte quelques µs. H0c : la corrélation CPU-GPU dérive au repos et pas en charge (avertissement Microsoft) | `dispatch` : rien, 1 groupe vide, 1 groupe avec barrière, N vides enchaînés ; calibration sur 60 s au repos et en charge | ticks, ns, a et b de la régression | aucun | durée minimale d'un échantillon (100 fois le coût fixe), mode de mesure par défaut, recalibration nécessaire ou non |
| L1 | 1 | **Horloge.** H1a : en `normal`, l'étalon varie de plus de 3 % sur 60 s ; en `stable`, de moins de 0,5 %. H1b : fréquence ADLX × 2 560 × 2 FLOP ≈ débit de l'étalon à ±2 %, ce qui valide l'étalon. H1c : `SetStablePowerState` impose une fréquence fixe sur cette carte | `etalon` 60 s en `normal`, `stable` (panneau), `dev-stable`, et sous une session GPA ouverte sans compteur | débit, ADLX, rapport des horloges AGS si présent | `v_fmac_f32` seul dans la boucle, 0 scratch | mode d'horloge par défaut ; l'étalon peut-il servir d'horloge ? ; effet réel de `SetStablePowerState` sur AMD |
| L2 | 1 | **Débit VALU.** H2a : FP32 simple à 1 instruction/cycle/SIMD (crête FMA = 2 × 2 560 FLOP/cycle) dès que K × waves/SIMD ≥ 5. H2b : transcendantes (`v_rcp`, `v_sqrt`, `v_exp`) au quart [V]. H2c : multiplication entière 32 bits au quart [V C&C]. H2d : wave64 et wave32 ont le même débit par lane | `valu`, OP × CHAINS (1 à 16) × WAVE × occupation | ops/cycle/SIMD (étalon), pente | opcode attendu, × UNROLL × CHAINS dans la boucle, rien d'autre de VALU hors compteur de boucle | coût par classe d'instruction dans le modèle de [02](../02-modele-de-performance.md) : l'inflation ×2,2 se pondère par classe, pas en bloc |
| L3 | 1 | **Latence VALU.** H3a : ≈ 5 cycles par opération FP32 dépendante [V : 5 cycles exposés ; RDNA 3 mesuré à 5]. H3b : transcendantes plus longues. H3c : en wave64, latence par instruction plus grande qu'en wave32 (deux passes) [D]. Corollaire [D] : à 256 VGPR (4 waves/SIMD) et sans parallélisme d'instructions, la VALU plafonne vers 4/5 | `valu` CHAINS=1, une wave, OP × WAVE ; horloge AGS si présente, sinon pente sur `work` | cycles par opération | chaîne intacte, une seule wave | priorité des transformations qui raccourcissent les chaînes de dépendance du traducteur, selon l'occupation des programmes lourds |
| L4 | 1 | **Formes émises par le traducteur.** H4a : le pilote fusionne `fmul` + `fadd` portant le drapeau `fast` en `v_fmac_f32`, mais pas sans ce drapeau ni avec `precise`. Cela expliquerait l'absence de fusion vue dans les sondes ([06](../06-laboratoire.md)) face à la documentation des Driver Experiments [V]. H4b : la garde legacy (`min(|a|,|b|)==0 ? 0 : a*b`) coûte au moins 3 instructions VALU et n'est pas repliée en `v_mul_legacy_f32` (sondes 50 à 52 [V 06]). Son débit est inférieur au tiers d'un produit simple | `legacy` : HLSL et conteneurs DXIL du traducteur ; débit (CHAINS=8) et latence (CHAINS=1) ; variante Driver Experiment « disable floating-point optimizations » si disponible | ops/cycle, cycles/op | opcodes : `v_fmac_f32`/`v_fma_f32`, `v_mul_legacy_f32`, `v_cndmask_b32`, `v_min_f32` | forme par défaut de `LARP_FMA_FORM` ; gain attendu de `LARP_FAST_LEGACY_MUL` et `LARP_LEGACY_MUL_PROOFS` sur les 9,5 % de produits legacy ([15](../15-campagne-cache-chaud.md), 3.3 et 3.4) |
| L5 | 1 | **Occupation par pression de registres.** H5a : un noyau à lectures dépendantes (latence mémoire) a un temps proportionnel à 1/waves jusqu'à saturation de la bande passante. H5b : un noyau ALU avec ILP ≥ 5 est insensible de 32 à 256 VGPR. H5c : un flux de bande passante sature dès 4 à 8 waves/SIMD | `pressure`, LIVE pour USED_VGPRs ∈ {32, 64, 96, 128, 160, 192, 256} (wave32) × BODY ∈ {alu, chase-L2, chase-IC, chase-VRAM, stream} | temps, pente ; GPA `CSVALUUtilization`, `MemUnitStalled` en priorité 2 | `USED_VGPRs` dans la bande visée, 0 scratch | valide ou invalide le modèle U ≈ min(1, W·a/(a+m)) de [02](../02-modele-de-performance.md) ; ce que vaut la réduction de VGPR (question U4 : `39f0e9aeb156a61c`, 64 → 256 VGPR) |
| L8 | 1 | **Hiérarchie mémoire.** H8a : paliers près de 16 Kio (L0), 128 Kio (L1), 3 Mo (L2) et 96 Mo (Infinity Cache). H8b : latences proches de Navi 21 (L2 ≈ 66 ns, IC ≈ 156 ns, mémoire vidéo ≈ 226 ns ; scalaire 17,4 ns) [V C&C]. H8c : un pas fixe surestime les succès au-delà de la capacité, d'où le cycle aléatoire [V C&C] | `chase` FOOTPRINT 4 Kio à 1 Gio × PATH × (RANDOM, STRIDE) ; AGS par accès si présent | ns et cycles par accès ; histogramme | `s_waitcnt` entre lecture et adresse suivante ; vectoriel contre scalaire selon PATH | paramètre m du modèle de [02](../02-modele-de-performance.md) ; taille de la purge froide ; poids de l'Infinity Cache dans le temps des programmes lourds |
| L6 | 2 | **Débordement.** H6 : le coût du scratch est proportionnel à ses octets et proche d'accès à L0/L1 réussis [D] ; un programme qui déborde coûte plus que la perte d'occupation équivalente | `spill` contre `pressure` à 256 | temps ; GPA `FetchSize`/`WriteSize` | `SCRATCH_MEM` > 0 et `VGPR_SPILLS` > 0 pour `spill`, 0 pour la référence | priorité de la suppression des débordements (programme à 4 304 octets de scratch, [08](../08-feuille-de-route.md) U4) |
| L7 | 2 | **Taille de code.** H7 : le débit chute quand le corps dépasse le cache d'instructions (32 Kio par WGP sur RDNA 1 [V] ; RDNA 2 [NV]) ; `InstCacheMissCount` monte | `codesize` N de 2 Ki à 64 Ki instructions | temps par instruction ; GPA `InstCacheHit` | `ISA_SIZE` ; N instructions présentes | si l'inflation ×2,2 coûte plus que son nombre d'instructions sur les gros programmes (≈ 30 000 instructions côté hôte, [annexe](../research-architectures.md) A3) |
| L9 | 2 | **Divergence, wave32/64, scalaire contre vectoriel.** H9a : une wave64 dont une moitié est inactive coûte comme une wave32. H9b : if/else divergent = somme des deux chemins. H9c : une lecture uniforme scalarisée est moins chère qu'une lecture vectorielle uniforme | `diverge`, `stream` uniforme contre par lane | temps ; GPA `CSVALUUtilization`, `ScalarCacheHit` | `s_cbranch_execz` ; `s_buffer_load` contre `buffer_load` | intérêt de la scalarisation (`LARP_SCALAR_MEMORY`, `LAB_UNIFORM_READONLY_LOADS`) et du flot par wave ([13](../13-flot-par-wave.md)) |
| L10 | 2 | **Barrières et petits dispatchs.** H10 : une barrière UAV entre petits dispatchs coûte vidange + montée (quelques µs) ; sans barrière, AMD recouvre [V MJP] | `dispatch`, `barrier` | a et b de la régression | — | coût des barrières dans le chemin de soumission ([14](../14-soumission-anticipee.md)) |
| L11 | 2 | **FP16.** Le pilote accepte-t-il `-enable-16bit-types` (`Native16BitShaderOpsSupported`) et émet-il `v_pk_*` ? La sonde FP16 a échoué sur ce pilote | `valu` en `float16_t2` | débit | `v_pk_fma_f16` présent | possibilité d'une émission 16 bits |

### 12.11 Validation par environnement

| Pièce | Mac | CI/WARP | Carte |
|---|---|---|---|
| Format `.lab`, axes, plan des rondes | tests unitaires | — | — |
| Statistiques, critère d'arrêt, comparaison | séries synthétiques : bruit, dérive, bimodalité | — | — |
| Horodatages, modes `isolated`/`chained`, régression | — | bout en bout sur WARP (plomberie, pas les durées) | L0 |
| `CSInvocations`, somme de contrôle | — | oui | oui |
| Vérification RGA (analyseurs) | fixtures | RGA avec son compilateur livré, si le propriétaire accepte de l'installer sur le runner | compilateur installé, puis comparaison avec l'ISA de RGP |
| ADLX, AGS, GPA, panneau | compilation `cfg(windows)` | chemins de repli (DLL absentes, `GpaOpenContext` refusé, AGS absent) | L0, L1, puis l'expérience qui en dépend |
| Expériences L0 à L11 | — | exécution courte sur WARP pour la non-régression de l'outil | mesures |

## 13. Recommandations pour VIper, classées

1. **Chronométrage dans `viper-probe`** : horodatages, modes `isolated` et `chained:N`, régression sur `work`, blocs par liste de moins de 200 ms, sorties `samples.jsonl` / `summary.*`. Sans cela rien d'autre ne mesure. **2,5 jours-agent** (estimation), validation CI/WARP puis L0.
2. **Format `.lab`, rondes alternées, chauffe, critère stdrel, comparaison A/B.** Transposition directe de NVBench, sans dépendance. **2,5 jours-agent**, validation Mac.
3. **Vérification RGA obligatoire avant chronométrage**, par `viper-lab backend rga --amdxc`. Verdict indépendant du code de sortie (toujours 0) ; règles `expect` ; cache des verdicts par empreintes. **1,5 jour-agent**, validation Mac (fixtures) puis carte.
4. **Relevé d'horloge.** FFI ADLX minimale, noyau étalon dans chaque ronde, métadonnées complètes, mode `stable` par la ligne de commande du panneau. Avant la première campagne, vérifier avec le propriétaire la version de Windows (RGP exige Windows 11) et l'état du GPU intégré du 5600G (problème connu des modes d'horloge). **2 jours-agent**, validation L1.
5. **Jeu minimal d'expériences L0, L1, L2, L3, L4, L5, L8.** L4 est celle qui sert le plus directement le traducteur. **3 à 4 jours-agent** pour les modèles HLSL et les règles `expect`, plus une campagne sur la carte.
6. **AGS** pour les horloges dans le shader (latences L3 et L8 sans coût fixe, troisième source d'horloge). Version du pilote ≥ 23.1.1. Instruction réelle vérifiée dans RGP. **2 jours-agent**.
7. **GPUPerfAPI** pour la vérification dynamique (`CSVALUInsts`) et le régime (caches, `MemUnitStalled`). Sessions séparées, horloge réglée par la session. **3 jours-agent**.
8. **RGP par la ligne de commande du panneau**, capture par dispatch d'une variante rejouée seule, pour le diagnostic et la comparaison des ISA RGA et RGP. **0,5 jour-agent** de script, plus une session manuelle.
9. **Plus tard ou non :**
   - API C du panneau (2 jours-agent) seulement si la ligne de commande ne suffit pas ;
   - PresentMon pour le jeu seulement (0,5 jour-agent) ;
   - RMV à la main une fois ;
   - pas de lecteur `.rgp` ni de décodage SQTT ;
   - pas de réglage manuel des fréquences par ADLX ;
   - rien de ROCm.

Total du chemin minimal (points 1 à 5) : environ **11 à 12 jours-agent**. Le laboratoire complet (points 1 à 8) demande environ **17 à 18 jours-agent** (estimations).

## 14. Ce qui n'a pas pu être vérifié

- **Horloges et réglages.**
  - Fréquence d'horodatage des files D3D12 sur RX 6700 XT ; prise en charge des horodatages sur la file de copie.
  - Effet de `SetStablePowerState` sur une Radeon : aucune documentation AMD ni mesure publique trouvée.
  - Fréquences du mode « Stable » du panneau ; tenue du mode après la fermeture de la ligne de commande ; besoin ou non que le service tourne.
  - Bornes de l'intervalle d'échantillonnage d'ADLX ; nature de `GPUClockSpeed` (effective ou consigne).
- **AGS.**
  - Compatibilité DXC/SM 6.x, déduite seulement.
  - Instruction réellement émise pour `ShaderClock` et `ShaderRealtimeClock` sur gfx1031, et leur largeur utile.
  - Fréquence de `s_memrealtime` sur cette carte (27 ou 100 MHz selon les sources).
  - Présence des sources de la DLL AGS dans le dépôt.
- **RGA.**
  - Colonnes du CSV de `--parse-isa`.
  - Écarts entre l'ISA de RGA et l'ISA d'exécution pour les noyaux du laboratoire.
- **RGP et panneau.**
  - Capacité du décodeur SQTT de ROCm à lire les blocs SQTT d'un `.rgp`.
  - Licence des binaires RGP.
  - Statut de livraison de l'API C de capture.
  - Version de Windows du propriétaire.
- **GPUPerfAPI.** Nom exact de la DLL D3D12 ; compatibilité avec un device créé par AGS.
- **Driver Experiments.** Leur application sans le panneau ouvert.
- **RDNA 2.**
  - Cache d'instructions et cache L0 de Navi 22 ; taille du cache d'instructions sur RDNA 2.
  - Latences RDNA 2 lues sur les courbes de Chips and Cheese, publiées en images.
  - Le livre blanc RDNA (2019) et les pages amd.com du guide ISA ont expiré à chaque essai ; le guide a été lu en partie par sa copie docs.amd.com.
- **Pages illisibles.**
  - TechPowerUp et Phoronix ont répondu 403. Le passage de `rocprof-trace-decoder` sous MIT a été vérifié directement sur GitHub (`ROCm/rocm-systems`), pas par Phoronix.
  - Wong et al., Jia et al. et Ampere n'ont été lus qu'en partie (pages indiquées en 10.1 à 10.4).

## Sources

**D3D12 et Windows**

- [Timing (Direct3D 12)](https://learn.microsoft.com/en-us/windows/win32/direct3d12/timing)
- [Queries](https://learn.microsoft.com/en-us/windows/win32/direct3d12/queries)
- [ID3D12GraphicsCommandList::ResolveQueryData](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-resolvequerydata)
- [D3D12_QUERY_DATA_PIPELINE_STATISTICS](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_query_data_pipeline_statistics)
- [ID3D12Device::SetStablePowerState](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-setstablepowerstate)
- [TDR registry keys](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/tdr-registry-keys)
- [M. Pettineo, Breaking Down Barriers, partie 6](https://therealmjp.github.io/posts/breaking-down-barriers-part-6-experimenting-with-overlap-and-preemption)
- [PIX, GPU timing data in timing captures](https://devblogs.microsoft.com/pix/?p=4577)
- [M. Ropert, Benchmarking with Vulkan, or the curse of variable GPU clock rates](https://mropert.github.io/2026/01/29/benchmarking_vulkan)
- [PIX 2208.10](https://devblogs.microsoft.com/pix/pix-2208-10001/), [pixtool](https://devblogs.microsoft.com/pix/pixtool/)
- [GPUs in the Task Manager](https://devblogs.microsoft.com/directx/gpus-in-the-task-manager/), [Using GPUView](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/using-gpuview)

**AGS**

- [AGS_SDK (README)](https://github.com/GPUOpen-LibrariesAndSDKs/AGS_SDK)
- [amd_ags.h](https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AGS_SDK/master/ags_lib/inc/amd_ags.h)
- [ags_shader_intrinsics_dx12.hlsl](https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/AGS_SDK/master/ags_lib/hlsl/ags_shader_intrinsics_dx12.hlsl)
- [Documentation AGS, initialisation DX12](https://gpuopen-librariesandsdks.github.io/ags/group__dx12init.html), [page GPUOpen AGS](https://gpuopen.com/amd-gpu-services-ags-library/)
- [amd-ext-d3d (crate)](https://docs.rs/crate/amd-ext-d3d/latest)

**RGA**

- [Dépôt radeon_gpu_analyzer](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer), [releases (2.15)](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/releases)
- Sources lues :
  - [kc_parse_cmd_line.cpp](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/blob/master/source/radeon_gpu_analyzer_cli/kc_parse_cmd_line.cpp)
  - [kc_cli_commander_dx12.cpp](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/blob/master/source/radeon_gpu_analyzer_cli/kc_cli_commander_dx12.cpp)
  - [kc_utils.cpp](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/blob/master/source/radeon_gpu_analyzer_cli/kc_utils.cpp)
  - [kc_main.cpp](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/blob/master/source/radeon_gpu_analyzer_cli/kc_main.cpp)
  - [rg_dx12_backend.cpp](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/blob/master/source/utils/dx12/backend/rg_dx12_backend.cpp)
  - [rga_version_info.h](https://github.com/GPUOpen-Tools/radeon_gpu_analyzer/blob/master/source/common/rga_version_info.h)
- [Using RGA with DirectX 12 Graphics](https://gpuopen.com/learn/radeon-gpu-analyzer-2-3-direct3d-12-graphics/), [Live VGPR analysis](https://gpuopen.com/learn/live-vgpr-analysis-radeon-gpu-analyzer/), [manuel RGA](https://gpuopen.com/manuals/rga_manual/)

**RGP, RDP, RMV**

- RGP :
  - [dépôt radeon_gpu_profiler](https://github.com/GPUOpen-Tools/radeon_gpu_profiler)
  - [manuel RGP](https://gpuopen.com/manuals/rgp_manual/), [Events windows](https://gpuopen.com/manuals/rgp_manual/events_windows/), [Overview windows](https://gpuopen.com/manuals/rgp_manual/overview_windows/)
- RDP :
  - [dépôt radeon_developer_panel](https://github.com/GPUOpen-Tools/radeon_developer_panel) : LICENSE.txt, RELEASE_NOTES.txt, `source/api/USER_GUIDE.md`, `documentation/source/features.rst`, `documentation/source/system.rst`
  - [RDP CLI](https://gpuopen.com/manuals/rdp_manual/radeon_developer_panel_cli/), [RDP System](https://gpuopen.com/manuals/rdp_manual/system/), [Driver Experiments](https://gpuopen.com/learn/rdts-driver-experiments/)
- [Mesa ac_rgp.h](https://fuchsia.googlesource.com/third_party/mesa/+/main/src/amd/common/ac_rgp.h)
- [Dépôt radeon_memory_visualizer](https://github.com/GPUOpen-Tools/radeon_memory_visualizer)

**GPUPerfAPI**

- [Dépôt gpu_performance_api](https://github.com/GPUOpen-Tools/gpu_performance_api)
- Documentation du dépôt :
  - [graphics_counter_tables_gfx103.rst](https://github.com/GPUOpen-Tools/gpu_performance_api/blob/master/documentation/sphinx/source/graphics_counter_tables_gfx103.rst)
  - [gpa_opencontext.rst](https://github.com/GPUOpen-Tools/gpu_performance_api/blob/master/documentation/sphinx/source/api_functions/gpa_opencontext.rst)
  - [gpa_begincommandlist.rst](https://github.com/GPUOpen-Tools/gpu_performance_api/blob/master/documentation/sphinx/source/api_functions/gpa_begincommandlist.rst)
  - [counters.rst](https://github.com/GPUOpen-Tools/gpu_performance_api/blob/master/documentation/sphinx/source/counters.rst)

**ADLX, ADL, PresentMon** (lecture déléguée)

- ADLX :
  - [ADLX README](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX)
  - [IPerformanceMonitoring.h](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX/blob/main/SDK/Include/IPerformanceMonitoring.h), [IGPUManualGFXTuning.h](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX/blob/main/SDK/Include/IGPUManualGFXTuning.h)
  - [manuel ADLX, intervalle d'échantillonnage](https://gpuopen.com/manuals/adlx/adlx-sdk-references/adlx-interfaces/performance-monitoring/iadlxperformancemonitoringservices/getsamplingintervalrange/)
  - [adlx-rs](https://github.com/Traverse-Research/adlx-rs), [crate adlx](https://docs.rs/crate/adlx/latest)
- [display-library (ADL), exemple Overdrive8](https://github.com/GPUOpen-LibrariesAndSDKs/display-library)
- PresentMon :
  - [README](https://github.com/GameTechDev/PresentMon/blob/main/README.md), [README-ConsoleApplication](https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md), [README-Service](https://github.com/GameTechDev/PresentMon/blob/main/README-Service.md)
  - [PresentMonTraceSession.cpp](https://github.com/GameTechDev/PresentMon/blob/main/PresentData/PresentMonTraceSession.cpp), [AdlTelemetryProvider.cpp](https://github.com/GameTechDev/PresentMon/blob/main/IntelPresentMon/ControlLib/adl/AdlTelemetryProvider.cpp), [PresentMonAPI.h](https://github.com/GameTechDev/PresentMon/blob/main/IntelPresentMon/PresentMonAPI2/PresentMonAPI.h)

**NVBench** (lecture déléguée)

- [Dépôt nvbench](https://github.com/NVIDIA/nvbench)
- Documentation : [docs/cli_help.md](https://github.com/NVIDIA/nvbench/blob/main/docs/cli_help.md), [docs/benchmarks.md](https://github.com/NVIDIA/nvbench/blob/main/docs/benchmarks.md), [docs/nvbench_compare_robust.md](https://github.com/NVIDIA/nvbench/blob/main/docs/nvbench_compare_robust.md)
- Sources :
  - [stdrel_criterion.cxx](https://github.com/NVIDIA/nvbench/blob/main/nvbench/detail/stdrel_criterion.cxx)
  - [l2flush.cuh](https://github.com/NVIDIA/nvbench/blob/main/nvbench/detail/l2flush.cuh)
  - [measure_cold.cu](https://github.com/NVIDIA/nvbench/blob/main/nvbench/detail/measure_cold.cu)
  - [gpu_frequency.cxx](https://github.com/NVIDIA/nvbench/blob/main/nvbench/detail/gpu_frequency.cxx)
  - [json_printer.cu](https://github.com/NVIDIA/nvbench/blob/main/nvbench/json_printer.cu)
  - [nvbench_compare.py](https://github.com/NVIDIA/nvbench/blob/main/python/scripts/nvbench_compare.py)

**Littérature et mesures publiques** (lecture déléguée)

- Articles :
  - [Wong et al., ISPASS 2010](https://www.stuffedcow.net/files/gpuarch-ispass2010.pdf)
  - [Mei et Chu, arXiv 1509.02308](https://arxiv.org/abs/1509.02308)
  - [Jia et al., Volta, arXiv 1804.06826](https://arxiv.org/abs/1804.06826), [Turing T4, arXiv 1903.07486](https://arxiv.org/abs/1903.07486)
  - [Ampere, arXiv 2208.11174](https://arxiv.org/abs/2208.11174)
  - [Hopper, arXiv 2402.13499](https://arxiv.org/abs/2402.13499), [arXiv 2501.12084](https://arxiv.org/abs/2501.12084), [HPMLL/NVIDIA-Hopper-Benchmark](https://github.com/HPMLL/NVIDIA-Hopper-Benchmark)
  - [Thèse « The MALL is Open » (eScholarship)](https://escholarship.org/content/qt3b8311qq/qt3b8311qq.pdf)
- Chips and Cheese :
  - [AMD's RDNA 2: Shooting For the Top](https://chipsandcheese.com/p/amds-rdna-2-shooting-for-the-top)
  - [Microbenchmarking AMD's RDNA 3](https://chipsandcheese.com/p/microbenchmarking-amds-rdna-3-graphics-architecture)
  - [GPU memory latency's impact, and updated test](https://chipsandcheese.com/p/gpu-memory-latencys-impact-and-updated-test)
  - [Measuring GPU memory latency](https://old.chipsandcheese.com/2021/04/16/measuring-gpu-memory-latency/)
- Code : [clamchowder/Microbenchmarks](https://github.com/clamchowder/Microbenchmarks), [sebbbi/perftest](https://github.com/sebbbi/perftest)

**RDNA 2, HLSL et DXIL** (lecture déléguée)

- AMD :
  - [Guide ISA RDNA 2 (copie docs.amd.com)](https://docs.amd.com/api/khub/documents/Et~wpu9g~Ffl7d9q0QZ~Og/content)
  - [RDNA Architecture (GPUOpen)](https://gpuopen.com/download/RDNA_Architecture_public.pdf)
  - [Occupancy explained](https://gpuopen.com/learn/occupancy-explained/), [RDNA performance guide](https://gpuopen.com/learn/rdna-performance-guide/)
- Microsoft :
  - [HLSL variable syntax (`precise`, `volatile`)](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/dx-graphics-hlsl-variable-syntax)
  - [hlsl-specs 0009 math modes](https://microsoft.github.io/hlsl-specs/proposals/0009-math-modes)
  - [SM 6.6 WaveSize](https://microsoft.github.io/DirectX-Specs/d3d/HLSL_SM_6_6_WaveSize.html)
  - [DXIL.rst](https://github.com/microsoft/DirectXShaderCompiler/blob/main/docs/DXIL.rst)
- Horloges de shader :
  - [LLVM PR 80211](https://lists.llvm.org/pipermail/llvm-commits/Week-of-Mon-20240129/1291051.html)
  - [Rust core::arch::amdgpu::s_memrealtime](https://doc.rust-lang.org/nightly/core/arch/amdgpu/fn.s_memrealtime.html)
  - [GCC libgomp gcn/time.c](https://gnu.googlesource.com/gcc/+/master/libgomp/config/gcn/time.c)
- [Mesa README-ISA](https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/amd/compiler/README-ISA.md)

**ROCm**

- [Composants ROCm du SDK HIP pour Windows](https://rocm.docs.amd.com/projects/install-on-windows/en/latest/conceptual/component-support.html)
- [rocprof-trace-decoder (déprécié)](https://github.com/ROCm/rocprof-trace-decoder), [source dans rocm-systems](https://github.com/ROCm/rocm-systems/tree/develop/projects/rocprof-trace-decoder)
- [Thread trace API](https://rocm.docs.amd.com/projects/rocprofiler-sdk/en/latest/api-reference/thread_trace.html)
