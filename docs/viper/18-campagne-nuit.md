# 18. Campagne de la nuit : valider sur la carte ce que la nuit du 10 décembre a écrit

Ce document prépare la campagne qui fait tourner sur le PC du propriétaire (Windows, RX 6700 XT, Ryzen 5 5600G, jeu installé) le travail de la nuit autonome du 10 décembre, conduite comme les précédentes par son agent de code. Même structure que [16-campagne-laboratoire.md](16-campagne-laboratoire.md) et [17-campagne-autolab.md](17-campagne-autolab.md) : ce que le propriétaire règle lui-même ; le texte à donner à l'agent, en anglais, dans un seul bloc ; les décisions que chaque issue alimente ; les commandes qui ne viennent pas telles quelles des documents. Le rapport de la nuit est [nuit/README.md](nuit/README.md).

**La campagne 15 est retirée et reprise ici.** [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md) n'a jamais tourné et ne sera pas lancée. Sa mesure centrale, W (le temps que l'image du titre attend la carte) et le chemin critique à cache chaud, décide si l'effort suivant va à la qualité de la traduction ou aux chemins de soumission et du CPU ([14](14-soumission-anticipee.md), 14.7). Aucune campagne ne l'a encore donnée avec sa dispersion d'une passe à l'autre et le coût de l'instrumentation : la [11](11-campagne-de-mesure.md) mesurait pendant la compilation des pipelines ; la 17 a une passe de référence admise, instrumentée, sur `97ade3e` (25 ips et 40 ms par image en médiane). Elle passe dans les parties de cette campagne avec une seule série de plus : la partie de contrôle de l'étape 6 tourne instrumentée (un premier relevé, sans passe de plus) ; la série `card-times` de l'étape 7 (six manches, A sans instrumentation, B avec) donne la référence sans instrumentation, W et le chemin critique sur six passes, et ce que coûte l'instrumentation ; la série `fed-upload` (le tas mappé) ne se joue que si ce chemin critique désigne la file de copie. Les A/B en jeu des commutateurs du traducteur de la 15 passent au rejeu par programme de l'autolab (étape 8). Ce que devient chaque mesure de la 15 : 18.5 ; ce que décident W et le chemin critique : 18.3.

**Pourquoi cette campagne.** La nuit a écrit et testé sur le Mac, puis en CI sur WARP : des corrections du traducteur actives par défaut (OMOD, modificateurs des déplacements, produit legacy par une constante dénormale, décodeur, constantes en ligne des opérandes 64 bits), des formes nouvelles derrière un commutateur éteint (FMA exacte, lecture GFX10.3 fusionnée, règles synthétisées, arrondi f16 en une addition, retenue de `v_mad_u64_u32` sur les dwords), une clé de cache corrigée avec un manifeste de traduction, et trois commutateurs du runtime repris de l'amont. Rien de tout cela n'a tourné sur la carte. Les tests GPU ajoutés ont une jambe matérielle que seule cette carte peut faire passer : c'est elle qui dit si le pilote AMD suit le texte de D3D11 pour les champs de bits (hypothèse H1, dont dépendent quatre des sept règles), s'il garde l'IEEE des opérations f64 de la FMA exacte, et s'il a sur gfx1031 le défaut de retenue que l'amont a mesuré sur RDNA 3. La campagne mesure aussi ce que le Mac ne peut pas compter : l'usage réel des instructions du titre, les sites des règles, l'ISA du pilote sous chaque famille, le manifeste sur le vrai corpus, trois A/B en jeu, et, reprise de la 15, la part de l'image où le titre attend la carte.

**Code mesuré : `viper/night` au commit `51ad095` (`51ad095bd5a9d3218a54c4f5ba55ba5f5b1c8dfe`), CI verte en entier (exécution archived : Windows, diag, Linux, tests WARP compris).** Le build du jeu, `viper-lab`, `viper-probe` et les tests viennent de ce commit. La CI ne se déclenche d'elle-même que sur `dev` ; pour `viper/night`, il faut un passage lancé à la main sur ce commit, qui produit `larp-release`. **Si le passage de CI du commit n'est pas vert, l'agent s'arrête et le signale.**

**Ordre avec les campagnes 16 et 17.** La 17 (en cours) et la 16 mesurent `97ade3e` : rien de la nuit n'y est. La 18 se lance après elles, dans le même dossier de travail, dont elle réutilise le dump (`dump`), les temps de carte de référence (`cardtimes-ref`), les paquets capturés (`captures`) et le `cardtimes.json` de leur partie (`cardtimes-capture`), et le journal de préchauffage (`logs\warmup.log`, pour le modèle d'hôte). Elle a son propre paquet, `pkg-night`, et ne touche ni `pkg-lab` ni `pkg-diag`. Ce qui manque dans le dossier est relevé à l'étape 0 ; l'étape qui en dépend n'est pas lancée, ou attend que l'étape 4 l'ait produit.

**Ce qui n'a jamais tourné.** Sur la carte : la jambe matérielle des tests GPU de la nuit, `larp.exe shader-manifest`, un cache sous clé par sortie, `LARP_OPT_HEAP_PASS`, `LARP_TEX_AHEAD`, `LARP_ALIAS_SHARE` et `LARP_FED_GPU_UPLOAD` dans une partie, les corrections par défaut de la nuit dans le jeu. Sur les données du titre : `viper-lab verify catalog`, `synth applies`, l'autolab avec `LARP_SYNTH_RULES`, `LARP_FMA_FORM=exact` et `LARP_HALF_ROUND=add`. La première exécution de chaque outil est un test : une erreur d'outil est un résultat à consigner.

| Étape | Ce qu'elle valide | Propriétaire | Budget (estimé) |
|---|---|---|---|
| 0. Environnement, CI, paquet, outils | la CI du commit, l'inventaire du dossier, le paquet `pkg-night` | non | 1 h |
| 1. Tests Windows et GPU | H1, FMA exacte, retenue de `v_mad_u64_u32`, arrondis f16, constantes 64 bits sur l'adaptateur matériel ; tests des fences | non, jeu fermé | 1 h 30 |
| 2. Comptes sur le dump | recensement par programme, catalogue pondéré par l'usage et le temps de carte, sites des règles, constantes legacy, bits MODE des programmes | non | 1 h |
| 3. RGA sur l'ensemble chaud | ISA du pilote sous chaque famille synthétisée, sous `fma-exact` et `legacy-fma-fused` | non | 2 h 30 |
| 4. Préchauffage du build de la nuit | la retraduction unique ; l'adoption du manifeste | oui | durée du préchauffage, puis 15 min |
| 5. Manifeste de traduction | `larp shader-manifest` sur le vrai corpus | non | 30 min |
| 6. Démarrage de contrôle | une partie qui ne traduit rien ; instrumentée, le premier chemin critique du build | oui | 20 min |
| 7. Séries en jeu | `card-times` : référence sans instrumentation, W et chemin critique, coût de l'instrumentation, six manches ; A/B du runtime `LARP_OPT_HEAP_PASS`, `LARP_TEX_AHEAD`, `LARP_ALIAS_SHARE`, huit manches chacun ; `fed-upload` (`LARP_FED_GPU_UPLOAD`), six manches, seulement si le chemin critique désigne la file de copie | oui | 1 h 30 pour `card-times` et pour `fed-upload`, 2 h par A/B du runtime |
| 8. Autolab sur les paquets de la 17 | les leviers nouveaux au rejeu ; la lecture fusionnée sur des programmes réels ; les commutateurs du traducteur que la 15 jouait en jeu | non, jeu fermé | 4 h |
| 9. Rapport | | non | 30 min |

