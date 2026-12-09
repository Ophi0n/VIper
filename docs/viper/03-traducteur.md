# 3. Le traducteur de shaders : où se perd l'efficacité de la console

Ce document décrit la chaîne de traduction, cartographie les informations que la console possède et que la traduction perd, classe les causes de l'inflation et de la pression de registres, puis présente la direction retenue (préserver la classe scalaire) et ce qui en est implémenté.

**Ce qui a tourné sur une carte.** Le travail décrit ici a été fait sans GPU. La première campagne de mesure (RX 6700 XT du propriétaire, build `bd18db8`, branche `viper/results/2026-12-09-rx6700xt`) a depuis compilé une partie des traductions avec Radeon GPU Analyzer et exécuté des sondes sur la carte ; ces résultats portent la marque **(m) mesuré sur la carte du propriétaire**. Les mécanismes arrivés dans `dev` après `bd18db8` (preuves du produit legacy, mode gardé, forme du produit-somme, corrections F1 à F3, `LARP_AMD_WIDEN`, `LARP_WAVE_FLOW`) n'ont tourné ni sur une carte ni à travers un compilateur de pilote. Chaque affirmation sur un compilateur porte l'une de ces étiquettes :

- **(m) mesuré sur la carte du propriétaire** : `results/` de la branche ci-dessus, avec ses réserves ([01-etat-des-lieux.md](01-etat-des-lieux.md)) ;
- **(a) mesuré par d'autres** : données citées ([01-etat-des-lieux.md](01-etat-des-lieux.md), mesures publiées pour `39f0e9aeb156a61c`, PR et issues upstream) ;
- **(b) déduit des sources publiques de compilateurs** : lues via un outil qui relaie le texte des fichiers, donc noms de fonctions et conditions relayés, pas vérifiés à l'octet. LLVM = `llvm/llvm-project` main, LLPC = `GPUOpen-Drivers/llpc` dev, Mesa = main (miroir GitHub). L'annexe [research-architectures.md](research-architectures.md) (sections A3, B3, B4) contient une seconde lecture indépendante de certaines d'entre elles ;
- **(c) hypothèse**.

Le compilateur qu'utilise le pilote D3D12 Windows d'AMD (`amdxc64.dll`) pour le DXIL n'est pas public (rien trouvé). Toute phrase de la forme « le pilote Windows fait X » est donc (c), même quand LLVM, LLPC et ACO s'accordent, sauf quand un listing de RGA compilé avec le `amdxc64.dll` installé du propriétaire le montre (m).

Références de code : base `dev` à `c974ca8` ; les numéros de ligne sont ceux de la branche `viper/translator-scalar` au moment de l'étude (`lower.rs` y avait 19 lignes de plus que sur `dev` : 4 avant la ligne 4600, le reste vers la ligne 4940). Ils ont bougé depuis ; les noms de fonctions restent la référence stable.

## 3.1 La chaîne de traduction

Un shader Xbox Series est un conteneur DXBC standard (`dxbc.rs`). Sa partie `DXIL` (`dxil.rs`) peut porter, autour du bitcode LLVM, une table `XDAT` qui indexe des blocs, dont `xbop` (options du compilateur) et le code machine GFX10 compressé par zlib. Le bitcode peut utiliser des intrinsèques propres à la console ; c'est pourquoi la couche traduit en général le **code machine**, pas le bitcode (`crates/larp-shader/src/lib.rs`). Pour ce titre, le bitcode est de toute façon absent : voir [04-architectures-alternatives.md](04-architectures-alternatives.md), section 4.8.

Étapes, dans `crates/larp-shader/src/` :

1. `native.rs` : lit l'enregistrement FSSM du programme (étage, taille de wave, nombre de VGPR, disposition des paramètres racine, table des ressources utilisées) et le code machine.
2. `gfx10/` : décode les instructions RDNA 2.
3. `ir.rs` : forme SSA (chaque valeur définie une fois) où chaque lecture, écriture et phi nomme son registre et sa classe console (`Reg::S`, `Reg::Scc`, `Reg::V`).
4. `structure.rs` : structuration du flot de contrôle, gardes par instruction là où l'appartenance d'une lane au masque EXEC n'est pas prouvée.
5. `resource.rs` : origine de chaque descripteur.
6. `emit/lower.rs` : abaissement en DXIL (opérations `dx.op`), instruction par instruction.
7. `emit/bitcode/opt.rs` : passes de nettoyage (fusion sous dominance `REUSE` et `FIXED`, sortie de boucle `hoist_loops`), réglables par `LARP_SHADER_OPT`.
8. `emit/shader.rs`, `emit/container.rs` : conteneur DXIL hôte, `PSV0`, empreinte.
9. Puis le compilateur du pilote hôte transforme ce DXIL en code machine RDNA 2. C'est lui qui doit **retrouver** ce que la console savait déjà.

## 3.2 Carte des pertes d'information

### 3.2.1 Classe de registre (scalaire : une valeur par wave ; vectorielle : une par lane)

**Ce que porte le code console.** Le compilateur console a déjà fait son analyse de divergence. Un dword de SGPR, SCC et toute instruction SALU ou SMEM est uniforme par construction ; le calcul flottant sur données uniformes passe par des VGPR et revient avec `v_readfirstlane_b32`.

**IR : conservée.** `Reg::S` / `Reg::Scc` / `Reg::V` nomment chaque lecture, écriture et phi (`ir.rs:25-30`, `93-108`). `unspill` rend même la classe scalaire aux SGPR que le compilateur console avait garés dans des lanes de VGPR (`ir.rs:249`).

**Structuration : conservée en partie, et une chose changée exprès.** `Atom::Uniform` (un SCC, identique dans toutes les lanes) est distingué de `Atom::Lane` (`structure.rs:44-70`), et un branchement sur `Atom::Uniform` seul est un branchement uniforme (`structure.rs:801-811`). Mais un branchement sur un test à l'échelle de la wave d'un masque de lanes (`s_cbranch_execz`, `vccz`, SCC d'une opération sur masque) « devient un branchement sur le bit propre de la lane » (`structure.rs:4-12`). Sur la console ce branchement est uniforme (la wave part d'un côté et EXEC masque les lanes) ; dans la traduction il varie par lane. C'est **le plus grand changement de classe à lui seul** : c'est lui qui transforme le masquage EXEC en flot de contrôle, et il rend « par lane » au point de jonction tout scalaire que la région écrit.

**Abaissement : perdue.** `Lower::vals: HashMap<Value, Val>` avec `Val::I32 | Bit | Missing` (`lower.rs:50-55`, `312`) : le registre d'une valeur n'est plus regardé. Chaque instruction SALU devient une ou quelques instructions `i32` dans le bloc courant (`sop`, `lower.rs:7972`). La classe n'est consultée qu'ici :

- `joined_alike` / `whole_blocks` : si un handle de descripteur reçoit la marque non uniforme (`lower.rs:9574`, `9527`). Critère structurel (chaque prédécesseur est-il un bloc que toutes les lanes exécutent), pas de provenance.
- `lane_uniform`, `scalar_made`, `emit/alike.rs`, `emit/made.rs` : valeurs de VGPR que toutes les lanes tiennent à l'identique, seulement pour un programme wave64 sur un hôte à waves de 32 (`lower.rs:1135`, `1231`, `3226-3229`). Inutilisé sur RDNA 2.
- `heap_first_lane` : sur AMD, les pixel shaders lisent un index de tas non marqué avec `waveReadLaneFirst` (`shader.rs:729-737`, `lower.rs:2228`).

**Ce que le DXIL dit au pilote : rien sur la classe.** Le pilote voit du SSA `i32` par invocation et doit prouver l'uniformité à nouveau. Ce que son analyse peut retrouver, construction par construction :

