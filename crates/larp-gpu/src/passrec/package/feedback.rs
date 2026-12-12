use std::collections::{BTreeSet, HashMap};

use larp_shader::emit::{
    self, DESCRIPTOR_FEEDBACK_BYTES, DESCRIPTOR_FEEDBACK_SLOTS, ROOT_CBV_SPACE,
    SLOT_DESCRIPTOR_FEEDBACK,
};
use viper_capture::RootLayout;

use super::*;

#[cfg(test)]
mod tests;

const BYTES: u64 = DESCRIPTOR_FEEDBACK_BYTES as u64;
const MAX_SLOTS: usize = 256;
const MAX_PASSES: u8 = 8;
const MIN_FRAMES: u64 = 30;
pub(super) const PREPARING: &str = "descriptor feedback pipeline is preparing";
const CACHE_CAPACITY: usize = 32;

pub(super) fn transient_bytes() -> u64 {
    3 * BYTES
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    program: String,
    heap: u64,
}

#[derive(Default)]
struct Target {
    slots: Option<BTreeSet<u32>>,
    passes: u8,
    next_frame: u64,
}

#[derive(Default)]
struct Targets {
    active: bool,
    targets: HashMap<Key, Target>,
}

impl Targets {
    fn trial(&mut self, key: &Key) -> &mut Target {
        if self.targets.len() >= CACHE_CAPACITY && !self.targets.contains_key(key) {
            let oldest = self.targets.iter()
                .min_by_key(|(_, target)| target.next_frame)
                .map(|(key, _)| key.clone())
                .unwrap();
            self.targets.remove(&oldest);
        }
        self.targets.entry(key.clone()).or_default()
    }
}

static TARGETS: Mutex<Option<Targets>> = Mutex::new(None);

pub(super) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| super::super::var("LARP_RECORD_DESCRIPTOR_FEEDBACK", 0u32) == 1)
}

pub(super) struct Attempt {
    key: Key,
    title_end: u32,
    pub(super) slots: Option<Vec<u32>>,
}

impl Attempt {
    pub(super) fn begin(program: &str, heap: &HostHeap) -> Result<Self, Refused> {
        if heap_size(heap) > DESCRIPTOR_FEEDBACK_SLOTS {
            return Err("the heap exceeds the descriptor feedback capacity".into());
        }
        let frame = crate::queue::presented();
        let key = Key {
            program: program.to_owned(),
            heap: heap.gpu_handle(0).ptr,
        };
        let mut state = lock(&TARGETS);
        let state = state.get_or_insert_with(Targets::default);
        if state.active {
            return Err("a descriptor feedback pass is already in flight".into());
        }
        let trial = state.trial(&key);
        if trial.passes >= MAX_PASSES || frame < trial.next_frame {
            return Err("descriptor feedback pass budget or retry interval".into());
        }
        trial.passes += 1;
        trial.next_frame = frame.saturating_add(MIN_FRAMES);
        let slots = trial
            .slots
            .as_ref()
            .map(|slots| slots.iter().copied().collect());
        state.active = true;
        Ok(Self {
            key,
            title_end: heap.title_null(),
            slots,
        })
    }

    fn observe(&self, slots: &[u32], replace: bool) {
        let mut state = lock(&TARGETS);
        let known = state
            .as_mut()
            .unwrap()
            .targets
            .get_mut(&self.key)
            .unwrap()
            .slots
            .get_or_insert_with(BTreeSet::new);
        // Host-list slots belong to a particular bind. Keep checking them against that
        // dispatch's package, but only learn the title heap's indices across executions.
        let observed = || slots.iter().copied().filter(|&slot| slot <= self.title_end);
        if replace {
            known.clear();
        }
        known.extend(observed());
        if known.len() > MAX_SLOTS {
            // A union larger than the cap cannot be copied. Try the most recent shape.
            *known = observed().collect();
        }
    }

