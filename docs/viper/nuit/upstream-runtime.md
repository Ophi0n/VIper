# VIper : intégration des améliorations du runtime trouvées par l'audit de l'amont

Rédigé le 10 décembre 2026, branche `viper/up-runtime`, partie de `viper/autolab` à `e9e62ca`. Suite des fiches 2.5, 2.8, 2.9, 2.10, 2.12 et 2.13 de [upstream.md](upstream.md) (branche `viper/night`), pour la couche GPU (`crates/larp-gpu`) seulement. Rien n'a tourné sous Windows : la machine de travail est un Mac. Tout le code touché passe la vérification de types Windows (compilateurs C factices), avec et sans `diagnostics`, avec les tests et les bancs, et clippy n'y relève rien de nouveau ; `cargo tfast` et le test des catalogues de bancs passent sur le Mac. La branche n'est pas poussée : la CI Windows n'a encore exécuté aucun des nouveaux tests.

| Commit | Élément | Commutateur |
|---|---|---|
| `7c13edf` | Références de fence pour les signaux et attentes différés (LarpCity `6e1c82a2`) | aucun : correctif, actif |
| `9d5e17b` | Passe des vues de buffers du tas (lisan `455698a9`) | `LARP_OPT_HEAP_PASS=1` |
| `a877668` | Banc Criterion de la recherche des emplacements de cette passe | `cargo bench -p larp-gpu --features lab --bench heappass` |
| `a8e0d5f` | Textures de changement de mip préparées d'avance (lisan `18138c9b`) | `LARP_TEX_AHEAD=1` |
| `15e3ee6` | Ordre des workers de pipelines (LarpCity `1243a7b0`) | `LARP_PIPELINE_SPREAD=1` |

Les trois commutateurs de performance sont dans `perf_flags.rs`, lus une fois au démarrage, **coupés par défaut** (`env_opt_in`) : aucun n'a tourné sur une carte. Coupé, chacun rend le chemin d'avant, à la structure de données près pour la passe du tas (2.2).

## 1. Références de fence (fiche 2.5)

**Mécanisme.** Une file qui attend une fence (`Wait` d'une valeur pas encore atteinte) garde ce qu'on lui donne ensuite (`Held`, `queue.rs`) ; en mode tardif, un signal posé derrière des soumissions en vol attend dans la ligne de l'hôte (`Late::Signal`, `host.rs`). Les trois gardaient l'adresse de la fence en `usize`, sans référence COM. Si le titre relâche la fence avant que la file ne reparte ou que la ligne n'atterrisse, la couche lit `value` d'une fence libérée à chaque passe de `drain_held`, puis l'écrit et parcourt ses `waiters` (`fence::set`) : use-after-free. Le cas est plausible au moment où le titre détruit des objets (changement de niveau, réinitialisation du moteur de rendu), pas en régime établi.

**Porté.** `fence::FenceRef` prend une référence (`add_ref`) quand l'attente ou le signal est mis de côté, et la rend à sa destruction : quand l'élément est consommé, quand la file est relâchée avec ce qu'elle tient, quand la ligne est vidée. Un signal posé immédiatement ne prend rien. Écarts avec l'amont : la référence est rendue par `release_boxed` et non par la méthode `Release` du titre, pour que le comptage de `LARP_TRACE_DRYRUN` (`tracecount`) ne compte pas une libération que le titre n'a pas faite ; pas d'aide `settle_late_signal` (une ligne) ; nos `Held` n'ont pas d'opérations PIX.

**Tests (Windows, sans carte).** Quatre tests : `fence::test_fence::a_fence_ref_outlives_the_titles_release`, `queue::tests::held_waits_and_signals_keep_their_fences` et `a_queue_released_holding_a_wait_gives_its_fence_back`, `host::late_signal_tests::a_late_signal_keeps_its_fence_until_made_or_dropped`. Ils reproduisent le danger par ce qui l'observe sans comportement indéfini : le `Release` du titre sur une fence qu'une file attend doit rendre 1 (la fence vit) ; sur l'ancien code il rend 0, la fence est libérée, et l'assertion échoue de façon déterministe. Lire la fence libérée elle-même ne se teste pas sans sanitizer. Les tests suivent ensuite la vie complète : le signal est fait sur une fence vivante, la référence est rendue après, et une file relâchée rend celles qu'elle tient.

**Mesure de l'amont.** Aucune (P0) : un défaut lu dans le code, et deux tests unitaires dans le commit (l'audit en annonçait sept). ReVIctory annonce un gain de préparation de file sous WARP, sans rapport avec ce correctif ; rien n'en est repris.

