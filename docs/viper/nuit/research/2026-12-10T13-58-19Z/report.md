# Boucle de recherche : session 2026-12-10T13-58-19Z

Engendré par `viper-lab research run` (`viper.research/1`), commit `b43a2e4d`. Rien ici n'a tourné sur la carte ; un coût statique ou un compte n'est pas une vitesse. Journal : `journal.jsonl`.

Budget : 1200 s de temps réel, 4000 appels au solveur. Dépensé : 920 s, 1648 appels.

## Entrées

| Groupe | Empreinte |
|---|---|
| fuzzer | `b109dfa87472abd5` |
| hardware | `1423750dacf561c4` |
| lab | `d740743b2874f953` |
| register | `154600f11e8fbfbb` |
| registry | `2c295b16311aa5af` |
| synth | `a1eb7ba0356c173d` |
| tools | `7c053104542edfad` |
| translator | `9a34a4a20a5e3b50` |
| usage | `5245518132be3d9e` |
| verdicts | `e2116789ed6e9ba1` |
| vir | `c774cd3420171b42` |

Outils : hardware : RX 6700 XT (gfx1031) ; rustc : rustc 1.98.1 (48a229cea 2026-09-01) ; viper-lab : 0.1.0 ; z3 : Z3 version 5.5.0 - 64 bit.

## Nouveau depuis la session précédente

Session précédente `2026-12-10T13-51-53Z` ; entrées changées : registry ; 91 éléments nouveaux.

- `applies:exported`
- `fuzz-explore:0x300004e20`
- `fuzz-gate:LARP_AMD_WIDEN=all`
- `fuzz-gate:LARP_AMD_WIDEN=off`
- `fuzz-gate:LARP_FMA_FORM=exact`
- `fuzz-gate:LARP_HALF_ROUND=add`
- `fuzz-gate:LARP_JOIN_EDGES=0`
- `fuzz-gate:LARP_LEGACY_MUL_FORM=minabs`
- `fuzz-gate:LARP_LEGACY_MUL_FORM=or`
- `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1`
- `fuzz-gate:LARP_LOOP_EXIT=0`
- `fuzz-gate:LARP_SYNTH_RULES=all`
- `fuzz-gate:LARP_SYNTH_RULES=bfe`
- `fuzz-gate:LARP_SYNTH_RULES=bfm`
- `fuzz-gate:LARP_SYNTH_RULES=mad24`
- `fuzz-gate:LARP_SYNTH_RULES=med3`
- `fuzz-gate:LARP_SYNTH_RULES=mul24`
- `fuzz-gate:LARP_WAVE_FLOW=proven`
- `measure:LARP_SYNTH_RULES=bfe`
- `measure:LARP_SYNTH_RULES=bfm`

Repris après interruption : fuzz-gate:LARP_FMA_FORM=exact, synth-cheaper:legacy-mac/kept.

## Ce qui a tourné

| Action | Éléments | Statut | Secondes | Appels z3 | Payés | Note |
|---|---|---|---:|---:|---:|---|
| build | `build:larp-shader-tests` | done | 0 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_FMA_FORM=exact` | failed | 38 | 0 | 1 |  |
| fuzz | `fuzz-explore:0x300004e20` | done | 56 | 0 | 0 | 4000 programs judged |
| fuzz | `fuzz-gate:LARP_AMD_WIDEN=all` | done | 60 | 0 | 0 | gate LARP_AMD_WIDEN=all: no translation of 4000 programs changed, nothing tested |
| fuzz | `fuzz-gate:LARP_HALF_ROUND=add` | done | 58 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_JOIN_EDGES=0` | done | 65 | 0 | 1 |  |
| synth | `synth-cheaper:legacy-mac/kept` | done | 291 | 31 | 0 |  |
| fuzz | `fuzz-gate:LARP_LEGACY_MUL_FORM=minabs` | done | 60 | 0 | 0 | gate LARP_LEGACY_MUL_FORM=minabs: no translation of 4000 programs changed, nothing tested |
| tv-sweep | `tv-extend:s_buffer_load_dword/SMEM` et 3 autres | done | 147 | 1367 | 1 | 256 forms validated again, every verdict as before |
| properties | `properties-recheck:properties` | done | 20 | 30 | 1 |  |
| rule-proofs | `rules-recheck:exported` | done | 10 | 220 | 1 |  |
| fuzz | `fuzz-gate:LARP_LEGACY_MUL_PROOFS=1` | done | 26 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_LOOP_EXIT=0` | done | 25 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=all` | done | 25 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=bfe` | done | 26 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=bfm` | done | 29 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=mad24` | done | 33 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=med3` | done | 35 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_SYNTH_RULES=mul24` | done | 40 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_WAVE_FLOW=proven` | done | 98 | 0 | 1 |  |
| fuzz | `fuzz-gate:LARP_AMD_WIDEN=off` | done | 37 | 0 | 0 | gate LARP_AMD_WIDEN=off: no translation of 4000 programs changed, nothing tested |
| fuzz | `fuzz-gate:LARP_LEGACY_MUL_FORM=or` | done | 31 | 0 | 1 |  |

