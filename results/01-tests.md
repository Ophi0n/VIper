# 01 — Tests de justesse sous Windows

Une invocation par test GPU. RX 6700 XT seule carte matérielle énumérée, WARP sur l’adaptateur logiciel. Les cinq tests ont atteint leur bilan et les deux backends ont exécuté les cas. Aucun retrait, blocage ou reset du périphérique signalé.

| Test | RX 6700 XT | WARP | Verdict |
| --- | --- | --- | --- |
| H1, règles synthétisées et champs de bits | 7 488 cas, 0 écart | 7 488 cas, 0 écart | Réussite |
| FMA exact | 6 216 cas, dont 5 232 coïncident avec l’arrondi unique qui conserve les dénormalisés et 6 216 avec le modèle qui les remet à zéro | 6 216 cas, dont 6 216 coïncident avec le modèle qui conserve les dénormalisés et 5 232 avec la remise à zéro | Réussite selon les modèles admis par le test |
| `v_mad_u64_u32`, deux formes et retenues | 124 cas faux sur 324 dans la retenue `i64` quand l’addend recouvre le deuxième facteur. Aucun écart signalé ailleurs, y compris `dwords`. | Aucun écart signalé | Échec de justesse, code 101 |
| Arrondi des deux formes f16 vers le pair le plus proche | Exécuté | Exécuté | Réussite |
| Constantes flottantes inline lues en opérandes 64 bits | Exécuté | Exécuté | Réussite |

### Cas H1 par règle et forme

Le test imprime un bilan par forme après vérification des deux backends.

| Règle | Forme | Cas par backend | Écarts |
| --- | --- | ---: | ---: |
| `r-9f0854ba0c1fa8bf` | `v_bfe_i32` | 1 728 | 0 |
| `r-748a5004485e2094` | `v_bfe_u32` | 1 728 | 0 |
| `r-ae1116dad96e3a7c` | `v_bfm_b32` | 144 | 0 |
| `r-ae1116dad96e3a7c` | `s_bfm_b32` | 144 | 0 |
| `r-4eabd9491b287e8c` | `v_mad_u32_u24` | 1 728 | 0 |
| `r-798b52f5ca6fd253` | `v_med3_i32` | 1 728 | 0 |
| `r-73c114154e2f38d9` | `v_mul_i32_i24` | 144 | 0 |
| `r-47943f5a309021cb` | `v_mul_u32_u24` | 144 | 0 |

La seule ligne de compte d’erreurs imprimée pour `v_mad_u64_u32` est `v_mad_u64_u32 i64 hardware v[2:3] carry: 124 of 324 wrong`. Le test reproduit l’écart avec un programme synthétique. Le réglage `LARP_MAD64_CARRY` reste celui du commit épinglé. [Notes du traducteur, section 2.4](../docs/viper/nuit/upstream-traducteur.md)

### Fences et files

`cargo test --locked -p larp-gpu --lib -- fence:: queue::tests late_signal_tests the_slots_met the_spread without_the_spread` a passé 7 tests, 0 échec et 0 ignoré.

### Microbenchmark de recherche par plage

Médianes Criterion en microsecondes par recherche, issues de cpu.heap_pass.watches. Un seul processus, sans répétition A/A. Temps mesurés sur des plages synthétiques, sans extrapolation vers les FPS.

| Plages surveillées | Changements | Balayage, µs | Recherche par plage, µs |
| ---: | ---: | ---: | ---: |
| 90000 | 1 | 288,480 | 1,915 |
| 90000 | 8 | 472,007 | 4,056 |
| 90000 | 64 | 725,005 | 13,299 |
| 20000 | 8 | 109,751 | 1,210 |
