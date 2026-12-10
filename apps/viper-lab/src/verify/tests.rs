use std::sync::OnceLock;

use super::forms::{self, Form, FormDef};
use super::spec::{self, Spec};
use super::{bits, catalog, decoder, page, probe, sources, tv, usage};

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
fn a_field_spread_over_two_ranges_reads_back() {
    let op = spec::Field {
        name: "OP".into(),
        ranges: vec![[18, 7], [25, 1]],
    };
    let mut words = vec![0u32; 2];
    bits::set_field(&mut words, &op, 0xA5);
    assert_eq!(words[0], 0x25 << 18 | 1 << 25);
    assert_eq!(bits::field_value(&words, &op), 0xA5);
    assert_eq!(bits::words_of_hex("0000000100000002"), [2, 1]);
    assert_eq!(bits::hex_of_words(&[2, 1], 64), "0000000100000002");
}

fn rdna2() -> &'static Spec {
    static SPEC: OnceLock<Spec> = OnceLock::new();
    SPEC.get_or_init(|| Spec::embedded().unwrap())
}

fn form(name: &str, id: &str) -> FormDef<'static> {
    let all = forms::forms(rdna2()).unwrap();
    all.into_iter()
        .find(|f| f.name() == name && f.form.id() == id)
        .unwrap_or_else(|| panic!("no {name}/{id}"))
}

#[test]
fn the_embedded_specifications_are_amds() {
    let (s, r1) = (rdna2(), Spec::rdna1().unwrap());
    assert_eq!(
        (s.source.architecture.as_str(), s.instructions.len()),
        ("AMD RDNA 2", 1153)
    );
    assert_eq!(
        (r1.source.architecture.as_str(), r1.instructions.len()),
        ("AMD RDNA 1", 1149)
    );
    assert!(
        s.source.license == "MIT"
            && s.source
                .license_text
                .contains("Permission is hereby granted")
    );
    assert!(
        r1.instructions
            .iter()
            .all(|i| i.encodings.iter().all(|e| e.operands.is_empty()))
    );
}

/// Every encoding of the specification has a form, the literal and NSA ones folded in.
#[test]
fn the_forms_keep_extensions_apart_and_fold_literals() {
    let all = forms::forms(rdna2()).unwrap();
    assert_eq!(all.len(), 1887);
    let ids: Vec<String> = all
        .iter()
        .filter(|f| f.name() == "v_add_f32")
        .map(|f| f.form.id().to_owned())
        .collect();
    assert_eq!(
        ids,
        ["VOP2", "VOP2_SDWA", "VOP2_DPP8", "VOP2_DPP16", "VOP3"]
    );
    let add = form("v_add_f32", "VOP3");
    assert_eq!((add.opcode, add.base.encoding.as_str()), (259, "ENC_VOP3"));
    assert_eq!(
        add.literal().map(|(e, _)| e.encoding.as_str()),
        Some("VOP3_INST_LITERAL")
    );
    assert_eq!(
        form("v_fmamk_f32", "VOP2").base.encoding,
        "VOP2_INST_LITERAL"
    );
    assert_eq!(form("v_add_co_u32", "VOP3B").base.encoding, "VOP3_SDST_ENC");
    assert_eq!(form("image_sample", "MIMG").encodings.len(), 4);
}

/// Where larp-shader's decoder and the specification part, and nowhere else: the names
/// RDNA 1 gives three opcodes, the opcodes it has no name for, the SDWA carry forms'
/// SDST read as destination selects, one data operand of `ds_wrap_rtn_b32`, and the GWS
/// operand the specification puts in ADDR.
#[test]
fn the_decoder_agrees_with_the_specification_but_where_known() {
    let mut differ: Vec<(String, String)> = forms::forms(rdna2())
        .unwrap()
        .iter()
        .map(|f| (f.id(), decoder::check(f)))
        .filter(|(_, d)| !d.agrees())
        .map(|(id, d)| (id, d.status))
        .collect();
    differ.sort();
    let count = |status: &str| differ.iter().filter(|d| d.1 == status).count();
    assert_eq!(differ.len(), 41, "{differ:?}");
    assert_eq!(
        (
            count("name_differs"),
            count("no_name"),
            count("phantom_fields"),
            count("fields_differ")
        ),
        (3, 31, 3, 4)
    );
    let named = |id: &str| differ.iter().find(|d| d.0 == id).map(|d| d.1.as_str());
    assert_eq!(named("v_fmac_legacy_f32/VOP2"), Some("name_differs"));
    assert_eq!(named("v_fma_legacy_f32/VOP3"), Some("name_differs"));
    assert_eq!(named("v_interp_p1_f32/VOP3"), Some("no_name"));
    assert_eq!(named("v_add_co_ci_u32/VOP2_SDWA"), Some("phantom_fields"));
    assert_eq!(named("ds_wrap_rtn_b32/DS"), Some("fields_differ"));
    let add = decoder::check(&form("v_add_f32", "VOP3"));
    assert!(add.agrees() && add.fields_checked >= 8, "{add:?}");
}

