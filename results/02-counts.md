# Étape 2. Recensement hors jeu

## 2a. Instructions console

19045 programmes, 0 non décodés, 37775622 instructions statiques.

| Mnémonique | Classe | Opcode | Occurrences | Part (%) | SDWA | DPP16 | DPP8 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `v_fmac_f32` | VOP2 | 0x2b | 3103686 | 8.216 | 0 | 0 | 0 |
| `v_fma_f32` | VOP3 | 0x14b | 2052530 | 5.433 | 0 | 0 | 0 |
| `v_fmac_f32` | VOP3 | 0x12b | 334055 | 0.884 | 0 | 0 | 0 |
| `v_mac_f32` | VOP2 | 0x1f | 212350 | 0.562 | 0 | 0 | 0 |
| `v_mad_f32` | VOP3 | 0x141 | 123808 | 0.328 | 0 | 0 | 0 |
| `v_mad_legacy_f32` | VOP3 | 0x140 | 22823 | 0.060 | 0 | 0 | 0 |
| `v_mac_f32` | VOP3 | 0x11f | 9552 | 0.025 | 0 | 0 | 0 |
| `v_madak_f32` | VOP2 | 0x21 | 7648 | 0.020 | 0 | 0 | 0 |
| `v_add_co_ci_u32` | VOP2 | 0x28 | 6386 | 0.017 | 0 | 0 | 0 |
| `v_add_co_ci_u32` | VOP3 | 0x128 | 4625 | 0.012 | 0 | 0 | 0 |
| `v_subrev_co_ci_u32` | VOP3 | 0x12a | 45 | 0.000 | 0 | 0 | 0 |
| `v_subrev_co_ci_u32` | VOP2 | 0x2a | 42 | 0.000 | 0 | 0 | 0 |
| `v_sub_co_ci_u32` | VOP3 | 0x129 | 12 | 0.000 | 0 | 0 | 0 |
| `v_sub_co_ci_u32` | VOP2 | 0x29 | 2 | 0.000 | 0 | 0 | 0 |
| `v_mac_legacy_f32` | VOP2 | 0x6 | 0 | 0.000 | 0 | 0 | 0 |
| `v_mac_legacy_f32` | VOP3 | 0x106 | 0 | 0.000 | 0 | 0 | 0 |
| `v_madmk_f32` | VOP2 | 0x20 | 0 | 0.000 | 0 | 0 | 0 |
| `v_madmk_f32` | VOP3 | 0x120 | 0 | 0.000 | 0 | 0 | 0 |
| `v_madak_f32` | VOP3 | 0x121 | 0 | 0.000 | 0 | 0 | 0 |

## 2b. Catalogue pondéré

### Niveaux de confiance

Une forme peut tenir plusieurs niveaux ; aucun n'est fondu dans un pourcentage.

| Niveau | Formes | Instructions | Occurrences |
| --- | ---: | ---: | ---: |
| non implémenté | 506 | 403 | 19118 |
| implémenté non vérifié | 963 | 529 | 9553097 |
| vérifié par tests | 210 | 159 | 25478621 |
| vérifié par une référence indépendante | 204 | 120 | 25990730 |
| prouvé dans un modèle | 215 | 183 | 19164768 |
| validé sur le matériel hôte | 0 | 0 | 0 |
| validé sur la console | 0 | 0 | 0 |
| réfuté par un contre-exemple | 25 | 23 | 3556837 |
| comportement indéterminé ou insuffisamment documenté | 299 | 98 | 20727485 |

Formes sans aucun niveau : 121.

### Couches

| Couche | Résultat |
| --- | --- |
| Décodeur (contre la spécification) | agrees 1881, name_differs 3, phantom_fields 3 |
| Traducteur (sonde) | inconclusive 147, lowered 1228, not_lowered 308, refused 204 |
| IR (effets) | dropped 31, modelled 1844, refused 12 |
| Interpréteur console | absent 1119, family 179, name 167, refused 422 |
| SMT | host_freedom 14, none 1633, proved 215, refuted 25 |
| Table `vir` | 538 formes |
| Fuzzer | 210 formes engendrées |
| Sondes matérielles conçues | 333 formes |

