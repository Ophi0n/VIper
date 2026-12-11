//! Translated shaders kept on disk (decision 0003): under the configured
//! cache folder, keyed by the container's content, by the translator
//! that translated it (the BLAKE3 of its sources and settings, [`keys`]),
//! and by the rules by hash that apply to the container's program
//! (`larp_shader::emit::rules_for`), so a changed translator never serves
//! an old translation, one that did not change keeps its translations
//! through a rebuild, and a rule by hash edited, added or removed translates
//! again only the programs it applies to. Entries go through
//! `larp-pipeline`'s content-addressed cache, which writes them
//! atomically; an entry that does not read back is translated again.
//!
//! The entry is our own encoding of [`HostShader`]: a field added to it
//! must be added to `encode` and `decode` too (entries of older builds
//! are ignored anyway).
//!
//! The translator part of a program's key is the output the cache folder's
//! manifest names for it where the manifest stands for this build and this
//! host's settings (`larp_shader::emit::key`, `shader_manifest`), else the
//! translator's sources ([`translator_of`]). An entry keyed on its output is
//! served only if it is that output ([`cached`]), and some are made again
//! and compared ([`spot_check`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use larp_pipeline::{Cache, CacheKey, Converter};
use larp_shader::emit::key::{self, Digest, HostRecord, Manifest, Own};
use larp_shader::emit::{HostModel, HostShader, Options, StaticSampler, UserData};
use larp_shader::resource::RootIndexedView;
use larp_shader::{HwStage, RootType};

static CACHE: OnceLock<Cache> = OnceLock::new();
/// The cache's folder: where the manifest, the host record and the stale
/// mark are ([`keys`], [`stale_mark`]).
static DIR: OnceLock<PathBuf> = OnceLock::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);
/// The hits and misses of entries keyed on the output the manifest names.
static VERIFIED_HITS: AtomicU64 = AtomicU64::new(0);
static VERIFIED_MISSES: AtomicU64 = AtomicU64::new(0);

/// The entries the cache keeps of a program, in the manifest's order
/// (`larp_shader::emit::key::ENTRIES`): its translation, and the quad mask
/// variant of a pixel program's.
pub(crate) const ENTRIES: [&str; key::ENTRIES] = ["shader.dxil", "shader-quad-mask.dxil"];

/// Keeps translated shaders in `dir` from now on.
/// Where the pixel programs device removals were seen at are kept, beside the translations
/// (`larp_shader::emit::set_learned_no_live_quads`): one 16-digit hash a line.
const LEARNED_FILE: &str = "no-live-quads-learned.txt";
static LEARNED_PATH: OnceLock<PathBuf> = OnceLock::new();

/// The programs [`LEARNED_FILE`] in the cache folder `dir` names.
pub(crate) fn learned_programs(dir: &Path) -> Vec<u64> {
    std::fs::read_to_string(dir.join(LEARNED_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| u64::from_str_radix(l.trim(), 16).ok().filter(|_| l.trim().len() == 16))
        .collect()
}

pub fn use_shader_cache(dir: PathBuf) {
    let learned_path = dir.join(LEARNED_FILE);
    let learned = learned_programs(&dir);
    if !learned.is_empty() {
        tracing::info!(
            programs = %learned.iter().map(|h| format!("{h:016x}")).collect::<Vec<_>>().join(","),
            "shader translation: pixel programs an earlier run removed the device at leave at the kill (AMD, {LEARNED_FILE})"
        );
    }
    larp_shader::emit::set_learned_no_live_quads(learned);
    let _ = LEARNED_PATH.set(learned_path);
    match Cache::open(dir.clone()) {
        Ok(cache) => {
            let _ = CACHE.set(cache);
            let _ = DIR.set(dir);
        }
        Err(e) => tracing::warn!(error = %e, "shader cache: cannot be opened, every shader is translated afresh"),
    }
}

/// Shaders found in the cache and translated since the start.
pub(crate) fn counts() -> (u64, u64) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}

