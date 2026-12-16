# Step 3. RGA rerun with root signatures and Shader Model 6.6

This report compares the RDNA 2 code RGA emitted for compute and pixel shaders in the hot set.
The comparison excludes RGA’s auxiliary stage instructions, comments and listing addresses. It compares normalized mnemonics and operands in emission order.

The VALU and SALU counts follow the lab’s vector and scalar classes. Missing or invalid values for scratch memory or wave size remain unknown.

## Coverage

| Strategy | Compute listings | Pixel listings | RGA rejections | Normalization anomalies |
| --- | ---: | ---: | ---: | ---: |
| base | 24 / 24 | 56 / 70 | 22 | 0 |
| synth-bfe | 24 / 24 | 56 / 70 | 22 | 0 |
| synth-bfm | 24 / 24 | 56 / 70 | 22 | 0 |
| synth-mad24 | 24 / 24 | 56 / 70 | 22 | 0 |
| synth-med3 | 24 / 24 | 56 / 70 | 22 | 0 |
| synth-mul24 | 24 / 24 | 56 / 70 | 22 | 0 |
| synth-all | 24 / 24 | 56 / 70 | 22 | 0 |
| fma-exact | 24 / 24 | 56 / 70 | 22 | 0 |
| legacy-fma-fused | 24 / 24 | 56 / 70 | 22 | 0 |

RGA reported no usable wave size for 720 of 720 listings.

The preparation step wrote root signatures for 94 of 94 compute and pixel shaders.

Reasons for rejection across all compilations

- 126 rejections when graphics pipeline creation failed. RGA gave no specific cause.
- 72 rejections because the lab’s RGA launcher has no mesh stage option.

The [aggregate data](report.json) lists each rejected ID and the reason for rejection.

## Comparison with base

| Strategy | Eligible pairs | Pairs compared | Identical ISA | Different ISA |
| --- | ---: | ---: | ---: | ---: |
| synth-bfe | 94 | 80 | 50 | 30 |
| synth-bfm | 94 | 80 | 76 | 4 |
| synth-mad24 | 94 | 80 | 58 | 22 |
| synth-med3 | 94 | 80 | 68 | 12 |
| synth-mul24 | 94 | 80 | 73 | 7 |
| synth-all | 94 | 80 | 39 | 41 |
| fma-exact | 94 | 80 | 5 | 75 |
| legacy-fma-fused | 94 | 80 | 40 | 40 |

### synth-bfe

Shaders with different ISA

`191ecaed66eea3b1.compute`, `1cd9bc634417a981.pixel`, `26319e68357cef57.pixel`, `2fe078146e7045ff.compute`, `3592426e3e9142d8.compute`, `36f04a4ed0ad1d9b.compute`, `3711fdad456538a1.pixel`, `43e24028d4a1faef.pixel`, `47ec43235084505f.pixel`, `4a399c417a239bc8.pixel`, `59b1ba494f18c894.pixel`, `5a51983c7d66607b.compute`, `5ad3a82b1c3cc63a.pixel`, `5e69b507ec27b789.pixel`, `6590393ed93ff071.pixel`, `659fe9cae59dbd88.pixel`, `6d7fe7745ab9c6d8.compute`, `7115e46a79c78f98.pixel`, `899ef7a2932ae6c1.pixel`, `940c2635dc1312f4.compute`, `9a326171ff144fc9.pixel`, `a53a7977fe762268.compute`, `a5dcdb5ab74beaeb.compute`, `b0e293b1b8fa5a77.pixel`, `b37565055f2f7d3b.pixel`, `b58eb3ca6ee46427.compute`, `d45b2b89640bf050.pixel`, `e5e9af2bbd2c006a.pixel`, `f22a76fcb967ee59.compute`, `fef8be53b868d7db.pixel`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 30 / 30 | 282233 | 282174 | -59 | `6d7fe7745ab9c6d8.compute` -16, `26319e68357cef57.pixel` -6, `3711fdad456538a1.pixel` -6 |
| SALU | 30 / 30 | 112092 | 112094 | +2 | `6d7fe7745ab9c6d8.compute` +10, `5e69b507ec27b789.pixel` -5, `a53a7977fe762268.compute` -5 |
| VGPR | 30 / 30 | 2936 | 2935 | -1 | `7115e46a79c78f98.pixel` -1 |
| SGPR | 30 / 30 | 2621 | 2619 | -2 | `59b1ba494f18c894.pixel` -2 |
| Scratch (bytes) | 11 / 30 | 0 | 0 | +0 | — |

