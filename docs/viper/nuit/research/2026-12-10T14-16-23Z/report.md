# Boucle de recherche : session 2026-12-10T14-16-23Z

Engendré par `viper-lab research run` (`viper.research/1`), commit `2ff7ec60`. Rien ici n'a tourné sur la carte ; un coût statique ou un compte n'est pas une vitesse. Journal : `journal.jsonl`.

Budget : 600 s de temps réel, 2000 appels au solveur. Dépensé : 577 s, 0 appels.

## Entrées

| Groupe | Empreinte |
|---|---|
| fuzzer | `b109dfa87472abd5` |
| hardware | `1423750dacf561c4` |
| lab | `d740743b2874f953` |
| register | `154600f11e8fbfbb` |
| registry | `1edba72dcf742938` |
| synth | `a1eb7ba0356c173d` |
| tools | `7c053104542edfad` |
| translator | `9a34a4a20a5e3b50` |
| usage | `5245518132be3d9e` |
| verdicts | `e2116789ed6e9ba1` |
| vir | `c774cd3420171b42` |

Outils : hardware : RX 6700 XT (gfx1031) ; rustc : rustc 1.98.1 (48a229cea 2026-09-01) ; viper-lab : 0.1.0 ; z3 : Z3 version 5.5.0 - 64 bit.

## Nouveau depuis la session précédente

Session précédente `2026-12-10T13-58-19Z` ; entrées changées : registry ; 55 éléments nouveaux.

- `fuzz-explore:0x300007d00`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_JOIN_EDGES=0`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_LEGACY_MUL_FORM=or`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_LEGACY_MUL_PROOFS=1`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_LOOP_EXIT=0`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=all`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=bfe`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=bfm`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=mad24`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=med3`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=mul24`
- `fuzz-gate:LARP_HALF_ROUND=add,LARP_WAVE_FLOW=proven`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_LEGACY_MUL_FORM=or`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_LEGACY_MUL_PROOFS=1`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_LOOP_EXIT=0`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=all`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=bfe`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=bfm`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=mad24`
- `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=med3`

## Ce qui a tourné

| Action | Éléments | Statut | Secondes | Appels z3 | Payés | Note |
|---|---|---|---:|---:|---:|---|
| build | `build:larp-shader-tests` | done | 0 | 0 | 1 |  |
| fuzz | `fuzz-explore:0x300005dc0` | done | 26 | 0 | 1 | 4000 programs judged |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=all,LARP_WAVE_FLOW=proven` | done | 86 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=bfe,LARP_WAVE_FLOW=proven` | done | 68 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=bfm,LARP_WAVE_FLOW=proven` | done | 64 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=mad24,LARP_WAVE_FLOW=proven` | done | 63 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=med3,LARP_WAVE_FLOW=proven` | done | 64 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=mul24,LARP_WAVE_FLOW=proven` | done | 66 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_HALF_ROUND=add,LARP_JOIN_EDGES=0` | done | 41 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_HALF_ROUND=add,LARP_LEGACY_MUL_FORM=or` | done | 31 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_HALF_ROUND=add,LARP_LEGACY_MUL_PROOFS=1` | done | 43 | 0 | 1 |  |
| fuzz | `fuzz-explore:0x300006d60` | done | 24 | 0 | 0 | 4000 programs judged |

## Trouvé, prouvé, réfuté

- 1 programs disagree with the console under the default settings: 0x300006c83; reproduce: LARP_FUZZ_GEN=spec LARP_FUZZ_START=0x300006c83 LARP_FUZZ_SEEDS=1 LARP_FUZZ_PASSES=default cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
- gate LARP_SYNTH_RULES=all,LARP_WAVE_FLOW=proven accepted: 4000 programs, 2782 translations changed, no finding added
- gate LARP_SYNTH_RULES=bfe,LARP_WAVE_FLOW=proven accepted: 4000 programs, 2664 translations changed, no finding added
- gate LARP_SYNTH_RULES=bfm,LARP_WAVE_FLOW=proven accepted: 4000 programs, 2675 translations changed, no finding added
- gate LARP_SYNTH_RULES=mad24,LARP_WAVE_FLOW=proven accepted: 4000 programs, 2656 translations changed, no finding added
- gate LARP_SYNTH_RULES=med3,LARP_WAVE_FLOW=proven accepted: 4000 programs, 2645 translations changed, no finding added
- gate LARP_SYNTH_RULES=mul24,LARP_WAVE_FLOW=proven accepted: 4000 programs, 2691 translations changed, no finding added
- gate LARP_HALF_ROUND=add,LARP_JOIN_EDGES=0 accepted: 4000 programs, 3048 translations changed, no finding added
- gate LARP_HALF_ROUND=add,LARP_LEGACY_MUL_FORM=or accepted: 4000 programs, 2437 translations changed, no finding added
- gate LARP_HALF_ROUND=add,LARP_LEGACY_MUL_PROOFS=1 accepted: 4000 programs, 775 translations changed, no finding added

