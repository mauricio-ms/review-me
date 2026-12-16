//! JavaScript and TypeScript external dependency go-to-definition (`node_modules`,
//! `@types/*`, pnpm/yarn symlinks, `package.json` `exports`, and intra-dependency jumps).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use git2::Repository;
use serde_json::Value;
use tree_sitter::Node;

use crate::deps::{self, DepEnv};
use crate::error::AppResult;
use crate::revision::{self, ExternalRoot, ProjectSource, RepoRevision};
use crate::xref::js::parse::{
    self, string_value, text, ExportTarget, Import, ImportKind, Parsed,
};
use crate::xref::js::scope;
use crate::xref::{line_text, SymbolKind, SymbolRef, XrefKind, XrefResult};

const MAX_EXPORT_DEPTH: usize = 16;

/// `exports` condition priority — prefer `.d.ts` declarations before compiled JS,
/// then source/ESM/default fallbacks.
const DEP_CONDITIONS: &[&str] = &[
    "types",
    "typings",
    "source",
    "development",
    "import",
    "module",
    "browser",
    "default",
    "require",
    "node",
];

/// Extension probing order for dependency files on disk (TypeScript declarations first).
const DEP_EXTENSIONS: &[&str] = &[
    "d.ts", "d.mts", "d.cts", "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs",
];

/// What symbol we want to locate inside an external JS/TS module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalQuery {
    /// Open the resolved module entry file itself.
    Module,
    /// Follow a named export (e.g. `create`).
    Named(String),
    /// Follow the default export.
    Default,
    /// Follow a member (`member`) on an exported type/class/namespace (`container`).
    Member { container: String, member: String },
}

/// Split a bare package specifier into `(package_name, subpath)` where `subpath` is
/// `""` or `"./..."`. Returns `None` for relative, absolute, virtual, or URL specifiers.
pub fn split_package_spec(spec: &str) -> Option<(String, String)> {
    let spec = spec.trim();
    if spec.is_empty()
        || spec.starts_with('.')
        || spec.starts_with('/')
        || spec.starts_with('#')
        || spec.starts_with('~')
        || spec.starts_with('$')
        || spec.contains(':')
    {
        return None;
    }
    if let Some(rest) = spec.strip_prefix('@') {
        let mut parts = rest.splitn(3, '/');
        let scope = parts.next()?;
        let name = parts.next()?;
        if scope.is_empty() || name.is_empty() {
            return None;
        }
        let pkg = format!("@{scope}/{name}");
        let sub = match parts.next() {
            Some(s) if !s.is_empty() => format!("./{s}"),
            _ => String::new(),
        };
        Some((pkg, sub))
    } else {
        let mut parts = spec.splitn(2, '/');
        let pkg = parts.next()?;
        if pkg.is_empty() {
            return None;
        }
        let sub = match parts.next() {
            Some(s) if !s.is_empty() => format!("./{s}"),
            _ => String::new(),
        };
        Some((pkg.to_string(), sub))
    }
}

fn types_package_name(pkg: &str) -> Option<String> {
    if pkg.starts_with("@types/") {
        return None;
    }
    if let Some(rest) = pkg.strip_prefix('@') {
        Some(format!("@types/{}", rest.replace('/', "__")))
    } else {
        Some(format!("@types/{pkg}"))
    }
}

/// Walk up from `start_dir` looking for `node_modules/<pkg_name>`.
fn find_package_dir(start_dir: &Path, pkg_name: &str) -> Option<PathBuf> {
    let mut cur = Some(start_dir);
    while let Some(dir) = cur {
        let candidate = dir.join("node_modules").join(pkg_name);
        if candidate.is_dir() {
            return candidate.canonicalize().ok().or(Some(candidate));
        }
        cur = dir.parent();
    }
    None
}

