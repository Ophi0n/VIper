# Original DXIL retargeting: technical notes

Branch `viper/original-dxil`. Written on a Mac: no Windows, no AMD GPU, no game file. Nothing below states what the title's containers hold; where a number about the title appears it is a community measurement, labelled as such, that `viper-census` exists to confirm or refute on the owner's files. Labels: **[code]** read in this repository (`file:line` at `dev` c974ca8), **[C]** community measurement not reproduced here (sources in `research-architectures.md`, section E), **[H]** hypothesis, **[T]** tested here on synthetic or public PC containers.

## 1. Result: not available for this title (to be confirmed by the census)

**The idea.** A console shader container is a DXBC container whose `DXIL` part holds the GFX10 machine code and, beside it, the LLVM bitcode the console compiler was given (`crates/larp-shader/src/lib.rs:1-7`, `src/native.rs:66` "0x07 program header + bitcode (or a stub when stripped)") [code]. Today the layer decompiles the machine code into DXIL one instruction at a time, and the AMD driver compiles that back; the result runs 1.7 to 2.7 times the console's instruction count (`RAPPORT-PERF.md` §2). Handing the driver the original bitcode instead would give it what the decompiled form has lost: scalar against per-lane values, real constant buffers and descriptor tables, plain multiplies, native 16-bit floats.

**Why it fails for this title.**

1. The bitcode is reported absent. [C] Leonida's notes on this title's corpus: all 26,503 containers have the parts `SFI0;ISG1;OSG1;PSV0;HASH;DXIL;PRIV` and an `XDAT` table of kinds `0x07` (a program header with the marker `NOBC`, 28 bytes), `0x0d` (the packed machine code) and `0x12`; no `STAT`, `RTS0`, `RDAT` or `ILDN`. The only containers with bitcode it lists are 52 compute shaders of Microsoft's `XboxBvhBuilder.dll`, which this layer does not run. This matches the compiler recipe Microsoft publishes for shipping (`__XBOX_STRIP_DXIL=1`, `-Qstrip_reflect`).
2. Where bitcode is kept it is not PC DXIL. [C] target triple `dxil-ms-xb2`, a named metadata `xbox.compiler.options`, and console intrinsics as calls of functions `@xbox.*` outside `dx.op`. The triple and the metadata are mechanical rewrites; `@xbox.*` calls of memory, wave and hardware intrinsics have no DXIL equivalent.
3. The repository agrees with (1) indirectly: `larp shader-info` counts containers "with LLVM bitcode" only where `DxilProgram::parse` succeeds, which requires the LLVM magic (`src/dxil.rs:105-107`), and the translator never reads the bitcode [code].

**The decisive check** (one command, on a `LARP_SHADER_SAVE` dump or any folder of unpacked files):

```
cargo run --release -p viper-census -- <folder>
```

The second line printed is the answer, then the same per stage and per machine code size:

```
original DXIL: bitcode N / NOBC N / other stub N / absent N (x% of K KiB of machine code with bitcode)
  compute       bitcode N / NOBC N / ...
```

**Go/no-go.** No-go if the share of machine code bytes with bitcode is under 10% overall, or if the programs `39f0e9aeb156a61c`, `7a071f906f98311b` and `6697dff15287e544` (`RAPPORT-PERF.md` §2b, §2c) are not among those with bitcode (`--list` prints one line per container; a dump names files by program hash). If [C] holds the first line reads `bitcode 0 / NOBC 26503` and the question is closed. Go to section 6 only if the heavy compute programs have bitcode and the census puts most of them in "as they are" or "after a rewrite".

**What would revive it.** (a) The census finds bitcode after all (another build of the title, a debug or pre-release package). (b) Another title: the kit's samples and titles compiled without `__XBOX_STRIP_DXIL` keep it [C], and then section 6 applies. (c) Nothing else: the PDBs that hold the bitcode of stripped shaders are not shipped.

## 2. What exists today

### Containers and bitcode

