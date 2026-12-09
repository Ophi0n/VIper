# 6. Le laboratoire : outils de mesure et de vérification

VIper a été développé sans Windows, sans carte AMD et sans fichiers du jeu. Les outils décrits ici existent pour deux raisons : vérifier l'exactitude du traducteur sans GPU, et préparer des mesures que le propriétaire pourra faire sur sa machine en une commande. Pour chaque outil : ce qu'il fait, les commandes exactes, ce qu'il peut dire et ce qu'il ne peut pas dire, et ce qui a été vérifié de l'outil lui-même.

| Outil | Où | Tourne sur | A déjà servi sur des données réelles ? |
|---|---|---|---|
| `viper-lab` | `apps/viper-lab` | Windows, Linux, macOS (`backend rga` : Windows et RGA) | non : jamais lu de dump réel ni de sortie RGA réelle |
| `viper-census` | `apps/viper-census` | partout | non : jamais lu de conteneur console |
| Banc différentiel | `crates/larp-shader/difftest/` | partout, sans GPU | oui, sur programmes synthétiques : il a trouvé deux problèmes réels |
| Fuzzer différentiel | branche `viper/fuzz` | — | en cours, pas de résultat |
| CI | `.github/workflows/ci.yml` | GitHub Actions, `windows-latest` et `ubuntu-latest` | un passage vert, commit `e01f4d3` |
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
| `viper-lab backend rga <dossier> [--rga <rga.exe>] [--asic gfx1031] [--rs-bin <fichier>] [--out <dossier>] [--jobs N]` | compile chaque `<hash>.<étage>.dxil` avec RGA (expérimental) | `isa.json`, et les fichiers de RGA sous `isa\<hash>.<étage>\` |
| `viper-lab report <dossiers> [--out <dossier>] [--baseline <report.json>] [--card-times <play.log>] [--top N] [--max-instructions-pct 1] [--max-vgprs 8] [--max-dxil-pct 2]` | fusionne les statistiques ; avec `--baseline`, sort avec le code 1 si un programme a régressé au-delà des seuils | `report.json`, `report.md` |

**Stratégies intégrées** (`apps/viper-lab/src/strategy.rs`) :

| Nom | Commutateurs |
|---|---|
| `base` | aucun (le traducteur tel qu'il tourne) |
| `no-loop-exit` | `LARP_LOOP_EXIT=0 LARP_JOIN_EDGES=0` |
| `opt-0` | `LARP_SHADER_OPT=0` |
| `fast-legacy-mul` | `LARP_FAST_LEGACY_MUL=1` (inexact) |
| `legacy-or`, `legacy-minabs`, `legacy-masked`, `legacy-fast` | `LARP_LEGACY_MUL_FORM=or`, `minabs`, `masked`, `fast` |
| `scalar-memory` | `LARP_SCALAR_MEMORY=1` |
| `wave32` | `LARP_HOST_MAX_WAVE=32` |

Le README de l'outil ne liste pas encore les stratégies `legacy-*` et `scalar-memory` ; le code fait foi. Stratégies personnelles : un fichier de lignes `nom: CLÉ=VALEUR CLÉ=VALEUR` passé par `--strategies-file`. Un worker hérite de l'environnement du shell et les variables de la stratégie s'y ajoutent : désactiver les commutateurs `LARP_*` du traducteur avant une exécution à comparer avec une autre.

**Le modèle d'hôte.** Un worker dit au traducteur pour quelle carte il traduit, comme la couche le fait au démarrage. Les valeurs par défaut représentent une RX 6700 XT ; `dxil.json` les enregistre. À confronter au `play.log` du propriétaire (`host device: wave lanes`, `host shader probes`, `host view heaps`) :

| Variable | Défaut |
|---|---|
| `LAB_HOST_AMD`, `LAB_HOST_RDNA2` | 1 |
| `LAB_HOST_RDNA4` | 0 |
| `LARP_HOST_MAX_WAVE` | 64 |
| `LARP_VIEW_HEAP_LIMIT`, `LARP_VIEW_TITLE_LIMIT` | 999999, 606782 |
| `LAB_NATIVE_HALF`, `LAB_NATIVE_HALF_OPS`, `LAB_NATIVE_MIN_MAX` | 0 |

La ligne de résumé de `translate` dit combien de traductions sont identiques à l'octet près au `.dxil` du dump : si `base` ne correspond pas, le modèle d'hôte n'est pas celui de la carte.

**Ce qu'il peut dire.** Instructions, VGPR, SGPR, débordement, `v_readfirstlane` et autres classes d'instructions, par programme et par stratégie ; régressions contre une référence ; classement des programmes par temps GPU si on lui donne un `play.log` avec `LARP_CARD_TIMES`. **Ce qu'il ne peut pas dire.** Un temps d'exécution : ce sont des statistiques statiques. Sans RGA, le nombre de VGPR est une estimation des « valeurs vivantes à la fois » sur le DXIL, pas l'allocation du compilateur.

**Non vérifié** (aucun RGA, carte AMD ou fichier du jeu n'était disponible) : `backend rga` et la lecture des listings et statistiques de RGA suivent les sources publiques de RGA et des échantillons publiés par AMD, sans jamais avoir rencontré une vraie sortie RGA ; la lecture des listings `larp shader-info --disasm` suit le code qui les imprime ; le lecteur `LARP_CARD_TIMES` suit les chaînes de format de `cardzones.rs` sans avoir lu un vrai `play.log` ; les waves par SIMD sont calculées à partir de trois constantes de `src/report.rs` à confirmer contre la documentation AMD.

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

**Ce que vaut le banc.** Sur 14 mutations faites à la main dans les passes de nettoyage, 13 ont été détectées ; la seule manquée est un mutant équivalent (qui ne change aucun résultat).

**Ce qu'il ne couvre pas.** Programmes de calcul seulement : ni pixel, ni sommets, ni mesh, ni textures, ni LDS, ni atomiques. Il prouve l'égalité de résultats sur les entrées essayées, pas la vitesse, et pas ce que fait le compilateur du pilote.

## 6.4 Le fuzzer différentiel (en cours)

Branche `viper/fuzz`, en cours : un fuzzer différentiel construit sur le banc ci-dessus, avec réduction automatique des contre-exemples et un corpus de régression. Aucun résultat n'est disponible à la date de ce document.

## 6.5 Intégration continue

`.github/workflows/ci.yml`. Déclenchée sur `push` et `pull_request` vers `dev` (sauf si seuls `**.md`, `docs/**` ou `scripts/**` changent) et à la main.

- **Job `windows`** (`windows-latest`) : installe la chaîne Rust de `rust-toolchain.toml`, localise le `dxc.exe` du Windows SDK (les shaders de remplacement en ont besoin), construit `cargo build --locked --release -p larp` et `cargo build --locked --profile diag -p larp --features diagnostics` avec le vrai MSVC, empaquette les deux comme le dossier `bin\` d'un paquet (avec `BUILD-INFO.txt`), publie les artefacts **`larp-release`** et **`larp-diag`** (rétention 14 jours), puis lance `cargo test --locked --workspace --no-fail-fast` et Clippy (non bloquant).
- **Job `portable`** (`ubuntu-latest`) : tests des crates sans Windows (`larp-shader`, `larp-formats`, `larp-pipeline`, `larp-core`, `larp-pe`, et `viper-lab`).
- Un runner hébergé n'a pas de GPU, seulement WARP (l'adaptateur logiciel). Tout test qui demande une vraie carte, la couche de débogage, une manette ou des fichiers privés est `#[ignore]` et ne tourne pas (liste dans le fichier).

**Résultat vérifié.** Un passage vert, sur le commit `e01f4d3` : 30 minutes à froid, builds release et diag avec le vrai MSVC et `dxc`, suite de tests complète de l'espace de travail ; artefacts `larp-release` (25 Mio) et `larp-diag` (33 Mio). C'est la seule vérification sous Windows de ce projet. **Ce commit précède** l'analyse scalaire, `LARP_SCALAR_MEMORY`, `LARP_LEGACY_MUL_FORM`, `viper-lab`, `viper-census`, le banc différentiel et les six commits du chemin CPU ; il contient le portage des PR larp-amd 833 et 911, le chemin rapide des samplers et les scripts de banc.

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
- Une vérification de types n'exécute rien : elle dit que le code compile, pas qu'il est correct.
