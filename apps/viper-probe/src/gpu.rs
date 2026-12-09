//! D3D12 for the probes: the adapters, one root signature, one way to run a compute
//! pipeline and read its output back. The device wrapper and the pipeline are
//! `larp_shader::emit::host`'s; the dispatch follows `larp-shader`'s own GPU tests
//! (`emit/buffer_tests.rs` `run`).

use std::time::{Duration, Instant};

use larp_shader::emit::host::Host;
use larp_shader::emit::{self, HostShader};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use crate::cli::Choice;
use crate::text::Adapter;

/// How long a command list may take before the run is given up.
const PATIENCE: Duration = Duration::from_secs(120);

pub fn err(e: windows::core::Error) -> String {
    format!("{} ({:#010x})", e.message(), e.code().0)
}

fn factory() -> Result<IDXGIFactory6, String> {
    // SAFETY: a plain DXGI call; the factory it returns is owned.
    unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }
        .map_err(|e| format!("no DXGI factory: {}", err(e)))
}

/// The adapters, fastest first (the order `larp-gpu` looks for its device in).
fn enumerate(factory: &IDXGIFactory6) -> Vec<IDXGIAdapter1> {
    // SAFETY: plain DXGI calls; the enumeration ends at the first index that names no adapter.
    (0..)
        .map_while(|index| {
            unsafe {
                factory.EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)
            }
            .ok()
        })
        .collect()
}

/// (name, vendor, device, dedicated bytes, software) of `adapter`.
fn description(adapter: &IDXGIAdapter1) -> Result<(String, u32, u32, u64, bool), String> {
    // SAFETY: a plain DXGI call on a live adapter.
    let d = unsafe { adapter.GetDesc1() }.map_err(err)?;
    let end = d
        .Description
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(d.Description.len());
    // (the software flag, or the Basic Render Driver's identifiers)
    let software = d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
        || (d.VendorId == 0x1414 && d.DeviceId == 0x8c);
    Ok((
        String::from_utf16_lossy(&d.Description[..end]),
        d.VendorId,
        d.DeviceId,
        d.DedicatedVideoMemory as u64,
        software,
    ))
}

/// The adapter `choice` names.
fn adapter(choice: Choice) -> Result<IDXGIAdapter1, String> {
    let factory = factory()?;
    match choice {
        // SAFETY: a plain DXGI call on a live factory.
        Choice::Warp => unsafe { factory.EnumWarpAdapter() }.map_err(|e| format!("no WARP adapter: {}", err(e))),
        Choice::Index(index) => enumerate(&factory).into_iter().nth(index as usize).ok_or(format!("no adapter {index}: `viper-probe adapters` lists those there are")),
        Choice::Hardware => (enumerate(&factory).into_iter())
            .find(|a| description(a).is_ok_and(|d| !d.4))
            .ok_or("no hardware adapter: `viper-probe adapters` lists those there are, `--adapter warp` is the software one".to_owned()),
    }
}

/// The highest shader model `device` runs, as D3D12 numbers it (0x66 is 6.6).
fn shader_model(device: &ID3D12Device) -> Result<u32, String> {
    // (a runtime refuses a model it has not heard of: ask from the top down)
    for model in (0x60..=0x69).rev() {
        let mut sm = D3D12_FEATURE_DATA_SHADER_MODEL {
            HighestShaderModel: D3D_SHADER_MODEL(model),
        };
        // SAFETY: `sm` is the structure this feature fills, alive for the call, its size given.
        if unsafe {
            device.CheckFeatureSupport(
                D3D12_FEATURE_SHADER_MODEL,
                (&raw mut sm).cast(),
                size_of_val(&sm) as u32,
            )
        }
        .is_ok()
        {
            return Ok(sm.HighestShaderModel.0 as u32);
        }
    }
    Err("the device tells no shader model".to_owned())
}

