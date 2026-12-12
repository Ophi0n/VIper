//! A console `DXIL` part read leniently: whether it holds LLVM bitcode, a
//! stub in its place, or nothing, and the blobs its `XDAT` table lists
//! (`larp_shader::native` for the layout; `larp_shader::DxilProgram` reads
//! the same header strictly and refuses a part without bitcode).
//!
//! The stub of a program compiled without its DXIL is not documented. This
//! reader takes the program header's bitcode range, then the header inside
//! each `XDAT` blob of kind 7 (program header + bitcode); where neither
//! starts with the LLVM magic it looks for the marker `NOBC` that community
//! notes report, and otherwise reports the bytes found so the stub's shape
//! can be read off the first run.

const LLVM_MAGIC: [u8; 4] = [0x42, 0x43, 0xC0, 0xDE];
const XDAT_AT: usize = 0x18;
const MAX_XDAT_ENTRIES: usize = 64;
pub const KIND_PROGRAM: u32 = 0x07;
pub const KIND_OPTIONS: u32 = 0x0a;
pub const KIND_NATIVE: u32 = 0x0d;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bitcode<'a> {
    Present(&'a [u8]),
    /// The marker `NOBC`, at this offset of the part.
    Nobc(usize),
    /// Something else where bitcode would be: its size and first bytes.
    Stub {
        size: usize,
        head: [u8; 8],
    },
    /// The header gives the bitcode no bytes, and nothing else was found.
    Absent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blob<'a> {
    pub kind: u32,
    pub offset: usize,
    /// Empty when the entry points outside the part.
    pub data: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program<'a> {
    /// Shader kind of the program version (0 pixel, 1 vertex, 5 compute, 13 mesh...).
    pub kind: u16,
    pub model: (u8, u8),
    pub dxil_version: u32,
    pub bitcode: Bitcode<'a>,
    /// Laid out as PC lays a program out: bitcode right after the header, to the end.
    pub standard: bool,
    pub xdat: Vec<Blob<'a>>,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// The range a program header at the start of `data` gives its bitcode.
fn bitcode_range(data: &[u8]) -> Option<&[u8]> {
    let start = 8usize.checked_add(u32_at(data, 16)? as usize)?;
    data.get(start..start.checked_add(u32_at(data, 20)? as usize)?)
}

fn xdat(part: &[u8]) -> Vec<Blob<'_>> {
    if part.get(XDAT_AT..XDAT_AT + 4) != Some(b"XDAT") {
        return Vec::new();
    }
    let count = u32_at(part, XDAT_AT + 4).unwrap_or(0) as usize;
    (0..count.min(MAX_XDAT_ENTRIES))
        .filter_map(|i| {
            let at = XDAT_AT + 12 + 12 * i;
            let (offset, size) = (
                u32_at(part, at + 4)? as usize,
                u32_at(part, at + 8)? as usize,
            );
            let data = offset
                .checked_add(size)
                .and_then(|end| part.get(offset..end));
            Some(Blob {
                kind: u32_at(part, at)?,
                offset,
                data: data.unwrap_or_default(),
            })
        })
        .collect()
}

/// The program of a `DXIL` (or `STAT`) part; `None` when it is too short
/// for a program header.
pub fn program(part: &[u8]) -> Option<Program<'_>> {
    let version = u32_at(part, 0)?;
    let dxil_version = u32_at(part, 12)?;
    let range = bitcode_range(part);
    let xdat = xdat(part);
    let programs = xdat.iter().filter(|b| b.kind == KIND_PROGRAM);
    let ranges = range
        .into_iter()
        .chain(programs.clone().filter_map(|b| bitcode_range(b.data)));
    let bitcode = match ranges.clone().find(|r| r.starts_with(&LLVM_MAGIC)) {
        Some(bitcode) => Bitcode::Present(bitcode),
        None => match nobc(part, &xdat) {
            Some(at) => Bitcode::Nobc(at),
            None => stub(ranges.chain(programs.map(|b| b.data))),
        },
    };
    let standard = xdat.is_empty()
        && u32_at(part, 16) == Some(16)
        && range.is_some_and(|r| r.starts_with(&LLVM_MAGIC) && 24 + r.len() == part.len());
    Some(Program {
        kind: (version >> 16) as u16,
        model: ((version >> 4 & 0xF) as u8, (version & 0xF) as u8),
        dxil_version,
        bitcode,
        standard,
        xdat,
    })
}

