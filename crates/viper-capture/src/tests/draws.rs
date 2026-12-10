use super::{dwords, folder};
use crate::synthetic::draw::{self, D32_FLOAT, Plane, R32_FLOAT, R32_UINT, SyntheticDraw};
use crate::synthetic::{Layout, Synthetic, Written};
use crate::*;

const SIDE: u32 = 4;

fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    dwords(values.into_iter().map(f32::to_bits))
}

/// A quad over 4x4 targets: an integer target written, a float target added to, a depth
/// target at 1 drawn at 0.25.
fn synthetic() -> SyntheticDraw<'static> {
    let texels = (SIDE * SIDE) as usize;
    SyntheticDraw {
        program: "456f02b52910aabc",
        vertex: b"DXBC a vertex stage",
        pixel: b"DXBC a pixel stage",
        side: SIDE,
        positions: vec![
            [-1.0, -1.0, 0.25, 1.0],
            [-1.0, 1.0, 0.25, 1.0],
            [1.0, 1.0, 0.25, 1.0],
            [1.0, -1.0, 0.25, 1.0],
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        vertex_constants: vec![0.25f32.to_bits()],
        pixel_constants: vec![7, 9],
        texture: (0..16).collect(),
        targets: vec![
            Plane {
                format: R32_UINT,
                add: false,
                initial: vec![0; 4 * texels],
                expected: dwords((0..16).map(|i| i + 7)),
            },
            Plane {
                format: R32_FLOAT,
                add: true,
                initial: floats((0..16).map(|i| i as f32)),
                expected: floats((0..16).map(|i| 2.0 * i as f32)),
            },
        ],
        depth: Some(Plane {
            format: D32_FLOAT,
            add: false,
            initial: floats([1.0; 16]),
            expected: floats([0.25; 16]),
        }),
    }
}

#[test]
fn a_synthetic_draw_is_read_back_as_written() {
    let dir = folder("draw-read-back");
    let written = draw::write(&dir, &synthetic()).expect("written");
    let p = Package::open(&dir).expect("read");
    assert_eq!(p.manifest, written);
    assert_eq!(
        (
            p.manifest.schema.as_str(),
            p.manifest.program.stage.as_str()
        ),
        (DRAW_SCHEMA, "pixel")
    );
    assert_eq!(p.manifest.dispatch, None);
    let d = p.manifest.draw.as_ref().expect("a draw");
    assert_eq!(
        p.manifest.root.visibility,
        [1, 5, 5],
        "vertex, pixel, pixel"
    );
    let partner = d.partner.as_ref().expect("a vertex stage");
    assert_eq!(p.blob(&partner.dxil).unwrap(), b"DXBC a vertex stage");
    assert_eq!(
        p.manifest
            .outputs
            .iter()
            .map(|o| o.resource)
            .collect::<Vec<_>>(),
        [3, 4, 5],
        "both targets and the depth target, after the two buffers and the texture"
    );
    assert!(d.writes_depth());
    assert_eq!(check::writable(&p.manifest), [3, 4, 5]);
    let text = std::fs::read_to_string(dir.join(package::MANIFEST)).unwrap();
    assert!(!text.contains("\"dispatch\"") && !text.contains("\"planes\""));
}

#[test]
fn a_dispatch_package_is_written_as_before() {
    let dir = folder("dispatch-unchanged");
    let s = Synthetic {
        program: "0123456789abcdef",
        dxil: b"DXBC",
        layout: Layout::Table,
        constants: vec![1],
        inputs: vec![dwords(0..4)],
        outputs: vec![Written {
            initial: vec![0; 16],
            expected: dwords(0..4),
        }],
        dispatch: [2, 1, 1],
    };
    let m = synthetic::write(&dir, &s).expect("written");
    let text = std::fs::read_to_string(dir.join(package::MANIFEST)).unwrap();
    for key in ["\"draw\"", "\"visibility\"", "\"planes\""] {
        assert!(!text.contains(key), "{key} in a dispatch's manifest");
    }
    assert!(text.contains("\"dispatch\""));
    assert_eq!(m.dispatch, Some([2, 1, 1]));
    assert_eq!(m.calls_in_frame(), None);
}

#[test]
fn a_package_counts_its_calls_in_the_frame_by_its_kind() {
    let mut m = draw::write(&folder("calls"), &synthetic()).expect("written");
    m.capture
        .insert("dispatches_in_frame".to_owned(), "3".to_owned());
    assert_eq!(m.calls_in_frame(), None, "a draw counts its draws");
    m.capture
        .insert("draws_in_frame".to_owned(), "5".to_owned());
    assert_eq!(m.calls_in_frame(), Some(5.0));
}

