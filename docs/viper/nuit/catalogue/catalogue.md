# Catalogue des instructions RDNA 2 et couverture de VIper

Engendré par `viper-lab verify catalog` (viper.isa/1). Spécification : AMD RDNA 2 (amdgpu_isa_rdna2.xml, publiée le 2026-02-20, schéma 1.1.1), Copyright (c) 2026 Advanced Micro Devices, Inc., or its affiliates. ; MIT.

1887 formes de 1153 instructions.
 Pondération : `docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json`, 37775593 instructions statiques, dont 26780989 (70.89 %) rapportées à une forme de la spécification.
 Source du recensement : results/06-opcodes.md of viper/results/2026-12-09-rx6700xt (commit 47d3fa2d): its thirty most frequent opcodes and the tracked ones, counts only.
 Le recensement ne sépare pas SDWA et DPP : leurs occurrences sont comptées à la forme simple.

## Niveaux de confiance

Une forme peut tenir plusieurs niveaux ; aucun n'est fondu dans un pourcentage.

| Niveau | Formes | Instructions | Occurrences |
| --- | ---: | ---: | ---: |
| non implémenté | 525 | 422 | 0 |
| implémenté non vérifié | 979 | 535 | 5650079 |
| vérifié par tests | 207 | 157 | 14543900 |
| vérifié par une référence indépendante | 185 | 104 | 21130910 |
| prouvé dans un modèle | 26 | 26 | 10557440 |
| validé sur le matériel hôte | 0 | 0 | 0 |
| validé sur la console | 0 | 0 | 0 |
| réfuté par un contre-exemple | 2 | 1 | 0 |
| comportement indéterminé ou insuffisamment documenté | 220 | 76 | 14997452 |

Formes sans aucun niveau : 102.

## Couches

| Couche | Résultat |
| --- | --- |
| Décodeur (contre la spécification) | agrees 1846, fields_differ 4, name_differs 3, no_name 31, phantom_fields 3 |
| Traducteur (sonde) | inconclusive 128, lowered 1228, not_decoded 31, not_lowered 299, refused 201 |
| IR (effets) | dropped 31, modelled 1813, refused 43 |
| Interpréteur console | absent 1122, family 179, name 164, refused 422 |
| SMT | host_freedom 4, none 1854, out_of_domain 1, proved 26, refuted 2 |
| Table `vir` | 323 formes |
| Fuzzer | 210 formes engendrées |
| Sondes matérielles conçues | 179 formes |

