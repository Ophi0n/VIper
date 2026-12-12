//! Produce and reopen synthetic event texture packages on a standalone D3D12 device.
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_UINT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4,
};
use windows::core::{Interface, s};

use std::sync::Arc;

use crate::host::{compile, root_param_descriptor, root_signature_from_params, transition};
use crate::texevents::{Hosted, MipCoverage};

const TEXELS: [&[u32]; 2] = [&[0x1234_5678, 29, 0x8765_4321, 41], &[0xabc0_def1]];
const SHADER: &str = "
    Texture2D<uint> input : register(t0);
    RWByteAddressBuffer output : register(u0);

    [numthreads(1, 1, 1)]
    void main() {
        output.Store(0, input.Load(int3(1, 1, 0)) ^ input.Load(int3(0, 0, 1)));
    }
";

pub(super) fn committed(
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

pub(super) fn upload_subresource(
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

pub(super) fn warp() -> IDXGIAdapter {
    // SAFETY: DXGI returns owned interfaces and the factory stays live during enumeration.
    unsafe {
        let factory: IDXGIFactory4 =
            CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("a DXGI factory");
        factory.EnumWarpAdapter().expect("the WARP adapter")
    }
}

#[test]
fn an_event_texture_readback_preserves_its_shader_reads() {
    let adapter = warp();
    assert_event_texture_readback(&adapter, Fixture::Direct, None);
    assert_event_texture_readback(&adapter, Fixture::Indirect, None);
}

#[test]
fn a_streamed_texture_readback_preserves_an_uploaded_and_a_copied_mip() {
    assert_event_texture_readback(&warp(), Fixture::Streamed, None);
}

#[test]
fn an_indirect_capture_preserves_loaded_mips_on_a_second_queue() {
    assert_event_texture_readback(&warp(), Fixture::Loaded, None);
}

pub(super) fn rx_6700_xt() -> IDXGIAdapter {
    // SAFETY: the factory and adapter interfaces stay live during the queries.
    unsafe {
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
    }
}

#[test]
#[ignore = "requires a Radeon RX 6700 XT"]
fn an_event_texture_readback_preserves_its_shader_reads_on_rx_6700_xt() {
    let adapter = rx_6700_xt();
    let export = std::env::var_os("VIPER_TEST_CAPTURE_DIR").map(std::path::PathBuf::from);
    assert_event_texture_readback(&adapter, Fixture::Direct, export.as_deref());
    assert_event_texture_readback(&adapter, Fixture::Indirect, export.as_deref());
    assert_event_texture_readback(&adapter, Fixture::Streamed, export.as_deref());
    assert_event_texture_readback(&adapter, Fixture::Loaded, export.as_deref());
}

#[derive(Clone, Copy)]
enum Fixture {
    Direct,
    Indirect,
    Streamed,
    Loaded,
}

const INITIAL: u32 = 0xe59a_740c;
const GROUPS: [u32; 3] = [1, 1, 1];
const GROUPS_AT: u64 = 32;

pub(super) struct PackageFolder {
    pub(super) path: std::path::PathBuf,
    temporary_parent: Option<std::path::PathBuf>,
}

impl PackageFolder {
    pub(super) fn new(mode: &str, export: Option<&std::path::Path>) -> Self {
        if let Some(export) = export {
            std::fs::create_dir_all(export).expect("the synthetic export directory");
            let path = export.join(mode);
            std::fs::create_dir(&path).expect("a new synthetic export subdirectory");
            return Self {
                path,
                temporary_parent: None,
            };
        }
        let parent = std::env::temp_dir()
            .canonicalize()
            .expect("the temporary directory");
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a system clock after 1970")
            .as_nanos();
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = parent.join(format!(
            "viper-event-package-{}-{timestamp}-{sequence}-{mode}",
            std::process::id()
        ));
        std::fs::create_dir(&path).expect("a new synthetic temporary directory");
        Self {
            path,
            temporary_parent: Some(parent),
        }
    }
}

impl Drop for PackageFolder {
    fn drop(&mut self) {
        if let Some(parent) = &self.temporary_parent
            && let Ok(path) = self.path.canonicalize()
            && path.parent() == Some(parent.as_path())
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

pub(super) fn compile_fixture_shader(
    shader: &str,
    folder: &PackageFolder,
    dxc: Option<&std::ffi::OsStr>,
) -> Vec<u8> {
    let Some(dxc) = dxc else {
        return compile(shader, s!("main"), s!("cs_5_0")).expect("compile the test shader");
    };
    let source = folder.path.join("compute.hlsl");
    let compiled = folder.path.join("compute.dxil");
    std::fs::write(&source, shader).expect("write the synthetic HLSL");
    let run = std::process::Command::new(dxc)
        .args(["-nologo", "-T", "cs_6_0", "-E", "main"])
        .arg(&source)
        .arg("-Fo")
        .arg(&compiled)
        .output()
        .expect("run the installed HLSL compiler");
    assert!(
        run.status.success(),
        "DXC rejected the synthetic shader: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = std::fs::read(&compiled).expect("read the synthetic DXIL");
    std::fs::remove_file(source).expect("remove the temporary HLSL");
    std::fs::remove_file(compiled)
        .expect("remove the separate DXIL file now that the bytes are loaded");
    bytes
}

pub(super) fn submit_and_wait(
    queue: &ID3D12CommandQueue,
    list: &ID3D12GraphicsCommandList,
    fence: &ID3D12Fence,
    value: u64,
) {
    // SAFETY: callers hold each command's resources until the queue finishes.
    unsafe {
        list.Close().expect("close the list");
        queue.ExecuteCommandLists(&[Some(list.cast().expect("a base command list"))]);
        queue.Signal(fence, value).expect("signal completion");
        fence
            .SetEventOnCompletion(value, HANDLE::default())
            .expect("wait for completion");
    }
}

fn texture_manifest(view: super::View, output: u32, indirect: bool) -> super::Manifest {
    use super::{
        Argument, HeapView, Manifest, Parameter, Program, SCHEMA, SamplerHeap, Translation,
        ViewHeap,
    };
    use viper_capture::{Range, RangeKind, RootLayout};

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
            parameters: vec![
                Parameter::Table {
                    ranges: vec![Range {
                        kind: RangeKind::Srv,
                        register: 0,
                        space: 0,
                        count: 1,
                        offset: 0,
                        flags: 0,
                    }],
                },
                Parameter::Uav {
                    register: 0,
                    space: 0,
                    flags: 0,
                },
            ],
            static_samplers: Vec::new(),
            visibility: Vec::new(),
        },
        resources: Vec::new(),
        heap: ViewHeap {
            size: 1,
            views: vec![HeapView { slot: 0, view }],
        },
        samplers: SamplerHeap {
            size: 0,
            samplers: Vec::new(),
        },
        arguments: vec![
            Argument::Table(0),
            Argument::View {
                resource: Some(output),
                offset: 0,
            },
        ],
        dispatch: (!indirect).then_some(GROUPS),
        draw: None,
        outputs: Vec::new(),
        capture: Default::default(),
    }
}

fn assert_package(package: &viper_capture::Package, output: u32, indirect: bool) {
    use super::Resource;

    let manifest = &package.manifest;
    assert_eq!(manifest.dispatch, Some(GROUPS));
    assert_eq!(manifest.indirect(), indirect);
    let Resource::Texture {
        mips, subresources, ..
    } = &manifest.resources[0]
    else {
        panic!("missing registry texture");
    };
    assert_eq!(*mips, 2);
    assert_eq!(subresources.len(), TEXELS.len());
    for (subresource, expected) in subresources.iter().zip(TEXELS) {
        let bytes = package
            .blob(subresource.blob.as_deref().expect("a mip blob"))
            .expect("read the mip");
        let expected: Vec<u8> = expected
            .iter()
            .copied()
            .flat_map(u32::to_le_bytes)
            .collect();
        assert_eq!(bytes, expected);
    }
    let Resource::Buffer { ranges, .. } = &manifest.resources[output as usize] else {
        panic!("missing output buffer");
    };
    assert_eq!(ranges.len(), 1);
    let initial = package
        .blob(ranges[0].blob.as_deref().expect("initial UAV blob"))
        .expect("read the initial UAV");
    assert_eq!(initial, INITIAL.to_le_bytes());
    assert_eq!(manifest.outputs.len(), 1);
    assert_eq!(manifest.outputs[0].resource, output);
    let expected = (TEXELS[0][3] ^ TEXELS[1][0]).to_le_bytes();
    assert_eq!(
        manifest.outputs[0].hash,
        viper_capture::output_hash([expected.as_slice()])
    );
}

pub(super) fn reset_list(allocator: &ID3D12CommandAllocator, list: &ID3D12GraphicsCommandList) {
    // SAFETY: the previous submission has completed before the caller resets its allocator.
    unsafe {
        allocator
            .Reset()
            .expect("reset the allocator after the upload");
        list.Reset(allocator, None::<&ID3D12PipelineState>)
            .expect("a fresh test list");
    }
}

fn reconstruct_streamed_texture(
    (device, allocator, list): (
        &ID3D12Device,
        &ID3D12CommandAllocator,
        &ID3D12GraphicsCommandList,
    ),
    (queue, fence): (&ID3D12CommandQueue, &ID3D12Fence),
    (texture, upload): (&ID3D12Resource, &ID3D12Resource),
    footprints: &[D3D12_PLACED_SUBRESOURCE_FOOTPRINT; 2],
    rest: D3D12_RESOURCE_STATES,
) -> Arc<Hosted> {
    // SAFETY: both textures, the upload buffer, allocator and list outlive these submissions.
    unsafe {
        let desc = D3D12_RESOURCE_DESC {
            Width: 1,
            Height: 1,
            MipLevels: 1,
            ..texture.GetDesc()
        };
        let coarse = committed(
            device,
            D3D12_HEAP_TYPE_DEFAULT,
            &desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let source = Hosted::capture_mip_fixture(coarse.clone(), rest);
        let destination = Hosted::capture_mip_fixture(texture.clone(), rest);

        upload_subresource(list, &coarse, upload, footprints[1], 0);
        list.ResourceBarrier(&[transition(&coarse, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
        submit_and_wait(queue, list, fence, 1);
        let mut coverage = MipCoverage::of(&source);
        coverage.set(0, true);
        source.capture_mip_sent(coverage, 1);
        assert!(source.capture_ready(fence.GetCompletedValue()));

        reset_list(allocator, list);
        upload_subresource(list, texture, upload, footprints[0], 0);
        list.ResourceBarrier(&[transition(texture, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
        submit_and_wait(queue, list, fence, 2);
        let mut coverage = MipCoverage::of(&destination);
        coverage.set(0, true);
        destination.capture_mip_sent(coverage, 2);
        assert!(!destination.capture_ready(fence.GetCompletedValue()));

        reset_list(allocator, list);
        list.ResourceBarrier(&[
            transition(&coarse, rest, D3D12_RESOURCE_STATE_COPY_SOURCE),
            transition(texture, rest, D3D12_RESOURCE_STATE_COPY_DEST),
        ]);
        let subresource = |resource: &ID3D12Resource, index| D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(resource),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: index,
            },
        };
        let from = subresource(&coarse, 0);
        let to = subresource(texture, 1);
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        list.ResourceBarrier(&[
            transition(&coarse, D3D12_RESOURCE_STATE_COPY_SOURCE, rest),
            transition(texture, D3D12_RESOURCE_STATE_COPY_DEST, rest),
        ]);
        submit_and_wait(queue, list, fence, 3);

        let mut coverage = MipCoverage::of(&destination);
        assert!(coverage.has(0));
        assert!(!coverage.has(1));
        coverage.set(1, MipCoverage::of(&source).has(0));
        destination.capture_mip_sent(coverage, 3);
        assert!(!destination.capture_ready(2));
        assert!(destination.capture_ready(fence.GetCompletedValue()));
        destination
    }
}

fn assert_event_texture_readback(
    adapter: &IDXGIAdapter,
    fixture: Fixture,
    export: Option<&std::path::Path>,
) {
    use super::{Noted, Pending, Plan};

    let (mode, indirect) = match fixture {
        Fixture::Direct => ("direct", false),
        Fixture::Indirect => ("indirect", true),
        Fixture::Streamed => ("streamed", false),
        Fixture::Loaded => ("loaded", true),
    };
    let multi_queue = matches!(fixture, Fixture::Loaded);

    // SAFETY: the resources, descriptors, allocator and list live until their
    // submitted commands finish. Each queue is done before the list is reset.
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
        let capture_queue: ID3D12CommandQueue = if multi_queue {
            device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .expect("a second direct queue for capture")
        } else {
            queue.clone()
        };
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
        let mut upload_desc = crate::poolheap::buffer_desc(copy_bytes);
        upload_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let upload = committed(
            &device,
            D3D12_HEAP_TYPE_UPLOAD,
            &upload_desc,
            D3D12_RESOURCE_STATE_GENERIC_READ,
        );
        let output = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &crate::poolheap::buffer_desc(4),
            D3D12_RESOURCE_STATE_COPY_DEST,
        );

        let mut mapped = std::ptr::null_mut();
        upload
            .Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
            .expect("map upload");
        let contents = std::slice::from_raw_parts_mut(mapped.cast::<u8>(), copy_bytes as usize);
        contents[..4].copy_from_slice(&INITIAL.to_le_bytes());
        for (i, n) in GROUPS.iter().enumerate() {
            let at = GROUPS_AT as usize + i * 4;
            contents[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        for (at, word) in samples(&footprints) {
            contents[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        upload.Unmap(0, None);
        list.CopyBufferRegion(&output, 0, &upload, 0, 4);
        let rest = D3D12_RESOURCE_STATES(
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0
                | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0
                | D3D12_RESOURCE_STATE_COPY_SOURCE.0,
        );
        list.ResourceBarrier(&[transition(
            &output,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        let (owner, ready_at) = if matches!(fixture, Fixture::Streamed) {
            let owner = reconstruct_streamed_texture(
                (&device, &allocator, &list),
                (&queue, &fence),
                (&texture, &upload),
                &footprints,
                rest,
            );
            (owner, 3)
        } else {
            for (index, footprint) in footprints.iter().enumerate() {
                upload_subresource(&list, &texture, &upload, *footprint, index as u32);
            }
            list.ResourceBarrier(&[transition(&texture, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
            submit_and_wait(&queue, &list, &fence, 1);
            let owner = if multi_queue {
                Hosted::capture_loaded_fixture(texture.clone(), rest)
            } else {
                Hosted::capture_fixture(texture.clone(), rest)
            };
            owner.capture_sent(1);
            (owner, 1)
        };
        assert_eq!(owner.capture_loaded(), multi_queue);
        reset_list(&allocator, &list);
        let host_list =
            crate::host::HostList::from_d3d12(list.clone(), None).expect("a capture list");

        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MipLevels: 2,
                    ..Default::default()
                },
            },
        };
        let noted = Noted::EventSrv(texture.as_raw() as usize, Arc::downgrade(&owner), srv);
        assert!(
            super::view_of(
                &mut Plan::default(),
                0,
                noted.clone(),
                vec![texture.clone()],
                u32::MAX,
                ready_at - 1
            )
            .is_err()
        );
        let mut plan = Plan::default();
        let view = super::view_of(
            &mut plan,
            0,
            noted,
            vec![texture.clone()],
            u32::MAX,
            fence.GetCompletedValue(),
        )
        .expect("capture accepts the texture once the upload is complete");
        let output_index = plan.index(&output);
        plan.read(output_index, 0, 4, 4, true);
        let mut manifest = texture_manifest(view, output_index, indirect);
        let mut planned = plan.resources;
        super::rebase(&device, &mut manifest, &mut planned).expect("plan the synthetic resources");
        let (mut copied, after, end) =
            super::layout(&device, &planned, &manifest).expect("layout the capture copies");
        let indirect_at = indirect.then_some(end);
        let mut readback_desc =
            crate::poolheap::buffer_desc(end + if indirect { super::RECORD } else { 0 });
        readback_desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        let readback = committed(
            &device,
            D3D12_HEAP_TYPE_READBACK,
            &readback_desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let mut bad = copied.clone();
        let Some(viper_capture::capture::Copied::Buffer {
            before: offsets, ..
        }) = bad.get_mut(output_index as usize)
        else {
            panic!("the root UAV is copied as a buffer");
        };
        offsets[0] = readback_desc.Width - 1;
        let refused = super::record_copies(
            &device,
            &host_list,
            &planned,
            &manifest,
            &bad.iter().map(Some).collect::<Vec<_>>(),
            (&readback, None),
        )
        .expect_err("the producer must reject a buffer copy outside its readback");
        assert!(refused.contains("buffer range outside"));

        let before = copied.iter().map(Some).collect::<Vec<_>>();
        let refused = super::record_copies(
            &device,
            &host_list,
            &planned,
            &manifest,
            &before,
            (&readback, Some((&upload, u64::MAX, 0))),
        )
        .expect_err("the producer must reject an invalid indirect record before recording");
        assert!(refused.contains("indirect record outside"));
        let record = indirect_at.map(|at| (&upload, GROUPS_AT, at));
        super::record_copies_on(
            &device,
            &host_list,
            &planned,
            &manifest,
            &before,
            (&readback, record),
            !multi_queue,
        )
        .expect("record the production capture copies");

        let views: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })
            .expect("a shader-visible descriptor heap");
        device.CreateShaderResourceView(
            &texture,
            Some(&srv),
            views.GetCPUDescriptorHandleForHeapStart(),
        );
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
        let folder = PackageFolder::new(mode, export);
        let dxc = export.map(|_| {
            std::env::var_os("LARP_TEST_DXC")
                .filter(|p| !p.is_empty())
                .or_else(|| std::env::var_os("DXC").filter(|p| !p.is_empty()))
                .expect("set LARP_TEST_DXC or DXC to the installed HLSL compiler when exporting a replay package")
        });
        let shader = compile_fixture_shader(SHADER, &folder, dxc.as_deref());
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
        list.SetDescriptorHeaps(&[Some(views.clone())]);
        list.SetComputeRootSignature(&root);
        list.SetComputeRootDescriptorTable(0, views.GetGPUDescriptorHandleForHeapStart());
        list.SetComputeRootUnorderedAccessView(1, output.GetGPUVirtualAddress());
        list.SetPipelineState(&pipeline);
        list.ResourceBarrier(&[transition(
            &output,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);
        let signature = indirect.then(|| {
            let arg = D3D12_INDIRECT_ARGUMENT_DESC {
                Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH,
                ..Default::default()
            };
            let desc = D3D12_COMMAND_SIGNATURE_DESC {
                ByteStride: super::RECORD as u32,
                NumArgumentDescs: 1,
                pArgumentDescs: &arg,
                NodeMask: 0,
            };
            let mut signature: Option<ID3D12CommandSignature> = None;
            device
                .CreateCommandSignature(&desc, None, &mut signature)
                .expect("a dispatch-only signature");
            signature.expect("the indirect signature")
        });
        if let Some(signature) = &signature {
            list.ExecuteIndirect(signature, 1, &upload, GROUPS_AT, None, 0);
        } else {
            list.Dispatch(GROUPS[0], GROUPS[1], GROUPS[2]);
        }
        list.ResourceBarrier(&[transition(
            &output,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        let outputs = after.iter().map(Option::as_ref).collect::<Vec<_>>();
        super::record_copies_on(
            &device,
            &host_list,
            &planned,
            &manifest,
            &outputs,
            (&readback, None),
            !multi_queue,
        )
        .expect("record package outputs after the shader read");
        super::mark_outputs(&mut copied, &after);
        let capture_at = ready_at + 1;
        submit_and_wait(&capture_queue, &list, &fence, capture_at);
        device
            .GetDeviceRemovedReason()
            .expect("the GPU remains available");

        let pending = Pending {
            id: 1,
            list: host_list.id(),
            ordinal: Some(capture_at),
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
            indirect: indirect_at,
            gameplay: None,
            feedback: None,
        };
        let written = super::finish_package(&folder.path, pending)
            .expect("write the production capture format");
        let package =
            viper_capture::Package::open(&folder.path).expect("reopen the synthetic package");
        assert_eq!(package.manifest, written);
        assert_package(&package, output_index, indirect);
        if export.is_some() {
            eprintln!("synthetic package: {}", folder.path.display());
        }
    }
}
