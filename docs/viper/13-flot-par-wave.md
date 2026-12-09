# 13. Flot de contrôle par wave : l'élargissement existant, l'analyse d'invariance, `LARP_WAVE_FLOW`

Ce document décrit le mécanisme d'élargissement que le traducteur livre déjà, l'analyse d'invariance par partition de [10-invariance-par-partition.md](10-invariance-par-partition.md) telle qu'elle est implémentée (`crates/larp-shader/src/emit/partition.rs`), les preuves réunies, et l'émission par région derrière `LARP_WAVE_FLOW=proven`. Code : branche `viper/wave-flow`, construite sur `dev` à `2641587` et intégrée en `523465e`, après les corrections F1 à F3 de `viper/fuzz-fixes` (intégrées en `c5b8fee`) ; les chiffres de 13.4 ont été pris sur la branche, donc **sans** ces corrections. Les `fichier:ligne` sont ceux de la branche ; les noms de fonctions sont la référence stable.

**Statut.** Tout a été vérifié sur macOS avec les oracles du dépôt : tests unitaires, interpréteur console sous plusieurs partitions, harnais différentiel et fuzzer ; la CI Windows de l'état intégré est en cours à la date de ce document. **Rien de `partition.rs` ni de `LARP_WAVE_FLOW` n'a tourné sur un GPU, à travers un compilateur de pilote ni à travers le validateur DXIL.** Les effets sur le code du pilote (registres, taille, temps) sont inconnus ; le modèle de divergence du laboratoire n'est qu'un indicateur, et sa calibration sur la carte du propriétaire ne le rend pas encore utilisable (Spearman 0,61 contre les VGPR réels, [06-laboratoire.md](06-laboratoire.md), 6.1). La preuve du théorème de [10](10-invariance-par-partition.md) n'est pas écrite : l'analyse est étayée par le test sur programmes synthétiques, pas démontrée. Ce que la première campagne de mesure a dit de ce sujet : la disposition des waves hôtes (13.1) et le comportement des deux émissions de la preuve de concept sur la carte (13.4).

## 13.1 Le mécanisme existant : `widen`

### Ce qu'il fait

