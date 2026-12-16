# 03 — Static RGA checks

## Rerun with explicit root signatures

After the initial failures, the documented procedure generated 94 root signatures. Each of the nine strategies then produced 80 listings with Shader Model 6.6. The detailed report includes rejections, per-program comparisons and register counts. In-game performance measurements are still pending. [Rerun report](03-rga/report.md) · [Aggregate data](03-rga/report.json)

## Initial run

The run used commit `353754517d06642ffbb4cc85fecae83f9f8b9f8e`, RGA 2.15 and AMD DX12 compiler 8.18.10.0500 from the active driver 32.0.21045.29003. It targeted `gfx1031` with four jobs per strategy. The selection covered the 102 hot programs identified by CardTimes in campaign 17. All 102 containers and their 102 reference DXIL files were available. This report covers the initial commands in step 3. [Step 3 protocol](https://github.com/Ophi0n/VIper/blob/c6a17d88d2a3de269bc75e85fe1911244e3dc8f7/docs/viper/18-campagne-nuit.md#L391-L419)

## Translation

`viper-lab translate` produced 102 DXIL files for each of the nine strategies, totaling 918 translations with zero failures. The comparison with the dump uses the translator’s reported results. The comparison with `base` checks SHA-256 hashes for the same programs across strategies.

| Strategy | Translated | Failures | DXIL instructions | DXIL bytes | Identical to dump | Different from dump | Different from `base` | ISA listings / RGA inputs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `base` | 102 | 0 | 738 105 | 7 046 101 | 22 | 80 | 0 | 0 / 102 |
| `synth-bfe` | 102 | 0 | 737 533 | 7 057 825 | 14 | 88 | 66 | 0 / 102 |
| `synth-bfm` | 102 | 0 | 738 089 | 7 046 337 | 22 | 80 | 4 | 0 / 102 |
| `synth-mad24` | 102 | 0 | 734 386 | 7 047 069 | 14 | 88 | 37 | 0 / 102 |
| `synth-med3` | 102 | 0 | 737 537 | 7 047 609 | 22 | 80 | 12 | 0 / 102 |
| `synth-mul24` | 102 | 0 | 737 990 | 7 046 089 | 22 | 80 | 7 | 0 / 102 |
| `synth-all` | 102 | 0 | 733 109 | 7 057 777 | 14 | 88 | 67 | 0 / 102 |
| `fma-exact` | 102 | 0 | 1 504 471 | 10 349 065 | 4 | 98 | 97 | 0 / 102 |
| `legacy-fma-fused` | 102 | 0 | 742 466 | 7 070 057 | 20 | 82 | 54 | 0 / 102 |

### Host model

The translation JSON confirms the AMD RDNA2 model with `LAB_NATIVE_MIN_MAX=1`, `LAB_NATIVE_HALF=0`, `LAB_NATIVE_HALF_OPS=0`, a maximum wave size of 64 and view limits of 999 999 and 606 782. These values match the available observations from the campaign 17 warm-up. Check 5b from campaign 16 did not run. The protocol requires that check before attributing differences solely to translator fixes. **22 `base` translations were identical and 80 differed** when compared with the campaign 17 dump from a different commit. Without prior validation of the model, the exact effect of fixes enabled by default remains unknown. [Host model](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/README.md#the-host-model) · [Check 16.5b](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/docs/viper/16-campagne-laboratoire.md#L454-L458) · [Campaign 16 status](https://github.com/Ophi0n/VIper/blob/c6a17d88d2a3de269bc75e85fe1911244e3dc8f7/docs/viper/18-campagne-nuit.md#L11-L15)

## RGA backend

Each of the nine `viper-lab backend rga <strategy> --rga <RGA> --amdxc <driver-compiler> --jobs 4` calls wrote a local error summary. RGA ran on 94 programs per strategy, for 846 invocations. VIper’s command wrapper has no option for the eight mesh blobs in each strategy. None of the 918 results yielded usable ISA. [Stage selection and command](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/rga.rs#L81-L120) · [Counting results](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/rga.rs#L177-L226)

| Stage and observed cause | `base` and seven other strategies, each | `synth-bfm` | Total across nine strategies |
| --- | ---: | ---: | ---: |
| Compute, HLSL root signature compilation failed with X4612 | 24 | 24 | 216 |
| Pixel, no shader model generated for the auxiliary vertex stage | 70 | 69 | 629 |
| Pixel, RGA process exception `0xc0000005` | 0 | 1 | 1 |
| Mesh, no blob option in the command wrapper | 8 | 8 | 72 |
| **No listing** | **102** | **102** | **918** |

- **Compute.** The initial commands supplied no binary root signature. Each invocation log shows that reflection generated the signature, then compilation from an HLSL definition rejected the `CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED` flag with X4612. The exit code was 0. The flag enables direct heap indexing in Shader Model 6.6. [Explicit signatures and reflection in VIper](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/README.md#L52-L79) · [DirectX specification](https://microsoft.github.io/DirectX-Specs/d3d/HLSL_SM_6_6_DynamicResources.html#root-signature-changes)
- **Pixel.** In 629 cases, offline compilation stopped while selecting the shader model for the auxiliary vertex shader, after reflection generated that shader and the pipeline state. The exit code was 0 and the final message was generic. For `74d016634e50b80e.pixel` under `synth-bfm`, the process exited with `0xc0000005`. The SHA-256 hash of this program’s DXIL matches `base`, ruling out a BFM change to its bytes as the cause of the exception. [Output handling and auxiliary vertex shader](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/rga.rs#L121-L174)

## Combined report and scope of the findings

The protocol command that passes all nine strategy directories to `viper-lab report` exited with `dxil.json is in two of the folders given: a report is of one run`. The reader accepts at most one input file of each type across all directories. It combines console, DXIL and ISA data for a single run. Comparisons require a separate baseline report. This command produced no combined report. [Input checks](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/report.rs#L728-L754) · [Baseline comparison](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/apps/viper-lab/src/report.rs#L772-L783)

The DXIL differences show that the strategies changed the translation of some programs. Without listings, the initial run could not establish differences in ISA, VALU, SALU, VGPR, SGPR, scratch memory or waves on this driver. These trials yielded static DXIL counts and tooling errors. They did not measure speed.
