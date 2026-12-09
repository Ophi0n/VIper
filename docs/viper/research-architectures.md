# Annexe : modèle physique RX 6700 XT / Series S et architectures alternatives, faits sourcés

Annexe de référence de la [documentation de VIper](README.md). Les documents numérotés s'appuient sur elle et en reprennent les conclusions ; elle garde les citations, les étiquettes de vérification et la liste des sources. Elle est conservée telle qu'écrite, à l'exception des renvois vers les anciennes notes, remplacés par les documents qui les ont absorbées. « Le rapport » y désigne l'audit initial : ses constats sont dans [01-etat-des-lieux.md](01-etat-des-lieux.md), son § 4 (« ce qui a été fait ») dans [09-journal-des-pistes.md](09-journal-des-pistes.md) et son § 5 (protocole) dans [07-protocole-de-mesure.md](07-protocole-de-mesure.md).

Recherche du 2026-12-09. Rien n'a été exécuté sur du matériel AMD ni compilé ici (Mac, lecture seule). Chaque fait porte une étiquette :

- **[V]** vérifié cette session dans une source primaire (URL + citation) ;
- **[S]** source secondaire seulement (presse, extrait de moteur de recherche) ;
- **[M]** de mémoire, non vérifié cette session ;
- **[NV]** non vérifiable publiquement / non trouvé.

Instantanés de code lus : Mesa `main` 802e5b9e (2026-12-09), LLVM `main` (2026-12-09), LLPC `dev` 40cb8d95 (2025-04-29, dépôt archivé), dxil-spirv 7ce4a2d2 (2026-12-02), vkd3d-proton 91320c71 (2026-12-07), RGA `master` (2.15, 2026-10-06).

## 0. Trois corrections aux documents existants

1. **256 VGPR ne veut pas dire « une seule wave par SIMD ».** Sur RDNA 2 : 4 waves en wave32, 2 en wave64 (section A3). L'audit initial (aujourd'hui [01-etat-des-lieux.md](01-etat-des-lieux.md), 1.2b) est corrigé ; la conclusion qualitative (occupation divisée par 4 quand on passe de 64 à 256 VGPR) reste vraie.
2. **La bande passante mémoire de la Series S est 224 Go/s (pool de 8 Go), pas 56 Go/s.** 56 Go/s est le pool lent de 2 Go (section A1). La première version des notes de modèle (aujourd'hui [02-modele-de-performance.md](02-modele-de-performance.md), corrigé) utilisait 56 : le rapport mémoire carte/console est ×1,71, pas ×6,9, et le point de bascule de la console est ≈ 9 instructions-lane par octet, pas ≈ 36. La fourchette « natif idéal » devient 10,7–19,4 ms, pas 4,8–10,8 ms (partie C).
3. **Les deux formes de garde legacy que le traducteur sait émettre sont chacune le motif d'un compilateur ouvert différent** (section B3). `legacy_mul` (`lower.rs:5406` dans l'arbre lu, branche `dev`) émet `min(|a|,|b|) == 0 ? 0 : a*b` hors RDNA 4 : c'est mot pour mot une règle NIR, donc RADV devrait déjà en faire un `v_mul_legacy_f32` (non exécuté ici ; suppose que dxil-spirv rend `FMin`/`FAbs` en `fmin`/`fabs` simples). Sur RDNA 4 (et dans la forme d'origine à deux comparaisons) il émet `(a==0 || b==0) ? 0 : a*b` : c'est le motif qu'LLVM amont replie en `fmul.legacy` depuis le 2026-11-25, et LLVM ne replie pas la forme min-abs. Savoir ce que le pilote Windows d'AMD reconnaît est [NV] ; ça se teste en une heure avec RGA.

## A. Matériel

### A1. Xbox Series S et Series X

| | Series S | Series X | Source |
|---|---|---|---|
| GPU | « 4 TFLOPS, 20 CUs @1.565 GHz Custom RDNA 2 GPU » | « 12 TFLOPS, 52 CUs @ 1.825 GHz Custom RDNA 2 GPU » | [V] xbox.com (S), Xbox Wire 2020-03-16 (X) |
| Mémoire | « 10GB GDDR6 128 bit-wide bus » | « 16 GB GDDR6 w/ 320b bus » | [V] idem |
| Bande passante | « 8GB @ 224 GB/s, 2GB @ 56 GB/s. » | « 10GB @ 560 GB/s, 6GB @ 336 GB/s » | [V] idem |
| Puce | [NV] (197 mm² circule, non confirmé) | « 360.45 mm2 », « 7nm Enhanced » | [V] Xbox Wire (X) |
| Cache L2 GPU | [NV] | 5 Mo pour 52 CU actives, 56 physiques | [S] ComputerBase d'après Hot Chips 2020 ; les diapositives font > 10 Mo et n'ont pas pu être lues |
| Infinity Cache | [NV] aucune mention publique trouvée | [NV] | — |

