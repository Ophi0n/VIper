# 4. Architectures alternatives

Ce document passe en revue les autres manières de faire tourner les shaders de la console sur la carte, avec pour chacune un verdict, un coût estimé et l'expérience qui trancherait. Les faits techniques et leurs sources (URL, extraits, versions de code lues) sont dans l'annexe [research-architectures.md](research-architectures.md), partie B (et partie E pour le DXIL d'origine) ; ce document n'en reprend que ce qui fonde le verdict.

Conventions :

- Les coûts sont des **estimations** en personnes-semaines (ps), pas des mesures.
- Étiquettes de l'annexe : **[V]** vérifié dans une source primaire, **[S]** source secondaire, **[M]** de mémoire, non vérifié, **[NV]** non vérifiable publiquement ou non trouvé, **[C]** mesure ou note d'un projet communautaire, non reproduite ici.
- Rien n'a été exécuté sur du matériel AMD ni compilé avec un compilateur AMD dans le cadre de ce projet.

## 4.1 Synthèse

| | Alternative | Verdict | Coût estimé | Expérience qui décide |
|---|---|---|---|---|
| B1 | Backend Vulkan sous Windows avec le pilote AMD | faisable, non justifié sans expérience | 16 à 30 ps | 5 shaders lourds via `dxil-spirv`, `rga -s vulkan` contre `rga -s dx12` (une journée) |
| B2 | RADV/ACO comme instrument de mesure hors ligne en CI | faisable, meilleur rapport valeur/coût de la liste | 1 à 2 ps (chaîne RADV) ; 0,5 à 1 ps (essai RGA hors ligne) | faire tourner la chaîne de bout en bout une fois |
| B3 | Émettre l'idiome du produit legacy que le compilateur hôte replie | faisable partout ; gain certain sur RADV, inconnu sous Windows | 0,5 ps | compiler les formes avec `rga -s dx12 -c gfx1031` et chercher `v_mul_legacy_f32` (une heure) |
| B4 | Lectures de tampons en lecture seule à adresse uniforme (CBV) | faisable, gain inconnu sous Windows | 1 à 2 ps | RGA : `cbufferLoadLegacy` contre `rawBufferLoad` à adresse constante, compter `s_buffer_load_dword` et `s_load_dword` |
| B5 | Passe-plat RDNA 2 → RDNA 2 (donner le code machine console au pilote) | Windows : non ; Linux : faisable en principe, très cher | 25 à 50 ps, Linux seulement | aucune expérience bon marché ; dépend d'un backend Vulkan (B1) |
| B6 | Super-optimisation hors ligne (choix de variante par temps mesuré) | faisable ; gain borné par la qualité des variantes | 3 à 6 ps | d'abord avoir des variantes qui gagnent (B3, `LARP_SCALAR_MEMORY`, etc.) |
| B7 | Spécialisation par famille de GPU | faisable | 1 à 2 ps, puis coût récurrent de validation | découle de B3 |
| E | Recibler le DXIL d'origine | **résultat négatif pour ce titre**, à confirmer par le recensement | — | `cargo run --release -p viper-census -- <dossier>` |
| W | Backend fidèle aux waves (la structure par wave de la console gardée là où c'est exact) | preuve de concept exacte sur programmes synthétiques, interprètes seulement ; gain : hypothèse | non estimé | RGA sur les deux formes émises (outil d'écriture manquant) ; sonde `wave_layout.hlsl` pour le niveau matériel |

## 4.2 B1. Backend Vulkan sous Windows avec le pilote AMD

- **Idée.** Remplacer D3D12 par Vulkan dans `larp-gpu` et traduire le DXIL en SPIR-V, dans l'espoir que le compilateur du pilote Vulkan Windows d'AMD produise un meilleur code.
- **Ce qu'on sait.** Le README d'AMDVLK dit que le pilote Vulkan fermé utilise un autre compilateur de pipelines que LLPC [V]. Lequel, et s'il est partagé avec le pilote D3D12 : [NV]. AMDVLK est abandonné, LLPC et le fork LLVM d'AMD sont archivés depuis le 2025-04-29 [V]. `amdllpc` permet de mesurer LLPC hors ligne (non construit ici).
- **Coût.** Réécrire `larp-gpu` (D3D12 → Vulkan) et ajouter DXIL → SPIR-V : 16 à 30 ps (estimé).
- **Verdict.** Faisable techniquement ; bénéfice inconnu tant qu'on ne sait pas ce que produit le compilateur Vulkan fermé.
- **Expérience préalable, une journée, sur la carte du propriétaire.** Convertir 5 shaders lourds avec `dxil-spirv`, puis comparer `rga -s vulkan` (pilote réel) et `rga -s dx12` sur instructions, VGPR et débordement. Si Vulkan n'est pas nettement meilleur, abandonner.

## 4.3 B2. RADV/ACO comme instrument de mesure hors ligne

- **Idée.** Compiler les traductions avec le pilote Vulkan libre RADV et son compilateur ACO, sans carte, pour obtenir des statistiques (instructions, VGPR, débordement, waves par SIMD, latence estimée) dans la CI.
- **Chaîne**, vérifiée maillon par maillon dans les sources, **jamais exécutée de bout en bout** : `dxil-spirv` → `fossilize-synth` → `fossilize-replay --enable-pipeline-stats` → RADV sur le pilote noyau factice `libamdgpu_noop_drm_shim.so` avec `AMDGPU_GPU_ID=navi21` (Mesa ≥ 26.0 ; `navi22`, la puce de la RX 6700 XT, n'est pas dans la liste, mais `navi21` a le même jeu d'instructions) → `RADV_DEBUG=shaderstats`. La CI de Mesa a une tâche qui fait exactement cela (`radv-fossils`, actuellement désactivée) [V].
- **Limites.** Ça mesure ACO, pas le compilateur Windows ; l'audit note déjà que `LARP_UNIFORM_LOADS` est plus lent sous Windows, donc les deux divergent. La disposition des descripteurs produite par `dxil-spirv` en ligne de commande n'est pas celle de D3D12. C'est un garde-fou de régression (écarts d'instructions, de VGPR, de débordement, de MaxWaves), pas un prédicteur absolu.
- **Compléments côté Windows**, pour avoir le vrai compilateur en CI : `rga -s dx12 --offline -c gfx1031 --cs-blob …` sur un runner Windows ([NV] sans GPU), ou le plugin de compilation Advanced Shader Delivery d'AMD (annexe A4).
- **Coût.** 1 à 2 ps pour la chaîne RADV ; 0,5 à 1 ps pour l'essai RGA hors ligne (estimé).
- **Verdict.** Faisable, Linux en CI, meilleur rapport valeur/coût de la liste. Non commencé.

## 4.4 B3. Le produit « legacy » : qui le reconnaît

