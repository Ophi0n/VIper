//! Capture the initial and final bytes of a title UAV through the producer.
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use viper_capture::{Range, RangeKind, RootLayout};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_UINT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::core::Interface;

use crate::barriers::{
    ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS,
    LAYOUT_COMMON, LAYOUT_UNORDERED_ACCESS, around, record_textures,
};
use crate::host::{HostList, root_signature_from_params, transition};
use crate::resource::{HostTexture, TextureSubmission};

use super::event_copy_tests::{
    PackageFolder, committed, compile_fixture_shader, rx_6700_xt, submit_and_wait,
    upload_subresource, warp,
};
use super::{
    Argument, HeapView, Manifest, Noted, Parameter, Pending, Plan, Program, Resource, SCHEMA,
    SamplerHeap, Translation, ViewHeap,
};

const INITIAL: [u32; 4] = [13, 29, 55, 101];
const INPUT: [u32; 4] = [11, 23, 47, 97];
const EXPECTED: [u32; 4] = [50, 110, 212, 400];
const DEPTH_INPUT: [u32; 4] = [
    0.125f32.to_bits(),
    0.25f32.to_bits(),
    0.5f32.to_bits(),
    0.75f32.to_bits(),
];
const DEPTH_EXPECTED: [u32; 4] = [55, 119, 229, 399];
const SUBRESOURCE: [u32; 6] = [0; 6];
const UAV_USE: u32 = D3D12_RESOURCE_STATE_UNORDERED_ACCESS.0 as u32;
const GENERIC_READ: u32 = D3D12_BARRIER_LAYOUT_GENERIC_READ.0 as u32;
const SPLIT: u32 = D3D12_BARRIER_SYNC_SPLIT.0 as u32;
const NO_ACCESS: u32 = D3D12_BARRIER_ACCESS_NO_ACCESS.0 as u32;
const SHADER: &str = "
    RWTexture2D<uint> target : register(u0);
    Texture2D<uint> source : register(t0);

    [numthreads(2, 2, 1)]
    void main(uint3 id : SV_DispatchThreadID) {
        uint2 xy = id.xy;
        target[xy] = target[xy] * 3 + source.Load(int3(xy, 0));
    }
";
const DEPTH_SHADER: &str = "
    RWTexture2D<uint> target : register(u0);
    Texture2D<float> source : register(t0);

    [numthreads(2, 2, 1)]
    void main(uint3 id : SV_DispatchThreadID) {
        uint2 xy = id.xy;
        target[xy] = target[xy] * 3 + uint(source.Load(int3(xy, 0)) * 128.0);
    }
";

#[derive(Clone, Copy)]
enum Source {
    Color,
    LegacyColor,
    Depth,
    DeferredDepth,
}

#[test]
fn a_title_uav_captures_texels_before_and_after_a_dispatch() {
    assert_title_texture_capture(&warp(), Source::Color, None);
}

#[test]
fn a_legacy_title_srv_is_copied_and_restored_on_the_same_queue() {
    assert_title_texture_capture(&warp(), Source::LegacyColor, None);
}

#[test]
fn a_depth_srv_captures_texels_read_by_compute() {
    assert_title_texture_capture(&warp(), Source::Depth, None);
}

#[test]
fn a_depth_prelude_captures_texels_from_the_enqueued_producer() {
    assert_title_texture_capture(&warp(), Source::DeferredDepth, None);
}

#[test]
#[ignore = "requires a Radeon RX 6700 XT"]
fn title_textures_capture_on_rx_6700_xt() {
    let adapter = rx_6700_xt();
    let dir = std::env::var_os("VIPER_TEST_CAPTURE_DIR")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    let dxc = dir.as_ref().map(|_| {
        std::env::var_os("LARP_TEST_DXC")
            .filter(|p| !p.is_empty())
            .expect(
                "set LARP_TEST_DXC to the installed HLSL compiler when exporting a replay package",
            )
    });
    let export = dir.as_deref().zip(dxc.as_deref());
    assert_title_texture_capture(&adapter, Source::Color, export);
    assert_title_texture_capture(&adapter, Source::LegacyColor, export);
    assert_title_texture_capture(&adapter, Source::Depth, export);
    assert_title_texture_capture(&adapter, Source::DeferredDepth, export);
}