### synth-bfm

Shaders with different ISA

`4cde906781d9b043.pixel`, `5630e9f88a7bf24d.pixel`, `b37565055f2f7d3b.pixel`, `c5d4ff74b695d1f2.pixel`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 4 / 4 | 39068 | 39068 | +0 | — |
| SALU | 4 / 4 | 13536 | 13532 | -4 | `4cde906781d9b043.pixel` -1, `5630e9f88a7bf24d.pixel` -1, `b37565055f2f7d3b.pixel` -1 |
| VGPR | 4 / 4 | 885 | 885 | +0 | — |
| SGPR | 4 / 4 | 384 | 384 | +0 | — |
| Scratch (bytes) | 0 / 4 | — | — | — | — |

### synth-mad24

Shaders with different ISA

`0f875cb82084eaae.pixel`, `2dc364df5d3278b8.compute`, `2fe078146e7045ff.compute`, `3592426e3e9142d8.compute`, `36f04a4ed0ad1d9b.compute`, `39f0e9aeb156a61c.compute`, `3f1c61d954b46f31.pixel`, `5630e9f88a7bf24d.pixel`, `5a51983c7d66607b.compute`, `5e69b507ec27b789.pixel`, `60aa3af524b8e3d4.pixel`, `64d9a8c65c927eaf.pixel`, `6d7fe7745ab9c6d8.compute`, `939cfeb940ab3530.pixel`, `940c2635dc1312f4.compute`, `9a326171ff144fc9.pixel`, `a53a7977fe762268.compute`, `a5dcdb5ab74beaeb.compute`, `b37565055f2f7d3b.pixel`, `b58eb3ca6ee46427.compute`, `d4f7cbbbf181e452.pixel`, `fef8be53b868d7db.pixel`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 22 / 22 | 324785 | 323343 | -1442 | `5a51983c7d66607b.compute` -540, `60aa3af524b8e3d4.pixel` -413, `a5dcdb5ab74beaeb.compute` -97 |
| SALU | 22 / 22 | 162889 | 162842 | -47 | `2fe078146e7045ff.compute` -29, `39f0e9aeb156a61c.compute` +12, `6d7fe7745ab9c6d8.compute` +9 |
| VGPR | 22 / 22 | 2844 | 2848 | +4 | `a53a7977fe762268.compute` +4 |
| SGPR | 22 / 22 | 2037 | 2033 | -4 | `3592426e3e9142d8.compute` -4 |
| Scratch (bytes) | 11 / 22 | 2480 | 2480 | +0 | — |

### synth-med3

Shaders with different ISA

`191ecaed66eea3b1.compute`, `2dc364df5d3278b8.compute`, `2fe078146e7045ff.compute`, `39f0e9aeb156a61c.compute`, `4cde906781d9b043.pixel`, `5630e9f88a7bf24d.pixel`, `5a51983c7d66607b.compute`, `940c2635dc1312f4.compute`, `a53a7977fe762268.compute`, `a5dcdb5ab74beaeb.compute`, `b37565055f2f7d3b.pixel`, `c5d4ff74b695d1f2.pixel`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 12 / 12 | 265624 | 265030 | -594 | `39f0e9aeb156a61c.compute` -587, `a53a7977fe762268.compute` +3, `2fe078146e7045ff.compute` -2 |
| SALU | 12 / 12 | 133531 | 135694 | +2163 | `39f0e9aeb156a61c.compute` +2156, `5630e9f88a7bf24d.pixel` -6, `a53a7977fe762268.compute` +5 |
| VGPR | 12 / 12 | 1973 | 1973 | +0 | — |
| SGPR | 12 / 12 | 1187 | 1187 | +0 | — |
| Scratch (bytes) | 8 / 12 | 2480 | 2480 | +0 | — |

