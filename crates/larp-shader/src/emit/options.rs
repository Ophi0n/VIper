//! The translator's strategy switches and host model as one value ([`Options`]), and a scope
//! that translates under it on the calling thread ([`with_options`]).
//!
//! Outside a scope every accessor reads what it always read: the `LARP_*` switches it keeps
//! once per process, the ones it reads at each call, and what the host told the setters
//! (`set_host_*`). Inside one it reads the scope's value instead, so threads that each hold a
//! scope translate under their own options at once.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::sync::atomic::Ordering::Relaxed;

use super::lower::{self, FmaForm, LegacyMul, OmodRule};
use super::{NoLiveQuads, half_convert, shader};

/// What the host tells the translator before it translates (`set_host_amd`,
/// `set_host_rdna2`, `set_host_rdna4`, `set_host_max_wave`, `set_view_heap_limit`,
/// `set_view_title_limit`, `half_convert::set_native`, `set_native_ops`,
/// `set_native_min_max`, `set_learned_no_live_quads`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostModel {
    pub amd: bool,
    pub rdna2: bool,
    pub rdna4: bool,
    pub max_wave: u32,
    pub view_heap_limit: u32,
    pub view_title_limit: u32,
    pub native_half: bool,
    pub native_half_ops: bool,
    pub native_min_max: bool,
    pub learned_no_live_quads: Vec<u64>,
}

impl HostModel {
    /// What the setters of this process were told.
    pub fn current() -> HostModel {
        HostModel {
            amd: lower::HOST_IS_AMD.load(Relaxed),
            rdna2: lower::HOST_RDNA2.load(Relaxed),
            rdna4: lower::HOST_RDNA4.load(Relaxed),
            max_wave: lower::HOST_MAX_WAVE.load(Relaxed),
            view_heap_limit: shader::VIEW_LIMIT.load(Relaxed),
            view_title_limit: shader::TITLE_LIMIT.load(Relaxed),
            native_half: half_convert::NATIVE.load(Relaxed),
            native_half_ops: half_convert::NATIVE_OPS.load(Relaxed),
            native_min_max: half_convert::NATIVE_MIN_MAX.load(Relaxed),
            learned_no_live_quads: super::LEARNED_NO_LIVE_QUADS
                .get()
                .cloned()
                .unwrap_or_default(),
        }
    }
}

/// Every switch a translation reads ([`crate::SWITCHES`]) as its parser reads it, and the
/// host model. Made by [`Options::from_env`] or [`Options::from_vars`]; [`with_options`]
/// translates under it, [`Options::canonical`] names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub(super) loop_limit: u32,
    pub(super) loop_report: bool,
    pub(super) loop_exit: Option<bool>,
    pub(super) join_edges: Option<bool>,
    pub(super) scalar_memory: bool,
    pub(super) wave_flow: bool,
    pub(super) shader_opt: u32,
    pub(super) no_live_quads: NoLiveQuads,
    pub(super) mesh_edge_flags: bool,
    pub(super) mesh_counts_exact: bool,
    pub(super) fast_legacy_mul: bool,
    pub(super) guarded_legacy_mul: bool,
    pub(super) legacy_mul_form: Option<LegacyMul>,
    pub(super) legacy_mul_proofs: bool,
    pub(super) fma_form: FmaForm,
    pub(super) half_round_add: bool,
    pub(super) mad64_dwords: bool,
    pub(super) lane32: bool,
    pub(super) legacy_fma_fused: bool,
    pub(super) amd_widen: Option<Vec<u64>>,
    pub(super) bvh_fences: Option<bool>,
    pub(super) heap_first_lane: Option<bool>,
    pub(super) defer_discards: bool,
    pub(super) heap_nonuniform: String,
    pub(super) native_half_ops: Option<bool>,
    pub(super) omod: OmodRule,
    pub(super) synth_rules: u32,
    pub(super) host: HostModel,
}

impl Options {
    /// The switches of this process's environment now and the host model its setters were
    /// told ([`HostModel::current`]): what a translation outside any scope reads, as long as
    /// neither changes after the first translation.
    pub fn from_env() -> Options {
        Self::read(&|name| std::env::var_os(name), HostModel::current())
    }

    /// The switches `vars` gives by name (`None`: unset), as a process with that environment
    /// reads them, and `host`.
    pub fn from_vars(vars: impl Fn(&str) -> Option<String>, host: HostModel) -> Options {
        Self::read(&|name| vars(name).map(OsString::from), host)
    }

