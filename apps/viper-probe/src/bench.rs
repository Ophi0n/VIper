//! The measurement session: one device, one direct queue, its allocator, list and fence,
//! a timestamp query heap and a pipeline-statistics query, kept for the whole run. A
//! block of samples is one command list; the GPU's timestamps are resolved into a
//! read-back buffer. Waits are on an event, not by polling.
//!
//! Timing shapes (`recherche-gpu.md` 1.2): `Isolated` puts a UAV barrier, a timestamp, the
//! dispatch and a timestamp (a dispatch's latency, fixed cost included); `Chained` a
//! timestamp, N dispatches and a timestamp (throughput, overlap included); `Stamps` the
//! two timestamps alone (what a pair costs).
//!
//! What a block runs is a [`Work`]: a lab kernel's [`Binding`], or a replayed package
//! (`crate::replay`), whose restore and read-back lie outside the timestamps.

use std::time::Duration;

use larp_shader::emit::host::Host;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Interface, PCWSTR, w};

use crate::cli::Choice;
use crate::gpu::{self, Pipeline, err};
use crate::text::Adapter;

/// Timestamps the heap holds: a pair a sample, blocks of up to 1,024 samples.
const STAMPS: u32 = 2 * 1024 + 2;
/// The pipeline statistics: eleven counts, the compute invocations last.
const STATISTICS: usize = size_of::<D3D12_QUERY_DATA_PIPELINE_STATISTICS>() / 8;
const CS_INVOCATIONS: usize = STATISTICS - 1;
/// How long a command list may take before the run is given up (a list is planned
/// under 200 ms; Windows resets the GPU after 2 s).
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Isolated,
    Restored { n: u32 },
    Chained { n: u32, barrier: bool },
    Stamps,
}

impl Shape {
    fn timestamp_pairs(self) -> u32 {
        match self {
            Shape::Restored { n } => n,
            _ => 1,
        }
    }

    pub fn samples_per_list(self) -> u32 {
        (STAMPS / 2 - 1)
            .checked_div(self.timestamp_pairs())
            .unwrap_or(0)
    }
}

/// What a block records, on its open list: `begin` once, then per sample `before`
/// outside the timestamps, `dispatch` (or a chain of it) between them, `after` outside.
pub trait Work {
    fn begin(&self, list: &ID3D12GraphicsCommandList);
    fn before(&self, _list: &ID3D12GraphicsCommandList) {}
    fn dispatch(&self, list: &ID3D12GraphicsCommandList);
    fn after(&self, _list: &ID3D12GraphicsCommandList) {}
}

/// What one dispatch binds: the bindings of every lab kernel (`gpu::Pipeline`).
#[derive(Clone, Copy)]
pub struct Binding<'a> {
    pub pipeline: &'a Pipeline,
    pub input: &'a ID3D12Resource,
    pub output: &'a ID3D12Resource,
    pub constants: [u32; 4],
    pub groups: [u32; 3],
}

pub struct Bench {
    pub host: Host,
    pub adapter: Adapter,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    event: HANDLE,
    submitted: u64,
    stamps: ID3D12QueryHeap,
    statistics: ID3D12QueryHeap,
    back: ID3D12Resource,
    /// Ticks a second of the queue's timestamps.
    pub frequency: u64,
    /// Ticks a second of `QueryPerformanceCounter`.
    pub qpc_frequency: u64,
    /// The GPU did not finish a list in time or the device was removed: what it may still
    /// use is never released.
    pub lost: bool,
}

fn uav_barrier() -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                pResource: std::mem::ManuallyDrop::new(None),
            }),
        },
    }
}

fn query_heap(
    device: &ID3D12Device,
    kind: D3D12_QUERY_HEAP_TYPE,
    count: u32,
) -> Result<ID3D12QueryHeap, String> {
    let desc = D3D12_QUERY_HEAP_DESC {
        Type: kind,
        Count: count,
        NodeMask: 0,
    };
    let mut heap: Option<ID3D12QueryHeap> = None;
    // SAFETY: a plain D3D12 call with a valid description and out pointer.
    unsafe { device.CreateQueryHeap(&desc, &mut heap) }
        .map_err(|e| format!("a query heap: {}", err(e)))?;
    heap.ok_or("a query heap: none was made".to_owned())
}

