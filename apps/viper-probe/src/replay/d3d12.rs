//! A package on a D3D12 device: its root signature, resources and heaps made once
//! ([`Replayer::new`]), then any number of runs of any pipeline made under that root
//! signature, on the measurement session (`crate::bench`) as a [`Pass`]:
//!
//! - `begin`: heaps, root signature, pipeline, arguments ([`Replayer::record_bind`]), and a
//!   draw's input buffers, viewports, scissors and targets ([`draw`]);
//! - `before`, outside the timestamps: every captured range and subresource copied again
//!   from the package, render targets and depth included ([`Replayer::record_restore`]; all
//!   resources start and end a sample in `COPY_DEST`, bytes outside the ranges keep the
//!   zeros a committed resource starts with), then each into the state the dispatch or
//!   draw uses it in ([`Replayer::record_enter`]);
//! - `dispatch`, between the timestamps: the dispatch or the draw alone;
//! - `after`, outside the timestamps: the outputs copied to the read-back buffer when the
//!   pass reads, every resource back to `COPY_DEST` ([`Replayer::record_leave`]).
//!
//! [`Replayer::written`] then reads back what the last pass that read wrote.

mod draw;

use larp_shader::emit::host::Host;
use viper_capture::{
    Argument, Manifest, Package, Parameter, RangeKind, Replayed, Resource, Verdict, View,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R9G9B9E5_SHAREDEXP, DXGI_FORMAT_R32_UINT};

use super::{Replay, RestoreSource, Variant, differs, hashes, line, record, variants, verdict};
use crate::RunError;
use crate::bench::{Bench, Work};
use crate::gpu::{buffer, transition};

/// Where placed footprints and buffer images begin in the upload and read-back buffers.
const ALIGN: u64 = 512;

fn err(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("{what}: {}", crate::gpu::err(e))
}

/// `viper-probe replay`: the package, each variant twice, a verdict a line; with
/// `--time`, those judged `ok` timed (and `output-mismatch` with `--time-differing`).
pub fn run(args: &Replay) -> Result<(), RunError> {
    let package = Package::open(&args.package)?;
    let all = variants(&package, args)?;
    let mut bench = Bench::open(args.adapter)?;
    println!("adapter: {}", bench.adapter.line());
    if args.clock == "dev-stable" {
        bench
            .stable_power()
            .map_err(|why| gpu_error(&mut bench, why))?;
    }
    let mut replayer =
        Replayer::new(&bench.host, &package).map_err(|why| gpu_error(&mut bench, why))?;
    if args.restore_source == RestoreSource::Vram {
        replayer.stage_restore_source(&mut bench)?;
    }
    let mut lines = String::new();
    let mut judged = Vec::new();
    let mut base: Option<Vec<Vec<u8>>> = None;
    let mut stopped = None;
    for v in &all {
        let (mut r, pso, wrote) = replay(&mut bench, &replayer, &package, v);
        r.differing_dwords = differs(&r, base.as_deref(), &wrote);
        if judged.is_empty() && r.verdict == Verdict::Ok {
            base = Some(wrote);
        }
        println!("{}", line(&r));
        lines += &r.json();
        lines.push('\n');
        if r.verdict == Verdict::Failed && bench.stopped() {
            stopped = Some(
                r.reason
                    .clone()
                    .unwrap_or_else(|| "the GPU stopped during replay".to_owned()),
            );
        }
        judged.push((r, pso));
        if stopped.is_some() {
            break;
        }
    }
    if stopped.is_none() && bench.stopped() {
        stopped = Some("the GPU stopped during replay".to_owned());
    }
    let saved = args.out.as_ref().map_or(Ok(()), |out| {
        std::fs::write(out, lines).map_err(|e| format!("{}: {e}", out.display()))
    });
    if let Some(mut why) = stopped {
        if let Err(e) = saved {
            why.push_str(&format!(". Saving partial verdicts failed: {e}"));
        }
        // The outstanding command list may still reference its resources after a timeout.
        std::mem::forget((replayer, judged));
        return Err(RunError::GpuStopped(why));
    }
    saved?;
    if !args.time {
        return Ok(());
    }
    let result = match super::timed::time(&mut bench, &replayer, &package, &all, &judged, args) {
        Ok(()) if bench.stopped() => Err(RunError::GpuStopped(
            "the GPU stopped during timing".to_owned(),
        )),
        result => result.map_err(|why| gpu_error(&mut bench, why)),
    };
    if matches!(&result, Err(RunError::GpuStopped(_))) {
        std::mem::forget((replayer, judged));
    }
    result
}