/// The translation settings this host runs with, as both keys take them
/// ([`keys`]): the loop limit, the view heap's null slot and the end of
/// the title's slots there (the caller probes them first), the wave forms,
/// the BVH fences, the heap index forms, the host's vendor, the programs
/// marked non-uniform, the `LARP_` switches a translation reads that are
/// set (`larp_shader::emit::key::hash_switches`), and the clean-up passes.
/// Not the package's version, which no translation reads (Darner's
/// `shader_cache::build`).
fn host_values(hash: &mut blake3::Hasher) {
    hash.update(&larp_shader::emit::loop_limit().to_le_bytes());
    // So are the view heap's null slot (it differs by host GPU) and the
    // null slot that ends the title's slots there (it follows from the
    // host's own regions, `descriptor/host.rs`): a translation cached
    // with another clamp must not be served.
    hash.update(&larp_shader::emit::view_heap_limit().to_le_bytes());
    hash.update(&larp_shader::emit::view_title_limit().to_le_bytes());
    // And whether the host runs waves of 32 (wave64 programs are made
    // for them then), whether AMD BVH atomic fences are active, and the
    // switches whose default differs under Wine (`LARP_LOOP_EXIT`,
    // `LARP_JOIN_EDGES`): their names in `SWITCHES` below see only what
    // the environment says.
    hash.update(&[
        u8::from(larp_shader::emit::host_uses_wave32()),
        u8::from(larp_shader::emit::bvh_fences_enabled()),
        u8::from(larp_shader::emit::heap_first_lane()),
        u8::from(larp_shader::emit::loop_exit()),
        u8::from(larp_shader::emit::join_edges()),
        u8::from(larp_shader::emit::half_convert::native()),
        u8::from(larp_shader::emit::half_convert::native_ops()),
        u8::from(larp_shader::emit::half_convert::native_min_max()),
        u8::from(larp_shader::emit::host_is_rdna4()),
        u8::from(larp_shader::emit::mad64_carry_on_dwords()),
        u8::from(larp_shader::emit::scalar_memory()),
        u8::from(larp_shader::emit::wave_flow()),
        // (AMD's own forms of `v_med3_f32`, `v_rcp_f32` and half-float minima)
        u8::from(larp_shader::emit::host_is_amd_now()),
    ]);
    // And the widest waves the host runs: a host of 64-lane waves retries
    // with the 32-lane forms what does not translate for 64.
    hash.update(&larp_shader::emit::host_max_wave().to_le_bytes());
    // And the programs whose heap indices are marked non-uniform: their default list
    // depends on the host (RDNA 2), not only on LARP_HEAP_NONUNIFORM.
    for program in larp_shader::emit::heap_nonuniform_programs() {
        hash.update(&program.to_le_bytes());
    }
    // So are the switches a translation reads: without them here a
    // run with a translator switch set is served the translations an
    // earlier run of the same executable cached with the switch unset.
    larp_shader::emit::key::hash_switches(hash, |name| std::env::var_os(name));
    // And which clean-up passes ran over the translated code.
    // And `LARP_NO_LIVE_QUADS` as it comes out on this host, an AMD card's default included
    // (the host device is made by now): nothing when it takes no program, so the keys of
    // other hosts stay as they were. The learned list is keyed per program (`cached`).
    if let Some(value) = larp_shader::emit::no_live_quads_key() {
        hash.update(b"LARP_NO_LIVE_QUADS=");
        hash.update(value.as_bytes());
        hash.update(&[0]);
    }
    hash.update(&larp_shader::emit::shader_opt().to_le_bytes());
}

/// The digest (hex) of this host's translation settings ([`host_values`]):
/// a manifest made with the same names this build's outputs for them
/// (`larp_shader::emit::key`).
pub(crate) fn host_signature() -> String {
    let mut hash = blake3::Hasher::new();
    host_values(&mut hash);
    hash.finalize().to_hex().to_string()
}

/// The digest (hex) of this file's code, the entries' encoding (`build.rs`).
pub(crate) const CACHE_SOURCE: &str = env!("LARP_SHADER_CACHE_SOURCE");

/// What this process keys its translations on ([`keys`]).
struct Keys {
    /// The translator by its sources (`larp_shader::SOURCES`, their code
    /// without comments, doc comments and tests, with what else it is built
    /// from: the rules by hash are not among them, each program's key takes
    /// its own, [`translation`]), this file's code likewise and this host's
    /// settings ([`host_values`]).
    by_sources: [u8; 32],
    /// [`host_signature`].
    signature: String,
    /// The cache folder's manifest, where it stands for this build and
    /// these settings ([`verified_manifest`]).
    manifest: Option<Manifest>,
}

/// [`Keys`], made at the first translation (the host's settings are set by
/// then), when this host's settings are also recorded for the manifest tool
/// ([`record_host`]).
fn keys() -> &'static Keys {
    static KEYS: OnceLock<Keys> = OnceLock::new();
    KEYS.get_or_init(|| {
        let limit = larp_shader::emit::loop_limit();
        if limit != larp_shader::emit::DEFAULT_LOOP_LIMIT {
            tracing::info!(
                limit,
                "LARP_SHADER_LOOP_LIMIT: translated loops stop sooner"
            );
        }
        crate::descriptor::host::probe_view_limit();
        let signature = host_signature();
        let by_sources = {
            let mut hash = blake3::Hasher::new();
            hash.update(b"translator by sources\0");
            for source in [larp_shader::SOURCES, CACHE_SOURCE] {
                hash.update(&(source.len() as u64).to_le_bytes());
                hash.update(source.as_bytes());
            }
            host_values(&mut hash);
            *hash.finalize().as_bytes()
        };
        record_host(&signature);
        let stale = stale_mark(&signature);
        let manifest = verified_manifest(&signature, stale.as_deref());
        if let Some(mark) = stale {
            let _ = STALE.set(mark);
        }
        Keys { by_sources, signature, manifest }
    })
}

