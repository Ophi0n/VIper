//! `larp shader-manifest`: the shader cache's translation manifest for this
//! build and this PC (`larp_shader::emit::key`). It translates every program
//! of the corpus the game keeps (`pipeline::created`, `created-shaders.bin`)
//! as the game last did (`translation-host.txt`, which the game writes at its
//! first translation, `shader_cache::record_host`), and writes the digest of
//! each entry the cache keeps into the cache folder. The game's next start
//! with the same build and settings keys those entries on their output: a
//! change to the translator that leaves a program's output as it was keeps
//! its entry, and only the programs whose output changed are translated
//! again.
//!
//! It runs in a process of its own (`larp shader-manifest`), the game's
//! executable: it sets the game's switches and host model on itself before
//! it translates, since some are read once per process.

use std::collections::BTreeMap;
use std::path::Path;

use larp_shader::emit::key::{self, HostRecord, Manifest, Own, Verified};

/// What a run of the tool made, against the manifest it replaced.
#[derive(Debug, Default)]
pub struct Report {
    pub programs: usize,
    /// Entries that did not translate: the game keys them on the sources.
    pub failed: usize,
    /// Entries whose output is the one the replaced manifest named: the
    /// cache keeps them.
    pub same: usize,
    /// Entries whose output changed: the next start translates them again.
    pub changed: usize,
    /// Entries the replaced manifest did not name, or named for other
    /// settings or another program's own settings.
    pub new: usize,
    pub seconds: f64,
}

/// Writes the manifest of the shader cache's folder `dir`
/// (`<LARP_CACHE_DIR>\shaders`), translating on `jobs` threads (every
/// processor by default).
pub fn write(dir: &Path, jobs: Option<usize>) -> Result<Report, String> {
    let began = std::time::Instant::now();
    let record = read_record(dir)?;
    apply(&record, dir);
    let signature = crate::shader_cache::host_signature();
    if record.cache_source == crate::shader_cache::CACHE_SOURCE && record.signature != signature {
        return Err("this process does not translate with the settings the game recorded (translation-host.txt): \
                    start the game once with this build and this cache folder"
            .into());
    }
    let corpus = corpus(Path::new(&record.corpus))?;
    let (programs, failed) = translate_all(&corpus, jobs);
    let manifest = Manifest {
        sources: larp_shader::SOURCES.to_owned(),
        cache_source: crate::shader_cache::CACHE_SOURCE.to_owned(),
        diagnostics: Some(key::DIAGNOSTICS),
        signature,
        programs,
    };
    let previous = Manifest::parse(&std::fs::read_to_string(dir.join(key::FILE)).unwrap_or_default());
    let report = Report { failed, seconds: began.elapsed().as_secs_f64(), ..compare(&previous, &manifest) };
    write_atomically(&dir.join(key::FILE), &manifest.render())?;
    Ok(report)
}

fn read_record(dir: &Path) -> Result<HostRecord, String> {
    let path = dir.join(key::HOST_FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!("{}: {e}; start the game once with this cache folder, it records its settings there", path.display())
    })?;
    HostRecord::parse(&text).ok_or_else(|| format!("{} does not read: start the game once with this build", path.display()))
}

/// Sets on this process what the game told the translator: its switches
/// (every other one unset), its host model, and the learned list of the
/// cache folder `dir`, which the game reads there too.
fn apply(record: &HostRecord, dir: &Path) {
    let switches = record.switches.iter().filter(|(name, _)| larp_shader::SWITCHES.contains(&name.as_str()));
    // SAFETY: this command's own process, before any translation reads a
    // setting; no other thread reads the environment.
    unsafe {
        for name in larp_shader::SWITCHES {
            std::env::remove_var(name);
        }
        for (name, value) in switches {
            std::env::set_var(name, value);
        }
    }
    let h = &record.host;
    larp_shader::emit::set_host_amd(h.amd);
    larp_shader::emit::set_host_rdna2(h.rdna2);
    larp_shader::emit::set_host_rdna4(h.rdna4);
    larp_shader::emit::set_host_max_wave(h.max_wave);
    larp_shader::emit::set_view_heap_limit(h.view_heap_limit);
    larp_shader::emit::set_view_title_limit(h.view_title_limit);
    larp_shader::emit::half_convert::set_native(h.native_half);
    larp_shader::emit::half_convert::set_native_ops(h.native_half_ops);
    larp_shader::emit::half_convert::set_native_min_max(h.native_min_max);
    larp_shader::emit::set_learned_no_live_quads(crate::shader_cache::learned_programs(dir));
}

/// The corpus's containers, each once: `created-shaders.bin`'s tag, then
/// each container behind its length (`pipeline::created`); a container cut
/// short ends it.
fn corpus(path: &Path) -> Result<Vec<Vec<u8>>, String> {
    const TAG: &[u8; 8] = b"VICPSHD1";
    let bytes = std::fs::read(path).map_err(|e| format!("the corpus {}: {e}", path.display()))?;
    if !bytes.starts_with(TAG) {
        return Err(format!("{} is no created-shaders.bin", path.display()));
    }
    let mut at = TAG.len();
    let mut programs = BTreeMap::new();
    while let Some(len) = bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize) {
        let Some(container) = bytes.get(at + 4..at + 4 + len) else { break };
        programs.entry(*blake3::hash(container).as_bytes()).or_insert_with(|| container.to_vec());
        at += 4 + len;
    }
    Ok(programs.into_values().collect())
}

