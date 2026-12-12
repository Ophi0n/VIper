//! `LARP_PROGRAM_OPTIONS=<file>`: translator options for single programs, so that a variant
//! chosen for one program runs in the game with every other program translated as before.
//!
//! A line each: the program's hash (16 hex digits) and the changes to this process's options
//! (`larp_shader::emit::Options::changed`: `NAME=VALUE` pairs by commas, `NAME=` to unset one,
//! `as-captured` for none). Blank lines and what follows a `#` are left out. A line that does
//! not read, names a program listed above it or changes a setting of the process
//! (host settings or the loop report) is said with its number and left out.
//!
//! The file is read at the first translation, when the host model and the view heap's limits
//! are set: a listed program's options are this process's then, changed by its line. Each
//! program is translated under them ([`under`]); the shader cache keys its entries on them
//! (`translator_key`).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use larp_shader::emit::Options;

/// A listed program's options, the settings where they differ from the process's, and
/// whether its first translation was said.
struct Listed {
    options: Options,
    changes: String,
    said: AtomicBool,
}

/// The options the program of `container` is translated under, when the file lists it.
pub fn of(container: &[u8]) -> Option<&'static Options> {
    let listed = listed();
    if listed.is_empty() {
        return None;
    }
    let hash = larp_shader::emit::program_hash(container)?;
    let program = listed.get(&hash)?;
    if !program.said.swap(true, Ordering::Relaxed) {
        tracing::info!(
            program = %format!("{hash:016x}"),
            changes = %program.changes,
            digest = %program.options.digest(),
            "LARP_PROGRAM_OPTIONS: this program is translated under options of its own"
        );
    }
    Some(&program.options)
}

/// `f`, under the options of the program of `container` when the file lists it.
pub fn translating<R>(container: &[u8], f: impl FnOnce() -> R) -> R {
    under(of(container), f)
}

/// `f`, under `options` when there are some.
pub(crate) fn under<R>(options: Option<&Options>, f: impl FnOnce() -> R) -> R {
    match options {
        Some(options) => larp_shader::emit::with_options(options, f),
        None => f(),
    }
}

/// A distinct entry for this translator under a program's effective settings.
pub(crate) fn translator_key(build: &[u8; 32], options: &Options) -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(b"viper/program-options/v1");
    hash.update(build);
    hash.update(options.digest().as_bytes());
    *hash.finalize().as_bytes()
}

/// A warm manifest must also change when a file is edited in place.
pub(crate) fn hash_listed(hash: &mut blake3::Hasher) {
    for (program, entry) in listed() {
        hash.update(&program.to_le_bytes());
        hash.update(entry.options.digest().as_bytes());
    }
}

fn listed() -> &'static BTreeMap<u64, Listed> {
    static LISTED: OnceLock<BTreeMap<u64, Listed>> = OnceLock::new();
    LISTED.get_or_init(|| match std::env::var_os("LARP_PROGRAM_OPTIONS") {
        Some(path) => read(Path::new(&path)),
        None => BTreeMap::new(),
    })
}

fn read(path: &Path) -> BTreeMap<u64, Listed> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            tracing::warn!(file = %path.display(), error = %e, "LARP_PROGRAM_OPTIONS: the file does not read, no program has options of its own");
            return BTreeMap::new();
        }
    };
    let base = Options::from_env();
    let (programs, refused) = parse(&text, &base);
    for why in refused {
        tracing::warn!(file = %path.display(), "LARP_PROGRAM_OPTIONS: {why}");
    }
    tracing::info!(file = %path.display(), programs = programs.len(), "LARP_PROGRAM_OPTIONS: programs with options of their own");
    programs
        .into_iter()
        .map(|(hash, options)| {
            let changes = options.changes_from(&base);
            (hash, Listed { options, changes, said: AtomicBool::new(false) })
        })
        .collect()
}

/// The programs `text` lists, each with `base` changed by its line, and why each line left out
/// was.
pub(crate) fn parse(text: &str, base: &Options) -> (BTreeMap<u64, Options>, Vec<String>) {
    let mut programs = BTreeMap::new();
    let mut refused = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split_once('#').map_or(line, |(kept, _)| kept).trim();
        if line.is_empty() {
            continue;
        }
        match program_line(line, base) {
            Ok((hash, _)) if programs.contains_key(&hash) => {
                refused.push(format!("line {}: {hash:016x} is listed above; the line is left out", n + 1));
            }
            Ok((hash, options)) => {
                programs.insert(hash, options);
            }
            Err(why) => refused.push(format!("line {}: {why}; the line is left out", n + 1)),
        }
    }
    (programs, refused)
}

