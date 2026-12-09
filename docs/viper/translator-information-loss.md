# Shader translator: where the console's efficiency is lost

Working notes. Base: `dev` at `c974ca8`; line numbers are those of branch `viper/translator-scalar` (`lower.rs` has 19 lines more than on `dev`: 4 before line 4600, the rest by line 4940).

Nothing here was run on a GPU. Every claim about a driver compiler carries one of three labels:

- **(a)** measured, by the data cited (`docs/viper/RAPPORT-PERF.md`, the task's figures for `39f0e9aeb156a61c`; other people's measurements).
- **(b)** derived from public compiler sources. They were read through a fetch tool that relays file text, so function names and conditions are relayed, not byte-checked. LLVM = `llvm/llvm-project` main, LLPC = `GPUOpen-Drivers/llpc` dev, Mesa = main (read from a GitHub mirror). `docs/viper/research-architectures.md` (sections A3, B3, B4) holds a second, independent reading of some of them.
- **(c)** hypothesis.

Which compiler AMD's Windows D3D12 driver (`amdxc64.dll`) uses for DXIL is not public (nothing found). Every statement of the form "the Windows driver does X" is therefore (c), even where LLVM, LLPC and ACO all agree.

## 1. Information-loss map

### 1.1 Register class (scalar: one value per wave; vector: one per lane)

**What the console code carries.** The console compiler already ran its divergence analysis. An SGPR dword, SCC and every SALU/SMEM instruction is uniform by construction; float work on uniform data goes through VGPRs and comes back with `v_readfirstlane_b32`.

**IR: kept.** `Reg::S` / `Reg::Scc` / `Reg::V` name every read, write and phi (`ir.rs:25-30`, `93-108`). `unspill` even gives back scalar class to SGPRs the console compiler parked in VGPR lanes (`ir.rs:249`).

**Structure: kept in part, and one thing changed on purpose.** `Atom::Uniform` (an SCC, the same in every lane) is told from `Atom::Lane` (`structure.rs:44-70`), and a branch over `Atom::Uniform` alone is a uniform branch (`structure.rs:801-811`). But a branch on a wave-wide test of a lane mask (`s_cbranch_execz`, `vccz`, SCC of a mask operation) "becomes a branch on the lane's own bit" (`structure.rs:4-12`). On the console that branch is uniform (the wave goes one way and EXEC masks the lanes); in the translation it is lane-varying. This is the largest single change of class: it is what turns EXEC masking into control flow, and it makes every scalar the region writes a per-lane value at the join.

**Lowering: dropped.** `Lower::vals: HashMap<Value, Val>` with `Val::I32 | Bit | Missing` (`lower.rs:50-55`, `312`): a value's register is not looked at again. Each SALU instruction is one or a few `i32` instructions in the current block (`sop`, `lower.rs:7972`). Class is consulted only here:

- `joined_alike` / `whole_blocks`: whether a descriptor handle gets the non-uniform mark (`lower.rs:9574`, `9527`). Structural (is every predecessor a block all lanes run), not by provenance.
- `lane_uniform`, `scalar_made`, `emit/alike.rs`, `emit/made.rs`: VGPR values every lane holds alike, only for a wave64 program on a host of 32-lane waves (`lower.rs:1135`, `1231`, `3226-3229`). Not used on RDNA 2.
- `heap_first_lane`: pixel programs on AMD read an unmarked heap index with `waveReadLaneFirst` (`shader.rs:729-737`, `lower.rs:2228`).

**What the DXIL tells the driver: nothing about class.** The driver sees per-invocation `i32` SSA and must prove uniformity again. What its analysis can and cannot recover, construct by construct:

| Emitted construct | Where | Uniform to a divergence analysis? |
|---|---|---|
| root constants: `cbufferLoadLegacy` on `b0, space0`, entry block | `lower.rs:4461-4482`, `shader.rs:543` | yes (b): NIR `load_ubo` is uniform iff its operands are; LLVM lists no buffer load as a source of divergence |
| integer constants, arithmetic on uniform values | `sop` | yes (b) |
| `waveReadLaneFirst` (console `v_readfirstlane_b32`, heap indices in AMD pixel programs) | `lower.rs:6913`, `shader.rs:737` | yes (b): `readfirstlane` is `AlwaysUniform` in LLVM. Measured worse when added around loads on RDNA 2 Windows (a: `LARP_UNIFORM_LOADS`, 533k -> 588k) |
| the same in a pixel program: `select(isHelperLane, own, first)` after every first-lane read | `helper_reads_own`, `lower.rs:6897`, called at `11408` | **no** (c): `isHelperLane` is per lane, so the select is divergent and every scalar the console derived from a first-lane read is per-lane again |
| `rawBufferLoad` through root SRVs `t252`/`t253`/`t255` (lists, shifts, strides) at a uniform offset | `heap_slot` `10251`, `shift_at` `10060`, `slot_word` `9969` | value uniform (b), but a raw-buffer load lands in a VGPR unless the compiler picks SMEM: LLPC needs an invariant descriptor and a non-divergent pointer (`LowerBufferOperations.cpp`, `replaceLoadStore`); ACO needs `!def.divergent` and a non-writeable access (`ac_nir_lower_mem_access_bit_sizes.c`, `set_smem_access_flags`). With LLVM, a uniform value held in a VGPR and used across blocks costs a `v_readfirstlane_b32` (`SIFixSGPRCopies.cpp`, `lowerVGPR2SGPRCopies`) |
| `createHandleFromHeap(index, false, nonuniform=false)` | `shader.rs:770` | LLPC wraps a non-constant unmarked index in `readfirstlane` (`DescBuilder.cpp`, `scalarizeIfUniform`) (b) |
| `createHandleFromHeap(..., nonuniform=true)`: title memory (`memory`, `lower.rs:4663`), joined descriptors on AMD (`split_join` `9527`), size queries (`size_view_handle`), per-lane descriptors | | **no**: the mark says each lane may name another view. LLVM then builds a per-lane loop around the access (`readfirstlane`, compare, `s_and_saveexec`) (from memory of `SIInstrInfo`, not re-read: c) |
| a phi at a join behind a per-lane branch | every scalar a skipped region writes | **no** (b): LLVM `GenericUniformityImpl.h` `analyzeControlDivergence` taints the join's phis; the only exemption is a phi whose incomings are all the same value. NIR `visit_if_merge_phi` likewise. A phi of two different constants is divergent |
| a value that leaves a loop lanes exit one by one, and loop-carried values | every scalar loop counter of the console, and the translator's own iteration counters (`lower.rs:3889-3901`, `count_ahead` `15321`) | **no** for what is read after the loop (b): LLVM temporal divergence (`propagateTemporalDivergence`), NIR `visit_loop_exit_phi` |
| thread ids, `waveGetLaneIndex` | inputs | no |

**Console scalar instructions and what they become.** Counted in the code, before the clean-up passes (which fold constants and merge under dominance, section 1.4):

| Console (1 instruction) | Host DXIL | Loads |
|---|---|---|
| `s_load_dwordxN` of a descriptor from a table | nothing at the load. At each use block: `add`, `lshr 5`, `shl 2`, `rawBufferLoad(t252)`, `extractvalue`, `bitcast` (`heap_index` `10207`, `heap_slot` `10251`); for a raw view `lshr 31`, `icmp`, `select`, `shl 4` (`in_heap` `9669`); `UMin` with the heap limit, `createHandleFromHeap`, `annotateHandle` (`shader.rs:742-785`) | 1 per (block, descriptor, kind of view) |
| `s_buffer_load_dword` through a table's constant view | the above, then `select`, `add`, `rawBufferLoad` of the 16-byte row, `extractvalue`, `bitcast` (`table_constants` `9728`, `constants_row` `9773`, `smem` `8669-8703`) | 2 |
| `s_buffer_load_dword` through a table's SRV | handle as above; `UMin`, `shl`, `rawBufferLoad(t253)`, `extractvalue`, `bitcast`, `select` (`shift_at` `10060`, `listed_shift` `10044`); `add` and sometimes `UMax` (`shifted` `10090`); `UMin` on the offset (`shader.rs:495-517`); `rawBufferLoad` (`smem` `8627-8658`) | 3 |
| `s_buffer_load_dword` through a view picked from the heap by an index | `slot_word` (`UMin`, `shl`, `rawBufferLoad(t255)`), then **two** guarded diamonds, one reading it raw and one as a constant buffer, 4 new blocks and 2 phis per dword (`smem` `8570-8626`) | 2 + 1 |
| `s_buffer_load_dword` through a root CBV | `cbufferLoadLegacy` (`smem` `8704-8735`) | 1 |
| `s_load_dword` of title memory by address | `lshr`, `and`, `shl`, `or`, `UMin`, `shl`, `rawBufferLoad(directory)`, 2 `extractvalue`, 2 `bitcast`, `icmp`, `urem`, `add`, `shl`, a conditional store in a block of its own (2 new blocks), `add`, `UMin`, `createHandleFromHeap` **non-uniform**, `annotateHandle`, `and`, `add`, `rawBufferLoad`; all of it again for each further 4 dwords (`memory` `4600`, `memory_smem` `4860`, loop at `4897`) | 2 per 4 dwords |
| SALU (`s_add_u32`, `s_lshl_b32`, ...) | 1 to 3 `i32` ops; SCC is computed too and dropped when dead | 0 |

