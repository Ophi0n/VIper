//! Translator settings for one explicit experiment or captured program.

use std::{cell::RefCell, collections::BTreeMap, ffi::OsString};
use std::sync::atomic::Ordering::Relaxed;

use super::{NoLiveQuads, lower, shader};

/// The captured device settings that affect translation. The RDNA and FP16
/// fields of the older package format remain readable for historical reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostModel {
    pub amd: bool,
    pub nvidia: bool,
    pub rdna2: bool,
    pub rdna4: bool,
    pub max_wave: u32,
    pub view_heap_limit: u32,
    pub view_title_limit: u32,
    pub single_return: bool,
    pub ps_keep_waterfall_default: bool,
    pub native_half: bool,
    pub native_half_ops: bool,
    pub native_min_max: bool,
    pub learned_no_live_quads: Vec<u64>,
}

impl HostModel {
    pub fn current() -> Self {
        Self {
            amd: lower::HOST_IS_AMD.load(Relaxed),
            nvidia: lower::HOST_NVIDIA.load(Relaxed),
            max_wave: lower::HOST_MAX_WAVE.load(Relaxed),
            view_heap_limit: shader::VIEW_LIMIT.load(Relaxed),
            view_title_limit: shader::TITLE_LIMIT.load(Relaxed),
            single_return: shader::SINGLE_RETURN.load(Relaxed),
            ps_keep_waterfall_default: lower::PS_KEEP_WATERFALL_DEFAULT.load(Relaxed),
            ..Self::default()
        }
    }

    fn from_settings(vars: &impl Fn(&str) -> Option<String>, mut host: Self) -> Self {
        for (key, field) in [
            ("host.amd", &mut host.amd),
            ("host.nvidia", &mut host.nvidia),
            ("host.rdna2", &mut host.rdna2),
            ("host.rdna4", &mut host.rdna4),
            ("host.single_return", &mut host.single_return),
            ("host.ps_keep_waterfall_default", &mut host.ps_keep_waterfall_default),
            ("host.native_half", &mut host.native_half),
            ("host.native_half_ops", &mut host.native_half_ops),
            ("host.native_min_max", &mut host.native_min_max),
        ] {
            if let Some(value) = vars(key) {
                *field = value == "1";
            }
        }
        for (key, field) in [
            ("host.max_wave", &mut host.max_wave),
            ("host.view_heap_limit", &mut host.view_heap_limit),
            ("host.view_title_limit", &mut host.view_title_limit),
        ] {
            if let Some(value) = vars(key).and_then(|v| v.parse().ok()) {
                *field = value;
            }
        }
        host
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub(super) host: HostModel,
    pub(super) loop_limit: u32,
    pub(super) loop_report: bool,
    pub(super) loop_exit: bool,
    pub(super) join_edges: bool,
    pub(super) shader_opt: u32,
    pub(super) defer_discards: bool,
    pub(super) coherent_views: bool,
    pub(super) bvh_fences: bool,
    pub(super) heap_first_lane: bool,
    pub(super) ps_keep_waterfall: bool,
    pub(super) mesh_edge_flags: bool,
    pub(super) host_float: u32,
    pub(super) no_live_quads: NoLiveQuads,
}

impl Options {
    pub fn from_env() -> Self {
        Self::read(|name| std::env::var_os(name), HostModel::current())
    }

    pub fn from_vars(vars: impl Fn(&str) -> Option<String>, host: HostModel) -> Self {
        let host = HostModel::from_settings(&vars, host);
        Self::read(|name| vars(name).map(OsString::from), host)
    }

    fn read(vars: impl Fn(&str) -> Option<OsString>, host: HostModel) -> Self {
        let text = |name| vars(name).and_then(|v| v.into_string().ok());
        let asked = |name| larp_core::switch::asked_in(name, vars(name).as_deref());
        let wine = super::on_wine();
        let defer = text("LARP_DEFER_DISCARDS");
        let defer = defer.as_deref().map(str::trim).unwrap_or_default();
        let defer = defer.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
            .map_or(defer, str::trim);
        Self {
            loop_limit: if cfg!(feature = "diagnostics") {
                super::parse_loop_limit(text("LARP_SHADER_LOOP_LIMIT").as_deref())
            } else {
                super::DEFAULT_LOOP_LIMIT
            },
            loop_report: cfg!(feature = "diagnostics")
                && super::loop_report_enabled(vars("LARP_LOOP_REPORT").as_deref()),
            loop_exit: super::windows_switch_for("LARP_LOOP_EXIT", vars("LARP_LOOP_EXIT").as_deref(), wine),
            join_edges: super::windows_switch_for("LARP_JOIN_EDGES", vars("LARP_JOIN_EDGES").as_deref(), wine),
            shader_opt: super::parse_shader_opt(text("LARP_SHADER_OPT").as_deref()),
            defer_discards: larp_core::switch::on_off(defer).unwrap_or(!defer.is_empty()),
            coherent_views: asked("LARP_COHERENT_VIEWS").unwrap_or(host.amd),
            bvh_fences: asked("LARP_BVH_FENCES").unwrap_or(host.amd),
            heap_first_lane: lower::heap_first_lane_default(host.amd, wine, asked("LARP_HEAP_FIRST_LANE")),
            ps_keep_waterfall: lower::parse_ps_keep_waterfall_override(text("LARP_PS_KEEP_WATERFALL").as_deref())
                .unwrap_or(host.ps_keep_waterfall_default),
            mesh_edge_flags: vars("LARP_MESH_EDGE_FLAGS").is_some_and(|v| v == "1"),
            host_float: lower::resolve_host_float_bits(lower::parse_host_float_bits(text("LARP_HOST_FLOAT").as_deref()), host.nvidia),
            no_live_quads: super::parse_no_live_quads(text("LARP_NO_LIVE_QUADS").as_deref()),
            host,
        }
    }

