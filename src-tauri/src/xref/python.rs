//! Python cross-references: project-internal definitions/references/occurrences plus
//! external package & stdlib go-to-definition via [`crate::deps::python`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use git2::Repository;
use tree_sitter::{Node, Tree};

use super::{
    line_text, rank, row_start, utf16_to_byte, IndexStats, Occurrences, Span, SymbolKind,
    SymbolRef, XrefKind, XrefResult,
};
use crate::deps::python::{
    byte_to_line_col, collect_python_imports, find_decl_in_python_file, python_parser,
    resolve_project_external, PyImport,
};
use crate::error::{AppError, AppResult};
use crate::revision::{self, ProjectSource};

pub const EXTENSIONS: &[&str] = &["py", "pyi"];

struct PyFile {
    rel: String,
    source: String,
    tree: Tree,
    imports: HashMap<String, PyImport>,
}

struct PyIndex {
    root: PathBuf,
    source: ProjectSource,
    files: Vec<PyFile>,
    file_index: HashMap<String, usize>,
    by_name: HashMap<String, Vec<(usize, usize, SymbolKind)>>,
}

static INDEX: Mutex<Option<PyIndex>> = Mutex::new(None);

fn is_python(rel: &str) -> bool {
    rel.ends_with(".py") || rel.ends_with(".pyi")
}

impl PyIndex {
    fn build(
        repo: &Repository,
        root: &Path,
        source: &ProjectSource,
        rel_files: &[String],
    ) -> AppResult<Self> {
        let mut parser = python_parser()
            .ok_or_else(|| AppError::TreeSitter("failed to load Python grammar".into()))?;
        let mut files = Vec::new();
        let mut file_index = HashMap::new();
        let mut by_name: HashMap<String, Vec<(usize, usize, SymbolKind)>> = HashMap::new();

        for rel in rel_files {
            if !is_python(rel) {
                continue;
            }
            let Ok(text) = revision::read_file(repo, source, root, rel) else {
                continue;
            };
            let Some(tree) = parser.parse(&text, None) else {
                continue;
            };
            let fi = files.len();
            let imports = collect_python_imports(tree.root_node(), &text);
            let mut decls = Vec::new();
            collect_py_decls(tree.root_node(), &text, &mut decls);
            for (name, byte, kind) in decls {
                by_name.entry(name).or_default().push((fi, byte, kind));
            }
            file_index.insert(rel.clone(), fi);
            files.push(PyFile {
                rel: rel.clone(),
                source: text,
                tree,
                imports,
            });
        }

        Ok(PyIndex {
            root: root.to_path_buf(),
            source: source.clone(),
            files,
            file_index,
            by_name,
        })
    }

    fn result(
        &self,
        fi: usize,
        byte: usize,
        symbol_kind: SymbolKind,
        kind: XrefKind,
        confirmed: bool,
    ) -> XrefResult {
        let f = &self.files[fi];
        let (line, col) = byte_to_line_col(&f.source, byte);
        XrefResult {
            file: f.rel.clone(),
            line,
            col,
            snippet: line_text(&f.source, line.saturating_sub(1) as usize),
            kind,
            symbol_kind,
            confirmed,
            source: None,
            source_label: None,
        }
    }

    /// Resolve a Python module (relative or absolute, including `src/` layout) into an indexed project file.
    fn resolve_internal_module(&self, from_fi: usize, level: usize, module: &str) -> Option<usize> {
        let rel_path = module.replace('.', "/");
        if level > 0 {
            let from_rel = &self.files[from_fi].rel;
            let mut dir = Path::new(from_rel).parent()?;
            for _ in 1..level {
                dir = dir.parent()?;
            }
            let prefix = dir.to_string_lossy().replace('\\', "/");
            let base = if rel_path.is_empty() {
                prefix
            } else if prefix.is_empty() {
                rel_path
            } else {
                format!("{prefix}/{rel_path}")
            };
            return self.probe_index_module(&base);
        }
        // Absolute import: try repo root and `src/` layout.
        self.probe_index_module(&rel_path)
            .or_else(|| self.probe_index_module(&format!("src/{rel_path}")))
    }

    fn probe_index_module(&self, base: &str) -> Option<usize> {
        let candidates = [
            format!("{base}.py"),
            format!("{base}/__init__.py"),
            format!("{base}.pyi"),
            format!("{base}/__init__.pyi"),
        ];
        candidates
            .iter()
            .find_map(|c| self.file_index.get(c).copied())
    }
}

