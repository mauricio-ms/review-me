//! Rust external dependency go-to-definition (`Cargo.lock`, `Cargo.toml`,
//! `$CARGO_HOME/registry/src`, `$CARGO_HOME/git/checkouts`, and Rust sysroot stdlib).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use git2::Repository;
use tree_sitter::{Node, Parser};

use crate::deps::{self, DepEnv};
use crate::error::AppResult;
use crate::revision::{self, ExternalRoot, ProjectSource, RepoRevision};
use crate::xref::{line_text, row_start, utf16_to_byte, SymbolKind, SymbolRef, XrefKind, XrefResult};

const MAX_REEXPORT_DEPTH: usize = 16;

const STDLIB_CRATES: &[&str] = &["std", "core", "alloc", "proc_macro", "test"];

#[derive(Debug, Clone, Default)]
pub struct CargoManifestInfo {
    /// Rust crate ident (`serde_json` or renamed alias) -> Cargo package name (`serde-json`).
    pub crate_to_pkg: HashMap<String, String>,
    /// Package name -> exact version from `Cargo.lock`.
    pub lock_versions: HashMap<String, String>,
    /// Package name -> version spec from `Cargo.toml`.
    pub toml_versions: HashMap<String, String>,
}

/// Read `Cargo.lock` and `Cargo.toml` nearest to `from_rel` (checking parent folders
/// up to repo root — important for nested crates like `src-tauri/Cargo.toml`).
pub fn load_cargo_info(
    repo: &Repository,
    origin: &RepoRevision,
    repo_root: &Path,
    from_rel: &str,
) -> CargoManifestInfo {
    let src = origin.clone().into_project_source();
    let mut info = CargoManifestInfo::default();

    // Collect candidate directories from `from_rel`'s parent up to `""` (repo root).
    let mut dirs = Vec::new();
    let mut cur = Path::new(from_rel).parent();
    while let Some(d) = cur {
        dirs.push(d.to_string_lossy().replace('\\', "/"));
        cur = d.parent();
    }
    if !dirs.iter().any(|d| d.is_empty()) {
        dirs.push(String::new());
    }

    for dir in &dirs {
        let lock_rel = if dir.is_empty() {
            "Cargo.lock".to_string()
        } else {
            format!("{dir}/Cargo.lock")
        };
        if let Ok(text) = revision::read_file(repo, &src, repo_root, &lock_rel) {
            parse_cargo_lock(&text, &mut info);
        }
        let toml_rel = if dir.is_empty() {
            "Cargo.toml".to_string()
        } else {
            format!("{dir}/Cargo.toml")
        };
        if let Ok(text) = revision::read_file(repo, &src, repo_root, &toml_rel) {
            parse_cargo_toml(&text, &mut info);
        }
    }

    info
}

fn parse_cargo_lock(text: &str, info: &mut CargoManifestInfo) {
    let mut cur_name: Option<String> = None;
    let mut cur_ver: Option<String> = None;
    let flush = |name: &mut Option<String>, ver: &mut Option<String>, info: &mut CargoManifestInfo| {
        if let (Some(n), Some(v)) = (name.take(), ver.take()) {
            let ident = n.replace('-', "_");
            info.crate_to_pkg.entry(ident).or_insert_with(|| n.clone());
            info.lock_versions.entry(n).or_insert(v);
        } else {
            *name = None;
            *ver = None;
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line == "[[package]]" {
            flush(&mut cur_name, &mut cur_ver, info);
            continue;
        }
        if let Some(rest) = line.strip_prefix("name = ") {
            cur_name = Some(rest.trim_matches('"').to_string());
        } else if let Some(rest) = line.strip_prefix("version = ") {
            cur_ver = Some(rest.trim_matches('"').to_string());
        }
    }
    flush(&mut cur_name, &mut cur_ver, info);
}

fn parse_cargo_toml(text: &str, info: &mut CargoManifestInfo) {
    let mut in_deps = false;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let sec = &line[1..line.len() - 1].trim();
            in_deps = sec.ends_with("dependencies");
            continue;
        }
        if !in_deps {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        let dep_key = lhs.trim().trim_matches('"').trim_matches('\'');
        let rhs = rhs.trim();
        if dep_key.is_empty() {
            continue;
        }
        let mut pkg_name = dep_key.to_string();
        let mut ver: Option<String> = None;
        if let Some(s) = rhs.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
            ver = Some(s.to_string());
        } else if rhs.starts_with('{') {
            if let Some(p) = extract_inline_toml_str(rhs, "package") {
                pkg_name = p;
            }
            ver = extract_inline_toml_str(rhs, "version");
        }
        let ident = dep_key.replace('-', "_");
        info.crate_to_pkg.insert(ident, pkg_name.clone());
        if let Some(v) = ver {
            info.toml_versions.entry(pkg_name).or_insert(v);
        }
    }
}