`structure.rs` transforme tout branchement console sur un test à l'échelle de la wave d'un masque de lanes (`s_cbranch_execz`/`execnz`, `vccz`/`vccnz`, SCC d'une opération sur masques) en branchement sur le bit propre de la lane. `structure::structure_wide(p, wide)` fait l'inverse pour les blocs de `wide` : la décision reste celle de la wave. Trois conséquences dans la structure produite (`Structured`) :

- l'arête d'un tel branchement n'apprend rien à la lane sur son propre bit (`Lanes::edge` rend la condition inchangée) ; EXEC n'est donc plus impliqué par « la lane est arrivée ici », et chaque instruction vectorielle de la région reçoit une garde (`Structured::guards`) ;
- `Structured::wave_any[b]` dit comment la console décide : pris si une lane le demande (`execnz`, `vccnz`) ou si toutes le demandent (`execz`, `vccz`) ;
- l'abaissement (`lower.rs`, `Lower::wave_wide`) émet la condition `waveAnyTrue` ou `waveAllTrue` du bit de la lane, et **déclare la taille de wave de la console** (`console_lanes`, `WaveSize`) dès que `wide` n'est pas vide.

`fn widen` (`emit/mod.rs`, `widen_after`) choisit `wide` par itération : l'abaissement nomme les blocs où il lui fallait toute la wave (`lower::take_needs`), `lower::branches_around_of` rend les branchements par lane dont la région contient ces blocs, on restructure avec eux en plus, et ainsi de suite jusqu'à ce que la traduction passe ou qu'aucun branchement ne reste à élargir. Ce sont donc les branchements **autour d'un besoin précis** qui sont élargis, jamais tous.

### Quand il s'applique aujourd'hui

| Cas | Condition | Hôte |
|---|---|---|
| Descripteur scalaire joint derrière un saut par lane (`Lower::split_join`, refus `LANE_MASK` puis reprise dans `emit_forms`) ; aussi SCC d'une opération sur masques joint avec un test scalaire | programme de calcul, wave console = wave hôte (pas wave64 sur hôte à waves de 32), forme simple (ni paires de lanes, ni waves locales), sorties non indirectes | **non-AMD : toujours.** **AMD : seulement les programmes de `LARP_AMD_WIDEN`** (défaut : `39f0e9aeb156a61c`) ; les autres reçoivent un handle non uniforme (`with_split_joins`). Clé de cache par programme (`amd_widen_takes`, révision `amd_split_joins`) |
| Programme wave64 sur hôte à waves de 32, encore bloqué à 64 lanes | règles par hash `WaveWide`, `WaveWideMade`, `ConsoleBranches` (`by_hash.rs`), puis en dernier recours pour tout programme resté bloqué ; groupe d'une seule wave console (64 threads) | hôtes à waves de 32 (NVIDIA) |
| `lane_pairs` | tous les branchements sur masque, deux lanes console par thread hôte | hôtes à waves de 32, par hash |

Historique AMD : l'élargissement a été coupé après un plantage d'`amdxc64` sur RX 9070 XT (`c1eee35dbc50a9ef`), remplacé par le handle non uniforme, puis réactivé pour un programme par hash (`4c382d4`), d'après le fork `missionaryj/lisan-al-gaib`. Mesuré par l'auteur de ce fork sur RX 7700 XT (RGA `gfx1101` pour les comptes) : `39f0e9aeb156a61c` passe de 1,20 à 0,74 ms par image, sauts par lane 6 281 → 28, lectures et écritures de scratch 8 882 → 4 272 ; `a53a7977fe762268` (144 → 256 VGPR) et `c1eee35dbc50a9ef` (176 → 239) **grossissent**. Sur la carte du propriétaire, le build mesuré (`bd18db8`) ne l'avait pas : `39f0e9aeb156a61c` y prend 1,03 ms par image, avec 256 VGPR et 4 304 octets de scratch (mesuré sur la carte du propriétaire). La comparaison `LARP_AMD_WIDEN=off` contre le défaut est la première A/B de [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md), étape 3.

### Ce que ça change dans le module émis

Programme synthétique `region` (`difftest/partition.rs`, `flows`) : `v1 < v2` dans EXEC, saut si aucune lane, `s16 = s0 + 1`, `v8 = s16 + v2`, EXEC restauré.

```text
par lane                                   élargi
b0: %56 = cmp ult %41, %48                 b0: %56 = cmp ult %41, %48
    ...                                        %57 = xor %56, -1
    br %56, b1, b2                             %58 = dx.op.waveAllTrue(114, %57)
b1: %59 = add %58, 1                           ...
    %61 = add %59, %48                         br %58, b2, b1
    br b2                                  b1: %61 = add %60, 1
b2: %62 = phi [0, b0] [%61, b1]                %63 = add %61, %48
                                               %64 = select %56, %63, 0
                                               br b2
                                           b2: (phi derrière un branchement uniforme)
```

Le branchement devient uniforme pour toute analyse de divergence (`waveAllTrue` est une réduction), le phi de jonction aussi ; en échange l'écriture vectorielle devient une sélection sur le bit de la lane, et l'ancienne valeur reste vivante.

### Exact ou non

L'élargissement existant **vérifie** : étage de calcul ; wave console = wave hôte en taille (`WaveSize` déclaré) ; pour les waves coupées en deux, groupe d'une seule wave console. Il **suppose**, sans le vérifier :

1. que la wave hôte **est** la wave console, lane pour lane. Mesuré sur la carte du propriétaire (`viper-probe wave-layout`, 40 variantes, `results/03-probes.md`) : vrai pour les groupes à une dimension (64x1, 96x1 ; waves de 32 et de 64 ; avec et sans branchement ; au repos et sous charge), soit 16 variantes sur 40 ; pour les groupes à deux dimensions (8x8, 16x16, 8x4) l'hôte range les lanes par blocs 2x2 (le thread 2 a la lane 4, le modèle linéaire lui donne 2), et la disposition console pour ces groupes est inconnue. Un pilote, une carte : rien ne dit que cela tient ailleurs. Sous cette hypothèse l'élargissement est le calcul de la console lui-même (niveau 3 de [10](10-invariance-par-partition.md)) : il est exact même si la région dépend de la composition de la wave, et il **corrige** au passage le cas W1 pour les scalaires de la région élargie (toutes les lanes de la wave tiennent la valeur de la wave) ;
2. à défaut (groupes 2-D, pilote qui range autrement), que la région élargie est invariante par partition. Rien ne le vérifie. Des conditions de [10](10-invariance-par-partition.md), l'élargissement n'en garantit qu'une par construction : EXEC garde chaque instruction vectorielle de la région (les lanes emmenées n'écrivent rien). Il ne regarde ni les scalaires qui sortent de la région (une lane emmenée garde après la région ce qu'elle a calculé **avec ses propres scalaires**, ni la valeur de la wave ni celle qu'elle aurait seule), ni les masques que la région transmet. Seule la forme `with_made` refuse les programmes où un scalaire s'échappe (`lower::scalar_escapes`).

L'analyse de 13.2 fournit exactement ce qui manque au point 2 : `Proof::wide` est l'ensemble des branchements dont l'élargissement est prouvé sans l'hypothèse 1.

### Pourquoi un programme peut grossir

