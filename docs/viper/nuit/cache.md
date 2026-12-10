# Cache de shaders : hygiène de la clé et manifeste de traduction

Branche `viper/up-cache`, partie de `viper/autolab` (`e9e62caf`), 10 décembre 2026, ni poussée ni fusionnée. Elle corrige quatre défauts de la clé du cache de shaders (étape 0) et remplace le mécanisme d'époque et de révisions hérité de larp-amd par une clé par sortie, que nomme un manifeste écrit par un outil (étape 1). L'étape 2 est conçue ici et n'est pas écrite. Tout a été écrit et testé sur un Mac (Apple M3). Rien n'a tourné sous Windows, sur WARP ni sur la RX 6700 XT, et la commande `larp.exe shader-manifest` n'a jamais été lancée.

Les nombres qui décrivent le code (règles, commutateurs, parts de la clé, constantes) y sont lus. Les autres sont marqués **mesuré** (avec la machine), **estimé** ou **hypothèse**.

| Commit | Message | Origine |
|---|---|---|
| `d089713b` | `fix(shader-cache): key the AMD wave32 retry's code rules` | LarpCity `90cbf681` |
| `856d9d64` | `fix(shader-cache): leave test-only modules out of the translator's sources` | LarpCity `4a6c3766` |
| `97028c22` | `fix(shader-cache): key only the switches set, not the package version` | Darner, build |
| `fd046da2` | `fix(shader-cache): key the translator on its manifests, Cargo.lock and rustc` | Darner, `locked` |
| `7d45b99d` | `feat(shader-cache): key the programs the cache folder's manifest names on their output` | larp-amd `3682a945` |
| `b7e00bea` | `feat(larp): shader-manifest command writes the cache folder's manifest` | |
| `b33410a7` | `fix(shader-cache): name an output only for the rules by hash it was made with` | |
| `0c943542` | `feat(shader-cache): reuse this build's entry by the sources when it is the named output` | |

S'y ajoute le commit de documentation qui porte ce fichier.

## Ce qui ne marchait pas