### synth-mul24

Shaders with different ISA

`2fe078146e7045ff.compute`, `5a51983c7d66607b.compute`, `5ad3a82b1c3cc63a.pixel`, `6d7fe7745ab9c6d8.compute`, `a53a7977fe762268.compute`, `a5dcdb5ab74beaeb.compute`, `b58eb3ca6ee46427.compute`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 7 / 7 | 200575 | 200588 | +13 | `6d7fe7745ab9c6d8.compute` +10, `b58eb3ca6ee46427.compute` +3, `2fe078146e7045ff.compute` -2 |
| SALU | 7 / 7 | 79857 | 79884 | +27 | `a53a7977fe762268.compute` +29, `a5dcdb5ab74beaeb.compute` -10, `b58eb3ca6ee46427.compute` -10 |
| VGPR | 7 / 7 | 967 | 972 | +5 | `a53a7977fe762268.compute` +5 |
| SGPR | 7 / 7 | 672 | 672 | +0 | — |
| Scratch (bytes) | 6 / 7 | 0 | 0 | +0 | — |

### synth-all

Shaders with different ISA

`0f875cb82084eaae.pixel`, `191ecaed66eea3b1.compute`, `1cd9bc634417a981.pixel`, `26319e68357cef57.pixel`, `2dc364df5d3278b8.compute`, `2fe078146e7045ff.compute`, `3592426e3e9142d8.compute`, `36f04a4ed0ad1d9b.compute`, `3711fdad456538a1.pixel`, `39f0e9aeb156a61c.compute`, `3f1c61d954b46f31.pixel`, `43e24028d4a1faef.pixel`, `47ec43235084505f.pixel`, `4a399c417a239bc8.pixel`, `4cde906781d9b043.pixel`, `5630e9f88a7bf24d.pixel`, `59b1ba494f18c894.pixel`, `5a51983c7d66607b.compute`, `5ad3a82b1c3cc63a.pixel`, `5e69b507ec27b789.pixel`, `60aa3af524b8e3d4.pixel`, `64d9a8c65c927eaf.pixel`, `6590393ed93ff071.pixel`, `659fe9cae59dbd88.pixel`, `6d7fe7745ab9c6d8.compute`, `7115e46a79c78f98.pixel`, `899ef7a2932ae6c1.pixel`, `939cfeb940ab3530.pixel`, `940c2635dc1312f4.compute`, `9a326171ff144fc9.pixel`, `a53a7977fe762268.compute`, `a5dcdb5ab74beaeb.compute`, `b0e293b1b8fa5a77.pixel`, `b37565055f2f7d3b.pixel`, `b58eb3ca6ee46427.compute`, `c5d4ff74b695d1f2.pixel`, `d45b2b89640bf050.pixel`, `d4f7cbbbf181e452.pixel`, `e5e9af2bbd2c006a.pixel`, `f22a76fcb967ee59.compute`, `fef8be53b868d7db.pixel`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 41 / 41 | 408508 | 407058 | -1450 | `5a51983c7d66607b.compute` -542, `60aa3af524b8e3d4.pixel` -413, `a5dcdb5ab74beaeb.compute` -101 |
| SALU | 41 / 41 | 192317 | 192234 | -83 | `5a51983c7d66607b.compute` -24, `b58eb3ca6ee46427.compute` -17, `39f0e9aeb156a61c.compute` -14 |
| VGPR | 41 / 41 | 4720 | 4724 | +4 | `a53a7977fe762268.compute` +5, `7115e46a79c78f98.pixel` -1 |
| SGPR | 41 / 41 | 3707 | 3703 | -4 | `3592426e3e9142d8.compute` -4, `59b1ba494f18c894.pixel` -2, `a53a7977fe762268.compute` +2 |
| Scratch (bytes) | 13 / 41 | 2480 | 2480 | +0 | — |

### fma-exact

Shaders with different ISA

