# La boucle de recherche autonome : `viper-lab research`

Branche `viper/research-loop`, partie de `viper/night` à `3943dae4`, ni poussée ni fusionnée. Code : `apps/viper-lab/src/research.rs` et `apps/viper-lab/src/research/`. Tout a tourné sur le Mac de travail (z3 5.5.0, rustc 1.98.1), rien sous Windows, en CI, sur WARP ni sur la RX 6700 XT. Vérifié sur le Mac : les 14 tests de la boucle, `cargo test -p viper-lab -p viper-synth` (134 + 38 + 8 réussis), clippy sans avertissement sur `viper-lab`, vérification de types pour Windows.

Commits : `aa7c45b4` (horloge des plans partagée), `cda3bae8` (la boucle), `b43a2e4d` (chemins absolus, constats du fuzzer en graines), `30016b57` (premières graines seulement), `2ced723d` (rondes), `2ff7ec60` et `7605c582` (journal et rapports des deux sessions).

Étiquettes, comme dans [synth-integration.md](synth-integration.md) : **[D]** fait de la branche ; **[Mac]** compté ou chronométré sur le Mac ; **[P]** prouvé dans le modèle par z3 ; **[I]** inférence de l'auteur ; **[NF]** non fait.

## 0. En bref

- **La boucle** [D] est déterministe, sans agent d'IA. Elle trouve le travail dans ce que le labo sait, le classe par valeur attendue par seconde apprise de son journal et lance les outils existants dans un budget de temps et d'appels au solveur, sous plafonds stricts. Un résultat ne tient que sous des entrées inchangées. Le travail matériel va à Codex, ce qui ne se devine pas aux personnes.
- **Trouvé** [Mac], en trois exécutions (avortée, 20 minutes, 10 minutes) : `v_fma_f32 x, -1.0, c` = `(fsub c x)` prouvé sous le MODE du titre avec 40 s par question [P] ; la porte `LARP_FMA_FORM=exact` rejetée (697 programmes sur 4 000), deux graines vérifiées à la main expliquées par le double arrondi de la console [I] ; 12 portes et 9 paires acceptées ; un désaccord sous les réglages par défaut, graine `0x300006c83`, sur le signe d'un NaN [I] ; 256 verdicts SMT, 7 règles et 10 propriétés établis à nouveau.
- **Appris** [Mac] : p de fuzz-gate 0,600 → 0,859, de fuzz-explore 0,100 → 0,240, de tv-extend 0,500 → 0,200.
- **Pas fait** [NF] : rien du plan de Codex n'a tourné. Aucun défaut proposé, faute de gagnant mesuré par l'autolab ; aucun changé, la boucle ne le fait jamais.

## 1. La boucle

Une session (`session.rs`) prend l'empreinte de ses onze groupes d'entrées et la journalise avec le commit, les versions des outils et le budget. Elle refait le catalogue si sa clé a changé, lit ce que le labo sait (`facts.rs`), trouve les éléments (`find.rs`), reprend du journal ceux dont le résultat tient et rapporte les invalidés. Elle classe et lance le reste (`schedule.rs`, `engine.rs`, `execute.rs`) par rondes, au plus huit : ce qu'ouvrent les issues d'une ronde (paires de portes, graines neuves, formes pour une personne) est cherché à nouveau tant que le budget dure. Elle écrit enfin le plan de Codex et le rapport (`report.md` en français, `report.json`) dans `<state>/<session>/`.

```sh
cargo build --release -p viper-lab
./target/release/viper-lab research run --minutes 20 --solver-calls 4000 --z3 4 --jobs 3 --install
./target/release/viper-lab research next     # classement seul, journal intact
./target/release/viper-lab research status   # ce que le journal a appris
```

`next` classe sans rien lancer ni journaliser (rapport dans `target/research/sessions/<session>/`). `status` (option `--state`) donne par genre essais, payés, p et coût par unité, puis les éléments interrompus et les lignes non lues. Options de `run` et `next` :

