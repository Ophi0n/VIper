# VIper-Verify : le catalogue des instructions

Branche `viper/verify-catalog`. Toutes les mesures datent du 2026-12-10.

## 1. Objet

`viper-lab verify` construit un catalogue versionné et lisible par machine (`viper.isa/1`) de chaque forme d'instruction de l'ISA de la console (GFX10.3, famille RDNA 2), importé de la spécification ISA lisible par machine d'AMD. Il confronte automatiquement chaque forme au décodeur, à l'IR, au traducteur, à la table sémantique de l'IR typée (`vir/table.rs`), à l'interprète console écrit à la main (`difftest/console.rs`), au fuzzer (`difftest/gen.rs`), aux sondes matérielles conçues (`vir/probes.rs`) et à la validation de traduction SMT (`vir/smt_tests.rs` ou un fichier `viper.tv/1`). Avec un recensement, il pondère tout par la fréquence des opcodes du titre.

## 2. Sources et licence

L'archive `AMD_GPU_MR_ISA_XML_2026_08_06.zip` de GPUOpen (https://gpuopen.com/download/AMD_GPU_MR_ISA_XML_2026_08_06.zip, cible du lien « latest » de https://gpuopen.com/machine-readable-isa/) contient les fichiers de RDNA 1 à 4 et de CDNA 1 à 5. Deux servent ici.

| Fichier | SHA-256 | Contenu |
|---|---|---|
| `AMD_GPU_MR_ISA_XML_2026_08_06.zip` | `82404f1126761b7877595b622afa7e1f311f2f41e89a3abe9aaf8ad045c082e2` | archive épinglée |
| `amdgpu_isa_rdna2.xml` | `d671ecbc36543674ab59e9b2feffd56718fd2137e7ad913c314f2e2508b9f4f7` | 11,2 Mo, publié le 2026-02-20, schéma 1.1.1, architecture « AMD RDNA 2 », 1153 instructions, 42 encodages |
| `amdgpu_isa_rdna1.xml` | `f60248605e8c4cb9ae29130ce3114142467d953a3f1c57a1b0ca6d8de014e722` | 1149 instructions |

**Licence.** Le `<Document>` de chaque fichier XML porte `<License>MIT</License>`, le copyright « Copyright (c) 2026 Advanced Micro Devices, Inc., or its affiliates. » et la sensibilité « AMD Public Use. ». La bibliothèque de lecture, le dépôt isa_spec_manager de GPUOpen-Tools, est MIT aussi.

**Décision.** La licence MIT permet la redistribution avec la notice. Le XML de 11 Mo n'est pas commité ; on commite un JSON compact dérivé, `apps/viper-lab/data/amd-isa-rdna2.json` (1,66 Mo, schéma `viper.amdisa/1`). Il garde les encodages et leurs champs, les formats de données, les groupes fonctionnels, et chaque instruction avec sa description, ses drapeaux, ses groupes et chaque encodage une fois, avec les conditions qui le choisissent (littéral, NSA) ; il omet les listes de valeurs prédéfinies des types d'opérandes. Son objet `source` contient le texte complet de la licence MIT et la ligne de copyright d'AMD, avec l'URL, les deux SHA-256 et le BLAKE3 du fichier lu. RDNA 1 est commité sans opérandes (`amd-isa-rdna1-names.json`, 0,6 Mo) : il ne sert qu'aux noms que RDNA 1 donne aux mêmes opcodes (clé de génération 10.1 contre 10.3) et à ses descriptions.

**Récupération et import.** `scripts/verify/fetch-amd-isa.sh <folder>` télécharge l'archive épinglée par curl, vérifie le SHA-256 de l'archive et des deux fichiers, puis extrait ces deux fichiers. Il ne manipule que des données et n'exécute rien de ce qu'il récupère.

```sh
scripts/verify/fetch-amd-isa.sh <folder>
cargo run -p viper-lab -- verify import <folder>/amdgpu_isa_rdna2.xml --out apps/viper-lab/data/amd-isa-rdna2.json
```

RDNA 1 s'importe par la même commande avec `--names-only`. Réimporter le XML épinglé redonne le JSON commité octet pour octet (vérifié).

**Lecteur XML.** quick-xml 0.42.0 (MIT) est un lecteur en flux dont la seule dépendance, memchr, est déjà dans l'espace de travail. Il était dans le registre cargo local, donc rien n'a été téléchargé ; roxmltree n'était pas disponible hors ligne. Un petit constructeur d'arbre (`verify/xml.rs`) repose dessus.

**Note du coordinateur.** Sa note de recherche (`docs/viper/nuit/references-isa.md`, branche `viper/night`) ajoute deux constats qui sont les siens : des copies épinglées vivent aussi dans ROCm/rocm-systems au commit `097bd950`, chemin `shared/machine-readable-isa/isa/` ; le XML et LLVM s'accordent sur les 25 864 encodages de test gfx1010 et placent la séparation GFX10.1/10.3 sur les trois mêmes emplacements.

## 3. Formes d'instruction

Une forme est un encodage d'une instruction dont le comportement diffère de celui des autres encodages. Il y a 28 identifiants de forme : `SOP1`, `SOPC`, `SOPP`, `SOPK`, `SOP2`, `SMEM`, `VOP1`, `VOPC`, `VOP2`, `VINTRP`, `VOP3`, `VOP3B`, `VOP3P`, `DS`, `MUBUF`, `MTBUF`, `MIMG`, `EXP`, `FLAT`, `GLOBAL`, `SCRATCH`, `VOP1_SDWA`, `VOP1_DPP8`, `VOP1_DPP16`, `VOP2_SDWA`, `VOP2_DPP8`, `VOP2_DPP16`, `VOPC_SDWA`. `VOP3B` désigne `VOP3_SDST_ENC`, destination scalaire dans les bits 8 à 14.

Les encodages à littéral (`*_INST_LITERAL`) et les encodages NSA de MIMG se replient sur l'encodage qu'ils étendent : même opération, avec une constante ou des adresses en plus. SDWA et DPP restent à part (sélection de sous-mots, échange de lanes). Les variantes 32 et 64 bits et les variantes empaquetées sont déjà des instructions distinctes dans le XML. Chaque enregistrement porte des notes numériques tirées des formats de données des opérandes : largeur flottante et MODE, empaquetage, 24 bits, règle legacy, transcendante, modificateurs de sortie. RDNA 2 donne 1887 formes de 1153 instructions.

## 4. Méthode

### 4.1 Décodeur

