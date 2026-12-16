//! Go external dependency go-to-definition (`go.mod`, `GOMODCACHE`, `GOROOT/src`,
//! package-directory symbol/method lookup, and intra-module navigation).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use git2::Repository;
use tree_sitter::{Node, Parser};

use crate::deps::{self, DepEnv};
use crate::error::AppResult;
use crate::revision::{self, ExternalRoot, ProjectSource, RepoRevision};
use crate::xref::{line_text, row_start, utf16_to_byte, SymbolKind, SymbolRef, XrefKind, XrefResult};

#[derive(Debug, Clone, Default)]
pub struct GoModInfo {
    /// Directory containing `go.mod` (repo-relative, `""` for root).
    pub mod_dir: String,
    /// `module <path>` declared by this repo.
    pub module_path: Option<String>,
    /// `require`: module path -> version (`v1.2.3`).
    pub requires: HashMap<String, String>,
    /// `replace`: old module path -> `(new_path, optional_version)`.
    pub replaces: HashMap<String, (String, Option<String>)>,
}

/// Load `go.mod` nearest to `from_rel` from `origin`.
pub fn load_go_mod(
    repo: &Repository,
    origin: &RepoRevision,
    repo_root: &Path,
    from_rel: &str,
) -> GoModInfo {
    let src = origin.clone().into_project_source();
    let mut dirs = Vec::new();
    let mut cur = Path::new(from_rel).parent();
    while let Some(d) = cur {
        dirs.push(d.to_string_lossy().replace('\\', "/"));
        cur = d.parent();
    }
    if !dirs.iter().any(|d| d.is_empty()) {
        dirs.push(String::new());
    }
    for dir in dirs {
        let rel = if dir.is_empty() {
            "go.mod".to_string()
        } else {
            format!("{dir}/go.mod")
        };
        if let Ok(text) = revision::read_file(repo, &src, repo_root, &rel) {
            return parse_go_mod(&text, dir);
        }
    }
    GoModInfo::default()
}

fn parse_go_mod(text: &str, mod_dir: String) -> GoModInfo {
    let mut info = GoModInfo {
        mod_dir,
        ..Default::default()
    };
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Block {
        None,
        Require,
        Replace,
    }
    let mut block = Block::None;

    for raw in text.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line == ")" {
            block = Block::None;
            continue;
        }
        if let Some(rest) = line.strip_prefix("module ") {
            info.module_path = Some(rest.trim().trim_matches('"').to_string());
            continue;
        }
        if line.starts_with("require (") || line == "require(" {
            block = Block::Require;
            continue;
        }
        if line.starts_with("replace (") || line == "replace(" {
            block = Block::Replace;
            continue;
        }
        if let Some(rest) = line.strip_prefix("require ") {
            parse_require_entry(rest, &mut info);
            continue;
        }
        if let Some(rest) = line.strip_prefix("replace ") {
            parse_replace_entry(rest, &mut info);
            continue;
        }
        match block {
            Block::Require => parse_require_entry(line, &mut info),
            Block::Replace => parse_replace_entry(line, &mut info),
            Block::None => {}
        }
    }
    info
}

fn parse_require_entry(entry: &str, info: &mut GoModInfo) {
    let mut parts = entry.split_whitespace();
    let Some(path) = parts.next() else {
        return;
    };
    let Some(ver) = parts.next() else {
        return;
    };
    info.requires
        .insert(path.trim_matches('"').to_string(), ver.to_string());
}

fn parse_replace_entry(entry: &str, info: &mut GoModInfo) {
    let Some((lhs, rhs)) = entry.split_once("=>") else {
        return;
    };
    let Some(old) = lhs.split_whitespace().next() else {
        return;
    };
    let mut rparts = rhs.split_whitespace();
    let Some(new_path) = rparts.next() else {
        return;
    };
    let new_ver = rparts.next().map(str::to_string);
    info.replaces.insert(
        old.trim_matches('"').to_string(),
        (new_path.trim_matches('"').to_string(), new_ver),
    );
}

