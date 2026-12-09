# 10. Invariance par partitionnement des waves

Statut : note de conception, dont une grande partie est depuis implémentée, sous une forme plus conservatrice, dans `crates/larp-shader/src/emit/partition.rs` (intégré dans `dev` en `523465e`) et décrite dans [13-flot-par-wave.md](13-flot-par-wave.md). Les sections 1 à 9 restent la conception d'origine, inchangée sur le fond ; la section 11 dit, point par point, ce qui existe, où l'implémentation s'écarte de la conception, et ce qui reste conjecture. Une preuve de concept voisine, plus étroite, existe dans l'IR typée (section 10) ; le backend fidèle aux waves qu'elle émet est décrit dans [04-architectures-alternatives.md](04-architectures-alternatives.md), 4.9.

## 1. Le problème

Le code machine console est un programme par wave : registres scalaires (une valeur par wave), masques (un bit par lane), registres vectoriels (une valeur par lane). Le traducteur actuel l'exécute comme si chaque lane formait une wave à elle seule. Un backend « fidèle aux waves » garderait la structure d'origine, mais les waves de l'hôte ne regroupent pas les invocations comme celles de la console. La question est donc : pour quels programmes le résultat ne dépend-il pas du regroupement ?

L'absence de lecture d'un indice de lane ne suffit pas. Dépendent aussi de la composition de la wave : les réductions collectives, les ballots utilisés comme nombres, la lecture de la première lane active, et certains effets mémoire.

## 2. Définitions

- **Invocation** : un pixel, un thread de calcul ou un sommet, avec ses entrées propres `x_i`. `G` désigne les données uniformes du draw ou dispatch.
- **Partition** : une affectation des invocations à des waves et à des lanes, de largeur au plus celle de la console.
- **Observable** d'une invocation : ce qu'elle stocke, exporte, et les effets mémoire qu'elle déclenche.
- Un programme est **invariant par partition** si, pour toutes entrées et pour deux partitions quelconques, chaque invocation a les mêmes observables.

Formulation équivalente : il existe une fonction par invocation `f` telle que l'observable de `i` vaut `f(x_i, G)` quelle que soit la partition. Le programme par wave est alors la vectorisation d'un programme par invocation. Trois conséquences :

1. Le traducteur par lane actuel calcule `f` (c'est la partition en waves d'une lane).
2. Un backend fidèle aux waves calcule `f` sur n'importe quelles waves hôtes.
3. Les deux sont donc interchangeables, région par région si les frontières s'y prêtent (section 6).

Un programme non invariant n'est pas faux : il a été écrit, ou compilé, pour la composition des waves de la console. Il lui faut des waves hôtes identiques (niveau 3, section 5).

## 3. L'analyse statique : une non-interférence

L'invariance est une propriété de non-interférence : la composition de la wave est le « secret », les observables sont « publics ». On classe chaque valeur :

| Classe | Signification |
|---|---|
| `Draw` | même nombre pour toutes les invocations |
| `Own` | valeur d'une lane, fonction de ses seules entrées et de `G` |
| `OwnMask` | masque dont le bit `i` est fonction des seules entrées de la lane `i` |
| `Cons(m, v)` | scalaire de wave égal, pour toute lane active sous le masque `m`, à la valeur `Own` `v` de cette lane |
| `Coll` | dépend de la composition de la wave |

Sources de `Coll` : ballot ou masque lu comme un nombre, comptage de bits d'un masque, indice de lane, `v_mbcnt`, lecture d'une lane par son indice, réductions sur les lanes, lecture de première lane d'une valeur non uniforme.

Règles de propagation : une opération pure sur des opérandes `Draw`/`Own` donne `Own` (ou `Draw` si tous le sont) ; tout opérande `Coll` donne `Coll` ; une écriture vectorielle sous un masque `OwnMask` reste `Own` ; un scalaire écrit dans une région masquée est `Cons(m, ·)` pour le masque de la région.

**Théorème visé.** Si tout observable est de classe `Own` ou `Draw`, si tout effet d'une lane est gardé par un `OwnMask`, et si aucune valeur `Coll` n'atteint un observable ni un masque gardant un effet, alors le programme est invariant par partition. La preuve est une induction sur l'exécution : chaque lane active porte à chaque point la valeur qu'elle aurait calculée seule. Elle reste à écrire en détail ; tant qu'elle ne l'est pas, c'est une conjecture étayée par le test (section 7).

### Déclassifications