`verify/decoder.rs` écrit les mots de chaque forme d'après la disposition de champs de la spécification, avec des valeurs d'exemple distinctes et quelques champs fixés (SD=1 pour les comparaisons SDWA, EN=0xF pour EXP, par exemple), et les décode par `larp_shader::gfx10::decode`. Le résultat est tenu contre la spécification : encodage, opcode, nom, longueur en dwords, présence de SDWA ou DPP, relecture de chaque champ d'opérande exposé et de chaque autre champ (modificateurs, bits de cache, décalages) posé seul. Les champs SDWA que le décodeur lit là où l'encodage n'en a pas sont des « champs fantômes ». La forme à littéral est essayée aussi. Restent non vérifiés les champs qu'aucune sortie du décodeur ne contient : ENCODING, OP, NSA, SEG, S0, S1, SD, DA et les adresses supplémentaires de NSA.

### 4.2 Sonde du traducteur et des modificateurs

`verify/probe.rs` place la forme dans un programme de calcul wave32 de 64 threads (conteneur synthétique `apps/viper-lab/src/container.rs`, 512 octets de LDS). Le programme remplit v1 à v4 d'une constante racine xor l'identifiant de thread (valeurs que le traducteur ne peut pas connaître) et pose M0, VCC et SCC. Il exécute la forme une fois, ramène ce qu'elle écrit dans v4 (un SGPR par v_mov, VCC par v_cndmask, SCC par s_cselect) et le stocke par `buffer_store_dword v4`. Le tout passe par `emit::translate` tel que livré, options par défaut, avec `HostModel::default()`, un modèle d'hôte qui ne dit rien ; les paniques sont rattrapées.

L'issue est `lowered` (acceptée), `not_lowered` (refusée au nom même de l'opcode), `refused` (autre raison du traducteur), `inconclusive` ou `not_decoded`. `inconclusive` couvre les raisons dues au programme de la sonde, listées dans `PROBE_CONTEXT` de `catalog.rs` (pas de descripteur d'image, pas d'attribut interpolé, chargements scalaires stockés comme données, entre autres). Un accès MUBUF ou MTBUF refusé avec OFFEN est retenté sans ; s'il passe, le premier refus est gardé (`refused_with_offen`).

Chaque modificateur est sondé contre la même sonde sans lui, avec trois issues : `honoured` (les octets DXIL changent), `ignored` (mêmes octets) et `refused`.

| Encodage | Modificateurs sondés |
|---|---|
| VOP3 | ABS, NEG, OMOD, CLAMP, OP_SEL |
| VOP3P | NEG, NEG_HI, OP_SEL à côté d'OP_SEL_HI, OP_SEL_HI, CLAMP |
| SDWA | sélections, DST_UNUSED à côté d'une sélection de mot, SEXT à côté d'une sélection d'octet, NEG, ABS, CLAMP, OMOD |
| DPP16 | contrôle, masques, BOUND_CTRL et FI à côté d'un décalage de ligne |
| DPP8 | une sélection de lane |

Un modificateur ne « s'applique » que là où il a un sens : ABS et NEG sur des sources flottantes, OMOD sur des résultats flottants, CLAMP sur des résultats flottants et l'arithmétique entière, OP_SEL sur des données 16 bits. Rien ne s'applique aux comparaisons toujours fausses ou vraies. FI ne s'applique jamais, puisque toutes les lanes de la sonde sont actives. Le catalogue entier avec sondes prend 1,5 s en build release, le test 3,6 s en build debug.

### 4.3 IR

`larp_shader::ir::build`, appliqué au programme de la sonde, classe la forme `modelled`, `dropped` (ordonnancement seul) ou `refused`. Les registres spéciaux que l'IR lit et écrit (SCC, VCC, EXEC, M0) sont comparés aux opérandes implicites ou fixes de la spécification. La lecture d'EXEC par toute instruction vectorielle, règle générale de l'ISA, n'est pas signalée, ni M0 pour les accès mémoire dont le bit LDS est clair.

### 4.4 Couches de test lues comme texte

Les fichiers de ces couches ne sont montés que dans les tests de larp-shader, donc `verify/sources.rs` les lit comme texte (include_str!). Il relève dans `vir/table.rs` les entrées, par nom ou par le gabarit `format!` des comparaisons, leur construction par `lane` ou par une closure, leurs citations avec statut (verified, consistent, differs) et leur note `open` ; dans `difftest/console.rs`, un nom écrit ou une famille (préfixe reconnu, ou radical reconnu par `rsplit_once('_')`), SDWA et DPP comptant comme refusés ; dans `difftest/gen.rs`, la table OPS, où une opération VOP2 ou VOPC est générée aussi en VOP3 ; dans `vir/probes.rs`, les sondes conçues, non lancées ; dans `vir/smt_tests.rs`, les lignes qui nomment l'opcode. Le `blake3` de chaque fichier lu va dans `inputs`.

### 4.5 Vérification de traduction SMT

`verify/tv.rs` lit un fichier `viper.tv/1` (`--tv`), sinon dérive les verdicts de ce qu'affirme `vir/smt_tests.rs`. `every_lane_entry_is_validated` prouve chaque entrée de table construite par `lane`, écrite `name v8, v1, v2, v3` (VOP2 ou VOP1 dans leur encodage, les opcodes propres à VOP3 en VOP3), dénormaux gardés (`Mode::SPEC`, `Profile::d3d(Denormals::Preserve)`). En sont exclues sa liste `REFUTED`, réfutée seulement par la liberté de l'hôte (`v_fma_f32`, `v_fmac_f32`, `v_cvt_u32_f32`, `v_cvt_i32_f32`), et `REFUSED` (`v_div_fmas_f32`, non traduit seul). `the_multiply_add_forms_against_the_console` réfute l'abaissement de VOP2 0x06 contre la lecture fusionnée de GFX10.3 (`mac_legacy_case(true)`, `smt_tests.rs` ligne 195). Des 28 entrées `lane` prouvées, 27 sont des formes RDNA 2 ; la 28e, `v_mac_f32`, est un opcode que RDNA 2 ne définit pas.

### 4.6 Pondération par l'usage et coût GPU

`verify/usage.rs` lit `--usage opcodes.json`, produit par `viper-lab console --opcodes` : des comptes par (classe, opcode). Le compte VOP2 couvre la forme VOP2, le compte VOP3 la forme VOP3 ou VOP3B. Le recensement compte désormais à part les mots SDWA, DPP16 et DPP8 (champs `sdwa`, `dpp16`, `dpp8`, écrits quand ils ne sont pas nuls), pour que ces formes aient leur propre poids. Avec `--per-program`, il garde les comptes de chaque programme, et `verify catalog --usage opcodes.json --cost cardtimes.json` répartit le temps carte médian de chaque programme (issu de `viper-lab cardtimes --out`) entre ses instructions : chaque forme reçoit une part du temps carte. Sans recensement, tout tourne, sans pondération.