Observé sur les programmes synthétiques (13.4) et lisible dans le code :

- chaque écriture de VGPR de la région devient `select(garde, nouveau, ancien)` ; l'ancienne valeur et le booléen de garde restent vivants ; une lecture ou écriture mémoire gardée devient un losange de deux blocs (`begin_guarded`) ;
- **derrière** une région élargie, la structure ne sait plus que la lane est dans EXEC : dans la forme par lane « la lane est arrivée » l'impliquait, dans la forme élargie non. Après une boucle de wave écrite comme LLVM l'écrit (`s_or exec, exec, saved` à la sortie), toutes les instructions vectorielles jusqu'à la fin du programme restent gardées. Sur le programme `loop` cela ajoutait quatre losanges (un par écriture finale) avant le correctif de 13.3 ;
- `widen` élargit tous les branchements autour du besoin, donc aussi les branchements extérieurs : la région élargie peut être presque tout le programme ;
- `WaveSize(64)` impose des waves de 64 lanes à un programme que le pilote aurait exécuté en waves de 32 (budget de VGPR par wave divisé par deux).

## 13.2 L'analyse d'invariance par partition

Code : `crates/larp-shader/src/emit/partition.rs` (livré, en lecture seule : sans `LARP_WAVE_FLOW` rien n'en dépend dans l'émission). Entrée publique : `larp_shader::emit::partition(container) -> Option<Partition>`, à côté de `scalar_class`.

### Formulation