    fn read(os: &dyn Fn(&str) -> Option<OsString>, mut host: HostModel) -> Options {
        let var = |name: &str| os(name).and_then(|v| v.into_string().ok());
        let is = |name: &str, value: &str| var(name).is_some_and(|v| v.trim() == value);
        let loop_limit = super::parse_loop_limit(var("LARP_SHADER_LOOP_LIMIT").as_deref());
        let loop_report = os("LARP_LOOP_REPORT").is_some_and(|v| v != "0");
        let diagnostics = cfg!(feature = "diagnostics");
        host.learned_no_live_quads.sort_unstable();
        host.learned_no_live_quads.dedup();
        Options {
            loop_limit: if diagnostics {
                loop_limit
            } else {
                lower::LOOP_LIMIT
            },
            loop_report: diagnostics && loop_report,
            loop_exit: switch(var("LARP_LOOP_EXIT").as_deref()),
            join_edges: switch(var("LARP_JOIN_EDGES").as_deref()),
            scalar_memory: is("LARP_SCALAR_MEMORY", "1"),
            wave_flow: is("LARP_WAVE_FLOW", "proven"),
            shader_opt: super::parse_shader_opt(var("LARP_SHADER_OPT").as_deref()),
            no_live_quads: super::parse_no_live_quads(var("LARP_NO_LIVE_QUADS").as_deref()),
            mesh_edge_flags: os("LARP_MESH_EDGE_FLAGS").is_some_and(|v| v == "1"),
            mesh_counts_exact: var("LARP_MESH_COUNTS")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("exact")),
            fast_legacy_mul: is("LARP_FAST_LEGACY_MUL", "1"),
            guarded_legacy_mul: is("LARP_FAST_LEGACY_MUL", "guarded"),
            legacy_mul_form: lower::parse_legacy_mul_form(var("LARP_LEGACY_MUL_FORM").as_deref()),
            legacy_mul_proofs: is("LARP_LEGACY_MUL_PROOFS", "1"),
            fma_form: lower::parse_fma_form(var("LARP_FMA_FORM").as_deref()),
            half_round_add: is("LARP_HALF_ROUND", "add"),
            mad64_dwords: lower::mad64_carry_override(var("LARP_MAD64_CARRY").as_deref())
                .unwrap_or(host.amd && host.rdna2),
            lane32: is("LARP_LANE32", "1"),
            legacy_fma_fused: lower::parse_legacy_fma(var("LARP_LEGACY_FMA").as_deref()),
            amd_widen: lower::parse_amd_widen(&var("LARP_AMD_WIDEN").unwrap_or_default()),
            bvh_fences: switch(var("LARP_BVH_FENCES").as_deref()),
            heap_first_lane: switch(var("LARP_HEAP_FIRST_LANE").as_deref()),
            defer_discards: is("LARP_DEFER_DISCARDS", "1"),
            heap_nonuniform: var("LARP_HEAP_NONUNIFORM").unwrap_or_default(),
            native_half_ops: switch(var("LARP_NATIVE_HALF_OPS").as_deref()),
            omod: lower::parse_omod(var("LARP_OMOD").as_deref()),
            synth_rules: lower::synth::parse(var("LARP_SYNTH_RULES").as_deref()),
            host,
        }
    }

    pub(super) fn loop_exit(&self) -> bool {
        self.loop_exit.unwrap_or_else(|| !super::on_wine())
    }

    pub(super) fn join_edges(&self) -> bool {
        self.join_edges.unwrap_or_else(|| !super::on_wine())
    }

    pub(super) fn bvh_fences(&self) -> bool {
        self.bvh_fences.unwrap_or(self.host.amd)
    }

    pub(super) fn heap_first_lane(&self) -> bool {
        self.heap_first_lane.unwrap_or(self.host.amd)
    }

    pub(super) fn native_half_ops(&self) -> bool {
        self.native_half_ops.unwrap_or(self.host.native_half_ops)
    }

    pub(super) fn heap_nonuniform_programs(&self) -> Vec<u64> {
        lower::heap_nonuniform_of(&self.heap_nonuniform, self.host.amd, self.host.rdna2)
    }

    pub(super) fn amd_widens(&self, hash: u64) -> bool {
        match &self.amd_widen {
            None => true,
            Some(list) => hash != 0 && list.contains(&hash),
        }
    }

    /// The pixel programs translated with their killed lanes leaving at the kill (`None`:
    /// every one), the host's default and learned list taken.
    fn no_live_quads_programs(&self) -> Option<Vec<u64>> {
        match &self.no_live_quads {
            NoLiveQuads::All => None,
            NoLiveQuads::Named(named) => Some(named.clone()),
            NoLiveQuads::ByHost if self.host.amd => Some(
                [
                    &super::DEFAULT_NO_LIVE_QUADS[..],
                    &self.host.learned_no_live_quads,
                ]
                .concat(),
            ),
            NoLiveQuads::ByHost | NoLiveQuads::None => Some(Vec::new()),
        }
    }

    /// Every setting as the translation takes it, sorted by name: each switch by its
    /// variable, with a value its parser reads back as the same (defaults that the host or
    /// Wine decide resolved), then the host fields read directly (`host.*`). The host's
    /// RDNA 2 mark, half-float operations probe and learned list act only through the
    /// defaults of `LARP_HEAP_NONUNIFORM`, `LARP_NATIVE_HALF_OPS` and `LARP_NO_LIVE_QUADS`,
    /// and are named there.
    pub fn settings(&self) -> Vec<(&'static str, String)> {
        let on = |b: bool| String::from(if b { "1" } else { "0" });
        let fast_legacy = match (self.fast_legacy_mul, self.guarded_legacy_mul) {
            (true, _) => "1",
            (_, true) => "guarded",
            _ => "0",
        };
        let legacy_form = match self.legacy_mul_form {
            Some(LegacyMul::Or) => "or",
            Some(LegacyMul::MinAbs) => "minabs",
            Some(LegacyMul::Masked) => "masked",
            Some(LegacyMul::Fast) => "fast",
            None => "default",
        };
        let fma_form = match self.fma_form {
            FmaForm::FMad => "fmad",
            FmaForm::Fast => "fast",
            FmaForm::Split => "split",
            FmaForm::Exact => "exact",
        };
        let every_or =
            |list: Option<Vec<u64>>| list.map_or_else(|| "all".to_owned(), |l| hashes(&l));
        let host = &self.host;
        let mut settings = vec![
            ("LARP_AMD_WIDEN", every_or(self.amd_widen.clone())),
            ("LARP_BVH_FENCES", on(self.bvh_fences())),
            ("LARP_DEFER_DISCARDS", on(self.defer_discards)),
            ("LARP_FAST_LEGACY_MUL", fast_legacy.to_owned()),
            ("LARP_FMA_FORM", fma_form.to_owned()),
            (
                "LARP_HALF_ROUND",
                String::from(if self.half_round_add { "add" } else { "bits" }),
            ),
            ("LARP_HEAP_FIRST_LANE", on(self.heap_first_lane())),
            (
                "LARP_HEAP_NONUNIFORM",
                hashes(&self.heap_nonuniform_programs()),
            ),
            ("LARP_JOIN_EDGES", on(self.join_edges())),
            ("LARP_LANE32", on(self.lane32)),
            (
                "LARP_LEGACY_FMA",
                String::from(if self.legacy_fma_fused { "fused" } else { "unfused" }),
            ),
            ("LARP_LEGACY_MUL_FORM", legacy_form.to_owned()),
            ("LARP_LEGACY_MUL_PROOFS", on(self.legacy_mul_proofs)),
            ("LARP_LOOP_EXIT", on(self.loop_exit())),
            ("LARP_LOOP_REPORT", on(self.loop_report)),
            (
                "LARP_MAD64_CARRY",
                String::from(if self.mad64_dwords { "dwords" } else { "i64" }),
            ),
            (
                "LARP_MESH_COUNTS",
                String::from(if self.mesh_counts_exact {
                    "exact"
                } else {
                    "default"
                }),
            ),
            ("LARP_MESH_EDGE_FLAGS", on(self.mesh_edge_flags)),
            ("LARP_NATIVE_HALF_OPS", on(self.native_half_ops())),
            (
                "LARP_NO_LIVE_QUADS",
                every_or(self.no_live_quads_programs()),
            ),
            (
                "LARP_OMOD",
                String::from(match self.omod {
                    OmodRule::Guide => "guide",
                    OmodRule::Always => "always",
                }),
            ),
            ("LARP_SCALAR_MEMORY", on(self.scalar_memory)),
            ("LARP_SHADER_LOOP_LIMIT", self.loop_limit.to_string()),
            ("LARP_SHADER_OPT", self.shader_opt.to_string()),
            ("LARP_SYNTH_RULES", lower::synth::show(self.synth_rules)),
            (
                "LARP_WAVE_FLOW",
                String::from(if self.wave_flow { "proven" } else { "off" }),
            ),
            ("host.amd", on(host.amd)),
            ("host.max_wave", host.max_wave.to_string()),
            ("host.native_half", on(host.native_half)),
            ("host.native_min_max", on(host.native_min_max)),
            ("host.rdna4", on(host.rdna4)),
            ("host.view_heap_limit", host.view_heap_limit.to_string()),
            ("host.view_title_limit", host.view_title_limit.to_string()),
        ];
        settings.sort_unstable();
        settings
    }

    /// [`Options::settings`] as text, a `name=value` line each: the same for two options
    /// that translate alike, whatever spelling of the switches made them.
    pub fn canonical(&self) -> String {
        self.settings()
            .iter()
            .map(|(name, value)| format!("{name}={value}\n"))
            .collect()
    }

    /// The BLAKE3 (hex) of [`Options::canonical`].
    pub fn digest(&self) -> String {
        blake3::hash(self.canonical().as_bytes())
            .to_hex()
            .to_string()
    }

    /// These options with the changes `text` names, as `viper-probe replay --translate` reads
    /// them: `NAME=VALUE` pairs by commas, `NAME=` to unset one, `as-captured` for none. Each
    /// name is one of [`Options::settings`]; the changes apply to those settings, which are then
    /// read as a process with them for environment and host reads them. The host fields the
    /// settings do not name (RDNA 2, the half-float operations probe, the learned list) stay
    /// these options'.
    pub fn changed(&self, text: &str) -> Result<Options, String> {
        let mut settings: BTreeMap<&str, Option<String>> =
            self.settings().into_iter().map(|(name, value)| (name, Some(value))).collect();
        for (name, value) in changes(text)? {
            let setting = settings
                .get_mut(name)
                .ok_or(format!("`{name}` is no setting of the translator"))?;
            *setting = (!value.is_empty()).then(|| value.to_owned());
        }
        let get = |name: &str| settings.get(name).cloned().flatten();
        let flag = |name: &str| get(name).is_some_and(|v| v == "1");
        let number = |name: &str| get(name).and_then(|v| v.parse().ok()).unwrap_or(0);
        let host = HostModel {
            amd: flag("host.amd"),
            rdna4: flag("host.rdna4"),
            max_wave: number("host.max_wave"),
            view_heap_limit: number("host.view_heap_limit"),
            view_title_limit: number("host.view_title_limit"),
            native_half: flag("host.native_half"),
            native_min_max: flag("host.native_min_max"),
            ..self.host.clone()
        };
        Ok(Options::from_vars(get, host))
    }

    /// The settings where these options differ from `base`, each `name=value` as
    /// [`Options::canonical`] writes it, separated by spaces: empty for options that translate
    /// as `base` does.
    pub fn changes_from(&self, base: &Options) -> String {
        let mine = self.settings();
        let theirs = base.settings();
        mine.iter()
            .zip(&theirs)
            .filter(|(mine, theirs)| mine != theirs)
            .map(|((name, value), _)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The settings `text` changes ([`Options::changed`]), each name with its value (empty: unset).
fn changes(text: &str) -> Result<Vec<(&str, &str)>, String> {
    if text.trim() == "as-captured" {
        return Ok(Vec::new());
    }
    text.split(',')
        .map(|pair| {
            let (name, value) = pair
                .trim()
                .split_once('=')
                .ok_or(format!("`{pair}` is no NAME=VALUE"))?;
            if name.is_empty() {
                return Err(format!("`{pair}` names no setting"));
            }
            Ok((name, value))
        })
        .collect()
}

/// A switch's `1` (on) or `0` (off), spaces aside; anything else leaves its default.
fn switch(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    }
}

/// Program hashes (16 hex digits) sorted, by commas; `none` for none.
fn hashes(list: &[u64]) -> String {
    let mut list = list.to_vec();
    list.sort_unstable();
    list.dedup();
    if list.is_empty() {
        return "none".to_owned();
    }
    list.iter()
        .map(|h| format!("{h:016x}"))
        .collect::<Vec<_>>()
        .join(",")
}

thread_local! {
    static SCOPE: RefCell<Option<Options>> = const { RefCell::new(None) };
}

/// Runs `f` with every translation on this thread under `options`; the thread's scope before
/// comes back after, a panic's unwinding included. Other threads are untouched.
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

/// `read` of this thread's scope, if it is in one ([`with_options`]).
pub(super) fn scoped<R>(read: impl FnOnce(&Options) -> R) -> Option<R> {
    SCOPE.with_borrow(|scope| scope.as_ref().map(read))
}
