//! Python external dependency go-to-definition (`.venv` / `site-packages` / stdlib,
//! `requirements.txt` / `pyproject.toml` / `uv.lock` / `poetry.lock`, `.py` & `.pyi`,
//! `__init__.py` re-export chains, and intra-package navigation).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use git2::Repository;
use tree_sitter::{Node, Parser};

use crate::deps::{self, DepEnv};
use crate::error::AppResult;
use crate::revision::{self, ExternalRoot, ProjectSource, RepoRevision};
use crate::xref::{line_text, row_start, utf16_to_byte, SymbolKind, SymbolRef, XrefKind, XrefResult};

const MAX_REEXPORT_DEPTH: usize = 16;

#[derive(Debug, Clone)]
pub struct PyImport {
    /// Target module path (dotted, e.g. `"requests.api"`, or relative `".api"`).
    pub module: String,
    /// Relative dot count (`0` for absolute, `1` for `.`, `2` for `..`).
    pub level: usize,
    /// Original symbol name imported (`None` for `import pkg` / `import pkg.sub as s`).
    pub orig_name: Option<String>,
}

pub(crate) fn python_parser() -> Option<Parser> {
    let mut p = Parser::new();
    p.set_language(&tree_sitter_python::LANGUAGE.into()).ok()?;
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

fn normalize_pep503(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace(['_', '.'], "-")
}

/// Extract expected package versions from `origin`'s lockfiles / manifests.
pub fn expected_python_versions(
    repo: &Repository,
    origin: &RepoRevision,
    repo_root: &Path,
) -> HashMap<String, String> {
    let src = origin.clone().into_project_source();
    let mut versions = HashMap::new();

    // 1. Lockfiles (`uv.lock`, `poetry.lock`) have exact pinned versions.
    for lock in ["uv.lock", "poetry.lock"] {
        if let Ok(text) = revision::read_file(repo, &src, repo_root, lock) {
            parse_python_lock(&text, &mut versions);
        }
    }
    // 2. `requirements.txt`
    if let Ok(text) = revision::read_file(repo, &src, repo_root, "requirements.txt") {
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with('-') {
                continue;
            }
            if let Some((pkg, ver)) = split_req_spec(line) {
                versions.entry(normalize_pep503(pkg)).or_insert(ver);
            }
        }
    }
    // 3. `pyproject.toml`
    if let Ok(text) = revision::read_file(repo, &src, repo_root, "pyproject.toml") {
        parse_pyproject_deps(&text, &mut versions);
    }
    versions
}

fn parse_python_lock(text: &str, out: &mut HashMap<String, String>) {
    let mut name: Option<String> = None;
    let mut ver: Option<String> = None;
    let flush = |n: &mut Option<String>, v: &mut Option<String>, out: &mut HashMap<String, String>| {
        if let (Some(nm), Some(vr)) = (n.take(), v.take()) {
            out.entry(normalize_pep503(&nm)).or_insert(vr);
        } else {
            *n = None;
            *v = None;
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line == "[[package]]" {
            flush(&mut name, &mut ver, out);
            continue;
        }
        if let Some(r) = line.strip_prefix("name = ") {
            name = Some(r.trim_matches('"').trim_matches('\'').to_string());
        } else if let Some(r) = line.strip_prefix("version = ") {
            ver = Some(r.trim_matches('"').trim_matches('\'').to_string());
        }
    }
    flush(&mut name, &mut ver, out);
}

fn split_req_spec(spec: &str) -> Option<(&str, String)> {
    let spec = spec.split(';').next()?.trim();
    for op in ["==", ">=", "<=", "~=", "!="] {
        if let Some((pkg, rest)) = spec.split_once(op) {
            let pkg_clean = pkg.split('[').next().unwrap_or(pkg).trim();
            let ver = rest.split(',').next().unwrap_or(rest).trim();
            if !pkg_clean.is_empty() && !ver.is_empty() {
                let formatted = if op == "==" {
                    ver.to_string()
                } else {
                    format!("{op}{ver}")
                };
                return Some((pkg_clean, formatted));
            }
        }
    }
    None
}

fn parse_pyproject_deps(text: &str, out: &mut HashMap<String, String>) {
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(quoted) = line
            .strip_prefix('"')
            .and_then(|s| s.split('"').next())
            .or_else(|| line.strip_prefix('\'').and_then(|s| s.split('\'').next()))
        {
            if let Some((pkg, ver)) = split_req_spec(quoted) {
                out.entry(normalize_pep503(pkg)).or_insert(ver);
            }
        }
    }
}

