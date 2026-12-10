# VIper-Synth campaign

Engine viper-synth 0.1.0, semantics 4a81ee049560. Times are the engine's own on the machine that ran it (search and z3), never a shader's. Costs are static estimates, never speeds.

## Engine

| Problem | Candidates | Classes | Candidates/s | Classes/s | z3 calls | ms/call | Counterexamples | Complete size | Time (ms) |
|---|---|---|---|---|---|---|---|---|---|
| fma/kept/decode-normal | 24 | 20 | 12000 | 10000 | 4 | 1328 | 0 | 1 | 5315 |
| fma/kept/general | 2816 | 66 | 312889 | 7333 | 6 | 1910 | 1 | 2 | 11470 |
| fma/kept/minus-zero | 1567 | 39 | 120538 | 3000 | 14 | 3996 | 0 | 2 | 55962 |
| fma/kept/negate | 793 | 30 | 132167 | 5000 | 5 | 7871 | 0 | 2 | 39362 |
| fma/kept/times-four | 1110 | 40 | 55500 | 2000 | 6 | 1864 | 1 | 2 | 11205 |
| fma/kept/times-half | 1110 | 40 | 55500 | 2000 | 6 | 2247 | 1 | 2 | 13503 |
| fma/kept/times-two | 1054 | 38 | 52700 | 1900 | 6 | 1865 | 1 | 2 | 11212 |
| fma/title/decode-normal | 24 | 20 | 8000 | 6667 | 4 | 1966 | 0 | 1 | 7865 |
| fma/title/general | 2870 | 69 | 358750 | 8625 | 6 | 1560 | 0 | 2 | 9369 |
| fma/title/minus-zero | 62 | 41 | 15500 | 10250 | 8 | 1224 | 0 | 1 | 9794 |
| fma/title/negate | 793 | 30 | 198250 | 7500 | 5 | 6456 | 0 | 2 | 32282 |
| fma/title/times-four | 1110 | 40 | 44400 | 1600 | 7 | 3077 | 1 | 2 | 21564 |
| fma/title/times-half | 1073 | 40 | 53650 | 2000 | 6 | 2106 | 0 | 2 | 12657 |
| fma/title/times-two | 1054 | 38 | 32938 | 1188 | 6 | 2150 | 1 | 2 | 12930 |
| hd-dxil-p09 | 6680 | 1950 | 668000 | 195000 | 6 | 14 | 0 | 2 | 94 |
| hd-dxil-p13 | 6680 | 1950 | 835000 | 243750 | 10 | 13 | 0 | 2 | 140 |
| hd-dxil-p16 | 269 | 165 | 269000 | 165000 | 1 | 22 | 0 | 1 | 23 |
| hd-dxil-p18 | 6680 | 1950 | 1670000 | 487500 | 1 | 11 | 0 | 2 | 15 |
| hd-dxil-p22 | 6680 | 1950 | 1336000 | 390000 | 1 | 12 | 0 | 2 | 17 |
| hd-dxil-p23 | 122 | 75 | 122000 | 75000 | 1 | 11 | 0 | 1 | 11 |
| hd-p01 | 3647 | 1039 | 1215667 | 346333 | 1 | 23 | 0 | 2 | 26 |
| hd-p02 | 3647 | 1039 | 1215667 | 346333 | 1 | 25 | 0 | 2 | 28 |
| hd-p03 | 3647 | 1039 | 1823500 | 519500 | 1 | 20 | 0 | 2 | 22 |
| hd-p04 | 3647 | 1039 | 1215667 | 346333 | 1 | 23 | 0 | 2 | 26 |
| hd-p05 | 3647 | 1039 | 1215667 | 346333 | 1 | 26 | 0 | 2 | 29 |
| hd-p06 | 3647 | 1039 | 1823500 | 519500 | 1 | 21 | 0 | 2 | 23 |
| hd-p07 | 70260 | 1039 | 2509286 | 37107 | 1 | 24 | 0 | 3 | 52 |
| hd-p08 | 70260 | 1039 | 2422759 | 35828 | 1 | 27 | 0 | 3 | 56 |
| hd-p09 | 108060 | 20092 | 1964727 | 365309 | 4 | 13 | 0 | 3 | 107 |
| hd-p10 | 186726 | 3933 | 1085616 | 22866 | 20 | 10 | 1 | 3 | 372 |
| hd-p11 | 203373 | 4101 | 1027136 | 20712 | 47 | 13 | 2 | 3 | 793 |
| hd-p12 | 176406 | 3933 | 933365 | 20810 | 56 | 17 | 1 | 3 | 1153 |
| hd-p13 | 108060 | 20092 | 1863103 | 346414 | 6 | 11 | 0 | 3 | 125 |
| hd-p14 | 15589488 | 153656 | 1164872 | 11481 | 19 | 89 | 0 | 4 | 15074 |
| hd-p15 | 15589488 | 153656 | 1245963 | 12281 | 19 | 178 | 0 | 4 | 15896 |
| hd-p16 | 10528 | 3933 | 877333 | 327750 | 4 | 17 | 0 | 2 | 80 |
| hd-p17 | 1776771 | 20092 | 2350226 | 26577 | 1 | 42 | 0 | 4 | 798 |
| hd-p18 | 1037454 | 20092 | 1200757 | 23255 | 11 | 345 | 0 | 4 | 4661 |
| hd-p21 | 76277020 | 1272514 | 1266660 | 21131 | 1 | 24 | 0 | 3 (budget) | 60243 |
| hd-p22 | 43309243 | 408835 | 2226238 | 21015 | 0 | - | 0 | 5 | 19454 |
| hd-p23 | 43309243 | 408835 | 2323457 | 21933 | 0 | - | 0 | 5 | 18640 |
| hd-p24 | 43309243 | 408835 | 2188220 | 20657 | 0 | - | 0 | 5 | 19792 |
| hd-p25 | 15589488 | 153656 | 1384871 | 13650 | 0 | - | 0 | 4 | 11257 |
| int/bfe-i32 | 192 | 171 | 192000 | 171000 | 2 | 285 | 0 | 1 | 571 |
| int/bfe-u32 | 192 | 168 | 96000 | 84000 | 2 | 152 | 0 | 1 | 306 |
| int/bfe-u32-8-4 | 48 | 37 | 48000 | 37000 | 2 | 12 | 0 | 1 | 23 |
| int/bfi | 854 | 59 | 427000 | 29500 | 2 | 22 | 0 | 3 | 45 |
| int/bfm | 1091 | 497 | 545500 | 248500 | 2 | 22 | 0 | 1 | 46 |
| int/lane-high-half | 85 | 11 | 28333 | 3667 | 4 | 15 | 0 | 2 | 62 |
| int/lane-mask-below | 30285821 | 2000006 | 1039321 | 68634 | 5 | 29 | 0 | 2 (bank) | 29286 |
| int/lshl-add | 130221 | 2191 | 1463157 | 24618 | 2 | 12 | 0 | 3 | 112 |
| int/mad-u32-u24 | 93058 | 55796 | 387742 | 232483 | 2 | 17 | 0 | 3 | 274 |
| int/med3-i32 | 234 | 17 | 18000 | 1308 | 10 | 91 | 0 | 4 | 921 |
| int/min3-u32 | 15 | 6 | 5000 | 2000 | 4 | 31 | 0 | 2 | 127 |
| int/mul-hi-u32 | 1113626 | 39525 | 1223765 | 43434 | 1 | 13 | 0 | 5 | 923 |
| int/mul-i32-i24 | 494197 | 3797 | 976674 | 7504 | 2 | 19 | 0 | 3 | 544 |
| int/mul-u32-u24 | 1193850 | 6332 | 780804 | 4141 | 2 | 24 | 0 | 3 | 1576 |
| int/mul-u32-u24-by-12 | 478 | 23 | 478000 | 23000 | 2 | 20 | 0 | 2 | 40 |
| int/scale-add | 60 | 58 | 60000 | 58000 | 2 | 12 | 0 | 1 | 24 |
| legacy-mac/kept | 40568 | 3770 | 156633 | 14556 | 26 | 9308 | 8 | 2 (budget) | 242276 |
| legacy-mul/kept | 9044919 | 182058 | 487019 | 9803 | 53 | 614 | 0 | 5 | 51088 |
| legacy-mul/kept/constant-finite-nonzero | 24679 | 6431 | 77852 | 20287 | 34 | 721 | 0 | 3 | 24827 |
| legacy-mul/kept/constant-normal | 15837 | 520 | 46717 | 1534 | 34 | 699 | 0 | 3 | 24121 |
| legacy-mul/kept/integer-tests | 100251 | 5286 | 126900 | 6691 | 98 | 163 | 0 | 4 | 16791 |
| legacy-mul/title | 9599245 | 189526 | 780553 | 15411 | 49 | 448 | 0 | 5 | 34227 |
| legacy-mul/title-test-before-flush | 9599245 | 189526 | 235923 | 4658 | 20 | 559 | 0 | 5 | 51868 |
| legacy-mul/title-test-before-flush/integer-tests | 102170 | 5415 | 91550 | 4852 | 102 | 182 | 0 | 4 | 19707 |
| legacy-mul/title/constant-finite-nonzero | 334481 | 8102 | 389384 | 9432 | 35 | 67 | 0 | 4 | 3195 |
| legacy-mul/title/constant-normal | 16217 | 526 | 53170 | 1725 | 33 | 796 | 0 | 3 | 26579 |
| legacy-mul/title/integer-tests | 102170 | 5415 | 166130 | 8805 | 163 | 153 | 0 | 4 | 25514 |
| seq/bfe-scale-add | 132804 | 70040 | 781200 | 412000 | 2 | 14 | 0 | 2 | 199 |
| seq/mul24-add | 2069 | 1468 | 1034500 | 734000 | 2 | 12 | 0 | 2 | 26 |