fn gpu_error(bench: &mut Bench, why: String) -> RunError {
    if bench.stopped() {
        RunError::GpuStopped(why)
    } else {
        RunError::Other(why)
    }
}

/// `v` run twice on `bench` and judged; its pipeline where it was made, and what its first
/// run wrote to the outputs.
pub fn replay(
    bench: &mut Bench,
    replayer: &Replayer,
    p: &Package,
    v: &Variant,
) -> (Replayed, Option<ID3D12PipelineState>, Vec<Vec<u8>>) {
    let adapter = bench.adapter.name.clone();
    if let Some(why) = &v.forbidden {
        let r = record(p, v, &adapter, Verdict::Refused, Some(why.clone()), &[]);
        return (r, None, Vec::new());
    }
    if let Some(why) = &v.refused {
        let r = record(
            p,
            v,
            &adapter,
            Verdict::IncompatibleBinding,
            Some(why.clone()),
            &[],
        );
        return (r, None, Vec::new());
    }
    let pso = match replayer.pipeline(&v.dxil) {
        Ok(pso) => pso,
        Err(why) => {
            let r = record(p, v, &adapter, Verdict::Failed, Some(why), &[]);
            return (r, None, Vec::new());
        }
    };
    let pass = Pass {
        replayer,
        pso: &pso,
        read: true,
    };
    let runs = (0..2)
        .map(|_| bench.once(&pass).and_then(|()| replayer.written()))
        .collect::<Result<Vec<_>, _>>();
    let hashed = (runs.as_ref())
        .map(|runs| runs.iter().map(|w| hashes(p, w)).collect())
        .map_err(String::clone);
    let (verdict, reason) = verdict(p, &hashed);
    let r = record(p, v, &adapter, verdict, reason, &hashed.unwrap_or_default());
    let wrote = runs.ok().and_then(|runs| runs.into_iter().next());
    (r, Some(pso), wrote.unwrap_or_default())
}

/// A pipeline of a package's replay as the session runs it; `read`: the outputs read
/// back after each sample.
pub struct Pass<'a> {
    pub replayer: &'a Replayer,
    pub pso: &'a ID3D12PipelineState,
    pub read: bool,
}

impl Work for Pass<'_> {
    fn begin(&self, list: &ID3D12GraphicsCommandList) {
        self.replayer.record_bind(list, self.pso);
    }

    fn before(&self, list: &ID3D12GraphicsCommandList) {
        self.replayer.record_restore(list);
        self.replayer.record_enter(list);
    }

    fn dispatch(&self, list: &ID3D12GraphicsCommandList) {
        self.replayer.record_dispatch(list);
    }

    fn after(&self, list: &ID3D12GraphicsCommandList) {
        self.replayer.record_leave(list, self.read);
    }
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

/// Root argument `a` at parameter `i` of the compute or graphics root signature.
///
/// # Safety
/// An open list with the root signature set; what `a` names lives until the list has run.
unsafe fn argument(list: &ID3D12GraphicsCommandList, i: u32, a: &Bound, compute: bool) {
    let table = |handle: u64| D3D12_GPU_DESCRIPTOR_HANDLE { ptr: handle };
    // SAFETY: the caller's; constants are copied by the call.
    unsafe {
        match (a, compute) {
            (Bound::Constants(v), true) => {
                list.SetComputeRoot32BitConstants(i, v.len() as u32, v.as_ptr().cast(), 0)
            }
            (Bound::Constants(v), false) => {
                list.SetGraphicsRoot32BitConstants(i, v.len() as u32, v.as_ptr().cast(), 0)
            }
            (Bound::Cbv(at), true) => list.SetComputeRootConstantBufferView(i, *at),
            (Bound::Cbv(at), false) => list.SetGraphicsRootConstantBufferView(i, *at),
            (Bound::Srv(at), true) => list.SetComputeRootShaderResourceView(i, *at),
            (Bound::Srv(at), false) => list.SetGraphicsRootShaderResourceView(i, *at),
            (Bound::Uav(at), true) => list.SetComputeRootUnorderedAccessView(i, *at),
            (Bound::Uav(at), false) => list.SetGraphicsRootUnorderedAccessView(i, *at),
            (Bound::Table(at), true) => list.SetComputeRootDescriptorTable(i, table(*at)),
            (Bound::Table(at), false) => list.SetGraphicsRootDescriptorTable(i, table(*at)),
        }
    }
}