**Temps du propriétaire (estimé).** Une passe, chargement plus 180 s dans le monde, prend environ 5 minutes (18.1). Avant la reprise de la 15 : le préchauffage (aussi long qu'un démarrage à froid ; 39 minutes mesurées par d'autres pour une retraduction complète sur cette carte, [11](11-campagne-de-mesure.md), 11.1), la partie de contrôle (20 min) et 16 passes par A/B du runtime, soit environ 5 h avec les trois A/B. Après : `card-times` ajoute 12 passes, environ 1 h, soit environ 6 h ; si le chemin critique désigne la file de copie, `fed-upload` ajoute 12 passes, environ 1 h, soit environ 7 h au plus. L'instrumentation de l'étape 6 ne coûte aucune passe. Lancée à part au protocole d'aujourd'hui (six manches par comparaison), la 15 aurait demandé quatre à cinq préchauffages, un paquet par variante du traducteur, et 72 passes : environ 9 h.

## 18.1 Ce que le propriétaire règle lui-même

| Quoi | Pourquoi | Ce qu'il donne à l'agent |
|---|---|---|
| Le paquet installé et les fichiers du jeu | mêmes rôles qu'en [17](17-campagne-autolab.md) | `PKG`, `GAME` |
| **Le dossier de travail des campagnes 17 et 16**, avec quelques Go libres de plus pour une troisième copie du paquet (estimé) | dump, temps de carte, captures et modèle d'hôte y sont déjà | `WORK` |
| Radeon GPU Analyzer et le `amdxc64.dll` du pilote, tels que la campagne 16 les a pris. **Rien n'est téléchargé dans cette campagne** : sans RGA installé, l'étape 3 est sautée | étape 3 | `RGA` ou « not installed », `AMDXC` ou « unknown » |
| L'état du GPU intégré du 5600G, lu par lui. Il compte plus qu'avant : les tests GPU prennent l'adaptateur matériel **par défaut** du système et n'impriment pas son nom ; GPU intégré actif, rien ne dit que ce soit la RX 6700 XT. Le couper est sa décision | étape 1 | `IGPU` |
| L'état de Radeon Chill, lu par lui ; rien n'est changé | conditions des mesures | `CHILL` |
| Les réglages de la référence de la campagne 15, pour toutes les parties | comparables d'une passe à l'autre | confirmation |
| Le même trajet que les campagnes précédentes. Dire s'il comprend des visées à la lunette ou des zooms : c'est là que `LARP_TEX_AHEAD` peut agir | une A/B ne vaut que sur le même trajet | `ROUTE` |
| Les séries en jeu qu'il accepte, dans cet ordre de valeur : `card-times` (le chemin critique repris de la 15 ; toujours jouée la première), `heap-pass`, `tex-ahead`, `alias-share`, et `fed-upload` (toujours la dernière, jouée seulement si le chemin critique désigne la file de copie) | son temps est le budget | `AB` |
| Le temps de jeu, **estimé** : un préchauffage du paquet de la nuit (tous les shaders retraduits, aussi long qu'un démarrage à froid) ; une partie de contrôle (une fois `ROUTE`, instrumentée sans passe de plus) ; `card-times`, 12 passes (6 manches), environ 1 h ; par A/B du runtime, 16 passes (8 manches), environ 1 h 20 ; `fed-upload`, 12 passes, environ 1 h, seulement si le chemin critique le désigne. Chaque passe : chargement plus 180 s dans le monde, environ 5 minutes. En tout, environ 6 h avec les trois A/B du runtime, 7 h avec `fed-upload`. Les étapes 1, 2, 3, 5 et 8 tournent sans lui | | heures acceptées |

**Rappel.** Le propriétaire joue ; l'agent ne fait que lancer, attendre et collecter. Il ne touche ni à la manette ni au clavier du jeu, ne charge aucune sauvegarde, et ne règle rien dans le jeu, le lanceur, Windows, le BIOS ou le logiciel Radeon.

## 18.2 Le texte pour l'agent

À coller tel quel, après avoir rempli les valeurs de la section « INPUTS » ; il est en anglais à dessein.

````text
You are running VIper's night-validation campaign on the owner's Windows PC (AMD Radeon RX 6700
XT, Ryzen 5 5600G). VIper is a private research fork of the larp-amd compatibility layer. During
one night, work written and tested on a Mac only was merged into branch viper/night: translator
corrections, opt-in translator forms, synthesised rules, a translation manifest for the shader
cache, runtime switches ported from upstream projects, and GPU tests whose hardware leg has
never run. This campaign also takes over the central measurement of campaign 15, which was
retired without running: where the frame's time goes with a warm cache, and how long the
title's frame waits for the card (steps 6 and 7). You build and run the tools and tests and
collect their outputs. The owner plays the game himself when a step needs it; you never play,
never touch the game's controls, never load a save and never change a setting inside the game,
its launcher, Windows, the BIOS or the Radeon software.

INPUTS (given by the owner; PIN set by the engineer)
  PIN   = 51ad095bd5a9d3218a54c4f5ba55ba5f5b1c8dfe   (full commit hash on branch viper/night of Ophi0n/VIper)
  PKG   = <path of the installed larp package: the folder with launcher.cmd, series-s.cmd, bin\, logs\>
  GAME  = <path of the game files>
  WORK  = <the WORK of campaigns 17 and 16, which ran first; else a work folder outside PKG and
           GAME whose path holds no user name, e.g. C:\viper-lab>
  RGA   = <path of rga.exe, as campaign 16 used it, or "not installed">
  AMDXC = <path of the installed driver's amdxc64.dll, or "unknown">
  IGPU  = <"enabled" or "disabled": the 5600G's integrated GPU, as the owner set it>
  CHILL = <"on" or "off": Radeon Chill, as the owner reads it in Adrenalin>
  ROUTE = <one sentence describing the owner's test route (the earlier campaigns'), and whether
           it includes aiming through a scope or zooming>
  AB    = <the in-game series the owner accepts, in this order, among: card-times, heap-pass,
           tex-ahead, alias-share, fed-upload>

