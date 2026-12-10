//! A console container holding a synthetic compute program, packed as the console's
//! compiler packs one (`larp_shader::native`): wave32, 64 threads a group, eight VGPRs;
//! user SGPRs s0..s3 root constants, s4 the table of one UAV, s5 the group id. No title's
//! data.

/// A zlib stream of `data` in stored blocks.
fn stored(data: &[u8]) -> Vec<u8> {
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

/// A console container holding the compute program `code`, by the layout
/// `larp_shader::native` documents.
#[cfg(test)]
pub(crate) fn container(code: &[u32]) -> Vec<u8> {
    container_with_lds(code, 0)
}

/// The same with `granules` of 512 bytes of LDS a group.
pub(crate) fn container_with_lds(code: &[u32], granules: u32) -> Vec<u8> {
    container_with_words(code, granules, &[])
}

const RECORD: usize = 0x68;

/// The same with dwords of the record and of the stage data after it set: `(offset from
/// the record's start, value)`.
pub(crate) fn container_with_words(code: &[u32], granules: u32, words: &[(usize, u32)]) -> Vec<u8> {
    const ABSENT: u64 = 0xDEAD_BEEF_DEAD_BEEF;
    const STAGE_DATA: usize = RECORD + 0x54;
    const LAYOUT: usize = STAGE_DATA + 0x34;
    const USED: usize = LAYOUT + 2 * 20;
    const CODE: usize = USED + 20;
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut payload = vec![0u8; CODE];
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
    put64(&mut payload, RECORD, CODE as u64);
    put64(&mut payload, RECORD + 0x08, code.len() as u64);
    put32(&mut payload, RECORD + 0x14, 1 << 5); // wave32
    put64(&mut payload, RECORD + 0x28, LAYOUT as u64);
    put64(&mut payload, RECORD + 0x30, USED as u64);
    put32(&mut payload, RECORD + 0x38, 2);
    put32(&mut payload, RECORD + 0x3c, 1);
    put32(&mut payload, RECORD + 0x50, 8); // VGPRs
    // 5 user SGPRs, the group id in s5, the LDS
    put32(
        &mut payload,
        STAGE_DATA + 0x24,
        5 << 1 | 1 << 7 | granules << 15,
    );
    put32(&mut payload, STAGE_DATA + 0x28, 64);
    put32(&mut payload, STAGE_DATA + 0x2c, 1);
    put32(&mut payload, STAGE_DATA + 0x30, 1);
    // Root constants in s0..s3 (slot 0), a table in s4 (slot 1).
    put32(&mut payload, LAYOUT + 8, 4);
    put32(&mut payload, LAYOUT + 20, 3);
    put32(&mut payload, LAYOUT + 20 + 8, 1);
    payload[LAYOUT + 20 + 16] = 4;
    payload[LAYOUT + 20 + 17] = 1;
    // The table's first descriptor: a UAV of four dwords.
    payload[USED..USED + 2].copy_from_slice(&[3, 3]);
    payload[USED + 16..USED + 19].copy_from_slice(&[4, 4, 1]);
    for &(at, value) in words {
        put32(&mut payload, RECORD + at, value);
    }
    payload.extend(&code);

    let mut fssm = b"FSSM".to_vec();
    fssm.extend(0x101u32.to_le_bytes());
    fssm.extend((payload.len() as u64).to_le_bytes());
    fssm.extend(&payload);
    let packed = stored(&fssm);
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
