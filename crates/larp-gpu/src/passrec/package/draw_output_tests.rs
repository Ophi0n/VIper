//! Read back a native draw's render target on both sides of the production copies.

use std::mem::ManuallyDrop;
use std::sync::Arc;

use viper_capture::{Call, DRAW_SCHEMA, Draw, GraphicsState, Partner, RootLayout, Target};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_12_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::core::s;

use crate::barriers::{ACCESS_COPY_SOURCE, LAYOUT_COMMON, around, record_textures};
use crate::host::{HostList, compile, root_signature_from_params};
use crate::resource::HostTexture;

use super::event_copy_tests::{PackageFolder, committed, submit_and_wait, warp};
use super::{Attached, Manifest, Pending, Plan, Program, Resource, SamplerHeap, Translation, ViewHeap};

const SIDE: i32 = 2;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const SAMPLES: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
const SOURCE: &str = "
    float4 vertex(uint i : SV_VertexID) : SV_Position {
        float2 p = float2((i << 1) & 2, i & 2);
        return float4(p * float2(2, -2) + float2(-1, 1), 0, 1);
    }
    float4 pixel(float4 p : SV_Position) : SV_Target0 {
        return float4(p.x > 1 ? 1 : 0, p.y > 1 ? 1 : 0, 1, 1);
    }
";

#[test]
fn a_draw_captures_the_rtv_before_and_after_rasterization() {
    // SAFETY: descriptors and device objects stay live through use and every
    // recorded command's resources stay live through the completion fence.
    unsafe {
        let mut device = None;
        D3D12CreateDevice(&warp(), D3D_FEATURE_LEVEL_12_0, &mut device).expect("create WARP device");
        let device: ID3D12Device = device.expect("WARP device");
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .expect("a direct queue");
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .expect("a direct allocator");
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None::<&ID3D12PipelineState>)
            .expect("a direct list");
        let host_list = HostList::from_d3d12(list.clone(), None).expect("a capture list");
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");

        let texture = committed(&device, D3D12_HEAP_TYPE_DEFAULT, &D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: SIDE as u64,
            Height: SIDE as u32,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: FORMAT,
            SampleDesc: SAMPLES,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        }, D3D12_RESOURCE_STATE_COMMON);
        let owner = HostTexture::capture_title_fixture(texture.clone(), LAYOUT_COMMON);
        let layout = D3D12_BARRIER_LAYOUT_RENDER_TARGET.0 as u32;
        let sub = [0; 6];
        let [mut transition, _] = around(&texture, sub, LAYOUT_COMMON, ACCESS_COPY_SOURCE);
        transition.sync[1] = D3D12_BARRIER_SYNC_RENDER_TARGET.0 as u32;
        transition.access[1] = D3D12_BARRIER_ACCESS_RENDER_TARGET.0 as u32;
        transition.layout[1] = layout;
        record_textures(&list, &[transition]);
        host_list.stated(&owner, &transition, true, false);
        host_list.uses(std::ptr::null(), &owner, D3D12_RESOURCE_STATE_RENDER_TARGET.0 as u32);

        let view = D3D12_RENDER_TARGET_VIEW_DESC {
            Format: FORMAT,
            ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_RTV::default() },
        };
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default()
            })
            .expect("an RTV heap");
        let rtv = heap.GetCPUDescriptorHandleForHeapStart();
        device.CreateRenderTargetView(&texture, Some(&view), rtv);
        list.ClearRenderTargetView(rtv, &[0.0, 1.0, 0.0, 1.0], None);

        let mut plan = Plan::default();
        let target = super::draws::target(&mut plan, &Attached { texture: Some(owner), desc: Some(view) })
            .expect("plan an actual render target");
        let root = root_signature_from_params(&device, &[]).expect("the empty root signature");
        let vertex = compile(SOURCE, s!("vertex"), s!("vs_5_0")).expect("compile the vertex shader");
        let pixel = compile(SOURCE, s!("pixel"), s!("ps_5_0")).expect("compile the pixel shader");
        let mut desc = pipeline_desc(&root, &vertex, &pixel);
        let pipeline = device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc);
        let graphics = viper_capture::d3d12::state(&desc);
        ManuallyDrop::drop(&mut desc.pRootSignature);
        let pipeline = pipeline.expect("a graphics pipeline");
        let viewport = D3D12_VIEWPORT { Width: SIDE as f32, Height: SIDE as f32, MaxDepth: 1.0, ..Default::default() };
        let scissor = RECT { left: 0, top: 0, right: SIDE, bottom: SIDE };
        let mut manifest = manifest(target, graphics, &viewport);
        let mut planned = plan.resources;
        super::rebase(&device, &mut manifest, &mut planned).expect("describe the target texture");
        let (mut copied, after, end) = super::layout(&device, &planned, &manifest).expect("lay out both copies");
        let mut readback_desc = crate::poolheap::buffer_desc(end);
        readback_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let readback = committed(&device, D3D12_HEAP_TYPE_READBACK, &readback_desc, D3D12_RESOURCE_STATE_COPY_DEST);
        let record = |copies: &[Option<&super::Copied>]| {
            super::record_copies(&device, &host_list, &planned, &manifest, copies, (&readback, None))
        };
        record(&copied.iter().map(Some).collect::<Vec<_>>()).expect("copy the RTV before the draw");
        list.SetPipelineState(&pipeline);
        list.SetGraphicsRootSignature(&root);
        list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list.RSSetViewports(&[viewport]);
        list.RSSetScissorRects(&[scissor]);
        list.OMSetRenderTargets(1, Some(&rtv), false, None);
        list.DrawInstanced(3, 1, 0, 0);
        record(&after.iter().map(Option::as_ref).collect::<Vec<_>>()).expect("copy the RTV after the draw");
        super::mark_outputs(&mut copied, &after);
        submit_and_wait(&queue, &list, &fence, 1);
        device.GetDeviceRemovedReason().expect("the device remains live");

        let folder = PackageFolder::new("draw-rtv", None);
        let written = super::finish_package(&folder.path, Pending {
            id: 1,
            list: host_list.id(),
            ordinal: Some(1),
            frame: 0,
            readback,
            manifest,
            copied,
            after,
            planned: Arc::new(planned),
            dxil: pixel,
            console: Vec::new(),
            partner: Some((vertex, Vec::new())),
            deferred_depth: Vec::new(),
            indirect: None,
            gameplay: None,
            feedback: None,
        }).expect("write the draw package");
        let opened = viper_capture::Package::open(&folder.path).expect("reopen the draw package");
        assert_eq!(opened.manifest, written);
        assert_texels(&opened);
    }
}