REPOSITORY
  GitHub: Ophi0n/VIper (private), branch viper/night, pinned commit 51ad095bd5a9d3218a54c4f5ba55ba5f5b1c8dfe. Clone it into a new
  folder of its own (not the clone of campaign 17), outside PKG, GAME and WORK, whose path holds
  no user name:
    gh repo clone Ophi0n/VIper $REPO
    git -C $REPO checkout 51ad095bd5a9d3218a54c4f5ba55ba5f5b1c8dfe
  Build and run everything from that commit. Documentation edited after it (documentation only)
  is read from the tip of the branch without leaving the pin:
    git -C $REPO show origin/viper/night:<path>
  Read before starting; they are the reference for every command below:
  docs/viper/18-campagne-nuit.md (French part of this brief), docs/viper/nuit/README.md (the
  night's report), docs/viper/nuit/cache.md ("Procédure Codex"), docs/viper/nuit/upstream-runtime.md
  (section 7), docs/viper/nuit/upstream-traducteur.md, docs/viper/nuit/corrections-traducteur.md
  (sections 1.6 and 8), docs/viper/nuit/synth-integration.md (sections 6 and 11),
  docs/viper/nuit/catalogue.md, docs/viper/lab/autolab.md, apps/viper-lab/README.md ("The host
  model", "Opcode counts of the console code", "The ISA catalogue"), scripts/bench/README.md, and
  the briefs of docs/viper/17-campagne-autolab.md (17.2) and docs/viper/16-campagne-laboratoire.md
  (16.2), whose conventions this one reuses; docs/viper/14-soumission-anticipee.md (14.3 and
  14.7, the critical path and how it is read), and the brief of
  docs/viper/15-campagne-cache-chaud.md (15.2) for reference only: it is retired, run none of
  its commands.

WHAT HAS NEVER RUN
  On this card: the hardware leg of the night's GPU tests (the exact multiply-add, the bit fields
  of the synthesised rules, the two roundings to f16, the v_mad_u64_u32 carries, the 64-bit
  inline constants); larp.exe shader-manifest and a shader cache keyed by the manifest;
  LARP_OPT_HEAP_PASS, LARP_TEX_AHEAD, LARP_ALIAS_SHARE and LARP_FED_GPU_UPLOAD in a game; the
  night's default translator corrections in a game. On the title's data: viper-lab verify
  catalog, synth applies, and the autolab with LARP_SYNTH_RULES, LARP_FMA_FORM=exact and
  LARP_HALF_ROUND=add.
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
  6. Download nothing, except the CI artefact larp-release of the pinned commit from this
     repository's GitHub Actions. Building the pinned commit may fetch the Rust toolchain that
     rust-toolchain.toml pins (through rustup) and the crates of the pinned Cargo.lock (through
     cargo), nothing else. Install nothing: not RGA, HIP, z3 or the Radeon Developer Panel. If a
     build tool is missing, ask the owner.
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
 10. Nothing else uses the card during steps 1 and 8 (no game, no RGP, no panel capture, no
     GPUPerfAPI). Read the system settings (power plan, developer mode, HAGS, integrated GPU,
     Chill), never change them.
 11. Report honestly what was not run, what was skipped and why. A number you did not measure
     is not written. Never compare a timing of this PC with a number from the Mac or WARP.
     A static count (RGA's instructions, VGPRs, DXIL size) is a count, never a speed.

ORDER AND TIME BUDGETS
  Steps run in this order. Steps 4, 6 and 7 need the owner at the controls; steps 0 to 3, 5 and
  8 do not, and steps 1 and 8 need the game closed. When the owner is not available for a step,
  run the next step that does not need him, then come back. Dependencies: steps 2 and 3 need
  $W\dump (if it is missing, run them after step 4, whose warm-up then writes it); step 3 also
  needs RGA and $W\cardtimes-ref\cardtimes.json; step 5 needs step 4, step 6 needs step 5;
  step 7 needs the warm package of step 4, and its fed-upload series needs 7d; step 8 needs
  campaign 17's packages in $W\captures and $W\cardtimes-capture\cardtimes.json. Budgets
  (estimates; the owner may change them): step 0: 1 h; step 1: 1 h 30; step 2: 1 h; step 3:
  2 h 30; step 4: the warm-up's length, then 15 min; step 5: 30 min; step 6: 20 min; step 7:
  1 h 30 for card-times and for fed-upload, 2 h per other A/B; step 8: 4 h; step 9: 30 min.
  When a step's budget is spent, start no new sub-step of it and record what was not done.
  Never interrupt a running cargo test of step 1. If the autolab run of step 8 is still running
  at twice its budget, ask the owner whether to stop it, and record what it had written.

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

STEP 0. Environment, CI, inventory, package, tools (no game)
  0a. Record as in the first campaign (results/00-environment.md of branch
      results/2026-12-09-rx6700xt; same commands): GPU and driver version, Adrenalin version
      (ask the owner), CPU, RAM, Windows build, rustc -Vv, cargo -V, git -C $REPO rev-parse
      HEAD; IGPU and CHILL from the inputs. Then, read only:
        $hs = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -ErrorAction SilentlyContinue).HwSchMode
        $Hags = switch ($hs) { 2 { 'on' } 1 { 'off' } default { 'unknown' } }
        $dev = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense -eq 1
      Record HAGS and developer mode (true or false).
  0b. The CI run of the pinned commit:
        gh run list -R Ophi0n/VIper --workflow CI --commit 51ad095bd5a9d3218a54c4f5ba55ba5f5b1c8dfe
      If it is not "success", stop the campaign and report. Otherwise:
        gh run download <run id> -R Ophi0n/VIper -n larp-release -D $W\night\ci\larp-release
      If the artefact is missing (they are kept 14 days), build it as .github/workflows/ci.yml
      packages it: cargo build --locked --release -p larp (bin\ content: target\release\larp.exe
      and target\shader-replace). Record which.
  0c. Build the tools (CONVENTIONS).
  0d. What campaigns 17 and 16 left in WORK (presence and counts only, never a path):
        foreach ($p in 'dump', 'cardtimes-ref\cardtimes.json', 'cardtimes-capture\cardtimes.json', 'captures', 'logs\warmup.log') { "$p $(Test-Path (Join-Path $W $p))" }
        (Get-ChildItem $W\dump -Filter *.cdxil -ErrorAction SilentlyContinue).Count
        (Get-ChildItem $W\captures -Recurse -Filter manifest.json -ErrorAction SilentlyContinue).Count
      Say in the report which later steps lose what is missing.
  0e. The night package. If $W\pkg-night exists, reuse it when its bin\BUILD-INFO.txt names
      the pinned commit, and do not copy; if it exists with another build, stop and ask the
      owner (never delete it). Never change $W\pkg-lab or $W\pkg-diag:
        $PIN = '<the PIN of INPUTS>'
        if (Test-Path $W\pkg-night) {
          Select-String -Path "$W\pkg-night\bin\BUILD-INFO.txt" -Pattern "^commit:\s+$PIN" -Quiet   # True: reuse; False: stop and ask the owner
        } else {
          Copy-Item -Recurse $PKG $W\pkg-night
          (unzip or copy the larp-release content over $W\pkg-night\bin\)
        }
  Artefact: results/00-environment.md (the above, the CI run id or local build, the commit: and
  profile: lines of BUILD-INFO.txt, the inventory of 0d).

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

STEP 4. Warm the night package; this start also adopts the translation manifest (the owner plays)
  The night changed every shader cache key (docs/viper/nuit/cache.md, "Coût de l'étape 0"):
  this build's first start translates every shader again and builds every pipeline; expect it
  to take as long as a cold start. Only if $W\dump does not exist, set
  $env:LARP_SHADER_SAVE = "$W\dump" first (campaign 17, step 1a). Then:
    Start-Process -FilePath "$W\pkg-night\series-s.cmd" -WorkingDirectory "$W\pkg-night"
  Tell the owner: load the save, play ROUTE once, then stay in game or at the menu until the
  warm-cache check gives 0; then quit normally. Wait until Get-Process larp finds nothing for
  30 s. Then (Remove-Item Env:LARP_SHADER_SAVE if it was set):
    Copy-Item "$W\pkg-night\logs\play.log" "$W\night\logs\warmup.log"
    Select-String -Path "$W\night\logs\warmup.log" -Pattern 'host device: wave lanes|host shader probes|host submission paths'
    Select-String -Path "$W\night\logs\warmup.log" -Pattern 'shader cache: keyed by' | Select-Object -Last 1
  Record the warm-cache numbers, the values (fields only, never a path) of the host lines, and
  the keying line: "keyed by the translator's sources" with why="the cache folder has no
  translation manifest (larp shader-manifest writes it)" is expected. Device-removal check. Ask
  the owner whether anything on screen looked different from his earlier sessions; record his
  words. Then the adoption (cache.md, "Procédure Codex", 1):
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

STEP 6. A start that translates nothing, with the card's times (the owner plays; cache.md,
        "Procédure Codex", 3)
  LARP_CARD_TIMES is not a translator switch (it is not in larp_shader::SWITCHES): it changes
  no cache key and none of the checks below, and makes this start the first read of the
  critical path on this build, at no extra run.
    $env:LARP_CARD_TIMES = "1"
    Start-Process -FilePath "$W\pkg-night\series-s.cmd" -WorkingDirectory "$W\pkg-night"
  The owner loads the save, plays ROUTE once and quits. Wait until Get-Process larp finds
  nothing for 30 s. Then:
    Remove-Item Env:LARP_CARD_TIMES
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
  fields of each line found (never a path), the warm-cache numbers and the device-removal check.
  A line found by the fourth command: report it; this build's next starts key on the sources,
  which the warm-up filled; never delete the stale mark.
  Then the first critical path (one run: a check that the log has its lines, not a number to
  decide on):
    & $lab cardtimes $LOG --top 30 --out $W\night\cardtimes-check
  Record, from $W\night\cardtimes-check\cardtimes.md (section "log 1"), the "Critical path"
  section whole. If its rows "card idle" and "the title's frame waiting for the card" both
  show "-", the lines the critical path needs are not in this build's log: say which rows show
  "-", and tell the owner before step 7 (card-times would then give the reference and the
  instrumentation's cost, not W).
  Artefact: results/06-check.md.

STEP 7. In-game series: the critical path, then A/Bs of the runtime switches (the owner plays;
        upstream-runtime.md, section 7; scripts/bench/README.md; 14-soumission-anticipee.md,
        14.7; 15-campagne-cache-chaud.md, steps 1 to 3.2)
  Only the series of AB, in that order, except that card-times always runs first and
  fed-upload always last. None of their variables is a translator switch (none is in
  larp_shader::SWITCHES): both sides run on the warm $W\pkg-night without retranslation. Same
  settings everywhere. Side A is @{}, except for fed-upload, whose side A is
  @{ LARP_CARD_TIMES = 1 }.
    label        side B                                              rounds  log check
    card-times   @{ LARP_CARD_TIMES = 1 }                            6       '(LARP_CARD_TIMES)'
    heap-pass    @{ LARP_OPT_HEAP_PASS = 1 }                         8       'LARP_OPT_HEAP_PASS'
    tex-ahead    @{ LARP_TEX_AHEAD = 1 }                             8       'LARP_TEX_AHEAD'
    alias-share  @{ LARP_ALIAS_SHARE = 1 }                           8       none (no log line in a release build)
    fed-upload   @{ LARP_CARD_TIMES = 1; LARP_FED_GPU_UPLOAD = 1 }   6       see 7b
  card-times is campaign 15's steps 1 and 2 in one series: side A, without instrumentation, is
  the reference; side B gives the critical path (7d); B against A is what the instrumentation
  costs the frame. heap-pass, tex-ahead and alias-share run with no LARP_CARD_TIMES on either
  side (the changes are CPU and memory work; the instrumentation costs CPU). fed-upload has it
  on both sides: it is read by the copy queue's numbers, which only the instrumentation logs,
  and its fps compare only with each other. fed-upload runs only if all of these hold, else
  record "not run: <which>": AB lists it; step 4's "host submission paths" values show
  gpu_upload_heaps=true; 7d found case R3.
  For each, here with heap-pass (take side A, side B and -Runs from the series' row, -Label
  <label> and -OutDir $W\night\bench-<label>):
  7a. Draw the seed once and record it, then from $REPO\scripts\bench:
        $abSeed = Get-Random -Maximum ([int]::MaxValue)
        Set-ExecutionPolicy -Scope Process Bypass
        .\Run-Bench.ps1 -Package $W\pkg-night -EnvA @{} -EnvB @{ LARP_OPT_HEAP_PASS = 1 } -Runs 8 -Order random -Seed $abSeed -Label heap-pass -OutDir $W\night\bench-heap-pass -WhatIf
        .\Run-Bench.ps1 -Package $W\pkg-night -EnvA @{} -EnvB @{ LARP_OPT_HEAP_PASS = 1 } -Runs 8 -Order random -Seed $abSeed -Label heap-pass -OutDir $W\night\bench-heap-pass
      The owner loads the save and drives ROUTE at each start; the script closes the game 180 s
      after the world is on screen.
  7b. After each run: the device-removal and warm-cache checks, and
        Select-String -Path <the run's play.log> -Pattern 'LARP_OPT_HEAP_PASS'
      which must show on=true in every B run and, where the line appears, on=false in A runs
      (the switch logs "perf: <what> (<variable>)" once, when first read). A B run without
      on=true is a setup error: record it and leave the pair out.
      For card-times, the check is
        Select-String -Path <the run's play.log> -Pattern '(LARP_CARD_TIMES)' -SimpleMatch -Quiet
      True in every B run and False in every A run (only the instrumentation writes lines
      that say so).
      For fed-upload, the check is
        Select-String -Path <the run's play.log> -Pattern 'host submission paths|the fed graphics heap: |written by the CPU where the shaders read it'
      which must show, in every B run, fed_gpu_upload=true and the line "the title's graphics
      heap ...: one buffer in the card's memory, written by the CPU where the shaders read it
      ..." (the mapped heap runs), and no line "the fed graphics heap: <why>; its bytes are
      staged and copied up the copy queue"; in every A run, fed_gpu_upload=false and no
      "written by the CPU" line. Record each line's wording without its addresses. A B run whose
      bytes are staged ran the copy path: record its why and stop the series.
      If the series stops (rule 8, or the owner stops), run the missing rounds later with
      -Label heap-pass-2, the same -Seed and -Runs <the number missing>, and record it. A round
      whose run fails a check loses its pair: run one more round if fewer pairs remain than the
      series' rounds. Record per round the order drawn (run.json's position).
  7c. Summary and verdicts:
        .\Summarize-Bench.ps1 -Path $W\night\bench-heap-pass\heap-pass
        New-Item -ItemType Directory -Force $W\night\ab | Out-Null
        & $lab results import bench $W\night\bench-heap-pass --out $W\night\ab\heap-pass.jsonl --condition cache=warm @common
        & $lab results compare $W\night\ab\heap-pass.jsonl --reference A --candidate B --out $W\night\ab\heap-pass-comparisons.jsonl
      Record, for game.frame_ms, game.preparing_ms, game.fps, game.present_p95_ms and
      game.present_p99_ms: the pairs used, B/A and its 95 % interval, the test and p, the
      verdict against delta = 3 %; for fed-upload, game.copies_ms too. B is the switch turned
      on: "improved" means the switch saves time. In card-times, B is the instrumentation: its
      "regressed" is what the instrumentation costs. From summary.md, per side: ms/frame, fps,
      ms preparing, present p99 ms and the longest present. "inconclusive" means "not
      measurable here", never "no difference".
  7d. The critical path, as soon as card-times' 7c is done and before the next series
      (campaign 15, step 2). On the B runs that passed every check, in round order:
        $ct = "$W\night\bench-card-times\card-times"
        & $lab cardtimes "$ct\B-1\play.log" "$ct\B-2\play.log" "$ct\B-3\play.log" "$ct\B-4\play.log" "$ct\B-5\play.log" "$ct\B-6\play.log" --top 30 --out $W\night\cardtimes-night
      (leave out a run that failed a check; add the log of a round run in its place). Record,
      from $W\night\cardtimes-night\cardtimes.md, section "all logs":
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
  7e. fed-upload's card pages, after its 7c (only if it ran):
        $fu = "$W\night\bench-fed-upload\fed-upload"
        & $lab cardtimes "$fu\A-1\play.log" "$fu\A-2\play.log" "$fu\A-3\play.log" "$fu\A-4\play.log" "$fu\A-5\play.log" "$fu\A-6\play.log" --top 30 --out $W\night\cardtimes-fed-upload-A
        & $lab cardtimes "$fu\B-1\play.log" "$fu\B-2\play.log" "$fu\B-3\play.log" "$fu\B-4\play.log" "$fu\B-5\play.log" "$fu\B-6\play.log" --top 30 --out $W\night\cardtimes-fed-upload-B
      (the same rule for the runs kept). Record per side, section "all logs": ms/frame, fps,
      ms preparing, card graphics queue ms; "copies of the fed graphics heap a frame" (0
      expected on side B) and "host submissions put behind it a frame" (section "the copy
      queue"); "behind a wait for the copy queue: ms a frame" and "stretches a frame" (section
      "submissions sent and not begun, by the waits ahead of them"); the "between lists"
      parts; W and the bound rows. Then ask the owner whether anything on screen looked
      different between the runs; record his words.
  Artefacts: results/07-ab-<label>.md (the seed, the order of each round, the tables above;
  for fed-upload, 7e's numbers and the owner's words); results/07-ab/<label>/ game.jsonl,
  comparisons.jsonl and summary.md; results/07-critical-path.md (7d's records, the values and
  the case found) and results/07-cardtimes.json (cardtimes-night\cardtimes.json, after checking
  it holds no path); after the rule-2 search.
  Stop condition: rule 8; or the owner stops (record the rounds not run).