fn assert_title_texture_capture(
    adapter: &IDXGIAdapter,
    source_kind: Source,
    export: Option<(&Path, &OsStr)>,
) {
    let legacy_source = matches!(source_kind, Source::LegacyColor);
    let deferred_source = matches!(source_kind, Source::DeferredDepth);
    let depth_source = matches!(source_kind, Source::Depth | Source::DeferredDepth);
    // SAFETY: all interfaces and descriptors remain live for their calls, and all
    // resources, descriptor heaps and the allocator remain live through the fence.
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a D3D12 device");
        let device = device.expect("the D3D12 device");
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
            .expect("a direct list");
        let fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .expect("a fence");
        let host_list = HostList::from_d3d12(list.clone(), None).expect("a capture list");

        let texture_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 2,
            Height: 2,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32_UINT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let texture = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &texture_desc,
            D3D12_RESOURCE_STATE_COMMON,
        );
        let owner = HostTexture::capture_title_fixture(texture.clone(), LAYOUT_COMMON);
        assert_eq!(owner.shape(), [1, 1, 1]);
        assert_eq!(host_list.layout_of_now(&owner, 0), Some(LAYOUT_COMMON));
        let (upload, footprint) = texture_upload(&device, &texture_desc, &INITIAL);
        let to_uav = upload_enhanced(
            &list,
            &texture,
            (&upload, footprint),
            (LAYOUT_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS),
        );
        // Record the same change in the list's title layout ledger. The owner
        // still reports COMMON until this list is submitted.
        host_list.stated(&owner, &to_uav, true, false);
        host_list.uses(std::ptr::null(), &owner, UAV_USE);
        assert_eq!(
            host_list.layout_of_now(&owner, 0),
            Some(LAYOUT_UNORDERED_ACCESS)
        );
        assert_eq!(host_list.last_use(&owner), Some(UAV_USE));
        let (source, source_upload, depth_layout) =
            source_texture(&device, &host_list, texture_desc, source_kind);
        if depth_source {
            host_list.uses(
                std::ptr::null(),
                &source,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 as u32,
            );
            assert_eq!(host_list.last_use(&source), Some(crate::host::TEXTURE_READ));
        } else {
            assert_eq!(host_list.last_use(&source), None);
        }

        let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV::default(),
            },
        };
        let views: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })
            .expect("a shader-visible descriptor heap");
        device.CreateUnorderedAccessView(
            &texture,
            None::<&ID3D12Resource>,
            Some(&uav),
            views.GetCPUDescriptorHandleForHeapStart(),
        );
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: if depth_source {
                DXGI_FORMAT_R32_FLOAT
            } else {
                DXGI_FORMAT_R32_UINT
            },
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        let stride =
            device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        let mut srv_at = views.GetCPUDescriptorHandleForHeapStart();
        srv_at.ptr += stride as usize;
        device.CreateShaderResourceView(&source.texture, Some(&srv), srv_at);
        let mut plan = Plan::default();
        let view = super::view_of(
            &mut plan,
            0,
            Noted::Uav(
                texture.as_raw() as usize,
                Some(Arc::downgrade(&owner)),
                Some(uav),
            ),
            vec![texture.clone()],
            u32::MAX,
            0,
        )
        .expect("plan the title's exact live UAV");
        let input = super::view_of(
            &mut plan,
            1,
            Noted::Srv(
                source.texture.as_raw() as usize,
                Some(Arc::downgrade(&source)),
                Some(srv),
            ),
            vec![source.texture.clone()],
            u32::MAX,
            0,
        )
        .expect("plan the title's exact live SRV");
        let mut manifest = manifest(view, input);
        let mut planned = plan.resources;
        super::rebase(&device, &mut manifest, &mut planned).expect("describe the texture");
        let (mut copied, after, end) =
            super::layout(&device, &planned, &manifest).expect("place the before and after copies");
        let mut readback_desc = crate::poolheap::buffer_desc(end);
        readback_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let readback = committed(
            &device,
            D3D12_HEAP_TYPE_READBACK,
            &readback_desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );

        let before = copied.iter().map(Some).collect::<Vec<_>>();
        if legacy_source {
            let refused = super::record_copies_on(
                &device,
                &host_list,
                &planned,
                &manifest,
                &before,
                (&readback, None),
                false,
            )
            .expect_err("a legacy input needs a single host graphics queue");
            assert!(refused.contains("single host graphics queue"));
        }
        let record = |copies: &[Option<&super::Copied>]| {
            if legacy_source {
                super::record_copies_on(
                    &device,
                    &host_list,
                    &planned,
                    &manifest,
                    copies,
                    (&readback, None),
                    true,
                )
            } else {
                super::record_copies(
                    &device,
                    &host_list,
                    &planned,
                    &manifest,
                    copies,
                    (&readback, None),
                )
            }
        };
        // Change just the proof supplied to the producer. No split barriers
        // are sent to the device by this refusal check.
        let mut begin = to_uav;
        begin.sync[1] = SPLIT;
        host_list.stated(&owner, &begin, true, false);
        let refused = record(&before).expect_err("a pending transition forbids copying a used UAV");
        assert!(refused.contains("pending split barrier"));
        let mut end = to_uav;
        end.sync[0] = SPLIT;
        host_list.stated(&owner, &end, true, false);
        assert_eq!(
            host_list.capture_layouts_declared(&owner, 1),
            Ok(Some(vec![LAYOUT_UNORDERED_ACCESS]))
        );

        if legacy_source {
            let [_, mut inactive] =
                around(&source.texture, SUBRESOURCE, GENERIC_READ, ACCESS_COPY_DEST);
            let mut active = inactive;
            inactive.sync[1] = 0;
            inactive.access[1] = NO_ACCESS;
            host_list.stated(&source, &inactive, false, false);
            let refused =
                record(&before).expect_err("an inactive subresource forbids the legacy fallback");
            assert!(refused.contains("inaccessible subresource"));
            active.sync[0] = 0;
            active.access[0] = NO_ACCESS;
            host_list.stated(&source, &active, false, false);
        } else if let Some(depth_layout) = depth_layout {
            let refused =
                record(&before).expect_err("a depth SRV needs exact layouts in this list");
            assert!(refused.contains("depth read without in-list layouts"));
            host_list.stated(&source, &depth_layout, false, false);
            assert_eq!(
                host_list.capture_layouts_declared(&source, 1),
                Ok(Some(vec![GENERIC_READ]))
            );
        } else if deferred_source {
            let refused = record(&before).expect_err("the inline copy lacks a depth declaration");
            assert!(refused.contains("depth read without in-list layouts"));
            assert_eq!(host_list.capture_layouts_declared(&source, 1), Ok(None));
        } else {
            assert_partial_layout_refusal(&device, &host_list, texture_desc);
        }
        let deferred_depth = super::prelude::recording_candidates(
            &host_list,
            &planned,
            &copied,
            &super::Call::Groups([1, 1, 1]),
        )
        .expect("classify the source under the real capture guard");
        if deferred_source {
            assert_eq!(deferred_depth, [1]);
        } else {
            assert!(deferred_depth.is_empty());
        }
        let before = before
            .into_iter()
            .enumerate()
            .map(|(i, copied)| {
                if deferred_depth.contains(&i) {
                    None
                } else {
                    copied
                }
            })
            .collect::<Vec<_>>();
        record(&before).expect("copy the input texels and restore both layouts");
        let mode = match source_kind {
            Source::Color => "title-uav",
            Source::LegacyColor => "title-legacy-srv",
            Source::Depth => "title-depth-srv",
            Source::DeferredDepth => "title-depth-prelude",
        };
        let temporary = PackageFolder::new(mode, None);
        let hlsl = if depth_source { DEPTH_SHADER } else { SHADER };
        let shader = compile_fixture_shader(hlsl, &temporary, export.map(|(_, dxc)| dxc));
        if export.is_some() {
            viper_capture::bindings::check(&shader, &manifest.root)
                .expect("replayable DXIL bindings");
        }
        let (root, pipeline) = pipeline(&device, &shader);
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&root);
        list.SetComputeRootDescriptorTable(0, views.GetGPUDescriptorHandleForHeapStart());
        let mut srv_gpu = views.GetGPUDescriptorHandleForHeapStart();
        srv_gpu.ptr += u64::from(stride);
        list.SetComputeRootDescriptorTable(1, srv_gpu);
        list.SetPipelineState(&pipeline);
        list.Dispatch(1, 1, 1);
        record(&after.iter().map(Option::as_ref).collect::<Vec<_>>())
            .expect("copy the written UAV texels");
        super::mark_outputs(&mut copied, &after);
        let exported = export.map(|(dir, _)| PackageFolder::new(mode, Some(dir)));
        let folder = exported.as_ref().unwrap_or(&temporary);
        let pending = Pending {
            id: super::NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            list: host_list.id(),
            ordinal: (!deferred_source).then_some(1),
            frame: 0,
            readback,
            manifest,
            copied,
            after,
            planned: Arc::new(planned),
            dxil: shader,
            console: Vec::new(),
            partner: None,
            deferred_depth,
            indirect: None,
            gameplay: None,
            feedback: None,
        };
        let pending = if deferred_source {
            submit_deferred_depth(
                &device, &queue, &fence, &host_list, &source, &source_upload, pending,
            )
        } else {
            submit_and_wait(&queue, &list, &fence, 1);
            pending
        };
        device
            .GetDeviceRemovedReason()
            .expect("the D3D12 device remains available");
        drop((upload, source_upload));

        let written = super::finish_package(&folder.path, pending).expect("write the UAV package");
        let package = viper_capture::Package::open(&folder.path).expect("open the UAV package");
        assert_eq!(package.manifest, written);
        assert_texels(&package, depth_source);
        if exported.is_some() {
            eprintln!("synthetic package: {}", folder.path.display());
        }
    }
}

