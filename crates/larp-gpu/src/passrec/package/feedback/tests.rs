use super::super::event_copy_tests::{committed, rx_6700_xt, submit_and_wait, warp};
use super::*;
use crate::host::transition;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Dxgi::{Common::DXGI_FORMAT_R32_TYPELESS, IDXGIAdapter};

const LANES: usize = 64;
const WORD_BYTES: u64 = size_of::<u32>() as u64;
const OUTPUT_BYTES: u64 = LANES as u64 * WORD_BYTES;
const HEAP_SLOTS: u32 = 64;
const SELECTORS: u32 = 7;

#[test]
fn incomplete_bitmap_or_reused_binding_cannot_certify_a_package() {
    let mut bytes = vec![0; BYTES as usize];
    assert!(bitmap(&bytes, HEAP_SLOTS).is_err());
    bytes[0] = 4;
    bytes[4] = 4;
    let slots = bitmap(&bytes, HEAP_SLOTS).unwrap();
    assert_eq!(slots, [2, 34]);
    assert!(bitmap(&bytes, 34).is_err());
    bytes[BYTES as usize - 4] = 1;
    assert!(bitmap(&bytes, HEAP_SLOTS).is_err());
    let describe = |slot| HeapView {
        slot,
        view: View::NullCbv,
    };
    let book = descriptor_stamps::StampBook::new(HEAP_SLOTS);
    drop(book.begin(2).unwrap());
    let proof = [(2, book.stamp(2).unwrap())];
    let views = [describe(2), describe(34)];
    assert!(
        certify_slots(&slots, &views[..1], &proof)
            .unwrap_err()
            .contains("uncopied slot 34")
    );
    certify_slots(&slots, &views, &proof).unwrap();
    drop(book.begin(2).unwrap());
    drop(book.begin(2).unwrap());
    assert!(
        certify_slots(&slots, &views, &proof)
            .unwrap_err()
            .contains("slot 2 changed")
    );
}

fn shader() -> Vec<u8> {
    let mut code = vec![
        0xbe85_0380, // s_mov_b32 s5, 0 (heap address high word)
        0x3404_0082, // v_lshlrev_b32 v2, 2, v0 (buffer byte offset)
        0xf408_0202,
        (125 << 25) | (SELECTORS * 32), // s_load_dwordx4 s[8:11], s[4:5], selector slot
        0xe030_1000,
        0x8002_0102, // buffer_load_dword v1, v2, s[8:11], 0 offen
        0x4a06_0001, // v_add_nc_u32 v3, s1, v0 (value to store)
        0xbe94_037e, // s_mov_b32 s20, exec_lo
    ];
    let retry = code.len() as i16;
    code.extend([
        0x7e20_0501, // v_readfirstlane_b32 s16, v1
        0x7d84_0210, // v_cmp_eq_u32 vcc_lo, s16, v1
        0xbe95_3c6a, // s_and_saveexec_b32 s21, vcc_lo
        0xf408_0302,
        16 << 25, // s_load_dwordx4 s[12:15], s[4:5], s16
        0xe070_1000,
        0x8003_0302, // buffer_store_dword v3, v2, s[12:15], 0 offen
        0x897e_157e, // s_xor_b32 exec_lo, exec_lo, s21 (lanes still waiting)
    ]);
    let back = (retry - (code.len() as i16 + 1)) as u16;
    code.extend([0xbf89_0000 | u32::from(back), 0xbefe_0314, 0xbf81_0000]);
    // Replace the synthetic builder's table parameter in s4 with the resource heap.
    viper_capture::synthetic::console_compute(&code, 0, &[], &[(0x9c, 5)])
}

#[test]
fn watched_dispatch_records_lane_indices_and_preserves_writes_on_warp() {
    check(&warp());
}

#[test]
#[ignore = "requires a Radeon RX 6700 XT"]
fn watched_dispatch_records_lane_indices_and_preserves_writes_on_rx_6700_xt() {
    check(&rx_6700_xt());
}