STEP 8. Autolab over campaign 17's packages (game closed; docs/viper/lab/autolab.md)
  Only if $W\captures holds packages and $W\cardtimes-capture\cardtimes.json exists.
  8a. The chain with this build, whose exact space now holds LARP_SYNTH_RULES,
      LARP_FMA_FORM=exact and LARP_HALF_ROUND=add (campaign 17, step 3b, with this campaign's
      folders and package). LARP_FAST_LEGACY_MUL=guarded, an inexact mode outside that space,
      is asked for its cost too: it is timed even where its output differs, and never wins:
        & $lab autolab run $W\captures --probe $P --out $W\night\autolab --card-times $W\cardtimes-capture\cardtimes.json --processes 2 --seed 7 --package $W\pkg-night --cost-of LARP_FMA_FORM=exact --cost-of LARP_LEGACY_FMA=fused --cost-of LARP_FAST_LEGACY_MUL=guarded 2>&1 | Tee-Object "$W\night\logs\8a-autolab-run.txt"
        Select-String -Path $W\night\autolab\packages\*\*.log, $W\night\autolab\packages\*\p*\*.log -Pattern 'the device was removed|a command list did not end in' -ErrorAction SilentlyContinue
      The packages come from campaign 17's build: where this build translates the captured
      settings into another DXIL, the guard refuses the package ("this build translates the
      captured settings into another DXIL than the package's"); its base and A/A twin are still
      timed. Record which packages the guard refused.
  8b. The GFX10.3 reading of the legacy multiply-adds, which the autolab never varies
      (LARP_LEGACY_FMA is not a lever of its space): its verdict on each package, by the replay
      syntax of campaign 16, step 4d:
        New-Item -ItemType Directory -Force $W\night\replay | Out-Null
        foreach ($pk in Get-ChildItem $W\captures -Directory) {
          & $P replay $pk.FullName --adapter hardware --translate as-captured --translate LARP_LEGACY_FMA=fused --out $W\night\replay\fused.jsonl 2>&1 | Tee-Object -Append "$W\night\logs\8b-fused.txt"
        }
  Record (results/08-autolab.md), from $W\night\autolab\autolab.md and autolab.json, per
  package, everything campaign 17's step 3 records (verdict pass, A/A per process,
  reproducibility, every timed variant's B/A and interval, calibration counters, winners), and
  besides: the guard's outcome; every variant whose change text holds LARP_SYNTH_RULES,
  LARP_FMA_FORM=exact or LARP_HALF_ROUND=add, with its verdict and, if timed, its B/A [95 %]
  per process; the same for every variant whose change text holds LARP_AMD_WIDEN,
  LARP_LEGACY_MUL_PROOFS or LARP_WAVE_FLOW (campaign 15 played these in game; this is their
  answer, per program); LARP_FAST_LEGACY_MUL=guarded with its verdict and its B/A [95 %] per
  process (under 1: what that inexact mode saves on the program), or "same DXIL as the base";
  the two verdicts of 8b (as-captured and fused) with their reasons.
  Do not run the in-game verification of a winner in this campaign: copy into the report the
  three commands of the last section of autolab.md, not their output.
  Artefacts: results/08-autolab.md; results/08-autolab/ autolab.md, autolab.json,
  program-options.txt, runs.jsonl, each package's variants.txt and variants.json;
  results/08-fused.jsonl; after the rule-2 search. Never a package, a blob or a DXIL.

STEP 9. Report
  Write results/README.md and commit it last. Keep two sections apart: MEASURED (on the card or
  in game) and ESTIMATED.
  - the pinned commit, the date, the CI run id or local build, HAGS, Chill, developer mode,
    IGPU, the driver, the RGA version and compiler mode (rga-default or amdxc);
  - one table per step: what ran, failed or was skipped, with the exact reason for each;
  - step 1: every test's outcome per backend, with the adapter label of 1a;
  - step 2: the census rows of 2a, the catalogue's levels, the sites per family on the hot set,
    the legacy constant counts;
  - step 3: per strategy, programs changed and the static counts against base, the inert
    families, the base match count;
  - steps 4 to 6: the warm-cache numbers, the owner's remarks, the manifest's three lines, the
    check start's lines and its first critical path;
  - step 7: card-times: F_A, the instrumentation's B/A and D, W, the critical path's rows and
    bounds, and the case found (R1 to R7) with its values; per A/B, the verdicts and the
    per-side summary; fed-upload's verdicts, card pages and the owner's words, or why it did
    not run;
  - step 8: per package, the guard, the variants of the new levers, A/A, B/A, winners, and the
    fused-reading verdicts;
  - deviations from the documents, with the reason; anomalies, every tool error, every place
    where a repository file did not match what you saw (a command, a flag, a file name, a log
    line format);
  - the complete list of everything not run, and what was missing for it.
  Then push the branch results/<yyyy-mm-dd>-rx6700xt-night and tell the owner its name. Do not
  summarise beyond what the files say.
````

## 18.3 Ce que chaque issue décide

**Réussite.** La campagne réussit si les jambes matérielles de l'étape 1 tournent sur un adaptateur établi comme la RX 6700 XT, si la partie de contrôle de l'étape 6 ne traduit rien, si la série `card-times` donne W et le chemin critique sur au moins six passes admises avec la référence sans instrumentation et le coût de l'instrumentation sur au moins six paires, et si chaque A/B acceptée donne un verdict sur au moins six paires. Les étapes 2, 3 et 8 sont des relevés : elles n'échouent que par une erreur d'outil.

| Étape | Issue | Ce qu'elle veut dire | Suite |
|---|---|---|---|
| 0 | CI du commit pas verte, artefact absent sans construction possible | rien n'est mesuré | corriger, relancer |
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
| 3 | ISA moindre sur des programmes chauds | compte statique plus bas, pas une vitesse | rejeu après une capture au commit de la nuit |
| 3 | `fma-exact` ou `legacy-fma-fused` : scratch ou waves perdues | la forme f64 coûte trop sur ces programmes | pas de défaut ; chercher des formes sous faits ([nuit/README.md](nuit/README.md), 15) |
| 3 | `base` diffère du `.dxil` du dump pour M programmes | les corrections par défaut de la nuit changent M programmes chauds | prédit les refus de la garde à l'étape 8 |
| 4 | remarque du propriétaire sur une image différente | régression possible d'une correction par défaut (OMOD, T5, décodeur) | à traiter avant tout gain |
| 4, 5 | pas de `translation-host.txt`, ou l'outil échoue | manifeste non adopté | rapporter ; le build reste sûr, sous la clé par les sources |
| 6 | `keyed by the outputs`, rien traduit | le manifeste marche sur le vrai corpus : le prochain build dont la sortie par défaut est identique démarrera chaud | garder la procédure en étape 0 des campagnes suivantes |
| 6 | une ligne de la quatrième commande | une entrée ne correspond pas à ce que le manifeste nomme (réglage hors signature, traduction non déterministe) | marque de péremption, retour aux sources (sûr, sans gain) ; à examiner ([nuit/cache.md](nuit/cache.md), « Argument de solidité ») |
| 6 | « Critical path » : `card idle` et W à `-` | les lignes du chemin critique manquent dans le journal de ce build (le niveau de journal se règle par `LARP_LOG`, à défaut `RUST_LOG` : `crates/larp-core/src/logging.rs`) | à corriger avant `card-times`, qui sinon ne donne que la référence et le coût de l'instrumentation |
| 7, `card-times` | `regressed` sur `game.frame_ms` | l'instrumentation coûte à l'image ; D le borne | les FPS instrumentés ne se comparent qu'entre eux ([14](14-soumission-anticipee.md), 14.7) ; W se lit avec D (tableau suivant) |
| 7, `card-times` | `equivalent` sur `game.frame_ms` | l'instrumentation ne coûte rien de mesurable à 3 % près | les campagnes suivantes peuvent mesurer instrumentées des deux côtés sans perdre la lecture des FPS |
| 7, `card-times` | W et le chemin critique | où va le temps de l'image | tableau suivant |
| 7, `fed-upload` | non jouée : pas de cas R3, ou `gpu_upload_heaps=false` | la file de copie n'est pas là où l'image attend, ou la carte n'a pas de tas d'envoi GPU | `LARP_FED_GPU_UPLOAD` reste opt-in, sans mesure |
| 7, `fed-upload` | `copies of the fed graphics heap a frame` à 0 côté B, attente de copie en baisse, pas de `regressed`, rien de différent à l'écran, aucun retrait | le tas mappé retire la file de copie du chemin de l'image | candidat au défaut, après une seconde série ([14](14-soumission-anticipee.md), 14.4 et 14.7) |
| 7, `fed-upload` | ligne « its bytes are staged » côté B | le chemin mappé n'a pas tourné | consigner sa raison ; reste opt-in |
| 7, `fed-upload` | remarque du propriétaire sur l'image, ou `regressed` | le tas mappé change ce que lisent les shaders, ou coûte | reste opt-in, avec le constat ; une image fausse : build `diagnostics` et `LARP_HEAP_CHECK=1` ([14](14-soumission-anticipee.md), 14.7, 2) |
| 7, `heap-pass` | `improved` sur `game.preparing_ms` ou `game.frame_ms` | la passe pesait sur le chemin de l'image | candidat au défaut après une seconde série et la mesure du temps de la passe dans un build `diagnostics` |
| 7, `heap-pass` | `equivalent` ou `inconclusive` | le thread de la passe ne limite pas l'image ici, ou l'effet est sous ce que le jeu mesure | reste éteint |
| 7, `tex-ahead` | `improved` sur p99 ou la plus longue image | les saccades venaient en partie des textures de mip | candidat ; une manche `diagnostics` doit montrer « made ahead » |
| 7, `tex-ahead` | `inconclusive` | sans le compte « made ahead » d'un build `diagnostics`, on ne distingue pas « sans effet » de « n'a pas agi » ; l'effet dépend du trajet | reste éteint |
| 7, `alias-share` | `equivalent` sur fps et p99 | pas de coût en temps ; la mémoire n'est pas lue en release | `SHARE_UNDER` inchangé tant que la ligne mémoire d'un build `diagnostics` n'est pas lue |
| 7 | `regressed` | le commutateur coûte | rejeté ; consigner |
| 8 | garde : paquet refusé | le programme a changé sous les corrections par défaut de la nuit (ou erreur de mise en place) | capturer de nouveau avec ce build |
| 8 | variante `LARP_SYNTH_RULES` en `output-mismatch` | constat d'exactitude réel : H1 ou une règle est fausse sur ce programme | arrêter la famille, chercher le contre-exemple |
| 8 | variante `LARP_FMA_FORM=exact` en `output-mismatch` | attendu partout où l'arrondi unique change un bit : la capture vient d'un build où FMad n'est pas fusionné | pas un défaut ; non chronométrée ; son coût se lit à l'étape 3 |
| 8 | variante `LARP_HALF_ROUND=add` en `output-mismatch` | les deux formes sont exactes : constat réel | à examiner avant tout gain |
| 8 | gagnant au rejeu | candidat pour ce programme | vérification en jeu à une campagne suivante, au même commit que la capture |
| 8b | `as-captured` `ok`, `fused` `output-mismatch` | les deux lectures de T3/C4 donnent des bits différents sur les entrées réelles de ce programme | la question de la génération de la console compte pour ce titre |
| 8b | les deux `ok` | même résultat sur cette capture | rien de tranché |
| toute | retrait du périphérique | la carte ou le pilote a refusé quelque chose | arrêt (règle 8), rapport, décision du propriétaire |

**Ce que disent W et le chemin critique** (étape 7, 7d). C'est la règle de [14](14-soumission-anticipee.md), 14.7, chiffrée d'avance. Les grandeurs viennent de la section « all logs » de `cardtimes` sur les passes B de `card-times` : F l'image, B le travail de la file graphique (`card busy`), I son inactivité (`card idle`) et ses parties I_c, S le sommeil dans les attentes d'événement d'image, W le temps que l'image du titre attend la carte (attente tournante sur `Sleep(0)` et attentes de vols). F_A est l'image médiane sans instrumentation (côté A). D est le plus que l'instrumentation coûte à l'image (F_A fois la borne haute de l'intervalle à 95 % de B/A, moins F_A), compté tout entier du côté du CPU : sans instrumentation, le CPU va plus vite d'au plus D, et l'image peut attendre la carte d'au plus D de plus. Le seuil s vaut 3 % de F, le δ du jeu ([lab/resultats.md](lab/resultats.md)) : une cause dont la borne `F - min(I_c, W)` promet moins ne donne aucun gain qu'une A/B en jeu puisse confirmer. Les cas se lisent dans l'ordre ; le premier qui tient décide. Celui que la 17 tire de ses passes de référence (`cardtimes-ref`, `all/critical_path` de son JSON) est sur `97ade3e`, d'une seule passe admise : une indication, pas la décision.

