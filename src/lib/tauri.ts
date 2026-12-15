import { invoke } from "@tauri-apps/api/core";

import type { DiffSpec, DiffSummary } from "../types/diff";
import type {
  BranchInfo,
  CleanupProjectsResult,
  CommitInfo,
  CommitLog,
  CommitReview,
  Coverage,
  Counterpart,
  DirectoryListing,
  FileMatch,
  FileSystemListing,
  ProjectLibrary,
  ProjectMatch,
  ProjectSource,
  RememberedRepo,
  RepoInfo,
  TreeListing,
  WholeCommit,
} from "../types/repo";
import type {
  PreparedReviewedCommit,
  ReviewedCommitPreflight,
  ReviewedCommitResult,
} from "../types/review-commit";
import type {
  AnchorKind,
  AnchorSide,
  FlagRef,
  FlagTag,
  NotesExport,
  ReviewScope,
  TagStore,
} from "../types/tags";
import type { IndexStats, ImportAudit, Occurrences, SymbolRef, XrefResult } from "../types/xref";
import type { SearchRequest, SearchResults } from "../types/grep";

export function openRepo(path: string): Promise<RepoInfo> {
  return invoke<RepoInfo>("open_repo", { path });
}

export function computeDiff(repo: string, spec: DiffSpec): Promise<DiffSummary> {
  return invoke<DiffSummary>("compute_diff", { repo, spec });
}

export function listBranches(repo: string): Promise<BranchInfo[]> {
  return invoke<BranchInfo[]>("list_branches", { repo });
}

/** What `branchRef` is held against as the review branch: its upstream, else the default branch. */
export function reviewBaseFor(repo: string, branchRef: string): Promise<string | null> {
  return invoke<string | null>("review_base", { repo, branchRef });
}

/**
 * A page of the commits `refName` introduced over `baseRef`, newest first: `limit`
 * commits after the newest `skip`. A null base lists the whole history.
 */
export function listCommits(
  repo: string,
  refName: string,
  baseRef: string | null,
  skip: number,
  limit: number,
): Promise<CommitLog> {
  return invoke<CommitLog>("list_commits", { repo, refName, baseRef, skip, limit });
}

/** Review progress for whichever of `oids` have a mark; untouched commits are omitted. */
export function commitReviews(repo: string, oids: string[]): Promise<CommitReview[]> {
  return invoke<CommitReview[]>("commit_reviews", { repo, oids });
}

/** Review units across the whole log range, including untouched and unloaded commits. */
export function logCoverage(repo: string, refName: string, baseRef: string | null): Promise<Coverage> {
  return invoke<Coverage>("log_coverage", { repo, refName, baseRef });
}

/** How much reviewing each of `oids` (full oids) as a whole would mark. */
export function wholeCommitPlan(repo: string, oids: string[]): Promise<WholeCommit[]> {
  return invoke<WholeCommit[]>("whole_commit_plan", { repo, oids });
}

/**
 * Mark each of `oids` reviewed as a whole, in one write (all or none), returning
 * `scope`'s tags: the comparison on screen.
 */
export function markCommitsReviewed(repo: string, scope: ReviewScope, oids: string[]): Promise<TagStore> {
  return invoke<TagStore>("mark_commits_reviewed", { repo, scope, oids });
}

/** Expand a typed revision (short sha, `HEAD~2`, a ref) to a full commit. */
export function resolveCommit(repo: string, rev: string): Promise<CommitInfo> {
  return invoke<CommitInfo>("resolve_commit", { repo, rev });
}

export function listRecentRepos(): Promise<RememberedRepo[]> {
  return invoke<RememberedRepo[]>("list_recent_repos");
}

export function forgetRepo(path: string): Promise<RememberedRepo[]> {
  return invoke<RememberedRepo[]>("forget_repo", { path });
}

export function listProjectLibrary(): Promise<ProjectLibrary> {
  return invoke<ProjectLibrary>("list_project_library");
}

export function searchProjects(query: string, limit: number): Promise<ProjectMatch[]> {
  return invoke<ProjectMatch[]>("search_projects", { query, limit });
}

export function discoverProjects(): Promise<ProjectLibrary> {
  return invoke<ProjectLibrary>("discover_projects");
}

export function addProjectSearchPath(
  path: string,
  maxDepth?: number | null,
): Promise<ProjectLibrary> {
  return invoke<ProjectLibrary>("add_project_search_path", {
    path,
    maxDepth: maxDepth ?? null,
  });
}

