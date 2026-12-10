//! The translator's sources as the shader cache keys on them: each file's
//! code as tokens, without its comments, its doc comments and its items
//! only a test build compiles, which no translation reads, and without the
//! files of the modules only a test build compiles ([`keyed_files`]), with
//! what else the translator is built from ([`translator`]). Used by the
//! build scripts of larp-shader (its sources, `LARP_SHADER_SOURCES`) and of
//! larp-gpu (`shader_cache.rs`, `LARP_SHADER_CACHE_SOURCE`), and by the
//! tests of larp-shader. A change to those parts alone keeps the
//! translations on disk; any other change to a token gives a new key.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use syn::punctuated::Punctuated;

/// The translator's files under `root`'s `src`, sorted in each folder,
/// folders where they sort: every `.rs` file but the data files of the
/// rules by hash (`src/emit/by_hash/`, `src/emit/sites/table.rs`), which
/// each program's key takes what applies to it of (`emit::rules_for`), and
/// but the files of modules declared only under a `cfg` that holds in test
/// builds alone ([`test_modules`]; LarpCity 4a6c3766's idea).
pub fn keyed_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    walk(root, Path::new("src"), &mut files)?;
    let tests = test_modules(root, &files);
    files.retain(|f| !tests.contains(f));
    Ok(files)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries = std::fs::read_dir(root.join(dir))?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort();
    for path in entries {
        let rel = path.strip_prefix(root).expect("under the root").to_path_buf();
        let name = rel.to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            if name != "src/emit/by_hash" {
                walk(root, &rel, out)?;
            }
        } else if name.ends_with(".rs") && name != "src/emit/sites/table.rs" {
            out.push(rel);
        }
    }
    Ok(())
}

/// The files of the outline modules `files` declare (at their top level)
/// under a `cfg` that holds in test builds alone ([`is_cfg_test`]), but
/// those some other declaration in `files` names too.
fn test_modules(root: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    let (mut tests, mut others) = (Vec::new(), Vec::new());
    for file in files {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        let Ok(parsed) = syn::parse_file(&text) else { continue };
        for item in &parsed.items {
            let syn::Item::Mod(m) = item else { continue };
            if m.content.is_some() {
                continue;
            }
            let Some(path) = module_file(root, file, m) else { continue };
            if m.attrs.iter().any(is_cfg_test) {
                tests.push(path);
            } else {
                others.push(path);
            }
        }
    }
    tests.retain(|t| !others.contains(t));
    tests
}

/// The file the outline module `m` declared in `file` is read from: its
/// `#[path]` beside `file`, else `name.rs` or `name/mod.rs` in `file`'s
/// module folder.
fn module_file(root: &Path, file: &Path, m: &syn::ItemMod) -> Option<PathBuf> {
    let dir = file.parent()?;
    if let Some(path) = m.attrs.iter().find_map(path_attribute) {
        return Some(dir.join(path));
    }
    let stem = file.file_stem()?.to_str()?;
    let folder = if matches!(stem, "mod" | "lib" | "main") { dir.to_path_buf() } else { dir.join(stem) };
    let name = m.ident.to_string();
    [folder.join(format!("{name}.rs")), folder.join(&name).join("mod.rs")]
        .into_iter()
        .find(|p| root.join(p).is_file())
}

fn path_attribute(attr: &syn::Attribute) -> Option<String> {
    let syn::Meta::NameValue(nv) = &attr.meta else { return None };
    let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(path), .. }) = &nv.value else { return None };
    nv.path.is_ident("path").then(|| path.value())
}

/// The canonical form of a Rust source file: its tokens, one a line,
/// without comments (no token), doc comments (`#[doc]` attributes) and
/// items, impl items and trait items under a `cfg` that holds in test
/// builds alone ([`is_cfg_test`]). Whitespace and layout do not show. `Err`
/// if the file does not parse.
pub fn canonical(text: &str) -> Result<String, String> {
    let mut file = syn::parse_file(text).map_err(|e| e.to_string())?;
    strip_items(&mut file.items);
    let mut out = String::new();
    write_tokens(&mut out, quote::ToTokens::to_token_stream(&file));
    Ok(out)
}

