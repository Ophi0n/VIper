//! Native queue checks for capture layout publication.

use std::sync::Arc;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_UINT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::core::Interface;

use crate::barriers::{
    ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, LAYOUT_COMMON, LAYOUT_COPY_DEST, LAYOUT_COPY_SOURCE,
    Texture, around, record_textures,
};
use crate::host::HostList;
use crate::resource::{EnqueuedTextureLayout, HostTexture, TextureSubmission};

use super::event_copy_tests::{committed, rx_6700_xt, upload_subresource, warp};

const MIP0: [u32; 6] = [0; 6];
const MIP1: [u32; 6] = [1, 0, 0, 0, 0, 0];
const GENERIC_READ: u32 = D3D12_BARRIER_LAYOUT_GENERIC_READ.0 as u32;
const TEXELS: [[u32; 2]; 2] = [[27, 149], [93, 503]];

#[test]
fn enqueued_layouts_follow_submission_order_instead_of_recording_order() {
    reversed_order(&warp());
}

#[test]
#[ignore = "requires a Radeon RX 6700 XT"]
fn enqueued_layouts_follow_native_submission_order_on_rx_6700_xt() {
    reversed_order(&rx_6700_xt());
}

fn reversed_order(adapter: &IDXGIAdapter) {
    let fixture = Fixture::new(adapter);
    let (upload, readback, footprint) = fixture.transfers();
    let (_b_allocator, b) = fixture.list();
    let (_a_allocator, a) = fixture.list();

    // B is recorded first. The native barrier assumes A has already run.
    let [mut b_mip0, _] = around(
        &fixture.owner.texture,
        MIP0,
        LAYOUT_COPY_DEST,
        ACCESS_COPY_SOURCE,
    );
    b_mip0.access[0] = ACCESS_COPY_DEST;
    fixture.record(&b, &[b_mip0]);
    super::copy_texture_subresources(&b.list, &fixture.owner.texture, &readback, &[footprint]);

    let [a_mip0, _] = around(
        &fixture.owner.texture,
        MIP0,
        LAYOUT_COMMON,
        ACCESS_COPY_DEST,
    );
    let [mut a_mip1, _] = around(
        &fixture.owner.texture,
        MIP1,
        LAYOUT_COMMON,
        ACCESS_COPY_SOURCE,
    );
    a_mip1.layout[1] = GENERIC_READ;
    fixture.record(&a, &[a_mip0, a_mip1]);
    upload_subresource(&a.list, &fixture.owner.texture, &upload, footprint, 0);
    assert_eq!(
        fixture.owner.enqueued_layouts(),
        vec![(crate::barriers::WHOLE, None)]
    );
    assert_eq!(b.capture_layouts_declared(&fixture.owner, 2), Ok(None));
    let queue = crate::queues::GRAPHICS;
    assert_eq!(
        b.capture_layouts_before(&fixture.owner, 2, queue, 0, &[&a]),
        Ok(vec![LAYOUT_COPY_DEST, GENERIC_READ])
    );
    assert!(
        b.capture_layouts_before(&fixture.owner, 2, queue, 0, &[])
            .is_err()
    );

    let a_stamp = fixture.submit(&a, 1);
    let a_first = Some(layout(LAYOUT_COPY_DEST, a_stamp));
    let a_second = Some(layout(GENERIC_READ, a_stamp));
    assert_eq!(
        fixture.owner.enqueued_layouts(),
        vec![(MIP0, a_first), (MIP1, a_second)]
    );

    let b_stamp = fixture.submit(&b, 2);
    let b_first = Some(layout(LAYOUT_COPY_SOURCE, b_stamp));
    let expected = vec![(MIP0, b_first), (MIP1, a_second)];
    assert_eq!(fixture.owner.enqueued_layouts(), expected);
    assert_eq!(
        b.capture_layouts_before(&fixture.owner, 2, queue, 0, &[]),
        Ok(vec![LAYOUT_COPY_SOURCE, GENERIC_READ])
    );
    assert!(
        b.capture_layouts_before(&fixture.owner, 2, crate::queues::other(queue), b_stamp.fence - 1, &[])
            .is_err()
    );
    assert_eq!(
        b.capture_layouts_before(&fixture.owner, 2, crate::queues::other(queue), b_stamp.fence, &[]),
        Ok(vec![LAYOUT_COPY_SOURCE, GENERIC_READ])
    );
    fixture.verify_readback(&readback, footprint);

    // Stale recording data on a released list cannot publish another change.
    a.release();
    assert!(a.released());
    a.publish_capture_layouts(TextureSubmission {
        submission: 3,
        fence: 3,
        ..a_stamp
    });
    assert_eq!(fixture.owner.enqueued_layouts(), expected);
}