## Absentes (non implémentées)

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `buffer_atomic_add_x2/MUBUF` | 0 | 0.000 | buffer_atomic_add_x2 |
| `buffer_atomic_and_x2/MUBUF` | 0 | 0.000 | buffer_atomic_and_x2 |
| `buffer_atomic_cmpswap_x2/MUBUF` | 0 | 0.000 | buffer_atomic_cmpswap_x2 |
| `buffer_atomic_csub/MUBUF` | 0 | 0.000 | buffer_atomic_csub |
| `buffer_atomic_dec/MUBUF` | 0 | 0.000 | buffer_atomic_dec |
| `buffer_atomic_dec_x2/MUBUF` | 0 | 0.000 | buffer_atomic_dec_x2 |
| `buffer_atomic_fcmpswap/MUBUF` | 0 | 0.000 | buffer_atomic_fcmpswap |
| `buffer_atomic_fcmpswap_x2/MUBUF` | 0 | 0.000 | buffer_atomic_fcmpswap_x2 |
| `buffer_atomic_fmax/MUBUF` | 0 | 0.000 | buffer_atomic_fmax |
| `buffer_atomic_fmax_x2/MUBUF` | 0 | 0.000 | buffer_atomic_fmax_x2 |
| `buffer_atomic_fmin/MUBUF` | 0 | 0.000 | buffer_atomic_fmin |
| `buffer_atomic_fmin_x2/MUBUF` | 0 | 0.000 | buffer_atomic_fmin_x2 |
| `buffer_atomic_inc/MUBUF` | 0 | 0.000 | buffer_atomic_inc |
| `buffer_atomic_inc_x2/MUBUF` | 0 | 0.000 | buffer_atomic_inc_x2 |
| `buffer_atomic_or_x2/MUBUF` | 0 | 0.000 | buffer_atomic_or_x2 |
| `buffer_atomic_smax_x2/MUBUF` | 0 | 0.000 | buffer_atomic_smax_x2 |
| `buffer_atomic_smin_x2/MUBUF` | 0 | 0.000 | buffer_atomic_smin_x2 |
| `buffer_atomic_sub/MUBUF` | 0 | 0.000 | buffer_atomic_sub |
| `buffer_atomic_sub_x2/MUBUF` | 0 | 0.000 | buffer_atomic_sub_x2 |
| `buffer_atomic_swap_x2/MUBUF` | 0 | 0.000 | buffer_atomic_swap_x2 |
| `buffer_atomic_umax_x2/MUBUF` | 0 | 0.000 | buffer_atomic_umax_x2 |
| `buffer_atomic_umin_x2/MUBUF` | 0 | 0.000 | buffer_atomic_umin_x2 |
| `buffer_atomic_xor_x2/MUBUF` | 0 | 0.000 | buffer_atomic_xor_x2 |
| `buffer_load_format_d16_hi_x/MUBUF` | 0 | 0.000 | buffer_load_format_d16_hi_x |
| `buffer_load_sbyte_d16/MUBUF` | 0 | 0.000 | buffer_load_sbyte_d16 |
| `buffer_load_sbyte_d16_hi/MUBUF` | 0 | 0.000 | buffer_load_sbyte_d16_hi |
| `buffer_load_short_d16/MUBUF` | 0 | 0.000 | buffer_load_short_d16 |
| `buffer_load_short_d16_hi/MUBUF` | 0 | 0.000 | buffer_load_short_d16_hi |
| `buffer_load_ubyte_d16/MUBUF` | 0 | 0.000 | buffer_load_ubyte_d16 |
| `buffer_load_ubyte_d16_hi/MUBUF` | 0 | 0.000 | buffer_load_ubyte_d16_hi |
| `buffer_store_byte_d16_hi/MUBUF` | 0 | 0.000 | buffer_store_byte_d16_hi |
| `buffer_store_format_d16_hi_x/MUBUF` | 0 | 0.000 | buffer_store_format_d16_hi_x |
| `buffer_store_short_d16_hi/MUBUF` | 0 | 0.000 | buffer_store_short_d16_hi |
| `ds_add_f32/DS` | 0 | 0.000 | an LDS operation |
| `ds_add_rtn_f32/DS` | 0 | 0.000 | an LDS operation |
| `ds_add_rtn_u64/DS` | 0 | 0.000 | an LDS operation |
| `ds_add_u64/DS` | 0 | 0.000 | an LDS operation |
| `ds_and_b64/DS` | 0 | 0.000 | an LDS operation |
| `ds_and_rtn_b64/DS` | 0 | 0.000 | an LDS operation |
| `ds_cmpst_b64/DS` | 0 | 0.000 | an LDS operation |

… et 485 autres (`catalogue.json`, `gaps`).