**Validation restante.** Les tests dans le job `windows` de la CI au premier passage de la branche ; une session longue en build `diagnostics` avec un changement de zone et un retour au menu.

## 2. Passe des vues de buffers du tas (fiche 2.8)

**Mécanisme.** Pour les shaders qui choisissent leurs buffers dans le tas par un index calculé, `State::heap_buffers` (`draw.rs`) passe une fois par image sur les vues de buffers du tas : elle retrouve les emplacements qu'un événement nomme (écrits, vue terminée, copies hôte changées), refait leur vue, puis demande à la liste le rafraîchissement de chaque copie hôte sur l'étendue que ses vues couvrent. lisan mesure 3 à 6 ms par image sur le thread d'enregistrement qui l'exécute. Trois coûts sont visés :

- **trouver les emplacements qu'un changement touche** : chacune des quelque 90 000 plages surveillées était testée contre les changements de l'image. Elles sont maintenant rangées par début dans un `BTreeMap` ; un changement `[début, fin)` ne regarde que les plages qui commencent dans `[début − 1 Mio, fin)` et finissent après `début`, et les plages plus larges que 1 Mio (`WIDE_WATCH`) sont à part, testées une à une (`Picks::met`) ;
- **la liste des copies à rafraîchir**, refaite à chaque passe (6 400 copies, un `Arc` cloné chacune, « un cinquième de la passe ») : gardée d'une passe à l'autre (`Picks::refreshes`) et refaite seulement quand les bornes d'une étendue bougent ou qu'une copie arrive ou part ;
- **les rafraîchissements** : un verrou `deferred` de la liste par copie, plus une table globale `WHOLE` (verrou et hachage par copie non surveillée) qui limitait à un le rafraîchissement entier d'une copie par image. Maintenant un seul verrou pour toutes (`HostList::refreshes`, `Shadow::refresh_many`), et plus de table : la passe ne tourne qu'une fois par image (`FRAME`), donc la table n'écartait rien, sauf dans une course de deux threads d'enregistrement au changement d'image, où la passe tourne deux fois : avec le commutateur, une mémoire non surveillée y est alors copiée entière deux fois dans l'image au lieu d'une.

**Porté, et ce qui diffère.**