Why heap handles at all: a table's views are not at fixed host slots. The host writes a list of slots per table per bind (`draw.rs:5012` `stage_lists`), and a table's constant view is "no descriptor of its own" (`emit/mod.rs:26-31`): its list word says where the bytes lie in a raw view of title memory fed to the card (`Constants::InHeap`, `draw.rs:1456-1463`, `1472`), at 16-byte granularity and with no descriptor written per draw.

### 1.2 Liveness, register reuse, phis

- **IR.** `rename` places a phi for every register live into every block with two or more predecessors, then removes trivial phis to a fixpoint (`ir.rs:483-548`, `497-515`, `1609`). Liveness is exact per register dword (`ir.rs:1566`) but path-insensitive: a register the console reuses for unrelated values on two paths, read behind the join only by the lanes of one path, still gets a phi.
- **Lowering.** One DXIL phi per IR phi, EXEC aside (`lower.rs:3939-3951`). Added on top: an `i1` phi per joined lane mask (`pending_masks`, `fill_round` `15504`), an `i32` counter phi per loop header that does not count to a literal (`3889-3901`) with a per-invocation `loop_stuck` global under `LARP_LOOP_EXIT` (`15293`), a phi per value leaving a guarded diamond (`end_guarded` `6398`), a phi per joined descriptor index (`descriptor_phi`).
- **Constants on edges.** An edge that brings a register with no DXIL form brings `i32 0` (`fill_round`, `lower.rs:15504`; the zeros at `15591-15660`). So phis of constants come from the translator as well as from the console's `s_mov_b32 sN, k`.
- **How many.** Per join: the registers live across it whose reaching definitions differ. For a per-lane skip, every SGPR, SCC and VGPR the region writes that is read later. For a loop, every register the body writes that the header needs, plus the counter. I cannot count this on real programs (no game files here). The counters of section 3 (`scalar_joins`, `scalar_joins_split`) report it per program. Measured for `39f0e9aeb156a61c`: 543 phis in 1,744 blocks (a).
- **Critical edges.** Every forward edge from a conditional branch into a join gets an empty block (`edge`, `lower.rs:15370-15385`), "so loops have dedicated exits and preheaders as DXC emits them". A phi's inputs then arrive from empty blocks. LLVM copies an SGPR input of a vector-class phi at the end of its incoming block (`SIFixSGPRCopies.cpp`, `processPHINode`) (b). That is the shape the observer describes for the parked scalars ("`s_mov_b32` and constants just before a branch"): constants and scalars copied into the VGPR of a divergent phi (c for the link, a for the observation).
- **`LARP_JOIN_EDGES`.** `skip_empty_edges` (`bitcode.rs:694`, called at `shader.rs:1175`) drops an empty block with one predecessor unless that predecessor already reaches the target. No instruction moves. The phi copies then belong to the branching block. Measured on an RX 7900 XT: 144 -> 72 and 96 -> 45 VGPRs on two programs (a, docstring `emit/mod.rs:234-241`).

### 1.3 EXEC masking against branches