## Partielles (une forme ou un modificateur refusé)

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `buffer_load_format_d16_x/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_load_format_d16_xy/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_load_format_d16_xyz/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_load_format_d16_xyzw/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_load_format_x/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_load_format_xy/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_load_format_xyz/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_load_format_xyzw/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer load at an offset |
| `buffer_store_format_d16_xyzw/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer store of some channels or at an offset |
| `buffer_store_format_xyzw/MUBUF` | 0 | 0.000 | accepted without OFFEN, refused with the offset in a VGPR: a typed buffer store of some channels or at an offset |
| `image_store/MIMG` | 0 | 0.000 | refused: an image store of some channels |
| `s_swappc_b64/SOP1` | 0 | 0.000 | refused: a register the emitter does not model |
| `v_add3_u32/VOP3` | 0 | 0.000 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_add_co_ci_u32/VOP2_SDWA` | 0 | 0.000 | refused: integer output modifiers |
| `v_add_co_u32/VOP3B` | 0 | 0.000 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_add_f16/VOP2_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_add_f16/VOP2_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_add_lshl_u32/VOP3` | 0 | 0.000 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_add_nc_u16/VOP3` | 0 | 0.000 | modifier CLAMP refused: unsupported: modifiers on a 16-bit integer operation |
| `v_add_nc_u32/VOP2_SDWA` | 0 | 0.000 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_add_nc_u32/VOP3` | 0 | 0.000 | modifier CLAMP refused: unsupported: integer output modifiers |
| `v_ceil_f16/VOP1_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_ceil_f16/VOP1_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_class_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_class_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_eq_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_eq_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_eq_i16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_eq_i16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_eq_u16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_eq_u16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_ge_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_ge_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_ge_i16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_ge_i16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_ge_u16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_ge_u16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_gt_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |
| `v_cmp_gt_f16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEXT refused: without it: unsupported: a byte select on a 16-bit operation |
| `v_cmp_gt_i16/VOPC_SDWA` | 0 | 0.000 | modifier SRC0_SEL refused: unsupported: a byte select on a 16-bit operation |

… et 169 autres (`catalogue.json`, `gaps`).