| Construction émise | Où | Uniforme pour une analyse de divergence ? |
|---|---|---|
| constantes racine : `cbufferLoadLegacy` sur `b0, space0`, bloc d'entrée | `lower.rs:4461-4482`, `shader.rs:543` | oui (b) : en NIR, `load_ubo` est uniforme si ses opérandes le sont ; LLVM ne compte aucun chargement de tampon parmi les sources de divergence |
| constantes entières, arithmétique sur valeurs uniformes | `sop` | oui (b) |
| `waveReadLaneFirst` (le `v_readfirstlane_b32` console, index de tas des pixel shaders AMD) | `lower.rs:6913`, `shader.rs:737` | oui (b) : `readfirstlane` est `AlwaysUniform` dans LLVM. Mesuré plus lent quand ajouté autour des chargements sur RDNA 2 sous Windows (a : `LARP_UNIFORM_LOADS`, 533 k → 588 k) |
| la même chose dans un pixel shader : `select(isHelperLane, own, first)` après chaque lecture de première lane | `helper_reads_own`, `lower.rs:6897`, appelé en `11408` | **non** (c) : `isHelperLane` varie par lane, donc la sélection est divergente, et tout scalaire que la console tirait d'une lecture de première lane redevient par lane |
| `rawBufferLoad` via les SRV racine `t252`/`t253`/`t255` (listes, décalages, pas) à offset uniforme | `heap_slot` `10251`, `shift_at` `10060`, `slot_word` `9969` | valeur uniforme (b), mais un chargement de tampon brut atterrit dans un VGPR sauf si le compilateur choisit SMEM : LLPC exige un descripteur invariant et un pointeur non divergent (`LowerBufferOperations.cpp`, `replaceLoadStore`) ; ACO exige `!def.divergent` et un accès non inscriptible (`ac_nir_lower_mem_access_bit_sizes.c`, `set_smem_access_flags`). Avec LLVM, une valeur uniforme tenue dans un VGPR et utilisée dans plusieurs blocs coûte un `v_readfirstlane_b32` (`SIFixSGPRCopies.cpp`, `lowerVGPR2SGPRCopies`) |
| `createHandleFromHeap(index, false, nonuniform=false)` | `shader.rs:770` | LLPC enveloppe un index non constant et non marqué dans `readfirstlane` (`DescBuilder.cpp`, `scalarizeIfUniform`) (b) |
| `createHandleFromHeap(..., nonuniform=true)` : mémoire du titre (`memory`, `lower.rs:4663`), descripteurs joints sur AMD (`split_join` `9527`), requêtes de taille (`size_view_handle`), descripteurs par lane | | **non** : la marque dit que chaque lane peut nommer une autre vue. LLVM construit alors une boucle par lane autour de l'accès (`readfirstlane`, comparaison, `s_and_saveexec`) (de mémoire de `SIInstrInfo`, non relu : c) |
| un phi à une jonction derrière un branchement par lane | tout scalaire qu'une région sautée écrit | **non** (b) : `GenericUniformityImpl.h`, `analyzeControlDivergence`, contamine les phis de la jonction ; seule exemption, un phi dont toutes les entrées sont la même valeur. NIR `visit_if_merge_phi` de même. Un phi de deux constantes différentes est divergent |
| une valeur qui sort d'une boucle dont les lanes sortent une à une, et les valeurs portées par la boucle | tout compteur de boucle scalaire de la console, et les compteurs d'itérations du traducteur (`lower.rs:3889-3901`, `count_ahead` `15321`) | **non** pour ce qui est lu après la boucle (b) : divergence temporelle de LLVM (`propagateTemporalDivergence`), NIR `visit_loop_exit_phi` |
| identifiants de thread, `waveGetLaneIndex` | entrées | non |

**Instructions scalaires console et ce qu'elles deviennent.** Compté dans le code, avant les passes de nettoyage (qui replient les constantes et fusionnent sous dominance, section 3.2.4) :

| Console (1 instruction) | DXIL hôte | Chargements |
|---|---|---|
| `s_load_dwordxN` d'un descripteur depuis une table | rien au chargement. Dans chaque bloc d'usage : `add`, `lshr 5`, `shl 2`, `rawBufferLoad(t252)`, `extractvalue`, `bitcast` (`heap_index` `10207`, `heap_slot` `10251`) ; pour une vue brute `lshr 31`, `icmp`, `select`, `shl 4` (`in_heap` `9669`) ; `UMin` avec la limite du tas, `createHandleFromHeap`, `annotateHandle` (`shader.rs:742-785`) | 1 par (bloc, descripteur, sorte de vue) |
| `s_buffer_load_dword` via la vue de constantes d'une table | ce qui précède, puis `select`, `add`, `rawBufferLoad` de la ligne de 16 octets, `extractvalue`, `bitcast` (`table_constants` `9728`, `constants_row` `9773`, `smem` `8669-8703`) | 2 |
| `s_buffer_load_dword` via une SRV de table | handle comme ci-dessus ; `UMin`, `shl`, `rawBufferLoad(t253)`, `extractvalue`, `bitcast`, `select` (`shift_at` `10060`, `listed_shift` `10044`) ; `add` et parfois `UMax` (`shifted` `10090`) ; `UMin` sur l'offset (`shader.rs:495-517`) ; `rawBufferLoad` (`smem` `8627-8658`) | 3 |
| `s_buffer_load_dword` via une vue choisie dans le tas par un index | `slot_word` (`UMin`, `shl`, `rawBufferLoad(t255)`), puis **deux** losanges gardés, l'un lisant en brut et l'autre comme tampon de constantes : 4 nouveaux blocs et 2 phis par dword (`smem` `8570-8626`) | 2 + 1 |
| `s_buffer_load_dword` via une CBV racine | `cbufferLoadLegacy` (`smem` `8704-8735`) | 1 |
| `s_load_dword` de mémoire du titre par adresse | `lshr`, `and`, `shl`, `or`, `UMin`, `shl`, `rawBufferLoad(directory)`, 2 `extractvalue`, 2 `bitcast`, `icmp`, `urem`, `add`, `shl`, une écriture conditionnelle dans un bloc à elle (2 nouveaux blocs), `add`, `UMin`, `createHandleFromHeap` **non uniforme**, `annotateHandle`, `and`, `add`, `rawBufferLoad` ; tout cela à nouveau par groupe de 4 dwords supplémentaires (`memory` `4600`, `memory_smem` `4860`, boucle en `4897`) | 2 par 4 dwords |
| SALU (`s_add_u32`, `s_lshl_b32`, …) | 1 à 3 opérations `i32` ; SCC est calculé aussi, et abandonné s'il est mort | 0 |

Pourquoi des handles de tas : les vues d'une table ne sont pas à des emplacements hôte fixes. L'hôte écrit une liste d'emplacements par table et par liaison (`draw.rs:5012`, `stage_lists`), et la vue de constantes d'une table n'a « pas de descripteur à elle » (`emit/mod.rs:26-31`) : son mot de liste dit où se trouvent les octets dans une vue brute de la mémoire du titre fournie à la carte (`Constants::InHeap`, `draw.rs:1456-1463`, `1472`), à granularité de 16 octets et sans descripteur écrit par draw.

### 3.2.2 Durée de vie, réutilisation des registres, phis

- **IR.** `rename` place un phi pour chaque registre vivant à l'entrée de chaque bloc à deux prédécesseurs ou plus, puis retire les phis triviaux jusqu'au point fixe (`ir.rs:483-548`, `497-515`, `1609`). La vivacité est exacte par dword de registre (`ir.rs:1566`) mais insensible au chemin : un registre que la console réutilise pour des valeurs sans rapport sur deux chemins, lu après la jonction par les seules lanes d'un chemin, reçoit quand même un phi.
- **Abaissement.** Un phi DXIL par phi d'IR, EXEC mis à part (`lower.rs:3939-3951`). S'y ajoutent : un phi `i1` par masque de lanes joint (`pending_masks`, `fill_round` `15504`), un phi compteur `i32` par en-tête de boucle qui ne compte pas jusqu'à un littéral (`3889-3901`) avec une variable globale par invocation `loop_stuck` sous `LARP_LOOP_EXIT` (`15293`), un phi par valeur qui sort d'un losange gardé (`end_guarded` `6398`), un phi par index de descripteur joint (`descriptor_phi`).
- **Constantes sur les arêtes.** Une arête qui apporte un registre sans forme DXIL apporte `i32 0` (`fill_round`, `lower.rs:15504` ; les zéros en `15591-15660`). Les phis de constantes viennent donc du traducteur autant que des `s_mov_b32 sN, k` de la console.
- **Combien.** Par jonction : les registres vivants à travers elle dont les définitions qui l'atteignent diffèrent. Pour un saut par lane, chaque SGPR, SCC et VGPR que la région écrit et qui est lu ensuite. Pour une boucle, chaque registre que le corps écrit et dont l'en-tête a besoin, plus le compteur. Non dénombrable ici sur des programmes réels (pas de fichiers du jeu) ; les compteurs de la section 3.5 (`scalar_joins`, `scalar_joins_split`) le rapportent par programme. Mesuré pour `39f0e9aeb156a61c` : 543 phis dans 1 744 blocs (a).
- **Arêtes critiques.** Toute arête avant d'un branchement conditionnel vers une jonction reçoit un bloc vide (`edge`, `lower.rs:15370-15385`), « so loops have dedicated exits and preheaders as DXC emits them ». Les entrées d'un phi arrivent alors de blocs vides. LLVM copie une entrée SGPR d'un phi de classe vectorielle à la fin de son bloc d'arrivée (`SIFixSGPRCopies.cpp`, `processPHINode`) (b). C'est la forme que l'observateur décrit pour les scalaires garés (« `s_mov_b32` and constants just before a branch ») : constantes et scalaires copiés dans le VGPR d'un phi divergent (c pour le lien, a pour l'observation).
- **`LARP_JOIN_EDGES`.** `skip_empty_edges` (`bitcode.rs:694`, appelé en `shader.rs:1175`) supprime un bloc vide à prédécesseur unique, sauf si ce prédécesseur atteint déjà la cible. Aucune instruction ne bouge. Les copies de phi appartiennent alors au bloc qui branche. Mesuré sur RX 7900 XT : 144 → 72 et 96 → 45 VGPR sur deux programmes (a, commentaire de `emit/mod.rs:234-241`).