- `Container::parse` (`crates/larp-shader/src/dxbc.rs:74-121`): header, part table, bounds; the digest is read, not checked.
- `DxilProgram::parse` (`src/dxil.rs:86-119`): program version (kind, shader model), size, `DXIL` magic, DXIL version, bitcode offset and size; `prefix` and `trailer` are what a console part adds around the bitcode (`xbox_extras`, `:126-131`). It fails without the LLVM magic, so a stripped program has no `DxilProgram`.
- `native_programs` (`src/native.rs:416-437`): the `XDAT` table at +0x18, entries of 12 bytes (kind, offset in the part, size); only kind `0x0d` is read (`XBCH` zlib stream of `FSSM`, `:439-455`, `:510-602`). Per program: stage, wave size (`:598`), VGPR count, the root layout (`RootParam`, `:377`) and the used-resource table (`UsedResource`, `:402`: class, root type, table offset, first register, stride, descriptor size; no register space).
- There was no reader of LLVM bitcode in the repository: `emit/bitcode.rs` only writes it (unabbreviated records, `:1-6`, `write` at `:1061`). `apps/viper-census/src/bitstream.rs` and `module.rs` are new.
- `apps/larp/src/shader.rs` (`larp shader-info`): counts DXIL parts, parsable programs, `XDAT` and `xbop` (`:159-175`); native code is decoded "independent of the bitcode: titles may strip it" (`:111`).

### How emitted containers are finalised

- Parts in order `SFI0, ISG1, OSG1, [PSG1,] PSV0, HASH, DXIL` (`emit/shader.rs:1251-1258`); `HASH` is 20 zero bytes; program header SM 6.6, DXIL 1.6, bitcode offset 16 (`:1180-1187`); `PSV0` is runtime info version 2 with 24-byte resource records (`emit/container.rs:166-303`).
- The container digest is the DXBC modified MD5 of the bytes from offset 20 (`emit/container.rs:310-368`, public as `emit::container_digest`, `emit/mod.rs:296-301`). This is the whole of "signing": the validator in `dxil.dll` is loaded only by offline tools and tests (`emit/validator.rs:1-6`); the runtime hands `HostShader::dxil` to D3D12 as it is (`crates/larp-gpu/src/pipeline/host.rs:758-766`). No use of the bypass digest or of experimental shader models.
- Replacement shaders are compiled at build time by `dxc` (`apps/larp/build.rs`), loaded by `larp-gpu/src/shader_replace.rs`, which recomputes the digest and refuses a file with `RTS0` (`:441`).

### Host root signatures

- The title's root signature is a PC-layout description; serialising goes to the host's `d3d12.dll` with the console's flags dropped, and the blob is stored but nothing reads it (`larp-gpu/src/root.rs:1-6`, `:164-169`). The title's `Set*RootSignature` calls are ignored state.
- The host root signature is the layer's own, per pipeline (`larp-gpu/src/pipeline/host.rs:1-6`, built `:618-750`, serialised `:1250-1295`): per stage a block of root constants `b0, space 0` for the user-data dwords, root views in space 1 at the title's root parameter index, static samplers for immediate samplers, and the flags `CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED`. What goes into it comes from the translation (`HostShader`, `emit/mod.rs:305-363`), which gets it from the machine code's own tables, not from the title's root signature.

### Descriptor tables

- The title binds a table by address (`larp-gpu/src/draw.rs:2441`); a table's user-data dword is its byte offset in the bound heap, and a table outside the bound heaps is logged and read as 0 (`draw.rs:2699-2710`).
- Translated code loads a view descriptor as the machine code does, at a byte address; the host gives each stage, in scratch memory, a list of host view slots per table (a dword per 32-byte console slot) read through the raw SRV `t252` (`emit/shader.rs:78-97`, `larp-gpu/src/draw.rs:4958-4966`, `emit/lower.rs:10232`). Constant views in tables are no descriptor: the list dword says where the bytes lie (`emit/lower.rs:9693-9709`).
- The host view heap holds the title's slots in the title's order, then a null slot, single slots and staged views (`larp-gpu/src/descriptor/host.rs:1-9`); sizes 32 bytes a view and 16 a sampler (`larp-gpu/src/descriptor.rs:1-7`).
- `larp-gpu/src/tablefill.rs:1-26`: a flush allocates a table "in the context's transient page", fills it whole and binds it in the same call; persistent tables are written only through `CopyDescriptorsSimple`. The header gives no reason for not using real D3D12 tables, and does not say that a table lies outside any heap; `draw.rs:2699-2710` treats that case as an anomaly. The structural reason visible in the code is the machine code itself: it reads descriptors by byte address, which a register-bound table cannot serve.

