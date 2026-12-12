//! Exercise the capture planner and GPU copies with real D3D12 buffer views.
use super::event_copy_tests::{PackageFolder, committed, submit_and_wait, warp};
use super::*;
use crate::host::{compile, transition};
use viper_capture::{Package, RootLayout};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32G32_UINT, DXGI_FORMAT_UNKNOWN,
};
use windows::core::s;

const BASE: u64 = 64 << 10;
const CBV_AT: u64 = 0x700;
const ROOT_CBV_AT: u64 = 0x900;
const ROOT_SRV_AT: u64 = 0xb00;
const ROOT_UAV_AT: u64 = 0xc00;
const LENGTH: u64 = BASE + 0x1000;
const OUTPUT: u32 = 0x183a_750d;

fn device() -> ID3D12Device {
    let mut device = None;
    // SAFETY: the WARP adapter and out pointer are live for the call.
    unsafe { D3D12CreateDevice(&warp(), D3D_FEATURE_LEVEL_12_0, &mut device) }
        .expect("a WARP device");
    device.expect("the device")
}

fn buffer(
    device: &ID3D12Device,
    bytes: u64,
    heap: D3D12_HEAP_TYPE,
    state: D3D12_RESOURCE_STATES,
) -> ID3D12Resource {
    let mut desc = crate::poolheap::buffer_desc(bytes);
    if heap != D3D12_HEAP_TYPE_DEFAULT {
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
    }
    committed(device, heap, &desc, state)
}

fn descriptor_heap(device: &ID3D12Device, count: u32) -> ID3D12DescriptorHeap {
    // SAFETY: a valid description with no borrowed storage.
    unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: count,
            ..Default::default()
        })
    }
    .expect("a view heap")
}

fn buffer_views(
    device: &ID3D12Device,
    resource: &ID3D12Resource,
    plan: &mut Plan,
) -> Vec<HeapView> {
    let heap = descriptor_heap(device, 10);
    // SAFETY: this test exclusively owns the ten slots being written.
    unsafe {
        let start = heap.GetCPUDescriptorHandleForHeapStart().ptr;
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
            as usize;
        let at = |slot| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: start + slot as usize * step,
        };
        let raw_resource = resource.as_raw() as usize;
        let mut views = Vec::new();
        let mut add = |note, live| {
            let slot = views.len() as u32;
            let live = if live {
                vec![resource.clone()]
            } else {
                Vec::new()
            };
            let view = view_of(plan, slot, note, live, u32::MAX, 0).expect("a described view");
            views.push(HeapView { slot, view });
        };
        for (i, (format, stride, element, raw)) in [
            (DXGI_FORMAT_R32_TYPELESS, 0, 4, true),
            (DXGI_FORMAT_UNKNOWN, 16, 16, false),
            (DXGI_FORMAT_R32G32_UINT, 0, 8, false),
        ]
        .into_iter()
        .enumerate()
        {
            let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV {
                        FirstElement: (BASE + (i as u64 + 1) * 0x100) / element,
                        NumElements: 2,
                        StructureByteStride: stride,
                        Flags: if raw {
                            D3D12_BUFFER_SRV_FLAG_RAW
                        } else {
                            D3D12_BUFFER_SRV_FLAG_NONE
                        },
                    },
                },
            };
            let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV {
                        FirstElement: (BASE + (i as u64 + 4) * 0x100) / element,
                        NumElements: 2,
                        StructureByteStride: stride,
                        Flags: if raw {
                            D3D12_BUFFER_UAV_FLAG_RAW
                        } else {
                            D3D12_BUFFER_UAV_FLAG_NONE
                        },
                        ..Default::default()
                    },
                },
            };
            device.CreateShaderResourceView(resource, Some(&srv), at((i * 2) as u32));
            device.CreateUnorderedAccessView(
                resource,
                None::<&ID3D12Resource>,
                Some(&uav),
                at((i * 2 + 1) as u32),
            );
            add(Noted::Srv(raw_resource, None, Some(srv)), true);
            add(Noted::Uav(raw_resource, None, Some(uav)), true);

            if i == 2 {
                let mut null_srv = srv;
                null_srv.Anonymous.Buffer.FirstElement = 0;
                let mut null_uav = uav;
                null_uav.Anonymous.Buffer.FirstElement = 0;
                device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&null_srv), at(6));
                device.CreateUnorderedAccessView(
                    None::<&ID3D12Resource>,
                    None::<&ID3D12Resource>,
                    Some(&null_uav),
                    at(7),
                );
                add(Noted::Srv(0, None, Some(null_srv)), false);
                add(Noted::Uav(0, None, Some(null_uav)), false);
            }
        }
        let cbv = D3D12_CONSTANT_BUFFER_VIEW_DESC {
            BufferLocation: resource.GetGPUVirtualAddress() + BASE + CBV_AT,
            SizeInBytes: 256,
        };
        device.CreateConstantBufferView(Some(&cbv), at(8));
        device.CreateConstantBufferView(None, at(9));
        add(
            Noted::Cbv(raw_resource, BASE + CBV_AT, cbv.SizeInBytes),
            true,
        );
        add(Noted::NullCbv, false);
        views
    }
}