fn collect_py_decls(root: Node, src: &str, out: &mut Vec<(String, usize, SymbolKind)>) {
    let mut c = root.walk();
    for raw_ch in root.children(&mut c) {
        let ch = if raw_ch.kind() == "decorated_definition" {
            raw_ch.child_by_field_name("definition").unwrap_or(raw_ch)
        } else {
            raw_ch
        };
        match ch.kind() {
            "class_definition" => {
                if let Some(n) = ch.child_by_field_name("name") {
                    out.push((src[n.byte_range()].to_string(), n.start_byte(), SymbolKind::Class));
                }
                if let Some(body) = ch.child_by_field_name("body") {
                    let mut bc = body.walk();
                    for m_raw in body.children(&mut bc) {
                        let m = if m_raw.kind() == "decorated_definition" {
                            m_raw.child_by_field_name("definition").unwrap_or(m_raw)
                        } else {
                            m_raw
                        };
                        if m.kind() == "function_definition" {
                            if let Some(mn) = m.child_by_field_name("name") {
                                out.push((
                                    src[mn.byte_range()].to_string(),
                                    mn.start_byte(),
                                    SymbolKind::Method,
                                ));
                            }
                        }
                    }
                }
            }
            "function_definition" => {
                if let Some(n) = ch.child_by_field_name("name") {
                    out.push((
                        src[n.byte_range()].to_string(),
                        n.start_byte(),
                        SymbolKind::Function,
                    ));
                }
            }
            "expression_statement" => {
                if let Some(assign) = ch.named_child(0).filter(|a| a.kind() == "assignment") {
                    if let Some(lhs) = assign.child_by_field_name("left") {
                        if lhs.kind() == "identifier" {
                            out.push((
                                src[lhs.byte_range()].to_string(),
                                lhs.start_byte(),
                                SymbolKind::Field,
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn ensure_index(
    repo: &Repository,
    root: &Path,
    source: &ProjectSource,
    rel_files: &[String],
) -> AppResult<()> {
    let needs = match INDEX.lock().unwrap().as_ref() {
        Some(idx) => idx.root != root || idx.source != *source,
        None => true,
    };
    if needs {
        build_index(repo, root, source, rel_files)?;
    }
    Ok(())
}

pub fn build_index(
    repo: &Repository,
    root: &Path,
    source: &ProjectSource,
    rel_files: &[String],
) -> AppResult<IndexStats> {
    let index = PyIndex::build(repo, root, source, rel_files)?;
    let stats = IndexStats {
        files: index.files.len() as u32,
        symbols: index.by_name.values().map(|v| v.len() as u32).sum(),
    };
    *INDEX.lock().unwrap() = Some(index);
    Ok(stats)
}

pub fn symbol_at(
    repo: &Repository,
    root: &Path,
    source: &ProjectSource,
    rel: &str,
    line: u32,
    col: u32,
) -> AppResult<Option<SymbolRef>> {
    let src = revision::read_file(repo, source, root, rel)?;
    let mut parser = python_parser()
        .ok_or_else(|| AppError::TreeSitter("failed to load Python grammar".into()))?;
    let Some(tree) = parser.parse(&src, None) else {
        return Ok(None);
    };
    let Some(start) = row_start(&src, line.saturating_sub(1) as usize) else {
        return Ok(None);
    };
    let byte = start + utf16_to_byte(&src[start..], col);
    let Some(node) = tree.root_node().descendant_for_byte_range(byte, byte) else {
        return Ok(None);
    };
    if node.kind() != "identifier" {
        return Ok(None);
    }
    let name = src[node.byte_range()].to_string();
    let (l, c) = byte_to_line_col(&src, node.start_byte());
    Ok(Some(SymbolRef {
        name,
        kind: SymbolKind::Identifier,
        file: rel.to_string(),
        line: l,
        col: c,
    }))
}

/// Find a local parameter or variable in the enclosing Python function, returning
/// `(decl_byte, optional_type_annotation)`.
fn find_local_py(node: Node, src: &str, name: &str) -> Option<(usize, Option<String>)> {
    let mut cur = node.parent();
    while let Some(scope) = cur {
        if scope.kind() == "function_definition" {
            if let Some(params) = scope.child_by_field_name("parameters") {
                let mut pc = params.walk();
                for p in params.children(&mut pc) {
                    match p.kind() {
                        "identifier" if &src[p.byte_range()] == name => {
                            return Some((p.start_byte(), None));
                        }
                        "typed_parameter" | "typed_default_parameter" => {
                            let id = p.named_child(0);
                            if id.is_some_and(|i| i.kind() == "identifier" && &src[i.byte_range()] == name) {
                                let ty = p
                                    .child_by_field_name("type")
                                    .map(|t| base_py_type(&src[t.byte_range()]).to_string());
                                return Some((id.unwrap().start_byte(), ty));
                            }
                        }
                        "default_parameter" => {
                            if let Some(id) = p.child_by_field_name("name") {
                                if &src[id.byte_range()] == name {
                                    return Some((id.start_byte(), None));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            if let Some(body) = scope.child_by_field_name("body") {
                let mut hit = None;
                let mut bc = body.walk();
                for st in body.children(&mut bc) {
                    if st.start_byte() >= node.start_byte() {
                        break;
                    }
                    if st.kind() == "expression_statement" {
                        if let Some(assign) = st.named_child(0).filter(|a| a.kind() == "assignment") {
                            if let Some(lhs) = assign.child_by_field_name("left") {
                                if lhs.kind() == "identifier" && &src[lhs.byte_range()] == name {
                                    let ty = assign
                                        .child_by_field_name("type")
                                        .map(|t| base_py_type(&src[t.byte_range()]).to_string());
                                    hit = Some((lhs.start_byte(), ty));
                                }
                            }
                        }
                    }
                }
                if hit.is_some() {
                    return hit;
                }
            }
            break;
        }
        cur = scope.parent();
    }
    None
}

fn base_py_type(raw: &str) -> &str {
    let t = raw.trim().split('[').next().unwrap_or(raw).trim();
    t.split('|').next().unwrap_or(t).trim()
}

fn enclosing_class_name(mut node: Node, src: &str) -> Option<String> {
    while let Some(p) = node.parent() {
        if p.kind() == "class_definition" {
            return p
                .child_by_field_name("name")
                .map(|n| src[n.byte_range()].to_string());
        }
        node = p;
    }
    None
}

enum PyRes {
    Local { fi: usize, byte: usize, kind: SymbolKind },
    External { module: String, want: Option<String>, member: Option<String> },
    Unresolved,
}

fn resolve_py(index: &PyIndex, fi: usize, node: Node) -> PyRes {
    let f = &index.files[fi];
    let src = &f.source;
    let name = &src[node.byte_range()];

    // 1. Inside an `import` or `from ... import` statement.
    if let Some(res) = resolve_in_import_stmt(index, fi, node) {
        return res;
    }

    // 2. Attribute access (`self.foo`, `mod.func`, `session.request`).
    if let Some(parent) = node.parent() {
        if parent.kind() == "attribute"
            && parent.child_by_field_name("attribute").map(|n| n.id()) == Some(node.id())
        {
            if let Some(obj) = parent.child_by_field_name("object") {
                let obj_name = &src[obj.byte_range()];
                if obj_name == "self" {
                    if let Some(cls) = enclosing_class_name(node, src) {
                        if let Some((b, k)) = find_decl_in_python_file(src, &cls, Some(name)) {
                            return PyRes::Local { fi, byte: b, kind: k };
                        }
                    }
                } else if let Some(imp) = f.imports.get(obj_name) {
                    // `mod.Symbol` or `ImportedClass.method`
                    if let Some(tfi) = index.resolve_internal_module(fi, imp.level, &imp.module) {
                        let (want, member) = match &imp.orig_name {
                            Some(orig) => (orig.as_str(), Some(name)),
                            None => (name, None),
                        };
                        if let Some((b, k)) =
                            find_decl_in_python_file(&index.files[tfi].source, want, member)
                        {
                            return PyRes::Local { fi: tfi, byte: b, kind: k };
                        }
                    } else if imp.level == 0 {
                        let (want, member) = match &imp.orig_name {
                            Some(orig) => (Some(orig.clone()), Some(name.to_string())),
                            None => (Some(name.to_string()), None),
                        };
                        return PyRes::External {
                            module: imp.module.clone(),
                            want,
                            member,
                        };
                    }
                } else if obj.kind() == "identifier" {
                    if let Some((_, Some(ty_name))) = find_local_py(node, src, obj_name) {
                        if let Some((b, k)) = find_decl_in_python_file(src, &ty_name, Some(name)) {
                            return PyRes::Local { fi, byte: b, kind: k };
                        }
                        if let Some(imp) = f.imports.get(&ty_name) {
                            if let Some(tfi) =
                                index.resolve_internal_module(fi, imp.level, &imp.module)
                            {
                                let orig = imp.orig_name.as_deref().unwrap_or(&ty_name);
                                if let Some((b, k)) = find_decl_in_python_file(
                                    &index.files[tfi].source,
                                    orig,
                                    Some(name),
                                ) {
                                    return PyRes::Local { fi: tfi, byte: b, kind: k };
                                }
                            } else if imp.level == 0 {
                                let orig = imp.orig_name.clone().unwrap_or(ty_name);
                                return PyRes::External {
                                    module: imp.module.clone(),
                                    want: Some(orig),
                                    member: Some(name.to_string()),
                                };
                            }
                        }
                    }
                }
            }
            return PyRes::Unresolved;
        }
    }

    // 3. Local parameter or variable.
    if let Some((b, _)) = find_local_py(node, src, name) {
        return PyRes::Local {
            fi,
            byte: b,
            kind: SymbolKind::Identifier,
        };
    }

    // 4. Same-file top-level declaration.
    if let Some((b, k)) = find_decl_in_python_file(src, name, None) {
        return PyRes::Local {
            fi,
            byte: b,
            kind: k,
        };
    }

    // 5. Imported symbol (`from requests import get` -> `get`, `import json` -> `json`).
    if let Some(imp) = f.imports.get(name) {
        return resolve_py_import(index, fi, imp);
    }

    PyRes::Unresolved
}

fn resolve_py_import(index: &PyIndex, fi: usize, imp: &PyImport) -> PyRes {
    if let Some(tfi) = index.resolve_internal_module(fi, imp.level, &imp.module) {
        if let Some(orig) = &imp.orig_name {
            if let Some((b, k)) = find_decl_in_python_file(&index.files[tfi].source, orig, None) {
                return PyRes::Local { fi: tfi, byte: b, kind: k };
            }
        }
        return PyRes::Local {
            fi: tfi,
            byte: 0,
            kind: SymbolKind::Module,
        };
    }
    if imp.level > 0 {
        if let Some(orig) = &imp.orig_name {
            if imp.module.is_empty() {
                if let Some(tfi) = index.resolve_internal_module(fi, imp.level, orig) {
                    return PyRes::Local {
                        fi: tfi,
                        byte: 0,
                        kind: SymbolKind::Module,
                    };
                }
            }
        }
        return PyRes::Unresolved;
    }
    PyRes::External {
        module: imp.module.clone(),
        want: imp.orig_name.clone(),
        member: None,
    }
}

fn resolve_in_import_stmt(index: &PyIndex, fi: usize, node: Node) -> Option<PyRes> {
    let f = &index.files[fi];
    let src = &f.source;
    let name = &src[node.byte_range()];
    let mut cur = node;
    while let Some(p) = cur.parent() {
        if p.kind() == "import_from_statement" {
            let mod_node = p.child_by_field_name("module_name")?;
            let (level, module) = if mod_node.kind() == "relative_import" {
                let raw = &src[mod_node.byte_range()];
                let dots = raw.bytes().take_while(|&b| b == b'.').count();
                (dots, raw[dots..].trim().to_string())
            } else {
                (0, src[mod_node.byte_range()].to_string())
            };
            // If cursor is on the module name itself, open the module.
            let on_mod = node.start_byte() >= mod_node.start_byte()
                && node.end_byte() <= mod_node.end_byte();
            let imp = PyImport {
                module,
                level,
                orig_name: if on_mod { None } else { Some(name.to_string()) },
            };
            return Some(resolve_py_import(index, fi, &imp));
        } else if p.kind() == "import_statement" {
            if let Some(imp) = f.imports.get(name) {
                return Some(resolve_py_import(index, fi, imp));
            }
            if node.parent().is_some_and(|dn| dn.kind() == "dotted_name") {
                let full = src[node.parent().unwrap().byte_range()].to_string();
                return Some(resolve_py_import(
                    index,
                    fi,
                    &PyImport {
                        module: full,
                        level: 0,
                        orig_name: None,
                    },
                ));
            }
            return None;
        }
        cur = p;
    }
    None
}

pub fn find_definition(
    repo: &Repository,
    root: &Path,
    source: &ProjectSource,
    rel_files: &[String],
    symbol: &SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    if let ProjectSource::External { root: ext_root, origin } = source {
        return crate::deps::python::find_definition_in_external(repo, root, ext_root, origin, symbol);
    }
    ensure_index(repo, root, source, rel_files)?;
    let guard = INDEX.lock().unwrap();
    let index = guard.as_ref().expect("index built");

    let mut results = Vec::new();
    if let Some(&fi) = index.file_index.get(&symbol.file) {
        let f = &index.files[fi];
        if let Some(start) = row_start(&f.source, symbol.line.saturating_sub(1) as usize) {
            let byte = start + utf16_to_byte(&f.source[start..], symbol.col);
            if let Some(node) = f.tree.root_node().descendant_for_byte_range(byte, byte) {
                match resolve_py(index, fi, node) {
                    PyRes::Local { fi: tfi, byte: tb, kind } => {
                        results.push(index.result(tfi, tb, kind, XrefKind::Definition, true));
                    }
                    PyRes::External {
                        module,
                        want,
                        member,
                    } => {
                        if let Some(hit) = resolve_project_external(
                            repo,
                            root,
                            &source.repo_revision(),
                            &module,
                            want.as_deref(),
                            member.as_deref(),
                        ) {
                            results.push(hit);
                        }
                        return Ok(results);
                    }
                    PyRes::Unresolved => {}
                }
            }
        }
    }

    if results.is_empty() {
        if let Some(hits) = index.by_name.get(&symbol.name) {
            for &(fi, byte, kind) in hits {
                results.push(index.result(fi, byte, kind, XrefKind::Definition, false));
            }
        }
    }

    rank(&mut results, &symbol.file);
    Ok(results)
}

pub fn find_references(
    repo: &Repository,
    root: &Path,
    source: &ProjectSource,
    rel_files: &[String],
    symbol: &SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    ensure_index(repo, root, source, rel_files)?;
    let guard = INDEX.lock().unwrap();
    let index = guard.as_ref().expect("index built");

    let want = index.file_index.get(&symbol.file).and_then(|&fi| {
        let f = &index.files[fi];
        let start = row_start(&f.source, symbol.line.saturating_sub(1) as usize)?;
        let byte = start + utf16_to_byte(&f.source[start..], symbol.col);
        let node = f.tree.root_node().descendant_for_byte_range(byte, byte)?;
        match resolve_py(index, fi, node) {
            PyRes::Local { fi, byte, .. } => Some((fi, byte)),
            _ => None,
        }
    });

    let mut results = Vec::new();
    let mut seen = HashSet::new();
    for (fi, f) in index.files.iter().enumerate() {
        if !f.source.contains(&symbol.name) {
            continue;
        }
        let mut stack = vec![f.tree.root_node()];
        while let Some(n) = stack.pop() {
            if n.kind() == "identifier" && &f.source[n.byte_range()] == symbol.name {
                let confirmed = match want {
                    Some(target) => match resolve_py(index, fi, n) {
                        PyRes::Local { fi: gfi, byte: gb, .. } if (gfi, gb) == target => true,
                        PyRes::Local { .. } | PyRes::External { .. } => continue,
                        PyRes::Unresolved => false,
                    },
                    None => false,
                };
                if seen.insert((fi, n.start_byte())) {
                    results.push(index.result(
                        fi,
                        n.start_byte(),
                        symbol.kind,
                        XrefKind::Reference,
                        confirmed,
                    ));
                }
            }
            let mut c = n.walk();
            for ch in n.children(&mut c) {
                stack.push(ch);
            }
        }
    }

    rank(&mut results, &symbol.file);
    Ok(results)
}

pub fn occurrences(
    root: &Path,
    source: &ProjectSource,
    rel: &str,
    line: u32,
    col: u32,
) -> AppResult<Option<Occurrences>> {
    let Ok(guard) = INDEX.try_lock() else {
        return Ok(None);
    };
    let Some(index) = guard.as_ref() else {
        return Ok(None);
    };
    if index.root != root || index.source != *source {
        return Ok(None);
    }
    let Some(&fi) = index.file_index.get(rel) else {
        return Ok(None);
    };
    let f = &index.files[fi];
    let Some(start) = row_start(&f.source, line.saturating_sub(1) as usize) else {
        return Ok(None);
    };
    let byte = start + utf16_to_byte(&f.source[start..], col);
    let Some(node) = f.tree.root_node().descendant_for_byte_range(byte, byte) else {
        return Ok(None);
    };
    if node.kind() != "identifier" {
        return Ok(None);
    }
    let name = f.source[node.byte_range()].to_string();
    let want = match resolve_py(index, fi, node) {
        PyRes::Local { fi: tfi, byte: tb, .. } => Some((tfi, tb)),
        _ => None,
    };

    let mut spans = Vec::new();
    let mut stack = vec![f.tree.root_node()];
    while let Some(n) = stack.pop() {
        if n.kind() == "identifier" && f.source[n.byte_range()] == name {
            let keep = match want {
                Some(target) => match resolve_py(index, fi, n) {
                    PyRes::Local { fi: gfi, byte: gb, .. } => (gfi, gb) == target,
                    PyRes::External { .. } => false,
                    PyRes::Unresolved => true,
                },
                None => true,
            };
            if keep {
                let (l, c) = byte_to_line_col(&f.source, n.start_byte());
                spans.push(Span { line: l, col: c });
            }
        }
        let mut c = n.walk();
        for ch in n.children(&mut c) {
            stack.push(ch);
        }
    }
    spans.sort_by_key(|s| (s.line, s.col));
    spans.dedup();
    Ok(Some(Occurrences { name, spans }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestRepo;

    #[test]
    fn resolves_project_internal_python_imports_methods_and_venv_deps() {
        let _lock = crate::xref::TEST_LOCK.lock().unwrap();
        let f = TestRepo::new();
        f.write("pkg/__init__.py", "");
        f.write(
            "pkg/model.py",
            "class Book:\n    def title(self) -> str:\n        return 'x'\n",
        );
        f.write(
            "pkg/app.py",
            "from .model import Book\nfrom demo_lib import helper\n\ndef show(b: Book) -> str:\n    helper()\n    return b.title()\n",
        );
        // Repo-local `.venv` dependency
        f.write(
            ".venv/lib/python3.12/site-packages/demo_lib/__init__.py",
            "def helper():\n    return 42\n",
        );
        f.write(
            ".venv/lib/python3.12/site-packages/demo_lib-1.4.0.dist-info/METADATA",
            "Name: demo_lib\nVersion: 1.4.0\n",
        );

        let files = crate::fuzzy::repo_files(&f.repo, &ProjectSource::Worktree).unwrap();
        build_index(&f.repo, f.path(), &ProjectSource::Worktree, &files).unwrap();

        // 1. Relative import `Book` -> `pkg/model.py:1`
        let sym = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "pkg/app.py", 4, 12)
            .unwrap()
            .unwrap();
        assert_eq!(sym.name, "Book");
        let defs = find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym).unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].file, "pkg/model.py");
        assert_eq!(defs[0].line, 1);

        // 2. Method on typed parameter `b.title()` -> `pkg/model.py:2`
        let sym_m = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "pkg/app.py", 6, 13)
            .unwrap()
            .unwrap();
        assert_eq!(sym_m.name, "title");
        let defs_m = find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_m).unwrap();
        assert_eq!(defs_m.len(), 1);
        assert_eq!(defs_m[0].file, "pkg/model.py");
        assert_eq!(defs_m[0].line, 2);

        // 3. External `.venv` dependency `helper()` -> `demo_lib/__init__.py:1`
        let sym_ext = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "pkg/app.py", 5, 4)
            .unwrap()
            .unwrap();
        assert_eq!(sym_ext.name, "helper");
        let defs_ext =
            find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_ext).unwrap();
        assert_eq!(defs_ext.len(), 1);
        assert_eq!(defs_ext[0].file, "demo_lib/__init__.py");
        assert_eq!(defs_ext[0].line, 1);
        assert_eq!(defs_ext[0].source_label.as_deref(), Some("dep: demo_lib@1.4.0"));
    }
}