## Réutilisé et invalidé

Résultats repris du journal, entrées inchangées : fuzz-gate 16, properties-recheck 1, synth-cheaper 1, synth-decide 1, tv-recheck 1.

7 résultats invalidés par un changement d'entrée :

- `applies:exported` : registry
- `measure:LARP_SYNTH_RULES=bfe` : registry
- `measure:LARP_SYNTH_RULES=bfm` : registry
- `measure:LARP_SYNTH_RULES=mad24` : registry
- `measure:LARP_SYNTH_RULES=med3` : registry
- `measure:LARP_SYNTH_RULES=mul24` : registry
- `rules-recheck:exported` : registry

## Ce que la boucle a appris

Probabilité qu'un élément du genre paie : moyenne de la loi bêta du genre avant et après la session (a priori de force 2) ; coût appris par unité (problème, millier de graines, ou exécution).

| Genre | Ce qu'il fait | Essais | Payés | p avant | p après | s par unité | appels par unité |
|---|---|---:|---:|---:|---:|---:|---:|
| catalogue | rebuild the catalogue | 1 | 1 | 0.967 | 0.967 | 15 | 0 |
| build | build larp-shader's tests in release | 3 | 3 | 0.975 | 0.980 | 150 | 0 |
| synth-exact | synthesise an exact translation for a refuted form | 0 | 0 | 0.300 | 0.300 | 120 | 60 |
| synth-cheaper | search a cheaper exact form further | 1 | 0 | 0.200 | 0.200 | 266 | 46 |
| synth-decide | decide a verification z3 left unknown, with more time | 2 | 1 | 0.400 | 0.400 | 108 | 24 |
| tv-extend | validate a form with a spec and no verdict | 3 | 0 | 0.200 | 0.200 | 210 | 1375 |
| tv-recheck | validate every form again after a change | 1 | 1 | 0.933 | 0.933 | 274 | 1384 |
| rules-recheck | prove the exported rules again on the DXIL they make | 1 | 1 | 0.933 | 0.933 | 65 | 220 |
| properties-recheck | decide the fuzzer's properties again | 1 | 1 | 0.933 | 0.933 | 160 | 30 |
| fuzz-gate | gate a switch or a pair of switches by the fuzzer | 25 | 22 | 0.789 | 0.859 | 12 | 0 |
| fuzz-explore | fuzz new seeds of the spec generator | 3 | 1 | 0.067 | 0.240 | 9 | 0 |

## Prochains éléments de la boucle

| Élément | Poids (%) | Valeur | Secondes attendues | Valeur par seconde | Pourquoi |
|---|---:|---:|---:|---:|---|
| `fuzz-explore:0x300007d00` | 11.477 | 0.01851 | 37 | 4.95e-4 | 11.48 % of the title is in forms only implemented |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_LOOP_EXIT=0` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_LOOP_EXIT=0 each accepted alone, never together |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=all` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_SYNTH_RULES=all each accepted alone, never together |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=bfe` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_SYNTH_RULES=bfe each accepted alone, never together |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=bfm` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_SYNTH_RULES=bfm each accepted alone, never together |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=mad24` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_SYNTH_RULES=mad24 each accepted alone, never together |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=med3` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_SYNTH_RULES=med3 each accepted alone, never together |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_SYNTH_RULES=mul24` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_SYNTH_RULES=mul24 each accepted alone, never together |
| `fuzz-gate:LARP_HALF_ROUND=add,LARP_WAVE_FLOW=proven` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_HALF_ROUND=add and LARP_WAVE_FLOW=proven each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_LEGACY_MUL_FORM=or` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_LEGACY_MUL_FORM=or each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_LEGACY_MUL_PROOFS=1` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_LEGACY_MUL_PROOFS=1 each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_LOOP_EXIT=0` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_LOOP_EXIT=0 each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=all` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_SYNTH_RULES=all each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=bfe` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_SYNTH_RULES=bfe each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=bfm` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_SYNTH_RULES=bfm each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=mad24` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_SYNTH_RULES=mad24 each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=med3` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_SYNTH_RULES=med3 each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_SYNTH_RULES=mul24` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_SYNTH_RULES=mul24 each accepted alone, never together |
| `fuzz-gate:LARP_JOIN_EDGES=0,LARP_WAVE_FLOW=proven` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_JOIN_EDGES=0 and LARP_WAVE_FLOW=proven each accepted alone, never together |
| `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1,LARP_LOOP_EXIT=0` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_LEGACY_MUL_PROOFS=1 and LARP_LOOP_EXIT=0 each accepted alone, never together |
| `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1,LARP_SYNTH_RULES=all` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_LEGACY_MUL_PROOFS=1 and LARP_SYNTH_RULES=all each accepted alone, never together |
| `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1,LARP_SYNTH_RULES=bfe` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_LEGACY_MUL_PROOFS=1 and LARP_SYNTH_RULES=bfe each accepted alone, never together |
| `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1,LARP_SYNTH_RULES=bfm` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_LEGACY_MUL_PROOFS=1 and LARP_SYNTH_RULES=bfm each accepted alone, never together |
| `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1,LARP_SYNTH_RULES=mad24` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_LEGACY_MUL_PROOFS=1 and LARP_SYNTH_RULES=mad24 each accepted alone, never together |
| `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1,LARP_SYNTH_RULES=med3` | 1.000 | 0.00500 | 49 | 1.03e-4 | LARP_LEGACY_MUL_PROOFS=1 and LARP_SYNTH_RULES=med3 each accepted alone, never together |

