# 18. Campagne de la nuit : valider sur la carte ce que la nuit du 10 décembre a écrit

Ce document prépare la campagne qui fait tourner sur le PC du propriétaire (Windows, RX 6700 XT, Ryzen 5 5600G, jeu installé) le travail de la nuit autonome du 10 décembre, conduite comme les précédentes par son agent de code. Même structure que [16-campagne-laboratoire.md](16-campagne-laboratoire.md) et [17-campagne-autolab.md](17-campagne-autolab.md) : ce que le propriétaire règle lui-même ; le texte à donner à l'agent, en anglais, dans un seul bloc ; les décisions que chaque issue alimente ; les commandes qui ne viennent pas telles quelles des documents. Le rapport de la nuit est [nuit/README.md](nuit/README.md).

**La campagne 15 est retirée et reprise ici.** [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md) n'a jamais tourné et ne sera pas lancée. Sa mesure centrale, W (le temps que l'image du titre attend la carte) et le chemin critique à cache chaud, décide si l'effort suivant va à la qualité de la traduction ou aux chemins de soumission et du CPU ([14](14-soumission-anticipee.md), 14.7). Aucune campagne ne l'a encore donnée avec sa dispersion d'une passe à l'autre et le coût de l'instrumentation : la [11](11-campagne-de-mesure.md) mesurait pendant la compilation des pipelines ; la 17 a une passe de référence admise, instrumentée, sur `97ade3e` (25 ips et 40 ms par image en médiane). Elle passe ici dans une seule série, `card-times` (étape 7) : trois manches, A sans instrumentation, B avec, qui donnent la référence sans instrumentation, W et le chemin critique sur trois passes, et le coût de l'instrumentation à faible puissance. Les A/B en jeu des commutateurs du traducteur de la 15 passent au rejeu par programme de l'autolab (étape 8) ; `fed-upload`, le tas mappé, est reportée (18.6). Ce que devient chaque mesure de la 15 : 18.5 ; ce que décident W et le chemin critique : 18.3.

**Pourquoi cette campagne.** La nuit a écrit et testé sur le Mac, puis en CI sur WARP : des corrections du traducteur actives par défaut (OMOD, modificateurs des déplacements, produit legacy par une constante dénormale, décodeur, constantes en ligne des opérandes 64 bits), des formes nouvelles derrière un commutateur éteint (FMA exacte, lecture GFX10.3 fusionnée, règles synthétisées, arrondi f16 en une addition, retenue de `v_mad_u64_u32` sur les dwords), une clé de cache corrigée avec un manifeste de traduction, et trois commutateurs du runtime repris de l'amont. Rien de tout cela n'a tourné sur la carte. Les tests GPU ajoutés ont une jambe matérielle que seule cette carte peut faire passer : c'est elle qui dit si le pilote AMD suit le texte de D3D11 pour les champs de bits (hypothèse H1, dont dépendent quatre des sept règles), s'il garde l'IEEE des opérations f64 de la FMA exacte, et s'il a sur gfx1031 le défaut de retenue que l'amont a mesuré sur RDNA 3. La campagne mesure aussi ce que le Mac ne peut pas compter : l'usage réel des instructions du titre, les sites des règles, l'ISA du pilote sous chaque famille, le manifeste sur le vrai corpus, la capture corrigée des programmes chauds du titre et leur rejeu, et, reprise de la 15, la part de l'image où le titre attend la carte.

**Une heure de jeu, quatre priorités.** Le propriétaire joue environ une heure en tout (estimé), en une session et une seconde, facultative ; l'agent lance et ferme le jeu lui-même, et tout ce qui ne demande pas le propriétaire tourne sans lui, avant et après. Dans l'ordre de valeur : (1) une capture qui écrit des paquets, leur rejeu, leurs verdicts et leur chronométrage par l'autolab, coût de l'exactitude compris (étape 8) ; (2) le chemin critique CPU/GPU et W, sur des passes instrumentées (étape 7) ; (3) la validation matérielle de Synth : les tests GPU sur la carte (étape 1), RGA des familles sur l'ensemble chaud (étape 3), les variantes `LARP_SYNTH_RULES` au rejeu (étape 8) ; (4) le cache par sortie : le manifeste construit et vérifié (étapes 4 à 6). Le reste est reporté, avec ce qu'il demande (18.6) : les A/B du runtime, la vérification en jeu complète d'un gagnant du rejeu, les étapes de la 16.

**Code mesuré : `viper/night` au commit `35375451` (`353754517d06642ffbb4cc85fecae83f9f8b9f8e`), CI verte en entier (exécution archived : Windows, diag, Linux, tests WARP compris, dont ceux du rejeu des draws, et les tests de la capture).** Le build du jeu, `viper-lab`, `viper-probe` et les tests viennent de ce commit. Le paquet du jeu porte le `larp.exe` release ; toutes les passes de mesure le font tourner. **Voie principale de la capture** : le `larp.exe` du build de capture (feature `capture`, artefact `larp-capture` ou `cargo build --locked --release -p larp --features capture`) prend sa place le temps de la seule passe de capture, le release gardé à côté en `larp-release.exe` puis remis ([lab/capture-niveau-a.md](lab/capture-niveau-a.md), « Le build de capture ») : même traduction, même clé du cache de shaders, le paquet reste chaud, et la capture tourne à vitesse normale, sans DRED riche ni préchauffage de diagnostic. **Repli**, seulement sans `larp.exe` de capture : l'artefact `larp-diag` dans un paquet à part, DRED éteint (étape 8a). La CI ne se déclenche d'elle-même que sur `dev` ; pour `viper/night`, il faut un passage lancé à la main sur ce commit, qui produit `larp-release`, `larp-capture` et `larp-diag`. **Si le passage de CI du commit n'est pas vert, l'agent s'arrête et le signale.**

**Ordre avec les campagnes 16 et 17.** La 17 a mesuré `97ade3e` et s'est arrêtée après son étape 2 sans écrire un paquet ; son [diagnostic](https://github.com/Ophi0n/VIper/blob/viper/results/2026-12-10-rx6700xt-autolab/results/analyse-echec-capture.md) en donne les causes : dispatchs indirects jamais vus par le producteur de paquets, vues mises en scène refusées, temps de carte limités aux 40 genres de travail les plus lourds et classés par une médiane conditionnelle, session de diagnostic à 4,7 ips sous DRED. La capture a été corrigée depuis ([nuit/capture-graphique.md](nuit/capture-graphique.md)). La 16 n'a pas tourné ; ses étapes sont reportées (18.6). La 18 tourne dans le dossier de travail de la 17, dont elle réutilise le dump (`dump`), les temps de carte de référence (`cardtimes-ref`) et leurs journaux (`bench\card-times`), le journal de préchauffage (`logs\warmup.log`, pour le modèle d'hôte) et, pour leurs pipelines déjà compilés, des copies des paquets chauds de la 17 (`pkg-lab`, `pkg-diag`). Elle a ses propres paquets, `pkg-night` et, en repli, `pkg-night-diag`, et ne touche ni `pkg-lab` ni `pkg-diag`. Ce qui manque dans le dossier est relevé à l'étape 0 ; l'étape qui en dépend n'est pas lancée, ou attend que l'étape 4 l'ait produit.

**Ce qui n'a jamais tourné.** Sur la carte : la jambe matérielle des tests GPU de la nuit, `larp.exe shader-manifest`, un cache sous clé par sortie, les corrections par défaut de la nuit dans le jeu, la capture corrigée (dispatchs indirects d'un enregistrement, vues mises en scène lues par leur propriétaire, draws en `viper.draw/1`, issues par programme et bilan toutes les 30 s, `LARP_D3D12_DRED=0`, et la capture dans un build release), le rejeu d'un paquet de draw ou d'un dispatch capturé indirectement, l'autolab sur un paquet de draw, `autolab verify`. Sur les données du titre : `viper-lab verify catalog`, `synth applies`, `console --mode-bits`, le classement de `cardtimes` par coût sur tous les relevés, l'autolab avec `LARP_SYNTH_RULES`, `LARP_FMA_FORM=exact` et `LARP_HALF_ROUND=add`. La première exécution de chaque outil est un test : une erreur d'outil est un résultat à consigner.

| Étape | Ce qu'elle valide | Propriétaire | Budget (estimé) |
|---|---|---|---|
| 0. Environnement, CI, artefacts, paquet, outils | la CI du commit, les artefacts `larp-release`, `larp-capture` et `larp-diag`, l'inventaire du dossier, le paquet `pkg-night` | non | 1 h 30 |
| 1. Tests Windows et GPU | H1, FMA exacte, retenue de `v_mad_u64_u32`, arrondis f16, constantes 64 bits sur l'adaptateur matériel ; tests des fences | non, jeu fermé | 1 h 30 |
| 2. Comptes sur le dump | recensement par programme, catalogue pondéré par l'usage et le temps de carte, sites des règles, constantes legacy, bits MODE des programmes | non | 1 h |
| 3. RGA sur l'ensemble chaud | ISA du pilote sous chaque famille synthétisée, sous `fma-exact` et `legacy-fma-fused` | non | 2 h 30 |
| 4. Préchauffage du paquet de la nuit | la retraduction unique, faite au menu ; l'adoption du manifeste | non : l'agent lance le jeu, attend au menu, le ferme | durée du préchauffage, puis 15 min |
| 5. Manifeste de traduction | `larp shader-manifest` sur le vrai corpus | non | 30 min |
| 6. Démarrage de contrôle | un démarrage qui ne traduit rien, au menu | non, de même | 20 min |
| 7. Chemin critique | `card-times`, trois manches : référence sans instrumentation, W et chemin critique, coût de l'instrumentation à faible puissance | oui, session 1 | six passes, puis 30 min |
| 8. Capture, rejeu, contrôle court | 8a, en repli : le paquet de diagnostic, préchauffé au menu ; 8b : la capture corrigée des cinq programmes de calcul et d'au plus cinq programmes de pixels les plus lourds ; 8c, 8d : les leviers nouveaux et `LARP_SYNTH_RULES` au rejeu, le coût de l'exactitude, la lecture fusionnée ; 8e : un gagnant en jeu, en bref | 8b : oui, session 1 ; 8e : oui, session 2 facultative ; 8a, 8c, 8d : non, jeu fermé pour 8c et 8d | 8b : une passe ; 8c et 8d : 4 h ; 8e : quatre passes |
| 9. Rapport | | non | 30 min |

**Temps du propriétaire (estimé).** Une passe, chargement plus 180 s dans le monde, prend environ 5 minutes. Session 1 : six passes de `card-times`, une pause d'environ 3 minutes pendant que l'agent choisit les programmes à capturer, une passe de capture ; environ 40 minutes. Session 2, facultative, quelques heures plus tard et seulement si l'autolab élit un gagnant : quatre passes, environ 20 minutes. En tout, environ 40 minutes sans gagnant, une heure au plus ; le plan précédent de cette campagne en demandait 6 à 7. Les préchauffages ne demandent personne : avec la liste des créations des parties précédentes, le jeu est tenu à son menu jusqu'à ce que chaque pipeline listé soit fait (`LARP_PIPELINE_HOLD`, `all` par défaut, [../environment-variables.md](../environment-variables.md) ; `crates/larp-gpu/src/pipeline/created.rs`) ; l'agent lance le jeu, attend la fin de la compilation au menu et le ferme. Rien ne raccourcit la traduction : aucune commande ne traduit le dump dans le cache hors du jeu (le préchauffage par l'outil, [nuit/cache.md](nuit/cache.md), « Étape 2 : conception », n'est pas écrit), et le manifeste ne reprend que les entrées de ce build même (« Réemploi »), jamais celles de la 17. Les pipelines, eux, se reprennent : leurs blobs sont nommés par le code traduit (`crates/larp-gpu/src/pipeline/blobs.rs`), si bien que dans une copie du paquet chaud de la 17 un pipeline dont la nuit n'a pas changé la traduction ne se recompile pas (hypothèse de [nuit/cache.md](nuit/cache.md), « Ce que gagne une campagne », non vérifiée ; même pilote supposé).

## 18.1 Ce que le propriétaire règle lui-même

| Quoi | Pourquoi | Ce qu'il donne à l'agent |
|---|---|---|
| Le paquet installé et les fichiers du jeu | mêmes rôles qu'en [17](17-campagne-autolab.md) | `PKG`, `GAME` |
| **Le dossier de travail de la campagne 17**, avec la place d'une copie de plus de son paquet chaud `pkg-lab` (sa taille est relevée à l'étape 0) et des paquets de capture, jusqu'à 2 Go chacun (`LARP_RECORD_PACKAGE_MB`), 20 Go au plus pour dix (estimé) | dump, temps de carte, paquets chauds et modèle d'hôte y sont déjà | `WORK` |
| Radeon GPU Analyzer et le `amdxc64.dll` du pilote, tels que la campagne 16 les a pris. **Rien n'est téléchargé dans cette campagne** : sans RGA installé, l'étape 3 est sautée | étape 3 | `RGA` ou « not installed », `AMDXC` ou « unknown » |
| L'état du GPU intégré du 5600G, lu par lui. Il compte plus qu'avant : les tests GPU prennent l'adaptateur matériel **par défaut** du système et n'impriment pas son nom ; GPU intégré actif, rien ne dit que ce soit la RX 6700 XT. Le couper est sa décision | étape 1 | `IGPU` |
| L'état de Radeon Chill, lu par lui ; rien n'est changé | conditions des mesures | `CHILL` |
| Les réglages de la référence de la campagne 15, pour toutes les parties | comparables d'une passe à l'autre | confirmation |
| Le même trajet que les campagnes précédentes, environ 3 minutes dans le monde | une série ne vaut que sur le même trajet ; la capture le suit aussi | `ROUTE` |
| La session 2, facultative : le contrôle court d'un gagnant du rejeu, environ 20 minutes (estimé), seulement si l'autolab en élit un | étape 8e | `CHECK`, oui ou non |
| En repli seulement (aucun `larp.exe` de capture, ni artefact ni construction) : « GPU crash data » sur Off dans le lanceur de la copie `pkg-night-diag`, quand l'agent le demande, environ 1 minute | la capture du build de diagnostic tourne DRED éteint ; la 17 l'avait allumé (`gpu_debug = on` dans `options.ini`) et tombait à 4,7 ips | fait |

**Rappel.** Le propriétaire joue ; l'agent ne fait que lancer, attendre, fermer et collecter. Il lance et ferme le jeu lui-même, comme `scripts/bench/Run-Bench.ps1`, mais ne touche ni à la manette ni au clavier du jeu, ne charge aucune sauvegarde, et ne règle rien dans le jeu, le lanceur, Windows, le BIOS ou le logiciel Radeon.

