# Les options du traducteur comme valeur

Branche `viper/autolab-options`, sur `viper/autolab`. Réponse à la question Q1 de l'audit ([audit.md](audit.md)) : un même processus traduit maintenant un programme sous plusieurs jeux d'options, sur plusieurs threads à la fois, et obtient les octets qu'un processus lancé avec le même environnement obtiendrait. Le jeu, qui ne se sert pas de la portée, traduit comme avant.

## Les options et leurs sources

Avant ce changement, chaque option était lue par une fonction libre de `larp-shader`, selon trois régimes. Ils restent tels quels hors portée.

| Option | Accesseur | Source hors portée | Défaut |
|---|---|---|---|
| `LARP_SHADER_LOOP_LIMIT` | `emit::loop_limit` | `OnceLock`, build `diagnostics` seulement | 2^20 |
| `LARP_LOOP_REPORT` | `emit::loop_report` | `OnceLock`, build `diagnostics` seulement | non |
| `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES` | `emit::loop_exit`, `emit::join_edges` | `OnceLock` | oui sous Windows, non sous Wine |
| `LARP_SCALAR_MEMORY` | `emit::scalar_memory` | `OnceLock` (surcharge de test `TEST_SCALAR_MEMORY`) | non |
| `LARP_WAVE_FLOW` | `emit::wave_flow` | `OnceLock` | `off` |
| `LARP_SHADER_OPT` | `emit::shader_opt` | `OnceLock` | toutes les passes (127) |
| `LARP_NO_LIVE_QUADS` | `no_live_quads` (privé) | `OnceLock` | liste par défaut sur AMD, plus la liste apprise |
| `LARP_MESH_EDGE_FLAGS`, `LARP_MESH_COUNTS` | `mesh_edge_flags`, `lower::mesh_counts_exact` | `OnceLock` | non |
| `LARP_FAST_LEGACY_MUL=guarded` | `lower::guarded_legacy_mul` | `OnceLock` | non |
| `LARP_LEGACY_MUL_FORM`, `LARP_LEGACY_MUL_PROOFS`, `LARP_FMA_FORM` | `lower::legacy_mul_form`, `legacy_mul_proofs`, `fma_form` | `OnceLock` (surcharges de test pour les deux derniers) | forme de l'hôte, non, `fmad` |
| `LARP_AMD_WIDEN` | `lower::amd_widens` | `OnceLock` | `39f0e9aeb156a61c` |
| `LARP_FAST_LEGACY_MUL=1` | `lower::fast_legacy_mul` | relue à chaque appel | non |
| `LARP_BVH_FENCES` | `emit::bvh_fences_enabled` | relue à chaque appel | oui sur AMD |
| `LARP_HEAP_FIRST_LANE` | `emit::heap_first_lane` | relue à chaque appel | oui sur AMD |
| `LARP_DEFER_DISCARDS` | `emit::defer_pixel_discards` | relue à chaque appel | non |
| `LARP_HEAP_NONUNIFORM` | `emit::heap_nonuniform_programs` | relue à chaque appel | `3e28ebd6128bd351` sur AMD RDNA 2 |
| `LARP_NATIVE_HALF_OPS` | `half_convert::native_ops` | relue à chaque appel | ce que la sonde de l'hôte a dit |
| hôte AMD, RDNA 2, RDNA 4, vague maximale | `host_is_amd`, `host_is_rdna4`, `host_max_wave`, `host_uses_wave32` | atomiques globaux (`set_host_*`) | rien de dit |
| fin du tas de vues, fin des vues du titre | `view_heap_limit`, `view_title_limit` | atomiques globaux | 0 |
| conversions demi-flottant natives, opérations, minima | `half_convert::native`, `native_ops`, `native_min_max` | atomiques globaux | non |
| programmes appris (`no-live-quads-learned.txt`) | `learned` (privé) | `OnceLock`, le premier appel tient | aucun |

Les six variables relues à chaque appel gardent hors portée exactement leur comportement : un changement d'environnement en cours de processus change la traduction suivante, et une traduction parallèle peut voir l'ancienne et la nouvelle valeur. Dans une portée, elles sont lues une fois, à la construction de la valeur.

`crate::SWITCHES` (`crates/larp-shader/src/lib.rs`) nomme maintenant ces vingt variables et elles seules : `LARP_HOST_WAVE`, que rien ne lisait, en sort ; `LARP_AMD_WIDEN` et `LARP_NO_LIVE_QUADS` y entrent. Un test le vérifie dans les deux sens (ci-dessous).