- **Idée.** Le compilateur console émet `v_mul_legacy_f32` (0 × x = 0) ; le traducteur l'émule par une garde de 3 à 6 opérations. Si le compilateur hôte reconnaît la garde et la replie en une instruction, l'inflation disparaît pour 9,5 % des instructions console, en restant exact.
- **Ce qu'on sait** [V] : NIR (RADV) replie `min(|a|,|b|)==0 ? 0 : a*b` et `(b==0?0:a)*(a==0?0:b)` (cette dernière seulement sans exigence de signe de zéro) ; LLPC seulement la seconde ; LLVM amont depuis le 2026-11-25 seulement `select(a==0 || b==0, +0, a*b)`. Le pilote Windows D3D12 : [NV].

| Forme émise | NIR/RADV | LLPC | LLVM amont ≥ 2026-11-25 |
|---|---|---|---|
| `minabs` : `select(fcmp oeq(fmin(fabs a, fabs b), 0), 0, a*b)` (défaut hors RDNA 4) | oui attendu (règle min-abs) | non | non |
| `or` : `select(or(fcmp oeq a,0 ; fcmp oeq b,0), 0, a*b)` (RDNA 4, forme d'origine) | non | non | oui |
| `masked` : `(b==0 ? 0 : a) * (a==0 ? 0 : b)` (forme DXVK) | oui | oui | non |

- Aucune forme ne couvre les trois compilateurs : le choix doit dépendre de l'hôte, ce que `host_is_rdna4()` fait déjà pour une autre raison.
- **Implémenté** : `LARP_LEGACY_MUL_FORM` (`or`, `minabs`, `masked`, `fast`) et les stratégies `legacy-or`, `legacy-minabs`, `legacy-masked`, `legacy-fast` de `viper-lab`. Les formes `or` et `minabs` sont prouvées exactes par test différentiel ; `masked` (signe d'un produit nul) et `fast` (`0 × inf`, `0 × NaN`) ne le sont pas.
- **Indice complémentaire** (section 4.8.7) : dans un shader publié par Microsoft, un `fmul fast` ordinaire devient `v_mul_legacy_f32`. La plupart des produits legacy sont donc vraisemblablement des multiplications ordinaires dans la source (hypothèse, n = 2 shaders).
- **Coût.** 0,5 ps (estimé). **Verdict.** Faisable partout ; gain certain sur RADV, inconnu sous Windows jusqu'au test.
- **Expérience d'une heure.** Compiler les formes avec `rga -s dx12 -c gfx1031` (et `--amdxc` pointant sur le pilote installé) et chercher `v_mul_legacy_f32` dans l'ISA. Enjeu : jusqu'à −12,7 % d'instructions sur les shaders de calcul (mesuré par d'autres pour la suppression complète), en restant exact. Protocole : [07-protocole-de-mesure.md](07-protocole-de-mesure.md), étape 6.

## 4.5 B4. Lectures de tampons en lecture seule à adresse uniforme

- **Idée.** Faire lire les constantes de table comme de vraies vues de tampon de constantes (CBV), en espérant des chargements scalaires.
- **Ce qu'on sait** [V] : sur ACO, une lecture UBO uniforme est toujours scalaire, une lecture SSBO uniforme l'est si le tampon est marqué non inscriptible ; LLPC a une règle équivalente ; `dxil-spirv` transforme une SRV `ByteAddressBuffer` en SSBO en lecture seule. **Le verrou commun est l'analyse de divergence, pas le type de liaison** : l'adresse doit être prouvée uniforme. Le pilote Windows : [NV] ; seul indice, la mesure de `LARP_UNIFORM_LOADS`, plus lent sur RX 6950 XT.
- **Conséquence.** Lier les constantes en vraies CBV ne changerait rien sur RADV. Sous Windows, c'est une expérience RGA. Les contraintes D3D12 (alignement de 256 octets, 64 Kio au plus) et le seul cas faisable (`Constants::At`) sont détaillés dans [03-traducteur.md](03-traducteur.md), forme A.
- **Coût.** 1 à 2 ps (estimé). **Verdict.** Faisable, gain inconnu sous Windows.
- **Expérience.** RGA sur un pixel shader compilé des deux façons : `cbufferLoadLegacy` contre `rawBufferLoad` à adresse constante ; compter `s_buffer_load_dword` et `s_load_dword`.

## 4.6 B5. Passe-plat RDNA 2 → RDNA 2

- **Idée.** La console et la carte ont la même architecture : donner directement au pilote le code machine de la console. C'est la seule architecture où l'inflation de code vaut 1,0 par construction.
- **Windows : aucune interface publique.** `CachedPSO` / `ID3D12PipelineLibrary` exigent un blob produit par le même pilote sur la même machine (format non documenté) ; le cache de pipelines Vulkan exige des données issues de `vkGetPipelineCacheData` ; Advanced Shader Delivery est la seule voie officielle de code précompilé, mais le code sort du compilateur AMD et la livraison est réservée à l'application Xbox [V]. **Forger un blob n'est pas praticable** : format fermé qui change à chaque pilote, ABI interne d'AMD à reproduire, cassure à chaque mise à jour sans autre diagnostic qu'un écran noir ou une perte de périphérique ; le CLUF d'AMD interdit la rétro-conception « except as allowed by applicable law » [S] ; fournir une entrée que l'API interdit sort du contrat de l'API.
- **Linux : un fork de Mesa peut en principe accepter du code GFX10 brut**, puisque RADV fabrique lui-même binaires et état des registres. À réconcilier : disposition des registres utilisateur, tables de descripteurs et leurs adresses, espace d'adresses GPU (le code console lit des pointeurs sans bornes), état de pipeline (`SPI_PS_INPUT_CNTL`, `DB_SHADER_CONTROL`, exports par MRT, NGG, tessellation), identité stricte des jeux d'instructions ([NV]), et surtout le reste de la couche, qui parle D3D12 : il faut d'abord un backend Vulkan (B1) ou une extension privée traversant Wine.
- **Coût.** 25 à 50 ps (estimé), Linux seulement, fork à maintenir. **Verdict.** Windows : non. Linux : faisable en principe, très cher.

## 4.7 B6 et B7. Super-optimisation hors ligne, spécialisation par famille de GPU

**B6.** Choisir automatiquement, programme par programme, la variante de traduction la plus rapide au temps GPU mesuré.

- Aucun précédent trouvé dans une couche de traduction [NV]. Recherche [S] : Crawford et O'Boyle (IEEE 2018) rapportent jusqu'à 45 % de gain d'optimisations hors ligne sur un shader GFXBench, avec des effets qui « vary drastically depending on which GPU is used » ; la compilation itérative donnerait 4 à 13 % sur des shaders complexes.
- Il faudrait : (1) des variantes par programme derrière des drapeaux (forme de la garde legacy, chargements groupés, sortie de boucle, f16 natif) ; (2) une scène rejouable de façon déterministe ; (3) le temps par programme (`LARP_CARD_TIMES` existe), en alternance A/B, médianes, le bruit étant d'environ 3 FPS (mesuré par d'autres) ; (4) une table (hachage du programme, famille de GPU, version du pilote) → variante, invalidée quand le pilote change ; (5) un filtre statique préalable (RGA ou RADV : rejeter toute variante qui augmente VGPR ou débordement).
- Coût 3 à 6 ps (estimé). Verdict : faisable ; le gain est borné par la qualité des variantes, pas par le mécanisme.

**B7.** Émettre des formes différentes selon la famille de GPU.

- Précédents [V] : vkd3d-proton (dizaines de tests sur le vendeur et le pilote, bizarreries par shader) ; DXVK (`d3d9.floatEmulation = Strict` seulement là où le pilote sait replier le motif, exactement le cas de B3) ; Mesa (réglages par application). La couche fait déjà une sonde de démarrage pour le f16 natif et pour `FMin`/`FMax` avec zéro signé.
- Pièges : matrice de test multipliée ; un pilote mis à jour change le meilleur choix en silence (branche de pilote séparée pour RDNA 1/2 depuis fin 2025 [S]) ; clé de cache à étendre ; divergences de rendu difficiles à reproduire. Préférer des sondes de capacité à des tables de modèles.
- Coût 1 à 2 ps de plomberie (estimé), puis coût récurrent de validation. Verdict : faisable.

## 4.8 Résultat négatif documenté : recibler le DXIL d'origine

Branche `viper/original-dxil`, intégrée à `dev`. Écrit sur un Mac : ni Windows, ni carte AMD, ni fichier du jeu. Aucune affirmation ci-dessous ne décrit ce que contiennent les conteneurs du titre ; là où un nombre sur le titre apparaît, c'est une mesure communautaire, étiquetée comme telle, que `viper-census` existe pour confirmer ou réfuter sur les fichiers du propriétaire. Étiquettes : **[code]** lu dans ce dépôt (`fichier:ligne` à `dev` `c974ca8`), **[C]** mesure communautaire non reproduite (sources dans l'annexe, section E), **[H]** hypothèse, **[T]** testé ici sur des conteneurs synthétiques ou PC publics.

### 4.8.1 L'idée, et pourquoi elle était prometteuse

Un conteneur de shader console est un conteneur DXBC dont la partie `DXIL` contient le code machine GFX10 et, à côté, le bitcode LLVM donné au compilateur console (`crates/larp-shader/src/lib.rs:1-7`, `src/native.rs:66` : « 0x07 program header + bitcode (or a stub when stripped) ») [code]. Aujourd'hui la couche décompile le code machine en DXIL instruction par instruction, et le pilote AMD le recompile ; le résultat exécute 1,7 à 2,7 fois les instructions de la console (mesuré par d'autres, [01-etat-des-lieux.md](01-etat-des-lieux.md)). Donner au pilote le bitcode d'origine lui rendrait ce que la forme décompilée a perdu : valeurs scalaires contre valeurs par lane, vrais tampons de constantes et tables de descripteurs, multiplications simples, flottants 16 bits natifs. C'était, sur le papier, la piste au plus fort potentiel.