- The console masks with EXEC for free. The structurisation proves, per vector instruction, that every lane reaching it is in EXEC; what it cannot prove stays as the instruction's guard (`Structured::guards`, `structure.rs:822-826`).
- A guarded VGPR write is `select(guard, new, old)` (`write_placed` `lower.rs:6241`, select at `6249-6252`; floats at `6357`). The old value stays live. A guarded store or load with an effect is a diamond of two new blocks (`begin_guarded` `6388`).
- The guard's boolean is built again in each DXIL block that needs it (`bools` keyed by block, `lower.rs:319`).
- Tallies of `apps/larp/src/translate.rs:805-832`: `guarded` counts the `Some` guards; `opaque` those whose support holds an `Atom::Opaque` (a mask the pass cannot see into, tested by extracting the lane's bit of the register pair); `lane_branches` / `uniform_branches` split the branches by whether the condition is over `Atom::Uniform` alone.
- Code under a branch instead of a select: whenever the console skipped the region with `s_cbranch_execz`/`vccz`. Then the region's instructions need no guard, but its scalars are per-lane at the join (1.1).

### 1.4 Descriptor access and what is made again per block

Console: one `s_load_dwordx8` from table pointer + constant, then the descriptor sits in SGPRs. Host: list fetch, clamp, `createHandleFromHeap`, `annotateHandle`, and for buffers a shift fetch.

- The caches are keyed by the DXIL block: `handles` (`lower.rs:9412`), `constants` (`9737`), `strides` (`9981`), `shifts` (`10022`). The lowering therefore makes the whole chain once per block that uses the descriptor, not at the console's load.
- The clean-up merges under dominance: `REUSE` for pure instructions, `FIXED` for reads of the host's own tables and, in a program with no buffer store, every buffer read (`bitcode/opt.rs:15-38`, `merge` `746`, test at `889-903`). `hoist_loops` moves them to a preheader, but handle creation and constant-buffer loads only from the loop header: speculation "can hold invalid/divergent descriptor indices (triggering OOB heap/descriptor faults on uniform handles)" (`opt.rs:1065-1075`).
- What is left: one chain per descriptor in each of two sibling branches, in each conditional block of a loop, and wherever the first use does not dominate the others. And the merged chain is one long-lived value: the console reloads a descriptor near its uses (2,484 `s_load_dword*` in `39f0e9aeb156a61c`), the translation keeps one handle alive from its first use to its last (451 `s_load_dword*` on the host) (a for the counts, c for the cause).
- `heap_first_lane`: the `waveReadLaneFirst` is a wave operation (`Effect::Lanes`, `opt.rs:223-227`), reused only within a block (`906-916`). So an AMD pixel program has one per distinct index per block.

### 1.5 Access width, grouping, bounds

- Grouping is kept up to the 4 components a `rawBufferLoad` returns: `s_buffer_load_dwordx8/x16` is 2 or 4 loads through an SRV (`lower.rs:8628-8657`), one load per 16-byte row through a constant view (`8669-8686`), one `cbufferLoadLegacy` per row through a root CBV (`8704-8735`). A title-memory load repeats the whole page lookup per group (`4897`).
- Bounds, each a `dx.op.binary` `UMin` (40):
  - every raw or typed buffer access whose offset is not known below 2 GiB (`Shader::op`, `shader.rs:495-517`, with a 5-deep upper-bound walk);
  - every view-heap index against the host heap's null slot, every sampler index against 2,047 (`heap_handle`, `shader.rs:742-758`);
  - every index into the shift and stride tables (`lower.rs:10064`, `9989`), a computed view-heap index against the title's limit (`10282`), the page of a title-memory address (`4612`).
- A wrap check, `UMax` (39) of the offset and the shifted offset, unless the offset is known small (`shifted` `10090`).
- Measured: `s_min_u32`/`v_min_u32` 22 -> 19,360 over the 18 programs (a).

### 1.6 Arithmetic the host lacks (DXIL operations per console instruction)

| Console | Host sequence | Ops |
|---|---|---|
| `v_mul_legacy_f32` | `fmul`, `FAbs`, `FAbs`, `FMin`, `fcmp oeq`, `select` (`legacy_mul` `lower.rs:5425`) | 6 |
| ... one factor a finite non-zero constant | `fmul`, `fcmp`, `select` | 3 |
| ... both factors the same value | `fmul` | 1 |
| ... on RDNA 4 | `fmul`, 2 `fcmp`, `or`, `select` | 5 |
| f32 -> f16 bits, to nearest even (`f16_bits` `5225`) | integer sequence | 23 |
| ... toward zero | integer sequence with one `fmul` and one `fptoui` | 22 |
| ... with native half conversion proven at start-up (`half_convert::native`) | | 1 |
| `v_bfe_u32` with register operands (`bfe` `5297`) | | 8 |
| `v_bfe_i32` | | 15 |
| `v_med3_f32` on AMD (`med3` `5342`) | 2 `FMin`, 2 `FMax` | 4 |
| `v_med3_f32` elsewhere | + `FMin`, 3 NaN tests (9), 2 `or`, `select` | 17 |
| `v_max_f32` / `v_min_f32` (`max_min` `5174`) | 1 when the start-up probe found -0 < +0, else 9 | 1 or 9 |
| `v_mul_hi_u32` (`mul_hi` `5404`) | 2 extensions, `mul i64`, `lshr`, `trunc` | 5 |
| `v_fract_f32` | `Frc`, `fcmp`, `select` | 3 |
| `v_rcp_f32` on AMD | `fdiv 1.0, x` with `arcp` (`lower.rs:10933`) | 1 |
| integer results with clamp (saturating adds) | not translated ("integer output modifiers", `write_i`, `lower.rs:6376`) | - |

`RAPPORT-PERF.md` says about 40 operations for f16; that was before `dev` took upstream PR 833. With constant operands most of `bfe` folds.

Legacy product: about 58,000 of the extra compares and selects (a). Which idiom a compiler folds back to `v_mul_legacy_f32` (b, `research-architectures.md` B3): NIR folds the emitted `min(|a|,|b|) == 0 ? 0 : a*b` and `(b==0?0:a)*(a==0?0:b)`; LLPC only the second; upstream LLVM since 2026-11-25 only `select(x==0 || y==0, +0, x*y)`. The Windows driver: unknown (c). No one form is folded by all three.

### 1.7 Wave size and wave operations

- RDNA 2 runs wave64 natively as two wave32 halves (b, research A3). The console wave size is in the program record (`NativeProgram::wave64`).
- The DXIL declares `WaveSize` only when the code depends on the lane layout (cross-lane reads, masks read as numbers, wave-wide branches) or shares LDS within one wave (`lower.rs` `Lower::new`, `console_lanes`; `shader.rs:1135-1138`). Every other program runs at whatever size the driver picks. "Compute and vertex shaders usually as Wave32, pixel shaders usually as Wave64" (b, AMD via research A3). So a console wave64 compute program normally runs as wave32 on the host, with twice the VGPR budget per wave (1,024 against 512 per SIMD).
- Exact: each lane's results never depend on the wave size unless `WaveSize` is declared. With it declared as the console's, lane n of a compute group is console lane n (`console_lanes`, `lower.rs:387`). Pixel lanes match only within a quad.
- Occupancy (b, research A3): W = min(16, floor(R / align(VGPRs))), R = 1,024 per SIMD in wave32 and 512 in wave64. 64 VGPRs leave 16 wave32 waves, 256 leave 4 (2 in wave64). SGPR count never limits occupancy on GFX10 and later.

### 1.8 Fast-math and `precise`

- The only flag emitted is `arcp` on the `fdiv` of `v_rcp_f32` / `v_rcp_f16`, on AMD hosts (`FMF_ARCP`, `bitcode.rs:165`; `lower.rs:10933`, `12008`). It lets the driver use a reciprocal instruction for `1.0 / x`.
- No other float instruction carries a flag, and no `dx.precise` metadata exists. Under LLVM rules an instruction without flags may not be reassociated, contracted into an FMA, or simplified under no-NaN / no-infinity / no-signed-zero assumptions. That is what exactness needs: `fmad` is emitted where the console had one (`dx.op` 46, `lower.rs:5195`), not left to contraction.
- Consequence (b): NIR's fold of `(b==0?0:a)*(a==0?0:b)` requires the product not to preserve the sign of zero, so it would not apply to code without `nsz`; the `min(|a|,|b|)` rule has no such condition (research B3).
- The legacy guard, `is_nan_f32` and `fract` are written in integer arithmetic or with odd thresholds so that a driver that assumes fast math anyway cannot fold them (`lower.rs:5330`, `5368`).

### 1.9 Ranked root causes

**(i) Instruction inflation**

| # | Cause | Evidence | General fix |
|---|---|---|---|
| 1 | Legacy product guard: 3 to 6 operations for 1, 9.5 % of console instructions | (a) 58,000 compares and selects; removing all guards gives -12.7 % instructions | Emit the idiom the host compiler folds. One hour under RGA tells which (research B3). Exact |
| 2 | Wave-wide branches taken per lane: guards become selects, scalars become per-lane at joins | (a) selects x9.8; (b) the join's phis are divergent for LLVM and NIR | Section 2, form G: keep the console's branch as the wave's where a host wave is a console wave. Not exact on every host; an AMD compiler crash is on record |
| 3 | Descriptor scaffolding per use block: list fetch, clamps, handle, shift | (a) `min` 22 -> 19,360, loads x2; code 1.4 and 1.5 | Make the chain once at the console's load for fixed table places (section 2, form D); drop clamps where a range is proven. Needs measuring: it lengthens live ranges |
| 4 | Scalar loads read as vector loads | (a) 3 -> 42 on RADV, `s_load_dword*` 2,484 -> 451; (b) on ACO and LLPC the gate is the divergence of the address and the read-only mark, not CBV against SRV | Keep address chains uniform: no helper-lane select on a value proven uniform, uniform handles where proven (this branch does it for title memory), then test `cbufferLoadLegacy` against `rawBufferLoad` under RGA |
| 5 | Title-memory scalar loads: page directory, fault diamond and a non-uniform handle per 4 dwords | code 1.1; (c) for the cost in the driver | `LARP_SCALAR_MEMORY` (this branch) for the mark; one page lookup per instruction where the dwords provably share a page |
| 6 | f16, bit-field and median sequences | (a) upstream PR 3656: -1.6 ms with native FP16 | Native operations where the start-up probe proves them (already on `dev`) |

**(ii) Register pressure**

| # | Cause | Evidence | General fix |
|---|---|---|---|
| 1 | Scalar-class values joined behind per-lane branches: divergent phis, each a VGPR, their scalar inputs copied at block ends, their scalar uses read back with `v_readfirstlane_b32` | (a) 2,719 `v_mov_b32 vN, sM`, 25,352 `v_readfirstlane_b32` from 252 VGPRs, 543 phis; (b) `processPHINode`, `lowerVGPR2SGPRCopies`; the link is (c) | Fewer such joins: form G; or, where exact, a wave-uniform select |
| 2 | A second exit (a return) inside loops | (a) 256 -> 144 VGPRs, -1.3 ms (PR 911) | Done: `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES` |
| 3 | One handle or slot value kept alive from first use to last by `REUSE` / `FIXED` / `hoist_loops`, where the console reloads | (a) 2,484 console loads against 451; (c) for the cause | Testable today with no code: `LARP_SHADER_OPT=0x3b` (no `REUSE`), `0x3f` (no `FIXED`) on `39f0e9aeb156a61c` under RGA |
| 4 | `select(guard, new, old)` keeps the old value of every guarded VGPR write alive | code 1.3; (c) | Form G removes the branch but adds selects; the opposite trade |
| 5 | `i1` phis of lane masks, each an SGPR pair in an LLVM-like backend | (c) | none proposed |
| 6 | 256 VGPRs leave 4 wave32 waves per SIMD (2 in wave64) where 64 leave 16 | (b) research A3 | Follows from 1 to 4. Occupancy does not convert to time mechanically; measure with RGP |

## 2. Design: preserving scalar class

**The IR needs no new field.** `Reg` already carries the console class. What is missing is a derived fact per value and a place to keep it. The smallest change is a third analysis result beside `Structured` and `Resources`, handed to the lowering in `Parts`:

```
Classes { uniform: HashSet<Value>, split: Vec<bool>, uniform_branch: Vec<bool> }
```

This branch adds it (`emit/scalar.rs`). Per value that gives three states: *uniform* (proven one number for every invocation), *wave* (scalar class on the console, not proven), *lane* (vector class). Only the first is safe to act on without knowing how the host forms waves. The second is what the console knew and the translation cannot say exactly, because a host wave need not be a console wave.

**Emission forms for uniform data**

| | Form | What public sources say | Exact? |
|---|---|---|---|
| A | Real constant buffer views (`cbufferLoadLegacy`) for table constants | ACO and LLPC already use scalar loads for a read-only raw buffer at a uniform address (b, research B4): no gain there. Windows: unknown (c) | Exact. Cost on the GPU side, below |
| B | Root constants | Uniform to every analysis (b). Already used for user data | Exact. The host root signature has 64 dwords and is nearly full (`lower.rs:4408-4420`) |
| C | Static-index handles (`createHandleFromBinding`) | Index is a constant: nothing to prove | Only root views can have them. A table's slots are chosen by the host per bind |
| D | Make a descriptor's slot chain at the console's load instead of at each use; or in the entry block | LLPC's `LowerReadFirstLane` stops at phis and cross-block operands (b): a chain that stays in one block is what it can lift | Exact for a fixed table place: the address is root constant plus literal, the read is of the host's own list, valid whenever the table is bound. Not for computed places: speculative hoisting faulted (`opt.rs:1065-1075`). Lengthens live ranges (pressure cause 3) |
| E | Phi of constants to `select` | A select on a divergent condition is as divergent as the phi (b). It moves the copies from two block ends into one `v_cndmask` | Exact when both values dominate the join. Not a way to drop "dead" edges: `live_edges` (`lower.rs:15403`) only decides where a *missing* value may be zero; `kept` (`6262`) reads joins it does not mark as read |
| F | Critical edges split or not | Split gives LLVM-like backends a block for phi copies; not split puts them in the branching block. `LARP_JOIN_EDGES` measured better (a) | Exact either way |
| G | The console's wave-wide branch kept as the wave's: branch on `WaveActiveAnyTrue` of the lane's bit, region guarded | `ballot` is `AlwaysUniform` in LLVM; a uniform branch stays a plain branch (`SIAnnotateControlFlow.cpp`) and its joins stay uniform (b) | Exact only where a host wave is a console wave: a wave64 compute program run with `WaveSize(64)`, or wave32 on a host kept at 32. Not pixel programs. `structure_wide` / `widen` exist for other reasons; on AMD the widened form of `c1eee35dbc50a9ef` crashed the compiler (`lower.rs:9531-9536`) (a). Costs a select per vector write in the region |
| H | The non-uniform mark by proof, both ways: off where the index is proven uniform, on where an unmarked index is not | D3D12: an unmarked index must be one value for the wave. `heap_nonuniform_programs` records the fault when it is not (`lower.rs:2254-2270`) (a) | Exact. This branch does the "off" half for title memory. The "on" half made the AMD compiler crash when applied to every index (same docstring); by proof it would touch few |
| I | A first-lane read of a value proven uniform is the value | Removes `waveReadLaneFirst`, and in pixel programs the `isHelperLane` select that makes it divergent (1.1) | Exact (every lane holds the number). Removes the always-uniform anchor too, so the driver must prove the chain itself; `LARP_UNIFORM_LOADS` went the other way and was slower. Measure |

**Form A, D3D12 constraints and the binding code.** A CBV must start on 256 bytes (`D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT`), its size is a multiple of 256, and it holds at most 4,096 rows of 16 bytes: 64 KiB. Console constants need only 16-byte alignment. In `crates/larp-gpu/src/draw.rs`:

- `table_constants` (`1472`) returns `Constants::InHeap(units)` when the title's graphics heap is fed to the card: the list word is an offset in 16-byte units into one raw view of that memory. No copy, no descriptor written per draw. This case cannot be a CBV without copying every view that is off 256 bytes (the diagnostics counter `CONSTANTS_OFF_256` counts them).
- `Constants::At(buffer, offset)` is already on 256 bytes "with the room a constant buffer view of them had" (`5948-5950`); the host makes a raw view there (`raw_at`). Making a CBV instead is one changed call, and the shader would need to know which kind the slot holds (a third guarded path, as the heap-picked case has two today).
- Root CBVs are bound at the title's address when it is on 256 bytes, else copied, and taken as 64 KiB (`root_view`, `1863-1876`; `SetGraphicsRootConstantBufferView`, `2039`). User data is root constants (`SetGraphicsRoot32BitConstants`, `2073`).

Judgement: feasible for the `At` case only, at the price of a per-slot kind test in the shader. It pays only if the Windows compiler treats CBV loads differently from read-only raw loads, which the open compilers do not. Compile both forms of one program with RGA first.

## 3. What this branch implements

**(A) Analysis, `crates/larp-shader/src/emit/scalar.rs`.** `classes(p, st, res, layout)` proves which values are one number for every invocation of a draw or dispatch. Rules (documented in the module; `emit/scalar_tests.rs` has a test per rule but rule 9, though not one per exclusion listed inside rules 2 and 5):

1. Root-parameter dwords in user SGPRs are uniform; no other input.
2. A scalar instruction on uniform reads writes uniform values; not `s_getreg_b32`, special sources, or writes of EXEC.
3. Lane masks are never uniform, and neither is what a vector instruction writes when it takes a plain number as a mask (`v_cndmask_b32`, `v_div_fmas_*`, the carry in of `v_*_co_ci_u32`).
4. A scalar load is uniform when its address registers are and its bytes cannot change: the code's own table; descriptor tables and heaps; a buffer through a descriptor only in a program with no buffer store and no atomic. Title memory by address never: it is read through the host's page directory, which changes while lists run (see the precondition under (B)).
5. A vector instruction is uniform when unguarded, not cross-lane, and its operands are; an accumulator (`v_fmac_f32`, `v_mac_*`, `v_dot*c`) and a partial write also read the destination's old value; EXEC named as a source is data and never uniform. `v_readfirstlane_b32` of a uniform value is uniform.
6. A phi is uniform when its arguments are, no predecessor edge is a back edge, and its block is not split.
7. A branch is uniform when its condition is over SCC values proven uniform and the wave does not take it together. For any other branch, the blocks reachable before its post-dominators and the blocks they lead into are split. Every block is split if some block reaches no end.
8. Behind a branch a stripped form left out, nothing written in the region is uniform and every reachable block is split.
9. With an indirect exit nothing is proven (not unit-tested: I found no synthetic program with one that structures).
10. Nothing a synthetic instruction of the translator's own writes (`emit/sites.rs`, host ray queries) is uniform.

The proof is a fixpoint from below, so every round is sound on its own. It is stronger than the console's class (it does not depend on wave formation) and so proves less.

`larp_shader::emit::scalar_class(container) -> Option<ScalarClass>` returns the counters: scalar values and how many are proven; scalar joins and how many sit where lanes meet (`scalar_joins_split`: the "scalar class lost" figure); scalar loads, how many are proven, how many go through a heap handle; title-memory loads and how many have a proven address; vector values proven uniform; scalar branches and how many are proven; lane branches.

On the synthetic programs (each: root constants, one table descriptor load, a store at the end):

| Program | scalar values / proven | scalar joins / split | scalar loads / proven | memory loads / proven address | branches |
|---|---|---|---|---|---|
| arithmetic on root constants | 7 / 7 | 0 / 0 | 1 / 1 | 0 | none |
| a per-lane skip that writes a scalar read behind it | 12 / 9 | 1 / 1 | 1 / 1 | 0 | 1 lane |
| a scalar counting loop | 10 / 6 | 1 / 0 | 1 / 1 | 0 | 1 scalar, not proven |
| two chained title-memory loads, program stores | 8 / 5 | 0 / 0 | 3 / 1 | 2 / 1 | none |

**(B) `LARP_SCALAR_MEMORY`, default off.** A scalar load of title memory by address (`memory_smem`) whose address and offset registers are all proven uniform is read through a view-heap handle without the non-uniform mark (`one_address`, `lower.rs:4924`; `memory` takes the flag). Nothing else changes: same `dx.op` calls in the same order, same loads.

- **Precondition, not met by the host today: the switch is experimental and must stay off outside driver-code measurements.** The handle's index is `USER_MEMORY_BASE + directory[page(address)]`. A proven address is one number for every invocation, but the index is one number only if the directory entry does not change while the list runs. It does: `larp-gpu` `memory.rs` `fill` writes an entry 0 -> n (and `empty` n -> 0) through the directory's mapping while earlier lists may still be reading it, for instance for a page that faulted in the frame before. Two lanes of one wave can read 0 and n; without the mark that is an index that differs within the wave, which D3D12 leaves undefined, where with the mark each lane reads the view its own entry names (the null view or the copy). The first version of these notes said the host's tables do not change during a draw; that was wrong for this one.
- The guarantee that would make it exact: no directory entry a list reads changes between that list's submission and its end on the card. Either the host writes entries only behind the lists submitted before (a fence, as it orders constants' copies), or every submission reads a directory of its own.
- For the same reason the analysis never calls what a title-memory load *reads* uniform, only its address (rule 4).
- Why this one: among the causes of 1.9 it is the only place where the translator itself tells the driver that a console scalar access is per-lane, and the only one whose exactness reduces to a single stated precondition. Its reach is narrow: programs that walk title memory by address (ray-tracing structure walks and their kind).
- Expected driver effect (c, to be measured): a uniform descriptor fetch and one load instead of a per-lane access loop; fewer `v_readfirstlane_b32` and compares in such programs.
- Registered in `larp_shader::SWITCHES`, in the shader cache's host values (`shader_cache.rs`), and in `docs/environment-variables.md`.