La console exécute un programme par wave ; l'abaissement exécute chaque invocation comme une wave d'une lane (c'est aussi une partition). Un programme est donc invariant si et seulement si l'exécution par wave, pour toute partition, stocke ce que stocke chaque lane seule. L'analyse compare les deux exécutions, lane par lane :

- une lane est **avec la wave** quand les deux sont dans le même bloc ;
- elle **attend** quand la wave a pris un branchement sur masque dans l'autre sens que le bit propre de la lane ; elle attend au successeur que son bit désigne, jusqu'à ce que la wave y arrive (le post-dominateur du branchement). Les blocs entre les deux forment la **région** du branchement (pour une boucle de wave : le corps, test compris).

Une valeur est prouvée si celle de la wave est, dans chaque lane avec la wave, celle que la lane calculerait seule. La preuve est un point fixe par le haut (tout est prouvé au départ, les règles retirent) ; l'induction porte sur les pas d'exécution.

### Classes

| Classe | Ce que l'analyse rend |
|---|---|
| `Draw` | les valeurs que `scalar.rs` prouve uniformes (réutilisé tel quel) |
| `Own` | dword de VGPR prouvé |
| `OwnMask` | masque de lanes (`Structured::masks`) prouvé |
| `Cons` | scalaire de wave (SGPR, SCC) prouvé pour les lanes avec la wave à sa définition ; le masque `m` de `Cons(m, v)` est l'ensemble des régions qui contiennent la définition |
| `Coll(raison)` | dépend de la composition de la wave, par une source nommée |
| `Unproven(raison)` | aucune règle ne couvre |

### Règles, et par quelles fonctions les effets sont lus

Les registres lus viennent de `sites::reads_of` (opérandes, ancienne destination d'un accumulateur ou d'une écriture partielle) et de `Inst::reads`/`writes` ; les masques, gardes, conditions par lane et sens des branchements de `Structured` (`masks`, `highs`, `guards`, `reach`, `exits`, `wave_any`, `scc_some`, `phi_masks`, `mask_bits`) ; les adresses et descripteurs de `Resources` ; les entrées de `io::raise` (`Input::GroupId`, `ThreadIdInGroup`, `GroupInfo`). L'analyse ne décrit aucune opération une seconde fois. Deux endroits lisent un rôle d'opérande ou un nom, signalés dans le code : `selector` (le scalaire qu'une instruction vectorielle prend comme masque, recopié de `Lanes::step`) et la reconnaissance de la cascade (`v_cmp_eq_*`, comme `Tracer::waterfall`).

1. **Entrées.** Identifiants de thread et de groupe, paramètres racine : propres à la lane. `GroupInfo` (indice de la wave dans le groupe) : `Coll`.
2. **Scalaires.** Prouvés si ce que lit l'instruction l'est. Un scalaire écrit dans la région d'un branchement sur masque et lu hors de cette région, ou joint là où reviennent les lanes qui attendaient, est celui de la wave seule : `Coll`, raison `a scalar written under a lane mask and read outside it` (**c'est la forme W1**). Un chargement scalaire est prouvé par `scalar::Facts::fixed` (la même règle 4 que `scalar.rs`), étendu à un `s_buffer_load` à travers une vue où le programme n'écrit nulle part.
3. **Masques.** Prouvés si leurs bits sont faits de comparaisons et de masques prouvés. `Coll` : un nombre pris comme masque (atome `Constant` ou `Opaque` dans le support du booléen de `Structured::masks`, ou sélecteur d'un `v_cndmask_b32` qui n'est pas un masque), un masque lu comme nombre, EXEC nommé comme donnée, SCC d'une opération sur masques lu autrement que par un branchement, `VCCZ`/`EXECZ` comme source.
4. **Valeurs de lane.** Prouvées si leurs opérandes le sont, sous un EXEC prouvé ; une écriture gardée (`guards`) garde aussi l'ancienne valeur. `Coll` : opérations par indice de lane (`v_readlane`, `v_writelane`, `v_mbcnt`, DPP, `movrel`), dérivées implicites, lecture de première lane d'une valeur non `Draw` hors cascade.
5. **Déclassification 1 : le saut « aucune lane ».** Un branchement de `wave_any` ne se voit nulle part si (a) les lanes qui attendent sont hors de tout EXEC sous lequel la région s'exécute (sinon `EXEC in a skipped region not proven…`), (b) tout masque que la région transmet a, dans ces lanes, le bit qu'elles tiennent seules (sinon `a lane mask written in a skipped region and read behind it`), (c) le côté qu'elles prennent rejoint (post-dominateur). `Flow::settle` suit, région par région, le bit de chaque masque **dans les lanes qui attendent** : au branchement, ce que la forme par lane sait d'une lane qui prend ce côté (`Flow::seed`, une implication dans les booléens de `structure(p)`, valable pour les lanes qui arrivent) ; à travers la région, l'effet de chaque instruction lu dans les booléens de la forme où **tous** les branchements sur masque sont ceux de la wave (`wave_form`, c'est `structure_wide` avec tous : ses masques sont exacts dans toutes les lanes de la wave, y compris celles qui attendent). Une boucle ajoute à chaque passage du test les lanes qui sortent, avec ce qu'elles tiennent à ce moment.
6. **Déclassification 2 : la boucle en cascade.** Reconnue par sa forme, celle que `resource.rs` (`Tracer::waterfall`) prouve déjà pour les descripteurs par lane et que `lower.rs` exploite (`res.waterfall`) : un bloc qui boucle sur lui-même par `s_cbranch_execnz` ; des `v_readfirstlane_b32` comparés par `v_cmp_eq_*` à la valeur propre de chaque lane ; toute autre instruction vectorielle sous le masque des lanes qui correspondent ; le masque de reprise égal aux lanes en attente non servies ; aucun scalaire porté d'un passage au suivant. La lecture est alors `Cons` : chaque lane est servie une fois, au passage où la valeur lue est la sienne. Les lectures de `res.waterfall.reads` (la preuve de l'abaissement) sont acceptées telles quelles ; `Flow::waterfall` généralise la même forme à toute valeur.
7. **Mémoire (conservateur).** Lecture prouvée seulement à travers une vue (place dans une table : adresse du chargement du descripteur) où le programme n'écrit ni ne fait d'atomique ; toute autre lecture, la mémoire du titre par adresse, la LDS, les atomiques : non prouvé. Hypothèses nommées, non vérifiées : deux places d'une table ne désignent pas des vues qui se recouvrent ; la mémoire ne change pas pendant la liste ; **deux invocations qui écrivent la même adresse sont une course du programme source, que l'analyse ne cherche pas** (l'observable est ce que chaque invocation stocke, pas l'état final d'une cellule disputée).
8. **Branchements.** Sur un SCC prouvé : toutes les lanes avec la wave vont du même côté. Sur une valeur non prouvée : tout ce qui en dépend prend sa raison.

### Sorties

- **Par programme** (`Partition`) : `Invariant` (chaque écriture, atomique ou accès LDS lit des valeurs prouvées sous un EXEC prouvé), `ConsoleWaves` (une dépendance collective nommée atteint un observable), `Unknown` (première raison non prouvée) ; compteurs de valeurs par classe, de régions, de régions élargissables, de scalaires W1, d'effets.
- **Par région** (`Proof::wide`) : le branchement peut être pris par toute la wave hôte, seul, si en plus de 5 (a) à (c) aucun scalaire ne sort de la région, tout scalaire qu'elle lit de l'extérieur est `Draw`, elle ne contient ni lecture de première lane non `Draw` ni valeur non prouvée. Alors toutes les lanes d'une wave hôte y calculent les mêmes scalaires et une lane emmenée ne garde rien de la région.

`apps/viper-lab` : `translate` ajoute à chaque programme `partition` (verdict, raison, compteurs) ; `report` ajoute la section « Partition invariance » : programmes par verdict et première raison, **pondérés par les millisecondes de la carte** avec `--card-times`, régions, régions élargissables, scalaires W1.

### Limites connues de l'analyse

- Étage de calcul seulement (P7) : pixel, sommet et mesh rendent `not a compute program`.
- Le coût : deux structurations et, par région, un parcours avec des requêtes sur les diagrammes de décision. Non mesuré sur de gros programmes.
- Une région qui contient une boucle comptée par un scalaire lit ce compteur « de l'intérieur » : acceptée. Une région dans une telle boucle le lit de l'extérieur : invariante mais non élargissable (`a scalar from outside the region not proven one number`).
- La forme W1 est détectée par l'existence d'une jonction ou d'une lecture, pas par « les lanes hors du masque lisent » : un scalaire relu seulement sous le même masque dans une région suivante est compté à tort (lacune de précision, pas de sûreté).

## 13.3 `LARP_WAVE_FLOW=proven`

Désactivé par défaut. Enregistré dans `larp_shader::SWITCHES`, dans la clé du cache (`shader_cache.rs` `host_values`, révision `wave_flow` de `emit/key.rs`) et dans `docs/environment-variables.md`. `LARP_AMD_WIDEN` et tout le reste sont inchangés quand il n'est pas défini.

`emit::emit_flowed` (appelée à la place de `emit_program` pour la première forme de `emit_forms`) :

1. émet la forme par lane ; si elle échoue, déclare une taille de wave, ou si le programme n'est pas de calcul : rien ne change (les reprises existantes, `widen` compris, suivent leur cours) ;
2. sinon calcule `Proof::wide`, restructure avec ces branchements (`structure_wide`), et émet sous `lower::with_wave_flow` : `Lower::wave_wide` émet `waveAnyTrue`/`waveAllTrue` **sans déclarer de taille de wave** (la preuve vaut pour toute wave hôte) ;
3. **retire les gardes hors des régions élargies** là où la forme par lane n'en avait pas : hors de ces régions une lane est là où son propre chemin la mène et tient le bit d'EXEC qu'elle tient seule (c'est ce que prouve la règle 5 (b)) ; cela supprime le coût « derrière la région » de 13.1 ;
4. si la forme élargie ne se traduit pas ou demande une taille de wave, rend la forme par lane.