| Cas | Lecture | Ce qu'elle veut dire | Suite de VIper |
|---|---|---|---|
| R1 | I < s, ou B ≥ 97 % de F_A | la carte travaille presque toute l'image, instrumentée ou non : **VIper est limité par la carte** | l'effort va à la **qualité de la traduction** : les programmes les plus lourds de 7d sont les cibles ; les gagnants de l'autolab (étape 8) passent les premiers à la vérification en jeu ; les formes que RGA trouve moindres (étape 3) passent au rejeu ; pour les programmes de pixels, que la capture ne prend pas, une A/B en jeu des commutateurs exacts du traducteur (`LARP_LEGACY_MUL_PROOFS=1`, paquet à part, `LARP_CARD_TIMES` des deux côtés) à la campagne suivante. Les étapes de 14.5 ne rendront pas d'images |
| R2 | S ≥ s et S ≥ W | le fil qui soumet dort dans l'attente d'événement d'image plus qu'il n'attend la carte : la cadence (horloge d'images, plafond) tient l'image | aucune étape de 14.5 ne s'applique ; lire la cadence (`frame.rs`) avant tout effort de performance |
| R3 | W ≥ s et min(I_c, W) ≥ s pour `a submission sent and not begun, behind a wait for the copy queue` | l'image attend la carte, et la carte attend la file de copie | **chemins de soumission, côté files** : 14.5 étape 1, en commençant par le compteur 1.0 ; le tas mappé (`fed-upload`, jouée dans cette campagne) ; puis l'étape 5 |
| R4 | W ≥ s et min(I_c, W) ≥ s pour `a submission not yet sent` | l'image attend la carte pendant que la carte n'a rien : la couche se tient entre les deux (relais, valeur des fences, préparation sous le verrou) | **chemins de soumission, côté couche** : 14.5 étape 5 (lire `ms a frame landing` du relais et `ms from the title's signal to the value` des fences), puis l'étape 2 si P (`preparing`) en est une part notable |
| R5 | W ≥ s, sans R3 ni R4 | l'image attend la carte, mais aucune cause seule ne promet un gain mesurable | rien ne se construit sur cette mesure ; les A/B du runtime et les gagnants de l'autolab jugent par leur effet direct |
| R6 | W + D < s | l'image n'attend pas la carte, même en rendant au CPU tout ce que coûte l'instrumentation : l'inactivité de la carte est du mou, **VIper est limité par le CPU** | l'effort va aux **chemins CPU** : 14.5 étape 4 (traduction différée sur des workers) si l'histogramme montre la première soumission tard et la plupart des draws avant, étape 2 (préparation hors de la soumission) si P pèse ; la qualité de la traduction ne rend pas d'images ici (un gain de l'autolab reste un gain de carte) ; les verdicts de `heap-pass` et `tex-ahead` se lisent dans ce sens |
| R7 | W < s ≤ W + D | sous instrumentation l'image n'attend pas la carte, mais le coût de l'instrumentation pourrait cacher une attente | comme R6, provisoire : une série `card-times` plus longue, qui resserre D, avant de construire de ce côté |
| — | `settles for lists in the air` au-dessus de 0 | des listes attendent la limite `LARP_LATE_MOST` | A/B `LARP_LATE_MOST = 512` à la campagne suivante ([14](14-soumission-anticipee.md), 14.7, 3) |
| — | une ligne qu'un cas demande montre `-` | la grandeur n'est pas dans le journal | « non mesuré » ; ne pas décider |

