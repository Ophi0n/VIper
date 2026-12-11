//! Packages made from synthetic programs, for tests: a DXIL container (an HLSL shader
//! compiled by dxc, or a synthetic console program the translator translated), raw input
//! and output buffers, root constants, and the outputs a reference (the console
//! interpreter, or Rust) says the dispatch writes. Nothing of the title's. Draws are made
//! by [`draw`].

pub mod draw;

use std::collections::BTreeMap;
use std::path::Path;

use crate::manifest::*;
use crate::package::Writer;
use crate::verdict::output_hash;

/// Packs synthetic console compute code, wave32 with 64 threads per group.
/// Views give the descriptor kind and table offset. Metadata overrides give
/// a dword's byte offset from the shader record and its value.
pub fn console_compute(
    code: &[u32],
    lds_granules: u32,
    views: &[(u8, u32)],
    metadata: &[(usize, u32)],
) -> Vec<u8> {
    const ABSENT: u64 = 0xDEAD_BEEF_DEAD_BEEF;
    const RECORD: usize = 0x68;
    const STAGE_DATA: usize = RECORD + 0x54;
    const LAYOUT: usize = STAGE_DATA + 0x34;
    const USED: usize = LAYOUT + 2 * 20;
    let code_at = USED + views.len() * 20;
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut payload = vec![0u8; code_at];
    let put32 = |p: &mut [u8], at: usize, v: u32| p[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put64 = |p: &mut [u8], at: usize, v: u64| p[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put64(&mut payload, 0, 6);
    for slot in (0x08..RECORD).step_by(8) {
        put64(
            &mut payload,
            slot,
            if slot == 0x60 { RECORD as u64 } else { ABSENT },
        );
    }
    put64(&mut payload, RECORD, code_at as u64);
    put64(&mut payload, RECORD + 0x08, code.len() as u64);
    put32(&mut payload, RECORD + 0x14, 1 << 5);
    put64(&mut payload, RECORD + 0x28, LAYOUT as u64);
    put64(&mut payload, RECORD + 0x30, USED as u64);
    put32(&mut payload, RECORD + 0x38, 2);
    put32(&mut payload, RECORD + 0x3c, views.len() as u32);
    put32(&mut payload, RECORD + 0x50, 8);
    put32(&mut payload, STAGE_DATA + 0x24, 5 << 1 | 1 << 7 | lds_granules << 15);
    put32(&mut payload, STAGE_DATA + 0x28, 64);
    put32(&mut payload, STAGE_DATA + 0x2c, 1);
    put32(&mut payload, STAGE_DATA + 0x30, 1);
    // Root constants in s0..s3, the table in s4 and group ID in s5.
    put32(&mut payload, LAYOUT + 8, 4);
    put32(&mut payload, LAYOUT + 20, 3);
    put32(&mut payload, LAYOUT + 20 + 8, 1);
    payload[LAYOUT + 20 + 16] = 4;
    payload[LAYOUT + 20 + 17] = 1;
    for (n, &(kind, offset)) in views.iter().enumerate() {
        let at = USED + 20 * n;
        payload[at..at + 2].copy_from_slice(&[kind, 3]);
        put32(&mut payload, at + 4, offset);
        payload[at + 16..at + 19].copy_from_slice(&[4, 4, 1]);
    }
    for &(at, value) in metadata {
        put32(&mut payload, RECORD + at, value);
    }
    payload.extend(&code);

    let mut fssm = b"FSSM".to_vec();
    fssm.extend(0x101u32.to_le_bytes());
    fssm.extend((payload.len() as u64).to_le_bytes());
    fssm.extend(&payload);
    let packed = stored_zlib(&fssm);
    let mut blob = b"XBCH".to_vec();
    blob.extend(3u32.to_le_bytes());
    blob.extend((packed.len() as u64).to_le_bytes());
    blob.extend((fssm.len() as u64).to_le_bytes());
    blob.extend(&packed);
    let mut part = vec![0u8; 0x18];
    part.extend(b"XDAT");
    for word in [1, 0x24, 0x0d, 0x30, blob.len() as u32] {
        part.extend(word.to_le_bytes());
    }
    part.extend(&blob);
    let mut dxbc = b"DXBC".to_vec();
    dxbc.extend([0; 16]);
    dxbc.extend([1, 0, 0, 0]);
    for word in [0x24 + 8 + part.len() as u32, 1, 0x24] {
        dxbc.extend(word.to_le_bytes());
    }
    dxbc.extend(b"DXIL");
    dxbc.extend((part.len() as u32).to_le_bytes());
    dxbc.extend(&part);
    dxbc
}

fn stored_zlib(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut chunks = data.chunks(0xFFFF).peekable();
    while let Some(chunk) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        out.extend((chunk.len() as u16).to_le_bytes());
        out.extend((!(chunk.len() as u16)).to_le_bytes());
        out.extend(chunk);
    }
    let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % 65521;
        (a, (b + a) % 65521)
    });
    out.extend((b << 16 | a).to_be_bytes());
    out
}

/// Where the buffers are bound. Constants, if any, are root constants at `b0 space0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Root SRVs `t0..` and root UAVs `u0..` in `space`, a root parameter each.
    RootViews { space: u32 },
    /// One table in `space0`: raw views `t0..` of the inputs then `u0..` of the outputs,
    /// at heap slots 0 on.
    Table,
}

/// An output buffer: its bytes before the dispatch and after it.
pub struct Written {
    pub initial: Vec<u8>,
    pub expected: Vec<u8>,
}

pub struct Synthetic<'a> {
    pub program: &'a str,
    pub dxil: &'a [u8],
    pub layout: Layout,
    pub constants: Vec<u32>,
    pub inputs: Vec<Vec<u8>>,
    pub outputs: Vec<Written>,
    pub dispatch: [u32; 3],
}