Différence avec `widen` : par région et par preuve au lieu de par programme et par hash ; pas de `WaveSize` ; indépendant de la disposition des waves hôtes. Les deux se composent : `widen` reste déclenché par ses propres refus.

Stratégies du laboratoire : `wave-flow-proven`, et `wave-flow-proven-no-widen` (`LARP_AMD_WIDEN=off`) pour l'isoler de l'élargissement par hash. Le choix par programme se fait en traduisant sous `base` et sous `wave-flow-proven` avec `--emit` : les deux conteneurs existent côte à côte, RGA tranche ; un tableau de choix par programme viendra ensuite.

## 13.4 Preuves

### Tests des règles

`difftest/partition.rs`, 15 tests sur programmes écrits à la main : arithmétique simple ; région sautée (invariante, élargissable) ; boucle de wave à la LLVM (idem) ; W1 par région et par boucle ; nombre pris comme masque ; EXEC et ballot lus comme nombres ; SCC d'une opération sur masques lu par `s_cselect` ; lecture de première lane (non uniforme : collective ; uniforme : `Draw`) ; accumulateur (`v_fmac_f32` garde ce que tenait sa destination, `v_mul_f32` non) ; cascade (acceptée dans sa forme ; refusée sans comparaison, avec un travail fait aussi par les lanes en attente, avec son scalaire lu après la boucle) ; lecture d'une vue écrite ; EXEC rendu à l'intérieur d'une région, et `s_cbranch_vccz` sans réduction d'EXEC (lanes ranimées) ; masque écrit dans une région et lu derrière ; région invariante mais non élargissable.

### Test métamorphique

`programs_proven_invariant_store_the_same_in_any_waves` : chaque programme du générateur du fuzzer (`gen.rs`) est exécuté par l'interpréteur console sur ses quatre dispatchs sous huit partitions : waves console ; waves de 32, 16, 7 et 1 lanes ; waves console, de 16 et de 7 avec les threads mélangés (`Console::width`, `Console::order`, ajoutés). Le générateur ne produit aucune cascade : une graine sur quatre des programmes wave32 reçoit une boucle en cascade derrière son corps, une sur huit une lecture de première lane seule (`assemble_with`). Un programme prouvé invariant dont les écritures varient fait échouer le test, qui réduit le programme (`reduce.rs`) et l'imprime ; `difftest/partition/*.txt` reçoit alors le programme réduit (`the_programs_kept_have_their_verdicts`). 500 graines à chaque `cargo test` ; `LARP_PARTITION_SEEDS` pour plus.