### Absentes (non implémentées)

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `s_wqm_b64/SOP1` | 14473 | 0.038 | s_wqm_b64 |
| `s_wqm_b32/SOP1` | 3712 | 0.010 | s_wqm_b32 |
| `image_bvh_intersect_ray/MIMG` | 638 | 0.002 | a ray-tracing node test with 16-bit operands or a partial result |
| `v_add_f64/VOP3` | 216 | 0.001 | v_add_f64 |
| `image_bvh64_intersect_ray/MIMG` | 78 | 0.000 | a ray-tracing node test with 16-bit operands or a partial result |
| `image_atomic_cmpswap/MIMG` | 1 | 0.000 | an image atomic data mask |
| `buffer_atomic_add_x2/MUBUF` | 0 | 0.000 | buffer_atomic_add_x2 |
| `buffer_atomic_and_x2/MUBUF` | 0 | 0.000 | buffer_atomic_and_x2 |
| `buffer_atomic_cmpswap_x2/MUBUF` | 0 | 0.000 | buffer_atomic_cmpswap_x2 |
| `buffer_atomic_csub/MUBUF` | 0 | 0.000 | buffer_atomic_csub |

### Partielles (une forme ou un modificateur refusé)

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_mad_u32_u24/VOP3` | 185258 | 0.490 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_mul_lo_u32/VOP3` | 149733 | 0.396 | modifier CLAMP refused: unsupported: integer output modifiers |
| `buffer_load_format_x/MUBUF` | 60833 | 0.161 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `v_lshl_add_u32/VOP3` | 52525 | 0.139 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_add3_u32/VOP3` | 25328 | 0.067 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_mul_hi_u32/VOP3` | 16507 | 0.044 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_add_nc_u32/VOP2_SDWA` | 10250 | 0.027 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_add_co_u32/VOP3B` | 9379 | 0.025 | modifier CLAMP refused: unsupported: integer output modifiers |
| `buffer_load_format_xyz/MUBUF` | 8647 | 0.023 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `image_store/MIMG` | 7502 | 0.020 | refused: an image store of some channels |

### Sonde sans conclusion (refusée pour son propre programme)

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `s_load_dwordx4/SMEM` | 805687 | 2.133 | inconclusive: a descriptor's address or format read as data |
| `s_load_dwordx8/SMEM` | 291070 | 0.771 | inconclusive: a descriptor read only as data |
| `image_sample_lz/MIMG` | 164533 | 0.436 | inconclusive: a descriptor neither loaded nor built |
| `s_and_saveexec_b64/SOP1` | 109381 | 0.290 | inconclusive: a lane mask holding lanes elsewhere read as data |
| `v_interp_p1_f32/VINTRP` | 87333 | 0.231 | inconclusive: an interpolated attribute the stage data does not list |
| `v_interp_p2_f32/VINTRP` | 87333 | 0.231 | inconclusive: an interpolated attribute the stage data does not list |
| `image_sample/MIMG` | 72751 | 0.193 | inconclusive: a descriptor neither loaded nor built |
| `v_interp_p1ll_f16/VOP3` | 45159 | 0.120 | inconclusive: the first half of an interpolation |
| `v_interp_p2_f16/VOP3` | 45159 | 0.120 | inconclusive: an interpolated attribute the stage data does not list |
| `image_sample_l/MIMG` | 38630 | 0.102 | inconclusive: a descriptor neither loaded nor built |

### Peut-être mal décodées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_fma_legacy_f32/VOP3` | 22823 | 0.060 | name_differs: the decoder says v_mad_legacy_f32 |
| `v_add_co_ci_u32/VOP2_SDWA` | 0 | 0.000 | phantom_fields: the decoder reads DST_SEL=2, DST_UNUSED=1, CLAMP=1, OMOD=3 from bits the specification gives to other fields |
| `v_fmac_legacy_f32/VOP2` | 0 | 0.000 | name_differs: the decoder says v_mac_legacy_f32 |
| `v_fmac_legacy_f32/VOP3` | 0 | 0.000 | name_differs: the decoder says v_mac_legacy_f32 |
| `v_sub_co_ci_u32/VOP2_SDWA` | 0 | 0.000 | phantom_fields: the decoder reads DST_SEL=2, DST_UNUSED=1, CLAMP=1, OMOD=3 from bits the specification gives to other fields |
| `v_subrev_co_ci_u32/VOP2_SDWA` | 0 | 0.000 | phantom_fields: the decoder reads DST_SEL=2, DST_UNUSED=1, CLAMP=1, OMOD=3 from bits the specification gives to other fields |

