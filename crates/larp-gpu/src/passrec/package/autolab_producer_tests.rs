//! Produce an Autolab package from the canonical synthetic dispatch on the RX 6700 XT.
use super::event_copy_tests::{PackageFolder, committed, rx_6700_xt, submit_and_wait};
use super::*;
use crate::host::transition;
use viper_capture::{Package, d3d12};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;

const ROOT_BYTES: u64 = 64 << 10;
const OUTPUT_BYTES: u64 = 256;
const VIEWS: u32 = 16;
const CONSOLE: &str = "e266abe93049eb0b302f0d9dfee55f190dcafef836662ac1c238d5215b81a8d5";

fn buffer_desc(bytes: u64, uav: bool) -> D3D12_RESOURCE_DESC {
    let mut desc = crate::poolheap::buffer_desc(bytes);
    if !uav {
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
    }
    desc
}

#[test]
#[ignore = "requires an RX 6700 XT and VIPER_SYNTHETIC_SEED_PACKAGE"]
fn autolab_round_trip_captures_the_canonical_dispatch_on_rx_6700_xt() {
    let path = std::env::var_os("VIPER_SYNTHETIC_SEED_PACKAGE").expect("the synthetic seed path");
    let seed = Package::open(Path::new(&path)).expect("the canonical synthetic seed");
    let original = &seed.manifest;
    assert_eq!(original.program.hash, &CONSOLE[..16]);
    assert_eq!(original.translation.console.as_deref(), Some(CONSOLE));
    assert_eq!(
        original.capture.get("source").map(String::as_str),
        Some("synthetic")
    );
    assert_eq!(original.dispatch, Some([1, 1, 1]));
    assert_eq!(original.heap.size, VIEWS);
    assert_eq!(original.heap.views.len(), VIEWS as usize);
    assert_eq!(original.samplers.size, 0);
    assert_eq!(
        original.resources,
        [(ROOT_BYTES, false), (OUTPUT_BYTES, true)].map(|(bytes, uav)| Resource::Buffer {
            bytes,
            uav,
            ranges: vec![Span {
                offset: 0,
                bytes,
                blob: None,
            }],
        })
    );
    let [Argument::Constants(constants), first, second] = original.arguments.as_slice() else {
        panic!("the canonical root constants and two root views");
    };
    assert_eq!(constants.len(), 8);
    for argument in [first, second] {
        assert_eq!(
            *argument,
            Argument::View {
                resource: Some(0),
                offset: 0,
            }
        );
    }
    let dxil = seed.blob(&original.translation.dxil).expect("the seed DXIL");
    let console = seed.blob(CONSOLE).expect("the seed console program");
    let export = std::env::var_os("VIPER_TEST_CAPTURE_DIR").map(PathBuf::from);
    let folder = PackageFolder::new("autolab-producer", export.as_deref());

    // SAFETY: the list, heaps, descriptors and resources remain live through the fence.
    unsafe {
        let mut device = None;
        D3D12CreateDevice(&rx_6700_xt(), D3D_FEATURE_LEVEL_12_0, &mut device)
            .expect("an RX 6700 XT D3D12 device");
        let device: ID3D12Device = device.expect("the hardware device");
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .expect("a direct queue");
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .expect("a direct allocator");
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &allocator,
                None::<&ID3D12PipelineState>,
            )
            .expect("an open direct list");
        let host_list = HostList::from_d3d12(list.clone(), None).expect("a capture list");
        let fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .expect("a fence");

        let upload = committed(
            &device,
            D3D12_HEAP_TYPE_UPLOAD,
            &buffer_desc(ROOT_BYTES, false),
            D3D12_RESOURCE_STATE_GENERIC_READ,
        );
        let mut mapped = std::ptr::null_mut();
        upload
            .Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
            .expect("map zero upload");
        assert!(!mapped.is_null());
        std::ptr::write_bytes(mapped.cast::<u8>(), 0, ROOT_BYTES as usize);
        upload.Unmap(0, None);
        let input = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &buffer_desc(ROOT_BYTES, false),
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let output = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &buffer_desc(OUTPUT_BYTES, true),
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        list.CopyBufferRegion(&input, 0, &upload, 0, ROOT_BYTES);
        list.CopyBufferRegion(&output, 0, &upload, 0, OUTPUT_BYTES);
        list.ResourceBarrier(&[
            transition(
                &input,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            ),
            transition(
                &output,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            ),
        ]);

        let input_address = input.GetGPUVirtualAddress();
        let bound = Bound {
            roots: vec![
                Root::Constants(constants.clone()),
                Root::Srv(input_address),
                Root::Srv(input_address),
            ],
            words: Vec::new(),
            views: None,
            samplers: None,
            buffers: vec![(input.clone(), input_address, ROOT_BYTES)],
            draw: None,
        };
        let mut plan = Plan::default();
        let mut manifest = original.clone();
        manifest.resources.clear();
        manifest.outputs.clear();
        let (args, tables) = arguments(&mut plan, &manifest.root.parameters, &bound)
            .expect("plan root values");
        assert!(tables.is_empty());
        assert_eq!(args, original.arguments);
        manifest.arguments = args;

        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })
            .expect("the direct-indexed view heap");
        let first = heap.GetCPUDescriptorHandleForHeapStart().ptr;
        let step =
            device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        for (index, view) in manifest.heap.views.iter_mut().enumerate() {
            assert_eq!(view.slot as usize, index);
            assert!(matches!(
                view.view,
                View::UavBuffer {
                    resource: 1,
                    format: 0,
                    first: 0,
                    elements: 64,
                    stride: 0,
                    raw: true,
                }
            ));
            let desc = d3d12::uav_desc(&view.view).expect("canonical raw UAV");
            let at = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: first + index * step,
            };
            device.CreateUnorderedAccessView(&output, None::<&ID3D12Resource>, Some(&desc), at);
            view.view = view_of(
                &mut plan,
                view.slot,
                Noted::Uav(raw(Some(&output)), None, Some(desc)),
                vec![output.clone()],
                u32::MAX,
                0,
            )
            .expect("plan the live raw UAV");
        }
        let mut planned = plan.resources;
        rebase(&device, &mut manifest, &mut planned).expect("rebase the raw buffer views");
        assert_eq!(manifest.resources, original.resources);
        assert_eq!(manifest.heap, original.heap);
        let (mut copied, after, end) =
            layout(&device, &planned, &manifest).expect("layout the capture");
        let readback = committed(
            &device,
            D3D12_HEAP_TYPE_READBACK,
            &buffer_desc(end, false),
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        record_copies(
            &device,
            &host_list,
            &planned,
            &manifest,
            &copied.iter().map(Some).collect::<Vec<_>>(),
            (&readback, None),
        )
        .expect("record the production inputs");

        let serialized = d3d12::serialize_root(&manifest.root)
            .expect("serialize the canonical root signature");
        let root: ID3D12RootSignature = device
            .CreateRootSignature(0, &serialized)
            .expect("the canonical root signature");
        let pipeline: ID3D12PipelineState = device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: dxil.as_ptr().cast(),
                    BytecodeLength: dxil.len(),
                },
                ..Default::default()
            })
            .expect("the canonical DXIL pipeline");
        list.ResourceBarrier(&[
            transition(
                &input,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            ),
            transition(
                &output,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            ),
        ]);
        list.SetDescriptorHeaps(&[Some(heap.clone())]);
        list.SetComputeRootSignature(&root);
        list.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        list.SetComputeRootShaderResourceView(1, input_address);
        list.SetComputeRootShaderResourceView(2, input_address);
        list.SetPipelineState(&pipeline);
        list.Dispatch(1, 1, 1);
        list.ResourceBarrier(&[transition(
            &output,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        record_copies(
            &device,
            &host_list,
            &planned,
            &manifest,
            &after.iter().map(Option::as_ref).collect::<Vec<_>>(),
            (&readback, None),
        )
        .expect("record the production output");
        mark_outputs(&mut copied, &after);
        submit_and_wait(&queue, &list, &fence, 1);
        device.GetDeviceRemovedReason().expect("the GPU remains available");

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
            dxil,
            console,
            partner: None,
            deferred_depth: Vec::new(),
            indirect: None,
            gameplay: None,
            feedback: None,
        };
        let written = finish_package(&folder.path, pending).expect("write the real capture package");
        let reopened = Package::open(&folder.path).expect("open and validate the captured package");
        assert_eq!(reopened.manifest, written);
        assert_eq!(reopened.manifest.outputs, original.outputs);
        assert_eq!(reopened.manifest.translation, original.translation);
        assert_eq!(reopened.manifest.resources, original.resources);
        if export.is_some() {
            eprintln!("synthetic package: {}", folder.path.display());
        }
    }
}