**Tests.** `cargo test -p larp-shader`: 37 before (35 unit, 2 decode), 51 after (49, 2). The 14 new ones: 11 on the rules, and

- the first of two chained loads loses the mark with the switch on, the second (address read from memory the program stores to) keeps it, and the recorded `dx.op` sequence is identical;
- an address from the first lane's thread id, and one joined behind a per-lane skip, keep the mark and give identical bytes on and off;
- with the switch off, four programs' containers have the BLAKE3 digests taken with the lowering of `c974ca8`; with it on, the three without a memory load are the same bytes.

The Windows type-check (`cargo check -p larp --tests --target x86_64-pc-windows-msvc`, stub C compilers) passes with no warning in the files touched.

**Not verified.** Nothing ran on a GPU or through a driver compiler or the DXIL validator (`dxil.dll` is Windows-only; the tests skip it). The Windows-only GPU tests of `larp-shader` and `larp-gpu` did not run. The digests were taken on macOS; they depend on `LARP_LOOP_EXIT` being on by default, which holds on Windows and not under Wine. The analysis was exercised on synthetic compute programs only, never on a title program. Changing non-test code of `larp-shader` changes the shader cache key: every program is translated again on first launch.

**After review (branch `viper/scalar-fixes`).** An adversarial review found four unsound rules, each now fixed with a test built from its counterexample: synthetic instructions were taken for pure vector instructions (their name is `v_nop`, not empty); accumulators' old destinations were not read; a plain number taken as a lane mask by `v_cndmask_b32` was missed because `Structured::masks` holds only masks derived from EXEC or a compare; EXEC named as a source was skipped with the implicit EXEC read. It also found the directory precondition above. The differential harness (`crates/larp-shader/difftest`) has a fixture for the switch (`memory_load`): a scalar load of title memory at a root-constant address stores what the console stores with the mark and without it, and the DXIL interpreter now asserts that every unmarked view-heap index is one value for the lanes that make the handle together. Its directory stands still, so it checks the translation under the precondition, not the precondition.

## 4. Next steps, in order

1. **Measure before building more.** Under RGA (`gfx1031`, steps in `RAPPORT-PERF.md` section 5) on `39f0e9aeb156a61c` and two gather programs: `LARP_SHADER_OPT=0x3b` and `0x3f` against the default (does merging handles cause the SGPR pressure?), `LARP_SCALAR_MEMORY=1`, and the three legacy-product idioms. Have the lab print `scalar_class` beside each: if `scalar_joins_split` tracks the VGPR count, pressure cause 1 is confirmed.
2. **Pixel programs: form I**, behind a switch: a first-lane read of a proven-uniform value without the wave operation and the helper-lane select. It targets the measured 3 -> 42 vector loads and is exact; RADV can count the loads without a Windows card.
3. **Form H, the "on" half, then form D for fixed table places.** Use the proof to find unmarked handles whose index is not proven (the class of bug behind issue 13), and only then move slot chains to the console's load site, measuring VGPRs each time.
