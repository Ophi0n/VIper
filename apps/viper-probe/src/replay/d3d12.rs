//! A package on a D3D12 device: its root signature, resources and heaps made once
//! ([`Replayer::new`]), then any number of runs of any pipeline made under that root
//! signature. A run is four pieces recorded on one list, so that a timed session can put
//! its timestamps around [`Replayer::record_dispatch`] alone:
//!
//! 1. [`Replayer::record_restore`]: every resource copied again from its captured
//!    contents (all of them start and end a run in `COPY_DEST`);
//! 2. [`Replayer::record_enter`]: each into the state the dispatch reads or writes it in;
//! 3. [`Replayer::record_dispatch`]: heaps, root signature, pipeline, arguments, dispatch;
//! 4. [`Replayer::record_leave`]: the outputs copied to the read-back buffer, every
//!    resource back to `COPY_DEST`.
//!
//! [`Replayer::outputs`] then hashes what the last run wrote. [`Replayer::run`] does all
//! of it untimed on a queue of its own.

use std::cell::Cell;
use std::time::{Duration, Instant};

use larp_shader::emit::host::Host;
use viper_capture::{Argument, Manifest, Output, Package, Parameter, RangeKind, Resource, Verdict};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{Replay, Variant, line, record, variants, verdict};

/// How long a run may take before it is given up.
const PATIENCE: Duration = Duration::from_secs(120);
/// Where placed footprints and buffer images begin in the upload and read-back buffers.
const ALIGN: u64 = 512;

fn err(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("{what}: {} ({:#010x})", e.message(), e.code().0)
}

/// `viper-probe replay`: the package, each variant twice, a verdict a line.
pub fn run(args: &Replay) -> Result<(), String> {
    let package = Package::open(&args.package)?;
    let all = variants(&package, args)?;
    let (host, adapter) = crate::gpu::open(args.adapter)?;
    println!("adapter: {}", adapter.line());
    let replayer = Replayer::new(&host, &package)?;
    let mut lines = String::new();
    for v in &all {
        let r = replay(&replayer, &package, v, &adapter.name);
        println!("{}", line(&r));
        lines += &r.json();
        lines.push('\n');
    }
    match &args.out {
        Some(out) => std::fs::write(out, lines).map_err(|e| format!("{}: {e}", out.display())),
        None => Ok(()),
    }
}

/// `v` run twice on `replayer` and judged.
pub fn replay(
    replayer: &Replayer,
    p: &Package,
    v: &Variant,
    adapter: &str,
) -> viper_capture::Replayed {
    if let Some(why) = &v.refused {
        return record(
            p,
            v,
            adapter,
            Verdict::IncompatibleBinding,
            Some(why.clone()),
            &[],
        );
    }
    let pso = match replayer.pipeline(&v.dxil) {
        Ok(pso) => pso,
        Err(why) => return record(p, v, adapter, Verdict::Failed, Some(why), &[]),
    };
    let runs = (0..2)
        .map(|_| replayer.run(&pso))
        .collect::<Result<Vec<_>, _>>();
    let (verdict, reason) = verdict(p, &runs);
    record(p, v, adapter, verdict, reason, &runs.unwrap_or_default())
}

/// Where a resource's captured contents lie in the upload buffer, or where an output's
/// bytes go in the read-back buffer.
enum Place {
    /// A buffer's bytes from `offset` in the resource, `bytes` long, at `at`.
    Bytes { at: u64, offset: u64, bytes: u64 },
    /// Subresource `index` of a texture at its placed footprint, of which `row_bytes` a row
    /// are its texels.
    Texels {
        index: u32,
        footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
        row_bytes: u32,
        rows: u32,
    },
}

struct Made {
    resource: ID3D12Resource,
    /// The state the dispatch reads or writes it in.
    state: D3D12_RESOURCE_STATES,
    image: Vec<Place>,
}

/// A root argument as the list takes it.
enum Bound {
    Constants(Vec<u32>),
    Cbv(u64),
    Srv(u64),
    Uav(u64),
    Table(u64),
}