## Sonde sans conclusion (refusée pour son propre programme)

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `s_load_dwordx4/SMEM` | 805686 | 2.133 | inconclusive: a descriptor's address or format read as data |
| `s_load_dwordx8/SMEM` | 291070 | 0.771 | inconclusive: a descriptor read only as data |
| `buffer_store_format_d16_x/MUBUF` | 0 | 0.000 | inconclusive: a typed buffer store of some channels or at an offset |
| `buffer_store_format_d16_xy/MUBUF` | 0 | 0.000 | inconclusive: a typed buffer store of some channels or at an offset |
| `buffer_store_format_d16_xyz/MUBUF` | 0 | 0.000 | inconclusive: a typed buffer store of some channels or at an offset |
| `buffer_store_format_x/MUBUF` | 0 | 0.000 | inconclusive: a typed buffer store of some channels or at an offset |
| `buffer_store_format_xy/MUBUF` | 0 | 0.000 | inconclusive: a typed buffer store of some channels or at an offset |
| `buffer_store_format_xyz/MUBUF` | 0 | 0.000 | inconclusive: a typed buffer store of some channels or at an offset |
| `ds_append/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_consume/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_gws_barrier/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_gws_init/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_gws_sema_br/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_gws_sema_p/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_gws_sema_release_all/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_gws_sema_v/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_nop/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_read_addtid_b32/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `ds_write_addtid_b32/DS` | 0 | 0.000 | inconclusive: an LDS address |
| `global_load_dword/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `global_load_dwordx2/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `global_load_dwordx3/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `global_load_dwordx4/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `global_load_sbyte/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `global_load_sshort/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `global_load_ubyte/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `global_load_ushort/GLOBAL` | 0 | 0.000 | inconclusive: a typed root view |
| `image_gather4/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_b/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_b_cl/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_b_cl_o/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_b_o/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c_b/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c_b_cl/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c_b_cl_o/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c_b_o/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c_cl/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c_cl_o/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |
| `image_gather4_c_l/MIMG` | 0 | 0.000 | inconclusive: a descriptor neither loaded nor built |

… et 88 autres (`catalogue.json`, `gaps`).

## Peut-être mal décodées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_fma_legacy_f32/VOP3` | 22823 | 0.060 | name_differs: the decoder says v_mad_legacy_f32 |
| `ds_gws_barrier/DS` | 0 | 0.000 | ADDR: specification 32, decoder none |
| `ds_gws_init/DS` | 0 | 0.000 | ADDR: specification 32, decoder none |
| `ds_gws_sema_br/DS` | 0 | 0.000 | ADDR: specification 32, decoder none |
| `ds_wrap_rtn_b32/DS` | 0 | 0.000 | DATA1: specification 80, decoder none |
| `image_gather4h/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_gather4h_pck/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_gather8h_pck/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_by2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_by4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_mip_by2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_mip_by4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_mip_pck2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_mip_pck4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_pck2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_load_pck4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_c_cd_cl_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_c_cd_cl_o_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_c_cd_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_c_cd_o_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_cd_cl_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_cd_cl_o_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_cd_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_sample_cd_o_g16/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_by2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_by4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_mip_by2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_mip_by4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_mip_pck2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_mip_pck4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_pck2/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `image_store_pck4/MIMG` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `v_add_co_ci_u32/VOP2_SDWA` | 0 | 0.000 | phantom_fields: the decoder reads DST_SEL=2, DST_UNUSED=1, CLAMP=1, OMOD=3 from bits the specification gives to other fields |
| `v_dot8_i32_i4/VOP3P` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `v_fmac_legacy_f32/VOP2` | 0 | 0.000 | name_differs: the decoder says v_mac_legacy_f32 |
| `v_fmac_legacy_f32/VOP3` | 0 | 0.000 | name_differs: the decoder says v_mac_legacy_f32 |
| `v_interp_mov_f32/VOP3` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `v_interp_p1_f32/VOP3` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `v_interp_p2_f32/VOP3` | 0 | 0.000 | no_name: the decoder has no name for the opcode |
| `v_sub_co_ci_u32/VOP2_SDWA` | 0 | 0.000 | phantom_fields: the decoder reads DST_SEL=2, DST_UNUSED=1, CLAMP=1, OMOD=3 from bits the specification gives to other fields |

… et 1 autres (`catalogue.json`, `gaps`).

## Modificateurs ignorés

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

## Approximations

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_fmac_f32/VOP2` | 3103672 | 8.216 | the translation is right up to a choice the host is free to make (SMT) |
| `v_fma_f32/VOP3` | 2052527 | 5.433 | the translation is right up to a choice the host is free to make (SMT) |
| `v_rcp_f32/VOP1` | 349531 | 0.925 | transcendental: the host's precision stands for the console's |
| `v_cos_f16/VOP1` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f16/VOP1_DPP16` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f16/VOP1_DPP8` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f16/VOP1_SDWA` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f16/VOP3` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f32/VOP1` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f32/VOP1_DPP16` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f32/VOP1_DPP8` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f32/VOP1_SDWA` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cos_f32/VOP3` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_cvt_i32_f32/VOP1` | 0 | 0.000 | the translation is right up to a choice the host is free to make (SMT) |
| `v_cvt_u32_f32/VOP1` | 0 | 0.000 | the translation is right up to a choice the host is free to make (SMT) |
| `v_exp_f16/VOP1` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f16/VOP1_DPP16` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f16/VOP1_DPP8` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f16/VOP1_SDWA` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f16/VOP3` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f32/VOP1` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f32/VOP1_DPP16` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f32/VOP1_DPP8` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f32/VOP1_SDWA` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_exp_f32/VOP3` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f16/VOP1` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f16/VOP1_DPP16` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f16/VOP1_DPP8` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f16/VOP1_SDWA` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f16/VOP3` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f32/VOP1` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f32/VOP1_DPP16` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f32/VOP1_DPP8` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f32/VOP1_SDWA` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_log_f32/VOP3` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_rcp_f16/VOP1` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_rcp_f16/VOP1_DPP16` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_rcp_f16/VOP1_DPP8` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_rcp_f16/VOP1_SDWA` | 0 | 0.000 | transcendental: the host's precision stands for the console's |
| `v_rcp_f16/VOP3` | 0 | 0.000 | transcendental: the host's precision stands for the console's |

… et 39 autres (`catalogue.json`, `gaps`).

## Traduites, jamais vérifiées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `s_waitcnt/SOPP` | 2116103 | 5.602 | the probe's translation is accepted; the IR drops it (scheduling only) |
| `s_nop/SOPP` | 576963 | 1.527 | the probe's translation is accepted; the IR drops it (scheduling only) |
| `s_cbranch_execz/SOPP` | 536837 | 1.421 | the probe's translation is accepted; the IR drops it (scheduling only) |
| `s_buffer_load_dword/SMEM` | 525239 | 1.390 | the probe's translation is accepted |
| `s_mov_b64/SOP1` | 484125 | 1.282 | the probe's translation is accepted |
| `v_fma_mix_f32/VOP3P` | 416795 | 1.103 | the probe's translation is accepted |
| `s_buffer_load_dwordx4/SMEM` | 374743 | 0.992 | the probe's translation is accepted |
| `v_rcp_f32/VOP1` | 349531 | 0.925 | the probe's translation is accepted |
| `buffer_load_dword/MUBUF` | 246920 | 0.654 | the probe's translation is accepted |
| `v_fma_legacy_f32/VOP3` | 22823 | 0.060 | the probe's translation is accepted |
| `buffer_atomic_add/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_and/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_cmpswap/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_or/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_smax/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_smin/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_swap/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_umax/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_umin/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_atomic_xor/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_gl0_inv/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_gl1_inv/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_dwordx2/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_dwordx3/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_dwordx4/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_d16_x/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_d16_xy/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_d16_xyz/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_d16_xyzw/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_x/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_xy/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_xyz/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_format_xyzw/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_sbyte/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_sshort/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_ubyte/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_load_ushort/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_store_byte/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_store_dword/MUBUF` | 0 | 0.000 | the probe's translation is accepted |
| `buffer_store_dwordx2/MUBUF` | 0 | 0.000 | the probe's translation is accepted |

… et 939 autres (`catalogue.json`, `gaps`).

## Réfutées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_fmac_legacy_f32/VOP2` | 0 | 0.000 | crates/larp-shader/vir/smt_tests.rs::every_lane_entry_is_validated, crates/larp-shader/vir/smt_tests.rs:195 (mac_legacy_case(true)) (derived) |
| `v_fmac_legacy_f32/VOP3` | 0 | 0.000 | crates/larp-shader/vir/smt_tests.rs:195 (mac_legacy_case(true)) (derived) |