fn binding_manifest(device: &ID3D12Device, resource: &ID3D12Resource, plan: &mut Plan) -> Manifest {
    let views = buffer_views(device, resource, plan);
    // SAFETY: the fixture holds the live committed buffer.
    let gpu = unsafe { resource.GetGPUVirtualAddress() } + BASE;
    let parameters = vec![
        Parameter::Constants {
            register: 0,
            space: 0,
            count: 2,
        },
        Parameter::Cbv {
            register: 1,
            space: 0,
            flags: 0,
        },
        Parameter::Srv {
            register: 0,
            space: 0,
            flags: 0,
        },
        Parameter::Uav {
            register: 0,
            space: 0,
            flags: 0,
        },
        Parameter::Srv {
            register: 1,
            space: 0,
            flags: 0,
        },
    ];
    let bound = Bound {
        roots: vec![
            Root::Constants(vec![17, 91]),
            Root::Cbv(gpu + ROOT_CBV_AT),
            Root::Srv(gpu + ROOT_SRV_AT),
            Root::Uav(gpu + ROOT_UAV_AT),
            Root::Srv(0),
        ],
        words: Vec::new(),
        views: None,
        samplers: None,
        draw: None,
        buffers: vec![
            (resource.clone(), gpu + ROOT_CBV_AT, 256),
            (resource.clone(), gpu + ROOT_SRV_AT + 8, 24),
            (resource.clone(), gpu + ROOT_UAV_AT, 16),
        ],
    };
    let (arguments, tables) = arguments(plan, &parameters, &bound).expect("known root arguments");
    assert!(tables.is_empty());
    Manifest {
        schema: SCHEMA.to_owned(),
        program: Program {
            hash: "2123456789abcdef".to_owned(),
            stage: "compute".to_owned(),
        },
        translation: Translation {
            settings: Default::default(),
            settings_digest: String::new(),
            translator: String::new(),
            diagnostics: false,
            interface: None,
            dxil: String::new(),
            console: None,
        },
        root: RootLayout {
            flags: 0,
            parameters,
            static_samplers: Vec::new(),
            visibility: Vec::new(),
        },
        resources: Vec::new(),
        heap: ViewHeap { size: 10, views },
        samplers: SamplerHeap {
            size: 0,
            samplers: Vec::new(),
        },
        arguments,
        dispatch: Some([1, 1, 1]),
        draw: None,
        outputs: Vec::new(),
        capture: Default::default(),
    }
}

