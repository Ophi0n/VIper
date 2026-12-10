# 7. Protocole de mesure sur le PC du propriétaire

Ce protocole est écrit pour la machine du propriétaire (Windows, RX 6700 XT, 1080p) et pour le profil Series S. Chaque étape donne la commande exacte, ce qu'il faut relever et comment le lire. Les étapes sont ordonnées pour que chacune lève une inconnue dont dépend la suivante ([08-feuille-de-route.md](08-feuille-de-route.md)).

**Avertissement.** Rien de ce protocole n'a encore été exécuté. Les scripts `scripts/bench/Run-Bench.ps1` et `Summarize-Bench.ps1` n'ont **jamais tourné** (écrits sur un Mac sans PowerShell) ; `viper-lab backend rga` n'a **jamais rencontré** une vraie sortie de RGA ; `viper-census` n'a **jamais lu** un conteneur console. Une première exécution peut révéler des erreurs de ces outils : les signaler plutôt que d'interpréter un résultat étrange.

La campagne de [11-campagne-de-mesure.md](11-campagne-de-mesure.md) reprend ces étapes sous la forme d'un texte pour l'agent de code du propriétaire, avec les tests sur carte, les sondes et la calibration du modèle de divergence ; le présent document reste la référence pour la lecture de chaque mesure.

Les dossiers `C:\larp-dev`, `C:\larp-branch`, `D:\lab\dump`, `D:\lab\run` sont des exemples. Les commandes PowerShell supposent qu'on est dans le dossier indiqué.

## Ce qu'il faut garder pour chaque mesure