Le cache (`crates/larp-gpu/src/shader_cache.rs`) garde sur disque les shaders traduits. Avant cette branche, sa clé avait deux parties. La partie traducteur, `build()`, était calculée une fois par processus : le BLAKE3 de `larp_shader::SOURCES` (empreinte de `crates/larp-shader/src/**/*.rs` lus comme jetons, sans commentaires, sans doc et sans les items `#[cfg(test)]`), de `LARP_SHADER_CACHE_SOURCE` (empreinte de `shader_cache.rs`, donc de l'encodage des entrées) et de `host_values` (les réglages de la traduction). La partie par entrée prenait l'octet du mode 32 lanes, l'octet `diagnostics`, `rules_for` (les règles par hachage du programme, dont les fichiers de données sont hors de `SOURCES`) et un octet par programme (liste apprise, `LARP_AMD_WIDEN`).

Le mécanisme hérité de larp-amd `3682a945` pouvait remplacer `SOURCES` par « époque et révisions » : `EPOCH` et `REVISIONS` dans `emit/key.rs`, un manifeste versionné `crates/larp-shader/translation-manifest.txt`, un outil de vérification multi-profils réservé aux tests, `spot_check` et une marque de péremption. Le manifeste versionné était vide. La clé restait donc celle des sources, et toute modification de `crates/larp-shader/src` retraduisait chaque programme du dump du propriétaire : 19 045 programmes (**mesuré** par l'audit de l'amont, `docs/viper/nuit/upstream.md` sur la branche `viper/night`, sections 2.1, 2.2 et 3). Sur le PC du propriétaire (RX 6700 XT, gfx1031 ; Ryzen 5 5600G, 12 threads), cette retraduction tombe au démarrage du jeu.

La clé avait en plus quatre défauts. Deux laissaient passer un changement réel de la traduction (a, d) ; deux changeaient toutes les clés pour des changements sans effet sur elle (b, c).

## Étape 0 : les quatre défauts de la clé

### (a) La reprise en 32 lanes lisait des règles hors de la clé

**Défaut.** Sur un hôte dont les vagues les plus larges font 64 lanes (AMD RDNA, la carte du propriétaire), `emit::translate` reprend un programme qui ne se traduit pas pour 64 lanes avec les formes de 32 (`lower::with_forced_wave32`). Cette reprise applique les règles `CODE` marquées `every_host: false`, trois dans `emit/by_hash/code.rs`. `rules_for` était calculé hors de cette portée : ces règles n'atteignaient aucune clé, et en modifier une servait une traduction périmée aux programmes repris.

**Correction.** Dans `emit/by_hash.rs`, `rules_for` calcule l'empreinte avec les formes de l'hôte (`rules_digest`). Sur un hôte qui peut reprendre (`host_runs_wave64() && !host_uses_wave32()`), il la calcule une seconde fois sous `with_forced_wave32` ; si les deux diffèrent, il hache les deux. Les hôtes de 32 lanes (NVIDIA) et les programmes sans règle de ce genre gardent leur empreinte.

**Provenance.** Portage de LarpCity `90cbf681`, adapté à notre arbre, dont le `rules_for` diffère du leur.

**Test.** `emit::by_hash::tests::the_wave32_retry_keys_the_code_rules_it_reads`, avec une table `CODE` substituée en test (`TEST_CODE`) et un conteneur synthétique de `options_tests::container`. Sans règle, l'empreinte vaut `NO_RULES` sur les hôtes de 0, 32 et 64 lanes. Une règle propre au wave32 change l'empreinte de l'hôte de 64 lanes, et une modification de ses mots la change encore. L'empreinte de 64 lanes diffère de celle de 32 (les deux formes sont dans la clé). Un hôte qui ne reprend pas reste inchangé. Une règle `every_host` donne une seule empreinte sur les deux hôtes.

**Effet.** Seuls les quelques programmes auxquels ces règles s'appliquent, et seulement sur les hôtes de 64 lanes, changent de clé.

### (b) Les fichiers de test entraient dans les sources

**Défaut.** `src_hash.rs` retirait déjà les items `#[cfg(test)]`, mais `build.rs` hachait chaque `.rs` de `src`, y compris `emit/buffer_tests.rs`, `emit/scalar_tests.rs` et `emit/loop_exit_tests.rs`, qui ne sont montés qu'en test. L'audit compte 13 commits depuis la base qui les touchent (**mesuré** par l'audit) ; chacun retraduisait tout.

**Correction.** `src_hash::keyed_files` parcourt `src` comme avant, toujours sans `emit/by_hash/` ni `emit/sites/table.rs`. Il lit chaque fichier avec `syn`, relève les déclarations `mod` hors ligne de premier niveau et résout leur fichier : `#[path]` relatif au dossier du fichier qui déclare, sinon `nom.rs` ou `nom/mod.rs` dans le dossier du module. Un fichier déclaré sous un `cfg` vrai dans les seuls builds de test est laissé de côté, sauf si une autre déclaration le nomme aussi.

« Vrai dans les seuls builds de test » (`implies_test`) : `test` ; `all(..)` dont un terme l'est ; `any(..)` non vide dont chaque terme l'est. Rien d'autre : `not(test)`, `any(test, windows)`, `feature = "test"` et `cfg_attr` gardent leur item. Le même prédicat retire maintenant les items à l'intérieur des fichiers. Avant, seul `#[cfg(test)]` exact l'était, et un item `#[cfg(all(test, windows))]` restait dans la clé. `emit/host.rs`, déclaré sous `cfg(any(feature = "host", all(test, windows)))`, reste dans la clé.

Un test garde l'autre porte d'entrée : chaque `include!`, `include_str!` ou `include_bytes!` des sources gardées vise les seuls fichiers de données des règles (`by_hash/*` depuis `emit/by_hash.rs`, `sites/table.rs` depuis `emit/sites.rs`). Aucun fichier laissé de côté n'atteint donc le traducteur par un autre chemin.

**Provenance.** Notre code. L'idée vient de LarpCity `4a6c3766`, dont nous n'avons pas pris la méthode par motifs de lignes.

**Tests** (`crates/larp-shader/src/lib.rs`, module `src_hash_tests`) : `the_key_is_the_digest_of_the_translator_as_it_is` (les trois fichiers de test hors de la clé, `host.rs` dedans, l'empreinte égale à `SOURCES`) ; `only_modules_a_test_build_alone_compiles_are_left_out` (dans un arbre temporaire, modifier un fichier de test laisse l'empreinte, modifier un fichier gardé la change) ; `conditions_that_hold_in_test_builds_alone_do_not_count` ; `included_files_are_the_rules_data_alone`.

**Effet.** Une modification des seuls tests ne retraduit plus rien.

### (c) Chaque commutateur et la version du paquet

**Défaut.** `host_values` hachait `env!("CARGO_PKG_VERSION")` et `NOM=` pour les 19 noms de `SWITCHES` autres que `LARP_AMD_WIDEN`, même non posés. Ajouter un commutateur éteint par défaut, pratique courante de VIper, changeait chaque clé et la signature d'hôte.

**Correction.** `larp_shader::emit::key::hash_switches` écrit `NOM=VALEUR` puis un octet nul pour les seuls commutateurs posés, dans l'ordre de la liste, puis un octet nul final. La version du paquet n'y est plus. L'encodage se relit d'une seule façon : un nom ne contient ni `=` ni octet nul, une valeur d'environnement ne contient pas d'octet nul, donc la suite d'octets se décode en un seul ensemble de paires (nom, valeur). Un commutateur posé à vide diffère d'un commutateur absent, puisque son nom est écrit. L'octet final sépare la liste de l'enregistrement `LARP_NO_LIVE_QUADS=` résolu qui la suit.

**Provenance.** `shader_cache::build` et `append_setting_value` de Darner, réécrits.

**Test.** `emit::key::tests::a_switch_is_keyed_only_when_set` : chaque commutateur posé à `1`, à `0` ou à vide donne une empreinte distincte de toutes les autres et de celle où aucun n'est posé ; `LARP_AMD_WIDEN` posé ne change rien ; un nom ajouté à la liste et non posé ne change rien ; deux commutateurs posés diffèrent d'un seul, et d'un seul dont la valeur colle les deux.

**Effet.** Un commutateur ajouté éteint ne change plus aucune clé.

### (d) Les dépendances hors de la clé

**Défaut.** `SOURCES` ne couvrait que `src/*.rs`. Une dépendance montée de version, un manifeste modifié ou un autre compilateur pouvaient changer la traduction sans changer la clé.

**Correction.** `LARP_SHADER_SOURCES` vaut maintenant `src_hash::translator` de cinq parts nommées, chacune précédée de sa longueur :

1. l'empreinte des sources ;
2. `crates/larp-shader/Cargo.toml` sans ses lignes vides ni ses lignes de commentaire `#` (`manifest_lines`) ;
3. le `Cargo.toml` du workspace, traité de même ;
4. les entrées de `Cargo.lock` de larp-shader et de tout ce dont il dépend (`locked` : fermeture transitive par nom, toutes les versions d'un nom verrouillé deux fois, dépendances de dev et de build comprises, fins de ligne CRLF normalisées) ;
5. `rustc -V` du compilateur avec lequel cargo construit, exporté aussi en `LARP_SHADER_RUSTC`.

Le script de build se relance quand l'un de ces fichiers change.

**Provenance.** `build.rs` et `locked` de Darner, portés et adaptés.

**Tests.** `the_key_is_the_digest_of_the_translator_as_it_is` recalcule `SOURCES` depuis les cinq parts, vérifie que changer une seule part le change, et que la fermeture du vrai verrou contient zlib-rs, blake3, thiserror et larp-tracy mais pas iced-x86. `the_lock_keys_the_packages_the_translator_is_built_from` travaille sur un verrou synthétique : un changement de version ou de source dans la fermeture, une nouvelle arête de dépendance ou une seconde version changent l'empreinte ; un paquet hors de la fermeture, un nouveau paquet sans lien ou des fins de ligne CRLF ne la changent pas. `a_manifest_without_its_comments_and_blank_lines` fixe `manifest_lines`.

**Fuites connues**, toutes dans le sens d'une invalidation de trop : la montée d'une dépendance de dev, de build ou propre au laboratoire de larp-shader ; une modification du `Cargo.toml` du workspace pour un autre crate ; un commentaire en fin de ligne dans un manifeste ; une reconstruction de larp-shader dès que `Cargo.lock` est touché.

**Non couvert, argumenté** : les sources des dépendances par chemin (larp-tracy ne pose que des zones de profilage, viper-bench ne sert que sous la fonctionnalité `lab`), `.cargo/config.toml` et `RUSTFLAGS` (les fonctionnalités de cible ne changent pas la sémantique IEEE de Rust).

### Coût de l'étape 0

Chaque clé change une fois : le premier démarrage de ce build retraduit tout. Ensuite, une modification des tests, un commutateur ajouté éteint ou une nouvelle version du paquet ne retraduisent plus rien.

## Étape 1 : le manifeste de traduction

### Principe

La clé de chaque entrée d'un programme listé porte sur la sortie que ce build même en fait sur cet hôte. Le manifeste nomme, par programme, l'empreinte de chaque entrée que le cache garde ; la partie traducteur de la clé devient `by_output(signature, empreinte)` au lieu de la clé par les sources. Un changement du traducteur qui laisse la sortie d'un programme identique octet pour octet garde sa clé, et l'entrée est servie. Un changement qui modifie la sortie change la clé, et seul ce programme est retraduit. C'est déjà l'effet par programme que visait l'étape 2 de l'audit (section « Étape 2 : conception »).

### Les fichiers

Trois fichiers dans le dossier du cache de shaders (`<LARP_CACHE_DIR>\shaders`) :

- `translation-host.txt`, écrit par le jeu à sa première traduction, à chaque démarrage : `cache_source`, `signature` (l'empreinte des réglages), `corpus` (le chemin du `created-shaders.bin` du cache de pipelines), le modèle d'hôte (`host.amd`, `host.rdna2`, `host.rdna4`, `host.max_wave`, `host.view_heap_limit`, `host.view_title_limit`, `host.native_half`, `host.native_half_ops`, `host.native_min_max`) et une ligne `switch NOM=VALEUR` par commutateur du traducteur posé ;
- `translation-manifest.txt`, écrit par l'outil : `sources`, `cache_source`, `diagnostics 0|1`, `signature`, puis une ligne par programme ;
- `stale-translations-<16 hex>.txt`, la marque de péremption, nommée d'après `SOURCES`, `cache_source` et la signature.

Une ligne de programme du manifeste :

```text
p <programme, 16 hex> <octet par programme> <empreinte des règles, 32 hex> <sortie de shader.dxil, 32 hex ou -> <sortie de shader-quad-mask.dxil, 32 hex ou ->
```

Le format est dans `crates/larp-shader/src/emit/key.rs` (`Manifest`, `Own`, `HostRecord`, `output_digest`, `by_output`). `Own` est ce qu'un programme a de propre à côté du traducteur : l'octet par programme et les 16 premiers octets de `rules_for`. Une ligne illisible est passée, si bien qu'un manifeste abîmé ne vérifie rien de plus.

### L'outil

`larp.exe shader-manifest [--cache <dir>] [--jobs N]`, dans `apps/larp/src/main.rs` ; le code est dans `crates/larp-gpu/src/shader_manifest.rs`. C'est l'exécutable du jeu, lancé dans son propre processus, parce que certains réglages ne se lisent qu'une fois par processus. `--cache` vaut par défaut `LARP_CACHE_DIR`, et l'outil travaille dans son sous-dossier `shaders` ; `--jobs` vaut par défaut le nombre de cœurs logiques.

L'outil, dans l'ordre :

1. lit `translation-host.txt` ;
2. pose sur lui-même les commutateurs du jeu (tout autre commutateur du traducteur retiré) et son modèle d'hôte par les setters, et lit la liste apprise (`no-live-quads-learned.txt`) dans le même dossier ;
3. recalcule la signature, et refuse si l'enregistrement a été écrit par le même `shader_cache.rs` et que la signature diffère ;
4. lit le corpus, chaque conteneur une fois ;
5. traduit chaque programme sur tous les threads, et la variante au masque de quad pour les seuls programmes pixel, les seuls dont le jeu la demande ;
6. prend l'empreinte de chaque entrée telle que le cache l'encode (16 premiers octets du BLAKE3 de `encode`) ;
7. écrit le manifeste de façon atomique (écriture puis renommage).

Il affiche :

```text
manifest  : <dossier>\translation-manifest.txt
programs  : N in S s
entries   : K kept, C changed, W new, F not translated
```

Les compteurs se lisent contre le manifeste remplacé. `kept` : même sortie, pour les mêmes réglages, le même octet par programme et les mêmes règles. `changed` : la sortie a changé, la prochaine partie retraduit l'entrée. `new` : l'ancien manifeste ne nommait pas l'entrée, ou la nommait pour d'autres réglages ou un autre `Own`. `not translated` : l'entrée ne se traduit pas, et le jeu la met sous la clé par les sources.

### Le jeu

`shader_cache::keys`, une fois par processus, lit le manifeste. Il ne s'en sert que si `sources`, `cache_source` et `diagnostics` sont les siens, si `signature` égale son `host_signature()`, si le manifeste nomme au moins un programme et si aucune marque de péremption n'existe pour ce build et cette signature. Il le dit en `info` dans play.log, avec `programs=N` dans le premier cas et `why=...` dans le second :

```text
shader cache: keyed by the outputs the translation manifest names for its programs, any other program by the translator's sources: a change to its code translates again only where it changes what is made
shader cache: keyed by the translator's sources: a change to its code translates every shader again
```

Les valeurs possibles de `why` :

```text
the cache folder has no translation manifest (larp shader-manifest writes it)
an entry was found to differ from what the manifest says (the stale mark in the cache)
the manifest is for another build of the translator
the manifest is for another shader_cache.rs (the entries' encoding)
the manifest is for a build with other diagnostics
the manifest is for other translation settings (switches or host)
the manifest names no program
```

Par entrée (`translation`), la sortie du manifeste n'est prise que si le programme y figure avec le même octet par programme et la même empreinte de règles (`key::Own`), et que l'entrée s'y est traduite. Sinon, la clé par les sources. Un programme listé dans `LARP_PROGRAM_OPTIONS` ne se sert jamais du manifeste (plus bas).

Deux lignes de progression en `info`, avec `hits`, `misses` et `verified_misses` (les entrées sous clé par sortie qu'il a fallu traduire) : `shader cache: translated so far` à la 1re, 10e, 100e traduction et ainsi de suite, `shader cache: served from the cache so far` à chaque 10 000e entrée servie.

### Les garde-fous

**Lecture vérifiée.** Chaque entrée sous clé par sortie est relue, et servie seulement si ses octets donnent cette empreinte. Sinon elle est supprimée, le jeu écrit l'avertissement `shader cache: an entry is not the output the translation manifest names; the next starts of this build key on the translator's sources` et pose la marque de péremption. Si l'entrée avait été trouvée dans le cache, le jeu la retraduit ; s'il venait de la traduire, il rend sa propre traduction, sans la garder sous cette clé.

**Vérification ponctuelle.** `spot_check`, hérité : la 10e entrée vérifiée servie depuis le cache, puis chaque 1 000e, jusqu'à 16, est retraduite sur un thread à la priorité la plus basse et comparée. Un écart donne l'avertissement `shader cache: a kept translation differs from this translator's; the next start keys on the sources and translates every shader again` et la marque de péremption.

**Réemploi.** Quand l'entrée sous clé par sortie manque, l'entrée que ce build a gardée sous la clé par les sources (un démarrage avant le passage de l'outil) est reprise si ses octets sont cette sortie. Lancer l'outil après un démarrage ne coûte donc pas une seconde traduction complète.

**Marque de péremption.** Avec elle, les démarrages suivants de ce build reviennent à la clé par les sources jusqu'au build suivant : sûr, sans gain.

### `LARP_PROGRAM_OPTIONS`

Un programme listé est traduit sous ses propres options, avec lesquelles l'outil ne l'a pas traduit. Sa clé reste celle d'avant cette branche : la clé par les sources combinée à l'empreinte de ses options (`translator_key`), même quand le manifeste le nomme. Retirer sa ligne du fichier retrouve son entrée sous clé par sortie. Le fichier lui-même est décrit dans [../lab/options.md](../lab/options.md), section « Options par programme dans le jeu ».

### Ce qui a été retiré

`EPOCH`, `REVISIONS`, `active`, `revisions_digest`, le manifeste versionné `crates/larp-shader/translation-manifest.txt` et son `include_str!`, les deux avertissements du script de build, l'outil multi-profils réservé aux tests (`HOSTS`, `verdict`) et `descriptor::host::portable_view_limits`. La clé par sortie rend inutiles les révisions montées à la main, puisque chaque programme garde ou change sa clé selon sa propre sortie. VIper a un propriétaire et une carte ; les profils de publication pour des joueurs n'y servent à rien.

Note de fusion : une branche qui monte une `REVISION` dans `key.rs` entre en conflit avec celle-ci. Abandonner la montée.

### Argument de solidité

L'argument est écrit à la main et n'a pas été mécanisé.

Une entrée sous la clé de la sortie O n'est servie que si ses octets sont O, ce qui est vérifié à chaque lecture. O est ce que cet exécutable a fait du programme : même `SOURCES` (qui couvre désormais le code, les manifestes, la fermeture du verrou et rustc), même `cache_source`, même `diagnostics`, avec des réglages dont l'empreinte égale le `host_signature()` du jeu (`host_values` : chaque réglage résolu et chaque commutateur posé), et avec le même octet par programme et les mêmes règles. La clé par les sources reposait déjà sur ces entrées-là ; le manifeste n'en ajoute aucune que la clé ignore.

Il reste le risque résiduel de la clé par les sources, une entrée de la traduction hors de `host_values` et des octets par entrée, plus un cas propre au manifeste : le processus de l'outil diffère de celui du jeu sur une telle entrée. La lecture vérifiée le détecte sur une entrée que le jeu traduit, la vérification ponctuelle sur une entrée trouvée, et la marque de péremption ramène aux sources.

Le déterminisme de la traduction d'un processus à l'autre est supposé. Les tests d'options comparent octet pour octet des traductions faites dans des processus enfants, et les tests `bytes_are_as_before_*` fixent des empreintes. Un programme non déterministe ne coûterait que des traductions en plus et une marque de péremption, jamais une entrée fausse servie.

## Ce que gagne une campagne

Tout est **estimé** sauf mention contraire ; rien n'a été mesuré sur ce PC.

Le CPU total par build du traducteur ne baisse pas : l'outil traduit le corpus entier une fois par build et par dossier de cache. Pour une traduction de 19 000 programmes sur les 12 threads du 5600G, 4 à 8 minutes (**estimé** par l'audit, d'après les 2 400 à 3 400 secondes-thread de LarpCity) ; 6 à 12 minutes avec les variantes au masque de quad des programmes pixel (**estimé**).

La traduction change de place. Elle quitte le démarrage du jeu, où le propriétaire attend, où les entrées sont retenues tant que les pipelines ne sont pas faits, et où la campagne du 9 décembre comptait encore 26 576 à 36 557 pipelines en file pendant la mesure (**mesuré** par cette campagne, chiffre cité par l'audit). Elle passe dans une étape sans surveillance que Codex lance. LarpCity rapporte 320 s contre 50 s de mise en route après un changement des seuls tests, sur une 3070 Ti (**mesuré** par LarpCity, une observation, P1) : un ordre de grandeur de ce qu'un démarrage chaud épargne ; rien de tel n'a été mesuré sur ce PC.

Pour un changement dont la sortie par défaut est identique octet pour octet pour chaque programme, ce qui est la règle de VIper (un comportement nouveau derrière un commutateur éteint par défaut, gardé par les tests `bytes_are_as_before_*`), le démarrage suivant ne traduit rien. Les blobs de pipelines, indexés par les octets DXIL, restent valides (**hypothèse** : argumentée depuis l'audit, non vérifiée ici). Pour un changement qui modifie M programmes, ces M programmes et leurs variantes au masque de quad sont retraduits et leurs pipelines refaits.

Coûts uniques : le premier démarrage de cette branche retraduit tout, puisque l'étape 0 change chaque clé ; l'adoption demande un démarrage du jeu pour écrire `translation-host.txt` ; grâce au réemploi, l'outil lancé après ce démarrage ne coûte pas une seconde traduction complète au jeu.

## Procédure Codex

Windows, PowerShell. `$PKG` est le dossier du paquet installé (avec `series-s.cmd`, `bin\`, `logs\`), construit depuis le commit à l'essai. Le jeu et l'outil doivent être le même `larp.exe`.

**1. Adoption.** Une fois par paquet, et chaque fois que les commutateurs du paquet changent. Le propriétaire démarre le jeu normalement (`series-s.cmd`), le laisse arriver au menu (ou joue), puis quitte normalement. Ensuite :

```powershell
$HOSTREC = Get-ChildItem -Path $PKG -Recurse -Filter translation-host.txt | Select-Object -First 1
$CACHE = $HOSTREC.Directory.Parent.FullName
$CACHE
Get-Content $HOSTREC.FullName | Select-String -Pattern '^(signature|host\.|switch )'
```

`$CACHE` est le dossier `LARP_CACHE_DIR` ; l'outil y prend le sous-dossier `shaders`. Relever les lignes `signature`, `host.` et `switch`. Si rien n'est trouvé, le jeu n'a pas atteint sa première traduction avec ce build : arrêter et rendre compte.

**2. Après chaque nouveau build du paquet**, avant que le propriétaire démarre le jeu :

```powershell
& "$PKG\bin\larp.exe" shader-manifest --cache $CACHE
```

Relever les trois lignes affichées : `manifest`, `programs` avec ses secondes, `entries` avec kept, changed, new et not translated. Code de sortie non nul ou message d'erreur : le relever tel quel, sans chemins ni nom d'utilisateur, et arrêter.

**3. Le propriétaire démarre le jeu.** Une fois le menu atteint, ou après la partie, lire play.log :

```powershell
$LOG = "$PKG\logs\play.log"
Select-String -Path $LOG -Pattern 'shader cache: keyed by' | Select-Object -Last 1
Select-String -Path $LOG -Pattern 'shader cache: translated so far'
Select-String -Path $LOG -Pattern 'shader cache: served from the cache so far' | Select-Object -Last 1
Select-String -Path $LOG -Pattern 'is not the output the translation manifest names|a kept translation differs'
```

Attendu quand l'outil a affiché `0 changed` et `0 new` (aucune sortie n'a changé), et aussi juste après l'adoption grâce au réemploi :

- la première commande montre `keyed by the outputs the translation manifest names`, avec `programs=` égal au nombre que l'outil a affiché ;
- la deuxième ne trouve rien ; si une ligne apparaît, elle doit montrer `verified_misses=0` : ce sont des programmes que le titre a créés et qui ne sont pas encore dans le corpus, sous la clé par les sources ;
- la troisième montre `misses=0`, ou `verified_misses=0` si la deuxième a trouvé des lignes ; elle ne trouve rien si moins de 10 000 entrées ont été servies ;
- la quatrième ne trouve rien.

Après un changement qui modifie des programmes : `verified_misses` dans la dernière ligne `translated so far` reste au plus égal à `changed` plus `new` de l'outil. Les lignes tombent aux puissances de dix : la comparaison donne un ordre de grandeur.

Toute ligne trouvée par la quatrième commande : la rapporter. Les démarrages suivants de ce build reviennent à la clé par les sources (sûr, sans gain) jusqu'au build suivant. Ne pas supprimer la marque de péremption.

Un manifeste vaut pour un dossier de cache et un jeu de commutateurs. Des paquets aux commutateurs différents (A/B) demandent chacun leurs étapes 1 et 2 ; s'ils partagent un dossier de cache, le dernier passage de l'outil l'emporte et l'autre paquet revient à la clé par les sources. Lancer l'outil pendant que le jeu tourne est sans danger (écriture atomique), mais sans effet pour cette partie, qui a lu le manifeste à sa première traduction.

## Étape 2 : conception

L'étape 2 de l'audit proposait une génération par programme : `gen_P`, l'identifiant des sources auquel sa sortie a changé pour la dernière fois, et la clé `H(container, signature, rules_for, gen_P)`. L'étape 1 telle qu'elle est écrite prend pour clé l'empreinte de la sortie elle-même. L'effet par programme est le même, sans historique à tenir, et meilleur dans un cas : un changement annulé retrouve les anciennes entrées, là où une génération serait neuve.

Ce qui reste pour l'étape 2, non écrit :

1. **Plusieurs réglages par dossier de cache.** Un manifeste par signature, fichier `translation-manifest-<16 premiers hex de la signature>.txt`. Le jeu lit celui de sa signature ; l'outil écrit celui de l'enregistrement qu'il a lu. Des paquets A/B peuvent alors partager un dossier, et rétablir un commutateur retrouve ses entrées.
2. **Préchauffage par l'outil.** L'outil fait déjà chaque traduction. Il écrirait aussi les entrées qui manquent au cache, sous la clé même que le jeu calcule (`by_output(signature, output)`, puis l'octet wave32, l'octet `diagnostics`, l'empreinte des règles, l'octet par programme, puis le conteneur), par `larp_pipeline::Cache::get_or_convert` avec un convertisseur de même `id` et de même `version` que celui du jeu, qui rend les octets déjà faits. Même un changement qui modifie des programmes ne traduirait alors rien au démarrage ; seuls leurs pipelines seraient refaits.
3. **Couverture du corpus.** Les programmes hors de `created-shaders.bin` sont sous la clé par les sources. Le fichier grandit à chaque partie, donc le passage suivant de l'outil les couvre. Journaliser à la fin d'une partie combien d'entrées ont pris la clé par les sources.
4. **Ramasse-miettes** des entrées qu'aucun manifeste ne nomme, pour le disque seulement.
5. **Hors de portée de l'étape 2** : éviter la traduction complète par l'outil demande des traces de dépendances (étape 3 de l'audit).

## Vérifications

Tout ce qui suit est **mesuré** sur le Mac (Apple M3), sauf mention contraire.

**Suites.** `cargo tfast` : 134 réussis, 0 échec, 2 ignorés (126 réussis avant la branche). `cargo test -p larp-shader` complet, sur la tête de la branche : 205 réussis, 0 échec, 9 ignorés dans la bibliothèque, 2 réussis dans les tests d'intégration, en 3 min 01 s.

**Nouveaux tests de larp-shader**, lancés sur le Mac : ceux de l'étape 0 nommés plus haut, et dans `emit::key::tests` :

- `a_manifest_reads_back_what_it_wrote` ;
- `a_line_that_does_not_read_verifies_nothing` ;
- `a_manifest_stands_only_for_its_build_and_settings` : chacun de `sources`, `cache_source`, `diagnostics` et `signature` changé seul donne `Err`, de même qu'un manifeste sans ligne `diagnostics`, sans programme ou vide ;
- `an_entry_is_named_only_for_what_its_program_had_of_its_own` : appris depuis, élargi depuis, une règle par hachage depuis, absent du corpus, entrée qui ne s'est pas traduite ne donnent aucune sortie ;
- `the_key_by_output_changes_with_the_output_and_the_settings_alone` ;
- `a_host_record_reads_back_what_it_wrote`.

**Tests de larp-gpu.** Le crate ne compile que pour Windows ; ses tests tournent dans le job `windows` de la CI, qui n'a pas tourné puisque la branche n'est pas poussée. Les nouveaux :

- `shader_cache::tests::only_the_programs_the_file_lists_change_their_key` ;
- `a_program_keys_on_the_output_the_manifest_names_else_on_the_sources` : les programmes de `LARP_PROGRAM_OPTIONS` gardent la clé par les sources et les options même quand le manifeste les nomme ; un changement des sources garde la clé par sortie, un changement de la sortie ne la garde pas ;
- `an_entry_keyed_on_its_output_is_served_only_as_that_output` : dans un cache temporaire, l'entrée par les sources est reprise sans traduction, une autre sortie n'est pas reprise, une prédiction fausse n'est jamais gardée ;
- `spot_checks_are_the_10th_hit_then_every_1000th_up_to_16` ;
- `shader_manifest::tests::a_report_counts_each_entry_against_the_manifest_replaced` ;
- `the_corpus_holds_each_container_once_and_ends_at_one_cut_short`.

Ces six tests, avec les trois tests existants de `program_options`, ont tourné sur le Mac hors du dépôt : un crate de brouillon, dans le dossier de brouillon de la session et non versionné, compile les vrais `shader_cache.rs`, `shader_manifest.rs` et `program_options.rs` avec des bouchons pour le périphérique (`probe_view_limit`, le chemin du corpus, `SetThreadPriority`). 9 réussis.

**De bout en bout**, dans le même crate de brouillon : 12 programmes de calcul synthétiques (la disposition de conteneur des tests d'options), le modèle d'hôte d'une RX 6700 XT tel que viper-lab le modélise, chaque pas dans un processus neuf.

| Pas | Situation | `hits` | `misses` | Observé |
|---|---|---|---|---|
| 1 | premier démarrage, sans manifeste | 0 | 12 | `translation-host.txt` écrit |
| 2 | outil | | | programs 12 ; kept 0, changed 0, new 12, not translated 0 |
| 3 | démarrage avec le manifeste | 12 | 0 | entrées par les sources reprises, aucune traduction |
| 4 | démarrage suivant | 12 | 0 | |
| 5 | outil relancé, même build | | | kept 12 |
| 6 | démarrage après ce seul changement de manifeste | 12 | 0 | aucune ligne `translated so far` |
| 6b | `LARP_PROGRAM_OPTIONS` listant un programme (`LARP_SHADER_OPT=0`) | 11 | 1 | |
| 6c | même chose, à nouveau | 12 | 0 | |
| 6d | sans le fichier | 12 | 0 | |
| 7 | `LARP_SHADER_OPT=0` dans l'environnement, absent du manifeste | 0 | 12 | `why="the manifest is for other translation settings (switches or host)"` |
| 8 | une sortie modifiée à la main dans le manifeste | 11 | 1 | l'avertissement, une marque de péremption écrite |
| 9 | démarrage suivant | 12 | 0 | clé par les sources, `why="an entry was found to differ from what the manifest says (the stale mark in the cache)"` |

**Vérification de types pour Windows** (cible MSVC, compilateurs C factices) : `cargo check -p larp -p viper-lab -p viper-probe --tests` et `cargo check -p larp --features diagnostics` passent, avec les mêmes avertissements préexistants qu'avant la branche. Clippy sur le code touché : aucun avertissement nouveau, un préexistant dans `spot_check_due`.

## Ce qui n'est pas fait

- Aucune exécution sous Windows, sur WARP ni sur la carte.
- La commande `larp.exe shader-manifest` n'a jamais tourné.
- Aucun manifeste n'a été fait depuis le vrai corpus du propriétaire.
- La durée de l'outil n'est pas mesurée ; les durées données plus haut sont estimées.
- Le job `windows` de la CI n'a pas lancé les tests de larp-gpu : la branche n'est pas poussée.
- Le commentaire de `.github/workflows/ci.yml` dit encore que les tests de `shader_manifest.rs` sont ignorés ; ils ne le sont plus. Laissé tel quel, hors du périmètre.
- L'étape 2 n'est pas écrite.
- L'argument de solidité est écrit et n'est pas mécanisé.
- Le déterminisme d'un processus à l'autre sur les 19 000 vrais programmes est supposé et n'a pas été vérifié ici.

## Statut

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| (a) clé du retry wave32 | oui | oui | oui | argument écrit, non mécanisé | non (branche non poussée) | sans objet | oui (hôte de 64 lanes : première partie de ce build, procédure Codex) |
| (b) modules de test hors des sources | oui | oui | oui | argument écrit, non mécanisé | non (branche non poussée) | sans objet | oui (une retraduction complète attendue au premier démarrage) |
| (c) commutateurs posés seulement, sans version | oui | oui | oui | argument écrit, non mécanisé | non (branche non poussée) | sans objet | oui (une retraduction complète attendue au premier démarrage) |
| (d) Cargo.toml, Cargo.lock, rustc | oui | oui | oui | non | non (branche non poussée) | sans objet | oui (une retraduction complète attendue au premier démarrage) |
| Format du manifeste et `Own` | oui | oui | oui | non | non (branche non poussée) | sans objet | sans objet |
| Clé par sortie, lecture vérifiée, marque périmée | oui | oui | oui, hors dépôt (crate de brouillon) | argument écrit, non mécanisé | non (branche non poussée) | sans objet | oui (première partie, puis outil, puis partie chaude : procédure Codex) |
| Réemploi de l'entrée par les sources | oui | oui | oui, hors dépôt (crate de brouillon) | non | non (branche non poussée) | sans objet | oui (partie chaude juste après l'adoption, sans traduction) |
| Outil `larp shader-manifest` | oui | oui | oui, hors dépôt (crate de brouillon) ; commande CLI non lancée | non | non (branche non poussée) | sans objet | oui (étape 2 de la procédure sur le vrai corpus, durée relevée) |
| `LARP_PROGRAM_OPTIONS` avec la nouvelle clé | oui | oui | oui, hors dépôt (crate de brouillon) | non | non (branche non poussée) | sans objet | oui (une partie avec un fichier, puis sans, entrées retrouvées) |
| Lignes de progression de play.log | oui | oui | oui, hors dépôt (crate de brouillon) | non | non (branche non poussée) | sans objet | oui (lues à l'étape 3 de la procédure) |
| Étape 2 | oui | non, conçue ici | sans objet | sans objet | sans objet | sans objet | sans objet |
