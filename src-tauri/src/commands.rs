use std::path::{Path, PathBuf};

use crate::branches::{self, BranchInfo};
use crate::commits::{self, CommitInfo, CommitLog};
use crate::counterpart::{self, Counterpart};
use crate::coverage::{self, CommitReview, Coverage};
use crate::diff::{self, DiffSpec, DiffSummary};
use crate::error::AppResult;
use crate::fs_browse::{self, DirectoryListing, FileSystemListing};
use crate::fuzzy::{self, FileMatch};
use crate::grep::{self, SearchRegistry, SearchRequest, SearchResults};
use crate::notes::{self, NotesExport};
use crate::project_discovery::ProjectMatch;
use crate::repo::{self, RepoInfo};
use crate::repo_library::{self, CleanupProjectsResult, ProjectLibrary, RememberedRepo};
use crate::revision::{self, ProjectSource};
use crate::review_commit::{
    self, PreparedReviewedCommit, ReviewedCommitPreflight, ReviewedCommitResult,
};
use crate::tags::{self, AnchorKind, AnchorSide, FlagRef, FlagTag, ReviewScope, TagStore};
use crate::tree::{self, TreeListing};
use crate::whole_commit::{self, WholeCommit};
use crate::xref::{self, Audit, IndexStats, Occurrences, SymbolRef, XrefResult};

/// Resolve and validate the repo at `repo`, returning its canonical working-dir root.
fn repo_root(repo: String) -> AppResult<PathBuf> {
    repo::root(&repo::open(&PathBuf::from(repo))?)
}

#[tauri::command]
pub async fn search_repo(
    searches: tauri::State<'_, SearchRegistry>,
    search_id: String,
    request: SearchRequest,
) -> AppResult<SearchResults> {
    let token = searches.begin(&search_id);
    let worker_token = token.clone();
    let result = tauri::async_runtime::spawn_blocking(move || grep::search(request, &worker_token)).await;
    searches.finish(&search_id, &token);
    result.map_err(|e| crate::error::AppError::Repo(format!("search failed: {e}")))?
}

#[tauri::command]
pub fn cancel_repo_search(searches: tauri::State<'_, SearchRegistry>, search_id: String) {
    searches.cancel(&search_id);
}

/// After a mark changes in a commit's scope, regenerate that commit's exported notes.
/// The tag store is the source of truth and the write already succeeded, so a failed
/// export is logged rather than failing the command.
fn sync_notes(root: &Path, scope: &ReviewScope) {
    if let ReviewScope::Commit { oid } = scope {
        if let Err(e) = notes::sync_commit(root, oid) {
            eprintln!("failed to export notes for {oid}: {e}");
        }
    }
}

/// Open (discover) the git repo at `path`, remember it in the recent list, and
/// return its summary info.
#[tauri::command]
pub fn open_repo(app: tauri::AppHandle, path: String) -> AppResult<RepoInfo> {
    let repository = repo::open(&PathBuf::from(path))?;
    let info = repo::info(&repository)?;
    if let Err(e) = repo_library::remember(&app, &PathBuf::from(&info.root)) {
        eprintln!("failed to remember repo: {e}");
    }
    Ok(info)
}

/// The diff `spec` describes for the repo rooted at `repo`: working-tree-vs-HEAD by
/// default, or a merge-base branch comparison.
#[tauri::command]
pub fn compute_diff(repo: String, spec: DiffSpec) -> AppResult<DiffSummary> {
    let repository = repo::open(&PathBuf::from(repo))?;
    diff::compute(&repository, &spec)
}

/// Local and remote-tracking branches for the comparison picker.
#[tauri::command]
pub fn list_branches(repo: String) -> AppResult<Vec<BranchInfo>> {
    let repository = repo::open(&PathBuf::from(repo))?;
    branches::list(&repository)
}

/// What `branch_ref` is held against when it becomes the review branch: its upstream,
/// else the default branch (`branches::review_base_ref`).
#[tauri::command]
pub fn review_base(repo: String, branch_ref: String) -> AppResult<Option<String>> {
    let repository = repo::open(&PathBuf::from(repo))?;
    Ok(branches::review_base_ref(&repository, Some(&branch_ref)))
}

