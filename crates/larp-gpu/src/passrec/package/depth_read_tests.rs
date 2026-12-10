//! Capture a depth attachment before a native read-only draw.

use std::mem::ManuallyDrop;
use std::sync::Arc;

use viper_capture::{Call, DRAW_SCHEMA, DepthTarget, Draw, GraphicsState, RootLayout};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{
    D3D_FEATURE_LEVEL_12_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_D32_FLOAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::core::s;

use crate::barriers::{ACCESS_COPY_SOURCE, LAYOUT_COMMON, around, record_textures};
use crate::host::{HostList, compile, root_signature_from_params};
use crate::resource::HostTexture;

use super::event_copy_tests::{PackageFolder, committed, rx_6700_xt, submit_and_wait, warp};
use super::{
    Manifest, Pending, Plan, Program, Resource, SamplerHeap, TextureSource, Translation, ViewHeap,
};

const SIDE: i32 = 2;
const DEPTH: f32 = 0.25;
const SUBRESOURCE: [u32; 6] = [0; 6];
const SAMPLES: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
    Count: 1,
    Quality: 0,
};
const SHADER: &str = "
    float4 main(uint id : SV_VertexID) : SV_Position {
        float2 p = float2((id << 1) & 2, id & 2);
        return float4(p * float2(2, -2) + float2(-1, 1), 0.25, 1);
    }
";

#[test]
fn a_depth_read_copies_and_restores_its_declared_layout() {
    assert_depth_read(&warp());
}

#[test]
#[ignore = "requires a Radeon RX 6700 XT"]
fn a_depth_read_copies_and_restores_its_declared_layout_on_rx_6700_xt() {
    assert_depth_read(&rx_6700_xt());
}

fn assert_depth_read(adapter: &IDXGIAdapter) {
    // SAFETY: all interfaces and descriptors remain live until the recorded GPU
    // work completes on the direct queue.
    unsafe {
        let mut device = None;
        D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("create a device");
        let device: ID3D12Device = device.expect("a device");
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

        let texture = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: SIDE as u64,
                Height: SIDE as u32,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_D32_FLOAT,
                SampleDesc: SAMPLES,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_COMMON,
        );
        let owner = HostTexture::capture_title_fixture(texture.clone(), LAYOUT_COMMON);
        let views: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV,
                NumDescriptors: 2,
                ..Default::default()
            })
            .expect("a DSV heap");
        let write_at = views.GetCPUDescriptorHandleForHeapStart();
        let read_at = D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: write_at.ptr
                + device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_DSV) as usize,
        };
        let mut view = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT,
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_DSV::default(),
            },
            ..Default::default()
        };
        device.CreateDepthStencilView(&texture, Some(&view), write_at);
        view.Flags = D3D12_DSV_FLAG_READ_ONLY_DEPTH;
        device.CreateDepthStencilView(&texture, Some(&view), read_at);

        let [mut to_write, _] = around(&texture, SUBRESOURCE, LAYOUT_COMMON, ACCESS_COPY_SOURCE);
        to_write.layout[1] = D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE.0 as u32;
        to_write.sync[1] = D3D12_BARRIER_SYNC_DEPTH_STENCIL.0 as u32;
        to_write.access[1] = D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE.0 as u32;
        record_textures(&list, &[to_write]);
        list.ClearDepthStencilView(write_at, D3D12_CLEAR_FLAG_DEPTH, DEPTH, 0, None);

        let mut to_read = to_write;
        to_read.layout = [
            to_write.layout[1],
            D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_READ.0 as u32,
        ];
        to_read.access = [
            to_write.access[1],
            D3D12_BARRIER_ACCESS_DEPTH_STENCIL_READ.0 as u32,
        ];
        to_read.sync = [to_write.sync[1]; 2];
        record_textures(&list, &[to_read]);
        host_list.uses(
            std::ptr::null(),
            &owner,
            D3D12_RESOURCE_STATE_DEPTH_READ.0 as u32,
        );
        assert_eq!(host_list.last_use(&owner), Some(crate::host::TEXTURE_READ));

        let mut plan = Plan::default();
        let index = plan.index(&texture);
        plan.resources[index as usize].texture = Some(TextureSource::Title(owner.clone()));
        let depth =
            viper_capture::d3d12::depth_target(index, &view).expect("the read-only depth target");
        let shader = compile(SHADER, s!("main"), s!("vs_5_0")).expect("compile the vertex shader");
        let root = root_signature_from_params(&device, &[]).expect("an empty root signature");
        let (pipeline, state) = depth_pipeline(&device, &root, &shader);
        let viewport = D3D12_VIEWPORT {
            Width: SIDE as f32,
            Height: SIDE as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        let scissor = RECT {
            left: 0,
            top: 0,
            right: SIDE,
            bottom: SIDE,
        };
        let mut manifest = manifest(depth, state, &viewport);
        let mut planned = plan.resources;
        super::rebase(&device, &mut manifest, &mut planned).expect("describe the depth texture");
        let (copied, after, end) =
            super::layout(&device, &planned, &manifest).expect("lay out the depth texture copy");
        let mut readback_desc = crate::poolheap::buffer_desc(end + 8);
        readback_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let readback = committed(
            &device,
            D3D12_HEAP_TYPE_READBACK,
            &readback_desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let before = copied.iter().map(Some).collect::<Vec<_>>();
        let record = || {
            super::record_copies(
                &device,
                &host_list,
                &planned,
                &manifest,
                &before,
                (&readback, None),
            )
        };
        let failure =
            record().expect_err("read-class registration alone does not prove a depth layout");
        assert!(failure.contains("depth read without in-list layouts"));
        host_list.stated(&owner, &to_read, false);
        record().expect("copy the declared depth read and restore the exact layout");

        let mut query: Option<ID3D12QueryHeap> = None;
        device
            .CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_OCCLUSION,
                    Count: 1,
                    NodeMask: 0,
                },
                &mut query,
            )
            .expect("create a binary occlusion query");
        let query = query.expect("a binary occlusion query");
        list.SetPipelineState(&pipeline);
        list.SetGraphicsRootSignature(&root);
        list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list.RSSetViewports(&[viewport]);
        list.RSSetScissorRects(&[scissor]);
        list.OMSetRenderTargets(0, None, false, Some(&read_at));
        list.BeginQuery(&query, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 0);
        list.DrawInstanced(3, 1, 0, 0);
        list.EndQuery(&query, D3D12_QUERY_TYPE_BINARY_OCCLUSION, 0);
        list.ResolveQueryData(
            &query,
            D3D12_QUERY_TYPE_BINARY_OCCLUSION,
            0,
            1,
            &readback,
            end,
        );
        submit_and_wait(&queue, &list, &fence, 1);
        device
            .GetDeviceRemovedReason()
            .expect("the device remains live");
        let mut mapped = std::ptr::null_mut();
        let range = D3D12_RANGE {
            Begin: end as usize,
            End: end as usize + 8,
        };
        readback
            .Map(0, Some(&range), Some(&mut mapped))
            .expect("map the occlusion query");
        let passed = mapped
            .cast::<u8>()
            .add(end as usize)
            .cast::<u64>()
            .read_unaligned();
        readback.Unmap(0, Some(&D3D12_RANGE::default()));
        assert_eq!(
            passed, 1,
            "the restored depth is still readable by a depth test"
        );

        let folder = PackageFolder::new("depth-read", None);
        let written = super::finish_package(
            &folder.path,
            Pending {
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
                indirect: None,
            },
        )
        .expect("write the read-only draw package");
        let opened = viper_capture::Package::open(&folder.path).expect("reopen the depth package");
        assert_eq!(opened.manifest, written);
        let [
            Resource::Texture {
                planes: 1,
                subresources,
                ..
            },
        ] = opened.manifest.resources.as_slice()
        else {
            panic!("a single-plane D32 texture")
        };
        let [mip] = subresources.as_slice() else {
            panic!("one D32 mip")
        };
        let initial = opened
            .blob(mip.blob.as_deref().expect("depth blob"))
            .expect("read the captured depth");
        assert_eq!(initial, DEPTH.to_le_bytes().repeat((SIDE * SIDE) as usize));
        assert!(opened.manifest.outputs.is_empty());
    }
}