/// A synthetic draw's `manifest.json`, changed by `edit`, then read.
fn read_edited(test: &str, edit: impl FnOnce(&mut serde_json::Value)) -> Result<Package, String> {
    let dir = folder(test);
    draw::write(&dir, &synthetic()).expect("written");
    let path = dir.join(package::MANIFEST);
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    edit(&mut json);
    std::fs::write(&path, json.to_string()).unwrap();
    Package::open(&dir)
}

#[test]
fn the_reader_refuses_a_draw_it_cannot_replay_faithfully() {
    let cases: Vec<(&str, Box<dyn FnOnce(&mut serde_json::Value)>)> = vec![
        (
            "vertex or pixel draws",
            Box::new(|j| j["program"]["stage"] = "compute".into()),
        ),
        (
            "the one its schema says",
            Box::new(|j| j["dispatch"] = serde_json::json!([1, 1, 1])),
        ),
        (
            "stage \"pixel\" in a \"viper.dispatch/1\" package",
            Box::new(|j| j["schema"] = SCHEMA.into()),
        ),
        (
            "no vertex stage",
            Box::new(|j| j["draw"]["partner"] = serde_json::Value::Null),
        ),
        (
            "with a pixel stage beside it",
            Box::new(|j| j["draw"]["partner"]["stage"] = "pixel".into()),
        ),
        (
            "multisampled",
            Box::new(|j| j["draw"]["state"]["samples"][0] = 4.into()),
        ),
        (
            "no index buffer",
            Box::new(|j| j["draw"]["index_buffer"] = serde_json::Value::Null),
        ),
        (
            "an index buffer of format",
            Box::new(|j| j["draw"]["index_buffer"]["format"] = 2.into()),
        ),
        (
            "past the buffer's",
            Box::new(|j| j["draw"]["vertex_buffers"][0]["bytes"] = 1000.into()),
        ),
        (
            "a buffer where a texture is drawn into",
            Box::new(|j| j["draw"]["targets"][0]["resource"] = 0.into()),
        ),
        (
            "past the texture's",
            Box::new(|j| j["draw"]["targets"][1]["mip"] = 1.into()),
        ),
        (
            "no vertex or no instance",
            Box::new(|j| j["draw"]["call"]["instances"] = 0.into()),
        ),
        (
            "visibilities for",
            Box::new(|j| {
                j["root"]["visibility"]
                    .as_array_mut()
                    .unwrap()
                    .pop()
                    .map(drop)
                    .unwrap_or(())
            }),
        ),
        (
            "b0 space0 is declared twice",
            Box::new(|j| j["root"]["visibility"][0] = 5.into()),
        ),
        (
            "not written through",
            Box::new(|j| j["draw"]["depth"]["flags"] = READ_ONLY_DEPTH.into()),
        ),
        (
            "subresources where it has 2",
            Box::new(|j| j["resources"][5]["planes"] = 2.into()),
        ),
        (
            "unknown field",
            Box::new(|j| j["draw"]["state"]["tessellation"] = 1.into()),
        ),
    ];
    for (n, (reason, edit)) in cases.into_iter().enumerate() {
        match read_edited(&format!("draw-refused-{n}"), edit) {
            Ok(_) => panic!("case {n} ({reason}) was read"),
            Err(why) => assert!(
                why.contains(reason),
                "case {n}: {why:?} does not say {reason:?}"
            ),
        }
    }
}

#[test]
fn a_depth_target_of_two_planes_has_a_subresource_for_each() {
    let read = read_edited("planes", |j| {
        let depth = &mut j["resources"][5];
        depth["planes"] = 2.into();
        let first = depth["subresources"][0].clone();
        depth["subresources"].as_array_mut().unwrap().push(first);
    });
    let p = read.expect("two planes, two subresources");
    let Resource::Texture { planes, .. } = &p.manifest.resources[5] else {
        panic!("a texture")
    };
    assert_eq!(*planes, 2);
}

#[test]
fn a_damaged_partner_is_found_at_the_opening() {
    let dir = folder("draw-damaged");
    let m = draw::write(&dir, &synthetic()).expect("written");
    let partner = m.draw.unwrap().partner.unwrap().dxil;
    std::fs::write(dir.join(package::BLOBS).join(&partner), b"other bytes").unwrap();
    assert!(Package::open(&dir).is_err_and(|e| e.contains("hash otherwise")));
}