… et 19 autres (`report.json`).

## Plan pour Codex

- `codex/research-2026-12-10T14-16-23Z-autolab.json`
- `codex/research-2026-12-10T14-16-23Z-applies.json`
- `codex/research-2026-12-10T14-16-23Z-probes.json`
- `codex/codex.md` : les commandes

| Élément | Poids (%) | Valeur | Pourquoi |
|---|---:|---:|---|
| `probe:allowed host freedom: FMad fused or not (the RX 6700 XT does not fuse: inexact there, known L1)` | 41.691 | 0.14592 | forms exact only up to this freedom of the host: what the card does settles it |
| `probe:allowed host freedom: a division within D3D's 2.5 ULP` | 3.701 | 0.01295 | forms exact only up to this freedom of the host: what the card does settles it |
| `probe:allowed host freedom: which zero FMin and FMax give` | 1.673 | 0.00586 | forms exact only up to this freedom of the host: what the card does settles it |
| `probe:C2` | 1.000 | 0.00350 | open question: Produit legacy (v_mul_legacy_f32, v_fma/fmac_legacy_f32) : le test du zéro a-t-il lieu avant ou après la mise à zéro des dénormaux d'entrée demandée par MODE ? ; protocol on RX 6700 XT (gfx1031): s_setreg MODE.FP_DENORM f32 = 0 (vidés), puis v_mul_legacy_f32 sur (0x00000001, +inf), (0x00000001, -1.0), (0x80000001, qNaN) ; AfterFlush donne +0 aux trois, BeforeFlush NaN, -0 (vidé) et NaN. Répéter v_fma_legacy_f32 avec C = 1.0. ; its way is HIP: waits for the owner's decision to install it |
| `probe:dx10-clamp` | 1.000 | 0.00350 | open question: Le modificateur clamp rend-il 0 pour un NaN (MODE.DX10_CLAMP posé) ou le laisse-t-il passer (DX10_CLAMP clair), et quel bit le titre pose-t-il ? ; protocol on RX 6700 XT (gfx1031): Recenser le bit 21 de SPI_SHADER_PGM_RSRC1 dans les enregistrements du titre ; sur la carte, asuint(saturate(asfloat(0x7fc00001))) et la liste RGA du shader. |
| `probe:med3-zeros` | 1.000 | 0.00350 | open question: v_med3_f32 / v_med3_f16 avec des zéros de signes différents : -0 est-il ordonné sous +0, ou les zéros sont-ils égaux comme dans le pseudo-code (==) ? ; protocol on RX 6700 XT (gfx1031): AGSMed3F sur les triplets de zéros des vecteurs med3-*, lus en mémoire ; comparer les bits. |
| `probe:minmax-deux-nan` | 1.000 | 0.00350 | open question: v_min_f32 / v_max_f32 avec deux NaN (IEEE = 0) : le résultat est-il src0 ou src1 ? ; protocol on RX 6700 XT (gfx1031): a = 0x7f800001, b = 0x7fc00002 lus en mémoire, puis inversés ; écrire asuint(min(a, b)) et asuint(max(a, b)) ; noter src0/src1 depuis RGA. |
| `probe:nan-defaut` | 1.000 | 0.00350 | open question: Quel NaN une opération flottante produit-elle quand aucun opérande n'est un NaN (0 × inf, inf - inf, racine d'un négatif) : 0xFFC00000 ou 0x7FC00000 ? ; protocol on RX 6700 XT (gfx1031): Lire en tampon a = 0, b = +inf, écrire asuint(a * b) ; idem inf - inf et sqrt(-1). Comparer à 0xFFC00000. |
| `probe:nan-priorite` | 1.000 | 0.00350 | open question: Quand une opération à plusieurs sources voit plusieurs NaN, ou un produit invalide (0 × inf) avec un NaN en C, quel NaN rend-elle ? ; protocol on RX 6700 XT (gfx1031): v_fma_f32(0, +inf, 0x7fc00123) et v_fma_f32(0x7fc00001, 0x7fc00002, 0x7fc00003), v_mul_legacy_f32(0x7fc00001, 0x7fc00002), v_add_f32(0x7fc00001, 0x7fc00002), IEEE = 0 puis 1 ; lire les bits. ; its way is HIP: waits for the owner's decision to install it |
| `probe:omod` | 1.000 | 0.00350 | open question: Quand le modificateur de sortie OMOD (mul:2, mul:4, div:2) s'applique-t-il : toujours, seulement avec IEEE = 0, ou seulement avec IEEE = 0 et les dénormaux de sortie du type du résultat vidés ? ; protocol on RX 6700 XT (gfx1031): s_setreg MODE (FP_DENORM f32 et f16/f64, IEEE) ; v_mul_f32 et v_mul_f16 avec mul:2 et div:2 sur 1.0 et sur le plus petit normal ; quatre MODE : (vidés, IEEE 0), (gardés, IEEE 0), (vidés, IEEE 1), (f32 vidés, f16 gardés = MODE du titre). ; its way is HIP: waits for the owner's decision to install it |
| `probe:omod-ordre` | 1.000 | 0.00350 | open question: Quand OMOD s'applique à un résultat f16 ou à une conversion vers un format plus étroit, est-il appliqué après l'arrondi au format de destination (puis mise à zéro de sortie) ou avant ? ; protocol on RX 6700 XT (gfx1031): MODE f16 vidés et IEEE = 0 ; v_mul_f16 div:2 sur (1.5, 65504), v_cvt_f16_f32 mul:2 sur 0xb87fe800, v_cvt_f32_f64 mul:2 sur 0xb80fffffe8000000 ; RoundThenScale donne 0x7c00, +0, +0. ; its way is HIP: waits for the owner's decision to install it |
| `probe:snan-ieee0` | 1.000 | 0.00350 | open question: Avec MODE.IEEE = 0, un NaN signalant en opérande ressort-il tel quel (bit silencieux à 0) ou rendu silencieux ? ; protocol on RX 6700 XT (gfx1031): Sous IEEE = 0 puis 1 (s_setreg), v_add_f32, v_mul_f32, v_fma_f32, v_mul_legacy_f32 avec 0x7f800001 et 1.0 ; lire les bits. ; its way is HIP: waits for the owner's decision to install it |
| `measure:LARP_SYNTH_RULES=bfe` | 0.000 | 0.00004 | family bfe never measured on the card |
| `measure:LARP_SYNTH_RULES=bfm` | 0.000 | 0.00004 | family bfm never measured on the card |
| `measure:LARP_SYNTH_RULES=mad24` | 0.000 | 0.00004 | family mad24 never measured on the card |
| `measure:LARP_SYNTH_RULES=med3` | 0.000 | 0.00004 | family med3 never measured on the card |
| `measure:LARP_SYNTH_RULES=mul24` | 0.000 | 0.00004 | family mul24 never measured on the card |
| `probe:allowed host freedom: a float out of an integer's range (D3D saturates)` | 0.000 | 0.00003 | forms exact only up to this freedom of the host: what the card does settles it |
| `probe:allowed host freedom: the sign and payload of a NaN` | 0.000 | 0.00003 | forms exact only up to this freedom of the host: what the card does settles it |
| `applies:exported` | 0.000 | 0.00002 | no site of the rules counted in the title's dump |