fn submit_deferred_depth(
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    fence: &ID3D12Fence,
    consumer: &HostList,
    source: &Arc<HostTexture>,
    upload: &ID3D12Resource,
    pending: Pending,
) -> Pending {
    use crate::queues::{COMPUTE, GRAPHICS};

    assert!(matches!(consumer.capture_layouts_before(source, 1, GRAPHICS, 0, &[]),
        Err(why) if why.contains("no enqueued layout")));

    // SAFETY: the two side lists' allocators, the upload, and the pending capture's
    // resources stay live through the final fence. Both queues are direct.
    unsafe {
        consumer
            .list
            .Close()
            .expect("close the consumer recorded first");
        let open = || {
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
                .expect("a direct list");
            (allocator, list)
        };

        let (_producer_allocator, producer_list) = open();
        let producer =
            HostList::from_d3d12(producer_list.clone(), None).expect("the producer list");
        let desc = source.texture.GetDesc();
        let (footprints, _) = super::footprints(device, &desc, 0).expect("the depth footprint");
        let [(footprint, _, _)] = footprints.as_slice() else {
            panic!("a single depth subresource");
        };
        let to_read = upload_enhanced(
            &producer_list,
            &source.texture,
            (upload, *footprint),
            (GENERIC_READ, ACCESS_SHADER_RESOURCE | ACCESS_COPY_SOURCE),
        );
        producer.stated(source, &to_read, false, false);
        producer_list
            .Close()
            .expect("close the producer recorded second");
        queue.ExecuteCommandLists(&[Some(producer_list.cast().expect("a base producer list"))]);
        queue.Signal(fence, 1).expect("signal the enqueued producer");
        producer.publish_capture_layouts(TextureSubmission {
            submission: 1,
            list_index: 0,
            queue: GRAPHICS,
            fence: 1,
        });
        assert!(matches!(consumer.capture_layouts_before(source, 1, COMPUTE, 0, &[]),
            Err(why) if why.contains("another host queue")));
        let consumer_queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .expect("another direct queue");
        let consumer_fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .expect("the consumer fence");
        consumer_queue.Wait(fence, 1).expect("order the producer before the second queue");

        // Only this test's package enters the queue. No writer is started, and the
        // guard removes it even when an assertion fails before it can be reclaimed.
        let pending_id = PendingGuard(pending.id);
        super::lock(&super::PENDING).push(pending);
        let prepared = super::prelude::prepare_prelude(consumer, device, COMPUTE, &[], || Ok(1))
            .expect("prepare a capture from the enqueued depth declaration");
        let (_prelude_allocator, prelude) = open();
        prepared
            .record(&prelude)
            .expect("record the real deferred depth readback");
        prelude.Close().expect("close the capture prelude");
        prepared.finish(Ok(()));
        consumer_queue.ExecuteCommandLists(&[
            Some(prelude.cast().expect("a base prelude list")),
            Some(consumer.list.cast().expect("a base consumer list")),
        ]);
        consumer_queue.Signal(&consumer_fence, 2).expect("signal the prelude and dispatch");
        consumer_fence
            .SetEventOnCompletion(2, windows::Win32::Foundation::HANDLE::default())
            .expect("wait for the captured dispatch");
        let mut pending = super::lock(&super::PENDING);
        let position = pending
            .iter()
            .position(|p| p.id == pending_id.0)
            .expect("find our pending capture after the fence");
        let mut captured = pending.remove(position);
        assert!(captured.deferred_depth.is_empty());
        captured.ordinal = Some(2);
        captured
    }
}

