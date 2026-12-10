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

/// Opcodes Mesa's GFX10 column lacks, named as AMD's RDNA 2 specification names them.
#[test]
fn rdna_2_opcodes_mesa_lacks_have_names() {
    for (words, name) in [
        (&[0xd600_0005, 0x0002_0481][..], "v_interp_p1_f32"),
        (&[0xd601_0005, 0x0002_0481], "v_interp_p2_f32"),
        (&[0xd602_0005, 0x0000_0481], "v_interp_mov_f32"),
        (&[0xcc18_4005, 0x180e_0501], "v_dot8_i32_i4"),
        (&[0xf108_0108, 0x0002_0400], "image_load_by2"),
        (&[0xf1d8_0108, 0x0002_0400], "image_store_pck2"),
        (&[0xf184_0108, 0x0082_0400], "image_gather4h"),
        (&[0xf18c_0108, 0x0082_0400], "image_gather8h_pck"),
        (&[0xf1a0_0109, 0x0082_0400], "image_sample_cd_g16"),
        (&[0xf1bc_0109, 0x0082_0400], "image_sample_c_cd_cl_o_g16"),
    ] {
        assert_eq!(one(words).name(), Some(name));
    }
}

/// The VOP3 forms of the f32 interpolations, laid out as LLVM's `VOP3Interp_gfx10` and
/// AMD's specification have them: the attribute and channel in SRC0, the i/j VGPR or the
/// parameter in SRC1.
#[test]
fn vop3_f32_interpolations_read_the_attribute_and_one_source() {
    let attr = Operand::Attr { index: 1, chan: 2, high: false };
    let p1 = one(&[0xd600_0005, 0x0002_0481]);
    let Fields::Valu(v1) = p1.fields(false) else {
        panic!("expected a VALU instruction");
    };
    assert_eq!((v1.dst, v1.src), (Some(v(5)), vec![attr, v(2)]));
    let mov = one(&[0xd602_0005, 0x0000_0481]);
    let Fields::Valu(m) = mov.fields(false) else {
        panic!("expected a VALU instruction");
    };
    assert_eq!(m.src, [attr, Operand::Const(2)]);
    assert_eq!(mov.text(false), "v_interp_mov_f32 v5, p0, attr1.z");
}

/// LLVM's `v_add_co_ci_u32_sdwa v5, vcc, v1, v2, vcc` with `dst_sel:DWORD`, `clamp`,
/// `dst_sel:BYTE_0`, `dst_sel:WORD_1` and `dst_unused:UNUSED_SEXT` (`gfx10_asm_vop2.s`):
/// bits 40 to 47 are DST_SEL, DST_UNUSED and CLAMP (`VOP2_SDWA9Ae`), the carry VCC. AMD's
/// specification reads them as SDST and SD (`VOP2_VOP_SDWA_SDST_ENC`); the two readings
/// agree only on a whole-dword write without clamp (docs/viper/nuit/catalogue.md).
#[test]
fn sdwa_carry_forms_read_bits_40_to_47_as_llvm_does() {
    let vcc = Operand::Scalar { code: 106, dwords: 1 };
    for (byte, dst_sel, dst_unused, clamp) in [
        (0x06, 6, 0, false),
        (0x26, 6, 0, true),
        (0x00, 0, 0, false),
        (0x05, 5, 0, false),
        (0x0e, 6, 1, false),
    ] {
        let i = one(&[0x500a_04f9, 0x0606_0001 | byte << 8]);
        assert_eq!(i.name(), Some("v_add_co_ci_u32"));
        let Fields::Valu(f) = i.fields(false) else {
            panic!("expected a VALU instruction");
        };
        let s = f.sdwa.expect("an SDWA form");
        assert_eq!((s.dst_sel, s.dst_unused, f.clamp, f.omod), (dst_sel, dst_unused, clamp, 0));
        assert_eq!((f.dst, f.carry), (Some(v(5)), Some(vcc)));
        assert_eq!(f.src, [v(1), v(2), vcc]);
    }
}

#[test]
fn image_gather8h_pck_takes_a_sampler() {
    let Fields::Image { sampler, .. } = one(&[0xf18c_0108, 0x0082_0400]).fields(false) else {
        panic!("expected an image instruction");
    };
    assert_eq!(sampler, Some(Operand::Scalar { code: 16, dwords: 4 }));
}