### 3.2.3 Masquage EXEC contre branchements

- La console masque avec EXEC gratuitement. La structuration prouve, par instruction vectorielle, que toute lane qui l'atteint est dans EXEC ; ce qu'elle ne peut prouver reste comme garde de l'instruction (`Structured::guards`, `structure.rs:822-826`).
- Une écriture de VGPR gardée est `select(guard, new, old)` (`write_placed` `lower.rs:6241`, sélection en `6249-6252` ; flottants en `6357`). L'ancienne valeur reste vivante. Un chargement ou une écriture gardé à effet est un losange de deux nouveaux blocs (`begin_guarded` `6388`).
- Le booléen de la garde est reconstruit dans chaque bloc DXIL qui en a besoin (`bools`, indexé par bloc, `lower.rs:319`).
- Compteurs de `apps/larp/src/translate.rs:805-832` : `guarded` compte les gardes `Some` ; `opaque` celles dont le support contient un `Atom::Opaque` (un masque où la passe ne voit pas, testé en extrayant le bit de la lane dans la paire de registres) ; `lane_branches` / `uniform_branches` séparent les branchements selon que la condition porte sur `Atom::Uniform` seul.
- Code sous un branchement plutôt que sous une sélection : chaque fois que la console sautait la région avec `s_cbranch_execz`/`vccz`. Les instructions de la région n'ont alors pas besoin de garde, mais ses scalaires sont par lane à la jonction (3.2.1).

### 3.2.4 Accès aux descripteurs, et ce qui est refait à chaque bloc

Console : un seul `s_load_dwordx8` depuis le pointeur de table plus une constante, puis le descripteur reste dans des SGPR. Hôte : lecture de liste, bornage, `createHandleFromHeap`, `annotateHandle`, et pour les tampons une lecture de décalage.

- Les caches sont indexés par bloc DXIL : `handles` (`lower.rs:9412`), `constants` (`9737`), `strides` (`9981`), `shifts` (`10022`). L'abaissement fabrique donc la chaîne entière une fois par bloc qui utilise le descripteur, pas au chargement console.
- Le nettoyage fusionne sous dominance : `REUSE` pour les instructions pures, `FIXED` pour les lectures des tables propres de l'hôte et, dans un programme sans écriture de tampon, toute lecture de tampon (`bitcode/opt.rs:15-38`, `merge` `746`, test en `889-903`). `hoist_loops` les déplace en pré-en-tête, mais la création de handle et les chargements de tampon de constantes seulement depuis l'en-tête de boucle : la spéculation « can hold invalid/divergent descriptor indices (triggering OOB heap/descriptor faults on uniform handles) » (`opt.rs:1065-1075`).
- Ce qui reste : une chaîne par descripteur dans chacune de deux branches sœurs, dans chaque bloc conditionnel d'une boucle, et partout où le premier usage ne domine pas les autres. Et la chaîne fusionnée est une seule valeur à longue durée de vie : la console recharge un descripteur près de ses usages (2 484 `s_load_dword*` dans `39f0e9aeb156a61c`), la traduction garde un handle vivant de son premier usage à son dernier (451 `s_load_dword*` sur l'hôte) (a pour les comptes, c pour la cause).
- `heap_first_lane` : le `waveReadLaneFirst` est une opération de wave (`Effect::Lanes`, `opt.rs:223-227`), réutilisée seulement dans un même bloc (`906-916`). Un pixel shader AMD en a donc un par index distinct et par bloc.

### 3.2.5 Largeur d'accès, regroupement, bornes

- Le regroupement est conservé jusqu'aux 4 composantes que renvoie un `rawBufferLoad` : `s_buffer_load_dwordx8/x16` donne 2 ou 4 chargements via une SRV (`lower.rs:8628-8657`), un chargement par ligne de 16 octets via une vue de constantes (`8669-8686`), un `cbufferLoadLegacy` par ligne via une CBV racine (`8704-8735`). Un chargement de mémoire du titre répète toute la recherche de page par groupe (`4897`).
- Bornes, chacune un `dx.op.binary` `UMin` (40) :
  - chaque accès à un tampon brut ou typé dont l'offset n'est pas connu inférieur à 2 Gio (`Shader::op`, `shader.rs:495-517`, avec une recherche de borne supérieure sur 5 niveaux) ;
  - chaque index de tas de vues contre l'emplacement nul du tas hôte, chaque index de sampler contre 2 047 (`heap_handle`, `shader.rs:742-758`) ;
  - chaque index dans les tables de décalages et de pas (`lower.rs:10064`, `9989`), un index de tas de vues calculé contre la limite du titre (`10282`), la page d'une adresse de mémoire du titre (`4612`).
- Un contrôle de dépassement, `UMax` (39) de l'offset et de l'offset décalé, sauf si l'offset est connu petit (`shifted` `10090`).
- Mesuré : `s_min_u32`/`v_min_u32` de 22 à 19 360 sur les 18 programmes (a).

### 3.2.6 Arithmétique que l'hôte n'a pas (opérations DXIL par instruction console)

| Console | Séquence hôte | Opérations |
|---|---|---|
| `v_mul_legacy_f32` | `fmul`, `FAbs`, `FAbs`, `FMin`, `fcmp oeq`, `select` (`legacy_mul`) | 6 |
| … un facteur est une constante finie non nulle | `fmul`, `fcmp`, `select` | 3 |
| … un facteur est prouvé jamais nul (`LARP_LEGACY_MUL_PROOFS`) | `fmul`, `fcmp` de l'autre, `select` | 3 |
| … facteurs prouvés de bit de signe nul et finis (`LARP_LEGACY_MUL_PROOFS`) | `fmul` | 1 |
| … les deux facteurs sont la même valeur | `fmul` | 1 |
| … sur RDNA 4 | `fmul`, 2 `fcmp`, `or`, `select` | 5 |
| `v_fma_f32`, `v_fmac_f32` (`LARP_FMA_FORM` non défini ou `fmad`) | `dx.op` `FMad` ; le pilote du propriétaire l'a compilé en `v_mul_f32` + `v_add_f32` (m, sondes 3 et 34) | 1 (2 instructions machine) |
| f32 → bits f16, arrondi au plus proche pair (`f16_bits`) | séquence entière | 23 |
| … vers zéro | séquence entière avec un `fmul` et un `fptoui` | 22 |
| … avec conversion demi-flottant native prouvée au démarrage (`half_convert::native`) | | 1 |
| `v_bfe_u32` à opérandes registres (`bfe`) | | 8 |
| `v_bfe_i32` | | 15 |
| `v_med3_f32` sur AMD (`med3`) | 2 `FMin`, 2 `FMax` | 4 |
| `v_med3_f32` ailleurs | + `FMin`, 3 tests NaN (9), 2 `or`, `select` | 17 |
| `v_max_f32` / `v_min_f32` (`max_min`) | 1 si la sonde de démarrage a trouvé −0 < +0, sinon 9 | 1 ou 9 |
| `v_mul_hi_u32` (`mul_hi`) | 2 extensions, `mul i64`, `lshr`, `trunc` | 5 |
| `v_fract_f32` | `Frc`, `fcmp`, `select` | 3 |
| `v_rcp_f32` sur AMD | `fdiv 1.0, x` avec `arcp` (`lower.rs:10933`) | 1 |
| résultats entiers avec saturation (additions saturantes) | non traduits (« integer output modifiers », `write_i`, `lower.rs:6376`) | — |

L'audit initial parlait d'environ 40 opérations pour f16 : c'était avant que `dev` n'intègre la PR larp-amd 833. Avec des opérandes constants, l'essentiel de `bfe` se replie.

Le raccourci « un facteur constant » de la deuxième ligne **ne se déclenchait jamais** avant le commit `c64c644` : la constante arrivait enveloppée dans un `bitcast` (l'abaissement passe un immédiat machine à une opération flottante sous forme d'`i32`), que `float_value` ne reconnaissait pas. Le banc différentiel l'a trouvé ; la correction est prouvée exacte par un test différentiel ([06-laboratoire.md](06-laboratoire.md), 6.3). Gain en temps : non mesuré.