/// The cache folder's manifest (`larp_shader::emit::key::FILE`), if it
/// stands for this build and the settings `signature` and no entry keyed on
/// it was found to be other than it says (the mark `stale`). Anywhere else
/// every program keys on the sources, as without a manifest: a change the
/// tool did not see translates everything again, never serves an old
/// translation.
fn verified_manifest(signature: &str, stale: Option<&Path>) -> Option<Manifest> {
    let dir = DIR.get()?;
    let text = std::fs::read_to_string(dir.join(key::FILE)).ok();
    let manifest = Manifest::parse(text.as_deref().unwrap_or_default());
    let stale = stale.is_some_and(Path::exists);
    let checked = match text {
        None => Err("the cache folder has no translation manifest (larp shader-manifest writes it)"),
        Some(_) if stale => Err("an entry was found to differ from what the manifest says (the stale mark in the cache)"),
        Some(_) => manifest.check(larp_shader::SOURCES, CACHE_SOURCE, key::DIAGNOSTICS, signature),
    };
    match checked {
        Ok(()) => {
            tracing::info!(
                programs = manifest.programs.len(),
                "shader cache: keyed by the outputs the translation manifest names for its programs, any other program \
                 by the translator's sources: a change to its code translates again only where it changes what is made"
            );
            Some(manifest)
        }
        Err(why) => {
            tracing::info!(
                why,
                "shader cache: keyed by the translator's sources: a change to its code translates every shader again"
            );
            None
        }
    }
}

/// Writes what this process told the translator of its host into the cache
/// folder (`larp_shader::emit::key::HOST_FILE`), for the manifest tool
/// (`shader_manifest`) to translate as this process does.
fn record_host(signature: &str) {
    let Some(dir) = DIR.get() else { return };
    let corpus = crate::pipeline::created_shaders_file().unwrap_or_default();
    let switches = larp_shader::SWITCHES
        .iter()
        .filter_map(|&name| Some((name.to_owned(), std::env::var_os(name)?.to_string_lossy().into_owned())))
        .collect();
    let record = HostRecord {
        cache_source: CACHE_SOURCE.to_owned(),
        signature: signature.to_owned(),
        corpus: corpus.to_string_lossy().into_owned(),
        host: HostModel { learned_no_live_quads: Vec::new(), ..HostModel::current() },
        switches,
    };
    if let Err(e) = std::fs::write(dir.join(key::HOST_FILE), record.render()) {
        tracing::debug!(error = %e, "shader cache: this host's settings could not be recorded for larp shader-manifest");
    }
}

/// The mark an entry that is not the output the manifest names leaves for
/// this build and the settings `signature` ([`cached`], [`spot_check`]):
/// with it the next starts key on the sources ([`verified_manifest`]).
fn stale_mark(signature: &str) -> Option<PathBuf> {
    let mut hash = blake3::Hasher::new();
    for part in [larp_shader::SOURCES, CACHE_SOURCE, signature] {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    Some(DIR.get()?.join(format!("stale-translations-{}.txt", &hash.finalize().to_hex()[..16])))
}

/// This process's stale mark ([`stale_mark`]), once [`keys`] are made.
static STALE: OnceLock<PathBuf> = OnceLock::new();

/// Leaves the stale mark, naming the entry that differed.
fn mark_stale(program: &str, id: &str) {
    if let Some(mark) = STALE.get() {
        let _ = std::fs::write(mark, format!("program {program} entry {id}\n"));
    }
}

/// Adds the pixel programs of the commands lists stopped at in a device removal
/// (`host::in_flight`) to the learned list, for the next start; says which are new. Only
/// on AMD, where the safer form is what helps (0x887A0006 on entering the world).
pub(crate) fn learn_from_removal(programs: &[u64]) {
    if programs.is_empty() || !larp_shader::emit::host_is_amd_now() {
        return;
    }
    let Some(path) = LEARNED_PATH.get() else { return };
    let known: Vec<u64> = std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| u64::from_str_radix(l.trim(), 16).ok())
        .collect();
    let mut new = Vec::new();
    for &h in programs {
        if !known.contains(&h) && !new.contains(&h) {
            new.push(h);
        }
    }
    if new.is_empty() {
        return;
    }
    let text: String = new.iter().map(|h| format!("{h:016x}
")).collect();
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()));
    let names = new.iter().map(|h| format!("{h:016x}")).collect::<Vec<_>>().join(",");
    match written {
        Ok(()) => tracing::error!(
            programs = %names,
            "device removal: the pixel programs of the stopped commands are noted; the next start translates them in the safer form ({LEARNED_FILE})"
        ),
        Err(e) => tracing::warn!(programs = %names, "device removal: the pixel programs could not be noted: {e}"),
    }
}



/// Kept translations checked against this translator in a run ([`spot_check`]).
const SPOT_CHECKS: u64 = 16;

/// Whether the cache's `hit`-th hit (from 1) is one to check: the 10th,
/// then every 1,000th, up to [`SPOT_CHECKS`].
fn spot_check_due(hit: u64) -> bool {
    hit >= 10 && (hit - 10) % 1000 == 0 && (hit - 10) / 1000 < SPOT_CHECKS
}