/// A decoder gap: the VOP3 encodings of the f32 interpolations (0x200 to 0x202) have no
/// name, so a program holding one is not decoded.
#[test]
#[ignore = "decoder gap: VOP3 0x200-0x202 (v_interp_p1_f32, v_interp_p2_f32, v_interp_mov_f32) unnamed"]
fn the_decoder_names_the_vop3_f32_interpolations() {
    for name in ["v_interp_p1_f32", "v_interp_p2_f32", "v_interp_mov_f32"] {
        assert_eq!(
            decoder::check(&form(name, "VOP3")).decoder_name.as_deref(),
            Some(name)
        );
    }
}

/// A decoder bug: in the SDWA forms of the carry operations the specification puts SDST
/// and SD in bits 40 to 47 of the extension, which the decoder reads as `dst_sel`,
/// `dst_unused`, `clamp` and `omod`: a well-formed word comes out with a clamp and a
/// byte select (and the translator then refuses an integer output modifier).
#[test]
#[ignore = "decoder bug: VOP2 SDWA carry forms read SDST/SD as dst_sel, dst_unused, clamp, omod"]
fn the_decoder_reads_the_sdst_of_the_sdwa_carry_forms() {
    for name in ["v_add_co_ci_u32", "v_sub_co_ci_u32", "v_subrev_co_ci_u32"] {
        let d = decoder::check(&form(name, "VOP2_SDWA"));
        assert!(d.agrees(), "{name}: {:?}", d.problems);
    }
}

/// A decoder bug: `ds_wrap_rtn_b32` reads DATA0 and DATA1; the decoder gives one data
/// operand, so the IR misses the read of the second.
#[test]
#[ignore = "decoder bug: ds_wrap_rtn_b32 decodes one data operand of two"]
fn the_decoder_reads_both_data_operands_of_ds_wrap_rtn_b32() {
    let d = decoder::check(&form("ds_wrap_rtn_b32", "DS"));
    assert!(d.fields_differ.is_empty(), "{:?}", d.fields_differ);
}

/// The names RDNA 2 (GFX10.3) gives VOP2 0x06 and VOP3 0x106 and 0x140: the fused legacy
/// forms. The decoder has GFX10.1's; which the console runs is the open question of
/// `vir/table.rs` (`v_mac_legacy_f32`), left to the hardware probes.
#[test]
#[ignore = "generation: the decoder names VOP2 0x06 and VOP3 0x140 as GFX10.1 does, RDNA 2 has the fused legacy forms"]
fn the_decoder_names_the_fused_legacy_forms_as_rdna_2_does() {
    for (name, id) in [
        ("v_fmac_legacy_f32", "VOP2"),
        ("v_fmac_legacy_f32", "VOP3"),
        ("v_fma_legacy_f32", "VOP3"),
    ] {
        assert_eq!(
            decoder::check(&form(name, id)).decoder_name.as_deref(),
            Some(name)
        );
    }
}

#[test]
fn the_probe_tells_lowered_refused_and_ignored() {
    let p = probe::probe(rdna2(), &form("v_add_f32", "VOP3"));
    assert_eq!(p.outcome, "accepted", "{p:?}");
    let abs = p.modifiers.iter().find(|m| m.field == "ABS").unwrap();
    assert_eq!((abs.outcome.as_str(), abs.applies), ("honoured", true));
    assert_eq!(p.ir.status, "modelled");
    let atomic = probe::probe(rdna2(), &form("buffer_atomic_add_x2", "MUBUF"));
    assert!(atomic.refused_by_name, "{atomic:?}");
    let scc = probe::probe(rdna2(), &form("s_add_u32", "SOP2"));
    assert_eq!(
        (scc.outcome.as_str(), scc.ir.writes.as_slice()),
        ("accepted", ["SCC".to_owned()].as_slice())
    );
    assert!(scc.ir.differences.is_empty(), "{:?}", scc.ir.differences);
}