/// The program `line` names, and `base` changed by the line.
fn program_line(line: &str, base: &Options) -> Result<(u64, Options), String> {
    let (hash, changes) = line
        .split_once(char::is_whitespace)
        .ok_or("no changes after the program's hash")?;
    let hash = program(hash)?;
    let options = base.changed(changes.trim())?;
    let process = options
        .settings()
        .into_iter()
        .zip(base.settings())
        .find(|(mine, theirs)| mine != theirs && (mine.0.starts_with("host.") || mine.0 == "LARP_LOOP_REPORT"));
    if let Some(((name, _), _)) = process {
        return Err(format!("`{name}` is the process's (the host binds by it), not a program's"));
    }
    Ok((hash, options))
}

/// A program's hash: 16 hex digits.
fn program(hash: &str) -> Result<u64, String> {
    let no = || format!("`{hash}` is no program hash (16 hex digits)");
    if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(no());
    }
    u64::from_str_radix(hash, 16).map_err(|_| no())
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_shader::emit::HostModel;

    fn base() -> Options {
        let host = HostModel { amd: true, rdna2: true, max_wave: 64, view_heap_limit: 999_999, view_title_limit: 606_782, ..HostModel::default() };
        Options::from_vars(|_| None, host)
    }

    #[test]
    fn a_file_lists_programs_with_their_changes() {
        let base = base();
        let text = "\
# a comment
39f0e9aeb156a61c LARP_SHADER_OPT=0, LARP_LOOP_EXIT=0

3E28EBD6128BD351\tas-captured   # the control
";
        let (programs, refused) = parse(text, &base);
        assert_eq!(refused, Vec::<String>::new());
        assert_eq!(programs.len(), 2);
        let changed = &programs[&0x39f0_e9ae_b156_a61c];
        assert_eq!(changed.changes_from(&base), "LARP_LOOP_EXIT=0 LARP_SHADER_OPT=0");
        assert_eq!(changed.digest(), base.changed("LARP_SHADER_OPT=0, LARP_LOOP_EXIT=0").unwrap().digest());
        assert_ne!(translator_key(&[1; 32], changed), translator_key(&[1; 32], &base));
        assert_ne!(translator_key(&[1; 32], changed), translator_key(&[2; 32], changed));
        assert_eq!(programs[&0x3e28_ebd6_128b_d351].digest(), base.digest());
    }

    #[test]
    fn a_line_that_does_not_read_is_said_with_its_number_and_left_out() {
        let text = "\
39f0e9aeb156a61c LARP_SHADER_OPT=0
39f0e9aeb156a61c
0x39f0e9aeb156a6 LARP_SHADER_OPT=0
39f0e9aeb156a61 LARP_SHADER_OPT=0
+39f0e9aeb156a61 LARP_SHADER_OPT=0
3e28ebd6128bd351 LARP_SHADER_OPT
3e28ebd6128bd351 LARP_NO_SUCH=1
3e28ebd6128bd351 =1
3e28ebd6128bd351 host.view_title_limit=4000
3e28ebd6128bd351 LARP_SHADER_OPT=0, host.view_heap_limit=4096
39f0e9aeb156a61c LARP_LOOP_EXIT=0
";
        let (programs, refused) = parse(text, &base());
        assert_eq!(programs.keys().collect::<Vec<_>>(), [&0x39f0_e9ae_b156_a61c]);
        assert_eq!(programs[&0x39f0_e9ae_b156_a61c].changes_from(&base()), "LARP_SHADER_OPT=0");
        let lines: Vec<&str> = refused.iter().map(|why| why.split(':').next().unwrap()).collect();
        assert_eq!(lines, ["line 2", "line 3", "line 4", "line 5", "line 6", "line 7", "line 8", "line 9", "line 10", "line 11"]);
        assert!(refused[0].contains("no changes"));
        assert!(refused[1..4].iter().all(|why| why.contains("no program hash")));
        assert!(refused[4].contains("NAME=VALUE"));
        assert!(refused[5].contains("`LARP_NO_SUCH` is no setting"));
        assert!(refused[6].contains("no setting"));
        assert!(refused[7].contains("`host.view_title_limit` is the process's"));
        assert!(refused[8].contains("`host.view_heap_limit` is the process's"));
        assert!(refused[9].contains("listed above"));
        assert!(refused.iter().all(|why| why.ends_with("the line is left out")));
    }

    #[test]
    fn a_setting_of_the_process_at_its_own_value_is_no_change() {
        let (programs, refused) = parse("39f0e9aeb156a61c host.view_title_limit=606782, LARP_SHADER_OPT=0", &base());
        assert!(refused.is_empty());
        assert_eq!(programs.len(), 1);
    }
}