/// A kept translation to check: which converter made it, its container,
/// and the entry as it was read.
struct SpotCheck {
    id: &'static str,
    container: Vec<u8>,
    kept: Vec<u8>,
}

/// Now and then an entry keyed on the output the manifest names
/// ([`spot_check_due`]) is made again on a thread of its own at the lowest
/// priority and compared with the entry. One that differs means the
/// manifest tool did not translate as this process does: a warning, and the
/// stale mark ([`stale_mark`]), with which the next start keys on the
/// sources and translates every shader again. The run goes on with what it
/// has (an old translation was served already).
fn spot_check(id: &'static str, container: &[u8], kept: &[u8]) {
    static QUEUE: Mutex<Option<std::sync::mpsc::Sender<SpotCheck>>> = Mutex::new(None);
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if queue.is_none() {
        let (send, receive) = std::sync::mpsc::channel::<SpotCheck>();
        let spawned = std::thread::Builder::new().name("larp-shader-check".into()).spawn(move || {
            // SAFETY: a plain call on our own thread.
            unsafe {
                use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
            }
            let [mut checked, mut differing] = [0u64; 2];
            for job in receive {
                let made = crate::program_options::translating(&job.container, || {
                    if job.id == ENTRIES[1] {
                        larp_shader::emit::translate_quad_masked(&job.container)
                    } else {
                        larp_shader::emit::translate(&job.container)
                    }
                });
                checked += 1;
                if made.map(|s| encode(&s)).ok().as_deref() != Some(&job.kept[..]) {
                    differing += 1;
                    let program = blake3::hash(&job.container).to_hex();
                    tracing::warn!(
                        program = &program[..16],
                        entry = job.id,
                        "shader cache: a kept translation differs from this translator's; the next start keys on the \
                         sources and translates every shader again"
                    );
                    mark_stale(&program[..16], job.id);
                }
                if checked == SPOT_CHECKS {
                    tracing::info!(checked, differing, "shader cache: kept translations checked against this translator");
                }
            }
        });
        match spawned {
            Ok(_) => *queue = Some(send),
            Err(e) => {
                tracing::warn!(error = %e, "shader cache: no thread to check kept translations");
                return;
            }
        }
    }
    if let Some(send) = queue.as_ref() {
        let _ = send.send(SpotCheck { id, container: container.to_vec(), kept: kept.to_vec() });
    }
}

/// The translation of a console shader container, from the cache when
/// there is one.
pub(crate) fn host_shader(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| larp_shader::emit::translate(c).map_err(|e| e.to_string());
    translation(container, 0, translate)
}

/// The quad mask variant of a pixel program's translation
/// (`larp_shader::emit::translate_quad_masked`), from the cache when there
/// is one: an entry of its own, beside the program's translation.
pub(crate) fn host_shader_quad_masked(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| larp_shader::emit::translate_quad_masked(c).map_err(|e| e.to_string());
    translation(container, 1, translate)
}

/// The translation of `container` by `translate`, the program's entry `entry`
/// ([`ENTRIES`]), from the cache when there is one. A program
/// `LARP_PROGRAM_OPTIONS` lists is translated, and its entry keyed, under its own options;
/// [`keys`] are made outside them, as the process's.
fn translation(
    container: &[u8],
    entry: usize,
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    let options = crate::program_options::of(container);
    let Some(cache) = CACHE.get() else {
        return crate::program_options::under(options, || translate(container));
    };
    let keys = keys();
    crate::program_options::under(options, || {
        let rules = larp_shader::emit::rules_for(container);
        let own = Own::new(per_program(container), &rules);
        let program = larp_shader::emit::program_hash(container);
        let output = expected(keys.manifest.as_ref(), program, own, entry, options);
        let marks = [
            u8::from(larp_shader::emit::host_uses_wave32()),
            u8::from(larp_shader::emit::differs_by_diagnostics(container)),
        ];
        let tail = [&marks[..], &rules[..], &[own.per_program]].concat();
        let head = [&translator_of(keys, output.as_ref(), options)[..], &tail].concat();
        let expected = output.map(|output| Expected { output, by_sources: [&keys.by_sources[..], &tail].concat() });
        cached(cache, ENTRIES[entry], &head, expected.as_ref(), container, translate)
    })
}

/// The output the manifest names for an entry, and the head of the entry's
/// key by the sources ([`KEYED`] bytes), under which this build may have kept
/// it already: a start of this build before its manifest was written.
struct Expected {
    output: Digest,
    by_sources: Vec<u8>,
}

/// The settings of its own a program's entries are keyed on, in one byte:
/// whether a device removal on this PC put it on the learned list, so that a
/// program learned later costs its own translation, not every one's; and
/// whether `LARP_AMD_WIDEN` takes it, 0 or 1 as before for every program it
/// does not take.
pub(crate) fn per_program(container: &[u8]) -> u8 {
    u8::from(larp_shader::emit::learned_takes(container)) | (u8::from(larp_shader::emit::amd_widen_takes(container)) << 1)
}