struct PendingGuard(u64);

impl Drop for PendingGuard {
    fn drop(&mut self) {
        super::lock(&super::PENDING).retain(|p| p.id != self.0);
    }
}

fn source_texture(
    device: &ID3D12Device,
    list: &HostList,
    mut desc: D3D12_RESOURCE_DESC,
    kind: Source,
) -> (
    Arc<HostTexture>,
    ID3D12Resource,
    Option<crate::barriers::Texture>,
) {
    let legacy = matches!(kind, Source::LegacyColor);
    let depth = matches!(kind, Source::Depth | Source::DeferredDepth);
    desc.Flags = D3D12_RESOURCE_FLAG_NONE;
    if depth {
        desc.Format = DXGI_FORMAT_R32_TYPELESS;
        desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    }
    let initial = if legacy {
        D3D12_RESOURCE_STATE_COPY_DEST
    } else {
        D3D12_RESOURCE_STATE_COMMON
    };
    let texture = committed(device, D3D12_HEAP_TYPE_DEFAULT, &desc, initial);
    let input = if depth { &DEPTH_INPUT } else { &INPUT };
    let (upload, footprint) = texture_upload(device, &desc, input);
    if matches!(kind, Source::DeferredDepth) {
        return (
            HostTexture::capture_title_fixture(texture, LAYOUT_COMMON),
            upload,
            None,
        );
    }
    let (owner, depth_layout) = if legacy {
        let rest = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        upload_subresource(&list.list, &texture, &upload, footprint, 0);
        // SAFETY: the upload ended in COPY_DEST and both resources live through submission.
        unsafe {
            list.list
                .ResourceBarrier(&[transition(&texture, initial, rest)])
        };
        (
            HostTexture::loaded_capture_fixture(texture, rest.0 as u32),
            None,
        )
    } else {
        let to_read = upload_enhanced(
            &list.list,
            &texture,
            (&upload, footprint),
            (GENERIC_READ, ACCESS_SHADER_RESOURCE | ACCESS_COPY_SOURCE),
        );
        let owner = HostTexture::capture_title_fixture(texture, LAYOUT_COMMON);
        if depth {
            // The caller first checks the producer's refusal with just the
            // registered shader use. It then supplies this exact declaration.
            (owner, Some(to_read))
        } else {
            list.stated(&owner, &to_read, false, false);
            assert_eq!(
                list.capture_layouts_declared(&owner, 1),
                Ok(Some(vec![GENERIC_READ]))
            );
            (owner, None)
        }
    };
    (owner, upload, depth_layout)
}