Résultat sur 12 000 programmes (graines 0 à 11 999, quatre dispatchs, huit partitions, `--release`) :

| Verdict, première raison | Stockent pareil sous toutes les partitions | Varient |
|---|---:|---:|
| `Invariant` (prouvé) | 5 870 | **0** |
| `ConsoleWaves` : lecture de première lane d'une valeur non uniforme | 620 | 2 519 |
| `ConsoleWaves` : scalaire écrit sous un masque et lu hors de lui (W1) | 265 | 316 |
| `ConsoleWaves` : test de wave d'un masque lu comme donnée | 197 | 131 |
| `Unknown` : masque écrit dans une région sautée et lu derrière | 119 | 6 |
| `Unknown` : lecture de mémoire que le programme peut écrire | 1 955 | 2 |

- Prouvés : 5 870 (49 %). Prouvés et invariants : 5 870. **Prouvés mais variants : 0.**
- Invariants à l'observation mais non prouvés (lacune de précision) : 3 156. Par raison : 1 955 par la règle mémoire (le `reload` du générateur relit la colonne que le thread vient d'écrire ; il faudrait prouver que les adresses de deux threads sont distinctes) ; 620 lectures de première lane que ces dispatchs ne distinguent pas ; 265 W1 ; 197 tests de wave ; 119 masques transmis.
- Non prouvés et variants : 2 974.
- Régions : 35 889, dont 20 365 élargissables (57 %).
- 1 953 programmes se terminent par une boucle en cascade ; 817 sont prouvés invariants (les autres le sont refusés par leur corps, pas par la cascade : la raison rendue est la première).

### Fautes trouvées pendant la mise au point

Aucun programme prouvé invariant n'a varié dans le test métamorphique, à aucune étape. Deux défauts ont été trouvés autrement :

- **Régions vides pour les boucles d'un seul bloc** (trouvé par les tests de règles, avant le premier passage du test métamorphique complet) : la région d'un branchement excluait son propre bloc, parce qu'un bloc se post-domine ; une boucle de wave d'un bloc avait une région vide, donc ni le scalaire qui en sort ni la cascade n'étaient vus. Corrigé (`b != d && pdom[d][b]`) ; les tests `a_scalar_a_wave_loop_leaves…` et `a_waterfall_loop…` le couvrent.
- **Lacune de précision** (trouvée par la colonne « invariant observé, non prouvé ») : un masque constant (`s_mov saved, 0` avant une boucle) n'est pas dans `Structured::masks` ; la jonction qui le reçoit perdait son bit. Corrigé en lisant ce que la jonction en prend (`phi_masks` : aucune lane, ou toutes). Avant : 506 programmes sur 12 000 sous `EXEC in a skipped region…`, tous invariants à l'observation ; après : voir le tableau.

### Portail du fuzzer pour l'émission

`judge` (`fuzz.rs`) traduit par `emit_flowed`. Avec le commutateur il compare en plus, pour tout programme dont la forme élargie diffère, **la forme élargie à la forme par lane** sur des waves hôtes de 1, 7, 16, 32 et 64 lanes, threads dans l'ordre et mélangés (`Host::order`, ajouté) : les deux doivent stocker la même chose partout, lecture de première lane ou non. Témoin négatif fait à la main : en élargissant **tous** les branchements sur masque au lieu des prouvés, 9 programmes sur 300 échouent à cette comparaison (tous de la famille W1) ; l'oracle voit donc ce que la preuve doit exclure.

`LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_GATE=LARP_WAVE_FLOW=proven` (`--release`), sur l'analyse finale :

| Verdict | défaut | `LARP_WAVE_FLOW=proven` |
|---|---:|---:|
| programmes | 20 000 | 20 000 |
| `agree` | 2 876 | 2 876 |
| `disagree` (écritures derrière une lecture de première lane sans lane : constat F2, déjà au corpus) | 2 | 2 |
| `known` : lecture de première lane | 3 174 | 3 174 |
| `known` : scalaire de wave | 326 | 326 |
| `known` : dénormaux | 12 657 | 12 657 |
| `refused` | 965 | 965 |

**13 066 traductions changées par le commutateur, 0 constat ajouté.** Un premier passage, avant la correction de précision ci-dessus, changeait 12 449 traductions, 0 constat. Ces passages ont été faits sur la branche, avant l'intégration des corrections F1 à F3 : les deux désaccords F2 du tableau sont depuis des refus du traducteur ([03-traducteur.md](03-traducteur.md), 3.5 (F)). Aucun passage du portail sur l'état intégré (`523465e`) n'est consigné.

Ce que le portail ne couvre pas : le générateur n'écrit que des masques bien emboîtés, il ne produit donc pas de lanes ranimées ni de masque transmis de travers ; ces refus de l'analyse ne sont exercés que par les tests de règles. Pas de LDS, d'images, de mémoire du titre, de 16 ou 64 bits, de pixel.