/// The output `manifest` names for `entry` of `program`, made with what it
/// has of its own now (`own`): none for a program translated under `options`
/// of its own, which no manifest was made with.
fn expected(
    manifest: Option<&Manifest>,
    program: Option<u64>,
    own: Own,
    entry: usize,
    options: Option<&Options>,
) -> Option<Digest> {
    if options.is_some() {
        return None;
    }
    manifest?.expected(program?, own, entry)
}

/// The translator part of a program's key: the output the manifest names
/// for the entry (`expected`), else the key by the sources
/// ([`translator_key`]).
fn translator_of(keys: &Keys, expected: Option<&Digest>, options: Option<&Options>) -> [u8; 32] {
    match expected {
        Some(output) => key::by_output(&keys.signature, output),
        None => translator_key(&keys.by_sources, options),
    }
}

/// The key by the sources, or for a program translated under options of its
/// own that key with the digest of those options: its entries are then those
/// options' alone.
fn translator_key(by_sources: &[u8; 32], options: Option<&Options>) -> [u8; 32] {
    let Some(options) = options else { return *by_sources };
    let mut hash = blake3::Hasher::new();
    hash.update(b"translator by sources, under a program's options\0");
    hash.update(by_sources);
    hash.update(options.digest().as_bytes());
    *hash.finalize().as_bytes()
}

/// The cache entry's converter: the key's head ([`KEYED`] bytes) and the
/// container in, the encoded translation out. `ran` tells a miss from a
/// hit.
struct Translate<F> {
    /// The converter's name: the translation or its quad mask variant.
    id: &'static str,
    translate: F,
    ran: AtomicBool,
    /// Another entry, and the output the manifest names: where that entry is
    /// that output, it is kept under this key too, not translated again.
    reuse: Option<(PathBuf, Digest)>,
}

impl<F> Translate<F> {
    fn reused(&self) -> Option<Vec<u8>> {
        let (path, output) = self.reuse.as_ref()?;
        std::fs::read(path).ok().filter(|bytes| key::output_digest(bytes) == *output)
    }
}

impl<F: Fn(&[u8]) -> Result<HostShader, String> + Send + Sync> Converter for Translate<F> {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> u32 {
        // Version 1 did not distinguish translations made for 32-lane hosts.
        2
    }
    fn convert(&self, input: &[u8]) -> anyhow::Result<Vec<u8>> {
        if let Some(bytes) = self.reused() {
            return Ok(bytes);
        }
        self.ran.store(true, Ordering::Relaxed);
        let shader = (self.translate)(&input[KEYED..]).map_err(anyhow::Error::msg)?;
        let _zone = larp_tracy::zone!("shader cache: encode");
        Ok(encode(&shader))
    }
}

/// The key's bytes before the container: the translator, the host wave mode,
/// the diagnostics mark, the rules and the program's own settings.
const KEYED: usize = 32 + 1 + 1 + 32 + 1;