/// Where `NOBC` stands in the part, outside the packed native code.
fn nobc(part: &[u8], xdat: &[Blob]) -> Option<usize> {
    let native = |at: usize| {
        xdat.iter()
            .any(|b| b.kind == KIND_NATIVE && (b.offset..b.offset + b.data.len()).contains(&at))
    };
    part.windows(4)
        .enumerate()
        .find(|&(at, w)| w == b"NOBC" && !native(at))
        .map(|(at, _)| at)
}

/// The first candidate with bytes, as a stub.
fn stub<'a>(mut candidates: impl Iterator<Item = &'a [u8]>) -> Bitcode<'a> {
    let Some(bytes) = candidates.find(|c| !c.is_empty()) else {
        return Bitcode::Absent;
    };
    let mut head = [0; 8];
    let n = bytes.len().min(8);
    head[..n].copy_from_slice(&bytes[..n]);
    Bitcode::Stub {
        size: bytes.len(),
        head,
    }
}

/// Console parts for the tests of this crate.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A program header for `kind` at shader model 6.`minor`, for
    /// `size` bytes in all and bitcode of `bitcode` bytes at `at`.
    pub(crate) fn header(kind: u16, minor: u8, size: usize, at: usize, bitcode: usize) -> Vec<u8> {
        let version = u32::from(kind) << 16 | 0x60 | u32::from(minor);
        let words = [
            version,
            (size / 4) as u32,
            u32::from_le_bytes(*b"DXIL"),
            0x100 | u32::from(minor),
            at as u32 - 8,
            bitcode as u32,
        ];
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// A PC `DXIL` part: header and bitcode.
    pub(crate) fn pc(kind: u16, bitcode: &[u8]) -> Vec<u8> {
        let mut out = header(kind, 6, 24 + bitcode.len(), 24, bitcode.len());
        out.extend(bitcode);
        out
    }

    /// A console `DXIL` part: the header, an `XDAT` table, then `blobs`
    /// (kind and bytes) one after another. The header's bitcode range is
    /// that of the program in the first blob of kind 7, if any.
    pub(crate) fn console(kind: u16, blobs: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let table = 12 + 12 * blobs.len();
        let mut at = (XDAT_AT + table).next_multiple_of(4);
        let mut entries = Vec::new();
        let mut body = Vec::new();
        let mut bitcode = (24, 0);
        for (blob_kind, bytes) in blobs {
            if *blob_kind == KIND_PROGRAM && bitcode.1 == 0 && bytes.len() >= 24 {
                bitcode = (at + 24, bytes.len() - 24);
            }
            entries.extend([*blob_kind, at as u32, bytes.len() as u32]);
            body.extend(bytes);
            body.resize(body.len().next_multiple_of(4), 0);
            at = XDAT_AT + table + body.len();
        }
        let mut out = header(kind, 6, at, bitcode.0, bitcode.1);
        out.extend(b"XDAT");
        out.extend(
            [blobs.len() as u32, 0x24]
                .iter()
                .flat_map(|w| w.to_le_bytes()),
        );
        out.extend(entries.iter().flat_map(|w| w.to_le_bytes()));
        out.extend(body);
        out
    }

    /// The blob of kind 7 of a program with `payload` for bitcode.
    pub(crate) fn program_blob(kind: u16, payload: &[u8]) -> (u32, Vec<u8>) {
        let mut blob = header(kind, 6, 24 + payload.len(), 24, payload.len());
        blob.extend(payload);
        (KIND_PROGRAM, blob)
    }

    /// The blob of kind 0x0d of a wave64 compute program of `code` that
    /// uses the resources `used` (type as the table numbers it: 0 SRV,
    /// 1 sampler, 2 CBV, 3 UAV; first register), each through a table at
    /// root parameter 0: `XBCH` around a stored zlib stream of `FSSM`
    /// (`larp_shader::native`).
    pub(crate) fn native_blob(used: &[(u8, u32)], code: &[u8]) -> (u32, Vec<u8>) {
        const RECORD: usize = 0x68;
        // the record, then the compute stage data up to the thread-group size
        let tables = RECORD + 0x54 + 0x34;
        let code_at = tables + 20 * used.len();
        let mut payload = vec![0u8; code_at];
        let mut put = |at: usize, v: u64| payload[at..at + 8].copy_from_slice(&v.to_le_bytes());
        put(0, 6);
        for slot in [0x08, 0x10, 0x18, 0x20, 0x28, 0x30, 0x48] {
            put(slot, 0xDEAD_BEEF_DEAD_BEEF);
        }
        put(0x60, RECORD as u64);
        put(RECORD, code_at as u64);
        put(RECORD + 8, code.len() as u64);
        put(RECORD + 0x30, tables as u64);
        put(RECORD + 0x38, (used.len() as u64) << 32);
        put(RECORD + 0x4c, 8 << 32);
        for (i, &(ty, lower)) in used.iter().enumerate() {
            let at = tables + 20 * i;
            (payload[at], payload[at + 1], payload[at + 16]) = (ty, 3, 8);
            payload[at + 8..at + 12].copy_from_slice(&lower.to_le_bytes());
        }
        payload.extend(code);
        let mut fssm = b"FSSM".to_vec();
        fssm.extend(0x101u32.to_le_bytes());
        fssm.extend((payload.len() as u64).to_le_bytes());
        fssm.extend(payload);
        let (a, b) = fssm.iter().fold((1u32, 0u32), |(a, b), &byte| {
            let a = (a + u32::from(byte)) % 65521;
            (a, (b + a) % 65521)
        });
        let len = fssm.len() as u16;
        let mut stream = vec![0x78, 0x01, 0x01];
        stream.extend(len.to_le_bytes());
        stream.extend((!len).to_le_bytes());
        stream.extend(&fssm);
        stream.extend((b << 16 | a).to_be_bytes());
        let mut blob = b"XBCH".to_vec();
        blob.extend(3u32.to_le_bytes());
        blob.extend((stream.len() as u64).to_le_bytes());
        blob.extend((fssm.len() as u64).to_le_bytes());
        blob.extend(stream);
        (KIND_NATIVE, blob)
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    const BITCODE: [u8; 8] = [0x42, 0x43, 0xC0, 0xDE, 1, 2, 3, 4];

    #[test]
    fn a_pc_part_is_standard() {
        let part = pc(5, &BITCODE);
        let p = program(&part).unwrap();
        assert_eq!((p.kind, p.model, p.dxil_version), (5, (6, 6), 0x106));
        assert_eq!(p.bitcode, Bitcode::Present(&BITCODE));
        assert!(p.standard && p.xdat.is_empty());
    }

    #[test]
    fn console_bitcode_is_found_and_not_standard() {
        let part = console(
            0,
            &[
                program_blob(0, &BITCODE),
                (KIND_OPTIONS, b"xbop....".to_vec()),
            ],
        );
        let p = program(&part).unwrap();
        assert_eq!(p.bitcode, Bitcode::Present(&BITCODE));
        assert!(!p.standard);
        assert_eq!(
            p.xdat.iter().map(|b| b.kind).collect::<Vec<_>>(),
            vec![KIND_PROGRAM, KIND_OPTIONS]
        );
        assert_eq!(p.xdat[1].data, b"xbop....");
        // The strict reader agrees on the bitcode.
        assert_eq!(
            larp_shader::DxilProgram::parse(&part).unwrap().bitcode,
            BITCODE
        );
    }

    #[test]
    fn the_nobc_marker_wherever_it_stands() {
        // As the bitcode itself, in a program blob of 28 bytes.
        let part = console(1, &[program_blob(1, b"NOBC")]);
        assert_eq!(part.len() - (XDAT_AT + 24), 28);
        let Bitcode::Nobc(at) = program(&part).unwrap().bitcode else {
            panic!()
        };
        assert_eq!(&part[at..at + 4], b"NOBC");
        assert!(larp_shader::DxilProgram::parse(&part).is_err());

        // In place of the blob's magic, the header giving no bytes.
        let mut blob = header(1, 6, 24, 24, 0);
        blob[8..12].copy_from_slice(b"NOBC");
        let part = console(1, &[(KIND_PROGRAM, blob)]);
        assert!(matches!(program(&part).unwrap().bitcode, Bitcode::Nobc(_)));

        // Not inside packed native code.
        let part = console(1, &[(KIND_NATIVE, b"XBCHNOBC".to_vec())]);
        assert_eq!(program(&part).unwrap().bitcode, Bitcode::Absent);
    }

    #[test]
    fn other_stubs_and_absence() {
        let part = console(5, &[program_blob(5, b"\x01\x02\x03\x04\x05")]);
        let stub = Bitcode::Stub {
            size: 5,
            head: [1, 2, 3, 4, 5, 0, 0, 0],
        };
        assert_eq!(program(&part).unwrap().bitcode, stub);
        let part = console(5, &[(KIND_NATIVE, vec![0; 16])]);
        assert_eq!(program(&part).unwrap().bitcode, Bitcode::Absent);
        assert_eq!(program(&[0; 12]), None);
        // An entry that points outside the part is listed with no bytes.
        let mut part = console(5, &[(KIND_OPTIONS, vec![7; 4])]);
        let size_at = XDAT_AT + 12 + 8;
        part[size_at..size_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(program(&part).unwrap().xdat[0].data, b"");
    }
}