### Programmes synthétiques : taille et modèle de divergence

`the_wave_wide_form_stores_what_the_console_stores` (`LARP_WAVE_FLOW=proven` dans un processus à part) : chaque forme élargie stocke ce que stocke la console sur des waves hôtes de 1, 7, 16, 32 et 64 lanes, dans l'ordre et mélangées, sur 17 dispatchs. Instructions DXIL, et colonnes du modèle de divergence (`Module::stats`) :

| Programme | Forme | Instructions | Branchements divergents | Phis uniformes | Phis « sync » | Vivants scalaires | Vivants vectoriels |
|---|---|---:|---:|---:|---:|---:|---:|
| `region` (région sautée, un scalaire) | par lane | 80 | 1 | 0 | 0 | 8 | 5 |
| | élargie | 83 | 0 | 0 | 0 | 8 | 5 |
| `nested` (deux régions, boucle comptée dedans) | par lane | 97 | 2 | 2 | 1 | 8 | 7 |
| | élargie | 104 | 0 | 1 | 0 | 8 | 7 |
| `loop` (boucle de wave, région dedans) | par lane | 97 | 2 | 3 | 0 | 8 | 8 |
| | élargie | **111** | 0 | 1 | 0 | **11** | **10** |
| `lane_writes` (huit écritures vectorielles) | par lane | 84 | 1 | 0 | 0 | 7 | 7 |
| | élargie | 89 | 0 | 0 | 0 | 7 | 7 |
| `escape` (W1) | les deux | 80 | 1 | 0 | 1 | 8 | 5 |

Lecture : la forme élargie supprime tous les branchements divergents et le phi « sync » (le scalaire garé en registre vectoriel, cause de pression 1 de [03](03-traducteur.md)). Elle est **toujours plus longue** en instructions DXIL (une sélection par écriture vectorielle, le calcul du bit, la réduction de wave), et pour la boucle de wave le modèle prédit **plus** de valeurs vivantes, scalaires et vectorielles : les masques (`saved`, EXEC) deviennent des valeurs portées par la boucle au lieu d'être le flot de contrôle. C'est le profil des programmes que l'élargissement par hash fait grossir. Ce qui distingue les cas, autant que ces programmes le montrent : une région sautée courte, qui écrit des scalaires et peu de VGPR, gagne (branchement et jonctions uniformes pour trois instructions) ; une boucle de wave, ou une région riche en écritures vectorielles, paie en sélections et en masques vivants. Le modèle n'est pas calibré : ce classement est une hypothèse pour RGA.

Avant le point 3 de 13.3, `loop` avait 112 instructions et **4** branchements divergents sous la forme élargie (les quatre écritures finales gardées), contre 2 par lane.

**Effet sur la performance : inconnu.** Sur les quatre programmes où elle change quelque chose, la forme élargie a toujours **plus** d'instructions DXIL (80 → 83, 97 → 104, 97 → 111, 84 → 89) et ramène les branchements divergents à 0. Lequel des deux l'emporte dans le compilateur AMD ne se lit pas ici : il faut RGA, puis la carte ([15-campagne-cache-chaud.md](15-campagne-cache-chaud.md), étapes 4 et 3, dans cet ordre).

### Ce que la carte a dit de la forme fidèle aux waves (preuve de concept, pas `LARP_WAVE_FLOW`)

Les douze conteneurs de la preuve de concept de l'IR typée ([04-architectures-alternatives.md](04-architectures-alternatives.md), 4.9) ont été exécutés sur la carte du propriétaire (`viper-probe run-dxil`, `results/04-vir-emit.md`). Mesuré sur la carte du propriétaire :

- le programme éligible reproduit les écritures de la console sous les deux formes, 14 cas sur 14 ;
- pour les deux programmes dépendants du regroupement, la forme par lane obtient 0 sur 14 et 2 sur 14 (constat W1, confirmé sur matériel), la forme par wave **14 sur 14** pour chacun, aux tailles de wave demandées ;
- **aucun gain de registres ni d'instructions** sur ces petits programmes : 119 → 120 instructions et 7 → 8 VGPR pour le programme éligible, 118 → 121 instructions et 6 → 7 VGPR pour `read_after_region`, 118 instructions et 7 VGPR des deux côtés pour `read_after_loop`, SGPR égaux (20).

C'est une émission voisine (la preuve de concept, pas `emit_flowed`), sur trois programmes synthétiques de quelques dizaines d'instructions : l'exactitude se transpose, le coût ne se prédit pas.

## 13.5 Le cas W1