fn pipeline_desc(root: &ID3D12RootSignature, vertex: &[u8], pixel: &[u8]) -> D3D12_GRAPHICS_PIPELINE_STATE_DESC {
    let shader = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
    let mut blend = D3D12_BLEND_DESC::default();
    blend.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
        SrcBlend: D3D12_BLEND_ONE,
        DestBlend: D3D12_BLEND_ZERO,
        BlendOp: D3D12_BLEND_OP_ADD,
        SrcBlendAlpha: D3D12_BLEND_ONE,
        DestBlendAlpha: D3D12_BLEND_ZERO,
        BlendOpAlpha: D3D12_BLEND_OP_ADD,
        LogicOp: D3D12_LOGIC_OP_NOOP,
        RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
        ..Default::default()
    };
    let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
    targets[0] = FORMAT;
    D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        VS: shader(vertex),
        PS: shader(pixel),
        BlendState: blend,
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        NumRenderTargets: 1,
        RTVFormats: targets,
        SampleDesc: SAMPLES,
        ..Default::default()
    }
}

fn manifest(target: Target, state: GraphicsState, viewport: &D3D12_VIEWPORT) -> Manifest {
    Manifest {
        schema: DRAW_SCHEMA.to_owned(),
        program: Program { hash: "0123456789abcdef".to_owned(), stage: "pixel".to_owned() },
        translation: Translation {
            settings: Default::default(),
            settings_digest: String::new(),
            translator: String::new(),
            diagnostics: false,
            interface: None,
            dxil: String::new(),
            console: None,
        },
        root: RootLayout { flags: 0, parameters: Vec::new(), static_samplers: Vec::new(), visibility: Vec::new() },
        resources: Vec::new(),
        heap: ViewHeap { size: 0, views: Vec::new() },
        samplers: SamplerHeap { size: 0, samplers: Vec::new() },
        arguments: Vec::new(),
        dispatch: None,
        draw: Some(Draw {
            partner: Some(Partner { hash: "fedcba9876543210".to_owned(), stage: "vertex".to_owned(), dxil: String::new(), console: None }),
            state,
            topology: D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST.0 as u32,
            vertex_buffers: Vec::new(),
            index_buffer: None,
            targets: vec![target],
            depth: None,
            viewports: vec![viper_capture::d3d12::viewport(viewport)],
            scissors: vec![[0, 0, SIDE, SIDE]],
            blend_factor: [1.0; 4],
            stencil_ref: 0,
            call: Call { indexed: false, count: 3, instances: 1, first: 0, base_vertex: 0, first_instance: 0 },
        }),
        outputs: Vec::new(),
        capture: Default::default(),
    }
}

fn assert_texels(package: &viper_capture::Package) {
    let [Resource::Texture { subresources, .. }] = package.manifest.resources.as_slice() else {
        panic!("one RTV texture in the manifest");
    };
    let [mip] = subresources.as_slice() else { panic!("one RTV subresource"); };
    let before = package.blob(mip.blob.as_deref().expect("the initial RTV blob")).expect("read the RTV blob");
    assert_eq!(before, [0, 255, 0, 255].repeat(4));
    let [output] = package.manifest.outputs.as_slice() else { panic!("one written RTV output"); };
    assert_eq!(output.resource, 0);
    let after = [0, 0, 255, 255, 255, 0, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255];
    assert_eq!(output.hash, viper_capture::output_hash([after.as_slice()]));
}