/// Every program's settings of its own and the output of each entry the
/// cache keeps of it (`shader_cache::ENTRIES`), by program, made on `jobs`
/// threads; and how many entries did not translate.
fn translate_all(corpus: &[Vec<u8>], jobs: Option<usize>) -> (BTreeMap<u64, Verified>, usize) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get())).max(1);
    let made = std::sync::Mutex::new((BTreeMap::new(), 0));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let (mut mine, mut failed) = (Vec::new(), 0);
                while let Some(container) = corpus.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let Some(program) = larp_shader::emit::program_hash(container) else { continue };
                    let (verified, not_made) = verified(container);
                    mine.push((program, verified));
                    failed += not_made;
                }
                let mut made = made.lock().unwrap_or_else(|e| e.into_inner());
                made.0.extend(mine);
                made.1 += failed;
            });
        }
    });
    made.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// What the program has of its own and its entries' outputs, the quad mask
/// variant's only for a pixel program, the only one the game asks it of
/// (`pipeline::Shader::quad_translated`); and how many did not translate.
fn verified(container: &[u8]) -> (Verified, usize) {
    let mut failed = 0;
    let mut output = |made: Result<larp_shader::emit::HostShader, larp_shader::ShaderError>| match made {
        Ok(shader) => Some(key::output_digest(&crate::shader_cache::encode(&shader))),
        Err(_) => {
            failed += 1;
            None
        }
    };
    let shader = output(larp_shader::emit::translate(container));
    let quad = if is_pixel(container) { output(larp_shader::emit::translate_quad_masked(container)) } else { None };
    let own = Own::new(crate::shader_cache::per_program(container), &larp_shader::emit::rules_for(container));
    (Verified { own, outputs: [shader, quad] }, failed)
}

/// Whether the program the translation takes of `container` is a pixel
/// program.
fn is_pixel(container: &[u8]) -> bool {
    use larp_shader::HwStage;
    let Ok(c) = larp_shader::Container::parse(container) else { return false };
    let Some(part) = c.part(larp_shader::FourCC::DXIL) else { return false };
    let Ok(programs) = larp_shader::native_programs(part.data) else { return false };
    let taken = programs.iter().find(|p| matches!(p.stage, HwStage::Vs | HwStage::Ps | HwStage::Cs | HwStage::Ms));
    taken.is_some_and(|p| p.stage == HwStage::Ps)
}

/// How `new` differs from `previous`, entry by entry: an entry is the same
/// only where both name it, for the same settings and what the program has
/// of its own the same.
fn compare(previous: &Manifest, new: &Manifest) -> Report {
    let mut report = Report { programs: new.programs.len(), ..Report::default() };
    let comparable = previous.signature == new.signature && previous.diagnostics == new.diagnostics;
    for (program, verified) in &new.programs {
        let before = previous.programs.get(program).filter(|b| comparable && b.own == verified.own);
        for (entry, output) in verified.outputs.iter().enumerate() {
            let Some(output) = output else { continue };
            match before.and_then(|b| b.outputs[entry]) {
                None => report.new += 1,
                Some(was) if was == *output => report.same += 1,
                Some(_) => report.changed += 1,
            }
        }
    }
    report
}

/// `text` written beside `path`, then put in its place: a game started
/// meanwhile reads the old manifest or the new one, never part of one.
fn write_atomically(path: &Path, text: &str) -> Result<(), String> {
    let partial = path.with_extension("txt.partial");
    std::fs::write(&partial, text)
        .and_then(|()| std::fs::rename(&partial, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(signature: &str, programs: &[(u64, u8, [Option<key::Digest>; 2])]) -> Manifest {
        let verified = |per_program, outputs| Verified { own: Own { per_program, rules: [0; 16] }, outputs };
        Manifest {
            signature: signature.into(),
            diagnostics: Some(false),
            programs: programs.iter().map(|&(p, per_program, outputs)| (p, verified(per_program, outputs))).collect(),
            ..Manifest::default()
        }
    }

    #[test]
    fn a_report_counts_each_entry_against_the_manifest_replaced() {
        let (a, b) = (Some([1; 16]), Some([2; 16]));
        let previous = manifest("sig", &[(1, 0, [a, None]), (2, 0, [a, a]), (3, 0, [a, a])]);
        let new = manifest("sig", &[(1, 0, [a, b]), (2, 0, [b, None]), (3, 2, [a, a]), (4, 0, [a, a])]);
        let r = compare(&previous, &new);
        assert_eq!((r.programs, r.same, r.changed, r.new), (4, 1, 1, 5));
        let r = compare(&manifest("other", &[(1, 0, [a, None])]), &new);
        assert_eq!((r.same, r.changed, r.new), (0, 0, 7));
    }

    #[test]
    fn the_corpus_holds_each_container_once_and_ends_at_one_cut_short() {
        let dir = std::env::temp_dir().join(format!("larp-shader-manifest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("created-shaders.bin");
        let mut bytes = b"VICPSHD1".to_vec();
        for container in [&b"one"[..], b"two", b"one"] {
            bytes.extend((container.len() as u32).to_le_bytes());
            bytes.extend(container);
        }
        bytes.extend(9u32.to_le_bytes());
        bytes.extend(b"cut");
        std::fs::write(&path, &bytes).unwrap();
        let mut read = corpus(&path).unwrap();
        read.sort();
        assert_eq!(read, [b"one".to_vec(), b"two".to_vec()]);
        std::fs::write(&path, b"VICPSOS1").unwrap();
        assert!(corpus(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