/// Whether Windows is in developer mode, without which `SetStablePowerState` removes the
/// device.
pub fn developer_mode() -> bool {
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: a registry read of one DWORD into a DWORD, its size given.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock"),
            w!("AllowDevelopmentWithoutDevLicense"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && value == 1
}

impl Work for Binding<'_> {
    fn begin(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: an open list; what the binding names lives until the list has run (the
        // session waits for every list it submits).
        unsafe {
            list.SetComputeRootSignature(&self.pipeline.root);
            list.SetPipelineState(&self.pipeline.state);
            list.SetComputeRootShaderResourceView(1, self.input.GetGPUVirtualAddress());
            list.SetComputeRootUnorderedAccessView(2, self.output.GetGPUVirtualAddress());
            list.SetComputeRoot32BitConstants(0, 4, self.constants.as_ptr().cast(), 0);
        }
    }

    fn dispatch(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: an open list, bound by `begin`.
        unsafe { list.Dispatch(self.groups[0], self.groups[1], self.groups[2]) };
    }
}

impl Bench {
    pub fn open(choice: Choice) -> Result<Bench, String> {
        let (host, adapter) = gpu::open(choice)?;
        let device = &host.device;
        let queue_desc = D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
            ..Default::default()
        };
        // SAFETY: plain D3D12 creation calls on a live device with valid descriptions.
        let (queue, allocator, list, fence) = unsafe {
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&queue_desc)
                .map_err(|e| format!("a command queue: {}", err(e)))?;
            let allocator: ID3D12CommandAllocator = device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .map_err(|e| format!("a command allocator: {}", err(e)))?;
            let list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .map_err(|e| format!("a command list: {}", err(e)))?;
            list.Close()
                .map_err(|e| format!("closing the command list: {}", err(e)))?;
            let fence: ID3D12Fence = device
                .CreateFence(0, D3D12_FENCE_FLAG_NONE)
                .map_err(|e| format!("a fence: {}", err(e)))?;
            (queue, allocator, list, fence)
        };
        // SAFETY: an unnamed auto-reset event, closed on drop.
        let event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
            .map_err(|e| format!("an event: {}", err(e)))?;
        let stamps = query_heap(device, D3D12_QUERY_HEAP_TYPE_TIMESTAMP, STAMPS)?;
        let statistics = query_heap(device, D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS, 1)?;
        let back = gpu::buffer(
            device,
            8 * (u64::from(STAMPS) + STATISTICS as u64),
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?;
        // SAFETY: plain calls on a live queue.
        let frequency = unsafe { queue.GetTimestampFrequency() }
            .map_err(|e| format!("the timestamp frequency: {}", err(e)))?;
        let mut qpc = 0i64;
        // SAFETY: a plain call with a valid out pointer.
        unsafe { QueryPerformanceFrequency(&mut qpc) }
            .map_err(|e| format!("the counter frequency: {}", err(e)))?;
        Ok(Bench {
            host,
            adapter,
            queue,
            allocator,
            list,
            fence,
            event,
            submitted: 0,
            stamps,
            statistics,
            back,
            frequency,
            qpc_frequency: qpc as u64,
            lost: false,
        })
    }

    /// The queue's timestamp and `QueryPerformanceCounter`, read together.
    pub fn calibration(&self) -> Result<(u64, u64), String> {
        let (mut gpu, mut cpu) = (0u64, 0u64);
        // SAFETY: a plain call on a live queue with valid out pointers.
        unsafe { self.queue.GetClockCalibration(&mut gpu, &mut cpu) }
            .map_err(|e| format!("the clock calibration: {}", err(e)))?;
        Ok((gpu, cpu))
    }

    /// `SetStablePowerState(true)`, only in developer mode (elsewhere it removes the
    /// device).
    pub fn stable_power(&self) -> Result<(), String> {
        if !developer_mode() {
            return Err("dev-stable needs Windows' developer mode (SetStablePowerState removes the device without it)".to_owned());
        }
        // SAFETY: a plain call on a live device, in developer mode.
        unsafe { self.host.device.SetStablePowerState(true) }
            .map_err(|e| format!("SetStablePowerState: {}", err(e)))
    }

    pub(crate) fn stopped(&mut self) -> bool {
        if !self.lost {
            // SAFETY: a query on the live D3D12 device.
            self.lost = unsafe { self.host.device.GetDeviceRemovedReason() }.is_err();
        }
        self.lost
    }

    fn begin(&self) -> Result<(), String> {
        if self.lost {
            return Err("the GPU has stopped executing probe work".to_owned());
        }
        // SAFETY: the GPU has finished every list recorded from the allocator (each
        // submission is waited for).
        unsafe {
            self.allocator
                .Reset()
                .map_err(|e| format!("resetting the allocator: {}", err(e)))?;
            self.list
                .Reset(&self.allocator, None)
                .map_err(|e| format!("resetting the command list: {}", err(e)))
        }
    }

    /// Closes the list, runs it and waits for it.
    fn submit(&mut self) -> Result<(), String> {
        // SAFETY: plain calls on live objects; the list is open (`begin`).
        unsafe {
            self.list
                .Close()
                .map_err(|e| format!("closing the command list: {}", err(e)))?;
            self.queue
                .ExecuteCommandLists(&[Some(self.list.cast().map_err(err)?)]);
            self.submitted += 1;
            self.queue
                .Signal(&self.fence, self.submitted)
                .map_err(|e| format!("signalling the fence: {}", err(e)))?;
            if self.fence.GetCompletedValue() < self.submitted {
                self.fence
                    .SetEventOnCompletion(self.submitted, self.event)
                    .map_err(|e| format!("waiting on the fence: {}", err(e)))?;
                if WaitForSingleObject(self.event, PATIENCE.as_millis() as u32) != WAIT_OBJECT_0 {
                    self.lost = true;
                    return Err(format!(
                        "a command list did not end in {} s",
                        PATIENCE.as_secs()
                    ));
                }
            }
            // (a removed device completes every fence)
            if let Err(e) = self.host.device.GetDeviceRemovedReason() {
                self.lost = true;
                return Err(format!("the device was removed: {}", err(e)));
            }
        }
        Ok(())
    }

    fn barrier(&self) {
        // SAFETY: an open list; a UAV barrier on no resource orders all UAV accesses.
        unsafe { self.list.ResourceBarrier(&[uav_barrier()]) };
    }

    fn stamp(&self, at: u32) {
        // SAFETY: an open list, its heap, an index under `STAMPS`.
        unsafe {
            self.list
                .EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, at)
        };
    }

    fn isolated(&self, w: &impl Work, at: u32) {
        w.before(&self.list);
        self.barrier();
        self.stamp(at);
        w.dispatch(&self.list);
        self.stamp(at + 1);
        w.after(&self.list);
    }

    /// `runs` dispatches, timed by nothing: the pipeline, the caches and the clocks warm.
    pub fn warm(&mut self, w: &impl Work, runs: u32) -> Result<(), String> {
        self.begin()?;
        w.begin(&self.list);
        for _ in 0..runs.max(1) {
            w.before(&self.list);
            w.dispatch(&self.list);
            w.after(&self.list);
        }
        self.submit()
    }

    /// `w` once, untimed, its sample's every piece: what its `after` reads back is there
    /// when this returns.
    pub fn once(&mut self, w: &impl Work) -> Result<(), String> {
        self.begin()?;
        w.begin(&self.list);
        w.before(&self.list);
        w.dispatch(&self.list);
        w.after(&self.list);
        self.submit()
    }

    /// One block: `samples` samples of `shape` in one command list, each sample's
    /// duration in nanoseconds.
    pub fn measure(
        &mut self,
        w: &impl Work,
        shape: Shape,
        samples: u32,
    ) -> Result<Vec<f64>, String> {
        let pairs = shape.timestamp_pairs();
        let capacity = shape.samples_per_list();
        if capacity == 0 {
            return Err("the timestamp heap cannot hold this sample".to_owned());
        }
        let samples = samples.clamp(1, capacity);
        self.begin()?;
        w.begin(&self.list);
        self.barrier();
        for s in 0..samples {
            match shape {
                Shape::Isolated | Shape::Restored { .. } => {
                    for pair in s * pairs..(s + 1) * pairs {
                        self.isolated(w, 2 * pair);
                    }
                }
                Shape::Stamps => {
                    self.barrier();
                    self.stamp(2 * s);
                    self.stamp(2 * s + 1);
                }
                Shape::Chained { n, barrier } => {
                    w.before(&self.list);
                    self.stamp(2 * s);
                    for d in 0..n.max(1) {
                        if barrier && d > 0 {
                            self.barrier();
                        }
                        w.dispatch(&self.list);
                    }
                    self.stamp(2 * s + 1);
                    w.after(&self.list);
                }
            }
        }
        let queries = 2 * samples * pairs;
        // SAFETY: the heap's first `queries` queries were all ended above; the read-back
        // buffer holds them at offset 0.
        unsafe {
            self.list.ResolveQueryData(
                &self.stamps,
                D3D12_QUERY_TYPE_TIMESTAMP,
                0,
                queries,
                &self.back,
                0,
            )
        };
        self.submit()?;
        let ticks = self.read(0, queries as usize)?;
        let ns = 1e9 / self.frequency as f64;
        Ok(ticks
            .chunks_exact(2 * pairs as usize)
            .map(|sample| {
                sample
                    .chunks_exact(2)
                    .map(|pair| pair[1].wrapping_sub(pair[0]) as f64 * ns)
                    .sum()
            })
            .collect())
    }

    /// One dispatch into a fresh zeroed `out_dwords`-dword output, counted by the
    /// pipeline statistics: what it stored, and its compute-shader invocations.
    pub fn validate(&mut self, b: &Binding, out_dwords: usize) -> Result<(Vec<u32>, u64), String> {
        let device = &self.host.device;
        let bytes = 4 * out_dwords.max(1) as u64;
        let output = gpu::buffer(
            device,
            bytes,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )?;
        let read = gpu::buffer(
            device,
            bytes,
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?;
        let fresh = Binding {
            output: &output,
            ..*b
        };
        self.begin()?;
        fresh.begin(&self.list);
        // SAFETY: what the list names lives until `submit` has waited; the copy lies
        // inside both buffers; the statistics query is begun and ended in this list.
        unsafe {
            self.list
                .BeginQuery(&self.statistics, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, 0);
            fresh.dispatch(&self.list);
            self.list
                .EndQuery(&self.statistics, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, 0);
            self.list.ResolveQueryData(
                &self.statistics,
                D3D12_QUERY_TYPE_PIPELINE_STATISTICS,
                0,
                1,
                &self.back,
                u64::from(STAMPS) * 8,
            );
            self.list.ResourceBarrier(&[gpu::transition(
                &output,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            self.list.CopyBufferRegion(&read, 0, &output, 0, bytes);
        }
        if let Err(why) = self.submit() {
            std::mem::forget((output, read));
            return Err(why);
        }
        let statistics = self.read(STAMPS as usize, STATISTICS)?;
        Ok((
            gpu::read_back(&read, out_dwords)?,
            statistics[CS_INVOCATIONS],
        ))
    }

    /// `count` resolved queries from the read-back buffer, from query `at`: mapped for the
    /// reading alone, so that what the GPU wrote is what the CPU sees.
    fn read(&self, at: usize, count: usize) -> Result<Vec<u64>, String> {
        let range = D3D12_RANGE {
            Begin: 8 * at,
            End: 8 * (at + count),
        };
        let mut mapped = std::ptr::null_mut();
        // SAFETY: the queue has finished writing the range, which lies inside the buffer;
        // it is copied out before `Unmap`, which says nothing was written.
        unsafe {
            self.back
                .Map(0, Some(&range), Some(&mut mapped))
                .map_err(|e| format!("mapping the queries: {}", err(e)))?;
            let values = std::slice::from_raw_parts(mapped.cast::<u64>().add(at), count).to_vec();
            self.back.Unmap(0, Some(&D3D12_RANGE::default()));
            Ok(values)
        }
    }

    /// `dwords` in a default-heap buffer (a raw view's bytes), copied there through an
    /// upload buffer.
    pub fn upload(&mut self, dwords: &[u32]) -> Result<ID3D12Resource, String> {
        let device = &self.host.device;
        let bytes = size_of_val(dwords).max(16) as u64;
        let staging = gpu::upload(device, dwords)?;
        let buffer = gpu::buffer(
            device,
            bytes,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?;
        self.begin()?;
        // SAFETY: both buffers live until `submit` has waited; the copy lies inside both.
        unsafe {
            self.list
                .CopyBufferRegion(&buffer, 0, &staging, 0, size_of_val(dwords) as u64)
        };
        if let Err(why) = self.submit() {
            std::mem::forget((staging, buffer));
            return Err(why);
        }
        Ok(buffer)
    }

    /// A zeroed default-heap buffer of `dwords` dwords for a kernel's output.
    pub fn output(&self, dwords: usize) -> Result<ID3D12Resource, String> {
        gpu::buffer(
            &self.host.device,
            4 * dwords.max(1) as u64,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        if self.lost {
            std::mem::forget((
                self.queue.clone(),
                self.allocator.clone(),
                self.list.clone(),
                self.fence.clone(),
                self.stamps.clone(),
                self.statistics.clone(),
                self.back.clone(),
            ));
        }
        // SAFETY: the event is this session's own, closed once.
        let _ = unsafe { CloseHandle(self.event) };
    }
}