/// The digest of `files` (paths under `root`, in this order): each path
/// with `/` and its canonical form ([`canonical`]); a file that does not
/// parse goes in as its text, as a change to any byte of it would.
pub fn digest(root: &Path, files: &[std::path::PathBuf]) -> std::io::Result<String> {
    let mut hash = blake3::Hasher::new();
    for file in files {
        let text = std::fs::read_to_string(root.join(file))?;
        let name = file.to_string_lossy().replace('\\', "/");
        let body = canonical(&text).unwrap_or_else(|_| format!("unparsed\n{text}"));
        for part in [name.as_bytes(), body.as_bytes()] {
            hash.update(&(part.len() as u64).to_le_bytes());
            hash.update(part);
        }
    }
    Ok(hash.finalize().to_hex().to_string())
}

/// The translator's identity: each part (a name and its text) behind its
/// length, as BLAKE3 hex. The build script's parts are the digest of the
/// sources ([`digest`]), the package's and the workspace's manifests
/// ([`manifest_lines`]), what `Cargo.lock` holds of the packages the
/// translator is built from ([`locked`]) and the compiler's version.
pub fn translator(parts: &[(&str, &str)]) -> String {
    let mut hash = blake3::Hasher::new();
    for (name, text) in parts {
        for part in [name.as_bytes(), text.as_bytes()] {
            hash.update(&(part.len() as u64).to_le_bytes());
            hash.update(part);
        }
    }
    hash.finalize().to_hex().to_string()
}

