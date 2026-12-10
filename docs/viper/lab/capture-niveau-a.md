# Capture et rejeu de niveau A

Branche `viper/autolab-capture-a`, sur `viper/autolab`. Mise en œuvre de la recommandation 1 de [recherche-capture-rejeu.md](recherche-capture-rejeu.md) (section 4.1, forme A1 côté hôte) : un dispatch de calcul capturé en jeu avec tout ce qu'il lit, puis rejoué hors du jeu sous d'autres traductions, ses sorties comparées bit à bit, puis chronométré sur la session de mesure du laboratoire GPU ([laboratoire-gpu.md](laboratoire-gpu.md)).

La branche `viper/capture-gfx` étend la capture aux **draws** (forme A2, schéma `viper.draw/1`, section « Les draws ») et aux **dispatches indirects** d'un enregistrement, et corrige ce qui a empêché la campagne 17 d'écrire un paquet (section « Ce que la campagne 17 a appris »). Le compte rendu de cette branche est [../nuit/capture-graphique.md](../nuit/capture-graphique.md).

**Règle des données.** Un paquet capturé contient le DXIL du titre, son programme console et le contenu de ses ressources. Il reste sur le PC du propriétaire. L'écrivain refuse tout dossier situé dans un arbre de travail git (il remonte les dossiers jusqu'à un `.git`). Seuls des verdicts, des empreintes et des nombres sortent du PC. Les tests du dépôt n'emploient que des paquets synthétiques.

## Le format `viper.dispatch/1`

Un paquet est un dossier :

- `manifest.json`, le manifeste ;
- `blobs/<BLAKE3 en hexadécimal>`, un fichier par contenu distinct. Deux plages identiques partagent un blob.

Le modèle est celui de `d3d12-replayer` (vkd3d-proton) : du JSON et des fichiers binaires. Les types sont dans `crates/viper-capture/src/manifest.rs`. Le lecteur (`Package::open`) refuse un champ inconnu, un autre schéma ou un manifeste incohérent. Il relit aussi chaque blob et vérifie son empreinte et sa longueur.

