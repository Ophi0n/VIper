use super::bits;
use super::spec;

/// A specification of the XML's shape: one encoding of `s_mov_b32` and its literal form.
const XML: &str = r#"<Spec>
    <Document>
        <Copyright>Copyright (c) 2026 Advanced Micro Devices, Inc., or its affiliates.</Copyright>
        <Sensitivity>AMD Public Use.</Sensitivity>
        <License>MIT</License>
        <ReleaseDate>2026-02-20</ReleaseDate>
        <SchemaVersion>1.1.1</SchemaVersion>
    </Document>
    <ISA>
        <Architecture><ArchitectureName>AMD RDNA 2</ArchitectureName></Architecture>
        <Encodings>
            <Encoding Order="-1">
                <EncodingName>ENC_SOP1</EncodingName>
                <BitCount>32</BitCount>
                <EncodingIdentifierMask Radix="2">11111111100000001111111100000000</EncodingIdentifierMask>
                <EncodingIdentifiers>
                    <EncodingIdentifier Radix="2">10111110100000000000001100000000</EncodingIdentifier>
                </EncodingIdentifiers>
                <EncodingConditions><EncodingCondition><ConditionName>default</ConditionName></EncodingCondition></EncodingConditions>
                <Description>Scalar &amp; one source &lt;p&gt;</Description>
                <MicrocodeFormat><BitMap>
                    <Field><FieldName>OP</FieldName><BitLayout RangeCount="1"><Range Order="1"><BitCount>8</BitCount><BitOffset>8</BitOffset></Range></BitLayout></Field>
                    <Field><FieldName>SSRC0</FieldName><BitLayout RangeCount="1"><Range Order="1"><BitCount>8</BitCount><BitOffset>0</BitOffset></Range></BitLayout></Field>
                </BitMap></MicrocodeFormat>
            </Encoding>
        </Encodings>
        <Instructions>
            <Instruction>
                <InstructionFlags><IsBranch>FALSE</IsBranch><IsProgramTerminator>TRUE</IsProgramTerminator></InstructionFlags>
                <InstructionName>S_MOV_B32</InstructionName>
                <Description>Move scalar input into a scalar register.</Description>
                <InstructionEncodings>
                    <InstructionEncoding>
                        <EncodingName>ENC_SOP1</EncodingName>
                        <EncodingCondition>default</EncodingCondition>
                        <Opcode Radix="10">3</Opcode>
                        <Operands>
                            <Operand Input="false" Output="true" IsImplicit="false" IsBinaryMicrocodeRequired="true" Order="1">
                                <FieldName>SDST</FieldName><DataFormatName>FMT_NUM_B32</DataFormatName><OperandType>OPR_SDST</OperandType><OperandSize>32</OperandSize>
                            </Operand>
                        </Operands>
                    </InstructionEncoding>
                    <InstructionEncoding>
                        <EncodingName>ENC_SOP1</EncodingName>
                        <EncodingCondition>has_lit_0</EncodingCondition>
                        <Opcode Radix="10">3</Opcode>
                        <Operands/>
                    </InstructionEncoding>
                </InstructionEncodings>
                <FunctionalGroups><FunctionalGroup><Name>SALU</Name><FunctionalSubgroups><Subgroup>NOT_ASSIGNED</Subgroup></FunctionalSubgroups></FunctionalGroup></FunctionalGroups>
            </Instruction>
        </Instructions>
        <DataFormats>
            <DataFormat><DataFormatName>FMT_NUM_B32</DataFormatName><Description>32 bits</Description><DataType>bits</DataType><BitCount>32</BitCount><ComponentCount>1</ComponentCount></DataFormat>
        </DataFormats>
        <FunctionalGroups><FunctionalGroup><Name>SALU</Name><Description>Scalar ALU</Description></FunctionalGroup></FunctionalGroups>
    </ISA>
</Spec>"#;

#[test]
fn the_xml_imports_with_its_notice_fields_and_conditions() {
    let s = spec::import(XML).unwrap();
    assert_eq!(s.source.architecture, "AMD RDNA 2");
    assert_eq!(
        (s.source.license.as_str(), s.source.release_date.as_str()),
        ("MIT", "2026-02-20")
    );
    assert!(s.source.copyright.contains("Advanced Micro Devices"));
    let e = &s.encodings[0];
    assert_eq!((e.name.as_str(), e.order, e.bits), ("ENC_SOP1", -1, 32));
    assert_eq!(e.description, "Scalar & one source <p>");
    assert_eq!(e.mask, "ff80ff00");
    assert_eq!(
        e.identifier, "be800000",
        "the identifier without its opcode"
    );
    assert_eq!(e.fields[0].ranges, [[8, 8]]);
    let i = &s.instructions[0];
    assert_eq!(i.flags, ["program_terminator"]);
    assert_eq!((i.group.as_str(), i.subgroups.len()), ("SALU", 0));
    assert_eq!(
        i.encodings.len(),
        1,
        "the literal form is a condition of the same encoding"
    );
    assert_eq!(i.encodings[0].conditions, ["default", "has_lit_0"]);
    assert_eq!(i.encodings[0].operands[0].field.as_deref(), Some("SDST"));
    assert!(i.encodings[0].operands[0].output && i.encodings[0].operands[0].binary);
    assert_eq!(
        serde_json::from_str::<spec::Spec>(&spec::write(&s).unwrap()).unwrap(),
        s
    );
}

#[test]
fn words_read_as_hexadecimal_and_back() {
    assert_eq!(bits::words_of_hex("0000000100000002"), [2, 1]);
    assert_eq!(bits::hex_of_words(&[2, 1], 64), "0000000100000002");
}