### Fix-ups of the translated code, and whether original DXIL would need them

| Fix-up | Where | Property of | Original DXIL |
|---|---|---|---|
| Legacy multiply guards | `emit/lower.rs:5406` | machine code (`v_mul_legacy_f32`) | not needed |
| f16 conversion by integer steps | `emit/lower.rs:5206` | machine code (MODE rounding, packed halves) | not needed |
| Lane reads, wave splits, loop limits, mesh group scaling | `emit/lower.rs`, `emit/mod.rs:1286-1300` | machine code | not needed |
| Raw 32-bit colour exports | `native.rs:173-189` | machine code | not needed |
| Half and integer/d16 view twins | `emit/mod.rs:327-339`, `emit/shader.rs:40-47` | machine code reading 16 bits through any view | not needed |
| Lists of host slots by byte address (`SLOT_TABLES`) | `emit/shader.rs:78-97` | machine code loading descriptors by address | replaced by real tables (section 6) |
| Memory by address (`SLOT_MEMORY`, `USER_VIEW_ADDRESS`) | `emit/shader.rs:156-190` | machine code using raw pointers | not needed, unless the bitcode calls `@xbox.*` memory intrinsics |
| Ray-query substitution | `emit/sites.rs:1-8` | machine code (inlined walks of the console structure) | not needed if the bitcode has `RayQuery` operations; the host structures stay |
| Stride per heap slot (`SLOT_STRIDES`) | `emit/shader.rs:23-35` | resource model (the stride is in the descriptor, not the code) | not needed in the shader; the host makes structured views with the title's stride |
| Heap index clamps | `emit/shader.rs:708-760`, `emit/lower.rs:10232` | host heap size and driver faults | still needed and cannot be patched in: open risk |
| Raw view start off 16 bytes (`SLOT_SHIFTS`, `USER_VIEW_BIAS`) | `emit/shader.rs:49-65`, `:191-199` | resource model | still needed without a shader patch: byte-offset views (`larp-gpu/src/byteviews.rs:1-22`, `ID3D12Device15`) for heap views; root views unsolved |
| Table constants read raw (`CONSTANTS_IN_HEAP`) | `emit/shader.rs:99-110` | resource model (a CBV is an address in title memory) | needs real CBVs: size a multiple of 256 bytes, placement: open risk |
| View kind and format chosen by how the code reads | `emit/mod.rs:58-67`, `emit/lower.rs:8808-8838` | both | host must make each view as the title described it |
| Depth twins | `larp-gpu/src/resource.rs:338-345` | resource model (depth with unordered access) | still needed, host only |
| Written-range compare and copy back | `larp-gpu/src/host.rs:3283`, `shadow.rs:1-11` | resource model (title memory) | still needed, host only |
| Quad sample mask variant | `emit/mod.rs:430-436`, `emit/shader.rs:206-213` | console command-list state | needs a shader patch: such pipelines stay translated |
| Rectangle list geometry shader | `emit/rect.rs:1-28` | console topology | still needed; built from signatures alone, works unchanged |

## 3. The census tool

`apps/viper-census` depends on `larp-shader` and std, and adds nothing to `larp-shader`: the shader cache key (`larp_shader::SOURCES`) does not change.

```
cargo run --release -p viper-census -- [--list] [--detail] <file or folder>...
```

It finds every `DXBC` container at any offset of every file (as `larp shader-info` does for raw containers; packed SGD5 records are not unpacked: use a `LARP_SHADER_SAVE` dump). Per container (`--detail`):