Deux usages de valeurs collectives sont invisibles pour les observables, et le compilateur console les produit couramment. Les interdire rendrait l'analyse inutilisable ; il faut les reconnaître comme motifs prouvés.

1. **Saut « aucune lane active ».** Sauter une région quand son masque est vide dépend de la composition, mais n'a aucun effet observable si tous les effets de la région sont gardés par ce masque ou un sous-masque. Même chose pour la sortie d'une boucle de wave.
2. **Boucle en cascade (waterfall).** `s = première_lane(v)` ; `m = (v == s)` ; traitement sous `m` en utilisant `s` ; retrait de `m` du masque ; reprise tant qu'il reste des lanes. `s` vient d'une lecture de première lane d'une valeur non uniforme, donc `Coll` a priori. Mais sous `m`, `s` vaut `v` pour chaque lane active : c'est `Cons(m, v)`. Le chemin suivi dépend de la partition, pas les résultats.

Tout autre saut contrôlé par une valeur `Coll` (par exemple choisir un algorithme selon le nombre de lanes actives) n'est pas prouvé : il faudrait montrer que les deux branches calculent la même chose.

## 4. Effets mémoire

- **Lectures** de données en lecture seule : `Own` si l'adresse l'est, sous la précondition côté hôte que la mémoire ne change pas pendant la liste (enseignement de la relecture adverse).
- **Écritures par lane à des adresses distinctes** : invariantes.
- **Deux lanes écrivant la même adresse** : course au niveau du programme source ; le résultat console dépend déjà de l'ordre des lanes. Classé « non déterministe à la source », signalé, non prouvé.
- **Lecture après écriture dans la mémoire partagée du groupe** : invariante seulement si la communication passe par une barrière de groupe, que la traduction doit conserver. Sans barrière entre l'écriture et la lecture : non prouvé.
- **Atomiques** : l'attribution des valeurs dépend de l'ordre ; toute attribution est valide au niveau source. Classe à part, « invariant à l'ordre près ».
- **Dérivées en pixel** : dépendent des voisins du quad, définis par la rastérisation et non par la partition. La classe `Own` s'entend alors « fonction des entrées du quad », et l'invariance porte sur les partitions qui conservent les quads. Les lanes auxiliaires font partie du masque console ; les opérations de wave du DXIL les excluent sauf option du modèle de shader 6.7.

## 5. Trois niveaux de spécialisation

| Niveau | Condition | Émission | Exactitude par |
|---|---|---|---|
| 1. Universel | aucune | par lane, comme aujourd'hui | simulation lane par lane ; les opérations collectives exigent déjà une largeur de wave fixée |
| 2. Par wave, indépendant de la partition | invariance prouvée (section 3) | sauts uniformes sur « une lane active », scalaires émis une fois par wave | le théorème |
| 3. Matériel | waves hôtes identiques à celles de la console (largeur, correspondance lane ↔ invocation, quads, lanes auxiliaires) : résultat de la sonde (`crates/larp-shader/vir/probes/wave_layout.hlsl`, exécutée depuis sur la carte du propriétaire : section 11), par étage et par famille de GPU | identique au niveau 2 | identité des waves, sans besoin d'invariance |

Le niveau 3 est le plus général là où la sonde réussit : tout programme, même non invariant, peut y être émis par wave. Le niveau 2 étend le bénéfice aux hôtes et aux étages où la correspondance échoue.

## 6. Spécialisation par région

L'invariance se compose. Une région à entrée et sortie uniques peut choisir son niveau indépendamment si, à ses frontières, tout l'état vivant est de classe `Draw`, `Own` ou `OwnMask` : chaque lane y porte alors un état qui ne dépend que d'elle, représentable dans les deux modèles. Les conversions sont les nœuds explicites de l'IR typée :

- par lane → par wave : un scalaire `Cons` ou `Draw` se lit par `first_lane`, exact parce que toutes les lanes actives portent la même valeur ; un scalaire seulement `Own` ne peut pas devenir scalaire de wave et reste vectoriel dans la région ;
- par wave → par lane : `broadcast`.

Une valeur `Coll` ou un `Cons` dont la condition n'est pas établie ne peut pas franchir une frontière entre deux niveaux.

## 7. Mise à l'épreuve sans matériel

L'invariance est une propriété du programme console seul. On peut donc la tester sur l'interpréteur console, sans traducteur :