### Modificateurs ignorés

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_mad_u64_u32/VOP3B` | 0 | 0.000 | CLAMP: the translation is the same bytes with it as without it |
| `v_movreld_b32/VOP1_SDWA` | 0 | 0.000 | DST_SEL: the translation is the same bytes with it as without it |
| `v_movreld_b32/VOP1_SDWA` | 0 | 0.000 | DST_UNUSED: the translation is the same bytes with it as without it |
| `v_movrels_b32/VOP1_SDWA` | 0 | 0.000 | SRC0_SEL: the translation is the same bytes with it as without it |
| `v_movrels_b32/VOP1_SDWA` | 0 | 0.000 | SRC0_SEXT: the translation is the same bytes with it as without it |
| `v_movrelsd_b32/VOP1_SDWA` | 0 | 0.000 | SRC0_SEL: the translation is the same bytes with it as without it |
| `v_movrelsd_b32/VOP1_SDWA` | 0 | 0.000 | DST_SEL: the translation is the same bytes with it as without it |
| `v_movrelsd_b32/VOP1_SDWA` | 0 | 0.000 | DST_UNUSED: the translation is the same bytes with it as without it |
| `v_movrelsd_b32/VOP1_SDWA` | 0 | 0.000 | SRC0_SEXT: the translation is the same bytes with it as without it |

### Approximations

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_fmac_f32/VOP2` | 3103686 | 8.216 | the translation is right up to a choice the host is free to make (SMT) |
| `v_fma_mix_f32/VOP3P` | 416795 | 1.103 | the translation is right up to a choice the host is free to make (SMT) |
| `v_rcp_f32/VOP1` | 349531 | 0.925 | the translation is right up to a choice the host is free to make (SMT) |
| `v_rcp_f32/VOP1` | 349531 | 0.925 | transcendental: the host's precision stands for the console's |
| `v_max_f32/VOP2` | 235173 | 0.623 | the translation is right up to a choice the host is free to make (SMT) |
| `v_rsq_f32/VOP1` | 226196 | 0.599 | transcendental: the host's precision stands for the console's |
| `v_sqrt_f32/VOP1` | 164715 | 0.436 | transcendental: the host's precision stands for the console's |
| `v_cvt_u32_f32/VOP1` | 152305 | 0.403 | the translation is right up to a choice the host is free to make (SMT) |
| `v_exp_f32/VOP1` | 129538 | 0.343 | transcendental: the host's precision stands for the console's |
| `v_min_f32/VOP2` | 80113 | 0.212 | the translation is right up to a choice the host is free to make (SMT) |

### Traduites, jamais vérifiées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `s_waitcnt/SOPP` | 2116102 | 5.602 | the probe's translation is accepted; the IR drops it (scheduling only) |
| `s_nop/SOPP` | 576963 | 1.527 | the probe's translation is accepted; the IR drops it (scheduling only) |
| `s_cbranch_execz/SOPP` | 536837 | 1.421 | the probe's translation is accepted; the IR drops it (scheduling only) |
| `s_buffer_load_dword/SMEM` | 525239 | 1.390 | the probe's translation is accepted |
| `s_mov_b64/SOP1` | 484125 | 1.282 | the probe's translation is accepted |
| `v_fma_mix_f32/VOP3P` | 416795 | 1.103 | the probe's translation is accepted |
| `s_buffer_load_dwordx4/SMEM` | 374746 | 0.992 | the probe's translation is accepted |
| `v_rcp_f32/VOP1` | 349531 | 0.925 | the probe's translation is accepted |
| `buffer_load_dword/MUBUF` | 246920 | 0.654 | the probe's translation is accepted |
| `v_rsq_f32/VOP1` | 226196 | 0.599 | the probe's translation is accepted |

### Réfutées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_fma_f32/VOP3` | 2052530 | 5.433 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_mul_legacy_f32/VOP3` | 409272 | 1.083 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_fmac_f32/VOP3` | 334055 | 0.884 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_sub_f32/VOP3` | 216507 | 0.573 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_add_f32/VOP3` | 162935 | 0.431 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_max_f32/VOP3` | 112819 | 0.299 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_fract_f32/VOP1` | 71808 | 0.190 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_med3_f32/VOP3` | 51077 | 0.135 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_max3_f32/VOP3` | 43282 | 0.115 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |
| `v_rcp_f32/VOP3` | 32410 | 0.086 | crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form, crates/larp-shader/vir/smt_forms.rs::every_form (file) |