#[test]
fn the_sources_are_read_for_names_families_and_templates() {
    let add = sources::table_entry("v_add_f32").unwrap();
    assert!(add.lane && add.basis == "name");
    assert!(add.cites.iter().any(|c| c.source == "GEM5"
        && c.status == "verified"
        && c.says == "host float addition per lane"));
    assert!(
        add.open
            .as_deref()
            .is_some_and(|o| o.starts_with("The payload and sign of a NaN"))
    );
    let cndmask = sources::table_entry("v_cndmask_b32").unwrap();
    assert!(!cndmask.lane && cndmask.cites.len() == 4);
    let compare = sources::table_entry("v_cmp_lt_f32").unwrap();
    assert_eq!((compare.basis.as_str(), compare.lane), ("template", false));
    assert!(sources::table_entry("v_cmp_lt_f16").is_none());
    assert_eq!(
        sources::fuzzed("v_add_f32").map(|f| f.1),
        Some(vec![Form::Vop2, Form::Vop3])
    );
    assert!(sources::CONSOLE.family("v_cmp_lt_f32").is_some());
    assert!(sources::CONSOLE.family("v_cmp_class_f32").is_none());
    assert_eq!(
        sources::const_names(&sources::SMT_TESTS, "REFUTED").len(),
        4
    );
}

#[test]
fn verdicts_are_derived_from_the_smt_tests() {
    let proved = tv::derived(&form("v_add_f32", "VOP2"), "v_add_f32");
    assert_eq!(
        proved
            .iter()
            .map(|r| r.verdict.as_str())
            .collect::<Vec<_>>(),
        ["proved"]
    );
    assert!(
        tv::derived(&form("v_add_f32", "VOP3"), "v_add_f32").is_empty(),
        "the tests validate the VOP2 form"
    );
    let fma = tv::derived(&form("v_fma_f32", "VOP3"), "v_fma_f32");
    assert_eq!(fma[0].verdict, "host_freedom");
    let legacy = tv::derived(&form("v_fmac_legacy_f32", "VOP2"), "v_mac_legacy_f32");
    let records: Vec<&tv::Record> = legacy.iter().collect();
    assert_eq!(tv::verdict(&records).as_deref(), Some("refuted"));
}