#[test]
fn enqueued_split_and_inactive_planes_retain_their_own_provenance() {
    let fixture = Fixture::new(&warp());
    let (_begin_allocator, begin) = fixture.list();
    let (_end_allocator, end) = fixture.list();

    let [mut split_begin, _] = around(
        &fixture.owner.texture,
        MIP0,
        LAYOUT_COMMON,
        ACCESS_COPY_DEST,
    );
    let mut split_end = split_begin;
    split_begin.sync[1] = D3D12_BARRIER_SYNC_SPLIT.0 as u32;
    split_end.sync[0] = D3D12_BARRIER_SYNC_SPLIT.0 as u32;

    let [mut inactive, _] = around(
        &fixture.owner.texture,
        MIP1,
        LAYOUT_COMMON,
        ACCESS_COPY_SOURCE,
    );
    inactive.layout[1] = LAYOUT_COMMON;
    inactive.sync[1] = D3D12_BARRIER_SYNC_NONE.0 as u32;
    inactive.access[1] = D3D12_BARRIER_ACCESS_NO_ACCESS.0 as u32;
    let [mut active, _] = around(
        &fixture.owner.texture,
        MIP1,
        LAYOUT_COMMON,
        ACCESS_COPY_SOURCE,
    );
    active.sync[0] = D3D12_BARRIER_SYNC_NONE.0 as u32;
    active.access[0] = D3D12_BARRIER_ACCESS_NO_ACCESS.0 as u32;

    fixture.record(&begin, &[split_begin, inactive]);
    fixture.record(&end, &[split_end, active]);
    let began = fixture.submit(&begin, 1);
    let snapshots = fixture.owner.enqueued_layouts();
    assert_eq!(snapshots[0].0, MIP0);
    let pending = snapshots[0].1.expect("the submitted split declaration");
    assert_eq!(pending.submitted, began);
    assert!(
        pending
            .unavailable
            .unwrap_or_default()
            .contains("pending split barrier")
    );
    assert_eq!(snapshots[1].0, MIP1);
    let deactivated = snapshots[1].1.expect("the submitted deactivation");
    assert_eq!(deactivated.submitted, began);
    assert!(
        deactivated
            .unavailable
            .unwrap_or_default()
            .contains("inaccessible subresource")
    );

    let refused = end
        .capture_layouts_before(&fixture.owner, 2, crate::queues::GRAPHICS, 0, &[])
        .expect_err("an enqueued split still forbids a prelude");
    assert!(refused.contains("pending split barrier"));
    let ended = fixture.submit(&end, 2);
    assert_eq!(
        fixture.owner.enqueued_layouts(),
        vec![
            (MIP0, Some(layout(LAYOUT_COPY_DEST, ended))),
            (MIP1, Some(layout(LAYOUT_COPY_SOURCE, ended))),
        ]
    );
}

#[test]
fn a_depth_prelude_requires_an_unchanged_prefix() {
    let fixture = Fixture::new(&warp());
    let depth = committed(
        &fixture.device,
        D3D12_HEAP_TYPE_DEFAULT,
        &D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 1,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_D32_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            ..Default::default()
        },
        D3D12_RESOURCE_STATE_COMMON,
    );
    let depth = HostTexture::capture_title_fixture(depth, LAYOUT_COMMON);
    let (_read_allocator, read) = fixture.list();
    let (_write_allocator, write) = fixture.list();
    let read_state = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 as u32;
    let write_state = D3D12_RESOURCE_STATE_DEPTH_WRITE.0 as u32;
    assert!(read.capture_prefix_unchanged(&depth).is_err());
    read.uses(std::ptr::null(), &depth, read_state);
    assert_eq!(read.capture_prefix_unchanged(&depth), Ok(()));
    read.note_capture_bracket(&depth);
    assert_eq!(read.capture_prefix_unchanged(&depth), Ok(()));

    let [barrier, _] = around(&depth.texture, MIP0, LAYOUT_COMMON, ACCESS_COPY_SOURCE);
    read.stated(&depth, &barrier, false, false);
    assert!(
        read.capture_prefix_unchanged(&depth)
            .unwrap_err()
            .contains("has a barrier")
    );

    write.uses(std::ptr::null(), &depth, write_state);
    write.uses(std::ptr::null(), &depth, read_state);
    assert!(
        write
            .capture_prefix_unchanged(&depth)
            .unwrap_err()
            .contains("was written")
    );
}

fn layout(layout: u32, submitted: TextureSubmission) -> EnqueuedTextureLayout {
    EnqueuedTextureLayout {
        layout,
        unavailable: None,
        submitted,
    }
}

struct Fixture {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    owner: Arc<HostTexture>,
}