#[test]
#[ignore = "requires an RX 6700 XT and a local VIPER_FEEDBACK_TEST_PACKAGE"]
fn alternate_pipeline_compiles_for_a_saved_compute_package_on_rx_6700_xt() {
    let path = std::env::var_os("VIPER_FEEDBACK_TEST_PACKAGE").expect("local package path");
    let package = viper_capture::Package::open(Path::new(&path)).expect("local package");
    let manifest = &package.manifest;
    let translation = &manifest.translation;
    let console = package
        .blob(translation.console.as_deref().expect("console shader"))
        .unwrap();
    let original = package.blob(&translation.dxil).unwrap();
    let options = viper_capture::shader::options(&translation.settings);
    assert!(!viper_capture::shader::widens_all(&translation.settings));
    let alternate = emit::with_options(&options, || {
        assert_eq!(emit::translate(&console).unwrap().dxil, original);
        emit::translate_with_descriptor_feedback(&console).unwrap()
    });
    // SAFETY: the tested device and shader bytes outlive the pipeline creation call.
    unsafe {
        let mut device = None;
        D3D12CreateDevice(&rx_6700_xt(), D3D_FEATURE_LEVEL_12_0, &mut device)
            .expect("the Radeon device");
        let device = device.unwrap();
        make_pipeline(&device, manifest.root.clone(), &alternate.dxil)
            .expect("saved shader feedback PSO");
        device
            .GetDeviceRemovedReason()
            .expect("a live device after compilation");
    }
}

