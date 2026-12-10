# Les règles de VIper-Synth dans le traducteur : export, commutateur `LARP_SYNTH_RULES`, preuves et levier de l'autolab

Branche `viper/synth-link`, partie de `viper/night` à `36038d5e`, ni poussée ni fusionnée. Elle ferme la boucle VIper-Synth → VIper-Verify → Autolab que [synth.md](synth.md) laissait ouverte (sa section 8, d'après [recherche-synthese.md](recherche-synthese.md) §3.4). Une règle trouvée et prouvée par le moteur (`crates/viper-synth`) atteint le traducteur par une sélection écrite à la main et un export engendré. Elle s'applique derrière un commutateur éteint par défaut. Le DXIL qu'elle fait émettre est prouvé contre la table `vir` par la validation de [validation-traductions.md](validation-traductions.md) (`smt_tv`). Elle devient enfin un levier de l'autoréglage et de l'autolab ([../lab/autotuning.md](../lab/autotuning.md), [../lab/autolab.md](../lab/autolab.md)), qui la mettent en course programme par programme. Tout a été écrit et lancé sur le Mac de travail (z3 5.5.0, rustc 1.98.1). Rien n'a tourné sous Windows, en CI, sur WARP ni sur la RX 6700 XT.

Une preuve vaut **dans le modèle** : la console est la table `vir`, l'hôte un ensemble de libertés de D3D12 et de DXIL. Un coût est une estimation statique de `cost.rs`, jamais une vitesse. Les temps donnés sont ceux de z3, du moteur ou des campagnes du fuzzer sur le Mac, jamais ceux d'un shader. Vérifié sur le Mac avant ce document, sans erreur : `cargo tfast` (153 réussis) ; `LARP_SMT_REQUIRED=1 cargo test -p larp-shader` complet (230 réussis, 18 ignorés ; z3 limité à quatre processus par un enrobage `lockf` passé en `LARP_SMT_SOLVER`) ; `cargo test -p viper-lab -p viper-synth` (117 réussis et 4 ignorés ; 38 et 8 réussis) ; clippy, sans avertissement dans le code nouveau ou modifié (les avertissements anciens de `larp-shader` sont dans d'autres fichiers) ; `cargo check -p larp -p viper-lab -p viper-probe --tests` et `cargo check -p larp-shader --tests` pour `x86_64-pc-windows-msvc` avec les bouchons msvc.

| Commit | Message |
|---|---|
| `5b0c6993` | `feat(viper-synth): export selected registry rules as the translator's table` |
| `a2ee993a` | `feat(larp-shader): LARP_SYNTH_RULES lowers instructions by their exported rules` |
| `4e6f72ae` | `test(vir): hold DXIL bit fields to D3D11's text and prove each rule's emitted DXIL` |
| `f573c640` | `test(vir): run each rule on the host GPU and WARP over edge operands` |
| `98b7adc6` | `feat(viper-lab): synth applies counts each rule's sites by program` |
| `84d88f1b` | `feat(viper-lab): LARP_SYNTH_RULES is a lever of the tuning and autolab space` |
| `f725bd02` | `fix(vir): read the GPU test's expected value through the table's lane mask` |
| `fc4bf4ae` | `test(viper-synth): the export's console semantics are vir's table entries` |
| `0ab27ac6` | `test(viper-synth): ubfe, ibfe and bfi evaluate as D3D11's text` |

S'y ajoute le commit de documentation qui porte ce fichier.

Étiquettes, comme dans [synth.md](synth.md) :

- **[P]** prouvé dans le modèle par z3 ;
- **[Mac]** compté ou chronométré sur le Mac ; les comptes sont exacts, les temps ne sont pas reproductibles ;
- **[E]** estimation statique de `cost.rs`, qui repose sur des hypothèses sur le pilote ;
- **[H]** hypothèse non vérifiée (H1, section 5) ;
- **[D]** fait de la branche : code et tests ;
- **[I]** inférence de l'auteur ;
- **[NF]** non fait.

## 0. En bref

- **Boucle fermée** [D] : sept règles du registre, en cinq familles (`bfe`, `bfm`, `mad24`, `med3`, `mul24`), atteignent le traducteur par `selection.txt` et `viper-lab synth export`, derrière `LARP_SYNTH_RULES`, éteint par défaut.
- **Preuves** [P][Mac] : chaque règle est prouvée par le moteur, puis le DXIL que le traducteur émet vraiment est prouvé égal à la table `vir` : 220 questions, toutes prouvées.
- **H1** [P][H] : les trois lectures de `Ubfe`, `Ibfe` et `Bfi` côté modèle (interpréteur, lecteur SMT, moteur) suivent maintenant le texte de DXIL.rst et de D3D11. Reste à savoir si le validateur, WARP et le pilote AMD font de même.
- **Fuzzer** [Mac] : six portes de 20 000 programmes, aucun désaccord avec la console, lignes de verdict identiques avec et sans le commutateur.
- **Sans le commutateur** [D][Mac] : DXIL identique octet pour octet, par construction et sur 45 000 traductions comparées à la base. Seuls l'empreinte des `Options` et `SOURCES` changent, d'où une retraduction unique du cache.
- **Autolab** [D] : le commutateur est un levier de `tune` et de `autolab variants`. L'espace exact sur hôte AMD est multiplié par 7 : 4 032 points sur `viper/night`, une fois fusionnés l'arrondi f16 en une addition et la FMA exacte (2 016 sur la branche seule). Le rejeu seul choisit.
- **Coûts** [E] : six règles moins chères, une égale, en estimation statique. Aucune n'est mesurée.
- **Pas fait** [NF] : rien n'est poussé. Ni CI, ni WARP, ni RX 6700 XT, ni RGA, ni rejeu, ni A/B en jeu ; `synth applies` n'a vu que le corpus synthétique.

## 1. La boucle

| Étape | Où | Ce qu'elle établit | État |
|---|---|---|---|
| Registre | `docs/viper/nuit/synth/rules.jsonl` (`viper.rule/1`), écrit par `crates/viper-synth` | la règle est prouvée dans le modèle du moteur | [D], campagne de [synth.md](synth.md) |
| Sélection | `docs/viper/nuit/synth/selection.txt`, écrit à la main | les règles que porte le traducteur, et leur famille | [D], 7 règles |
| Export | `viper-lab synth export` → `crates/larp-shader/src/emit/synth_rules.rs` | seules passent les règles que le traducteur peut appliquer sans établir de fait | [D] |
| Commutateur | `LARP_SYNTH_RULES`, `crates/larp-shader/src/emit/synth.rs` | la règle remplace l'abaissement de son instruction | [D], éteint par défaut |
| Preuve du DXIL émis | `vir::synth_rules` (`smt_tv`) | le DXIL émis égale la table `vir` dans le modèle | [P][Mac] |
| Test GPU | `vir::synth_rules::gpu` | H1 et le DXIL émis sur WARP et sur la carte | [NF] : jamais lancé |
| Sites | `viper-lab synth applies` | les sites de chaque règle, par programme | [D], corpus synthétique seulement |
| Levier | `tune`, `autolab variants` | une famille devient une variante par programme | [D] |
| Rejeu | `autolab run` sur la RX 6700 XT | le gagnant, au temps de rejeu | [NF] |
| Options par programme | `LARP_PROGRAM_OPTIONS` ([../lab/options.md](../lab/options.md)) | le gagnant ne s'applique qu'à son programme | mécanisme existant |
| A/B en jeu | `Run-Bench.ps1`, `autolab verify` | la confirmation en jeu | [NF] |

Le coût statique ne décide de rien. Il a servi au moteur à classer ses formes et à rendre le verdict `cheaper` ou `equal` contre la forme de `lower.rs`. Le choix d'une famille pour un programme revient au rejeu de l'autolab, dont la règle de sélection ne change pas : seuls les temps de rejeu comptent. L'A/B en jeu confirme. RGA est un contrôle statique : il peut montrer qu'une famille est inerte sur ce pilote, il ne désigne pas de gagnant. La preuve et le test GPU disent si une règle est juste. Ils ne disent rien de sa vitesse.

Fichiers touchés [D] : `crates/viper-synth/src/export.rs` (nouveau), `lib.rs`, `tests.rs`, `tests/vir.rs` ; `docs/viper/nuit/synth/selection.txt` (nouveau) ; dans `crates/larp-shader`, `src/emit/synth.rs` (nouveau, écrit à la main), `src/emit/synth_rules.rs` (nouveau, engendré), `lower.rs` (le module enfant et deux crochets, 10 lignes), `options.rs`, `mod.rs` (réexporte `SYNTH_FAMILIES`, `SYNTH_RULES`, `SynthRule`), `lib.rs` (`SWITCHES`), `options_tests.rs`, `difftest/dxil.rs`, `difftest/dxil_smt.rs`, `vir/synth_rules.rs` (nouveau), `vir/mod.rs`, `src/emit/buffer_tests.rs` (deux aides rendues `pub(in crate::emit)`) ; dans `apps/viper-lab`, `src/synth.rs`, `tests.rs`, `tune/space.rs`, `tune/tests.rs`, `autolab/tests.rs`.

## 2. Le format d'export, traçabilité et révocation

### 2.1 La sélection [D]

`docs/viper/nuit/synth/selection.txt` nomme les règles que le traducteur porte, une par ligne, `<identifiant> <famille>`, avec des commentaires après `#` :

```
r-748a5004485e2094 bfe      # v_bfe_u32: (ubfe x o w)
```

L'export se lance depuis la racine du dépôt. Ses valeurs par défaut sont celles-ci, `viper-lab synth export` seul suffit :

```
viper-lab synth export --registry docs/viper/nuit/synth/rules.jsonl --selection docs/viper/nuit/synth/selection.txt --out crates/larp-shader/src/emit/synth_rules.rs
```

### 2.2 Ce qu'une règle doit être pour passer (`crates/viper-synth/src/export.rs`) [D]

Un enregistrement de genre `rule`, au statut `proved`. Sans précondition : `pre` nul, domaine « every input ». Le traducteur n'établit aucun fait, donc une règle sous précondition est refusée ; c'est le cas de la règle du masque de lanes `r-298419891f67ce24`, posée sous `n <= 64`. Sur `i32` seulement. Sa source doit être, au renommage des variables près, la sémantique entière d'une instruction console de `export::CONSOLE`. Sa cible ne doit employer que des opérations que le traducteur émet. Deux règles sélectionnées pour un même opcode sont refusées : rien ne les ordonne.

`export::CONSOLE` donne la sémantique de chaque instruction dans le langage du moteur, sources nommées dans l'ordre src0, src1, src2 :

| Opcode | Sémantique |
|---|---|
| `v_bfe_u32` | `(console.bfe_u32 x o w)` |
| `v_bfe_i32` | `(console.bfe_i32 x o w)` |
| `v_mul_u32_u24` | `(console.mul_u32_u24 a b)` |
| `v_mul_i32_i24` | `(console.mul_i32_i24 a b)` |
| `v_mad_u32_u24` | `(add (console.mul_u32_u24 a b) c)` |
| `v_med3_i32` | la chaîne de `select` du registre |
| `v_bfm_b32`, `s_bfm_b32` | `(console.shl (sub (console.shl 1:i32 a) 1:i32) b)` |

La correspondance est une unification structurelle avec une bijection des variables (`operands`) : ni les noms ni l'ordre des variables de l'enregistrement ne comptent. Le test `the_instructions_of_the_export_are_vir_table_s` (`crates/viper-synth/tests/vir.rs`) tient chaque entrée de `CONSOLE` contre l'entrée de la table `vir` de chaque opcode qu'elle nomme, sur 2 000 tuples tirés d'une graine (valeurs spéciales puis aléatoires) : toutes égales [Mac].

La cible est compilée en pas postfixes : `Src(k)`, `K(u32)`, `Op(Bin::...)` pour les opérations LLVM `add sub mul and or xor shl lshr ashr`, et `Dx(opcode, arité)` pour les `dx.op` IMax 37, IMin 38, UMax 39, UMin 40 (`binary.i32`), UMad 49, Ibfe 51, Ubfe 52 (`tertiary.i32`) et Bfi 53 (`quaternary.i32`). Le moteur écrit `ubfe`, `ibfe` et `bfi` dans l'ordre (valeur, décalage, largeur[, base]) ; l'export les remet dans celui de DXIL, (largeur, décalage, valeur[, base]).

### 2.3 Le fichier engendré [D]

`crates/larp-shader/src/emit/synth_rules.rs` porte `FAMILIES` (triées, sans doublon) et `RULES`. Chaque règle a, dans cet ordre : `id`, `family`, `problem`, `opcodes`, `operands`, `source`, `target`, `steps`, `domain`, `assumptions`, `proved`, `provenance`. `assumptions` reçoit les lignes H1 que l'export ajoute pour `ubfe`, `ibfe` et `bfi`, plus les hypothèses console du registre (aucune ici). `proved` nomme les modèles où le registre donne la règle prouvée : « denormals kept, NaN payload free ». `provenance` vaut « viper-synth 0.1.0, semantics 4a81ee049560, 2026-12-10, Z3 version 5.5.0 - 64 bit ». Une entrée :

```rust
    Rule {
        id: "r-748a5004485e2094",
        family: "bfe",
        problem: "int/bfe-u32",
        opcodes: &["v_bfe_u32"],
        operands: &["x", "o", "w"],
        source: "(console.bfe_u32 x o w)",
        target: "(ubfe x o w)",
        steps: &[Src(2), Src(1), Src(0), Dx(52, 3)],
        domain: "every input",
        assumptions: &["H1: DXIL Ubfe is D3D11's ubfe (DXIL.rst)"],
        proved: &["denormals kept, NaN payload free"],
        provenance: "viper-synth 0.1.0, semantics 4a81ee049560, 2026-12-10, Z3 version 5.5.0 - 64 bit",
    },
```

Les règles sont triées par (famille, premier opcode, identifiant). Le fichier est disposé comme rustfmt le ferait (`max_width` 100, `array_width` 60) : `rustfmt --check` passe dessus (vérifié). C'est un fichier source du traducteur : il entre dans `larp_shader::SOURCES`, donc dans la clé du cache de shaders ([cache.md](cache.md)). La fusion de la branche coûtera une retraduction.

### 2.4 Fraîcheur et révocation [D]

Trois tests de `viper-synth` tiennent l'export. `export::tests::the_translators_rules_are_a_fresh_export` échoue si le fichier versionné n'est pas exactement l'export du registre et de la sélection versionnés : on ne peut pas modifier l'un sans l'autre. `a_rule_left_out_of_the_selection_leaves_the_table` : retirer une ligne de la sélection retire la règle du traducteur, et une sélection vide donne une table vide. C'est la révocation : une ligne effacée, un export, un commit. `only_proved_rules_over_every_input_of_an_instruction_are_taken` : une base, une règle sous précondition, une règle à un opérande constant (`mul-u32-u24-by-12`), un identifiant inconnu et un opcode en double sont refusés, chacun avec sa raison.

## 3. Le commutateur `LARP_SYNTH_RULES`

**Syntaxe** [D]. `all`, ou des familles jointes par `+` (aussi par `,` dans l'environnement). Les noms inconnus sont ignorés. Non posé, `off`, `0`, `1`, `ALL` ou `nope` se lisent « aucune famille ». Le défaut est éteint. Le `+` vient de `LARP_PROGRAM_OPTIONS` : une valeur n'y peut pas contenir de virgule.

**Réglage canonique** [D]. `Options::settings` écrit `off`, ou les familles dans l'ordre de `FAMILIES` jointes par `+`. `all` se lit comme la liste entière : `all` et `bfe+bfm+mad24+med3+mul24` sont un seul point de l'espace.

**Où il vit** [D]. Dans `larp_shader::SWITCHES`, entre `LARP_SHADER_OPT` et `LARP_WAVE_FLOW` ; dans `Options` (champ, `from_vars`, `settings`) ; lu par l'accesseur `synth::families()`, qui prend la portée d'abord, sinon un `OnceLock` de l'environnement. `synth.rs` est un module enfant de `lower.rs`, pour l'état de l'émetteur.

**Les crochets** [D]. Dix lignes dans `lower.rs`. `integer()`, qui abaisse toutes les instructions entières VALU, demande d'abord `self.synthesised(name, s)?`. Le chemin de l'ALU scalaire demande la même chose avant son `match`. Commutateur éteint, `rule()` rend `None` avant toute lecture de source : rien n'est émis, le DXIL est celui d'avant.

**Conséquences** [D]. Le texte canonique des réglages gagne la ligne `LARP_SYNTH_RULES=off` : chaque `Options::digest` change une fois. Le test `the_settings_of_no_switch_and_no_host_read_as_they_did` est mis à jour exprès. Les réglages des anciens paquets se lisent toujours : un nom absent prend son défaut. Les `host_values` de la clé du cache hachaient déjà la valeur brute de chaque nom posé de `SWITCHES`. `SOURCES` change une fois, par les nouveaux fichiers (section 2.3).

**Tests** [D][Mac]. `options_tests` gagne un programme de corpus, `integer` (`v_mul_u32_u24`, `v_mul_i32_i24`, `v_mad_u32_u24`, `v_bfe_u32`, `v_bfe_i32`, `v_med3_i32`, `v_bfm_b32`, `s_bfm_b32`). Les cas `LARP_SYNTH_RULES=all` (hôte simple et RDNA 2) et `=med3` le changent ; `=off` ne change rien. Chaque cas tourne aussi dans son propre processus : mêmes octets. `every_switch_reaches_its_accessor` relit `all` et `med3`.

**Par programme**. Un gagnant de l'autolab s'applique à son seul programme par `LARP_PROGRAM_OPTIONS` ([../lab/options.md](../lab/options.md)). Une ligne de `program-options.txt` :

```
0123456789abcdef LARP_SYNTH_RULES=bfe+med3
```

## 4. Les règles appliquées et leurs preuves

### 4.1 La sélection : 7 règles, 5 familles

| Famille | Règle | Problème | Opcodes | Cible | Règle, DXIL / VALU [E] | Forme de `lower.rs`, DXIL / VALU [E] | Verdict statique | H1 |
|---|---|---|---|---|---|---|---|---|
| bfe | `r-748a5004485e2094` | `int/bfe-u32` | `v_bfe_u32` | `(ubfe x o w)` | 1 / 1 | 9 / 9 | `cheaper` | oui |
| bfe | `r-9f0854ba0c1fa8bf` | `int/bfe-i32` | `v_bfe_i32` | `(ibfe x o w)` | 1 / 1 | 16 / 15 + 1 SALU | `cheaper` | oui |
| bfm | `r-ae1116dad96e3a7c` | `int/bfm` | `v_bfm_b32`, `s_bfm_b32` | `(bfi 0xffffffff b a 0)` | 1 / 2 | 5 / 5 | `cheaper` | oui |
| mad24 | `r-4eabd9491b287e8c` | `int/mad-u32-u24` | `v_mad_u32_u24` | `(umad (and a 0xffffff) (and b 0xffffff) c)` | 3 / 1 | 6 / 2 | `cheaper` | non |
| med3 | `r-798b52f5ca6fd253` | `int/med3-i32` | `v_med3_i32` | `(smin (smax a b) (smax c (smin a b)))` | 4 / 4 | 8 / 8 | `cheaper` | non |
| mul24 | `r-47943f5a309021cb` | `int/mul-u32-u24` | `v_mul_u32_u24` | `(mul (and a 0xffffff) (and b 0xffffff))` | 3 / 1 | 5 / 1 | `cheaper` | non |
| mul24 | `r-73c114154e2f38d9` | `int/mul-i32-i24` | `v_mul_i32_i24` | `(mul (ibfe a 0 24) (ibfe b 0 24))` | 3 / 1 | 5 / 1 | `equal` (3 temporaires vivants contre 2) | oui |

Les coûts sont ceux de `cost.rs` [E] ; leurs règles d'estimation sont dans [synth.md](synth.md) §2.5 et le verdict statique au §2.6. Un verdict `cheaper` n'est pas une accélération, et le pilote replie peut-être déjà les formes de `lower.rs` : seuls RGA puis le rejeu le diront (section 11).

Temps de preuve du moteur, inscrits au registre (z3, modèle « denormals kept, NaN payload free ») [P][Mac] : `bfe-u32` 275 ms, `bfe-i32` 406 ms, `bfm` 30 ms, `mad-u32-u24` 21 ms, `med3-i32` 96 ms, `mul-u32-u24` 27 ms, `mul-i32-i24` 19 ms.

`s_bfm_b32` est couvert parce que sa sémantique est celle de `v_bfm_b32` : la table `vir` a les deux, et le générateur du fuzzer produit `s_bfm_b32`, pas `v_bfm_b32`. Le chemin scalaire rend la main tôt, après avoir posé la destination : `s_bfm_b32` n'écrit pas SCC (`ir.rs`, `writes_scc` : la racine `bfm` n'y est pas).

### 4.2 La preuve du DXIL émis : `vir::synth_rules::each_rule_is_proved_on_the_dxil_it_makes` [P][Mac]

La preuve du moteur porte sur sa propre cible. Celle-ci porte sur le DXIL que le traducteur livré émet vraiment, avec ses opérandes et ses constantes en ligne.

Pour chaque règle et chaque opcode qu'elle couvre, les programmes sont les formes que donne `smt_forms` (forme naturelle, forme à première source scalaire ; la forme SOP2 pour `s_bfm_b32`), plus une forme à constantes en ligne pour les instructions vectorielles (par exemple `v_bfe_u32 v8, v1, 8, 24` et `v_bfm_b32 v8, 12, v1`). Cela fait 22 programmes. Chacun est traduit dans `with_options(LARP_SYNTH_RULES=<famille>)` sur deux modèles d'hôte : simple, et AMD RDNA 2 à vagues de 64. Le test exige d'abord que le DXIL diffère de la traduction commutateur éteint, preuve que la règle a joué. Puis `smt_tv::check` le valide contre la table `vir` sous cinq instanciations ([validation-traductions.md](validation-traductions.md) §1.4) : `kept` (MODE gardé, hôte D3D aux dénormaux gardés), `flushed` (MODE du titre, hôte vidé), l'hôte strict de chacune des deux, et `per operation` (le `any` de DXIL). Les sorties sont entières et se comparent comme mots.

22 × 2 × 5 = 220 questions, toutes prouvées. Une question prend de 21 à 212 ms ; celles de `bfe` environ 150 à 210 ms, les autres environ 25 à 140 ms. Le test entier, avec les autres du module, prend environ 17 s, z3 limité à quatre processus à la fois. Ce sont des temps de z3 sur le Mac.

Ces preuves lisent `Ubfe`, `Ibfe` et `Bfi` comme le texte de D3D11 (section 5) : pour `bfe`, `bfm` et `v_mul_i32_i24`, elles valent sous H1.

### 4.3 Ce qui n'est pas couvert, et pourquoi [NF]

`v_mad_i32_i24` et `v_med3_u32` n'ont aucune règle au registre. `v_bfi_b32` (`r-fe2c82f6c79d79d2`, `cheaper`, 3 / 1 contre 4 / 3 [E]) et `v_min3_u32` (`r-ae6764c43bc834ea`, `cheaper`, 2 / 2 contre 4 / 4 [E]) sont des règles prouvées dont les instructions sont hors de la liste de cette tâche. Les ajouter demande une entrée de `CONSOLE` et une ligne de sélection chacune ; ce n'est pas fait, pour garder le levier à sept valeurs. Les masques de `v_mbcnt` sont sous la précondition `n <= 64`, que le traducteur n'établit pas. La règle `|k| >= 1` du produit legacy par une constante est flottante, repose sur les hypothèses C2 et C3, et demanderait au traducteur de tester une constante : pas tentée. `v_bfe_u32 x, 8, 4` est subsumée par la règle générale.

## 5. H1 : les champs de bits de DXIL

H1 dit que `Ubfe`, `Ibfe` et `Bfi` de DXIL ont la sémantique de D3D11 ([synth.md](synth.md) §2.4). Quatre des sept règles en dépendent (tableau 4.1) : les deux de `bfe`, celle de `bfm` et celle de `v_mul_i32_i24`. Cette branche a rassemblé les textes, tenu les trois lectures du modèle à ces textes, et écrit le test qui tranchera sur WARP et la carte.

### 5.1 Ce que disent les textes

Lus le 10 décembre 2026. La table des opcodes de [DXIL.rst](https://github.com/microsoft/DirectXShaderCompiler/blob/main/docs/DXIL.rst) donne Ibfe 51 et Ubfe 52 (extraction d'un champ de bits, signée et non signée), Bfi 53, IMad 48, UMad 49, IMax 37, IMin 38, UMax 39 et UMin 40. Ses sections sur Ubfe, Ibfe et Bfi reprennent le pseudo-code des pages de référence de l'assembleur du shader model 5 de D3D11 : [ubfe](https://learn.microsoft.com/windows/win32/direct3dhlsl/ubfe--sm5---asm-), [ibfe](https://learn.microsoft.com/windows/win32/direct3dhlsl/ibfe--sm5---asm-), [bfi](https://learn.microsoft.com/windows/win32/direct3dhlsl/bfi---sm5---asm-).

En substance, pour l'extraction : la largeur et le décalage sont les 5 bits bas de src0 et src1. Une largeur nulle donne 0. Si largeur plus décalage reste sous 32, la valeur src2 est décalée à gauche de 32 moins (largeur + décalage), puis à droite de 32 moins la largeur, logiquement pour `ubfe`, arithmétiquement pour `ibfe`. Sinon, src2 est simplement décalée à droite du décalage. Pour l'insertion : le masque couvre `largeur` bits à partir du bit `décalage`, tronqué à 32 bits ; le résultat prend src2 décalée de `décalage` sous le masque, et src3 hors du masque. UMad vaut a × b + c ; IMax, IMin, UMax et UMin sont le maximum et le minimum signés et non signés.

Ce que cela donne pour la console : le champ de `v_bfe_u32` qui dépasse le bit 31 est la seconde branche de D3D, le simple décalage. `v_bfe_i32` étend alors le signe depuis le bit 31, comme le fait le décalage arithmétique de D3D. Une largeur nulle donne 0 des deux côtés.

### 5.2 Les trois lectures du modèle tenues au texte [D][Mac]

**L'interpréteur de référence** (`difftest/dxil.rs`) n'avait ni `Ubfe`, ni `Ibfe`, ni `Bfi`. Ils sont ajoutés (`bfe`, `bfi`), avec la classe `("quaternary", 53)`. Le test `vir::synth_rules::dxil_bit_fields_and_integer_operations_are_the_d3d11_text` le compare à une transcription littérale du texte, où les décalages de D3D lisent 5 bits. Largeurs et décalages : 0 à 40, puis 63, 64, `0x7fffffff`, `0xffffffe0`, `0xffffffff` (46 valeurs chacun), sur 8 mots. Cela fait 33 856 comparaisons de `bfe` et 50 784 de `bfi`, plus IMax, IMin, UMax et UMin sur 64 paires et UMad et IMad sur 512 triplets : toutes égales.

**Le lecteur symbolique** (`difftest/dxil_smt.rs`), celui de `smt_tv`, n'avait ni UMad, ni IMad, ni `Ubfe`, `Ibfe` ou `Bfi`. Ils sont ajoutés (`bfe_term`, `bfi_term`), et l'interpréteur replie les constantes. Le test `the_smt_bit_fields_are_the_interpreters` pose 2 904 termes clos (11 × 11 largeurs et décalages × 8 mots, pour `ubfe`, `ibfe` et `bfi`) et z3 les prouve égaux aux valeurs de `dxil.rs` en une seule question, en 99 ms [P][Mac].

**L'évaluateur du moteur** (`crates/viper-synth`, `eval.rs`) : le test `tests::the_bit_field_operations_are_d3d11_s` le tient contre la même transcription pour `ubfe`, `ibfe` et `bfi` (45 × 45 champs × 6 mots × 2 bases). `encode.rs` reste tenu contre `eval.rs` par le test existant, plus de 20 000 comparaisons.

Les trois lectures de `Ubfe`, `Ibfe` et `Bfi` côté modèle (moteur, interpréteur, lecteur SMT) sont donc le texte de DXIL.rst et de D3D11. Avant cette branche, ni l'interpréteur ni le lecteur SMT ne les connaissaient (section 7).

### 5.3 Ce qui reste hypothèse [H]

H1 proprement dite : que la chaîne réelle traite ces opérations comme le texte. Elle passe par trois maillons : le validateur de dxc, le JIT de WARP et le pilote AMD (`amdxc64`). Le test GPU de la section 6 le vérifie : en CI sur WARP, et sur le PC du propriétaire sur la RX 6700 XT. Cette jambe matérielle est la **sonde P-H1**. Un cas faux arrête la famille concernée (section 11, étape 1).

## 6. Le test WARP et matériel

`vir::synth_rules::gpu::each_rule_runs_on_the_host_gpu_as_the_table_says`, sous `cfg(windows)` [D].

Pour chaque règle et chaque opcode, l'instruction lit `v1`, `v2`, `v3` (les constantes racines) et écrit `v0`. La forme scalaire est `s_bfm_b32 s20, s0, s1` puis `v_mov_b32 v0, s20`. Le programme est traduit par `buffer_tests::gpu::build_valu_cs` sous la famille, sur un modèle d'hôte AMD ; cette aide lance le validateur DXIL quand elle trouve `dxil.dll`. Le test exige que le DXIL diffère de celui du commutateur éteint. Il lance ensuite un dispatch par tuple, par `run_cases`, sur l'adaptateur matériel et sur WARP, ceux qui sont présents, et compare bit pour bit à `vir::interp::pure` de l'entrée de table. Le commit `f725bd02` lit la valeur attendue à travers le masque de lanes de l'entrée.

Les tuples sont toutes les combinaisons de 12 bords : `0, 1, 8, 24, 31, 32, 33, 0xffffff, 0x1000000, 0x7fffffff, 0x80000000, 0xffffffff`. Cela donne 1 728 tuples pour une instruction à trois opérandes et 144 pour une à deux, soit 7 488 dispatches par backend. Le test `the_edges_are_those_the_rules_need` vérifie que la grille contient une largeur nulle, décalage plus largeur au moins 32, des décalages d'au moins 32, et des mots tout à un.

Le test tourne dans le job Windows de la CI (`cargo test --workspace`, sans être ignoré). **Il n'a pas encore tourné**, rien n'étant poussé. Il est vérifié au typage pour `x86_64-pc-windows-msvc` sur le Mac ; une erreur plantée exprès a montré que la vérification atteint le module. Sur le PC du propriétaire, la jambe matérielle tourne sur la RX 6700 XT :

```powershell
cargo test -p larp-shader --lib vir::synth_rules::gpu -- --nocapture
```

Le test imprime une ligne par règle et par opcode, `<règle> <opcode>: N cases, M wrong` ; chaque écart nomme son backend (`hardware` ou `warp`). Un appareil absent donne `no SM 6.6 <hardware|warp> device (...); skipped` : sur le PC du propriétaire, cette ligne ne doit pas apparaître pour `hardware`.

## 7. Les portes du fuzzer

Campagne de `difftest`, générateur `full`, passes par défaut, en release sur le Mac :

```
LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_GATE=LARP_SYNTH_RULES=<famille> cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

Lancée au commit `fc4bf4ae`. Le JSON de la campagne porte « (changed) » : la seule modification non validée était un test de `viper-synth`, rien de `larp-shader`. Graines à partir de `0x100000000`, la première du générateur `full`. Chaque campagne fait deux processus, passes par défaut et passes par défaut plus la famille : 40 000 jugements en environ 55,5 s, soit 721 par seconde [Mac]. Ce sont des temps de campagne, pas de shader.

| Porte | Programmes | Traductions que le commutateur change | Programmes dont le module appelle le `dx.op` de la règle | Comparés | Désaccords | Constats ajoutés | Refusés par le traducteur (comme sans) | Non pris en charge par `dxil.rs` |
|---|---|---|---|---|---|---|---|---|
| bfe | 20 000 | 2 075 | Ibfe (51) 800, Ubfe (52) 818 | 19 007 | 0 | 0 | 993 | 0 |
| bfm | 20 000 | 519 | Bfi (53) 225 (`s_bfm_b32` seulement : le générateur ne fait pas de `v_bfm_b32`) | 19 007 | 0 | 0 | 993 | 0 |
| mad24 | 20 000 | 1 008 | UMad (49) 743 | 19 007 | 0 | 0 | 993 | 0 |
| med3 | 20 000 | 1 142 | IMax (37) 856, IMin (38) 856 | 19 007 | 0 | 0 | 993 | 0 |
| mul24 | 20 000 | 1 993 | Ibfe (51) 774 (`mul_i24` ; `mul_u24` n'a pas de `dx.op` : `and`, `mul`) | 19 007 | 0 | 0 | 993 | 0 |
| all | 20 000 | 5 742 | IMax/IMin 856, Bfi 225, UMad 743, Ibfe 1 530, Ubfe 818 | 19 007 | 0 | 0 | 993 | 0 |

La troisième colonne est plus grande que la quatrième : elle compare le texte du module, dont les numéros d'instruction suivent l'ordre de création. Une règle dont le résultat est mort, que les passes retirent, change ce texte sans laisser d'appel [I] ; pour `mul24`, `v_mul_u32_u24` change aussi le module sans aucun `dx.op`. Les lignes de verdict sont identiques entre la colonne par défaut et celle de la porte, dans chaque campagne : 1 701 programmes pleinement d'accord, 12 612 d'accord sous un choix d'hôte seulement, 4 694 en partie ; 228 084 exécutions, dont 196 043 exactes. Avant cette branche, `dxil.rs` n'exécutait ni `Ubfe`, ni `Ibfe`, ni `Bfi`, et `dxil_smt.rs` ne lisait pas UMad. Sans le travail sur l'interpréteur (section 5.2), la porte aurait déclaré ces programmes non pris en charge.

**Effets de bord** dans les décisions du compte rendu, les deux colonnes comparées. Ils touchent 1 à 5 programmes sur 20 000 par porte. Avec `bfe`, deux branches comptées uniformes deviennent divergentes (modèle de divergence) et il y a un phi de plus. Avec `bfm`, `mad24` ou `mul24`, un produit fusionné de moins est « replié » (1 871 → 1 870 ; avec `all`, 1 868) et un de plus est « produit fusionné en FMad ». Avec `all`, les branches uniformes passent de 13 962 à 13 959.

Inférence [I], non vérifiée programme par programme : les analyses propres du traducteur perdent une borne ou une constante que la forme de base leur donnait. `bitcode.rs` `u32_upper_bound` connaît `lshr`, `shl`, `and`, `add`, `mul` et UMin, mais ni `Ubfe`, ni `Ibfe`, ni `Bfi`, ni UMad, ni IMax et IMin. Les passes de nettoyage replient les opérations LLVM sur constantes, pas les appels `dx.op`. Ces programmes restent d'accord avec la console ; l'effet sur le temps, c'est au rejeu de le dire. Suite possible [NF] : apprendre les `dx.op` des règles à `u32_upper_bound` et au replieur de constantes.

## 8. Sortie identique sans le commutateur

**Par construction** [D]. Sans famille allumée, `rule()` rend `None` avant toute lecture de source, et rien d'autre n'a changé dans l'abaissement.

**Mesuré entre builds** [Mac], en release. D'un côté la base `viper/night` `36038d5e`, sources tirées par `git archive` et construites à part. De l'autre cette branche, `larp-shader` tel qu'au commit `fc4bf4ae`. Le test `the_digests_of_the_seeds` prend le BLAKE3 du DXIL que fait `emit`, reprises comprises, sur trois modèles d'hôte : simple, RDNA 2 à vagues de 64, vagues de 32. `LARP_SYNTH_RULES` non posé, 5 000 graines de chaque générateur (`classic`, `full`, `swarm`) : 45 000 traductions, 0 différence. Les mêmes graines avec `LARP_SYNTH_RULES=all` sur cette branche : 4 773 programmes changent (`classic` 1 618, `full` 1 441, `swarm` 1 714 ; 14 308 traductions sur 45 000). L'identité couvre donc des programmes qui contiennent les instructions des règles.

**Tests existants** [D][Mac]. Les tests à empreintes épinglées passent sans changement : `bytes_are_as_before_without_the_new_switches` dans `difftest`, `bytes_are_as_before_with_the_switch_off` dans `scalar_tests`. Le corpus des options compte maintenant 18 programmes, avec `integer`. La portée et un processus traduisent pareil sous chaque cas, et `LARP_SYNTH_RULES=off` ne change rien.

**Ce qui n'est pas identique** [D]. `Options::canonical()` et `digest()`, qui ont une ligne de plus (section 3). `larp_shader::SOURCES`, par les nouveaux fichiers source. Le cache de shaders retraduit donc une fois, vers le même DXIL ([cache.md](cache.md)).

## 9. Autolab et autoréglage

**Le levier** [D]. `apps/viper-lab/src/tune/space.rs` ajoute `LARP_SYNTH_RULES`, de valeurs `off` (défaut), `bfe`, `bfm`, `mad24`, `med3`, `mul24` et `all`, toutes marquées exactes. Pour `bfe`, `bfm`, `mul24` et `all`, une note dit que la règle est prouvée dans le modèle et repose sur `Ubfe`, `Ibfe` et `Bfi` tels que D3D11 les définit (H1). Le test `the_synthesised_rules_are_searched_by_family` vérifie que les valeurs sont `off`, les `FAMILIES` du traducteur, puis `all`.

**La taille de l'espace** [D]. Sur la branche seule : espace exact sur hôte AMD 288 → 2 016 points ; étude inexacte 4 320 → 30 240 ; hôte non AMD 96 → 672. Sur `viper/night`, avec l'arrondi f16 en une addition et la FMA exacte fusionnés : 4 032 points exacts, 40 320 en étude inexacte, 1 344 sur hôte non AMD. Pour `autolab variants`, par paquet : 4 032 points, dont 1 344 laissés de côté (`LARP_AMD_WIDEN=all`) et 2 688 traduits, contre 192 au commit de la campagne 17. Le temps de ces traductions n'est pas mesuré.

**L'ordre des variantes** [D]. Les familles viennent avant `all`. Un programme qu'une seule famille change reçoit cette famille comme variante : le plus petit changement, premier dans l'ordre de l'espace. `all` n'apparaît que là où il fait un DXIL qu'aucune famille seule ne fait. Le test `the_synthesised_rules_are_variants_by_family`, sur des paquets console synthétiques, le montre. Le programme `median` (`v_med3_i32`, `v_med3_u32`) a pour seule variante du commutateur `LARP_SYNTH_RULES=med3`. Le programme `products` (deux `mul24`, deux `mad24`) a `mad24`, `mul24` et `all`.

**La règle de sélection** ne change pas : les temps de rejeu seuls ([../lab/autolab.md](../lab/autolab.md), « La règle de sélection »).

## 10. Généralisation : `viper-lab synth applies`

```
viper-lab synth applies <fichiers ou dossiers du dump> [--out DIR]
```

La commande décode chaque programme console (`dump::programs`, `gfx10::decode`). Elle compte, par règle, les instructions dont la règle couvre l'opcode. Chaque règle est inconditionnelle : motif trouvé veut dire précondition remplie. Elle imprime une table par règle (sites, programmes), puis les programmes à sites, triés par sites, avec leurs sites par famille. Elle écrit `applies.json` : `kind` `synth.applies`, `not_decoded`, `rules` (`id`, `family`, `opcodes`, `sites`, `programs`) et `programs` (`program`, `sites`, `rules` en `{id: n}`). Test : `the_rules_sites_are_counted_by_rule_and_program` [D].

**Sur le corpus synthétique du laboratoire** [Mac] : 9 programmes (`scale_8`, `scale_9`, `masked`, `uniform`, `lane_loop`, `first_lane`, `bit_fields`, `products`, `median`), obtenus par `VIPER_LAB_DUMP=... cargo test -p viper-lab the_synthetic_programs_as_a_dump -- --ignored`. Les 9 sont décodés. Sites : `bfe-i32` 1, `bfe-u32` 2, `bfm` 2 (un `v_bfm_b32`, un `s_bfm_b32`), `mad24` 2, `med3` 1, `mul-i32-i24` 1, `mul-u32-u24` 1. Programmes à sites : `bit_fields` 5 (`bfe`=3, `bfm`=2), `products` 4 (`mad24`=2, `mul24`=2), `median` 1 (`med3`=1 ; son `v_med3_u32` ne compte pour rien) ; les six autres 0. Ces comptes ne disent rien du titre.

**Non lancé sur le dump** [NF] : le dump est sur le PC du propriétaire.

**Le même dump synthétique traduit** [Mac], build de debug : `viper-lab translate --strategies-file synth-strategies.txt --strategy base --strategy synth-bfe ... --strategy synth-all --emit`. Chaque stratégie traduit les 9 programmes. Seuls les programmes à sites changent : `bit_fields` pour `bfe` et `bfm`, `products` pour `mad24` et `mul24`, `median` pour `med3`, les trois pour `all`. Les six autres sont, octet pour octet, ceux de `base` sous chaque famille. Comptes d'instructions DXIL, statiques, lus dans `dxil.json` (un compte DXIL n'est pas un coût) :

| Programme | `base` | Famille seule | `all` |
|---|---|---|---|
| `bit_fields` | 52 | `bfe` 47, `bfm` 48 | 41 |
| `products` | 51 | `mad24` 47, `mul24` 49 | 44 |
| `median` | 50 | `med3` 46 | 46 |
| corpus entier | 401 | | 379 |

Les octets du DXIL augmentent, de 24 340 à 24 528 avec `all`, par les déclarations des `dx.op`. À noter pour la procédure : `--strategy` choisit, `--strategies-file` ne fait que définir. Il faut nommer chaque stratégie.

## 11. Ce que l'autolab et la RX 6700 XT doivent mesurer, et les commandes

Quatre questions, dans cet ordre. H1 tient-elle sur la carte (sonde P-H1) ? Une famille change-t-elle l'ISA du pilote sur les programmes chauds, ou le pilote replie-t-il déjà la forme de `lower.rs` (RGA, statique) ? Une variante gagne-t-elle au rejeu (seul juge) ? Le gain tient-il en jeu (A/B) ? Une famille qui échoue à une question ne passe pas à la suivante.

Procédure pour Codex, sur le PC du propriétaire, dans PowerShell, depuis la racine du dépôt, tout au même commit. `$W` est un dossier de campagne hors du dépôt ; `D:\viper-captures` est un exemple.

**Étape 0. Construire.** Le build release de `viper-lab` et `viper-probe`, le build de diagnostic pour la capture :

```powershell
cargo build --release -p viper-lab -p viper-probe
cargo build --profile diag -p larp --features diagnostics
$P = ".\target\release\viper-probe.exe"
$lab = ".\target\release\viper-lab.exe"
$W = "D:\viper-captures"
```

Le paquet release est celui de [../lab/autolab.md](../lab/autolab.md) : pris à `C:\larp-dev`, sinon ajouter `--package <dossier>` à `autolab run`.

**Étape 1. H1 sur la carte (sonde P-H1).** Lance le test GPU sur la RX 6700 XT et sur WARP :

```powershell
cargo test -p larp-shader --lib vir::synth_rules::gpu -- --nocapture
```

Rapporter les lignes `<règle> <opcode>: N cases, 0 wrong`, et vérifier qu'aucune ligne `no SM 6.6 hardware device (...); skipped` n'apparaît. Au moindre cas faux : s'arrêter, rapporter les lignes d'écart, et ne rien lancer de la suite pour cette famille.

**Étape 2. Les sites sur le vrai dump**, puis le croisement avec l'ensemble chaud :

```powershell
& $lab synth applies <dossier du dump> --out $W\synth
& $lab cardtimes <play.log d'une partie faite avec LARP_CARD_TIMES=1> --out $W\cardtimes
```

`applies.json` est dans `$W\synth`. Garder les programmes de calcul chauds qui ont des sites. Le rang par millisecondes de carte × sites n'est qu'un guide, jamais une décision.

**Étape 3. Contrôle statique par RGA**, famille par famille, sur l'ensemble chaud. Écrire le fichier de stratégies, traduire, passer chaque dossier à RGA avec le `amdxc64.dll` installé, puis faire le rapport :

```powershell
@"
synth-bfe: LARP_SYNTH_RULES=bfe
synth-bfm: LARP_SYNTH_RULES=bfm
synth-mad24: LARP_SYNTH_RULES=mad24
synth-med3: LARP_SYNTH_RULES=med3
synth-mul24: LARP_SYNTH_RULES=mul24
synth-all: LARP_SYNTH_RULES=all
"@ | Set-Content $W\synth-strategies.txt
& $lab translate <fichiers .cdxil de l'ensemble chaud> --out $W\rga --strategies-file $W\synth-strategies.txt --strategy base --strategy synth-bfe --strategy synth-bfm --strategy synth-mad24 --strategy synth-med3 --strategy synth-mul24 --strategy synth-all --emit
$strategies = "base", "synth-bfe", "synth-bfm", "synth-mad24", "synth-med3", "synth-mul24", "synth-all"
foreach ($s in $strategies) { & $lab backend rga $W\rga\$s --rga <rga.exe> --amdxc <amdxc64.dll installé> --jobs 4 }
& $lab report $W\rga\base $W\rga\synth-bfe $W\rga\synth-bfm $W\rga\synth-mad24 $W\rga\synth-med3 $W\rga\synth-mul24 $W\rga\synth-all --out $W\rga
```

Sans `--rga`, la commande prend la variable `RGA`, sinon `rga` dans le `PATH` (`apps/viper-lab/src/rga.rs`). De ces commandes, seule `translate` a été vérifiée, sur le dump synthétique, sur le Mac (section 10). Lire, par famille et contre `base` : les comptes d'instructions (VALU, SALU), les VGPR, les SGPR, le scratch. Une famille dont l'ISA égale celle de `base` sur chaque programme est inerte sur ce pilote : le pilote replie déjà la forme de `lower.rs`. La noter ; elle n'a pas besoin de rejeu. Un chiffre statique n'est jamais un verdict.

**Étape 4. Rejeu de l'autolab.** Capturer les paquets des programmes chauds à sites comme à l'étape 3 de [../lab/autolab.md](../lab/autolab.md), puis lancer le rejeu :

```powershell
$env:LARP_RECORD = "<hash1>:p,<hash2>:p"
$env:LARP_RECORD_PACKAGES_DIR = "$W\captures"
$env:LARP_CARD_TIMES = "1"
# jouer avec le build de diagnostic jusqu'à la scène voulue
& $lab cardtimes <play.log de cette partie> --out $W\cardtimes
Remove-Item Env:LARP_RECORD, Env:LARP_RECORD_PACKAGES_DIR, Env:LARP_CARD_TIMES
& $lab autolab run $W\captures --probe $P --out $W\autolab --card-times $W\cardtimes\cardtimes.json --seed 7
```

Les variantes comprennent désormais `LARP_SYNTH_RULES=<famille>`, et `all` là où il diffère. Un gagnant ne l'est que par les temps de rejeu : l'intervalle de B/A sous 1 − delta dans chaque processus, et un A/A équivalent.

**Étape 5. A/B en jeu pour les gagnants.** Lancer, copiées telles quelles, les trois commandes de la fin de `$W\autolab\autolab.md` : une passe d'échauffement du côté B, 8 rondes A/B dans un ordre tiré de la graine 7, puis `autolab verify` ([../lab/autolab.md](../lab/autolab.md), étape 5, en donne la forme). Les lignes de `program-options.txt` ont la forme :

```
<hash> LARP_SYNTH_RULES=med3  # digest ...
```

**Étape 6. Rapporter** `applies.json`, le rapport RGA, `autolab.md` et `autolab.json`, `program-options.txt`, `runs.jsonl`, `verify.md` et `verify.json`, et les lignes de la sonde P-H1. Jamais un paquet, un blob ou un DXIL.

Le coût : l'espace exact compte maintenant 4 032 points sur AMD (sur `viper/night`), et l'autolab traduit 2 688 variantes par paquet, contre 192 au commit de la campagne 17 (section 9). Le temps que cela prend n'est pas mesuré.

## 12. Ce qui n'est pas fait

- Rien n'est poussé : la CI n'a pas tourné, le test WARP non plus, et la RX 6700 XT n'a rien exécuté. La sonde P-H1 attend.
- Aucune session RGA, aucun rejeu, aucun A/B en jeu. Aucun verdict `cheaper` n'est confirmé hors de l'estimation, et l'on ne sait pas si le pilote replie déjà les formes de `lower.rs`.
- `viper-lab synth applies` n'a pas tourné sur le dump du propriétaire : aucun compte de sites du titre.
- Aucune famille n'est allumée par défaut, et aucune ne doit l'être avant un rejeu gagné et confirmé en jeu.
- Règles non portées : `v_mad_i32_i24` et `v_med3_u32` (aucune règle au registre) ; `v_bfi_b32` et `v_min3_u32` (prouvées, mais ni entrée de `CONSOLE` ni ligne de sélection) ; les masques de `v_mbcnt` (précondition) ; la règle `|k| >= 1` du produit legacy (pas tentée). Le traducteur n'établit aucun fait, donc aucune règle sous précondition ne peut passer.
- `u32_upper_bound` et le replieur de constantes ne connaissent pas les `dx.op` des règles (section 7).
- Le temps des 2 688 traductions par paquet de l'autolab n'est pas mesuré.
- Les comptes d'instructions DXIL ne sont connus que sur le dump synthétique, et ne sont pas des coûts.

## 13. Statut

CI : rien n'est poussé, aucun passage. WARP : le test existe et n'a pas tourné. Tout ce qui repose sur H1 ou sur les estimations de coût attend la carte, RGA et le rejeu.

| Composant | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Export et sélection (`export.rs`, `selection.txt`, `viper-lab synth export`) | oui | oui | oui : refus, `CONSOLE` contre `vir` sur 2 000 tuples par entrée, `rustfmt --check` | non : `CONSOLE` recoupé avec `vir` sur des tuples, pas prouvé ; l'export ne prend que des règles `proved` | non (rien n'est poussé) | non | sans objet |
| Test de fraîcheur et révocation | oui | oui | oui : fraîcheur, retrait d'une ligne, sélection vide | sans objet | non (rien n'est poussé) | non | sans objet |
| Commutateur `LARP_SYNTH_RULES` et `Options` | oui | oui | oui : `options_tests` (portée et processus), accesseur, empreintes épinglées | sans objet | non (rien n'est poussé) | non | oui : une ligne `LARP_SYNTH_RULES=` lue par `LARP_PROGRAM_OPTIONS` en jeu |
| Règles `bfe` (`v_bfe_u32`, `v_bfe_i32`) | oui | oui | oui : smt_tv, porte du fuzzer | oui, dans le modèle : preuve du moteur et smt_tv du DXIL émis, sous H1 | non (rien n'est poussé) | non | oui : P-H1 sans cas faux pour `Ubfe` et `Ibfe` ; RGA ; rejeu |
| Règle `bfm` (`v_bfm_b32`, `s_bfm_b32`) | oui | oui | oui : smt_tv, porte du fuzzer (`s_bfm_b32` seul) | oui, dans le modèle : preuve du moteur et smt_tv du DXIL émis, sous H1 | non (rien n'est poussé) | non | oui : P-H1 sans cas faux pour `Bfi` ; RGA ; rejeu |
| Règle `mad24` (`v_mad_u32_u24`) | oui | oui | oui : smt_tv, porte du fuzzer | oui, dans le modèle : preuve du moteur et smt_tv du DXIL émis | non (rien n'est poussé) | non | oui : test GPU sans cas faux ; RGA (repli déjà fait ?) ; rejeu |
| Règle `med3` (`v_med3_i32`) | oui | oui | oui : smt_tv, porte du fuzzer | oui, dans le modèle : preuve du moteur et smt_tv du DXIL émis | non (rien n'est poussé) | non | oui : test GPU sans cas faux ; RGA (repli déjà fait ?) ; rejeu |
| Règles `mul24` (`v_mul_u32_u24`, `v_mul_i32_i24`) | oui | oui | oui : smt_tv, porte du fuzzer | oui, dans le modèle : preuve du moteur et smt_tv du DXIL émis ; `v_mul_i32_i24` sous H1 | non (rien n'est poussé) | non | oui : P-H1 sans cas faux (`Ibfe` de `v_mul_i32_i24`) ; RGA ; rejeu |
| Preuves smt_tv du DXIL émis | oui | oui | oui : 220 questions sur 22 programmes | oui, dans le modèle : 220 prouvées | non (rien n'est poussé) | non | oui : que la carte reste dans le modèle d'hôte (test GPU) |
| H1 côté modèle (`dxil.rs`, `dxil_smt.rs`, `eval.rs`) | oui | oui | oui : 33 856 + 50 784 comparaisons, test de `eval.rs` | oui, dans le modèle : 2 904 termes de `dxil_smt.rs` égaux à `dxil.rs` (une question z3) ; `dxil.rs` et `eval.rs` recoupés sur des points | non (rien n'est poussé) | non | oui : P-H1, le validateur, WARP et `amdxc64` suivent le texte |
| Test WARP / matériel | oui | oui | non : vérifié au typage pour `x86_64-pc-windows-msvc` seulement | sans objet | non (rien n'est poussé) | non : jamais lancé | oui : 7 488 dispatches par backend, 0 cas faux attendu sur la RX 6700 XT |
| Portes du fuzzer | oui | oui | oui : 6 portes de 20 000 programmes, 0 désaccord | non : test différentiel | non (rien n'est poussé) | non | sans objet |
| Identité octet pour octet sans commutateur | oui | oui | oui : 45 000 traductions contre la base, 0 différence ; tests épinglés | non : par construction et par mesure | non (rien n'est poussé) | non | sans objet |
| Levier autolab / `tune` | oui | oui | oui : espace et variantes, paquets synthétiques | sans objet | non (rien n'est poussé) | non | oui : rejeu sur la RX 6700 XT, puis A/B en jeu |
| `viper-lab synth applies` | oui | oui | oui : test et corpus synthétique (9 programmes) | sans objet | non (rien n'est poussé) | non | oui : décompte sur le dump du propriétaire |
| Procédure Codex (section 11) | oui | oui (écrite ici) | en partie : `translate` vérifié sur le dump synthétique ; le reste non lancé | sans objet | non (rien n'est poussé) | non | oui : toute la procédure, étapes 0 à 6 |