export function removeProjectSearchPath(path: string): Promise<ProjectLibrary> {
  return invoke<ProjectLibrary>("remove_project_search_path", { path });
}

export function setProjectSearchPathDepth(
  path: string,
  maxDepth: number,
): Promise<ProjectLibrary> {
  return invoke<ProjectLibrary>("set_project_search_path_depth", { path, maxDepth });
}

export function ignoreDiscoveredProject(path: string): Promise<ProjectLibrary> {
  return invoke<ProjectLibrary>("ignore_discovered_project", { path });
}

export function cleanupProjects(): Promise<CleanupProjectsResult> {
  return invoke<CleanupProjectsResult>("cleanup_projects");
}

export function listFileSystemEntries(
  path?: string | null,
): Promise<FileSystemListing> {
  return invoke<FileSystemListing>("list_file_system_entries", {
    path: path ?? null,
  });
}

export function createDirectory(
  path: string,
  name: string,
): Promise<DirectoryListing> {
  return invoke<DirectoryListing>("create_directory", { path, name });
}

export function readFile(
  repo: string,
  source: ProjectSource,
  path: string,
): Promise<string> {
  return invoke<string>("read_file", { repo, source, path });
}

/**
 * An image file's raw bytes (at most 32 MiB). The app receives them as an `ArrayBuffer`;
 * a JSON bridge (the demo recorder's) as an array of numbers — both read the same.
 */
export async function readImage(
  repo: string,
  source: ProjectSource,
  path: string,
): Promise<Uint8Array> {
  const bytes = await invoke<ArrayBuffer | number[]>("read_image", { repo, source, path });
  return new Uint8Array(bytes);
}

/** Read at most 2 MiB of text for a temporary preview, on a backend worker. */
export function readPreview(repo: string, source: ProjectSource, path: string): Promise<string> {
  return invoke<string>("read_preview", { repo, source, path });
}

export function loadTags(repo: string, scope: ReviewScope): Promise<TagStore> {
  return invoke<TagStore>("load_tags", { repo, scope });
}

export function flagsForCommits(repo: string, oids: string[]): Promise<FlagTag[]> {
  return invoke<FlagTag[]>("flags_for_commits", { repo, oids });
}

export function resolveFlags(
  repo: string,
  scope: ReviewScope,
  flags: FlagRef[],
): Promise<TagStore> {
  return invoke<TagStore>("resolve_flags", { repo, scope, flags });
}

export function addReviewedTag(
  repo: string,
  scope: ReviewScope,
  file: string,
  startLine: number,
  endLine: number,
  kind: AnchorKind,
  side: AnchorSide,
): Promise<TagStore> {
  return invoke<TagStore>("add_reviewed_tag", {
    repo,
    scope,
    file,
    startLine,
    endLine,
    kind,
    side,
  });
}

export function addFlagTag(
  repo: string,
  scope: ReviewScope,
  file: string,
  startLine: number,
  endLine: number,
  kind: AnchorKind,
  side: AnchorSide,
  note?: string | null,
  severity?: string | null,
): Promise<TagStore> {
  return invoke<TagStore>("add_flag_tag", {
    repo,
    scope,
    file,
    startLine,
    endLine,
    kind,
    side,
    note: note ?? null,
    severity: severity ?? null,
  });
}

/** Set or clear (null / blank) the note on flag `id`, keeping the flag itself. */
export function setFlagNote(
  repo: string,
  scope: ReviewScope,
  id: string,
  note: string | null,
): Promise<TagStore> {
  return invoke<TagStore>("set_flag_note", { repo, scope, id, note });
}

/** Write every note on the commits `refName` introduced over `baseRef` into one bundle. */
export function exportNotes(
  repo: string,
  refName: string,
  baseRef: string | null,
): Promise<NotesExport> {
  return invoke<NotesExport>("export_notes", { repo, refName, baseRef });
}

export function addIgnoredTag(
  repo: string,
  scope: ReviewScope,
  file: string,
  startLine: number,
  endLine: number,
  kind: AnchorKind,
  side: AnchorSide,
): Promise<TagStore> {
  return invoke<TagStore>("add_ignored_tag", {
    repo,
    scope,
    file,
    startLine,
    endLine,
    kind,
    side,
  });
}

export function removeTag(
  repo: string,
  scope: ReviewScope,
  id: string,
): Promise<TagStore> {
  return invoke<TagStore>("remove_tag", { repo, scope, id });
}