#[test]
fn a_verdicts_file_reads_as_an_array_an_object_or_lines() {
    let dir = std::env::temp_dir().join(format!("viper-lab-tv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let one = r#"{"schema": "viper.tv/1", "opcode": 3, "encoding": "VOP2", "form": "VOP2", "verdict": "refuted", "assumptions": ["MODE.SPEC"], "counterexample": {"v1": "0x80000000"}, "source": "vir/smt_tv.rs::t"}"#;
    for (name, text) in [
        ("a.json", format!("[{one}]")),
        (
            "o.json",
            format!(r#"{{"schema": "viper.tv/1", "verdicts": [{one}]}}"#),
        ),
        ("l.jsonl", format!("{one}\n{one}\n")),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
        let read = tv::read(&dir.join(name)).unwrap();
        assert!(
            read[0].of(&form("v_add_f32", "VOP2"), Some("v_add_f32")),
            "{name}"
        );
    }
    std::fs::write(dir.join("bad.json"), one.replace("refuted", "maybe")).unwrap();
    assert!(tv::read(&dir.join("bad.json")).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A record with settings is a variant's: kept out of the default translation's verdict,
/// given by its settings.
#[test]
fn a_variants_records_are_kept_apart() {
    let record = |verdict: &str, settings: Option<&str>| {
        let settings = settings.map_or(String::new(), |s| format!(r#", "settings": "{s}""#));
        serde_json::from_str::<tv::Record>(&format!(
            r#"{{"schema": "viper.tv/1", "opcode": "v_fma_f32", "encoding": "VOP3", "form": "VOP3", "verdict": "{verdict}", "source": "t"{settings}}}"#
        ))
        .unwrap()
    };
    let all = [
        record("host_freedom", None),
        record("proved", Some("LARP_FMA_FORM=exact")),
        record("refuted", Some("LARP_FMA_FORM=split")),
    ];
    let refs: Vec<&tv::Record> = all.iter().collect();
    assert_eq!(tv::verdict(&refs).as_deref(), Some("host_freedom"));
    let variants = tv::variants(&refs);
    assert_eq!(variants["LARP_FMA_FORM=exact"], "proved");
    assert_eq!(variants["LARP_FMA_FORM=split"], "refuted");
}

#[test]
fn usage_splits_a_row_by_extension_and_shares_card_time() {
    let dir = std::env::temp_dir().join(format!("viper-lab-usage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let opcodes = r#"{"kind": "opcodes", "instructions": 100, "opcodes": [{"class": "VOP2", "opcode": 3, "count": 10, "sdwa": 4}],
        "per_program": {"a.pixel": {"instructions": 10, "opcodes": [["VOP2", 3, 5]]}, "b.pixel": {"instructions": 90, "opcodes": [["VOP2", 3, 5]]}}}"#;
    let times =
        r#"{"all": {"programs": {"a.pixel": {"median": 3.0}, "b.pixel": {"median": 1.0}}}}"#;
    std::fs::write(dir.join("opcodes.json"), opcodes).unwrap();
    std::fs::write(dir.join("cardtimes.json"), times).unwrap();
    let u = usage::read(&dir.join("opcodes.json"), Some(&dir.join("cardtimes.json"))).unwrap();
    let (plain, sdwa) = (form("v_add_f32", "VOP2"), form("v_add_f32", "VOP2_SDWA"));
    assert_eq!(
        (
            u.count(&plain),
            u.count(&sdwa),
            u.count(&form("v_add_f32", "VOP3"))
        ),
        (6, 4, 0)
    );
    let share = u.cost_share(&plain).unwrap() + u.cost_share(&sdwa).unwrap();
    let expected = 100.0 * (3.0 * 5.0 / 10.0 + 1.0 * 5.0 / 90.0) / 4.0;
    assert!((share - expected).abs() < 1e-9, "{share} {expected}");
    assert!(usage::read(&dir.join("opcodes.json"), Some(&dir.join("missing.json"))).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The catalogue of this build: every form a record with at least one level or a probe
/// without conclusion, the levels apart, the outputs written.
#[test]
fn the_catalogue_holds_levels_with_their_evidence() {
    let rdna1 = Spec::rdna1().unwrap();
    let inputs = catalog::Inputs {
        spec: rdna2(),
        rdna1: &rdna1,
        usage: None,
        tv: None,
        probe: true,
        jobs: 4,
    };
    let c = catalog::build(&inputs).unwrap();
    assert_eq!((c.schema, c.forms.len()), ("viper.isa/1", 1887));
    let record = |id: &str| c.forms.iter().find(|r| r.id == id).unwrap();
    let held = |id: &str| {
        record(id)
            .levels
            .iter()
            .map(|l| l.level)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        held("v_add_f32/VOP2"),
        [
            "verifie_par_tests",
            "verifie_par_reference_independante",
            "prouve_dans_un_modele",
            "indetermine"
        ]
    );
    assert_eq!(held("buffer_atomic_add_x2/MUBUF"), ["non_implemente"]);
    assert!(held("v_fmac_legacy_f32/VOP2").contains(&"refute_par_contre_exemple"));
    let legacy = record("v_fma_legacy_f32/VOP3");
    assert_eq!(
        legacy.generations.decoder.as_deref(),
        Some("v_mad_legacy_f32")
    );
    assert_eq!(
        legacy.generations.rdna1.as_deref(),
        Some("v_mad_legacy_f32")
    );
    assert!(legacy.generations.rdna1_description.is_some());
    assert!(
        c.decoder_only
            .iter()
            .any(|d| d.name == "v_mac_f32" && d.rdna1.as_deref() == Some("v_mac_f32"))
    );
    assert!(
        c.forms
            .iter()
            .all(|r| !r.levels.is_empty() || r.layers.lowered.status == "inconclusive")
    );
    assert!(
        c.gaps["mis_decoded"]
            .iter()
            .any(|g| g.id == "ds_wrap_rtn_b32/DS")
    );
    let read = |forms| -> serde_json::Value {
        serde_json::from_str(&page::json(&c, forms).unwrap()).unwrap()
    };
    assert_eq!(read(true)["forms"].as_array().map(Vec::len), Some(1887));
    assert!(read(false)["forms"].is_null() && read(false)["gaps"]["absent"].is_array());
    assert!(page::markdown(&c, 5).contains("| prouvé dans un modèle |"));
}
