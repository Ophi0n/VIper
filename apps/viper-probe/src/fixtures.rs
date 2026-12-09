//! What the GPU tests run, written once by `larp-shader`'s own dumps (`README.md` says
//! how to write them again) and kept here so that the tests need nothing built first.

/// Rows of `VIR_PROBES_DUMP=1`: every seventh row of the variants the tests run, and
/// every row of `v_min_f32` and `v_max_f32` (finding N2).
pub const ROWS: &str = include_str!("../fixtures/rows.txt");

/// The proof of concept's eligible program (`VIR_EMIT_DUMP`), per lane and
/// wave-faithful, with no wave size required: any SM 6.6 adapter loads them.
pub const PER_LANE: &[u8] = include_bytes!("../fixtures/vir-eligible-per_lane-any.compute.dxil");
pub const WAVE_FAITHFUL: &[u8] = include_bytes!("../fixtures/vir-eligible-wave-any.compute.dxil");
/// The dispatches both run on, with what the console interpreter stores.
pub const CASES: &str = include_str!("../fixtures/vir-eligible.cases.txt");

/// The variants whose rows are in [`ROWS`].
pub const PROBES: [u32; 12] = [0, 4, 5, 6, 9, 12, 17, 19, 25, 33, 40, 47];

#[test]
fn the_fixtures_are_what_the_dumps_write() {
    let dump = crate::semantic::dump(ROWS);
    for probe in PROBES {
        let rows = dump.rows.iter().filter(|row| row.probe == probe).count();
        assert_eq!(
            rows,
            if matches!(probe, 4 | 5) { 576 } else { 83 },
            "probe {probe}"
        );
    }
    assert_eq!(dump.rows.len(), 2 * 576 + 10 * 83);
    let cases = crate::text::cases(CASES).expect("cases");
    assert_eq!(cases.len(), 14);
    assert!(
        cases
            .iter()
            .all(|case| case.input.len() == 3 * 64 && case.expect.len() == 4 * 64)
    );
    for container in [PER_LANE, WAVE_FAITHFUL] {
        assert_eq!(&container[..4], b"DXBC");
        assert_eq!(
            container[4..20],
            larp_shader::emit::container_digest(container)
        );
    }
}