fn texture_upload(
    device: &ID3D12Device,
    desc: &D3D12_RESOURCE_DESC,
    texels: &[u32; 4],
) -> (ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT) {
    let (footprints, bytes) = super::footprints(device, desc, 0).expect("an upload footprint");
    let [(footprint, 2, 8)] = footprints.as_slice() else {
        panic!("a two-row R32_UINT mip")
    };
    let mut upload_desc = crate::poolheap::buffer_desc(bytes);
    upload_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
    let upload = committed(
        device,
        D3D12_HEAP_TYPE_UPLOAD,
        &upload_desc,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    );
    // SAFETY: the footprint covers both rows within the live upload buffer.
    unsafe {
        let mut mapped = std::ptr::null_mut();
        upload
            .Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
            .expect("map upload");
        let contents = std::slice::from_raw_parts_mut(mapped.cast::<u8>(), bytes as usize);
        for (row, words) in texels.chunks_exact(2).enumerate() {
            let start = footprint.Offset as usize + row * footprint.Footprint.RowPitch as usize;
            contents[start..start + 8].copy_from_slice(&words_bytes(words));
        }
        upload.Unmap(0, None);
    }
    (upload, *footprint)
}

fn assert_partial_layout_refusal(
    device: &ID3D12Device,
    list: &HostList,
    mut desc: D3D12_RESOURCE_DESC,
) {
    desc.MipLevels = 2;
    let texture = committed(
        device,
        D3D12_HEAP_TYPE_DEFAULT,
        &desc,
        D3D12_RESOURCE_STATE_COMMON,
    );
    let owner = HostTexture::capture_title_fixture(texture.clone(), LAYOUT_COMMON);
    let [_, mut second] = around(&texture, [1, 0, 0, 0, 0, 0], GENERIC_READ, ACCESS_COPY_DEST);
    list.stated(&owner, &second, false, false);
    assert_eq!(list.capture_layouts_declared(&owner, 2), Ok(None));

    let active = second;
    second.sync[1] = 0;
    second.access[1] = NO_ACCESS;
    list.stated(&owner, &second, false, false);
    assert!(list.capture_layouts_declared(&owner, 2).is_err());

    // Completing a declaration for the other mip must not mask this one.
    let mut first = active;
    first.sub = SUBRESOURCE;
    list.stated(&owner, &first, false, false);
    assert!(list.capture_layouts_declared(&owner, 2).is_err());

    let mut active = active;
    active.sync[0] = 0;
    active.access[0] = NO_ACCESS;
    list.stated(&owner, &active, false, false);
    assert_eq!(
        list.capture_layouts_declared(&owner, 2),
        Ok(Some(vec![GENERIC_READ; 2]))
    );
}