## Pour les personnes

### needs-problem (18)

| Élément | Poids (%) | Valeur | Pourquoi |
|---|---:|---:|---|
| `needs-problem:v_fmac_f32` | 9.100 | 0.02275 | v_fmac_f32 is 9.100 % of the title and no synthesis problem states it |
| `needs-problem:v_mov_b32` | 4.947 | 0.01237 | v_mov_b32 is 4.947 % of the title and no synthesis problem states it |
| `needs-problem:v_cndmask_b32` | 3.375 | 0.00844 | v_cndmask_b32 is 3.375 % of the title and no synthesis problem states it |
| `needs-problem:s_mov_b32` | 3.285 | 0.00821 | s_mov_b32 is 3.285 % of the title and no synthesis problem states it |
| `needs-problem:v_sub_f32` | 2.675 | 0.00669 | v_sub_f32 is 2.675 % of the title and no synthesis problem states it |
| `needs-problem:v_add_f32` | 2.547 | 0.00637 | v_add_f32 is 2.547 % of the title and no synthesis problem states it |
| `needs-problem:v_and_b32` | 1.464 | 0.00366 | v_and_b32 is 1.464 % of the title and no synthesis problem states it |
| `needs-problem:s_and_b32` | 1.283 | 0.00321 | s_and_b32 is 1.283 % of the title and no synthesis problem states it |
| `needs-problem:s_add_i32` | 1.182 | 0.00296 | s_add_i32 is 1.182 % of the title and no synthesis problem states it |
| `needs-problem:v_fma_mix_f32` | 1.103 | 0.00276 | v_fma_mix_f32 is 1.103 % of the title and no synthesis problem states it |
| `needs-problem:v_rcp_f32` | 0.925 | 0.00231 | v_rcp_f32 is 0.925 % of the title and no synthesis problem states it |
| `needs-problem:v_max_f32` | 0.922 | 0.00230 | v_max_f32 is 0.922 % of the title and no synthesis problem states it |
| `needs-problem:v_mul_f32` | 0.865 | 0.00216 | v_mul_f32 is 0.865 % of the title and no synthesis problem states it |
| `needs-problem:v_add_nc_u32` | 0.811 | 0.00203 | v_add_nc_u32 is 0.811 % of the title and no synthesis problem states it |
| `needs-problem:v_cvt_f32_u32` | 0.688 | 0.00172 | v_cvt_f32_u32 is 0.688 % of the title and no synthesis problem states it |