    pub(super) fn defer(&self) {
        if let Some(target) = lock(&TARGETS).as_mut().and_then(|state| state.targets.get_mut(&self.key)) {
            target.passes = target.passes.saturating_sub(1);
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        lock(&TARGETS).as_mut().unwrap().active = false;
    }
}

pub(super) struct Pipeline {
    root: ID3D12RootSignature,
    state: ID3D12PipelineState,
    layout: RootLayout,
}

fn augmented_root(layout: &RootLayout) -> RootLayout {
    let mut augmented = layout.clone();
    if !augmented.visibility.is_empty() {
        augmented.visibility.insert(
            layout.parameters.len(),
            D3D12_SHADER_VISIBILITY_ALL.0 as u32,
        );
    }
    augmented.parameters.push(Parameter::Uav {
        register: u32::from(SLOT_DESCRIPTOR_FEEDBACK),
        space: ROOT_CBV_SPACE,
        flags: D3D12_ROOT_DESCRIPTOR_FLAG_DATA_VOLATILE.0 as u32,
    });
    augmented
}

fn make_pipeline(
    device: &ID3D12Device,
    layout: RootLayout,
    dxil: &[u8],
) -> Result<Pipeline, Refused> {
    let root = viper_capture::d3d12::serialize_root(&augmented_root(&layout))?;
    // SAFETY: the serialized signature and DXIL live for the creation calls.
    unsafe {
        let root: ID3D12RootSignature = device
            .CreateRootSignature(0, &root)
            .map_err(|e| format!("descriptor feedback root signature: {e}"))?;
        let state = crate::pipeline::compile_feedback(device, &root, dxil)
            .map_err(|e| format!("descriptor feedback pipeline: {e}"))?;
        Ok(Pipeline {
            root,
            state,
            layout,
        })
    }
}

type PipelineKey = (String, blake3::Hash);

struct Build {
    device: ID3D12Device,
    shader: Arc<crate::pipeline::Shader>,
    root: Vec<u8>,
}

struct PipelineEntry {
    used: u64,
    result: Option<Result<Arc<Pipeline>, Refused>>,
}

#[derive(Default)]
struct PipelineCache {
    entries: HashMap<PipelineKey, PipelineEntry>,
    queued: Option<(PipelineKey, Build, Option<PipelineEntry>)>,
}

impl PipelineCache {
    fn admit(&mut self, key: PipelineKey, frame: u64) -> Result<Option<PipelineEntry>, Refused> {
        // The entry stays pending while the writer builds outside the lock.
        if self.entries.values().any(|entry| entry.result.is_none()) {
            return Err(PREPARING.into());
        }
        let retired = if self.entries.len() >= CACHE_CAPACITY {
            let oldest = self.entries.iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone())
                .unwrap();
            self.entries.remove(&oldest)
        } else {
            None
        };
        self.entries.insert(key, PipelineEntry { used: frame, result: None });
        Ok(retired)
    }
}

static PIPELINES: Mutex<Option<PipelineCache>> = Mutex::new(None);

pub(super) fn pipeline(
    device: &ID3D12Device,
    p: &HostPipeline,
    stage: &Stage,
) -> Result<Arc<Pipeline>, Refused> {
    let mut cache = lock(&PIPELINES);
    let cache = cache.get_or_insert_with(PipelineCache::default);
    let key = (stage.shader.hash.clone(), blake3::hash(&p.root_blob));
    let frame = crate::queue::presented();
    if let Some(entry) = cache.entries.get_mut(&key) {
        entry.used = frame;
        return entry
            .result
            .clone()
            .unwrap_or_else(|| Err(PREPARING.into()));
    }
    let retired = cache.admit(key.clone(), frame)?;
    cache.queued = Some((
        key,
        Build {
            device: device.clone(),
            shader: stage.shader.clone(),
            root: p.root_blob.clone(),
        },
        retired,
    ));
    let _ = super::super::writer();
    Err(PREPARING.into())
}

pub(super) fn build_queued() {
    let Some((key, job, retired)) = lock(&PIPELINES).as_mut().and_then(|c| c.queued.take()) else {
        return;
    };
    // Recorded lists independently hold their alternate pipeline until execution ends.
    drop(retired);
    let result = job.make();
    if let Err(why) = &result {
        tracing::warn!(
            program = key.0,
            "descriptor feedback pipeline refused: {why}"
        );
    }
    lock(&PIPELINES).as_mut().unwrap().entries.get_mut(&key).unwrap().result = Some(result);
}

#[cfg(test)]
#[test]
fn feedback_cache_rotates_through_more_targets_than_it_keeps() {
    let mut targets = Targets::default();
    let mut pipelines = PipelineCache::default();
    let root = blake3::hash(b"root");
    for frame in 0..(2 * CACHE_CAPACITY) as u64 {
        let program = format!("{frame:016x}");
        let target = Key { program: program.clone(), heap: 0 };
        targets.trial(&target).next_frame = frame + MIN_FRAMES;
        assert!(targets.targets.len() <= CACHE_CAPACITY);

        let key = (program, root);
        assert_eq!(pipelines.admit(key.clone(), frame).unwrap().is_some(), frame >= CACHE_CAPACITY as u64);
        assert!(pipelines.entries.len() <= CACHE_CAPACITY);
        // The worker has taken the build and its result is still pending.
        assert!(pipelines.admit(("other".into(), root), frame).is_err());
        pipelines.entries.get_mut(&key).unwrap().result = Some(Err("finished".into()));
    }
    assert!(!targets.targets.contains_key(&Key { program: "0000000000000000".into(), heap: 0 }));
    assert!(!pipelines.entries.contains_key(&("0000000000000000".into(), root)));
}