| Champ | Contenu |
|---|---|
| `schema` | `viper.dispatch/1` (un dispatch) ou `viper.draw/1` (un draw) |
| `program` | `hash` (le hachage du programme console tel que la couche le nomme), `stage` : `compute` pour un dispatch ; `vertex` ou `pixel` pour un draw, l'étage que les variantes remplacent |
| `translation` | `settings` (les réglages de `larp_shader::emit::Options::settings`, défauts résolus, champs `host.*` compris), `settings_digest` (`Options::digest`), `translator` (`larp_shader::SOURCES`), `diagnostics`, `interface` (empreinte de l'interface hôte déclarée : données utilisateur, vues racine, samplers immédiats, entrées de tables lues), `dxil` (blob du DXIL hôte dispatché), `console` (blob du programme console, pour retraduire) |
| `root` | la signature racine : `flags` (`D3D12_ROOT_SIGNATURE_FLAGS`), `parameters` (`constants`, `cbv`, `srv`, `uav` avec registre, espace et drapeaux ; `table` avec ses plages), `static_samplers`, et `visibility` : la `D3D12_SHADER_VISIBILITY` de chaque paramètre puis de chaque sampler statique, absente quand tout est visible de tous les étages (un dispatch). Deux paramètres au même registre ne se gênent que s'ils sont visibles d'un même étage |
| `resources` | chaque ressource, nommée ensuite par sa position. `buffer` : `bytes`, `uav`, `ranges` (décalage, longueur, blob ou rien pour des zéros). `texture` : dimension, format DXGI, largeur, hauteur, `layers`, `mips`, `planes` (absent : 1 ; 2 pour une profondeur avec stencil), `uav`, `subresources` (une par mip, tranche et plan, dans l'ordre de D3D12 : `row_bytes`, `rows`, `slices`, blob) |
| `heap` | le tas de vues : `size` et les vues posées (`slot`, `view`) : `cbv`, `srv-buffer`, `uav-buffer`, `srv-texture`, `uav-texture`, `null-cbv`, `null-srv`, `null-uav` |
| `samplers` | le tas de samplers : `size` et les samplers posés |
| `arguments` | un par paramètre racine : `constants` (les mots), `view` (ressource et décalage, ou rien pour une adresse nulle), `table` (emplacement de la première vue) |
| `dispatch` | `viper.dispatch/1` seulement : les groupes en x, y, z (1 à 65 535) |
| `draw` | `viper.draw/1` seulement : l'état et l'appel du draw (section « Les draws ») |
| `outputs` | chaque ressource que le dispatch ou le draw peut écrire (vues UAV, cibles, profondeur écrite) et l'empreinte BLAKE3 de son contenu après l'appel capturé |
| `capture` | texte libre : soumission, image, `dispatches_in_frame` ou `draws_in_frame`, `frame_complete`, et `indirect` (`true` : les groupes viennent de l'enregistrement d'un `ExecuteIndirect`) |

Le lecteur refuse un paquet dont le schéma, l'étage et l'appel ne s'accordent pas : un `viper.dispatch/1` porte `dispatch` et l'étage `compute`, un `viper.draw/1` porte `draw` et l'étage `vertex` ou `pixel`. Un paquet `viper.dispatch/1` écrit par cette branche est identique octet pour octet à celui d'avant : les champs nouveaux sont omis à leur défaut.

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

**Barrières des copies.** Les copies d'avant l'appel suivent une attente globale (`Wait::Dump` : tout ce qui précède, puis les copies) et sont suivies d'une seconde (`Wait::CopyAfter`) : l'appel ne peut écrire un octet avant que la copie l'ait lu. Les copies d'après l'appel ont les mêmes attentes. Avant cette branche, la seconde manquait.

**Dispatches indirects.** Un `ExecuteIndirect` de dispatch d'**un seul enregistrement, sans tampon de compte et non découpé** est capturé : ses 12 octets (groupes x, y, z) sont copiés dans la relecture juste avant l'exécution, après l'attente des copies, donc après tout ce qui a écrit l'enregistrement plus tôt dans la liste ou dans une soumission que la liste attend. À l'écriture, ces groupes deviennent `dispatch` et `capture.indirect` vaut `true`. Le rejeu exécute alors le dispatch par un `ExecuteIndirect` d'un enregistrement des mêmes groupes, posé dans un tampon d'upload (condition `call=indirect` des enregistrements). Sont refusés, avec leur raison : plusieurs enregistrements ou un compte lu par la carte (« an indirect execution of several records, or of a count the card reads »), un dispatch découpé en parties (« an indirect dispatch run in parts »). `viper.dispatch/1` ne porte qu'un triplet.

**Vues des tas : leur vrai propriétaire.** Le plan retrouve chaque descripteur dans les notes, puis une référence forte à la ressource notée parmi : ce que le tas garde à l'emplacement (`HostHeap::kept_at`) ; ce que tient un emplacement que le tas ne garde pas (les emplacements propres d'une liste, `HostHeap::make_held`, et les vues mises en scène, `stage::make_kept` et `FrameSet::add`), notée à la création de la vue (`note_held`) ; la copie hôte de la texture titre de la note. La garde d'identité reste : sans ressource vivante de même identité, le paquet est refusé. Les références tenues par `note_held` le sont jusqu'à la prochaine écriture de l'emplacement, et celles d'un paquet jusqu'à son écriture. C'était le refus de `f8425d3c03df62a0` à la campagne 17 (emplacement de la zone mise en scène).

**Le journal des issues.** Pour chaque programme surveillé, chaque appel est compté par image (direct, indirect, draw) avec son issue. Le thread d'écriture dit, une fois par programme et chaque fois que l'issue d'une image diffère de celle de l'image d'avant, `dispatch package: from this frame, <issue>` : « neither dispatched nor drawn », « dispatched indirectly, a package started », « drawn, not packaged, <raison> », « dispatched directly, not packaged, dropped, its bind failed ». Toutes les 30 s, une ligne `dispatch packages over N frames presented` donne par programme : images où il est appelé, appels directs, indirects, draws, appels perdus avant l'accroche, plans entrés, paquets commencés, écrits, perdus et en attente, et chaque raison de refus avec son compte. Ces compteurs ne dépendent pas des temps de carte.

**DRED.** `LARP_D3D12_DRED=0` (ou `off`, `false`, `no`, vide) éteint maintenant les données de retrait de périphérique ; avant, toute valeur l'allumait. Dans un build `diag`, DRED note chaque draw et dispatch en entier (`HostList::note_op`) : c'est le premier coût de la session de capture de la campagne 17 (4,7 images par seconde contre 25). Une session de capture tourne sans DRED (`gpu_debug` éteint dans `options.ini`, `LARP_D3D12_DRED` absent ou à `0`) ; l'enregistreur le rappelle au démarrage s'il le trouve allumé. L'accroche des paquets est distincte de `note_op`.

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
2. Choisir les programmes chauds dans un `play.log` récent fait avec `LARP_CARD_TIMES=1` :
   ```
   viper-lab cardtimes play.log
   ```
   Retenir les hachages en tête du tableau « program over all reports » : le coût sur tous les relevés, un relevé qui ne liste pas le programme comptant zéro (borne haute : le moindre élément de sa liste), avec la couverture (`listed in N of M`). Le premier tableau, la médiane sur les seuls relevés qui listent le programme, favorise un programme rare. Les programmes de calcul donnent des paquets `viper.dispatch/1`, les programmes de pixels ou de sommets des paquets `viper.draw/1`.
3. Jouer jusqu'à la scène voulue avec la capture, **DRED éteint** (`gpu_debug` éteint dans `options.ini`, `LARP_D3D12_DRED` absent ou à `0`) :
   ```
   $env:LARP_RECORD = "<hash1>:p,<hash2>:p"
   $env:LARP_RECORD_PACKAGES_DIR = "D:\viper-captures"
   Remove-Item Env:LARP_D3D12_DRED -ErrorAction SilentlyContinue
   ```
   Le dossier doit être hors du dépôt. Le journal dit `dispatch package: written` ou `not written, <raison>`, l'issue de chaque programme par image (`dispatch package: from this frame, ...`) et le bilan toutes les 30 s (`dispatch packages over N frames presented: ...`) ; rapporter ce bilan.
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

## Les draws (`viper.draw/1`)

Un draw d'un programme de sommets ou de pixels surveillé en `:p` est capturé comme un dispatch l'est, avec ce qu'un draw a de plus. Le programme sous test est l'étage dont le hachage est surveillé (`program.stage`) ; `translation` est sa traduction et son programme console, et l'autre étage du pipeline est capturé tel quel (`draw.partner`), jamais remplacé par une variante. On compare ainsi des variantes du pixel shader à vertex shader identique.

**Le champ `draw`** (types dans `crates/viper-capture/src/draw.rs`, énumérations D3D12 gardées comme nombres) :

| Champ | Contenu |
|---|---|
| `partner` | l'autre étage : `hash`, `stage` (`vertex` ou `pixel`), `dxil` et `console` (blobs) ; absent pour un programme de sommets dessiné sans étage de pixels |
| `state` | l'état fixe du pipeline hôte, tel que la couche l'a donné à `CreateGraphicsPipelineState` : `inputs` (sémantique, index, format, emplacement, décalage, par instance, pas), `strip_cut`, `topology_type`, `rasterizer` (remplissage, élimination, sens, biais de profondeur et ses bornes, clip, multiéchantillonnage, lignes, `forced_samples`, rastérisation conservatrice), `depth_stencil` (test et écriture de profondeur, fonction, stencil, masques, faces avant et arrière), `blend` (alpha-to-coverage, indépendant, un mélange par cible), `sample_mask`, `target_formats`, `depth_format`, `samples` (nombre, qualité) |
| `topology` | la topologie posée sur la liste hôte (`D3D_PRIMITIVE_TOPOLOGY`) |
| `vertex_buffers` | par emplacement : ressource, décalage, octets, pas |
| `index_buffer` | ressource, décalage, octets, format (`R16_UINT` ou `R32_UINT`) |
| `targets` | les vues de cibles dans l'ordre des emplacements : ressource (absente : vue nulle typée), format, dimension, mip, tranches, plan |
| `depth` | la vue de profondeur : ressource, format, dimension, mip, tranches, `flags` (`D3D12_DSV_FLAGS`, lecture seule de la profondeur ou du stencil) |
| `viewports`, `scissors`, `blend_factor`, `stencil_ref` | ce que la liste a posé |
| `call` | `indexed`, `count`, `instances`, `first` (premier sommet ou premier index), `base_vertex`, `first_instance` |

Les cibles et la profondeur sont des textures du paquet, avec leur contenu **avant** le draw (un draw lit ce que les précédents ont écrit : mélange, test de profondeur). Les sorties sont les cibles, la profondeur quand le draw peut l'écrire (`Draw::writes_depth` : écriture de profondeur ou de stencil permise par l'état et non interdite par la vue), et les ressources des vues UAV. Les tampons de sommets et d'index sont des plages de tampons comme les autres, rebasées de même.