Produit legacy : environ 58 000 des comparaisons et sélections en trop (a) ; 13,55 % des instructions console du dump du titre, 5 117 182 sur 37 775 593 en compte statique (m, `results/06-opcodes.md`). Quel idiome chaque compilateur replie en `v_mul_legacy_f32` (b, annexe B3) : NIR replie le `min(|a|,|b|) == 0 ? 0 : a*b` émis et `(b==0?0:a)*(a==0?0:b)` ; LLPC seulement le second ; LLVM amont depuis le 2026-11-25 seulement `select(x==0 || y==0, +0, x*y)`. Aucune forme n'est repliée par les trois. **Le pilote Windows : aucune** (m) : ni les listings des huit programmes prioritaires sous `base`, `legacy-or`, `legacy-minabs`, `legacy-masked`, `legacy-fast`, ni ceux des programmes synthétiques, ni ceux des sondes 50 à 52, en mode par défaut de RGA comme avec le `amdxc64.dll` installé, ne contiennent `v_mul_legacy_f32`. Le commutateur `LARP_LEGACY_MUL_FORM` (section 3.5) a servi à le mesurer ; la piste « émettre l'idiome que le pilote replie » est close ([09-journal-des-pistes.md](09-journal-des-pistes.md), 9.3). Ce qui reste est de ne plus émettre la garde là où elle est inutile (preuves) ou de l'accepter inexacte (mode gardé) : 3.5 (C) et (D).

Les opcodes voisins, comptés dans le dump (m) : `v_mac_legacy_f32` (VOP2 `0x6`, VOP3 `0x106`) 0 occurrence ; `v_mad_legacy_f32` (VOP3 `0x140`) 22 823 (0,06 %) ; `v_div_fmas_f32` 0. Le constat T3 de l'IR typée ([12-ir-typee.md](12-ir-typee.md)) ne porte donc que sur VOP3 `0x140` dans ce titre.

### 3.2.7 Taille de wave et opérations de wave

