//! A package on disk: `manifest.json` and `blobs/<BLAKE3 in hex>`. The writer refuses a
//! folder inside a git work tree (captures of the title never enter a repository); the
//! reader refuses an unknown field, a manifest that does not check, and a blob whose
//! bytes are not its name's or not as long as what it fills.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::manifest::{Manifest, Resource};

type Result<T = ()> = std::result::Result<T, String>;

pub const MANIFEST: &str = "manifest.json";
pub const BLOBS: &str = "blobs";

fn io(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

pub fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// The git work tree `dir` lies in, if any: the first of it and its ancestors with a
/// `.git` (a folder, or a file in a worktree).
pub fn work_tree(dir: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(dir).ok()?;
    absolute
        .ancestors()
        .find(|a| a.join(".git").exists())
        .map(Path::to_path_buf)
}

pub struct Writer {
    dir: PathBuf,
    written: HashSet<String>,
}

impl Writer {
    /// A new package at `dir`, which must not hold one already nor lie in a git work tree.
    pub fn create(dir: &Path) -> Result<Writer> {
        if let Some(tree) = work_tree(dir) {
            return Err(format!(
                "{} lies in the git work tree {}: packages are written outside any repository",
                dir.display(),
                tree.display()
            ));
        }
        if dir.join(MANIFEST).exists() {
            return Err(format!("{} holds a package already", dir.display()));
        }
        let blobs = dir.join(BLOBS);
        std::fs::create_dir_all(&blobs).map_err(io(&blobs))?;
        Ok(Writer {
            dir: dir.to_path_buf(),
            written: HashSet::new(),
        })
    }

    /// Stores `bytes` once and names them.
    pub fn blob(&mut self, bytes: &[u8]) -> Result<String> {
        let name = hash(bytes);
        if self.written.contains(&name) {
            return Ok(name);
        }
        let path = self.dir.join(BLOBS).join(&name);
        std::fs::write(&path, bytes).map_err(io(&path))?;
        self.written.insert(name.clone());
        Ok(name)
    }

    /// Checks `m` and that it names only blobs written here, then writes it.
    pub fn finish(self, m: &Manifest) -> Result<PathBuf> {
        crate::check::manifest(m)?;
        if let Some(missing) = named(m).into_iter().find(|b| !self.written.contains(*b)) {
            return Err(format!(
                "the manifest names blob {missing}, which was not written"
            ));
        }
        let path = self.dir.join(MANIFEST);
        let text = serde_json::to_string_pretty(m).map_err(|e| e.to_string())?;
        std::fs::write(&path, text + "\n").map_err(io(&path))?;
        Ok(self.dir)
    }
}

/// The blobs of `m`'s programs: its own DXIL and console program, and a draw's partner's.
fn programs(m: &Manifest) -> Vec<&str> {
    let mut all: Vec<&str> = vec![&m.translation.dxil];
    all.extend(m.translation.console.as_deref());
    all.extend(m.draw.iter().flat_map(|d| d.blobs()));
    all
}

/// Every blob `m` names.
fn named(m: &Manifest) -> Vec<&str> {
    let mut all = programs(m);
    all.extend(m.resources.iter().flat_map(Resource::blobs));
    all
}

/// The blobs `m` names with the length each must have (none: any).
fn lengths(m: &Manifest) -> Vec<(&str, Option<u64>)> {
    let mut all: Vec<(&str, Option<u64>)> = programs(m).into_iter().map(|b| (b, None)).collect();
    for r in &m.resources {
        match r {
            Resource::Buffer { ranges, .. } => {
                all.extend(
                    ranges
                        .iter()
                        .filter_map(|s| Some((s.blob.as_deref()?, Some(s.bytes)))),
                );
            }
            Resource::Texture { subresources, .. } => {
                all.extend(
                    subresources
                        .iter()
                        .filter_map(|s| Some((s.blob.as_deref()?, Some(s.bytes())))),
                );
            }
        }
    }
    all
}

pub struct Package {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

impl Package {
    /// Reads, checks and verifies the package at `dir`, every blob included.
    pub fn open(dir: &Path) -> Result<Package> {
        let path = dir.join(MANIFEST);
        let text = std::fs::read_to_string(&path).map_err(io(&path))?;
        let manifest = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let package = Package {
            dir: dir.to_path_buf(),
            manifest,
        };
        for (name, length) in lengths(&package.manifest) {
            let bytes = package.blob(name)?;
            if let Some(length) = length
                && bytes.len() as u64 != length
            {
                return Err(format!(
                    "blob {name}: {} bytes where {length} are filled from it",
                    bytes.len()
                ));
            }
        }
        Ok(package)
    }

    /// The bytes of blob `name`, whose hash they must be.
    pub fn blob(&self, name: &str) -> Result<Vec<u8>> {
        let path = self.dir.join(BLOBS).join(name);
        let bytes = std::fs::read(&path).map_err(io(&path))?;
        if hash(&bytes) != name {
            return Err(format!(
                "blob {name}: its bytes hash otherwise, the package is damaged"
            ));
        }
        Ok(bytes)
    }

    /// The bytes of a blob or, without one, `len` zeros.
    pub fn bytes_or_zeros(&self, blob: Option<&str>, len: u64) -> Result<Vec<u8>> {
        blob.map_or_else(|| Ok(vec![0; len as usize]), |b| self.blob(b))
    }
}

/// A manifest from its text: unknown fields and schemas refused, then checked.
pub fn parse(text: &str) -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_str(text).map_err(|e| e.to_string())?;
    crate::check::manifest(&manifest)?;
    Ok(manifest)
}