Les nombres de cette campagne sont de deux sortes, toujours séparées dans le rapport : **mesurés** (résultats des tests sur la carte, temps de jeu, chemin critique et W, coût de l'instrumentation, verdicts et B/A du rejeu, lignes du manifeste) et **estimés** (le gain en millisecondes de carte par image d'`autolab run`). Les bornes du chemin critique (`F - I_c`, `F - min(I_c, W)`) sont des bornes hautes de gain, pas des prédictions. Les comptes de RGA, de `translate`, du catalogue et de `synth applies` sont des comptes statiques : ni mesurés en temps, ni des accélérations.

## 18.4 Commandes composées ou adaptées

Chaque commande du texte vient de [nuit/cache.md](nuit/cache.md), [nuit/upstream-runtime.md](nuit/upstream-runtime.md), [nuit/upstream-traducteur.md](nuit/upstream-traducteur.md), [nuit/corrections-traducteur.md](nuit/corrections-traducteur.md), [nuit/synth-integration.md](nuit/synth-integration.md), [lab/autolab.md](lab/autolab.md), `apps/viper-lab/README.md`, `scripts/bench/README.md` ou des textes de [16](16-campagne-laboratoire.md) et [17](17-campagne-autolab.md). Celles-ci y ont été composées ou adaptées :