### 4.8.2 Ce qui l'a tuée

1. **Le bitcode est rapporté absent.** [C] Notes de Leonida sur le corpus de ce titre : les **26 503** conteneurs ont tous les parties `SFI0;ISG1;OSG1;PSV0;HASH;DXIL;PRIV` et une table `XDAT` des sortes `0x07` (un en-tête de programme avec le marqueur `NOBC`, 28 octets), `0x0d` (le code machine compressé) et `0x12` ; pas de `STAT`, `RTS0`, `RDAT` ni `ILDN`. Les seuls conteneurs avec bitcode recensés sont **52** shaders de calcul de `XboxBvhBuilder.dll` (le constructeur de BVH de Microsoft), que cette couche n'exécute pas. C'est conforme à la recette de compilation que Microsoft publie pour la livraison (`__XBOX_STRIP_DXIL=1`, `-Qstrip_reflect`).
2. **Là où le bitcode existe, ce n'est pas du DXIL PC.** [C] Triplet cible `dxil-ms-xb2`, métadonnée nommée `xbox.compiler.options`, intrinsèques console sous forme d'appels de fonctions `@xbox.*` hors de `dx.op`. Le triplet et la métadonnée se réécrivent mécaniquement ; les appels `@xbox.*` d'intrinsèques mémoire, de wave et matérielles n'ont pas d'équivalent DXIL.
3. **Le dépôt est cohérent avec (1), indirectement** : `larp shader-info` ne compte un conteneur « with LLVM bitcode » que si `DxilProgram::parse` réussit, ce qui exige le nombre magique LLVM (`src/dxil.rs:105-107`), et le traducteur ne lit jamais le bitcode [code].

**Verdict : no-go pour les shaders propres du titre**, sauf si le recensement des fichiers du propriétaire dit autre chose.

### 4.8.3 La commande qui confirme

Sur un dossier `LARP_SHADER_SAVE` ou tout dossier de fichiers dépaquetés :

```
cargo run --release -p viper-census -- <dossier>
```

La deuxième ligne imprimée est la réponse, suivie de la même chose par étage et par taille de code machine :

```
original DXIL: bitcode N / NOBC N / other stub N / absent N (x% of K KiB of machine code with bitcode)
  compute       bitcode N / NOBC N / ...
```

**Règle de décision.** No-go si la part d'octets de code machine avec bitcode est inférieure à 10 % au total, ou si les programmes `39f0e9aeb156a61c`, `7a071f906f98311b` et `6697dff15287e544` ne sont pas parmi ceux qui ont du bitcode (`--list` imprime une ligne par conteneur ; un dump nomme les fichiers par hachage de programme). Si [C] tient, la ligne se lit `bitcode 0 / NOBC 26503` et la question est close. Ne passer à la section 4.8.8 que si les programmes de calcul lourds ont du bitcode et que le recensement les classe en grande partie « tels quels » ou « après réécriture ».

**Ce qui la ferait revivre.** (a) Le recensement trouve du bitcode quand même (autre build du titre, paquet de débogage ou de pré-version). (b) Un autre titre : les échantillons du kit et les titres compilés sans `__XBOX_STRIP_DXIL` le gardent [C], et la section 4.8.8 s'applique. (c) Rien d'autre : les PDB qui contiennent le bitcode des shaders dépouillés ne sont pas livrés.

### 4.8.4 Ce qu'elle a quand même produit

- **L'outil `viper-census`** (section 4.8.6 et [06-laboratoire.md](06-laboratoire.md)), réutilisable pour décrire n'importe quel corpus de conteneurs.
- **L'indice sur le produit legacy** (section 4.8.7), qui a motivé `LARP_LEGACY_MUL_FORM`.
- **La réponse à la question « les métadonnées survivantes aident-elles la traduction ? »** : non pour la génération de code (section 4.8.9).

### 4.8.5 Ce qui existe aujourd'hui dans le dépôt

**Conteneurs et bitcode**