/// Go module cache path escaping: uppercase ASCII letters become `!<lowercase>`.
pub fn escape_go_mod_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        if ch.is_ascii_uppercase() {
            out.push('!');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn is_go_stdlib(import_path: &str) -> bool {
    let first = import_path.split('/').next().unwrap_or("");
    !first.is_empty() && !first.contains('.')
}

#[derive(Debug, Clone)]
struct GoPkgHit {
    /// Root directory (module root or `GOROOT/src`).
    root_dir: PathBuf,
    /// Package directory inside `root_dir`.
    pkg_dir: PathBuf,
    label: String,
}

fn locate_go_package(
    import_path: &str,
    info: &GoModInfo,
    is_commit: bool,
    env: &DepEnv,
) -> Option<GoPkgHit> {
    // 1. Go standard library (`fmt`, `net/http`, ...).
    if is_go_stdlib(import_path) {
        let goroot = env.go_root.as_ref()?;
        let src_root = goroot.join("src");
        let pkg_dir = src_root.join(import_path);
        if pkg_dir.is_dir() {
            return Some(GoPkgHit {
                root_dir: src_root.canonicalize().unwrap_or(src_root),
                pkg_dir: pkg_dir.canonicalize().unwrap_or(pkg_dir),
                label: "stdlib: go".to_string(),
            });
        }
        return None;
    }

    let cache = env.go_mod_cache.as_ref()?;

    // Check longest matching `require` or `replace` module prefix.
    let mut best_mod: Option<(&str, &str)> = None;
    for (m, v) in &info.requires {
        if import_path == m || import_path.starts_with(&format!("{m}/")) {
            if best_mod.is_none_or(|(bm, _)| m.len() > bm.len()) {
                best_mod = Some((m.as_str(), v.as_str()));
            }
        }
    }

    if let Some((mod_path, want_ver)) = best_mod {
        let sub = import_path
            .strip_prefix(mod_path)
            .unwrap_or("")
            .trim_start_matches('/');
        let (effective_mod, effective_ver) = match info.replaces.get(mod_path) {
            Some((new_p, Some(new_v))) => (new_p.as_str(), new_v.as_str()),
            Some((new_p, None)) => (new_p.as_str(), want_ver),
            None => (mod_path, want_ver),
        };
        let escaped = escape_go_mod_path(effective_mod);
        // Exact version match first.
        let exact_root = cache.join(format!("{escaped}@{effective_ver}"));
        let exact_pkg = if sub.is_empty() {
            exact_root.clone()
        } else {
            exact_root.join(sub)
        };
        if exact_pkg.is_dir() {
            return Some(GoPkgHit {
                root_dir: exact_root.canonicalize().unwrap_or(exact_root),
                pkg_dir: exact_pkg.canonicalize().unwrap_or(exact_pkg),
                label: deps::format_dep_label(
                    "dep",
                    mod_path,
                    Some(effective_ver),
                    Some(want_ver),
                    false,
                    None,
                ),
            });
        }

        // Fallback: another locally cached version of `effective_mod`.
        if let Some((actual_ver, fb_root)) = find_cached_go_mod_version(cache, &escaped) {
            let fb_pkg = if sub.is_empty() {
                fb_root.clone()
            } else {
                fb_root.join(sub)
            };
            if fb_pkg.is_dir() {
                return Some(GoPkgHit {
                    root_dir: fb_root.canonicalize().unwrap_or(fb_root),
                    pkg_dir: fb_pkg.canonicalize().unwrap_or(fb_pkg),
                    label: deps::format_dep_label(
                        "dep",
                        mod_path,
                        Some(&actual_ver),
                        Some(want_ver),
                        is_commit || !deps::versions_match(&actual_ver, want_ver),
                        None,
                    ),
                });
            }
        }
    }

    // Fallback for transitive packages not directly listed in `go.mod`:
    // try progressively shorter prefixes in `GOMODCACHE`.
    let segs: Vec<&str> = import_path.split('/').collect();
    for len in (1..=segs.len()).rev() {
        let prefix = segs[..len].join("/");
        let sub = segs[len..].join("/");
        let escaped = escape_go_mod_path(&prefix);
        if let Some((actual_ver, fb_root)) = find_cached_go_mod_version(cache, &escaped) {
            let fb_pkg = if sub.is_empty() {
                fb_root.clone()
            } else {
                fb_root.join(&sub)
            };
            if fb_pkg.is_dir() {
                return Some(GoPkgHit {
                    root_dir: fb_root.canonicalize().unwrap_or(fb_root),
                    pkg_dir: fb_pkg.canonicalize().unwrap_or(fb_pkg),
                    label: deps::format_dep_label(
                        "dep",
                        &prefix,
                        Some(&actual_ver),
                        None,
                        is_commit,
                        None,
                    ),
                });
            }
        }
    }

    None
}

fn find_cached_go_mod_version(cache: &Path, escaped_mod: &str) -> Option<(String, PathBuf)> {
    let target = cache.join(escaped_mod);
    let parent = target.parent()?;
    let base = target.file_name()?.to_str()?;
    let prefix = format!("{base}@");
    let mut hits = Vec::new();
    for entry in std::fs::read_dir(parent).ok()?.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(ver) = name.strip_prefix(&prefix) {
            hits.push((ver.to_string(), entry.path()));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    hits.into_iter().next()
}

pub(crate) fn go_parser() -> Option<Parser> {
    let mut p = Parser::new();
    p.set_language(&tree_sitter_go::LANGUAGE.into()).ok()?;
    Some(p)
}

pub(crate) fn byte_to_line_col(src: &str, byte: usize) -> (u32, u32) {
    let b = byte.min(src.len());
    let before = &src[..b];
    let line = before.matches('\n').count() as u32 + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let col = src[line_start..b].encode_utf16().count() as u32;
    (line, col)
}

/// Extract Go imports from a file: `(local_pkg_alias, import_path)`.
pub(crate) fn collect_go_imports(root: Node, src: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.kind() == "import_spec" {
            if let Some(path_node) = n.child_by_field_name("path") {
                let raw = src[path_node.byte_range()].trim_matches('"').trim_matches('`');
                if !raw.is_empty() {
                    let alias = n
                        .child_by_field_name("name")
                        .map(|a| src[a.byte_range()].to_string())
                        .unwrap_or_else(|| {
                            // Default package name is last path segment (stripping `/vN` suffix).
                            let mut segs = raw.rsplit('/');
                            let last = segs.next().unwrap_or(raw);
                            if last.starts_with('v')
                                && last[1..].chars().all(|c| c.is_ascii_digit())
                                && last.len() > 1
                            {
                                segs.next().unwrap_or(last).to_string()
                            } else {
                                last.to_string()
                            }
                        });
                    if alias != "_" {
                        out.insert(alias, raw.to_string());
                    }
                }
            }
            continue;
        }
        let mut c = n.walk();
        for ch in n.children(&mut c) {
            if matches!(
                ch.kind(),
                "source_file" | "import_declaration" | "import_spec_list" | "import_spec"
            ) {
                stack.push(ch);
            }
        }
    }
    out
}

/// Find a top-level declaration or method/field on `recv_type` in a Go source file.
pub(crate) fn find_decl_in_go_file(
    src: &str,
    want: &str,
    member: Option<&str>,
) -> Option<(usize, SymbolKind)> {
    let mut parser = go_parser()?;
    let tree = parser.parse(src, None)?;
    let root = tree.root_node();
    let mut c = root.walk();
    for ch in root.children(&mut c) {
        if let Some(m) = member {
            if ch.kind() == "method_declaration" {
                if method_receiver_type(ch, src).as_deref() == Some(want) {
                    if let Some(n) = ch.child_by_field_name("name") {
                        if &src[n.byte_range()] == m {
                            return Some((n.start_byte(), SymbolKind::Method));
                        }
                    }
                }
            } else if ch.kind() == "type_declaration" {
                let mut tc = ch.walk();
                for spec in ch.children(&mut tc) {
                    if spec.kind() == "type_spec"
                        && spec
                            .child_by_field_name("name")
                            .is_some_and(|n| &src[n.byte_range()] == want)
                    {
                        if let Some(ty) = spec.child_by_field_name("type") {
                            if let Some(hit) = find_field_or_iface_method(ty, src, m) {
                                return Some(hit);
                            }
                        }
                    }
                }
            }
            continue;
        }

        match ch.kind() {
            "function_declaration" => {
                if let Some(n) = ch.child_by_field_name("name") {
                    if &src[n.byte_range()] == want {
                        return Some((n.start_byte(), SymbolKind::Function));
                    }
                }
            }
            "type_declaration" => {
                let mut tc = ch.walk();
                for spec in ch.children(&mut tc) {
                    if matches!(spec.kind(), "type_spec" | "type_alias") {
                        if let Some(n) = spec.child_by_field_name("name") {
                            if &src[n.byte_range()] == want {
                                let kind = match spec.child_by_field_name("type").map(|t| t.kind()) {
                                    Some("struct_type") => SymbolKind::Class,
                                    Some("interface_type") => SymbolKind::Interface,
                                    _ => SymbolKind::Type,
                                };
                                return Some((n.start_byte(), kind));
                            }
                        }
                    }
                }
            }
            "const_declaration" | "var_declaration" => {
                let mut vc = ch.walk();
                for spec in ch.children(&mut vc) {
                    if matches!(spec.kind(), "const_spec" | "var_spec") {
                        let mut sc = spec.walk();
                        for name_n in spec.children_by_field_name("name", &mut sc) {
                            if &src[name_n.byte_range()] == want {
                                return Some((name_n.start_byte(), SymbolKind::Field));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn method_receiver_type(method: Node, src: &str) -> Option<String> {
    let recv = method.child_by_field_name("receiver")?;
    let mut stack = vec![recv];
    while let Some(n) = stack.pop() {
        if n.kind() == "type_identifier" {
            return Some(src[n.byte_range()].to_string());
        }
        let mut c = n.walk();
        for ch in n.children(&mut c) {
            stack.push(ch);
        }
    }
    None
}

fn find_field_or_iface_method(ty: Node, src: &str, want: &str) -> Option<(usize, SymbolKind)> {
    let mut stack = vec![ty];
    while let Some(n) = stack.pop() {
        if n.kind() == "field_declaration" {
            let mut fc = n.walk();
            for name_n in n.children_by_field_name("name", &mut fc) {
                if &src[name_n.byte_range()] == want {
                    return Some((name_n.start_byte(), SymbolKind::Field));
                }
            }
        } else if n.kind() == "method_elem" {
            if let Some(name_n) = n.child_by_field_name("name") {
                if &src[name_n.byte_range()] == want {
                    return Some((name_n.start_byte(), SymbolKind::Method));
                }
            }
        }
        let mut c = n.walk();
        for ch in n.children(&mut c) {
            stack.push(ch);
        }
    }
    None
}

fn find_in_go_package_dir(
    pkg_dir: &Path,
    want: Option<&str>,
    member: Option<&str>,
) -> Option<(PathBuf, usize, SymbolKind)> {
    let mut go_files: Vec<PathBuf> = std::fs::read_dir(pkg_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()) == Some("go")
                && !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with("_test.go"))
        })
        .collect();
    go_files.sort();

    let Some(symbol_name) = want else {
        let first = go_files.into_iter().next()?;
        return Some((first, 0, SymbolKind::Module));
    };

    let needle = member.unwrap_or(symbol_name);
    for file in &go_files {
        let Ok(src) = std::fs::read_to_string(file) else {
            continue;
        };
        if !src.contains(needle) {
            continue;
        }
        if let Some((byte, kind)) = find_decl_in_go_file(&src, symbol_name, member) {
            return Some((file.clone(), byte, kind));
        }
    }
    // If member wasn't found, fall back to the type itself.
    if member.is_some() {
        for file in &go_files {
            let Ok(src) = std::fs::read_to_string(file) else {
                continue;
            };
            if !src.contains(symbol_name) {
                continue;
            }
            if let Some((byte, kind)) = find_decl_in_go_file(&src, symbol_name, None) {
                return Some((file.clone(), byte, kind));
            }
        }
    }
    go_files.into_iter().next().map(|f| (f, 0, SymbolKind::Module))
}

fn build_go_external_result(
    hit: &GoPkgHit,
    origin: &RepoRevision,
    target_file: &Path,
    byte: usize,
    symbol_kind: SymbolKind,
    env: &DepEnv,
) -> Option<XrefResult> {
    let target_canon = target_file.canonicalize().ok()?;
    let root_canon = hit.root_dir.canonicalize().ok()?;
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
        source_label: Some(hit.label.clone()),
    })
}

/// Resolve an external Go import path (`"fmt"`, `"github.com/pkg/errors"`) and optional
/// symbol / member into `GOROOT/src` or `GOMODCACHE`.
pub fn resolve_project_external(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    from_rel: &str,
    import_path: &str,
    want: Option<&str>,
    member: Option<&str>,
) -> Option<XrefResult> {
    let env = DepEnv::from_process(repo_root);
    resolve_project_external_with_env(
        repo,
        repo_root,
        origin,
        from_rel,
        import_path,
        want,
        member,
        &env,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_project_external_with_env(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    from_rel: &str,
    import_path: &str,
    want: Option<&str>,
    member: Option<&str>,
    env: &DepEnv,
) -> Option<XrefResult> {
    let info = load_go_mod(repo, origin, repo_root, from_rel);
    let is_commit = matches!(origin, RepoRevision::Commit { .. });
    let hit = locate_go_package(import_path, &info, is_commit, env)?;
    let (file, byte, kind) = find_in_go_package_dir(&hit.pkg_dir, want, member)?;
    build_go_external_result(&hit, origin, &file, byte, kind, env)
}

/// Resolve `M-.` when already viewing an external Go module or stdlib file.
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
    let root_dir = PathBuf::from(path);
    let src = deps::read_external_text_with_env(ext_root, &symbol.file, None, env)?;
    let Some(mut parser) = go_parser() else {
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
    let current_abs = root_dir.join(&symbol.file);
    let cur_pkg_dir = current_abs.parent().unwrap_or(&root_dir).to_path_buf();
    let imports = collect_go_imports(tree.root_node(), &src);

    // 1. Clicking an import string literal opens that package.
    if matches!(node.kind(), "interpreted_string_literal_content" | "interpreted_string_literal") {
        let raw = src[node.byte_range()].trim_matches('"');
        if let Some(hit) = resolve_project_external_with_env(
            repo, repo_root, origin, "", raw, None, None, env,
        ) {
            return Ok(vec![hit]);
        }
    }

    let name = &src[node.byte_range()];

    // 2. Qualified selector (`pkg.Symbol`).
    if let Some(parent) = node.parent() {
        if parent.kind() == "selector_expression"
            && parent.child_by_field_name("field").map(|n| n.id()) == Some(node.id())
        {
            if let Some(op) = parent.child_by_field_name("operand") {
                let op_name = &src[op.byte_range()];
                if let Some(imp) = imports.get(op_name) {
                    if let Some(hit) = resolve_project_external_with_env(
                        repo,
                        repo_root,
                        origin,
                        "",
                        imp,
                        Some(name),
                        None,
                        env,
                    ) {
                        return Ok(vec![hit]);
                    }
                }
            }
        }
    }

    // 3. Same-package declaration across sibling `.go` files.
    let cur_label = root_dir
        .file_name()
        .map(|s| format!("dep: {}", s.to_string_lossy()))
        .unwrap_or_else(|| "dep: go".into());
    let cur_hit = GoPkgHit {
        root_dir: root_dir.clone(),
        pkg_dir: cur_pkg_dir.clone(),
        label: cur_label,
    };
    if let Some((tf, tb, tk)) = find_in_go_package_dir(&cur_pkg_dir, Some(name), None) {
        if tb > 0 || tf != current_abs {
            if let Some(res) = build_go_external_result(&cur_hit, origin, &tf, tb, tk, env) {
                return Ok(vec![res]);
            }
        }
    }

    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestRepo;

    #[test]
    fn resolves_go_modules_exact_fallback_replace_and_stdlib() {
        let f = TestRepo::new();
        f.write(
            "go.mod",
            "module example.com/app\n\ngo 1.22\n\nrequire (\n\tgithub.com/Acme/tool v1.2.0\n)\n",
        );
        let oid = f.commit("go.mod v1.2.0");

        let modcache = tempfile::tempdir().unwrap();
        let pkg_dir = modcache.path().join("github.com/!acme/tool@v1.2.0/sub");
        std::fs::create_dir_all(&pkg_dir).unwrap();
        std::fs::write(
            pkg_dir.join("client.go"),
            "package sub\ntype Client struct {\n\tHost string\n}\nfunc (c *Client) Do() error { return nil }\n",
        )
        .unwrap();

        let goroot = tempfile::tempdir().unwrap();
        let fmt_dir = goroot.path().join("src/fmt");
        std::fs::create_dir_all(&fmt_dir).unwrap();
        std::fs::write(fmt_dir.join("print.go"), "package fmt\nfunc Println(a ...any) {}\n").unwrap();

        let mut env = DepEnv::empty_for_test(f.path());
        env.go_mod_cache = Some(modcache.path().to_path_buf());
        env.go_root = Some(goroot.path().to_path_buf());

        // 1. Exact module version with `!`-escaped uppercase path + method lookup
        let hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Commit { oid },
            "main.go",
            "github.com/Acme/tool/sub",
            Some("Client"),
            Some("Do"),
            &env,
        )
        .unwrap();
        assert_eq!(hit.file, "sub/client.go");
        assert_eq!(hit.line, 5);
        assert_eq!(hit.source_label.as_deref(), Some("dep: github.com/Acme/tool@v1.2.0"));

        // 2. Stdlib `fmt.Println`
        let std_hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Worktree,
            "main.go",
            "fmt",
            Some("Println"),
            None,
            &env,
        )
        .unwrap();
        assert_eq!(std_hit.file, "fmt/print.go");
        assert_eq!(std_hit.line, 2);
        assert_eq!(std_hit.source_label.as_deref(), Some("stdlib: go"));

        // 3. Fallback when commit wants v1.3.0 but only v1.2.0 is cached
        f.write(
            "go.mod",
            "module example.com/app\nrequire github.com/Acme/tool v1.3.0\n",
        );
        let oid2 = f.commit("bump tool to v1.3.0");
        let fb = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Commit { oid: oid2 },
            "main.go",
            "github.com/Acme/tool/sub",
            Some("Client"),
            None,
            &env,
        )
        .unwrap();
        assert_eq!(
            fb.source_label.as_deref(),
            Some("dep: github.com/Acme/tool@v1.2.0 (local; commit wants v1.3.0)")
        );
    }
}
