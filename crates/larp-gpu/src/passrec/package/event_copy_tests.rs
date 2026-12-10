//! Exercise the event texture copy on a standalone D3D12 device.
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_UINT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4,
};
use windows::core::{Interface, s};

use crate::host::{compile, root_param_descriptor, root_signature_from_params, transition};

const TEXELS: [&[u32]; 2] = [&[0x1234_5678, 29, 0x8765_4321, 41], &[0xabc0_def1]];
const SHADER: &str = "
    Texture2D<uint> input : register(t0);
    RWByteAddressBuffer output : register(u0);

    [numthreads(1, 1, 1)]
    void main() {
        output.Store(0, input.Load(int3(1, 1, 0)) ^ input.Load(int3(0, 0, 1)));
    }
";

fn committed(
    device: &ID3D12Device,
    heap: D3D12_HEAP_TYPE,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES {
        Type: heap,
        CreationNodeMask: 1,
        VisibleNodeMask: 1,
        ..Default::default()
    };
    let mut resource = None;
    // SAFETY: the descriptors and output pointer are live for the call.
    unsafe {
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            desc,
            state,
            None,
            &mut resource,
        )
    }
    .expect("a committed test resource");
    resource.expect("the committed resource")
}

fn upload_subresource(
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
    upload: &ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    index: u32,
) {
    // SAFETY: the resources are borrowed and outlive the completed GPU submission.
    unsafe {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: index,
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(upload),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: footprint,
            },
        };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
    }
}

fn samples(
    footprints: &[D3D12_PLACED_SUBRESOURCE_FOOTPRINT; 2],
) -> impl Iterator<Item = (usize, u32)> + '_ {
    footprints.iter().zip(TEXELS).flat_map(|(fp, texels)| {
        let width = fp.Footprint.Width as usize;
        let pitch = fp.Footprint.RowPitch as usize;
        texels.iter().enumerate().map(move |(n, value)| {
            let at = fp.Offset as usize + n / width * pitch + n % width * size_of::<u32>();
            (at, *value)
        })
    })
}

#[test]
fn an_event_texture_readback_preserves_its_shader_reads() {
    // SAFETY: DXGI returns owned interfaces and the factory stays live during enumeration.
    let adapter = unsafe {
        let factory: IDXGIFactory4 =
            CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("a DXGI factory");
        factory.EnumWarpAdapter().expect("the WARP adapter")
    };
    assert_event_texture_readback(&adapter);
}

#[test]
#[ignore = "requires a Radeon RX 6700 XT"]
fn an_event_texture_readback_preserves_its_shader_reads_on_rx_6700_xt() {
    // SAFETY: the factory and adapter interfaces stay live during the queries.
    let adapter = unsafe {
        let factory: IDXGIFactory4 =
            CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("a DXGI factory");
        (0..)
            .map_while(|index| factory.EnumAdapters1(index).ok())
            .find(|adapter| {
                adapter.GetDesc1().is_ok_and(|desc| {
                    String::from_utf16_lossy(&desc.Description).contains("RX 6700 XT")
                })
            })
            .expect("an RX 6700 XT adapter")
            .cast()
            .expect("the base DXGI adapter interface")
    };
    assert_event_texture_readback(&adapter);
}