## Benchmarks

| Problem | Known size | Found | DAG size | Status |
|---|---|---|---|---|
| hd-dxil-p09 absolute value | 2 | `(umin x (sub 0:i32 x))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 1, fused 0) | 2 | found |
| hd-dxil-p13 sign function | 2 | `(smin (smax x 0xffffffff:i32) 1:i32)` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 1, dxil 2, dx.op 2, fused 0) | 2 | found |
| hd-dxil-p16 maximum of two unsigned integers | 1 | `(umax x y)` (size 1, isa 1 (valu 1, salu 0, slow 0), depth 1, live 2, dxil 1, dx.op 1, fused 0) | 1 | found |
| hd-dxil-p18 test whether x is a power of 2 | 2 | `(icmp.eq (countbits x) 1:i32)` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 1, dxil 2, dx.op 1, fused 0) | 2 | found |
| hd-dxil-p22 parity | 2 | `(and (countbits x) 1:i32)` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 1, dxil 2, dx.op 1, fused 0) | 2 | found |
| hd-dxil-p23 population count | 1 | `(countbits x)` (size 1, isa 1 (valu 1, salu 0, slow 0), depth 1, live 1, dxil 1, dx.op 1, fused 0) | 1 | found |
| hd-p01 turn off the rightmost 1-bit | 2 | `(and x (add x 0xffffffff:i32))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 0, fused 0) | 2 | found |
| hd-p02 test whether x is of the form 2^n - 1 | 2 | `(and x (add x 1:i32))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 0, fused 0) | 2 | found |
| hd-p03 isolate the rightmost 1-bit | 2 | `(and x (sub 0:i32 x))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 0, fused 0) | 2 | found |
| hd-p04 mask of the rightmost 1-bit and the trailing 0s | 2 | `(xor x (add x 0xffffffff:i32))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 0, fused 0) | 2 | found |
| hd-p05 right-propagate the rightmost 1-bit | 2 | `(or x (add x 0xffffffff:i32))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 0, fused 0) | 2 | found |
| hd-p06 turn on the rightmost 0-bit | 2 | `(or x (add x 1:i32))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 0, fused 0) | 2 | found |
| hd-p07 isolate the rightmost 0-bit | 3 | `(and (add x 1:i32) (sub 0xffffffff:i32 x))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p08 mask of the trailing 0s | 3 | `(and (add x 0xffffffff:i32) (sub 0xffffffff:i32 x))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p09 absolute value | 3 | `(select (icmp.slt x 0:i32) (sub 0:i32 x) x)` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 3, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p10 nlz(x) == nlz(y) | 3 | `(icmp.ule (xor x y) (and x y))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 3, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p11 nlz(x) < nlz(y) | 3 | `(icmp.ult y (sub x (and x y)))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 3, live 2, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p12 nlz(x) <= nlz(y) | 3 | `(icmp.ule y (or x (lshr y 1:i32)))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 3, live 2, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p13 sign function | 4 | `(select (icmp.slt x 1:i32) (ashr x 31:i32) 1:i32)` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p14 floor of the average without overflow | 4 | `(add (and x y) (lshr (xor x y) 1:i32))` (size 4, isa 4 (valu 4, salu 0, slow 0), depth 3, live 3, dxil 4, dx.op 0, fused 0) | 4 | found |
| hd-p15 ceiling of the average without overflow | 4 | `(sub (or x y) (lshr (xor x y) 1:i32))` (size 4, isa 4 (valu 4, salu 0, slow 0), depth 3, live 3, dxil 4, dx.op 0, fused 0) | 4 | found |
| hd-p16 maximum of two unsigned integers | 2 | `(select (icmp.ult x y) y x)` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 3, dxil 2, dx.op 0, fused 0) | 2 | found |
| hd-p17 turn off the rightmost contiguous string of 1-bits | 4 | `(and x (add x (xor x (add x 0xffffffff:i32))))` (size 4, isa 3 (valu 3, salu 0, slow 0), depth 3, live 2, dxil 4, dx.op 0, fused 1) | 4 | found |
| hd-p18 test whether x is a power of 2 | 5 | `(icmp.ult (add x 0xffffffff:i32) (xor x (add x 0xffffffff:i32)))` (size 4, isa 3 (valu 3, salu 0, slow 0), depth 3, live 2, dxil 3, dx.op 0, fused 0) | 3 | found |
| hd-p21 cycle through three values | 4 | `(select (icmp.eq x a) b (select (icmp.eq x b) c a))` (size 4, isa 4 (valu 4, salu 0, slow 0), depth 3, live 3, dxil 4, dx.op 0, fused 0) | 4 | found |
| hd-p22 parity | 8 | - | - | missed |
| hd-p23 population count | 16 | - | - | missed |
| hd-p24 round up to the next power of 2 | 12 | - | - | missed |
| hd-p25 high word of a 32x32 product | 16 | - | - | missed |