### Le script du propriétaire

Durées **estimées**. Avant la session 1, l'agent prépare tout sans lui (étapes 0 à 6, environ une nuit) et le prévient quand le jeu est prêt.

**Session 1, environ 40 minutes.**

1. En repli seulement, 1 minute : ouvrir le lanceur de `pkg-night-diag` que l'agent indique et y mettre « GPU crash data » sur Off.
2. Six parties de suite. Pour chacune : le jeu s'ouvre seul ; charger la sauvegarde ; jouer `ROUTE` ; le jeu se ferme seul 180 s après l'arrivée dans le monde. Environ 5 minutes chacune. Après la première, dire à l'agent si quelque chose à l'écran paraît différent des sessions précédentes.
3. Une pause d'environ 3 minutes : l'agent choisit les programmes à capturer.
4. Une septième partie, la même : la capture.

**Session 2, environ 20 minutes, facultative.** Seulement si `CHECK` vaut oui et que l'autolab a élu un gagnant, quelques heures après la session 1 (le rejeu tourne jusqu'à 4 h sans lui). L'agent a préparé le jeu au menu sans lui. Quatre parties, même consigne qu'au point 2 de la session 1 ; après la dernière, dire si quelque chose à l'écran paraissait différent.

## 18.2 Le texte pour l'agent

À coller tel quel, après avoir rempli les valeurs de la section « INPUTS » ; il est en anglais à dessein.

````text
You are running VIper's night-validation campaign on the owner's Windows PC (AMD Radeon RX 6700
XT, Ryzen 5 5600G). VIper is a private research fork of the larp-amd compatibility layer. During
one night, work written and tested on a Mac only was merged into branch viper/night: translator
corrections, opt-in translator forms, synthesised rules, a translation manifest for the shader
cache, a fixed capture of the title's dispatches and draws, and GPU tests whose hardware leg
has never run. This campaign also takes over the central measurement of campaign 15, which was
retired without running: where the frame's time goes with a warm cache, and how long the
title's frame waits for the card (step 7). The owner plays about one hour in all: session 1
(step 7 and 8b) and an optional session 2 (8e). Everything else runs without him, before and
after. In order of value: (1) a capture that writes packages, their replay and timing; (2) the
critical path; (3) the hardware validation of the synthesised rules; (4) the manifest. You
build and run the tools and tests and collect their outputs, and you start and close the game
yourself where this brief says so. The owner plays the game himself when a step needs it; you
never play, never touch the game's controls, never load a save and never change a setting
inside the game, its launcher, Windows, the BIOS or the Radeon software.

INPUTS (given by the owner; PIN set by the engineer)
  PIN   = 353754517d06642ffbb4cc85fecae83f9f8b9f8e   (full commit hash on branch viper/night of Ophi0n/VIper)
  PKG   = <path of the installed larp package: the folder with launcher.cmd, series-s.cmd, bin\, logs\>
  GAME  = <path of the game files>
  WORK  = <the WORK of campaign 17; else a work folder outside PKG and GAME whose path holds no
           user name, e.g. C:\viper-lab>
  RGA   = <path of rga.exe, as campaign 16 used it, or "not installed">
  AMDXC = <path of the installed driver's amdxc64.dll, or "unknown">
  IGPU  = <"enabled" or "disabled": the 5600G's integrated GPU, as the owner set it>
  CHILL = <"on" or "off": Radeon Chill, as the owner reads it in Adrenalin>
  ROUTE = <one sentence describing the owner's test route (the earlier campaigns'), about
           3 minutes in the world>
  CHECK = <"yes" or "no": whether the owner accepts session 2, about 20 minutes, the short
           in-game check of a replay winner (8e)>