fn upload_enhanced(
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
    (upload, footprint): (&ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT),
    (layout, access): (u32, u32),
) -> crate::barriers::Texture {
    let [to_copy, _] = around(texture, SUBRESOURCE, LAYOUT_COMMON, ACCESS_COPY_DEST);
    let [_, mut finish_upload] = around(texture, SUBRESOURCE, layout, ACCESS_COPY_DEST);
    finish_upload.access[1] = access;
    record_textures(list, &[to_copy]);
    upload_subresource(list, texture, upload, footprint, 0);
    record_textures(list, &[finish_upload]);
    finish_upload
}

fn pipeline(device: &ID3D12Device, shader: &[u8]) -> (ID3D12RootSignature, ID3D12PipelineState) {
    let ranges = [
        D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
        D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
    ]
    .map(|kind| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: 1,
        ..Default::default()
    });
    let root = root_signature_from_params(
        device,
        &ranges.each_ref().map(|range| D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: 1,
                    pDescriptorRanges: range,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        }),
    )
    .expect("the UAV root signature");
    // SAFETY: the root signature and shader bytecode outlive pipeline creation.
    let pipeline = unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: shader.as_ptr().cast(),
                BytecodeLength: shader.len(),
            },
            ..Default::default()
        })
    }
    .expect("the typed UAV pipeline");
    (root, pipeline)
}