- **Test métamorphique** : exécuter le même programme sous des partitions tirées au hasard (largeurs, regroupements, ordre des lanes) et comparer les observables par invocation.
- **Contrôle de l'analyse** : un programme classé invariant dont un observable varie avec la partition démontre une faille de l'analyse ; il rejoint le corpus.
- **Mesure de précision** : un programme non classé invariant mais constant sous des milliers de partitions désigne un motif de déclassification manquant.
- **Contrôle du backend** : la traduction par wave d'un programme prouvé invariant, exécutée par l'interpréteur DXIL sous plusieurs partitions, doit stocker ce que stocke l'interpréteur console.

## 8. La métrique de divergence comme fonction objectif

Le choix du niveau, région par région, est un problème d'optimisation sous contrainte : minimiser un coût prédit (valeurs vectorielles vivantes, fusions divergentes, instructions) parmi les affectations que l'analyse autorise. La métrique de divergence du laboratoire fournit ce coût. Elle reste un modèle tant qu'elle n'est pas calibrée contre les compteurs de registres que rapporte Radeon GPU Analyzer pour les mêmes modules.

## 9. Questions ouvertes

1. La preuve détaillée du théorème, en particulier pour les boucles où des lanes sortent à des itérations différentes.
2. La proportion des programmes du titre qui passent l'analyse. Inconnue sans les fichiers du jeu ; le laboratoire devra la compter.
3. Le comportement du compilateur AMD Windows face à un saut sur `WaveActiveAnyTrue` : hypothèse d'un saut scalaire, à vérifier sous Radeon GPU Analyzer.
4. L'analyse doit lire la sémantique des instructions dans la table de l'IR typée, pas la redécrire : c'est l'enseignement des cinq règles fausses.

## 10. Rapport avec la preuve de concept de l'IR typée

La preuve de concept de [12-ir-typee.md](12-ir-typee.md) émet un programme sous les niveaux 1 et 2 pour une région masquée et une boucle de wave, et les confronte à l'interpréteur console sous dix partitions (waves de 64, 32, 16, 7 et 1 lanes, dans l'ordre et mélangées). C'est une forme réduite du « contrôle du backend » de la section 7 : programme éligible exact partout dans les deux formes ; programmes dépendants du regroupement exacts seulement sur la partition de la console sous la forme par wave, et jamais sous la forme par lane ([04-architectures-alternatives.md](04-architectures-alternatives.md), 4.9.2). Elle utilise un prédicat d'éligibilité suffisant (P1 à P7 de [vir-design.md](vir-design.md), 3.3), dont seuls P5 et la partie « première lane » de P4 sont écrits (`lower::grouping_free`), plus restrictif que le théorème visé : P4 refuse la boucle en cascade que la section 3 déclassifie. Ses conteneurs ont depuis tourné sur la carte du propriétaire : la forme par wave reproduit la console sur 14 cas sur 14 pour les deux programmes dépendants du regroupement, la forme par lane 0 et 2 sur 14 ([13-flot-par-wave.md](13-flot-par-wave.md), 13.4).

## 11. Ce qui a été implémenté, et ce qui reste conjecture

L'analyse de la section 3 existe (`emit/partition.rs`, entrée `larp_shader::emit::partition`), avec une émission par région derrière `LARP_WAVE_FLOW=proven` ([13-flot-par-wave.md](13-flot-par-wave.md), 13.2 et 13.3). Elle n'est pas construite sur la table de l'IR typée, qui reste un code de test : elle lit les effets dans les ensembles de l'abaissement (`sites::reads_of`, `Inst::reads`, `Inst::writes`) et dans `Structured`, sans redécrire les opérations, sauf à deux endroits signalés dans le code.