`0f875cb82084eaae.pixel`, `191ecaed66eea3b1.compute`, `1b76a3859a228436.pixel`, `1cd9bc634417a981.pixel`, `26319e68357cef57.pixel`, `271a87c54ac648a5.pixel`, `2d0cace65bc05bb2.pixel`, `2dc364df5d3278b8.compute`, `2fe078146e7045ff.compute`, `34fb51b8a0312e82.compute`, `3592426e3e9142d8.compute`, `36f04a4ed0ad1d9b.compute`, `3711fdad456538a1.pixel`, `39f0e9aeb156a61c.compute`, `3b471c122be79b3e.compute`, `3f1c61d954b46f31.pixel`, `43e24028d4a1faef.pixel`, `43fc2af1f70920f1.pixel`, `47ec43235084505f.pixel`, `488b335d556ef168.pixel`, `48e74d16cbfa45e3.pixel`, `4a399c417a239bc8.pixel`, `4cde906781d9b043.pixel`, `5630e9f88a7bf24d.pixel`, `59b1ba494f18c894.pixel`, `5a51983c7d66607b.compute`, `5ad3a82b1c3cc63a.pixel`, `5e69b507ec27b789.pixel`, `60aa3af524b8e3d4.pixel`, `64d9a8c65c927eaf.pixel`, `64ea0f3428db6a24.pixel`, `6539386abadf88c7.pixel`, `6578e6455aa7bedc.pixel`, `6590393ed93ff071.pixel`, `659fe9cae59dbd88.pixel`, `6d7fe7745ab9c6d8.compute`, `7115e46a79c78f98.pixel`, `71883e40620a567a.compute`, `764ca63daec9c616.compute`, `7684dd778f02c82f.pixel`, `7c649c422f6208e4.pixel`, `7d85c9cab3c80721.pixel`, `84fa3f0e36ec63f4.pixel`, `89069e131eabee03.pixel`, `899ef7a2932ae6c1.pixel`, `8bbcbda6008eaa37.compute`, `8cb27ccf2d50c606.compute`, `90f66a7ce8cd6085.compute`, `915ed81ea580a276.compute`, `939cfeb940ab3530.pixel`, `940c2635dc1312f4.compute`, `98bd9f9ae5f9c7e3.pixel`, `9a326171ff144fc9.pixel`, `9c09f73eb0e9d75a.pixel`, `9f14b72117e2abec.pixel`, `a0a6aca8ba3ec7b4.pixel`, `a53a7977fe762268.compute`, `a5dcdb5ab74beaeb.compute`, `a9a0b814cd938ec0.pixel`, `aa0f728a4bcb972e.pixel`, `b0e293b1b8fa5a77.pixel`, `b37565055f2f7d3b.pixel`, `b58eb3ca6ee46427.compute`, `c5d4ff74b695d1f2.pixel`, `d2e683031b764939.pixel`, `d3bf7d8dc468a3d7.pixel`, `d45b2b89640bf050.pixel`, `d4f7cbbbf181e452.pixel`, `d9fcb8a4425fc59b.pixel`, `df3aef23e6df0b24.compute`, `e5e9af2bbd2c006a.pixel`, `f22a76fcb967ee59.compute`, `f8425d3c03df62a0.compute`, `fd46520032208bed.compute`, `fef8be53b868d7db.pixel`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 75 / 75 | 533012 | 1177579 | +644567 | `a53a7977fe762268.compute` +40917, `2fe078146e7045ff.compute` +40595, `a5dcdb5ab74beaeb.compute` +39646 |
| SALU | 75 / 75 | 230838 | 201432 | -29406 | `39f0e9aeb156a61c.compute` -6594, `2fe078146e7045ff.compute` -6230, `5a51983c7d66607b.compute` -6218 |
| VGPR | 75 / 75 | 7104 | 9977 | +2873 | `8bbcbda6008eaa37.compute` +96, `48e74d16cbfa45e3.pixel` +85, `a5dcdb5ab74beaeb.compute` +84 |
| SGPR | 75 / 75 | 6251 | 6208 | -43 | `659fe9cae59dbd88.pixel` -18, `7115e46a79c78f98.pixel` -14, `271a87c54ac648a5.pixel` -12 |
| Scratch (bytes) | 24 / 75 | 2480 | 4192 | +1712 | `39f0e9aeb156a61c.compute` +464, `df3aef23e6df0b24.compute` +448, `90f66a7ce8cd6085.compute` +416 |