- `Container::parse` (`crates/larp-shader/src/dxbc.rs:74-121`) : en-tête, table des parties, bornes ; l'empreinte est lue, pas vérifiée.
- `DxilProgram::parse` (`src/dxil.rs:86-119`) : version du programme (sorte, modèle de shader), taille, nombre magique `DXIL`, version DXIL, offset et taille du bitcode ; `prefix` et `trailer` sont ce qu'une partie console ajoute autour du bitcode (`xbox_extras`, `:126-131`). Échoue sans nombre magique LLVM, donc un programme dépouillé n'a pas de `DxilProgram`.
- `native_programs` (`src/native.rs:416-437`) : la table `XDAT` à +0x18, entrées de 12 octets (sorte, offset dans la partie, taille) ; seule la sorte `0x0d` est lue (flux zlib `XBCH` de `FSSM`, `:439-455`, `:510-602`). Par programme : étage, taille de wave (`:598`), nombre de VGPR, disposition racine (`RootParam`, `:377`) et table des ressources utilisées (`UsedResource`, `:402` : classe, type racine, offset de table, premier registre, pas, taille de descripteur ; pas d'espace de registres).
- Il n'y avait aucun lecteur de bitcode LLVM dans le dépôt : `emit/bitcode.rs` ne fait qu'en écrire (enregistrements non abrégés, `:1-6`, `write` en `:1061`). `apps/viper-census/src/bitstream.rs` et `module.rs` sont nouveaux.
- `apps/larp/src/shader.rs` (`larp shader-info`) : compte les parties DXIL, les programmes lisibles, `XDAT` et `xbop` (`:159-175`) ; le code natif est décodé « independent of the bitcode: titles may strip it » (`:111`).

**Finalisation des conteneurs émis**

- Parties dans l'ordre `SFI0, ISG1, OSG1, [PSG1,] PSV0, HASH, DXIL` (`emit/shader.rs:1251-1258`) ; `HASH` vaut 20 octets nuls ; en-tête de programme SM 6.6, DXIL 1.6, offset de bitcode 16 (`:1180-1187`) ; `PSV0` est l'information d'exécution version 2 avec des enregistrements de ressource de 24 octets (`emit/container.rs:166-303`).
- L'empreinte du conteneur est le MD5 modifié de DXBC des octets à partir de l'offset 20 (`emit/container.rs:310-368`, public sous `emit::container_digest`, `emit/mod.rs:296-301`). C'est tout le « signage » : le validateur de `dxil.dll` n'est chargé que par les outils hors ligne et les tests (`emit/validator.rs:1-6`) ; à l'exécution, `HostShader::dxil` est donné à D3D12 tel quel (`crates/larp-gpu/src/pipeline/host.rs:758-766`). Aucun usage de l'empreinte de contournement ni de modèles de shader expérimentaux.
- Les shaders de remplacement sont compilés à la construction par `dxc` (`apps/larp/build.rs`) et chargés par `larp-gpu/src/shader_replace.rs`, qui recalcule l'empreinte et refuse un fichier avec `RTS0` (`:441`).

**Signatures racine hôte**

- La signature racine du titre est une description de disposition PC ; la sérialisation passe par le `d3d12.dll` de l'hôte sans les drapeaux console, et le blob est stocké mais rien ne le lit (`larp-gpu/src/root.rs:1-6`, `:164-169`). Les appels `Set*RootSignature` du titre sont un état ignoré.
- La signature racine hôte est celle de la couche, par pipeline (`larp-gpu/src/pipeline/host.rs:1-6`, construite en `:618-750`, sérialisée en `:1250-1295`) : par étage, un bloc de constantes racine `b0, space 0` pour les dwords de données utilisateur, des vues racine dans l'espace 1 à l'index de paramètre racine du titre, des samplers statiques pour les samplers immédiats, et les drapeaux `CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED`. Son contenu vient de la traduction (`HostShader`, `emit/mod.rs:305-363`), qui le tire des tables du code machine, pas de la signature racine du titre.

**Tables de descripteurs**

- Le titre lie une table par adresse (`larp-gpu/src/draw.rs:2441`) ; le dword de données utilisateur d'une table est son offset en octets dans le tas lié, et une table hors des tas liés est journalisée et lue comme 0 (`draw.rs:2699-2710`).
- Le code traduit charge un descripteur de vue comme le code machine, à une adresse en octets ; l'hôte donne à chaque étage, en mémoire de travail, une liste d'emplacements de vue hôte par table (un dword par emplacement console de 32 octets) lue via la SRV brute `t252` (`emit/shader.rs:78-97`, `larp-gpu/src/draw.rs:4958-4966`, `emit/lower.rs:10232`). Les vues de constantes des tables ne sont pas des descripteurs : le dword de liste dit où se trouvent les octets (`emit/lower.rs:9693-9709`).
- Le tas de vues hôte contient les emplacements du titre dans l'ordre du titre, puis un emplacement nul, des emplacements simples et des vues préparées (`larp-gpu/src/descriptor/host.rs:1-9`) ; tailles de 32 octets par vue et 16 par sampler (`larp-gpu/src/descriptor.rs:1-7`).
- `larp-gpu/src/tablefill.rs:1-26` : un vidage alloue une table « in the context's transient page », la remplit entièrement et la lie dans le même appel ; les tables persistantes ne sont écrites que via `CopyDescriptorsSimple`. L'en-tête ne donne aucune raison de ne pas utiliser de vraies tables D3D12 et ne dit pas qu'une table se trouve hors de tout tas ; `draw.rs:2699-2710` traite ce cas comme une anomalie. La raison structurelle visible dans le code est le code machine lui-même : il lit les descripteurs par adresse en octets, ce qu'une table liée par registres ne peut pas servir.

**Corrections du code traduit, et si le DXIL d'origine en aurait besoin**

| Correction | Où | Propriété de | DXIL d'origine |
|---|---|---|---|
| Gardes du produit legacy | `emit/lower.rs:5406` | code machine (`v_mul_legacy_f32`) | inutile |
| Conversion f16 par étapes entières | `emit/lower.rs:5206` | code machine (arrondi MODE, moitiés empaquetées) | inutile |
| Lectures de lanes, divisions de wave, limites de boucle, mise à l'échelle des groupes mesh | `emit/lower.rs`, `emit/mod.rs:1286-1300` | code machine | inutile |
| Exports de couleur bruts 32 bits | `native.rs:173-189` | code machine | inutile |
| Jumeaux de vue demi et entier/d16 | `emit/mod.rs:327-339`, `emit/shader.rs:40-47` | code machine lisant 16 bits via n'importe quelle vue | inutile |
| Listes d'emplacements hôte par adresse (`SLOT_TABLES`) | `emit/shader.rs:78-97` | code machine chargeant des descripteurs par adresse | remplacé par de vraies tables (4.8.8) |
| Mémoire par adresse (`SLOT_MEMORY`, `USER_VIEW_ADDRESS`) | `emit/shader.rs:156-190` | code machine utilisant des pointeurs bruts | inutile, sauf si le bitcode appelle des intrinsèques mémoire `@xbox.*` |
| Substitution des requêtes de rayons | `emit/sites.rs:1-8` | code machine (parcours en ligne de la structure console) | inutile si le bitcode a des opérations `RayQuery` ; les structures hôte restent |
| Pas par emplacement de tas (`SLOT_STRIDES`) | `emit/shader.rs:23-35` | modèle de ressources (le pas est dans le descripteur, pas dans le code) | inutile dans le shader ; l'hôte fait des vues structurées au pas du titre |
| Bornes d'index de tas | `emit/shader.rs:708-760`, `emit/lower.rs:10232` | taille du tas hôte et fautes du pilote | toujours nécessaire et impossible à insérer : risque ouvert |
| Début de vue brute hors 16 octets (`SLOT_SHIFTS`, `USER_VIEW_BIAS`) | `emit/shader.rs:49-65`, `:191-199` | modèle de ressources | toujours nécessaire sans correctif de shader : vues à offset en octets (`larp-gpu/src/byteviews.rs:1-22`, `ID3D12Device15`) pour les vues du tas ; vues racine non résolues |
| Constantes de table lues en brut (`CONSTANTS_IN_HEAP`) | `emit/shader.rs:99-110` | modèle de ressources (une CBV est une adresse dans la mémoire du titre) | exige de vraies CBV : taille multiple de 256 octets, placement : risque ouvert |
| Sorte et format de vue choisis selon la lecture du code | `emit/mod.rs:58-67`, `emit/lower.rs:8808-8838` | les deux | l'hôte doit faire chaque vue telle que le titre l'a décrite |
| Jumeaux de profondeur | `larp-gpu/src/resource.rs:338-345` | modèle de ressources (profondeur avec accès non ordonné) | toujours nécessaire, côté hôte seulement |
| Comparaison des plages écrites et copie retour | `larp-gpu/src/host.rs:3283`, `shadow.rs:1-11` | modèle de ressources (mémoire du titre) | toujours nécessaire, côté hôte seulement |
| Variante à masque d'échantillons par quad | `emit/mod.rs:430-436`, `emit/shader.rs:206-213` | état de liste de commandes console | exige un correctif de shader : ces pipelines restent traduits |
| Shader de géométrie pour listes de rectangles | `emit/rect.rs:1-28` | topologie console | toujours nécessaire ; construit à partir des seules signatures, fonctionne sans changement |

### 4.8.6 L'outil de recensement

`apps/viper-census` dépend de `larp-shader` et de la bibliothèque standard, et n'ajoute rien à `larp-shader` : la clé du cache de shaders (`larp_shader::SOURCES`) ne change pas.

```
cargo run --release -p viper-census -- [--list] [--detail] <fichier ou dossier>...
```

Il trouve chaque conteneur `DXBC` à n'importe quel offset de chaque fichier (comme `larp shader-info` pour les conteneurs bruts ; les enregistrements empaquetés SGD5 ne sont pas dépaquetés : utiliser un dump `LARP_SHADER_SAVE`). Par conteneur (`--detail`) :

- **Ce qui se trouve là où serait le bitcode** (`src/console.rs`) : `bitcode` quand la plage de l'en-tête de programme, ou l'en-tête à l'intérieur d'un bloc `XDAT` de sorte 7, commence par le nombre magique LLVM ; `NOBC` quand le marqueur se trouve n'importe où dans la partie hors du code machine empaqueté (son offset est imprimé) ; `other stub` sinon, avec taille et 8 premiers octets ; `absent` quand il n'y a pas de tels octets ou pas de partie `DXIL`. La disposition réelle du talon est inconnue ici : l'outil est écrit pour que la première exécution la montre.
- **Code machine** : étage, octets, taille de wave, VGPR, disposition racine et table des ressources utilisées (depuis `native_programs`).
- **Parties survivantes** : drapeaux `SFI0` par nom ; information d'exécution `PSV0` (données d'étage, plage de lanes de wave, groupe de threads, nom d'entrée), liaisons de ressources (type, espace, plage de registres, sorte, drapeaux) et éléments de signature ; lignes `ISG1`/`OSG1`/`PSG1` ; `RTS0` s'il existe ; `PRIV`, `HASH`, `ILDN` en taille, premiers octets et chaînes imprimables ; chaque entrée `XDAT` avec ses premiers octets, et les chaînes de la sorte `0x0a` (options du compilateur).
- **Là où le bitcode existe** (`src/bitstream.rs`, `module.rs`, `dxil.rs`, `ops.rs`) : triplet, modèle de shader, versions DXIL et du validateur, drapeaux d'entrée, `dx.resources` (classe, registre, espace, plage, sorte, taille de cbuffer, type d'élément, pas), chaque opcode `dx.op` appelé avec son compte, comparé à la table publique de 345 opcodes (`DxilConstants.h` et `DxilOperations.cpp` de DirectXShaderCompiler, DXIL 1.10, lus le 2026-12-09), et toute fonction appelée qui n'est pas un `dx.op` (`@xbox.*`).

