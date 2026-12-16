//! Rust cross-references: project-internal definitions/references/occurrences plus
//! external crate & stdlib go-to-definition via [`crate::deps::rust`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use git2::Repository;
use tree_sitter::{Node, Parser, Tree};

use super::{
    line_text, rank, row_start, utf16_to_byte, IndexStats, Occurrences, Span, SymbolKind,
    SymbolRef, XrefKind, XrefResult,
};
use crate::deps::rust::{
    base_rust_type, byte_to_line_col, collect_use_paths, find_item_in_rust_file, item_decl_info,
    resolve_project_external,
};
use crate::error::{AppError, AppResult};
use crate::revision::{self, ProjectSource};

pub const EXTENSIONS: &[&str] = &["rs"];

struct RustFile {
    rel: String,
    source: String,
    tree: Tree,
    /// Bound local name -> full `use` path segments (e.g. `"Serialize" -> ["serde", "Serialize"]`).
    imports: HashMap<String, Vec<String>>,
    /// Star imports (`use foo::bar::*;`).
    stars: Vec<Vec<String>>,
    /// Top-level items declared in this file: `(name, byte, kind)`.
    items: Vec<(String, usize, SymbolKind)>,
}

struct RustIndex {
    root: PathBuf,
    source: ProjectSource,
    files: Vec<RustFile>,
    file_index: HashMap<String, usize>,
    /// Name -> `(file_idx, byte, kind)` across all indexed `.rs` files (for fallback / cross-file lookup).
    by_name: HashMap<String, Vec<(usize, usize, SymbolKind)>>,
}

static INDEX: Mutex<Option<RustIndex>> = Mutex::new(None);

fn rust_parser() -> AppResult<Parser> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|e| AppError::TreeSitter(e.to_string()))?;
    Ok(parser)
}

fn is_rust(rel: &str) -> bool {
    rel.ends_with(".rs")
}

impl RustIndex {
    fn build(
        repo: &Repository,
        root: &Path,
        source: &ProjectSource,
        rel_files: &[String],
    ) -> AppResult<Self> {
        let mut parser = rust_parser()?;
        let mut files = Vec::new();
        let mut file_index = HashMap::new();
        let mut by_name: HashMap<String, Vec<(usize, usize, SymbolKind)>> = HashMap::new();

        for rel in rel_files {
            if !is_rust(rel) {
                continue;
            }
            let Ok(text) = revision::read_file(repo, source, root, rel) else {
                continue;
            };
            let Some(tree) = parser.parse(&text, None) else {
                continue;
            };
            let fi = files.len();
            let mut imports = HashMap::new();
            let mut stars = Vec::new();
            for (path, alias) in collect_use_paths(&text, false) {
                if path.last().map(String::as_str) == Some("*") {
                    stars.push(path[..path.len() - 1].to_vec());
                } else if let Some(bound) = alias.or_else(|| path.last().cloned()) {
                    imports.insert(bound, path);
                }
            }
            let mut items = Vec::new();
            collect_decls(tree.root_node(), &text, &mut items);
            for (name, byte, kind) in &items {
                by_name
                    .entry(name.clone())
                    .or_default()
                    .push((fi, *byte, *kind));
            }
            file_index.insert(rel.clone(), fi);
            files.push(RustFile {
                rel: rel.clone(),
                source: text,
                tree,
                imports,
                stars,
                items,
            });
        }

        Ok(RustIndex {
            root: root.to_path_buf(),
            source: source.clone(),
            files,
            file_index,
            by_name,
        })
    }