/// A device on `adapter` and what it reports, whatever its shader model.
fn device(adapter: &IDXGIAdapter1) -> Result<(Host, Adapter), String> {
    let (name, vendor, device_id, dedicated_bytes, software) = description(adapter)?;
    // SAFETY: a plain DXGI call on a live adapter.
    let driver = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }
        .ok()
        .map(|umd| {
            let v = umd as u64;
            format!(
                "{}.{}.{}.{}",
                v >> 48,
                (v >> 32) & 0xffff,
                (v >> 16) & 0xffff,
                v & 0xffff
            )
        });
    if std::env::var_os("LARP_D3D12_DEBUG").is_some() {
        let mut debug: Option<ID3D12Debug> = None;
        // SAFETY: plain D3D12 calls with a valid out pointer, before the device is made.
        unsafe {
            if D3D12GetDebugInterface(&mut debug).is_ok()
                && let Some(debug) = debug
            {
                debug.EnableDebugLayer();
            }
        }
    }
    let mut made: Option<ID3D12Device> = None;
    // SAFETY: a plain D3D12 call on a live adapter with a valid out pointer.
    unsafe { D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut made) }
        .map_err(|e| format!("{name}: no D3D12 device: {}", err(e)))?;
    let made = made.ok_or(format!("{name}: no D3D12 device"))?;
    let shader_model = shader_model(&made)?;
    let mut waves = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
    // SAFETY: `waves` is the structure this feature fills, alive for the call, its size given.
    unsafe {
        made.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS1,
            (&raw mut waves).cast(),
            size_of_val(&waves) as u32,
        )
    }
    .map_err(|e| format!("{name}: no wave lane counts: {}", err(e)))?;
    let record = Adapter {
        name,
        vendor,
        device: device_id,
        driver,
        dedicated_bytes,
        software,
        shader_model,
        wave_lanes: [waves.WaveLaneCountMin, waves.WaveLaneCountMax],
    };
    Ok((Host { device: made }, record))
}

/// A device for the probes on the adapter `choice` names: shader model 6.6 at least.
pub fn open(choice: Choice) -> Result<(Host, Adapter), String> {
    let (host, record) = device(&adapter(choice)?)?;
    if record.shader_model < 0x66 {
        return Err(format!(
            "{}: shader model {}.{} only; the probes need 6.6",
            record.name,
            record.shader_model >> 4,
            record.shader_model & 15
        ));
    }
    Ok((host, record))
}

/// A line per adapter, by index: what it is and what its device reports.
pub fn list() -> Result<Vec<String>, String> {
    let adapters = enumerate(&factory()?);
    if adapters.is_empty() {
        return Err("DXGI lists no adapter".to_owned());
    }
    Ok((adapters.iter().enumerate())
        .map(|(index, a)| match device(a) {
            Ok((_, record)) => format!("{index}: {}", record.line()),
            Err(why) => format!("{index}: {why}"),
        })
        .collect())
}

/// A compute pipeline with the bindings of every probe: root parameter 0 the four
/// dwords of the constant buffer `b0` (space 0), 1 the raw buffer `t0`, 2 the raw
/// buffer `u0`.
pub struct Pipeline {
    pub root: ID3D12RootSignature,
    pub state: ID3D12PipelineState,
    /// The root signature as serialized, for a compiler outside (RGA `--rs-bin`).
    pub root_bytes: Vec<u8>,
}

impl Pipeline {
    /// `space` is the register space of the two buffers: 0 as the probes' HLSL declares
    /// them, `larp_shader::emit::ROOT_CBV_SPACE` for a container the translator's own
    /// `Shader` finished.
    pub fn new(host: &Host, dxil: &[u8], space: u32) -> Result<Pipeline, String> {
        let view = |kind| D3D12_ROOT_PARAMETER1 {
            ParameterType: kind,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                    ShaderRegister: 0,
                    RegisterSpace: space,
                    Flags: D3D12_ROOT_DESCRIPTOR_FLAG_NONE,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let constants = D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: 0,
                    Num32BitValues: 4,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let params = [
            constants,
            view(D3D12_ROOT_PARAMETER_TYPE_SRV),
            view(D3D12_ROOT_PARAMETER_TYPE_UAV),
        ];
        let root_bytes = serialize(&params, D3D12_ROOT_SIGNATURE_FLAG_NONE)?;
        Self::made(host, root_bytes, dxil)
    }

    /// The pipeline of a translated compute shader, with the root signature the layer
    /// makes for it (`larp_shader::emit::host::Host::root_signature_for`, one stage): its
    /// user data as root constants at `b0`, its root views after them by slot then kind,
    /// the heaps directly indexed. Here so that RGA gets the same bytes (`--rs-bin`).
    pub fn translated(host: &Host, shader: &HostShader) -> Result<Pipeline, String> {
        if !shader.static_samplers.is_empty() {
            return Err("a translated shader with immediate samplers".to_owned());
        }
        let mut params = vec![D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: emit::USER_DATA_SPACE,
                    Num32BitValues: shader.user_data_dwords().max(1),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        }];
        let mut views: Vec<(u8, u8)> = (shader.root_cbvs.iter().map(|&r| (r, 0)))
            .chain(shader.root_srvs.iter().map(|&r| (r, 1)))
            .chain(shader.root_uavs.iter().map(|&r| (r, 2)))
            .collect();
        views.sort_unstable();
        views.dedup();
        params.extend(views.into_iter().map(|(slot, kind)| D3D12_ROOT_PARAMETER1 {
            ParameterType: [
                D3D12_ROOT_PARAMETER_TYPE_CBV,
                D3D12_ROOT_PARAMETER_TYPE_SRV,
                D3D12_ROOT_PARAMETER_TYPE_UAV,
            ][usize::from(kind)],
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                    ShaderRegister: u32::from(slot),
                    RegisterSpace: emit::ROOT_CBV_SPACE,
                    Flags: D3D12_ROOT_DESCRIPTOR_FLAG_NONE,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        }));
        let flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT
            | D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED
            | D3D12_ROOT_SIGNATURE_FLAG_SAMPLER_HEAP_DIRECTLY_INDEXED;
        let root_bytes = serialize(&params, flags)?;
        Self::made(host, root_bytes, &shader.dxil)
    }