fn assert_buffer_package(p: &Package, initial: &[u8]) {
    let m = &p.manifest;
    let [Resource::Buffer { bytes, uav, ranges }] = m.resources.as_slice() else {
        panic!("all the views should refer to a single captured buffer");
    };
    assert!(*uav);
    assert_eq!(*bytes, ROOT_UAV_AT + 16);
    let extents = [
        (0x100, 8),
        (0x200, 32),
        (0x300, 16),
        (0x400, 8),
        (0x500, 32),
        (0x600, 16),
        (CBV_AT, 256),
        (ROOT_CBV_AT, 256),
        (ROOT_SRV_AT, 32),
        (ROOT_UAV_AT, 16),
    ];
    assert_eq!(
        ranges
            .iter()
            .map(|s| (s.offset, s.bytes))
            .collect::<Vec<_>>(),
        extents
    );
    for range in ranges {
        let at = (BASE + range.offset) as usize;
        let bytes = p
            .blob(range.blob.as_deref().expect("a nonzero input blob"))
            .expect("read a blob");
        assert_eq!(bytes, initial[at..at + range.bytes as usize]);
    }
    let views = &m.heap.views;
    for (i, (element, read_at, write_at)) in
        [(4, 0x100, 0x400), (16, 0x200, 0x500), (8, 0x300, 0x600)]
            .into_iter()
            .enumerate()
    {
        assert_eq!(
            views[i * 2].view.buffer_bytes(),
            Some((element, read_at, 2 * element))
        );
        assert_eq!(
            views[i * 2 + 1].view.buffer_bytes(),
            Some((element, write_at, 2 * element))
        );
        assert!(!views[i * 2].view.writes());
        assert!(views[i * 2 + 1].view.writes());
    }
    assert_eq!(
        views[6].view,
        View::NullSrv {
            dimension: ViewDimension::Buffer,
            format: DXGI_FORMAT_R32G32_UINT.0 as u32,
            raw: false
        }
    );
    assert_eq!(
        views[7].view,
        View::NullUav {
            dimension: ViewDimension::Buffer,
            format: DXGI_FORMAT_R32G32_UINT.0 as u32,
            raw: false
        }
    );
    assert_eq!(
        views[8].view,
        View::Cbv {
            resource: 0,
            offset: CBV_AT,
            bytes: 256
        }
    );
    assert_eq!(views[9].view, View::NullCbv);
    assert_eq!(
        m.arguments,
        vec![
            Argument::Constants(vec![17, 91]),
            Argument::View {
                resource: Some(0),
                offset: ROOT_CBV_AT
            },
            Argument::View {
                resource: Some(0),
                offset: ROOT_SRV_AT
            },
            Argument::View {
                resource: Some(0),
                offset: ROOT_UAV_AT
            },
            Argument::View {
                resource: None,
                offset: 0
            },
        ]
    );
    let mut expected = initial.to_vec();
    let output_at = (BASE + ROOT_UAV_AT) as usize;
    expected[output_at..output_at + 4].copy_from_slice(&OUTPUT.to_le_bytes());
    assert_eq!(m.outputs.len(), 1);
    assert_eq!(m.outputs[0].resource, 0);
    assert_eq!(
        m.outputs[0].hash,
        viper_capture::output_hash(extents.into_iter().map(|(at, len)| {
            let start = (BASE + at) as usize;
            &expected[start..start + len as usize]
        }))
    );
}