Pour que deux mesures soient comparables, noter à chaque fois : le commit (fichier `BUILD-INFO.txt` d'un artefact de CI, ou `git log -1`), la version du pilote Adrenalin, le profil (`series-s.cmd`), la résolution, les valeurs de `frame rate`, de la génération d'images et de `directional_shadow_quality`, les variables `LARP_*` définies, le trajet suivi, et garder le `logs\play.log` brut.

## Étape 0 : préparer les paquets (une fois)

1. Une copie complète du paquet de jeu **par build** à comparer (ex. `C:\larp-dev`, `C:\larp-branch`).
2. Y placer le `larp.exe` voulu, de l'une de ces deux façons :
   - artefact de CI : télécharger `larp-release` (ou `larp-diag` pour les compteurs de diagnostic) du passage de CI du commit voulu et le dézipper par-dessus le `bin\` du paquet ;
   - build local : `cargo build --release -p larp`, puis copier `target\release\larp.exe` dans `bin\`.
3. **Lancer chaque paquet une fois avant de mesurer.** Un build dont la clé du cache de shaders diffère retraduit tout et recompile les pipelines modifiés au premier lancement (39 minutes mesurées par d'autres sur RX 6700 XT pour la PR larp-amd 911 seule). Toute variable de traduction (`LARP_LOOP_EXIT`, `LARP_LEGACY_MUL_FORM`, `LARP_SCALAR_MEMORY`, `LARP_SHADER_OPT`…) fait partie de cette clé : un lancement de chauffe par jeu de variables, aussi. On ne sait pas si le cache garde les deux variantes côte à côte ; si une passe A/B recompile à chaque fois, utiliser deux copies du paquet.
4. Vérifier les scripts de banc sur données synthétiques, depuis `scripts\bench` :

   ```powershell
   Set-ExecutionPolicy -Scope Process Bypass    # cette fenêtre seulement
   .\Summarize-Bench.ps1 -SelfTest
   ```

   Relever : succès ou message d'erreur. Si le self-test échoue, s'arrêter là pour les étapes 2 à 4 automatisées et relever les lignes du journal à la main.

## Étape 1 : vérifier la configuration (5 minutes)

Dans `logs\play.log` d'une partie normale :

| À relever | Où | Pourquoi |
|---|---|---|
| plafond d'images | ligne `frame rate` | le plafond par défaut du titre est 30 ; pour mesurer la capacité, `frame_rate = 60` |
| génération d'images | réglage Graphics du lanceur | XeSS FG 2x est active par défaut depuis 4.6 ; **la couper** pour toute mesure (le but est 60 FPS sans génération) |
| qualité des ombres | `directional_shadow_quality` | elle multiplie le coût des deux shaders d'ombres (mesuré par d'autres : 1,6 → 20,7 ms et 2,0 → 13,7 ms sur RX 6650 XT) |
| modèle d'hôte | lignes `host device: wave lanes`, `host shader probes`, `host view heaps` | à reporter dans `viper-lab` (étape 5) et dans `LARP_VIEW_HEAP_LIMIT` / `LARP_VIEW_TITLE_LIMIT` |

Dans Adrenalin, couper « Record & Stream » (1,5 à 1,7 Go de VRAM, mesuré par d'autres). Si F9 montre la VRAM pleine pendant le jeu, refaire la référence avec `LARP_KEPT_MIPS_MB=512` (mesuré par d'autres : une carte de 12 Go se remplit en profil Series S, issue 656).

## Étape 2 : référence, et qui limite

Même trajet en ville, à chaud, 3 minutes, avec le build `dev` et aucune variable `LARP_*`. Relever la ligne émise toutes les 5 secondes dans `play.log` :

```
N fps, X ms/frame (Y ms preparing: copies ...; Z ms on the GPU; ...), D draws/frame
```

et l'occupation de la carte dans F9.

**Lecture.**

- Le champ « ms on the GPU » est le temps d'attente du thread de soumission, **pas** l'occupation de la carte. L'occupation réelle se lit dans F9.
- Carte occupée en permanence dans F9 : la carte limite, les étapes 3, 5 et 6 sont prioritaires.
- Carte nettement en dessous : le CPU limite ; « ms preparing » (temps passé sous le verrou de soumission) et le nombre de draws par image sont alors les chiffres à suivre, et une capture Tracy du thread `title: records lists` dira où ([05-chemin-cpu.md](05-chemin-cpu.md)).
- Avec `D` draws par image et la pente de 2,5 à 3 µs par draw mesurée par d'autres, `D × 2,5–3 µs` donne l'ordre de grandeur attendu du thread principal ; un écart net est une information.

Ce run sert aussi de référence pour toutes les comparaisons suivantes.

## Étape 3 : temps GPU par programme

Relancer le même trajet avec :

```powershell
$env:LARP_CARD_TIMES = "1"
.\series-s.cmd
```

Ce réglage coûte lui-même du temps d'image : **ne pas comparer ses FPS à ceux de l'étape 2.** Le journal liste alors les millisecondes par programme (ligne `the card's time by what ran (LARP_CARD_TIMES)`).

**À relever** : le total `graphics queue` et `compute queue` ; les temps de `39f0e9aeb156a61c`, `7a071f906f98311b` et `6697dff15287e544` ; les dix programmes les plus lourds ; la ligne `the time submissions stood sent and not begun` et le temps `between lists` (trous de file).

**Lecture et décision.**

- Si les deux shaders d'ombres pèsent sur la 6700 XT ce qu'ils pèsent sur la 6650 XT (environ 30 ms à eux deux en qualité par défaut), leur écrire un remplacement HLSL (`shaders/replace/`) est le plus gros gain disponible sans toucher à la qualité ; c'est ce que le modèle d'Amdahl prévoit ([02-modele-de-performance.md](02-modele-de-performance.md), 2.6).
- S'ils pèsent peu, le coût est réparti et c'est l'inflation générale du traducteur qu'il faut viser (étapes 5 et 6).
- La somme des programmes contre les 28–36 ms observés situe la part des trous de file et des passes ajoutées.

Le `play.log` de ce run sert aussi à `viper-lab report --card-times` (étape 5).

## Étape 4 : comparaisons A/B avec les scripts de banc

Depuis `scripts\bench`. `-Runs` compte des manches : chaque manche lance A et B une fois, dans un ordre tiré d'une graine (`-Order random`, le défaut ; `-Seed <entier>`, sinon une graine tirée au hasard et affichée) ou A puis B (`-Order fixed`) ; `-Sides A` ou `-Sides B` ne lance qu'un côté (passe de référence, mesure à blanc). Chaque passe lance le lanceur du paquet, on charge la même sauvegarde et on suit le même trajet, et le script ferme le jeu `-Seconds` secondes après la première ligne de 5 secondes avec au moins `-MinDraws` draws par image (le monde est à l'écran). Ne pas compter sur une progression non sauvegardée. Chaque `run.json` garde la manche (`run`), la place dans la manche (`position`), `order` et `seed` ; `viper-lab results import bench` les reporte dans ses enregistrements. Défauts : `-Runs 6 -Order random -Sides AB -Seconds 180 -Launcher series-s.cmd -MinDraws 2000 -OutDir bench`. Six manches sont le minimum : avec trois passes par côté, aucun test de rang exact ne descend sous p = 0,10 ; huit à dix sont recommandées ([lab/recherche-mesure.md](lab/recherche-mesure.md), 5.5).

Deux builds :

```powershell
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Label translator -WhatIf   # imprime les passes, ne lance rien
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Runs 8 -Seed 1234 -Label translator
.\Summarize-Bench.ps1 -Path bench\translator
```

Un build, deux jeux de variables (`LARP_CARD_TIMES=1` des deux côtés ajoute les temps par programme) :

```powershell
.\Run-Bench.ps1 -Package C:\larp-dev -EnvA @{} -EnvB @{ LARP_LOOP_EXIT = 0; LARP_JOIN_EDGES = 0 } -Runs 8 -Label loop-exit
.\Summarize-Bench.ps1 -Path bench\loop-exit
```

Comparaisons utiles, chacune contre les défauts :

| Comparaison | Côté B | Où regarder |
|---|---|---|
| sortie de boucle | `@{ LARP_LOOP_EXIT = 0; LARP_JOIN_EDGES = 0 }` | temps de `39f0e9aeb156a61c` et `6697dff15287e544` (avec `LARP_CARD_TIMES = 1` des deux côtés) |
| samplers | `@{ LARP_OPT_SAMPLER_STANDS = 0 }` | « ms preparing » et FPS, dans une scène où la carte est sous 90 % |
| chemin CPU | `@{ LARP_OPT_INPUT_SAME = 0 }`, `@{ LARP_OPT_DRAW_TALLY = 0 }`, `@{ LARP_OPT_PIPELINE_KEEP = 0 }`, `@{ LARP_OPT_CARD_CLOCK = 0 }` | « ms preparing », dans une scène limitée par le CPU ; `draws/frame` doit être identique pour `LARP_OPT_DRAW_TALLY` |
| idiome du produit legacy (après l'étape 6) | `@{ LARP_LEGACY_MUL_FORM = 'or' }` ou la forme retenue | temps des programmes de calcul lourds |

**Lecture.** Le verdict vient de `viper-lab results import bench` puis `viper-lab results compare` ([lab/resultats.md](lab/resultats.md)) : rapport B/A par manche appariée, son intervalle, et un verdict `improved`, `regressed`, `equivalent` ou `inconclusive` contre un seuil δ (3 % par défaut en jeu) ; `inconclusive` ne veut jamais dire « pas de différence ». `summary.md` compare les médianes des deux côtés à la dispersion entre passes et écrit « not distinguishable from noise » quand l'écart est dans la dispersion : une règle sans taux d'erreur connu, un premier regard seulement ; `summary.csv` donne échantillons, médiane, moyenne, p5 et p95 par passe, côté et métrique. Le bruit mesuré par d'autres sur une machine comparable est d'environ 3 FPS : **lire les temps par programme plutôt que les FPS**. Un écart de FPS inférieur au bruit n'est pas un résultat.

Microbenchmarks CPU, hors jeu (indicatifs, primitives seulement) :

```powershell
cargo test -p larp-gpu --release benchmark_sampler_stands -- --ignored --nocapture
cargo test -p larp-gpu --release benchmark_shared_writes -- --ignored --nocapture
```

Le premier rend un débit cumulé sur huit threads, pas un coût par lecture ([09-journal-des-pistes.md](09-journal-des-pistes.md), 9.5) ; les bancs par appel et par thread, et leur étalonnage A/A, sont dans [lab/microbenchmarks.md](lab/microbenchmarks.md).

## Étape 5 : comparaison hors ligne console contre hôte (ISA)

But : savoir, sans jouer, combien d'instructions, de VGPR, de SGPR et de débordement chaque stratégie de traduction coûte sur `gfx1031` (la RX 6700 XT). Exige Radeon GPU Analyzer (RGA) installé. Déroulé de `apps/viper-lab/README.md`. `viper-lab` se construit avec `cargo build --release -p viper-lab` et se trouve ensuite dans `target\release\` ; le mettre dans le `PATH` ou l'appeler par son chemin.

1. Dumper les shaders d'une scène, depuis le dossier du jeu :

   ```powershell
   $env:LARP_SHADER_SAVE = "D:\lab\dump"
   $env:LARP_CARD_TIMES = "1"     # facultatif : temps par programme pour le rapport
   .\series-s.cmd
   ```

   Jouer la scène, quitter. Chaque programme est écrit en `<hash>.<étage>.cdxil` (console) et `<hash>.<étage>.dxil` (traduction). Copier `logs\play.log` à côté du dump si `LARP_CARD_TIMES` était défini.

2. Statistiques console :

   ```powershell
   viper-lab console D:\lab\dump --out D:\lab\run
   ```

3. Traduire sous des stratégies (`--emit` écrit les `.dxil` que RGA compile) :

   ```powershell
   viper-lab translate D:\lab\dump --out D:\lab\run --strategy base --strategy no-loop-exit --strategy scalar-memory --emit
   ```

   Relever la ligne de résumé : combien de traductions `base` sont identiques au `.dxil` du dump. Si `base` ne correspond pas, corriger le modèle d'hôte ([06-laboratoire.md](06-laboratoire.md), 6.1) avant d'aller plus loin. Pour tester la fusion des handles (cause de pression 3 de [03-traducteur.md](03-traducteur.md)), ajouter un fichier de stratégies :

   ```
   # D:\lab\strategies.txt
   no-reuse: LARP_SHADER_OPT=0x3b
   no-fixed: LARP_SHADER_OPT=0x3f
   ```

   et `--strategies-file D:\lab\strategies.txt --strategy no-reuse --strategy no-fixed`.

4. Signatures racine pour RGA (facultatif, jamais essayé par l'auteur du laboratoire), une par programme :

   ```powershell
   $env:LARP_VIEW_HEAP_LIMIT = "999999"; $env:LARP_VIEW_TITLE_LIMIT = "606782"
   Get-ChildItem D:\lab\run\base\*.dxil | ForEach-Object {
     $env:LARP_ROOT_DUMP = "D:\lab\run\base\$($_.BaseName).rootsig"
     & .\bin\larp.exe translate --pipelines "D:\lab\dump\$($_.BaseName).cdxil" | Out-Null
   }
   Remove-Item Env:LARP_ROOT_DUMP
   ```

   Les deux limites sont à confirmer sur la ligne `host view heaps` du journal. Pour un programme remplacé, `larp translate` applique le remplacement de `shaders\replace` et la signature est celle du remplacement. Sans signature, RGA 2.9.1 et suivants sont documentés pour en fabriquer une par réflexion.

5. Code machine hôte avec RGA (expérimental) :

   ```powershell
   viper-lab backend rga D:\lab\run\base --rga "C:\RGA\rga.exe" --jobs 4
   ```

   Pour chaque `<hash>.<étage>.dxil`, l'outil lance `rga -s dx12 -c gfx1031 --cs-blob <fichier> [--rs-bin <rootsig>] --isa <out>\isa.txt -a <out>\stats.csv` (`--ps-blob`, `--vs-blob` pour les autres étages ; les programmes mesh sont sautés). Un programme que RGA refuse est enregistré avec son erreur. Répéter pour chaque dossier de stratégie.

6. Rapport :

   ```powershell
   viper-lab report D:\lab\run D:\lab\run\base --card-times D:\lab\dump\play.log
   ```

   Contre un rapport antérieur : `viper-lab report D:\lab\run D:\lab\run\base --baseline D:\lab\baseline\report.json` (code de sortie 1 si un programme régresse au-delà de `--max-instructions-pct` 1, `--max-vgprs` 8 ou `--max-dxil-pct` 2).

**Méthode manuelle équivalente**, pour un seul programme (celle de l'audit initial) :

```powershell
larp shader-info --disasm <hash>.compute.cdxil > console.txt
# larp translate avec LARP_VIEW_HEAP_LIMIT, LARP_VIEW_TITLE_LIMIT et LARP_ROOT_DUMP=<fichier>, puis :
rga -s dx12 -c gfx1031 --cs-blob <hash>.compute.dxil --rs-bin <fichier> --isa <sortie>
```

Vérifier les options avec `rga -s dx12 -h` ; elles n'ont pas été essayées ici.

**À relever**, pour `39f0e9aeb156a61c`, `6697dff15287e544`, `7a071f906f98311b` et les programmes les plus lourds de l'étape 3 : instructions, VGPR, SGPR, octets de débordement, nombre de `v_readfirstlane`, par stratégie.

**Lecture.**

- Comparer à la console : le facteur d'instructions situe `k` pour ces programmes ([02-modele-de-performance.md](02-modele-de-performance.md)).
- `no-reuse` ou `no-fixed` font-ils baisser VGPR et SGPR de `39f0e9aeb156a61c` ? Si oui, la fusion des handles est une cause de la pression de registres.
- `scalar-memory` : n'a d'effet que sur les programmes qui lisent la mémoire du titre par adresse. Les corrections de la revue sont intégrées, mais le commutateur n'est pas exact en l'état de l'hôte ([03-traducteur.md](03-traducteur.md), 3.5) : le résultat dit ce que le pilote fait de la forme, pas qu'elle peut servir en jeu.
- RGA embarque son propre `amdxc64.dll`, qui peut différer de celui du pilote installé (branche de pilote séparée pour RDNA 1/2 depuis fin 2025). Pour un résultat qui décide d'un défaut, refaire le programme concerné à la main avec `--amdxc <dll du pilote installé>`.
- Un nombre d'instructions n'est pas un temps : une stratégie qui gagne ici se confirme à l'étape 4.

## Étape 6 : l'idiome du produit legacy

But : savoir quelle forme de la garde du produit legacy le compilateur Windows d'AMD replie en une seule instruction `v_mul_legacy_f32` (enjeu : jusqu'à −12,7 % d'instructions sur les shaders de calcul, mesuré par d'autres pour la suppression complète des gardes).

```powershell
viper-lab translate D:\lab\dump --out D:\lab\legacy --strategy base --strategy legacy-or --strategy legacy-minabs --strategy legacy-masked --strategy legacy-fast --emit
viper-lab backend rga D:\lab\legacy\legacy-or --rga "C:\RGA\rga.exe" --jobs 4
viper-lab backend rga D:\lab\legacy\legacy-minabs --rga "C:\RGA\rga.exe" --jobs 4
viper-lab backend rga D:\lab\legacy\legacy-masked --rga "C:\RGA\rga.exe" --jobs 4
viper-lab backend rga D:\lab\legacy\legacy-fast --rga "C:\RGA\rga.exe" --jobs 4
Get-ChildItem D:\lab\legacy\legacy-or\isa -Recurse -Filter *.txt | Select-String v_mul_legacy_f32 | Measure-Object
```

(répéter la dernière ligne pour chaque forme ; le nom exact des fichiers de listing que RGA écrit n'a pas été vérifié, d'où le filtre large).

**À relever** : par forme, le nombre de `v_mul_legacy_f32` dans l'ISA hôte et le nombre total d'instructions des programmes de calcul lourds ; en regard, le nombre de `v_mul_legacy_f32` de la console (`viper-lab console`).

**Règle de décision.**

- Si une forme **exacte** (`or` ou `minabs`) est repliée : c'est le candidat au défaut sur RDNA 2. La confirmer en jeu (étape 4, `@{ LARP_LEGACY_MUL_FORM = '<forme>' }`), puis proposer de changer le défaut.
- Si seule une forme inexacte (`masked`, `fast`) est repliée : ne pas en faire un défaut. `fast` reste au mieux un choix par programme, là où le titre ne dépend pas de `0 × ∞ = 0` ([04-architectures-alternatives.md](04-architectures-alternatives.md), 4.8.7).
- Si aucune ne l'est : garder `minabs` (défaut actuel hors RDNA 4) et abandonner cette piste pour le pilote Windows.

## Étape 7 : le recensement des conteneurs

But : confirmer ou infirmer que les shaders du titre ne portent pas de bitcode (résultat négatif de [04-architectures-alternatives.md](04-architectures-alternatives.md), 4.8). Depuis une copie du dépôt :

```powershell
cargo run --release -p viper-census -- D:\lab\dump > census.txt
cargo run --release -p viper-census -- --list D:\lab\dump > census-list.txt
```

**À relever** : la deuxième ligne (`original DXIL: bitcode N / NOBC N / other stub N / absent N (…)`), les listes de parties et de sortes `XDAT`, et dans `census-list.txt` les lignes des programmes `39f0e9aeb156a61c`, `7a071f906f98311b`, `6697dff15287e544`.

**Règle de décision.** No-go si la part d'octets de code machine avec bitcode est inférieure à 10 %, ou si ces trois programmes n'ont pas de bitcode. Si la mesure communautaire tient, la ligne se lit `bitcode 0 / NOBC 26503` (sur le corpus entier ; un dump de scène en contient moins) et la piste est close. Tout autre résultat est une surprise à documenter dans [09-journal-des-pistes.md](09-journal-des-pistes.md) avant d'agir.

## Ordre conseillé et durée

| Étape | Lève l'inconnue | Durée estimée |
|---|---|---|
| 0, 1 | configuration fiable | une soirée (dont les compilations de premier lancement) |
| 2, 3 | qui limite ; poids des shaders d'ombres sur cette carte | 30 minutes |
| 7 | DXIL d'origine disponible ou non | quelques minutes, sur le dump de l'étape 5.1 |
| 5, 6 | coût statique de chaque stratégie ; idiome repliable | quelques heures (installation de RGA comprise) |
| 4 | effet en jeu des variantes retenues | une heure par comparaison (3 passes de 3 minutes par côté, plus les chargements) |

Ces durées sont des estimations.
