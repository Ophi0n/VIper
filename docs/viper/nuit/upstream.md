# VIper : audit de l'amont et des projets voisins, rapport d'intégration priorisé

Rédigé le 10 décembre 2026. Il couvre l'état des dépôts entre 03 h 00 et 04 h 00 (heure de Paris). Recherche et lecture seulement : rien n'a été construit ni exécuté depuis les dépôts tiers, et aucun binaire, script, artefact de release ou commande provenant d'issues ou de commentaires n'a été téléchargé. Dans le clone local, aucun fichier suivi n'a été modifié et aucune branche n'a changé. Deux remotes en lecture seule y ont été ajoutés : `up-larpcity` (pushurl neutralisé) et un `fetch` de `origin` et `lisan`.

## Conventions

- **Vérifié (V)** : je l'ai lu moi-même dans le diff ou dans le source de `viper/viper/autolab`, avec la commande indiquée.
- **Sous-agent (SA)** : un sous-agent l'a lu dans le diff ou le source, sans contre-vérification de ma part.
- **Inféré (I)** : déduction, non vérifiée.
- **Preuve** :
  - **P3** : mesure reproductible, c'est-à-dire A/B entrelacé, plusieurs passes, ou test matériel déterministe ;
  - **P2** : mesure faible, au plus 3 passes, une seule scène, ou synthétique ;
  - **P1** : anecdote ou rapport de joueur ;
  - **P0** : aucune mesure.
- **Coût**, toujours une **estimation** : S (< 0,5 jour), M (0,5 à 2 jours), L (> 2 jours).
- **Présence dans VIper** : contrôlée sur `viper/viper/autolab` de trois façons :
  - `git cherry` (identifiant de patch) ;
  - `git grep` ou `git log -S` sur un identifiant distinctif ;
  - un script qui compte la part des lignes de code ajoutées par le commit qu'on retrouve dans le même fichier chez VIper (`presence.sh`, noté « x/y lignes »).

  Un score proche de 0 signifie absent ; proche de y, présent.

## Contexte vérifié

**larp-amd (`origin`)**
- Le `main` amont n'a pas bougé depuis `6b5c936` (8 décembre, « Merge amd-4.6.1 »), qui est exactement la base de `dev` (V : `git merge-base dev origin/main`).
- L'activité de larp-amd depuis passe par ses pull requests (#832, #833, #911, #873, #842, #444, #720, #442…) et par ses forks. VIper a déjà repris l'essentiel de #832, #833 et #911 (V : `git log origin/main..viper/viper/autolab --grep='832\|833\|911'` donne `48d6a4b5`, `f279c9d9`, `15ac76a3`, `758aef97`, `73121a4b`, `db3d0936`…).

**LarpCity (`larpcity/larp`)**
- Parent GitHub de larp-amd, 14 235 étoiles, 2 279 forks, GPL-3.0 (V : `gh repo view`).
- Base commune avec VIper : `f2097561` (6 décembre 00 h 41).
- Depuis, `main` compte 837 commits, dont 634 absents de VIper par identifiant de patch, 70 présents, et 68 qui touchent `crates/larp-shader` (V : `git rev-list`, `git cherry`).
- La branche `release/amd-v1.3.1` porte la lignée AMD de LarpCity.

**lisan-al-gaib (`missionaryj`)**
- Fork de larp-amd 4.5.1 (base `52b27468`), orienté RX 7000.
- 61 commits au-delà de larp-amd, dont une trentaine de l'auteur ; VIper en a pris un seul, `e2381eb2` (V).

**Darner et VIctory**
- Aucune histoire git commune avec larp (sous-agents, `git merge-base` vide).
- Le code est en revanche cousin : les crates sont renommées (`darner-shader`, `victory-shader` ↔ `larp-shader`), et les portages circulent dans les deux sens par copie (exemple : LarpCity `c02d5602`, « Port the sparse live-register walk from VIctory and Darner »).
- Le dépôt d'origine `Marvisak/VIctory` répond HTTP 451 (retrait DMCA du 1er décembre, SA). Tout code repris de cette lignée a une provenance juridiquement douteuse : il faut en reprendre les idées, pas le code.

**Licences** : toutes GPL-3.0-or-later, compatibles avec VIper (V pour larpcity et larp-amd ; SA pour les autres).

**État de la machine du propriétaire.** Campagne du 9 décembre, branche `viper/results/2026-12-09-rx6700xt`, fichiers `results/00-environment.md` et `05-card-times.md` (V) :
- RX 6700 XT (gfx1031), 12 Go, Ryzen 5 5600G ;
- 45,5 ms par image en médiane, dont 31,0 ms de travail sur la file graphique et 15,5 ms d'intervalles entre listes (9,0 ms avant l'envoi d'une soumission, 4,4 ms derrière la file de copie) ;
- `native_half=false`, `native_half_ops=true` ;
- « waves de 32 à 64 lanes » ;
- 26 576 à 36 557 pipelines encore en file pendant la mesure, donc l'échauffement pollue la mesure.

Ces chiffres orientent le classement : le chemin de soumission, la qualité du code GPU sur RDNA 2 et l'échauffement comptent tous les trois.

---

## 1. Tableau classé

### 1.1 À intégrer maintenant

