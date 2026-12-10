# Capture et rejeu de niveau A

Branche `viper/autolab-capture-a`, sur `viper/autolab`. Mise en œuvre de la recommandation 1 de [recherche-capture-rejeu.md](recherche-capture-rejeu.md) (section 4.1, forme A1 côté hôte) : un dispatch de calcul capturé en jeu avec tout ce qu'il lit, puis rejoué hors du jeu sous d'autres traductions, ses sorties comparées bit à bit, puis chronométré sur la session de mesure du laboratoire GPU ([laboratoire-gpu.md](laboratoire-gpu.md)).

**Règle des données.** Un paquet capturé contient le DXIL du titre, son programme console et le contenu de ses ressources. Il reste sur le PC du propriétaire. L'écrivain refuse tout dossier situé dans un arbre de travail git (il remonte les dossiers jusqu'à un `.git`). Seuls des verdicts, des empreintes et des nombres sortent du PC. Les tests du dépôt n'emploient que des paquets synthétiques.

## Le format `viper.dispatch/1`

Un paquet est un dossier :

- `manifest.json`, le manifeste ;
- `blobs/<BLAKE3 en hexadécimal>`, un fichier par contenu distinct. Deux plages identiques partagent un blob.

Le modèle est celui de `d3d12-replayer` (vkd3d-proton) : du JSON et des fichiers binaires. Les types sont dans `crates/viper-capture/src/manifest.rs`. Le lecteur (`Package::open`) refuse un champ inconnu, un autre schéma ou un manifeste incohérent. Il relit aussi chaque blob et vérifie son empreinte et sa longueur.

