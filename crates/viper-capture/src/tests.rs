use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::synthetic::{Layout, Synthetic, Written};
use crate::*;

mod draws;

/// A fresh folder outside any repository, for one test.
fn folder(test: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir()
        .join(format!("viper-capture-test-{}", std::process::id()))
        .join(format!("{test}-{}", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn dwords(values: impl IntoIterator<Item = u32>) -> Vec<u8> {
    values.into_iter().flat_map(u32::to_le_bytes).collect()
}

/// A DXBC container whose only part is a `PSV0` listing `bindings`.
fn container(bindings: &[(u32, u32, u32, u32)]) -> Vec<u8> {
    let info = 24u32;
    let mut psv = dwords([info]);
    psv.extend(vec![0u8; info as usize]);
    psv.extend(dwords([bindings.len() as u32, 16]));
    for &(kind, space, lower, upper) in bindings {
        psv.extend(dwords([kind, space, lower, upper]));
    }
    let mut c = b"DXBC".to_vec();
    c.extend([0u8; 16]);
    c.extend(dwords([1, 0, 1, 36]));
    c.extend(b"PSV0");
    c.extend(dwords([psv.len() as u32]));
    c.extend(psv);
    let total = c.len() as u32;
    c[24..28].copy_from_slice(&total.to_le_bytes());
    c
}

fn synthetic(layout: Layout) -> Synthetic<'static> {
    Synthetic {
        program: "0123456789abcdef",
        dxil: b"DXBC not a real shader",
        layout,
        constants: vec![7, 9],
        inputs: vec![dwords(0..16), dwords(0..16)],
        outputs: vec![Written {
            initial: vec![0; 64],
            expected: dwords((0..16).map(|i| i * 3)),
        }],
        dispatch: [1, 1, 1],
    }
}

#[test]
fn a_synthetic_package_is_read_back_as_written() {
    for layout in [Layout::RootViews { space: 1 }, Layout::Table] {
        let dir = folder("read-back");
        let written = synthetic::write(&dir, &synthetic(layout)).expect("written");
        let package = Package::open(&dir).expect("read");
        assert_eq!(package.manifest, written);
        assert_eq!(package.manifest.outputs[0].resource, 2);
        assert_eq!(
            package.manifest.outputs[0].hash,
            output_hash([&dwords((0..16).map(|i| i * 3))[..]])
        );
        let blobs = std::fs::read_dir(dir.join(package::BLOBS)).unwrap().count();
        assert_eq!(
            blobs, 2,
            "the DXIL and one blob for both identical inputs; the output starts as zeros"
        );
        assert_eq!(package.bytes_or_zeros(None, 8).unwrap(), vec![0; 8]);
        if layout == Layout::Table {
            assert_eq!(package.manifest.heap.size, 3);
            assert!(package.manifest.heap.views[2].view.writes());
        }
    }
}

#[test]
fn a_synthetic_package_can_hold_a_console_program_and_its_settings() {
    let dir = folder("console");
    let written = synthetic::write_with(&dir, &synthetic(Layout::Table), |w, m| {
        m.translation.console = Some(w.blob(b"a console container")?);
        m.translation.settings = BTreeMap::from([("LARP_JOIN_EDGES".into(), "1".into())]);
        Ok(())
    })
    .expect("written");
    let package = Package::open(&dir).expect("read");
    assert_eq!(package.manifest, written);
    let console = package.manifest.translation.console.as_deref().unwrap();
    assert_eq!(package.blob(console).unwrap(), b"a console container");
    assert_eq!(
        package.manifest.translation.settings["LARP_JOIN_EDGES"],
        "1"
    );
}

/// `manifest.json` of a fresh synthetic package, changed by `edit`, then read.
fn read_edited(test: &str, edit: impl FnOnce(&mut serde_json::Value)) -> Result<Package, String> {
    let dir = folder(test);
    synthetic::write(&dir, &synthetic(Layout::Table)).expect("written");
    let path = dir.join(package::MANIFEST);
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    edit(&mut json);
    std::fs::write(&path, json.to_string()).unwrap();
    Package::open(&dir)
}

#[test]
fn the_reader_refuses_what_it_does_not_know_or_cannot_replay() {
    let cases: Vec<(&str, Box<dyn FnOnce(&mut serde_json::Value)>)> = vec![
        ("unknown field", Box::new(|j| j["extra"] = 1.into())),
        (
            "unknown field",
            Box::new(|j| j["resources"][0]["colour"] = "red".into()),
        ),
        (
            "this reader knows",
            Box::new(|j| j["schema"] = "viper.dispatch/2".into()),
        ),
        (
            "compute dispatches",
            Box::new(|j| j["program"]["stage"] = "pixel".into()),
        ),
        (
            "arguments for",
            Box::new(|j| {
                j["arguments"]
                    .as_array_mut()
                    .unwrap()
                    .pop()
                    .map(drop)
                    .unwrap_or(())
            }),
        ),
        (
            "constants for",
            Box::new(|j| j["arguments"][0]["constants"] = vec![1u32].into()),
        ),
        (
            "past the buffer",
            Box::new(|j| j["heap"]["views"][0]["view"]["elements"] = 17.into()),
        ),
        (
            "not writable",
            Box::new(|j| j["heap"]["views"][0]["view"]["kind"] = "uav-buffer".into()),
        ),
        (
            "past its 2 slots",
            Box::new(|j| j["heap"]["size"] = 2.into()),
        ),
        (
            "past the heap",
            Box::new(|j| j["arguments"][1]["table"] = 1.into()),
        ),
        (
            "not written through",
            Box::new(|j| j["outputs"][0]["resource"] = 0.into()),
        ),
        ("1 to 65535", Box::new(|j| j["dispatch"][1] = 0.into())),
        (
            "in order, apart",
            Box::new(|j| j["resources"][0]["ranges"][0]["bytes"] = 65.into()),
        ),
    ];
    for (n, (reason, edit)) in cases.into_iter().enumerate() {
        match read_edited(&format!("refused-{n}"), edit) {
            Ok(_) => panic!("case {n} ({reason}) was read"),
            Err(why) => assert!(
                why.contains(reason),
                "case {n}: {why:?} does not say {reason:?}"
            ),
        }
    }
}

#[test]
fn a_damaged_or_missing_blob_is_found_at_the_opening() {
    let dir = folder("damaged");
    let m = synthetic::write(&dir, &synthetic(Layout::RootViews { space: 0 })).expect("written");
    let input = m.resources[0].blobs()[0].to_owned();
    let path = dir.join(package::BLOBS).join(&input);
    std::fs::write(&path, b"other bytes").unwrap();
    assert!(Package::open(&dir).is_err_and(|e| e.contains("hash otherwise")));
    std::fs::remove_file(&path).unwrap();
    assert!(Package::open(&dir).is_err_and(|e| e.contains(&input)));
}

#[test]
fn a_blob_must_be_as_long_as_what_it_fills() {
    let dir = folder("length");
    let mut w = Writer::create(&dir).unwrap();
    let mut m = synthetic::write(
        &folder("length-source"),
        &synthetic(Layout::RootViews { space: 0 }),
    )
    .unwrap();
    m.translation.dxil = w.blob(b"dxil").unwrap();
    let short = w.blob(&[1; 60]).unwrap();
    for r in &mut m.resources {
        if let Resource::Buffer { ranges, .. } = r {
            ranges[0].blob = Some(short.clone());
        }
    }
    w.finish(&m).unwrap();
    assert!(Package::open(&dir).is_err_and(|e| e.contains("60 bytes where 64")));
}

#[test]
fn the_writer_refuses_a_folder_in_a_repository_and_blobs_it_did_not_write() {
    let tree = folder("tree");
    std::fs::create_dir_all(tree.join(".git")).unwrap();
    let inside = tree.join("captures").join("one");
    assert!(Writer::create(&inside).is_err_and(|e| e.contains("git work tree")));
    assert!(!inside.exists());
    let dir = folder("unwritten");
    let mut m = synthetic::write(&folder("unwritten-source"), &synthetic(Layout::Table)).unwrap();
    m.translation.dxil = hash(b"never written");
    assert!(
        Writer::create(&dir)
            .unwrap()
            .finish(&m)
            .is_err_and(|e| e.contains("was not written"))
    );
    let twice = folder("twice");
    synthetic::write(&twice, &synthetic(Layout::Table)).unwrap();
    assert!(Writer::create(&twice).is_err_and(|e| e.contains("holds a package")));
}

#[test]
fn bindings_are_held_against_the_root_signature() {
    let root = |layout| {
        synthetic::write(&folder("bindings"), &synthetic(layout))
            .unwrap()
            .root
    };
    let views = root(Layout::RootViews { space: 1 });
    let table = root(Layout::Table);
    let raw = container(&[(2, 0, 0, 0), (4, 1, 0, 1), (7, 1, 0, 0)]);
    assert_eq!(bindings::check(&raw, &views), Ok(()));
    assert!(bindings::check(&raw, &table).is_err_and(|e| e.contains("t0 space1")));
    let in_table = container(&[(2, 0, 0, 0), (4, 0, 0, 1), (7, 0, 0, 0)]);
    assert_eq!(bindings::check(&in_table, &table), Ok(()));
    let one_more = container(&[(4, 0, 0, 2)]);
    assert!(bindings::check(&one_more, &table).is_err_and(|e| e.contains("t2 space0")));
    let typed_root = container(&[(6, 1, 0, 0)]);
    assert!(bindings::check(&typed_root, &views).is_err_and(|e| e.contains("u0 space1")));
    let sampler = container(&[(1, 0, 0, 0)]);
    assert!(bindings::check(&sampler, &views).is_err());
    assert!(bindings::check(b"DXIL", &views).is_err_and(|e| e.contains("no DXBC")));
    assert!(bindings::check(&container(&[]), &views).is_ok());
}

#[test]
fn a_buffer_captured_from_further_on_keeps_whole_elements() {
    assert_eq!(capture_base(0x3_2345, &[4, 16]), 0x3_0000);
    assert_eq!(capture_base(0x3_2345, &[12]), 0x3_0000);
    assert_eq!(capture_base(0x2_0000, &[12]), 0);
    let structured = View::SrvBuffer {
        resource: 0,
        format: 0,
        first: 0x3_0000 / 12 + 5,
        elements: 2,
        stride: 12,
        raw: false,
    };
    let moved = structured.rebased(0x3_0000).expect("whole elements");
    assert_eq!(moved.buffer_bytes(), Some((12, 60, 24)));
    assert_eq!(
        structured.rebased(0x1_0000),
        None,
        "not a whole number of 12 bytes"
    );
    let constants = View::Cbv {
        resource: 0,
        offset: 0x1_0100,
        bytes: 256,
    };
    assert_eq!(
        constants.rebased(0x1_0000),
        Some(View::Cbv {
            resource: 0,
            offset: 0x100,
            bytes: 256
        })
    );
    assert_eq!(constants.rebased(0x2_0000), None, "past its first byte");
    let typed = View::UavBuffer {
        resource: 0,
        format: 2,
        first: 8,
        elements: 4,
        stride: 0,
        raw: false,
    };
    assert_eq!(typed.buffer_bytes(), Some((16, 128, 64)));
    let unknown = View::SrvBuffer {
        resource: 0,
        format: 200,
        first: 8,
        elements: 4,
        stride: 0,
        raw: false,
    };
    assert_eq!(unknown.buffer_bytes(), None);
}

#[test]
fn extents_merge_into_the_fewest_ranges() {
    assert_eq!(
        merge(vec![(100, 10), (0, 16), (8, 8), (110, 5), (200, 0)]),
        [(0, 16), (100, 15)]
    );
    assert_eq!(merge(vec![(0, 64), (16, 8)]), [(0, 64)]);
    assert!(merge(Vec::new()).is_empty());
}

/// What a capture plans for a dispatch reading a texture of two mips and writing two
/// ranges of a buffer through a root UAV, with no blob yet.
fn planned() -> Manifest {
    let mut m = synthetic::write(
        &folder("planned"),
        &synthetic(Layout::RootViews { space: 1 }),
    )
    .unwrap();
    let span = |offset, bytes| Span {
        offset,
        bytes,
        blob: None,
    };
    let sub = |row_bytes, rows| Subresource {
        row_bytes,
        rows,
        slices: 1,
        blob: None,
    };
    m.resources = vec![
        Resource::Buffer {
            bytes: 0x2000,
            uav: true,
            ranges: vec![span(0x100, 16), span(0x1000, 8)],
        },
        Resource::Texture {
            dimension: TextureDimension::Two,
            format: 42,
            width: 2,
            height: 2,
            layers: 1,
            mips: 2,
            planes: 1,
            uav: false,
            subresources: vec![sub(8, 2), sub(4, 1)],
        },
        Resource::Buffer {
            bytes: 64,
            uav: false,
            ranges: vec![span(0, 64)],
        },
    ];
    m.arguments = vec![
        Argument::Constants(vec![7, 9]),
        Argument::View {
            resource: Some(2),
            offset: 0,
        },
        Argument::View {
            resource: Some(2),
            offset: 0,
        },
        Argument::View {
            resource: Some(0),
            offset: 0x100,
        },
    ];
    m.outputs = Vec::new();
    m
}

#[test]
fn a_capture_becomes_a_package_from_its_read_back() {
    let mut readback = vec![0u8; 4096];
    for (at, len, value) in [
        (0, 16, 1),
        (16, 8, 2),
        (512, 8, 3),
        (768, 8, 4),
        (1024, 4, 5),
        (2048, 16, 6),
        (2064, 8, 7),
    ] {
        readback[at..at + len].fill(value);
    }
    let rows = |at, rows| capture::Rows {
        at,
        pitch: 256,
        rows,
        slices: 1,
    };
    let copied = [
        capture::Copied::Buffer {
            before: vec![0, 16],
            after: Some(vec![2048, 2064]),
        },
        capture::Copied::Texture {
            before: vec![rows(512, 2), rows(1024, 1)],
            after: None,
        },
        capture::Copied::Buffer {
            before: vec![3000],
            after: None,
        },
    ];
    let dir = folder("captured");
    let programs = |console: Option<&'static [u8]>| capture::Programs {
        dxil: b"dxil",
        console,
        partner: None,
    };
    let m = capture::write(
        &dir,
        planned(),
        &copied,
        programs(Some(b"console")),
        &readback,
    )
    .expect("written");
    let p = Package::open(&dir).expect("read");
    assert_eq!(p.manifest, m);
    let after = output_hash([&[6u8; 16][..], &[7; 8][..]]);
    assert_eq!(
        m.outputs,
        [Output {
            resource: 0,
            hash: after
        }]
    );
    let Resource::Texture { subresources, .. } = &m.resources[1] else {
        panic!("a texture")
    };
    let mip0 = p.blob(subresources[0].blob.as_deref().unwrap()).unwrap();
    assert_eq!(
        mip0,
        [[3u8; 8], [4; 8]].concat(),
        "rows without their pitch"
    );
    let Resource::Buffer { ranges, .. } = &m.resources[2] else {
        panic!("a buffer")
    };
    assert_eq!(ranges[0].blob, None, "all zeros: no blob");
    assert_eq!(
        p.blob(m.translation.console.as_deref().unwrap()).unwrap(),
        b"console"
    );
    let short = capture::write(
        &folder("short"),
        planned(),
        &copied,
        programs(None),
        &readback[..2060],
    );
    assert!(short.is_err_and(|e| e.contains("past the read-back")));
}

#[test]
fn the_interface_digest_names_every_part() {
    let a = interface_digest(&[&[1u32, 2], &"x"]);
    assert_eq!(a, interface_digest(&[&[1u32, 2], &"x"]));
    assert_ne!(a, interface_digest(&[&[1u32, 2], &"y"]));
    assert_ne!(a, interface_digest(&[&[1u32], &[2u32], &"x"]));
}

#[test]
fn buffers_hash_their_ranges_or_all_of_them() {
    let ranged = Resource::Buffer {
        bytes: 1024,
        uav: true,
        ranges: vec![
            Span {
                offset: 0,
                bytes: 16,
                blob: None,
            },
            Span {
                offset: 512,
                bytes: 32,
                blob: None,
            },
        ],
    };
    assert_eq!(regions(&ranged), [(0, 16), (512, 32)]);
    let whole = Resource::Buffer {
        bytes: 64,
        uav: true,
        ranges: Vec::new(),
    };
    assert_eq!(regions(&whole), [(0, 64)]);
}