/// A page of the commits `ref_name` introduced over `base_ref`, newest first, for the
/// commits buffer; with no base, its whole history, for the commit picker.
#[tauri::command]
pub fn list_commits(
    repo: String,
    ref_name: String,
    base_ref: Option<String>,
    skip: u32,
    limit: u32,
) -> AppResult<CommitLog> {
    let repository = repo::open(&PathBuf::from(repo))?;
    commits::list(
        &repository,
        &ref_name,
        base_ref.as_deref(),
        skip as usize,
        limit as usize,
    )
}

/// Review progress for whichever of `oids` have been marked, for the commits buffer.
#[tauri::command]
pub fn commit_reviews(repo: String, oids: Vec<String>) -> AppResult<Vec<CommitReview>> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    coverage::commit_reviews(&repository, &root, &oids)
}

/// The full log's change-weighted progress. Walking large histories must not block
/// the app's event loop or prevent paging and reviewing while it is calculated.
#[tauri::command]
pub async fn log_coverage(
    repo: String,
    ref_name: String,
    base_ref: Option<String>,
) -> AppResult<Coverage> {
    tauri::async_runtime::spawn_blocking(move || {
        let repository = repo::open(&PathBuf::from(repo))?;
        let root = repo::root(&repository)?;
        coverage::log_coverage(&repository, &root, &ref_name, base_ref.as_deref())
    })
    .await
    .map_err(|error| {
        crate::error::AppError::Repo(format!("could not calculate log coverage: {error}"))
    })?
}

/// How much reviewing each of `oids` as a whole would mark, for the question asked first.
/// A selection of commits means a diff each, so it runs off the event loop.
#[tauri::command]
pub async fn whole_commit_plan(repo: String, oids: Vec<String>) -> AppResult<Vec<WholeCommit>> {
    tauri::async_runtime::spawn_blocking(move || {
        let repository = repo::open(&PathBuf::from(repo))?;
        let root = repo::root(&repository)?;
        whole_commit::plan(&repository, &root, &oids)
    })
    .await
    .map_err(|error| crate::error::AppError::Repo(format!("could not read the commits: {error}")))?
}

/// Mark each of `oids` reviewed as a whole, in one write, and return `scope`'s tags —
/// the comparison on screen, which may be one of the commits. Reviewed marks aren't
/// part of the notes export, so there is nothing to sync.
#[tauri::command]
pub async fn mark_commits_reviewed(
    repo: String,
    scope: ReviewScope,
    oids: Vec<String>,
) -> AppResult<TagStore> {
    tauri::async_runtime::spawn_blocking(move || {
        let repository = repo::open(&PathBuf::from(repo))?;
        let root = repo::root(&repository)?;
        whole_commit::mark_reviewed(&repository, &root, &oids)?;
        tags::load(&root, &scope)
    })
    .await
    .map_err(|error| crate::error::AppError::Repo(format!("could not mark the commits: {error}")))?
}

/// Resolve a typed revision (abbreviated sha, `HEAD~2`, a ref) to a full commit, so
/// the picker can hand `compute_diff` a canonical 40-char oid.
#[tauri::command]
pub fn resolve_commit(repo: String, rev: String) -> AppResult<CommitInfo> {
    let repository = repo::open(&PathBuf::from(repo))?;
    Ok(commits::resolve(&repository, &rev)?.info)
}

#[tauri::command]
pub fn list_recent_repos(app: tauri::AppHandle) -> AppResult<Vec<RememberedRepo>> {
    repo_library::list(&app)
}

#[tauri::command]
pub fn forget_repo(app: tauri::AppHandle, path: String) -> AppResult<Vec<RememberedRepo>> {
    repo_library::forget(&app, &PathBuf::from(path))
}

#[tauri::command]
pub fn list_project_library(app: tauri::AppHandle) -> AppResult<ProjectLibrary> {
    repo_library::snapshot(&app)
}

#[tauri::command]
pub fn search_projects(
    app: tauri::AppHandle,
    query: String,
    limit: usize,
) -> AppResult<Vec<ProjectMatch>> {
    repo_library::search(&app, &query, limit)
}

#[tauri::command]
pub async fn discover_projects(app: tauri::AppHandle) -> AppResult<ProjectLibrary> {
    tauri::async_runtime::spawn_blocking(move || repo_library::discover(&app))
        .await
        .map_err(|e| crate::error::AppError::Repo(format!("project discovery failed: {e}")))?
}

#[tauri::command]
pub async fn add_project_search_path(
    app: tauri::AppHandle,
    path: String,
    max_depth: Option<u8>,
) -> AppResult<ProjectLibrary> {
    tauri::async_runtime::spawn_blocking(move || {
        repo_library::add_search_path(&app, &PathBuf::from(path), max_depth)
    })
    .await
    .map_err(|e| crate::error::AppError::Repo(format!("failed to add search path: {e}")))?
}