## Trouvé, prouvé, réfuté

- gate LARP_FMA_FORM=exact rejected: 697 of 4000 programs disagree with it and not without (0x300000004 0x300000005 0x30000000a 0x30000000b 0x30000000d 0x30000000e 0x30000000f 0x300000023 0x300000027 0x30000002b 0x30000002c 0x300000035 0x300000037 0x300000043 0x30000004a 0x30000004c 0x300000051 0x300000052 0x300000059 0x300000066 0x30000006b 0x300000074 0x30000007d 0x300000084 0x30000008b 0x30000008c 0x300000091 0x300000096 0x30000009d 0x30000009e 0x3000000a3 0x3000000b2 0x3000000b6 0x3000000b7 0x3000000bd 0x3000000c0 0x3000000c2 0x3000000e0 0x3000000e4 0x3000000e5 0x3000000fc 0x300000101 0x300000105 0x300000107 0x300000109 0x30000010d 0x30000010f 0x300000112 0x300000114 0x300000118 0x30000011a 0x30000011c 0x30000011d 0x300000124 0x300000127 0x30000012e 0x300000139 0x30000013a 0x30000013c 0x300000144 0x300000145 0x30000014d 0x30000014e 0x30000015f 0x300000166 0x300000169 0x30000016b 0x30000016d 0x300000171 0x300000172 0x30000017e 0x30000017f 0x300000180 0x300000182 0x30000018a 0x30000018d 0x300000195 0x300000199 0x3000001a6 0x3000001a8 0x3000001ad 0x3000001b1 0x3000001bd 0x3000001be 0x3000001c2 0x3000001d4 0x3000001d5 0x3000001d6 0x3000001e0 0x3000001e1 0x3000001f3 0x3000001fe 0x3000001ff 0x300000206 0x300000212 0x30000021c 0x30000021e 0x300000222 0x300000224 0x300000227 0x30000022a 0x30000022b 0x300000235 0x30000023d 0x300000240 0x300000250 0x300000253 0x300000259 0x30000025c 0x30000025d 0x300000263 0x300000266 0x30000026b 0x300000272 0x300000278 0x300000279 0x30000027c 0x300000285 0x300000289 0x30000028c 0x300000295 0x300000298 0x30000029d 0x30000029f 0x3000002a0 0x3000002a7 0x3000002b3 0x3000002b7 0x3000002b8 0x3000002bc 0x3000002c3 0x3000002cf 0x3000002d3 0x3000002d6 0x3000002da 0x3000002db 0x3000002ea 0x3000002eb 0x3000002ed 0x3000002f3 0x3000002f4 0x3000002f7 0x3000002f8 0x3000002f9 0x3000002fb 0x3000002fe 0x300000303 0x300000311 0x300000312 0x300000317 0x30000031e 0x30000031f 0x300000322 0x300000323 0x300000325 0x300000327 0x300000329 0x30000033a 0x30000033b 0x300000340 0x300000343 0x30000034c 0x30000034f 0x30000035b 0x30000035f 0x300000363 0x30000036e 0x300000375 0x30000037b 0x300000386 0x30000038c 0x300000393 0x300000395 0x30000039d 0x3000003a3 0x3000003a4 0x3000003a6 0x3000003a9 0x3000003ac 0x3000003ad 0x3000003b4 0x3000003c2 0x3000003c5 0x3000003ca 0x3000003d8 0x3000003d9 0x3000003e2 0x3000003e3 0x3000003ec 0x3000003ed 0x3000003fd 0x300000407 0x300000416 0x300000417 0x30000041c 0x300000429 0x300000432 0x30000043f 0x300000446 0x300000448 0x30000045d 0x30000045e 0x30000046c 0x30000047f 0x30000048f 0x300000492 0x300000495 0x30000049a 0x3000004a3 0x3000004ab 0x3000004ad 0x3000004ae 0x3000004b9 0x3000004bf 0x3000004cc 0x3000004cd 0x3000004d9 0x3000004db 0x3000004e1 0x3000004e2 0x3000004e3 0x3000004e6 0x3000004ec 0x3000004ee 0x3000004f1 0x3000004f5 0x3000004fd 0x3000004fe 0x300000501 0x30000050e 0x300000515 0x300000517 0x30000051b 0x30000051c 0x300000521 0x300000522 0x300000526 0x300000531 0x300000532 0x300000534 0x300000537 0x300000546 0x30000054a 0x300000551 0x300000554 0x300000556 0x30000055b 0x30000055c 0x30000055e 0x300000565 0x300000566 0x300000568 0x30000056f 0x300000570 0x300000579 0x300000587 0x300000593 0x300000598 0x300000599 0x30000059c 0x3000005a1 0x3000005ad 0x3000005ae 0x3000005b3 0x3000005bb 0x3000005bd 0x3000005c0 0x3000005c8 0x3000005c9 0x3000005ca 0x3000005cc 0x3000005d9 0x3000005e2 0x3000005e8 0x3000005ea 0x3000005ec 0x3000005f0 0x3000005f2 0x3000005f4 0x3000005f6 0x3000005fa 0x300000602 0x300000610 0x300000617 0x300000618 0x30000061d 0x300000627 0x30000062b 0x30000062d 0x300000639 0x300000640 0x300000645 0x300000647 0x30000064e 0x300000653 0x300000656 0x300000658 0x30000065c 0x30000065d 0x300000660 0x300000667 0x300000669 0x300000670 0x300000681 0x300000685 0x300000687 0x300000695 0x30000069b 0x3000006a1 0x3000006a6 0x3000006c2 0x3000006c5 0x3000006cc 0x3000006d3 0x3000006e3 0x3000006e8 0x3000006ee 0x3000006f3 0x300000700 0x300000702 0x300000705 0x300000707 0x300000711 0x300000713 0x300000715 0x30000071d 0x300000723 0x30000072d 0x300000732 0x300000739 0x300000740 0x300000745 0x300000752 0x300000759 0x30000075b 0x300000760 0x30000076b 0x300000770 0x300000780 0x300000786 0x30000078c 0x30000078d 0x300000795 0x3000007a1 0x3000007a2 0x3000007a4 0x3000007a8 0x3000007ad 0x3000007cd 0x3000007cf 0x3000007d3 0x3000007d4 0x3000007dc 0x3000007e0 0x3000007e1 0x3000007ed 0x3000007f5 0x3000007fb 0x3000007fd 0x3000007fe 0x3000007ff 0x300000803 0x300000806 0x30000080a 0x300000810 0x300000813 0x300000817 0x300000829 0x30000082d 0x300000836 0x30000083d 0x30000083f 0x300000841 0x300000848 0x300000851 0x30000085e 0x300000860 0x300000862 0x300000866 0x30000086a 0x300000872 0x300000874 0x300000876 0x30000087a 0x30000087c 0x300000883 0x30000088a 0x30000088c 0x30000088d 0x300000891 0x300000898 0x30000089e 0x3000008a0 0x3000008a3 0x3000008a5 0x3000008a8 0x3000008b5 0x3000008b6 0x3000008c6 0x3000008d6 0x3000008d7 0x3000008e2 0x3000008e3 0x3000008e8 0x3000008ec 0x3000008f1 0x3000008fa 0x3000008fc 0x3000008fe 0x300000909 0x30000090d 0x300000910 0x300000929 0x30000092e 0x300000932 0x300000935 0x300000936 0x300000937 0x30000093a 0x30000094a 0x30000094b 0x300000954 0x30000095b 0x300000961 0x300000968 0x300000971 0x300000974 0x300000988 0x300000989 0x30000098b 0x30000098d 0x300000997 0x300000999 0x3000009a6 0x3000009a9 0x3000009b0 0x3000009c6 0x3000009c8 0x3000009c9 0x3000009ca 0x3000009cd 0x3000009cf 0x3000009d3 0x3000009d7 0x3000009e5 0x3000009ef 0x3000009f1 0x3000009f2 0x3000009f7 0x3000009f8 0x3000009fe 0x300000a02 0x300000a06 0x300000a08 0x300000a09 0x300000a0a 0x300000a0d 0x300000a12 0x300000a13 0x300000a15 0x300000a17 0x300000a35 0x300000a3c 0x300000a3d 0x300000a3f 0x300000a42 0x300000a45 0x300000a47 0x300000a4b 0x300000a4d 0x300000a4e 0x300000a52 0x300000a58 0x300000a5a 0x300000a63 0x300000a66 0x300000a68 0x300000a6c 0x300000a7a 0x300000a82 0x300000a8a 0x300000a8c 0x300000a8e 0x300000a93 0x300000a98 0x300000ab4 0x300000abe 0x300000abf 0x300000ac8 0x300000ac9 0x300000acf 0x300000ad6 0x300000ad9 0x300000ae4 0x300000aeb 0x300000b14 0x300000b24 0x300000b2b 0x300000b2f 0x300000b32 0x300000b41 0x300000b48 0x300000b4a 0x300000b50 0x300000b5a 0x300000b5b 0x300000b5c 0x300000b67 0x300000b6b 0x300000b82 0x300000b91 0x300000b96 0x300000b9f 0x300000ba1 0x300000ba4 0x300000ba9 0x300000bb4 0x300000bc2 0x300000bc8 0x300000bca 0x300000bcb 0x300000bd1 0x300000bdf 0x300000be1 0x300000be6 0x300000be7 0x300000bf0 0x300000bf4 0x300000bf7 0x300000c00 0x300000c04 0x300000c06 0x300000c0d 0x300000c11 0x300000c1d 0x300000c2e 0x300000c32 0x300000c33 0x300000c36 0x300000c3f 0x300000c4b 0x300000c50 0x300000c51 0x300000c55 0x300000c59 0x300000c5f 0x300000c70 0x300000c77 0x300000c78 0x300000c85 0x300000c8a 0x300000c94 0x300000c95 0x300000c97 0x300000c9b 0x300000c9c 0x300000ca0 0x300000ca8 0x300000cad 0x300000cb0 0x300000cb7 0x300000cbd 0x300000cc8 0x300000ccb 0x300000cce 0x300000cd0 0x300000cd1 0x300000cd4 0x300000ce3 0x300000ce4 0x300000ce6 0x300000ce9 0x300000cf0 0x300000cfe 0x300000d13 0x300000d17 0x300000d18 0x300000d1b 0x300000d22 0x300000d2a 0x300000d2b 0x300000d2e 0x300000d30 0x300000d33 0x300000d3a 0x300000d3d 0x300000d41 0x300000d43 0x300000d44 0x300000d46 0x300000d49 0x300000d4d 0x300000d52 0x300000d5a 0x300000d5b 0x300000d5d 0x300000d5e 0x300000d66 0x300000d74 0x300000d7b 0x300000d8a 0x300000d93 0x300000d96 0x300000d98 0x300000d9c 0x300000da8 0x300000db3 0x300000db8 0x300000dc3 0x300000dcc 0x300000dce 0x300000dd0 0x300000dd1 0x300000dd8 0x300000dda 0x300000ddb 0x300000de3 0x300000de6 0x300000dea 0x300000def 0x300000df0 0x300000e03 0x300000e04 0x300000e14 0x300000e16 0x300000e18 0x300000e1c 0x300000e20 0x300000e21 0x300000e26 0x300000e29 0x300000e2c 0x300000e33 0x300000e44 0x300000e46 0x300000e49 0x300000e4d 0x300000e53 0x300000e56 0x300000e60 0x300000e65 0x300000e66 0x300000e84 0x300000e87 0x300000e8c 0x300000e8f 0x300000e92 0x300000e94 0x300000e9a 0x300000e9b 0x300000eb1 0x300000eb2 0x300000eb5 0x300000eb8 0x300000eb9 0x300000ec2 0x300000ecf 0x300000ed0 0x300000ed1 0x300000ed3 0x300000edf 0x300000ee4 0x300000ee7 0x300000ee9 0x300000eee 0x300000efc 0x300000efe 0x300000f04 0x300000f05 0x300000f10 0x300000f14 0x300000f19 0x300000f1a 0x300000f1c 0x300000f24 0x300000f25 0x300000f2e 0x300000f35 0x300000f3d 0x300000f3e 0x300000f4a 0x300000f54 0x300000f59 0x300000f5b 0x300000f5c 0x300000f63 0x300000f64 0x300000f6a 0x300000f7c 0x300000f7f 0x300000f89 0x300000f8b 0x300000f8e 0x300000f90 0x300000f91 0x300000f9b 0x300000f9d); reproduce: LARP_FUZZ_GEN=spec LARP_FUZZ_START=0x300000004 LARP_FUZZ_SEEDS=1 LARP_FUZZ_PASSES=default LARP_FUZZ_GATE=LARP_FMA_FORM=exact cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
- gate LARP_HALF_ROUND=add accepted: 4000 programs, 76 translations changed, no finding added
- gate LARP_JOIN_EDGES=0 accepted: 4000 programs, 3040 translations changed, no finding added
- gate LARP_LEGACY_MUL_PROOFS=1 accepted: 4000 programs, 721 translations changed, no finding added
- gate LARP_LOOP_EXIT=0 accepted: 4000 programs, 1129 translations changed, no finding added
- gate LARP_SYNTH_RULES=all accepted: 4000 programs, 586 translations changed, no finding added
- gate LARP_SYNTH_RULES=bfe accepted: 4000 programs, 120 translations changed, no finding added
- gate LARP_SYNTH_RULES=bfm accepted: 4000 programs, 149 translations changed, no finding added
- gate LARP_SYNTH_RULES=mad24 accepted: 4000 programs, 69 translations changed, no finding added
- gate LARP_SYNTH_RULES=med3 accepted: 4000 programs, 52 translations changed, no finding added
- gate LARP_SYNTH_RULES=mul24 accepted: 4000 programs, 239 translations changed, no finding added
- gate LARP_WAVE_FLOW=proven accepted: 4000 programs, 2635 translations changed, no finding added
- gate LARP_LEGACY_MUL_FORM=or accepted: 4000 programs, 2415 translations changed, no finding added