… et 3 autres (`report.json`).

### needs-question (4)

| Élément | Poids (%) | Valeur | Pourquoi |
|---|---:|---:|---|
| `needs-question:O1` | 5.433 | 0.01087 | v_cvt_f32_i32/VOP3 refuted as O1, which no register question names ; v_cvt_f32_u32/VOP3 refuted as O1, which no register question names ; v_fract_f32/VOP3 refuted as O1, which no register question names ; v_trunc_f32/VOP3 refuted as O1, which no register question names ; v_ceil_f32/VOP3 refuted as O1, which no register question names ; v_rndne_f32/VOP3 refuted as O1, which no register question names ; v_floor_f32/VOP3 refuted as O1, which no register question names ; v_rcp_f32/VOP3 refuted as O1, which no register question names ; v_add_f32/VOP3 refuted as O1, which no register question names ; v_sub_f32/VOP3 refuted as O1, which no register question names ; v_subrev_f32/VOP3 refuted as O1, which no register question names ; v_mul_legacy_f32/VOP3 refuted as O1, which no register question names ; v_mul_f32/VOP3 refuted as O1, which no register question names ; v_min_f32/VOP3 refuted as O1, which no register question names ; v_max_f32/VOP3 refuted as O1, which no register question names ; v_fmac_f32/VOP3 refuted as O1, which no register question names ; v_fma_f32/VOP3 refuted as O1, which no register question names ; v_min3_f32/VOP3 refuted as O1, which no register question names ; v_max3_f32/VOP3 refuted as O1, which no register question names ; v_med3_f32/VOP3 refuted as O1, which no register question names ; the fuzzer's known area "the output modifier where output denormals are kept (O1)" has no question in the register |
| `needs-question:F3` | 1.000 | 0.00200 | v_fract_f32/VOP1 refuted as F3, which no register question names ; v_fract_f32/VOP3 refuted as F3, which no register question names ; the fuzzer's known area "v_fract_f32 kept below 1 (F3)" has no question in the register |
| `needs-question:H2` | 1.000 | 0.00200 | the fuzzer's known area "the high half of an inline constant read as a half (H2)" has no question in the register |
| `needs-question:F4` | 0.000 | 0.00002 | v_div_fmas_f32/VOP3 refuted as F4, which no register question names |

