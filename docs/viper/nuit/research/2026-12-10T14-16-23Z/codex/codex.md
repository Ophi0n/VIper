# Plan for Codex, session 2026-12-10T14-16-23Z

Written by `viper-lab research run`; nothing here has run. Each step is also a `viper.plan/1` file beside this one.

## Autolab: the rule families bfe, bfm, mad24, med3, mul24

Never measured on the card. The replay times every exact variant of each captured program, `LARP_SYNTH_RULES` among them; capture the hot compute programs where `synth applies` counts sites (step below), with `LARP_CARD_TIMES=1` (`docs/viper/lab/autolab.md`, « Ce que Codex lance »).

```powershell
cargo build --profile diag -p larp --features diagnostics
cargo build --release -p viper-lab -p viper-probe
$lab = ".\target\release\viper-lab.exe"
$P = ".\target\release\viper-probe.exe"
$W = "D:\viper-captures"
& $lab cardtimes <play.log> --out $W\cardtimes
$env:LARP_RECORD = "<hash1>:p,<hash2>:p"
$env:LARP_RECORD_PACKAGES_DIR = "$W\captures"
$env:LARP_CARD_TIMES = "1"
# play to the scene; the log says "dispatch package: written"
Remove-Item Env:LARP_RECORD, Env:LARP_RECORD_PACKAGES_DIR, Env:LARP_CARD_TIMES
& $lab autolab run $W\captures --probe $P --out $W\autolab --card-times $W\cardtimes\cardtimes.json --seed 7
```

Report `autolab.json`; the next session reads it with `--autolab`.

## Sites of the exported rules in the title's dump

```powershell
cargo build --release -p viper-lab -p viper-probe
$lab = ".\target\release\viper-lab.exe"
$P = ".\target\release\viper-probe.exe"
$W = "D:\viper-captures"
& $lab synth applies <the LARP_SHADER_SAVE folder> --out $W\applies
```

Report `applies.json`: counts only, no program of the title.

## Hardware probes

No probe below has runnable code in the repository: the protocol is the plan. A HIP way waits for the owner's decision to install HIP; a D3D12 way is a compute shader and its RGA listing. Mark each task with `viper-lab results plan mark <plan> <position> --status ok` once its answer is in the register (`docs/viper/nuit/desaccords/`).