Contrôle de cohérence : 224 Go/s = 128 bits × 14 Gb/s ÷ 8. La mémoire est unifiée : le CPU consomme une part de ces 224 Go/s [M, architecture SoC ; la part n'est pas publiée].

### A2. RX 6700 XT (Navi 22, gfx1031)

| | Valeur | Source |
|---|---|---|
| Compute units | 40 (2 560 « stream processors ») | [S] page produit AMD via extrait de recherche, fiches MSI/Gigabyte ; la page amd.com n'a pas répondu (3 essais) |
| Fréquence | game 2 424 MHz, boost jusqu'à 2 581 MHz (référence) | [S] idem |
| Mémoire | 12 Go GDDR6, bus 192 bits, 16 Gb/s | [S] idem, TechPowerUp, HotHardware |
| Bande passante | 384 Go/s = 192 × 16 ÷ 8 | calcul |
| Infinity Cache | 96 Mo | [S] ; recoupé [V] par Mesa : `l3_cache_size_mb = num_tcc_blocks * (NAVI21 || NAVI22 ? 8 : 4)`, soit 12 blocs × 8 Mo |
| L2 | 3 Mo d'après Mesa (`num_tcc_blocks * 256 KiB`, 12 blocs) | [V] `ac_gpu_info.c` ; le nombre de blocs (12) est déduit du bus 192 bits, pas lu sur une carte |
| L1 | 128 Kio (`l1_cache_size = 128 * 1024` pour GFX10.x) | [V] `ac_gpu_info.c` |
| Cache SMEM (scalaire) | « Measured SMEM cache info … GFX10.3: 128B, 16K » | [V] commentaire `ac_gpu_info.c` |

Caches RDNA 1 publiés par AMD (RX 5700 XT), [V] diapositives « RDNA Architecture » : « Instruction Cache (I$) 32KB per WGP (~2CUs) », « Scalar Cache (K$) 16KB per WGP (~2CUs) », « L0 Cache 2x 16KB per WGP (~2CUs) 128B », « L1 Cache 128KB per shader array », « L2 Cache 4MB ». AMD n'a pas republié ce tableau pour RDNA 2 : I$, K$ et L0 de Navi 22 sont [NV] (les valeurs Mesa ci-dessus recoupent L1 et K$).

### A3. Intérieur d'une compute unit RDNA

Tout ce bloc est [V] sauf mention.

- **SIMD** : 2 SIMD32 par CU, un ALU scalaire par SIMD. Mesa : `num_simd_per_compute_unit = gfx_level >= GFX10 ? 2 : 4`. AMD (GPC 2024) : « SIMD per WGP: 4 » (un WGP ≈ 2 CU). Recoupement : 40 CU × 2 × 32 = 2 560 lanes, le nombre de « stream processors » des fiches.
- **Wave32 natif** : « Native Wave32 with support for Wave64 via dual-issue », « Each SIMD32 issues 1 instruction every cycle », « Vector instruction throughput is 1 every cycle (for Wave32) », « 5 cycles of latency are exposed … Dependency stalls can be filled by other waves ».
- **Wave64** : « Vector instructions of Wave64 execute as 2x Wave32 », « When low or high half of EXEC is 0, that half skips execution ». « Compute and vertex shaders usually as Wave32, pixel shaders usually as Wave64 » (choix du compilateur).
- **Registres adressables par wave** : 256 VGPR (`max_vgpr_alloc = 256`) ; SGPR : s0–s105 plus VCC (LLVM `SGPR_32 = (sequence "SGPR%u", 0, 105), VCC_LO, VCC_HI` ; Mesa `max_sgpr_alloc = 108; /* includes VCC, which can be treated as s[106-107] on GFX10+ */`). Le « 104 SGPR sur 106 » du rapport est cohérent.
- **Les SGPR ne limitent pas l'occupation** : LLVM, « From GFX10 on the SGPR file is large enough that SGPRs never limit occupancy ». Mesa n'applique la limite SGPR que si `gfx_level < GFX10`.
- **Fichier de registres vectoriels** : AMD, « Each SIMD32 has 1024 physical registers / Divided among waves, up to 256 each / Wave64 "counts double" / Examples: 4x Wave32 with 256 VGPRs, 2x Wave64 with 256 VGPRs, 16x Wave32 with 64 VGPRs, 8x Wave64 with 64 VGPRs ». Mesa : `num_physical_wave64_vgprs_per_simd = 512` pour GFX10+ hors Navi 31/32 (768).
- **Emplacements de waves par SIMD** : « In RDNA1, each SIMD has 20 slots available for assigned wavefronts, and RDNA 2 and RDNA 3 have 16 slots per SIMD » (GPUOpen, « Occupancy explained »). Mesa : `max_waves_per_simd = 16` si `gfx_level >= GFX10_3`.
- **LDS** : « 128 kB per workgroup processor », « Up to 64 kB per workgroup ».

**Formule d'occupation (publiée, trois sources concordantes).**

    W = min(16, floor(R / arrondi(V)))        RDNA 2 : R = 1024 en wave32, 512 en wave64

- AMD (GPC 2024, exemple RDNA 3 où R = 1536) : « For max occupancy • Wave32 - 1536 / 16 = 96 VGPR per wave • Wave64 - 1536 / 2 / 16 = 48 VGPR per wave » ; « 1536 / 120 = 12.8, we can assign 12 wavefronts to a SIMD » ; « In practice, VGPRs have allocation granularity greater than 1 ».
- LLVM, `getNumWavesPerEUWithNumVGPRs` : `min(max(TotalNumVGPRs / alignTo(NumVGPRs, Granule), 1), MaxWaves)`.
- Mesa, `radv_get_max_waves` : `physical_vgprs = num_physical_wave64_vgprs_per_simd * (64 / wave_size)` ; sur GFX10.3 `vgprs` est arrondi à 16 en wave32, 8 en wave64 ; `max_simd_waves = MIN2(max_simd_waves, physical_vgprs / vgprs)` ; s'y ajoute une limite LDS.

| VGPR du shader | waves/SIMD wave32 | waves/SIMD wave64 | threads par lane |
|---:|---:|---:|---:|
| ≤ 64 | 16 | 8 | 16 |
| 96 | 10 | 5 | 10 |
| 112 | 9 | 4 | 8–9 |
| 128 | 8 | 4 | 8 |
| 256 | 4 | 2 | 4 |

Donc `39f0e9aeb156a61c` (64 → 256) passe de 16 à 4 threads par lane, `6697dff15287e544` (112 → 256) de 8–9 à 4. Le bit wave32 et le nombre de VGPR console sont dans l'enregistrement FSSM que `crates/larp-shader/src/native.rs` lit déjà : l'occupation console se calcule exactement par programme.

AMD sur l'effet : « Additional threads are needed on both GCN and RDNA to hide memory latency / Unless you can fill the wait with ALU (this is extremely rare) » ; « 256 threads / WGP often reach >90% ALU utilization in practice » ; mais aussi « Does better occupancy mean better performance? No, it will only improve performance if the GPU can use the occupancy to hide latency » et « In memory bound scenarios, increasing occupancy might thrash the caches ». L'occupation ne se convertit donc pas mécaniquement en temps : il faut la mesurer (RGP).

Hypothèse à tester, non démontrée : la taille du code. I$ = 32 Kio par WGP (chiffre RDNA 1). Les 18 shaders de calcul du rapport font en moyenne ~11 000 instructions côté console et ~30 000 côté hôte ; à 4–8 octets l'instruction, le code hôte dépasse 100 Kio par shader. AMD met en garde : « Code bloat (mind the I$ size!) ».

### A4. Radeon GPU Analyzer et Radeon GPU Profiler

**RGA** (licence MIT, [V] README et API GitHub ; dernière version 2.15 du 2026-10-06).

- Modes DirectX : Windows uniquement. [V] source `kc_parse_cmd_line.cpp` : l'aide DX12/DX11/DXR est sous `#if _WIN32`. Linux (Ubuntu 24.04) a les modes Vulkan, Vulkan hors ligne, OpenCL, OpenGL, analyse binaire.
- **DX12 hors ligne, sans carte ni pilote AMD** : [V] notes de version 2.6 : « You can now compile DXR and DX12 shaders and pipelines on machines that do not have an installed AMD card or driver by adding the new --offline command line switch … The tool ships with the latest released AMD DXR/DX12 driver at the time of the tool's release ». `--amdxc` : « force RGA to load amdxc64.dll from a specific location … also works on machines which do not have an AMD DXR/DX12 driver installed ».
- Cible : `-c gfx1031`. [V] 2.4.2 : « Added support for gfx1031 (RX 6700 XT) in Vulkan, DX12, DXR, DX11 and OpenGL modes » ; 2.6.1 : « DX12/DXR offline modes now support up to gfx1035 ».
- Entrées utiles ici : `--cs-blob` (« Full path to compiled DXBC or DXIL binary where compute shader is found »), `--rs-bin`, `--gpso`, `--autogen-dir`. Compilation d'un seul shader DX12 depuis 2.9.1.
- Sorties : `--isa`, `-a/--analysis`, `--livereg` (VGPR), `--livereg-sgpr` (depuis 2.9), `--cfg`, `--cfg-i`, `--elf-dis`, `--parse-isa` (CSV par instruction), `-b` (ELF).
- Colonnes du CSV `--analysis`, [V] `kc_utils.cpp` : `DEVICE`, `SCRATCH_MEM`, `THREADS_PER_WORKGROUP`, `WAVEFRONT_SIZE`, `AVAILABLE_LDS_BYTES`, `USED_LDS_BYTES`, `AVAILABLE_SGPRs`, `USED_SGPRs`, `SGPR_SPILLS`, `AVAILABLE_VGPRs`, `USED_VGPRs`, `VGPR_SPILLS`, `AVAILABLE_AGPRs`, `USED_AGPRs`, `CL_WORKGROUP_{X,Y,Z}_DIMENSION`, `ISA_SIZE`. Pas de nombre d'instructions : il se compte dans `--isa` ou `--parse-isa`.
- Format `--livereg`, [V] article GPUOpen : numéro de ligne, nombre de VGPR vivants, un symbole par registre ; dernière ligne « Maximum # VGPR used …, # VGPR allocated: … ».
- Indice sur le compilateur D3D12 : 2.6, « DX12 mode: you can now extract AMDIL disassembly for DX12 compute and graphics shaders ». Le chemin D3D12 du pilote passe donc par AMDIL, que LLPC n'a pas.
- Le mode Vulkan hors ligne (`-s vk-spv-offline`, Windows et Linux) utilise LLPC depuis 2.7.1 : « New Vulkan offline compiler, using AMD's LLVM-based pipeline compiler ». Le README prévient qu'il est moins fidèle que le pilote réel.
- [NV] que `--offline` fonctionne sur un runner Windows GitHub sans GPU (il faut un périphérique D3D12 ; WARP suffit-il ?). À essayer.
- Attention à la version du compilateur : depuis Adrenalin 25.10.2, RDNA 1/2 ont une branche de pilote séparée [S, presse nov. 2025]. Le `amdxc64.dll` embarqué dans RGA peut différer de celui du joueur ; `--amdxc <dll du pilote installé>` lève le doute.

**Compilateur hors ligne officiel de Microsoft/AMD (trouvé en cours de route, important).** Advanced Shader Delivery fournit un plugin de compilation AMD utilisable sans carte :

- [V] spécification Microsoft : « a DDI for IHVs to supply a compiler plugin dll for compilation of D3D12 Pipeline State Objects and D3D12 State Objects without a physical adapter present » ; « Compiler plugins must be usable without a hardware adapter present to support cloud compilation ». API : `D3D12CreateCompilerFactory`, `ID3D12CompilerFactory::EnumerateAdapterFamilies`, `ID3D12Compiler::CompilePipelineState` ; outil `D3D12StateObjectCompiler.exe` (`compile`, `replay`, `list`).
- [V] GPUOpen : paquet NuGet `AMD.ASDCompilerPlugin` (`amdxc_compiler.dll`, version 32.0.32029.2010 en novembre 2026), « Supports AMD RDNA through RDNA 4 architecture GPUs », compile sur un « x64 Windows PC or server » sans GPU. Commande citée : `D3D12StateObjectCompiler.exe list --plugin .\<path to>\amdxc_compiler.dll`.
- Sortie : une base SQLite (PSDB) de code objet. Statistiques : « in an opaque IHV dependent way ». [NV] qu'on puisse en tirer ISA ou compteurs de registres.
- Livraison aux joueurs : « Currently only available for games played in the XBOX App on PC » [V, Microsoft, sept. 2026]. Une application hors magasin ne peut donc pas aujourd'hui faire consommer un PSDB par le pilote, sauf le chemin « local testing » évoqué par AMD, dont les conditions sont [NV].

**RGP** ([V] manuel GPUOpen) : D3D12 et Vulkan ; Windows 11, Ubuntu 24.04 (Vulkan seulement) ; RX 5000 à 9000. Capture par le Radeon Developer Panel. Par évènement et par étage : colonnes VGPR/SGPR (« The value in parentheses is the number of registers that have been allocated »), LDS, « The Occupancy column refers to the Theoretical wavefront occupancy for the shader », « Color by limiting factor ». **Instruction timing** : « shows the average issue latency of each instruction of a single shader » ; « generated using hardware support on AMD RDNA and GCN GPUs » ; « does not require recompilation of shaders or insertion of any instrumentation » ; limite : « Only waves executed by a single shader engine contribute ». Qu'il s'attache à n'importe quelle application D3D12 non modifiée : [M] oui (le panneau passe par le pilote), non cité dans les pages lues.

## B. Architectures alternatives

Les coûts sont des **estimations** en personnes-semaines (ps), non des mesures.

### B1. Backend Vulkan sous Windows avec le pilote AMD

- [V] README AMDVLK : « Notably, AMD's closed-source Vulkan driver currently uses a different pipeline compiler, which is the major difference between AMD's open-source and closed-source Vulkan drivers. » Le compilateur du pilote Vulkan Windows n'est donc pas LLPC ; lequel c'est, et s'il est partagé avec le pilote D3D12 : [NV], aucune déclaration publique trouvée.
- AMDVLK est abandonné ([V] README : « This project is discontinued ») ; LLPC et le fork LLVM d'AMD sont archivés depuis 2025-04-29 [V, API GitHub].
- `amdllpc` existe pour mesurer LLPC hors ligne. [V] `llpc/docs/amdllpc.md` : `amdllpc [<options>...] [<input_file[,entry_point]>...]`, entrées `.spv`, `.spvasm`, `.pipe`, GLSL ; options `-gfxip=<major.minor.step>`, `-o=<fichier ELF>`, `-v` (sorties de débogage, désassemblage compris), `-emit-llvm`, `-vgpr-limit`, `-sgpr-limit`, `-auto-layout-desc`. Les tests du dépôt utilisent `amdllpc -filetype=asm -o - -gfxip=10.3 x.pipe`. `gfx1031`/Navi22 figure dans `lgc/state/TargetInfo.cpp`. Construction autonome : `cmake -G Ninja -B build` dans `llpc/`, « pretty much has the same requirements as an LLVM build ». Linux documenté ; macOS [NV]. Non construit ici.
- Faisabilité Windows : oui techniquement, mais c'est réécrire `larp-gpu` (D3D12 → Vulkan) et ajouter DXIL → SPIR-V. Bénéfice inconnu tant qu'on ne sait pas ce que produit le compilateur Vulkan fermé.
- **Expérience préalable, une journée, sur la carte du propriétaire** : convertir 5 shaders lourds avec `dxil-spirv`, puis comparer `rga -s vulkan` (pilote réel) et `rga -s dx12` sur instructions, VGPR, débordement. Si Vulkan n'est pas nettement meilleur, abandonner.
- Linux/RADV : c'est le chemin vkd3d-proton ; voir B2 et B5.
- Coût : 16–30 ps (estimation). Verdict : faisable, non justifié sans l'expérience ci-dessus.

### B2. RADV/ACO comme instrument de mesure hors ligne (CI sans matériel)

Chaîne vérifiée pièce par pièce dans les sources, **non exécutée de bout en bout ici**.

1. `dxil-spirv <entrée> --output x.spv` ([V] `print_help` ; options `--ssbo-srv`, `--ssbo-uav`, `--bindless`, `--root-constant …`, `--raw-llvm`, `--validate`, `--asm`, `--glsl`). Licence MIT, « No external dependencies apart from the submodules », CMake standard.
2. `fossilize-synth --comp x.spv --output x.foz` ([V] options `--vert … --comp`, `--output`, `--spec`).
3. `fossilize-replay --enable-pipeline-stats stats.csv x.foz` ([V] option présente).
4. Pilote sans matériel :
   - Mesa ≥ 26.0 : `LD_PRELOAD=$prefix/lib/libamdgpu_noop_drm_shim.so AMDGPU_GPU_ID=navi21`. [V] `src/amd/drm-shim/README.md` : « This implements the minimum of the amdgpu kernel driver. The submit ioctl is stubbed out ». Périphériques listés dans `amdgpu_devices.c` : navi10, **navi21** (GFX10.3), vangogh, rembrandt, navi31… **pas navi22** ; navi21 a le même `gfx_level` et le même jeu d'instructions.
   - Mesa ≤ 25.3 : `RADV_FORCE_FAMILY` (« create a null device to compile shaders without a AMD GPU »). Retiré en 26.0 : `AMD_FORCE_FAMILY=<family> has been removed. Please use AMDGPU drm-shim now.` Que l'ancienne table acceptait `navi22` : [NV].
5. Statistiques : `RADV_DEBUG=shaderstats` (« dump shader statistics »), `RADV_DEBUG=shaders,asm,cs` pour le désassemblage, ou `VK_KHR_pipeline_executable_properties`. Champs [V] `src/util/shader_stats.xml` : SGPRs, VGPRs, Spilled SGPRs, Spilled VGPRs, Code size, LDS size, Scratch size, **Subgroups per SIMD (MaxWaves)**, Instructions, Copies, Branches, **Latency** (« Issue cycles plus stall cycles »), **Inverse Throughput** (« Estimated busy cycles to execute one wave »), VMEM/SMEM Clause, Pre-Sched SGPRs/VGPRs, VALU, SALU, VMEM, SMEM, VOPD.

Preuve que ça tourne en CI : la CI de Mesa définit `radv-fossils` avec exactement `LD_PRELOAD=…/libamdgpu_noop_drm_shim.so` puis `AMDGPU_GPU_ID="NAVI21" ./install/fossilize-runner.sh` ([V] `src/amd/ci/gitlab-ci.yml` ; tâche actuellement désactivée, « disabled due to broken job (no git in container) »). Un runner Linux GitHub Actions convient en principe : RADV avec ACO se construit sans LLVM [M].

Pas d'outil autonome : `src/amd/compiler/tests` sont des tests unitaires d'IR, pas un pilote SPIR-V ; `radv_shader_info` est un fichier source, pas un binaire [V, arborescence].

Limites : (a) ça mesure ACO, pas le compilateur Windows ; le rapport note déjà que `LARP_UNIFORM_LOADS` est plus lent sous Windows, donc les deux divergent. (b) La disposition des descripteurs que `dxil-spirv` produit en ligne de commande n'est pas celle de D3D12 natif. C'est un garde-fou de régression (deltas d'instructions, VGPR, débordement, MaxWaves), pas un prédicteur absolu.

Compléments côté Windows, pour avoir le vrai compilateur en CI : `rga -s dx12 --offline -c gfx1031 --cs-blob …` sur un runner Windows (A4, [NV] sans GPU), ou le plugin ASD (A4).

Coût : 1–2 ps pour la chaîne RADV ; 0,5–1 ps pour l'essai RGA hors ligne (estimations). Verdict : faisable, Linux en CI, meilleur rapport valeur/coût de la liste.

### B3. Le produit « legacy » (0 × x = 0) : qui le reconnaît

- **NIR (RADV)**, [V] `nir_opt_algebraic.py`, section « Optimize open-coded fmulz » :
  - `(('fmul@32(nsz)', ('bcsel', ('feq', b, 0.0), 0.0, 'ma'), ('bcsel', ('feq', a, 0.0), 0.0, 'mb')), ('fmulz', 'ma', 'mb'), has_fmulz)` soit `(b==0 ? 0 : a) * (a==0 ? 0 : b)` ;
  - variantes avec `fneu`, avec `b2f`, et `a * (a==0 ? 0 : b)` quand `b` est une constante non nulle ;
  - `(('bcsel', ('feq', ('fmin', ('fabs', a), ('fabs', b)), 0.0), 0.0, ('fmul@32', 'ma', 'mb')), ('fmulz', 'ma', 'mb'), has_fmulz)` soit `min(|a|,|b|)==0 ? 0 : a*b` (sans exigence `nsz`) ;
  - équivalents `ffmaz` pour `fma`.
  - `ac_nir.c` : `options->has_fmulz = true` ; ACO : `case nir_op_fmulz: … aco_opcode::v_mul_legacy_f32`.
- **LLPC**, [V] `lgc/lowering/LowerMulDx9Zero.cpp` : « Replace mul with amdgcn_fmul_legacy intrinsic when detect patterns like: ((b==0.0 ? 0.0 : a) * (a==0.0 ? 0.0 : b)) », comparaison `FCMP_OEQ`, f32 seulement ; idem `fma` → `amdgcn_fma_legacy`. Ajouté en 2024 à la demande de DXVK (issue AMDVLK 346, `d3d9.floatEmulation = Strict`).
- **LLVM amont**, [V] `AMDGPUCodeGenPrepare.cpp`, commit 0ca43459bd du 2026-11-25 (PR 229357) : « select (X == 0 || Y == 0), +0.0, (X * Y) -> fmul_legacy(X, Y) » ; forme inversée `select (X != 0 && Y != 0), X * Y, +0.0` ; `X * X` avec une seule comparaison ; prédicats `FCMP_OEQ` (ou `FCMP_UNE` inversé), le `fmul` doit avoir un seul usage, f32 seulement, `fabs`/`fneg` tolérés. Avant cette date, LLVM ne formait `FMUL_LEGACY` que depuis l'intrinsèque ou `fpow` ; `InstCombine` ne fait que le simplifier dans l'autre sens.
- **Pilote Windows D3D12** : [NV]. C'est un autre compilateur (A4, B1).

Correspondance avec le traducteur (`legacy_mul`, `lower.rs:5406`, lu dans l'arbre) :

| Forme émise | NIR/RADV | LLPC | LLVM amont ≥ 2026-11-25 |
|---|---|---|---|
| `select(fcmp oeq(fmin(fabs a, fabs b), 0), 0, a*b)` (défaut hors RDNA 4) | oui attendu (règle min-abs) | non | non (le pli exige un `or`/`and` de deux `fcmp`, ou un seul `fcmp` pour `x*x`) |
| `select(or(fcmp oeq a,0 ; fcmp oeq b,0), 0, a*b)` (RDNA 4, forme d'origine) | non | non | oui |
| `(b==0 ? 0 : a) * (a==0 ? 0 : b)` (forme DXVK, non émise aujourd'hui) | oui | oui | non |

Aucune forme ne couvre les trois. Le choix de forme doit donc dépendre de l'hôte, ce que `host_is_rdna4()` fait déjà pour une autre raison. **Expérience d'une heure** : compiler les trois formes avec `rga -s dx12 -c gfx1031` (et `--amdxc` pointant sur le pilote installé) et chercher `v_mul_legacy_f32` dans l'ISA. Enjeu chiffré par le rapport : jusqu'à −12,7 % d'instructions sur les shaders de calcul, en restant exact. Réserve : les règles NIR avec `(nsz)` ne s'appliquent que si le produit n'est pas marqué comme préservant le signe de zéro ; la règle min-abs n'a pas cette condition.

Coût : 0,5 ps (estimation). Verdict : faisable partout ; gain certain sur RADV, inconnu sous Windows jusqu'au test.

### B4. Lectures de tampons en lecture seule à adresse uniforme

- **ACO**, [V] `ac_nir_lower_mem_access_bit_sizes.c`, `set_smem_access_flags` : une lecture `load_ubo`, `load_ssbo`, `load_push_constant`, `load_global(_constant)`, `load_constant` passe en SMEM si `!intrin->def.divergent` et `reorder = nir_intrinsic_can_reorder(intrin) || ((access & ACCESS_NON_WRITEABLE) && !(access & ACCESS_VOLATILE))`. Puis `load_buffer` émet `s_buffer_load_dword` si `ACCESS_SMEM_AMD`, MUBUF sinon. `visit_load_ubo` force `ACCESS_CAN_REORDER`. Donc : **UBO uniforme → toujours scalaire ; SSBO uniforme → scalaire si le tampon est `NonWritable`**. Aucun CBV n'est nécessaire.
- **LLPC**, [V] `LowerBufferOperations.cpp` : `if (isInvariant && !isDivergentDesc && accessSizeAllowed && (!indexValue || isa<ConstantInt>(indexValue) || !isDivergentPtr))` → `amdgcn_s_buffer_load`, sinon `amdgcn_raw_buffer_load`/`struct_buffer_load`. `isInvariant` vient du descripteur lecture seule (UBO, ou `NonWritable`).
- **dxil-spirv**, [V] sortie de référence `srv-raw-buffer.ssbo.frag` : un `ByteAddressBuffer` SRV devient `restrict readonly buffer` (SSBO `NonWritable`), un `cbuffer` devient `uniform` (UBO). Sans `--ssbo-srv`, les tampons bruts sont des texel buffers, qui ne passent pas en SMEM. vkd3d-proton active le chemin SSBO par `VKD3D_BINDLESS_RAW_SSBO` selon l'alignement.
- Le verrou commun est l'**analyse de divergence**, pas le type de liaison : l'adresse doit être prouvée uniforme. Une valeur scalaire console portée par un phi sous flot de contrôle divergent devient divergente pour le compilateur [M pour le cas général ; LLPC le dit pour les descripteurs : « phi nodes of buffer pointers are very often divergent, but the descriptor part is actually uniform »].
- **Pilote Windows D3D12** : [NV]. Seul indice, la mesure du rapport (`LARP_UNIFORM_LOADS` plus lent sur RX 6950 XT).

Conséquence : lier les constantes en vrais CBV ne changerait rien sur RADV (déjà scalaire si lecture seule et uniforme) ; sous Windows c'est une expérience RGA (`cbufferLoadLegacy` contre `rawBufferLoad` à adresse constante, compter `s_buffer_load_dword` et `s_load_dword`). Coût : 1–2 ps (estimation). Verdict : faisable, gain inconnu sous Windows.

### B5. Passe-plat RDNA 2 → RDNA 2

**Windows : aucune interface publique pour remettre de l'ISA au pilote AMD.**

- `CachedPSO` / `ID3D12PipelineLibrary` : [V] Microsoft, « This cached PSO contains data specific to the hardware, driver, and machine that it was retrieved from … The rest of the data in the PSO needs to still be valid, and needs to match the cached PSO, otherwise E_INVALIDARG might be returned » ; changement de pilote → `D3D12_ERROR_DRIVER_VERSION_MISMATCH`, autre GPU → `D3D12_ERROR_ADAPTER_NOT_FOUND`. Format du blob : non documenté. Contrôles internes d'AMD (hachages, clés) : [NV].
- Cache de pipelines Vulkan : [V] VUID-VkPipelineCacheCreateInfo-initialDataSize-00769, « pInitialData must have been retrieved from a previous call to vkGetPipelineCacheData » ; données incompatibles → cache vide.
- `VK_KHR_pipeline_binary` : la clé globale « may depend on state which is only known at device creation time » ; la spécification ne demande pas au pilote de valider le contenu. Support par le pilote Vulkan Windows d'AMD : [NV]. Dans RADV, la clé est `blake3(cache_uuid, device->cache_hash)` [V].
- Advanced Shader Delivery (A4) est la seule voie officielle de code précompilé, mais le code sort du compilateur AMD, pas du nôtre, et la livraison est réservée à l'app Xbox.
- **Forger un blob n'est pas praticable.** Il faudrait rétro-concevoir un format fermé qui change avec chaque pilote, reproduire l'ABI interne d'AMD (registres utilisateur, métadonnées de pipeline, relocations), et tout casse à chaque mise à jour, sans diagnostic autre qu'un écran noir ou une perte de périphérique. Côté licence, le CLUF AMD interdit de décompiler, rétro-concevoir ou désassembler le logiciel « except as allowed by applicable law » [S : extrait de recherche, la page amd.com n'a pas répondu]. Fournir une entrée que l'API interdit explicitement sort du contrat de l'API.

**Linux : un fork de Mesa peut en principe accepter du code GFX10 brut**, puisque RADV fabrique lui-même les binaires et l'état des registres. Ce qui diffère et qu'il faudrait réconcilier :

- registres utilisateur : RADV choisit sa propre disposition (`radv_shader_args.c`) ; le code console attend la sienne, décrite dans l'enregistrement FSSM (« user SGPRs », « base register », « first user-data dword ») ;
- tables de descripteurs : les formats de descripteurs tampon/image/échantillonneur sont ceux du matériel [M], mais les tables, leurs adresses GPU et leurs pas sont ceux de la console ;
- adressage : le code console lit des pointeurs sans bornes ; il faut reproduire son espace d'adresses GPU ou réécrire les adresses ;
- état de pipeline : `SPI_PS_INPUT_CNTL`, `DB_SHADER_CONTROL`, exports par MRT à patcher (l'enregistrement en contient), NGG, tessellation ;
- jeu d'instructions : que l'ISA des consoles soit strictement celui de gfx103x (pas d'opcode propre) est [NV] publiquement ;
- et surtout le reste de la couche : `larp` parle D3D12, donc il faut d'abord un backend Vulkan (B1) ou une extension privée traversant Wine.

Coût : 25–50 ps (estimation), Linux seulement, fork à maintenir. C'est la seule architecture où l'inflation de code vaut 1,0 par construction. Verdict : Windows non ; Linux faisable en principe, très cher.

### B6. Super-optimisation hors ligne

- Précédents d'outillage [M sauf mention] : `spirv-opt -O` ; caches de shaders de Mesa ; pré-compilation Steam/Fossilize en tâche de fond ; ubershaders de Dolphin ; recompilateurs de Xenia, RPCS3, yuzu/Ryujinx (traduction, pas de recherche guidée par le temps GPU). ACO est développé contre des statistiques statiques sur fossil-db, pas contre des temps.
- Recherche [S, extraits] : Crawford et O'Boyle (IEEE 2018) rapportent jusqu'à 45 % de gain d'optimisations hors ligne sur un shader GFXBench et des effets qui « vary drastically depending on which GPU is used » ; la compilation itérative donnerait 4–13 % sur des shaders complexes.
- Aucun précédent trouvé de couche de traduction qui choisit automatiquement une variante au temps GPU mesuré : [NV].
- Ce qu'il faudrait : (1) des variantes par programme derrière des drapeaux (forme de la garde legacy, chargements groupés, sortie de boucle, f16 natif) ; (2) une scène rejouable de façon déterministe ; (3) le temps par programme (`LARP_CARD_TIMES` existe), en alternance A/B, médianes, le bruit étant de ~3 FPS d'après le rapport ; (4) une table (hash du programme, famille GPU, version du pilote) → variante, invalidée quand le pilote change ; (5) un filtre statique préalable (RGA ou RADV : rejeter toute variante qui augmente VGPR ou débordement). RGP « instruction timing » sert au diagnostic manuel, pas à l'automatisation.

Coût : 3–6 ps (estimation). Verdict : faisable ; le gain est borné par la qualité des variantes, pas par le mécanisme.

### B7. Spécialisation par famille de GPU

- vkd3d-proton, [V] source : 13 tests sur l'identifiant de vendeur et 41 sur `VK_DRIVER_ID_*` dans `libs/vkd3d`, un fichier `device_workarounds.c`, et des bizarreries par shader/application (`VKD3D_SHADER_QUIRK_FORCE_MAX_WAVE32`, `…_FORCE_MIN_WAVE32` « (Intel) », `…_FORCE_NOCONTRACT_MATH`, `…_DISABLE_OPTIMIZATIONS`). Le README recommande RADV pour AMD et précise que les builds Windows servent à tester, « not to run real applications ».
- DXVK : `d3d9.floatEmulation` vaut `Strict` par défaut seulement là où le pilote sait replier le motif [V, issue AMDVLK 346 : « Radv and now also nvk have code to optimize for this and so will both use Strict out of the box »]. C'est exactement le cas de figure de B3 : la forme émise dépend du pilote.
- Mesa : `00-radv-defaults.conf` par application [V, arborescence]. FEX/box64 : détection de capacités CPU à l'exécution [M].
- La couche fait déjà une sonde de démarrage pour f16 natif (rapport §4).
- Pièges : matrice de test multipliée ; un pilote mis à jour change le meilleur choix en silence (branche séparée RDNA 1/2 depuis fin 2025) ; clé de cache à étendre (famille + version du pilote) ; divergences de rendu entre familles difficiles à reproduire. Préférer des sondes de capacité à des tables de modèles.

Coût : 1–2 ps de plomberie (estimation), puis coût récurrent de validation. Verdict : faisable.

## C. Modèle Roofline avec les chiffres vérifiés

Hypothèses, toutes à garder en tête :

- H1. Débit ALU crête = lanes × fréquence, une instruction vectorielle par cycle et par SIMD32 (AMD : « Each SIMD32 issues 1 instruction every cycle »). C'est une borne haute : elle suppose des waves pleines, assez de waves par SIMD, aucun blocage.
- H2. Bande passante = débit DRAM nominal. Borne haute aussi. Elle ignore les caches (la carte a 96 Mo d'Infinity Cache, la console aucun connu) et le partage avec le CPU sur console.
- H3. La console utilise tout son GPU pendant 33,3 ms (plafond 30 FPS du titre). Non mesuré. Si elle a de la marge, tous les temps ci-dessous baissent d'autant.
- H4. Même travail graphique des deux côtés (résolution et réglages du profil Series S). Non vérifié.
- H5. La traduction multiplie les instructions par k = 2,3 (estimation du rapport) sans changer le trafic mémoire hors cache.

| | lanes | f | P_alu (instr-lane/s) | BW | point de bascule (instr-lane/octet) |
|---|---:|---:|---:|---:|---:|
| Series S | 1 280 | 1,565 GHz | 2,00 × 10¹² | 224 Go/s | 8,9 |
| RX 6700 XT, game | 2 560 | 2,424 GHz | 6,21 × 10¹² | 384 Go/s | 16,2 |
| RX 6700 XT, boost | 2 560 | 2,581 GHz | 6,61 × 10¹² | 384 Go/s | 17,2 |
| Series X (référence) | 3 328 | 1,825 GHz | 6,07 × 10¹² | 560 Go/s | 10,8 |

Recoupement avec les chiffres officiels : TFLOPS = lanes × 2 × f, soit 4,01 (S), 12,15 (X), 13,2 (6700 XT boost). Le modèle de lanes est donc le bon.

Rapports carte/console : ALU ×3,10 (game) à ×3,30 (boost) ; mémoire ×1,71.

Temps d'un travail de N instructions-lane et B octets : `t ≥ max(k·N / P_alu, B / BW)`. Soit I = N/B l'intensité du travail console.

| Intensité console I | Régime console | Régime carte avec k = 2,3 | Accélération carte/console | Image si console = 33,3 ms |
|---|---|---|---:|---:|
| I > 8,9 | ALU | ALU | 3,10 / 2,3 = 1,35 | 24,7 ms |
| 7,0 < I < 8,9 | mémoire | ALU | 12,0 / I, entre 1,35 et 1,71 | 19,4–24,7 ms |
| I < 7,0 | mémoire | mémoire | 1,71 | 19,4 ms |

Sans inflation (k = 1) : 10,7 ms si tout est limité par l'ALU, 19,4 ms si tout est limité par la mémoire.

Ce que ça implique :

1. **L'inflation ne coûte que dans le régime ALU.** Un passage limité par la mémoire absorbe gratuitement jusqu'à 16,2 / I fois plus d'instructions. Avec k = 2,3, tout travail console d'intensité supérieure à 7,0 devient limité par l'ALU sur la carte : la traduction pousse la carte du mauvais côté du toit.
2. **Borne basse du modèle : 19,4–24,7 ms** avec k = 2,3. L'observé est 28–36 ms. Les 4–16 ms d'écart ne sont pas de l'inflation d'instructions : passes ajoutées, trous de file, pression VRAM, occupation perdue (ci-dessous), écarts à H3/H4.
3. **Budget 60 FPS (16,67 ms, accélération ×2 requise sous H3).** Régime ALU : k ≤ 1,55 tout compris. Régime mémoire : ×1,71 < ×2, donc **hors d'atteinte par la DRAM seule quel que soit k** ; il faut que l'Infinity Cache absorbe une part du trafic ou que la console ait de la marge. Le « ~10 ms en natif » du rapport est l'extrémité optimiste (tout ALU) de la fourchette 10,7–19,4 ms.
4. Le classement par régime se mesure : pour chaque programme lourd, instructions-lane exécutées (compte d'instructions × lanes actives) contre octets lus. À défaut, RGP « instruction timing » montre si la latence est sur les `s_waitcnt` (mémoire) ou répartie (ALU).

**VGPR et masquage de latence.** Avec W waves résidentes par SIMD (A3) et un shader qui alterne a cycles de calcul et m cycles d'attente mémoire, l'utilisation du SIMD est au mieux `U ≈ min(1, W·a / (a + m))` (modèle simplifié, pas une formule AMD). Passer de 64 à 256 VGPR divise W par 4 (16 → 4 en wave32, 8 → 2 en wave64). Pour a = 10, m = 100 (valeurs illustratives) : W = 8 donne U ≈ 0,73, W = 2 donne U ≈ 0,18. Deux effets aggravants : le débordement ajoute des accès mémoire (m et N montent ensemble), et moins de waves résidentes signifie aussi moins de candidats pour remplir les 5 cycles de latence de dépendance. Réserve d'AMD : plus d'occupation peut aussi dégrader en régime limité par la mémoire. À mesurer dans RGP (occupation théorique, facteur limitant, timing par instruction) sur `39f0e9aeb156a61c` et `6697dff15287e544`.

## D. Non vérifié

- Compilateur de shaders du pilote D3D12 Windows d'AMD, et s'il est partagé avec le pilote Vulkan Windows. Aucune déclaration publique ; seul indice, la sortie AMDIL de RGA.
- Présence dans le pilote Windows du pli `fmul.legacy` (LLVM, 2026-11-25) ou de tout autre motif legacy.
- Traitement CBV contre SRV brut (scalaire ou vectoriel) par le pilote Windows.
- Contrôles de validité internes des blobs `CachedPSO` d'AMD ; support de `VK_KHR_pipeline_binary` par le pilote Vulkan Windows.
- Fiche AMD de la RX 6700 XT lue directement (amd.com sans réponse) ; les valeurs viennent de fiches partenaires et de la presse, toutes concordantes.
- Texte exact de la clause du CLUF AMD (même raison).
- Diapositives Hot Chips 2020 de la Series X (fichier trop gros) ; caches et taille de puce de la Series S ; part de la bande passante prise par le CPU console.
- I$, K$ et L0 de RDNA 2 (AMD ne les a publiés que pour RDNA 1).
- Identité stricte entre l'ISA des consoles et gfx103x.
- `rga --offline` et le plugin ASD sur un runner Windows sans GPU ; possibilité d'extraire ISA ou statistiques d'un PSDB ; consommation d'un PSDB par une application hors app Xbox.
- Construction de `amdllpc` sur macOS ; `RADV_FORCE_FAMILY=navi22` sur Mesa ≤ 25.3.
- La chaîne dxil-spirv → fossilize → RADV drm-shim de bout en bout (chaque maillon est vérifié dans les sources, l'ensemble n'a pas été exécuté).
- Que RGP s'attache sans modification à `larp.exe`.
- Précédent de sélection automatique de variantes de shaders au temps GPU mesuré dans une couche de traduction.

## Sources

Matériel
- https://www.xbox.com/en-us/consoles/xbox-series-s (spécifications Series S)
- https://news.xbox.com/en-us/2020/03/16/xbox-series-x-tech/ (spécifications Series X)
- https://www.computerbase.de/2020-08/xbox-series-x-hot-chips/ (L2 5 Mo, 52/56 CU)
- https://amd.com/en/products/graphics/desktops/radeon/6000-series/amd-radeon-rx-6700-xt.html (extrait de recherche seulement)
- https://us.msi.com/Graphics-Card/Radeon-RX-6700-XT-12G , https://hothardware.com/reviews/amd-radeon-rx-6700-xt-gpu-review , https://techpowerup.com/review/amd-radeon-rx-6700-xt/2.html (extraits)
- https://gpuopen.com/download/RDNA_Architecture_public.pdf (AMD, « RDNA Architecture » : SIMD32, 1024 registres, wave64, caches, LDS)
- https://gpuopen.com/presentations/2024/GPC24_Occupancy_explained.pdf et https://gpuopen.com/learn/occupancy-explained/ (F. Guthmann, AMD : occupation, 16 emplacements, 1536 / VGPR)
- https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/amd/common/ac_gpu_info.c (waves par SIMD, VGPR physiques, caches, `max_gflops`)
- https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/amd/vulkan/radv_shader.c (`radv_get_max_waves`)
- https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AMDGPU/Utils/AMDGPUBaseInfo.cpp (`getNumWavesPerEUWithNumVGPRs`, SGPR)
- https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AMDGPU/SIRegisterInfo.td (SGPR0–105)

Outils AMD et Microsoft
- https://github.com/GPUOpen-Tools/radeon_gpu_analyzer (README ; `source/radeon_gpu_analyzer_cli/kc_parse_cmd_line.cpp` ; `kc_utils.cpp`) et /releases (2.4.2, 2.6, 2.6.1, 2.7.1, 2.9, 2.9.1, 2.15)
- https://gpuopen.com/learn/live-vgpr-analysis-radeon-gpu-analyzer/
- https://gpuopen.com/manuals/rgp_manual/ et /events_windows/
- https://microsoft.github.io/DirectX-Specs/d3d/ShaderCompilerPlugin.html
- https://gpuopen.com/advanced-shader-delivery-compiler/
- https://devblogs.microsoft.com/directx/advanced-shader-delivery-is-available-now-across-hardware
- https://devblogs.microsoft.com/directx/agilitysdk-1-620-retail-and-1-722-preview/
- https://developer.microsoft.com/games/articles/2026/09/prepare-your-game-for-advanced-shader-delivery-asd/
- https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_cached_pipeline_state
- https://www.tomshardware.com/pc-components/gpu-drivers/amd-clarifies-its-clarifications-on-controversial-rdna-1-and-2-driver-note-company-will-continue-game-optimization-support-after-all (branche de pilote RDNA 1/2)
- https://www.amd.com/en/legal/eula/amd-software-eula.html (extrait de recherche seulement)

Compilateurs ouverts
- https://github.com/GPUOpen-Drivers/AMDVLK (README : compilateur différent dans le pilote fermé ; projet abandonné) et /issues/346 (motif D3D9 de DXVK)
- https://github.com/GPUOpen-Drivers/llpc : `llpc/docs/amdllpc.md`, `lgc/lowering/LowerMulDx9Zero.cpp`, `lgc/lowering/LowerBufferOperations.cpp`, `lgc/state/TargetInfo.cpp`
- https://github.com/llvm/llvm-project/pull/229357 et `llvm/lib/Target/AMDGPU/AMDGPUCodeGenPrepare.cpp` (`foldSelectToFMulLegacy`), `AMDGPUInstCombineIntrinsic.cpp`
- Mesa : `src/compiler/nir/nir_opt_algebraic.py` (fmulz), `src/amd/common/nir/ac_nir.c`, `src/amd/common/nir/ac_nir_lower_mem_access_bit_sizes.c` (SMEM), `src/amd/compiler/instruction_selection/aco_select_nir_intrinsics.cpp` et `aco_select_nir_alu.cpp`, `src/amd/compiler/aco_statistics.cpp`, `src/util/shader_stats.xml`, `src/amd/vulkan/radv_pipeline.c`, `src/amd/vulkan/radv_pipeline_binary.c`, `src/amd/drm-shim/README.md`, `src/amd/common/amdgpu_devices.c`, `src/amd/ci/gitlab-ci.yml`, `docs/envvars.rst` (branches 25.3 et main), sous https://gitlab.freedesktop.org/mesa/mesa
- https://github.com/HansKristian-Work/dxil-spirv (`dxil_spirv.cpp`, `reference/shaders/resources/srv-raw-buffer.ssbo.frag`, README)
- https://github.com/HansKristian-Work/vkd3d-proton (README, `libs/vkd3d/state.c`, `include/vkd3d_shader.h`)
- https://github.com/ValveSoftware/Fossilize (`cli/fossilize_replay.cpp`, `cli/fossilize_synth.cpp`)

Vulkan
- https://docs.vulkan.org/refpages/latest/refpages/source/VkPipelineCacheCreateInfo.html
- https://docs.vulkan.org/features/latest/features/proposals/VK_KHR_pipeline_binary.html

Recherche
- https://ieeexplore.ieee.org/document/8366956 (Crawford, O'Boyle, évaluation multi-plateforme des optimisations de shaders ; extrait)

## E. DXIL d'origine

Ajout du 2026-12-09, mêmes étiquettes ([V], [S], [M], [NV]) plus **[C]** : mesure ou note d'un projet communautaire, non reproduite ici. Aucun fichier du jeu n'a été lu.

### E0. Ce qui décide

1. **D'après la documentation de Leonida, les shaders du jeu n'embarquent aucun bitcode.** [C] `avivetech/Leonida`, `docs/fssm_crosscheck.md` : sur le corpus du jeu, « 26,503/26,503 have exactly that chunk set » = `SFI0;ISG1;OSG1;PSV0;HASH;DXIL;PRIV`, et dans `XDAT` les étiquettes « `0x07` (DxilProgramHeader/NOBC), `0x0D` (XBCH), `0x12` (hash). 26,503/26,503 have that tag set » ; `tools/fssm_unpack.py` : « tag 0x07 DxilProgramHeader with 'NOBC' (no LLVM bitcode is shipped) ». Pas de `STAT`, `RTS0`, `RDAT` ni `ILDN`.
2. **Les seuls conteneurs avec bitcode qu'elle recense sont les 52 shaders de calcul de `XboxBvhBuilder.dll`** (constructeur de BVH de Microsoft) : [C] `docs/embedded_shaders.md`, « Every one of the 52 containers carries two representations of its program: an LLVM bitcode blob in the `DXIL` chunk … and an `XDAT` directory with tag `0x0d` whose payload starts with `XBCH` » ; parties `SFI0 ISG1 OSG1 PSV0 RTS0 STAT ILDN HASH DXIL`. Les 10 conteneurs de l'exécutable sont `NOBC` (28 octets).
3. C'est cohérent avec « certains gardent leur bitcode, d'autres portent NOBC », mais la proportion serait 52 contre 26 503, et les 52 sont du code XDXR, le plus chargé en intrinsèques console (E2).
4. **À mesurer sur vos fichiers avant toute décision** : `larp shader-info <dossier>` imprime « with LLVM bitcode N » (`apps/larp/src/shader.rs`). Si N est de l'ordre de 52, l'architecture « DXIL d'origine » n'a pas d'entrée pour les shaders qui coûtent du temps GPU.

### E1. Ce que le compilateur Xbox documente publiquement

La documentation officielle est sous NDA : [V] les pages `learn.microsoft.com/gaming/gdk/.../shadercompiler/dxc-xbox-defines` et `dxc-xbox-intrinsics` répondent « Access to this topic requires membership in a non-disclosure agreement (NDA) Xbox developer program ». Ce qui suit vient de code publié par Microsoft ou par des moteurs ouverts.

- **Retrait du DXIL** : [V] échantillon Microsoft `Xbox-GDK-Samples/Samples/Graphics/HlslCompile/MyHlslCompiler/MyHlslCompiler.cpp` : « Remove the DXIL from the final binary. Only the Xbox precompiled code is needed at runtime. » avec `-D __XBOX_STRIP_DXIL=1` ; juste au-dessus : « Reflection data isn't needed at runtime. » avec `-Qstrip_reflect`. C'est la recette recommandée, ce qui explique E0.
- **Moteur ouvert** : [V] DagorEngine `prog/gameLibs/dxil/compiler_dxc.cpp` : « if we generate final binary, remove dxil (except shaders with stream output) » → `__XBOX_STRIP_DXIL=1` ; il passe aussi `-Qstrip_debug -Qstrip_reflect -Qstrip_rootsignature`.
- **Autres définitions vues dans du code public** (noms seulement, la sémantique officielle est sous NDA) : `__XBOX_DISABLE_PRECOMPILE` et variantes `_ES/_GS/_LS/_HS` ; `__XBOX_PRECOMPILE_VS_HS`, `_DS_GS`, `_DS_PS`, `_VS_GS`, `_VS_PS` (Dagor : « on XSCARLETT this defines are mandatory to produce all needed stages! ») ; `__XBOX_ENABLE_HSOFFCHIP`, `__XBOX_ENABLE_GSONCHIP`, `__XBOX_ENABLE_PSPRIMID`, `__XBOX_ENABLE_WAVE32` ; `__XBOX_DISABLE_LICM`, `__XBOX_STRUCTURIZER`, `__XBOX_INLINE_SOURCE`, `__XBOX_REQUIRED_THREADGROUP_SIZE` (Dagor, shaders XDXR) ; `__XBOX_DISABLE_SHADER_NAME_EMPLACEMENT`, `__XBOX_PER_THREAD_SCRATCH_SIZE_LIMIT_IN_BYTES` (Microsoft DirectXTK12 `CompileShaders.cmd`).
- **`xbop`** : aucune documentation publique trouvée [NV]. Le dépôt l'identifie comme « compiler options » (`crates/larp-shader/src/native.rs`). Dans le bitcode, les options apparaissent comme métadonnée nommée `!xbox.compiler.options` [C, notes TomBox `omonkeyz/xbox-emulator` `docs/BLOCKERS.md` ; visible aussi dans les en-têtes `.xs.h` publiés par NauEngine].
- **Ce qui reste quand le DXIL est retiré** :
  - [C] OpenScarlett `docs/provenance.md` (compilations propres avec le compilateur du kit) : « XDAT entry offsets are relative to the XDAT header; entry 0x7 is the DXIL bitcode (or the stub `NOBC`), 0xd the precompiled shader as a zlib stream …, 0x12 two sizes, 0x10 a hash ». Conteneur non retiré : « SFI0, ISG1, OSG1, PSV0, RTS0, STAT, HASH, DXIL ».
  - [C] même source, shaders retirés de l'échantillon Microsoft : « keep native code only in DXIL; the program is in ILDB (embedded PDB), in an MSF PDB stream's ILDB part (full PDB), or only as sources (slim PDB, `/Zs`; STAT holds a declaration) ». Le bitcode complet ne survit donc que dans les PDB, que les titres ne livrent pas.
  - [C] xvalkyrie `docs/research/gdk-titles.md` (un titre Xbox One du commerce) : « the `DXIL` chunk holds a program header followed by `XDAT` data instead of bitcode, and the module in `STAT` has declarations only (the entry point is declared, not defined) with the metadata `__XBOX_STRIP_DXIL = 1` ».
  - [C] Leonida, corpus du jeu : même `STAT` absent ; restent `SFI0`, `ISG1`, `OSG1`, `PSV0`, `HASH`, `PRIV`.
- **Métadonnées survivantes dans le cas du jeu** : signatures d'entrée et de sortie (`ISG1`, `OSG1`), `PSV0` (étage, informations d'exécution du pipeline, liaisons de ressources avec type, espace et plage de registres [M pour le contenu exact de PSV0], masques de dépendance entrée/sortie), drapeaux `SFI0`, hachage. **Perdus** : dispositions des cbuffers, noms et types des membres, types HLSL, propriétés d'entrée au-delà de PSV0 (TomBox : « partitioning and max tess factor: not in PSV0 and the DXIL is `NOBC` »), signature racine (`RTS0` absent ; l'ABI réelle est dans les enregistrements FSSM que le dépôt lit déjà).
- **Compilateur** : [V] en-tête publié par Microsoft (`Xbox-GDK-Samples/Kits/OpenSource/imgui/backends/shaders/imgui_impl_dx12_xs_ps.h`) : `target triple = "dxil-ms-xb2"`, `!llvm.ident = "dxcxbox 2410.2501.11901.10020"`, `!dx.valver = {1, 8}`, puis « XBOX SHADER COMPILER … Dumping Xbox Precompiled Shaders », `PipelineCompileOptions { asic: GFX10 compiler: NB pipeline: GCN … }`, `num_vgprs: 15`, `num_sgprs: 28`. Le sens de « NB » est [NV].

### E2. DXIL propre à la console

- [S] extrait de la page Microsoft (NDA) : les intrinsèques Xbox « expand into new DXIL that only works on Xbox One or Xbox Series X|S ».
- **Triplet et métadonnées** : `dxil-ms-xb2` (Series), `dxil-ms-xb1` (One) au lieu de `dxil-ms-dx` ; métadonnée `!xbox.compiler.options` [V pour le triplet, en-tête Microsoft ci-dessus ; C pour le reste].
- **Forme des appels** : [C] OpenScarlett : « `__XB_MemTime()` compiles to `call { i32, i32 } @xbox.MemTime(i32 140)` (target triple `dxil-ms-xb2`) ». Les intrinsèques sont donc des fonctions `@xbox.*`, hors de l'espace `dx.op.*` que valide le PC.
- **Liste publique des intrinsèques HLSL `__XB_*`** (110 noms dans `tgjones/HlslTools`, `IntrinsicFunctions.Xbox.cs`, outil tiers ; l'origine de sa liste n'est pas indiquée) : entiers 64 bits (`__XB_AddI64`, `MulU64`, `DivI64`, `ShlU64`…), 24 bits (`MulI24`, `MadU24`, `MulU24Hi`), champs de bits (`UBFE`, `IBFE`, `BFI`, `BFM`), `Min3/Max3/Med3_{F32,I32,U32}`, scalaires (`S_BCNT1_U64`, `S_FF1_U32`, `S_BREV_U32`…), empaquetage (`PackF32ToUNORM16`, `PackF32ToU8`, `UnpackByte0-3`), cubemap (`Cube_ID/MA/SC/TC`), `Rcp_Clamp`, `Rsq_Clamp`, `Log_Clamp`, `Sin_F32`, `Cos_F32`, waves (`Ballot64`, `MBCNT64`, `ReadLane`, `WriteLane`, `LaneSwizzle`, `MakeUniform`, `WaveAND/OR`, `WaveAdd/Min/Max_*`, `GetLaneID`, `GetWaveID`, `GetEntryActiveMask64`), matériel (`GetCUID`, `GetSEID`, `GetSIMDID`, `MemTime`, `GetShaderUserData`, `GetEntryM0`), barycentriques bruts (`GetBarycentricCoords_*`, `GetRawInterpoland`), GDS (`GDS_Read_U32`, `GDS_Write_U32`, `GdsOrderedCount`), `V_CNDMASK_B32`.
- **Vus en plus dans du code public** : `__XB_AsHalf`, `__XB_V_PACK_B32_F16` (AMD FidelityFX SDK, `ffx_fsr2_callbacks_hlsl.h`) ; `__XB_global_load_dword[x2/x3/x4]`, `__XB_global_store_dword`, `__XB_global_atomic_add`, `__XB_s_load_dword`, `__XB_BvhIntersectRay`, `__XB_BvhMakeDescriptor` (DagorEngine, shaders XDXR) ; `__XB_Ballot64`, `__XB_MBCNT64`, `__XB_S_BCNT1_U64` (échantillon Microsoft MeshletCull) ; `__XB_Min3/Max3/Med3_U32` (Microsoft MiniEngine).
- **Ray tracing** : [C] TomBox : bibliothèques `lib_6_x` avec `XDXR_IgnoreHit`, `XDXR_Runtime_Callback_GetDispatchRaysIndex` : « the Xbox raytracing runtime ».
- Numéros d'opcodes `dx.op` propres à la console : [NV].
- **Estimation de la part transmissible telle quelle** : aucune à l'octet près. Même un shader sans intrinsèque demande de réécrire le triplet, retirer les métadonnées `xbox.*`, reconstruire le conteneur sans `XDAT` et le re-hacher (E3). [C] TomBox le formule ainsi : « re-emitting the bitstream with triple `dxil-ms-dx` and without the xbox metadata, signing it with dxil.dll … and keeping register/space bindings consistent with the PC root signature ». Les intrinsèques arithmétiques ont un équivalent HLSL exact et se réécrivent ; les accès mémoire globaux (`global_load`, `s_load_dword`, `GetShaderUserData`), GDS, identifiants matériels et BVH n'en ont pas. La fréquence de chaque famille dans un corpus réel est [NV] ; les 52 shaders avec bitcode sont précisément du code XDXR/BVH.

### E3. Faire accepter par D3D12 un conteneur DXIL non produit localement

- [V] spécification Microsoft `hlsl-specs` INF-0004 : BYPASS = `01010101010101010101010101010101`, PREVIEW_BYPASS = `02020202020202020202020202020202`. Un shader BYPASS s'exécute sans vérification du hachage, mode développeur ou non, s'il vise un modèle de shader pris en charge et non expérimental ; PREVIEW_BYPASS exige le mode développeur et `D3D12ExperimentalShaderModels` ; un hachage à zéro est rejeté. « Starting with AgilitySDK version 1.615 » ; sur l'exécutif du système, interroger `D3D12_FEATURE_BYTECODE_BYPASS_HASH_SUPPORTED`.
- [V] blog DirectX du 2025-01-30 : « The D3D runtime as of 1.615 officially supports applications opting to bypass shader hash validation » ; « The runtime will just let them through to drivers » ; la couche de débogage passe alors le validateur DXIL par défaut.
- [V] DXC `include/dxc/DxilContainer/DxilContainer.h` : `PreviewByPassHash = {2, 2, …}`. L'algorithme est public depuis DXC 1.8.2502 (« DXIL Validator Hash is open sourced », PR 6846) : MD5 modifié (`lib/DxilHash/DxilHash.cpp`, « derived from RFC 1321 »). Microsoft : le hachage « was never intended as a security feature ».
- Le dépôt valide déjà son DXIL avec `dxil.dll` (`larp translate --validate`) : rien de neuf à construire de ce côté.
- Compatibilité de version du validateur : l'exemple console porte `dx.valver = {1, 8}`, DXIL 1.0, SM 6.0. Qu'un pilote PC accepte toute version de validateur inférieure ou égale à la sienne est [M] ; aucune règle écrite trouvée dans les pages lues.
- Le hachage ne protège de rien : un DXIL invalide passé en BYPASS arrive tel quel au pilote. Le garde-fou reste le validateur.

### E4. Compilateur console et compilateur du pilote PC : code commun ?

[NV]. Aucune déclaration publique d'AMD ou de Microsoft trouvée. Deux indices indirects, qui ne prouvent rien :

- le désassemblage du compilateur Xbox (« shader main / asic(GFX10_A) / type(PS) ») a la même forme que celui du pilote PC montré par AMD (« shader main / asic(GFX10_3) / type(CS) / sgpr_count(6) / vgpr_count(8) / wave_size(32) », diapositives GPC 2024) ;
- [V] Microsoft, 2026-12-02 : un compilateur expérimental « for XBOX Series X|S based on ACO from Mesa », face au « legacy backend », avec « average improvements of 8%, peaking at 20% » et, chez Activision, « Series S: ~20.65% » de temps GPU. Le backend historique n'est donc pas ACO, et ACO produit sur ce matériel du code nettement meilleur que lui. Cela renforce B2 (RADV comme référence de qualité) et B5 (voie Linux).

### E5. Précédents

- **Réutilisation de l'IR d'origine dans la même niche** :
  - [C] OpenScarlett `src/gfx/dxbc.cpp` : « this file rebuilds the container: every part is copied unchanged except DXIL, which is reduced to header + bitcode, and the container checksum is recomputed » (shaders du kit non retirés).
  - [C] xvalkyrie : pour les shaders du kit, « The host takes them as they are » ; pour le titre du commerce, retiré, « not usable ».
  - [C] TomBox : 206 shaders Xbox One `__XBOX_DISABLE_PRECOMPILE` que le pilote console compile à la création du PSO ; passe-plat DXIL listé comme « Needed », non fait.
  - [C] Leonida a mesuré une « PC-compiler experiment » sur le bitcode des 52 shaders BVH, puis a retenu la traduction du code machine : « The RT builder does not need a DXIL path for the console code ».
- **Hors niche** : les consoles livrent en général du code machine ou un bytecode bas niveau (Xenos sur 360, GCN sur PS4/PS5, Maxwell sur Switch) que les émulateurs décompilent [M]. Xbox One en D3D11.X conserve du DXBC ; que WinDurango le transmette tel quel à D3D11 est [NV].
- **Réflexion survivante pour guider un décompilateur** : [S] XenosRecomp/ShaderRecomp : le conteneur Xbox 360 « includes constant buffer reflection data, definitions, interpolators, vertex declarations, instructions », exploités par le recompilateur. Les décompilateurs DXBC → HLSL s'appuient sur RDEF/ISGN/OSGN [M]. Ici `PSV0`, `ISG1` et `OSG1` jouent ce rôle, et le dépôt les utilise déjà (« Rows are registers of the container's signature parts »).

### E6. Ce que le DXIL d'origine apprend même sans être utilisé

- **Le produit legacy n'est pas une exigence du programme source.** [V] dans l'en-tête Microsoft cité en E1, le DXIL contient `%14 = fmul fast float %10, %5` (quatre fois) et le code console correspondant est `v_mul_legacy_f32 v2, v11, v6` (quatre fois). Le compilateur console choisit donc `v_mul_legacy_f32` pour un `fmul fast` ordinaire. Dans le shader de sommets du même échantillon, `fmul fast` + `fadd fast` deviennent `v_fma_f32`/`v_fmac_f32`.
- Conséquence pour B3 : les 9,5 % de produits legacy du code console sont vraisemblablement, pour la plupart, des multiplications ordinaires. Émettre un `fmul` simple reste dans la sémantique du DXIL d'origine (`fast` autorise à supposer ni NaN ni infini), mais pas dans celle de la console pour 0 × ∞ ou 0 × NaN. Des titres en dépendent sans le savoir : [C] OpenScarlett note qu'un échantillon devient noir « with IEEE rsqrt … so console shaders must clamp rsqrt ». La variante inexacte déjà mesurée (−12,7 % d'instructions, ~−10 % de temps) est donc défendable programme par programme, pas globalement. Un seul échantillon, deux shaders : indice fort, pas preuve générale.
- **Corpus public de paires DXIL ↔ GFX10** : les en-têtes `*_xs_*.h` de `microsoft/Xbox-GDK-Samples` et les `.xs.h` de `NauEngine/NauEnginePublic` contiennent le DXIL et le désassemblage console du même shader. C'est une base légitime pour apprendre les idiomes du compilateur console (quel DXIL donne quel motif machine) et en déduire des règles de décompilation qui remontent plus haut que l'instruction.

### E7. Contexte juridique à connaître

- La documentation GDK des définitions et intrinsèques est sous NDA (E1) ; `MaDeInCCCP2/victory-documentation` en reprend manifestement la substance (« [Documented] … ») sans source : à ne pas citer comme référence.
- [V] API GitHub : `Marvisak/VIctory` (bloqué le 2026-12-01) et `xcl-dev/xcl` (2026-12-03) renvoient HTTP 451, motif DMCA, avis `take-two-6` et `take-two-3`. `ItsNotRexed/Leonida` est hors ligne depuis le 2026-11-24 ; la copie lue est `avivetech/Leonida`.
- [S] la presse rapporte une fuite d'outils GDKX comprenant le compilateur de shaders. Rien de tel n'a été consulté ; ne pas s'en servir.

### E8. Non vérifié (section E)

- Le décompte bitcode/NOBC sur vos fichiers (E0.4) : seule la mesure communautaire de Leonida existe.
- La sémantique officielle de chaque `__XBOX_*` et la liste officielle des intrinsèques (NDA) ; les numéros d'opcodes DXIL console.
- `xbop` : format et contenu.
- La fréquence des intrinsèques console dans un corpus réel.
- Tout lien de code entre le compilateur console (« NB ») et celui du pilote PC.
- Les règles de compatibilité de version du validateur côté pilote.
- Que WinDurango transmette le DXBC d'origine.
- Que `v_mul_legacy_f32` pour `fmul fast` soit systématique (vu sur un échantillon Microsoft, compilateur 2410).

### Sources de la section E

- https://github.com/avivetech/Leonida : `docs/embedded_shaders.md`, `docs/fssm_crosscheck.md`, `tools/fssm_unpack.py`
- https://github.com/microsoft/Xbox-GDK-Samples : `Samples/Graphics/HlslCompile/MyHlslCompiler/MyHlslCompiler.cpp`, `Samples/Graphics/HlslCompile/readme.md`, `Kits/OpenSource/imgui/backends/shaders/imgui_impl_dx12_xs_ps.h` et `_vs.h`, `Samples/Graphics/MeshletCull/Common.hlsli`
- https://github.com/GaijinEntertainment/DagorEngine : `prog/gameLibs/dxil/compiler_dxc.cpp`, `prog/gameLibs/bvh/shaders/XDXRStandaloneTraverseShortStack.hlsli`, `prog/tools/ShaderCompiler2/predefines_dx12xs.hlsl`
- https://github.com/microsoft/DirectXTK12/blob/main/Src/Shaders/CompileShaders.cmd
- https://github.com/tgjones/HlslTools/blob/master/src/ShaderTools.CodeAnalysis.Hlsl/Symbols/IntrinsicFunctions.Xbox.cs
- https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK : `Kits/FidelityFX/upscalers/fsr3/include/gpu/fsr2/ffx_fsr2_callbacks_hlsl.h`
- https://github.com/OpenCommunityEdition/OpenScarlett : `docs/provenance.md`, `src/gfx/dxbc.cpp`
- https://github.com/omonkeyz/xbox-emulator : `docs/BLOCKERS.md`, `crates/tombox-xshader/src/lib.rs`
- https://github.com/sammwyy/xvalkyrie : `docs/research/gdk-titles.md`
- https://github.com/MaDeInCCCP2/victory-documentation : `02-shaders/SHADER_BINARY_FORMAT.md` (provenance incertaine)
- https://learn.microsoft.com/en-us/gaming/gdk/docs/tools/tools-console/shadercompiler/dxc-xbox-defines (accès restreint, NDA)
- https://developer.microsoft.com/en-us/games/articles/2026/12/aco-shader-compiler-for-xbox-series-x-s/
- https://microsoft.github.io/hlsl-specs/proposals/infra/inf-0004-validator-hashing
- https://devblogs.microsoft.com/directx/agility-sdk-1-716-0-preview-1-615-retail-shader-hash-bypass/
- https://devblogs.microsoft.com/directx/open-sourcing-dxil-validator-hash/
- https://github.com/microsoft/DirectXShaderCompiler : `include/dxc/DxilContainer/DxilContainer.h`, `lib/DxilHash/DxilHash.cpp`, `docs/ReleaseNotes.md` (1.8.2502, 1.8.2505)
- https://github.com/hedge-dev/XenosRecomp (extrait de recherche)