1. **`--locked`** ajouté à chaque commande `cargo` que les documents de la nuit écrivent sans (règle 4).
2. **Les commandes des tests GPU** de la FMA exacte, de la retenue de `v_mad_u64_u32` et des constantes 64 bits : les documents nomment les tests, pas la commande ; elle reprend la forme de celle du test f16 ([nuit/upstream-traducteur.md](nuit/upstream-traducteur.md), 2.3). La boucle, un processus et un journal par test, est composée.
3. **L'adaptateur des tests GPU** : la jambe matérielle prend l'adaptateur par défaut (`D3D12CreateDevice` sans adaptateur, `crates/larp-shader/src/emit/buffer_tests.rs`) ; c'est lu dans le code, aucun document ne le dit. L'étiquette « default adapter, not established as the RX 6700 XT » est composée.
4. **Le retrait du périphérique pendant un test `cargo`** (règle 8, dernière phrase) : composé ; la règle 8 de la 17 ne parlait que des parties et de `viper-probe`.
5. **L'inventaire du dossier de travail** (0d), par `Test-Path` et des comptes : composé.
6. **Le paquet `pkg-night`** : la copie de la 17, étape 1a, et le contrôle de réemploi de la 16, étape 0d, avec un autre dossier.
7. **La ligne `--mnemonics`** de l'étape 2a : la forme vient d'`apps/viper-lab/README.md` ; la liste des mnémoniques est composée d'après [nuit/references-isa.md](nuit/references-isa.md) 6.1 et [nuit/catalogue.md](nuit/catalogue.md) 12.4.
8. **L'ensemble chaud de l'étape 3** : la première ligne de la 16, étape 5c ; la copie dans `hot-dump` suit sa 5d ; la copie des `.dxil` à côté des `.cdxil`, pour la ligne de concordance de `base`, est composée.
9. **Les stratégies de l'étape 3** : la commande de [nuit/synth-integration.md](nuit/synth-integration.md), 11, étape 3, à laquelle s'ajoutent les stratégies intégrées `fma-exact` et `legacy-fma-fused` ; dossiers sous `$W\night\rga`. Le fichier de stratégies est écrit par un tableau et non par la chaîne `@" ... "@` du document, dont la fin doit être en début de ligne, ce que l'indentation du texte pour l'agent casserait.
10. **Le modèle d'hôte** de l'étape 3 pris dans le journal de préchauffage de la 17 : composé, d'après les conventions de la 16.
11. **Le préchauffage de l'étape 4 comme adoption du manifeste** : [nuit/cache.md](nuit/cache.md) demande un démarrage puis l'outil ; ce démarrage est ici le préchauffage complet de la 17, étape 1a, puisque la première partie de ce build retraduit tout. `LARP_SHADER_SAVE` seulement si le dump manque.
12. **La partie de contrôle** (étape 6) joue `ROUTE` une fois ; [nuit/cache.md](nuit/cache.md) dit « le menu, ou la partie ». Les quatre `Select-String` portent sur une copie du journal.
13. **Les A/B de l'étape 7** : les commandes de [nuit/upstream-runtime.md](nuit/upstream-runtime.md), 7, avec `-Package $W\pkg-night` au lieu de `C:\viper-release`, un `-OutDir` par A/B, `-Seed` tiré et la passe `-WhatIf` de la 16, étape 6a ; l'importation et la comparaison de la 16, étape 6c, à côté de `Summarize-Bench.ps1`.
14. **Le contrôle `on=true`** des commutateurs du runtime : le texte vient du code (`crates/larp-gpu/src/perf_flags.rs`), pas d'un document.
15. **Non repris de [nuit/upstream-runtime.md](nuit/upstream-runtime.md), 7** : les manches dans un paquet `diagnostics` (temps de la passe du tas, compte « made ahead », ligne mémoire), qui demandent un second préchauffage complet ; et `LARP_PIPELINE_SPREAD`, dont le protocole déplace le cache de shaders du pilote, un changement du système que les règles interdisent.
16. **L'autolab de l'étape 8** : la commande de la 17, étape 3b, avec `--out $W\night\autolab` et `--package $W\pkg-night` ; sans la passe préalable d'`autolab variants` de la 17, étape 3a, qui doublerait les 2 688 traductions par paquet (nombre lu dans les tests de `viper-lab`).
17. **Le rejeu de la lecture fusionnée** (8b) : la syntaxe de la 16, étape 4d, avec `LARP_LEGACY_FMA=fused` ; composé, parce que l'autolab ne fait jamais varier ce commutateur.
18. **Pas de vérification en jeu d'un gagnant de l'étape 8** dans cette campagne : choix de budget ; les trois commandes sont recopiées pour la suivante.
19. **Les phrases ajoutées aux règles de la 17** : à la règle 2, ce qui reste sur la machine (manifeste, `translation-host.txt`, `opcodes.json`) ; à la règle 6, seul `larp-release` et rien à installer ; à la règle 8, les tests `cargo` ; à la règle 10, les étapes 1 et 8 ; à la règle 11, les comptes statiques.

Repris de la campagne 15 (18.5) :