/// A TOML manifest's lines, each trimmed, without blank lines and `#`
/// comment lines.
pub fn manifest_lines(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// The `Cargo.lock` entries of the package `root` and of every package it
/// depends on, by name (every version of a name locked twice), dev and
/// build dependencies included (Darner's `locked`).
pub fn locked(lock: &str, root: &str) -> String {
    let lock = lock.replace('\r', "");
    let mut packages: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    let mut deps: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for block in lock.split("[[package]]").skip(1) {
        let block = block.split("\n[").next().unwrap_or(block).trim();
        let Some(name) = block.lines().find_map(|l| l.strip_prefix("name = ")) else { continue };
        let name = name.trim_matches('"');
        packages.entry(name).or_default().push(block);
        let listed = block.split_once("dependencies = [").map_or("", |(_, rest)| rest.split(']').next().unwrap_or(""));
        let named = listed.split(',').filter_map(|d| d.trim().trim_matches('"').split(' ').next());
        deps.entry(name).or_default().extend(named.filter(|d| !d.is_empty()));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec![root];
    while let Some(name) = todo.pop() {
        if seen.insert(name) {
            todo.extend(deps.get(name).into_iter().flatten().copied());
        }
    }
    seen.iter().filter_map(|name| packages.get(name)).flatten().map(|block| format!("{block}\n")).collect()
}

/// Whether an attribute is a `cfg` whose condition holds in test builds
/// alone ([`implies_test`]). Any other condition (`not(test)`,
/// `any(test, ..)`, a `cfg_attr`) keeps its item: kept, a test-only item
/// costs a new key at most, while one dropped that is not test-only could
/// keep a translation its change made wrong.
fn is_cfg_test(attr: &syn::Attribute) -> bool {
    attr.path().is_ident("cfg") && attr.parse_args::<syn::Meta>().is_ok_and(|m| implies_test(&m))
}

/// `test`, `all(..)` with such a condition among its own, `any(..)` of
/// such conditions alone.
fn implies_test(condition: &syn::Meta) -> bool {
    let list = match condition {
        syn::Meta::Path(path) => return path.is_ident("test"),
        syn::Meta::NameValue(_) => return false,
        syn::Meta::List(list) => list,
    };
    let Ok(nested) = list.parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated) else {
        return false;
    };
    if list.path.is_ident("all") {
        return nested.iter().any(implies_test);
    }
    list.path.is_ident("any") && !nested.is_empty() && nested.iter().all(implies_test)
}

fn item_attrs(item: &syn::Item) -> &[syn::Attribute] {
    use syn::Item::*;
    match item {
        Const(i) => &i.attrs,
        Enum(i) => &i.attrs,
        ExternCrate(i) => &i.attrs,
        Fn(i) => &i.attrs,
        ForeignMod(i) => &i.attrs,
        Impl(i) => &i.attrs,
        Macro(i) => &i.attrs,
        Mod(i) => &i.attrs,
        Static(i) => &i.attrs,
        Struct(i) => &i.attrs,
        Trait(i) => &i.attrs,
        TraitAlias(i) => &i.attrs,
        Type(i) => &i.attrs,
        Union(i) => &i.attrs,
        Use(i) => &i.attrs,
        _ => &[],
    }
}

fn impl_item_attrs(item: &syn::ImplItem) -> &[syn::Attribute] {
    match item {
        syn::ImplItem::Const(i) => &i.attrs,
        syn::ImplItem::Fn(i) => &i.attrs,
        syn::ImplItem::Type(i) => &i.attrs,
        syn::ImplItem::Macro(i) => &i.attrs,
        _ => &[],
    }
}

fn trait_item_attrs(item: &syn::TraitItem) -> &[syn::Attribute] {
    match item {
        syn::TraitItem::Const(i) => &i.attrs,
        syn::TraitItem::Fn(i) => &i.attrs,
        syn::TraitItem::Type(i) => &i.attrs,
        syn::TraitItem::Macro(i) => &i.attrs,
        _ => &[],
    }
}

/// Drops the items under `#[cfg(test)]`, in modules, impls and traits too.
fn strip_items(items: &mut Vec<syn::Item>) {
    items.retain(|item| !item_attrs(item).iter().any(is_cfg_test));
    for item in items.iter_mut() {
        match item {
            syn::Item::Mod(m) => {
                if let Some((_, inner)) = &mut m.content {
                    strip_items(inner);
                }
            }
            syn::Item::Impl(i) => i.items.retain(|item| !impl_item_attrs(item).iter().any(is_cfg_test)),
            syn::Item::Trait(t) => t.items.retain(|item| !trait_item_attrs(item).iter().any(is_cfg_test)),
            _ => {}
        }
    }
}

/// The tokens one a line, groups as their brackets around their tokens,
/// without doc attributes ([`doc_attribute_len`]). Written token by token,
/// not by `TokenStream`'s own printing, whose spacing may change with
/// proc-macro2's version.
fn write_tokens(out: &mut String, tokens: TokenStream) {
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    let mut at = 0;
    while at < trees.len() {
        if let Some(len) = doc_attribute_len(&trees[at..]) {
            at += len;
            continue;
        }
        match &trees[at] {
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::None => ("<none>", "</none>"),
                };
                let _ = writeln!(out, "{open}");
                write_tokens(out, group.stream());
                let _ = writeln!(out, "{close}");
            }
            TokenTree::Ident(ident) => {
                let _ = writeln!(out, "i {ident}");
            }
            TokenTree::Punct(punct) => {
                let joint = if punct.spacing() == Spacing::Joint { " joint" } else { "" };
                let _ = writeln!(out, "p {}{joint}", punct.as_char());
            }
            TokenTree::Literal(literal) => {
                let _ = writeln!(out, "l {literal}");
            }
        }
        at += 1;
    }
}

/// The length of a doc attribute (`#[doc ..]` or `#![doc ..]`, what `///`
/// and `//!` comments are) at the start of `trees`, if one is there.
fn doc_attribute_len(trees: &[TokenTree]) -> Option<usize> {
    match trees.first()? {
        TokenTree::Punct(p) if p.as_char() == '#' => {}
        _ => return None,
    }
    let at = match trees.get(1)? {
        TokenTree::Punct(p) if p.as_char() == '!' => 2,
        _ => 1,
    };
    let TokenTree::Group(group) = trees.get(at)? else { return None };
    if group.delimiter() != Delimiter::Bracket {
        return None;
    }
    match group.stream().into_iter().next() {
        Some(TokenTree::Ident(ident)) if ident == "doc" => Some(at + 1),
        _ => None,
    }
}
