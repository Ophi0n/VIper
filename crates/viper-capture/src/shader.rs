//! A translation's identity as `larp-shader` gives it (feature `shader`): its settings,
//! the digest of the host interface it declares, and the options a package's settings
//! translate under again. The capture and the replay both take them from here.

use std::collections::BTreeMap;

use larp_shader::emit::{HostModel, HostShader, Options};

/// `options`' settings as a package keeps them.
pub fn settings(options: &Options) -> BTreeMap<String, String> {
    options
        .settings()
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

/// The digest of what `shader` declares that the host binds by: its user data, root
/// views, immediate samplers, and the table entries its bind reads.
pub fn interface(shader: &HostShader) -> String {
    crate::interface_digest(&[
        &shader.stage,
        &shader.user_data,
        &shader.root_cbvs,
        &shader.root_srvs,
        &shader.root_uavs,
        &shader.static_samplers,
        &shader.root_indexed_views,
        &shader.half_views,
        &shader.slot_views,
    ])
}

/// The host model `settings` name (`host.*`); what they do not name is its default.
pub fn host_model(settings: &BTreeMap<String, String>) -> HostModel {
    let flag = |name: &str| settings.get(name).is_some_and(|v| v == "1");
    let number = |name: &str| settings.get(name).and_then(|v| v.parse().ok()).unwrap_or(0);
    HostModel {
        amd: flag("host.amd"),
        rdna4: flag("host.rdna4"),
        max_wave: number("host.max_wave"),
        view_heap_limit: number("host.view_heap_limit"),
        view_title_limit: number("host.view_title_limit"),
        native_half: flag("host.native_half"),
        native_min_max: flag("host.native_min_max"),
        ..HostModel::default()
    }
}

/// The options `settings` name, switches and host alike: what the package was translated
/// under, or a variant of it.
pub fn options(settings: &BTreeMap<String, String>) -> Options {
    Options::from_vars(|name| settings.get(name).cloned(), host_model(settings))
}

/// Whether `options` widen every console wave64 compute program (`LARP_AMD_WIDEN=all`, or
/// any spelling of it). Such a translation is studied offline under RGA only: a widened
/// shader crashed a driver's compiler, so no pipeline of it is made on a card unless a
/// study asks for it.
pub fn widens_all(options: &Options) -> bool {
    let widen = options
        .settings()
        .into_iter()
        .find(|(name, _)| *name == "LARP_AMD_WIDEN");
    widen.is_some_and(|(_, value)| value == "all")
}