| Option | Défaut | Rôle |
|---|---|---|
| `--root`, `--state`, `--work` | `.`, `docs/viper/nuit/research`, `target/research` | dépôt ; journal et rapports ; campagnes, journaux d'exécution, catalogue |
| `--minutes`, `--solver-calls` | 20, 4000 | budget |
| `--z3`, `--jobs` | 4 (borné à 1..4), 3 | processus z3, actions à la fois |
| `--install` | éteint | écrire les artefacts vérifiés (section 5) |
| `--usage OPCODES_JSON` | `docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json` | recensement du titre |
| `--cost CARDTIMES_JSON` | aucun | poids au temps carte ; exige `--usage` |
| `--autolab AUTOLAB_JSON` | aucun | ce que l'autolab a mesuré |
| `--hardware` | `RX 6700 XT (gfx1031)` | carte et pilote d'une mesure |

## 2. La base de connaissance et son invalidation

`docs/viper/nuit/research/journal.jsonl` est en ajout seul, jamais réécrit : une ligne JSON `viper.research/1` par événement, `session`, `start` (écrit avant que l'action ne tourne), `outcome` (clé, genre, famille, empreintes, statut, `paid`, secondes, unités, appels, constats, artefacts) ou `end`. Une ligne d'un autre schéma, ou coupée, est « non lue », jamais prise.

| Statut | Sens | Tient pour sa clé | Appris |
|---|---|---|---|
| `done` | allé au bout ; `paid` dit s'il a trouvé ce que son genre cherche | oui | oui |
| `failed` | l'outil a dit non (test en échec, porte rejetée) : un constat | oui | oui |
| `timeout`, `crashed` | délai dépassé, plantage | non, relancé | oui |
| `error` | n'a pas pu tourner (pas de z3, build en échec) | non, relancé | non |
| `planned`, `human` | dans le plan de Codex, laissé à une personne | oui | non |

Chaque groupe d'entrées (`inputs.rs`) est l'empreinte BLAKE3 de ses fichiers, chemins et contenus triés : `translator` (`larp-shader/src`, `Cargo.toml`), `vir`, `fuzzer` (`difftest`, corpus compris), `synth`, `registry` (`rules.jsonl`, `selection.txt`), `verdicts`, `register` (`desaccords`), `lab`, `usage`, `tools` (versions de z3, rustc, viper-lab), `hardware` (le texte de `--hardware`). Un commentaire changé compte : mieux vaut relancer à tort que réutiliser à tort. La clé d'un élément est BLAKE3(genre | sujet | action | empreintes des seuls groupes de son genre), 16 chiffres hexadécimaux.

| Genres | Groupes |
|---|---|
| catalogue | translator, vir, lab, verdicts, usage |
| build | translator, vir, fuzzer, tools |
| synth-exact, synth-cheaper, synth-decide | synth, tools |
| tv-extend, tv-recheck, needs-smt-form | translator, vir, tools |
| rules-recheck | translator, vir, registry, tools |
| properties-recheck, fuzz-gate, fuzz-explore | translator, vir, fuzzer, tools |
| probe | register, hardware |
| measure | translator, registry, hardware |
| applies | translator, registry |
| needs-spec | lab, vir |
| needs-problem | synth, vir |
| propose-export | registry |
| needs-question | fuzzer, register |

Une clé changée rend le résultat « invalidé » : il est rapporté avec les groupes qui ont changé, et l'élément repart au classement. Testé [D] : changer `synth` laisse la revalidation tv ; changer `rules.jsonl` relance les preuves des règles, pas le balayage tv. Un `start` sans `outcome` de même clé est un élément interrompu, mis en tête à la session suivante ; une campagne de synthèse reprend en plus par son propre journal.

## 3. Les genres d'opportunités

| Genre | Source | Action | Payé si | Qui |
|---|---|---|---|---|
| catalogue | clé changée | `viper-lab verify catalog` | il va au bout | boucle |
| build | première action qui en a besoin | `cargo test -p larp-shader --release --lib --no-run` | il va au bout | boucle |
| synth-exact | forme réfutée avec spec, hors question de spec ou de MODE, problème qui nomme l'opcode | `viper-lab synth run --problem` | règle prouvée nouvelle | boucle |
| synth-cheaper | forme chaude (≥ 0,1 % du titre), problème qui a épuisé son temps | budget par problème doublé (240 s) | règle prouvée nouvelle | boucle |
| synth-decide | enregistrement `unknown` du registre | 4 × le temps z3 (40 000 ms) | vérification décidée | boucle |
| tv-extend | forme utilisée avec entrée de table, sans verdict SMT (hors SDWA, DPP) | balayage `vir::smt_forms::every_form` | elle reçoit un verdict | boucle |
| tv-recheck | une fois par jeu d'entrées | le même balayage, partagé | il va au bout | boucle |
| rules-recheck | règles exportées | `each_rule_is_proved_on_the_dxil_it_makes` | il va au bout | boucle |
| properties-recheck | `difftest/properties.rs` | `every_finding_is_decided`, 120 s par question | il va au bout | boucle |
| fuzz-gate | valeur exacte non par défaut d'un levier de `tune/space.rs` (16) ; paire de commutateurs acceptés seuls | 4 000 graines spec depuis `0x3_0000_0000`, `LARP_FUZZ_GATE=A` ou `A,B` | porte acceptée (traductions changées, aucun constat) ou constat ajouté | boucle |
| fuzz-explore | graines neuves | 4 000 graines spec depuis `0x3_0000_0000` + 20 000, avancées de 4 000 | désaccord avec la console | boucle |
| probe | question ouverte du registre ; liberté de l'hôte (verdict `host_freedom`) | protocole | sans objet | Codex |
| measure | famille exportée sans résultat d'autolab | rejeu `LARP_SYNTH_RULES=<famille>` | sans objet | Codex |
| applies | règles exportées | sites dans le dump du titre | sans objet | Codex |
| needs-spec | forme utilisée, non vérifiée ou indéterminée, sans entrée de table | une spec, jamais devinée | sans objet | personne |
| needs-problem | forme réfutée, ou chaude (≥ 0,5 %, ALU), avec spec, sans problème | un problème de synthèse | sans objet | personne |
| needs-smt-form | tv-extend resté sans verdict sous les mêmes entrées | une forme dans `vir/smt_forms.rs` | sans objet | personne |
| propose-export | règles prouvées sans précondition, aucune exportée (bancs Hacker's Delight exclus) | une décision d'export | sans objet | personne |
| needs-question | constat nommé (O1, F3, N2, H2…) qu'aucune question du registre ne nomme | une question au registre | sans objet | personne |

Pour les genres de recontrôle, un échec est un constat et paie. Le poids d'un élément est la part du titre qu'il touche (instructions statiques du recensement, ou temps carte avec `--cost`), plancher 1e-4, portée inconnue 0,01. À blanc, avant la première session : 123 éléments, dont propose-export 44 (bancs pas encore exclus), needs-problem 21, fuzz-gate 16, probe 14 [Mac].

## 4. L'ordonnanceur et ce qu'il apprend

La valeur d'un élément est poids × gain du genre × p. p est la moyenne a posteriori de sa famille, une loi bêta dont l'a priori, de force 2, est la moyenne du genre, (2 × prior + payés) / (2 + essais). Pour classer, p reçoit un bonus UCB1 par genre, 0,25 × √(ln(N + 1) / (n_genre + 1)) où N compte les issues apprises, plafonné à 1. Les éléments d'une même action forment un groupe, une seule exécution, de valeur la somme. Son coût attendu est (prior + Σ secondes) / (1 + Σ unités) par unité, fois les unités de l'action (problèmes, milliers de graines, ou 1) ; de même pour les appels z3.

Le choix suit Ansor : un élément interrompu d'abord, puis l'échauffement (un genre jamais essayé), puis la meilleure valeur par seconde, à égalité le premier id, parmi les groupes qui tiennent dans les ressources libres, le temps et les appels restants. Les priors bougent à chaque issue. Testé [D] : quatre échecs font passer p de 0,3 à 0,1 et le coût appris à (120 + 4 × 10) / (1 + 4) = 32 s ; erreurs et plans n'apprennent rien ; après l'échauffement, la boucle bascule vers le genre qui paie.

Ce que les sessions réelles ont appris, d'après leurs rapports [Mac] (essais cumulés, exécution avortée comprise ; coûts par unité) :

| Genre | Gain | p a priori | p après 13-58-19Z | p après 14-16-23Z | Essais / payés | s : a priori → appris | Appels : a priori → appris |
|---|---:|---:|---:|---:|---:|---:|---:|
| fuzz-gate | 0,5 | 0,600 | 0,789 | 0,859 | 25 / 22 | 15 → 11 → 12 | 0 |
| fuzz-explore | 0,3 | 0,100 | 0,067 | 0,240 | 3 / 1 | 15 → 14 → 9 | 0 |
| tv-extend | 0,6 | 0,500 | 0,200 | 0,200 | 3 / 0 | 400 → 210 | 1 400 → 1 375 |
| tv-recheck | 0,8 | 0,900 | 0,933 | 0,933 | 1 / 1 | 400 → 274 | 1 400 → 1 384 |
| rules-recheck | 0,8 | 0,900 | 0,933 | 0,933 | 1 / 1 | 120 → 65 | 220 |
| properties-recheck | 0,5 | 0,900 | 0,933 | 0,933 | 1 / 1 | 300 → 160 | 30 |
| synth-decide | 0,4 | 0,300 | 0,400 | 0,400 | 2 / 1 | 120 → 108 | 60 → 24 |
| synth-cheaper | 0,5 | 0,300 | 0,200 | 0,200 | 1 / 0 | 240 → 266 | 60 → 46 |
| synth-exact | 1,0 | 0,300 | 0,300 | 0,300 | 0 / 0 | 120 | 60 |

Les portes paient presque toujours, pour une douzaine de secondes par millier de graines ; l'exploration paie parfois ; les tv-extend des chargements scalaires ne paient pas, le balayage n'ayant pas de forme pour eux.

## 5. Les limites de sûreté de l'exécuteur

Chaque action est un processus des outils du labo, lancé avec des chemins absolus (section 6.1) et journalisé dans `target/research/sessions/<session>/logs/`. Plafonds : quatre z3 (une synthèse en prend un ; le balayage tv, les preuves des règles et les propriétés quatre, `LARP_TV_THREADS=4`), un seul `cargo test` lourd (build, tv, règles, propriétés, fuzz), `--jobs` actions. Le délai vaut trois fois le temps attendu, au moins 60 s, jamais au-delà du budget ; une synthèse reçoit `--budget` = délai − 20 s pour s'arrêter d'elle-même. À l'expiration, le processus et tous ses descendants sont tués (`pgrep -P` récursif puis `kill -KILL` ; `taskkill /T /F` sous Windows, jamais lancé) : testé, `sh -c "sleep 30 & …; wait"` meurt en une seconde environ, enfant compris. Un plantage donne `crashed` et la boucle continue ; une panique de la boucle dans un fil d'exécution est rattrapée en `crashed` (défaut trouvé par les tests, corrigé avant le commit). Les appels au solveur sont réservés au lancement, rendus à la fin, lus dans les sorties des outils quand elles les donnent.

Avec `--install` seulement, les artefacts vérifiés vont là où les outils les gardent : registre en ajout seul (`viper_synth::registry::append`), `verdicts.json` si un verdict a changé ou est nouveau, contre-exemples nouveaux dans `difftest/corpus/tv/`, jamais écrasés. Jamais installés : `selection.txt`, `emit/synth_rules.rs`, un commutateur, un défaut. Le fuzzer tourne toujours avec `LARP_FUZZ_REDUCE=0` : son corpus lui appartient, un `disagree-*` non classé y ferait échouer `the_corpus_keeps_its_verdicts`, et réduire puis garder un constat revient à une personne, une fois la cause classée. La boucle donne les graines et la commande qui reproduit.

Le rapport ne propose un défaut que si, sous les entrées courantes, rules-recheck a payé, la porte `LARP_SYNTH_RULES=<famille>` est acceptée et l'autolab a élu un gagnant ; sinon il dit ce qui manque.

## 6. La première session réelle

Rapports : [research/2026-12-10T13-58-19Z/report.md](research/2026-12-10T13-58-19Z/report.md), [research/2026-12-10T14-16-23Z/report.md](research/2026-12-10T14-16-23Z/report.md) ; journal : [research/journal.jsonl](research/journal.jsonl). Le Mac était chargé (moyenne de charge jusqu'à 18).

### 6.1 L'exécution avortée (2026-12-10T13-51-53Z)

Lancée avec la commande de la section 1 et arrêtée à la main après environ 3 minutes, tout l'arbre tué, elle a révélé trois défauts. Les chemins étaient relatifs, or `cargo test` lance le binaire dans `crates/larp-shader` : le résumé du fuzzer s'y perdait et les campagnes finissaient en `error`, non apprises et relancées. Le fuzzer réduisait et gardait ses constats : 6 `disagree-*.txt` de la porte `LARP_FMA_FORM=exact` dans le corpus, retirés depuis. Les deux sont corrigés par `b43a2e4d`. Enfin, le champ `disagreed` du résumé, une table {genre : [graines]}, était lu comme une liste : corrigé (`seeds_of`, testé).

Ce qu'elle a établi reste au journal [P][Mac]. synth-decide `fma/title/negate` (75 s, 8 appels) : `v_fma_f32 x, -1.0, c` = `(fsub c x)` est prouvé sous le MODE du titre (dénormaux vidés) avec 40 s par question (22 et 23 s ; inconnu à 10 s pendant la nuit), réfuté sous « dénormaux par opération » ; la base `(fmad x -1.0 c)` est prouvée aussi. Le registre porte depuis `r-6f7b77c253273f5f` (règle), `r-58d36b733884f62e` (base) et deux `negative` : `fma/kept/negate` (128 s, rien de nouveau) et `legacy-mac/kept`, installé par la session suivante, qui a relancé en tête les deux éléments interrompus.

### 6.2 La session de 20 minutes (2026-12-10T13-58-19Z)

Commit `b43a2e4d`, budget 1 200 s et 4 000 appels. Arrêtée d'elle-même à 920 s, tout élément local lancé ; 1 648 appels z3, 22 actions, 13 faits [Mac].

Portes acceptées, 4 000 programmes, aucun constat ajouté, traductions changées entre parenthèses : `LARP_HALF_ROUND=add` (76), `LARP_JOIN_EDGES=0` (3 040), `LARP_LEGACY_MUL_PROOFS=1` (721), `LARP_LOOP_EXIT=0` (1 129), `LARP_SYNTH_RULES=all` (586), `bfe` (120), `bfm` (149), `mad24` (69), `med3` (52), `mul24` (239), `LARP_WAVE_FLOW=proven` (2 635), `LARP_LEGACY_MUL_FORM=or` (2 415). Rien testé, aucune traduction changée : `LARP_AMD_WIDEN=all`, `=off`, `LARP_LEGACY_MUL_FORM=minabs` [I : l'hôte du fuzzer n'est pas un hôte AMD, et minabs y est déjà la forme par défaut].

Rejetée en 38 s : `LARP_FMA_FORM=exact`, 697 programmes sur 4 000 en désaccord avec le réglage et pas sans. Deux graines, vérifiées en arithmétique rationnelle exacte (Python `fractions`), montrent la console arrondir deux fois et la traduction une : `0x30000000a`, x·x + x avec x = 20 649 964, 0x57c1e9f2 contre 0x57c1e9f1 ; `0x300000004`, 2^-149 × -2^-149 + 0, +0 contre -0. [I] La console de la table prend toujours la liberté « produit fusionné arrondi deux fois » (`difftest/oracle.rs`, `Freedoms`, [fuzzing-verify.md](fuzzing-verify.md) §1.1) pour suivre le FMad non fusionné de `dxil.rs` ; sous ce réglage, c'est la référence qui s'écarte. Pour ces deux graines, le rejet est un artefact du juge : le générateur spec ne peut juger cette porte tant que la liberté de la console ne suit pas le commutateur, comme celle d'OMOD suit la règle de la traduction. Les 695 autres graines ne sont pas classées. La porte acceptée pendant la nuit ([README.md](README.md) §10 : 20 000 programmes, 0 désaccord) l'était avec un autre générateur.

Le balayage tv (tv-recheck et 3 tv-extend, une exécution) a pris 147 s et 1 367 appels : 256 couples (opcode, encodage) validés à nouveau, verdicts inchangés, aucun verdict pour les trois chargements scalaires. Propriétés : 20 s, 10 décidées comme annoncé. Règles : 10 s, les 7 exportées prouvées à nouveau sur le DXIL émis [P]. Exploration `0x300004e20` : 4 000 programmes en 56 s, aucun désaccord. synth-cheaper `legacy-mac/kept` : 291 s, rien de moins cher, d'où l'enregistrement `negative`, seul artefact installé. Aucune proposition de défaut : il manque un gagnant mesuré par l'autolab.

### 6.3 La session de 10 minutes (2026-12-10T14-16-23Z)

Commit `2ff7ec60`, rondes comprises ; budget 600 s et 2 000 appels. 577 s, 0 appel z3, 12 actions, 10 faits ; 44 éléments restés au classement [Mac].

Vingt résultats repris sans relance : fuzz-gate 16, properties-recheck, synth-cheaper, synth-decide, tv-recheck. Sept invalidés par le `negative` ajouté au registre (rules-recheck, applies, les 5 measure), bien qu'il ne touche aucune règle exportée : l'empreinte couvre tout le fichier, erreur du côté sûr. rules-recheck, de poids nul faute d'opcodes des règles dans le recensement commité (37 lignes), est resté derrière les paires de portes ; le rapport dit donc qu'il manque aussi la preuve sur le DXIL sous ces entrées. Les 3 tv-extend sans verdict sont devenus `needs-smt-form`.

Paires acceptées, 9, aucune rejetée : `LARP_SYNTH_RULES=all|bfe|bfm|mad24|med3|mul24`, chacune avec `LARP_WAVE_FLOW=proven` (2 645 à 2 782 traductions changées sur 4 000) ; `LARP_HALF_ROUND=add` avec `LARP_JOIN_EDGES=0` (3 048), avec `LARP_LEGACY_MUL_FORM=or` (2 437), avec `LARP_LEGACY_MUL_PROOFS=1` (775). 42 paires restent au classement.

Exploration de `0x300005dc0` et `0x300006d60` (2 × 4 000 graines) : un désaccord sous les réglages par défaut, graine `0x300006c83`, programme de 64 lanes avec `v_fmac_f32` neg, `v_cndmask_b32` neg et un NaN en entrée. « thread 0 stores 0xffc00000 in v2, the console 0x7fc00000 » : deux NaN de signes opposés. DXIL laisse le signe et la charge d'un NaN à l'hôte. [I] La zone connue « bits d'un NaN » du juge ne l'a pas excusé : lacune probable du juge, pas du traducteur. Non classé. Reproduction, vérifiée à la main :

```sh
LARP_FUZZ_GEN=spec LARP_FUZZ_START=0x300006c83 LARP_FUZZ_SEEDS=1 LARP_FUZZ_PASSES=default \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

## 7. Comment Codex s'y branche

Chaque `research run` écrit `<state>/<session>/codex/codex.md`, des commandes PowerShell à lancer depuis la racine du dépôt, et un `viper.plan/1` par étape (`research-<session>-autolab.json`, `-applies.json`, `-probes.json`), que suivent `viper-lab results plan status` et `results plan mark`. Étapes : build de diagnostic, capture avec `LARP_RECORD` des programmes chauds où `synth applies` compte des sites, `autolab run` ; `synth applies <dossier LARP_SHADER_SAVE>` ; les sondes, protocoles seuls, faute de sonde exécutable dans le dépôt. Un élément pour Codex est journalisé `planned` une fois par clé et reste listé tant qu'aucun résultat n'est importé par `--autolab`.

Le plan des deux sessions porte 20 éléments : 5 mesures (`bfe`, `bfm`, `mad24`, `med3`, `mul24`), 1 décompte de sites, 14 sondes, soit 9 questions ouvertes du registre et 5 libertés de l'hôte, dont la plus lourde, « FMad fusionné ou non », pèse 41,7 % du titre. Cinq questions (C2, nan-priorite, omod, omod-ordre, snan-ieee0) passent par HIP et attendent la décision du propriétaire de l'installer.

## 8. Ce qui reste humain

Après la deuxième session : needs-spec 6 (en tête `s_waitcnt/SOPP`, 5,6 % du titre) ; needs-problem 18 (`v_fmac_f32` 9,1 %, `v_mov_b32` 4,9 %, `v_cndmask_b32` 3,4 %) ; needs-smt-form 3 (`s_load_dwordx4` 2,1 %, `s_buffer_load_dword` 1,4 %, `s_load_dwordx8` 0,8 %) ; propose-export 18 ; needs-question 4 (O1, F3, H2, F4).

S'y ajoute ce que la boucle ne fait jamais : classer les constats du fuzzer, puis les réduire et les garder au corpus (les 697 graines de `LARP_FMA_FORM=exact` demandent d'abord que la liberté de la console suive le commutateur dans `crates/larp-shader`, hors de la portée de cette branche ; la graine `0x300006c83`) ; changer un défaut, une fois les trois preuves de la section 5 réunies ; décider d'installer HIP.

## 9. Limites connues et suite

- Pas de réservation de ressources : le balayage tv, qui demande quatre z3, attend tant que des synthèses tiennent des jetons, comme observé. Une réservation (backfilling à la EASY) n'est pas écrite.
- Une session travaille sur l'instantané de ses entrées : ce qu'elle installe change celles de la suivante.
- Les poids viennent du recensement commité (37 lignes) : les opcodes absents, ceux des règles exportées notamment, ne passent qu'au plancher.
- Une empreinte couvre tous les fichiers du groupe : sur-invalidation possible (commentaires, ajouts au registre sans effet sur les règles exportées).
- Le fuzzer ne vise pas une forme : le fuzz « ciblé » se réduit aux portes et aux graines neuves du générateur spec. La synthèse n'écrit pas de problème depuis une entrée de table.
- Pas de gestion de signal : un Ctrl-C tue le groupe de processus au premier plan ; une boucle tuée seule laisserait ses outils. La reprise passe par le journal.

Suite : Codex lance le plan, la session suivante lit ses résultats par `--autolab`, une personne traite la section 8. [I] Un recensement qui compte les opcodes des règles exportées, passé par `--usage`, donnerait un poids à rules-recheck et aux measure.

## 10. Statut

CI : rien n'est poussé. WARP et carte : rien n'a tourné.

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Base de connaissance et invalidation | oui | oui | oui : 4 tests ; sessions : 2 éléments interrompus repris, 1 puis 20 résultats réutilisés, 7 invalidés | sans objet | non | non | sans objet |
| Chercheur d'opportunités | oui | oui | oui : 2 tests ; 123 éléments à blanc, deux sessions | sans objet | non | non | sans objet |
| Ordonnanceur et apprentissage | oui | oui | oui : 4 tests ; priors déplacés par deux sessions | sans objet | non | non | sans objet |
| Exécuteur et limites | oui | oui | oui : plafonds, budget, arbre tué sous Unix ; voie Windows jamais lancée | sans objet | non | non | sans objet |
| Plan pour Codex | oui | oui | en partie : écrit par deux sessions ; aucune étape lancée | sans objet | non | non | oui : 5 mesures, décompte de sites, 14 sondes (5 attendent HIP) |
| Rapport | oui | oui | oui : deux rapports | sans objet | non | non | sans objet |
| Première session réelle | sans objet | sans objet | oui : une exécution avortée, 920 s sur 1 200, 577 s sur 600 | la boucle, sans objet ; ses résultats sont des preuves dans le modèle, faites par les outils existants (règle `fma/title/negate` et sa base, 256 verdicts, 7 règles sur le DXIL, 10 propriétés) ; les portes sont des tests différentiels | non | non | oui : tout ce que porte le plan de Codex |
