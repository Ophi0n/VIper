# Invariance par partitionnement des waves

Statut : conception. L'analyse de ce document est depuis implémentée, sous une forme plus conservatrice, dans `emit/partition.rs` : voir [13-flot-par-wave.md](13-flot-par-wave.md) ; ce qui suit reste la note de conception d'origine (au moment où elle a été écrite, l'analyse n'était ni implémentée ni mesurée). Il fixe les définitions, l'analyse statique visée, ses limites et la façon de la mettre à l'épreuve. Une preuve de concept voisine, plus étroite, existe dans l'IR typée (section 10 ci-dessous) ; le backend fidèle aux waves qu'elle émet est décrit dans [04-architectures-alternatives.md](04-architectures-alternatives.md), 4.9.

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
| 3. Matériel | waves hôtes identiques à celles de la console (largeur, correspondance lane ↔ invocation, quads, lanes auxiliaires) : résultat de la sonde (`crates/larp-shader/vir/probes/wave_layout.hlsl`, écrite, jamais exécutée), par étage et par famille de GPU | identique au niveau 2 | identité des waves, sans besoin d'invariance |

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

Ajouté pour situer ce document par rapport au code ; rien de ce qui précède n'est modifié sur le fond.

- **Ce qui existe.** La preuve de concept de [12-ir-typee.md](12-ir-typee.md) émet un programme sous les niveaux 1 et 2 pour une région masquée et une boucle de wave, et les confronte à l'interpréteur console sous dix partitions (waves de 64, 32, 16, 7 et 1 lanes, dans l'ordre et mélangées). C'est une forme réduite du « contrôle du backend » de la section 7 : programme éligible exact partout dans les deux formes ; programmes dépendants du regroupement exacts seulement sur la partition de la console sous la forme par wave, et jamais sous la forme par lane ([04-architectures-alternatives.md](04-architectures-alternatives.md), 4.9.2). Interprètes seulement, programmes synthétiques.
- **Ce qui n'existe pas.** L'analyse de la section 3 (classes `Own`, `OwnMask`, `Cons(m, v)`, `Coll`, déclassifications, effets mémoire) n'est pas implémentée. La preuve de concept utilise à la place un prédicat d'éligibilité suffisant (P1 à P7 de [vir-design.md](vir-design.md), 3.3), dont seuls P5 et la partie « première lane » de P4 sont écrits (`lower::grouping_free`). Ce prédicat est plus restrictif que le théorème visé : P4 exige que la valeur lue par une lecture de première lane soit prouvée identique dans toutes les lanes actives, ce qui refuse la boucle en cascade que la section 3 déclassifie.
- **Question ouverte 4.** La preuve de concept lit déjà les effets dans la table de l'IR typée (P5 est dérivé des ensembles lus et écrits de la table), ce qui répond en partie à la question 4 pour ce qu'elle implémente.
- **Mise à l'épreuve de la section 7.** Le générateur du fuzzer ([06-laboratoire.md](06-laboratoire.md), 6.4) produit déjà des programmes console aléatoires avec régions masquées et boucles, et la preuve de concept sait exécuter un module sous plusieurs partitions. Le test métamorphique de la section 7 n'est pas encore écrit ; il fait partie de l'analyse prévue à la feuille de route ([08-feuille-de-route.md](08-feuille-de-route.md)).