fn check(adapter: &IDXGIAdapter) {
    let options = emit::Options::from_vars(
        |_| None,
        emit::HostModel {
            max_wave: 32,
            ..Default::default()
        },
    );
    let shader = emit::with_options(&options, || {
        emit::translate_with_descriptor_feedback(&shader())
    })
    .expect("translate the synthetic descriptor waterfall");
    assert_eq!(shader.user_data_dwords(), 4);
    let root = RootLayout {
        flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED.0 as u32,
        parameters: std::iter::once(Parameter::Constants {
            register: 0,
            space: emit::USER_DATA_SPACE,
            count: 4,
        })
        .chain(shader.root_srvs.iter().map(|&register| Parameter::Srv {
            register: register.into(),
            space: emit::ROOT_CBV_SPACE,
            flags: D3D12_ROOT_DESCRIPTOR_FLAG_DATA_VOLATILE.0 as u32,
        }))
        .collect(),
        static_samplers: Vec::new(),
        visibility: Vec::new(),
    };
    assert_eq!(shader.root_uavs, [SLOT_DESCRIPTOR_FEEDBACK]);
    // SAFETY: resources, heaps and descriptors stay live until the list finishes.
    unsafe {
        let mut device = None;
        D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a D3D12 device");
        let device: ID3D12Device = device.unwrap();
        let pipeline = make_pipeline(&device, root, &shader.dxil).expect("the feedback pipeline");
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: HEAP_SLOTS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
            .expect("a shader-visible descriptor heap");
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
            .expect("a direct queue");
        let fence: ID3D12Fence = device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .expect("a completion fence");
        let feedback = Buffers::new(&device).expect("bounded feedback buffers");
        // The second pass reuses descriptor 2 for a new resource and changes the other index.
        // The first pass sets two bits in one word, the second crosses a bitmap word.
        let mut retained_outputs = Vec::new();
        for (n, slots) in [[2u32, 3], [2, 34]].into_iter().enumerate() {
            let tag = 100 * (n as u32 + 1);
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
                .expect("an open direct command list");
            let plain = |bytes| D3D12_RESOURCE_DESC {
                Flags: D3D12_RESOURCE_FLAG_NONE,
                ..crate::poolheap::buffer_desc(bytes)
            };
            let zero = committed(
                &device,
                D3D12_HEAP_TYPE_UPLOAD,
                &plain(HEAP_SLOTS as u64 * WORD_BYTES),
                D3D12_RESOURCE_STATE_GENERIC_READ,
            );
            let mut mapped = std::ptr::null_mut();
            zero.Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
                .expect("map zero upload");
            assert!(!mapped.is_null());
            std::ptr::write_bytes(mapped.cast::<u32>(), 0, HEAP_SLOTS as usize);
            zero.Unmap(0, None);
            let selectors = committed(
                &device,
                D3D12_HEAP_TYPE_UPLOAD,
                &plain(OUTPUT_BYTES),
                D3D12_RESOURCE_STATE_GENERIC_READ,
            );
            selectors
                .Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))
                .expect("map input indices");
            for lane in 0..LANES {
                mapped.cast::<u32>().add(lane).write(slots[lane % 2] * 32);
            }
            selectors.Unmap(0, None);
            let cpu = |slot: u32| {
                let mut at = heap.GetCPUDescriptorHandleForHeapStart();
                at.ptr += slot as usize
                    * device
                        .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
                        as usize;
                at
            };
            device.CreateShaderResourceView(
                &selectors,
                Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_R32_TYPELESS,
                    ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Buffer: D3D12_BUFFER_SRV {
                            NumElements: LANES as u32,
                            Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                            ..Default::default()
                        },
                    },
                }),
                cpu(SELECTORS),
            );
            let readback = committed(
                &device,
                D3D12_HEAP_TYPE_READBACK,
                &plain(4 * OUTPUT_BYTES),
                D3D12_RESOURCE_STATE_COPY_DEST,
            );
            let outputs = slots.map(|slot| {
                let output = committed(
                    &device,
                    D3D12_HEAP_TYPE_DEFAULT,
                    &crate::poolheap::buffer_desc(OUTPUT_BYTES),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                );
                let d = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: DXGI_FORMAT_R32_TYPELESS,
                    ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Buffer: D3D12_BUFFER_UAV {
                            NumElements: LANES as u32,
                            Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                            ..Default::default()
                        },
                    },
                };
                device.CreateUnorderedAccessView(
                    &output,
                    None::<&ID3D12Resource>,
                    Some(&d),
                    cpu(slot),
                );
                list.CopyBufferRegion(&output, 0, &zero, 0, OUTPUT_BYTES);
                list.ResourceBarrier(&[transition(
                    &output,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                output
            });
            for (i, output) in outputs.iter().enumerate() {
                list.CopyBufferRegion(&readback, i as u64 * OUTPUT_BYTES, output, 0, OUTPUT_BYTES);
                list.ResourceBarrier(&[transition(
                    output,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                )]);
            }
            feedback.clear(&list);
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetComputeRootSignature(&pipeline.root);
            list.SetPipelineState(&pipeline.state);
            list.SetComputeRoot32BitConstants(0, 4, [0, tag, 0, 0].as_ptr().cast(), 0);
            for i in 0..shader.root_srvs.len() {
                // Raw UAV windows all start at 0, so any shift metadata is zero.
                list.SetComputeRootShaderResourceView(i as u32 + 1, zero.GetGPUVirtualAddress());
            }
            list.SetComputeRootUnorderedAccessView(
                pipeline.layout.parameters.len() as u32,
                feedback.gpu.GetGPUVirtualAddress(),
            );
            list.Dispatch(1, 1, 1);
            feedback.copy(&list);
            for (i, output) in outputs.iter().enumerate() {
                list.ResourceBarrier(&[transition(
                    output,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                list.CopyBufferRegion(
                    &readback,
                    (2 + i as u64) * OUTPUT_BYTES,
                    output,
                    0,
                    OUTPUT_BYTES,
                );
            }
            submit_and_wait(&queue, &list, &fence, n as u64 + 1);
            let mut expected = [slots[0], slots[1], SELECTORS];
            expected.sort_unstable();
            assert_eq!(feedback.slots(HEAP_SLOTS).unwrap(), expected);
            readback
                .Map(
                    0,
                    Some(&D3D12_RANGE {
                        Begin: 0,
                        End: 4 * OUTPUT_BYTES as usize,
                    }),
                    Some(&mut mapped),
                )
                .expect("map dynamic UAV writes");
            assert!(!mapped.is_null());
            let words = std::slice::from_raw_parts(mapped.cast::<u32>(), 4 * LANES);
            let (before, words) = words.split_at(2 * LANES);
            assert!(before.iter().all(|&word| word == 0));
            for (i, actual) in words.iter().enumerate() {
                let lane = i % LANES;
                let descriptor = i / LANES;
                assert_eq!(
                    *actual,
                    if lane % 2 == descriptor {
                        tag + lane as u32
                    } else {
                        0
                    },
                    "pass {n}, slot {}, lane {lane}",
                    slots[descriptor]
                );
            }
            readback.Unmap(0, Some(&D3D12_RANGE::default()));
            retained_outputs.extend(outputs);
        }
    }
}
