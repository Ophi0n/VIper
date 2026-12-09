# VIper typed IR: design, proof of concept, findings

*Annexe technique en anglais. Résumé en français, avec le statut de chaque constat : [12-ir-typee.md](12-ir-typee.md). Les « information-loss notes » citées ci-dessous ont été fondues dans [03-traducteur.md](03-traducteur.md).*

Working notes for an editor. Base: `dev` at `fd855bb`, branch `viper/vir`. Code: `crates/larp-shader/vir/` (tests only, mounted by one `#[cfg(test)]` line in `src/emit/mod.rs`; the source digest is unchanged, `f751dc70...`).

Nothing here ran on a GPU, through a driver compiler or through the DXIL validator when it was written. Public sources were read as text by research passes on 2026-12-09 and are paraphrased, never copied; places (file, function, section) are theirs of that day. Every claim about hardware is either a cited source or marked open.

**Status after the first measurement campaign** (the owner's RX 6700 XT, driver 32.0.21045.29003, build `bd18db8`; branch `viper/results/2026-12-09-rx6700xt`, folder `results/`). The sections below are kept as written; these are the answers the card has given since, each measured on the owner's card only:

- Section 3.6 and stage 4: the PoC's modules are now written as containers (`VIR_EMIT_DUMP`, `vir::tests::dump_the_emissions`) and ran on the card through `viper-probe run-dxil`. Eligible program: both forms 14/14 cases. The two grouping-dependent programs: per-lane 0/14 and 2/14 (W1 confirmed on hardware), wave-faithful 14/14 each. No register or instruction gain on these small programs (120 against 119 instructions, 8 against 7 VGPRs for the eligible one; `results/04-vir-emit.md`).
- Section 6, wave layout: host waves are the linear console model for one-dimensional groups (64x1, 96x1; 16 of 40 variants); for two-dimensional groups (8x8, 16x16, 8x4) the host lays lanes out in 2x2 blocks. The console's own layout for 2-D groups is unknown, so level 3 is established for 1-D compute groups on this card and driver only.
- N2: probes 4 and 5 compile to `v_min_f32` / `v_max_f32` (RGA listings), but the adapter's answers are neither side's in every row (4 rows the table's, 4 `console.rs`'s, 12 neither, e.g. `0x7f800001, 0xffc12345` gave `0x7f800001`). Not settled; which register holds which input in those listings is the open question.
- L1: probes 3 and 34 compile to `v_mul_f32` and `v_add_f32`: the driver did not fuse `mad`. The translator's `FMad` is therefore unfused on this card; `LARP_FMA_FORM` is the switch that looks for a fused form.
- Legacy idioms (probes 50 to 52): no listing holds `v_mul_legacy_f32`, with RGA's default compiler or the installed `amdxc64.dll`.
- T3 and T7, by an opcode count over the title's 19,045 programs (`results/06-opcodes.md`): VOP2 `0x06` / VOP3 `0x106` 0 occurrences, VOP3 `0x140` 22,823 (0.06%); `v_div_fmas_f32` 0. T3 matters for `0x140` only, T7 not at all in this title.
- The French summary is [12-ir-typee.md](12-ir-typee.md); the current status of every finding is in the project log, [09-journal-des-pistes.md](09-journal-des-pistes.md), 9.4.

## 1. Why

An adversarial review found five unsound rules in `emit/scalar.rs`. Three had one cause: the analysis described instruction semantics a second time and diverged from the lowering (an accumulator's old destination, a number used as a lane mask, EXEC named as data). One rule was true by vacuity. One assumed a memory fact that belongs to the host. The architecture answers each:

1. one description of each instruction, from which every tool derives;
2. classes are types, decided by the use of an operand;
3. implicit operands are written down;
4. memory facts carry a named host precondition;
5. proofs enumerate what they allow;
6. the reference interpreter stays independent of the description, and the description is confronted with public sources and, later, hardware.

## 2. The architecture

### 2.1 Types (`vir/types.rs`)

A value has a class and a shape.

| Class | Meaning | Console home |
|---|---|---|
| `Draw` | one number for every invocation of the draw or dispatch | none: proven |
| `Wave` | one number per console wave | SGPR dword |
| `Lane` | one number per lane | VGPR dword |
| `Mask` | one bit per lane | SGPR pair, VCC, EXEC |
| `Flag` | one bit per wave | SCC |

`Draw < Wave < Lane` on numbers. `Wave` is a console notion: the host groups invocations its own way, so a `Wave` value that is not `Draw` has a host counterpart only where the host wave is the console wave. `Draw` is the one class that is provable from the program and host-independent.

Shapes: a word (32 bits, read as i32, u32 or f32 by the operation), a half (an f16 in the low 16 bits) and a bit. A half cannot be written to a register without `WithLow(old, half)`, which names the half that stays: the partial write of `v_cvt_f16_f32` is visible in its entry.

Conversions are nodes, never implied: `Broadcast` (Wave to Lane), `FirstLane` (Lane to Wave; exact only where the operand is the same in every active lane or the host wave is the console's), `AsMask` (a Wave number read as a mask), `MaskWord` (a mask read as a number), `MaskBit` (the lane's bit, a Lane boolean), `Any` (Mask to Flag), `Ballot` (a Lane boolean of the active lanes as a Mask), `Both` (mask intersection).

### 2.2 The table (`vir/spec.rs`, `vir/table.rs`)

One `Entry` per opcode, by the decoder's own name (a test asserts the decoder knows each). An entry holds: the role of each explicit operand (value, mask, address, descriptor); its writes in commit order, each with a destination, a class and an expression; whether it reads MODE; its provenance. Implicit reads are leaves of the expressions: `Exec`, `Vcc`, `Scc`, `Old` (the destination's previous value), and `Masked(e)`, the vector write under EXEC, which reads EXEC as the write mask and the old destination for the lanes that keep it. Loads name a region kind (descriptor table, code constants, title memory, buffer through a descriptor, group-shared), each with the precondition under which two reads of one address agree; the kind of an `s_load_dword` is a fact of the address (resource tracking), not of the opcode.

The primitives' meaning is stated once in `spec.rs` (rounding, NaN rule, shift counts, saturation, the legacy product, fused multiply-add, minimum and maximum, bit fields).

Coverage: 107 entries, 55 beside the compare family (52: fourteen float and six integer conditions for i32 and u32, each as `v_cmp` and `v_cmpx`). Scalar: `s_mov_b32`, `s_add_u32`, `s_add_i32`, `s_and/or/xor/andn2_b32`, `s_lshl/lshr_b32`, `s_ashr_i32`, `s_cselect_b32`, `s_bfe_u32`, `s_and_saveexec_b32/b64`, `s_load_dword/x2/x4/x8`, `s_buffer_load_dword`. Vector: `v_mov_b32`, `v_add/sub/mul_f32`, `v_mul_legacy_f32`, `v_min/max_f32`, `v_fma_f32`, `v_fmac_f32`, `v_mac_f32`, `v_mac_legacy_f32`, `v_add_nc/sub_nc/mul_lo_u32`, `v_and/or/xor_b32`, `v_min/max_i32/u32`, the three `rev` shifts, `v_bfe_u32/i32`, `v_cndmask_b32`, `v_add_co_ci_u32`, `v_div_fmas_f32`, `v_readfirstlane_b32`, `v_cvt_f16_f32`, `v_cvt_f32_f16`, `v_cvt_f32_i32/u32`, `v_cvt_u32/i32_f32`.

Provenance status of an entry is its strongest citation: 104 verified (a source states the value and the entry says the same), 2 consistent (`s_buffer_load_dword`, `v_mac_f32`: only selection patterns or partial statements), 1 unverified (`v_mac_legacy_f32`). 35 entries have a source that says otherwise (26 of them the `v_cmpx` family, where gem5 models an older generation) and 23 carry an open point. "Verified" is about the value on stated inputs; NaN payloads and MODE are open for every float entry (section 8, T12).

### 2.3 Derived tools

None holds an opcode. Each is a walk over entries.

- `effects.rs`: read and write sets with the reason for each read (operand in its role, old destination as data, old destination kept by inactive lanes, EXEC as write mask, EXEC as data, implicit register).
- `check.rs`: (a) `well_typed` types the entries themselves; (b) `infer` elaborates each instruction (inserting `Broadcast`, `AsMask`, `MaskWord` where the held class is not the used one) and proves `Draw` by enumeration: declared inputs and constants; pure primitives over proven operands; a vector write only where its mask holds every lane that arrives; a load at a proven address from a region whose precondition is declared. A lane's bit of any mask, a mask word, a ballot, `Any`, and anything an instruction writes that no entry describes are never `Draw`.
- `interp.rs`: a console interpreter (one wave of up to 64 lanes, VGPR, SGPR, SCC, memory by callback).
- `lower.rs`: DXIL for the pure expressions into `emit::bitcode::Module`, one mapping per primitive; and two emissions of masked regions and wave loops (section 3).
- `rules.rs`: rewrite rules `lhs => rhs` with facts, checked by evaluating both sides.

### 2.4 Class-directed emission

| Class | Per-lane backend (every host) | Wave-faithful backend (eligible programs, capable hosts) |
|---|---|---|
| `Draw` | one SSA value; root constants as `cbufferLoadLegacy`; handles without the non-uniform mark where the region's precondition holds (form H of the information-loss notes, [03-traducteur.md](03-traducteur.md) 3.4); a first-lane read is the value (form I) | the same |
| `Wave`, not `Draw` | an `i32` of each invocation; a join behind a lane-varying branch is a per-lane phi | an `i32` computed in blocks the whole host wave runs; joins are phis behind uniform branches with uniform inputs; `v_readfirstlane_b32` is `WaveReadLaneFirst` (under a mask: a lane read at the first set bit of the active ballot) |
| `Lane` | an `i32`; a guarded write is a branch or a select | an `i32`; a write in a region is `select(active, new, old)`; a store sits in a per-lane `if` |
| `Mask` | the lane's own `i1`; a number only where `WaveSize` is the console's | the lane's own `i1`; entering a region is `WaveActiveAnyTrue`; a number through `WaveActiveBallot` only where the host wave is the console's |
| `Flag` | an `i1` of each invocation | a uniform `i1` |

If the wave-layout probe succeeds (section 6), a compute program declared with the console's `WaveSize` runs on console waves: `Wave` is then exactly wave-uniform, masks are numbers through the ballot, lane-indexed reads are `WaveReadLaneAt`, and wave-wide branches are kept, with no eligibility condition beyond "compute".

## 3. Target-specialised backends

### 3.1 The two backends

The console code is a wave program: scalar registers hold one value per wave, a masked region is entered by the wave when any lane is active, a wave loop runs until no lane is. Today's lowering re-expresses it per invocation (`structure.rs`: a wave-wide test of a mask becomes a branch on the lane's own bit). Every scalar joined behind such a branch becomes a per-lane phi, which is root cause 1 of register pressure and root cause 2 of instruction inflation in the information-loss notes (now [03-traducteur.md](03-traducteur.md) 3.3).