fn extract_inline_toml_str(table: &str, key: &str) -> Option<String> {
    let needle = format!("{key}");
    for part in table.trim_matches(|c| c == '{' || c == '}').split(',') {
        let (k, v) = part.split_once('=')?;
        if k.trim() == needle {
            let val = v.trim();
            if let Some(s) = val.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
                return Some(s.to_string());
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
struct CrateRootHit {
    dir: PathBuf,
    pkg_name: String,
    actual_ver: Option<String>,
    expected_ver: Option<String>,
    is_stdlib: bool,
    is_fallback: bool,
}

fn locate_crate_root(
    crate_ident: &str,
    info: &CargoManifestInfo,
    is_commit: bool,
    env: &DepEnv,
) -> Option<CrateRootHit> {
    if STDLIB_CRATES.contains(&crate_ident) {
        if let Some(sys) = &env.rust_sysroot {
            let dir = sys
                .join("lib/rustlib/src/rust/library")
                .join(crate_ident);
            if dir.is_dir() {
                return Some(CrateRootHit {
                    dir: dir.canonicalize().unwrap_or(dir),
                    pkg_name: crate_ident.to_string(),
                    actual_ver: None,
                    expected_ver: None,
                    is_stdlib: true,
                    is_fallback: false,
                });
            }
        }
        return None;
    }

    let pkg_name = info
        .crate_to_pkg
        .get(crate_ident)
        .cloned()
        .unwrap_or_else(|| crate_ident.replace('_', "-"));
    let expected = info
        .lock_versions
        .get(&pkg_name)
        .or_else(|| info.lock_versions.get(crate_ident))
        .or_else(|| info.toml_versions.get(&pkg_name))
        .cloned();

    let cargo_home = env.cargo_home.as_ref()?;
    let registry_src = cargo_home.join("registry/src");
    let mut index_dirs = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&registry_src) {
        for e in entries.flatten() {
            if e.path().is_dir() {
                index_dirs.push(e.path());
            }
        }
    }

    let candidate_pkg_names = if pkg_name == crate_ident {
        vec![pkg_name.clone()]
    } else {
        vec![pkg_name.clone(), crate_ident.to_string()]
    };

    // 1. Exact version match from `Cargo.lock` / `Cargo.toml`.
    if let Some(ref want_ver) = expected {
        let clean_ver = want_ver.trim_start_matches(['^', '~', '=']);
        for idx_dir in &index_dirs {
            for pname in &candidate_pkg_names {
                let exact = idx_dir.join(format!("{pname}-{clean_ver}"));
                if exact.is_dir() {
                    return Some(CrateRootHit {
                        dir: exact.canonicalize().unwrap_or(exact),
                        pkg_name: pname.clone(),
                        actual_ver: Some(clean_ver.to_string()),
                        expected_ver: expected.clone(),
                        is_stdlib: false,
                        is_fallback: false,
                    });
                }
            }
        }
    }

    // 2. Fallback: newest locally cached version of the crate.
    let mut cached: Vec<(String, String, PathBuf)> = Vec::new();
    for idx_dir in &index_dirs {
        if let Ok(entries) = std::fs::read_dir(idx_dir) {
            for e in entries.flatten() {
                let path = e.path();
                if !path.is_dir() {
                    continue;
                }
                let fname = e.file_name().to_string_lossy().into_owned();
                for pname in &candidate_pkg_names {
                    let prefix = format!("{pname}-");
                    if let Some(ver) = fname.strip_prefix(&prefix) {
                        if ver.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                            cached.push((ver.to_string(), pname.clone(), path.clone()));
                        }
                    }
                }
            }
        }
    }
    cached.sort_by(|a, b| b.0.cmp(&a.0));
    if let Some((actual_ver, pname, dir)) = cached.into_iter().next() {
        let mismatch = expected
            .as_deref()
            .is_some_and(|e| !deps::versions_match(&actual_ver, e));
        return Some(CrateRootHit {
            dir: dir.canonicalize().unwrap_or(dir),
            pkg_name: pname,
            actual_ver: Some(actual_ver),
            expected_ver: expected,
            is_stdlib: false,
            is_fallback: is_commit || mismatch,
        });
    }

    // 3. Git checkouts under `$CARGO_HOME/git/checkouts/<pkg>-*/*`.
    let git_checkouts = cargo_home.join("git/checkouts");
    if let Ok(entries) = std::fs::read_dir(&git_checkouts) {
        for e in entries.flatten() {
            let fname = e.file_name().to_string_lossy().into_owned();
            if candidate_pkg_names
                .iter()
                .any(|p| fname.starts_with(&format!("{p}-")))
            {
                if let Ok(revs) = std::fs::read_dir(e.path()) {
                    if let Some(rev) = revs.flatten().find(|r| r.path().is_dir()) {
                        let dir = rev.path();
                        return Some(CrateRootHit {
                            dir: dir.canonicalize().unwrap_or(dir),
                            pkg_name,
                            actual_ver: Some("git".into()),
                            expected_ver: expected,
                            is_stdlib: false,
                            is_fallback: is_commit,
                        });
                    }
                }
            }
        }
    }

    None
}

fn rust_parser() -> Option<Parser> {
    let mut p = Parser::new();
    p.set_language(&tree_sitter_rust::LANGUAGE.into()).ok()?;
    Some(p)
}

/// Find a child module file (`mod foo;`) relative to `current_file`.
pub(crate) fn child_module_file(current_file: &Path, mod_name: &str) -> Option<PathBuf> {
    let parent = current_file.parent()?;
    let stem = current_file.file_stem()?.to_str()?;
    let base_dir = if matches!(stem, "lib" | "main" | "mod") {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    };
    let flat = base_dir.join(format!("{mod_name}.rs"));
    if flat.is_file() {
        return Some(flat);
    }
    let nested = base_dir.join(mod_name).join("mod.rs");
    if nested.is_file() {
        return Some(nested);
    }
    None
}

fn crate_entry_file(crate_root: &Path) -> Option<PathBuf> {
    for rel in ["src/lib.rs", "src/main.rs", "lib.rs"] {
        let p = crate_root.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Find a top-level (or inline-mod) item declaration named `want` inside a Rust file.
pub(crate) fn find_item_in_rust_file(
    src: &str,
    want: &str,
    member: Option<&str>,
) -> Option<(usize, SymbolKind)> {
    let mut parser = rust_parser()?;
    let tree = parser.parse(src, None)?;
    find_item_in_node(tree.root_node(), src, want, member)
}

fn find_item_in_node(
    root: Node,
    src: &str,
    want: &str,
    member: Option<&str>,
) -> Option<(usize, SymbolKind)> {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if let Some(m) = member {
            // Look for `impl <want> { fn <m> }` or `trait <want> { fn <m> }` or `struct <want> { <m>: ... }`.
            if child.kind() == "impl_item" {
                let impl_ty = child
                    .child_by_field_name("type")
                    .map(|n| base_rust_type(&src[n.byte_range()]));
                if impl_ty == Some(want) {
                    if let Some(body) = child.child_by_field_name("body") {
                        if let Some(hit) = find_member_in_block(body, src, m) {
                            return Some(hit);
                        }
                    }
                }
            } else if child.kind() == "trait_item" {
                if child
                    .child_by_field_name("name")
                    .is_some_and(|n| &src[n.byte_range()] == want)
                {
                    if let Some(body) = child.child_by_field_name("body") {
                        if let Some(hit) = find_member_in_block(body, src, m) {
                            return Some(hit);
                        }
                    }
                }
            } else if child.kind() == "struct_item" {
                if child
                    .child_by_field_name("name")
                    .is_some_and(|n| &src[n.byte_range()] == want)
                {
                    if let Some(body) = child.child_by_field_name("body") {
                        if let Some(hit) = find_struct_field(body, src, m) {
                            return Some(hit);
                        }
                    }
                }
            }
        } else if let Some((name, byte, kind)) = item_decl_info(child, src) {
            if name == want {
                return Some((byte, kind));
            }
        }
    }
    None
}

pub(crate) fn base_rust_type(raw: &str) -> &str {
    let trimmed = raw
        .trim()
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim();
    let without_gen = trimmed.split('<').next().unwrap_or(trimmed).trim();
    without_gen.rsplit("::").next().unwrap_or(without_gen)
}

pub(crate) fn item_decl_info<'a>(node: Node<'a>, src: &'a str) -> Option<(&'a str, usize, SymbolKind)> {
    let kind = match node.kind() {
        "struct_item" => SymbolKind::Class,
        "enum_item" => SymbolKind::Enum,
        "trait_item" => SymbolKind::Interface,
        "type_item" => SymbolKind::Type,
        "function_item" | "function_signature_item" => SymbolKind::Function,
        "const_item" | "static_item" => SymbolKind::Field,
        "mod_item" => SymbolKind::Module,
        "macro_definition" => SymbolKind::Function,
        _ => return None,
    };
    let name_node = node.child_by_field_name("name")?;
    Some((&src[name_node.byte_range()], name_node.start_byte(), kind))
}

fn find_member_in_block(body: Node, src: &str, member: &str) -> Option<(usize, SymbolKind)> {
    let mut c = body.walk();
    for ch in body.children(&mut c) {
        if let Some((name, byte, mut kind)) = item_decl_info(ch, src) {
            if name == member {
                if kind == SymbolKind::Function {
                    kind = SymbolKind::Method;
                }
                return Some((byte, kind));
            }
        }
    }
    None
}

fn find_struct_field(body: Node, src: &str, member: &str) -> Option<(usize, SymbolKind)> {
    let mut c = body.walk();
    for ch in body.children(&mut c) {
        if ch.kind() == "field_declaration" {
            if let Some(n) = ch.child_by_field_name("name") {
                if &src[n.byte_range()] == member {
                    return Some((n.start_byte(), SymbolKind::Field));
                }
            }
        }
    }
    None
}

/// Extract `pub use ...;` re-export paths from a Rust source file.
pub(crate) fn collect_use_paths(src: &str, pub_only: bool) -> Vec<(Vec<String>, Option<String>)> {
    let mut parser = match rust_parser() {
        Some(p) => p,
        None => return Vec::new(),
    };
    let Some(tree) = parser.parse(src, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut c = tree.root_node().walk();
    for child in tree.root_node().children(&mut c) {
        if child.kind() != "use_declaration" {
            continue;
        }
        if pub_only && !has_pub_visibility(child, src) {
            continue;
        }
        if let Some(arg) = child.child_by_field_name("argument") {
            expand_use_tree(arg, src, &mut Vec::new(), &mut out);
        }
    }
    out
}

fn has_pub_visibility(node: Node, src: &str) -> bool {
    let mut c = node.walk();
    let found = node
        .children(&mut c)
        .any(|ch| ch.kind() == "visibility_modifier" && src[ch.byte_range()].starts_with("pub"));
    found
}

fn expand_use_tree(
    node: Node,
    src: &str,
    prefix: &mut Vec<String>,
    out: &mut Vec<(Vec<String>, Option<String>)>,
) {
    match node.kind() {
        "identifier" | "self" | "super" | "crate" => {
            let mut path = prefix.clone();
            path.push(src[node.byte_range()].to_string());
            out.push((path, None));
        }
        "scoped_identifier" => {
            let mut path = prefix.clone();
            for seg in src[node.byte_range()].split("::") {
                let s = seg.trim();
                if !s.is_empty() {
                    path.push(s.to_string());
                }
            }
            out.push((path, None));
        }
        "use_as_clause" => {
            if let (Some(p), Some(alias)) = (
                node.child_by_field_name("path"),
                node.child_by_field_name("alias"),
            ) {
                let mut tmp = Vec::new();
                expand_use_tree(p, src, prefix, &mut tmp);
                let alias_name = src[alias.byte_range()].to_string();
                for (path, _) in tmp {
                    out.push((path, Some(alias_name.clone())));
                }
            }
        }
        "scoped_use_list" => {
            let saved = prefix.len();
            if let Some(p) = node.child_by_field_name("path") {
                for seg in src[p.byte_range()].split("::") {
                    let s = seg.trim();
                    if !s.is_empty() {
                        prefix.push(s.to_string());
                    }
                }
            }
            if let Some(list) = node.child_by_field_name("list") {
                let mut c = list.walk();
                for ch in list.children(&mut c) {
                    if ch.is_named() {
                        expand_use_tree(ch, src, prefix, out);
                    }
                }
            }
            prefix.truncate(saved);
        }
        "use_list" => {
            let mut c = node.walk();
            for ch in node.children(&mut c) {
                if ch.is_named() {
                    expand_use_tree(ch, src, prefix, out);
                }
            }
        }
        "use_wildcard" => {
            let mut path = prefix.clone();
            let raw = src[node.byte_range()].trim_end_matches("::*").trim_end_matches('*');
            for seg in raw.split("::") {
                let s = seg.trim();
                if !s.is_empty() {
                    path.push(s.to_string());
                }
            }
            path.push("*".to_string());
            out.push((path, None));
        }
        _ => {}
    }
}

/// Resolve a path `segments` (after the crate name, e.g. `["de", "Deserialize"]` or
/// `["Serialize"]`) starting at `current_file` inside `crate_root`.
fn resolve_segments_in_crate(
    crate_root: &Path,
    current_file: &Path,
    segments: &[String],
    member: Option<&str>,
    depth: usize,
    visited: &mut HashSet<(PathBuf, Vec<String>)>,
) -> Option<(PathBuf, usize, SymbolKind)> {
    if depth > MAX_REEXPORT_DEPTH {
        return None;
    }
    if segments.is_empty() {
        return Some((current_file.to_path_buf(), 0, SymbolKind::Module));
    }
    if !visited.insert((current_file.to_path_buf(), segments.to_vec())) {
        return None;
    }

    let src = std::fs::read_to_string(current_file).ok()?;
    let head = &segments[0];
    let rest = &segments[1..];

    // 1. If there is only one segment left, check direct declarations in this file.
    if rest.is_empty() {
        if let Some((byte, kind)) = find_item_in_rust_file(&src, head, member) {
            return Some((current_file.to_path_buf(), byte, kind));
        }
        // If looking for a member on a type that wasn't matched as an impl in this file,
        // still allow landing on the type itself.
        if member.is_some() {
            if let Some((byte, kind)) = find_item_in_rust_file(&src, head, None) {
                return Some((current_file.to_path_buf(), byte, kind));
            }
        }
    }

    // 2. Descend into child module file (`mod head;` -> `head.rs` / `head/mod.rs`).
    if let Some(child_file) = child_module_file(current_file, head) {
        if rest.is_empty() && member.is_none() {
            return Some((child_file, 0, SymbolKind::Module));
        }
        if let Some(hit) =
            resolve_segments_in_crate(crate_root, &child_file, rest, member, depth + 1, visited)
        {
            return Some(hit);
        }
    }

    // 3. Follow `pub use` re-exports in this file.
    for (use_path, alias) in collect_use_paths(&src, true) {
        if use_path.is_empty() {
            continue;
        }
        let exported_name = alias
            .as_deref()
            .or_else(|| use_path.last().map(String::as_str))?;
        if exported_name == head {
            let mut next_segments = resolve_relative_use(crate_root, current_file, &use_path);
            if let Some((base_file, segs)) = next_segments.take() {
                let mut full = segs;
                full.extend(rest.iter().cloned());
                if let Some(hit) =
                    resolve_segments_in_crate(crate_root, &base_file, &full, member, depth + 1, visited)
                {
                    return Some(hit);
                }
            }
        } else if exported_name == "*" {
            let star_base = &use_path[..use_path.len() - 1];
            if let Some((base_file, mut segs)) =
                resolve_relative_use(crate_root, current_file, star_base)
            {
                segs.extend(segments.iter().cloned());
                if let Some(hit) =
                    resolve_segments_in_crate(crate_root, &base_file, &segs, member, depth + 1, visited)
                {
                    return Some(hit);
                }
            }
        }
    }

    None
}

/// Convert a relative `use` path (`crate::...`, `self::...`, `super::...`, or sibling)
/// into `(base_file, segments)` within `crate_root`.
fn resolve_relative_use(
    crate_root: &Path,
    current_file: &Path,
    use_path: &[String],
) -> Option<(PathBuf, Vec<String>)> {
    let first = use_path.first()?.as_str();
    match first {
        "crate" => Some((crate_entry_file(crate_root)?, use_path[1..].to_vec())),
        "self" => Some((current_file.to_path_buf(), use_path[1..].to_vec())),
        "super" => {
            let parent_file = parent_module_file(crate_root, current_file)?;
            Some((parent_file, use_path[1..].to_vec()))
        }
        _ => {
            // Inside a crate, bare `use foo::Bar;` can refer to a sibling module `foo`.
            if child_module_file(current_file, first).is_some() {
                Some((current_file.to_path_buf(), use_path.to_vec()))
            } else {
                // Or crate-root module (`edition 2015` / root-relative path).
                Some((crate_entry_file(crate_root)?, use_path.to_vec()))
            }
        }
    }
}

fn parent_module_file(crate_root: &Path, current_file: &Path) -> Option<PathBuf> {
    let parent_dir = current_file.parent()?;
    let stem = current_file.file_stem()?.to_str()?;
    let search_dir = if stem == "mod" {
        parent_dir.parent()?
    } else {
        parent_dir
    };
    for name in ["mod.rs", "lib.rs", "main.rs"] {
        let cand = search_dir.join(name);
        if cand.is_file() && cand != current_file {
            return Some(cand);
        }
    }
    let dir_name = search_dir.file_name()?.to_str()?;
    let sibling = search_dir.parent()?.join(format!("{dir_name}.rs"));
    if sibling.is_file() {
        return Some(sibling);
    }
    crate_entry_file(crate_root)
}

fn build_rust_external_result(
    crate_hit: &CrateRootHit,
    origin: &RepoRevision,
    target_file: &Path,
    byte: usize,
    symbol_kind: SymbolKind,
    env: &DepEnv,
) -> Option<XrefResult> {
    let target_canon = target_file.canonicalize().ok()?;
    let root_canon = crate_hit.dir.canonicalize().ok()?;
    if !env.is_allowed_dir(&root_canon) {
        return None;
    }
    let rel = target_canon
        .strip_prefix(&root_canon)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    let src = std::fs::read_to_string(&target_canon).ok()?;
    let (line, col) = byte_to_line_col(&src, byte);
    let snippet = line_text(&src, line.saturating_sub(1) as usize);

    let label = if crate_hit.is_stdlib {
        format!("stdlib: {}", crate_hit.pkg_name)
    } else {
        deps::format_dep_label(
            "dep",
            &crate_hit.pkg_name,
            crate_hit.actual_ver.as_deref(),
            crate_hit.expected_ver.as_deref(),
            crate_hit.is_fallback,
            None,
        )
    };

    Some(XrefResult {
        file: rel,
        line,
        col,
        snippet,
        kind: XrefKind::Definition,
        symbol_kind,
        confirmed: true,
        source: Some(ProjectSource::External {
            root: ExternalRoot::Dir {
                path: root_canon.to_string_lossy().into_owned(),
            },
            origin: origin.clone(),
        }),
        source_label: Some(label),
    })
}

pub(crate) fn byte_to_line_col(src: &str, byte: usize) -> (u32, u32) {
    let b = byte.min(src.len());
    let before = &src[..b];
    let line = before.matches('\n').count() as u32 + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let col = src[line_start..b].encode_utf16().count() as u32;
    (line, col)
}

/// Resolve an external Rust crate path (`["serde", "Serialize"]`, `["std", "collections", "HashMap"]`)
/// with optional member (`Some("new")`).
pub fn resolve_project_external(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    from_rel: &str,
    path_segments: &[String],
    member: Option<&str>,
) -> Option<XrefResult> {
    let env = DepEnv::from_process(repo_root);
    resolve_project_external_with_env(repo, repo_root, origin, from_rel, path_segments, member, &env)
}

pub fn resolve_project_external_with_env(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    from_rel: &str,
    path_segments: &[String],
    member: Option<&str>,
    env: &DepEnv,
) -> Option<XrefResult> {
    let crate_ident = path_segments.first()?;
    let rest = &path_segments[1..];
    let info = load_cargo_info(repo, origin, repo_root, from_rel);
    let is_commit = matches!(origin, RepoRevision::Commit { .. });
    let hit = locate_crate_root(crate_ident, &info, is_commit, env)?;
    let entry = crate_entry_file(&hit.dir)?;

    let mut visited = HashSet::new();
    let (target_file, byte, kind) =
        resolve_segments_in_crate(&hit.dir, &entry, rest, member, 0, &mut visited)
            .or_else(|| Some((entry, 0, SymbolKind::Module)))?;
    build_rust_external_result(&hit, origin, &target_file, byte, kind, env)
}

/// Resolve `M-.` when already viewing an external Rust crate/stdlib buffer.
pub fn find_definition_in_external(
    repo: &Repository,
    repo_root: &Path,
    ext_root: &ExternalRoot,
    origin: &RepoRevision,
    symbol: &SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    let env = DepEnv::from_process(repo_root);
    find_definition_in_external_with_env(repo, repo_root, ext_root, origin, symbol, &env)
}

pub fn find_definition_in_external_with_env(
    repo: &Repository,
    repo_root: &Path,
    ext_root: &ExternalRoot,
    origin: &RepoRevision,
    symbol: &SymbolRef,
    env: &DepEnv,
) -> AppResult<Vec<XrefResult>> {
    let ExternalRoot::Dir { path } = ext_root else {
        return Ok(Vec::new());
    };
    let crate_dir = PathBuf::from(path);
    let src = deps::read_external_text_with_env(ext_root, &symbol.file, None, env)?;
    let Some(mut parser) = rust_parser() else {
        return Ok(Vec::new());
    };
    let Some(tree) = parser.parse(&src, None) else {
        return Ok(Vec::new());
    };
    let Some(start) = row_start(&src, symbol.line.saturating_sub(1) as usize) else {
        return Ok(Vec::new());
    };
    let byte = start + utf16_to_byte(&src[start..], symbol.col);
    let Some(node) = tree.root_node().descendant_for_byte_range(byte, byte) else {
        return Ok(Vec::new());
    };
    let name = &src[node.byte_range()];
    let current_abs = crate_dir.join(&symbol.file);

    // Construct a lightweight CrateRootHit representing the current crate.
    let dir_name = crate_dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_stdlib = STDLIB_CRATES.contains(&dir_name.as_str());
    let (pkg_name, actual_ver) = if is_stdlib {
        (dir_name, None)
    } else if let Some((p, v)) = split_crate_dir_name(&dir_name) {
        (p, Some(v))
    } else {
        (dir_name, None)
    };
    let cur_hit = CrateRootHit {
        dir: crate_dir.clone(),
        pkg_name,
        actual_ver,
        expected_ver: None,
        is_stdlib,
        is_fallback: false,
    };

    // 1. `mod foo;` declaration opens child module file.
    if node.parent().is_some_and(|p| p.kind() == "mod_item") {
        if let Some(child) = child_module_file(&current_abs, name) {
            if let Some(res) =
                build_rust_external_result(&cur_hit, origin, &child, 0, SymbolKind::Module, env)
            {
                return Ok(vec![res]);
            }
        }
    }

    // 2. Same-file declaration.
    if let Some((b, k)) = find_item_in_rust_file(&src, name, None) {
        if let Some(res) =
            build_rust_external_result(&cur_hit, origin, &current_abs, b, k, env)
        {
            return Ok(vec![res]);
        }
    }

    // 3. `use` statements inside this external file (internal to this crate or transitive dep).
    for (use_path, alias) in collect_use_paths(&src, false) {
        let bound = alias
            .as_deref()
            .or_else(|| use_path.last().map(String::as_str));
        if bound != Some(name) {
            continue;
        }
        let first = use_path.first().map(String::as_str).unwrap_or("");
        if matches!(first, "crate" | "self" | "super") || child_module_file(&current_abs, first).is_some() {
            if let Some((base_file, segs)) = resolve_relative_use(&crate_dir, &current_abs, &use_path) {
                let mut visited = HashSet::new();
                if let Some((tf, tb, tk)) =
                    resolve_segments_in_crate(&crate_dir, &base_file, &segs, None, 0, &mut visited)
                {
                    if let Some(res) =
                        build_rust_external_result(&cur_hit, origin, &tf, tb, tk, env)
                    {
                        return Ok(vec![res]);
                    }
                }
            }
        } else if let Some(res) = resolve_project_external_with_env(
            repo,
            repo_root,
            origin,
            "",
            &use_path,
            None,
            env,
        ) {
            return Ok(vec![res]);
        }
    }

    Ok(Vec::new())
}

fn split_crate_dir_name(dir_name: &str) -> Option<(String, String)> {
    let idx = dir_name.rfind('-')?;
    let (pkg, rest) = dir_name.split_at(idx);
    let ver = rest.strip_prefix('-')?;
    if !pkg.is_empty() && ver.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        Some((pkg.to_string(), ver.to_string()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestRepo;

    #[test]
    fn resolves_exact_and_fallback_cargo_crates_reexports_and_stdlib() {
        let f = TestRepo::new();
        f.write(
            "Cargo.toml",
            "[package]\nname = \"demo\"\n[dependencies]\nserde = \"1.0\"\nmy_json = { package = \"serde_json\", version = \"1.0\" }\n",
        );
        f.write(
            "Cargo.lock",
            "[[package]]\nname = \"serde\"\nversion = \"1.0.210\"\n\n[[package]]\nname = \"serde_json\"\nversion = \"1.0.120\"\n",
        );
        let oid = f.commit("cargo 1.0.210");

        let cargo_home = tempfile::tempdir().unwrap();
        let idx = cargo_home.path().join("registry/src/index.crates.io-abc");
        let serde_dir = idx.join("serde-1.0.210/src");
        std::fs::create_dir_all(&serde_dir).unwrap();
        std::fs::write(
            serde_dir.join("lib.rs"),
            "pub mod ser;\npub use self::ser::Serialize;\n",
        )
        .unwrap();
        std::fs::write(
            serde_dir.join("ser.rs"),
            "pub trait Serialize {\n    fn serialize(&self);\n}\n",
        )
        .unwrap();

        let sysroot = tempfile::tempdir().unwrap();
        let std_src = sysroot.path().join("lib/rustlib/src/rust/library/std/src");
        std::fs::create_dir_all(std_src.join("collections")).unwrap();
        std::fs::write(std_src.join("lib.rs"), "pub mod collections;\n").unwrap();
        std::fs::write(
            std_src.join("collections/mod.rs"),
            "pub struct HashMap<K, V>(K, V);\nimpl<K, V> HashMap<K, V> {\n    pub fn insert(&mut self) {}\n}\n",
        )
        .unwrap();

        let mut env = DepEnv::empty_for_test(f.path());
        env.cargo_home = Some(cargo_home.path().to_path_buf());
        env.rust_sysroot = Some(sysroot.path().to_path_buf());

        // 1. Exact version re-export `serde::Serialize` -> `src/ser.rs:1`
        let hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Commit { oid },
            "src/main.rs",
            &["serde".into(), "Serialize".into()],
            None,
            &env,
        )
        .unwrap();
        assert_eq!(hit.file, "src/ser.rs");
        assert_eq!(hit.line, 1);
        assert_eq!(hit.source_label.as_deref(), Some("dep: serde@1.0.210"));

        // 2. Stdlib `std::collections::HashMap::insert` -> `src/collections/mod.rs:3`
        let std_hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Worktree,
            "src/main.rs",
            &["std".into(), "collections".into(), "HashMap".into()],
            Some("insert"),
            &env,
        )
        .unwrap();
        assert_eq!(std_hit.file, "src/collections/mod.rs");
        assert_eq!(std_hit.line, 3);
        assert_eq!(std_hit.source_label.as_deref(), Some("stdlib: std"));

        // 3. Fallback when commit wants 1.0.220 but only 1.0.210 is cached locally
        f.write(
            "Cargo.lock",
            "[[package]]\nname = \"serde\"\nversion = \"1.0.220\"\n",
        );
        let oid2 = f.commit("bump serde to 1.0.220");
        let fb = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Commit { oid: oid2 },
            "src/main.rs",
            &["serde".into(), "Serialize".into()],
            None,
            &env,
        )
        .unwrap();
        assert_eq!(
            fb.source_label.as_deref(),
            Some("dep: serde@1.0.210 (local; commit wants 1.0.220)")
        );
    }
}