- **What stands where the bitcode would be** (`src/console.rs`): `bitcode` when the program header's range, or the header inside an `XDAT` blob of kind 7, starts with the LLVM magic; `NOBC` when the marker stands anywhere in the part outside the packed machine code (its offset is printed); `other stub` otherwise, with size and first 8 bytes; `absent` when there are no such bytes or no `DXIL` part. The stub's real layout is unknown here: the tool is written so that the first run shows it.
- **Machine code**: stage, bytes, wave size, VGPRs, the root layout and used-resource tables (from `native_programs`).
- **Surviving parts**: `SFI0` flags by name; `PSV0` runtime info (stage data, wave lane range, thread group, entry name), resource bindings (type, space, register range, kind, flags) and signature elements; `ISG1`/`OSG1`/`PSG1` rows; `RTS0` if present; `PRIV`, `HASH`, `ILDN` as size, first bytes and printable strings; every `XDAT` entry with its first bytes, and the strings of kind `0x0a` (compiler options).
- **Where bitcode exists** (`src/bitstream.rs`, `module.rs`, `dxil.rs`, `ops.rs`): triple, shader model, DXIL and validator versions, entry flags, `dx.resources` (class, register, space, range, kind, cbuffer size, element type, stride), each `dx.op` opcode called with its count, held against the public table of 345 opcodes (DirectXShaderCompiler `DxilConstants.h` and `DxilOperations.cpp`, DXIL 1.10, read from the repository on 2026-12-09), and every called function that is no `dx.op` (`@xbox.*`).

The corpus summary gives the counts by stage and by machine code size, the part lists and `XDAT` kind lists (directly comparable with [C]), `PSV0` shapes, how many `PSV0` bindings the machine code's used-resource table also names, and for programs with bitcode: (a) PC could take as they are, (b) after named rewrites (`retarget-triple`, `strip-named-metadata`, `strip-entry-tags`, `clear-shader-flags`, `raise-dxil-version`, `rebuild-psv0`, `rebuild-signatures`), (c) not, with each reason and its call count (`calls @xbox.X`, an opcode that is no PC opcode, an opcode called through another class than PC's).