/// A queue, a list and a fence of their own, for untimed runs.
struct Runner {
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    value: Cell<u64>,
}

pub struct Replayer<'h> {
    host: &'h Host,
    root: ID3D12RootSignature,
    views: Option<ID3D12DescriptorHeap>,
    samplers: Option<ID3D12DescriptorHeap>,
    made: Vec<Made>,
    upload: Option<ID3D12Resource>,
    readback: Option<ID3D12Resource>,
    /// Per output: the resource and where its bytes go.
    reads: Vec<(usize, Vec<Place>)>,
    arguments: Vec<Bound>,
    dispatch: [u32; 3],
    runner: Runner,
}

fn buffer(
    device: &ID3D12Device,
    bytes: u64,
    heap: D3D12_HEAP_TYPE,
    uav: bool,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, String> {
    let props = D3D12_HEAP_PROPERTIES {
        Type: heap,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if uav {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        },
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: valid descriptions alive for the call, and a valid out pointer.
    unsafe {
        device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)
    }
    .map_err(err(&format!("a buffer of {bytes} bytes")))?;
    made.ok_or(format!("a buffer of {bytes} bytes: none was made"))
}

fn texture(device: &ID3D12Device, desc: &D3D12_RESOURCE_DESC) -> Result<ID3D12Resource, String> {
    let props = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: valid descriptions alive for the call, and a valid out pointer.
    unsafe {
        device.CreateCommittedResource(
            &props,
            D3D12_HEAP_FLAG_NONE,
            desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut made,
        )
    }
    .map_err(err("a texture"))?;
    made.ok_or("a texture: none was made".to_owned())
}

/// The placed footprints of `desc`'s subresources from `base` on: each footprint, its
/// rows and its row's bytes, and the bytes they take from `base`.
fn footprints(
    device: &ID3D12Device,
    desc: &D3D12_RESOURCE_DESC,
    count: u32,
    base: u64,
) -> (Vec<(D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u32, u64)>, u64) {
    let n = count as usize;
    let (mut layouts, mut rows, mut row_bytes, mut total) = (
        vec![Default::default(); n],
        vec![0u32; n],
        vec![0u64; n],
        0u64,
    );
    // SAFETY: outputs for `count` subresources of a valid description.
    unsafe {
        device.GetCopyableFootprints(
            desc,
            0,
            count,
            base,
            Some(layouts.as_mut_ptr()),
            Some(rows.as_mut_ptr()),
            Some(row_bytes.as_mut_ptr()),
            Some(&mut total),
        )
    };
    (
        layouts
            .into_iter()
            .zip(rows)
            .zip(row_bytes)
            .map(|((l, r), b)| (l, r, b))
            .collect(),
        total,
    )
}

/// The places a resource's bytes take from `base` on, its subresources checked against
/// what the adapter lays out; and where the next resource may begin.
fn places(
    device: &ID3D12Device,
    r: &Resource,
    base: u64,
    regions: &[(u64, u64)],
) -> Result<(Vec<Place>, u64), String> {
    match r {
        Resource::Buffer { .. } => {
            let mut at = base;
            let mut all = Vec::new();
            for &(offset, bytes) in regions {
                all.push(Place::Bytes { at, offset, bytes });
                at = (at + bytes).next_multiple_of(ALIGN);
            }
            Ok((all, at))
        }
        Resource::Texture { subresources, .. } => {
            let desc =
                viper_capture::d3d12::texture_desc(r).ok_or("a texture too large for D3D12")?;
            let (layouts, total) = footprints(device, &desc, subresources.len() as u32, base);
            let mut all = Vec::new();
            for (index, (s, (footprint, rows, row_bytes))) in
                subresources.iter().zip(layouts).enumerate()
            {
                if row_bytes != u64::from(s.row_bytes)
                    || rows != s.rows
                    || footprint.Footprint.Depth != s.slices
                {
                    return Err(format!(
                        "subresource {index}: {} rows of {} bytes, {} deep, where this adapter lays out {rows} of {row_bytes}, {} deep",
                        s.rows, s.row_bytes, s.slices, footprint.Footprint.Depth
                    ));
                }
                all.push(Place::Texels {
                    index: index as u32,
                    footprint,
                    row_bytes: s.row_bytes,
                    rows,
                });
            }
            Ok((all, (base + total).next_multiple_of(ALIGN)))
        }
    }
}

/// The state a dispatch reads or writes `r` in, by the views and arguments that name it.
fn state(m: &Manifest, index: u32) -> D3D12_RESOURCE_STATES {
    if viper_capture::check::writable(m).contains(&index) {
        return D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    }
    if m.resources[index as usize].is_buffer() {
        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE
            | D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER
    } else {
        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE
    }
}

fn map_write(
    buffer: &ID3D12Resource,
    write: impl FnOnce(&mut [u8]),
    len: u64,
) -> Result<(), String> {
    let mut at = std::ptr::null_mut();
    // SAFETY: an upload buffer of `len` bytes, mapped whole, written, unmapped.
    unsafe {
        buffer
            .Map(0, None, Some(&mut at))
            .map_err(err("mapping the upload buffer"))?;
        write(std::slice::from_raw_parts_mut(
            at.cast::<u8>(),
            len as usize,
        ));
        buffer.Unmap(0, None);
    }
    Ok(())
}

/// The captured contents of `r` written at its places in `image` (a buffer has one place,
/// the whole of it; what its ranges do not cover stays zeros).
fn fill(p: &Package, r: &Resource, places: &[Place], image: &mut [u8]) -> Result<(), String> {
    match r {
        Resource::Buffer { ranges, .. } => {
            let Some(&Place::Bytes { at, .. }) = places.first() else {
                return Ok(());
            };
            for s in ranges.iter().filter(|s| s.blob.is_some()) {
                let bytes = p.bytes_or_zeros(s.blob.as_deref(), s.bytes)?;
                let start = (at + s.offset) as usize;
                image[start..start + bytes.len()].copy_from_slice(&bytes);
            }
        }
        Resource::Texture { subresources, .. } => {
            for (s, place) in subresources.iter().zip(places) {
                let Place::Texels {
                    footprint,
                    row_bytes,
                    ..
                } = *place
                else {
                    continue;
                };
                let texels = p.bytes_or_zeros(s.blob.as_deref(), s.bytes())?;
                let pitch = footprint.Footprint.RowPitch as usize;
                for (n, row) in texels.chunks_exact(row_bytes as usize).enumerate() {
                    let start = footprint.Offset as usize + n * pitch;
                    image[start..start + row.len()].copy_from_slice(row);
                }
            }
        }
    }
    Ok(())
}

impl<'h> Replayer<'h> {
    pub fn new(host: &'h Host, p: &Package) -> Result<Replayer<'h>, String> {
        let m = &p.manifest;
        let device = &host.device;
        let serialized = viper_capture::d3d12::serialize_root(&m.root)?;
        // SAFETY: the bytes are a serialized root signature.
        let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, &serialized) }
            .map_err(err("the root signature"))?;
        let mut made = Vec::new();
        let mut end = 0;
        for (i, r) in m.resources.iter().enumerate() {
            let regions = match r {
                Resource::Buffer { bytes, .. } => vec![(0, *bytes)],
                Resource::Texture { .. } => Vec::new(),
            };
            let (image, next) = places(device, r, end, &regions)?;
            end = next;
            let resource = match r {
                Resource::Buffer { bytes, uav, .. } => buffer(
                    device,
                    *bytes,
                    D3D12_HEAP_TYPE_DEFAULT,
                    *uav,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )?,
                Resource::Texture { .. } => texture(
                    device,
                    &viper_capture::d3d12::texture_desc(r).ok_or("a texture too large")?,
                )?,
            };
            made.push(Made {
                resource,
                state: state(m, i as u32),
                image,
            });
        }
        let upload = (end > 0)
            .then(|| {
                buffer(
                    device,
                    end,
                    D3D12_HEAP_TYPE_UPLOAD,
                    false,
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                )
            })
            .transpose()?;
        if let Some(upload) = &upload {
            let mut filled = Ok(());
            map_write(
                upload,
                |image| {
                    filled = m
                        .resources
                        .iter()
                        .zip(&made)
                        .try_for_each(|(r, made)| fill(p, r, &made.image, image))
                },
                end,
            )?;
            filled?;
        }
        let mut reads = Vec::new();
        let mut back = 0;
        for o in &m.outputs {
            let r = &m.resources[o.resource as usize];
            let (places, next) = places(device, r, back, &viper_capture::regions(r))?;
            back = next;
            reads.push((o.resource as usize, places));
        }
        let readback = (back > 0)
            .then(|| {
                buffer(
                    device,
                    back,
                    D3D12_HEAP_TYPE_READBACK,
                    false,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )
            })
            .transpose()?;
        let views = heap(device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, m.heap.size)?;
        let samplers = heap(device, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, m.samplers.size)?;
        let replayer = Replayer {
            host,
            root,
            views,
            samplers,
            made,
            upload,
            readback,
            reads,
            arguments: Vec::new(),
            dispatch: m.dispatch,
            runner: Runner::new(device)?,
        };
        replayer.describe(m)?;
        let arguments = replayer.bind(m)?;
        Ok(Replayer {
            arguments,
            ..replayer
        })
    }

    fn address(&self, resource: Option<u32>, offset: u64) -> u64 {
        // SAFETY: a live buffer.
        resource.map_or(
            0,
            |r| unsafe { self.made[r as usize].resource.GetGPUVirtualAddress() } + offset,
        )
    }

    /// Every descriptor of the package's heaps.
    fn describe(&self, m: &Manifest) -> Result<(), String> {
        let device = &self.host.device;
        if let Some(heap) = &self.views {
            // SAFETY: plain queries on a live heap.
            let (start, step) = unsafe {
                (
                    heap.GetCPUDescriptorHandleForHeapStart(),
                    device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV),
                )
            };
            for v in &m.heap.views {
                let at = D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: start.ptr + v.slot as usize * step as usize,
                };
                let resource = v.view.resource().map(|r| &self.made[r as usize].resource);
                // SAFETY: a slot of a live heap; the resources live as long as the replayer.
                unsafe {
                    if let Some(desc) = viper_capture::d3d12::srv_desc(&v.view) {
                        device.CreateShaderResourceView(resource, Some(&desc), at);
                    } else if let Some(desc) = viper_capture::d3d12::uav_desc(&v.view) {
                        device.CreateUnorderedAccessView(
                            resource,
                            None::<&ID3D12Resource>,
                            Some(&desc),
                            at,
                        );
                    } else if let viper_capture::View::Cbv {
                        resource,
                        offset,
                        bytes,
                    } = v.view
                    {
                        let desc = D3D12_CONSTANT_BUFFER_VIEW_DESC {
                            BufferLocation: self.address(Some(resource), offset),
                            SizeInBytes: bytes,
                        };
                        device.CreateConstantBufferView(Some(&desc), at);
                    } else {
                        device.CreateConstantBufferView(
                            Some(&D3D12_CONSTANT_BUFFER_VIEW_DESC::default()),
                            at,
                        );
                    }
                }
            }
        }
        if let Some(heap) = &self.samplers {
            // SAFETY: plain queries on a live heap.
            let (start, step) = unsafe {
                (
                    heap.GetCPUDescriptorHandleForHeapStart(),
                    device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER),
                )
            };
            for s in &m.samplers.samplers {
                let at = D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: start.ptr + s.slot as usize * step as usize,
                };
                // SAFETY: a slot of a live sampler heap.
                unsafe {
                    device.CreateSampler(&viper_capture::d3d12::sampler_desc(&s.sampler), at)
                };
            }
        }
        Ok(())
    }

    /// The root arguments as the list takes them.
    fn bind(&self, m: &Manifest) -> Result<Vec<Bound>, String> {
        let device = &self.host.device;
        let table = |heap: &Option<ID3D12DescriptorHeap>, kind, slot: u32| -> Result<u64, String> {
            let heap = heap
                .as_ref()
                .ok_or("a table of a heap the package has no slot in")?;
            // SAFETY: plain queries on a live heap.
            let (start, step) = unsafe {
                (
                    heap.GetGPUDescriptorHandleForHeapStart(),
                    device.GetDescriptorHandleIncrementSize(kind),
                )
            };
            Ok(start.ptr + u64::from(slot) * u64::from(step))
        };
        m.root
            .parameters
            .iter()
            .zip(&m.arguments)
            .map(|(p, a)| {
                Ok(match (p, a) {
                    (_, Argument::Constants(values)) => Bound::Constants(values.clone()),
                    (Parameter::Cbv { .. }, Argument::View { resource, offset }) => {
                        Bound::Cbv(self.address(*resource, *offset))
                    }
                    (Parameter::Srv { .. }, Argument::View { resource, offset }) => {
                        Bound::Srv(self.address(*resource, *offset))
                    }
                    (Parameter::Uav { .. }, Argument::View { resource, offset }) => {
                        Bound::Uav(self.address(*resource, *offset))
                    }
                    (Parameter::Table { ranges }, Argument::Table(slot))
                        if ranges[0].kind == RangeKind::Sampler =>
                    {
                        Bound::Table(table(
                            &self.samplers,
                            D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,
                            *slot,
                        )?)
                    }
                    (Parameter::Table { .. }, Argument::Table(slot)) => Bound::Table(table(
                        &self.views,
                        D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                        *slot,
                    )?),
                    _ => return Err("an argument of another kind than its parameter".to_owned()),
                })
            })
            .collect()
    }

    /// A pipeline of `dxil` under the package's root signature.
    pub fn pipeline(&self, dxil: &[u8]) -> Result<ID3D12PipelineState, String> {
        self.host
            .compute_pipeline_with(&self.root, dxil)
            .map_err(|e| format!("the pipeline: {e}"))
    }

    pub fn record_restore(&self, list: &ID3D12GraphicsCommandList) {
        let Some(upload) = &self.upload else { return };
        for m in &self.made {
            for place in &m.image {
                // SAFETY: an open list; live resources in `COPY_DEST` and the upload buffer;
                // each range inside both.
                unsafe {
                    match *place {
                        Place::Bytes { at, offset, bytes } => {
                            list.CopyBufferRegion(&m.resource, offset, upload, at, bytes)
                        }
                        Place::Texels {
                            index, footprint, ..
                        } => list.CopyTextureRegion(
                            &location(&m.resource, Some(index), None),
                            0,
                            0,
                            0,
                            &location(upload, None, Some(footprint)),
                            None,
                        ),
                    }
                }
            }
        }
    }

    fn barriers(
        &self,
        list: &ID3D12GraphicsCommandList,
        each: impl Fn(usize, &Made) -> Option<(D3D12_RESOURCE_STATES, D3D12_RESOURCE_STATES)>,
    ) {
        let all: Vec<D3D12_RESOURCE_BARRIER> = self
            .made
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                each(i, m)
                    .filter(|(a, b)| a != b)
                    .map(|(a, b)| transition(&m.resource, a, b))
            })
            .collect();
        if !all.is_empty() {
            // SAFETY: an open list; the barriers name live resources.
            unsafe { list.ResourceBarrier(&all) };
        }
    }

    pub fn record_enter(&self, list: &ID3D12GraphicsCommandList) {
        self.barriers(list, |_, m| Some((D3D12_RESOURCE_STATE_COPY_DEST, m.state)));
    }

    pub fn record_dispatch(&self, list: &ID3D12GraphicsCommandList, pso: &ID3D12PipelineState) {
        let heaps: Vec<Option<ID3D12DescriptorHeap>> = [&self.views, &self.samplers]
            .into_iter()
            .filter(|h| h.is_some())
            .cloned()
            .collect();
        // SAFETY: an open list; the heaps, root signature, pipeline and every resource an
        // argument names live as long as the replayer; constants are copied by the call.
        unsafe {
            if !heaps.is_empty() {
                list.SetDescriptorHeaps(&heaps);
            }
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(pso);
            for (i, a) in self.arguments.iter().enumerate() {
                let i = i as u32;
                match a {
                    Bound::Constants(values) => list.SetComputeRoot32BitConstants(
                        i,
                        values.len() as u32,
                        values.as_ptr().cast(),
                        0,
                    ),
                    Bound::Cbv(address) => list.SetComputeRootConstantBufferView(i, *address),
                    Bound::Srv(address) => list.SetComputeRootShaderResourceView(i, *address),
                    Bound::Uav(address) => list.SetComputeRootUnorderedAccessView(i, *address),
                    Bound::Table(handle) => list.SetComputeRootDescriptorTable(
                        i,
                        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: *handle },
                    ),
                }
            }
            let [x, y, z] = self.dispatch;
            list.Dispatch(x, y, z);
        }
    }

    pub fn record_leave(&self, list: &ID3D12GraphicsCommandList) {
        let read = |i: usize| self.reads.iter().any(|r| r.0 == i);
        self.barriers(list, |i, m| {
            Some((
                m.state,
                if read(i) {
                    D3D12_RESOURCE_STATE_COPY_SOURCE
                } else {
                    D3D12_RESOURCE_STATE_COPY_DEST
                },
            ))
        });
        if let Some(back) = &self.readback {
            for (i, places) in &self.reads {
                let from = &self.made[*i].resource;
                for place in places {
                    // SAFETY: an open list; live resources, the output in `COPY_SOURCE`;
                    // each range inside both.
                    unsafe {
                        match *place {
                            Place::Bytes { at, offset, bytes } => {
                                list.CopyBufferRegion(back, at, from, offset, bytes)
                            }
                            Place::Texels {
                                index, footprint, ..
                            } => list.CopyTextureRegion(
                                &location(back, None, Some(footprint)),
                                0,
                                0,
                                0,
                                &location(from, Some(index), None),
                                None,
                            ),
                        }
                    }
                }
            }
        }
        self.barriers(list, |i, _| {
            read(i).then_some((
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            ))
        });
    }

    /// The hashes of what the last run wrote to the outputs, in the manifest's order.
    pub fn outputs(&self) -> Result<Vec<Output>, String> {
        let Some(back) = &self.readback else {
            return Ok(Vec::new());
        };
        let mut at = std::ptr::null_mut();
        // SAFETY: the read-back buffer, mapped whole after its copies ran; read, unmapped.
        let all = unsafe {
            back.Map(0, None, Some(&mut at))
                .map_err(err("mapping the read-back buffer"))?;
            let bytes = std::slice::from_raw_parts(at.cast::<u8>(), back.GetDesc().Width as usize);
            let hashes = self
                .reads
                .iter()
                .map(|(i, places)| Output {
                    resource: *i as u32,
                    hash: hash_places(bytes, places),
                })
                .collect();
            back.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            hashes
        };
        Ok(all)
    }

    /// One untimed run of `pso`: restore, dispatch, read back; the outputs' hashes.
    pub fn run(&self, pso: &ID3D12PipelineState) -> Result<Vec<Output>, String> {
        self.runner.submit(&self.host.device, |list| {
            self.record_restore(list);
            self.record_enter(list);
            self.record_dispatch(list, pso);
            self.record_leave(list);
        })?;
        self.outputs()
    }
}