fn manifest(output: super::View, input: super::View) -> Manifest {
    Manifest {
        schema: SCHEMA.to_owned(),
        program: Program {
            hash: "0123456789abcdef".to_owned(),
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
            parameters: [RangeKind::Uav, RangeKind::Srv]
                .into_iter()
                .map(|kind| Parameter::Table {
                    ranges: vec![Range {
                        kind,
                        register: 0,
                        space: 0,
                        count: 1,
                        offset: 0,
                        flags: 0,
                    }],
                })
                .collect(),
            static_samplers: Vec::new(),
            visibility: Vec::new(),
        },
        resources: Vec::new(),
        heap: ViewHeap {
            size: 2,
            views: vec![
                HeapView {
                    slot: 0,
                    view: output,
                },
                HeapView {
                    slot: 1,
                    view: input,
                },
            ],
        },
        samplers: SamplerHeap {
            size: 0,
            samplers: Vec::new(),
        },
        arguments: vec![Argument::Table(0), Argument::Table(1)],
        dispatch: Some([1, 1, 1]),
        draw: None,
        outputs: Vec::new(),
        capture: Default::default(),
    }
}

fn assert_texels(package: &viper_capture::Package, depth_source: bool) {
    let (source_format, input, expected) = if depth_source {
        (DXGI_FORMAT_R32_TYPELESS, DEPTH_INPUT, DEPTH_EXPECTED)
    } else {
        (DXGI_FORMAT_R32_UINT, INPUT, EXPECTED)
    };
    assert_eq!(package.manifest.resources.len(), 2);
    for (resource, (expected_uav, expected_format, expected_bytes)) in
        package.manifest.resources.iter().zip([
            (true, DXGI_FORMAT_R32_UINT, INITIAL),
            (false, source_format, input),
        ])
    {
        let Resource::Texture {
            format,
            mips: 1,
            planes: 1,
            uav,
            subresources,
            ..
        } = resource
        else {
            panic!("a single-plane, single-mip texture in the manifest");
        };
        assert_eq!(*uav, expected_uav);
        assert_eq!(*format, expected_format.0 as u32);
        let [mip] = subresources.as_slice() else {
            panic!("a single mip")
        };
        assert_eq!(mip.row_bytes, 8);
        assert_eq!(mip.rows, 2);
        let initial = package
            .blob(mip.blob.as_deref().expect("an initial mip blob"))
            .expect("read the initial mip");
        assert_eq!(initial, words_bytes(&expected_bytes));
    }
    if depth_source {
        assert!(matches!(&package.manifest.heap.views[1].view,
            super::View::SrvTexture { format, .. } if *format == DXGI_FORMAT_R32_FLOAT.0 as u32));
    }
    assert_eq!(package.manifest.outputs.len(), 1);
    assert_eq!(package.manifest.outputs[0].resource, 0);
    assert_eq!(
        package.manifest.outputs[0].hash,
        viper_capture::output_hash([words_bytes(&expected).as_slice()])
    );
}

fn words_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().copied().flat_map(u32::to_le_bytes).collect()
}