/// The entry `id` of `container` keyed on `head` ([`KEYED`] bytes, made by
/// [`translation`]), from the cache when there is one, else translated by
/// `translate` and kept. The diagnostics mark: whether this build's
/// translation of the container is one a build without the diagnostics
/// feature does not make (`larp_shader::emit::differs_by_diagnostics`); only
/// those entries are kept apart, every other translation is the same in both
/// builds, which share them. With `expected`, the output the manifest names
/// for the entry, an entry that is not that output is never served
/// ([`unexpected`]), and one this build kept by the sources that is that
/// output is not translated again ([`Translate::reuse`]).
fn cached(
    cache: &Cache,
    id: &'static str,
    head: &[u8],
    expected: Option<&Expected>,
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    debug_assert_eq!(head.len(), KEYED);
    let input = [head, container].concat();
    let mut converter = Translate {
        id,
        translate,
        ran: AtomicBool::new(false),
        reuse: None,
    };
    converter.reuse = expected.map(|e| {
        let by_sources = CacheKey::new(&converter, &[&e.by_sources[..], container].concat());
        (cache.path_for(&by_sources), e.output)
    });
    let expected = expected.map(|e| e.output);
    for _ in 0..2 {
        let path = cache
            .get_or_convert(&converter, &input)
            .map_err(|e| format!("{e:#}"))?;
        let bytes = {
            let _zone = larp_tracy::zone!("shader cache: read");
            std::fs::read(&path).ok()
        };
        let Some((bytes, shader)) = bytes.as_deref().and_then(|b| Some((b, decode(b)?))) else {
            tracing::debug!(path = %path.display(), "shader cache: entry unreadable, translated again");
            let _ = std::fs::remove_file(&path);
            continue;
        };
        let ran = converter.ran.load(Ordering::Relaxed);
        if expected.is_some_and(|output| key::output_digest(bytes) != output) {
            unexpected(id, container, &path, ran);
            if !ran {
                continue;
            }
        }
        let (all, verified) = if ran { (&MISSES, &VERIFIED_MISSES) } else { (&HITS, &VERIFIED_HITS) };
        let count = all.fetch_add(1, Ordering::Relaxed) + 1;
        let checked = expected.map(|_| verified.fetch_add(1, Ordering::Relaxed) + 1);
        say_progress(ran, count);
        if !ran && checked.is_some_and(spot_check_due) {
            spot_check(id, container, bytes);
        }
        tracing::trace!(path = %path.display(), "shader cache: {}", if ran { "translated and cached" } else { "from the cache" });
        return Ok(shader);
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    (converter.translate)(container)
}

/// An entry that is not the output the manifest names for it: a warning, the
/// entry removed, and the stale mark ([`stale_mark`]). `ran`: it was
/// translated just now, so this process's translation is not what the
/// manifest tool made.
fn unexpected(id: &'static str, container: &[u8], path: &Path, ran: bool) {
    let program = blake3::hash(container).to_hex();
    tracing::warn!(
        program = &program[..16],
        entry = id,
        translated_now = ran,
        "shader cache: an entry is not the output the translation manifest names; the next starts of this build key \
         on the translator's sources"
    );
    let _ = std::fs::remove_file(path);
    mark_stale(&program[..16], id);
}

/// The lines in play.log that say how far the run's translations got: at the
/// 1st, 10th, 100th... translation, and at every 10,000th entry served.
/// `verified_misses`: those translated of the entries keyed on the output the
/// manifest names (none after a change the manifest tool found no output
/// changed by).
fn say_progress(ran: bool, count: u64) {
    let translated = ran && 10u64.pow(count.ilog10()) == count;
    let served = !ran && count.is_multiple_of(10_000);
    if !translated && !served {
        return;
    }
    let [hits, misses, verified_misses] = [&HITS, &MISSES, &VERIFIED_MISSES].map(|c| c.load(Ordering::Relaxed));
    if translated {
        tracing::info!(hits, misses, verified_misses, "shader cache: translated so far");
    } else {
        tracing::info!(hits, misses, verified_misses, "shader cache: served from the cache so far");
    }
}

const MAGIC: &[u8; 4] = b"VSH1";
const STAGES: [HwStage; 8] = [
    HwStage::Ls,
    HwStage::Hs,
    HwStage::Es,
    HwStage::Gs,
    HwStage::Vs,
    HwStage::Ps,
    HwStage::Ms,
    HwStage::Cs,
];

fn root_code(r: RootType) -> u32 {
    match r {
        RootType::Constants => 0,
        RootType::Descriptor => 1,
        RootType::Table => 2,
        RootType::ImmediateSampler => 3,
        RootType::ResourceHeap => 4,
        RootType::SamplerHeap => 5,
        RootType::Other(x) => 6 + x,
    }
}

fn root_type(code: u32) -> RootType {
    match code {
        0 => RootType::Constants,
        1 => RootType::Descriptor,
        2 => RootType::Table,
        3 => RootType::ImmediateSampler,
        4 => RootType::ResourceHeap,
        5 => RootType::SamplerHeap,
        x => RootType::Other(x - 6),
    }
}

/// Little-endian words and length-prefixed lists: what an entry holds, and
/// what the manifest tool (`shader_manifest`) digests.
pub(crate) fn encode(s: &HostShader) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let word = |out: &mut Vec<u8>, v: u32| out.extend(v.to_le_bytes());
    let stage = STAGES.iter().position(|&x| x == s.stage).unwrap_or(0) as u32;
    word(&mut out, stage);
    word(&mut out, s.dxil.len() as u32);
    out.extend(&s.dxil);
    word(&mut out, s.user_data.len() as u32);
    for u in &s.user_data {
        for v in [u.index, u32::from(u.slot), root_code(u.root), u.dword] {
            word(&mut out, v);
        }
    }
    word(&mut out, s.samplers.len() as u32);
    for sampler in &s.samplers {
        for &v in sampler {
            word(&mut out, v);
        }
    }
    word(&mut out, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [u, v, w] = t.address;
        let words = [
            t.filter,
            u,
            v,
            w,
            t.mip_lod_bias.to_bits(),
            t.max_anisotropy,
            t.comparison,
            t.border,
            t.min_lod.to_bits(),
            t.max_lod.to_bits(),
        ];
        for v in words {
            word(&mut out, v);
        }
    }
    for slots in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] {
        word(&mut out, slots.len() as u32);
        out.extend(slots);
    }
    word(&mut out, s.root_indexed_views.len() as u32);
    for view in &s.root_indexed_views {
        for value in [
            u32::from(view.table_slot),
            u32::from(view.constant_slot),
            view.constant_dword,
            view.byte_offset,
            u32::from(view.shift),
        ] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.half_views.len() as u32);
    for &(slot, dword) in &s.half_views {
        word(&mut out, u32::from(slot));
        word(&mut out, dword);
    }
    word(&mut out, s.half_accesses);
    for n in s.lds_meetings {
        word(&mut out, n);
    }
    word(&mut out, s.constant_reads.len() as u32);
    for &(slot, dword, end, computed) in &s.constant_reads {
        for value in [u32::from(slot), dword, end, computed] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.slot_views.len() as u32);
    for &(slot, entry) in &s.slot_views {
        word(&mut out, u32::from(slot));
        word(&mut out, entry);
    }
    out
}