fn assert_event_texture_readback(adapter: &IDXGIAdapter) {
    // SAFETY: the resources, descriptors, allocator and list live until their
    // submitted commands finish on the same queue.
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

        let texture_desc = D3D12_RESOURCE_DESC {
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
        };
        let texture = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &texture_desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let mut footprints = [D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); 2];
        device.GetCopyableFootprints(
            &texture_desc,
            0,
            2,
            D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT.into(),
            Some(footprints.as_mut_ptr()),
            None,
            None,
            None,
        );
        let last = footprints[1];
        let copy_bytes =
            last.Offset + u64::from(last.Footprint.RowPitch) * u64::from(last.Footprint.Height);
        let mut staging_desc = crate::poolheap::buffer_desc(copy_bytes);
        staging_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let upload = committed(
            &device,
            D3D12_HEAP_TYPE_UPLOAD,
            &staging_desc,
            D3D12_RESOURCE_STATE_GENERIC_READ,
        );
        let texture_readback = committed(
            &device,
            D3D12_HEAP_TYPE_READBACK,
            &staging_desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );

        let mut mapped = std::ptr::null_mut();
        upload
            .Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
            .expect("map upload");
        let contents = std::slice::from_raw_parts_mut(mapped.cast::<u8>(), copy_bytes as usize);
        for (at, byte_word) in samples(&footprints) {
            contents[at..at + 4].copy_from_slice(&byte_word.to_le_bytes());
        }
        upload.Unmap(0, None);
        for (index, footprint) in footprints.iter().enumerate() {
            upload_subresource(&list, &texture, &upload, *footprint, index as u32);
        }

        // Use the registry's combined read state for capture.
        let rest = D3D12_RESOURCE_STATES(
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0
                | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0
                | D3D12_RESOURCE_STATE_COPY_SOURCE.0,
        );
        list.ResourceBarrier(&[transition(&texture, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
        super::copy_texture_subresources(&list, &texture, &texture_readback, &footprints);

        // A compute read on the same list, with no transition of the source after the copy.
        let views: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })
            .expect("a shader-visible descriptor heap");
        device.CreateShaderResourceView(&texture, None, views.GetCPUDescriptorHandleForHeapStart());
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            ..Default::default()
        };
        let table = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: 1,
                    pDescriptorRanges: &range,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let root = root_signature_from_params(
            &device,
            &[
                table,
                root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            ],
        )
        .expect("the shader's root signature");
        let shader = compile(SHADER, s!("main"), s!("cs_5_0")).expect("compile the test shader");
        let pipeline: ID3D12PipelineState = device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: shader.as_ptr().cast(),
                    BytecodeLength: shader.len(),
                },
                ..Default::default()
            })
            .expect("the test compute pipeline");
        let mut output_desc = crate::poolheap::buffer_desc(4);
        let output = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &output_desc,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        );
        output_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let shader_readback = committed(
            &device,
            D3D12_HEAP_TYPE_READBACK,
            &output_desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&root);
        list.SetComputeRootDescriptorTable(0, views.GetGPUDescriptorHandleForHeapStart());
        list.SetComputeRootUnorderedAccessView(1, output.GetGPUVirtualAddress());
        list.SetPipelineState(&pipeline);
        list.Dispatch(1, 1, 1);
        list.ResourceBarrier(&[transition(
            &output,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        list.CopyBufferRegion(&shader_readback, 0, &output, 0, 4);
        list.Close().expect("close the list");
        let fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .expect("a fence");
        queue.ExecuteCommandLists(&[Some(list.cast().expect("a base command list"))]);
        queue.Signal(&fence, 1).expect("signal completion");
        if fence.SetEventOnCompletion(1, HANDLE::default()).is_err() {
            while fence.GetCompletedValue() < 1 {
                std::thread::yield_now();
            }
        }
        device
            .GetDeviceRemovedReason()
            .expect("the GPU remains available");

        let range = D3D12_RANGE {
            Begin: 0,
            End: copy_bytes as usize,
        };
        texture_readback
            .Map(0, Some(&range), Some(&mut mapped))
            .expect("map texture readback");
        let contents = std::slice::from_raw_parts(mapped.cast::<u8>(), range.End);
        for (at, expected) in samples(&footprints) {
            assert_eq!(
                u32::from_le_bytes(contents[at..at + 4].try_into().unwrap()),
                expected
            );
        }
        texture_readback.Unmap(0, Some(&D3D12_RANGE::default()));
        let range = D3D12_RANGE { Begin: 0, End: 4 };
        shader_readback
            .Map(0, Some(&range), Some(&mut mapped))
            .expect("map shader readback");
        let read = std::ptr::read_unaligned(mapped.cast::<u32>());
        shader_readback.Unmap(0, Some(&D3D12_RANGE::default()));
        assert_eq!(read, TEXELS[0][3] ^ TEXELS[1][0]);
    }
}