/// `bytes` as a blob, none where all are zeros.
fn blob_of(w: &mut Writer, bytes: &[u8]) -> Result<Option<String>, String> {
    if bytes.iter().all(|&b| b == 0) {
        return Ok(None);
    }
    w.blob(bytes).map(Some)
}

fn buffer(w: &mut Writer, bytes: &[u8], uav: bool) -> Result<Resource, String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err(format!(
            "a buffer of {} bytes: raw views need a whole number of dwords",
            bytes.len()
        ));
    }
    let blob = blob_of(w, bytes)?;
    let bytes = bytes.len() as u64;
    Ok(Resource::Buffer {
        bytes,
        uav,
        ranges: vec![Span {
            offset: 0,
            bytes,
            blob,
        }],
    })
}

fn raw(resource: usize, bytes: usize, uav: bool) -> View {
    let (resource, elements) = (resource as u32, (bytes / 4) as u32);
    if uav {
        View::UavBuffer {
            resource,
            format: 0,
            first: 0,
            elements,
            stride: 0,
            raw: true,
        }
    } else {
        View::SrvBuffer {
            resource,
            format: 0,
            first: 0,
            elements,
            stride: 0,
            raw: true,
        }
    }
}

/// Writes `s` as a package at `dir`.
pub fn write(dir: &Path, s: &Synthetic) -> Result<Manifest, String> {
    write_with(dir, s, |_, _| Ok(()))
}

/// Writes `s` as a package at `dir`, its manifest changed by `edit` first: a console
/// program and its settings, say.
pub fn write_with(
    dir: &Path,
    s: &Synthetic,
    edit: impl FnOnce(&mut Writer, &mut Manifest) -> Result<(), String>,
) -> Result<Manifest, String> {
    let mut w = Writer::create(dir)?;
    let dxil = w.blob(s.dxil)?;
    let mut resources = Vec::new();
    for input in &s.inputs {
        resources.push(buffer(&mut w, input, false)?);
    }
    for output in &s.outputs {
        if output.initial.len() != output.expected.len() {
            return Err("an output whose bytes before and after differ in length".to_owned());
        }
        resources.push(buffer(&mut w, &output.initial, true)?);
    }
    let (mut parameters, mut arguments) = (Vec::new(), Vec::new());
    if !s.constants.is_empty() {
        parameters.push(Parameter::Constants {
            register: 0,
            space: 0,
            count: s.constants.len() as u32,
        });
        arguments.push(Argument::Constants(s.constants.clone()));
    }
    let n = s.inputs.len();
    let mut heap = ViewHeap {
        size: 0,
        views: Vec::new(),
    };
    match s.layout {
        Layout::RootViews { space } => {
            for (i, _) in s.inputs.iter().enumerate() {
                parameters.push(Parameter::Srv {
                    register: i as u32,
                    space,
                    flags: 0,
                });
                arguments.push(Argument::View {
                    resource: Some(i as u32),
                    offset: 0,
                });
            }
            for (j, _) in s.outputs.iter().enumerate() {
                parameters.push(Parameter::Uav {
                    register: j as u32,
                    space,
                    flags: 0,
                });
                arguments.push(Argument::View {
                    resource: Some((n + j) as u32),
                    offset: 0,
                });
            }
        }
        Layout::Table => {
            let mut ranges = Vec::new();
            if n > 0 {
                ranges.push(Range {
                    kind: RangeKind::Srv,
                    register: 0,
                    space: 0,
                    count: n as u32,
                    offset: 0,
                    flags: 0,
                });
            }
            if !s.outputs.is_empty() {
                let count = s.outputs.len() as u32;
                ranges.push(Range {
                    kind: RangeKind::Uav,
                    register: 0,
                    space: 0,
                    count,
                    offset: n as u32,
                    flags: 0,
                });
            }
            heap.views = s
                .inputs
                .iter()
                .map(Vec::len)
                .chain(s.outputs.iter().map(|o| o.initial.len()))
                .enumerate()
                .map(|(i, bytes)| HeapView {
                    slot: i as u32,
                    view: raw(i, bytes, i >= n),
                })
                .collect();
            heap.size = heap.views.len() as u32;
            parameters.push(Parameter::Table { ranges });
            arguments.push(Argument::Table(0));
        }
    }
    let outputs = s
        .outputs
        .iter()
        .enumerate()
        .map(|(j, o)| Output {
            resource: (n + j) as u32,
            hash: output_hash([&o.expected[..]]),
        })
        .collect();
    let mut manifest = Manifest {
        schema: SCHEMA.to_owned(),
        program: Program {
            hash: s.program.to_owned(),
            stage: "compute".to_owned(),
        },
        translation: translation(dxil),
        root: RootLayout {
            flags: 0,
            parameters,
            static_samplers: Vec::new(),
            visibility: Vec::new(),
        },
        resources,
        heap,
        samplers: no_samplers(),
        arguments,
        dispatch: Some(s.dispatch),
        draw: None,
        outputs,
        capture: source(),
    };
    edit(&mut w, &mut manifest)?;
    w.finish(&manifest)?;
    Ok(manifest)
}

/// A synthetic translation of no settings: `dxil` and no console program.
fn translation(dxil: String) -> Translation {
    Translation {
        settings: BTreeMap::new(),
        settings_digest: String::new(),
        translator: "synthetic".to_owned(),
        diagnostics: false,
        interface: None,
        dxil,
        console: None,
    }
}

fn no_samplers() -> SamplerHeap {
    SamplerHeap {
        size: 0,
        samplers: Vec::new(),
    }
}

fn source() -> BTreeMap<String, String> {
    BTreeMap::from([("source".to_owned(), "synthetic".to_owned())])
}