#[test]
fn buffer_bindings_keep_their_rebased_extents_and_gpu_output() {
    // SAFETY: the device, list, buffers and pipeline stay live until the fence completes.
    unsafe {
        let device = device();
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .expect("a direct queue");
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .expect("an allocator");
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &allocator,
                None::<&ID3D12PipelineState>,
            )
            .expect("a direct list");
        let host_list = HostList::from_d3d12(list.clone(), None).expect("a capture list");
        let resource = buffer(
            &device,
            LENGTH,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let upload = buffer(
            &device,
            LENGTH,
            D3D12_HEAP_TYPE_UPLOAD,
            D3D12_RESOURCE_STATE_GENERIC_READ,
        );
        let initial: Vec<u8> = (0..LENGTH)
            .map(|i| ((i * 17 + (i >> 8) * 31) % 253 + 1) as u8)
            .collect();
        let mut mapped = std::ptr::null_mut();
        upload
            .Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
            .expect("map upload");
        std::ptr::copy_nonoverlapping(initial.as_ptr(), mapped.cast(), initial.len());
        upload.Unmap(0, None);
        list.CopyBufferRegion(&resource, 0, &upload, 0, LENGTH);
        list.ResourceBarrier(&[transition(
            &resource,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);

        let mut plan = Plan::default();
        let mut manifest = binding_manifest(&device, &resource, &mut plan);
        let mut planned = plan.resources;
        rebase(&device, &mut manifest, &mut planned).expect("rebase the buffer");
        assert_eq!(planned[0].base, BASE);
        let (mut copied, after, end) =
            layout(&device, &planned, &manifest).expect("layout the capture");
        let readback = buffer(
            &device,
            end,
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let before: Vec<_> = copied.iter().map(Some).collect();
        record_copies(
            &device,
            &host_list,
            &planned,
            &manifest,
            &before,
            (&readback, None),
        )
        .expect("record input extents");

        let shader = compile(
            "RWByteAddressBuffer output : register(u0); [numthreads(1,1,1)] void main() { output.Store(0, 0x183a750d); }",
            s!("main"), s!("cs_5_0"),
        ).expect("compile the test shader");
        let serialized =
            viper_capture::d3d12::serialize_root(&manifest.root).expect("serialize the bindings");
        let root: ID3D12RootSignature = device
            .CreateRootSignature(0, &serialized)
            .expect("a root signature");
        let pipeline: ID3D12PipelineState = device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: shader.as_ptr().cast(),
                    BytecodeLength: shader.len(),
                },
                ..Default::default()
            })
            .expect("a compute pipeline");
        list.SetPipelineState(&pipeline);
        list.SetComputeRootSignature(&root);
        list.ResourceBarrier(&[transition(
            &resource,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);
        list.SetComputeRootUnorderedAccessView(
            3,
            resource.GetGPUVirtualAddress() + BASE + ROOT_UAV_AT,
        );
        list.Dispatch(1, 1, 1);
        list.ResourceBarrier(&[transition(
            &resource,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        let outputs: Vec<_> = after.iter().map(Option::as_ref).collect();
        record_copies(
            &device,
            &host_list,
            &planned,
            &manifest,
            &outputs,
            (&readback, None),
        )
        .expect("record the output extents");
        mark_outputs(&mut copied, &after);
        let fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .expect("a fence");
        submit_and_wait(&queue, &list, &fence, 1);
        device
            .GetDeviceRemovedReason()
            .expect("the GPU remains available");

        let folder = PackageFolder::new("buffer-bindings", None);
        let pending = Pending {
            id: 1,
            list: host_list.id(),
            ordinal: Some(1),
            frame: 0,
            readback,
            manifest,
            copied,
            after,
            planned: Arc::new(planned),
            dxil: shader,
            console: Vec::new(),
            partner: None,
            deferred_depth: Vec::new(),
            indirect: None,
            gameplay: None,
            feedback: None,
        };
        let written = finish_package(&folder.path, pending).expect("write the production capture");
        let package = Package::open(&folder.path).expect("reopen the capture");
        assert_eq!(package.manifest, written);
        assert_buffer_package(&package, &initial);
    }
}

#[test]
fn a_rewritten_descriptor_cannot_resolve_to_the_old_buffer() {
    let device = device();
    let a = buffer(
        &device,
        64,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_STATE_COMMON,
    );
    let b = buffer(
        &device,
        64,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_STATE_COMMON,
    );
    let heap = descriptor_heap(&device, 1);
    let desc = viper_capture::d3d12::srv_desc(&View::SrvBuffer {
        resource: 0,
        format: 0,
        first: 0,
        elements: 16,
        stride: 0,
        raw: true,
    })
    .expect("a raw SRV");
    // SAFETY: both resources are live and the fixture exclusively owns this heap slot.
    unsafe {
        let slot = heap.GetCPUDescriptorHandleForHeapStart();
        device.CreateShaderResourceView(&a, Some(&desc), slot);
        device.CreateShaderResourceView(&b, Some(&desc), slot);
    }
    let mut plan = Plan::default();
    let stale = Noted::Srv(a.as_raw() as usize, None, Some(desc));
    assert!(
        view_of(&mut plan, 0, stale, vec![b.clone()], u32::MAX, 0)
            .is_err_and(|e| e.contains("last noted write"))
    );
    assert!(plan.resources.is_empty());
    let current = Noted::Srv(b.as_raw() as usize, None, Some(desc));
    let view = view_of(&mut plan, 0, current, vec![b.clone()], u32::MAX, 0)
        .expect("the replacement buffer");
    assert_eq!(view.resource(), Some(0));
    assert_eq!(plan.resources[0].resource.as_raw(), b.as_raw());
}