### Prouvées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_mul_legacy_f32/VOP2` | 4707914 | 12.463 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `v_mov_b32/VOP1` | 1840690 | 4.873 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `s_mov_b32/SOP1` | 1241039 | 3.285 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `v_sub_f32/VOP2` | 1010354 | 2.675 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `v_add_f32/VOP2` | 960943 | 2.544 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `v_cndmask_b32/VOP3` | 929623 | 2.461 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `v_and_b32/VOP2` | 541676 | 1.434 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `s_and_b32/SOP2` | 484679 | 1.283 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `s_add_i32/SOP2` | 446636 | 1.182 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |
| `v_cndmask_b32/VOP2` | 345202 | 0.914 | console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings; console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code; console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0); host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs); a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit; the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings |

### Effets implicites : l'IR et la spécification diffèrent

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_interp_p1ll_f16/VOP3` | 45159 | 0.120 | the IR reads M0, the specification does not say so |
| `v_interp_p2_f16/VOP3` | 45159 | 0.120 | the IR reads M0, the specification does not say so |
| `ds_append/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_consume/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_barrier/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_init/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_br/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_p/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_release_all/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_v/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |

Le [catalogue](02-catalogue/catalogue.md) conserve les tableaux générés.

## 2c. Sites des règles synthétisées

0 programmes non décodés.

| Règle | Famille | Sites | Programmes |
| --- | --- | ---: | ---: |
| r-9f0854ba0c1fa8bf | bfe | 2610 | 76 |
| r-748a5004485e2094 | bfe | 123755 | 12821 |
| r-ae1116dad96e3a7c | bfm | 2014 | 882 |
| r-4eabd9491b287e8c | mad24 | 185258 | 9923 |
| r-798b52f5ca6fd253 | med3 | 21342 | 1593 |
| r-73c114154e2f38d9 | mul24 | 1267 | 71 |
| r-47943f5a309021cb | mul24 | 15592 | 946 |

L'ensemble chaud contient 102 programmes. Chaque programme compte une seule fois par famille.

| Famille | Programmes chauds avec au moins un site |
| --- | ---: |
| bfe | 66 |
| bfm | 4 |
| mad24 | 37 |
| med3 | 12 |
| mul24 | 10 |

## 2d. Facteurs constants des produits legacy

~~~text
19045 programs, 0 of them not decoded, 5140009 legacy products, 0 programs with a denormal constant factor
inline float                      94952
inline zero                           7
literal infinity or NaN             224
literal normal                   680285
~~~

## 2e. Bits MODE par étage

~~~text
19045 programs in 19045 containers

MODE bits as the decoder reads them ('-': no record field VIper knows gives the bit; the translator assumes IEEE clear, DX10_CLAMP set)
stage  FLOAT_MODE IEEE_MODE DX10_CLAMP  programs
cs           0xc0         -          -      2682
ms           0xc0         -          -      6685
ps           0xc0         -          -      8517
vs           0xc0         -          -      1161

the record's dword +0x44 as stored
stage       value  programs
cs     0x000000c0      2682
ms     0x000000c0      6685
ps     0x000000c0      8517
vs     0x000000c0      1161

where *_PGM_RSRC1 may sit: dwords holding the program's FLOAT_MODE in bits 19:12 (and its VGPR blocks in 5:0), of the programs searched (FLOAT_MODE not 0)
stage  where         searched FLOAT_MODE   VGPRs too bit 21 set bit 23 set
cs     record+0x14       2682       1025           0          0        0
cs     stage+0x088       2682        311           5         10       12
cs     stage+0x070       2682        306          19         12      219
cs     stage+0x0f8       2682        300           3          4      225
cs     stage+0x1f0       2682        289           2         16       12
ms     stage+0x110       6685        336           0          0        0
ps     record+0x14       8517        547           1          0        0
ps     stage+0x080       8517        468           0          0        0
ps     stage+0x078       8517         96           0          0        0
ps     stage+0x1f8       8517         56           0          0        0
ps     stage+0x070       8517         28           0          0        0
vs     record+0x14       1161        231          18          0        0
vs     stage+0x110       1161         34           0          0        0
vs     stage+0x1fc       1161          8           0          4        4

programs whose code writes MODE (s_setreg of HW_REG_MODE, s_round_mode, s_denorm_mode), by field
stage   rounding denormals DX10_CLAMP  IEEE  undecoded  programs
cs           569         0          0     0          0      2682
ms           393         0          0     0          0      6685
ps          3803         0          0     0          0      8517
vs            43         0          0     0          0      1161
~~~