impl Fixture {
    fn new(adapter: &IDXGIAdapter) -> Self {
        // SAFETY: descriptors and COM outputs live for each synchronous call.
        unsafe {
            let mut device = None;
            D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device)
                .expect("create the D3D12 device");
            let device: ID3D12Device = device.expect("D3D12 device");
            let queue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .expect("a direct queue");
            let fence = device
                .CreateFence(0, D3D12_FENCE_FLAG_NONE)
                .expect("a fence");
            let texture = committed(
                &device,
                D3D12_HEAP_TYPE_DEFAULT,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: 2,
                    Height: 2,
                    DepthOrArraySize: 1,
                    MipLevels: 2,
                    Format: DXGI_FORMAT_R32_UINT,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COMMON,
            );
            let owner = HostTexture::capture_title_fixture(texture, LAYOUT_COMMON);
            Self {
                device,
                queue,
                fence,
                owner,
            }
        }
    }

    fn transfers(
        &self,
    ) -> (
        ID3D12Resource,
        ID3D12Resource,
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    ) {
        // SAFETY: the texture is live; footprint queries and mapped rows fit in its buffers.
        let desc = unsafe { self.owner.texture.GetDesc() };
        let (layouts, bytes) = super::footprints(&self.device, &desc, 0).expect("copy footprints");
        let (footprint, _, _) = layouts[0];
        let mut desc = crate::poolheap::buffer_desc(bytes);
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let upload = committed(
            &self.device,
            D3D12_HEAP_TYPE_UPLOAD,
            &desc,
            D3D12_RESOURCE_STATE_GENERIC_READ,
        );
        let readback = committed(
            &self.device,
            D3D12_HEAP_TYPE_READBACK,
            &desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        unsafe {
            let mut mapped = std::ptr::null_mut();
            upload
                .Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
                .expect("map upload rows");
            assert!(!mapped.is_null());
            for (index, row) in TEXELS.iter().enumerate() {
                let offset =
                    footprint.Offset as usize + index * footprint.Footprint.RowPitch as usize;
                let dst = mapped.cast::<u8>().add(offset).cast::<u32>();
                std::ptr::copy_nonoverlapping(row.as_ptr(), dst, row.len());
            }
            upload.Unmap(0, None);
        }
        (upload, readback, footprint)
    }

    fn verify_readback(
        &self,
        readback: &ID3D12Resource,
        footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    ) {
        // SAFETY: submit has waited for B.  Both rows fit in the readback footprint.
        unsafe {
            let mut mapped = std::ptr::null_mut();
            readback
                .Map(0, None, Some(&mut mapped))
                .expect("map captured rows");
            assert!(!mapped.is_null());
            for (index, row) in TEXELS.iter().enumerate() {
                let offset =
                    footprint.Offset as usize + index * footprint.Footprint.RowPitch as usize;
                let src = mapped.cast::<u8>().add(offset).cast::<u32>();
                assert_eq!(std::slice::from_raw_parts(src, row.len()), row);
            }
            readback.Unmap(0, Some(&D3D12_RANGE::default()));
        }
    }

    fn list(&self) -> (ID3D12CommandAllocator, HostList) {
        // SAFETY: the allocator is returned to the caller to hold through completion.
        unsafe {
            let allocator: ID3D12CommandAllocator = self
                .device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .expect("an allocator");
            let list = self
                .device
                .CreateCommandList(
                    0,
                    D3D12_COMMAND_LIST_TYPE_DIRECT,
                    &allocator,
                    None::<&ID3D12PipelineState>,
                )
                .expect("a native list");
            (
                allocator,
                HostList::from_d3d12(list, None).expect("a host list"),
            )
        }
    }

    fn record(&self, list: &HostList, barriers: &[Texture]) {
        record_textures(&list.list, barriers);
        for barrier in barriers {
            list.stated(&self.owner, barrier, false, false);
        }
    }

    fn submit(&self, list: &HostList, value: u64) -> TextureSubmission {
        let submitted = TextureSubmission {
            submission: value,
            list_index: 0,
            queue: crate::queues::GRAPHICS,
            fence: value,
        };
        // SAFETY: all resources and the list's allocator outlive the fence.
        unsafe {
            list.list.Close().expect("close the list");
            self.queue
                .ExecuteCommandLists(&[Some(list.list.cast().expect("a base command list"))]);
            self.queue
                .Signal(&self.fence, value)
                .expect("signal submission");
            list.publish_capture_layouts(submitted);
            self.fence
                .SetEventOnCompletion(value, HANDLE::default())
                .expect("wait for reference submission");
            self.device
                .GetDeviceRemovedReason()
                .expect("the D3D12 device remains available");
        }
        submitted
    }
}
