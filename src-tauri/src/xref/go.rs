//! Go cross-references: project-internal definitions/references/occurrences plus
//! external module & stdlib go-to-definition via [`crate::deps::go`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use git2::Repository;
use tree_sitter::{Node, Tree};

use super::{
    line_text, rank, row_start, utf16_to_byte, IndexStats, Occurrences, Span, SymbolKind,
    SymbolRef, XrefKind, XrefResult,
};
use crate::deps::go::{
    byte_to_line_col, collect_go_imports, find_decl_in_go_file, go_parser, load_go_mod,
    method_receiver_type, resolve_project_external, GoModInfo,
};
use crate::error::{AppError, AppResult};
use crate::revision::{self, ProjectSource};

pub const EXTENSIONS: &[&str] = &["go"];

struct GoFile {
    rel: String,
    dir: String,
    source: String,
    tree: Tree,
    imports: HashMap<String, String>,
}

struct GoIndex {
    root: PathBuf,
    source: ProjectSource,
    go_mod: GoModInfo,
    files: Vec<GoFile>,
    file_index: HashMap<String, usize>,
    by_dir: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<(usize, usize, SymbolKind)>>,
}

static INDEX: Mutex<Option<GoIndex>> = Mutex::new(None);

fn is_go(rel: &str) -> bool {
    rel.ends_with(".go")
}