#[test]
fn a_captured_draw_becomes_a_package_with_its_other_stage() {
    let mut planned = draw::write(&folder("draw-planned"), &synthetic()).unwrap();
    planned.outputs.clear();
    planned
        .draw
        .as_mut()
        .unwrap()
        .partner
        .as_mut()
        .unwrap()
        .dxil = String::new();
    let mut readback = Vec::new();
    let mut copied = Vec::new();
    let mut at = |len: usize, fill: u8| {
        let here = readback.len() as u64;
        readback.extend(std::iter::repeat_n(fill, len));
        here
    };
    let rows = |at: u64| capture::Rows {
        at,
        pitch: 16,
        rows: SIDE,
        slices: 1,
    };
    for (i, r) in planned.resources.iter_mut().enumerate() {
        let fill = i as u8 + 1;
        match r {
            Resource::Buffer { ranges, .. } => {
                let before = ranges.iter().map(|s| at(s.bytes as usize, fill)).collect();
                copied.push(capture::Copied::Buffer {
                    before,
                    after: None,
                });
            }
            Resource::Texture { subresources, .. } => {
                subresources.iter_mut().for_each(|s| s.blob = None);
                let before = vec![rows(at(64, fill))];
                let after = (i >= 3).then(|| vec![rows(at(64, fill + 10))]);
                copied.push(capture::Copied::Texture { before, after });
            }
        }
    }
    let dir = folder("draw-captured");
    let programs = capture::Programs {
        dxil: b"DXBC a pixel stage",
        console: Some(b"a console pixel program"),
        partner: Some((b"DXBC a vertex stage", None)),
    };
    let m = capture::write(&dir, planned, &copied, programs, &readback).expect("written");
    let p = Package::open(&dir).expect("read");
    assert_eq!(p.manifest, m);
    let partner = m.draw.as_ref().unwrap().partner.as_ref().unwrap();
    assert_eq!(p.blob(&partner.dxil).unwrap(), b"DXBC a vertex stage");
    assert_eq!(
        m.outputs,
        [3u8, 4, 5].map(|i| Output {
            resource: u32::from(i),
            hash: output_hash([&[i + 11; 64][..]]),
        }),
        "both targets and the depth target, as copied after the draw"
    );
}

/// A DXBC container of `parts`.
pub fn container(parts: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut at = 32 + 4 * parts.len() as u32;
    let mut c = b"DXBC".to_vec();
    c.extend([0u8; 16]);
    c.extend(dwords([1, 0, parts.len() as u32]));
    for (_, data) in parts {
        c.extend(dwords([at]));
        at += 8 + data.len() as u32;
    }
    for (fourcc, data) in parts {
        c.extend(*fourcc);
        c.extend(dwords([data.len() as u32]));
        c.extend(data);
    }
    let total = c.len() as u32;
    c[24..28].copy_from_slice(&total.to_le_bytes());
    c
}

/// A `PSV0` part listing `bindings` (kind, space, lower, upper).
pub fn psv(bindings: &[(u32, u32, u32, u32)]) -> Vec<u8> {
    let mut psv = dwords([24]);
    psv.extend([0u8; 24]);
    psv.extend(dwords([bindings.len() as u32, 16]));
    for &(kind, space, lower, upper) in bindings {
        psv.extend(dwords([kind, space, lower, upper]));
    }
    psv
}

#[test]
fn a_stage_binds_only_what_is_visible_to_it_and_keeps_its_signatures() {
    let m = draw::write(&folder("visible"), &synthetic()).unwrap();
    let (vertex, pixel) = (
        bindings::visibility("vertex"),
        bindings::visibility("pixel"),
    );
    let texture = container(&[(b"PSV0", psv(&[(2, 0, 0, 0), (3, 0, 0, 0)]))]);
    assert_eq!(bindings::check_for(&texture, &m.root, pixel), Ok(()));
    assert!(
        bindings::check_for(&texture, &m.root, vertex).is_err_and(|e| e.contains("t0 space0")),
        "the table is the pixel stage's"
    );
    assert_eq!(bindings::check(&texture, &m.root), Ok(()), "any stage");
    let outputs = |n: u8| container(&[(b"PSV0", psv(&[])), (b"OSG1", vec![n; 8])]);
    assert_eq!(bindings::same_signatures(&outputs(1), &outputs(1)), Ok(()));
    assert!(bindings::same_signatures(&outputs(1), &outputs(2)).is_err_and(|e| e.contains("OSG1")));
    let none = container(&[(b"PSV0", psv(&[]))]);
    assert!(bindings::same_signatures(&outputs(1), &none).is_err());
    assert_eq!(bindings::visibility("compute"), 0);
}

#[test]
fn a_read_only_view_keeps_the_depth_target_unwritten() {
    let mut d = draw::write(&folder("read-only"), &synthetic())
        .unwrap()
        .draw
        .unwrap();
    assert!(d.writes_depth());
    d.depth.as_mut().unwrap().flags = READ_ONLY_DEPTH;
    assert!(!d.writes_depth());
    assert_eq!(d.written(), [3, 4]);
    d.state.depth_stencil.stencil = true;
    assert!(d.writes_depth(), "its stencil plane is still written");
    d.depth.as_mut().unwrap().flags |= READ_ONLY_STENCIL;
    assert!(!d.writes_depth());
}