#[tauri::command]
pub async fn remove_project_search_path(
    app: tauri::AppHandle,
    path: String,
) -> AppResult<ProjectLibrary> {
    tauri::async_runtime::spawn_blocking(move || {
        repo_library::remove_search_path(&app, &PathBuf::from(path))
    })
    .await
    .map_err(|e| crate::error::AppError::Repo(format!("failed to remove search path: {e}")))?
}

#[tauri::command]
pub async fn set_project_search_path_depth(
    app: tauri::AppHandle,
    path: String,
    max_depth: u8,
) -> AppResult<ProjectLibrary> {
    tauri::async_runtime::spawn_blocking(move || {
        repo_library::set_search_path_depth(&app, &PathBuf::from(path), max_depth)
    })
    .await
    .map_err(|e| crate::error::AppError::Repo(format!("failed to update search path depth: {e}")))?
}

#[tauri::command]
pub fn ignore_discovered_project(app: tauri::AppHandle, path: String) -> AppResult<ProjectLibrary> {
    repo_library::ignore_discovered(&app, &PathBuf::from(path))
}

#[tauri::command]
pub async fn cleanup_projects(app: tauri::AppHandle) -> AppResult<CleanupProjectsResult> {
    tauri::async_runtime::spawn_blocking(move || repo_library::cleanup(&app))
        .await
        .map_err(|e| crate::error::AppError::Repo(format!("project cleanup failed: {e}")))?
}

#[tauri::command]
pub fn list_file_system_entries(path: Option<String>) -> AppResult<FileSystemListing> {
    fs_browse::list_file_system_entries(path)
}

#[tauri::command]
pub fn create_directory(path: String, name: String) -> AppResult<DirectoryListing> {
    fs_browse::create_directory(path, name)
}

/// Read a repo-relative file's text content from `source` — the working tree, or the
/// commit a branch comparison is showing.
#[tauri::command]
pub fn read_file(repo: String, source: ProjectSource, path: String) -> AppResult<String> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    revision::read_file(&repository, &source, &root, &path)
}

#[tauri::command]
pub async fn read_preview(repo: String, source: ProjectSource, path: String) -> AppResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let repository = crate::repo::open(&PathBuf::from(repo))?;
        let root = crate::repo::root(&repository)?;
        crate::preview::read(&repository, &source, &root, &path)
    }).await.map_err(|e| crate::error::AppError::Repo(format!("preview failed: {e}")))?
}

/// A repo-relative image's bytes from `source` (`revision::read_image`), opened fresh.
pub fn read_image_bytes(repo: String, source: ProjectSource, path: String) -> AppResult<Vec<u8>> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    revision::read_image(&repository, &source, &root, &path)
}