20. **La série `card-times`** (étape 7) : les étapes 1 et 2 de la 15 en une série, A sans instrumentation, B avec `LARP_CARD_TIMES = 1`, comme elle les écrivait, mais à six manches dans un ordre tiré d'une graine au lieu de trois dans l'ordre fixe (`scripts/bench/README.md`, [lab/resultats.md](lab/resultats.md)), sur `pkg-night`, dossiers sous `$W\night`. Son contrôle de journal, `'(LARP_CARD_TIMES)'`, vient du code : seules les lignes de l'instrumentation portent ce mot (`cardzones.rs`, `framewaits.rs`, `report_line` de `host.rs`).
21. **La partie de contrôle instrumentée** (étape 6) : `LARP_CARD_TIMES=1` ajouté au démarrage de [nuit/cache.md](nuit/cache.md), « Procédure Codex », 3, et `viper-lab cardtimes` sur la copie de son journal : composé. `LARP_CARD_TIMES` n'est pas un commutateur du traducteur (absent de `larp_shader::SWITCHES`, `crates/larp-shader/src/lib.rs`) : il ne change ni la clé du cache ni le manifeste.
22. **La commande `cardtimes` de 7d** : celle de la 15, étape 2, sur les passes B admises de `card-times`, avec `--top 30` ; la liste des relevés reprend la 15, étape 2, avec les sections de la file de copie, des envois en avance, du relais et des fences, que la règle de 18.3 lit. Celles de 7e reprennent la 15, étape 3 (une page par côté).
23. **La règle R1 à R7** : composée d'après [14](14-soumission-anticipee.md), 14.7 (W proche de 0, de l'ordre de l'attente de copie, sommeil grand), la table des bornes de `cardtimes` (`F - min(I_c, W)`) et le δ du jeu ([lab/resultats.md](lab/resultats.md)), pris comme seuil s. D, tiré de l'intervalle de B/A de `results compare`, et la comparaison de `card busy` à F_A sont composés.
24. **La série `fed-upload`** : l'A/B 3.2 de la 15 (`LARP_CARD_TIMES` des deux côtés), à six manches tirées ; sa porte (cas R3, `gpu_upload_heaps=true`) suit [14](14-soumission-anticipee.md), 14.7, 1 et 2. Ses contrôles de journal viennent du code : la ligne `host submission paths` et son champ `fed_gpu_upload` (`host.rs`, 2098-2110), la ligne « written by the CPU where the shaders read it » du tas mappé (`heapfeed.rs`, 462), la ligne « its bytes are staged and copied up the copy queue » du repli (`host.rs`, 14639). La question au propriétaire sur l'image reprend l'étape 4 et remplace les points de contrôle visuels de la 15.
25. **L'ordre de l'étape 7** : `card-times` toujours en premier, parce que la porte de `fed-upload` et la règle de 18.3 en dépendent et que c'est la mesure la plus utile si le propriétaire s'arrête tôt ; `fed-upload` toujours en dernier. Composé.
26. **`--cost-of LARP_FAST_LEGACY_MUL=guarded`** à l'étape 8a : composé ; l'option prend tout réglage du traducteur (`apps/viper-lab/src/autolab/run.rs`, `change`), chronomètre la variante même si sa sortie diffère et ne la fait jamais gagner.
27. **Le relevé des variantes `LARP_AMD_WIDEN`, `LARP_LEGACY_MUL_PROOFS` et `LARP_WAVE_FLOW`** à l'étape 8 : composé, pour que les A/B en jeu de la 15 qu'elles remplacent aient leur réponse, programme par programme, dans le rapport.
28. **Les lectures ajoutées au texte** : [14](14-soumission-anticipee.md), 14.3 et 14.7, et le texte de la 15 « pour référence seulement », dont aucune commande ne se lance ; la phrase d'ouverture qui dit la reprise.
29. **Le recensement des bits MODE** (2e) : la commande s'ajoute après l'épinglage (branche `viper/mode-bits`, [nuit/corrections-traducteur.md](nuit/corrections-traducteur.md), 11) ; avec le build épinglé `51ad095`, qui n'a pas `--mode-bits`, elle est consignée « not run ». Le contrôle par `--help` est composé. Elle compte, par étage, les programmes selon les bits FLOAT_MODE, IEEE_MODE et DX10_CLAMP que lit le décodeur, le mot +0x44 de l'enregistrement tel qu'il est stocké, les emplacements où un RSRC1 entier pourrait se trouver et les programmes qui écrivent MODE dans leur code.

## 18.5 Ce que devient la campagne 15

Vérifié au commit `51ad095` : chaque commutateur de la 15 existe encore. Les commutateurs du traducteur sont dans `larp_shader::SWITCHES` et, sauf le mode gardé, parmi les valeurs exactes de l'espace de l'autolab (`apps/viper-lab/src/tune/space.rs`) ; ceux du runtime sont dans `crates/larp-gpu/src/perf_flags.rs`. La section « Critical path » de `viper-lab cardtimes` et les lignes qu'elle lit (`cardzones.rs`, `framewaits.rs`, `host.rs`) sont les mêmes qu'à `97ade3e`, le build de la 17.

| Mesure de la 15 | Sort | Pourquoi | Dans la 18 |
|---|---|---|---|
| Étape 2 : chemin critique et W à cache chaud | **reprise, essentielle** | décide entre la qualité de la traduction et les chemins de soumission et du CPU ([08](08-feuille-de-route.md), 8.2 ; [14](14-soumission-anticipee.md), 14.7) ; la 11 mesurait pendant la compilation des pipelines, la 17 n'a qu'une passe admise sur un autre build | étape 6 (premier relevé, sans passe de plus) ; côté B de `card-times`, six passes ; 7d |
| Étape 1 : référence sans instrumentation | **reprise** | l'instrumentation coûte du CPU (horodatages et leurs relectures, comptes à chaque draw) : des FPS instrumentés ne se comparent qu'entre eux, et un W instrumenté peut sous-estimer l'attente de la carte | côté A de `card-times`, apparié ; les côtés A des A/B du runtime en sont d'autres passes |
| Étapes 1 et 2 ensemble : coût de l'instrumentation | **reprise** | c'est D, sans lequel un W petit ne dit pas « limité par le CPU » | `card-times`, 7c |
| Temps de carte par programme | **en partie couverts par la 17** | la 17 les a à cache chaud sur `97ade3e` (deux passes, une admise) ; les corrections par défaut de la nuit changent des programmes chauds | côté B de `card-times`, six passes, sans passe de plus |
| 3.1 `LARP_AMD_WIDEN=off` | **remplacée par le rejeu** | commutateur exact, levier par programme de l'autolab ; il ne touche que des programmes de calcul, que la capture prend ; en jeu il demandait un paquet préchauffé à part et douze passes pour un programme qui pèse quelques pour cent de l'image, sous ce que l'image mesure | étape 8, si `39f0e9aeb156a61c` est parmi les paquets de la 17 ; sinon non mesuré ici |
| 3.2 `LARP_FED_GPU_UPLOAD=1` (opt-in) | **demande le jeu ; conditionnelle** | chemin de soumission, pas une traduction : aucun rejeu d'un dispatch ne le voit ; il ne vaut des passes que si l'image attend la file de copie | `fed-upload`, en cas R3 et avec `gpu_upload_heaps=true` |
| 3.3 `LARP_LEGACY_MUL_PROOFS=1` | **remplacée par le rejeu pour le calcul ; pixels renvoyés** | levier exact de l'autolab ; la capture ne prend que des dispatchs : pour les programmes de pixels, seule une A/B en jeu par programme mesure, et elle ne vaut que si la carte limite | étape 8 ; programmes de pixels : campagne suivante, en cas R1 |
| 3.4 `LARP_FAST_LEGACY_MUL=guarded` | **retirée du jeu** | inexact, jamais en défaut ([03](03-traducteur.md), 3.5 D) : l'A/B en jeu demandait un paquet préchauffé et l'œil du propriétaire pour un mode qui reste opt-in | son coût au rejeu, sans le propriétaire : `--cost-of` à l'étape 8a |
| 3.5 `LARP_WAVE_FLOW=proven` | **remplacée par le rejeu** | levier exact de l'autolab (sous un théorème non prouvé), programmes de calcul seulement ; la carte compile la variante au rejeu, ce qui remplace la porte RGA de la 15 | étape 8 |
| 14.7, 3 et 4 : `LARP_LATE_MOST=512`, `LARP_SPARSE_IDLE_MS=30000` | **laissées** | la première ne vaut que si `settles for lists in the air` n'est pas 0, ce que `card-times` dit ; la seconde se juge sur la mémoire de carte, qu'un build release ne montre pas | la première, par la règle de 18.3 |
| Points de contrôle visuels | **remplacés en partie** | les variantes inexactes ou jamais exécutées du traducteur ne passent plus en jeu ; le rejeu juge leurs bits | `fed-upload` : la question au propriétaire de 7e |
| Étapes 4 et 5, hors ligne | **hors de ce repli** | sans le propriétaire ; la 16 reprend le modèle d'hôte, l'ensemble chaud et ses signatures racine (16, 5b et 5c), la 18 passe RGA sur l'ensemble chaud (étape 3) ; le recensement du bitcode, la calibration du modèle de divergence et l'ordre des opérandes N2 ne sont repris nulle part | — |