/// An output's hash: a buffer's regions, a texture's rows without their padding.
fn hash_places(bytes: &[u8], places: &[Place]) -> String {
    let parts = places.iter().flat_map(|place| -> Vec<&[u8]> {
        match *place {
            Place::Bytes { at, bytes: len, .. } => vec![&bytes[at as usize..(at + len) as usize]],
            Place::Texels {
                footprint,
                row_bytes,
                rows,
                ..
            } => {
                let pitch = footprint.Footprint.RowPitch as usize;
                (0..(rows * footprint.Footprint.Depth) as usize)
                    .map(|n| {
                        let start = footprint.Offset as usize + n * pitch;
                        &bytes[start..start + row_bytes as usize]
                    })
                    .collect()
            }
        }
    });
    viper_capture::output_hash(parts)
}

fn heap(
    device: &ID3D12Device,
    kind: D3D12_DESCRIPTOR_HEAP_TYPE,
    size: u32,
) -> Result<Option<ID3D12DescriptorHeap>, String> {
    if size == 0 {
        return Ok(None);
    }
    let desc = D3D12_DESCRIPTOR_HEAP_DESC {
        Type: kind,
        NumDescriptors: size,
        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
        NodeMask: 0,
    };
    // SAFETY: a valid description.
    unsafe { device.CreateDescriptorHeap(&desc) }
        .map(Some)
        .map_err(err(&format!("a heap of {size} descriptors")))
}