- **Per-lane backend**: the universal fallback, what `lower.rs` does.
- **Wave-faithful backend**: keeps the console's structure. A masked region is a uniform branch on `WaveActiveAnyTrue(lane's bit)`; scalar-class instructions sit in its body unguarded; lane-class writes are selects on the lane's bit; a wave loop is a uniform loop on "any lane still active" with a per-lane active flag. EXEC and VCC stay masks.

Selection is per program by an eligibility predicate and per host by a capability profile: wave width, whether wave operations can include helper lanes (shader model 6.7), the wave-layout probe's verdict, and a record of compiler faults (the notes record an AMD compiler crash on a widened form of `c1eee35dbc50a9ef`).

### 3.2 The exactness argument, and its limits

Argument: a console program compiled from source that does not look at the wave must give each invocation the same results however invocations are grouped, since its compiler did not know the grouping. Running its wave semantics on host waves of any composition is then exact.

The invariant that carries it: every scalar-class SSA value is equal in all lanes of a host wave. It holds by induction: root constants are; a scalar instruction of uniform operands is; control around scalar instructions is uniform (regions are entered on `WaveActiveAnyTrue`); `WaveReadLaneFirst` is uniform by definition. No scalar instruction runs in a host wave unless one of its lanes is active, and that lane's console wave runs it too: there is no speculation.

Limits, each checked or named:

1. "Compiled from wave-agnostic source" is an assumption, not a fact of the code. Titles do use wave intrinsics. The predicate below does not rely on it.
2. The per-lane backend rests on the same assumption (the `structure.rs` header says so) and gives no diagnostic when it fails. Finding W1 is a program where it fails today.
3. Helper lanes: DXIL wave operations leave them out unless the shader model 6.7 attribute is used; console EXEC includes them. Pixel programs stay per-lane unless the profile has that attribute and quad operations are kept.
4. Wave operations must be evaluated where the whole host wave is together. The emission guarantees it (only uniform branches enclose them); a host that splits a wave mid-program would break it, which the probe's `DIVERGE` variant asks.
5. Loop bounds: the translator's iteration cap counts per lane today; a wave loop counts the longest lane.
6. A scalar load inside a region is made by every lane of the host wave; its address is wave-uniform, so no lane reads an address an active lane does not.

### 3.3 The eligibility predicate

A program is eligible when no information flows from other lanes into what a lane stores. Over the typed IR, sufficient conditions, each a walk over elaborated entries:

- P1. Every instruction has an entry, and no entry is lane-indexed (`v_readlane`, `v_writelane` after `unspill`, DPP, `v_permlane`, `v_mbcnt`, quad operations).
- P2. Every `MaskWord` feeds only an expression that is consumed as `AsMask` or tested for zero (the save, restore, and, or, and-not of masks). A mask word in arithmetic, a count or a find-first is a ballot read as data.
- P3. No `AsMask` of a number that is not made of mask words (a constant lane pattern such as `0x55555555` is lane-index dependent).
- P4. Every `FirstLane(x)` has `x` proven the same in all active lanes: `Draw`, or a `Broadcast` of a wave value, or pure work on such.
- P5. A `Wave` or `Flag` value written under a mask M is read only under masks included in M, until every wave writes the register again. A lane outside M reads what the other lanes of its wave decided.
- P6. No group-shared memory, and no global memory access whose result depends on the order of lanes.
- P7. A compute program; or a pixel program on a host with helper-lane wave operations and no quad dependence.

`lower::grouping_free` implements P5 and the first-lane part of P4 for the PoC's programs from the table's effects; the other conditions cannot be violated in the PoC's program form. `check::infer` already records P2 and P3 sites (`Proof::mask_word`, `Proof::as_mask`).

Where the predicate fails and the host wave is the console wave (probe), the wave-faithful backend is exact anyway, because it is then the console's own computation; the per-lane backend is not.

### 3.4 What the proof of concept shows

`tests.rs`, `a_wave_faithful_emission_is_exact_where_grouping_does_not_matter`. Programs: a masked region and a wave loop over table opcodes, each writing a scalar register. Console side: `difftest/console.rs` (wave32, two waves of 32). Host side: the DXIL interpreter under ten partitions: waves of 64, 32, 16, 7 and 1 lanes, with invocations in order and shuffled. One of the dispatches has few active lanes, so that a console wave with none exists.

| Program | Predicate | Per-lane form | Wave-faithful form |
|---|---|---|---|
| scalars read inside their region only | eligible | exact in all 10 partitions | exact in all 10 partitions |
| scalar read after the masked region | refused: `v_mov_b32` reads `S(16)` | wrong in all 10 | exact only on waves of 32 in order (the console's) |
| scalar read after the wave loop | refused: `v_mov_b32` reads `S(17)` | wrong in all 10 | exact only on waves of 32 in order |

Scalar-class joins on the eligible program: 2 in both forms; uniform by construction 0 of 2 per lane, 2 of 2 wave-faithful. Lane-class joins: 4 in both. Module size: 52 instructions per lane, 60 wave-faithful (the selects, two `waveAnyTrue`, one active-flag phi).

The shipped translation of the two grouping-dependent programs requires no wave size and does not store what the console stores (W1).

### 3.5 What DXIL does not control, and the levers left

Not controllable: register allocation and the class of register a value gets, live-range splitting and spilling, where descriptors are reloaded, instruction selection (whether an idiom folds to `v_mul_legacy_f32`), scheduling, the wave size unless declared.

Indirect levers: uniform control dependence (a phi behind a uniform branch with uniform inputs is uniform to LLVM's and NIR's analyses, per the sources read in the information-loss notes, [03-traducteur.md](03-traducteur.md) 3.2.1); live-range shape (recompute near the use or keep one value alive); load placement; the non-uniform mark; always-uniform anchors (`WaveReadLaneFirst`, ballots); `WaveSize`.

### 3.6 Counter-evidence

Upstream PR 1001 wrapped provably uniform loads in `WaveReadLaneFirst` and measured more instructions on RDNA 2 with AMD's Windows compiler (533k to 588k over 20 programs). It does not test this design: it added one lane read per value around loads that stayed vector loads and left every branch as lane-varying as before. This design adds no operation per value, one `WaveActiveAnyTrue` per region, and changes which branches and joins are uniform. It is still a hypothesis: it costs a select per vector write in a region, and a compiler fault is on record for a related form.

The measurement that would test it: Radeon GPU Analyzer (`gfx1031`) on the two emitted forms of the same synthetic programs, then of real ones: VGPR and SGPR counts, `v_readfirstlane_b32` count, scratch bytes, instruction count. The PoC builds modules; writing them out as containers for RGA is not done.

## 4. What each piece replaces

| Today | Becomes |
|---|---|
| `ir.rs` `effects` (`Inst::reads`, `writes`), `ir::operand_reads` | `effects.rs` over the table, with reasons |
| `sites.rs` `old_reads`, `reads_of`; `made.rs` `partial`, `operands` (name matching on `mac_`, `16`, `_d16`) | `Expr::Old` and `WithLow` in entries |
| `scalar.rs` rules 2 to 5 and 10, `takes_mask`, `names_exec`, `special` | `check::infer`; rules 6 to 9 (joins, split blocks, left-out branches, indirect exits) stay: they are control, not instructions |
| `scalar.rs` rule 4's memory cases | `Region::precondition`, declared by the caller |
| the per-opcode arms of `lower.rs` `valu` and `sop` | one mapping per primitive, and the entry's expression |
| `LARP_LEGACY_MUL_FORM` forms, the constant shortcut, `x * x` | checked rules |
| `difftest/console.rs` | stays, hand-written and independent: its role is to disagree |

## 5. Incremental migration

Each stage ships value and keeps emitted bytes identical until a stage means to change them.

- **Stage 0 (done here).** Table and derived tools as tests. No effect on any translation.
- **Stage 1: a checked mirror.** Extend the table to every opcode `lower.rs` lowers. Tests assert the table's read and write sets equal the IR's on every decoded instance (today: equal on 107 entries at both wave sizes, one documented exception, E1). The fuzzer of `viper/fuzz` draws instructions from the table and holds the derived interpreter against `console.rs` on every program. Bytes: untouched (tests only).
- **Stage 2: `scalar.rs` asks the table.** Move the table into `src` (one deliberate cache-key change). Rules 2 to 5 and 10 become `infer`. Gate: `ScalarClass` counters identical on every corpus program, and `LARP_SCALAR_MEMORY`'s recorded `dx.op` sequences identical.
- **Stage 3: `lower.rs` asks the table**, one family at a time (integer ALU, compares, float, conversions, f16, selects), each gated by byte identity of the emitted containers on the fixtures and the corpus (the digests of `scalar_tests.rs` are the pattern). Where the table's natural sequence differs from today's (bit fields), today's sequence is kept as the primitive's mapping.
- **Stage 4: class-directed emission behind switches**, gated by the fuzzer, the partition tests and RGA: `Draw` forms first (H, I), then the wave-faithful backend for eligible compute programs.
- **Stage 5: the capability profile**, from start-up probes.

First three concrete steps: (1) merge after `viper/fuzz`, share the harness (make `difftest`'s fixtures and hosts visible to `vir` so `vir/harness.rs` goes away) and have the fuzzer cross-check the two interpreters; (2) extend the table to the fixtures' remaining opcodes (MUBUF, branches, `s_load_dwordx16`, the `b64` scalar forms) and to `lower.rs`'s plain VALU list, and settle E1; (3) run the wave-layout probe and semantic probes 3, 31, 35, 36 and 50 to 52 on the RX 6700 XT, and compare the two emitted forms under RGA.

## 6. Oracle independence

Three layers.

**N-version.** `difftest/console.rs` is mounted a second time, untouched. `the_derived_interpreter_and_the_hand_written_one_agree` runs every instance of every entry both know (sources in VGPRs, a scalar source, EXEC as a source, a literal, of which the compares take the first two; with all lanes active and under a mask) on the special-value pairs and random values, and compares the result, VCC, EXEC and SCC in all 64 threads. 87 entries are known to both and agree, with one exception (N1). 20 are known to the derived one only: `s_add_i32`, `s_add_u32`, `s_ashr_i32`, `s_bfe_u32`, `s_buffer_load_dword`, `s_cselect_b32`, `s_lshl_b32`, `s_lshr_b32`, `v_add_co_ci_u32`, `v_cvt_i32_f32`, `v_cvt_u32_f32`, `v_div_fmas_f32`, `v_fma_f32`, `v_fmac_f32`, `v_mac_f32`, `v_mac_legacy_f32`, `v_max_f32`, `v_max_u32`, `v_min_f32`, `v_min_i32`. Known to the hand-written one only (read from its source): the `b64` forms of `s_mov/and/or/xor/andn2`, `s_or_saveexec_*`, `s_load_dwordx16`, the branches, `buffer_load_dword`, `buffer_store_dword`.

Limits: the two share the NaN convention (stated in both, verified in neither) and the default MODE; an error both make is invisible. The comparison goes through stores on wave32 only.

**Documented semantics.** Every entry cites AMD's RDNA 2 ISA guide, LLVM's AMDGPU backend, Mesa's ACO and gem5's GPU model where they speak. AMD's GCN3 guide was not read (the RDNA 2 guide was). gem5's tree no longer has `gcn3`; its Vega model was read. Disagreements are findings (section 8).

**Hardware (designed, not run).** `vir/probes/semantic_probe.hlsl`: 48 variants, each to compile to one named instruction (checked in the RGA listing) and run over the special values; `probes.rs` `expected` gives the table's answers (`VIR_PROBES_DUMP=1`). Reachable from HLSL: the float and integer ALU, shifts, minima and maxima, bit fields (by idiom), `v_cndmask_b32`, five compare conditions, the six conversions, `v_readfirstlane_b32`, `v_fma_f32` and `v_fmac_f32` (if the driver fuses `mad`), `v_add_co_ci_u32` and `v_div_fmas_f32` (inside the driver's own 64-bit add and division sequences: compared by hand), eight scalar operations on constant-buffer values, and three idioms of the legacy product (the listing says whether the driver folds them). Not reachable: `v_mac_f32` (absent from RDNA 2), `v_mac_legacy_f32` (only through an idiom fold), `v_cmpx_*` and `s_and_saveexec_*` (the driver's control flow: read from listings), `s_add_i32`'s overflow flag, the address rule of `s_load_dword`, an out-of-range `s_buffer_load_dword`, and plain copies.

`vir/probes/wave_layout.hlsl` decides the structural question: with `[WaveSize(64)]` on RDNA 2, is lane index `SV_GroupIndex % 64`, are waves consecutive runs of the group, and does a wave reconverge after a divergent branch.

Where probes would live: the verdicts the translator keys on, beside `larp-gpu/src/half_probe.rs` (a compute pipeline run once per device before the shader cache opens, its result set in a process-wide flag as `half_convert::set_native` is); the semantic probes, beside `emit/buffer_tests.rs` (Windows-only tests that run a translation on the adapter and on WARP).

## 7. What the types make inexpressible, and what they do not

Inexpressible (rejected by `well_typed`, or made a visible node by elaboration):

- a number used as a mask without `AsMask`, a mask used as a number without `MaskWord` (counterexamples iii and iv);
- a wave number combined with a lane number without `Broadcast`;
- a half written as a whole dword;
- a vector write that is not under EXEC;
- a read of the old destination that is not named (counterexample ii);
- a proof about an instruction with no entry (counterexample i): nothing is proven, by construction;
- a memory fact without a named precondition (counterexample v).

Still expressible:

- wrong semantics that type (swapped select arms, the wrong primitive): only the oracles catch them. Mutating `v_cndmask_b32`'s arms or the legacy product's rule fails the N-version, rule and probe tests;
- NaN payloads and MODE: outside the model;
- control facts: joins, split blocks, whether a write mask is full. They come from structurisation;
- grouping dependence (P5): a scope discipline on `Wave` values would make it a type error; here it is a separate predicate;
- preconditions are declared, not checked against the host;
- an opcode whose meaning depends on the hardware generation (T3): names are the decoder's;
- anything the driver does with the DXIL.

## 8. Findings

For each: what was seen, and which side is believed wrong.

**Table against the lowering's read and write sets** (`the_table_reads_and_writes_what_the_lowering_does`: every instance of 107 entries, wave32 and wave64, against `ir::Inst::reads`, `sites::reads_of`, `ir::operand_reads`, `ir::Inst::writes`).

- E0. Equal everywhere else, accumulators and partial writes included: `sites::reads_of` reads what the table says is read as a value.
- E1. `s_and_saveexec_b32` in a wave64 program: the IR also reads and writes `exec_hi`; `s_and_saveexec_b64` in a wave32 program: the IR leaves `exec_hi` out. The IR sizes the implicit EXEC by the wave and the explicit destination by the opcode. No compiler mixes them. Neither side is verified; the IR is at least inconsistent with itself.
- E2. 16 entries beside the float compares read MODE. The IR has no register for it; the lowering tracks the f16 rounding mode on the side.

**Derived interpreter against the hand-written one.**

- N1. `s_load_dword*` at an address that is not dword-aligned: the table drops the two low bits, `console.rs` reads the bytes as addressed (`0x00000000` against `0x05000000` at offset 6 of the harness table). AMD's guide (7.2.1, 12.6) and gem5 (`smem.cc`) both drop them: `console.rs` is wrong there. No fixture does it. Not fixed (the file is another branch's); recorded in `INTERPRETER_FINDINGS`.
- N2 (open). `v_min_f32` / `v_max_f32` of two NaNs. Found when the fuzzer's extension of `console.rs` (min/max added there after `lower.rs`) met the table: for a quiet NaN and the signalling NaN 0x7f800001 the table gives 0x7f800001 (the second operand where the first is a NaN), `console.rs` gives 0x7fc00000; with EXEC as a source, 0x7fc00000 against 0xffffffff. The console's answer depends on the IEEE bit of MODE, which neither models. Neither side was changed; recorded in `INTERPRETER_FINDINGS`; a probe on the card settles it (min/max of NaN pairs).

**Table against public sources, and sources against each other.**

- T1. `v_mul_legacy_f32`: gem5 computes a plain IEEE product; AMD, LLVM's folder and ACO give zero. gem5's model is wrong. Only LLVM states the zero's sign (+0).
- T2. `v_mac_f32`: LLVM matches it from an unfused multiply-add, gem5 fuses, ACO says it always flushes denormals, and AMD's guide lists it as removed from RDNA 2. The entry is LLVM's reading with denormals kept; unverified. If the console never emits VOP2 `0x1f`, it does not matter: count it in title code.
- T3. `v_mac_legacy_f32` (VOP2 `0x06`) and `v_mad_legacy_f32` (VOP3 `0x140`): on GFX10.3 both LLVM and ACO decode these opcodes as the fused legacy forms (`v_fmac_legacy_f32`, `v_fma_legacy_f32`). The decoder's names come from Mesa 22.3's GFX10 column, and `lower.rs` rounds the product before the add. If the console is a GFX10.3 part and its code holds these opcodes, the lowering differs in the last bit. Believed wrong: the decoder's names and the lowering, pending evidence (an opcode count over title code, then hardware).
- T4. `v_bfe_i32`: AMD's pseudo-code shows no sign extension; LLVM's folder and gem5 extend. The guide is believed wrong; the lowering and `console.rs` extend.
- T5. `s_bfe_u32`: LLVM's comment gives six offset bits, AMD and gem5 five. The entry takes five.
- T6. `v_add_co_ci_u32`: the carry-out bits of inactive lanes are cleared by AMD's general rule ("VCC is fully written") and by gem5's VOP3 form, kept by gem5's VOP2 form. Open; probe 35.
- T7. `v_div_fmas_f32`: AMD's guide and LLVM's comment both say the fused result is scaled by 2^32 where the lane's VCC bit is set. `lower.rs` scales by 2^64 or 2^-64 by the exponent of source 2. gem5 writes nothing. The lowering differs from both sources that state the value; whether it follows hardware is not recorded. Open; probe 36.
- T8. `v_cvt_f16_f32`: ACO (and LLVM, indirectly) say GFX10 keeps the high 16 bits; gem5's VOP1 form zeroes them (an older generation). AMD's guide is silent. The entry keeps them, as the lowering does.
- T9. `s_buffer_load_dword` out of range: gem5 clamps and reads; AMD says the read is not performed and gives no value for scalar loads. The entry gives zero; unverified.
- T10. `v_cmpx_*`: gem5 writes VCC and EXEC (GCN3); LLVM, ACO and AMD say EXEC only on GFX10. A generation difference.
- T11. `v_cvt_u32_f32`: gem5 saturates large negative values to the maximum; AMD and LLVM say saturation. gem5's model is believed wrong.
- T12. Open for every float entry: the payload and sign of a produced NaN; MODE as the console sets it (rounding, denormal flush, the IEEE bit that makes `v_min/max_f32` quiet a signalling NaN). gem5's `v_mul_f32` models a denormal-flushing mode.
- T13. AMD's guide contradicts itself on the compare condition `U` (its table against the per-opcode entry); LLVM maps it to "unordered".
- T14. ACO's README records that the guides say `s_bfe_*` do not write SCC, and that they do. The IR and the table write it.

**Derived analysis against `scalar.rs`.**

- S0. No disagreement on the five counterexamples nor on the eight harness fixtures, and no gap: where no entry describes an instruction, both prove nothing.
- S1. By design: with the directory precondition declared, the table proves the title-memory load of counterexample (v) and `scalar.rs` never does.
- S2. The PoC proves no join. `scalar.rs` rules 6 to 9 are not replaced.

**Rule checker** (20 values per operand exhaustively, then 20,000 random tuples).

| Rule | Verdict |
|---|---|
| legacy product, form `or` | no counterexample in 20,400 cases |
| form `minabs` | no counterexample in 20,400 cases |
| form `masked` | refuted: `1.0 x -0` gives `-0`, the legacy product `+0` |
| form `fast` (read as the plain product) | refuted: `-0 x +0` gives `-0`, not `+0` |
| by a finite non-zero constant: one compare | no counterexample in 17,917 cases |
| `x * x` as the plain product | no counterexample in 20,020 cases |
| wrong: the constant shortcut without its fact | refuted: `-0 x 1.0` gives `-0` |
| wrong: minimum as compare and select | refuted: `min(-0, +0)` is `-0`, the select gives `+0` |

This is testing, not proof. An SMT-backed checker would decide each rule over all inputs with the float theory, model the target's undefined cases instead of picking a reading, and return a minimal counterexample.

**Seen in the lowering in passing.**

- L1. `v_fma_f32` and `v_fmac_f32` are fused on the console (AMD, LLVM, gem5). `lower.rs` emits `FMad`, which DXIL does not define as fused, and the DXIL interpreter runs it unfused. The derived lowering refuses the primitive instead.
- L2. `s_add_i32`'s SCC (signed overflow) is `Val::Missing` in `lower.rs`: a program that reads it does not translate. Not a wrong value.
- L3. `v_cvt_u32_f32` and `v_cvt_i32_f32` rely on D3D's saturating conversions (the lowering's comment says checked on the RX 6700 XT and WARP); the DXIL interpreter treats out-of-range as undefined, so the harness cannot test them on special values.

**The shipped translation.**

- W1. A scalar register written in a masked region or wave loop and read behind it by lanes outside the mask: the console gives every lane of a wave the wave's value; the translation gives each lane its own, requires no `WaveSize`, and stores differently (asserted in the wave-faithful test). The translator is wrong for such programs. Whether title code holds them is unknown: source without wave intrinsics does not produce them, source with them does. The eligibility predicate finds them.

## 9. Where the architecture as specified was wrong or awkward

- A1. Flags need an extent too: an SCC of `Draw` operands is the same for every invocation, and uniform branches hang on that. The checker keeps `uniform` beside the class. The ideal lattice is kind (number, flag, mask) times extent.
- A2. The conversion list lacked mask-to-number. `s_mov_b32 s20, exec_lo` and `v_mov_b32 v0, exec_lo` need it: `MaskWord`. Mask intersection (`Both`) was added for `saveexec`.
- A3. Mask logic done with scalar instructions (`s_and_b32 exec_lo, exec_lo, vcc_lo`) types as `AsMask(And(MaskWord, MaskWord))`. Sound, but the types do not see an intersection. A mask algebra over elaborated terms (with `AsMask(MaskWord(m)) = m` as a checked rule) is the missing piece; the structurisation does this reasoning today.
- A4. "From the table alone" cannot give whether a write mask holds every arriving lane, nor anything about joins. `infer` takes the first from `Structured::guards` and proves no join.
- A5. A load's region is not an opcode property for `s_load_dword`; the entry says `ByAddress` and the caller supplies the kind.
- A6. `difftest`'s fixtures and hosts are private to it, so `vir/harness.rs` restates them and `console.rs` is mounted twice (its unit test runs twice: one of the 11 new tests).
- A7. The `Draw` proof of a MODE-reading instruction assumes MODE is the same for every invocation.
- A8. One status per entry hides open points; entries carry `open` text and dissenting citations.
- A9. The table is keyed by the decoder's name, which fixes a hardware generation (T3). The key should be generation, encoding and opcode.
- A10. The derived lowering compares stores, not bytes: its sequences differ from `lower.rs`'s (the `or` form of the legacy product, another f16 rounding sequence). Byte identity in stage 3 needs today's sequences as the primitives' mappings.

## 10. Verification, and what is not covered

Run on macOS: `cargo test -p larp-shader`: 83 passed, 1 ignored, plus 2 integration tests (before: 72, 1, 2). The 11 new: ten in `vir/tests.rs` and `console.rs`'s own test through the second mount. The source digest is the same with and without the mount line, and `the_key_is_the_digest_of_the_sources_as_they_are` passes. The Windows type-check of `larp-shader` with tests passes with stub C compilers.

The derived lowering covers the pure slice only: the 21 opcodes of the four straight-line fixtures (`legacy_mul`, `bfe`, `f16`, `alu`) store what the shipped translation and the console store on 17 dispatches each. It refuses `Fma`, float minimum and maximum, float-to-integer conversions, loads and masks as data.

Not covered: any GPU, driver or validator run; wave64 in the N-version comparison; joins and loops in the class proof; pixel programs; SDWA, DPP and operand modifiers (an instruction with one binds to no entry and nothing is proven of it); the 100-odd opcodes `lower.rs` handles beyond the table; containers of the PoC's modules for RGA; AMD's GCN3 guide.