Validation [T]: 29 unit tests (bitstream with every abbreviation encoding, `BLOCKINFO`, truncations; module value numbering; classification; stub recognition; a synthetic `XBCH`/`FSSM` blob through the real `native_programs`; the translator's own `quad_mask_ps` and `rect_list_gs` containers read back with the exact opcode counts). Run by hand, not committed: 381 containers compiled by real `dxc` (validators 1.6 to 1.10, all stages, from the test suites of vkd3d-proton and dxil-spirv) read without one reader error, 349 "as they are", 32 libraries without `PSV0`; their `PSV0` bindings agree with `dx.resources`.

## 4. Metadata-guided translation

Question: for a stripped program, do the surviving parts tell the machine-code translator something it does not already recover? Each row is held against what `crates/larp-shader` reads today.

| Fact | Where it survives | Already known from | New |
|---|---|---|---|
| Stage | `PSV0` info, program header | `FSSM` slot (`native.rs:83-92`) | no |
| Wave size | `PSV0` lane range (a bound) | record flags (`native.rs:598`), exact | no |
| Thread-group size | `PSV0` info from 48 bytes | compute stage data (`native.rs:585-592`); for mesh `PSV0` is already used (`emit/mod.rs:1288-1300`) | no |
| Depth output, per-sample run | `PSV0` stage data | `DB_SHADER_CONTROL`, `SPI_PS_INPUT_ADDR` (`native.rs:659-662`) | no |
| Early depth-stencil | entry flags: gone with the bitcode | `DB_SHADER_CONTROL` | not in `PSV0` |
| Signature rows, masks, system values | `ISG1`/`OSG1`/`PSG1` | already used (`emit/mod.rs:1241-1242`, `:1399`) | no |
| Interpolation modes | `PSV0` elements | already used (`emit/mod.rs:1243-1258`, `:1347`) | no |
| 16-bit signature elements | `ISG1` component type and minimum precision, `PSV0` | per-input and per-output `fp16` and packing flags of the stage data (`native.rs:626-631`, `:687-688`), exact | no |
| Resource class and first register | `PSV0` bindings | `UsedResource.kind`, `.lower_bound` (`native.rs:402-414`), used at `emit/lower.rs:8608`, `:8833`, `:9452` | no |
| Register space, range end | `PSV0` bindings | not in the machine tables | yes, unused: the code addresses tables by root parameter and offset, never by register |
| Raw, structured or typed buffer; texture dimension | `PSV0` type, and kind with 24-byte records | the access instruction (`emit/lower.rs:8808-8838`), per use | declared kind per binding instead of per use |
| Structured stride | not in `PSV0` | `UsedResource.stride` for table entries; `SLOT_STRIDES` for heap-indexed views (`emit/shader.rs:23-35`) | no |
| Constant buffer size and layout | gone (`dx.resources`, `STAT`) | the reads the code makes (`HostShader::constant_reads`, `emit/mod.rs:347-353`) | no |
| Element type (float, unorm, 16-bit) | gone | the format in each access instruction | no |
| Heap-indexed resources (SM 6.6) | not bindings: only the `SFI0` flag | root types `ResourceHeap`/`SamplerHeap` (`native.rs:346-359`) | no |
| Uniform (per-wave) values | nowhere | scalar against vector registers in the code | no |
| Native 16-bit types, minimum precision, wave ops, 64-bit integers | `SFI0` flags | the instructions themselves | no |
| Entry name | `PSV0` info from 52 bytes | nothing | yes: a name for logs and replacement work |
| `PRIV`, `xbop` | present [C]; contents unknown | — | unknown: the census prints their first bytes and strings |

**Plain answer.** `PSV0`, `SFI0`, `ISG1` and `OSG1` add nothing the translator needs for code generation. Everything they say of the program is either already read from them (signatures, interpolation, mesh thread count) or known more exactly from the machine code's record (wave size, 16-bit packing, resource class and register, depth output). The facts that would change the generated code (constant buffer layouts, element types, strides, what is uniform) were in the bitcode and in `STAT`, which are gone. The census measures the one overlap that can be checked on real files: how many `PSV0` bindings the used-resource table also names.

What remains, ranked by expected benefit; all **[H]**, none needs `PSV0`:

1. **Table constant buffers as real constant buffer views.** The translator knows a table entry is a constant view (`UsedResource.kind == Cbv`) and reads it with `rawBufferLoad` on a raw SRV (`emit/lower.rs:9693-9790`), where a root CBV already gets `cbufferLoadLegacy` (`emit/lower.rs:8685-8702`). `RAPPORT-PERF.md` §2a attributes scalar loads turned per-lane (3 to 42 vector loads on a typical pixel shader) to the driver not proving these reads uniform. A `cbufferLoadLegacy` through a CBV handle is uniform by construction. Cost: the host must make a CBV per table constant view (256-byte size granularity, title memory read in place), which is a `larp-gpu` change. Measure first with RGA on one pixel program compiled both ways.
2. **Declared kind for bindings picked at run time.** Where the code selects a descriptor by control flow or per lane (`Source::Phi`, `Lanes`, `LanePhi`, `resource.rs:75-97`), the `PSV0` kind of the bindings in range could replace the per-use guess. Benefit unknown; the census shows whether 24-byte records (with kinds) exist in the corpus at all.
3. **Entry names in logs and `shaders/replace`.** No speed, less time finding which program a hash is.
4. **Register space and range end.** Would let the host check a replacement's bindings against the title's declaration (`shader_replace.rs:465-513` checks against the host root signature today). No speed.

Not on this list because they are properties of the machine code, not of metadata: legacy multiply (the public sample pairs in `research-architectures.md` §E6 show the console compiler emits `v_mul_legacy_f32` for a plain `fmul fast`), bounds, register pressure.

## 5. Open risks if the idea is revived

1. **Console-only DXIL.** `@xbox.*` calls and unknown opcodes block a program outright; the share is unknown until bitcode is found. [C] the only bitcode known for this title is the BVH builder's, the code richest in such intrinsics.
2. **Behaviour only the machine code has.** A title can depend on what the console compiler did with its DXIL: `0 × x = 0` from `v_mul_legacy_f32`, clamped reciprocal square roots, NaN handling, f16 rounding. The same DXIL through the PC compiler need not reproduce it.
3. **Equal DXIL, equal code?** That the PC driver's compiler emits code close to the console's from the same bitcode is a hypothesis. [C] Microsoft's own 2026 note that an ACO-based console compiler beats the "legacy backend" by 8 to 20% says compilers differ materially on this hardware.
4. **Validation and digest.** A rewrapped container must carry the DXBC digest (computable, `emit::container_digest`); the debug layer and `dxil.dll` would validate it against PC rules, which a module with a console triple or metadata fails. Validator version above the host's: behaviour unknown.
5. **Shader model and root signature version.** A program compiled for a model the driver lacks, or relying on console root-signature flags (dropped at `root.rs:28`), has no fallback but translation.
6. **No shader patching.** Clamps, quad masks, view shifts and biases are patched into translated code today; original bitcode would need a bitcode rewriter or a host-side solution for each (section 2 table).

## 6. Sketch of the hybrid backend, should bitcode be found

Per program: original DXIL when the census verdict is (a) or (b), translation otherwise; the choice is by program hash and can be switched off per program, like replacements.

**Shader side.** Rewrap: a container with the source's PC parts and a `DXIL` part reduced to the 24-byte header (bitcode offset 16) and the bitcode, digest recomputed. Not built: the re-scope dropped it before it was written. The rewrites of class (b) need a bitcode writer for arbitrary modules, which `emit/bitcode.rs` is not.

**Host side (`larp-gpu`, design only).** A second binding path that binds the title's root signature shape:

- root constants and root views as the title set them (root views need the 16-byte question of section 2 answered);
- descriptor tables as real host tables. A table inside the title's shader-visible heap maps to the same range of the host heap, which already keeps the title's order. A transient table filled per flush needs its staged host views copied into a contiguous range of dynamic host slots at each fill: `CopyDescriptors` at an estimated 20 to 40 ns per descriptor (not measured), so about 0.6 to 1.3 µs for 32 descriptors per draw, against a main thread already at 2.5 to 3 µs per draw (`RAPPORT-PERF.md` §1); and the sources must sit in a CPU-only heap, which the staged views (in the shader-visible heap today, `descriptor/host.rs:1-9`) are not;
- samplers and static samplers from the title's root signature blob, which `root.rs:164-169` already keeps;
- constant views as real CBVs, structured views with the title's stride, typed views with the title's formats.

**First experiment, before any of it** (needs bitcode, so today only the 52 BVH shaders [C] or a kit sample): extract the bitcode, wrap it as a PC container, compile for `gfx1031` with Radeon GPU Analyzer and compare with the console listing of the same program:

```
larp shader-info --disasm <hash>.compute.cdxil > console.txt
rga -s dx12 -c gfx1031 --cs-blob <rewrapped>.dxil --rs-bin <root signature> --isa pc.txt
```

Compare instruction count, VGPRs, SGPRs, spill bytes and `v_readfirstlane` count, as in `RAPPORT-PERF.md` §5 step 4 (the `rga` options are that report's; check them against `rga -s dx12 -h`). The root signature must be the title's (not dumped today: `LARP_ROOT_DUMP` writes the host's, `emit/host.rs:231-237`) or any that covers the bindings the census lists.

**Stages.** 0: census (done, awaiting the owner's files). 1: the experiment above on three heavy programs; stop unless instruction counts come within 1.2 times the console's. 2: rewrap and the root-signature mirror for compute programs with no table (root views and constants only). 3: tables, CBVs. 4: graphics stages.

## 7. Not verified

- Anything about the title's files: bitcode or `NOBC` counts, the stub's layout, part lists, `PSV0` record sizes, the contents of `PRIV` and of the compiler options. The census reports them; it has never read a console container.
- `XDAT` entry offsets are taken relative to the part, as `native.rs` does; one community note says relative to the `XDAT` header for other compiler versions. The `NOBC` search does not depend on it; the kind 7 blob lookup does.
- The `PSV0` tables after the signature elements are not read; `PSV0` info sizes above 52 bytes are read for their first 52 bytes only.
- No D3D12, no driver, no `dxc`, no RGA was run. The copy cost per descriptor, the CBV benefit and every item marked [H] are estimates.
- The community measurements [C] were not reproduced.