fn decode(bytes: &[u8]) -> Option<HostShader> {
    struct Reader<'a>(&'a [u8]);
    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let (head, rest) = self.0.split_at_checked(n)?;
            self.0 = rest;
            Some(head)
        }
        fn word(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn list(&mut self) -> Option<Vec<u8>> {
            let n = self.word()? as usize;
            Some(self.take(n)?.to_vec())
        }
    }
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC {
        return None;
    }
    let stage = *STAGES.get(r.word()? as usize)?;
    let dxil = r.list()?;
    let n = r.word()? as usize;
    let mut user_data = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        user_data.push(UserData {
            index: r.word()?,
            slot: u8::try_from(r.word()?).ok()?,
            root: root_type(r.word()?),
            dword: r.word()?,
        });
    }
    let n = r.word()? as usize;
    let mut samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        samplers.push([r.word()?, r.word()?, r.word()?, r.word()?]);
    }
    let n = r.word()? as usize;
    let mut static_samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        static_samplers.push(StaticSampler {
            filter: r.word()?,
            address: [r.word()?, r.word()?, r.word()?],
            mip_lod_bias: f32::from_bits(r.word()?),
            max_anisotropy: r.word()?,
            comparison: r.word()?,
            border: r.word()?,
            min_lod: f32::from_bits(r.word()?),
            max_lod: f32::from_bits(r.word()?),
        });
    }
    let root_cbvs = r.list()?;
    let root_srvs = r.list()?;
    let root_uavs = r.list()?;
    let n = r.word()? as usize;
    let mut root_indexed_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        root_indexed_views.push(RootIndexedView {
            table_slot: u8::try_from(r.word()?).ok()?,
            constant_slot: u8::try_from(r.word()?).ok()?,
            constant_dword: r.word()?,
            byte_offset: r.word()?,
            shift: u8::try_from(r.word()?).ok().filter(|&s| s < 32)?,
        });
    }
    let n = r.word()? as usize;
    let mut half_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        half_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let half_accesses = r.word()?;
    let lds_meetings = [r.word()?, r.word()?];
    let n = r.word()? as usize;
    let mut constant_reads = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        constant_reads.push((u8::try_from(r.word()?).ok()?, r.word()?, r.word()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut slot_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        slot_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    r.0.is_empty().then_some(HostShader {
        stage,
        dxil,
        user_data,
        samplers,
        static_samplers,
        root_cbvs,
        root_srvs,
        root_uavs,
        root_indexed_views,
        half_views,
        half_accesses,
        lds_meetings,
        constant_reads,
        slot_views,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use super::*;
    use larp_shader::emit::key::Verified;

    const OPT: u64 = 0x39f0_e9ae_b156_a61c;
    const FMA: u64 = 0x3e28_ebd6_128b_d351;
    const UNLISTED: u64 = 0xa53a_7977_fe76_2268;

    fn listed() -> HashMap<u64, Options> {
        let base = Options::from_vars(|_| None, HostModel::default());
        let file = "39f0e9aeb156a61c LARP_SHADER_OPT=0\n3e28ebd6128bd351 LARP_FMA_FORM=fast\nc1eee35dbc50a9ef LARP_SHADER_OPT=0x0";
        let (listed, refused) = crate::program_options::parse(file, &base);
        assert!(refused.is_empty());
        listed
    }

    #[test]
    fn only_the_programs_the_file_lists_change_their_key() {
        let by_sources = [2; 32];
        let listed = listed();
        let key = |program: u64| translator_key(&by_sources, listed.get(&program));
        assert_eq!(key(UNLISTED), by_sources);
        assert_eq!(translator_key(&by_sources, None), by_sources);
        let [opt, fma, again] = [OPT, FMA, 0xc1ee_e35d_bc50_a9ef].map(key);
        assert!(opt != by_sources && fma != by_sources && opt != fma);
        assert_eq!(opt, again);
        assert_ne!(translator_key(&[3; 32], listed.get(&OPT)), opt);
    }

    fn keys_with(by_sources: [u8; 32], manifest: Option<Manifest>) -> Keys {
        Keys { by_sources, signature: "sig".into(), manifest }
    }

    const PLAIN: Own = Own { per_program: 0, rules: [0; 16] };

    /// Names `OPT` and `UNLISTED`, each with its translation's output and no
    /// quad mask variant's.
    fn manifest() -> Manifest {
        let verified = Verified { own: PLAIN, outputs: [Some([7; 16]), None] };
        Manifest {
            sources: larp_shader::SOURCES.into(),
            cache_source: CACHE_SOURCE.into(),
            diagnostics: Some(key::DIAGNOSTICS),
            signature: "sig".into(),
            programs: BTreeMap::from([(OPT, verified), (UNLISTED, verified)]),
        }
    }

    #[test]
    fn a_program_keys_on_the_output_the_manifest_names_else_on_the_sources() {
        let keys = keys_with([2; 32], Some(manifest()));
        let listed = listed();
        let translator = |program: u64, own: Own, entry: usize| {
            let options = listed.get(&program);
            let expected = expected(keys.manifest.as_ref(), Some(program), own, entry, options);
            translator_of(&keys, expected.as_ref(), options)
        };
        let by_output = key::by_output("sig", &[7; 16]);
        assert_eq!(translator(UNLISTED, PLAIN, 0), by_output);
        assert_eq!(translator(UNLISTED, PLAIN, 1), keys.by_sources, "an entry that did not translate");
        assert_eq!(translator(UNLISTED, Own { per_program: 2, ..PLAIN }, 0), keys.by_sources, "widened since");
        assert_eq!(translator(UNLISTED, Own::new(0, &[1; 32]), 0), keys.by_sources, "a rule by hash since");
        assert_eq!(translator(0x1234, PLAIN, 0), keys.by_sources, "not in the corpus");
        assert_eq!(translator(FMA, PLAIN, 0), translator_key(&keys.by_sources, listed.get(&FMA)), "LARP_PROGRAM_OPTIONS");
        assert_eq!(translator(OPT, PLAIN, 0), translator_key(&keys.by_sources, listed.get(&OPT)), "in the corpus, listed");
        let rebuilt = keys_with([5; 32], Some(manifest()));
        assert_eq!(translator_of(&rebuilt, Some(&[7; 16]), None), by_output, "a change to the sources keeps it");
        assert_ne!(translator_of(&keys, Some(&[8; 16]), None), by_output, "a change to the output does not");
        assert_eq!(expected(None, Some(UNLISTED), PLAIN, 0, None), None, "no manifest");
        assert_eq!(expected(keys.manifest.as_ref(), None, PLAIN, 0, None), None, "no container");
    }

    fn shader(dxil: &[u8]) -> HostShader {
        HostShader {
            stage: HwStage::Cs,
            dxil: dxil.to_vec(),
            user_data: Vec::new(),
            samplers: Vec::new(),
            static_samplers: Vec::new(),
            root_cbvs: Vec::new(),
            root_srvs: Vec::new(),
            root_uavs: Vec::new(),
            root_indexed_views: Vec::new(),
            half_views: Vec::new(),
            half_accesses: 0,
            lds_meetings: [0; 2],
            constant_reads: Vec::new(),
            slot_views: Vec::new(),
        }
    }

    /// An entry keyed on the output the manifest names is served only as that
    /// output: one this build kept by the sources is taken when it is that
    /// output, one that is not is never served.
    #[test]
    fn an_entry_keyed_on_its_output_is_served_only_as_that_output() {
        let dir = std::env::temp_dir().join(format!("larp-shader-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Cache::open(&dir).unwrap();
        let container = b"container";
        let made = AtomicU64::new(0);
        let serve = |head: &[u8], expected: Option<&Expected>, dxil: &'static [u8]| {
            let translate = |_: &[u8]| {
                made.fetch_add(1, Ordering::Relaxed);
                Ok(shader(dxil))
            };
            cached(&cache, ENTRIES[0], head, expected, container, translate).unwrap().dxil
        };
        let head = |translator: u8| [&[translator; 32][..], &[0; KEYED - 32]].concat();
        let output = |dxil: &[u8]| key::output_digest(&encode(&shader(dxil)));
        let expected = |dxil: &[u8], by_sources: u8| Expected { output: output(dxil), by_sources: head(by_sources) };

        assert_eq!(serve(&head(2), None, b"good"), b"good");
        assert_eq!(made.load(Ordering::Relaxed), 1);
        let good = expected(b"good", 2);
        assert_eq!(serve(&head(9), Some(&good), b"never"), b"good", "kept by the sources, that output");
        assert_eq!(serve(&head(9), Some(&good), b"never"), b"good");
        assert_eq!(made.load(Ordering::Relaxed), 1, "neither translated again");

        let third = expected(b"third", 2);
        assert_eq!(serve(&head(7), Some(&third), b"third"), b"third", "kept by the sources, another output");
        assert_eq!(made.load(Ordering::Relaxed), 2);

        let wrong = expected(b"other", 3);
        assert_eq!(serve(&head(8), Some(&wrong), b"good"), b"good", "this run's own translation");
        assert_eq!(made.load(Ordering::Relaxed), 3);
        let probe = Translate { id: ENTRIES[0], translate: |_: &[u8]| Ok(shader(b"")), ran: AtomicBool::new(false), reuse: None };
        let kept = cache.path_for(&CacheKey::new(&probe, &[&head(8)[..], container].concat()));
        assert!(!kept.exists(), "not kept under a key that names another output");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spot_checks_are_the_10th_hit_then_every_1000th_up_to_16() {
        let due: Vec<u64> = (1..40_000).filter(|&n| spot_check_due(n)).collect();
        assert_eq!(due.len() as u64, SPOT_CHECKS);
        assert_eq!(due[..3], [10, 1010, 2010]);
        assert_eq!(*due.last().unwrap(), 15_010);
    }
}