/// Extract Python imports from a file: `local_name -> PyImport`.
pub(crate) fn collect_python_imports(root: Node, src: &str) -> HashMap<String, PyImport> {
    let mut out = HashMap::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "import_statement" => {
                let mut c = n.walk();
                for ch in n.children(&mut c) {
                    if ch.kind() == "dotted_name" {
                        let mod_name = src[ch.byte_range()].to_string();
                        let top = mod_name.split('.').next().unwrap_or(&mod_name).to_string();
                        out.insert(
                            top,
                            PyImport {
                                module: mod_name,
                                level: 0,
                                orig_name: None,
                            },
                        );
                    } else if ch.kind() == "aliased_import" {
                        if let (Some(name_n), Some(alias_n)) = (
                            ch.child_by_field_name("name"),
                            ch.child_by_field_name("alias"),
                        ) {
                            let mod_name = src[name_n.byte_range()].to_string();
                            let alias = src[alias_n.byte_range()].to_string();
                            out.insert(
                                alias,
                                PyImport {
                                    module: mod_name,
                                    level: 0,
                                    orig_name: None,
                                },
                            );
                        }
                    }
                }
            }
            "import_from_statement" => {
                let (level, module) = match n.child_by_field_name("module_name") {
                    Some(m) if m.kind() == "relative_import" => {
                        let raw = &src[m.byte_range()];
                        let dots = raw.bytes().take_while(|&b| b == b'.').count();
                        let rest = raw[dots..].trim().to_string();
                        (dots, rest)
                    }
                    Some(m) => (0, src[m.byte_range()].to_string()),
                    None => (0, String::new()),
                };
                let mut c = n.walk();
                for ch in n.children_by_field_name("name", &mut c) {
                    if ch.kind() == "aliased_import" {
                        if let (Some(name_n), Some(alias_n)) = (
                            ch.child_by_field_name("name"),
                            ch.child_by_field_name("alias"),
                        ) {
                            let orig = src[name_n.byte_range()].to_string();
                            let alias = src[alias_n.byte_range()].to_string();
                            out.insert(
                                alias,
                                PyImport {
                                    module: module.clone(),
                                    level,
                                    orig_name: Some(orig),
                                },
                            );
                        }
                    } else if ch.kind() == "dotted_name" || ch.kind() == "identifier" {
                        let orig = src[ch.byte_range()].to_string();
                        out.insert(
                            orig.clone(),
                            PyImport {
                                module: module.clone(),
                                level,
                                orig_name: Some(orig),
                            },
                        );
                    }
                }
            }
            _ => {
                // Only inspect top-level / module blocks (and `if TYPE_CHECKING:` blocks).
                if matches!(
                    n.kind(),
                    "module" | "if_statement" | "block" | "try_statement"
                ) {
                    let mut c = n.walk();
                    for ch in n.children(&mut c) {
                        stack.push(ch);
                    }
                }
            }
        }
    }
    out
}

/// Find a top-level class/function/assignment (or class method/attribute when `member` is `Some`)
/// in a Python source file.
pub(crate) fn find_decl_in_python_file(
    src: &str,
    want: &str,
    member: Option<&str>,
) -> Option<(usize, SymbolKind)> {
    let mut parser = python_parser()?;
    let tree = parser.parse(src, None)?;
    find_decl_in_py_block(tree.root_node(), src, want, member)
}

fn unwrap_decorated(node: Node) -> Node {
    if node.kind() == "decorated_definition" {
        node.child_by_field_name("definition").unwrap_or(node)
    } else {
        node
    }
}