## VIper problems

| Problem | Baselines | Best found | Verdict | Robustness | Under a precondition |
|---|---|---|---|---|---|
| fma/kept/decode-normal | fmad: isa 2 dxil 1 (proved) | `(fmad x 2.0:f32 -1.0:f32)` (size 1, isa 2 (valu 2, salu 0, slow 0), depth 1, live 2, dxil 1, dx.op 1, fused 0) | equal | 4/4 models | - |
| fma/kept/general | fmad (LARP_FMA_FORM default): isa 2 dxil 1 (not proved); split: isa 2 dxil 2 (not proved) | - | none | - | - |
| fma/kept/minus-zero | fmad: isa 2 dxil 1 (proved) | `(fadd (fmul a b) -0.0:f32)` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 0, fused 0) | equal | 2/4 models | - |
| fma/kept/negate | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| fma/kept/times-four | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| fma/kept/times-half | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| fma/kept/times-two | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| fma/title/decode-normal | fmad: isa 2 dxil 1 (proved) | `(fmad x 2.0:f32 -1.0:f32)` (size 1, isa 2 (valu 2, salu 0, slow 0), depth 1, live 2, dxil 1, dx.op 1, fused 0) | equal | 4/4 models | - |
| fma/title/general | fmad (LARP_FMA_FORM default): isa 2 dxil 1 (not proved); split: isa 2 dxil 2 (not proved) | - | none | - | - |
| fma/title/minus-zero | fmad: isa 2 dxil 1 (proved) | `(fmul a b)` (size 1, isa 1 (valu 1, salu 0, slow 0), depth 1, live 2, dxil 1, dx.op 0, fused 0) | cheaper | 2/4 models | - |
| fma/title/negate | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| fma/title/times-four | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| fma/title/times-half | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| fma/title/times-two | fmad: isa 2 dxil 1 (not proved) | - | none | - | - |
| int/bfe-i32 | lower.rs: isa 16 dxil 16 (proved) | `(ibfe x o w)` (size 1, isa 1 (valu 1, salu 0, slow 0), depth 1, live 3, dxil 1, dx.op 1, fused 0) | cheaper | 1/1 models | - |
| int/bfe-u32 | lower.rs: isa 9 dxil 9 (proved) | `(ubfe x o w)` (size 1, isa 1 (valu 1, salu 0, slow 0), depth 1, live 3, dxil 1, dx.op 1, fused 0) | cheaper | 1/1 models | - |
| int/bfe-u32-8-4 | lower.rs: isa 1 dxil 2 (proved) | `(ubfe x 8:i32 4:i32)` (size 1, isa 1 (valu 1, salu 0, slow 0), depth 1, live 2, dxil 1, dx.op 1, fused 0) | equal | 1/1 models | - |
| int/bfi | lower.rs: isa 3 dxil 4 (proved) | `(xor b (and m (xor a b)))` (size 3, isa 1 (valu 1, salu 0, slow 0), depth 1, live 2, dxil 3, dx.op 0, fused 2) | cheaper | 1/1 models | - |
| int/bfm | lower.rs: isa 5 dxil 5 (proved) | `(bfi 0xffffffff:i32 b a 0:i32)` (size 1, isa 2 (valu 2, salu 0, slow 0), depth 1, live 3, dxil 1, dx.op 1, fused 0) | cheaper | 1/1 models | - |
| int/lane-high-half | lower.rs: isa 3 dxil 3 (proved) | `(sub (umax l 32:i32) 32:i32)` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 1, dxil 2, dx.op 1, fused 0) | cheaper | 1/1 models | - |
| int/lane-mask-below | lower.rs: isa 5 dxil 5 (proved) | `(select (icmp.ult n 32:i32) (ubfe 0xffffffff:i32 1:i32 n) 0xffffffff:i32)` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 1, fused 0) | cheaper | 1/1 models | - |
| int/lshl-add | lower.rs: isa 2 dxil 3 (proved) | `(add c (shl a (and s 31:i32)))` (size 3, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 0, fused 1) | equal | 1/1 models | - |
| int/mad-u32-u24 | lower.rs: isa 2 dxil 6 (proved) | `(umad (and a 0x00ffffff:i32) (and b 0x00ffffff:i32) c)` (size 3, isa 1 (valu 1, salu 0, slow 0), depth 1, live 3, dxil 3, dx.op 1, fused 2) | cheaper | 1/1 models | - |
| int/med3-i32 | lower.rs: isa 8 dxil 8 (proved) | `(smin (smax a b) (smax c (smin a b)))` (size 4, isa 4 (valu 4, salu 0, slow 0), depth 3, live 3, dxil 4, dx.op 4, fused 0) | cheaper | 1/1 models | - |
| int/min3-u32 | lower.rs: isa 4 dxil 4 (proved) | `(umin a (umin b c))` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 2, fused 0) | cheaper | 1/1 models | - |
| int/mul-hi-u32 | lower.rs: isa 9 dxil 5 (proved) | `(trunc:i32 (lshr (mul (zext:i64 a) (zext:i64 b)) 32:i64))` (size 5, isa 9 (valu 9, salu 0, slow 1), depth 3, live 2, dxil 5, dx.op 0, fused 0) | equal | 1/1 models | - |
| int/mul-i32-i24 | lower.rs: isa 1 dxil 5 (proved) | `(mul (ibfe a 0:i32 24:i32) (ibfe b 0:i32 24:i32))` (size 3, isa 1 (valu 1, salu 0, slow 0), depth 1, live 3, dxil 3, dx.op 2, fused 2) | equal | 1/1 models | - |
| int/mul-u32-u24 | lower.rs: isa 1 dxil 5 (proved) | `(mul (and a 0x00ffffff:i32) (and b 0x00ffffff:i32))` (size 3, isa 1 (valu 1, salu 0, slow 0), depth 1, live 2, dxil 3, dx.op 0, fused 2) | cheaper | 1/1 models | - |
| int/mul-u32-u24-by-12 | lower.rs: isa 1 dxil 3 (proved) | `(mul (and a 0x00ffffff:i32) 12:i32)` (size 2, isa 1 (valu 1, salu 0, slow 0), depth 1, live 1, dxil 2, dx.op 0, fused 1) | cheaper | 1/1 models | - |
| int/scale-add | lower.rs: isa 1 dxil 2 (proved) | `(umad a 4:i32 c)` (size 1, isa 2 (valu 2, salu 0, slow 1), depth 1, live 2, dxil 1, dx.op 1, fused 0) | none | 1/1 models | - |
| legacy-mac/kept | minabs then fadd: isa 5 dxil 7 (proved) | - | none | - | - |
| legacy-mul/kept | minabs: isa 4 dxil 6 (proved); or: isa 5 dxil 5 (proved) | `(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))` (size 6, isa 4 (valu 4, salu 0, slow 0), depth 3, live 3, dxil 6, dx.op 3, fused 2) | equal | 4/10 models | - |
| legacy-mul/kept/constant-finite-nonzero | by-constant: isa 3 dxil 3 (proved); minabs: isa 4 dxil 6 (proved) | `(select (fcmp.oeq b 0.0:f32) 0.0:f32 (fmul k b))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 0, fused 0) | equal | 4/10 models | - |
| legacy-mul/kept/constant-normal | by-constant: isa 3 dxil 3 (proved) | `(select (fcmp.oeq b 0.0:f32) 0.0:f32 (fmul k b))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 0, fused 0) | equal | 4/10 models | `(fadd (fmul k b) 0.0:f32)` if `(and (and (fcmp.olt (fabs k) 0x7f800000:f32) (fcmp.uge (fabs k) 0x00800000:f32)) (fcmp.oge (fabs k) 0x3f800000:f32))` |
| legacy-mul/kept/integer-tests | minabs: isa 4 dxil 6 (not proved); or: isa 5 dxil 5 (not proved) | `(select (icmp.eq (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0:i32) 0.0:f32 (fmul a b))` (size 8, isa 6 (valu 6, salu 0, slow 0), depth 4, live 3, dxil 8, dx.op 1, fused 0) | found | 9/15 models | `(select (icmp.ult (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0x01000000:i32) 0.0:f32 (fmul a b))` if `(and (fcmp.uge (fabs a) 0x00800000:f32) (fcmp.uge (fabs b) 0x00800000:f32))`; `(select (fcmp.one b 0.0:f32) (fmul a b) 0.0:f32)` if `(and (fcmp.une a 0.0:f32) (fcmp.oge (fabs b) 0x00800000:f32))` |
| legacy-mul/title | minabs: isa 4 dxil 6 (proved); or: isa 5 dxil 5 (proved) | `(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))` (size 6, isa 4 (valu 4, salu 0, slow 0), depth 3, live 3, dxil 6, dx.op 3, fused 2) | equal | 4/10 models | - |
| legacy-mul/title-test-before-flush | minabs: isa 4 dxil 6 (not proved); or: isa 5 dxil 5 (not proved) | - | none | - | - |
| legacy-mul/title-test-before-flush/integer-tests | minabs: isa 4 dxil 6 (not proved); or: isa 5 dxil 5 (not proved) | `(select (icmp.eq (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0:i32) 0.0:f32 (fmul a b))` (size 8, isa 6 (valu 6, salu 0, slow 0), depth 4, live 3, dxil 8, dx.op 1, fused 0) | found | 9/15 models | `(select (icmp.ult (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0x01000000:i32) 0.0:f32 (fmul a b))` if `(and (fcmp.une a 0.0:f32) (fcmp.une b 0.0:f32))`; `(fmul a (select (fcmp.oeq a 0.0:f32) a b))` if `(and (fcmp.une a 0.0:f32) (fcmp.une b 0.0:f32))`; `(select (fcmp.one b 0.0:f32) (fmul a b) 0.0:f32)` if `(and (fcmp.une a 0.0:f32) (fcmp.oge (fabs b) 0x00800000:f32))` |
| legacy-mul/title/constant-finite-nonzero | by-constant: isa 3 dxil 3 (not proved); minabs: isa 4 dxil 6 (proved) | `(select (fcmp.oeq k 0.0:f32) 0.0:f32 (select (fcmp.oeq b 0.0:f32) 0.0:f32 (fmul k b)))` (size 5, isa 5 (valu 5, salu 0, slow 0), depth 3, live 2, dxil 5, dx.op 0, fused 0) | none | 4/10 models | - |
| legacy-mul/title/constant-normal | by-constant: isa 3 dxil 3 (proved) | `(select (fcmp.oeq b 0.0:f32) 0.0:f32 (fmul k b))` (size 3, isa 3 (valu 3, salu 0, slow 0), depth 2, live 2, dxil 3, dx.op 0, fused 0) | equal | 4/10 models | `(fadd (fmul k b) 0.0:f32)` if `(and (and (fcmp.olt (fabs k) 0x7f800000:f32) (fcmp.uge (fabs k) 0x00800000:f32)) (fcmp.oge (fabs k) 0x3f800000:f32))` |
| legacy-mul/title/integer-tests | minabs: isa 4 dxil 6 (not proved); or: isa 5 dxil 5 (not proved) | `(select (fcmp.oeq (fneg a) 0.0:f32) 0.0:f32 (select (fcmp.oeq (fneg b) 0.0:f32) 0.0:f32 (fmul a b)))` (size 7, isa 5 (valu 5, salu 0, slow 0), depth 3, live 2, dxil 7, dx.op 0, fused 2) | found | 9/15 models | `(select (icmp.eq (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0:i32) 0.0:f32 (fmul a b))` if `(and (fcmp.une a 0.0:f32) (fcmp.une b 0.0:f32))`; `(select (fcmp.one b 0.0:f32) (fmul a b) 0.0:f32)` if `(and (fcmp.une a 0.0:f32) (fcmp.oge (fabs b) 0x00800000:f32))` |
| seq/bfe-scale-add | lower.rs: isa 2 dxil 4 (proved) | `(umad (ubfe x 8:i32 8:i32) 4:i32 y)` (size 2, isa 2 (valu 2, salu 0, slow 0), depth 2, live 2, dxil 2, dx.op 2, fused 0) | cheaper | 1/1 models | - |
| seq/mul24-add | lower.rs: isa 2 dxil 4 (proved) | `(umad (and a 0x00ffffff:i32) 12:i32 c)` (size 2, isa 1 (valu 1, salu 0, slow 0), depth 1, live 2, dxil 2, dx.op 1, fused 1) | cheaper | 1/1 models | - |