### needs-smt-form (3)

| Élément | Poids (%) | Valeur | Pourquoi |
|---|---:|---:|---|
| `needs-smt-form:s_load_dwordx4/SMEM` | 2.133 | 0.00533 | the sweep ran under these inputs and gave it no verdict: vir/smt_forms.rs has no form of it |
| `needs-smt-form:s_buffer_load_dword/SMEM` | 1.390 | 0.00348 | the sweep ran under these inputs and gave it no verdict: vir/smt_forms.rs has no form of it |
| `needs-smt-form:s_load_dwordx8/SMEM` | 0.771 | 0.00193 | the sweep ran under these inputs and gave it no verdict: vir/smt_forms.rs has no form of it |

### needs-spec (6)

| Élément | Poids (%) | Valeur | Pourquoi |
|---|---:|---:|---|
| `needs-spec:s_waitcnt/SOPP` | 5.602 | 0.01681 | s_waitcnt/SOPP is used and no vir table entry states it |
| `needs-spec:s_nop/SOPP` | 1.527 | 0.00458 | s_nop/SOPP is used and no vir table entry states it |
| `needs-spec:s_cbranch_execz/SOPP` | 1.421 | 0.00426 | s_cbranch_execz/SOPP is used and no vir table entry states it |
| `needs-spec:s_mov_b64/SOP1` | 1.282 | 0.00384 | s_mov_b64/SOP1 is used and no vir table entry states it |
| `needs-spec:s_buffer_load_dwordx4/SMEM` | 0.992 | 0.00298 | s_buffer_load_dwordx4/SMEM is used and no vir table entry states it |
| `needs-spec:buffer_load_dword/MUBUF` | 0.654 | 0.00196 | buffer_load_dword/MUBUF is used and no vir table entry states it |

### propose-export (18)

| Élément | Poids (%) | Valeur | Pourquoi |
|---|---:|---:|---|
| `propose-export:legacy-mul/kept` | 13.546 | 0.03387 | 5 proved rules, none exported |
| `propose-export:legacy-mul/kept/integer-tests` | 13.546 | 0.03387 | 1 proved rules, none exported |
| `propose-export:legacy-mul/title` | 13.546 | 0.03387 | 5 proved rules, none exported |
| `propose-export:legacy-mul/title-test-before-flush/integer-tests` | 13.546 | 0.03387 | 1 proved rules, none exported |
| `propose-export:legacy-mul/title/integer-tests` | 13.546 | 0.03387 | 3 proved rules, none exported |
| `propose-export:fma/kept/decode-normal` | 5.433 | 0.01358 | 1 proved rules, none exported |
| `propose-export:fma/kept/minus-zero` | 5.433 | 0.01358 | 2 proved rules, none exported |
| `propose-export:fma/title/decode-normal` | 5.433 | 0.01358 | 1 proved rules, none exported |
| `propose-export:fma/title/minus-zero` | 5.433 | 0.01358 | 1 proved rules, none exported |
| `propose-export:fma/title/negate` | 5.433 | 0.01358 | 1 proved rules, none exported |
| `propose-export:int/bfe-u32-8-4` | 0.000 | 0.00003 | 1 proved rules, none exported |
| `propose-export:int/bfi` | 0.000 | 0.00003 | 1 proved rules, none exported |
| `propose-export:int/lane-high-half` | 0.000 | 0.00003 | 1 proved rules, none exported |
| `propose-export:int/lshl-add` | 0.000 | 0.00003 | 1 proved rules, none exported |
| `propose-export:int/min3-u32` | 0.000 | 0.00003 | 3 proved rules, none exported |

… et 3 autres (`report.json`).

## Changements de défaut

La boucle ne change aucun défaut du traducteur. Elle propose un changement quand trois preuves sont réunies sous les entrées actuelles : la preuve sur le DXIL émis, la porte du fuzzer acceptée, et un gain mesuré par l'autolab.

- `LARP_SYNTH_RULES=bfe` : pas de proposition, il manque la preuve sur le DXIL sous ces entrées, un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=bfm` : pas de proposition, il manque la preuve sur le DXIL sous ces entrées, un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=mad24` : pas de proposition, il manque la preuve sur le DXIL sous ces entrées, un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=med3` : pas de proposition, il manque la preuve sur le DXIL sous ces entrées, un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=mul24` : pas de proposition, il manque la preuve sur le DXIL sous ces entrées, un gagnant mesuré par l'autolab