/** Takes every mark off each commit in one write; returns `scope`'s tags, the screen's. */
export function unmarkCommits(repo: string, scope: ReviewScope, oids: string[]): Promise<TagStore> {
  return invoke<TagStore>("unmark_commits", { repo, scope, oids });
}

/** Clears the active comparison's marks only; other comparisons keep theirs. */
export function clearTags(
  repo: string,
  scope: ReviewScope,
): Promise<TagStore> {
  return invoke<TagStore>("clear_tags", { repo, scope });
}

export function unmarkRange(
  repo: string,
  scope: ReviewScope,
  file: string,
  startLine: number,
  endLine: number,
  side: AnchorSide,
): Promise<TagStore> {
  return invoke<TagStore>("unmark_range", {
    repo,
    scope,
    file,
    startLine,
    endLine,
    side,
  });
}

export function reviewedCommitPreflight(
  repo: string,
): Promise<ReviewedCommitPreflight> {
  return invoke<ReviewedCommitPreflight>("reviewed_commit_preflight", { repo });
}

export function prepareReviewedCommit(
  repo: string,
  unstageExisting: boolean,
): Promise<PreparedReviewedCommit> {
  return invoke<PreparedReviewedCommit>("prepare_reviewed_commit", {
    repo,
    unstageExisting,
  });
}

export function abortReviewedCommit(repo: string): Promise<void> {
  return invoke<void>("abort_reviewed_commit", { repo });
}

export function commitReviewedChanges(
  repo: string,
  message: string,
  reviewedTagIds: string[],
): Promise<ReviewedCommitResult> {
  return invoke<ReviewedCommitResult>("commit_reviewed_changes", {
    repo,
    message,
    reviewedTagIds,
  });
}

/** Fuzzy-rank `source`'s files against `query` — or only the paths in `only`, if given. */
export function fuzzyFiles(
  repo: string,
  source: ProjectSource,
  query: string,
  limit: number,
  only: string[] | null,
): Promise<FileMatch[]> {
  return invoke<FileMatch[]>("fuzzy_files", { repo, source, query, limit, only });
}

export function searchRepo(searchId: string, request: SearchRequest): Promise<SearchResults> {
  return invoke("search_repo", { searchId, request });
}

export function cancelRepoSearch(searchId: string): Promise<void> {
  return invoke("cancel_repo_search", { searchId });
}

/** The code a test exercises, or a file's tests, by naming convention. */
export function findCounterpart(
  repo: string,
  source: ProjectSource,
  path: string,
): Promise<Counterpart> {
  return invoke<Counterpart>("find_counterpart", { repo, source, path });
}

export function listRepoDir(
  repo: string,
  source: ProjectSource,
  path: string,
): Promise<TreeListing> {
  return invoke<TreeListing>("list_repo_dir", { repo, source, path });
}

export function buildSymbolIndex(
  repo: string,
  source: ProjectSource,
): Promise<IndexStats> {
  return invoke<IndexStats>("build_symbol_index", { repo, source });
}

/** How well the revision's JavaScript and TypeScript imports resolve. */
export function xrefAudit(repo: string, source: ProjectSource): Promise<ImportAudit> {
  return invoke<ImportAudit>("xref_audit", { repo, source });
}

/** The file extensions cross-references read; the viewer matches the rest by name. */
export function xrefExtensions(): Promise<string[]> {
  return invoke<string[]>("xref_extensions");
}

export function symbolAt(
  repo: string,
  source: ProjectSource,
  path: string,
  line: number,
  col: number,
): Promise<SymbolRef | null> {
  return invoke<SymbolRef | null>("symbol_at", { repo, source, path, line, col });
}

export function findDefinition(
  repo: string,
  source: ProjectSource,
  symbol: SymbolRef,
): Promise<XrefResult[]> {
  return invoke<XrefResult[]>("find_definition", { repo, source, symbol });
}

export function findReferences(
  repo: string,
  source: ProjectSource,
  symbol: SymbolRef,
): Promise<XrefResult[]> {
  return invoke<XrefResult[]>("find_references", { repo, source, symbol });
}

/** Where the symbol at a cursor occurs in its file — null when the index can't say. */
export function symbolOccurrences(
  repo: string,
  source: ProjectSource,
  path: string,
  line: number,
  col: number,
): Promise<Occurrences | null> {
  return invoke<Occurrences | null>("symbol_occurrences", { repo, source, path, line, col });
}