/// An image file's raw bytes for the viewer, sent as they are: the frontend receives an
/// `ArrayBuffer`, not a JSON array of numbers. Read on a blocking worker, since an image
/// can run to megabytes.
#[tauri::command]
pub async fn read_image(
    repo: String,
    source: ProjectSource,
    path: String,
) -> AppResult<tauri::ipc::Response> {
    let bytes = tauri::async_runtime::spawn_blocking(move || read_image_bytes(repo, source, path))
        .await
        .map_err(|e| crate::error::AppError::Repo(format!("image read failed: {e}")))??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Tags belonging to `scope` (the active comparison), re-anchored against it.
#[tauri::command]
pub fn load_tags(repo: String, scope: ReviewScope) -> AppResult<TagStore> {
    tags::load(&repo_root(repo)?, &scope)
}

#[tauri::command]
pub fn flags_for_commits(repo: String, oids: Vec<String>) -> AppResult<Vec<FlagTag>> {
    tags::flags_for_commits(&repo_root(repo)?, &oids)
}

#[tauri::command]
pub fn resolve_flags(repo: String, scope: ReviewScope, flags: Vec<FlagRef>) -> AppResult<TagStore> {
    let root = repo_root(repo)?;
    tags::resolve_flags(&root, &flags)?;
    let oids: std::collections::BTreeSet<_> = flags.iter().filter_map(|f| match &f.scope {
        ReviewScope::Commit { oid } => Some(oid.as_str()),
        _ => None,
    }).collect();
    if !oids.is_empty() {
        if let Err(error) = notes::sync_commits(&root, &oids.into_iter().collect::<Vec<_>>()) {
            eprintln!("failed to export notes after resolving flags: {error}");
        }
    }
    tags::load(&root, &scope)
}

/// Take every mark off each of `oids` (reviewed, flagged, ignored — notes included), in
/// one write, and return `scope`'s tags: the comparison on screen, which may be one of
/// them. The commits' exported notes are regenerated together.
#[tauri::command]
pub fn unmark_commits(repo: String, scope: ReviewScope, oids: Vec<String>) -> AppResult<TagStore> {
    let root = repo_root(repo)?;
    tags::clear_commits(&root, &oids)?;
    let refs: Vec<&str> = oids.iter().map(String::as_str).collect();
    if let Err(error) = notes::sync_commits(&root, &refs) {
        eprintln!("failed to export notes after unmarking commits: {error}");
    }
    tags::load(&root, &scope)
}

#[tauri::command]
pub fn add_reviewed_tag(
    repo: String,
    scope: ReviewScope,
    file: String,
    start_line: u32,
    end_line: u32,
    kind: AnchorKind,
    side: AnchorSide,
) -> AppResult<TagStore> {
    tags::add_reviewed(
        &repo_root(repo)?,
        &scope,
        &file,
        start_line,
        end_line,
        kind,
        side,
    )
}

#[tauri::command]
pub fn add_flag_tag(
    repo: String,
    scope: ReviewScope,
    file: String,
    start_line: u32,
    end_line: u32,
    kind: AnchorKind,
    side: AnchorSide,
    note: Option<String>,
    severity: Option<String>,
) -> AppResult<TagStore> {
    let root = repo_root(repo)?;
    let store = tags::add_flag(
        &root, &scope, &file, start_line, end_line, kind, side, note, severity,
    )?;
    sync_notes(&root, &scope);
    Ok(store)
}

#[tauri::command]
pub fn add_ignored_tag(
    repo: String,
    scope: ReviewScope,
    file: String,
    start_line: u32,
    end_line: u32,
    kind: AnchorKind,
    side: AnchorSide,
) -> AppResult<TagStore> {
    tags::add_ignored(
        &repo_root(repo)?,
        &scope,
        &file,
        start_line,
        end_line,
        kind,
        side,
    )
}

/// Set or clear the note on a flag in `scope`, keeping the flag itself.
#[tauri::command]
pub fn set_flag_note(
    repo: String,
    scope: ReviewScope,
    id: String,
    note: Option<String>,
) -> AppResult<TagStore> {
    let root = repo_root(repo)?;
    let store = tags::set_flag_note(&root, &scope, &id, note)?;
    sync_notes(&root, &scope);
    Ok(store)
}

#[tauri::command]
pub fn remove_tag(repo: String, scope: ReviewScope, id: String) -> AppResult<TagStore> {
    let root = repo_root(repo)?;
    let store = tags::remove(&root, &scope, &id)?;
    sync_notes(&root, &scope);
    Ok(store)
}

/// Remove every reviewed, flag, and ignore tag in the active comparison. Marks made
/// against other comparisons are untouched.
#[tauri::command]
pub fn clear_tags(repo: String, scope: ReviewScope) -> AppResult<TagStore> {
    let root = repo_root(repo)?;
    let store = tags::clear_scope(&root, &scope)?;
    sync_notes(&root, &scope);
    Ok(store)
}

/// Fuzzy-rank `source`'s files for the file finder — or just `only`, when given.
#[tauri::command]
pub fn fuzzy_files(
    repo: String,
    source: ProjectSource,
    query: String,
    limit: u32,
    only: Option<Vec<String>>,
) -> AppResult<Vec<FileMatch>> {
    let repository = repo::open(&PathBuf::from(repo))?;
    fuzzy::fuzzy_files(&repository, &source, &query, limit as usize, only)
}

/// The code a test exercises, or a file's tests, among `source`'s files (`C-x 4 t`).
#[tauri::command]
pub fn find_counterpart(
    repo: String,
    source: ProjectSource,
    path: String,
) -> AppResult<Counterpart> {
    let repository = repo::open(&PathBuf::from(repo))?;
    counterpart::find(&repository, &source, &path)
}

/// List the children of a repo-relative directory for project-mode navigation.
#[tauri::command]
pub fn list_repo_dir(
    repo: String,
    source: ProjectSource,
    path: String,
) -> AppResult<TreeListing> {
    let repository = repo::open(&PathBuf::from(repo))?;
    tree::list_dir(&repository, &source, &path)
}

/// (Re)build the tree-sitter symbol index for cross-references over `source`.
#[tauri::command]
pub fn build_symbol_index(repo: String, source: ProjectSource) -> AppResult<IndexStats> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    let files = fuzzy::repo_files(&repository, &source)?;
    xref::build_index(&repository, &root, &source, &files)
}