fn read_pkg_json(pkg_dir: &Path) -> Option<Value> {
    let raw = std::fs::read_to_string(pkg_dir.join("package.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Probe a file path on disk (with TypeScript ESM `.js` -> `.d.ts`/`.ts` rewriting,
/// extension appending, and `index.*` directory resolution).
fn probe_file_disk(base: &Path) -> Option<PathBuf> {
    // TypeScript ESM convention: `./foo.js` often targets `./foo.d.ts` or `./foo.ts`.
    if let Some(ext) = base.extension().and_then(|e| e.to_str()) {
        if matches!(ext, "js" | "mjs" | "cjs") {
            let replacements: &[&str] = match ext {
                "mjs" => &["d.mts", "mts", "d.ts", "ts"],
                "cjs" => &["d.cts", "cts", "d.ts", "ts"],
                _ => &["d.ts", "ts", "tsx", "d.mts", "d.cts"],
            };
            for rep in replacements {
                let alt = base.with_extension(rep);
                if alt.is_file() {
                    return alt.canonicalize().ok().or(Some(alt));
                }
            }
        }
    }
    if base.is_file() {
        return base.canonicalize().ok().or(Some(base.to_path_buf()));
    }
    let base_str = base.to_string_lossy();
    for ext in DEP_EXTENSIONS {
        let p = PathBuf::from(format!("{base_str}.{ext}"));
        if p.is_file() {
            return p.canonicalize().ok().or(Some(p));
        }
    }
    if base.is_dir() {
        if let Some(json) = read_pkg_json(base) {
            for field in ["types", "typings", "source", "module", "main"] {
                if let Some(val) = json.get(field).and_then(Value::as_str) {
                    if let Some(hit) = probe_file_disk(&base.join(val)) {
                        return Some(hit);
                    }
                }
            }
        }
        for ext in DEP_EXTENSIONS {
            let p = base.join(format!("index.{ext}"));
            if p.is_file() {
                return p.canonicalize().ok().or(Some(p));
            }
        }
    }
    None
}

fn pick_export_target(val: &Value, pkg_dir: &Path) -> Option<PathBuf> {
    match val {
        Value::String(s) => probe_file_disk(&pkg_dir.join(s)),
        Value::Array(arr) => arr.iter().find_map(|v| pick_export_target(v, pkg_dir)),
        Value::Object(map) => {
            for cond in DEP_CONDITIONS {
                if let Some(v) = map.get(*cond) {
                    if let Some(hit) = pick_export_target(v, pkg_dir) {
                        return Some(hit);
                    }
                }
            }
            map.values().find_map(|v| pick_export_target(v, pkg_dir))
        }
        _ => None,
    }
}

fn resolve_exports_subpath(exports: &Value, pkg_dir: &Path, subpath: &str) -> Option<PathBuf> {
    let key = if subpath.is_empty() { "." } else { subpath };
    match exports {
        Value::String(_) | Value::Array(_) if key == "." => pick_export_target(exports, pkg_dir),
        Value::Object(map) => {
            // Condition-only object (keys don't start with '.') applies to root "."
            let has_subpaths = map.keys().any(|k| k.starts_with('.'));
            if !has_subpaths {
                return if key == "." {
                    pick_export_target(exports, pkg_dir)
                } else {
                    None
                };
            }
            if let Some(exact) = map.get(key) {
                if let Some(hit) = pick_export_target(exact, pkg_dir) {
                    return Some(hit);
                }
            }
            // Wildcard pattern exports like `"./*": "./dist/*.d.ts"`.
            for (pattern, target) in map {
                let Some((prefix, suffix)) = pattern.split_once('*') else {
                    continue;
                };
                let Some(rest) = key.strip_prefix(prefix) else {
                    continue;
                };
                let Some(matched) = rest.strip_suffix(suffix) else {
                    continue;
                };
                if let Some(replaced) = substitute_star(target, matched) {
                    if let Some(hit) = pick_export_target(&replaced, pkg_dir) {
                        return Some(hit);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn substitute_star(val: &Value, matched: &str) -> Option<Value> {
    match val {
        Value::String(s) => Some(Value::String(s.replace('*', matched))),
        Value::Array(arr) => Some(Value::Array(
            arr.iter()
                .filter_map(|v| substitute_star(v, matched))
                .collect(),
        )),
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if let Some(nv) = substitute_star(v, matched) {
                    out.insert(k.clone(), nv);
                }
            }
            Some(Value::Object(out))
        }
        _ => None,
    }
}

fn is_declaration_file(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.ends_with(".d.ts") || s.ends_with(".d.mts") || s.ends_with(".d.cts")
}

/// Resolve a package entry file inside `pkg_dir` for `subpath` (`""` or `"./sub"`).
fn resolve_package_entry(pkg_dir: &Path, subpath: &str) -> Option<PathBuf> {
    let json = read_pkg_json(pkg_dir);
    if let Some(exports) = json.as_ref().and_then(|j| j.get("exports")) {
        if let Some(hit) = resolve_exports_subpath(exports, pkg_dir, subpath) {
            return Some(hit);
        }
    }
    if subpath.is_empty() {
        if let Some(j) = &json {
            for field in ["types", "typings", "source", "module", "main"] {
                if let Some(val) = j.get(field).and_then(Value::as_str) {
                    if let Some(hit) = probe_file_disk(&pkg_dir.join(val)) {
                        return Some(hit);
                    }
                }
            }
        }
        for ext in DEP_EXTENSIONS {
            let p = pkg_dir.join(format!("index.{ext}"));
            if p.is_file() {
                return p.canonicalize().ok().or(Some(p));
            }
        }
        None
    } else {
        let rel = subpath.trim_start_matches("./");
        probe_file_disk(&pkg_dir.join(rel))
    }
}

/// Resolve a specifier (`'zustand'`, `'./util'`, `'@scope/pkg/sub'`) starting from `from_file_dir`.
fn resolve_spec_on_disk(from_file_dir: &Path, spec: &str) -> Option<PathBuf> {
    if spec.starts_with('.') {
        return probe_file_disk(&from_file_dir.join(spec));
    }
    let (pkg, sub) = split_package_spec(spec)?;
    let main_hit = find_package_dir(from_file_dir, &pkg)
        .and_then(|dir| resolve_package_entry(&dir, &sub));
    if let Some(ref hit) = main_hit {
        if is_declaration_file(hit) {
            return main_hit;
        }
    }
    // If the package itself has no `.d.ts` (or isn't installed), check `@types/<pkg>`.
    if let Some(types_pkg) = types_package_name(&pkg) {
        if let Some(types_dir) = find_package_dir(from_file_dir, &types_pkg) {
            if let Some(types_hit) = resolve_package_entry(&types_dir, &sub) {
                return Some(types_hit);
            }
        }
    }
    main_hit
}

/// Find the owning package directory (nearest ancestor with `package.json`, else the
/// file's parent directory) and its `(package_name, version)` metadata.
fn owning_package(file: &Path) -> (PathBuf, Option<String>, Option<String>) {
    let mut cur = file.parent();
    while let Some(dir) = cur {
        let pj = dir.join("package.json");
        if pj.is_file() {
            let json = read_pkg_json(dir);
            let name = json
                .as_ref()
                .and_then(|j| j.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let version = json
                .as_ref()
                .and_then(|j| j.get("version"))
                .and_then(Value::as_str)
                .map(str::to_string);
            if name.is_some() {
                return (dir.to_path_buf(), name, version);
            }
        }
        cur = dir.parent();
    }
    let dir = file.parent().unwrap_or(file).to_path_buf();
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned());
    (dir, name, None)
}

/// Read the expected version of `pkg_name` from `origin`'s lockfile or `package.json`.
fn expected_version(
    repo: &Repository,
    origin: &RepoRevision,
    repo_root: &Path,
    pkg_name: &str,
) -> Option<String> {
    let src = origin.clone().into_project_source();
    // 1. package-lock.json (npm v2/v3 `packages["node_modules/<pkg>"].version`, v1 `dependencies`)
    if let Ok(raw) = revision::read_file(repo, &src, repo_root, "package-lock.json") {
        if let Ok(json) = serde_json::from_str::<Value>(&raw) {
            let key = format!("node_modules/{pkg_name}");
            if let Some(v) = json
                .get("packages")
                .and_then(|p| p.get(&key))
                .and_then(|e| e.get("version"))
                .and_then(Value::as_str)
            {
                return Some(v.to_string());
            }
            if let Some(v) = json
                .get("dependencies")
                .and_then(|d| d.get(pkg_name))
                .and_then(|e| e.get("version"))
                .and_then(Value::as_str)
            {
                return Some(v.to_string());
            }
        }
    }
    // 2. package.json declared range
    if let Ok(raw) = revision::read_file(repo, &src, repo_root, "package.json") {
        if let Ok(json) = serde_json::from_str::<Value>(&raw) {
            for field in [
                "dependencies",
                "devDependencies",
                "peerDependencies",
                "optionalDependencies",
            ] {
                if let Some(v) = json
                    .get(field)
                    .and_then(|d| d.get(pkg_name))
                    .and_then(Value::as_str)
                {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

fn find_member_in_decl(root: Node, code: &str, decl_byte: usize, member: &str) -> Option<usize> {
    let name_node = root.descendant_for_byte_range(decl_byte, decl_byte)?;
    let mut decl = name_node;
    while let Some(p) = decl.parent() {
        if matches!(
            p.kind(),
            "interface_declaration"
                | "class_declaration"
                | "abstract_class_declaration"
                | "type_alias_declaration"
                | "internal_module"
                | "module"
                | "enum_declaration"
                | "ambient_declaration"
                | "export_statement"
        ) {
            decl = p;
            break;
        }
        decl = p;
    }
    let mut found = None;
    let mut stack = vec![decl];
    while let Some(n) = stack.pop() {
        if matches!(
            n.kind(),
            "property_signature"
                | "method_signature"
                | "method_definition"
                | "public_field_definition"
                | "function_signature"
                | "function_declaration"
                | "variable_declarator"
                | "interface_declaration"
                | "type_alias_declaration"
                | "class_declaration"
                | "enum_assignment"
        ) {
            if let Some(id) = n.child_by_field_name("name") {
                if text(id, code) == member {
                    found = Some(id.start_byte());
                    break;
                }
            }
        } else if n.kind() == "property_identifier"
            && n.parent().is_some_and(|p| p.kind() == "enum_body")
            && text(n, code) == member
        {
            found = Some(n.start_byte());
            break;
        }
        let mut cursor = n.walk();
        for child in n.children(&mut cursor) {
            stack.push(child);
        }
    }
    found
}

/// Find a named declaration inside `parsed` (including nested `declare namespace` /
/// `declare module` blocks common in `.d.ts` files).
fn find_ambient_decl(parsed: &Parsed, code: &str, name: &str) -> Option<usize> {
    if let Some(bytes) = parsed.module.top.get(name) {
        if let Some(&b) = bytes.first() {
            return Some(b);
        }
    }
    if let Some(bytes) = parsed.module.globals.get(name) {
        if let Some(&b) = bytes.first() {
            return Some(b);
        }
    }
    // Search inside `declare namespace X { ... }` / `declare module 'pkg' { ... }`.
    let mut stack = vec![parsed.tree.root_node()];
    while let Some(n) = stack.pop() {
        if matches!(
            n.kind(),
            "function_declaration"
                | "function_signature"
                | "class_declaration"
                | "abstract_class_declaration"
                | "interface_declaration"
                | "type_alias_declaration"
                | "enum_declaration"
                | "variable_declarator"
                | "internal_module"
        ) {
            if let Some(id) = n.child_by_field_name("name") {
                if text(id, code) == name {
                    return Some(id.start_byte());
                }
            }
        }
        let mut cursor = n.walk();
        for child in n.children(&mut cursor) {
            if matches!(
                child.kind(),
                "statement_block"
                    | "module"
                    | "internal_module"
                    | "ambient_declaration"
                    | "export_statement"
                    | "lexical_declaration"
                    | "variable_declaration"
                    | "program"
            ) {
                stack.push(child);
            }
        }
    }
    None
}

fn kind_for_byte(parsed: &Parsed, byte: usize) -> SymbolKind {
    let Some(node) = parsed.tree.root_node().descendant_for_byte_range(byte, byte) else {
        return SymbolKind::Identifier;
    };
    let Some(parent) = node.parent() else {
        return SymbolKind::Identifier;
    };
    match parent.kind() {
        "class_declaration" | "abstract_class_declaration" => SymbolKind::Class,
        "interface_declaration" => SymbolKind::Interface,
        "enum_declaration" => SymbolKind::Enum,
        "type_alias_declaration" => SymbolKind::Type,
        "function_declaration" | "function_signature" => SymbolKind::Function,
        "method_definition" | "method_signature" => SymbolKind::Method,
        "property_signature" | "public_field_definition" => SymbolKind::Field,
        "internal_module" | "module" => SymbolKind::Module,
        _ => SymbolKind::Identifier,
    }
}

fn resolve_export_in_file(
    file: &Path,
    query: &ExternalQuery,
    depth: usize,
    visited: &mut HashSet<(PathBuf, String)>,
) -> Option<(PathBuf, usize, SymbolKind)> {
    if depth > MAX_EXPORT_DEPTH {
        return None;
    }
    if matches!(query, ExternalQuery::Module) {
        return Some((file.to_path_buf(), 0, SymbolKind::Module));
    }

    let key_name = match query {
        ExternalQuery::Module => "".to_string(),
        ExternalQuery::Named(n) => n.clone(),
        ExternalQuery::Default => "default".to_string(),
        ExternalQuery::Member { container, member } => format!("{container}.{member}"),
    };
    if !visited.insert((file.to_path_buf(), key_name)) {
        return None;
    }

    let src = std::fs::read_to_string(file).ok()?;
    let rel_name = file.file_name()?.to_string_lossy();
    let parsed = parse::parse(&rel_name, &src)?;
    let code = parsed.code(&src);

    if let ExternalQuery::Member { container, member } = query {
        // First locate `container`, then look up `member` inside it.
        if let Some((c_file, c_byte, _)) = resolve_export_in_file(
            file,
            &ExternalQuery::Named(container.clone()),
            depth + 1,
            visited,
        ) {
            if let Ok(c_src) = std::fs::read_to_string(&c_file) {
                if let Some(c_rel) = c_file.file_name().map(|s| s.to_string_lossy()) {
                    if let Some(c_parsed) = parse::parse(&c_rel, &c_src) {
                        let c_code = c_parsed.code(&c_src);
                        if let Some(m_byte) =
                            find_member_in_decl(c_parsed.tree.root_node(), c_code, c_byte, member)
                        {
                            let kind = kind_for_byte(&c_parsed, m_byte);
                            return Some((c_file, m_byte, kind));
                        }
                    }
                }
            }
            return Some((c_file, c_byte, SymbolKind::Type));
        }
        return None;
    }

    let want_name = match query {
        ExternalQuery::Named(n) => n.as_str(),
        ExternalQuery::Default => "default",
        _ => return None,
    };

    if let Some(target) = parsed.module.exports.get(want_name) {
        match target {
            ExportTarget::Decl(byte) | ExportTarget::Expr(byte) => {
                return Some((file.to_path_buf(), *byte, kind_for_byte(&parsed, *byte)));
            }
            ExportTarget::Local(local) => {
                if let Some(byte) = find_ambient_decl(&parsed, code, local) {
                    return Some((file.to_path_buf(), byte, kind_for_byte(&parsed, byte)));
                }
                if let Some(imp) = parsed.module.imports.get(local) {
                    return follow_import_on_disk(file, imp, depth + 1, visited);
                }
            }
            ExportTarget::From { spec, name } => {
                if let Some(next_file) = resolve_spec_on_disk(file.parent()?, spec) {
                    let next_q = if name == "default" {
                        ExternalQuery::Default
                    } else {
                        ExternalQuery::Named(name.clone())
                    };
                    if let Some(hit) =
                        resolve_export_in_file(&next_file, &next_q, depth + 1, visited)
                    {
                        return Some(hit);
                    }
                }
            }
            ExportTarget::Namespace(spec) => {
                if let Some(next_file) = resolve_spec_on_disk(file.parent()?, spec) {
                    return Some((next_file, 0, SymbolKind::Module));
                }
            }
        }
    }

    // Re-export star chains (`export * from './sub'`).
    for spec in &parsed.module.stars {
        if let Some(next_file) = resolve_spec_on_disk(file.parent()?, spec) {
            if let Some(hit) = resolve_export_in_file(&next_file, query, depth + 1, visited) {
                return Some(hit);
            }
        }
    }

    // Fallback for ambient `.d.ts` files (`declare namespace ...` / `declare function ...`).
    if let Some(byte) = find_ambient_decl(&parsed, code, want_name) {
        return Some((file.to_path_buf(), byte, kind_for_byte(&parsed, byte)));
    }

    // For `default` on a namespace-style `.d.ts` (e.g. `export = React; declare namespace React`),
    // land at line 1 of the entry file rather than failing.
    if matches!(query, ExternalQuery::Default) {
        return Some((file.to_path_buf(), 0, SymbolKind::Module));
    }

    None
}

fn follow_import_on_disk(
    from_file: &Path,
    imp: &Import,
    depth: usize,
    visited: &mut HashSet<(PathBuf, String)>,
) -> Option<(PathBuf, usize, SymbolKind)> {
    let target_file = resolve_spec_on_disk(from_file.parent()?, &imp.spec)?;
    let query = match &imp.kind {
        ImportKind::Named(orig) => ExternalQuery::Named(orig.clone()),
        ImportKind::Default => ExternalQuery::Default,
        ImportKind::Namespace => ExternalQuery::Module,
    };
    resolve_export_in_file(&target_file, &query, depth, visited)
        .or_else(|| Some((target_file, 0, SymbolKind::Module)))
}

fn build_external_result(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    target_file: &Path,
    byte: usize,
    symbol_kind: SymbolKind,
    env: &DepEnv,
) -> Option<XrefResult> {
    let target_canon = target_file.canonicalize().ok()?;
    let (pkg_dir, pkg_name, actual_ver) = owning_package(&target_canon);
    let pkg_canon = pkg_dir.canonicalize().ok()?;
    if !env.is_allowed_dir(&pkg_canon) {
        return None;
    }
    let rel = target_canon
        .strip_prefix(&pkg_canon)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");

    let src = std::fs::read_to_string(&target_canon).ok()?;
    let (line, col) = crate::xref::js::position(&src, byte);
    let snippet = line_text(&src, line.saturating_sub(1) as usize);

    let pkg_display = pkg_name.as_deref().unwrap_or("dependency");
    let is_commit = matches!(origin, RepoRevision::Commit { .. });
    let expected = if is_commit {
        expected_version(repo, origin, repo_root, pkg_display)
    } else {
        None
    };
    let label = deps::format_dep_label(
        "dep",
        pkg_display,
        actual_ver.as_deref(),
        expected.as_deref(),
        is_commit,
        None,
    );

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
                path: pkg_canon.to_string_lossy().into_owned(),
            },
            origin: origin.clone(),
        }),
        source_label: Some(label),
    })
}

/// Resolve an external JS/TS package target from a project file (`from_rel` in `repo_root`)
/// into `node_modules` / `@types`.
pub fn resolve_project_external(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    from_rel: &str,
    spec: &str,
    query: &ExternalQuery,
) -> Option<XrefResult> {
    let env = DepEnv::from_process(repo_root);
    let from_dir = repo_root
        .join(from_rel)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| repo_root.to_path_buf());
    // If the commit's subfolder doesn't exist in the working tree, climb to an existing ancestor.
    let mut start_dir = from_dir.as_path();
    while !start_dir.is_dir() {
        start_dir = start_dir.parent().unwrap_or(repo_root);
        if start_dir == repo_root {
            break;
        }
    }

    let entry = resolve_spec_on_disk(start_dir, spec)?;
    let mut visited = HashSet::new();
    let (target_file, byte, kind) = resolve_export_in_file(&entry, query, 0, &mut visited)
        .or_else(|| Some((entry, 0, SymbolKind::Module)))?;
    build_external_result(repo, repo_root, origin, &target_file, byte, kind, &env)
}

/// Inspect a project file's AST at `node` to extract `(module_specifier, ExternalQuery)`
/// when project-internal resolution answered `Resolution::External`.
pub fn external_query_at_node<'a>(
    parsed: &'a Parsed,
    code: &'a str,
    node: Node<'a>,
) -> Option<(String, ExternalQuery)> {
    // 1. Cursor is directly on a module specifier string (`import ... from 'pkg'`).
    if matches!(node.kind(), "string_fragment" | "string") {
        let s = if node.kind() == "string" {
            node
        } else {
            node.parent()?
        };
        if is_import_or_export_source(s, code) {
            let spec = string_value(s, code).to_string();
            return Some((spec, ExternalQuery::Module));
        }
        return None;
    }

    let name = text(node, code);
    let parent = node.parent()?;

    // 2. Cursor is on an `import { orig as local } from 'pkg'` specifier.
    if parent.kind() == "import_specifier" {
        let local = parent.child_by_field_name("alias").unwrap_or(node);
        let local_name = text(local, code);
        if let Some(imp) = parsed.module.imports.get(local_name) {
            let q = match &imp.kind {
                ImportKind::Named(orig) => ExternalQuery::Named(orig.clone()),
                ImportKind::Default => ExternalQuery::Default,
                ImportKind::Namespace => ExternalQuery::Module,
            };
            return Some((imp.spec.clone(), q));
        }
    }

    // 3. Cursor is on a member expression (`ns.create`, `React.FC`, `store.getState`).
    if matches!(parent.kind(), "member_expression" | "nested_type_identifier" | "nested_identifier") {
        let is_rhs = parent
            .child_by_field_name("property")
            .or_else(|| parent.child_by_field_name("name"))
            .is_some_and(|n| n.id() == node.id())
            || (parent.kind() == "nested_type_identifier"
                && parent.child(parent.child_count().saturating_sub(1)).is_some_and(|n| n.id() == node.id()));
        if is_rhs {
            if let Some(obj) = parent
                .child_by_field_name("object")
                .or_else(|| parent.child_by_field_name("module"))
                .or_else(|| parent.child(0))
            {
                let obj_name = text(obj, code);
                if let Some(imp) = parsed.module.imports.get(obj_name) {
                    let q = match &imp.kind {
                        ImportKind::Namespace | ImportKind::Default => {
                            ExternalQuery::Named(name.to_string())
                        }
                        ImportKind::Named(orig) => ExternalQuery::Member {
                            container: orig.clone(),
                            member: name.to_string(),
                        },
                    };
                    return Some((imp.spec.clone(), q));
                }
                // Check if `obj_name` has a local type annotation naming an imported type.
                if let Some(type_name) = find_declared_type_name(parsed.tree.root_node(), code, obj_name, node.start_byte()) {
                    if let Some(imp) = parsed.module.imports.get(&type_name) {
                        let container = match &imp.kind {
                            ImportKind::Named(orig) => orig.clone(),
                            _ => type_name,
                        };
                        return Some((
                            imp.spec.clone(),
                            ExternalQuery::Member {
                                container,
                                member: name.to_string(),
                            },
                        ));
                    }
                }
            }
        }
    }

    // 4. Cursor is on an identifier/type_identifier/jsx element bound by an import.
    if let Some(imp) = parsed.module.imports.get(name) {
        let q = match &imp.kind {
            ImportKind::Named(orig) => ExternalQuery::Named(orig.clone()),
            ImportKind::Default => ExternalQuery::Default,
            ImportKind::Namespace => ExternalQuery::Module,
        };
        return Some((imp.spec.clone(), q));
    }

    // 5. Re-export specifier `export { foo } from 'pkg'`.
    if parent.kind() == "export_specifier" {
        if let Some(exp_stmt) = ancestor_of_kind(parent, "export_statement") {
            if let Some(src) = exp_stmt.child_by_field_name("source") {
                let spec = string_value(src, code).to_string();
                let orig = parent
                    .child_by_field_name("name")
                    .map(|n| text(n, code).to_string())
                    .unwrap_or_else(|| name.to_string());
                let q = if orig == "default" {
                    ExternalQuery::Default
                } else {
                    ExternalQuery::Named(orig)
                };
                return Some((spec, q));
            }
        }
    }

    None
}

fn ancestor_of_kind<'a>(mut node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    while let Some(p) = node.parent() {
        if p.kind() == kind {
            return Some(p);
        }
        node = p;
    }
    None
}

fn is_import_or_export_source(s: Node, code: &str) -> bool {
    let Some(p) = s.parent() else {
        return false;
    };
    if matches!(p.kind(), "import_statement" | "export_statement" | "external_module_reference") {
        return p.child_by_field_name("source").is_some_and(|n| n.id() == s.id())
            || p.kind() == "external_module_reference";
    }
    if p.kind() == "arguments" {
        if let Some(call) = p.parent().filter(|c| c.kind() == "call_expression") {
            if let Some(func) = call.child_by_field_name("function") {
                return matches!(text(func, code), "require" | "import");
            }
        }
    }
    false
}

/// Simple type-annotation lookup for a local binding (`const x: Store = ...` or `function f(x: Store)`).
fn find_declared_type_name(root: Node, code: &str, binding: &str, before_byte: usize) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.start_byte() > before_byte {
            continue;
        }
        if matches!(
            n.kind(),
            "variable_declarator" | "required_parameter" | "optional_parameter"
        ) {
            let name_node = n
                .child_by_field_name("name")
                .or_else(|| n.child_by_field_name("pattern"));
            if let Some(id) = name_node {
                if text(id, code) == binding {
                    if let Some(ty) = n.child_by_field_name("type") {
                        if let Some(tn) = first_type_identifier(ty, code) {
                            if best.as_ref().is_none_or(|(b, _)| id.start_byte() >= *b) {
                                best = Some((id.start_byte(), tn));
                            }
                        }
                    }
                }
            }
        }
        let mut cursor = n.walk();
        for child in n.children(&mut cursor) {
            stack.push(child);
        }
    }
    best.map(|(_, t)| t)
}

fn first_type_identifier(node: Node, code: &str) -> Option<String> {
    if node.kind() == "type_identifier" {
        return Some(text(node, code).to_string());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(t) = first_type_identifier(child, code) {
            return Some(t);
        }
    }
    None
}

/// Resolve `M-.` when the user is already viewing an external JS/TS dependency buffer.
pub fn find_definition_in_external(
    repo: &Repository,
    repo_root: &Path,
    ext_root: &ExternalRoot,
    origin: &RepoRevision,
    symbol: &SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    let ExternalRoot::Dir { path } = ext_root else {
        return Ok(Vec::new());
    };
    let env = DepEnv::from_process(repo_root);
    let src = deps::read_external_text_with_env(ext_root, &symbol.file, None, &env)?;
    let Some(parsed) = parse::parse(&symbol.file, &src) else {
        return Ok(Vec::new());
    };
    let code = parsed.code(&src);
    let Some(byte) = crate::xref::js::byte_at(&src, symbol.line, symbol.col) else {
        return Ok(Vec::new());
    };
    let Some(node) = parsed.tree.root_node().descendant_for_byte_range(byte, byte) else {
        return Ok(Vec::new());
    };
    let current_abs = Path::new(path).join(&symbol.file);
    let current_dir = current_abs.parent().unwrap_or_else(|| Path::new(path));

    // 1. Check import/export/module specifier jumps first.
    if let Some((spec, query)) = external_query_at_node(&parsed, code, node) {
        if let Some(target_file) = resolve_spec_on_disk(current_dir, &spec) {
            let mut visited = HashSet::new();
            let (final_file, target_byte, kind) =
                resolve_export_in_file(&target_file, &query, 0, &mut visited)
                    .unwrap_or((target_file, 0, SymbolKind::Module));
            if let Some(res) =
                build_external_result(repo, repo_root, origin, &final_file, target_byte, kind, &env)
            {
                return Ok(vec![res]);
            }
        }
    }

    let name = text(node, code);
    // 2. Local scope binding inside this dependency file.
    let (val_space, type_space) = scope::spaces(node);
    let space = if type_space && !val_space {
        scope::Space::Type
    } else {
        scope::Space::Value
    };
    if let Some(local_node) = scope::find_local(node, code, name, space) {
        let local_byte = local_node.start_byte();
        if let Some(res) = build_external_result(
            repo,
            repo_root,
            origin,
            &current_abs,
            local_byte,
            kind_for_byte(&parsed, local_byte),
            &env,
        ) {
            return Ok(vec![res]);
        }
    }

    // 3. Top-level / ambient declaration in the same file.
    if let Some(decl_byte) = find_ambient_decl(&parsed, code, name) {
        if let Some(res) = build_external_result(
            repo,
            repo_root,
            origin,
            &current_abs,
            decl_byte,
            kind_for_byte(&parsed, decl_byte),
            &env,
        ) {
            return Ok(vec![res]);
        }
    }

    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestRepo;
    use crate::xref;

    #[test]
    fn resolves_js_ts_dependencies_exports_types_reexports_and_intra_dep_jumps() {
        let _lock = xref::TEST_LOCK.lock().unwrap();
        let f = TestRepo::new();
        f.write(
            "package.json",
            r#"{"name":"app","dependencies":{"zustand":"^5.0.0","plain-lib":"1.0.0"}}"#,
        );
        f.write(
            "src/store.ts",
            "import { create as mk, StoreApi } from 'zustand';\nimport { helper } from 'plain-lib';\nconst s: StoreApi = mk();\ns.getState();\nhelper();\n",
        );

        // `zustand` with `exports` map pointing to `.d.ts` + re-export chain to `./vanilla.d.ts`
        f.write(
            "node_modules/zustand/package.json",
            r#"{"name":"zustand","version":"5.0.0","exports":{".":{"types":"./index.d.ts","default":"./index.js"}}}"#,
        );
        f.write(
            "node_modules/zustand/index.d.ts",
            "export { create } from './react.js';\nexport * from './vanilla.js';\n",
        );
        f.write(
            "node_modules/zustand/react.d.ts",
            "import type { StoreApi } from './vanilla.js';\nexport declare function create<T>(): StoreApi<T>;\n",
        );
        f.write(
            "node_modules/zustand/vanilla.d.ts",
            "export interface StoreApi<T> {\n  getState(): T;\n}\n",
        );

        // `plain-lib` has only JS, while `@types/plain-lib` provides `.d.ts`
        f.write(
            "node_modules/plain-lib/package.json",
            r#"{"name":"plain-lib","version":"1.0.0","main":"index.js"}"#,
        );
        f.write(
            "node_modules/plain-lib/index.js",
            "export function helper() { return 1; }\n",
        );
        f.write(
            "node_modules/@types/plain-lib/package.json",
            r#"{"name":"@types/plain-lib","version":"1.0.2","types":"index.d.ts"}"#,
        );
        f.write(
            "node_modules/@types/plain-lib/index.d.ts",
            "export declare function helper(): number;\n",
        );

        let files = crate::fuzzy::repo_files(&f.repo, &ProjectSource::Worktree).unwrap();
        xref::build_index(&f.repo, f.path(), &ProjectSource::Worktree, &files).unwrap();

        // 1. Renamed import usage `mk()` -> follows re-export to `react.d.ts:2`
        let sym = xref::symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/store.ts", 3, 20)
            .unwrap()
            .unwrap();
        assert_eq!(sym.name, "mk");
        let defs = xref::find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym).unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].file, "react.d.ts");
        assert_eq!(defs[0].line, 2);
        assert_eq!(defs[0].source_label.as_deref(), Some("dep: zustand@5.0.0"));
        assert!(matches!(defs[0].source, Some(ProjectSource::External { .. })));

        // 2. Member access `s.getState()` -> follows `StoreApi` into `vanilla.d.ts:2`
        let sym_m = xref::symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/store.ts", 4, 2)
            .unwrap()
            .unwrap();
        let defs_m = xref::find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_m).unwrap();
        assert_eq!(defs_m.len(), 1);
        assert_eq!(defs_m[0].file, "vanilla.d.ts");
        assert_eq!(defs_m[0].line, 2);

        // 3. `@types/plain-lib` preferred over JS-only `plain-lib`
        let sym_h = xref::symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/store.ts", 5, 0)
            .unwrap()
            .unwrap();
        let defs_h = xref::find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_h).unwrap();
        assert_eq!(defs_h.len(), 1);
        assert_eq!(defs_h[0].file, "index.d.ts");
        assert_eq!(defs_h[0].source_label.as_deref(), Some("dep: @types/plain-lib@1.0.2"));

        // 4. Module specifier `'zustand'` -> opens `index.d.ts:1`
        let sym_mod = xref::symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/store.ts", 1, 41)
            .unwrap()
            .unwrap();
        let defs_mod = xref::find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_mod).unwrap();
        assert_eq!(defs_mod.len(), 1);
        assert_eq!(defs_mod[0].file, "index.d.ts");
        assert_eq!(defs_mod[0].line, 1);

        // 5. Intra-dependency jump from inside `react.d.ts` (`StoreApi` -> `vanilla.d.ts:1`)
        let react_source = defs[0].source.clone().unwrap();
        let inner_sym = xref::symbol_at(&f.repo, f.path(), &react_source, "react.d.ts", 2, 38)
            .unwrap()
            .unwrap();
        assert_eq!(inner_sym.name, "StoreApi");
        let inner_defs = xref::find_definition(&f.repo, f.path(), &react_source, &files, &inner_sym).unwrap();
        assert_eq!(inner_defs.len(), 1);
        assert_eq!(inner_defs[0].file, "vanilla.d.ts");
        assert_eq!(inner_defs[0].line, 1);
    }

    #[test]
    fn commit_mode_labels_version_mismatch_when_local_node_modules_differs() {
        let _lock = xref::TEST_LOCK.lock().unwrap();
        let f = TestRepo::new();
        f.write(
            "package.json",
            r#"{"name":"app","dependencies":{"zustand":"^5.0.0"}}"#,
        );
        f.write(
            "package-lock.json",
            r#"{"packages":{"node_modules/zustand":{"version":"5.0.0"}}}"#,
        );
        f.write("src/a.ts", "import { create } from 'zustand';\ncreate();\n");
        let oid = f.commit("wants zustand 5.0.0");

        // On disk, working tree has zustand@4.5.0 installed.
        f.write(
            "node_modules/zustand/package.json",
            r#"{"name":"zustand","version":"4.5.0","types":"index.d.ts"}"#,
        );
        f.write(
            "node_modules/zustand/index.d.ts",
            "export declare function create(): void;\n",
        );

        let commit_src = ProjectSource::Commit { oid };
        let files = crate::fuzzy::repo_files(&f.repo, &commit_src).unwrap();
        xref::build_index(&f.repo, f.path(), &commit_src, &files).unwrap();
        let sym = xref::symbol_at(&f.repo, f.path(), &commit_src, "src/a.ts", 2, 0)
            .unwrap()
            .unwrap();
        let defs = xref::find_definition(&f.repo, f.path(), &commit_src, &files, &sym).unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(
            defs[0].source_label.as_deref(),
            Some("dep: zustand@4.5.0 (local; commit wants 5.0.0)")
        );
    }
}