    fn made(host: &Host, root_bytes: Vec<u8>, dxil: &[u8]) -> Result<Pipeline, String> {
        // SAFETY: a plain D3D12 call; the bytes are a serialized root signature.
        let root: ID3D12RootSignature = unsafe { host.device.CreateRootSignature(0, &root_bytes) }
            .map_err(|e| format!("the root signature: {}", err(e)))?;
        let state = host
            .compute_pipeline_with(&root, dxil)
            .map_err(|e| format!("the pipeline: {e}"))?;
        Ok(Pipeline {
            root,
            state,
            root_bytes,
        })
    }
}

/// A root signature of `params`, serialized.
fn serialize(
    params: &[D3D12_ROOT_PARAMETER1],
    flags: D3D12_ROOT_SIGNATURE_FLAGS,
) -> Result<Vec<u8>, String> {
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumParameters: params.len() as u32,
                pParameters: params.as_ptr(),
                NumStaticSamplers: 0,
                pStaticSamplers: std::ptr::null(),
                Flags: flags,
            },
        },
    };
    let mut blob = None;
    // SAFETY: `desc` points at `params`, which outlives the call; the out pointer is valid.
    unsafe { D3D12SerializeVersionedRootSignature(&desc, &mut blob, None) }
        .map_err(|e| format!("the root signature: {}", err(e)))?;
    let blob: ID3DBlob = blob.ok_or("the root signature: no blob")?;
    // SAFETY: the blob owns `GetBufferSize` bytes at `GetBufferPointer` while it lives;
    // they are copied out before it is dropped.
    Ok(unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    }
    .to_vec())
}