/// The file extensions cross-references read — the rest the viewer matches by name.
#[tauri::command]
pub fn xref_extensions() -> Vec<&'static str> {
    xref::indexed_extensions()
}

/// How well the revision's JavaScript and TypeScript imports resolve: what
/// cross-references can't follow in a project whose setup they don't read.
#[tauri::command]
pub fn xref_audit(repo: String, source: ProjectSource) -> AppResult<Audit> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    let files = fuzzy::repo_files(&repository, &source)?;
    xref::audit(&repository, &root, &source, &files)
}

/// Resolve the symbol under a cursor position (1-based line, 0-based col).
#[tauri::command]
pub fn symbol_at(
    repo: String,
    source: ProjectSource,
    path: String,
    line: u32,
    col: u32,
) -> AppResult<Option<SymbolRef>> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    xref::symbol_at(&repository, &root, &source, &path, line, col)
}

#[tauri::command]
pub fn find_definition(
    repo: String,
    source: ProjectSource,
    symbol: SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    let files = fuzzy::repo_files(&repository, &source.origin_source())?;
    xref::find_definition(&repository, &root, &source, &files, &symbol)
}

#[tauri::command]
pub fn find_references(
    repo: String,
    source: ProjectSource,
    symbol: SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    if source.is_external() {
        return Ok(Vec::new());
    }
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    let files = fuzzy::repo_files(&repository, &source)?;
    xref::find_references(&repository, &root, &source, &files, &symbol)
}

/// The occurrences, in `path`, of the symbol at a cursor (1-based line, 0-based UTF-16
/// col), for the viewer to highlight. `None` when the index can't say.
#[tauri::command]
pub fn symbol_occurrences(
    repo: String,
    source: ProjectSource,
    path: String,
    line: u32,
    col: u32,
) -> AppResult<Option<Occurrences>> {
    if source.is_external() {
        return Ok(None);
    }
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    xref::occurrences(&root, &source, &path, line, col)
}

/// Remove every reviewed, flag, and ignore tag overlapping `[start_line, end_line]` in `file`.
#[tauri::command]
pub fn unmark_range(
    repo: String,
    scope: ReviewScope,
    file: String,
    start_line: u32,
    end_line: u32,
    side: AnchorSide,
) -> AppResult<TagStore> {
    let root = repo_root(repo)?;
    let store = tags::unmark_range(&root, &scope, &file, start_line, end_line, side)?;
    sync_notes(&root, &scope);
    Ok(store)
}

/// `:export`: write every note on the commits `ref_name` introduced over `base_ref`
/// (the commits buffer's range) into one Markdown file under
/// `.review-me/notes/branches/`.
#[tauri::command]
pub fn export_notes(
    repo: String,
    ref_name: String,
    base_ref: Option<String>,
) -> AppResult<NotesExport> {
    let repository = repo::open(&PathBuf::from(repo))?;
    let root = repo::root(&repository)?;
    notes::export(&repository, &root, &ref_name, base_ref.as_deref())
}

#[tauri::command]
pub fn reviewed_commit_preflight(repo: String) -> AppResult<ReviewedCommitPreflight> {
    let repository = repo::open(&PathBuf::from(repo))?;
    review_commit::preflight(&repository)
}

#[tauri::command]
pub fn prepare_reviewed_commit(
    repo: String,
    unstage_existing: bool,
) -> AppResult<PreparedReviewedCommit> {
    let repository = repo::open(&PathBuf::from(repo))?;
    review_commit::prepare(&repository, unstage_existing)
}

#[tauri::command]
pub fn abort_reviewed_commit(repo: String) -> AppResult<()> {
    let repository = repo::open(&PathBuf::from(repo))?;
    review_commit::abort(&repository)
}

#[tauri::command]
pub fn commit_reviewed_changes(
    repo: String,
    message: String,
    reviewed_tag_ids: Vec<String>,
) -> AppResult<ReviewedCommitResult> {
    let repository = repo::open(&PathBuf::from(repo))?;
    review_commit::commit(&repository, &message, &reviewed_tag_ids)
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
