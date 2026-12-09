//! `viper-census [--list] [--detail] <file or folder>...`: the census of
//! every shader container found in the files, at any offset (a dump of
//! `LARP_SHADER_SAVE`, an executable, an unpacked archive). Containers
//! inside packed archive records are not seen: unpack them first.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use larp_shader::Container;
use viper_census::census::{Corpus, report};

/// Files above this size are skipped (each is read whole).
const MAX_FILE: u64 = 2 << 30;

fn files(path: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(path) else {
        out.push(path.to_path_buf());
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for entry in entries {
        files(&entry, out);
    }
}

/// The containers in `data`: each `DXBC` whose header and part table hold.
fn containers(data: &[u8]) -> Vec<(usize, Container<'_>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = data[at..].windows(4).position(|w| w == b"DXBC") {
        at += found;
        match Container::parse(&data[at..]) {
            Ok(c) => {
                let size = c.size;
                out.push((at, c));
                at += size;
            }
            Err(_) => at += 4,
        }
    }
    out
}

fn main() -> ExitCode {
    let (mut list, mut detail, mut paths) = (false, false, Vec::new());
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--list" => list = true,
            "--detail" => detail = true,
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    if paths.is_empty() {
        eprintln!("usage: viper-census [--list] [--detail] <file or folder>...");
        return ExitCode::FAILURE;
    }
    let mut all = Vec::new();
    for path in &paths {
        files(path, &mut all);
    }
    let mut corpus = Corpus::default();
    let (mut found, mut with) = (0, 0);
    for path in &all {
        if std::fs::metadata(path).map_or(true, |m| m.len() > MAX_FILE) {
            eprintln!("skipped {}", path.display());
            continue;
        }
        let Ok(data) = std::fs::read(path) else {
            eprintln!("not read {}", path.display());
            continue;
        };
        let here = containers(&data);
        with += usize::from(!here.is_empty());
        for (at, c) in &here {
            found += 1;
            let r = report(c);
            if list || detail {
                println!("{}@{at:#x}: {}", path.display(), r.line());
            }
            if detail {
                for line in r.detail() {
                    println!("    {line}");
                }
            }
            corpus.add(&r);
        }
    }
    println!("{found} containers in {with} of {} files", all.len());
    if found == 0 {
        println!("(none found: shaders may sit in packed or encrypted archives)");
        return ExitCode::SUCCESS;
    }
    for line in corpus.summary() {
        println!("{line}");
    }
    ExitCode::SUCCESS
}