**La capture.** L'accroche est dans `draw` et `draw_indexed` de `crates/larp-gpu/src/draw.rs` (`package_draw`), entre le bind et l'appel, et l'état fixe est gardé par `HostPipeline::graphics` à la création du pipeline (`viper_capture::d3d12::state`). Les mots des listes de tables de **chaque** étage sont gardés au bind (`State::package_words`) : avant, seuls ceux du dernier étage l'étaient. Le reste est commun avec le dispatch : notes des descripteurs, propriétaires des vues, plages, rebasage, copies avant et après, écriture. `draws_in_frame` compte les draws du programme dans l'image.

**Refus, avec leur raison dans le journal.** Un paquet infidèle est pire qu'un refus :

- un pipeline de mesh (« a mesh pipeline ») ;
- une variante de masque de quad, ou un draw sous un masque de quad qui laisse des pixels de côté (« a quad sample mask ») ;
- les rectangles de la console, que la couche complète par un étage géométrique ou sur le CPU (« rectangles, which the layer completes »), et tout pipeline fait avec un étage ou un test de bornes de profondeur de la couche (« its fixed-function state is not kept ») ;
- des cibles multiéchantillonnées (« multisampled targets ») ;
- un mélange qui lit le facteur de mélange quand la liste n'en a jamais posé (« a blend factor the list never set ») ;
- une cible ou une profondeur qui n'est pas la copie hôte de sa texture titre, une vue de cible que le format ne sait pas décrire ;
- un draw indirect (« an indirect draw (its counts in a record) ») ;
- les refus du dispatch, appliqués à chaque étage : mémoire du titre par adresse, structures de rayons, vues choisies dans tout le tas, emplacement non noté, tampon inconnu, copies au-delà de `LARP_RECORD_PACKAGE_MB`.