- Scratch memory increased in 4 of the 24 pairs with data among the 80 ISA pairs compared.
  - `39f0e9aeb156a61c.compute`, 2480 → 2944 (+464).
  - `90f66a7ce8cd6085.compute`, 0 → 416 (+416).
  - `915ed81ea580a276.compute`, 0 → 384 (+384).
  - `df3aef23e6df0b24.compute`, 0 → 448 (+448).
- There were 0 observed decreases in waves per SIMD because 0 of the 80 ISA pairs compared had data for this metric.
- In 7 pairs, only the variant reported scratch memory.

### legacy-fma-fused

Shaders with different ISA

`0f875cb82084eaae.pixel`, `1b76a3859a228436.pixel`, `1cd9bc634417a981.pixel`, `26319e68357cef57.pixel`, `271a87c54ac648a5.pixel`, `2dc364df5d3278b8.compute`, `2fe078146e7045ff.compute`, `3711fdad456538a1.pixel`, `43e24028d4a1faef.pixel`, `47ec43235084505f.pixel`, `48e74d16cbfa45e3.pixel`, `5a51983c7d66607b.compute`, `5e69b507ec27b789.pixel`, `60aa3af524b8e3d4.pixel`, `64d9a8c65c927eaf.pixel`, `6578e6455aa7bedc.pixel`, `6590393ed93ff071.pixel`, `71883e40620a567a.compute`, `7c649c422f6208e4.pixel`, `84fa3f0e36ec63f4.pixel`, `89069e131eabee03.pixel`, `899ef7a2932ae6c1.pixel`, `8bbcbda6008eaa37.compute`, `8cb27ccf2d50c606.compute`, `90f66a7ce8cd6085.compute`, `915ed81ea580a276.compute`, `939cfeb940ab3530.pixel`, `940c2635dc1312f4.compute`, `9a326171ff144fc9.pixel`, `a53a7977fe762268.compute`, `a5dcdb5ab74beaeb.compute`, `a9a0b814cd938ec0.pixel`, `b0e293b1b8fa5a77.pixel`, `c5d4ff74b695d1f2.pixel`, `d2e683031b764939.pixel`, `d45b2b89640bf050.pixel`, `d4f7cbbbf181e452.pixel`, `df3aef23e6df0b24.compute`, `e5e9af2bbd2c006a.pixel`, `fef8be53b868d7db.pixel`

Totals include only pairs with different ISA and a value for the metric on both sides.

| Counter | Pairs | Base | Variant | Difference | Largest differences by shader |
| --- | ---: | ---: | ---: | ---: | --- |
| VALU | 40 / 40 | 315580 | 318512 | +2932 | `2fe078146e7045ff.compute` +464, `a5dcdb5ab74beaeb.compute` +456, `5a51983c7d66607b.compute` +400 |
| SALU | 40 / 40 | 121420 | 121545 | +125 | `a53a7977fe762268.compute` +61, `5a51983c7d66607b.compute` +16, `8cb27ccf2d50c606.compute` +13 |
| VGPR | 40 / 40 | 4183 | 4227 | +44 | `9a326171ff144fc9.pixel` +8, `90f66a7ce8cd6085.compute` +7, `6590393ed93ff071.pixel` +6 |
| SGPR | 40 / 40 | 3771 | 3788 | +17 | `6590393ed93ff071.pixel` +12, `a53a7977fe762268.compute` +6, `43e24028d4a1faef.pixel` -4 |
| Scratch (bytes) | 12 / 40 | 0 | 0 | +0 | — |

- Scratch memory increased in 0 of the 24 pairs with data among the 80 ISA pairs compared.
- There were 0 observed decreases in waves per SIMD because 0 of the 80 ISA pairs compared had data for this metric.

Static counts and theoretical occupancy per SIMD do not measure rendering time.