pub fn buffer(
    device: &ID3D12Device,
    bytes: u64,
    heap: D3D12_HEAP_TYPE,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, String> {
    let props = D3D12_HEAP_PROPERTIES {
        Type: heap,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if heap == D3D12_HEAP_TYPE_DEFAULT {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        },
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: valid descriptions, alive for the call, and a valid out pointer.
    unsafe {
        device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)
    }
    .map_err(|e| format!("a buffer of {bytes} bytes: {}", err(e)))?;
    made.ok_or(format!("a buffer of {bytes} bytes: none was made"))
}

/// `dwords` in an upload buffer (of 16 bytes at least), which a shader may read in place.
pub fn upload(device: &ID3D12Device, dwords: &[u32]) -> Result<ID3D12Resource, String> {
    let made = buffer(
        device,
        size_of_val(dwords).max(16) as u64,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    let mut at = std::ptr::null_mut();
    // SAFETY: `Map` gives the buffer's bytes, writable until `Unmap`; the buffer is at
    // least as long as `dwords`, and the two do not overlap.
    unsafe {
        made.Map(0, None, Some(&mut at))
            .map_err(|e| format!("mapping the input: {}", err(e)))?;
        std::ptr::copy_nonoverlapping(
            dwords.as_ptr().cast::<u8>(),
            at.cast::<u8>(),
            size_of_val(dwords),
        );
        made.Unmap(0, None);
    }
    Ok(made)
}

pub fn transition(
    resource: &ID3D12Resource,
    from: D3D12_RESOURCE_STATES,
    to: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a copy of the pointer without a reference of its own; the barrier
                // never releases it (`ManuallyDrop`) and is used while `resource` lives.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    }
}

/// Waits for everything `queue` was given, by `fence` (new, at zero); an error where the
/// device is removed or the work does not end.
fn wait(
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    fence: &ID3D12Fence,
) -> Result<(), String> {
    // SAFETY: a plain D3D12 call on live objects.
    unsafe { queue.Signal(fence, 1) }.map_err(|e| format!("signalling the fence: {}", err(e)))?;
    let start = Instant::now();
    loop {
        // SAFETY: as above.
        let done = unsafe { fence.GetCompletedValue() } >= 1;
        // (a removed device completes every fence: asked after the fence, each time)
        // SAFETY: as above.
        if let Err(e) = unsafe { device.GetDeviceRemovedReason() } {
            return Err(format!("the device was removed: {}", err(e)));
        }
        if done {
            return Ok(());
        }
        if start.elapsed() > PATIENCE {
            return Err(format!(
                "the dispatches did not end in {} s",
                PATIENCE.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// One dispatch: the constants of `b0` and the thread groups in x, y and z.
#[derive(Debug, Clone, Copy)]
pub struct Dispatch {
    pub constants: [u32; 4],
    pub groups: [u32; 3],
}

/// Runs `dispatches` in order in one command list, `input` at `t0` and a buffer of
/// `out_dwords` dwords (zero at first, kept from one dispatch to the next) at `u0`; that
/// buffer after each dispatch. A shader that stores past `out_dwords` writes outside the
/// buffer: a root view has no bound.
pub fn run(
    host: &Host,
    pipeline: &Pipeline,
    input: &[u32],
    out_dwords: usize,
    dispatches: &[Dispatch],
) -> Result<Vec<Vec<u32>>, String> {
    if out_dwords == 0 || dispatches.is_empty() {
        return Err("nothing to run: no output dword or no dispatch".to_owned());
    }
    let device = &host.device;
    let bytes = 4 * out_dwords as u64;
    let source = upload(device, input)?;
    let target = buffer(
        device,
        bytes,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let back = buffer(
        device,
        bytes * dispatches.len() as u64,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;
    let queue_desc = D3D12_COMMAND_QUEUE_DESC {
        Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
        ..Default::default()
    };
    // SAFETY: plain D3D12 creation calls on a live device with valid descriptions.
    let (queue, allocator, list, fence) = unsafe {
        let fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .map_err(|e| format!("a fence: {}", err(e)))?;
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&queue_desc)
            .map_err(|e| format!("a command queue: {}", err(e)))?;
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .map_err(|e| format!("a command allocator: {}", err(e)))?;
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .map_err(|e| format!("a command list: {}", err(e)))?;
        (queue, allocator, list, fence)
    };
    // SAFETY: what the list names (the pipeline, its root signature, the three buffers)
    // and the allocator it records into live until the queue's work has ended (`wait`
    // below), or for ever; each dispatch's constants are copied by the call that sets
    // them; every copy lies inside both of its buffers.
    unsafe {
        list.SetComputeRootSignature(&pipeline.root);
        list.SetPipelineState(&pipeline.state);
        list.SetComputeRootShaderResourceView(1, source.GetGPUVirtualAddress());
        list.SetComputeRootUnorderedAccessView(2, target.GetGPUVirtualAddress());
        for (n, d) in dispatches.iter().enumerate() {
            list.SetComputeRoot32BitConstants(0, 4, d.constants.as_ptr().cast(), 0);
            list.Dispatch(d.groups[0], d.groups[1], d.groups[2]);
            list.ResourceBarrier(&[transition(
                &target,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            list.CopyBufferRegion(&back, bytes * n as u64, &target, 0, bytes);
            list.ResourceBarrier(&[transition(
                &target,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
        }
        list.Close()
            .map_err(|e| format!("closing the command list: {}", err(e)))?;
        queue.ExecuteCommandLists(&[Some(list.cast().map_err(err)?)]);
    }
    if let Err(why) = wait(device, &queue, &fence) {
        // (what the card may still be using is never released)
        std::mem::forget((
            source,
            target,
            back,
            allocator,
            list,
            queue,
            fence,
            pipeline.root.clone(),
            pipeline.state.clone(),
        ));
        return Err(why);
    }
    let all = read_back(&back, out_dwords * dispatches.len())?;
    Ok(all.chunks(out_dwords).map(<[u32]>::to_vec).collect())
}

/// The first `dwords` dwords of a read-back buffer the queue has finished writing.
pub fn read_back(back: &ID3D12Resource, dwords: usize) -> Result<Vec<u32>, String> {
    let mut at = std::ptr::null_mut();
    // SAFETY: `Map` gives the read-back buffer's bytes until `Unmap`: at least `dwords`
    // dwords, dword-aligned, copied out before `Unmap`. Nothing writes them now: the
    // queue's work has ended.
    unsafe {
        back.Map(0, None, Some(&mut at))
            .map_err(|e| format!("mapping the read-back: {}", err(e)))?;
        let all = std::slice::from_raw_parts(at.cast::<u32>(), dwords).to_vec();
        back.Unmap(0, None);
        Ok(all)
    }
}