Ne sont **pas** refusés, et ne sont donc fidèles qu'au contrôle A/A près : un tampon de sommets sans copie hôte (son emplacement n'est pas lié, lu comme des zéros, comme la couche le fait), les topologies de la console dessinées en liste de triangles (le paquet porte la topologie de l'hôte), une texture à la fois cible et lue (non vérifié).

**Le rejeu.** `viper-probe replay` lit un paquet `viper.draw/1` comme un autre (`apps/viper-probe/src/replay/d3d12/draw.rs`) : signature racine avec ses visibilités, ressources (les cibles avec `ALLOW_RENDER_TARGET`, la profondeur avec `ALLOW_DEPTH_STENCIL`), vues de cibles et de profondeur dans des tas à elles, pipeline graphique de l'état capturé (`viper_capture::d3d12::pipeline`) où la variante remplace l'étage sous test, puis :

- `begin` : tas, signature racine graphique, pipeline, arguments, topologie, tampons de sommets et d'index, viewports, scissors, cibles, facteur de mélange, référence de stencil ;
- `before`, hors des timestamps : tout le contenu capturé restauré, **cibles et profondeur comprises**, puis chaque ressource dans l'état du draw (`RENDER_TARGET`, `DEPTH_WRITE` ou `DEPTH_READ`, `UNORDERED_ACCESS`, ou tous les états de lecture) ;
- entre les timestamps : le draw seul ;
- `after` : relecture des sorties pour le verdict, retour en `COPY_DEST`.

Les variantes sont celles du dispatch : `base`, `aa:base`, `--dxil`, `--translate` et `--variants-file` (le programme console de l'étage sous test retraduit). Une variante est `incompatible-binding` si son `PSV0` lie un registre que la signature racine ne rend pas visible à son étage (`bindings::check_for`), si son interface hôte diffère de la capture, ou si ses parties de signature `ISG1`, `OSG1` ou `PSG1` diffèrent de celles du DXIL capturé (`bindings::same_signatures`) : un étage qui lit ou écrit autre chose ne se lie plus à son voisin ni à ses cibles. Les verdicts et la porte du chronométrage sont ceux du dispatch. Les enregistrements `viper.run/1` d'un draw portent les paramètres `program`, `stage` et `draw` (nombre de sommets ou d'index, instances), et la condition `draws_per_sample`.

**Dérivées et quads.** Le draw est rejoué entier : les quads de 2×2 et les lanes auxiliaires sont ceux de la rastérisation, déterministes sur un même matériel. Les écritures UAV d'un pixel shader et les atomiques ne le sont pas ; le contrôle A/A en deux exécutions le dit (`nondeterministic`). Une variante qui change `discard` ou l'export de profondeur change aussi le test de profondeur précoce : son temps n'est pas comparable à une variante qui ne le fait pas.

**Le temps.** Celui d'un draw comprend l'assemblage, les sommets et la rastérisation : seul l'écart entre variantes du même étage a un sens.

**Autolab.** Un paquet `viper.draw/1` passe par `viper-lab autolab run` comme un paquet de dispatch : `autolab variants` retraduit le programme console de l'étage sous test, la sonde le rejoue, la sélection lit les mêmes enregistrements. Le seul changement dans `viper-lab` est l'étalonnage, qui accepte `draws_in_frame` (`Manifest::calls_in_frame`) ; les compteurs d'étalonnage gardent leurs noms (`calibration.dispatches_in_frame`, `calibration.game_ns_per_dispatch`) et comptent alors des draws.

**Tests.** Sur le Mac : le format, le lecteur et ses refus, le générateur de draws synthétiques (`viper_capture::synthetic::draw` : un quad sur des cibles carrées de texels de 32 bits, une cible entière écrite, une cible flottante mélangée par addition, une profondeur testée et écrite, des constantes racine au même registre pour les deux étages, une texture lue par une table), l'écriture d'un paquet depuis une relecture avec son autre étage, les visibilités et les signatures. Sous Windows : l'aller-retour des descriptions D3D12 (état fixe, vues de cibles et de profondeur, viewports, signature racine avec visibilités), et le test WARP `synthetic_packages_replay_to_their_verdicts` qui compile une paire HLSL (`vs_6_0`, `ps_6_0`), en fait un paquet dont Rust calcule les sorties, et juge cinq variantes du pixel shader : la base et une compilation `-Od` (`ok`), une qui écrit autrement (`output-mismatch`), une qui lie `t1` et une qui lit une autre entrée (`incompatible-binding`) ; puis un rejeu `--time --smoke` qui chronomètre la base, son jumeau et la variante `-Od`, refuse celle qui écrit autrement et vérifie les enregistrements. Aucun temps n'est vérifié.

## Ce que la campagne 17 a appris

La session de capture de la campagne 17 (`97ade3e`, cinq programmes de calcul en `:p`) n'a écrit aucun paquet ([analyse de Codex](https://github.com/Ophi0n/VIper/blob/viper/results/2026-12-10-rx6700xt-autolab/results/analyse-echec-capture.md)). Ce qui est corrigé ici :

1. `915ed81ea580a276`, `90f66a7ce8cd6085` et `df3aef23e6df0b24` sont dispatchés par `ExecuteIndirect` (classe `Bound::Writer` de `indirect.rs` : un enregistrement, pas de compte, numéro de premier groupe), chemin qui n'appelait pas le producteur de paquets. Le cas d'un enregistrement est maintenant capturé ; les autres sont refusés avec leur raison.
2. `f8425d3c03df62a0` était refusé parce que son emplacement est dans la zone mise en scène, dont la ressource est tenue par `Staged` ou `FrameSet`, jamais par `HostHeap::kept`. La ressource est maintenant notée à la création de ces vues et des emplacements propres des listes.
3. Les issues par programme et par image, et le bilan toutes les 30 s, disent ce qu'il advient de chaque programme, indépendamment des temps de carte.
4. `LARP_CARD_TIMES` ne liste par relevé que les 40 genres de travail les plus lourds (et les 30 programmes de draws les plus lourds), sur plus de 1 400 : un programme léger ou intermittent peut tourner sans y paraître. En build `diag`, les genres de travail de la couche et les intervalles entre listes prennent plus de ces 40 places, et la session ralentie à 4,7 images par seconde change leur poids. Correction : en build `diagnostics`, les programmes de `LARP_RECORD` sont toujours listés au-delà des 40 et des 30 (`cardzones::recorded`). Le filtre de 2 000 draws par image de `viper-lab cardtimes` s'applique à tous les programmes à la fois et n'en fait disparaître aucun en particulier. `viper-lab cardtimes` classe désormais aussi les programmes par leur coût sur tous les relevés, avec leur couverture (tableau « program over all reports », clé `coverage` du JSON).
5. DRED est la première cause du ralentissement de la session de capture : il se coupe maintenant par `LARP_D3D12_DRED=0`, et une capture se fait sans lui.

## Statut

| Élément | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Format `viper.dispatch/1`, écrivain, lecteur strict, validation, blobs | oui | oui | oui (tests de `viper-capture`) | sans objet | oui : passage archived (`a1be5eb`) | sans objet | sans objet |
| Format `viper.draw/1` (`draw`, visibilités, plans), lecteur, refus, compatibilité octet pour octet des paquets de dispatch | oui | oui | oui (25 tests de `viper-capture`) | sans objet | non : branche non poussée | sans objet | sans objet |
| Générateur de draws synthétiques, écriture d'un draw depuis une relecture | oui | oui | oui | sans objet | non | sans objet | sans objet |
| Conversions D3D12 de l'état fixe, des vues de cibles, de la signature racine avec visibilités | oui | oui | non (Windows seulement), vérifié par le type | sans objet | non | tests écrits, jamais lancés | sans objet |
| Rejeu d'un draw, verdicts, variantes, chronométrage, `viper.run/1` | oui | oui | partie portable (tests de `viper-probe`) | sans objet | non | test WARP écrit, jamais lancé | oui |
| Contrôle des liaisons par visibilité, des signatures `ISG1`/`OSG1`/`PSG1` | oui | oui | oui | sans objet | non | dans le test WARP | sans objet |
| Capture des draws dans `larp-gpu` | oui | oui | non (Windows seulement), vérifié par le type avec et sans `diagnostics` | sans objet | non | non : aucun test hors du jeu | oui |
| Capture des dispatches indirects d'un enregistrement ; rejeu par `ExecuteIndirect` | oui | oui | partie portable | sans objet | non | rejeu : test WARP écrit ; capture : aucun test | oui |
| Propriétaires des vues (mises en scène, emplacements de liste), barrières des copies | oui | oui | non, vérifié par le type | sans objet | non | non | oui |
| Issues par programme et par image, bilan | oui | oui | non, vérifié par le type | sans objet | non | non | oui |
| Programmes surveillés listés au-delà des 40 dans `LARP_CARD_TIMES` (`diag`) | oui | oui | non, vérifié par le type | sans objet | non | sans objet | oui |
| Classement de `viper-lab cardtimes` par coût sur tous les relevés, couverture | oui | oui | oui | sans objet | non | sans objet | sans objet |
| `LARP_D3D12_DRED=0` éteint DRED | oui | oui | non, vérifié par le type | sans objet | non | sans objet | oui |
| Autolab sur un paquet de draw (étalonnage par `draws_in_frame`) | oui | oui | oui (tests d'autolab inchangés) | sans objet | non | non : le test d'autolab sur WARP n'emploie qu'un paquet de dispatch | oui |

## Ce qui n'est pas vérifié

- Aucun paquet n'a été capturé en jeu, ni de dispatch ni de draw : la capture n'a jamais écrit de paquet.
- Rien de cette branche n'a tourné sous Windows : le code D3D12 est vérifié par le type seulement, et les tests WARP écrits n'ont jamais été lancés.
- La capture des draws n'a aucun test hors du jeu : un test qui passerait par le vrai producteur de paquets demande l'hôte de la couche (tas, mise en scène, listes) et n'existe pas. De même pour les propriétaires des vues (une vue dans un emplacement du titre, une vue mise en scène gardée, un `FrameSet`, un emplacement de liste, un emplacement recyclé de A à B puis à nul) et pour la copie de l'enregistrement d'un dispatch indirect écrit par la carte.
- Que la copie d'une cible ou d'une profondeur sur la liste, dans l'état où la liste l'a (`HostList::last_use`, `barriers::read_first`), lise le contenu que le draw voit. Les profondeurs à deux plans n'ont été copiées nulle part.
- Le facteur de mélange d'une liste qui n'en a jamais posé est écrit `[1, 1, 1, 1]` ; le paquet est refusé si le mélange le lit.
- La couverture réelle : combien de draws des programmes de pixels chauds seront refusés, et pour quelle raison. Le bilan toutes les 30 s le dira.
- `--translate` d'un programme de pixels : `autolab variants` retraduit le programme console de l'étage sous test ; aucun conteneur console de pixels n'a été traduit par ce chemin.
- Le rejeu chronométré d'un draw sur la carte, et que la restauration des cibles entre les échantillons soit finie avant le premier timestamp.
