# CPU submission path: cost structure and redesign study

Technical notes. Branch `viper/cpu-path` (on `dev` at `c974ca8`). All `file:line` are in `crates/larp-gpu/src/` at the tip of that branch and were re-checked by grep after the last commit. Nothing here was run: this machine has no Windows, no card, no title. Every cost figure is either quoted from a comment in the code or from `docs/viper/RAPPORT-PERF.md`, and is marked so. "Not read" means the statement was not verified in the code.

Reference numbers (RAPPORT-PERF.md:12, measured by others): 2.5-3 µs per draw on the title's main thread, 20-27 ms at 8,000-9,000 draws. Frame line: `N fps, X ms/frame (Y ms preparing: copies ...; Z ms on the GPU; ...), D draws/frame` (`host.rs:13490`).

## 0. What the branch already changed

| Item | Commit | Flag | What moved | How to measure on Windows |
|---|---|---|---|---|
| a | `b3d133c` | `LARP_OPT_INPUT_SAME` | `set_vertex_buffers`/`clear_vertex_buffers`/`set_index_buffer` keep `input_vertex`/`input_index` when `store_views` reports no change (`draw.rs:62`, `2557-2579`) | diagnostics build, debug line `vertex and index buffers per frame: draws that recorded them ... draws that found them as recorded` (`draw.rs:1706`), flag on vs `=0` |
| b | `f8faeb2` | none | `pipeline::bound` loads before it swaps (`pipeline.rs:561-575`) | Tracy zone `list: set pipeline` (`list.rs:1971`; fine zones, `LARP_TRACY_FINE=1`) |
| c | `1dc2cde` | `LARP_OPT_DRAW_TALLY` | `DRAWN` and `CONSTANTS_IN_PLACE` counted per list (`Tally`, `draw.rs:1639`), added at 256 draws, at the title's `Close` (`list.rs:899`) and at reset | `draws/frame` of the frame line must be equal on vs `=0`; Tracy `list: draw` zone time |
| d | `bff8556` | `LARP_OPT_PIPELINE_KEEP` | one `deferred` lock per pipeline change (`HostList::bound_pipeline`, `host.rs:11153`), the name looked up only at the list's first bind of the pipeline | Tracy `draw: bind (pipeline, roots, tables)` (`draw.rs:3114`) |
| e | `59660b6` | `LARP_OPT_CARD_CLOCK` | `card_sent` and `order` return early unless `CARD_CLOCK_RUNS` (`host.rs:1410`, `7655`, `9026`); decided at the frame line (`card_clock_read`, `host.rs:7681`) | Tracy `host call` zones inside `submit: execute and signal`; threads `larp-card-clock-*` absent in a release run with F9 hidden |
| f | `3440447` | none | `Memo::find` returns `Option<&Arc<Shadow>>` (`draw.rs:626`); clones left at `input_copies` (re-record only), the view-bias closure (`draw.rs:3261`) and indirect arguments (`draw.rs:6587`, `6592`) | `cargo test -p larp-gpu --release benchmark_shared_writes -- --ignored --nocapture` (primitives only), then `ms preparing` and FPS in a CPU-bound scene |

Release builds log at `info` at most (`crates/larp-core/src/logging.rs:49-53`), so by default the card clock's only reader is the F9 panel.

## 1. Current cost structure

### 1.1 One draw, nothing changed since the previous draw

Chain: `list.rs:2259` `draw` / `2312` `draw_indexed` -> `count_draw` (`list.rs:2328`) -> `with_state` (`list.rs:147`, locks `list.state`) -> `State::draw` (`draw.rs:6277`) / `draw_indexed` (`6457`) -> `masked_out` (`2432`) -> `hudless::wanted` (`6290`, `6477`) -> `prepare_for` (`2928`) -> `host_pipeline` (`pipeline.rs:585`) -> `quad_pipeline` (`draw.rs:2454`) -> `bind` (`3113`) -> `input_buffers` (`2968`) -> `targets_used` (`3048`) -> host draw (`6323` / `6497`) -> `drew` (`2302`) -> `queried` (`6345`).

Host D3D12 calls on the host list:

| Call | When | Check |
|---|---|---|
| `DrawInstanced` / `DrawIndexedInstanced` | every draw | none |
| `SetDescriptorHeaps` | heaps changed | `host_heaps != heaps` (`draw.rs:3131`, call `3146`) |
| `Set{Graphics,Compute}RootSignature` | root changed | `host_roots[compute] != root` (`3151`) |
| `SetPipelineState` | host PSO changed | `host_pipeline != p.pso` (`3165`, call `3167`) |
| root constants, root CBV/SRV/UAV, root tables | value changed | `Sent` (`draw.rs:2057`): `Sent::set` (`2089`) compares `(kind, value)`, `Sent::constants` (`2122`) compares the words |
| `IASetVertexBuffers` / `IASetIndexBuffer` | key moved | `InputKey` = (refresh key, `stage::seq()`, frame, slots) (`draw.rs:527`, `2971-2976`; calls `3016`, `3037`) |

So a repeat draw sends one host call. What it still does on the CPU:

- Locks `list.state` (per list, uncontended; the submitting thread takes it too: `list.rs:169`).
- Runs the whole stage loop of `bind` (`draw.rs:3178` on): rebuilds the stage's user-data words into `scratch.values` (`3253-3279`) before `Sent::constants` finds them equal; for each root view calls `root_view` (`1929`) -> `Memo::find` -> `Shadow::refresh` (`shadow.rs:1829`) -> `HostList::defer_refresh` (`host.rs:11351`), which takes the per-list `deferred` mutex (`host.rs:11172`) and hashes into `refreshed`. One `deferred` lock per root CBV/SRV/UAV per draw. A copy whose card buffer is the layer's goes through `hold_copy` (`host.rs:11814`), lock-free while the `held_lately` word matches.
- `stage_lists` (`draw.rs:5099`) per stage that reads its tables through lists: `live.begin()` (`5123`), `seen.begin`, loads of `stage::moved()` and the three "emptied" counts, then `stand` (`5386`) per table, which returns with no lock when the built list stands and owes nothing (`5403-5408`, `5601`).
- A root CBV whose host address is not on 256 bytes and is not the layer's takes scratch memory and a `defer_fill` at every draw (`draw.rs:1954-1956`, `host.rs:11322`).

Shared writes left per draw in a release build: none in the pure repeat. `Shadow::used_again` stores at most every tenth of a second (`shadow.rs:1789`, `host.rs:635-640`). `root_uav` still clones an `Arc<Shadow>` on its cache hit (`draw.rs:3471`), and the view-bias dword does (`3261`).

Thread-locals read per bind: `STORES` (`draw.rs:80`), `CAST_USE` cleared at every bind (`3126`), `tablefill::NOTE` at `set_table` (`tablefill.rs:61`).

Costs the code itself states: heap allocation was 6% of the recording threads' samples before `Scratch` (`draw.rs:778`); `Instant::now` was 4% of them (`host.rs:600`).

### 1.2 A draw after a change

- Pipeline: `SetPipelineState`, then `bound_pipeline` (one `deferred` lock; first bind of that pipeline on the list also takes `pipelines` and copies the name, `host.rs:11153-11169`). A new root signature calls `Sent::begin` (`draw.rs:2064`): every root argument is sent again.
- Table bound again (`set_table`, `draw.rs:2521`): `stand` rebuilds the list's words. Per entry `list_entry` (`5848`) -> `staged_record` (`descriptor.rs:1588`) -> `stage::take` (`descriptor/stage.rs:1358`). Fast path: atomic loads. Slow path: the entry's `kept` mutex or a shard mutex (`stage.rs:1482`, `1555`, `1666`), and the thread-local `MINE` for placed views (`stage.rs:1922`). `readable` (`draw.rs:7032`) asks the refresh (the `deferred` lock) and for textures `HostList::uses` (`host.rs:10695`: `deferred`, then `named`). The table's 32-byte records are read from title memory at this point, at the draw, not at the bind call (`draw.rs:5468`).
- Sampler tables: `sampler_tables` (`draw.rs:5029`); lock-free when `sampler_stands` (`descriptor/host.rs:1710`), else a striped `made_locks` mutex shared by all threads (`descriptor/host.rs:1782`).
- Targets re-noted when the list's uses moved: per target `crate::list::uses` -> per-texture `made` mutex and an `Arc` clone (`resource.rs:1537`, `1609`).