| Rang | Élément | Projet, commit | Domaine | Gain annoncé (méthode) | Preuve | Risque | Coût (est.) | Dans VIper ? | Validation VIper |
|---|---|---|---|---|---|---|---|---|---|
| 1 | Hygiène de la clé du cache : clé du retry wave32 sur AMD, fichiers de test hors des sources, commutateurs hachés seulement s'ils sont posés, sans `CARGO_PKG_VERSION`, avec `Cargo.lock` et toolchain | LarpCity `90cbf681` (release AMD), idée LarpCity `4a6c3766` (#3099), Darner `build()`/`locked()` | Cache, échauffement, solidité | 320 s contre 50 s d'échauffement après une modification d'un test seul (3070 Ti, une observation) | P1 pour le gain ; défauts V | Faible | S | Non : les deux fuites sont présentes (V) | Tests de clé ; double build, taux de hit 100 % |
| 2 | Activer le manifeste de traduction hérité : profil unique de la RX 6700 XT, lu à l'exécution depuis le dossier du cache | Mécanisme larp-amd `3682a945`, déjà chez VIper ; faisabilité démontrée par oopsmishap `c2ac6db6` | Échauffement par campagne | Aucune retraduction pour un changement dont la sortie par défaut est identique | P0 (I) ; mécanisme V | Faible (l'outil refuse un manifeste faux) | S à M | Présent mais vide (3 lignes d'en-tête, V) | L'outil lui-même ; compte de hits au démarrage |
| 3 | f32 vers f16 au plus proche pair en une addition f32 | lisan `af7fdf8c` | Traducteur, ALU RDNA 2 | 120 612 cas exacts au bit près sur RX 7700 XT ; trois plus lourds pixel shaders 37 % plus courts en DXIL ; 47,0 → 48,0 FPS (un point fixe, écart < 0,25) | P3 exactitude, P2 gain | Moyen (suppose une addition f32 arrondie au plus proche pair) | S à M | Non (4/86 lignes ; `f16_bits` par les bits, V) ; la RX 6700 XT prend ce chemin (`native_half=false`, V) | Exhaustif 2^32 sur CPU et z3, fuzzer, RGA, L4 |
| 4 | Retenue de `v_mad_u64_u32` calculée sur les dwords (contournement d'un défaut d'amdxc64) | Darner `fa0e0448` (port de jaxe #90) | Traducteur, fidélité AMD | 124 erreurs sur 324 → 0 sur RX 7900 XT ; WARP toujours juste | P3 (RDNA 3) ; RDNA 2 I | Faible | S | Non (`cmp(IULT, r, x)` en i64, `lower.rs` vers 11 080, V) | Porter le test GPU, le passer sur 6700 XT et WARP |
| 5 | Les attentes et signaux différés gardent une référence à leur fence | LarpCity `6e1c82a2` (#3033) | Stabilité, soumission | Use-after-free possible si le titre relâche la fence avant le signal ; 7 tests | P0 perf ; défaut V | Faible à moyen | M | Non (`Late::Signal(fence, value)` en `usize`, `host.rs:4737`/`8885` ; `Held::Signal` dans `queue.rs`, V) | Tests unitaires de durée de vie, rejeu de capture |
| 6 | Numéro de lane d'un pixel shader wave32 masqué à 31 sur des waves hôte de 64 | LarpCity `00779b82` | Fidélité RDNA 2 | Bandes horizontales sur le verre (`b37565055f2f7d3b`) sous RADV | P1 | Faible | S | Non (`console_lane()` renvoie la lane hôte pour les pixels, `lower.rs:6167`, V) | D'abord RGA (taille de wave des PS sur gfx1031), puis test GPU |
| 7 | Élargir une jointure de descripteur seulement dans un groupe d'une wave console ; restauration de `with_split_joins` par garde `Drop` | LarpCity `214411c5` | Correction de `LARP_AMD_WIDEN` | Interblocage possible : barrière de groupe dans une région élargie | P0 (raisonnement et tests) | Faible | S | Non (`widenable` sans test de taille de groupe, `lower.rs:10071`, V) | Tests portés ; vérifier la taille de groupe de `39f0` dans le dump |
| 8 | Passe une fois par image sur les vues de buffers du tas | lisan `455698a9` ou LarpCity `549b0dfc` (#4178) | CPU, soumission | 3 à 6 ms → 1,25 ms par image ; 45,6 → 46,9 FPS (3 passes par côté, RX 7700 XT) | P2 | Moyen (concurrence) | M | Non (10/104 et 8/182 lignes) | `LARP_CARD_TIMES` (intervalles), A/B en jeu ≥ 6 manches |
| 9 | Textures de changement de mip préparées par un thread dédié (`LARP_TEX_AHEAD`) | lisan `18138c9b` (diagnostic `5639f0b6`) | Saccades | Images > 40 ms 97 → 4, > 100 ms 7 → 0 (une conduite) | P2 | Faible (`OnceLock`, coupure `=0`) | S | Non (0/17 ; `mips.rs` ne diffère que de 24/9 lignes) | p99 et plus longue image en A/B, ≥ 6 manches |
| 10 | Échauffement : workers de pipeline sans double compilation d'un même shader, et traducteur plus rapide à sortie identique | LarpCity `1243a7b0` (#4434), `dc8fb7bd` (#2233), reste de `2d63cd79` (#1769), `c02d5602`, PR #3437 | Échauffement | −14 % de CPU de création (NVIDIA, A/B) ; −27 à −34 % de secondes-thread de traduction (ABBA, N=5 et N=3, 19 077 shaders) | P3 (sur NVIDIA ou CPU) | Faible si sortie identique | M chacun | Non (2/39, 40/272, 0/12 lignes) | `viper-lab translate` octet pour octet, Criterion |
| 11 | Constantes flottantes en ligne (codes 240 à 248) lues comme des doubles dans les opérandes 64 bits | Darner `6c8ce401` (jaxe #91) | Traducteur | 38 sur 39 cas changés, conformes à LLVM | P2 | Faible à moyen | S | Non (`src64` ne traite que 128..=208, V) | Preuve SMT et difftest |
| 12 | Partage du pool de render targets sur les cartes de 12 Go (`SHARE_UNDER` de 10 à 13 Gio) | lisan `536492a6` | Mémoire | 0,4 Go de moins, mips gardés, même FPS (37,8 contre 37,8) | P2 | Faible | 0 (variable `LARP_ALIAS_SHARE=1`) puis S | Non (`SHARE_UNDER = 10 << 30`, `cardmem.rs:279`, V) | A/B `LARP_ALIAS_SHARE=1` contre défaut, ligne mémoire |
| 13 | Stores et atomiques `global_*` clôturés à `s_barrier` | LarpCity `e60de8a5` (PR #2182, ouverte) | Correction mémoire | Aucun | P0 | Faible | S (fusion propre selon SA) | Non (SA ; `writes_uavs` sans `global_`, `lower.rs:3191`, V) | Diff ISA dans RGA, fuzzer |

### 1.2 Plus tard (sous condition)

| Élément | Projet, commit | Pourquoi plus tard | Coût (est.) |
|---|---|---|---|
| Accès qui chevauchent une page de 64 Kio, résolus sur les deux pages | LarpCity `9150c78a` ; Darner `8dc9c7e5`, `09913bf9` | Correction réelle, mais elle touche chaque load et store plat. Il faut d'abord compter combien d'accès du titre chevauchent | M |
| Préchauffage hors jeu du cache de traduction (`darner shaders` ou `preload`, avec tampons de reprise) | Darner `d13a67ca` et base ; Hydra `Warm-Shaders.cmd` ; LarpCity PR #3240 | Utile pour les campagnes ; à combiner avec l'étape 2 du chapitre 3 | M |
| Hygiène du magasin : une seule traduction pour des miss concurrents (`Flight`), élagage par âge | Darner `4cc87e1d` et base ; xmem `632d59d2` | Disque et doublons, gain non mesuré | S à M |
| Manifeste par programme (générations) | Conception VIper, chapitre 3 | Après l'activation du manifeste | M |
| Traces de dépendances dynamiques | Conception VIper, chapitre 3 | Recherche | L |
| A/B dans une même partie, en alternant des commutateurs | Darner `b9f577df`, `aed089af` ; VIctory `ab.rs` (SandBar `7c62f5b7`) | Infrastructure de mesure ; seulement pour les commutateurs modifiables en cours de partie | M à L |
| Échelle de retrait de classes de travail GPU (`DARNER_GPU_SKIP`) | Darner `871cb288` | Attribution du coût d'une image ; l'image est fausse pendant la mesure | M |
| Oracle RDNA 2 natif (noyaux AMDHSA via HIP) et tests d'une instruction sur le vrai compilateur | Expérience liée à la PR LarpCity #4694 ; ReVIctory `a501c1c` | Tranche les sémantiques disputées (#2095) ; lignée VIctory : réécrire | M à L |
| Modèles de référence exacts à la lane (EXEC, DPP, LDS, permlane) | Darner `oracle64.rs`, `crosslane_tests` | Étend le difftest, qui exclut LDS, DPP, SDWA et 64 bits | M à L |
| Ne pas créer sur AMD les pipelines « blob seul » | LarpCity PR #3349 (ouverte) | Mesuré sur RX 9070 XT ; vérifier d'abord le comportement du DxcCache sur la 6700 XT | S |
| Ne pas soumettre les listes vides intactes | LarpCity `d9645637` (#1230) | Deux régressions dans la lignée ReVictory ; ne porter que la version durcie | M |
| Mise à jour des seules constantes racine modifiées ; déduplication des états fixes ; balayage des tables hors du verrou de soumission | LarpCity `3bf768cf` (#1065), `54bf91a7` (#1557), `e33e3692` (#3986) | Chemin de soumission (9 ms avant envoi mesurés) ; sans mesure en jeu | M chacun |
| Mémoire : pipelines compute jamais lancés libérés, tas de requêtes partagés, morceaux réservés par taille, tampons mis à zéro en tas GPU_UPLOAD | lisan `9b7bd593`, `9be042bf`, `487c3929` | 12 Go ; `487c3929` suppose ReBAR (état inconnu chez le propriétaire) | M |
| Index de tas des requêtes de taille gardés à part dans l'optimiseur | LarpCity `17593790`, `c17045ac` (lignée AMD) | Plantages amdxc64 sur RX 9070 XT ; exposition RDNA 2 inférée | M |
| `RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES` ; TMin négatif borné ; rayons Inf refusés | LarpCity `7e0a7f08`, `67f33f49`, PR #1482 | Ray tracing ; A/B GPU nécessaire | S à M |
| Codes scalaires ≥ 128 refusés au lieu d'une panique | LarpCity `a5d03aaf` (#4293) | Robustesse ; le titre n'est pas touché | S |
| ABI de `ResourceDesc1` et pas d'`allocation_info2` | LarpCity `d165fd67` (#1825) | Vérifier d'abord si le titre appelle ces points d'entrée | M |
| Attente de fence par `SetEventOnCompletion(NULL)` | LarpCity `1a285779` (#2215) | Stabilité ; diff de 205 lignes | M |
| Spin de fence du titre remplacé par `WaitOnAddress` | LarpCity `25234f61` (#4477) | Hook propre à la build du titre ; gain CPU non mesuré | M |
| Optimiseur sans allocation (table d'expressions, faits en `Vec<u8>`) | LarpCity `841b6702` ; xmem `c8efb759` | Temps de traduction ; xmem a mesuré −31 % sur l'optimiseur (8 blocs appariés, A/A) | M |
| Warm manifest des pipelines | LarpCity `ecbd66eb` (#2007) | Sous-système des pipelines divergent ; blobs AMD de 986 octets (PR #3349) | L |
| Passes DXIL : simplification du CFG, phis flottants retypés | LarpCity `3cc15173` (#3758), `c63f5980` (#3883) | −0,06 % de taille de DXIL, aucune mesure GPU ; change environ 5 300 DXIL | M |
| `v_perm_b32` optimisé, `v_movrels` en arbre | LarpCity `efc9db1f` | À évaluer avec RGA sur les programmes chauds | M |

### 1.3 Jamais, ou pas sous cette forme

| Élément | Projet | Raison |
|---|---|---|
| Portée de la clé par fichier de sous-système, avec garde statique | LarpCity `6a792ee3` (#3683), `c1a36163` (#3875) | Sur les 51 commits du traducteur de VIper depuis la base, aucun n'aurait évité une retraduction complète (V, chapitre 3.3). Garde fragile : `90cbf681` a été trouvé après coup. Source brute hachée. Le modèle de test des renvois du cœur vers les sous-systèmes reste à reprendre |
| `LARP_HOST_FLOAT`, `USER_ZERO` | LarpCity `2502e452`, `038c34ec` | NVIDIA seulement |
| Formes exactes pour hôtes de 32 lanes (ombres en tuiles, réflexions) | LarpCity `3782be1c`, `2fb7dd36`, `ffc5094a`, `d0522978` | Hôtes de 32 lanes ; RDNA 2 n'y passe que par le retry wave64 |
| Retry sans le garde de blocage | LarpCity `101e63b9`, `5cb44871` | Utile seulement si la wave maximale est 32 ; RDNA 2 accepte 64 |
| Réciproque correctement arrondie là où un arrondi la lit | LarpCity `9b3d8db9` (#3251) | Le chemin AMD de VIper émet un `rcp` natif (`amd_fast_math`). RDNA 2 exécute la même instruction `v_rcp_f32` que la console (I). Inutile sur la carte du propriétaire |
| Version de traducteur incrémentée à la main, entrées périmées servies | ReVIctory (`TRANSLATOR_VERSION`) | Non sûr par construction |
| Repli des boucles « waterfall » pures | SandBar `789aab44` | Aucun test, aucune mesure ; idée à reprendre seulement avec une preuve z3 |
| Branche rcp, chargements vectoriels et optimisations | LarpCity PR #3510 (fermée) | La revue a trouvé un dword perdu et un changement d'arrondi. VIper a déjà le rcp arcp et les chargements de constantes fusionnés (`db3d0936`) |
| Pools ReBAR, pool WC en VRAM mappée | SandBar `cardpool.rs`, Darner | Darner rapporte des pertes de carte sur RX 6700 XT avec ReBAR (3 parties sur 4) ; risque élevé |
| Code repris de la lignée VIctory | VIctory et forks | DMCA (451) : réimplémenter, ne pas copier |
| Recompilation de fonctions du titre, packs de shaders téléchargés | ReVIctory `victory-recomp`, téléchargeur | Matériel du titre, sécurité, droit |

---

## 2. Fiches détaillées

Chaque fiche donne : projet ; lien ; date ; licence ; mécanisme ; dépendances ; pertinence ; gain annoncé et méthode ; preuve ; risque ; coût ; présence ; validation.

### 2.1 Hygiène de la clé du cache (rang 1)

**Lot de quatre corrections**

**a) Clé du retry wave32 sur AMD**
- **Source** : LarpCity [`90cbf681`](https://github.com/larpcity/larp/commit/90cbf6816b4a1d33c7a0ef1da1aec6795cb5d5a8), 9 décembre, branches `release/amd-v1.3.0` et `v1.3.1`, absente de `main`. GPL-3.0.
- **Mécanisme (V)** :
  - `rules_for` est calculé hors de la portée `with_forced_wave32`.
  - Sur un hôte de 64 lanes qui retraduit en formes de 32 lanes ce qui ne passe pas à 64, les règles `CODE` réservées aux hôtes wave32 n'entrent donc dans aucune clé.
  - Le correctif calcule aussi le condensé sous `with_forced_wave32` et hache les deux quand ils diffèrent.
- **Chez VIper (V)** : `code_rules` filtre `r.every_host || host_uses_wave32()` (`by_hash.rs:63`). `by_hash/code.rs` compte 3 règles `every_host: false`, et ces fichiers de données sont exclus des sources (`build.rs`). Éditer l'une de ces règles servirait donc une traduction périmée aux programmes retraduits sur la 6700 XT. Impact réel probablement rare (I).

**b) Fichiers de test hors des sources**
- **Idée** : LarpCity [`4a6c3766`](https://github.com/larpcity/larp/commit/4a6c37665a8d347721bad32dc11446205fe29882) (#3099).
- **Mesure annoncée** : 320 s contre 50 s d'échauffement, environ 3 100 secondes-worker, sur 3070 Ti, une observation (P1).
- **Chez VIper (V)** :
  - `src_hash.rs` retire bien les items `#[cfg(test)]`, dont la déclaration `#[cfg(test)] mod buffer_tests;`.
  - Mais `build.rs` hache tout de même le fichier `emit/buffer_tests.rs`, ainsi que `scalar_tests.rs` et `loop_exit_tests.rs` (ce dernier sous `cfg(all(test, windows))`).
  - 13 commits de VIper depuis la base ont touché ces fichiers (V : `git log origin/main..viper/viper/autolab -- …tests.rs | wc -l`).
- **Adaptation** : dans `build.rs`, parser avec `syn` (déjà utilisé) les déclarations `mod` des parents, et exclure les fichiers dont la déclaration porte un `cfg` qui implique `test`. LarpCity procède par motif de lignes et liste blanche, ce qui est plus fragile.

**c) Commutateurs hachés seulement s'ils sont posés, sans version du paquet**
- **Source** : Darner, `shader_cache.rs` `build()` et `append_setting_value` (SA).
- **Chez VIper (V)** : `host_values` (`shader_cache.rs:80-128`) hache `env!("CARGO_PKG_VERSION")`, puis `NOM=` pour chacun des 20 noms de `SWITCHES`, même quand il n'est pas posé.
- **Conséquence** : ajouter un commutateur désactivé par défaut, ce que VIper fait souvent, change la signature d'hôte. Le manifeste ne vaut alors plus, et toutes les clés changent.
- **Correctif** : n'écrire `NOM=valeur` que si la variable est posée, avec un octet de présence pour distinguer « non posé » de « vide », et retirer la version.

**d) Couverture des dépendances**
- **Source** : Darner `build.rs locked()` (SA).
- **Chez VIper** : `SOURCES` ne couvre que `src/*.rs`, ni `Cargo.lock` (zlib-rs, blake3…), ni `Cargo.toml`, ni `rust-toolchain.toml` (V : `larp-shader/build.rs`). Ajouter la fermeture de dépendances de `larp-shader` dans `Cargo.lock`, et le toolchain, est un durcissement de solidité.

**Fiche commune**
- **Dépendances** : aucune.
- **Pertinence** : cache, échauffement, solidité.
- **Preuve** : défauts V, gain P1.
- **Risque** : faible ; a) et d) ne peuvent qu'ajouter des invalidations.
- **Coût** : S pour l'ensemble.
- **Validation** :
  - test unitaire à la manière de `retry_with_wave32_forms_keys_what_the_retry_runs` ;
  - test de build : modifier un fichier de test, `SOURCES` ne doit pas bouger ;
  - deux démarrages successifs, l'un avec un nouveau commutateur non posé : 100 % de hits.

### 2.2 Activer le manifeste de traduction (rang 2)

- **Source** : le mécanisme est déjà chez VIper, hérité de larp-amd [`3682a945`](https://github.com/iceboerg00/larp-amd/commit/3682a945b5e4805f4cf67e218b8f16dc24854f03) (6 décembre) : `emit/key.rs`, `shader_manifest.rs`, `spot_check` et marque périmée (V).
- **Faisabilité** : le fork oopsmishap l'a exécuté à cette échelle, [`c2ac6db6`](https://github.com/oopsmishap/larp-amd/commit/c2ac6db66a1b28721a0d37bff20832681b272106), 9 profils × 19 094 programmes (SA).
- **Mécanisme (V)** :
  - Quand le manifeste porte ces sources et la signature d'hôte, la clé ne prend plus le condensé des sources mais `EPOCH` et les `REVISIONS` actives sur l'hôte.
  - L'outil de contrôle (`cargo test -p larp-gpu --release --lib shader_manifest::translation_manifest -- --ignored`) traduit tout le corpus `created-shaders.bin` pour chaque profil de `HOSTS`.
  - Il refuse d'écrire le manifeste si une sortie a changé sans qu'une révision active ait changé.
  - Il garde déjà, par profil, le condensé de règles et le condensé de traduction de chaque programme.
- **Chez VIper** : `translation-manifest.txt` ne contient que 3 lignes d'en-tête. La clé est donc toujours celle des sources (V).
- **Adaptation** :
  1. Un profil qui reproduit la signature exacte du poste du propriétaire (RX 6700 XT, ses commutateurs).
  2. Le manifeste lu à l'exécution depuis le dossier du cache quand ses sources égalent celles de l'exécutable, plutôt qu'inclus par `include_str!`. Le cycle « commit du manifeste, recompilation, campagne » disparaît : l'outil et le jeu sont le même build, la solidité reste celle de l'outil.
  3. L'outil comme étape 0 du prompt de campagne Codex.
- **Remarque (SA)** : le profil `amd-wave64-hfl-on` de `HOSTS` double le défaut depuis que `heap_first_lane` est actif par défaut sur AMD.
- **Gain (I)** : la règle de VIper (« octet pour octet comme avant, commutateurs non posés », tests `bytes_are_as_before_*`) fait que la majorité des changements du traducteur laisse la sortie par défaut identique. Pour ceux-là, la campagne démarre avec un cache chaud.
- **Coût de l'outil** : une traduction du corpus par profil, soit environ 2 400 à 3 400 secondes-thread pour 19 000 programmes selon les chiffres de LarpCity. C'est une **estimation** d'environ 4 à 8 minutes sur les 12 threads du 5600G, hors jeu, à pleine charge.
- **Preuve** : P0 (gain), mécanisme V. **Risque** : faible. **Coût** : S à M.
- **Validation** : le refus de l'outil sur un changement délibéré ; le compteur de hits au démarrage ; `spot_check` en jeu.

### 2.3 f32 vers f16 au plus proche pair en une addition (rang 3)

- **Source** : lisan [`af7fdf8c`](https://github.com/missionaryj/lisan-al-gaib/commit/af7fdf8c1740721a37b993f4bf745a3e2348ee98), 7 décembre, GPL.
- **Mécanisme (V)** : `Lower::f16_bits_nearest`.
  - `E` est l'exposant de |f|, borné à [−14, 15].
  - On ajoute `M = 2^(E+13)` à |f| en addition f32 arrondie au plus proche pair. L'ULP de la somme vaut l'espacement des demi-flottants à `E`.
  - Les bits au-dessus de `M` comptent les unités du demi-flottant. Le résultat vaut `(m >> 13) − 126·1024 + unités`, saturé à `0x7C00`.
  - NaN quieté, signe réinjecté. Environ 19 opérations contre 35 à 40.
- **Pertinence (V)** : chez VIper, `f16_bits` (`lower.rs:5740`) prend le chemin natif seulement si `half_convert::native()` est vrai, ou si l'arrondi est vers zéro avec `native_ops`. Sur la 6700 XT, la campagne donne `native_half=false` : les conversions au plus proche pair passent par la version longue sur les bits.
- **Gain annoncé** :
  - 120 612 cas exacts au bit près sur RX 7700 XT (milieux, ±1 ULP, dénormaux, débordement, NaN) : P3 pour l'exactitude ;
  - les trois pixel shaders les plus lourds font 37 % de DXIL en moins ;
  - 47,0 → 48,0 FPS sur un point fixe de 60 s, écart entre deux exécutions du même build < 0,25 FPS : P2.
- **Risque** :
  - Le correctif suppose que l'hôte arrondit l'addition f32 au plus proche pair et qu'aucun drapeau fast-math ne touche l'opération. À vérifier dans le DXIL de VIper (`amd_fast_math` ne pose `arcp` que sur `rcp`, I).
  - Le cas FTZ est couvert par construction : la somme est normale dès que `M ≥ 2^−1`.
- **Coût** : S à M ; le bloc est autonome.
- **Présence** : 4/86 lignes.
- **Validation** :
  - preuve z3 en arithmétique flottante (`fp.add RNE`) contre la référence entière ;
  - balayage exhaustif des 2^32 entrées sur CPU (quelques minutes) ;
  - fuzzer ;
  - RGA : nombre d'instructions des trois plus gros pixel shaders ;
  - L4 du laboratoire GPU ;
  - en jeu : A/B, six manches.

### 2.4 Retenue de `v_mad_u64_u32` (rang 4)

- **Source** : Darner [`fa0e0448`](https://github.com/tyr0nsur/Darner/commit/fa0e04486d135f6ca6c90c7603f52b6d686bf556), 1er décembre, port de eikkapine/jaxe #90, GPL.
- **Mécanisme (V, message et diff)** : la retenue `r < c` est calculée sur les dwords (poids fort d'abord) au lieu d'un `icmp ult` i64. Quand l'addende partage un registre avec le second facteur, amdxc64 donne une mauvaise retenue.
- **Chez VIper (V)** : `"v_mad_u64_u32"` (`lower.rs:11059`) fait `cmp(c, pred::IULT, r, x)` en i64. Selon le SA, `compare()` 64 bits est aussi un seul `icmp` i64, alors que Darner cite un correctif de l'amont (`cc7ec2a531`) qui passe par les dwords.
- **Gain** : RX 7900 XT, pilote 32.0.32015.7029. Faux dans 124 des 324 exécutions de la forme `v[2:3]` avant, 0 après ; WARP toujours juste. P3 sur RDNA 3 ; RDNA 2 inféré, même compilateur DX12 d'AMD.
- **Risque** : faible. **Coût** : S.
- **Validation** : porter le test `v_mad_u64_u32_matches_its_definition` et le passer sur la 6700 XT (pilote 32.0.21045.29003) et WARP ; ajouter l'arithmétique 64 bits au difftest.

### 2.5 Références de fence pour les signaux et attentes différés (rang 5)

- **Source** : LarpCity [`6e1c82a2`](https://github.com/larpcity/larp/commit/6e1c82a249eb1ccbfc7827e426aa54cdb86d12d6) (#3033), 8 décembre. Repris par ReVIctory [`b5f15ff5`](https://github.com/ReTerryDavis/ReVIctory/commit/b5f15ff5f72ac4b5529e12d6f57e478dd56fb620), qui ajoute la construction paresseuse des jobs.
- **Mécanisme (V pour la structure, SA pour le détail)** : les `Late::Signal`, attentes et signaux joints en file tiennent une `FenceRef` (AddRef/Release COM) jusqu'à consommation. Un signal posé immédiatement ne prend pas de référence. 7 tests de durée de vie.
- **Chez VIper (V)** : `Late::Signal(fence, value)` stocke un `usize` relu plus tard par `crate::fence::set(fence as crate::object::This, value)` (`host.rs:8885`) ; `Held::Signal(fence, value)` dans `queue.rs`. Si le titre relâche la fence avant le signal différé, c'est un use-after-free (I).
- **Gain** : stabilité. ReVIctory annonce aussi −12 à −50 % sur la préparation de la file, mesuré sous WARP, sans FPS.
- **Preuve** : P0 en jeu. **Risque** : faible à moyen (comptage de références). **Coût** : M, porter depuis LarpCity, dont l'arborescence est celle de VIper.
- **Validation** : tests unitaires ; rejeu de capture ; une partie longue en build `diagnostics`.

### 2.6 Numéro de lane d'un pixel shader wave32 sur une wave hôte de 64 (rang 6)

- **Source** : LarpCity [`00779b82`](https://github.com/larpcity/larp/commit/00779b829190dbc81138a4289a465cd87181bc0d), 7 décembre.
- **Mécanisme (V)** :
  - Pour `v_mbcnt_lo_u32_b32 vN, -1, x` dans un programme wave32, quand l'hôte gère les masques et que le masque est « toutes lanes », le résultat est masqué par 31.
  - Avant, chaque lane ≥ 32 d'une wave hôte de 64 recevait 32.
  - Programme verre `b37565055f2f7d3b` : bandes horizontales scintillantes (sous RADV).
- **Chez VIper (V)** : `console_lane()` (`lower.rs:6167`) renvoie `lane_index()` quand il n'y a pas d'échange, ce qui est le cas des pixels et vertex. Le chemin `v_mbcnt` (`lower.rs:13252-13310`) n'applique pas de masque.
- **Condition** : que le pilote DX12 d'AMD exécute les pixel shaders en wave64 sur gfx1031. La campagne note « des waves de 32 à 64 lanes » sans préciser l'étage (I).
- **Preuve** : P1. **Risque** : faible. **Coût** : S.
- **Validation** : `viper-lab backend rga` sur un pixel shader traduit pour connaître la taille de wave ; puis un test GPU pixel sur la carte.

### 2.7 Élargir une jointure de descripteur seulement dans un groupe d'une wave console (rang 7)

- **Source** : LarpCity [`214411c5`](https://github.com/larpcity/larp/commit/214411c554c335a27375bf6c3e79cd750d132944), 6 décembre, revue de #1347.
- **Mécanisme (V)** :
  - `split_join` ne demande l'élargissement que si le groupe compte au plus une wave console (`threads.product() <= 32 ou 64`).
  - Dans un groupe de plusieurs waves, chaque wave déciderait seule de la branche élargie, et une barrière de groupe dans la région attendrait des waves qui n'y entrent jamais.
  - `with_split_joins` restaure son réglage par une garde `Drop`, ce qui protège d'une panique attrapée par un worker.
- **Chez VIper (V)** : `widenable` (`lower.rs:10071`) teste l'étage, wave64 et wave32, `LANE_PAIRS`, `LOCAL_WAVES`, `amd_widen_here()` et `whole_blocks`, mais pas la taille de groupe. Avec `LARP_AMD_WIDEN` (pris de lisan `e2381eb2`, liste par défaut `39f0`), VIper élargit sur AMD.
- **Preuve** : P0, raisonnement et tests GBV. **Risque** : faible. **Coût** : S.
- **Validation** : tests portés ; lire la taille de groupe de `39f0e9aeb156a61c` dans le dump (`viper-lab console`) ; rejeu de capture de niveau A de `39f0` avec et sans élargissement.

### 2.8 Passe une fois par image sur les vues de buffers du tas (rang 8)

- **Sources** :
  - lisan [`455698a9`](https://github.com/missionaryj/lisan-al-gaib/commit/455698a97972d8316c5a991816ee32ad56e4da1c), 9 décembre ;
  - LarpCity [`549b0dfc`](https://github.com/larpcity/larp/commit/549b0dfc2fccb95b3f5520853c16c77d468f146c) (#4178), 9 décembre. Deux implémentations indépendantes du même problème.
- **Mécanisme lisan (V, message et statistiques)** :
  - la liste des copies à rafraîchir n'est reconstruite que si une borne de span bouge ;
  - les plages surveillées sont triées par début ; un changement ne regarde que les plages commençant jusqu'à 1 Mio avant (environ 90 000 testées avant) ;
  - environ 6 400 rafraîchissements regroupés sous un seul verrou ;
  - suppression de la table globale des rafraîchissements entiers.
- **Mécanisme LarpCity (V, message)** :
  - spans publiés mis en cache en `Arc<[…]>`, cases inchangées sautées ;
  - porte par image monotone (`fetch_max`) ;
  - la table globale `WHOLE` remplacée par `Shadow::whole_at` atomique.
- **Gain** :
  - lisan : 3 à 6 ms → 1,25 ms par image sur le thread d'enregistrement ; 45,6 → 46,9 FPS, 3 passes par côté, RX 7700 XT, Vice City (P2) ;
  - LarpCity : microbenchmark ignoré, pas de chiffre en jeu.
- **Pertinence** : la campagne mesure 9,0 ms « avant l'envoi d'une soumission ».
- **Risque** : moyen (concurrence). **Coût** : M. **Présence** : 10/104 et 8/182 lignes.
- **Validation** : `viper-lab cardtimes` (intervalles) ; puis A/B en jeu, six à dix manches appariées. Choisir une seule des deux versions.

### 2.9 `LARP_TEX_AHEAD` (rang 9)

- **Source** : lisan [`18138c9b`](https://github.com/missionaryj/lisan-al-gaib/commit/18138c9b482847846d761ea5acf0d700c25dd1d9), 8 décembre. Le diagnostic qui l'a trouvée est [`5639f0b6`](https://github.com/missionaryj/lisan-al-gaib/commit/5639f0b6c805757f93ff1131949fa1d8333e0609).
- **Mécanisme (V, message et statistiques)** :
  - `open_change` confie la texture hôte d'un changement de mip à un thread « mip textures ahead », qui la crée pendant que le titre lit les octets.
  - `Hosted::texture` est un `OnceLock` : la soumission qui arrive la première la crée comme avant.
  - Un changement abandonné est sauté ; `LARP_TEX_AHEAD=0` désactive.
- **Gain** : une conduite sur RX 7700 XT avec zoom, mitraillage latéral et tir. Images > 40 ms de 97 à 4, > 100 ms de 7 à 0 (P2 : une seule session, l'auteur dit qu'une longue reste à faire).
- **Pertinence** : le p99 et la plus longue image de la campagne (jusqu'à 581 ms) montrent des saccades.
- **Risque** : faible. **Coût** : S. **Présence** : 0/17 ; `mips.rs` de VIper ne diffère du parent du commit que de 24/9 lignes.
- **Validation** : p99 et plus longue présentation en A/B, ≥ 6 manches avec la même conduite.

### 2.10 Échauffement : création de pipelines et vitesse du traducteur (rang 10)

- **LarpCity [`1243a7b0`](https://github.com/larpcity/larp/commit/1243a7b09f00129114726d15fea8db49b944b666) (#4434)**
  - Mécanisme (V, message) : `Queue::pop` suit les shaders dont un worker fabrique encore le premier pipeline, et prend le premier pipeline graphique, dans les 256 de tête, qui n'en partage aucun. Seul l'ordre change.
  - Mesure : NVIDIA, cache pilote froid, 12 workers. 22 882 pipelines : 8 354 → 7 164 s CPU (−14 %), 5 943 → 7 départs en double, mur 1 056 → 1 019 s (P3 pour NVIDIA).
  - Sur AMD : inféré, selon que le pilote recompile par pipeline.
- **LarpCity [`dc8fb7bd`](https://github.com/larpcity/larp/commit/dc8fb7bd8181ce2e423822327d975658b69e911e) (#2233), sur [`2d63cd79`](https://github.com/larpcity/larp/commit/2d63cd79f312485381d2c45364ac6eadfc1e4515) (#1769)**
  - Mécanisme (V, message), sortie identique octet pour octet :
    - `live_edges` élagué par inclusion de conditions (`Walked`) ;
    - index `Readers` (`loaded_uses`, `sampler_loads`) ;
    - tables invariantes du retry dans `Fixed` ;
    - `widen_with` réutilise la structure ;
    - `without_skips` fait une seule fois ;
    - table unique et mémo `ite` à adressage ouvert pour les BDD.
  - Mesure : 19 077 shaders, 20 threads, ABBA, médianes. Waves de 32 (N=5) : mur −39 %, secondes-thread −27 %. Waves de 64 (N=3) : mur −44 %, −34 % (P3, CPU).
  - Chez VIper : `MAX_KNOWN` et l'`ite_cache` des BDD existent (TibixDev), mais pas `Walked`, `Fixed`, `widen_with`, `sampler_loads` ni `loaded_uses` (V : `git grep`).
- **Compléments**
  - [`c02d5602`](https://github.com/larpcity/larp/commit/c02d56020cf03262fa72cc9276d573afcabf7a3a) : parcours creux des registres vivants (V, 12 lignes).
  - PR #3437 (SA) : réessayer tous les phis en échec en une ronde. 1 033 → 69 redémarrages, −10,3 % de `translate --jobs 8`, une passe.
- **Coût** : M chacun, avec des conflits dans `lower.rs` et `structure.rs`.
- **Validation** : `viper-lab translate` sur le dump, condensés DXIL identiques pour chaque stratégie ; `cargo bench -p larp-shader --features lab --bench translator`.

### 2.11 Constantes flottantes en ligne dans les opérandes 64 bits (rang 11)

- **Source** : Darner [`6c8ce401`](https://github.com/tyr0nsur/Darner/commit/6c8ce401f673447bb3545d6bdf0a0c25bc877ef9), 1er décembre (jaxe #91).
- **Mécanisme (SA)** : table `inline_f64` pour les codes 240 à 248 dans `src64` et le lecteur scalaire 64 bits ; avant, les bits flottants étaient étendus par des zéros.
- **Chez VIper (V)** : `src64` ne traite que `128..=208`.
- **Preuve** : P2 ; valeurs attendues selon LLVM, pas selon la console.
- **Coût** : S.
- **Validation** : SMT contre la documentation ISA RDNA 2 ; difftest.

### 2.12 Pool de render targets partagé sur 12 Go (rang 12)

- **Source** : lisan [`536492a6`](https://github.com/missionaryj/lisan-al-gaib/commit/536492a6ff71de7b092af2abf260127c67ec5e7c), 7 décembre.
- **Mécanisme (V)** : `SHARE_UNDER` passe de 10 à 13 Go.
- **Gain** : sur RX 7700 XT, le budget tombe de 11,3 Go au menu à 10,0 Go en jeu. Non partagé, le layer restait au-dessus de sa cible et perdait tous les mips gardés. Partagé : 0,4 Go de moins, même FPS, 37,8 contre 37,8 (P2).
- **Chez VIper (V)** : `SHARE_UNDER = 10 << 30` (`cardmem.rs:279`), et `LARP_ALIAS_SHARE=1` force le partage. Le test ne coûte donc aucun code.
- **Validation** : A/B `LARP_ALIAS_SHARE=1` avec `LARP_MEM_LINE` (lisan) ou la ligne mémoire de VIper ; seulement ensuite, changer le seuil.

### 2.13 Stores `global_*` clôturés à `s_barrier` (rang 13)

- **Source** : LarpCity [`e60de8a5`](https://github.com/larpcity/larp/commit/e60de8a5), branche `agent/flat-uav-barrier`, PR #2182 ouverte.
- **Mécanisme (SA)** : `writes_uav` compte aussi les stores et atomiques non-LDS `global_*` ; la barrière prend alors le mode `1|2|8`.
- **Chez VIper (V)** : `writes_uavs` (`lower.rs:3191`) ; le SA indique que seuls Image et Buffer y sont comptés.
- **Complément (SA)** : oopsmishap [`d831cce7`](https://github.com/oopsmishap/larp-amd/commit/d831cce7524e83274e1bb70481724ea7acc8b83f), point fixe par barrière qui retire `gl0/gl1_inv` des barrières qui ne touchent que la LDS.
- **Preuve** : P0. **Coût** : S ; `merge-tree` sans conflit selon le SA.
- **Validation** : diff ISA dans RGA, fuzzer ; `viper-census` pour compter les programmes concernés.

### 2.14 Éléments « plus tard » : précisions utiles

- **Accès qui chevauchent une page** : LarpCity [`9150c78a`](https://github.com/larpcity/larp/commit/9150c78a553b7499f9f2f13399a0dca5af51291a) ; Darner `8dc9c7e5`, `09913bf9`.
  - Mécanisme (SA) : `memory_group` cherche la page suivante et coupe l'accès.
  - Chez VIper : 6/417 lignes ; `memory_flat` fait une seule recherche (SA).
  - À faire avant : compter les accès dwordx2 à x4 et `s_load` qui chevauchent 64 Kio (instrumentation `diagnostics`).
- **Préchauffage hors jeu** (Darner `precompile`, [`d13a67ca`](https://github.com/tyr0nsur/Darner/commit/d13a67cad7d243bc735c103ade88f36b4c8e0b81)), d'après le SA :
  - ouvre d'abord l'hôte D3D12 pour que la clé soit celle d'une vraie partie ;
  - traduit tous les conteneurs sur tous les cœurs ;
  - tampons `precompiled-<clé16>.txt` par fichier, pour la reprise.
  - Hydra `Warm-Shaders.cmd` (lu comme texte) lance `victory.exe preload --used|--all` avec les mêmes réglages que la partie.
  - LarpCity PR #3240 traduit `shaders.rpf` pendant les temps morts : 25 889 conteneurs contre 19 061 créés.
- **A/B dans une même partie** (Darner `b9f577df`, VIctory `ab.rs`) :
  - alterne toutes les combinaisons de 8 commutateurs au plus, toutes les N secondes ;
  - journal par phase (moyenne, médiane, p99, temps carte) ;
  - neutralise la dérive de scène et thermique.
  - Complète les ≥ 6 manches appariées de VIper sans les remplacer.

---

## 3. Invalidation granulaire du cache de shaders

### 3.1 La clé de VIper aujourd'hui (V)

`shader_cache::build()` combine :
- soit `LARP_SHADER_SOURCES`, le condensé BLAKE3 des sources de `larp-shader/src` canonisées en jetons `syn` sans commentaires ni items `#[cfg(test)]` (`src_hash.rs`) ;
- soit, si le manifeste le valide, le condensé de `EPOCH` et des `REVISIONS` actives (`emit/key.rs`) ;
- avec `LARP_SHADER_CACHE_SOURCE` (le codage des entrées) et `host_values`.

Chaque entrée ajoute :
- le mode 32 lanes ;
- `diagnostics` ;
- `rules_for(container)`, les règles par hachage du programme, dont les fichiers de données sont hors des sources ;
- un octet par programme pour la liste apprise et `LARP_AMD_WIDEN`.

Garde-fous en mode révisions :
- `spot_check` retraduit à basse priorité le 10e hit puis un sur 1 000, jusqu'à 16 ;
- une différence pose une marque périmée, et le démarrage suivant revient à la clé par les sources.

Le manifeste est vide : en pratique, toute modification de `larp-shader/src` retraduit les 19 045 programmes du dump (V).

Défauts relevés (détails en 2.1) :
- fuite du retry wave32 ;
- fichiers de test hachés ;
- commutateurs non posés et version du paquet hachés ;
- dépendances non couvertes.

### 3.2 Ce qui existe ailleurs

**LarpCity `main` : condensés de sous-systèmes « portés » par programme (V)**

Sources : [`6a792ee3`](https://github.com/larpcity/larp/commit/6a792ee3a6bb065c8aeef4361558cb8935a7d0e6) (#3683), [`c1a36163`](https://github.com/larpcity/larp/commit/c1a36163764faac4977612ebd27c330a9556063d) (#3875), tests [`29ca0f9f`](https://github.com/larpcity/larp/commit/29ca0f9f52fcaa7c0c7ac7d1ed9052d6294568a1).

- **Découpage** : huit fichiers sortent de `larp_shader::sources()` (texte brut, `include_str!`, commentaires compris) pour devenir `scoped_sources()` : `emit/alike.rs`, `own_bits.rs`, `rayquery.rs`, `sites/plan.rs`, `bitcode/pairs.rs`, `intersect.rs`, `lower/perm.rs`, `counted.rs`. Quatre autres deviennent `aux_sources()`, jamais exécutés par `translate`.
- **Calcul** : `rules_for` ajoute au condensé du programme le BLAKE3 du source d'un sous-système, derrière une étiquette, seulement quand une garde dit que ce programme l'exécutera :

  | Étiquette | Sous-système | Garde |
  |---|---|---|
  | 11 | `rayquery` et `sites/plan` | entrée de la table `sites` |
  | 12 | `alike` | abaissement `ALIKE` |
  | 13 | `own_bits` | CS wave64 de plus de 32 threads sur hôte wave32 |
  | 14 | `pairs` | `Rule::LanePairs` sur CS wave64 et hôte wave32 |
  | 15 | `intersect` | opcode `image_bvh*` |
  | 16 | `perm` | `v_perm_b32` ou `v_movrel*` |
  | 17 | `counted` | branche arrière ou site |

- **Gardes 15 à 17** : `gfx10::scan_features` parcourt le code GFX10 patché. En cas d'erreur de décodage, il renvoie `CodeFeatures::ALL` (échec fermé). `s_setpc_b64` est traité comme une branche arrière par prudence.
- **Garde-fous** :
  - compteurs de passage en test (`FIND_HITS`, `SYNTHETIC_HITS`) qui affirment qu'un sous-système n'a pas tourné quand sa garde est fausse (`scoped_reachability_witness`) ;
  - test textuel qui fige la liste exacte des renvois du cœur vers les sous-systèmes (`core_reaches_scoped_only_at_known_sites`) et leurs exports ;
  - test d'isolement : inverser chaque condensé ne change que les programmes concernés ;
  - test sur disque : un seul miss par sous-système modifié.
- **Faiblesses** :
  - la garde est calculée hors du contexte d'exécution : `90cbf681` a dû ajouter le cas du retry wave32 sur AMD après la fusion ;
  - le test des renvois est textuel ;
  - le cœur (`lower.rs`, `mod.rs`, `bitcode.rs`…) reste global ;
  - le texte haché est brut, donc un commentaire invalide aussi.

**LarpCity PR #3941, ouverte (SA)** : l'entrée VSH2 stocke la clé `(len, fnv)` du code et 5 bits de « ProgramFacts », pour recalculer le condensé des règles, étiquettes portées comprises, sans décompresser ni décoder.

**Darner (SA)**
- Clé grossière : jetons sans commentaires ni tests, `Cargo.toml` et `Cargo.lock` de la crate, toolchain, `FORMAT`, 71 commutateurs `KEYED` par valeur, plus tous les autres `DARNER_*` découverts par `build.rs` et hachés seulement s'ils sont posés.
- `rules_for` existe, mais n'est pas appelé.
- La consigne est de grouper les changements du traducteur et de lancer `darner preload --all` une fois.

**VIctory-xmem (SA)**
- Révision de fork incrémentée à la main, plus des révisions par conteneur (liste longueur plus BLAKE3).
- Un hit d'un autre build retraduit l'entrée et la compare (STALE, REFRESHED, CHANGED) : c'est un audit, pas une économie.
- GC des entrées non vues depuis 14 jours (`632d59d2`).

**ReVIctory (SA)**
- `TRANSLATOR_VERSION` manuelle ; les entrées périmées sont servies, ce qui n'est pas sûr.
- Invalidation par un prédicat sur la sortie mise en cache (`a1eeb8d`, `RQ_MULTI_REV`) : seule une douzaine de shaders RT retraduits.

**Hydra (SA)** : a copié `emit/key.rs` de larp-amd (EPOCH et REVISIONS).

**Outils de comparaison (SA)** : LarpCity PR #2507 `translate-ab` construit deux révisions et compare le DXIL de chaque programme de l'archive pour les deux tailles de wave. A/A : 0 différence ; environ 98 s par passe.

### 3.3 Ce qui marcherait pour VIper (mesuré sur son historique, V)

Les 51 commits de VIper qui touchent `crates/larp-shader/src` depuis la base touchent surtout :

| Fichier | Commits |
|---|---|
| `lower.rs` | 22 |
| `mod.rs` | 16 |
| `bitcode.rs` | 12 |
| `scalar.rs` | 10 |
| `lib.rs` | 9 |
| `shader.rs` | 8 |
| `key.rs` | 6 |

Aucun ne touche seulement des fichiers que LarpCity porte par sous-système, et aucun ne touche seulement des tests (V : boucle `git show --name-only` sur `origin/main..viper/viper/autolab`, résultat `only_scoped=0`, `only_tests=0`).

**Conclusion** : le découpage statique par fichier de LarpCity n'aurait évité aucune retraduction complète à VIper.

En revanche, la discipline de VIper (nouveau comportement derrière un commutateur désactivé par défaut, sortie par défaut gardée octet pour octet, tests `bytes_are_as_before_*`) rend l'invalidation par **équivalence de sortie** très rentable. C'est exactement ce que fait le manifeste hérité, aujourd'hui inutilisé.

### 3.4 Conception proposée, par étapes

**Étape 0 (S, tout de suite)** : les quatre corrections de 2.1.

**Étape 1 (S à M) : manifeste local, profil unique (2.2)**
- `larp shaders verify` (ou la commande de test existante) traduit le corpus du PC avec le profil exact de l'hôte.
- Il écrit `translation-manifest.local.txt` dans le dossier du cache : sources, `cache_source`, corpus, signature, révisions, condensé des sorties.
- Le jeu le lit si `sources` et `cache_source` égalent les siens.
- Effet : un changement dont la sortie par défaut est identique ne retraduit rien en jeu.
- Coût : une traduction hors jeu, à pleine charge, avant la campagne (environ 4 à 8 min estimées sur le 5600G).

**Étape 2 (M) : générations par programme**
- Le manifeste local garde, par programme du corpus, `gen_P` : l'identifiant des sources pour lesquelles sa sortie a changé la dernière fois.
- Clé d'une entrée : `H(conteneur, signature, rules_for, gen_P)`.
- L'outil compare la sortie de chaque programme à celle du manifeste précédent : identique, il garde `gen_P` ; différente, il prend la nouvelle génération.
- Un programme hors corpus revient à la clé par les sources, ce qui est sûr.
- Effet : un changement qui modifie 50 programmes sur 19 045 n'en retraduit que 50 en jeu. Les blobs de pipelines, indexés par les octets DXIL, restent valides pour les 18 995 autres.
- **Solidité** : égalité exacte des sorties sous la signature exacte de l'hôte, comme aujourd'hui. Le `spot_check` reste, pour les dépendances d'exécution oubliées dans la signature.

**Étape 3 (L, recherche) : traces de dépendances dynamiques**
- Principe : la mémoïsation à traces vérifiées (rouge-vert de rustc, Salsa, « Build systems à la carte »).
- `build.rs` calcule, avec `syn` comme `src_hash.rs`, un condensé par fonction, et un condensé global pour tout ce qui n'est pas une fonction : types, constantes, statiques, macros, `Cargo.lock`.
- Un attribut procédural `#[traced]` sur les fonctions du traducteur pose un bit dans un ensemble par thread. L'entrée du cache stocke l'ensemble des unités exécutées et leurs condensés.
- Un hit exige que chaque unité tracée ait toujours le même condensé.
- Effet : on supprime aussi la traduction de vérification pour les programmes qui n'ont pas exécuté les fonctions modifiées.
- **Risques** : surcoût de l'instrumentation (inconnu, à mesurer avec Criterion) ; pointeurs de fonction et appels génériques inter-crates à couvrir par le condensé global.
- **Validation** : la mutation d'une fonction ne doit invalider que les programmes qui l'ont tracée, et la sortie de tous les autres doit rester identique sur le dump (`viper-lab translate`).
- C'est la généralisation sûre de ce que LarpCity approxime par des gardes statiques.

**Complément (M) : préchauffage hors jeu**
- Commande `larp shaders warm` à la manière de Darner `precompile` : hôte D3D12 ouvert d'abord, tous les cœurs, tampons de reprise.
- Elle traduit seulement les programmes dont la clé a changé, avant la campagne, et peut créer les pipelines de la liste `drawn` (le prompt de la campagne du 9 indique `pipeline_hold=drawn` ; le défaut du code reste `all`, V).
- Avec `1243a7b0` (rang 10), l'échauffement en jeu devient marginal.

---

## 4. Architecture de synchronisation avec l'amont

### 4.1 Principes

- L'amont est lu dans un **miroir séparé**, jamais dans le clone de travail.
- Toute exécution de code étranger se fait après lecture humaine du diff, dans un runner CI isolé et sans secrets. Construire un commit étranger exécute ses `build.rs` et ses macros.
- Rien n'est jamais fusionné automatiquement : l'outil classe et prépare, un humain décide.
- Chaque portage porte une remorque de provenance : `Upstream: larpcity/larp@<sha>` ou `Upstream-PR: larpcity/larp#<n>`, et `Provenance: clean-room` pour les idées de la lignée VIctory.

### 4.2 Sources surveillées

| Source | Refs | Fréquence |
|---|---|---|
| iceboerg00/larp-amd | `main`, PR ouvertes et fermées | quotidienne |
| larpcity/larp | `main`, `release/amd-*`, PR ouvertes avec `crates/larp-shader`, `shader_cache.rs`, `Cache: FULL` | quotidienne |
| missionaryj/lisan-al-gaib | `main` | quotidienne |
| tyr0nsur/Darner (miroir) | `main` | hebdomadaire |
| ReTerryDavis/ReVIctory, lobomfz/VIctory-xmem, SandBar | `main`, PR | hebdomadaire, idées seulement |
| VGLALALA/ReVictory-RDNA3, oopsmishap/larp-amd, shelbykb2/larp-rx6800 | `main` | hebdomadaire |

### 4.3 Outils : `viper-lab upstream`

Toutes les sorties sont en JSON Lines, au format `viper.upstream/1`.

1. **`fetch`**
   - Tient un miroir nu, par exemple `~/.viper/upstream.git`, et un état `state.json` (dernière tête vue par ref).
   - Récupère les métadonnées des PR par `gh api`.
   - Automatique (planifié en CI).
2. **`triage [--since state]`**, pour chaque nouveau commit :
   - **Domaine par chemins** : traducteur (`crates/larp-shader/src/**`), clé du cache (`shader_cache.rs`, `build.rs`, `src_hash.rs`, `by_hash/`), soumission (`host.rs`, `queue.rs`, `draw.rs`, `fence.rs`), mémoire (`heaps.rs`, `cardmem.rs`, `mips.rs`), propre au titre (`shaders/replace`, tables par hachage), docs et CI.
   - **Présence chez VIper**, à trois niveaux :
     1. identifiant de patch (`git cherry`) ;
     2. remorques `Upstream:` et numéros `(#NNNN)` ou « pull request NNN » dans les messages de VIper ;
     3. part des lignes ajoutées retrouvées dans le même fichier (le script de ce rapport). Seuils : ≥ 80 % présent, ≤ 20 % absent, sinon partiel.
   - **Impact cache** : lecture des mentions `Cache: FULL/NONE` de LarpCity.
   - **Score** : pertinence × preuve / coût, absent seulement.
   - Automatique.
3. **`conflicts <commit>`**
   - `git merge-tree --write-tree` contre `viper/autolab` ; liste des fichiers et morceaux en conflit.
   - Croisement avec la carte des régions possédées par VIper : `git blame` sur `viper/autolab`, lignes dont le dernier commit n'est pas dans l'amont. On distingue ainsi « conflit avec nos modifications » de « région de l'amont seulement ».
   - Automatique.
4. **`translate-diff <commit> [--reviewed]`**
   - Deux worktrees (base, et base plus cherry-pick sans commit), deux builds de `viper-lab`, puis `viper-lab translate` sur :
     - le corpus synthétique en CI ou sur le Mac : les quinze programmes du banc, les fixtures du difftest, un jeu de graines figées du fuzzer, l'essaim ;
     - sur le PC seulement, le dump du propriétaire (19 045 programmes), avec les stratégies et profils de `HOSTS` utiles (rdna2-wave64, natif ou non).
   - Sortie `viper.translate-diff/1` : par programme, condensé avant et après, identique ou changé, taille DXIL.
   - Pour les changés :
     - difftest et WARP sur les fixtures ;
     - validation SMT en ligne droite du DXIL émis quand elle s'applique ;
     - sur le PC, `viper-lab backend rga` : VGPR, instructions, scratch.
   - Construire exécute du code étranger : seulement avec `--reviewed`. Semi-automatique : CI pour le synthétique, Codex pour le dump.
5. **`invalidate`**
   - Projette les programmes au DXIL changé sur les mesures du laboratoire : les enregistrements `viper.run/1` (variantes `autolab` par hachage, `cardtimes` par programme, captures de niveau A) sont marqués `stale_by: <commit>`. Les mesures des programmes inchangés sont reportées.
   - Prérequis : ajouter un champ `translation_digest` par programme dans `viper.run/1`.
   - Met aussi à jour les générations du manifeste local (étape 2 de 3.4), qui commandent les retraductions en jeu.
   - Automatique.
6. **`tests <commit>`** : matrice des chemins vers les tests, émise comme `workflow_dispatch` :
   - traducteur : `cargo test -p larp-shader` ; campagne du fuzzer à graines figées (`LARP_FUZZ_SEEDS=20000 LARP_FUZZ_META=1`) ; preuves (`LARP_SMT_REQUIRED=1`) ; `bytes_are_as_before_*` ;
   - GPU et soumission : job Windows et étape WARP de l'autolab ;
   - clé du cache : tests de `shader_cache` et essai à blanc de l'outil de manifeste ;
   - HLE et loader : tests de crate.
   - Automatique (CI, sans secrets).
7. **`report`**
   - Synthèse hebdomadaire en Markdown et JSON : éléments classés, présence, conflits, diff de traduction, provenance (alerte pour la lignée VIctory et les dépôts en 451).
   - Décision humaine.

### 4.4 Niveaux d'automatisation

| Étape | Automatisable | Où |
|---|---|---|
| Récupération, classement, présence, conflits | Entièrement | CI planifiée |
| Diff de traduction sur corpus synthétique, tests ciblés | Entièrement après revue du diff | CI isolée |
| Diff de traduction sur le dump du titre, RGA | Semi (étape de campagne Codex) | PC du propriétaire |
| Invalidation des mesures et générations du cache | Entièrement, une fois `translation_digest` en place | Mac, CI, PC |
| Jugement sémantique, choix d'intégration, A/B en jeu | Manuel | Propriétaire et ingénierie |

---

## 5. Ce qui n'a pas été accessible ou pas été fait

- **Rien construit ni exécuté** ; aucune issue ni commentaire lu (consigne de sécurité) ; aucune pièce jointe ni release téléchargée.
- **LarpCity** : discussions non lues. Environ 115 PR ouvertes triées sur leur titre seulement (SA). 837 commits de `main` triés par chemins et mots-clés ; seuls ceux du traducteur, du cache et du chemin GPU ont été lus en détail.
- **Lignée VIctory** : `Marvisak/VIctory` et `XaviFortes/VIctory-RDNA` répondent HTTP 451. Quelques commits ReVIctory à gros blobs n'ont pas été inspectés (SA).
- **Darner** : l'amont officiel (probablement Codeberg) n'a pas été atteint. Le miroir n'expose ni PR ni discussions, et l'histoire avant le 1er décembre est écrasée (SA).
- **Autres sources non lues** : CNF-Larp et PROJECT-VICE (git.gtahub.st), eikkapine/jaxe, Gimzzy-Larp (SA). Le commit larp-amd `4436f8f1`, cité par LarpCity, est absent du clone local.
- **Gains en jeu** : aucun n'a été mesuré par moi ; tous les chiffres sont ceux des auteurs, avec mon jugement de méthode.

---

## 6. Sources

**Dépôts**
- https://github.com/iceboerg00/larp-amd
- https://github.com/larpcity/larp
- https://github.com/missionaryj/lisan-al-gaib
- https://github.com/tyr0nsur/Darner
- https://github.com/Metroz-sudo/metroz
- https://github.com/lobomfz/VIctory-xmem
- https://github.com/ReTerryDavis/ReVIctory
- https://github.com/SandBar-developer/VIctory-SandBar
- https://github.com/ToLIManl/VIctory-Hydra
- https://github.com/VGLALALA/ReVictory-RDNA3
- https://github.com/oopsmishap/larp-amd
- https://github.com/podwaala/PROJECT-VICE

**Commits LarpCity** (`https://github.com/larpcity/larp/commit/<sha>`)

Clé du cache et build :
- `6a792ee3a6bb065c8aeef4361558cb8935a7d0e6`
- `c1a36163764faac4977612ebd27c330a9556063d`
- `29ca0f9f52fcaa7c0c7ac7d1ed9052d6294568a1`
- `4a6c37665a8d347721bad32dc11446205fe29882`
- `eb512159c912087d6ea53f190043c3ff093a240a`
- `19f91eb8e61af1a7f8d89a65461a6e5e7b8f9c1f`
- `90cbf6816b4a1d33c7a0ef1da1aec6795cb5d5a8`

Traducteur, corrections :
- `214411c554c335a27375bf6c3e79cd750d132944`
- `00779b829190dbc81138a4289a465cd87181bc0d`
- `9150c78a553b7499f9f2f13399a0dca5af51291a`
- `a5d03aaf58fe95ea1b145bee96ac631443ba60b6`
- `255bede955fbe5dd31a25559dd8930ee70b7ccdc`
- `67f33f49d5c2ad42405ab6d13bdfdacbbcae1039`
- `9b3d8db98e5dfaf9c646808f9e05158765c2f9dc`
- `7e0a7f08620dd90d56f19c51b2ea9bd75a4820ad`
- `8f45a5cdbc71a181582417a2b20ebe615a8aa0ca`
- `101e63b928f8495075e42edbb904c7f5e4b7bab8`
- `5cb4487138177eccdaadfd35a0f5abe35b4f4bb0`
- `3782be1c21e4f02f2048c3287594381c0a71ef5e`

Traducteur, vitesse et passes :
- `dc8fb7bd8181ce2e423822327d975658b69e911e`
- `2d63cd79f312485381d2c45364ac6eadfc1e4515`
- `841b6702d5c1bbd9cd2adc8fb3e32ccc78440407`
- `2c7209f4565d216b1b77e5bd0ad5b7d895fe2cdb`
- `17f7c2f20b2065472a99356862308d8fe02cc0bc`
- `c02d56020cf03262fa72cc9276d573afcabf7a3a`
- `efc9db1f58a9452fbdb397dd5042e5e74a1616d1`
- `3cc15173fc2e1a3f3146f72e73416365ee4ee673`
- `c63f5980c2b0a03781ec5b8a0fb6079ca1138ec4`

NVIDIA :
- `2502e452a6eb28364c1cb64bbeadfaba613c9898`
- `038c34ec15f6b2d7be508ca55ac2107bce38ffdd`

Runtime GPU :
- `6e1c82a249eb1ccbfc7827e426aa54cdb86d12d6`
- `1243a7b09f00129114726d15fea8db49b944b666`
- `549b0dfc2fccb95b3f5520853c16c77d468f146c`
- `ecbd66eb0b5a7c6684629f2d8950623823d8e61c`
- `25234f619aeb0dc76e35c80f1aff8dae2df36505`
- `d964563723d1cf918d080f8afd31179817e9037c`
- `3bf768cff7863fce2478b0738a767fedb1b6cef0`
- `54bf91a70f6b550ae905125411ee8e2e38b347ef`
- `e33e3692b13d3ae0d64a56a85693dbfaa747dc45`
- `6308c71d9b34db55ca2dad1d962642defc8f30c1`
- `d165fd67c6bd3c5afce75e59f1d4b63d87fe5c92`
- `1a285779067b182b4b155840e0353e1409c2f390`
- `15e1720e95ca163550e41e55a6b86c5597e2dc10`

Lignée AMD et branches (SA) :
- `e60de8a5`
- `1759379086d27a7fd1aa15919cb7beb994adac12`
- `c17045ac3c877657240f628177018639455015fc`
- `06f6b036d82de1961789015d79e1b882805fb6d1` (PR #3941)

**PR LarpCity** (`https://github.com/larpcity/larp/pull/<n>`) : #3033, #3099, #3683, #3875, #3755, #3758, #4434, #4178, #2233, #1769, #3437, #3240, #3349, #2182, #2507, #3941, #3510, #1482, #4694.

**lisan-al-gaib** (`https://github.com/missionaryj/lisan-al-gaib/commit/<sha>`) :
- `af7fdf8c1740721a37b993f4bf745a3e2348ee98`
- `455698a97972d8316c5a991816ee32ad56e4da1c`
- `18138c9b482847846d761ea5acf0d700c25dd1d9`
- `5639f0b6c805757f93ff1131949fa1d8333e0609`
- `536492a6ff71de7b092af2abf260127c67ec5e7c`
- `487c3929154a6c8153b1207a2fab80c41c189a43`
- `9b7bd593f0ce014e239949ced07693646d140be6`
- `9be042bf01e104d34e236bf85f5f05d769f1ff7b`
- `41e2796e3df3ad5897c7f3c786bebe2d794d654c`
- `2bf5cb99a9039ad5c6bc4ca07bd32faff7561208`
- `e2381eb20e83d933cf7ff675f80b8126737e0eff` (déjà dans VIper)

**larp-amd** :
- `3682a945b5e4805f4cf67e218b8f16dc24854f03`
- `3be4257329c16b40748964a4ebffa74ddc4d2759`
- PR #832, #833, #911, #873, #842, #444, #720, #442
- oopsmishap `c2ac6db66a1b28721a0d37bff20832681b272106`, `d831cce7524e83274e1bb70481724ea7acc8b83f`

**Darner** (`https://github.com/tyr0nsur/Darner/commit/<sha>`) :
- `fa0e04486d135f6ca6c90c7603f52b6d686bf556`
- `6c8ce401f673447bb3545d6bdf0a0c25bc877ef9`
- `8dc9c7e5fad01a722c6c34fbb18c7017e4a14a68`
- `09913bf9b576e891466f9c4ae2d2b832e9a0f8c5`
- `d13a67cad7d243bc735c103ade88f36b4c8e0b81`
- `b9f577df49641f4b70083bba36cecfbcf939dac8`
- `871cb2882a00c6c3349ad1ded1d526e89ef1e45b`
- `d3b96769fd6608b03de6992a33bc5730d855221d`
- `fc606f0ea3a3ccd58de77a151088aa968e57597c`
- `4cc87e1d5c75eb7a939d1be26578b9877635fc94`
- metroz `3a0df1419e8b1c835f44edffbad9c278f9371b94`
- PROJECT-VICE `c787fc3af1804f39584eedf0fab8ee88864d072e`

**VIctory** :
- ReVIctory `b5f15ff5f72ac4b5529e12d6f57e478dd56fb620`, `a1eeb8d513d73ad8d57b7b4801fdb36773f09472`, `a501c1c51f828f613916501dfc4fe6ee5ce3e535`, `5ccd6e46000e20feca26163bcad2b4095df0f08b`
- xmem `632d59d20dfd09476dc809cad229d8eeee99b81e`, `c8efb759fd3856e1796e6b4250400e8ce7e2e6e1`
- SandBar `7c62f5b707b98906754385fc14f63e40f5261f8a`, `789aab446fda9c72f698722858cfb366b8e2b0dd`
- ReVictory-RDNA3 `f4643bdcb1ff6e88389c09ef003e5531eca26187`, `9a7d042eabd07170c29cb018e66288617bd9ac89`

**Côté VIper (V)**
- Branche `viper/results/2026-12-09-rx6700xt`, fichiers `results/00-environment.md` et `results/05-card-times.md`.
- `crates/larp-gpu/src/shader_cache.rs`, `crates/larp-gpu/src/shader_manifest.rs`.
- `crates/larp-shader/{build.rs,src_hash.rs,src/emit/key.rs,src/emit/by_hash.rs,src/emit/lower.rs}`.
- `docs/viper/lab/options.md`.

**Scripts de ce rapport** : `/private/tmp/claude-501/s/555001718838/scratchpad/night/upstream-tools/presence.sh` et `/private/tmp/claude-501/s/555001718838/scratchpad/night/cherry_larpcity.txt`.