    pub fn settings(&self) -> Vec<(&'static str, String)> {
        let on = |b| u8::from(b).to_string();
        let h = &self.host;
        // The conventional switch spelling "1" enables every float bit.
        let float = if self.host_float == 1 { "01".into() } else { self.host_float.to_string() };
        vec![
            ("LARP_BVH_FENCES", on(self.bvh_fences)),
            ("LARP_COHERENT_VIEWS", on(self.coherent_views)),
            ("LARP_DEFER_DISCARDS", on(self.defer_discards)),
            ("LARP_HEAP_FIRST_LANE", on(self.heap_first_lane)),
            ("LARP_HOST_FLOAT", float),
            ("LARP_JOIN_EDGES", on(self.join_edges)),
            ("LARP_LOOP_EXIT", on(self.loop_exit)),
            ("LARP_LOOP_REPORT", on(self.loop_report)),
            ("LARP_MESH_EDGE_FLAGS", on(self.mesh_edge_flags)),
            ("LARP_NO_LIVE_QUADS", self.no_live_quads.key(super::live_quads_host_for(h.amd, super::on_wine())).unwrap_or_else(|| "none".into())),
            ("LARP_PS_KEEP_WATERFALL", on(self.ps_keep_waterfall)),
            ("LARP_SHADER_LOOP_LIMIT", self.loop_limit.to_string()),
            ("LARP_SHADER_OPT", self.shader_opt.to_string()),
            ("host.amd", on(h.amd)),
            ("host.max_wave", h.max_wave.to_string()),
            ("host.native_half", on(h.native_half)),
            ("host.native_half_ops", on(h.native_half_ops)),
            ("host.native_min_max", on(h.native_min_max)),
            ("host.nvidia", on(h.nvidia)),
            ("host.ps_keep_waterfall_default", on(h.ps_keep_waterfall_default)),
            ("host.rdna2", on(h.rdna2)),
            ("host.rdna4", on(h.rdna4)),
            ("host.single_return", on(h.single_return)),
            ("host.view_heap_limit", h.view_heap_limit.to_string()),
            ("host.view_title_limit", h.view_title_limit.to_string()),
        ]
    }

    pub fn canonical(&self) -> String {
        self.settings().into_iter().map(|(k, v)| format!("{k}={v}\n")).collect()
    }

    pub fn digest(&self) -> String {
        blake3::hash(self.canonical().as_bytes()).to_hex().to_string()
    }

    /// Accepts comma-separated overrides against these settings.
    pub fn changed(&self, text: &str) -> Result<Self, String> {
        if text.trim() == "as-captured" {
            return Ok(self.clone());
        }
        let mut settings: BTreeMap<_, _> = self.settings().into_iter().collect();
        let mut previous = None;
        for pair in text.split(',').map(str::trim) {
            let Some((name, value)) = pair.split_once('=') else {
                if previous == Some("LARP_NO_LIVE_QUADS") && !pair.is_empty() {
                    let hashes = settings.get_mut("LARP_NO_LIVE_QUADS").expect("known setting");
                    hashes.push(',');
                    hashes.push_str(pair);
                    continue;
                }
                return Err(format!("`{pair}` is no NAME=VALUE"));
            };
            let name = name.trim();
            if name.starts_with("host.rdna") || name.starts_with("host.native_") {
                return Err(format!("`{name}` only describes historical translators"));
            }
            if !cfg!(feature = "diagnostics")
                && matches!(name, "LARP_SHADER_LOOP_LIMIT" | "LARP_LOOP_REPORT")
            {
                return Err(format!("`{name}` requires larp-shader/diagnostics"));
            }
            let setting = settings.get_mut(name)
                .ok_or_else(|| format!("`{name}` is no setting of the translator"))?;
            *setting = value.trim().to_owned();
            previous = Some(name);
        }
        Ok(Self::from_vars(
            |name| settings.get(name).filter(|v| !v.is_empty()).cloned(),
            self.host.clone(),
        ))
    }

    pub fn changes_from(&self, base: &Self) -> String {
        self.settings().into_iter().zip(base.settings())
            .filter(|(mine, theirs)| mine != theirs)
            .map(|((name, value), _)| format!("{name}={value}"))
            .collect::<Vec<_>>().join(" ")
    }
}

thread_local! {
    static SCOPE: RefCell<Option<Options>> = const { RefCell::new(None) };
}

/// Translates under these settings on the calling thread, including nested
/// scopes. No process settings are changed.
pub fn with_options<R>(options: &Options, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Options>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPE.set(self.0.take());
        }
    }
    let _restore = Restore(SCOPE.replace(Some(options.clone())));
    f()
}

pub(super) fn scoped<R>(read: impl FnOnce(&Options) -> R) -> Option<R> {
    SCOPE.with_borrow(|scope| scope.as_ref().map(read))
}