| Champ | Contenu |
|---|---|
| `schema` | `viper.dispatch/1` |
| `program` | `hash` (le hachage du programme console tel que la couche le nomme), `stage` (`compute` seulement) |
| `translation` | `settings` (les réglages de `larp_shader::emit::Options::settings`, défauts résolus, champs `host.*` compris), `settings_digest` (`Options::digest`), `translator` (`larp_shader::SOURCES`), `diagnostics`, `interface` (empreinte de l'interface hôte déclarée : données utilisateur, vues racine, samplers immédiats, entrées de tables lues), `dxil` (blob du DXIL hôte dispatché), `console` (blob du programme console, pour retraduire) |
| `root` | la signature racine : `flags` (`D3D12_ROOT_SIGNATURE_FLAGS`), `parameters` (`constants`, `cbv`, `srv`, `uav` avec registre, espace et drapeaux ; `table` avec ses plages), `static_samplers` |
| `resources` | chaque ressource, nommée ensuite par sa position. `buffer` : `bytes`, `uav`, `ranges` (décalage, longueur, blob ou rien pour des zéros). `texture` : dimension, format DXGI, largeur, hauteur, `layers`, `mips`, `uav`, `subresources` (une par mip et par tranche, dans l'ordre de D3D12 : `row_bytes`, `rows`, `slices`, blob) |
| `heap` | le tas de vues : `size` et les vues posées (`slot`, `view`) : `cbv`, `srv-buffer`, `uav-buffer`, `srv-texture`, `uav-texture`, `null-cbv`, `null-srv`, `null-uav` |
| `samplers` | le tas de samplers : `size` et les samplers posés |
| `arguments` | un par paramètre racine : `constants` (les mots), `view` (ressource et décalage, ou rien pour une adresse nulle), `table` (emplacement de la première vue) |
| `dispatch` | les groupes en x, y, z (1 à 65 535) |
| `outputs` | chaque ressource que le dispatch peut écrire et l'empreinte BLAKE3 de son contenu après le dispatch capturé |
| `capture` | texte libre : soumission, image |

**Plages et rebasage.** Un tampon n'est capturé que sur les plages que lisent ses vues et ses vues racine, fusionnées. Le tampon du paquet commence à la dernière frontière de 64 Kio qui garde chaque vue en éléments entiers (`capture_base`), et les décalages sont reculés d'autant. Hors des plages, le tampon rejoué vaut zéro.

**Texels.** Une sous-ressource est stockée ligne après ligne, sans le pas de l'adaptateur. Le rejoueur la replace selon ses propres empreintes et refuse un adaptateur qui découpe autrement.

**Empreinte d'une sortie.** C'est le BLAKE3 de ses parties mises bout à bout : les plages d'un tampon dans l'ordre (le tampon entier s'il n'en a pas), les sous-ressources d'une texture sans leur pas (`output_hash`).

## La capture (`larp-gpu`, build `diagnostics`)

L'enregistreur de passes (`LARP_RECORD`, `crates/larp-gpu/src/passrec.rs`) prend un nouveau suffixe : `<hash>:p`. Un programme nommé ainsi n'est pas enregistré à la manière de l'enregistreur ; ses premiers dispatches sont écrits en paquets (`passrec/package.rs`).

```
LARP_RECORD=0123456789abcdef:p,fedcba9876543210:p
LARP_RECORD_PACKAGES=1          paquets par programme et par session (1 par défaut)
LARP_RECORD_PACKAGES_DIR=D:\viper-captures   sinon packages\ à côté des autres enregistrements
LARP_RECORD_PACKAGE_MB=2048     octets copiés au plus par paquet
```

**Ce qui est capturé, au dispatch :**

- le DXIL hôte et la signature racine sérialisée que le pipeline a reçus (relue par le désérialiseur de D3D12) ;
- les arguments racine tels que la liste hôte les a (`Sent`, `crate::draw`) ;
- les emplacements du tas de vues que le dispatch atteint : les tables à une vue de ses racines, et chaque mot des listes de ses tables (`SLOT_TABLES`) ;
- pour chacun, la vue telle que la couche l'a créée. Pendant qu'un programme est surveillé en `:p`, chaque écriture de descripteur hôte est notée (`note_srv`, `note_uav`, `note_cbv`, `note_sampler`, appelées à côté des `Create*View` de `descriptor/host.rs` et `byteviews.rs`) ;
- tous les samplers notés du tas de samplers lié ;
- une copie, sur la liste, juste avant le dispatch : chaque plage de tampon lue et chaque sous-ressource de texture vue ;
- une seconde copie juste après le dispatch pour chaque ressource écrite. Elle donne les empreintes attendues.

Quand la liste a tourné, le thread d'écriture de l'enregistreur relit les copies et écrit le paquet (`viper_capture::capture::write`).

**Coût hors usage.** Rien dans un build sans `diagnostics` : le module, les notes et l'accroche du dispatch sont sous `cfg`. Dans un build `diag` sans `:p`, chaque écriture de descripteur lit un booléen gardé dans un `OnceLock`.

**Refus.** Un paquet n'est pas écrit, et le journal dit pourquoi (quatre fois par programme au plus), si :

- le programme lit la mémoire du titre par adresse (`SLOT_MEMORY`) ou trace des structures (rayons) : exclus d'A1 par la recherche ;
- il choisit des vues dans tout le tas par un indice qu'il calcule (`SLOT_STRIDES`, données utilisateur `ResourceHeap`) ;
- une vue racine tombe dans un tampon inconnu : un bloc d'upload de la liste, par exemple ;
- un emplacement atteint a été fait par un chemin non noté, ou ne tient plus la ressource notée ;
- une texture n'est pas la copie hôte de sa ressource titre (textures placées de `texevents`, jumeaux de plans) ;
- l'état d'une texture sur la liste n'est pas connu ;
- les copies dépassent `LARP_RECORD_PACKAGE_MB`.

**Approximations connues.**

- Une vue de constantes ou de tampon que la liste désigne dans le tas du titre lu en place (`CONSTANTS_IN_HEAP`) est capturée sur 64 Kio à partir de son décalage : sa fin n'est pas connue à cet endroit.
- Une vue racine sans taille connue est capturée jusqu'à la fin de son tampon.
- Le tampon de la vue du tas du titre n'est pas rebasé : le rejoueur crée un tampon de sa taille entière, jusqu'à 2 Gio.
- Le contrôle A/A du rejeu (la traduction capturée doit redonner les empreintes capturées) dit si ces approximations suffisent pour un programme donné.

## Le rejeu (`viper-probe replay`)

```
viper-probe replay <dossier du paquet> [--adapter hardware|warp|<n>]
    [--dxil <fichier>]...                  autre DXIL, même signature racine
    [--translate <NOM=VALEUR,...|as-captured>]...   programme console retraduit
    [--variants-file <fichier>]            un texte de --translate par ligne
    [--aa]                                 jumeau A/A de la base, aa:base
    [--allow-widen-all]                    lance aussi LARP_AMD_WIDEN=all, étude délibérée seulement
    [--out <fichier.jsonl>]                verdicts, viper.replay/1
    [--time [--mode isolated|chained:N|chained-barrier:N] [--seed N] [--smoke]
            [--clock normal|dev-stable] [--records <dossier>] [--card-times <cardtimes.json>]
            [--time-differing]]                    aussi les output-mismatch, marquées
```

Le rejoueur (`apps/viper-probe/src/replay.rs`, partie D3D12 dans `replay/d3d12.rs`) fonctionne ainsi :

1. Il ouvre et vérifie le paquet, puis la session de mesure (`apps/viper-probe/src/bench.rs` : un périphérique, une file, une liste, une fence, un tas de timestamps).
2. Il construit la signature racine depuis le manifeste, les ressources, le tas de vues et le tas de samplers.
3. Pour chaque variante, il crée un pipeline et le lance deux fois. À chaque fois, il restaure d'abord les plages et sous-ressources capturées, puis dispatche, puis relit les sorties et calcule leurs empreintes.
4. Il juge le résultat.
5. Avec `--time`, il chronomètre les variantes jugées `ok` (section suivante).

Les variantes sont, dans l'ordre :

- `base` : le DXIL du paquet ;
- chaque `--dxil` : par exemple un conteneur écrit par `viper-lab translate --emit` sous une stratégie ;
- chaque `--translate` : le programme console retraduit par `with_options` sous les réglages du paquet, modifiés par ceux donnés. `NOM=` retire un réglage.

Avec `--aa`, un jumeau `aa:base` suit `base` : le même DXIL avec son propre pipeline, jugé comme les autres variantes puis chronométré dans les mêmes manches, il donne à chaque rejeu chronométré son propre plancher de bruit ; `--variants-file` ajoute en dernier un texte de `--translate` par ligne de son fichier (lignes vides et lignes commençant par `#` ignorées). Tous ces textes sont maintenant lus par `Options::changed`, qui refuse un nom inconnu (« is no setting of the translator »), et chaque enregistrement, `viper.replay/1` comme `viper.run/1`, porte le texte des réglages de sa variante : `as-captured` pour `base` et son jumeau, aucun pour un `--dxil` ([autolab.md](autolab.md)).

Une variante dont le `PSV0` lie un registre absent de la signature racine du paquet, ou dont l'interface hôte diffère de celle capturée, n'est pas lancée.


| Verdict | Sens |
|---|---|
| `ok` | les deux exécutions concordent entre elles et avec les empreintes attendues, bit à bit |
| `output-mismatch` | les deux exécutions concordent entre elles, pas avec les empreintes attendues |
| `incompatible-binding` | la variante lie autre chose que la signature racine du paquet, ou déclare une autre interface hôte. Elle n'est pas lancée et ne reçoit aucun temps |
| `nondeterministic` | deux exécutions de la même traduction diffèrent (atomiques, courses). Ne comparer qu'avec tolérance |
| `failed` | pipeline refusé, périphérique retiré, paquet abîmé |
| `refused` | une règle interdit de créer son pipeline sur une carte : ses réglages élargissent tout programme (`LARP_AMD_WIDEN=all`). Elle n'est pas lancée et ne reçoit aucun temps. `--allow-widen-all` lève la règle, pour une étude délibérée seulement ([autolab.md](autolab.md)) |

Chaque variante donne une ligne à l'écran et, avec `--out`, un enregistrement JSON `viper.replay/1` : paquet, programme, variante, empreinte du DXIL, empreinte des réglages, texte des réglages (`settings`), adaptateur, verdict, raison, et pour chaque sortie l'empreinte attendue et celles des deux exécutions.

## Le rejeu chronométré (`--time`)

Le verdict sert de porte. Une variante qui n'est pas `ok` n'est jamais chronométrée ; son enregistrement `viper.run/1` dit pourquoi :

- `refused` avec le verdict (`output-mismatch`, `nondeterministic`, `incompatible-binding`, `refused`) ;
- `failed` pour un échec.

Une seule exception, demandée : avec `--time-differing`, une variante `output-mismatch` est chronométrée quand la base est `ok`. Son enregistrement porte les conditions `output=differs` et `differing_dwords`, les mots de 32 bits qui diffèrent de la sortie de la base, donc de la capture ; `output` entre dans l'empreinte, si bien qu'il n'est jamais comparé à une variante exacte. C'est le coût d'une correction d'exactitude, jamais un équivalent ([autolab.md](autolab.md), « Le coût de l'exactitude »).

Les variantes `ok` passent sur la session de mesure comme les expériences du laboratoire ([laboratoire-gpu.md](laboratoire-gpu.md)), dans `apps/viper-probe/src/replay/timed.rs`.

**Un échantillon.** Chaque variante est un `Work` de la session (`Pass`, `replay/d3d12.rs`), et chaque échantillon se déroule ainsi :

1. Hors des timestamps, les plages et sous-ressources capturées sont restaurées depuis le paquet, puis chaque ressource passe dans l'état où le dispatch la lit ou l'écrit.
2. Entre les timestamps, le dispatch seul. Les liaisons (tas, signature racine, pipeline, arguments) sont posées une fois par liste.
3. Hors des timestamps, les ressources reviennent en `COPY_DEST`. Les sorties ne sont relues que pour les deux exécutions du verdict.

**Modes.**

- `isolated` (défaut) : barrière UAV, timestamp, dispatch, timestamp. Une restauration à chaque échantillon.
- `chained:N` et `chained-barrier:N` : une restauration, puis N dispatches entre deux timestamps. Les dispatches après le premier relisent ce que le précédent a écrit, comme `--skip-uav-refresh` de `d3d12-replayer`.

**Plan.** C'est un plan du laboratoire (`lab::spec`, identifiant `gpu.replay`, nom `replay-<hachage>`), avec ses valeurs par défaut, et sa forme `smoke` avec `--smoke` :

- chauffe de la session par le noyau de référence (200 ms) ;
- trois exécutions jetées par variante ;
- taille de bloc calculée sur le temps mur d'une liste d'un échantillon, restauration comprise (50 ms par liste, 64 échantillons au plus) ;
- manches dans un ordre tiré au hasard avec la graine `--seed`, gardée dans chaque enregistrement. Chaque manche contient chaque variante encore active et le noyau de référence ;
- règle d'arrêt de NVBench (bruit sous 0,5 %, au moins 10 échantillons et 0,5 s mesurées, 15 s au plus) ;
- échantillons filtrés par la référence de leur manche (`lab::analysis`).

**Sorties.** `records.jsonl` (`viper.run/1` via `crates/viper-record` et `lab::record`) et `rounds.txt` (l'ordre de chaque manche) dans `--records`, par défaut `viper-lab-out/replay-<hachage>`. Ces fichiers ne contiennent que des nombres et des empreintes :

- paramètres `program` et `dispatch` ;
- réglages `dxil` (empreinte), `settings_digest` et `settings` (le texte des changements) ;
- conditions `mode`, `dispatches_per_sample`, `restore`, adaptateur, horloges.

**Étalonnage contre `LARP_CARD_TIMES`.** Avec `--card-times <cardtimes.json>`, le rejeu compare le temps `base` au temps en jeu du même programme :

- Le temps en jeu est la somme des médianes en millisecondes par image des entrées `all.programs` du hachage, une par file, tirées de `viper-lab cardtimes`.
- La capture compte les dispatches du programme dans l'image capturée : `capture.dispatches_in_frame` du manifeste, avec `frame_complete` à `false` si l'image n'était pas finie à l'écriture.
- Le temps en jeu d'un dispatch est le premier divisé par le second.
- Le rapport est la médiane du rejeu divisée par ce temps.

Le résultat s'affiche et entre dans les compteurs de l'enregistrement `base` : `calibration.card_ms_per_frame`, `calibration.dispatches_in_frame`, `calibration.game_ns_per_dispatch`, `calibration.ratio`. Un rapport loin de 1 signale une capture peu représentative : caches froids ou chauds, autre concurrence, autre horloge. Le temps en jeu est une moyenne par dispatch qui inclut le recouvrement avec le reste de l'image ; seul l'ordre de grandeur se compare.

## Ce que le Codex du propriétaire lance sur le PC

1. Construire le build de diagnostic et `viper-probe` :
   ```
   cargo build --profile diag -p larp --features diagnostics
   cargo build --release -p viper-probe
   ```
2. Choisir les programmes de calcul chauds dans un `play.log` récent fait avec `LARP_CARD_TIMES=1` :
   ```
   viper-lab cardtimes play.log
   ```
   Retenir les hachages des programmes de calcul en tête.
3. Jouer jusqu'à la scène voulue avec la capture :
   ```
   $env:LARP_RECORD = "<hash1>:p,<hash2>:p"
   $env:LARP_RECORD_PACKAGES_DIR = "D:\viper-captures"
   ```
   Le dossier doit être hors du dépôt. Le journal dit `dispatch package: written` ou `not written, <raison>`.
4. Rejouer chaque paquet sur la carte, d'abord tel quel (contrôle A/A), puis sous des variantes :
   ```
   target\release\viper-probe replay D:\viper-captures\<hash>-<n> --adapter hardware --out D:\viper-captures\replay.jsonl
   target\release\viper-probe replay D:\viper-captures\<hash>-<n> --translate as-captured --translate LARP_SHADER_OPT=0 --out ...
   target\release\viper-probe replay D:\viper-captures\<hash>-<n> --dxil <conteneur de viper-lab translate --emit> --out ...
   ```
5. Chronométrer les variantes `ok` et étalonner contre le jeu. Le `cardtimes.json` doit venir de la partie même où le paquet a été capturé :
   ```
   viper-lab cardtimes play.log --out D:\viper-captures\cardtimes
   target\release\viper-probe replay D:\viper-captures\<hash>-<n> --adapter hardware --time --seed 7 `
       --translate as-captured --translate LARP_SHADER_OPT=0 `
       --card-times D:\viper-captures\cardtimes\cardtimes.json --records D:\viper-captures\replay-<hash>
   ```
   Refaire une fois avec `--clock dev-stable` (mode développeur de Windows) et vérifier que le classement des variantes est le même.
6. Ne rapporter que les lignes de verdict, `records.jsonl`, `rounds.txt`, les empreintes et les raisons de refus. Jamais un paquet, un blob ou un DXIL. Un `base` qui ne donne pas `ok` est le résultat à rapporter d'abord : la capture n'est pas fidèle pour ce programme.

## Sommets et pixels (A2) : difficultés et plan

Rien de ceci n'est implémenté. Le format garde `program.stage` à `compute` ; A2 viendra sous un schéma `viper.dispatch/2` (ou `viper.draw/1`), que le lecteur actuel refusera au lieu de le deviner.

**Assemblage.**

- À capturer : les tampons de sommets et d'index (plages réellement lues), le format d'index, la topologie, le nombre d'instances, les sommets et instances de base, la disposition d'entrée du pipeline (`HostPipeline::inputs`).
- Beaucoup de programmes console lisent leurs sommets par des chargements de tampon : la plage vient alors des vues, comme en A1.
- Les rectangles et quads de la console passent par un étage géométrique de la couche (`rect_list_gs`) : le paquet doit porter ce DXIL aussi.

**Rastériseur et sortie.**

- L'état entier, déjà réduit à un texte par `GraphicsState::describe` : remplissage, élimination, sens, biais de profondeur, échantillons, viewport, scissor, bornes de profondeur.
- Le mélange par cible, le facteur de mélange, les masques d'écriture et la référence de stencil, réglés sur la liste.
- Le masque de quad de la console (`quad_mask`, variante de pipeline de la couche) est un état de plus.

**Cibles et profondeur.**

- À capturer : le contenu initial de chaque cible, de la profondeur et du stencil juste avant le draw, puisqu'un draw lit ce que les précédents ont écrit.
- Les textures de profondeur à deux plans ont deux sous-ressources par mip : la copie et le format des blobs doivent les distinguer.
- Les jumeaux de couleur des plans de profondeur (`twin_plane_resource`) doivent rester liés à leur plan.
- Les empreintes de sortie couvrent les cibles, la profondeur et les UAV.

**Dérivées.** Elles se calculent par quads de 2×2 issus de la rastérisation. On rejoue donc le draw entier, jamais un sous-ensemble de pixels ; un scissor aligné sur des coordonnées paires préserve les quads si l'on réduit la zone. Les lanes auxiliaires et l'ordre des primitives sont déterministes sur un même matériel. Les écritures UAV d'un pixel shader sans ROV et les atomiques ne le sont pas : le contrôle A/A en deux exécutions reste obligatoire.

**Temps.** Celui d'un draw inclut sommets et rastérisation. On compare donc des variantes du pixel shader à vertex shader identique. Une variante qui change `discard` ou l'export de profondeur change aussi le test de profondeur précoce : à signaler à côté du verdict.

**Plan.**

1. Étendre le manifeste : `pipeline` (état graphique, formats de cibles, échantillons), `targets` et `depth` (ressources initiales), `draw` (indexé ou non, comptes, bases), tampons de sommets et d'index en vues racine.
2. Côté couche : accroche dans le chemin de draw de `crate::draw`, comme celle du dispatch, avec les cibles et la profondeur copiées avant et après. Le reste (notes de descripteurs, plages, rebasage, écriture) est déjà commun.
3. Côté rejeu : pipeline graphique depuis le manifeste, vues de cibles et de profondeur, restauration de leur contenu.
4. Tests WARP synthétiques : un triangle, un quad avec dérivées, un mélange, une profondeur.
5. Mesh shaders (`dispatch_mesh`) : capturés comme un dispatch, avec l'état de rastérisation.

## Statut

| Élément | Implémenté | Testé sur Mac | Compilé pour Windows | Testé en CI ou sur WARP | Validé sur la RX 6700 XT |
|---|---|---|---|---|---|
| Format `viper.dispatch/1`, écrivain, lecteur strict, validation, blobs | oui | oui (14 tests de `viper-capture`) | oui | oui : job `portable`, passage archived (`a1be5eb`) vert | sans objet |
| Écriture d'un paquet depuis un plan et une relecture (`capture::write`) | oui | oui (données factices) | oui | oui : job `portable`, passage archived (`a1be5eb`) vert | en attente |
| Contrôle des liaisons par `PSV0`, verdicts, enregistrement `viper.replay/1` | oui | oui | oui | oui : job `portable`, passage archived (`a1be5eb`) vert | en attente |
| Générateur de paquets synthétiques (HLSL ou programme console traduit) | oui | oui (programme `vir-eligible` et cas de l'interprète console) | oui | oui : job `portable`, passage archived (`a1be5eb`) vert | sans objet |
| Conversions D3D12 partagées (`viper_capture::d3d12`) | oui | non (Windows seulement) | oui | oui : job `windows`, même passage | en attente |
| `viper-probe replay`, verdicts | oui | partie portable (10 tests du rejeu) | oui | 1 test WARP écrit (les deux formes de `vir-eligible`, une variante qui écrit autrement, une qui lie autrement, une table de vues, des textures) : lancé sur WARP au passage archived (`a1be5eb`), les deux variantes jugées `ok` | en attente |
| `--translate` (retraduction par `with_options`) | oui | réglages seulement : aucun conteneur console dans le dépôt | oui | non | en attente |
| Capture dans `larp-gpu` (`LARP_RECORD=<hash>:p`) | oui | non (Windows seulement) | oui (`--features diagnostics` et sans) | compilée par le job `diag` (`a1be5eb`, vert), aucun test | en attente |
| Rejeu chronométré sur la session de mesure, porte des verdicts, `viper.run/1` | oui | plan, porte et enregistrement (tests portables) | oui | essai `--time --smoke` sur WARP écrit (base et forme par lane chronométrées, variante fausse refusée, enregistrements vérifiés) : lancé pour la première fois au second passage de la CI, sur la branche entièrement fusionnée, en cours à la rédaction | en attente |
| Étalonnage contre `LARP_CARD_TIMES` (`--card-times`, `dispatches_in_frame`) | oui | calcul et lecture de `cardtimes.json` (test portable) | oui | non | en attente : une capture et une partie réelles |
| Sommets et pixels (A2) | non : plan ci-dessus | non | non | non | non |

## Ce qui n'est pas vérifié

- Aucun paquet n'a été capturé en jeu : la capture n'a jamais tourné.
- La couverture réelle des programmes chauds est inconnue : combien seront refusés, et pour quelle raison.
- Le rejeu D3D12 n'a tourné que sur WARP, en CI (verdicts `ok` pour les deux variantes du test) ; son chronométrage n'a été que compilé, son essai WARP attend le second passage de la CI ; rien n'a tourné sur la carte.
- Que les barrières de transition après la restauration vident bien les copies avant le premier timestamp sur la RX 6700 XT. Un échantillon `isolated` en dépend.
- `--translate` n'a jamais traduit un vrai programme console.
- La copie d'une texture lit son état sur la liste (`HostList::last_use`) et suit `barriers::read_first`, comme l'enregistreur de passes. Elle n'a pas été vérifiée sur les textures en disposition de ressource de shader.
- Les copies de tampons supposent, comme l'enregistreur, que les tampons hôtes se copient dans l'état où la liste les a.