pub struct Replayer {
    host: Host,
    root: ID3D12RootSignature,
    views: Option<ID3D12DescriptorHeap>,
    samplers: Option<ID3D12DescriptorHeap>,
    made: Vec<Made>,
    restore_source: Option<ID3D12Resource>,
    readback: Option<ID3D12Resource>,
    /// Per output: the resource and where its bytes go.
    reads: Vec<(usize, Vec<Place>)>,
    arguments: Vec<Bound>,
    call: Call,
}

struct StageRestore<'a> {
    upload: &'a ID3D12Resource,
    local: &'a ID3D12Resource,
    bytes: u64,
}

impl Work for StageRestore<'_> {
    fn begin(&self, _list: &ID3D12GraphicsCommandList) {}

    fn dispatch(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: both buffers cover `bytes` and live through the waited submission.
        // The upload allows copy reads and the local buffer starts in COPY_DEST.
        unsafe {
            list.CopyBufferRegion(self.local, 0, self.upload, 0, self.bytes);
            list.ResourceBarrier(&[transition(
                self.local,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
        }
    }
}

/// What a sample runs between its timestamps.
enum Call {
    /// A dispatch of these groups; an indirect one's executed from a record of them.
    Dispatch([u32; 3], Option<Indirect>),
    Draw(Box<draw::Drawn>),
}

struct Indirect {
    signature: ID3D12CommandSignature,
    record: ID3D12Resource,
}

/// A command signature of one dispatch, and a record of `groups` in an upload buffer.
fn indirect(device: &ID3D12Device, groups: [u32; 3]) -> Result<Indirect, String> {
    let argument = D3D12_INDIRECT_ARGUMENT_DESC {
        Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH,
        ..Default::default()
    };
    let desc = D3D12_COMMAND_SIGNATURE_DESC {
        ByteStride: size_of::<[u32; 3]>() as u32,
        NumArgumentDescs: 1,
        pArgumentDescs: &argument,
        NodeMask: 0,
    };
    let mut signature: Option<ID3D12CommandSignature> = None;
    // SAFETY: a description alive for the call; a dispatch alone needs no root signature.
    unsafe { device.CreateCommandSignature(&desc, None, &mut signature) }
        .map_err(err("the indirect dispatch's signature"))?;
    Ok(Indirect {
        signature: signature.ok_or("the indirect dispatch's signature: none was made")?,
        record: crate::gpu::upload(device, &groups)?,
    })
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

fn replay_texture_desc(m: &Manifest, index: usize) -> Result<D3D12_RESOURCE_DESC, String> {
    let mut desc =
        viper_capture::d3d12::texture_desc(&m.resources[index]).ok_or("a texture too large")?;
    let index = index as u32;
    if let Some(draw) = &m.draw {
        desc.Flags |= draw::flags(draw, index);
    }
    if desc.Format != DXGI_FORMAT_R32_UINT {
        return Ok(desc);
    }
    let mut views = m.heap.views.iter().map(|entry| &entry.view)
        .filter(|view| view.resource() == Some(index));
    let packed = |view: &View| matches!(view, View::SrvTexture { format, .. }
        if *format == DXGI_FORMAT_R9G9B9E5_SHAREDEXP.0 as u32);
    if views.clone().any(packed) {
        if desc.Flags != D3D12_RESOURCE_FLAG_NONE
            || m.outputs.iter().any(|o| o.resource == index)
            || !views.all(|view| packed(view) && matches!(view, View::SrvTexture { plane: 0, .. }))
        {
            return Err(format!("texture {index}: mixed or writable R32_UINT/R9G9B9E5 views require format casting"));
        }
        // The title uses a castable allocation. With only this read view, the
        // packed 32-bit texels can be restored directly into its view format.
        desc.Format = DXGI_FORMAT_R9G9B9E5_SHAREDEXP;
    }
    Ok(desc)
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
    resource: &ID3D12Resource,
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
            // SAFETY: this is the live texture whose data the copy will use.
            let desc = unsafe { resource.GetDesc() };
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

/// The state a dispatch or a draw reads or writes `r` in, by the views, arguments and
/// targets that name it.
fn state(m: &Manifest, index: u32) -> D3D12_RESOURCE_STATES {
    if let Some(d) = &m.draw {
        return draw::state(m, d, index);
    }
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

/// The captured contents of `r` written at its places in `image`, a buffer's range by
/// range: what its ranges do not cover is never written, and stays the zeros a committed
/// resource starts with.
fn fill(p: &Package, r: &Resource, places: &[Place], image: &mut [u8]) -> Result<(), String> {
    match r {
        Resource::Buffer { ranges, .. } => {
            for (s, place) in ranges.iter().zip(places) {
                let Place::Bytes { at, .. } = *place else {
                    continue;
                };
                let bytes = p.bytes_or_zeros(s.blob.as_deref(), s.bytes)?;
                image[at as usize..at as usize + bytes.len()].copy_from_slice(&bytes);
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

impl Replayer {
    pub fn new(host: &Host, p: &Package) -> Result<Replayer, String> {
        let m = &p.manifest;
        let host = Host {
            device: host.device.clone(),
        };
        let device = &host.device;
        let serialized = viper_capture::d3d12::serialize_root(&m.root)?;
        // SAFETY: the bytes are a serialized root signature.
        let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, &serialized) }
            .map_err(err("the root signature"))?;
        let mut made = Vec::new();
        let mut end = 0;
        for (i, r) in m.resources.iter().enumerate() {
            let resource = match r {
                Resource::Buffer { bytes, .. } => buffer(
                    device,
                    *bytes,
                    D3D12_HEAP_TYPE_DEFAULT,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )?,
                Resource::Texture { .. } => texture(device, &replay_texture_desc(m, i)?)?,
            };
            let (image, next) = places(device, r, &resource, end, &viper_capture::regions(r))?;
            end = next;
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
            let index = o.resource as usize;
            let r = &m.resources[index];
            let (places, next) =
                places(device, r, &made[index].resource, back, &viper_capture::regions(r))?;
            back = next;
            reads.push((index, places));
        }
        let readback = (back > 0)
            .then(|| {
                buffer(
                    device,
                    back,
                    D3D12_HEAP_TYPE_READBACK,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                )
            })
            .transpose()?;
        let views = heap(device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, m.heap.size)?;
        let samplers = heap(device, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, m.samplers.size)?;
        let call = match (&m.draw, m.dispatch) {
            (Some(d), _) => {
                let resources: Vec<&ID3D12Resource> = made.iter().map(|m| &m.resource).collect();
                Call::Draw(Box::new(draw::Drawn::new(device, p, d, &resources)?))
            }
            (None, Some(groups)) => {
                let indirect = m.indirect().then(|| indirect(device, groups));
                Call::Dispatch(groups, indirect.transpose()?)
            }
            (None, None) => return Err("a package of neither a dispatch nor a draw".to_owned()),
        };
        let replayer = Replayer {
            host,
            root,
            views,
            samplers,
            made,
            restore_source: upload,
            readback,
            reads,
            arguments: Vec::new(),
            call,
        };
        replayer.describe(m)?;
        // Descriptor creation is void and can remove a device before the first PSO call.
        unsafe { replayer.host.device.GetDeviceRemovedReason() }
            .map_err(err("creating package descriptors"))?;
        let arguments = replayer.bind(m)?;
        Ok(Replayer {
            arguments,
            ..replayer
        })
    }

    fn stage_restore_source(&mut self, bench: &mut Bench) -> Result<(), RunError> {
        let Some(upload) = &self.restore_source else {
            return Ok(());
        };
        // SAFETY: an immutable description on the replay's live upload buffer.
        let bytes = unsafe { upload.GetDesc() }.Width;
        let local = buffer(
            &bench.host.device,
            bytes,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )
        .map_err(|why| gpu_error(bench, why))?;
        if let Err(why) = bench.once(&StageRestore {
            upload,
            local: &local,
            bytes,
        }) {
            // A failed submission may still reference both buffers after this returns.
            std::mem::forget((upload.clone(), local));
            return Err(gpu_error(
                bench,
                format!("staging the restore source: {why}"),
            ));
        }
        self.restore_source = Some(local);
        Ok(())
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

    /// A pipeline of `dxil` under the package's root signature: a draw's of the captured
    /// state, `dxil` in place of its stage under test.
    pub fn pipeline(&self, dxil: &[u8]) -> Result<ID3D12PipelineState, String> {
        match &self.call {
            Call::Draw(d) => d.pipeline(&self.host.device, &self.root, dxil),
            Call::Dispatch(..) => self
                .host
                .compute_pipeline_with(&self.root, dxil)
                .map_err(|e| format!("the pipeline: {e}")),
        }
    }

    pub fn record_restore(&self, list: &ID3D12GraphicsCommandList) {
        let Some(source) = &self.restore_source else {
            return;
        };
        for m in &self.made {
            for place in &m.image {
                // SAFETY: an open list, live copy destination and source, ranges inside both.
                unsafe {
                    match *place {
                        Place::Bytes { at, offset, bytes } => {
                            list.CopyBufferRegion(&m.resource, offset, source, at, bytes)
                        }
                        Place::Texels {
                            index, footprint, ..
                        } => list.CopyTextureRegion(
                            &location(&m.resource, Some(index), None),
                            0,
                            0,
                            0,
                            &location(source, None, Some(footprint)),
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

    pub fn record_bind(&self, list: &ID3D12GraphicsCommandList, pso: &ID3D12PipelineState) {
        let heaps: Vec<Option<ID3D12DescriptorHeap>> = [&self.views, &self.samplers]
            .into_iter()
            .filter(|h| h.is_some())
            .cloned()
            .collect();
        let draw = match &self.call {
            Call::Draw(d) => Some(d),
            Call::Dispatch(..) => None,
        };
        // SAFETY: an open list; the heaps, root signature, pipeline and every resource an
        // argument names live as long as the replayer; constants are copied by the call.
        unsafe {
            if !heaps.is_empty() {
                list.SetDescriptorHeaps(&heaps);
            }
            match draw {
                Some(_) => list.SetGraphicsRootSignature(&self.root),
                None => list.SetComputeRootSignature(&self.root),
            }
            list.SetPipelineState(pso);
            for (i, a) in self.arguments.iter().enumerate() {
                argument(list, i as u32, a, draw.is_none());
            }
        }
        if let Some(d) = draw {
            d.bind(list);
        }
    }

    /// The dispatch, executed indirectly from a record of its groups where the captured one
    /// was indirect; or the draw.
    pub fn record_dispatch(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: an open list, bound by `record_bind`; the signature and the record, in an
        // upload buffer the card reads as arguments, live as long as the replayer.
        unsafe {
            match &self.call {
                Call::Dispatch(_, Some(i)) => {
                    list.ExecuteIndirect(&i.signature, 1, &i.record, 0, None, 0)
                }
                Call::Dispatch([x, y, z], None) => list.Dispatch(*x, *y, *z),
                Call::Draw(d) => d.call(list),
            }
        }
    }

    /// Every resource back to `COPY_DEST`, the outputs read back first if `read`.
    pub fn record_leave(&self, list: &ID3D12GraphicsCommandList, read: bool) {
        let read = |i: usize| read && self.reads.iter().any(|r| r.0 == i);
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
        if let Some(back) = self
            .readback
            .as_ref()
            .filter(|_| self.reads.iter().any(|r| read(r.0)))
        {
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

    /// What the last run wrote to the outputs, in the manifest's order.
    pub fn written(&self) -> Result<Vec<Vec<u8>>, String> {
        let Some(back) = &self.readback else {
            return Ok(Vec::new());
        };
        let mut at = std::ptr::null_mut();
        // SAFETY: the read-back buffer, mapped whole after its copies ran; read, unmapped.
        let all = unsafe {
            back.Map(0, None, Some(&mut at))
                .map_err(err("mapping the read-back buffer"))?;
            let bytes = std::slice::from_raw_parts(at.cast::<u8>(), back.GetDesc().Width as usize);
            let written = (self.reads.iter())
                .map(|(_, places)| gather(bytes, places))
                .collect();
            back.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            written
        };
        Ok(all)
    }
}

/// An output's bytes: a buffer's regions, a texture's rows without their padding, end to
/// end.
fn gather(bytes: &[u8], places: &[Place]) -> Vec<u8> {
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
    parts.flatten().copied().collect()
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

#[cfg(test)]
mod tests;
