//! A translation's identity as `larp-shader` gives it (feature `shader`): its settings,
//! the digest of the host interface it declares, and the options a package's settings
//! translate under again. The capture and the replay both take them from here.

use std::collections::BTreeMap;

use larp_shader::emit::{HostModel, HostShader, Options};

/// Fingerprint of the translator sources used in research records. Shader cache
/// compatibility remains the runtime's decision.
pub fn sources() -> &'static str {
    static SOURCES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SOURCES.get_or_init(|| {
        let mut hash = blake3::Hasher::new();
        for source in larp_shader::sources().iter().chain(larp_shader::scoped_sources()) {
            hash.update(&(source.len() as u64).to_le_bytes());
            hash.update(source.as_bytes());
        }
        hash.finalize().to_hex().to_string()
    })
}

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
        rdna2: flag("host.rdna2"),
        rdna4: flag("host.rdna4"),
        max_wave: number("host.max_wave"),
        view_heap_limit: number("host.view_heap_limit"),
        view_title_limit: number("host.view_title_limit"),
        native_half: flag("host.native_half"),
        native_half_ops: flag("host.native_half_ops"),
        native_min_max: flag("host.native_min_max"),
        ..HostModel::default()
    }
}

/// The options `settings` name, switches and host alike: what the package was translated
/// under, or a variant of it.
pub fn options(settings: &BTreeMap<String, String>) -> Options {
    Options::from_vars(|name| settings.get(name).cloned(), host_model(settings))
}

/// Refuse historically widened DXIL before creating a pipeline. Some variants removed
/// the GPU device during driver compilation. City does not translate this option.
pub fn widens_all(settings: &BTreeMap<String, String>) -> bool {
    settings.get("LARP_AMD_WIDEN").is_some_and(|value| {
        matches!(value.trim().to_ascii_lowercase().as_str(), "all" | "1" | "on" | "yes" | "true")
    })
}
