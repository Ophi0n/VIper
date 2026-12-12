#![cfg(feature = "research")]

use std::collections::BTreeMap;

use larp_shader::emit::{self, HostModel, Options, with_options};

#[test]
fn scoped_options_round_trip_and_restore() {
    let host = HostModel {
        nvidia: true,
        max_wave: 64,
        view_heap_limit: 99,
        view_title_limit: 63,
        single_return: true,
        ps_keep_waterfall_default: true,
        ..HostModel::default()
    };
    let options = Options::from_vars(
        |name| match name {
            "LARP_HOST_FLOAT" => Some("01".into()),
            "LARP_NO_LIVE_QUADS" => Some("0x0123456789abcdef,fedcba9876543210".into()),
            "LARP_HEAP_FIRST_LANE" => Some("yes".into()),
            _ => None,
        },
        host,
    );
    let captured: BTreeMap<_, _> = options.settings().into_iter().collect();
    let replayed = Options::from_vars(|name| captured.get(name).cloned(), HostModel::default());
    assert_eq!(options.digest(), replayed.digest());
    assert!(
        options.changed("LARP_SYNTH_RULES=med3").is_err(),
        "the historical proof catalogue must not advertise live variants"
    );

    let native = (emit::view_heap_limit(), emit::host_float_bits(), emit::single_return());
    with_options(&replayed, || {
        assert_eq!(emit::host_float_bits(), 1);
        assert!(emit::host_nvidia() && emit::single_return());
        assert!(emit::heap_first_lane_enabled() && emit::ps_keep_waterfall_enabled());
        assert_eq!(emit::view_heap_limit(), 99);
        assert_eq!(emit::view_title_limit(), 63);

        let experiment = replayed.changed("host.view_heap_limit=199,LARP_HOST_FLOAT=0").unwrap();
        with_options(&experiment, || {
            assert_eq!(emit::view_heap_limit(), 199);
            assert_eq!(emit::host_float_bits(), 0);
        });
        assert_eq!(emit::view_heap_limit(), 99);
        assert_eq!(emit::host_float_bits(), 1);
    });
    assert_eq!(
        (emit::view_heap_limit(), emit::host_float_bits(), emit::single_return()),
        native
    );
}