- `C2` (HIP): open question: Produit legacy (v_mul_legacy_f32, v_fma/fmac_legacy_f32) : le test du zéro a-t-il lieu avant ou après la mise à zéro des dénormaux d'entrée demandée par MODE ? protocol on RX 6700 XT (gfx1031): s_setreg MODE.FP_DENORM f32 = 0 (vidés), puis v_mul_legacy_f32 sur (0x00000001, +inf), (0x00000001, -1.0), (0x80000001, qNaN) ; AfterFlush donne +0 aux trois, BeforeFlush NaN, -0 (vidé) et NaN. Répéter v_fma_legacy_f32 avec C = 1.0. its way is HIP: waits for the owner's decision to install it
- `allowed host freedom: FMad fused or not (the RX 6700 XT does not fuse: inexact there, known L1)` (host-freedom): forms exact only up to this freedom of the host: what the card does settles it
- `allowed host freedom: a division within D3D's 2.5 ULP` (host-freedom): forms exact only up to this freedom of the host: what the card does settles it
- `allowed host freedom: a float out of an integer's range (D3D saturates)` (host-freedom): forms exact only up to this freedom of the host: what the card does settles it
- `allowed host freedom: the sign and payload of a NaN` (host-freedom): forms exact only up to this freedom of the host: what the card does settles it
- `allowed host freedom: which zero FMin and FMax give` (host-freedom): forms exact only up to this freedom of the host: what the card does settles it
- `dx10-clamp` (D3D12): open question: Le modificateur clamp rend-il 0 pour un NaN (MODE.DX10_CLAMP posé) ou le laisse-t-il passer (DX10_CLAMP clair), et quel bit le titre pose-t-il ? protocol on RX 6700 XT (gfx1031): Recenser le bit 21 de SPI_SHADER_PGM_RSRC1 dans les enregistrements du titre ; sur la carte, asuint(saturate(asfloat(0x7fc00001))) et la liste RGA du shader.
- `med3-zeros` (D3D12+AGS): open question: v_med3_f32 / v_med3_f16 avec des zéros de signes différents : -0 est-il ordonné sous +0, ou les zéros sont-ils égaux comme dans le pseudo-code (==) ? protocol on RX 6700 XT (gfx1031): AGSMed3F sur les triplets de zéros des vecteurs med3-*, lus en mémoire ; comparer les bits.
- `minmax-deux-nan` (D3D12): open question: v_min_f32 / v_max_f32 avec deux NaN (IEEE = 0) : le résultat est-il src0 ou src1 ? protocol on RX 6700 XT (gfx1031): a = 0x7f800001, b = 0x7fc00002 lus en mémoire, puis inversés ; écrire asuint(min(a, b)) et asuint(max(a, b)) ; noter src0/src1 depuis RGA.
- `nan-defaut` (D3D12): open question: Quel NaN une opération flottante produit-elle quand aucun opérande n'est un NaN (0 × inf, inf - inf, racine d'un négatif) : 0xFFC00000 ou 0x7FC00000 ? protocol on RX 6700 XT (gfx1031): Lire en tampon a = 0, b = +inf, écrire asuint(a * b) ; idem inf - inf et sqrt(-1). Comparer à 0xFFC00000.
- `nan-priorite` (HIP): open question: Quand une opération à plusieurs sources voit plusieurs NaN, ou un produit invalide (0 × inf) avec un NaN en C, quel NaN rend-elle ? protocol on RX 6700 XT (gfx1031): v_fma_f32(0, +inf, 0x7fc00123) et v_fma_f32(0x7fc00001, 0x7fc00002, 0x7fc00003), v_mul_legacy_f32(0x7fc00001, 0x7fc00002), v_add_f32(0x7fc00001, 0x7fc00002), IEEE = 0 puis 1 ; lire les bits. its way is HIP: waits for the owner's decision to install it
- `omod` (HIP): open question: Quand le modificateur de sortie OMOD (mul:2, mul:4, div:2) s'applique-t-il : toujours, seulement avec IEEE = 0, ou seulement avec IEEE = 0 et les dénormaux de sortie du type du résultat vidés ? protocol on RX 6700 XT (gfx1031): s_setreg MODE (FP_DENORM f32 et f16/f64, IEEE) ; v_mul_f32 et v_mul_f16 avec mul:2 et div:2 sur 1.0 et sur le plus petit normal ; quatre MODE : (vidés, IEEE 0), (gardés, IEEE 0), (vidés, IEEE 1), (f32 vidés, f16 gardés = MODE du titre). its way is HIP: waits for the owner's decision to install it
- `omod-ordre` (HIP): open question: Quand OMOD s'applique à un résultat f16 ou à une conversion vers un format plus étroit, est-il appliqué après l'arrondi au format de destination (puis mise à zéro de sortie) ou avant ? protocol on RX 6700 XT (gfx1031): MODE f16 vidés et IEEE = 0 ; v_mul_f16 div:2 sur (1.5, 65504), v_cvt_f16_f32 mul:2 sur 0xb87fe800, v_cvt_f32_f64 mul:2 sur 0xb80fffffe8000000 ; RoundThenScale donne 0x7c00, +0, +0. its way is HIP: waits for the owner's decision to install it
- `snan-ieee0` (HIP): open question: Avec MODE.IEEE = 0, un NaN signalant en opérande ressort-il tel quel (bit silencieux à 0) ou rendu silencieux ? protocol on RX 6700 XT (gfx1031): Sous IEEE = 0 puis 1 (s_setreg), v_add_f32, v_mul_f32, v_fma_f32, v_mul_legacy_f32 avec 0x7f800001 et 1.0 ; lire les bits. its way is HIP: waits for the owner's decision to install it