## Prouvées

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `v_mul_legacy_f32/VOP2` | 4707910 | 12.463 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_mul_legacy_f32 |
| `v_mov_b32/VOP1` | 1868843 | 4.947 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_mov_b32 |
| `v_sub_f32/VOP2` | 1010354 | 2.675 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_sub_f32 |
| `v_add_f32/VOP2` | 962091 | 2.547 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_add_f32 |
| `v_and_b32/VOP2` | 552854 | 1.464 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_and_b32 |
| `v_mul_f32/VOP2` | 326760 | 0.865 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_mul_f32 |
| `v_add_nc_u32/VOP2` | 306176 | 0.811 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_add_nc_u32 |
| `v_cvt_f32_u32/VOP1` | 259926 | 0.688 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_cvt_f32_u32 |
| `v_lshrrev_b32/VOP2` | 246544 | 0.653 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_lshrrev_b32 |
| `v_max_f32/VOP2` | 235409 | 0.623 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_max_f32 |
| `v_min_f32/VOP2` | 80573 | 0.213 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_min_f32 |
| `v_ashrrev_i32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_ashrrev_i32 |
| `v_bfe_i32/VOP3` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_bfe_i32 |
| `v_bfe_u32/VOP3` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_bfe_u32 |
| `v_cvt_f16_f32/VOP1` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_cvt_f16_f32 |
| `v_cvt_f32_f16/VOP1` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_cvt_f32_f16 |
| `v_cvt_f32_i32/VOP1` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_cvt_f32_i32 |
| `v_lshlrev_b32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_lshlrev_b32 |
| `v_max_i32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_max_i32 |
| `v_max_u32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_max_u32 |
| `v_min_i32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_min_i32 |
| `v_min_u32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_min_u32 |
| `v_mul_lo_u32/VOP3` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_mul_lo_u32 |
| `v_or_b32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_or_b32 |
| `v_sub_nc_u32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_sub_nc_u32 |
| `v_xor_b32/VOP2` | 0 | 0.000 | MODE: round to nearest even, denormals kept (Mode::SPEC); host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve)); reference: the entry of vir/table.rs for v_xor_b32 |