fn depth_pipeline(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    shader: &[u8],
) -> (ID3D12PipelineState, GraphicsState) {
    let face = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
        StencilPassOp: D3D12_STENCIL_OP_KEEP,
        StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
    };
    let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        VS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: shader.as_ptr().cast(),
            BytecodeLength: shader.len(),
        },
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        },
        DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: true.into(),
            DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ZERO,
            DepthFunc: D3D12_COMPARISON_FUNC_EQUAL,
            FrontFace: face,
            BackFace: face,
            ..Default::default()
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        DSVFormat: DXGI_FORMAT_D32_FLOAT,
        SampleDesc: SAMPLES,
        ..Default::default()
    };
    // SAFETY: the root signature and shader bytecode outlive pipeline creation.
    unsafe {
        let pipeline = device.CreateGraphicsPipelineState(&desc);
        let state = viper_capture::d3d12::state(&desc);
        ManuallyDrop::drop(&mut desc.pRootSignature);
        (pipeline.expect("a read-only depth pipeline"), state)
    }
}

fn manifest(depth: DepthTarget, state: GraphicsState, viewport: &D3D12_VIEWPORT) -> Manifest {
    Manifest {
        schema: DRAW_SCHEMA.to_owned(),
        program: Program {
            hash: "0123456789abcdef".to_owned(),
            stage: "vertex".to_owned(),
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
            parameters: Vec::new(),
            static_samplers: Vec::new(),
            visibility: Vec::new(),
        },
        resources: Vec::new(),
        heap: ViewHeap {
            size: 0,
            views: Vec::new(),
        },
        samplers: SamplerHeap {
            size: 0,
            samplers: Vec::new(),
        },
        arguments: Vec::new(),
        dispatch: None,
        draw: Some(Draw {
            partner: None,
            state,
            topology: D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST.0 as u32,
            vertex_buffers: Vec::new(),
            index_buffer: None,
            targets: Vec::new(),
            depth: Some(depth),
            viewports: vec![viper_capture::d3d12::viewport(viewport)],
            scissors: vec![[0, 0, SIDE, SIDE]],
            blend_factor: [1.0; 4],
            stencil_ref: 0,
            call: Call {
                indexed: false,
                count: 3,
                instances: 1,
                first: 0,
                base_vertex: 0,
                first_instance: 0,
            },
        }),
        outputs: Vec::new(),
        capture: Default::default(),
    }
}