Avec l'analyse, un programme de la forme W1 est `needs console waves`, raison `a scalar written under a lane mask and read outside it`. La traduction livrée le traduit par lane sans rien dire, sur tout hôte.

Compté sur les 12 000 programmes du test métamorphique : **865** tiennent au moins un scalaire écrit sous un masque et lu ou joint hors de lui (`wave_scalars > 0`) ; 439 d'entre eux stockent différemment selon la partition, 426 non (sur ces dispatchs). 581 ont cette raison comme première raison du verdict. Le générateur lit exprès de tels scalaires dans une graine sur huit : ces proportions ne disent rien du titre, que le laboratoire compte maintenant (colonne `wave scalars` et verdict de la section « Partition invariance »).

Proposition (non implémentée) :

1. **Là où la wave hôte est la wave console** (calcul, groupes 1-D sur la RX 6700 XT et le pilote du propriétaire d'après la sonde ; à établir par la sonde `wave_layout` pour toute autre carte ou pilote) : élargir les branchements des régions d'où le scalaire s'échappe, avec `WaveSize` déclaré. C'est le mécanisme `widen` existant avec un autre déclencheur : l'analyse nomme les régions (`fail[k] == ESCAPE`), là où aujourd'hui seul un descripteur joint les nomme. Toutes les lanes de la wave tiennent alors la valeur de la wave : c'est la sémantique console.
2. **Ailleurs** (groupes 2-D tant que la disposition console est inconnue, hôtes dont les waves diffèrent, pixel) : il n'y a pas de traduction exacte sans reconstruire les waves console (échange par mémoire de groupe, comme `exchange` pour wave64 sur waves de 32 : coûteux, à réserver aux programmes qui comptent). À défaut, traduire comme aujourd'hui mais **le dire** : une ligne de journal par programme et le compteur du laboratoire, jamais en silence.
3. **Avant tout cela, mesurer** : le laboratoire compte maintenant les programmes réels (`wave_scalars`, verdict). Si le titre n'en contient pas, ou seulement des faux positifs de vivacité, rien n'est à construire ; la précision de la détection (lecture sous un masque inclus) est alors le seul travail utile.

## 13.6 Ce que le propriétaire doit lancer

Les commandes exactes sont dans [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md) ; en résumé :

1. Sur le dump : `viper-lab translate` sous `base`, `wave-flow-proven` et `wave-flow-proven-no-widen` avec `--emit`, puis `viper-lab report` avec `--card-times`. La section « Partition invariance » donne les programmes par verdict avec la somme de leurs millisecondes de carte (colonne `GPU ms`), le nombre de régions élargissables, et les programmes W1 réels (colonne `wave scalars`). Repère, mesuré sur la carte du propriétaire (`results/05-cardtimes.json`, somme des médianes) : les programmes listés comptent 19 programmes de calcul pour environ 5,0 ms par image (dont `39f0e9aeb156a61c`, 1,03 ms), 46 pixel pour 8,3 ms, 6 mesh pour 1,0 ms : `LARP_WAVE_FLOW` ne peut toucher que la première part.
2. Radeon GPU Analyzer (`gfx1031`) sur les conteneurs des deux stratégies, pour les programmes de calcul qui ont un temps de carte : VGPR, SGPR, instructions, lectures de lane, scratch, et tout refus du compilateur. C'est la seule mesure qui dise si une région élargie gagne ; un échec de compilation y bloque l'essai en jeu.
3. Sur la carte, seulement après RGA : `LARP_WAVE_FLOW=proven`, temps par programme. Surveiller le temps de première traduction (l'analyse s'exécute pour chaque programme de calcul).

## 13.7 Non vérifié

- Aucun GPU, aucun pilote, aucun validateur DXIL : ni l'acceptation de `waveAllTrue`/`waveAnyTrue` sans `WaveSize` dans un programme de calcul par `amdxc64`, ni son code, ni un plantage du compilateur comme celui de `c1eee35dbc50a9ef`.
- Le théorème : l'analyse est une conjecture étayée par le test métamorphique sur des programmes synthétiques. Aucun programme du titre n'a été analysé.
- Les hypothèses mémoire de la règle 7 (vues distinctes, courses d'écriture) ne sont ni vérifiées ni vérifiables ici.
- Les règles 5 (a) et (b) ne sont exercées côté émission par aucun programme du fuzzer (13.4).
- La cascade généralisée (`Flow::waterfall`) n'est exercée que par la forme écrite dans `difftest/partition.rs` ; les cascades de descripteurs réelles passent par `res.waterfall`.
- Le temps d'analyse sur de gros programmes ; la colonne « vivants » du modèle de divergence comme prédicteur.
- wave64 : couvert par le générateur (35 % des programmes) pour l'analyse et l'émission ; pas par les programmes écrits à la main.