fn dir_of(rel: &str) -> String {
    Path::new(rel)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

impl GoIndex {
    fn build(
        repo: &Repository,
        root: &Path,
        source: &ProjectSource,
        rel_files: &[String],
    ) -> AppResult<Self> {
        let mut parser = go_parser()
            .ok_or_else(|| AppError::TreeSitter("failed to load Go grammar".into()))?;
        let go_mod = load_go_mod(repo, &source.repo_revision(), root, "");
        let mut files = Vec::new();
        let mut file_index = HashMap::new();
        let mut by_dir: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_name: HashMap<String, Vec<(usize, usize, SymbolKind)>> = HashMap::new();

        for rel in rel_files {
            if !is_go(rel) {
                continue;
            }
            let Ok(text) = revision::read_file(repo, source, root, rel) else {
                continue;
            };
            let Some(tree) = parser.parse(&text, None) else {
                continue;
            };
            let fi = files.len();
            let dir = dir_of(rel);
            let imports = collect_go_imports(tree.root_node(), &text);
            let mut decls = Vec::new();
            collect_go_decls(tree.root_node(), &text, &mut decls);
            for (name, byte, kind) in &decls {
                by_name
                    .entry(name.clone())
                    .or_default()
                    .push((fi, *byte, *kind));
            }
            file_index.insert(rel.clone(), fi);
            by_dir.entry(dir.clone()).or_default().push(fi);
            files.push(GoFile {
                rel: rel.clone(),
                dir,
                source: text,
                tree,
                imports,
            });
        }

        Ok(GoIndex {
            root: root.to_path_buf(),
            source: source.clone(),
            go_mod,
            files,
            file_index,
            by_dir,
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

    /// Map an internal module import path to a repo-relative directory if it belongs to this `go.mod`.
    fn internal_dir_for_import(&self, import_path: &str) -> Option<String> {
        let mod_path = self.go_mod.module_path.as_deref()?;
        if import_path == mod_path {
            return Some(self.go_mod.mod_dir.clone());
        }
        let sub = import_path.strip_prefix(&format!("{mod_path}/"))?;
        if self.go_mod.mod_dir.is_empty() {
            Some(sub.to_string())
        } else {
            Some(format!("{}/{sub}", self.go_mod.mod_dir))
        }
    }

    fn find_in_dir(
        &self,
        dir: &str,
        want: &str,
        member: Option<&str>,
    ) -> Option<(usize, usize, SymbolKind)> {
        let fis = self.by_dir.get(dir)?;
        for &fi in fis {
            if let Some((b, k)) = find_decl_in_go_file(&self.files[fi].source, want, member) {
                return Some((fi, b, k));
            }
        }
        None
    }
}

fn collect_go_decls(root: Node, src: &str, out: &mut Vec<(String, usize, SymbolKind)>) {
    let mut c = root.walk();
    for ch in root.children(&mut c) {
        match ch.kind() {
            "function_declaration" => {
                if let Some(n) = ch.child_by_field_name("name") {
                    out.push((src[n.byte_range()].to_string(), n.start_byte(), SymbolKind::Function));
                }
            }
            "method_declaration" => {
                if let Some(n) = ch.child_by_field_name("name") {
                    out.push((src[n.byte_range()].to_string(), n.start_byte(), SymbolKind::Method));
                }
            }
            "type_declaration" => {
                let mut tc = ch.walk();
                for spec in ch.children(&mut tc) {
                    if matches!(spec.kind(), "type_spec" | "type_alias") {
                        if let Some(n) = spec.child_by_field_name("name") {
                            let kind = match spec.child_by_field_name("type").map(|t| t.kind()) {
                                Some("struct_type") => SymbolKind::Class,
                                Some("interface_type") => SymbolKind::Interface,
                                _ => SymbolKind::Type,
                            };
                            out.push((src[n.byte_range()].to_string(), n.start_byte(), kind));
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
                            out.push((
                                src[name_n.byte_range()].to_string(),
                                name_n.start_byte(),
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

fn is_go_ident(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "type_identifier"
            | "field_identifier"
            | "package_identifier"
            | "interpreted_string_literal_content"
    )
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
    let index = GoIndex::build(repo, root, source, rel_files)?;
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
    let mut parser = go_parser()
        .ok_or_else(|| AppError::TreeSitter("failed to load Go grammar".into()))?;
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
    if !is_go_ident(node.kind()) {
        return Ok(None);
    }
    if node.kind() == "interpreted_string_literal_content"
        && !node
            .parent()
            .and_then(|p| p.parent())
            .is_some_and(|g| g.kind() == "import_spec")
    {
        return Ok(None);
    }
    let name = src[node.byte_range()].to_string();
    let kind = match node.kind() {
        "type_identifier" => SymbolKind::Type,
        "field_identifier" => SymbolKind::Field,
        "interpreted_string_literal_content" | "package_identifier" => SymbolKind::Module,
        _ => SymbolKind::Identifier,
    };
    let (l, c) = byte_to_line_col(&src, node.start_byte());
    Ok(Some(SymbolRef {
        name,
        kind,
        file: rel.to_string(),
        line: l,
        col: c,
    }))
}

/// Find a local variable, parameter, or method receiver named `name`, returning
/// `(decl_byte, optional_type_info)` where type_info is `(optional_pkg_alias, type_name)`.
fn find_local_go(node: Node, src: &str, name: &str) -> Option<(usize, Option<(Option<String>, String)>)> {
    let mut child = node;
    let mut cur = node.parent();
    while let Some(scope) = cur {
        match scope.kind() {
            "function_declaration" | "method_declaration" | "func_literal" => {
                for field in ["parameters", "receiver"] {
                    if let Some(list) = scope.child_by_field_name(field) {
                        if let Some(hit) = find_in_param_list(list, src, name) {
                            return Some(hit);
                        }
                    }
                }
                if scope.kind() != "func_literal" {
                    break;
                }
            }
            "block" => {
                let mut c = scope.walk();
                let mut hit = None;
                for st in scope.children(&mut c) {
                    if st.id() == child.id() {
                        break;
                    }
                    if st.kind() == "short_var_declaration" {
                        if let Some(lhs) = st.child_by_field_name("left") {
                            let mut lc = lhs.walk();
                            for id in lhs.children(&mut lc) {
                                if id.kind() == "identifier" && &src[id.byte_range()] == name {
                                    let ty = st
                                        .child_by_field_name("right")
                                        .and_then(|r| infer_go_rhs_type(r, src));
                                    hit = Some((id.start_byte(), ty));
                                }
                            }
                        }
                    } else if st.kind() == "var_declaration" {
                        let mut vc = st.walk();
                        for spec in st.children(&mut vc) {
                            if spec.kind() == "var_spec" {
                                let mut sc = spec.walk();
                                for id in spec.children_by_field_name("name", &mut sc) {
                                    if &src[id.byte_range()] == name {
                                        let ty = spec
                                            .child_by_field_name("type")
                                            .and_then(|t| parse_go_type_ref(t, src));
                                        hit = Some((id.start_byte(), ty));
                                    }
                                }
                            }
                        }
                    }
                }
                if hit.is_some() {
                    return hit;
                }
            }
            _ => {}
        }
        child = scope;
        cur = scope.parent();
    }
    None
}

fn find_in_param_list(
    list: Node,
    src: &str,
    name: &str,
) -> Option<(usize, Option<(Option<String>, String)>)> {
    let mut c = list.walk();
    for p in list.children(&mut c) {
        if p.kind() == "parameter_declaration" {
            let mut pc = p.walk();
            for id in p.children_by_field_name("name", &mut pc) {
                if &src[id.byte_range()] == name {
                    let ty = p
                        .child_by_field_name("type")
                        .and_then(|t| parse_go_type_ref(t, src));
                    return Some((id.start_byte(), ty));
                }
            }
        }
    }
    None
}

fn parse_go_type_ref(node: Node, src: &str) -> Option<(Option<String>, String)> {
    match node.kind() {
        "pointer_type" | "slice_type" => node
            .named_child(0)
            .and_then(|ch| parse_go_type_ref(ch, src)),
        "type_identifier" => Some((None, src[node.byte_range()].to_string())),
        "qualified_type" => {
            let pkg = node
                .child_by_field_name("package")
                .map(|p| src[p.byte_range()].to_string());
            let name = node
                .child_by_field_name("name")
                .map(|n| src[n.byte_range()].to_string())?;
            Some((pkg, name))
        }
        _ => None,
    }
}

fn infer_go_rhs_type(rhs: Node, src: &str) -> Option<(Option<String>, String)> {
    let expr = rhs.named_child(0).unwrap_or(rhs);
    match expr.kind() {
        "unary_expression" => expr
            .child_by_field_name("operand")
            .and_then(|o| infer_go_rhs_type(o, src)),
        "composite_literal" => expr
            .child_by_field_name("type")
            .and_then(|t| parse_go_type_ref(t, src)),
        _ => None,
    }
}

enum GoRes {
    Local { fi: usize, byte: usize, kind: SymbolKind },
    External { import_path: String, want: Option<String>, member: Option<String> },
    Unresolved,
}

fn resolve_go(index: &GoIndex, fi: usize, node: Node) -> GoRes {
    let f = &index.files[fi];
    let src = &f.source;
    let name = &src[node.byte_range()];

    // 1. Import path literal (`"fmt"`, `"example.com/app/sub"`).
    if node.kind() == "interpreted_string_literal_content" {
        if let Some(dir) = index.internal_dir_for_import(name) {
            if let Some(&first_fi) = index.by_dir.get(&dir).and_then(|v| v.first()) {
                return GoRes::Local {
                    fi: first_fi,
                    byte: 0,
                    kind: SymbolKind::Module,
                };
            }
        }
        return GoRes::External {
            import_path: name.to_string(),
            want: None,
            member: None,
        };
    }

    // 2. Qualified type (`pkg.Type`) or selector (`pkg.Func`, `recv.Method`, `recv.Field`).
    if let Some(parent) = node.parent() {
        if parent.kind() == "qualified_type"
            && parent.child_by_field_name("name").map(|n| n.id()) == Some(node.id())
        {
            if let Some(pkg_node) = parent.child_by_field_name("package") {
                let pkg = &src[pkg_node.byte_range()];
                if let Some(imp) = f.imports.get(pkg) {
                    if let Some(dir) = index.internal_dir_for_import(imp) {
                        if let Some((tfi, tb, tk)) = index.find_in_dir(&dir, name, None) {
                            return GoRes::Local { fi: tfi, byte: tb, kind: tk };
                        }
                    } else {
                        return GoRes::External {
                            import_path: imp.clone(),
                            want: Some(name.to_string()),
                            member: None,
                        };
                    }
                }
            }
        } else if parent.kind() == "selector_expression"
            && parent.child_by_field_name("field").map(|n| n.id()) == Some(node.id())
        {
            if let Some(op) = parent.child_by_field_name("operand") {
                let op_name = &src[op.byte_range()];
                // `pkg.Symbol`
                if let Some(imp) = f.imports.get(op_name) {
                    if let Some(dir) = index.internal_dir_for_import(imp) {
                        if let Some((tfi, tb, tk)) = index.find_in_dir(&dir, name, None) {
                            return GoRes::Local { fi: tfi, byte: tb, kind: tk };
                        }
                    } else {
                        return GoRes::External {
                            import_path: imp.clone(),
                            want: Some(name.to_string()),
                            member: None,
                        };
                    }
                }
                // `recv.Method` or `recv.Field`
                if op.kind() == "identifier" {
                    if let Some((_, Some((pkg_opt, ty_name)))) = find_local_go(node, src, op_name) {
                        match pkg_opt {
                            Some(pkg) => {
                                if let Some(imp) = f.imports.get(&pkg) {
                                    if let Some(dir) = index.internal_dir_for_import(imp) {
                                        if let Some((tfi, tb, tk)) =
                                            index.find_in_dir(&dir, &ty_name, Some(name))
                                        {
                                            return GoRes::Local { fi: tfi, byte: tb, kind: tk };
                                        }
                                    } else {
                                        return GoRes::External {
                                            import_path: imp.clone(),
                                            want: Some(ty_name),
                                            member: Some(name.to_string()),
                                        };
                                    }
                                }
                            }
                            None => {
                                if let Some((tfi, tb, tk)) =
                                    index.find_in_dir(&f.dir, &ty_name, Some(name))
                                {
                                    return GoRes::Local { fi: tfi, byte: tb, kind: tk };
                                }
                            }
                        }
                    }
                }
            }
            return GoRes::Unresolved;
        }
    }

    // 3. Package identifier (`fmt` in `fmt.Println`) -> open package.
    if let Some(imp) = f.imports.get(name) {
        if let Some(dir) = index.internal_dir_for_import(imp) {
            if let Some(&first_fi) = index.by_dir.get(&dir).and_then(|v| v.first()) {
                return GoRes::Local {
                    fi: first_fi,
                    byte: 0,
                    kind: SymbolKind::Module,
                };
            }
        } else {
            return GoRes::External {
                import_path: imp.clone(),
                want: None,
                member: None,
            };
        }
    }

    // 4. Local binding / param / receiver.
    if let Some((byte, _)) = find_local_go(node, src, name) {
        return GoRes::Local {
            fi,
            byte,
            kind: SymbolKind::Identifier,
        };
    }

    // 5. Same-package declaration (this file or sibling `.go` files in same dir).
    if let Some((tfi, tb, tk)) = index.find_in_dir(&f.dir, name, None) {
        return GoRes::Local {
            fi: tfi,
            byte: tb,
            kind: tk,
        };
    }

    // 6. Receiver method declaration on cursor (`func (s *Server) Handle()`).
    if node.parent().is_some_and(|p| p.kind() == "method_declaration") {
        if let Some(recv) = method_receiver_type(node.parent().unwrap(), src) {
            if let Some((tfi, tb, tk)) = index.find_in_dir(&f.dir, &recv, Some(name)) {
                return GoRes::Local {
                    fi: tfi,
                    byte: tb,
                    kind: tk,
                };
            }
        }
    }

    GoRes::Unresolved
}

pub fn find_definition(
    repo: &Repository,
    root: &Path,
    source: &ProjectSource,
    rel_files: &[String],
    symbol: &SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    if let ProjectSource::External { root: ext_root, origin } = source {
        return crate::deps::go::find_definition_in_external(repo, root, ext_root, origin, symbol);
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
                match resolve_go(index, fi, node) {
                    GoRes::Local { fi: tfi, byte: tb, kind } => {
                        results.push(index.result(tfi, tb, kind, XrefKind::Definition, true));
                    }
                    GoRes::External {
                        import_path,
                        want,
                        member,
                    } => {
                        if let Some(hit) = resolve_project_external(
                            repo,
                            root,
                            &source.repo_revision(),
                            &f.rel,
                            &import_path,
                            want.as_deref(),
                            member.as_deref(),
                        ) {
                            results.push(hit);
                        }
                        return Ok(results);
                    }
                    GoRes::Unresolved => {}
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
        match resolve_go(index, fi, node) {
            GoRes::Local { fi, byte, .. } => Some((fi, byte)),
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
            if is_go_ident(n.kind()) && &f.source[n.byte_range()] == symbol.name {
                let confirmed = match want {
                    Some(target) => match resolve_go(index, fi, n) {
                        GoRes::Local { fi: gfi, byte: gb, .. } if (gfi, gb) == target => true,
                        GoRes::Local { .. } | GoRes::External { .. } => continue,
                        GoRes::Unresolved => false,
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
    if !is_go_ident(node.kind()) {
        return Ok(None);
    }
    let name = f.source[node.byte_range()].to_string();
    let want = match resolve_go(index, fi, node) {
        GoRes::Local { fi: tfi, byte: tb, .. } => Some((tfi, tb)),
        _ => None,
    };

    let mut spans = Vec::new();
    let mut stack = vec![f.tree.root_node()];
    while let Some(n) = stack.pop() {
        if is_go_ident(n.kind()) && f.source[n.byte_range()] == name {
            let keep = match want {
                Some(target) => match resolve_go(index, fi, n) {
                    GoRes::Local { fi: gfi, byte: gb, .. } => (gfi, gb) == target,
                    GoRes::External { .. } => false,
                    GoRes::Unresolved => true,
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
    fn resolves_project_internal_go_packages_methods_and_locals() {
        let _lock = crate::xref::TEST_LOCK.lock().unwrap();
        let f = TestRepo::new();
        f.write("go.mod", "module example.com/app\n");
        f.write(
            "internal/store/store.go",
            "package store\ntype Store struct {\n\tName string\n}\nfunc (s *Store) Count() int { return 1 }\n",
        );
        f.write(
            "main.go",
            "package main\nimport \"example.com/app/internal/store\"\nfunc run(st *store.Store) int {\n\tn := st.Count()\n\treturn n\n}\n",
        );

        let files = crate::fuzzy::repo_files(&f.repo, &ProjectSource::Worktree).unwrap();
        build_index(&f.repo, f.path(), &ProjectSource::Worktree, &files).unwrap();

        // `store.Store` -> `internal/store/store.go:2`
        let sym = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "main.go", 3, 19)
            .unwrap()
            .unwrap();
        assert_eq!(sym.name, "Store");
        let defs = find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym).unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].file, "internal/store/store.go");
        assert_eq!(defs[0].line, 2);

        // `st.Count()` -> `internal/store/store.go:5`
        let sym_m = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "main.go", 4, 9)
            .unwrap()
            .unwrap();
        assert_eq!(sym_m.name, "Count");
        let defs_m = find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_m).unwrap();
        assert_eq!(defs_m.len(), 1);
        assert_eq!(defs_m[0].file, "internal/store/store.go");
        assert_eq!(defs_m[0].line, 5);
    }
}