Le résumé de corpus donne les comptes par étage et par taille de code machine, les listes de parties et de sortes `XDAT` (directement comparables avec [C]), les formes de `PSV0`, combien de liaisons `PSV0` la table des ressources du code machine nomme aussi, et pour les programmes avec bitcode : (a) que le PC pourrait prendre tels quels, (b) après réécritures nommées (`retarget-triple`, `strip-named-metadata`, `strip-entry-tags`, `clear-shader-flags`, `raise-dxil-version`, `rebuild-psv0`, `rebuild-signatures`), (c) non, avec chaque raison et son nombre d'appels (`calls @xbox.X`, un opcode qui n'est pas un opcode PC, un opcode appelé via une autre classe que celle du PC).

Validation [T] : 29 tests unitaires (flux de bits avec chaque encodage d'abréviation, `BLOCKINFO`, troncatures ; numérotation des valeurs d'un module ; classification ; reconnaissance du talon ; un bloc `XBCH`/`FSSM` synthétique passé par le vrai `native_programs` ; les conteneurs `quad_mask_ps` et `rect_list_gs` du traducteur relus avec les comptes d'opcodes exacts). Exécuté à la main, non commis : 381 conteneurs compilés par le vrai `dxc` (validateurs 1.6 à 1.10, tous les étages, tirés des suites de tests de vkd3d-proton et de dxil-spirv) lus sans une seule erreur de lecture, 349 « tels quels », 32 bibliothèques sans `PSV0` ; leurs liaisons `PSV0` concordent avec `dx.resources`. **Il n'a jamais lu un conteneur console.**

### 4.8.7 Ce que le DXIL d'origine apprend même sans être utilisé

[V] Dans un en-tête publié par Microsoft (`Xbox-GDK-Samples`, `imgui_impl_dx12_xs_ps.h`), le DXIL contient `%14 = fmul fast float %10, %5` (quatre fois) et le code console correspondant est `v_mul_legacy_f32 v2, v11, v6` (quatre fois). Le compilateur console choisit donc `v_mul_legacy_f32` pour un `fmul fast` ordinaire. Dans le shader de sommets du même échantillon, `fmul fast` + `fadd fast` deviennent `v_fma_f32`/`v_fmac_f32`.

Conséquence (hypothèse, n = 2 shaders d'un seul échantillon : indice fort, pas preuve générale) : les 9,5 % de produits legacy du code console sont vraisemblablement, pour la plupart, des multiplications ordinaires dans la source. Émettre un `fmul` simple reste dans la sémantique du DXIL d'origine (`fast` autorise à supposer ni NaN ni infini), mais pas dans celle de la console pour 0 × ∞ ou 0 × NaN. Des titres en dépendent sans le savoir : [C] OpenScarlett note qu'un échantillon devient noir « with IEEE rsqrt … so console shaders must clamp rsqrt ». La variante inexacte déjà mesurée (−12,7 % d'instructions, ~−10 % de temps) est donc défendable programme par programme, pas globalement. C'est ce qui a motivé la forme `fast` de `LARP_LEGACY_MUL_FORM`.

Corpus public de paires DXIL ↔ GFX10 : les en-têtes `*_xs_*.h` de `microsoft/Xbox-GDK-Samples` et les `.xs.h` de `NauEngine/NauEnginePublic` contiennent le DXIL et le désassemblage console du même shader. C'est une base légitime pour apprendre les idiomes du compilateur console.

### 4.8.8 Esquisse du backend hybride, si du bitcode était trouvé

Par programme : DXIL d'origine quand le verdict du recensement est (a) ou (b), traduction sinon ; le choix se fait par hachage de programme et se désactive programme par programme, comme les remplacements.

**Côté shader.** Réemballage : un conteneur avec les parties PC de la source et une partie `DXIL` réduite à l'en-tête de 24 octets (offset de bitcode 16) et au bitcode, empreinte recalculée. Non construit : le recadrage l'a écarté avant qu'il soit écrit. Les réécritures de la classe (b) exigent un écrivain de bitcode pour des modules arbitraires, ce que `emit/bitcode.rs` n'est pas.

**Côté hôte (`larp-gpu`, conception seulement).** Un second chemin de liaison qui lie la forme de signature racine du titre :

- constantes racine et vues racine telles que le titre les a posées (les vues racine exigent une réponse à la question des 16 octets, section 4.8.5) ;
- tables de descripteurs comme vraies tables hôte. Une table dans le tas visible par les shaders du titre correspond à la même plage du tas hôte, qui garde déjà l'ordre du titre. Une table transitoire remplie par vidage exige que ses vues hôte préparées soient copiées dans une plage contiguë d'emplacements hôte dynamiques à chaque remplissage : `CopyDescriptors` à environ 20 à 40 ns par descripteur (estimé, non mesuré), soit environ 0,6 à 1,3 µs pour 32 descripteurs par draw, contre un thread principal déjà à 2,5 à 3 µs par draw ; et les sources doivent être dans un tas visible du CPU seulement, ce que les vues préparées (aujourd'hui dans le tas visible par les shaders, `descriptor/host.rs:1-9`) ne sont pas ;
- samplers et samplers statiques depuis le blob de signature racine du titre, que `root.rs:164-169` garde déjà ;
- vues de constantes comme vraies CBV, vues structurées au pas du titre, vues typées aux formats du titre.

**Première expérience, avant tout le reste** (exige du bitcode, donc aujourd'hui seulement les 52 shaders BVH [C] ou un échantillon du kit) : extraire le bitcode, l'emballer en conteneur PC, le compiler pour `gfx1031` avec Radeon GPU Analyzer et comparer avec le listing console du même programme :

```
larp shader-info --disasm <hash>.compute.cdxil > console.txt
rga -s dx12 -c gfx1031 --cs-blob <rewrapped>.dxil --rs-bin <root signature> --isa pc.txt
```

Comparer nombre d'instructions, VGPR, SGPR, octets de débordement et nombre de `v_readfirstlane`, comme à l'étape 5 de [07-protocole-de-mesure.md](07-protocole-de-mesure.md) (les options de `rga` sont celles de l'audit ; les vérifier avec `rga -s dx12 -h`). La signature racine doit être celle du titre (non exportée aujourd'hui : `LARP_ROOT_DUMP` écrit celle de l'hôte, `emit/host.rs:231-237`) ou toute signature qui couvre les liaisons que le recensement liste.

**Étapes.** 0 : recensement (fait, en attente des fichiers du propriétaire). 1 : l'expérience ci-dessus sur trois programmes lourds ; arrêter sauf si les nombres d'instructions arrivent à moins de 1,2 fois ceux de la console. 2 : réemballage et miroir de signature racine pour les programmes de calcul sans table (vues racine et constantes seulement). 3 : tables, CBV. 4 : étages graphiques.

### 4.8.9 Traduction guidée par les métadonnées

Question : pour un programme dépouillé, les parties survivantes disent-elles au traducteur quelque chose qu'il ne retrouve pas déjà ? Chaque ligne est confrontée à ce que lit aujourd'hui `crates/larp-shader`.

| Fait | Où il survit | Déjà connu par | Nouveau |
|---|---|---|---|
| Étage | info `PSV0`, en-tête de programme | emplacement `FSSM` (`native.rs:83-92`) | non |
| Taille de wave | plage de lanes `PSV0` (une borne) | drapeaux de l'enregistrement (`native.rs:598`), exacts | non |
| Taille de groupe de threads | info `PSV0` à partir de 48 octets | données d'étage de calcul (`native.rs:585-592`) ; pour le mesh, `PSV0` est déjà utilisé (`emit/mod.rs:1288-1300`) | non |
| Sortie de profondeur, exécution par échantillon | données d'étage `PSV0` | `DB_SHADER_CONTROL`, `SPI_PS_INPUT_ADDR` (`native.rs:659-662`) | non |
| Test de profondeur anticipé | drapeaux d'entrée : partis avec le bitcode | `DB_SHADER_CONTROL` | pas dans `PSV0` |
| Lignes de signature, masques, valeurs système | `ISG1`/`OSG1`/`PSG1` | déjà utilisés (`emit/mod.rs:1241-1242`, `:1399`) | non |
| Modes d'interpolation | éléments `PSV0` | déjà utilisés (`emit/mod.rs:1243-1258`, `:1347`) | non |
| Éléments de signature 16 bits | type de composante et précision minimale `ISG1`, `PSV0` | drapeaux `fp16` et d'empaquetage par entrée et sortie des données d'étage (`native.rs:626-631`, `:687-688`), exacts | non |
| Classe de ressource et premier registre | liaisons `PSV0` | `UsedResource.kind`, `.lower_bound` (`native.rs:402-414`), utilisés en `emit/lower.rs:8608`, `:8833`, `:9452` | non |
| Espace de registres, fin de plage | liaisons `PSV0` | absents des tables machine | oui, inutilisé : le code adresse les tables par paramètre racine et offset, jamais par registre |
| Tampon brut, structuré ou typé ; dimension de texture | type `PSV0`, et sorte avec les enregistrements de 24 octets | l'instruction d'accès (`emit/lower.rs:8808-8838`), par usage | sorte déclarée par liaison au lieu de par usage |
| Pas structuré | absent de `PSV0` | `UsedResource.stride` pour les entrées de table ; `SLOT_STRIDES` pour les vues indexées dans le tas (`emit/shader.rs:23-35`) | non |
| Taille et disposition des tampons de constantes | partis (`dx.resources`, `STAT`) | les lectures que fait le code (`HostShader::constant_reads`, `emit/mod.rs:347-353`) | non |
| Type d'élément (float, unorm, 16 bits) | parti | le format de chaque instruction d'accès | non |
| Ressources indexées dans le tas (SM 6.6) | pas des liaisons : seulement le drapeau `SFI0` | types racine `ResourceHeap`/`SamplerHeap` (`native.rs:346-359`) | non |
| Valeurs uniformes (par wave) | nulle part | registres scalaires contre vectoriels dans le code | non |
| Types 16 bits natifs, précision minimale, opérations de wave, entiers 64 bits | drapeaux `SFI0` | les instructions elles-mêmes | non |
| Nom d'entrée | info `PSV0` à partir de 52 octets | rien | oui : un nom pour les journaux et le travail de remplacement |
| `PRIV`, `xbop` | présents [C] ; contenu inconnu | — | inconnu : le recensement imprime leurs premiers octets et chaînes |

**Réponse.** `PSV0`, `SFI0`, `ISG1` et `OSG1` n'apportent rien dont le traducteur ait besoin pour générer le code. Tout ce qu'ils disent du programme est soit déjà lu d'eux (signatures, interpolation, nombre de threads mesh), soit connu plus exactement par l'enregistrement du code machine (taille de wave, empaquetage 16 bits, classe et registre de ressource, sortie de profondeur). Les faits qui changeraient le code généré (dispositions des tampons de constantes, types d'éléments, pas, ce qui est uniforme) étaient dans le bitcode et dans `STAT`, qui ont disparu. Le recensement mesure le seul recoupement vérifiable sur de vrais fichiers : combien de liaisons `PSV0` la table des ressources utilisées nomme aussi.

Ce qui reste, classé par bénéfice attendu ; tout **[H]**, rien n'exige `PSV0` :

1. **Tampons de constantes de table comme vraies CBV.** Le traducteur sait qu'une entrée de table est une vue de constantes (`UsedResource.kind == Cbv`) et la lit avec `rawBufferLoad` sur une SRV brute (`emit/lower.rs:9693-9790`), là où une CBV racine reçoit déjà `cbufferLoadLegacy` (`emit/lower.rs:8685-8702`). L'audit attribue les chargements scalaires devenus par lane (3 à 42 chargements vectoriels sur un pixel shader type) au pilote qui ne prouve pas ces lectures uniformes. Un `cbufferLoadLegacy` via un handle de CBV est uniforme par construction. Coût : l'hôte doit faire une CBV par vue de constantes de table (granularité de taille de 256 octets, mémoire du titre lue en place), un changement de `larp-gpu`. Mesurer d'abord avec RGA sur un pixel shader compilé des deux façons (c'est la forme A de [03-traducteur.md](03-traducteur.md) et B4 ci-dessus).
2. **Sorte déclarée pour les liaisons choisies à l'exécution.** Là où le code choisit un descripteur par flot de contrôle ou par lane (`Source::Phi`, `Lanes`, `LanePhi`, `resource.rs:75-97`), la sorte `PSV0` des liaisons dans la plage pourrait remplacer la supposition par usage. Bénéfice inconnu ; le recensement montre si des enregistrements de 24 octets (avec sortes) existent dans le corpus.
3. **Noms d'entrée dans les journaux et `shaders/replace`.** Aucune vitesse, moins de temps pour trouver quel programme est derrière un hachage.
4. **Espace de registres et fin de plage.** Permettrait à l'hôte de vérifier les liaisons d'un remplacement contre la déclaration du titre (`shader_replace.rs:465-513` vérifie aujourd'hui contre la signature racine hôte). Aucune vitesse.

Absents de cette liste parce que ce sont des propriétés du code machine, pas des métadonnées : produit legacy, bornes, pression de registres.

### 4.8.10 Risques ouverts si l'idée revivait

1. **DXIL propre à la console.** Les appels `@xbox.*` et les opcodes inconnus bloquent un programme d'emblée ; la proportion est inconnue tant qu'on n'a pas trouvé de bitcode. [C] Le seul bitcode connu pour ce titre est celui du constructeur de BVH, le code le plus riche en tels intrinsèques.
2. **Comportement que seul le code machine a.** Un titre peut dépendre de ce que le compilateur console a fait de son DXIL : `0 × x = 0` venu de `v_mul_legacy_f32`, racines carrées inverses bornées, traitement des NaN, arrondi f16. Le même DXIL à travers le compilateur PC ne le reproduit pas forcément.
3. **Même DXIL, même code ?** Que le compilateur du pilote PC produise un code proche de celui de la console à partir du même bitcode est une hypothèse. [C] La note de Microsoft de 2026 selon laquelle un compilateur console basé sur ACO bat le « legacy backend » de 8 à 20 % montre que les compilateurs diffèrent nettement sur ce matériel.
4. **Validation et empreinte.** Un conteneur réemballé doit porter l'empreinte DXBC (calculable, `emit::container_digest`) ; la couche de débogage et `dxil.dll` le valideraient selon les règles PC, qu'un module à triplet ou métadonnées console ne passe pas. Version de validateur supérieure à celle de l'hôte : comportement inconnu.
5. **Modèle de shader et version de signature racine.** Un programme compilé pour un modèle que le pilote n'a pas, ou qui s'appuie sur des drapeaux de signature racine console (abandonnés en `root.rs:28`), n'a pas d'autre repli que la traduction.
6. **Pas de correctif de shader.** Bornes, masques de quad, décalages et biais de vue sont insérés dans le code traduit aujourd'hui ; le bitcode d'origine exigerait un réécrivain de bitcode ou une solution côté hôte pour chacun (tableau de 4.8.5).

### 4.8.11 Non vérifié

- Tout ce qui concerne les fichiers du titre : comptes de bitcode ou de `NOBC`, disposition du talon, listes de parties, tailles d'enregistrement `PSV0`, contenu de `PRIV` et des options du compilateur. Le recensement les rapporte ; il n'a jamais lu un conteneur console.
- Les offsets des entrées `XDAT` sont pris relativement à la partie, comme le fait `native.rs` ; une note communautaire les dit relatifs à l'en-tête `XDAT` pour d'autres versions du compilateur. La recherche de `NOBC` n'en dépend pas ; la recherche du bloc de sorte 7, si.
- Les tables `PSV0` après les éléments de signature ne sont pas lues ; les tailles d'info `PSV0` au-delà de 52 octets ne sont lues que pour leurs 52 premiers octets.
- Aucun D3D12, aucun pilote, aucun `dxc`, aucun RGA n'a tourné. Le coût de copie par descripteur, le bénéfice des CBV et tout élément marqué [H] sont des estimations.
- Les mesures communautaires [C] n'ont pas été reproduites.

## 4.9 W. Backend fidèle aux waves

Preuve de concept de la branche `viper/vir` (intégrée à `dev` en `0fe51a6`), en tests seulement ; analyse de fond dans [10-invariance-par-partition.md](10-invariance-par-partition.md), détail technique dans [vir-design.md](vir-design.md), section 3. **Programmes synthétiques, interprètes seulement : ni GPU, ni compilateur de pilote, ni RGA.**

### 4.9.1 L'idée

Le code console est un programme par wave : un registre scalaire tient une valeur par wave, une région masquée est entrée par la wave dès qu'une lane y est active, une boucle de wave tourne tant qu'une lane reste. L'abaissement actuel le réexprime par invocation (`structure.rs` : un test d'un masque à l'échelle de la wave devient un branchement sur le bit de la lane). Chaque scalaire joint derrière un tel branchement devient un phi par lane : c'est la cause de pression 1 et la cause d'inflation 2 de [03-traducteur.md](03-traducteur.md), 3.3, et la forme G de 3.4 en était la première esquisse.

- **Backend par lane** : le repli universel, ce que fait l'abaissement d'aujourd'hui.
- **Backend fidèle aux waves** : garde la structure console. Une région masquée est un branchement uniforme sur `WaveActiveAnyTrue` du bit de la lane ; les instructions scalaires y sont émises sans garde ; une écriture vectorielle y est une sélection sur le bit de la lane ; une boucle de wave est une boucle uniforme sur « une lane encore active », avec un drapeau actif par lane.

Le choix se fait par programme, selon un **prédicat d'éligibilité** (P1 à P7 de [vir-design.md](vir-design.md), 3.3 : aucune information ne passe d'une lane à ce qu'une autre stocke), et par hôte, selon un profil de capacités (largeur de wave, opérations de wave incluant les lanes auxiliaires en modèle de shader 6.7, verdict de la sonde de disposition des waves, plantages connus du compilateur).

### 4.9.2 Ce que la preuve de concept montre (vérifié ici)

Test `a_wave_faithful_emission_is_exact_where_grouping_does_not_matter`. Une région masquée et une boucle de wave, chacune écrivant un registre scalaire. Côté console : `difftest/console.rs` (wave32, deux waves de 32). Côté hôte : l'interpréteur DXIL sous **dix partitions** (waves de 64, 32, 16, 7 et 1 lanes, invocations dans l'ordre et mélangées), dont un dispatch où une wave console n'a aucune lane active.

| Programme | Prédicat | Forme par lane | Forme fidèle aux waves |
|---|---|---|---|
| scalaires lus seulement dans leur région | éligible | exacte dans les 10 partitions | exacte dans les 10 partitions |
| scalaire lu après la région masquée | refusé (P5) | fausse dans les 10 | exacte seulement sur des waves de 32 dans l'ordre (celles de la console) |
| scalaire lu après la boucle de wave | refusé (P5) | fausse dans les 10 | exacte seulement sur des waves de 32 dans l'ordre |

Sur le programme éligible : 2 jonctions scalaires dans les deux formes, **0 sur 2 uniformes par construction dans la forme par lane, 2 sur 2 dans la forme fidèle aux waves** ; 4 jonctions vectorielles dans les deux ; **52 instructions par lane contre 60** fidèle aux waves (les sélections, deux `waveAnyTrue`, un phi de drapeau actif).

Les deux programmes dépendants du regroupement sont ceux du constat W1 : la traduction livrée n'exige aucune taille de wave et ne stocke pas ce que stocke la console ([12-ir-typee.md](12-ir-typee.md), 12.3).

### 4.9.3 Limites de l'argument d'exactitude

1. « Compilé depuis une source qui ne regarde pas la wave » est une hypothèse, pas un fait du code : des titres utilisent des intrinsèques de wave. Le prédicat ne repose pas sur elle.
2. Le backend par lane repose sur la même hypothèse et ne dit rien quand elle tombe (W1).
3. Lanes auxiliaires : les opérations de wave du DXIL les excluent sauf l'attribut du modèle de shader 6.7 ; EXEC console les inclut. Les pixel shaders restent par lane sans cet attribut.
4. Les opérations de wave doivent s'évaluer là où toute la wave hôte est réunie ; l'émission le garantit (seuls des branchements uniformes les entourent), un hôte qui scinderait une wave en cours de programme le casserait (variante `DIVERGE` de la sonde).
5. La limite d'itérations du traducteur compte par lane ; une boucle de wave compte la lane la plus longue.
6. Un chargement scalaire dans une région est fait par toutes les lanes de la wave hôte, à une adresse uniforme pour la wave.

Implémenté du prédicat : P5 et la partie « première lane » de P4 (`lower::grouping_free`), pour les seuls programmes de la preuve de concept ; les autres conditions ne peuvent pas être violées dans leur forme.

### 4.9.4 Contre-indice, et ce qui déciderait

La PR amont 1001 enveloppait des chargements prouvés uniformes dans `WaveReadLaneFirst` et a mesuré plus d'instructions sur RDNA 2 avec le compilateur Windows d'AMD (533 k → 588 k sur 20 programmes ; mesuré par d'autres). Elle ne teste pas cette conception : elle ajoutait une lecture de lane par valeur et laissait chaque branchement aussi variable qu'avant. Celle-ci n'ajoute aucune opération par valeur, une `WaveActiveAnyTrue` par région, et change quels branchements et jonctions sont uniformes. Elle coûte en revanche une sélection par écriture vectorielle dans une région, et un plantage du compilateur AMD est consigné pour une forme voisine (`c1eee35dbc50a9ef`, forme élargie). **Hypothèse** tant que rien n'a été compilé.

Expériences qui décident, dans l'ordre :

1. Radeon GPU Analyzer (`gfx1031`) sur les deux formes émises des mêmes programmes synthétiques, puis de programmes réels : VGPR, SGPR, `v_readfirstlane_b32`, octets de débordement, instructions. Les conteneurs existent depuis `bd18db8` (`VIR_EMIT_DUMP`, 12 conteneurs) et `viper-probe run-dxil` les lance aussi sur la carte contre les écritures attendues ; rien de cela n'a encore tourné sur une carte ([11-campagne-de-mesure.md](11-campagne-de-mesure.md), étape 4b).
2. La sonde `crates/larp-shader/vir/probes/wave_layout.hlsl` sur la RX 6700 XT : si une wave hôte de calcul déclarée `[WaveSize(64)]` est exactement une wave console, le niveau 3 de [10-invariance-par-partition.md](10-invariance-par-partition.md) (émission par wave de tout programme de calcul, sans condition d'invariance) devient disponible sur cette carte. `viper-probe wave-layout` l'exécute ; il n'a encore tourné que sur WARP, en CI, ce qui ne dit rien des waves de RDNA 2.
3. La question ouverte 3 de [10-invariance-par-partition.md](10-invariance-par-partition.md) : le compilateur AMD Windows fait-il d'un saut sur `WaveActiveAnyTrue` un saut scalaire ? Lisible dans le listing RGA de l'expérience 1.

**Verdict.** Piste ouverte, la plus directement liée à la cause principale de la pression de registres ; exactitude vérifiée seulement sur trois programmes synthétiques, par les interprètes ; aucun gain mesuré ni estimé. Coût : non estimé (étapes 4 et 5 de la migration de [12-ir-typee.md](12-ir-typee.md), 12.5).