| Élément de la conception | Implémenté ? | Écart |
|---|---|---|
| Classes `Draw`, `Own`, `OwnMask`, `Cons(m, v)`, `Coll` (section 3) | oui | une sixième classe, `Unproven(raison)`, sépare « aucune règle ne couvre » de « dépend de la wave » ; le `m` de `Cons(m, v)` est l'ensemble des régions qui contiennent la définition, pas un masque ; `Draw` est repris tel quel de `scalar.rs` |
| Sources de `Coll` | oui | s'y ajoutent l'indice de la wave dans le groupe (`GroupInfo`), les dérivées implicites, EXEC nommé comme donnée, SCC d'une opération sur masques lu autrement que par un branchement, `VCCZ`/`EXECZ` comme source, et un scalaire écrit sous un masque et lu hors de lui (la forme W1) |
| Déclassification 1, saut « aucune lane active » | oui | conditions explicites : les lanes en attente hors de tout EXEC de la région, tout masque transmis par la région égal dans ces lanes à ce qu'elles tiennent seules (`Flow::settle`), et la jonction au post-dominateur |
| Déclassification 2, boucle en cascade | oui | reconnue par sa forme (celle de `Tracer::waterfall`), généralisée à toute valeur par `Flow::waterfall`, et seulement sans scalaire porté d'un passage au suivant |
| Effets mémoire (section 4) | en partie, **plus conservateur** | une lecture n'est prouvée qu'à travers une vue où le programme n'écrit ni ne fait d'atomique. Non prouvés : la mémoire du titre par adresse, la LDS (même derrière une barrière de groupe, que la conception acceptait), les atomiques (que la conception classait « invariants à l'ordre près »). Les écritures de deux invocations à la même adresse ne sont **pas cherchées** : hypothèse nommée, alors que la conception voulait les signaler |
| Dérivées en pixel, quads | non | l'analyse ne couvre que les programmes de calcul (pixel, sommet et mesh rendent `not a compute program`) ; les dérivées implicites sont `Coll` |
| Verdicts par programme | oui | `Invariant`, `ConsoleWaves` (une dépendance collective atteint un observable), `Unknown` (première raison non prouvée) |
| Niveau 2, émission par wave (section 5) | oui, **par région** et non par programme | `Proof::wide` : une région est prise par toute la wave hôte si elle est invariante, qu'aucun scalaire n'en sort, que tout scalaire lu de l'extérieur est `Draw`, et qu'elle ne contient ni lecture de première lane non `Draw` ni valeur non prouvée ; sans `WaveSize` déclaré |
| Spécialisation par région et conversions `first_lane` / `broadcast` aux frontières (section 6) | non | les conditions de `Proof::wide` rendent les conversions inutiles : rien de `Cons` ne franchit une frontière |
| Niveau 3, waves hôtes identiques à celles de la console | la sonde existe et a tourné | mesuré sur la carte du propriétaire : oui pour les groupes de calcul à une dimension, non (blocs 2x2) pour les groupes à deux dimensions, dont la disposition console est inconnue. L'élargissement existant (`widen`, `LARP_AMD_WIDEN`) s'appuie sur ce niveau en déclarant `WaveSize` ([13](13-flot-par-wave.md), 13.1) |
| Test métamorphique (section 7) | oui | `programs_proven_invariant_store_the_same_in_any_waves`, huit partitions ; sur 12 000 programmes du générateur : 5 870 prouvés invariants, **0** d'entre eux variants ; 3 156 invariants à l'observation mais non prouvés, par raison ([13](13-flot-par-wave.md), 13.4) |
| Contrôle du backend (section 7) | oui | le portail du fuzzer compare la forme élargie à la forme par lane sur des waves hôtes de 1 à 64 lanes : 13 066 traductions changées sur 20 000 graines, 0 constat ajouté (sur la branche, avant les corrections F1 à F3) |
| Métrique de divergence comme fonction objectif (section 8) | non | calibrée sur la carte du propriétaire, elle n'est pas utilisable (Spearman 0,61 et 0,75 contre un seuil de 0,8) ; le choix se fait sur les compteurs de RGA |

**Ce qui reste conjecture ou inconnu.**

1. **Le théorème** de la section 3 : sa preuve n'est pas écrite. Tout repose sur le test métamorphique, sur des programmes synthétiques du générateur (calcul seulement, sans LDS, images, mémoire du titre, 16 ou 64 bits).
2. **La proportion des programmes du titre** qui passent l'analyse (question 2) : le laboratoire la compte (`viper-lab report`, section « Partition invariance », pondérée par le temps de la carte), mais aucun dump n'a encore été analysé ([15-campagne-cache-chaud.md](15-campagne-cache-chaud.md), étape 4).
3. **Le compilateur AMD face à `waveAnyTrue` / `waveAllTrue` sans `WaveSize`** (question 3) : ni son acceptation, ni son code, ni l'absence de plantage ne sont vérifiés. Le seul indice est négatif : une forme élargie voisine a fait planter `amdxc64` sur RX 9070 XT (`c1eee35dbc50a9ef`).
4. **L'effet sur la performance** : sur quatre programmes synthétiques, la forme élargie a toujours plus d'instructions DXIL et zéro branchement divergent ; lequel l'emporte est inconnu.
5. **La question 4** (lire la sémantique dans la table de l'IR typée) n'est résolue qu'à moitié : l'analyse ne redécrit pas les opérations, mais elle lit les ensembles de l'abaissement, pas la table.