### 1.3 Title calls that are not draws

All go through `with_state` (one `list.state` lock each) except the barrier.

| Title call | Host call at the call | Notes |
|---|---|---|
| root table (`list.rs:2103`) | none | reads thread-local `tablefill::NOTE` |
| root constants, root views | none | `set_constants` copies the words (`draw.rs:2542`) |
| vertex / index buffers (`list.rs:2198`) | none | `store_views` |
| pipeline (`list.rs:1970`) | none | |
| render targets (`list.rs:2215`) | `OMSetRenderTargets` (`draw.rs:2653`) plus one `CreateRenderTargetView` per target (`host.rs:10434`) and one `CreateDepthStencilView` (`host.rs:10451`), every call | per target `host_resource` takes the texture's mutex |
| topology (`list.rs:2066`) | `IASetPrimitiveTopology` every call (`draw.rs:2364`) | no compare |
| viewports, scissors, blend factor, stencil ref, depth bounds | host call every call (`draw.rs:7375`, `7380`, `7385`, `7392`, `7404`) | depth bounds also casts to `ID3D12GraphicsCommandList1` every call (`draw.rs:7401`) |
| barrier (`list.rs:1014`) | `ResourceBarrier` at once (`list.rs:1048`) | collects into a `Vec` per call |

### 1.4 One title submission

Steady state is late mode: `late()` is true unless `LARP_GPU_TIMING` is set (`host.rs:4015`). The title's `ExecuteCommandLists` (`queue.rs:685`) -> `submit_cut` (`queue.rs:231`) -> `execute_late` (`host.rs:9370`) -> `Host::submit` (`host.rs:9538`), on the title's calling thread, under the submission lock `Host::submitted` (`host.rs:9561`), which serialises every submitting thread. The title does not wait for the card; landing is on the `larp-relay` thread (`relay_worker`, `host.rs:5947`).

Order inside `submit`: plan (`plan_card_order`, `5117`) -> blocked check (`late_blocked`, `5571`) -> sweep -> queue waits for the title's order (`order`, `9010`) -> one write-watch query -> per list: `run_deferred` (`11917`, the refreshes, fills and copies from title memory), `sync_list` (`6752`), prelude -> copy-back list -> sends ahead -> `sends_signal` (`9175`) -> cross-queue waits -> `behind_copies` (`7213`) -> `send_groups` (`9098`) -> `card_sent` (`7654`).

Host queue calls that one submission can issue:

| Site | Queue | Runs when | Followed by |
|---|---|---|---|
| `copy_send_refs` `host.rs:7155` (one list, batching on) or `7186` (one per run) | copy | there are copies (pieces, taken buffers, buffer objects, fed heap) | no signal; `COPIES_UNSIGNALLED` |
| `behind_copies` `7217` | copy | copies were sent | `Signal` on the copy fence, then `Wait` on the target queue (`7236`) |
| `object_send` `7632` | graphics | uploads into title texture objects | none |
| `mips_send` `7539`, `texture_drain` `7392` | graphics | mip or texture uploads pending | none |
| small send `6909` / `6987` | graphics | readback-class owned sends | none |
| `card_before` `8077`, `8115` | graphics | card copies dirty; copies between card copies planned | none |
| `sends_signal` `9175` -> `signal` `9055` | graphics | late mode and any send above went to graphics | (is a `Signal`) |
| `send_groups` `9110` | own | once per group closed by a bottom-of-pipe write, once more for the compare list | `Signal` `9111` |
| `send_lists` `9075` | own | always (the last group) | `Signal` `9087` |
| `card_sent` `7665` | each | only while the card clock runs | (is a `Signal`) |

Count, estimated from the table (no measured count exists in the code): 3-5 `ExecuteCommandLists` (copy queue 1, sends ahead 0-3, lists 1-2 plus one per bottom-of-pipe group) and 4-5 `Signal` with the clock standing. The clock added one `Signal` per send site (`card_sent` is called at `6918`, `6996`, `7405`, `7562`, `7642`, `8086`, `8124`, `9971`), which is where the "6-8 `Signal`" of RAPPORT-PERF.md:50 came from. With item e those are gone in a release run with the panel hidden.