    fn result(&self, fi: usize, byte: usize, symbol_kind: SymbolKind, kind: XrefKind, confirmed: bool) -> XrefResult {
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

    /// Find the crate entry file (`.../src/lib.rs` or `.../src/main.rs`) owning `fi`.
    fn crate_entry_for(&self, fi: usize) -> Option<usize> {
        let rel = &self.files[fi].rel;
        let mut cur = Path::new(rel).parent();
        while let Some(dir) = cur {
            let prefix = dir.to_string_lossy().replace('\\', "/");
            for cand in ["lib.rs", "main.rs"] {
                let p = if prefix.is_empty() {
                    cand.to_string()
                } else {
                    format!("{prefix}/{cand}")
                };
                if let Some(&idx) = self.file_index.get(&p) {
                    return Some(idx);
                }
            }
            cur = dir.parent();
        }
        None
    }

    fn child_mod_in_index(&self, fi: usize, mod_name: &str) -> Option<usize> {
        let rel = &self.files[fi].rel;
        let path = Path::new(rel);
        let parent = path.parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        let stem = path.file_stem()?.to_str()?;
        let base = if matches!(stem, "lib" | "main" | "mod") {
            parent
        } else if parent.is_empty() {
            stem.to_string()
        } else {
            format!("{parent}/{stem}")
        };
        let flat = if base.is_empty() {
            format!("{mod_name}.rs")
        } else {
            format!("{base}/{mod_name}.rs")
        };
        if let Some(&idx) = self.file_index.get(&flat) {
            return Some(idx);
        }
        let nested = if base.is_empty() {
            format!("{mod_name}/mod.rs")
        } else {
            format!("{base}/{mod_name}/mod.rs")
        };
        self.file_index.get(&nested).copied()
    }

    fn parent_mod_in_index(&self, fi: usize) -> Option<usize> {
        let rel = &self.files[fi].rel;
        let path = Path::new(rel);
        let parent = path.parent()?;
        let stem = path.file_stem()?.to_str()?;
        let dir = if stem == "mod" { parent.parent()? } else { parent };
        let dir_str = dir.to_string_lossy().replace('\\', "/");
        for name in ["mod.rs", "lib.rs", "main.rs"] {
            let cand = if dir_str.is_empty() {
                name.to_string()
            } else {
                format!("{dir_str}/{name}")
            };
            if let Some(&idx) = self.file_index.get(&cand) {
                if idx != fi {
                    return Some(idx);
                }
            }
        }
        self.crate_entry_for(fi)
    }

    /// Resolve a `crate::` / `self::` / `super::` path within the indexed project.
    fn resolve_internal_path(
        &self,
        from_fi: usize,
        segments: &[String],
        member: Option<&str>,
    ) -> Option<(usize, usize, SymbolKind)> {
        let first = segments.first()?.as_str();
        let (mut cur_fi, rest) = match first {
            "crate" => (self.crate_entry_for(from_fi)?, &segments[1..]),
            "self" => (from_fi, &segments[1..]),
            "super" => (self.parent_mod_in_index(from_fi)?, &segments[1..]),
            _ => {
                if self.child_mod_in_index(from_fi, first).is_some() {
                    (from_fi, segments)
                } else {
                    return None;
                }
            }
        };
        if rest.is_empty() {
            return Some((cur_fi, 0, SymbolKind::Module));
        }
        let mut i = 0;
        while i < rest.len() {
            let seg = &rest[i];
            let last = i + 1 == rest.len();
            if last {
                if let Some((b, k)) =
                    find_item_in_rust_file(&self.files[cur_fi].source, seg, member)
                {
                    return Some((cur_fi, b, k));
                }
                if let Some(child) = self.child_mod_in_index(cur_fi, seg) {
                    return Some((child, 0, SymbolKind::Module));
                }
                // Check `pub use` / `use` re-export in `cur_fi`
                if let Some(reexp) = self.files[cur_fi].imports.get(seg) {
                    return self.resolve_internal_path(cur_fi, reexp, member);
                }
                return None;
            }
            if let Some(child) = self.child_mod_in_index(cur_fi, seg) {
                cur_fi = child;
                i += 1;
            } else if i + 2 == rest.len() {
                // `Type::method` at end of path
                if let Some((b, k)) =
                    find_item_in_rust_file(&self.files[cur_fi].source, seg, Some(&rest[i + 1]))
                {
                    return Some((cur_fi, b, k));
                }
                return None;
            } else {
                return None;
            }
        }
        None
    }
}

fn collect_decls(root: Node, src: &str, out: &mut Vec<(String, usize, SymbolKind)>) {
    let mut c = root.walk();
    for ch in root.children(&mut c) {
        if let Some((name, byte, kind)) = item_decl_info(ch, src) {
            out.push((name.to_string(), byte, kind));
        } else if ch.kind() == "impl_item" {
            if let Some(body) = ch.child_by_field_name("body") {
                let mut bc = body.walk();
                for item in body.children(&mut bc) {
                    if let Some((name, byte, mut kind)) = item_decl_info(item, src) {
                        if kind == SymbolKind::Function {
                            kind = SymbolKind::Method;
                        }
                        out.push((name.to_string(), byte, kind));
                    }
                }
            }
        }
    }
}

fn is_ident_node(kind: &str) -> bool {
    matches!(
        kind,
        "identifier" | "type_identifier" | "field_identifier" | "shorthand_field_identifier"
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
    let index = RustIndex::build(repo, root, source, rel_files)?;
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
    let mut parser = rust_parser()?;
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
    if !is_ident_node(node.kind()) {
        return Ok(None);
    }
    let name = src[node.byte_range()].to_string();
    let kind = if node.kind() == "type_identifier" {
        SymbolKind::Type
    } else if node.kind() == "field_identifier" {
        SymbolKind::Field
    } else {
        SymbolKind::Identifier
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

/// Extract a full `a::b::c` path up to `node` when `node` sits inside a `scoped_identifier`
/// or `scoped_type_identifier` or `use_declaration`.
fn scoped_path_to_node(node: Node, src: &str) -> Option<Vec<String>> {
    let mut top = node;
    while let Some(p) = top.parent() {
        if matches!(p.kind(), "scoped_identifier" | "scoped_type_identifier") {
            top = p;
        } else {
            break;
        }
    }
    if matches!(top.kind(), "scoped_identifier" | "scoped_type_identifier") {
        let up_to = &src[top.start_byte()..node.end_byte()];
        let segs: Vec<String> = up_to
            .split("::")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if segs.len() >= 2 {
            return Some(segs);
        }
    }
    // Check inside `use foo::bar::{Baz};`
    let mut cur = node;
    while let Some(p) = cur.parent() {
        if p.kind() == "use_declaration" {
            let name = &src[node.byte_range()];
            for (path, alias) in collect_use_paths(&src[p.byte_range()], false) {
                if alias.as_deref() == Some(name) {
                    return Some(path);
                }
                if let Some(pos) = path.iter().position(|s| s == name) {
                    return Some(path[..=pos].to_vec());
                }
            }
            break;
        }
        cur = p;
    }
    None
}

/// Find a local `let` binding or function parameter named `name` enclosing `node`,
/// returning `(decl_byte, optional_type_name)`.
fn find_local_rust(node: Node, src: &str, name: &str) -> Option<(usize, Option<String>)> {
    let mut child = node;
    let mut cur = node.parent();
    while let Some(scope) = cur {
        match scope.kind() {
            "function_item" | "closure_expression" => {
                if let Some(params) = scope.child_by_field_name("parameters") {
                    let mut c = params.walk();
                    for p in params.children(&mut c) {
                        if p.kind() == "parameter" {
                            if let Some(pat) = p.child_by_field_name("pattern") {
                                if let Some(b) = pattern_ident_byte(pat, src, name) {
                                    let ty = p
                                        .child_by_field_name("type")
                                        .map(|t| base_rust_type(&src[t.byte_range()]).to_string());
                                    return Some((b, ty));
                                }
                            }
                        }
                    }
                }
                if scope.kind() == "function_item" {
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
                    if st.kind() == "let_declaration" {
                        if let Some(pat) = st.child_by_field_name("pattern") {
                            if let Some(b) = pattern_ident_byte(pat, src, name) {
                                let ty = st
                                    .child_by_field_name("type")
                                    .map(|t| base_rust_type(&src[t.byte_range()]).to_string());
                                hit = Some((b, ty));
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

fn pattern_ident_byte(node: Node, src: &str, want: &str) -> Option<usize> {
    if node.kind() == "identifier" && &src[node.byte_range()] == want {
        return Some(node.start_byte());
    }
    let mut c = node.walk();
    for ch in node.children(&mut c) {
        if let Some(b) = pattern_ident_byte(ch, src, want) {
            return Some(b);
        }
    }
    None
}

enum RustRes {
    Local { fi: usize, byte: usize, kind: SymbolKind },
    External { path: Vec<String>, member: Option<String> },
    Unresolved,
}

fn resolve_rust(index: &RustIndex, fi: usize, node: Node) -> RustRes {
    let f = &index.files[fi];
    let src = &f.source;
    let name = &src[node.byte_range()];

    // 1. `mod foo;` declaration -> open `foo.rs` or `foo/mod.rs`.
    if node.parent().is_some_and(|p| p.kind() == "mod_item") {
        if let Some(child_fi) = index.child_mod_in_index(fi, name) {
            return RustRes::Local {
                fi: child_fi,
                byte: 0,
                kind: SymbolKind::Module,
            };
        }
    }

    // 2. Method call or field access (`x.foo()`, `x.field`).
    if let Some(parent) = node.parent() {
        if parent.kind() == "field_expression"
            && parent.child_by_field_name("field").map(|n| n.id()) == Some(node.id())
        {
            if let Some(val) = parent.child_by_field_name("value") {
                let recv_type = if val.kind() == "self" {
                    enclosing_impl_type(node, src)
                } else if val.kind() == "identifier" {
                    let var = &src[val.byte_range()];
                    find_local_rust(node, src, var).and_then(|(_, ty)| ty)
                } else {
                    None
                };
                if let Some(tn) = recv_type {
                    // Check local file & project first.
                    if let Some((b, k)) = find_item_in_rust_file(src, &tn, Some(name)) {
                        return RustRes::Local { fi, byte: b, kind: k };
                    }
                    if let Some(imp_path) = f.imports.get(&tn) {
                        if let Some((tfi, tb, tk)) = index.resolve_internal_path(fi, imp_path, Some(name)) {
                            return RustRes::Local { fi: tfi, byte: tb, kind: tk };
                        }
                        if !is_internal_root(imp_path.first().map(String::as_str).unwrap_or("")) {
                            return RustRes::External {
                                path: imp_path.clone(),
                                member: Some(name.to_string()),
                            };
                        }
                    }
                    // Check other files in project declaring `impl <tn>`.
                    for (ofi, of) in index.files.iter().enumerate() {
                        if let Some((b, k)) = find_item_in_rust_file(&of.source, &tn, Some(name)) {
                            return RustRes::Local { fi: ofi, byte: b, kind: k };
                        }
                    }
                }
            }
            return RustRes::Unresolved;
        }
    }

    // 3. Scoped path (`serde::Serialize`, `crate::foo::Bar`, `Type::new`, `use ...`).
    if let Some(segs) = scoped_path_to_node(node, src) {
        let first = segs[0].as_str();
        if let Some(imp) = f.imports.get(first) {
            let mut full = imp.clone();
            full.extend(segs[1..].iter().cloned());
            if let Some((tfi, tb, tk)) = index.resolve_internal_path(fi, &full, None) {
                return RustRes::Local { fi: tfi, byte: tb, kind: tk };
            }
            if !is_internal_root(full[0].as_str()) {
                let (path, member) = split_type_member(&full);
                return RustRes::External { path, member };
            }
        }
        if let Some((tfi, tb, tk)) = index.resolve_internal_path(fi, &segs, None) {
            return RustRes::Local { fi: tfi, byte: tb, kind: tk };
        }
        // `LocalType::method` in same file or project.
        if segs.len() == 2 {
            if let Some((b, k)) = find_item_in_rust_file(src, &segs[0], Some(&segs[1])) {
                return RustRes::Local { fi, byte: b, kind: k };
            }
        }
        if !is_internal_root(first) && !f.items.iter().any(|(n, _, _)| n == first) {
            let (path, member) = split_type_member(&segs);
            return RustRes::External { path, member };
        }
    }

    // 4. Local binding / parameter.
    if let Some((byte, _)) = find_local_rust(node, src, name) {
        return RustRes::Local {
            fi,
            byte,
            kind: SymbolKind::Identifier,
        };
    }

    // 5. Same-file top-level declaration.
    if let Some((_, byte, kind)) = f.items.iter().find(|(n, _, _)| n == name) {
        return RustRes::Local {
            fi,
            byte: *byte,
            kind: *kind,
        };
    }

    // 6. Imported binding (`use serde::Serialize; ... Serialize`).
    if let Some(imp) = f.imports.get(name) {
        if let Some((tfi, tb, tk)) = index.resolve_internal_path(fi, imp, None) {
            return RustRes::Local { fi: tfi, byte: tb, kind: tk };
        }
        if !is_internal_root(imp.first().map(String::as_str).unwrap_or("")) {
            return RustRes::External {
                path: imp.clone(),
                member: None,
            };
        }
    }

    // 7. Wildcard imports (`use crate::foo::*;` or `use serde::*;`).
    for star in &f.stars {
        let mut full = star.clone();
        full.push(name.to_string());
        if let Some((tfi, tb, tk)) = index.resolve_internal_path(fi, &full, None) {
            return RustRes::Local { fi: tfi, byte: tb, kind: tk };
        }
    }

    RustRes::Unresolved
}

fn is_internal_root(first: &str) -> bool {
    matches!(first, "crate" | "self" | "super")
}

/// If a scoped path ends with `UpperType::lower_item`, split into `(path_to_type, Some(item))`
/// so `HashMap::insert` resolves `HashMap` and locates `insert` inside `impl HashMap`.
fn split_type_member(segs: &[String]) -> (Vec<String>, Option<String>) {
    if segs.len() >= 3 {
        let prev = &segs[segs.len() - 2];
        let last = &segs[segs.len() - 1];
        if prev.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && last.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        {
            return (segs[..segs.len() - 1].to_vec(), Some(last.clone()));
        }
    }
    (segs.to_vec(), None)
}

fn enclosing_impl_type(mut node: Node, src: &str) -> Option<String> {
    while let Some(p) = node.parent() {
        if p.kind() == "impl_item" {
            return p
                .child_by_field_name("type")
                .map(|t| base_rust_type(&src[t.byte_range()]).to_string());
        }
        node = p;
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
        return crate::deps::rust::find_definition_in_external(repo, root, ext_root, origin, symbol);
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
                match resolve_rust(index, fi, node) {
                    RustRes::Local { fi: tfi, byte: tb, kind } => {
                        results.push(index.result(tfi, tb, kind, XrefKind::Definition, true));
                    }
                    RustRes::External { path, member } => {
                        if let Some(hit) = resolve_project_external(
                            repo,
                            root,
                            &source.repo_revision(),
                            &f.rel,
                            &path,
                            member.as_deref(),
                        ) {
                            results.push(hit);
                        }
                        return Ok(results);
                    }
                    RustRes::Unresolved => {}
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
        match resolve_rust(index, fi, node) {
            RustRes::Local { fi, byte, .. } => Some((fi, byte)),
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
            if is_ident_node(n.kind()) && &f.source[n.byte_range()] == symbol.name {
                let confirmed = match want {
                    Some(target) => match resolve_rust(index, fi, n) {
                        RustRes::Local { fi: gfi, byte: gb, .. } if (gfi, gb) == target => true,
                        RustRes::Local { .. } | RustRes::External { .. } => continue,
                        RustRes::Unresolved => false,
                    },
                    None => false,
                };
                if seen.insert((fi, n.start_byte())) {
                    results.push(index.result(fi, n.start_byte(), symbol.kind, XrefKind::Reference, confirmed));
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
    if !is_ident_node(node.kind()) {
        return Ok(None);
    }
    let name = f.source[node.byte_range()].to_string();
    let want = match resolve_rust(index, fi, node) {
        RustRes::Local { fi: tfi, byte: tb, .. } => Some((tfi, tb)),
        _ => None,
    };

    let mut spans = Vec::new();
    let mut stack = vec![f.tree.root_node()];
    while let Some(n) = stack.pop() {
        if is_ident_node(n.kind()) && f.source[n.byte_range()] == name {
            let keep = match want {
                Some(target) => match resolve_rust(index, fi, n) {
                    RustRes::Local { fi: gfi, byte: gb, .. } => (gfi, gb) == target,
                    RustRes::External { .. } => false,
                    RustRes::Unresolved => true,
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
    fn resolves_project_internal_rust_modules_methods_and_locals() {
        let _lock = crate::xref::TEST_LOCK.lock().unwrap();
        let f = TestRepo::new();
        f.write(
            "src/lib.rs",
            "mod model;\nuse crate::model::Book;\n\npub fn check(b: &Book) -> usize {\n    let local = b.pages();\n    local\n}\n",
        );
        f.write(
            "src/model.rs",
            "pub struct Book { pub count: usize }\nimpl Book {\n    pub fn pages(&self) -> usize { self.count }\n}\n",
        );
        let files = crate::fuzzy::repo_files(&f.repo, &ProjectSource::Worktree).unwrap();
        build_index(&f.repo, f.path(), &ProjectSource::Worktree, &files).unwrap();

        // `Book` in `fn check(b: &Book)` -> `src/model.rs:1`
        let sym = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/lib.rs", 4, 18)
            .unwrap()
            .unwrap();
        assert_eq!(sym.name, "Book");
        let defs = find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym).unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].file, "src/model.rs");
        assert_eq!(defs[0].line, 1);

        // `b.pages()` -> `src/model.rs:3`
        let sym_m = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/lib.rs", 5, 18)
            .unwrap()
            .unwrap();
        assert_eq!(sym_m.name, "pages");
        let defs_m = find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_m).unwrap();
        assert_eq!(defs_m.len(), 1);
        assert_eq!(defs_m[0].file, "src/model.rs");
        assert_eq!(defs_m[0].line, 3);

        // `local` on line 6 -> `let local` on line 5
        let sym_l = symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/lib.rs", 6, 4)
            .unwrap()
            .unwrap();
        let defs_l = find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym_l).unwrap();
        assert_eq!(defs_l.len(), 1);
        assert_eq!(defs_l[0].file, "src/lib.rs");
        assert_eq!(defs_l[0].line, 5);
    }
}