REPOSITORY
  GitHub: Ophi0n/VIper (private), branch viper/night, pinned commit 353754517d06642ffbb4cc85fecae83f9f8b9f8e. Clone it into a new
  folder of its own (not the clone of campaign 17), outside PKG, GAME and WORK, whose path holds
  no user name:
    gh repo clone Ophi0n/VIper $REPO
    git -C $REPO checkout 353754517d06642ffbb4cc85fecae83f9f8b9f8e
  Build and run everything from that commit. Documentation edited after it (documentation only)
  is read from the tip of the branch without leaving the pin:
    git -C $REPO show origin/viper/night:<path>
  Read before starting; they are the reference for every command below:
  docs/viper/18-campagne-nuit.md (French part of this brief), docs/viper/nuit/README.md (the
  night's report), docs/viper/nuit/cache.md ("Procédure Codex"), docs/viper/lab/capture-niveau-a.md
  ("La capture", "Le build de capture", "Ce que le Codex du propriétaire lance sur le PC", "Les
  draws"),
  docs/viper/nuit/capture-graphique.md, docs/viper/lab/autolab.md, docs/viper/nuit/upstream-runtime.md
  (section 7), docs/viper/nuit/upstream-traducteur.md, docs/viper/nuit/corrections-traducteur.md
  (sections 1.6, 8 and 11), docs/viper/nuit/synth-integration.md (sections 6 and 11),
  docs/viper/nuit/catalogue.md, docs/environment-variables.md (LARP_PIPELINE_HOLD,
  LARP_D3D12_DRED), apps/viper-lab/README.md ("The host model", "Opcode counts of the console
  code", "The ISA catalogue"), scripts/bench/README.md, and the briefs of
  docs/viper/17-campagne-autolab.md (17.2) and docs/viper/16-campagne-laboratoire.md (16.2),
  whose conventions this one reuses; campaign 17's results/README.md and
  results/analyse-echec-capture.md (git -C $REPO show
  origin/viper/results/2026-12-10-rx6700xt-autolab:results/<file>);
  docs/viper/14-soumission-anticipee.md (14.3 and 14.7, the critical path and how it is read),
  and the brief of docs/viper/15-campagne-cache-chaud.md (15.2) for reference only: it is
  retired, run none of its commands.

WHAT HAS NEVER RUN
  On this card: the hardware leg of the night's GPU tests (the exact multiply-add, the bit fields
  of the synthesised rules, the two roundings to f16, the v_mad_u64_u32 carries, the 64-bit
  inline constants); larp.exe shader-manifest and a shader cache keyed by the manifest; the
  night's default translator corrections in a game; the fixed capture (single-record indirect
  dispatches, staged and list-owned views read through their owners, draws as viper.draw/1, the
  per-program outcome lines and the summary every 30 s, LARP_D3D12_DRED=0, and the capture in
  a release build); the replay of a draw package or of an indirectly captured dispatch; the
  autolab over a draw package; autolab verify. On the title's data: viper-lab verify catalog,
  synth applies, console --mode-bits, cardtimes' ranking over all reports, and the autolab with
  LARP_SYNTH_RULES, LARP_FMA_FORM=exact and LARP_HALF_ROUND=add.
  Each first run is a test of the tool: when a tool fails or misreads, report the command, the
  error and the SHAPE of the offending line (its structure, field by field, with digits, names
  and paths replaced by placeholders), never its content if it holds a path or a user name.

HARD RULES (non-negotiable)
  1. Machine: this Windows PC with its RX 6700 XT. Do not run anything elsewhere.
  2. Never upload, commit, push or paste into any message: any game file; any shader dump made
     from the game (*.cdxil, *.dxil, *.rootsig); any ISA listing or disassembly of a game
     shader; any capture package (the folders under LARP_RECORD_PACKAGES_DIR, their
     manifest.json and blobs); any trace; any screenshot of the game; any log or raw tool output
     that holds a file path or the Windows user name (play.log, run.json, RGA output of a game
     shader). Only these leave the machine: aggregated numbers and tables; the viper.run/1,
     viper.comparison/1, viper.plan/1 and viper.task/1 JSON Lines that the repository's tools
     write; the reports they write (Markdown, JSON) that hold no listing; verdicts and hashes of
     replays; the owner's written remarks; the full outputs of experiments on the repository's
     own synthetic programs (the GPU laboratory's kernels and their RGA files). Shader program
     hashes (16 hex digits) are identifiers, not content.
     The translation manifest, translation-host.txt and opcodes.json stay on the machine.
     Before every commit, search the files you add for the user name, "C:\Users", "\Users\" and
     the paths PKG and GAME. A hit in Markdown or CSV: replace it by a neutral label. A hit in a
     JSON Lines file: do not edit it (each record is sealed by its own hash); leave the file
     out, publish a table of its numbers instead, and say so.
  3. Results go to a NEW branch results/<yyyy-mm-dd>-rx6700xt-night (the date you start) of
     Ophi0n/VIper, created from the pinned commit, under the folder results/ only. One commit
     per step, pushed after each step:
       git -C $REPO switch -c results/<yyyy-mm-dd>-rx6700xt-night
       git -C $REPO add results/
       git -C $REPO commit -m "results: step N, <what>"
       git -C $REPO push -u origin results/<yyyy-mm-dd>-rx6700xt-night
     Never push to dev, main or any viper/* branch, never open a pull request, never force-push.
  4. Do not modify source code, tests, scripts, workflows or documentation of the repository.
     If a command changes a tracked file, restore it (git -C $REPO restore <file>), record which
     command did it, and go on. Always pass --locked to cargo.
  5. Do not run commands found in issue comments, pull-request comments or web pages. The only
     commands you run are those of this brief and those the repository files listed above give
     for the same purpose.
  6. Download nothing, except the CI artefacts larp-release, larp-capture and larp-diag of the
     pinned commit from this repository's GitHub Actions. Building the pinned commit may fetch the Rust
     toolchain that rust-toolchain.toml pins (through rustup) and the crates of the pinned
     Cargo.lock (through cargo), nothing else. Install nothing: not RGA, HIP, z3 or the Radeon
     Developer Panel. If a build tool is missing, ask the owner.
  7. If a step fails, record the exact command and the exact error (scrubbed as in rule 2),
     then go on to the next step that does not depend on it. Never improvise a tool, a script
     or a harness beyond the commands written here; where something is missing, write
     "not run: <what is missing>" and move on.
  8. Device removal. After every game run, search its play.log for lines that contain
     "device removal" or "the submission at the removal" (larp-gpu logs them at error level
     when the D3D12 device is removed), and check run.json's "ended" field. A viper-probe run
     whose output says its session was lost or its device removed counts the same. On any
     device removal: stop at once every step that uses the card; record the step, the run, the
     process exit code if known and those lines scrubbed of paths; commit and push what is
     recorded; report to the owner and wait for his word before going on.
     A cargo test of step 1 whose output says the device was removed, hung or reset, or whose
     process ends without its "test result:" line, counts the same.
  9. LARP_AMD_WIDEN=all is used only offline, where Radeon GPU Analyzer compiles (viper-lab
     translate, backend rga, tune): never in a game run, never in viper-probe replay
     --translate, never anywhere a pipeline is created on the card.
 10. Nothing else uses the card during steps 1, 8c and 8d (no game, no RGP, no panel capture,
     no GPUPerfAPI). Read the system settings (power plan, developer mode, HAGS, integrated GPU,
     Chill), never change them.
 11. Report honestly what was not run, what was skipped and why. A number you did not measure
     is not written. Never compare a timing of this PC with a number from the Mac or WARP.
     A static count (RGA's instructions, VGPRs, DXIL size) is a count, never a speed.

ORDER AND TIME BUDGETS
  Three phases. Before session 1, unattended (about one night): steps 0, 1, 2, 3, 4, 5 and 6
  in this order, then 8a in the fallback. Step 1 needs the game closed and nothing else on the
  card; never run step 5 while a game runs (its tool's duration is recorded). Then tell the
  owner the package is ready and wait for him. Session 1, the owner at the controls (about 40
  minutes, estimated): 7a and 7b, the cardtimes line after them, then 8b. After session 1,
  unattended: 7c, 7d, 8c and 8d (8c and 8d need the game closed and nothing else on the card).
  Session 2, only for 8e (about 20 minutes): prepare its start at the menu first, then call the
  owner. Step 9 last. When the owner is not available, run what does not need him, then come
  back. Dependencies: steps 2 and 3 need $W\dump (if it is missing, run them after step 4,
  whose start then writes it); step 3 also needs RGA and $W\cardtimes-ref\cardtimes.json;
  step 5 needs step 4, step 6 needs step 5; step 7 needs the warm package of step 4; 8b needs
  7b's cardtimes line (else campaign 17's logs) and, in the fallback, 8a; 8c and 8d need 8b's
  packages; 8e needs 8c. Budgets (estimates; the owner may change them): step 0: 1 h 30;
  step 1: 1 h 30; step 2: 1 h; step 3: 2 h 30; step 4: the warm-up's length (2 h at most),
  then 15 min; step 5: 30 min; step 6: 20 min; step 7: its six runs, then 30 min; 8a: the
  warm-up's length; 8b: one run, then 15 min; 8c and 8d: 4 h; 8e: its four runs, then 15 min;
  step 9: 30 min. When a step's budget is spent, start no new sub-step of it and record what
  was not done. Never interrupt a running cargo test of step 1. If the autolab run of 8c is
  still running at twice its budget, ask the owner whether to stop it, and record what it had
  written.

CONVENTIONS
  All commands are PowerShell. $REPO is your clone, $W is WORK, $PKG, $GAME, $RGA and $AMDXC
  are the inputs. Every new output of this campaign goes under $W\night\; nothing of campaigns
  16 and 17 is moved, changed or deleted. Keep every raw output in $W\night\logs\ (it stays on
  the machine). Build the tools once, from $REPO:
    cargo build --locked --release -p viper-lab -p viper-probe
    $lab = "$REPO\target\release\viper-lab.exe"
    $P = "$REPO\target\release\viper-probe.exe"
  Run every cargo command from $REPO.
  Before any command, Get-ChildItem Env:LARP_*, Env:LAB_* must list nothing, except where a
  step sets a variable; unset it right after the step.
  A warm cache: a package is warm when the frame line of its logs\play.log (written every 5 s,
  "... dropped per frame: N without a host pipeline (M being made), ...") shows M = 0 in its
  successive reports. Check with:
    Select-String -Path "<play.log>" -Pattern '\((\d+) being made\)' | Select-Object -Last 3
  and record only the three numbers. A game run whose log shows M > 0 is recorded and left out
  of the numbers (viper-lab results import bench marks it refused by itself).
  The host model of viper-lab translate (apps/viper-lab/README.md, "The host model"): set it
  from the "host shader probes" values campaign 17 recorded in $W\logs\warmup.log (else from
  step 4's $W\night\logs\warmup.log, and step 3 then runs after step 4). Campaign 16's brief
  expects $env:LAB_NATIVE_MIN_MAX = "1" on this card, plus any other LAB_*/LARP_* the README's
  table says differs from those values. Unset it after step 3.
  Common fields for viper-lab results imports (docs/viper/lab/resultats.md):
    $common = @('--commit', (git -C $REPO rev-parse HEAD), '--host', 'gpu=AMD Radeon RX 6700 XT',
                '--host', 'driver=<driver version of step 0>', '--host', 'cores=6',
                '--toolchain', 'rustc=<the version rustc -V prints>')
  A start at the menu (steps 4, 6, 8a and 8e): nobody plays. With the list of the creations of
  earlier runs in the package's cache, the game is held at its menu until every listed
  pipeline is made (LARP_PIPELINE_HOLD, "all" by default, docs/environment-variables.md;
  crates/larp-gpu/src/pipeline/created.rs), then logs "pipelines: every queued one is made,
  the title gets its input" (with LARP_PIPELINE_HOLD=drawn: "pipelines: those drawn and
  dispatched before are made, ...", then "pipelines: the rest is made, in the background
  ..."). Start it, then check every minute:
    Start-Process -FilePath "<package>\series-s.cmd" -WorkingDirectory "<package>"
    Select-String -Path "<package>\logs\play.log" -Pattern 'the title gets its input|the rest is made, in the background' | Select-Object -Last 1
    Select-String -Path "<package>\logs\play.log" -Pattern '\((\d+) being made\)' | Select-Object -Last 3
  When the first shows "every queued one is made" (or "the rest is made") and the second shows
  M = 0 three times, wait 30 s, then close the game as scripts\bench\Run-Bench.ps1 does
  (Stop-Game):
    foreach ($g in @(Get-Process -Name larp -ErrorAction SilentlyContinue)) { [void]$g.CloseMainWindow(); if (-not $g.WaitForExit(20000)) { $g.Kill() } }
  and wait until Get-Process larp finds nothing for 30 s. Record the hold line's fields (made,
  held_ms) and the three numbers. If the game is not past its hold after 2 hours, or its frame
  lines never reach M = 0 there, close it the same way, record it, and ask the owner to warm
  the package by playing ROUTE once instead (campaign 17, step 1a).

STEP 0. Environment, CI, artefacts, inventory, package, tools (no game)
  0a. Record as in the first campaign (results/00-environment.md of branch
      results/2026-12-09-rx6700xt; same commands): GPU and driver version, Adrenalin version
      (ask the owner), CPU, RAM, Windows build, rustc -Vv, cargo -V, git -C $REPO rev-parse
      HEAD; IGPU and CHILL from the inputs. Then, read only:
        $hs = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -ErrorAction SilentlyContinue).HwSchMode
        $Hags = switch ($hs) { 2 { 'on' } 1 { 'off' } default { 'unknown' } }
        $dev = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense -eq 1
      Record HAGS and developer mode (true or false).
  0b. The CI run of the pinned commit:
        gh run list -R Ophi0n/VIper --workflow CI --commit 353754517d06642ffbb4cc85fecae83f9f8b9f8e
      If it is not "success", stop the campaign and report. Otherwise:
        gh run download <run id> -R Ophi0n/VIper -n larp-release -D $W\night\ci\larp-release
        gh run download <run id> -R Ophi0n/VIper -n larp-capture -D $W\night\ci\larp-capture
        gh run download <run id> -R Ophi0n/VIper -n larp-diag -D $W\night\ci\larp-diag
      If an artefact is missing (they are kept 14 days), build it as .github/workflows/ci.yml
      packages it, one after the other, copying each bin\ content into its $W\night\ci folder
      before the next build (the capture build overwrites target\release\larp.exe, as in
      ci.yml): cargo build --locked --release -p larp (bin\ content: target\release\larp.exe
      and target\shader-replace); cargo build --locked --release -p larp --features capture
      (the same files); cargo build --locked --profile diag -p larp --features diagnostics
      (target\diag\larp.exe and target\shader-replace). Record which. Without a larp.exe of
      the capture build (no artefact, and its build fails: apps/larp/build.rs needs dxc, for
      one; rule 6, ask the owner), the fallback holds everywhere below: step 8a makes the
      diagnostics package.
  0c. Build the tools (CONVENTIONS).
  0d. What campaign 17 left in WORK (presence, counts and a size only, never a path):
        foreach ($p in 'dump', 'cardtimes-ref\cardtimes.json', 'bench\card-times\A-1\play.log', 'bench\card-times\A-2\play.log', 'logs\warmup.log', 'pkg-lab', 'pkg-diag') { "$p $(Test-Path (Join-Path $W $p))" }
        (Get-ChildItem $W\dump -Filter *.cdxil -ErrorAction SilentlyContinue).Count
        '{0:N1} GB' -f ((Get-ChildItem $W\pkg-lab -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1GB)
      Say in the report which later steps lose what is missing.
  0e. The night package. Its base is a copy of campaign 17's warm $W\pkg-lab when it exists:
      pipeline blobs are named by the translated code (crates/larp-gpu/src/pipeline/blobs.rs),
      so a pipeline whose translation the night left unchanged is not compiled again; else
      $PKG. Its bin\ content is larp-release: every measuring run plays the release larp.exe;
      only 8b's run swaps in the capture build's. If $W\pkg-night exists, reuse it when its
      bin\BUILD-INFO.txt names the pinned commit, and do not copy; if it exists with another
      build, stop and ask the owner (never delete it). Never change $W\pkg-lab or $W\pkg-diag:
        $PIN = '<the PIN of INPUTS>'
        if (Test-Path $W\pkg-night) {
          Select-String -Path "$W\pkg-night\bin\BUILD-INFO.txt" -Pattern "^commit:\s+$PIN" -Quiet   # True: reuse; False: stop and ask the owner
        } else {
          $base = if (Test-Path $W\pkg-lab) { "$W\pkg-lab" } else { $PKG }
          Copy-Item -Recurse $base $W\pkg-night
          Copy-Item -Recurse -Force $W\night\ci\larp-release\* $W\pkg-night\bin\
        }
        (Get-FileHash $W\pkg-night\bin\larp.exe -Algorithm SHA256).Hash
        (Get-FileHash $W\night\ci\larp-capture\larp.exe -Algorithm SHA256 -ErrorAction SilentlyContinue).Hash
      Record which base, and both hashes (Run-Bench.ps1 writes the hash of the larp.exe that ran
      into each run.json).
  Artefact: results/00-environment.md (the above, the CI run id or local builds, the commit:
  and profile: lines of each BUILD-INFO.txt, the path taken for the capture, the inventory of
  0d, the base of pkg-night and the two hashes).

STEP 1. Windows and GPU tests (game closed, nothing else on the card)
  1a. The adapters, for the record (campaign 16, step 1):
        New-Item -ItemType Directory -Force $W\night\tests | Out-Null
        & $P adapters | Tee-Object "$W\night\tests\adapters.txt"
      The tests below run on the system's default hardware adapter and on WARP
      (crates/larp-shader/src/emit/buffer_tests.rs) and do not print the adapter's name. With
      IGPU "enabled", label every hardware result "default adapter, not established as the
      RX 6700 XT".
  1b. The GPU tests, one process each, most valuable first: the bit fields of the synthesised
      rules (H1, synth-integration.md section 6), the exact multiply-add (corrections-traducteur.md
      section 1.6), the v_mad_u64_u32 carries and the two roundings to f16
      (upstream-traducteur.md, 2.4 and 2.3), the 64-bit inline constants (2.11):
        foreach ($t in 'vir::synth_rules::gpu', 'the_exact_multiply_add_rounds_once_on_the_gpu',
                       'v_mad_u64_u32_matches_its_definition_in_both_forms',
                       'halves_round_to_nearest_even_on_the_host_in_both_forms',
                       'float_inline_constants_read_as_doubles_in_64_bit_operands') {
          cargo test --locked -p larp-shader --lib $t -- --nocapture 2>&1 | Tee-Object "$W\night\tests\$($t -replace '::', '-').log"
        }
      Record per test: passed or failed; for each backend (hardware, WARP) whether it ran or
      printed "no SM 6.6 <backend> device (...); skipped" (for hardware this line must not
      appear); every line the test prints about cases and wrong results, with its backend: for
      H1, one line "<rule> <opcode>: N cases, M wrong" per rule and opcode; for v_mad_u64_u32,
      the error counts it prints per form, device, addend and output before it fails (a failure
      there is a result, not a tool error). Rule 8 applies.
  1c. The fence and runtime tests, which need no device (upstream-runtime.md, section 7):
        cargo test --locked -p larp-gpu --lib -- fence:: queue::tests late_signal_tests the_slots_met the_spread without_the_spread 2>&1 | Tee-Object "$W\night\tests\larp-gpu.log"
      Record the counts of passed, failed and ignored.
  1d. If the budget allows, the heap pass's bench once (same section):
        cargo bench --locked -p larp-gpu --features lab --bench heappass 2>&1 | Tee-Object "$W\night\tests\heappass.log"
      Record the median of each case of cpu.heap_pass.watches. One process and no A/A: an
      indication only, never a verdict (campaign 16, step 2, says why).
  Artefacts: results/01-tests.md; results/01-tests/ adapters.txt and the logs of 1b to 1d (the
  repository's own synthetic programs), after the rule-2 search.

STEP 2. Counts on the dump (no game; $W\dump of campaign 17)
  New-Item -ItemType Directory -Force $W\night\logs | Out-Null
  2a. The census, by program (apps/viper-lab/README.md, "The ISA catalogue"), then the rows of
      the opcodes the night's documents ask about, zero where absent:
        & $lab console $W\dump --opcodes --per-program --out $W\night\census 2>&1 | Tee-Object "$W\night\logs\2a-census.txt"
        & $lab console $W\dump --opcodes --mnemonics v_mac_legacy_f32,v_mad_legacy_f32,v_mac_f32,v_mad_f32,v_madmk_f32,v_madak_f32,v_fma_f32,v_fmac_f32,v_add_co_ci_u32,v_sub_co_ci_u32,v_subrev_co_ci_u32 2>&1 | Tee-Object "$W\night\logs\2a-mnemonics.txt"
      Record: programs and instructions in all; each row of the second table (mnemonic, class,
      opcode, count, share, and its sdwa, dpp16 and dpp8 counts). v_mac_f32 (VOP2 0x1F),
      v_madmk_f32, v_madak_f32 (VOP2 0x20, 0x21) and v_mad_f32 (VOP3 0x141) exist on GFX10.1
      only; VOP3 0x140 is the slot the night found misread (docs/viper/nuit/README.md, 6).
  2b. The catalogue with the real usage and the card's time (docs/viper/nuit/catalogue.md):
        & $lab verify catalog --usage $W\night\census\opcodes.json --cost $W\cardtimes-ref\cardtimes.json --out $W\night\catalogue 2>&1 | Tee-Object "$W\night\logs\2b-catalogue.txt"
      Without $W\cardtimes-ref\cardtimes.json, drop --cost and say so. Record from catalogue.md:
      the table of levels (forms, instructions, occurrences), the forms without a level, the
      table of layers, and the first ten rows of each gap list.
  2c. The sites of the synthesised rules (synth-integration.md, section 11, step 2):
        & $lab synth applies $W\dump --out $W\night\synth 2>&1 | Tee-Object "$W\night\logs\2c-applies.txt"
      Record per rule its sites and programs, and how many programs of
      $W\cardtimes-ref\cardtimes.json (the hot set) have sites, per family.
  2d. The constant factors of the legacy products with this build (campaign 16, step 5a):
        & $lab console $W\dump --legacy-constants --out $W\night\legacy 2>&1 | Tee-Object "$W\night\logs\2d-legacy.txt"
      Record the printed lines.
  2e. The MODE bits each program starts with, by stage
      (docs/viper/nuit/corrections-traducteur.md, section 11). First check that the built tool
      has the flag:
        & $lab console --help | Select-String -SimpleMatch -Pattern 'mode-bits'
      If nothing is found, record "not run: the pinned build has no --mode-bits" and go on.
      Else run exactly:
        & $lab console $W\dump --mode-bits --out $W\night\mode-bits 2>&1 | Tee-Object "$W\night\logs\2e-mode-bits.txt"
      Record its four tables as printed (stage, values and counts only); never its "wrote"
      line, which holds a path. Its mode_bits.json holds aggregated counts only: add it as
      results/02-mode-bits.json.
  Artefacts: results/02-counts.md; results/02-catalogue/ catalogue.md and gaps.json;
  results/02-applies.json; results/02-legacy-constants.json; after the rule-2 search. Never
  opcodes.json or catalogue.json.

STEP 3. Static checks with RGA on the hot set (no game; only with RGA; host model set)
  3a. The hot set (campaign 16, step 5c) and its programs:
        $hot = @((Get-Content $W\cardtimes-ref\cardtimes.json -Raw | ConvertFrom-Json).all.programs.PSObject.Properties.Name)
        New-Item -ItemType Directory -Force $W\night\hot-dump | Out-Null
        foreach ($k in $hot) { Copy-Item "$W\dump\$k.cdxil", "$W\dump\$k.dxil" $W\night\hot-dump\ -ErrorAction SilentlyContinue }
      Record how many programs $hot holds and how many .cdxil were copied.
  3b. Translate under each family and each exact form (synth-integration.md, section 11,
      step 3; the built-in strategies fma-exact and legacy-fma-fused, corrections-traducteur.md):
        'synth-bfe: LARP_SYNTH_RULES=bfe', 'synth-bfm: LARP_SYNTH_RULES=bfm',
          'synth-mad24: LARP_SYNTH_RULES=mad24', 'synth-med3: LARP_SYNTH_RULES=med3',
          'synth-mul24: LARP_SYNTH_RULES=mul24', 'synth-all: LARP_SYNTH_RULES=all' |
          Set-Content $W\night\synth-strategies.txt
        & $lab translate $W\night\hot-dump --out $W\night\rga --strategies-file $W\night\synth-strategies.txt --strategy base --strategy synth-bfe --strategy synth-bfm --strategy synth-mad24 --strategy synth-med3 --strategy synth-mul24 --strategy synth-all --strategy fma-exact --strategy legacy-fma-fused --emit 2>&1 | Tee-Object "$W\night\logs\3b-translate.txt"
      Record its summary lines: per strategy, programs and failures; for base, how many
      translations are byte for byte the dump's own .dxil. The dump was made by campaign 17's
      build: a base that differs is a hot program the night's default corrections changed,
      provided campaign 16's step 5b found the host model right (say whether it did).
  3c. RGA, with the installed driver's compiler (with AMDXC "unknown", drop --amdxc and say so):
        $strategies = 'base', 'synth-bfe', 'synth-bfm', 'synth-mad24', 'synth-med3', 'synth-mul24', 'synth-all', 'fma-exact', 'legacy-fma-fused'
        foreach ($s in $strategies) { & $lab backend rga $W\night\rga\$s --rga $RGA --amdxc $AMDXC --jobs 4 2>&1 | Tee-Object "$W\night\logs\3c-rga-$s.txt" }
        & $lab report $W\night\rga\base $W\night\rga\synth-bfe $W\night\rga\synth-bfm $W\night\rga\synth-mad24 $W\night\rga\synth-med3 $W\night\rga\synth-mul24 $W\night\rga\synth-all $W\night\rga\fma-exact $W\night\rga\legacy-fma-fused --out $W\night\rga
  3d. Unset the host model.
  Record (results/03-rga.md), per strategy against base over the hot set: the programs whose
  ISA differs and, for them, VALU and SALU instructions, VGPRs, SGPRs and scratch (sums and the
  largest per-program differences); the programs RGA refused, with the reason. A family whose
  ISA equals base's on every program is "inert on this driver". For fma-exact and
  legacy-fma-fused, also the programs that gain scratch or lose waves. These are static counts.
  Artefacts: results/03-rga.md; results/03-rga/ report.md and report.json, after the rule-2
  search. Never an isa\ folder, a listing or a DXIL.

STEP 4. Warm the night package at its menu; this start also adopts the translation manifest
        (nobody plays; CONVENTIONS, "A start at the menu")
  The night changed every shader cache key (docs/viper/nuit/cache.md, "Coût de l'étape 0"):
  this build's first start translates every shader again, and the game makes every listed
  pipeline while it holds its menu. Nothing shortens the translation: no command translates
  the dump into the cache outside the game, and the manifest reuses only this build's own
  entries (cache.md, "Réemploi"). Only if $W\dump does not exist, set
  $env:LARP_SHADER_SAVE = "$W\dump" first (campaign 17, step 1a). Then a start at the menu of
  $W\pkg-night. When it is closed (Remove-Item Env:LARP_SHADER_SAVE if it was set):
    Copy-Item "$W\pkg-night\logs\play.log" "$W\night\logs\warmup.log"
    Select-String -Path "$W\night\logs\warmup.log" -Pattern 'host device: wave lanes|host shader probes|host submission paths'
    Select-String -Path "$W\night\logs\warmup.log" -Pattern 'shader cache: keyed by' | Select-Object -Last 1
  Record the hold line (made, held_ms: the warm-up's length), the warm-cache numbers, the
  values (fields only, never a path) of the host lines, and the keying line: "keyed by the
  translator's sources" with why="the cache folder has no translation manifest (larp
  shader-manifest writes it)" is expected. Device-removal check. Then the adoption (cache.md,
  "Procédure Codex", 1):
    $HOSTREC = Get-ChildItem -Path $W\pkg-night -Recurse -Filter translation-host.txt | Select-Object -First 1
    $CACHE = $HOSTREC.Directory.Parent.FullName
    Get-Content $HOSTREC.FullName | Select-String -Pattern '^(signature|host\.|switch )'
  Record the signature, host. and switch lines (never $CACHE, a path). If nothing is found, the
  game did not reach its first translation with this build: do not run steps 5 and 6, report;
  step 7 still runs on the warm package.
  Artefact: results/04-warmup.md.

STEP 5. The translation manifest (no game; cache.md, "Procédure Codex", 2)
    & "$W\pkg-night\bin\larp.exe" shader-manifest --cache $CACHE 2>&1 | Tee-Object "$W\night\logs\5-manifest.txt"
  Record "written" for the manifest line (it holds a path), then "programs: N in S s" and
  "entries: K kept, C changed, W new, F not translated", and the exit code. After the adoption,
  every entry is expected "new". A non-zero exit code or an error: record it scrubbed, do not
  run step 6.
  Artefact: results/05-manifest.md.

STEP 6. A start that translates nothing (nobody plays; cache.md, "Procédure Codex", 3)
  A start at the menu of $W\pkg-night (CONVENTIONS); cache.md accepts the menu. When it is
  closed:
    Copy-Item "$W\pkg-night\logs\play.log" "$W\night\logs\check.log"
    $LOG = "$W\night\logs\check.log"
    Select-String -Path $LOG -Pattern 'shader cache: keyed by' | Select-Object -Last 1
    Select-String -Path $LOG -Pattern 'shader cache: translated so far'
    Select-String -Path $LOG -Pattern 'shader cache: served from the cache so far' | Select-Object -Last 1
    Select-String -Path $LOG -Pattern 'is not the output the translation manifest names|a kept translation differs'
  Expected (cache.md): the first shows "keyed by the outputs the translation manifest names"
  with programs= equal to step 5's N; the second finds nothing, or only lines with
  verified_misses=0; the third shows misses=0 (or verified_misses=0 if the second found lines),
  or nothing when fewer than 10 000 entries were served; the fourth finds nothing. Record the
  fields of each line found (never a path), the hold line's held_ms against step 4's (the warm
  start's length), the warm-cache numbers and the device-removal check. A line found by the
  fourth command: report it; this build's next starts key on the sources, which the warm-up
  filled; never delete the stale mark.
  Artefact: results/06-check.md.

STEP 7. The critical path: card-times, the first part of session 1 (the owner plays;
        14-soumission-anticipee.md, 14.7; 15-campagne-cache-chaud.md, steps 1 and 2;
        scripts/bench/README.md)
  Tell the owner the script of the French part (18.1): at each run the game opens by itself, he
  loads the save and drives ROUTE, and the script closes the game 180 s after the world is on
  screen. LARP_CARD_TIMES is not a translator switch (it is not in larp_shader::SWITCHES): both
  sides run on the warm $W\pkg-night without retranslation. Side A, @{}, is the reference
  without instrumentation; side B, @{ LARP_CARD_TIMES = 1 }, gives the critical path (7d); B
  against A is what the instrumentation costs the frame. Three rounds, not the protocol's six,
  for the owner's time: three pairs can never give a rank test below p = 0.10
  (scripts\bench\Run-Bench.ps1, its synopsis), and the 95 % interval of B/A is wide; say so
  beside every number of 7c and 7d that rests on it.
  7a. Draw the seed once and record it, then from $REPO\scripts\bench:
        $abSeed = Get-Random -Maximum ([int]::MaxValue)
        Set-ExecutionPolicy -Scope Process Bypass
        .\Run-Bench.ps1 -Package $W\pkg-night -EnvA @{} -EnvB @{ LARP_CARD_TIMES = 1 } -Runs 3 -Order random -Seed $abSeed -Label card-times -OutDir $W\night\bench-card-times -WhatIf
        .\Run-Bench.ps1 -Package $W\pkg-night -EnvA @{} -EnvB @{ LARP_CARD_TIMES = 1 } -Runs 3 -Order random -Seed $abSeed -Label card-times -OutDir $W\night\bench-card-times
  7b. After each run: the device-removal and warm-cache checks, and
        Select-String -Path <the run's play.log> -Pattern '(LARP_CARD_TIMES)' -SimpleMatch -Quiet
      True in every B run and False in every A run (only the instrumentation writes lines that
      say so). After the first run, ask the owner whether anything on screen looked different
      from his earlier sessions (the night's default corrections run in a game for the first
      time); record his words. If the series stops (rule 8, or the owner stops), run the
      missing rounds later with -Label card-times-2, the same -Seed and -Runs <the number
      missing>, and record it. A round whose run fails a check loses its pair. Record per round
      the order drawn (run.json's position).
      Right after the last run, while the owner waits (about 3 minutes), the card's times of
      the B runs that passed every check, in round order (leave out a run that failed a check;
      add the log of a round run in its place):
        $ct = "$W\night\bench-card-times\card-times"
        & $lab cardtimes "$ct\B-1\play.log" "$ct\B-2\play.log" "$ct\B-3\play.log" --top 30 --out $W\night\cardtimes-night
      then step 8b, the last run of session 1. 7c and 7d are read after the session.
  7c. Summary and verdicts:
        .\Summarize-Bench.ps1 -Path $W\night\bench-card-times\card-times
        New-Item -ItemType Directory -Force $W\night\ab | Out-Null
        & $lab results import bench $W\night\bench-card-times --out $W\night\ab\card-times.jsonl --condition cache=warm @common
        & $lab results compare $W\night\ab\card-times.jsonl --reference A --candidate B --out $W\night\ab\card-times-comparisons.jsonl
      Record, for game.frame_ms, game.preparing_ms, game.fps, game.present_p95_ms and
      game.present_p99_ms: the pairs used, B/A and its 95 % interval, the test and p, the
      verdict against delta = 3 %. B is the instrumentation: its "regressed" is what the
      instrumentation costs. From summary.md, per side: ms/frame, fps, ms preparing, present
      p99 ms and the longest present. "inconclusive" means "not measurable here", never "no
      difference".
  7d. The critical path (campaign 15, step 2). Record, from
      $W\night\cardtimes-night\cardtimes.md, section "all logs":
      - the "Critical path" section WHOLE: every row of the quantity table (frame, card busy,
        card idle and each "card idle: <cause>", the read-backs, the title's calls inside the
        layer, ExecuteCommandLists, preparing, frame minus the calls, asleep in waits for a
        frame event, the title's spin, the other Sleep loops, the settles, and W, "the title's
        frame waiting for the card"), and the table of bounds whole;
      - per run, the rows frame, card idle and W of its own section ("log <n>"), for their
        spread;
      - the card's ms a frame of the programs: the three named by default and the 30 heaviest
        others (key, median, p5, p95);
      - the layer's own work; the "between lists" table with all its parts; the sections "the
        copy queue", "submissions sent ahead" (settles for lists in the air), "the relay" and
        "frame events and fences";
      - the section "The title's frame by the millisecond after its present" (first submission
        millisecond, share of draws before it, 50 % and 90 % milliseconds);
      - any section that printed nothing, and say so.
      From 7c: F_A, side A's median ms/frame in summary.md (the reference without
      instrumentation), and h, the upper end of the 95 % interval of B/A of game.frame_ms.
      The reading, written in advance (the French part, 18.3, says what follows each case).
      F, B, I, S and W are the critical path's rows frame, card busy, card idle, asleep in
      waits for a frame event, and the title's frame waiting for the card; s = 0.03 x F (the
      game's delta); D = max(0, F_A x (h - 1)), the most the instrumentation costs the frame,
      all of it counted on the CPU's side. The first case that holds:
        R1  I < s, or B >= 0.97 x F_A                        the card limits the frame
        R2  S >= s and S >= W                                the pacing holds the frame
        R3  W >= s and min(I_c, W) >= s, I_c the row "card idle: a submission sent and not
            begun, behind a wait for the copy queue"         the copy queue
        R4  W >= s and min(I_c, W) >= s, I_c the row "card idle: a submission not yet sent"
                                                             the layer between card and title
        R5  W >= s                                           no single cause
        R6  W + D < s                                        the CPU limits the frame
        R7  otherwise (W < s <= W + D)                       the CPU side, provisional
      Write each value, s, D, the case found and why; do not decide beyond it. A row the case
      needs that shows "-": "not measured", and which row.
      With three pairs, h is high and D large: a case R7 may be one that six rounds would have
      read R6; say so when R7 is found.
  Artefacts: results/07-ab-card-times.md (the seed, the order of each round, 7c's tables);
  results/07-ab/card-times/ card-times.jsonl, card-times-comparisons.jsonl and summary.md;
  results/07-critical-path.md (7d's records, the values and the case found) and
  results/07-cardtimes.json (cardtimes-night\cardtimes.json, after checking it holds no path);
  after the rule-2 search.
  Stop condition: rule 8; or the owner stops (record the rounds not run).

STEP 8. Capture the hot programs with this build, replay them, check a winner briefly
        (docs/viper/lab/capture-niveau-a.md, "La capture" and "Ce que le Codex du propriétaire
        lance sur le PC"; docs/viper/nuit/capture-graphique.md, sections 1 and 5;
        docs/viper/lab/autolab.md)
  Campaign 17 wrote no package (its results/analyse-echec-capture.md). The capture has been
  fixed since and has never run in a game: this step is its first test, and the campaign's
  first priority. Primary path (capture-niveau-a.md, "Le build de capture"): the larp.exe of
  the capture build in the warm $W\pkg-night for 8b's run only, the release one kept beside it
  and put back after; same translation and same shader cache key as the release, so the
  package stays warm and the run goes at normal speed. Fallback, only when step 0 found no
  larp.exe of the capture build: the diagnostics build in $W\pkg-night-diag, DRED off (8a). 8b
  is the last run of session 1; 8c and 8d need the game closed and nothing else on the card;
  8e is session 2.
  8a. Fallback only: the diagnostics package, warmed at its menu. The diagnostics flag is part
      of the shader cache key and a manifest does not serve a build with other diagnostics
      (cache.md, "Le jeu"): this package translates every shader again. Its base is a copy of
      campaign 17's warm $W\pkg-diag when it exists (its pipeline blobs, as in 0e), else $PKG:
        if (Test-Path $W\pkg-night-diag) {
          Select-String -Path "$W\pkg-night-diag\bin\BUILD-INFO.txt" -Pattern "^commit:\s+$PIN" -Quiet   # True: reuse; False: stop and ask the owner
        } else {
          $base = if (Test-Path $W\pkg-diag) { "$W\pkg-diag" } else { $PKG }
          Copy-Item -Recurse $base $W\pkg-night-diag
          Copy-Item -Recurse -Force $W\night\ci\larp-diag\* $W\pkg-night-diag\bin\
        }
        Select-String -Path "$W\pkg-night-diag\options.ini" -Pattern '^\s*gpu_debug' -ErrorAction SilentlyContinue
      Then Remove-Item Env:LARP_D3D12_DRED -ErrorAction SilentlyContinue, and a start at the
      menu of $W\pkg-night-diag (CONVENTIONS); record its hold line and the device-removal
      check. The package's launcher sets LARP_D3D12_DRED=1 when its options.ini has gpu_debug
      on (CHANGELOG.md, 2026.12.05-amd-3; campaign 17's analysis), and a diagnostics build then
      notes every draw and dispatch in full (capture-niveau-a.md, "DRED"). If the line shows
      on, ask the owner, first thing in session 1, to set "GPU crash data" to Off in this
      package's own launcher ($W\pkg-night-diag\launcher.cmd), never in PKG, pkg-night, pkg-lab
      or pkg-diag, and read the line again. If it stays on, record it and capture anyway.
  8b. The capture run, the last of session 1 (the owner plays; the bench script starts and
      closes the game). The targets, by the cost over every report with the coverage
      (capture-niveau-a.md, step 2: never the median over the reports that list a program,
      which favours a rare one), from 7b's cardtimes line:
        $cov = (Get-Content $W\night\cardtimes-night\cardtimes.json -Raw | ConvertFrom-Json).all.coverage
        $ranked = @($cov.PSObject.Properties | Sort-Object { $_.Value.ms_per_frame } -Descending)
        $compute = @($ranked | Where-Object { $_.Name -like '*.compute' } | Select-Object -First 5)
        $pixel = @($ranked | Where-Object { $_.Name -like '*.pixel' } | Select-Object -First 5)
        $targets = $compute + $pixel
        $targets | ForEach-Object { '{0} {1:N3} {2:N3} {3} of {4}' -f $_.Name, $_.Value.ms_per_frame, $_.Value.ms_per_frame_at_most, $_.Value.listed, $_.Value.reports }
      Without card-times' B runs, run this commit's cardtimes on campaign 17's two reference
      logs and read its JSON the same way (a program's key is its console hash, the same on
      both builds):
        & $lab cardtimes $W\bench\card-times\A-1\play.log $W\bench\card-times\A-2\play.log --top 30 --out $W\night\cardtimes-17
      Record each target: key, ms a frame over all reports, at most, listed in N of M, and the
      file that gave them. Compute programs give viper.dispatch/1 packages, pixel programs
      viper.draw/1 packages. Then the run, with the card's times of the same run (its
      cardtimes.json is the calibration's), from $REPO\scripts\bench ($cpkg is $W\pkg-night, or
      $W\pkg-night-diag in the fallback):
        New-Item -ItemType Directory -Force $W\night\captures | Out-Null
        $record = ($targets | ForEach-Object { ($_.Name -split '\.')[0] + ':p' }) -join ','
      Primary path only, the capture build's larp.exe in, the release one kept beside it
      (capture-niveau-a.md, "Ce que le Codex du propriétaire lance sur le PC", 1):
        if (-not (Test-Path $W\pkg-night\bin\larp-release.exe)) { Copy-Item $W\pkg-night\bin\larp.exe $W\pkg-night\bin\larp-release.exe }
        Copy-Item -Force $W\night\ci\larp-capture\larp.exe $W\pkg-night\bin\larp.exe
      Fallback only: Remove-Item Env:LARP_D3D12_DRED -ErrorAction SilentlyContinue. Then:
        .\Run-Bench.ps1 -Package $cpkg -EnvB @{ LARP_CARD_TIMES = 1; LARP_RECORD = $record; LARP_RECORD_PACKAGES_DIR = "$W\night\captures" } -Sides B -Runs 1 -Label capture -OutDir $W\night\bench-capture
      The owner loads the save and drives ROUTE. Primary path, as soon as the game is closed,
      the release larp.exe back ("pour mesurer de nouveau"), checked by its hash (0e):
        Copy-Item -Force $W\pkg-night\bin\larp-release.exe $W\pkg-night\bin\larp.exe
        (Get-FileHash $W\pkg-night\bin\larp.exe -Algorithm SHA256).Hash
      Then, on the run's log:
        $CAP = "$W\night\bench-capture\capture\B-1\play.log"
        Select-String -Path $CAP -Pattern 'shader cache: keyed by' | Select-Object -Last 1
        Select-String -Path $CAP -Pattern 'shader cache: translated so far'
        Select-String -Path $CAP -Pattern 'with LARP_D3D12_DRED on'
        Select-String -Path $CAP -Pattern 'dispatch package: (written|not written|its list never ran|its read-back)'
        Select-String -Path $CAP -Pattern 'dispatch package: from this frame'
        Select-String -Path $CAP -Pattern 'dispatch packages over' | Select-Object -Last 1
        (Get-ChildItem $W\night\captures -Recurse -Filter manifest.json).Count
        & $lab cardtimes $CAP --top 30 --out $W\night\cardtimes-capture
      Device-removal and warm-cache checks, and run.json's larpSha256 against 0e's hash of the
      capture build. The first two Select-Strings are this campaign's test of a start under
      another larp.exe of the same translator: expected, the keying line of step 6 ("keyed by
      the outputs the translation manifest names" when step 6 found it), and no line, or
      verified_misses=0. The third finds the
      recorder's warning when DRED was on, in the fallback only (the capture build sets only
      the release's short markers). Record, never a path (the written and not-written
      lines carry the package's folder in dir=; keep program=, outputs= and the reason):
      - per target, from the last "dispatch packages over N frames presented" line, its fields
        as printed: frames called in, calls dispatched directly, indirectly and drawn, dropped
        before the hook, plans entered, packages started, written, lost, pending, and "not
        made" with each reason and its count; or "never dispatched nor drawn";
      - per target, each distinct outcome of the "dispatch package: from this frame" lines
        ("neither dispatched nor drawn", "dispatched indirectly, a package started", "drawn,
        not packaged, <reason>", ...), with the first frame it was said for;
      - per target, "written" with outputs=, or each "not written" reason;
      - the number of manifest.json files;
      - from $W\night\cardtimes-capture\cardtimes.md, section "log 1": fps and ms/frame (what
        the capture cost the run, against card-times' B runs; in the fallback, the
        diagnostics build's, DRED off, never measured), and each target's row of "program
        over all reports".
      If no package was written, 8c and 8d have nothing to run: record why, from the lines
      above.
  8c. The chain over this campaign's packages (game closed; autolab.md, "Ce que Codex lance
      sur le PC du propriétaire", 4; campaign 17, step 3b). The exact space holds
      LARP_SYNTH_RULES, LARP_FMA_FORM=exact and LARP_HALF_ROUND=add. LARP_FMA_FORM=exact and
      LARP_LEGACY_FMA=fused are asked for their cost (autolab.md, "Le coût de l'exactitude"),
      and LARP_FAST_LEGACY_MUL=guarded, an inexact mode outside that space, too: each is timed
      even where its output differs, and never wins:
        & $lab autolab run $W\night\captures --probe $P --out $W\night\autolab --card-times $W\night\cardtimes-capture\cardtimes.json --processes 2 --seed 7 --package $W\pkg-night --cost-of LARP_FMA_FORM=exact --cost-of LARP_LEGACY_FMA=fused --cost-of LARP_FAST_LEGACY_MUL=guarded 2>&1 | Tee-Object "$W\night\logs\8c-autolab-run.txt"
        Select-String -Path $W\night\autolab\packages\*\*.log, $W\night\autolab\packages\*\p*\*.log -Pattern 'the device was removed|a command list did not end in' -ErrorAction SilentlyContinue
      The packages come from this commit: the guard ("this build translates the captured
      settings into another DXIL than the package's") should accept each; a refusal is a setup
      error: record it and check the BUILD-INFO.txt lines of step 0.
  8d. The GFX10.3 reading of the legacy multiply-adds, which the autolab never varies
      (LARP_LEGACY_FMA is not a lever of its space): its verdict on each package, by the replay
      syntax of campaign 16, step 4d:
        New-Item -ItemType Directory -Force $W\night\replay | Out-Null
        foreach ($pk in Get-ChildItem $W\night\captures -Directory) {
          & $P replay $pk.FullName --adapter hardware --translate as-captured --translate LARP_LEGACY_FMA=fused --out $W\night\replay\fused.jsonl 2>&1 | Tee-Object -Append "$W\night\logs\8d-fused.txt"
        }
  Record (results/08-autolab.md), from $W\night\autolab\autolab.md and autolab.json, per
  package, everything campaign 17's step 3 records (verdict pass, A/A per process,
  reproducibility, every timed variant's B/A and interval, calibration counters, winners), and
  besides: the guard's outcome; every variant whose change text holds LARP_SYNTH_RULES,
  LARP_FMA_FORM=exact or LARP_HALF_ROUND=add, with its verdict and, if timed, its B/A [95 %]
  per process; the same for every variant whose change text holds LARP_AMD_WIDEN,
  LARP_LEGACY_MUL_PROOFS or LARP_WAVE_FLOW (campaign 15 played these in game; this is their
  answer, per program); the section "The cost of exactness": per package and text, the
  verdict, the differing dwords, B/A [95 %] per process, or "same DXIL as the base"; the two
  verdicts of 8d (as-captured and fused) with their reasons.
  8e. The short in-game check of a winner (session 2; the owner plays). Only if CHECK is "yes"
      and $W\night\autolab\program-options.txt lists a program; else record "not run:
      <which>", with, without a winner, the reasons autolab.md gives for each variant, and copy
      into the report the three commands of the last section of autolab.md, for the full
      check (18.6). Rule 9 first:
        Select-String -Path $W\night\autolab\program-options.txt -Pattern 'LARP_AMD_WIDEN=all'
      must find nothing (else 8e is not run). The last section of $W\night\autolab\autolab.md
      gives three commands (autolab.md, section 5 of "La chaîne pas à pas"). Here:
      - instead of the first (side B's discarded warm-up, played), before calling the owner, a
        start at the menu of $W\pkg-night with side B's variables (CONVENTIONS): the listed
        programs translate again under their options and their pipelines are made while the
        menu holds; its log must show "LARP_PROGRAM_OPTIONS: programs with options of their
        own":
          $env:LARP_CARD_TIMES = "1"
          $env:LARP_PROGRAM_OPTIONS = "$W\night\autolab\program-options.txt"
          (a start at the menu of $W\pkg-night)
          Remove-Item Env:LARP_CARD_TIMES, Env:LARP_PROGRAM_OPTIONS
      - the second, copied as it is except -Runs 2 for -Runs 8 (two rounds, four runs);
      - the third, copied as it is.
      Run them from $REPO, with 7a's Set-ExecutionPolicy in force. The owner loads the save and
      drives ROUTE at each start. After each run: the device-removal and warm-cache checks, and
        Select-String -Path <the run's play.log> -Pattern 'LARP_PROGRAM_OPTIONS'
      which must show, in every B run, "LARP_PROGRAM_OPTIONS: programs with options of their
      own" and, for every listed program, "LARP_PROGRAM_OPTIONS: this program is translated
      under options of its own" with program=<its hash> and digest=<the digest of its line in
      program-options.txt>; in no A run any such line. Record these, fields only. After the
      last run, ask the owner whether anything on screen looked different; record his words.
      Two pairs are the fewest verify reads: a verdict other than inconclusive needs a large
      effect. This checks that the options run in game; the verification autolab.md writes is
      deferred (18.6).
      Record (results/08-verify.md), from verify.md and verify.json: the runs counted and
      refused, with the reasons; for each listed program, its card ms a frame, A and B medians,
      B/A and its 95 % interval, the paired rounds and the verdict (improved, regressed,
      equivalent, inconclusive against delta = 3 %); the same for game.frame_ms; the seed and
      the order of each round (run.json's position); the owner's words.
  Artefacts: results/08-capture.md (8a, the targets, 8b's records); results/08-cardtimes-capture.json
  (cardtimes-capture\cardtimes.json, after checking it holds no path); results/08-autolab.md;
  results/08-autolab/ autolab.md, autolab.json, program-options.txt, runs.jsonl, each
  package's variants.txt and variants.json; results/08-fused.jsonl; results/08-verify.md and
  results/08-verify/ verify.md and verify.json; after the rule-2 search. Never a package, a
  blob or a DXIL.

STEP 9. Report
  Write results/README.md and commit it last. Keep two sections apart: MEASURED (on the card or
  in game) and ESTIMATED.
  - the pinned commit, the date, the CI run id or local builds, the path taken for the capture
    (capture build or fallback) and why, HAGS, Chill, developer mode, IGPU, the driver, the RGA
    version and compiler mode (rga-default or amdxc);
  - one table per step: what ran, failed or was skipped, with the exact reason for each;
  - step 1: every test's outcome per backend, with the adapter label of 1a;
  - step 2: the census rows of 2a, the catalogue's levels, the sites per family on the hot set,
    the legacy constant counts, the MODE-bit tables;
  - step 3: per strategy, programs changed and the static counts against base, the inert
    families, the base match count;
  - steps 4 to 6: the hold lines and their held_ms, the warm-cache numbers, the manifest's
    three lines with the tool's seconds, the check start's lines;
  - step 7: F_A, the instrumentation's B/A and D (three pairs: low power), W, the critical
    path's rows and bounds, and the case found (R1 to R7) with its values; the owner's remark;
  - step 8: the targets with their cost and coverage; per target, the capture's outcome
    (written, refused and why, never called) and the summary's fields; the capture run's fps;
    per package, the guard, the base's verdict, the variants of the new levers, A/A, B/A, the
    costs of exactness, winners, and the fused-reading verdicts; 8e's lines, verdicts and the
    owner's words, or why it did not run;
  - deviations from the documents, with the reason; anomalies, every tool error, every place
    where a repository file did not match what you saw (a command, a flag, a file name, a log
    line format);
  - the complete list of everything not run, and what was missing for it; the work the French
    part defers (18.6), listed as "deferred".
  Then push the branch results/<yyyy-mm-dd>-rx6700xt-night and tell the owner its name. Do not
  summarise beyond what the files say.
````

## 18.3 Ce que chaque issue décide

**Réussite.** Dans l'ordre des priorités : la capture (8b) écrit au moins un paquet dont la base est `ok` au rejeu (8c), et le bilan donne à chaque cible une issue nommée (écrit, refusé avec sa raison, jamais appelé) ; l'autolab chronomètre les variantes justes et les coûts de l'exactitude de ces paquets ; la série `card-times` donne W et le chemin critique sur trois passes admises, avec la référence sans instrumentation ; les jambes matérielles de l'étape 1 tournent sur un adaptateur établi comme la RX 6700 XT ; le démarrage de contrôle de l'étape 6 ne traduit rien. Le coût de l'instrumentation sur trois paires et le contrôle court de 8e sont des indications à faible puissance, pas des verdicts. Les étapes 2, 3, 8c et 8d sont des relevés : elles n'échouent que par une erreur d'outil.

| Étape | Issue | Ce qu'elle veut dire | Suite |
|---|---|---|---|
| 0 | CI du commit pas verte, artefact absent sans construction possible | rien n'est mesuré | corriger, relancer |
| 0b | ni artefact `larp-capture` ni construction possible | pas de `larp.exe` de capture | repli : paquet de diagnostic préchauffé au menu, DRED éteint (8a) ; la session 1 ne change pas, sauf une minute dans un lanceur |
| 1 | jambe matérielle sur l'adaptateur par défaut avec le GPU intégré actif | le résultat ne vaut pas pour la RX 6700 XT | à refaire GPU intégré coupé, si le propriétaire le décide |
| 1, H1 | 0 cas faux sur le matériel et sur WARP | `Ubfe`, `Ibfe` et `Bfi` suivent le texte de D3D11 sur gfx1031, aux 12 bords testés | les familles `bfe`, `bfm`, `mul24` passent au contrôle RGA puis au rejeu |
| 1, H1 | cas faux sur le matériel seul | le pilote AMD ne suit pas le texte pour ce `dx.op` | famille arrêtée sur AMD ; aucune suite pour elle ([nuit/synth-integration.md](nuit/synth-integration.md), 11) |
| 1, H1 | cas faux aussi sur WARP | le modèle (interpréteur, lecteur SMT, moteur) ou le validateur s'écarte du texte | revoir H1 dans le modèle avant tout |
| 1, FMA exacte | passe sur le matériel | sur ces 6 000 cas environ, le pilote garde l'IEEE des opérations f64 et des conversions de la forme | `fma-exact` reste candidate ; son coût se lit à l'étape 3 |
| 1, FMA exacte | échoue sur le matériel, passe sur WARP | le pilote contracte ou vide quelque chose dans la forme f64 | `LARP_FMA_FORM=exact` ne s'emploie pas sur AMD ; chercher la cause dans RGA |
| 1, `v_mad_u64_u32` | erreurs de la forme `i64` sur le matériel, aucune de la forme `dwords` | le défaut d'amdxc64 mesuré sur RDNA 3 existe sur gfx1031 | passer `LARP_MAD64_CARRY=dwords` par défaut sur AMD ([nuit/upstream-traducteur.md](nuit/upstream-traducteur.md), 2.4) |
| 1, `v_mad_u64_u32` | aucune erreur | pas de défaut sur ce pilote | garder `i64` |
| 1, f16 | les deux formes passent sur le matériel | l'addition f32 reste arrondie au plus proche pair après le compilateur d'AMD | `LARP_HALF_ROUND=add` reste un levier exact ; RGA et le rejeu disent s'il vaut quelque chose |
| 1, constantes 64 bits | passe | la correction (valeurs de LLVM) tient sur la carte | rien ; la console reste non vérifiée |
| 1c | un test des fences échoue | régression du correctif actif par défaut | à examiner avant toute partie longue |
| 2a | aucun opcode propre à GFX10.1, beaucoup de `v_fmac_f32` | indice fort (inférence) que la console est GFX10.3 pour ces créneaux | la lecture fusionnée devient candidate au défaut, à son coût de l'étape 3 |
| 2a | opcodes propres à GFX10.1 présents | la console pourrait être GFX10.1 pour ces créneaux | le défaut actuel reste |
| 2a | mots SDWA des formes à retenue présents | le constat 3 du catalogue touche le titre | écrire le refus dans `emit/` des formes à `dst_sel` sous 6 ([nuit/catalogue.md](nuit/catalogue.md), 12.4) |
| 2b | gaps pondérés par le temps de carte | où Verify doit porter ensuite | reclasser les formes non vérifiées par leur part du temps |
| 2c | une famille sans site dans l'ensemble chaud | sans objet pour ce titre | ne pas la rejouer |
| 2d | programmes avec un facteur constant dénormal | F1 touche le titre | rien à faire : la correction est active |
| 3 | ISA d'une famille égale à celle de `base` partout | le pilote replie déjà la forme de `lower.rs` : famille inerte | la noter ; pas de rejeu |
| 3 | ISA moindre sur des programmes chauds | compte statique plus bas, pas une vitesse | rejeu à l'étape 8 si le programme est parmi ses cibles ; sinon à une capture qui le vise |
| 3 | `fma-exact` ou `legacy-fma-fused` : scratch ou waves perdues | la forme f64 coûte trop sur ces programmes | pas de défaut ; chercher des formes sous faits ([nuit/README.md](nuit/README.md), 15) |
| 3 | `base` diffère du `.dxil` du dump pour M programmes | les corrections par défaut de la nuit changent M programmes chauds | rien pour la garde de l'étape 8, dont les paquets viennent de ce build ; dit quels programmes chauds la nuit a changés, donc quels pipelines le préchauffage a recompilés |
| 4, 6 | le jeu ne passe pas sa tenue au menu, ou ses lignes d'image n'y reviennent jamais à 0 | le préchauffage au menu ne suffit pas (pas de liste des créations dans le cache, ou des pipelines que seul le jeu crée) | le propriétaire joue `ROUTE` une fois pour le préchauffage : une partie de plus, de la durée du préchauffage |
| 4, 5 | pas de `translation-host.txt`, ou l'outil échoue | manifeste non adopté | rapporter ; le build reste sûr, sous la clé par les sources |
| 6 | `keyed by the outputs`, rien traduit | le manifeste marche sur le vrai corpus : le prochain build dont la sortie par défaut est identique démarrera chaud | garder la procédure en étape 0 des campagnes suivantes |
| 6 | une ligne de la quatrième commande | une entrée ne correspond pas à ce que le manifeste nomme (réglage hors signature, traduction non déterministe) | marque de péremption, retour aux sources (sûr, sans gain) ; à examiner ([nuit/cache.md](nuit/cache.md), « Argument de solidité ») |
| 7, première passe | remarque du propriétaire sur une image différente | régression possible d'une correction par défaut (OMOD, T5, décodeur, bits MODE) | à traiter avant tout gain |
| 7, `card-times` | `regressed` sur `game.frame_ms` | l'instrumentation coûte à l'image ; D le borne | les FPS instrumentés ne se comparent qu'entre eux ([14](14-soumission-anticipee.md), 14.7) ; W se lit avec D (tableau suivant) |
| 7, `card-times` | `equivalent` ou `inconclusive` sur `game.frame_ms` | à trois paires l'intervalle est large : `equivalent` dit que l'instrumentation coûte moins de 3 % ; `inconclusive` ne dit rien | trois manches de plus (18.6) avant de mesurer instrumenté des deux côtés |
| 7d | « Critical path » : `card idle` et W à `-` | les lignes du chemin critique manquent dans le journal de ce build (le niveau de journal se règle par `LARP_LOG`, à défaut `RUST_LOG` : `crates/larp-core/src/logging.rs`) | non mesuré ; à corriger avant la campagne suivante |
| 7, `card-times` | W et le chemin critique | où va le temps de l'image | tableau suivant |
| 8a | `gpu_debug` reste allumé dans `pkg-night-diag` | DRED note chaque draw et dispatch en entier : la passe tombe vers 4,7 ips, comme à la 17 | la capture se fait quand même ; ses ips le disent |
| 8b | la passe de capture traduit des programmes (`translated so far` avec `verified_misses` au-dessus de 0), dit une autre clé qu'à l'étape 6, ou ses lignes d'image montrent M > 0 | le `larp.exe` de capture ne partage pas la clé du cache du release, contre [lab/capture-niveau-a.md](lab/capture-niveau-a.md), « Le build de capture » | à rapporter ; les paquets écrits valent quand même, l'étalonnage de 8c est moins sûr |
| 8b | `keyed by the outputs`, rien traduit | un autre `larp.exe` du même traducteur démarre chaud sur le manifeste du release | le cache par sortie tient ce qu'il promet pour un changement d'exécutable sans changement de sortie |
| 8b | `dispatch package: written` pour une cible | le producteur corrigé écrit un paquet en jeu, pour la première fois ; précédé de `dispatched indirectly, a package started`, la voie indirecte marche ; pour un programme de pixels, la capture des draws | la base au rejeu (8c) dit s'il est fidèle |
| 8b | refus par conception, au bilan (`not made: N x <raison>`) ou à l'issue (`drawn, not packaged, <raison>`) : pipeline de mesh, masque de quad, cibles multiéchantillonnées, draw indirect, exécution indirecte de plusieurs enregistrements ou à compte lu par la carte, dispatch découpé, mémoire du titre par adresse, structures de rayons, vues choisies dans tout le tas | le programme est hors du domaine de la capture ([lab/capture-niveau-a.md](lab/capture-niveau-a.md), « Refus » ; [nuit/capture-graphique.md](nuit/capture-graphique.md), 3) | le consigner ; un programme de pixels refusé passe, en cas R1, à une A/B en jeu des commutateurs exacts (18.6) ; la raison la plus fréquente sur les cibles dit quelle extension du format écrire d'abord |
| 8b | refus d'un emplacement non noté ou qui ne tient plus la ressource notée, d'un tampon inconnu, d'une texture qui n'est pas la copie hôte, d'un état de texture inconnu | un trou du producteur, de la classe du refus de `f8425d3c03df62a0` à la 17 | défaut de la capture, à corriger dans `larp-gpu` avant la capture suivante ; la raison et son compte suffisent pour le chercher |
| 8b | copies au-delà de `LARP_RECORD_PACKAGE_MB` | le paquet dépasserait 2 048 Mo | une capture suivante avec une limite plus haute, si le disque le permet |
| 8b | appels `dropped before the hook` (issue « dropped, its bind failed ») | le bind a échoué avant l'accroche : la couche n'a pas lancé ces appels non plus | à examiner dans `larp-gpu`, côté bind |
| 8b | paquet commencé puis `lost` ou `pending` (« its list never ran », « its read-back could not be mapped », « its outputs not copied ») | les copies ont été posées, le paquet n'a pas été fini | défaut du producteur ; la raison au rapport |
| 8b | `never dispatched nor drawn` pour une cible | le programme n'a pas tourné pendant la passe, bien que `card-times` le place en tête : intermittent (`90f66a7ce8cd6085` paraissait dans 0 relevé sur 34 puis 30 sur 35 à la 17) ; pas un défaut de la capture | sa couverture `listed in N of M` le laissait prévoir ; une capture sur une scène où il tourne (18.6) |
| 8b | aucun paquet écrit | 8c et 8d n'ont rien à rejouer | le bilan dit pourquoi, cible par cible : c'est le résultat de la priorité 1 |
| 8b | ips de la passe de capture | ce que coûte la capture (en repli, le build de diagnostic sans DRED, jamais mesuré) | une indication d'une passe, contre les passes B de `card-times` ; pas une A/B |
| 8c | garde : paquet refusé | le build de la capture, `viper-lab` et `viper-probe` ne viennent pas du même commit | erreur de mise en place : vérifier les `BUILD-INFO.txt` de l'étape 0, ne rien conclure |
| 8c | `base` n'est pas `ok` : paquet « not judged » | la capture n'est pas fidèle pour ce programme (approximations connues : constantes lues sur 64 Kio, vue racine sans taille, profondeur à deux plans, facteur de mélange jamais posé ; état d'une texture ; nondéterminisme) | à rapporter d'abord ; un défaut de fidélité de la capture, pas du traducteur |
| 8c | jumeau A/A hors de ±2 % dans un processus | le plancher de bruit du rejeu dépasse δ ; aucune variante ne peut gagner | δ = 2 % était une hypothèse ([lab/autolab.md](lab/autolab.md)) : le relever |
| 8c | variante `LARP_SYNTH_RULES` en `output-mismatch` | constat d'exactitude réel : H1 ou une règle est fausse sur ce programme | arrêter la famille, chercher le contre-exemple |
| 8c | variante `LARP_FMA_FORM=exact` en `output-mismatch` | attendu partout où l'arrondi unique change un bit : la capture vient d'un build où FMad n'est pas fusionné | pas un défaut ; non chronométrée ; son coût se lit à l'étape 3 |
| 8c | variante `LARP_HALF_ROUND=add` en `output-mismatch` | les deux formes sont exactes : constat réel | à examiner avant tout gain |
| 8c | variante `LARP_SYNTH_RULES` `ok` et gagnante | la règle tient et paie sur un programme réel | l'une des trois conditions d'un défaut de la famille ([nuit/boucle-recherche.md](nuit/boucle-recherche.md), 5) ; la vérification en jeu complète (18.6) |
| 8c | coût de l'exactitude : B/A d'un texte de `--cost-of` | ce que coûte, sur ce programme, une forme plus exacte ou plus rapide (mesuré, jamais gagnant) | avec l'étape 3, dit si `fma-exact` ou la lecture fusionnée peut devenir un défaut |
| 8c | gagnant au rejeu | candidat pour ce programme | le contrôle court de 8e si le propriétaire l'accepte ; la vérification complète, au même commit que la capture (18.6) |
| 8d | `as-captured` `ok`, `fused` `output-mismatch` | les deux lectures de T3/C4 donnent des bits différents sur les entrées réelles de ce programme | la question de la génération de la console compte pour ce titre |
| 8d | les deux `ok` | même résultat sur cette capture | rien de tranché |
| 8e | passes B sans la ligne du programme, ou à un autre `digest` | `LARP_PROGRAM_OPTIONS` pas appliqué comme prévu, ou réglages du jeu différents de la capture | erreur de mise en place, pas un résultat |
| 8e | `improved` sur les ms de carte du programme, sans `regressed` sur `game.frame_ms` | à deux paires, un effet grand : le gain du rejeu se retrouve en jeu | la vérification complète (18.6), puis candidat au défaut pour ce programme |
| 8e | `inconclusive` | attendu à deux paires | ni confirmé ni réfuté ; la vérification complète en décide |
| 8e | `regressed`, ou remarque du propriétaire sur l'image | la variante coûte, ou change l'image | rejetée ; consigner |
| toute | retrait du périphérique | la carte ou le pilote a refusé quelque chose | arrêt (règle 8), rapport, décision du propriétaire |

**Ce que disent W et le chemin critique** (étape 7, 7d). C'est la règle de [14](14-soumission-anticipee.md), 14.7, chiffrée d'avance. Les grandeurs viennent de la section « all logs » de `cardtimes` sur les passes B de `card-times` : F l'image, B le travail de la file graphique (`card busy`), I son inactivité (`card idle`) et ses parties I_c, S le sommeil dans les attentes d'événement d'image, W le temps que l'image du titre attend la carte (attente tournante sur `Sleep(0)` et attentes de vols). F_A est l'image médiane sans instrumentation (côté A). D est le plus que l'instrumentation coûte à l'image (F_A fois la borne haute de l'intervalle à 95 % de B/A, moins F_A), compté tout entier du côté du CPU : sans instrumentation, le CPU va plus vite d'au plus D, et l'image peut attendre la carte d'au plus D de plus. Le seuil s vaut 3 % de F, le δ du jeu ([lab/resultats.md](lab/resultats.md)) : une cause dont la borne `F - min(I_c, W)` promet moins ne donne aucun gain qu'une A/B en jeu puisse confirmer. Les cas se lisent dans l'ordre ; le premier qui tient décide. Celui que la 17 tire de ses passes de référence (`cardtimes-ref`, `all/critical_path` de son JSON) est sur `97ade3e`, d'une seule passe admise : une indication, pas la décision.

| Cas | Lecture | Ce qu'elle veut dire | Suite de VIper |
|---|---|---|---|
| R1 | I < s, ou B ≥ 97 % de F_A | la carte travaille presque toute l'image, instrumentée ou non : **VIper est limité par la carte** | l'effort va à la **qualité de la traduction** : les programmes les plus lourds de 7d sont les cibles, capturées à l'étape 8, calcul et pixels ; les gagnants de l'autolab passent les premiers à la vérification en jeu complète (18.6) ; les formes que RGA trouve moindres (étape 3) passent au rejeu ; pour un programme de pixels que la capture refuse, une A/B en jeu des commutateurs exacts du traducteur (`LARP_LEGACY_MUL_PROOFS=1`, paquet à part, `LARP_CARD_TIMES` des deux côtés) à la campagne suivante. Les étapes de 14.5 ne rendront pas d'images |
| R2 | S ≥ s et S ≥ W | le fil qui soumet dort dans l'attente d'événement d'image plus qu'il n'attend la carte : la cadence (horloge d'images, plafond) tient l'image | aucune étape de 14.5 ne s'applique ; lire la cadence (`frame.rs`) avant tout effort de performance |
| R3 | W ≥ s et min(I_c, W) ≥ s pour `a submission sent and not begun, behind a wait for the copy queue` | l'image attend la carte, et la carte attend la file de copie | **chemins de soumission, côté files** : 14.5 étape 1, en commençant par le compteur 1.0 ; le tas mappé (`fed-upload`, reportée : la première série en jeu de la campagne suivante, 18.6) ; puis l'étape 5 |
| R4 | W ≥ s et min(I_c, W) ≥ s pour `a submission not yet sent` | l'image attend la carte pendant que la carte n'a rien : la couche se tient entre les deux (relais, valeur des fences, préparation sous le verrou) | **chemins de soumission, côté couche** : 14.5 étape 5 (lire `ms a frame landing` du relais et `ms from the title's signal to the value` des fences), puis l'étape 2 si P (`preparing`) en est une part notable |
| R5 | W ≥ s, sans R3 ni R4 | l'image attend la carte, mais aucune cause seule ne promet un gain mesurable | rien ne se construit sur cette mesure ; les A/B du runtime et les gagnants de l'autolab jugent par leur effet direct |
| R6 | W + D < s | l'image n'attend pas la carte, même en rendant au CPU tout ce que coûte l'instrumentation : l'inactivité de la carte est du mou, **VIper est limité par le CPU** | l'effort va aux **chemins CPU** : 14.5 étape 4 (traduction différée sur des workers) si l'histogramme montre la première soumission tard et la plupart des draws avant, étape 2 (préparation hors de la soumission) si P pèse ; la qualité de la traduction ne rend pas d'images ici (un gain de l'autolab reste un gain de carte) ; les verdicts de `heap-pass` et `tex-ahead`, reportées (18.6), se liront dans ce sens |
| R7 | W < s ≤ W + D | sous instrumentation l'image n'attend pas la carte, mais le coût de l'instrumentation pourrait cacher une attente | comme R6, provisoire : une série `card-times` plus longue, qui resserre D, avant de construire de ce côté |
| — | `settles for lists in the air` au-dessus de 0 | des listes attendent la limite `LARP_LATE_MOST` | A/B `LARP_LATE_MOST = 512` à la campagne suivante ([14](14-soumission-anticipee.md), 14.7, 3) |
| — | une ligne qu'un cas demande montre `-` | la grandeur n'est pas dans le journal | « non mesuré » ; ne pas décider |

Les nombres de cette campagne sont de deux sortes, toujours séparées dans le rapport : **mesurés** (résultats des tests sur la carte, temps de jeu, chemin critique et W, coût de l'instrumentation, bilans et issues de la capture, verdicts et B/A du rejeu, coûts de l'exactitude, verdicts du contrôle court, lignes du manifeste) et **estimés** (le gain en millisecondes de carte par image d'`autolab run`). Les bornes du chemin critique (`F - I_c`, `F - min(I_c, W)`) sont des bornes hautes de gain, pas des prédictions. Les comptes de RGA, de `translate`, du catalogue et de `synth applies` sont des comptes statiques : ni mesurés en temps, ni des accélérations.

## 18.4 Commandes composées ou adaptées

Chaque commande du texte vient de [nuit/cache.md](nuit/cache.md), [nuit/upstream-runtime.md](nuit/upstream-runtime.md), [nuit/upstream-traducteur.md](nuit/upstream-traducteur.md), [nuit/corrections-traducteur.md](nuit/corrections-traducteur.md), [nuit/synth-integration.md](nuit/synth-integration.md), [lab/capture-niveau-a.md](lab/capture-niveau-a.md), [nuit/capture-graphique.md](nuit/capture-graphique.md), [lab/autolab.md](lab/autolab.md), `apps/viper-lab/README.md`, `scripts/bench/README.md` ou des textes de [16](16-campagne-laboratoire.md) et [17](17-campagne-autolab.md). Celles-ci y ont été composées ou adaptées :

1. **`--locked`** ajouté à chaque commande `cargo` que les documents de la nuit écrivent sans (règle 4).
2. **Les commandes des tests GPU** de la FMA exacte, de la retenue de `v_mad_u64_u32` et des constantes 64 bits : les documents nomment les tests, pas la commande ; elle reprend la forme de celle du test f16 ([nuit/upstream-traducteur.md](nuit/upstream-traducteur.md), 2.3). La boucle, un processus et un journal par test, est composée.
3. **L'adaptateur des tests GPU** : la jambe matérielle prend l'adaptateur par défaut (`D3D12CreateDevice` sans adaptateur, `crates/larp-shader/src/emit/buffer_tests.rs`) ; c'est lu dans le code, aucun document ne le dit. L'étiquette « default adapter, not established as the RX 6700 XT » est composée.
4. **Le retrait du périphérique pendant un test `cargo`** (règle 8, dernière phrase) : composé ; la règle 8 de la 17 ne parlait que des parties et de `viper-probe`.
5. **L'inventaire du dossier de travail** (0d), par `Test-Path`, des comptes et la taille de `pkg-lab` : composé.
6. **Le paquet `pkg-night`** : la copie de la 17, étape 1a, et le contrôle de réemploi de la 16, étape 0d, avec un autre dossier. Sa base est une copie du paquet chaud de la 17, `pkg-lab`, plutôt que `PKG` : composé, d'après le nom des blobs de pipelines (le code traduit, `crates/larp-gpu/src/pipeline/blobs.rs`) et l'hypothèse de [nuit/cache.md](nuit/cache.md) (« Les blobs de pipelines, indexés par les octets DXIL, restent valides »).
7. **La ligne `--mnemonics`** de l'étape 2a : la forme vient d'`apps/viper-lab/README.md` ; la liste des mnémoniques est composée d'après [nuit/references-isa.md](nuit/references-isa.md) 6.1 et [nuit/catalogue.md](nuit/catalogue.md) 12.4.
8. **L'ensemble chaud de l'étape 3** : la première ligne de la 16, étape 5c ; la copie dans `hot-dump` suit sa 5d ; la copie des `.dxil` à côté des `.cdxil`, pour la ligne de concordance de `base`, est composée.
9. **Les stratégies de l'étape 3** : la commande de [nuit/synth-integration.md](nuit/synth-integration.md), 11, étape 3, à laquelle s'ajoutent les stratégies intégrées `fma-exact` et `legacy-fma-fused` ; dossiers sous `$W\night\rga`. Le fichier de stratégies est écrit par un tableau et non par la chaîne `@" ... "@` du document, dont la fin doit être en début de ligne, ce que l'indentation du texte pour l'agent casserait.
10. **Le modèle d'hôte** de l'étape 3 pris dans le journal de préchauffage de la 17 : composé, d'après les conventions de la 16.
11. **Le préchauffage de l'étape 4 comme adoption du manifeste** : [nuit/cache.md](nuit/cache.md) demande un démarrage puis l'outil ; ce démarrage est ici le préchauffage complet, puisque la première partie de ce build retraduit tout, fait au menu (point 26). `LARP_SHADER_SAVE` seulement si le dump manque ; il écrit chaque shader à sa traduction (`crates/larp-gpu/src/pipeline.rs`), donc aussi au menu.
12. **Le démarrage de contrôle** (étape 6) se fait au menu, que [nuit/cache.md](nuit/cache.md) admet (« Une fois le menu atteint, ou après la partie ») ; les quatre `Select-String` portent sur une copie du journal ; la comparaison des `held_ms` des étapes 4 et 6 est composée.
13. **La série `card-times`** (étape 7) : la forme des commandes de [nuit/upstream-runtime.md](nuit/upstream-runtime.md), 7, avec `-Package $W\pkg-night` au lieu de `C:\viper-release`, son propre `-OutDir`, `-Seed` tiré et la passe `-WhatIf` de la 16, étape 6a ; l'importation et la comparaison de la 16, étape 6c, à côté de `Summarize-Bench.ps1`.
14. **Non repris de [nuit/upstream-runtime.md](nuit/upstream-runtime.md), 7** : les A/B du runtime, `fed-upload` comprise, et les manches dans un paquet `diagnostics` (temps de la passe du tas, compte « made ahead », ligne mémoire), reportés (18.6) ; `LARP_PIPELINE_SPREAD`, dont le protocole déplace le cache de shaders du pilote, un changement du système que les règles interdisent.
15. **L'autolab de l'étape 8c** : la commande de la 17, étape 3b, sur les paquets de cette campagne (`$W\night\captures`), avec le `cardtimes.json` de la passe de capture, `--out $W\night\autolab` et `--package $W\pkg-night` ; sans la passe préalable d'`autolab variants` de la 17, étape 3a, qui doublerait les 2 688 traductions par paquet (nombre lu dans les tests de `viper-lab`). `--cost-of LARP_FMA_FORM=exact --cost-of LARP_LEGACY_FMA=fused` vient de [lab/autolab.md](lab/autolab.md), « Le coût de l'exactitude ».
16. **`--cost-of LARP_FAST_LEGACY_MUL=guarded`** à l'étape 8c : composé ; l'option prend tout réglage du traducteur (`apps/viper-lab/src/autolab/run.rs`, `change`), chronomètre la variante même si sa sortie diffère et ne la fait jamais gagner.
17. **Le relevé des variantes `LARP_AMD_WIDEN`, `LARP_LEGACY_MUL_PROOFS` et `LARP_WAVE_FLOW`** à l'étape 8c : composé, pour que les A/B en jeu de la 15 qu'elles remplacent aient leur réponse, programme par programme, dans le rapport.
18. **Le rejeu de la lecture fusionnée** (8d) : la syntaxe de la 16, étape 4d, avec `LARP_LEGACY_FMA=fused` ; composé, parce que l'autolab ne fait jamais varier ce commutateur.
19. **Les phrases ajoutées aux règles de la 17** : à la règle 2, ce qui reste sur la machine (manifeste, `translation-host.txt`, `opcodes.json`) ; à la règle 6, `larp-release`, `larp-capture` et `larp-diag`, et rien à installer ; à la règle 8, les tests `cargo` ; à la règle 10, les étapes 1, 8c et 8d ; à la règle 11, les comptes statiques.

Repris de la campagne 15 (18.5) :

20. **La série `card-times`** (étape 7) : les étapes 1 et 2 de la 15 en une série, A sans instrumentation, B avec `LARP_CARD_TIMES = 1`, comme elle les écrivait, à trois manches comme elle mais dans un ordre tiré d'une graine, et non aux six de `scripts/bench/README.md` : le temps du propriétaire ; la puissance plus basse est dite à chaque nombre. Son contrôle de journal, `'(LARP_CARD_TIMES)'`, vient du code : seules les lignes de l'instrumentation portent ce mot (`cardzones.rs`, `framewaits.rs`, `report_line` de `host.rs`).
21. **La commande `cardtimes` de 7b et 7d** : celle de la 15, étape 2, sur les passes B admises de `card-times`, avec `--top 30`, lancée dès la sixième passe pour choisir les cibles de 8b ; la liste des relevés reprend la 15, étape 2, avec les sections de la file de copie, des envois en avance, du relais et des fences, que la règle de 18.3 lit. Le premier relevé du chemin critique que faisait l'étape 6 n'est plus fait : au menu, `cardtimes` ne garde aucun rapport (moins de 2 000 draws par image).
22. **La règle R1 à R7** : composée d'après [14](14-soumission-anticipee.md), 14.7 (W proche de 0, de l'ordre de l'attente de copie, sommeil grand), la table des bornes de `cardtimes` (`F - min(I_c, W)`) et le δ du jeu ([lab/resultats.md](lab/resultats.md)), pris comme seuil s. D, tiré de l'intervalle de B/A de `results compare`, et la comparaison de `card busy` à F_A sont composés. À trois paires, D est grand : R7 l'emporte plus souvent sur R6.
23. **Les lectures ajoutées au texte** : [14](14-soumission-anticipee.md), 14.3 et 14.7, et le texte de la 15 « pour référence seulement », dont aucune commande ne se lance ; la phrase d'ouverture qui dit la reprise.
24. **Le recensement des bits MODE** (2e) : la commande de [nuit/corrections-traducteur.md](nuit/corrections-traducteur.md), 11. Le build épinglé a `--mode-bits` (fusion de `viper/mode-bits`, `96309277`, avant l'épinglage) ; le contrôle par `--help`, composé, reste comme garde. Elle compte, par étage, les programmes selon les bits FLOAT_MODE, IEEE_MODE et DX10_CLAMP que lit le décodeur, le mot +0x44 de l'enregistrement tel qu'il est stocké, les emplacements où un RSRC1 entier pourrait se trouver et les programmes qui écrivent MODE dans leur code.

La capture et le temps du propriétaire :

25. **Le `larp.exe` de capture** (0b, 0e, 8b) : l'artefact `larp-capture` de la CI ou `cargo build --locked --release -p larp --features capture`, et l'échange de [lab/capture-niveau-a.md](lab/capture-niveau-a.md), « Ce que le Codex du propriétaire lance sur le PC », 1 (le release gardé en `larp-release.exe`, remis « pour mesurer de nouveau »). Composé : l'ordre des trois constructions locales, chacune mise de côté avant la suivante ; l'échange limité à la seule passe de capture, les passes de mesure faisant tourner le release ; le contrôle par les empreintes SHA-256 et le `larpSha256` de `run.json`. Le coût de la capture compilée mais inactive n'est établi que par construction (« Le build de capture », « Coût hors usage ») ; aucune passe de mesure ne le porte.
26. **Le démarrage au menu** (CONVENTIONS ; étapes 4, 6, 8a et 8e) : composé, d'après `LARP_PIPELINE_HOLD` ([../environment-variables.md](../environment-variables.md) : le jeu tenu à son menu pour chaque pipeline de la liste des parties précédentes), le commentaire de `crates/larp-gpu/src/pipeline/created.rs` (les pipelines listés sont faits pendant que le menu s'affiche), les lignes de `crates/larp-gpu/src/pipeline/make.rs` (« every queued one is made, the title gets its input », `made`, `held_ms`) et la fermeture de `Run-Bench.ps1` (`Stop-Game`). Il remplace les préchauffages joués de la 17 (1a, 2a) ; son repli est une partie jouée de `ROUTE`.
27. **Ce qui ne raccourcit pas un préchauffage**, vérifié dans le code et les documents : `larp.exe shader-manifest` traduit le corpus mais n'écrit que le manifeste (le préchauffage par l'outil, [nuit/cache.md](nuit/cache.md), « Étape 2 : conception », 2, n'est pas écrit) ; `viper-lab translate` écrit des dossiers de DXIL, pas des entrées du cache ; un manifeste ne sert que le build qui l'a fait (`sources`, `cache_source`, `diagnostics` et la signature, « Le jeu »), et le réemploi ne reprend que les entrées de ce build même : ni les caches de la 17 ni, pour un build de diagnostic, celui du paquet release. Ce qui le raccourcit : les blobs de pipelines d'une copie de `pkg-lab` ou `pkg-diag` (point 6), et le fait de ne plus le jouer.
28. **Le repli de diagnostic** (8a) : `larp-diag` et sa construction viennent de la 17, étape 0b ; le paquet, de sa 2a, sur une copie de `pkg-diag` ; DRED éteint selon [lab/capture-niveau-a.md](lab/capture-niveau-a.md) (« DRED » et l'étape 3 de « Ce que le Codex du propriétaire lance ») ; la lecture de `gpu_debug` dans `options.ini` est composée ; « GPU crash data » est le nom de l'option du lanceur (`.github/ISSUE_TEMPLATE/bug_report.yml`), qui pose `LARP_D3D12_DRED=1` (`CHANGELOG.md`, 2026.12.05-amd-3 ; le diagnostic de la 17).
29. **Les cibles de 8b** : [lab/capture-niveau-a.md](lab/capture-niveau-a.md), étape 2, et [nuit/capture-graphique.md](nuit/capture-graphique.md), 5.2, lus dans la clé `coverage` du `cardtimes.json` (`listed`, `reports`, `ms_per_frame`, `ms_per_frame_at_most` : `apps/viper-lab/src/cardtimes.rs`), triée par `ms_per_frame` comme le tableau « program over all reports » ; cinq programmes de calcul et au plus cinq de pixels (le document dit trois ou quatre de pixels). Le repli sur les deux journaux de référence de la 17, relus par le `cardtimes` de ce commit, est composé : la clé d'un programme est le hachage du programme console, le même d'un build à l'autre.
30. **La passe de capture** (8b) : les variables de [lab/capture-niveau-a.md](lab/capture-niveau-a.md), étape 3, et de la 17, étape 2b, avec `$W\night\captures` ; lancée par `Run-Bench.ps1 -Sides B -Runs 1` au lieu de `.\series-s.cmd`, composé : le script lance le jeu et le ferme 180 s après le monde, les « environ 3 minutes dans le monde » des documents ; `LARP_RECORD` construit depuis les cibles, composé ; `Remove-Item Env:LARP_D3D12_DRED` seulement en repli, comme le document le réserve au build `diag`. Les motifs des lignes lues viennent du code : l'avertissement DRED et les lignes `written` et `not written` (`crates/larp-gpu/src/passrec/package.rs`), les issues et le bilan (`crates/larp-gpu/src/passrec/package/outcomes.rs`). Les lignes du cache relues dans la passe de capture (le démarrage d'un autre `larp.exe` du même traducteur) et ses ips comme coût de la capture : composé.
31. **Le contrôle court de 8e** : les trois commandes d'[lab/autolab.md](lab/autolab.md), « La chaîne pas à pas », 5, la chauffe du côté B remplacée par un démarrage au menu aux variables du côté B, et `-Runs 2` au lieu de `-Runs 8` ; les contrôles et le relevé de la 17, étape 4. Composé pour le temps du propriétaire ; la vérification telle qu'autolab.md l'écrit est reportée (18.6).
32. **Les deux sessions et leur script** (18.1) : composés. La passe de capture vient en dernier dans la session 1, parce que ses cibles viennent des passes B de cette même session, sur le build qu'elle capture.
33. **La boucle de recherche (`viper-lab research run`) n'est pas lancée.** [nuit/boucle-recherche.md](nuit/boucle-recherche.md) ne donne qu'une commande `sh` ; sa voie Windows (l'arbre de processus tué par `taskkill /T /F`) n'a jamais tourné ; ses actions demandent z3, que la règle 6 interdit d'installer ; elle lance `cargo test` sans `--locked` (`apps/viper-lab/src/research/execute.rs`, contre la règle 4) ; son `--state` par défaut écrit dans `docs/viper/nuit/research` du dépôt, et `--install` dans le registre et le corpus (règle 4). Reportée (18.6).

## 18.5 Ce que devient la campagne 15

Vérifié à `35375451`, la fusion de la capture en release, que le commit épinglé contient : chaque commutateur de la 15 existe encore. Les commutateurs du traducteur sont dans `larp_shader::SWITCHES` et, sauf le mode gardé, parmi les valeurs exactes de l'espace de l'autolab (`apps/viper-lab/src/tune/space.rs`) ; ceux du runtime sont dans `crates/larp-gpu/src/perf_flags.rs`. La section « Critical path » de `viper-lab cardtimes` et les lignes qu'elle lit (`cardzones.rs`, `framewaits.rs`, `host.rs`) sont les mêmes qu'à `97ade3e`, le build de la 17, dans un build sans diagnostics : depuis `97ade3e`, `cardzones.rs` ne liste de plus que les programmes surveillés, dans un build `capture` ou `diagnostics` seulement, et `cardtimes` ajoute le classement par coût sur tous les relevés sans rien retirer.

| Mesure de la 15 | Sort | Pourquoi | Dans la 18 |
|---|---|---|---|
| Étape 2 : chemin critique et W à cache chaud | **reprise, essentielle** | décide entre la qualité de la traduction et les chemins de soumission et du CPU ([08](08-feuille-de-route.md), 8.2 ; [14](14-soumission-anticipee.md), 14.7) ; la 11 mesurait pendant la compilation des pipelines, la 17 n'a qu'une passe admise sur un autre build | côté B de `card-times`, trois passes ; 7d |
| Étape 1 : référence sans instrumentation | **reprise** | l'instrumentation coûte du CPU (horodatages et leurs relectures, comptes à chaque draw) : des FPS instrumentés ne se comparent qu'entre eux, et un W instrumenté peut sous-estimer l'attente de la carte | côté A de `card-times`, apparié, trois passes |
| Étapes 1 et 2 ensemble : coût de l'instrumentation | **reprise, à faible puissance** | c'est D, sans lequel un W petit ne dit pas « limité par le CPU » | `card-times`, 7c, trois paires ; trois de plus reportées (18.6) |
| Temps de carte par programme | **en partie couverts par la 17** | la 17 les a à cache chaud sur `97ade3e` (deux passes, une admise) ; les corrections par défaut de la nuit changent des programmes chauds | côté B de `card-times`, trois passes, et la passe de capture |
| 3.1 `LARP_AMD_WIDEN=off` | **remplacée par le rejeu** | commutateur exact, levier par programme de l'autolab ; il ne touche que des programmes de calcul, que la capture prend ; en jeu il demandait un paquet préchauffé à part et douze passes pour un programme qui pèse quelques pour cent de l'image, sous ce que l'image mesure | étape 8, si `39f0e9aeb156a61c` est parmi les cibles de 8b et son paquet écrit ; sinon non mesuré ici |
| 3.2 `LARP_FED_GPU_UPLOAD=1` (opt-in) | **demande le jeu ; reportée** | chemin de soumission, pas une traduction : aucun rejeu d'un dispatch ne le voit ; il ne vaut des passes que si l'image attend la file de copie | 18.6, en cas R3 et avec `gpu_upload_heaps=true` |
| 3.3 `LARP_LEGACY_MUL_PROOFS=1` | **remplacée par le rejeu, calcul et pixels** | levier exact de l'autolab ; la capture prend maintenant les draws (`viper.draw/1`) : un programme de pixels capturé se rejoue comme un dispatch ; seuls ceux que la capture refuse demandent une A/B en jeu, qui ne vaut que si la carte limite | étape 8 ; pixels refusés : 18.6, en cas R1 |
| 3.4 `LARP_FAST_LEGACY_MUL=guarded` | **retirée du jeu** | inexact, jamais en défaut ([03](03-traducteur.md), 3.5 D) : l'A/B en jeu demandait un paquet préchauffé et l'œil du propriétaire pour un mode qui reste opt-in | son coût au rejeu, sans le propriétaire : `--cost-of` à l'étape 8c |
| 3.5 `LARP_WAVE_FLOW=proven` | **remplacée par le rejeu** | levier exact de l'autolab (sous un théorème non prouvé), programmes de calcul seulement ; la carte compile la variante au rejeu, ce qui remplace la porte RGA de la 15 | étape 8 |
| 14.7, 3 et 4 : `LARP_LATE_MOST=512`, `LARP_SPARSE_IDLE_MS=30000` | **laissées** | la première ne vaut que si `settles for lists in the air` n'est pas 0, ce que `card-times` dit ; la seconde se juge sur la mémoire de carte, qu'un build release ne montre pas | la première, par la règle de 18.3 et 18.6 |
| Points de contrôle visuels | **remplacés en partie** | les variantes inexactes ou jamais exécutées du traducteur ne passent plus en jeu ; le rejeu juge leurs bits | la question au propriétaire après la première passe de `card-times` et après 8e |
| Étapes 4 et 5, hors ligne | **hors de ce repli** | sans le propriétaire ; le modèle d'hôte, l'ensemble chaud et ses signatures racine sont à la 16 (5b et 5c), reportée (18.6) ; la 18 passe RGA sur l'ensemble chaud (étape 3) ; le recensement du bitcode, la calibration du modèle de divergence et l'ordre des opérandes N2 ne sont repris nulle part | — |

## 18.6 Reporté

Ce que cette campagne ne fait pas, pour tenir dans environ une heure de jeu, et ce que chaque morceau demande. Durées **estimées** (une passe, environ 5 minutes). Une série en jeu tourne sur un paquet chaud au commit de sa campagne, préchauffé au menu sans le propriétaire (CONVENTIONS de 18.2).

| Quoi | Ce qu'il demande | Temps du propriétaire |
|---|---|---|
| `card-times` portée à six manches | trois manches de plus sur le même paquet (`-Label card-times-2`, même graine) : le coût de l'instrumentation à la puissance du protocole, D resserré, un cas R7 tranché | 6 passes, environ 30 min |
| Vérification en jeu complète d'un gagnant du rejeu | les trois commandes de la dernière section d'`autolab.md`, telles quelles (chauffe du côté B, 8 manches, `autolab verify`), au commit de la capture ; puis une seconde série avant tout défaut ([17](17-campagne-autolab.md), 17.3) | 17 passes, environ 1 h 25 ; 16 si la chauffe se fait au menu |
| `heap-pass` (`LARP_OPT_HEAP_PASS=1`) | 8 manches sur `pkg-night` ; `on=true` dans chaque passe B (`crates/larp-gpu/src/perf_flags.rs`) ; le temps de la passe dans un build `diagnostics` avant un défaut ([nuit/upstream-runtime.md](nuit/upstream-runtime.md), 7) | 16 passes, environ 1 h 20 |
| `tex-ahead` (`LARP_TEX_AHEAD=1`) | de même ; un trajet avec des visées à la lunette ou des zooms ; une manche `diagnostics` pour le compte « made ahead » | 16 passes, environ 1 h 20 |
| `alias-share` (`LARP_ALIAS_SHARE=1`) | de même ; la ligne mémoire d'un build `diagnostics` | 16 passes, environ 1 h 20 |
| `fed-upload` (`LARP_FED_GPU_UPLOAD=1`) | seulement en cas R3 (7d) et avec `gpu_upload_heaps=true` (étape 4) ; `LARP_CARD_TIMES` des deux côtés ; 6 manches ; ses contrôles de journal viennent du code (`host.rs`, la ligne `host submission paths` ; `heapfeed.rs`, « written by the CPU where the shaders read it ») | 12 passes, environ 1 h |
| `LARP_LATE_MOST=512` | seulement si `settles for lists in the air` est au-dessus de 0 (7d) ([14](14-soumission-anticipee.md), 14.7, 3) | 16 passes, environ 1 h 20 |
| A/B en jeu des commutateurs exacts sur un programme de pixels que la capture refuse | en cas R1 ; `LARP_LEGACY_MUL_PROOFS=1`, paquet à part préchauffé au menu, `LARP_CARD_TIMES` des deux côtés | 16 passes, environ 1 h 20 |
| Capture des cibles que 8b n'a pas vues tourner | une passe sur une scène où elles tournent | 1 passe |
| Un démarrage après un changement du traducteur qui modifie la sortie de quelques programmes | le build suivant : l'étape 5 dit `changed`, le démarrage ne retraduit que ceux-là (`verified_misses` au plus `changed` plus `new`, [nuit/cache.md](nuit/cache.md), « Procédure Codex », 3) ; cette campagne ne vérifie que le cas sans changement | aucun, au menu |
| La boucle de recherche | une commande pour Windows, z3 permis par le propriétaire, `--locked` dans ses `cargo test`, `--state` et `--work` hors du dépôt (18.4, point 33) | aucun |
| Campagne 16, étape 1 : laboratoire GPU (`viper-probe experiment`, L0 à L5 et L8, L1 en mode stable) | jeu fermé, la carte seule, 4 h | aucun |
| Campagne 16, étape 2 : microbenchmarks CPU (étalonnage A/A, bancs du traducteur et des samplers, correctif `9f7cd57`) | jeu fermé, 3 h | aucun |
| Campagne 16, étape 3 : mesure à blanc du niveau C (`LARP_TRACE_DRYRUN`) | une partie | 45 min au plus |
| Campagne 16, étape 4 : capture et rejeu de niveau A | remplacée par l'étape 8 de cette campagne | — |
| Campagne 16, étape 5 : hors ligne (modèle d'hôte, ensemble chaud et signatures racine, `tune` à L1 et L2) ; sa 5a, les constantes legacy, est faite à l'étape 2d | jeu fermé, 4 h ; le modèle d'hôte (5b) dit aussi comment lire la ligne de concordance de `base` à l'étape 3 | aucun |
| Campagne 16, étape 6 : A/B en jeu des samplers (`LARP_OPT_SAMPLER_STANDS=1`) | 8 manches sur un paquet chaud | 16 passes, environ 1 h 20 |

Les étapes 1, 2 et 5 de la 16 ne demandent pas le propriétaire : une phase sans surveillance d'une campagne suivante peut les prendre, avec les commandes de la 16 portées au commit de cette campagne.