## 5. Niveaux de confiance

Les niveaux ne sont jamais fondus en un pourcentage. Plusieurs peuvent valoir à la fois pour une forme, chacun avec ses justificatifs (`evidence`). Chaque enregistrement garde aussi ses `assumptions` (notes `open` de `vir`, hypothèses SMT) et ses `counterexamples` (tirés des enregistrements `viper.tv/1`).

| Niveau | Identifiant | Règle d'attribution |
|---|---|---|
| non implémenté | `non_implemente` | le décodeur n'a pas de nom pour l'opcode ; ou la sonde est refusée au nom de l'opcode ; ou refusée pour une autre raison alors que `lower.rs` ne nomme jamais l'opcode |
| implémenté non vérifié | `implemente_non_verifie` | traduction de la sonde acceptée (ou `lower.rs` nomme l'opcode alors que la sonde est refusée ou non concluante), sans test, référence indépendante ni preuve ; pour une instruction d'ordonnancement seul, le justificatif dit que l'IR l'écarte |
| vérifié par tests | `verifie_par_tests` | abaissée, générée par le fuzzer dans cette forme, exécutée par l'interprète console (les tests différentiels du fuzzer tiennent la traduction contre l'interprète) |
| vérifié par une référence indépendante | `verifie_par_reference_independante` | entrée de `vir/table.rs` (écrite d'après des sources publiques, tenue contre l'interprète par les tests de `vir`) avec au moins une citation de statut verified ; pas pour SDWA ni DPP |
| prouvé dans un modèle | `prouve_dans_un_modele` | verdict SMT prouvé ; si le nom du décodeur n'est pas celui de RDNA 2, le justificatif dit que la preuve porte sur sa lecture GFX10.1 |
| validé sur le matériel hôte | `valide_materiel_hote` | jamais attribué à ce jour |
| validé sur la console | `valide_console` | jamais attribué à ce jour |
| réfuté par un contre-exemple | `refute_par_contre_exemple` | verdict SMT réfuté ; une réfutation l'emporte sur les preuves quand plusieurs enregistrements existent |
| comportement indéterminé ou insuffisamment documenté | `indetermine` | note `open` de la table `vir`, citation de statut differs, réfutation SMT par la liberté de l'hôte, ou nom de décodeur autre que celui de RDNA 2 (génération : nom et sémantique diffèrent) |

Les deux niveaux matériels restent vides : le dépôt ne contient aucune preuve par instruction venue d'un GPU ou de la console, et `vir/probes.rs` ne contient que des sondes conçues, non lancées.

## 6. Format `viper.tv/1`

C'est le format que l'agent de la branche `viper/verify-tv` doit écrire pour que le catalogue lise ses verdicts. Le fichier est un tableau JSON d'enregistrements, un objet `{"schema": "viper.tv/1", "verdicts": [...]}`, ou un enregistrement par ligne (JSON Lines).