Existing counters: debug line `the copy queue per frame: ... lists, ... fence signals` (`host.rs:567`); diagnostics line `groups the submissions were sent in beyond one each (an ExecuteCommandLists and a fence signal each)` (`queues.rs:355`); `LARP_CARD_TIMES` line `the time submissions stood sent and not begun` (`cardzones.rs:930`) and the `between lists` label (`cardzones.rs:703`). Tracy: `submit: steps (copies, refreshes, fills)`, `submit: execute and signal`, `wait: the submission lock`, `host call` (`submitzones.rs:98-123`, `178-191`).

`ms preparing` of the frame line is `SUBMISSION_US[0]` (`host.rs:1352`): lock taken to lists sent. It is spent under the submission lock.

## 2. Deferred recording

### 2.1 What upstream tried

Not read here: larpcity/larp pull requests 2766, 2837 and 3863 are not in this repository (no mention of 2766 or 3863 anywhere; 2837 only as a figure in RAPPORT-PERF.md:13, 49-59 FPS on 9800X3D + 7900 XTX at 720p). What is known is the brief's summary: gains where the CPU limits, worse pacing, crashes. The constraints below are from this code and are candidates for the crashes, not a diagnosis of them.

The current design is stated as "decision 0007": "Each list records onto a host command list as its methods are called" (`list.rs:9`, also `116`, `2049`, `queue.rs:683`). No decision document exists in the repository.

### 2.2 What the translation reads at the title's call

Already read at submission, so unaffected by a later translation: buffer bytes (`defer_refresh` `host.rs:11351`, `defer_fill` `11322`, `defer_copy` `11183`; the `Step` enum `3670`), vertex and index bytes, indirect arguments, rectangle expansion's vertices (`draw.rs:6368` on), upload blocks.

Read at the call, and what a later reader would find instead:

| Fact | Where read | Later it is |
|---|---|---|
| The thread's last table fill | `tablefill::NOTE`, thread-local (`tablefill.rs:61`), taken by `noted` at `set_table` (`draw.rs:2528`) | gone: another thread, or overwritten by the next fill. A table with no description drops the draw |
| The root view's size from the engine's setter | `rootsize::SET`, thread-local (`rootsize.rs:85`), read at the bind (`rootsize.rs:180`) | gone |
| Table records (32 bytes an entry) | raw from title memory at the draw (`draw.rs:5468`) | whatever the title wrote since. Transient tables: "Nothing writes the table after the fill" (`tablefill.rs:8`), but when the title reuses the page is not stated for descriptor pages (the stated rule, `fillclose.rs:12`, is for the memory transient pool) |
| The view a record names | `stage::take` (`stage.rs:1358`) under the list's `Live` | may answer no more: a freed slot "reads as no view from then" (`slotfree.rs:35`), a released resource moves the generation |
| Which host copy answers an address | `shadow::find` through `Memo` (`draw.rs:626`), stamped with `stage::seq()` and the frame | another copy after any change; `shadow.gpu(address)` is baked into the host list |
| Root constants, viewports, scissors, vertex views | copied at the call (`draw.rs:2542`, `2683`, `2557`) | fine if the recorder copies them, as it must |
| Whether the host pipeline is made | `host_pipeline` (`pipeline.rs:585`) at the draw; none drops the draw (`DROPPED`, `draw.rs:1904`) | made later: fewer drops, but which draws drop becomes timing-dependent |
| Where a list is cut | `write_value` consults the global `WAITED` set at the call (`list.rs:488`, `529`) | a different cut |
| An open write lock on a buffer object | `owned_use` checks `lock_open()` "now" (`shadow.rs:1870`) | a different answer |

What `Live` gives (`stage.rs:40-58`): "what a live list found stands until it ends". It protects what was found, not what will be looked up: once a view is retired its entry answers no more, and a list made live later sees that at its first look. A replay that resolves after the title's call can therefore find `Gone` where the immediate translation found the view.