Artefacts écrits :

- `docs/viper/nuit/synth/rules.jsonl: 1 records`

## Réutilisé et invalidé

Résultats repris du journal, entrées inchangées : synth-decide 1.

Aucun résultat invalidé.

## Ce que la boucle a appris

Probabilité qu'un élément du genre paie : moyenne de la loi bêta du genre avant et après la session (a priori de force 2) ; coût appris par unité (problème, millier de graines, ou exécution).

| Genre | Ce qu'il fait | Essais | Payés | p avant | p après | s par unité | appels par unité |
|---|---|---:|---:|---:|---:|---:|---:|
| catalogue | rebuild the catalogue | 1 | 1 | 0.967 | 0.967 | 15 | 0 |
| build | build larp-shader's tests in release | 2 | 2 | 0.967 | 0.975 | 200 | 0 |
| synth-exact | synthesise an exact translation for a refuted form | 0 | 0 | 0.300 | 0.300 | 120 | 60 |
| synth-cheaper | search a cheaper exact form further | 1 | 0 | 0.300 | 0.200 | 266 | 46 |
| synth-decide | decide a verification z3 left unknown, with more time | 2 | 1 | 0.400 | 0.400 | 108 | 24 |
| tv-extend | validate a form with a spec and no verdict | 3 | 0 | 0.500 | 0.200 | 210 | 1375 |
| tv-recheck | validate every form again after a change | 1 | 1 | 0.900 | 0.933 | 274 | 1384 |
| rules-recheck | prove the exported rules again on the DXIL they make | 1 | 1 | 0.900 | 0.933 | 65 | 220 |
| properties-recheck | decide the fuzzer's properties again | 1 | 1 | 0.900 | 0.933 | 160 | 30 |
| fuzz-gate | gate a switch or a pair of switches by the fuzzer | 16 | 13 | 0.600 | 0.789 | 11 | 0 |
| fuzz-explore | fuzz new seeds of the spec generator | 1 | 0 | 0.100 | 0.067 | 14 | 0 |

## Prochains éléments de la boucle

Aucun.

## Plan pour Codex

- `codex/research-2026-12-10T13-58-19Z-autolab.json`
- `codex/research-2026-12-10T13-58-19Z-applies.json`
- `codex/research-2026-12-10T13-58-19Z-probes.json`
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

- `LARP_SYNTH_RULES=bfe` : pas de proposition, il manque un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=bfm` : pas de proposition, il manque un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=mad24` : pas de proposition, il manque un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=med3` : pas de proposition, il manque un gagnant mesuré par l'autolab
- `LARP_SYNTH_RULES=mul24` : pas de proposition, il manque un gagnant mesuré par l'autolab