| Champ | Contenu |
|---|---|
| `schema` | `"viper.tv/1"` |
| `opcode` | nom du décodeur (`"v_mac_legacy_f32"`), ou numéro de l'opcode dans `encoding` (numéros VOP3 tels que le décodeur les a, sur 10 bits) |
| `encoding` | classe d'encodage du décodeur, en majuscules (`"VOP2"`, `"VOP3"`, `"VOP3P"`, `"SOP2"`, ...) |
| `form` | identifiant de forme du catalogue (`"VOP2"`, `"VOP3"`, `"VOP3B"`, `"VOP2_SDWA"`, `"VOP2_DPP16"`, `"VOP2_DPP8"`, `"VOPC_SDWA"`, ...) |
| `verdict` | `proved`, `refuted`, `unknown`, `out_of_domain` ou `host_freedom` (réfuté seulement par un choix que l'hôte est libre de faire) |
| `assumptions` | tableau de chaînes (MODE, profil de l'hôte, référence prise) |
| `counterexample` | facultatif ; toute valeur JSON : entrées et résultats des deux côtés |
| `source` | le test qui a décidé, `path::test` (ou `path:line`) |
| `mode`, `profile` | facultatifs ; les noms que les tests leur donnent |

Plusieurs enregistrements d'une forme se combinent dans l'ordre `refuted` > `host_freedom` > `unknown` > `out_of_domain` > `proved`, ce dernier seulement si tous sont prouvés. Une valeur de verdict inconnue ou un autre schéma fait refuser le fichier. La correspondance se fait par nom, contre celui du décodeur ou celui de la spécification, ou par numéro et encodage ; l'identifiant de forme doit correspondre. Exemple :

```json
{"schema":"viper.tv/1","opcode":"v_add_f32","encoding":"VOP2","form":"VOP2","verdict":"proved","assumptions":["Mode::SPEC","Profile::d3d(Denormals::Preserve)"],"source":"crates/larp-shader/vir/smt_tests.rs::every_lane_entry_is_validated"}
```

## 7. Format `viper.isa/1` et sorties

```sh
viper-lab verify catalog --out DIR [--usage opcodes.json] [--cost cardtimes.json] [--tv tv.json] [--no-probe] [--top N] [--jobs N]
```

La commande écrit `catalogue.json` (tous les enregistrements, une forme par ligne ; 5,4 Mo, non commité, régénéré en quelques secondes), `gaps.json` (le même sans les formes ; 0,3 Mo) et `catalogue.md` (résumé en français et tables des manques).

Les clés de premier niveau sont `schema` ; `spec` (architecture, fichier, SHA-256, date de publication, version de schéma, licence, copyright, URL) ; `inputs` (sources lues avec leur BLAKE3, sonde activée ou non, fichier tv ou verdicts dérivés, fichier d'usage) ; `levels` (identifiants et libellés français) ; `summary` (comptes par niveau en formes, instructions et occurrences, et par couche) ; `gaps` ; `decoder_only` (opcodes que le décodeur nomme et que RDNA 2 ne définit pas, avec le nom RDNA 1 et le compte du recensement) ; `forms`.

Un enregistrement de forme porte `id` (`"v_add_f32/VOP2"`), `name`, `form`, `opcode`, `encodings` (nom et conditions), `group`, `subgroups`, `flags`, `description` (celle du XML), `operands` (champ, rôle in/out/inout, type d'opérande, format de données, bits, implicite), `modifiers` (champs modificateurs de l'encodage), `effects` (lectures et écritures parmi VGPR, "VGPR or SGPR", SGPR, EXEC, VCC, SCC, M0, mémoire, LDS, base scratch, PC), `side_effects`, `numeric`, `references` (instruction et encodages du XML, `opcodes.rs`, lignes de `lower.rs`, de `vir/table.rs` avec ses citations, de `console.rs`, `gen.rs`, `probes.rs` et `smt_tests.rs`), `generations` (nom `rdna2`, nom `rdna1`, nom du décodeur, description RDNA 1 quand son nom diffère), `layers` (`decoded`, `ir`, `lowered` avec ses modificateurs, `vir_table`, `console_interpreter`, `fuzzer`, `hardware_probe`, `smt`), `levels` (`level`, `label`, `evidence[]`), `assumptions`, `counterexamples` et `usage` (`count`, `share_pct`, `cost_share_pct`).

Les listes de `gaps` sont `absent`, `partial`, `inconclusive`, `mis_decoded`, `ignored_modifiers`, `approximations`, `translated_unverified`, `refuted`, `proven` et `ir_effects_differ`. Chaque élément porte `id`, `count`, `share_pct` et `why` ; les listes sont triées par compte.

## 8. Premiers résultats

**Recensement.** `docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json`, tiré de `results/06-opcodes.md` de la branche de résultats `viper/results/2026-12-09-rx6700xt` (commit `47d3fa2d`, campagne du 2026-12-09 sur la RX 6700 XT). Il reprend les trente opcodes les plus fréquents et les opcodes suivis : 37 lignes, comptes seuls. La campagne compte 19 045 programmes et 37 775 593 instructions statiques ; les 37 lignes en couvrent 26 780 989 (70,89 %) et se rattachent à des formes de la spécification. Ce recensement compte SDWA et DPP à la forme simple et n'a pas de comptes par programme, donc pas encore de pondération par le coût. Le recensement complet (`viper-lab console --opcodes --per-program --out`) est pour le PC du propriétaire (Codex).

Une forme compte sous chaque niveau qu'elle tient ; les colonnes ne s'additionnent pas.

| Niveau | Formes | Instructions | Occurrences |
|---|---|---|---|
| non implémenté | 525 | 422 | 0 |
| implémenté non vérifié | 979 | 535 | 5 650 079 |
| vérifié par tests | 207 | 157 | 14 543 900 |
| vérifié par une référence indépendante | 185 | 104 | 21 130 910 |
| prouvé dans un modèle | 26 | 26 | 10 557 440 |
| validé sur le matériel hôte | 0 | 0 | 0 |
| validé sur la console | 0 | 0 | 0 |
| réfuté par un contre-exemple | 2 | 1 | 0 |
| comportement indéterminé ou insuffisamment documenté | 220 | 76 | 14 997 452 |

Les deux formes réfutées sont `v_fmac_legacy_f32` VOP2 et VOP3, que le décodeur nomme `v_mac_legacy_f32`. 102 formes ne tiennent aucun niveau (sonde non concluante, opcode jamais nommé par `lower.rs`) : surtout des formes MIMG et de tampons typés que la sonde de calcul ne peut pas atteindre.

| Couche | Résultat |
|---|---|
| Décodeur | accord sur 1846 formes de 1887 ; `name_differs` 3, `no_name` 31, `phantom_fields` 3, `fields_differ` 4 |
| Sonde du traducteur | `lowered` 1228, `not_lowered` 299, `refused` 201, `inconclusive` 128, `not_decoded` 31 |
| IR | `modelled` 1813, `dropped` 31, `refused` 43 |
| Interprète console | par nom 164, par famille 179, refusées (SDWA/DPP) 422, absentes 1122 |
| SMT | `proved` 26, `refuted` 2, `host_freedom` 4, `out_of_domain` 1 |
| Table `vir`, fuzzer, sondes matérielles | 323 formes couvertes, 210 générées, sondes conçues pour 179 |

**Manques pondérés.** Les formes traduites mais jamais vérifiées les plus employées sont `s_waitcnt` (2 116 103 occurrences, 5,60 %), `s_nop` (576 963) et `s_cbranch_execz` (536 837) ; l'IR écarte les deux premières comme ordonnancement seul. Suivent `s_buffer_load_dword` (525 239, 1,39 %), `s_mov_b64` (484 125), `v_fma_mix_f32` VOP3P (416 795, 1,10 %), `s_buffer_load_dwordx4` (374 743), `v_rcp_f32` (349 531), `buffer_load_dword` (246 920) et `v_fma_legacy_f32` VOP3 (22 823).

La sonde ne conclut pas sur `s_load_dwordx4` (805 686, 2,13 %) ni `s_load_dwordx8` (291 070) : elle stocke les descripteurs chargés comme données, ce que le traducteur refuse. Ces formes ne sont pas refusées par leur nom et tiennent « vérifié par une référence indépendante » par la table `vir`.

Approximations : `v_fmac_f32` VOP2 (3 103 672, 8,22 %) et `v_fma_f32` VOP3 (2 052 527, 5,43 %) sont justes au choix de l'hôte près (FMad fusionné ou non), `v_rcp_f32` (349 531) à la précision transcendante de l'hôte près. Très employées, `v_fmac_f32` (VOP2 et VOP3) et `v_fma_f32` ne tiennent pourtant que les niveaux référence indépendante et indéterminé : l'interprète console n'a pas de `v_fmac_f32`, et le fuzzer compare par conception les produits fusionnés, pris non fusionnés, à `v_mac_f32` (`gen.rs`). La règle « générée et interprétée » ne tient donc pas. Forme potentiellement mal décodée : `v_fma_legacy_f32` VOP3 0x140 (22 823 occurrences, 0,06 %), décodée comme `v_mad_legacy_f32`.

Par poids, les formes prouvées sont `v_mul_legacy_f32` VOP2 (4 707 910, 12,46 %), puis `v_mov_b32` VOP1, `v_sub_f32`, `v_add_f32`, `v_and_b32`, `v_mul_f32`, `v_add_nc_u32`, `v_cvt_f32_u32`, `v_lshrrev_b32`, `v_max_f32` et `v_min_f32`, toutes en VOP2 ou VOP1.

**Hors des lignes du recensement.** Liste `partial` : `buffer_load_format_*` refusé avec un décalage VGPR (accepté sans OFFEN), CLAMP sur les entiers VOP3, sélections d'octet des opérations SDWA 16 bits, comparaisons 64 bits toujours fausses ou vraies, stockages GLOBAL (42 formes), FLAT et SCRATCH (76 formes), 55 formes DS, `v_swap_b32`. Modificateurs ignorés (mêmes octets DXIL avec et sans) : CLAMP de `v_mad_u64_u32` (VOP3B), sélections SDWA, masques et contrôle de bord DPP de `v_movrels_b32`, `v_movreld_b32` et `v_movrelsd_b32`.

**Effets implicites de l'IR (11 formes).** L'IR lit M0 pour `ds_append`, `ds_consume`, les six `ds_gws_*` et les trois `v_interp_*_f16` VOP3, ce que le XML ne liste pas. C'est une omission du XML ou une lecture en trop de l'IR ; l'ISA RDNA se sert de M0 pour ces instructions. Aucune autre différence sur les écritures de SCC, VCC et EXEC.

## 9. Constats du décodeur

Ces constats sont automatiques et reproductibles par le test `the_decoder_agrees_with_the_specification_but_where_known`. Ailleurs, les dispositions de champs concordent : sur les 1846 formes en accord, chaque champ d'opérande et de modificateur exposé se relit (SMEM, modificateurs VOP3/VOP3B/VOP3P, champs SDWA/DPP16/DPP8, champs MUBUF/MTBUF/MIMG/FLAT/DS/EXP, littéraux, champs OP en deux parties de MIMG et MUBUF).

**1. Génération (GFX10.1 contre 10.3), nom et sémantique.** VOP2 0x06 et VOP3 0x106 sont `v_fmac_legacy_f32` dans RDNA 2 (fusionné : un arrondi, règle legacy du zéro) ; le décodeur dit `v_mac_legacy_f32`, nom de RDNA 1 (produit arrondi, puis ajouté). VOP3 0x140 est `v_fma_legacy_f32` dans RDNA 2 ; le décodeur dit `v_mad_legacy_f32`, nom de RDNA 1. Les noms du décodeur viennent de la colonne GFX10 commune de Mesa ACO (en-tête d'`opcodes.rs`) et l'abaissement suit la lecture GFX10.1. Le titre emploie VOP3 0x140 22 823 fois (0,06 % des instructions statiques), VOP2/VOP3 0x06 jamais (`06-opcodes.md`). `vir/table.rs` et `vir/probes.rs` signalaient déjà 0x06 ; le catalogue ajoute 0x140 et range chaque nom par génération (`generations.rdna1`, `generations.rdna2`, `generations.decoder`). La génération qu'implémente la console n'est pas publique ; rien n'est corrigé et la question est laissée aux sondes matérielles. Le test ignoré `the_decoder_names_the_fused_legacy_forms_as_rdna_2_does` énonce les noms RDNA 2.

**2. Formes sans nom (31).** Un programme qui en contient une échoue au décodage avec « unknown opcode ». Ce sont VOP3 0x200 à 0x202 (`v_interp_p1_f32`, `v_interp_p2_f32`, `v_interp_mov_f32` en VOP3), VOP3P 0x18 (`v_dot8_i32_i4`) et 27 opcodes MIMG ajoutés par RDNA 2 (variantes `*_by2`, `*_by4`, `*_pck2`, `*_pck4` d'`image_load`/`image_store` et leurs formes mip, `image_gather4h`, `image_gather4h_pck`, `image_gather8h_pck`, `image_sample_*_g16`). Aucune n'est dans les lignes du recensement. Non corrigé ; test ignoré en échec pour les interpolations : `the_decoder_names_the_vop3_f32_interpolations`.

**3. Défaut : SDST des formes SDWA à retenue.** Dans les encodages SDWA de `v_add_co_ci_u32`, `v_sub_co_ci_u32` et `v_subrev_co_ci_u32` (`VOP2_VOP_SDWA_SDST_ENC`), les bits 40 à 47 de l'extension sont SDST et SD ; le décodeur les lit comme dst_sel, dst_unused, clamp et omod. Avec SDST=VCC et SD=1, un mot bien formé se décode avec DST_SEL=2, DST_UNUSED=1, CLAMP=1, OMOD=3, et le traducteur refuse alors la forme (« integer output modifiers »), ce que la sonde montre. Test ignoré en échec : `the_decoder_reads_the_sdst_of_the_sdwa_carry_forms`. Non corrigé : ce serait un changement sous `crates/larp-shader/src`, dans `fields.rs` et le chemin SDWA de l'abaissement.

**4. Défaut : `ds_wrap_rtn_b32`.** La spécification lui fait lire DATA0 et DATA1 ; le décodeur ne donne qu'un opérande de données, et l'IR manque la lecture de DATA1. Test ignoré en échec : `the_decoder_reads_both_data_operands_of_ds_wrap_rtn_b32`. Non corrigé.

**5. Désaccord sur `ds_gws_init`, `ds_gws_sema_br`, `ds_gws_barrier`.** Le XML place la valeur GWS dans ADDR (bits 32 à 39) ; le décodeur lit DATA0 (bits 40 à 47) et aucune adresse. Non tranché : le nommage des opérandes de LLVM déciderait, il n'a pas été consulté.

**6. Noms propres au décodeur.** 120 paires (classe, opcode) nommées par le décodeur ne sont pas définies par RDNA 2 : 70 SMEM (stockages et atomiques scalaires, atomiques de tampon, chargements scratch, `s_dcache_wb`, `s_atc_probe*`, `s_dcache_discard*`, `s_get_waveid_in_workgroup`), 31 DS (`*_src2_*`), 14 VOP3, 3 VOP2, 1 SOP1 (`s_mov_fed_b32`), 1 SOPP (`s_wait_idle`). 12 sont des opcodes RDNA 1 (dont `v_mac_f32`, `v_madmk_f32`, `v_madak_f32`, `v_mad_f32`, `s_wait_idle`, `s_scratch_load_dword`/`x2`/`x4`) ; les autres ne sont dans aucun des deux fichiers et viennent de la colonne de Mesa. Certains noms VOP3 désignent des mots VOP3 d'opcodes qui n'existent qu'en VOP2 (`v_fmamk`/`v_fmaak`, `v_pk_fmac_f16`, `v_dot2c`/`v_dot4c`, `v_swap_b32`), mots qui n'existent pas sur le matériel. Aucun n'apparaît dans les lignes du recensement ; ils sont relevés dans `decoder_only`. Le recensement complet dira si le titre emploie un opcode propre à GFX10.1, ce qui indiquerait la génération de la console.

## 10. Tableau d'état

| Composant | Conçu | Implémenté | Testé sur Mac | Vérifié mathématiquement | Validé en CI | Testé sur WARP | En attente de validation matérielle |
|---|---|---|---|---|---|---|---|
| Import du XML (`verify import`, quick-xml, `viper.amdisa/1`, RDNA 2 complet, noms RDNA 1) | oui | oui | oui (XML de fixture ; réimport identique) | non | non (rien de poussé) | non | sans objet |
| Formes et enregistrements `viper.isa/1` | oui | oui | oui | non | non | non | sans objet |
| Contrôle croisé du décodeur | oui | oui | oui (test de référence des 41 formes qui diffèrent, 4 tests ignorés en échec) | non | non | non | en partie : la génération de 0x06 et 0x140 attend les sondes matérielles |
| Sonde du traducteur et des modificateurs | oui | oui | oui (3 formes en test unitaire, 1887 dans le test du catalogue) | non | non | non (sans GPU, DXIL non exécuté) | sans objet |
| Contrôle des effets de l'IR | oui | oui | oui | non | non | non | sans objet |
| Couches de test lues comme texte | oui | oui | oui (noms, familles, gabarits, closures, citations) | non | non | non | sans objet |
| Verdicts SMT (lecteur `viper.tv/1`, dérivation de `smt_tests.rs`) | oui | oui | oui | sans objet (rapporte les verdicts des tests de `viper/verify-tv`, qui demandent z3) | non | non | sans objet |
| Pondération par l'usage et coût en temps carte | oui | oui | oui (recensement et cardtimes synthétiques ; lancée sur le recensement partiel) | non | non | non | en partie : recensement complet et coût sur le PC du propriétaire |
| Extension du recensement (`console --opcodes` : SDWA/DPP, `--per-program`) | oui | oui | oui (programme SDWA synthétique) | non | non | non | en partie : à lancer sur le PC du propriétaire |
| Validation sur le matériel hôte et la console | en partie (sondes de `vir/probes.rs` conçues pour 179 formes) | non | non | sans objet | non | non | oui : niveaux vides faute de preuves par instruction |

Les tests sont dans la suite que lance la CI du dépôt (`cargo test --locked --workspace` sous Windows, viper-lab sous Linux), mais rien n'est poussé et la CI ne les a pas exécutés. La vérification de types Windows (`cargo check -p viper-lab --tests --target x86_64-pc-windows-msvc`) passe, ainsi que `cargo tfast` et clippy sur viper-lab. Aucun fichier sous `crates/larp-shader/src` n'a changé : le cache de shaders n'est pas touché.

## 11. Limites et suite

La sonde est un programme de calcul : les formes propres au graphique (EXP, VINTRP, interpolation), les formes d'image (sans descripteur d'image) et certaines formes de tampons typés en sortent non concluantes, et 102 formes ne tiennent aucun niveau. `lowered` dit seulement que le traducteur livré accepte la forme et que la valeur atteint un stockage ; la justesse du résultat n'est couverte, sur un sous-ensemble, que par l'interprète console et le SMT. Les couches de l'interprète console et du fuzzer sont lues dans le texte source, et une correspondance par famille y pèse moins qu'un nom.

Le recensement de campagne est partiel (37 lignes, sans séparation SDWA/DPP ni comptes par programme) et la pondération par le coût n'a pas tourné ; le recensement complet et le coût attendent le PC du propriétaire. Aucune correction du décodeur n'a été faite et les niveaux matériels sont vides. Le format `viper.tv/1` est prêt, mais aucun fichier de `viper/verify-tv` n'a encore été lu.

## 12. Corrections du décodeur

Branche `viper/verify-decoder`, partie de `viper/night` (ef424aaa), le 2026-12-10. Elle traite les constats 2 à 5 de la section 9 ; le constat 1 (VOP2 0x06, VOP3 0x106 et 0x140) n'est pas touché, un autre agent l'analyse. Les changements restent dans `crates/larp-shader/src/gfx10/` (`fields.rs`, `opcodes.rs`, `sp3.rs`), ses tests (`crates/larp-shader/tests/gfx10_decode.rs`), les tests du catalogue et ses sorties commitées. Ils invalident une fois le cache de shaders du propriétaire.

**Deux lectures.** Chaque correction s'appuie sur l'XML d'AMD (le JSON commité, `apps/viper-lab/data/amd-isa-rdna2.json`) et sur le TableGen de LLVM, lu sur GitHub (`llvm/llvm-project`, branche `main`, `llvm/lib/Target/AMDGPU/` : `DSInstructions.td`, `VOPInstructions.td`, `VOP2Instructions.td`, `VOP3Instructions.td`, `VOP3PInstructions.td`, `MIMGInstructions.td`), avec les encodages de ses tests llvm-mc (`llvm/test/MC/AMDGPU/gfx10_asm_ds.s`, `gfx10_asm_vop2.s`, `wave32.s`). Rien n'a été téléchargé. L'assembleur de Mesa ACO aurait donné une troisième lecture : gitlab.freedesktop.org répond aux lectures automatiques par une page anti-robots, qui n'a pas été contournée, et le miroir GitHub ne sert pas ce fichier. Il n'a pas été lu.

### 12.1 `ds_wrap_rtn_b32` (constat 4) : corrigé

L'XML donne à `DS_WRAP_RTN_B32` (ENC_DS, opcode 52) les opérandes VDST, ADDR, DATA0 et DATA1. LLVM le définit `defm DS_WRAP_RTN_B32 : DS_1A2D_RET_mc<"ds_wrap_rtn_b32", VGPROp_32>;`, une adresse et deux données (`$vdst, $addr, $data0, $data1`), encodé en GFX10 par `DS_Real_gfx7_gfx10_gfx11<0x034>`. Les deux lectures concordent. Le décodeur rend désormais deux opérandes de données, et l'IR lit DATA1. Le test `ds_wrap_rtn_b32_reads_two_data_operands` décode le mot de LLVM `ds_wrap_rtn_b32 v255, v1, v2, v3 offset:65535`, `[0xff,0xff,0xd0,0xd8,0x01,0x02,0x03,0xff]`. Le test du catalogue `the_decoder_reads_both_data_operands_of_ds_wrap_rtn_b32` n'est plus ignoré. Le traducteur refuse toujours l'opération (« an LDS operation »).

### 12.2 GWS (constat 5) : tranché par LLVM, corrigé

Selon l'XML, `DS_GWS_INIT` (25), `DS_GWS_SEMA_BR` (27) et `DS_GWS_BARRIER` (29) ont un seul opérande, ADDR (OPR_VGPR, en entrée, bits 32 à 39). `DS_GWS_SEMA_V`, `DS_GWS_SEMA_P` et `DS_GWS_SEMA_RELEASE_ALL` n'en ont aucun. Côté LLVM, `DS_GWS_1D` pose `has_gws_data0 = 1`, commenté « data0 is encoded as addr ». L'encodage commun écrit `let Inst{39-32} = !if(ps.has_addr, addr, !if(ps.has_gws_data0, data0{7-0}, 0));`, et `Inst{47-40}` reste nul. Les tests llvm-mc le montrent : `ds_gws_init v255 gds` s'encode `[0x00,0x00,0x66,0xd8,0xff,0x00,0x00,0x00]`. Les deux lectures s'accordent contre l'ancien décodeur, qui lisait DATA0 (bits 40 à 47). Le décodeur rend la valeur dans `addr`, le champ ADDR comme dans l'XML, sans donnée ; le commentaire de `Fields::Ds::addr` le précise. Test : `gws_values_are_read_from_the_addr_field`, sur les trois mots de LLVM et `ds_gws_sema_v`.

Le job llvm-mc d'un autre agent encode à partir du même TableGen : il redonnera cette lecture, mais ne sera pas indépendant de LLVM. Seule une sonde matérielle le serait.

### 12.3 Les 31 opcodes sans nom (constat 2) : nommés

Les noms viennent de l'XML, qui en donne un seul par opcode. L'en-tête d'`opcodes.rs` dit cette provenance (MIT, AMD).

| Classe | Opcodes | Noms | Lecture de LLVM |
|---|---|---|---|
| VOP3 | 0x200 à 0x202 | `v_interp_p1_f32`, `v_interp_p2_f32`, `v_interp_mov_f32` | mêmes noms : `VOP3Interp_Real_gfx10<0x200>`, `<0x201>`, `<0x202>` |
| VOP3P | 0x18 | `v_dot8_i32_i4` | même nom : `VOP3P_Real_gfx10 <0x18>` |
| MIMG | 0x61 | `image_gather4h` | même nom (`mimgopc`, colonne GFX10 : 0x61) |
| MIMG | 0xe8 à 0xef | `image_sample_cd_g16`, `_cd_cl_g16`, `_c_cd_g16`, `_c_cd_cl_g16`, `_cd_o_g16`, `_cd_cl_o_g16`, `_c_cd_o_g16`, `_c_cd_cl_o_g16` | mêmes noms aux mêmes opcodes (`MIMG_Sampler`, bloc `HasG16`) |
| MIMG | 0x42, 0x43, 0x4a, 0x4b, 0x52, 0x53, 0x5a, 0x5b | `image_load_by2`, `_by4`, `image_load_mip_by2`, `_by4`, `image_store_by2`, `_by4`, `image_store_mip_by2`, `_by4` | aucune instruction |
| MIMG | 0x70, 0x71, 0x73, 0x74, 0x76, 0x77, 0x79, 0x7a | `image_load_pck2`, `_pck4`, `image_load_mip_pck2`, `_pck4`, `image_store_pck2`, `_pck4`, `image_store_mip_pck2`, `_pck4` | aucune instruction |
| MIMG | 0x62, 0x63 | `image_gather4h_pck`, `image_gather8h_pck` | aucune instruction |

Les 18 noms des trois dernières lignes ne reposent que sur l'XML. Deux formes demandaient plus qu'un nom.

- Les interpolations VOP3 prennent deux sources : l'attribut et son canal dans SRC0, le VGPR i/j ou le paramètre dans SRC1. C'est la disposition de l'XML et celle de `VOP3Interp_gfx10` dans LLVM (`Inst{37-32} = attr`, `Inst{39-38} = attrchan`, `Inst{40}` high, `Inst{49-41} = src0`). Le paramètre de `v_interp_mov_f32` (p10, p20, p0) se décode en constante comme dans la forme VINTRP, et s'imprime pareil.
- `image_gather8h_pck` lit un échantillonneur (SSAMP dans l'XML), comme toute collecte.

Tests : `rdna_2_opcodes_mesa_lacks_have_names`, `vop3_f32_interpolations_read_the_attribute_and_one_source` et `image_gather8h_pck_takes_a_sampler`. Le test du catalogue `the_decoder_names_the_vop3_f32_interpolations` n'est plus ignoré ; il demande en plus que les trois formes concordent champ par champ.

**Le traducteur les refuse toutes**, aucune n'est traduite :

- au nom de l'opcode (`not_lowered`) : `v_dot8_i32_i4` et les huit chargements `*_by2`, `*_by4`, `*_pck2`, `*_pck4` ;
- les huit stockages MIMG, par « an image store to a mip level » : `lower.rs` refuse tout stockage autre qu'`image_store`, et la raison est inexacte pour ces formes (la sonde range ce refus parmi les non concluants) ;
- les échantillonnages et les collectes : la sonde n'aboutit pas (pas de descripteur d'image), mais dans un programme qui en a un, `lower.rs` les refuse par leur nom (`_ => return Err(name)`) ;
- les interpolations VOP3 : refusées par `io.rs` (« an interpolation form ») et, hors programme de pixels, par `lower.rs` (« the first half of an interpolation »).

### 12.4 Formes SDWA à retenue (constat 3) : contesté, non corrigé

Les deux lectures se contredisent.

- **XML.** `V_ADD_CO_CI_U32`, `V_SUB_CO_CI_U32` et `V_SUBREV_CO_CI_U32` ont la forme `VOP2_VOP_SDWA_SDST_ENC` (ordre 37) : SDST dans les bits 40 à 46, SD au bit 47, et ni DST_SEL, ni DST_UNUSED, ni CLAMP, ni OMOD. L'opérande SDST est de type OPR_VCC : il ne peut nommer que VCC.
- **LLVM.** `defm V_ADD_CO_CI_U32 : VOP2be_Real_gfx10<0x028, "V_ADDC_U32", "v_add_co_ci_u32">;` comprend `VOP2be_Real_sdwa_gfx10`. Ses définitions `_sdwa_gfx10`, `_sdwa_w32_gfx10` et `_sdwa_w64_gfx10` prennent l'encodage `VOP2_SDWA9Ae` : `Inst{42-40}` dst_sel, `Inst{44-43}` dst_unused, `Inst{45}` clamp, `Inst{47-46}` omod, nul sans omod. Le profil `VOP2b_I32_I1_I32_I32_I1` s'écrit `$vdst, vcc, $src0_modifiers, $src1_modifiers, vcc$clamp $dst_sel $dst_unused $src0_sel $src1_sel`. LLVM a bien un encodage SDWA avec SDST et SD (`VOP_SDWA9Be` : `Inst{46-40}`, `Inst{47}`), mais il ne le donne pas à ces formes. Les tests llvm-mc (W64, `gfx10_asm_vop2.s`) donnent pour les bits 40 à 47 : 0x06 avec dst_sel:DWORD, 0x26 avec clamp, 0x00 avec dst_sel:BYTE_0, 0x05 avec WORD_1, 0x0e avec dst_unused:UNUSED_SEXT.

Le décodeur suivait déjà LLVM. Les deux lectures s'accordent sur la retenue (VCC). Elles ne s'accordent sur le résultat que si ces bits valent 0x06, 0x0E, 0x16 ou 0x1E : dst_sel DWORD, sans clamp ni omod pour LLVM ; SD=0, donc VCC et le dword entier, pour l'XML. Corriger le décodeur d'après l'XML contredirait la seconde lecture : il n'est pas changé. Le test `sdwa_carry_forms_read_bits_40_to_47_as_llvm_does` fixe la lecture de LLVM sur ses cinq mots. Le test du catalogue `the_decoder_reads_the_sdst_of_the_sdwa_carry_forms` reste ignoré, avec la raison « contested ».

**Ce que fait le traducteur.** Mesuré avec la sonde de `viper-lab`, les bits 40 à 47 forcés, sur les trois opcodes :

| Bits 40 à 47 | Traducteur | Juste ? |
|---|---|---|
| 0x06, 0x0E, 0x16, 0x1E | accepté ; DXIL identique octet pour octet à celui de la forme VOP2 simple | oui sous les deux lectures |
| un des bits 45 à 47 posé (dont 0xEA et 0x6A, VCC écrit selon l'XML, et 0x26, le clamp de LLVM) | refusé, « integer output modifiers » | refus net |
| bits 45 à 47 nuls et dst_sel de 0 à 5 : 24 valeurs, 0x00 à 0x05, 0x08 à 0x0D, 0x10 à 0x15, 0x18 à 0x1D | traduit selon LLVM : écriture d'un octet ou d'un mot (mesuré sur 0x00 et 0x05) | faux si la console suit l'XML, qui écrit alors le dword entier |

Un compilateur qui suit l'XML et écrit VCC avec SD=0 et SDST=0 produit 0x00, qui tombe dans la dernière ligne. Ce garde-fou ne peut pas vivre dans `gfx10/` sans mentir sur les champs. Le décodeur n'a pas de moyen de dire « inconnu », sauf faire échouer le décodage de tout le programme, et le recensement perdrait alors les comptes qui diraient si le titre emploie ces mots. Il revient à `emit/`, hors du périmètre de cette branche : refuser les formes SDWA à retenue dont dst_sel est inférieur à 6. Ce n'est pas fait.

Le fuzzer ne reçoit pas ces formes : l'interprète console refuse SDWA (section 4.4), donc les deux interprètes ne les portent pas.

### 12.5 Accord et fuzzer

| Mesure | Avant | Après |
|---|---|---|
| Décodeur : formes en accord avec la spécification | 1846 sur 1887 | 1881 sur 1887 |
| Écarts restants | `name_differs` 3, `no_name` 31, `phantom_fields` 3, `fields_differ` 4 | `name_differs` 3 (constat 1), `phantom_fields` 3 (constat 3) |
| Sonde du traducteur | `lowered` 1228, `not_lowered` 299, `refused` 201, `inconclusive` 128, `not_decoded` 31 | `lowered` 1228, `not_lowered` 308, `refused` 204, `inconclusive` 147, `not_decoded` 0 |
| IR | `modelled` 1813, `dropped` 31, `refused` 43 | `modelled` 1844, `dropped` 31, `refused` 12 |
| Niveau « non implémenté » | 525 formes, 422 instructions | 506 formes, 403 instructions |
| Formes sans niveau | 102 | 121 |

Le catalogue a été relancé comme en section 8 (`viper-lab verify catalog --usage docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json`). Ses sorties commitées, `catalogue/catalogue.md` et `catalogue/gaps.json`, sont régénérées ; les empreintes des sources lues n'ont pas changé. Sur les 31 formes nommées, 9 sont refusées à leur nom ; les 22 autres sortent non concluantes de la sonde (11 échantillonnages et collectes sans descripteur d'image, 8 stockages MIMG, 3 interpolations VOP3) et n'ont pas de niveau. Les trois GWS à opérande passent de « non concluant » à refusées (« an LDS operation ») et prennent le niveau « non implémenté ». D'où 19 formes de plus sans niveau.

Le fuzzer a tourné en build release, `LARP_FUZZ_SEEDS=20000` à partir de la graine 0x100000000, avec neuf jeux de passes (default, 0, 1, 2, 4, 8, 16, 32, 64), soit 180 000 programmes. La campagne a tourné sur ef424aaa, avant les corrections, puis sur e84704d0, après. Les tables sont identiques, ce qui est attendu : le générateur n'emploie aucune des formes touchées. Pour chaque jeu de passes :

| Mesure | Avant et après |
|---|---|
| Programmes engendrés | 20 000 |
| Comparés | 19 007 |
| En désaccord | 0 |
| En accord complet | 1 701 |
| En accord sous un choix de l'hôte | 12 612 |
| En accord partiel | 4 694 |
| Refusés par le traducteur | 993 |
| Dwords stockés comparés et égaux | 96,1 % |
| Instructions engendrées et comparées | 161 sur 161 |

### 12.6 Ce qui reste ouvert

- **Constat 3.** Les 24 valeurs contestées des formes SDWA à retenue sont traduites selon LLVM. Il faut une sonde matérielle, ou un refus dans `emit/`. Le recensement complet, qui compte à part les mots SDWA, dira si le titre les emploie.
- **Constat 1.** La génération de VOP2 0x06 et de VOP3 0x106 et 0x140 est laissée à l'agent qui l'analyse.
- **Adresses `*_g16`.** `image_addr_dwords` compte les dérivées des formes `*_g16` (les `d_g16` déjà nommées et les `cd_g16` ajoutées) sur 32 bits, alors que G16 les range par deux. Le décodeur surestime donc le nombre de VGPR d'adresse de ces formes, et l'IR y voit des lectures en trop ; ces formes sont de toute façon refusées. Ce n'était pas un constat du catalogue, et ce n'est pas corrigé.
- **Raison de refus inexacte.** Les huit nouveaux stockages MIMG sont refusés par « an image store to a mip level ». La correction revient à `emit/`.
- **Noms tirés de l'XML seul.** Les 18 noms MIMG sans équivalent dans LLVM ne s'appuient que sur l'XML.
