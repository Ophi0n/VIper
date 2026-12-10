use larp_shader::gfx10::{Fields, Instruction, Operand, decode};

/// The instruction `words` decode to, followed by `s_endpgm`.
fn one(words: &[u32]) -> Instruction {
    let code: Vec<u8> = words.iter().chain(&[0xbf81_0000]).flat_map(|w| w.to_le_bytes()).collect();
    decode(&code).expect("one instruction").swap_remove(0)
}

fn v(reg: u8) -> Operand {
    Operand::Vector { reg, dwords: 1 }
}

#[test]
fn operandless_vop1_keeps_the_next_instruction() {
    for opcode in [0, 0x1b, 0x41] {
        for src in 0..512 {
            let words = [0x7e00_0000u32 | (opcode << 9) | src, 0xbf81_0000];
            let code = words.map(u32::to_le_bytes).concat();
            let decoded = decode(&code).expect("two instructions");
            assert_eq!(decoded.len(), 2);
            assert_eq!((decoded[1].offset, decoded[1].name()), (4, Some("s_endpgm")));
        }
    }
    let code = [0x7e00_02ffu32, 123, 0xbf81_0000].map(u32::to_le_bytes).concat();
    assert_eq!(decode(&code).unwrap()[1].offset, 8);
}

#[test]
fn vop3_cmpx_writes_exec_in_either_wave_size() {
    let code = [0xd411_0005u32, 0x0001_e501, 0xbf81_0000].map(u32::to_le_bytes).concat();
    let decoded = decode(&code).unwrap();
    assert_eq!(decoded[0].name(), Some("v_cmpx_lt_f32"));
    for (wave64, dwords) in [(false, 1), (true, 2)] {
        let Fields::Valu(v) = decoded[0].fields(wave64) else {
            panic!("expected a VALU instruction");
        };
        assert_eq!(v.dst, Some(Operand::Scalar { code: 126, dwords }));
    }
}

/// LLVM's `ds_wrap_rtn_b32 v255, v1, v2, v3 offset:65535` (`gfx10_asm_ds.s`): DATA0 and
/// DATA1 are both read, as AMD's RDNA 2 specification and LLVM's `DS_1A2D_RET` have it.
#[test]
fn ds_wrap_rtn_b32_reads_two_data_operands() {
    let i = one(&[0xd8d0_ffff, 0xff03_0201]);
    assert_eq!(i.name(), Some("ds_wrap_rtn_b32"));
    let Fields::Ds { dst, addr, data, .. } = i.fields(false) else {
        panic!("expected a DS instruction");
    };
    assert_eq!((dst, addr, data), (Some(v(255)), Some(v(1)), vec![v(2), v(3)]));
}

/// LLVM's `ds_gws_init v255 offset:65535 gds` and its two kin (`gfx10_asm_ds.s`): the
/// value is in the ADDR field (bits 32-39), as AMD's RDNA 2 specification and LLVM's
/// `has_gws_data0` have it; `ds_gws_sema_v` has no operand.
#[test]
fn gws_values_are_read_from_the_addr_field() {
    for (w0, name) in [
        (0xd866_ffff, "ds_gws_init"),
        (0xd86e_ffff, "ds_gws_sema_br"),
        (0xd876_ffff, "ds_gws_barrier"),
    ] {
        let i = one(&[w0, 0x0000_00ff]);
        assert_eq!(i.name(), Some(name));
        let Fields::Ds { dst, addr, data, gds, .. } = i.fields(false) else {
            panic!("expected a DS instruction");
        };
        assert_eq!((dst, addr, data, gds), (None, Some(v(255)), vec![], true), "{name}");
    }
    let Fields::Ds { addr, data, .. } = one(&[0xd86a_0000, 0]).fields(false) else {
        panic!("expected a DS instruction");
    };
    assert_eq!((addr, data), (None, vec![]));
}