fn location(
    resource: &ID3D12Resource,
    index: Option<u32>,
    footprint: Option<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases, used while `resource` lives.
        pResource: unsafe { std::mem::transmute_copy(resource) },
        Type: if footprint.is_some() {
            D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT
        } else {
            D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX
        },
        Anonymous: match footprint {
            Some(footprint) => D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: footprint,
            },
            None => D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: index.unwrap_or(0),
            },
        },
    }
}

fn transition(
    resource: &ID3D12Resource,
    from: D3D12_RESOURCE_STATES,
    to: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer the barrier never releases (`ManuallyDrop`),
                // used while `resource` lives.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    }
}

impl Runner {
    fn new(device: &ID3D12Device) -> Result<Runner, String> {
        let desc = D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
            ..Default::default()
        };
        // SAFETY: plain creation calls on a live device with valid descriptions.
        unsafe {
            let allocator: ID3D12CommandAllocator = device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .map_err(err("a command allocator"))?;
            let list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .map_err(err("a command list"))?;
            list.Close().map_err(err("closing the command list"))?;
            Ok(Runner {
                queue: device
                    .CreateCommandQueue(&desc)
                    .map_err(err("a command queue"))?,
                allocator,
                list,
                fence: device
                    .CreateFence(0, D3D12_FENCE_FLAG_NONE)
                    .map_err(err("a fence"))?,
                value: Cell::new(0),
            })
        }
    }

    /// What `record` records, run and waited for.
    fn submit(
        &self,
        device: &ID3D12Device,
        record: impl FnOnce(&ID3D12GraphicsCommandList),
    ) -> Result<(), String> {
        let value = self.value.get() + 1;
        self.value.set(value);
        // SAFETY: the allocator's last list has run (each submission is waited for); the
        // list is closed before it is executed.
        unsafe {
            self.allocator
                .Reset()
                .map_err(err("resetting the allocator"))?;
            self.list
                .Reset(&self.allocator, None)
                .map_err(err("resetting the list"))?;
            record(&self.list);
            self.list.Close().map_err(err("closing the list"))?;
            self.queue
                .ExecuteCommandLists(&[Some(self.list.cast().map_err(err("the list"))?)]);
            self.queue
                .Signal(&self.fence, value)
                .map_err(err("signalling the fence"))?;
        }
        let start = Instant::now();
        loop {
            // SAFETY: plain queries on live objects; a removed device completes every fence,
            // so the device is asked after the fence.
            let done = unsafe { self.fence.GetCompletedValue() } >= value;
            if let Err(e) = unsafe { device.GetDeviceRemovedReason() } {
                return Err(err("the device was removed")(e));
            }
            if done {
                return Ok(());
            }
            if start.elapsed() > PATIENCE {
                return Err(format!("the run did not end in {} s", PATIENCE.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[cfg(test)]
mod tests;