impl Build {
    fn make(&self) -> Result<Arc<Pipeline>, Refused> {
        let console = self.shader.container();
        let mut instrumented = crate::program_options::translating(console, || {
            emit::translate_with_descriptor_feedback(console)
        })
        .map_err(|e| format!("descriptor feedback translation: {e}"))?;
        let dxil = std::mem::take(&mut instrumented.dxil);
        instrumented
            .root_uavs
            .retain(|&slot| slot != SLOT_DESCRIPTOR_FEEDBACK);
        let original = self
            .shader
            .translated()
            .ok_or("no original shader for descriptor feedback")?;
        instrumented.dxil.clone_from(&original.host.dxil);
        if instrumented != original.host {
            return Err("descriptor feedback changed the translated shader interface".into());
        }
        let layout = viper_capture::d3d12::root_layout(&self.root)?;
        make_pipeline(&self.device, layout, &dxil).map(Arc::new)
    }
}

struct Buffers {
    device: ID3D12Device,
    zero: ID3D12Resource,
    gpu: ID3D12Resource,
    readback: ID3D12Resource,
}

impl Buffers {
    fn new(device: &ID3D12Device) -> Result<Self, Refused> {
        fn make(
            device: &ID3D12Device,
            kind: D3D12_HEAP_TYPE,
            state: D3D12_RESOURCE_STATES,
            uav: bool,
        ) -> Result<ID3D12Resource, Refused> {
            let heap = D3D12_HEAP_PROPERTIES {
                Type: kind,
                ..Default::default()
            };
            let mut desc = crate::poolheap::buffer_desc(BYTES);
            if !uav {
                desc.Flags = D3D12_RESOURCE_FLAG_NONE;
            }
            let mut resource = None;
            // SAFETY: the description is that of a committed D3D12 buffer.
            unsafe {
                device.CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    state,
                    None,
                    &mut resource,
                )
            }
            .map_err(|e| format!("descriptor feedback buffer: {e}"))?;
            let resource = resource.ok_or("no descriptor feedback buffer")?;
            crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &heap, &resource);
            Ok(resource)
        }
        let zero = make(
            device,
            D3D12_HEAP_TYPE_UPLOAD,
            D3D12_RESOURCE_STATE_GENERIC_READ,
            false,
        )?;
        let gpu = make(
            device,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COPY_DEST,
            true,
        )?;
        let readback = make(
            device,
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_STATE_COPY_DEST,
            false,
        )?;
        let mut data = std::ptr::null_mut();
        // SAFETY: upload buffer is fresh and has exactly BYTES bytes to initialize.
        unsafe {
            zero.Map(0, Some(&D3D12_RANGE::default()), Some(&mut data))
                .map_err(|e| e.to_string())?;
            if data.is_null() {
                zero.Unmap(0, Some(&D3D12_RANGE::default()));
                return Err("no mapped descriptor feedback clear buffer".into());
            }
            std::ptr::write_bytes(data.cast::<u8>(), 0, BYTES as usize);
            zero.Unmap(0, None);
        }
        Ok(Self {
            device: device.clone(),
            zero,
            gpu,
            readback,
        })
    }

    fn clear(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: the list holds these buffers through execution. Their initial states are explicit.
        unsafe {
            list.CopyBufferRegion(&self.gpu, 0, &self.zero, 0, BYTES);
            list.ResourceBarrier(&[crate::host::transition(
                &self.gpu,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
        }
    }

    fn copy(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: the transition orders the completed dispatch's UAV writes before the readback.
        unsafe {
            list.ResourceBarrier(&[crate::host::transition(
                &self.gpu,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            list.CopyBufferRegion(&self.readback, 0, &self.gpu, 0, BYTES);
            // A title submission can name the same native list twice.
            list.ResourceBarrier(&[crate::host::transition(
                &self.gpu,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
        }
    }

    fn slots(&self, size: u32) -> Result<Vec<u32>, Refused> {
        let mut data = std::ptr::null_mut();
        // SAFETY: caller waits for the recorded list's completion before mapping.
        unsafe {
            self.device
                .GetDeviceRemovedReason()
                .map_err(|e| format!("descriptor feedback device removed: {e}"))?;
            self.readback
                .Map(
                    0,
                    Some(&D3D12_RANGE {
                        Begin: 0,
                        End: BYTES as usize,
                    }),
                    Some(&mut data),
                )
                .map_err(|e| e.to_string())?;
            let result = if data.is_null() {
                Err("no mapped descriptor feedback readback".into())
            } else {
                bitmap(
                    std::slice::from_raw_parts(data.cast::<u8>(), BYTES as usize),
                    size,
                )
            };
            self.readback.Unmap(0, Some(&D3D12_RANGE::default()));
            result
        }
    }
}

fn bitmap(bytes: &[u8], size: u32) -> Result<Vec<u32>, Refused> {
    if bytes.len() != BYTES as usize || bytes[bytes.len() - 4..] != [0; 4] {
        return Err("descriptor feedback overflow or truncated readback".into());
    }
    let mut slots = Vec::new();
    for (word, bytes) in bytes[..bytes.len() - 4].chunks_exact(4).enumerate() {
        let mut bits = u32::from_le_bytes(bytes.try_into().unwrap());
        while bits != 0 {
            let slot = (word as u32) * 32 + bits.trailing_zeros();
            if slot >= size || slots.len() == MAX_SLOTS {
                return Err(
                    "descriptor feedback exceeds the bound heap or unique slot limit".into(),
                );
            }
            slots.push(slot);
            bits &= bits - 1;
        }
    }
    if slots.is_empty() {
        return Err("descriptor feedback recorded no executed heap access".into());
    }
    Ok(slots)
}

pub(super) struct Binding {
    alternate: Arc<Pipeline>,
    original: (ID3D12RootSignature, ID3D12PipelineState),
    roots: Vec<Root>,
    heap: ID3D12DescriptorHeap,
    buffers: Arc<Buffers>,
}

impl Binding {
    pub(super) fn new(
        device: &ID3D12Device,
        p: &HostPipeline,
        alternate: Arc<Pipeline>,
        b: &Bound,
    ) -> Result<Self, Refused> {
        let params = &alternate.layout.parameters;
        let roots = b
            .roots
            .get(..params.len())
            .ok_or("descriptor feedback is missing root arguments")?;
        if !params
            .iter()
            .zip(roots)
            .all(|(param, root)| match (param, root) {
                (Parameter::Constants { count, .. }, Root::Constants(words)) => {
                    words.len() == *count as usize
                }
                (Parameter::Cbv { .. }, Root::Cbv(_))
                | (Parameter::Srv { .. }, Root::Srv(_))
                | (Parameter::Uav { .. }, Root::Uav(_))
                | (Parameter::Table { .. }, Root::Table(_)) => true,
                _ => false,
            })
        {
            return Err("descriptor feedback cannot restore the dispatch root arguments".into());
        }
        Ok(Self {
            alternate,
            original: (p.root.clone(), p.pso.clone()),
            roots: roots.to_vec(),
            heap: b
                .views
                .ok_or("no view heap for descriptor feedback")?
                .heap
                .clone(),
            buffers: Arc::new(Buffers::new(device)?),
        })
    }

    pub(super) fn begin(&self, list: &HostList) {
        list.hold(Box::new((
            self.alternate.clone(),
            self.buffers.clone(),
            self.heap.clone(),
        )));
        self.buffers.clear(&list.list);
        self.bind(&list.list, &self.alternate.root, &self.alternate.state);
        // SAFETY: the appended root UAV points to the live feedback buffer in UAV state.
        unsafe {
            list.list.SetComputeRootUnorderedAccessView(
                self.roots.len() as u32,
                self.buffers.gpu.GetGPUVirtualAddress(),
            )
        };
    }

    pub(super) fn after(&self, list: &HostList) {
        self.buffers.copy(&list.list);
        self.bind(&list.list, &self.original.0, &self.original.1);
    }

    fn bind(
        &self,
        cmd: &ID3D12GraphicsCommandList,
        signature: &ID3D12RootSignature,
        pipeline: &ID3D12PipelineState,
    ) {
        // SAFETY: the original arguments were validated, the prefix of the alternate signature is identical,
        // and the heap binding is unchanged. The bindings are restored after the selected dispatch.
        unsafe {
            cmd.SetComputeRootSignature(signature);
            cmd.SetPipelineState(pipeline);
            for (i, root) in self.roots.iter().enumerate() {
                let i = i as u32;
                match root {
                    Root::Constants(words) => cmd.SetComputeRoot32BitConstants(
                        i,
                        words.len() as u32,
                        words.as_ptr().cast(),
                        0,
                    ),
                    Root::Srv(va) => cmd.SetComputeRootShaderResourceView(i, *va),
                    Root::Cbv(va) => cmd.SetComputeRootConstantBufferView(i, *va),
                    Root::Uav(va) => cmd.SetComputeRootUnorderedAccessView(i, *va),
                    Root::Table(ptr) => cmd.SetComputeRootDescriptorTable(
                        i,
                        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: *ptr },
                    ),
                    Root::Unknown => unreachable!("validated root arguments"),
                }
            }
        }
    }

    pub(super) fn proof(
        &self,
        attempt: Attempt,
        heap: &HostHeap,
        stamps: Vec<(u32, descriptor_stamps::Stamp)>,
    ) -> Proof {
        Proof {
            attempt,
            buffers: self.buffers.clone(),
            heap_size: heap_size(heap),
            stamps,
        }
    }
}

pub(super) struct Proof {
    attempt: Attempt,
    buffers: Arc<Buffers>,
    heap_size: u32,
    stamps: Vec<(u32, descriptor_stamps::Stamp)>,
}

impl Proof {
    fn observe(&self, replace: bool) -> Result<Vec<u32>, Refused> {
        let slots = self.buffers.slots(self.heap_size)?;
        self.attempt.observe(&slots, replace);
        Ok(slots)
    }

    pub(super) fn certify(&self, views: &[HeapView]) -> Result<usize, Refused> {
        let slots = self.observe(false)?;
        certify_slots(&slots, views, &self.stamps)?;
        Ok(slots.len())
    }
}

fn certify_slots(
    slots: &[u32],
    views: &[HeapView],
    stamps: &[(u32, descriptor_stamps::Stamp)],
) -> Result<(), Refused> {
    if let Some(slot) = slots
        .iter()
        .find(|&&slot| views.binary_search_by_key(&slot, |v| v.slot).is_err())
    {
        return Err(format!("descriptor feedback used uncopied slot {slot}"));
    }
    if let Some((slot, _)) = stamps.iter().find(|(_, stamp)| !stamp.still_current()) {
        return Err(format!(
            "descriptor feedback slot {slot} changed before capture completed"
        ));
    }
    Ok(())
}

struct Scout {
    program: String,
    list: u64,
    ordinal: Option<u64>,
    frame: u64,
    proof: Proof,
    _gameplay: Option<gameplay::Attempt>,
}

static SCOUT: Mutex<Option<Scout>> = Mutex::new(None);

pub(super) fn scout(
    list: &HostList,
    stage: &Stage,
    proof: Proof,
    mut admission: Option<gameplay::Attempt>,
) -> Result<(), Refused> {
    if let Some(a) = admission.as_mut() {
        if !a.reserve(transient_bytes()) {
            return Err("descriptor feedback would exceed the session byte budget".into());
        }
        a.recorded();
    }
    *lock(&SCOUT) = Some(Scout {
        program: stage.shader.hash.clone(),
        list: list.id(),
        ordinal: None,
        frame: crate::queue::presented(),
        proof,
        _gameplay: admission,
    });
    Ok(())
}

pub(super) fn submitted(list: u64, ordinal: u64) {
    if let Some(scout) = lock(&SCOUT)
        .as_mut()
        .filter(|s| s.list == list && s.ordinal.is_none())
    {
        scout.ordinal = Some(ordinal);
    }
}

pub(super) fn write_ready(finished: u64, frame: u64) {
    let scout = {
        let mut slot = lock(&SCOUT);
        if slot.as_ref().is_some_and(|s| {
            s.ordinal
                .map_or(frame > s.frame + GIVE_UP, |o| o <= finished)
        }) {
            slot.take()
        } else {
            None
        }
    };
    if let Some(scout) = scout {
        let why = if scout.ordinal.is_none() {
            "the descriptor feedback scout list never ran".to_owned()
        } else {
            match scout.proof.observe(true) {
                Ok(slots) => format!(
                    "descriptor feedback scout found {} unique slots",
                    slots.len()
                ),
                Err(why) => why,
            }
        };
        outcomes::retry(&scout.program, &why);
    }
}