Placed views are per thread and per frame: a record without a carried slot "is made by the thread that binds it, in its set, and found again by that thread in that frame only" (`stage.rs:104-110`). A worker makes them again in its own set: correct, more makes.

Ordering with the submitting thread: `Host::submit` reads every list's deferred steps while planning (`plan_card_order`, `late_blocked`) before anything is sent. Every host list of the submission must be fully translated and closed before `submit` starts. Table constant fills from the transient pool are done at `HostList::close` on the recording thread (`host.rs:10546`, `fillclose.rs:1-16`), on the premise that the title finished writing before `Close`.

Allocators: one set per thread per frame, thread-local `TAKEN` (`allocators.rs:148`), `open_with` keyed on the presented frame (`154`). `HostList::open_side` opens on the calling thread (`host.rs:10619`). Host target views are a per-thread heap valid "until it is recorded or this thread makes another view at that slot" (`host.rs:10401`): the view must be made and recorded by the same thread.

Layer work inside a title list (`with_recording`, `list.rs:216`; `after_foreign`, `draw.rs:2739`) is recorded in order with the title's calls and would have to become entries of the same command buffer.

### 2.3 A version that can be correct

Two layers, split where the table above says:

1. Capture, on the title's thread at each call. Copies what perishes: the call's arguments, the thread-local notes (`NOTE`, `SET`, already taken at the bind today), root constants, and for each table bound at a draw either its records (32 bytes an entry) or the resolved staged slots. The list goes `Live` at its first captured table so that what capture resolves stands (`Live::begin` takes `ORDER` once per list, `stage.rs:540`).
2. Translation, per list, started when the title calls `Close` (`list.rs:894`): the whole of `bind`, `input_buffers`, host calls and deferred steps. Joined before `submit` plans: `submit_cut` waits for, or runs inline, the translation of every list it was given.

Translating per list at `Close` rather than per call keeps the host list's single-writer rule and the per-thread allocator and target-view rules with no change: one worker opens, records and closes one host list.

Decision the design turns on: whether descriptor resolution can move to the translation. The console reads descriptor memory when the card runs the draw, so a title must keep a bound table and what it names alive until then, and a translation that runs before the submission reads the same records. But the layer ends views earlier than the console's memory does (`slotfree`, generation moves). This is checkable before building anything: in a diagnostics build, at the title's `Close`, resolve again every table entry the list's draws built and compare with the words built at the draw (the pattern of `resolved_check`, `draw.rs:711`, and `repeat_checked`). A count that stays 0 over a session means resolution can be deferred and capture stays a few stores per call; a non-zero count names the records that need capture-time resolution, and then most of `stand` stays on the title's thread and the gain shrinks to host-call emission and step bookkeeping.

Invariants to preserve: (i) every host list closed and its steps complete before `plan_card_order`; (ii) a list's translation sees the title's calls in order, including layer passes and cuts; (iii) no lookup of a view after its list's `Live` ended; (iv) one thread per host list between open and close; (v) draws dropped for a pipeline not made are still told to occlusion queries (`queried`, `draw.rs:6345`).

Risks: use of ended views (device removal or wrong picture); pacing, because the join at the submission turns spread-out recording cost into a burst on workers that compete with the title's own recording threads (comments speak of 8); pipeline compiles start later; cuts move. Rated high.

Staged path, each step with an A/B flag: (0) the divergence counter above; (1) capture plus translation at `Close` on the same thread, no concurrency, which isolates capture/replay equivalence; (2) the worker pool.

Measure: frame line `ms/frame` and `ms preparing`; Tracy per-thread time of `list: draw` and `draw: bind (pipeline, roots, tables)` on the thread named `title: records lists` (`list.rs:906`), against the new workers; frame-time graph of the F9 panel for pacing (1% and 0.1% lows).

### 2.4 Without changing when translation runs

The per-draw residue of 1.1 can be cut in place:

- Root-view refresh asks. A list's `Memo` already knows the copy; a small per-state set of (copy, address, length) asked under the current `refresh_key` (`host.rs:11794`) would skip the `deferred` lock on a repeat, as `Seen` does for table entries. Invariant: the set is emptied when `refresh_key` moves (a title copy empties `refreshed`, `host.rs:11183-11190`) and at `tables_done`. Risk: a missed refresh shows stale constants; low if keyed exactly as `InputKey` is.
- Stage loop skip. If no root argument of the stage was set since the last bind (a dirty bit raised by `set_table`, `set_view`, `set_constants`, `set_heaps`, `set_pipeline`) and the counts `stand` checks are unchanged, the stage's work is a repeat by construction. Unknown how often a title draws twice with no root change; count it first (diagnostics: draws whose `bind` sent no host call).
- Misaligned root CBV: one scratch fill per (address, length) and refresh key instead of one per draw. Invariant: fills run at submission in step order, so two fills of the same range with no title copy between them read the same bytes.

Risk medium, no ordering change. Measure: Tracy `draw: bind (pipeline, roots, tables)`.

## 3. Batching host submissions

Why each separation exists, from the comments at the sites:

| Separation | Reason | Required |
|---|---|---|
| copy queue vs lists | another queue; ordered by `Signal` then `Wait` (`host.rs:7204-7240`) | yes |
| compare list in a call of its own | "Promoted to COPY_DEST by an earlier list of the same call, a buffer it reads as a root SRV is in an invalid state (debug layer id 538), which removes the device on RDNA 2" (`host.rs:9922-9925`) | yes |
| groups at bottom-of-pipe writes | "the fence is signalled behind it, and the write counts from there, not from the end of the flight" (`host.rs:9813-9815`, `9090-9097`) | yes, for the title's value waits |
| `sends_signal` | "the value is what every compute queue submission from here on goes behind" (`host.rs:9170-9174`) | yes while compute flights exist |
| `card_before`: sync list, then card copies | the copies rely on buffers starting in the common state in a list of their own; both under `QUEUE_ORDER` (`host.rs:4035`) | partly |
| `object_send`, `mips_send`, `texture_drain`, readback send: one call each | only "ahead of the lists" is stated | no |
| card clock `Signal`s | diagnostics | no; off by default since item e |

Proposals:

- M1. The sends ahead as one call. Collect the lists of `object_send`, `mips_send`, `texture_drain` and the small send and issue one `ExecuteCommandLists` before `sends_signal`, instead of up to four. Invariant: same queue, same relative order, still ahead of the title's lists and still closed by the one signal compute waits on. Risk: within one call a later list sees what earlier lists of the call promoted (the 538 hazard); the readback send copies into its buffers with no transition recorded (`host.rs:6977-6983`), so it leans on promotion from the common state and should stay alone unless it gets explicit barriers. Medium-low. Measure: the diagnostics `host queues per frame` line (`queues.rs:396`), and `between lists` time with `LARP_CARD_TIMES` (`cardzones.rs:703`).
- M2. Skip `sends_signal` when the compute queue has nothing to order behind it. Not established: needs a reading of `compute_lists` (`host.rs:9302`) to say when the value is unused. Open.
- M3. Not proposed: merging the compare list, the bottom-of-pipe groups or the copy queue. Each has a stated reason.

Expected effect is on the card's queue (fewer boundaries), not on `ms preparing`, which is dominated by the steps before the sends (not measured here; Tracy `submit: steps (copies, refreshes, fills)` against `submit: execute and signal` settles it).

Not studied: running `run_deferred` of several lists in parallel under the submission lock. It is the likely bulk of `ms preparing` and has no line in this note beyond its zone name.

## 4. State de-duplication still missing

| State | Today | Proposal | Invariant |
|---|---|---|---|
| Topology | `IASetPrimitiveTopology` at every call (`draw.rs:2350-2365`) | skip when the host value equals the last sent | `set_again` (`draw.rs:2745`) sends it again whenever the host list lost state |
| Viewports, scissors, blend factor, stencil ref, depth bounds | sent at every call | compare with the stored value | same |
| Render targets | `set_targets` (`draw.rs:2582`) always runs `targets_viewed` (`2609`): a `CreateRenderTargetView` per target, a `CreateDepthStencilView`, `OMSetRenderTargets`, and `targets_noted = None`, which makes the next draw note every target again | skip when the snapshot records (`target_views`, `depth_view`) and each target's host texture are the ones last set on this host list | the records are compared, not the handles: the title may rewrite a descriptor at the same handle (`draw.rs:410-415`). `set_again` and a new host list set them again |
| Depth bounds cast | `cast::<ID3D12GraphicsCommandList1>()` per call (`draw.rs:7401`) | keep the interface on `HostList`, as `list7` is (`host.rs:2264`) | same object |
| Mesh dispatch cast | `cast::<ID3D12GraphicsCommandList6>()` per mesh draw (`draw.rs:4932`) | same | same object |