## La valeur `Options`

`crates/larp-shader/src/emit/options.rs`, réexporté par `larp_shader::emit` :

- `HostModel` : ce que l'hôte dit au traducteur avant de traduire, dix champs publics (`amd`, `rdna2`, `rdna4`, `max_wave`, `view_heap_limit`, `view_title_limit`, `native_half`, `native_half_ops`, `native_min_max`, `learned_no_live_quads`). `HostModel::current()` lit ce que les setters du processus ont reçu.
- `Options` : chaque commutateur tel que son analyseur le lit, plus un `HostModel`. Champs privés au traducteur ; on la construit par `Options::from_env()` (l'environnement du processus et `HostModel::current()`) ou par `Options::from_vars(|nom| ..., hôte)` (des variables données, lues comme un processus avec cet environnement les lirait). Les deux passent par les fonctions d'analyse existantes (`parse_shader_opt`, `parse_loop_limit`, `parse_no_live_quads`, `parse_legacy_mul_form`, `parse_fma_form`, `parse_amd_widen`, `parse_heap_nonuniform`), avec les mêmes `trim`, la même casse et la même lecture des valeurs non UTF-8 (`var` ou `var_os` selon la variable). Les défauts qui dépendent de l'hôte (`LARP_BVH_FENCES`, `LARP_HEAP_FIRST_LANE`, `LARP_NATIVE_HALF_OPS`, `LARP_HEAP_NONUNIFORM`, `LARP_NO_LIVE_QUADS`) ou de Wine (`LARP_LOOP_EXIT`, `LARP_JOIN_EDGES`) restent des tri-états résolus contre le `HostModel` de la valeur.
- `with_options(&options, || ...)` : toute traduction faite dans la fermeture, sur ce thread, lit `options`. La portée est un `thread_local` ; elle s'emboîte, et l'ancienne revient à la sortie, déroulement d'une panique compris. Les autres threads ne la voient pas : N threads, chacun dans sa portée, traduisent en même temps sous N jeux d'options.

Ordre de lecture d'un accesseur : les surcharges de test (`TEST_*`, `#[cfg(test)]`) et les variantes internes du traducteur (`with_forced_wave32`, `with_lane_pairs`, etc.) gardent leur rang ; la portée remplace ensuite les sources du processus ; sans portée, la source d'avant. Vingt-neuf accesseurs ont reçu la même garde de trois lignes, juste avant leur source d'avant ; le code en dessous n'a pas changé, à trois retouches près sans effet sur le résultat : `heap_nonuniform_programs` délègue à `heap_nonuniform_of` (le même calcul, partagé avec la portée), `host_uses_wave32` et `host_runs_wave64` passent par `host_max_wave`, et le clamp du tas de vues passe par `view_heap_limit`.

Ce que la valeur ne couvre pas : la fonctionnalité `diagnostics` du build (elle fixe `loop_limit`, `loop_report` et les sites comptés), Wine (propriété du processus) et les règles par hachage compilées dans le traducteur. Une clé de cache d'autoréglage doit donc prendre `larp_shader::SOURCES`, le mode `diagnostics`, l'empreinte des options et le programme.

## Sérialisation canonique

`Options::settings()` donne la liste triée des réglages tels que la traduction les prend : chaque commutateur sous le nom de sa variable, avec une valeur que son analyseur relit à l'identique, puis les champs d'hôte lus directement (`host.amd`, `host.max_wave`, `host.native_half`, `host.native_min_max`, `host.rdna4`, `host.view_heap_limit`, `host.view_title_limit`). Les défauts que l'hôte ou Wine décident sont résolus (`LARP_LOOP_EXIT=1` sous Windows, `LARP_BVH_FENCES=1` sur AMD, la liste effective de `LARP_HEAP_NONUNIFORM` et de `LARP_NO_LIVE_QUADS`, `none` pour une liste vide, `all` pour tous les programmes). Les champs d'hôte qui n'agissent qu'à travers un de ces défauts (`rdna2`, `native_half_ops`, la liste apprise) n'apparaissent que là. `Options::canonical()` en fait un texte, une ligne `nom=valeur` chacun ; `Options::digest()` est son BLAKE3 en hexadécimal.

Conséquences : deux écritures d'un même réglage (`LARP_SHADER_OPT=0x7f` et rien, `LARP_LOOP_EXIT=1` et rien sous Windows, ` 1 ` et `1`) donnent le même texte ; deux options qui traduisent différemment ne le peuvent pas, puisque chaque valeur lue par le traducteur y figure. Le texte, rendu comme variables à `from_vars` avec le même hôte, redonne le même texte. Le format est figé par un test qui compare le texte des options vides à une constante : le changer est un acte délibéré.

`viper-lab` l'écrit dans chaque `dxil.json` (`settings`, `settings_digest`) : c'est le `variant.settings` du format `viper.run/1` d'[architecture.md](architecture.md).

## `viper-lab translate`

Par défaut, toutes les stratégies sont traduites dans le processus de `viper-lab` : chacune devient une valeur `Options`, et ses programmes sont traduits sur `--jobs` threads dans `with_options`. Le modèle d'hôte passe dans la valeur ; `viper-lab` n'appelle plus aucun `set_host_*`. `--isolate` garde l'ancien mode, un processus `worker` par stratégie, pour qu'un plantage du traducteur n'emporte que sa stratégie.

Une stratégie prend ses commutateurs d'elle seule : les variables de `SWITCHES` posées dans le shell ne sont plus héritées (le worker de `--isolate` les reçoit retirées de son environnement), et la commande nomme sur la sortie d'erreur celles qu'elle laisse. Le modèle d'hôte (`LAB_HOST_*`, `LARP_HOST_MAX_WAVE`, `LARP_VIEW_*`) et `LAB_UNIFORM_READONLY_LOADS` viennent de la stratégie, sinon du shell, sinon de leur défaut. `dxil.json` garde `host` et `switches` (les commutateurs que la stratégie pose) et ajoute `settings` et `settings_digest`. Le test de stratégies intégrées vérifie maintenant que chaque variable de chaque stratégie intégrée est un commutateur ou un champ du modèle d'hôte.

## Les tests d'équivalence

Dans `crates/larp-shader/options_tests.rs`, monté depuis `emit` comme `difftest` (hors de `src`, il n'entre pas dans `SOURCES`). Le corpus : 17 programmes de calcul synthétiques écrits instruction par instruction et emballés comme le compilateur de la console les emballe, puis passés par `emit::translate`, le chemin complet du jeu. Chacun est là pour un commutateur ou un champ d'hôte : produit legacy de registres et de comptes, `v_fmac_f32`, `v_rcp_f32` et minima, conversions demi-flottant, sauts par masque de lanes (scalaire et vectoriel, vagues de 32 et de 64), branche uniforme, boucle par lane, première lane, `v_mbcnt` et `s_bcnt1` en vague de 64, lecture scalaire de la mémoire du titre, descripteur joint derrière un saut par lane, vue de constantes. Les programmes de `difftest` ne sont pas accessibles d'ici sans modifier `difftest`, que d'autres travaux tiennent ; il n'existe pas de conteneur console dans le dépôt.

(a) et (c), `options_translate_as_a_process_of_their_environment`. Cinquante cas : deux hôtes de base (aucun hôte dit, et l'hôte que `viper-lab` prend pour une RX 6700 XT), 37 cas d'un commutateur posé, 11 cas d'un champ d'hôte changé. Pour chaque cas, un processus neuf (le binaire de test relancé, tous les `LARP_*` du shell retirés) reçoit les variables du cas, dit l'hôte aux setters, vérifie que `Options::from_env()` égale la valeur que le processus parent construit par `from_vars`, traduit le corpus sans portée puis dans `with_options(&Options::from_env())` (mêmes octets exigés, c'est le (a)), et écrit l'empreinte de chaque traduction. Le processus parent traduit le même corpus dans une portée de la même valeur : les 50 × 17 empreintes sont égales. Chaque cas déclare s'il change au moins un programme par rapport à son hôte de base ; une option que la portée ignorerait donnerait les octets de la base, différents de ceux du processus qui l'a lue, et le test échouerait. Effets observés :

| Cas | Programmes changés |
|---|---|
| `LARP_SHADER_OPT=0`, `=1`, `host.view_heap_limit`, `host.view_title_limit` | les 17 |
| `LARP_LOOP_EXIT=0` | boucle par lane |
| `LARP_JOIN_EDGES=0` | les trois sauts d'un registre (scalaire en vagues de 32 et de 64, vectoriel) et la branche uniforme |
| `LARP_SCALAR_MEMORY=1` | lecture de la mémoire du titre |
| `LARP_WAVE_FLOW=proven` | saut vectoriel |
| `LARP_FAST_LEGACY_MUL=1`, `LARP_LEGACY_MUL_FORM=or`, `masked`, `fast`, `host.rdna4` | les deux produits legacy |
| `LARP_FAST_LEGACY_MUL=guarded`, `LARP_LEGACY_MUL_PROOFS=1` | produit de comptes |
| `LARP_FMA_FORM=fast`, `split` | `v_fmac_f32` |
| `LARP_NATIVE_HALF_OPS=1`, `host.native_half`, `host.native_half_ops` | conversions demi-flottant |
| `LARP_HEAP_NONUNIFORM=<hachage>` | le programme nommé |
| `LARP_AMD_WIDEN=all`, `=<hachage>` (hôte AMD) | descripteur joint |
| `host.amd` | le programme de `v_rcp_f32` et le descripteur joint |
| `host.native_min_max` | le programme de `v_rcp_f32` (ses `v_max_f32` et `v_min_f32`) |
| `host.max_wave=32` | `v_mbcnt` et `s_bcnt1` en vague de 64 |
| `LARP_SHADER_OPT=0x7f`, `LARP_LOOP_EXIT=1`, `LARP_LEGACY_MUL_FORM=minabs`, `LARP_AMD_WIDEN=off`, `LARP_HEAP_NONUNIFORM=off`, `host.rdna2`, `host.max_wave=64`, liste apprise | aucun : la valeur par défaut, ou rien à quoi s'appliquer |
| `LARP_BVH_FENCES`, `LARP_HEAP_FIRST_LANE`, `LARP_DEFER_DISCARDS`, `LARP_MESH_COUNTS`, `LARP_MESH_EDGE_FLAGS`, `LARP_NO_LIVE_QUADS`, `LARP_LOOP_REPORT`, `LARP_SHADER_LOOP_LIMIT` | aucun : programmes BVH, pixel ou mesh, ou build `diagnostics` |

Pour ces derniers, `every_switch_reaches_its_accessor` vérifie dans une portée que chaque accesseur rend la valeur posée (35 vérifications, tous les commutateurs et tous les champs d'hôte), et `options_read_every_switch_and_no_other` vérifie que `from_vars` lit exactement les noms de `SWITCHES` et que chaque littéral `"LARP_…"` des sources du traducteur (hors périphérique de test, bibliothèque du validateur et `lib.rs`) en fait partie : une variable ajoutée sans passer par `Options` fait échouer le test.

(b), `a_b_a_on_one_thread` : sur un thread, A puis B puis A redonnent deux fois les octets de A ; B égale ce qu'un thread neuf obtient sous B ; A et B diffèrent.

(d), `threads_with_their_own_scopes` : les 31 jeux d'options des cas qui changent quelque chose et des deux bases, un thread chacun, trois tours chacun en même temps, égalent la traduction séquentielle de chaque jeu.

Plus `a_scope_ends_with_its_closure` (emboîtement, sortie par panique), `settings_name_what_is_translated` (écritures équivalentes, relecture du texte), `the_settings_of_no_switch_and_no_host_read_as_they_did` (format figé). Côté `viper-lab` : `strategies_in_this_process_write_what_their_own_processes_write` traduit sept stratégies intégrées dans le processus et les compare octet pour octet au `dxil.json` qu'écrit, pour chacune, un processus lancé avec l'environnement que `--isolate` lui donne ; `a_strategy_takes_its_switches_from_itself_alone` vérifie qu'un commutateur du shell n'est pas pris et qu'un champ d'hôte du shell l'est.

## Conséquences pour la clé du cache de shaders

La clé (`crates/larp-gpu/src/shader_cache.rs`) est `build()`, calculée une fois par processus, plus une partie par entrée. `build()` hache soit les sources du traducteur (`larp_shader::SOURCES`) soit ses révisions vérifiées par l'outil de manifeste, puis `host_values`. `host_values` hache des valeurs résolues (limite de boucle, limites du tas, vagues, clôtures BVH, première lane, sortie de boucle, arêtes, conversions, RDNA 4, mémoire scalaire, flot par vague, vague maximale, liste non uniforme effective, `LARP_NO_LIVE_QUADS` résolu, passes) et, pour chaque nom de `SWITCHES`, la valeur brute de l'environnement (depuis `viper/up-cache`, seulement pour les commutateurs posés, et sans la version du paquet : [../nuit/cache.md](../nuit/cache.md)). La partie par entrée prend le mode 32 lanes, le drapeau `diagnostics`, les règles par hachage du programme, et un octet par programme pour la liste apprise et `LARP_AMD_WIDEN`.

Ce qui change, une fois :

- `SOURCES` change, comme pour toute modification de `crates/larp-shader/src` : la prochaine partie retraduit chaque shader. Le manifeste `translation-manifest.txt` ne contient aucun profil sur `viper/autolab`, la clé était donc déjà celle des sources ; rien d'autre à régénérer. Les traductions elles-mêmes restent identiques octet pour octet (le jeu ne prend pas de portée, et les tests `bytes_are_as_before_*` de `difftest` et `scalar_tests` gardent leurs empreintes fixées) : ce qui est refait, c'est la traduction, pas son résultat.
- `host_values` : `LARP_HOST_WAVE` n'y entre plus (il n'agissait sur rien) ; `LARP_NO_LIVE_QUADS` y entre aussi en valeur brute, en plus de sa valeur résolue (sans effet sur le partage : la valeur résolue y était déjà) ; `LARP_AMD_WIDEN`, désormais dans `SWITCHES`, est exclu de la boucle, puisque chaque programme qu'il prend est déjà clé par son octet par programme, et qu'un changement de liste ne doit retraduire que les programmes ajoutés ou retirés ; le fournisseur de l'hôte (`host_is_amd_now`) y entre, parce que la traduction en dépend directement (`v_med3_f32`, `v_rcp_f32`, minima demi-flottant, jointures de descripteurs) et qu'avec `LARP_BVH_FENCES`, `LARP_HEAP_FIRST_LANE` et `LARP_NO_LIVE_QUADS` posés à la main, rien d'autre dans la clé ne distinguait un hôte AMD d'un autre. C'était un trou de la clé, fermé ici.
- La signature d'hôte (`host_signature`) change avec `host_values` : un futur manifeste se régénère comme après tout changement du traducteur.

Aucune option ne manque à la clé : chaque champ de `Options` y entre par sa valeur résolue, par sa valeur brute, ou par programme, et `rdna2` n'agit qu'à travers la liste non uniforme effective qui y est. Un processus qui passerait par le cache en traduisant sous d'autres options que celles de son environnement (aucun aujourd'hui : le laboratoire appelle `stats::translate` sans cache) devrait mettre `Options::digest()` dans la partie par entrée ; c'est fait pour les options par programme du jeu (section « Options par programme dans le jeu » ci-dessous).

## Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | Validé sur la RX 6700 XT |
|---|---|---|---|---|---|
| `Options`, `HostModel`, `with_options`, gardes des accesseurs | oui | oui (tests d'équivalence) | oui (`cargo check` cible MSVC) | oui : jobs `portable` et `windows`, passage archived (`a1be5eb`) vert | en attente |
| Sérialisation canonique et empreinte | oui | oui | oui | oui : jobs `portable` et `windows`, passage archived (`a1be5eb`) vert | sans objet |
| `SWITCHES` corrigé | oui | oui | oui | oui : jobs `portable` et `windows`, passage archived (`a1be5eb`) vert | sans objet |
| Clé du cache : fournisseur, `LARP_AMD_WIDEN` par programme | oui | non (larp-gpu ne compile que pour Windows) | oui | oui : job `windows` (`a1be5eb`), tests sans carte | en attente : une partie pour vérifier qu'elle retraduit une fois puis sert le cache |
| `viper-lab translate` en processus, `--isolate`, `settings` | oui | oui | oui | oui : jobs `portable` et `windows`, passage archived (`a1be5eb`) vert | en attente : une campagne sur le dump du propriétaire |

Ce qui n'est pas vérifié : aucun programme pixel, mesh ou BVH dans le corpus, donc pas de comparaison d'octets pour `LARP_HEAP_FIRST_LANE`, `LARP_DEFER_DISCARDS`, `LARP_NO_LIVE_QUADS`, `LARP_MESH_*`, `LARP_BVH_FENCES` (seulement la valeur de l'accesseur) ; aucun test en build `diagnostics` ; aucune exécution sous Wine ; le jeu n'a pas tourné avec ce changement.

## Options par programme dans le jeu : `LARP_PROGRAM_OPTIONS`

Branche `viper/autolab-program-options`, sur `viper/autolab`. La chaîne du laboratoire capture un dispatch, le rejoue hors du jeu sous plusieurs traductions exactes du même programme et désigne la plus rapide. Il reste à la vérifier en jeu : même build, mêmes réglages, ce seul programme traduit autrement. Jusqu'ici toute option était globale ; ce fichier en donne à des programmes choisis.

### Le texte des changements

`Options::changed(&self, texte) -> Result<Options, String>` (`crates/larp-shader/src/emit/options.rs`) lit le texte de `viper-probe replay --translate` : des paires `NOM=VALEUR` séparées par des virgules, `NOM=` pour retirer un réglage, `as-captured` pour aucun changement. Chaque nom doit être un réglage de `Options::settings()` (les vingt commutateurs de `SWITCHES` et les sept champs `host.*`) ; un autre nom est refusé, comme une paire sans `=` ou sans nom, avec les messages du rejeu. Les changements s'appliquent aux réglages de la valeur, que `from_vars` relit ensuite comme un processus qui les aurait pour environnement et pour hôte : c'est ce que fait le rejeu sur les réglages d'un paquet. Les champs d'hôte que les réglages ne nomment pas (RDNA 2, sonde des opérations demi-flottant, liste apprise) restent ceux de la valeur. Sur les options d'un paquet ils sont à leur défaut, comme dans le rejeu ; dans le jeu ce sont ceux de la carte, si bien que `LARP_HEAP_NONUNIFORM=` y redonne le défaut de la RX 6700 XT. Une limite vient du format : une valeur ne peut pas contenir de virgule, donc une liste de plusieurs hachages ne s'écrit pas.

Deux compléments. `Options::changes_from(&base)` donne les réglages où une valeur diffère de `base`, chacun `nom=valeur` comme dans `canonical()`, séparés par des espaces, vide pour deux valeurs qui traduisent pareil (`LARP_SHADER_OPT=0x7f` ne change rien). `larp_shader::emit::program_hash(conteneur)` donne le hachage sous lequel le traducteur connaît un programme : les seize premiers chiffres hexadécimaux du BLAKE3 du conteneur, ceux des journaux, des listes de `LARP_AMD_WIDEN` et des règles par hachage.

Le rejeu lit maintenant ses changements par `changed` (branche `viper/autolab-chain`, [autolab.md](autolab.md)). Les tests fixent que `changed` donne, sur les réglages d'un paquet, exactement les options que le rejeu construisait avant.

### Le fichier

`LARP_PROGRAM_OPTIONS=<chemin d'un fichier texte>`. Une ligne par programme : le hachage, seize chiffres hexadécimaux exactement (majuscules ou minuscules, sans `0x`), un blanc, puis le texte des changements. Les lignes vides et tout ce qui suit un `#` sont ignorés.

```text
# la variante gagnante du rejeu
39f0e9aeb156a61c LARP_SHADER_OPT=0, LARP_FMA_FORM=fast
3e28ebd6128bd351 as-captured   # témoin : les options du processus, sous une clé à part
```

La lecture est stricte et ne fait jamais tomber le jeu. Une ligne sans changements, un hachage mal formé, un texte qui ne se lit pas, un nom inconnu, un programme déjà listé plus haut ou le changement d'un réglage du processus donne l'avertissement `LARP_PROGRAM_OPTIONS: line N: <raison>; the line is left out`, et seule cette ligne est ignorée. Un fichier illisible donne un avertissement, et aucun programme n'a d'options propres.

Trois réglages appartiennent au processus et sont refusés s'ils changent : `host.view_heap_limit` et `host.view_title_limit`, d'où découlent la disposition du tas de vues de l'hôte, `heap_view_slot` et `loop_report_slot`, que l'hôte remplit pour tous les programmes à la fois ; `LARP_LOOP_REPORT`, dont l'hôte ne place le tampon que si le processus l'a demandé. Un programme traduit avec d'autres valeurs lirait des places que l'hôte ne remplit pas. Écrits avec la valeur du processus, ils passent.

### Ce que le jeu en fait

Le fichier est lu une fois, à la première traduction, quand le modèle d'hôte et les limites du tas de vues sont posés. Les options d'un programme listé sont alors `Options::from_env()`, celles sous lesquelles le processus traduit hors portée, changées par sa ligne. Sans la variable, le coût est une lecture de `OnceLock` par traduction : `program_options::of` rend `None` sans même hacher le conteneur.

`crates/larp-gpu/src/program_options.rs` donne `of(conteneur)`, `translating(conteneur, f)` et `under(options, f)`. Les chemins qui traduisent un programme pour le jeu passent par eux :

- `shader_cache::translation`, sous `host_shader` et `host_shader_quad_masked` : la traduction d'un `Shader` et sa variante au masque de quad, à la création des pipelines comme au préchauffage. Le calcul de la partie par entrée de la clé (mode 32 lanes, drapeau `diagnostics`, règles par hachage, octet par programme de la liste apprise et de `LARP_AMD_WIDEN`) et la traduction se font dans `with_options` des options du programme. `build()` est calculé hors de la portée : fait dedans au premier appel, il figerait la clé de tout le processus sur les options d'un seul programme.
- La vérification ponctuelle des entrées gardées (`spot_check`) retraduit sous les mêmes options ; sans cela chaque entrée listée vérifiée serait déclarée périmée, et la partie suivante retraduirait tout.
- Le paquet de dispatch (`passrec/package.rs`, build `diagnostics`) écrit dans `settings` et `settings_digest` les options du programme, pas celles du processus : un rejeu `as-captured` retraduit ainsi sous les options du DXIL capturé.
- `larp.exe translate`, avec ou sans `--pipelines` : chaque conteneur listé y est traduit dans la portée (`larp_hle::modules::d3d12x::program_options`).

L'outil de vérification du manifeste (`shader_manifest`, test ignoré) ne lit pas le fichier, volontairement : il traduit un corpus pour des profils d'hôte, pas pour le jeu.

Tout ce qui dérive de la traduction vient de la même traduction sous portée. L'hôte lie un programme d'après le `HostShader` qu'elle rend, gardé dans le `OnceLock` du `Shader` : la signature racine (données utilisateur, vues racine, échantillonneurs immédiats et statiques, vues indexées, demi-vues, vues par place), l'interface que le paquet de dispatch résume, et le code DXIL. La description d'un pipeline hôte et le nom de son blob compilé (`pipeline/blobs.rs`) hachent ce code : seuls les pipelines d'un programme listé se recompilent. Ce que l'hôte tire du conteneur console sans le traducteur (ressources lues, écritures, taille de groupe, test de profondeur avant le programme, compteurs de diagnostic `lane_reads` et `live_quad_kills`) ne lit aucune option. Les shaders que l'hôte fabrique à partir du DXIL traduit (géométrie des listes de rectangles, `rect_list_gs`, et pixel du masque de quad, `quad_mask_ps`) ne sont pas des programmes du titre : ils restent sous les options du processus et prennent la signature du DXIL traduit lui-même, donc s'accordent avec la variante.

### Le journal

À la lecture du fichier, une ligne `info` : `LARP_PROGRAM_OPTIONS: programs with options of their own`, avec `file` et `programs` (leur nombre). Puis, une fois par programme, à sa première traduction (ou au premier service de son entrée du cache), une ligne `info` : `LARP_PROGRAM_OPTIONS: this program is translated under options of its own`, avec `program` (le hachage), `changes` (les réglages qui diffèrent de ceux du processus, `changes_from`) et `digest` (`Options::digest()` des options du programme). Une campagne vérifie qu'une partie B a tourné la variante en cherchant la ligne du hachage et en comparant `digest` à l'empreinte que le laboratoire calcule : les options du paquet changées par le même texte. Les deux sont égales tant que le texte ne retire pas un commutateur dont le défaut vient de l'hôte, parce que les réglages du paquet sont ceux du processus A, même build et mêmes réglages.

### Clé du cache

La disposition de la partie par entrée ne change pas (`KEYED` octets, puis le conteneur). Pour un programme non listé, la partie traducteur reste `build()` : la clé est octet pour octet celle d'avant. Pour un programme listé, elle devient le BLAKE3 de `translator by sources, under a program's options\0`, de la clé par les sources et de `Options::digest()` des options du programme. Trois conséquences. Seules les entrées des programmes listés changent ; les autres programmes gardent leur traduction en cache et leurs pipelines compilés. La clé est propre à un programme et à un jeu d'options : retirer la ligne retrouve l'entrée d'avant, et deux variantes essayées l'une après l'autre gardent chacune la sienne. Enfin la clé d'un programme listé passe par les sources même quand le manifeste du dossier de cache nomme la sortie du programme : l'outil n'a traduit le programme qu'avec les réglages du processus, pas avec ceux d'une variante, donc une entrée listée n'est jamais servie après un changement du traducteur (depuis `viper/up-cache`, voir [../nuit/cache.md](../nuit/cache.md) ; `build()` y devient `keys()`, et la clé par révisions la clé par sortie).

Une fois, à cause du changement lui-même : les sources de `larp-shader` et le code de `shader_cache.rs` changent, donc la prochaine partie retraduit tout, comme après toute modification du traducteur.

### Garanties pour les programmes non listés

Aucune portée : `under(None, f)` appelle `f`, leur traduction suit le chemin d'avant. Leur clé est celle d'avant, ce que fixe un test. Rien de ce que le processus calcule pour lui-même ne voit le fichier : `LARP_PROGRAM_OPTIONS` n'est pas un commutateur du traducteur, il n'entre ni dans `SWITCHES` ni dans `host_values`, et `build()` est calculé hors de toute portée.

### Tests

- `larp-shader`, portables, dans `options_tests.rs` (hors de `src`, n'entre pas dans `SOURCES`), six tests : `changes_are_read_as_the_replay_reads_them` (les exemples des tests du rejeu, plus un nom inconnu, un champ d'hôte que les réglages ne nomment pas, un nom suivi d'un blanc) ; `changes_apply_to_a_packages_settings_as_the_replay_applies_them` (dix textes, sur les réglages du paquet des tests de `viper-probe`, donnent le même texte canonique que la construction actuelle du rejeu, reproduite dans le test) ; `changes_keep_the_host_the_settings_do_not_name` ; `changes_from_names_the_settings_that_differ` ; `changed_options_translate_as_their_switches` (le corpus traduit sous `changed("LARP_SHADER_OPT=0")` donne les octets d'un processus avec la variable posée) ; `a_program_is_known_by_its_hash`.
- `larp-gpu`, Windows, dans le job `windows` de la CI : trois tests de l'analyseur (`program_options::tests` : un fichier lu avec commentaires, majuscules et tabulation ; dix lignes fautives, chacune refusée avec son numéro et sa raison ; un réglage du processus à sa propre valeur accepté) et un test de clé (`shader_cache::tests::only_the_programs_the_file_lists_change_their_key` : un programme absent du fichier garde `build()`, deux variantes ont deux clés, deux écritures d'une même variante une seule, et la clé d'un programme listé ne dépend pas de `build()` mais de la clé par les sources). Ces quatre tests ont aussi tourné sur Mac, hors du dépôt, dans un crate de brouillon qui inclut `program_options.rs` et une copie de `translator_key`.

### Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | Validé sur la RX 6700 XT |
|---|---|---|---|---|---|
| `Options::changed`, `changes_from`, `program_hash` | oui | oui (six tests, `cargo test -p larp-shader` complet vert) | oui | en attente du job `portable` | sans objet |
| Lecture de `LARP_PROGRAM_OPTIONS` | oui | oui, hors dépôt (crate de brouillon) | oui (cible MSVC, avec et sans `diagnostics`) | en attente du job `windows` | en attente : une partie avec un fichier, ses avertissements et ses lignes de journal |
| Traduction sous portée : cache, vérification ponctuelle, paquet de dispatch, `larp.exe translate` | oui | non (larp-gpu ne compile que pour Windows) | oui | non : aucun test ne traduit un programme listé dans le jeu | en attente : une partie A sans fichier, une partie B avec la variante, la ligne du hachage et son `digest`, puis le temps du programme |
| Clé du cache par programme | oui | oui, hors dépôt (copie de `translator_key`) | oui | en attente du job `windows` | en attente : vérifier que la partie B ne retraduit que les programmes listés et que la partie suivante sans fichier ressert les entrées d'avant |

Ce qui n'est pas vérifié : aucune partie n'a tourné avec un fichier ; aucun test ne traduit un programme listé à travers `shader_cache::translation` (il faut l'appareil) ; le paquet de dispatch d'un programme listé n'a pas été écrit ni rejoué ; `larp.exe translate` n'a pas été lancé avec la variable.