fn find_decl_in_py_block(
    block: Node,
    src: &str,
    want: &str,
    member: Option<&str>,
) -> Option<(usize, SymbolKind)> {
    let mut c = block.walk();
    for raw_ch in block.children(&mut c) {
        let ch = unwrap_decorated(raw_ch);
        if let Some(m) = member {
            if ch.kind() == "class_definition"
                && ch
                    .child_by_field_name("name")
                    .is_some_and(|n| &src[n.byte_range()] == want)
            {
                if let Some(body) = ch.child_by_field_name("body") {
                    if let Some((b, mut k)) = find_decl_in_py_block(body, src, m, None) {
                        if k == SymbolKind::Function {
                            k = SymbolKind::Method;
                        }
                        return Some((b, k));
                    }
                }
            }
            continue;
        }
        match ch.kind() {
            "class_definition" => {
                if let Some(n) = ch.child_by_field_name("name") {
                    if &src[n.byte_range()] == want {
                        return Some((n.start_byte(), SymbolKind::Class));
                    }
                }
            }
            "function_definition" => {
                if let Some(n) = ch.child_by_field_name("name") {
                    if &src[n.byte_range()] == want {
                        return Some((n.start_byte(), SymbolKind::Function));
                    }
                }
            }
            "expression_statement" => {
                if let Some(assign) = ch.named_child(0).filter(|a| a.kind() == "assignment") {
                    if let Some(lhs) = assign.child_by_field_name("left") {
                        if lhs.kind() == "identifier" && &src[lhs.byte_range()] == want {
                            return Some((lhs.start_byte(), SymbolKind::Field));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// Probe a Python module path (`"requests.sessions"`) inside `root_dir`, preferring `.py`
/// implementations over `.pyi` stubs.
fn probe_py_module(root_dir: &Path, module: &str) -> Option<PathBuf> {
    let rel_path = module.replace('.', "/");
    let base = root_dir.join(&rel_path);
    let candidates = [
        base.with_extension("py"),
        base.join("__init__.py"),
        base.with_extension("pyi"),
        base.join("__init__.pyi"),
    ];
    for c in candidates {
        if c.is_file() {
            return c.canonicalize().ok().or(Some(c));
        }
    }
    None
}

fn probe_relative_py_module(from_file: &Path, level: usize, module: &str) -> Option<PathBuf> {
    let mut dir = from_file.parent()?;
    // `level == 1` (`from . import x`) stays in the package dir; each extra dot climbs one parent.
    for _ in 1..level {
        dir = dir.parent()?;
    }
    if module.is_empty() {
        for init in ["__init__.py", "__init__.pyi"] {
            let p = dir.join(init);
            if p.is_file() {
                return p.canonicalize().ok().or(Some(p));
            }
        }
        return None;
    }
    probe_py_module(dir, module)
}

/// Inspect `<root>/<pkg>-<ver>.dist-info/METADATA` to get `(dist_name, version)` for a
/// top-level import package inside a `site-packages` root.
fn installed_dist_version(root_dir: &Path, top_pkg: &str) -> (String, Option<String>) {
    let want_norm = normalize_pep503(top_pkg);
    if let Ok(entries) = std::fs::read_dir(root_dir) {
        for e in entries.flatten() {
            let fname = e.file_name().to_string_lossy().into_owned();
            let Some(stem) = fname.strip_suffix(".dist-info") else {
                continue;
            };
            if let Some((dist_name, dist_ver)) = stem.rsplit_once('-') {
                if normalize_pep503(dist_name) == want_norm {
                    return (dist_name.to_string(), Some(dist_ver.to_string()));
                }
            }
        }
    }
    (top_pkg.to_string(), None)
}

fn is_site_packages_root(root_dir: &Path) -> bool {
    let s = root_dir.to_string_lossy();
    s.contains("site-packages") || s.contains("dist-packages")
}

/// Follow a symbol inside a Python file, recursively traversing re-exports (`from .sub import X`).
fn resolve_symbol_in_py_file(
    root_dir: &Path,
    file: &Path,
    want: Option<&str>,
    member: Option<&str>,
    env: &DepEnv,
    depth: usize,
    visited: &mut HashSet<(PathBuf, String)>,
) -> Option<(PathBuf, PathBuf, usize, SymbolKind)> {
    if depth > MAX_REEXPORT_DEPTH {
        return None;
    }
    let Some(symbol) = want else {
        return Some((root_dir.to_path_buf(), file.to_path_buf(), 0, SymbolKind::Module));
    };
    let key = format!("{symbol}:{}", member.unwrap_or(""));
    if !visited.insert((file.to_path_buf(), key)) {
        return None;
    }

    let src = std::fs::read_to_string(file).ok()?;
    if let Some((b, k)) = find_decl_in_python_file(&src, symbol, member) {
        return Some((root_dir.to_path_buf(), file.to_path_buf(), b, k));
    }
    // Check if `symbol` is a submodule of this package (`requests/__init__.py` -> `requests/sessions.py`).
    if file
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "__init__.py" || n == "__init__.pyi")
    {
        if let Some(dir) = file.parent() {
            if let Some(sub) = probe_py_module(dir, symbol) {
                if let Some(m) = member {
                    return resolve_symbol_in_py_file(
                        root_dir,
                        &sub,
                        Some(m),
                        None,
                        env,
                        depth + 1,
                        visited,
                    );
                }
                return Some((root_dir.to_path_buf(), sub, 0, SymbolKind::Module));
            }
        }
    }

    // Follow re-exports (`from .api import get`, `from .models import Response`).
    let mut parser = python_parser()?;
    let tree = parser.parse(&src, None)?;
    let imports = collect_python_imports(tree.root_node(), &src);
    if let Some(imp) = imports.get(symbol) {
        let next = if imp.level > 0 {
            probe_relative_py_module(file, imp.level, &imp.module)
                .map(|f| (root_dir.to_path_buf(), f))
                .or_else(|| {
                    // `from . import sessions` where `sessions` is a sibling module
                    if imp.module.is_empty() {
                        imp.orig_name.as_deref().and_then(|n| {
                            probe_relative_py_module(file, imp.level, n)
                                .map(|f| (root_dir.to_path_buf(), f))
                        })
                    } else {
                        None
                    }
                })
        } else {
            locate_py_in_roots(&imp.module, env)
        };
        if let Some((next_root, next_file)) = next {
            let next_want = if imp.module.is_empty() && imp.level > 0 {
                member
            } else {
                imp.orig_name.as_deref()
            };
            let next_member = if imp.module.is_empty() && imp.level > 0 {
                None
            } else {
                member
            };
            if let Some(hit) = resolve_symbol_in_py_file(
                &next_root,
                &next_file,
                next_want,
                next_member,
                env,
                depth + 1,
                visited,
            ) {
                return Some(hit);
            }
        }
    }

    // Fallback: if looking for a member and class exists here, land on class.
    if member.is_some() {
        if let Some((b, k)) = find_decl_in_python_file(&src, symbol, None) {
            return Some((root_dir.to_path_buf(), file.to_path_buf(), b, k));
        }
    }
    None
}

fn locate_py_in_roots(module: &str, env: &DepEnv) -> Option<(PathBuf, PathBuf)> {
    for root in &env.python_roots {
        if !root.is_dir() {
            continue;
        }
        if let Some(file) = probe_py_module(root, module) {
            let root_canon = root.canonicalize().unwrap_or_else(|_| root.clone());
            return Some((root_canon, file));
        }
    }
    None
}

fn build_python_external_result(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    root_dir: &Path,
    target_file: &Path,
    top_pkg: &str,
    byte: usize,
    symbol_kind: SymbolKind,
    env: &DepEnv,
) -> Option<XrefResult> {
    let target_canon = target_file.canonicalize().ok()?;
    let root_canon = root_dir.canonicalize().ok()?;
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

    let label = if is_site_packages_root(&root_canon) {
        let (dist_name, actual_ver) = installed_dist_version(&root_canon, top_pkg);
        let is_commit = matches!(origin, RepoRevision::Commit { .. });
        let expected = if is_commit {
            let map = expected_python_versions(repo, origin, repo_root);
            map.get(&normalize_pep503(&dist_name))
                .or_else(|| map.get(&normalize_pep503(top_pkg)))
                .cloned()
        } else {
            None
        };
        deps::format_dep_label(
            "dep",
            &dist_name,
            actual_ver.as_deref(),
            expected.as_deref(),
            is_commit,
            None,
        )
    } else {
        "stdlib: python".to_string()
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

/// Resolve an external Python module & symbol/member against `.venv` / `site-packages` / stdlib.
pub fn resolve_project_external(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    module: &str,
    want: Option<&str>,
    member: Option<&str>,
) -> Option<XrefResult> {
    let env = DepEnv::from_process(repo_root);
    resolve_project_external_with_env(repo, repo_root, origin, module, want, member, &env)
}

pub fn resolve_project_external_with_env(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    module: &str,
    want: Option<&str>,
    member: Option<&str>,
    env: &DepEnv,
) -> Option<XrefResult> {
    let top_pkg = module.split('.').next().unwrap_or(module);
    // Try `module.want` as a direct submodule first when `want` is given and `member` is None.
    let (root_dir, entry_file, eff_want, eff_member) =
        if let Some((r, f)) = locate_py_in_roots(module, env) {
            (r, f, want, member)
        } else if let Some(w) = want {
            let combined = format!("{module}.{w}");
            let (r, f) = locate_py_in_roots(&combined, env)?;
            (r, f, member, None)
        } else {
            return None;
        };

    let mut visited = HashSet::new();
    let (final_root, final_file, byte, kind) = resolve_symbol_in_py_file(
        &root_dir,
        &entry_file,
        eff_want,
        eff_member,
        env,
        0,
        &mut visited,
    )
    .unwrap_or((root_dir, entry_file, 0, SymbolKind::Module));

    build_python_external_result(
        repo,
        repo_root,
        origin,
        &final_root,
        &final_file,
        top_pkg,
        byte,
        kind,
        env,
    )
}

/// Resolve `M-.` when already viewing an external Python library/stdlib file.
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
    let Some(mut parser) = python_parser() else {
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
    let current_abs = root_dir.join(&symbol.file);
    let top_pkg = symbol.file.split('/').next().unwrap_or(&symbol.file);

    // 1. Same-file declaration.
    if let Some((b, k)) = find_decl_in_python_file(&src, name, None) {
        if let Some(res) = build_python_external_result(
            repo,
            repo_root,
            origin,
            &root_dir,
            &current_abs,
            top_pkg,
            b,
            k,
            env,
        ) {
            return Ok(vec![res]);
        }
    }

    // 2. Imported symbol (relative or absolute).
    let imports = collect_python_imports(tree.root_node(), &src);
    if let Some(imp) = imports.get(name) {
        if imp.level > 0 {
            if let Some(target_file) = probe_relative_py_module(&current_abs, imp.level, &imp.module) {
                let mut visited = HashSet::new();
                let (fr, ff, fb, fk) = resolve_symbol_in_py_file(
                    &root_dir,
                    &target_file,
                    imp.orig_name.as_deref(),
                    None,
                    env,
                    0,
                    &mut visited,
                )
                .unwrap_or((root_dir.clone(), target_file, 0, SymbolKind::Module));
                if let Some(res) = build_python_external_result(
                    repo, repo_root, origin, &fr, &ff, top_pkg, fb, fk, env,
                ) {
                    return Ok(vec![res]);
                }
            }
        } else if let Some(res) = resolve_project_external_with_env(
            repo,
            repo_root,
            origin,
            &imp.module,
            imp.orig_name.as_deref(),
            None,
            env,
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

    #[test]
    fn resolves_venv_packages_reexports_stdlib_and_commit_version_mismatch() {
        let f = TestRepo::new();
        f.write("requirements.txt", "requests==2.32.3\n");
        let oid = f.commit("wants requests 2.32.3");

        let venv = tempfile::tempdir().unwrap();
        let site = venv.path().join("lib/python3.12/site-packages");
        std::fs::create_dir_all(site.join("requests")).unwrap();
        std::fs::create_dir_all(site.join("requests-2.31.0.dist-info")).unwrap();
        std::fs::write(
            site.join("requests/__init__.py"),
            "from .api import get\nfrom .sessions import Session\n",
        )
        .unwrap();
        std::fs::write(
            site.join("requests/api.py"),
            "from .sessions import Session\ndef get(url):\n    return Session().request('GET', url)\n",
        )
        .unwrap();
        std::fs::write(
            site.join("requests/sessions.py"),
            "class Session:\n    def request(self, method, url):\n        pass\n",
        )
        .unwrap();

        let stdlib = tempfile::tempdir().unwrap();
        std::fs::write(
            stdlib.path().join("json.py"),
            "def loads(s):\n    return s\n",
        )
        .unwrap();

        let mut env = DepEnv::empty_for_test(f.path());
        env.python_roots = vec![site.clone(), stdlib.path().to_path_buf()];

        // 1. Re-export `from requests import get` -> `requests/api.py:2` with commit version mismatch label
        let hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Commit { oid: oid.clone() },
            "requests",
            Some("get"),
            None,
            &env,
        )
        .unwrap();
        assert_eq!(hit.file, "requests/api.py");
        assert_eq!(hit.line, 2);
        assert_eq!(
            hit.source_label.as_deref(),
            Some("dep: requests@2.31.0 (local; commit wants 2.32.3)")
        );

        // 2. Method on re-exported class `Session.request` -> `requests/sessions.py:2`
        let hit_m = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Worktree,
            "requests",
            Some("Session"),
            Some("request"),
            &env,
        )
        .unwrap();
        assert_eq!(hit_m.file, "requests/sessions.py");
        assert_eq!(hit_m.line, 2);
        assert_eq!(hit_m.source_label.as_deref(), Some("dep: requests@2.31.0"));

        // 3. Stdlib `json.loads`
        let std_hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Worktree,
            "json",
            Some("loads"),
            None,
            &env,
        )
        .unwrap();
        assert_eq!(std_hit.file, "json.py");
        assert_eq!(std_hit.line, 1);
        assert_eq!(std_hit.source_label.as_deref(), Some("stdlib: python"));

        // 4. Intra-package relative import jump from `requests/api.py` (`Session` -> `requests/sessions.py:1`)
        let ProjectSource::External { root, origin } = hit.source.unwrap() else {
            panic!("expected external source");
        };
        let sym = SymbolRef {
            name: "Session".into(),
            kind: SymbolKind::Identifier,
            file: "requests/api.py".into(),
            line: 3,
            col: 11,
        };
        let inner =
            find_definition_in_external_with_env(&f.repo, f.path(), &root, &origin, &sym, &env)
                .unwrap();
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].file, "requests/sessions.py");
        assert_eq!(inner[0].line, 1);
    }
}