- Les bornes d'une étendue ne sont pas tenues dans des champs `lo`/`hi` comme chez lisan : `take` et `put` relisent le premier début et la dernière fin (`Span::ends`, deux lectures de `BTreeMap`) avant et après le changement, et invalident la liste gardée s'ils diffèrent. La liste gardée est donc par construction celle que la passe calculerait à neuf (même fonction `spans_of`), sans invariant à maintenir.
- Les plages larges sont aussi dans un `BTreeMap` (un seul type, une seule aide `watches`).
- Commutateur : `LARP_OPT_HEAP_PASS=1` prend `met`, la liste gardée et `refresh_many` ; coupé, la passe teste chaque plage (`scanned`), refait la liste et rafraîchit copie par copie avec la table `WHOLE` (`refresh_one_by_one`, le code d'avant déplacé tel quel). Les deux modes partagent la nouvelle structure (`BTreeMap` au lieu de `FastMap` pour les plages, invalidation de la liste) : une insertion coûte O(log n) au lieu d'un hachage, quelques microsecondes par image pour les quelques milliers d'emplacements revus.
- Un build `diagnostics` demande toujours les rafraîchissements un à un (pour ce que `Shadow::owned_use` y note) : le gain du verrou unique n'existe qu'en release.
- **Non porté** : la partie `heapfeed` du commit (compter après avoir lâché le verrou du tas fourni, un tampon par thread pour les morceaux d'une annonce). Elle est hors de la passe, sans mesure propre, et notre `heapfeed.rs` a divergé (chemin mappé, pas de copies `BIG`). Non porté non plus : la version LarpCity `549b0dfc` (l'audit demande d'en choisir une), dont la porte d'image monotone (`fetch_max`) fermerait la course ci-dessus ; à reprendre seule si la course se voit.

**Le nombre de rafraîchissements demandés ne change pas** (hors la course). Le travail de ces rafraîchissements se fait à la soumission et reste le même : le gain attendu est sur le thread d'enregistrement qui exécute la passe, pas directement sur « ms preparing ». Le lien avec les 9,0 ms d'intervalle « avant l'envoi d'une soumission » de la campagne n'existe que si ce thread est sur le chemin critique de l'image.

**Équivalence de la recherche par plage.** Une plage surveillée `[s, e)` et un changement `[a, b)` (après `joined`) se touchent, au sens de `meets`, si `a < e` et `s < b`. Une plage rangée par début a `e − s ≤ 1 Mio`. Si `s < a − 1 Mio`, alors `e ≤ s + 1 Mio < a` et elle ne touche pas : la borne basse de la recherche n'écarte rien. La borne haute exclusive `(b, 0)` garde exactement les `s < b`, et le test `e > a` fait le reste. Les plages larges sont testées comme avant. Le test `draw::tests::the_slots_met_are_those_a_scan_of_every_watch_finds` (Windows) compare `met` et `scanned` à un balayage brut sur 50 tirages, plages vides, d'un octet, à 1 Mio pile et au-delà comprises. Une copie autonome de ces fonctions, versionnée (`scripts/bench/heap_pass_met.rs`, bibliothèque standard seule, `rustc -O --edition 2024 --out-dir target scripts/bench/heap_pass_met.rs && target/heap_pass_met`), a passé 20 000 tirages sur le Mac ; elle doit suivre `draw.rs` si ces fonctions changent.

**Banc.** `cpu.heap_pass.watches` (`benches/heappass.rs`, `draw::lab`) : `scanned` contre `met`, sur 90 000 plages et 1, 8 ou 64 changements, et 20 000 plages et 8 changements (plages sur 8 Gio, une sur cent plus large que 1 Mio). La même copie autonome sur le Mac M3 chargé par d'autres compilations, deux exécutions, à titre indicatif seulement : 0,24 à 0,45 ms pour le balayage de 90 000 plages selon le nombre de changements, 1,3 à 8,5 µs par début de plage. C'est la seule partie de la passe mesurable sans périphérique ; la liste gardée et le verrou unique demandent des copies hôte.

**Mesure de l'amont.** La passe à environ 1,25 ms par image contre 3 à 6 ms : une mesure directe du code visé, mais la plage « 3 à 6 » ne dit ni le nombre d'images ni la dispersion. En jeu, 46,9 contre 45,6 FPS de moyenne, image médiane 21,1 contre 21,9 ms, 1 % bas 41,3 contre 41,1, trois passes par côté contre le build précédent (`c530c54`), RX 7700 XT, Vice City : deux binaires et non un commutateur, ordre non dit, trois passes par côté ne permettent aucun test de rang exact sous p = 0,10 (P2). Le temps de la passe est crédible ; l'effet sur les FPS n'est pas établi.

## 3. `LARP_TEX_AHEAD` (fiche 2.9)

**Mécanisme.** Quand le titre change les niveaux de mip d'une texture streamée, `open_change` (`mips.rs`) ouvre un changement avec une texture hôte décrite mais pas faite (`Hosted::texture` est un `OnceLock`). Le premier qui en a besoin la fait : le plus souvent la soumission qui y copie les niveaux (`Host::mips_send`), sur le thread qui soumet. Viser ou zoomer change les niveaux de milliers de textures d'un coup. Avec le commutateur, chaque nouveau changement (sans texture trouvée dans le magasin) est confié au thread `larp: mip textures ahead`, qui fait la texture pendant que le titre lit les octets des niveaux. Un changement abandonné avant que le thread y arrive est sauté (`Arc::strong_count`), et une soumission arrivée la première la fait comme avant ou attend celle en cours.

**Porté.** Le code de lisan, à trois différences près : coupé par défaut (`LARP_TEX_AHEAD=1` l'active ; chez lisan il est actif et `0` le coupe) ; `Arc<Hosted>` passe tel quel par le canal, `Hosted` étant déjà `Send + Sync` chez nous (pas d'enveloppe `unsafe`) ; un quatrième faiseur `Maker::Ahead`, compté dans la ligne des événements de texture d'un build `diagnostics` (« made ahead (LARP_TEX_AHEAD) »), pour vérifier en A/B que le commutateur agit.

**Mesure de l'amont.** Le diagnostic `5639f0b6` a chronométré `texture_send` : 30 à 480 ms, presque tout à faire ces textures en ligne. C'est une mesure directe de la cause. Le gain (images de plus de 40 ms : 97 contre 4 ; plus de 100 ms : 7 contre 0) vient d'une conduite par côté, RX 7700 XT, itinéraire libre avec zoom, mitraillage latéral et tir, dans une zone plus légère, et l'auteur dit qu'une session longue reste à faire (P2). Le sens de l'effet est crédible ; sa taille dépend de l'itinéraire.

**Ce que ça vaut chez nous.** La campagne montre des saccades (plus longue image jusqu'à 581 ms), mais rien ne dit encore qu'elles viennent des changements de mip : notre arbre n'a pas la ligne de `texture_send` lente de lisan. La zone Tracy `submit: texture_send` le dit dans un build Tracy. Risques : des textures faites pour des changements abandonnés entre-temps (le thread saute ceux qui n'ont plus de détenteur) ; des créations de ressources concurrentes de celles du thread qui soumet. La mémoire est la même : les mêmes textures, faites plus tôt.

## 4. Création de pipelines (fiche 2.10, `1243a7b0`)

**Mécanisme.** Le premier pipeline fait avec un shader nouveau le traduit (`Shader::translated`, un `OnceLock`) et, sur un pilote qui garde le code compilé d'un shader, le fait compiler par le pilote. Le titre crée les variantes d'un matériau à la suite : pris dans l'ordre, plusieurs workers commencent en même temps des pipelines qui partagent ce shader. Chez nous, les suivants attendent la traduction du premier (`waiting_for_translations_s` de la ligne `host pipelines: all made`) ; sur NVIDIA, le pilote le compile une fois par worker. Avec le commutateur, `Queue::pop` retient les shaders dont un worker fait le premier pipeline (`started`, `compiling`, une clé par conteneur partagé, le bit bas pour l'étage pixel d'une variante à masque de quad) et prend, dans les 256 premières entrées d'une voie, la première qui n'en a aucun ; sinon la tête, comme avant. Un worker libère ses shaders quand il prend le suivant ou qu'il part.

**Porté, et ce qui diffère.** Notre file a trois voies (demandés, première voie d'une attente `drawn`, reste) et pas de voie de calcul : la sélection s'applique aux deux voies non demandées, jamais aux pipelines qu'un draw attend. `next` libère les shaders d'un worker qui part (`Role::Leave`). `pop` reçoit le commutateur en paramètre, pour que les tests choisissent. Coupé, rien n'est suivi et l'ordre est celui d'avant (test `without_the_spread_the_order_queued_stands`). Seul l'ordre change : `take_spread` rend toujours une entrée encore en attente de la voie, la tête quand aucune n'est libre, donc tout ce qui est mis en file est fait.

**Mesure de l'amont.** NVIDIA, cache du pilote froid, 12 workers, rejeu hors jeu du chargement du monde à travers `HostPipeline::new` et cette file. 2 000 pipelines, deux exécutions par côté : 1 151 et 1 177 s de CPU contre 907 et 856, 891 à 893 départs en double contre 8 à 12. Les 22 882, une exécution par côté : 8 354 contre 7 164 s de CPU (−14 %), 5 943 départs en double contre 7, mur 1 056 contre 1 019 s (−3,5 %). Mesure solide pour le temps CPU sur NVIDIA ; le temps mural bouge peu, les workers étant occupés de toute façon.

**Ce que ça vaut chez nous.** Sur AMD, rien ne dit qu'amdxc64 réutilise le code compilé d'un shader d'un pipeline à l'autre ; s'il recompile tout par pipeline, il n'y a pas de double à éviter de ce côté. L'effet sur nos traductions, lui, est sûr dans son sens : moins de workers bloqués sur la traduction d'un autre. Il ne joue qu'à froid : au démarrage suivant, les pipelines viennent des blobs. Sur AMD, les workers sont au plus 8 par défaut.

## 5. Pool de render targets partagé sur 12 Go (fiche 2.12)

Aucun code. `cardmem::share_pool` lit déjà `LARP_ALIAS_SHARE=1` (et `0`), qui force le partage quelle que soit la carte ; le seuil `SHARE_UNDER` reste 10 Gio. lisan l'a monté à 13 Go sur RX 7700 XT : 0,4 Go de moins sur la carte, sous la cible, mips gardés, 37,8 contre 37,8 FPS (P2). La RX 6700 XT a 12 Go : elle ne partage pas par défaut. Changer le seuil seulement après l'A/B ci-dessous.

## 6. Stores `global_*` clôturés à `s_barrier` (fiche 2.13) : non fait

C'est un changement du traducteur (`writes_uavs`, `crates/larp-shader/src/emit/lower.rs`), pas du runtime, et un autre chantier tient `crates/larp-shader`. Il vient d'une PR ouverte, sans mesure ni test (P0). À reprendre dans ce chantier, avec le diff ISA de RGA et le décompte des programmes touchés (`viper-census`).

## 7. Protocole A/B sur le PC du propriétaire

Depuis la racine du dépôt sur `viper/up-runtime`, un paquet release (`cargo build --release -p larp`, puis la disposition du job CI `Package`) et, quand c'est dit, un paquet `diagnostics` (`cargo build --release -p larp --features diagnostics`). Rien d'autre de lourd en marche. Chaque A/B est dans un seul paquet, les côtés ne différant que par la variable ; même sauvegarde, même itinéraire, huit manches dans un ordre tiré au hasard (`scripts/bench/README.md`). Le verdict est la différence des médianes des côtés devant l'écart entre manches d'un même côté (`Summarize-Bench.ps1`), jamais une seule manche.

**Avant tout : les tests.** `cargo test -p larp-gpu --lib -- fence:: queue::tests late_signal_tests the_slots_met the_spread without_the_spread` doit passer (sans carte), puis le banc :

```powershell
cargo bench -p larp-gpu --features lab --bench heappass
```

**Passe du tas.** En release, l'image et la soumission :

```powershell
.\scripts\bench\Run-Bench.ps1 -Package C:\viper-release -EnvA @{} -EnvB @{ LARP_OPT_HEAP_PASS = 1 } -Runs 8 -Order random -Label heap-pass
.\scripts\bench\Summarize-Bench.ps1 -Path bench\heap-pass
```

Lire `ms/frame`, `fps`, `ms preparing` et `present p99 ms`. Puis, dans le paquet `diagnostics`, le temps de la passe elle-même (le seul chiffre que lisan mesure directement ; en `diagnostics` les rafraîchissements restent un à un) :

```powershell
.\scripts\bench\Run-Bench.ps1 -Package C:\viper-diag -EnvA @{} -EnvB @{ LARP_OPT_HEAP_PASS = 1 } -Runs 8 -Order random -Label heap-pass-diag
Get-ChildItem bench\heap-pass-diag -Recurse -Filter play.log | ForEach-Object { $side = $_.Directory.Name; Select-String -Path $_.FullName -Pattern 'heap buffer views picked by index per frame: ([\d.]+) passes, ([\d.]+) ms' | ForEach-Object { "$side $($_.Matches[0].Groups[2].Value)" } }
```

Attendu si le portage tient : le côté B nettement sous le côté A en ms de passe, avec les mêmes « buffer views looked at » et « host copies refreshed » ; en release, un effet sur `ms/frame` seulement si le thread qui exécute la passe limite l'image.

**`LARP_TEX_AHEAD`.** Un itinéraire avec visée et zoom répétés (lunette), le même à chaque manche :

```powershell
.\scripts\bench\Run-Bench.ps1 -Package C:\viper-release -EnvA @{} -EnvB @{ LARP_TEX_AHEAD = 1 } -Runs 8 -Order random -Label tex-ahead
.\scripts\bench\Summarize-Bench.ps1 -Path bench\tex-ahead
```

Lire `present p99 ms` et `present longest ms` (la moyenne ne bougera pas). Une manche du côté B dans le paquet `diagnostics` doit montrer un compte « made ahead » non nul dans la ligne des événements de texture, sinon le commutateur n'a pas agi.

**`LARP_PIPELINE_SPREAD`.** Il ne joue qu'à froid, donc pas avec `Run-Bench.ps1`. Paquet `diagnostics`, cache de traductions chaud (pour mesurer le pilote et les attentes, pas la traduction). Avant chaque manche, déplacer (ne pas effacer) le dossier `pipelines` voisin du dossier des traductions dans le cache du paquet, et le cache de shaders du pilote AMD (`%LOCALAPPDATA%\AMD\DxCache`, à vérifier sur la machine) vers un dossier daté ; lancer le jeu jusqu'au menu et attendre la ligne `host pipelines: all made`. Huit manches, côtés tirés au hasard, `LARP_PIPELINE_SPREAD` absent contre `1`. Relever de cette ligne `workers_making_s`, `waiting_for_translations_s`, `made` et `created_graphics`, l'heure de la ligne moins celle du démarrage du journal, et le temps CPU du processus à ce moment (`(Get-Process larp).TotalProcessorTime`). Attendu sur NVIDIA : −14 % de CPU ; sur AMD, rien n'est attendu du pilote, et `waiting_for_translations_s` dit ce que gagnent nos traductions (avec un cache de traductions froid seulement).

**`LARP_ALIAS_SHARE`.** Aucun code, la même méthode :

```powershell
.\scripts\bench\Run-Bench.ps1 -Package C:\viper-release -EnvA @{} -EnvB @{ LARP_ALIAS_SHARE = 1 } -Runs 8 -Order random -Label alias-share
```

`fps` et `present p99 ms` doivent rester égaux ; la mémoire se lit dans le paquet `diagnostics`, ligne « the card's budget: target ... of a budget of ..., the use over/under it by ...; ... kept textures dropped for it ». Le côté B doit rester sous la cible et ne plus lâcher de textures gardées. Le seuil `SHARE_UNDER` ne change qu'ensuite.

**Correctif des fences.** Pas d'A/B : il est actif. Une session longue en `diagnostics` avec changement de zone et retour au menu, sans plantage, et les tests en CI.

## 8. Statut

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Références de fence (`7c13edf`) | oui (LarpCity) | oui | non : vérification de types Windows seulement | non (comptes de références relus : une prise, une rendue par élément) | non : branche non poussée, 4 tests prêts pour le job `windows` | sans objet (aucun périphérique) | oui : session longue `diagnostics` |
| Passe du tas, `LARP_OPT_HEAP_PASS` (`9d5e17b`) | oui (lisan) | oui, coupé par défaut | la recherche par plage, en copie autonome : 20 000 tirages égaux au balayage | oui : bornes de la recherche (section 2) ; liste gardée égale à la liste neuve par construction | non : test prêt | sans objet | oui : A/B release et `diagnostics` |
| Banc `cpu.heap_pass.watches` (`a877668`) | oui | oui | la même copie, chronométrée (indicatif) | sans objet | test des catalogues vert sur le Mac ; le banc lui-même ne tourne pas en CI | sans objet | à lancer sur le 5600G |
| `LARP_TEX_AHEAD` (`a8e0d5f`) | oui (lisan) | oui, coupé par défaut | non | non | non (compile seulement) | sans objet | oui : A/B p99 et plus longue image |
| `LARP_PIPELINE_SPREAD` (`15e3ee6`) | oui (LarpCity) | oui, coupé par défaut | non | seul l'ordre change (section 4) | non : 2 tests prêts | sans objet | oui : protocole à froid |
| `LARP_ALIAS_SHARE=1` sur 12 Go | oui (lisan) | déjà présent, aucun code | sans objet | sans objet | sans objet | sans objet | oui : A/B mémoire |
| Stores `global_*` à `s_barrier` | non (traducteur, autre chantier) | non | non | non | non | non | non |