The paths that leave the host list without the title's state all end in `set_again`: `replay` after a cut (`draw.rs:2726`), `after_foreign` (`2739`), and `bind` when `pass_state_left()` (`3117-3119`). A compare against "last sent" is correct exactly as long as that stays true; a layer pass that changes fixed-function state on a title list without raising the pass flag would break it. Risk low for topology and the two casts, low-medium for targets (the host texture of a title texture can be made anew). Measure: count the calls first (Tracy fine zone `list: targets`, `list.rs:2222`; the setters without a zone need a counter; `TARGETS_NOTED` / `TARGETS_SKIPPED` exist in diagnostics, `draw.rs:3056`), then Tracy `list:` zones per frame.

Already de-duplicated: heaps, root signature, pipeline, root arguments (`Sent`), vertex and index buffers.

## 5. Modern D3D12 not used, or used in part

- GPU upload heaps. Used where `GPUUploadHeapSupported` (`host.rs:14344`): list scratch chunks (`host.rs:3100`), windows over loose title memory (`shadow.rs:403`), descriptor stride tables (`descriptor/host.rs:522`), the title-memory page directory (`memory.rs:241`). Not used: mirrored title buffers, which are CPU-readable shared buffers (`shadow.rs:4638`), and the staging arenas (`staging.rs:191`, upload heap plus a copy on the copy queue) that feed the fed heap and buffer objects. Moving the fed heap's writes to a GPU upload buffer would remove a copy-queue list, signal and wait per submission, but the copy queue is also what orders those bytes against flights (`host.rs:6776-6778`); whether direct writes keep that order was not established. Open, risk high. Measure: debug line `the copy queue per frame` (`host.rs:567`).
- Enhanced barriers: required at start (`host.rs:2230-2250`), used for textures (`barriers.rs:1054`). Legacy `ResourceBarrier` remains for the title's non-texture barriers (`list.rs:1048`) and the layer's own textures. Nothing to gain on the CPU.
- `ID3D12GraphicsCommandList8/9/10`: not used. 8 adds front/back stencil refs, 9 adds dynamic depth bias and strip-cut value, 10 adds work graphs (`SetProgram`, `DispatchGraph`). None removes work from a draw. Dynamic depth bias could fold host pipelines that differ only by bias; that is pipeline count, not submission cost. Not proposed.
- Direct heap indexing: every host root signature already sets `CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED` and `SAMPLER_HEAP_DIRECTLY_INDEXED` (`pipeline/host.rs:1270-1271`).
- `CreateCommandList1` is used (`allocators.rs:246`); allocators are per thread and frame, reset at most once a frame.
- Bundles: not applicable. A bundle cannot change render targets, viewports, scissors or descriptor heaps, nor hold barriers, copies or clears, and inherits the caller's heaps. The title records every list anew each frame, so there is nothing recorded once to replay; each draw's cost here is resolving what it reads (tables, host copies, refresh asks tied to the executing list's `deferred`), which a bundle does not skip. The host driver's own recording cost is the one thing bundles save, and one `Draw*` per repeat draw is already the floor.
- `ExecuteIndirect` with a count is used for the title's own indirect executions (`draw.rs:6720`). Folding the title's separate draws into multi-draw would need them to share pipeline and root arguments; not the case per 1.1.

## 6. Ranking

1. Section 2.4 (cut what `bind` repeats at every draw). Same ordering, flags per piece, medium risk. Largest per-draw saving that does not move work between threads.
2. Section 2.3 (translation at `Close` on workers), after the divergence counter says whether resolution can move. The only proposal that takes cost off the title's own threads; high risk (ended views, pacing).
3. Section 4 plus M1 (state compares, cached casts, one call for the sends ahead). Small, independent, low to medium-low risk.