- RDNA 2 exécute nativement le wave64 comme deux moitiés wave32 (b, annexe A3). La taille de wave console est dans l'enregistrement du programme (`NativeProgram::wave64`).
- Le DXIL ne déclare `WaveSize` que si le code dépend de la disposition des lanes (lectures entre lanes, masques lus comme nombres, branchements à l'échelle de la wave) ou partage la LDS à l'intérieur d'une seule wave (`lower.rs`, `Lower::new`, `console_lanes` ; `shader.rs:1135-1138`). Tout autre programme tourne à la taille que choisit le pilote. « Compute and vertex shaders usually as Wave32, pixel shaders usually as Wave64 » (b, AMD via l'annexe A3). Un programme de calcul wave64 de la console tourne donc normalement en wave32 sur l'hôte, avec un budget de VGPR par wave doublé (1 024 contre 512 par SIMD).
- Exactitude : les résultats de chaque lane ne dépendent jamais de la taille de wave, sauf si `WaveSize` est déclaré. Déclaré égal à celui de la console, la lane n d'un groupe de calcul est la lane console n (`console_lanes`, `lower.rs:387`). Les lanes de pixel ne correspondent qu'à l'intérieur d'un quad.
- **Exception trouvée depuis** par le banc différentiel : `v_readfirstlane_b32` devient `WaveReadLaneFirst` **sans exigence de taille de wave**, ce qui n'est exact que si la valeur est la même dans toutes les lanes. Contre-exemple : sur des waves hôte de 64 lanes, le thread 32 écrit `0x007fffff` là où la console écrit `0x807fffff`. Conservé comme test ignoré (`a_first_lane_read_on_waves_that_are_not_the_consoles`), non corrigé. Le fuzzer le classe comme zone connue (`known: a first-lane read on host waves that are not the console's`) : 9 679 programmes sur 60 000 ([06-laboratoire.md](06-laboratoire.md), 6.4).
- **Deux cas voisins trouvés par le fuzzer**, distincts du précédent : une lecture de première lane faite avec EXEC vide, là où la lane 0 n'est pas dans le bloc, rendait la valeur d'une autre lane que la console (constat F2, **corrigé** en `dcf852f` : la lecture d'aucune lane est celle de la lane 0, ou bonne pour son seul EXEC, et le traducteur **refuse** les programmes de cette forme qu'il traduisait mal) ; et un scalaire écrit dans une région masquée ou une boucle de wave puis lu hors du masque (constat W1 de l'IR typée, zone connue du fuzzer ; non corrigé, **compté** depuis `cbae156` : `scalar_escapes` par programme, et le verdict de l'analyse d'invariance, [13-flot-par-wave.md](13-flot-par-wave.md), 13.5). Statuts : [09-journal-des-pistes.md](09-journal-des-pistes.md), 9.4.
- **Mesuré sur la carte du propriétaire** (m, `results/03-probes.md`, sonde `wave_layout.hlsl` en 40 variantes) : les waves de l'hôte coïncident avec le modèle linéaire de la console pour les groupes à une dimension (64x1, 96x1, en waves de 32 et de 64, au repos et sous charge, avec et sans branchement) ; pour les groupes à deux dimensions (8x8, 16x16, 8x4) l'hôte range les lanes par blocs 2x2 (le thread 2 a la lane 4). La disposition de la console pour les groupes à deux dimensions n'est pas connue : le contre-exemple dit que l'hôte n'est pas le modèle linéaire, pas qu'il diffère de la console.
- Occupation (b, annexe A3) : W = min(16, ⌊R / arrondi(VGPR)⌋), R = 1 024 par SIMD en wave32 et 512 en wave64. 64 VGPR laissent 16 waves wave32, 256 en laissent 4 (2 en wave64). Le nombre de SGPR ne limite jamais l'occupation sur GFX10 et après.

### 3.2.8 Fast-math et `precise`

- Le seul drapeau émis est `arcp` sur le `fdiv` de `v_rcp_f32` / `v_rcp_f16`, sur hôte AMD (`FMF_ARCP`, `bitcode.rs:165` ; `lower.rs:10933`, `12008`). Il autorise le pilote à utiliser une instruction de réciproque pour `1.0 / x`.
- Aucune autre instruction flottante ne porte de drapeau, et aucune métadonnée `dx.precise` n'existe. Selon les règles de LLVM, une instruction sans drapeau ne peut être ni réassociée, ni contractée en FMA, ni simplifiée sous hypothèse d'absence de NaN, d'infini ou de zéro signé. C'est ce qu'exige l'exactitude : `fmad` est émis là où la console en avait un (`dx.op` 46, `lower.rs:5195`), pas laissé à la contraction. Mais `FMad` n'est pas défini comme fusionné en DXIL, et le pilote du propriétaire ne l'a pas fusionné (m, sondes 3 et 34) : le produit et la somme sont arrondis à part, le dernier bit peut différer de la console, et une instruction console en devient deux. `LARP_FMA_FORM` (3.5 (E)) est le commutateur d'expérience pour chercher une forme que le pilote fusionne.
- Exception, opt-in : le mode `fast` de `LARP_FMA_FORM` émet `fmul` et `fadd` avec tous les drapeaux de calcul rapide.
- Conséquence (b) : le repli NIR de `(b==0?0:a)*(a==0?0:b)` exige que le produit ne préserve pas le signe de zéro, donc il ne s'appliquerait pas à du code sans `nsz` ; la règle `min(|a|,|b|)` n'a pas cette condition (annexe B3).
- La garde legacy, `is_nan_f32` et `fract` sont écrits en arithmétique entière ou avec des seuils inhabituels, pour qu'un pilote qui supposerait le fast-math quand même ne puisse pas les replier (`lower.rs:5330`, `5368`).

## 3.3 Causes classées

Classe de preuve : (a) mesuré par d'autres, (b) déduit des sources de compilateurs, (c) hypothèse.

### (i) Inflation d'instructions

| # | Cause | Preuve | Correction générale |
|---|---|---|---|
| 1 | Garde du produit legacy : 3 à 6 opérations pour 1, sur 9,5 % des instructions console (a) ; 13,55 % du dump du titre (m) | (a) 58 000 comparaisons et sélections ; supprimer toutes les gardes donne −12,7 % d'instructions | Correction prévue d'abord, émettre l'idiome que le compilateur hôte replie : abandonnée, le pilote n'en replie aucun (m). Retirer la garde là où elle est prouvée inutile (`LARP_LEGACY_MUL_PROOFS`, exact) ; sinon l'accepter inexacte là où l'auteur de `lisan-al-gaib` l'a mesurée sans effet visible (`LARP_FAST_LEGACY_MUL=guarded`) |
| 1 bis | Produit-somme fusionné émis en `FMad`, compilé non fusionné : 2 instructions pour 1, sur 14,5 % des instructions console (m) | (m) sondes 3 et 34, comptes d'opcodes | Une forme que le pilote fusionne, si elle existe (`LARP_FMA_FORM`, à trancher sous RGA) |
| 2 | Branchements à l'échelle de la wave pris par lane : gardes devenues sélections, scalaires devenus par lane aux jonctions | (a) sélections ×9,8 ; (b) les phis de jonction sont divergents pour LLVM et NIR | Section 3.4, forme G : garder le branchement de la console comme celui de la wave là où une wave hôte est une wave console. Pas exact sur tout hôte ; un plantage du compilateur AMD est consigné |
| 3 | Échafaudage de descripteur par bloc d'usage : lecture de liste, bornes, handle, décalage | (a) `min` 22 → 19 360, chargements ×2 ; code, 3.2.4 et 3.2.5 | Fabriquer la chaîne une fois au chargement console pour les emplacements de table fixes (forme D) ; retirer les bornes là où un intervalle est prouvé. À mesurer : allonge les durées de vie |
| 4 | Chargements scalaires lus comme vectoriels | (a) 3 → 42 sur RADV, `s_load_dword*` 2 484 → 451 ; (b) sur ACO et LLPC le verrou est la divergence de l'adresse et la marque lecture seule, pas CBV contre SRV | Garder les chaînes d'adresse uniformes : pas de sélection de lane auxiliaire sur une valeur prouvée uniforme, handles uniformes là où c'est prouvé (fait pour la mémoire du titre), puis tester `cbufferLoadLegacy` contre `rawBufferLoad` sous RGA |
| 5 | Chargements scalaires de mémoire du titre : répertoire de pages, losange de faute et handle non uniforme par 4 dwords | code 3.2.1 ; (c) pour le coût dans le pilote | `LARP_SCALAR_MEMORY` pour la marque ; une recherche de page par instruction là où les dwords partagent prouvablement une page |
| 6 | Séquences f16, champs de bits, médiane | (a) PR upstream 3656 : −1,6 ms avec FP16 natif | Opérations natives là où la sonde de démarrage les prouve (déjà dans `dev`) |

### (ii) Pression de registres

| # | Cause | Preuve | Correction générale |
|---|---|---|---|
| 1 | Valeurs de classe scalaire jointes derrière des branchements par lane : phis divergents, chacun un VGPR, leurs entrées scalaires copiées en fin de bloc, leurs usages scalaires relus avec `v_readfirstlane_b32` | (a) 2 719 `v_mov_b32 vN, sM`, 25 352 `v_readfirstlane_b32` depuis 252 VGPR, 543 phis ; (b) `processPHINode`, `lowerVGPR2SGPRCopies` ; le lien est (c) | Moins de telles jonctions : forme G ; ou, là où c'est exact, une sélection uniforme sur la wave |
| 2 | Une seconde sortie (un retour) à l'intérieur des boucles | (a) 256 → 144 VGPR, −1,3 ms (PR 911) | Fait : `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES` |
| 3 | Un handle ou une valeur d'emplacement gardé vivant du premier au dernier usage par `REUSE` / `FIXED` / `hoist_loops`, là où la console recharge | (a) 2 484 chargements console contre 451 ; (c) pour la cause | Testable aujourd'hui sans code : `LARP_SHADER_OPT=0x3b` (sans `REUSE`), `0x3f` (sans `FIXED`) sur `39f0e9aeb156a61c` sous RGA |
| 4 | `select(guard, new, old)` garde vivante l'ancienne valeur de chaque écriture de VGPR gardée | code 3.2.3 ; (c) | La forme G supprime le branchement mais ajoute des sélections : l'échange inverse |
| 5 | Phis `i1` de masques de lanes, chacun une paire de SGPR dans un backend de type LLVM | (c) | aucune proposée |
| 6 | 256 VGPR laissent 4 waves wave32 par SIMD (2 en wave64) là où 64 en laissent 16 | (b) annexe A3 | Découle de 1 à 4. L'occupation ne se convertit pas mécaniquement en temps : mesurer avec RGP |

## 3.4 Direction : préserver la classe scalaire

**L'IR n'a pas besoin d'un nouveau champ.** `Reg` porte déjà la classe console. Il manque un fait dérivé par valeur et un endroit pour le garder. Le plus petit changement est un troisième résultat d'analyse à côté de `Structured` et `Resources`, remis à l'abaissement dans `Parts` :

```
Classes { uniform: HashSet<Value>, split: Vec<bool>, uniform_branch: Vec<bool> }
```

C'est implémenté dans `emit/scalar.rs` (section 3.5). Par valeur, trois états : *uniforme* (prouvée être un seul nombre pour toutes les invocations), *wave* (classe scalaire sur la console, non prouvée), *lane* (classe vectorielle). Seul le premier est sûr à exploiter sans savoir comment l'hôte forme ses waves. Le deuxième est ce que la console savait et que la traduction ne peut pas dire exactement, parce qu'une wave hôte n'est pas forcément une wave console.

**Formes d'émission pour les données uniformes**

| | Forme | Ce que disent les sources publiques | Exact ? |
|---|---|---|---|
| A | Vraies vues de tampon de constantes (`cbufferLoadLegacy`) pour les constantes de table | ACO et LLPC utilisent déjà des chargements scalaires pour un tampon brut en lecture seule à adresse uniforme (b, annexe B4) : aucun gain là. Windows : inconnu (c) | Exact. Coût côté GPU, ci-dessous |
| B | Constantes racine | Uniformes pour toute analyse (b). Déjà utilisées pour les données utilisateur | Exact. La signature racine hôte a 64 dwords et est presque pleine (`lower.rs:4408-4420`) |
| C | Handles à index statique (`createHandleFromBinding`) | L'index est une constante : rien à prouver | Seules les vues racine peuvent en avoir. Les emplacements d'une table sont choisis par l'hôte à chaque liaison |
| D | Fabriquer la chaîne d'emplacement d'un descripteur au chargement console plutôt qu'à chaque usage, ou dans le bloc d'entrée | `LowerReadFirstLane` de LLPC s'arrête aux phis et aux opérandes inter-blocs (b) : une chaîne qui reste dans un bloc est ce qu'il sait remonter | Exact pour un emplacement de table fixe : l'adresse est constante racine plus littéral, la lecture est celle de la liste propre de l'hôte, valide tant que la table est liée. Pas pour des emplacements calculés : la remontée spéculative a provoqué des fautes (`opt.rs:1065-1075`). Allonge les durées de vie (cause de pression 3) |
| E | Phi de constantes → `select` | Une sélection sur une condition divergente est aussi divergente que le phi (b). Elle déplace les copies de deux fins de bloc vers un seul `v_cndmask` | Exact quand les deux valeurs dominent la jonction. Pas un moyen de supprimer des arêtes « mortes » : `live_edges` (`lower.rs:15403`) décide seulement où une valeur *manquante* peut valoir zéro ; `kept` (`6262`) lit des jonctions qu'il ne marque pas comme lues |
| F | Arêtes critiques coupées ou non | Coupées, elles donnent aux backends de type LLVM un bloc pour les copies de phi ; non coupées, les copies vont dans le bloc qui branche. `LARP_JOIN_EDGES` mesuré meilleur (a) | Exact dans les deux cas |
| G | Le branchement à l'échelle de la wave de la console gardé comme celui de la wave : branchement sur `WaveActiveAnyTrue` du bit de la lane, région gardée | `ballot` est `AlwaysUniform` dans LLVM ; un branchement uniforme reste un branchement simple (`SIAnnotateControlFlow.cpp`) et ses jonctions restent uniformes (b) | Exact seulement là où une wave hôte est une wave console : programme de calcul wave64 exécuté avec `WaveSize(64)`, ou wave32 sur un hôte maintenu à 32. Pas les pixel shaders. `structure_wide` / `widen` existent pour d'autres raisons ; sur AMD la forme élargie de `c1eee35dbc50a9ef` a fait planter le compilateur (`lower.rs:9531-9536`) (a). Coûte une sélection par écriture vectorielle dans la région |
| H | La marque non uniforme par preuve, dans les deux sens : retirée là où l'index est prouvé uniforme, posée là où un index non marqué ne l'est pas | D3D12 : un index non marqué doit être une seule valeur pour la wave. `heap_nonuniform_programs` consigne la faute quand ce n'est pas le cas (`lower.rs:2254-2270`) (a) | Exact. La moitié « retirée » est faite pour la mémoire du titre. La moitié « posée » a fait planter le compilateur AMD quand elle était appliquée à tous les index (même commentaire) ; par preuve, elle toucherait peu d'index |
| I | Une lecture de première lane d'une valeur prouvée uniforme est la valeur | Supprime `waveReadLaneFirst` et, dans les pixel shaders, la sélection `isHelperLane` qui la rend divergente (3.2.1) | Exact (chaque lane tient le nombre). Supprime aussi l'ancre toujours uniforme, donc le pilote doit prouver la chaîne lui-même ; `LARP_UNIFORM_LOADS` allait dans l'autre sens et était plus lent. À mesurer |

**Forme A : contraintes D3D12 et code de liaison.** Une CBV doit commencer sur 256 octets (`D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT`), sa taille est un multiple de 256 et elle tient au plus 4 096 lignes de 16 octets, soit 64 Kio. Les constantes console n'exigent qu'un alignement de 16 octets. Dans `crates/larp-gpu/src/draw.rs` :

- `table_constants` (`1472`) renvoie `Constants::InHeap(units)` quand le tas graphique du titre est fourni à la carte : le mot de liste est un offset en unités de 16 octets dans une vue brute de cette mémoire. Pas de copie, pas de descripteur écrit par draw. Ce cas ne peut pas devenir une CBV sans copier chaque vue qui n'est pas sur 256 octets (le compteur de diagnostic `CONSTANTS_OFF_256` les compte).
- `Constants::At(buffer, offset)` est déjà sur 256 octets « with the room a constant buffer view of them had » (`5948-5950`) ; l'hôte y fait une vue brute (`raw_at`). Faire une CBV à la place est un seul appel changé, et le shader devrait savoir quelle sorte de vue l'emplacement contient (un troisième chemin gardé, comme le cas choisi dans le tas en a deux aujourd'hui).
- Les CBV racine sont liées à l'adresse du titre quand elle est sur 256 octets, sinon copiées, et prises sur 64 Kio (`root_view`, `1863-1876` ; `SetGraphicsRootConstantBufferView`, `2039`). Les données utilisateur sont des constantes racine (`SetGraphicsRoot32BitConstants`, `2073`).

Jugement : faisable pour le cas `At` seulement, au prix d'un test de sorte par emplacement dans le shader. Ça ne paie que si le compilateur Windows traite les chargements de CBV autrement que les chargements bruts en lecture seule, ce que les compilateurs ouverts ne font pas. Compiler d'abord les deux formes d'un programme avec RGA.

## 3.5 Ce qui est implémenté, et derrière quel commutateur

Tout ce qui suit est dans `dev` (à `523465e`). « Vérifié ici » signifie : par des tests unitaires ou différentiels sans GPU, par le portail du fuzzer, et par la CI Windows sans carte ; **jamais sur une carte** sauf mention (m).

| Élément | Commutateur (défaut) | Exact ? | Statut de preuve |
|---|---|---|---|
| Garde du produit legacy retirée ou réduite là où elle est prouvée inutile (C) | `LARP_LEGACY_MUL_PROOFS` (`0`) | oui | vérifié ici : règles par le vérificateur, portail du fuzzer sur 20 000 graines (3 001 traductions changées, 0 constat ajouté) ; jamais sur carte |
| Produit legacy gardé seulement derrière division, exp, log, racines (D) | `LARP_FAST_LEGACY_MUL=guarded` (`0`) | **non** : 0 × ∞ ou NaN donne NaN, 0 × un nombre de l'autre signe donne −0, là où l'infini ou le NaN vient d'une lecture ou d'un dépassement | mesuré par l'auteur de `lisan-al-gaib` sur RX 7700 XT (−11,7 % de temps GPU sur ses programmes mesurés, FPS dans le bruit) ; porté (`73121a4`), jamais mesuré ici |
| Forme du produit-somme fusionné (E) | `LARP_FMA_FORM` (`fmad`) | aucune forme n'est exacte sauf si le pilote fusionne | commutateur d'expérience ; `fmad` mesuré non fusionné par le pilote du propriétaire (m, sondes) |
| Élargissement de `39f0e9aeb156a61c` sur AMD | `LARP_AMD_WIDEN` (`default` : ce programme) | même hypothèse que l'élargissement existant ([13](13-flot-par-wave.md), 13.1) | mesuré par l'auteur de `lisan-al-gaib` sur RX 7700 XT : 1,20 → 0,74 ms par image ; porté (`4c382d4`), actif par défaut, absent du build mesuré ici |
| Régions prouvées invariantes prises par toute la wave hôte | `LARP_WAVE_FLOW=proven` (non défini) | oui sous le théorème non démontré de [10](10-invariance-par-partition.md) | vérifié ici (test métamorphique, portail) ; [13](13-flot-par-wave.md) |
| Analyse d'uniformité `emit/scalar.rs` et compteurs `scalar_class` | aucun (analyse seule, sans effet sur le code émis hors `LARP_SCALAR_MEMORY`) | — | tests unitaires ; **une revue adverse indépendante y a trouvé cinq règles non sûres**, corrigées dans `dev` (`524e278` à `23c8e96`) |
| Handles uniformes pour la mémoire du titre à adresse prouvée | `LARP_SCALAR_MEMORY` (`0`) | **non garanti** : exact seulement si l'entrée du répertoire de pages lue ne change pas pendant la liste, ce que l'hôte ne garantit pas encore | tests ; jamais mesuré sur carte ; expérimental, pour mesurer le code du pilote seulement |
| Choix de l'idiome du produit legacy | `LARP_LEGACY_MUL_FORM` (non défini : `minabs`, `or` sur RDNA 4) | `or`, `minabs` : exacts ; `masked`, `fast` : non | formes exactes prouvées par test différentiel ; **aucune repliée par le compilateur Windows** (m) : reste comme commutateur d'expérience, sans candidat au défaut. Sur les huit programmes prioritaires (m, RGA) : `or` et `masked` réduisent le DXIL et augmentent l'ISA ; la forme inexacte `fast` réduit l'ISA de 201 235 à 189 821 instructions, et `results/06-offline.md` note −19 % d'instructions et 20 → 17 VGPR sur `456f02b52910aabc` |
| Produit legacy par une constante : une comparaison | aucun (toujours actif) | exact | prouvé par test différentiel (`c64c644`) |
| Produit legacy en `fmul` simple | `LARP_FAST_LEGACY_MUL=1` (`0`) | non : `0 × inf` et `0 × NaN` donnent NaN au lieu de +0, et un zéro par un nombre de l'autre signe donne −0 | la suppression de toutes les gardes a été mesurée par d'autres : −12,7 % d'instructions, ~−10 % de temps sur les shaders concernés (PR upstream 1511) ; ce commutateur, venu de la PR larp-amd 833, n'a pas été mesuré en tant que tel |
| Sortie de boucle propre et arêtes vides supprimées | `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES` (`1` sous Windows, `0` sous Wine) | `LARP_JOIN_EDGES` exact ; `LARP_LOOP_EXIT` change le comportement d'une lane arrêtée par la limite d'itérations | mesuré par d'autres (PR larp-amd 911) |
| Opérations demi-flottant natives | `LARP_NATIVE_HALF_OPS` (actif sur carte AMD qui déclare `Native16BitShaderOpsSupported` **et dont la sonde de conversion native passe**, depuis `a847872` ; `0`/`1` force) | — | vient de la PR larp-amd 833, dont l'ensemble a été mesuré +17 à +27 % sur RDNA 3/4 par d'autres ; sur RDNA 2, seule la garde legacy à une comparaison de cette PR a été mesurée. Sur la carte du propriétaire la sonde échoue et le build `bd18db8` prenait quand même les opérations natives (m) : corrigé |

Tous ces commutateurs font partie de la clé du cache de shaders : en changer un retraduit tout au premier lancement.

### (A) L'analyse, `crates/larp-shader/src/emit/scalar.rs`

`classes(p, st, res, layout)` prouve quelles valeurs sont un seul nombre pour toutes les invocations d'un draw ou d'un dispatch. Règles, telles que les documente aujourd'hui l'en-tête du module (après les corrections de la revue) :

1. Les dwords de paramètre racine dans les SGPR utilisateur sont uniformes ; aucune autre entrée.
2. Une instruction scalaire sur des lectures uniformes écrit des valeurs uniformes ; pas `s_getreg_b32`, ni les sources spéciales, ni les écritures d'EXEC.
3. Les masques de lanes ne sont jamais uniformes. Un nombre ordinaire en est un là où une instruction vectorielle le prend comme masque (`v_cndmask_b32`, `v_div_fmas_*`, retenue entrante de `v_*_co_ci_u32`) : ce qu'une telle instruction écrit n'est jamais uniforme.
4. Un chargement scalaire est uniforme quand ses registres d'adresse, d'offset et de descripteur le sont et que ses octets ne peuvent pas changer : la table propre du code ; tables de descripteurs et tas ; un tampon via un descripteur ou à l'adresse d'un descripteur racine seulement dans un programme sans écriture de tampon ni atomique. **La mémoire du titre par adresse, jamais** : la traduction la lit à travers le répertoire de pages de l'hôte, dont les entrées changent pendant que des listes qui les lisent s'exécutent.
5. Une instruction vectorielle est uniforme si elle n'est pas gardée, pas inter-lanes, et que ses opérandes le sont (EXEC nommé comme source est le ballot de la wave, jamais uniforme) ; un accumulateur et une écriture partielle lisent aussi l'ancienne valeur. `v_readfirstlane_b32` d'une valeur uniforme est uniforme.
6. Un phi est uniforme si ses arguments le sont, qu'aucune arête de prédécesseur n'est une arête arrière, et que son bloc n'est pas divisé.
7. Un branchement est uniforme si sa condition porte sur des valeurs SCC prouvées uniformes et que la wave ne le prend pas ensemble. Pour tout autre branchement, les blocs atteignables avant ses post-dominateurs et les blocs où ils mènent sont divisés. Tous les blocs sont divisés si un bloc n'atteint aucune fin.
8. Derrière un branchement qu'une forme dépouillée a laissé de côté, rien de ce que la région écrit n'est uniforme et tout bloc atteignable est divisé.
9. Avec une sortie indirecte, rien n'est prouvé (non testé unitairement : aucun programme synthétique qui en a une et qui se structure n'a été trouvé).
10. Les instructions propres au traducteur (substitution des requêtes de rayons) n'écrivent rien d'uniforme.

La preuve est un point fixe par le bas, donc chaque tour est sûr à lui seul. Elle est plus forte que la classe console (elle ne dépend pas de la formation des waves) et prouve donc moins.

**Revue adverse, et ses corrections.** Une revue indépendante de chaque changement non exécutable sur le Mac a trouvé **cinq règles non sûres** dans cette analyse : rien n'était dit des instructions synthétiques du traducteur ; l'ancienne destination d'un accumulateur n'était pas un opérande de la preuve ; un nombre pris comme masque par une instruction vectorielle ; EXEC nommé comme source ; ce que lit un chargement de mémoire du titre. Les cinq sont corrigées dans `dev` (commits `524e278`, `dce546c`, `f969ff4`, `659d2aa`, `23c8e96`), avec un test différentiel d'un chargement de mémoire du titre où les index de tas non marqués sont vérifiés par wave (`8abf21b`). La CI Windows est verte sur `fd855bb`, qui les contient. Cause commune de trois d'entre elles et réponse d'architecture : [12-ir-typee.md](12-ir-typee.md).

`larp_shader::emit::scalar_class(container) -> Option<ScalarClass>` renvoie les compteurs : valeurs scalaires et combien sont prouvées ; jonctions scalaires et combien se trouvent là où des lanes se rejoignent (`scalar_joins_split` : le chiffre « classe scalaire perdue ») ; chargements scalaires, combien sont prouvés, combien passent par un handle de tas ; chargements de mémoire du titre et combien ont une adresse prouvée ; valeurs vectorielles prouvées uniformes ; branchements scalaires et combien sont prouvés ; branchements par lane.

Sur les programmes synthétiques (chacun : constantes racine, un chargement de descripteur de table, une écriture à la fin) :

| Programme | valeurs scalaires / prouvées | jonctions scalaires / divisées | chargements scalaires / prouvés | chargements mémoire / adresse prouvée | branchements |
|---|---|---|---|---|---|
| arithmétique sur constantes racine | 7 / 7 | 0 / 0 | 1 / 1 | 0 | aucun |
| un saut par lane qui écrit un scalaire lu ensuite | 12 / 9 | 1 / 1 | 1 / 1 | 0 | 1 par lane |
| une boucle de comptage scalaire | 10 / 6 | 1 / 0 | 1 / 1 | 0 | 1 scalaire, non prouvé |
| deux chargements chaînés de mémoire du titre, le programme écrit | 8 / 5 | 0 / 0 | 3 / 1 | 2 / 1 | aucun |
| la même chose sans l'écriture | 8 / 8 | 0 / 0 | 3 / 3 | 2 / 2 | aucun |

Ces chiffres ont été obtenus avant les corrections de la revue et **n'ont pas été recalculés**. Les deux dernières lignes ne tiennent plus telles quelles : depuis la correction de la règle 4, ce qu'un chargement de mémoire du titre lit n'est jamais prouvé uniforme (seule son adresse peut l'être).

### (B) `LARP_SCALAR_MEMORY`, désactivé par défaut

Un chargement scalaire de mémoire du titre par adresse (`memory_smem`) dont tous les registres d'adresse et d'offset sont prouvés uniformes est lu via un handle de tas de vues sans la marque non uniforme (`one_address`, `lower.rs:4924` ; `memory` prend le drapeau). Rien d'autre ne change : mêmes appels `dx.op` dans le même ordre, mêmes chargements.

- **Correction de ce document : ce n'est pas exact en l'état de l'hôte.** La première version disait l'index du handle, `USER_MEMORY_BASE + directory[page(address)]`, fonction de tables hôte qui ne changent pas pendant un draw. C'est faux : l'hôte remplit et vide les entrées du répertoire pendant que des listes qui les lisent s'exécutent (`larp-gpu` `memory.rs`, `fill`, `empty` ; une page fautive d'une image précédente reçoit son numéro de copie quand la liste suivante qui la nomme est enregistrée). Deux lanes d'une même wave peuvent alors lire 0 et n : un index non marqué qui n'est pas une seule valeur pour la wave, ce que D3D12 laisse indéfini. Le commutateur ne deviendra exact que lorsque l'hôte garantira qu'aucune entrée lue par une liste ne change entre sa soumission et sa fin sur la carte (`e4822ee`, commentaire de `emit/mod.rs` ; `docs/environment-variables.md` le dit « Experimental » depuis `fd855bb`). Il reste inactif, pour mesurer le code du pilote seulement.
- Pourquoi celui-là : parmi les causes de 3.3, c'est le seul endroit où le traducteur dit lui-même au pilote qu'un accès scalaire console est par lane. Portée étroite : les programmes qui parcourent la mémoire du titre par adresse (parcours de structures de lancer de rayons et assimilés).
- Effet attendu dans le pilote (c, à mesurer) : une lecture de descripteur uniforme et un seul chargement au lieu d'une boucle d'accès par lane ; moins de `v_readfirstlane_b32` et de comparaisons dans ces programmes.
- Enregistré dans `larp_shader::SWITCHES`, dans les valeurs hôte du cache de shaders (`shader_cache.rs`) et dans `docs/environment-variables.md`.

**Tests, au moment de l'implémentation.** `cargo test -p larp-shader` : 37 avant (35 unitaires, 2 de décodage), 51 après (49, 2). Les 14 nouveaux : 11 sur les règles, et

- le premier de deux chargements chaînés perd la marque avec le commutateur actif, le second (adresse lue dans une mémoire que le programme écrit) la garde, et la séquence `dx.op` enregistrée est identique ;
- une adresse tirée de l'identifiant de thread de la première lane, et une autre jointe derrière un saut par lane, gardent la marque et donnent des octets identiques avec et sans le commutateur ;
- commutateur inactif, les conteneurs de quatre programmes ont les empreintes BLAKE3 prises avec l'abaissement de `c974ca8` ; actif, les trois sans chargement mémoire donnent les mêmes octets.

La vérification de types Windows (`cargo check -p larp --tests --target x86_64-pc-windows-msvc`, compilateurs C factices) passe sans avertissement dans les fichiers touchés.

**Non vérifié.** Rien n'a tourné sur un GPU, ni à travers un compilateur de pilote ou le validateur DXIL (`dxil.dll` est réservé à Windows ; les tests le sautent). Les tests GPU Windows de `larp-shader` et `larp-gpu` n'ont pas tourné sur le Mac (la CI Windows les ignore aussi, faute de carte : [06-laboratoire.md](06-laboratoire.md), 6.5). Les empreintes ont été prises sous macOS ; elles dépendent de `LARP_LOOP_EXIT` actif par défaut, ce qui est vrai sous Windows et pas sous Wine. L'analyse n'a été exercée que sur des programmes de calcul synthétiques, jamais sur un programme du titre. Modifier du code non-test de `larp-shader` change la clé du cache de shaders : tout est retraduit au premier lancement.

### (C) `LARP_LEGACY_MUL_PROOFS` : la garde retirée là où elle est prouvée inutile

Inactif par défaut (`00cfe32`). Une analyse de faits sur les valeurs flottantes du module émis (`crates/larp-shader/src/emit/bitcode/proofs.rs` : un intervalle, NaN possible ou non, signe du zéro, dénormaux lus comme des zéros ; le domaine suit les PR larpcity/larp 1511 et 1967, les règles sont de ce projet) dit, pour chaque facteur d'un produit legacy, s'il peut être nul, négatif ou infini. Selon ce qu'elle prouve :

- deux facteurs jamais nuls : aucun test ;
- un facteur jamais nul : seul le test de l'autre reste (une comparaison) ;
- deux facteurs finis de bit de signe nul : aucun test ;
- un facteur fini de bit de signe nul par un facteur de bit de signe nul : seul le test du premier reste ;
- un facteur positif, fini et jamais nul par un facteur de bit de signe nul : aucun test.

Sont prouvés : les constantes, les entiers convertis en flottants, les valeurs absolues, les saturations, les maxima et minima, les valeurs arrondies, les sommes et produits sans drapeau de ces valeurs, les sélections et les jonctions. Une lecture, une entrée, un produit-somme fusionné, une racine ou une valeur qui fait le tour d'une boucle ne prouvent rien et gardent leurs tests (`docs/environment-variables.md`). Exact sous une condition nommée : l'hôte lit un dénormal de la même façon dans une comparaison et dans un produit.

Preuves, toutes **vérifiées ici**, aucune sur une carte :

- Le vérificateur de règles de l'IR typée (`crates/larp-shader/vir/rules.rs`, exhaustif sur 20 valeurs par opérande puis 20 000 tuples aléatoires : un test, pas une démonstration) ne réfute aucune des cinq règles ci-dessus, et réfute par un contre-exemple les règles voisines tentantes (« des facteurs finis de tout signe n'ont besoin d'aucun test », « des facteurs de bit de signe nul n'ont besoin d'aucun test, infinis ou non », « un facteur jamais nul ne laisse aucun test », et deux autres). Le fichier en contient cinq ; le rapport d'ingénierie en comptait trois.
- Le générateur du fuzzer commence une graine sur cinq par des produits legacy de facteurs connus (`f76f184`). Portail sur 20 000 graines : **3 001 traductions changées, 0 constat ajouté** (rapport d'ingénierie).
- Sur les fixtures du banc différentiel (20 gardes) : les preuves seules en retirent 6 et en réduisent 4 ; le mode gardé (D) en retire 18 ; les deux ensemble, 18 (rapport d'ingénierie).

Effet sur le titre : **inconnu**. L'ingénieur estime, sans mesure, que la garde tombe ou se réduit sur 3 à 10 % des produits réels, parce que la plupart des facteurs viennent de lectures (hypothèse). Stratégie du laboratoire : `legacy-proofs` ; mesure prévue : [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md), étapes 3 et 4.

### (D) `LARP_FAST_LEGACY_MUL=guarded` : le mode gardé, inexact

Porté du fork `missionaryj/lisan-al-gaib` (commit `829deddac`, GPL-3.0, orienté RDNA 3) en `73121a4`, crédité. La garde n'est gardée que là où un facteur vient directement d'une division, d'une exponentielle, d'un logarithme, d'une racine carrée ou d'une racine carrée inverse ; partout ailleurs le produit est le produit simple. Avec `LARP_LEGACY_MUL_PROOFS`, les preuves passent d'abord et le mode gardé prend les tests qu'elles laissent (stratégie `legacy-proofs-guarded`).

**Inexact dans deux classes nommées**, là où l'infini ou le NaN vient d'une lecture ou d'un dépassement : un zéro par un infini ou un NaN donne NaN au lieu de +0 ; un zéro par un nombre de l'autre signe donne −0. Le vérificateur de règles le confirme à sa façon : le produit simple de facteurs finis est le produit legacy au signe du zéro près ; sans la condition « finis », la règle est réfutée.

Mesuré par l'auteur de `lisan-al-gaib` sur sa RX 7700 XT : −11,7 % de temps GPU sur les programmes qu'il a mesurés, FPS dans le bruit. Jamais mesuré ici. **Pas un défaut** : opt-in, et à juger d'abord à l'image (taches noires ou blanches, blocs de NaN), [15](15-campagne-cache-chaud.md), étape 3.

### (E) `LARP_FMA_FORM` : la forme du produit-somme fusionné

Commutateur d'expérience (`23aef63`), dans la clé du cache. La console fusionne `v_fma_f32` et `v_fmac_f32` (un seul arrondi) ; ils font 14,5 % des instructions console du dump (m).

| Valeur | Émis | Exact ? |
|---|---|---|
| `fmad` (défaut, non défini) | `dx.op` `FMad`, que le pilote fusionne ou non | seulement si le pilote fusionne ; le pilote du propriétaire ne l'a pas fait dans les sondes 3 et 34 (m) |
| `fast` | `fmul` et `fadd` avec tous les drapeaux de calcul rapide | non : la fusion est le choix du pilote, et infinis, NaN et signe du zéro sont ceux de l'hôte |
| `split` | `fmul` et `fadd` sans drapeau, jamais fusionnés | non : c'est la référence du résultat non fusionné |

Le LLVM 3.7 du DXIL n'a pas de drapeau pour la seule contraction. Le vérificateur de règles réfute « un produit-somme fusionné est un produit puis une somme », même sur des nombres finis. Question à trancher sous RGA, avant toute mesure en jeu : une des formes donne-t-elle `v_fma_f32` ou `v_fmac_f32` dans les listings ([15](15-campagne-cache-chaud.md), étape 4) ?

### (F) Constats du fuzzer : corrigés

| Constat | Correction | Effet |
|---|---|---|
| F1 : un branchement conditionnel vers l'instruction suivante laissait un phi sans valeur d'un prédécesseur | `9eec75a` : ce n'est pas un branchement | — |
| F2 : une lecture de première lane avec EXEC vide rendait la valeur d'une autre lane que la console | `dcf852f` : la lecture d'aucune lane est celle de la lane 0, ou bonne pour son seul EXEC ; **le traducteur refuse** les programmes de cette forme qu'il traduisait mal | 34 programmes refusés sur 20 000 du fuzzer ; effet sur les 19 040 programmes traduisibles du titre **non mesuré** |
| F3 : une valeur sans traduction devenait 0 là où une écriture partielle garde le reste du registre | `54886a9` : la partie gardée est lue ou, si elle n'a pas de forme, le programme est refusé | — |
| W1 : un scalaire écrit sous un masque et lu hors de lui | non corrigé ; compté (`cbae156`, `scalar_escapes` par programme dans `dxil.json`) | présence dans le titre : à compter ([15](15-campagne-cache-chaud.md), étape 4) |

Sur 60 000 graines, les désaccords du fuzzer passent de 9 à 0 (rapport d'ingénierie). Un programme refusé n'est pas dessiné par la couche (sauf remplacement) : la campagne suivante liste donc les programmes que `base` refuse à `523465e` et que le build `bd18db8` traduisait, avec leur temps de carte.

## 3.6 Étapes suivantes, dans l'ordre

1. **Mesurer avant de construire davantage** : la seconde campagne, [15-campagne-cache-chaud.md](15-campagne-cache-chaud.md). Hors jeu : stratégies `legacy-proofs`, `legacy-guarded`, `legacy-proofs-guarded`, `fma-fast`, `fma-split`, `amd-widen-off`, `wave-flow-proven` sous RGA, pondérées par le temps de la carte ; les programmes que les corrections F2 et F3 refusent. En jeu : `LARP_AMD_WIDEN=off` contre le défaut, `LARP_LEGACY_MUL_PROOFS=1`, `LARP_FAST_LEGACY_MUL=guarded`, puis `LARP_WAVE_FLOW=proven` si RGA compile tout. Les questions de la première campagne restées ouvertes (`LARP_SHADER_OPT=0x3b` et `0x3f` sur `39f0e9aeb156a61c` : les 256 VGPR persistent dans toutes les variantes essayées, et sans `FIXED` l'ISA passe de 138 769 à 261 774 instructions, m) restent à lire avec le constat de pression 3.
2. **Produit-somme** : si une forme fusionne sous le compilateur installé, la mesurer en jeu ; sinon, la question est close pour ce pilote et l'inexactitude du dernier bit est consignée.
3. **Étape 1 de la migration de l'IR typée** (miroir vérifié, sans effet sur les traductions : [12-ir-typee.md](12-ir-typee.md), 12.5).
4. **Pixel shaders : forme I**, derrière un commutateur : une lecture de première lane d'une valeur prouvée uniforme, sans l'opération de wave ni la sélection de lane auxiliaire. Elle vise les 3 → 42 chargements vectoriels mesurés et elle est exacte ; RADV peut compter les chargements sans carte Windows.
5. **Forme H, la moitié « posée », puis forme D pour les emplacements de table fixes.** Utiliser la preuve pour trouver les handles non marqués dont l'index n'est pas prouvé (la classe de bug derrière l'issue 13), et seulement ensuite déplacer les chaînes d'emplacement au site de chargement console, en mesurant les VGPR à chaque fois.
6. **Corriger ou encadrer `v_readfirstlane_b32`** (3.2.7) sur des waves qui ne sont pas celles de la console, et W1 : sur les groupes à une dimension, la sonde dit que la wave hôte est la wave console (m) ; [13-flot-par-wave.md](13-flot-par-wave.md), 13.5, propose l'élargissement avec `WaveSize` déclaré pour ces cas.

## 3.7 L'IR typée

Une preuve de concept, en tests seulement, décrit chaque instruction une fois dans une table typée dont dérivent les ensembles lus et écrits, la preuve de classe, un second interpréteur console, un vérificateur de règles de réécriture et un abaissement partiel. Elle a trouvé plusieurs écarts entre l'abaissement livré, l'interpréteur de référence et les sources publiques (N1, N2, `v_div_fmas_f32`, les opcodes VOP2 `0x06` / VOP3 `0x140`, `FMad` pour `v_fma_f32`, le débordement de `s_add_i32`, W1). Résumé et statuts : [12-ir-typee.md](12-ir-typee.md) ; annexe technique : [vir-design.md](vir-design.md).