## Effets implicites : l'IR et la spécification diffèrent

| Forme | Occurrences | Part (%) | Pourquoi |
| --- | ---: | ---: | --- |
| `ds_append/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_consume/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_barrier/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_init/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_br/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_p/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_release_all/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `ds_gws_sema_v/DS` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `v_interp_p1ll_f16/VOP3` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `v_interp_p1lv_f16/VOP3` | 0 | 0.000 | the IR reads M0, the specification does not say so |
| `v_interp_p2_f16/VOP3` | 0 | 0.000 | the IR reads M0, the specification does not say so |

## Opcodes que le décodeur nomme et que RDNA 2 ne définit pas

| Classe | Opcode | Nom du décodeur | Nom RDNA 1 | Occurrences |
| --- | ---: | --- | --- | ---: |
| DS | 0x80 | `ds_add_src2_u32` | - | 0 |
| DS | 0x81 | `ds_sub_src2_u32` | - | 0 |
| DS | 0x82 | `ds_rsub_src2_u32` | - | 0 |
| DS | 0x83 | `ds_inc_src2_u32` | - | 0 |
| DS | 0x84 | `ds_dec_src2_u32` | - | 0 |
| DS | 0x85 | `ds_min_src2_i32` | - | 0 |
| DS | 0x86 | `ds_max_src2_i32` | - | 0 |
| DS | 0x87 | `ds_min_src2_u32` | - | 0 |
| DS | 0x88 | `ds_max_src2_u32` | - | 0 |
| DS | 0x89 | `ds_and_src2_b32` | - | 0 |
| DS | 0x8a | `ds_or_src2_b32` | - | 0 |
| DS | 0x8b | `ds_xor_src2_b32` | - | 0 |
| DS | 0x8d | `ds_write_src2_b32` | - | 0 |
| DS | 0x92 | `ds_min_src2_f32` | - | 0 |
| DS | 0x93 | `ds_max_src2_f32` | - | 0 |
| DS | 0x95 | `ds_add_src2_f32` | - | 0 |
| DS | 0xc0 | `ds_add_src2_u64` | - | 0 |
| DS | 0xc1 | `ds_sub_src2_u64` | - | 0 |
| DS | 0xc2 | `ds_rsub_src2_u64` | - | 0 |
| DS | 0xc3 | `ds_inc_src2_u64` | - | 0 |
| DS | 0xc4 | `ds_dec_src2_u64` | - | 0 |
| DS | 0xc5 | `ds_min_src2_i64` | - | 0 |
| DS | 0xc6 | `ds_max_src2_i64` | - | 0 |
| DS | 0xc7 | `ds_min_src2_u64` | - | 0 |
| DS | 0xc8 | `ds_max_src2_u64` | - | 0 |
| DS | 0xc9 | `ds_and_src2_b64` | - | 0 |
| DS | 0xca | `ds_or_src2_b64` | - | 0 |
| DS | 0xcb | `ds_xor_src2_b64` | - | 0 |
| DS | 0xcd | `ds_write_src2_b64` | - | 0 |
| DS | 0xd2 | `ds_min_src2_f64` | - | 0 |
| DS | 0xd3 | `ds_max_src2_f64` | - | 0 |
| SMEM | 0x5 | `s_scratch_load_dword` | `s_scratch_load_dword` | 0 |
| SMEM | 0x6 | `s_scratch_load_dwordx2` | `s_scratch_load_dwordx2` | 0 |
| SMEM | 0x7 | `s_scratch_load_dwordx4` | `s_scratch_load_dwordx4` | 0 |
| SMEM | 0x10 | `s_store_dword` | - | 0 |
| SMEM | 0x11 | `s_store_dwordx2` | - | 0 |
| SMEM | 0x12 | `s_store_dwordx4` | - | 0 |
| SMEM | 0x15 | `s_scratch_store_dword` | - | 0 |
| SMEM | 0x16 | `s_scratch_store_dwordx2` | - | 0 |
| SMEM | 0x17 | `s_scratch_store_dwordx4` | - | 0 |
| SMEM | 0x18 | `s_buffer_store_dword` | - | 0 |
| SMEM | 0x19 | `s_buffer_store_dwordx2` | - | 0 |
| SMEM | 0x1a | `s_buffer_store_dwordx4` | - | 0 |
| SMEM | 0x21 | `s_dcache_wb` | - | 0 |
| SMEM | 0x26 | `s_atc_probe` | `s_atc_probe` | 0 |
| SMEM | 0x27 | `s_atc_probe_buffer` | `s_atc_probe_buffer` | 0 |
| SMEM | 0x28 | `s_dcache_discard` | - | 0 |
| SMEM | 0x29 | `s_dcache_discard_x2` | - | 0 |
| SMEM | 0x2a | `s_get_waveid_in_workgroup` | `s_get_waveid_in_workgroup` | 0 |
| SMEM | 0x40 | `s_buffer_atomic_swap` | - | 0 |
| SMEM | 0x41 | `s_buffer_atomic_cmpswap` | - | 0 |
| SMEM | 0x42 | `s_buffer_atomic_add` | - | 0 |
| SMEM | 0x43 | `s_buffer_atomic_sub` | - | 0 |
| SMEM | 0x44 | `s_buffer_atomic_smin` | - | 0 |
| SMEM | 0x45 | `s_buffer_atomic_umin` | - | 0 |
| SMEM | 0x46 | `s_buffer_atomic_smax` | - | 0 |
| SMEM | 0x47 | `s_buffer_atomic_umax` | - | 0 |
| SMEM | 0x48 | `s_buffer_atomic_and` | - | 0 |
| SMEM | 0x49 | `s_buffer_atomic_or` | - | 0 |
| SMEM | 0x4a | `s_buffer_atomic_xor` | - | 0 |
| SMEM | 0x4b | `s_buffer_atomic_inc` | - | 0 |
| SMEM | 0x4c | `s_buffer_atomic_dec` | - | 0 |
| SMEM | 0x60 | `s_buffer_atomic_swap_x2` | - | 0 |
| SMEM | 0x61 | `s_buffer_atomic_cmpswap_x2` | - | 0 |
| SMEM | 0x62 | `s_buffer_atomic_add_x2` | - | 0 |
| SMEM | 0x63 | `s_buffer_atomic_sub_x2` | - | 0 |
| SMEM | 0x64 | `s_buffer_atomic_smin_x2` | - | 0 |
| SMEM | 0x65 | `s_buffer_atomic_umin_x2` | - | 0 |
| SMEM | 0x66 | `s_buffer_atomic_smax_x2` | - | 0 |
| SMEM | 0x67 | `s_buffer_atomic_umax_x2` | - | 0 |
| SMEM | 0x68 | `s_buffer_atomic_and_x2` | - | 0 |
| SMEM | 0x69 | `s_buffer_atomic_or_x2` | - | 0 |
| SMEM | 0x6a | `s_buffer_atomic_xor_x2` | - | 0 |
| SMEM | 0x6b | `s_buffer_atomic_inc_x2` | - | 0 |
| SMEM | 0x6c | `s_buffer_atomic_dec_x2` | - | 0 |
| SMEM | 0x80 | `s_atomic_swap` | - | 0 |
| SMEM | 0x81 | `s_atomic_cmpswap` | - | 0 |
| SMEM | 0x82 | `s_atomic_add` | - | 0 |
| SMEM | 0x83 | `s_atomic_sub` | - | 0 |
| SMEM | 0x84 | `s_atomic_smin` | - | 0 |
| SMEM | 0x85 | `s_atomic_umin` | - | 0 |
| SMEM | 0x86 | `s_atomic_smax` | - | 0 |
| SMEM | 0x87 | `s_atomic_umax` | - | 0 |
| SMEM | 0x88 | `s_atomic_and` | - | 0 |
| SMEM | 0x89 | `s_atomic_or` | - | 0 |
| SMEM | 0x8a | `s_atomic_xor` | - | 0 |
| SMEM | 0x8b | `s_atomic_inc` | - | 0 |
| SMEM | 0x8c | `s_atomic_dec` | - | 0 |
| SMEM | 0xa0 | `s_atomic_swap_x2` | - | 0 |
| SMEM | 0xa1 | `s_atomic_cmpswap_x2` | - | 0 |
| SMEM | 0xa2 | `s_atomic_add_x2` | - | 0 |
| SMEM | 0xa3 | `s_atomic_sub_x2` | - | 0 |
| SMEM | 0xa4 | `s_atomic_smin_x2` | - | 0 |
| SMEM | 0xa5 | `s_atomic_umin_x2` | - | 0 |
| SMEM | 0xa6 | `s_atomic_smax_x2` | - | 0 |
| SMEM | 0xa7 | `s_atomic_umax_x2` | - | 0 |
| SMEM | 0xa8 | `s_atomic_and_x2` | - | 0 |
| SMEM | 0xa9 | `s_atomic_or_x2` | - | 0 |
| SMEM | 0xaa | `s_atomic_xor_x2` | - | 0 |
| SMEM | 0xab | `s_atomic_inc_x2` | - | 0 |
| SMEM | 0xac | `s_atomic_dec_x2` | - | 0 |
| SOP1 | 0x35 | `s_mov_fed_b32` | - | 0 |
| SOPP | 0x22 | `s_wait_idle` | `s_wait_idle` | 0 |
| VOP2 | 0x1f | `v_mac_f32` | `v_mac_f32` | 0 |
| VOP2 | 0x20 | `v_madmk_f32` | `v_madmk_f32` | 0 |
| VOP2 | 0x21 | `v_madak_f32` | `v_madak_f32` | 0 |
| VOP3 | 0x102 | `v_dot2c_f32_f16` | - | 0 |
| VOP3 | 0x10d | `v_dot4c_i32_i8` | - | 0 |
| VOP3 | 0x11f | `v_mac_f32` | `v_mac_f32` | 0 |
| VOP3 | 0x120 | `v_madmk_f32` | - | 0 |
| VOP3 | 0x121 | `v_madak_f32` | - | 0 |
| VOP3 | 0x12c | `v_fmamk_f32` | - | 0 |
| VOP3 | 0x12d | `v_fmaak_f32` | - | 0 |
| VOP3 | 0x137 | `v_fmamk_f16` | - | 0 |
| VOP3 | 0x138 | `v_fmaak_f16` | - | 0 |
| VOP3 | 0x13c | `v_pk_fmac_f16` | - | 0 |
| VOP3 | 0x141 | `v_mad_f32` | `v_mad_f32` | 0 |
| VOP3 | 0x16b | `v_mul_lo_i32` | - | 0 |
| VOP3 | 0x1e5 | `v_swap_b32` | - | 0 |
| VOP3 | 0x1e8 | `v_swaprel_b32` | - | 0 |