## Ablation (Brahma benchmarks of known size <= 4 over one or two operands, 20 s each at most)

| Switched off | Problems | Found | Candidates | Time (ms) | Mean complete size |
|---|---|---|---|---|---|
| nothing | 17 | 17 | 33911302 | 34660 | 2.76 |
| equivalence | 17 | 17 | 82195508 | 62841 | 2.65 |
| commutative | 17 | 17 | 42381247 | 29667 | 2.76 |
| constant_ops | 17 | 17 | 36222289 | 37532 | 2.71 |
| canonical_preds | 17 | 17 | 33911302 | 21953 | 2.76 |
| type_direction | 17 | 17 | 51411149 | 34561 | 2.76 |

## Reach (size bound 8)

| Problem | Complete size | Candidates | Classes | Time (ms) | Stopped by |
|---|---|---|---|---|---|
| hd-p13 | 4 | 5946101 | 2003433 | 4619 | bank cap |
| hd-p14 | 3 | 4503702 | 2000946 | 10012 | bank cap |
| legacy-mul/kept | 4 | 7789431 | 2000033 | 16505 | bank cap |

## Registry (`rules.jsonl`, last record of each id)

| Kind | Status | Records |
|---|---|---|
| baseline | proved | 22 |
| baseline | refuted | 19 |
| baseline | unknown | 2 |
| negative | negative | 50 |
| rule | proved | 124 |
